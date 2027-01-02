//! The flipbook: frames that are cels, each shown whole and replaced by the next, with the
//! one before ghosted under the one being drawn (`engine/flipbook.rs`).
//!
//! No oracle — Excalidraw has no animation. A cel is a frame like any other scene; what
//! makes it a cel is its timing: its children are there at once, it stays an eighth of a
//! second, and it gives way by cutting.

mod common;
use common::*;
use draw_engine::*;

fn frame(id: &str, x: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y: 100.0,
            width: 400.0,
            height: 300.0,
        },
    );
    frame.id = id.into();
    frame.name = Some("Walk".into());
    frame
}

fn inside(mut element: DrawElement, id: &str, frame: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(frame.into());
    element
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn frames(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|el| el.kind == DrawElementType::Frame && !el.is_deleted)
        .collect()
}

#[test]
fn the_next_frame_is_a_cel_beside_the_one_it_follows_and_makes_that_one_a_cel_too() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(40.0, 140.0, 100.0, 80.0), "a", "one"),
    ]);
    engine.select(vec!["one".into()]);
    engine.drain_events();

    let made = engine.add_next_frame(false).expect("a frame is selected");
    let next = get(&engine, &made);
    let one = get(&engine, "one");
    assert_close(next.x, one.x + one.width + CEL_GAP);
    assert_close(next.y, one.y);
    assert_close(next.width, one.width);
    assert_close(next.height, one.height);
    assert_eq!(next.name.as_deref(), Some("Walk 2"));

    let cel = SceneTiming {
        hold: Some(CEL_HOLD_MS),
        transition: Some(SceneTransition::Cut),
        instant: Some(true),
        ..SceneTiming::default()
    };
    assert_eq!(
        one.scene,
        Some(cel.clone()),
        "the first cel of a flipbook is a cel"
    );
    assert_eq!(
        next.scene,
        Some(SceneTiming {
            after: Some("one".into()),
            ..cel
        })
    );
    assert_eq!(
        engine.get_selection(),
        vec![made.clone()],
        "ready for the next"
    );
    assert!(
        frames(&engine).len() == 2 && engine.get_scene().len() == 3,
        "blank: nothing of the first cel was copied"
    );
    assert!(
        engine.drain_events().scene_delta.is_some(),
        "it syncs like any edit"
    );

    engine.undo();
    assert_eq!(frames(&engine).len(), 1, "one step takes the frame back…");
    assert_eq!(
        get(&engine, "one").scene,
        None,
        "…and the timing it gave the first"
    );
}

#[test]
fn a_duplicate_as_next_copies_what_the_frame_holds_to_the_same_place_in_the_new_one() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(40.0, 140.0, 100.0, 80.0), "a", "one"),
    ]);
    engine.select(vec!["one".into()]);
    let made = engine.add_next_frame(true).expect("a frame is selected");
    let next = get(&engine, &made);
    let copies: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|el| el.frame_id.as_deref() == Some(made.as_str()))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].id, "a", "a copy, with an id of its own");
    assert_close(copies[0].x - next.x, 40.0);
    assert_close(copies[0].y - next.y, 40.0);
    assert_eq!(
        get(&engine, "a").frame_id.as_deref(),
        Some("one"),
        "the original stays"
    );
}

#[test]
fn a_run_of_cels_goes_on_to_the_right_and_steps_over_a_frame_in_its_way() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    engine.select(vec!["one".into()]);
    let two = engine.add_next_frame(false).expect("two");
    let three = engine
        .add_next_frame(false)
        .expect("three, from two: it was left selected");
    assert_close(get(&engine, &three).x, 2.0 * (400.0 + CEL_GAP));
    assert_eq!(
        get(&engine, &three).scene.and_then(|s| s.after),
        Some(two.clone())
    );
    assert_eq!(get(&engine, &three).name.as_deref(), Some("Walk 3"));

    // Back on the first, where the place to its right is taken: the new one goes past.
    engine.select(vec!["one".into()]);
    let again = engine.add_next_frame(false).expect("another after one");
    let placed = get(&engine, &again);
    assert!(
        frames(&engine)
            .iter()
            .filter(|f| f.id != again)
            .all(|f| placed.x >= f.x + f.width || placed.x + placed.width <= f.x),
        "on top of no other frame"
    );
}

#[test]
fn the_next_frame_follows_its_own_on_the_path_and_those_after_move_down_one() {
    let mut engine = engine_with_scene(vec![
        frame("a", 0.0),
        frame("b", 2000.0),
        frame("c", 4000.0),
    ]);
    engine.set_presentation_path(&["c".into(), "a".into(), "b".into()]);
    engine.select(vec!["a".into()]);
    let made = engine.add_next_frame(false).expect("after a");
    let step = |id: &str| get(&engine, id).path_step;
    assert_eq!(step("c"), Some(0));
    assert_eq!(step("a"), Some(1));
    assert_eq!(step(&made), Some(2), "right after the frame it follows");
    assert_eq!(step("b"), Some(3));
}

#[test]
fn nothing_is_added_unless_exactly_one_frame_is_selected() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        frame("two", 1000.0),
        inside(box_at(40.0, 140.0, 100.0, 80.0), "a", "one"),
    ]);
    assert!(engine.add_next_frame(false).is_none(), "nothing selected");
    engine.select(vec!["a".into()]);
    assert!(
        engine.add_next_frame(false).is_none(),
        "a shape is not a frame"
    );
    engine.select(vec!["one".into(), "two".into()]);
    assert!(
        engine.add_next_frame(false).is_none(),
        "which one would it follow?"
    );
    assert_eq!(frames(&engine).len(), 2);
}

