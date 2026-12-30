//! A picture drawn in along its own lines, and a picture turned into lines
//! (`scene/draw_plan.rs`, `render/reveal.rs` › `uncover`, `engine/picture_plan.rs`,
//! `engine/vectorize.rs` › `vectorize_to_lines`).
//!
//! No oracle — Excalidraw animates nothing: a fresh design, 2026-12-29
//! (`docs/reference/playback.md` › "A picture is drawn in"). The plan is read off a
//! picture's pixels in another crate; these are the rules for what is made of it here,
//! on plans written out by hand so that every number below can be checked on paper.

mod common;
use common::*;
use draw_engine::engine::vectorize::{VectorizeLimits, VectorizeOptions, VectorizeRefusal};
use draw_engine::engine::{PictureDraws, PlanRefusal};
use draw_engine::freehand::{radius_for_pressure, THINNING};
use draw_engine::render::reveal::*;
use draw_engine::scene::draw_plan::*;
use draw_engine::scene::playback::{MAX_PICTURE_MS, MIN_PICTURE_MS, SCRIBBLE_MS};
use draw_engine::*;

const FRAME: &str = "scene";
const PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const LIMITS: VectorizeLimits = VectorizeLimits {
    max_elements: 20_000,
    max_points_per_element: 10_000,
    max_trace_shapes: 5_000,
    max_data_url_length: 6 * 1024 * 1024,
    max_group_depth: 32,
};

fn options(keep_original: bool) -> VectorizeOptions {
    VectorizeOptions {
        keep_original,
        limits: LIMITS,
    }
}

/// One stroke of a hand-written picture: its colour and its points as `x, y, half-width`
/// in the picture's own pixels.
type Stroke<'a> = (u32, &'a [[f64; 3]]);
/// One area: its colour and its outline in pixels.
type Area<'a> = (u32, &'a [[f64; 2]]);

/// What `draw-trace` would hand over for a picture `w` by `h` holding `objects`.
fn lines(w: f64, h: f64, objects: &[(&[Stroke], &[Area])]) -> TraceLines {
    let mut flat = TraceLines {
        aspect: w / h,
        ..TraceLines::default()
    };
    for (strokes, areas) in objects {
        flat.objects.push(strokes.len() as u32);
        flat.objects.push(areas.len() as u32);
        for (rgb, points) in *strokes {
            flat.stroke_colours.push(*rgb);
            flat.stroke_lengths.push(points.len() as u32);
            flat.strokes
                .extend(points.iter().flat_map(|p| [p[0] / w, p[1] / h, p[2] / w]));
        }
        for (rgb, ring) in *areas {
            flat.area_colours.push(*rgb);
            flat.area_lengths.push(ring.len() as u32);
            flat.areas
                .extend(ring.iter().flat_map(|p| [p[0] / w, p[1] / h]));
        }
    }
    flat
}

const BLACK: u32 = 0x1e1e1e;
const GREEN: u32 = 0x2f9e44;

/// A picture 200 by 100: a line across its top half from the left, a line down its right
/// side, and a green square in its bottom-left corner — two objects.
fn two_objects() -> TraceLines {
    lines(
        200.0,
        100.0,
        &[
            (
                &[(BLACK, &[[20.0, 20.0, 2.0], [120.0, 20.0, 2.0]])],
                &[(
                    GREEN,
                    &[
                        [20.0, 50.0],
                        [60.0, 50.0],
                        [60.0, 90.0],
                        [20.0, 90.0],
                        [20.0, 50.0],
                    ],
                )],
            ),
            (
                &[(
                    BLACK,
                    &[[180.0, 10.0, 3.0], [180.0, 60.0, 1.0], [180.0, 90.0, 3.0]],
                )],
                &[],
            ),
        ],
    )
}

fn frame() -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        },
    );
    frame.id = FRAME.into();
    frame
}

fn picture(id: &str) -> DrawElement {
    let mut image = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 50.0,
            width: 400.0,
            height: 200.0,
        },
    );
    image.id = id.into();
    image.data_url = Some(PICTURE.into());
    image.frame_id = Some(FRAME.into());
    image
}

fn element(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .expect("in the scene")
}

fn live(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect()
}

/// Whether `point` is under what has been uncovered: in a straight piece of a fat line,
/// in one of its discs, or in an area wholly laid in.
fn covered(uncovered: &Uncovered, point: [f64; 2]) -> bool {
    let inside = |ring: &[[f64; 2]]| {
        let mut within = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                within = !within;
            }
        }
        within
    };
    uncovered.quads.iter().any(|quad| inside(quad))
        || uncovered
            .discs
            .iter()
            .any(|disc| (point[0] - disc[0]).hypot(point[1] - disc[1]) <= disc[2])
        || uncovered.areas.iter().any(|area| inside(area))
}

/// Twice a ring's area, positive when it runs clockwise as a canvas sees it.
fn winding(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

// ------------------------------------------------------------------- the kept plan

#[test]
fn a_plan_is_kept_as_a_short_text_and_reads_back_as_it_was() {
    let plan = DrawPlan::of(&two_objects()).expect("a plan");
    assert!(plan.text().starts_with("p1:"), "{}", plan.text());
    assert!(plan.text().len() < 200, "{} characters", plan.text().len());
    assert!(!plan.scribble);
    assert_eq!(plan.objects.len(), 2);
    assert_eq!(plan.objects[0].lines.len(), 1);
    assert_eq!(plan.objects[0].areas.len(), 1);
    assert_eq!(plan.objects[1].lines.len(), 1);

    // To the sixteen bits a number is stored in.
    let first = &plan.objects[0].lines[0];
    assert!((first.points[0][0] - 0.1).abs() < 1e-4 && (first.points[0][1] - 0.2).abs() < 1e-4);
    assert!((first.points[1][0] - 0.6).abs() < 1e-4);
    assert!((plan.aspect - 2.0).abs() < 1e-6);

    let again = DrawPlan::decode(plan.text()).expect("it reads");
    assert_eq!(again, plan);
    assert_eq!(again.objects, plan.objects, "and says the same");
    assert_eq!(again.way(), plan.way());
}

#[test]
fn a_kept_line_is_fat_enough_to_cover_the_widest_of_its_mark() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    // A mark 2 to a side in a picture 200 wide: a quarter again, and a hair.
    let thin = plan.objects[0].lines[0].half;
    assert!(
        (thin - (1.25 * 2.0 / 200.0 + 0.0015)).abs() < 1e-4,
        "{thin}"
    );
    // One width for the whole line: its widest, 3 to a side.
    let wide = plan.objects[1].lines[0].half;
    assert!(
        (wide - (1.25 * 3.0 / 200.0 + 0.0015)).abs() < 1e-4,
        "{wide}"
    );
}

