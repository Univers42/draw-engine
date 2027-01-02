//! A script made into scenes, and the one rule for how long a scene lasts.
//!
//! No oracle — Excalidraw has no scenes, no script and no timing. Two things are held
//! here. **What a script makes** (`engine/script.rs`): one frame a sentence at the shape
//! asked for, each with its sentence as its note and as a text inside it, its length
//! estimated from its words, all of it one step of undo. And **the length rule**
//! (`scene/length.rs`): a typed hold, else a voice, else the words, else the default —
//! with a board made before any of this playing exactly as it did, to the bit.

mod common;
use common::*;
use draw_engine::*;

/// Seven sentences, in French: what the roadmap's proof pastes. The count beside each is
/// its words as a person counts them ("C'est" is one), which is the host's to work out.
const SCRIPT: [(&str, u32); 7] = [
    ("Comment fait-on une carte de géographie ?", 6),
    ("D'abord, il faut mesurer le terrain.", 6),
    ("Des géomètres parcourent le pays avec leurs instruments, village après village, pendant des années.", 14),
    ("Ensuite, on dessine.", 3),
    ("Chaque route, chaque rivière et chaque maison reçoit son symbole.", 10),
    ("C'est long !", 2),
    ("Aujourd'hui, les satellites font ce travail en quelques heures, et la carte tient dans une poche.", 16),
];

fn script() -> Vec<ScriptLine> {
    SCRIPT
        .iter()
        .map(|(note, words)| ScriptLine {
            note: (*note).to_owned(),
            words: *words,
            name: None,
        })
        .collect()
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn children(engine: &DrawEngine, frame: &str) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted && element.frame_id.as_deref() == Some(frame))
        .collect()
}

fn plan_of(engine: &DrawEngine, frame: &str) -> ScenePlan {
    engine
        .scene_plan()
        .into_iter()
        .find(|scene| scene.frame_id == frame)
        .unwrap_or_else(|| panic!("no scene {frame}"))
}

/// An element's id, where it is, what it says and its timing as a scene.
type Content = (String, f64, f64, Option<String>, Option<SceneTiming>);

/// What each live element is, without the stamps an undo and a redo are right to move.
fn content(engine: &DrawEngine) -> Vec<Content> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .map(|element| {
            (
                element.id,
                element.x,
                element.y,
                element.text,
                element.scene,
            )
        })
        .collect()
}

/// The `scene` of element `id`, as it is written in the document `json`.
fn written_scene(json: &str, id: &str) -> serde_json::Value {
    let document: serde_json::Value = serde_json::from_str(json).expect("a JSON document");
    document["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|element| element["id"] == id)
        .expect("the frame")["scene"]
        .clone()
}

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

fn inside(mut element: DrawElement, id: &str, frame: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(frame.into());
    element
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
    inside(element, id, frame)
}

#[test]
fn a_seven_sentence_script_becomes_seven_vertical_scenes_each_holding_its_sentence() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Vertical, &script(), None);
    assert_eq!(made.len(), 7, "a scene a sentence");

    // In order: as they were said, as the board lists them, and as they are played.
    let frames: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|element| element.kind == DrawElementType::Frame)
        .collect();
    assert_eq!(
        frames.iter().map(|frame| &frame.id).collect::<Vec<_>>(),
        made.iter().collect::<Vec<_>>()
    );
    let ordered = engine.get_scene();
    assert_eq!(
        scene_order(ordered.iter()),
        made.iter().map(String::as_str).collect::<Vec<_>>(),
        "played in the order of the script"
    );
    let mut selected = engine.get_selection();
    selected.sort_unstable();
    let mut sorted = made.clone();
    sorted.sort_unstable();
    assert_eq!(selected, sorted, "and they are what is selected");

    for ((note, words), id) in SCRIPT.iter().zip(&made) {
        let frame = get(&engine, id);
        assert_close(frame.width, 1080.0);
        assert_close(frame.height, 1920.0);
        let timing = frame
            .scene
            .as_ref()
            .expect("a scene from a script is timed");
        assert_eq!(
            timing.note.as_deref(),
            Some(*note),
            "its note is its sentence"
        );
        assert_eq!(
            timing.target,
            Some((words * 400).max(2000)),
            "{note}: max(2 s, words × 0.4 s)"
        );
        assert_eq!(timing.hold, None, "nobody typed a hold");

        // And it holds the sentence as a text: a caption of its own, inside it.
        let held = children(&engine, id);
        assert_eq!(held.len(), 1, "{note}: one thing in the scene");
        let caption = &held[0];
        assert_eq!(caption.kind, DrawElementType::Text);
        assert_eq!(caption.original_text.as_deref(), Some(*note));
        assert_eq!(
            caption.text.as_deref().map(|text| text.replace('\n', " ")),
            Some((*note).to_owned()),
            "wrapped, and not a word of it changed"
        );
        assert_close(caption.width, frame.width * CAPTION_WIDTH);
        assert_close(caption.x + caption.width / 2.0, frame.x + frame.width / 2.0);
        assert_close(
            caption.y + caption.height,
            frame.y + frame.height * (1.0 - CAPTION_FOOT),
        );
        assert!(
            caption.y > frame.y && caption.x > frame.x,
            "{note}: the caption is inside its scene"
        );
        assert_eq!(caption.font_size, Some(CAPTION_FONT_SIZE));
        for line in caption.text.as_deref().unwrap_or("").split('\n') {
            assert!(
                measure_text(line, CAPTION_FONT_SIZE).0 <= caption.width,
                "no line of the caption is wider than it: {line}"
            );
        }
    }
    // The targets, said outright: 6, 6, 14, 3, 10, 2 and 16 words.
    assert_eq!(
        made.iter()
            .map(|id| get(&engine, id).scene.and_then(|scene| scene.target))
            .collect::<Vec<_>>(),
        [2400, 2400, 5600, 2000, 4000, 2000, 6400].map(Some)
    );
}

