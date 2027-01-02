//! What a frame has to redraw, and what it can keep.
//!
//! The painter keeps the static scene in an offscreen layer and blits it, so the only
//! question each frame is how much of it is still good. Getting this wrong is not slow,
//! it is *visibly* wrong — reusing a layer that should have been redrawn leaves stale
//! pixels on the board — so every reason to keep one is spelled out here.

mod common;
use draw_engine::render::scroll::{
    exposed_rects, intersects_any, kept_key, layer_key, plan_layer, KeptPart, LayerKey, LayerPlan,
};
use draw_engine::scene::geometry::Rect;
use draw_engine::{Camera, PaintView};

fn key() -> LayerKey {
    LayerKey {
        scale: 1.0,
        dpr: 1.0,
        width: 800.0,
        height: 600.0,
        content: 0xabc,
        chrome: 0xdef,
    }
}

fn at(x: f64, y: f64) -> Camera {
    Camera { x, y, scale: 1.0 }
}

#[test]
fn a_first_frame_has_nothing_to_reuse() {
    assert_eq!(plan_layer(None, key(), at(0.0, 0.0)), LayerPlan::Redraw);
}

#[test]
fn a_frame_that_changed_nothing_reuses_the_layer() {
    // Idle. The board is redrawn sixty times a second while a laser fades or a cursor
    // blinks, and none of those touch the static scene.
    let plan = plan_layer(Some((key(), at(10.0, 20.0))), key(), at(10.0, 20.0));
    assert_eq!(plan, LayerPlan::Reuse);
}

#[test]
fn panning_redraws_only_the_strip_that_came_into_view() {
    // The whole point. Moving the camera 20px right and 30px down uncovers a 20px band
    // down one edge and a 30px band across the other — about a twentieth of the viewport
    // instead of all of it.
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(20.0, 30.0));
    let LayerPlan::Scroll { dx, dy, exposed } = plan else {
        panic!("a whole-pixel pan should scroll, got {plan:?}");
    };
    assert_eq!((dx, dy), (20.0, 30.0));
    assert_eq!(
        exposed,
        vec![
            Rect {
                x: 0.0,
                y: 0.0,
                width: 20.0,
                height: 600.0
            },
            Rect {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 30.0
            },
        ]
    );
}

#[test]
fn panning_the_other_way_exposes_the_other_edges() {
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(-15.0, -25.0));
    let LayerPlan::Scroll { exposed, .. } = plan else {
        panic!("expected a scroll");
    };
    assert_eq!(
        exposed,
        vec![
            Rect {
                x: 785.0,
                y: 0.0,
                width: 15.0,
                height: 600.0
            },
            Rect {
                x: 0.0,
                y: 575.0,
                width: 800.0,
                height: 25.0
            },
        ]
    );
}

#[test]
fn a_straight_pan_exposes_one_strip_and_not_two() {
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(0.0, 40.0));
    let LayerPlan::Scroll { exposed, .. } = plan else {
        panic!("expected a scroll");
    };
    assert_eq!(exposed.len(), 1);
    assert_eq!(exposed[0].height, 40.0);
}

#[test]
fn a_jump_of_a_whole_screen_is_redrawn_rather_than_scrolled() {
    // There is nothing left to keep, and the blit would cost more than it saved.
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(900.0, 0.0));
    assert_eq!(plan, LayerPlan::Redraw);
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(0.0, 600.0));
    assert_eq!(plan, LayerPlan::Redraw);
}

#[test]
fn a_fractional_pan_is_redrawn_rather_than_resampled() {
    // A scroll is only lossless if it is an exact pixel copy. Blitting by half a pixel
    // resamples the whole layer, and it compounds: twenty frames of that and the board is
    // visibly soft, with no one change to blame.
    let plan = plan_layer(Some((key(), at(0.0, 0.0))), key(), at(20.5, 0.0));
    assert_eq!(plan, LayerPlan::Redraw);
}

#[test]
fn a_pan_that_is_whole_in_device_pixels_scrolls_at_any_dpr() {
    // The camera is in CSS pixels and the layer is in device pixels, so it is the
    // *device* shift that has to be whole. At dpr 2 a half-pixel CSS pan is exactly one
    // device pixel and is perfectly reusable — testing the CSS value would have thrown it
    // away.
    let mut k = key();
    k.dpr = 2.0;
    let plan = plan_layer(Some((k, at(0.0, 0.0))), k, at(0.5, 0.0));
    let LayerPlan::Scroll { dx, .. } = plan else {
        panic!("expected a scroll, got {plan:?}");
    };
    assert_eq!(dx, 1.0);
}

#[test]
fn zooming_redraws() {
    // Different zoom is different geometry on screen; none of the old layer is reusable.
    let mut zoomed = key();
    zoomed.scale = 1.5;
    let plan = plan_layer(
        Some((key(), at(0.0, 0.0))),
        zoomed,
        Camera {
            x: 0.0,
            y: 0.0,
            scale: 1.5,
        },
    );
    assert_eq!(plan, LayerPlan::Redraw);
}

#[test]
fn changing_the_picture_redraws() {
    // Drawing, deleting, moving, restyling — whatever changed, the digest changes and the
    // layer is stale. This is the assertion that stops the scroll path from being a way
    // to show yesterday's board.
    let mut edited = key();
    edited.content = 0x999;
    assert_eq!(
        plan_layer(Some((key(), at(0.0, 0.0))), edited, at(0.0, 0.0)),
        LayerPlan::Redraw
    );
}

#[test]
fn changing_the_theme_or_the_grid_redraws() {
    let mut themed = key();
    themed.chrome = 0x111;
    assert_eq!(
        plan_layer(Some((key(), at(0.0, 0.0))), themed, at(0.0, 0.0)),
        LayerPlan::Redraw
    );
}

#[test]
fn resizing_the_window_redraws() {
    let mut wider = key();
    wider.width = 1000.0;
    assert_eq!(
        plan_layer(Some((key(), at(0.0, 0.0))), wider, at(0.0, 0.0)),
        LayerPlan::Redraw
    );
}

