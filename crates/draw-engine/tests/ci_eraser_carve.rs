//! The eraser in Cut mode, on something that paints its inside.
//!
//! A filled shape is an area, and rubbing at an area takes a piece out of the *area*: a
//! notch at its edge, a hole in its middle, or a cut that leaves two. What is left is
//! filled as it was. This is not what cutting a stroke does — a filled rectangle whose
//! outline was merely opened would lose its fill, which is nobody's idea of an eraser.
//!
//! The geometry is `scene/clip.rs`, with a property test of its own; these are the rules
//! for elements: what kind what is left is, what it keeps, and what a hole costs.

mod common;
use common::*;
use draw_engine::scene::geometry::polygon_includes_point_non_zero;
use draw_engine::selection::linear::world_points;
use draw_engine::*;

const FILL: &str = "#ffec99";

fn alive(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|e| !e.is_deleted)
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

fn dab(engine: &mut DrawEngine, at: (f64, f64)) {
    engine.begin_pointer(at.0, at.1, false, false);
    engine.end_pointer();
}

/// A filled, sharp-cornered box from (200, 200) to (400, 300), with the default stroke.
fn filled_box() -> DrawElement {
    let mut shape = filled(box_at(200.0, 200.0, 200.0, 100.0));
    shape.roundness = None;
    shape
}

/// The same with no stroke: a fill and nothing else.
fn bare_fill() -> DrawElement {
    let mut shape = filled_box();
    shape.stroke_color = "transparent".into();
    shape
}

fn is_filled(element: &DrawElement) -> bool {
    element.background_color == FILL
}

/// Whether the fill of a closed path covers `(x, y)`, by the rule the canvas fills with.
fn covers(element: &DrawElement, x: f64, y: f64) -> bool {
    polygon_includes_point_non_zero(Point { x, y }, &world_points(element))
}

