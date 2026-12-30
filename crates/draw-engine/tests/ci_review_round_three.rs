//! The third reading of the drawing and video slices: an SVG read into shapes, a scene
//! written out as an SVG that draws itself, and the corners of a pen's line — each asked
//! as well what a file made to do harm could do with it.

mod common;
use common::*;
use draw_engine::engine::vectorize::{VectorizeLimits, VectorizeOptions, VectorizeRefusal};
use draw_engine::export::ExportOptions;
use draw_engine::freehand::{corners, stroke_outline_of, Ink, Pressed, THINNING};
use draw_engine::scene::draw_plan::{DrawOrder, DrawPlan, TraceLines};
use draw_engine::scene::playback::{
    on_step, reveal_at, scene_cues, EnterKind, Entrance, SceneTiming, WipeFrom,
};
use draw_engine::scene::svg_shapes::*;
use draw_engine::*;
use std::time::Duration;

// ------------------------------------------------------------- an SVG read into shapes

const STRAIGHT: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const RED: &str = "rgb(224, 49, 49)";
const BLUE: &str = "rgb(25, 113, 194)";
const BLACK: &str = "rgb(30, 30, 30)";

fn shape(d: &str) -> SvgShape {
    serde_json::from_value(serde_json::json!({ "form": "path", "d": d, "matrix": STRAIGHT }))
        .expect("a shape")
}

fn painted(d: &str, colour: &str) -> SvgShape {
    SvgShape {
        fill: vec![colour.into()],
        ..shape(d)
    }
}

fn lined(d: &str, width: f64, colour: &str) -> SvgShape {
    SvgShape {
        stroke: vec![colour.into()],
        stroke_width: width,
        ..shape(d)
    }
}

/// A picture 200 by 100.
fn picture_of(shapes: Vec<SvgShape>) -> SvgShapes {
    SvgShapes {
        frame: [0.0, 0.0, 200.0, 100.0],
        shapes,
    }
}

/// Object by object, the strokes and the areas' colours, in the picture's own numbers.
type Object = (Vec<Vec<[f64; 2]>>, Vec<u32>);
fn drawn(shapes: Vec<SvgShape>) -> Vec<Object> {
    let lines = picture_of(shapes).lines().expect("a drawing");
    lines
        .objects()
        .into_iter()
        .map(|(strokes, areas)| {
            let strokes = strokes
                .iter()
                .map(|s| {
                    s.points
                        .iter()
                        .map(|p| [p[0] * 200.0, p[1] * 100.0])
                        .collect()
                })
                .collect();
            (strokes, areas.iter().map(|a| a.rgb).collect())
        })
        .collect()
}

