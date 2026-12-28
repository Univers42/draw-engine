//! `edit_elements`: what is on the board changed by a program that names it by id — an AI
//! through the app's link — as one step of the person's undo, with their selection left
//! exactly as it was.
//!
//! Every edit the engine has works on the selection and commits a step of its own. That is
//! how a hand edits: one thing held, one change. A program that read ids off the board
//! wants to say "move these four, recolour that one, delete those two" and have the person
//! see one change they can take back with one Ctrl+Z — without their own selection being
//! swapped out from under them while they work.
//!
//! So each edit here is the engine's own, done as the selection does it — a move carries
//! the label and re-routes the bound arrows as `nudge_selection` does, a restyle is
//! `apply_style`, a new text is `set_element_text`, a delete is `delete_selection` — with
//! the steps held until the end and the selection put back. Nothing is re-implemented, so
//! nothing here can drift from what the same edit does under a hand.
//!
//! No oracle: Excalidraw's nearest is `updateScene`, which replaces elements wholesale
//! and leaves bindings and labels to the caller.

mod common;
use common::*;
use draw_engine::*;

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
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

/// What is on the board, as a person sees it: where, what it says, what colour. Not the
/// stamps under it, which a step of undo moves on like any other change.
fn picture(engine: &DrawEngine) -> Vec<String> {
    let mut seen: Vec<String> = live(engine)
        .iter()
        .map(|el| {
            format!(
                "{} {:.1},{:.1} {:.1}x{:.1} {:?} {} {} {:?}>{:?}",
                el.id,
                el.x,
                el.y,
                el.width,
                el.height,
                el.text,
                el.stroke_color,
                el.background_color,
                el.start_binding,
                el.end_binding
            )
        })
        .collect();
    seen.sort();
    seen
}

fn edits(value: serde_json::Value) -> String {
    serde_json::json!({ "edits": value }).to_string()
}

/// Two labelled boxes and an arrow from the first to the second, and a free text.
fn board() -> DrawEngine {
    let mut left = named(filled(box_at(0.0, 0.0, 200.0, 100.0)), "left");
    left.bound_text_id = Some("left-label".into());
    let mut label = named(text_at(0.0, 0.0, 0.0, 0.0), "left-label");
    label.container_id = Some("left".into());
    label.text = Some("Left".into());
    label.original_text = label.text.clone();
    let right = named(filled(box_at(500.0, 0.0, 200.0, 100.0)), "right");
    let mut wire = named(
        connector(200.0, 50.0, 500.0, 50.0, DrawElementType::Arrow),
        "wire",
    );
    wire.start_binding = Some("left".into());
    wire.end_binding = Some("right".into());
    let mut note = named(text_at(0.0, 400.0, 0.0, 0.0), "note");
    note.text = Some("a note".into());
    note.original_text = note.text.clone();
    let mut engine = engine_with_measure(vec![]);
    let json = serde_json::json!({
        "type": "osidraw", "version": 1, "elements": [left, label, right, wire, note],
    })
    .to_string();
    assert!(engine.load_scene(&json));
    // A loaded scene is taken as it is, and this one was written by hand: its texts have
    // no size and its arrow stops at the shapes' boxes. Settled the way the engine settles
    // them, so that what a test sees move is what its edit moved.
    engine.set_element_text("left-label", "Left");
    engine.set_element_text("note", "a note");
    engine.select(vec!["right".into()]);
    engine.nudge_selection(0.0, 0.0);
    engine.clear_selection();
    engine
}

fn end_of(arrow: &DrawElement) -> (f64, f64) {
    let last = arrow
        .points
        .as_ref()
        .and_then(|points| points.last().copied())
        .expect("an end");
    (arrow.x + last[0], arrow.y + last[1])
}

#[test]
fn moves_a_shape_to_where_it_is_told_with_its_label_and_its_arrows() {
    let mut engine = board();
    let label_before = get(&engine, "left-label");
    let outcome = engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "x": 500.0, "y": 600.0 }]),
        ))
        .expect("edited");
    assert_eq!(outcome.edited, ["right"]);

    let right = get(&engine, "right");
    assert_close(right.x, 500.0);
    assert_close(right.y, 600.0);
    let (_, end_y) = end_of(&get(&engine, "wire"));
    assert!(
        end_y > 500.0,
        "the arrow's end stayed at {end_y}: it did not follow its shape"
    );

    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "left", "x": 40.0, "y": 30.0 }]),
        ))
        .expect("edited");
    let label = get(&engine, "left-label");
    assert_close(label.x - label_before.x, 40.0);
    assert_close(label.y - label_before.y, 30.0);
}

#[test]
fn moves_along_one_axis_when_only_one_is_given() {
    let mut engine = board();
    engine
        .edit_elements(&edits(serde_json::json!([{ "id": "right", "y": 250.0 }])))
        .expect("edited");
    let right = get(&engine, "right");
    assert_close(right.x, 500.0);
    assert_close(right.y, 250.0);
}

#[test]
fn restyles_by_id_and_leaves_the_persons_next_style_alone() {
    let mut engine = board();
    let next = engine.get_next_style();
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "style": { "strokeColor": "#e03131", "backgroundColor": "#ffc9c9" } },
        ])))
        .expect("edited");
    let right = get(&engine, "right");
    assert_eq!(right.stroke_color, "#e03131");
    assert_eq!(right.background_color, "#ffc9c9");
    assert_eq!(
        get(&engine, "left").stroke_color,
        get(&board(), "left").stroke_color
    );
    // What the person draws next is theirs to choose, not what a program last painted.
    assert_eq!(engine.get_next_style(), next);
}

