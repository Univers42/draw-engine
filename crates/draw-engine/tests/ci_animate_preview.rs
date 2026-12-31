//! What is picked is seen on the drawing, before it is kept (`engine/animate_preview.rs`):
//! the selection's own entrance or motion, at rest, with a draft in place of what it says.
//!
//! No oracle — Excalidraw has no animation. What these hold it to is the film: the preview
//! of an entrance is the entrance `set_playback` paints, and it writes nothing.

mod common;
use common::*;
use draw_engine::scene::draw_plan::{DrawOrder, DrawPlan};
use draw_engine::*;

const FRAME: &str = "scene";

const KINDS: [EnterKind; 12] = [
    EnterKind::Draw,
    EnterKind::Fade,
    EnterKind::Pop,
    EnterKind::None,
    EnterKind::Build,
    EnterKind::Drop,
    EnterKind::Slide,
    EnterKind::Grow,
    EnterKind::Scratch,
    EnterKind::Cut,
    EnterKind::Pieces,
    EnterKind::Wipe,
];

fn scene_frame() -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        },
    );
    frame.id = FRAME.into();
    frame
}

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
}

fn inside(element: DrawElement, id: &str) -> DrawElement {
    let mut element = named(element, id);
    element.frame_id = Some(FRAME.into());
    element
}

fn grouped(mut element: DrawElement) -> DrawElement {
    element.group_ids = vec!["g".into()];
    element
}

fn stroke(id: &str, y: f64) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 100.0,
            y,
            width: 300.0,
            height: 0.0,
        },
    );
    element.points = Some(vec![[0.0, 0.0], [150.0, 30.0], [300.0, 0.0]]);
    inside(element, id)
}

fn moving(mut element: DrawElement, motion: Motion) -> DrawElement {
    element.motion = Some(vec![motion]);
    element
}

/// Its entrance, `kind` in place of what it says.
fn entering_as(kind: EnterKind) -> Option<AnimationDraft> {
    Some(AnimationDraft {
        enter: Some(EntrancePatch {
            kind: Some(kind),
            ..EntrancePatch::default()
        }),
        ..AnimationDraft::default()
    })
}

/// Its one motion, `kind` in place of what it has.
fn moving_as(kind: Option<MotionKind>) -> Option<AnimationDraft> {
    Some(AnimationDraft {
        moves: Some(MotionDraft {
            index: Some(0),
            kind: Some(kind),
            ..MotionDraft::default()
        }),
        ..AnimationDraft::default()
    })
}

/// A box in a scene, chosen, between a stroke drawn before it and one after.
fn board() -> DrawEngine {
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        stroke("before", 100.0),
        inside(box_at(300.0, 200.0, 100.0, 80.0), "thing"),
        stroke("after", 400.0),
    ]);
    engine.select(vec!["thing".into()]);
    engine
}

#[test]
fn a_drafted_pop_is_half_way_in_at_half_its_time_and_nothing_else_moves() {
    let mut engine = board();
    let length = engine.preview_animation(entering_as(EnterKind::Pop), Some(0.0));
    assert_close(length, POP_MS);
    engine.preview_animation(entering_as(EnterKind::Pop), Some(length / 2.0));
    assert!(engine.previews_animation());
    let view = engine.paint_view();
    assert_eq!(view.reveal.len(), 1, "the selection and nobody else");
    assert_eq!(view.reveal["thing"].kind, EnterKind::Pop);
    assert_close(view.reveal["thing"].progress, 0.5);
    assert!(
        !engine.is_playing(),
        "a frame keeps its border and its name"
    );
    assert_eq!(engine.paint_view().frame_names.len(), 1);
    // Only the thing is painted again at each moment.
    assert!(engine.paint_view().live.contains("thing"));
    assert_eq!(engine.paint_view().live.len(), 1);
    // Arrived, and then put back.
    engine.preview_animation(entering_as(EnterKind::Pop), Some(length));
    assert!(engine.playback_reveal().is_empty());
    engine.preview_animation(None, None);
    assert!(!engine.previews_animation());
    assert!(engine.paint_view().live.is_empty());
}

