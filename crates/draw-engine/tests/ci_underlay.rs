//! A tracing picture (`engine/underlay.rs`): on the board, and in nothing the board makes.
//!
//! No oracle — Excalidraw has no tracing layer. Each place that must not see one has its
//! own test here, so a missed place is a red line and not a surprise in a posted video.

mod common;
use common::*;
use draw_engine::*;

/// A neutral picture: never decoded here, only carried.
const CARD: &str = "data:image/png;base64,Q0FSRA==";

fn scene_at(id: &str, x: f64, y: f64) -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x,
            y,
            width: 800.0,
            height: 450.0,
        },
    );
    frame.id = id.into();
    frame.name = Some(id.into());
    frame
}

/// A stroke from (`x`, `y`) to 60 further each way, in `frame`.
fn stroke_in(id: &str, x: f64, y: f64, frame: Option<&str>) -> DrawElement {
    let mut stroke = connector(x, y, x + 60.0, y + 60.0, DrawElementType::Freedraw);
    stroke.points = Some(vec![[0.0, 0.0], [20.0, 25.0], [40.0, 35.0], [60.0, 60.0]]);
    stroke.id = id.into();
    stroke.frame_id = frame.map(Into::into);
    stroke
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn is_live(engine: &DrawEngine, id: &str) -> bool {
    engine
        .get_scene()
        .iter()
        .any(|el| el.id == id && !el.is_deleted)
}

/// Looks at `scene` with it whole on a 1000 by 600 screen, one to one.
fn look_at(engine: &mut DrawEngine, x: f64, y: f64) {
    engine.set_viewport(1000.0, 600.0, 1.0);
    engine.camera = Camera {
        x: -x + 100.0,
        y: -y + 75.0,
        scale: 1.0,
    };
}

/// A scene with one stroke in it and a tracing picture under it, seen whole. The stroke is
/// at (200, 200) of the board.
fn traced() -> (DrawEngine, String) {
    let mut engine = engine_with_scene(vec![
        stroke_in("line", 200.0, 200.0, Some("one")),
        scene_at("one", 0.0, 0.0),
    ]);
    look_at(&mut engine, 0.0, 0.0);
    let placed = engine
        .insert_underlay(CARD, 1600.0, 900.0, Some("one"))
        .expect("a measured picture");
    assert!(!placed.made_scene);
    (engine, placed.id)
}

/// The screen point over the board point (`x`, `y`).
fn on_screen(engine: &DrawEngine, x: f64, y: f64) -> (f64, f64) {
    let at = world_to_screen(engine.camera, x, y);
    (at.x, at.y)
}

fn drag(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    let (ax, ay) = on_screen(engine, from.0, from.1);
    let (bx, by) = on_screen(engine, to.0, to.1);
    engine.begin_pointer(ax, ay, false, false);
    for step in 1..=8 {
        let t = f64::from(step) / 8.0;
        engine.move_pointer(ax + (bx - ax) * t, ay + (by - ay) * t, false, false);
    }
    engine.end_pointer();
}

fn click(engine: &mut DrawEngine, x: f64, y: f64) {
    let (sx, sy) = on_screen(engine, x, y);
    engine.begin_pointer(sx, sy, false, false);
    engine.end_pointer();
}

fn painted(engine: &DrawEngine) -> Vec<String> {
    engine
        .paint_view()
        .elements
        .iter()
        .map(|el| el.id.clone())
        .collect()
}

// ── Set up in one action, taken away in one ─────────────────────────────────────────

#[test]
fn it_lies_whole_and_centred_in_its_scene_under_what_is_drawn_there_in_one_step() {
    let mut engine = engine_with_scene(vec![
        stroke_in("line", 200.0, 200.0, Some("one")),
        scene_at("one", 0.0, 0.0),
    ]);
    look_at(&mut engine, 0.0, 0.0);
    // Taller than the scene's shape: as tall as the scene, and centred across it.
    let id = engine
        .insert_underlay(CARD, 300.0, 300.0, Some("one"))
        .expect("a measured picture")
        .id;
    let card = get(&engine, &id);
    assert_close(card.height, 450.0);
    assert_close(card.width, 450.0);
    assert_close(card.x, 175.0);
    assert_close(card.y, 0.0);
    assert_eq!(card.frame_id.as_deref(), Some("one"));
    assert_eq!(card.underlay, Some(true));
    // What an app from before the field knows of it: faint, and locked.
    assert_eq!(card.locked, Some(true));
    assert_close(card.opacity, 30.0);
    assert_eq!(engine.get_selection(), Vec::<String>::new());
    let order: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    assert_eq!(order, vec![id.clone(), "line".into(), "one".into()]);

    engine.undo();
    assert!(!is_live(&engine, &id), "one undo takes it away");
    assert!(is_live(&engine, "line"));
    engine.redo();
    assert!(is_live(&engine, &id), "and one redo brings it back");
    assert_eq!(get(&engine, &id).data_url.as_deref(), Some(CARD));
}

#[test]
fn it_lies_over_the_ground_of_its_scene_or_nobody_would_see_it() {
    let mut ground = box_at(0.0, 0.0, 800.0, 450.0);
    ground.id = "ground".into();
    ground.background_color = "#fff3bf".into();
    ground.frame_id = Some("one".into());
    let mut engine = engine_with_scene(vec![
        ground,
        stroke_in("line", 200.0, 200.0, Some("one")),
        scene_at("one", 0.0, 0.0),
    ]);
    look_at(&mut engine, 0.0, 0.0);
    let id = engine
        .insert_underlay(CARD, 1600.0, 900.0, Some("one"))
        .expect("a measured picture")
        .id;
    let order: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    assert_eq!(
        order,
        vec!["ground".into(), id, "line".into(), "one".into()]
    );
}

#[test]
fn choosing_again_changes_the_picture_and_leaves_one() {
    let (mut engine, first) = traced();
    let second = engine
        .insert_underlay(CARD, 400.0, 300.0, Some("one"))
        .expect("a measured picture")
        .id;
    assert!(!is_live(&engine, &first));
    assert!(is_live(&engine, &second));
    assert_eq!(engine.tracing_facts().count, 1);
    engine.undo();
    assert!(is_live(&engine, &first), "one undo gives the first back");
    assert!(!is_live(&engine, &second));
}

#[test]
fn remove_takes_the_scenes_picture_and_nothing_she_drew() {
    let (mut engine, id) = traced();
    assert_eq!(engine.remove_underlays(Some("one")), 1);
    assert!(!is_live(&engine, &id));
    assert!(is_live(&engine, "line"));
    engine.undo();
    assert!(is_live(&engine, &id));
    assert_eq!(engine.remove_underlays(None), 1, "or all of the board's");
    assert_eq!(engine.tracing_facts().count, 0);
    assert_eq!(engine.remove_underlays(None), 0);
}

#[test]
fn a_picture_that_cannot_be_measured_is_no_tracing_picture() {
    let mut engine = engine_with_scene(vec![scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine, 0.0, 0.0);
    for (width, height) in [(0.0, 10.0), (f64::NAN, 10.0), (10.0, f64::INFINITY)] {
        assert_eq!(engine.insert_underlay(CARD, width, height, None), None);
    }
    assert_eq!(engine.get_scene().len(), 1);
}

// ── Which scene ─────────────────────────────────────────────────────────────────────

#[test]
fn with_the_pen_in_hand_it_goes_to_the_scene_the_last_stroke_landed_in() {
    let mut engine =
        engine_with_scene(vec![scene_at("one", 0.0, 0.0), scene_at("two", 900.0, 0.0)]);
    // Both on screen, and "one" is the one in the middle of it.
    engine.set_viewport(1800.0, 600.0, 1.0);
    engine.camera = Camera {
        x: 300.0,
        y: 75.0,
        scale: 0.8,
    };
    assert_eq!(engine.drawing_scene(), Some("one"));
    engine.set_tool(DrawTool::Freedraw);
    drag(&mut engine, (1000.0, 100.0), (1100.0, 200.0));
    assert_eq!(engine.drawing_scene(), Some("two"));
    let placed = engine
        .insert_underlay(CARD, 1600.0, 900.0, None)
        .expect("a measured picture");
    assert_eq!(placed.frame_id, "two");
}

#[test]
fn once_she_has_gone_to_another_scene_it_goes_there() {
    let mut engine =
        engine_with_scene(vec![scene_at("one", 0.0, 0.0), scene_at("two", 900.0, 0.0)]);
    look_at(&mut engine, 0.0, 0.0);
    engine.set_tool(DrawTool::Freedraw);
    drag(&mut engine, (100.0, 100.0), (200.0, 200.0));
    assert_eq!(engine.drawing_scene(), Some("one"));
    // The next scene, with the edge of the one she left still on screen.
    look_at(&mut engine, 850.0, 0.0);
    assert_eq!(engine.drawing_scene(), Some("two"));
}

#[test]
fn a_detail_drawn_close_up_is_still_the_scene_she_draws_in() {
    let mut engine = engine_with_scene(vec![scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine, 0.0, 0.0);
    engine.set_tool(DrawTool::Freedraw);
    drag(&mut engine, (100.0, 100.0), (200.0, 200.0));
    engine.camera = Camera {
        x: -400.0,
        y: -400.0,
        scale: 5.0,
    };
    assert_eq!(engine.drawing_scene(), Some("one"));
}

#[test]
fn a_scene_given_a_picture_is_the_one_she_draws_in_before_her_first_stroke() {
    // Whole on the screen, and off to one side of it.
    let mut engine = engine_with_scene(vec![scene_at("one", 0.0, 0.0)]);
    engine.set_viewport(1800.0, 1400.0, 1.0);
    assert_eq!(engine.drawing_scene(), None);
    let id = engine
        .insert_underlay(CARD, 300.0, 300.0, Some("one"))
        .expect("a measured picture")
        .id;
    let facts = engine.tracing_facts();
    assert_eq!(facts.scene.as_deref(), Some("one"));
    assert_eq!(facts.picture.map(|one| one.id), Some(id));
}

#[test]
fn on_a_board_with_no_scene_it_makes_one_of_the_videos_shape_in_the_same_step() {
    let mut engine = engine_with_scene(vec![]);
    look_at(&mut engine, 0.0, 0.0);
    let placed = engine
        .insert_underlay(CARD, 300.0, 300.0, None)
        .expect("a measured picture");
    assert!(placed.made_scene);
    let frame = get(&engine, &placed.frame_id);
    assert_close(frame.width, 1920.0);
    assert_close(frame.height, 1080.0);
    engine.undo();
    assert!(!is_live(&engine, &placed.frame_id));
    assert!(!is_live(&engine, &placed.id));
}

#[test]
fn a_board_with_scenes_is_never_given_another_for_a_picture() {
    let mut engine = engine_with_scene(vec![scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine, 9_000.0, 9_000.0);
    assert_eq!(engine.drawing_scene(), None);
    let placed = engine
        .insert_underlay(CARD, 300.0, 300.0, None)
        .expect("a measured picture");
    assert_eq!(placed.frame_id, "one");
}

// ── Never picked by accident ────────────────────────────────────────────────────────

#[test]
fn a_click_a_right_click_a_marquee_a_lasso_and_select_all_pass_through_it() {
    let (mut engine, id) = traced();
    let (sx, sy) = on_screen(&engine, 500.0, 300.0);
    assert_eq!(engine.hit_test(sx, sy, 10.0).map(|el| el.id), None);
    click(&mut engine, 500.0, 300.0);
    assert!(engine.get_selection().is_empty());

    // From outside the scene to past its far corner: the frame, the line, not the card.
    drag(&mut engine, (-50.0, -50.0), (850.0, 500.0));
    assert!(!engine.get_selection().contains(&id), "marquee");
    assert!(engine.get_selection().contains(&"line".to_string()));
    engine.clear_selection();

    engine.set_tool(DrawTool::Lasso);
    let corners = [
        (-40.0, -40.0),
        (840.0, -40.0),
        (840.0, 490.0),
        (-40.0, 490.0),
        (-40.0, -30.0),
    ];
    let (sx, sy) = on_screen(&engine, corners[0].0, corners[0].1);
    engine.begin_pointer(sx, sy, false, false);
    for (x, y) in &corners[1..] {
        let (sx, sy) = on_screen(&engine, *x, *y);
        engine.move_pointer(sx, sy, false, false);
    }
    engine.end_pointer();
    assert!(!engine.get_selection().contains(&id), "lasso");

    engine.set_tool(DrawTool::Select);
    engine.select_all();
    assert!(!engine.get_selection().contains(&id), "select all");
    assert!(engine.get_selection().contains(&"line".to_string()));

    // Asked of the two themselves, and not only of what the selection then lets in.
    let mut card = get(&engine, &id);
    card.locked = None;
    let round = marquee_rect(-50.0, -50.0, 850.0, 500.0);
    assert!(elements_in_marquee(std::slice::from_ref(&card), round).is_empty());
    let corners = corners.map(|(x, y)| Point { x, y });
    assert!(elements_in_lasso(std::iter::once(&card), &corners, LassoMode::Contain).is_empty());

    // The one door every selection goes through.
    engine.select(vec![id.clone()]);
    assert!(engine.get_selection().is_empty(), "asked for by its id");
}

#[test]
fn unlocked_by_an_older_tab_it_is_still_out_of_reach() {
    let (mut engine, id) = traced();
    let mut card = get(&engine, &id);
    card.locked = Some(false);
    let mut engine_with_it = engine_with_scene(vec![card, scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine_with_it, 0.0, 0.0);
    click(&mut engine_with_it, 500.0, 300.0);
    assert!(engine_with_it.get_selection().is_empty());
    engine_with_it.select_all();
    assert!(!engine_with_it.get_selection().contains(&id));

    // Nor does the eraser take it, now that nothing stored says it is locked.
    for mode in [EraserMode::Object, EraserMode::Cut] {
        engine_with_it.set_tool(DrawTool::Eraser);
        engine_with_it.set_eraser_mode(mode);
        drag(&mut engine_with_it, (400.0, 50.0), (600.0, 400.0));
        assert!(is_live(&engine_with_it, &id), "{mode:?}");
    }

    // Nor does an arrow's end.
    engine_with_it.set_tool(DrawTool::Arrow);
    drag(&mut engine_with_it, (300.0, 100.0), (500.0, 300.0));
    let arrow = engine_with_it
        .get_scene()
        .into_iter()
        .find(|el| el.kind == DrawElementType::Arrow)
        .expect("an arrow");
    for end in [arrow.start_binding, arrow.end_binding] {
        assert_ne!(end.as_deref(), Some(id.as_str()));
    }

    engine.unlock_all();
    assert_eq!(
        get(&engine, &id).locked,
        Some(true),
        "Unlock all is not for it"
    );
    assert!(!engine.can_unlock_all(), "and is not offered for it");
}

#[test]
fn the_eraser_goes_over_it() {
    let (mut engine, id) = traced();
    for mode in [EraserMode::Object, EraserMode::Cut, EraserMode::Trim] {
        engine.set_tool(DrawTool::Eraser);
        engine.set_eraser_mode(mode);
        drag(&mut engine, (400.0, 50.0), (600.0, 400.0));
        assert!(is_live(&engine, &id), "{mode:?}");
    }
}

#[test]
fn a_bucket_click_on_it_fills_as_on_paper() {
    let square = |engine: &mut DrawEngine| {
        let mut walls = Vec::new();
        for (i, (x1, y1, x2, y2)) in [
            (300.0, 100.0, 400.0, 100.0),
            (400.0, 100.0, 400.0, 200.0),
            (400.0, 200.0, 300.0, 200.0),
            (300.0, 200.0, 300.0, 100.0),
        ]
        .into_iter()
        .enumerate()
        {
            let mut wall = connector(x1, y1, x2, y2, DrawElementType::Line);
            wall.id = format!("wall{i}");
            wall.frame_id = Some("one".into());
            walls.push(wall);
        }
        let mut all = engine.get_scene();
        let at = all.len() - 1;
        all.splice(at..at, walls);
        let mut engine = engine_with_scene(all);
        look_at(&mut engine, 0.0, 0.0);
        let (sx, sy) = on_screen(&engine, 350.0, 150.0);
        let id = engine.bucket_fill_at(sx, sy).expect("four walls");
        let fill = get(&engine, &id);
        (fill.points.clone(), fill.x, fill.y, fill.frame_id)
    };
    let (mut with, id) = traced();
    let filled = square(&mut with);
    with.remove_underlay(&id);
    assert_eq!(filled, square(&mut with));
}

#[test]
fn a_fill_goes_over_it_and_under_the_lines_that_hold_it() {
    // A fill goes under every mark inside its region. Counted as one, the picture — whose
    // edges run through this region — would have the colour laid under it, and lie over it.
    let mut elements = Vec::new();
    for (i, (x1, y1, x2, y2)) in [
        (150.0, 100.0, 650.0, 100.0),
        (650.0, 100.0, 650.0, 350.0),
        (650.0, 350.0, 150.0, 350.0),
        (150.0, 350.0, 150.0, 100.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut wall = connector(x1, y1, x2, y2, DrawElementType::Line);
        wall.id = format!("wall{i}");
        wall.frame_id = Some("one".into());
        elements.push(wall);
    }
    elements.push(scene_at("one", 0.0, 0.0));
    let mut engine = engine_with_scene(elements);
    look_at(&mut engine, 0.0, 0.0);
    // From 175 to 625 across, and as high as the scene.
    let card = engine
        .insert_underlay(CARD, 300.0, 300.0, Some("one"))
        .expect("a measured picture")
        .id;
    let (sx, sy) = on_screen(&engine, 400.0, 200.0);
    let fill = engine.bucket_fill_at(sx, sy).expect("four walls");
    let order: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    assert_eq!(order[..3], [card, fill, "wall0".to_string()]);
}

#[test]
fn an_arrow_does_not_point_at_it_nor_a_joint_hang_on_it() {
    let (mut engine, id) = traced();
    engine.set_tool(DrawTool::Arrow);
    // From the paper of the scene to the middle of the card, and no binding on either end.
    drag(&mut engine, (300.0, 100.0), (500.0, 300.0));
    let arrow = engine
        .get_scene()
        .into_iter()
        .find(|el| el.kind == DrawElementType::Arrow)
        .expect("an arrow");
    assert_ne!(arrow.start_binding.as_deref(), Some(id.as_str()));
    assert_ne!(arrow.end_binding.as_deref(), Some(id.as_str()));

    engine.set_tool(DrawTool::Select);
    engine.select(vec!["line".into()]);
    let (sx, sy) = on_screen(&engine, 260.0, 260.0);
    engine.set_joint_at(sx, sy);
    let joint = get(&engine, "line").joint.expect("a joint");
    assert_ne!(joint.to.as_deref(), Some(id.as_str()));
}

#[test]
fn an_arrow_reaches_what_the_picture_lies_over() {
    // The scene's ground, with the picture over it: an opaque thing, a picture among them,
    // hides what is behind it from an arrow's end. This one hides nothing.
    let mut ground = box_at(0.0, 0.0, 800.0, 450.0);
    ground.id = "ground".into();
    ground.background_color = "#fff3bf".into();
    ground.frame_id = Some("one".into());
    let mut engine = engine_with_scene(vec![ground, scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine, 0.0, 0.0);
    engine
        .insert_underlay(CARD, 1600.0, 900.0, Some("one"))
        .expect("a measured picture");
    engine.set_tool(DrawTool::Arrow);
    drag(&mut engine, (900.0, 300.0), (500.0, 300.0));
    let arrow = engine
        .get_scene()
        .into_iter()
        .find(|el| el.kind == DrawElementType::Arrow)
        .expect("an arrow");
    assert_eq!(arrow.end_binding.as_deref(), Some("ground"));
}

#[test]
fn an_elbow_arrow_is_routed_as_if_it_were_not_there() {
    // The router asks the board for itself what lies under an end (`scene/elbow`).
    let mut ground = box_at(0.0, 0.0, 800.0, 450.0);
    ground.id = "ground".into();
    ground.background_color = "#fff3bf".into();
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 450.0,
        },
    );
    card.id = "card".into();
    card.locked = Some(true);
    let under = |card: &DrawElement| {
        scene::elbow::Board::new([&ground, card])
            .shape_at([400.0, 200.0], 1.0)
            .map(|shape| shape.id.clone())
    };
    assert_eq!(under(&card), None, "an ordinary picture hides the shape");
    card.underlay = Some(true);
    assert_eq!(under(&card).as_deref(), Some("ground"));
}

#[test]
fn nothing_snaps_to_it() {
    // The card is not the scene's shape, so its edges are its own: at 175 and 625.
    let mut engine = engine_with_scene(vec![
        stroke_in("line", 300.0, 200.0, Some("one")),
        scene_at("one", 0.0, 0.0),
    ]);
    look_at(&mut engine, 0.0, 0.0);
    engine
        .insert_underlay(CARD, 300.0, 300.0, Some("one"))
        .expect("a measured picture");
    engine.set_objects_snap(true);
    // Let go two units short of the card's left edge.
    drag(&mut engine, (300.0, 200.0), (177.0, 211.0));
    assert_close(get(&engine, "line").x, 177.0);
}

// ── Never played ────────────────────────────────────────────────────────────────────

#[test]
fn it_has_no_cue_and_no_moment_of_a_scene_has_it() {
    let (mut engine, id) = traced();
    let without = {
        let (mut other, id) = traced();
        other.remove_underlay(&id);
        other.scene_plan()
    };
    assert_eq!(
        engine.scene_plan(),
        without,
        "the scene is not a moment longer"
    );
    assert!(scene_cues(engine.get_scene().iter(), "one")
        .iter()
        .all(|cue| cue.id != id));

    assert!(painted(&engine).contains(&id), "at rest it is there");
    for t in [0.0, 10.0, 400.0, 60_000.0] {
        engine.set_playback("one", t);
        assert!(!painted(&engine).contains(&id), "at {t} ms");
    }
    // Nor of a scene told before the one being played.
    engine.clear_playback();
    assert!(
        painted(&engine).contains(&id),
        "and back once the show is over"
    );
}

#[test]
fn a_cel_has_no_cue_for_it_and_the_next_cel_does_not_take_it() {
    let (mut engine, id) = traced();
    engine.select(vec!["one".into()]);
    engine.set_scene_instant(true);
    assert!(scene_cues(engine.get_scene().iter(), "one")
        .iter()
        .all(|cue| cue.id != id));
    let next = engine.add_next_frame(true).expect("a frame is selected");
    let held: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|el| el.frame_id.as_deref() == Some(&next))
        .collect();
    assert_eq!(held.len(), 1, "the line and nothing else");
    engine.set_onion_skin(true);
    let view = engine.paint_view();
    let ghost = view.onion.get(next.as_str()).expect("a ghost");
    assert!(ghost.elements.iter().all(|el| el.id != id));
}

#[test]
fn a_film_has_it_in_no_picture_and_nothing_waits_for_it_to_be_decoded() {
    let (mut engine, id) = traced();
    assert!(engine.scene_pictures("one").is_empty());
    assert!(engine.board_pictures().is_empty());
    engine.begin_film(1920, 1080);
    assert!(!painted(&engine).contains(&id), "before the first scene");
    engine.set_playback("one", 100.0);
    assert!(!painted(&engine).contains(&id));
    engine.end_film();
}

#[test]
fn it_wants_no_plan_to_be_drawn_in_by() {
    let (engine, _) = traced();
    assert!(engine.pictures_wanting_plan().is_empty());
}

// ── In nothing the board makes ──────────────────────────────────────────────────────

#[test]
fn no_export_has_it_nor_is_measured_by_it() {
    let (mut engine, id) = traced();
    let options = ExportOptions::default();
    let mut bare = {
        let (mut other, id) = traced();
        other.remove_underlay(&id);
        other
    };
    for select in [vec![], vec!["one".to_string()], vec!["line".to_string()]] {
        let only = !select.is_empty();
        engine.select(select.clone());
        bare.select(select.clone());
        let scope = engine.export_scope(only, &options);
        let plain = bare.export_scope(only, &options);
        assert!(scope.elements.iter().all(|el| el.id != id), "{select:?}");
        assert_eq!(scope.elements.len(), plain.elements.len());
        assert_eq!(scope.frame, plain.frame, "{select:?}");
        // What the PNG, the thumbnail and the clipboard's picture are painted from.
        assert!(engine
            .export_view_of(&scope.frame, &scope.elements)
            .elements
            .iter()
            .all(|el| el.id != id));
        let svg = engine.export_svg_of(&scope, &options).expect("a drawing");
        assert!(!svg.contains("<image"), "{select:?}");
        assert!(!svg.contains(CARD));
    }
    assert_eq!(engine.export_frame(&options), bare.export_frame(&options));
}

#[test]
fn a_loose_one_does_not_grow_the_box_of_an_export() {
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: -500.0,
            y: -500.0,
            width: 2_000.0,
            height: 2_000.0,
        },
    );
    card.id = "card".into();
    card.data_url = Some(CARD.into());
    card.underlay = Some(true);
    let line = stroke_in("line", 0.0, 0.0, None);
    let engine = engine_with_scene(vec![card, line.clone()]);
    let bare = engine_with_scene(vec![line]);
    let options = ExportOptions::default();
    assert_eq!(engine.export_frame(&options), bare.export_frame(&options));
    assert_eq!(
        engine.export_scope(false, &options).frame,
        bare.export_scope(false, &options).frame
    );
}

#[test]
fn the_svg_that_draws_itself_does_not_have_it() {
    let (engine, _) = traced();
    let svg = engine
        .export_scene_svg("one", &ExportOptions::default())
        .expect("a scene");
    assert!(!svg.contains("<image"));
    assert!(!svg.contains(CARD));
}

#[test]
fn handed_to_the_writer_of_that_svg_directly_it_is_left_out_too() {
    let (engine, _) = traced();
    let all = engine.get_scene();
    let options = ExportOptions::default();
    let elements: Vec<&DrawElement> = all.iter().filter(|el| el.id != "one").collect();
    assert_eq!(elements.len(), 2, "the line and the picture");
    let svg = draw_engine::export::scene_svg::scene_that_draws_itself(
        &draw_engine::export::scene_svg::PlayedScene {
            id: "one",
            elements,
            cues: scene_cues(all.iter(), "one"),
            step: None,
            hand: None,
            frame: ExportFrame::for_elements(all.iter(), &options),
        },
        all.iter(),
        &options,
        engine.theme(),
        &draw_engine::text::Measure {
            cache: &draw_engine::text::MeasureCache::new(),
            line_width: &|line, font| line.chars().count() as f64 * font.size() * 0.6,
        },
    );
    assert!(!svg.contains("<image"));
}

#[test]
fn handed_to_a_writer_directly_it_is_still_left_out() {
    // Every door is shut, not only the one the app comes through.
    let (engine, id) = traced();
    let all = engine.get_scene();
    let refs: Vec<&DrawElement> = all.iter().collect();
    let options = ExportOptions::default();
    let frame = ExportFrame::for_elements(all.iter(), &options);
    let svg = scene_to_svg(&refs, &frame, &options, engine.theme());
    assert!(!svg.contains("<image"));
    assert!(engine
        .export_view_of(&frame, &refs)
        .elements
        .iter()
        .all(|el| el.id != id));
}

#[test]
fn the_scene_carried_in_a_png_does_not_have_it_and_the_boards_own_file_does() {
    let (engine, id) = traced();
    let all = engine.get_scene();
    let refs: Vec<&DrawElement> = all.iter().collect();
    let png = png::plain_png();
    let payload = scene_payload(&refs);
    let carrying = insert_text_chunk(&png, SCENE_FORMAT, &payload).expect("a png");
    let Restore::Payload(json) = restore(&carrying) else {
        panic!("a scene was put in it");
    };
    let back = elements_from_json(&json).expect("a scene");
    assert!(back.iter().all(|el| el.id != id));
    assert!(back.iter().any(|el| el.id == "line"));

    let saved = elements_from_json(&engine.export_json()).expect("a board");
    let card = saved
        .iter()
        .find(|el| el.id == id)
        .expect("the board keeps it");
    assert_eq!(card.underlay, Some(true));
    assert_eq!(card.data_url.as_deref(), Some(CARD));
}

#[test]
fn a_copied_scene_and_a_duplicated_one_leave_it_behind() {
    let (mut engine, id) = traced();
    engine.select(vec!["one".into()]);
    let copied = engine.copy_selection().expect("a scene is selected");
    let copied = elements_from_json(&copied).expect("a scene");
    assert!(copied.iter().any(|el| el.id == "line"));
    assert!(copied.iter().all(|el| el.id != id));
    engine.duplicate_selection(0.0, 600.0);
    assert_eq!(engine.tracing_facts().count, 1);
}

// ── Its strength is its own ─────────────────────────────────────────────────────────

#[test]
fn its_strength_never_reaches_the_pen() {
    let (mut engine, id) = traced();
    assert_close(engine.get_next_style().opacity, 100.0);
    engine.preview_underlay_strength(&id, 55.0);
    assert_close(get(&engine, &id).opacity, 55.0);
    engine.set_underlay_strength(&id, 40.0);
    assert_close(get(&engine, &id).opacity, 40.0);
    assert_close(engine.get_next_style().opacity, 100.0);
    engine.set_tool(DrawTool::Freedraw);
    drag(&mut engine, (400.0, 100.0), (500.0, 200.0));
    let drawn = engine
        .get_scene()
        .into_iter()
        .rfind(|el| el.kind == DrawElementType::Freedraw && el.id != "line")
        .expect("a stroke");
    assert_close(drawn.opacity, 100.0);

    // The whole drag of the slider is one step.
    engine.undo();
    engine.undo();
    assert_close(get(&engine, &id).opacity, 30.0);

    engine.set_underlay_strength(&id, 0.0);
    assert_close(get(&engine, &id).opacity, UNDERLAY_STRENGTH_MIN);
    engine.set_underlay_strength(&id, f64::NAN);
    assert_close(get(&engine, &id).opacity, UNDERLAY_STRENGTH_MIN);
    engine.set_underlay_strength("line", 20.0);
    assert_close(get(&engine, "line").opacity, 100.0);
}

#[test]
fn in_hand_it_is_not_what_the_panel_styles() {
    let (mut engine, id) = traced();
    assert!(engine.adjust_underlay(&id));
    let panel = engine.selection_style();
    assert_eq!(panel.count, 0, "its Opacity row would be the pen's");
    assert_eq!(panel.tracing.adjusting.as_deref(), Some(id.as_str()));
    engine.apply_style(DrawElementStylePatch {
        opacity: Some(80.0),
        ..Default::default()
    });
    assert_close(get(&engine, &id).opacity, 30.0);
    // Nor is it raised over what she drew.
    engine.reorder_selection(ZOrderMode::Front);
    assert_eq!(engine.get_scene()[0].id, id);
}

// ── Move or resize ──────────────────────────────────────────────────────────────────

#[test]
fn in_hand_it_moves_and_resizes_and_stays_locked_and_let_go_it_is_out_of_reach_again() {
    let (mut engine, id) = traced();
    assert!(engine.adjust_underlay(&id));
    // Pressed where the line lies over it: it is the picture that is in hand.
    drag(&mut engine, (220.0, 225.0), (240.0, 235.0));
    let moved = get(&engine, &id);
    assert_close(moved.x, 20.0);
    assert_close(moved.y, 10.0);
    assert_eq!(moved.locked, Some(true));
    assert_close(get(&engine, "line").x, 200.0);
    // It pokes out of its scene now, and is its scene's all the same.
    assert_eq!(moved.frame_id.as_deref(), Some("one"));
    // Also let go of with the pointer out of it.
    drag(&mut engine, (240.0, 235.0), (240.0, 535.0));
    assert_eq!(get(&engine, &id).frame_id.as_deref(), Some("one"));
    drag(&mut engine, (240.0, 535.0), (240.0, 235.0));
    assert_eq!(
        engine.tracing_facts().picture.map(|one| one.id),
        Some(id.clone())
    );

    // By a corner, past the scene: a detail traced large.
    let layout = selection_handles(&moved, engine.paint_view().handle_layout);
    let corner = layout
        .iter()
        .find(|point| point.kind == HandleKind::Se)
        .expect("a corner");
    drag(
        &mut engine,
        (corner.x, corner.y),
        (corner.x + 160.0, corner.y + 90.0),
    );
    let grown = get(&engine, &id);
    assert!(grown.width > moved.width + 100.0, "{}", grown.width);
    assert_eq!(grown.frame_id.as_deref(), Some("one"));
    assert_eq!(
        engine.tracing_facts().adjusting.as_deref(),
        Some(id.as_str())
    );

    // A click off it lets go, and then nothing picks it up.
    click(&mut engine, -80.0, -60.0);
    assert!(engine.get_selection().is_empty());
    assert_eq!(engine.tracing_facts().adjusting, None);
    drag(&mut engine, (500.0, 300.0), (560.0, 340.0));
    assert_eq!(get(&engine, &id), grown);

    // Nor does undoing a step it was in hand for bring it back into hand.
    engine.undo();
    assert!(engine.get_selection().is_empty());
}

#[test]
fn an_arrow_key_moves_it_in_hand_and_the_pen_lets_go_of_it() {
    let (mut engine, id) = traced();
    engine.adjust_underlay(&id);
    engine.nudge_selection(5.0, 0.0);
    assert_close(get(&engine, &id).x, 5.0);
    engine.set_tool(DrawTool::Freedraw);
    assert_eq!(engine.tracing_facts().adjusting, None);
    engine.set_tool(DrawTool::Select);
    engine.nudge_selection(5.0, 0.0);
    assert_close(get(&engine, &id).x, 5.0);
}

#[test]
fn it_goes_where_its_scene_goes_and_goes_with_it() {
    let (mut engine, id) = traced();
    engine.select(vec!["one".into()]);
    engine.nudge_selection(100.0, 0.0);
    assert_close(get(&engine, &id).x, 100.0);
    engine.delete_selection();
    assert!(!is_live(&engine, &id), "left, no click could take it away");
    assert!(
        is_live(&engine, "line"),
        "what she drew stays, as it always did"
    );
    engine.undo();
    assert!(is_live(&engine, &id));
    assert_eq!(get(&engine, &id).frame_id.as_deref(), Some("one"));
}

// ── A picture already on the board ──────────────────────────────────────────────────

#[test]
fn a_picture_on_the_board_becomes_one_and_an_ordinary_picture_again() {
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 50.0,
            width: 400.0,
            height: 300.0,
        },
    );
    card.id = "card".into();
    card.data_url = Some(CARD.into());
    card.group_ids = vec!["group".into()];
    let mut arrow = connector(700.0, 200.0, 505.0, 200.0, DrawElementType::Arrow);
    arrow.id = "arrow".into();
    let mut engine = engine_with_scene(vec![
        stroke_in("line", 200.0, 200.0, Some("one")),
        card,
        arrow,
        scene_at("one", 0.0, 0.0),
    ]);
    look_at(&mut engine, 0.0, 0.0);
    assert!(engine.set_underlay("card", true));
    let made = get(&engine, "card");
    assert_eq!(made.frame_id.as_deref(), Some("one"));
    assert!(made.group_ids.is_empty());
    assert_close(made.x, 100.0);
    assert_close(made.width, 400.0);
    assert_close(made.opacity, 30.0);
    // Under what is drawn, or the first line she draws again would be over it and the old
    // ones beneath.
    let order: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    assert_eq!(order[0], "card");
    // All of the above, for one that came this way.
    click(&mut engine, 450.0, 100.0);
    assert!(engine.get_selection().is_empty());
    let options = ExportOptions::default();
    let scope = engine.export_scope(false, &options);
    assert!(scope.elements.iter().all(|el| el.id != "card"));
    assert!(scene_cues(engine.get_scene().iter(), "one")
        .iter()
        .all(|cue| cue.id != "card"));
    assert!(!engine.set_underlay("card", true), "it is one already");

    engine.undo();
    assert_eq!(get(&engine, "card").underlay, None);
    assert_eq!(get(&engine, "card").group_ids, vec!["group".to_string()]);
    engine.redo();

    assert!(engine.set_underlay("card", false));
    let back = get(&engine, "card");
    assert_eq!((back.underlay, back.locked), (None, None));
    assert_close(back.opacity, 100.0);
    assert_eq!(engine.get_selection(), vec!["card".to_string()]);
    assert!(!engine.set_underlay("line", true), "only a picture is one");
}

