//! Shift+1, Shift+2 and Shift+3: the oracle's three fits (`actions/actionCanvas.tsx@1118751f:
//! 290-410`), each `zoomToFitBounds` over the room the chrome leaves plus a 24px margin
//! (`App.viewport.ts@1118751f:586-606`), eased here where the oracle jumps.
//!
//! - Shift+1, `zoomToFit`: everything, zoomed out to hold it or in, up to 100%.
//! - Shift+2, `zoomToFitSelectionInViewport`: the selection the same way — everything
//!   when nothing is selected.
//! - Shift+3, `zoomToFitSelection`: the selection at whatever zoom fills the room.
//!
//! The expected cameras are worked out by hand on an 800x600 canvas, whose room is
//! 752x552 with its middle at (400, 300).

mod common;
use common::*;
use draw_engine::*;

/// Past the 250ms ease, where the camera lands.
fn landed(engine: &mut DrawEngine) -> Camera {
    engine.set_now(1000.0);
    engine.camera
}

fn assert_camera(ours: Camera, x: f64, y: f64, scale: f64) {
    assert_close(ours.scale, scale);
    assert_close(ours.x, x);
    assert_close(ours.y, y);
}

/// A 100x60 box at (0, 0) and another at (1900, 940): 2000x1000 in all.
fn two_far_boxes() -> (DrawElement, DrawElement) {
    (
        box_at(0.0, 0.0, 100.0, 60.0),
        box_at(1900.0, 940.0, 100.0, 60.0),
    )
}

#[test]
fn shift_one_holds_a_small_board_at_100_percent() {
    let mut engine = engine_with_scene(vec![box_at(2000.0, 0.0, 100.0, 60.0)]);
    engine.set_now(0.0);
    engine.zoom_to_fit();
    // 752/100 would be 7.52; scale-down stops at 1. Centre (2050, 30) to (400, 300).
    assert_camera(landed(&mut engine), -1650.0, 270.0, 1.0);
}

#[test]
fn shift_one_zooms_out_to_hold_a_large_board() {
    let (a, b) = two_far_boxes();
    let mut engine = engine_with_scene(vec![a, b]);
    engine.set_now(0.0);
    engine.zoom_to_fit();
    // min(752/2000, 552/1000) = 0.376; centre (1000, 500).
    assert_camera(landed(&mut engine), 400.0 - 376.0, 300.0 - 188.0, 0.376);
}

#[test]
fn shift_one_ignores_the_selection() {
    let (a, b) = two_far_boxes();
    let mut engine = engine_with_scene(vec![a.clone(), b]);
    engine.select(vec![a.id]);
    engine.set_now(0.0);
    engine.zoom_to_fit();
    assert_camera(landed(&mut engine), 24.0, 112.0, 0.376);
}

#[test]
fn shift_two_frames_the_selection_no_closer_than_100_percent() {
    let (a, b) = two_far_boxes();
    let mut engine = engine_with_scene(vec![a.clone(), b]);
    engine.select(vec![a.id]);
    engine.set_now(0.0);
    engine.zoom_to_fit_selection_in_viewport();
    // Centre (50, 30) to (400, 300), at 1.
    assert_camera(landed(&mut engine), 350.0, 270.0, 1.0);
}

#[test]
fn shift_three_fills_the_room_with_the_selection() {
    let (a, b) = two_far_boxes();
    let mut engine = engine_with_scene(vec![a.clone(), b]);
    engine.select(vec![a.id]);
    engine.set_now(0.0);
    engine.zoom_to_fit_selection();
    // min(752/100, 552/60) = 7.52.
    assert_camera(
        landed(&mut engine),
        400.0 - 50.0 * 7.52,
        300.0 - 30.0 * 7.52,
        7.52,
    );
}

#[test]
fn with_nothing_selected_shift_two_and_three_fit_everything() {
    let (a, b) = two_far_boxes();
    let mut engine = engine_with_scene(vec![a, b]);
    engine.set_now(0.0);
    engine.zoom_to_fit_selection_in_viewport();
    assert_camera(landed(&mut engine), 24.0, 112.0, 0.376);

    let mut engine = engine_with_scene(vec![box_at(0.0, 0.0, 100.0, 60.0)]);
    engine.set_now(0.0);
    engine.zoom_to_fit_selection();
    assert_camera(
        landed(&mut engine),
        400.0 - 50.0 * 7.52,
        300.0 - 30.0 * 7.52,
        7.52,
    );
}

#[test]
fn a_fit_keeps_clear_of_the_chrome() {
    let mut engine = engine_with_scene(vec![box_at(2000.0, 0.0, 100.0, 60.0)]);
    // A 60px toolbar across the top: the room runs from 84 to 576, its middle at 330.
    engine.set_viewport_offsets(Offsets {
        top: 60.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    });
    engine.set_now(0.0);
    engine.zoom_to_fit();
    assert_camera(landed(&mut engine), -1650.0, 300.0, 1.0);
}

