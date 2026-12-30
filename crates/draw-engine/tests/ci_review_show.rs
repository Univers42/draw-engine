//! What is shown, and when: a label's stay is its shape's; the panel says the hold and the
//! length a scene is played with; scenes made of a script come after every scene there is,
//! and each keeps its sentence; a hold of 1.2 s that was typed is a hold that was typed; a
//! picture smaller than a hundredth of a unit is uncovered as any other; no more pictures
//! are decoding at once than may be; and a thumbnail part-way knows what it is a picture of.

mod common;
use common::*;
use draw_engine::render::path_data::uncovered_clips;
use draw_engine::render::reveal::scribble;
use draw_engine::scene::rig::{Act, ACTED_HOLD_MS};
use draw_engine::*;

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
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

fn plan_of(engine: &DrawEngine, frame: &str) -> ScenePlan {
    engine
        .scene_plan()
        .into_iter()
        .find(|scene| scene.frame_id == frame)
        .unwrap_or_else(|| panic!("no scene {frame}"))
}

fn line(note: &str, words: u32) -> ScriptLine {
    ScriptLine {
        note: note.into(),
        words,
        name: None,
    }
}

// --- A label's stay is its shape's -------------------------------------------------------

/// Two scenes, one after the other; in the first a box with words written on it.
fn labelled() -> Vec<DrawElement> {
    let mut shape = inside(box_at(40.0, 40.0, 200.0, 100.0), "shape", "one");
    shape.bound_text_id = Some("label".into());
    let mut label = inside(text_at(60.0, 60.0, 100.0, 25.0), "label", "one");
    label.text = Some("Hi".into());
    label.container_id = Some("shape".into());
    vec![frame("one", 0.0), shape, label, frame("two", 1200.0)]
}

#[test]
fn a_stay_set_on_a_label_is_its_shape_s_and_both_leave_after_it() {
    let mut engine = engine_with_scene(labelled());
    engine.select(vec!["label".into()]);
    engine.set_stays(Some(120));
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::All(Some(120)),
        "the panel shows what was set"
    );

    let drawn = plan_of(&engine, "one").draw_ms;
    engine.set_playback("one", drawn + 121.0);
    for id in ["shape", "label"] {
        assert_eq!(
            engine.playback_reveal().get(id).map(|r| r.progress),
            Some(0.0),
            "{id}: gone 120 ms after it arrived, as the panel says"
        );
    }
    engine.clear_playback();
    assert_eq!(get(&engine, "label").leave, None, "kept on the shape alone");

    // The shape selected says the same, and one undo takes it back.
    engine.select(vec!["shape".into()]);
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::All(Some(120))
    );
    engine.undo();
    assert_eq!(get(&engine, "shape").leave, None);
}

#[test]
fn an_entrance_and_a_motion_set_on_a_label_are_its_shape_s_too() {
    let mut engine = engine_with_scene(labelled());
    engine.select(vec!["label".into()]);
    engine.set_entrance(Some(EnterKind::Pop), None, None);
    let cues = scene_cues(engine.get_scene().iter(), "one");
    assert!(
        cues.iter().all(|cue| cue.kind == EnterKind::Pop),
        "what the panel shows pressed is how it comes in: {cues:?}"
    );
    engine.set_motion(Some(MotionKind::Sway), None, None, None);
    assert_eq!(
        engine.selection_style().enter.expect("facts").motion,
        Some(MotionKind::Sway)
    );
    engine.set_playback("one", 5000.0);
    assert!(engine.moving_now(), "and it moves");
    engine.clear_playback();
    assert!(engine.add_act().is_some());
    assert_eq!(
        get(&engine, "shape").acts.map(|acts| acts.len()),
        Some(1),
        "an act as well: a label on its own never acts"
    );
}

#[test]
fn a_stay_a_board_already_has_on_a_label_does_not_take_the_words_off_a_shape_that_stays() {
    let mut elements = labelled();
    elements[2].leave = Some(Leave::after(120));
    let mut engine = engine_with_scene(elements);
    engine.set_playback("two", 0.0);
    assert_eq!(
        engine.playback_reveal().get("label"),
        None,
        "its shape is still there, and so are its words"
    );
}

// --- The panel says what is played ---------------------------------------------------------