// ── Hidden, and shown again ─────────────────────────────────────────────────────────

#[test]
fn hidden_it_is_not_painted_and_the_drawing_is_the_same() {
    let (mut engine, id) = traced();
    let before = engine.export_json();
    let kept = render::scroll::chrome_digest(&engine.paint_view());
    engine.set_underlays_shown(false);
    assert!(!painted(&engine).contains(&id));
    assert!(painted(&engine).contains(&"line".to_string()));
    assert!(engine.needs_frame());
    assert_ne!(
        render::scroll::chrome_digest(&engine.paint_view()),
        kept,
        "a kept picture with it in it is not used again"
    );
    assert_eq!(engine.export_json(), before);
    assert_eq!(engine.tracing_facts().count, 1);
    engine.set_underlays_shown(true);
    assert!(painted(&engine).contains(&id));
    assert_eq!(render::scroll::chrome_digest(&engine.paint_view()), kept);
}

#[test]
fn hidden_pictures_come_back_for_a_new_one_and_for_one_taken_in_hand() {
    let (mut engine, id) = traced();
    engine.set_underlays_shown(false);
    engine.adjust_underlay(&id);
    assert!(engine.underlays_shown());
    engine.set_underlays_shown(false);
    assert_eq!(engine.tracing_facts().adjusting, None);
    engine.insert_underlay(CARD, 10.0, 10.0, None);
    assert!(engine.underlays_shown());
}

