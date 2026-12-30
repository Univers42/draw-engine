//! What a width and a text size stand for inside a scene.
//!
//! The number is pixels of the video (`ci_dynamic_size.rs` holds that it is so at any zoom).
//! What moves is what the **names** stand for: S, M and L, and S to XL for a text, are three
//! times there what they are on the board, because a scene is a 1080 picture seen whole. A
//! line of 2 and a text of 20 cannot be seen in one, and were the defaults.
//!
//! So a name goes with her from the board into a scene and stands for more there, and a
//! number she typed is that number in both. The lead's decision, 2026-12-30.

mod common;
use common::*;
use draw_engine::*;

/// A scene 960 by 540 at the board's origin, half a unit to a pixel of the video.
const PIXEL: f64 = 0.5;

fn scene() -> DrawElement {
    let mut frame = frame_at_origin(100.0);
    frame.id = "scene".into();
    (frame.width, frame.height) = (960.0, 540.0);
    frame
}

fn board() -> DrawEngine {
    let mut engine = engine_with_scene(vec![scene()]);
    engine.set_dynamic_size(true);
    engine
}

/// The one thing `act` makes.
fn made(engine: &mut DrawEngine, act: impl FnOnce(&mut DrawEngine)) -> DrawElement {
    let before: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    act(engine);
    engine
        .get_scene()
        .into_iter()
        .find(|el| !before.contains(&el.id))
        .expect("it was made")
}

/// Draws with `tool` in the scene, or on the board far below it.
fn draw(engine: &mut DrawEngine, tool: DrawTool, in_scene: bool) -> DrawElement {
    let y = if in_scene { 100.0 } else { 2000.0 };
    engine.clear_selection();
    engine.set_tool(tool);
    made(engine, |engine| {
        engine.begin_pointer(100.0, y, false, false);
        for step in 1..=6 {
            let along = 20.0 * f64::from(step);
            engine.move_pointer(100.0 + along, y + along / 2.0, false, false);
        }
        engine.end_pointer();
    })
}

fn write(engine: &mut DrawEngine, in_scene: bool) -> DrawElement {
    let y = if in_scene { 300.0 } else { 2300.0 };
    engine.clear_selection();
    engine.set_tool(DrawTool::Text);
    made(engine, |engine| {
        engine.begin_pointer(100.0, y, false, false);
        engine.end_pointer();
        engine.commit_text_edit("Bonjour", true);
    })
}

fn key(key: f64) -> DrawElementStylePatch {
    DrawElementStylePatch {
        stroke_width_key: Some(key),
        ..Default::default()
    }
}

fn number(width: f64) -> DrawElementStylePatch {
    DrawElementStylePatch {
        stroke_width: Some(width),
        ..Default::default()
    }
}

fn say(engine: &mut DrawEngine, ids: &[&str]) -> draw_engine::engine::SelectionStyle {
    engine.select(ids.iter().map(|id| (*id).to_string()).collect());
    engine.selection_style()
}

#[test]
fn with_nothing_chosen_a_line_is_6_and_a_text_60_in_a_scene() {
    let mut engine = board();
    let line = draw(&mut engine, DrawTool::Freedraw, true);
    assert_close(line.stroke_width, 6.0 * PIXEL);
    let shape = draw(&mut engine, DrawTool::Rectangle, true);
    assert_close(shape.stroke_width, 6.0 * PIXEL);
    let text = write(&mut engine, true);
    assert_close(text.font_size.unwrap(), 60.0 * PIXEL);
    // And 2 and 20 on the board, as they always were.
    assert_close(
        draw(&mut engine, DrawTool::Freedraw, false).stroke_width,
        2.0,
    );
    assert_close(write(&mut engine, false).font_size.unwrap(), 20.0);
}

#[test]
fn a_name_goes_with_her_and_the_button_stays_pressed() {
    let mut engine = board();
    // M on the board, then the three in the scene.
    draw(&mut engine, DrawTool::Freedraw, false);
    engine.clear_selection();
    assert_eq!(engine.selection_style().stroke_width_key, Some(2.0));
    for (picked, in_scene) in [(1.0, 3.0), (2.0, 6.0), (4.0, 12.0)] {
        engine.apply_style(key(picked));
        let line = draw(&mut engine, DrawTool::Freedraw, true);
        assert_close(line.stroke_width, in_scene * PIXEL);
        engine.clear_selection();
        let next = engine.selection_style();
        assert_eq!(next.stroke_width, Some(in_scene));
        assert_eq!(next.stroke_width_key, Some(picked), "its button is pressed");
        assert_eq!(next.width_unit, Some(WidthUnit::Video));
        // Drawn and selected, it says the same.
        let drawn = say(&mut engine, &[&line.id]);
        assert_eq!(drawn.stroke_width, Some(in_scene));
        assert_eq!(drawn.stroke_width_key, Some(picked));
        // Back on the board the same name is the board's.
        let outside = draw(&mut engine, DrawTool::Freedraw, false);
        assert_close(outside.stroke_width, picked);
    }
    for (picked, in_scene) in [(16.0, 48.0), (28.0, 84.0), (36.0, 108.0)] {
        engine.clear_selection();
        engine.set_font_size_key(picked);
        let text = write(&mut engine, true);
        assert_close(text.font_size.unwrap(), in_scene * PIXEL);
        let drawn = say(&mut engine, &[&text.id]);
        assert_eq!(drawn.font_size, Some(in_scene));
        assert_eq!(drawn.font_size_key, Some(picked));
        assert_eq!(drawn.font_size_unit, Some(WidthUnit::Video));
        assert_eq!(engine.get_font_size(), in_scene);
        let outside = write(&mut engine, false);
        assert_close(outside.font_size.unwrap(), picked);
        assert_eq!(
            say(&mut engine, &[&outside.id]).font_size_unit,
            Some(WidthUnit::Screen)
        );
    }
}