#[test]
fn the_three_shapes_are_frames_of_their_own_proportions_and_nothing_is_stored_of_them() {
    for (shape, width, height) in [
        (SceneShape::Landscape, 1920.0, 1080.0),
        (SceneShape::Vertical, 1080.0, 1920.0),
        (SceneShape::Square, 1080.0, 1080.0),
    ] {
        assert_eq!(shape.size(), (width, height));
        let mut engine = engine_with_measure(Vec::new());
        let made = engine.add_scenes(shape, &script()[..2], None);
        for id in &made {
            let frame = get(&engine, id);
            assert_close(frame.width, width);
            assert_close(frame.height, height);
        }
        assert!(
            !engine.export_json().contains("shape"),
            "a frame's shape is its own proportions"
        );
    }
}

#[test]
fn one_undo_takes_all_of_it_away_and_one_redo_puts_it_back() {
    let mut engine = engine_with_measure(vec![box_at(0.0, 0.0, 200.0, 100.0)]);
    let before = engine.export_json();
    let made = engine.add_scenes(SceneShape::Vertical, &script(), None);
    assert_eq!(made.len(), 7);
    assert_eq!(engine.get_scene().len(), 15, "seven frames, seven captions");
    let after = content(&engine);

    engine.undo();
    assert_eq!(
        engine.export_json(),
        before,
        "one undo, and the board is as it was"
    );
    engine.redo();
    assert_eq!(content(&engine), after, "one redo, and all of it is back");
    assert_eq!(after.len(), 15);
}

#[test]
fn the_length_rule_is_a_typed_hold_then_a_voice_then_the_words_then_the_default() {
    let drawing = 1500.0;
    let nothing = LengthSays::default();
    assert_eq!(nothing.source(), LengthFrom::Default);
    assert_eq!(nothing.hold_after(drawing), DEFAULT_HOLD_MS);

    // Its words: the scene lasts its target, and never less than its drawing.
    let words = LengthSays {
        target: Some(4000.0),
        ..nothing
    };
    assert_eq!(words.source(), LengthFrom::Words);
    assert_close(drawing + words.hold_after(drawing), 4000.0);
    assert_close(words.hold_after(6000.0), 0.0);

    // A voice: as long as it and 0.3 s more, and never less than its drawing. It comes
    // before the words: the sentence as she said it, not as it was counted.
    let voice = LengthSays {
        voice: Some(5200.0),
        ..words
    };
    assert_eq!(voice.source(), LengthFrom::Voice);
    assert_close(drawing + voice.hold_after(drawing), 5200.0 + VOICE_TAIL_MS);
    assert_close(voice.hold_after(9000.0), 0.0);

    // A hold she typed: the drawing and then that hold, whatever else the scene says —
    // and handed back as it is stored, not through a sum that could lose a bit of it.
    let typed = LengthSays {
        hold: Some(2400.0),
        ..voice
    };
    assert_eq!(typed.source(), LengthFrom::Hold);
    for drawing in [
        0.0,
        0.1,
        1_979.999_999_999_999_8,
        4_374.061_845_537_547,
        1.0e20,
    ] {
        assert_eq!(typed.hold_after(drawing).to_bits(), 2400.0_f64.to_bits());
    }
}

