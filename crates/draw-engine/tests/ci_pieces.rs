//! Pieces (`engine/pieces.rs`): a scene that comes in the order she draws it, with one key
//! to begin the next piece and pauses where she asks for them.
//!
//! No oracle — Excalidraw animates nothing.

mod common;
use common::*;
use draw_engine::engine::vectorize;
use draw_engine::scene::draw_plan::DrawOrder;
use draw_engine::*;
use std::collections::HashMap;

const ONE: &str = "one";
/// A step of two pictures at thirty a second.
const STEP: f64 = 2.0 * 1000.0 / 30.0;

fn frame_at(id: &str, x: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y: 0.0,
            width: 800.0,
            height: 450.0,
        },
    );
    frame.id = id.into();
    frame.name = Some(id.into());
    frame
}

/// `frame` set to In steps and Cut in: one entrance a step.
fn in_steps(mut frame: DrawElement) -> DrawElement {
    frame.scene = Some(SceneTiming {
        step: Some(2),
        enter: Some(EnterKind::Cut),
        ..SceneTiming::default()
    });
    frame
}

fn stroke(id: &str, frame: &str) -> DrawElement {
    let mut stroke = connector(100.0, 100.0, 160.0, 160.0, DrawElementType::Freedraw);
    stroke.points = Some(vec![[0.0, 0.0], [20.0, 25.0], [40.0, 35.0], [60.0, 60.0]]);
    stroke.id = id.into();
    stroke.frame_id = Some(frame.into());
    stroke
}

fn keyed(mut element: DrawElement, at: f64) -> DrawElement {
    let enter = element.enter.get_or_insert_with(Entrance::default);
    enter.at = Some(at);
    element
}

fn waiting(mut element: DrawElement, wait: u32) -> DrawElement {
    let enter = element.enter.get_or_insert_with(Entrance::default);
    enter.wait = Some(wait);
    element
}

fn entering(mut element: DrawElement, kind: EnterKind) -> DrawElement {
    let enter = element.enter.get_or_insert_with(Entrance::default);
    enter.kind = Some(kind);
    element
}

fn grouped(mut element: DrawElement, groups: &[&str]) -> DrawElement {
    element.group_ids = groups.iter().map(|id| (*id).to_owned()).collect();
    element
}

fn starts(elements: &[DrawElement], frame: &str) -> HashMap<String, f64> {
    scene_cues(elements.iter(), frame)
        .into_iter()
        .map(|cue| (cue.id, cue.start))
        .collect()
}

// ── The order, and what arrives together ────────────────────────────────────────────

#[test]
fn what_shares_a_key_comes_in_together_one_piece_a_step() {
    let mut elements: Vec<DrawElement> = [1.0, 1.0, 2.0, 2.0, 2.0, 3.0]
        .into_iter()
        .enumerate()
        .map(|(index, key)| keyed(stroke(&format!("s{index}"), ONE), key))
        .collect();
    elements.push(in_steps(frame_at(ONE, 0.0)));
    let at = starts(&elements, ONE);
    for (id, step) in [("s0", 0.0), ("s1", 0.0), ("s2", 1.0), ("s3", 1.0)] {
        assert_close(at[id], step * STEP);
    }
    for (id, step) in [("s4", 1.0), ("s5", 2.0)] {
        assert_close(at[id], step * STEP);
    }
}

