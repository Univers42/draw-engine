//! An SVG picture's own shapes (`scene/svg_path.rs`, `scene/svg_shapes.rs`,
//! `engine/picture_plan.rs` › `set_draw_plan_of_shapes`, `engine/vectorize.rs` ›
//! `vectorize_to_own_shapes`).
//!
//! No oracle — Excalidraw brings an SVG in as a picture and nothing more: a fresh design,
//! 2026-12-29 (`docs/reference/images.md` › "An SVG's own shapes"). The document itself is
//! the browser's to read; these are the rules for what is made of what it says, on shapes
//! written out by hand.

mod common;
use common::*;
use draw_engine::engine::vectorize::{VectorizeLimits, VectorizeOptions, VectorizeRefusal};
use draw_engine::engine::PlanRefusal;
use draw_engine::scene::draw_plan::{DrawOrder, DrawPlan, TraceLines};
use draw_engine::scene::svg_path::{self, Piece};
use draw_engine::scene::svg_shapes::*;
use draw_engine::*;

const STRAIGHT: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// The points of a path's first sub-path, flattened to a thousandth.
fn along(d: &str) -> Vec<[f64; 2]> {
    svg_path::parse(d)[0].points(&STRAIGHT, 0.001)
}

fn at(points: &[[f64; 2]], index: usize, x: f64, y: f64) {
    let p = points[index];
    assert!(
        (p[0] - x).abs() < 1e-6 && (p[1] - y).abs() < 1e-6,
        "point {index}: {p:?}, not {x} {y}"
    );
}

mod paths {
    use super::*;

    #[test]
    fn every_command_goes_where_it_says_relative_or_not() {
        let points = along("M10 20 h5 v-5 H0 V0 l3 4 L1,1");
        assert_eq!(points.len(), 7);
        at(&points, 1, 15.0, 20.0);
        at(&points, 2, 15.0, 15.0);
        at(&points, 3, 0.0, 15.0);
        at(&points, 4, 0.0, 0.0);
        at(&points, 5, 3.0, 4.0);
        at(&points, 6, 1.0, 1.0);
    }

    #[test]
    fn numbers_run_together_and_a_command_goes_round_again() {
        // Two numbers with no space between, one by its sign and one by its point; and
        // more numbers after a move are lines.
        let points = along("M1-2.5.5 3e1-4");
        assert_eq!(
            points,
            vec![[1.0, -2.5], [0.5, 30.0]],
            "M 1 -2.5, L .5 30, -4 alone"
        );
        let points = along("m1 1 2 2 3 3");
        assert_eq!(points, vec![[1.0, 1.0], [3.0, 3.0], [6.0, 6.0]]);
    }

    #[test]
    fn a_smooth_curve_goes_on_from_the_curve_before_it_and_from_nothing_else() {
        let pieces = |d: &str| svg_path::parse(d)[0].pieces.clone();
        let cubic = pieces("M0 0C0 10 10 10 10 0S20 -10 20 0");
        assert_eq!(
            cubic[1],
            Piece::Cubic([10.0, -10.0], [20.0, -10.0], [20.0, 0.0])
        );
        // After a line there is nothing to go on from: its first control point is the pen.
        assert_eq!(
            pieces("M0 0L10 0S20 -10 20 0")[1],
            Piece::Cubic([10.0, 0.0], [20.0, -10.0], [20.0, 0.0])
        );
        // Nor is there after a line that comes after a curve.
        assert_eq!(
            pieces("M0 0C0 10 10 10 10 0L20 0S30 -10 30 0")[2],
            Piece::Cubic([20.0, 0.0], [30.0, -10.0], [30.0, 0.0])
        );
        // A quadratic's middle is a quarter of the way in from its control point's side.
        let bend = along("M0 0Q10 20 20 0T40 0");
        assert!(bend
            .iter()
            .any(|p| (p[0] - 10.0).abs() < 0.3 && (p[1] - 10.0).abs() < 0.05));
        assert!(
            bend.iter()
                .any(|p| (p[0] - 30.0).abs() < 0.3 && (p[1] + 10.0).abs() < 0.05),
            "the second bends the other way"
        );
    }

    #[test]
    fn an_arc_goes_round_its_centre_the_way_its_flags_say() {
        let half = |d: &str| {
            let points = along(d);
            for p in &points {
                assert!(
                    (p[0].hypot(p[1]) - 10.0).abs() < 0.005,
                    "{p:?} is not ten from the middle"
                );
            }
            points[points.len() / 2]
        };
        assert!(
            half("M-10 0A10 10 0 0 1 10 0")[1] < -9.9,
            "swept over the top"
        );
        assert!(half("M-10 0A10 10 0 0 0 10 0")[1] > 9.9, "and under");
        // The large way round, its flags written with nothing between them.
        let large = along("M10 0a10 10 0 11-10-10");
        assert!(
            large.iter().any(|p| p[0] < -9.9),
            "three quarters of the way"
        );
        // Radii too small to reach are grown until they do.
        assert!(half("M-10 0A1 1 0 0 1 10 0")[1] < -9.9);
        // And with none, it is a line.
        assert_eq!(along("M0 0A0 5 0 0 1 9 9"), vec![[0.0, 0.0], [9.0, 9.0]]);
    }

