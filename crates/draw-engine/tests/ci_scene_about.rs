//! What a scene shows, in the maker's own words: the second part of the back of its card
//! (`docs/reference/flip.md` of the web app).
//!
//! It is kept as the frame's `text`, a key every element has had from the start, and **not**
//! under `scene`: a build from before it strips a key it does not know and saves the scene
//! without it. The first two tests call nothing newer than that, so they hold for such a
//! build too: they were run on engine `5a595ac`, before there was anything here to write it.

mod common;
use common::*;
use draw_engine::*;

const SHOWS: &str = "The girl points at the waves.\nDraw the boat small.";

fn scene_with(text: Option<&str>) -> DrawElement {
    let mut frame = frame_at_origin(400.0);
    frame.id = "one".to_owned();
    frame.text = text.map(str::to_owned);
    frame
}

fn board(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = DrawEngine::new();
    engine.set_viewport(1000.0, 800.0, 1.0);
    engine.set_scene(Scene::new(elements));
    engine
}

fn text_of(engine: &DrawEngine) -> Option<String> {
    let scene = engine.get_scene();
    scene
        .into_iter()
        .find(|element| element.id == "one")
        .expect("the scene is there")
        .text
}

#[test]
fn a_frame_s_text_goes_through_every_edit_of_the_frame() {
    let json = serde_json::to_string(&scene_with(Some(SHOWS))).expect("written");
    let read: DrawElement = serde_json::from_str(&json).expect("read");
    let mut engine = board(vec![read]);
    engine.set_scene_note("one", "Why is the sea blue?", 5);
    engine.select(vec!["one".to_owned()]);
    engine.set_tool(DrawTool::Select);
    engine.begin_pointer(0.0, 200.0, false, false);
    engine.move_pointer(60.0, 240.0, false, false);
    engine.end_pointer();
    assert_eq!(text_of(&engine).as_deref(), Some(SHOWS));
}

#[test]
fn a_frame_s_text_is_in_no_picture() {
    let picture = |text| {
        board(vec![scene_with(text)])
            .export_scene_svg("one", &ExportOptions::default())
            .expect("a picture")
    };
    assert_eq!(picture(Some(SHOWS)), picture(None));
}

#[test]
fn what_a_scene_shows_is_written_in_one_step_and_changes_nothing_else_of_it() {
    let mut engine = board(vec![scene_with(None)]);
    engine.set_scene_note("one", "Why is the sea blue?", 5);
    let before = engine.get_scene().remove(0);
    assert!(engine.set_scene_about("one", &format!("  {SHOWS} \n")));
    assert_eq!(text_of(&engine).as_deref(), Some(SHOWS));
    let after = engine.get_scene().remove(0);
    assert_eq!((after.scene, after.name), (before.scene, before.name));

    assert!(!engine.set_scene_about("one", SHOWS), "the same words");
    engine.undo();
    assert_eq!(text_of(&engine), None);
    engine.redo();
    assert!(engine.set_scene_about("one", " "), "taken away");
    assert_eq!(text_of(&engine), None);
    assert!(!engine.set_scene_about("nobody", SHOWS));
}

#[test]
fn nobody_writes_what_a_scene_shows_while_somebody_else_holds_it() {
    let mut engine = board(vec![scene_with(None)]);
    engine.set_peers(vec![Peer {
        id: "bea".to_owned(),
        name: "Bea".to_owned(),
        color: "#f00".to_owned(),
        holds: vec!["one".to_owned()],
        preview: vec![],
    }]);
    assert!(!engine.set_scene_about("one", SHOWS));
    assert_eq!(text_of(&engine), None);
}

#[test]
fn a_scene_kept_in_the_library_keeps_what_it_shows() {
    let mut engine = board(vec![scene_with(Some(SHOWS))]);
    engine.select(vec!["one".to_owned()]);
    let Some(SelectionItem::Item(item)) = engine.selection_item() else {
        panic!("a scene is an item");
    };
    let mut other = board(vec![]);
    assert!(other.insert_items(&[&item], (900.0, 700.0)));
    let put_in = other.get_scene().remove(0);
    assert_eq!(put_in.text.as_deref(), Some(SHOWS));

    // The board its picture is painted from is one like any other.
    let pictured = DrawEngine::item_board(&item).expect("it reads");
    assert_eq!(pictured.scene_boxes().len(), 1);
    let no_scene = serde_json::json!({
        "type": "osidraw", "version": 1, "elements": [box_at(5000.0, 5000.0, 40.0, 20.0)],
    });
    let plain = DrawEngine::item_board(&no_scene.to_string()).expect("it reads");
    assert!(plain.scene_boxes().is_empty());
    assert!(plain.scenes_drawn_beside(6.0, 24.0).is_empty());
}
