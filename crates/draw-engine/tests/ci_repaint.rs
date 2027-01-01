//! Every gesture that changes the picture asks for a frame.
//!
//! The frame loop only paints when the engine says it is dirty. So a gesture can update
//! its state perfectly and still show nothing — the state is right, and nobody asked for
//! the pixels to catch up. Nothing about that is visible from the state, which is exactly
//! why it survives: every selection test passes, because they all read the state.
//!
//! Found through `editor-inspector`: mid-marquee, `get_pointer_state` reported
//! `kind: "marquee"`, and `region_ink` over the inside of the rectangle read **0**. The
//! `Marquee` arm updated `current` and never called `request_draw`; the `Lasso` arm right
//! above it did. So the lasso drew its trail and the rubber band drew nothing at all.
//!
//! One test per gesture rather than one for the marquee, because this is a class of bug
//! and the next arm someone adds to `advance_interaction` can have it too.

mod common;
use common::*;
use draw_engine::*;

/// Clears the dirty flag, runs `step`, and says whether it asked for a frame.
///
/// `take_dirty` rather than `needs_frame`: the latter also reports motion easing, which
/// would pass a gesture that forgot to ask on the strength of an earlier one.
fn asked_for_a_frame(engine: &mut DrawEngine, step: impl FnOnce(&mut DrawEngine)) -> bool {
    engine.take_dirty();
    step(engine);
    engine.take_dirty()
}

fn board() -> (DrawEngine, String) {
    let shape = filled(box_at(100.0, 100.0, 120.0, 80.0));
    let id = shape.id.clone();
    let mut engine = engine_with_scene(vec![shape]);
    engine.set_tool(DrawTool::Select);
    (engine, id)
}

// ---------------------------------------------------------------------------
// The bug
// ---------------------------------------------------------------------------

#[test]
fn dragging_a_marquee_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.begin_pointer(400.0, 300.0, false, false);

    assert!(
        asked_for_a_frame(&mut engine, |e| e.move_pointer(500.0, 380.0, false, false)),
        "the rubber band grew and nothing asked for it to be painted"
    );
}

/// And the frame, once painted, shows the rectangle where the pointer now is — not where
/// it was pressed. Asking for a frame is only half of it.
#[test]
fn the_marquee_in_the_paint_view_follows_the_pointer() {
    let (mut engine, _) = board();
    engine.begin_pointer(400.0, 300.0, false, false);
    engine.move_pointer(500.0, 380.0, false, false);

    let rect = engine
        .paint_view()
        .marquee
        .expect("a marquee is in progress");
    assert_close(rect.min_x, 400.0);
    assert_close(rect.min_y, 300.0);
    assert_close(rect.max_x, 500.0);
    assert_close(rect.max_y, 380.0);
}

#[test]
fn releasing_a_marquee_asks_for_a_frame_to_clear_it() {
    let (mut engine, _) = board();
    engine.begin_pointer(400.0, 300.0, false, false);
    engine.move_pointer(500.0, 380.0, false, false);

    assert!(
        asked_for_a_frame(&mut engine, DrawEngine::end_pointer),
        "the rectangle would stay on screen after the gesture ended"
    );
    assert!(engine.paint_view().marquee.is_none());
}

// ---------------------------------------------------------------------------
// The rest of the class
// ---------------------------------------------------------------------------

/// The control — the gesture that already did it, and the one it is compared against.
#[test]
fn dragging_a_lasso_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Lasso);
    engine.begin_pointer(400.0, 300.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(480.0, 340.0, false, false)));
}

#[test]
fn moving_a_selection_asks_for_a_frame() {
    let (mut engine, id) = board();
    engine.select(vec![id]);
    engine.begin_pointer(160.0, 140.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(200.0, 170.0, false, false)));
}

#[test]
fn resizing_asks_for_a_frame() {
    let (mut engine, id) = board();
    engine.select(vec![id]);
    // South-east handle: `handle_offset` outside the corner at (220, 180).
    engine.begin_pointer(228.0, 188.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(260.0, 220.0, false, false)));
}

#[test]
fn drawing_a_shape_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(400.0, 300.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(480.0, 360.0, false, false)));
}

#[test]
fn drawing_freehand_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(400.0, 300.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(430.0, 320.0, false, false)));
}

#[test]
fn drawing_a_line_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Line);
    engine.begin_pointer(400.0, 300.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(520.0, 360.0, false, false)));
}