#[test]
fn presented_or_recorded_they_are_off_the_board_and_her_own_choice_comes_back() {
    let (mut engine, id) = traced();
    engine.set_underlays_hushed(true);
    assert!(!painted(&engine).contains(&id));
    let facts = engine.tracing_facts();
    assert!(facts.shown && facts.hushed);
    assert!(!engine.adjust_underlay(&id), "nor is one taken in hand");
    // One chosen meanwhile stays off it too.
    let next = engine
        .insert_underlay(CARD, 10.0, 10.0, Some("one"))
        .expect("a measured picture")
        .id;
    assert!(!painted(&engine).contains(&next));
    engine.set_underlays_hushed(false);
    assert!(painted(&engine).contains(&next));

    engine.set_underlays_shown(false);
    engine.set_underlays_hushed(true);
    engine.set_underlays_hushed(false);
    assert!(
        !painted(&engine).contains(&next),
        "hidden before, hidden after"
    );
}

// ── Old boards, and other people ────────────────────────────────────────────────────

#[test]
fn a_board_without_one_is_read_and_written_as_it_was() {
    let mut locked = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 100.0,
        },
    );
    locked.id = "faint".into();
    locked.data_url = Some(CARD.into());
    locked.opacity = 30.0;
    locked.locked = Some(true);
    let mut engine = engine_with_scene(vec![locked, stroke_in("line", 20.0, 20.0, None)]);
    look_at(&mut engine, 0.0, 0.0);
    let json = engine.export_json();
    assert!(!json.contains("underlay"));
    let again = elements_from_json(&json).expect("a board");
    assert_eq!(scene_to_json(&again), json);
    // A picture made faint and locked by hand is an ordinary picture: painted, exported.
    assert!(painted(&engine).contains(&"faint".to_string()));
    let options = ExportOptions::default();
    let svg = engine
        .export_svg_of(&engine.export_scope(false, &options), &options)
        .expect("a drawing");
    assert!(svg.contains("<image"));
}