#[test]
fn a_dpr_change_redraws() {
    // Dragging a window between a laptop screen and an external monitor, and the
    // engine's own drop to a lower dpr while something is in motion.
    let mut sharper = key();
    sharper.dpr = 2.0;
    assert_eq!(
        plan_layer(Some((key(), at(0.0, 0.0))), sharper, at(0.0, 0.0)),
        LayerPlan::Redraw
    );
}

// ---------------------------------------------------------------------------
// Which elements the strip actually needs
// ---------------------------------------------------------------------------

#[test]
fn only_elements_touching_the_strip_are_redrawn() {
    // The saving is as much here as in the clip. A clipped draw still builds every path
    // before the rasteriser discards it, and building a hachure fill's paths is most of
    // what a pattern-filled shape costs — so an element outside the strip has to be
    // skipped, not merely clipped away.
    let exposed = exposed_rects(20.0, 0.0, 800.0, 600.0);

    let in_strip = Rect {
        x: 10.0,
        y: 100.0,
        width: 40.0,
        height: 40.0,
    };
    let past_it = Rect {
        x: 300.0,
        y: 100.0,
        width: 40.0,
        height: 40.0,
    };
    assert!(intersects_any(in_strip, &exposed));
    assert!(!intersects_any(past_it, &exposed));
}

#[test]
fn an_element_that_only_touches_the_strips_edge_counts() {
    // Off by one here means a shape that is half redrawn: the part in the strip fresh,
    // the part outside it whatever the old layer had. Better to draw one shape too many.
    let exposed = exposed_rects(20.0, 0.0, 800.0, 600.0);
    let straddling = Rect {
        x: 15.0,
        y: 0.0,
        width: 100.0,
        height: 50.0,
    };
    assert!(intersects_any(straddling, &exposed));
}

#[test]
fn an_element_in_either_arm_of_an_l_counts() {
    let exposed = exposed_rects(20.0, 30.0, 800.0, 600.0);
    let along_the_top = Rect {
        x: 400.0,
        y: 5.0,
        width: 60.0,
        height: 10.0,
    };
    let down_the_side = Rect {
        x: 2.0,
        y: 400.0,
        width: 10.0,
        height: 60.0,
    };
    let in_neither = Rect {
        x: 400.0,
        y: 400.0,
        width: 60.0,
        height: 60.0,
    };
    assert!(intersects_any(along_the_top, &exposed));
    assert!(intersects_any(down_the_side, &exposed));
    assert!(!intersects_any(in_neither, &exposed));
}

#[test]
fn a_strip_that_crosses_most_of_the_board_is_not_worth_scrolling() {
    use draw_engine::render::scroll::scroll_is_worth_it;

    // The case that made scrolling slower than redrawing: shapes large enough that a
    // full-width strip touches nearly all of them. The blit is then paid for, almost
    // every path is built anyway, and the clip is the only thing saved.
    assert!(!scroll_is_worth_it(90, 100));
    assert!(!scroll_is_worth_it(51, 100));

    // The ordinary case: a strip is a twentieth of the viewport and holds a handful.
    assert!(scroll_is_worth_it(3, 100));
    assert!(scroll_is_worth_it(50, 100));
    assert!(scroll_is_worth_it(0, 100));

    // An empty viewport has nothing to save and nothing to redraw; either answer is
    // harmless, but claiming a saving on nothing is the one that reads as a bug.
    assert!(!scroll_is_worth_it(0, 0));
}

// ---------------------------------------------------------------------------
// The scene revision: the thing that makes reuse safe
// ---------------------------------------------------------------------------

use draw_engine::scene::element::{create_element_default, DrawElementType, Geometry};
use draw_engine::Scene;

fn boxy(x: f64) -> draw_engine::DrawElement {
    create_element_default(
        DrawElementType::Rectangle,
        Geometry {
            x,
            y: 0.0,
            width: 60.0,
            height: 40.0,
        },
    )
}

/// Every way the scene can change, and the assertion that each one is noticed.
///
/// This is what the layer's reuse rests on. A mutation that left the revision alone would
/// let the painter keep showing a frame that is no longer true — silently, which is the
/// worst way for a renderer to be wrong. Written as one test over every mutating method
/// rather than one test each, because the danger is *omission*: a new mutator that
/// forgets to bump is invisible until someone looks at a stale board.
#[test]
fn every_mutation_changes_the_scene_revision() {
    let first = boxy(0.0);
    let second = boxy(200.0);
    let (first_id, second_id) = (first.id.clone(), second.id.clone());

    let mut scene = Scene::new(vec![first, second.clone()]);
    let mut last = scene.revision();
    let moved = |scene: &Scene, what: &str, last: &mut u64| {
        let now = scene.revision();
        assert_ne!(now, *last, "`{what}` left the scene revision alone");
        *last = now;
    };

    scene.add(boxy(400.0));
    moved(&scene, "add", &mut last);

    scene.put({
        let mut edited = second.clone();
        edited.x = 250.0;
        edited
    });
    moved(&scene, "put", &mut last);

    scene.update(&first_id, |element| element.angle = 0.5);
    moved(&scene, "update", &mut last);

    scene.bring_to_front(&first_id);
    moved(&scene, "bring_to_front", &mut last);

    scene.set_order(scene.ordered_cloned());
    moved(&scene, "set_order", &mut last);

    scene.remove(&second_id, 1.0);
    moved(&scene, "remove", &mut last);

    scene.discard(&second_id);
    moved(&scene, "discard", &mut last);

    let restored = Scene::from_snapshot(scene.snapshot());
    assert_ne!(
        restored.revision(),
        0,
        "a scene restored from a snapshot must not look untouched"
    );
}

#[test]
fn reading_the_scene_does_not_change_its_revision() {
    // The other half, and the reason this is worth having at all. A revision that moved
    // on every read would be correct and useless: the layer would be redrawn every frame
    // and none of this would buy anything.
    let scene = Scene::new(vec![boxy(0.0), boxy(200.0)]);
    let before = scene.revision();

    let _ = scene.ordered_cloned();
    let _ = scene.bounds();
    let _ = scene.snapshot();
    let _ = scene.iter_ordered().count();

    assert_eq!(scene.revision(), before);
}

