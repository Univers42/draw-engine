//! Playback: a scene's elements entering over time, in the order they were drawn.
//!
//! No oracle — Excalidraw has no animation. A scene is a frame; its timeline is its
//! children's entrances one after another (`scene/playback.rs`), and the engine paints the
//! scene as it looks at a moment of that timeline without writing anything to the scene.

mod common;
use common::*;
use draw_engine::*;

const FRAME: &str = "scene";

fn scene_frame() -> DrawElement {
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

fn inside(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element
}

fn entering(mut element: DrawElement, entrance: Entrance) -> DrawElement {
    element.enter = Some(entrance);
    element
}

fn stroke(id: &str, length: f64) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 10.0,
            y: 10.0,
            width: length,
            height: 0.0,
        },
    );
    element.points = Some(vec![[0.0, 0.0], [length / 2.0, 0.0], [length, 0.0]]);
    inside(element, id)
}

fn cue<'a>(cues: &'a [Cue], id: &str) -> &'a Cue {
    cues.iter()
        .find(|cue| cue.id == id)
        .unwrap_or_else(|| panic!("no cue for {id}"))
}

#[test]
fn children_enter_one_after_another_in_the_order_they_were_drawn() {
    let elements = [
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
        inside(box_at(400.0, 0.0, 100.0, 80.0), "c"),
        // Not in the scene: it has no part in the scene's timeline.
        box_at(2000.0, 0.0, 100.0, 80.0),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_eq!(
        cues.iter().map(|cue| cue.id.as_str()).collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    assert_close(cue(&cues, "a").start, 0.0);
    assert_close(cue(&cues, "a").end, SHAPE_DRAW_MS);
    assert_close(cue(&cues, "b").start, SHAPE_DRAW_MS + CUE_GAP_MS);
    assert_close(cue(&cues, "c").start, 2.0 * (SHAPE_DRAW_MS + CUE_GAP_MS));
    assert_close(cues_end(&cues), 3.0 * SHAPE_DRAW_MS + 2.0 * CUE_GAP_MS);
    assert!(cues.iter().all(|cue| cue.kind == EnterKind::Draw));
}

#[test]
fn a_stroke_takes_as_long_as_it_is_long_within_bounds() {
    let elements = [
        scene_frame(),
        stroke("dot", 4.0),
        stroke("line", 500.0),
        stroke("scribble", 40_000.0),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let ms = |id: &str| cue(&cues, id).end - cue(&cues, id).start;
    assert_close(ms("dot"), MIN_DRAW_MS);
    assert_close(ms("line"), 500.0 * DRAW_MS_PER_UNIT);
    assert_close(ms("scribble"), MAX_DRAW_MS);
}

#[test]
fn an_entrance_sets_the_kind_the_speed_and_whether_it_waits() {
    let fast = Entrance {
        speed: Some(EnterSpeed::Fast),
        ..Entrance::default()
    };
    let fade_with = Entrance {
        kind: Some(EnterKind::Fade),
        with: Some(true),
        ..Entrance::default()
    };
    let slow_pop = Entrance {
        kind: Some(EnterKind::Pop),
        speed: Some(EnterSpeed::Slow),
        ..Entrance::default()
    };
    let elements = [
        scene_frame(),
        entering(inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), fast),
        // With the previous: it starts when `a` starts, and does not delay what follows.
        entering(inside(box_at(200.0, 0.0, 100.0, 80.0), "b"), fade_with),
        entering(inside(box_at(400.0, 0.0, 100.0, 80.0), "c"), slow_pop),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let a = cue(&cues, "a");
    let b = cue(&cues, "b");
    let c = cue(&cues, "c");
    assert_close(a.end - a.start, SHAPE_DRAW_MS * FAST_FACTOR);
    assert_eq!(b.kind, EnterKind::Fade);
    assert_close(b.start, a.start);
    assert_close(b.end - b.start, FADE_MS);
    assert_eq!(c.kind, EnterKind::Pop);
    // After whichever of the two before it ends last.
    assert_close(c.start, a.end.max(b.end) + CUE_GAP_MS);
    assert_close(c.end - c.start, POP_MS * SLOW_FACTOR);
}

#[test]
fn an_element_with_no_entrance_is_there_from_the_start_and_delays_nothing() {
    let none = Entrance {
        kind: Some(EnterKind::None),
        ..Entrance::default()
    };
    let elements = [
        scene_frame(),
        entering(inside(box_at(0.0, 0.0, 100.0, 80.0), "backdrop"), none),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "a"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_close(cue(&cues, "backdrop").end, 0.0);
    assert_close(cue(&cues, "a").start, 0.0);
    assert!(
        !reveal_at(&cues, 0.0).contains_key("backdrop"),
        "fully there: nothing to reveal"
    );
}

/// A label is written, not faded: letter by letter, once its shape is drawn — a speech
/// bubble, then what is said in it. And what comes next waits for the last letter.
#[test]
fn a_label_is_written_letter_by_letter_once_its_shape_is_drawn() {
    let mut shape = inside(box_at(0.0, 0.0, 200.0, 100.0), "shape");
    let mut label = inside(text_at(20.0, 30.0, 100.0, 25.0), "label");
    label.text = Some("Hello there, traveller".into());
    shape.bound_text_id = Some("label".into());
    label.container_id = Some("shape".into());
    let elements = [
        scene_frame(),
        shape,
        label,
        inside(box_at(400.0, 0.0, 100.0, 80.0), "next"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let shape = cue(&cues, "shape");
    let label = cue(&cues, "label");
    assert_eq!(
        label.kind,
        EnterKind::Draw,
        "written, as a text on its own is"
    );
    assert_close(label.start, shape.end);
    assert_close(label.end - label.start, 22.0 * TEXT_MS_PER_CHAR);
    assert_close(cue(&cues, "next").start, label.end + CUE_GAP_MS);
}

/// With a shape that is simply there, or that fades or pops in, the label does as it does.
#[test]
fn a_label_follows_a_shape_that_is_not_drawn() {
    for (kind, wanted) in [
        (EnterKind::None, EnterKind::None),
        (EnterKind::Fade, EnterKind::Fade),
        (EnterKind::Pop, EnterKind::Pop),
    ] {
        let mut shape = entering(
            inside(box_at(0.0, 0.0, 200.0, 100.0), "shape"),
            Entrance {
                kind: Some(kind),
                ..Default::default()
            },
        );
        let mut label = inside(text_at(20.0, 30.0, 100.0, 25.0), "label");
        label.text = Some("Hi".into());
        shape.bound_text_id = Some("label".into());
        label.container_id = Some("shape".into());
        let cues = scene_cues([scene_frame(), shape, label].iter(), FRAME);
        let (shape, label) = (cue(&cues, "shape"), cue(&cues, "label"));
        assert_eq!(label.kind, wanted, "under a shape that enters by {kind:?}");
        assert_close(label.start, shape.start);
        assert_close(label.end, shape.end);
    }
}

/// The scenes in the order they are played: by the step the path gave each, then, for
/// frames nobody placed, in the order they were made — the host's `slidesFromScene`.
#[test]
fn the_scenes_are_ordered_by_their_step_on_the_path_then_as_they_were_made() {
    let frame = |id: &str, step: Option<u32>| {
        let mut frame = scene_frame();
        frame.id = id.into();
        frame.path_step = step;
        frame
    };
    let mut gone = frame("gone", Some(0));
    gone.is_deleted = true;
    let elements = [
        frame("made-first", None),
        frame("third", Some(2)),
        gone,
        frame("first", Some(0)),
        frame("made-last", None),
        frame("second", Some(1)),
    ];
    assert_eq!(
        scene_order(elements.iter()),
        ["first", "second", "third", "made-first", "made-last"]
    );
}

/// While a scene is played, the scenes after it are still blank paper — or an overview
/// would show the whole story before it is told — and the ones before it are whole. A
/// frame itself is a camera, not a drawing: no border, no name, in any scene.
#[test]
fn while_playing_later_scenes_are_blank_earlier_ones_whole_and_frames_are_not_drawn() {
    let frame = |id: &str, step: u32| {
        let mut frame = scene_frame();
        frame.id = id.into();
        frame.path_step = Some(step);
        frame
    };
    let within = |id: &str, frame: &str| {
        let mut element = box_at(0.0, 0.0, 100.0, 80.0);
        element.id = id.into();
        element.frame_id = Some(frame.into());
        element
    };
    let mut loose = box_at(0.0, 0.0, 100.0, 80.0);
    loose.id = "loose".into();
    // Made out of order: the path says one, two, three.
    let mut engine = engine_with_scene(vec![
        frame("three", 2),
        frame("one", 0),
        frame("two", 1),
        within("in-three", "three"),
        within("in-one", "one"),
        within("in-two", "two"),
        loose,
    ]);
    assert!(
        engine.playback_reveal().is_empty(),
        "nothing is hidden at rest"
    );

    // Scene two, long after everything in it has arrived.
    engine.set_playback("two", 1e9);
    let reveal = engine.playback_reveal();
    let hidden = |id: &str| reveal.get(id).is_some_and(|reveal| reveal.progress == 0.0);
    assert!(hidden("in-three"), "the scene after is blank");
    assert!(!reveal.contains_key("in-one"), "the scene before is whole");
    assert!(!reveal.contains_key("in-two"), "this one has been drawn");
    assert!(
        !reveal.contains_key("loose"),
        "what is in no scene is always there"
    );
    for id in ["one", "two", "three"] {
        assert!(hidden(id), "the frame {id} is not drawn while playing");
    }

    engine.clear_playback();
    assert!(engine.playback_reveal().is_empty(), "and all of it is back");
}

#[test]
fn reveal_at_a_moment_hides_what_has_not_begun_and_omits_what_has_arrived() {
    let elements = [
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
        inside(box_at(400.0, 0.0, 100.0, 80.0), "c"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let midway_b = cue(&cues, "b").start + SHAPE_DRAW_MS / 2.0;
    let reveal = reveal_at(&cues, midway_b);
    assert!(!reveal.contains_key("a"), "arrived: painted as it is");
    assert_close(reveal["b"].progress, 0.5);
    assert_close(reveal["c"].progress, 0.0);

    assert_eq!(reveal_at(&cues, cues_end(&cues)).len(), 0);
    assert_eq!(
        reveal_at(&cues, -50.0).len(),
        3,
        "before the start, nothing is drawn"
    );
    assert!(reveal_at(&cues, -50.0).values().all(|r| r.progress == 0.0));
}

#[test]
fn an_entrance_and_a_scene_timing_survive_the_scene_document() {
    let entrance = Entrance {
        kind: Some(EnterKind::Fade),
        speed: Some(EnterSpeed::Slow),
        with: Some(true),
        ..Entrance::default()
    };
    let mut frame = scene_frame();
    frame.scene = Some(SceneTiming {
        hold: Some(2500),
        transition: Some(SceneTransition::Cut),
        ..SceneTiming::default()
    });
    let shape = entering(inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), entrance.clone());
    let engine = engine_with_scene(vec![frame, shape]);

    // The words on the wire are the contract's (`packages/contract/src/element.ts`), so
    // they are checked as written, not through the types that wrote them.
    let json = engine.export_json();
    let document: serde_json::Value = serde_json::from_str(&json).expect("a JSON document");
    let written = |id: &str| {
        document["elements"]
            .as_array()
            .expect("elements")
            .iter()
            .find(|element| element["id"] == id)
            .expect("the element")
            .clone()
    };
    assert_eq!(
        written("a")["enter"],
        serde_json::json!({ "kind": "fade", "speed": "slow", "with": true })
    );
    assert_eq!(
        written(FRAME)["scene"],
        serde_json::json!({ "hold": 2500, "transition": "cut" })
    );

    let back = elements_from_json(&json).expect("the document it wrote");
    let a = back.iter().find(|el| el.id == "a").expect("a");
    assert_eq!(a.enter, Some(entrance));
    let frame = back.iter().find(|el| el.id == FRAME).expect("frame");
    assert_eq!(frame.scene.as_ref().and_then(|s| s.hold), Some(2500));

    // A document written before any of this has neither, and reads as it always did.
    let plain = engine_with_scene(vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 10.0, 10.0), "p"),
    ]);
    let json = plain.export_json();
    assert!(
        !json.contains("\"enter\":") && !json.contains("\"scene\":"),
        "{json}"
    );
}

#[test]
fn playback_shows_a_moment_of_a_scene_without_touching_the_scene() {
    let elements = vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let mut engine = engine_with_scene(elements);
    engine.drain_events();
    let before = engine.export_json();

    engine.set_playback(FRAME, SHAPE_DRAW_MS / 4.0);
    assert_close(engine.playback_reveal()["a"].progress, 0.25);
    assert_close(engine.playback_reveal()["b"].progress, 0.0);
    assert!(engine.take_dirty(), "a new moment is a new picture");

    // The same moment again is the same picture: nothing to redraw.
    engine.set_playback(FRAME, SHAPE_DRAW_MS / 4.0);
    assert!(!engine.take_dirty());

    engine.set_playback(FRAME, 1_000_000.0);
    // Past the end everything the scene holds is there. The frame alone stays out of the
    // picture: it is the camera's, and has no border while a scene is played.
    assert_eq!(
        engine.playback_reveal().keys().collect::<Vec<_>>(),
        [FRAME],
        "past the end, everything the scene holds is there"
    );

    engine.clear_playback();
    assert!(engine.playback_reveal().is_empty());
    assert_eq!(engine.export_json(), before, "nothing was written");
    assert!(
        engine.drain_events().scene_delta.is_none(),
        "and nothing is synced or saved: playback is a way of looking"
    );
    engine.undo();
    assert_eq!(engine.export_json(), before, "nor is it a step of undo");
}

#[test]
fn the_scene_plan_gives_each_frame_its_length_its_hold_and_its_transition() {
    let mut second = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 2000.0,
            y: 0.0,
            width: 500.0,
            height: 300.0,
        },
    );
    second.id = "second".into();
    second.scene = Some(SceneTiming {
        hold: Some(300),
        transition: Some(SceneTransition::Cut),
        ..SceneTiming::default()
    });
    let elements = vec![
        scene_frame(),
        second,
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let engine = engine_with_scene(elements);
    let plan = engine.scene_plan();
    let first = plan
        .iter()
        .find(|scene| scene.frame_id == FRAME)
        .expect("first");
    assert_close(first.draw_ms, 2.0 * SHAPE_DRAW_MS + CUE_GAP_MS);
    assert_close(first.hold_ms, DEFAULT_HOLD_MS);
    assert_eq!(first.transition, SceneTransition::Fly);

    let second = plan
        .iter()
        .find(|scene| scene.frame_id == "second")
        .expect("second");
    assert_close(second.draw_ms, 0.0);
    assert_close(second.hold_ms, 300.0);
    assert_eq!(second.transition, SceneTransition::Cut);
}

#[test]
fn an_entrance_is_set_on_the_selection_as_one_step_and_a_default_is_not_stored() {
    let elements = vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let mut engine = engine_with_scene(elements);
    engine.select(vec!["a".into(), "b".into()]);
    engine.drain_events();

    engine.set_entrance(Some(EnterKind::Pop), Some(EnterSpeed::Fast), None);
    let enter = |engine: &DrawEngine, id: &str| {
        engine
            .get_scene()
            .into_iter()
            .find(|el| el.id == id)
            .expect("element")
            .enter
    };
    assert_eq!(
        enter(&engine, "a"),
        Some(Entrance {
            kind: Some(EnterKind::Pop),
            speed: Some(EnterSpeed::Fast),
            ..Entrance::default()
        })
    );
    assert_eq!(enter(&engine, "b"), enter(&engine, "a"));
    let delta = engine
        .drain_events()
        .scene_delta
        .expect("it syncs like any edit");
    assert_eq!(delta.updated.len(), 2);

    let style = engine.selection_style();
    let facts = style.enter.expect("something that can enter is selected");
    assert_eq!(facts.kind, Some(EnterKind::Pop));
    assert_eq!(facts.speed, Some(EnterSpeed::Fast));
    assert_eq!(facts.with, Some(false));

    // Back to how an element enters with nothing said: only the kind someone chose is kept.
    engine.set_entrance(Some(EnterKind::Draw), Some(EnterSpeed::Normal), Some(false));
    assert_eq!(
        serde_json::to_string(&enter(&engine, "a")).unwrap(),
        r#"{"kind":"draw"}"#
    );

    engine.undo();
    assert_eq!(
        enter(&engine, "a").and_then(|e| e.kind),
        Some(EnterKind::Pop)
    );
    engine.undo();
    assert_eq!(enter(&engine, "a"), None, "each change is one step back");
}

#[test]
fn after_and_normal_are_what_nothing_said_means_and_are_not_stored() {
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
    ]);
    engine.select(vec!["a".into()]);
    let stored = |engine: &DrawEngine| {
        let element = engine.get_scene().into_iter().find(|el| el.id == "a");
        serde_json::to_string(&element.expect("a").enter).unwrap()
    };
    // The panel's own buttons, one after another: Pop, With, After, Slow, Normal.
    engine.set_entrance(Some(EnterKind::Pop), None, None);
    engine.set_entrance(None, None, Some(true));
    assert_eq!(stored(&engine), r#"{"kind":"pop","with":true}"#);
    engine.set_entrance(None, None, Some(false));
    assert_eq!(stored(&engine), r#"{"kind":"pop"}"#);
    engine.set_entrance(None, Some(EnterSpeed::Slow), None);
    assert_eq!(stored(&engine), r#"{"kind":"pop","speed":"slow"}"#);
    engine.set_entrance(None, Some(EnterSpeed::Normal), None);
    assert_eq!(stored(&engine), r#"{"kind":"pop"}"#);
    let facts = engine.selection_style().enter.expect("facts");
    assert_eq!(
        (facts.speed, facts.with),
        (Some(EnterSpeed::Normal), Some(false)),
        "and the rows read as they were set"
    );
}

#[test]
fn a_mixed_selection_reads_as_mixed_and_a_frame_reads_as_a_scene() {
    let elements = vec![
        scene_frame(),
        entering(
            inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
            Entrance {
                kind: Some(EnterKind::Fade),
                ..Entrance::default()
            },
        ),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let mut engine = engine_with_scene(elements);

    engine.select(vec!["a".into(), "b".into()]);
    let facts = engine.selection_style().enter.expect("two shapes");
    assert_eq!(facts.kind, None, "fade and draw: nothing is true of both");
    assert_eq!(facts.speed, Some(EnterSpeed::Normal));
    assert!(engine.selection_style().scene.is_none());

    engine.select(vec![FRAME.into()]);
    let style = engine.selection_style();
    assert!(
        style.enter.is_none(),
        "a scene does not enter; its children do"
    );
    let scene = style.scene.expect("a frame is a scene");
    assert_eq!(scene.hold, Some(DEFAULT_HOLD_MS as u32));
    assert_eq!(scene.transition, Some(SceneTransition::Fly));

    engine.set_scene_timing(Some(4000), Some(SceneTransition::Fade));
    let scene = engine.selection_style().scene.expect("still a scene");
    assert_eq!(scene.hold, Some(4000));
    assert_eq!(scene.transition, Some(SceneTransition::Fade));
    engine.undo();
    assert_eq!(
        engine.selection_style().scene.and_then(|s| s.hold),
        Some(DEFAULT_HOLD_MS as u32)
    );
}

/// A stroke of `length` in the group `group`.
fn grouped(id: &str, length: f64, group: &str) -> DrawElement {
    let mut element = stroke(id, length);
    element.group_ids = vec![group.into()];
    element
}

/// A drawing is many strokes, and it arrives as one thing. Measured on the series this is
/// modelled on (`docs/reference/playback.md` › "The pace"): a figure of twenty strokes is on
/// the page in half a second, and traced one stroke at a time it took six. So a group is
/// one entrance: its strokes in their order, end to end with no pause, the whole of it in
/// `GROUP_DRAW_MS` — and what comes next waits for the group, not for a stroke.
#[test]
fn a_group_is_drawn_as_one_thing_in_one_short_entrance() {
    let elements = [
        scene_frame(),
        grouped("a", 400.0, "figure"),
        grouped("b", 1200.0, "figure"),
        grouped("c", 800.0, "figure"),
        inside(box_at(400.0, 0.0, 100.0, 80.0), "next"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let (a, b, c) = (cue(&cues, "a"), cue(&cues, "b"), cue(&cues, "c"));
    assert_close(a.start, 0.0);
    assert_close(b.start, a.end);
    assert_close(c.start, b.end);
    assert_close(c.end - a.start, GROUP_DRAW_MS);
    // Each has the share of it its own length is of the whole: the pen moves at one speed.
    assert_close((b.end - b.start) / (a.end - a.start), 3.0);
    assert_close((c.end - c.start) / (a.end - a.start), 2.0);
    assert!([a, b, c].iter().all(|cue| cue.kind == EnterKind::Draw));
    assert_close(cue(&cues, "next").start, c.end + CUE_GAP_MS);

    // One by one, the same three take far longer: that is what a group is for.
    let alone = [
        scene_frame(),
        stroke("a", 400.0),
        stroke("b", 1200.0),
        stroke("c", 800.0),
    ];
    let one_by_one = cues_end(&scene_cues(alone.iter(), FRAME));
    assert!(
        one_by_one > GROUP_DRAW_MS * 2.0,
        "one by one they take {one_by_one} ms"
    );
}

#[test]
fn a_group_is_never_slower_than_its_strokes_one_after_another() {
    // Two dots: together they are quicker than a group's whole entrance would be.
    let elements = [
        scene_frame(),
        grouped("a", 10.0, "eyes"),
        grouped("b", 10.0, "eyes"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_close(cues_end(&cues), MIN_DRAW_MS * 2.0);
    const { assert!(MIN_DRAW_MS * 2.0 < GROUP_DRAW_MS) };
}

#[test]
fn a_group_takes_its_speed_and_its_kind_from_its_first_member() {
    let fast = Entrance {
        speed: Some(EnterSpeed::Fast),
        ..Default::default()
    };
    let elements = [
        scene_frame(),
        entering(grouped("a", 900.0, "figure"), fast),
        grouped("b", 900.0, "figure"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_close(cues_end(&cues), GROUP_DRAW_MS * FAST_FACTOR);

    // A group that fades, fades as one: every member over the same moment.
    let fade = Entrance {
        kind: Some(EnterKind::Fade),
        ..Default::default()
    };
    let elements = [
        scene_frame(),
        entering(grouped("a", 900.0, "figure"), fade),
        grouped("b", 900.0, "figure"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let (a, b) = (cue(&cues, "a"), cue(&cues, "b"));
    assert_eq!((a.kind, b.kind), (EnterKind::Fade, EnterKind::Fade));
    assert_close(b.start, a.start);
    assert_close(b.end, a.end);
    assert_close(a.end - a.start, FADE_MS);
}

#[test]
fn two_groups_are_two_entrances_and_a_bubble_is_written_inside_its_own() {
    let mut bubble = inside(ellipse_at(0.0, 0.0, 200.0, 100.0), "bubble");
    bubble.group_ids = vec!["speech".into()];
    bubble.bound_text_id = Some("words".into());
    let mut words = inside(text_at(20.0, 30.0, 100.0, 25.0), "words");
    words.text = Some("Bonjour!".into());
    words.container_id = Some("bubble".into());
    words.group_ids = vec!["speech".into()];
    let mut tail = grouped("tail", 60.0, "speech");
    tail.id = "tail".into();
    let elements = [
        scene_frame(),
        grouped("a", 900.0, "figure"),
        grouped("b", 900.0, "figure"),
        tail,
        bubble,
        words,
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let (b, tail, bubble, words) = (
        cue(&cues, "b"),
        cue(&cues, "tail"),
        cue(&cues, "bubble"),
        cue(&cues, "words"),
    );
    assert_close(tail.start, b.end + CUE_GAP_MS);
    assert_close(bubble.start, tail.end);
    // The words are written once the bubble is drawn, and inside the group's own time.
    assert_eq!(words.kind, EnterKind::Draw);
    assert_close(words.start, bubble.end);
    assert!(words.end - tail.start <= GROUP_DRAW_MS + 1e-9);
}

// More than one way to arrive: the four entrances that move a thing into its place
// (`docs/reference/playback.md`). Whole and opaque, as a faded or popped thing is.

fn entering_by(kind: EnterKind) -> Entrance {
    Entrance {
        kind: Some(kind),
        ..Entrance::default()
    }
}

#[test]
fn a_thing_that_builds_drops_slides_or_grows_takes_its_own_time() {
    for (kind, ms) in [
        (EnterKind::Build, 420.0),
        (EnterKind::Drop, 520.0),
        (EnterKind::Slide, 420.0),
        (EnterKind::Grow, 420.0),
    ] {
        // A stroke of any length: it is moved into place, not traced.
        for element in [
            inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
            stroke("a", 5000.0),
        ] {
            let elements = [
                scene_frame(),
                entering(element.clone(), entering_by(kind)),
                inside(box_at(200.0, 0.0, 100.0, 80.0), "next"),
            ];
            let cues = scene_cues(elements.iter(), FRAME);
            let a = cue(&cues, "a");
            assert_eq!(a.kind, kind);
            assert_close_msg(a.start, 0.0, format!("{kind:?}"));
            assert_close_msg(a.end, ms, format!("{kind:?}"));
            assert_close_msg(
                cue(&cues, "next").start,
                ms + CUE_GAP_MS,
                format!("{kind:?}"),
            );

            for (speed, factor) in [
                (EnterSpeed::Slow, SLOW_FACTOR),
                (EnterSpeed::Fast, FAST_FACTOR),
            ] {
                let paced = Entrance {
                    kind: Some(kind),
                    speed: Some(speed),
                    ..Entrance::default()
                };
                let elements = [scene_frame(), entering(element.clone(), paced)];
                let cues = scene_cues(elements.iter(), FRAME);
                assert_close_msg(cues_end(&cues), ms * factor, format!("{kind:?} {speed:?}"));
            }
        }
    }
    assert_close(BUILD_MS, 420.0);
    assert_close(DROP_MS, 520.0);
    assert_close(SLIDE_MS, 420.0);
    assert_close(GROW_MS, 420.0);
    assert_close(GROUP_BUILD_MS, 1100.0);
}

/// "Build the pyramid, piece by piece": a group that builds goes member by member, in
/// the author's order — the bottom course first — each with an equal share, the whole of
/// it in `GROUP_BUILD_MS`. The same for one that drops.
#[test]
fn a_group_that_builds_goes_member_by_member_within_the_groups_time() {
    for kind in [EnterKind::Build, EnterKind::Drop] {
        // Courses of very different lengths: a piece is moved, so its length says nothing.
        let elements = [
            scene_frame(),
            entering(grouped("base", 900.0, "pyramid"), entering_by(kind)),
            grouped("second", 600.0, "pyramid"),
            grouped("third", 300.0, "pyramid"),
            grouped("cap", 20.0, "pyramid"),
            inside(box_at(400.0, 0.0, 100.0, 80.0), "next"),
        ];
        let cues = scene_cues(elements.iter(), FRAME);
        let order = ["base", "second", "third", "cap"];
        let share = GROUP_BUILD_MS / 4.0;
        let mut clock = 0.0;
        for id in order {
            let piece = cue(&cues, id);
            assert_eq!(piece.kind, kind);
            assert_close_msg(piece.start, clock, format!("{kind:?} {id}"));
            assert_close_msg(piece.end - piece.start, share, format!("{kind:?} {id}"));
            clock = piece.end;
        }
        assert_close(clock, GROUP_BUILD_MS);
        assert_close(cue(&cues, "next").start, GROUP_BUILD_MS + CUE_GAP_MS);

        // Part-way: the bottom course is in place while the top one has not begun.
        let reveal = reveal_at(&cues, share * 1.5);
        assert!(
            !reveal.contains_key("base"),
            "the bottom course has arrived"
        );
        assert_close(reveal["second"].progress, 0.5);
        assert_eq!(reveal["second"].kind, kind);
        assert_close(reveal["cap"].progress, 0.0);

        // Its speed is the first member's, as a drawn group's is.
        let slow = Entrance {
            kind: Some(kind),
            speed: Some(EnterSpeed::Slow),
            ..Entrance::default()
        };
        let elements = [
            scene_frame(),
            entering(grouped("base", 900.0, "pyramid"), slow),
            grouped("second", 600.0, "pyramid"),
            grouped("third", 300.0, "pyramid"),
            grouped("cap", 20.0, "pyramid"),
        ];
        assert_close(
            cues_end(&scene_cues(elements.iter(), FRAME)),
            GROUP_BUILD_MS * SLOW_FACTOR,
        );
    }
}

#[test]
fn a_group_that_builds_is_never_slower_than_its_pieces_one_by_one() {
    for (kind, each) in [(EnterKind::Build, BUILD_MS), (EnterKind::Drop, DROP_MS)] {
        // Two pieces: one after the other they are quicker than the group's whole time.
        let elements = [
            scene_frame(),
            entering(grouped("a", 900.0, "wall"), entering_by(kind)),
            grouped("b", 900.0, "wall"),
        ];
        let cues = scene_cues(elements.iter(), FRAME);
        assert_close(cue(&cues, "a").end, each);
        assert_close(cue(&cues, "b").start, each);
        assert_close(cues_end(&cues), each * 2.0);
    }
    const { assert!(DROP_MS * 2.0 < GROUP_BUILD_MS) };
    // And many pieces are still up in the group's time, where one by one they took far longer.
    const { assert!(BUILD_MS * 6.0 > GROUP_BUILD_MS * 2.0) };
}

/// A group that slides or grows does so as one, every member over the same moment, as a
/// group that fades does.
#[test]
fn a_group_that_slides_or_grows_goes_together() {
    for (kind, ms) in [(EnterKind::Slide, SLIDE_MS), (EnterKind::Grow, GROW_MS)] {
        let elements = [
            scene_frame(),
            entering(grouped("a", 900.0, "cart"), entering_by(kind)),
            grouped("b", 300.0, "cart"),
            grouped("c", 20.0, "cart"),
            inside(box_at(400.0, 0.0, 100.0, 80.0), "next"),
        ];
        let cues = scene_cues(elements.iter(), FRAME);
        for id in ["a", "b", "c"] {
            let member = cue(&cues, id);
            assert_eq!(member.kind, kind);
            assert_close_msg(member.start, 0.0, format!("{kind:?} {id}"));
            assert_close_msg(member.end, ms, format!("{kind:?} {id}"));
        }
        assert_close(cue(&cues, "next").start, ms + CUE_GAP_MS);
    }
}

/// A label is on its piece: it rises, falls, slides or grows with it, over the same
/// moment — it is not written afterwards, as it is on a shape that is drawn.
#[test]
fn a_label_moves_into_place_with_its_shape() {
    for kind in [
        EnterKind::Build,
        EnterKind::Drop,
        EnterKind::Slide,
        EnterKind::Grow,
    ] {
        let mut stone = entering(
            inside(box_at(0.0, 0.0, 200.0, 100.0), "stone"),
            entering_by(kind),
        );
        stone.group_ids = vec!["wall".into()];
        let mut words = inside(text_at(20.0, 30.0, 100.0, 25.0), "words");
        words.text = Some("Giza".into());
        words.group_ids = vec!["wall".into()];
        stone.bound_text_id = Some("words".into());
        words.container_id = Some("stone".into());
        let elements = [scene_frame(), stone, words, grouped("top", 100.0, "wall")];
        let cues = scene_cues(elements.iter(), FRAME);
        let (stone, words) = (cue(&cues, "stone"), cue(&cues, "words"));
        assert_eq!(words.kind, kind);
        assert_close_msg(words.start, stone.start, format!("{kind:?}"));
        assert_close_msg(words.end, stone.end, format!("{kind:?}"));
        // The label is no piece of its own: two pieces, not three.
        let top = cue(&cues, "top");
        if matches!(kind, EnterKind::Build | EnterKind::Drop) {
            assert_close_msg(top.start, stone.end, format!("{kind:?}"));
            assert_close_msg(
                top.end - top.start,
                stone.end - stone.start,
                format!("{kind:?}"),
            );
        } else {
            assert_close_msg(top.start, stone.start, format!("{kind:?}"));
        }
    }
}

#[test]
fn the_new_entrances_are_written_by_their_names_and_set_like_the_others() {
    let words: Vec<String> = [
        EnterKind::Build,
        EnterKind::Drop,
        EnterKind::Slide,
        EnterKind::Grow,
    ]
    .iter()
    .map(|kind| {
        serde_json::to_value(kind)
            .expect("a word")
            .as_str()
            .expect("a word")
            .to_owned()
    })
    .collect();
    assert_eq!(words, ["build", "drop", "slide", "grow"]);
    let read: EnterKind = serde_json::from_str("\"build\"").expect("the contract's word");
    assert_eq!(read, EnterKind::Build);

    let mut engine = engine_with_scene(vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
    ]);
    engine.select(vec!["a".into()]);
    engine.set_entrance(Some(EnterKind::Drop), None, None);
    assert_eq!(
        engine.selection_style().enter.expect("a shape").kind,
        Some(EnterKind::Drop)
    );
    let document: serde_json::Value =
        serde_json::from_str(&engine.export_json()).expect("a JSON document");
    assert_eq!(
        document["elements"][1]["enter"],
        serde_json::json!({ "kind": "drop" })
    );
    assert_close(engine.scene_plan()[0].draw_ms, DROP_MS);
}

// Scratch: a thing whole from the first moment and covered, uncovered by a scribble
// (`docs/reference/playback.md` › "Scratched out"). What is uncovered at a moment is
// `render/reveal.rs` › `scratch_marks`, in `ci_reveal.rs`.

#[test]
fn a_scratched_thing_takes_700_ms_whatever_it_is() {
    assert_close(SCRATCH_MS, 700.0);
    // A stroke of any length and a text of any: it is uncovered, not traced.
    let mut words = text_at(0.0, 0.0, 300.0, 40.0);
    words.text = Some("a very long line of words indeed".into());
    for element in [
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        stroke("a", 5000.0),
        inside(words, "a"),
    ] {
        let elements = [
            scene_frame(),
            entering(element.clone(), entering_by(EnterKind::Scratch)),
            inside(box_at(200.0, 0.0, 100.0, 80.0), "next"),
        ];
        let cues = scene_cues(elements.iter(), FRAME);
        let a = cue(&cues, "a");
        assert_eq!(a.kind, EnterKind::Scratch);
        assert_close(a.start, 0.0);
        assert_close(a.end, 700.0);
        assert_close(cue(&cues, "next").start, 700.0 + CUE_GAP_MS);
        // Part-way it is part-way, and it is a scratch that is under way.
        let reveal = reveal_at(&cues, 350.0);
        assert_close(reveal["a"].progress, 0.5);
        assert_eq!(reveal["a"].kind, EnterKind::Scratch);

        for (speed, factor) in [
            (EnterSpeed::Slow, SLOW_FACTOR),
            (EnterSpeed::Fast, FAST_FACTOR),
        ] {
            let paced = Entrance {
                kind: Some(EnterKind::Scratch),
                speed: Some(speed),
                ..Entrance::default()
            };
            let elements = [scene_frame(), entering(element.clone(), paced)];
            assert_close(
                cues_end(&scene_cues(elements.iter(), FRAME)),
                700.0 * factor,
            );
        }
    }
}

/// A group that is scratched out is uncovered as one: every member, and a label on one,
/// over the same moment — as a group that slides or grows goes together.
#[test]
fn a_group_is_scratched_out_as_one() {
    let mut sign = grouped("b", 300.0, "card");
    sign.kind = DrawElementType::Rectangle;
    sign.points = None;
    let mut words = text_at(0.0, 0.0, 80.0, 20.0);
    words.text = Some("Hello".into());
    words.container_id = Some("b".into());
    let elements = [
        scene_frame(),
        entering(grouped("a", 900.0, "card"), entering_by(EnterKind::Scratch)),
        sign,
        inside(words, "words"),
        grouped("c", 20.0, "card"),
        inside(box_at(400.0, 0.0, 100.0, 80.0), "next"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    for id in ["a", "b", "words", "c"] {
        let member = cue(&cues, id);
        assert_eq!(member.kind, EnterKind::Scratch, "{id}");
        assert_close_msg(member.start, 0.0, id);
        assert_close_msg(member.end, SCRATCH_MS, id);
    }
    assert_close(cue(&cues, "next").start, SCRATCH_MS + CUE_GAP_MS);
}

/// The word on the wire, and through a scene document and back.
#[test]
fn scratch_is_written_as_the_contract_says() {
    assert_eq!(
        serde_json::to_value(EnterKind::Scratch).expect("a word"),
        serde_json::json!("scratch")
    );
    let scene = vec![
        scene_frame(),
        entering(
            inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
            entering_by(EnterKind::Scratch),
        ),
    ];
    let mut engine = engine_with_scene(scene);
    let json = engine.export_json();
    let document: serde_json::Value = serde_json::from_str(&json).expect("a JSON document");
    assert_eq!(
        document["elements"][1]["enter"],
        serde_json::json!({ "kind": "scratch" })
    );
    let back = elements_from_json(&json).expect("the document it wrote");
    assert_eq!(
        back.iter().find(|el| el.id == "a").expect("a").enter,
        Some(entering_by(EnterKind::Scratch))
    );
    // And the panel's row sets it, as it sets any other.
    engine.select(vec!["a".into()]);
    engine.set_entrance(Some(EnterKind::Draw), None, None);
    engine.set_entrance(Some(EnterKind::Scratch), None, None);
    assert_eq!(
        engine.selection_style().enter.expect("a shape").kind,
        Some(EnterKind::Scratch)
    );
}

/// A box of the scene that is moved across it once: `at` after it arrived, over `over`.
fn walking(id: &str, x: f64, at: f64, over: f64) -> DrawElement {
    let mut element = inside(box_at(x, 0.0, 100.0, 80.0), id);
    element.acts = Some(vec![draw_engine::scene::rig::Act {
        over: Some(over),
        dx: Some(300.0),
        ..draw_engine::scene::rig::Act::new(at)
    }]);
    element
}

fn planned(elements: Vec<DrawElement>) -> ScenePlan {
    engine_with_scene(elements)
        .scene_plan()
        .into_iter()
        .find(|scene| scene.frame_id == FRAME)
        .expect("the scene")
}

#[test]
fn a_scene_is_not_over_before_what_happens_once_in_it_has_happened() {
    use draw_engine::scene::rig::ACTED_HOLD_MS;
    let drawn = 2.0 * SHAPE_DRAW_MS + CUE_GAP_MS;
    // The last thing drawn sets off a second after it arrived and takes two to get
    // there. The scene was told nothing of how long to stay, and 1.2 s is the hold of a
    // scene told nothing: the camera left with the box a tenth of the way across. It is
    // held until the box is there, and a moment more to see it stand.
    let plan = planned(vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        walking("b", 200.0, 1000.0, 2000.0),
    ]);
    assert_close(plan.draw_ms, drawn);
    assert_close(plan.hold_ms, 3000.0 + ACTED_HOLD_MS);

    // An act counts from when its own thing arrived: the first box is there one shape
    // sooner, so the same act on it is done that much sooner.
    let plan = planned(vec![
        scene_frame(),
        walking("a", 0.0, 1000.0, 2000.0),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ]);
    assert_close(plan.draw_ms, drawn);
    assert_close(plan.hold_ms, SHAPE_DRAW_MS + 3000.0 + ACTED_HOLD_MS - drawn);

    // What is done while the scene is still being drawn, or well inside its hold, changes
    // nothing: the hold is the scene's own.
    let plan = planned(vec![
        scene_frame(),
        walking("a", 0.0, 0.0, 400.0),
        walking("b", 200.0, 100.0, 300.0),
    ]);
    assert_close(plan.hold_ms, DEFAULT_HOLD_MS);
}

#[test]
fn a_hold_that_was_said_is_kept_when_it_is_long_enough_and_nothing_else_makes_a_scene_longer() {
    use draw_engine::scene::rig::ACTED_HOLD_MS;
    let held = |hold: u32, mut walker: DrawElement, change: fn(&mut DrawElement)| {
        let mut frame = scene_frame();
        frame.scene = Some(SceneTiming {
            hold: Some(hold),
            ..SceneTiming::default()
        });
        change(&mut walker);
        planned(vec![frame, walker]).hold_ms
    };
    // Said longer than the walk: as said.
    assert_close(
        held(10_000, walking("a", 0.0, 1000.0, 2000.0), |_| {}),
        10_000.0,
    );
    // Said shorter: until the walk is done.
    assert_close(
        held(200, walking("a", 0.0, 1000.0, 2000.0), |_| {}),
        3000.0 + ACTED_HOLD_MS,
    );
    // What a thing does again and again is never done: the hold is the scene's.
    assert_close(
        held(200, walking("a", 0.0, 1000.0, 2000.0), |walker| {
            walker.acts_every = Some(4000.0);
        }),
        200.0,
    );
    // A thing somebody deleted does nothing.
    assert_close(
        held(200, walking("a", 0.0, 1000.0, 2000.0), |walker| {
            walker.is_deleted = true;
        }),
        200.0,
    );
    // And a scene in which nothing happens once is as long as it was told, however
    // short: a flipbook's cel is an eighth of a second.
    assert_close(
        held(125, inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), |_| {}),
        125.0,
    );
}

/// A smooth scene is laid on its own clock: each stretch is added to the end of the one
/// before, as it was before a scene could have a rhythm — the same sums in the same
/// order, so a board made before then plays what it played **to the last bit of a
/// double**. A whole story is held to that in the browser
/// (`e2e/stories/worldTour.spec.ts`); this is the smallest scene that shows it.
///
/// The strokes run along one axis, so their lengths are exact and nothing here depends
/// on how a platform rounds a square root.
#[test]
fn a_smooth_scene_is_laid_end_to_end_on_its_own_clock_to_the_last_bit() {
    const LENGTHS: [f64; 3] = [506.0, 352.0, 824.0];
    let grouped = |id: &str, length: f64| {
        let mut element = stroke(id, length);
        element.group_ids = vec!["drawing".into()];
        element
    };
    let elements = [
        scene_frame(),
        stroke("first", 410.0),
        grouped("a", LENGTHS[0]),
        grouped("b", LENGTHS[1]),
        grouped("c", LENGTHS[2]),
    ];
    let cues = scene_cues(elements.iter(), FRAME);

    // The group's turn, what each member would take by itself, and the one short
    // entrance the group has for all of it.
    let turn = 410.0 * DRAW_MS_PER_UNIT + CUE_GAP_MS;
    let each = LENGTHS.map(|length| length * DRAW_MS_PER_UNIT);
    let scale = GROUP_DRAW_MS / each.iter().sum::<f64>();
    let mut clock = turn;
    let ends = each.map(|ms| {
        clock += ms * scale;
        clock
    });
    let bits = |values: [f64; 3]| values.map(f64::to_bits);
    assert_eq!(
        bits(ends),
        bits([
            471.374_554_102_259_25,
            565.548_156_956_004_8,
            786.000_000_000_000_1
        ]),
        "one after another on the scene's clock: {ends:?}"
    );
    assert_eq!(
        bits(["a", "b", "c"].map(|id| cue(&cues, id).end)),
        bits(ends),
        "each ends where the sum on the scene's clock ends"
    );
    assert_eq!(cue(&cues, "a").start.to_bits(), turn.to_bits());
    assert_eq!(cue(&cues, "b").start.to_bits(), ends[0].to_bits());
    assert_eq!(cue(&cues, "c").start.to_bits(), ends[1].to_bits());
    assert_eq!(
        cues_end(&cues).to_bits(),
        ends[2].to_bits(),
        "the scene's drawing is as long as its last stretch ends"
    );
    // And this can tell: the same moments laid from nought and moved to the turn
    // afterwards — or the turn plus the whole entrance — are other doubles.
    assert_ne!(ends[2].to_bits(), (turn + GROUP_DRAW_MS).to_bits());
    let mut from_nought = 0.0;
    let moved = each.map(|ms| {
        from_nought += ms * scale;
        turn + from_nought
    });
    assert_ne!(bits(moved), bits(ends));
}

// ---------------------------------------------------------------------------
// A long film: what is worked out for a picture (`engine/seen.rs`).
//
// Below, `every_motion` is the answer with nothing left out, worked out here from the pure
// functions; `picture` is what of an answer can be seen. So "the same picture" is value for
// value: the same things, at the same matrices, cut at the same edges.
// ---------------------------------------------------------------------------

use draw_engine::render::bounds::intersects_viewport_shown;
use draw_engine::render::reveal::travels;
use draw_engine::render::scroll::{
    kept_key, layer_key, live_span, motion_cull, KeptPart, MOTION_AHEAD,
};
use draw_engine::scene::frame::{frame_clip_bounds, needs_frame_clip};
use draw_engine::scene::motion::{scene_motion_arriving, Motion, MotionKind, Moved};
use draw_engine::scene::rig::Joint;
use std::collections::HashMap;

const SCENES: usize = 34;
/// How far one scene of the film is from the next: twice as wide as it is.
const APART: f64 = 2000.0;

/// `element` in the scene `frame`, there from its first moment.
fn held(mut element: DrawElement, id: &str, frame: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(frame.into());
    element.enter = Some(Entrance {
        kind: Some(EnterKind::None),
        ..Entrance::default()
    });
    element
}

fn bobbing(mut element: DrawElement) -> DrawElement {
    element.motion = Some(vec![Motion::new(MotionKind::Bob)]);
    element
}

fn pinned_to(mut element: DrawElement, to: &str) -> DrawElement {
    element.joint = Some(Joint {
        to: Some(to.into()),
        ..Joint::at(5.0, 5.0)
    });
    element
}

fn film_frame(index: usize) -> DrawElement {
    let mut frame = scene_frame();
    frame.id = format!("s{index}");
    frame.x = index as f64 * APART;
    frame.path_step = Some(index as u32);
    frame
}

/// Scenes side by side, far apart, each with a body that bobs, an arm pinned to it, a
/// walker an act takes far to the right, and a tree that does nothing.
fn long_film(scenes: usize) -> Vec<DrawElement> {
    (0..scenes)
        .flat_map(|index| {
            let frame = format!("s{index}");
            let x = index as f64 * APART;
            let mut walker = held(
                box_at(x + 600.0, 300.0, 50.0, 90.0),
                &format!("walker{index}"),
                &frame,
            );
            walker.acts = Some(vec![Act {
                over: Some(4000.0),
                dx: Some(APART * 1.2),
                ..Act::new(200.0)
            }]);
            [
                film_frame(index),
                held(
                    box_at(x + 60.0, 400.0, 60.0, 80.0),
                    &format!("tree{index}"),
                    &frame,
                ),
                bobbing(held(
                    box_at(x + 200.0, 200.0, 100.0, 200.0),
                    &format!("body{index}"),
                    &frame,
                )),
                pinned_to(
                    held(
                        box_at(x + 290.0, 220.0, 120.0, 20.0),
                        &format!("arm{index}"),
                        &frame,
                    ),
                    &format!("body{index}"),
                ),
                walker,
            ]
        })
        .collect()
}

/// An engine with a window the shape of a scene.
fn film_engine(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = engine_with_scene(elements);
    engine.set_viewport(1000.0, 600.0, 1.0);
    engine
}

/// The camera that shows the world from (`x`, `y`), `width` of it across the window.
fn camera_on(x: f64, y: f64, width: f64) -> Camera {
    let scale = 1000.0 / width;
    Camera {
        x: -x * scale,
        y: -y * scale,
        scale,
    }
}

fn look_at_scene(engine: &mut DrawEngine, index: usize) {
    engine.set_camera(camera_on(index as f64 * APART, 0.0, 1000.0));
}

/// What everything of every scene told is doing, with nothing left out: `frame` played for
/// `t` ms, `show` after the film began.
fn every_motion(engine: &DrawEngine, frame: &str, t: f64, show: f64) -> HashMap<String, Moved> {
    let scene = engine.get_scene();
    let order = scene_order(scene.iter());
    let at = order.iter().position(|id| *id == frame).expect("a scene");
    let told = &order[..=at];
    let ends: HashMap<String, f64> = scene_cues(scene.iter(), frame)
        .into_iter()
        .map(|cue| (cue.id, cue.end))
        .collect();
    let reveal = engine.playback_reveal();
    let of_told = |element: &DrawElement| {
        let own = element.frame_id.as_deref();
        own.is_some_and(|own| told.contains(&own))
    };
    scene_motion_arriving(
        scene.iter(),
        |element| {
            if !of_told(element) || reveal.contains_key(&element.id) {
                return None;
            }
            let end = ends.get(&element.id);
            Some(end.map_or(f64::INFINITY, |end| (t - end).max(0.0)))
        },
        |element| {
            of_told(element)
                && reveal
                    .get(&element.id)
                    .is_some_and(|reveal| reveal.progress > 0.0)
        },
        show,
    )
}

/// One thing in a picture: its id, what the show does to it, and the edge it is cut at.
type Painted = (String, Option<Moved>, Option<[f64; 4]>);

fn edges(bounds: &WorldBounds) -> [f64; 4] {
    [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
}

/// What of `motion` a window onto `visible` shows: everything not still to come that is on
/// screen where it is shown, less what its own frame cuts away to nothing.
fn picture(
    engine: &DrawEngine,
    motion: &HashMap<String, Moved>,
    visible: &WorldBounds,
) -> Vec<Painted> {
    let scene = engine.get_scene();
    let by_id: HashMap<&str, &DrawElement> = scene.iter().map(|el| (el.id.as_str(), el)).collect();
    scene
        .iter()
        .filter(|el| !el.is_deleted && !is_frame(el))
        .filter_map(|el| {
            let reveal = engine.playback_reveal().get(&el.id);
            if reveal.is_some_and(|reveal| reveal.progress <= 0.0) {
                return None;
            }
            let moved = motion.get(&el.id);
            if !intersects_viewport_shown(el, moved, visible) {
                return None;
            }
            let owner = el
                .container_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied())
                .unwrap_or(el);
            let frame = by_id.get(owner.frame_id.as_deref()?)?;
            let cut = moved.is_some()
                || reveal.is_some_and(|reveal| travels(reveal.kind))
                || needs_frame_clip(owner, frame);
            let clip = cut.then(|| edges(&frame_clip_bounds(frame)));
            seen_through(clip, visible).then(|| (el.id.clone(), moved.cloned(), clip))
        })
        .collect()
}

/// Whether anything inside `clip` is in the window.
fn seen_through(clip: Option<[f64; 4]>, visible: &WorldBounds) -> bool {
    clip.is_none_or(|[left, top, right, bottom]| {
        left < visible.max_x
            && right > visible.min_x
            && top < visible.max_y
            && bottom > visible.min_y
    })
}

/// What the engine hands the painter now, read the same way.
fn painted(engine: &DrawEngine) -> (Vec<Painted>, WorldBounds) {
    let view = engine.paint_view();
    let window = visible_world_rect(view.camera, view.width, view.height);
    let visible = if view.in_motion {
        motion_cull(window, MOTION_AHEAD)
    } else {
        window
    };
    let shown = view
        .elements
        .iter()
        .filter(|el| !is_frame(el))
        .filter(|el| view.reveal.get(&el.id).is_none_or(|r| r.progress > 0.0))
        .map(|el| {
            let clip = view.frame_clips.get(&el.id).map(edges);
            (el.id.clone(), view.motion.get(&el.id).cloned(), clip)
        })
        .filter(|(_, _, clip)| seen_through(*clip, &visible))
        .collect();
    (shown, visible)
}

/// The picture on screen is the one there is with every scene told worked out. How many
/// things move in it.
fn assert_same_picture(engine: &DrawEngine, frame: &str, t: f64, show: f64, why: &str) -> usize {
    let all = every_motion(engine, frame, t, show);
    let (now, visible) = painted(engine);
    let expected = picture(engine, &all, &visible);
    assert_eq!(now, expected, "{why}");
    let moves = expected.iter().filter(|(_, moved, _)| moved.is_some());
    moves.count()
}

/// [`assert_same_picture`], of a picture that something moves in.
fn assert_as_with_every_scene(engine: &DrawEngine, frame: &str, t: f64, show: f64, why: &str) {
    let moving = assert_same_picture(engine, frame, t, show, why);
    assert!(moving > 0, "{why}: nothing moves, so it says nothing");
}

/// Plays `frame` at `t` and `show`, and holds the picture to [`assert_as_with_every_scene`].
fn play_and_hold(engine: &mut DrawEngine, frame: &str, t: f64, show: f64, why: &str) {
    engine.set_playback_at(frame, t, Some(show));
    assert_as_with_every_scene(engine, frame, t, show, why);
}

#[test]
fn a_picture_late_in_a_film_works_out_the_scene_on_screen_and_not_every_scene_told() {
    let mut engine = film_engine(long_film(SCENES));
    look_at_scene(&mut engine, 0);
    engine.set_playback_at("s0", 2000.0, Some(2000.0));
    let first = engine.motions_now().len();
    assert_eq!(first, 3, "the body, the arm and the walker");
    let last = SCENES - 1;
    look_at_scene(&mut engine, last);
    engine.set_playback_at(&format!("s{last}"), 2000.0, Some(200_000.0));
    let worked_out = engine.motions_now();
    assert_eq!(worked_out.len(), first, "one scene's, at scene {SCENES}");
    assert!(worked_out.contains_key(&format!("body{last}")));
    assert_eq!(engine.paint_view().motion.len(), first);
    // Zoomed out it is every scene in view; and the one being played wherever one looks.
    engine.set_camera(camera_on(0.0, 0.0, 3.0 * APART - 500.0));
    let ids = engine.motions_now();
    assert_eq!(ids.len(), 4 * first, "three in view, and the one played");
    assert!(ids.contains_key("body0") && ids.contains_key(&format!("body{last}")));
    assert!(!ids.contains_key("body4"));
}

/// Of a chain of pins across scenes, the scenes it goes through and no other.
#[test]
fn a_pin_brings_in_the_scenes_it_leads_to_and_no_other() {
    let mut film = long_film(6);
    film.extend(chain_of_three());
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 4);
    engine.set_playback_at("s4", 1100.0, Some(9130.0));
    let ids = engine.motions_now();
    assert!(ids.contains_key("tip") && ids.contains_key("middle") && ids.contains_key("root"));
    assert!(ids.contains_key("body1"), "whole scenes");
    assert!(!ids.contains_key("body0") && !ids.contains_key("body3"));
}

#[test]
fn a_film_paints_the_same_pictures_scene_after_scene_and_in_every_flight() {
    let mut engine = film_engine(long_film(6));
    let mut show = 0.0;
    for index in 0..6 {
        let frame = format!("s{index}");
        for t in [0.0, 150.0, 900.0, 2500.0] {
            look_at_scene(&mut engine, index);
            play_and_hold(&mut engine, &frame, t, show + t, &format!("{frame} at {t}"));
        }
        show += 2500.0;
        if index == 5 {
            break;
        }
        let (from, to) = (
            camera_on(index as f64 * APART, 0.0, 1000.0),
            camera_on((index + 1) as f64 * APART, 0.0, 1000.0),
        );
        let next = format!("s{}", index + 1);
        let mut moving = 0;
        for step in 1..=10 {
            engine.set_camera(interpolate_camera(from, to, f64::from(step) / 10.0));
            show += 60.0;
            engine.set_playback_at(&next, 0.0, Some(show));
            let why = format!("flight {step} to {next}");
            moving += assert_same_picture(&engine, &next, 0.0, show, &why);
        }
        assert!(moving > 6, "things move in the flight to {next}: {moving}");
    }
}

#[test]
fn two_scenes_on_screen_and_all_of_them_zoomed_out_are_painted_as_ever() {
    let mut engine = film_engine(long_film(6));
    // The right half of one and the left half of the next.
    engine.set_camera(camera_on(3.0 * APART + 100.0, 0.0, 2900.0));
    play_and_hold(&mut engine, "s4", 1000.0, 9000.0, "two on screen");
    let two = engine.motions_now();
    assert!(two.contains_key("body3") && two.contains_key("body4"));
    // Every scene, while the fifth is played: the sixth is still blank paper.
    engine.set_camera(camera_on(-100.0, 0.0, 6.0 * APART));
    play_and_hold(&mut engine, "s4", 1016.0, 9016.0, "all of them");
    // And the one being played is worked out wherever the camera is.
    engine.set_camera(camera_on(0.0, 0.0, 1000.0));
    play_and_hold(
        &mut engine,
        "s4",
        1032.0,
        9032.0,
        "looking back at the first",
    );
}

/// The tip of scene 4 is pinned to a thing of scene 2, and that to one that bobs in 1.
fn chain_of_three() -> [DrawElement; 3] {
    [
        link("root", 1, None),
        link("middle", 2, Some("root")),
        link("tip", 4, Some("middle")),
    ]
}

fn link(id: &str, frame: usize, to: Option<&str>) -> DrawElement {
    let x = frame as f64 * APART + 400.0;
    let element = held(box_at(x, 80.0, 40.0, 40.0), id, &format!("s{frame}"));
    match to {
        Some(to) => pinned_to(element, to),
        None => bobbing(element),
    }
}

/// A pin goes across scenes: what carries a thing on screen is worked out wherever it is,
/// and what carries that, to the end of the chain.
#[test]
fn what_is_pinned_across_scenes_is_carried_by_what_is_off_screen() {
    let mut film = long_film(6);
    film.extend(chain_of_three());
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 4);
    play_and_hold(&mut engine, "s4", 1100.0, 9130.0, "a chain of three scenes");
    let motion = engine.motions_now();
    let tip = motion
        .get("tip")
        .expect("carried, and doing nothing itself");
    assert!(!tip.is_still());
    // A pin to a scene still to come is a pin to nothing yet.
    let mut film = long_film(3);
    film.push(link("early", 0, Some("body2")));
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 0);
    play_and_hold(
        &mut engine,
        "s0",
        1100.0,
        1100.0,
        "pinned to what is not told",
    );
    assert!(!engine.motions_now().contains_key("early"));
}

/// A thing told in a scene and lying wholly outside its frame is cut away while it moves,
/// as ever, though its frame is nowhere near the screen; and a label with it.
#[test]
fn a_mover_that_lies_outside_its_far_frame_is_still_cut_away() {
    let mut film = long_film(4);
    let x = 3.0 * APART + 700.0;
    let mut stray = bobbing(held(box_at(x, 60.0, 120.0, 60.0), "stray", "s0"));
    stray.bound_text_id = Some("word".into());
    let mut word = held(text_at(x + 10.0, 70.0, 80.0, 20.0), "word", "s0");
    word.container_id = Some("stray".into());
    film.extend([stray, word]);
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 3);
    play_and_hold(
        &mut engine,
        "s3",
        1100.0,
        9130.0,
        "a stray of the first scene",
    );
    let (shown, _) = painted(&engine);
    assert!(shown.iter().any(|(id, ..)| id == "body3"));
    assert!(shown.iter().all(|(id, ..)| id != "stray" && id != "word"));
}

/// What cuts a label is its shape's word: one that reaches out of the frame its shape is
/// wholly inside is cut while its shape moves, and only then.
#[test]
fn a_label_that_reaches_out_of_its_far_frame_is_still_cut_away() {
    let mut film = long_film(4);
    let mut sign = bobbing(held(box_at(900.0, 200.0, 60.0, 60.0), "sign", "s0"));
    sign.bound_text_id = Some("word".into());
    let mut word = held(text_at(880.0, 220.0, 400.0, 20.0), "word", "s0");
    word.container_id = Some("sign".into());
    film.extend([sign, word]);
    let mut engine = film_engine(film);
    // Between the first scene and the second: neither's frame, and the end of the word.
    engine.set_camera(camera_on(1100.0, 0.0, 700.0));
    engine.set_playback_at("s3", 1100.0, Some(9130.0));
    assert_same_picture(&engine, "s3", 1100.0, 9130.0, "the end of a word");
    assert!(!shows(&engine, "word"), "cut at the frame of its scene");
}

/// The film being made has a window and a camera of its own: what is worked out is for
/// its picture, wherever the screen's camera was left.
#[test]
fn the_film_being_made_is_worked_out_for_its_own_picture() {
    let mut engine = film_engine(long_film(6));
    look_at_scene(&mut engine, 0);
    engine.set_playback_at("s0", 500.0, Some(500.0));
    let _ = engine.paint_view();
    engine.begin_film(1920, 1080);
    for (index, t) in [(3, 700.0), (3, 733.0), (5, 0.0), (1, 2500.0)] {
        let frame = format!("s{index}");
        let show = 9000.0 + t;
        assert!(engine.film_scene(&frame, t, show));
        assert_as_with_every_scene(&engine, &frame, t, show, &format!("the film, {frame} {t}"));
    }
    let (from, to) = (
        engine.film_fit("s1", (1920, 1080)).expect("a scene"),
        engine.film_fit("s2", (1920, 1080)).expect("a scene"),
    );
    let mut moving = 0;
    for step in 1..=10 {
        let at = f64::from(step) / 10.0;
        let show = 12_000.0 + 60.0 * at;
        assert!(engine.film_flight("s1", "s2", at, interpolate_camera(from, to, at), show));
        let why = format!("the film's flight {step}");
        moving += assert_same_picture(&engine, "s2", 0.0, show, &why);
    }
    assert!(moving > 6, "things move in it: {moving}");
}

/// Paused, the camera taken back to an earlier scene, and played on: what has come into
/// view moves, is painted afresh at each moment, and is in no kept picture.
#[test]
fn a_pan_while_paused_makes_what_it_brings_into_view_live() {
    let mut engine = film_engine(long_film(5));
    look_at_scene(&mut engine, 4);
    play_and_hold(&mut engine, "s4", 1000.0, 9000.0, "before the pause");
    let layer_below = |engine: &DrawEngine| {
        let view = engine.paint_view();
        let live = |el: &&DrawElement| view.live.contains(&el.id);
        let (first, _) = live_span(&view.elements, live);
        kept_key(&view, KeptPart::Below, first)
    };
    look_at_scene(&mut engine, 1);
    assert_as_with_every_scene(&engine, "s4", 1000.0, 9000.0, "paused, and panned");
    play_and_hold(&mut engine, "s4", 1100.0, 9100.0, "played on");
    let view = engine.paint_view();
    for (id, ..) in painted(&engine).0 {
        assert!(
            !view.motion.contains_key(&id) || view.live.contains(&id),
            "{id} moves, and is painted into a kept picture"
        );
    }
    assert!(view.live.contains("body1"));
    // And from there it is one thing moving again: what stands still is kept.
    let played = layer_below(&engine);
    play_and_hold(&mut engine, "s4", 1200.0, 9200.0, "and on");
    assert_eq!(played, layer_below(&engine), "kept from moment to moment");
}

/// The answer is kept for the picture it was asked for. Whatever it was worked out from
/// changes, it is worked out again: each step here changes one thing and leaves the rest.
#[test]
fn a_picture_is_never_of_what_was_worked_out_for_another() {
    let mut film = long_film(4);
    // Drawn in, one after the other: when the second arrives is the first's to say.
    let drawn = |id: &str, x: f64| {
        let mut element = held(box_at(3.0 * APART + x, 20.0, 40.0, 40.0), id, "s3");
        element.enter = None;
        element
    };
    let mut second = drawn("second", 500.0);
    second.acts = Some(vec![Act {
        over: Some(3000.0),
        dx: Some(90.0),
        ..Act::new(0.0)
    }]);
    film.extend([drawn("first", 400.0), second]);
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 3);
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "a moment");
    play_and_hold(&mut engine, "s3", 1500.0, 9130.0, "the show's clock alone");
    play_and_hold(&mut engine, "s3", 1700.0, 9130.0, "the scene's clock alone");
    play_and_hold(
        &mut engine,
        "s3",
        700.0,
        9130.0,
        "back, to where one is coming in",
    );
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "and forward again");
    // The scene, while it is paused: an edit, seen before the next moment.
    let mut patch = engine.get_scene();
    patch.retain(|el| el.id == "body3");
    patch[0].motion = Some(vec![Motion::new(MotionKind::Spin)]);
    patch[0].version += 1;
    let before = engine.paint_view().motion["body3"].clone();
    assert!(engine.apply_remote_patch(&scene_to_json(&patch)));
    assert_ne!(engine.paint_view().motion["body3"], before);
    assert_as_with_every_scene(&engine, "s3", 1500.0, 9000.0, "an edit while paused");
    let more = pinned_to(
        held(box_at(3.0 * APART + 200.0, 100.0, 30.0, 30.0), "more", "s3"),
        "body3",
    );
    assert!(engine.apply_remote_patch(&scene_to_json(&[more])));
    assert_as_with_every_scene(&engine, "s3", 1500.0, 9000.0, "a thing added while paused");
    assert!(engine.paint_view().motion.contains_key("more"));
    // An edit that changes when a thing arrived, and nothing else of the moment: painted
    // once before the next moment is told, and then the same moment told again.
    let mut patch = engine.get_scene();
    patch.retain(|el| el.id == "first");
    patch[0].enter = Some(Entrance {
        kind: Some(EnterKind::None),
        ..Entrance::default()
    });
    patch[0].version += 1;
    assert!(engine.apply_remote_patch(&scene_to_json(&patch)));
    let before = engine.paint_view().motion["second"].clone();
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "it arrived sooner");
    assert_ne!(engine.paint_view().motion["second"], before);
    // The camera alone, and the window alone.
    engine.set_camera(camera_on(2.0 * APART, 0.0, 1000.0));
    assert_as_with_every_scene(&engine, "s3", 1500.0, 9000.0, "the camera moved");
    assert!(painted(&engine).0.iter().any(|(id, ..)| id == "body2"));
    engine.set_viewport(4000.0, 600.0, 1.0);
    assert_as_with_every_scene(&engine, "s3", 1500.0, 9000.0, "a wider window");
    // Another board altogether, with the same moment of a scene of the same name.
    engine.set_scene(Scene::new(long_film(5)));
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "another board");
    engine.clear_playback();
    assert!(engine.motions_now().is_empty(), "at rest nothing moves");
}

/// While the camera moves a frame is painted wider than the screen, for the frames after
/// it: a scene just out of sight is in it.
#[test]
fn a_moving_camera_is_handed_the_scene_just_past_the_edge() {
    let mut engine = film_engine(long_film(4));
    engine.set_now(1000.0);
    engine.set_playback_at("s3", 1000.0, Some(9000.0));
    // The second scene begins 50 units right of the screen, and 400 are painted beside it.
    engine.set_camera(camera_on(0.0, 0.0, 2000.0));
    engine.pan_by(25.0, 0.0);
    assert!(engine.in_motion());
    assert_as_with_every_scene(&engine, "s3", 1000.0, 9000.0, "under the hand");
    assert!(painted(&engine).0.iter().any(|(id, ..)| id == "body1"));
    let worked_out = engine.motions_now().len();
    assert_eq!(worked_out, 3 * 3, "the first two scenes and the one played");
    engine.set_now(5000.0);
    assert!(!engine.in_motion());
    assert!(
        !engine.motions_now().contains_key("body1"),
        "out of sight again"
    );
}

/// Somebody else moves a frame, or a thing in one, while the film plays: a frame cuts what
/// it holds where it is **shown**.
#[test]
fn what_somebody_else_is_moving_is_worked_out_wherever_its_frame_was() {
    let mut engine = film_engine(long_film(4));
    look_at_scene(&mut engine, 3);
    engine.set_playback_at("s3", 1000.0, Some(9000.0));
    let get = |engine: &DrawEngine, id: &str| {
        let scene = engine.get_scene();
        scene.into_iter().find(|el| el.id == id).expect("there")
    };
    // The first scene's frame, brought beside the one being played.
    let mut frame = get(&engine, "s0");
    frame.x = 3.0 * APART + 500.0;
    engine.set_peers(preview_of(vec![frame]));
    assert!(engine.motions_now().contains_key("body0"));
    // Its body alone, out of its frame and on this screen: cut away, as it was.
    let mut body = get(&engine, "body0");
    body.x = 3.0 * APART + 500.0;
    engine.set_peers(preview_of(vec![body]));
    let view = engine.paint_view();
    assert!(view.elements.iter().any(|el| el.id == "body0"), "on screen");
    assert_eq!(view.frame_clips["body0"].min_x, 0.0, "cut at its own frame");
    engine.set_peers(Vec::new());
    assert!(engine.paint_view().motion.contains_key("body3"));
}

/// The show, the live set and the frame all ask what moves: it is worked out once for them,
/// and once more for the frame only when the camera has gone on to another scene.
#[test]
fn what_moves_is_worked_out_once_a_picture() {
    let mut engine = film_engine(long_film(4));
    look_at_scene(&mut engine, 3);
    let times = |engine: &DrawEngine| engine.debug_state().show.times_worked_out;
    engine.set_playback_at("s3", 1000.0, Some(9000.0));
    let _ = engine.paint_view();
    let before = times(&engine);
    for moment in 1..=5 {
        let on = f64::from(moment) * 16.0;
        engine.set_playback_at("s3", 1000.0 + on, Some(9000.0 + on));
        // Moved a little, with the same scene in view.
        engine.set_camera(camera_on(3.0 * APART + f64::from(moment), 0.0, 1000.0));
        let _ = engine.paint_view();
        let _ = engine.paint_view();
    }
    assert_eq!(times(&engine) - before, 5, "once for each picture");
    look_at_scene(&mut engine, 2);
    let _ = engine.paint_view();
    assert_eq!(
        times(&engine) - before,
        6,
        "and for what has come into view"
    );
    let show = engine.debug_state().show;
    assert_eq!((show.things_worked_out, show.scenes_worked_out), (6, 2));
    engine.clear_playback();
    let show = engine.debug_state().show;
    assert_eq!((show.things_worked_out, show.playing), (0, false));
}

/// A thing dragged from one scene to the next is seen in the one it would be let go of in,
/// and still does there what it does, though the scene it is of has gone out of sight.
#[test]
fn a_mover_dragged_into_another_scene_moves_there_before_it_is_let_go() {
    let mut film = long_film(3);
    let wide = filled(box_at(-500.0, 100.0, 2000.0, 60.0));
    film.push(bobbing(held(wide, "wide", "s0")));
    let mut engine = film_engine(film);
    engine.set_camera(camera_on(0.0, 0.0, 1000.0));
    engine.set_playback_at("s2", 1000.0, Some(9130.0));
    engine.begin_pointer(950.0, 130.0, false, false);
    engine.set_camera(camera_on(1900.0, 0.0, 1000.0));
    engine.move_pointer(150.0, 130.0, false, false);
    let view = engine.paint_view();
    assert_eq!(
        view.frame_clips["wide"].min_x, APART,
        "cut at the scene it is over"
    );
    assert!(view.motion.contains_key("wide"));
    assert!(view.live.contains("wide"));
}

/// A film made by dice: scenes that overlap, stand apart or lie inside one another, with
/// pins from any to any, groups that move as one, labels, and things out of their frames.
fn film_by_dice(dice: &mut impl FnMut(usize) -> usize) -> Vec<DrawElement> {
    let scenes = 3 + dice(5);
    let mut film: Vec<DrawElement> = Vec::new();
    for index in 0..scenes {
        let mut frame = film_frame(index);
        frame.x = dice(6) as f64 * 700.0;
        frame.y = dice(3) as f64 * 500.0;
        if dice(4) == 0 {
            (frame.width, frame.height) = (300.0, 200.0);
        }
        let (left, top) = (frame.x, frame.y);
        let (wide, high) = (frame.width, frame.height);
        film.push(frame);
        let named = format!("s{index}");
        for thing in 0..2 + dice(4) {
            let id = format!("t{index}-{thing}");
            // One in five wholly out of its frame, anywhere on the board.
            let (x, y) = if dice(5) == 0 {
                (dice(4200) as f64, 1300.0 + dice(300) as f64)
            } else {
                let across = wide * dice(100) as f64 / 100.0;
                (left + across, top + high * dice(80) as f64 / 100.0)
            };
            let mut element = held(box_at(x, y, 60.0, 40.0), &id, &named);
            match dice(4) {
                0 => element = bobbing(element),
                1 => {
                    let far = dice(3000) as f64 - 1500.0;
                    element.acts = Some(vec![Act {
                        over: Some(1500.0),
                        dx: Some(far),
                        turn: Some(40.0),
                        ..Act::new(100.0)
                    }]);
                }
                _ => {}
            }
            if dice(3) == 0 {
                let to = format!("t{}-{}", dice(scenes), dice(3));
                element = pinned_to(element, &to);
                element.joint.as_mut().expect("just pinned").loose = Some(dice(200) as f64);
            }
            if dice(6) == 0 {
                element.enter = None;
            }
            if dice(4) == 0 {
                element.bound_text_id = Some(format!("{id}-word"));
                let mut word = held(text_at(x + 5.0, y + 5.0, 90.0, 20.0), "", &named);
                word.id = format!("{id}-word");
                word.container_id = Some(id);
                film.extend([element, word]);
            } else {
                film.push(element);
            }
        }
        if dice(2) == 0 {
            for part in 0..2 {
                let at = left + 20.0 + 70.0 * f64::from(part);
                let id = format!("g{index}-{part}");
                let mut element = held(box_at(at, top + 30.0, 50.0, 50.0), &id, &named);
                element.group_ids = vec![format!("group{index}")];
                element.motion = Some(vec![Motion {
                    together: Some(true),
                    ..Motion::new(MotionKind::Sway)
                }]);
                film.push(element);
            }
        }
    }
    film
}

/// Whatever the film and wherever the camera, the picture is the one there is with every
/// scene told worked out: 300 films by dice, eight pictures of each, always the same ones.
#[test]
fn whatever_the_film_a_picture_is_the_one_with_every_scene_worked_out() {
    let mut seed: u64 = 20_261_231;
    let mut dice = move |sides: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) as usize) % sides
    };
    let (mut moving, mut left_out) = (0, 0);
    for film in 0..300 {
        let elements = film_by_dice(&mut dice);
        let scenes = elements.iter().filter(|el| is_frame(el)).count();
        let mut engine = film_engine(elements);
        for picture in 0..8 {
            let (x, y) = (dice(4500) as f64 - 300.0, dice(1700) as f64 - 200.0);
            engine.set_camera(camera_on(x, y, 200.0 + dice(2500) as f64));
            let frame = format!("s{}", dice(scenes));
            let (t, show) = (dice(3000) as f64, 3000.0 + dice(9000) as f64);
            engine.set_playback_at(&frame, t, Some(show));
            let why = format!("film {film}, picture {picture}");
            moving += assert_same_picture(&engine, &frame, t, show, &why);
            left_out += every_motion(&engine, &frame, t, show).len() - engine.motions_now().len();
        }
    }
    assert!(moving > 1000, "things moved in them: {moving}");
    assert!(left_out > 1000, "and things were left out: {left_out}");
}

// ---------------------------------------------------------------------------
// Whether a frame is owed: what is on the canvas is the last picture painted, and it may have
// been painted since the last moment told — of the board through another camera.
// ---------------------------------------------------------------------------

/// Something in the second scene walks right across it, and so out of the left half of it.
/// With `cloud`, a thing of the first is carried over the second, where its own frame hides it.
fn walker_leaving(cloud: bool) -> Vec<DrawElement> {
    let walks = |id: &str, scene: usize, dx: f64| {
        let at = scene as f64 * APART + 100.0;
        let mut element = held(box_at(at, 300.0, 50.0, 90.0), id, &format!("s{scene}"));
        element.acts = Some(vec![Act {
            over: Some(4000.0),
            dx: Some(dx),
            ..Act::new(0.0)
        }]);
        element
    };
    let mut film = vec![film_frame(0), film_frame(1), walks("walker", 1, 800.0)];
    if cloud {
        film.push(walks("cloud", 0, APART + 100.0));
    }
    film
}

fn shows(engine: &DrawEngine, id: &str) -> bool {
    painted(engine).0.iter().any(|(shown, ..)| shown == id)
}

fn preview_of(preview: Vec<DrawElement>) -> Vec<Peer> {
    vec![Peer {
        id: "p".into(),
        name: "P".into(),
        color: "#f00".into(),
        holds: Vec::new(),
        preview,
    }]
}

/// Paused, the camera taken to where something is, and the slider moved on until it has left:
/// it was painted since the last moment, so the moment it is gone is owed a frame.
#[test]
fn what_a_pan_brought_on_screen_and_the_next_moment_takes_off_it_is_painted_away() {
    for cloud in [false, true] {
        let mut engine = film_engine(walker_leaving(cloud));
        engine.set_camera(camera_on(APART + 500.0, 0.0, 500.0));
        engine.set_playback_at("s1", 1000.0, Some(9000.0));
        assert!(engine.take_dirty() && !shows(&engine, "walker"));
        engine.set_camera(camera_on(APART, 0.0, 500.0));
        assert!(engine.take_dirty() && shows(&engine, "walker"));
        engine.set_playback_at("s1", 3500.0, Some(11_500.0));
        assert!(!shows(&engine, "walker"));
        assert!(engine.is_dirty(), "a frame is owed, cloud {cloud}");
    }
}

/// The same of a window made wider, of a thing somebody else put on screen, and of one they
/// are only holding there.
#[test]
fn what_anything_else_brought_on_screen_is_painted_away_too() {
    type Bring = fn(&mut DrawEngine);
    fn moved_left(engine: &DrawEngine) -> DrawElement {
        let scene = engine.get_scene();
        let mut walker = scene.into_iter().find(|el| el.id == "walker").expect("it");
        walker.x -= 500.0;
        walker
    }
    let wider: Bring = |engine| engine.set_viewport(1500.0, 600.0, 1.0);
    let edited: Bring = |engine| {
        let mut walker = moved_left(engine);
        walker.version += 1;
        assert!(engine.apply_remote_patch(&scene_to_json(&[walker])));
    };
    let held_there: Bring = |engine| engine.set_peers(preview_of(vec![moved_left(engine)]));
    for (why, bring) in [
        ("a wider window", wider),
        ("an edit", edited),
        ("a peer's hold", held_there),
    ] {
        // It sets off just right of the window, which is the left half of its scene.
        let mut film = walker_leaving(false);
        film[2].x += 450.0;
        let mut engine = film_engine(film);
        engine.set_camera(camera_on(APART, 0.0, 500.0));
        engine.set_playback_at("s1", 1000.0, Some(9000.0));
        assert!(engine.take_dirty() && !shows(&engine, "walker"), "{why}");
        bring(&mut engine);
        assert!(engine.take_dirty() && shows(&engine, "walker"), "{why}");
        engine.set_playback_at("s1", 3900.0, Some(11_900.0));
        assert!(!shows(&engine, "walker"), "{why}: it has left");
        assert!(engine.is_dirty(), "{why}: a frame is owed");
    }
}

/// Looked away from and back with nothing painted between, while the thing got where it was
/// going: the picture kept from before is not taken for the one there is now.
#[test]
fn a_look_elsewhere_between_two_moments_does_not_bring_an_old_picture_back() {
    let mut engine = film_engine(walker_leaving(false));
    look_at_scene(&mut engine, 1);
    engine.set_playback_at("s1", 1000.0, Some(9000.0));
    assert!(engine.take_dirty() && shows(&engine, "walker"));
    let kept = layer_key(&engine.paint_view());
    look_at_scene(&mut engine, 0);
    engine.set_playback_at("s1", 5000.0, Some(13_000.0));
    look_at_scene(&mut engine, 1);
    engine.set_playback_at("s1", 5016.0, Some(13_016.0));
    assert!(shows(&engine, "walker"), "stands where it got to");
    assert_ne!(layer_key(&engine.paint_view()), kept);
}

/// And it is only what moves: looked at from elsewhere, a scene of still things is not
/// painted again for being told its next moment.
#[test]
fn a_still_scene_is_painted_once_wherever_it_is_looked_at_from() {
    let still = held(box_at(100.0, 300.0, 50.0, 90.0), "still", "s0");
    let mut engine = film_engine(vec![film_frame(0), still]);
    look_at_scene(&mut engine, 0);
    engine.set_playback_at("s0", 1000.0, Some(1000.0));
    engine.set_camera(camera_on(50.0, 0.0, 700.0));
    let _ = engine.take_dirty();
    let kept = engine.paint_view().reveal_revision;
    engine.set_playback_at("s0", 1016.0, Some(1016.0));
    assert!(!engine.is_dirty());
    assert_eq!(engine.paint_view().reveal_revision, kept);
}

/// Whatever is done to a film between two moments, what is on the canvas is the picture there
/// is: painted when a frame is owed and at no other time.
#[test]
fn whatever_is_done_a_picture_not_painted_again_is_the_one_on_the_canvas() {
    let mut seed: u64 = 31_122_026;
    let mut dice = move |sides: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) as usize) % sides
    };
    let (mut kept, mut moving) = (0, 0);
    for film in 0..300 {
        let elements = film_by_dice(&mut dice);
        let scenes = elements.iter().filter(|el| is_frame(el)).count();
        let mut engine = film_engine(elements);
        let (mut t, mut show) = (500.0, 3000.0);
        engine.set_playback_at("s0", t, Some(show));
        let mut canvas = painted(&engine).0;
        for step in 0..24 {
            let done = dice(8);
            match done {
                0 | 1 => {
                    let (x, y) = (dice(4500) as f64 - 300.0, dice(1700) as f64 - 200.0);
                    engine.set_camera(camera_on(x, y, 200.0 + dice(2500) as f64));
                }
                2 => engine.set_viewport(300.0 + dice(2000) as f64, 600.0, 1.0),
                3 => {
                    let mut thing = pick(&engine, &mut dice);
                    thing.x += dice(3000) as f64 - 1500.0;
                    if dice(2) == 0 {
                        thing.version += 1;
                        engine.apply_remote_patch(&scene_to_json(&[thing]));
                    } else {
                        engine.set_peers(preview_of(vec![thing]));
                    }
                }
                4 => engine.set_peers(Vec::new()),
                _ => {
                    (t, show) = (t + dice(900) as f64, show + 40.0);
                    let playing = format!("s{}", scenes - 1);
                    engine.set_playback_at(&playing, t, Some(show));
                }
            }
            let now = painted(&engine).0;
            if engine.take_dirty() {
                canvas = now;
            } else {
                kept += 1;
                assert_eq!(canvas, now, "film {film}, step {step}, did {done}");
            }
            moving += canvas
                .iter()
                .filter(|(_, moved, _)| moved.is_some())
                .count();
        }
    }
    assert!(kept > 300, "some are not painted again: {kept}");
    assert!(moving > 1000, "and things move in them: {moving}");
}

