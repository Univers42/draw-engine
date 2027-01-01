mod common;
use common::*;
use draw_engine::scene::geometry::point_boxes_worked_out;
use draw_engine::scene::store::scene_walks;
use draw_engine::*;

#[test]
fn apply_style_empty_scene_updates_next_style() {
    let mut engine = engine_with_scene(vec![]);
    engine.apply_style(stroke_patch("#123456"));
    assert_eq!(engine.get_next_style().stroke_color, "#123456");
}

#[test]
fn apply_style_selected_element_updates_color() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.apply_style(stroke_patch("#aabbcc"));

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_eq!(updated.stroke_color, "#aabbcc");
}

#[test]
fn apply_style_increments_version() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    assert_eq!(rect.version, 1);

    engine.apply_style(stroke_patch("#ffffff"));
    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_eq!(updated.version, 2);
}

#[test]
fn apply_style_sets_timestamp() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.set_now(1234.5);
    engine.apply_style(stroke_patch("#000000"));

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_close(updated.updated, 1234.5);
}

#[test]
fn apply_style_multiple_selected_elements() {
    let a = box_at(0.0, 0.0, 50.0, 50.0);
    let b = box_at(100.0, 0.0, 50.0, 50.0);
    let mut engine = engine_with_scene(vec![a.clone(), b.clone()]);
    engine.select(vec![a.id.clone(), b.id.clone()]);
    engine.apply_style(stroke_patch("#ff0000"));

    for el in engine.get_scene() {
        assert_eq!(el.stroke_color, "#ff0000");
    }
}

#[test]
fn set_next_style_persists() {
    let mut engine = DrawEngine::new();
    engine.set_next_style(DrawElementStylePatch {
        stroke_color: Some("#334455".into()),
        background_color: Some("#667788".into()),
        ..Default::default()
    });
    assert_eq!(engine.get_next_style().stroke_color, "#334455");
    assert_eq!(engine.get_next_style().background_color, "#667788");
}

#[test]
fn set_arrowheads_connector_start() {
    let line = connector(0.0, 0.0, 100.0, 0.0, DrawElementType::Arrow);
    let mut engine = engine_with_scene(vec![line.clone()]);
    engine.select(vec![line.id.clone()]);
    engine.set_arrowheads(Some(Arrowhead::Diamond), None);

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == line.id)
        .unwrap();
    assert_eq!(updated.start_arrowhead, Some(Arrowhead::Diamond));
}

#[test]
fn set_arrowheads_connector_end() {
    let line = connector(0.0, 0.0, 100.0, 0.0, DrawElementType::Line);
    let mut engine = engine_with_scene(vec![line.clone()]);
    engine.select(vec![line.id.clone()]);
    engine.set_arrowheads(None, Some(Arrowhead::Bar));

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == line.id)
        .unwrap();
    assert_eq!(updated.end_arrowhead, Some(Arrowhead::Bar));
}

#[test]
fn set_arrowheads_rectangle_ignored() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.set_arrowheads(Some(Arrowhead::Arrow), Some(Arrowhead::Arrow));

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_eq!(updated.kind, DrawElementType::Rectangle);
}

#[test]
fn set_font_size_updates_element_geometry() {
    let text = text_at(0.0, 0.0, 10.0, 20.0);
    let mut engine = engine_with_measure(vec![text.clone()]);
    engine.select(vec![text.id.clone()]);
    engine.set_font_size(32.0);

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == text.id)
        .unwrap();
    assert_eq!(updated.font_size, Some(32.0));
    assert_close(engine.get_font_size(), 32.0);
}

// -------------------------------------------------------------------- style presets' fonts