#[test]
fn the_word_on_anything_but_a_picture_is_dropped_on_the_way_in() {
    let mut shape = box_at(0.0, 0.0, 10.0, 10.0);
    shape.underlay = Some(true);
    assert!(!shape.is_underlay());
    let back = elements_from_json(&scene_to_json(&[shape])).expect("a board");
    assert_eq!(back[0].underlay, None);
}

#[test]
fn a_peer_gets_it_and_it_is_out_of_their_reach_too() {
    let (engine, id) = traced();
    let mut peer = engine_with_scene(vec![scene_at("one", 0.0, 0.0)]);
    look_at(&mut peer, 0.0, 0.0);
    assert!(peer.apply_remote_patch(&engine.export_json()));
    assert!(
        painted(&peer).contains(&id),
        "whoever shares the board sees it"
    );
    peer.select_all();
    assert!(!peer.get_selection().contains(&id));
    assert_eq!(peer.drawing_scene(), Some("one"));
}

// ── Found by two reviews, 2026-12-30 ────────────────────────────────────────────────

fn held(engine: &mut DrawEngine, id: &str) {
    let peer = serde_json::json!({ "id": "p", "name": "P", "color": "#f00", "holds": [id] });
    engine.set_peers(vec![serde_json::from_value(peer).expect("a peer")]);
}

