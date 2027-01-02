mod common;
use common::*;
use draw_engine::scene::playback::film_order;
use draw_engine::*;

fn frame(id: &str, film: Option<&str>, step: Option<u32>) -> DrawElement {
    let mut frame = frame_at_origin(100.0);
    frame.id = id.into();
    frame.film = film.map(str::to_owned);
    frame.path_step = step;
    frame
}

#[test]
fn a_scene_keeps_the_name_of_its_video_as_one_clean_line() {
    for (raw, expected) in [
        (
            serde_json::json!("  Intro\n deck "),
            Some("Intro deck".to_owned()),
        ),
        (serde_json::json!(""), None),
        (serde_json::json!(7), None),
        (serde_json::json!("😀".repeat(80)), Some("😀".repeat(32))),
    ] {
        let mut wire = serde_json::json!(frame("a", None, None));
        wire["film"] = raw;
        let json = serde_json::json!({"type":"osidraw","version":1,"elements":[wire]}).to_string();
        let mut engine = DrawEngine::new();
        assert!(engine.apply_remote_patch(&json));
        let saved = scene_to_json(&engine.get_scene());
        let frames = elements_from_json(&saved).unwrap();
        assert_eq!(frames[0].film, expected);
    }
}

#[test]
fn a_board_with_no_name_is_written_as_it_was() {
    let old = include_str!("fixtures/board-as-it-was.json");
    assert_eq!(scene_to_json(&elements_from_json(old).unwrap()), old);
}

#[test]
fn a_video_s_order_is_the_board_s_with_the_other_scenes_left_out() {
    let frames = [
        frame("a", Some("A"), None),
        frame("b", None, Some(1)),
        frame("c", Some("A"), Some(2)),
    ];
    assert_eq!(film_order(frames.iter(), Some("A")), ["c", "a"]);
}

#[test]
fn while_a_scene_plays_the_scenes_of_other_videos_are_blank_wherever_they_are_on_the_path() {
    let mut child = box_at(0.0, 0.0, 20.0, 20.0);
    child.id = "child".into();
    child.frame_id = Some("b".into());
    let mut engine = engine_with_scene(vec![
        frame("a", Some("A"), Some(0)),
        frame("b", Some("B"), Some(1)),
        frame("c", Some("A"), Some(2)),
        child,
    ]);
    engine.set_playback_at("c", 100.0, None);
    for id in ["child", "a", "b", "c"] {
        assert_eq!(engine.playback_reveal()[id].progress, 0.0);
    }
}

fn part(ids: &[&str], film: Option<&str>) -> FilmPart {
    FilmPart {
        ids: ids.iter().map(|id| (*id).into()).collect(),
        film: film.map(str::to_owned),
    }
}

