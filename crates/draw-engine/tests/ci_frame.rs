//! Frames.
//!
//! A frame is an area, not a set. Drawn or resized, it takes in what is wholly inside it; a
//! thing that is dragged is in the frame under the pointer when it overlaps that frame. Nothing
//! else asks. What it holds is remembered in between, so a thing that sticks out of it stays its
//! child and is cut off at its edge, and no other frame's gesture takes it away.

mod common;
use common::*;
use draw_engine::engine::ArrowType;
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

/// Dropped across the edge with the pointer on it, a member stays: the edge is in the frame
/// (`isCursorInFrame`, `frame.ts@1118751f:160-175`) and the box overlaps it (`:148-158`,
/// `App.tsx@1118751f:12039-12076`).
///
/// This pinned the opposite, `an_element_half_out_of_a_frame_does_not_belong_to_it`, under a
/// comment that called it excalidraw's. What lets go of it is the pointer
/// (`a_child_dragged_partly_out_with_the_pointer_outside_leaves`).
#[test]
fn an_element_half_out_of_a_frame_belongs_to_it_with_the_pointer_on_its_edge() {
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, 20.0, 20.0, 400.0, 300.0);

    engine.set_tool(DrawTool::Select);
    engine.select(vec![child_id.clone()]);
    engine.begin_pointer(100.0, 90.0, false, false);
    engine.move_pointer(400.0, 90.0, false, false);
    engine.end_pointer();

    assert_eq!(child_frame_of(&engine, &child_id), Some(frame));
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

// ---------------------------------- what is dragged: the frame under the pointer, and overlap

/// Presses at `from` and moves to `to` in steps, the button still down.
fn drag_to(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(from.0, from.1, false, false);
    for step in 1..=4 {
        let t = f64::from(step) / 4.0;
        engine.move_pointer(
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
            false,
            false,
        );
    }
}

fn drag_with_the_tool(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    engine.begin_pointer(from.0, from.1, false, false);
    engine.move_pointer(to.0, to.1, false, false);
    engine.end_pointer();
}

fn drag(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    drag_to(engine, from, to);
    engine.end_pointer();
}

/// A grid of `size` that everything dragged lands on: what puts a thing clear of the pointer.
fn on_a_grid(engine: &mut DrawEngine, size: f64) {
    engine.set_grid(GridSettings {
        enabled: true,
        size,
        snap: true,
        ..GridSettings::default()
    });
}

fn the(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .expect("it is on the board")
}

fn order(engine: &DrawEngine) -> Vec<String> {
    engine.get_scene().into_iter().map(|el| el.id).collect()
}

fn in_group(mut element: DrawElement, group: &str) -> DrawElement {
    element.group_ids = vec![group.into()];
    element
}

fn locked(mut element: DrawElement) -> DrawElement {
    element.locked = Some(true);
    element
}

/// What is let go of with the pointer in a frame is that frame's when it overlaps it, wholly
/// inside or not (`App.tsx@1118751f:11988-12082`, `isElementInFrame`, `frame.ts@1118751f:857`), and
/// goes directly below it (`addElementsToFrame`, `:538-635`). Taken back by one undo, place,
/// frame and stack.
#[test]
fn dropped_across_the_edge_with_the_pointer_inside_it_joins() {
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let over = thing("over", [600.0, 400.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), over, loose]);
    drag(&mut engine, (640.0, 130.0), (390.0, 130.0));

    assert_close(the(&engine, "loose").x, 350.0);
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "loose", "scene"));
    assert_eq!(order(&engine), ["loose", "scene", "over"]);

    engine.undo();
    assert_close(the(&engine, "loose").x, 600.0);
    assert_eq!(child_frame_of(&engine, "loose"), None);
    assert_eq!(order(&engine), ["scene", "over", "loose"]);
}

/// The other way: a member that sticks out once dropped is one still, and is not moved in the
/// stack (`frame.ts@1118751f:598-606`: a drag inside the frame reorders nothing).
#[test]
fn a_child_dragged_partly_out_stays_while_the_pointer_is_inside() {
    let child = thing("child", [60.0, 60.0, 80.0, 60.0], Some("scene"));
    let above = thing("above", [60.0, 200.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, above, the_scene()]);
    drag(&mut engine, (100.0, 90.0), (390.0, 90.0));
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "child", "scene"));
    assert_eq!(order(&engine), ["child", "above", "scene"]);
}

/// Guard, green when a drag was judged by containment, for another reason: with the pointer
/// out of every frame a thing is in none, however much of it lies in one.
#[test]
fn a_child_dragged_partly_out_with_the_pointer_outside_leaves() {
    let child = thing("child", [60.0, 60.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene()]);
    drag(&mut engine, (100.0, 90.0), (401.0, 90.0));
    assert_close(the(&engine, "child").x, 361.0);
    assert_eq!(child_frame_of(&engine, "child"), None);
    assert!(engine.paint_view().frame_clips.is_empty(), "whole again");
}

/// The frame is the one under the pointer and no other: a thing the grid puts clear of it is
/// in none, not even in the one it lies wholly within.
#[test]
fn dropped_in_a_frame_it_does_not_touch_it_is_in_none() {
    let mut other = frame_at(420.0, 20.0, 380.0, 280.0);
    other.id = "other".into();
    let loose = thing("loose", [660.0, 100.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), other, loose]);
    on_a_grid(&mut engine, 200.0);
    drag(&mut engine, (690.0, 130.0), (310.0, 130.0));
    assert_close(the(&engine, "loose").x, 460.0);
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// Two frames, one over the other's side: the pointer is in the lower one only, and the box is
/// wholly in both. The pointer says which.
#[test]
fn the_frame_under_the_pointer_wins_over_the_one_that_contains_it() {
    let mut top = frame_at(300.0, 20.0, 400.0, 280.0);
    top.id = "top".into();
    let loose = thing("loose", [510.0, 400.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), top, loose]);
    on_a_grid(&mut engine, 100.0);
    drag(&mut engine, (540.0, 430.0), (290.0, 130.0));
    let at = the(&engine, "loose");
    assert_eq!((at.x, at.y), (310.0, 100.0), "setup: wholly in both");
    assert_eq!(at.frame_id.as_deref(), Some("scene"));
}

/// A thing round the whole frame overlaps it (`isElementContainingFrame`,
/// `frame.ts@1118751f:106-116`; `frame.test.tsx@1118751f:673`): a background larger than the scene can be
/// put in it, and stays when another frame is drawn.
#[test]
fn a_thing_larger_than_the_frame_joins_when_dropped_on_it() {
    let ground = thing("ground", [500.0, 0.0, 1000.0, 700.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), ground]);
    drag(&mut engine, (900.0, 100.0), (300.0, 100.0));
    assert_eq!(child_frame_of(&engine, "ground").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "ground", "scene"));

    draw_frame(&mut engine, 1000.0, 400.0, 1200.0, 550.0);
    assert_eq!(child_frame_of(&engine, "ground").as_deref(), Some("scene"));
}

/// What covers the frame where the pointer is decides (`getTopLayerFrameAtSceneCoords`,
/// `App.tsx@1118751f:7672-7717`): over something above the frame that is not in it, nothing joins;
/// over something below it, or above it and in it, the frame takes. What was in the frame
/// already can be moved about under the cover.
#[test]
fn dropped_over_something_that_covers_the_frame_it_is_in_none() {
    let cover = |frame| thing("cover", [200.0, 0.0, 300.0, 400.0], frame);
    let loose = || thing("loose", [600.0, 100.0, 60.0, 60.0], None);
    let dropped = |elements| {
        let mut engine = engine_with_scene(elements);
        drag(&mut engine, (630.0, 130.0), (300.0, 130.0));
        child_frame_of(&engine, "loose")
    };
    let above = dropped(vec![the_scene(), cover(None), loose()]);
    assert_eq!(above, None, "covered");
    let below = dropped(vec![cover(None), the_scene(), loose()]);
    assert_eq!(below.as_deref(), Some("scene"), "under the frame");
    let own = dropped(vec![the_scene(), cover(Some("scene")), loose()]);
    assert_eq!(own.as_deref(), Some("scene"), "above it and in it");
    let locked = dropped(vec![the_scene(), locked(cover(None)), loose()]);
    assert_eq!(locked, None, "what is locked covers too");

    let child = thing("child", [40.0, 100.0, 60.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene(), cover(None)]);
    drag(&mut engine, (70.0, 130.0), (300.0, 130.0));
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
}

/// A tracing picture covers nothing: nobody can take hold of it, and it is over every scene it
/// was laid in (`underlay.rs` › `out_of_reach`).
#[test]
fn a_tracing_picture_covers_no_frame() {
    let mut traced = thing("traced", [0.0, 0.0, 500.0, 400.0], None);
    traced.kind = DrawElementType::Image;
    traced.underlay = Some(true);
    traced.locked = Some(true);
    let loose = thing("loose", [600.0, 100.0, 60.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), traced, loose]);
    drag(&mut engine, (630.0, 130.0), (300.0, 130.0));
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));
}

/// A locked frame takes nothing (`App.tsx@1118751f:7656-7664`): what is dropped in it is in the
/// unlocked frame under it, or in none.
///
/// Its own unlocked child stays while the pointer is in it and it overlaps, which is ours: the
/// oracle lets go of one moved at all (`frame.ts@1118751f:697-744`), where locking a frame locks its
/// children and it hardly arises. Dragged out, it leaves.
#[test]
fn a_locked_frame_takes_nothing_dropped_in_it_and_keeps_its_own() {
    let loose = || thing("loose", [600.0, 100.0, 60.0, 60.0], None);
    let mut engine = engine_with_scene(vec![locked(the_scene()), loose()]);
    drag(&mut engine, (630.0, 130.0), (200.0, 130.0));
    assert_eq!(child_frame_of(&engine, "loose"), None);

    let mut wide = frame_at(0.0, 0.0, 500.0, 400.0);
    wide.id = "wide".into();
    let child = || thing("child", [60.0, 60.0, 80.0, 60.0], Some("scene"));
    let board = |wide: &DrawElement| {
        engine_with_scene(vec![wide.clone(), child(), locked(the_scene()), loose()])
    };
    let mut engine = board(&wide);
    drag(&mut engine, (630.0, 130.0), (200.0, 130.0));
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("wide"));

    drag(&mut engine, (100.0, 90.0), (390.0, 90.0));
    let kept = child_frame_of(&engine, "child");
    assert_eq!(
        kept.as_deref(),
        Some("scene"),
        "the scene on top is its own"
    );
    drag(&mut engine, (390.0, 90.0), (450.0, 90.0));
    let left = child_frame_of(&engine, "child");
    assert_eq!(left.as_deref(), Some("wide"), "out of its own");

    // With the wide frame on top, the pointer is in that one.
    let mut over = engine_with_scene(vec![child(), locked(the_scene()), wide.clone()]);
    drag(&mut over, (100.0, 90.0), (150.0, 90.0));
    assert_eq!(child_frame_of(&over, "child").as_deref(), Some("wide"));
    // The line of a locked frame covers what is under it (`App.tsx@1118751f:7680-7688`).
    let mut edge = board(&wide);
    drag(&mut edge, (630.0, 130.0), (400.0, 130.0));
    assert_eq!(child_frame_of(&edge, "loose"), None);

    let mut alone = engine_with_scene(vec![child(), locked(the_scene())]);
    drag(&mut alone, (100.0, 90.0), (150.0, 90.0));
    assert_eq!(child_frame_of(&alone, "child").as_deref(), Some("scene"));
    drag(&mut alone, (150.0, 90.0), (410.0, 90.0));
    assert_eq!(child_frame_of(&alone, "child"), None);
}

