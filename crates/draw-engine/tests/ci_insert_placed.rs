//! `insert_placed`: a drawing made by a program that has read the board — an AI through
//! the app's link — put exactly where it says, attached to what is already there.
//!
//! `insert_json` is a paste: it centres what it is given on a point, lets go of every
//! reference that leaves the payload, and takes the selection and the tool
//! (`ci_insert_json.rs`, `ci_paste.rs`). That is right for a hand and wrong for a program
//! that read coordinates and ids off the board a moment ago: it cannot put one box beside
//! another, cannot draw an arrow to a shape that is already there, and cannot find what
//! it drew afterwards. This is the same insert with those three things the other way.
//!
//! No oracle: Excalidraw has no call that adds to a scene by reference to it. The nearest
//! is `convertToExcalidrawElements` (`packages/element/src/transform.ts@1118751f`), which
//! resolves `start`/`end` only among the skeletons it was handed. What happens to each
//! element once it is in — a label laid out, a shape grown to hold it, an arrow's end run
//! to its shape's edge — is the oracle's, through the code `insert_json` already uses.

mod common;
use common::*;
use draw_engine::*;

fn scene_json(elements: Vec<DrawElement>) -> String {
    serde_json::json!({ "type": "osidraw", "version": 1, "elements": elements }).to_string()
}

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
}

fn label_for(container: &str, id: &str, words: &str) -> DrawElement {
    let mut label = named(text_at(0.0, 0.0, 0.0, 0.0), id);
    label.container_id = Some(container.into());
    label.text = Some(words.into());
    label.original_text = label.text.clone();
    label
}

fn live(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect()
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    live(engine)
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("{id} is not on the board"))
}

/// The id the board gave what the payload called `authored`.
fn given(map: &[(String, String)], authored: &str) -> String {
    map.iter()
        .find(|(from, _)| from == authored)
        .map(|(_, to)| to.clone())
        .unwrap_or_else(|| panic!("{authored} is not in the map"))
}

/// A board with one shape on it, far from the origin and from the middle of the view.
fn board() -> DrawEngine {
    engine_with_measure(vec![named(
        filled(box_at(1000.0, 1000.0, 200.0, 100.0)),
        "there",
    )])
}

#[test]
fn lands_where_it_was_drawn_and_not_in_the_middle_of_anything() {
    let mut engine = board();
    let map = engine
        .insert_placed(&scene_json(vec![
            named(box_at(1300.0, 1020.0, 120.0, 60.0), "a"),
            named(box_at(-40.0, -900.0, 10.0, 10.0), "b"),
        ]))
        .expect("placed");

    let a = get(&engine, &given(&map, "a"));
    assert_close(a.x, 1300.0);
    assert_close(a.y, 1020.0);
    let b = get(&engine, &given(&map, "b"));
    assert_close(b.x, -40.0);
    assert_close(b.y, -900.0);
}

#[test]
fn says_which_id_each_element_got_in_the_order_given() {
    let mut engine = board();
    let map = engine
        .insert_placed(&scene_json(vec![
            named(box_at(0.0, 0.0, 10.0, 10.0), "second"),
            named(box_at(20.0, 0.0, 10.0, 10.0), "first"),
            // The id of something already there: the board keeps its own, and this one
            // gets another.
            named(box_at(40.0, 0.0, 10.0, 10.0), "there"),
        ]))
        .expect("placed");

    let authored: Vec<&str> = map.iter().map(|(from, _)| from.as_str()).collect();
    assert_eq!(authored, ["second", "first", "there"]);
    let board_ids = ids(&live(&engine));
    for (from, to) in &map {
        assert_ne!(from, to, "an authored id is never kept: it may be anyone's");
        assert!(board_ids.contains(to), "{to} is on the board");
    }
    assert_eq!(live(&engine).len(), 4, "and what was there is still there");
    assert_close(get(&engine, "there").x, 1000.0);
}

