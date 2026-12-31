//! Frames.
//!
//! A frame is an area, not a set: what it takes in is judged by where things are, when it is
//! drawn or resized and when a thing is dragged, and by nothing else. What it holds is
//! remembered in between, so a thing that sticks out of it stays its child and is cut off at
//! its edge, and no other frame's gesture takes it away.

mod common;
use common::*;
use draw_engine::*;

fn frame_at(x: f64, y: f64, width: f64, height: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y,
            width,
            height,
        },
    );
    frame.name = Some("Frame 1".to_string());
    frame
}

/// A frame drawn by dragging from one corner to the other, through the engine.
fn draw_frame(engine: &mut DrawEngine, x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    engine.set_tool(DrawTool::Frame);
    engine.begin_pointer(x1, y1, false, false);
    engine.move_pointer(x2, y2, false, false);
    engine.end_pointer();
    engine
        .get_scene()
        .into_iter()
        .rev()
        .find(|el| is_frame(el) && !el.is_deleted)
        .map(|el| el.id)
        .expect("no frame was created")
}

fn child_frame_of(engine: &DrawEngine, id: &str) -> Option<String> {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .and_then(|el| el.frame_id)
}

// ------------------------------------------------------------------- containment

#[test]
fn a_frame_takes_what_lies_wholly_inside_it() {
    let frame = frame_at(0.0, 0.0, 400.0, 300.0);
    let inside = box_at(50.0, 50.0, 100.0, 80.0);
    let outside = box_at(500.0, 50.0, 100.0, 80.0);

    assert!(element_in_frame_bounds(&inside, &frame));
    assert!(!element_in_frame_bounds(&outside, &frame));
    let taken = taken_in_by([&inside, &outside].into_iter(), &frame);
    assert_eq!(taken, vec![inside.id.clone()]);
}

#[test]
fn an_element_hanging_over_the_edge_is_not_captured() {
    // Containment rather than overlap, and this is the case that makes the difference.
    // Capture is silent — nothing asks first — so a rule that swept in everything a
    // frame merely touched would adopt the neighbouring diagram the moment you drew one.
    let frame = frame_at(0.0, 0.0, 400.0, 300.0);
    let straddling = box_at(350.0, 50.0, 200.0, 80.0);

    assert!(!element_in_frame_bounds(&straddling, &frame));
    assert!(element_intersects_frame(&straddling, &frame));
    assert!(element_overlaps_frame(&straddling, &frame));
    assert!(taken_in_by([&straddling].into_iter(), &frame).is_empty());
}

#[test]
fn an_element_big_enough_to_swallow_the_frame_counts_as_overlapping() {
    // A background rectangle behind a frame contains it without ever crossing its
    // border, so neither of the other two tests would notice it.
    let frame = frame_at(100.0, 100.0, 200.0, 150.0);
    let backdrop = box_at(0.0, 0.0, 800.0, 600.0);

    assert!(element_contains_frame(&backdrop, &frame));
    assert!(!element_intersects_frame(&backdrop, &frame));
    assert!(element_overlaps_frame(&backdrop, &frame));
}

#[test]
fn a_diagonal_line_is_judged_by_its_path_and_not_by_its_box() {
    // The reason intersection is tested against outlines. A diagonal from the top-left
    // to the bottom-right of the board has a bounding box covering almost everything,
    // and a frame tucked into a corner it passes nowhere near would look like a hit.
    let frame = frame_at(600.0, 20.0, 120.0, 90.0);
    let diagonal = connector(0.0, 0.0, 800.0, 600.0, DrawElementType::Line);

    let boxes_overlap = {
        let f = element_rotated_bounds(&frame);
        let l = element_rotated_bounds(&diagonal);
        f.min_x <= l.max_x && f.max_x >= l.min_x && f.min_y <= l.max_y && f.max_y >= l.min_y
    };
    assert!(boxes_overlap, "the test is pointless unless the boxes do");
    assert!(!element_intersects_frame(&diagonal, &frame));
}

#[test]
fn a_rotated_element_is_judged_by_the_room_it_actually_takes() {
    // Turned 45 degrees, a wide flat rectangle reaches further vertically than its
    // unrotated height, and can poke out of a frame that would otherwise hold it.
    let frame = frame_at(0.0, 0.0, 200.0, 60.0);
    let mut flat = box_at(20.0, 10.0, 160.0, 30.0);
    assert!(element_in_frame_bounds(&flat, &frame), "upright it fits");

    flat.angle = std::f64::consts::FRAC_PI_4;
    assert!(
        !element_in_frame_bounds(&flat, &frame),
        "turned, it reaches past the frame but was still counted as inside"
    );
}

#[test]
fn a_frame_never_holds_another_frame() {
    // Nested frames are out of scope, and silently adopting one would produce a child
    // that moves its own parent.
    let outer = frame_at(0.0, 0.0, 800.0, 600.0);
    let inner = frame_at(100.0, 100.0, 200.0, 150.0);
    let shape = box_at(120.0, 120.0, 40.0, 40.0);

    let captured = taken_in_by([&inner, &shape].into_iter(), &outer);
    assert_eq!(captured, vec![shape.id.clone()]);
}

#[test]
fn a_bound_label_is_not_captured_on_its_own() {
    // The label belongs to its container, which carries membership for both. Capturing
    // it separately would let a frame own a label whose shape lives outside it.
    let frame = frame_at(0.0, 0.0, 400.0, 300.0);
    let mut label = text_at(50.0, 50.0, 60.0, 20.0);
    label.container_id = Some("some-shape".to_string());

    assert!(taken_in_by([&label].into_iter(), &frame).is_empty());
}

// -------------------------------------------------------------------- the tool

