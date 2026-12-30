//! The eraser in Trim mode: a stroke goes back to where it meets another.
//!
//! Cut takes what is under the ring, which is the right tool for rubbing something out
//! and the wrong one for tidying a drawing: the bit of a line that overshoots the line it
//! was meant to stop at has to be rubbed away exactly, and no more. Trim takes the whole
//! stretch that was pointed at — from the crossing on one side of the touch to the
//! crossing on the other — and stops there by itself.
//!
//! Beyond the oracle, like Cut; the same contract (`ci_eraser_cut.rs`): nothing changes
//! until the release, and what is left is written as one step.

mod common;
use common::*;
use draw_engine::selection::linear::world_points;
use draw_engine::*;

fn alive(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|e| !e.is_deleted)
        .collect()
}

/// A straight, sharp line 2 wide.
fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> DrawElement {
    let mut element = connector(x1, y1, x2, y2, DrawElementType::Line);
    element.roundness = None;
    element.stroke_width = 2.0;
    element
}

fn trimmer(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = engine_with_scene(elements);
    engine.set_tool(DrawTool::Eraser);
    assert_eq!(engine.set_eraser_mode(EraserMode::Trim), EraserMode::Trim);
    engine
}

fn click(engine: &mut DrawEngine, x: f64, y: f64) {
    engine.begin_pointer(x, y, false, false);
    engine.end_pointer();
}

/// The x a horizontal piece runs between, left first.
fn span(element: &DrawElement) -> (f64, f64) {
    let points = world_points(element);
    let (a, b) = (points[0].x, points[points.len() - 1].x);
    (a.min(b), a.max(b))
}

fn pieces_of(engine: &DrawEngine, id_or_new: impl Fn(&DrawElement) -> bool) -> Vec<DrawElement> {
    let mut found: Vec<DrawElement> = alive(engine).into_iter().filter(id_or_new).collect();
    found.sort_by(|a, b| span(a).0.total_cmp(&span(b).0));
    found
}

/// A horizontal line along y = 200 from x = 100 to 500, and how to tell its pieces from
/// the uprights: they are the ones that are flat.
fn flat(element: &DrawElement) -> bool {
    world_points(element)
        .iter()
        .all(|p| (p.y - 200.0).abs() < 1e-6)
}

#[test]
fn the_overhang_past_a_crossing_goes_and_the_rest_stays() {
    let across = line(100.0, 200.0, 500.0, 200.0);
    let upright = line(400.0, 100.0, 400.0, 300.0);
    let (across_id, upright_before) = (across.id.clone(), upright.clone());
    let mut engine = trimmer(vec![across, upright]);
    // On the overhang, to the right of the upright.
    click(&mut engine, 450.0, 200.0);

    let all = alive(&engine);
    assert_eq!(all.len(), 2, "a trim made or took an element");
    let across = all
        .iter()
        .find(|e| e.id == across_id)
        .expect("the line went");
    let (from, to) = span(across);
    assert_close(from, 100.0);
    assert_close(to, 400.0);
    let upright = all.iter().find(|e| e.id == upright_before.id).unwrap();
    assert_eq!(upright.points, upright_before.points, "what bounds was cut");
    assert_eq!(upright.version, upright_before.version);
}

#[test]
fn the_span_between_two_crossings_goes() {
    let mut engine = trimmer(vec![
        line(100.0, 200.0, 500.0, 200.0),
        line(200.0, 100.0, 200.0, 300.0),
        line(400.0, 100.0, 400.0, 300.0),
    ]);
    click(&mut engine, 300.0, 200.0);

    let left = pieces_of(&engine, flat);
    assert_eq!(left.len(), 2, "the two ends of the line");
    assert_close(span(&left[0]).0, 100.0);
    assert_close(span(&left[0]).1, 200.0);
    assert_close(span(&left[1]).0, 400.0);
    assert_close(span(&left[1]).1, 500.0);
    assert_eq!(alive(&engine).len(), 4);
}

