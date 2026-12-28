//! The eraser in Cut mode, on a shape that is only an outline.
//!
//! A rectangle with no fill is four strokes that happen to be one element. Cutting it is
//! cutting those strokes: the part under the ring goes, and what is left is the outline as
//! open lines. A rectangle cannot have a gap in it, so the element that is left is a line
//! — and stops being a rectangle only when a cut actually lands on it.
//!
//! A shape that paints its inside is not cut here: it is an area (`ci_eraser_cut.rs`,
//! `a_filled_loop_is_left_alone`).

mod common;
use common::*;
use draw_engine::scene::figure;
use draw_engine::scene::geometry::distance_to_segment;
use draw_engine::selection::linear::{path_cubics, world_points};
use draw_engine::*;

/// The eraser's reach at the default size, plus half the default stroke: where the ink of
/// what is left stops, either side of a sweep.
fn gap(element: &DrawElement) -> f64 {
    10.0 + element.stroke_width / 2.0
}

fn alive(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|e| !e.is_deleted)
        .collect()
}

fn lines(engine: &DrawEngine) -> Vec<DrawElement> {
    alive(engine)
        .into_iter()
        .filter(|e| e.kind == DrawElementType::Line)
        .collect()
}

fn cutter(elements: Vec<DrawElement>) -> DrawEngine {
    let mut engine = engine_with_scene(elements);
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    engine
}

fn sweep(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    engine.begin_pointer(from.0, from.1, false, false);
    engine.move_pointer(to.0, to.1, false, false);
    engine.end_pointer();
}

/// A hollow box from (200, 200) to (400, 300), sharp-cornered.
fn hollow_box() -> DrawElement {
    let mut shape = box_at(200.0, 200.0, 200.0, 100.0);
    shape.roundness = None;
    shape
}

/// How far `at` is from the closed outline through `ring`.
fn off_outline(at: Point, ring: &[Point]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            distance_to_segment(at.x, at.y, a.x, a.y, b.x, b.y)
        })
        .fold(f64::MAX, f64::min)
}

/// Points along a drawn line, a fixed number per span.
fn sampled(element: &DrawElement) -> Vec<Point> {
    path_cubics(element)
        .iter()
        .flat_map(|cubic| {
            (0..=16).map(move |i| {
                let [x, y] = bezier_point(cubic, f64::from(i) / 16.0);
                Point { x, y }
            })
        })
        .collect()
}

#[test]
fn a_cut_through_one_side_opens_a_rectangle_into_one_line() {
    let shape = hollow_box();
    let (id, reach) = (shape.id.clone(), gap(&shape));
    let mut engine = cutter(vec![shape]);
    // Down through the top side only.
    sweep(&mut engine, (300.0, 150.0), (300.0, 250.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 1, "a box cut once is one thing");
    let line = &all[0];
    assert_eq!(line.kind, DrawElementType::Line, "it is still a rectangle");
    assert_eq!(line.id, id, "what the box was is not what it became");
    assert_ne!(line.polygon, Some(true));
    assert_eq!(line.roundness, None, "a sharp box became a curve");
    assert_eq!(line.angle, 0.0);

    let points = world_points(line);
    assert_eq!(points.len(), 6, "four corners, and the two ends at the cut");
    let (first, last) = (points[0], points[5]);
    assert_close(first.y, 200.0);
    assert_close(last.y, 200.0);
    assert_close(first.x.min(last.x), 300.0 - reach);
    assert_close(first.x.max(last.x), 300.0 + reach);
    for corner in [
        (200.0, 200.0),
        (400.0, 200.0),
        (400.0, 300.0),
        (200.0, 300.0),
    ] {
        assert!(
            points
                .iter()
                .any(|p| (p.x - corner.0).abs() < 1e-6 && (p.y - corner.1).abs() < 1e-6),
            "the corner at {corner:?} went"
        );
    }
}

#[test]
fn a_cut_through_two_sides_leaves_two_lines() {
    let mut engine = cutter(vec![hollow_box()]);
    sweep(&mut engine, (300.0, 150.0), (300.0, 350.0));

    let pieces = lines(&engine);
    assert_eq!(alive(&engine).len(), 2);
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert_eq!(world_points(piece).len(), 4, "an end, two corners, an end");
    }
}