#[test]
fn drawing_a_frame_over_existing_work_adopts_it() {
    let inside = box_at(60.0, 60.0, 80.0, 60.0);
    let outside = box_at(600.0, 60.0, 80.0, 60.0);
    let (inside_id, outside_id) = (inside.id.clone(), outside.id.clone());
    let mut engine = engine_with_scene(vec![inside, outside]);

    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    assert_eq!(
        child_frame_of(&engine, &inside_id).as_deref(),
        Some(frame_id.as_str())
    );
    assert_eq!(child_frame_of(&engine, &outside_id), None);
}

#[test]
fn a_frame_that_was_barely_dragged_is_discarded() {
    // Drawn by dragging, so a click that moved a couple of pixels is a click. Left
    // behind, it would capture nothing and be nearly impossible to grab again.
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Frame);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.move_pointer(103.0, 102.0, false, false);
    engine.end_pointer();

    assert!(engine.get_scene().iter().all(|el| el.is_deleted));
}

#[test]
fn a_frame_takes_no_style_from_the_current_settings() {
    // A frame is a boundary, not a drawing. Tinted with whatever colour you last used it
    // would read as a rectangle someone drew, which is exactly what it must not look
    // like.
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(stroke_patch("#e03131"));

    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 300.0, 200.0);
    let frame = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == frame_id)
        .expect("frame vanished");

    assert_eq!(frame.stroke_color, FRAME_STROKE);
    assert_eq!(frame.stroke_width, FRAME_STROKE_WIDTH);
    assert_eq!(frame.roughness, 0.0);
    assert_eq!(frame.roundness, Some(FRAME_RADIUS));
}

#[test]
fn a_new_frame_is_named_after_the_highest_number_already_used() {
    // Numbered from the highest existing rather than from the count, so deleting
    // "Frame 2" of three does not produce a second "Frame 3".
    let mut one = frame_at(0.0, 0.0, 10.0, 10.0);
    one.name = Some("Frame 1".into());
    let mut three = frame_at(0.0, 0.0, 10.0, 10.0);
    three.name = Some("Frame 3".into());

    assert_eq!(default_frame_name([&one, &three].into_iter()), "Frame 4");
    assert_eq!(default_frame_name(std::iter::empty()), "Frame 1");
}

#[test]
fn an_oddly_named_frame_does_not_confuse_the_numbering() {
    let mut renamed = frame_at(0.0, 0.0, 10.0, 10.0);
    renamed.name = Some("Architecture".into());
    assert_eq!(default_frame_name([&renamed].into_iter()), "Frame 1");
}

// ------------------------------------------------------------------- dragging

#[test]
fn moving_a_frame_carries_what_it_holds() {
    let child = box_at(60.0, 60.0, 80.0, 60.0);
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.set_tool(DrawTool::Select);
    engine.select(vec![frame_id.clone()]);
    // Grab the frame by its edge, which is the only part of it that is not a hole.
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(120.0, 70.0, false, false);
    engine.end_pointer();

    let moved = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == child_id)
        .expect("child vanished");
    assert_close(moved.x, 160.0);
    assert_close(moved.y, 110.0);
    assert_eq!(moved.frame_id.as_deref(), Some(frame_id.as_str()));
}

#[test]
fn dragging_an_element_out_of_a_frame_ends_its_membership() {
    // Filled, because it is dragged by its middle and a transparent shape is hollow to
    // the hit test — grabbing one there starts a marquee, exactly as on a real board.
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(
        child_frame_of(&engine, &child_id).as_deref(),
        Some(frame_id.as_str())
    );

    engine.set_tool(DrawTool::Select);
    engine.select(vec![child_id.clone()]);
    engine.begin_pointer(100.0, 90.0, false, false);
    engine.move_pointer(700.0, 90.0, false, false);
    engine.end_pointer();

    assert_eq!(child_frame_of(&engine, &child_id), None);
}