#[test]
fn a_typed_number_is_that_number_in_both() {
    let mut engine = board();
    draw(&mut engine, DrawTool::Freedraw, false);
    engine.clear_selection();
    engine.apply_style(number(5.0));
    engine.set_font_size(33.0);
    assert_close(
        draw(&mut engine, DrawTool::Freedraw, true).stroke_width,
        5.0 * PIXEL,
    );
    assert_close(write(&mut engine, true).font_size.unwrap(), 33.0 * PIXEL);
    engine.clear_selection();
    assert_eq!(engine.selection_style().stroke_width, Some(5.0));
    assert_close(
        draw(&mut engine, DrawTool::Freedraw, false).stroke_width,
        5.0,
    );
    assert_close(write(&mut engine, false).font_size.unwrap(), 33.0);
    // Typed 6 in a scene is what M is there, and is 6 outside it: she wrote the number.
    draw(&mut engine, DrawTool::Freedraw, true);
    engine.clear_selection();
    engine.apply_style(number(6.0));
    assert_eq!(engine.selection_style().stroke_width_key, Some(2.0));
    assert_close(
        draw(&mut engine, DrawTool::Freedraw, false).stroke_width,
        6.0,
    );
}

/// One name on things in both places is one name, and each takes what it is where it lies.
#[test]
fn a_name_picked_for_things_in_both_places_is_each_places_own() {
    let mut engine = board();
    let inside = draw(&mut engine, DrawTool::Freedraw, true).id;
    let outside = draw(&mut engine, DrawTool::Freedraw, false).id;
    let both = say(&mut engine, &[&inside, &outside]);
    assert_eq!((both.stroke_width, both.width_unit), (None, None));
    assert_eq!(both.stroke_width_key, Some(2.0), "both are M");
    let widths = |engine: &DrawEngine| {
        let all = engine.get_scene();
        let of = |id: &str| all.iter().find(|el| el.id == id).unwrap().stroke_width;
        (of(&inside), of(&outside))
    };
    engine.preview_style(key(4.0));
    assert_eq!(
        widths(&engine),
        (12.0 * PIXEL, 4.0),
        "while it is only shown"
    );
    engine.apply_style(key(4.0));
    assert_eq!(widths(&engine), (12.0 * PIXEL, 4.0));
    engine.undo();
    assert_eq!(widths(&engine), (6.0 * PIXEL, 2.0), "one step");
    engine.select(vec![inside.clone(), outside.clone()]);
    engine.apply_style(number(5.0));
    assert_eq!(widths(&engine), (5.0 * PIXEL, 5.0));
}

#[test]
fn a_label_is_counted_as_its_shape_is() {
    for tool in [DrawTool::Rectangle, DrawTool::StickyNote] {
        for (in_scene, size) in [(true, 60.0 * PIXEL), (false, 20.0)] {
            let mut engine = board();
            let shape = draw(&mut engine, tool, in_scene);
            if tool == DrawTool::Rectangle {
                engine.select(vec![shape.id.clone()]);
                assert!(engine.edit_selected_text());
            }
            engine.commit_text_edit("ok", true);
            let label = engine
                .get_scene()
                .into_iter()
                .find(|el| el.container_id.is_some())
                .expect("a label");
            let given = label.base_font_size.or(label.font_size).unwrap();
            assert_close_msg(given, size, format!("{tool:?} in a scene: {in_scene}"));
            let holder = label.container_id.clone().unwrap();
            let said = say(&mut engine, &[&holder]);
            assert_eq!(said.font_size_key, Some(20.0));
        }
    }
}

/// A text is given its scene when it is done, and is in it while it is being typed.
#[test]
fn a_size_picked_while_typing_in_a_scene_is_the_scenes() {
    let mut engine = board();
    engine.set_tool(DrawTool::Text);
    let text = made(&mut engine, |engine| {
        engine.begin_pointer(100.0, 100.0, false, false);
        engine.end_pointer();
        assert_eq!(engine.selection_style().font_size, Some(60.0));
        engine.set_font_size_key(28.0);
        let said = engine.selection_style();
        assert_eq!(said.font_size, Some(84.0));
        assert_eq!(said.font_size_unit, Some(WidthUnit::Video));
        engine.commit_text_edit("hi", true);
    });
    assert_close(text.font_size.unwrap(), 84.0 * PIXEL);
}