/// The lines [`SvgShapes::pieces`] makes, in the picture's own numbers.
fn strokes_made(shapes: Vec<SvgShape>) -> Vec<Vec<[f64; 2]>> {
    picture_of(shapes)
        .pieces()
        .into_iter()
        .filter_map(|piece| match piece.form {
            OwnForm::Stroke { points, .. } => Some(
                points
                    .iter()
                    .map(|p| [p[0] * 200.0, p[1] * 100.0])
                    .collect(),
            ),
            OwnForm::Area { .. } => None,
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn image() -> DrawElement {
    let mut image = box_at(100.0, 50.0, 400.0, 200.0);
    image.kind = DrawElementType::Image;
    image.id = "pic".into();
    image.data_url = Some("data:image/svg+xml;base64,PHN2Zy8+".into());
    image
}

fn options(max_trace_shapes: usize) -> VectorizeOptions {
    VectorizeOptions {
        keep_original: false,
        limits: VectorizeLimits {
            max_elements: 20_000,
            max_points_per_element: 10_000,
            max_trace_shapes,
            max_data_url_length: 6 * 1024 * 1024,
            max_group_depth: 32,
        },
    }
}

/// Finding 32: A colour under a hair of a line is two things on the board, and the most one insert
/// may add is counted in things.
#[test]
fn the_most_an_insert_may_add_is_counted_in_what_it_adds() {
    let ringed = SvgShape {
        fill: vec![RED.into()],
        ..lined("M20 20h40v40h-40z", 0.5, BLACK)
    };
    let own = picture_of(vec![ringed]);
    let mut engine = engine_with_scene(vec![image()]);
    assert_eq!(
        engine.vectorize_to_own_shapes("pic", &own, options(1)),
        Err(VectorizeRefusal::TooManyShapes),
        "two things, where one is the most"
    );
    let made = engine.vectorize_to_own_shapes("pic", &own, options(2));
    assert_eq!(made.map(|ids| ids.len()), Ok(2));
}

/// Finding 43: In any order but its own, the ground of a picture waits for a line that begins at
/// the picture's very edge.
#[test]
fn a_ground_waits_for_a_line_that_touches_the_picture_s_edge() {
    let own = picture_of(vec![
        painted("M0 0h200v100h-200z", BLUE),
        lined("M0 50H50", 2.0, BLACK),
        lined("M100 10H150", 2.0, BLACK),
    ]);
    let plan = DrawPlan::of(&own.lines().expect("a drawing")).expect("a plan");
    for order in [DrawOrder::Across, DrawOrder::Down, DrawOrder::Inward] {
        let objects = plan.in_order(order);
        let ground = objects.iter().position(|object| !object.areas.is_empty());
        let last_line = objects.iter().rposition(|object| !object.lines.is_empty());
        assert_eq!(ground, last_line, "{order:?}: laid in with a line to come");
    }
}

/// Finding 44: A colour this cannot read is said to be one, and not made black.
#[test]
fn a_colour_that_cannot_be_read_is_refused_and_not_made_black() {
    let odd = picture_of(vec![painted("M20 20h40v40h-40z", "oklch(0.7 0.2 30)")]);
    let mut engine = engine_with_scene(vec![image()]);
    assert_eq!(
        engine.vectorize_to_own_shapes("pic", &odd, options(5_000)),
        Err(VectorizeRefusal::Malformed)
    );
    assert!(odd.say().is_none(), "nor offered in the dialog");
    assert!(
        odd.lines().is_some(),
        "what colour it is makes no difference to where a pen goes"
    );
}

/// Finding 45: Where a wider line of another colour crosses a line drawn before it, the first one
/// uncovers none of it — and a line no wider, or of the same colour, cuts nothing.
#[test]
fn a_line_under_a_wider_one_is_not_drawn_through_it() {
    let first = |over: SvgShape| {
        drawn(vec![lined("M10 50H190", 2.0, BLACK), over])[0]
            .0
            .clone()
    };
    let crossed = first(lined("M100 10V90", 20.0, RED));
    assert_eq!(crossed.len(), 2, "either side of it: {crossed:?}");
    assert!((crossed[0][1][0] - 90.0).abs() < 1.3 && (crossed[1][0][0] - 110.0).abs() < 1.3);
    assert_eq!(first(lined("M100 10V90", 2.0, RED)).len(), 1, "no wider");
    assert_eq!(first(lined("M100 10V90", 20.0, BLACK)).len(), 1, "one ink");
    let mut glass = lined("M100 10V90", 20.0, RED);
    glass.stroke_opacity = 0.5;
    assert_eq!(first(glass).len(), 1, "seen through");
}

/// Finding 46: A colour fills the path it is given as if it were closed.
/// A line that is cut off flat ends where it ends: it hides nothing past that, as the round
/// end of another does.
#[test]
fn a_wide_line_hides_nothing_past_its_flat_end() {
    let under = lined("M10 50H190", 2.0, BLACK);
    let wide = |flat_ends: bool| SvgShape {
        flat_ends,
        ..lined("M100 60V90", 40.0, RED)
    };
    let pieces = |flat_ends: bool| drawn(vec![under.clone(), wide(flat_ends)])[0].0.len();
    assert_eq!(pieces(true), 1, "its flat end stops short of the line");
    assert_eq!(pieces(false), 2, "its round end goes over it");
}

#[test]
fn a_filled_path_that_is_not_closed_hides_what_it_colours_and_no_more() {
    for corner in ["M20 20L80 20L80 80", "M20 20L80 20L80 80Z"] {
        let under = drawn(vec![lined("M10 70H190", 2.0, BLACK), painted(corner, RED)])[0]
            .0
            .clone();
        // The triangle is from 70 to 80 across, at 70 down.
        assert_eq!(under.len(), 2, "{corner}: {under:?}");
        assert!(
            (under[0][1][0] - 70.0).abs() < 1.3 && (under[1][0][0] - 80.0).abs() < 1.3,
            "{corner}: {under:?}"
        );
    }
}

/// Finding 47, the half the limit on looks left open: a line that runs far past the picture lies
/// on what it crosses as a line that stops at the edge does.
#[test]
fn a_line_from_far_outside_lies_on_what_it_crosses() {
    let colours = |line: &str| -> Vec<Vec<u32>> {
        drawn(vec![
            painted("M20 20H80V80H20Z", RED),
            lined(line, 4.0, BLACK),
        ])
        .into_iter()
        .map(|(_, areas)| areas)
        .collect()
    };
    let near = colours("M0 50H200");
    assert_eq!(near, vec![vec![], vec![0xe03131]], "the colour waits");
    assert_eq!(colours("M-1000000000 50H1000000000"), near);
}

/// …and of two grounds both larger than the picture the lower waits for the upper, though
/// neither has an edge in it.
#[test]
fn a_ground_larger_than_the_picture_waits_for_what_lies_on_all_of_it() {
    let areas: Vec<Vec<u32>> = drawn(vec![
        painted("M-10 -10H210V110H-10Z", BLUE),
        painted("M-20 -20H220V120H-20Z", RED),
        lined("M50 50H90", 2.0, BLACK),
    ])
    .into_iter()
    .map(|(_, areas)| areas)
    .collect();
    assert_eq!(areas, vec![vec![], vec![], vec![0xe03131, 0x1971c2]]);
    // Two bands that run a billion units past it, one across and one down: looked at along
    // the whole of them, no place on either would fall on the other.
    let bands: Vec<Vec<u32>> = drawn(vec![
        painted("M-1e9 20H1e9V80H-1e9Z", BLUE),
        painted("M50 -1e9H150V1e9H50Z", RED),
    ])
    .into_iter()
    .map(|(_, areas)| areas)
    .collect();
    assert_eq!(bands, vec![vec![], vec![0xe03131, 0x1971c2]]);
}

/// Finding 48, the half the limit on dashes left open: what is seen of a broken line is broken,
/// however far it runs, and is as far into its pattern as it would be.
#[test]
fn a_broken_line_from_far_outside_is_broken_where_it_is_seen() {
    let broken = |d: &str, from: f64| {
        let mut line = lined(d, 1.0, BLACK);
        line.dashes = vec![10.0, 5.0];
        line.dash_from = from;
        strokes_made(vec![line])
    };
    // Fifteen a pattern: a line begun 1,500,000 further out is as far into it.
    let (far, close) = (
        broken("M-1500000 50H1500000", 4.0),
        broken("M0 50H200", 4.0),
    );
    assert_eq!(far.len(), close.len());
    for (a, b) in far.iter().zip(&close) {
        assert!(near(a[0], b[0]) && near(a[1], b[1]), "{a:?} {b:?}");
    }
    assert_eq!(close.len(), 14, "a dash every fifteen");
}

/// …and one line of more dashes than a board has room for is one line.
#[test]
fn a_line_of_more_dashes_than_a_board_holds_is_whole() {
    let mut long = lined(&format!("M0 50{}", "H200H0".repeat(6)), 1.0, BLACK);
    long.dashes = vec![0.05, 0.05];
    assert_eq!(strokes_made(vec![long]).len(), 1);
}

/// Finding 49: A closed line's dash may have as many corners as the line and is a dash all the
/// same: its flat ends are drawn short.
#[test]
fn a_dash_with_as_many_corners_as_its_line_still_ends_flat() {
    let mut square = lined("M20 20h40v40h-40z", 4.0, BLACK);
    square.dashes = vec![150.0, 10.0];
    square.flat_ends = true;
    let made = strokes_made(vec![square]);
    assert_eq!(made.len(), 1);
    let (first, last) = (made[0][0], made[0][made[0].len() - 1]);
    // The dash is from 20, 20 round to 20, 30, and a round end is two long.
    assert!(near(first, [22.0, 20.0]), "{first:?}");
    assert!(near(last, [20.0, 32.0]), "{last:?}");
}

/// Finding 50: A dash of no length with round ends is a dot, the first one too.
#[test]
fn a_line_of_dots_begins_with_one() {
    let mut dots = lined("M10 20H30", 2.0, BLACK);
    dots.dashes = vec![0.0, 5.0];
    let at = |shape: &SvgShape| -> Vec<f64> {
        strokes_made(vec![shape.clone()])
            .iter()
            .map(|dot| dot[0][0].round())
            .collect()
    };
    assert_eq!(at(&dots), vec![10.0, 15.0, 20.0, 25.0]);
    dots.dash_from = 2.0;
    assert_eq!(at(&dots), vec![13.0, 18.0, 23.0, 28.0], "begun in a gap");
    dots.flat_ends = true;
    assert_eq!(at(&dots), Vec::<f64>::new(), "and none with flat ends");
}

// ---------------------------------------------------- an SVG written to do harm, read

/// `work` done, or a failure once `seconds` have gone: what is asked of it is that it ends.
fn within<T: Send + 'static>(
    seconds: u64,
    what: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, waits) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(work());
    });
    waits
        .recv_timeout(Duration::from_secs(seconds))
        .unwrap_or_else(|_| panic!("{what}: not done in {seconds} s"))
}