#[test]
fn a_new_picture_does_not_delete_one_someone_else_holds() {
    let (mut engine, id) = traced();
    held(&mut engine, &id);
    let next = engine
        .insert_underlay(CARD, 400.0, 300.0, Some("one"))
        .expect("a measured picture")
        .id;
    assert!(is_live(&engine, &id), "it is in their hand");
    assert!(is_live(&engine, &next));
    // Over the other, under the drawing, and the one the rows are about.
    let order: Vec<String> = engine.get_scene().iter().map(|el| el.id.clone()).collect();
    assert_eq!(order, vec![id, next.clone(), "line".into(), "one".into()]);
    assert_eq!(engine.tracing_facts().picture.map(|one| one.id), Some(next));
}

#[test]
fn the_strength_of_one_someone_else_holds_is_not_changed() {
    let (mut engine, id) = traced();
    held(&mut engine, &id);
    engine.set_underlay_strength(&id, 80.0);
    assert_close(get(&engine, &id).opacity, UNDERLAY_STRENGTH);
}

#[test]
fn an_arrow_lets_go_of_a_picture_that_becomes_one() {
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 100.0,
            width: 300.0,
            height: 200.0,
        },
    );
    card.id = "card".into();
    card.data_url = Some(CARD.into());
    let mut engine = engine_with_scene(vec![card, scene_at("one", 0.0, 0.0)]);
    look_at(&mut engine, 0.0, 0.0);
    engine.set_tool(DrawTool::Arrow);
    drag(&mut engine, (650.0, 200.0), (405.0, 200.0));
    let arrow = engine.get_selection()[0].clone();
    assert!(get(&engine, &arrow).end_binding.is_some());
    assert!(engine.set_underlay("card", true));
    assert!(get(&engine, &arrow).end_binding.is_none());
}