#[test]
fn a_scene_from_a_script_lasts_what_its_words_say_and_never_less_than_its_drawing() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Landscape, &script(), None);
    for ((note, words), id) in SCRIPT.iter().zip(&made) {
        let plan = plan_of(&engine, id);
        assert!(plan.draw_ms > 0.0, "{note}: its caption is written in");
        assert_close(
            plan.draw_ms + plan.hold_ms,
            f64::from((words * 400).max(2000)),
        );
    }

    // A scene with more to draw than its sentence takes to say ends with its drawing.
    let short = &made[5];
    let mut elements = engine.get_scene();
    for index in 0..6 {
        let mut long = stroke(&format!("line-{index}"), short, 2000.0);
        long.x = get(&engine, short).x + 20.0;
        long.y = get(&engine, short).y + 40.0 + f64::from(index) * 30.0;
        elements.push(long);
    }
    engine.set_scene(Scene::new(elements));
    let plan = plan_of(&engine, short);
    assert!(plan.draw_ms > 2000.0, "six long lines outlast two words");
    assert_close(plan.hold_ms, 0.0);
}

#[test]
fn a_board_made_before_plays_to_the_bit_as_it_did_and_is_written_as_it_was() {
    // Every kind of scene there was: one that says nothing, one with a typed hold, a
    // flipbook's cel, and one that only says how it gives way.
    let mut held = frame("held", 1200.0);
    held.scene = Some(SceneTiming {
        hold: Some(2400),
        ..SceneTiming::default()
    });
    let mut cel = frame("cel", 2400.0);
    cel.scene = Some(SceneTiming {
        hold: Some(CEL_HOLD_MS),
        transition: Some(SceneTransition::Cut),
        instant: Some(true),
        after: Some("held".into()),
        ..SceneTiming::default()
    });
    let mut cut = frame("cut", 3600.0);
    cut.scene = Some(SceneTiming {
        transition: Some(SceneTransition::Cut),
        ..SceneTiming::default()
    });
    let elements = vec![
        frame("plain", 0.0),
        stroke("a", "plain", 731.0),
        inside(box_at(40.0, 300.0, 120.0, 80.0), "b", "plain"),
        held,
        stroke("c", "held", 333.3),
        cel,
        inside(box_at(2440.0, 40.0, 100.0, 80.0), "d", "cel"),
        cut,
    ];
    let engine = engine_with_scene(elements.clone());

    for scene in engine.scene_plan() {
        let frame = get(&engine, &scene.frame_id);
        let drawing = cues_end(&scene_cues(elements.iter(), &scene.frame_id));
        assert_eq!(scene.draw_ms.to_bits(), drawing.to_bits());
        assert_eq!(
            scene.hold_ms.to_bits(),
            resolved_hold_ms(&frame).to_bits(),
            "{}: the hold it always had",
            scene.frame_id
        );
    }
    let holds: Vec<f64> = engine
        .scene_plan()
        .iter()
        .map(|scene| scene.hold_ms)
        .collect();
    assert_eq!(holds, [1200.0, 2400.0, 125.0, 1200.0]);

    // Written as it was: the same document after a load, character for character, and
    // not one of the new words in it.
    let written = engine.export_json();
    let mut again = DrawEngine::new();
    assert!(again.load_scene(&written));
    assert_eq!(again.export_json(), written);
    for word in ["\"note\"", "\"target\"", "\"voice\""] {
        assert!(!written.contains(word), "{word} on a board that has none");
    }
    assert_eq!(written_scene(&written, "plain"), serde_json::Value::Null);
    assert_eq!(
        written_scene(&written, "held"),
        serde_json::json!({ "hold": 2400 })
    );
    assert_eq!(
        written_scene(&written, "cel"),
        serde_json::json!({ "hold": 125, "transition": "cut", "instant": true, "after": "held" })
    );
    assert_eq!(
        written_scene(&written, "cut"),
        serde_json::json!({ "transition": "cut" })
    );
}

