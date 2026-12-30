//! The hand that draws: when it is where, on what, and how it is put on the screen
//! (`scene/hand.rs`, `render/hand.rs`, `engine/hand.rs`).
//!
//! No oracle — Excalidraw animates nothing. A fresh design, 2026-12-30
//! (`docs/reference/hand.md`).

mod common;
use common::*;
use draw_engine::render::hand::*;
use draw_engine::render::hand_art::{hand_art, HandColours, ARM_ANGLE};
use draw_engine::render::reveal::*;
use draw_engine::render::shape::element_drawable;
use draw_engine::scene::hand::*;
use draw_engine::scene::motion::{apply, element_matrix};
use draw_engine::*;

const FRAME: &str = "scene";
const WIDE: [f64; 2] = [1000.0, 600.0];

fn frame_named(id: &str, step: u32, pen: Option<DrawsWith>) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: WIDE[0],
            height: WIDE[1],
        },
    );
    frame.id = id.into();
    frame.path_step = Some(step);
    frame.scene = pen.map(|pen| SceneTiming {
        pen: Some(pen),
        ..SceneTiming::default()
    });
    frame
}

fn inside(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element
}

fn entering(mut element: DrawElement, kind: EnterKind) -> DrawElement {
    element.enter = Some(Entrance {
        kind: Some(kind),
        ..Entrance::default()
    });
    element
}

fn grouped(mut element: DrawElement, group: &str) -> DrawElement {
    element.group_ids = vec![group.into()];
    element
}

/// A freehand stroke through `points`, in the scene.
fn stroke(id: &str, points: &[[f64; 2]]) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: points[0][0],
            y: points[0][1],
            width: 0.0,
            height: 0.0,
        },
    );
    element.points = Some(
        points
            .iter()
            .map(|p| [p[0] - points[0][0], p[1] - points[0][1]])
            .collect(),
    );
    inside(element, id)
}

fn text(id: &str, said: &str) -> DrawElement {
    let mut element = text_at(300.0, 200.0, 400.0, 25.0);
    element.text = Some(said.into());
    inside(element, id)
}

/// A frame and what is in it, drawn with a right hand.
fn scene(things: Vec<DrawElement>) -> DrawEngine {
    scene_with(Some(DrawsWith::Right), things)
}

fn scene_with(pen: Option<DrawsWith>, things: Vec<DrawElement>) -> DrawEngine {
    let mut elements = vec![frame_named(FRAME, 0, pen)];
    elements.extend(things);
    let mut engine = engine_with_measure(elements);
    engine.set_viewport(1200.0, 720.0, 1.0);
    engine
}

fn cues_of(engine: &DrawEngine) -> Vec<Cue> {
    scene_cues(engine.get_scene().iter(), FRAME)
}

fn cue<'a>(cues: &'a [Cue], id: &str) -> &'a Cue {
    cues.iter()
        .find(|cue| cue.id == id)
        .unwrap_or_else(|| panic!("no cue for {id}"))
}

/// The hand's place in the world at `t`, off the painter's own view.
fn hand_at(engine: &mut DrawEngine, t: f64) -> Option<[f64; 2]> {
    engine.set_playback(FRAME, t);
    let matrix = engine.paint_view().hand?.matrix;
    let at = screen_to_world(engine.camera, matrix[4], matrix[5]);
    Some([at.x, at.y])
}

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn progress(cue: &Cue, t: f64) -> f64 {
    (t - cue.start) / (cue.end - cue.start)
}

/// In a film of another shape than its scene, the picture has bars. The hand is over them,
/// and it is inked for the paper the film is on, not for the board's.
#[test]
fn in_a_film_it_is_over_the_bars_and_suits_the_films_paper() {
    let mut engine = scene(vec![stroke("a", &[[100.0, 100.0], [900.0, 100.0]])]);
    let dark = draw_engine::render::paint::dark_theme();
    engine.set_theme(dark.clone());
    engine.set_film(None, Some(Some("#fffce8")));
    engine.begin_film(1080, 1920);
    let fit = engine.film_fit(FRAME, (1080, 1920)).expect("a fit");
    engine.set_camera(fit);
    assert!(engine.film_scene(FRAME, 500.0, 500.0));
    let view = engine.paint_view();
    assert_eq!(view.film_bars.len(), 2, "over the scene and under it");
    let hand = view.hand.expect("a hand is drawing");
    let light = hand_art(
        DrawsWith::Right,
        Holding::Marker,
        "#1e1e1e",
        1.0,
        HandColours::on(&view.theme),
    );
    let on_dark = hand_art(
        DrawsWith::Right,
        Holding::Marker,
        "#1e1e1e",
        1.0,
        HandColours::on(&dark),
    );
    let inks = |strokes: &[DrawElement]| -> Vec<(String, String)> {
        strokes
            .iter()
            .map(|el| (el.stroke_color.clone(), el.background_color.clone()))
            .collect()
    };
    assert_ne!(
        inks(&light),
        inks(&on_dark),
        "the two sheets are told apart"
    );
    assert_eq!(inks(&hand.strokes), inks(&light));
}

// --- With nothing to draw it with -------------------------------------------------------

#[test]
fn a_film_nobody_chose_a_pen_for_has_no_hand_and_plays_as_it_did() {
    let things = || {
        vec![
            stroke("a", &[[100.0, 100.0], [400.0, 100.0]]),
            inside(box_at(500.0, 300.0, 200.0, 100.0), "b"),
            text("c", "said"),
        ]
    };
    let mut engine = scene_with(None, things());
    let cues = cues_of(&engine);
    // The first begins at the scene's first moment and each next one a gap later: the
    // timeline every board made before this has.
    assert_eq!(cue(&cues, "a").start, 0.0);
    assert_eq!(cue(&cues, "a").end, 300.0 * DRAW_MS_PER_UNIT);
    assert_eq!(cue(&cues, "b").start, cue(&cues, "a").end + CUE_GAP_MS);
    assert_eq!(
        cue(&cues, "b").end - cue(&cues, "b").start,
        SHAPE_DRAW_MS,
        "a shape takes what it always took"
    );
    assert!(cues.iter().all(|cue| !cue.by_pen));
    for t in [0.0, 100.0, 300.0, 900.0] {
        assert_eq!(hand_at(&mut engine, t), None, "at {t}");
    }
    assert_eq!(engine.draws_with(), None);
}

#[test]
fn it_is_never_there_while_editing() {
    let mut engine = scene(vec![stroke("a", &[[100.0, 100.0], [400.0, 100.0]])]);
    assert!(engine.paint_view().hand.is_none(), "before a show");
    let cues = cues_of(&engine);
    let middle = (cue(&cues, "a").start + cue(&cues, "a").end) / 2.0;
    assert!(hand_at(&mut engine, middle).is_some(), "in it");
    engine.clear_playback();
    assert!(engine.paint_view().hand.is_none(), "after it");
}

// --- On the tip -------------------------------------------------------------------------

#[test]
fn it_is_on_the_end_of_a_stroke_at_every_moment_of_it() {
    let points: Vec<[f64; 2]> = (0..60)
        .map(|i| {
            let x = f64::from(i) * 8.0;
            [150.0 + x, 300.0 + 90.0 * (x / 60.0).sin()]
        })
        .collect();
    let mut turned = stroke("a", &points);
    turned.angle = 0.4;
    let mut engine = scene(vec![turned.clone()]);
    let cues = cues_of(&engine);
    let cue = cue(&cues, "a").clone();
    let local = turned.points.clone().unwrap();
    for share in [0.05, 0.2, 0.37, 0.5, 0.66, 0.81, 0.95] {
        let t = cue.start + (cue.end - cue.start) * share;
        let traced = partial_points(&local, share);
        let end = apply(element_matrix(&turned), *traced.last().unwrap());
        let hand = hand_at(&mut engine, t).expect("drawing it");
        assert!(
            far(hand, end) < 0.01,
            "at {share}: {hand:?}, the line ends at {end:?}"
        );
    }
}

