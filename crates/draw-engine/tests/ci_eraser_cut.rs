//! The eraser in Cut mode: only what is under the ring goes.
//!
//! In Object mode — the oracle's, and the default — a sweep that touches a stroke takes
//! all of it. Cut mode takes the part the ring passed over and leaves the rest as pieces:
//! `prompt/design.md`'s "Delete partially intersected freehand paths", and the same for
//! lines and arrows. Excalidraw has nothing of the kind (`eraser/index.ts@1118751f`), so
//! the rules here are the owner's, and each test names one:
//!
//! - nothing in the document changes until the release, as with marking; Escape lets it go;
//! - a piece is an element of the same kind and look, in the same group and frame, sitting
//!   where the original sat in the stack;
//! - what was attached to an end stays with the piece that still has that end.

mod common;
use common::*;
use draw_engine::scene::geometry::distance_to_segment;
use draw_engine::selection::linear::{path_cubics, path_point_at_fraction, world_points};
use draw_engine::*;

/// The eraser's reach at the default size, on a board at 100%.
const REACH: f64 = 10.0;

fn alive(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|e| !e.is_deleted)
        .collect()
}

fn kinds(engine: &DrawEngine, kind: DrawElementType) -> Vec<DrawElement> {
    alive(engine)
        .into_iter()
        .filter(|e| e.kind == kind)
        .collect()
}

/// A straight, sharp-cornered line 2 wide from `(x1, y1)` to `(x2, y2)`.
fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> DrawElement {
    let mut element = connector(x1, y1, x2, y2, DrawElementType::Line);
    element.roundness = None;
    element.stroke_width = 2.0;
    element
}

/// The horizontal line every simple case cuts: y = 200, from x = 100 to 500.
fn long_line() -> DrawElement {
    line(100.0, 200.0, 500.0, 200.0)
}

fn cutter(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = engine_with_scene(elements);
    engine.set_tool(DrawTool::Eraser);
    assert_eq!(engine.set_eraser_mode(EraserMode::Cut), EraserMode::Cut);
    engine
}

/// A sweep straight down through `x`, from y = 100 to y = 300, button still held.
fn sweep_down_held(engine: &mut DrawEngine, x: f64) {
    engine.begin_pointer(x, 100.0, false, false);
    engine.move_pointer(x, 300.0, false, false);
}

fn sweep_down(engine: &mut DrawEngine, x: f64) {
    sweep_down_held(engine, x);
    engine.end_pointer();
}

/// A piece's two ends in the world, left one first.
fn ends(element: &DrawElement) -> (Point, Point) {
    let points = world_points(element);
    let (a, b) = (points[0], points[points.len() - 1]);
    if a.x <= b.x {
        (a, b)
    } else {
        (b, a)
    }
}

/// The pieces left of a horizontal cut, leftmost first.
fn left_to_right(mut pieces: Vec<DrawElement>) -> Vec<DrawElement> {
    pieces.sort_by(|a, b| ends(a).0.x.total_cmp(&ends(b).0.x));
    pieces
}

#[test]
fn a_sweep_across_a_line_leaves_two_lines_with_the_gap_the_ring_showed() {
    let mut engine = cutter(vec![long_line()]);
    sweep_down(&mut engine, 300.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Line));
    assert_eq!(pieces.len(), 2, "one line cut once is two lines");
    // The ink is the stroke, and the stroke carries half its width past its centre line:
    // the centre line is cut where that ink would still be inside the ring.
    let gap = REACH + 1.0;
    let (left_start, left_end) = ends(&pieces[0]);
    let (right_start, right_end) = ends(&pieces[1]);
    assert_point_close(left_start, Point { x: 100.0, y: 200.0 });
    assert_point_close(
        left_end,
        Point {
            x: 300.0 - gap,
            y: 200.0,
        },
    );
    assert_point_close(
        right_start,
        Point {
            x: 300.0 + gap,
            y: 200.0,
        },
    );
    assert_point_close(right_end, Point { x: 500.0, y: 200.0 });
}

/// The guard on all of it: the mode nobody asked to change is the eraser as it was.
#[test]
fn object_mode_still_deletes_the_whole_line() {
    let mut engine = engine_with_scene(vec![long_line()]);
    engine.set_tool(DrawTool::Eraser);
    assert_eq!(engine.eraser_mode(), EraserMode::Object);
    sweep_down(&mut engine, 300.0);
    assert!(alive(&engine).is_empty());
}

#[test]
fn a_click_cuts_what_is_under_the_ring() {
    let mut engine = cutter(vec![long_line()]);
    engine.begin_pointer(300.0, 200.0, false, false);
    engine.end_pointer();
    assert_eq!(kinds(&engine, DrawElementType::Line).len(), 2);
}

