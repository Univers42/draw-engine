//! A board with no tracing picture on it is the board it was: read, written, exported and
//! played byte for byte as before there was such a thing (`engine/underlay.rs`).
//!
//! `fixtures/board-as-it-was.json` holds one of each kind of thing, a picture made faint and
//! locked by hand among them, and `*.svg` what the engine of 2026-12-30 (`47daf3d`) wrote of
//! it: the SVG, and the SVG that draws its scene, which is the timeline too.
//! `UPDATE_FIXTURES=1` writes them again — from an engine whose answer is the right one.

use draw_engine::*;

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn same(name: &str, now: &str) {
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(fixture(name), now).expect("written");
    }
    let was = std::fs::read_to_string(fixture(name)).expect("the fixture is there");
    assert!(was == now, "{name} is not what it was");
}

#[test]
fn it_is_read_written_exported_and_played_as_it_was() {
    let json = std::fs::read_to_string(fixture("board-as-it-was.json")).expect("the board");
    let elements = elements_from_json(&json).expect("a board");
    let mut engine = DrawEngine::new();
    engine.set_viewport(900.0, 600.0, 1.0);
    engine.set_scene(Scene::new(elements.clone()));
    let written = engine.export_json();
    assert!(written.trim() == json.trim(), "written as it was read");

    let options = ExportOptions::default();
    let whole = engine.export_scope(false, &options);
    same(
        "board-as-it-was.svg",
        &engine.export_svg_of(&whole, &options).expect("a drawing"),
    );
    same(
        "board-as-it-was.scene.svg",
        &engine.export_scene_svg("scene", &options).expect("a scene"),
    );

    // On the screen: everything, in its order, at rest and part-way through.
    let ids = |engine: &DrawEngine| -> Vec<String> {
        let view = engine.paint_view();
        view.elements.iter().map(|el| el.id.clone()).collect()
    };
    let all: Vec<String> = elements.iter().map(|el| el.id.clone()).collect();
    assert_eq!(ids(&engine), all);
    engine.set_playback("scene", 300.0);
    assert_eq!(ids(&engine), all);
}
