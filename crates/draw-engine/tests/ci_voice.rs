//! A scene's voice: where it is kept, how long it makes its scene, and how its sound is
//! carried.
//!
//! No oracle — Excalidraw stores no sound. Three things are held here. **Where a voice
//! lives** (`scene/voice.rs`): the small part on the frame's `scene`, the bytes on the
//! frame's `sound`, both written by one step and written out with the scene. **How long
//! it makes its scene** (`scene/length.rs`): as long as it is heard for and a breath
//! more, never less than the drawing, and a typed hold still wins. And **the big-bytes
//! rule** (`engine/voice.rs`): a sound is sent once, so a copy of the frame that arrives
//! without it keeps the one here — when it names the same take, and only then.

mod common;
use common::*;
use draw_engine::*;

/// A short sound: the bytes do not matter to the engine, only that it is one.
const SOUND: &str = "data:audio/webm;base64,GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYEC";
const OTHER_SOUND: &str = "data:audio/mp4;base64,AAAAHGZ0eXBNNEEgAAAAAE00QSBtcDQyaXNvbQ==";

fn frame(id: &str, x: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        },
    );
    frame.id = id.into();
    frame
}

fn stroke(id: &str, frame: &str, length: f64) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 10.0,
            y: 10.0,
            width: length,
            height: 0.0,
        },
    );
    element.points = Some(vec![[0.0, 0.0], [length / 2.0, 0.0], [length, 0.0]]);
    element.id = id.into();
    element.frame_id = Some(frame.into());
    element
}

fn take(id: &str, ms: u32) -> SceneVoice {
    SceneVoice {
        id: id.into(),
        ms,
        env: "AAECAwQ=".into(),
        gain: None,
        from: None,
        to: None,
    }
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn plan_of(engine: &DrawEngine, frame: &str) -> ScenePlan {
    engine
        .scene_plan()
        .into_iter()
        .find(|scene| scene.frame_id == frame)
        .unwrap_or_else(|| panic!("no scene {frame}"))
}

fn patch(elements: &[DrawElement]) -> String {
    serde_json::json!({ "type": "osidraw", "elements": elements }).to_string()
}

/// A frame as a peer has it: narrated with `voice`, at `version`.
fn narrated(id: &str, voice: SceneVoice, sound: Option<&str>, version: u32) -> DrawElement {
    let mut element = frame(id, 0.0);
    element.scene = Some(SceneTiming {
        voice: Some(voice),
        ..SceneTiming::default()
    });
    element.sound = sound.map(Into::into);
    element.version = version;
    element.version_nonce = 7;
    element
}

#[test]
fn a_voice_is_written_on_its_scene_in_one_step_and_one_undo_takes_it_away() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    let before = get(&engine, "one");

    assert!(engine.set_scene_voice("one", SOUND, take("t1", 4200)));
    let after = get(&engine, "one");
    assert_eq!(after.sound.as_deref(), Some(SOUND));
    assert_eq!(
        after.scene.as_ref().and_then(|scene| scene.voice.clone()),
        Some(take("t1", 4200))
    );
    assert!(
        after.version > before.version,
        "an edit like any other: stamped"
    );

    engine.undo();
    let undone = get(&engine, "one");
    assert_eq!(undone.sound, None, "one undo takes the sound");
    assert_eq!(undone.scene, None, "and the voice with it");

    engine.redo();
    assert_eq!(get(&engine, "one").sound.as_deref(), Some(SOUND));
}

#[test]
fn what_is_not_a_sound_or_not_a_voice_writes_nothing() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0), box_at(0.0, 900.0, 50.0, 50.0)]);
    let shape = engine
        .get_scene()
        .into_iter()
        .find(|element| element.kind == DrawElementType::Rectangle)
        .expect("the rectangle")
        .id;

    for not_a_sound in [
        "",
        "https://example.com/voice.webm",
        "data:image/png;base64,AAAA",
        "data:audio/webm;base64,not base64!",
        "data:audio/webm,AAAA",
        "javascript:alert(1)",
    ] {
        assert!(
            !engine.set_scene_voice("one", not_a_sound, take("t", 1000)),
            "{not_a_sound:?} was taken for a sound"
        );
    }
    assert!(
        !engine.set_scene_voice("one", SOUND, take("", 1000)),
        "no id"
    );
    assert!(
        !engine.set_scene_voice("one", SOUND, take("t", 0)),
        "no length"
    );
    assert!(!engine.set_scene_voice("nowhere", SOUND, take("t", 1000)));
    assert!(
        !engine.set_scene_voice(&shape, SOUND, take("t", 1000)),
        "only a frame is a scene"
    );
    assert_eq!(get(&engine, "one").sound, None);
    assert_eq!(get(&engine, "one").scene, None);
}

