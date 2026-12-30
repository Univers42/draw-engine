//! The second reading of the drawing and video slices: the bucket among turned things;
//! what a picture's plan, its bytes and a scene's sound go through while somebody holds
//! them, while they are dragged, and when a delete is undone and done again; a plan too
//! long to be saved; and what is written on something somebody else holds.

mod common;
use common::*;
use draw_engine::engine::PlanRefusal;
use draw_engine::scene::draw_plan::{DrawPlan, TraceLines, MAX_DRAW_PLAN_LENGTH};
use draw_engine::*;
use std::sync::Arc;

const SOUND: &str = "data:audio/webm;base64,GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYEC";
const PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
const ANOTHER_PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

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

// ------------------------------------------------------- the bucket among turned things

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
}

fn line(id: &str, from: (f64, f64), to: (f64, f64)) -> DrawElement {
    named(
        connector(from.0, from.1, to.0, to.1, DrawElementType::Line),
        id,
    )
}

/// `element` turned a quarter about its middle.
fn quarter_turned(mut element: DrawElement) -> DrawElement {
    element.angle = std::f64::consts::FRAC_PI_2;
    element
}

/// A line drawn lying down, `length` long about (`x`, `middle`), and turned upright: it
/// is a wall at `x`, and its box before the turn is a flat one at `middle`.
fn turned_wall(id: &str, x: f64, middle: f64, length: f64) -> DrawElement {
    quarter_turned(line(
        id,
        (x - length / 2.0, middle),
        (x + length / 2.0, middle),
    ))
}

/// The same wall as a box a unit thick each side of `x`.
fn turned_plank(id: &str, x: f64, middle: f64, length: f64) -> DrawElement {
    quarter_turned(named(
        box_at(x - length / 2.0, middle - 1.0, length, 2.0),
        id,
    ))
}

fn fill_at(x: f64, y: f64, elements: &[DrawElement]) -> BucketFill {
    let refs: Vec<&DrawElement> = elements.iter().collect();
    compute_bucket_fill(Point { x, y }, &refs, &BucketFillOptions::default()).expect("a region")
}

fn area(fill: &BucketFill) -> f64 {
    let ring = &fill.scene_points;
    let twice: f64 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    (twice / 2.0).abs()
}

fn assert_area(fill: &BucketFill, expected: f64, why: &str) {
    let got = area(fill);
    assert!((got - expected).abs() < 1.0, "{why}: {got}, not {expected}");
}

#[test]
fn a_turned_line_through_a_shape_is_a_wall_to_the_bucket() {
    let square = named(box_at(0.0, 0.0, 100.0, 100.0), "square");
    for (wall, left) in [
        (turned_wall("wall", 75.0, 300.0, 1200.0), 7500.0),
        (turned_plank("wall", 75.0, 300.0, 1200.0), 7400.0),
    ] {
        let what = format!("{:?}", wall.kind);
        let fill = fill_at(50.0, 50.0, &[square.clone(), wall]);
        assert_area(&fill, left, &format!("{what}: filled across the wall"));
        assert_eq!(fill.boundary_element_ids, ["wall"], "{what}");
    }
}

#[test]
fn a_turned_line_is_a_wall_where_no_shape_owns_the_click() {
    // The wall's box before its turn is past the first box searched, 512 round the click.
    let board = [
        line("top", (0.0, 0.0), (100.0, 0.0)),
        line("right", (100.0, 0.0), (100.0, 100.0)),
        line("bottom", (100.0, 100.0), (0.0, 100.0)),
        line("left", (0.0, 100.0), (0.0, 0.0)),
        turned_wall("wall", 75.0, 700.0, 1500.0),
    ];
    let fill = fill_at(50.0, 50.0, &board);
    assert_eq!(fill.owner_id, None, "setup: no shape under the click");
    assert_area(&fill, 7500.0, "filled across the wall");
}

