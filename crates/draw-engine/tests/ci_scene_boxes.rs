//! Where each scene is on the screen: what a host lays the back of a scene over, and the
//! button that turns it (`engine/scene_boxes.rs`).
//!
//! No oracle — Excalidraw has no scenes. What is held: the box is the frame **as it is
//! painted**, under any camera, in the middle of a drag and in the middle of a peer's; and
//! its place in the film is the film's own.

mod common;
use common::*;
use draw_engine::render::ink::PaintedFor;
use draw_engine::scene::geometry::{paths_walked, point_boxes_worked_out};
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

/// Which card a point is on, of the scenes `turned`: its id, and whether on its edge.
fn turned_at(engine: &DrawEngine, turned: &[&str], x: f64, y: f64) -> Option<(String, bool)> {
    let turned: Vec<String> = turned.iter().map(|&id| id.to_owned()).collect();
    engine
        .turned_scene_at(&turned, x, y)
        .map(|hit| (hit.id, hit.edge))
}

/// Whether a press there on the front takes the scene.
fn front_takes(engine: &mut DrawEngine, x: f64, y: f64) -> bool {
    engine.clear_selection();
    engine.begin_pointer(x, y, false, false);
    let taken = !engine.get_selection().is_empty();
    engine.end_pointer();
    taken
}

#[test]
fn the_edge_of_a_card_is_where_the_edge_of_its_front_is_at_any_zoom() {
    for scale in [0.5, 1.0, 3.0] {
        let mut engine = board(vec![scene_at("one", 100.0, 100.0, 200.0, 150.0)]);
        engine.set_tool(DrawTool::Select);
        engine.set_camera(Camera {
            x: 0.0,
            y: 0.0,
            scale,
        });
        let place = box_of(&engine, "one");
        let high = place.y + place.height * 0.6;
        for step in 0..=60 {
            // From a little left of the line to well inside it.
            let x = place.x - 14.0 + f64::from(step) * 0.5;
            let front = front_takes(&mut engine, x, high);
            let back = turned_at(&engine, &["one"], x, high);
            if x >= place.x {
                assert_eq!(back, Some(("one".to_owned(), front)), "{x} at {scale}");
            } else {
                assert_eq!(back, None, "out of it, the board finds it as on the front");
            }
        }
    }
}

#[test]
fn the_middle_of_the_smallest_card_is_its_back() {
    let mut engine = board(vec![scene_at("one", 100.0, 100.0, 16.0, 40.0)]);
    engine.set_tool(DrawTool::Select);
    let edge = |x: f64| turned_at(&engine, &["one"], x, 120.0).map(|(_, edge)| edge);
    assert_eq!(edge(102.0), Some(true));
    assert_eq!(edge(108.0), Some(false));
    assert_eq!(edge(114.0), Some(true));
}

#[test]
fn a_card_has_an_edge_for_the_tool_that_takes_things_and_when_the_scene_is_hers_to_take() {
    let mut engine = board(vec![scene_at("one", 100.0, 100.0, 400.0, 300.0)]);
    let at = |engine: &DrawEngine| turned_at(engine, &["one"], 101.0, 250.0).map(|(_, edge)| edge);
    engine.set_tool(DrawTool::Select);
    assert_eq!(at(&engine), Some(true));
    engine.set_tool(DrawTool::Eraser);
    assert_eq!(at(&engine), Some(false));
    engine.set_tool(DrawTool::Select);
    engine.set_peers(vec![Peer {
        id: "bea".to_owned(),
        name: "Bea".to_owned(),
        color: "#f00".to_owned(),
        holds: vec!["one".to_owned()],
        preview: vec![],
    }]);
    assert_eq!(at(&engine), Some(false), "somebody has it");
    let mut locked = scene_at("one", 100.0, 100.0, 400.0, 300.0);
    locked.locked = Some(true);
    let mut engine = board(vec![locked]);
    engine.set_tool(DrawTool::Select);
    assert_eq!(at(&engine), Some(false), "locked");
    assert_eq!(turned_at(&engine, &[], 101.0, 250.0), None, "its front");
}