    #[test]
    fn a_path_that_goes_wrong_is_what_it_was_up_to_there() {
        assert_eq!(along("M0 0L5 5L6"), vec![[0.0, 0.0], [5.0, 5.0]]);
        assert_eq!(along("M0 0L5 5 fish"), vec![[0.0, 0.0], [5.0, 5.0]]);
        for nothing in ["", "L5 5", "none", "M", "M3 3"] {
            assert!(svg_path::parse(nothing).is_empty(), "{nothing:?}");
        }
    }

    #[test]
    fn a_closed_path_ends_where_it_began_and_the_next_begins_there() {
        let paths = svg_path::parse("M1 1h4v4zl-1-1");
        assert_eq!(paths.len(), 2);
        let first = paths[0].points(&STRAIGHT, 0.01);
        assert_eq!(first.first(), first.last());
        assert_eq!(
            paths[1].points(&STRAIGHT, 0.01),
            vec![[1.0, 1.0], [0.0, 0.0]]
        );
    }

    #[test]
    fn a_curve_is_flattened_in_the_picture_s_units_and_not_its_own() {
        let circle = svg_path::ellipse(0.0, 0.0, 1.0, 1.0);
        let grown = [100.0, 0.0, 0.0, 100.0, 0.0, 0.0];
        let points = circle[0].points(&grown, 0.05);
        for pair in points.windows(2) {
            let middle = [
                (pair[0][0] + pair[1][0]) / 2.0,
                (pair[0][1] + pair[1][1]) / 2.0,
            ];
            assert!(
                (middle[0].hypot(middle[1]) - 100.0).abs() < 0.08,
                "a chord strays {}",
                100.0 - middle[0].hypot(middle[1])
            );
        }
        assert!(points.len() < 130, "and no finer: {}", points.len());
    }

    #[test]
    fn a_rounded_corner_is_no_rounder_than_half_a_side() {
        let points = svg_path::rect(0.0, 0.0, 20.0, 10.0, 99.0, 99.0)[0].points(&STRAIGHT, 0.01);
        assert!(points.contains(&[10.0, 0.0]), "{points:?}");
        assert!(points.iter().all(|p| (0.0..=20.0).contains(&p[0])));
        assert_eq!(
            svg_path::rect(1.0, 2.0, 3.0, 4.0, 0.0, 5.0)[0]
                .points(&STRAIGHT, 0.01)
                .len(),
            5,
            "one corner of none is square"
        );
    }
}

/// A path in a picture 200 by 100, as the host hands one over.
fn shape(d: &str) -> SvgShape {
    serde_json::from_value(serde_json::json!({
        "form": "path", "d": d, "matrix": STRAIGHT
    }))
    .expect("a shape says no more than its form and its matrix")
}

fn filled(d: &str, colour: &str) -> SvgShape {
    SvgShape {
        fill: vec![colour.into()],
        ..shape(d)
    }
}

fn lined(d: &str, width: f64) -> SvgShape {
    SvgShape {
        stroke: vec!["rgb(30, 30, 30)".into()],
        stroke_width: width,
        ..shape(d)
    }
}

fn picture_of(shapes: Vec<SvgShape>) -> SvgShapes {
    SvgShapes {
        frame: [0.0, 0.0, 200.0, 100.0],
        shapes,
    }
}

