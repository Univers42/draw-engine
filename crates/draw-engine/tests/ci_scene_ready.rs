//! What a scene needs before it can be shown whole: its pictures, decoded.
//!
//! No oracle — Excalidraw plays nothing. Decoding is the browser's and is not tested here;
//! **which** pictures a scene needs, which the scene after it will, and how many are
//! started at a time are arithmetic, and are (`scene/ready.rs`).

mod common;
use common::*;
use draw_engine::*;

fn frame(id: &str, step: u32, x: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y: 0.0,
            width: 960.0,
            height: 540.0,
        },
    );
    frame.id = id.into();
    frame.path_step = Some(step);
    frame
}

/// A picture `x` units from the left of the board, in the scene `of` when there is one.
fn picture(id: &str, of: Option<&str>, x: f64) -> DrawElement {
    let mut image = create_element_default(
        DrawElementType::Image,
        Geometry {
            x,
            y: 10.0,
            width: 200.0,
            height: 100.0,
        },
    );
    image.id = id.into();
    image.frame_id = of.map(str::to_owned);
    image.data_url = Some("data:image/png;base64,AAAA".into());
    image
}

fn ids(pictures: &[&DrawElement]) -> Vec<String> {
    pictures.iter().map(|one| one.id.clone()).collect()
}

/// Three scenes side by side, 1,200 apart, made out of order: the path says a, b, c.
fn film() -> Vec<DrawElement> {
    let mut gone = picture("a-gone", Some("a"), 300.0);
    gone.is_deleted = true;
    let mut empty = picture("a-empty", Some("a"), 320.0);
    empty.data_url = None;
    let mut shape = box_at(10.0, 10.0, 50.0, 50.0);
    shape.id = "a-shape".into();
    shape.frame_id = Some("a".into());
    vec![
        picture("c-1", Some("c"), 2410.0),
        frame("c", 2, 2400.0),
        picture("a-1", Some("a"), 10.0),
        picture("a-2", Some("a"), 400.0),
        gone,
        empty,
        shape,
        frame("a", 0, 0.0),
        picture("b-1", Some("b"), 1210.0),
        picture("b-2", Some("b"), 1500.0),
        frame("b", 1, 1200.0),
    ]
}

#[test]
fn a_scene_needs_its_own_pictures_and_nothing_else_of_it() {
    let engine = engine_with_scene(film());
    assert_eq!(
        ids(&engine.scene_pictures("a")),
        ["a-1", "a-2"],
        "in the order they were made; not the shape, not the deleted one, not the one with no picture"
    );
    assert_eq!(ids(&engine.scene_pictures("b")), ["b-1", "b-2"]);
    assert!(
        engine.scene_pictures("no-such-scene").is_empty(),
        "a scene that is not there waits for nothing"
    );
}

#[test]
fn the_scene_after_is_the_path_s_next_and_the_last_has_none() {
    let engine = engine_with_scene(film());
    assert_eq!(
        ids(&engine.next_scene_pictures("a")),
        ["b-1", "b-2"],
        "b follows a on the path, though c was made first"
    );
    assert_eq!(ids(&engine.next_scene_pictures("b")), ["c-1"]);
    assert!(engine.next_scene_pictures("c").is_empty());
    assert!(engine.next_scene_pictures("no-such-scene").is_empty());
}

#[test]
fn what_is_in_no_scene_and_lies_on_this_one_is_needed_too() {
    let mut elements = film();
    // On scene b's box, in no scene: always there, so there when b is shown.
    elements.push(picture("loose-on-b", None, 1600.0));
    // Nowhere near any of them.
    elements.push(picture("loose-far", None, 9000.0));
    let engine = engine_with_scene(elements);
    assert_eq!(
        ids(&engine.scene_pictures("b")),
        ["b-1", "b-2", "loose-on-b"]
    );
    assert_eq!(ids(&engine.scene_pictures("a")), ["a-1", "a-2"]);
}

#[test]
fn a_scene_laid_over_others_needs_the_earlier_ones_pictures_and_not_the_later_ones() {
    let mut elements = film();
    // An overview of all three, shown between b and c: a and b have been told and are
    // whole in it, c is still blank paper (`engine/playback.rs` › `set_playback_at`).
    let mut overview = frame("overview", 2, -100.0);
    overview.width = 3600.0;
    overview.height = 800.0;
    overview.y = -100.0;
    elements.push(overview);
    for element in &mut elements {
        if element.id == "c" {
            element.path_step = Some(3);
        }
    }
    let engine = engine_with_scene(elements);
    assert_eq!(
        ids(&engine.scene_pictures("overview")),
        ["a-1", "a-2", "b-1", "b-2"],
        "what was told before it, and nothing of the scene after it"
    );
}

#[test]
fn every_picture_on_the_board_is_what_a_picture_of_the_board_needs() {
    let engine = engine_with_scene(film());
    assert_eq!(
        ids(&engine.board_pictures()),
        ["c-1", "a-1", "a-2", "b-1", "b-2"]
    );
}

#[test]
fn pictures_are_started_a_few_at_a_time_in_order_and_never_twice() {
    let elements = film();
    let wanted: Vec<&DrawElement> = elements
        .iter()
        .filter(|one| is_image(one) && !one.is_deleted && one.data_url.is_some())
        .collect();
    let all = ids(&wanted);
    assert_eq!(all, ["c-1", "a-1", "a-2", "b-1", "b-2"]);

    // Nothing begun: the first three, and no more.
    let start = pictures_to_start(&wanted, |_| PictureState::Missing, 0, 3);
    assert_eq!(ids(&start), ["c-1", "a-1", "a-2"]);

    // Two of those still under way and one ready: one more may begin.
    let state = |one: &DrawElement| match one.id.as_str() {
        "c-1" => PictureState::Ready,
        "a-1" | "a-2" => PictureState::Loading,
        _ => PictureState::Missing,
    };
    assert_eq!(ids(&pictures_to_start(&wanted, state, 0, 3)), ["b-1"]);

    // Three under way: nothing more until one of them is done.
    let busy = |one: &DrawElement| match one.id.as_str() {
        "c-1" | "a-1" | "a-2" => PictureState::Loading,
        _ => PictureState::Missing,
    };
    assert!(pictures_to_start(&wanted, busy, 0, 3).is_empty());

    // All ready: nothing to do.
    assert!(pictures_to_start(&wanted, |_| PictureState::Ready, 0, 3).is_empty());
    assert_eq!(PICTURES_AT_ONCE, 3);
}

#[test]
fn the_scene_after_is_the_next_of_its_own_video() {
    let mut scenes = film();
    scenes
        .iter_mut()
        .find(|frame| frame.id == "b")
        .unwrap()
        .film = Some("Deck".into());
    assert_eq!(
        ids(&engine_with_scene(scenes).next_scene_pictures("a")),
        ["c-1"]
    );
}

#[test]
fn a_picture_in_another_video_s_scene_is_never_waited_for() {
    let mut other = frame("other", 0, 0.0);
    other.film = Some("Deck".into());
    let engine = engine_with_scene(vec![
        other,
        frame("one", 1, 0.0),
        picture("photo", Some("other"), 0.0),
    ]);
    assert!(engine.scene_pictures("one").is_empty());
}