/// Everything an SVG's shapes are asked for, on a thread of its own: whether there was a
/// way through them, and how many things they came to.
fn asked_everything(what: &str, own: SvgShapes) -> (bool, usize) {
    within(60, what, move || {
        let lines = own.lines();
        if let Some(lines) = &lines {
            assert!(lines.well_formed());
            let _ = DrawPlan::of(lines);
        }
        let _ = own.preview();
        let mut engine = engine_with_scene(vec![image()]);
        let made = engine
            .vectorize_to_own_shapes("pic", &own, options(5_000))
            .map_or(0, |ids| ids.len());
        for element in engine.get_scene() {
            let points = element.points.as_deref().unwrap_or(&[]).as_flattened();
            assert!([element.x, element.y, element.stroke_width]
                .iter()
                .chain(points)
                .all(|v| v.is_finite()));
        }
        (lines.is_some(), made)
    })
}

/// A few hundred kilobytes of one path: every point of it would be asked about every
/// other.
#[test]
fn a_path_of_a_megabyte_is_read_or_refused_in_good_time() {
    let zigzag = |count: usize| -> String {
        (0..count)
            .map(|i| format!("L{} {}", i % 199, (i * 37) % 97))
            .collect()
    };
    let long = format!("M0 0{}", zigzag(60_000));
    asked_everything(
        "two long lines, each filled",
        picture_of(vec![painted(&long, RED), painted(&long, BLUE)]),
    );
    let rings = "M1 1h9v9h-9z".repeat(60_000);
    asked_everything(
        "sixty thousand rings",
        picture_of(vec![painted(&rings, RED)]),
    );
    // Curves that swing a long way out, each as finely cut as a curve may be.
    let swings = |count: usize| format!("M0 0{}", "C9e5 0 0 9e5 9 9".repeat(count));
    let curves = swings(40_000);
    assert_eq!(
        asked_everything(
            "forty thousand curves",
            picture_of(vec![lined(&curves, 1.0, RED)]),
        ),
        (false, 0),
        "more points than are kept"
    );
    let offered = |count: usize| {
        picture_of(vec![lined(&swings(count), 1.0, RED)])
            .say()
            .is_some()
    };
    assert_eq!((offered(100), offered(4_000)), (true, false));
    let hatched = format!("M0 50{}", "L200 50.1L0 50".repeat(10_000));
    let (by_its_shapes, _) = asked_everything(
        "twenty thousand times across",
        picture_of(vec![lined(&hatched, 1.0, RED)]),
    );
    assert!(!by_its_shapes, "more places than are looked at");
}