#[test]
fn a_turned_line_is_a_wall_in_a_scene_too_full_to_count() {
    let mut board = vec![named(
        create_element_default(
            DrawElementType::Frame,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
        ),
        "scene",
    )];
    let mut draws = Draws(20_261_230);
    while board.len() < 600 {
        let (x, y) = (draws.between(20.0, 1900.0), draws.between(30.0, 1060.0));
        if (x - 960.0).hypot(y - 540.0) < 160.0 {
            continue;
        }
        let mut blade = line("blade", (x, y), (x, y));
        blade.id = format!("blade-{}", board.len());
        blade.kind = DrawElementType::Freedraw;
        blade.points = Some((0..12).map(|i| [0.0, -2.0 * f64::from(i)]).collect());
        board.push(blade);
    }
    board.extend([
        line("top", (910.0, 490.0), (1010.0, 490.0)),
        line("right", (1010.0, 490.0), (1010.0, 590.0)),
        line("bottom", (1010.0, 590.0), (910.0, 590.0)),
        line("left", (910.0, 590.0), (910.0, 490.0)),
        turned_wall("wall", 985.0, 100.0, 1000.0),
    ]);
    let fill = fill_at(950.0, 540.0, &board);
    assert_area(&fill, 7500.0, "filled across the wall");
}

#[test]
fn a_turned_shape_is_searched_where_it_stands() {
    // Twenty wide and four hundred tall as it stands: the line across it near its foot is
    // far from the box it had lying down.
    let post = quarter_turned(named(box_at(-200.0, -10.0, 400.0, 20.0), "post"));
    let across = line("across", (-40.0, 150.0), (40.0, 150.0));
    let fill = fill_at(0.0, 0.0, &[post, across]);
    assert_eq!(fill.owner_id.as_deref(), Some("post"));
    assert_area(&fill, 7000.0, "filled past the line across it");
}

#[test]
fn turned_paint_hides_the_wall_under_it_and_is_painted_over() {
    // An upright band of paint over the wall, coming in from below, and the square's own
    // outline over both. Nobody can see the wall but for its top end.
    let mut band = quarter_turned(named(box_at(-750.0, 750.0, 1500.0, 40.0), "band"));
    band.x = 50.0 - 750.0;
    band.y = 770.0 - 20.0;
    band.background_color = "#ffec99".into();
    band.fill_style = FillStyle::Solid;
    band.stroke_color = "transparent".into();
    let mut square = named(box_at(0.0, 0.0, 100.0, 100.0), "square");
    square.background_color = "transparent".into();
    let board = [line("wall", (50.0, 0.0), (50.0, 100.0)), band, square];
    let fill = fill_at(10.0, 50.0, &board);
    assert_area(&fill, 10_000.0, "stopped at a wall nobody can see");
    assert_eq!(
        (fill.insertion.placement, fill.insertion.element_id.as_str()),
        (Placement::Above, "band"),
        "the band's paint would show through the fill"
    );
}

#[test]
fn a_turned_arrow_that_ends_in_the_region_is_not_painted_over() {
    // It comes down into the square from above, under the square in the stack. An arrow
    // bounds nothing, so all that keeps it in sight is being seen to end in the region.
    let arrow = quarter_turned(named(
        connector(-400.0, -400.0, 500.0, -400.0, DrawElementType::Arrow),
        "arrow",
    ));
    let mut square = named(box_at(0.0, 0.0, 100.0, 100.0), "square");
    square.background_color = "transparent".into();
    let fill = fill_at(10.0, 50.0, &[arrow, square]);
    assert_eq!(
        (fill.insertion.placement, fill.insertion.element_id.as_str()),
        (Placement::Below, "arrow"),
        "the end of the arrow would be under the paint"
    );
}

// --------------------------------------------------------------- a picture and its plan

/// An image 400 by 200 at (100, 50).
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
    image.data_url = picture.map(Into::into);
    image.version = version;
    image.version_nonce = 7;
    image
}