/// A style preset's font reaches a selected text like `set_font_size` itself does —
/// `apply_style` is what a preset ultimately is, several rows applied together.
#[test]
fn a_style_patchs_font_relays_out_a_selected_text() {
    let text = text_at(0.0, 0.0, 10.0, 20.0);
    let mut engine = engine_with_measure(vec![text.clone()]);
    engine.select(vec![text.id.clone()]);
    engine.apply_style(DrawElementStylePatch {
        font_size: Some(32.0),
        font_family: Some(5),
        text_align: Some(TextAlign::Center),
        ..Default::default()
    });

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == text.id)
        .unwrap();
    assert_eq!(updated.font_size, Some(32.0));
    assert_eq!(updated.font_family, Some(5));
    assert_eq!(updated.text_align, Some(TextAlign::Center));
}

/// A preset also reaches the label a selected shape carries — laid out again — and the
/// font and the shape's own colour land together as one step of undo.
#[test]
fn a_style_patchs_font_relays_out_a_selected_shapes_label_as_one_step_with_the_rest() {
    let mut shape = box_at(0.0, 0.0, 200.0, 100.0);
    shape.id = "box".into();
    shape.bound_text_id = Some("label".into());
    let mut label = text_at(10.0, 40.0, 180.0, 20.0);
    label.id = "label".into();
    label.container_id = Some("box".into());
    label.font_size = Some(20.0);
    let mut engine = engine_with_measure(vec![shape, label]);
    engine.select(vec!["box".to_string()]);

    engine.apply_style(DrawElementStylePatch {
        font_size: Some(32.0),
        stroke_color: Some("#ff0000".to_string()),
        ..Default::default()
    });

    let scene = engine.get_scene();
    let label = scene.iter().find(|e| e.id == "label").unwrap();
    let box_el = scene.iter().find(|e| e.id == "box").unwrap();
    assert_eq!(label.font_size, Some(32.0), "the label took the font");
    assert_eq!(box_el.stroke_color, "#ff0000", "the shape took the colour");

    engine.undo();
    let scene = engine.get_scene();
    let label = scene.iter().find(|e| e.id == "label").unwrap();
    let box_el = scene.iter().find(|e| e.id == "box").unwrap();
    assert_eq!(label.font_size, Some(20.0), "one undo takes back both");
    assert_ne!(box_el.stroke_color, "#ff0000");
}

/// With nothing selected, a preset's font becomes only the next text's style — the same
/// rule `set_font_size`/`set_font_family`/`set_text_align` already follow on their own.
#[test]
fn a_style_patchs_font_with_nothing_selected_is_only_the_next_texts() {
    let mut engine = engine_with_scene(vec![]);
    engine.apply_style(DrawElementStylePatch {
        font_size: Some(48.0),
        ..Default::default()
    });
    assert_close(engine.get_font_size(), 48.0);
    assert!(
        engine.get_scene().is_empty(),
        "nothing was created or changed"
    );
}

#[test]
fn stroke_width_style_patch() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.apply_style(DrawElementStylePatch {
        stroke_width: Some(4.0),
        ..Default::default()
    });

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_close(updated.stroke_width, 4.0);
}

#[test]
fn background_color_style_patch() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.apply_style(DrawElementStylePatch {
        background_color: Some("#cafeba".into()),
        ..Default::default()
    });

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_eq!(updated.background_color, "#cafeba");
}

#[test]
fn opacity_style_patch() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    engine.apply_style(DrawElementStylePatch {
        opacity: Some(0.4),
        ..Default::default()
    });

    let updated = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == rect.id)
        .unwrap();
    assert_close(updated.opacity, 0.4);
}

#[test]
fn engine_zoom_in_and_zoom_out() {
    let mut engine = DrawEngine::new();
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.set_now(0.0);
    let scale_init = engine.camera.scale;
    engine.zoom_in();
    engine.set_now(250.0);
    assert!(engine.camera.scale > scale_init);
    engine.zoom_out();
    engine.set_now(2.0 * 250.0);
    assert_close(engine.camera.scale, scale_init);
}

#[test]
fn engine_zoom_reset() {
    let mut engine = DrawEngine::new();
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.set_now(0.0);
    engine.zoom_in();
    engine.set_now(250.0);
    engine.zoom_in();
    engine.set_now(2.0 * 250.0);
    engine.zoom_reset();
    engine.set_now(3.0 * 250.0);
    assert_close(engine.camera.scale, 1.0);
}