#[test]
fn dragging_an_element_into_a_frame_starts_it() {
    let stray = filled(box_at(600.0, 60.0, 80.0, 60.0));
    let stray_id = stray.id.clone();
    let mut engine = engine_with_scene(vec![stray]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(child_frame_of(&engine, &stray_id), None);

    engine.set_tool(DrawTool::Select);
    engine.select(vec![stray_id.clone()]);
    engine.begin_pointer(640.0, 90.0, false, false);
    engine.move_pointer(140.0, 120.0, false, false);
    engine.end_pointer();

    assert_eq!(
        child_frame_of(&engine, &stray_id).as_deref(),
        Some(frame_id.as_str())
    );
}

#[test]
fn an_element_half_out_of_a_frame_does_not_belong_to_it() {
    // The same containment rule as capture, applied while dragging. Dropping something
    // across a frame's edge is ambiguous, and Excalidraw resolves it as "out".
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.set_tool(DrawTool::Select);
    engine.select(vec![child_id.clone()]);
    engine.begin_pointer(100.0, 90.0, false, false);
    engine.move_pointer(400.0, 90.0, false, false);
    engine.end_pointer();

    assert_eq!(child_frame_of(&engine, &child_id), None);
}

// -------------------------------------------------------------------- deleting

#[test]
fn deleting_a_frame_keeps_what_it_held() {
    // This pinned the opposite — the child went with its frame — under a comment that
    // claimed Excalidraw's behaviour. The oracle keeps the children, clears their frame
    // and selects them (`actionDeleteSelected.tsx@1118751f:115-122`, pinned by
    // `actionDeleteSelected.test.tsx@1118751f:11`): the frame goes, the work in it does not.
    let child = box_at(60.0, 60.0, 80.0, 60.0);
    let bystander = box_at(600.0, 60.0, 80.0, 60.0);
    let (child_id, bystander_id) = (child.id.clone(), bystander.id.clone());
    let mut engine = engine_with_scene(vec![child, bystander]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.select(vec![frame_id.clone()]);
    engine.delete_selection();

    let scene = engine.get_scene();
    let gone = |id: &str| {
        scene
            .iter()
            .find(|el| el.id == id)
            .is_none_or(|el| el.is_deleted)
    };
    assert!(gone(&frame_id), "the frame survived");
    assert!(!gone(&child_id), "the child went with its frame");
    assert_eq!(child_frame_of(&engine, &child_id), None);
    assert_eq!(engine.get_selection(), vec![child_id]);
    assert!(
        !gone(&bystander_id),
        "an element outside the frame was deleted"
    );
}

// -------------------------------------------------------------------- painting

#[test]
fn only_the_children_that_stick_out_are_clipped() {
    // Clipping costs a path per element per frame. A child wholly inside has nothing to
    // clip, so paying for it would be pure waste — and the difference is invisible.
    let frame = frame_at(0.0, 0.0, 400.0, 300.0);
    let tucked_in = box_at(50.0, 50.0, 100.0, 80.0);
    let straddling = box_at(350.0, 50.0, 200.0, 80.0);
    let backdrop = box_at(-100.0, -100.0, 900.0, 700.0);

    assert!(!needs_frame_clip(&tucked_in, &frame));
    assert!(needs_frame_clip(&straddling, &frame));
    assert!(needs_frame_clip(&backdrop, &frame));
}

/// A scene, and a sign of it that sticks out to the right.
fn sticking_out() -> (DrawElement, DrawElement) {
    let mut frame = frame_at(0.0, 0.0, 400.0, 300.0);
    frame.id = "scene".into();
    let mut sign = box_at(350.0, 50.0, 600.0, 80.0);
    sign.id = "sign".into();
    sign.frame_id = Some("scene".into());
    (frame, sign)
}

#[test]
fn what_sticks_out_of_a_scene_is_cut_off_with_the_scene_out_of_the_window() {
    let (frame, sign) = sticking_out();
    let mut engine = engine_with_scene(vec![sign, frame.clone()]);
    engine.set_viewport(300.0, 300.0, 1.0);
    engine.camera = Camera {
        x: -600.0,
        y: 0.0,
        scale: 1.0,
    };
    let view = engine.paint_view();
    assert_eq!(view.elements.len(), 1, "the sign alone is in the window");
    assert_eq!(
        view.frame_clips.get("sign"),
        Some(&frame_clip_bounds(&frame))
    );
    assert!(
        view.frame_names.is_empty(),
        "a scene out of sight has no name"
    );
    // Nor for a colour picked there, where all there is is the paper.
    let sampled = engine.sample_view(150.0, 90.0, &[]);
    assert!(sampled.frame_clips.contains_key("sign"));
}

#[test]
fn only_what_is_painted_is_given_an_edge() {
    let (frame, sign) = sticking_out();
    let mut under = sign.clone();
    under.id = "under".into();
    under.y = 250.0;
    let mut engine = engine_with_scene(vec![sign, under, frame]);
    engine.set_viewport(300.0, 100.0, 1.0);
    engine.camera = Camera {
        x: -300.0,
        y: -40.0,
        scale: 1.0,
    };
    let clipped: Vec<String> = engine.paint_view().frame_clips.into_keys().collect();
    assert_eq!(
        clipped,
        ["sign"],
        "the scene is in the window, the other is not"
    );
}

#[test]
fn a_frames_name_sits_above_it_rather_than_inside() {
    // Inside, the name would be drawn over the frame's contents and clipped along with
    // them — a label you cannot read once the frame is full.
    let frame = frame_at(100.0, 200.0, 400.0, 300.0);
    let anchor = frame_name_anchor(&frame);

    assert_close(anchor.x, 100.0);
    assert!(anchor.y < 200.0, "the name was placed inside the frame");
    assert_close(anchor.y, 200.0 - FRAME_NAME_OFFSET_Y);
}

#[test]
fn the_paint_view_carries_a_name_and_a_clip_for_every_frame() {
    let straddling = filled(box_at(350.0, 50.0, 200.0, 80.0));
    let straddling_id = straddling.id.clone();
    let mut engine = engine_with_scene(vec![straddling]);
    engine.set_viewport(1200.0, 900.0, 1.0);
    draw_frame(&mut engine, 0.0, 0.0, 400.0, 300.0);

    // Nudge the straddling element so it is a child that pokes out. Drawing the frame
    // over it would not have captured it, so it has to be put there deliberately.
    engine.set_tool(DrawTool::Select);
    engine.select(vec![straddling_id.clone()]);
    engine.begin_pointer(400.0, 90.0, false, false);
    engine.move_pointer(200.0, 90.0, false, false);
    engine.end_pointer();

    let view = engine.paint_view();
    assert_eq!(view.frame_names.len(), 1, "the frame has no name to paint");
    assert_eq!(view.frame_names[0].1, "Frame 1");
}

// -------------------------------------------------------------------- the tool table

#[test]
fn the_frame_is_reachable_by_its_own_key() {
    assert_eq!(tool_for_key("f"), Some(DrawTool::Frame));
    assert_eq!(tool_for_key("F"), Some(DrawTool::Frame));
}

#[test]
fn undo_puts_a_moved_frame_and_its_children_back_together() {
    // One history entry for the whole gesture. If the children were moved outside the
    // move interaction they would land in their own entry, and one undo would tear the
    // frame away from its contents.
    let child = box_at(60.0, 60.0, 80.0, 60.0);
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.set_tool(DrawTool::Select);
    engine.select(vec![frame_id.clone()]);
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(320.0, 20.0, false, false);
    engine.end_pointer();

    engine.undo();

    let scene = engine.get_scene();
    let child = scene
        .iter()
        .find(|el| el.id == child_id)
        .expect("child gone");
    let frame = scene
        .iter()
        .find(|el| el.id == frame_id)
        .expect("frame gone");
    assert_close(child.x, 60.0);
    assert_close(frame.x, 20.0);
}

#[test]
fn a_frame_is_grabbed_by_its_border_and_not_through_its_middle() {
    // A frame is a boundary you reach through. Counted as solid it swallows every click
    // that lands in it, so the moment you framed a diagram its contents became
    // unselectable — and dragging one of them dragged the frame instead, which is how
    // this was found.
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.set_tool(DrawTool::Select);
    engine.clear_selection();

    // Empty space inside the frame: the click should reach neither.
    engine.begin_pointer(300.0, 250.0, false, false);
    engine.end_pointer();
    assert!(
        engine.get_selection().is_empty(),
        "clicking inside a frame selected something"
    );

    // Over a child: the child, not the frame around it.
    engine.begin_pointer(100.0, 90.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection(), vec![child_id]);

    // On the border: the frame.
    engine.clear_selection();
    engine.begin_pointer(20.0, 150.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection(), vec![frame_id]);
}

// ------------------------------------------------------------------- rename
//
// Excalidraw parity for `editingFrame` (`App.tsx@1118751f:2166-2170` `resetEditingFrame`,
// `:2219-2261` the input, `:2334-2340` the double click that opens it) and
// `getFrameLikeTitle` (`packages/element/src/frame.ts@1118751f:974-980`).

mod rename {
    use super::*;

    fn element(engine: &DrawEngine, id: &str) -> DrawElement {
        engine
            .get_scene()
            .into_iter()
            .find(|el| el.id == id)
            .expect("the element is in the scene")
    }

    #[test]
    fn the_name_label_is_hit_and_nothing_else_is() {
        let frame = frame_at(100.0, 100.0, 400.0, 300.0);
        let id = frame.id.clone();
        let engine = engine_with_scene(vec![frame]);

        // Just above the frame's top-left corner, where `frame_name_anchor` and
        // `paint_frame_names` put the label's baseline.
        assert_eq!(engine.frame_name_at(105.0, 95.0), Some(id));
        // Inside the frame's own body: the label sits outside the frame, not on it.
        assert_eq!(engine.frame_name_at(300.0, 250.0), None);
        // Nowhere near either.
        assert_eq!(engine.frame_name_at(-1000.0, -1000.0), None);
    }

    #[test]
    fn a_double_click_on_the_name_requests_a_rename_and_not_a_text() {
        let mut engine = engine_with_scene(vec![]);
        let id = draw_frame(&mut engine, 100.0, 100.0, 500.0, 400.0);
        engine.drain_events();
        let before = engine.get_scene().len();

        engine.handle_double_click(105.0, 95.0);
        let events = engine.drain_events();
        let request = events
            .frame_rename
            .expect("the double click opens a frame rename");
        assert_eq!(request.id, id);
        assert_eq!(request.name, "Frame 1");
        assert!(events.text_edit.is_none(), "not a text edit");
        assert!(engine.text_edit_session().is_none());
        assert_eq!(
            engine.get_scene().len(),
            before,
            "no stray text was created"
        );
    }

    #[test]
    fn rename_writes_the_trimmed_name_as_one_stamped_step() {
        let frame = frame_at(50.0, 50.0, 300.0, 200.0);
        let id = frame.id.clone();
        let created_version = frame.version;
        let mut engine = engine_with_scene(vec![frame]);

        engine.rename_frame(&id, "  Clients  ");
        let now = element(&engine, &id);
        assert_eq!(now.name.as_deref(), Some("Clients"));
        assert!(now.version > created_version, "the stamp moves");
        let delta = engine
            .drain_events()
            .scene_delta
            .expect("it syncs to peers and autosave like any edit");
        assert!(delta.updated.iter().any(|el| el.id == id));

        // One undo step: back to the original name, and no further.
        engine.undo();
        assert_eq!(element(&engine, &id).name.as_deref(), Some("Frame 1"));
        engine.undo();
        assert_eq!(
            element(&engine, &id).name.as_deref(),
            Some("Frame 1"),
            "there was only one step to undo"
        );
    }

    #[test]
    fn an_emptied_name_falls_back_to_the_generic_default() {
        let frame = frame_at(50.0, 50.0, 300.0, 200.0);
        let id = frame.id.clone();
        let mut engine = engine_with_scene(vec![frame]);

        engine.rename_frame(&id, "   ");
        let now = element(&engine, &id);
        assert_eq!(now.name, None, "an empty name is stored as none, not blank");
        assert_eq!(frame_display_name(&now), "Frame");

        let painted = engine.paint_view().frame_names;
        let shown = painted
            .iter()
            .find(|(_, _, painted_id)| *painted_id == id)
            .map(|(_, name, _)| name.clone());
        assert_eq!(
            shown,
            Some("Frame".to_string()),
            "still painted, never blank"
        );
    }

    #[test]
    fn renaming_to_the_same_effective_name_is_not_a_step() {
        let frame = frame_at(50.0, 50.0, 300.0, 200.0);
        let id = frame.id.clone();
        let mut engine = engine_with_scene(vec![frame]);

        engine.rename_frame(&id, "Frame 1");
        assert!(
            engine.drain_events().scene_delta.is_none(),
            "no change, no edit"
        );
    }

    #[test]
    fn renaming_a_missing_frame_does_nothing() {
        let mut engine = engine_with_scene(vec![]);
        engine.rename_frame("nope", "X");
        assert!(engine.drain_events().scene_delta.is_none());
    }
}

// -------------------------------------------------------------------- resizing

/// Drag a handle of `id` by `by`, in steps, with the layout the painter uses.
fn resize_by(engine: &mut DrawEngine, id: &str, kind: HandleKind, by: (f64, f64)) {
    let view = engine.paint_view();
    let from = selection_handles(
        &engine
            .get_scene()
            .into_iter()
            .find(|el| el.id == id)
            .expect("the frame is in the scene"),
        view.handle_layout,
    )
    .into_iter()
    .find(|h| h.kind == kind)
    .map(|h| (h.x, h.y))
    .expect("a frame offers that handle");
    engine.begin_pointer(from.0, from.1, false, false);
    for step in 1..=4 {
        let t = f64::from(step) / 4.0;
        engine.move_pointer(from.0 + by.0 * t, from.1 + by.1 * t, false, false);
    }
    engine.end_pointer();
}

/// A frame's corner reaches as far as a shape's, so a resized frame changes what is inside
/// it: it takes in what it grew over, and keeps what it still reaches.
///
/// The oracle re-derives it through `getElementsInResizingFrame`
/// (`frame.ts@1118751f:283-378`), and the rule for a child that is not a group is on
/// lines 299-316 and 342-348: one that ends up **wholly inside** the new bounds is in,
/// and one that ends up **not touching it at all** is out. A child that only straddles the
/// edge was already in and is left in — which is what makes it *clip*, the whole point of a
/// frame holding something that pokes out.
#[test]
fn resizing_a_frame_takes_in_what_the_grown_bounds_now_hold() {
    let child = filled(box_at(500.0, 500.0, 60.0, 40.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 200.0, 200.0);
    assert_eq!(
        child_frame_of(&engine, &child_id),
        None,
        "setup: the child starts outside the frame"
    );

    engine.set_tool(DrawTool::Select);
    engine.select(vec![frame_id.clone()]);
    resize_by(&mut engine, &frame_id, HandleKind::Se, (400.0, 400.0));

    let frame = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == frame_id)
        .expect("the frame is in the scene");
    assert!(
        element_in_frame_bounds(&filled(box_at(500.0, 500.0, 60.0, 40.0)), &frame),
        "setup: the child should now be inside the grown frame"
    );
    assert_eq!(
        child_frame_of(&engine, &child_id).as_deref(),
        Some(frame_id.as_str()),
        "a frame that grew over a shape should have taken it"
    );
}

/// The other direction: a frame shrunk so that it crosses its child keeps it, and cuts it off
/// at the new edge. `getElementsInResizingFrame` lets go only of a child that is not inside
/// the frame, does not cross it and is not round it (`frame.ts@1118751f:307-316`).
///
/// This pinned the opposite, `resizing_a_frame_lets_go_of_what_no_longer_fits`, under a comment
/// that called the child wholly outside: it spans 60..140 by 60..120, and the frame the corner
/// is brought to reaches 120 by 100. One that is wholly outside is let go
/// (`a_frame_shrunk_clear_of_a_child_lets_it_go`).
#[test]
fn resizing_a_frame_keeps_what_its_new_edge_crosses() {
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child.clone()]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(
        child_frame_of(&engine, &child_id).as_deref(),
        Some(frame_id.as_str()),
        "setup: the child starts inside the frame"
    );

    engine.set_tool(DrawTool::Select);
    engine.select(vec![frame_id.clone()]);
    resize_by(&mut engine, &frame_id, HandleKind::Se, (-280.0, -200.0));

    let frame = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == frame_id)
        .expect("the frame is in the scene");
    assert!(
        element_intersects_frame(&child, &frame),
        "setup: the child should cross the shrunken frame, whose box is ({}, {}) {}×{}",
        frame.x,
        frame.y,
        frame.width,
        frame.height
    );
    assert_eq!(child_frame_of(&engine, &child_id), Some(frame_id));
}