#[test]
fn a_miss_cuts_nothing_and_is_no_step() {
    let mut engine = cutter(vec![long_line()]);
    let before = engine.export_json();
    engine.begin_pointer(300.0, 100.0, false, false);
    engine.move_pointer(300.0, 180.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
    assert!(
        !engine.debug_state().scene.can_undo,
        "a cut that cut nothing made a step"
    );
}

#[test]
fn nothing_in_the_document_changes_until_release() {
    let mut engine = cutter(vec![long_line()]);
    let before = engine.export_json();
    sweep_down_held(&mut engine, 300.0);
    assert_eq!(
        engine.export_json(),
        before,
        "the document changed mid-sweep"
    );
    engine.end_pointer();
    assert_ne!(engine.export_json(), before);
}

/// While the button is down the pieces are what is painted, in place of the line.
#[test]
fn the_preview_paints_the_pieces_in_place_of_the_line() {
    let original = long_line();
    let id = original.id.clone();
    let mut engine = cutter(vec![original]);
    assert_eq!(engine.paint_view().elements.len(), 1);

    sweep_down_held(&mut engine, 300.0);
    let view = engine.paint_view();
    assert_eq!(
        view.elements.len(),
        2,
        "the painter was not handed the pieces"
    );
    for piece in &view.elements {
        assert_eq!(
            piece.id, id,
            "a piece is painted as part of what it was cut from"
        );
        let (start, end) = ends(piece);
        assert!(
            end.x <= 300.0 - REACH || start.x >= 300.0 + REACH,
            "a painted piece runs under the ring: {start:?}..{end:?}"
        );
    }
    assert!(
        engine.debug_live().contains(&id),
        "the line is in the cached layer, where its whole length is still drawn"
    );
}

#[test]
fn an_export_mid_cut_shows_the_uncut_line() {
    let mut engine = cutter(vec![long_line()]);
    sweep_down_held(&mut engine, 300.0);
    let scene = engine.get_scene();
    let all: Vec<&DrawElement> = scene.iter().collect();
    let frame = engine.export_frame(&ExportOptions::default());
    let view = engine.export_view_of(&frame, &all);
    assert_eq!(view.elements.len(), 1);
    let (start, end) = ends(view.elements[0]);
    assert_close(end.x - start.x, 400.0);
}

#[test]
fn escape_mid_cut_restores_everything() {
    let mut engine = cutter(vec![long_line()]);
    let before = engine.export_json();
    sweep_down_held(&mut engine, 300.0);
    engine.cancel_pointer();

    assert_eq!(engine.paint_view().elements.len(), 1, "the pieces stayed");
    assert!(engine.debug_live().is_empty());
    // The release that follows an Escape is still coming, and must cut nothing.
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
    assert!(!engine.debug_state().scene.can_undo);
}

#[test]
fn leaving_the_eraser_mid_cut_lets_it_go() {
    let mut engine = cutter(vec![long_line()]);
    let before = engine.export_json();
    sweep_down_held(&mut engine, 300.0);
    engine.set_tool(DrawTool::Select);
    assert_eq!(engine.paint_view().elements.len(), 1);
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
}

#[test]
fn a_cut_is_one_undo() {
    let original = long_line();
    let mut engine = cutter(vec![original.clone()]);
    // Three cuts in one sweep: four pieces, one step.
    engine.begin_pointer(200.0, 100.0, false, false);
    engine.move_pointer(200.0, 300.0, false, false);
    engine.move_pointer(300.0, 300.0, false, false);
    engine.move_pointer(300.0, 100.0, false, false);
    engine.move_pointer(400.0, 100.0, false, false);
    engine.move_pointer(400.0, 300.0, false, false);
    engine.end_pointer();
    assert_eq!(kinds(&engine, DrawElementType::Line).len(), 4);

    engine.undo();
    let back = alive(&engine);
    assert_eq!(back.len(), 1, "one undo did not give the line back whole");
    assert_eq!(back[0].id, original.id);
    assert_eq!(back[0].points, original.points);
    assert_close(back[0].x, original.x);

    engine.redo();
    assert_eq!(kinds(&engine, DrawElementType::Line).len(), 4);
}

/// One piece is the line it was cut from — same id — so whatever names that line still
/// names something. The longest, so it is the one a person would call "the line".
#[test]
fn the_longest_piece_is_still_the_line() {
    let original = long_line();
    let mut engine = cutter(vec![original.clone()]);
    sweep_down(&mut engine, 200.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Line));
    assert_eq!(pieces.len(), 2);
    assert_ne!(pieces[0].id, original.id, "the short piece kept the id");
    assert_eq!(pieces[1].id, original.id);
}

#[test]
fn a_piece_looks_like_what_it_was_cut_from_and_stays_in_its_group() {
    let mut original = long_line();
    original.stroke_color = "#e03131".into();
    original.stroke_style = StrokeStyle::Dashed;
    original.opacity = 60.0;
    original.group_ids = vec!["g1".into()];
    let mut other = line(100.0, 400.0, 500.0, 400.0);
    other.group_ids = vec!["g1".into()];
    let other_before = other.clone();
    let mut engine = cutter(vec![original, other]);
    sweep_down(&mut engine, 300.0);

    let all = alive(&engine);
    assert_eq!(all.len(), 3, "the group's other member was cut or taken");
    let untouched = all.iter().find(|e| e.id == other_before.id).unwrap();
    assert_eq!(untouched.points, other_before.points);
    for piece in all.iter().filter(|e| e.id != other_before.id) {
        assert_eq!(piece.stroke_color, "#e03131");
        assert_eq!(piece.stroke_style, StrokeStyle::Dashed);
        assert_close(piece.opacity, 60.0);
        assert_eq!(piece.group_ids, vec!["g1".to_string()]);
    }
}

/// A piece is where the line was in the stack, not on top of the board.
#[test]
fn the_pieces_sit_where_the_line_sat_in_the_stack() {
    let below = filled(box_at(0.0, 400.0, 50.0, 50.0));
    let above = filled(box_at(100.0, 400.0, 50.0, 50.0));
    let (below_id, above_id) = (below.id.clone(), above.id.clone());
    let mut engine = cutter(vec![below, long_line(), above]);
    sweep_down(&mut engine, 300.0);

    let order: Vec<(String, DrawElementType)> =
        alive(&engine).into_iter().map(|e| (e.id, e.kind)).collect();
    assert_eq!(order.len(), 4);
    assert_eq!(order[0].0, below_id);
    assert_eq!(order[1].1, DrawElementType::Line);
    assert_eq!(order[2].1, DrawElementType::Line);
    assert_eq!(order[3].0, above_id);
}

#[test]
fn a_locked_line_is_not_cut() {
    let mut locked = long_line();
    locked.locked = Some(true);
    let before = locked.clone();
    let mut engine = cutter(vec![locked]);
    sweep_down(&mut engine, 300.0);
    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].points, before.points);
}

#[test]
fn a_line_a_peer_holds_is_not_cut() {
    let held = long_line();
    let id = held.id.clone();
    let mut engine = cutter(vec![held]);
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: vec![id],
        preview: Vec::new(),
    }]);
    sweep_down(&mut engine, 300.0);
    assert_eq!(alive(&engine).len(), 1);
}

/// Someone takes hold of the line while it is being cut: the cut lets go of it, as every
/// other gesture does of what a peer takes.
#[test]
fn a_line_a_peer_takes_mid_cut_is_let_go() {
    let taken = long_line();
    let id = taken.id.clone();
    let mut engine = cutter(vec![taken]);
    let before = engine.export_json();
    sweep_down_held(&mut engine, 300.0);
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: vec![id],
        preview: Vec::new(),
    }]);
    assert_eq!(engine.paint_view().elements.len(), 1, "still painted cut");
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
}