#[test]
fn the_pen_s_way_is_every_line_s_length_and_a_way_across_every_area() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    // In widths of the picture: 100 of 200 across, 80 of 200 down, and for the square
    // once and a half round half its box (40 + 40 of 200).
    let want = 0.5 + 0.4 + 1.5 * 0.4;
    assert!((plan.way() - want).abs() < 1e-3, "{}", plan.way());
}

#[test]
fn what_is_not_a_plan_is_no_plan() {
    for text in [
        "",
        "p1:",
        "p2:AAAA",
        "p1:not base64!",
        "p1:AAAA",
        "hello",
        &DrawPlan::of(&two_objects()).unwrap().text()[..40],
    ] {
        assert!(DrawPlan::decode(text).is_none(), "{text:?}");
    }
    // A plan of some later generation, whatever it holds: not read as this one.
    let later = DrawPlan::of(&two_objects())
        .unwrap()
        .text()
        .replacen("p1:", "p2:", 1);
    assert!(DrawPlan::decode(&later).is_none(), "{later}");
    // Counts that do not add up, a colour that is not one, a number that is not one.
    let good = two_objects();
    assert!(good.well_formed());
    let mut short = good.clone();
    short.strokes.pop();
    let mut odd = good.clone();
    odd.objects.push(1);
    let mut alpha = good.clone();
    alpha.stroke_colours[0] = 0x0100_0000;
    let mut nan = good.clone();
    nan.areas[1] = f64::NAN;
    let mut flat = good.clone();
    flat.aspect = 0.0;
    let mut more = good.clone();
    more.objects[0] = 5;
    for bad in [short, odd, alpha, nan, flat, more] {
        assert!(!bad.well_formed(), "{bad:?}");
        assert!(DrawPlan::of(&bad).is_none());
    }
    assert!(DrawPlan::of(&TraceLines {
        aspect: 1.0,
        ..TraceLines::default()
    })
    .is_none());
}

#[test]
fn a_plan_too_long_to_keep_is_made_coarser_until_it_fits() {
    // One line of fourteen thousand points: a slow wave with a jitter of four pixels on
    // it from one point to the next. At the fineness a plan is first tried at every
    // point of it is kept, which is more than may be stored.
    let points: Vec<[f64; 3]> = (0..14_000)
        .map(|i| {
            let t = f64::from(i) / 13_999.0;
            let jitter = if i % 2 == 0 { 4.0 } else { -4.0 };
            [1000.0 * t, 500.0 + 30.0 * (t * 31.4).sin() + jitter, 2.0]
        })
        .collect();
    let plan = DrawPlan::of(&lines(1000.0, 1000.0, &[(&[(BLACK, &points)], &[])])).expect("a plan");
    assert!(
        plan.text().len() <= MAX_DRAW_PLAN_LENGTH,
        "{}",
        plan.text().len()
    );
    // Coarser, and still the line it was: its slow wave, from end to end.
    let kept = &plan.objects[0].lines[0].points;
    assert!(kept.len() < 14_000 && kept.len() > 20, "{}", kept.len());
    let highest = kept.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    let lowest = kept.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!(
        lowest - highest > 0.05,
        "its wave is gone: {highest} to {lowest}"
    );
    assert!((kept[0][0]).abs() < 1e-3 && (kept[kept.len() - 1][0] - 1.0).abs() < 1e-3);
}