fn a_line() -> TraceLines {
    TraceLines {
        objects: vec![1, 0],
        stroke_colours: vec![0x1e1e1e],
        stroke_lengths: vec![2],
        strokes: vec![0.1, 0.2, 0.01, 0.6, 0.2, 0.01],
        aspect: 2.0,
        ..TraceLines::default()
    }
}

fn a_plan() -> DrawPlan {
    DrawPlan::of(&a_line()).expect("a plan")
}

fn planned(mut image: DrawElement) -> DrawElement {
    image.draw_plan = Some(Arc::new(a_plan()));
    image
}

/// Takes the photo by its middle and moves it 60 right, 40 down, still holding it.
fn drag_photo(engine: &mut DrawEngine) {
    engine.select(vec!["photo".into()]);
    engine.begin_pointer(300.0, 150.0, false, false);
    engine.move_pointer(360.0, 190.0, false, false);
    assert_close_msg(element(engine, "photo").x, 160.0, "setup: being dragged");
}

#[test]
fn a_plan_that_arrives_during_a_drag_is_kept() {
    // As a peer sends it, the picture left off because it was sent once already; and as
    // the stored copy has it, the picture and all.
    for picture in [None, Some(PICTURE)] {
        // An edit after the one here, the same one, and one before it.
        for theirs in [5, 3, 2] {
            let what = format!("with {picture:?}, version {theirs}");
            let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
            drag_photo(&mut engine);
            engine.apply_remote_patch(&patch(&[planned(photo(picture, theirs))]));
            engine.end_pointer();
            let after = element(&engine, "photo");
            assert_close_msg(after.x, 160.0, "the drag is kept");
            assert_eq!(
                after.draw_plan.as_deref(),
                Some(&a_plan()),
                "{what}: the plan went with the copy that was refused"
            );
            engine.undo();
            let after = element(&engine, "photo");
            assert_close_msg(after.x, 100.0, "one undo takes the drag back");
            assert_eq!(after.draw_plan.as_deref(), Some(&a_plan()), "and no plan");

            // And when the drag is ended by somebody taking the picture.
            let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
            drag_photo(&mut engine);
            engine.apply_remote_patch(&patch(&[planned(photo(picture, theirs))]));
            engine.set_peers(ana_holds(&["photo"]));
            let after = element(&engine, "photo");
            assert_close_msg(after.x, 100.0, "the drag is put back");
            assert_eq!(
                after.draw_plan.as_deref(),
                Some(&a_plan()),
                "{what}: the plan went with the abandoned drag"
            );
        }
    }
}

#[test]
fn an_older_copy_gives_the_plan_ours_lacks() {
    for picture in [None, Some(PICTURE)] {
        let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 5)]);
        let mut theirs = planned(photo(picture, 3));
        theirs.x = 900.0;
        assert!(
            engine.apply_remote_patch(&patch(&[theirs])),
            "with {picture:?}: the plan was dropped"
        );
        let after = element(&engine, "photo");
        assert_eq!(after.draw_plan.as_deref(), Some(&a_plan()));
        assert_close_msg(after.x, 100.0, "and nothing else of an older copy is taken");
        assert_eq!(after.version, 5);
    }
}

#[test]
fn a_plan_read_off_other_bytes_is_not_taken() {
    let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 5)]);
    engine.apply_remote_patch(&patch(&[planned(photo(Some(ANOTHER_PICTURE), 3))]));
    assert!(element(&engine, "photo").draw_plan.is_none());
    drag_photo(&mut engine);
    engine.apply_remote_patch(&patch(&[planned(photo(Some(ANOTHER_PICTURE), 8))]));
    engine.end_pointer();
    assert!(element(&engine, "photo").draw_plan.is_none());
}