#[test]
fn it_goes_round_a_shape_once_and_then_again() {
    let shape = inside(box_at(300.0, 200.0, 300.0, 200.0), "box");
    let mut engine = scene(vec![shape.clone()]);
    let cues = cues_of(&engine);
    let cue = cue(&cues, "box").clone();
    let drawable = element_drawable(&shape).unwrap();
    let matrix = element_matrix(&shape);
    let mut before: Option<[f64; 2]> = None;
    for step in 1..=60 {
        let p = f64::from(step) / 60.0 * OUTLINE_SHARE * 0.999;
        let t = cue.start + (cue.end - cue.start) * p;
        let drawn = partial_outline_by_pen(&drawable.sets, outline_progress(p));
        let end = match *drawn[0].ops.last().unwrap() {
            draw_rough::ops::Op::BCurveTo([.., x, y]) => [x, y],
            draw_rough::ops::Op::LineTo(at) | draw_rough::ops::Op::Move(at) => at,
        };
        let hand = hand_at(&mut engine, t).expect("drawing it");
        // Straight between the places a curve is followed in: under a pixel off the curve.
        assert!(far(hand, apply(matrix, end)) < 1.0, "at {p}");
        if let Some(before) = before {
            // Never from one side of the box to the other between two pictures.
            assert!(
                far(hand, before) < 80.0,
                "it leapt {} at {p}",
                far(hand, before)
            );
        }
        before = Some(hand);
    }
}

#[test]
fn it_is_within_half_a_pixel_of_the_line_on_the_largest_shapes_there_are() {
    // As large as the scene: the longer a curve, the further a few straight steps are off it.
    let line = |id: &str| {
        let mut line = stroke(id, &[[60.0, 60.0], [820.0, 480.0]]);
        line.kind = DrawElementType::Line;
        (line.width, line.height) = (760.0, 420.0);
        line
    };
    let mut bent = line("bent");
    bent.points = Some(vec![[0.0, 0.0], [380.0, 420.0], [760.0, 0.0]]);
    bent.roundness = Some(2.0);
    for shape in [
        line("line"),
        bent,
        inside(box_at(40.0, 40.0, 900.0, 520.0), "box"),
        inside(ellipse_at(40.0, 40.0, 900.0, 520.0), "round"),
        inside(diamond_at(40.0, 40.0, 900.0, 520.0), "diamond"),
    ] {
        let mut engine = scene(vec![shape.clone()]);
        let cue = cue(&cues_of(&engine), &shape.id).clone();
        let sets = element_drawable(&shape).unwrap().sets;
        let matrix = element_matrix(&shape);
        let mut furthest = 0.0_f64;
        for step in 1..500 {
            let p = f64::from(step) / 500.0 * OUTLINE_SHARE;
            let drawn = partial_outline_by_pen(&sets, outline_progress(p));
            let end = match *drawn[0].ops.last().unwrap() {
                draw_rough::ops::Op::BCurveTo([.., x, y]) => [x, y],
                draw_rough::ops::Op::LineTo(at) | draw_rough::ops::Op::Move(at) => at,
            };
            let hand = hand_at(&mut engine, cue.start + (cue.end - cue.start) * p).unwrap();
            furthest = furthest.max(far(hand, apply(matrix, end)));
        }
        assert!(furthest < 0.5, "{}: {furthest} off its line", shape.id);
    }
}

#[test]
fn a_pens_order_is_the_same_line_put_down_in_another_order() {
    let mut round = inside(box_at(0.0, 0.0, 300.0, 200.0), "box");
    round.roundness = Some(3.0);
    for shape in [round, inside(ellipse_at(0.0, 0.0, 300.0, 200.0), "round")] {
        let sets = element_drawable(&shape).unwrap().sets;
        let length = |strokes: &[(Vec<draw_rough::ops::Op>, f64)]| -> f64 {
            strokes.iter().map(|(_, length)| length).sum()
        };
        let as_laid: Vec<_> = sets
            .iter()
            .filter(|set| set.kind == draw_rough::ops::OpSetKind::Path)
            .flat_map(|set| strokes_of(&set.ops))
            .collect();
        let by_pen = pen_outline(&sets);
        assert_eq!(by_pen.len(), as_laid.len(), "every stroke of it, once");
        assert_close(length(&by_pen), length(&as_laid));
        let count = |sets: &[draw_rough::ops::OpSet]| -> usize {
            sets.iter()
                .filter(|set| set.kind == draw_rough::ops::OpSetKind::Path)
                .map(|set| set.ops.len())
                .sum()
        };
        assert_eq!(
            count(&partial_outline_by_pen(&sets, 1.0)),
            count(&sets),
            "whole at 1"
        );
        assert!(
            partial_outline_by_pen(&sets, 0.0).is_empty(),
            "nothing at 0"
        );
    }
}

#[test]
fn it_writes_along_the_baseline_and_ends_after_the_last_letter() {
    let words = text("words", "written");
    let mut engine = scene(vec![words.clone()]);
    let cues = cues_of(&engine);
    let cue = cue(&cues, "words").clone();
    let start = hand_at(&mut engine, cue.start + 1.0).unwrap();
    let end = hand_at(&mut engine, cue.end - 0.01).unwrap();
    let (wide, _) = measure_text("written", 20.0);
    assert!(
        (start[0] - words.x).abs() < 4.0,
        "from its first letter: {start:?}"
    );
    assert!(
        (end[0] - (words.x + wide)).abs() < 1.0,
        "to after its last: {end:?}"
    );
    let (first, _) = draw_engine::render::text_line_placement(&words);
    let base = words.y + if first > 0.0 { first } else { 16.0 };
    assert!(
        (end[1] - base).abs() < 1.0,
        "on the baseline: {end:?}, {base}"
    );
    // Up over the letters and down again, never under the line.
    let mut x = start[0];
    for step in 2..40 {
        let t = cue.start + (cue.end - cue.start) * f64::from(step) / 40.0;
        let at = hand_at(&mut engine, t).unwrap();
        assert!(at[0] >= x - 1e-6, "it does not go back");
        assert!(at[1] <= base + 1e-6 && at[1] > base - 20.0, "{at:?}");
        x = at[0];
    }
}

#[test]
fn a_centred_line_is_written_where_it_stays() {
    let mut words = text("words", "abcdefgh");
    words.text_align = Some(TextAlign::Center);
    let (wide, _) = measure_text("abcdefgh", 20.0);
    let mut engine = scene(vec![words.clone()]);
    let cue = cue(&cues_of(&engine), "words").clone();
    let start = hand_at(&mut engine, cue.start).unwrap();
    assert_close_msg(
        start[0],
        words.x + (words.width - wide) / 2.0,
        "from where its first letter will be",
    );
}