#[test]
fn a_plan_rides_on_its_picture_and_a_bad_one_does_not_cost_the_picture() {
    let mut image = picture("photo");
    image.draw_plan = Some(std::sync::Arc::new(DrawPlan::of(&two_objects()).unwrap()));
    let json = serde_json::to_string(&image).unwrap();
    assert!(json.contains(r#""drawPlan":"p1:"#), "{json}");
    let back: DrawElement = serde_json::from_str(&json).unwrap();
    assert_eq!(back.draw_plan, image.draw_plan);
    assert_eq!(serde_json::to_string(&back).unwrap(), json, "byte for byte");

    // A picture with none writes none.
    assert!(!serde_json::to_string(&picture("plain"))
        .unwrap()
        .contains("drawPlan"));

    // Whatever else is under that name reads as none, and the picture is still read.
    for value in [
        "7",
        "-3",
        "true",
        "null",
        r#""p9:what""#,
        "[1,2]",
        r#"{"a":1}"#,
        "1.5",
    ] {
        let odd = json.replacen(
            &format!("\"{}\"", image.draw_plan.as_ref().unwrap().text()),
            value,
            1,
        );
        let read: DrawElement = serde_json::from_str(&odd)
            .unwrap_or_else(|error| panic!("{value}: the picture was lost with its plan: {error}"));
        assert!(read.draw_plan.is_none(), "{value}");
        assert_eq!(read.data_url, image.data_url);
    }
}

// ------------------------------------------------------------------- uncovering

#[test]
fn nothing_is_uncovered_at_first_and_every_line_and_area_by_the_end() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    let (w, h) = (400.0, 200.0);
    let none = uncover(&plan, DrawOrder::Plan, w, h, 0.0);
    assert_eq!(none, Uncovered::default());

    let all = uncover(&plan, DrawOrder::Plan, w, h, PLAN_DRAWN_BY);
    assert_eq!(all.areas.len(), 1);
    assert!(all.brushing.is_none());
    assert!(
        all.tip.is_none(),
        "nothing left to draw: the pen is nowhere"
    );
    assert_eq!(
        all.rest, 0.0,
        "what the plan missed has not begun to come up"
    );
    // Along the mark, and a mark's half-width to either side of it.
    for (point, why) in [
        ([40.0, 40.0], "the first line's start"),
        ([35.5, 40.0], "before its start, under the round of it"),
        ([240.0, 40.0], "its end"),
        ([244.5, 40.0], "past its end, under the round of it"),
        ([140.0, 44.0], "its lower edge"),
        ([360.0, 20.0], "the second line's start"),
        ([360.0, 180.0], "its end"),
        ([365.5, 100.0], "beside it, where it is widest elsewhere"),
        ([80.0, 140.0], "the middle of the square"),
    ] {
        assert!(covered(&all, point), "{why}: {point:?}");
    }
    for (point, why) in [
        ([200.0, 120.0], "the paper between them"),
        ([140.0, 60.0], "well under the first line"),
    ] {
        assert!(!covered(&all, point), "{why}: {point:?}");
    }
}

#[test]
fn the_pen_goes_through_the_plan_at_one_speed_lines_then_colour_then_the_next_thing() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    let (w, h) = (400.0, 200.0);
    // The way: 0.5 for the first line, 0.6 for the square, 0.4 for the second line.
    let at = |way: f64| uncover(&plan, DrawOrder::Plan, w, h, PLAN_DRAWN_BY * way / 1.5);

    // Half way along the first line: its near half and no more.
    let early = at(0.25);
    assert!(covered(&early, [100.0, 40.0]));
    assert!(!covered(&early, [200.0, 40.0]));
    let tip = early.tip.expect("the pen is on the line");
    assert!(
        (tip[0] - 140.0).abs() < 0.5 && (tip[1] - 40.0).abs() < 0.5,
        "{tip:?}"
    );
    assert!(early.areas.is_empty() && early.brushing.is_none());

    // The first line drawn, the square part brushed: its outline, and bands across it.
    let brushing = at(0.5 + 0.35);
    assert!(covered(&brushing, [238.0, 40.0]));
    assert!(brushing.areas.is_empty(), "not wholly laid in yet");
    let now = brushing.brushing.as_ref().expect("the marker is at work");
    assert_eq!(now.outline.len(), 5);
    assert_eq!(
        now.bands.len(),
        4,
        "three sweeps of six, and half the fourth"
    );
    assert!(brushing.tip.is_some());
    assert!(
        !covered(&brushing, [360.0, 100.0]),
        "the second thing waits"
    );

    // Then the next thing: the square whole, the second line begun.
    let later = at(0.5 + 0.6 + 0.1);
    assert_eq!(later.areas.len(), 1);
    assert!(later.brushing.is_none());
    assert!(covered(&later, [360.0, 30.0]));
    assert!(!covered(&later, [360.0, 150.0]));
}

#[test]
fn what_the_plan_missed_comes_up_only_once_the_plan_is_drawn() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    let rest = |progress: f64| uncover(&plan, DrawOrder::Plan, 400.0, 200.0, progress).rest;
    assert_eq!(rest(0.5), 0.0);
    assert_eq!(rest(PLAN_DRAWN_BY), 0.0);
    assert_close(rest((PLAN_DRAWN_BY + 1.0) / 2.0), 0.5);
    assert_eq!(rest(1.0), 1.0);
    // And the drawing stays whole under it.
    let end = uncover(&plan, DrawOrder::Plan, 400.0, 200.0, 0.97);
    assert!(covered(&end, [360.0, 180.0]) && covered(&end, [80.0, 140.0]));
}

#[test]
fn every_piece_winds_the_same_way_so_overlapping_pieces_do_not_cancel() {
    // A zigzag, so pieces overlap at every corner; an area given the other way round.
    let picture = lines(
        100.0,
        100.0,
        &[(
            &[(
                BLACK,
                &[
                    [10.0, 10.0, 4.0],
                    [50.0, 60.0, 4.0],
                    [30.0, 20.0, 4.0],
                    [90.0, 90.0, 4.0],
                    [90.0, 10.0, 4.0],
                    [10.0, 80.0, 4.0],
                ],
            )],
            &[(
                GREEN,
                &[
                    [20.0, 60.0],
                    [20.0, 90.0],
                    [40.0, 90.0],
                    [40.0, 60.0],
                    [20.0, 60.0],
                ],
            )],
        )],
    );
    let plan = DrawPlan::of(&picture).unwrap();
    for progress in [0.2, 0.5, 0.7, PLAN_DRAWN_BY] {
        let uncovered = uncover(&plan, DrawOrder::Plan, 300.0, 300.0, progress);
        assert!(!uncovered.quads.is_empty());
        for quad in &uncovered.quads {
            assert!(winding(quad) > 0.0, "at {progress}: {quad:?}");
        }
        for area in &uncovered.areas {
            assert!(winding(area) > 0.0, "at {progress}: an area");
        }
        if let Some(brushing) = &uncovered.brushing {
            assert!(winding(&brushing.outline) > 0.0);
        }
    }
    // A sharp turn has a disc on it, or the outside of the corner is a notch.
    let all = uncover(&plan, DrawOrder::Plan, 300.0, 300.0, PLAN_DRAWN_BY);
    for corner in [[150.0, 180.0], [90.0, 60.0], [270.0, 270.0], [270.0, 30.0]] {
        assert!(
            all.discs
                .iter()
                .any(|disc| (disc[0] - corner[0]).hypot(disc[1] - corner[1]) < 0.5),
            "no disc at {corner:?}"
        );
    }
}