/// A group joins whole when any one of it overlaps (`frame.ts@1118751f:899-906`), and what of it
/// is then wholly outside goes out of sight with what is cut (`:938-968`): a group half in a
/// scene does not have a whole shape floating beside it. Clear of the frame altogether, it is
/// painted whole, which is ours.
#[test]
fn a_group_joins_when_one_of_it_overlaps() {
    let near = in_group(thing("near", [600.0, 100.0, 80.0, 60.0], None), "g");
    let far = in_group(thing("far", [700.0, 100.0, 80.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![near, far, the_scene()]);
    drag(&mut engine, (640.0, 130.0), (390.0, 130.0));
    for id in ["near", "far"] {
        assert_eq!(
            child_frame_of(&engine, id).as_deref(),
            Some("scene"),
            "{id}"
        );
        assert!(is_cut_by(&engine, id, "scene"), "{id}");
    }
    let inside = in_group(
        thing("inside", [100.0, 100.0, 80.0, 60.0], Some("scene")),
        "h",
    );
    let across = in_group(straddler(), "h");
    let board = engine_with_scene(vec![inside, across, the_scene()]);
    let clips = board.paint_view().frame_clips;
    assert!(!clips.contains_key("inside"), "nothing of it to cut");
    assert!(
        engine.hit_test(490.0, 130.0, 4.0).is_none(),
        "nobody sees it there"
    );

    engine.nudge_selection(200.0, 0.0);
    assert_eq!(child_frame_of(&engine, "far").as_deref(), Some("scene"));
    assert!(
        engine.paint_view().frame_clips.is_empty(),
        "none of it is in"
    );
    assert!(engine.hit_test(690.0, 130.0, 4.0).is_some());
}

/// With a frame in the hand no frame is under the pointer (`App.tsx@1118751f:10915-10925`): what is
/// dragged with it joins none, and its own children stay its own.
#[test]
fn a_loose_thing_dragged_with_a_frame_joins_none() {
    let mut other = frame_at(900.0, 0.0, 700.0, 500.0);
    other.id = "other".into();
    let loose = thing("loose", [450.0, 100.0, 50.0, 60.0], None);
    let mut engine = engine_with_scene(vec![straddler(), the_scene(), loose, other]);
    // Its child is selected too: it moves with it either way, and only once.
    let all = ["scene", "straddler", "loose"].map(String::from);
    engine.select(all.to_vec());
    drag_to(&mut engine, (475.0, 130.0), (1075.0, 130.0));
    assert!(engine.paint_view().frame_highlight.is_none());
    engine.end_pointer();
    assert_close(the(&engine, "loose").x, 1050.0);
    assert_eq!(child_frame_of(&engine, "loose"), None);
    let carried = child_frame_of(&engine, "straddler");
    assert_eq!(carried.as_deref(), Some("scene"));

    // Selected with its frame, and grouped with it.
    let mut frame = in_group(the_scene(), "g");
    frame.background_color = "#ffec99".into();
    let child = in_group(straddler(), "g");
    let mut engine = engine_with_scene(vec![child, frame]);
    drag(&mut engine, (370.0, 130.0), (870.0, 130.0));
    assert_close(the(&engine, "scene").x, 520.0);
    let carried = child_frame_of(&engine, "straddler");
    assert_eq!(carried.as_deref(), Some("scene"));

    // Selected with its frame, and in a group with something that is in no frame.
    let child = in_group(straddler(), "g");
    let loose = in_group(thing("loose", [450.0, 200.0, 50.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![child, the_scene(), loose]);
    let all = ["scene", "straddler", "loose"].map(String::from);
    engine.select(all.to_vec());
    drag(&mut engine, (475.0, 230.0), (575.0, 230.0));
    assert_close(the(&engine, "straddler").x, 450.0);
    let carried = child_frame_of(&engine, "straddler");
    assert_eq!(carried.as_deref(), Some("scene"));
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// A selection has a frame in common only when all of it is in that one: otherwise what covers
/// the frames says which it is (`App.tsx@1118751f:10915-10924`).
#[test]
fn a_selection_of_two_frames_dropped_on_a_cover_goes_where_the_cover_is() {
    let mut upper = frame_at(100.0, 20.0, 300.0, 280.0);
    upper.id = "upper".into();
    let below = thing("below", [30.0, 40.0, 40.0, 40.0], Some("scene"));
    let above = thing("above", [120.0, 40.0, 40.0, 40.0], Some("upper"));
    let mut cover = thing("cover", [200.0, 150.0, 150.0, 120.0], Some("upper"));
    cover.background_color = "#ffec99".into();
    let mut engine = engine_with_scene(vec![below, the_scene(), above, upper, cover]);
    engine.select(vec!["below".into(), "above".into()]);
    drag(&mut engine, (50.0, 40.0), (260.0, 200.0));
    assert_close(the(&engine, "below").x, 240.0);
    for id in ["below", "above"] {
        assert_eq!(
            child_frame_of(&engine, id).as_deref(),
            Some("upper"),
            "{id}"
        );
    }
}

/// Nothing holds a group with a frame in it (`omitGroupsContainingFrameLikes`,
/// `frame.ts@1118751f:747-787`), not even while a peer has hold of that frame, and what is dragged is
/// the rest of the group.
#[test]
fn the_rest_of_a_group_with_a_frame_in_it_joins_no_frame() {
    let mut inner = frame_at(600.0, 300.0, 100.0, 100.0);
    inner.id = "inner".into();
    let loose = in_group(thing("loose", [600.0, 100.0, 80.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![the_scene(), in_group(inner, "g"), loose]);
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: ["inner".to_string()].into_iter().collect(),
        preview: Vec::new(),
    }]);
    drag(&mut engine, (640.0, 130.0), (200.0, 130.0));
    assert_close(the(&engine, "loose").x, 160.0);
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// Two things of which one is in the frame have no frame in common, so under a cover neither is
/// kept in it (`getCommonFrameId`, `frame.ts@1118751f:503-519`).
#[test]
fn a_mixed_selection_dropped_under_a_cover_is_in_none() {
    let child = thing("child", [40.0, 100.0, 60.0, 60.0], Some("scene"));
    let loose = thing("loose", [120.0, 100.0, 60.0, 60.0], None);
    let cover = thing("cover", [250.0, 0.0, 300.0, 400.0], None);
    let mut engine = engine_with_scene(vec![child, loose, the_scene(), cover]);
    engine.select(vec!["child".into(), "loose".into()]);
    drag(&mut engine, (70.0, 130.0), (300.0, 130.0));
    assert_eq!(child_frame_of(&engine, "child"), None);
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// Mixed and in the open, both are the frame's, and go under it together in their own order
/// (`frame.ts@1118751f:560-606`).
#[test]
fn a_mixed_selection_dropped_in_the_frame_goes_under_it_together() {
    let child = thing("child", [40.0, 100.0, 60.0, 60.0], Some("scene"));
    let other = thing("other", [40.0, 200.0, 60.0, 60.0], Some("scene"));
    let loose = thing("loose", [120.0, 100.0, 60.0, 60.0], None);
    let mut engine = engine_with_scene(vec![child, other, the_scene(), loose]);
    engine.select(vec!["child".into(), "loose".into()]);
    drag(&mut engine, (70.0, 130.0), (200.0, 130.0));
    assert_eq!(order(&engine), ["other", "child", "loose", "scene"]);
}

/// What a drag only re-routes is not dragged: an arrow of the scene's that sticks out of it was
/// let go, and painted whole, when a shape it is bound to was moved.
#[test]
fn an_arrow_the_drag_rerouted_keeps_its_frame() {
    let shape = thing("shape", [500.0, 100.0, 80.0, 60.0], None);
    let mut arrow = connector(300.0, 130.0, 495.0, 130.0, DrawElementType::Arrow);
    arrow.id = "arrow".into();
    arrow.frame_id = Some("scene".into());
    arrow.end_binding = Some("shape".into());
    let mut engine = engine_with_scene(vec![arrow, the_scene(), shape]);
    let before = the(&engine, "arrow").points;
    drag(&mut engine, (540.0, 130.0), (540.0, 230.0));
    assert_ne!(the(&engine, "arrow").points, before, "setup: it followed");
    assert_eq!(child_frame_of(&engine, "arrow").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "arrow", "scene"));
}

/// But one that is **selected** with what is dragged lands with it, an elbow arrow too, which
/// the drag does not move but re-routes (`updateFrameMembershipOfSelectedElements`,
/// `frame.ts@1118751f:697-744`, asks of all that is selected).
#[test]
fn an_elbow_arrow_selected_with_what_is_dragged_leaves_with_it() {
    let near = thing("near", [250.0, 60.0, 80.0, 60.0], Some("scene"));
    let stays = thing("stays", [60.0, 200.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![near, stays, the_scene()]);
    engine.set_tool(DrawTool::Arrow);
    engine.set_arrow_type(ArrowType::Elbow);
    drag_with_the_tool(&mut engine, (145.0, 230.0), (290.0, 125.0));
    let arrow = engine.get_selection().remove(0);
    let ends = the(&engine, &arrow);
    assert!(ends.start_binding.is_some() && ends.end_binding.is_some());
    assert_eq!(ends.frame_id.as_deref(), Some("scene"), "setup");

    engine.select(vec!["near".into(), arrow.clone()]);
    drag(&mut engine, (290.0, 90.0), (500.0, 90.0));
    assert_eq!(child_frame_of(&engine, "near"), None);
    assert_eq!(child_frame_of(&engine, &arrow), None);
    assert_eq!(child_frame_of(&engine, "stays").as_deref(), Some("scene"));
}

/// Part of an entered group is in the frame under the pointer with no test of overlap
/// (`frame.ts@1118751f:872-884`), and out of its group for it (`App.tsx@1118751f:11999-12069`).
/// Mid-drag it is shown as it will be let go: whole, with no group to go out of sight with.
#[test]
fn part_of_an_entered_group_joins_the_frame_under_the_pointer_without_touching_it() {
    let part = in_group(thing("part", [660.0, 100.0, 80.0, 60.0], None), "g");
    let rest = in_group(thing("rest", [350.0, 200.0, 100.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![part, rest, the_scene()]);
    on_a_grid(&mut engine, 200.0);
    engine.handle_double_click(690.0, 130.0);
    assert!(engine.editing_group_id().is_some(), "setup: entered");
    drag_to(&mut engine, (690.0, 130.0), (310.0, 130.0));
    assert!(!engine.paint_view().frame_clips.contains_key("part"));
    engine.end_pointer();

    let part = the(&engine, "part");
    assert_close(part.x, 460.0);
    assert_eq!(part.frame_id.as_deref(), Some("scene"));
    assert!(part.group_ids.is_empty(), "{:?}", part.group_ids);
    assert_eq!(child_frame_of(&engine, "rest"), None);
    assert!(!engine.paint_view().frame_clips.contains_key("part"));
}

/// While it is dragged a thing is cut by the frame that would take it and not by its own
/// (`getTargetFrame`, `frame.ts@1118751f:790-813`), on a peer's screen too, and nothing is written
/// before the release.
#[test]
fn what_is_dragged_is_cut_by_the_frame_under_the_pointer() {
    let sent = |engine: &DrawEngine, id: &str| {
        let sent = engine.gesture_elements();
        let one = sent.into_iter().find(|el| el.id == id);
        one.expect("a peer is sent it").frame_id
    };
    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    drag_to(&mut engine, (380.0, 130.0), (410.0, 130.0));
    assert!(engine.paint_view().frame_clips.is_empty(), "about to leave");
    assert_eq!(sent(&engine, "straddler"), None);
    let stored = child_frame_of(&engine, "straddler");
    assert_eq!(stored.as_deref(), Some("scene"), "not before the release");

    let mut loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    loose.bound_text_id = Some("label".into());
    let mut label = text_at(610.0, 120.0, 60.0, 20.0);
    label.id = "label".into();
    label.text = Some("words".into());
    label.container_id = Some("loose".into());
    let mut engine = engine_with_scene(vec![the_scene(), loose, label]);
    drag_to(&mut engine, (670.0, 110.0), (395.0, 110.0));
    assert!(is_cut_by(&engine, "loose", "scene"), "about to join");
    assert!(is_cut_by(&engine, "label", "scene"), "and its label");
    assert_eq!(sent(&engine, "loose").as_deref(), Some("scene"));
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// The frame that would take what is dragged is the one outlined (`App.tsx@1118751f:10915-10925`).
/// Guards, green while nothing was marked: none in a frame that is locked, with the pointer
/// outside, once let go of, and in an export.
#[test]
fn the_frame_that_would_take_what_is_dragged_is_marked() {
    let marked = |engine: &DrawEngine| {
        let view = engine.paint_view();
        view.frame_highlight.map(|frame| frame.id.clone())
    };
    let loose = || thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), loose()]);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(640.0, 130.0, false, false);
    assert_eq!(marked(&engine), None, "a press is no drag");
    engine.move_pointer(410.0, 130.0, false, false);
    assert_eq!(marked(&engine), None, "it overlaps, the pointer is out");
    engine.move_pointer(390.0, 130.0, false, false);
    assert_eq!(marked(&engine).as_deref(), Some("scene"));
    let options = ExportOptions::default();
    let bounds = element_rotated_bounds(&the_scene());
    let picture = engine.export_view(&ExportFrame::for_bounds(bounds, &options));
    assert!(picture.frame_highlight.is_none());
    engine.begin_film(400, 300);
    assert!(engine.paint_view().frame_highlight.is_none(), "in a film");
    engine.end_film();
    engine.end_pointer();
    assert_eq!(marked(&engine), None);

    let mut engine = engine_with_scene(vec![locked(the_scene()), loose()]);
    drag_to(&mut engine, (640.0, 130.0), (200.0, 130.0));
    assert_eq!(marked(&engine), None, "locked");
}

/// Escape leaves a drag where it is, and settles it as a release does.
#[test]
fn a_drag_ended_by_escape_joins_as_one_let_go_of() {
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), loose]);
    drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
    engine.cancel_pointer();
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));
    assert!(engine.paint_view().frame_highlight.is_none());
}

/// The pointer that left the canvas mid-drag was last seen in the frame: that is where it let go.
#[test]
fn a_release_nobody_saw_is_where_the_pointer_was_last() {
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), loose]);
    drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
    engine.end_hover();
    engine.end_pointer();
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));
}

