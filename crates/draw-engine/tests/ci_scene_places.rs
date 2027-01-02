//! Where a scene plays, said by a program that has read the board: scenes added with their
//! steps (`insert_scenes`), and a scene given a place by id (`edit_elements`).

mod common;
use common::*;
use draw_engine::scene::playback::scene_order;
use draw_engine::*;

fn frame(name: &str, step: Option<u32>) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 160.0,
            height: 90.0,
        },
    );
    frame.id = name.to_owned();
    frame.name = Some(name.to_owned());
    frame.path_step = step;
    frame
}

fn add(engine: &mut DrawEngine, frames: &[DrawElement]) {
    assert!(engine.insert_scenes(&scene_to_json(frames), Some((0.0, 0.0))));
}

/// The names of the scenes in the order they play.
fn order(engine: &DrawEngine) -> Vec<String> {
    let scene = engine.get_scene();
    scene_order(scene.iter())
        .into_iter()
        .map(|id| {
            let frame = scene.iter().find(|el| el.id == id).expect("a frame");
            frame.name.clone().expect("a name")
        })
        .collect()
}

fn named<'a>(scene: &'a [DrawElement], name: &str) -> &'a DrawElement {
    scene
        .iter()
        .find(|el| !el.is_deleted && el.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no scene {name}"))
}

fn step(engine: &DrawEngine, name: &str) -> Option<u32> {
    named(&engine.get_scene(), name).path_step
}

#[test]
fn scenes_added_one_by_one_in_any_order_play_by_their_steps() {
    let mut engine = DrawEngine::new();
    // 7 shares no factor with 40: every step from 1 to 40 once, well shuffled.
    for turn in 0..40_u32 {
        let at = turn * 7 % 40 + 1;
        add(&mut engine, &[frame(&format!("s{at}"), Some(at))]);
        assert_eq!(step(&engine, &format!("s{at}")), Some(at));
    }
    let want: Vec<String> = (1..=40).map(|at| format!("s{at}")).collect();
    assert_eq!(order(&engine), want);
}

#[test]
fn a_scene_taken_off_and_added_again_has_its_place_back_and_nothing_else_moves() {
    let mut engine = DrawEngine::new();
    for at in 1..=40 {
        add(&mut engine, &[frame(&format!("s{at}"), Some(at))]);
    }
    let twelfth = named(&engine.get_scene(), "s12").id.clone();
    engine.select(vec![twelfth]);
    engine.delete_selection();
    engine.drain_events();

    add(&mut engine, &[frame("new", Some(12))]);
    assert_eq!(order(&engine)[11], "new");
    let delta = engine.drain_events().scene_delta.expect("a change");
    let written: Vec<_> = delta
        .updated
        .iter()
        .filter_map(|el| el.name.as_deref())
        .collect();
    assert_eq!(written, ["new"], "no other scene is written");
}

#[test]
fn a_step_that_is_taken_is_given_up_and_only_the_run_behind_it_moves_on() {
    let mut engine = DrawEngine::new();
    let board = [("a", 1), ("b", 2), ("c", 3), ("d", 7)];
    add(&mut engine, &board.map(|(name, at)| frame(name, Some(at))));
    add(&mut engine, &[frame("new", Some(2))]);
    assert_eq!(order(&engine), ["a", "new", "b", "c", "d"]);
    let steps = ["a", "new", "b", "c", "d"].map(|name| step(&engine, name));
    assert_eq!(steps, [1, 2, 3, 4, 7].map(Some), "d was not in the way");

    engine.undo();
    assert_eq!(order(&engine), ["a", "b", "c", "d"]);
    assert_eq!(
        ["a", "b", "c", "d"].map(|name| step(&engine, name)),
        [1, 2, 3, 7].map(Some),
        "one undo puts every step back"
    );
}