#[test]
fn a_line_is_as_fat_in_a_box_pulled_out_of_shape_as_it_was_in_the_picture() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    let half = plan.objects[0].lines[0].half;
    // The picture's own shape, twice the size: a width of the picture is 400.
    let same = uncover(&plan, DrawOrder::Plan, 400.0, 200.0, PLAN_DRAWN_BY);
    assert_close_msg(same.discs[0][2], half * 400.0, "at twice the size");
    // Pulled to a square of the same area: the mean of the two ways it was pulled.
    let side = (400.0f64 * 200.0).sqrt();
    let pulled = uncover(&plan, DrawOrder::Plan, side, side, PLAN_DRAWN_BY);
    assert_close_msg(
        pulled.discs[0][2],
        half * 400.0,
        "in a box of another shape",
    );
}

/// A fat line round a gentle curve: each turn is slight and the line so wide that its
/// straight pieces part at the outside, and paper would show in the wedges.
#[test]
fn a_fat_line_round_a_curve_leaves_no_notch_in_its_outside() {
    let ring: Vec<[f64; 3]> = (0..=48)
        .map(|i| {
            let turn = f64::from(i) * std::f64::consts::TAU / 48.0;
            [100.0 + 60.0 * turn.cos(), 100.0 + 60.0 * turn.sin(), 16.0]
        })
        .collect();
    let plan = DrawPlan::of(&lines(200.0, 200.0, &[(&[(BLACK, &ring)], &[])])).unwrap();
    let whole = uncover(&plan, DrawOrder::Plan, 200.0, 200.0, PLAN_DRAWN_BY);
    for step in 0..1_440 {
        let turn = f64::from(step) * std::f64::consts::TAU / 1_440.0;
        let at = [100.0 + 75.5 * turn.cos(), 100.0 + 75.5 * turn.sin()];
        assert!(covered(&whole, at), "a notch at {at:?}");
    }
}

#[test]
fn the_order_says_which_thing_and_which_line_comes_first() {
    let plan = DrawPlan::of(&two_objects()).unwrap();
    let first_point = |order: DrawOrder| {
        let ordered = plan.in_order(order);
        let object = &ordered[0];
        object.lines[0].points[0]
    };
    // As it comes: the plan's own first object, the line across the top.
    assert!((first_point(DrawOrder::Plan)[0] - 0.1).abs() < 1e-3);
    // Across and down: the same here — it is furthest left, and nothing is higher but
    // the second line, which begins a twentieth of the picture above it.
    assert!((first_point(DrawOrder::Across)[0] - 0.1).abs() < 1e-3);
    assert!(
        (first_point(DrawOrder::Down)[0] - 0.9).abs() < 1e-3,
        "the line down the right begins higher"
    );
    // Inward: the thing furthest from the middle of the picture, the line down its edge.
    assert!((first_point(DrawOrder::Inward)[0] - 0.9).abs() < 1e-3);
    // And inside one thing, its lines in that order too.
    let both = lines(
        100.0,
        100.0,
        &[(
            &[
                (BLACK, &[[80.0, 50.0, 1.0], [90.0, 50.0, 1.0]]),
                (BLACK, &[[10.0, 50.0, 1.0], [20.0, 50.0, 1.0]]),
            ],
            &[],
        )],
    );
    let plan = DrawPlan::of(&both).unwrap();
    assert!((plan.in_order(DrawOrder::Plan)[0].lines[0].points[0][0] - 0.8).abs() < 1e-3);
    assert!((plan.in_order(DrawOrder::Across)[0].lines[0].points[0][0] - 0.1).abs() < 1e-3);
}

#[test]
fn a_scribble_goes_across_the_box_row_by_row_and_leaves_none_of_it_covered() {
    let (w, h) = (300.0, 180.0);
    assert_eq!(scribble(w, h, 0.0), Uncovered::default());
    let (way, half) = scribble_way(w, h);
    // Rows a fourteenth of the longer side apart, the marker 1.3 rows wide.
    assert_close(half, 300.0 / SCRIBBLE_ROWS * SCRIBBLE_WIDTH / 2.0);
    assert!(way.len() >= 2 * 8 && way.len() % 2 == 0, "{}", way.len());

    let all = scribble(w, h, 1.0);
    assert!(all.tip.is_none());
    for ix in 0..=30 {
        for iy in 0..=18 {
            let point = [f64::from(ix) * 10.0, f64::from(iy) * 10.0];
            assert!(
                covered(&all, point),
                "{point:?} is still covered at the end"
            );
        }
    }
    // What is uncovered stays uncovered, and it grows.
    let mut before = 0;
    for step in 1..=10 {
        let so_far = scribble(w, h, f64::from(step) / 10.0);
        let count = (0..=30)
            .flat_map(|ix| (0..=18).map(move |iy| [f64::from(ix) * 10.0, f64::from(iy) * 10.0]))
            .filter(|point| covered(&so_far, *point))
            .count();
        assert!(count >= before, "step {step}: {count} after {before}");
        before = count;
        if step < 10 {
            assert!(so_far.tip.is_some(), "step {step}: the marker is at work");
        }
    }
    // About half of it half way: the top, since the rows go down.
    let half_way = scribble(w, h, 0.5);
    assert!(covered(&half_way, [150.0, 20.0]));
    assert!(!covered(&half_way, [150.0, 160.0]));
    for quad in &half_way.quads {
        assert!(winding(quad) > 0.0);
    }
}

#[test]
fn a_plan_that_says_scribble_is_a_scribble() {
    let plan = DrawPlan::scribbled();
    assert!(plan.scribble && plan.objects.is_empty());
    assert_eq!(DrawPlan::decode(plan.text()).unwrap(), plan);
    assert_eq!(
        uncover(&plan, DrawOrder::Plan, 300.0, 180.0, 0.4),
        scribble(300.0, 180.0, 0.4)
    );
}

// ------------------------------------------------------------------- how long it takes

fn one_cue(element: DrawElement) -> Cue {
    let scene = [frame(), element];
    let cues = scene_cues(scene.iter(), FRAME);
    assert_eq!(cues.len(), 1);
    cues[0].clone()
}