#[test]
fn of_two_cards_the_one_on_top_is_pressed_and_its_edge_is_over_the_other() {
    let mut engine = board(vec![
        scene_at("under", 100.0, 100.0, 400.0, 300.0),
        scene_at("over", 300.0, 200.0, 400.0, 300.0),
    ]);
    engine.set_tool(DrawTool::Select);
    let both = ["over", "under"];
    let on = |id: &str, edge: bool| Some((id.to_owned(), edge));
    assert_eq!(turned_at(&engine, &both, 400.0, 300.0), on("over", false));
    assert_eq!(turned_at(&engine, &both, 297.0, 300.0), on("over", true));
    assert_eq!(turned_at(&engine, &both, 280.0, 300.0), on("under", false));
    // The front of the one on top is not a card.
    assert_eq!(
        turned_at(&engine, &["under"], 297.0, 300.0),
        on("under", false)
    );
}

#[test]
fn a_press_on_the_edge_of_a_card_takes_the_scene_and_not_what_is_drawn_over_its_line() {
    let mut drawing = filled(box_at(100.0, 100.0, 400.0, 300.0));
    drawing.id = "drawing".to_owned();
    drawing.frame_id = Some("one".to_owned());
    let mut engine = board(vec![scene_at("one", 100.0, 100.0, 400.0, 300.0), drawing]);
    engine.set_tool(DrawTool::Select);
    let drag = |engine: &mut DrawEngine| {
        engine.clear_selection();
        engine.begin_pointer(104.0, 250.0, false, false);
        engine.move_pointer(154.0, 280.0, false, false);
        engine.end_pointer();
        engine.get_selection()
    };
    engine.press_scene("one");
    assert_eq!(drag(&mut engine), ["one"]);
    assert_close(box_of(&engine, "one").x, 150.0);
    // The one press only.
    engine.pan_by(-50.0, -30.0);
    assert_eq!(drag(&mut engine), ["drawing"]);
    // And no later one, when that press was not one that takes things.
    engine.undo();
    engine.set_tool(DrawTool::Hand);
    engine.press_scene("one");
    engine.begin_pointer(700.0, 500.0, false, false);
    engine.end_pointer();
    engine.set_tool(DrawTool::Select);
    assert_eq!(drag(&mut engine), ["drawing"]);
}

/// What is in the small picture of a scene.
fn pictured(engine: &DrawEngine, id: &str) -> Vec<String> {
    let scope = engine.scene_picture(id, 320.0).expect("a scene");
    scope.elements.iter().map(|each| each.id.clone()).collect()
}

#[test]
fn the_small_picture_of_a_scene_has_no_other_scene_that_lies_over_it() {
    let inside = |id: &str, x: f64, frame: Option<&str>| {
        let mut drawing = box_at(x, 50.0, 40.0, 40.0);
        drawing.id = id.to_owned();
        drawing.frame_id = frame.map(str::to_owned);
        drawing
    };
    let mut nested = scene_at("nested", 200.0, 20.0, 100.0, 100.0);
    nested.frame_id = Some("one".to_owned());
    let engine = board(vec![
        scene_at("one", 0.0, 0.0, 400.0, 200.0),
        inside("its own", 50.0, Some("one")),
        nested,
        inside("in the one in it", 220.0, Some("nested")),
        inside("over it, in no scene", 120.0, None),
        inside("far from it", 900.0, None),
        scene_at("neighbour", 40.0, 40.0, 400.0, 200.0),
        inside("the neighbour's", 90.0, Some("neighbour")),
    ]);
    assert_eq!(
        pictured(&engine, "one"),
        ["its own", "in the one in it", "over it, in no scene"]
    );
    let frame = engine.scene_picture("one", 320.0).expect("a scene").frame;
    assert_eq!((frame.pixel_width(), frame.pixel_height()), (320, 160));
    assert!(!frame.frame_labels, "nor a neighbour's name");
    assert!(engine.scene_picture("its own", 320.0).is_none());
}