/// A frame's handles are its sides and corners, which is what makes "Resize frame" work at
/// all: a frame is the one element whose whole job is its box, so the eight resize handles
/// are the only ones it needs.
#[test]
fn a_frames_handles_are_its_corners_and_sides() {
    let mut engine = engine_with_scene(vec![]);
    let frame_id = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    let frame = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == frame_id)
        .expect("the frame is in the scene");
    let view = engine.paint_view();
    let kinds: Vec<HandleKind> = selection_handles(&frame, view.handle_layout)
        .into_iter()
        .map(|h| h.kind)
        .collect();
    for kind in [
        HandleKind::Nw,
        HandleKind::N,
        HandleKind::Ne,
        HandleKind::E,
        HandleKind::Se,
        HandleKind::S,
        HandleKind::Sw,
        HandleKind::W,
    ] {
        assert!(
            kinds.contains(&kind),
            "a frame's sides and corners are resizable, {kind:?} is missing from {kinds:?}"
        );
    }
}

// ------------------------------------------------------- wrap the selection in a frame

/// "Wrap selection in frame": a frame 16 round everything selected, holding it, and it is
/// what is selected after (`packages/excalidraw/actions/actionFrame.ts@1118751f:137-179`).
/// The way in that needs no room round the picture to press on: a picture as wide as a
/// phone's screen has none.
#[test]
fn wrapping_the_selection_puts_a_frame_round_it_that_holds_it_in_one_step() {
    let mut wide = filled(box_at(10.0, 20.0, 390.0, 300.0));
    wide.id = "wide".into();
    let mut small = filled(box_at(500.0, 400.0, 40.0, 40.0));
    small.id = "small".into();
    let mut left_out = filled(box_at(100.0, 50.0, 40.0, 40.0));
    left_out.id = "left-out".into();
    let mut engine = engine_with_scene(vec![wide, left_out, small]);
    engine.select(vec!["wide".into(), "small".into()]);

    let made = engine
        .wrap_selection_in_frame()
        .expect("two shapes selected are wrapped");

    let scene = engine.get_scene();
    let frame = scene.iter().find(|el| el.id == made).expect("a frame");
    assert_eq!(
        (frame.x, frame.y, frame.width, frame.height),
        (-6.0, 4.0, 562.0, 452.0),
        "16 on every side of the two together"
    );
    assert_eq!(frame.name.as_deref(), Some("Frame 1"));
    assert_eq!(child_frame_of(&engine, "wide"), Some(made.clone()));
    assert_eq!(child_frame_of(&engine, "small"), Some(made.clone()));
    assert_eq!(
        child_frame_of(&engine, "left-out"),
        None,
        "what was not selected is not taken, though it lies inside"
    );
    let order: Vec<&str> = scene.iter().map(|el| el.id.as_str()).collect();
    assert_eq!(
        order,
        ["left-out", "wide", "small", &made],
        "directly under their frame, in the order they had"
    );
    assert_eq!(engine.get_selection(), std::slice::from_ref(&made));

    engine.undo();
    assert_eq!(child_frame_of(&engine, "wide"), None, "one step back");
    assert!(engine
        .get_scene()
        .iter()
        .all(|el| !is_frame(el) || el.is_deleted));
}