/// The release asks again where the pointer is: the board may have gone from under it since the
/// last move, by the wheel or by a peer who moved the frame.
#[test]
fn a_release_asks_where_the_pointer_is_then() {
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), loose]);
    drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
    engine.camera.x -= 50.0;
    engine.end_pointer();
    assert_eq!(child_frame_of(&engine, "loose"), None);
}

/// A copy dragged off with Alt is judged as anything dragged is, and what it is a copy of is not.
#[test]
fn a_copy_dragged_with_alt_lands_where_it_is_let_go_of() {
    let child = thing("child", [200.0, 100.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene()]);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(240.0, 130.0, false, true);
    engine.move_pointer(390.0, 130.0, false, false);
    engine.end_pointer();
    let copy = engine.get_selection().remove(0);
    assert_ne!(copy, "child");
    assert_eq!(child_frame_of(&engine, &copy).as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, &copy, "scene"));
    drag(&mut engine, (390.0, 130.0), (450.0, 130.0));
    assert_eq!(child_frame_of(&engine, &copy), None);
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
}

/// What overlaps is what is drawn: a curve by the path it is painted along, and a turned box by
/// where it is turned to (`getElementLineSegments`, `bounds.ts@1118751f:299-352`).
#[test]
fn a_curve_and_a_turned_box_overlap_a_frame_where_they_are_drawn() {
    // Let go of with its points at 402 and beyond, two past the edge: only its bow is in.
    let mut curve = connector(600.0, 60.0, 700.0, 260.0, DrawElementType::Line);
    curve.id = "line".into();
    curve.points = Some(vec![
        [100.0, 0.0],
        [0.0, 60.0],
        [0.0, 140.0],
        [100.0, 200.0],
    ]);
    curve.roundness = Some(1.0);
    let mut straight = curve.clone();
    straight.roundness = None;
    let dropped = |line: DrawElement| {
        let mut engine = engine_with_scene(vec![the_scene(), line]);
        drag(&mut engine, (597.0, 160.0), (399.0, 160.0));
        assert_close(the(&engine, "line").x, 402.0);
        child_frame_of(&engine, "line")
    };
    assert_eq!(dropped(straight), None);
    assert_eq!(dropped(curve).as_deref(), Some("scene"));

    // Its corner alone, 70 from its middle, where an upright one reaches 50.
    let mut turned = thing("turned", [650.0, 100.0, 100.0, 100.0], None);
    turned.angle = EIGHTH_TURN;
    let mut engine = engine_with_scene(vec![the_scene(), turned]);
    drag(&mut engine, (635.0, 150.0), (395.0, 150.0));
    assert_eq!(child_frame_of(&engine, "turned").as_deref(), Some("scene"));
}

/// Resized or turned, a member stays where it is and nothing joins (`App.tsx@1118751f:12096-12102`,
/// `frame.ts@1118751f:845-855`): only a drag asks which frame a thing is in.
#[test]
fn a_child_resized_past_the_edge_stays_and_is_cut() {
    let child = thing("child", [300.0, 60.0, 80.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![child, the_scene()]);
    engine.select(vec!["child".into()]);
    resize_by(&mut engine, "child", HandleKind::Se, (100.0, 40.0));
    assert!(the(&engine, "child").width > 150.0, "setup: resized");
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "child", "scene"));
}

#[test]
fn a_child_turned_past_the_edge_stays() {
    let bar = thing("bar", [370.0, 80.0, 20.0, 160.0], Some("scene"));
    let mut engine = engine_with_scene(vec![bar, the_scene()]);
    engine.select(vec!["bar".into()]);
    turn_watching(&mut engine, (380.0, 160.0), 80.0, 90.0, &|_, _| {});
    assert!(the(&engine, "bar").angle > 1.5, "setup: turned");
    assert_eq!(child_frame_of(&engine, "bar").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "bar", "scene"));
}

#[test]
fn a_shape_resized_to_fit_inside_a_frame_does_not_join() {
    let loose = thing("loose", [300.0, 60.0, 200.0, 60.0], None);
    let mut engine = engine_with_scene(vec![the_scene(), loose]);
    engine.select(vec!["loose".into()]);
    resize_by(&mut engine, "loose", HandleKind::Se, (-140.0, 20.0));
    let element = the(&engine, "loose");
    assert!(element_in_frame_bounds(&element, &the_scene()), "setup");
    assert_eq!(element.frame_id, None);
}

/// A line of the scene's, from `(x1, y)` to `(x2, y)`, in the group `g` with a box in the scene.
fn a_line_in_the_scene(x1: f64, x2: f64, y: f64) -> DrawEngine {
    let mut line = connector(x1, y, x2, y, DrawElementType::Arrow);
    line.id = "line".into();
    line.frame_id = Some("scene".into());
    line.bound_text_id = Some("words".into());
    let mut words = text_at((x1 + x2) / 2.0 - 10.0, y - 10.0, 20.0, 20.0);
    words.id = "words".into();
    words.text = Some("x".into());
    words.container_id = Some("line".into());
    let mate = thing("mate", [60.0, 200.0, 40.0, 40.0], Some("scene"));
    let grouped = [line, words, mate].map(|el| in_group(el, "g"));
    let mut engine = engine_with_measure([grouped.to_vec(), vec![the_scene()]].concat());
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["line".into()]);
    engine
}

/// A point dragged asks one thing: whether the line still overlaps its own frame
/// (`App.tsx@1118751f:11955-11987`).
#[test]
fn a_line_whose_point_is_dragged_out_stays_while_it_overlaps() {
    let mut engine = a_line_in_the_scene(100.0, 300.0, 100.0);
    drag(&mut engine, (300.0, 100.0), (500.0, 150.0));
    assert!(the(&engine, "line").width > 390.0, "setup: one end is out");
    assert_eq!(child_frame_of(&engine, "line").as_deref(), Some("scene"));
    assert!(is_cut_by(&engine, "line", "scene"));
    assert_eq!(the(&engine, "line").group_ids, ["g"]);
}