#[test]
fn an_arrow_to_a_shape_already_there_is_attached_to_it() {
    let mut engine = board();
    let mut arrow = named(
        connector(600.0, 1050.0, 900.0, 1050.0, DrawElementType::Arrow),
        "wire",
    );
    arrow.end_binding = Some("there".into());
    let map = engine
        .insert_placed(&scene_json(vec![arrow.clone()]))
        .expect("placed");

    let wire = get(&engine, &given(&map, "wire"));
    assert_eq!(wire.end_binding.as_deref(), Some("there"));
    // And run to the shape, as a bound end is: the authored end stopped 100 short of it.
    let points = wire.points.clone().expect("an arrow has points");
    let end_x = wire.x + points.last().expect("an end")[0];
    assert!(
        end_x > 950.0,
        "the end was left at {end_x}, where it was drawn, not run to the shape at 1000"
    );

    // The paste lets the same arrow go — which is the difference, and why this exists.
    let mut pasted = board();
    assert!(pasted.insert_json(&scene_json(vec![arrow]), None));
    let loose = live(&pasted)
        .into_iter()
        .find(|element| element.kind == DrawElementType::Arrow)
        .expect("pasted");
    assert_eq!(loose.end_binding, None);
}

#[test]
fn an_arrow_between_two_shapes_already_there_joins_them() {
    let mut engine = engine_with_measure(vec![
        named(filled(box_at(0.0, 0.0, 100.0, 60.0)), "left"),
        named(filled(box_at(400.0, 0.0, 100.0, 60.0)), "right"),
    ]);
    let mut arrow = named(
        connector(150.0, 30.0, 350.0, 30.0, DrawElementType::Arrow),
        "wire",
    );
    arrow.start_binding = Some("left".into());
    arrow.end_binding = Some("right".into());
    let map = engine
        .insert_placed(&scene_json(vec![arrow]))
        .expect("placed");

    let wire = get(&engine, &given(&map, "wire"));
    assert_eq!(wire.start_binding.as_deref(), Some("left"));
    assert_eq!(wire.end_binding.as_deref(), Some("right"));

    // Attached means it follows: move one shape and the arrow's end goes with it.
    engine.select(vec!["right".into()]);
    engine.nudge_selection(0.0, 300.0);
    let moved = get(&engine, &given(&map, "wire"));
    let end = moved.points.clone().expect("points");
    let end_y = moved.y + end.last().expect("an end")[1];
    assert!(
        end_y > 200.0,
        "the arrow's end stayed at {end_y} when its shape went to 300"
    );
}

#[test]
fn a_reference_to_nothing_is_let_go() {
    let mut engine = board();
    let mut arrow = named(
        connector(0.0, 0.0, 100.0, 0.0, DrawElementType::Arrow),
        "wire",
    );
    arrow.start_binding = Some("nobody".into());
    arrow.end_binding = Some("there".into());
    let map = engine
        .insert_placed(&scene_json(vec![arrow]))
        .expect("placed");
    let wire = get(&engine, &given(&map, "wire"));
    assert_eq!(wire.start_binding, None);
    assert_eq!(wire.end_binding.as_deref(), Some("there"));
}

#[test]
fn a_label_for_a_shape_already_there_becomes_its_label() {
    let mut engine = board();
    let map = engine
        .insert_placed(&scene_json(vec![label_for("there", "words", "API")]))
        .expect("placed");

    let label = get(&engine, &given(&map, "words"));
    let shape = get(&engine, "there");
    assert_eq!(label.container_id.as_deref(), Some("there"));
    assert_eq!(shape.bound_text_id.as_deref(), Some(label.id.as_str()));
    // Laid out by the engine, in the shape: it came with no size and no place.
    assert!(
        label.width > 0.0 && label.height > 0.0,
        "the label was never measured"
    );
    assert!(
        label.x > shape.x && label.x + label.width < shape.x + shape.width,
        "the label at {}..{} is not inside its shape",
        label.x,
        label.x + label.width
    );
    assert_eq!(label.text_align, Some(TextAlign::Center));
}