/// What is not a stroke, an outline or an area is not cut — and in Cut mode it is not
/// taken whole either: a text erased because a line beside it was being trimmed is the
/// worse surprise.
#[test]
fn what_cannot_be_cut_is_left_alone() {
    let text = text_at(250.0, 180.0, 100.0, 40.0);
    let mut note = box_at(250.0, 150.0, 100.0, 100.0);
    note.kind = DrawElementType::StickyNote;
    let mut engine = cutter(vec![text, note, frame_at_origin(150.0)]);
    let before = engine.export_json();
    sweep_down(&mut engine, 300.0);
    engine.begin_pointer(0.0, 75.0, false, false);
    engine.move_pointer(500.0, 75.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
}

#[test]
fn a_line_wholly_under_the_ring_is_deleted_and_undo_brings_it_back() {
    let dot = line(296.0, 200.0, 304.0, 200.0);
    let id = dot.id.clone();
    let mut engine = cutter(vec![dot]);
    sweep_down(&mut engine, 300.0);
    assert!(alive(&engine).is_empty());

    engine.undo();
    let back = alive(&engine);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].id, id);
}

/// A sliver left between two passes is debris, not a line anyone would keep.
#[test]
fn debris_shorter_than_the_stroke_is_dropped() {
    let mut engine = cutter(vec![long_line()]);
    // Two passes 23 apart: each takes 11 either side, leaving one unit between them.
    engine.begin_pointer(300.0, 100.0, false, false);
    engine.move_pointer(300.0, 300.0, false, false);
    engine.move_pointer(323.0, 300.0, false, false);
    engine.move_pointer(323.0, 100.0, false, false);
    engine.end_pointer();
    assert_eq!(
        kinds(&engine, DrawElementType::Line).len(),
        2,
        "the sliver between the passes was kept as an element"
    );
}

#[test]
fn a_rotated_line_is_cut_where_it_is_drawn() {
    // A horizontal line turned a quarter: drawn vertical, through (300, 200).
    let mut turned = line(100.0, 200.0, 500.0, 200.0);
    turned.angle = std::f64::consts::FRAC_PI_2;
    let mut engine = cutter(vec![turned]);
    // A horizontal sweep through y = 300 crosses the vertical line there.
    engine.begin_pointer(200.0, 300.0, false, false);
    engine.move_pointer(400.0, 300.0, false, false);
    engine.end_pointer();

    let pieces = kinds(&engine, DrawElementType::Line);
    assert_eq!(pieces.len(), 2, "a turned line was cut where it is not");
    for piece in &pieces {
        for point in world_points(piece) {
            assert_close(point.x, 300.0);
            assert!(
                (point.y - 300.0).abs() >= REACH + 1.0 - 1e-6,
                "a piece runs under the ring at y = {}",
                point.y
            );
        }
    }
    let (lo, hi) = pieces.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
        world_points(p)
            .iter()
            .fold((lo, hi), |(lo, hi), q| (lo.min(q.y), hi.max(q.y)))
    });
    assert_close(lo, 0.0);
    assert_close(hi, 400.0);
}

/// A polygon cut once is not two things: it is the same loop, open, starting and ending
/// at the cut.
#[test]
fn a_closed_polygon_becomes_one_open_line_starting_at_the_cut() {
    let mut loop_line = line(100.0, 100.0, 100.0, 100.0);
    loop_line.points = Some(vec![
        [0.0, 0.0],
        [400.0, 0.0],
        [400.0, 200.0],
        [0.0, 200.0],
        [0.0, 0.0],
    ]);
    loop_line.polygon = Some(true);
    let mut engine = cutter(vec![loop_line]);
    // Through the top edge only.
    engine.begin_pointer(300.0, 50.0, false, false);
    engine.move_pointer(300.0, 150.0, false, false);
    engine.end_pointer();

    let pieces = kinds(&engine, DrawElementType::Line);
    assert_eq!(pieces.len(), 1, "a loop cut once came apart");
    assert_ne!(
        pieces[0].polygon,
        Some(true),
        "it is still called a polygon"
    );
    let points = world_points(&pieces[0]);
    assert_eq!(points.len(), 6, "the corners, and the two ends at the cut");
    let (first, last) = (points[0], points[points.len() - 1]);
    assert_close(first.y, 100.0);
    assert_close(last.y, 100.0);
    assert_close((first.x - last.x).abs(), 2.0 * (REACH + 1.0));
}

#[test]
fn a_freedraw_piece_is_rebased_to_its_own_corner() {
    let mut stroke = long_line();
    stroke.kind = DrawElementType::Freedraw;
    stroke.points = Some((0..=40).map(|i| [f64::from(i) * 10.0, 0.0]).collect());
    stroke.width = 400.0;
    stroke.height = 1.0;
    let mut engine = cutter(vec![stroke]);
    sweep_down(&mut engine, 300.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Freedraw));
    assert_eq!(pieces.len(), 2);
    let right = &pieces[1];
    // A stroke's origin is the corner of its points, and its points start from zero.
    assert_close(right.x, 300.0 + REACH + 1.0);
    assert_close(right.y, 200.0);
    let xs: Vec<f64> = right
        .points
        .as_ref()
        .unwrap()
        .iter()
        .map(|p| p[0])
        .collect();
    assert_close(xs.iter().copied().fold(f64::MAX, f64::min), 0.0);
    assert_close(right.width, 500.0 - (300.0 + REACH + 1.0));
    assert!(
        right.height >= 1.0,
        "a flat stroke has a box to be found by"
    );
}