#[test]
fn the_small_picture_is_another_when_the_scene_is_and_not_for_the_rest_of_the_board() {
    let inside = |id: &str, x: f64, frame: &str| {
        let mut drawing = box_at(x, 50.0, 40.0, 40.0);
        drawing.id = id.to_owned();
        drawing.frame_id = Some(frame.to_owned());
        drawing
    };
    let mut engine = board(vec![
        scene_at("one", 0.0, 0.0, 400.0, 200.0),
        inside("a", 50.0, "one"),
        scene_at("two", 500.0, 0.0, 400.0, 200.0),
        inside("b", 550.0, "two"),
    ]);
    let stamp = |engine: &DrawEngine| {
        let scope = engine.scene_picture("one", 320.0).expect("a scene");
        engine.scene_picture_stamp(&scope)
    };
    let first = stamp(&engine);
    engine.set_scene_note("one", "Why is the sea blue?", 5);
    engine.pan_by(30.0, 10.0);
    engine.select(vec!["b".to_owned()]);
    engine.delete_selection();
    assert_eq!(stamp(&engine), first);
    engine.select(vec!["a".to_owned()]);
    engine.nudge_selection(5.0, 0.0);
    let moved = stamp(&engine);
    assert_ne!(moved, first);
    let mut theme = engine.theme().clone();
    theme.background = "#123456".to_owned();
    engine.set_theme(theme);
    assert_ne!(stamp(&engine), moved, "another paper");
}

#[test]
fn the_small_picture_is_the_board_s_and_not_a_file_s() {
    let mut drawing = box_at(50.0, 50.0, 40.0, 40.0);
    drawing.id = "a".to_owned();
    drawing.frame_id = Some("one".to_owned());
    let mut engine = board(vec![scene_at("one", 0.0, 0.0, 400.0, 200.0), drawing]);
    engine.select(vec!["a".to_owned()]);
    let scope = engine.scene_picture("one", 320.0).expect("a scene");
    let small = engine.scene_picture_view(&scope);
    // So the lines nobody can see are left out of it, as they are on the board beside it.
    assert_eq!(small.painted_for, engine.paint_view().painted_for);
    assert_eq!(small.painted_for, PaintedFor::Board);
    assert_eq!(small.theme.background, engine.theme().background);
    assert!(small.selected.is_empty(), "and none of the board's marks");
    let file = engine.export_view_of(&scope.frame, &scope.elements);
    assert_eq!(file.painted_for, PaintedFor::File, "a PNG of it is a file");
}

/// How large scene `id` is on the screen once the view has gone to it to write.
fn written_on(engine: &mut DrawEngine, id: &str) -> SceneBox {
    engine.set_reduced_motion(true);
    assert!(engine.zoom_to_write_on(id, 320.0, 240.0));
    box_of(engine, id)
}

#[test]
fn a_scene_too_small_to_write_on_is_come_close_to_and_no_closer_than_it_takes() {
    for (width, height) in [(60.0, 100.0), (80.0, 120.0), (200.0, 130.0), (40.0, 2000.0)] {
        let mut engine = board(vec![scene_at("one", 5000.0, 700.0, width, height)]);
        let place = written_on(&mut engine, "one");
        assert!(place.clear, "{width} by {height}: {place:?}");
        let (wide, high) = (place.sheet.width, place.sheet.height);
        assert!(
            wide >= 319.9 && high >= 239.9,
            "{width} by {height}: {place:?}"
        );
        assert!(place.width < 320.1 || place.height < 240.1, "{place:?}");
    }
}

#[test]
fn a_scene_with_room_enough_is_shown_whole_as_any_other_visit_shows_it() {
    for (width, height) in [(400.0, 300.0), (6000.0, 5000.0)] {
        let mut engine = board(vec![scene_at("one", 5000.0, 700.0, width, height)]);
        written_on(&mut engine, "one");
        let written = engine.camera_target();
        engine.zoom_to_fit_scene("one");
        assert_eq!(engine.camera_target(), written);
    }
}