#[test]
fn a_picture_with_no_plan_is_scribbled_in_and_one_with_a_plan_takes_its_way() {
    let bare = one_cue(picture("photo"));
    assert_eq!(bare.kind, EnterKind::Draw);
    assert_close(bare.end - bare.start, SCRIBBLE_MS);

    // 400 wide, its way 1.5 widths: 600 units at 0.6 ms a unit is 360, held to the least.
    let mut planned = picture("photo");
    planned.draw_plan = Some(std::sync::Arc::new(DrawPlan::of(&two_objects()).unwrap()));
    let cue = one_cue(planned.clone());
    assert_close(cue.end - cue.start, MIN_PICTURE_MS);

    // Four times the size: 2,400 units, 1,440 ms.
    planned.width = 1600.0;
    planned.height = 800.0;
    let cue = one_cue(planned.clone());
    assert!(
        (cue.end - cue.start - 1440.0).abs() < 2.0,
        "{}",
        cue.end - cue.start
    );

    // And never longer than a picture may take.
    planned.width = 16_000.0;
    planned.height = 8_000.0;
    let cue = one_cue(planned.clone());
    assert_close(cue.end - cue.start, MAX_PICTURE_MS);

    // A photograph, told so: scribbled in.
    planned.draw_plan = Some(std::sync::Arc::new(DrawPlan::scribbled()));
    let cue = one_cue(planned);
    assert_close(cue.end - cue.start, SCRIBBLE_MS);
}

fn flat_colour(id: &str, x: f64, colour: &str) -> DrawElement {
    let mut patch = create_element_default(
        DrawElementType::Line,
        Geometry {
            x,
            y: 100.0,
            width: 50.0,
            height: 50.0,
        },
    );
    patch.id = id.into();
    patch.points = Some(vec![
        [0.0, 0.0],
        [50.0, 0.0],
        [50.0, 50.0],
        [0.0, 50.0],
        [0.0, 0.0],
    ]);
    patch.stroke_color = "transparent".into();
    patch.background_color = colour.into();
    patch.frame_id = Some(FRAME.into());
    patch.group_ids = vec!["traced".into()];
    patch
}

#[test]
fn a_group_of_flat_colours_is_a_picture_and_is_scribbled_in_as_one() {
    let scene = vec![
        frame(),
        flat_colour("a", 100.0, "#ff0000"),
        flat_colour("b", 160.0, "#00ff00"),
        flat_colour("c", 220.0, "#0000ff"),
    ];
    let cues = scene_cues(scene.iter(), FRAME);
    assert_eq!(cues.len(), 3);
    for cue in &cues {
        assert_eq!(cue.kind, EnterKind::Scribble, "{}", cue.id);
        assert_close(cue.start, 0.0);
        assert_close(cue.end, SCRIBBLE_MS);
    }
    assert!(uncovers(EnterKind::Scribble));
    // One box for all of it: one scribble crosses the whole picture.
    let reveal = reveal_at(&cues, 300.0);
    let boxes = scratch_boxes(scene.iter(), &reveal);
    assert_eq!(boxes.len(), 3);
    assert_eq!(boxes["a"], boxes["c"]);
    assert!(boxes["a"].min_x < 100.0 && boxes["a"].max_x > 270.0);

    // One with a line round it is a drawing, and is drawn: nothing changes for it.
    let mut drawn = scene.clone();
    drawn[2].stroke_color = "#1e1e1e".into();
    assert!(scene_cues(drawn.iter(), FRAME)
        .iter()
        .all(|cue| cue.kind == EnterKind::Draw));
    // Nor for one flat colour by itself, which the marker lays in as it always did.
    let alone = [frame(), {
        let mut one = flat_colour("a", 100.0, "#ff0000");
        one.group_ids.clear();
        one
    }];
    assert_eq!(scene_cues(alone.iter(), FRAME)[0].kind, EnterKind::Draw);
    // Told to fade, it fades.
    let mut faded = scene.clone();
    faded[1].enter = Some(Entrance {
        kind: Some(EnterKind::Fade),
        ..Entrance::default()
    });
    assert!(scene_cues(faded.iter(), FRAME)
        .iter()
        .all(|cue| cue.kind == EnterKind::Fade));
}