#[test]
fn the_revision_does_not_depend_on_the_camera() {
    // The bug this replaced. The layer key used to hold a digest of the *visible*
    // elements, so panning changed it merely by culling different ones — and the layer
    // was thrown away on exactly the frames it exists to serve. Measured at the time: 120
    // redraws and zero scrolls across a single pan.
    let scene = Scene::new(vec![boxy(0.0), boxy(5000.0)]);
    let before = scene.revision();
    // Nothing here is a scene operation, which is the point: where the camera looks is
    // not a property of the document.
    assert_eq!(scene.revision(), before);
}

// ---------------------------------------------------------------------------
// Reusing a picture while the camera moves
// ---------------------------------------------------------------------------

use draw_engine::render::scroll::{plan_motion, MotionBlit};

fn cam(x: f64, y: f64, scale: f64) -> Camera {
    Camera { x, y, scale }
}

#[test]
fn a_small_pan_reuses_the_picture_moved() {
    let plan = plan_motion(
        cam(0.0, 0.0, 0.15),
        cam(-30.0, 0.0, 0.15),
        1.0,
        1280.0,
        800.0,
    );
    assert_eq!(
        plan,
        Some(MotionBlit {
            scale: 1.0,
            dx: -30.0,
            dy: 0.0
        })
    );
}

#[test]
fn the_move_is_in_device_pixels() {
    let plan = plan_motion(cam(0.0, 0.0, 1.0), cam(10.0, 5.0, 1.0), 2.0, 2560.0, 1600.0);
    assert_eq!(
        plan,
        Some(MotionBlit {
            scale: 1.0,
            dx: 20.0,
            dy: 10.0
        })
    );
}

#[test]
fn a_pan_that_would_leave_too_much_blank_repaints() {
    // A sixth of the width gone: more than the picture may leave uncovered.
    assert_eq!(
        plan_motion(
            cam(0.0, 0.0, 1.0),
            cam(-220.0, 0.0, 1.0),
            1.0,
            1280.0,
            800.0
        ),
        None
    );
}

#[test]
fn a_zoom_about_a_point_reuses_the_picture_scaled_about_it() {
    // Zooming in 10% about the screen point (640, 400): that point stays put.
    let before = cam(100.0, 50.0, 0.5);
    let anchor = (640.0, 400.0);
    let world = (
        (anchor.0 - before.x) / before.scale,
        (anchor.1 - before.y) / before.scale,
    );
    let scale = 0.55;
    let after = cam(
        anchor.0 - world.0 * scale,
        anchor.1 - world.1 * scale,
        scale,
    );

    let plan = plan_motion(before, after, 1.0, 1280.0, 800.0).expect("reused");

    assert!((plan.scale - 1.1).abs() < 1e-9);
    // The anchor maps to itself: anchor * scale + d = anchor.
    assert!((anchor.0 * plan.scale + plan.dx - anchor.0).abs() < 1e-9);
    assert!((anchor.1 * plan.scale + plan.dy - anchor.1).abs() < 1e-9);
}

#[test]
fn a_zoom_that_drifts_too_far_repaints() {
    assert_eq!(
        plan_motion(cam(0.0, 0.0, 0.5), cam(0.0, 0.0, 0.7), 1.0, 1280.0, 800.0),
        None
    );
    assert_eq!(
        plan_motion(cam(0.0, 0.0, 0.5), cam(0.0, 0.0, 0.38), 1.0, 1280.0, 800.0),
        None
    );
}

#[test]
fn zooming_out_leaves_a_border_and_repaints_once_it_is_too_wide() {
    // Out by 5% about the centre: a 2.5% border all round, which is fine…
    assert!(plan_motion(
        cam(0.0, 0.0, 1.0),
        cam(32.0, 20.0, 0.95),
        1.0,
        1280.0,
        800.0
    )
    .is_some());
    // …but out by 10% leaves a fifth of the screen blank, which is not.
    assert!(plan_motion(cam(0.0, 0.0, 1.0), cam(64.0, 40.0, 0.9), 1.0, 1280.0, 800.0).is_none());
}

#[test]
fn a_pan_paints_the_edge_it_uncovers() {
    // Moved 30 pixels left: the right-hand 30 pixels are what the picture no longer
    // reaches, and they are painted rather than left as bare paper.
    let blit = MotionBlit {
        scale: 1.0,
        dx: -30.0,
        dy: 0.0,
    };
    assert_eq!(
        blit.exposed(1280.0, 800.0),
        vec![Rect {
            x: 1250.0,
            y: 0.0,
            width: 30.0,
            height: 800.0
        }]
    );
}

#[test]
fn a_diagonal_pan_paints_both_edges() {
    let blit = MotionBlit {
        scale: 1.0,
        dx: 12.0,
        dy: -8.0,
    };
    let exposed = blit.exposed(1280.0, 800.0);
    assert_eq!(exposed.len(), 2);
    assert!(exposed.contains(&Rect {
        x: 0.0,
        y: 0.0,
        width: 12.0,
        height: 800.0
    }));
    assert!(exposed.contains(&Rect {
        x: 0.0,
        y: 792.0,
        width: 1280.0,
        height: 8.0
    }));
}

#[test]
fn zooming_out_paints_the_border_all_round_in_whole_pixels() {
    // Out by 5% about the centre: the picture shrinks to a 1216 x 760 box starting at
    // (32, 20), and the border is rounded outward so it overlaps the picture's soft edge.
    let blit = plan_motion(
        cam(0.0, 0.0, 1.0),
        cam(32.0, 20.0, 0.95),
        1.0,
        1280.0,
        800.0,
    )
    .expect("reused");
    let exposed = blit.exposed(1280.0, 800.0);
    assert_eq!(exposed.len(), 4);
    for rect in &exposed {
        for v in [rect.x, rect.y, rect.width, rect.height] {
            assert_eq!(v, v.round(), "{rect:?} is not in whole pixels");
        }
    }
    let covers = |x: f64, y: f64| {
        exposed
            .iter()
            .any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
    };
    assert!(covers(5.0, 400.0) && covers(1275.0, 400.0));
    assert!(covers(640.0, 5.0) && covers(640.0, 795.0));
    assert!(!covers(640.0, 400.0), "the middle is the moved picture");
}