#[test]
fn in_a_window_with_less_room_than_that_it_takes_the_room_there_is() {
    let mut engine = board(vec![scene_at("one", 0.0, 0.0, 60.0, 100.0)]);
    engine.set_viewport(300.0, 200.0, 1.0);
    let place = written_on(&mut engine, "one");
    assert!(place.clear, "{place:?}");
    assert!((251.9..300.1).contains(&place.width), "{place:?}");
    assert!(!engine.zoom_to_write_on("nobody", 320.0, 240.0));
}

#[test]
fn asked_again_on_the_way_it_goes_on_and_does_not_begin_again() {
    let mut engine = board(vec![scene_at("one", 0.0, 0.0, 60.0, 100.0)]);
    engine.set_now(0.0);
    engine.zoom_to_write_on("one", 320.0, 240.0);
    for step in 1..=200 {
        engine.set_now(f64::from(step) * 10.0);
        engine.zoom_to_write_on("one", 320.0, 240.0);
        if box_of(&engine, "one").width > 319.9 {
            assert!(step < 40, "there in the time of one move: {step}");
            return;
        }
    }
    panic!("it never gets there");
}

/// `line` in scene `id`.
fn of_scene(mut line: DrawElement, id: &str) -> DrawElement {
    line.frame_id = Some(id.to_owned());
    line
}

#[test]
fn what_a_scene_cuts_off_far_from_a_button_is_not_traced_for_it() {
    let uprights = (0..20).map(|i| {
        let x = 20.0 + f64::from(i) * 10.0;
        of_scene(upright(&format!("line {i}"), x), "one")
    });
    let scenes = [
        scene_at("one", 0.0, 200.0, 300.0, 300.0),
        scene_at("two", 600.0, 200.0, 300.0, 300.0),
    ];
    let engine = board(scenes.into_iter().chain(uprights).collect());
    let before = paths_walked();
    assert!(drawn_beside(&engine).is_empty());
    assert_eq!(paths_walked() - before, 0);
}

#[test]
fn what_is_in_sight_of_a_button_but_nowhere_near_it_is_not_traced() {
    let uprights = (0..20).map(|i| {
        let x = 20.0 + f64::from(i) * 10.0;
        of_scene(upright(&format!("line {i}"), x), "big")
    });
    let scenes = [
        scene_at("big", 0.0, 100.0, 900.0, 600.0),
        scene_at("two", 600.0, 300.0, 200.0, 200.0),
    ];
    let engine = board(scenes.into_iter().chain(uprights).collect());
    let before = paths_walked();
    assert!(drawn_beside(&engine).is_empty());
    assert_eq!(paths_walked() - before, 0);
}

/// As a peer is drawing them: a preview is not the scene's, so it keeps no box of its own and
/// each measuring of it counts.
#[test]
fn a_drawing_on_the_board_is_measured_once_for_all_the_buttons() {
    let scenes = (0..10).map(|i| {
        let x = f64::from(i) * 90.0;
        scene_at(&format!("scene {i}"), x, 400.0, 80.0, 80.0)
    });
    let uprights: Vec<_> = (0..5)
        .map(|i| upright(&format!("line {i}"), 20.0 + f64::from(i) * 10.0))
        .collect();
    let mut engine = board(scenes.chain(uprights.clone()).collect());
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: Vec::new(),
        preview: uprights,
    }]);
    let before = point_boxes_worked_out();
    assert!(drawn_beside(&engine).is_empty());
    assert_eq!(point_boxes_worked_out() - before, 5);
}

#[test]
fn a_scene_is_numbered_within_its_video_and_says_which() {
    let mut frames = ["a", "b", "c"].map(|id| scene_at(id, 0.0, 0.0, 100.0, 100.0));
    frames[2].film = Some("Deck".into());
    let scene = box_of(&board(frames.to_vec()), "c");
    assert_eq!(scene.step, 1);
    assert_eq!(scene.film.as_deref(), Some("Deck"));
}

#[test]
fn a_scene_in_no_video_says_nothing_of_one() {
    let scene = box_of(&board(vec![scene_at("a", 0.0, 0.0, 100.0, 100.0)]), "a");
    assert!(serde_json::json!(scene).get("film").is_none());
}