/// The picker of this: an arrow between two shapes, cut in the middle. Each half still
/// holds the shape it reached, and neither holds the other's.
#[test]
fn an_arrow_keeps_each_binding_on_the_piece_that_still_reaches_it() {
    let left = filled(box_at(0.0, 160.0, 100.0, 80.0));
    let right = filled(box_at(500.0, 160.0, 100.0, 80.0));
    let (left_id, right_id) = (left.id.clone(), right.id.clone());
    let mut engine = engine_with_scene(vec![left, right]);
    engine.set_tool(DrawTool::Arrow);
    engine.begin_pointer(50.0, 200.0, false, false);
    engine.move_pointer(300.0, 200.0, false, false);
    engine.move_pointer(550.0, 200.0, false, false);
    engine.end_pointer();
    let arrow = kinds(&engine, DrawElementType::Arrow).remove(0);
    assert_eq!(
        arrow.start_binding.as_deref(),
        Some(left_id.as_str()),
        "setup"
    );
    assert_eq!(
        arrow.end_binding.as_deref(),
        Some(right_id.as_str()),
        "setup"
    );

    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    sweep_down(&mut engine, 300.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Arrow));
    assert_eq!(pieces.len(), 2);
    let (first, second) = (&pieces[0], &pieces[1]);
    assert_eq!(first.start_binding.as_deref(), Some(left_id.as_str()));
    assert_eq!(first.end_binding, None, "the cut end holds a shape");
    assert_eq!(first.end_fixed_point, None);
    assert_eq!(second.start_binding, None, "the cut end holds a shape");
    assert_eq!(second.end_binding.as_deref(), Some(right_id.as_str()));
    // And the halves did not move: what is left is where the arrow was.
    assert_close(ends(first).1.x, 300.0 - REACH - arrow.stroke_width / 2.0);
    assert_close(ends(second).0.x, 300.0 + REACH + arrow.stroke_width / 2.0);

    // One undo: one arrow, holding both again.
    engine.undo();
    let back = kinds(&engine, DrawElementType::Arrow);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].start_binding.as_deref(), Some(left_id.as_str()));
    assert_eq!(back[0].end_binding.as_deref(), Some(right_id.as_str()));
}

/// An arrow's head is at its end. A cut makes ends that are not: no head there — and the
/// field has to say so, because an arrow whose head is unset is drawn with one.
#[test]
fn a_cut_end_has_no_arrowhead() {
    let mut arrow = connector(100.0, 200.0, 500.0, 200.0, DrawElementType::Arrow);
    arrow.roundness = None;
    let mut engine = cutter(vec![arrow]);
    sweep_down(&mut engine, 300.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Arrow));
    assert_eq!(pieces.len(), 2);
    assert_eq!(
        pieces[0].end_arrowhead,
        Some(Arrowhead::None),
        "the first half grew a head at the cut"
    );
    assert_eq!(
        pieces[1].end_arrowhead, None,
        "the half with the real end lost its head"
    );
    assert_ne!(pieces[1].start_arrowhead, Some(Arrowhead::Arrow));
}

/// A label is on one piece: the one under it. That piece is the arrow — same id — so the
/// label's container still exists.
#[test]
fn the_label_stays_on_the_piece_under_it() {
    let mut arrow = connector(100.0, 200.0, 500.0, 200.0, DrawElementType::Arrow);
    arrow.roundness = None;
    let mut label = text_at(280.0, 190.0, 40.0, 20.0);
    label.text = Some("hi".into());
    label.container_id = Some(arrow.id.clone());
    arrow.bound_text_id = Some(label.id.clone());
    let (arrow_id, label_id) = (arrow.id.clone(), label.id.clone());
    let mut engine = engine_with_measure(vec![arrow, label]);
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    // Near the far end: the long piece is the one under the label, mid-arrow.
    sweep_down(&mut engine, 450.0);

    let pieces = left_to_right(kinds(&engine, DrawElementType::Arrow));
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].id, arrow_id);
    assert_eq!(pieces[0].bound_text_id.as_deref(), Some(label_id.as_str()));
    assert_eq!(pieces[1].bound_text_id, None, "two arrows claim one label");
    let label = alive(&engine)
        .into_iter()
        .find(|e| e.id == label_id)
        .expect("the label went");
    assert_eq!(label.container_id.as_deref(), Some(arrow_id.as_str()));
    // Where it was on the board, not at the middle of the shorter arrow.
    let fraction = pieces[0]
        .label_position
        .expect("the label's place was not kept");
    // Read back the way the label is placed, which is by the ground the path covers.
    let at = path_point_at_fraction(&pieces[0], fraction).expect("a piece with no path");
    assert!(
        (at.x - 300.0).abs() < 0.5 && (at.y - 200.0).abs() < 0.5,
        "the label moved to {at:?}"
    );
}

/// An elbow arrow is routed: its corners are worked out from its ends. A piece of one has
/// an end in mid-air, and routing it again would move what was left. So a piece is the
/// path as it was drawn, and no longer an elbow.
#[test]
fn an_elbow_arrow_cut_is_no_longer_an_elbow() {
    let mut elbow = connector(100.0, 100.0, 500.0, 300.0, DrawElementType::Arrow);
    elbow.elbowed = Some(true);
    elbow.roundness = None;
    elbow.points = Some(vec![
        [0.0, 0.0],
        [200.0, 0.0],
        [200.0, 200.0],
        [400.0, 200.0],
    ]);
    elbow.height = 200.0;
    let mut engine = cutter(vec![elbow]);
    // Across the first run, y = 100.
    engine.begin_pointer(200.0, 50.0, false, false);
    engine.move_pointer(200.0, 150.0, false, false);
    engine.end_pointer();

    let pieces = kinds(&engine, DrawElementType::Arrow);
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert_ne!(piece.elbowed, Some(true), "a piece is still routed");
        assert_eq!(piece.fixed_segments, None);
    }
    // What is left is on the path the arrow took.
    let on_path = |p: Point| {
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        (near(p.y, 100.0) && p.x <= 300.5)
            || (near(p.x, 300.0) && (99.5..=300.5).contains(&p.y))
            || (near(p.y, 300.0) && p.x >= 299.5)
            // The corners are drawn round, sixteen units in.
            || ((p.x - 300.0).abs() <= 16.5 && ((p.y - 100.0).abs() <= 16.5 || (p.y - 300.0).abs() <= 16.5))
    };
    for piece in &pieces {
        for point in world_points(piece) {
            assert!(on_path(point), "{point:?} is off the arrow's path");
        }
    }
}

/// Points along a drawn path, a fixed number per span.
fn sampled(element: &DrawElement) -> Vec<Point> {
    path_cubics(element)
        .iter()
        .flat_map(|cubic| {
            (0..=32).map(move |i| {
                let [x, y] = bezier_point(cubic, f64::from(i) / 32.0);
                Point { x, y }
            })
        })
        .collect()
}