/// A line written so that simplifying it takes one point off its end at a time, each found by
/// asking about all the rest.
#[test]
fn a_line_that_narrows_all_its_way_is_simplified_in_good_time() {
    let count = 300_000_u32;
    let strokes = (0..count)
        .flat_map(|i| {
            let on = f64::from(i) / f64::from(count);
            let swing = if i % 2 == 0 { 0.4 } else { -0.4 };
            [on, 0.5 + swing * (1.0 - 0.5 * on), 0.01]
        })
        .collect();
    let lines = TraceLines {
        objects: vec![1, 0],
        stroke_colours: vec![0],
        stroke_lengths: vec![count],
        strokes,
        aspect: 1.0,
        ..TraceLines::default()
    };
    within(60, "a narrowing line", move || {
        let _ = DrawPlan::of(&lines);
    });
}

/// The limits are for what is made to be slow. A crowded illustration — four hundred
/// blobs of a hundred points, each lying over dozens of others — is drawn by its shapes.
#[test]
fn a_crowded_illustration_is_still_drawn_by_its_shapes() {
    let blobs = (0..400_i32)
        .map(|i| {
            let (x, y) = (f64::from(i * 37 % 200), f64::from(i * 53 % 100));
            let size = f64::from(8 + i * 7 % 25);
            let corners: String = (0..100)
                .map(|k| {
                    let turn = f64::from(k) / 100.0 * std::f64::consts::TAU;
                    let far = size * (1.0 + 0.2 * (turn * 5.0).sin());
                    format!("L{:.3} {:.3}", x + far * turn.cos(), y + far * turn.sin())
                })
                .collect();
            let colour = format!("rgb({}, {}, 90)", i % 256, i * 3 % 256);
            painted(&format!("M{}Z", &corners[1..]), &colour)
        })
        .collect();
    let (by_its_shapes, made) = asked_everything("a crowd of blobs", picture_of(blobs));
    assert!(by_its_shapes);
    assert_eq!(made, 400);
}

/// …and so is a crowd of a thousand coloured lines, each a hundred points round, where one
/// that goes over another has to be looked for (finding 45).
#[test]
fn a_crowd_of_lines_is_still_drawn_by_its_shapes() {
    let rings = (0..1_000_i32)
        .map(|i| {
            let (x, y) = (f64::from(i * 37 % 200), f64::from(i * 53 % 100));
            let size = f64::from(4 + i * 7 % 20);
            let corners: String = (0..100)
                .map(|k| {
                    let turn = f64::from(k) / 100.0 * std::f64::consts::TAU;
                    let far = size * (1.0 + 0.2 * (turn * 5.0).sin());
                    format!("L{:.3} {:.3}", x + far * turn.cos(), y + far * turn.sin())
                })
                .collect();
            let colour = format!("rgb({}, {}, 90)", i % 256, i * 3 % 256);
            let width = 0.5 + f64::from(i % 5) * 0.4;
            lined(&format!("M{}Z", &corners[1..]), width, &colour)
        })
        .collect();
    let (by_its_shapes, _) = asked_everything("a crowd of lines", picture_of(rings));
    assert!(by_its_shapes);
}

/// Each line may be cut into many dashes; all of them together may not.
#[test]
fn a_thousand_lines_of_the_finest_dashes_are_not_a_million_things() {
    let mut fine = lined("M0 50H200", 1.0, BLACK);
    fine.dashes = vec![0.06, 0.06];
    let one = picture_of(vec![fine.clone()]).pieces().len();
    let two = picture_of(vec![fine.clone(); 2]);
    assert!(two.pieces_up_to(2 * one).is_some() && two.pieces_up_to(2 * one - 1).is_none());
    let (_, made) = asked_everything("dashes", picture_of(vec![fine; 1_500]));
    assert_eq!(made, 0, "refused");
}

/// …and nor may one line that is begun again a hundred thousand times, each time cut into
/// more dashes than a line may have, or into dots that flat ends leave nothing of.
#[test]
fn a_line_begun_again_and_again_is_not_cut_into_a_billion_dashes() {
    let mut dots = lined(&"M0 50H200".repeat(140_000), 1.0, BLACK);
    dots.dashes = std::iter::repeat_n(0.0, 21).chain([0.11]).collect();
    dots.flat_ends = true;
    let (_, made) = asked_everything("a line of dots", picture_of(vec![dots]));
    assert_eq!(made, 0, "refused");
}

/// Numbers no picture has: they are left out, and nothing that is not a number, or is
/// wider than the picture, comes of them.
/// The pattern is gone through again wherever a line comes back into sight, which costs as
/// much as the pattern is long: a long one, begun again a hundred thousand times.
#[test]
fn a_long_pattern_gone_through_again_and_again_is_given_up() {
    let mut dashes = vec![0.0; 99_999];
    dashes.push(1.0);
    let mut d = String::from("M-1.0000000001 0.5");
    for i in 0..60_000 {
        d.push_str(if i % 2 == 0 {
            "L-0.9999999999 0.5"
        } else {
            "L-1.0000000001 0.5"
        });
    }
    d.push_str("L0.5 0.5");
    let own = SvgShapes {
        frame: [0.0, 0.0, 1.0, 1.0],
        shapes: vec![SvgShape {
            dashes,
            dash_from: 0.5,
            ..lined(&d, 0.1, BLACK)
        }],
    };
    let asked = move || own.pieces_up_to(20_000).is_some();
    assert!(!within(15, "a long pattern", asked), "given up");
}

/// The places looked at are counted as each is added, the one of a line that is a single
/// point too: it was the one more that made what is left less than nothing.
#[test]
fn a_dot_after_the_last_place_that_may_be_looked_at_is_refused() {
    let own = SvgShapes {
        frame: [0.0, 0.0, 100.0, 1000.0],
        shapes: vec![
            lined(&"M50 0V599".repeat(1000), 1.0, BLACK),
            lined("M50 50Z", 1.0, RED),
        ],
    };
    asked_everything("a dot too many", own);
}