#[test]
fn rewrites_a_text_and_a_shapes_label_through_the_shape() {
    let mut engine = board();
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "note", "text": "a longer note than before" },
            { "id": "left", "text": "Renamed" },
        ])))
        .expect("edited");
    let note = get(&engine, "note");
    assert_eq!(note.text.as_deref(), Some("a longer note than before"));
    assert!(
        note.width > get(&board(), "note").width,
        "the note was not measured again"
    );
    assert_eq!(get(&engine, "left-label").text.as_deref(), Some("Renamed"));
}

#[test]
fn deletes_by_id_and_lets_its_arrows_go() {
    let mut engine = board();
    let outcome = engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "delete": true }]),
        ))
        .expect("edited");
    assert_eq!(outcome.deleted, ["right"]);
    let after = live(&engine);
    assert!(after.iter().all(|element| element.id != "right"));
    let wire = get(&engine, "wire");
    assert_eq!(
        wire.end_binding, None,
        "the arrow is still tied to a shape that is gone"
    );
    assert_eq!(wire.start_binding.as_deref(), Some("left"));
}

#[test]
fn is_one_step_of_undo_however_many_edits_it_holds() {
    let mut engine = board();
    let before = picture(&engine);
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "x": 900.0, "y": 300.0, "style": { "strokeColor": "#1971c2" } },
            { "id": "left", "text": "Renamed", "x": -100.0 },
            { "id": "note", "delete": true },
        ])))
        .expect("edited");
    assert_ne!(picture(&engine), before);

    engine.undo();
    assert_eq!(
        picture(&engine),
        before,
        "one undo did not take every edit back"
    );
    engine.redo();
    assert_close(get(&engine, "right").x, 900.0);
    assert_eq!(get(&engine, "left-label").text.as_deref(), Some("Renamed"));
    assert!(live(&engine).iter().all(|element| element.id != "note"));
}

#[test]
fn leaves_the_selection_as_it_found_it() {
    let mut engine = board();
    engine.select(vec!["left".into(), "note".into()]);
    engine
        .edit_elements(&edits(serde_json::json!([{ "id": "right", "x": 800.0 }])))
        .expect("edited");
    let mut held = engine.get_selection();
    held.sort();
    assert_eq!(held, ["left", "note"]);

    // Less what the edit took away.
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "note", "delete": true }]),
        ))
        .expect("edited");
    assert_eq!(engine.get_selection(), ["left"]);

    engine.clear_selection();
    engine
        .edit_elements(&edits(serde_json::json!([{ "id": "right", "x": 700.0 }])))
        .expect("edited");
    assert!(engine.get_selection().is_empty());
}

#[test]
fn skips_what_it_may_not_touch_and_does_the_rest() {
    let mut engine = board();
    engine.select(vec!["right".into()]);
    engine.toggle_lock_selection();
    engine.clear_selection();
    let outcome = engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "x": 900.0 },
            { "id": "nobody", "x": 1.0 },
            { "id": "left-label", "x": 5.0 },
            { "id": "left", "x": 10.0 },
        ])))
        .expect("edited");
    assert_eq!(outcome.edited, ["left"]);
    // Locked, unknown, and a label — which moves with its shape and not on its own.
    assert_eq!(outcome.skipped, ["right", "nobody", "left-label"]);
    assert_close(get(&engine, "right").x, 500.0);
    assert_close(get(&engine, "left").x, 10.0);
}

#[test]
fn does_nothing_while_the_person_is_in_the_middle_of_a_gesture() {
    let mut engine = board();
    let before = picture(&engine);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(900.0, 500.0, false, false);
    engine.move_pointer(950.0, 550.0, false, false);
    assert_eq!(
        engine.edit_elements(&edits(serde_json::json!([{ "id": "right", "x": 900.0 }]))),
        None
    );
    engine.end_pointer();
    assert_eq!(picture(&engine), before);
}

#[test]
fn takes_nothing_it_cannot_read_and_leaves_no_step() {
    let mut engine = board();
    let before = picture(&engine);
    for payload in [
        "",
        "not json",
        "{}",
        r#"{"edits":[]}"#,
        r#"{"edits":[{"x":1}]}"#,
    ] {
        assert_eq!(engine.edit_elements(payload), None, "{payload}");
    }
    // Edits that name nothing there change nothing, and say so.
    let outcome = engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "nobody", "delete": true }]),
        ))
        .expect("read");
    assert_eq!(outcome.skipped, ["nobody"]);
    assert_eq!(picture(&engine), before);
    engine.undo();
    assert_eq!(
        picture(&engine),
        before,
        "an edit that changed nothing left a step"
    );
}

#[test]
fn tells_the_host_once_and_asks_for_a_frame() {
    let mut engine = board();
    engine.take_dirty();
    let _ = engine.drain_events();
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "x": 900.0 },
            { "id": "left", "style": { "strokeColor": "#2f9e44" } },
        ])))
        .expect("edited");
    assert!(engine.take_dirty());
    let events = engine.drain_events();
    let delta = events
        .scene_delta
        .expect("the host is told what changed, as a delta");
    let changed: std::collections::HashSet<&str> = delta
        .updated
        .iter()
        .map(|element| element.id.as_str())
        .collect();
    assert!(changed.contains("right") && changed.contains("left"));
}