#[test]
fn it_stays_inside_the_colour_it_lays_in() {
    let mut round = filled(inside(ellipse_at(300.0, 200.0, 300.0, 200.0), "round"));
    round.fill_style = FillStyle::Solid;
    let mut engine = scene(vec![round.clone()]);
    let cue = cue(&cues_of(&engine), "round").clone();
    let mut top = f64::MAX;
    let mut bottom = f64::MIN;
    for step in 0..=40 {
        let p = 0.75 + 0.25 * f64::from(step) / 40.0;
        let t = cue.start + (cue.end - cue.start) * p.min(0.9999);
        let at = hand_at(&mut engine, t).unwrap();
        let (dx, dy) = ((at[0] - 450.0) / 150.0, (at[1] - 300.0) / 100.0);
        assert!(dx * dx + dy * dy < 1.08, "outside the shape at {p}: {at:?}");
        top = top.min(at[1]);
        bottom = bottom.max(at[1]);
    }
    assert!(bottom - top > 80.0, "and goes down it as the colour does");
}

// --- Between one thing and the next -----------------------------------------------------

#[test]
fn it_comes_in_before_anything_is_drawn_and_leaves_after() {
    let mut engine = scene(vec![stroke("a", &[[300.0, 200.0], [700.0, 200.0]])]);
    let cue = cue(&cues_of(&engine), "a").clone();
    assert_eq!(cue.start, HAND_IN_MS, "the line waits for it");
    assert_eq!(
        hand_at(&mut engine, 0.0),
        None,
        "nothing at the first moment"
    );
    // Down on the paper as the line begins, from under the picture.
    let mut y = f64::MAX;
    for t in [40.0, 120.0, 200.0, 280.0, HAND_IN_MS] {
        let at = hand_at(&mut engine, t).expect("coming in");
        assert!(at[1] < y, "nearer at {t}");
        y = at[1];
    }
    assert!((y - 200.0).abs() < 0.01, "{y}");
    let plan = engine.scene_plan();
    assert!(plan[0].hold_ms >= HAND_OUT_MS);
    assert!(hand_at(&mut engine, cue.end + HAND_OUT_MS * 0.5).unwrap()[1] > 260.0);
    assert_eq!(hand_at(&mut engine, cue.end + HAND_OUT_MS), None);
    assert_eq!(hand_at(&mut engine, 60_000.0), None);
}

#[test]
fn the_camera_does_not_leave_before_the_hand_has() {
    let mut frame = frame_named(FRAME, 0, Some(DrawsWith::Pen));
    if let Some(scene) = frame.scene.as_mut() {
        scene.hold = Some(0);
    }
    let line = stroke("a", &[[300.0, 200.0], [700.0, 200.0]]);
    let engine = engine_with_measure(vec![frame.clone(), line.clone()]);
    assert_close(engine.scene_plan()[0].hold_ms, HAND_OUT_MS);
    if let Some(scene) = frame.scene.as_mut() {
        scene.pen = None;
    }
    let engine = engine_with_measure(vec![frame, line]);
    assert_close(engine.scene_plan()[0].hold_ms, 0.0);
}

#[test]
fn it_goes_across_to_the_next_thing_without_a_leap() {
    let mut engine = scene(vec![
        stroke("a", &[[100.0, 100.0], [300.0, 100.0]]),
        stroke("b", &[[800.0, 500.0], [600.0, 500.0]]),
    ]);
    let cues = cues_of(&engine);
    let (a, b) = (cue(&cues, "a").clone(), cue(&cues, "b").clone());
    let gap = b.start - a.end;
    assert!(
        gap > CUE_GAP_MS,
        "it takes longer to get there than a gap is: {gap}"
    );
    assert!(gap <= MAX_TRAVEL_MS + 1e-6, "{gap}");
    let mut last = hand_at(&mut engine, a.end - 1.0).unwrap();
    let mut t = a.end;
    let whole = far([300.0, 100.0], [800.0, 500.0]);
    while t < b.start {
        let at = hand_at(&mut engine, t).expect("on its way, and seen");
        assert!(
            far(at, last) < whole * 0.2,
            "a leap of {} at {t}",
            far(at, last)
        );
        last = at;
        t += gap / 20.0;
    }
    assert!(far(last, [800.0, 500.0]) < whole * 0.1);
}

#[test]
fn the_strokes_of_a_drawing_leave_it_time_to_get_from_one_to_the_next() {
    let things = |pen| {
        scene_with(
            pen,
            (0..4)
                .map(|i| {
                    let x = 200.0 + 150.0 * f64::from(i);
                    grouped(
                        stroke(&format!("s{i}"), &[[x, 100.0], [x, 400.0]]),
                        "figure",
                    )
                })
                .collect(),
        )
    };
    let alone = cues_of(&things(None));
    assert_close(cues_end(&alone), GROUP_DRAW_MS);
    assert_eq!(cue(&alone, "s1").start, cue(&alone, "s0").end);
    let drawn = cues_of(&things(Some(DrawsWith::Right)));
    for i in 0..3 {
        let (a, b) = (
            cue(&drawn, &format!("s{i}")),
            cue(&drawn, &format!("s{}", i + 1)),
        );
        assert!(b.start - a.end >= MIN_TRAVEL_MS, "{i}: {}", b.start - a.end);
    }
    assert!(cues_end(&drawn) <= HAND_IN_MS + PEN_GROUP_MS + 1e-6);
    // Forty of them still take no longer than a picture does.
    let many = scene(
        (0..40)
            .map(|i| {
                let x = 20.0 * f64::from(i);
                grouped(
                    stroke(&format!("s{i}"), &[[x, 100.0], [x, 500.0]]),
                    "figure",
                )
            })
            .collect(),
    );
    assert_close(cues_end(&cues_of(&many)), HAND_IN_MS + PEN_GROUP_MS);
}

#[test]
fn a_hurried_hand_never_leaps() {
    // Forty short strokes scattered over the scene: no arm could be at the end of each.
    let mut engine = scene(
        (0..40)
            .map(|i| {
                let x = 100.0 + f64::from((i * 370) % 800);
                let y = 80.0 + f64::from((i * 230) % 440);
                grouped(
                    stroke(&format!("s{i}"), &[[x, y], [x + 60.0, y + 20.0]]),
                    "figure",
                )
            })
            .collect(),
    );
    let mut last = hand_at(&mut engine, HAND_IN_MS).unwrap();
    let mut worst = 0.0_f64;
    let mut t = HAND_IN_MS;
    while t < HAND_IN_MS + PEN_GROUP_MS {
        t += 40.0;
        let Some(at) = hand_at(&mut engine, t) else {
            break;
        };
        if t < HAND_IN_MS + PEN_GROUP_MS {
            worst = worst.max(far(at, last));
        }
        last = at;
    }
    assert!(
        worst < 420.0,
        "a leap of {worst} in one picture, of a scene 1000 wide"
    );
}

#[test]
fn after_a_long_wait_it_leaves_and_comes_back() {
    let slow = entering(
        inside(box_at(500.0, 300.0, 80.0, 80.0), "faded"),
        EnterKind::Drop,
    );
    let mut things = vec![stroke("a", &[[100.0, 100.0], [300.0, 100.0]])];
    for i in 0..3 {
        let mut one = slow.clone();
        one.id = format!("drop{i}");
        things.push(one);
    }
    things.push(stroke("b", &[[600.0, 500.0], [800.0, 500.0]]));
    let mut engine = scene(things);
    let cues = cues_of(&engine);
    let (a, b) = (cue(&cues, "a").clone(), cue(&cues, "b").clone());
    assert!(b.start - a.end > HAND_STAYS_MS);
    assert_eq!(
        hand_at(&mut engine, (a.end + b.start) / 2.0),
        None,
        "gone meanwhile"
    );
    assert!(far(hand_at(&mut engine, b.start).unwrap(), [600.0, 500.0]) < 0.01);
}

