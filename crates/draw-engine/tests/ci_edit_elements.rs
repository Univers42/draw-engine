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

// A size and a turn by id. The same rule as every edit above: each is the hand's own —
// a width is the drag of the right side, a height the drag of the bottom one, an angle
// the turn of the handle above the box — so the label, the arrows and the smallest a
// labelled shape may be are whatever those already are.

/// The top-left corner as it is seen, which a turn carries round the middle.
fn seen_corner(element: &DrawElement) -> Point {
    handle_world(element, HandleKind::Nw)
}

fn middle(element: &DrawElement) -> (f64, f64) {
    (
        element.x + element.width / 2.0,
        element.y + element.height / 2.0,
    )
}

#[test]
fn resizes_a_shape_exactly_as_dragging_its_corner_does() {
    let mut by_hand = board();
    by_hand.select(vec!["right".into()]);
    // The handle is drawn outside the corner it holds, and a press on the corner itself
    // is a move: the engine's `HANDLE_PX` and `ROTATE_GAP_PX`, as `ci_resize_object_snap`.
    let layout = HandleLayout::screen(8.0, 26.0, by_hand.camera.scale);
    let corner = selection_handles(&get(&by_hand, "right"), layout)
        .into_iter()
        .find(|handle| handle.kind == HandleKind::Se)
        .expect("the corner's handle is drawn");
    by_hand.begin_pointer(corner.x, corner.y, false, false);
    for step in 1..=4 {
        let t = f64::from(step) / 4.0;
        by_hand.move_pointer(corner.x + 100.0 * t, corner.y + 100.0 * t, false, false);
    }
    by_hand.end_pointer();
    by_hand.clear_selection();

    let mut by_id = board();
    let outcome = by_id
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "width": 300.0, "height": 200.0 },
        ])))
        .expect("edited");
    assert_eq!(outcome.edited, ["right"]);

    let right = get(&by_id, "right");
    assert_close(right.x, 500.0);
    assert_close(right.y, 0.0);
    assert_close(right.width, 300.0);
    assert_close(right.height, 200.0);
    assert_eq!(
        picture(&by_id),
        picture(&by_hand),
        "a size by id is not the size a hand gives: the arrow or a label went elsewhere"
    );
}

#[test]
fn resizes_one_side_and_leaves_the_other() {
    let mut engine = board();
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "width": 320.0 }]),
        ))
        .expect("edited");
    let right = get(&engine, "right");
    assert_close(right.width, 320.0);
    assert_close(right.height, 100.0);
    assert_close(right.x, 500.0);

    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "height": 40.0 }]),
        ))
        .expect("edited");
    let right = get(&engine, "right");
    assert_close(right.width, 320.0);
    assert_close(right.height, 40.0);
    assert_close(right.y, 0.0);
}

#[test]
fn keeps_a_label_in_the_middle_of_the_shape_it_resized() {
    let mut engine = board();
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "left", "width": 400.0, "height": 300.0 },
        ])))
        .expect("edited");
    let (cx, cy) = middle(&get(&engine, "left"));
    let (lx, ly) = middle(&get(&engine, "left-label"));
    assert_close(cx, 200.0);
    assert_close(cy, 150.0);
    assert_close(lx, cx);
    assert_close(ly, cy);
}

#[test]
fn a_text_wraps_at_the_width_it_is_given_and_scales_to_the_height() {
    // Measured by the test hook: a char is `size / 2` wide plus 4 a line, so "a note" at
    // 20px is 64 by 25, and "note" alone 44.
    let mut engine = board();
    let before = get(&engine, "note");
    assert_close(before.width, 64.0);
    engine
        .edit_elements(&edits(serde_json::json!([{ "id": "note", "width": 50.0 }])))
        .expect("edited");
    let wrapped = get(&engine, "note");
    assert_close(wrapped.width, 50.0);
    assert_close(wrapped.height, 50.0);
    assert_eq!(wrapped.font_size, before.font_size, "a width is not a font");
    assert_eq!(wrapped.original_text.as_deref(), Some("a note"));

    let mut engine = board();
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "note", "height": 50.0 }]),
        ))
        .expect("edited");
    let scaled = get(&engine, "note");
    assert_close(scaled.height, 50.0);
    assert_close(scaled.font_size.expect("a font"), 40.0);
}