#[test]
fn scribble_is_never_said_and_never_stored() {
    assert!(serde_json::from_str::<EnterKind>(r#""scribble""#).is_err());
    assert!(serde_json::to_string(&EnterKind::Scribble).is_err());
    assert!(serde_json::from_str::<Entrance>(r#"{"kind":"scribble"}"#).is_err());
}

// ------------------------------------------------------------------- on the engine

#[test]
fn a_picture_wants_a_plan_only_when_a_scene_draws_it_in() {
    let mut loose = picture("loose");
    loose.frame_id = None;
    let mut faded = picture("faded");
    faded.enter = Some(Entrance {
        kind: Some(EnterKind::Fade),
        ..Entrance::default()
    });
    let mut planned = picture("planned");
    planned.draw_plan = Some(std::sync::Arc::new(DrawPlan::scribbled()));
    let mut empty = picture("empty");
    empty.data_url = None;
    let mut gone = picture("gone");
    gone.is_deleted = true;
    let engine = engine_with_scene(vec![
        frame(),
        picture("drawn"),
        loose,
        faded,
        planned,
        empty,
        gone,
        inside_box("box"),
    ]);
    assert_eq!(engine.pictures_wanting_plan(), vec!["drawn".to_string()]);
    // And its picture is there to be read: of a picture, and of nothing else.
    assert_eq!(engine.picture_of("drawn"), Some(PICTURE));
    for other in ["empty", "gone", "box", "scene", "nobody"] {
        assert_eq!(engine.picture_of(other), None, "{other}");
    }

    // In a scene whose things are cut in unless they say otherwise, it is not drawn.
    let mut cut = frame();
    cut.scene = Some(SceneTiming {
        enter: Some(EnterKind::Cut),
        ..SceneTiming::default()
    });
    let engine = engine_with_scene(vec![cut, picture("drawn")]);
    assert!(engine.pictures_wanting_plan().is_empty());
}

fn inside_box(id: &str) -> DrawElement {
    let mut shape = box_at(600.0, 300.0, 40.0, 40.0);
    shape.id = id.into();
    shape.frame_id = Some(FRAME.into());
    shape
}

#[test]
fn a_plan_is_kept_stamped_and_told_and_is_nobody_s_step_of_undo() {
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    let _ = engine.drain_events();
    let before = element(&engine, "photo");

    assert_eq!(engine.set_draw_plan("photo", Some(&two_objects())), Ok(()));
    let after = element(&engine, "photo");
    assert_eq!(
        after.draw_plan.as_deref(),
        DrawPlan::of(&two_objects()).as_ref()
    );
    assert_eq!(
        after.version,
        before.version + 1,
        "stamped: that is what saves and sends it"
    );
    assert_ne!(after.version_nonce, before.version_nonce);
    assert!(!engine.debug_state().scene.can_undo, "not a step of undo");
    let events = engine.drain_events();
    let told = events
        .scene_delta
        .map(|delta| serde_json::to_string(&delta).unwrap())
        .or(events.scene_json)
        .expect("the host is told");
    assert!(told.contains("drawPlan"), "{told}");
    assert!(engine.pictures_wanting_plan().is_empty(), "it has one now");

    // A photograph: told so, and not asked about again.
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    assert_eq!(engine.set_draw_plan("photo", None), Ok(()));
    assert!(
        element(&engine, "photo")
            .draw_plan
            .as_ref()
            .unwrap()
            .scribble
    );
    assert!(engine.pictures_wanting_plan().is_empty());
}

#[test]
fn a_plan_is_refused_for_what_is_not_a_picture_and_while_anything_is_under_way() {
    let mut engine = engine_with_scene(vec![frame(), picture("photo"), inside_box("box")]);
    assert_eq!(
        engine.set_draw_plan("box", Some(&two_objects())),
        Err(PlanRefusal::NotAPicture)
    );
    assert_eq!(
        engine.set_draw_plan("nobody", Some(&two_objects())),
        Err(PlanRefusal::NotAPicture)
    );
    let mut bad = two_objects();
    bad.strokes.pop();
    assert_eq!(
        engine.set_draw_plan("photo", Some(&bad)),
        Err(PlanRefusal::Malformed)
    );

    // While the scene is played: it would change the picture under the show.
    engine.set_playback(FRAME, 100.0);
    assert_eq!(
        engine.set_draw_plan("photo", Some(&two_objects())),
        Err(PlanRefusal::Busy)
    );
    engine.clear_playback();

    // While something is being dragged: the gesture's step would take the plan with it.
    engine.begin_pointer(620.0, 320.0, false, false);
    engine.move_pointer(660.0, 360.0, false, false);
    assert_eq!(
        engine.set_draw_plan("photo", Some(&two_objects())),
        Err(PlanRefusal::Busy)
    );
    engine.end_pointer();
    assert!(element(&engine, "photo").draw_plan.is_none());
    assert_eq!(engine.set_draw_plan("photo", Some(&two_objects())), Ok(()));
}

#[test]
fn an_undo_of_an_older_step_and_a_peer_s_older_copy_leave_the_plan() {
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    engine.select(vec!["photo".into()]);
    engine.nudge_selection(30.0, 0.0);
    assert_eq!(element(&engine, "photo").x, 130.0);
    assert_eq!(engine.set_draw_plan("photo", Some(&two_objects())), Ok(()));

    // The move is undone; the plan, read off the picture since, is not.
    engine.undo();
    let back = element(&engine, "photo");
    assert_eq!(back.x, 100.0);
    assert!(back.draw_plan.is_some(), "the plan went with the undo");
    engine.redo();
    assert_eq!(element(&engine, "photo").x, 130.0);
    assert!(element(&engine, "photo").draw_plan.is_some());

    // A peer who moved it before the plan reached them: their copy wins, and has none.
    let mut theirs = element(&engine, "photo");
    theirs.draw_plan = None;
    theirs.data_url = None;
    theirs.y = 300.0;
    theirs.version += 5;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] }).to_string();
    assert!(engine.apply_remote_patch(&patch));
    let merged = element(&engine, "photo");
    assert_eq!(merged.y, 300.0);
    assert!(
        merged.draw_plan.is_some(),
        "the plan went with a peer's move"
    );
}

#[test]
fn the_order_is_one_step_is_not_stored_when_it_is_the_plan_s_own_and_the_panel_reads_it() {
    let mut engine = engine_with_scene(vec![frame(), picture("photo"), inside_box("box")]);
    engine.select(vec!["photo".into()]);
    let facts = engine.selection_style().enter.expect("it can enter");
    assert_eq!(facts.order, Some(DrawOrder::Plan));
    assert_eq!(facts.picture, Some(PictureDraws::Scribble), "no plan yet");

    assert_eq!(engine.set_draw_plan("photo", Some(&two_objects())), Ok(()));
    assert_eq!(
        engine.selection_style().enter.unwrap().picture,
        Some(PictureDraws::Lines)
    );

    engine.set_entrance_order(DrawOrder::Inward);
    let stored = element(&engine, "photo")
        .enter
        .expect("it says something now");
    assert_eq!(stored.order, Some(DrawOrder::Inward));
    assert_eq!(
        serde_json::to_string(&stored).unwrap(),
        r#"{"order":"inward"}"#
    );
    assert_eq!(
        engine.selection_style().enter.unwrap().order,
        Some(DrawOrder::Inward)
    );
    // And it is what the picture is drawn in by.
    let drawn = picture_uncovered(&element(&engine, "photo"), 0.05);
    let tip = drawn.tip.expect("the pen is at work");
    assert!(
        tip[0] > 300.0,
        "it began with the line down the right: {tip:?}"
    );

    engine.undo();
    assert!(element(&engine, "photo").enter.is_none(), "one step");
    engine.redo();
    engine.set_entrance_order(DrawOrder::Plan);
    assert!(
        element(&engine, "photo").enter.is_none(),
        "as it comes is not stored"
    );

    // A box is not a picture; a box and a picture are not pictures.
    engine.select(vec!["box".into()]);
    assert_eq!(engine.selection_style().enter.unwrap().picture, None);
    engine.select(vec!["box".into(), "photo".into()]);
    assert_eq!(engine.selection_style().enter.unwrap().picture, None);
    // A photograph is scribbled in, whatever order is said.
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    engine.set_draw_plan("photo", None).unwrap();
    engine.select(vec!["photo".into()]);
    assert_eq!(
        engine.selection_style().enter.unwrap().picture,
        Some(PictureDraws::Scribble)
    );
}

// ------------------------------------------------------------------- drawn lines

#[test]
fn drawn_lines_are_strokes_that_carry_their_width_over_filled_shapes_in_one_group() {
    let mut image = picture("photo");
    image.opacity = 70.0;
    let mut engine = engine_with_scene(vec![frame(), image]);
    let ids = engine
        .vectorize_to_lines("photo", &two_objects(), options(false))
        .expect("inserted");
    assert_eq!(ids.len(), 3);
    let made: Vec<DrawElement> = ids.iter().map(|id| element(&engine, id)).collect();

    // Object by object, each object's colour under its lines.
    let kinds: Vec<DrawElementType> = made.iter().map(|element| element.kind).collect();
    assert_eq!(
        kinds,
        vec![
            DrawElementType::Line,
            DrawElementType::Freedraw,
            DrawElementType::Freedraw
        ]
    );
    let group = made[0].group_ids.clone();
    assert_eq!(group.len(), 1);
    for element in &made {
        assert_eq!(element.group_ids, group, "one group");
        assert_eq!(element.frame_id.as_deref(), Some(FRAME));
        assert_eq!(element.opacity, 70.0);
    }
    // Directly above where the picture was, in that order, and selected; the picture gone.
    let order: Vec<String> = live(&engine)
        .into_iter()
        .map(|element| element.id)
        .collect();
    assert_eq!(order[1..], ids[..]);
    assert!(element(&engine, "photo").is_deleted);

    // The square, as a traced region is: closed, filled, no line.
    let square = &made[0];
    assert_eq!(square.background_color, "#2f9e44");
    assert_eq!(square.stroke_color, "transparent");
    assert_eq!((square.x, square.y), (140.0, 150.0));
    assert_eq!(square.points.as_ref().unwrap().len(), 5);

    // The line across the top: 2 to a side in a picture 200 wide, on a box 400 wide.
    let across = &made[1];
    assert_eq!(across.stroke_color, "#1e1e1e");
    assert_eq!(across.background_color, "transparent");
    assert_eq!((across.x, across.y), (140.0, 90.0));
    assert_eq!(
        across.points.as_ref().unwrap(),
        &vec![[0.0, 0.0], [200.0, 0.0]]
    );
    assert_eq!(
        across.stroke_width, 8.0,
        "twice the widest half, at twice the size"
    );
    assert_eq!(
        across.pressures.as_ref().unwrap(),
        &vec![1.0, 1.0],
        "one width: a marker's"
    );
    assert_eq!((across.width, across.height), (200.0, 0.0));

    // The line down the right: 3, 1 and 3 to a side. As wide at each point as measured.
    let down = &made[2];
    assert_eq!(down.stroke_width, 12.0);
    let pressures = down.pressures.as_ref().unwrap();
    assert_eq!(pressures.len(), down.points.as_ref().unwrap().len());
    for (pressure, half) in pressures.iter().zip([6.0, 2.4, 6.0]) {
        // Two fifths of the width is the least a stroke gets: 1 of 3 is asked for, and
        // the nearest the law can give is said.
        assert_close_msg(
            radius_for_pressure(down.stroke_width, *pressure, THINNING),
            half,
            "the half-width its pressure says",
        );
    }
    assert_eq!(pressures[1], 0.0, "as thin as a stroke goes");

    // One step: the picture back, the lines gone.
    engine.undo();
    assert!(!element(&engine, "photo").is_deleted);
    assert_eq!(live(&engine).len(), 2);
}

#[test]
fn what_a_picture_is_drawn_on_is_laid_under_its_drawn_lines_and_is_no_part_of_its_plan() {
    // Chalk on a board: the board is the whole picture, in its own dark.
    let mut chalk = two_objects();
    chalk.ground = vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
    chalk.ground_colour = 0x1e1e1e;
    assert!(chalk.well_formed());
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    let ids = engine
        .vectorize_to_lines("photo", &chalk, options(false))
        .expect("inserted");
    assert_eq!(ids.len(), 4, "the ground and the three marks");
    let made: Vec<DrawElement> = ids.iter().map(|id| element(&engine, id)).collect();
    // First, so under everything; closed, filled, no line; as far as the picture reaches.
    let ground = &made[0];
    assert_eq!(ground.kind, DrawElementType::Line);
    assert_eq!(ground.background_color, "#1e1e1e");
    assert_eq!(ground.stroke_color, "transparent");
    assert_eq!((ground.x, ground.y), (100.0, 50.0));
    assert_eq!((ground.width, ground.height), (400.0, 200.0));
    assert_eq!(ground.group_ids, made[1].group_ids, "in the group");
    assert_eq!(
        made[1].background_color, "#2f9e44",
        "then the marks, as they were"
    );
    let order: Vec<String> = live(&engine)
        .into_iter()
        .map(|element| element.id)
        .collect();
    assert_eq!(order[1..], ids[..]);

    // The way a picture is drawn in is its marks: the ground comes with the rest of it.
    assert_eq!(
        DrawPlan::of(&chalk).map(|plan| plan.text().to_owned()),
        DrawPlan::of(&two_objects()).map(|plan| plan.text().to_owned())
    );

    // It counts as a shape, it is not a picture by itself, and half a ground is none.
    let refused = |lines: &TraceLines, limits: VectorizeLimits| {
        engine_with_scene(vec![frame(), picture("photo")])
            .vectorize_to_lines(
                "photo",
                lines,
                VectorizeOptions {
                    keep_original: false,
                    limits,
                },
            )
            .expect_err("refused")
    };
    let three = VectorizeLimits {
        max_trace_shapes: 3,
        ..LIMITS
    };
    assert_eq!(refused(&chalk, three), VectorizeRefusal::TooManyShapes);
    assert!(engine_with_scene(vec![frame(), picture("photo")])
        .vectorize_to_lines(
            "photo",
            &two_objects(),
            VectorizeOptions {
                keep_original: false,
                limits: three
            }
        )
        .is_ok());
    let only = TraceLines {
        aspect: 2.0,
        ground: chalk.ground.clone(),
        ground_colour: 0x1e1e1e,
        ..TraceLines::default()
    };
    assert_eq!(refused(&only, LIMITS), VectorizeRefusal::Empty);
    for bad in [
        vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0, 1.0],
        vec![0.0, 0.0, 1.0, 0.0, f64::NAN, 1.0],
    ] {
        let mut lines = chalk.clone();
        lines.ground = bad;
        assert!(!lines.well_formed(), "{:?}", lines.ground);
        assert_eq!(refused(&lines, LIMITS), VectorizeRefusal::Malformed);
    }
    let mut tinted = chalk.clone();
    tinted.ground_colour = 0x0100_0000;
    assert!(!tinted.well_formed());
}

