//! A freehand stroke made of straight runs keeps its corners.
//!
//! The oracle fills a freedraw from the outline `perfect-freehand` gives it, smoothed
//! through the half-way points of that outline (`getSvgPathFromStroke`,
//! `packages/element/src/shape.ts@1118751f:1323-1344`), and that outline is dense — a point
//! every half a nib or so (`getStroke(..., { smoothing: 0.5 })`, `:1236-1244`) — so the
//! smoothing rounds a corner off by a pixel. Ours is simplified to what the zoom can show
//! first (`render/path_data.rs`), and a curve through the half-way points of *that*
//! rounds a point off by as much as its neighbours are far: a square came out a cushion,
//! each side of its line cut from the middle of one side to the middle of the next, and
//! the two sides of the line — simplified apart — kept different points, so the line was
//! thick in some places and thin in others. The colour inside it, a spline through the
//! same few points (`:580-581, 978-989`), bulged past the line at every corner.
//!
//! So a corner is found (`freehand::corners`), kept on both sides of the line and in the
//! colour's curve, and gone through. And a stroke with no corner — everything a hand
//! draws — is exactly what it was, which the first test holds to the letter.

mod common;
use common::*;
use draw_engine::freehand::{self, corners, stroke_outline, stroke_outline_corners, THINNING};
use draw_engine::render::deep::{smooth_closed_steps, smooth_closed_steps_cornered, Step};
use draw_engine::render::path_data::{
    decimals_for, freehand_outline, freehand_path_data, freehand_shape, lod_level, lod_tolerance,
    simplify, simplify_keeping, smooth_closed_corners_at, smooth_closed_outline_at,
};
use draw_engine::render::shape::{element_drawable, runs_between_corners};
use draw_engine::*;
use draw_rough::ops::{Op, OpSetKind};

/// How far apart a pen that draws along straight runs leaves its samples.
const STEP: f64 = 6.0;

/// The pen's path round `places`: straight runs, a sample every [`STEP`], ending where it
/// began. What a script's pen writes.
fn runs(places: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for (index, from) in places.iter().enumerate() {
        let to = places[(index + 1) % places.len()];
        let length = (to[0] - from[0]).hypot(to[1] - from[1]);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (length / STEP).ceil().max(1.0) as usize;
        for step in 0..steps {
            #[allow(clippy::cast_precision_loss)]
            let t = step as f64 / steps as f64;
            out.push([
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            ]);
        }
    }
    out.push(places[0]);
    out
}

/// A square 120 on a side, drawn from its top-left corner.
fn square() -> Vec<[f64; 2]> {
    runs(&[[0.0, 0.0], [120.0, 0.0], [120.0, 120.0], [0.0, 120.0]])
}

/// A circle of `count` samples and a last one on the first: a curve, however few.
fn circle(radius: f64, count: u32) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = (0..count)
        .map(|step| {
            let angle = std::f64::consts::TAU * f64::from(step) / f64::from(count);
            [radius + radius * angle.cos(), radius + radius * angle.sin()]
        })
        .collect();
    points.push(points[0]);
    points
}

/// A wave: a smooth open stroke, dense.
fn wave() -> Vec<[f64; 2]> {
    (0..120)
        .map(|step| {
            let t = f64::from(step);
            [t * 4.0, (t * 0.12).sin() * 30.0]
        })
        .collect()
}

/// A box 200 by 160 round which a hand goes.
fn box_path() -> Vec<[f64; 2]> {
    runs(&[
        [100.0, 100.0],
        [300.0, 100.0],
        [300.0, 260.0],
        [100.0, 260.0],
    ])
}

/// What a hand draws round it now: the engine's own pencil, a mouse's.
fn drawn_by_hand() -> Vec<[f64; 2]> {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Freedraw);
    let path = box_path();
    engine.begin_pointer(path[0][0], path[0][1], false, false);
    for point in &path[1..] {
        engine.move_pointer(point[0], point[1], false, false);
    }
    engine.end_pointer();
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.kind == DrawElementType::Freedraw)
        .and_then(|element| element.points)
        .expect("a stroke")
}