#[test]
fn the_panel_s_hold_and_length_are_the_ones_the_scene_is_played_with() {
    let mut walker = inside(box_at(200.0, 0.0, 100.0, 80.0), "b", "one");
    walker.acts = Some(vec![Act {
        over: Some(2000.0),
        dx: Some(300.0),
        ..Act::new(1000.0)
    }]);
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a", "one"),
        walker,
    ]);
    engine.select(vec!["one".into()]);
    let plan = plan_of(&engine, "one");
    assert_close(plan.hold_ms, 3000.0 + ACTED_HOLD_MS);
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(
        (facts.hold.map(f64::from), facts.length.map(f64::from)),
        (Some(plan.hold_ms), Some(plan.draw_ms + plan.hold_ms)),
        "the row says another hold and length than the scene is played with"
    );

    assert_eq!(
        facts.from,
        Some(LengthFrom::Acts),
        "and why it is that long"
    );

    // A hold she typed is shown as she typed it; how long the scene lasts is still true.
    engine.set_scene_timing(Some(200), None);
    let plan = plan_of(&engine, "one");
    assert_close(plan.hold_ms, 3000.0 + ACTED_HOLD_MS);
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(facts.hold, Some(200));
    assert_eq!(
        facts.length.map(f64::from),
        Some(plan.draw_ms + plan.hold_ms)
    );
    assert_eq!(facts.from, Some(LengthFrom::Acts));

    // One long enough for the act is the reason again.
    engine.set_scene_timing(Some(9000), None);
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(
        (facts.hold, facts.from),
        (Some(9000), Some(LengthFrom::Hold))
    );
}

// --- Scenes made of a script ----------------------------------------------------------------

#[test]
fn scenes_of_a_script_come_after_a_scene_the_path_has_not_placed() {
    let mut placed = frame("placed", 0.0);
    placed.path_step = Some(0);
    let mut engine = engine_with_measure(vec![placed, frame("unplaced", 1200.0)]);
    let made = engine.add_scenes(
        SceneShape::Landscape,
        &[line("First.", 1), line("Then.", 1)],
    );
    let ordered = engine.get_scene();
    assert_eq!(
        scene_order(ordered.iter()),
        ["placed", "unplaced", made[0].as_str(), made[1].as_str()],
        "after every scene the board has"
    );
}

#[test]
fn a_caption_taller_than_its_scene_is_still_its_scene_s() {
    let note = vec!["Encore."; 16].join("\n");
    let mut engine = engine_with_measure(Vec::new());
    let made = engine.add_scenes(SceneShape::Landscape, &[line(&note, 16)]);
    let scene = get(&engine, &made[0]);
    let caption = engine
        .get_scene()
        .into_iter()
        .find(|element| element.kind == DrawElementType::Text)
        .expect("its caption");
    assert!(caption.y < scene.y, "setup: it sticks out of the top");
    assert_eq!(
        caption.frame_id.as_deref(),
        Some(made[0].as_str()),
        "the commit took the caption out of its scene"
    );
    assert!(
        plan_of(&engine, &made[0]).draw_ms > 0.0,
        "and it is written in when the scene is played"
    );
}

// --- A hold of 1.2 s that was typed ----------------------------------------------------------

#[test]
fn a_typed_hold_of_exactly_the_default_is_kept_when_words_come() {
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a", "one"),
    ]);
    engine.select(vec!["one".into()]);
    engine.set_scene_timing(Some(1200), None);
    assert!(engine.set_scene_note("one", "Ten words, which come to four seconds in all.", 10));
    let plan = plan_of(&engine, "one");
    assert_eq!(
        plan.hold_ms, 1200.0,
        "the hold she typed was forgotten and the words decide"
    );
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(facts.from, Some(LengthFrom::Hold));
    assert_eq!(facts.without_hold, Some(LengthFrom::Words));

    // Letting it go is still what takes it away, and then the words decide.
    engine.clear_scene_hold();
    let plan = plan_of(&engine, "one");
    assert_close(plan.draw_ms + plan.hold_ms, 4000.0);
}

#[test]
fn a_typed_hold_of_the_default_is_written_and_a_scene_that_says_nothing_still_says_nothing() {
    let mut engine = engine_with_scene(vec![frame("one", 0.0), frame("two", 1200.0)]);
    let before = engine.export_json();
    assert!(!before.contains("\"hold\""), "nothing is made up on a load");
    engine.select(vec!["one".into()]);
    engine.set_scene_timing(Some(1200), None);
    let timing = get(&engine, "one").scene.expect("a typed hold is a timing");
    assert_eq!(timing.hold, Some(1200));

    // Another row set on it and set back leaves the hold where it was.
    engine.set_scene_step(3);
    engine.set_scene_step(0);
    assert_eq!(get(&engine, "one").scene, Some(timing));
    assert_eq!(get(&engine, "two").scene, None);

    // What was written is read back and written again as it was.
    let written = engine.export_json();
    let mut again = DrawEngine::new();
    assert!(again.load_scene(&written));
    assert_eq!(again.export_json(), written);

    engine.select(vec!["one".into()]);
    engine.clear_scene_hold();
    assert_eq!(get(&engine, "one").scene, None, "let go, nothing is stored");
}

// --- A picture's clip, at the zoom it is drawn at ----------------------------------------------

/// Every number of a path, in order.
fn numbers(path: &str) -> Vec<f64> {
    path.split(|c: char| c.is_ascii_uppercase() || c == ' ')
        .filter(|word| !word.is_empty())
        .map(|word| word.parse().expect("a number"))
        .collect()
}