#[test]
fn a_picture_someone_holds_is_given_its_plan_once_they_let_go() {
    for lines in [Some(a_line()), None] {
        let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
        let _ = engine.drain_events();
        engine.set_peers(ana_holds(&["photo"]));
        assert_eq!(
            engine.set_draw_plan("photo", lines.as_ref()),
            Err(PlanRefusal::Busy),
            "written while Ana holds it"
        );
        let held = element(&engine, "photo");
        assert_eq!((held.version, held.draw_plan), (3, None));
        let events = engine.drain_events();
        assert!(events.scene_delta.is_none() && events.scene_json.is_none());

        // What she did with it is what the plan is put on.
        let mut moved = photo(None, 4);
        moved.x = 700.0;
        assert!(engine.apply_remote_patch(&patch(&[moved])));
        engine.set_peers(Vec::new());
        assert_eq!(engine.set_draw_plan("photo", lines.as_ref()), Ok(()));
        let after = element(&engine, "photo");
        assert_close_msg(after.x, 700.0, "her move stands");
        assert!(after.draw_plan.is_some());
        assert_eq!(after.version, 5);
        assert!(!engine.debug_state().scene.can_undo, "and it is no step");
    }
}

#[test]
fn a_plan_too_long_to_be_saved_is_not_read() {
    // Twelve thousand objects with nothing in them: well formed, and past the limit. The
    // contract refuses a picture that carries it, and the save with it.
    let packed = |objects: u16| {
        let mut bytes = 2.0f32.to_le_bytes().to_vec();
        bytes.push(0);
        bytes.extend(objects.to_le_bytes());
        bytes.extend(vec![0u8; 4 * usize::from(objects)]);
        format!("p1:{}", base64(&bytes))
    };
    let long = packed(12_000);
    assert_eq!(long.len(), 64_015);
    assert_eq!(DrawPlan::decode(&long), None, "a plan of 64,015 was read");

    let mut stored = serde_json::to_value(photo(Some(PICTURE), 3)).unwrap();
    stored["drawPlan"] = long.into();
    let read: DrawElement = serde_json::from_value(stored.clone()).unwrap();
    assert!(read.draw_plan.is_none(), "an imported picture kept it");
    assert_eq!(read.data_url.as_deref(), Some(PICTURE), "and is a picture");

    let longest = packed(8_997);
    assert!(longest.len() <= MAX_DRAW_PLAN_LENGTH && longest.len() + 4 > MAX_DRAW_PLAN_LENGTH);
    stored["drawPlan"] = longest.clone().into();
    let read: DrawElement = serde_json::from_value(stored).unwrap();
    assert_eq!(
        read.draw_plan.as_deref().map(DrawPlan::text),
        Some(longest.as_str())
    );
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|three| {
            let word = three
                .iter()
                .fold(0u32, |word, byte| word << 8 | u32::from(*byte))
                << (8 * (3 - three.len()));
            (0..4).map(move |place| {
                if place > three.len() {
                    '='
                } else {
                    char::from(LETTERS[(word >> (18 - 6 * place) & 63) as usize])
                }
            })
        })
        .collect()
}

// ---------------------------------------- what came late, and a delete done again

fn voice(id: &str) -> SceneVoice {
    SceneVoice {
        id: id.into(),
        ms: 4200,
        env: "AAECAwQ=".into(),
        gain: None,
        from: None,
        to: None,
    }
}

/// A scene 1000 by 600 at the origin whose voice is the take `t1`.
fn narrated(sound: Option<&str>, version: u32) -> DrawElement {
    let mut frame = named(
        create_element_default(
            DrawElementType::Frame,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 600.0,
            },
        ),
        "scene",
    );
    frame.scene = Some(SceneTiming {
        voice: Some(voice("t1")),
        ..SceneTiming::default()
    });
    frame.sound = sound.map(Into::into);
    frame.version = version;
    frame.version_nonce = 7;
    frame
}