/// A frame drawn a little too small round a thing holds nothing, and the panel is told:
/// played, that scene is an empty picture and nothing else says why.
#[test]
fn a_scene_that_holds_nothing_says_so() {
    let mut engine = engine_with_scene(vec![filled(box_at(10.0, 10.0, 300.0, 200.0))]);
    let frame = draw_frame(&mut engine, 20.0, 5.0, 400.0, 300.0);
    engine.select(vec![frame.clone()]);
    let empty = |engine: &DrawEngine| engine.selection_style().scene.expect("a frame").empty;
    assert!(empty(&engine), "the box hangs out over its left side");
    resize_by(&mut engine, &frame, HandleKind::Nw, (-20.0, 0.0));
    engine.select(vec![frame]);
    assert!(!empty(&engine), "wide enough, it holds it");
}

/// Made by wrapping, a scene is made as one that is drawn or written: the film's own rate,
/// paper and pen are on it.
#[test]
fn a_scene_made_by_wrapping_joins_the_film() {
    let mut thing = filled(box_at(1000.0, 1000.0, 100.0, 100.0));
    thing.id = "thing".into();
    let mut engine = engine_with_scene(vec![thing]);
    draw_frame(&mut engine, 0.0, 0.0, 400.0, 300.0);
    engine.set_film(Some(25), Some(Some("#f8f9fa")));
    engine.set_draws_with(Some(DrawsWith::Left));
    engine.select(vec!["thing".into()]);
    let made = engine.wrap_selection_in_frame().expect("a frame");
    let timing = engine
        .get_scene()
        .iter()
        .find(|el| el.id == made)
        .and_then(|el| el.scene.clone())
        .expect("what the film is made with");
    assert_eq!(timing.rate, Some(25));
    assert_eq!(timing.paper.as_deref(), Some("#f8f9fa"));
    assert_eq!(timing.pen, Some(DrawsWith::Left));
}