/// What the pencil stored for it until 2026-12-30, and boards hold: half way to the pointer
/// at every move, the last included — its corners spread over a few samples, and its end
/// short of its start.
fn drawn_by_hand_before() -> Vec<[f64; 2]> {
    let path = box_path();
    let mut points = vec![path[0]];
    for at in &path[1..] {
        points.push(freehand::streamline(points[points.len() - 1], *at, 0.5));
    }
    points
}

/// The outline of a stroke **as it was** before a corner was anything: transcribed from
/// `freehand::stroke_outline` as it stood, so that "unchanged" is held against what the
/// code did and not against what it does.
fn outline_as_it_was(points: &[[f64; 2]], size: f64, thinning: f64) -> Vec<[f64; 2]> {
    if points.len() < 2 {
        return Vec::new();
    }
    let mut left: Vec<[f64; 2]> = Vec::new();
    let mut right: Vec<[f64; 2]> = Vec::new();
    for (i, &[x, y]) in points.iter().enumerate() {
        let previous = points[i.saturating_sub(1)];
        let next = points[(i + 1).min(points.len() - 1)];
        let (dx, dy) = (next[0] - previous[0], next[1] - previous[1]);
        let length = dx.hypot(dy);
        if length < f64::EPSILON {
            continue;
        }
        let speed = (x - previous[0]).hypot(y - previous[1]);
        let radius = freehand::radius_at(size, speed, thinning);
        let (nx, ny) = (-dy / length * radius, dx / length * radius);
        left.push([x + nx, y + ny]);
        right.push([x - nx, y - ny]);
    }
    if left.is_empty() {
        return Vec::new();
    }
    right.reverse();
    left.extend(right);
    left
}

/// The path a stroke was filled from, as it was: that outline, simplified to the zoom and
/// smoothed through its half-way points.
fn path_as_it_was(points: &[[f64; 2]], width: f64, detail: f64) -> String {
    let outline = outline_as_it_was(points, width, THINNING);
    let level = lod_level(detail);
    let simplified = simplify(&outline, lod_tolerance(level));
    let shape = if simplified.len() >= 3 {
        simplified
    } else {
        outline
    };
    smooth_closed_outline_at(&shape, decimals_for(level))
}

#[test]
fn a_stroke_with_no_corner_is_drawn_exactly_as_it_was() {
    let strokes: Vec<(&str, Vec<[f64; 2]>)> = vec![
        ("a wave", wave()),
        ("a circle of six samples", circle(3.0, 6)),
        ("a circle of eight", circle(4.0, 8)),
        ("a circle of twelve", circle(20.0, 12)),
        ("a circle of sixty", circle(80.0, 60)),
        ("a box drawn by hand", drawn_by_hand_before()),
        ("two points", vec![[0.0, 0.0], [40.0, 10.0]]),
    ];
    for (what, points) in &strokes {
        assert!(
            !corners(points).contains(&true),
            "{what} has a corner at {:?}",
            corners(points)
                .iter()
                .enumerate()
                .filter(|(_, corner)| **corner)
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        );
        for width in [1.0, 2.0, 4.0] {
            // The outline, point for point.
            let (outline, marks) = stroke_outline_corners(points, width, THINNING);
            assert_eq!(
                outline,
                outline_as_it_was(points, width, THINNING),
                "{what}"
            );
            assert_eq!(stroke_outline(points, width, THINNING), outline, "{what}");
            assert_eq!(marks, vec![false; outline.len()], "{what}");
            // And what the painter fills, character for character, at every zoom.
            for detail in [0.1, 0.5, 1.0, 2.0, 8.0] {
                assert_eq!(
                    freehand_path_data(points, width, 1.0, detail).expect("a path"),
                    path_as_it_was(points, width, detail),
                    "{what}, {width} wide, at {detail}"
                );
                let (kept, _) = freehand_outline(points, width, 1.0, detail);
                let shape = freehand_shape(points, width, 1.0, detail);
                assert_eq!(shape.outline, kept);
                assert_eq!(shape.corners, vec![false; kept.len()], "{what}");
            }
        }
    }
}