/// Deletes `id`, undoes it, lets `arrive` give it what it was waiting for, and then does
/// the delete again and undoes it again.
fn deleted_again_and_back(
    engine: &mut DrawEngine,
    id: &str,
    arrive: impl FnOnce(&mut DrawEngine),
) -> DrawElement {
    engine.select(vec![id.into()]);
    engine.delete_selection();
    engine.undo();
    arrive(engine);
    engine.redo();
    let gone = element(engine, id);
    assert!(gone.is_deleted, "setup: deleted again");
    assert_eq!(
        (gone.data_url, gone.sound),
        (None, None),
        "a tombstone carries no bytes"
    );
    engine.undo();
    let back = element(engine, id);
    assert!(!back.is_deleted);
    back
}

#[test]
fn a_sound_that_came_late_outlives_a_delete_done_again() {
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    let back = deleted_again_and_back(&mut engine, "scene", |engine| {
        assert!(engine.restore_scene_sound("scene", SOUND));
    });
    assert_eq!(back.sound.as_deref(), Some(SOUND), "put back, and lost");

    // By the stored copy, from somebody else: there is no other copy of it here.
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    let back = deleted_again_and_back(&mut engine, "scene", |engine| {
        assert!(engine.apply_remote_patch(&patch(&[narrated(Some(SOUND), 3)])));
    });
    assert_eq!(back.sound.as_deref(), Some(SOUND), "sent, and lost");
}

#[test]
fn a_picture_and_a_plan_that_came_late_outlive_a_delete_done_again() {
    let mut engine = engine_with_scene(vec![photo(None, 3)]);
    let back = deleted_again_and_back(&mut engine, "photo", |engine| {
        assert!(engine.apply_remote_patch(&patch(&[photo(Some(PICTURE), 3)])));
    });
    assert_eq!(back.data_url.as_deref(), Some(PICTURE), "the picture");

    let mut engine = engine_with_scene(vec![photo(Some(PICTURE), 3)]);
    let back = deleted_again_and_back(&mut engine, "photo", |engine| {
        assert_eq!(engine.set_draw_plan("photo", Some(&a_line())), Ok(()));
    });
    assert_eq!(back.draw_plan.as_deref(), Some(&a_plan()), "the plan");
    assert_eq!(back.data_url.as_deref(), Some(PICTURE));
}

#[test]
fn a_plan_given_since_outlives_an_insertion_undone_and_done_again() {
    let mut engine = engine_with_scene(Vec::new());
    let id = engine
        .insert_image(PICTURE, 400.0, 200.0, 300.0, 200.0)
        .expect("inserted");
    assert_eq!(engine.set_draw_plan(&id, Some(&a_line())), Ok(()));
    engine.undo();
    assert!(element(&engine, &id).is_deleted);
    engine.redo();
    let back = element(&engine, &id);
    assert_eq!(back.data_url.as_deref(), Some(PICTURE));
    assert_eq!(back.draw_plan.as_deref(), Some(&a_plan()));
}

#[test]
fn a_sound_given_since_outlives_a_copy_undone_and_done_again() {
    // The tombstone the undo leaves has no sound, so the step has to be given it before.
    let mut engine = engine_with_scene(vec![narrated(None, 3)]);
    engine.select(vec!["scene".into()]);
    engine.duplicate_selection(1200.0, 0.0);
    let copy = engine
        .get_scene()
        .into_iter()
        .find(|element| element.id != "scene")
        .expect("a copy")
        .id;
    assert!(engine.restore_scene_sound(&copy, SOUND));
    engine.undo();
    let gone = element(&engine, &copy);
    assert!(gone.is_deleted && gone.sound.is_none(), "setup: undone");
    engine.redo();
    assert_eq!(element(&engine, &copy).sound.as_deref(), Some(SOUND));
}

#[test]
fn a_replay_gives_a_scene_no_sound_but_its_own_takes() {
    // The scene deleted had another take. Its sound is not the one that came since.
    let mut engine = engine_with_scene(vec![narrated(Some(SOUND), 3)]);
    engine.select(vec!["scene".into()]);
    engine.delete_selection();
    engine.undo();
    let mut other = narrated(Some("data:audio/webm;base64,AAAA"), 40);
    other.scene.as_mut().unwrap().voice = Some(voice("t2"));
    assert!(engine.apply_remote_patch(&patch(&[other])));
    engine.redo();
    engine.undo();
    let back = element(&engine, "scene");
    assert_eq!(
        back.scene.unwrap().voice.map(|voice| voice.id).as_deref(),
        Some("t1")
    );
    assert_eq!(back.sound.as_deref(), Some(SOUND));
}