#[test]
fn a_cel_is_shown_whole_when_played_and_takes_only_its_hold() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(40.0, 140.0, 100.0, 80.0), "a", "one"),
        inside(box_at(200.0, 140.0, 100.0, 80.0), "b", "one"),
    ]);
    engine.select(vec!["one".into()]);
    engine.add_next_frame(false);

    let plan = engine.scene_plan();
    let one = plan
        .iter()
        .find(|scene| scene.frame_id == "one")
        .expect("one");
    assert_close(one.draw_ms, 0.0);
    assert_close(one.hold_ms, f64::from(CEL_HOLD_MS));
    assert_eq!(one.transition, SceneTransition::Cut);

    engine.set_playback("one", 0.0);
    // Nothing it holds is still coming in. The frames themselves are out of the picture,
    // as in any scene that is played (`ci_playback.rs`).
    let scene = engine.get_scene();
    let frames: Vec<&str> = scene
        .iter()
        .filter(|element| element.kind == DrawElementType::Frame)
        .map(|element| element.id.as_str())
        .collect();
    assert!(
        engine
            .playback_reveal()
            .keys()
            .all(|id| frames.contains(&id.as_str())),
        "at its first moment nothing it holds is still coming in"
    );

    // And it can be told to draw in again, like any scene.
    engine.select(vec!["one".into()]);
    engine.set_scene_instant(false);
    assert!(
        engine
            .scene_plan()
            .iter()
            .find(|s| s.frame_id == "one")
            .expect("one")
            .draw_ms
            > 0.0
    );
    assert_eq!(
        engine.selection_style().scene.and_then(|s| s.instant),
        Some(false)
    );
}

#[test]
fn the_frame_before_is_ghosted_under_a_cel_shifted_to_where_the_cel_is() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(40.0, 140.0, 100.0, 80.0), "a", "one"),
    ]);
    engine.select(vec!["one".into()]);
    let two = engine.add_next_frame(false).expect("two");
    engine.fit(0.0);

    assert!(engine.paint_view().onion.is_empty(), "off until asked for");
    engine.set_onion_skin(true);
    assert!(engine.take_dirty(), "it changes the picture");
    {
        let view = engine.paint_view();
        let ghosts = view
            .onion
            .get(two.as_str())
            .expect("the second cel has a ghost");
        assert_eq!(ghosts.elements.len(), 1);
        assert_eq!(ghosts.elements[0].id, "a");
        assert_close(ghosts.dx, 400.0 + CEL_GAP);
        assert_close(ghosts.dy, 0.0);
        assert!(
            !view.onion.contains_key("one"),
            "the first cel follows nothing"
        );
    }

    // Not while a scene is played, and never in an export: both are the drawing itself.
    engine.set_playback(&two, 0.0);
    assert!(engine.paint_view().onion.is_empty());
    engine.clear_playback();
    assert!(!engine.paint_view().onion.is_empty());
    {
        let scene = engine.get_scene();
        let all: Vec<&DrawElement> = scene.iter().collect();
        let frame = engine.export_frame(&ExportOptions::default());
        assert!(
            engine.export_view_of(&frame, &all).onion.is_empty(),
            "an export is the drawing, not the editor over it"
        );
    }

    engine.set_onion_skin(false);
    assert!(engine.paint_view().onion.is_empty());
}

/// The copy of what a cel holds is the next cel's, wherever it lies
/// (`frame.ts@1118751f:50-73`): a thing that sticks out was left in no frame, and stayed in
/// sight through the whole film.
#[test]
fn duplicate_as_next_keeps_a_thing_that_sticks_out() {
    let mut engine = engine_with_scene(vec![
        inside(box_at(340.0, 140.0, 100.0, 80.0), "a", "one"),
        frame("one", 0.0),
    ]);
    engine.select(vec!["one".into()]);
    let made = engine.add_next_frame(true).expect("a frame is selected");
    let copy = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id != "a" && el.kind == DrawElementType::Rectangle)
        .expect("a copy");
    assert_eq!(copy.frame_id, Some(made));
    assert_eq!(get(&engine, "a").frame_id.as_deref(), Some("one"));
}

#[test]
fn a_cel_is_of_the_video_of_the_frame_it_follows() {
    let mut one = frame("one", 0.0);
    one.film = Some("Deck".into());
    let mut engine = engine_with_scene(vec![one]);
    engine.select(vec!["one".into()]);
    let made = engine.add_next_frame(false).unwrap();
    assert_eq!(get(&engine, &made).film.as_deref(), Some("Deck"));
}

#[test]
fn a_cel_moves_down_only_the_scenes_of_its_own_video() {
    let mut frames = ["a", "b", "c"].map(|id| frame(id, 0.0));
    for (i, f) in frames.iter_mut().enumerate() {
        f.path_step = Some(i as u32);
    }
    frames[1].film = Some("Other".into());
    let mut engine = engine_with_scene(frames.to_vec());
    engine.select(vec!["a".into()]);
    let made = engine.add_next_frame(false).unwrap();
    assert_eq!(get(&engine, &made).path_step, Some(1));
    assert_eq!(get(&engine, "b"), frames[1]);
    assert_eq!(get(&engine, "c").path_step, Some(3));
}

#[test]
fn the_first_drawing_becomes_a_cel_on_a_board_with_a_hand_chosen() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    engine.set_draws_with(Some(DrawsWith::Right));
    engine.select(vec!["one".into()]);
    engine.add_next_frame(false).unwrap();
    let first = get(&engine, "one").scene.unwrap();
    assert_eq!(first.instant, Some(true));
    assert_eq!(first.hold, Some(CEL_HOLD_MS));
    assert_eq!(first.pen, Some(DrawsWith::Right));
}
