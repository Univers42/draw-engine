//! What the painter keeps while a show is on: a scene played, or an act looked at.
//!
//! One thing moving used to be the whole board painted again at every moment. Now what
//! the show changes from moment to moment is **live** for the painter, as a gesture's
//! elements are (`engine/live.rs`): everything under the first of them is one kept
//! picture, everything over the last another, and only the span between is painted.
//!
//! The painter itself needs a canvas (`e2e/motionBudget.spec.ts`, `e2e/showLayers.spec.ts`).
//! What is held here is what it decides by, all of it the engine's:
//!
//! - **which things are live** — what moves and what is coming in, never what has not
//!   begun, and never anything a peer is sent as this client's gesture;
//! - **when a kept picture is still good** — from one moment to the next, and not across
//!   an arrival, a seek, the start or the end of the show;
//! - **where the cut falls** — the first and the last live thing in the stack.

mod common;
use common::*;
use draw_engine::render::scroll::{
    chrome_digest, kept_key, layer_key, live_span, still_digest, KeptPart,
};
use draw_engine::scene::motion::{Motion, MotionKind};
use draw_engine::scene::playback::{EnterKind, Entrance};
use draw_engine::scene::rig::{Act, Joint};
use draw_engine::*;

const FIRST: &str = "first";
const SECOND: &str = "second";

fn scene_frame(id: &str, x: f64, step: u32) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        },
    );
    frame.id = id.into();
    frame.path_step = Some(step);
    frame
}

/// A box in the scene `frame`, there at once unless `drawn`.
fn child(id: &str, frame: &str, x: f64, drawn: bool) -> DrawElement {
    let mut element = filled(box_at(x, 100.0, 60.0, 40.0));
    element.id = id.into();
    element.frame_id = Some(frame.into());
    if !drawn {
        element.enter = Some(Entrance {
            kind: Some(EnterKind::None),
            ..Entrance::default()
        });
    }
    element
}

fn swaying(mut element: DrawElement) -> DrawElement {
    element.motion = Some(vec![Motion::new(MotionKind::Sway)]);
    element
}

fn live(engine: &DrawEngine) -> Vec<String> {
    let mut ids: Vec<String> = engine.debug_live().into_iter().collect();
    ids.sort();
    ids
}

/// Two scenes side by side. The first holds a box that stands still, one that sways and
/// one that is drawn in last; the second, played after it, holds one box.
fn two_scenes() -> Vec<DrawElement> {
    vec![
        scene_frame(FIRST, 0.0, 0),
        child("still", FIRST, 20.0, false),
        swaying(child("mover", FIRST, 120.0, false)),
        child("drawn", FIRST, 220.0, true),
        scene_frame(SECOND, 500.0, 1),
        child("later", SECOND, 520.0, false),
    ]
}

/// How long the first scene takes to draw.
fn drawn_by(engine: &DrawEngine) -> f64 {
    engine
        .scene_plan()
        .into_iter()
        .find(|scene| scene.frame_id == FIRST)
        .expect("the first scene")
        .draw_ms
}

#[test]
fn what_a_show_moves_and_what_is_coming_in_are_live_and_nothing_else_is() {
    let mut engine = engine_with_scene(two_scenes());
    assert!(live(&engine).is_empty(), "at rest nothing is");
    let end = drawn_by(&engine);
    assert!(end > 0.0, "the last box takes time to draw");

    // Before anything has begun: the drawn box has not, and what has not is not live —
    // it is in no picture at all. The swaying box arrived at once.
    engine.set_playback(FIRST, 0.0);
    assert_eq!(engine.playback_reveal()["drawn"].progress, 0.0);
    assert_eq!(live(&engine), ["mover"]);

    // Half-way through its line: it changes at every moment, as the swaying one does.
    engine.set_playback(FIRST, end / 2.0);
    let progress = engine.playback_reveal()["drawn"].progress;
    assert!(progress > 0.0 && progress < 1.0, "half drawn: {progress}");
    assert_eq!(live(&engine), ["drawn", "mover"]);

    // Arrived, and it has no motion: it stands still, and is the kept picture's again.
    engine.set_playback(FIRST, end + 1000.0);
    assert_eq!(live(&engine), ["mover"]);
    // The box of the scene not yet told is blank paper all the while.
    assert_eq!(engine.playback_reveal()["later"].progress, 0.0);

    // In the next scene the first one's box is still swaying: the show's clock runs on.
    engine.set_playback(SECOND, 0.0);
    assert_eq!(live(&engine), ["mover"]);

    engine.clear_playback();
    assert!(live(&engine).is_empty(), "the show is over");
}

