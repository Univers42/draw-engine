//! The angle typed in the panel: the turn of the handle above a box, by number
//! (`DrawEngine::set_selection_angle`), the oracle's `Stats/Angle.tsx@1118751f:29-103`.

mod common;
use common::*;
use draw_engine::*;

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
}

fn element(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .expect("it is on the board")
}

fn degrees(engine: &DrawEngine, id: &str) -> f64 {
    element(engine, id).angle.to_degrees()
}

fn holding(elements: Vec<DrawElement>, ids: &[&str]) -> DrawEngine {
    let mut engine = engine_with_measure(elements);
    engine.select(ids.iter().map(|id| (*id).to_owned()).collect());
    engine
}

#[test]
fn a_typed_angle_turns_a_text_about_its_middle_in_one_step() {
    let mut engine = holding(vec![named(text_at(10.0, 20.0, 80.0, 25.0), "t")], &["t"]);
    assert_eq!(engine.selection_style().angle, Some(0.0));
    engine.set_selection_angle(12.0);
    assert_close(degrees(&engine, "t"), 12.0);
    assert_eq!(engine.selection_style().angle, Some(12.0));
    let turned = element(&engine, "t");
    assert_eq!((turned.x, turned.y), (10.0, 20.0));
    assert_eq!((turned.width, turned.height), (80.0, 25.0));
    // The same again is no edit, and neither is what is not a number.
    let version = turned.version;
    engine.set_selection_angle(12.0);
    engine.set_selection_angle(f64::NAN);
    assert_eq!(element(&engine, "t").version, version);
    engine.undo();
    assert_eq!(degrees(&engine, "t"), 0.0);
}

#[test]
fn the_angle_shown_is_rounded_to_a_hundredth_and_is_one_turn_at_most() {
    let shown = |typed: f64| {
        let mut engine = holding(vec![named(box_at(0.0, 0.0, 50.0, 50.0), "b")], &["b"]);
        engine.set_selection_angle(typed);
        engine.selection_style().angle
    };
    assert_eq!(shown(33.333), Some(33.33));
    assert_eq!(shown(-12.0), Some(-12.0));
    assert_eq!(shown(372.0), Some(12.0));
    let mut hair = named(box_at(0.0, 0.0, 50.0, 50.0), "b");
    hair.angle = -1e-9;
    let shown = holding(vec![hair], &["b"]).selection_style().angle;
    assert_eq!(shown.map(f64::is_sign_negative), Some(false), "not -0");
}

/// `boundTextElement` takes the same angle, and `updateBindings` runs (`:51-57`).
#[test]
fn a_shapes_label_turns_with_it_and_the_arrow_on_it_follows() {
    let mut arrow = named(
        connector(100.0, 300.0, 100.0, 60.0, DrawElementType::Arrow),
        "a",
    );
    arrow.end_binding = Some("b".into());
    let shape = named(box_at(0.0, 0.0, 200.0, 60.0), "b");
    let mut engine = engine_with_measure(vec![shape, arrow]);
    engine.handle_double_click(100.0, 30.0);
    let label = engine.drain_events().text_edit.expect("a label").id;
    engine.set_element_text(&label, "words");
    engine.select(vec!["b".into()]);
    let end = |engine: &DrawEngine| {
        let arrow = element(engine, "a");
        let last = *arrow.points.expect("points").last().expect("one");
        [arrow.x + last[0], arrow.y + last[1]]
    };
    let before = end(&engine);
    engine.set_selection_angle(90.0);
    assert_close(degrees(&engine, "b"), 90.0);
    assert_close(degrees(&engine, &label), 90.0);
    // The words are the shape's: selected by themselves they have no angle to type.
    engine.select(vec![label.clone()]);
    if engine.get_selection() == [label.clone()] {
        assert_eq!(engine.selection_style().angle, None);
    }
    engine.set_selection_angle(10.0);
    assert_close(degrees(&engine, &label), 90.0);
    // On its end the box is 200 tall: its lower edge has gone from 60 to 130.
    assert!(
        end(&engine)[1] > before[1] + 40.0,
        "{before:?} to {:?}",
        end(&engine)
    );
}

#[test]
fn what_does_not_turn_has_no_angle() {
    let frame = named(frame_at_origin(100.0), "f");
    let one = named(box_at(0.0, 0.0, 50.0, 50.0), "one");
    let two = named(box_at(80.0, 0.0, 50.0, 50.0), "two");
    let mut locked = named(box_at(160.0, 0.0, 50.0, 50.0), "locked");
    locked.locked = Some(true);
    let mut elbow = named(
        connector(0.0, 200.0, 100.0, 300.0, DrawElementType::Arrow),
        "elbow",
    );
    elbow.elbowed = Some(true);
    let all = vec![frame, one, two, locked, elbow];
    for held in [&["f"][..], &["one", "two"], &["elbow"], &[]] {
        let mut engine = holding(all.clone(), held);
        assert_eq!(engine.selection_style().angle, None, "{held:?}");
        engine.set_selection_angle(30.0);
        for id in held {
            assert_eq!(element(&engine, id).angle, 0.0, "{id}");
        }
    }
    // A right-click selects a locked one, so the menu can unlock it.
    let mut engine = engine_with_measure(all);
    engine.select_element("locked");
    assert_eq!(engine.selection_style().count, 1);
    assert_eq!(engine.selection_style().angle, None);
    engine.set_selection_angle(30.0);
    assert_eq!(element(&engine, "locked").angle, 0.0);
}

/// A turn asks no frame anything (`isElementInFrame` says yes of whatever is not being dragged,
/// `frame.ts@1118751f:845-855`): a loose bar laid down inside a scene is loose still, and one of the
/// scene's stood up across its edge is the scene's still.
///
/// This pinned the opposite, `a_turn_that_brings_it_into_a_scene_puts_it_there`: containment.
#[test]
fn a_turn_changes_no_scene() {
    let frame = named(frame_at_origin(200.0), "scene");
    let bar = named(box_at(90.0, -60.0, 20.0, 160.0), "bar");
    let held = |engine: &DrawEngine| element(engine, "bar").frame_id;
    let mut engine = holding(vec![frame.clone(), bar.clone()], &["bar"]);
    engine.set_selection_angle(90.0);
    let laid = element(&engine, "bar");
    assert!(element_in_frame_bounds(&laid, &frame), "setup: wholly in");
    assert_eq!(held(&engine), None);

    let mut member = laid;
    member.frame_id = Some("scene".into());
    let mut engine = holding(vec![frame, member], &["bar"]);
    engine.set_selection_angle(0.0);
    assert_eq!(element(&engine, "bar").angle, 0.0, "setup: stood up");
    assert_eq!(held(&engine).as_deref(), Some("scene"));
}

/// Turning an arrow lets go of what it is tied to (`turn_to`). Leaving the field with the
/// number it had is no turn.
#[test]
fn the_angle_it_already_has_leaves_an_arrow_tied() {
    let mut arrow = named(
        connector(100.0, 300.0, 100.0, 60.0, DrawElementType::Arrow),
        "a",
    );
    arrow.end_binding = Some("b".into());
    let shape = named(box_at(0.0, 0.0, 200.0, 60.0), "b");
    let mut engine = holding(vec![shape, arrow], &["a"]);
    engine.set_selection_angle(0.0);
    assert_eq!(element(&engine, "a").end_binding.as_deref(), Some("b"));
    engine.set_selection_angle(20.0);
    assert_eq!(element(&engine, "a").end_binding, None);
}
