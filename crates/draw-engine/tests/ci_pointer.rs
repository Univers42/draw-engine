mod common;
use common::*;
use draw_engine::*;

#[test]
fn pointer_drag_rectangle() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(10.0, 10.0, false, false);
    engine.move_pointer(60.0, 50.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 1);
    assert_eq!(scene[0].kind, DrawElementType::Rectangle);
    assert_eq!(engine.get_tool(), DrawTool::Select);
}

#[test]
fn pointer_drag_ellipse() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Ellipse);
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(80.0, 70.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 1);
    assert_eq!(scene[0].kind, DrawElementType::Ellipse);
    assert_eq!(engine.get_tool(), DrawTool::Select);
}

#[test]
fn pointer_drag_diamond() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Diamond);
    engine.begin_pointer(30.0, 30.0, false, false);
    engine.move_pointer(90.0, 80.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 1);
    assert_eq!(scene[0].kind, DrawElementType::Diamond);
}

#[test]
fn pointer_click_without_drag_does_not_create_shape() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(50.0, 50.0, false, false);
    engine.end_pointer();
    assert!(engine.get_scene().is_empty());
}

#[test]
fn pointer_arrow_creates_and_binds() {
    let a = box_at(0.0, 0.0, 100.0, 60.0);
    let b = box_at(300.0, 0.0, 100.0, 60.0);
    let mut engine = engine_with_scene(vec![a.clone(), b.clone()]);
    engine.set_tool(DrawTool::Arrow);
    engine.begin_pointer(50.0, 30.0, false, false);
    engine.move_pointer(350.0, 30.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 3);
    let arrow = scene.last().unwrap();
    assert_eq!(arrow.start_binding.as_deref(), Some(a.id.as_str()));
    assert_eq!(arrow.end_binding.as_deref(), Some(b.id.as_str()));
}

/// Drawn across two shapes without attaching to either — binding is an arrow's business.
/// `ci_line_multipoint.rs` pins that rule and its arrow-shaped control.
#[test]
fn pointer_line_creates_without_binding() {
    let a = box_at(0.0, 0.0, 100.0, 60.0);
    let b = box_at(300.0, 0.0, 100.0, 60.0);
    let mut engine = engine_with_scene(vec![a.clone(), b.clone()]);
    engine.set_tool(DrawTool::Line);
    engine.begin_pointer(50.0, 30.0, false, false);
    engine.move_pointer(350.0, 30.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 3);
    let line = scene.last().unwrap();
    assert_eq!(line.kind, DrawElementType::Line);
}

/// A drag too short to have been meant leaves no *finished* element behind.
///
/// It used to leave nothing at all. Now a press and release that travels less than
/// `LINEAR_CLICK_PX` is read as a **click**, which starts a path taken point by point —
/// so what this asserts has moved from "the element is gone" to "the element is not
/// finished, and ending the gesture there throws it away". The thing being guarded
/// against is unchanged and is the only thing that ever mattered: a hand wobbling by a
/// pixel must not leave a one-pixel arrow on the board.
#[test]
fn pointer_connector_tiny_drag_starts_a_path_rather_than_an_element() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Arrow);
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(21.0, 20.0, false, false);
    engine.end_pointer();

    assert!(
        engine.linear_in_progress().is_some(),
        "the wobble should read as a click, which starts a path"
    );

    engine.finish_linear();
    assert!(
        engine.get_scene().is_empty(),
        "and a path of one point leaves nothing behind"
    );
}

#[test]
fn pointer_freedraw_single_point_is_a_dot() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.end_pointer();
    // Two points as good as in one place (`ci_pen_dot.rs`).
    let scene = engine.get_scene();
    assert_eq!(scene.len(), 1);
    assert_eq!(scene[0].points.as_ref().map(Vec::len), Some(2));
}

#[test]
fn pointer_freedraw_multiple_points_creates_element() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(10.0, 10.0, false, false);
    engine.move_pointer(20.0, 15.0, false, false);
    engine.move_pointer(30.0, 25.0, false, false);
    engine.end_pointer();

    let scene = engine.get_scene();
    assert_eq!(scene.len(), 1);
    assert_eq!(scene[0].kind, DrawElementType::Freedraw);
}

/// A click with the text tool makes text and opens the editor — on **release**.
///
/// It used to happen on press, and could not any more: pressing is also how a text *box*
/// starts, and which of the two a gesture was is only knowable once the pointer comes up.
/// So this test now does what a click actually is, rather than half of one.
/// `ci_text_box.rs` covers the other half of the fork.
#[test]
fn pointer_text_tool_click_creates_and_edits() {
    let mut engine = engine_with_measure(vec![]);
    engine.set_tool(DrawTool::Text);

    engine.begin_pointer(100.0, 100.0, false, false);
    assert!(
        engine.drain_events().text_edit.is_none(),
        "pressing alone cannot know whether this is a click or a drag"
    );

    engine.end_pointer();
    let events = engine.drain_events();
    assert!(events.text_edit.is_some());
    assert_eq!(engine.get_scene().len(), 1);
    assert_eq!(engine.get_tool(), DrawTool::Select);
}