#[test]
fn it_writes_nothing_and_an_undo_after_it_undoes_the_edit_before() {
    let mut engine = board();
    let says = |engine: &DrawEngine| {
        let thing = engine.get_scene().into_iter().find(|it| it.id == "thing");
        thing.and_then(|thing| thing.enter)
    };
    let untouched = engine.export_json();
    engine.set_entrance(Some(EnterKind::Fade), None, None);
    engine.drain_events();
    let kept = engine.export_json();
    assert_ne!(kept, untouched);
    for kind in KINDS {
        engine.preview_animation(entering_as(kind), Some(100.0));
        engine.preview_animation(moving_as(Some(MotionKind::Spin)), Some(500.0));
    }
    assert_eq!(engine.export_json(), kept, "not a byte of the board");
    let events = engine.drain_events();
    assert!(events.scene_delta.is_none() && events.scene_json.is_none());
    assert_eq!(
        says(&engine).and_then(|enter| enter.kind),
        Some(EnterKind::Fade)
    );
    engine.undo();
    assert!(!engine.previews_animation(), "an undo ends it");
    assert_eq!(says(&engine), None, "one step back is the edit");
}

/// The preview is the entrance the film plays, for every kind, at every speed, for one
/// thing, for a group, and in a scene that moves in steps.
#[test]
fn it_is_the_entrance_the_film_plays() {
    for step in [None, Some(3)] {
        for speed in [EnterSpeed::Slow, EnterSpeed::Normal, EnterSpeed::Fast] {
            for kind in KINDS {
                let entrance = Entrance {
                    kind: Some(kind),
                    speed: Some(speed),
                    ..Entrance::default()
                };
                let mut frame = scene_frame();
                frame.scene = Some(SceneTiming {
                    step,
                    ..SceneTiming::default()
                });
                let mut label = inside(text_at(310.0, 210.0, 60.0, 20.0), "label");
                label.text = Some("a word".into());
                label.container_id = Some("one".into());
                let parts = vec![
                    grouped(inside(box_at(300.0, 200.0, 100.0, 80.0), "one")),
                    label,
                    grouped(stroke("two", 260.0)),
                    grouped(stroke("three", 300.0)),
                ];
                // As the film has it, kept on the group's first member, from the start.
                let mut kept = parts.clone();
                kept[0].enter = Some(entrance.clone());
                let mut film = engine_with_scene(
                    [vec![frame.clone()], kept, vec![stroke("z", 500.0)]].concat(),
                );
                // And drafted, behind something that comes first.
                let mut board = engine_with_scene(
                    [
                        vec![frame, stroke("first", 40.0)],
                        parts,
                        vec![stroke("z", 500.0)],
                    ]
                    .concat(),
                );
                board.select(vec!["one".into(), "two".into(), "three".into()]);
                let draft = Some(AnimationDraft {
                    enter: Some(EntrancePatch {
                        kind: Some(kind),
                        speed: Some(speed),
                        ..EntrancePatch::default()
                    }),
                    ..AnimationDraft::default()
                });
                let length = board.preview_animation(draft, Some(0.0));
                let sudden = matches!(kind, EnterKind::None | EnterKind::Cut | EnterKind::Pieces);
                let blank = if sudden { PREVIEW_BLANK_MS } else { 0.0 };
                for tenth in 0..=10 {
                    let t = (length - blank) * f64::from(tenth) / 10.0;
                    film.set_playback(FRAME, t);
                    board.preview_animation(draft, Some(blank + t));
                    for id in ["one", "label", "two", "three"] {
                        assert_eq!(
                            board.playback_reveal().get(id),
                            film.playback_reveal().get(id),
                            "{kind:?} {speed:?} step {step:?}: {id} at {t}"
                        );
                    }
                    assert!(!board.playback_reveal().contains_key("first"));
                    assert!(!board.playback_reveal().contains_key("z"));
                }
                assert!(board.playback_reveal().is_empty(), "{kind:?} has arrived");
            }
        }
    }
}

#[test]
fn what_takes_no_time_has_a_moment_of_nothing_first() {
    let mut engine = board();
    for kind in [EnterKind::Cut, EnterKind::None] {
        let length = engine.preview_animation(entering_as(kind), Some(0.0));
        assert_close(length, PREVIEW_BLANK_MS);
        assert_close(engine.playback_reveal()["thing"].progress, 0.0);
        engine.preview_animation(entering_as(kind), Some(length));
        assert!(engine.playback_reveal().is_empty(), "and then it is there");
        // Still, it is there: half of nothing is nothing.
        engine.preview_animation(entering_as(kind), None);
        assert!(engine.playback_reveal().is_empty());
    }
}

