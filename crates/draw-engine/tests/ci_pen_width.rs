//! The Width row takes any number, and the number is what she typed.
//!
//! What is stored is that number times the scale the thing was made at (`size_scale`): at
//! 10% a typed 12 is stored 120, and at 1% a medium line is stored 200. So the number is
//! held to a range **before** it is multiplied, nothing holds the stored width
//! (`packages/contract/src/element.ts` › `length`: "A ceiling here is an element
//! refused"), and what is shown is the stored width divided back.
//!
//! And the words beside it say what it counts, which the engine answers: pixels of the
//! video inside a scene (`ci_dynamic_size.rs` holds that it is so), pixels of the screen
//! with dynamic size on, units of the board with it off. The oracle has three keys and no
//! number (`actionProperties.tsx@1118751f:703-760`); this is a fresh design, 2026-12-30.

mod common;
use common::*;
use draw_engine::*;

fn width(width: f64) -> DrawElementStylePatch {
    DrawElementStylePatch {
        stroke_width: Some(width),
        ..Default::default()
    }
}

fn at_zoom(engine: &mut DrawEngine, scale: f64) {
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale,
    });
}

/// A stroke drawn by hand from one place on the screen, its id.
fn draw_at(engine: &mut DrawEngine, x: f64, y: f64) -> String {
    let before: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(x, y, false, false);
    for step in 1..=5 {
        engine.move_pointer(x + 8.0 * f64::from(step), y, false, false);
    }
    engine.end_pointer();
    engine
        .get_scene()
        .into_iter()
        .map(|el| el.id)
        .find(|id| !before.contains(id))
        .expect("a stroke")
}

fn stored(engine: &DrawEngine, id: &str) -> f64 {
    engine
        .get_scene()
        .iter()
        .find(|el| el.id == id)
        .expect("it is on the board")
        .stroke_width
}

/// A box made at `scale`, selected.
fn made_at(scale: f64) -> DrawEngine {
    let mut element = box_at(0.0, 0.0, 100.0, 60.0);
    element.size_scale = Some(scale);
    element.stroke_width = 2.0 * scale;
    let id = element.id.clone();
    let mut engine = engine_with_scene(vec![element]);
    engine.select(vec![id]);
    engine
}

#[test]
fn a_typed_width_is_the_strokes_width() {
    for (typed, kept) in [(2.4, 2.4), (500.0, 100.0), (0.01, 0.1), (-3.0, 0.1)] {
        let mut engine = engine_with_scene(vec![]);
        engine.apply_style(width(typed));
        assert_eq!(engine.selection_style().stroke_width, Some(kept));
        let id = draw_at(&mut engine, 100.0, 100.0);
        assert_eq!(stored(&engine, &id), kept, "typed {typed}");
    }
    // The setter a host uses for the next style holds it the same way.
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(width(500.0));
    assert_eq!(engine.selection_style().stroke_width, Some(100.0));
    // And a number that is none writes nothing.
    engine.apply_style(width(f64::NAN));
    assert_eq!(engine.selection_style().stroke_width, Some(100.0));
}

#[test]
fn the_clamp_is_on_the_typed_number() {
    for (scale, typed, kept) in [
        (100.0, 12.0, 1200.0),
        (0.01, 2.0, 0.02),
        (100.0, 999.0, 1e4),
    ] {
        let mut engine = made_at(scale);
        engine.apply_style(width(typed));
        let id = engine.get_scene()[0].id.clone();
        assert_close(stored(&engine, &id), kept);
        assert_eq!(
            engine.selection_style().stroke_width,
            Some(typed.min(100.0)),
            "read back at a scale of {scale}"
        );
        // A slider in motion says the same as its release.
        let mut engine = made_at(scale);
        let id = engine.get_scene()[0].id.clone();
        engine.preview_style(width(typed));
        assert_close(stored(&engine, &id), kept);
    }
}

#[test]
fn a_selection_made_at_another_zoom_shows_what_was_typed() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_dynamic_size(true);
    engine.apply_style(width(2.4));
    let mut made = Vec::new();
    // Zooms that divide 2.4 into fractions that do not come back exactly.
    for zoom in [0.3, 1.0, 1.7, 7.0] {
        at_zoom(&mut engine, zoom);
        made.push(draw_at(&mut engine, 100.0, 100.0));
    }
    for id in &made {
        engine.select(vec![id.clone()]);
        assert_eq!(engine.selection_style().stroke_width, Some(2.4));
    }
    engine.select(made);
    assert_eq!(
        engine.selection_style().stroke_width,
        Some(2.4),
        "one typed width is one width, wherever each was drawn"
    );
}