#[test]
fn scenes_added_together_keep_their_own_order() {
    let mut engine = DrawEngine::new();
    add(&mut engine, &[frame("a", Some(1)), frame("b", Some(2))]);
    // Two of one step, and the later step written first.
    add(
        &mut engine,
        &[
            frame("z", Some(2)),
            frame("x", Some(1)),
            frame("y", Some(1)),
        ],
    );
    assert_eq!(order(&engine), ["x", "y", "z", "a", "b"]);
    assert_eq!(
        ["x", "y", "z", "a", "b"].map(|name| step(&engine, name)),
        [1, 2, 3, 4, 5].map(Some),
        "no two are left at one step"
    );
}

#[test]
fn a_scene_that_says_no_step_plays_after_those_that_do_as_it_always_has() {
    let mut engine = DrawEngine::new();
    add(
        &mut engine,
        &[frame("loose", None), frame("first", Some(4))],
    );
    add(&mut engine, &[frame("last", None)]);
    assert_eq!(order(&engine), ["first", "loose", "last"]);
    assert_eq!(step(&engine, "loose"), None);
}

#[test]
fn a_step_past_the_most_a_document_holds_is_never_written() {
    let mut engine = DrawEngine::new();
    let most = draw_engine::scene::playback::MAX_PATH_STEP;
    add(&mut engine, &[frame("a", Some(3)), frame("b", Some(most))]);
    add(&mut engine, &[frame("new", Some(most))]);
    assert_eq!(order(&engine), ["a", "new", "b"]);
    for name in ["a", "new", "b"] {
        assert!(step(&engine, name) <= Some(most), "{name} could be saved");
    }
}

#[test]
fn a_paste_still_starts_off_the_path() {
    let mut engine = DrawEngine::new();
    let json = scene_to_json(&[frame("a", Some(3))]);
    assert!(engine.paste_json(Some(&json), Some((0.0, 0.0))));
    assert_eq!(step(&engine, "a"), None);
    assert!(engine.insert_json(&json, Some((0.0, 0.0))));
    assert!(engine.get_scene().iter().all(|el| el.path_step.is_none()));
}

/// The Scenes list's move (`presentation.ts` › `moveStop`), through the call it makes.
fn move_in_the_list(engine: &mut DrawEngine, from: usize, to: usize) {
    let scene = engine.get_scene();
    let mut ids: Vec<String> = scene_order(scene.iter())
        .into_iter()
        .map(str::to_owned)
        .collect();
    let moved = ids.remove(from);
    ids.insert(to, moved);
    engine.set_presentation_path(&ids);
}

#[test]
fn a_place_given_by_id_is_the_move_the_scenes_list_makes_in_one_step() {
    let frames = ["a", "b", "c", "d", "e"].map(|name| frame(name, None));
    let mut by_hand = engine_with_scene(frames.to_vec());
    let mut by_id = engine_with_scene(frames.to_vec());

    // The fourth to the second place, then the first to the last.
    move_in_the_list(&mut by_hand, 3, 1);
    move_in_the_list(&mut by_hand, 0, 4);
    let done = by_id
        .edit_elements(
            r#"{"edits":[{"id":"d","scene":{"place":2}},{"id":"a","scene":{"place":5}}]}"#,
        )
        .expect("nothing is in hand");
    assert_eq!(done.edited, ["d", "a"]);
    assert_eq!(order(&by_id), ["d", "b", "c", "e", "a"]);
    let steps = |engine: &DrawEngine| ["a", "b", "c", "d", "e"].map(|name| step(engine, name));
    assert_eq!(steps(&by_id), steps(&by_hand));

    by_id.undo();
    assert_eq!(order(&by_id), ["a", "b", "c", "d", "e"], "one undo");
}