#[test]
fn the_still_moment_of_an_entrance_is_half_way_in() {
    let mut engine = board();
    engine.preview_animation(entering_as(EnterKind::Slide), None);
    assert_close(engine.playback_reveal()["thing"].progress, 0.5);
}

/// Several things chosen: how they enter is what is asked, not when.
#[test]
fn all_that_is_selected_enters_together_in_a_scene_and_out_of_one() {
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        inside(box_at(300.0, 200.0, 100.0, 80.0), "a"),
        inside(box_at(500.0, 200.0, 100.0, 80.0), "b"),
        named(box_at(2000.0, 0.0, 100.0, 80.0), "loose"),
    ]);
    engine.select(vec!["a".into(), "b".into(), "loose".into()]);
    let length = engine.preview_animation(entering_as(EnterKind::Wipe), Some(0.0));
    assert_close(length, WIPE_MS);
    engine.preview_animation(entering_as(EnterKind::Wipe), Some(length / 4.0));
    for id in ["a", "b", "loose"] {
        assert_close(engine.playback_reveal()[id].progress, 0.25);
    }
    // What is uncovered has the box it is uncovered over, in a scene or not.
    let view = engine.paint_view();
    assert!(["a", "b", "loose"]
        .iter()
        .all(|id| view.scratch.contains_key(*id)));
}

#[test]
fn a_drafted_motion_moves_the_thing_and_what_is_pinned_to_it_and_eases_back_to_rest() {
    let mut hand = inside(box_at(420.0, 200.0, 20.0, 20.0), "hand");
    hand.joint = Some(Joint {
        to: Some("thing".into()),
        ..Joint::at(10.0, 10.0)
    });
    let mut thing = inside(box_at(300.0, 200.0, 100.0, 80.0), "thing");
    thing.joint = Some(Joint {
        to: Some("body".into()),
        ..Joint::at(50.0, 40.0)
    });
    let sway = Motion::new(MotionKind::Sway);
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        // What carries it, and something else: each with a motion of its own.
        moving(inside(box_at(280.0, 180.0, 400.0, 300.0), "body"), sway),
        thing,
        hand,
        moving(stroke("other", 400.0), sway),
    ]);
    engine.select(vec!["thing".into()]);
    let length = engine.preview_animation(moving_as(Some(MotionKind::Bob)), Some(0.0));
    assert_close(length, PREVIEW_MOVE_MS);
    assert!(engine.motions_now().is_empty(), "from rest");
    engine.preview_animation(moving_as(Some(MotionKind::Bob)), Some(1750.0));
    let now = engine.motions_now();
    let mut ids: Vec<&str> = now.keys().map(String::as_str).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["hand", "thing"], "and all else stands still");
    // The top of a bob, whole: the film's own, on a clock that reads the same.
    let alone = moving(
        box_at(300.0, 200.0, 100.0, 80.0),
        Motion::new(MotionKind::Bob),
    );
    let film = moved(&alone, None, 1750.0);
    assert_close(now["thing"].matrix[5], film.matrix[5]);
    assert!(now["thing"].matrix[5].abs() > 1.0);
    engine.preview_animation(moving_as(Some(MotionKind::Bob)), Some(length));
    assert!(
        engine.motions_now().is_empty(),
        "back at rest, not dropped there"
    );
}

