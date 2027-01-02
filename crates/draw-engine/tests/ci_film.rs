//! A board as a film: its rate and paper on every frame, the size of its picture, and a
//! scene laid in that picture exactly (`scene/film.rs`, `engine/film.rs`).
//!
//! No oracle — Excalidraw makes no video. What is held here is what a person would see:
//! nothing beside the scene in the picture, the same line in every size of it, a step that
//! is a whole number of pictures at the rate she chose, and the board exactly as it was
//! when the film is done.

mod common;
use common::*;
use draw_engine::*;

const FILM: (u32, u32) = (1920, 1080);

fn frame(id: &str, x: f64, y: f64, width: f64, height: f64) -> DrawElement {
    let mut frame = box_at(x, y, width, height);
    frame.id = id.into();
    frame.kind = DrawElementType::Frame;
    frame
}

fn bounds(x: f64, y: f64, width: f64, height: f64) -> WorldBounds {
    WorldBounds {
        min_x: x,
        min_y: y,
        max_x: x + width,
        max_y: y + height,
    }
}

fn timing_of(engine: &DrawEngine, id: &str) -> Option<SceneTiming> {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .and_then(|element| element.scene)
}

fn two_scenes() -> Vec<DrawElement> {
    vec![
        frame("one", 0.0, 0.0, 1920.0, 1080.0),
        frame("two", 3000.0, 0.0, 1920.0, 1080.0),
    ]
}

#[test]
fn a_film_takes_the_shape_most_of_its_scenes_have_and_says_how_many_are_barred() {
    let (wide, tall) = ((1600.0, 900.0), (900.0, 1600.0));
    let size = |scenes: &[(f64, f64)], shape, short| {
        let made = film_size(scenes, shape, short, None).expect("a film");
        (made.width, made.height, made.barred)
    };
    assert_eq!(size(&[wide], FilmShape::Scenes, 1080.0), (1920, 1080, 0));
    assert_eq!(size(&[tall], FilmShape::Scenes, 1080.0), (1080, 1920, 0));
    assert_eq!(size(&[tall], FilmShape::Scenes, 720.0), (720, 1280, 0));
    assert_eq!(
        size(&[wide, tall, tall], FilmShape::Scenes, 1080.0),
        (1080, 1920, 1),
        "two of three are tall"
    );
    assert_eq!(
        size(&[wide, tall], FilmShape::Scenes, 1080.0),
        (1920, 1080, 1),
        "as many of each: the first's"
    );
    assert_eq!(
        size(&[wide, wide], FilmShape::Vertical, 1080.0),
        (1080, 1920, 2)
    );
    assert_eq!(size(&[wide], FilmShape::Square, 720.0), (720, 720, 1));
    assert_eq!(film_size(&[], FilmShape::Landscape, 1080.0, None), None);
    assert_eq!(
        film_size(&[(0.0, 10.0)], FilmShape::Scenes, 1080.0, None),
        None
    );
}

#[test]
fn a_films_sides_are_even_and_no_longer_than_a_phone_can_play() {
    for (width, height) in [(641.0, 320.0), (333.3, 777.7), (10_000.0, 90.0), (1.0, 1.0)] {
        for short in [480.0, 720.0, 1080.0] {
            let made =
                film_size(&[(width, height)], FilmShape::Scenes, short, None).expect("a film");
            assert_eq!(
                (made.width % 2, made.height % 2),
                (0, 0),
                "{width} x {height}"
            );
            assert!(f64::from(made.width.max(made.height)) <= MAX_FILM_SIDE);
            assert!(made.width >= 2 && made.height >= 2);
        }
    }
}

#[test]
fn a_scene_of_the_films_shape_covers_it_to_the_last_pixel_and_has_no_bars() {
    for scene in [
        bounds(0.0, 0.0, 1600.0, 900.0),
        bounds(-812.7, 9_321.4, 1919.6, 1080.3),
        bounds(0.001, 0.002, 0.016, 0.009),
    ] {
        let camera = film_fit(&scene, FILM);
        let left = scene.min_x * camera.scale + camera.x;
        let right = scene.max_x * camera.scale + camera.x;
        let top = scene.min_y * camera.scale + camera.y;
        let foot = scene.max_y * camera.scale + camera.y;
        assert!(left <= 1e-6 && left > -1.0, "left edge at {left}");
        assert!(
            (1920.0 - 1e-6..1921.0).contains(&right),
            "right edge at {right}"
        );
        assert!(top <= 1e-6 && top > -1.0, "top edge at {top}");
        assert!((1080.0 - 1e-6..1081.0).contains(&foot), "foot at {foot}");
        assert!(film_bars(&film_window(&scene, FILM), FILM).is_empty());
    }
}