#[test]
fn the_kept_picture_is_good_from_moment_to_moment_and_not_across_an_arrival() {
    let mut engine = engine_with_scene(two_scenes());
    let end = drawn_by(&engine);

    engine.set_playback(FIRST, end + 1000.0);
    let kept = engine.debug_static_revision();
    for moment in 1..=60 {
        engine.set_playback(FIRST, end + 1000.0 + f64::from(moment) * 16.7);
        assert!(engine.take_dirty(), "it sways: each moment is painted");
    }
    assert_eq!(
        engine.debug_static_revision(),
        kept,
        "only what sways changed: what stands still is not painted again"
    );

    // Back to where the last box is half drawn: it is live now, and was in the picture.
    engine.set_playback(FIRST, end / 2.0);
    assert_ne!(engine.debug_static_revision(), kept);
}

#[test]
fn nothing_of_the_show_is_sent_to_peers_as_a_gesture() {
    let mut engine = engine_with_scene(two_scenes());
    let end = drawn_by(&engine);
    engine.set_playback(FIRST, end / 2.0);
    assert!(!live(&engine).is_empty());
    assert!(
        engine.gesture_elements().is_empty(),
        "a show is a way of looking: nobody else is shown it"
    );
}

/// The keys of the two kept layers for the frame the engine would paint now, each
/// holding as many elements as the painter would put in it.
fn kept(engine: &DrawEngine) -> [draw_engine::render::scroll::LayerKey; 2] {
    let view = engine.paint_view();
    let (first, end) = live_span(&view.elements, |element| view.live.contains(&element.id));
    [
        kept_key(&view, KeptPart::Below, first),
        kept_key(&view, KeptPart::Above, view.elements.len() - end),
    ]
}

#[test]
fn a_moment_is_another_whole_picture_and_the_same_kept_ones() {
    let mut engine = engine_with_scene(two_scenes());
    let end = drawn_by(&engine);
    engine.set_playback(FIRST, end + 1000.0);
    let (whole, chrome, still, layers) = {
        let view = engine.paint_view();
        (
            layer_key(&view),
            chrome_digest(&view),
            still_digest(&view),
            kept(&engine),
        )
    };

    engine.set_playback(FIRST, end + 1500.0);
    assert!(engine.take_dirty(), "it has swayed on");
    let view = engine.paint_view();
    // The picture of everything is of this moment and no other: that is unchanged.
    assert_ne!(layer_key(&view), whole);
    assert_ne!(chrome_digest(&view), chrome);
    // What stands still does not know what moment it is.
    assert_eq!(still_digest(&view), still);
    assert_eq!(kept(&engine), layers, "both layers are kept");
}

#[test]
fn a_kept_layer_is_of_its_own_part_and_of_as_many_elements_as_it_holds() {
    let mut engine = engine_with_scene(two_scenes());
    engine.set_playback(FIRST, drawn_by(&engine) + 1000.0);
    let view = engine.paint_view();
    let below = kept_key(&view, KeptPart::Below, 2);
    assert_eq!(kept_key(&view, KeptPart::Below, 2), below);
    assert_ne!(
        kept_key(&view, KeptPart::Above, 2),
        below,
        "what is above is never taken for what is below"
    );
    // The first live element gone from the stack — deleted by someone else — moves the
    // cut and nothing else: the layer under it would be asked for with one more in it.
    assert_ne!(kept_key(&view, KeptPart::Below, 3), below);
    // And it is none of the whole picture's.
    assert_ne!(layer_key(&view), below);
}