#[test]
fn a_path_being_placed_asks_for_a_frame_as_the_cursor_moves() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Line);
    engine.begin_pointer(400.0, 300.0, false, false);
    engine.end_pointer();

    assert!(asked_for_a_frame(&mut engine, |e| e.move_pointer(520.0, 360.0, false, false)));
}

#[test]
fn panning_asks_for_a_frame() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Hand);
    engine.begin_pointer(400.0, 300.0, false, false);

    // `needs_frame` rather than the dirty flag: a pan is driven by camera motion, which
    // keeps the loop awake through `in_motion` rather than by marking the scene dirty.
    engine.move_pointer(440.0, 330.0, false, false);
    assert!(engine.needs_frame());
}

/// The point a press takes is filled in ([`PaintView::active_handle`]), before any move.
#[test]
fn a_press_on_a_point_of_a_line_asks_for_a_frame() {
    let line = connector(100.0, 300.0, 300.0, 300.0, DrawElementType::Line);
    let id = line.id.clone();
    let mut engine = engine_with_scene(vec![line]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec![id]);
    let at = engine.paint_view().linear_handles[0];
    // Held already: a press that changes which point is held asks for that.
    engine.begin_pointer(at.x, at.y, false, false);
    engine.end_pointer();

    let asked = asked_for_a_frame(&mut engine, |e| e.begin_pointer(at.x, at.y, false, false));
    assert!(engine.paint_view().active_handle.is_some(), "setup");
    assert!(asked, "the point would be filled in by the first move only");
}

/// Alt binds exactly where the end is, so the dot on the side it would snap to goes.
#[test]
fn alt_over_a_shape_asks_for_a_frame_to_take_the_midpoint_off() {
    let (mut engine, _) = board();
    engine.set_tool(DrawTool::Arrow);
    engine.hover_pointer(225.0, 142.0);
    assert!(engine.paint_view().binding_midpoint.is_some(), "setup");

    let asked = asked_for_a_frame(&mut engine, |e| {
        e.set_alt_held(true);
        e.hover_pointer(225.0, 142.0);
    });
    assert!(engine.paint_view().binding_midpoint.is_none(), "setup");
    assert!(asked, "the dot would stay with Alt held");
}

/// The arrow tool's halo goes with the tool, and a key changes it with the pointer still.
#[test]
fn leaving_the_arrow_tool_asks_for_a_frame_to_take_the_halo_off() {
    let asked = [DrawTool::Select, DrawTool::Text].map(|tool| {
        // Over the shape, and over nothing.
        [(225.0, 142.0), (500.0, 400.0)].map(|(x, y)| {
            let (mut engine, _) = board();
            engine.set_tool(DrawTool::Arrow);
            engine.hover_pointer(x, y);
            let lit = engine.paint_view().binding_highlight.is_some();
            assert_eq!(lit, x < 300.0, "setup");
            let asked = asked_for_a_frame(&mut engine, |e| e.set_tool(tool));
            assert!(engine.paint_view().binding_highlight.is_none());
            asked
        })
    });
    assert_eq!(asked, [[true, false]; 2], "lit, and with nothing lit");
}

#[test]
fn a_right_button_that_takes_over_a_marquee_asks_for_a_frame_to_clear_it() {
    let (mut engine, _) = board();
    engine.begin_pointer(400.0, 300.0, false, false);
    engine.move_pointer(500.0, 380.0, false, false);

    assert!(asked_for_a_frame(&mut engine, |e| {
        e.begin_secondary_pan(500.0, 380.0, 1);
    }));
    assert!(engine.paint_view().marquee.is_none());
}

// ---------------------------------------------------------------------------
// The frames that are due, and the ones that would paint the same picture again
// ---------------------------------------------------------------------------

/// A frame of the host's loop at `now`: whether the board was painted.
fn painted_at(engine: &mut DrawEngine, now: f64) -> bool {
    let due = engine.frame_due(now);
    if due {
        engine.take_dirty();
    }
    due
}