/// Every shape within 2.4 to 1 and some far past it, a side at a time: what a person drags
/// a frame to.
fn many_shapes() -> impl Iterator<Item = (f64, f64)> {
    let near = (300..=900)
        .step_by(7)
        .flat_map(|width| (300..=900).step_by(11).map(move |height| (width, height)))
        .filter(|&(width, height)| width.max(height) * 10 <= width.min(height) * 24);
    near.chain([
        (640, 457),
        (5000, 777),
        (4000, 160),
        (2560, 1097),
        (160, 4000),
    ])
    .map(|(width, height)| (f64::from(width), f64::from(height)))
}

#[test]
fn a_film_is_never_wider_than_asked_though_the_limit_is_odd_or_broken() {
    for most in [481.0, 481.5, 480.0, 3.9, 2.0] {
        for scene in [(1.0, 1.0), (16.0, 9.0), (9.0, 16.0)] {
            let made = film_size(&[scene], FilmShape::Scenes, 1080.0, Some(most)).expect("a film");
            assert!(
                f64::from(made.width) <= most,
                "{scene:?} held to {most} is {} wide",
                made.width
            );
        }
    }
    // No even picture is that narrow.
    assert_eq!(
        film_size(&[(1.0, 1.0)], FilmShape::Scenes, 1080.0, Some(1.9)),
        None
    );
}

#[test]
fn a_film_of_one_scene_has_no_line_of_paper_beside_it_whatever_the_scenes_shape() {
    let mut lined = Vec::new();
    for (width, height) in many_shapes() {
        // The two sizes she picks, and a picture held to 480 wide, whose short side is
        // then no whole number of pixels.
        for (side, widest) in [(720.0, None), (1080.0, None), (1080.0, Some(480.0))] {
            let made =
                film_size(&[(width, height)], FilmShape::Scenes, side, widest).expect("a film");
            let film = (made.width, made.height);
            assert!(
                widest.is_none_or(|most| f64::from(film.0) <= most),
                "{width} x {height} is {film:?}"
            );
            let scene = bounds(12.0, -7.0, width, height);
            let camera = film_fit(&scene, film);
            // Not only no bar in whole pixels: no part of a pixel of paper at an edge.
            let covered = scene.min_x * camera.scale + camera.x <= 1e-6
                && scene.min_y * camera.scale + camera.y <= 1e-6
                && scene.max_x * camera.scale + camera.x >= f64::from(film.0) - 1e-6
                && scene.max_y * camera.scale + camera.y >= f64::from(film.1) - 1e-6;
            if made.barred > 0 || !covered {
                lined.push((width, height, film));
            }
        }
    }
    assert!(
        lined.is_empty(),
        "{} films have a line of paper at an edge, the first {:?}",
        lined.len(),
        &lined[..lined.len().min(4)]
    );
}

#[test]
fn a_scene_of_another_shape_is_whole_in_the_film_with_paper_on_two_sides() {
    let tall = bounds(100.0, 50.0, 900.0, 1600.0);
    let camera = film_fit(&tall, FILM);
    assert_close(camera.scale, 1080.0 / 1600.0);
    let window = film_window(&tall, FILM);
    // 900 units at 0.675: 607.5 pixels, centred in 1920.
    assert_close(window.y, 0.0);
    assert_close(window.height, 1080.0);
    assert!((window.width - 607.5).abs() <= 1.0, "{window:?}");
    let bars = film_bars(&window, FILM);
    assert_eq!(bars.len(), 2, "one each side: {bars:?}");
    let covered: f64 = bars.iter().map(|bar| bar.width * bar.height).sum();
    assert_close(covered + window.width * window.height, 1920.0 * 1080.0);
}

#[test]
fn a_line_is_as_wide_against_the_scene_in_every_size_of_the_film() {
    // A line's width in the picture is its own times the camera's: against the scene's
    // side in the picture it is a number that no size may change.
    let scene = bounds(40.0, 40.0, 1080.0, 1920.0);
    let share = |film: (u32, u32)| {
        let camera = film_fit(&scene, film);
        4.0 * camera.scale / film_window(&scene, film).width
    };
    let whole = share((1080, 1920));
    assert_close(whole, 4.0 / 1080.0);
    for film in [(720, 1280), (1920, 1080), (1080, 1080), (270, 480)] {
        assert!(
            (share(film) - whole).abs() < whole * 0.002,
            "{film:?}: {} against {whole}",
            share(film)
        );
    }
}