#[test]
fn a_scene_given_the_place_it_has_is_not_written() {
    let frames = ["a", "b"].map(|name| frame(name, None));
    let mut engine = engine_with_scene(frames.to_vec());
    let before = engine.export_json();
    engine.edit_elements(r#"{"edits":[{"id":"b","scene":{"place":2}}]}"#);
    assert_eq!(engine.export_json(), before);
    assert_eq!(step(&engine, "b"), None, "a board nobody ordered stays one");
}

#[test]
fn a_step_on_what_is_not_a_scene_is_not_kept_and_takes_no_scenes_place() {
    let mut engine = DrawEngine::new();
    let mut card = create_element_default(
        DrawElementType::Rectangle,
        Geometry {
            x: 20.0,
            y: 20.0,
            width: 40.0,
            height: 30.0,
        },
    );
    card.id = "card".to_owned();
    card.path_step = Some(1);
    add(&mut engine, &[card, frame("a", Some(1))]);
    let scene = engine.get_scene();
    let cards: Vec<&DrawElement> = scene
        .iter()
        .filter(|el| el.kind == DrawElementType::Rectangle)
        .collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].path_step, None, "only a scene plays somewhere");
    assert_eq!(step(&engine, "a"), Some(1), "and nothing moved it on");
}

#[test]
fn a_place_past_either_end_is_that_end() {
    let frames = ["a", "b", "c"].map(|name| frame(name, None));
    let mut engine = engine_with_scene(frames.to_vec());
    engine
        .edit_elements(r#"{"edits":[{"id":"a","scene":{"place":9}}]}"#)
        .expect("nothing is in hand");
    assert_eq!(order(&engine), ["b", "c", "a"], "past the last is last");
    engine
        .edit_elements(r#"{"edits":[{"id":"c","scene":{"place":0}}]}"#)
        .expect("nothing is in hand");
    assert_eq!(order(&engine), ["c", "b", "a"], "before the first is first");
}

#[test]
fn steps_at_the_end_of_what_a_number_holds_keep_their_order() {
    // One before the largest a step's number can say: the third of them would need a step
    // that number cannot hold.
    let far = u32::MAX - 1;
    let mut engine = DrawEngine::new();
    add(
        &mut engine,
        &["a", "b", "c"].map(|name| frame(name, Some(far))),
    );
    assert_eq!(order(&engine), ["a", "b", "c"]);
    assert_eq!(
        ["a", "b", "c"].map(|name| step(&engine, name)),
        [Some(0), Some(1), Some(2)],
        "numbered anew, in the order they came"
    );
}

#[test]
fn a_step_taken_at_the_end_of_what_a_number_holds_still_moves_the_other_on() {
    let mut engine = engine_with_scene(vec![frame("there", Some(u32::MAX))]);
    add(&mut engine, &[frame("new", Some(u32::MAX))]);
    assert_eq!(order(&engine), ["new", "there"]);
    assert_eq!(step(&engine, "new"), Some(0));
    assert_eq!(step(&engine, "there"), Some(1));
}

#[test]
fn a_place_counts_within_the_scene_s_own_video() {
    let mut frames = ["a1", "b1", "a2", "b2"].map(|id| frame(id, Some(0)));
    for (i, f) in frames.iter_mut().enumerate() {
        f.path_step = Some(i as u32);
        f.film = Some(f.id[..1].into());
    }
    let mut engine = engine_with_scene(frames.to_vec());
    engine
        .edit_elements(r#"{"edits":[{"id":"b2","scene":{"place":1}}]}"#)
        .unwrap();
    assert_eq!(step(&engine, "b2"), Some(0));
    assert_eq!(step(&engine, "b1"), Some(1));
    for f in [frames[0].clone(), frames[2].clone()] {
        assert_eq!(named(&engine.get_scene(), &f.id), &f);
    }
}

#[test]
fn a_step_kept_through_an_insert_moves_on_only_scenes_of_its_own_video() {
    let plain: Vec<_> = (0..6).map(|i| frame(&i.to_string(), Some(i))).collect();
    let mut engine = engine_with_scene(plain.clone());
    let deck: Vec<_> = (0..6)
        .map(|i| {
            let mut f = frame(&format!("slide{i}"), Some(i));
            f.film = Some("Deck".into());
            f
        })
        .collect();
    add(&mut engine, &deck);
    for f in plain {
        assert_eq!(named(&engine.get_scene(), &f.id), &f);
    }
    for f in deck {
        assert_eq!(step(&engine, &f.id), f.path_step);
    }
}