/// A curved line is a curve through its points, and a piece with fewer points is a
/// different curve. What is left has to lie where the line lay.
#[test]
fn a_curved_line_keeps_its_curve_within_a_unit() {
    let mut curve = line(100.0, 200.0, 500.0, 200.0);
    curve.roundness = Some(8.0);
    curve.points = Some(vec![
        [0.0, 0.0],
        [100.0, -80.0],
        [200.0, 40.0],
        [300.0, -60.0],
        [400.0, 0.0],
    ]);
    let original = sampled(&curve);
    let mut engine = cutter(vec![curve]);
    // Through the second span, away from any of its points.
    engine.begin_pointer(250.0, 0.0, false, false);
    engine.move_pointer(250.0, 400.0, false, false);
    engine.end_pointer();

    let pieces = kinds(&engine, DrawElementType::Line);
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert!(piece.roundness.is_some(), "a piece of a curve went sharp");
        for point in sampled(piece) {
            let off = original
                .windows(2)
                .map(|w| distance_to_segment(point.x, point.y, w[0].x, w[0].y, w[1].x, w[1].y))
                .fold(f64::MAX, f64::min);
            assert!(
                off <= 1.0,
                "a piece strays {off:.2} from the curve at {point:?}"
            );
        }
    }
}

/// The cap that a host hands every element (`MAX_POINTS_PER_ELEMENT`) is on what is stored,
/// and a piece is stored: cutting must not be the way an element gets past it.
#[test]
fn a_piece_has_no_more_points_than_what_it_was_cut_from() {
    let mut stroke = long_line();
    stroke.kind = DrawElementType::Freedraw;
    stroke.points = Some((0..=400).map(|i| [f64::from(i), 0.0]).collect());
    let mut engine = cutter(vec![stroke]);
    sweep_down(&mut engine, 300.0);
    let pieces = kinds(&engine, DrawElementType::Freedraw);
    assert_eq!(pieces.len(), 2, "the stroke was not cut");
    for piece in pieces {
        assert!(piece.points.as_ref().unwrap().len() <= 401);
    }
}

/// A curve is given four points a span before it is cut, so its pieces lie where it lay.
/// On a curve of thousands of points that would be more than an element may hold — ten
/// thousand, by the host's contract — and a scene with such a piece in it is one the
/// server will not save. A curve that long is cut as it is.
#[test]
fn a_very_long_curve_is_not_given_more_points_than_an_element_may_hold() {
    let mut curve = line(100.0, 200.0, 3100.0, 200.0);
    curve.roundness = Some(8.0);
    curve.points = Some(
        (0..3000)
            .map(|i| [f64::from(i), if i % 2 == 0 { 0.0 } else { 3.0 }])
            .collect(),
    );
    let mut engine = cutter(vec![curve]);
    // Near its start: almost all of it is one piece.
    sweep_down(&mut engine, 130.0);

    let pieces = kinds(&engine, DrawElementType::Line);
    assert_eq!(pieces.len(), 2, "the curve was not cut");
    for piece in pieces {
        let count = piece.points.as_ref().unwrap().len();
        assert!(count <= 10_000, "a piece has {count} points");
    }
}

/// A sweep that touched only what it takes no part of says so: nothing on the board, and
/// nothing said, is an eraser that does not work.
#[test]
fn a_cut_over_what_it_takes_no_part_of_says_so_and_only_then() {
    let frame = frame_at_origin(400.0);
    let text = text_at(200.0, 150.0, 200.0, 40.0);
    let mut engine = cutter(vec![frame, text.clone(), long_line()]);
    engine.drain_events();
    let mut said = |x: f64, from: f64, to: f64| {
        engine.begin_pointer(x, from, false, false);
        engine.move_pointer(x, to, false, false);
        engine.end_pointer();
        engine.drain_events().notice
    };
    assert_eq!(said(300.0, 100.0, 180.0), Some(Notice::EraseTakesNoPart));
    assert_eq!(
        said(300.0, 260.0, 340.0),
        None,
        "the empty middle of a frame"
    );
    assert_eq!(said(300.0, 100.0, 300.0), None, "a line under it went");
    assert_eq!(said(300.0, 260.0, 340.0), None, "and nothing is remembered");
    let left = alive(&engine);
    assert!(left.iter().any(|e| e.id == text.id), "the text is whole");
}

/// A frame hides what sticks out of it, and what nobody sees is not what the eraser went
/// over: bare paper says nothing, though a text or a fill of the frame's reaches under it.
#[test]
fn what_a_frame_cuts_off_is_not_said_to_be_left_alone() {
    let said = |engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)| {
        engine.drain_events();
        engine.begin_pointer(from.0, from.1, false, false);
        engine.move_pointer(to.0, to.1, false, false);
        engine.end_pointer();
        engine.drain_events().notice
    };
    let told = Some(Notice::EraseTakesNoPart);
    let board = |mut child: DrawElement, mode: EraserMode, framed: bool| {
        // Locked, so what is said is of the child and never of the frame's own border.
        let mut frame = frame_at_origin(400.0);
        frame.locked = Some(true);
        child.frame_id = framed.then(|| frame.id.clone());
        let mut engine = cutter(vec![frame, child]);
        engine.set_eraser_mode(mode);
        engine
    };
    let text = || text_at(350.0, 150.0, 200.0, 40.0);
    let fill = || filled(box_at(350.0, 150.0, 200.0, 40.0));
    for (child, mode) in [
        (text(), EraserMode::Cut),
        (text(), EraserMode::Trim),
        (fill(), EraserMode::Trim),
    ] {
        let kind = child.kind;
        let mut engine = board(child.clone(), mode, true);
        let mut at = |from, to| said(&mut engine, from, to);
        let (hidden, seen) = ((500.0, 170.0), (380.0, 170.0));
        assert_eq!(at(hidden, hidden), None, "{kind:?} {mode:?}: cut off");
        assert_eq!(at(seen, seen), told, "{kind:?} {mode:?}: in sight");
        // The ring reaches ten past its middle: over the edge, and not that far.
        assert_eq!(
            at((405.0, 170.0), (405.0, 170.0)),
            told,
            "{mode:?}: reached"
        );
        assert_eq!(at((415.0, 170.0), (415.0, 170.0)), None, "{mode:?}: short");
        // Across what is cut off and on into the frame, clear of what is seen of it.
        assert_eq!(at((500.0, 100.0), (390.0, 390.0)), None, "{mode:?}: past");
        assert_eq!(
            at((500.0, 170.0), (380.0, 170.0)),
            told,
            "{mode:?}: onto it"
        );

        let mut loose = board(child, mode, false);
        assert_eq!(said(&mut loose, hidden, hidden), told, "of no frame");
    }

    // Wholly outside its frame a thing is painted whole, in a group or in none.
    for groups in [vec![], vec!["g".to_owned()]] {
        let mut away = text_at(600.0, 150.0, 100.0, 40.0);
        away.group_ids = groups;
        let mut engine = board(away, EraserMode::Cut, true);
        let on_it = (650.0, 170.0);
        assert_eq!(said(&mut engine, on_it, on_it), told, "painted whole");
    }
}