#[test]
fn pointer_hand_tool_pans_camera() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Hand);
    engine.begin_pointer(50.0, 50.0, false, false);
    engine.move_pointer(80.0, 100.0, false, false);
    assert!(engine.in_motion());
    engine.end_pointer();
    assert_close(engine.camera.x, 30.0);
    assert_close(engine.camera.y, 50.0);
}

#[test]
fn pointer_select_tool_click_element() {
    // Filled, so a click in the middle lands on it: a transparent shape is hit only on
    // its outline. This test is about which tool does what, not about that rule.
    let rect = filled(box_at(20.0, 20.0, 60.0, 40.0));
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(40.0, 40.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection(), vec![rect.id]);
}

#[test]
fn pointer_select_tool_click_empty_canvas_clears_selection() {
    // Filled, so a click in the middle lands on it: a transparent shape is hit only on
    // its outline. This test is about which tool does what, not about that rule.
    let rect = filled(box_at(20.0, 20.0, 60.0, 40.0));
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id]);
    assert_eq!(engine.get_selection().len(), 1);

    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(500.0, 500.0, false, false);
    engine.end_pointer();
    assert!(engine.get_selection().is_empty());
}

#[test]
fn pointer_marquee_selects_objects_before_pointerup() {
    let first = filled(box_at(40.0, 40.0, 40.0, 40.0));
    let second = filled(box_at(120.0, 40.0, 40.0, 40.0));
    let outside = filled(box_at(260.0, 40.0, 40.0, 40.0));
    let mut engine = engine_with_scene(vec![first.clone(), second.clone(), outside]);
    engine.set_tool(DrawTool::Select);

    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(180.0, 100.0, false, false);

    // The button is still held here. The live band must already have selected both objects
    // inside it; waiting for `end_pointer` is the regression this test prevents.
    let mut selected = engine.get_selection();
    selected.sort();
    let mut expected = vec![first.id, second.id];
    expected.sort();
    assert_eq!(selected, expected);

    engine.end_pointer();
    let mut after_release = engine.get_selection();
    after_release.sort();
    assert_eq!(after_release, expected);
}

/// A hover with the selection tool changes the cursor and nothing on the board.
///
/// The oracle sets `CURSOR_TYPE.MOVE` over an element (`App.tsx@1118751f:8302-8327`) and
/// writes `hoveredElementIds` only while the element-link dialog is open
/// (`:8342-8367`); what it highlights "during the selection process" is what a marquee
/// has caught, button held (`:11307-11353`), which `pointer_marquee_selects_objects_before_pointerup`
/// pins. A frame drawn around whatever the pointer passes over is the selection's own
/// frame, so every shape crossed read as selected with nothing selected at all.
///
/// Asked of the dirty flag, because that is the whole of it: nothing is held, so the only
/// thing a hover could change is the picture.
#[test]
fn pointer_hover_with_the_select_tool_paints_nothing() {
    let shape = filled(box_at(40.0, 40.0, 40.0, 40.0));
    let mut engine = engine_with_scene(vec![shape]);
    engine.set_tool(DrawTool::Select);
    engine.take_dirty();

    engine.hover_pointer(60.0, 60.0);

    assert!(
        !engine.take_dirty(),
        "a hover over a shape asked for a frame: something is drawn for it"
    );
    assert!(engine.get_selection().is_empty());
    assert_eq!(engine.hover_cursor(60.0, 60.0), HoverCursor::Move);
}

#[test]
fn pointer_eraser_tool_deletes_clicked_element() {
    // Filled, so a click in the middle lands on it: a transparent shape is hit only on
    // its outline. This test is about which tool does what, not about that rule.
    let rect = filled(box_at(20.0, 20.0, 60.0, 40.0));
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.set_tool(DrawTool::Eraser);
    engine.begin_pointer(40.0, 40.0, false, false);
    engine.end_pointer();
    assert!(engine
        .get_scene()
        .iter()
        .any(|e| e.id == rect.id && e.is_deleted));
}

#[test]
fn pointer_eraser_tool_empty_click_is_noop() {
    let rect = box_at(20.0, 20.0, 60.0, 40.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.set_tool(DrawTool::Eraser);
    engine.begin_pointer(400.0, 400.0, false, false);
    engine.end_pointer();
    assert!(!engine.get_scene()[0].is_deleted);
}

#[test]
fn pointer_tool_resets_to_select_after_creation() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(10.0, 10.0, false, false);
    engine.move_pointer(50.0, 50.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_tool(), DrawTool::Select);
}