#[test]
fn what_an_arm_does_takes_longer_than_what_does_itself() {
    // How long one thing takes to come in, and how many times that with a hand.
    let takes = |pen: Option<DrawsWith>, thing: DrawElement| {
        let id = thing.id.clone();
        let cue = cue(&cues_of(&scene_with(pen, vec![thing])), &id).clone();
        cue.end - cue.start
    };
    let card = |kind| entering(inside(box_at(300.0, 200.0, 300.0, 200.0), "a"), kind);
    let mut unplanned = picture();
    unplanned.draw_plan = None;
    for (what, thing, times) in [
        ("a scribble", card(EnterKind::Scribble), 2.0),
        ("a scratch", card(EnterKind::Scratch), 1.6),
        ("an uncover", card(EnterKind::Wipe), 2.0),
        ("a picture along its lines", picture(), 1.5),
        ("a picture with none", unplanned, 2.0),
    ] {
        let alone = takes(None, thing.clone());
        let by_hand = takes(Some(DrawsWith::Right), thing);
        assert!(alone > 0.0);
        assert_close_msg(by_hand / alone, times, what);
    }
}

#[test]
fn no_hand_draws_what_cannot_be_seen() {
    let mut hidden = stroke("hidden", &[[100.0, 100.0], [400.0, 100.0]]);
    assert_eq!(
        holds_for(&hidden, EnterKind::Draw),
        Some(Holding::Marker),
        "while it can be"
    );
    hidden.opacity = 0.0;
    for kind in [EnterKind::Draw, EnterKind::Scratch, EnterKind::Scribble] {
        assert_eq!(holds_for(&hidden, kind), None, "{kind:?}");
    }
    let mut engine = scene(vec![hidden]);
    let end = cues_end(&cues_of(&engine));
    for step in 0..=20 {
        let t = (end + HAND_OUT_MS) * f64::from(step) / 20.0;
        assert_eq!(hand_at(&mut engine, t), None, "at {t}");
    }
}

#[test]
fn nothing_holds_a_pen_over_what_drops_or_is_simply_there() {
    for kind in [
        EnterKind::Fade,
        EnterKind::Pop,
        EnterKind::Build,
        EnterKind::Drop,
        EnterKind::Slide,
        EnterKind::Grow,
        EnterKind::Cut,
        EnterKind::Pieces,
        EnterKind::None,
    ] {
        let mut engine = scene(vec![entering(
            inside(box_at(300.0, 200.0, 200.0, 100.0), "a"),
            kind,
        )]);
        let cues = cues_of(&engine);
        assert_eq!(cue(&cues, "a").start, 0.0, "{kind:?} waits for nobody");
        for step in 0..12 {
            assert_eq!(
                hand_at(&mut engine, f64::from(step) * 50.0),
                None,
                "{kind:?}"
            );
        }
    }
}

#[test]
fn two_things_at_once_are_drawn_by_one_hand() {
    let a = stroke("a", &[[100.0, 100.0], [900.0, 100.0]]);
    let mut b = stroke("b", &[[100.0, 500.0], [900.0, 500.0], [100.0, 520.0]]);
    b.enter = Some(Entrance {
        with: Some(true),
        ..Entrance::default()
    });
    let mut engine = scene(vec![a, b.clone()]);
    let cues = cues_of(&engine);
    let (first, second) = (cue(&cues, "a").clone(), cue(&cues, "b").clone());
    assert_eq!(first.start, second.start);
    let during = first.start + (first.end - first.start) * 0.9;
    assert!(
        (hand_at(&mut engine, during).unwrap()[1] - 100.0).abs() < 0.01,
        "with what it began"
    );
    let later = second.end - 20.0;
    let traced = partial_points(b.points.as_deref().unwrap(), progress(&second, later));
    let end = apply(element_matrix(&b), *traced.last().unwrap());
    assert!(
        far(hand_at(&mut engine, later).unwrap(), end) < 0.01,
        "then with the other"
    );
}

// --- Rubbed clear -----------------------------------------------------------------------

#[test]
fn what_is_scratched_or_uncovered_is_rubbed_clear() {
    for kind in [EnterKind::Scratch, EnterKind::Wipe] {
        let mut engine = scene(vec![entering(
            inside(box_at(300.0, 200.0, 300.0, 200.0), "a"),
            kind,
        )]);
        let cue = cue(&cues_of(&engine), "a").clone();
        let track = Track::of(Vec::new());
        assert!(track.is_empty() && track.ends().is_none());
        assert_eq!(
            holds_for(&inside(box_at(0.0, 0.0, 9.0, 9.0), "x"), kind),
            Some(Holding::Eraser)
        );
        for share in [0.1, 0.4, 0.7, 0.95] {
            let t = cue.start + (cue.end - cue.start) * share;
            let at = hand_at(&mut engine, t).unwrap();
            assert!(
                (280.0..=620.0).contains(&at[0]) && (180.0..=420.0).contains(&at[1]),
                "{kind:?} at {share}: over the thing, not {at:?}"
            );
        }
    }
}

#[test]
fn the_rubber_goes_with_the_edge_of_an_uncover() {
    let mut thing = entering(
        inside(box_at(300.0, 200.0, 300.0, 200.0), "a"),
        EnterKind::Wipe,
    );
    if let Some(enter) = thing.enter.as_mut() {
        enter.from = Some(WipeFrom::Right);
    }
    let mut engine = scene(vec![thing.clone()]);
    let cue = cue(&cues_of(&engine), "a").clone();
    let margin = SCRATCH_MARGIN_UNITS + thing.stroke_width;
    for share in [0.2, 0.5, 0.8] {
        let at = hand_at(&mut engine, cue.start + (cue.end - cue.start) * share).unwrap();
        let edge = 600.0 + margin - (300.0 + 2.0 * margin) * share;
        assert!(
            (at[0] - edge).abs() < 0.5,
            "at {share}: {at:?}, the edge is at {edge}"
        );
    }
}

#[test]
fn a_group_is_uncovered_by_one_pass_and_one_hand() {
    let one = |id: &str, x: f64| {
        grouped(
            entering(
                inside(box_at(x, 200.0, 100.0, 100.0), id),
                EnterKind::Scratch,
            ),
            "both",
        )
    };
    let mut engine = scene(vec![one("a", 200.0), one("b", 700.0)]);
    let cue = cue(&cues_of(&engine), "a").clone();
    let mut widest = 0.0_f64;
    let mut reached = 0.0_f64;
    let mut last: Option<[f64; 2]> = None;
    for step in 0..=60 {
        let t = cue.start + (cue.end - cue.start) * f64::from(step) / 60.0;
        let at = hand_at(&mut engine, t.min(cue.end - 0.01)).unwrap();
        if let Some(last) = last {
            widest = widest.max(far(at, last));
        }
        reached = reached.max(at[0]);
        last = Some(at);
    }
    assert!(reached > 740.0, "over the second of them too: {reached}");
    assert!(
        widest < 120.0,
        "back and forth over both, and no leap: {widest}"
    );
}

// --- On the screen ----------------------------------------------------------------------

fn pose(at: [f64; 2]) -> HandPose {
    HandPose {
        at,
        away: 0.0,
        lift: 0.0,
        holding: Holding::Marker,
        ink: "#1e1e1e".into(),
        on: None,
    }
}

fn size_of(matrix: [f64; 6]) -> f64 {
    matrix[0].hypot(matrix[1])
}

