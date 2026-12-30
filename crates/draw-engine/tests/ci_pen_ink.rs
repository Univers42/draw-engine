//! A line of one width has the ink of one: as much as its length times its width, and all of
//! it within half a width of where the hand went.
//!
//! A V drawn quickly at the default settings had a black wedge at its point. The outline was
//! simplified and rounded off one side at a time: one side kept its corner, the other was
//! curved from the middle of one arm to the middle of the next, and what lay between them
//! was filled. The faster the hand, the longer the arms' steps and the bigger the wedge.

mod common;
use common::*;
use draw_engine::freehand::{corners, Ink, Variability};
use draw_engine::render::path_data::freehand_path_data_of;
use draw_engine::scene::rig::ink_of;
use draw_engine::*;

/// A stroke drawn through `places`, in as many moves of the pointer as `moves` says for
/// a side that long.
fn drawn_in(
    places: &[[f64; 2]],
    width: f64,
    smoothing: f64,
    moves: impl Fn(f64) -> u32,
) -> DrawElement {
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(DrawElementStylePatch {
        stroke_width: Some(width),
        ..Default::default()
    });
    engine.set_pen_smoothing(smoothing);
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(places[0][0], places[0][1], false, false);
    for pair in places.windows(2) {
        let (dx, dy) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
        let moves = moves(dx.hypot(dy)).max(1);
        for i in 1..=moves {
            let t = f64::from(i) / f64::from(moves);
            engine.move_pointer(pair[0][0] + dx * t, pair[0][1] + dy * t, false, false);
        }
    }
    engine.end_pointer();
    engine.get_scene().pop().expect("a stroke")
}

/// The same with moves of `step` pixels.
fn drawn(places: &[[f64; 2]], step: f64, width: f64, smoothing: f64) -> DrawElement {
    drawn_in(places, width, smoothing, |long| {
        (long / step).round() as u32
    })
}

/// A V whose arms are `arm` long and turn by `turn` degrees at its point.
fn vee(arm: f64, turn: f64) -> [[f64; 2]; 3] {
    let (sin, cos) = turn.to_radians().sin_cos();
    [
        [300.0 - arm, 300.0],
        [300.0, 300.0],
        [300.0 + arm * cos, 300.0 + arm * sin],
    ]
}