#[test]
fn a_transform_of_ten_to_the_three_hundred_comes_to_nothing_that_is_not_a_number() {
    let mut huge = lined("M0 0H10V1e300", 2.0, BLACK);
    huge.matrix = [1e300, 1e300, -1e300, 1e300, 1e300, -1e300];
    let mut arc = lined("M0 0A1e300 1e300 0 0 1 5 5", 1e300, BLACK);
    arc.dashes = vec![1e300, 1e-300];
    let fat = lined("M10 20H190", 1e300, BLACK);
    let sound = lined("M10 50H190", 2.0, BLACK);
    let (lines, made) = asked_everything(
        "a transform of 1e300",
        picture_of(vec![huge.clone(), arc.clone(), fat.clone(), sound.clone()]),
    );
    assert!(lines && made >= 1, "what is sound in it is still read");
    let widest = picture_of(vec![arc, huge, fat, sound])
        .pieces()
        .iter()
        .map(|piece| match piece.form {
            OwnForm::Stroke { width, .. } => width,
            OwnForm::Area { line, .. } => line.map_or(0.0, |(_, width)| width),
        })
        .fold(0.0, f64::max);
    assert_eq!(widest, 1.5, "as wide as the picture and as high");
}

/// A `viewBox` of next to nothing one way.
#[test]
fn a_picture_of_no_height_is_no_picture() {
    for frame in [
        [0.0, 0.0, 200.0, 1e-320],
        [0.0, 0.0, 1e-320, 200.0],
        [0.0, 0.0, 1e300, 1e-300],
        [0.0, 0.0, 200.0, 1e-3],
    ] {
        let own = SvgShapes {
            frame,
            shapes: vec![painted("M0 0h9v9h-9z", RED), lined("M0 0V9e9", 1.0, BLACK)],
        };
        assert_eq!(own.aspect(), None, "{frame:?}");
        asked_everything("a picture of no height", own);
    }
}

/// `<g>` in `<g>` five thousand deep, round every one of many shapes.
#[test]
fn groups_five_thousand_deep_are_not_gone_through_for_every_shape() {
    let deep: Vec<u32> = (0..5_000).collect();
    let shapes = (0..600)
        .map(|i| {
            let mut line = lined(&format!("M{} 10v20", i % 200), 1.0, BLACK);
            line.groups = deep.clone();
            line.groups.push(9_000 + i / 2);
            line
        })
        .collect();
    let (_, made) = asked_everything("deep groups", picture_of(shapes));
    assert_eq!(made, 600);
}

// ----------------------------------------------------- a scene that draws itself, written

const FRAME: &str = "scene";

fn frame() -> DrawElement {
    let mut frame = frame_at_origin(600.0);
    frame.id = FRAME.into();
    frame
}

fn told(id: &str, mut element: DrawElement, kind: EnterKind) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element.roughness = 0.0;
    element.enter = Some(Entrance {
        kind: Some(kind),
        ..Entrance::default()
    });
    element
}

fn pen(id: &str, points: Vec<[f64; 2]>) -> DrawElement {
    let mut stroke = told(id, box_at(0.0, 0.0, 0.0, 0.0), EnterKind::Draw);
    stroke.kind = DrawElementType::Freedraw;
    stroke.points = Some(points);
    stroke
}

fn film_of(elements: Vec<DrawElement>, id: &str) -> String {
    engine_with_scene(elements)
        .export_scene_svg(id, &ExportOptions::default())
        .expect("a scene")
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[from..].split('"').next()
}

/// Every id in the file.
fn ids_of(svg: &str) -> Vec<String> {
    svg.split('<')
        .filter_map(|tag| attribute(tag, "id"))
        .map(str::to_string)
        .collect()
}

/// `svg` with the ids in it called by their place: what is said, whatever it is called.
fn unnamed(svg: &str) -> String {
    let mut out = svg.to_string();
    for (index, id) in ids_of(svg).iter().enumerate().rev() {
        out = out
            .replace(&format!("id=\"{id}\""), &format!("id=\"n{index}\""))
            .replace(&format!("url(#{id})"), &format!("url(#n{index})"));
    }
    out
}

/// The numbers in `text`, and what stands between them.
fn numbers(text: &str) -> (Vec<f64>, String) {
    let (mut found, mut rest, mut number) = (Vec::new(), String::new(), String::new());
    for c in text.chars().chain(['\n']) {
        if c.is_ascii_digit() || c == '.' || (c == '-' && number.is_empty()) {
            number.push(c);
            continue;
        }
        if !number.is_empty() {
            match number.parse() {
                Ok(value) => {
                    found.push(value);
                    rest.push('0');
                }
                Err(_) => rest.push_str(&number),
            }
            number.clear();
        }
        rest.push(c);
    }
    (found, rest)
}