/// A box drawn now goes as far to the pointer at each move as the oracle's line does, and
/// turns each corner at one sample: they are drawn sharp, where the box above comes out with
/// round ones. A change a person sees, on new strokes only. At a mouse's smoothing the
/// corner is still cut by most of a step, 4.4 units of the 6 here.
#[test]
fn a_box_drawn_by_hand_now_has_its_corners() {
    let points = drawn_by_hand();
    let found = corner_indices(&points);
    let turned: Vec<[f64; 2]> = found.iter().map(|index| points[*index]).collect();
    // The box is 200 by 160 from its first corner: each corner within a step of its own.
    for corner in [[0.0, 0.0], [200.0, 0.0], [200.0, 160.0], [0.0, 160.0]] {
        let near = turned
            .iter()
            .map(|at| (at[0] - corner[0]).hypot(at[1] - corner[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(near < STEP, "no corner at {corner:?}: {turned:?}");
    }
    assert_eq!(found.len(), 5, "four, and the first again where it closes");
}

fn corner_indices(points: &[[f64; 2]]) -> Vec<usize> {
    corners(points)
        .iter()
        .enumerate()
        .filter(|(_, corner)| **corner)
        .map(|(index, _)| index)
        .collect()
}

#[test]
fn a_corner_is_two_straight_runs_meeting_and_never_a_curve_with_few_samples() {
    assert_close(freehand::CORNER_TURN_DEG, 50.0);
    // A square: its four corners. The loop's last sample is its first, and says the same.
    let s = square();
    assert_eq!(s.len(), 81);
    assert_eq!(corner_indices(&s), [0, 20, 40, 60, 80]);
    // Drawn from the middle of a side: the same four, wherever the pen began.
    let from_mid = runs(&[
        [60.0, 0.0],
        [120.0, 0.0],
        [120.0, 120.0],
        [0.0, 120.0],
        [0.0, 0.0],
    ]);
    assert_eq!(corner_indices(&from_mid), [10, 30, 50, 70]);
    // An open L: the one bend, and never an end.
    let ell: Vec<[f64; 2]> = runs(&[[0.0, 0.0], [60.0, 0.0], [60.0, 60.0]])
        .into_iter()
        .take(21)
        .collect();
    assert_eq!(corner_indices(&ell), [10]);
    // The teeth of a zigzag, acute and obtuse alike.
    let saw = runs(&[
        [0.0, 0.0],
        [30.0, 60.0],
        [60.0, 0.0],
        [90.0, 60.0],
        [120.0, 0.0],
        [120.0, 90.0],
        [0.0, 90.0],
    ]);
    assert_eq!(corner_indices(&saw).len(), 8, "seven corners, and the join");

    // A curve drawn with few samples turns as far at every one of them: no corner.
    for count in [5, 6, 7, 8, 12] {
        assert_eq!(
            corner_indices(&circle(10.0, count)),
            [] as [usize; 0],
            "a circle of {count} samples"
        );
    }
    // A bend a hand makes is spread over a few samples: a curve, as it always was.
    let spread = vec![
        [0.0, 0.0],
        [10.0, 0.0],
        [20.0, 0.0],
        [29.0, 4.0],
        [35.0, 12.0],
        [37.0, 22.0],
        [37.0, 32.0],
        [37.0, 42.0],
    ];
    assert_eq!(corner_indices(&spread), [] as [usize; 0]);
    // A line drawn out and back doubles back on itself: no corner at its far end.
    let out_and_back = vec![
        [0.0, 0.0],
        [10.0, 0.0],
        [20.0, 0.0],
        [30.0, 0.0],
        [20.0, 0.2],
        [10.0, 0.2],
        [0.0, 0.2],
    ];
    assert_eq!(corner_indices(&out_and_back), [] as [usize; 0]);

    // How far it has to turn: 45° is a bend, 60° is a corner.
    let bend = |degrees: f64| -> Vec<[f64; 2]> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut points: Vec<[f64; 2]> = (0..=5).map(|i| [f64::from(i) * 6.0, 0.0]).collect();
        points.extend((1..=5).map(|i| {
            let along = f64::from(i) * 6.0;
            [30.0 + along * cos, along * sin]
        }));
        points
    };
    assert_eq!(corner_indices(&bend(45.0)), [] as [usize; 0]);
    assert_eq!(corner_indices(&bend(60.0)), [5]);
    assert_eq!(corner_indices(&bend(150.0)), [5]);

    // A loop whose pen came back a little off and was put on its first point: the sample
    // before the join turns too, and the join is a corner all the same.
    let mut off = square();
    let last = off.len() - 2;
    off[last] = [0.9, 6.3];
    assert_eq!(corner_indices(&off), [0, 20, 40, 60, 80]);

    // Too few points to turn at all.
    assert_eq!(corners(&[]), [] as [bool; 0]);
    assert_eq!(corners(&[[0.0, 0.0], [5.0, 5.0]]), [false, false]);
}

/// A path as the painter is handed it, flattened: `M`, `Q`, `L` and `Z`, each curve in
/// sixteen pieces.
fn flattened(data: &str) -> Vec<[f64; 2]> {
    let mut numbers: Vec<f64> = Vec::new();
    let mut commands: Vec<(char, usize)> = Vec::new();
    let mut token = String::new();
    let flush = |token: &mut String, numbers: &mut Vec<f64>| {
        if !token.is_empty() {
            numbers.push(token.parse().expect("a number"));
            token.clear();
        }
    };
    for character in data.chars() {
        match character {
            'M' | 'Q' | 'L' | 'Z' => {
                flush(&mut token, &mut numbers);
                commands.push((character, numbers.len()));
            }
            ' ' => flush(&mut token, &mut numbers),
            other => token.push(other),
        }
    }
    flush(&mut token, &mut numbers);
    let mut path: Vec<[f64; 2]> = Vec::new();
    for (command, at) in commands {
        match command {
            'M' | 'L' => path.push([numbers[at], numbers[at + 1]]),
            'Q' => {
                let from = *path.last().expect("a pen");
                let control = [numbers[at], numbers[at + 1]];
                let to = [numbers[at + 2], numbers[at + 3]];
                for step in 1..=16 {
                    let t = f64::from(step) / 16.0;
                    let mt = 1.0 - t;
                    path.push([
                        mt * mt * from[0] + 2.0 * mt * t * control[0] + t * t * to[0],
                        mt * mt * from[1] + 2.0 * mt * t * control[1] + t * t * to[1],
                    ]);
                }
            }
            _ => {}
        }
    }
    path
}

/// Whether `point` is ink: inside the closed path, by the winding rule a canvas fills by.
fn is_ink(path: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut winding = 0;
    for index in 0..path.len() {
        let (a, b) = (path[index], path[(index + 1) % path.len()]);
        let side = (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0]);
        if a[1] <= point[1] {
            if b[1] > point[1] && side > 0.0 {
                winding += 1;
            }
        } else if b[1] <= point[1] && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

fn nearest(path: &[[f64; 2]], to: [f64; 2]) -> f64 {
    path.iter()
        .map(|p| (p[0] - to[0]).hypot(p[1] - to[1]))
        .fold(f64::INFINITY, f64::min)
}

/// The square's corners are on its outline, and its line is as wide from one corner to
/// the next as a line is — at the zoom it is drawn at, further out, and at depth.
#[test]
fn a_squares_corners_are_on_its_outline_and_its_sides_are_straight() {
    let width = 4.0;
    // The nib's half-width where the pen moves a step a sample (`freehand::radius_at`).
    let radius = freehand::radius_at(width, STEP, THINNING);
    let corners_of_it = [[0.0, 0.0], [120.0, 0.0], [120.0, 120.0], [0.0, 120.0]];
    for (scale, detail) in [(1.0, 1.0), (1.0, 0.25), (1.0, 4.0), (100.0, 0.01)] {
        let points: Vec<[f64; 2]> = square()
            .into_iter()
            .map(|p| [p[0] * scale, p[1] * scale])
            .collect();
        let why = format!("made at {scale}, seen at {detail}");
        let shape = freehand_shape(&points, width * scale, scale, detail);
        assert_close(shape.scale, scale);
        // The outline is the 100% stroke's (`freehand_outline`): in the square's own units.
        let path =
            flattened(&freehand_path_data(&points, width * scale, scale, detail).expect("a path"));
        for corner in corners_of_it {
            // The ink reaches the corner: its outline is a nib's half-width from it. Cut
            // from the middle of one side to the middle of the next it passed 21 away.
            assert!(
                nearest(&path, corner) <= radius + 0.05,
                "{why}: the outline passes {} from the corner {corner:?}",
                nearest(&path, corner)
            );
            let outer = [
                corner[0] + (corner[0] - 60.0).signum() * radius * 0.6,
                corner[1] + (corner[1] - 60.0).signum() * radius * 0.6,
            ];
            assert!(is_ink(&path, corner), "{why}: no ink on {corner:?}");
            assert!(is_ink(&path, outer), "{why}: no ink at {outer:?}");
        }
        // Along every side, corner to corner: ink on the line and half a nib either side
        // of it, paper a nib and a half away on both — the same width all the way.
        for side in 0..4 {
            let (from, to) = (corners_of_it[side], corners_of_it[(side + 1) % 4]);
            let along = [(to[0] - from[0]) / 120.0, (to[1] - from[1]) / 120.0];
            let across = [-along[1], along[0]];
            for step in 1..40 {
                let at = f64::from(step) * 3.0;
                // Not within a nib's width of a corner, where the next side's ink is.
                if !(2.0 * width..=120.0 - 2.0 * width).contains(&at) {
                    continue;
                }
                let on = [from[0] + along[0] * at, from[1] + along[1] * at];
                let off = |by: f64| [on[0] + across[0] * by, on[1] + across[1] * by];
                assert!(is_ink(&path, on), "{why}: a gap in side {side} at {at}");
                for sign in [-1.0, 1.0] {
                    assert!(
                        is_ink(&path, off(sign * radius * 0.5)),
                        "{why}: side {side} is thin at {at}"
                    );
                    assert!(
                        !is_ink(&path, off(sign * radius * 1.6)),
                        "{why}: side {side} is thick at {at}"
                    );
                }
            }
        }
        // Both points of each corner — one each side of the line — are kept, as corners.
        assert_eq!(
            shape.corners.iter().filter(|corner| **corner).count(),
            10,
            "{why}: four corners and the join, each on both sides"
        );
    }
}

#[test]
fn a_corner_is_never_simplified_away_and_nothing_else_is_kept_for_it() {
    let line: Vec<[f64; 2]> = (0..50).map(|i| [f64::from(i), 0.0]).collect();
    // Nothing marked: exactly what `simplify` keeps.
    let (kept, marks) = simplify_keeping(&line, 0.1, &[]);
    assert_eq!(kept, simplify(&line, 0.1));
    assert_eq!(marks, [false, false]);
    // One marked in the middle of a straight run: kept, and told.
    let mut marked = vec![false; 50];
    marked[20] = true;
    let (kept, marks) = simplify_keeping(&line, 0.1, &marked);
    assert_eq!(kept, [[0.0, 0.0], [20.0, 0.0], [49.0, 0.0]]);
    assert_eq!(marks, [false, true, false]);
    // On a wobbling line the stretches either side of it are simplified by themselves:
    // it is kept, and nothing strays further from what is kept than the tolerance.
    let wobble: Vec<[f64; 2]> = (0..200)
        .map(|i| {
            let t = f64::from(i);
            [t, (t * 0.2).sin() * 3.0]
        })
        .collect();
    let mut marked = vec![false; 200];
    marked[101] = true;
    let (kept, marks) = simplify_keeping(&wobble, 0.5, &marked);
    assert!(kept.len() < wobble.len() / 3, "{} kept", kept.len());
    let at = kept.iter().position(|p| *p == wobble[101]).expect("kept");
    assert_eq!(
        marks.iter().position(|mark| *mark),
        Some(at),
        "the one marked point, told where it is"
    );
    assert_eq!(marks.iter().filter(|mark| **mark).count(), 1);
    for p in &wobble {
        let nearest = kept
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy))
                    .clamp(0.0, 1.0);
                (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1])
            })
            .fold(f64::INFINITY, f64::min);
        assert!(nearest <= 0.5 + 1e-9, "{p:?} strayed {nearest}");
    }
    // No tolerance: everything, with its marks.
    let (all, marks) = simplify_keeping(&line[..3], 0.0, &[false, true, false]);
    assert_eq!(all.len(), 3);
    assert_eq!(marks, [false, true, false]);
}