#[test]
fn the_picture_under_a_point_is_the_one_a_menu_there_is_about() {
    let (mut engine, picture) = traced();
    let (x, y) = on_screen(&engine, 400.0, 225.0);
    assert_eq!(engine.underlay_at(x, y), Some(picture.as_str()));
    let (far_x, far_y) = on_screen(&engine, -900.0, -900.0);
    assert_eq!(engine.underlay_at(far_x, far_y), None);
    // Not one somebody else has in hand, nor one she cannot see.
    held(&mut engine, &picture);
    assert_eq!(engine.underlay_at(x, y), None);
    engine.set_peers(Vec::new());
    engine.set_underlays_shown(false);
    assert_eq!(engine.underlay_at(x, y), None);
}

#[test]
fn the_scene_a_picture_was_laid_in_is_shown_clear_of_the_panels() {
    let (mut engine, _) = traced();
    engine.select(Vec::new());
    engine.set_reduced_motion(true);
    engine.set_viewport_offsets(Offsets {
        left: 260.0,
        top: 60.0,
        ..Offsets::default()
    });
    assert!(engine.zoom_to_fit_scene("one"));
    let (left, top) = on_screen(&engine, 0.0, 0.0);
    let (right, bottom) = on_screen(&engine, 800.0, 450.0);
    assert!(left >= 260.0 && top >= 60.0, "{left} {top}");
    assert!(right <= 1000.0 && bottom <= 600.0, "{right} {bottom}");
    assert!(engine.get_selection().is_empty());
    assert!(!engine.zoom_to_fit_scene("gone"));
}

