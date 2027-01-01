//! The edge of a turned scene, pressed while something else is selected: where the rule of
//! the card's edge (`ci_scene_boxes.rs`) meets the rule of the selection's box
//! (`ci_grab_selected.rs`).
//!
//! The edge of a card takes the scene, whatever is drawn over that line. The scene so found
//! is then one more thing under the press: lying in the box round what is selected, it is
//! left where it is by a drag and taken alone by a click (`App.tsx@1118751f:9572-9590`,
//! `:12191-12349`). Excalidraw has no turned scenes; the second half is its own.

mod common;
use common::*;
use draw_engine::*;

/// On the left side of the scene, two pixels in, and on the drawing that reaches there.
const EDGE: (f64, f64) = (302.0, 320.0);
const BY: (f64, f64) = (50.0, 30.0);

const ONE: (f64, f64) = (300.0, 200.0);
const DRAWING: (f64, f64) = (300.0, 200.0);
const ABOVE: (f64, f64) = (100.0, 60.0);
const BELOW: (f64, f64) = (500.0, 500.0);

/// A scene whose drawing is as big as it is, and two shapes outside it. The box round the two
/// has the scene's left side in it, and that round either one has not.
fn board() -> DrawEngine {
    let mut one = frame_at_origin(100.0);
    one.id = "one".into();
    (one.x, one.y, one.width, one.height) = (ONE.0, ONE.1, 400.0, 250.0);
    let mut drawing = filled(box_at(DRAWING.0, DRAWING.1, 400.0, 250.0));
    drawing.id = "drawing".into();
    drawing.frame_id = Some("one".into());
    let mut above = filled(box_at(ABOVE.0, ABOVE.1, 80.0, 80.0));
    above.id = "above".into();
    let mut below = filled(box_at(BELOW.0, BELOW.1, 80.0, 80.0));
    below.id = "below".into();
    let mut engine = DrawEngine::new();
    engine.set_viewport(1000.0, 800.0, 1.0);
    engine.set_scene(Scene::new(vec![one, drawing, above, below]));
    engine.set_tool(DrawTool::Select);
    engine
}

fn select(engine: &mut DrawEngine, ids: &[&str]) {
    engine.select(ids.iter().map(|id| id.to_string()).collect());
}

fn selection(engine: &DrawEngine) -> Vec<String> {
    let mut ids = engine.get_selection();
    ids.sort();
    ids
}

/// A press as the host makes one: what it is on is asked of the engine, and told back to it.
fn press_edge(engine: &mut DrawEngine) {
    let card = engine
        .turned_scene_at(&["one".to_owned()], EDGE.0, EDGE.1)
        .expect("a card under the press");
    assert!(card.edge, "setup: the press is on the edge of the card");
    engine.press_scene(&card.id);
    engine.begin_pointer(EDGE.0, EDGE.1, false, false);
}

fn drag_edge(engine: &mut DrawEngine) {
    press_edge(engine);
    engine.move_pointer(EDGE.0 + BY.0, EDGE.1 + BY.1, false, false);
    engine.end_pointer();
}

/// Where the scene, its drawing, the shape above and the shape below are.
fn places(engine: &DrawEngine) -> [(f64, f64); 4] {
    let scene = engine.get_scene();
    ["one", "drawing", "above", "below"].map(|id| {
        let element = scene.iter().find(|el| el.id == id).expect("on the board");
        (element.x, element.y)
    })
}

const AT_REST: [(f64, f64); 4] = [ONE, DRAWING, ABOVE, BELOW];

fn moved(from: (f64, f64)) -> (f64, f64) {
    (from.0 + BY.0, from.1 + BY.1)
}

#[test]
fn with_the_selection_elsewhere_a_drag_takes_the_scene_and_what_it_holds() {
    let mut engine = board();
    select(&mut engine, &["above"]);
    assert_eq!(places(&engine), AT_REST);
    drag_edge(&mut engine);
    assert_eq!(selection(&engine), ["one"]);
    assert_eq!(
        places(&engine),
        [moved(ONE), moved(DRAWING), ABOVE, BELOW],
        "the scene and its drawing, and not what was selected"
    );
}

#[test]
fn in_the_box_of_the_selection_a_drag_carries_the_selection_and_leaves_the_scene() {
    let mut engine = board();
    select(&mut engine, &["above", "below"]);
    assert_eq!(places(&engine), AT_REST);
    drag_edge(&mut engine);
    assert_eq!(selection(&engine), ["above", "below"]);
    assert_eq!(
        places(&engine),
        [ONE, DRAWING, moved(ABOVE), moved(BELOW)],
        "the two selected, and not the scene"
    );
}

#[test]
fn in_the_box_of_the_selection_a_click_takes_the_scene_alone() {
    let mut engine = board();
    select(&mut engine, &["above", "below"]);
    assert_eq!(places(&engine), AT_REST);
    press_edge(&mut engine);
    assert_eq!(selection(&engine), ["above", "below"], "not at the press");
    engine.end_pointer();
    assert_eq!(selection(&engine), ["one"], "the scene, not its drawing");
    assert_eq!(places(&engine), AT_REST);
}

#[test]
fn selected_with_another_the_scene_carries_both() {
    let mut engine = board();
    select(&mut engine, &["one", "above"]);
    assert_eq!(places(&engine), AT_REST);
    drag_edge(&mut engine);
    assert_eq!(selection(&engine), ["above", "one"]);
    assert_eq!(
        places(&engine),
        [moved(ONE), moved(DRAWING), moved(ABOVE), BELOW]
    );
}

#[test]
fn with_ctrl_the_scene_is_taken_at_the_press_and_a_drag_is_a_band() {
    let mut engine = board();
    select(&mut engine, &["above", "below"]);
    assert_eq!(places(&engine), AT_REST);
    engine.set_ctrl_held(true);
    press_edge(&mut engine);
    assert_eq!(selection(&engine), ["one"], "at the press");
    engine.move_pointer(EDGE.0 - 20.0, EDGE.1 - 20.0, false, false);
    assert_eq!(selection(&engine), ["one"], "while the band holds nothing");
    // Round the shape above: only a band takes it.
    engine.move_pointer(ABOVE.0 - 20.0, ABOVE.1 - 20.0, false, false);
    assert_eq!(selection(&engine), ["above"]);
    engine.end_pointer();
    assert_eq!(selection(&engine), ["above"]);
    assert_eq!(places(&engine), AT_REST, "nothing is carried");
}