#[test]
fn a_corner_is_gone_through_and_everything_else_is_smoothed_as_it_was() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    assert_eq!(
        smooth_closed_corners_at(&outline, &[], 2),
        smooth_closed_outline_at(&outline, 2)
    );
    assert_eq!(
        smooth_closed_corners_at(&outline, &[false; 4], 2),
        "M0 0Q10 0 10 5Q10 10 5 10Q0 10 0 5Z"
    );
    // The second point a corner: straight into it, and straight out to the half-way point.
    assert_eq!(
        smooth_closed_corners_at(&outline, &[false, true, false, false], 2),
        "M0 0L10 0L10 5Q10 10 5 10Q0 10 0 5Z"
    );
    // The painter of a stroke far larger than the canvas goes through it the same way.
    assert_eq!(
        smooth_closed_steps_cornered(&outline, &[]),
        smooth_closed_steps(&outline)
    );
    let steps = smooth_closed_steps_cornered(&outline, &[false, true, false, false]);
    assert_eq!(steps[0], Step::Move([0.0, 0.0]));
    assert_eq!(steps[1], Step::Line([10.0, 0.0]));
    assert_eq!(steps[2], Step::Line([10.0, 5.0]));
    assert!(matches!(steps[3], Step::Cubic(..)));
    assert_eq!(steps.len(), smooth_closed_steps(&outline).len() + 1);
}