/// A camera that has moved is in motion for a while after, and the loop turns until the
/// settled picture is painted. In between there is nothing to paint.
#[test]
fn a_camera_standing_still_in_the_motion_window_owes_no_frame() {
    let moves: [fn(&mut DrawEngine); 3] = [
        |e| e.pan_by(14.0, 9.0),
        |e| e.wheel_zoom(400.0, 300.0, 50.0),
        |e| e.zoom_at(400.0, 300.0, 1.1),
    ];
    let painted = moves.map(|step| {
        let (mut engine, _) = board();
        painted_at(&mut engine, 0.0);
        step(&mut engine);
        let (mut now, mut painted) = (0.0, 0);
        while engine.needs_frame() {
            now += 16.0;
            painted += u32::from(painted_at(&mut engine, now));
        }
        assert!(now > 140.0, "the loop stopped before the settled picture");
        assert!(!engine.in_motion());
        painted
    });
    assert_eq!(painted, [2, 2, 2], "the move, and the settled picture");
}

#[test]
fn a_camera_that_moves_at_every_frame_is_painted_at_every_frame() {
    let (mut engine, _) = board();
    for step in 1..30 {
        engine.pan_by(3.0, 1.0);
        assert!(painted_at(&mut engine, f64::from(step) * 16.0));
    }
}

#[test]
fn what_changes_while_the_camera_settles_is_painted_at_once() {
    let (mut engine, id) = board();
    engine.pan_by(14.0, 9.0);
    painted_at(&mut engine, 16.0);

    engine.select(vec![id]);
    assert!(painted_at(&mut engine, 32.0), "a selection");
    engine.delete_selection();
    assert!(painted_at(&mut engine, 48.0), "a deletion");
    engine.undo();
    assert!(painted_at(&mut engine, 64.0), "an undo");
    engine.set_viewport(700.0, 500.0, 1.0);
    assert!(painted_at(&mut engine, 80.0), "a resized window");
}

/// A short stroke of this screen's laser, or of a peer's, let go at 8 ms.
fn flick(peers: bool) -> DrawEngine {
    let (mut engine, _) = board();
    if peers {
        engine.set_now(0.0);
        engine.peer_laser("ana", "#2f9e44", 10.0, 10.0, true);
        engine.set_now(8.0);
        engine.peer_laser("ana", "#2f9e44", 60.0, 10.0, true);
        engine.peer_laser("ana", "#2f9e44", 60.0, 10.0, false);
    } else {
        engine.set_tool(DrawTool::Laser);
        engine.set_now(0.0);
        engine.begin_pointer(10.0, 10.0, false, false);
        engine.set_now(8.0);
        engine.move_pointer(60.0, 10.0, false, false);
        engine.end_pointer();
    }
    engine
}

/// The stroke is dropped whenever the clock moves, and that is not always the frame's doing:
/// any call of the host's moves it. The frame that takes the stroke off is due either way.
#[test]
fn a_laser_that_dies_while_the_camera_settles_is_taken_off_at_once() {
    let taken_off =
        [(false, false), (false, true), (true, false), (true, true)].map(|(peers, host_call)| {
            let mut engine = flick(peers);
            engine.set_now(950.0);
            engine.pan_by(14.0, 9.0);
            assert!(painted_at(&mut engine, 960.0));
            assert!(painted_at(&mut engine, 976.0), "it fades in every frame");
            if host_call {
                engine.set_now(1010.0);
            }
            let taken_off = painted_at(&mut engine, 1016.0);
            assert!(engine.in_motion(), "setup: the camera is still settling");
            assert!(!painted_at(&mut engine, 1032.0), "gone, and painted so");
            taken_off
        });
    assert_eq!(
        taken_off, [true; 4],
        "own, own + call, peer's, peer's + call"
    );
}

/// A camera on its way is somewhere else in every frame, to the last, where it lands.
#[test]
fn an_eased_camera_is_painted_at_every_step_to_the_last() {
    let (mut engine, _) = board();
    engine.pan_by(14.0, 9.0);
    painted_at(&mut engine, 16.0);
    engine.zoom_in();
    let mut now = 16.0;
    while engine.needs_frame() {
        now += 16.0;
        assert!(painted_at(&mut engine, now), "not painted at {now}");
    }
    assert!(now > 250.0, "setup: it took its time");
    assert_close(engine.camera.scale, 1.2);
}

/// Every picture of a film is painted, asked for or not: the host takes each from the canvas.
#[test]
fn every_picture_of_a_film_is_painted() {
    let (mut engine, _) = board();
    engine.set_now(1000.0);
    engine.pan_by(14.0, 9.0);
    engine.begin_film(1920, 1080);
    for picture in 0..5 {
        assert!(painted_at(&mut engine, 1000.0 + f64::from(picture)));
    }
}