/// Clear of it, the line leaves the frame and every group it was in, its label with it; the rest
/// of the group is as it was.
#[test]
fn a_line_dragged_clear_of_its_frame_by_a_point_leaves_it_and_its_groups() {
    let mut engine = a_line_in_the_scene(380.0, 600.0, 100.0);
    let mate = the(&engine, "mate");
    drag(&mut engine, (380.0, 100.0), (480.0, 150.0));
    let line = the(&engine, "line");
    assert!(line.x > 470.0, "setup: clear of the scene");
    assert_eq!(line.frame_id, None);
    assert!(line.group_ids.is_empty(), "{:?}", line.group_ids);
    assert!(the(&engine, "words").group_ids.is_empty());
    let after = the(&engine, "mate");
    assert_eq!(after.group_ids, ["g"]);
    assert_eq!(
        (after.version, after.frame_id),
        (mate.version, mate.frame_id)
    );

    let mut engine = a_line_in_the_scene(380.0, 600.0, 100.0);
    drag_to(&mut engine, (380.0, 100.0), (480.0, 150.0));
    engine.cancel_pointer();
    assert_eq!(child_frame_of(&engine, "line"), None, "by Escape too");
}

/// A click on a point drags nothing and asks nothing (`App.tsx@1118751f:11951`,
/// `selectedLinearElement.isDragging`): one of the scene's that lies clear of it stays its own.
#[test]
fn a_click_on_a_point_leaves_the_line_in_its_frame() {
    let mut engine = a_line_in_the_scene(450.0, 600.0, 100.0);
    engine.begin_pointer(450.0, 100.0, false, false);
    engine.end_pointer();
    assert_eq!(child_frame_of(&engine, "line").as_deref(), Some("scene"));
}

/// The end of an elbow arrow is a point like any other.
#[test]
fn an_elbow_arrow_dragged_clear_by_its_end_leaves_its_frame() {
    let mut engine = engine_with_scene(vec![the_scene()]);
    engine.set_tool(DrawTool::Arrow);
    engine.set_arrow_type(ArrowType::Elbow);
    drag_with_the_tool(&mut engine, (600.0, 100.0), (390.0, 200.0));
    let mut arrow = engine.get_scene().remove(1);
    arrow.frame_id = Some("scene".into());
    let id = arrow.id.clone();
    let mut engine = engine_with_scene(vec![arrow, the_scene()]);
    engine.select(vec![id.clone()]);
    drag(&mut engine, (390.0, 200.0), (380.0, 220.0));
    assert_eq!(child_frame_of(&engine, &id).as_deref(), Some("scene"));
    drag(&mut engine, (380.0, 220.0), (500.0, 220.0));
    assert_eq!(child_frame_of(&engine, &id), None);
}

/// Never joins: a loose line whose point is dragged into a frame is in none
/// (`App.tsx@1118751f:11963`, asked only of a line that has a frame).
#[test]
fn a_loose_line_whose_point_is_dragged_in_joins_no_frame() {
    let mut line = connector(450.0, 100.0, 600.0, 100.0, DrawElementType::Line);
    line.id = "line".into();
    let mut engine = engine_with_scene(vec![the_scene(), line]);
    engine.select(vec!["line".into()]);
    drag(&mut engine, (600.0, 100.0), (200.0, 100.0));
    drag(&mut engine, (450.0, 100.0), (300.0, 100.0));
    let line = the(&engine, "line");
    assert!(element_in_frame_bounds(&line, &the_scene()), "setup");
    assert_eq!(line.frame_id, None);
}

// ------------------------------------------- a group half over the edge, and what is done in it

/// Ana, who holds `holds` and shows `preview` of what she is doing with it.
fn ana(holds: &[&str], preview: Vec<DrawElement>) -> Vec<Peer> {
    vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: holds.iter().map(ToString::to_string).collect(),
        preview,
    }]
}

/// A label carries its shape's groups and no frame, and nobody else in the group is asked for it
/// (`App.tsx@1118751f:7060-7112`): typed on one of a group that lies across the edge, it took the
/// whole group out of the scene.
#[test]
fn a_label_typed_on_one_of_a_group_across_the_edge_changes_no_frame() {
    let near = in_group(thing("near", [600.0, 100.0, 80.0, 60.0], None), "g");
    let far = in_group(thing("far", [700.0, 100.0, 80.0, 60.0], None), "g");
    let mut engine = engine_with_measure(vec![near, far, the_scene()]);
    drag(&mut engine, (640.0, 130.0), (390.0, 130.0));
    let before = the(&engine, "far");
    assert_eq!(before.frame_id.as_deref(), Some("scene"), "setup");

    engine.handle_double_click(380.0, 130.0);
    engine.handle_double_click(380.0, 130.0);
    assert!(engine.text_edit_session().is_some(), "setup: typing");
    engine.commit_text_edit("hello", true);

    let label = engine.get_scene().into_iter();
    let label = label.rev().find(|el| el.text.as_deref() == Some("hello"));
    let label = label.expect("it was typed");
    assert_eq!(label.container_id.as_deref(), Some("near"), "setup");
    assert_eq!(label.frame_id, None, "its shape's is its own");
    assert_eq!(child_frame_of(&engine, "near").as_deref(), Some("scene"));
    assert_eq!(the(&engine, "far"), before, "not so much as stamped");
    assert!(is_cut_by(&engine, "far", "scene"));
}

/// Nor for a copy made inside a group: it starts in the frame of what it is a copy of
/// (`actionDuplicateSelection.tsx@1118751f:60-82`, `App.duplicate.ts@1118751f:187-201`), and the
/// rest of the group stays where it was.
#[test]
fn a_copy_made_in_an_entered_group_changes_the_frame_of_nothing_else() {
    for alt in [true, false] {
        let a = in_group(thing("a", [100.0, 100.0, 80.0, 60.0], Some("scene")), "g");
        let mut engine = engine_with_scene(vec![a, in_group(straddler(), "g"), the_scene()]);
        engine.handle_double_click(140.0, 130.0);
        assert!(engine.editing_group_id().is_some(), "setup: entered");
        let before = ["a", "straddler"].map(|id| the(&engine, id));
        if alt {
            engine.begin_pointer(140.0, 130.0, false, true);
            engine.move_pointer(140.0, 200.0, false, false);
            engine.end_pointer();
        } else {
            engine.duplicate_selection(10.0, 10.0);
        }
        let copy = the(&engine, &engine.get_selection().remove(0));
        assert_ne!(copy.id, "a");
        assert_eq!(copy.frame_id.as_deref(), Some("scene"), "alt {alt}");
        assert_eq!(copy.group_ids, ["g"], "alt {alt}: moved about in its frame");
        assert_eq!(["a", "straddler"].map(|id| the(&engine, id)), before);
    }

    // Of a loose one it is loose, wherever the group lies: a group is in one frame.
    let pair = ["a", "b"].map(|id| {
        let x = if id == "a" { 100.0 } else { 250.0 };
        in_group(thing(id, [x, 100.0, 80.0, 60.0], None), "g")
    });
    let mut engine = engine_with_scene(pair.into_iter().chain([the_scene()]).collect());
    engine.handle_double_click(140.0, 130.0);
    engine.duplicate_selection(10.0, 10.0);
    let all: Vec<_> = engine
        .get_scene()
        .into_iter()
        .map(|el| el.frame_id)
        .collect();
    assert_eq!(all, [None, None, None, None]);
}

/// The painter keeps a picture of everything that is not live, good for as long as the scene's
/// `static_revision` stands (`render/scroll.rs` › `kept_key`). So what goes out of sight or comes
/// into it by the drag of another must be live, or it stays as it was painted until the release.
#[test]
fn what_a_drag_takes_out_of_sight_with_it_is_painted_afresh() {
    type Step = Box<dyn Fn(&mut DrawEngine)>;
    /// Plays `steps`, and returns how often something came into sight or went out of it.
    fn changes(engine: &mut DrawEngine, steps: Vec<Step>) -> usize {
        let mut count = 0;
        for step in steps {
            let before = engine.paint_view();
            let (kept, cut) = (before.static_revision, before.frame_clips.clone());
            step(engine);
            let view = engine.paint_view();
            let ids = cut.keys().chain(view.frame_clips.keys());
            for id in ids.filter(|id| cut.get(*id) != view.frame_clips.get(*id)) {
                count += 1;
                assert!(
                    view.live.contains(id) || view.static_revision != kept,
                    "{id} is in a kept picture as it was"
                );
            }
        }
        count
    }
    let to = |x: f64, y: f64| -> Step {
        Box::new(move |engine: &mut DrawEngine| engine.move_pointer(x, y, false, false))
    };

    // Part of an entered group, the rest of which is in the scene by that part alone.
    let part = || {
        in_group(
            thing("part", [350.0, 100.0, 80.0, 60.0], Some("scene")),
            "g",
        )
    };
    let rest = || {
        let mut rest = in_group(
            thing("rest", [500.0, 200.0, 60.0, 60.0], Some("scene")),
            "g",
        );
        rest.bound_text_id = Some("words".into());
        rest
    };
    let words = || {
        let mut words = in_group(text_at(505.0, 220.0, 50.0, 20.0), "g");
        words.id = "words".into();
        words.text = Some("words".into());
        words.container_id = Some("rest".into());
        words
    };
    let board = || vec![part(), rest(), words(), the_scene()];
    let mut engine = engine_with_scene(board());
    engine.handle_double_click(370.0, 130.0);
    engine.begin_pointer(370.0, 130.0, false, false);
    let seen = changes(
        &mut engine,
        vec![to(380.0, 130.0), to(700.0, 500.0), to(370.0, 130.0)],
    );
    assert_eq!(seen, 6, "all three out of the cut, and back in");
    assert!(
        engine.gesture_elements().iter().all(|el| el.id == "part"),
        "and a peer is sent only what is dragged"
    );

    // A mate that a peer holds, which stays where it is and is given the frame.
    let near = in_group(thing("near", [600.0, 100.0, 80.0, 60.0], None), "g");
    let far = in_group(thing("far", [350.0, 200.0, 100.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![near, far, the_scene()]);
    engine.set_peers(ana(&["far"], Vec::new()));
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(640.0, 130.0, false, false);
    let seen = changes(&mut engine, vec![to(600.0, 130.0), to(390.0, 130.0)]);
    assert_eq!(seen, 2);

    // And by a peer's drag.
    let mut engine = engine_with_scene(board());
    let shows = |x: f64| -> Step {
        let mut moving = part();
        moving.x = x;
        Box::new(move |engine: &mut DrawEngine| {
            engine.set_peers(ana(&["part"], vec![moving.clone()]));
        })
    };
    let seen = changes(&mut engine, vec![shows(360.0), shows(700.0)]);
    assert_eq!(seen, 3);
}

/// Part of an entered group that the grid has put clear of the frame under the pointer is on its
/// way out of its group, so it is seen whole; and by a peer too, who is sent it so.
#[test]
fn a_peer_sees_part_of_a_group_as_it_will_be_let_go_of() {
    let part = in_group(thing("part", [660.0, 100.0, 80.0, 60.0], None), "g");
    let rest = in_group(thing("rest", [350.0, 200.0, 100.0, 60.0], None), "g");
    let board = vec![part, rest, the_scene()];
    let mut engine = engine_with_scene(board.clone());
    on_a_grid(&mut engine, 200.0);
    engine.handle_double_click(690.0, 130.0);
    drag_to(&mut engine, (690.0, 130.0), (310.0, 130.0));
    assert!(!engine.paint_view().frame_clips.contains_key("part"));
    let sent = engine.gesture_elements();
    assert_eq!(sent[0].frame_id.as_deref(), Some("scene"));
    assert_eq!(the(&engine, "part").group_ids, ["g"], "not written yet");

    let mut other = engine_with_scene(board);
    other.set_peers(ana(&["part"], sent));
    assert!(!other.paint_view().frame_clips.contains_key("part"));
}

/// A frame is where it is shown: while a peer moves one, the pointer is in it where they have it
/// now, which is where its line and its edge are painted. The oracle's scene has it there
/// already (`getTopLayerFrameAtSceneCoords`, `App.tsx@1118751f:7643-7720`).
#[test]
fn a_frame_a_peer_is_moving_takes_what_is_dropped_where_it_is_seen() {
    let loose = || thing("loose", [600.0, 400.0, 80.0, 60.0], None);
    let board = |frame: DrawElement| {
        let mut moving = frame.clone();
        moving.x += 300.0;
        let mut engine = engine_with_scene(vec![frame, loose()]);
        engine.set_peers(ana(&["scene"], vec![moving]));
        engine
    };
    let mut engine = board(the_scene());
    drag_to(&mut engine, (640.0, 430.0), (690.0, 130.0));
    let marked = engine.paint_view().frame_highlight.map(|frame| frame.x);
    assert_eq!(marked, Some(320.0), "the line is round it there");
    let edge = engine.paint_view().frame_clips["loose"].max_x;
    assert_close(edge, 700.0);
    engine.end_pointer();
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));

    // And not where it was.
    let mut engine = board(the_scene());
    drag_to(&mut engine, (640.0, 430.0), (200.0, 130.0));
    assert!(engine.paint_view().frame_highlight.is_none());
    engine.end_pointer();
    assert_eq!(child_frame_of(&engine, "loose"), None);

    // The same for a locked one and its own.
    let child = thing("child", [500.0, 100.0, 80.0, 60.0], Some("scene"));
    let mut moving = locked(the_scene());
    moving.x += 300.0;
    let mut engine = engine_with_scene(vec![child, locked(the_scene())]);
    engine.set_peers(ana(&["scene"], vec![moving]));
    drag(&mut engine, (540.0, 130.0), (580.0, 130.0));
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));
}