#[test]
fn a_line_is_cut_into_runs_at_its_corners() {
    let s = square();
    let simplified = simplify_keeping(&s, 0.75, &corners(&s));
    assert_eq!(simplified.0.len(), 5, "its corners, and the join");
    let around = runs_between_corners(&simplified.0, &simplified.1);
    assert_eq!(
        around,
        [
            vec![[0.0, 0.0], [120.0, 0.0]],
            vec![[120.0, 0.0], [120.0, 120.0]],
            vec![[120.0, 120.0], [0.0, 120.0]],
            vec![[0.0, 120.0], [0.0, 0.0]],
        ]
    );
    // Begun in the middle of a side: taken round from its first corner, so no run goes
    // through the place the pen happened to start.
    let points = [
        [60.0, 0.0],
        [120.0, 0.0],
        [120.0, 120.0],
        [0.0, 120.0],
        [0.0, 0.0],
        [60.0, 0.0],
    ];
    let marks = [false, true, true, true, true, false];
    let around = runs_between_corners(&points, &marks);
    assert_eq!(around.len(), 4);
    assert_eq!(around[0], [[120.0, 0.0], [120.0, 120.0]]);
    assert_eq!(around[3], [[0.0, 0.0], [60.0, 0.0], [120.0, 0.0]]);
    // An open line: its ends end a run as a corner does.
    let open = [[0.0, 0.0], [30.0, 0.0], [60.0, 0.0], [60.0, 60.0]];
    assert_eq!(
        runs_between_corners(&open, &[false, false, true, false]),
        [
            vec![[0.0, 0.0], [30.0, 0.0], [60.0, 0.0]],
            vec![[60.0, 0.0], [60.0, 60.0]],
        ]
    );
    // No corner: one run, the whole of it.
    assert_eq!(runs_between_corners(&open, &[]), [open.to_vec()]);
}