// ----------------------------------------------------------------- eased zoom/fit (Track B)

/// Shift+1/Shift+2, the zoom in/out/reset keys and the zoom-bar buttons all land here
/// (`DrawEngine::zoom_in`/`zoom_out`/`zoom_reset`/`fit`/`zoom_to_selection`), so one eased
/// path covers keyboard and mouse alike. Mirrors `commit_eases_the_camera_to_an_offscreen_node`
/// (`ci_flowchart.rs`), the existing precedent for `animate_camera_to`.
#[test]
fn zoom_in_eases_rather_than_jumps() {
    let mut engine = DrawEngine::new();
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.set_now(0.0);
    let before = engine.camera;

    engine.zoom_in();
    assert_eq!(
        engine.camera, before,
        "the call starts the ease; it does not jump"
    );
    assert!(engine.needs_frame(), "an eased zoom is now in flight");

    engine.set_now(250.0 / 2.0);
    assert!(
        engine.camera.scale > before.scale && engine.camera.scale < before.scale * 1.2,
        "midway through, the scale is between the start and the end"
    );

    engine.set_now(250.0);
    // Lands exactly where the instant version would: `zoom_at` at the viewport centre.
    let expected = zoom_at(before, 400.0, 300.0, 1.2);
    assert_eq!(engine.camera, expected);
    engine.take_dirty();
    assert!(
        !engine.needs_frame(),
        "the ease is done: nothing left to animate"
    );
}

#[test]
fn a_camera_taken_on_its_way_moves_from_where_it_was_last_seen() {
    for late in [1.0, 50.0, 400.0] {
        let mut engine = DrawEngine::new();
        engine.set_viewport(800.0, 600.0, 1.0);
        engine.set_now(0.0);
        engine.zoom_in();
        engine.set_now(100.0);
        let seen = engine.camera;

        engine.take_camera(100.0 + late);
        assert_eq!(engine.camera, seen, "{late} ms later");
        engine.pan_by(-30.0, 20.0);
        let there = draw_engine::pan_by(seen, -30.0, 20.0);
        assert_eq!(engine.camera, there);
        // The time was told all the same: the move counts as motion from now.
        assert!(engine.in_motion());
        engine.set_now(1000.0);
        assert_eq!(engine.camera, there, "and the ease is over");
    }
}

#[test]
fn fit_eases_to_the_same_camera_an_instant_fit_would_land_on() {
    let rect = box_at(2000.0, 0.0, 100.0, 60.0);
    let mut engine = engine_with_scene(vec![rect]);
    engine.set_now(0.0);
    let before = engine.camera;

    engine.fit(96.0);
    assert_eq!(engine.camera, before, "the ease has not started moving yet");

    engine.set_now(250.0);
    let expected = fit_bounds(
        WorldBounds {
            min_x: 2000.0,
            min_y: 0.0,
            max_x: 2100.0,
            max_y: 60.0,
        },
        800.0,
        600.0,
        96.0,
    );
    assert_eq!(engine.camera, expected);
}

#[test]
fn zoom_to_selection_eases_to_the_selection_bounds() {
    let rect = box_at(2000.0, 0.0, 100.0, 60.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id]);
    engine.set_now(0.0);
    let before = engine.camera;

    engine.zoom_to_selection(96.0);
    assert_eq!(engine.camera, before);

    engine.set_now(250.0);
    let expected = fit_bounds(
        WorldBounds {
            min_x: 2000.0,
            min_y: 0.0,
            max_x: 2100.0,
            max_y: 60.0,
        },
        800.0,
        600.0,
        96.0,
    );
    assert_eq!(engine.camera, expected);
}