#[test]
fn drawn_lines_go_where_the_picture_is_turned_and_mirrored() {
    let mut image = picture("photo");
    image.angle = std::f64::consts::FRAC_PI_2;
    image.width = -400.0;
    image.x = 500.0;
    let mut engine = engine_with_scene(vec![frame(), image.clone()]);
    let ids = engine
        .vectorize_to_lines("photo", &two_objects(), options(true))
        .unwrap();
    let across = element(&engine, &ids[1]);
    // The line's start is a tenth across and a fifth down the picture: mirrored it is a
    // tenth in from the right, and the quarter turn about the box's middle puts that
    // above the middle. The same place the traced rings go (`ci_vectorize.rs`).
    let first = across.points.as_deref().unwrap()[0];
    let start = Point {
        x: across.x + first[0],
        y: across.y + first[1],
    };
    let centre = Point { x: 300.0, y: 150.0 };
    let local = Point {
        x: -(0.1 * 400.0 - 200.0),
        y: 0.2 * 200.0 - 100.0,
    };
    let turned = rotate_point(local.x, local.y, image.angle);
    assert!((start.x - (centre.x + turned.x)).abs() < 0.011, "{start:?}");
    assert!((start.y - (centre.y + turned.y)).abs() < 0.011, "{start:?}");
    assert!(!element(&engine, "photo").is_deleted, "kept, as asked");
}