// ------------------------------------------------------------ what somebody else holds

#[test]
fn a_scene_someone_else_holds_keeps_its_name() {
    let mut scene = narrated(None, 3);
    scene.name = Some("The pond".into());
    let mut engine = engine_with_scene(vec![scene]);
    let before = element(&engine, "scene");
    engine.set_peers(ana_holds(&["scene"]));
    engine.rename_frame("scene", "The meadow");
    assert_eq!(
        element(&engine, "scene"),
        before,
        "renamed while Ana holds it"
    );
    // Nor is she asked for a name that would not be written.
    let _ = engine.drain_events();
    engine.handle_double_click(5.0, -8.0);
    assert!(engine.drain_events().frame_rename.is_none());

    engine.set_peers(Vec::new());
    engine.handle_double_click(5.0, -8.0);
    assert!(engine.drain_events().frame_rename.is_some());
    engine.rename_frame("scene", "The meadow");
    assert_eq!(
        element(&engine, "scene").name.as_deref(),
        Some("The meadow")
    );
}

#[test]
fn the_bucket_leaves_what_someone_else_holds_as_it_is() {
    let paint = |color: &str| DrawElementStylePatch {
        background_color: Some(color.into()),
        ..DrawElementStylePatch::default()
    };
    // A shape's own background.
    let mut engine = engine_with_scene(vec![named(box_at(100.0, 100.0, 200.0, 100.0), "box")]);
    engine.set_tool(DrawTool::BucketFill);
    engine.apply_style(paint("#a5d8ff"));
    let before = element(&engine, "box");
    engine.set_peers(ana_holds(&["box"]));
    let _ = engine.drain_events();
    engine.begin_pointer(200.0, 150.0, false, false);
    engine.end_pointer();
    assert_eq!(
        element(&engine, "box"),
        before,
        "coloured while Ana holds it"
    );
    assert_eq!(engine.get_scene().len(), 1, "and nothing laid over it");
    assert_eq!(engine.drain_events().notice, Some(Notice::FillHeld));

    // Paint laid earlier, clicked again to recolour it.
    let mut engine = engine_with_scene(vec![
        line("top", (100.0, 100.0), (300.0, 100.0)),
        line("right", (300.0, 100.0), (300.0, 200.0)),
        line("bottom", (300.0, 200.0), (100.0, 200.0)),
        line("left", (100.0, 200.0), (100.0, 100.0)),
    ]);
    engine.apply_style(paint("#a5d8ff"));
    let fill = engine.bucket_fill_at(200.0, 150.0).expect("painted");
    let before = element(&engine, &fill);
    engine.apply_style(paint("#ffc9c9"));
    engine.set_peers(ana_holds(&[&fill]));
    assert_eq!(
        engine.bucket_fill_at(200.0, 150.0),
        Err(BucketFillFailure::Held)
    );
    assert_eq!(element(&engine, &fill), before);
    assert_eq!(engine.get_scene().len(), 5);
    engine.set_peers(Vec::new());
    assert_eq!(engine.bucket_fill_at(200.0, 150.0), Ok(fill));
}