#[test]
fn reduced_motion_makes_zoom_land_at_once() {
    let mut engine = DrawEngine::new();
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.set_reduced_motion(true);
    engine.set_now(0.0);
    let before = engine.camera;

    engine.zoom_in();
    let expected = zoom_at(before, 400.0, 300.0, 1.2);
    assert_eq!(
        engine.camera, expected,
        "prefers-reduced-motion: lands at once, no animation in flight"
    );
    // `take_dirty` first: the set itself asked for a repaint, same as any camera change —
    // what matters here is that no *animation* is left running behind it.
    engine.take_dirty();
    assert!(!engine.needs_frame());
}

#[test]
fn content_in_view_checks() {
    let rect = box_at(100.0, 100.0, 50.0, 50.0);
    let mut engine = engine_with_scene(vec![rect]);
    engine.set_viewport(800.0, 600.0, 1.0);
    assert!(engine.content_in_view());

    // Pan camera 50,000 px away:
    engine.pan_by(-50_000.0, -50_000.0);
    assert!(!engine.content_in_view());
}

/// `count` lines side by side, whose boxes are the boxes of their points.
fn lines(count: u32) -> Vec<DrawElement> {
    (0..count)
        .map(|i| {
            let x = 100.0 + f64::from(i) * 20.0;
            connector(x, 100.0, x + 10.0, 200.0, DrawElementType::Line)
        })
        .collect()
}

/// How many boxes of points `ask` works out.
fn measured(ask: impl FnOnce()) -> u64 {
    let before = point_boxes_worked_out();
    ask();
    point_boxes_worked_out() - before
}

#[test]
fn whether_the_content_is_in_view_measures_the_board_once_a_change_and_not_once_a_look() {
    let drawn = lines(3);
    let id = drawn[0].id.clone();
    let mut engine = engine_with_scene(drawn);
    engine.set_viewport(800.0, 600.0, 1.0);
    engine.pan_by(-50_000.0, 0.0);
    // The boxes worked out, and the walks of the whole board.
    let look = |engine: &mut DrawEngine| {
        let walks = scene_walks();
        let boxes = measured(|| {
            for _ in 0..5 {
                engine.pan_by(-10.0, 0.0);
                assert!(!engine.content_in_view());
            }
        });
        (boxes, scene_walks() - walks)
    };
    assert_eq!(look(&mut engine), (3, 1), "panned five times");

    engine.select(vec![id]);
    engine.apply_style(stroke_patch("#aabbcc"));
    assert_eq!(
        look(&mut engine),
        (1, 1),
        "after an edit, of what it changed"
    );
}

#[test]
fn content_that_is_in_view_is_known_to_be_from_the_first_of_it() {
    let mut engine = engine_with_scene(lines(10));
    engine.set_viewport(800.0, 600.0, 1.0);
    let seen = measured(|| assert!(engine.content_in_view()));
    assert_eq!(seen, 1);
}

/// The board between two far shapes is in view, and so is every view that touches the box of
/// everything drawn, wherever it was asked before. The board is gone through once for them all.
#[test]
fn the_content_is_what_is_drawn_taken_together_from_any_view() {
    let far = [
        connector(-2_000.0, 0.0, -1_950.0, 50.0, DrawElementType::Line),
        connector(2_000.0, 0.0, 2_050.0, 50.0, DrawElementType::Line),
    ];
    let mut engine = engine_with_scene(far.to_vec());
    engine.set_viewport(800.0, 600.0, 1.0);
    let before = scene_walks();
    for (x, y, want) in [
        (0.0, 5_000.0, false),
        (0.0, 0.0, true),
        (-2_600.0, 0.0, true),
        (-3_000.0, 0.0, false),
        (2_040.0, 0.0, true),
        (2_060.0, 0.0, false),
        (0.0, -5_000.0, false),
        (0.0, -590.0, true),
    ] {
        engine.set_camera(Camera {
            x: -x,
            y: -y,
            scale: 1.0,
        });
        assert_eq!(engine.content_in_view(), want, "looking from {x}, {y}");
    }
    assert_eq!(scene_walks() - before, 1);
    assert!(engine_with_scene(vec![]).content_in_view(), "empty");
}