#[test]
fn it_is_as_large_on_the_screen_at_any_zoom_and_any_depth() {
    let mut engine = scene(vec![stroke("a", &[[300.0, 200.0], [700.0, 200.0]])]);
    engine.set_playback(FRAME, HAND_IN_MS + 100.0);
    let mut sizes = Vec::new();
    // From where the scene fills the picture (1.2) in.
    for scale in [1.2, 3.0, 7.0] {
        engine.camera.scale = scale;
        sizes.push(size_of(engine.paint_view().hand.unwrap().matrix));
    }
    assert_close(sizes[0], sizes[1]);
    assert_close(sizes[1], sizes[2]);
    // A scene a thousand times smaller, and one of another shape in the same picture.
    assert_close(
        hand_scale([1.0, 0.6], [1200.0, 720.0], 1200.0),
        hand_scale(WIDE, [1200.0, 720.0], 1.2),
    );
    // On a phone held upright it is a hand for the strip the scene is, not for the screen.
    let upright = hand_scale([1600.0, 900.0], [390.0, 844.0], 1.0);
    assert!(upright * 145.0 < 390.0 * 9.0 / 16.0 * 0.5, "{upright}");
    // And in a film twice as large, twice as large.
    assert_close(
        hand_scale(WIDE, [2400.0, 1440.0], 2.4),
        2.0 * hand_scale(WIDE, [1200.0, 720.0], 1.2),
    );
}

#[test]
fn over_a_scene_played_where_it_lies_it_is_a_hand_for_what_is_seen_of_it() {
    // A scene that is a corner of the picture, because nobody went up to it: the hand is as
    // large beside it as beside one that fills the picture, and does not cover it.
    let share = |scale: f64| {
        let mut engine = scene(vec![stroke("a", &[[300.0, 200.0], [700.0, 200.0]])]);
        engine.camera.scale = scale;
        engine.set_playback(FRAME, HAND_IN_MS + 100.0);
        size_of(engine.paint_view().hand.unwrap().matrix) / (WIDE[1] * scale)
    };
    let filling = 1.2;
    assert_close(share(0.2), share(filling));
    assert_close(share(0.7), share(filling));
}

#[test]
fn its_arm_comes_from_under_the_picture_and_turns_about_its_tip() {
    let camera = Camera {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
    };
    let arm = |x: f64| {
        let m = placed_hand(&pose([x, 300.0]), DrawsWith::Right, camera, WIDE, WIDE);
        // Turned and scaled, and nothing else: its two sides as long, and square.
        assert_close(m[0].hypot(m[1]), m[2].hypot(m[3]));
        assert_close(m[0] * m[2] + m[1] * m[3], 0.0);
        assert_eq!([m[4], m[5]], [x, 300.0], "its tip stays where it draws");
        let far = apply(m, [100.0 * ARM_ANGLE.cos(), 100.0 * ARM_ANGLE.sin()]);
        (far[1] - 300.0).atan2(far[0] - x)
    };
    let (left, right) = (arm(100.0), arm(900.0));
    assert!(
        left < right - 0.2,
        "it reaches to the left: {left}, {right}"
    );
    assert!(left > 0.5 && right < 1.6, "and always comes from below");
}

#[test]
fn a_left_hand_is_a_right_ones_mirror() {
    let (frame, view) = (WIDE, [1000.0, 600.0]);
    let camera = Camera {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
    };
    let right = placed_hand(&pose([300.0, 200.0]), DrawsWith::Right, camera, frame, view);
    let left = placed_hand(&pose([700.0, 200.0]), DrawsWith::Left, camera, frame, view);
    for p in [[0.0, 0.0], [80.0, -115.0], [500.0, 700.0]] {
        let (a, b) = (apply(right, p), apply(left, p));
        assert_close(a[0], 1000.0 - b[0]);
        assert_close(a[1], b[1]);
    }
}

/// Every point of the hand on the screen, its arm made as long as the engine makes it.
fn all_of(engine: &DrawEngine) -> Vec<[f64; 2]> {
    let hand = engine.paint_view().hand.expect("a hand");
    hand.strokes
        .iter()
        .flat_map(|stroke| stroke.points.clone().unwrap_or_default())
        .map(|p| apply(hand.matrix, p))
        .collect()
}

#[test]
fn its_arm_runs_off_the_picture_wherever_it_draws() {
    for with in [DrawsWith::Right, DrawsWith::Left] {
        for view in [[1200.0, 720.0], [390.0, 844.0], [844.0, 390.0]] {
            for at in [
                [10.0, 10.0],
                [990.0, 10.0],
                [500.0, 300.0],
                [10.0, 590.0],
                [990.0, 590.0],
            ] {
                let mut engine = scene_with(
                    Some(with),
                    vec![stroke("a", &[at, [at[0] + 1.0, at[1]], [500.0, 301.0]])],
                );
                engine.set_viewport(view[0], view[1], 1.0);
                let fits = (view[0] / WIDE[0]).min(view[1] / WIDE[1]);
                engine.camera = Camera {
                    scale: fits,
                    x: (view[0] - WIDE[0] * fits) / 2.0,
                    y: (view[1] - WIDE[1] * fits) / 2.0,
                };
                engine.set_playback(FRAME, HAND_IN_MS);
                let lowest = all_of(&engine)
                    .iter()
                    .map(|p| p[1])
                    .fold(f64::MIN, f64::max);
                assert!(
                    lowest > view[1] + 20.0,
                    "{with:?} in {view:?} at {at:?}: ends at {lowest}"
                );
            }
        }
    }
}

#[test]
fn it_begins_and_ends_wholly_out_of_the_picture() {
    for with in [DrawsWith::Pen, DrawsWith::Right, DrawsWith::Left] {
        for at in [[10.0, 10.0], [990.0, 10.0], [500.0, 590.0]] {
            let mut engine = scene_with(
                Some(with),
                vec![stroke("a", &[at, [at[0] + 1.0, at[1]], [500.0, 301.0]])],
            );
            engine.camera = Camera {
                x: 100.0,
                y: 60.0,
                scale: 1.0,
            };
            engine.set_playback(FRAME, 0.001);
            let highest = all_of(&engine)
                .iter()
                .map(|p| p[1])
                .fold(f64::MAX, f64::min);
            assert!(highest > 715.0, "{with:?} at {at:?}: seen at {highest}");
        }
    }
}

#[test]
fn a_hand_never_covers_what_is_up_and_to_the_left_of_its_tip() {
    for holding in [Holding::Marker] {
        let art = hand_art(
            DrawsWith::Right,
            holding,
            "#1971c2",
            1000.0,
            HandColours::on(&light_theme()),
        );
        for p in art
            .iter()
            .flat_map(|part| part.points.clone().unwrap_or_default())
        {
            // Everything of it is on the far side of a line through the tip.
            assert!(
                p[0] * ARM_ANGLE.cos() + p[1] * 0.0 > -4.0,
                "{p:?} is over the drawing"
            );
        }
        assert!(
            art.iter()
                .flat_map(|part| part.points.clone().unwrap_or_default())
                .any(|p| p[0].hypot(p[1]) < 3.0),
            "the tip is at the origin"
        );
    }
}

// --- The choice -------------------------------------------------------------------------