/// Every motion, on a line it can bend and on a box: seen within the preview, and at its
/// furthest in the still moment. A tremble has nothing to do on a box, and says so.
#[test]
fn every_motion_is_seen_while_it_lasts() {
    for kind in MOTION_KINDS {
        for speed in [EnterSpeed::Slow, EnterSpeed::Normal, EnterSpeed::Fast] {
            for element in [
                stroke("thing", 200.0),
                inside(box_at(300.0, 200.0, 100.0, 80.0), "thing"),
            ] {
                let on_a_box = element.points.is_none();
                let mut engine = engine_with_scene(vec![scene_frame(), element]);
                engine.select(vec!["thing".into()]);
                let draft = Some(AnimationDraft {
                    moves: Some(MotionDraft {
                        index: Some(0),
                        kind: Some(Some(kind)),
                        speed: Some(speed),
                        ..MotionDraft::default()
                    }),
                    ..AnimationDraft::default()
                });
                let length = engine.preview_animation(draft, None);
                if kind == MotionKind::Boil && on_a_box {
                    assert_close(length, 0.0);
                    continue;
                }
                assert_close(length, PREVIEW_MOVE_MS);
                assert!(
                    !engine.motions_now().is_empty(),
                    "{kind:?} {speed:?}: a still moment"
                );
                let seen = (0..240)
                    .filter(|frame| {
                        engine.preview_animation(draft, Some(f64::from(*frame) * 1000.0 / 60.0));
                        !engine.motions_now().is_empty()
                    })
                    .count();
                assert!(
                    seen >= 4,
                    "{kind:?} {speed:?} on a box {on_a_box}: {seen} pictures"
                );
            }
        }
    }
}

#[test]
fn still_is_nothing_to_see_and_a_motion_that_waits_to_go_does_not_wait() {
    let walk = Motion {
        going: Some(true),
        ..Motion::new(MotionKind::Swing)
    };
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        moving(inside(box_at(300.0, 200.0, 40.0, 180.0), "thing"), walk),
    ]);
    engine.select(vec!["thing".into()]);
    assert_close(engine.preview_animation(moving_as(None), Some(0.0)), 0.0);
    engine.preview_animation(moving_as(None), Some(700.0));
    assert!(engine.motions_now().is_empty());
    // As it is: a leg that walks nowhere is shown walking.
    let as_it_is = Some(AnimationDraft {
        moves: Some(MotionDraft::default()),
        ..AnimationDraft::default()
    });
    assert_close(
        engine.preview_animation(as_it_is, Some(0.0)),
        PREVIEW_MOVE_MS,
    );
    engine.preview_animation(as_it_is, Some(700.0));
    assert!(engine.motions_now().contains_key("thing"));
}

/// A preset that says what it does once as well shows that too, and only when asked.
#[test]
fn an_act_is_shown_when_it_is_asked_for() {
    let mut arm = inside(box_at(300.0, 200.0, 40.0, 180.0), "thing");
    arm.acts = Some(vec![Act {
        turn: Some(-70.0),
        ..Act::new(0.0)
    }]);
    let mut engine = engine_with_scene(vec![scene_frame(), arm]);
    engine.select(vec!["thing".into()]);
    let asked = |acts| {
        Some(AnimationDraft {
            moves: Some(MotionDraft::default()),
            acts,
            ..AnimationDraft::default()
        })
    };
    assert_close(engine.preview_animation(asked(false), Some(2000.0)), 0.0);
    assert!(engine.motions_now().is_empty());
    assert_close(
        engine.preview_animation(asked(true), Some(2000.0)),
        PREVIEW_MOVE_MS,
    );
    assert!(engine.motions_now().contains_key("thing"));
}

#[test]
fn an_edit_another_selection_a_press_a_pose_and_a_show_each_end_it() {
    let mut engine = board();
    let on = |engine: &mut DrawEngine| {
        engine.preview_animation(entering_as(EnterKind::Drop), Some(100.0));
        assert!(engine.previews_animation() && !engine.playback_reveal().is_empty());
    };
    let off = |engine: &DrawEngine, why: &str| {
        assert!(!engine.previews_animation(), "{why}");
        assert!(engine.playback_reveal().is_empty(), "{why}: it is there");
    };
    on(&mut engine);
    engine.set_entrance(Some(EnterKind::Pop), None, None);
    off(&engine, "an edit");
    on(&mut engine);
    engine.select(vec!["before".into()]);
    off(&engine, "another selection");
    engine.select(vec!["thing".into()]);
    on(&mut engine);
    engine.begin_pointer(700.0, 500.0, false, false);
    off(&engine, "a press");
    engine.end_pointer();
    engine.select(vec!["thing".into()]);
    engine.add_act();
    on(&mut engine);
    engine.preview_act(Some(0), None);
    off(&engine, "a pose");
    on(&mut engine);
    assert_eq!(engine.previewed_act(), None, "and a preview ends the pose");
    engine.set_playback(FRAME, 0.0);
    assert!(!engine.previews_animation(), "a show");
    assert_eq!(
        engine.preview_animation(entering_as(EnterKind::Drop), Some(100.0)),
        0.0,
        "and none begins during one"
    );
    assert!(!engine.previews_animation());
}