/// A freehand loop at (`x`, `y`) through `points`, with a colour.
fn loop_of(points: Vec<[f64; 2]>) -> DrawElement {
    let bounds = freehand::points_bounds(&points);
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: bounds[2] - bounds[0],
            height: bounds[3] - bounds[1],
        },
    );
    element.points = Some(points);
    element.background_color = "#ffc9c9".into();
    element.seed = 7;
    element
}

/// Every point of `kind`'s sets in a drawable, controls of its curves included: a curve
/// lies inside the box of its ends and controls.
fn reach_of(element: &DrawElement, kind: OpSetKind) -> [f64; 4] {
    let drawable = element_drawable(element).expect("a fill");
    let mut reach = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut any = false;
    for set in drawable.sets.iter().filter(|set| set.kind == kind) {
        for op in &set.ops {
            let data: &[f64] = match op {
                Op::Move(d) | Op::LineTo(d) => d,
                Op::BCurveTo(d) => d,
            };
            for pair in data.chunks(2) {
                reach[0] = reach[0].min(pair[0]);
                reach[1] = reach[1].min(pair[1]);
                reach[2] = reach[2].max(pair[0]);
                reach[3] = reach[3].max(pair[1]);
                any = true;
            }
        }
    }
    assert!(any, "no {kind:?} set");
    reach
}