/// Guard: nothing that changes the scene leaves the box it had before.
#[test]
fn the_bounds_of_a_scene_are_those_of_what_is_in_it_after_every_change() {
    let mut scene = Scene::new(lines(4));
    let ids: Vec<String> = scene.iter_ordered().map(|el| el.id.clone()).collect();
    let kept = scene.snapshot();
    let holds = |scene: &Scene, what: &str| {
        // Twice: worked out, then kept.
        for _ in 0..2 {
            assert_eq!(scene.bounds(), scene_bounds(scene.iter_ordered()), "{what}");
        }
    };
    holds(&scene, "as it came");
    scene.update(&ids[0], |el| el.x -= 500.0);
    holds(&scene, "moved");
    scene.put(box_at(900.0, 900.0, 10.0, 10.0));
    holds(&scene, "one more");
    let mut other = scene.clone();
    other.update(&ids[1], |el| el.y -= 700.0);
    holds(&other, "a copy changed");
    holds(&scene, "and not the one it was copied from");
    scene.remove(&ids[0], 1.0);
    holds(&scene, "one removed");
    scene.bring_to_front(&ids[1]);
    holds(&scene, "reordered");
    scene.discard(&ids[3]);
    holds(&scene, "one discarded");
    let mut live = scene.ordered_cloned();
    live.reverse();
    live[0].x = -4_000.0;
    scene.set_order(live);
    holds(&scene, "put in another order, and one of them elsewhere");
    for id in ids {
        scene.discard(&id);
    }
    holds(&scene, "almost empty");
    scene = Scene::from_snapshot(kept);
    holds(&scene, "put back");
}

/// Guard: the same of an engine, for undo and for what a peer changes.
#[test]
fn content_undone_or_moved_by_a_peer_is_in_view_where_it_is_now() {
    let mut engine = engine_with_scene(lines(1));
    engine.set_viewport(800.0, 600.0, 1.0);
    assert!(engine.content_in_view());
    engine.select_all();
    engine.delete_selection();
    engine.paste_json(
        Some(&engine_with_scene(lines(1)).export_json()),
        Some((90_000.0, 90_000.0)),
    );
    assert!(!engine.content_in_view(), "only what was pasted far away");
    engine.undo();
    engine.undo();
    assert!(engine.content_in_view(), "put back");

    let mut theirs = engine.get_scene().remove(0);
    theirs.x += 90_000.0;
    theirs.version += 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] });
    assert!(engine.apply_remote_patch(&patch.to_string()));
    assert!(!engine.content_in_view(), "moved away by a peer");
}

// ------------------------------------------------------- the current stroke and fill
//
// `design.md:67` (Current stroke style) and `design.md:69` (Current fill style), the two
// rows of §1 "Application state" that every other row of that table already has a test
// for. They are one behaviour with two halves, and the oracle's actions are the same
// shape: `actionChangeStrokeStyle` writes `strokeStyle` onto the selected elements *and*
// sets `currentItemStrokeStyle` for the next one
// (`actions/actionProperties.tsx@1118751f:901-917`), and `actionChangeFillStyle` writes
// `fillStyle` onto the selected elements that have one and sets `currentItemFillStyle`
// (`:606-625`). The panel then reads the `currentItem*` back whenever nothing is
// selected (`:941-948`, `:664-671`) — which is what `get_next_style` is here.

/// The two halves of one row, on the element and on the next-element state, in one call.
#[test]
fn apply_style_writes_the_stroke_style_to_the_selection_and_the_next_element() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    assert_eq!(
        engine.get_next_style().stroke_style,
        StrokeStyle::Solid,
        "setup: solid is the style a new element starts on"
    );

    engine.apply_style(DrawElementStylePatch {
        stroke_style: Some(StrokeStyle::Dashed),
        ..Default::default()
    });

    let styled = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == rect.id)
        .unwrap();
    assert_eq!(styled.stroke_style, StrokeStyle::Dashed, "the selection");
    assert_eq!(
        engine.get_next_style().stroke_style,
        StrokeStyle::Dashed,
        "and the next line to draw"
    );
}