#[test]
fn a_stroke_nothing_crosses_goes_whole() {
    let mut engine = trimmer(vec![
        line(100.0, 200.0, 500.0, 200.0),
        line(100.0, 400.0, 500.0, 400.0),
    ]);
    click(&mut engine, 300.0, 200.0);
    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_close(all[0].y, 400.0);
}

/// A line drawn up to another stops on its ink. That is a junction, though the two
/// centre lines never touch.
#[test]
fn a_line_that_stops_at_another_is_a_junction() {
    // The stem stops one unit short of the bar's centre line: on its ink.
    let bar = line(100.0, 200.0, 500.0, 200.0);
    let stem = line(300.0, 201.0, 300.0, 400.0);
    let mut engine = trimmer(vec![bar, stem]);
    // The bar, to the right of the stem.
    click(&mut engine, 400.0, 200.0);

    let left = pieces_of(&engine, flat);
    assert_eq!(left.len(), 1, "the stem's end did not stop the trim");
    assert_close(span(&left[0]).0, 100.0);
    assert_close(span(&left[0]).1, 300.0);
}

#[test]
fn a_sweep_trims_every_stroke_it_passes() {
    let mut engine = trimmer(vec![
        line(100.0, 200.0, 500.0, 200.0),
        line(100.0, 260.0, 500.0, 260.0),
        line(400.0, 100.0, 400.0, 360.0),
    ]);
    // Down through both overhangs, right of the upright.
    engine.begin_pointer(450.0, 150.0, false, false);
    engine.move_pointer(450.0, 230.0, false, false);
    engine.move_pointer(450.0, 310.0, false, false);
    engine.end_pointer();

    let all = alive(&engine);
    assert_eq!(all.len(), 3);
    for across in all.iter().filter(|e| span(e).0 < 150.0) {
        assert_close(span(across).1, 400.0);
    }
}

#[test]
fn nothing_changes_until_release_and_a_trim_is_one_undo() {
    let across = line(100.0, 200.0, 500.0, 200.0);
    let before_points = across.points.clone();
    let id = across.id.clone();
    let mut engine = trimmer(vec![across, line(400.0, 100.0, 400.0, 300.0)]);
    let before = engine.export_json();

    engine.begin_pointer(450.0, 200.0, false, false);
    assert_eq!(
        engine.export_json(),
        before,
        "the document changed at the press"
    );
    let painted: Vec<(f64, f64)> = engine
        .paint_view()
        .elements
        .iter()
        .filter(|e| e.id == id)
        .map(|e| span(e))
        .collect();
    assert_eq!(painted.len(), 1);
    assert_close(painted[0].1, 400.0);
    engine.end_pointer();
    assert_ne!(engine.export_json(), before);

    engine.undo();
    let back = alive(&engine).into_iter().find(|e| e.id == id).unwrap();
    assert_eq!(back.points, before_points);
}

/// A locked line cannot be trimmed, and can be trimmed *to*: it is drawn, so it bounds.
#[test]
fn a_locked_line_bounds_a_trim_and_is_never_trimmed() {
    let across = line(100.0, 200.0, 500.0, 200.0);
    let mut upright = line(400.0, 100.0, 400.0, 300.0);
    upright.locked = Some(true);
    let (across_id, upright_id) = (across.id.clone(), upright.id.clone());
    let mut engine = trimmer(vec![across, upright]);

    click(&mut engine, 400.0, 150.0);
    assert_eq!(alive(&engine).len(), 2, "a locked line was trimmed");

    click(&mut engine, 450.0, 200.0);
    let all = alive(&engine);
    let across = all.iter().find(|e| e.id == across_id).unwrap();
    assert_close(span(across).1, 400.0);
    assert!(all.iter().any(|e| e.id == upright_id));
}