/// The colour inside a loop made of straight runs stays inside its line. A spline through
/// its corners bulged a tenth of a side past each of them.
#[test]
fn the_colour_of_a_cornered_loop_stays_inside_its_line() {
    let mut house = loop_of(square());
    // No sketchiness: the colour is laid exactly along the line, and its reach is the
    // square's own.
    house.roughness = 0.0;
    house.fill_style = FillStyle::Solid;
    let reach = reach_of(&house, OpSetKind::FillPath);
    for (got, want) in reach.iter().zip([0.0, 0.0, 120.0, 120.0]) {
        assert!(
            (got - want).abs() < 0.01,
            "the colour reaches {reach:?}, round a square from 0 to 120"
        );
    }
    // Only the colour: the ink is the stroke's own outline, never a rough line.
    let drawable = element_drawable(&house).expect("a fill");
    assert!(drawable.sets.iter().all(|set| set.kind != OpSetKind::Path));
    // A hatching is drawn inside the same line.
    house.fill_style = FillStyle::Hachure;
    let reach = reach_of(&house, OpSetKind::FillSketch);
    assert!(
        reach[0] > -1.0 && reach[1] > -1.0 && reach[2] < 121.0 && reach[3] < 121.0,
        "the hatching reaches {reach:?}"
    );
    // Sketchy, as a marker is, a hatching strays by what rough strays by and no further: a
    // few units, where the spline's bulge was twelve.
    house.roughness = 1.0;
    let reach = reach_of(&house, OpSetKind::FillSketch);
    assert!(
        reach[0] > -5.0 && reach[1] > -5.0 && reach[2] < 125.0 && reach[3] < 125.0,
        "the sketched hatching reaches {reach:?}"
    );
    // A solid colour is not sketched, whatever the Sloppiness (`render/shape.rs` ›
    // `unit_drawable`, `ci_freehand_fill_covers.rs`): its reach is still the square's own.
    house.fill_style = FillStyle::Solid;
    let reach = reach_of(&house, OpSetKind::FillPath);
    for (got, want) in reach.iter().zip([0.0, 0.0, 120.0, 120.0]) {
        assert!(
            (got - want).abs() < 0.01,
            "at Sloppiness 1 the colour reaches {reach:?}, round a square from 0 to 120"
        );
    }
    // One path, merged as rough merges a shape it fills: no move after the first, and no
    // line joining one run to the next.
    let drawable = element_drawable(&house).expect("a fill");
    let ops = &drawable.sets[0].ops;
    assert!(matches!(ops[0], Op::Move(_)));
    assert!(
        ops[1..].iter().all(|op| matches!(op, Op::BCurveTo(_))),
        "the colour's path is a move and then curves: {ops:?}"
    );
}