/// Drawn in a scene before scenes counted anything, or on the board and dragged in: it says
/// how wide it is in the film, so the number shown is the one to type to match it. Nothing
/// of it is touched by being read.
#[test]
fn a_stroke_of_before_says_its_width_in_the_video() {
    let mut old = box_at(100.0, 100.0, 50.0, 50.0);
    old.id = "old".into();
    old.frame_id = Some("scene".into());
    let mut words = text_at(100.0, 300.0, 80.0, 25.0);
    words.id = "words".into();
    words.frame_id = Some("scene".into());
    words.font_size = Some(20.0);
    let mut engine = engine_with_measure(vec![old.clone(), words.clone(), scene()]);
    engine.set_dynamic_size(true);
    // 2 units are 4 pixels of a scene half a unit to a pixel.
    let said = say(&mut engine, &["old"]);
    assert_eq!(said.stroke_width, Some(4.0));
    assert_eq!(said.width_unit, Some(WidthUnit::Video));
    let said = say(&mut engine, &["words"]);
    assert_eq!(said.font_size, Some(40.0));
    assert_eq!(said.font_size_unit, Some(WidthUnit::Video));
    assert_eq!(engine.get_scene()[0], old, "it is only read");

    let new = draw(&mut engine, DrawTool::Rectangle, true).id;
    assert_eq!(say(&mut engine, &["old", &new]).stroke_width, None, "mixed");
    engine.select(vec![new.clone()]);
    engine.apply_style(number(4.0));
    let matched = say(&mut engine, &["old", &new]);
    assert_eq!(matched.stroke_width, Some(4.0));
    let all = engine.get_scene();
    let of = |id: &str| all.iter().find(|el| el.id == id).unwrap();
    assert_eq!(of(&new).stroke_width, old.stroke_width);
    // Given one itself, it takes it in the same pixels, and its scale is left alone.
    engine.select(vec!["old".into()]);
    engine.apply_style(key(2.0));
    engine.select(vec!["words".into()]);
    engine.set_font_size(50.0);
    engine.step_font_size(true);
    let all = engine.get_scene();
    let of = |id: &str| all.iter().find(|el| el.id == id).unwrap();
    assert_close(of("old").stroke_width, 6.0 * PIXEL);
    assert_eq!(of("old").size_scale, None);
    assert_close(of("words").font_size.unwrap(), 55.0 * PIXEL);
}

/// She has drawn on the board, makes a scene and takes the pen: that is where she is.
#[test]
fn a_scene_just_made_is_the_one_she_draws_in() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_dynamic_size(true);
    draw(&mut engine, DrawTool::Freedraw, false);
    let before = engine.style_revision();
    engine.set_tool(DrawTool::Frame);
    engine.begin_pointer(10.0, 10.0, false, false);
    engine.move_pointer(490.0, 280.0, false, false);
    engine.end_pointer();
    engine.clear_selection();
    let next = engine.selection_style();
    assert_eq!(next.width_unit, Some(WidthUnit::Video));
    assert_eq!(next.stroke_width, Some(6.0));
    assert_ne!(engine.style_revision(), before);
}

/// The panel reads again only when the revision changes. When the scene she drew in is
/// gone the words go by the view once more, and so does the revision.
#[test]
fn the_revision_follows_the_view_when_the_scene_is_gone() {
    let mut a = scene();
    a.id = "a".into();
    let mut b = scene();
    b.id = "b".into();
    (b.x, b.width, b.height) = (5000.0, 1920.0, 1080.0);
    let mut engine = engine_with_scene(vec![a, b]);
    engine.set_dynamic_size(true);
    draw(&mut engine, DrawTool::Freedraw, true);
    engine.select(vec!["a".into()]);
    engine.delete_selection();
    // What was in it is selected now.
    engine.clear_selection();
    let mut seen: Vec<(u32, Option<WidthUnit>)> = Vec::new();
    for by in [0.0, -5000.0, 5000.0] {
        engine.pan_by(by, 0.0);
        let now = (engine.style_revision(), engine.selection_style().width_unit);
        for other in &seen {
            assert_eq!(other.0 == now.0, other.1 == now.1, "{other:?} and {now:?}");
        }
        seen.push(now);
    }
    assert_eq!(seen[1].1, Some(WidthUnit::Video));
}

/// A style copied from the board onto a thing in a scene is the same names there.
#[test]
fn a_style_is_pasted_by_name() {
    let mut engine = board();
    let outside = draw(&mut engine, DrawTool::Rectangle, false).id;
    engine.select(vec![outside]);
    engine.apply_style(key(4.0));
    assert!(engine.copy_styles());
    let inside = draw(&mut engine, DrawTool::Rectangle, true).id;
    engine.apply_style(key(1.0));
    engine.select(vec![inside.clone()]);
    engine.paste_styles();
    assert_eq!(engine.selection_style().stroke_width, Some(12.0));
}