#[test]
fn a_dot_is_two_points_half_a_unit_apart() {
    let dot = lines(
        200.0,
        100.0,
        &[(&[(BLACK, &[[100.0, 50.0, 4.0], [100.001, 50.0, 4.0]])], &[])],
    );
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    let ids = engine
        .vectorize_to_lines("photo", &dot, options(false))
        .unwrap();
    let stroke = element(&engine, &ids[0]);
    assert_eq!(
        stroke.points.as_ref().unwrap(),
        &vec![[0.0, 0.0], [0.5, 0.0]]
    );
    assert_eq!(stroke.pressures.as_ref().unwrap().len(), 2);
    assert_eq!(stroke.stroke_width, 16.0);
}

#[test]
fn drawn_lines_are_refused_as_a_trace_is() {
    let mut engine = engine_with_scene(vec![frame(), picture("photo"), inside_box("box")]);
    let refused =
        |engine: &mut DrawEngine, id: &str, lines: &TraceLines, limits: VectorizeLimits| {
            let before = live(engine).len();
            let outcome = engine.vectorize_to_lines(
                id,
                lines,
                VectorizeOptions {
                    keep_original: false,
                    limits,
                },
            );
            assert_eq!(live(engine).len(), before, "a refusal changes nothing");
            outcome.expect_err("refused")
        };
    assert_eq!(
        refused(&mut engine, "box", &two_objects(), LIMITS),
        VectorizeRefusal::NotAnImage
    );
    let mut bad = two_objects();
    bad.areas.pop();
    assert_eq!(
        refused(&mut engine, "photo", &bad, LIMITS),
        VectorizeRefusal::Malformed
    );
    assert_eq!(
        refused(
            &mut engine,
            "photo",
            &two_objects(),
            VectorizeLimits {
                max_trace_shapes: 2,
                ..LIMITS
            }
        ),
        VectorizeRefusal::TooManyShapes
    );
    assert_eq!(
        refused(
            &mut engine,
            "photo",
            &two_objects(),
            VectorizeLimits {
                max_elements: 4,
                ..LIMITS
            }
        ),
        VectorizeRefusal::BoardFull
    );
    assert_eq!(
        refused(
            &mut engine,
            "photo",
            &TraceLines {
                aspect: 2.0,
                ..TraceLines::default()
            },
            LIMITS
        ),
        VectorizeRefusal::Empty
    );
}

#[test]
fn a_stroke_longer_than_an_element_may_be_is_thinned_out_its_pressures_with_it() {
    let points: Vec<[f64; 3]> = (0..3000)
        .map(|i| [f64::from(i) / 15.0, 50.0 + f64::from(i % 7), 2.0])
        .collect();
    let long = lines(200.0, 100.0, &[(&[(BLACK, &points)], &[])]);
    let mut engine = engine_with_scene(vec![frame(), picture("photo")]);
    let ids = engine
        .vectorize_to_lines(
            "photo",
            &long,
            VectorizeOptions {
                keep_original: false,
                limits: VectorizeLimits {
                    max_points_per_element: 1000,
                    ..LIMITS
                },
            },
        )
        .unwrap();
    let stroke = element(&engine, &ids[0]);
    let count = stroke.points.as_ref().unwrap().len();
    assert!(count <= 1000 && count > 500, "{count}");
    assert_eq!(stroke.pressures.as_ref().unwrap().len(), count);
    let last = stroke.points.as_ref().unwrap()[count - 1];
    assert!(
        (stroke.x + last[0] - (100.0 + 2999.0 / 15.0 * 2.0)).abs() < 0.02,
        "its end is kept"
    );
}