#[test]
fn a_piece_need_not_be_one_run_of_the_stack_and_the_keys_are_the_order() {
    let elements = [
        keyed(stroke("bottom", ONE), 3.0),
        keyed(stroke("middle", ONE), 1.0),
        keyed(stroke("top", ONE), 3.0),
        keyed(stroke("over", ONE), 2.0),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    assert_close(at["middle"], 0.0);
    assert_close(at["over"], STEP);
    assert_close(at["bottom"], 2.0 * STEP);
    assert_close(at["top"], 2.0 * STEP);
}

#[test]
fn a_piece_waits_from_when_the_one_before_has_arrived_and_begins_on_a_step() {
    let elements = [
        keyed(stroke("a", ONE), 1.0),
        waiting(keyed(stroke("b", ONE), 2.0), 800),
        waiting(keyed(stroke("b2", ONE), 2.0), 800),
        keyed(stroke("c", ONE), 3.0),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    // 800 ms is twelve steps of 66.7.
    assert_close(at["b"], 12.0 * STEP);
    assert_close(at["b2"], at["b"]);
    assert_close(at["c"], 13.0 * STEP);

    // In a smooth scene, from the end of what is drawn before it, to the millisecond.
    let smooth = [
        keyed(stroke("a", ONE), 1.0),
        waiting(keyed(stroke("b", ONE), 2.0), 800),
        frame_at(ONE, 0.0),
    ];
    let cues = scene_cues(smooth.iter(), ONE);
    assert_close(cues[1].start, cues[0].end + 800.0);
}

#[test]
fn with_no_key_a_scene_plays_as_it_always_did() {
    // As the engine of before had it: each its own entrance, a group one, a gap between.
    let elements = [
        stroke("a", ONE),
        grouped(stroke("g1", ONE), &["g"]),
        grouped(stroke("g2", ONE), &["g"]),
        entering(stroke("b", ONE), EnterKind::Pop),
        frame_at(ONE, 0.0),
    ];
    let cues = scene_cues(elements.iter(), ONE);
    let ids: Vec<&str> = cues.iter().map(|cue| cue.id.as_str()).collect();
    assert_eq!(ids, ["a", "g1", "g2", "b"]);
    assert_close(cues[0].end, MIN_DRAW_MS);
    assert_close(cues[1].start, cues[0].end + CUE_GAP_MS);
    assert_close(cues[2].start, cues[1].end);
    assert_close(cues[3].start, cues[2].end + CUE_GAP_MS);
    assert_close(cues[3].end, cues[3].start + POP_MS);
}

#[test]
fn a_piece_of_two_groups_arrives_as_one_and_moves_as_two() {
    let swaying = |id: &str, group: &str, x: f64| {
        let mut element = keyed(grouped(stroke(id, ONE), &[group]), 2.0);
        element.x = x;
        element.motion = Some(vec![Motion {
            together: Some(true),
            ..Motion::new(MotionKind::Sway)
        }]);
        element
    };
    let elements = vec![
        keyed(stroke("a", ONE), 1.0),
        swaying("p", "left", 100.0),
        swaying("p2", "left", 130.0),
        swaying("q", "right", 500.0),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    assert_close(at["p"], STEP);
    assert_close(at["q"], STEP);
    let mut engine = engine_with_scene(elements);
    engine.set_playback(ONE, 900.0);
    let moved = engine.motions_now();
    assert_eq!(moved["p"].matrix, moved["p2"].matrix, "one body");
    assert_ne!(moved["p"].matrix, moved["q"].matrix, "and another");
}

#[test]
fn what_has_no_key_is_the_first_piece_wherever_it_lies() {
    let elements = [
        keyed(stroke("k", ONE), 2.0),
        stroke("a", ONE),
        stroke("b", ONE),
        keyed(stroke("k2", ONE), 2.0),
        stroke("c", ONE),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    for id in ["a", "b", "c"] {
        assert_close(at[id], 0.0);
    }
    assert_close(at["k"], STEP);
    assert_close(at["k2"], STEP);
}

#[test]
fn a_backdrop_there_from_the_start_does_not_make_the_first_piece_one() {
    let elements = [
        entering(stroke("sky", ONE), EnterKind::None),
        stroke("a", ONE),
        keyed(stroke("b", ONE), 2.0),
        frame_at(ONE, 0.0),
    ];
    let cues = scene_cues(elements.iter(), ONE);
    let of = |id: &str| cues.iter().find(|cue| cue.id == id).expect("a cue");
    assert_eq!(of("sky").kind, EnterKind::None);
    assert_eq!(of("a").kind, EnterKind::Draw);
    assert_close(of("a").end, MIN_DRAW_MS);
    assert_close(of("b").start, of("a").end + CUE_GAP_MS);
}

#[test]
fn a_group_is_one_entrance_still_and_its_first_member_says_which_piece() {
    let elements = [
        keyed(stroke("a", ONE), 2.0),
        grouped(keyed(stroke("g1", ONE), 1.0), &["g"]),
        grouped(keyed(stroke("g2", ONE), 5.0), &["g"]),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    assert_close(at["g1"], 0.0);
    assert_close(at["g2"], 0.0);
    assert_close(at["a"], STEP);
}

#[test]
fn a_piece_told_to_come_bit_by_bit_takes_its_groups_as_its_bits() {
    let piece = |element: DrawElement| entering(keyed(element, 1.0), EnterKind::Pieces);
    let elements = [
        piece(stroke("a", ONE)),
        piece(grouped(stroke("g1", ONE), &["g"])),
        piece(grouped(stroke("g2", ONE), &["g"])),
        piece(stroke("b", ONE)),
        in_steps(frame_at(ONE, 0.0)),
    ];
    let at = starts(&elements, ONE);
    assert_close(at["a"], 0.0);
    assert_close(at["g1"], STEP);
    assert_close(at["g2"], STEP);
    assert_close(at["b"], 2.0 * STEP);
}

#[test]
fn a_piece_is_uncovered_as_one_over_the_box_of_all_of_it() {
    let mut far = entering(keyed(stroke("far", ONE), 1.0), EnterKind::Wipe);
    far.x = 600.0;
    let engine_of = |elements: Vec<DrawElement>| {
        let mut engine = engine_with_scene(elements);
        engine.set_playback(ONE, 100.0);
        engine.paint_view().scratch
    };
    let boxes = engine_of(vec![
        entering(keyed(stroke("near", ONE), 1.0), EnterKind::Wipe),
        keyed(stroke("later", ONE), 2.0),
        far,
        frame_at(ONE, 0.0),
    ]);
    assert_eq!(boxes["near"], boxes["far"]);
    assert!(boxes["near"].min_x < 100.0 && boxes["near"].max_x > 660.0);
}

#[test]
fn a_key_that_is_no_number_costs_itself_and_never_the_drawing() {
    let mut stored = serde_json::to_value(stroke("a", ONE)).expect("json");
    for (at, wait) in [
        (serde_json::json!("first"), serde_json::json!(-5)),
        (serde_json::json!(null), serde_json::json!("long")),
        (serde_json::json!([1]), serde_json::json!({})),
    ] {
        stored["enter"] = serde_json::json!({ "kind": "pop", "at": at, "wait": wait });
        let read: DrawElement = serde_json::from_value(stored.clone()).expect("the element");
        let enter = read.enter.expect("its entrance");
        assert_eq!(enter.kind, Some(EnterKind::Pop));
        assert_eq!((enter.at, enter.wait), (None, None));
    }
    stored["enter"] = serde_json::json!({ "at": 2.25, "wait": 9_000_000 });
    let read: DrawElement = serde_json::from_value(stored).expect("the element");
    let enter = read.enter.expect("its entrance");
    assert_eq!((enter.at, enter.wait), (Some(2.25), Some(MAX_WAIT_MS)));
}

// ── Drawn, a piece at a time ────────────────────────────────────────────────────────

/// A board looked at one to one, with the scene `one` whole on it.
fn board(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = engine_with_scene(elements);
    engine.set_viewport(1000.0, 600.0, 1.0);
    engine.camera = Camera {
        x: 100.0,
        y: 75.0,
        scale: 1.0,
    };
    engine
}

fn paper() -> DrawEngine {
    board(vec![in_steps(frame_at(ONE, 0.0))])
}

fn drag(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    let a = world_to_screen(engine.camera, from.0, from.1);
    let b = world_to_screen(engine.camera, to.0, to.1);
    engine.begin_pointer(a.x, a.y, false, false);
    for step in 1..=8 {
        let t = f64::from(step) / 8.0;
        engine.move_pointer(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, false, false);
    }
    engine.end_pointer();
}

fn live(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .collect()
}

/// The element `make` adds, whichever way it adds one.
fn made(engine: &mut DrawEngine, make: impl FnOnce(&mut DrawEngine)) -> String {
    let before: Vec<String> = live(engine).into_iter().map(|el| el.id).collect();
    make(engine);
    let mut new: Vec<String> = live(engine)
        .into_iter()
        .map(|el| el.id)
        .filter(|id| !before.contains(id))
        .collect();
    assert_eq!(new.len(), 1, "one new thing");
    new.remove(0)
}

fn draws(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) -> String {
    engine.set_tool(DrawTool::Freedraw);
    made(engine, |engine| drag(engine, from, to))
}

/// A stroke of its own on the nth place of the scene.
fn draw(engine: &mut DrawEngine, nth: u8) -> String {
    let x = 60.0 + f64::from(nth) * 60.0;
    draws(engine, (x, 100.0), (x + 30.0, 160.0))
}

fn enter_of(engine: &DrawEngine, id: &str) -> Entrance {
    live(engine)
        .into_iter()
        .find(|el| el.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
        .enter
        .unwrap_or_default()
}

fn key_of(engine: &DrawEngine, id: &str) -> Option<f64> {
    enter_of(engine, id).at
}

/// Which step each thing of `one` arrives on.
fn step_of(engine: &DrawEngine, id: &str) -> i64 {
    let at = starts(&engine.get_scene(), ONE)[id];
    #[allow(clippy::cast_possible_truncation)]
    let step = (at / STEP).round() as i64;
    step
}

#[test]
fn one_press_between_two_strokes_is_two_pieces_and_nothing_else_is_written() {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    let a2 = draw(&mut engine, 1);
    let before = engine.export_json();

    let begun = engine.next_piece(false).expect("a scene");
    assert_eq!((begun.piece, begun.first, begun.steps), (2, true, true));
    assert_eq!(begun.scene, ONE);
    // Pressed twice it is one new piece.
    let again = engine.next_piece(false).expect("a scene");
    assert_eq!((again.piece, again.first), (2, false));
    assert_eq!(engine.export_json(), before, "a press writes nothing");

    let b = draw(&mut engine, 2);
    let b2 = draw(&mut engine, 3);
    assert_eq!(enter_of(&engine, &a), Entrance::default());
    assert_eq!(key_of(&engine, &b), key_of(&engine, &b2));
    let key = key_of(&engine, &b).expect("a key");
    assert!((2.0..2.5).contains(&key), "the second: {key}");
    for (id, step) in [(&a, 0), (&a2, 0), (&b, 1), (&b2, 1)] {
        assert_eq!(step_of(&engine, id), step);
    }
    // One undo is one stroke, and leaves no key behind.
    engine.undo();
    engine.undo();
    assert!(!engine
        .get_scene()
        .iter()
        .any(|el| !el.is_deleted && el.enter.is_some()));
}

#[test]
fn a_stroke_undone_and_drawn_again_is_in_the_piece_it_was_in() {
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.next_piece(false).expect("a scene");
    let b = draw(&mut engine, 1);
    engine.next_piece(true).expect("a scene");
    let c = draw(&mut engine, 2);
    let was = enter_of(&engine, &c);
    engine.undo();
    assert_eq!(engine.piece_facts().current, Some(3));
    assert!(engine.piece_facts().fresh);
    // Drawn again: the third piece, after its pause, and not more of the second.
    let c = draw(&mut engine, 3);
    assert_eq!(enter_of(&engine, &c), was);

    // Back past the press, what she draws is more of the piece she is back in.
    engine.undo();
    engine.undo();
    assert_eq!(engine.piece_facts().current, Some(2));
    let b2 = draw(&mut engine, 4);
    assert!(key_of(&engine, &b2).is_some_and(|key| (2.0..2.5).contains(&key)));
    let _ = b;
    // And the press she undid is not come back to.
    let b3 = draw(&mut engine, 5);
    assert_eq!(key_of(&engine, &b3), key_of(&engine, &b2));
    assert_eq!(engine.piece_facts().count, 2);
}

#[test]
fn a_press_undone_and_come_back_to_is_still_pressed() {
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.next_piece(false).expect("a scene");
    draw(&mut engine, 1);
    engine.undo();
    engine.undo();
    assert_eq!(engine.piece_facts().current, Some(1));
    engine.redo();
    assert_eq!(engine.piece_facts().current, Some(2));
    let b = draw(&mut engine, 2);
    assert!(key_of(&engine, &b).is_some_and(|key| key > 2.0));
}

#[test]
fn a_picture_vectorized_later_arrives_when_the_picture_did() {
    let (engine, _) = three();
    let mut picture = box_at(300.0, 200.0, 200.0, 100.0);
    picture.id = "picture".into();
    picture.kind = DrawElementType::Image;
    picture.data_url = Some("data:image/png;base64,iVBORw0KGgo=".into());
    picture.frame_id = Some(ONE.into());
    picture.enter = Entrance {
        at: Some(2.0),
        ..Entrance::default()
    }
    .into();
    let mut elements = live(&engine);
    elements.insert(0, picture);
    let mut engine = board(elements);
    let options = vectorize::VectorizeOptions {
        keep_original: false,
        limits: vectorize::VectorizeLimits {
            max_trace_shapes: 1,
            max_elements: 100,
            max_points_per_element: 100,
            max_group_depth: 8,
            max_data_url_length: 1000,
        },
    };
    let traced = made(&mut engine, |engine| {
        engine
            .vectorize_to_picture(
                "picture",
                "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=",
                options,
            )
            .expect("a trace");
    });
    assert_eq!(key_of(&engine, &traced), Some(2.0));
}

#[test]
fn a_piece_rubbed_out_is_begun_again_by_the_next_stroke() {
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.next_piece(true).expect("a scene");
    let b = draw(&mut engine, 1);
    let was = enter_of(&engine, &b);
    engine.set_tool(DrawTool::Eraser);
    drag(&mut engine, (110.0, 130.0), (160.0, 130.0));
    assert!(!live(&engine).iter().any(|el| el.id == b), "rubbed out");
    let c = draw(&mut engine, 1);
    assert_eq!(enter_of(&engine, &c), was);
}

#[test]
fn after_a_pause_the_piece_waits_a_second_or_what_she_types() {
    let mut engine = paper();
    draw(&mut engine, 0);
    let begun = engine.next_piece(true).expect("a scene");
    assert_eq!(begun.wait, Some(PIECE_PAUSE_MS));
    let b = draw(&mut engine, 1);
    let b2 = draw(&mut engine, 2);
    assert_eq!(enter_of(&engine, &b).wait, Some(1000));
    // On every member, and one step of undo.
    assert!(engine.set_piece_wait(Some(400)));
    assert_eq!(engine.piece_facts().wait, Some(400));
    for id in [&b, &b2] {
        assert_eq!(enter_of(&engine, id).wait, Some(400));
    }
    assert_eq!(step_of(&engine, &b), 6);
    engine.undo();
    for id in [&b, &b2] {
        assert_eq!(enter_of(&engine, id).wait, Some(1000));
    }
    // Nought is no pause: the piece follows by the scene's own beat, and is a piece still.
    engine.set_piece_wait(Some(0));
    assert_eq!(enter_of(&engine, &b).wait, None);
    assert_eq!(step_of(&engine, &b), 1);

    // Typed before anything is drawn in it, it is written with what is.
    engine.next_piece(true).expect("a scene");
    let json = engine.export_json();
    engine.set_piece_wait(Some(2000));
    assert_eq!(engine.export_json(), json);
    let c = draw(&mut engine, 3);
    assert_eq!(enter_of(&engine, &c).wait, Some(2000));
}

#[test]
fn colour_laid_under_a_line_comes_with_that_line() {
    let mut engine = paper();
    engine.set_tool(DrawTool::Rectangle);
    // Four strokes round a square: piece 1.
    let walls = [
        ((100.0, 100.0), (200.0, 100.0)),
        ((200.0, 100.0), (200.0, 200.0)),
        ((200.0, 200.0), (100.0, 200.0)),
        ((100.0, 200.0), (100.0, 100.0)),
    ];
    let first: Vec<String> = walls
        .iter()
        .map(|&(from, to)| draws(&mut engine, from, to))
        .collect();
    engine.next_piece(true).expect("a scene");
    // A second square on its right side: piece 2, but for the wall they share.
    let second: Vec<String> = [
        ((200.0, 100.0), (300.0, 100.0)),
        ((300.0, 100.0), (300.0, 200.0)),
        ((300.0, 200.0), (200.0, 200.0)),
    ]
    .iter()
    .map(|&(from, to)| draws(&mut engine, from, to))
    .collect();
    engine.next_piece(false).expect("a scene");
    let third = draw(&mut engine, 6);

    let fill = |engine: &mut DrawEngine, x: f64, y: f64| {
        let at = world_to_screen(engine.camera, x, y);
        engine.bucket_fill_at(at.x, at.y).expect("four walls")
    };
    let one = fill(&mut engine, 150.0, 150.0);
    assert_eq!(enter_of(&engine, &one), Entrance::default());
    assert_eq!(step_of(&engine, &one), 0);
    // Under the wall of the first piece, it still waits for its other three.
    let two = fill(&mut engine, 250.0, 150.0);
    assert_eq!(enter_of(&engine, &two), enter_of(&engine, &second[0]));
    // It lies under its lines, and the pause it now speaks for is still there.
    assert_eq!(step_of(&engine, &two), step_of(&engine, &second[0]));
    assert_eq!(step_of(&engine, &second[0]), 15);
    let _ = first;

    // A text typed then is of the piece she is on.
    engine.set_tool(DrawTool::Text);
    let text = made(&mut engine, |engine| {
        let at = world_to_screen(engine.camera, 400.0, 300.0);
        engine.begin_pointer(at.x, at.y, false, false);
        engine.end_pointer();
        let id = engine.get_selection()[0].clone();
        engine.set_element_text(&id, "hello");
    });
    assert_eq!(key_of(&engine, &text), key_of(&engine, &third));
}

#[test]
fn a_face_coloured_after_its_eyes_comes_with_the_face() {
    let mut face = ellipse_at(100.0, 100.0, 200.0, 200.0);
    let mut eye = ellipse_at(150.0, 150.0, 30.0, 30.0);
    face.id = "face".into();
    eye.id = "eye".into();
    face.frame_id = Some(ONE.into());
    eye.frame_id = Some(ONE.into());
    let mut later = keyed(stroke("later", ONE), 4.0);
    later.x = 500.0;
    let mut engine = board(vec![
        keyed(face, 2.0),
        keyed(eye, 3.0),
        later,
        in_steps(frame_at(ONE, 0.0)),
    ]);
    let at = world_to_screen(engine.camera, 200.0, 250.0);
    let colour = engine.bucket_fill_at(at.x, at.y).expect("a face");
    assert_eq!(key_of(&engine, &colour), Some(2.0));
}

#[test]
fn two_people_who_begin_a_piece_at_once_begin_two() {
    let four = || {
        board(vec![
            keyed(stroke("d", ONE), 4.0),
            in_steps(frame_at(ONE, 0.0)),
        ])
    };
    let (mut hers, mut his) = (four(), four());
    for engine in [&mut hers, &mut his] {
        engine.next_piece(false).expect("a scene");
    }
    let (a, b) = (draw(&mut hers, 1), draw(&mut his, 2));
    let (ka, kb) = (
        key_of(&hers, &a).expect("a key"),
        key_of(&his, &b).expect("a key"),
    );
    assert!((5.0..5.5).contains(&ka) && (5.0..5.5).contains(&kb));
    assert_ne!(ka, kb);
    let sent: Vec<DrawElement> = his
        .get_scene()
        .into_iter()
        .filter(|el| el.id == b)
        .collect();
    let patch = serde_json::json!({ "type": "osidraw", "elements": sent });
    assert!(hers.apply_remote_patch(&patch.to_string()));
    assert_ne!(step_of(&hers, &a), step_of(&hers, &b));
    assert_eq!(hers.piece_facts().count, 3);
}

/// Told to be drawn, a thing is drawn whatever its scene is told later: neither a pause, nor
/// letting go of the pieces, takes that word back.
#[test]
fn a_thing_told_to_be_drawn_is_told_so_after_its_piece_is_forgotten() {
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.next_piece(true).expect("a scene");
    let b = draw(&mut engine, 1);
    engine.select(vec![b.clone()]);
    engine.set_entrance(Some(EnterKind::Draw), None, None);
    assert_eq!(enter_of(&engine, &b).kind, Some(EnterKind::Draw));
    let key = key_of(&engine, &b);
    assert!(engine.set_piece_wait(None));
    let told = enter_of(&engine, &b);
    assert_eq!(
        (told.kind, told.at, told.wait),
        (Some(EnterKind::Draw), key, None)
    );
    engine.forget_pieces(ONE);
    let told = enter_of(&engine, &b);
    assert_eq!((told.kind, told.at), (Some(EnterKind::Draw), None));
}

#[test]
fn a_scene_whose_pieces_are_forgotten_plays_as_before_the_first_press() {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    let b = draw(&mut engine, 1);
    engine.next_piece(true).expect("a scene");
    let c = draw(&mut engine, 2);
    // How it enters is not the piece's to forget.
    engine.select(vec![c.clone()]);
    engine.set_entrance(Some(EnterKind::Fade), None, None);
    let cut = engine.export_json();
    assert_eq!(engine.forget_pieces(ONE), 1);
    let kept = enter_of(&engine, &c);
    assert_eq!(
        (kept.kind, kept.at, kept.wait),
        (Some(EnterKind::Fade), None, None)
    );
    assert_eq!(
        [&a, &b].map(|id| step_of(&engine, id)),
        [0, 1],
        "one after another again"
    );
    assert!(!engine.piece_facts().cut);
    engine.undo();
    let keys = |json: &str| json.matches("\"at\"").count();
    assert_eq!(keys(&engine.export_json()), keys(&cut), "one step");
    // A press forgotten with them is gone too.
    engine.next_piece(false).expect("a scene");
    engine.forget_pieces(ONE);
    let d = draw(&mut engine, 3);
    assert_eq!(key_of(&engine, &d), None);
}

#[test]
fn with_no_scene_to_draw_in_a_press_says_so_and_does_nothing() {
    let mut engine = board(vec![frame_at("far", 9000.0)]);
    let before = engine.export_json();
    assert_eq!(engine.next_piece(false), Err(NoPiece::NoScene));
    assert_eq!(engine.export_json(), before);
    assert_eq!(engine.piece_facts(), PieceFacts::default());

    let mut cel = frame_at(ONE, 0.0);
    cel.scene = Some(SceneTiming {
        instant: Some(true),
        ..SceneTiming::default()
    });
    let mut engine = board(vec![cel]);
    assert_eq!(engine.next_piece(false), Err(NoPiece::AtOnce));
    assert!(engine.piece_facts().at_once);

    // Nor while the board is being played.
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.set_playback(ONE, 0.0);
    assert_eq!(engine.next_piece(false), Err(NoPiece::NoScene));
    engine.clear_playback();
    assert!(engine.next_piece(false).is_ok());
}

// ── Whatever is made in a scene, however it is made ─────────────────────────────────

/// Three pieces, each one stroke, the third she is on: `(engine, their ids)`.
fn three() -> (DrawEngine, [String; 3]) {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    engine.next_piece(false).expect("a scene");
    let b = draw(&mut engine, 1);
    engine.next_piece(false).expect("a scene");
    let c = draw(&mut engine, 2);
    (engine, [a, b, c])
}

#[test]
fn a_shape_a_copy_and_a_paste_are_of_the_piece_she_is_on() {
    let (mut engine, [_, b, c]) = three();
    let on = key_of(&engine, &c);
    engine.set_tool(DrawTool::Rectangle);
    let shape = made(&mut engine, |engine| {
        drag(engine, (400.0, 100.0), (460.0, 160.0));
    });
    assert_eq!(key_of(&engine, &shape), on);

    // A copy of what is in the second piece is drawn now, not then.
    engine.select(vec![b.clone()]);
    let copy = made(&mut engine, |engine| engine.duplicate_selection(0.0, 80.0));
    assert_eq!(key_of(&engine, &copy), on);

    // And what came from another scene leaves its own order there.
    let other = serde_json::json!({
        "type": "osidraw",
        "elements": [entering(keyed(stroke("x", "elsewhere"), 90.0), EnterKind::Pop)],
    });
    let pasted = made(&mut engine, |engine| {
        assert!(engine.paste_json(Some(&other.to_string()), Some((500.0, 400.0))));
    });
    assert_eq!(key_of(&engine, &pasted), on);
}

#[test]
fn a_key_from_elsewhere_does_not_cut_a_scene_that_has_no_pieces() {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    let b = draw(&mut engine, 1);
    let other = serde_json::json!({
        "type": "osidraw",
        "elements": [entering(waiting(keyed(stroke("x", "elsewhere"), 90.0), 700), EnterKind::Pop)],
    });
    let pasted = made(&mut engine, |engine| {
        engine.paste_json(Some(&other.to_string()), Some((500.0, 400.0)));
    });
    let enter = enter_of(&engine, &pasted);
    assert_eq!(
        (enter.kind, enter.at, enter.wait),
        (Some(EnterKind::Pop), None, None)
    );
    assert_eq!([&a, &b, &pasted].map(|id| step_of(&engine, id)), [0, 1, 2]);
}

#[test]
fn a_scene_copied_whole_keeps_its_pieces() {
    let (mut engine, ids) = three();
    let mut keys: Vec<Option<f64>> = ids.iter().map(|id| key_of(&engine, id)).collect();
    engine.select(vec![ONE.to_owned()]);
    engine.duplicate_selection(2000.0, 0.0);
    let copy = engine.get_selection();
    let frame = live(&engine)
        .into_iter()
        .find(|el| copy.contains(&el.id) && is_frame(el))
        .expect("the copy of the scene");
    let mut copied: Vec<Option<f64>> = live(&engine)
        .iter()
        .filter(|el| el.frame_id.as_ref() == Some(&frame.id))
        .map(|el| el.enter.as_ref().and_then(|enter| enter.at))
        .collect();
    keys.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
    copied.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
    assert_eq!(copied, keys);
}

#[test]
fn a_line_cut_by_the_eraser_stays_in_its_piece_on_both_sides() {
    let mut engine = paper();
    let long = draws(&mut engine, (100.0, 300.0), (500.0, 300.0));
    engine.next_piece(false).expect("a scene");
    draw(&mut engine, 0);
    engine.set_eraser_mode(EraserMode::Cut);
    engine.set_tool(DrawTool::Eraser);
    let cut = made(&mut engine, |engine| {
        drag(engine, (300.0, 260.0), (300.0, 340.0));
    });
    for id in [&long, &cut] {
        assert_eq!(key_of(&engine, id), None, "of the first piece still");
        assert_eq!(step_of(&engine, id), 0);
    }
}

#[test]
fn a_line_cut_at_a_joint_stays_in_its_piece_on_both_sides() {
    let mut engine = paper();
    let arm = draws(&mut engine, (100.0, 300.0), (500.0, 300.0));
    engine.next_piece(false).expect("a scene");
    draw(&mut engine, 0);
    engine.set_tool(DrawTool::Select);
    engine.select(vec![arm.clone()]);
    let at = world_to_screen(engine.camera, 300.0, 300.0);
    let fore = made(&mut engine, |engine| {
        assert_eq!(engine.set_joint_at(at.x, at.y), JointPlaced::Cut);
    });
    for id in [&arm, &fore] {
        assert_eq!(key_of(&engine, id), None, "of the first piece still");
    }
}

#[test]
fn words_put_in_a_shape_and_taken_out_again_stay_in_their_piece() {
    let (mut engine, [_, b, _]) = three();
    let on = key_of(&engine, &b);
    let mut text = text_at(300.0, 300.0, 60.0, 25.0);
    text.id = "words".into();
    text.frame_id = Some(ONE.into());
    text.enter = enter_of(&engine, &b).into();
    let patch = serde_json::json!({ "type": "osidraw", "elements": [text] });
    engine.apply_remote_patch(&patch.to_string());
    engine.select(vec!["words".to_owned()]);
    let shape = made(&mut engine, |engine| engine.wrap_text_in_container());
    assert_eq!(
        key_of(&engine, &shape),
        on,
        "the shape comes with its words"
    );
    engine.unbind_text();
    assert_eq!(key_of(&engine, "words"), on, "and they stay when let go");
}

#[test]
fn a_label_let_go_of_its_shape_is_of_the_piece_the_shape_is() {
    let mut shape = box_at(300.0, 200.0, 200.0, 100.0);
    shape.id = "shape".into();
    shape.frame_id = Some(ONE.into());
    shape.bound_text_id = Some("words".into());
    // A label has no key: it comes with its shape.
    let mut words = text_at(350.0, 230.0, 60.0, 25.0);
    words.id = "words".into();
    words.frame_id = Some(ONE.into());
    words.container_id = Some("shape".into());
    let mut engine = board(vec![
        stroke("a", ONE),
        keyed(shape, 2.0),
        words,
        keyed(stroke("c", ONE), 3.0),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    assert_eq!(step_of(&engine, "words"), 1);
    engine.select(vec!["shape".into()]);
    engine.unbind_text();
    assert_eq!(key_of(&engine, "words"), Some(2.0));
    assert_eq!(step_of(&engine, "words"), 1);
}

#[test]
fn a_thing_dragged_to_another_scene_leaves_its_order_behind() {
    let (engine, [_, b, _]) = three();
    let mut elements = live(&engine);
    elements.push(stroke("other", "two"));
    elements.push(in_steps(frame_at("two", 900.0)));
    let mut engine = board(elements);
    engine.select(vec![b.clone()]);
    engine.nudge_selection(900.0, 0.0);
    // Wherever a move settles membership, by a drag.
    engine.set_tool(DrawTool::Select);
    drag(&mut engine, (1035.0, 130.0), (1040.0, 135.0));
    let moved = live(&engine).into_iter().find(|el| el.id == b).expect("b");
    assert_eq!(moved.frame_id.as_deref(), Some("two"));
    assert_eq!(key_of(&engine, &b), None);
}

// ── What a piece says, it says as one ───────────────────────────────────────────────

#[test]
fn how_one_stroke_enters_is_how_its_piece_does() {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    engine.next_piece(true).expect("a scene");
    let b = draw(&mut engine, 1);
    let b2 = draw(&mut engine, 2);
    engine.select(vec![b2.clone()]);
    engine.set_entrance(Some(EnterKind::Pop), None, None);
    for id in [&b, &b2] {
        let enter = enter_of(&engine, id);
        assert_eq!((enter.kind, enter.wait), (Some(EnterKind::Pop), Some(1000)));
    }
    assert_eq!(enter_of(&engine, &a), Entrance::default());
    let shown = engine.selection_style().enter.expect("a stroke enters");
    assert_eq!(shown.kind, Some(EnterKind::Pop));
    engine.undo();
    assert_eq!(enter_of(&engine, &b).kind, None, "one step");

    // What is drawn after it is of the piece, and says what it says.
    engine.redo();
    let b3 = draw(&mut engine, 3);
    assert_eq!(enter_of(&engine, &b3), enter_of(&engine, &b));
}

#[test]
fn the_panel_shows_how_the_piece_enters_whatever_one_stroke_of_it_says() {
    // As a board another hand wrote may have it: it plays as its first says.
    let mut engine = board(vec![
        stroke("a", ONE),
        entering(keyed(stroke("b", ONE), 2.0), EnterKind::Pop),
        entering(keyed(stroke("c", ONE), 2.0), EnterKind::Fade),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    engine.select(vec!["c".into()]);
    let shown = engine.selection_style().enter.expect("a stroke enters");
    assert_eq!(shown.kind, Some(EnterKind::Pop));
}

#[test]
fn the_panel_is_told_which_piece_she_is_on_or_has_selected() {
    let (mut engine, [a, b, _]) = three();
    let facts = engine.piece_facts();
    assert_eq!(facts.scene.as_deref(), Some(ONE));
    assert_eq!((facts.count, facts.current), (3, Some(3)));
    assert!(facts.cut && facts.steps && !facts.fresh);
    engine.next_piece(true).expect("a scene");
    let facts = engine.piece_facts();
    assert_eq!((facts.count, facts.current), (4, Some(4)));
    assert!(facts.fresh);
    assert_eq!(facts.wait, Some(1000));

    engine.select(vec![b.clone()]);
    let facts = engine.selection_style().pieces;
    assert_eq!((facts.current, facts.wait), (Some(2), None));
    // The pause before a piece she drew long ago.
    assert!(engine.set_piece_wait(Some(600)));
    assert_eq!(enter_of(&engine, &b).wait, Some(600));
    assert_eq!(step_of(&engine, &b), 9);
    engine.select(vec![a, b]);
    assert_eq!(engine.piece_facts().current, None);
    assert!(!engine.set_piece_wait(Some(5)), "of which?");
}

#[test]
fn a_smooth_scene_is_set_to_steps_in_one() {
    let mut engine = board(vec![frame_at(ONE, 0.0)]);
    draw(&mut engine, 0);
    let begun = engine.next_piece(false).expect("a scene");
    assert!(!begun.steps);
    assert!(engine.play_in_steps(ONE));
    let timing = |engine: &DrawEngine| {
        let frame = live(engine).into_iter().find(|el| el.id == ONE);
        frame.and_then(|frame| frame.scene).unwrap_or_default()
    };
    // A quarter of a second at thirty pictures a second.
    assert_eq!(timing(&engine).step(), Some(8));
    assert_eq!(timing(&engine).enter(), EnterKind::Cut);
    assert!(!engine.play_in_steps(ONE), "it is already");
    engine.undo();
    assert_eq!(timing(&engine), SceneTiming::default());
    // The piece she asked for is asked for still.
    assert_eq!(engine.piece_facts().current, Some(2));

    // A rhythm she has given it is hers.
    let mut frame = in_steps(frame_at(ONE, 0.0));
    frame.scene = Some(SceneTiming {
        step: Some(5),
        ..SceneTiming::default()
    });
    let mut engine = board(vec![frame]);
    assert!(engine.play_in_steps(ONE));
    assert_eq!(timing(&engine).step(), Some(5));
    assert_eq!(timing(&engine).enter(), EnterKind::Cut);
}

#[test]
fn front_to_back_is_not_the_order_of_a_scene_in_pieces() {
    let (mut engine, ids) = three();
    let before = ids.clone().map(|id| step_of(&engine, &id));
    engine.select(vec![ids[2].clone()]);
    engine.reorder_selection(ZOrderMode::Back);
    let stack: Vec<String> = live(&engine).into_iter().map(|el| el.id).collect();
    assert_eq!(stack[0], ids[2], "it is at the back");
    assert_eq!(ids.map(|id| step_of(&engine, &id)), before);
}

// ── Found by two reviews, 2026-12-30 ────────────────────────────────────────────────

/// What somebody else in the room has in hand.
fn held(engine: &mut DrawEngine, ids: &[&str]) {
    let peer = serde_json::json!({ "id": "p", "name": "P", "color": "#f00", "holds": ids });
    engine.set_peers(vec![serde_json::from_value(peer).expect("a peer")]);
}

fn frame_of(engine: &DrawEngine, id: &str) -> Option<String> {
    live(engine)
        .into_iter()
        .find(|el| el.id == id)
        .and_then(|el| el.frame_id)
}

/// Pieces none, 2.1 (`b`, `b2`) and 3.1, each stroke in a place of its own.
fn cut() -> DrawEngine {
    let place = |mut element: DrawElement, x: f64| {
        element.x = x;
        element
    };
    board(vec![
        place(stroke("a", ONE), 100.0),
        place(keyed(stroke("b", ONE), 2.1), 300.0),
        place(keyed(stroke("b2", ONE), 2.1), 380.0),
        place(keyed(stroke("c", ONE), 3.1), 500.0),
        in_steps(frame_at(ONE, 0.0)),
    ])
}

/// Drags `id`, a stroke of [`stroke`]'s shape at `y` 100, out under the scene and back.
fn out_and_back(engine: &mut DrawEngine, id: &str) {
    engine.set_tool(DrawTool::Select);
    let of = |engine: &DrawEngine| {
        let element = live(engine).into_iter().find(|el| el.id == id);
        element.map(|el| (el.x + 20.0, el.y + 25.0)).expect("it")
    };
    engine.select(vec![id.to_owned()]);
    let (x, y) = of(engine);
    drag(engine, (x, y), (x, 700.0));
    assert_eq!(frame_of(engine, id), None, "out of the scene");
    engine.camera.y = -300.0;
    let from = of(engine);
    drag(engine, from, (x, y));
    engine.camera.y = 75.0;
    assert_eq!(frame_of(engine, id).as_deref(), Some(ONE), "and back");
}

#[test]
fn a_new_key_is_read_back_as_it_was_written() {
    // The shipped reader is one unit in the last place off on a number of 17 digits, and a
    // key that comes back changed from another person's board is another piece. The tests'
    // own reader is exact (`float_roundtrip`), so what is asked is how long it is.
    for _ in 0..300 {
        let mut engine = board(vec![
            keyed(stroke("b", ONE), 2.1),
            in_steps(frame_at(ONE, 0.0)),
        ]);
        engine.next_piece(false).expect("a scene");
        let drawn = draw(&mut engine, 0);
        let key = key_of(&engine, &drawn).expect("a key");
        assert!(key.to_string().len() <= "3.123456".len(), "{key}");
    }
}

#[test]
fn a_stroke_dragged_out_of_its_scene_and_back_is_in_the_piece_it_was_in() {
    // With others of its piece there, with none, and of the first piece, which has no key.
    let mut engine = cut();
    for (id, key) in [("b", Some(2.1)), ("c", Some(3.1)), ("a", None)] {
        out_and_back(&mut engine, id);
        assert_eq!(key_of(&engine, id), key, "{id}");
        assert_eq!(engine.piece_facts().count, 3);
    }
    // Brought back while a new piece is asked for, it does not begin it.
    engine.select(Vec::new());
    engine.set_tool(DrawTool::Freedraw);
    engine.next_piece(false).expect("a scene");
    out_and_back(&mut engine, "a");
    assert_eq!(key_of(&engine, "a"), None);
    engine.select(Vec::new());
    assert!(engine.piece_facts().fresh);
}

#[test]
fn a_scene_she_animated_before_keeps_its_order_and_its_entrances() {
    let mut slow = entering(stroke("slow", ONE), EnterKind::Fade);
    slow.enter.as_mut().expect("its entrance").speed = Some(EnterSpeed::Slow);
    let mut beside = stroke("beside", ONE);
    beside.enter = Some(Entrance {
        with: Some(true),
        ..Entrance::default()
    });
    let before = vec![
        entering(stroke("sky", ONE), EnterKind::None),
        entering(stroke("pop", ONE), EnterKind::Pop),
        slow,
        beside,
        grouped(entering(stroke("g1", ONE), EnterKind::Slide), &["g"]),
        grouped(entering(stroke("g2", ONE), EnterKind::Slide), &["g"]),
        stroke("last", ONE),
        frame_at(ONE, 0.0),
    ];
    let was = starts(&before, ONE);
    let mut engine = board(before.clone());
    let json = engine.export_json();
    let begun = engine.next_piece(false).expect("a scene");
    assert!(begun.first && begun.kept);
    // The group is one entrance, and what is there from the start is none.
    assert_eq!((begun.piece, engine.piece_facts().count), (6, 6));
    assert_eq!(engine.export_json(), json, "a press writes nothing");
    let drawn = draw(&mut engine, 3);
    assert_eq!(engine.piece_facts().count, 6);
    let now = starts(&engine.get_scene(), ONE);
    for (id, start) in &was {
        assert_close(now[id], *start);
    }
    for id in ["pop", "slow", "beside", "last"] {
        assert!(now[&drawn] > now[id], "after {id}");
    }
    // In one step with the stroke, and gone with it.
    engine.undo();
    assert!(engine
        .get_scene()
        .iter()
        .all(|el| el.is_deleted || el.enter.as_ref().is_none_or(|enter| enter.at.is_none())));
    engine.redo();
    assert_eq!(
        engine.forget_pieces(ONE),
        8,
        "and she can still forget them"
    );
    let forgotten = starts(&engine.get_scene(), ONE);
    for (id, start) in &was {
        assert_close(forgotten[id], *start);
    }
}

#[test]
fn the_first_undo_after_a_press_takes_back_the_press() {
    let mut engine = paper();
    let a = draw(&mut engine, 0);
    engine.next_piece(false).expect("a scene");
    engine.undo();
    assert!(live(&engine).iter().any(|el| el.id == a), "her line stays");
    assert_eq!(engine.piece_facts().count, 1);
    // Redo is the press again, and a line then drawn begins the piece.
    engine.redo();
    assert_eq!(engine.piece_facts().count, 2);
    engine.undo();
    let b = draw(&mut engine, 1);
    assert_eq!(
        key_of(&engine, &b),
        None,
        "taken back, it is more of the first"
    );
    // The press she took back and drew past is gone for good.
    engine.undo();
    engine.redo();
    assert!(live(&engine).iter().any(|el| el.id == b));
    assert_eq!(engine.piece_facts().count, 1);
    engine.undo();
    engine.undo();
    assert!(!live(&engine).iter().any(|el| el.id == a));

    // On a board just opened there is no step to undo, and a press to take back.
    let mut engine = board(vec![stroke("a", ONE), in_steps(frame_at(ONE, 0.0))]);
    engine.next_piece(false).expect("a scene");
    engine.undo();
    assert!(!engine.piece_facts().fresh);
}

#[test]
fn a_press_and_its_stroke_are_undone_and_done_again_one_at_a_time() {
    let mut engine = paper();
    draw(&mut engine, 0);
    engine.next_piece(true).expect("a scene");
    let b = draw(&mut engine, 1);
    let was = enter_of(&engine, &b);
    let is = |engine: &DrawEngine| (live(engine).len(), engine.piece_facts().count);
    let mut seen = vec![is(&engine)];
    for _ in 0..3 {
        engine.undo();
        seen.push(is(&engine));
    }
    assert_eq!(seen, [(3, 2), (2, 2), (2, 1), (1, 1)]);
    for _ in 0..3 {
        engine.redo();
        seen.push(is(&engine));
    }
    assert_eq!(seen[4..], [(2, 1), (2, 2), (3, 2)]);
    assert_eq!(enter_of(&engine, &b), was);
}

#[test]
fn a_piece_a_step_is_slow_enough_to_be_seen_at_every_rate() {
    for rate in [None, Some(24), Some(25), Some(60)] {
        let mut frame = frame_at(ONE, 0.0);
        frame.scene = Some(SceneTiming {
            rate,
            ..SceneTiming::default()
        });
        let mut engine = board(vec![frame]);
        assert!(engine.play_in_steps(ONE));
        let frame = live(&engine).remove(0);
        let step = scene_step_ms(&frame).expect("in steps");
        assert!((190.0..=300.0).contains(&step), "{rate:?}: {step} ms");
    }
}

// What another person holds, and what a guard was not seen to do.

#[test]
fn a_pause_and_a_forgetting_leave_what_someone_else_holds() {
    let mut engine = cut();
    held(&mut engine, &["b2"]);
    engine.select(vec!["b".into()]);
    assert!(engine.set_piece_wait(Some(700)));
    assert_eq!(enter_of(&engine, "b").wait, Some(700));
    assert_eq!(enter_of(&engine, "b2").wait, None);
    engine.forget_pieces(ONE);
    assert_eq!(key_of(&engine, "b"), None);
    assert_eq!(key_of(&engine, "b2"), Some(2.1));
}

#[test]
fn a_piece_that_came_with_the_one_before_waits_for_it_once_it_has_a_pause() {
    let mut engine = cut();
    engine.select(vec!["c".into()]);
    engine.set_entrance(None, None, Some(true));
    assert!(enter_of(&engine, "c").with());
    engine.set_piece_wait(Some(700));
    assert!(!enter_of(&engine, "c").with());
    assert!(step_of(&engine, "c") > step_of(&engine, "b"));
}

#[test]
fn a_pause_is_not_written_on_what_is_there_from_the_start() {
    let mut elements = live(&cut());
    elements.insert(0, entering(keyed(stroke("sky", ONE), 3.1), EnterKind::None));
    let mut engine = board(elements);
    engine.set_tool(DrawTool::Freedraw);
    assert!(engine.set_piece_wait(Some(700)));
    assert_eq!(enter_of(&engine, "c").wait, Some(700));
    assert_eq!(enter_of(&engine, "sky").wait, None);
}

#[test]
fn a_backdrop_brought_into_a_scene_is_one_still() {
    let mut sky = entering(stroke("sky", "two"), EnterKind::None);
    sky.x = 1000.0;
    let mut elements = live(&cut());
    // The piece it lands in says something of its own.
    for element in &mut elements {
        if element.id == "c" {
            *element = entering(element.clone(), EnterKind::Pop);
        }
    }
    elements.push(sky);
    elements.push(frame_at("two", 900.0));
    let mut engine = board(elements);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["sky".into()]);
    engine.nudge_selection(-300.0, 0.0);
    drag(&mut engine, (720.0, 125.0), (722.0, 125.0));
    assert_eq!(frame_of(&engine, "sky").as_deref(), Some(ONE));
    assert_eq!(enter_of(&engine, "sky").kind, Some(EnterKind::None));
}

#[test]
fn how_a_picture_is_drawn_along_its_lines_is_its_own_in_any_piece() {
    let mut elements = live(&cut());
    let mut own = stroke("p", "two");
    own.x = 1000.0;
    own.enter = Some(Entrance {
        order: Some(DrawOrder::Inward),
        ..Entrance::default()
    });
    elements.push(own);
    elements.push(frame_at("two", 900.0));
    let mut engine = board(elements);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["p".into()]);
    engine.nudge_selection(-300.0, 0.0);
    drag(&mut engine, (720.0, 125.0), (722.0, 125.0));
    let enter = enter_of(&engine, "p");
    assert_eq!(
        (enter.at, enter.order),
        (Some(3.1), Some(DrawOrder::Inward))
    );
}

#[test]
fn another_board_opened_knows_nothing_of_a_press_on_this_one() {
    let mut engine = cut();
    engine.next_piece(false).expect("a scene");
    assert!(engine.piece_facts().fresh);
    let same = engine.get_scene();
    engine.set_scene(Scene::new(same));
    assert!(!engine.piece_facts().fresh);
}

#[test]
fn a_picture_to_trace_over_is_no_piece() {
    let mut engine = board(vec![
        keyed(stroke("b", ONE), 2.1),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    let before = engine.piece_facts().count;
    engine
        .insert_underlay("data:image/png;base64,Q0FSRA==", 1600.0, 900.0, Some(ONE))
        .expect("a measured picture");
    assert_eq!(engine.piece_facts().count, before);
    let picture = live(&engine).into_iter().find(DrawElement::is_underlay);
    assert_eq!(picture.expect("it").enter, None);
    // Nor with a piece asked for: that one waits for her.
    engine.next_piece(false).expect("a scene");
    engine
        .insert_underlay("data:image/png;base64,Q0FSRA==", 1600.0, 900.0, Some(ONE))
        .expect("another");
    assert!(engine.piece_facts().fresh);
}

#[test]
fn a_scratch_crosses_its_piece_and_not_the_picture_under_it() {
    let mut picture = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 450.0,
        },
    );
    picture.id = "card".into();
    picture.frame_id = Some(ONE.into());
    picture.underlay = Some(true);
    // Neither says a key: both would be of the first piece.
    let scene = [
        entering(stroke("a", ONE), EnterKind::Scratch),
        picture,
        keyed(stroke("b", ONE), 2.1),
        frame_at(ONE, 0.0),
    ];
    let reveal = HashMap::from([(
        "a".to_owned(),
        Reveal {
            progress: 0.5,
            kind: EnterKind::Scratch,
            from: WipeFrom::Left,
            by_pen: false,
        },
    )]);
    let bounds = |scene: &[DrawElement]| {
        let boxes = draw_engine::render::reveal::scratch_boxes(scene.iter(), &reveal);
        boxes["a"].max_x - boxes["a"].min_x
    };
    let alone: Vec<DrawElement> = scene.iter().filter(|el| el.id != "card").cloned().collect();
    assert_close(bounds(&scene), bounds(&alone));
}

#[test]
fn what_was_dragged_out_is_remembered_of_this_board_and_of_these_pieces() {
    // Another board opened, though it hold the same things.
    let out = |engine: &mut DrawEngine, id: &str| {
        engine.set_tool(DrawTool::Select);
        engine.select(vec![id.to_owned()]);
        let from = live(engine).into_iter().find(|el| el.id == id).expect("it");
        let (x, y) = (from.x + 20.0, from.y + 25.0);
        drag(engine, (x, y), (x, 700.0));
        assert_eq!(frame_of(engine, id), None);
        (x, y)
    };
    let back = |engine: &mut DrawEngine, id: &str, to: (f64, f64)| {
        let from = live(engine).into_iter().find(|el| el.id == id).expect("it");
        engine.set_tool(DrawTool::Select);
        engine.select(vec![id.to_owned()]);
        engine.camera.y = -300.0;
        drag(engine, (from.x + 20.0, from.y + 25.0), to);
        engine.camera.y = 75.0;
        assert_eq!(frame_of(engine, id).as_deref(), Some(ONE));
    };
    let mut engine = cut();
    let was = out(&mut engine, "a");
    let same = engine.get_scene();
    engine.set_scene(Scene::new(same));
    back(&mut engine, "a", was);
    assert_eq!(key_of(&engine, "a"), Some(3.1), "what is drawn there now");

    // And the pieces forgotten since: the scene cut again has none of the old ones.
    let mut engine = cut();
    let was = out(&mut engine, "c");
    engine.select(Vec::new());
    engine.forget_pieces(ONE);
    engine.set_tool(DrawTool::Freedraw);
    engine.next_piece(false).expect("a scene");
    let drawn = draw(&mut engine, 0);
    back(&mut engine, "c", was);
    assert_eq!(key_of(&engine, "c"), key_of(&engine, &drawn));
}

#[test]
fn a_pause_longer_than_the_longest_is_played_as_the_longest() {
    let elements = [
        keyed(stroke("a", ONE), 1.0),
        waiting(keyed(stroke("b", ONE), 2.0), MAX_WAIT_MS * 3),
        frame_at(ONE, 0.0),
    ];
    let cues = scene_cues(elements.iter(), ONE);
    assert_close(cues[1].start, cues[0].end + f64::from(MAX_WAIT_MS));
}

#[test]
fn what_she_draws_before_her_first_press_is_the_first_piece_together() {
    // What is there from the start says nothing of an order she would lose.
    let mut engine = board(vec![
        entering(stroke("sky", ONE), EnterKind::None),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    let (a, b) = (draw(&mut engine, 0), draw(&mut engine, 1));
    let begun = engine.next_piece(false).expect("a scene");
    assert_eq!((begun.piece, begun.first, begun.kept), (2, true, false));
    draw(&mut engine, 2);
    assert_eq!(step_of(&engine, &a), step_of(&engine, &b));
    assert_eq!(key_of(&engine, &a), None);
}

#[test]
fn a_scene_drawn_before_today_plays_as_it_did_and_what_is_new_comes_after_it() {
    let before = vec![
        stroke("a", ONE),
        grouped(stroke("b", ONE), &["g"]),
        grouped(stroke("c", ONE), &["g"]),
        stroke("d", ONE),
        frame_at(ONE, 0.0),
    ];
    let was = starts(&before, ONE);
    let mut engine = board(before);
    let (e, f) = (draw(&mut engine, 0), draw(&mut engine, 1));
    let begun = engine.next_piece(false).expect("a scene");
    // Three entrances from before, what she drew today, and the one she asks for.
    assert_eq!((begun.piece, begun.first, begun.kept), (5, true, true));
    assert_eq!(engine.piece_facts().count, 5);
    let g = draw(&mut engine, 2);
    assert_eq!(engine.piece_facts().count, 5);
    let now = starts(&engine.get_scene(), ONE);
    for (id, start) in &was {
        assert_close(now[id], *start);
    }
    assert_eq!(
        (key_of(&engine, &e), key_of(&engine, &f)),
        (Some(4.0), Some(4.0))
    );
    assert!(now[&e] > now["d"] && now[&g] > now[&e]);
}

#[test]
fn what_someone_else_holds_of_an_animated_scene_is_left_to_them() {
    let mut engine = board(vec![
        entering(stroke("a", ONE), EnterKind::Pop),
        entering(stroke("b", ONE), EnterKind::Pop),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    held(&mut engine, &["a"]);
    engine.next_piece(false).expect("a scene");
    let drawn = draw(&mut engine, 0);
    assert_eq!(key_of(&engine, "a"), None);
    assert_eq!(key_of(&engine, "b"), Some(2.0));
    assert!(key_of(&engine, &drawn) > Some(3.0));
}

#[test]
fn a_line_drawn_beside_the_scene_she_is_cutting_is_said_to_be_in_no_piece() {
    let mut engine = paper();
    let beside = |engine: &mut DrawEngine| {
        engine.camera.y = -300.0;
        drag(engine, (300.0, 700.0), (350.0, 720.0));
        engine.camera.y = 75.0;
    };
    draw(&mut engine, 0);
    beside(&mut engine);
    assert!(!engine.piece_facts().outside, "nobody is cutting a scene");
    draw(&mut engine, 1);
    engine.next_piece(false).expect("a scene");
    beside(&mut engine);
    assert!(engine.piece_facts().outside, "the piece she asked for");
    draw(&mut engine, 1);
    assert!(!engine.piece_facts().outside);
    beside(&mut engine);
    assert!(engine.piece_facts().outside);
    // The next one in the scene, and a line rubbed out, say no more of it.
    engine.undo();
    assert!(!engine.piece_facts().outside);
    beside(&mut engine);
    draw(&mut engine, 2);
    assert!(!engine.piece_facts().outside);

    // Nor does it take the scene to be under the middle of the screen, as a small one on a
    // tablet is not: what she was cutting is what she missed.
    beside(&mut engine);
    beside(&mut engine);
    engine.camera.x = -5000.0;
    assert_eq!(engine.piece_facts().scene, None);
    assert!(engine.piece_facts().outside);
}

// ── Found by the reviewer of the pull request, 2026-12-30 ───────────────────────────

/// Four strokes round a square, piece by piece as `say` has each of them.
fn walled(say: impl Fn(usize, DrawElement) -> DrawElement) -> (DrawEngine, Vec<String>) {
    let mut engine = paper();
    let ids: Vec<String> = [
        ((100.0, 100.0), (200.0, 100.0)),
        ((200.0, 100.0), (200.0, 200.0)),
        ((200.0, 200.0), (100.0, 200.0)),
        ((100.0, 200.0), (100.0, 100.0)),
    ]
    .iter()
    .map(|&(from, to)| draws(&mut engine, from, to))
    .collect();
    let elements = live(&engine)
        .into_iter()
        .map(|el| match ids.iter().position(|id| *id == el.id) {
            Some(nth) => say(nth, el),
            None => el,
        })
        .collect();
    (board(elements), ids)
}

fn colour_in(engine: &mut DrawEngine, x: f64, y: f64) -> String {
    let at = world_to_screen(engine.camera, x, y);
    engine.bucket_fill_at(at.x, at.y).expect("four walls")
}

#[test]
fn colour_waits_for_the_line_that_is_played_last_and_not_for_the_highest_key() {
    // The second wall says 3 and is played with its group, whose first says 1.
    let (mut engine, walls) = walled(|nth, wall| match nth {
        0 => grouped(keyed(wall, 1.0), &["g"]),
        1 => grouped(keyed(wall, 3.0), &["g"]),
        _ => keyed(wall, 2.0),
    });
    assert_eq!(step_of(&engine, &walls[1]), 0);
    let colour = colour_in(&mut engine, 150.0, 150.0);
    assert_eq!(key_of(&engine, &colour), Some(2.0));
    assert_eq!(step_of(&engine, &colour), step_of(&engine, &walls[2]));
}

#[test]
fn colour_round_which_all_is_there_from_the_start_is_there_too() {
    let (mut engine, _) = walled(|_, wall| entering(keyed(wall, 2.0), EnterKind::None));
    let colour = colour_in(&mut engine, 150.0, 150.0);
    assert_eq!(enter_of(&engine, &colour).kind, Some(EnterKind::None));

    // And with one of its lines drawn, it waits for that one, whatever the others' key.
    let (mut engine, walls) = walled(|nth, wall| match nth {
        0 => keyed(wall, 2.0),
        _ => entering(keyed(wall, 3.0), EnterKind::None),
    });
    let colour = colour_in(&mut engine, 150.0, 150.0);
    assert_eq!(enter_of(&engine, &colour), enter_of(&engine, &walls[0]));
}

#[test]
fn what_is_drawn_after_a_piece_of_backdrop_alone_is_no_backdrop() {
    let mut engine = board(vec![
        stroke("a", ONE),
        entering(keyed(stroke("sky", ONE), 2.0), EnterKind::None),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    let drawn = draw(&mut engine, 4);
    let enter = enter_of(&engine, &drawn);
    assert_eq!((enter.at, enter.kind), (Some(2.0), None));
    assert_eq!(step_of(&engine, &drawn), 1);
}

#[test]
fn the_only_thing_with_a_key_keeps_it_out_of_the_scene_and_back() {
    let place = |mut element: DrawElement, x: f64| {
        element.x = x;
        element
    };
    let mut engine = board(vec![
        place(waiting(keyed(stroke("b", ONE), 2.1), 700), 300.0),
        place(stroke("a", ONE), 100.0),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    out_and_back(&mut engine, "b");
    let enter = enter_of(&engine, "b");
    assert_eq!((enter.at, enter.wait), (Some(2.1), Some(700)));
    assert!(step_of(&engine, "b") > step_of(&engine, "a"));
    // What had none still cuts nothing.
    let mut engine = board(vec![
        place(stroke("b", ONE), 300.0),
        place(stroke("a", ONE), 100.0),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    out_and_back(&mut engine, "b");
    assert_eq!(key_of(&engine, "b"), None);
}

#[test]
fn what_stands_in_for_the_only_thing_with_a_key_takes_it() {
    let mut text = text_at(300.0, 300.0, 60.0, 25.0);
    text.id = "words".into();
    text.frame_id = Some(ONE.into());
    let mut engine = board(vec![
        waiting(keyed(text, 2.1), 700),
        stroke("a", ONE),
        in_steps(frame_at(ONE, 0.0)),
    ]);
    engine.select(vec!["words".to_owned()]);
    let shape = made(&mut engine, |engine| engine.wrap_text_in_container());
    let enter = enter_of(&engine, &shape);
    assert_eq!((enter.at, enter.wait), (Some(2.1), Some(700)));
}

#[test]
fn the_order_along_its_lines_is_the_selected_pictures_alone_whatever_is_said_with_it() {
    let mut engine = cut();
    engine.select(vec!["b".into()]);
    engine.set_entrance_in_full(
        None,
        Some(EnterSpeed::Slow),
        None,
        None,
        Some(DrawOrder::Inward),
    );
    let (b, b2) = (enter_of(&engine, "b"), enter_of(&engine, "b2"));
    assert_eq!(
        (b.speed, b2.speed),
        (Some(EnterSpeed::Slow), Some(EnterSpeed::Slow))
    );
    assert_eq!((b.order, b2.order), (Some(DrawOrder::Inward), None));
    engine.undo();
    let b = enter_of(&engine, "b");
    assert_eq!((b.speed, b.order), (None, None), "one step");
}