/// A peer's change arrives in the middle: the next moment is of the board as it is now.
#[test]
fn a_peers_change_is_taken_in() {
    let mut engine = board();
    engine.preview_animation(entering_as(EnterKind::Pop), Some(100.0));
    let mut theirs = engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == "thing")
        .expect("the thing");
    theirs.version += 1;
    theirs.is_deleted = true;
    let patch = serde_json::json!({ "type": "osidraw", "version": 1, "elements": [theirs] });
    assert!(engine.apply_remote_patch(&patch.to_string()));
    let length = engine.preview_animation(entering_as(EnterKind::Pop), Some(100.0));
    assert_close(length, 0.0);
    assert!(engine.playback_reveal().is_empty());
}

/// The order a picture's lines are drawn in is read off the picture as it is painted.
#[test]
fn a_drafted_order_is_the_one_painted() {
    let mut picture = inside(box_at(300.0, 200.0, 100.0, 80.0), "thing");
    picture.kind = DrawElementType::Image;
    picture.draw_plan = Some(std::sync::Arc::new(DrawPlan::scribbled()));
    let mut engine = engine_with_scene(vec![scene_frame(), picture]);
    engine.select(vec!["thing".into()]);
    let draft = Some(AnimationDraft {
        enter: Some(EntrancePatch {
            order: Some(DrawOrder::Inward),
            ..EntrancePatch::default()
        }),
        ..AnimationDraft::default()
    });
    engine.preview_animation(draft, Some(300.0));
    let order = |engine: &DrawEngine| {
        let view = engine.paint_view();
        let shown = view.elements.iter().find(|one| one.id == "thing");
        shown.and_then(|one| one.enter.as_ref().and_then(|enter| enter.order))
    };
    assert_eq!(order(&engine), Some(DrawOrder::Inward));
    engine.preview_animation(None, None);
    assert_eq!(order(&engine), None);
}

/// A board using none of it paints as it did: nothing of a preview is left in the view.
#[test]
fn a_board_nobody_previews_on_is_painted_as_before() {
    let mut engine = board();
    let was = {
        let view = engine.paint_view();
        (
            view.reveal.len(),
            view.motion.len(),
            view.scratch.len(),
            view.showing,
        )
    };
    assert_eq!(was, (0, 0, 0, false));
    engine.preview_animation(entering_as(EnterKind::Scratch), Some(200.0));
    assert!(engine.paint_view().showing);
    engine.preview_animation(None, None);
    let view = engine.paint_view();
    assert_eq!(
        (
            view.reveal.len(),
            view.motion.len(),
            view.scratch.len(),
            view.showing
        ),
        was
    );
}

/// In a film a hand draws, one thing looked at goes at the hand's pace and round its shape
/// as a pen does, the choice being the film's and not its own scene's. And with no hand: it
/// is on nobody's drawing until a scene is played.
#[test]
fn one_thing_is_previewed_at_the_pace_of_the_hand_and_without_it() {
    let length = |pen: Option<DrawsWith>| {
        let mut other = scene_frame();
        other.id = "another".into();
        other.x = 2000.0;
        other.scene = pen.map(|pen| SceneTiming {
            pen: Some(pen),
            ..SceneTiming::default()
        });
        let shape = inside(box_at(100.0, 100.0, 400.0, 300.0), "shape");
        let mut engine = engine_with_scene(vec![scene_frame(), other, shape]);
        engine.set_viewport(1200.0, 720.0, 1.0);
        let film = {
            let cues = scene_cues(engine.get_scene().iter(), FRAME);
            cues[0].end - cues[0].start
        };
        engine.select(vec!["shape".into()]);
        let length = engine.preview_animation(entering_as(EnterKind::Draw), Some(100.0));
        assert!((length - film).abs() < 1e-9, "{pen:?}: {length} for {film}");
        assert!(engine.paint_view().hand.is_none(), "{pen:?}");
        let reveal = engine.playback_reveal()["shape"];
        assert_eq!(reveal.by_pen, pen.is_some());
        length
    };
    assert!(length(Some(DrawsWith::Right)) > length(None));
}