/// The line through `points` as the ink follows it: curved from half way along one step to
/// half way along the next, and straight through a corner. In short straight steps.
fn line_of(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let turns = corners(points);
    let mid = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut line = vec![points[0]];
    for i in 1..points.len() - 1 {
        let (from, at, to) = (
            mid(points[i - 1], points[i]),
            points[i],
            mid(points[i], points[i + 1]),
        );
        let (a, b) = (
            [at[0] - from[0], at[1] - from[1]],
            [to[0] - at[0], to[1] - at[1]],
        );
        let turn = (a[0] * b[1] - a[1] * b[0])
            .atan2(a[0] * b[0] + a[1] * b[1])
            .to_degrees();
        if turns[i] || turn.abs() > 120.0 {
            line.extend([from, at, to]);
            continue;
        }
        line.extend((0..=16).map(|step| {
            let t = f64::from(step) / 16.0;
            let (p, q) = (
                [from[0] + a[0] * t, from[1] + a[1] * t],
                [at[0] + b[0] * t, at[1] + b[1] * t],
            );
            [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
        }));
    }
    line.push(points[points.len() - 1]);
    line
}

fn length(line: &[[f64; 2]]) -> f64 {
    line.windows(2)
        .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
        .sum()
}

fn away(line: &[[f64; 2]], at: [f64; 2]) -> f64 {
    line.windows(2)
        .map(|s| {
            let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let t = ((at[0] - s[0][0]) * dx + (at[1] - s[0][1]) * dy)
                / (dx * dx + dy * dy).max(f64::MIN_POSITIVE);
            let t = t.clamp(0.0, 1.0);
            (s[0][0] + t * dx - at[0]).hypot(s[0][1] + t * dy - at[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// How much `path` fills, by the rule a canvas fills by, on lines `apart` from each other.
fn filled(path: &[[f64; 2]], apart: f64) -> f64 {
    let top = path.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let bottom = path.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let mut total = 0.0;
    let mut y = top + apart / 2.0;
    while y < bottom {
        let mut cuts: Vec<(f64, i32)> = Vec::new();
        for (index, a) in path.iter().enumerate() {
            let b = path[(index + 1) % path.len()];
            if (a[1] <= y) != (b[1] <= y) {
                let x = a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                cuts.push((x, if b[1] > a[1] { 1 } else { -1 }));
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in cuts.windows(2) {
            winding += pair[0].1;
            if winding != 0 {
                total += (pair[1].0 - pair[0].0) * apart;
            }
        }
        y += apart;
    }
    total
}

/// The ink of `stroke` at `zoom`, and how much more or less of it there is than a line of
/// its length and width with round ends has: 0 for as much.
fn ink_and_excess(stroke: &DrawElement, zoom: f64) -> (Vec<[f64; 2]>, f64) {
    let width = stroke.stroke_width;
    let data = freehand_path_data_of(ink_of(stroke), width, 1.0, zoom).expect("ink");
    let ink = steps_of(&data);
    let whole = length(&line_of(stroke.points.as_deref().unwrap())) * width
        + std::f64::consts::PI * width * width / 4.0;
    let apart = (width / 40.0).min(0.1);
    let excess = filled(&ink, apart) / whole - 1.0;
    (ink, excess)
}

const SMOOTHINGS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];

/// At the default settings, first: what she met.
#[test]
fn a_v_drawn_quickly_has_no_wedge_at_its_point() {
    let places = [[300.0, 120.0], [480.0, 210.0], [750.0, 90.0]];
    for moves in [1, 3, 4, 5, 6, 8, 10, 14, 20] {
        let (_, excess) = ink_and_excess(&drawn_in(&places, 2.0, 0.5, |_| moves), 1.0);
        assert!(
            excess.abs() < 0.03,
            "{moves} moves a side: {:.0} % too much ink",
            excess * 100.0
        );
    }
}

/// Over how fast the hand goes, how sharply it turns, how wide the line is and how much it
/// is smoothed: the ink of a line of one width, and none of it off the line.
#[test]
fn an_even_line_has_the_ink_of_its_length_and_width() {
    let mut worst = (0.0, String::new());
    for step in [3.0, 8.0, 20.0, 34.0, 60.0] {
        for turn in [15.0, 35.0, 60.0, 90.0, 120.0, 150.0, -60.0, -120.0] {
            for width in [0.5, 1.0, 2.0, 4.0, 12.0] {
                for smoothing in SMOOTHINGS {
                    let stroke = drawn(&vee(180.0, turn), step, width, smoothing);
                    let (ink, excess) = ink_and_excess(&stroke, 1.0);
                    let what = format!(
                        "{step} px a move, {turn} degrees, {width} wide, smoothing {smoothing}"
                    );
                    // A wide line's own sides overlap inside a sharp turn, once for ever.
                    let turned = width * width * (turn.abs().to_radians() / 2.0).tan();
                    let own = turned / (360.0 * width);
                    assert!(excess < 0.03, "{what}: {:.1} % too much", excess * 100.0);
                    assert!(excess > -0.03 - own, "{what}: {:.1} %", excess * 100.0);
                    if excess > worst.0 {
                        worst = (excess, what.clone());
                    }
                    let line = line_of(stroke.points.as_deref().unwrap());
                    for at in &ink {
                        let off = away(&line, *at) - width / 2.0;
                        assert!(off < 0.75, "{what}: ink {off:.2} px off the line at {at:?}");
                    }
                }
            }
        }
    }
    println!("the most over: {worst:?}");
}

/// Everything within the line's own width is inked, whatever the hand did: a scribble's
/// sides cross themselves and each other, and no hole opens between them.
#[test]
fn a_scribble_has_no_holes_and_no_webs() {
    let mut random = Draws(7);
    for round in 0..24 {
        let places: Vec<[f64; 2]> = (0..9)
            .map(|_| [random.between(40.0, 160.0), random.between(40.0, 160.0)])
            .collect();
        let width = [1.5, 4.0, 12.0, 30.0][round % 4];
        let step = [4.0, 15.0, 40.0][round % 3];
        let stroke = drawn(&places, step, width, SMOOTHINGS[round % 4]);
        let zoom = [1.0, 4.0][round / 4 % 2];
        let (ink, _) = ink_and_excess(&stroke, zoom);
        let line = line_of(stroke.points.as_deref().unwrap());
        let slack = 0.75 / zoom;
        for x in -20..90 {
            for y in -20..90 {
                let at = [f64::from(x) * 2.03, f64::from(y) * 2.03];
                let off = away(&line, at) - width / 2.0;
                if off.abs() > slack {
                    assert_eq!(
                        inked(&ink, at),
                        off < 0.0,
                        "scribble {round}, {width} wide: {at:?} is {off:.2} past the edge"
                    );
                }
            }
        }
    }
}

/// Checks the ink of a line `width` wide through `points`: everything nearer the line than
/// half of it less `slack` is inked, and nothing further than half of it and `slack`.
fn as_wide_as_it_says(points: &[[f64; 2]], width: f64, slack: f64) {
    let ink = Ink {
        variability: Some(Variability::Constant),
        ..Ink::of(points)
    };
    let path = steps_of(&freehand_path_data_of(ink, width, 1.0, 4.0).expect("ink"));
    let line = line_of(points);
    let [min_x, min_y, max_x, max_y] = draw_engine::freehand::points_bounds(points);
    let steps = |from: f64, to: f64| {
        let from = from - width;
        (0..((to + width - from) * 2.0) as u32).map(move |i| from + f64::from(i) / 2.0)
    };
    for x in steps(min_x, max_x) {
        for y in steps(min_y, max_y) {
            let off = away(&line, [x, y]) - width / 2.0;
            if off.abs() > slack {
                assert_eq!(
                    inked(&path, [x, y]),
                    off < 0.0,
                    "{width} wide: [{x}, {y}] is {off:.2} past the edge"
                );
            }
        }
    }
}

/// A hand that stopped at a bend and went on fast: a short step into it and a long one out.
/// The outside of such a bend is not one curve, and laid as one it was flat by a seventh of
/// the pen.
#[test]
fn a_bend_between_a_short_step_and_a_long_one_is_as_wide_as_the_rest() {
    for turn in [30.0_f64, 45.0, 58.0] {
        // Turning a little before and after it, as a hand does: straight either side, the
        // bend would be a corner, which is another matter.
        let mut points = vec![[0.0, 0.0]];
        let mut heading = 0.0_f64;
        for (step, then) in [(80.0, 12.0), (2.0, turn), (80.0, 12.0), (60.0, 0.0)] {
            let [x, y] = points[points.len() - 1];
            points.push([x + step * heading.cos(), y + step * heading.sin()]);
            heading += f64::to_radians(then);
        }
        assert!(!corners(&points).contains(&true), "{turn}");
        for width in [8.0, 24.0, 48.0] {
            as_wide_as_it_says(&points, width, 0.3);
            let back: Vec<[f64; 2]> = points.iter().rev().copied().collect();
            as_wide_as_it_says(&back, width, 0.3);
        }
    }
}

/// A pen wider than the steps it was moved by, turned tighter than it is wide: its inner
/// side goes back on itself, wholly or at one end, and has to do it without a hole. The
/// worst of 12,000 random ones for each thing `lay_curve` does about it.
#[test]
fn a_wide_pen_turned_in_little_room_has_no_hole() {
    let strokes: [(f64, &[[f64; 2]]); 3] = [
        (
            44.5,
            &[
                [0.0, 0.0],
                [2.6, 2.9],
                [3.5, 3.8],
                [2.9, 5.6],
                [-7.3, 8.5],
                [-7.9, 8.3],
                [-30.9, 10.8],
                [-32.3, 9.1],
            ],
        ),
        (
            46.9,
            &[
                [0.0, 0.0],
                [4.0, 8.9],
                [-9.3, 32.0],
                [-39.5, 29.1],
                [-64.8, 17.1],
                [-65.2, 13.7],
            ],
        ),
        (
            43.3,
            &[
                [0.0, 0.0],
                [4.8, -19.0],
                [-2.2, -44.6],
                [16.3, -24.0],
                [36.2, -16.5],
                [21.2, -15.6],
                [20.5, -14.4],
                [4.3, -10.6],
            ],
        ),
    ];
    for (width, points) in strokes {
        as_wide_as_it_says(points, width, 0.3);
    }
}

/// A pen that pressed the same all the way, and the row set to Variable: one width too, by
/// another law, and the same corner.
#[test]
fn a_pressed_line_has_no_wedge_either() {
    for step in [15.0, 34.0, 60.0] {
        let mut stroke = drawn(&vee(180.0, 35.0), step, 4.0, 0.5);
        let points = stroke.points.clone().unwrap();
        stroke.pressures = Some(vec![1.0; points.len()]);
        stroke.stroke_options = Some(draw_engine::scene::StrokeOptions {
            variability: Variability::Variable,
        });
        let (_, excess) = ink_and_excess(&stroke, 1.0);
        assert!(excess.abs() < 0.03, "{step}: {:.1} %", excess * 100.0);
    }
}

/// Lighter in the middle is thinner there, on both sides alike, and each end is as wide as
/// it was pressed.
#[test]
fn a_pressed_line_is_as_wide_as_it_was_pressed() {
    let points: Vec<[f64; 2]> = (0..=40).map(|i| [5.0 * f64::from(i), 0.0]).collect();
    let pressures: Vec<f64> = (0..=40)
        .map(|i| (f64::from(i) / 20.0 - 1.0).abs())
        .collect();
    let ink = Ink {
        pressed: draw_engine::freehand::Pressed {
            own: &pressures,
            ..Default::default()
        },
        variability: Some(Variability::Variable),
        ..Ink::of(&points)
    };
    let path = steps_of(&freehand_path_data_of(ink, 10.0, 1.0, 4.0).expect("ink"));
    for (x, half) in [(0.5, 4.93), (50.0, 3.5), (100.0, 2.0), (150.0, 3.5)] {
        for side in [1.0, -1.0] {
            assert!(inked(&path, [x, side * (half - 0.15)]), "at {x}");
            assert!(!inked(&path, [x, side * (half + 0.15)]), "at {x}");
        }
    }
}