#[test]
fn what_has_not_begun_is_in_the_kept_layers_key() {
    // The trap: the second scene sought from before anything of it is drawn to all of it
    // there. Nothing it holds moves, the first scene's box sways on through both — so the
    // same things are live, nothing in the scene was written, and the kept layers would
    // be shown as they were: a blank scene where a finished one should be.
    let mut engine = engine_with_scene(vec![
        scene_frame(FIRST, 0.0, 0),
        swaying(child("mover", FIRST, 120.0, false)),
        scene_frame(SECOND, 500.0, 1),
        child("later", SECOND, 520.0, true),
    ]);
    let plan = engine.scene_plan();
    let second = plan.iter().find(|scene| scene.frame_id == SECOND).unwrap();
    let end = second.draw_ms;
    assert!(end > 0.0);

    engine.set_playback(SECOND, 0.0);
    assert_eq!(engine.playback_reveal()["later"].progress, 0.0);
    assert_eq!(live(&engine), ["mover"]);
    let blank = kept(&engine);
    let (static_revision, waiting) = {
        let view = engine.paint_view();
        (view.static_revision, view.waiting_revision)
    };

    engine.set_playback(SECOND, end + 1.0);
    assert!(!engine.playback_reveal().contains_key("later"), "arrived");
    assert_eq!(live(&engine), ["mover"], "the same thing is live");
    let view = engine.paint_view();
    assert_eq!(
        view.static_revision, static_revision,
        "and nothing was written"
    );
    assert_ne!(view.waiting_revision, waiting);
    assert_ne!(kept(&engine), blank, "the layers are painted again");

    // From one moment to the next of the same things waiting, it stays put.
    engine.set_playback(SECOND, 0.0);
    let waiting = engine.paint_view().waiting_revision;
    let blank = kept(&engine);
    engine.set_playback(FIRST, 5000.0);
    engine.set_playback(FIRST, 5016.7);
    assert_eq!(engine.paint_view().waiting_revision, waiting);
    assert_eq!(kept(&engine), blank);
}

#[test]
fn a_show_going_on_or_off_is_another_kept_picture() {
    // No frame has a border while a scene is played, and each has one at rest.
    let mut engine = engine_with_scene(two_scenes());
    let view = engine.paint_view();
    assert!(!view.showing);
    let (at_rest, waiting) = (kept(&engine), view.waiting_revision);

    engine.set_playback(FIRST, drawn_by(&engine) + 1000.0);
    let view = engine.paint_view();
    assert!(view.showing, "a scene is being played");
    assert_ne!(view.waiting_revision, waiting);
    let played = kept(&engine);
    assert_ne!(played, at_rest);

    engine.clear_playback();
    let view = engine.paint_view();
    assert!(!view.showing);
    assert_ne!(kept(&engine), played);
}

#[test]
fn a_pose_being_looked_at_is_live_and_nothing_is_when_it_ends() {
    // An arm with a joint and an act, a hand pinned to it, and a box that is neither.
    let mut arm = child("arm", FIRST, 100.0, false);
    arm.joint = Some(Joint::at(0.0, 20.0));
    arm.acts = Some(vec![Act {
        turn: Some(40.0),
        ..Act::new(0.0)
    }]);
    let mut hand = child("hand", FIRST, 160.0, false);
    hand.joint = Some(Joint {
        to: Some("arm".into()),
        ..Joint::at(0.0, 20.0)
    });
    let mut engine = engine_with_scene(vec![
        scene_frame(FIRST, 0.0, 0),
        child("still", FIRST, 20.0, false),
        arm,
        hand,
    ]);
    engine.select(vec!["arm".into()]);
    assert!(live(&engine).is_empty());
    assert!(!engine.paint_view().showing);
    let at_rest = engine.debug_static_revision();

    engine.preview_act(Some(0), None);
    assert_eq!(live(&engine), ["arm", "hand"], "the rig in its pose");
    assert!(engine.paint_view().showing);
    assert!(
        engine.gesture_elements().is_empty(),
        "a pose is not a gesture: it is sent to nobody"
    );
    let posed = engine.debug_static_revision();
    assert_ne!(posed, at_rest);

    // A value of it tried, as a slider does: another pose of the same things, and the
    // still box is not painted again.
    let tried = ActPatch {
        turn: Some(75.0),
        ..ActPatch::default()
    };
    engine.take_dirty();
    engine.preview_act(Some(0), Some(tried));
    assert!(engine.take_dirty(), "the arm is somewhere else");
    assert_eq!(live(&engine), ["arm", "hand"]);
    assert_eq!(engine.debug_static_revision(), posed);

    engine.preview_act(None, None);
    assert!(live(&engine).is_empty());
    assert!(!engine.paint_view().showing);

    // A change of selection ends it too.
    engine.preview_act(Some(0), None);
    assert!(!live(&engine).is_empty());
    engine.select(vec!["still".into()]);
    assert!(live(&engine).is_empty());
}