#[test]
fn the_choice_is_the_films_and_is_one_step() {
    let mut other = frame_named("other", 1, None);
    other.x = 1200.0;
    let mut engine = engine_with_measure(vec![frame_named(FRAME, 0, None), other]);
    let before = engine.export_json();
    engine.set_draws_with(Some(DrawsWith::Left));
    assert_eq!(engine.draws_with(), Some(DrawsWith::Left));
    for id in [FRAME, "other"] {
        let pen = engine
            .get_scene()
            .iter()
            .find(|element| element.id == id)
            .unwrap()
            .scene
            .as_ref()
            .unwrap()
            .pen;
        assert_eq!(pen, Some(DrawsWith::Left), "{id}");
    }
    assert!(
        engine.export_json().contains("\"pen\": \"left\"")
            || engine.export_json().contains("\"pen\":\"left\"")
    );
    engine.undo();
    assert_eq!(engine.draws_with(), None, "one step, both frames");
    engine.redo();
    engine.set_draws_with(None);
    let after = engine.export_json();
    assert!(
        !after.contains("\"pen\""),
        "nothing is what is written for nothing"
    );
    let timed = |json: &str| json.matches("\"scene\":").count();
    assert_eq!(
        timed(&before),
        timed(&after),
        "nor an empty timing left behind"
    );
}

#[test]
fn when_two_scenes_disagree_the_first_to_be_played_decides() {
    // As after a paste from another film: the order they play in, not the one on the board.
    let (first, last) = (
        frame_named("first", 1, Some(DrawsWith::Left)),
        frame_named("last", 2, Some(DrawsWith::Pen)),
    );
    let silent = frame_named(FRAME, 0, None);
    let mut nowhere = frame_named("nowhere", 0, Some(DrawsWith::Right));
    nowhere.path_step = None;
    for order in [
        vec![&nowhere, &last, &first, &silent],
        vec![&silent, &first, &last, &nowhere],
    ] {
        assert_eq!(film_draws_with(order.into_iter()), Some(DrawsWith::Left));
    }
}

#[test]
fn a_scene_added_later_is_drawn_by_the_same_hand() {
    let mut later = frame_named("later", 1, None);
    later.x = 1200.0;
    let mut line = stroke("a", &[[1300.0, 100.0], [1700.0, 100.0]]);
    line.frame_id = Some("later".into());
    let engine = engine_with_measure(vec![
        frame_named(FRAME, 0, Some(DrawsWith::Pen)),
        later,
        line,
    ]);
    let cues = scene_cues(engine.get_scene().iter(), "later");
    assert!(cue(&cues, "a").by_pen);
    assert_eq!(
        film_draws_with(engine.get_scene().iter()),
        Some(DrawsWith::Pen)
    );
}

#[test]
fn a_stepped_scene_has_its_hand_a_step_at_a_time() {
    let mut frame = frame_named(FRAME, 0, Some(DrawsWith::Right));
    if let Some(scene) = frame.scene.as_mut() {
        scene.step = Some(3);
    }
    let mut engine =
        engine_with_measure(vec![frame, stroke("a", &[[100.0, 100.0], [900.0, 100.0]])]);
    engine.set_viewport(1000.0, 600.0, 1.0);
    let step = 100.0;
    let cue = cue(&cues_of(&engine), "a").clone();
    let at = |engine: &mut DrawEngine, t| hand_at(engine, t).unwrap();
    let one = at(&mut engine, cue.start + step);
    assert_eq!(one, at(&mut engine, cue.start + step * 1.9));
    assert!(far(one, at(&mut engine, cue.start + step * 2.0)) > 20.0);
}

/// A scene shown `pictures` of the film to a step, with a right hand.
fn stepped(pictures: u32, things: Vec<DrawElement>) -> DrawEngine {
    let mut frame = frame_named(FRAME, 0, Some(DrawsWith::Right));
    if let Some(scene) = frame.scene.as_mut() {
        scene.step = Some(pictures);
    }
    let mut elements = vec![frame];
    elements.extend(things);
    let mut engine = engine_with_measure(elements);
    engine.set_viewport(1000.0, 600.0, 1.0);
    engine
}

#[test]
fn in_a_stepped_scene_the_tip_is_on_the_end_of_the_line_at_every_step() {
    let points = [[100.0, 100.0], [900.0, 100.0]];
    let mut engine = stepped(3, vec![stroke("a", &points)]);
    let cue = cue(&cues_of(&engine), "a").clone();
    let mut steps = 0;
    let mut t = cue.start;
    while t < cue.end {
        // A step of it is there at its turn (`Cue::lead`).
        let share = (t - cue.start + cue.lead) / (cue.end - cue.start + cue.lead);
        let end = [100.0 + 800.0 * share, 100.0];
        let hand = hand_at(&mut engine, t).expect("drawing it");
        assert!(
            far(hand, end) < 0.01,
            "{share} of it is there: the hand is at {hand:?}, not {end:?}"
        );
        steps += 1;
        t += 100.0;
    }
    assert!(steps >= 4, "{steps} steps");
}

#[test]
fn what_a_long_step_has_there_at_once_the_hand_is_seen_to_have_drawn() {
    // Each stroke is over in less than a step, so it is simply there at its turn — and the
    // hand the scene waited for is at the end of it.
    let mut engine = stepped(
        12,
        vec![
            stroke("a", &[[100.0, 100.0], [160.0, 100.0]]),
            stroke("b", &[[700.0, 400.0], [760.0, 400.0]]),
        ],
    );
    let cues = cues_of(&engine);
    for (id, end) in [("a", [160.0, 100.0]), ("b", [760.0, 400.0])] {
        let cue = cue(&cues, id);
        assert_eq!(cue.start, cue.end, "{id} takes no time");
        assert!(cue.start > 0.0, "{id} waits for the hand");
        let hand = hand_at(&mut engine, cue.start);
        assert!(
            hand.is_some_and(|hand| far(hand, end) < 0.01),
            "{id}: {hand:?}"
        );
    }
}

#[test]
fn only_the_hand_moving_paints_no_layer_again() {
    let mut engine = scene(vec![
        stroke("a", &[[100.0, 100.0], [300.0, 100.0]]),
        stroke("b", &[[800.0, 500.0], [600.0, 500.0]]),
    ]);
    let cues = cues_of(&engine);
    let end = cue(&cues, "a").end;
    engine.set_playback(FRAME, end + 5.0);
    let first = engine.paint_view().reveal_revision;
    engine.paint_if_dirty(&mut NoopPainter);
    engine.set_playback(FRAME, end + 45.0);
    assert_eq!(
        engine.paint_view().reveal_revision,
        first,
        "the board is the same picture"
    );
    assert!(engine.is_dirty(), "and the hand is somewhere else on it");
}

// --- A picture ---------------------------------------------------------------------------

/// A picture of two lines far apart, one down its left side and one down its right.
fn picture() -> DrawElement {
    let lines = draw_engine::scene::draw_plan::TraceLines {
        objects: vec![1, 0, 1, 0],
        stroke_colours: vec![0, 0],
        stroke_lengths: vec![2, 2],
        strokes: vec![
            0.1, 0.1, 0.01, 0.1, 0.9, 0.01, //
            0.9, 0.1, 0.01, 0.9, 0.9, 0.01,
        ],
        area_colours: vec![],
        area_lengths: vec![],
        areas: vec![],
        ground: vec![],
        ground_colour: 0,
        aspect: 1.0,
    };
    let mut picture = inside(box_at(200.0, 100.0, 400.0, 400.0), "picture");
    picture.kind = DrawElementType::Image;
    picture.data_url = Some("data:image/png;base64,AAAA".into());
    picture.draw_plan = Some(std::sync::Arc::new(
        draw_engine::scene::draw_plan::DrawPlan::of(&lines).expect("a plan"),
    ));
    picture
}

