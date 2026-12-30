//! What must not be lost: a scene's sound, a picture and its plan that arrive while
//! something is going on; a frame somebody else is holding; the step an undo takes; a plan
//! as it is stored; and a traced stroke inside the most points an element may have.

mod common;
use common::*;
use draw_engine::engine::vectorize::{VectorizeLimits, VectorizeOptions};
use draw_engine::engine::PlanRefusal;
use draw_engine::scene::draw_plan::{DrawPlan, TraceLines};
use draw_engine::*;

const SOUND: &str = "data:audio/webm;base64,GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYEC";
const PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn element(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .expect("in the scene")
}

fn patch(elements: &[DrawElement]) -> String {
    serde_json::json!({ "type": "osidraw", "elements": elements }).to_string()
}

fn ana_holds(ids: &[&str]) -> Vec<Peer> {
    vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: ids.iter().map(|id| (*id).to_string()).collect(),
        preview: Vec::new(),
    }]
}

fn take(id: &str) -> SceneVoice {
    SceneVoice {
        id: id.into(),
        ms: 4200,
        env: "AAECAwQ=".into(),
        gain: None,
        from: None,
        to: None,
    }
}

/// A scene 1000 by 600 at the origin whose voice is the take `t1`, with its sound or
/// still waiting for it.
fn narrated(sound: Option<&str>, version: u32) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        },
    );
    frame.id = "scene".into();
    frame.scene = Some(SceneTiming {
        voice: Some(take("t1")),
        ..SceneTiming::default()
    });
    frame.sound = sound.map(str::to_owned);
    frame.version = version;
    frame.version_nonce = 7;
    frame
}

/// An image 400 by 200 at (100, 50), with its picture or still waiting for it.
fn photo(picture: Option<&str>, version: u32) -> DrawElement {
    let mut image = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 50.0,
            width: 400.0,
            height: 200.0,
        },
    );
    image.id = "photo".into();
    image.data_url = picture.map(str::to_owned);
    image.version = version;
    image.version_nonce = 7;
    image
}

/// One black stroke, `aspect` wide for its height, its points in fractions of the picture.
fn one_stroke(aspect: f64, points: &[[f64; 3]]) -> TraceLines {
    TraceLines {
        objects: vec![1, 0],
        stroke_colours: vec![0x1e1e1e],
        stroke_lengths: vec![points.len() as u32],
        strokes: points.as_flattened().to_vec(),
        aspect,
        ..TraceLines::default()
    }
}

fn a_line(aspect: f64) -> TraceLines {
    one_stroke(aspect, &[[0.1, 0.2, 0.01], [0.6, 0.2, 0.01]])
}

// ------------------------------------------------ bytes that arrive during a gesture

/// Takes the scene by its edge and moves it 60 right, 40 down, still holding it.
fn drag_scene(engine: &mut DrawEngine) {
    engine.select(vec!["scene".into()]);
    engine.begin_pointer(0.0, 300.0, false, false);
    engine.move_pointer(60.0, 340.0, false, false);
    assert_close_msg(element(engine, "scene").x, 60.0, "setup: being dragged");
}

#[test]
fn a_sound_that_arrives_during_a_drag_outlives_the_drag_a_peer_ends() {
    // The same edit as the one here, and an older one: the two ways a sound comes late.
    for (ours, theirs) in [(3, 3), (5, 3)] {
        let mut engine = engine_with_scene(vec![narrated(None, ours)]);
        drag_scene(&mut engine);
        assert!(engine.apply_remote_patch(&patch(&[narrated(Some(SOUND), theirs)])));
        assert_eq!(element(&engine, "scene").sound.as_deref(), Some(SOUND));

        engine.set_peers(ana_holds(&["scene"]));
        let after = element(&engine, "scene");
        assert_close_msg(after.x, 0.0, "the drag is put back");
        assert_eq!(
            after.sound.as_deref(),
            Some(SOUND),
            "the sound went with the abandoned drag"
        );
        assert_eq!(after.version, ours, "and nothing was edited");
    }
}