#[test]
fn the_sentence_and_its_length_are_on_the_wire_as_the_contract_spells_them() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Square, &script()[3..4], None);
    let json = engine.export_json();
    assert_eq!(
        written_scene(&json, &made[0]),
        serde_json::json!({ "note": "Ensuite, on dessine.", "target": 2000 })
    );

    let mut again = DrawEngine::new();
    assert!(again.load_scene(&json));
    let frame = get(&again, &made[0]);
    assert_eq!(
        frame.scene,
        Some(SceneTiming {
            note: Some("Ensuite, on dessine.".into()),
            target: Some(2000),
            ..SceneTiming::default()
        })
    );
}

#[test]
fn a_typed_hold_comes_before_the_words_and_letting_it_go_gives_them_back() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Landscape, &script(), None);
    let scene = made[2].clone();
    engine.select(vec![scene.clone()]);

    let facts = engine.selection_style().scene.expect("a frame is selected");
    assert_eq!(facts.from, Some(LengthFrom::Words));
    assert_eq!(facts.without_hold, None, "no hold typed, none to let go");
    assert_eq!(facts.length, Some(5600));
    assert_eq!(facts.frame_id.as_deref(), Some(scene.as_str()));
    let drawing = plan_of(&engine, &scene).draw_ms;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let left = (5600.0 - drawing).round() as u32;
    assert_eq!(facts.hold, Some(left), "the hold shown is the hold played");

    engine.set_scene_timing(Some(3000), None);
    let facts = engine.selection_style().scene.expect("still selected");
    assert_eq!(facts.from, Some(LengthFrom::Hold));
    assert_eq!(
        facts.without_hold,
        Some(LengthFrom::Words),
        "and its words are still under the hold"
    );
    assert_eq!(facts.hold, Some(3000));
    assert_close(plan_of(&engine, &scene).hold_ms, 3000.0);
    assert_close(
        f64::from(facts.length.expect("one scene")),
        (drawing + 3000.0).round(),
    );
    let timing = get(&engine, &scene).scene.expect("timed");
    assert_eq!(
        timing.target,
        Some(5600),
        "the estimate is kept under the hold"
    );

    engine.clear_scene_hold();
    let facts = engine.selection_style().scene.expect("still selected");
    assert_eq!(facts.from, Some(LengthFrom::Words));
    assert_eq!(facts.length, Some(5600));
    assert_eq!(
        get(&engine, &scene).scene.and_then(|timing| timing.hold),
        None
    );

    // One step each: the hold comes back, then goes.
    engine.undo();
    assert_eq!(
        get(&engine, &scene).scene.and_then(|timing| timing.hold),
        Some(3000)
    );
    engine.undo();
    assert_eq!(
        get(&engine, &scene).scene.and_then(|timing| timing.hold),
        None
    );

    // Two scenes selected: no one frame, and a length only if they share it.
    engine.select(vec![made[0].clone(), made[1].clone()]);
    let facts = engine.selection_style().scene.expect("frames are selected");
    assert_eq!(facts.frame_id, None);
    assert_eq!(facts.length, Some(2400));
    engine.select(vec![made[0].clone(), made[2].clone()]);
    assert_eq!(
        engine
            .selection_style()
            .scene
            .and_then(|facts| facts.length),
        None
    );
}

#[test]
fn letting_a_hold_go_on_a_scene_with_no_words_is_the_default_again() {
    let mut engine = engine_with_scene(vec![frame("plain", 0.0)]);
    engine.select(vec!["plain".into()]);
    engine.set_scene_timing(Some(4000), None);
    assert_close(plan_of(&engine, "plain").hold_ms, 4000.0);
    assert_eq!(
        engine
            .selection_style()
            .scene
            .and_then(|facts| facts.without_hold),
        None,
        "nothing but the default under this hold: nothing to offer"
    );
    engine.clear_scene_hold();
    assert_eq!(get(&engine, "plain").scene, None, "nothing left to store");
    assert_close(plan_of(&engine, "plain").hold_ms, DEFAULT_HOLD_MS);
    // And with no hold to let go, nothing is done: no step is taken.
    let before = engine.export_json();
    engine.clear_scene_hold();
    assert_eq!(engine.export_json(), before);
}