#[test]
fn turns_a_shape_about_its_middle_and_its_label_with_it() {
    let mut engine = board();
    let before = get(&engine, "left");
    let outcome = engine
        .edit_elements(&edits(serde_json::json!([{ "id": "left", "angle": 90.0 }])))
        .expect("edited");
    assert_eq!(outcome.edited, ["left"]);
    let left = get(&engine, "left");
    assert_close(left.angle, std::f64::consts::FRAC_PI_2);
    assert_eq!(middle(&left), middle(&before), "a turn is about the middle");
    assert_close(
        get(&engine, "left-label").angle,
        std::f64::consts::FRAC_PI_2,
    );
    assert_eq!(
        get(&engine, "wire").start_binding.as_deref(),
        Some("left"),
        "a shape turned keeps its arrows"
    );

    // Any number of turns is one place on the dial.
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "left", "angle": -270.0 }]),
        ))
        .expect("edited");
    assert_close(get(&engine, "left").angle, std::f64::consts::FRAC_PI_2);
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "left", "angle": 720.0 }]),
        ))
        .expect("edited");
    assert_close(get(&engine, "left").angle, 0.0);
}

#[test]
fn a_turned_shape_resized_keeps_the_corner_that_is_seen() {
    let mut engine = board();
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "angle": 90.0 }]),
        ))
        .expect("edited");
    let corner = seen_corner(&get(&engine, "right"));
    engine
        .edit_elements(&edits(
            serde_json::json!([{ "id": "right", "width": 400.0 }]),
        ))
        .expect("edited");
    let right = get(&engine, "right");
    assert_close(right.width, 400.0);
    assert_close(right.height, 100.0);
    assert_point_close(seen_corner(&right), corner);
}

#[test]
fn an_arrow_turned_lets_go_of_its_shapes_as_a_hand_turning_it_does() {
    let mut engine = board();
    engine
        .edit_elements(&edits(serde_json::json!([{ "id": "wire", "angle": 45.0 }])))
        .expect("edited");
    let wire = get(&engine, "wire");
    assert_eq!(wire.start_binding, None);
    assert_eq!(wire.end_binding, None);
}

#[test]
fn a_move_a_size_and_a_turn_together_are_one_step() {
    let mut engine = board();
    let before = picture(&engine);
    engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "x": 600.0, "y": 300.0, "width": 240.0, "height": 160.0, "angle": 30.0 },
            { "id": "left", "width": 260.0 },
        ])))
        .expect("edited");
    let right = get(&engine, "right");
    assert_close(right.width, 240.0);
    assert_close(right.height, 160.0);
    assert_close(right.angle, 30.0_f64.to_radians());
    // Placed, then sized from the corner it was placed by, then turned about its middle.
    assert_eq!(middle(&right), (720.0, 380.0));

    engine.undo();
    assert_eq!(picture(&engine), before);
    assert_close(get(&engine, "right").angle, 0.0);
}

#[test]
fn skips_a_size_that_is_no_size_and_a_label_on_its_own() {
    let mut engine = board();
    let before = picture(&engine);
    let outcome = engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "right", "width": 0.0 },
            { "id": "right", "height": -40.0 },
            { "id": "left-label", "width": 300.0 },
            { "id": "left-label", "angle": 45.0 },
        ])))
        .expect("read");
    assert_eq!(outcome.edited, Vec::<String>::new());
    assert_eq!(outcome.skipped.len(), 4);
    assert_eq!(picture(&engine), before);
    assert_close(get(&engine, "left-label").angle, 0.0);

    // And what is not a number is not read at all.
    assert!(engine
        .edit_elements(r#"{"edits":[{"id":"right","width":"wide"}]}"#)
        .is_none());
}

// ------------------------------------------------------------------- how it is played