/// The inside of a hollow shape is not the shape. A sweep through the middle that never
/// comes near the outline cuts nothing, and the rectangle is a rectangle still.
#[test]
fn an_untouched_shape_stays_a_shape() {
    let shape = hollow_box();
    let before = shape.clone();
    let mut engine = cutter(vec![shape]);
    sweep(&mut engine, (250.0, 250.0), (350.0, 250.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].kind, DrawElementType::Rectangle);
    assert_eq!(
        all[0].version, before.version,
        "an untouched shape was rewritten"
    );
    assert!(!engine.debug_state().scene.can_undo);
}

#[test]
fn one_undo_gives_the_rectangle_back_as_a_rectangle() {
    let shape = hollow_box();
    let before = shape.clone();
    let mut engine = cutter(vec![shape]);
    sweep(&mut engine, (300.0, 150.0), (300.0, 350.0));
    assert_eq!(lines(&engine).len(), 2);

    engine.undo();
    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, before.id);
    assert_eq!(all[0].kind, DrawElementType::Rectangle);
    assert_eq!(all[0].points, None);
    assert_close(all[0].width, 200.0);
    assert_close(all[0].height, 100.0);
}

/// While the button is down the painter is handed the lines, in the rectangle's name.
#[test]
fn the_preview_paints_the_lines_in_place_of_the_shape() {
    let shape = hollow_box();
    let id = shape.id.clone();
    let mut engine = cutter(vec![shape]);
    let before = engine.export_json();
    engine.begin_pointer(300.0, 150.0, false, false);
    engine.move_pointer(300.0, 350.0, false, false);

    let view = engine.paint_view();
    assert_eq!(view.elements.len(), 2);
    for piece in &view.elements {
        assert_eq!(piece.kind, DrawElementType::Line);
        assert_eq!(piece.id, id);
    }
    assert_eq!(
        engine.export_json(),
        before,
        "the document changed mid-sweep"
    );
}

/// A round corner is part of the outline. What is left of a rounded rectangle goes round
/// its corners, not out to where square ones would be.
#[test]
fn a_rounded_rectangle_keeps_its_corners() {
    let mut shape = box_at(200.0, 200.0, 200.0, 100.0);
    shape.roundness = Some(8.0);
    let mut engine = cutter(vec![shape]);
    sweep(&mut engine, (300.0, 150.0), (300.0, 250.0));

    let pieces = lines(&engine);
    assert_eq!(pieces.len(), 1);
    let points = world_points(&pieces[0]);
    assert!(points.len() > 6, "the corners were squared off");
    for corner in [
        (200.0, 200.0),
        (400.0, 200.0),
        (400.0, 300.0),
        (200.0, 300.0),
    ] {
        let nearest = points
            .iter()
            .map(|p| (p.x - corner.0).hypot(p.y - corner.1))
            .fold(f64::MAX, f64::min);
        assert!(
            nearest > 3.0,
            "the line goes out to the square corner at {corner:?}"
        );
        assert!(nearest < 40.0, "the corner at {corner:?} is missing");
    }
    // And never leaves the box the rectangle had.
    for p in &points {
        assert!((200.0 - 1e-6..=400.0 + 1e-6).contains(&p.x));
        assert!((200.0 - 1e-6..=300.0 + 1e-6).contains(&p.y));
    }
}

/// An ellipse is a curve, and what is left of one is a curved line lying on it.
#[test]
fn what_is_left_of_an_ellipse_lies_on_the_ellipse() {
    let shape = ellipse_at(200.0, 200.0, 300.0, 200.0);
    let mut engine = cutter(vec![shape]);
    // Through the top of it, at (350, 200).
    sweep(&mut engine, (350.0, 150.0), (350.0, 250.0));

    let pieces = lines(&engine);
    assert_eq!(alive(&engine).len(), 1);
    assert_eq!(pieces.len(), 1);
    assert!(pieces[0].roundness.is_some(), "an ellipse became a polygon");
    let (cx, cy, rx, ry) = (350.0, 300.0, 150.0, 100.0);
    let drawn = sampled(&pieces[0]);
    for p in &drawn {
        let radial = (((p.x - cx) / rx).powi(2) + ((p.y - cy) / ry).powi(2)).sqrt();
        assert!(
            ((radial - 1.0) * ry).abs() <= 1.0,
            "{p:?} is {:.2} off the ellipse",
            (radial - 1.0) * ry
        );
    }
    // The gap is at the top, and the rest of the way round is there.
    assert!(
        drawn
            .iter()
            .all(|p| !((p.x - 350.0).abs() < 8.0 && p.y < 210.0)),
        "the line runs under the ring"
    );
    for (x, y) in [(350.0, 400.0), (200.0, 300.0), (500.0, 300.0)] {
        let nearest = drawn
            .iter()
            .map(|p| (p.x - x).hypot(p.y - y))
            .fold(f64::MAX, f64::min);
        assert!(nearest < 5.0, "nothing left near ({x}, {y})");
    }
}

