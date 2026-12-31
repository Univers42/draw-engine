//! Where each scene is on the screen: what a host lays the back of a scene over, and the
//! button that turns it (`engine/scene_boxes.rs`).
//!
//! No oracle — Excalidraw has no scenes. What is held: the box is the frame **as it is
//! painted**, under any camera, in the middle of a drag and in the middle of a peer's; and
//! its place in the film is the film's own.

mod common;
use common::*;
use draw_engine::*;

fn scene_at(id: &str, x: f64, y: f64, width: f64, height: f64) -> DrawElement {
    let mut frame = frame_at_origin(100.0);
    frame.id = id.to_owned();
    frame.name = Some(id.to_owned());
    (frame.x, frame.y) = (x, y);
    (frame.width, frame.height) = (width, height);
    frame
}

fn board(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = DrawEngine::new();
    engine.set_viewport(1000.0, 800.0, 1.0);
    engine.set_scene(Scene::new(elements));
    engine
}

fn box_of(engine: &DrawEngine, id: &str) -> SceneBox {
    engine
        .scene_boxes()
        .into_iter()
        .find(|each| each.id == id)
        .unwrap_or_else(|| panic!("no box for {id}"))
}

#[test]
fn a_scene_s_box_is_its_frame_through_the_camera() {
    let mut engine = board(vec![scene_at("one", 100.0, 50.0, 400.0, 200.0)]);
    engine.set_camera(Camera {
        x: 30.0,
        y: -10.0,
        scale: 0.5,
    });
    let place = box_of(&engine, "one");
    assert_close(place.x, 80.0);
    assert_close(place.y, 15.0);
    assert_close(place.width, 200.0);
    assert_close(place.height, 100.0);
    assert!(place.visible);

    engine.pan_by(-900.0, 0.0);
    assert!(!box_of(&engine, "one").visible, "panned out of the window");
}

#[test]
fn its_name_is_as_wide_as_it_is_painted_whatever_the_zoom() {
    let mut engine = board(vec![
        scene_at("a", 0.0, 0.0, 400.0, 200.0),
        scene_at("a far longer name", 0.0, 400.0, 400.0, 200.0),
    ]);
    let (short, long) = (box_of(&engine, "a"), box_of(&engine, "a far longer name"));
    assert!(short.name_width > 0.0 && long.name_width > short.name_width);
    engine.zoom_at(0.0, 0.0, 0.5);
    assert_close(box_of(&engine, "a").name_width, short.name_width);
}

#[test]
fn a_scene_is_numbered_as_the_film_plays_it_and_layered_as_it_lies() {
    let mut first = scene_at("made first", 0.0, 0.0, 100.0, 100.0);
    let mut second = scene_at("made second", 200.0, 0.0, 100.0, 100.0);
    first.path_step = Some(1);
    second.path_step = Some(0);
    let mut gone = scene_at("gone", 400.0, 0.0, 100.0, 100.0);
    gone.is_deleted = true;
    let engine = board(vec![first, second, gone]);

    let boxes = engine.scene_boxes();
    let told: Vec<_> = boxes
        .iter()
        .map(|each| (each.id.as_str(), each.step))
        .collect();
    assert_eq!(told, [("made second", 1), ("made first", 2)]);
    assert!(box_of(&engine, "made second").layer > box_of(&engine, "made first").layer);
}

#[test]
fn a_frame_being_dragged_is_where_the_drag_has_it() {
    let mut engine = board(vec![scene_at("one", 100.0, 100.0, 400.0, 300.0)]);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(100.0, 250.0, false, false);
    engine.move_pointer(160.0, 290.0, false, false);
    let place = box_of(&engine, "one");
    assert_close(place.x, 160.0);
    assert_close(place.y, 140.0);
}

#[test]
fn a_frame_a_peer_is_dragging_is_where_they_have_it_now() {
    let mut engine = board(vec![scene_at("one", 100.0, 100.0, 400.0, 300.0)]);
    let mut theirs = engine.get_scene().remove(0);
    theirs.x = 220.0;
    theirs.width = 500.0;
    engine.set_peers(vec![Peer {
        id: "bea".to_owned(),
        name: "Bea".to_owned(),
        color: "#f00".to_owned(),
        holds: vec!["one".to_owned()],
        preview: vec![theirs],
    }]);
    let place = box_of(&engine, "one");
    assert_close(place.x, 220.0);
    assert_close(place.width, 500.0);
}