/// A scene 1,920 by 1,080 far to the right of an empty board.
fn board_with_a_scene() -> DrawEngine {
    let mut frame = frame_at_origin(100.0);
    (frame.x, frame.width, frame.height) = (4000.0, 1920.0, 1080.0);
    engine_with_scene(vec![frame])
}

#[test]
fn the_words_say_what_the_next_width_counts() {
    let mut engine = board_with_a_scene();
    engine.set_dynamic_size(true);
    let unit = |engine: &DrawEngine| engine.selection_style().width_unit;
    // Nothing made yet: the scene that holds the middle of the view, and here none does.
    assert_eq!(unit(&engine), Some(WidthUnit::Screen));
    engine.set_dynamic_size(false);
    assert_eq!(unit(&engine), Some(WidthUnit::Board));
    // A pan writes nothing, and the panel has to ask again all the same.
    let before = engine.style_revision();
    engine.pan_by(-4400.0, 0.0);
    assert_eq!(unit(&engine), Some(WidthUnit::Video));
    assert_ne!(engine.style_revision(), before, "the panel is told");
    engine.pan_by(4400.0, 0.0);
    assert_eq!(engine.style_revision(), before);

    // Once she has made something, it is where that landed, wherever she looks.
    engine.pan_by(-4400.0, 0.0);
    draw_at(&mut engine, 300.0, 300.0);
    engine.pan_by(4400.0, 0.0);
    assert_eq!(unit(&engine), Some(WidthUnit::Video));
    draw_at(&mut engine, 300.0, 300.0);
    engine.pan_by(-4400.0, 0.0);
    assert_eq!(unit(&engine), Some(WidthUnit::Board));

    // A scene that is gone is no scene to draw in.
    draw_at(&mut engine, 300.0, 300.0);
    assert_eq!(unit(&engine), Some(WidthUnit::Video));
    let frame = engine.drawing_scene().expect("a scene").id.clone();
    engine.select(vec![frame]);
    engine.delete_selection();
    assert_eq!(unit(&engine), Some(WidthUnit::Board));
}

#[test]
fn a_selections_words_are_its_own() {
    let mut engine = board_with_a_scene();
    engine.set_dynamic_size(true);
    let of = |engine: &mut DrawEngine, ids: &[&String]| {
        engine.select(ids.iter().map(|id| (*id).clone()).collect());
        engine.selection_style().width_unit
    };
    let outside = draw_at(&mut engine, 100.0, 100.0);
    engine.pan_by(-4400.0, 0.0);
    let inside = draw_at(&mut engine, 300.0, 300.0);
    assert_eq!(of(&mut engine, &[&outside]), Some(WidthUnit::Screen));
    assert_eq!(of(&mut engine, &[&inside]), Some(WidthUnit::Video));
    assert_eq!(of(&mut engine, &[&inside, &outside]), None, "they disagree");
    // Selected with its scene, as Select All selects it, it is still the line's.
    let frame = engine.drawing_scene().expect("a scene").id.clone();
    assert_eq!(of(&mut engine, &[&inside, &frame]), Some(WidthUnit::Video));
    engine.set_dynamic_size(false);
    assert_eq!(of(&mut engine, &[&outside]), Some(WidthUnit::Board));
    assert_eq!(of(&mut engine, &[&inside]), Some(WidthUnit::Video));
}

/// One in a scene that is not at the scene's scale — drawn there before scenes had one —
/// is not said to be so many pixels of the video, which it is not.
#[test]
fn a_width_that_is_no_pixel_of_the_video_is_not_called_one() {
    let mut frame = frame_at_origin(540.0);
    frame.id = "scene".into();
    let mut old = box_at(100.0, 100.0, 50.0, 50.0);
    old.frame_id = Some("scene".into());
    let id = old.id.clone();
    let mut engine = engine_with_scene(vec![old, frame]);
    engine.select(vec![id]);
    // 2 units are 4 pixels of a scene 540 units high.
    assert_eq!(engine.selection_style().stroke_width, Some(2.0));
    assert_eq!(engine.selection_style().width_unit, Some(WidthUnit::Board));
}