/// A picture of the board made with the button still down is of the board as it is stored: which
/// frame a drag would give a thing is in no document until it is let go of, and may never be.
///
/// Ours for a PNG. The oracle hands its exporter the whole state of the editor
/// (`exportToCanvas`, `scene/export.ts@1118751f:241-265`), and so cuts what is dragged by the frame
/// under the pointer (`getTargetFrame`, `frame.ts@1118751f:790-813`); its SVG of the same moment goes
/// by the frame that is stored (`renderer/staticSvgScene.ts@1118751f:86`).
///
/// The grid holds the box where it was, so the pointer alone has left the scene.
#[test]
fn a_picture_made_during_a_drag_is_cut_as_the_board_is_stored() {
    let exported = |engine: &DrawEngine, id: &str| {
        let scope = engine.export_scope(false, &ExportOptions::default());
        let view = engine.export_view_of(&scope.frame, &scope.elements);
        let cut = view.frame_clips.get(id).map(|clip| clip.max_x);
        cut
    };
    let mut engine = engine_with_scene(vec![straddler(), the_scene()]);
    on_a_grid(&mut engine, 100.0);
    drag_to(&mut engine, (380.0, 130.0), (410.0, 130.0));
    assert_close(the(&engine, "straddler").x, 350.0);
    let shown = engine.paint_view().frame_clips.contains_key("straddler");
    assert!(!shown, "on screen it is on its way out");
    assert_eq!(exported(&engine, "straddler"), Some(400.0), "still a child");

    // A film too, which is made of the board the same as a picture is.
    engine.begin_film(640, 480);
    assert!(engine.film_scene("scene", 0.0, 0.0));
    let filmed = engine.paint_view().frame_clips.contains_key("straddler");
    assert!(filmed, "in a film it is still a child");
    engine.end_film();
    engine.end_pointer();
    assert_eq!(exported(&engine, "straddler"), None, "let go of outside");

    // Nor is one cut that only would be in the scene.
    let loose = thing("loose", [600.0, 100.0, 100.0, 60.0], None);
    let mut engine = engine_with_scene(vec![loose, the_scene()]);
    drag_to(&mut engine, (610.0, 130.0), (390.0, 130.0));
    assert!(engine.paint_view().frame_clips.contains_key("loose"));
    assert_eq!(exported(&engine, "loose"), None);

    // Nor has a part left the group that puts it out of sight with the rest.
    let rest = in_group(straddler(), "g");
    let part = in_group(
        thing("part", [420.0, 200.0, 60.0, 60.0], Some("scene")),
        "g",
    );
    let mut engine = engine_with_scene(vec![rest, part, the_scene()]);
    engine.handle_double_click(380.0, 130.0);
    engine.select(vec!["part".into()]);
    drag_to(&mut engine, (450.0, 230.0), (460.0, 230.0));
    assert!(!engine.paint_view().frame_clips.contains_key("part"));
    assert_eq!(exported(&engine, "part"), Some(400.0), "one of its group");
    engine.end_pointer();

    // And the rest is out of sight still when the part that is dragged is the one in the scene.
    let part = in_group(straddler(), "g");
    let rest = in_group(
        thing("rest", [420.0, 200.0, 60.0, 60.0], Some("scene")),
        "g",
    );
    let mut engine = engine_with_scene(vec![part, rest, the_scene()]);
    engine.handle_double_click(380.0, 130.0);
    drag_to(&mut engine, (380.0, 130.0), (410.0, 130.0));
    assert!(!engine.paint_view().frame_clips.contains_key("rest"));
    assert_eq!(exported(&engine, "rest"), Some(400.0), "beside the part");
}

/// What covers a frame covers it where it is seen, as the frame itself is where it is seen: one a
/// peer has moved away covers nothing where it was, and one they have moved over the point does.
/// The oracle's scene has what a peer drags where they have it, so its hit test does
/// (`getElementsAtPosition`, `App.tsx@1118751f:6713-6737`).
#[test]
fn what_a_peer_moves_covers_a_frame_where_it_is_seen() {
    let dropped = |stack: Vec<DrawElement>, shown: Vec<DrawElement>| {
        let loose = thing("loose", [600.0, 400.0, 60.0, 60.0], None);
        let mut engine = engine_with_scene([stack, vec![loose]].concat());
        engine.set_peers(ana(&["cover"], shown));
        drag(&mut engine, (630.0, 430.0), (300.0, 130.0));
        child_frame_of(&engine, "loose")
    };
    let over = || thing("cover", [200.0, 50.0, 180.0, 200.0], None);
    let away = || thing("cover", [500.0, 50.0, 180.0, 200.0], None);

    let moved_away = dropped(vec![the_scene(), over()], vec![away()]);
    assert_eq!(moved_away.as_deref(), Some("scene"), "nothing is over it");
    let moved_over = dropped(vec![the_scene(), away()], vec![over()]);
    assert_eq!(moved_over, None, "covered");

    // By its place in the stack still, which no preview changes.
    let below = dropped(vec![away(), the_scene()], vec![over()]);
    assert_eq!(below.as_deref(), Some("scene"), "under the frame");
    // And in the frame the peer is taking it into, not the one it is stored in.
    let mut taken = over();
    taken.frame_id = Some("scene".into());
    let with_it = dropped(vec![the_scene(), away()], vec![taken.clone()]);
    assert_eq!(with_it.as_deref(), Some("scene"), "over it and in it");
    let taken_out = dropped(vec![the_scene(), taken], vec![over()]);
    assert_eq!(taken_out, None, "over it and no longer in it");
    let mut gone = over();
    gone.is_deleted = true;
    let taken_away = dropped(vec![the_scene(), over()], vec![gone]);
    assert_eq!(taken_away.as_deref(), Some("scene"), "nobody sees it now");

    // Cut off there by the frame they are taking it into, it covers nothing.
    let mut far = frame_at(500.0, 20.0, 200.0, 280.0);
    far.id = "far".into();
    let mut across = thing("cover", [200.0, 50.0, 400.0, 200.0], None);
    let stored = across.clone();
    across.frame_id = Some("far".into());
    let cut = dropped(vec![the_scene(), far, stored], vec![across]);
    assert_eq!(cut.as_deref(), Some("scene"), "out of sight there");

    // A label is where it is seen as well.
    let hollow = |x: f64| {
        let mut shape = box_at(x, 50.0, 200.0, 160.0);
        shape.id = "cover".into();
        let mut label = text_at(x + 60.0, 110.0, 80.0, 40.0);
        label.id = "label".into();
        label.container_id = Some("cover".into());
        shape.bound_text_id = Some("label".into());
        vec![shape, label]
    };
    let labelled = |stored: f64, shown: f64| {
        dropped([vec![the_scene()], hollow(stored)].concat(), hollow(shown))
    };
    assert_eq!(labelled(200.0, 500.0).as_deref(), Some("scene"));
    assert_eq!(labelled(500.0, 200.0), None, "the pointer is on its words");
}

/// A group is in one frame, so what of it a peer holds is given the frame with the rest, though
/// it does not move: left as it was, half the group would be cut off and half float whole.
#[test]
fn one_of_a_group_that_a_peer_holds_is_given_the_frame_with_the_rest() {
    let near = in_group(thing("near", [600.0, 100.0, 80.0, 60.0], None), "g");
    let far = in_group(thing("far", [700.0, 100.0, 80.0, 60.0], None), "g");
    let mut engine = engine_with_scene(vec![near, far, the_scene()]);
    engine.set_peers(ana(&["far"], Vec::new()));
    drag(&mut engine, (640.0, 130.0), (390.0, 130.0));
    assert_close(the(&engine, "near").x, 350.0);
    assert_close(the(&engine, "far").x, 700.0);
    for id in ["near", "far"] {
        let frame = child_frame_of(&engine, id);
        assert_eq!(frame.as_deref(), Some("scene"), "{id}");
    }
}