/// `children` in a frame 0..400 square under the eraser in `mode`. The frame is locked, so a
/// sweep across its edge says nothing of it.
fn cutter_in_a_frame(children: Vec<DrawElement>, mode: EraserMode) -> DrawEngine {
    let mut frame = frame_at_origin(400.0);
    frame.id = "scene".into();
    frame.locked = Some(true);
    let mut board: Vec<DrawElement> = children
        .into_iter()
        .map(|mut child| {
            child.frame_id = Some("scene".into());
            child
        })
        .collect();
    board.push(frame);
    let mut engine = cutter(board);
    engine.set_viewport(1200.0, 900.0, 1.0);
    engine.set_eraser_mode(mode);
    engine
}

/// What is painted of anything but the frame that lies past the frame's right edge and is
/// not cut off there.
fn painted_past_the_edge(engine: &DrawEngine) -> Vec<String> {
    let view = engine.paint_view();
    view.elements
        .iter()
        .filter(|el| !is_frame(el) && element_rotated_bounds(el).max_x > 400.0)
        .filter(|el| !view.frame_clips.contains_key(&el.id))
        .map(|el| el.id.clone())
        .collect()
}

/// Past the edge of its frame a stroke is not seen, and a sweep there is over bare paper:
/// nothing is cut, and nothing would show that it had been.
#[test]
fn a_cut_past_the_edge_leaves_the_stroke_whole() {
    let children = || {
        vec![
            line(300.0, 200.0, 600.0, 200.0),
            connector(300.0, 230.0, 600.0, 230.0, DrawElementType::Freedraw),
            box_at(300.0, 250.0, 300.0, 30.0),
            filled(box_at(300.0, 120.0, 300.0, 30.0)),
        ]
    };
    for mode in [EraserMode::Cut, EraserMode::Trim] {
        let mut engine = cutter_in_a_frame(children(), mode);
        sweep_down_held(&mut engine, 500.0);
        assert_eq!(engine.cut_preview(), vec![], "{mode:?}");
        engine.end_pointer();
        assert_eq!(alive(&engine).len(), 5, "{mode:?}");

        let mut engine = cutter_in_a_frame(children(), mode);
        sweep_down_held(&mut engine, 370.0);
        // A trim takes no part of a fill.
        let cut = if mode == EraserMode::Cut { 4 } else { 3 };
        assert_eq!(engine.cut_preview().len(), cut, "{mode:?}: in sight");
    }
}

/// A sweep that goes from what is seen out over what is not cuts what it was seen to.
#[test]
fn a_sweep_out_over_the_edge_cuts_only_what_is_seen() {
    let stroke = line(300.0, 200.0, 600.0, 200.0);
    let id = stroke.id.clone();
    let mut engine = cutter_in_a_frame(vec![stroke], EraserMode::Cut);
    // Down through the stroke in sight, out of the frame, and back up through it hidden.
    engine.begin_pointer(330.0, 100.0, false, false);
    engine.move_pointer(330.0, 250.0, false, false);
    engine.move_pointer(520.0, 250.0, false, false);
    engine.move_pointer(520.0, 100.0, false, false);
    engine.end_pointer();
    let pieces = left_to_right(kinds(&engine, DrawElementType::Line));
    assert_eq!(pieces.len(), 2, "cut once");
    assert_close(ends(&pieces[1]).1.x, 600.0);
    assert!(pieces.iter().any(|piece| piece.id == id));

    // One move over both legs of a stroke, the second of them out of sight.
    let mut legs = line(350.0, 100.0, 500.0, 100.0);
    legs.points = Some(vec![[0.0, 0.0], [0.0, 200.0], [150.0, 200.0], [150.0, 0.0]]);
    legs.height = 200.0;
    let mut engine = cutter_in_a_frame(vec![legs], EraserMode::Cut);
    engine.begin_pointer(300.0, 150.0, false, false);
    engine.move_pointer(600.0, 150.0, false, false);
    engine.end_pointer();
    let mut tips: Vec<(f64, f64)> = kinds(&engine, DrawElementType::Line)
        .iter()
        .flat_map(|piece| <[Point; 2]>::from(ends(piece)))
        .map(|tip| (tip.x.round(), tip.y.round()))
        .collect();
    tips.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
    assert_eq!(
        tips,
        [
            (350.0, 100.0),
            (350.0, 139.0),
            (350.0, 161.0),
            (500.0, 100.0)
        ]
    );
}