/// Nothing to wrap, and a frame is never put in another.
#[test]
fn nothing_and_a_frame_are_not_wrapped() {
    let mut engine = engine_with_scene(vec![filled(box_at(0.0, 0.0, 50.0, 50.0))]);
    assert_eq!(engine.wrap_selection_in_frame(), None);
    let frame = draw_frame(&mut engine, 200.0, 200.0, 400.0, 400.0);
    engine.select(vec![frame]);
    assert_eq!(engine.wrap_selection_in_frame(), None);
}

/// Part of a group, picked inside it, leaves the group it was picked in and keeps the
/// groups below (`actionFrame.ts@1118751f:150-164`): a group is in one frame or in none.
#[test]
fn part_of_a_group_wrapped_leaves_the_group() {
    let member = |id: &str, x: f64, groups: &[&str]| {
        let mut el = filled(box_at(x, 0.0, 40.0, 40.0));
        el.id = id.into();
        el.group_ids = groups.iter().map(|g| (*g).to_string()).collect();
        el
    };
    let mut engine = engine_with_scene(vec![
        member("a", 0.0, &["inner", "outer"]),
        member("b", 60.0, &["inner", "outer"]),
        member("c", 200.0, &["outer"]),
    ]);
    // Into the outer group: the inner one is what is picked.
    engine.begin_pointer(20.0, 20.0, false, false);
    engine.end_pointer();
    engine.handle_double_click(20.0, 20.0);
    assert_eq!(engine.editing_group_id().as_deref(), Some("outer"));
    let made = engine.wrap_selection_in_frame().expect("the inner group");

    let groups_of = |id: &str| {
        engine
            .get_scene()
            .into_iter()
            .find(|el| el.id == id)
            .map(|el| el.group_ids)
            .unwrap_or_default()
    };
    assert_eq!(groups_of("a"), ["inner"]);
    assert_eq!(groups_of("b"), ["inner"]);
    assert_eq!(
        groups_of("c"),
        ["outer"],
        "the rest of the group is as it was"
    );
    assert_eq!(child_frame_of(&engine, "a"), Some(made.clone()));
    assert_eq!(child_frame_of(&engine, "b"), Some(made));
    assert_eq!(child_frame_of(&engine, "c"), None);
}

// ------------------------------------------- what a frame keeps, takes in and leaves alone

/// The scene of these tests: a frame 20..400 across and 20..300 down.
fn the_scene() -> DrawElement {
    let mut frame = frame_at(20.0, 20.0, 380.0, 280.0);
    frame.id = "scene".into();
    frame
}

/// A filled box, `id`, in `frame` or in none.
fn thing(id: &str, at: [f64; 4], frame: Option<&str>) -> DrawElement {
    let mut element = filled(box_at(at[0], at[1], at[2], at[3]));
    element.id = id.into();
    element.frame_id = frame.map(Into::into);
    element
}

