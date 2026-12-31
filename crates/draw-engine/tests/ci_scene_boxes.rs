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
    frame.roundness = Some(FRAME_RADIUS);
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

#[test]
fn a_scene_in_a_scene_says_whose_it_is_and_only_a_frame_s() {
    let mut inner = scene_at("inner", 50.0, 50.0, 100.0, 100.0);
    inner.frame_id = Some("outer".to_owned());
    let mut astray = scene_at("astray", 900.0, 0.0, 100.0, 100.0);
    astray.frame_id = Some("a frame that is gone".to_owned());
    let engine = board(vec![
        scene_at("outer", 0.0, 0.0, 400.0, 300.0),
        inner,
        astray,
    ]);
    assert_eq!(box_of(&engine, "inner").within.as_deref(), Some("outer"));
    assert_eq!(box_of(&engine, "outer").within, None);
    assert_eq!(box_of(&engine, "astray").within, None);
}

#[test]
fn a_scene_s_corners_are_as_round_as_they_are_painted() {
    let mut square = scene_at("square", 0.0, 0.0, 400.0, 200.0);
    square.roundness = None;
    let mut engine = board(vec![square, scene_at("round", 500.0, 0.0, 400.0, 200.0)]);
    let at_rest = box_of(&engine, "round").radius;
    assert!(at_rest > 0.0);
    assert_close(box_of(&engine, "square").radius, 0.0);
    engine.zoom_at(0.0, 0.0, 0.5);
    assert_close(box_of(&engine, "round").radius, at_rest / 2.0);
}

/// Where the words of a card go, from the canvas's corner.
fn sheet_of(engine: &DrawEngine, id: &str) -> (f64, f64, f64, f64) {
    let place = box_of(engine, id);
    let sheet = place.sheet;
    (
        place.x + sheet.x,
        place.y + sheet.y,
        sheet.width,
        sheet.height,
    )
}

#[test]
fn the_sheet_of_a_scene_that_fits_is_all_of_it_wherever_it_is() {
    let mut engine = board(vec![scene_at("one", 100.0, 50.0, 400.0, 200.0)]);
    assert_eq!(sheet_of(&engine, "one"), (100.0, 50.0, 400.0, 200.0));
    assert!(box_of(&engine, "one").clear);
    // Half off the edge its words go with it, and are not all to be seen.
    engine.pan_by(-300.0, 0.0);
    assert_eq!(sheet_of(&engine, "one"), (-200.0, 50.0, 400.0, 200.0));
    assert!(!box_of(&engine, "one").clear);
}

#[test]
fn the_sheet_of_a_scene_gone_close_to_is_the_part_of_it_that_is_seen() {
    let mut engine = board(vec![scene_at("one", 0.0, 0.0, 400.0, 200.0)]);
    engine.set_viewport_offsets(Offsets {
        top: 60.0,
        right: 200.0,
        bottom: 40.0,
        left: 0.0,
    });
    engine.set_camera(Camera {
        x: -900.0,
        y: -500.0,
        scale: 8.0,
    });
    // Between the bars and beside the panel, whatever part of the scene is there.
    assert_eq!(sheet_of(&engine, "one"), (0.0, 60.0, 800.0, 700.0));
    assert!(box_of(&engine, "one").clear);
    // It ends where the scene does: its foot is panned up into the window.
    engine.pan_by(0.0, -800.0);
    let (_, y, _, height) = sheet_of(&engine, "one");
    assert_close(y + height, 300.0);
    assert!(!box_of(&engine, "one").clear);
}

/// The scenes with no room for a button of 22 pixels beside their name.
fn drawn_beside(engine: &DrawEngine) -> Vec<String> {
    engine.scenes_drawn_beside(6.0, 22.0)
}

/// A line straight down, 100 long, that crosses the height the names are painted at.
fn upright(id: &str, x: f64) -> DrawElement {
    let mut line = connector(x, 150.0, x, 250.0, DrawElementType::Line);
    line.id = id.to_owned();
    line
}

#[test]
fn a_line_drawn_beside_a_scene_s_name_is_where_its_button_goes() {
    let mut engine = board(vec![scene_at("one", 100.0, 200.0, 400.0, 200.0)]);
    let name = box_of(&engine, "one").name_width;
    let at = |engine: &mut DrawEngine, x: f64| {
        let frame = scene_at("one", 100.0, 200.0, 400.0, 200.0);
        engine.set_scene(Scene::new(vec![frame, upright("line", x)]));
        drawn_beside(engine)
    };
    assert_eq!(at(&mut engine, 100.0 + name + 17.0), ["one"]);
    assert!(at(&mut engine, 100.0 + name + 60.0).is_empty(), "past it");
    assert!(
        at(&mut engine, 100.0 + name - 12.0).is_empty(),
        "on the name"
    );
    // The name and the button keep their size: gone close to, the line is further from them.
    assert!(at(&mut engine, 100.0 + (name + 17.0) / 2.0).is_empty());
    engine.zoom_at(100.0, 200.0, 2.0);
    assert_eq!(drawn_beside(&engine), ["one"]);
}

#[test]
fn what_is_not_seen_beside_a_name_or_is_laid_under_the_scene_is_not_in_its_button_s_way() {
    let frame = || scene_at("one", 100.0, 200.0, 400.0, 200.0);
    let mut engine = board(vec![frame()]);
    let x = 100.0 + box_of(&engine, "one").name_width + 17.0;
    let mut with = |others: Vec<DrawElement>, over: Vec<DrawElement>| {
        engine.set_scene(Scene::new([others, vec![frame()], over].concat()));
        drawn_beside(&engine)
    };
    let mut gone = upright("gone", x);
    gone.is_deleted = true;
    assert!(with(vec![], vec![gone]).is_empty());
    let mut cut = upright("its own, cut off at its edge", x);
    cut.frame_id = Some("one".to_owned());
    assert!(with(vec![], vec![cut]).is_empty());
    let mut locked = upright("no press is for it", x);
    locked.locked = Some(true);
    assert!(with(vec![], vec![locked]).is_empty());

    let sheet = filled(box_at(0.0, 0.0, 900.0, 700.0));
    assert!(with(vec![sheet.clone()], vec![]).is_empty(), "a backdrop");
    assert_eq!(with(vec![], vec![sheet]), ["one"], "laid over it");
}