#[test]
fn bars_open_as_the_camera_flies_to_a_scene_of_another_shape_and_never_between_two_alike() {
    let (wide, tall) = (
        bounds(0.0, 0.0, 1600.0, 900.0),
        bounds(0.0, 0.0, 900.0, 1600.0),
    );
    let (from, to) = (film_window(&wide, FILM), film_window(&tall, FILM));
    assert_eq!(window_between(&from, &to, 0.0), from);
    assert_eq!(window_between(&from, &to, 1.0), to);
    let half = window_between(&from, &to, 0.5);
    assert!(half.width < from.width && half.width > to.width);
    for at in [0.0, 0.3, 0.99] {
        assert!(film_bars(&window_between(&from, &from, at), FILM).is_empty());
    }
}

#[test]
fn a_films_rate_and_paper_are_written_on_every_frame_as_one_step() {
    let mut engine = engine_with_scene(two_scenes());
    assert_eq!(
        engine.film_facts(),
        FilmFacts {
            rate: 30,
            paper: None
        }
    );
    assert!(engine.set_film(Some(25), Some(Some("#FFFCE8"))));
    for id in ["one", "two"] {
        let timing = timing_of(&engine, id).expect("timing");
        assert_eq!(timing.rate, Some(25), "{id}");
        assert_eq!(timing.paper.as_deref(), Some("#fffce8"), "{id}");
    }
    assert_eq!(engine.film_facts().rate, 25);
    assert!(
        !engine.set_film(Some(25), None),
        "the same again writes nothing"
    );
    engine.undo();
    assert_eq!(timing_of(&engine, "one"), None, "one step for all of it");
    assert_eq!(timing_of(&engine, "two"), None);

    assert!(!engine.set_film(Some(29), None), "no such rate");
    assert!(
        !engine.set_film(None, Some(Some("url(x)"))),
        "no such paper"
    );
    assert!(engine.set_film(None, Some(Some("#ffffff"))));
    assert!(engine.set_film(None, Some(None)), "back to the board's own");
    assert_eq!(timing_of(&engine, "one"), None);
}

#[test]
fn a_step_is_that_many_pictures_at_the_rate_she_chose() {
    let mut engine = engine_with_scene(two_scenes());
    engine.select(vec!["one".into()]);
    engine.set_scene_step(2);
    let step = |engine: &DrawEngine| engine.selection_style().scene.expect("a scene").step_ms;
    assert_close(step(&engine).expect("stepped"), 2000.0 / 30.0);
    engine.set_film(Some(25), None);
    assert_close(step(&engine).expect("stepped"), 80.0);
    // Stored by something else and no rate at all: the usual one, never a division by it.
    let mut odd = frame("odd", 0.0, 0.0, 10.0, 10.0);
    odd.scene = Some(SceneTiming {
        rate: Some(0),
        step: Some(2),
        ..SceneTiming::default()
    });
    assert_close(scene_rate(&odd), PICTURES_A_SECOND);
}

#[test]
fn a_new_scene_is_made_with_what_the_film_is_made_with() {
    let mut engine = engine_with_scene(two_scenes());
    engine.set_film(Some(25), Some(Some("#f8f9fa")));
    let made = engine.add_scenes(
        SceneShape::Landscape,
        &[ScriptLine {
            note: "Bonjour.".into(),
            words: 1,
            name: None,
        }],
        None,
    );
    let timing = timing_of(&engine, &made[0]).expect("timing");
    assert_eq!(timing.rate, Some(25));
    assert_eq!(timing.paper.as_deref(), Some("#f8f9fa"));

    // A flipbook's first cel is still made of a frame nobody timed: the film's rate is not
    // a timing of its own.
    engine.select(vec!["one".into()]);
    let cel = engine.add_next_frame(false).expect("a cel");
    let first = timing_of(&engine, "one").expect("timing");
    assert_eq!(first.instant, Some(true), "the one it follows is a cel too");
    assert_eq!((first.rate, first.hold), (Some(25), Some(CEL_HOLD_MS)));
    assert_eq!(timing_of(&engine, &cel).expect("timing").rate, Some(25));

    // And a board nobody chose anything on writes nothing on a new frame.
    let mut plain = engine_with_scene(vec![frame("one", 0.0, 0.0, 100.0, 100.0)]);
    let made = plain.add_scenes(
        SceneShape::Square,
        &[ScriptLine {
            note: "Un.".into(),
            words: 1,
            name: None,
        }],
        None,
    );
    let timing = timing_of(&plain, &made[0]).expect("timing");
    assert_eq!((timing.rate, timing.paper), (None, None));
}