#[test]
fn the_span_is_from_the_first_live_thing_to_the_last() {
    let span = |stack: &str| {
        let stack: Vec<char> = stack.chars().collect();
        live_span(&stack, |thing| *thing == 'M')
    };
    // Nothing live: everything is under the cut, and nothing is over it.
    assert_eq!(span("sss"), (3, 3));
    assert_eq!(span(""), (0, 0));
    // One: itself.
    assert_eq!(span("ssMss"), (2, 3));
    assert_eq!(span("M"), (0, 1));
    assert_eq!(span("Mss"), (0, 1));
    assert_eq!(span("ssM"), (2, 3));
    // Several, with still things among them: the still things between are in the span,
    // so each is painted over the mover under it and under the mover over it.
    assert_eq!(span("ssMsMsss"), (2, 5));
    // Movers and still things alternating eight times.
    assert_eq!(span("sMsMsMsMsMsMsMsMs"), (1, 16));
}

#[test]
fn a_gesture_keeps_its_own_layers_whatever_moment_it_is() {
    // Nothing of a show: a drag's layers are keyed as they were, on what stands still.
    let mut engine = engine_with_scene(vec![
        filled(box_at(100.0, 100.0, 80.0, 60.0)),
        filled(box_at(400.0, 100.0, 80.0, 60.0)),
    ]);
    engine.begin_pointer(140.0, 130.0, false, false);
    engine.move_pointer(160.0, 150.0, false, false);
    assert!(!engine.paint_view().showing);
    let layers = kept(&engine);
    engine.move_pointer(200.0, 190.0, false, false);
    assert_eq!(kept(&engine), layers);
    engine.end_pointer();
}