#[test]
fn a_diamond_is_cut_along_its_sides() {
    let mut shape = diamond_at(200.0, 200.0, 200.0, 200.0);
    shape.roundness = None;
    let mut engine = cutter(vec![shape]);
    // Across the upper-right side, which runs from (300, 200) to (400, 300).
    sweep(&mut engine, (320.0, 280.0), (380.0, 220.0));

    let pieces = lines(&engine);
    assert_eq!(pieces.len(), 1);
    let ring = [
        Point { x: 300.0, y: 200.0 },
        Point { x: 400.0, y: 300.0 },
        Point { x: 300.0, y: 400.0 },
        Point { x: 200.0, y: 300.0 },
    ];
    let points = world_points(&pieces[0]);
    assert_eq!(points.len(), 6);
    for p in &points {
        assert!(off_outline(*p, &ring) < 1e-6, "{p:?} is off the diamond");
    }
}

/// A shape is drawn with its turn. So is what is left of it — and as a line it carries
/// the turn in its points, with none of its own.
#[test]
fn a_turned_rectangle_is_cut_where_it_is_drawn() {
    // 200 × 100 about (300, 250), turned a quarter: drawn from (250, 150) to (350, 350).
    let mut shape = hollow_box();
    shape.angle = std::f64::consts::FRAC_PI_2;
    let mut engine = cutter(vec![shape]);
    // Across its left side, x = 250, where the unturned box has nothing.
    sweep(&mut engine, (220.0, 250.0), (280.0, 250.0));

    let pieces = lines(&engine);
    assert_eq!(pieces.len(), 1, "a turned box was cut where it is not");
    assert_eq!(pieces[0].angle, 0.0);
    let ring = [
        Point { x: 250.0, y: 150.0 },
        Point { x: 350.0, y: 150.0 },
        Point { x: 350.0, y: 350.0 },
        Point { x: 250.0, y: 350.0 },
    ];
    for p in world_points(&pieces[0]) {
        assert!(off_outline(p, &ring) < 1e-6, "{p:?} is off the turned box");
    }
}

/// A figure flipped is drawn flipped, and a parallelogram is not its own mirror image.
#[test]
fn a_flipped_parallelogram_is_cut_where_it_is_painted() {
    // Mirrored left to right: it runs from x = 400 back to x = 200.
    let shape = figure_at(
        400.0,
        200.0,
        -200.0,
        100.0,
        FigureKind::Parallelogram,
        None,
        None,
    );
    let ring: Vec<Point> = figure::outline(FigureKind::Parallelogram, None, None)
        .closed
        .into_iter()
        .map(|(u, v)| Point {
            x: 400.0 - u * 200.0,
            y: 200.0 + v * 100.0,
        })
        .collect();
    let mut engine = cutter(vec![shape]);
    sweep(&mut engine, (300.0, 150.0), (300.0, 250.0));

    let pieces = lines(&engine);
    assert_eq!(pieces.len(), 1);
    for p in world_points(&pieces[0]) {
        assert!(
            off_outline(p, &ring) < 1e-6,
            "{p:?} is off the flipped figure"
        );
    }
}

/// A cylinder is a silhouette and a rim. Cutting the silhouette leaves the rim whole — as
/// a line of its own, since the shape that held them together is gone.
#[test]
fn a_figure_with_a_stroke_inside_keeps_it() {
    let shape = figure_at(200.0, 200.0, 200.0, 200.0, FigureKind::Cylinder, None, None);
    let outline = figure::outline(FigureKind::Cylinder, None, None);
    assert!(!outline.extra.is_empty(), "setup: a cylinder has a rim");
    let mut engine = cutter(vec![shape]);
    // Through its left side, half way down, clear of the rim at the top.
    sweep(&mut engine, (170.0, 320.0), (230.0, 320.0));

    let pieces = lines(&engine);
    assert_eq!(
        alive(&engine).len(),
        pieces.len(),
        "something is still a figure"
    );
    assert_eq!(pieces.len(), 1 + outline.extra.len());
    assert!(pieces.iter().all(|piece| piece.figure.is_none()));
}