/// Cut at the edge of its frame, a stroke leaves a piece wholly outside it, which no frame
/// cuts off any more: erasing made ink come into sight, while the button was still down. That
/// piece goes with the cut, and one undo brings the stroke back whole.
#[test]
fn cutting_a_stroke_at_the_edge_brings_nothing_out() {
    let stroke = || line(100.0, 200.0, 600.0, 200.0);
    let mut pen = connector(100.0, 200.0, 600.0, 200.0, DrawElementType::Freedraw);
    pen.stroke_width = 2.0;
    let crossed = |x: f64| line(x, 150.0, x, 250.0);
    for (children, mode, x) in [
        (vec![stroke()], EraserMode::Cut, 400.0),
        (vec![pen], EraserMode::Cut, 400.0),
        // Between the crossing in sight and the one that is not.
        (
            vec![stroke(), crossed(350.0), crossed(430.0)],
            EraserMode::Trim,
            380.0,
        ),
    ] {
        let id = children[0].id.clone();
        let kind = children[0].kind;
        let mut engine = cutter_in_a_frame(children, mode);
        // The second crossing is wholly outside, and so is painted whole from the start.
        let before = painted_past_the_edge(&engine);
        sweep_down_held(&mut engine, x);
        assert!(!engine.cut_preview().is_empty(), "setup: {mode:?} cuts it");
        assert_eq!(painted_past_the_edge(&engine), before, "{mode:?}: sweeping");
        engine.end_pointer();
        assert_eq!(painted_past_the_edge(&engine), before, "{mode:?}: let go");

        let left: Vec<DrawElement> = alive(&engine)
            .into_iter()
            .filter(|el| el.kind == kind && element_rotated_bounds(el).min_x < 340.0)
            .collect();
        assert_eq!(left.len(), 1, "{mode:?}: the piece in sight");
        assert_eq!(left[0].id, id, "and it is the stroke");
        assert_close(ends(&left[0]).0.x, 100.0);

        engine.undo();
        let whole = alive(&engine)
            .into_iter()
            .find(|el| el.id == id)
            .expect("the stroke is back");
        assert_close(ends(&whole).1.x, 600.0);
    }
}

/// The label out of sight goes with the piece it was on: kept on the piece that is left,
/// which nothing cuts off, it would come into sight.
#[test]
fn a_label_out_of_sight_goes_with_the_piece_it_was_on() {
    let labelled = |mut shape: DrawElement| {
        shape.bound_text_id = Some("label".into());
        let mut label = text_at(470.0, 190.0, 60.0, 20.0);
        label.id = "label".into();
        label.text = Some("hidden".into());
        label.container_id = Some(shape.id.clone());
        vec![shape, label]
    };
    let mut arrow = connector(300.0, 200.0, 700.0, 200.0, DrawElementType::Arrow);
    arrow.roundness = None;
    for children in [
        labelled(arrow),
        labelled(filled(box_at(300.0, 150.0, 400.0, 100.0))),
    ] {
        let kind = children[0].kind;
        let mut engine = cutter_in_a_frame(children, EraserMode::Cut);
        sweep_down(&mut engine, 400.0);
        assert_eq!(painted_past_the_edge(&engine), Vec::<String>::new());
        assert!(
            alive(&engine).iter().all(|el| el.id != "label"),
            "{kind:?}: its label"
        );
        engine.undo();
        assert!(alive(&engine).iter().any(|el| el.id == "label"));
    }
}

/// Guard: a stroke wholly outside its frame was in sight before the cut, and every piece of
/// it stays there.
#[test]
fn a_stroke_painted_whole_past_its_frame_keeps_every_piece() {
    let away = line(450.0, 200.0, 700.0, 200.0);
    let mut engine = cutter_in_a_frame(vec![away], EraserMode::Cut);
    sweep_down(&mut engine, 550.0);
    assert_eq!(kinds(&engine, DrawElementType::Line).len(), 2);
}

/// A trim stops at the strokes that are seen to cross, and runs on past one a frame hides
/// there: short of it, it would stop at nothing anybody sees.
#[test]
fn a_trim_runs_on_past_a_crossing_its_frame_hides() {
    let mut frame = frame_at_origin(400.0);
    frame.id = "scene".into();
    frame.locked = Some(true);
    let post = line(500.0, 100.0, 500.0, 300.0);
    let id = post.id.clone();
    let seen = line(450.0, 260.0, 550.0, 260.0);
    let mut hidden = line(300.0, 200.0, 600.0, 200.0);
    let trimmed_to = |board: Vec<DrawElement>| {
        let mut engine = cutter(board);
        engine.set_viewport(1200.0, 900.0, 1.0);
        engine.set_eraser_mode(EraserMode::Trim);
        engine.begin_pointer(500.0, 230.0, false, false);
        engine.end_pointer();
        let pieces = alive(&engine);
        let mut tips: Vec<f64> = pieces
            .iter()
            .filter(|el| element_rotated_bounds(el).width() < 1.0)
            .flat_map(|el| <[Point; 2]>::from(ends(el)))
            .map(|tip| tip.y.round())
            .collect();
        tips.sort_by(f64::total_cmp);
        assert!(pieces.iter().any(|el| el.id == id));
        tips
    };
    let board = [post.clone(), seen, hidden.clone(), frame.clone()];
    assert_eq!(
        trimmed_to(board.to_vec()),
        [100.0, 200.0, 260.0, 300.0],
        "of no frame, it is seen, and stops the trim"
    );
    hidden.frame_id = Some("scene".into());
    let [post, seen, _, frame] = board;
    assert_eq!(
        trimmed_to(vec![post, seen, hidden, frame]),
        [260.0, 300.0],
        "cut off there"
    );
}

/// An arrow's label is let go of only when it would come into sight. While the piece it is on
/// still runs over the edge, the frame hides it as before, and it stays.
#[test]
fn a_label_out_of_sight_stays_on_a_piece_still_cut_off() {
    let mut arrow = connector(100.0, 200.0, 900.0, 200.0, DrawElementType::Arrow);
    arrow.roundness = None;
    arrow.bound_text_id = Some("label".into());
    let mut label = text_at(470.0, 190.0, 60.0, 20.0);
    label.id = "label".into();
    label.text = Some("hidden".into());
    label.container_id = Some(arrow.id.clone());
    let mut engine = cutter_in_a_frame(vec![arrow, label], EraserMode::Cut);
    sweep_down(&mut engine, 200.0);
    let holder = alive(&engine)
        .into_iter()
        .find(|el| el.bound_text_id.as_deref() == Some("label"))
        .expect("the label is on a piece");
    assert_close(ends(&holder).1.x, 900.0);
    assert!(alive(&engine).iter().any(|el| el.id == "label"));
    assert_eq!(painted_past_the_edge(&engine), Vec::<String>::new());
}