// ── Found by the reviewer of the pull request, 2026-12-30 ───────────────────────────

fn order_of(engine: &DrawEngine) -> Vec<String> {
    engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .map(|el| el.id)
        .collect()
}

fn card_in(id: &str, frame: Option<&str>) -> DrawElement {
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 100.0,
            y: 50.0,
            width: 400.0,
            height: 300.0,
        },
    );
    card.id = id.into();
    card.data_url = Some(CARD.into());
    card.frame_id = frame.map(Into::into);
    card
}

fn traced_card(frame: Option<&str>) -> DrawElement {
    let mut card = card_in("card", frame);
    card.underlay = Some(true);
    card.locked = Some(true);
    card.opacity = UNDERLAY_STRENGTH;
    card
}

#[test]
fn a_line_sent_back_does_not_go_under_it() {
    for mode in [ZOrderMode::Back, ZOrderMode::Backward] {
        let mut engine = engine_with_scene(vec![
            traced_card(Some("one")),
            stroke_in("a", 200.0, 200.0, Some("one")),
            stroke_in("b", 300.0, 200.0, Some("one")),
            scene_at("one", 0.0, 0.0),
        ]);
        engine.select(vec!["b".into()]);
        engine.reorder_selection(mode);
        assert_eq!(order_of(&engine), ["card", "b", "a", "one"], "{mode:?}");
        // Already the lowest line there is: nothing moves, and it takes no step.
        engine.reorder_selection(mode);
        assert_eq!(order_of(&engine), ["card", "b", "a", "one"], "{mode:?}");
        engine.undo();
        assert_eq!(order_of(&engine), ["card", "a", "b", "one"], "{mode:?}");
    }
}