/// A box of the scene's that lies across its right edge.
fn straddler() -> DrawElement {
    thing("straddler", [350.0, 100.0, 100.0, 60.0], Some("scene"))
}

/// Drags the frame `id` by its left edge, held at `(x, y)`.
fn move_frame(engine: &mut DrawEngine, id: &str, from: (f64, f64), by: (f64, f64)) {
    engine.set_tool(DrawTool::Select);
    engine.select(vec![id.into()]);
    engine.begin_pointer(from.0, from.1, false, false);
    engine.move_pointer(from.0 + by.0, from.1 + by.1, false, false);
    engine.end_pointer();
}

fn is_cut_by(engine: &DrawEngine, id: &str, frame: &str) -> bool {
    let frame = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == frame)
        .expect("the frame is in the scene");
    engine.paint_view().frame_clips.get(id) == Some(&frame_clip_bounds(&frame))
}

/// A child of a frame that shrinks stays its child while any of it is in sight
/// (`getElementsInResizingFrame`, `frame.ts@1118751f:299-316`: only one that is neither inside,
/// nor crossing, nor around the frame is let go), and is cut at the new edge.
#[test]
fn a_frame_shrunk_across_a_child_keeps_it_and_cuts_it() {
    let child = thing("child", [60.0, 60.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene()]);
    engine.set_viewport(1200.0, 900.0, 1.0);
    engine.select(vec!["scene".into()]);
    resize_by(&mut engine, "scene", HandleKind::Se, (-280.0, 0.0));

    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "child", "scene"));
    engine.undo();
    assert!(!is_cut_by(&engine, "child", "scene"), "one step back");
}

/// Guard, green before frames kept what they cross: a child the shrunk frame no longer
/// touches is let go (`frame.ts@1118751f:311-316`).
#[test]
fn a_frame_shrunk_clear_of_a_child_lets_it_go() {
    let child = thing("child", [200.0, 60.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene()]);
    engine.select(vec!["scene".into()]);
    resize_by(&mut engine, "scene", HandleKind::Se, (-280.0, 0.0));
    assert_eq!(child_frame_of(&engine, "child"), None);
}

/// A shape is round a frame by its box, a line as well as a filled one (`isElementContainingFrame`,
/// `frame.ts@1118751f:106-116`, read by `getElementsInResizingFrame` at `:293-297` and by
/// `shouldApplyFrameClip` at `:926-936`). So a line whose box holds the shrunk frame stays its
/// child and is cut off whole, as in the oracle, and is there again when the frame is made
/// larger. Let go, it would be left behind on the board by a frame that grows back over it.
#[test]
fn a_line_whose_box_is_round_the_shrunk_frame_stays_in_it() {
    let mut frame = frame_at(0.0, 0.0, 200.0, 200.0);
    frame.id = "scene".into();
    let mut line = connector(0.0, 100.0, 100.0, 0.0, DrawElementType::Line);
    line.id = "line".into();
    line.frame_id = Some("scene".into());
    let mut engine = engine_with_scene(vec![line, frame]);
    engine.select(vec!["scene".into()]);
    resize_by(&mut engine, "scene", HandleKind::Se, (-180.0, -180.0));
    assert_eq!(child_frame_of(&engine, "line").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "line", "scene"));

    resize_by(&mut engine, "scene", HandleKind::Se, (180.0, 180.0));
    assert_eq!(child_frame_of(&engine, "line").as_deref(), Some("scene"));
    assert!(!is_cut_by(&engine, "line", "scene"), "all in sight again");
}

/// A frame drawn, moved or resized settles itself and no other (`App.tsx@1118751f:11920-11933`,
/// `:12096-12117`): judged the whole board over, every frame let go of what crossed its edge
/// each time any other changed.
#[test]
fn a_second_frame_drawn_leaves_the_first_ones_straddler_alone() {
    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    let second = draw_frame(&mut engine, 600.0, 400.0, 800.0, 560.0);
    assert_eq!(
        child_frame_of(&engine, "straddler").as_deref(),
        Some("scene"),
        "drawn"
    );
    engine.select(vec![second.clone()]);
    resize_by(&mut engine, &second, HandleKind::Se, (40.0, 40.0));
    assert_eq!(
        child_frame_of(&engine, "straddler").as_deref(),
        Some("scene"),
        "resized"
    );
    move_frame(&mut engine, &second, (600.0, 480.0), (20.0, 0.0));
    assert_eq!(
        child_frame_of(&engine, "straddler").as_deref(),
        Some("scene"),
        "moved"
    );
}

/// What a frame takes in is in no frame (`getElementsCompletelyInFrame`,
/// `frame.ts@1118751f:93-104`): the topmost frame round a thing used to win it.
#[test]
fn a_frame_drawn_or_grown_over_another_frames_child_leaves_it_there() {
    let board = || {
        let child = thing("child", [60.0, 60.0, 80.0, 60.0], Some("scene"));
        let mut second = frame_at(500.0, 40.0, 100.0, 200.0);
        second.id = "second".into();
        engine_with_scene(vec![child, the_scene(), second])
    };
    let mut drawn = board();
    draw_frame(&mut drawn, 5.0, 5.0, 450.0, 400.0);
    assert_eq!(child_frame_of(&drawn, "child").as_deref(), Some("scene"));

    let mut grown = board();
    grown.select(vec!["second".into()]);
    resize_by(&mut grown, "second", HandleKind::W, (-470.0, 0.0));
    let second = grown.get_scene().into_iter().find(|el| el.id == "second");
    assert!(
        second.expect("there").x < 50.0,
        "setup: it covers the child"
    );
    assert_eq!(child_frame_of(&grown, "child").as_deref(), Some("scene"));
}