fn pick(engine: &DrawEngine, dice: &mut impl FnMut(usize) -> usize) -> DrawElement {
    let mut scene = engine.get_scene();
    scene.swap_remove(dice(scene.len()))
}

/// Two of one group, of two scenes. Somebody drags one of them into the scene on screen, and
/// the other goes with it: seen there, where an act of its own has taken it, though its scene
/// is out of sight and nobody has a thing of that in hand.
#[test]
fn a_group_somebody_drags_into_a_scene_is_seen_there_whatever_scene_each_is_of() {
    let paired = |id: &str, scene: usize| {
        let at = scene as f64 * APART + 300.0;
        let mut element = held(box_at(at, 100.0, 40.0, 40.0), id, &format!("s{scene}"));
        element.group_ids = vec!["pair".into()];
        element
    };
    let mut far = paired("far", 0);
    far.acts = Some(vec![Act {
        over: Some(500.0),
        dx: Some(3.0 * APART),
        ..Act::new(0.0)
    }]);
    let mut film = long_film(4);
    film.extend([far, paired("dragged", 1)]);
    let mut dragged = film.last().expect("just added").clone();
    let mut engine = film_engine(film);
    look_at_scene(&mut engine, 3);
    engine.set_playback_at("s3", 1000.0, Some(9000.0));
    assert!(!shows(&engine, "far"), "cut at its own frame");
    dragged.x = 3.0 * APART + 500.0;
    dragged.frame_id = Some("s3".into());
    engine.set_peers(preview_of(vec![dragged]));
    let (shown, _) = painted(&engine);
    let far = shown.iter().find(|(id, ..)| id == "far");
    let (_, moved, cut) = far.expect("seen in the scene it is taken to");
    assert!(moved.is_some());
    assert_eq!(cut.map(|[left, ..]| left), Some(3.0 * APART));
}