#[test]
fn the_clip_of_a_picture_brought_in_at_depth_is_the_clip_of_a_large_one_made_small() {
    // A thousandth of a unit wide and drawn a million times over: a thousand pixels.
    let (small, zoom) = (0.001, 1_000_000.0);
    let deep = uncovered_clips(&scribble(small, small, 0.5), zoom);
    let flat = uncovered_clips(&scribble(1000.0, 1000.0, 0.5), 1.0);
    assert_eq!(deep.len(), 1);
    let (deep, flat) = (numbers(&deep[0]), numbers(&flat[0]));
    assert_eq!(deep.len(), flat.len());
    assert!(deep.len() > 100, "setup: a scribble of many pieces");
    for (at, (a, b)) in deep.iter().zip(&flat).enumerate() {
        // The flags of an arc are the same in both.
        let same = a == b || (a * zoom - b).abs() < 0.1;
        assert!(same, "number {at}: {} device pixels, and not {b}", a * zoom);
    }
}

// --- Decoding a few at a time -------------------------------------------------------------------

#[test]
fn pictures_still_decoding_for_another_scene_count_among_the_few() {
    let pictures: Vec<DrawElement> = ["a", "b", "c", "d"]
        .iter()
        .map(|id| {
            let mut image = create_element_default(
                DrawElementType::Image,
                Geometry {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
            );
            image.id = (*id).into();
            image
        })
        .collect();
    let wanted: Vec<&DrawElement> = pictures.iter().collect();
    let missing = |_: &DrawElement| PictureState::Missing;
    let begun = |elsewhere: usize| pictures_to_start(&wanted, missing, elsewhere, 3).len();
    assert_eq!(begun(0), 3);
    assert_eq!(
        begun(2),
        1,
        "two still under way for the scene asked for before"
    );
    assert_eq!(begun(3), 0);
    assert_eq!(begun(300), 0, "a board's worth begun by the painter");
}

#[test]
fn a_picture_the_browser_cannot_read_is_begun_once_and_nothing_waits_for_it() {
    let picture = box_at(0.0, 0.0, 10.0, 10.0);
    let wanted = [&picture];
    assert!(pictures_to_start(&wanted, |_| PictureState::Broken, 0, 3).is_empty());
    assert!(PictureState::Broken.is_settled());
    assert!(PictureState::Ready.is_settled());
    assert!(!PictureState::Loading.is_settled());
    assert!(!PictureState::Missing.is_settled());
}

// --- A thumbnail part-way ------------------------------------------------------------------------

#[test]
fn a_thumbnail_part_way_is_begun_again_when_a_font_arrives_or_the_theme_changes() {
    let mut words = text_at(0.0, 0.0, 100.0, 25.0);
    words.text = Some("Hi".into());
    words.font_family = Some(5);
    let mut engine = engine_with_measure(vec![words]);
    let of = |engine: &DrawEngine| ThumbnailOf::now(engine, false, (480, 270));
    engine.fonts_loaded();

    let begun = of(&engine);
    assert_eq!(begun, of(&engine), "nothing changed: gone on with");

    // The font arrives and no measure moves, so the scene is at the revision it was at.
    let revision = engine.scene_revision();
    engine.fonts_loaded();
    assert_eq!(engine.scene_revision(), revision, "setup: no element moved");
    assert_ne!(
        begun,
        of(&engine),
        "the runs already painted are in the fallback font"
    );

    let begun = of(&engine);
    let mut theme = engine.theme().clone();
    theme.background = "#123456".into();
    engine.set_theme(theme);
    assert_ne!(begun, of(&engine), "the paper is another colour");
    assert_ne!(
        of(&engine),
        ThumbnailOf::now(&engine, true, (480, 270)),
        "dark or light"
    );
}

/// A gentle bend in a fat line leaves a notch as wide, for its picture, in a small one.
#[test]
fn a_fat_bending_line_is_as_whole_in_a_picture_brought_in_at_depth() {
    use draw_engine::render::reveal::uncover;
    use draw_engine::scene::draw_plan::{DrawOrder, DrawPlan, TraceLines};
    // Forty points round a gentle arc, a tenth of the picture wide.
    let strokes: Vec<f64> = (0..40)
        .flat_map(|i| {
            let turn = f64::from(i) / 39.0 * std::f64::consts::PI;
            [0.5 - 0.4 * turn.cos(), 0.7 - 0.4 * turn.sin(), 0.05]
        })
        .collect();
    let lines = TraceLines {
        aspect: 1.0,
        objects: vec![1, 0],
        stroke_colours: vec![0],
        stroke_lengths: vec![40],
        strokes,
        ..TraceLines::default()
    };
    let plan = DrawPlan::of(&lines).expect("setup: a plan of one line");
    let discs = |side: f64| uncover(&plan, DrawOrder::Plan, side, side, 0.8).discs.len();
    assert!(discs(100.0) > 10, "setup: a fat line that bends has joints");
    assert_eq!(discs(0.001), discs(100.0));
}