#[test]
fn a_reworded_sentence_changes_the_note_and_the_length_in_one_step() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Landscape, &script(), None);
    let scene = &made[3];
    let caption = children(&engine, scene)[0].clone();

    assert!(engine.set_scene_note(scene, "  Ensuite, on dessine la carte à la main.  ", 8));
    let timing = get(&engine, scene).scene.expect("timed");
    assert_eq!(
        timing.note.as_deref(),
        Some("Ensuite, on dessine la carte à la main."),
        "trimmed"
    );
    assert_eq!(timing.target, Some(3200));
    let reworded = children(&engine, scene)[0].clone();
    assert_eq!(
        reworded.original_text.as_deref(),
        Some("Ensuite, on dessine la carte à la main."),
        "the caption that said the old sentence says the new one"
    );
    assert_close(reworded.y + reworded.height, caption.y + caption.height);
    assert_close(
        reworded.x + reworded.width / 2.0,
        caption.x + caption.width / 2.0,
    );
    assert!(
        !engine.set_scene_note(scene, "Ensuite, on dessine la carte à la main.", 8),
        "the same sentence again changes nothing"
    );

    engine.undo();
    let timing = get(&engine, scene).scene.expect("timed");
    assert_eq!(timing.note.as_deref(), Some("Ensuite, on dessine."));
    assert_eq!(timing.target, Some(2000));
    assert_eq!(
        children(&engine, scene)[0].original_text,
        caption.original_text,
        "in the same step"
    );

    // No sentence: no note and no estimate, and with nothing else said, nothing stored.
    assert!(engine.set_scene_note(scene, "   ", 0));
    assert_eq!(get(&engine, scene).scene, None);
    assert_close(plan_of(&engine, scene).hold_ms, DEFAULT_HOLD_MS);

    assert!(!engine.set_scene_note("nobody", "A sentence.", 2));
    assert!(
        !engine.set_scene_note(&caption.id, "A sentence.", 2),
        "a text is no scene"
    );
}

#[test]
fn a_caption_she_has_made_her_own_is_not_reworded_with_its_sentence() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Landscape, &script(), None);
    let said = |engine: &DrawEngine, scene: &str| children(engine, scene)[0].original_text.clone();
    // Reworded on the board: it is another text now, whatever becomes of the sentence.
    let own = children(&engine, &made[0])[0].id.clone();
    engine.set_element_text(&own, "Une carte !");
    assert!(engine.set_scene_note(&made[0], "Autre chose.", 2));
    assert_eq!(said(&engine, &made[0]).as_deref(), Some("Une carte !"));

    // Locked: nothing changes what she has locked.
    let locked = children(&engine, &made[1])[0].id.clone();
    engine.select(vec![locked]);
    engine.toggle_lock_selection();
    assert!(engine.set_scene_note(&made[1], "Autre chose.", 2));
    assert_eq!(said(&engine, &made[1]).as_deref(), Some(SCRIPT[1].0));

    // A sentence taken away takes no text off the board.
    assert!(engine.set_scene_note(&made[2], "", 0));
    assert_eq!(said(&engine, &made[2]).as_deref(), Some(SCRIPT[2].0));

    // And another scene's caption, though it says the same, is another scene's.
    assert!(engine.set_scene_note(&made[3], SCRIPT[4].0, 10));
    assert!(engine.set_scene_note(&made[3], "Seulement ici.", 2));
    assert_eq!(said(&engine, &made[4]).as_deref(), Some(SCRIPT[4].0));
    assert_eq!(said(&engine, &made[3]).as_deref(), Some("Seulement ici."));
}