#[test]
fn a_scene_lasts_as_long_as_its_voice_and_a_breath_more() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0), stroke("a", "one", 500.0)]);
    let silent = plan_of(&engine, "one");
    assert_close(silent.hold_ms, DEFAULT_HOLD_MS);
    assert_eq!(silent.voice, None);

    assert!(engine.set_scene_voice("one", SOUND, take("t1", 4200)));
    let plan = plan_of(&engine, "one");
    assert!(plan.draw_ms > 0.0);
    assert_close(plan.draw_ms + plan.hold_ms, 4200.0 + VOICE_TAIL_MS);
    assert_eq!(
        plan.voice,
        Some(VoicePlan {
            id: "t1".into(),
            from_ms: 0.0,
            to_ms: 4200.0,
            gain: 1.0,
        })
    );
    let facts = length_says(&get(&engine, "one"));
    assert_eq!(facts.source(), LengthFrom::Voice);
}

#[test]
fn a_voice_shorter_than_the_drawing_never_cuts_the_drawing_short() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0), stroke("a", "one", 4000.0)]);
    let drawing = plan_of(&engine, "one").draw_ms;
    assert!(drawing > 600.0, "setup: a drawing longer than the voice");
    assert!(engine.set_scene_voice("one", SOUND, take("t1", 200)));
    let plan = plan_of(&engine, "one");
    assert_close(plan.draw_ms, drawing);
    assert_close(plan.hold_ms, 0.0);
}

#[test]
fn a_typed_hold_still_wins_and_letting_it_go_goes_by_the_voice() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    assert!(engine.set_scene_voice("one", SOUND, take("t1", 4200)));
    engine.select(vec!["one".into()]);
    engine.set_scene_timing(Some(900), None);
    assert_close(plan_of(&engine, "one").hold_ms, 900.0);
    assert_eq!(length_says(&get(&engine, "one")).source(), LengthFrom::Hold);
    assert_eq!(
        get(&engine, "one").sound.as_deref(),
        Some(SOUND),
        "retiming a scene keeps its voice"
    );

    engine.clear_scene_hold();
    assert_close(plan_of(&engine, "one").hold_ms, 4200.0 + VOICE_TAIL_MS);
}

#[test]
fn trimming_moves_the_two_ends_and_the_scene_follows() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    assert!(engine.set_scene_voice("one", SOUND, take("t1", 4000)));

    assert!(engine.trim_scene_voice("one", Some(500), Some(3000)));
    let plan = plan_of(&engine, "one");
    assert_close(plan.hold_ms, 2500.0 + VOICE_TAIL_MS);
    let voice = plan.voice.expect("a voice");
    assert_close(voice.from_ms, 500.0);
    assert_close(voice.to_ms, 3000.0);
    assert_eq!(
        get(&engine, "one").sound.as_deref(),
        Some(SOUND),
        "the take itself is not cut"
    );

    // Ends that cross, or lie outside the take, are brought back inside it.
    assert!(engine.trim_scene_voice("one", Some(3500), Some(1000)));
    let crossed = get(&engine, "one")
        .scene
        .and_then(|s| s.voice)
        .expect("voice");
    assert_eq!((crossed.from_ms(), crossed.to_ms()), (3500, 3500));
    assert!(engine.trim_scene_voice("one", Some(0), Some(99_999)));
    let whole = get(&engine, "one")
        .scene
        .and_then(|s| s.voice)
        .expect("voice");
    assert_eq!(
        (whole.from, whole.to),
        (None, None),
        "the whole take says nothing"
    );
    assert!(
        !engine.trim_scene_voice("one", None, None),
        "no change, no step"
    );
}

#[test]
fn taking_the_voice_away_leaves_the_frame_as_it_was_written_before() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    let before = serde_json::to_value(get(&engine, "one")).expect("json");
    assert!(engine.set_scene_voice("one", SOUND, take("t1", 4200)));
    assert!(engine.clear_scene_voice("one"));
    assert!(!engine.clear_scene_voice("one"), "nothing left to take");

    let mut after = serde_json::to_value(get(&engine, "one")).expect("json");
    for stamp in ["version", "versionNonce", "updated"] {
        after[stamp] = before[stamp].clone();
    }
    assert_eq!(after, before, "no word of a voice is left on the frame");
    assert_close(plan_of(&engine, "one").hold_ms, DEFAULT_HOLD_MS);
}

#[test]
fn a_frame_with_no_voice_is_written_without_a_word_about_one() {
    let engine = engine_with_scene(vec![frame("one", 0.0)]);
    let json = engine.export_json();
    assert!(!json.contains("sound"), "{json}");
    assert!(!json.contains("voice"), "{json}");
    assert_eq!(engine.scene_voices(), Vec::new());
}