/// `getCommonBounds` of nothing is `[0, 0, 0, 0]`, and the oracle divides by its size
/// unguarded: scale-down stops at 100%, contain runs to its zoom limit, 3000%.
#[test]
fn an_empty_board_is_fitted_as_the_origin_as_the_oracle_does() {
    for fit in [
        DrawEngine::zoom_to_fit,
        DrawEngine::zoom_to_fit_selection_in_viewport,
    ] {
        let mut engine = engine_with_scene(vec![]);
        engine.set_now(0.0);
        fit(&mut engine);
        assert_camera(landed(&mut engine), 400.0, 300.0, 1.0);
    }
}

/// A departure from the oracle (2026-12-30), which goes to 3000% here: there is nothing to
/// fill the room with, so the view stays where it is.
#[test]
fn shift_three_on_an_empty_board_does_nothing() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_now(0.0);
    engine.set_camera(Camera {
        x: 120.0,
        y: -40.0,
        scale: 0.5,
    });
    let before = engine.camera;
    engine.zoom_to_fit_selection();
    assert_eq!(engine.camera_target(), before);
    assert_eq!(landed(&mut engine), before);
}

/// A host easing the camera itself asks where the engine's own ease is headed, so it can
/// step aside rather than cancel it on its next frame.
#[test]
fn while_a_fit_eases_the_camera_target_is_where_it_lands() {
    let mut engine = engine_with_scene(vec![box_at(2000.0, 0.0, 100.0, 60.0)]);
    engine.set_now(0.0);
    let start = engine.camera;
    assert_eq!(engine.camera_target(), start);
    engine.zoom_to_fit();
    assert_eq!(engine.camera, start);
    assert_camera(engine.camera_target(), -1650.0, 270.0, 1.0);
    let landed = landed(&mut engine);
    assert_eq!(engine.camera_target(), landed);
}

/// Rows opened over what they are about to change: it is moved out from under them, by no
/// more than it takes and at the same zoom.
mod beside {
    use super::*;

    /// A 400 × 800 board with a 60 wide bar down its left side, and one 100 × 40 box on it.
    fn held(x: f64, y: f64) -> DrawEngine {
        let mut engine = engine_with_scene(vec![box_at(x, y, 100.0, 40.0)]);
        engine.set_viewport(400.0, 800.0, 1.0);
        engine.set_reduced_motion(true);
        engine.set_viewport_offsets(Offsets {
            left: 60.0,
            ..Default::default()
        });
        engine.select_all();
        engine
    }