#[test]
fn it_is_where_a_picture_is_being_drawn_and_nothing_is_drawn_while_it_goes_across() {
    let picture = picture();
    let mut engine = scene(vec![picture.clone()]);
    let cue = cue(&cues_of(&engine), "picture").clone();
    let whole = cue.end - cue.start;
    let mut crossing = 0;
    let mut before: Option<Uncovered> = None;
    for step in 1..100 {
        let p = f64::from(step) / 100.0 * PLAN_DRAWN_BY;
        let hand = hand_at(&mut engine, cue.start + whole * p).unwrap();
        let drawn = picture_uncovered_by_pen(&picture, p);
        let tip = drawn.tip.map(|tip| [200.0 + tip[0], 100.0 + tip[1]]);
        if before.as_ref() == Some(&drawn) {
            crossing += 1;
        } else if let Some(tip) = tip {
            // Away from the ends of a line, where its way is evened out.
            if tip[1] > 230.0 && tip[1] < 370.0 {
                assert!(far(hand, tip) < 2.0, "at {p}: {hand:?}, not {tip:?}");
            }
        }
        before = Some(drawn);
    }
    assert!(
        (5..40).contains(&crossing),
        "it is lifted between the two: {crossing}"
    );
    // By itself the picture is drawn as it was, without a pause.
    let alone = picture_uncovered(&picture, 0.5 * PLAN_DRAWN_BY + 0.01);
    assert!(alone.tip.unwrap()[0] > 300.0, "on the second line already");
    assert_eq!(
        picture_uncovered_by_pen(&picture, 1.0),
        picture_uncovered(&picture, 1.0)
    );
}

// --- In the file that draws itself ---------------------------------------------------------