#[test]
fn apply_style_writes_the_fill_style_to_the_selection_and_the_next_element() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.select(vec![rect.id.clone()]);
    assert_ne!(
        engine.get_next_style().fill_style,
        FillStyle::CrossHatch,
        "so what follows is about the patch, not about where it started"
    );

    engine.apply_style(DrawElementStylePatch {
        fill_style: Some(FillStyle::CrossHatch),
        ..Default::default()
    });

    let styled = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == rect.id)
        .unwrap();
    assert_eq!(styled.fill_style, FillStyle::CrossHatch, "the selection");
    assert_eq!(
        engine.get_next_style().fill_style,
        FillStyle::CrossHatch,
        "and the next shape to draw"
    );
}

/// With nothing selected the pick is *only* the next element's — the same call, and the
/// reason a style can be chosen before anything is drawn (`actionProperties.tsx@1118751f:
/// 622`, `:914`: `currentItem*` is written whatever the selection is).
#[test]
fn a_stroke_style_chosen_with_nothing_selected_is_the_next_elements() {
    let mut engine = engine_with_scene(vec![]);
    engine.apply_style(DrawElementStylePatch {
        stroke_style: Some(StrokeStyle::Dotted),
        fill_style: Some(FillStyle::Zigzag),
        ..Default::default()
    });

    assert_eq!(engine.get_next_style().stroke_style, StrokeStyle::Dotted);
    assert_eq!(engine.get_next_style().fill_style, FillStyle::Zigzag);
    assert!(engine.get_scene().is_empty());
}

/// `set_next_style` is the other door, and the one the toolbar's own picker uses. It
/// touches no element: there is none selected, and it must not invent one.
#[test]
fn set_next_style_carries_the_stroke_and_fill_style_without_touching_the_scene() {
    let rect = box_at(0.0, 0.0, 100.0, 50.0);
    let mut engine = engine_with_scene(vec![rect.clone()]);
    engine.set_next_style(DrawElementStylePatch {
        stroke_style: Some(StrokeStyle::Dashed),
        fill_style: Some(FillStyle::CrossHatch),
        ..Default::default()
    });

    assert_eq!(engine.get_next_style().stroke_style, StrokeStyle::Dashed);
    assert_eq!(engine.get_next_style().fill_style, FillStyle::CrossHatch);

    let untouched = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == rect.id)
        .unwrap();
    assert_eq!(
        untouched.stroke_style,
        StrokeStyle::Solid,
        "an unselected element is not restyled by the next-style setter"
    );
    // Compared with the element's own value, not with a constant, and the patch above is
    // cross-hatch while a new element is minted solid: a constant would pass whether or not
    // the setter had reached it, so this is the half of the guard that can still fail.
    assert_eq!(
        untouched.fill_style, rect.fill_style,
        "nor its fill, whatever the default happens to be"
    );
    assert!(engine.get_selection().is_empty());
}

/// The next-style state accumulates rather than replacing: a colour picked on the panel
/// and a stroke style picked on the toolbar both have to survive, which is
/// `merge_style_patch` taking each field from whichever patch carries it.
#[test]
fn a_later_stroke_style_leaves_an_earlier_fill_style_alone() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(DrawElementStylePatch {
        fill_style: Some(FillStyle::CrossHatch),
        ..Default::default()
    });
    engine.set_next_style(DrawElementStylePatch {
        stroke_style: Some(StrokeStyle::Dashed),
        ..Default::default()
    });

    let next = engine.get_next_style();
    assert_eq!(next.fill_style, FillStyle::CrossHatch, "not overwritten");
    assert_eq!(next.stroke_style, StrokeStyle::Dashed);
}