    fn covered(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> WorldBounds {
        WorldBounds {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    fn moved(engine: &DrawEngine) -> (f64, f64) {
        assert_eq!(engine.camera.scale, 1.0, "the zoom stays");
        (engine.camera.x, engine.camera.y)
    }

    #[test]
    fn a_sheet_across_the_foot_sends_it_up() {
        let sheet = covered(10.0, 350.0, 390.0, 730.0);
        let mut engine = held(100.0, 400.0);
        engine.show_selection_beside(sheet);
        // Its foot is 24 above the sheet.
        assert_eq!(moved(&engine), (0.0, 350.0 - 24.0 - 440.0));
        // Again, and for one that was never under it, nothing moves.
        engine.show_selection_beside(sheet);
        assert_eq!(moved(&engine), (0.0, -114.0));
        let mut engine = held(100.0, 300.0);
        engine.show_selection_beside(sheet);
        assert_eq!(moved(&engine), (0.0, 0.0));
        engine.clear_selection();
        engine.show_selection_beside(covered(0.0, 0.0, 400.0, 800.0));
        assert_eq!(moved(&engine), (0.0, 0.0), "nothing selected");
    }

    #[test]
    fn a_popover_by_the_side_sends_it_the_short_way() {
        // Under its right edge: across, and not up.
        let mut engine = held(200.0, 400.0);
        engine.show_selection_beside(covered(70.0, 300.0, 220.0, 700.0));
        assert_eq!(moved(&engine), (44.0, 0.0));
        // No room for it there: up.
        engine.set_viewport(330.0, 800.0, 1.0);
        engine.pan_by(-44.0, 0.0);
        engine.show_selection_beside(covered(70.0, 300.0, 220.0, 700.0));
        assert_eq!(moved(&engine), (0.0, 300.0 - 24.0 - 440.0));
    }

    #[test]
    fn one_too_big_for_any_side_shows_its_top() {
        let mut engine = engine_with_scene(vec![box_at(80.0, 200.0, 300.0, 500.0)]);
        engine.set_viewport(400.0, 800.0, 1.0);
        engine.set_reduced_motion(true);
        engine.select_all();
        engine.show_selection_beside(covered(10.0, 350.0, 390.0, 730.0));
        assert_eq!(moved(&engine), (0.0, 24.0 - 200.0));
    }
}

/// A phone's chrome with a sheet open: a header across the top, and half the screen gone.
fn under_a_sheet(engine: &mut DrawEngine) {
    engine.set_viewport_offsets(Offsets {
        top: 50.0,
        right: 0.0,
        bottom: 300.0,
        left: 0.0,
    });
}

fn a_scene(x: f64, y: f64, width: f64, height: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y,
            width,
            height,
        },
    );
    frame.id = "scene".into();
    frame
}

/// The box of `element` on the screen.
fn on_screen(camera: Camera, element: &DrawElement) -> [f64; 4] {
    let from = world_to_screen(camera, element.x, element.y);
    let to = world_to_screen(
        camera,
        element.x + element.width,
        element.y + element.height,
    );
    [from.x, from.y, to.x, to.y]
}

#[test]
fn a_scene_half_under_a_sheet_is_brought_wholly_above_it() {
    let scene = a_scene(100.0, 100.0, 500.0, 400.0);
    let mut engine = engine_with_scene(vec![scene.clone()]);
    under_a_sheet(&mut engine);
    engine.set_now(0.0);
    let takes = engine.show_in_room(Some("scene"));
    assert_close(takes, 250.0);
    assert_close(engine.show_in_room(Some("scene")), 250.0);
    let [left, top, right, bottom] = on_screen(landed(&mut engine), &scene);
    assert!(left >= 0.0 && right <= 800.0, "{left} {right}");
    assert!(top >= 50.0 && bottom <= 300.0, "{top} {bottom}");
}

#[test]
fn a_scene_already_in_the_free_part_does_not_move() {
    // Eight pixels from the sheet: nearer than a fit leaves it, and in sight all the same.
    let mut engine = engine_with_scene(vec![a_scene(100.0, 60.0, 300.0, 232.0)]);
    under_a_sheet(&mut engine);
    engine.set_now(0.0);
    assert_close(engine.show_in_room(Some("scene")), 0.0);
    assert_camera(landed(&mut engine), 0.0, 0.0, 1.0);
}

#[test]
fn with_no_scene_the_selection_is_brought_and_with_nothing_nothing_is() {
    let thing = box_at(2000.0, 0.0, 100.0, 60.0);
    let mut engine = engine_with_scene(vec![thing.clone()]);
    under_a_sheet(&mut engine);
    engine.set_now(0.0);
    assert_close(engine.show_in_room(None), 0.0);
    assert_close(engine.show_in_room(Some("nobody")), 0.0);
    assert_camera(landed(&mut engine), 0.0, 0.0, 1.0);
    engine.select(vec![thing.id.clone()]);
    engine.set_now(0.0);
    assert!(engine.show_in_room(None) > 0.0);
    // Its middle in the middle of what is left, at 100% and no closer.
    assert_camera(landed(&mut engine), 400.0 - 2050.0, 175.0 - 30.0, 1.0);
}

#[test]
fn asked_for_less_motion_it_is_there_at_once() {
    let mut engine = engine_with_scene(vec![a_scene(100.0, 400.0, 300.0, 200.0)]);
    under_a_sheet(&mut engine);
    engine.set_reduced_motion(true);
    assert_close(engine.show_in_room(Some("scene")), 0.0);
    assert!(engine.camera.y < 0.0, "{:?}", engine.camera);
}

fn named(mut scene: DrawElement, id: &str) -> DrawElement {
    scene.id = id.into();
    scene
}

#[test]
fn the_scene_in_view_is_the_one_that_fills_what_is_seen() {
    // Two scenes side by side, the second one further to the right than the canvas is wide.
    let first = named(a_scene(0.0, 0.0, 700.0, 500.0), "first");
    let second = named(a_scene(900.0, 0.0, 700.0, 500.0), "second");
    let mut engine = engine_with_scene(vec![first, second]);
    assert_eq!(engine.scene_in_view().as_deref(), Some("first"));
    engine.camera.x = -400.0;
    assert_eq!(engine.scene_in_view().as_deref(), Some("first"));
    engine.camera.x = -900.0;
    assert_eq!(engine.scene_in_view().as_deref(), Some("second"));
    // Nowhere near one.
    engine.camera.x = -9000.0;
    assert_eq!(engine.scene_in_view(), None);
}

#[test]
fn a_scene_under_the_chrome_is_not_in_view_and_a_moving_camera_is_judged_where_it_goes() {
    // The first is above the sheet, the second behind it.
    let above = named(a_scene(200.0, 60.0, 300.0, 200.0), "above");
    let behind = named(a_scene(0.0, 310.0, 800.0, 290.0), "behind");
    let mut engine = engine_with_scene(vec![above, behind]);
    assert_eq!(engine.scene_in_view().as_deref(), Some("behind"));
    under_a_sheet(&mut engine);
    assert_eq!(engine.scene_in_view().as_deref(), Some("above"));
    engine.set_now(0.0);
    assert!(engine.show_in_room(Some("behind")) > 0.0);
    assert_eq!(engine.scene_in_view().as_deref(), Some("behind"));
}

#[test]
fn a_board_with_no_scene_has_none_in_view() {
    let engine = engine_with_scene(vec![box_at(0.0, 0.0, 700.0, 500.0)]);
    assert_eq!(engine.scene_in_view(), None);
}