/// Each object's strokes and areas, back in the picture's own units: `(points, half)` and
/// rings.
type Object = (Vec<(Vec<[f64; 2]>, f64)>, Vec<(u32, Vec<[f64; 2]>)>);
fn objects(lines: &TraceLines) -> Vec<Object> {
    assert!(lines.well_formed());
    lines
        .objects()
        .into_iter()
        .map(|(strokes, areas)| {
            (
                strokes
                    .iter()
                    .map(|s| {
                        (
                            s.points
                                .iter()
                                .map(|p| [p[0] * 200.0, p[1] * 100.0])
                                .collect(),
                            s.points[0][2] * 200.0,
                        )
                    })
                    .collect(),
                areas
                    .iter()
                    .map(|a| {
                        (
                            a.rgb,
                            a.ring
                                .iter()
                                .map(|p| [p[0] * 200.0, p[1] * 100.0])
                                .collect(),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

const RED: &str = "rgb(224, 49, 49)";
const BLUE: &str = "rgb(25, 113, 194)";

mod the_way_a_pen_goes {
    use super::*;

    #[test]
    fn along_each_line_as_wide_as_it_is_and_round_each_colour_before_it_is_laid_in() {
        let own = picture_of(vec![
            lined("M20 20H120", 4.0),
            filled("M20 50h40v40h-40z", RED),
        ]);
        let drawn = objects(&own.lines().expect("a drawing"));
        assert_eq!(drawn.len(), 2);
        let (lines, areas) = &drawn[0];
        assert_eq!(lines[0].0, vec![[20.0, 20.0], [120.0, 20.0]]);
        assert_close_msg(lines[0].1, 2.0, "half its width");
        assert!(areas.is_empty());
        let (lines, areas) = &drawn[1];
        assert_eq!(lines.len(), 1, "its edge");
        assert_eq!(lines[0].0.len(), 5, "all the way round");
        assert_eq!(areas[0].0, 0xe03131);
    }

    /// The transform puts a shape in the picture, and widens its line as it widens it.
    #[test]
    fn a_shape_goes_where_its_matrix_puts_it() {
        let mut turned = lined("M0 0H10", 2.0);
        // A quarter turn, twice as large, moved to 50, 30.
        turned.matrix = [0.0, 2.0, -2.0, 0.0, 50.0, 30.0];
        let drawn = objects(&picture_of(vec![turned]).lines().expect("a drawing"));
        let (points, half) = &drawn[0].0[0];
        assert_close(points[1][0], 50.0);
        assert_close(points[1][1], 50.0);
        assert_close(*half, 2.0);
    }

    /// What is uncovered is the finished picture: the sky laid in first would show all of
    /// it at once.
    #[test]
    fn a_colour_waits_for_everything_that_lies_on_it() {
        let own = picture_of(vec![
            filled("M0 0h200v100h-200z", BLUE),
            filled("M10 10h80v80h-80z", RED),
            lined("M30 30h20", 3.0),
            filled("M150 40h20v20h-20z", "rgb(1, 2, 3)"),
        ]);
        let colours: Vec<Vec<u32>> = objects(&own.lines().expect("a drawing"))
            .iter()
            .map(|(_, areas)| areas.iter().map(|(rgb, _)| *rgb).collect())
            .collect();
        assert_eq!(
            colours,
            vec![vec![], vec![], vec![0xe03131], vec![0x010203, 0x1971c2]],
            "the red once its line is drawn, the sky last of all"
        );
    }

    /// Waiting is passed on: what waits for a shape waits for all that one waits for.
    #[test]
    fn a_colour_under_a_colour_that_waits_waits_as_long() {
        let own = picture_of(vec![
            filled("M10 10h50v50h-50z", RED),
            filled("M40 20h80v30h-80z", BLUE),
            lined("M90 30h20", 2.0),
        ]);
        let drawn = objects(&own.lines().expect("a drawing"));
        let last: Vec<u32> = drawn[2].1.iter().map(|(rgb, _)| *rgb).collect();
        assert_eq!(last, vec![0x1971c2, 0xe03131], "the topmost first");
    }

    #[test]
    fn a_line_is_drawn_only_where_it_is_seen() {
        let own = picture_of(vec![
            lined("M10 50H190", 2.0),
            filled("M80 30h40v40h-40z", RED),
        ]);
        let drawn = objects(&own.lines().expect("a drawing"));
        let ends: Vec<(f64, f64)> = drawn[0]
            .0
            .iter()
            .map(|(points, _)| (points[0][0], points[points.len() - 1][0]))
            .collect();
        assert_eq!(ends.len(), 2, "either side of what hides it: {ends:?}");
        assert!((ends[0].1 - 80.0).abs() < 1.3 && (ends[1].0 - 120.0).abs() < 1.3);
        // A see-through one hides nothing.
        let mut glass = filled("M80 30h40v40h-40z", RED);
        glass.fill_opacity = 0.5;
        let own = picture_of(vec![lined("M10 50H190", 2.0), glass]);
        assert_eq!(objects(&own.lines().expect("a drawing"))[0].0.len(), 1);
    }

    /// A sky's edge is the picture's: nobody draws the edge of the paper.
    #[test]
    fn a_colour_s_edge_that_is_the_picture_s_is_not_drawn() {
        let own = picture_of(vec![filled("M0 60H200V100H0Z", BLUE)]);
        let drawn = objects(&own.lines().expect("a drawing"));
        assert_eq!(drawn[0].0.len(), 1, "its top and no more");
        assert!(drawn[0].0[0].0.iter().all(|p| (p[1] - 60.0).abs() < 1.0));
        assert_eq!(drawn[0].1.len(), 1);
    }

    /// A shape that stands against the picture's side and does not run on past it is a shape
    /// with a side there: an icon fills its box, and its bottom is as much a line of it as
    /// its roof.
    #[test]
    fn a_shape_that_only_touches_the_picture_s_edge_is_gone_all_the_way_round() {
        // A house that stands on the bottom of its box and reaches the top and both sides.
        let house = "M100 0L200 50H170V100H30V50H0Z";
        let own = picture_of(vec![filled(house, RED)]);
        let drawn = objects(&own.lines().expect("a drawing"));
        let strokes = &drawn[0].0;
        assert_eq!(strokes.len(), 1, "one line, all the way round");
        let gone: f64 = strokes[0]
            .0
            .windows(2)
            .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
            .sum();
        // Two slopes, four short level sides, two walls and the ground.
        let round = 2.0 * 100.0_f64.hypot(50.0) + 2.0 * 30.0 + 2.0 * 50.0 + 140.0;
        assert!((gone - round).abs() < 0.5, "{gone} of {round}");
    }

    /// A design program rounds each step of a path, and its bottom comes out a tenth of a
    /// unit below the box: that much of it is on the edge and not past it.
    #[test]
    fn a_hair_past_the_picture_s_edge_is_on_it() {
        let own = picture_of(vec![filled("M40 20H160V100.1H40Z", RED)]);
        let drawn = objects(&own.lines().expect("a drawing"));
        assert_eq!(drawn[0].0.len(), 1, "one line, the ground with the rest");
        let line = &drawn[0].0[0].0;
        assert_eq!(line.first(), line.last(), "all the way round");
    }

    #[test]
    fn what_sticks_out_of_the_picture_is_cut_off_at_its_edge() {
        let own = picture_of(vec![
            lined("M-50 50H250", 2.0),
            filled("M150 -20h100v60h-100z", RED),
        ]);
        let lines = own.lines().expect("a drawing");
        assert!(lines
            .strokes
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1])));
        assert!(lines.areas.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(objects(&lines)[0].0[0].0, vec![[0.0, 50.0], [200.0, 50.0]]);
    }

    /// Line art written as outlines: going along both edges of every line is no way to
    /// draw it, so it is read as pixels are, down the middle of each.
    #[test]
    fn line_art_written_as_outlines_is_not_drawn_by_its_shapes() {
        let frame = "M20 20h100v3h-100zM20 80h100v3h-100zM20 20h3v63h-3zM117 20h3v63h-3z";
        assert_eq!(picture_of(vec![filled(frame, RED)]).lines(), None);
        // A ring drawn as two circles is a thin line too.
        let ring = "M50 20a30 30 0 1 0 .01 0zM50 22a28 28 0 1 1 -.01 0z";
        assert_eq!(picture_of(vec![filled(ring, RED)]).lines(), None);
        // And so is an icon's: a ring two wide of twenty-four.
        let icon = SvgShapes {
            frame: [0.0, 0.0, 24.0, 24.0],
            shapes: vec![filled(
                "M12 1a11 11 0 1 0 .01 0zM12 3a9 9 0 1 1 -.01 0z",
                RED,
            )],
        };
        assert_eq!(icon.lines(), None);
        // One line among them, and it is a drawing.
        assert!(picture_of(vec![filled(frame, RED), lined("M5 5H9", 1.0)])
            .lines()
            .is_some());
        assert!(picture_of(vec![filled("M20 20h60v60h-60z", RED)])
            .lines()
            .is_some());
    }

    #[test]
    fn a_picture_with_nothing_to_see_or_far_too_much_has_no_way_through_it() {
        assert_eq!(picture_of(vec![]).lines(), None);
        assert_eq!(picture_of(vec![shape("M0 0H50")]).lines(), None, "no paint");
        assert_eq!(
            picture_of(vec![lined("M300 0H350", 2.0)]).lines(),
            None,
            "outside it"
        );
        let many = (0..1_600)
            .map(|i| lined(&format!("M{} 10v2", i % 200), 1.0))
            .collect();
        assert_eq!(picture_of(many).lines(), None);
        let no_box = SvgShapes {
            frame: [0.0, 0.0, 0.0, 100.0],
            shapes: vec![lined("M0 0H50", 1.0)],
        };
        assert_eq!(no_box.lines(), None);
    }

    /// Writing has no path here: its box is laid in like a colour, so that it comes in at
    /// its turn and not with what is left over at the end.
    #[test]
    fn what_is_no_path_is_laid_in_at_its_turn() {
        let mut words = shape("M20 20h60v20h-60z");
        words.unread = true;
        let own = picture_of(vec![filled("M0 0h200v100h-200z", BLUE), words]);
        let drawn = objects(&own.lines().expect("a drawing"));
        assert!(drawn[1].0.is_empty(), "no edge to go along");
        assert_eq!(drawn[1].1.len(), 2, "it, and then the sky behind it");
        assert_eq!(own.stats().areas, 1, "and it is nothing on the board");
    }

    /// Sorted from left to right the sky is the leftmost thing there is, and would still
    /// show everything at once.
    #[test]
    fn whatever_the_order_a_colour_comes_after_what_lies_on_it() {
        let own = picture_of(vec![
            filled("M0 0h200v100h-200z", BLUE),
            filled("M120 30h30v30h-30z", RED),
            filled("M30 30h30v30h-30z", RED),
        ]);
        let plan = DrawPlan::of(&own.lines().expect("a drawing")).expect("a plan");
        for order in [DrawOrder::Across, DrawOrder::Down, DrawOrder::Inward] {
            let areas: Vec<Vec<[f64; 2]>> = plan
                .in_order(order)
                .into_iter()
                .flat_map(|object| object.areas)
                .collect();
            assert_eq!(areas.len(), 3);
            assert!(
                areas[2].iter().any(|p| p[0] == 0.0),
                "{order:?}: the sky is last"
            );
        }
        let across = plan.in_order(DrawOrder::Across);
        let first = across.iter().find(|o| !o.areas.is_empty()).expect("one");
        assert!(first.areas[0][0][0] < 0.35, "the left one of the two first");
    }
}

const PICTURE: &str = "data:image/svg+xml;base64,PHN2Zy8+";

fn image() -> DrawElement {
    let mut image = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 50.0,
            width: 400.0,
            height: 200.0,
        },
    );
    image.id = "pic".into();
    image.data_url = Some(PICTURE.into());
    image
}

fn options() -> VectorizeOptions {
    VectorizeOptions {
        keep_original: false,
        limits: VectorizeLimits {
            max_elements: 20_000,
            max_points_per_element: 10_000,
            max_trace_shapes: 5_000,
            max_data_url_length: 6 * 1024 * 1024,
            max_group_depth: 32,
        },
    }
}

/// `shapes` put on the board in place of a picture twice their size, at 100, 50.
fn on_board(shapes: Vec<SvgShape>) -> Vec<DrawElement> {
    let mut engine = engine_with_scene(vec![image()]);
    let ids = engine
        .vectorize_to_own_shapes("pic", &picture_of(shapes), options())
        .expect("taken");
    let made: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect();
    assert_eq!(
        ids,
        made.iter().map(|e| e.id.clone()).collect::<Vec<_>>(),
        "bottom first, and nothing else left"
    );
    made
}

/// The world place of each of an element's points.
fn places(element: &DrawElement) -> Vec<[f64; 2]> {
    element
        .points
        .as_deref()
        .expect("a line")
        .iter()
        .map(|p| [element.x + p[0], element.y + p[1]])
        .collect()
}

mod as_things_on_the_board {
    use super::*;

    #[test]
    fn a_line_is_a_freehand_stroke_of_one_width_where_the_picture_has_it() {
        let made = on_board(vec![SvgShape {
            flat_ends: false,
            ..lined("M10 20C40 0 60 40 90 20", 3.0)
        }]);
        let stroke = &made[0];
        assert_eq!(stroke.kind, DrawElementType::Freedraw);
        assert_close(stroke.stroke_width, 6.0);
        let pressures = stroke.pressures.as_deref().expect("its own width");
        assert!(pressures.iter().all(|p| *p == 1.0), "{pressures:?}");
        assert_eq!(pressures.len(), stroke.points.as_deref().unwrap().len());
        assert_eq!(stroke.stroke_color, "#1e1e1e");
        let places = places(stroke);
        assert_eq!(places[0], [120.0, 90.0]);
        assert_eq!(places[places.len() - 1], [280.0, 90.0]);
    }

    /// A line drawn up or to the left goes past its first point on the other side: it is
    /// kept by the corner of its box, as one drawn by hand is, and a click anywhere along
    /// it picks it up.
    #[test]
    fn a_line_is_picked_up_wherever_it_is_drawn() {
        for d in ["M10 20C40 0 60 40 90 20", "M90 45L50 5L10 30", "M80 40H20"] {
            let made = on_board(vec![lined(d, 3.0)]);
            let line = &made[0];
            let [min_x, min_y, ..] = points_bounds(line.points.as_deref().unwrap());
            assert_eq!([min_x, min_y], [0.0, 0.0], "{d}: from its box's corner");
            for [x, y] in places(line) {
                assert!(hit_test_element(line, x, y, 1.0), "{d}: at {x}, {y}");
            }
        }
    }

    /// One kept by its first point, as boards made before that have them, is picked up
    /// where it is too.
    #[test]
    fn a_line_kept_by_its_first_point_is_picked_up_where_it_is() {
        let mut line = on_board(vec![lined("M90 45L50 5L10 30", 3.0)]).remove(0);
        let first = line.points.as_deref().unwrap()[0];
        let there = places(&line);
        line.x += first[0];
        line.y += first[1];
        for p in line.points.as_mut().unwrap() {
            *p = [p[0] - first[0], p[1] - first[1]];
        }
        for [x, y] in there {
            assert!(hit_test_element(&line, x, y, 1.0), "at {x}, {y}");
        }
        assert!(
            !hit_test_element(&line, line.x + line.width / 2.0, line.y + 20.0, 1.0),
            "and not where it is not"
        );
    }

    /// The board's pen has round ends only: a line whose ends are flat stops half its
    /// width short, so that its ink ends where the picture's does.
    #[test]
    fn a_line_with_flat_ends_ends_where_it_did() {
        let made = on_board(vec![SvgShape {
            flat_ends: true,
            ..lined("M10 20H90", 4.0)
        }]);
        let places = places(&made[0]);
        assert_eq!(places[0], [124.0, 90.0]);
        assert_eq!(places[places.len() - 1], [276.0, 90.0]);
    }

    #[test]
    fn a_colour_with_a_line_round_it_is_one_thing_and_under_a_hair_it_is_two() {
        let ringed = |width: f64| SvgShape {
            stroke: vec!["#1e1e1e".into()],
            stroke_width: width,
            ..filled("M20 20h40v40h-40z", RED)
        };
        let made = on_board(vec![ringed(2.0)]);
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].background_color, "#e03131");
        assert_eq!(made[0].fill_style, FillStyle::Solid);
        assert_close(made[0].stroke_width, 4.0);
        let points = made[0].points.as_deref().unwrap();
        assert_eq!(
            points.first(),
            points.last(),
            "a loop, or it is not coloured"
        );

        let made = on_board(vec![ringed(0.5)]);
        assert_eq!(made.len(), 2, "a hair does not hide how the colour is laid");
        assert_eq!(made[0].kind, DrawElementType::Line);
        assert_eq!(made[0].background_color, "#e03131");
        assert_eq!(made[1].background_color, "transparent");
    }

    #[test]
    fn a_hole_stays_a_hole_by_either_rule() {
        // Wound the same way round, which only the even-odd rule makes a hole of.
        let same = "M20 20h60v60h-60zM40 40h20v20h-20z";
        let other = "M20 20h60v60h-60zM40 40v20h20v-20z";
        let hole = |d: &str, even_odd: bool| {
            let made = on_board(vec![SvgShape {
                even_odd,
                ..filled(d, RED)
            }]);
            let areas: Vec<f64> = made
                .iter()
                .map(|element| {
                    let points = element.points.as_deref().unwrap();
                    points
                        .windows(2)
                        .map(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1])
                        .sum::<f64>()
                        .abs()
                        / 2.0
                })
                .collect();
            areas
        };
        let whole = 120.0 * 120.0;
        let holed = whole - 40.0 * 40.0;
        assert_eq!(hole(same, true), vec![holed]);
        assert_eq!(hole(other, false), vec![holed]);
        assert_eq!(hole(same, false), vec![whole], "no hole, and nothing twice");
        // Two that stand apart are two things — and so are bars that cross at their ends,
        // though most of the corners of one are in the others.
        assert_eq!(hole("M0 0h10v10h-10zM50 0h10v10h-10z", false).len(), 2);
        let frame = "M20 20h60v4h-60zM20 20h4v60h-4zM20 76h60v4h-60z";
        assert_eq!(hole(frame, false).len(), 3);
    }

    #[test]
    fn a_broken_line_is_its_dashes_in_a_group_of_their_own() {
        let made = on_board(vec![
            lined("M5 90H20", 1.0),
            SvgShape {
                dashes: vec![10.0, 5.0],
                dash_from: 5.0,
                ..lined("M10 20H50", 2.0)
            },
        ]);
        let dashes: Vec<(f64, f64)> = made[1..]
            .iter()
            .map(|dash| {
                let places = places(dash);
                (places[0][0], places[places.len() - 1][0])
            })
            .collect();
        assert_eq!(
            dashes,
            vec![(120.0, 130.0), (140.0, 160.0), (170.0, 190.0)],
            "it begins half way into a dash, and ends in a gap"
        );
        let own = &made[1].group_ids[0];
        assert!(made[1..].iter().all(|dash| dash.group_ids[0] == *own));
        assert_eq!(made[1].group_ids.len(), 2);
        assert_eq!(made[0].group_ids.len(), 1);
    }

    /// How a gauge and a ruler draw their marks: one wide line, broken into slivers.
    #[test]
    fn a_dash_shorter_than_its_line_is_wide_is_a_bar_across_it() {
        for (dashes, long, count) in [
            (vec![3.0, 12.0], 3.0, 4),
            (vec![2.0, 2.0], 2.0, 15),
            (vec![14.0, 6.0], 14.0, 3),
        ] {
            let made = on_board(vec![SvgShape {
                dashes: dashes.clone(),
                flat_ends: true,
                ..lined("M20 40H80", 20.0)
            }]);
            assert_eq!(made.len(), count, "{dashes:?}");
            // Two units of the board to one of the picture's: as long as the dash one way,
            // and as wide as the line the other, its round ends in it.
            let bar = &made[0];
            assert_close(bar.stroke_width, 2.0 * long);
            let places = places(bar);
            let (top, bottom) = (places[0], places[places.len() - 1]);
            assert_close(top[0], 100.0 + 2.0 * (20.0 + long / 2.0));
            assert_close(bottom[0], top[0]);
            assert_close((bottom[1] - top[1]).abs() + bar.stroke_width, 40.0);
            assert_close((bottom[1] + top[1]) / 2.0, 130.0);
        }
        // A line with nothing broken about it, and shorter than it is wide.
        let made = on_board(vec![SvgShape {
            flat_ends: true,
            ..lined("M40 40H44", 20.0)
        }]);
        assert_eq!(made.len(), 1);
        assert_close(made[0].stroke_width, 8.0);
    }

    /// `pathLength` says how long the path is to be taken to be, and its dashes are said in
    /// that.
    #[test]
    fn dashes_are_as_long_as_the_path_says_it_is() {
        let made = on_board(vec![SvgShape {
            dashes: vec![1.0, 1.0],
            dash_from: 0.5,
            path_length: 10.0,
            ..lined("M20 40H80", 2.0)
        }]);
        let dashes: Vec<(f64, f64)> = made
            .iter()
            .map(|dash| {
                let places = places(dash);
                (places[0][0], places[places.len() - 1][0])
            })
            .collect();
        // Sixty units taken as ten: six to one, and twice that on the board.
        assert_eq!(dashes.len(), 6, "{dashes:?}");
        for (dash, want) in dashes.iter().zip([
            (140.0, 146.0),
            (158.0, 170.0),
            (182.0, 194.0),
            (206.0, 218.0),
            (230.0, 242.0),
            (254.0, 260.0),
        ]) {
            assert_close(dash.0, want.0);
            assert_close(dash.1, want.1);
        }
    }

    /// `<g>`s a drawing program wraps everything in say nothing; the ones that tell some
    /// things from others are kept, the innermost first as an element has them.
    #[test]
    fn its_groups_are_kept_and_the_ones_that_say_nothing_are_not() {
        let grouped = |x: i32, groups: &[u32]| SvgShape {
            groups: groups.to_vec(),
            ..lined(&format!("M{x} 10v20"), 2.0)
        };
        let made = on_board(vec![
            grouped(10, &[1, 2, 3]),
            grouped(20, &[1, 2, 3]),
            grouped(30, &[1, 2, 4]),
            grouped(40, &[1, 5]),
        ]);
        let of = |i: usize| made[i].group_ids.clone();
        let whole = of(3);
        assert_eq!(whole.len(), 1, "alone in its group, and 1 is everything");
        assert_eq!(of(2).len(), 2, "4 holds one thing: {:?}", of(2));
        assert_eq!(of(0).len(), 3);
        assert_eq!(of(0), of(1));
        assert_eq!(of(0)[1..], of(2)[..]);
        assert_eq!(of(2)[1..], whole[..]);
    }

    #[test]
    fn a_blend_of_colours_is_the_mean_of_them_and_strengths_multiply() {
        let made = on_board(vec![SvgShape {
            fill: vec!["rgb(0, 0, 0)".into(), "rgba(200, 100, 50, 1)".into()],
            fill_opacity: 0.5,
            opacity: 0.5,
            ..shape("M20 20h40v40h-40z")
        }]);
        assert_eq!(made[0].background_color, "#643219");
        assert_close(made[0].opacity, 25.0);
        // Nothing there is nothing made.
        let clear = SvgShape {
            fill: vec!["rgba(0, 0, 0, 0)".into()],
            ..shape("M0 0h40v40h-40z")
        };
        assert_eq!(picture_of(vec![clear]).stats(), OwnStats::default());
    }

    #[test]
    fn it_is_one_step_and_goes_where_the_picture_is_turned_and_mirrored() {
        let mut turned = image();
        turned.angle = std::f64::consts::FRAC_PI_2;
        turned.width = -400.0;
        turned.x = 500.0;
        let mut engine = engine_with_scene(vec![turned]);
        engine
            .vectorize_to_own_shapes("pic", &picture_of(vec![lined("M0 50H50", 2.0)]), options())
            .expect("taken");
        let stroke = engine
            .get_scene()
            .into_iter()
            .find(|e| !e.is_deleted)
            .unwrap();
        // The picture's left middle, mirrored to its right, turned down.
        assert_eq!(places(&stroke)[0], [300.0, 350.0]);
        engine.undo();
        let live: Vec<String> = engine
            .get_scene()
            .into_iter()
            .filter(|e| !e.is_deleted)
            .map(|e| e.id)
            .collect();
        assert_eq!(live, vec!["pic".to_string()]);
    }

    #[test]
    fn it_is_refused_as_a_trace_is() {
        let mut engine = engine_with_scene(vec![image()]);
        let one = picture_of(vec![lined("M0 50H50", 2.0)]);
        let mut few = options();
        few.limits.max_trace_shapes = 0;
        for (id, shapes, options, refusal) in [
            ("nobody", &one, options(), VectorizeRefusal::NotAnImage),
            ("pic", &one, few, VectorizeRefusal::TooManyShapes),
            (
                "pic",
                &picture_of(vec![]),
                options(),
                VectorizeRefusal::Empty,
            ),
            (
                "pic",
                &SvgShapes::default(),
                options(),
                VectorizeRefusal::Malformed,
            ),
        ] {
            assert_eq!(
                engine.vectorize_to_own_shapes(id, shapes, options),
                Err(refusal)
            );
        }
        assert_eq!(engine.get_scene().len(), 1);
    }

    #[test]
    fn what_the_dialog_says_is_what_is_made() {
        let shapes = vec![
            lined("M10 20H90", 2.0),
            filled("M20 40h40v40h-40zM100 40h40v40h-40z", RED),
        ];
        let own = picture_of(shapes.clone());
        let made = on_board(shapes);
        assert_eq!(own.stats().lines, 1);
        assert_eq!(own.stats().areas, 2);
        assert_eq!(made.len(), 3);
        let preview = own.preview();
        assert_eq!(preview.matches("<path").count(), 3);
        assert_close(svg_width(&preview), 1000.0);
        assert_close(svg_height(&preview), 500.0);
    }
}