/// The still moment is chosen among fifty: of a whole board that has to be looked at once
/// and not fifty times, or a hover freezes the page (1.2 s for these, measured in the
/// browser before).
#[test]
fn the_still_moment_of_a_big_selection_costs_a_few_moments_and_not_fifty() {
    let mut elements = vec![scene_frame()];
    for index in 0..7_500 {
        let mut element = stroke(&format!("s{index}"), f64::from(index % 500));
        element.points = Some(
            (0..40)
                .map(|step| [f64::from(step) * 8.0, f64::from(step % 5)])
                .collect(),
        );
        elements.push(element);
    }
    let ids: Vec<String> = elements[1..].iter().map(|each| each.id.clone()).collect();
    let mut engine = engine_with_scene(elements);
    engine.select(ids.clone());
    let wave = moving_as(Some(MotionKind::Wave));
    engine.preview_animation(wave, Some(0.0));
    // The quickest of a few goes: what else the machine does is in the slow ones.
    let mut quickest = |t_ms: fn(u32) -> Option<f64>| {
        (1..=3)
            .map(|go| {
                let from = std::time::Instant::now();
                engine.preview_animation(wave, t_ms(go));
                from.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let one = quickest(|go| Some(1000.0 + f64::from(go) * 16.0));
    let still = quickest(|_| None);
    assert!(
        still < one * 10.0,
        "one moment takes {one:.3} s and the still one {still:.3} s"
    );
    let view = engine.paint_view();
    assert_eq!(
        view.motion.len(),
        ids.len(),
        "and it is shown of all of them"
    );
}

/// The sample a big selection's still moment is looked for on can be all of things the
/// motion does nothing to: it is looked for on the others then, and not given up.
#[test]
fn the_still_moment_is_found_when_the_first_things_looked_at_cannot_move() {
    let long = |id: &str, points: u32| {
        let mut element = stroke(id, 300.0);
        element.points = Some(
            (0..points)
                .map(|step| [f64::from(step) * 0.2, f64::from(step % 5)])
                .collect(),
        );
        element
    };
    let a_box = |id: &str| inside(box_at(300.0, 200.0, 100.0, 80.0), id);
    let shown = |cast: Vec<DrawElement>, draft: Option<AnimationDraft>, moves: &str| {
        let ids: Vec<String> = cast.iter().map(|each| each.id.clone()).collect();
        let mut elements = vec![scene_frame()];
        elements.extend(cast);
        let mut engine = engine_with_scene(elements);
        engine.select(ids);
        assert_close(engine.preview_animation(draft, None), PREVIEW_MOVE_MS);
        // Its line, and not only its being listed: at rest it is listed where it lies.
        let ink = engine.get_scene().into_iter().find(|each| each.id == moves);
        let rest = ink.and_then(|ink| ink.points).expect("a line");
        let now = engine.motions_now()[moves].points.clone().expect("a line");
        rest.iter()
            .zip(&now)
            .any(|(was, is)| (is[0] - was[0]).hypot(is[1] - was[1]) > 0.1)
    };
    let boil = moving_as(Some(MotionKind::Boil));
    assert!(
        shown(vec![a_box("box"), long("ink", 4000)], boil, "ink"),
        "a box, then a long stroke"
    );
    // Every other one a box, and a stride that is even.
    let mixed = (0..100)
        .flat_map(|index| {
            [
                a_box(&format!("box{index}")),
                long(&format!("ink{index}"), 100),
            ]
        })
        .collect();
    assert!(shown(mixed, boil, "ink7"), "boxes and strokes by turns");
    // A group told to boil as one stands still, though it is made of strokes.
    let boiling = |element, together| {
        let motion = Motion {
            together,
            ..Motion::new(MotionKind::Boil)
        };
        moving(element, motion)
    };
    let as_it_is = Some(AnimationDraft {
        moves: Some(MotionDraft::default()),
        ..AnimationDraft::default()
    });
    let cast = vec![
        boiling(grouped(long("one", 3000)), Some(true)),
        boiling(long("ink", 3000), None),
        boiling(grouped(long("two", 3000)), Some(true)),
    ];
    assert!(shown(cast, as_it_is, "ink"), "a group that boils as one");
}

/// What a board made before there were previews paints, to the letter: its colours, how
/// wide its lines are and where they lie. The words were written by the engine as it was
/// at `52eddb2`, before any of this file.
#[test]
fn an_old_boards_ink_is_what_it_was() {
    let plain = |mut element: DrawElement, stroke: &str, width: f64| {
        element.roughness = 0.0;
        element.stroke_color = stroke.into();
        element.stroke_width = width;
        element
    };
    let mut fill = plain(box_at(100.0, 80.0, 120.0, 60.0), "#1971c2", 4.0);
    fill.background_color = "#ffec99".into();
    fill.fill_style = FillStyle::Solid;
    fill.roundness = None;
    let mut line = plain(
        connector(40.0, 200.0, 240.0, 260.0, DrawElementType::Line),
        "#e03131",
        2.0,
    );
    line.roundness = None;
    let mut engine = engine_with_scene(vec![fill, line, stroke("ink", 300.0)]);
    let was = svg_of(&engine, 10.0);
    assert_eq!(was.split("</defs>").nth(1), Some(OLD_INK));
    // Looked at and let go, it is the same file.
    engine.select(vec!["ink".into()]);
    engine.preview_animation(entering_as(EnterKind::Scratch), Some(200.0));
    engine.preview_animation(None, None);
    engine.select(Vec::new());
    assert_eq!(svg_of(&engine, 10.0), was);
}

const OLD_INK: &str = r##"<rect width="380" height="270" fill="#ffffff"/><g transform="translate(-30 -70)"><rect x="100" y="80" width="120" height="60" rx="0" stroke="#1971c2" stroke-width="4" fill="#ffec99" opacity="1"/>
<line x1="40" y1="200" x2="240" y2="260" stroke="#e03131" stroke-width="2" stroke-linecap="round" fill="none" opacity="1"/>
<polyline points="100,300 250,330 400,300" fill="none" stroke="#1e1e1e" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" opacity="1"/></g></svg>"##;

/// A pose that carries a thing past the edge of its scene is cut off there, as the show would
/// be, and is hit where it is shown and nowhere else.
#[test]
fn what_a_pose_carries_past_the_edge_is_hit_only_inside_it() {
    let mut thing = inside(filled(box_at(800.0, 200.0, 100.0, 80.0)), "thing");
    thing.acts = Some(vec![Act {
        dx: Some(150.0),
        ..Act::new(0.0)
    }]);
    let mut engine = engine_with_scene(vec![scene_frame(), thing]);
    engine.set_viewport(1600.0, 900.0, 1.0);
    engine.select(vec!["thing".into()]);
    engine.preview_act(Some(0), None);
    assert!(engine.paint_view().frame_clips.contains_key("thing"));
    let hit = |x: f64| engine.hit_test(x, 240.0, 4.0).map(|el| el.id);
    assert_eq!(hit(820.0), None, "where it rests");
    assert_eq!(hit(980.0).as_deref(), Some("thing"), "where it is shown");
    assert_eq!(hit(1020.0), None, "cut off");
}

/// The words on a thing the show moves are cut off with it, by its scene: they are carried by
/// it and have no scene of their own.
#[test]
fn the_label_of_what_a_pose_carries_past_the_edge_is_cut_with_it() {
    let mut thing = inside(filled(box_at(800.0, 200.0, 100.0, 80.0)), "thing");
    thing.bound_text_id = Some("label".into());
    thing.acts = Some(vec![Act {
        dx: Some(150.0),
        ..Act::new(0.0)
    }]);
    let mut label = named(text_at(820.0, 230.0, 60.0, 20.0), "label");
    label.text = Some("words".into());
    label.container_id = Some("thing".into());
    let mut engine = engine_with_scene(vec![scene_frame(), thing, label]);
    engine.set_viewport(1600.0, 900.0, 1.0);
    engine.select(vec!["thing".into()]);
    assert!(engine.paint_view().frame_clips.is_empty(), "at rest");
    engine.preview_act(Some(0), None);
    let clips = engine.paint_view().frame_clips;
    assert!(clips.contains_key("thing"));
    assert_eq!(clips.get("label"), clips.get("thing"));
}