#[test]
fn what_has_not_begun_is_told_by_which_things_and_not_by_how_many() {
    // Someone else moves one box out of the scene being played and another into it,
    // while it is held: as many things have not begun as before, and they are not the
    // same things.
    let mut engine = engine_with_scene(two_scenes());
    let end = drawn_by(&engine);
    engine.set_playback(FIRST, end + 1000.0);
    let waiting = |engine: &DrawEngine| {
        let mut ids: Vec<String> = engine
            .playback_reveal()
            .iter()
            .filter(|(_, reveal)| reveal.progress <= 0.0)
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(waiting(&engine), [FIRST, "later", SECOND]);
    let before = engine.paint_view().waiting_revision;

    let scene = engine.get_scene();
    let moved = |id: &str, frame: &str| {
        let mut element = scene
            .iter()
            .find(|element| element.id == id)
            .unwrap()
            .clone();
        element.frame_id = Some(frame.into());
        element.version += 1;
        element
    };
    engine.apply_remote_patch(&scene_to_json(&[
        moved("still", SECOND),
        moved("later", FIRST),
    ]));
    engine.set_playback(FIRST, end + 1000.0);
    assert_eq!(waiting(&engine), [FIRST, SECOND, "still"]);
    assert_ne!(engine.paint_view().waiting_revision, before);
}

#[test]
fn a_thing_that_moves_only_while_going_is_live_before_it_sets_off() {
    // A box that bobs only while it is going somewhere, and goes a second after it has
    // arrived. Until then it is exactly where it was drawn — and it must be live all
    // the same: were it in a kept picture while it stands, the picture would still show
    // it standing there once it had set off.
    let mut walker = child("walker", FIRST, 120.0, false);
    walker.motion = Some(vec![Motion {
        going: Some(true),
        ..Motion::new(MotionKind::Bob)
    }]);
    walker.acts = Some(vec![Act {
        over: Some(1000.0),
        dx: Some(100.0),
        ..Act::new(1000.0)
    }]);
    // And a leg pinned to it, that does nothing but swing while the walker goes.
    let mut leg = child("leg", FIRST, 130.0, false);
    leg.joint = Some(Joint {
        to: Some("walker".into()),
        ..Joint::at(30.0, 0.0)
    });
    leg.motion = Some(vec![Motion {
        going: Some(true),
        ..Motion::new(MotionKind::Swing)
    }]);
    let mut engine = engine_with_scene(vec![
        scene_frame(FIRST, 0.0, 0),
        child("still", FIRST, 20.0, false),
        walker,
        leg,
    ]);
    engine.set_playback(FIRST, 500.0);
    for id in ["walker", "leg"] {
        assert!(
            engine.motions_now()[id].is_still(),
            "{id} stands: its motion has no reach yet"
        );
    }
    assert_eq!(live(&engine), ["leg", "walker"], "and live already");
    let kept = engine.debug_static_revision();
    // It sets off: another picture, of the same live thing over the same kept ones.
    engine.set_playback(FIRST, 1500.0);
    assert!(!engine.motions_now()["walker"].is_still(), "under way");
    assert!(engine.take_dirty(), "a new picture");
    assert_eq!(live(&engine), ["leg", "walker"]);
    assert_eq!(
        engine.debug_static_revision(),
        kept,
        "nothing that stands still was painted again: it was never in their picture"
    );
    // And there, standing again where the act left it.
    engine.set_playback(FIRST, 2600.0);
    assert_eq!(live(&engine), ["leg", "walker"]);
    assert_eq!(engine.debug_static_revision(), kept);
}

/// What the painter is handed, frames apart: what is on screen at this moment.
fn handed(engine: &DrawEngine) -> Vec<String> {
    engine
        .paint_view()
        .elements
        .iter()
        .filter(|element| element.kind != DrawElementType::Frame)
        .map(|element| element.id.clone())
        .collect()
}

/// A box of the first scene that an act takes `dx` across, over its first second.
fn carried(id: &str, x: f64, dx: f64) -> DrawElement {
    let mut element = child(id, FIRST, x, false);
    element.acts = Some(vec![Act {
        over: Some(1000.0),
        dx: Some(dx),
        ..Act::new(0.0)
    }]);
    element
}

#[test]
fn what_a_show_carries_into_sight_is_painted_and_what_it_carries_out_is_not() {
    // A window 300 wide. One box rests out of sight to the right, and an act brings it
    // to the middle — with a leg pinned to it, which is told nothing. Another rests in
    // the middle, and an act takes it out of sight. What is on screen is asked of where
    // a thing is **shown**: by its box at rest the one that walks in was never painted,
    // and a figure crossing a scene somebody had zoomed in on arrived without its legs.
    let mut leg = child("leg", FIRST, 610.0, false);
    leg.joint = Some(Joint {
        to: Some("comes".into()),
        ..Joint::at(30.0, 0.0)
    });
    let mut engine = engine_with_scene(vec![
        scene_frame(FIRST, 0.0, 0),
        child("still", FIRST, 20.0, false),
        carried("comes", 600.0, -500.0),
        leg,
        carried("goes", 100.0, 600.0),
    ]);
    engine.set_viewport(300.0, 300.0, 1.0);
    assert_eq!(
        handed(&engine),
        ["still", "goes"],
        "at rest: where each is drawn"
    );
    engine.set_playback(FIRST, 0.0);
    assert_eq!(
        handed(&engine),
        ["still", "goes"],
        "before either has set off"
    );
    engine.set_playback(FIRST, 2000.0);
    assert_eq!(
        handed(&engine),
        ["still", "comes", "leg"],
        "played: the one that came, what is pinned to it, and not the one that left"
    );
    engine.clear_playback();
    assert_eq!(handed(&engine), ["still", "goes"], "and at rest again");
}

#[test]
fn a_moment_that_brings_a_thing_into_sight_is_a_new_picture() {
    // Nothing on screen moves until the box comes into sight: the moment it does is a
    // picture nobody has painted, though everything that rests on screen stands still.
    let mut engine = engine_with_scene(vec![
        scene_frame(FIRST, 0.0, 0),
        child("still", FIRST, 20.0, false),
        carried("comes", 600.0, -500.0),
    ]);
    engine.set_viewport(300.0, 300.0, 1.0);
    engine.set_playback(FIRST, 0.0);
    engine.take_dirty();
    engine.set_playback(FIRST, 0.0);
    assert!(!engine.take_dirty(), "the same moment is the same picture");
    engine.set_playback(FIRST, 1000.0);
    assert!(engine.take_dirty(), "it has come into sight: a new picture");
    engine.set_playback(FIRST, 1500.0);
    assert!(!engine.take_dirty(), "and stands there: the same one");
}