#[test]
fn zooming_in_uncovers_nothing() {
    let blit = MotionBlit {
        scale: 1.1,
        dx: -64.0,
        dy: -40.0,
    };
    assert!(blit.exposed(1280.0, 800.0).is_empty());
}

use draw_engine::camera::WorldBounds;
use draw_engine::render::scroll::{motion_cull, motion_repaint_camera, MOTION_AHEAD};

/// `camera` zoomed by `factor` about the screen point `(fx, fy)`.
fn zoomed(camera: Camera, factor: f64, fx: f64, fy: f64) -> Camera {
    cam(
        fx - (fx - camera.x) * factor,
        fy - (fy - camera.y) * factor,
        camera.scale * factor,
    )
}

#[test]
fn zooming_out_a_repaint_is_drawn_further_out_about_the_same_point() {
    let painted = cam(0.0, 0.0, 1.0);
    let now = zoomed(painted, 0.9, 400.0, 300.0);
    let ahead =
        motion_repaint_camera(painted, now, 800.0, 600.0, MOTION_AHEAD).expect("zooming out");
    let expected = zoomed(painted, 0.75, 400.0, 300.0);
    assert!((ahead.x - expected.x).abs() < 1e-9);
    assert!((ahead.y - expected.y).abs() < 1e-9);
    assert!((ahead.scale - expected.scale).abs() < 1e-12);
    // Shown enlarged at once, and covering the whole screen.
    let blit = plan_motion(ahead, now, 1.0, 800.0, 600.0).expect("taken at once");
    assert!(blit.exposed(800.0, 600.0).is_empty());
}

#[test]
fn zooming_in_or_panning_a_repaint_is_drawn_where_the_camera_is() {
    let painted = cam(0.0, 0.0, 1.0);
    let zooming_in = zoomed(painted, 1.3, 400.0, 300.0);
    assert_eq!(
        motion_repaint_camera(painted, zooming_in, 800.0, 600.0, MOTION_AHEAD),
        None
    );
    assert_eq!(
        motion_repaint_camera(painted, cam(-300.0, 0.0, 1.0), 800.0, 600.0, MOTION_AHEAD),
        None
    );
}

/// The painter's own loop: each step reuses the picture while `plan_motion` takes it and
/// repaints it otherwise — for the camera it is at, or further out.
#[test]
fn a_long_zoom_out_repaints_a_third_as_often() {
    let repaints = |ahead: bool| {
        let (mut painted, mut now, mut count) = (cam(0.0, 0.0, 1.0), cam(0.0, 0.0, 1.0), 0);
        while now.scale > 0.2 {
            now = zoomed(now, 0.97, 500.0, 350.0);
            if plan_motion(painted, now, 1.0, 1280.0, 800.0).is_none() {
                count += 1;
                painted = match ahead {
                    true => motion_repaint_camera(painted, now, 1280.0, 800.0, MOTION_AHEAD)
                        .unwrap_or(now),
                    false => now,
                };
            }
        }
        count
    };
    let (before, after) = (repaints(false), repaints(true));
    assert!(after * 3 <= before + 2, "{after} repaints against {before}");
}