/// D11 for part of a group too: moved about in the locked scene it is in, it is still in it, and
/// so still in its group. Ours, as for a single one
/// ([`a_locked_frame_takes_nothing_dropped_in_it_and_keeps_its_own`]).
#[test]
fn part_of_a_group_moved_about_in_a_locked_frame_stays_in_both() {
    let boxed = |id: &str, x: f64| in_group(thing(id, [x, 100.0, 80.0, 60.0], Some("scene")), "g");
    let board = vec![boxed("a", 100.0), boxed("b", 250.0), locked(the_scene())];
    let mut engine = engine_with_scene(board);
    engine.handle_double_click(140.0, 130.0);
    assert!(engine.editing_group_id().is_some(), "setup: entered");
    drag(&mut engine, (140.0, 130.0), (140.0, 200.0));
    let a = the(&engine, "a");
    assert_close(a.y, 170.0);
    assert_eq!(a.frame_id.as_deref(), Some("scene"));
    assert_eq!(a.group_ids, ["g"]);
}

/// A locked thing selected with what is dragged stays where it is, and in the frame it is in.
#[test]
fn a_locked_thing_selected_with_what_is_dragged_keeps_its_frame() {
    let fixed = locked(thing("fixed", [100.0, 100.0, 60.0, 60.0], Some("scene")));
    let loose = thing("loose", [600.0, 100.0, 60.0, 60.0], Some("scene"));
    let mut engine = engine_with_scene(vec![fixed, loose, the_scene()]);
    engine.select(vec!["fixed".into(), "loose".into()]);
    assert_eq!(engine.get_selection().len(), 2, "setup: both are held");
    drag(&mut engine, (630.0, 130.0), (630.0, 400.0));
    assert_eq!(child_frame_of(&engine, "loose"), None);
    assert_close(the(&engine, "fixed").y, 100.0);
    assert_eq!(child_frame_of(&engine, "fixed").as_deref(), Some("scene"));
}

/// Whether some of a group is over the frame is asked of where each of it is shown, and of that
/// frame: not of another that others of the group are in.
#[test]
fn a_group_is_cut_by_where_its_members_are_shown() {
    let near = in_group(straddler(), "g");
    let far = in_group(thing("far", [500.0, 100.0, 60.0, 60.0], Some("scene")), "g");
    let mut other = frame_at(20.0, 500.0, 200.0, 100.0);
    other.id = "other".into();
    let astray = in_group(
        thing("astray", [500.0, 300.0, 60.0, 60.0], Some("other")),
        "g",
    );
    let mut engine = engine_with_scene(vec![near.clone(), far, astray, the_scene(), other]);
    let cut = |engine: &DrawEngine| {
        let mut ids: Vec<_> = engine.paint_view().frame_clips.into_keys().collect();
        ids.sort();
        ids
    };
    assert_eq!(cut(&engine), ["far", "straddler"]);
    // Ana makes it narrower from the left: clear of the scene, and still its own.
    let mut shown = near;
    (shown.x, shown.width) = (420.0, 30.0);
    engine.set_peers(ana(&["straddler"], vec![shown]));
    assert!(cut(&engine).is_empty(), "none of it is in now");
}

/// A frame counts among what is dragged when it is dragged. The oracle drags all that is selected
/// (`App.tsx@1118751f:10907-10925`) and so asks only whether one is selected; a loose locked frame
/// beside what is dragged stays here, and says nothing of where the rest goes: with it in the
/// selection a child moved about in its own frame left it.
#[test]
fn a_locked_frame_that_stays_says_nothing_of_what_is_dragged() {
    let mut still = locked(frame_at(20.0, 500.0, 200.0, 100.0));
    still.id = "still".into();
    let child = thing("child", [100.0, 100.0, 80.0, 60.0], Some("scene"));
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let its_own = thing("its own", [40.0, 520.0, 60.0, 40.0], Some("still"));
    let board = vec![child, loose, its_own, the_scene(), still.clone()];
    let held = |id: &str| {
        let mut engine = engine_with_scene(board.clone());
        engine.select(vec!["still".into(), id.into()]);
        assert_eq!(engine.get_selection().len(), 2, "setup: both are held");
        engine
    };
    let mut engine = held("child");
    drag_to(&mut engine, (140.0, 130.0), (200.0, 130.0));
    let marked = engine.paint_view().frame_highlight.map(|el| el.id.clone());
    assert_eq!(marked.as_deref(), Some("scene"));
    engine.end_pointer();
    assert_close(the(&engine, "child").x, 160.0);
    assert_close(the(&engine, "still").x, 20.0);
    assert_eq!(child_frame_of(&engine, "child").as_deref(), Some("scene"));

    let mut engine = held("loose");
    drag(&mut engine, (640.0, 130.0), (390.0, 130.0));
    assert_eq!(child_frame_of(&engine, "loose").as_deref(), Some("scene"));

    // Its own child is dragged without it, so it can be dragged out of it.
    let mut engine = held("its own");
    drag(&mut engine, (70.0, 540.0), (600.0, 540.0));
    assert_eq!(child_frame_of(&engine, "its own"), None);

    // A thing that stays covers the frame it lies on, though it is selected; and what all that
    // is dragged is in is asked of that alone.
    let cover = locked(thing("cover", [150.0, 80.0, 200.0, 150.0], None));
    let child = thing("child", [60.0, 100.0, 80.0, 60.0], Some("scene"));
    let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
    let board = vec![child, loose, the_scene(), cover];
    for (id, from, frame) in [("loose", 640.0, None), ("child", 100.0, Some("scene"))] {
        let mut engine = engine_with_scene(board.clone());
        engine.select(vec!["cover".into(), id.into()]);
        drag(&mut engine, (from, 130.0), (250.0, 130.0));
        assert_eq!(child_frame_of(&engine, id).as_deref(), frame, "{id}");
    }
}

/// Escape in an entered group steps out of it and the drag goes on, still of the part it was
/// begun with; so that part alone is judged, as part of that group, whatever is selected by then.
/// The oracle's drag takes up the whole group at the next move (`actionDeselect.ts@1118751f:72-111`,
/// `App.tsx@1118751f:10898-10925`), so there too nothing is judged that was not dragged. Here the
/// rest, far from the scene and never moved, was given the scene and went out of sight.
#[test]
fn a_part_dragged_as_escape_leaves_its_group_is_judged_alone() {
    let part = in_group(thing("part", [600.0, 100.0, 80.0, 60.0], None), "g");
    let rest = in_group(thing("rest", [600.0, 500.0, 80.0, 60.0], None), "g");
    for moved_after in [false, true] {
        let mut engine = engine_with_scene(vec![part.clone(), rest.clone(), the_scene()]);
        engine.handle_double_click(640.0, 130.0);
        assert!(engine.editing_group_id().is_some(), "setup: entered");
        drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
        engine.cancel_pointer();
        assert_eq!(engine.editing_group_id(), None, "setup: stepped out");
        assert_eq!(engine.get_selection().len(), 2, "setup: of all of it");
        if moved_after {
            engine.move_pointer(380.0, 130.0, false, false);
        }
        assert!(!engine.paint_view().frame_clips.contains_key("rest"));
        let sent = engine.gesture_elements();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].frame_id.as_deref(), Some("scene"));
        assert!(sent[0].group_ids.is_empty(), "as without Escape");
        engine.end_pointer();

        let (part, rest) = (the(&engine, "part"), the(&engine, "rest"));
        assert_eq!(rest.frame_id, None, "nobody moved it");
        assert_eq!(part.frame_id.as_deref(), Some("scene"));
        assert!(part.group_ids.is_empty(), "as without Escape");
        assert_close(rest.y, 500.0);
        assert!(!engine.paint_view().frame_clips.contains_key("rest"));
    }
}

/// A release nobody saw is judged where the pointer was last, of the board as it is then: the
/// oracle asks for the frame at the release, of what is not deleted and not locked
/// (`App.tsx@1118751f:7663-7671`, `:11988-11998`). The frame of the last move was written as it
/// was, when a peer had deleted it, locked it or moved it away since.
#[test]
fn a_release_nobody_saw_is_judged_of_the_frames_there_are_by_then() {
    type Peers = fn(&mut DrawElement);
    let changes: [(&str, Peers); 4] = [
        ("renamed", |frame| frame.name = Some("Two".into())),
        ("deleted", |frame| frame.is_deleted = true),
        ("locked", |frame| frame.locked = Some(true)),
        ("moved away", |frame| frame.y += 1000.0),
    ];
    let mut joined = Vec::new();
    for (what, change) in changes {
        let loose = thing("loose", [600.0, 100.0, 80.0, 60.0], None);
        let mut engine = engine_with_scene(vec![the_scene(), loose]);
        drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
        engine.end_hover();
        let mut theirs = the(&engine, "scene");
        theirs.version += 1;
        change(&mut theirs);
        let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] });
        assert!(engine.apply_remote_patch(&patch.to_string()));
        engine.end_pointer();
        if child_frame_of(&engine, "loose").is_some() {
            joined.push(what);
        }
    }
    assert_eq!(joined, ["renamed"]);
}

/// What of a dragged group someone else holds is given the frame with the rest, and everybody
/// sees it so before the release: the one who drags does not send it, for it is not theirs, and
/// who is sent the rest works it out (`engine/frame.rs` › `given_by_a_peer`).
#[test]
fn one_of_a_group_that_a_peer_drags_is_shown_in_the_frame_the_rest_will_be_in() {
    let near = |frame| in_group(thing("near", [600.0, 100.0, 80.0, 60.0], frame), "g");
    let far = |frame| in_group(thing("far", [700.0, 300.0, 80.0, 60.0], frame), "g");
    let board = vec![near(None), far(None), the_scene()];
    let mut engine = engine_with_scene(board.clone());
    engine.set_peers(ana(&["far"], Vec::new()));
    drag_to(&mut engine, (640.0, 130.0), (390.0, 130.0));
    assert!(is_cut_by(&engine, "far", "scene"), "setup: here");
    let sent = engine.gesture_elements();
    assert!(sent.iter().all(|el| el.id == "near"), "far is another's");

    let mut other = engine_with_scene(board.clone());
    other.set_peers(ana(&["near"], vec![near(None)]));
    assert!(other.paint_view().frame_clips.is_empty());
    let before = other.paint_view().static_revision;
    other.set_peers(ana(&["near"], sent.clone()));
    assert!(is_cut_by(&other, "far", "scene"), "and there");
    let view = other.paint_view();
    assert!(view.live.contains("far") || view.static_revision != before);

    // Where its holder has it, when they are moving it: only the frame is given.
    let mut theirs = far(None);
    theirs.x = 380.0;
    let mut both = ana(&["near"], sent.clone());
    both.extend(ana(&["far"], vec![theirs.clone()]));
    other.set_peers(both.clone());
    assert!(is_cut_by(&other, "far", "scene"));
    assert_close(other.paint_view().previews["far"].x, 380.0);
    // And not when that drag gives it one itself.
    let mut elsewhere = frame_at(20.0, 500.0, 200.0, 100.0);
    elsewhere.id = "elsewhere".into();
    (theirs.x, theirs.y, theirs.frame_id) = (180.0, 520.0, Some("elsewhere".into()));
    both[1].preview = vec![theirs];
    let mut other = engine_with_scene([board, vec![elsewhere]].concat());
    other.set_peers(both);
    assert!(is_cut_by(&other, "far", "elsewhere"));
    assert!(is_cut_by(&other, "near", "scene"));

    // Taken out, the whole of it is seen whole; a change of size alone gives nobody a frame.
    let mut across = far(Some("scene"));
    (across.x, across.y) = (380.0, 200.0);
    let mut near = near(Some("scene"));
    near.x = 100.0;
    let mut other = engine_with_scene(vec![near.clone(), across, the_scene()]);
    near.width += 10.0;
    other.set_peers(ana(&["near"], vec![near.clone()]));
    assert!(is_cut_by(&other, "far", "scene"));
    let before = other.paint_view().static_revision;
    (near.x, near.frame_id) = (600.0, None);
    other.set_peers(ana(&["near"], vec![near]));
    let view = other.paint_view();
    assert!(!view.frame_clips.contains_key("far"));
    assert!(view.live.contains("far") || view.static_revision != before);
}