#[test]
fn a_scene_that_draws_itself_has_the_hand_in_it_and_is_at_rest_without_it() {
    let things = || vec![stroke("a", &[[100.0, 100.0], [700.0, 100.0]])];
    let options = ExportOptions::default();
    let without = scene_with(None, things())
        .export_scene_svg(FRAME, &options)
        .unwrap();
    assert!(!without.contains("animateTransform"));
    let with = scene(things()).export_scene_svg(FRAME, &options).unwrap();
    assert_eq!(with.matches("type=\"translate\"").count(), 1);
    assert_eq!(with.matches("type=\"rotate\"").count(), 1);
    assert!(
        with.contains("<g visibility=\"hidden\"><set attributeName=\"visibility\" to=\"visible\"")
    );
    assert!(with.contains("attributeName=\"color\" to=\"#1e1e1e\""));
    assert!(
        with.contains("fill=\"currentColor\""),
        "one marker, whatever it writes in"
    );
    assert!(!with.contains("#01fe02"));
    // Every value it is given is a number.
    assert!(!with.contains("NaN") && !with.contains("inf"));
    let (_, moved) = with.split_once("type=\"translate\"").unwrap();
    let (_, times) = moved.split_once("keyTimes=\"").unwrap();
    let times: Vec<f64> = times
        .split_once('"')
        .unwrap()
        .0
        .split(';')
        .map(|t| t.parse().unwrap())
        .collect();
    assert_eq!((times[0], times[times.len() - 1]), (0.0, 1.0));
    assert!(times.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn the_file_that_draws_itself_has_the_hand_go_right_into_a_corner() {
    // Drawn in about a sixth of a second, so the hand is written down only a few times
    // over it — and at each corner whichever moment that is.
    let zigzag = stroke(
        "a",
        &[
            [300.0, 300.0],
            [331.0, 210.0],
            [359.0, 300.0],
            [391.0, 210.0],
            [418.0, 300.0],
            [500.0, 300.0],
        ],
    );
    let engine = scene(vec![zigzag.clone()]);
    let svg = engine
        .export_scene_svg(FRAME, &ExportOptions::default())
        .unwrap();
    let list = |after: &str, name: &str| -> String {
        let (_, rest) = svg.split_once(after).unwrap();
        let (_, rest) = rest.split_once(&format!("{name}=\"")).unwrap();
        rest.split_once('"').unwrap().0.to_owned()
    };
    let moved: Vec<[f64; 2]> = list("type=\"translate\"", "values")
        .split(';')
        .map(|pair| {
            let (x, y) = pair.split_once(' ').unwrap();
            [x.parse().unwrap(), y.parse().unwrap()]
        })
        .collect();
    // The file's own size over the scene's.
    let view = list("<svg", "viewBox");
    let across: f64 = view.split(' ').nth(2).unwrap().parse().unwrap();
    let by = across / WIDE[0];
    for corner in zigzag.points.as_ref().unwrap() {
        let at = [(300.0 + corner[0]) * by, (300.0 + corner[1]) * by];
        let nearest = moved
            .iter()
            .map(|place| far(*place, at))
            .fold(f64::MAX, f64::min);
        assert!(
            nearest < 0.5 * by,
            "it passes {nearest} from the corner at {corner:?}"
        );
    }
}

// --- On the letters, however they are set -----------------------------------------------

/// Every character 0.6 of the size wide.
fn even(line: &str, font: draw_engine::text::FontKey) -> f64 {
    line.chars().count() as f64 * font.size() * 0.6
}

/// The nib is under the end of the last letter there, on its baseline, in the very plan the
/// painter puts the letters down by (`render/lettering.rs`).
#[test]
fn the_nib_is_on_the_letter_however_the_text_is_set() {
    let set = |change: &dyn Fn(&mut DrawElement)| {
        let mut words = text("words", "abcdefgh\nijkl");
        words.font_family = Some(5);
        change(&mut words);
        words
    };
    type Change = Box<dyn Fn(&mut DrawElement)>;
    let mut ways: Vec<(String, Change)> = Vec::new();
    for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
        for (what, spacing, squeeze, weight) in [
            ("plain", None, None, None),
            ("spaced", Some(0.4), None, None),
            ("set close", Some(-0.05), None, None),
            ("narrow", None, Some(0.5), None),
            ("wide", None, Some(1.8), None),
            ("heavy", None, None, Some(900)),
            ("all of it", Some(0.3), Some(1.5), Some(900)),
        ] {
            ways.push((
                format!("{what}, {align:?}"),
                Box::new(move |words| {
                    words.text_align = Some(align);
                    words.letter_spacing = spacing;
                    words.squeeze = squeeze;
                    words.font_weight = weight;
                }),
            ));
        }
    }
    ways.push((
        "made zoomed out".into(),
        Box::new(|words| {
            words.size_scale = Some(4.0);
            words.font_size = Some(80.0);
            words.text_align = Some(TextAlign::Center);
            words.letter_spacing = Some(0.2);
        }),
    ));
    let cache = draw_engine::text::MeasureCache::new();
    let measure = draw_engine::text::Measure {
        cache: &cache,
        line_width: &even,
    };
    for (what, change) in ways {
        let words = set(&change);
        let mut engine = engine_with_scene(vec![
            frame_named(FRAME, 0, Some(DrawsWith::Right)),
            words.clone(),
        ]);
        engine.set_viewport(1200.0, 720.0, 1.0);
        engine.set_measure_line(even);
        let words = engine.get_scene().pop().expect("the text");
        let cue = cue(&cues_of(&engine), "words").clone();
        let said = words.text.clone().unwrap();
        // As each letter is done: twelve of them, the last of each line among them.
        for letter in 1..=12 {
            let share = f64::from(letter) / 12.0 - 1e-7;
            let shown = partial_text(&said, share);
            let plan = draw_engine::render::lettering::text_plan(&words, shown, &measure);
            let line = plan.lines.last().expect("a line");
            let &(x, run) = line.runs.last().expect("a letter");
            let wide = even(run, plan.font);
            let left = x - draw_engine::render::text_anchor_x(plan.align, wide);
            let end = words.x + (left + wide) * plan.by * plan.squeeze;
            let hand = hand_at(&mut engine, cue.start + (cue.end - cue.start) * share).unwrap();
            assert!(
                (hand[0] - end).abs() < 0.01,
                "{what}: at letter {letter} the nib is at {}, and the letter ends at {end}",
                hand[0]
            );
            let base = words.y + line.y * plan.by;
            assert!(
                hand[1] < base + 0.01 && hand[1] > base - 0.4 * words.font_size.unwrap_or(20.0),
                "{what}: at letter {letter} it is at {}, over a baseline of {base}",
                hand[1]
            );
        }
    }
}

/// A line of one width has round ends: the nib is in the middle of the one being drawn,
/// ink all round it. On a stroke, a tap of the pen, a loop, one with a colour in it, and a
/// dash shorter than it is wide.
#[test]
fn the_nib_is_in_the_round_end_of_an_even_line() {
    let loop_of = |n: u32| -> Vec<[f64; 2]> {
        (0..=n)
            .map(|i| {
                let turn = f64::from(i % n) / f64::from(n) * std::f64::consts::TAU;
                [500.0 + 90.0 * turn.cos(), 300.0 + 90.0 * turn.sin()]
            })
            .collect()
    };
    let wave: Vec<[f64; 2]> = (0..40)
        .map(|i| {
            let x = f64::from(i) * 9.0;
            [200.0 + x, 300.0 + 60.0 * (x / 50.0).sin()]
        })
        .collect();
    let cases = [
        ("a stroke", wave, false),
        (
            "a dot",
            vec![
                [400.0, 300.0],
                [400.0 + draw_engine::freehand::TAP_STEP, 300.0],
            ],
            false,
        ),
        ("a loop", loop_of(48), false),
        ("a coloured loop", loop_of(48), true),
        ("a short dash", vec![[400.0, 300.0], [406.0, 303.0]], false),
        (
            "a corner",
            vec![[300.0, 200.0], [500.0, 200.0], [500.0, 420.0]],
            false,
        ),
    ];
    for (what, points, coloured) in cases {
        let mut line = stroke("line", &points);
        line.stroke_width = 24.0;
        line.stroke_options = Some(draw_engine::scene::element::StrokeOptions {
            variability: draw_engine::freehand::Variability::Constant,
        });
        if coloured {
            line.background_color = "#ffc9c9".into();
            line.fill_style = FillStyle::Solid;
        }
        let mut engine = scene(vec![line.clone()]);
        let line = engine.get_scene().pop().expect("the line");
        let cue = cue(&cues_of(&engine), "line").clone();
        let local = line.points.clone().unwrap();
        for share in [0.1, 0.35, 0.6, 0.85, 0.999] {
            let drawn = if coloured {
                share * OUTLINE_SHARE
            } else {
                share
            };
            let so_far = partial_points(&local, share);
            let at = hand_at(&mut engine, cue.start + (cue.end - cue.start) * drawn)
                .unwrap_or_else(|| panic!("{what}: no hand at {share}"));
            let hand = [at[0] - line.x, at[1] - line.y];
            let so_far = draw_engine::freehand::Ink {
                points: &so_far,
                ..draw_engine::scene::rig::ink_of(&line)
            };
            // A tap, and a dash that has hardly begun, is a disc, and written as one.
            if let Some(middle) = so_far.dot(line.stroke_width) {
                assert!(far(hand, middle) < 1.3, "{what} at {share}: {hand:?}");
                continue;
            }
            let ink = draw_engine::render::path_data::freehand_path_data_of(
                so_far,
                line.stroke_width,
                1.0,
                1.0,
            )
            .unwrap_or_else(|| panic!("{what}: no ink at {share}"));
            let ink = steps_of(&ink);
            for turn in 0..12 {
                let (sin, cos) = (f64::from(turn) / 12.0 * std::f64::consts::TAU).sin_cos();
                let beside = [hand[0] + cos * 10.5, hand[1] + sin * 10.5];
                assert!(
                    inked(&ink, beside),
                    "{what} at {share}: no ink at {beside:?}, beside a nib at {hand:?}"
                );
            }
        }
    }
}

// --- With a pause before a piece, over a tracing picture, and at the end -----------------

/// A pause is counted from when what came before arrived, and so is the hand's way across:
/// both go by at once, and what is drawn next waits for the longer of them.
#[test]
fn a_pause_and_the_way_across_are_the_longer_of_the_two() {
    let start_after = |pen: Option<DrawsWith>, wait: Option<u32>| {
        let first = stroke("a", &[[100.0, 100.0], [300.0, 100.0]]);
        let mut second = stroke("b", &[[900.0, 500.0], [700.0, 500.0]]);
        second.enter = Some(Entrance {
            wait,
            ..Entrance::default()
        });
        let cues = cues_of(&scene_with(pen, vec![first, second]));
        cue(&cues, "b").start - cue(&cues, "a").end
    };
    let pen = Some(DrawsWith::Pen);
    // Half the scene and more away: as long as a crossing takes.
    assert_close(start_after(pen, None), MAX_TRAVEL_MS);
    assert_close(start_after(pen, Some(0)), MAX_TRAVEL_MS);
    assert_close(start_after(pen, Some(100)), MAX_TRAVEL_MS);
    assert_close(start_after(pen, Some(1000)), 1000.0);
    // And with nothing seen to draw it, the pause and nothing else.
    assert_close(start_after(None, Some(0)), 0.0);
    assert_close(start_after(None, Some(100)), 100.0);
    assert_close(start_after(None, None), CUE_GAP_MS);
}

/// A picture to draw over is no part of the film: it is not waited for, and no hand draws
/// it.
#[test]
fn a_tracing_picture_is_drawn_by_nobody() {
    let mut under = picture();
    under.id = "under".into();
    under.underlay = Some(true);
    assert!(under.is_underlay());
    let line = stroke("line", &[[300.0, 200.0], [700.0, 200.0]]);
    let mut engine = scene(vec![under.clone(), line.clone()]);
    let cues = cues_of(&engine);
    assert_eq!(cues.len(), 1);
    assert_eq!(cue(&cues, "line").start, HAND_IN_MS);
    let hand = hand_at(&mut engine, HAND_IN_MS + 1.0).unwrap();
    assert!(far(hand, [300.0, 200.0]) < 2.0, "{hand:?}");
    // With nothing else in the scene there is no hand at all, in the film or in the file.
    let mut alone = scene(vec![under]);
    assert!((0..40).all(|step| hand_at(&mut alone, f64::from(step) * 100.0).is_none()));
    let file = alone
        .export_scene_svg(FRAME, &draw_engine::export::ExportOptions::default())
        .expect("a scene");
    assert!(!file.contains("animateTransform"));
}

/// The panel says what a scene waits for: the hand, when it is that.
#[test]
fn a_scene_that_waits_for_the_hand_says_so() {
    let facts = |pen: Option<DrawsWith>| {
        let mut frame = frame_named(FRAME, 0, pen);
        frame.scene.get_or_insert_with(SceneTiming::default).target = Some(100);
        let line = stroke("a", &[[300.0, 200.0], [700.0, 200.0]]);
        let mut engine = engine_with_measure(vec![frame, line]);
        engine.select(vec![FRAME.into()]);
        engine.selection_style().scene.expect("a scene").from
    };
    assert_eq!(facts(Some(DrawsWith::Pen)), Some(LengthFrom::Pen));
    assert_eq!(facts(None), Some(LengthFrom::Words));
}