fn order(engine: &DrawEngine, film: Option<&str>) -> Vec<String> {
    film_order(engine.get_scene().iter(), film)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn scenes_are_put_in_a_video_as_one_step_and_no_name_takes_them_out() {
    let mut engine = engine_with_scene(vec![frame("a", None, None), frame("b", None, None)]);
    assert_eq!(
        engine.put_scenes_in_films(&[part(&["a", "b"], Some(" A "))]),
        2
    );
    assert_eq!(order(&engine, Some("A")), ["a", "b"]);
    assert_eq!(engine.put_scenes_in_films(&[part(&["a", "b"], None)]), 2);
    assert_eq!(order(&engine, None), ["a", "b"]);
    engine.undo();
    assert_eq!(order(&engine, Some("A")), ["a", "b"]);
    engine.undo();
    assert_eq!(order(&engine, None), ["a", "b"]);
}

#[test]
fn several_videos_are_made_in_one_step() {
    let mut engine = engine_with_scene(vec![frame("a", None, None), frame("b", None, None)]);
    assert_eq!(
        engine.put_scenes_in_films(&[part(&["a"], Some("A")), part(&["b"], Some("B"))]),
        2
    );
    assert_eq!(order(&engine, Some("A")), ["a"]);
    assert_eq!(order(&engine, Some("B")), ["b"]);
    engine.undo();
    assert_eq!(order(&engine, None), ["a", "b"]);
}

#[test]
fn a_scene_put_in_a_video_comes_last_in_it() {
    for step in [Some(9), None] {
        let mut engine =
            engine_with_scene(vec![frame("a", None, Some(0)), frame("b", Some("B"), step)]);
        engine.put_scenes_in_films(&[part(&["a"], Some("B"))]);
        assert_eq!(order(&engine, Some("B")), ["b", "a"]);
    }
}

#[test]
fn scenes_put_in_together_keep_their_order() {
    let mut engine = engine_with_scene(vec![
        frame("a", None, Some(4)),
        frame("b", None, Some(1)),
        frame("c", Some("C"), None),
    ]);
    engine.put_scenes_in_films(&[part(&["a", "b"], Some("C"))]);
    assert_eq!(order(&engine, Some("C")), ["c", "b", "a"]);
}

#[test]
fn a_family_given_a_new_name_keeps_its_steps() {
    let mut engine = engine_with_scene(vec![frame("a", None, Some(9)), frame("b", None, None)]);
    engine.rename_film(None, Some("Deck"));
    assert_eq!(order(&engine, Some("Deck")), ["a", "b"]);
    assert_eq!(engine.get_scene()[0].path_step, Some(9));
    assert_eq!(engine.get_scene()[1].path_step, None);
}

#[test]
fn a_locked_scene_and_one_a_peer_holds_change_video_with_the_rest() {
    let mut locked = frame("a", None, None);
    locked.locked = Some(true);
    let mut engine = engine_with_scene(vec![locked, frame("b", None, None)]);
    engine.set_peers(vec![Peer {
        id: "p".into(),
        name: "Peer".into(),
        color: "red".into(),
        holds: vec!["b".into()],
        preview: vec![],
    }]);
    assert_eq!(
        engine.put_scenes_in_films(&[part(&["a", "b"], Some("Deck"))]),
        2
    );
    assert_eq!(order(&engine, Some("Deck")), ["a", "b"]);
}

#[test]
fn a_rename_writes_every_scene_that_carries_the_name_as_one_step() {
    let mut engine = engine_with_scene(vec![
        frame("a", Some("A"), None),
        frame("b", Some("A"), None),
    ]);
    assert_eq!(engine.rename_film(Some("A"), Some("B")), 2);
    assert_eq!(order(&engine, Some("B")), ["a", "b"]);
    engine.undo();
    assert_eq!(order(&engine, Some("A")), ["a", "b"]);
}

#[test]
fn a_rename_onto_a_name_in_use_joins_the_two_and_the_newcomers_come_last() {
    let mut engine = engine_with_scene(vec![
        frame("a", Some("A"), Some(0)),
        frame("b", Some("B"), Some(2)),
    ]);
    engine.rename_film(Some("A"), Some("B"));
    assert_eq!(order(&engine, Some("B")), ["b", "a"]);
}

#[test]
fn a_rename_of_a_name_nobody_carries_writes_nothing() {
    let mut engine = engine_with_scene(vec![frame("a", None, None)]);
    engine.drain_events();
    assert_eq!(engine.rename_film(Some("A"), Some("B")), 0);
    assert!(engine.drain_events().scene_delta.is_none());
}

#[test]
fn a_duplicated_scene_stays_in_its_video_and_off_the_path() {
    let mut engine = engine_with_scene(vec![frame("a", Some("Deck"), Some(4))]);
    engine.select(vec!["a".into()]);
    engine.duplicate_selection(20.0, 20.0);
    let copy = engine
        .get_scene()
        .into_iter()
        .find(|f| f.id != "a")
        .unwrap();
    assert_eq!(copy.film.as_deref(), Some("Deck"));
    assert_eq!(copy.path_step, None);
}

#[test]
fn a_scene_inserted_with_a_name_keeps_it() {
    let mut engine = DrawEngine::new();
    assert!(engine.insert_json(&scene_to_json(&[frame("a", Some("Deck"), Some(4))]), None));
    let copy = &engine.get_scene()[0];
    assert_eq!(copy.film.as_deref(), Some("Deck"));
    assert_eq!(copy.path_step, None);
}