/// What somebody else shows is no change to the scene, and is one to the picture kept while
/// the camera moves: a frame in their hand cuts what it holds somewhere else.
#[test]
fn what_somebody_else_shows_of_a_film_is_another_picture_and_their_pointer_is_not() {
    let key = |engine: &DrawEngine| layer_key(&engine.paint_view());
    let mut engine = film_engine(long_film(2));
    look_at_scene(&mut engine, 1);
    engine.set_playback_at("s1", 1000.0, Some(9000.0));
    let first = key(&engine);
    engine.set_peers(preview_of(Vec::new()));
    assert_eq!(key(&engine), first, "somebody is there");
    let scene = engine.get_scene();
    let mut frame = scene.into_iter().find(|el| el.id == "s1").expect("it");
    frame.x += 200.0;
    engine.set_peers(preview_of(vec![frame]));
    let held = key(&engine);
    assert_ne!(held, first, "a frame in their hand");
    engine.set_peers(preview_of(Vec::new()));
    assert_ne!(key(&engine), held, "and let go of");
}

/// The library beside a film: an item is pictured on a small board of its own, painted as the
/// film is, and what is kept for one board is never the other's. The item here is a scene of
/// the film itself, with the ids it has there.
#[test]
fn an_item_pictured_beside_a_film_takes_nothing_from_it_and_gives_it_nothing() {
    let mut engine = film_engine(long_film(4));
    look_at_scene(&mut engine, 3);
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "before");
    let worked_out = engine.debug_state().show.times_worked_out;
    let of_scene = |el: &DrawElement| el.id == "s3" || el.frame_id.as_deref() == Some("s3");
    let mut item = engine.get_scene();
    item.retain(of_scene);
    let item = scene_to_json(&item);
    let mut board = DrawEngine::item_board(&item).expect("it reads");
    assert!(
        board.paint_view().motion.is_empty(),
        "an item is pictured at rest"
    );
    // Nor when the item's board shows the same scene, at another moment.
    board.set_viewport(1000.0, 600.0, 1.0);
    look_at_scene(&mut board, 3);
    play_and_hold(&mut board, "s3", 700.0, 700.0, "the item's own board");
    assert_as_with_every_scene(&engine, "s3", 1500.0, 9000.0, "the film, after");
    assert_eq!(engine.debug_state().show.times_worked_out, worked_out);

    // Put on the film's board while it is paused, a mover is in the next picture.
    let centre = (3.0 * APART + 500.0, 100.0);
    let mover = held(bobbing(box_at(0.0, 0.0, 40.0, 40.0)), "mover", "elsewhere");
    assert!(engine.insert_items(&[scene_to_json(&[mover])], centre));
    let put = engine.get_selection().pop().expect("it is selected");
    play_and_hold(&mut engine, "s3", 1500.0, 9000.0, "an item put in");
    assert!(engine.paint_view().motion.contains_key(&put));
}