#[test]
fn a_picture_that_arrives_during_a_drag_outlives_the_drag_a_peer_ends() {
    for (ours, theirs) in [(3, 3), (5, 3)] {
        let mut engine = engine_with_scene(vec![photo(None, ours)]);
        engine.select(vec!["photo".into()]);
        engine.begin_pointer(300.0, 150.0, false, false);
        engine.move_pointer(360.0, 190.0, false, false);
        assert_close_msg(element(&engine, "photo").x, 160.0, "setup: being dragged");
        assert!(engine.apply_remote_patch(&patch(&[photo(Some(PICTURE), theirs)])));

        engine.set_peers(ana_holds(&["photo"]));
        let after = element(&engine, "photo");
        assert_close_msg(after.x, 100.0, "the drag is put back");
        assert_eq!(
            after.data_url.as_deref(),
            Some(PICTURE),
            "the picture went with the abandoned drag"
        );
        assert_eq!(after.version, ours, "and nothing was edited");
    }
}

#[test]
fn a_picture_that_arrives_during_a_style_preview_outlives_the_preview() {
    let mut engine = engine_with_scene(vec![photo(None, 5)]);
    engine.select(vec!["photo".into()]);
    engine.preview_style(DrawElementStylePatch {
        opacity: Some(40.0),
        ..DrawElementStylePatch::default()
    });
    assert_close_msg(element(&engine, "photo").opacity, 40.0, "setup: previewed");
    assert!(engine.apply_remote_patch(&patch(&[photo(Some(PICTURE), 3)])));

    engine.set_peers(ana_holds(&["photo"]));
    let after = element(&engine, "photo");
    assert_close_msg(after.opacity, 100.0, "the preview is given back");
    assert_eq!(
        after.data_url.as_deref(),
        Some(PICTURE),
        "the picture went with the preview"
    );
}

#[test]
fn a_sound_that_arrives_during_a_drag_that_came_to_nothing_is_no_edit() {
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    drag_scene(&mut engine);
    assert!(engine.apply_remote_patch(&patch(&[narrated(Some(SOUND), 3)])));
    engine.move_pointer(0.0, 300.0, false, false);
    engine.end_pointer();
    let after = element(&engine, "scene");
    assert_close(after.x, 0.0);
    assert_eq!(after.sound.as_deref(), Some(SOUND));
    assert_eq!(
        after.version, 3,
        "their sound was stamped as an edit of ours"
    );
    assert!(
        !engine.debug_state().scene.can_undo,
        "and took a step of undo"
    );
}

#[test]
fn a_newer_copy_refused_during_a_drag_still_gives_its_sound_and_its_picture() {
    // The drag is the later edit and wins, where the bytes are nobody's edit.
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    drag_scene(&mut engine);
    engine.apply_remote_patch(&patch(&[narrated(Some(SOUND), 5)]));
    engine.end_pointer();
    let after = element(&engine, "scene");
    assert_close_msg(after.x, 60.0, "the drag is kept");
    assert_eq!(
        after.sound.as_deref(),
        Some(SOUND),
        "the sound went with the copy that was refused"
    );
    assert_eq!(after.version, 6);

    let mut engine = engine_with_scene(vec![photo(None, 3)]);
    engine.select(vec!["photo".into()]);
    engine.begin_pointer(300.0, 150.0, false, false);
    engine.move_pointer(360.0, 190.0, false, false);
    engine.apply_remote_patch(&patch(&[photo(Some(PICTURE), 5)]));
    engine.end_pointer();
    let after = element(&engine, "photo");
    assert_close_msg(after.x, 160.0, "the drag is kept");
    assert_eq!(
        after.data_url.as_deref(),
        Some(PICTURE),
        "the picture went with the copy that was refused"
    );
    engine.undo();
    let after = element(&engine, "photo");
    assert_close_msg(after.x, 100.0, "one undo takes the drag back");
    assert_eq!(after.data_url.as_deref(), Some(PICTURE), "and no picture");
}