/// Finding 34 and 40: A scene made at 100,000,000% is the scene made at 100%, a millionth the size
/// and somewhere else: the two files are one file, in size and in every number.
#[test]
fn a_scene_made_at_depth_is_the_file_it_is_at_100() {
    let mut box_ = told("a", box_at(20.0, 30.0, 200.0, 100.0), EnterKind::Draw);
    box_.background_color = "#ffd8a8".into();
    let mut dashed = told("b", ellipse_at(250.0, 30.0, 90.0, 60.0), EnterKind::Draw);
    dashed.stroke_style = StrokeStyle::Dashed;
    let mut words = told("c", text_at(20.0, 200.0, 100.0, 25.0), EnterKind::Draw);
    words.text = Some("Hello".into());
    let mut stroke = pen("d", (0..30).map(|i| [f64::from(i) * 4.0, 10.0]).collect());
    (stroke.x, stroke.y) = (300.0, 300.0);
    let scene: Vec<DrawElement> = [
        frame(),
        box_,
        dashed,
        words,
        stroke,
        told("e", box_at(20.0, 400.0, 60.0, 60.0), EnterKind::Scratch),
        told("f", box_at(120.0, 400.0, 60.0, 60.0), EnterKind::Wipe),
        told("g", box_at(220.0, 400.0, 60.0, 60.0), EnterKind::Drop),
        told("h", box_at(320.0, 400.0, 60.0, 60.0), EnterKind::Pop),
    ]
    .into_iter()
    .map(|mut element| {
        element.size_scale = Some(1.0);
        element
    })
    .collect();
    let deep = scene
        .iter()
        .map(|element| {
            let mut deep = element.scaled(1e-6);
            deep.x += 1_234.5;
            deep.y -= 77.25;
            deep
        })
        .collect();
    let (one, other) = (
        unnamed(&film_of(scene, FRAME)),
        unnamed(&film_of(deep, FRAME)),
    );
    assert_close_msg(svg_width(&other).round(), 600.0, "as wide as it was drawn");
    let ((a, said), (b, also)) = (numbers(&one), numbers(&other));
    assert!(said == also, "the same tags, in the same order");
    let worst = a
        .iter()
        .zip(&b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(worst < 0.01, "off by {worst}");
}

/// …and a scene drawn round things that were there before it, from so far out that it is
/// twenty times the size of them: they say nothing of their scale, and are drawn as ones of
/// scale 1, their hatching and their corners as much smaller as they are.
#[test]
fn ordinary_things_in_a_scene_drawn_far_out_keep_their_own_look() {
    let film = |scale: Option<f64>| {
        let mut far = frame();
        far.size_scale = Some(20.0);
        let ordinary = |id: &str, x: f64, kind: EnterKind| {
            let mut element = told(id, box_at(x, 30.0, 200.0, 160.0), kind);
            element.seed = 7;
            element.roughness = 1.0;
            element.corner_radius = Some(8.0);
            element.background_color = "#ffd8a8".into();
            element.fill_style = FillStyle::Hachure;
            element.size_scale = scale;
            element
        };
        let mut dashed = ordinary("b", 260.0, EnterKind::Wipe);
        dashed.stroke_style = StrokeStyle::Dashed;
        film_of(
            vec![far, ordinary("a", 20.0, EnterKind::Draw), dashed],
            FRAME,
        )
    };
    let (unsaid, said) = (unnamed(&film(None)), unnamed(&film(Some(1.0))));
    assert!(unsaid == said, "of no scale, and of scale 1");
    // A dash of an ordinary box is eight long and one of this a twentieth of that.
    assert!(unsaid.contains("stroke-dasharray=\"0."), "{unsaid}");
}

/// A text that says no size is of the ordinary one, and is not once it is another size.
#[test]
fn a_text_of_no_size_in_a_scene_drawn_far_out_is_written_at_the_ordinary_one() {
    let film = |size: Option<f64>| {
        let mut far = frame();
        far.size_scale = Some(20.0);
        let mut text = told("t", text_at(20.0, 20.0, 80.0, 25.0), EnterKind::Draw);
        text.text = Some("abc".into());
        text.font_size = size;
        unnamed(&film_of(vec![far, text], FRAME))
    };
    assert!(film(None) == film(Some(20.0)), "of no size, and of 20");
}

/// The value a number is animated to at `t`: of the first `<animate>` of `name` in `svg`.
fn animated(svg: &str, name: &str, index: usize, t: f64) -> Option<f64> {
    let tag = svg
        .split('<')
        .filter(|tag| tag.starts_with("animate") && attribute(tag, "attributeName") == Some(name))
        .nth(index)?;
    let over: f64 = attribute(tag, "dur")?.trim_end_matches("ms").parse().ok()?;
    if t >= over {
        return None;
    }
    let values: Vec<f64> = attribute(tag, "values")?
        .split(';')
        .map(|v| v.parse().expect("a number"))
        .collect();
    let times = attribute(tag, "keyTimes")?.split(';');
    let at = times
        .map(|t| t.parse::<f64>().expect("a share") * over)
        // The file's shares are written to a hundred-thousandth.
        .filter(|at| *at <= t + 0.02)
        .count();
    values.get(at - 1).copied()
}

/// Finding 35: In a stepped scene the picture is the step's: a stroke of a group that begins
/// between two steps is as far on, all through each, as the player has it.
#[test]
fn a_stroke_begun_between_two_steps_is_drawn_on_the_scene_s_own_steps() {
    let mut steps = frame();
    steps.scene = Some(SceneTiming {
        step: Some(3),
        ..SceneTiming::default()
    });
    let mut elements = vec![steps];
    for (id, x) in [("a", 10.0), ("b", 60.0), ("c", 110.0)] {
        let mut stroke = pen(id, (0..8).map(|i| [f64::from(i) * 4.0, 0.0]).collect());
        (stroke.x, stroke.y) = (x, 50.0);
        stroke.group_ids = vec!["g".into()];
        elements.push(stroke);
    }
    let cues = scene_cues(elements.iter(), FRAME);
    let off = |t: f64| (t / 100.0 - (t / 100.0).round()).abs() > 0.01;
    assert!(
        cues.iter().any(|cue| off(cue.start) && cue.end > cue.start),
        "setup: one of them begins between two steps: {cues:?}"
    );
    let svg = film_of(elements, FRAME);
    let shown_from = |id: &str| -> f64 {
        let index = cues.iter().position(|cue| cue.id == id).unwrap();
        // The third and later `<g><set …>` hide each until its turn.
        svg.split("<g><set attributeName=\"visibility\" to=\"hidden\" begin=\"0s\"")
            .nth(index)
            .and_then(|rest| attribute(rest, "dur"))
            .map_or(0.0, |ms| ms.trim_end_matches("ms").parse().unwrap())
    };
    for (index, cue) in cues.iter().enumerate() {
        for t in (0..80).map(|i| f64::from(i) * 10.0 + 5.0) {
            let player = reveal_at(&cues, on_step(t, Some(100.0)))
                .get(&cue.id)
                .map_or(1.0, |at| at.progress);
            let hidden = index > 0 && t < shown_from(&cue.id);
            let file = if hidden {
                0.0
            } else {
                1.0 - animated(&svg, "stroke-dashoffset", index, t).unwrap_or(0.0)
            };
            assert!(
                (file - player).abs() < 0.002,
                "{} at {t}: {file} of it, and the player has {player}",
                cue.id
            );
        }
    }
}

/// Finding 36: Two things uncovered at once over one box, one from the left and one from the top,
/// are each uncovered from their own side.
#[test]
fn two_things_over_one_box_are_each_uncovered_from_their_own_side() {
    let wiped = |id: &str, from: WipeFrom, with: bool| {
        let mut element = told(id, box_at(50.0, 60.0, 200.0, 80.0), EnterKind::Wipe);
        let enter = element.enter.as_mut().unwrap();
        enter.from = Some(from);
        enter.with = Some(with);
        element
    };
    let svg = film_of(
        vec![
            frame(),
            wiped("a", WipeFrom::Left, false),
            wiped("b", WipeFrom::Top, true),
        ],
        FRAME,
    );
    assert_eq!(svg.matches("<clipPath").count(), 2, "a clip each");
}

/// Finding 38: What uncovers a stroke that carries its own width covers all of it, the tip of its
/// sharpest corner too: the file ends as the whole stroke.
#[test]
fn what_uncovers_a_stroke_is_wide_enough_for_its_corners() {
    let spike = vec![
        [0.0, 0.0],
        [50.0, 0.0],
        [100.0, 0.0],
        [50.0, 14.0],
        [0.0, 28.0],
    ];
    let mut stroke = pen("d", spike.clone());
    stroke.stroke_width = 8.0;
    stroke.pressures = Some(vec![1.0; 5]);
    let svg = film_of(vec![frame(), stroke], FRAME);
    let mask = svg
        .split("<mask")
        .nth(1)
        .and_then(|rest| rest.split("</mask>").next())
        .expect("uncovered through a mask");
    let number = |name: &str| -> f64 { attribute(mask, name).unwrap().parse().unwrap() };
    let half = number("stroke-width") / 2.0;
    let pressed = Pressed {
        own: &[1.0; 5],
        ..Pressed::NONE
    };
    let ink = Ink {
        pressed,
        ..Ink::of(&spike)
    };
    for p in stroke_outline_of(ink, 8.0, THINNING).0 {
        let away = spike
            .windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy);
                let t = t.clamp(0.0, 1.0);
                (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
            })
            .fold(f64::MAX, f64::min);
        assert!(away <= half, "{p:?} is {away} from the way, under {half}");
        assert!(
            p[0] <= number("x") + number("width"),
            "{p:?} is off the mask"
        );
    }
}