#[test]
fn a_document_that_says_no_rate_is_written_back_without_one() {
    let engine = engine_with_scene(two_scenes());
    let json = engine.export_json();
    assert!(!json.contains("\"rate\"") && !json.contains("\"paper\""));
}

#[test]
fn a_film_paints_the_scene_alone_and_gives_the_board_back_as_it_was() {
    let mut selected = box_at(100.0, 100.0, 200.0, 100.0);
    selected.id = "a".into();
    selected.frame_id = Some("one".into());
    let mut scenes = two_scenes();
    scenes.push(selected);
    let mut engine = engine_with_scene(scenes);
    engine.set_viewport(1300.0, 700.0, 2.0);
    engine.set_camera(Camera {
        x: 12.0,
        y: 34.0,
        scale: 0.5,
    });
    engine.set_grid(GridSettings {
        enabled: true,
        ..GridSettings::default()
    });
    engine.select(vec!["a".into()]);
    engine.set_now(1000.0);
    engine.pan_by(3.0, 0.0);
    assert!(engine.in_motion(), "setup: the camera has just moved");
    let camera = engine.camera;
    engine.drain_events();
    let before = engine.export_json();

    engine.begin_film(1920, 1080);
    assert!(engine.filming());
    // The window is resized under it: that is for afterwards.
    engine.set_viewport(1000.0, 600.0, 2.0);
    assert!(engine.film_scene("one", 5_000.0, 5_000.0));
    {
        let view = engine.paint_view();
        assert_eq!((view.width, view.height), (1920.0, 1080.0));
        assert_close(view.dpr, 1.0);
        assert!(
            !view.in_motion,
            "a picture is the picture, never a quick one"
        );
        assert!(!view.grid.enabled, "no grid in a film");
        assert!(view.selected.is_empty() && view.frame_names.is_empty());
        assert_close(view.camera.scale, 1.0);
        assert_close(view.camera.x, 0.0);
    }
    assert!(!engine.film_scene("gone", 0.0, 0.0));
    let events = engine.drain_events();
    assert!(events.camera.is_none(), "the board's camera has not moved");
    assert!(events.scene_delta.is_none());

    engine.end_film();
    assert!(!engine.filming());
    assert_eq!(
        engine.viewport(),
        (1000.0, 600.0, 2.0),
        "the window it has now"
    );
    assert_eq!(engine.camera, camera);
    assert_eq!(engine.get_selection(), vec!["a".to_owned()]);
    assert!(engine.paint_view().grid.enabled);
    assert_eq!(engine.export_json(), before, "nothing was written");
    engine.end_film();
}

#[test]
fn a_flight_shows_nothing_of_the_scene_it_goes_to_and_closes_its_bars_on_the_way() {
    let mut late = box_at(3100.0, 100.0, 50.0, 50.0);
    late.id = "late".into();
    late.frame_id = Some("tall".into());
    let mut engine = engine_with_scene(vec![
        frame("one", 0.0, 0.0, 1920.0, 1080.0),
        frame("tall", 3000.0, 0.0, 1080.0, 1920.0),
        late,
    ]);
    engine.begin_film(1920, 1080);
    let there = engine.film_fit("tall", FILM).expect("a fit");
    assert!(engine.film_flight("one", "tall", 0.0, there, 100.0));
    assert!(engine.film_bars().is_empty());
    assert!(engine
        .playback_reveal()
        .get("late")
        .is_some_and(|reveal| reveal.progress <= 0.0));
    assert!(engine.film_flight("one", "tall", 0.5, there, 200.0));
    let opening = engine.film_bars();
    assert!(engine.film_scene("tall", 0.0, 300.0));
    let open = engine.film_bars();
    assert_eq!((opening.len(), open.len()), (2, 2));
    assert!(opening[0].width < open[0].width);
}

#[test]
fn a_played_scene_is_on_the_films_paper_in_the_inks_it_was_drawn_in_whatever_the_theme() {
    let mut engine = engine_with_scene(two_scenes());
    let mut dark = dark_theme();
    dark.dark_ink = true;
    engine.set_theme(dark.clone());
    engine.set_playback("one", 0.0);
    assert_eq!(
        engine.paint_view().theme,
        dark,
        "no paper chosen: the board as it is on this screen"
    );
    engine.clear_playback();
    engine.set_film(None, Some(Some("#fffce8")));
    assert_eq!(engine.paint_view().theme, dark, "the board is not changed");
    engine.set_playback("one", 0.0);
    let theme = engine.paint_view().theme;
    assert_eq!(theme.background, "#fffce8");
    assert!(
        !theme.dark_ink,
        "no colour is turned for a dark sheet on a light paper"
    );
}