#[test]
fn an_older_copy_that_brings_the_picture_brings_its_plan() {
    let plan = DrawPlan::of(&a_line(2.0)).expect("a plan");
    let mut theirs = photo(Some(PICTURE), 3);
    theirs.draw_plan = Some(std::sync::Arc::new(plan.clone()));
    theirs.x = 900.0;

    let mut engine = engine_with_scene(vec![photo(None, 5)]);
    assert!(engine.apply_remote_patch(&patch(&[theirs.clone()])));
    let after = element(&engine, "photo");
    assert_eq!(after.data_url.as_deref(), Some(PICTURE));
    assert_eq!(
        after.draw_plan.as_deref(),
        Some(&plan),
        "the plan that came with the picture was dropped"
    );
    assert_close_msg(after.x, 100.0, "and nothing else of an older copy is taken");
    assert_eq!(after.version, 5);

    // A plan already here is the picture's own, and stays.
    let own = DrawPlan::of(&a_line(1.5)).expect("a plan");
    let mut planned = photo(None, 5);
    planned.draw_plan = Some(std::sync::Arc::new(own.clone()));
    let mut engine = engine_with_scene(vec![planned]);
    assert!(engine.apply_remote_patch(&patch(&[theirs])));
    assert_eq!(element(&engine, "photo").draw_plan.as_deref(), Some(&own));
}

// ------------------------------------------------------- a scene somebody else holds