#[test]
fn a_picture_keeps_its_own_shapes_as_its_plan_like_any_other() {
    let mut engine = engine_with_scene(vec![image()]);
    let own = picture_of(vec![lined("M20 20H120", 4.0)]);
    assert_eq!(engine.set_draw_plan_of_shapes("pic", &own), Ok(()));
    let plan = engine.get_scene()[0].draw_plan.clone().expect("kept");
    assert_eq!(plan.objects[0].lines[0].points.len(), 2);
    assert!(!plan.scribble);
    engine.undo();
    assert!(
        engine.get_scene()[0].draw_plan.is_some(),
        "no step of anybody's"
    );

    // Not drawn by its shapes: to be read another way, and not a photograph.
    let outlined = picture_of(vec![filled("M20 20h100v2h-100z", RED)]);
    assert_eq!(
        engine.set_draw_plan_of_shapes("pic", &outlined),
        Err(PlanRefusal::NotDrawnByItsShapes)
    );
    assert_eq!(
        engine.set_draw_plan_of_shapes("nobody", &own),
        Err(PlanRefusal::NotAPicture)
    );
    engine.set_playback("nowhere", 0.0);
    assert_eq!(
        engine.set_draw_plan_of_shapes("pic", &outlined),
        Err(PlanRefusal::Busy),
        "asked again later, whatever it holds"
    );
}

/// A few characters of SVG must not cost a billion steps.
#[test]
fn a_line_that_runs_a_billion_units_past_the_picture_is_read_at_once() {
    let far = "M-1000000000 50H1000000000";
    let mut broken = lined(far, 4.0);
    broken.dashes = vec![1.0, 1.0];
    let shapes = picture_of(vec![
        lined(far, 4.0),
        filled("M20 20H80V80H20Z", "rgb(200, 0, 0)"),
        broken,
        lined(far, 4.0),
    ]);
    let began = std::time::Instant::now();
    let pieces = shapes.pieces();
    let _ = shapes.lines();
    // The broken one is its hundred dashes in the picture, and none of those outside it.
    assert!(
        (100..110).contains(&pieces.len()),
        "{} pieces",
        pieces.len()
    );
    let took = began.elapsed();
    assert!(took.as_secs() < 5, "it took {took:?}");
}