/// A hollow shape's outline is strokes, and is trimmed like them: the side between two
/// crossings goes, and what is left is a line.
#[test]
fn the_side_of_a_hollow_shape_between_two_crossings_goes() {
    let mut shape = box_at(200.0, 200.0, 200.0, 100.0);
    shape.roundness = None;
    let shape_id = shape.id.clone();
    // Down through the top and bottom sides at x = 300.
    let through = line(300.0, 100.0, 300.0, 400.0);
    let mut engine = trimmer(vec![shape, through]);
    // The top side, left of the crossing.
    click(&mut engine, 250.0, 200.0);

    let all = alive(&engine);
    let left = all
        .iter()
        .find(|e| e.id == shape_id)
        .expect("the shape went");
    assert_eq!(left.kind, DrawElementType::Line, "it is still a rectangle");
    let points = world_points(left);
    assert!(
        points.iter().all(|p| p.x >= 300.0 - 1e-6),
        "the left half is still there"
    );
    assert!(points.iter().any(|p| (p.x - 400.0).abs() < 1e-6));
}

/// The edge of a fill stops a trim, and a fill is never trimmed: it has no stretch
/// between crossings to take.
#[test]
fn a_fill_bounds_a_trim_and_is_left_alone() {
    let mut fill = filled(box_at(350.0, 150.0, 100.0, 100.0));
    fill.roundness = None;
    let fill_before = fill.clone();
    let across = line(100.0, 200.0, 500.0, 200.0);
    let across_id = across.id.clone();
    let mut engine = trimmer(vec![fill, across]);

    // On the fill, clear of the line: nothing.
    click(&mut engine, 400.0, 240.0);
    let all = alive(&engine);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].kind, DrawElementType::Rectangle);
    assert_eq!(all[0].version, fill_before.version);

    // On the line, left of the fill: back to the fill's left edge.
    click(&mut engine, 200.0, 200.0);
    let across = alive(&engine)
        .into_iter()
        .find(|e| e.id == across_id)
        .expect("the line went whole");
    let (from, _) = span(&across);
    assert_close(from, 350.0);
}

/// A stroke that crosses itself is trimmed at its own crossings: the loop of a figure of
/// eight comes off, and the rest stays.
#[test]
fn a_stroke_is_trimmed_at_its_own_crossings() {
    // Out along y = 200, up and back over itself, and on: a loop over the line at x = 300.
    let mut curl = line(100.0, 200.0, 500.0, 200.0);
    curl.points = Some(vec![
        [0.0, 0.0],
        [250.0, 0.0],
        [250.0, -100.0],
        [200.0, -100.0],
        [200.0, 50.0],
    ]);
    let mut engine = trimmer(vec![curl]);
    // The top of the loop.
    click(&mut engine, 325.0, 100.0);

    let all = alive(&engine);
    assert_eq!(all.len(), 2, "the two ends, either side of the crossing");
    for piece in &all {
        for p in world_points(piece) {
            assert!(p.y >= 200.0 - 1e-6 || (p.x - 300.0).abs() < 1e-6, "{p:?}");
        }
    }
}

/// What is not a stroke is not trimmed.
#[test]
fn a_text_is_left_alone() {
    let mut engine = trimmer(vec![text_at(250.0, 180.0, 100.0, 40.0)]);
    let before = engine.export_json();
    click(&mut engine, 300.0, 200.0);
    assert_eq!(engine.export_json(), before);
}

/// A fill has no stretch between crossings: pointed at, it stays, and that is said.
#[test]
fn a_trim_on_a_fill_or_a_text_takes_nothing_and_says_so() {
    let mut engine = trimmer(vec![
        filled(box_at(100.0, 100.0, 100.0, 80.0)),
        text_at(300.0, 100.0, 120.0, 40.0),
        line(100.0, 400.0, 500.0, 400.0),
    ]);
    engine.drain_events();
    for x in [150.0, 340.0] {
        click(&mut engine, x, 120.0);
        let notice = engine.drain_events().notice;
        assert_eq!(notice, Some(Notice::EraseTakesNoPart), "at {x}");
    }
    click(&mut engine, 250.0, 300.0);
    assert_eq!(engine.drain_events().notice, None, "bare paper");
    click(&mut engine, 300.0, 400.0);
    assert_eq!(engine.drain_events().notice, None, "a line went");
    assert_eq!(alive(&engine).len(), 2);
}