/// Finding 39: Two files put into one page do not find each other's clips.
#[test]
fn two_scenes_whose_ids_begin_alike_name_their_parts_apart() {
    let scene = |id: &str, kind: EnterKind| {
        let mut own = frame();
        own.id = id.into();
        let mut element = told("a", box_at(50.0, 60.0, 200.0, 80.0), kind);
        element.frame_id = Some(id.into());
        // As when both were copied from one file: nothing but the scene's id is another.
        element.version_nonce = 7;
        ids_of(&film_of(vec![own, element], id))
    };
    let one = scene("abcdefgh1", EnterKind::Wipe);
    assert!(!one.is_empty());
    for (id, kind) in [
        ("abcdefgh2", EnterKind::Wipe),
        ("abcdefgh-1", EnterKind::Wipe),
        // The same scene, written out again once it had been changed.
        ("abcdefgh1", EnterKind::Scratch),
    ] {
        let other = scene(id, kind);
        assert!(
            !one.iter().any(|name| other.contains(name)),
            "{id} {kind:?}"
        );
    }
}

/// Finding 37: Every string a board has, and none of them a way into the file: the colours, which
/// no attribute can be closed by, and the rest — an id, a frame's name, a font, a link, a
/// picture's address, what is written.
#[test]
fn no_string_of_a_board_can_write_into_an_svg_or_break_it() {
    let bad = "x\"'/><script href=\"//evil.example/\">]]>--&#60;\u{1}\u{b}\u{1b}\u{ffff}";
    let mut own = frame();
    own.name = Some(bad.into());
    let mut elements = vec![own];
    for (index, kind) in [
        DrawElementType::Rectangle,
        DrawElementType::Ellipse,
        DrawElementType::Arrow,
        DrawElementType::Line,
        DrawElementType::Freedraw,
        DrawElementType::Text,
        DrawElementType::StickyNote,
        DrawElementType::Embed,
        DrawElementType::Image,
        DrawElementType::Figure,
    ]
    .into_iter()
    .enumerate()
    {
        for (ink, paint) in [
            (bad, bad),
            ("url(//evil.example/a.svg#b)", "u\\72l(#c)"),
            ("URL(//evil.example/a.svg#b)", "red\u{1}"),
            (
                "u\u{1}rl(//evil.example/a.svg#b)",
                "ur\u{ffff}l(//evil.example)",
            ),
        ] {
            let id = format!("{index}{ink}{bad}");
            let mut element = told(&id, box_at(10.0, 10.0, 80.0, 50.0), EnterKind::Draw);
            element.kind = kind;
            element.points = Some(vec![[0.0, 0.0], [40.0, 10.0], [80.0, 50.0]]);
            element.text = Some(bad.into());
            element.original_text = Some(bad.into());
            element.name = Some(bad.into());
            element.embed_url = Some(bad.into());
            element.data_url = Some(if ink == bad {
                format!("data:image/png;base64,{bad}").into()
            } else {
                "https://evil.example/seen.png".into()
            });
            element.font_family = Some(255);
            element.group_ids = vec![bad.into()];
            element.stroke_color = ink.into();
            element.background_color = paint.into();
            element.fill_style = FillStyle::Solid;
            element.start_arrowhead = Some(Arrowhead::Triangle);
            // A label on the arrow is cut out of it by a mask that is named after it.
            if kind == DrawElementType::Arrow {
                let mut label = told("label", text_at(40.0, 20.0, 20.0, 10.0), EnterKind::Draw);
                label.id = format!("{id}label");
                label.text = Some(bad.into());
                label.container_id = Some(id.clone());
                element.bound_text_id = Some(label.id.clone());
                elements.push(label);
            }
            elements.push(element);
        }
    }
    let engine = engine_with_scene(elements);
    for (background, dark_mode) in [(true, false), (false, true)] {
        let options = ExportOptions {
            background,
            dark_mode,
            ..ExportOptions::default()
        };
        let film = engine.export_scene_svg(FRAME, &options).expect("a scene");
        let scope = engine.export_scope(false, &options);
        let picture = engine.export_svg_of(&scope, &options).expect("a picture");
        for (what, svg) in [("film", film), ("picture", picture)] {
            assert!(!svg.contains("<script"), "{what}: a script");
            assert!(
                !svg.contains("https://evil"),
                "{what}: it sends for a picture"
            );
            assert!(svg.contains("<image"), "setup: {what} has a picture in it");
            let not_xml = svg
                .chars()
                .find(|c| matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}'));
            assert_eq!(
                not_xml, None,
                "{what}: no reader opens a file with this in it"
            );
            for tag in svg.split('<').skip(1) {
                let tag = tag.split('>').next().unwrap_or("");
                if tag.starts_with("!--") || tag.starts_with('/') {
                    continue;
                }
                assert_eq!(tag.matches('"').count() % 2, 0, "{what}: {tag}");
                for paint in [" fill=\"", " stroke=\""] {
                    let Some((_, rest)) = tag.split_once(paint) else {
                        continue;
                    };
                    let colour = rest.split('"').next().unwrap_or("");
                    assert!(
                        !colour.to_lowercase().contains("url") && !colour.contains('\\'),
                        "{what}: a colour that sends for something: {tag}"
                    );
                }
            }
        }
    }
}