/// Locked things are left out of what a frame selects by its box
/// (`shouldIgnoreElementFromSelection`, `selection.ts@1118751f:33-34`).
#[test]
fn a_frame_does_not_take_a_locked_thing() {
    let mut fixed = thing("fixed", [60.0, 60.0, 80.0, 60.0], None);
    fixed.locked = Some(true);
    let mut drawn = engine_with_scene(vec![fixed.clone()]);
    draw_frame(&mut drawn, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(child_frame_of(&drawn, "fixed"), None, "drawn");

    fixed.x = 450.0;
    let mut grown = engine_with_scene(vec![fixed, the_scene()]);
    grown.select(vec!["scene".into()]);
    resize_by(&mut grown, "scene", HandleKind::Se, (300.0, 0.0));
    assert_eq!(child_frame_of(&grown, "fixed"), None, "grown");
}

/// What a frame takes in is inside it with half its stroke round it
/// (`elementsOverlappingBBox`, `bounds.ts@1118751f:1339-1348`): ink that would be cut the
/// moment it was taken in is not wholly inside.
#[test]
fn a_frame_takes_in_what_fits_with_its_stroke() {
    let mut touching = thing("touching", [21.0, 60.0, 80.0, 60.0], None);
    touching.stroke_width = 4.0;
    let mut clear = thing("clear", [22.0, 160.0, 80.0, 60.0], None);
    clear.stroke_width = 4.0;
    let mut engine = engine_with_scene(vec![touching, clear]);
    let frame = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(child_frame_of(&engine, "touching"), None);
    assert_eq!(child_frame_of(&engine, "clear"), Some(frame));
}

/// A frame moved carries its children and judges none of them: only what is dragged itself is
/// (`dragElements.ts@1118751f:70-87`, `App.tsx@1118751f:10915-10925`).
#[test]
fn a_frame_moved_keeps_what_straddles_it() {
    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    move_frame(&mut engine, "scene", (20.0, 200.0), (100.0, 50.0));
    let child = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == "straddler")
        .expect("there");
    assert_close(child.x, 450.0);
    assert_close(child.y, 150.0);
    assert_eq!(child.frame_id.as_deref(), Some("scene"));
}

/// Nor does it pick anything up: a drag adds what it carries to the frame under the pointer,
/// and what lies under a frame set down is not carried (`App.tsx@1118751f:12040-12059`).
#[test]
fn a_frame_moved_over_a_shape_takes_nothing() {
    let shape = thing("shape", [560.0, 80.0, 60.0, 60.0], None);
    let mut engine = engine_with_scene(vec![shape, the_scene()]);
    move_frame(&mut engine, "scene", (20.0, 200.0), (480.0, 0.0));
    assert_eq!(child_frame_of(&engine, "shape"), None);
}

/// The children of a copied frame are the copy's, wherever they lie
/// (`bindElementsToFramesAfterDuplication`, `frame.ts@1118751f:50-73`).
#[test]
fn a_duplicated_frame_keeps_a_child_that_sticks_out() {
    let copied = |engine: &DrawEngine| {
        let scene = engine.get_scene();
        let copy_of = |id: &str, kind| {
            scene
                .iter()
                .find(|el| el.id != id && el.kind == kind)
                .cloned()
                .expect("a copy")
        };
        let frame = copy_of("scene", DrawElementType::Frame);
        let child = copy_of("straddler", DrawElementType::Rectangle);
        assert_eq!(child.frame_id, Some(frame.id));
        assert_eq!(
            child_frame_of(engine, "straddler").as_deref(),
            Some("scene")
        );
    };
    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    engine.select(vec!["scene".into()]);
    engine.duplicate_selection(500.0, 0.0);
    copied(&engine);

    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    engine.select(vec!["scene".into()]);
    let json = engine.copy_selection();
    assert!(engine.paste_json(json.as_deref(), Some((900.0, 600.0))));
    copied(&engine);
}

/// A label is painted under the clip of the shape it is on: one clip for the two
/// (`renderer/staticScene.ts@1118751f`, the paint loop). It carries no frame of its own here,
/// and was painted whole past the edge that cut its shape.
#[test]
fn the_label_of_a_thing_cut_off_is_cut_with_it() {
    let mut shape = straddler();
    shape.bound_text_id = Some("label".into());
    let mut label = text_at(370.0, 120.0, 60.0, 20.0);
    label.id = "label".into();
    label.text = Some("half seen".into());
    label.container_id = Some("straddler".into());
    let mut engine = engine_with_scene(vec![shape, label, the_scene()]);
    engine.set_viewport(1200.0, 900.0, 1.0);
    assert!(is_cut_by(&engine, "straddler", "scene"), "setup");
    assert!(is_cut_by(&engine, "label", "scene"));
}

/// An arrow is taken in with its label: one whose words stick out of the frame is not wholly
/// inside (`elementsOverlappingBBox`, `bounds.ts@1118751f:1339-1414`).
#[test]
fn a_frame_takes_in_an_arrow_only_with_its_label() {
    let labelled = |id: &str, y: f64| {
        let mut arrow = connector(100.0, y, 300.0, y, DrawElementType::Arrow);
        arrow.id = id.into();
        arrow.bound_text_id = Some(format!("{id} label"));
        let mut label = text_at(170.0, y - 10.0, 60.0, 20.0);
        label.id = format!("{id} label");
        label.text = Some("words".into());
        label.container_id = Some(id.into());
        [arrow, label]
    };
    let board = [labelled("under the edge", 295.0), labelled("clear", 200.0)].concat();
    let mut engine = engine_with_scene(board);
    let frame = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);
    assert_eq!(child_frame_of(&engine, "under the edge"), None);
    assert_eq!(child_frame_of(&engine, "clear"), Some(frame));
}