#[test]
fn new_scenes_go_under_what_is_there_and_after_the_scenes_the_path_has_placed() {
    let mut first = frame("first", 0.0);
    first.path_step = Some(1);
    let mut second = frame("second", 1200.0);
    second.path_step = Some(0);
    let loose = box_at(-300.0, 900.0, 200.0, 100.0);
    let mut engine = engine_with_measure(vec![first, second, loose]);
    let made = engine.add_scenes(SceneShape::Landscape, &script()[..3], None);

    let old: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|element| !made.contains(&element.id) && element.frame_id.is_none())
        .collect();
    let lowest = old
        .iter()
        .map(|element| element.y + element.height)
        .fold(f64::MIN, f64::max);
    for id in &made {
        let frame = get(&engine, id);
        assert!(frame.y >= lowest + SCENE_GAP, "under everything there was");
        assert!(frame.x >= -300.0, "from its left edge");
    }
    assert_eq!(
        made.iter()
            .map(|id| get(&engine, id).path_step)
            .collect::<Vec<_>>(),
        [Some(2), Some(3), Some(4)]
    );
    let ordered = engine.get_scene();
    let mut order = vec!["second", "first"];
    order.extend(made.iter().map(String::as_str));
    assert_eq!(scene_order(ordered.iter()), order);

    // With no path, none is made up: the order the frames were made in is the order.
    let mut engine = engine_with_measure(vec![frame("only", 0.0)]);
    let made = engine.add_scenes(SceneShape::Landscape, &script()[..2], None);
    assert!(made.iter().all(|id| get(&engine, id).path_step.is_none()));
    let ordered = engine.get_scene();
    assert_eq!(
        scene_order(ordered.iter()),
        ["only", made[0].as_str(), made[1].as_str()]
    );
}

#[test]
fn a_sheet_of_scenes_is_about_as_wide_as_it_is_tall_and_no_two_scenes_touch() {
    assert_eq!(scenes_a_row(1, SceneShape::Landscape), 1);
    assert_eq!(scenes_a_row(7, SceneShape::Landscape), 2);
    assert_eq!(scenes_a_row(7, SceneShape::Vertical), 4);
    assert_eq!(scenes_a_row(7, SceneShape::Square), 3);
    assert_eq!(scenes_a_row(36, SceneShape::Landscape), 5);
    assert_eq!(scenes_a_row(0, SceneShape::Square), 1);

    for shape in [
        SceneShape::Landscape,
        SceneShape::Vertical,
        SceneShape::Square,
    ] {
        let places = scene_places(7, shape, 100.0, -50.0);
        assert_eq!(places.len(), 7);
        assert_close(places[0].x, 100.0);
        assert_close(places[0].y, -50.0);
        let columns = scenes_a_row(7, shape);
        // Left to right, then down: the order they are read in.
        assert_close(places[1].x, 100.0 + shape.size().0 + SCENE_GAP);
        assert_close(places[columns].x, 100.0);
        assert_close(places[columns].y, -50.0 + shape.size().1 + SCENE_GAP);
        for (index, one) in places.iter().enumerate() {
            for other in &places[index + 1..] {
                let apart = one.x + one.width <= other.x
                    || other.x + other.width <= one.x
                    || one.y + one.height <= other.y
                    || other.y + other.height <= one.y;
                assert!(apart, "two scenes of a sheet overlap");
            }
        }
    }
}

#[test]
fn a_length_from_words_is_never_under_two_seconds_nor_over_the_longest_hold() {
    assert_eq!(target_ms(0), 2000);
    assert_eq!(target_ms(5), 2000);
    assert_eq!(target_ms(6), 2400);
    assert_eq!(target_ms(20), 8000);
    assert_eq!(target_ms(150), 60_000, "a hundred and fifty words a minute");
    assert_eq!(target_ms(u32::MAX), MAX_HOLD_MS);
}