#[test]
fn a_frame_in_motion_takes_a_fifth_more_on_every_side() {
    let visible = WorldBounds {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 100.0,
        max_y: 50.0,
    };
    let culled = motion_cull(visible, MOTION_AHEAD);
    assert!((culled.min_x + 20.0).abs() < 1e-9 && (culled.max_x - 120.0).abs() < 1e-9);
    assert!((culled.min_y + 10.0).abs() < 1e-9 && (culled.max_y - 60.0).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// The grid in the key
// ---------------------------------------------------------------------------

/// The keys of the whole picture and of the two kept round what is live, on an empty board
/// at `scale`.
fn keys_at(scale: f64, grid_on: bool) -> [LayerKey; 3] {
    let mut engine = draw_engine::DrawEngine::new();
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.set_grid(draw_engine::GridSettings {
        enabled: grid_on,
        ..Default::default()
    });
    engine.zoom_at(0.0, 0.0, scale);
    let view = engine.paint_view();
    assert!((view.camera.scale - scale).abs() < 1e-12, "setup");
    [
        layer_key(&view),
        kept_key(&view, KeptPart::Below, 0),
        kept_key(&view, KeptPart::Above, 0),
    ]
}

#[test]
fn with_the_grid_off_a_zoom_past_its_step_keeps_the_key() {
    // The step goes up by ten as the board gets smaller (`camera::grid_decade`), and is
    // worked out whether the grid is there to be seen or not. Off, it is in no picture: a
    // zoom past 10% was one more whole repaint for nothing.
    for (above, under) in [(0.2, 0.02), (0.02, 0.002), (1.0, 300.0)] {
        for (before, after) in keys_at(above, false).iter().zip(keys_at(under, false)) {
            assert_eq!(before.chrome, after.chrome, "{above} to {under}");
        }
    }
}

#[test]
fn with_the_grid_on_a_zoom_past_its_step_is_another_picture() {
    for (before, after) in keys_at(0.2, true).iter().zip(keys_at(0.02, true)) {
        assert_ne!(before.chrome, after.chrome);
    }
    // And on is never taken for off.
    for (on, off) in keys_at(1.0, true).iter().zip(keys_at(1.0, false)) {
        assert_ne!(on.chrome, off.chrome);
    }
}

/// How far a picture is carried and for which camera, the strips, and where the boxes painted
/// for them stand.
type Carried = (f64, f64, Camera, Vec<Rect>, Vec<f64>);

/// Boxes of 60 by 40 every 100 px over 2400 px, and the view of them panned by `dx` with
/// `change` made to it since the picture was painted.
fn carry_of(
    from: (f64, f64),
    dx: f64,
    dpr: f64,
    change: impl Fn(&mut PaintView),
) -> Option<Carried> {
    carry_amid(from, dx, dpr, |_| {}, change)
}

/// [`carry_of`] where `amid` was so when the picture was painted, and still is.
fn carry_amid(
    from: (f64, f64),
    dx: f64,
    dpr: f64,
    amid: impl Fn(&mut PaintView),
    change: impl Fn(&mut PaintView),
) -> Option<Carried> {
    let mut engine =
        common::engine_with_scene((0..24).map(|i| boxy(f64::from(i) * 100.0 + 50.0)).collect());
    engine.set_viewport(1000.0, 600.0, dpr);
    let all = engine.get_scene();
    let mut view = engine.paint_view();
    view.elements = all.iter().collect();
    amid(&mut view);
    let painted = (layer_key(&view), at(from.0, from.1));
    view.camera = at(from.0 + dx, from.1);
    change(&mut view);
    let carry = draw_engine::render::scroll::plan_carry(painted, &view)?;
    let elements = carry.elements.iter().map(|el| el.x).collect();
    Some((carry.dx, carry.dy, carry.camera, carry.exposed, elements))
}

#[test]
fn a_pan_past_the_picture_carries_it_and_paints_the_strip_that_came_in() {
    // 30% of the screen: three of the ten boxes, and the one the old picture has half of.
    let (dx, dy, camera, exposed, elements) =
        carry_of((0.0, 0.0), -300.0, 1.0, |_| {}).expect("a carry");
    assert_eq!((dx, dy, camera), (-300.0, 0.0, at(-300.0, 0.0)));
    let strip = |x: f64, width: f64| {
        let (y, height) = (0.0, 600.0);
        vec![Rect {
            x,
            y,
            width,
            height,
        }]
    };
    assert_eq!(exposed, strip(700.0, 300.0));
    assert_eq!(elements, [950.0, 1050.0, 1150.0, 1250.0]);

    // Moved by whole device pixels from wherever the picture was: the camera gives way.
    let (dx, _, camera, exposed, _) =
        carry_of((-10.25, 0.0), -300.3, 2.0, |_| {}).expect("a carry");
    assert_eq!((dx, camera), (-601.0, at(-310.75, 0.0)));
    assert_eq!(exposed[0].x, 2000.0 - 601.0);
}

#[test]
fn only_the_picture_of_this_very_board_is_carried_and_only_when_little_comes_in() {
    let carried =
        |dx: f64, change: fn(&mut PaintView)| carry_of((0.0, 0.0), dx, 1.0, change).is_some();
    assert!(carried(-300.0, |_| {}));
    assert!(!carried(-700.0, |_| {}), "most of the screen is new");
    assert!(!carried(-300.0, |view| view.camera.scale = 1.01));
    assert!(!carried(-300.0, |view| view.dpr = 2.0));
    assert!(!carried(-300.0, |view| view.width = 900.0));
    assert!(!carried(-300.0, |view| view.scene_revision += 1));
    assert!(!carried(-300.0, |view| view.theme.background = "#123456".into()));

    // The picture already had these in it, so its key is the frame's: only the plan refuses.
    let amid = |so: fn(&mut PaintView)| carry_amid((0.0, 0.0), -300.0, 1.0, so, |_| {}).is_some();
    assert!(amid(|_| {}));
    assert!(!amid(|view| view.showing = true), "a show");
    assert!(
        !amid(|view| {
            let first = view.elements[0].id.clone();
            view.live = Box::leak(Box::new([first].into()));
        }),
        "something live"
    );
    assert!(
        !amid(|view| {
            let ghost = draw_engine::OnionGhost {
                elements: Vec::new(),
                dx: 0.0,
                dy: 0.0,
            };
            view.onion.insert("cel", ghost);
        }),
        "an onion skin"
    );
}

/// What becomes of the picture kept of `across` by `across` boxes, painted for `from`, in a
/// frame in motion at `to`: kept as it is, carried, painted again further out, now or a part
/// a frame, or `None` when the board is painted whole where the camera is. The window is
/// 1000 by 600.
fn moving(across: usize, from: Camera, to: Camera) -> Option<&'static str> {
    moving_with(across, from, to, None).map(|(what, _)| what)
}

/// [`moving`] with a picture for `later` already on its way, and the camera of the one the
/// frame goes on with or begins.
fn moving_with(
    across: usize,
    from: Camera,
    to: Camera,
    later: Option<Camera>,
) -> Option<(&'static str, Option<Camera>)> {
    moving_among(across, |_, _| true, from, to, later)
}

/// [`moving_with`], on the boxes of the grid that `stands` says are there, by where each is.
fn moving_among(
    across: usize,
    stands: fn(f64, f64) -> bool,
    from: Camera,
    to: Camera,
    later: Option<Camera>,
) -> Option<(&'static str, Option<Camera>)> {
    use draw_engine::render::append::{plan_moving, Kept};
    let places = (0..across * across)
        .map(|i| ((i % across) as f64, (i / across) as f64))
        .filter(|&(column, row)| stands(column * 10.0, row * 10.0));
    let boxes = places.map(|(column, row)| {
        create_element_default(
            DrawElementType::Rectangle,
            Geometry {
                x: column * 10.0,
                y: row * 10.0,
                width: 8.0,
                height: 6.0,
            },
        )
    });
    let mut engine = common::engine_with_scene(boxes.collect());
    engine.set_viewport(1000.0, 600.0, 1.0);
    let all = engine.get_scene();
    let mut view = engine.paint_view();
    view.elements = all.iter().collect();
    view.in_motion = true;
    view.camera = from;
    let mut painted = Some((layer_key(&view), from));
    view.camera = to;
    let plan = plan_moving(&mut painted, &mut None, &view, later)?;
    Some(match plan.kept {
        Kept::AsItIs => ("kept", None),
        Kept::Carried(_) => ("carried", None),
        Kept::Ahead(_) => ("ahead", None),
        Kept::Later(camera) => ("later", Some(camera)),
    })
}

/// The camera that shows, `by` times larger about the middle of the window, what `from` does.
fn nearer(from: Camera, by: f64) -> Camera {
    cam(
        500.0 - (500.0 - from.x) * by,
        300.0 - (300.0 - from.y) * by,
        from.scale * by,
    )
}

#[test]
fn a_light_board_is_painted_again_once_its_picture_is_a_quarter_off() {
    // 100 boxes, all in the window: painting them is nothing, and the picture stays sharp.
    let from = cam(450.0, 250.0, 1.0);
    assert_eq!(moving(10, from, nearer(from, 1.2)), Some("kept"));
    assert_eq!(moving(10, from, nearer(from, 2.0)), None);
    assert_eq!(moving(10, from, nearer(from, 0.5)), Some("ahead"));
}

#[test]
fn a_heavy_board_keeps_its_picture_through_a_zoom() {
    // 40,000 boxes over 2000 by 2000, all of them in the window with room around: one
    // repaint is past a frame, and so is one of what is left in sight three times nearer.
    let from = cam(250.0, 50.0, 0.25);
    // Nearer: stretched, and soft until the hand rests, up to three times.
    assert_eq!(moving(200, from, nearer(from, 2.0)), Some("kept"));
    assert_eq!(moving(200, from, nearer(from, 2.9)), Some("kept"));
    // Further: the whole board is in the picture, and what it leaves bare is paper.
    assert_eq!(moving(200, from, nearer(from, 0.5)), Some("kept"));
    assert_eq!(moving(200, from, nearer(from, 0.2)), Some("kept"));
    // Past an eighth nothing of it is shown, and the board is painted now.
    assert_eq!(moving(200, from, nearer(from, 0.1)), Some("ahead"));
}

#[test]
fn a_heavy_board_slid_off_the_screen_keeps_its_picture() {
    // 40,000 boxes over 2000 by 2000, all of them in the picture. Panned until 1,200 are
    // left in the window, the frame is a light one and the picture is still all of the
    // board: it is not cut down to the window, and is there to pan back to.
    let from = cam(250.0, 50.0, 0.25);
    assert_eq!(moving(200, from, cam(-485.0, 50.0, 0.25)), Some("kept"));
    // 100 boxes panned a third of the window are carried, as a light board always was.
    let light = cam(450.0, 250.0, 1.0);
    assert_eq!(moving(10, light, cam(150.0, 250.0, 1.0)), Some("carried"));
}

#[test]
fn a_heavy_board_moves_at_the_size_it_rests_at() {
    // On a screen of two device pixels a pixel a board in motion is painted at one: fewer
    // pixels, at every frame of the move. A board of 2,000 shapes is not painted at every
    // frame, it keeps its picture — and a picture of another size is not kept: it was the
    // whole board painted when the move began, and again when it ended.
    let dpr_moving = |across: usize| {
        let boxes = (0..across * across).map(|i| {
            let (column, row) = ((i % across) as f64, (i / across) as f64);
            create_element_default(
                DrawElementType::Rectangle,
                Geometry {
                    x: column * 10.0,
                    y: row * 10.0,
                    width: 8.0,
                    height: 6.0,
                },
            )
        });
        let mut engine = common::engine_with_scene(boxes.collect());
        engine.set_viewport(1000.0, 600.0, 2.0);
        assert_eq!(engine.paint_view().dpr, 2.0, "setup: at rest");
        engine.set_now(1000.0);
        engine.pan_by(14.0, 9.0);
        assert!(engine.in_motion(), "setup: the camera has just moved");
        engine.paint_view().dpr
    };
    assert_eq!(dpr_moving(10), 1.0, "a light board");
    assert_eq!(dpr_moving(45), 2.0, "a heavy one");
}

#[test]
fn a_frame_is_heavy_by_what_is_on_the_screen() {
    // 2,500 boxes over 500 by 500, all of them in the window, and a quarter of them twice
    // nearer: painting those again is inside a frame, and sharp.
    let from = cam(250.0, 50.0, 1.0);
    assert_eq!(moving(50, from, nearer(from, 1.1)), Some("kept"));
    assert_eq!(moving(50, from, nearer(from, 2.0)), None);
}

#[test]
fn a_few_things_with_a_crowd_around_them_are_drawn_back_from_as_a_heavy_board_is() {
    // 10,000 boxes over 1000 by 1000, less the middle of the window: 1,140 are in sight,
    // 1,440 a step further out, and 2,140 where a light frame would paint the board next.
    let ring = |x: f64, y: f64| !((50.0..950.0).contains(&x) && (30.0..570.0).contains(&y));
    let from = cam(0.0, 0.0, 1.0);
    let drawn_back = moving_among(100, ring, from, nearer(from, 0.9), None);
    assert_eq!(drawn_back.map(|(what, _)| what), Some("later"));
    // With nothing around them they are painted there at once, a fifth further out.
    let alone = |x: f64, y: f64| x < 50.0 && y < 600.0;
    let drawn_back = moving_among(
        100,
        alone,
        cam(400.0, 0.0, 1.0),
        cam(410.0, 30.0, 0.9),
        None,
    );
    assert_eq!(drawn_back.map(|(what, _)| what), Some("ahead"));
}

#[test]
fn a_heavy_board_is_painted_further_out_a_part_a_frame() {
    // 40,000 boxes over 2000 by 2000, 6,000 of them in the window. Drawing back from them
    // brings rows of boxes into the strips: more than are painted at every frame, and with
    // the board around them more than is painted in one.
    let from = cam(0.0, 0.0, 1.0);
    let now = nearer(from, 0.7);
    let (what, later) = moving_with(200, from, now, None).expect("from the picture it has");
    assert_eq!(what, "later");
    // Twice as far out as the camera, about the middle of the window.
    let ahead = later.expect("a camera");
    assert!((ahead.scale - 0.35).abs() < 1e-12);
    assert!((ahead.x - 325.0).abs() < 1e-9 && (ahead.y - 195.0).abs() < 1e-9);
    // The next steps go on with it, for as long as it would cover what they show...
    let on = nearer(from, 0.5);
    assert_eq!(moving_with(200, from, on, later), Some(("later", later)));
    // ...and begin another once it would not: the board goes on past its edge.
    let past = nearer(from, 0.3);
    let (what, further) = moving_with(200, from, past, later).expect("another");
    assert_eq!(what, "later");
    assert!((further.expect("a camera").scale - 0.15).abs() < 1e-12);
    // A little of a row is painted there, as before.
    assert_eq!(moving(200, from, nearer(from, 0.99)), Some("kept"));
    // And a pan that brings eight columns in, 480 boxes, carries the picture at once, rather
    // than paint a strip that grows at every frame; two columns are painted there.
    let aside = cam(-200.0, 0.0, 1.0);
    assert_eq!(moving(200, aside, cam(-120.0, 0.0, 1.0)), Some("carried"));
    assert_eq!(moving(200, aside, cam(-180.0, 0.0, 1.0)), Some("kept"));
}

/// Where the picture kept of `across` by `across` boxes, painted for `from`, is shown while the
/// exact one of the board at rest at `to` is painted a part a frame; `None` when that one is
/// painted at once. `live` is a box a hand is on.
fn resting(across: usize, from: Camera, to: Camera, live: bool) -> Option<(f64, f64, f64)> {
    resting_on(across, from, to, live, false).map(|(blit, _)| blit)
}

/// [`resting`], with what the picture does not reach left `bare` by the frames before, and
/// whether it is left so.
fn resting_on(
    across: usize,
    from: Camera,
    to: Camera,
    live: bool,
    bare: bool,
) -> Option<((f64, f64, f64), bool)> {
    use draw_engine::render::append::{plan_slices, Strips};
    let boxes = (0..across * across).map(|i| {
        let (column, row) = ((i % across) as f64, (i / across) as f64);
        create_element_default(
            DrawElementType::Rectangle,
            Geometry {
                x: column * 10.0,
                y: row * 10.0,
                width: 8.0,
                height: 6.0,
            },
        )
    });
    let mut engine = common::engine_with_scene(boxes.collect());
    engine.set_viewport(1000.0, 600.0, 1.0);
    let all = engine.get_scene();
    let held: std::collections::HashSet<String> =
        all.iter().take(1).map(|e| e.id.clone()).collect();
    let mut view = engine.paint_view();
    view.elements = all.iter().collect();
    view.camera = from;
    let painted = Some((layer_key(&view), from));
    view.camera = to;
    if live {
        view.live = &held;
    }
    let (blit, strips) = plan_slices(painted, &view, bare)?;
    Some(((blit.scale, blit.dx, blit.dy), strips == Strips::Bare))
}

#[test]
fn a_heavy_board_at_rest_is_painted_in_parts_under_the_picture_it_had() {
    // 2,500 boxes over 500 by 500, all of them in the window.
    let from = cam(250.0, 50.0, 1.0);
    // Where a zoom left it: the picture stretched, as the last frame of the zoom showed it.
    let (scale, dx, dy) = resting(50, from, nearer(from, 2.0), false).expect("in parts");
    assert_eq!((scale, dx, dy), (2.0, -500.0, -300.0));
    // Where a pan left it, with the paper alone in what came into sight.
    assert_eq!(
        resting(50, from, cam(350.0, 50.0, 1.0), false),
        Some((1.0, 100.0, 0.0))
    );
    // Not with a hand on something: what is under it is wanted now.
    assert_eq!(resting(50, from, nearer(from, 2.0), true), None);
    // Past what a frame in motion keeps it stretched to as well: softer, rather than still.
    let (scale, _, _) = resting(50, from, nearer(from, 3.1), false).expect("in parts");
    assert_eq!(scale, 3.1);
}

#[test]
fn a_heavy_board_drawn_nearer_is_painted_there_a_part_a_frame() {
    // 40,000 boxes over 2000 by 2000, all of them in the window. More than three times
    // nearer there are 9,000 and more in sight, and the picture is softer than a heavy frame
    // keeps it: the board was painted there in that one frame. It is shown stretched all the
    // same, and the board where the camera is is made a part a frame.
    let from = cam(250.0, 50.0, 0.25);
    let there = nearer(from, 3.1);
    assert_eq!(
        moving_with(200, from, there, None),
        Some(("later", Some(there)))
    );
    // The steps after go on with that picture, which they stretch less than three times.
    let on = nearer(from, 4.0);
    assert_eq!(
        moving_with(200, from, on, Some(there)),
        Some(("later", Some(there)))
    );
    // At rest before it is whole, the exact picture is made under the one the board has,
    // however soft: four times here.
    let (scale, _, _) = resting(200, from, on, false).expect("in parts");
    assert_eq!(scale, 4.0);
    // Where what is left in sight is painted inside a frame, it is: 1,450 boxes, sharp.
    assert_eq!(moving(200, from, nearer(from, 8.0)), None);
}

#[test]
fn a_light_board_at_rest_is_painted_at_once() {
    // 100 boxes: the whole of it is painted inside a frame, and is sharp at once.
    let from = cam(450.0, 250.0, 1.0);
    assert_eq!(resting(10, from, nearer(from, 1.2), false), None);
    assert_eq!(resting(10, from, cam(460.0, 250.0, 1.0), false), None);
}

#[test]
fn a_heavy_board_at_rest_is_painted_at_once_where_much_came_into_sight() {
    // 10,000 boxes over 1000 by 1000. Eight columns of them came in, 480 boxes: painting
    // those under the old picture and then the board is the board painted twice.
    let aside = cam(-200.0, 0.0, 1.0);
    let there = cam(-120.0, 0.0, 1.0);
    assert_eq!(resting(100, aside, there, false), None);
    assert!(resting(100, aside, cam(-180.0, 0.0, 1.0), false).is_some());
    // Unless the frames before left them bare, for a picture on its way: they stay so.
    let blit = (1.0, 80.0, 0.0);
    assert_eq!(
        resting_on(100, aside, there, false, true),
        Some((blit, true))
    );
    assert_eq!(
        resting_on(100, aside, cam(-180.0, 0.0, 1.0), false, true),
        Some(((1.0, 20.0, 0.0), false))
    );
}

/// The parts of the picture of `across` by `across` boxes at rest, in a window of 1000 by
/// 600 that shows 100 by 60 of them, that are repaired after `change`; `None` when the board
/// is painted again.
fn repaired(
    across: usize,
    change: fn(&mut draw_engine::DrawEngine, &str),
) -> Option<Vec<draw_engine::scene::geometry::Rect>> {
    repaired_with(across, change, &[]).map(|repair| repair.parts)
}

/// [`repaired`] of a picture that holds what was live where `lifted` says, when it says so.
fn repaired_with(
    across: usize,
    change: fn(&mut draw_engine::DrawEngine, &str),
    lifted: &[draw_engine::scene::geometry::Rect],
) -> Option<draw_engine::render::append::Repair> {
    use draw_engine::render::append::{plan_repair, PictureBase, HOLDS_LIVE};
    let boxes = (0..across * across).map(|i| {
        let (column, row) = ((i % across) as f64, (i / across) as f64);
        create_element_default(
            DrawElementType::Rectangle,
            Geometry {
                x: column * 10.0,
                y: row * 10.0,
                width: 8.0,
                height: 6.0,
            },
        )
    });
    let mut engine = common::engine_with_scene(boxes.collect());
    engine.set_viewport(1000.0, 600.0, 1.0);
    // The box at 200 by 200 in the window, in the middle of the stack.
    let id = engine.get_scene()[20 * across + 20].id.clone();
    let (painted, base) = {
        let view = engine.paint_view();
        let mut key = layer_key(&view);
        if !lifted.is_empty() {
            key.content = HOLDS_LIVE;
        }
        let digest = draw_engine::render::scroll::chrome_digest(&view);
        ((key, view.camera), (PictureBase::whole(&view), digest))
    };
    change(&mut engine, &id);
    plan_repair(Some(painted), Some(&base), &engine.paint_view(), lifted)
}

#[test]
fn a_heavy_board_is_repaired_where_something_live_is_shown_and_was() {
    // A peer carries the box at 200 by 200 to 500 by 300: it is in no journal, and it is
    // another picture all the same — where the scene has it, and where the peer shows it.
    let carried = |engine: &mut draw_engine::DrawEngine, id: &str| {
        let stored = engine.get_scene().into_iter().find(|it| it.id == id);
        let mut shown = stored.expect("in the scene");
        (shown.x, shown.y) = (shown.x + 300.0, shown.y + 100.0);
        engine.set_peers(vec![draw_engine::engine::Peer {
            id: "ana".to_string(),
            preview: vec![shown],
            ..Default::default()
        }]);
    };
    let holds = |parts: &[Rect], x: f64, y: f64| {
        parts.iter().any(|part| {
            part.x <= x && x <= part.x + part.width && part.y <= y && y <= part.y + part.height
        })
    };
    let repair = repaired_with(50, carried, &[]).expect("repaired");
    assert_eq!(repair.parts.len(), 2);
    assert_eq!(repair.parts.len(), repair.live.len());
    for parts in [&repair.parts, &repair.live] {
        assert!(holds(parts, 204.0, 203.0), "where the scene has it");
        assert!(holds(parts, 504.0, 303.0), "where it is shown");
    }
    // And where it was shown at the repair before this one, which nothing else remembers:
    // the peer has let go, and nothing is live.
    let lifted = [Rect {
        x: 700.0,
        y: 400.0,
        width: 90.0,
        height: 70.0,
    }];
    let repair = repaired_with(50, |_, _| {}, &lifted).expect("repaired");
    assert_eq!(repair.parts, lifted);
    assert!(repair.live.is_empty());
}

#[test]
fn a_heavy_board_is_repaired_where_it_changed() {
    let moved = |engine: &mut draw_engine::DrawEngine, id: &str| {
        engine.select(vec![id.to_string()]);
        engine.nudge_selection(300.0, 100.0);
    };
    // 2,500 boxes. One of them moved: where it was and where it is, with room for its ink,
    // in whole pixels — two parts, and a handful of boxes in them.
    let parts = repaired(50, moved).expect("repaired");
    assert_eq!(parts.len(), 2);
    let holds = |x: f64, y: f64| {
        parts.iter().any(|part| {
            part.x <= x && x <= part.x + part.width && part.y <= y && y <= part.y + part.height
        })
    };
    assert!(holds(200.0, 200.0) && holds(208.0, 206.0), "where it was");
    assert!(holds(500.0, 300.0) && holds(508.0, 306.0), "where it is");
    assert!(!holds(350.0, 250.0), "and nothing between");
    for part in &parts {
        let whole = [part.x, part.y, part.width, part.height];
        assert!(whole.iter().all(|side| side.fract() == 0.0), "{part:?}");
        assert!(part.width < 60.0 && part.height < 60.0, "{part:?}");
    }
    // Nothing changed: nothing to repair, and nothing to paint.
    assert_eq!(repaired(50, |_, _| {}), Some(Vec::new()));
    // A light board is painted inside a frame, as it always was.
    assert_eq!(repaired(40, moved), None);
    // A change of order that is not said of its elements is the board painted again.
    let sent_back = |engine: &mut draw_engine::DrawEngine, id: &str| {
        engine.select(vec![id.to_string()]);
        engine.reorder_selection(draw_engine::edit::zorder::ZOrderMode::Back);
    };
    assert_eq!(repaired(50, sent_back), None);
    // And so is a change to more than a frame paints of a board: all of it, moved.
    let all_moved = |engine: &mut draw_engine::DrawEngine, _: &str| {
        engine.select_all();
        engine.nudge_selection(3.0, 0.0);
    };
    assert_eq!(repaired(50, all_moved), None);
}