/// A path that goes through the edge of a frame crosses it, though one of its points lies on the
/// edge exactly, where neither of the two runs that meet there crosses anything. The oracle's
/// `segmentsIntersectAt` leaves both ends out as well (`segment.ts@1118751f:88-100`) and loses such
/// a line. Touching the edge from outside, or running along it, is still no crossing.
#[test]
fn a_path_through_the_edge_crosses_it_at_a_point_of_its_own_too() {
    let mut frame = frame_at(0.0, 0.0, 300.0, 100.0);
    frame.id = "scene".into();
    let path = |points: &[[f64; 2]], round: bool| {
        let mut line = connector(0.0, 0.0, 1.0, 1.0, DrawElementType::Line);
        let [x0, y0] = points[0];
        (line.x, line.y) = (x0, y0);
        line.width = points.iter().map(|p| p[0] - x0).fold(0.0, f64::max);
        line.height = points.iter().map(|p| p[1] - y0).fold(0.0, f64::max);
        line.points = Some(points.iter().map(|p| [p[0] - x0, p[1] - y0]).collect());
        line.roundness = round.then_some(1.0);
        line
    };
    let level = [[-200.0, 50.0], [-100.0, 50.0], [100.0, 50.0], [200.0, 50.0]];
    let crossing: [(&str, &[[f64; 2]]); 8] = [
        ("at a point", &[[-100.0, 50.0], [0.0, 50.0], [100.0, 50.0]]),
        ("bent at it", &[[-100.0, 20.0], [0.0, 50.0], [80.0, 90.0]]),
        (
            "resting on it",
            &[[-50.0, 20.0], [0.0, 20.0], [0.0, 60.0], [50.0, 60.0]],
        ),
        (
            "in, and back out",
            &[
                [-50.0, 20.0],
                [0.0, 50.0],
                [40.0, 50.0],
                [0.0, 80.0],
                [-50.0, 80.0],
            ],
        ),
        (
            "in by its corner",
            &[[-50.0, -50.0], [0.0, 0.0], [50.0, 50.0]],
        ),
        ("across a corner", &[[-50.0, -50.0], [50.0, 50.0]]),
        (
            "from edge to edge",
            &[[-50.0, 50.0], [0.0, 50.0], [300.0, 50.0], [350.0, 50.0]],
        ),
        ("between its points", &[[100.0, -50.0], [150.0, 50.0]]),
    ];
    assert!(
        element_intersects_frame(&path(&level, true), &frame),
        "sampled"
    );
    for (how, points) in crossing {
        assert!(
            element_intersects_frame(&path(points, false), &frame),
            "{how}"
        );
    }
    let outside: [(&str, &[[f64; 2]]); 6] = [
        (
            "touches with a point",
            &[[-50.0, 20.0], [0.0, 50.0], [-50.0, 80.0]],
        ),
        ("ends on it", &[[-50.0, 50.0], [0.0, 50.0]]),
        (
            "touches a corner",
            &[[-50.0, -20.0], [0.0, 0.0], [-20.0, -50.0]],
        ),
        ("passes a corner", &[[-50.0, 50.0], [50.0, -50.0]]),
        ("along the edge and past it", &[[0.0, -50.0], [0.0, 150.0]]),
        (
            "along it for a while",
            &[[-50.0, 20.0], [0.0, 20.0], [0.0, 60.0], [-50.0, 60.0]],
        ),
    ];
    for (how, points) in outside {
        let line = path(points, false);
        assert!(!element_overlaps_frame(&line, &frame), "{how}");
    }
    // Wholly inside, or on the edge from within: in it, and with nothing of it to cut.
    let inside = path(&[[0.0, 20.0], [100.0, 50.0], [0.0, 80.0]], false);
    assert!(element_in_frame_bounds(&inside, &frame));
    assert!(!needs_frame_clip(&inside, &frame));
    // A box is judged so too: against the edge from outside, and as high as the frame, where every
    // side of it lies along an edge or ends on one.
    assert!(!element_overlaps_frame(
        &box_at(-80.0, 20.0, 80.0, 40.0),
        &frame
    ));
    assert!(element_intersects_frame(
        &box_at(50.0, 0.0, 400.0, 100.0),
        &frame
    ));

    // What a person sees: such a child is cut at the edge.
    let mut child = path(&level, true);
    child.id = "child".into();
    child.frame_id = Some("scene".into());
    let engine = engine_with_scene(vec![child, frame]);
    assert!(is_cut_by(&engine, "child", "scene"));
}

// ---------------------------------------------- whether a frame cuts a thing, from frame to frame

/// Ten boxes across the right edge of the scene.
fn ten_across_the_edge() -> Vec<DrawElement> {
    let mut board: Vec<_> = (0..10)
        .map(|i| {
            let at = [380.0, 30.0 + 25.0 * f64::from(i), 60.0, 20.0];
            thing(&format!("across{i}"), at, Some("scene"))
        })
        .collect();
    board.push(the_scene());
    board
}

/// How many cuts painting `engine` works out.
fn cuts_to_paint(engine: &DrawEngine) -> u64 {
    let before = DrawEngine::debug_cuts_worked_out();
    let clips = engine.paint_view().frame_clips.len();
    assert!(clips >= 10, "setup: the ten are in sight, and cut");
    DrawEngine::debug_cuts_worked_out() - before
}

#[test]
fn whether_a_still_thing_is_cut_is_worked_out_once() {
    let mut board = ten_across_the_edge();
    board.push(thing("loose", [600.0, 400.0, 60.0, 40.0], None));
    let mut engine = engine_with_scene(board);
    assert_eq!(cuts_to_paint(&engine), 10, "the first frame asks of each");
    engine.pan_by(7.0, 3.0);
    let panned = cuts_to_paint(&engine);
    engine.pan_by(-7.0, -3.0);

    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(500.0, 450.0, false, false);
    engine.move_pointer(510.0, 460.0, false, false);
    cuts_to_paint(&engine);
    engine.move_pointer(520.0, 455.0, false, false);
    let drawn = cuts_to_paint(&engine);
    engine.end_pointer();

    drag_to(&mut engine, (630.0, 420.0), (650.0, 440.0));
    cuts_to_paint(&engine);
    engine.move_pointer(660.0, 445.0, false, false);
    let dragged = cuts_to_paint(&engine);
    assert_eq!(
        [panned, drawn, dragged],
        [0, 0, 0],
        "panned, mid-stroke, mid-drag"
    );
}

type Steps = Vec<(&'static str, Box<dyn Fn(&mut DrawEngine)>)>;

type Clips = std::collections::HashMap<String, WorldBounds>;

/// What is cut, as an engine that has painted nothing of this board yet has it.
fn cut_afresh(engine: &DrawEngine) -> Clips {
    engine_with_scene(engine.get_scene())
        .paint_view()
        .frame_clips
}

/// Ana's edit of `id`, as it comes in.
fn from_ana(engine: &mut DrawEngine, id: &str, edit: impl FnOnce(&mut DrawElement)) {
    let mut element = the(engine, id);
    edit(&mut element);
    element.version += 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [element] });
    assert!(engine.apply_remote_patch(&patch.to_string()), "{id}");
}

/// `part` lies across the edge of the scene and `far`, of its group, wholly outside it: `far`
/// is out of sight for as long as `part` is over the frame.
fn part_and_far() -> [DrawElement; 2] {
    let part = thing("part", [350.0, 100.0, 80.0, 60.0], Some("scene"));
    let far = thing("far", [600.0, 100.0, 80.0, 60.0], Some("scene"));
    [in_group(part, "g"), in_group(far, "g")]
}