#[test]
fn empty_lines_make_no_scene_a_name_is_kept_and_a_script_has_a_most() {
    let mut engine = engine_with_measure(Vec::new());
    let named = |note: &str, name: Option<&str>| ScriptLine {
        note: note.into(),
        words: 2,
        name: name.map(str::to_owned),
    };
    let made = engine.add_scenes(
        SceneShape::Square,
        &[
            named("  ", None),
            named("Bonjour le monde.", Some("  Bonjour le monde  ")),
            named("", Some("Nothing")),
            named("Au revoir.", Some("   ")),
        ],
        None,
    );
    assert_eq!(made.len(), 2);
    assert_eq!(
        get(&engine, &made[0]).name.as_deref(),
        Some("Bonjour le monde")
    );
    assert_eq!(
        get(&engine, &made[1]).name.as_deref(),
        Some("Frame 1"),
        "a blank name is the default one"
    );

    // Nothing at all: nothing done, and no step taken.
    let before = engine.export_json();
    assert!(engine
        .add_scenes(SceneShape::Square, &[named(" ", None)], None)
        .is_empty());
    assert!(engine.add_scenes(SceneShape::Square, &[], None).is_empty());
    assert_eq!(engine.export_json(), before);

    let many: Vec<ScriptLine> = (0..MAX_SCRIPT_SCENES + 25)
        .map(|index| named(&format!("Sentence {index}."), None))
        .collect();
    let mut engine = engine_with_measure(Vec::new());
    assert_eq!(
        engine.add_scenes(SceneShape::Landscape, &many, None).len(),
        MAX_SCRIPT_SCENES
    );
}

#[test]
fn a_sentence_is_cut_to_what_a_text_may_hold_and_never_inside_a_character() {
    assert_eq!(within_units("abc", 10), "abc");
    assert_eq!(within_units("abcdef", 4), "abcd");
    // An emoji is two units: it is kept whole or left out.
    assert_eq!(within_units("ab🙂cd", 3), "ab");
    assert_eq!(within_units("ab🙂cd", 4), "ab🙂");
    assert_eq!(within_units("été", 2), "ét");

    let long = "é".repeat(MAX_NOTE_UNITS + 40);
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(
        SceneShape::Landscape,
        &[ScriptLine {
            note: long,
            words: 1,
            name: None,
        }],
        None,
    );
    let note = get(&engine, &made[0]).scene.and_then(|scene| scene.note);
    assert_eq!(
        note.map(|note| note.encode_utf16().count()),
        Some(MAX_NOTE_UNITS)
    );
}

/// The scene's name goes with its sentence when the caller says it does, in the same step;
/// left out, it stays. What is told of the caption is what the board then shows.
#[test]
fn a_reworded_scene_takes_its_new_name_in_the_same_step_and_says_what_its_caption_did() {
    let mut engine = engine_with_measure(Vec::new());
    let script: Vec<ScriptLine> = script()
        .into_iter()
        .map(|line| ScriptLine {
            name: Some(format!("{}…", &line.note[..3])),
            ..line
        })
        .collect();
    let made = engine.add_scenes(SceneShape::Landscape, &script, None);
    let name = |engine: &DrawEngine, scene: &str| get(engine, scene).name;
    let said = |engine: &DrawEngine, scene: &str| children(engine, scene)[0].original_text.clone();

    let was = name(&engine, &made[3]);
    let after = engine.reword_scene(&made[3], "On la dessine.", 3, Some("  On la dessine. "));
    assert_eq!(
        name(&engine, &made[3]).as_deref(),
        Some("On la dessine."),
        "trimmed"
    );
    let follows = said(&engine, &made[3]).as_deref() == Some("On la dessine.");
    assert_eq!(after == Some(CaptionAfter::Followed), follows);
    assert_ne!(after, Some(CaptionAfter::Own), "it said the old sentence");
    engine.undo();
    assert_eq!(name(&engine, &made[3]), was, "one step");
    assert_eq!(
        get(&engine, &made[3]).scene.unwrap().note.as_deref(),
        Some("Ensuite, on dessine.")
    );

    // A name she typed: the caller gives none, and an empty one is none.
    for given in [None, Some("  ")] {
        let note = format!("Autre chose, {given:?}.");
        assert!(engine.reword_scene(&made[0], &note, 2, given).is_some());
        assert_eq!(name(&engine, &made[0]).as_deref(), Some("Com…"));
    }
    // Longer than a name is kept.
    let long = "é".repeat(200);
    engine.reword_scene(&made[0], "Encore.", 1, Some(&long));
    assert_eq!(
        name(&engine, &made[0]).unwrap().chars().count(),
        MAX_SCENE_NAME_CHARS
    );

    // Hers: reworded by hand, or locked.
    let own = children(&engine, &made[1])[0].id.clone();
    engine.set_element_text(&own, "Une carte !");
    assert_eq!(
        engine.reword_scene(&made[1], "Autre chose.", 2, None),
        Some(CaptionAfter::Own)
    );
    assert_eq!(said(&engine, &made[1]).as_deref(), Some("Une carte !"));
    let locked = children(&engine, &made[2])[0].id.clone();
    engine.select(vec![locked]);
    engine.toggle_lock_selection();
    assert_eq!(
        engine.reword_scene(&made[2], "Autre chose.", 2, None),
        Some(CaptionAfter::Own)
    );
    assert_eq!(said(&engine, &made[2]).as_deref(), Some(SCRIPT[2].0));

    // Deleted: it does not come back, and there is nothing to tell. Nor is there of a
    // sentence taken away, or of a scene's first.
    let gone = children(&engine, &made[4])[0].id.clone();
    engine.select(vec![gone]);
    engine.delete_selection();
    let untold = Some(CaptionAfter::Untold);
    assert_eq!(
        engine.reword_scene(&made[4], "Autre chose.", 2, None),
        untold
    );
    assert!(children(&engine, &made[4]).is_empty());
    assert_eq!(engine.reword_scene(&made[5], "", 0, None), untold);
    assert_eq!(engine.reword_scene(&made[5], "Court.", 1, None), untold);
    assert_eq!(engine.reword_scene(&made[5], "Court.", 1, Some("X")), None);
}