/// Paint that its lines close only zoomed out is recoloured at full size by another way in
/// (`engine/bucket.rs` › `paint_still_whole`), which asks the same.
#[test]
fn the_bucket_leaves_paint_someone_else_holds_where_its_lines_do_not_close() {
    let mut engine = engine_with_scene(vec![
        line("top", (0.0, 0.0), (360.0, 0.0)),
        line("right", (400.0, 0.0), (400.0, 400.0)),
        line("bottom", (400.0, 400.0), (0.0, 400.0)),
        line("left", (0.0, 400.0), (0.0, 0.0)),
    ]);
    let click = |engine: &mut DrawEngine| {
        let at = world_to_screen(engine.camera, 200.0, 200.0);
        engine.bucket_fill_at(at.x, at.y)
    };
    engine.camera.scale = 0.12;
    let fill = click(&mut engine).expect("closed zoomed out");
    engine.camera.scale = 1.0;
    engine.set_next_style(DrawElementStylePatch {
        background_color: Some("#ffc9c9".into()),
        ..DrawElementStylePatch::default()
    });
    let before = element(&engine, &fill);
    engine.set_peers(ana_holds(&[&fill]));
    assert_eq!(click(&mut engine), Err(BucketFillFailure::Held));
    assert_eq!(element(&engine, &fill), before);
    engine.set_peers(Vec::new());
    assert_eq!(click(&mut engine), Ok(fill));
}

#[test]
fn a_label_someone_else_is_typing_in_is_not_written_over() {
    let mut shape = named(box_at(100.0, 100.0, 200.0, 100.0), "box");
    shape.bound_text_id = Some("words".into());
    let mut words = named(text_at(150.0, 140.0, 60.0, 25.0), "words");
    words.text = Some("Hers".into());
    words.container_id = Some("box".into());
    let mut engine = engine_with_measure(vec![shape, words]);
    let before = element(&engine, "words");
    // Typing in a label holds the label alone.
    engine.set_peers(ana_holds(&["words"]));
    let outcome = engine
        .edit_elements(r#"{"edits":[{"id":"box","text":"Ours"}]}"#)
        .expect("read");
    assert_eq!(outcome.skipped, ["box"], "{outcome:?}");
    engine.set_element_text("words", "Ours");
    engine.set_element_text("words", "");
    assert_eq!(element(&engine, "words"), before, "her words written over");

    engine.set_peers(Vec::new());
    engine.set_element_text("words", "Ours");
    assert_eq!(element(&engine, "words").text.as_deref(), Some("Ours"));
}

#[test]
fn a_column_of_text_someone_else_holds_keeps_its_width() {
    let mut column = named(text_at(100.0, 100.0, 200.0, 25.0), "column");
    column.text = Some("one two three four".into());
    column.auto_resize = Some(false);
    let mut engine = engine_with_measure(vec![column]);
    let before = element(&engine, "column");
    engine.set_peers(ana_holds(&["column"]));
    engine.set_text_box_width("column", 80.0);
    assert_eq!(element(&engine, "column"), before);
    engine.set_peers(Vec::new());
    engine.set_text_box_width("column", 80.0);
    assert_close(element(&engine, "column").width, 80.0);
}

// --------------------------------------------------------------- a whole board selected

/// Read for the panel at every change of the selection: eight times the things, some
/// eight times the work. Looked for one in the list of all the others, it was 64.
#[test]
fn reading_a_large_selection_for_the_panel_grows_with_it_and_no_faster() {
    let quickest = |count: usize| {
        let board: Vec<DrawElement> = (0..count)
            .map(|i| {
                named(
                    box_at((i % 200) as f64 * 20.0, (i / 200) as f64 * 20.0, 10.0, 10.0),
                    &format!("box-{i:06}"),
                )
            })
            .collect();
        let all: Vec<String> = board.iter().map(|element| element.id.clone()).collect();
        let mut engine = engine_with_scene(board);
        engine.select(all);
        (0..4)
            .map(|_| {
                let started = std::time::Instant::now();
                assert!(engine.selection_style().enter.is_some());
                started.elapsed()
            })
            .min()
            .unwrap()
    };
    let (few, many) = (quickest(3_000), quickest(24_000));
    let times = many.as_secs_f64() / few.as_secs_f64();
    eprintln!("panel: {few:?} for 3,000, {many:?} for 24,000, {times:.1} times");
    assert!(
        times < 24.0,
        "{times:.1} times the time for 8 times as many"
    );
}
