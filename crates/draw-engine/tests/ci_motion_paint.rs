//! What the painter is handed for a thing the show has moved: one placement, and the edge
//! of its scene to cut it off at.
//!
//! No oracle — Excalidraw animates nothing. The painter (`wasm/paint.rs`) is browser-only
//! and decides nothing: `render/reveal.rs` › `placed` says where an element goes and how
//! strongly it is painted, and `PaintView::frame_clips` says what is cut off. Both are
//! native, so both are tests here; what the pixels then look like is `e2e/motion.spec.ts`.

mod common;
use common::*;
use draw_engine::render::reveal::{arriving, placed, travels, Placed};
use draw_engine::scene::motion::{apply, element_matrix, moved, mul, Motion, MotionKind, STILL};
use draw_engine::*;

const FRAME: &str = "scene";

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

fn inside(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element
}

fn moving(mut element: DrawElement, kind: MotionKind) -> DrawElement {
    element.motion = Some(vec![Motion::new(kind)]);
    element
}

fn entering(mut element: DrawElement, kind: EnterKind) -> DrawElement {
    element.enter = Some(Entrance {
        kind: Some(kind),
        ..Entrance::default()
    });
    element
}

fn coming_in(kind: EnterKind, progress: f64) -> Option<Reveal> {
    Some(Reveal {
        progress,
        kind,
        ..Reveal::BLANK
    })
}

fn assert_matrix(got: [f64; 6], want: [f64; 6], why: &str) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-9, "{why}: got {got:?}, wanted {want:?}");
    }
}

#[test]
fn only_the_four_entrances_that_move_a_thing_travel() {
    for kind in [
        EnterKind::Build,
        EnterKind::Drop,
        EnterKind::Slide,
        EnterKind::Grow,
    ] {
        assert!(travels(kind), "{kind:?}");
    }
    for kind in [
        EnterKind::Draw,
        EnterKind::Fade,
        EnterKind::Pop,
        EnterKind::None,
    ] {
        assert!(!travels(kind), "{kind:?}");
    }
}

/// The common case, and the one the painter's fast path hangs on: nothing to add.
#[test]
fn a_thing_the_show_leaves_where_it_rests_is_placed_by_nothing() {
    let stone = box_at(100.0, 200.0, 80.0, 60.0);
    assert_eq!(placed(&stone, None, None, None), None);
    // Traced, faded or popped, it is drawn where it stands: those looks are the painter's.
    for kind in [
        EnterKind::Draw,
        EnterKind::Fade,
        EnterKind::Pop,
        EnterKind::None,
    ] {
        assert_eq!(placed(&stone, None, coming_in(kind, 0.4), None), None);
    }
}

#[test]
fn a_moving_thing_is_put_where_its_motion_says_at_its_own_strength() {
    let cloud = moving(box_at(100.0, 200.0, 80.0, 60.0), MotionKind::Bob);
    // A quarter of a bob: 6 units up the page.
    let now = moved(&cloud, None, 350.0);
    let at = placed(&cloud, None, None, Some(&now)).expect("it moves");
    assert_matrix(at.lead, [1.0, 0.0, 0.0, 1.0, 0.0, -6.0], "the lead");
    assert_matrix(at.matrix, [1.0, 0.0, 0.0, 1.0, 100.0, 194.0], "the matrix");
    assert_close(at.alpha, 1.0);
    // What the model says the painter sets.
    assert_matrix(at.matrix, now.transform(&cloud), "Moved::transform");
}

/// A turned line turns about the middle of its points. Displaced, the middle moves — and
/// the line must not be turned about that.
#[test]
fn a_line_that_changes_shape_keeps_the_transform_it_has_at_rest() {
    let mut water = connector(100.0, 300.0, 400.0, 300.0, DrawElementType::Line);
    water.points = Some(vec![[0.0, 0.0], [100.0, 0.0], [200.0, 40.0], [300.0, 0.0]]);
    water.angle = 0.5;
    let water = moving(water, MotionKind::Wave);
    let now = moved(&water, None, 450.0);
    let drawn = now.deformed(&water).expect("a wave moves the points");
    assert_ne!(
        element_matrix(&drawn),
        element_matrix(&water),
        "the displaced copy would be turned about somewhere else"
    );
    let at = placed(&water, None, None, Some(&now)).expect("it moves");
    assert_matrix(at.lead, STILL, "a wave carries the line nowhere");
    assert_matrix(at.matrix, element_matrix(&water), "at rest");
}

#[test]
fn an_arriving_thing_is_put_where_its_entrance_says_and_as_clear_as_it_says() {
    let stone = box_at(100.0, 200.0, 80.0, 60.0);
    // A tenth of the way up: 84 units below its place less what it has risen, and 40% there.
    let (lift, alpha) = arriving(&stone, EnterKind::Build, 0.1);
    let at = placed(&stone, None, coming_in(EnterKind::Build, 0.1), None).expect("it travels");
    assert_matrix(at.lead, lift, "the lead");
    assert_matrix(at.matrix, mul(lift, element_matrix(&stone)), "the matrix");
    assert_close(at.alpha, alpha);
    assert_close(at.alpha, 0.4);
    let corner = apply(at.matrix, [0.0, 0.0]);
    assert_close(corner[0], 100.0);
    assert!(corner[1] > 200.0 + 60.0, "still wholly below its place");

    // Grown about its base: half-way, the middle of its bottom edge is where it will be.
    let at = placed(&stone, None, coming_in(EnterKind::Grow, 0.3), None).expect("it grows");
    let base = apply(at.matrix, [40.0, 60.0]);
    assert_close(base[0], 140.0);
    assert_close(base[1], 260.0);
    assert!(apply(at.matrix, [0.0, 0.0])[1] > 200.0, "and it is shorter");
}

