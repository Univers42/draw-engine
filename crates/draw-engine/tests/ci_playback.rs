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

#[test]
fn a_label_comes_in_with_its_shape_and_not_as_a_step_of_its_own() {
    let mut shape = inside(box_at(0.0, 0.0, 200.0, 100.0), "shape");
    let mut label = inside(text_at(20.0, 30.0, 100.0, 25.0), "label");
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
    assert_eq!(label.kind, EnterKind::Fade);
    assert!(label.start > shape.start && label.start < shape.end);
    assert_close(label.end, shape.end);
    assert_close(cue(&cues, "next").start, shape.end + CUE_GAP_MS);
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
    assert!(
        engine.playback_reveal().is_empty(),
        "past the end, everything is there"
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
            with: None,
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

    // Back to how an element enters with nothing said: nothing is stored.
    engine.set_entrance(Some(EnterKind::Draw), Some(EnterSpeed::Normal), Some(false));
    assert_eq!(enter(&engine, "a"), None);

    engine.undo();
    assert_eq!(
        enter(&engine, "a").and_then(|e| e.kind),
        Some(EnterKind::Pop)
    );
    engine.undo();
    assert_eq!(enter(&engine, "a"), None, "each change is one step back");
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