/// A name with those letters in it is a colour like any other.
#[test]
fn burlywood_is_a_colour() {
    let mut element = told("a", box_at(10.0, 10.0, 80.0, 50.0), EnterKind::Draw);
    element.stroke_color = "burlywood".into();
    assert!(film_of(vec![frame(), element], FRAME).contains("stroke=\"burlywood\""));
}

// ------------------------------------------------------------------- the pen's corners

/// Finding 41: A corner's two sides meet half way between the two runs, however much longer one of
/// them is than the other.
#[test]
fn a_corner_is_where_its_two_sides_meet_whatever_the_runs_are_long() {
    let points = [
        [0.0, 0.0],
        [50.0, 0.0],
        [80.0, 0.0],
        [100.0, 0.0],
        [100.0, 80.0],
        [100.0, 100.0],
        [100.0, 150.0],
    ];
    assert!(corners(&points)[3], "setup: a corner");
    let pressures = [1.0; 7];
    let ink = Ink {
        pressed: Pressed {
            own: &pressures,
            ..Pressed::NONE
        },
        ..Ink::of(&points)
    };
    let (outline, _) = stroke_outline_of(ink, 8.0, THINNING);
    for corner in [[104.0, -4.0], [96.0, 4.0]] {
        assert!(
            outline.iter().any(|p| near(*p, corner)),
            "{corner:?} is a corner of it: {outline:?}"
        );
    }
}

/// The plan of a picture whose ground was read with `TraceLines` too: the order of a traced
/// picture, whose marks stop short of its edge, is what it was.
#[test]
fn a_traced_picture_s_order_is_as_it_was() {
    let lines = TraceLines {
        objects: vec![0, 1, 1, 0],
        stroke_colours: vec![0],
        stroke_lengths: vec![2],
        strokes: vec![0.5, 0.05, 0.01, 0.9, 0.05, 0.01],
        area_colours: vec![0xff_0000],
        area_lengths: vec![4],
        areas: vec![0.1, 0.1, 0.4, 0.1, 0.4, 0.4, 0.1, 0.1],
        aspect: 1.0,
        ..TraceLines::default()
    };
    let plan = DrawPlan::of(&lines).expect("a plan");
    let down = plan.in_order(DrawOrder::Down);
    assert_eq!((down[0].lines.len(), down[1].areas.len()), (1, 1));
}