#[test]
fn a_bite_at_the_edge_leaves_one_shape_with_a_notch() {
    let shape = filled_box();
    let id = shape.id.clone();
    let mut engine = cutter(vec![shape]);
    // On the right-hand side, half way down.
    dab(&mut engine, (400.0, 250.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 1, "a notch is not a second thing");
    let left = &all[0];
    assert_eq!(left.id, id);
    assert_eq!(
        left.kind,
        DrawElementType::Line,
        "a notched box is still a rectangle"
    );
    assert_eq!(
        left.polygon,
        Some(true),
        "what is left is not a closed path"
    );
    assert!(is_filled(left), "the fill went");
    assert_ne!(left.stroke_color, "transparent", "the stroke went");
    assert!(left.group_ids.is_empty(), "one element was put in a group");
    assert!(!covers(left, 395.0, 250.0), "the bite is still filled");
    assert!(covers(left, 300.0, 250.0));
    assert!(
        covers(left, 395.0, 205.0),
        "the corner beside the bite went"
    );
}

/// The ink of what is left stops at the ring: a stroked edge is cut half its stroke
/// wider, because the stroke carries that much ink past the edge.
#[test]
fn the_new_edge_is_as_far_from_the_pointer_as_the_ink_must_be() {
    let shape = filled_box();
    let clear = 10.0 + shape.stroke_width / 2.0;
    let mut engine = cutter(vec![shape, {
        let mut bare = bare_fill();
        bare.x = 600.0;
        bare
    }]);
    dab(&mut engine, (400.0, 250.0));
    dab(&mut engine, (800.0, 250.0));

    let nearest = |element: &DrawElement, x: f64| {
        world_points(element)
            .iter()
            .map(|p| (p.x - x).hypot(p.y - 250.0))
            .fold(f64::MAX, f64::min)
    };
    let all = alive(&engine);
    let stroked = all.iter().find(|e| e.x < 500.0).unwrap();
    let bare = all.iter().find(|e| e.x >= 500.0).unwrap();
    assert!(
        (nearest(stroked, 400.0) - clear).abs() < 0.3,
        "{}",
        nearest(stroked, 400.0)
    );
    assert!(
        (nearest(bare, 800.0) - 10.0).abs() < 0.3,
        "{}",
        nearest(bare, 800.0)
    );
}

#[test]
fn a_sweep_across_a_filled_shape_leaves_two_filled_shapes() {
    let mut shape = filled_box();
    shape.fill_style = FillStyle::CrossHatch;
    shape.group_ids = vec!["g1".into()];
    let id = shape.id.clone();
    let mut engine = cutter(vec![shape]);
    sweep(&mut engine, (300.0, 150.0), (300.0, 350.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 2, "a box cut through is two");
    assert_eq!(all.iter().filter(|e| e.id == id).count(), 1);
    for part in &all {
        assert_eq!(part.kind, DrawElementType::Line);
        assert_eq!(part.polygon, Some(true));
        assert!(is_filled(part));
        assert_eq!(
            part.fill_style,
            FillStyle::CrossHatch,
            "the fill changed style"
        );
        assert_eq!(part.group_ids, vec!["g1".to_string()]);
        assert!(!covers(part, 300.0, 250.0), "the cut is still filled");
    }
    assert!(all.iter().any(|part| covers(part, 250.0, 250.0)));
    assert!(all.iter().any(|part| covers(part, 350.0, 250.0)));
}

/// A fill with a hole is one ring, the hole joined to the outline by a bridge walked out
/// and back. With no stroke that is all it needs: one element.
#[test]
fn a_hole_in_a_fill_with_no_stroke_is_one_element() {
    let shape = bare_fill();
    let id = shape.id.clone();
    let mut engine = cutter(vec![shape]);
    dab(&mut engine, (300.0, 250.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, id);
    assert!(is_filled(&all[0]));
    assert!(!covers(&all[0], 300.0, 250.0), "the hole is filled");
    assert!(covers(&all[0], 230.0, 250.0));
    assert!(covers(&all[0], 370.0, 250.0));
}

/// With a stroke, one ring will not do: the bridge would be stroked — a line from the
/// outline to the hole that nobody drew. So the fill is written with no stroke, each ring
/// is stroked by a line of its own, and the lot is one group.
#[test]
fn a_hole_in_a_stroked_fill_is_a_fill_and_its_edges_in_one_group() {
    let mut shape = filled_box();
    shape.group_ids = vec!["outer".into()];
    let (id, ink) = (shape.id.clone(), shape.stroke_color.clone());
    let mut engine = cutter(vec![shape]);
    dab(&mut engine, (300.0, 250.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 3, "a fill, its outline, and the hole's edge");
    let fills: Vec<&DrawElement> = all.iter().filter(|e| is_filled(e)).collect();
    let edges: Vec<&DrawElement> = all.iter().filter(|e| !is_filled(e)).collect();
    assert_eq!(fills.len(), 1);
    assert_eq!(edges.len(), 2);

    let fill = fills[0];
    assert_eq!(fill.id, id, "the fill is what the shape was");
    assert_eq!(
        fill.stroke_color, "transparent",
        "the bridge would be drawn"
    );
    assert!(!covers(fill, 300.0, 250.0), "the hole is filled");
    assert!(covers(fill, 230.0, 250.0));
    for edge in &edges {
        assert_eq!(edge.stroke_color, ink);
        assert_eq!(edge.background_color, "transparent");
        assert_eq!(edge.polygon, Some(true));
    }
    // One of the edges is the box's, and one is the hole's.
    assert!(edges.iter().any(|edge| covers(edge, 205.0, 205.0)));
    assert!(edges
        .iter()
        .any(|edge| covers(edge, 300.0, 250.0) && !covers(edge, 205.0, 205.0)));

    // One group, inside the group the shape was in.
    let together = &fill.group_ids[0];
    assert_ne!(together, "outer");
    for element in &all {
        assert_eq!(
            element.group_ids,
            vec![together.clone(), "outer".to_string()]
        );
    }
}

/// And it goes on working: the next sweep carves the fill and cuts its edges, each as
/// what it is, so the hole opened to the outside is a notch in both.
#[test]
fn a_shape_with_a_hole_can_be_cut_again() {
    let mut engine = cutter(vec![filled_box()]);
    dab(&mut engine, (300.0, 250.0));
    assert_eq!(alive(&engine).len(), 3);
    // From the hole out through the right-hand side.
    sweep(&mut engine, (300.0, 250.0), (430.0, 250.0));

    let all = alive(&engine);
    let fills: Vec<&DrawElement> = all.iter().filter(|e| is_filled(e)).collect();
    assert_eq!(fills.len(), 1, "the fill came apart");
    assert!(
        !covers(fills[0], 350.0, 250.0),
        "the channel is still filled"
    );
    assert!(covers(fills[0], 230.0, 250.0));
    assert!(
        all.iter()
            .filter(|e| !is_filled(e))
            .all(|edge| edge.polygon != Some(true)),
        "an edge the sweep went through is still closed"
    );
}

#[test]
fn one_undo_gives_the_filled_rectangle_back() {
    let shape = filled_box();
    let before = shape.clone();
    let mut engine = cutter(vec![shape]);
    dab(&mut engine, (300.0, 250.0));
    assert_eq!(alive(&engine).len(), 3);

    engine.undo();
    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, before.id);
    assert_eq!(all[0].kind, DrawElementType::Rectangle);
    assert_eq!(all[0].stroke_color, before.stroke_color);
    assert!(all[0].group_ids.is_empty());
}

#[test]
fn nothing_changes_until_release_and_the_painter_has_the_carved_shape() {
    let shape = filled_box();
    let id = shape.id.clone();
    let mut engine = cutter(vec![shape]);
    let before = engine.export_json();
    engine.begin_pointer(300.0, 150.0, false, false);
    engine.move_pointer(300.0, 350.0, false, false);

    assert_eq!(
        engine.export_json(),
        before,
        "the document changed mid-sweep"
    );
    let view = engine.paint_view();
    assert_eq!(view.elements.len(), 2);
    for part in &view.elements {
        assert_eq!(part.id, id);
        assert!(is_filled(part));
    }
    engine.cancel_pointer();
    assert_eq!(engine.paint_view().elements.len(), 1);
    engine.end_pointer();
    assert_eq!(engine.export_json(), before);
}

#[test]
fn a_filled_ellipse_keeps_its_shape_round_the_bite() {
    let shape = filled(ellipse_at(200.0, 200.0, 300.0, 200.0));
    let mut engine = cutter(vec![shape]);
    // At its right-hand end, (500, 300).
    dab(&mut engine, (500.0, 300.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].kind, DrawElementType::Line);
    assert!(is_filled(&all[0]));
    assert!(!covers(&all[0], 495.0, 300.0));
    // Everything left is on or inside the ellipse it was.
    for p in world_points(&all[0]) {
        let radial = (((p.x - 350.0) / 150.0).powi(2) + ((p.y - 300.0) / 100.0).powi(2)).sqrt();
        assert!(radial <= 1.0 + 1e-3, "{p:?} is outside the ellipse");
    }
    for (x, y) in [(350.0, 205.0), (205.0, 300.0), (350.0, 395.0)] {
        assert!(covers(&all[0], x, y), "({x}, {y}) is no longer filled");
    }
}

/// A closed line with a background — what a bucket fill leaves — is an area too, and
/// stays the kind it was.
#[test]
fn a_filled_closed_line_is_carved_and_stays_a_line() {
    let mut blob = connector(100.0, 100.0, 100.0, 100.0, DrawElementType::Line);
    blob.roundness = None;
    blob.points = Some(vec![
        [0.0, 0.0],
        [400.0, 0.0],
        [400.0, 200.0],
        [0.0, 200.0],
        [0.0, 0.0],
    ]);
    blob.polygon = Some(true);
    blob.background_color = FILL.into();
    blob.stroke_color = "transparent".into();
    let id = blob.id.clone();
    let mut engine = cutter(vec![blob]);
    sweep(&mut engine, (300.0, 50.0), (300.0, 350.0));

    let all = alive(&engine);
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|part| part.id == id));
    for part in &all {
        assert_eq!(part.kind, DrawElementType::Line);
        assert!(is_filled(part));
        assert_eq!(part.stroke_color, "transparent");
    }
}

/// A traced picture is fills with their holes on bridges. Rubbing at one must not fill a
/// hole in, wherever the rubbing is — on the bridge included.
#[test]
fn a_fill_stored_with_a_hole_keeps_the_hole() {
    // A 200 × 200 square with a 40 × 40 hole in its middle, the hole on a bridge from the
    // square's first corner: out to the hole, round it, and back.
    let mut ring = connector(100.0, 100.0, 100.0, 100.0, DrawElementType::Line);
    ring.roundness = None;
    ring.points = Some(vec![
        [0.0, 0.0],
        [80.0, 80.0],
        [80.0, 120.0],
        [120.0, 120.0],
        [120.0, 80.0],
        [80.0, 80.0],
        [0.0, 0.0],
        [200.0, 0.0],
        [200.0, 200.0],
        [0.0, 200.0],
        [0.0, 0.0],
    ]);
    ring.polygon = Some(true);
    ring.background_color = FILL.into();
    ring.stroke_color = "transparent".into();
    assert!(!covers(&ring, 200.0, 200.0), "setup: the keyhole is a hole");

    for at in [(280.0, 280.0), (140.0, 140.0)] {
        let mut engine = cutter(vec![ring.clone()]);
        dab(&mut engine, at);
        let all = alive(&engine);
        assert_eq!(all.len(), 1, "rubbing at {at:?}");
        assert!(
            !covers(&all[0], 200.0, 200.0),
            "the hole filled in at {at:?}"
        );
        assert!(!covers(&all[0], at.0, at.1), "nothing was taken at {at:?}");
        assert!(covers(&all[0], 120.0, 250.0), "the fill went at {at:?}");
    }
}

/// What only a shape has goes when it stops being one, as with a hollow shape: its label
/// is free text where it stood, and an arrow that held it lets go.
#[test]
fn a_carved_shape_lets_go_of_its_label_and_of_the_arrow_that_held_it() {
    let from = filled(box_at(0.0, 210.0, 80.0, 80.0));
    let mut shape = filled_box();
    let (width, height) = measure_text("hi", 20.0);
    let mut label = text_at(300.0 - width / 2.0, 250.0 - height / 2.0, width, height);
    label.text = Some("hi".into());
    label.container_id = Some(shape.id.clone());
    shape.bound_text_id = Some(label.id.clone());
    let (shape_id, label_id) = (shape.id.clone(), label.id.clone());
    let mut engine = engine_with_measure(vec![from, shape, label]);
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
    dab(&mut engine, (400.0, 205.0));

    let all = alive(&engine);
    let text = all
        .iter()
        .find(|e| e.id == label_id)
        .expect("the label went");
    assert_eq!(text.container_id, None);
    assert!(all.iter().all(|e| e.bound_text_id.is_none()));
    let after = all
        .iter()
        .find(|e| e.id == arrow.id)
        .expect("the arrow went");
    assert_eq!(after.end_binding, None);
    assert_eq!(after.points, arrow.points, "the arrow moved");

    engine.undo();
    let back = alive(&engine);
    let shape = back.iter().find(|e| e.id == shape_id).unwrap();
    assert_eq!(shape.kind, DrawElementType::Rectangle);
    assert_eq!(shape.bound_text_id.as_deref(), Some(label_id.as_str()));
    let arrow = back.iter().find(|e| e.id == arrow.id).unwrap();
    assert_eq!(arrow.end_binding.as_deref(), Some(shape_id.as_str()));
}

/// A filled cylinder is a silhouette, filled, and a rim drawn inside it. The silhouette is
/// carved; the rim is a stroke, and comes through as a line with no fill of its own.
#[test]
fn a_filled_figure_keeps_the_stroke_drawn_inside_it() {
    let shape = filled(figure_at(
        200.0,
        200.0,
        200.0,
        200.0,
        FigureKind::Cylinder,
        None,
        None,
    ));
    let mut engine = cutter(vec![shape]);
    // A bite out of its left side, half way down, clear of the rim at the top.
    dab(&mut engine, (200.0, 320.0));

    let all = alive(&engine);
    let fills: Vec<&DrawElement> = all.iter().filter(|e| is_filled(e)).collect();
    let strokes: Vec<&DrawElement> = all.iter().filter(|e| !is_filled(e)).collect();
    assert_eq!(fills.len(), 1);
    assert!(!covers(fills[0], 205.0, 320.0));
    assert!(covers(fills[0], 300.0, 320.0));
    assert!(!strokes.is_empty(), "the rim went with the fill");
    for stroke in strokes {
        assert_eq!(stroke.kind, DrawElementType::Line);
        assert_eq!(stroke.background_color, "transparent");
    }
}

#[test]
fn a_filled_shape_wholly_under_the_ring_is_deleted() {
    let mut speck = filled(box_at(296.0, 246.0, 8.0, 8.0));
    speck.roundness = None;
    let mut engine = cutter(vec![speck]);
    dab(&mut engine, (300.0, 250.0));
    assert!(alive(&engine).is_empty());
    engine.undo();
    assert_eq!(alive(&engine)[0].kind, DrawElementType::Rectangle);
}

/// A long scribble inside one shape is many carves of the same area. However it goes,
/// none is refused and the shape it leaves is still one fill.
#[test]
fn a_scribble_inside_a_shape_is_carved_all_the_way() {
    let mut shape = bare_fill();
    shape.width = 400.0;
    shape.height = 300.0;
    let mut engine = cutter(vec![shape]);
    engine.begin_pointer(260.0, 260.0, false, false);
    for step in 1..=60 {
        let t = f64::from(step) / 60.0;
        let angle = t * std::f64::consts::TAU * 3.0;
        engine.move_pointer(
            400.0 + (40.0 + 80.0 * t) * angle.cos(),
            350.0 + (30.0 + 60.0 * t) * angle.sin(),
            false,
            false,
        );
    }
    assert_eq!(
        engine.carves_refused(),
        0,
        "a carve was refused mid-scribble"
    );
    engine.end_pointer();

    let all = alive(&engine);
    assert!(!all.is_empty());
    assert!(all.iter().all(is_filled));
    assert!(
        all.iter().all(|part| !covers(part, 260.0, 260.0)),
        "where the scribble began is still filled"
    );
    assert!(all.iter().any(|part| covers(part, 205.0, 205.0)));
    for part in &all {
        assert!(part.points.as_ref().unwrap().len() < 8_000);
    }
}