#[test]
fn it_stays_over_its_ground_and_with_its_scene_whatever_is_reordered() {
    let ground = {
        let mut ground = filled(box_at(0.0, 0.0, 800.0, 450.0));
        ground.id = "ground".into();
        ground.frame_id = Some("one".into());
        ground
    };
    let scene = || {
        let mut engine = engine_with_scene(vec![
            stroke_in("loose", 1200.0, 200.0, None),
            ground.clone(),
            traced_card(Some("one")),
            stroke_in("line", 200.0, 200.0, Some("one")),
            scene_at("one", 0.0, 0.0),
        ]);
        look_at(&mut engine, 0.0, 0.0);
        engine
    };
    // One press, and the line is under the ground: no press is spent on the picture.
    let mut engine = scene();
    engine.select(vec!["line".into()]);
    engine.reorder_selection(ZOrderMode::Backward);
    assert_eq!(
        order_of(&engine),
        ["loose", "line", "ground", "card", "one"]
    );
    // The whole scene goes, and takes it along where it was.
    let mut engine = scene();
    engine.select(vec!["one".into()]);
    engine.reorder_selection(ZOrderMode::Back);
    assert_eq!(
        order_of(&engine),
        ["ground", "card", "line", "one", "loose"]
    );
    // And what is in no scene steps over the scene, picture and all.
    let mut engine = scene();
    engine.select(vec!["loose".into()]);
    engine.reorder_selection(ZOrderMode::Forward);
    assert_eq!(
        order_of(&engine),
        ["ground", "card", "line", "one", "loose"]
    );
}

#[test]
fn a_scene_deleted_leaves_the_picture_someone_else_holds() {
    let (mut engine, id) = traced();
    held(&mut engine, &id);
    let theirs = get(&engine, &id);
    engine.select(vec!["one".into()]);
    engine.delete_selection();
    assert!(!is_live(&engine, "one"));
    assert_eq!(get(&engine, &id), theirs, "it is in their hand");
    // Let go of, it is one in no scene, and goes as those do.
    engine.set_peers(Vec::new());
    assert_eq!(engine.remove_underlays(None), 1);
}

#[test]
fn a_scene_rubbed_out_leaves_the_picture_someone_else_holds() {
    let (mut engine, id) = traced();
    held(&mut engine, &id);
    let theirs = get(&engine, &id);
    engine.set_tool(DrawTool::Eraser);
    // Across the edge of the scene, clear of the line in it.
    drag(&mut engine, (600.0, 480.0), (600.0, 420.0));
    assert!(!is_live(&engine, "one"));
    assert_eq!(get(&engine, &id), theirs, "it is in their hand");
}

#[test]
fn a_picture_that_is_no_longer_one_is_not_in_hand() {
    let board = || {
        let mut engine = engine_with_scene(vec![
            card_in("card", Some("one")),
            stroke_in("line", 200.0, 200.0, Some("one")),
            scene_at("one", 0.0, 0.0),
        ]);
        look_at(&mut engine, 0.0, 0.0);
        engine.select(vec!["card".into()]);
        assert!(engine.set_underlay("card", true));
        assert!(engine.adjust_underlay("card"));
        engine
    };
    // By an undo of what made it one.
    let mut engine = board();
    engine.undo();
    assert_eq!(engine.get_selection(), ["card"]);
    assert_eq!(engine.tracing_facts().adjusting, None);
    engine.reorder_selection(ZOrderMode::Front);
    assert_eq!(order_of(&engine), ["line", "one", "card"]);

    // By somebody else.
    let mut engine = board();
    let mut theirs = get(&engine, "card");
    theirs.underlay = None;
    theirs.locked = None;
    theirs.version += 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] });
    assert!(engine.apply_remote_patch(&patch.to_string()));
    assert_eq!(engine.tracing_facts().adjusting, None);
    engine.select(vec!["card".into()]);
    engine.reorder_selection(ZOrderMode::Front);
    assert_eq!(order_of(&engine), ["line", "one", "card"]);
}

#[test]
fn what_is_pinned_to_a_picture_that_becomes_one_is_not_carried_by_it() {
    let mut card = card_in("card", Some("one"));
    card.acts = Some(vec![Act {
        over: Some(0.0),
        dx: Some(50.0),
        ..Act::new(0.0)
    }]);
    let mut hand = stroke_in("hand", 200.0, 200.0, Some("one"));
    hand.joint = Some(Joint {
        to: Some("card".into()),
        ..Joint::at(0.0, 0.0)
    });
    let mut engine = engine_with_scene(vec![card, hand, scene_at("one", 0.0, 0.0)]);
    let pinned_to = |engine: &mut DrawEngine| {
        engine.select(vec!["hand".into()]);
        let rig = engine.selection_style().enter.expect("a stroke enters").rig;
        match rig.joint {
            Shared::All(joint) => joint.and_then(|joint| joint.to),
            Shared::Mixed => panic!("one stroke"),
        }
    };
    let carried = |engine: &DrawEngine| {
        let scene = engine.get_scene();
        let shown = draw_engine::scene::rig::scene_motion(scene.iter(), |_| true, 1000.0);
        let posed = draw_engine::scene::rig::scene_pose(scene.iter(), |_| Some(1000.0), |_| true);
        [shown, posed].map(|moved| moved.get("hand").is_some_and(|by| !by.is_still()))
    };
    assert_eq!(
        carried(&engine),
        [true, true],
        "by a picture in the drawing"
    );
    assert_eq!(pinned_to(&mut engine).as_deref(), Some("card"));
    assert!(engine.set_underlay("card", true));
    assert_eq!(carried(&engine), [false, false], "by one in no video");
    assert_eq!(pinned_to(&mut engine), None, "and it says so");
}

#[test]
fn one_made_at_another_scale_does_not_change_the_scale_of_an_export() {
    let mut card = traced_card(None);
    card.size_scale = Some(1_000_000.0);
    let line = stroke_in("line", 0.0, 0.0, None);
    let engine = engine_with_scene(vec![card, line.clone()]);
    let bare = engine_with_scene(vec![line]);
    let options = ExportOptions::default();
    assert_eq!(engine.export_frame(&options), bare.export_frame(&options));
}

/// Put aside by its scene being made smaller, it is what is traced there all the same; a
/// stroke the smaller scene no longer reaches is let go.
#[test]
fn a_scene_shrunk_clear_of_it_keeps_it() {
    let (mut engine, id) = traced();
    engine.adjust_underlay(&id);
    engine.nudge_selection(500.0, 0.0);
    let mut far = stroke_in("far", 600.0, 100.0, Some("one"));
    far.locked = None;
    let mut board = engine.get_scene();
    board.push(far);
    engine.set_scene(Scene::new(board));
    look_at(&mut engine, 0.0, 0.0);
    engine.select(vec!["one".into()]);
    let layout = selection_handles(&get(&engine, "one"), engine.paint_view().handle_layout);
    let side = layout
        .iter()
        .find(|point| point.kind == HandleKind::E)
        .expect("a side");
    drag(&mut engine, (side.x, side.y), (side.x - 400.0, side.y));
    let scene = get(&engine, "one");
    assert!(
        scene.x + scene.width < get(&engine, &id).x,
        "setup: clear of it"
    );
    assert_eq!(get(&engine, "far").frame_id, None);
    assert_eq!(get(&engine, &id).frame_id.as_deref(), Some("one"));
}