/// What is kept of the last frame says nothing once the board has changed, whoever changed it
/// and whatever was painted in between.
#[test]
fn what_is_cut_after_a_change_is_what_a_fresh_board_has() {
    let mut shape = thing("shape", [200.0, 200.0, 80.0, 40.0], Some("scene"));
    shape.bound_text_id = Some("label".into());
    let mut label = text_at(210.0, 210.0, 60.0, 20.0);
    label.id = "label".into();
    label.text = Some("words".into());
    label.container_id = Some("shape".into());
    let inside = thing("inside", [60.0, 60.0, 60.0, 40.0], Some("scene"));
    let [part, far] = part_and_far();
    let mut scene = the_scene();
    scene.path_step = Some(0);
    let mut engine = engine_with_scene(vec![inside, shape, label, part, far, scene]);

    let selected = |ids: &[&str], then: fn(&mut DrawEngine)| -> Box<dyn Fn(&mut DrawEngine)> {
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        Box::new(move |engine| {
            engine.set_tool(DrawTool::Select);
            engine.select(ids.clone());
            then(engine);
        })
    };
    let ana = |id: &'static str, edit: fn(&mut DrawElement)| -> Box<dyn Fn(&mut DrawEngine)> {
        Box::new(move |engine| from_ana(engine, id, edit))
    };
    let undo = || -> Box<dyn Fn(&mut DrawEngine)> { Box::new(DrawEngine::undo) };
    // Every one of them changes what is cut, or what of it is where.
    let steps: Steps = vec![
        ("moved", Box::new(|e| drag(e, (90.0, 80.0), (390.0, 80.0)))),
        ("moved back", undo()),
        ("moved again", Box::new(DrawEngine::redo)),
        (
            "flipped",
            selected(&["inside", "shape"], |e| {
                e.flip_selection(FlipAxis::Horizontal)
            }),
        ),
        ("flipped back", undo()),
        ("moved back again", undo()),
        (
            "resized",
            selected(&["inside"], |e| {
                resize_by(e, "inside", HandleKind::Se, (350.0, 0.0))
            }),
        ),
        ("resized back", undo()),
        (
            "turned",
            ana("inside", |el| {
                (el.x, el.width, el.angle) = (0.0, 300.0, 1.5)
            }),
        ),
        (
            "turned back",
            ana("inside", |el| {
                (el.x, el.width, el.angle) = (60.0, 60.0, 0.0)
            }),
        ),
        (
            "frame moved",
            Box::new(|e| move_frame(e, "scene", (20.0, 250.0), (0.0, 40.0))),
        ),
        ("frame moved back", undo()),
        ("frame resized", ana("scene", |el| el.width = 230.0)),
        ("frame resized back", ana("scene", |el| el.width = 380.0)),
        (
            "frame deleted",
            selected(&["scene"], DrawEngine::delete_selection),
        ),
        ("frame back", undo()),
        ("out of the frame", ana("part", |el| el.frame_id = None)),
        (
            "in it",
            ana("part", |el| el.frame_id = Some("scene".into())),
        ),
        ("out of the group", ana("part", |el| el.group_ids.clear())),
        (
            "in it again",
            ana("part", |el| el.group_ids = vec!["g".into()]),
        ),
        (
            "ungrouped",
            selected(&["part", "far"], DrawEngine::ungroup_selection),
        ),
        ("grouped again", undo()),
        (
            "nudged clear",
            selected(&["part", "far"], |e| e.nudge_selection(80.0, 0.0)),
        ),
        ("nudged back", undo()),
        ("label across", ana("shape", |el| el.x = 350.0)),
        ("label back", ana("shape", |el| el.x = 200.0)),
        ("gone", ana("part", |el| el.is_deleted = true)),
    ];
    let mut before = engine.paint_view().frame_clips;
    assert_eq!(before, cut_afresh(&engine));
    assert!(before.contains_key("far"), "setup");
    for (name, step) in steps {
        step(&mut engine);
        let clips = engine.paint_view().frame_clips;
        assert_eq!(clips, cut_afresh(&engine), "{name}");
        assert_ne!(clips, before, "setup: {name} changes what is cut");
        before = clips;
    }

    // Another order, whose places the answers go by; and a film and a picture of the board in
    // between, which ask of other things than a frame does.
    from_ana(&mut engine, "shape", |el| el.x = 350.0);
    let cut = engine.paint_view().frame_clips;
    for mode in [ZOrderMode::Front, ZOrderMode::Backward, ZOrderMode::Back] {
        engine.select(vec!["inside".into()]);
        let was = order(&engine);
        engine.reorder_selection(mode);
        assert_ne!(order(&engine), was, "setup: {mode:?}");
        assert_eq!(engine.paint_view().frame_clips, cut, "{mode:?}");
    }
    engine.set_playback("scene", 0.0);
    engine.paint_view();
    from_ana(&mut engine, "inside", |el| el.x = 380.0);
    assert_eq!(
        engine.paint_view().frame_clips,
        cut_afresh(&engine),
        "played"
    );
    engine.clear_playback();
    from_ana(&mut engine, "shape", |el| el.x = 200.0);
    let bounds = element_rotated_bounds(&the_scene());
    let picture = ExportFrame::for_bounds(bounds, &ExportOptions::default());
    engine.export_view(&picture);
    assert_eq!(
        engine.paint_view().frame_clips,
        cut_afresh(&engine),
        "exported"
    );
}

/// In the middle of a drag, of one of a group and of its frame: what is painted at each move is
/// what an engine that had painted nothing until then paints.
#[test]
fn what_is_cut_in_the_middle_of_a_drag_is_worked_out_as_it_goes() {
    let drag_past = |id: &'static str, from: (f64, f64), way: &[(f64, f64)]| {
        let begun = || {
            let [part, far] = part_and_far();
            let still = thing("still", [380.0, 220.0, 60.0, 40.0], Some("scene"));
            let mut engine = engine_with_scene(vec![part, far, still, the_scene()]);
            engine.set_tool(DrawTool::Select);
            if id == "part" {
                engine.handle_double_click(from.0, from.1);
            } else {
                engine.select(vec![id.into()]);
            }
            engine
        };
        let mut warm = begun();
        warm.paint_view();
        warm.begin_pointer(from.0, from.1, false, false);
        let mut seen = Vec::new();
        for end in 1..=way.len() {
            let mut cold = begun();
            cold.begin_pointer(from.0, from.1, false, false);
            for to in &way[..end] {
                cold.move_pointer(to.0, to.1, false, false);
            }
            let to = way[end - 1];
            warm.move_pointer(to.0, to.1, false, false);
            let clips = warm.paint_view().frame_clips;
            assert_eq!(clips, cold.paint_view().frame_clips, "{id} at {to:?}");
            seen.push(clips.contains_key("far"));
        }
        warm.end_pointer();
        assert_eq!(warm.paint_view().frame_clips, cut_afresh(&warm), "{id}");
        seen
    };
    // Dropped out there it leaves the group, and `far` is alone outside the frame.
    let way = [
        (385.0, 200.0),
        (560.0, 400.0),
        (600.0, 400.0),
        (380.0, 130.0),
    ];
    assert_eq!(
        drag_past("part", (380.0, 130.0), &way),
        [true, false, false, true]
    );
    drag_past(
        "scene",
        (20.0, 250.0),
        &[(60.0, 250.0), (500.0, 250.0), (20.0, 250.0)],
    );
}

/// A drag carries on over the scene an undo leaves (`clipboard.rs` › `after_history_step`), and
/// what is dragged may be back in its group by it: the rest of the group is cut as it was.
#[test]
fn an_undo_in_the_middle_of_a_drag_brings_the_rest_of_the_group_with_it() {
    let mut line = connector(380.0, 100.0, 600.0, 100.0, DrawElementType::Arrow);
    line.id = "line".into();
    line.frame_id = Some("scene".into());
    let [_, far] = part_and_far();
    let mut engine = engine_with_scene(vec![in_group(line, "g"), far, the_scene()]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["line".into()]);
    drag(&mut engine, (380.0, 100.0), (480.0, 200.0));
    assert!(the(&engine, "line").group_ids.is_empty(), "setup: it left");
    drag_to(&mut engine, (480.0, 200.0), (490.0, 210.0));
    assert!(engine.debug_live().contains("line"), "setup: dragged again");
    assert!(
        !engine.paint_view().frame_clips.contains_key("far"),
        "setup"
    );
    engine.undo();
    assert_eq!(the(&engine, "line").group_ids, ["g"], "setup: back in it");
    assert!(engine.debug_live().contains("far"), "drawn afresh");
    assert!(engine.paint_view().frame_clips.contains_key("far"));
}

/// A previewed entrance shows the picture it was asked of (`animate_preview.rs` › `as_previewed`),
/// still and not live once it has arrived: whether that is cut says nothing of the stored one.
#[test]
fn a_picture_previewed_where_it_was_says_nothing_of_where_it_is() {
    let mut picture = straddler();
    picture.kind = DrawElementType::Image;
    picture.draw_plan = Some(std::sync::Arc::new(
        draw_engine::scene::draw_plan::DrawPlan::scribbled(),
    ));
    let mut engine = engine_with_scene(vec![picture, the_scene()]);
    engine.select(vec!["straddler".into()]);
    let draft = AnimationDraft {
        enter: Some(EntrancePatch::default()),
        ..AnimationDraft::default()
    };
    engine.preview_animation(Some(draft), Some(1e9));
    assert!(engine.debug_live().is_empty(), "setup: arrived");
    from_ana(&mut engine, "straddler", |el| el.x = 100.0);
    assert!(is_cut_by(&engine, "straddler", "scene"), "as it was");
    engine.preview_animation(None, None);
    assert!(engine.paint_view().frame_clips.is_empty(), "as it is");
}

/// What an act moves is live and the rest of its group is not (`live.rs` › `live_ids`), so an
/// edit of it then is in no static revision, and `far` is cut by where it is all the same.
#[test]
fn a_member_edited_while_an_act_moves_it_changes_what_is_cut_of_the_rest() {
    let [mut part, far] = part_and_far();
    part.joint = Some(Joint::at(0.0, 20.0));
    part.acts = Some(vec![Act {
        turn: Some(40.0),
        ..Act::new(0.0)
    }]);
    let mut engine = engine_with_scene(vec![part, far, the_scene()]);
    engine.handle_double_click(380.0, 130.0);
    assert_eq!(engine.get_selection().len(), 1, "setup: it alone");
    engine.preview_act(Some(0), None);
    for (x, cut) in [(350.0, true), (600.0, false), (350.0, true)] {
        if the(&engine, "part").x != x {
            from_ana(&mut engine, "part", |el| el.x = x);
        }
        let live = engine.debug_live();
        assert!(live.contains("part") && !live.contains("far"), "setup");
        let clips = engine.paint_view().frame_clips;
        assert_eq!(clips.contains_key("far"), cut, "at {x}");
    }
}

/// A frame a peer is moving cuts its children where it is seen, at every place it is seen in: a
/// preview is in no revision, and the children are not in it.
#[test]
fn a_frame_a_peer_is_moving_cuts_its_children_as_it_goes() {
    let inside = thing("inside", [60.0, 60.0, 60.0, 40.0], Some("scene"));
    let mut engine = engine_with_scene(vec![inside, the_scene()]);
    for (x, cut) in [(20.0, false), (80.0, true), (30.0, false)] {
        let mut moving = the_scene();
        moving.x = x;
        engine.set_peers(ana(&["scene"], vec![moving]));
        let clips = engine.paint_view().frame_clips;
        assert_eq!(clips.contains_key("inside"), cut, "at {x}");
    }
}

/// What the eraser is cutting is painted as its pieces, which are in no place of the scene, and
/// what is above them keeps its own answer.
#[test]
fn the_pieces_of_a_cut_take_no_answer_from_what_is_above_them() {
    let mut line = connector(100.0, 250.0, 600.0, 250.0, DrawElementType::Line);
    line.id = "line".into();
    line.frame_id = Some("scene".into());
    let inside = thing("inside", [60.0, 60.0, 60.0, 40.0], Some("scene"));
    let mut engine = engine_with_scene(vec![line, straddler(), inside, the_scene()]);
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    // Down, up and down again across the line: a piece more at each, and nothing else moves.
    engine.begin_pointer(150.0, 200.0, false, false);
    for (i, (x, y)) in [(150.0, 290.0), (250.0, 200.0), (350.0, 290.0)]
        .into_iter()
        .enumerate()
    {
        engine.move_pointer(x, y, false, false);
        let view = engine.paint_view();
        assert_eq!(view.elements.len(), 5 + i, "setup: cut in pieces");
        let of = |id: &str| view.frame_clips.contains_key(id);
        assert_eq!([of("straddler"), of("inside")], [true, false], "at {x}");
    }
}