/// The words on a stone rise with the stone, not by their own height.
#[test]
fn a_label_travels_exactly_as_far_as_its_piece() {
    let stone = box_at(100.0, 200.0, 200.0, 120.0);
    let mut words = text_at(160.0, 250.0, 80.0, 20.0);
    words.container_id = Some(stone.id.clone());
    let reveal = coming_in(EnterKind::Build, 0.0);
    let (piece, _) = arriving(&stone, EnterKind::Build, 0.0);
    let (alone, _) = arriving(&words, EnterKind::Build, 0.0);
    assert_ne!(piece, alone, "the words are shorter than the stone");
    let at = placed(&words, Some(&stone), reveal, None).expect("it travels");
    assert_matrix(at.lead, piece, "the stone's way");
    assert_matrix(at.matrix, mul(piece, element_matrix(&words)), "the words");
    // Grown, the words shrink toward the foot of the stone, not toward their own.
    let (piece, _) = arriving(&stone, EnterKind::Grow, 0.2);
    let at = placed(&words, Some(&stone), coming_in(EnterKind::Grow, 0.2), None).expect("grows");
    assert_matrix(at.lead, piece, "about the stone's base");
}

/// A label written on a sign that sways is still being written while the sign moves: its
/// motion goes in front of everything. A turn and a slide, because the order of those two
/// is not nothing — two shifts would land in the same place either way round.
#[test]
fn a_motion_goes_in_front_of_an_entrance() {
    let sign = box_at(100.0, 200.0, 80.0, 60.0);
    // A quarter turn about the origin of the world.
    let carried = draw_engine::scene::motion::Moved {
        matrix: [0.0, 1.0, -1.0, 0.0, 0.0, 0.0],
        points: None,
        hidden: false,
    };
    // Half-way through a slide: 40 units to the left of its place.
    let (slide, _) = arriving(&sign, EnterKind::Slide, 0.5);
    assert_matrix(slide, [1.0, 0.0, 0.0, 1.0, -40.0, 0.0], "the slide");
    let at = placed(
        &sign,
        None,
        coming_in(EnterKind::Slide, 0.5),
        Some(&carried),
    )
    .expect("both");
    // Slid, then turned: what was 40 to the left is 40 up the page. Turned, then slid,
    // would be `[0, 1, -1, 0, -40, 0]`.
    assert_matrix(
        at.lead,
        [0.0, 1.0, -1.0, 0.0, 0.0, -40.0],
        "motion · entrance",
    );
    assert_matrix(at.lead, mul(carried.matrix, slide), "motion · entrance");
    assert_eq!(
        at,
        Placed {
            lead: at.lead,
            matrix: mul(at.lead, element_matrix(&sign)),
            alpha: 1.0,
        }
    );
}

// The edge of the scene: a frame is a window, and what the show moves is cut off at it.

fn clipped(engine: &DrawEngine) -> Vec<String> {
    let mut ids: Vec<String> = engine.paint_view().frame_clips.into_keys().collect();
    ids.sort();
    ids
}

#[test]
fn what_moves_is_cut_off_at_the_edge_of_its_scene_and_only_while_it_moves() {
    let scene = vec![
        scene_frame(),
        // Wholly inside at rest, and drifting 40 units each way: past the edge.
        moving(
            inside(box_at(940.0, 200.0, 50.0, 40.0), "cloud"),
            MotionKind::Drift,
        ),
        // Wholly inside and still: nothing of it ever sticks out.
        inside(box_at(400.0, 200.0, 50.0, 40.0), "rock"),
    ];
    let mut engine = engine_with_scene(scene);
    assert!(
        clipped(&engine).is_empty(),
        "at rest nothing moves, and nothing inside its frame is clipped"
    );

    engine.set_playback(FRAME, 1e6);
    assert_eq!(clipped(&engine), ["cloud"]);
    let clip = engine.paint_view().frame_clips["cloud"];
    assert_eq!(clip, frame_clip_bounds(&scene_frame()));

    engine.clear_playback();
    assert!(clipped(&engine).is_empty(), "and at rest again");
}

#[test]
fn what_travels_in_is_cut_off_at_the_edge_of_its_scene_until_it_has_arrived() {
    let scene = vec![
        scene_frame(),
        // 320 units from the left, it starts outside the window it slides into.
        entering(
            inside(box_at(20.0, 200.0, 50.0, 40.0), "sign"),
            EnterKind::Slide,
        ),
        entering(
            inside(box_at(400.0, 200.0, 50.0, 40.0), "ghost"),
            EnterKind::Fade,
        ),
    ];
    let mut engine = engine_with_scene(scene);
    // Half-way in.
    engine.set_playback(FRAME, SLIDE_MS / 2.0);
    assert_eq!(clipped(&engine), ["sign"]);
    // The sign is there; the ghost is fading in where it stands.
    engine.set_playback(FRAME, SLIDE_MS + CUE_GAP_MS + FADE_MS / 2.0);
    assert!(clipped(&engine).is_empty(), "a fade goes nowhere");
    // An export is the drawing as it is: nothing of the show is in it.
    engine.set_playback(FRAME, SLIDE_MS / 2.0);
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(engine.export_view(&frame).frame_clips.is_empty());
}