#[test]
fn the_file_carries_the_voice_and_reads_it_back() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0)]);
    let mut voice = take("t1", 4200);
    voice.gain = Some(250);
    voice.from = Some(100);
    assert!(engine.set_scene_voice("one", SOUND, voice.clone()));
    let json = engine.export_json();
    assert!(json.contains(SOUND), "the file has the bytes");

    let mut reopened = engine_with_scene(Vec::new());
    assert!(reopened.load_scene(&json));
    let frame = get(&reopened, "one");
    assert_eq!(frame.sound.as_deref(), Some(SOUND));
    assert_eq!(frame.scene.and_then(|scene| scene.voice), Some(voice));
    let listed = reopened.scene_voices();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].frame_id, "one");
    assert_eq!(listed[0].played_ms, 4100);
    assert!(listed[0].has_sound);
    assert_eq!(listed[0].chars, SOUND.len());
    assert_eq!(
        listed[0].plan,
        reopened.scene_plan()[0].voice,
        "the list and the plan say the same of what is played"
    );
    assert_eq!(
        listed[0]
            .plan
            .as_ref()
            .map(|plan| (plan.from_ms, plan.gain)),
        Some((100.0, 2.5))
    );
    assert_eq!(reopened.scene_sound("one"), Some(SOUND));
}

#[test]
fn an_edit_sent_without_the_sound_keeps_the_one_here() {
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    // Renamed and moved by a peer, who left the sound off: the room has it.
    let mut theirs = narrated("one", take("t1", 4200), None, 2);
    theirs.name = Some("Opening".into());
    theirs.x = 640.0;
    assert!(engine.apply_remote_patch(&patch(&[theirs])));

    let frame = get(&engine, "one");
    assert_eq!(frame.name.as_deref(), Some("Opening"));
    assert_close(frame.x, 640.0);
    assert_eq!(
        frame.sound.as_deref(),
        Some(SOUND),
        "the voice was lost to a rename"
    );
}

#[test]
fn a_new_take_is_never_given_the_old_takes_sound() {
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    // Recorded again by a peer; the new sound is still on its way.
    assert!(engine.apply_remote_patch(&patch(&[narrated("one", take("t2", 1800), None, 2)])));
    let frame = get(&engine, "one");
    assert_eq!(
        frame.sound, None,
        "the first take's sound would be played as the second, at the second's length"
    );
    assert_eq!(
        plan_of(&engine, "one").voice,
        None,
        "nothing to play until it comes"
    );
    assert_close(plan_of(&engine, "one").hold_ms, 1800.0 + VOICE_TAIL_MS);

    // And a voice taken away by a peer takes the sound here with it.
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    let mut silent = frame_with_version("one", 2);
    silent.scene = None;
    assert!(engine.apply_remote_patch(&patch(&[silent])));
    assert_eq!(get(&engine, "one").sound, None);
}

fn frame_with_version(id: &str, version: u32) -> DrawElement {
    let mut element = frame(id, 0.0);
    element.version = version;
    element.version_nonce = 7;
    element
}

#[test]
fn a_copy_with_the_sound_fills_in_one_that_arrived_without() {
    // The edit that named the take came by the live link; the sound comes after it, from
    // the stored copy, at the very same stamp.
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), None, 3)]);
    assert_eq!(plan_of(&engine, "one").voice, None);
    assert!(engine.apply_remote_patch(&patch(&[narrated(
        "one",
        take("t1", 4200),
        Some(SOUND),
        3
    )])));
    assert_eq!(get(&engine, "one").sound.as_deref(), Some(SOUND));
    assert!(plan_of(&engine, "one").voice.is_some());

    // Renamed here before the sound came: the stored copy's is the older edit, and its
    // sound is still this take's. Only the sound is taken.
    let mut renamed = narrated("one", take("t1", 4200), None, 5);
    renamed.name = Some("Opening".into());
    let mut engine = engine_with_scene(vec![renamed]);
    assert!(engine.apply_remote_patch(&patch(&[narrated(
        "one",
        take("t1", 4200),
        Some(SOUND),
        3
    )])));
    let frame = get(&engine, "one");
    assert_eq!(
        frame.sound.as_deref(),
        Some(SOUND),
        "an older copy's sound was refused"
    );
    assert_eq!(
        frame.name.as_deref(),
        Some("Opening"),
        "and nothing else of it is taken"
    );
    assert_eq!(frame.version, 5);

    // Another take's sound at a tied stamp is not this scene's.
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), None, 3)]);
    assert!(!engine.apply_remote_patch(&patch(&[narrated(
        "one",
        take("t9", 4200),
        Some(OTHER_SOUND),
        3
    )])));
    assert_eq!(get(&engine, "one").sound, None);
}