#[test]
fn a_sentence_cut_short_right_after_a_space_still_finds_its_caption() {
    let mut engine = engine_with_measure(Vec::new());
    let long = format!("{} b", "a".repeat(MAX_NOTE_UNITS - 1));
    let made = engine.add_scenes(
        SceneShape::Landscape,
        &[ScriptLine {
            note: long,
            words: 2,
            name: None,
        }],
        None,
    );
    assert!(engine.set_scene_note(&made[0], "Plus court.", 2));
    let caption = children(&engine, &made[0]).remove(0);
    assert!(
        caption.original_text.as_deref() == Some("Plus court."),
        "the caption says the old sentence still"
    );
}

#[test]
fn a_caption_taller_than_its_scene_shrinks_onto_the_foot_it_stood_on() {
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(
        SceneShape::Landscape,
        &[ScriptLine {
            note: ["ligne"; 30].join("\n"),
            words: 30,
            name: None,
        }],
        None,
    );
    let frame = get(&engine, &made[0]);
    let before = children(&engine, &made[0]).remove(0);
    assert!(
        before.y + before.height / 2.0 < frame.y + frame.height / 2.0,
        "its middle is in the upper half, though it stands at the foot"
    );
    assert!(engine.set_scene_note(&made[0], "Une ligne.", 2));
    let after = get(&engine, &before.id);
    assert_close(after.y + after.height, before.y + before.height);
    assert!(after.y > frame.y, "above the picture, at {}", after.y);
}

#[test]
fn new_scenes_of_a_video_come_after_its_own_scenes_whatever_the_rest_of_the_board_has_placed() {
    let mut own = frame("own", 0.0);
    own.film = Some("Deck".into());
    own.path_step = Some(3);
    let mut engine = engine_with_measure(vec![own, frame("other", 500.0)]);
    let made = engine.add_scenes(SceneShape::Square, &script()[..1], Some("Deck"));
    assert_eq!(get(&engine, &made[0]).path_step, Some(4));
}

#[test]
fn the_first_scenes_of_a_new_video_are_numbered_from_nought() {
    let mut engine = engine_with_measure(vec![frame("other", 0.0)]);
    let made = engine.add_scenes(SceneShape::Square, &script()[..2], Some(" Deck "));
    for (i, id) in made.iter().enumerate() {
        let frame = get(&engine, id);
        assert_eq!(frame.path_step, Some(i as u32));
        assert_eq!(frame.film.as_deref(), Some("Deck"));
    }
    assert_eq!(made.len(), 2);
}

#[test]
fn one_undo_takes_back_the_scenes_and_the_video_they_made() {
    let mut engine = engine_with_measure(vec![]);
    let made = engine.add_scenes(SceneShape::Square, &script()[..2], Some("Deck"));
    assert_eq!(made.len(), 2);
    engine.undo();
    assert!(engine.get_scene().iter().all(|el| el.is_deleted));
}