/// A label is where it is painted: on the middle point or segment of its arrow until it is
/// dragged, and then at the fraction the **label** holds. One in sight there is not taken by
/// a cut that leaves the piece under it, though the middle of the arrow's length is hidden.
#[test]
fn a_label_in_sight_stays_wherever_the_middle_of_its_arrow_is() {
    let labelled = |bend: f64, dragged: Option<f64>, middle: f64| {
        let mut arrow = connector(300.0, 200.0, 900.0, 200.0, DrawElementType::Arrow);
        arrow.points = Some(vec![[0.0, 0.0], [bend - 300.0, 0.0], [600.0, 0.0]]);
        arrow.roundness = None;
        arrow.bound_text_id = Some("label".into());
        let mut label = text_at(middle - 30.0, 190.0, 60.0, 20.0);
        label.id = "label".into();
        label.text = Some("seen".into());
        label.container_id = Some(arrow.id.clone());
        label.label_position = dragged;
        vec![arrow, label]
    };
    let has_label = |engine: &DrawEngine| alive(engine).iter().any(|el| el.id == "label");
    for (what, children, stays) in [
        ("uneven runs", labelled(350.0, None, 350.0), true),
        (
            "dragged into sight",
            labelled(600.0, Some(1.0 / 12.0), 350.0),
            true,
        ),
        ("half in sight", labelled(410.0, None, 410.0), true),
        (
            "dragged out of it",
            labelled(350.0, Some(0.5), 600.0),
            false,
        ),
    ] {
        let mut engine = cutter_in_a_frame(children, EraserMode::Cut);
        sweep_down(&mut engine, 400.0);
        assert_eq!(kinds(&engine, DrawElementType::Arrow).len(), 1, "{what}");
        assert_eq!(has_label(&engine), stays, "{what}");
        engine.undo();
        assert!(has_label(&engine), "{what}: undone");
    }
}

/// A stroke drawn up to another meets it by its end, and that end is what is seen or hidden:
/// not the place on the other stroke, which a frame's edge can run between. A stroke cut off
/// by the edge ends there to whoever looks at it, and meets what it is seen to run into.
#[test]
fn a_trim_stops_at_an_end_in_sight_beside_the_edge() {
    let trimmed_to = |post_x: f64, framed: &[[f64; 2]]| {
        let mut frame = frame_at_origin(400.0);
        (frame.x, frame.id) = (100.0, "scene".into());
        frame.locked = Some(true);
        let [x, y] = framed[0];
        let mut bound = line(x, y, x + 1.0, y + 1.0);
        bound.points = Some(framed.iter().map(|p| [p[0] - x, p[1] - y]).collect());
        bound.frame_id = Some("scene".into());
        let post = line(post_x, 100.0, post_x, 300.0);
        let other = line(post_x - 30.0, 260.0, post_x + 10.0, 260.0);
        let mut engine = cutter(vec![bound, other, post, frame]);
        engine.set_viewport(1200.0, 900.0, 1.0);
        engine.set_eraser_mode(EraserMode::Trim);
        engine.begin_pointer(post_x, 230.0, false, false);
        engine.end_pointer();
        let mut tips: Vec<f64> = alive(&engine)
            .iter()
            .filter(|el| element_rotated_bounds(el).width() < 1.0)
            .flat_map(|el| <[Point; 2]>::from(ends(el)))
            .map(|tip| tip.y.round())
            .collect();
        tips.sort_by(f64::total_cmp);
        tips
    };
    let stops = [100.0, 200.0, 260.0, 300.0];
    let runs_on = [260.0, 300.0];
    assert_eq!(
        trimmed_to(99.0, &[[101.0, 200.0], [550.0, 200.0]]),
        stops,
        "its end is in sight"
    );
    assert_eq!(
        trimmed_to(99.0, &[[50.0, 200.0], [550.0, 200.0]]),
        stops,
        "it is seen to run into the post"
    );
    assert_eq!(
        trimmed_to(90.0, &[[88.0, 200.0], [550.0, 200.0]]),
        runs_on,
        "it is seen to end ten short"
    );
    // Its end is hidden, short of a post that is in sight.
    let round_the_back = [[300.0, 350.0], [50.0, 350.0], [50.0, 200.0], [98.5, 200.0]];
    assert_eq!(trimmed_to(101.0, &round_the_back), runs_on, "a hidden end");
}

/// A wide stroke whose middle runs just outside its frame is seen by half its width, and is cut
/// and trimmed there; one that shows nothing there is not.
#[test]
fn a_stroke_seen_by_its_width_alone_is_cut_there() {
    for mode in [EraserMode::Cut, EraserMode::Trim] {
        for (width, cut) in [(20.0, true), (2.0, false)] {
            let mut stroke = line(50.0, -2.0, 350.0, 100.0);
            stroke.points = Some(vec![[0.0, 0.0], [300.0, 0.0], [300.0, 102.0]]);
            stroke.stroke_width = width;
            let mut engine = cutter_in_a_frame(vec![stroke], mode);
            engine.begin_pointer(200.0, 4.0, false, false);
            assert_eq!(!engine.cut_preview().is_empty(), cut, "{mode:?}, {width}");
        }
    }
}

/// And it stops a trim there: a post is seen to run into the half of its width that is in sight.
#[test]
fn a_trim_stops_at_a_stroke_seen_by_its_width_alone() {
    for (width, stops) in [
        (20.0, vec![-100.0, -2.0, 50.0, 100.0]),
        (2.0, vec![50.0, 100.0]),
    ] {
        let mut frame = frame_at_origin(400.0);
        frame.id = "scene".into();
        frame.locked = Some(true);
        let mut band = line(50.0, -2.0, 350.0, 100.0);
        band.points = Some(vec![[0.0, 0.0], [300.0, 0.0], [300.0, 102.0]]);
        band.stroke_width = width;
        band.frame_id = Some("scene".into());
        let post = line(200.0, -100.0, 200.0, 100.0);
        let other = line(150.0, 50.0, 250.0, 50.0);
        let mut engine = cutter(vec![band, other, post, frame]);
        engine.set_eraser_mode(EraserMode::Trim);
        engine.begin_pointer(200.0, 30.0, false, false);
        engine.end_pointer();
        let mut tips: Vec<f64> = alive(&engine)
            .iter()
            .filter(|el| element_rotated_bounds(el).width() < 1.0)
            .flat_map(|el| <[Point; 2]>::from(ends(el)))
            .map(|tip| tip.y.round())
            .collect();
        tips.sort_by(f64::total_cmp);
        assert_eq!(tips, stops, "{width}");
    }
}