#[test]
fn a_shape_that_has_a_label_keeps_it_and_the_newcomer_is_a_text_of_its_own() {
    let mut engine = board();
    engine
        .insert_placed(&scene_json(vec![label_for("there", "first", "one")]))
        .expect("placed");
    let first = get(&engine, "there").bound_text_id.expect("labelled");

    let map = engine
        .insert_placed(&scene_json(vec![label_for("there", "second", "two")]))
        .expect("placed");
    assert_eq!(
        get(&engine, "there").bound_text_id.as_deref(),
        Some(first.as_str())
    );
    assert_eq!(get(&engine, &given(&map, "second")).container_id, None);
}

#[test]
fn shapes_and_their_labels_in_one_payload_are_as_a_paste_has_them() {
    let mut engine = board();
    let mut shape = named(box_at(0.0, 0.0, 200.0, 80.0), "box");
    shape.bound_text_id = Some("words".into());
    let map = engine
        .insert_placed(&scene_json(vec![
            shape,
            label_for("box", "words", "inside"),
        ]))
        .expect("placed");
    let shape = get(&engine, &given(&map, "box"));
    let label = get(&engine, &given(&map, "words"));
    assert_eq!(shape.bound_text_id.as_deref(), Some(label.id.as_str()));
    assert_eq!(label.container_id.as_deref(), Some(shape.id.as_str()));
    assert!(label.width > 0.0);
}

#[test]
fn is_one_step_of_undo_and_gives_back_what_it_touched() {
    let mut engine = board();
    engine
        .insert_placed(&scene_json(vec![
            named(box_at(0.0, 0.0, 10.0, 10.0), "a"),
            named(box_at(20.0, 0.0, 10.0, 10.0), "b"),
            label_for("there", "words", "API"),
        ]))
        .expect("placed");
    assert_eq!(live(&engine).len(), 4);

    engine.undo();
    let after = live(&engine);
    assert_eq!(after.len(), 1, "one undo takes the whole insert back");
    assert_eq!(
        after[0].bound_text_id, None,
        "and the shape is unlabelled again"
    );
}

#[test]
fn leaves_the_selection_and_the_tool_to_the_person() {
    let mut engine = board();
    engine.set_tool(DrawTool::Rectangle);
    engine.insert_placed(&scene_json(vec![named(box_at(0.0, 0.0, 10.0, 10.0), "a")]));
    assert_eq!(engine.get_tool(), DrawTool::Rectangle);

    engine.set_tool(DrawTool::Select);
    engine.select(vec!["there".into()]);
    engine.insert_placed(&scene_json(vec![named(box_at(0.0, 0.0, 10.0, 10.0), "b")]));
    assert_eq!(engine.get_selection(), vec!["there".to_string()]);
}

#[test]
fn asks_for_a_frame_and_tells_the_host() {
    let mut engine = board();
    engine.take_dirty();
    let _ = engine.drain_events();
    engine.insert_placed(&scene_json(vec![named(box_at(0.0, 0.0, 10.0, 10.0), "a")]));
    assert!(
        engine.take_dirty(),
        "nothing asked for the new shape to be painted"
    );
    let events = engine.drain_events();
    assert!(
        events.scene_delta.is_some() || events.scene_json.is_some(),
        "the host was not told, so nothing is saved and no peer sees it"
    );
}

#[test]
fn takes_nothing_it_cannot_read_and_changes_nothing_then() {
    let mut engine = board();
    for payload in [
        "",
        "not json",
        r#"{"type":"excalidraw","elements":[]}"#,
        r#"{"type":"osidraw","version":1,"elements":[]}"#,
        r#"{"type":"osidraw","version":1,"elements":[{"type":"rectangle"}]}"#,
    ] {
        assert_eq!(engine.insert_placed(payload), None, "{payload}");
    }
    assert_eq!(live(&engine).len(), 1);
    engine.undo();
    assert_eq!(live(&engine).len(), 1, "and it left no step behind");
}