/// And the selection follows the next style once it is *drawn*, or the two halves are
/// only half a behaviour: a shape drawn after the pick is already on.
#[test]
fn a_shape_drawn_after_the_pick_comes_out_with_it() {
    let mut engine = DrawEngine::new();
    engine.set_next_style(DrawElementStylePatch {
        stroke_style: Some(StrokeStyle::Dashed),
        fill_style: Some(FillStyle::CrossHatch),
        ..Default::default()
    });
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(0.0, 0.0, false, false);
    engine.move_pointer(80.0, 40.0, false, false);
    engine.end_pointer();

    let drawn = &engine.get_scene()[0];
    assert_eq!(drawn.kind, DrawElementType::Rectangle);
    assert_eq!(drawn.stroke_style, StrokeStyle::Dashed);
    assert_eq!(drawn.fill_style, FillStyle::CrossHatch);
}

/// The fill style a new element is born with is the oracle's `DEFAULT_ELEMENT_PROPS`
/// value — `"solid"`, `packages/common/src/constants.ts@1118751f:522` — which
/// `appState.ts@1118751f:34` reads into `currentItemFillStyle` and every new element is
/// built from (`App.tsx@1118751f:10467`, `newElement.ts@1118751f:94`).
///
/// Ours seeded hachure, and nothing showed it: a transparent background draws no fill
/// under any style, and the panel has no Fill style row at all until a background exists.
/// The moment a colour was picked, a shape came out the colour *and* a diagonal hatch
/// over it, where the oracle paints it flat — a person sees a wrong picture, not a
/// missing one.
#[test]
fn a_shape_drawn_and_given_a_background_is_solid() {
    let mut engine = DrawEngine::new();
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(0.0, 0.0, false, false);
    engine.move_pointer(120.0, 80.0, false, false);
    engine.end_pointer();
    let id = engine.get_scene()[0].id.clone();
    assert_eq!(
        engine.get_scene()[0].fill_style,
        FillStyle::Solid,
        "as drawn"
    );

    // A colour pick carries the background and nothing else: `getColorUpdate` returns
    // `{ backgroundColor: color }` and never `fillStyle`
    // (`actionProperties.tsx@1118751f:437-504`), so the shape keeps the fill style it was
    // minted with. That half was already right; this asserts the seed it keeps is the
    // oracle's.
    engine.select(vec![id.clone()]);
    engine.apply_style(DrawElementStylePatch {
        background_color: Some("#ffc9c9".into()),
        ..Default::default()
    });

    let painted = engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap();
    assert_eq!(painted.background_color, "#ffc9c9", "the colour took");
    assert_eq!(
        painted.fill_style,
        FillStyle::Solid,
        "and the fill is the flat one, not a hatch over the colour"
    );
}

/// An element carries its own fill style: a value it was saved with survives the load,
/// hatch and all, which is what this shows. The *missing* `#[serde(default)]` on
/// `fill_style` is the other half — it is what makes an absent field an error rather than
/// today's default — but that is a fact about the struct, not what this test establishes.
#[test]
fn an_element_keeps_the_fill_style_it_was_saved_with() {
    let json = r##"{
        "type": "osidraw",
        "version": 1,
        "elements": [{
            "id": "saved-hatched",
            "type": "rectangle",
            "x": 0, "y": 0, "width": 100, "height": 50, "angle": 0,
            "strokeColor": "#1e1e1e", "backgroundColor": "#ffc9c9",
            "fillStyle": "hachure", "strokeWidth": 2, "strokeStyle": "solid",
            "roughness": 1, "opacity": 100, "roundness": null, "seed": 1,
            "version": 1, "versionNonce": 1, "updated": 0, "isDeleted": false
        }]
    }"##;

    let parsed = elements_from_json(json).expect("a saved board still loads");
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed[0].fill_style,
        FillStyle::Hachure,
        "the value it was saved with, not today's default"
    );
    assert_eq!(
        parsed[0].background_color, "#ffc9c9",
        "and it is still filled"
    );
}