/// A pattern in a loop with no corner is laid exactly as the oracle lays it, and as it
/// was: rough's hatching of the curve through the points simplified to 0.75
/// (`shape.ts@1118751f:580-581, 978-989`), from the element's seed.
#[test]
fn a_pattern_in_a_loop_with_no_corner_is_laid_as_it_was() {
    for fill_style in [FillStyle::Hachure, FillStyle::CrossHatch, FillStyle::Zigzag] {
        for count in [6, 12, 60] {
            let mut blob = loop_of(circle(40.0, count));
            blob.fill_style = fill_style;
            let points = simplify(blob.points.as_deref().expect("points"), 0.75);
            let mut as_it_was = draw_rough::generator::curve(
                &points,
                draw_engine::render::opts::generate_rough_options(&blob, false),
            );
            as_it_was.sets.retain(|set| set.kind != OpSetKind::Path);
            let now = element_drawable(&blob).expect("a fill");
            assert_eq!(now.sets.len(), as_it_was.sets.len());
            for (got, want) in now.sets.iter().zip(&as_it_was.sets) {
                assert_eq!(got.kind, OpSetKind::FillSketch);
                assert_eq!(got.kind, want.kind);
                assert_eq!(
                    got.ops, want.ops,
                    "{fill_style:?} in a circle of {count} samples"
                );
            }
        }
    }
}

/// The solid colour of a loop with no corner is the same curve, **not sketched**: rough's
/// curve through the points simplified to 0.75, at roughness 0 whatever the element's
/// Sloppiness. This test pinned the oracle's sketched curve (`shape.ts@1118751f:980-988`)
/// until 2026-12-29; `ci_freehand_fill_covers.rs` is why it no longer does. So the curve
/// goes through every point it is given, and nothing of it comes from the seed.
#[test]
fn the_solid_colour_of_a_loop_with_no_corner_is_roughs_curve_unsketched() {
    for count in [6, 12, 60] {
        let blob = loop_of(circle(40.0, count));
        assert_eq!(blob.fill_style, FillStyle::Solid);
        assert_eq!(blob.roughness, 1.0, "the pen's own Sloppiness");
        let points = simplify(blob.points.as_deref().expect("points"), 0.75);
        let mut options = draw_engine::render::opts::generate_rough_options(&blob, false);
        options.roughness = 0.0;
        let mut unsketched = draw_rough::generator::curve(&points, options);
        unsketched.sets.retain(|set| set.kind != OpSetKind::Path);
        let now = element_drawable(&blob).expect("a fill");
        assert_eq!(now.sets.len(), 1);
        assert_eq!(now.sets[0].kind, OpSetKind::FillPath);
        assert_eq!(
            now.sets[0].ops, unsketched.sets[0].ops,
            "a circle of {count} samples"
        );
        // Through the points: it begins on the first, and each curve ends on the next.
        let ends: Vec<[f64; 2]> = now.sets[0]
            .ops
            .iter()
            .map(|op| match op {
                Op::Move(p) | Op::LineTo(p) => *p,
                Op::BCurveTo(d) => [d[4], d[5]],
            })
            .collect();
        assert_eq!(ends.len(), points.len(), "a circle of {count} samples");
        for (end, point) in ends.iter().zip(&points) {
            assert!(
                (end[0] - point[0]).abs() < 1e-9 && (end[1] - point[1]).abs() < 1e-9,
                "the colour goes through {end:?} where the loop goes through {point:?}"
            );
        }
        // Nothing from the seed: another stroke of the same shape is coloured the same.
        let mut other = blob.clone();
        other.seed = 20_261_229;
        assert_eq!(
            element_drawable(&other).expect("a fill").sets[0].ops,
            now.sets[0].ops
        );
        // And a Sloppiness of 0 or 2 lays it no differently.
        for roughness in [0.0, 2.0] {
            let mut other = blob.clone();
            other.roughness = roughness;
            assert_eq!(
                element_drawable(&other).expect("a fill").sets[0].ops,
                now.sets[0].ops,
                "Sloppiness {roughness}"
            );
        }
    }
}