/// A label is in a shape. A line cannot hold one, so the label becomes free text — where
/// it stood, with what it said.
#[test]
fn a_labelled_shape_lets_go_of_its_label_in_place() {
    let mut shape = hollow_box();
    // As the engine lays a label out: the size its text measures, centred in the box.
    let (width, height) = measure_text("hi", 20.0);
    let mut label = text_at(300.0 - width / 2.0, 250.0 - height / 2.0, width, height);
    label.text = Some("hi".into());
    label.container_id = Some(shape.id.clone());
    shape.bound_text_id = Some(label.id.clone());
    let label_id = label.id.clone();
    let mut engine = engine_with_measure(vec![shape, label]);
    let centre = |engine: &DrawEngine| {
        let text = alive(engine)
            .into_iter()
            .find(|e| e.id == label_id)
            .unwrap();
        (text.x + text.width / 2.0, text.y + text.height / 2.0)
    };
    let before = centre(&engine);
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    sweep(&mut engine, (300.0, 150.0), (300.0, 210.0));

    let all = alive(&engine);
    let text = all
        .iter()
        .find(|e| e.id == label_id)
        .expect("the label went with the cut");
    assert_eq!(text.container_id, None, "the label is in a line");
    assert_eq!(text.text.as_deref(), Some("hi"));
    assert!(
        all.iter().all(|e| e.bound_text_id.is_none()),
        "something still claims the label"
    );
    let after = centre(&engine);
    assert!(
        (after.0 - before.0).abs() < 1.0 && (after.1 - before.1).abs() < 1.0,
        "the label moved from {before:?} to {after:?}"
    );

    // One step: the box, and its label in it.
    engine.undo();
    let back = alive(&engine);
    let shape = back
        .iter()
        .find(|e| e.kind == DrawElementType::Rectangle)
        .expect("the box did not come back");
    assert_eq!(shape.bound_text_id.as_deref(), Some(label_id.as_str()));
}

/// An arrow holds a shape, and a line is not something an arrow can hold. It lets go —
/// and stays exactly where it was.
#[test]
fn an_arrow_bound_to_a_cut_shape_lets_go_and_stays_put() {
    let from = filled(box_at(0.0, 210.0, 80.0, 80.0));
    let shape = hollow_box();
    let shape_id = shape.id.clone();
    let mut engine = engine_with_scene(vec![from, shape]);
    engine.set_tool(DrawTool::Arrow);
    engine.begin_pointer(40.0, 250.0, false, false);
    engine.move_pointer(120.0, 250.0, false, false);
    engine.move_pointer(205.0, 250.0, false, false);
    engine.end_pointer();
    let arrow = alive(&engine)
        .into_iter()
        .find(|e| e.kind == DrawElementType::Arrow)
        .expect("the arrow was drawn");
    assert_eq!(
        arrow.end_binding.as_deref(),
        Some(shape_id.as_str()),
        "setup"
    );

    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    // The far side of the box, away from the arrow.
    sweep(&mut engine, (370.0, 250.0), (430.0, 250.0));

    let after = alive(&engine)
        .into_iter()
        .find(|e| e.id == arrow.id)
        .expect("the arrow went");
    assert_eq!(after.end_binding, None, "the arrow holds a line");
    assert_eq!(after.points, arrow.points, "the arrow moved");
    assert_close(after.x, arrow.x);

    engine.undo();
    let back = alive(&engine)
        .into_iter()
        .find(|e| e.id == arrow.id)
        .unwrap();
    assert_eq!(back.end_binding.as_deref(), Some(shape_id.as_str()));
}

#[test]
fn a_shape_wholly_under_the_ring_is_deleted() {
    let mut speck = box_at(296.0, 296.0, 8.0, 8.0);
    speck.roundness = None;
    let mut engine = cutter(vec![speck]);
    sweep(&mut engine, (300.0, 250.0), (300.0, 350.0));
    assert!(alive(&engine).is_empty());
    engine.undo();
    assert_eq!(alive(&engine)[0].kind, DrawElementType::Rectangle);
}

/// What is not an outline is not cut as one: a filled shape is an area, and a note, an
/// image and a frame are not strokes at all.
#[test]
fn a_filled_shape_and_what_is_not_a_shape_are_left_alone() {
    let mut note = box_at(200.0, 400.0, 200.0, 100.0);
    note.kind = DrawElementType::StickyNote;
    let mut engine = cutter(vec![filled(hollow_box()), frame_at_origin(150.0), note]);
    let before = engine.export_json();
    sweep(&mut engine, (300.0, 0.0), (300.0, 550.0));
    sweep(&mut engine, (0.0, 75.0), (500.0, 75.0));
    assert_eq!(engine.export_json(), before);
}
