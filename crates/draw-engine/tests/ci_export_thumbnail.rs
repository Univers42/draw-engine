//! The thumbnail export: the longest side is capped in Rust, the scene is not embedded,
//! and no scene shape makes the canvas zero pixels wide or tall.
//!
//! Rasterising needs a browser, so the PNG itself is not decoded here: what is pinned is
//! the canvas the browser is asked for (`pixel_width` x `pixel_height`) and the options the
//! binding builds, which are the two things that decide the picture's size and its bytes.

mod common;
use common::*;
use draw_engine::*;
use std::time::Instant;

const MAX: f64 = THUMBNAIL_MAX_SIDE;

fn thumbnail_canvas(engine: &DrawEngine) -> (u32, u32) {
    let options = thumbnail_options(false);
    let scope = engine.export_scope(false, &options);
    let frame = fit_thumbnail(scope.frame);
    (frame.pixel_width(), frame.pixel_height())
}

fn grid_of(count: usize) -> Vec<DrawElement> {
    (0..count)
        .map(|i| box_at((i % 200) as f64 * 40.0, (i / 200) as f64 * 40.0, 30.0, 30.0))
        .collect()
}

#[test]
fn the_scale_halves_a_frame_twice_the_cap() {
    assert_close(thumbnail_scale(960.0, 480.0, MAX), 0.5);
}

#[test]
fn a_small_frame_is_never_scaled_up() {
    assert_close(thumbnail_scale(200.0, 100.0, MAX), 1.0);
}

#[test]
fn a_degenerate_frame_scales_by_one() {
    for (w, h) in [
        (0.0, 0.0),
        (-5.0, 10.0),
        (10.0, 0.0),
        (f64::NAN, 10.0),
        (f64::INFINITY, 10.0),
        (10.0, f64::NEG_INFINITY),
    ] {
        assert_close(thumbnail_scale(w, h, MAX), 1.0);
    }
}

#[test]
fn the_thumbnail_options_embed_no_scene_at_scale_one() {
    let options = thumbnail_options(true);
    assert!(!options.embed_scene);
    assert!(options.dark_mode);
    assert_close(options.scale, 1.0);
    assert!(!thumbnail_options(false).dark_mode);
}

#[test]
fn a_big_scene_comes_out_at_most_the_cap_on_its_longest_side() {
    let engine = engine_with_scene(vec![box_at(0.0, 0.0, 4000.0, 1000.0)]);
    let (w, h) = thumbnail_canvas(&engine);
    assert!(w <= 480 && h <= 480, "{w}x{h}");
    assert!(w >= 479, "the longest side should use the cap, got {w}");
    assert!(h >= 1);
}

#[test]
fn a_sliver_scene_still_has_both_sides_at_least_one_pixel() {
    let engine = engine_with_scene(vec![box_at(0.0, 0.0, 100000.0, 1.0)]);
    let (w, h) = thumbnail_canvas(&engine);
    assert!(w <= 480, "{w}");
    assert!(h >= 1, "height collapsed to {h}");
}

#[test]
fn a_tall_sliver_scene_still_has_both_sides_at_least_one_pixel() {
    let engine = engine_with_scene(vec![box_at(0.0, 0.0, 1.0, 100000.0)]);
    let (w, h) = thumbnail_canvas(&engine);
    assert!(h <= 480, "{h}");
    assert!(w >= 1, "width collapsed to {w}");
}

#[test]
fn an_empty_scene_does_not_panic_and_is_at_least_one_pixel() {
    let engine = engine_with_scene(vec![]);
    let (w, h) = thumbnail_canvas(&engine);
    assert!(w >= 1 && h >= 1 && w <= 480 && h <= 480, "{w}x{h}");
}

#[test]
fn a_zero_by_zero_frame_is_fitted_without_panicking() {
    let options = thumbnail_options(false);
    let mut frame = ExportFrame::for_bounds(
        draw_engine::WorldBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 0.0,
        },
        &ExportOptions {
            padding: 0.0,
            ..options
        },
    );
    frame = fit_thumbnail(frame);
    assert!(frame.pixel_width() >= 1 && frame.pixel_height() >= 1);
}

#[test]
fn twenty_thousand_elements_fit_the_cap() {
    let engine = engine_with_scene(grid_of(20_000));
    let started = Instant::now();
    let (w, h) = thumbnail_canvas(&engine);
    let elapsed = started.elapsed();
    eprintln!("native thumbnail framing of 20000 elements: {elapsed:?}");
    assert!(w <= 480 && h <= 480 && w >= 1 && h >= 1, "{w}x{h}");
}

#[test]
fn the_scene_is_not_embedded_by_the_thumbnail_options() {
    // The PNG path embeds exactly when `embed_scene` is set (wasm/export.rs), and the
    // default is true: the thumbnail must be the one that says otherwise.
    assert!(ExportOptions::default().embed_scene);
    assert!(!thumbnail_options(false).embed_scene);
}