/// A thing's entrance and its scene's rhythm, said by id: what the Enter and the Scene
/// rows write, as one step, and the person's selection still theirs.
#[test]
fn says_how_a_thing_enters_and_how_its_scene_is_played() {
    let frame = |id: &str, y: f64| {
        let area = Geometry {
            x: 0.0,
            y,
            width: 400.0,
            height: 300.0,
        };
        named(create_element_default(DrawElementType::Frame, area), id)
    };
    let mut card = named(filled(box_at(40.0, 40.0, 80.0, 60.0)), "card");
    card.frame_id = Some("one".into());
    let mut engine = engine_with_scene(vec![card, frame("one", 0.0), frame("two", 400.0)]);
    engine.select(vec!["two".into()]);

    let done = engine
        .edit_elements(&edits(serde_json::json!([
            { "id": "card", "enter": { "kind": "wipe", "from": "top", "stay": 800 } },
            { "id": "one", "scene": { "step": 2, "enter": "cut", "hold": 300, "pen": "right" } },
            { "id": "one", "enter": { "kind": "cut" } },
            { "id": "card", "scene": { "step": 2 } },
        ])))
        .expect("it reads");
    assert_eq!(done.edited, ["card", "one"]);
    assert_eq!(
        done.skipped,
        ["one", "card"],
        "a frame does not come in, and only a frame is a scene"
    );

    let as_json = |id: &str| serde_json::to_value(get(&engine, id)).expect("an element");
    assert_eq!(
        as_json("card")["enter"],
        serde_json::json!({ "kind": "wipe", "from": "top" })
    );
    assert_eq!(
        as_json("card")["leave"],
        serde_json::json!({ "kind": "cut", "stay": 800 })
    );
    assert_eq!(
        as_json("one")["scene"],
        serde_json::json!({ "hold": 300, "step": 2, "enter": "cut", "pen": "right" })
    );
    assert_eq!(
        as_json("two")["scene"],
        serde_json::json!({ "pen": "right" }),
        "one hand draws the whole film"
    );
    assert_eq!(engine.get_selection(), ["two"]);

    engine.undo();
    let undone = get(&engine, "card");
    assert!(undone.enter.is_none() && undone.leave.is_none(), "one step");
    assert!(get(&engine, "two").scene.is_none());

    engine.redo();
    let back = serde_json::json!([
        { "id": "card", "enter": { "stay": -1 } },
        { "id": "one", "scene": { "step": 0, "pen": "none" } },
    ]);
    engine.edit_elements(&edits(back)).expect("it reads");
    assert!(get(&engine, "card").leave.is_none(), "it stays to the end");
    let scene = get(&engine, "one")
        .scene
        .expect("its hold is still its own");
    assert_eq!((scene.step, scene.pen), (None, None));
}

/// A frame given its size by number settles what it holds as one resized by hand does
/// (`Stats/Dimension.tsx@1118751f:200-216`): it keeps what it crosses, and takes in what it grew
/// over. The second half is a guard: nothing else settles a frame here.
#[test]
fn a_frame_sized_by_number_keeps_a_child_it_crosses() {
    let frame = named(frame_at_origin(400.0), "scene");
    let mut child = named(filled(box_at(100.0, 50.0, 100.0, 60.0)), "child");
    child.frame_id = Some("scene".into());
    let loose = named(filled(box_at(450.0, 50.0, 60.0, 60.0)), "loose");
    let mut engine = engine_with_scene(vec![child, loose, frame]);

    engine.edit_elements(&edits(serde_json::json!([{ "id": "scene", "width": 150 }])));
    assert_close(get(&engine, "scene").width, 150.0);
    assert_eq!(get(&engine, "child").frame_id.as_deref(), Some("scene"));

    engine.edit_elements(&edits(serde_json::json!([{ "id": "scene", "width": 600 }])));
    assert_eq!(get(&engine, "child").frame_id.as_deref(), Some("scene"));
    assert_eq!(get(&engine, "loose").frame_id.as_deref(), Some("scene"));
}

/// And a thing sized or turned by number is in the frame it was in, as one resized by hand is
/// (`App.tsx@1118751f:12096-12102`): it neither leaves for sticking out nor joins for fitting.
#[test]
fn a_thing_sized_or_turned_by_number_changes_no_frame() {
    let frame = named(frame_at_origin(400.0), "scene");
    let mut child = named(filled(box_at(300.0, 50.0, 60.0, 60.0)), "child");
    child.frame_id = Some("scene".into());
    let loose = named(filled(box_at(300.0, 200.0, 200.0, 20.0)), "loose");
    let mut engine = engine_with_scene(vec![child, loose, frame]);

    engine.edit_elements(&edits(serde_json::json!([
        { "id": "child", "width": 200 },
        { "id": "loose", "width": 50 },
    ])));
    assert_close(get(&engine, "child").width, 200.0);
    assert_eq!(get(&engine, "child").frame_id.as_deref(), Some("scene"));
    assert_close(get(&engine, "loose").width, 50.0);
    assert_eq!(get(&engine, "loose").frame_id, None);

    engine.edit_elements(&edits(serde_json::json!([{ "id": "loose", "angle": 90 }])));
    assert_eq!(get(&engine, "loose").frame_id, None);
}

#[test]
fn says_which_video_a_scene_is_in_and_an_empty_name_takes_it_out() {
    let mut engine = engine_with_scene(vec![named(frame_at_origin(100.0), "one")]);
    for (value, expected) in [
        (serde_json::json!(" A "), Some("A")),
        (serde_json::Value::Null, Some("A")),
        (serde_json::json!(""), None),
    ] {
        engine
            .edit_elements(&edits(
                serde_json::json!([{"id":"one","scene":{"film":value}}]),
            ))
            .unwrap();
        assert_eq!(get(&engine, "one").film.as_deref(), expected);
    }
}