#[test]
fn a_deleted_scene_keeps_no_sound() {
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    engine.select(vec!["one".into()]);
    engine.delete_selection();
    let tombstone = get(&engine, "one");
    assert!(tombstone.is_deleted);
    assert_eq!(
        tombstone.sound, None,
        "a tombstone carried the narration for good"
    );
    engine.undo();
    assert_eq!(
        get(&engine, "one").sound.as_deref(),
        Some(SOUND),
        "undo has its own copy"
    );
}

#[test]
fn a_narrated_scene_being_moved_is_streamed_without_its_sound() {
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    engine.select(vec!["one".into()]);
    // A frame is picked up by its edge.
    engine.begin_pointer(0.0, 300.0, false, false);
    engine.move_pointer(60.0, 340.0, false, false);
    let sent = engine.gesture_elements();
    assert_eq!(sent.len(), 1, "setup: the frame is being dragged");
    assert_eq!(
        sent[0].sound, None,
        "the narration went out twenty times a second"
    );
    assert!(
        sent[0]
            .scene
            .as_ref()
            .is_some_and(|scene| scene.voice.is_some()),
        "the small part still rides"
    );
    engine.end_pointer();
    assert_eq!(get(&engine, "one").sound.as_deref(), Some(SOUND));
}

#[test]
fn a_sound_an_older_page_dropped_is_put_back_and_only_there() {
    let mut engine = engine_with_scene(vec![
        narrated("one", take("t1", 4200), None, 1),
        frame("two", 1200.0),
        narrated("three", take("t3", 900), Some(SOUND), 1),
    ]);
    assert!(engine.restore_scene_sound("one", SOUND));
    assert_eq!(get(&engine, "one").sound.as_deref(), Some(SOUND));
    assert!(
        !engine.restore_scene_sound("two", SOUND),
        "no voice to put a sound under"
    );
    assert!(
        !engine.restore_scene_sound("three", OTHER_SOUND),
        "a scene that has its sound keeps it"
    );
    assert_eq!(get(&engine, "three").sound.as_deref(), Some(SOUND));
}

#[test]
fn a_cel_copied_from_a_narrated_frame_does_not_say_it_again() {
    let mut engine = engine_with_scene(vec![narrated("one", take("t1", 4200), Some(SOUND), 1)]);
    engine.select(vec!["one".into()]);
    let cel = engine.add_next_frame(true).expect("a cel");
    let copy = get(&engine, &cel);
    assert_eq!(copy.sound, None);
    assert_eq!(copy.scene.and_then(|scene| scene.voice), None);
    assert_eq!(get(&engine, "one").sound.as_deref(), Some(SOUND));
}

#[test]
fn a_voice_is_kept_inside_its_bounds() {
    let mut loud = take("t1", 4200);
    loud.gain = Some(5000);
    loud.from = Some(9000);
    loud.to = Some(100);
    let kept = loud.kept().expect("a voice");
    assert_eq!(kept.gain, Some(MAX_GAIN));
    assert_eq!((kept.from_ms(), kept.to_ms()), (4200, 4200));
    assert_eq!(kept.played_ms(), 0);

    let mut unity = take("t1", 4200);
    unity.gain = Some(UNITY_GAIN);
    assert_eq!(
        unity.kept().expect("a voice").gain,
        None,
        "100 % says nothing"
    );

    let long = take("t1", MAX_VOICE_MS + 5).kept().expect("a voice");
    assert_eq!(long.ms, MAX_VOICE_MS);
    assert!(take(&"x".repeat(MAX_VOICE_ID_CHARS + 1), 10)
        .kept()
        .is_none());
    assert!(is_sound(SOUND) && is_sound(OTHER_SOUND));
    assert!(
        !is_sound("data:audio/WEBM;base64,AAAA"),
        "the contract's pattern is lowercase"
    );
    assert!(
        !is_sound("data:audio/webm;base64,AA==="),
        "at most two pads"
    );
}

#[test]
fn an_edit_of_a_narrated_scene_and_a_step_of_undo_keep_no_copy_of_its_voice() {
    let mut engine = engine_with_scene(vec![narrated("one", take("take-1", 4000), Some(SOUND), 1)]);
    let bytes = |engine: &DrawEngine| {
        engine
            .scene_sound("one")
            .expect("the scene has its sound")
            .as_ptr()
    };
    let held = bytes(&engine);
    assert!(engine.set_scene_note("one", "Bonjour.", 1));
    assert_eq!(
        bytes(&engine),
        held,
        "a note typed on the scene made a second copy of its voice"
    );
    assert!(engine.set_film(Some(25), None));
    assert!(engine.trim_scene_voice("one", Some(500), None));
    assert_eq!(bytes(&engine), held, "a rate and a trim made more");
    engine.undo();
    engine.undo();
    engine.redo();
    assert_eq!(bytes(&engine), held, "undo's own steps hold copies");
}