// --- What a run of the picture costs -------------------------------------------------------------

#[test]
fn a_run_of_the_small_picture_works_out_no_box_of_the_board() {
    use draw_engine::render::bounds::boxes_worked_out;
    let engine = engine_with_scene(grid_of(2_000));
    let scope = engine.export_scope(false, &thumbnail_options(false));
    let frame = fit_thumbnail(scope.frame);

    let before = boxes_worked_out();
    let paper = engine.export_view_of(&frame, &[]);
    assert_eq!(boxes_worked_out() - before, 0, "the paper alone");
    assert!(paper.elements.is_empty());

    let before = boxes_worked_out();
    let run = engine.export_view_of(&frame, &scope.elements[..8]);
    assert_eq!(run.elements.len(), 8);
    let boxes = boxes_worked_out() - before;
    assert!(boxes <= 8, "{boxes} boxes for a run of eight");
}

#[test]
fn an_export_while_a_scene_is_played_is_on_the_films_paper() {
    let mut film = frame_at_origin(300.0);
    film.id = "film".into();
    let mut engine = engine_with_scene(vec![film]);
    engine.set_film(None, Some(Some("#fffce8")));
    let frame = engine.export_scope(false, &thumbnail_options(false)).frame;
    let paper = |engine: &DrawEngine| {
        let before = draw_engine::render::bounds::boxes_worked_out();
        let paper = engine.export_view_of(&frame, &[]).theme.background;
        let boxes = draw_engine::render::bounds::boxes_worked_out() - before;
        assert!(boxes <= 1, "the frame's, for its name: {boxes}");
        paper
    };
    assert_eq!(paper(&engine), engine.theme().background, "at rest");
    engine.set_playback("film", 0.0);
    assert_eq!(paper(&engine).to_lowercase(), "#fffce8");
}

// --- A picture made over several calls -----------------------------------------------------------

/// What a picture part-way keeps is good for as long as `ThumbnailOf` is what it was, so
/// whatever changes what is painted, or the box it is painted in, has to change it.
#[test]
fn a_picture_part_way_is_begun_again_by_whatever_changes_it_and_by_nothing_else() {
    let mut frame = frame_at_origin(300.0);
    frame.id = "frame".into();
    let named = |id: &str, x: f64| {
        let mut shape = box_at(x, 0.0, 50.0, 50.0);
        shape.id = id.into();
        shape
    };
    // A font's arrival is only something to a board with words on it.
    let mut words = text_at(0.0, 400.0, 100.0, 25.0);
    words.text = Some("Hi".into());
    words.font_family = Some(5);
    let mut engine = engine_with_measure(vec![named("a", 400.0), named("b", 500.0), words, frame]);
    engine.select(vec!["a".into(), "b".into()]);

    let begun = ThumbnailOf::now(&engine, false);
    engine.pan_by(40.0, 30.0);
    engine.zoom_at(10.0, 10.0, 0.25);
    assert_eq!(begun, ThumbnailOf::now(&engine, false), "the camera");
    engine.select(vec!["a".into()]);
    engine.select(vec!["a".into(), "b".into()]);
    assert_eq!(begun, ThumbnailOf::now(&engine, false), "the selection");
    assert_ne!(begun, ThumbnailOf::now(&engine, true), "dark or light");

    type Edit = fn(&mut DrawEngine);
    let edits: [(&str, Edit); 11] = [
        ("a move", |engine| engine.nudge_selection(5.0, 0.0)),
        ("a resize", |engine| {
            engine.set_camera(Camera::default());
            engine.select(vec!["b".into()]);
            let shape = engine.get_selected_elements().pop().expect("there");
            let layout = HandleLayout::screen(8.0, 26.0, engine.camera.scale);
            let corner = selection_handles(&shape, layout)
                .into_iter()
                .find(|handle| handle.kind == HandleKind::Se)
                .expect("a corner");
            engine.begin_pointer(corner.x, corner.y, false, false);
            engine.move_pointer(corner.x + 20.0, corner.y + 20.0, false, false);
            engine.end_pointer();
            let now = engine.get_selected_elements().pop().expect("there");
            assert!(now.width > shape.width, "setup: the corner was taken");
        }),
        ("a turn", |engine| engine.set_selection_angle(30.0)),
        ("the order", |engine| {
            engine.select(vec!["a".into()]);
            engine.reorder_selection(ZOrderMode::Front);
            engine.select(vec!["a".into(), "b".into()]);
        }),
        ("a group", DrawEngine::group_selection),
        ("an undo", DrawEngine::undo),
        ("a frame round them", |engine| {
            assert!(engine.wrap_selection_in_frame().is_some());
        }),
        ("a peer's patch", |engine| {
            let mut theirs = engine.get_selected_elements().pop().expect("there");
            theirs.width = 80.0;
            theirs.version += 10;
            let patch = serde_json::json!({
                "type": "osidraw", "version": 1, "elements": [theirs],
            });
            assert!(engine.apply_remote_patch(&patch.to_string()));
        }),
        ("a deletion", |engine| {
            engine.select(vec!["a".into()]);
            engine.delete_selection();
        }),
        ("a font", DrawEngine::fonts_loaded),
        ("a theme", |engine| {
            let mut theme = engine.theme().clone();
            theme.background = "#123456".into();
            engine.set_theme(theme);
        }),
    ];
    for (what, edit) in edits {
        let begun = ThumbnailOf::now(&engine, false);
        edit(&mut engine);
        assert_ne!(begun, ThumbnailOf::now(&engine, false), "{what}");
    }
}