// ---------------------------------------------------------------------------
// The kept picture, between the board and a film of it
// ---------------------------------------------------------------------------

use draw_engine::render::scroll::{kept_key, layer_key, plan_layer, KeptPart, LayerKey, LayerPlan};

/// The pictures the painter keeps for the view there is: the whole one, and the two kept
/// round what is live.
fn kept_for(engine: &DrawEngine) -> [(LayerKey, Camera); 3] {
    let view = engine.paint_view();
    [
        (layer_key(&view), view.camera),
        (kept_key(&view, KeptPart::Below, 0), view.camera),
        (kept_key(&view, KeptPart::Above, 0), view.camera),
    ]
}

/// What is done with each picture `kept` for the view there is now.
fn plans(kept: &[(LayerKey, Camera); 3], engine: &DrawEngine) -> Vec<LayerPlan> {
    kept.iter()
        .zip(kept_for(engine))
        .map(|(&was, (key, camera))| plan_layer(Some(was), key, camera))
        .collect()
}

/// A still scene shown by the board exactly as its film shows it: a window of the film's
/// size, the film's camera, no grid, the same moment.
fn shown_as_filmed() -> DrawEngine {
    let mut engine = engine_with_scene(two_scenes());
    engine.set_viewport(f64::from(FILM.0), f64::from(FILM.1), 1.0);
    engine.set_grid(GridSettings {
        enabled: false,
        ..GridSettings::default()
    });
    engine.set_camera(engine.film_fit("one", FILM).expect("the scene"));
    engine.set_playback_at("one", 60_000.0, Some(60_000.0));
    engine
}

#[test]
fn a_film_is_not_handed_a_picture_kept_for_the_board() {
    // The board leaves out the lines in no colour and a film does not
    // (`render/ink.rs` › `PaintedFor`), so the same view of the two is two pictures.
    let mut engine = shown_as_filmed();
    let board = kept_for(&engine);
    assert_eq!(
        plans(&board, &engine),
        vec![LayerPlan::Reuse; 3],
        "setup: the board keeps its own"
    );
    engine.begin_film(FILM.0, FILM.1);
    assert!(engine.film_scene("one", 60_000.0, 60_000.0));
    assert_eq!(
        kept_for(&engine)[0].1,
        board[0].1,
        "setup: at the same camera"
    );
    assert_eq!(plans(&board, &engine), vec![LayerPlan::Redraw; 3]);
}

#[test]
fn the_board_is_not_handed_a_picture_kept_for_a_film() {
    let mut engine = shown_as_filmed();
    engine.clear_playback();
    // As the page has them while it presents, or makes a film: in neither picture.
    engine.set_underlays_hushed(true);
    engine.begin_film(FILM.0, FILM.1);
    let film = kept_for(&engine);
    // Given back before a scene was in it: nothing of the board has moved meanwhile.
    engine.end_film();
    assert_eq!(plans(&film, &engine), vec![LayerPlan::Redraw; 3]);
}

#[test]
fn a_film_of_a_still_scene_keeps_its_first_picture() {
    let mut engine = shown_as_filmed();
    engine.begin_film(FILM.0, FILM.1);
    let mut kept = kept_for(&engine);
    let mut painted = 0;
    for picture in 0..10 {
        assert!(engine.film_scene("one", 60_000.0 + f64::from(picture), 60_000.0));
        painted += usize::from(plans(&kept, &engine)[0] != LayerPlan::Reuse);
        kept = kept_for(&engine);
    }
    assert!(painted <= 1, "{painted} of ten painted whole");
}

#[test]
fn a_film_takes_the_shape_of_the_scenes_of_its_own_video() {
    let frames = (0..19)
        .map(|i| {
            let mut f = if i < 7 {
                frame(&i.to_string(), 0.0, 0.0, 900.0, 1600.0)
            } else {
                frame(&i.to_string(), 0.0, 0.0, 1600.0, 900.0)
            };
            f.film = Some(if i < 7 { "Tall" } else { "Wide" }.into());
            f
        })
        .collect();
    let size = engine_with_scene(frames)
        .film_size(FilmShape::Scenes, 1080.0, None, Some("0"))
        .unwrap();
    assert_eq!((size.width, size.height, size.barred), (1080, 1920, 0));
}

#[test]
fn a_flight_stays_within_its_video() {
    let mut frames = two_scenes();
    frames[1].film = Some("Deck".into());
    let mut engine = engine_with_scene(frames);
    engine.begin_film(FILM.0, FILM.1);
    let camera = engine.film_fit("two", FILM).unwrap();
    assert!(!engine.film_flight("one", "two", 0.5, camera, 100.0));
}