#[test]
fn a_scene_someone_else_holds_keeps_its_sentence_and_its_voice() {
    type Edit = (&'static str, fn(&mut DrawEngine) -> bool);
    let edits: [Edit; 4] = [
        ("its sentence", |engine| {
            engine.set_scene_note("scene", "Another sentence.", 2)
        }),
        ("a new take", |engine| {
            engine.set_scene_voice("scene", SOUND, take("t2"))
        }),
        ("its voice taken away", |engine| {
            engine.clear_scene_voice("scene")
        }),
        ("its voice trimmed", |engine| {
            engine.trim_scene_voice("scene", Some(500), Some(3000))
        }),
    ];
    for (what, edit) in edits {
        let mut engine = engine_with_scene(vec![narrated(Some(SOUND), 3)]);
        let before = element(&engine, "scene");
        engine.set_peers(ana_holds(&["scene"]));
        assert!(!edit(&mut engine), "{what}: written while Ana holds it");
        assert_eq!(element(&engine, "scene"), before, "{what}");
        // Reading it is touching nothing.
        assert_eq!(engine.scene_sound("scene"), Some(SOUND));
        assert_eq!(engine.scene_voices().len(), 1);

        engine.set_peers(Vec::new());
        assert!(edit(&mut engine), "{what}: refused once she let go");
    }

    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    engine.set_peers(ana_holds(&["scene"]));
    assert!(
        !engine.restore_scene_sound("scene", SOUND),
        "a sound put back while Ana holds the scene"
    );
    assert_eq!(element(&engine, "scene").version, 3);
    engine.set_peers(Vec::new());
    assert!(engine.restore_scene_sound("scene", SOUND));
}

// --------------------------------------------------- a sound put back is nobody's step

/// A scene waiting for its sound, and a selected box at (300, 200).
fn waiting_scene_and_box() -> DrawEngine {
    let mut shape = box_at(300.0, 200.0, 100.0, 80.0);
    shape.id = "box".into();
    let mut engine = engine_with_scene(vec![narrated(None, 3), shape]);
    engine.select(vec!["box".into()]);
    engine
}

#[test]
fn an_undo_after_a_sound_put_back_is_of_what_she_did_last() {
    let mut engine = waiting_scene_and_box();
    engine.nudge_selection(30.0, 0.0);
    let _ = engine.drain_events();
    assert!(engine.restore_scene_sound("scene", SOUND));

    let back = element(&engine, "scene");
    assert_eq!(back.sound.as_deref(), Some(SOUND));
    assert_eq!(back.version, 4, "stamped: that is what saves and sends it");
    assert_ne!(back.version_nonce, 7);
    let events = engine.drain_events();
    let told = events
        .scene_delta
        .map(|delta| serde_json::to_string(&delta).unwrap())
        .or(events.scene_json)
        .expect("the host is told");
    assert!(told.contains(SOUND), "{told}");

    engine.undo();
    assert_close_msg(
        element(&engine, "box").x,
        300.0,
        "the undo was spent on the sound and changed nothing",
    );
    assert!(!engine.debug_state().scene.can_undo);
    assert_eq!(element(&engine, "scene").sound.as_deref(), Some(SOUND));
}

#[test]
fn a_sound_put_back_leaves_what_was_undone_to_be_redone() {
    let mut engine = waiting_scene_and_box();
    engine.nudge_selection(30.0, 0.0);
    engine.undo();
    assert!(engine.restore_scene_sound("scene", SOUND));
    engine.redo();
    assert_close_msg(
        element(&engine, "box").x,
        330.0,
        "the redo was thrown away by a sound put back",
    );
}

#[test]
fn a_sound_is_put_back_once_what_is_under_way_is_done() {
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    drag_scene(&mut engine);
    assert!(
        !engine.restore_scene_sound("scene", SOUND),
        "half a drag was committed to put a sound back"
    );
    engine.move_pointer(90.0, 340.0, false, false);
    engine.end_pointer();
    assert!(engine.restore_scene_sound("scene", SOUND));
    engine.undo();
    let after = element(&engine, "scene");
    assert_close_msg(after.x, 0.0, "the whole drag is one step");
    assert_eq!(after.sound.as_deref(), Some(SOUND));
}

// ------------------------------------------------------ a plan that can be read again

#[test]
fn a_plan_that_could_not_be_read_back_is_refused() {
    for aspect in [1e40, 1e-50] {
        let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
        assert_eq!(
            engine.set_draw_plan("photo", Some(&a_line(aspect))),
            Err(PlanRefusal::Malformed),
            "an aspect of {aspect:e} was said to be kept"
        );
        assert!(element(&engine, "photo").draw_plan.is_none());
        assert_eq!(DrawPlan::of(&a_line(aspect)), None);
    }
    // The longest and the flattest a stored aspect can say still go round.
    for aspect in [2.0, 1e30, 1e-30] {
        let plan = DrawPlan::of(&a_line(aspect)).expect("a plan");
        assert_eq!(DrawPlan::decode(plan.text()), Some(plan));
    }
}

// ------------------------------------------------- a traced stroke inside the limit

#[test]
fn a_traced_stroke_never_has_more_points_than_an_element_may() {
    for (count, most) in [(3000, 1000), (2999, 1000), (1001, 1000), (7, 3), (5, 2)] {
        let points: Vec<[f64; 3]> = (0..count)
            .map(|i| {
                [
                    f64::from(i) / f64::from(count),
                    0.5 + f64::from(i % 7) / 100.0,
                    0.01,
                ]
            })
            .collect();
        let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
        let ids = engine
            .vectorize_to_lines(
                "photo",
                &one_stroke(2.0, &points),
                VectorizeOptions {
                    keep_original: false,
                    limits: VectorizeLimits {
                        max_elements: 20_000,
                        max_points_per_element: most,
                        max_trace_shapes: 5_000,
                        max_data_url_length: 1024,
                        max_group_depth: 32,
                    },
                },
            )
            .expect("inserted");
        let stroke = element(&engine, &ids[0]);
        let kept = stroke.points.as_ref().unwrap();
        assert!(
            kept.len() <= most,
            "{count} samples became {} points where {most} is the most",
            kept.len()
        );
        assert_eq!(stroke.pressures.as_ref().unwrap().len(), kept.len());
        assert_close_msg(stroke.x, 100.0, "its start is kept");
        let end = 100.0 + 400.0 * f64::from(count - 1) / f64::from(count);
        assert!(
            (stroke.x + kept[kept.len() - 1][0] - end).abs() < 0.02,
            "its end is kept"
        );
    }
}