/// A picture as far as it was painted: how many times it was begun, and of each run since,
/// the elements and how many frames' names.
#[derive(Default)]
struct Painted {
    begun: usize,
    runs: Vec<(Vec<String>, usize)>,
}

/// One step with the time up after every run, painted into `painted`.
fn step(
    kept: Option<ThumbnailJob<()>>,
    engine: &DrawEngine,
    painted: &std::cell::RefCell<Painted>,
) -> Option<ThumbnailJob<()>> {
    let begin = |_: (u32, u32), paper: &PaintView| {
        assert!(paper.elements.is_empty() && paper.frame_names.is_empty());
        let mut painted = painted.borrow_mut();
        painted.begun += 1;
        painted.runs.clear();
        Some(())
    };
    let lay = |(): &(), view: &PaintView| {
        let ids = view.elements.iter().map(|el| el.id.clone()).collect();
        let names = view.frame_names.len();
        painted.borrow_mut().runs.push((ids, names));
    };
    match thumbnail_step(kept, engine, false, begin, lay, || true) {
        Some(ThumbnailStep::PartWay(job)) => Some(*job),
        Some(ThumbnailStep::Whole(())) => None,
        None => panic!("begin never fails here"),
    }
}

/// Lines, whose boxes are counted as they are measured, and a frame with a name.
fn lines_and_a_frame(count: usize) -> Vec<DrawElement> {
    let line = |i: usize| {
        let x = 1_000.0 + i as f64 * 20.0;
        connector(x, 0.0, x + 10.0, 50.0, DrawElementType::Line)
    };
    let mut all = vec![frame_at_origin(300.0)];
    all.extend((0..count).map(line));
    all
}

#[test]
fn a_step_that_goes_on_with_the_picture_measures_nothing_of_the_board_again() {
    use draw_engine::scene::{geometry::point_boxes_worked_out, store::scene_walks};
    let engine = engine_with_scene(lines_and_a_frame(2_000));
    let painted = std::cell::RefCell::default();
    let job = step(None, &engine, &painted);

    let (boxes, walks) = (point_boxes_worked_out(), scene_walks());
    let job = step(job, &engine, &painted);
    let (boxes, walks) = (point_boxes_worked_out() - boxes, scene_walks() - walks);
    assert!(job.is_some(), "setup: part-way");
    assert_eq!(painted.borrow().begun, 1);
    // Its elements are listed, and that is the one walk: no frame's name is looked for.
    assert_eq!((boxes, walks), (0, 1), "boxes and walks of a second step");
}

#[test]
fn a_picture_in_steps_is_everything_once_in_order_with_the_names_on_the_last() {
    let mut shapes = lines_and_a_frame(22);
    shapes[3].is_deleted = true;
    shapes[7].kind = DrawElementType::Image;
    shapes[7].underlay = Some(true);
    let engine = engine_with_scene(shapes);
    let painted = std::cell::RefCell::default();
    let mut job = step(None, &engine, &painted);
    while job.is_some() {
        job = step(job, &engine, &painted);
    }
    let Painted { begun, runs } = painted.into_inner();
    assert_eq!(begun, 1);
    let names: Vec<usize> = runs.iter().map(|(_, names)| *names).collect();
    assert_eq!(names, [0, 0, 1]);
    let order: Vec<String> = runs.into_iter().flat_map(|(ids, _)| ids).collect();
    let scope = engine.export_scope(false, &thumbnail_options(false));
    let whole: Vec<String> = scope.elements.iter().map(|el| el.id.clone()).collect();
    assert_eq!(whole.len(), 21, "setup: one deleted, one underlay");
    assert_eq!(order, whole);
}

#[test]
fn an_edit_part_way_begins_the_picture_again_from_its_first_element() {
    let mut engine = engine_with_scene(lines_and_a_frame(20));
    let painted = std::cell::RefCell::default();
    let job = step(None, &engine, &painted);
    let job = step(job, &engine, &painted);
    assert_eq!(painted.borrow().runs.len(), 2, "setup");
    let last = engine.get_scene().last().expect("there").id.clone();
    engine.select(vec![last]);
    engine.nudge_selection(500.0, 0.0);
    step(job, &engine, &painted);
    assert_eq!(painted.borrow().begun, 2);
    assert_eq!(painted.borrow().runs.len(), 1);
}
