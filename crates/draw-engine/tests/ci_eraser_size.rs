//! The eraser's size: how far from the pointer it reaches, and the ring that shows it.
//!
//! The reach was one fixed number nobody could see — ten screen pixels either side of the
//! pointer, the hit tolerance every tool shares. Two things follow from making it a
//! setting. The default has to be that same ten pixels, or every board erases differently
//! than it did yesterday; and the ring drawn at the pointer has to be the reach itself,
//! not a picture of one, or a person aims with something that is lying to them.
//!
//! The size is a **diameter in screen pixels**: the ring is that wide on the glass at any
//! zoom, and so is what it takes.

mod common;
use common::*;
use draw_engine::*;

/// Ids still on the board.
fn alive(engine: &DrawEngine) -> Vec<String> {
    engine
        .get_scene()
        .into_iter()
        .filter(|e| !e.is_deleted)
        .map(|e| e.id)
        .collect()
}

/// A hollow box whose top edge runs along world y = 200, from x = 200 to 400.
fn hollow_box() -> DrawElement {
    box_at(200.0, 200.0, 200.0, 100.0)
}

/// One sweep, left to right, `above` **screen** pixels over the box's top edge.
fn sweep_above(engine: &mut DrawEngine, above: f64) {
    let left = world_to_screen(engine.camera, 100.0, 200.0);
    let right = world_to_screen(engine.camera, 500.0, 200.0);
    engine.set_tool(DrawTool::Eraser);
    engine.begin_pointer(left.x, left.y - above, false, false);
    engine.move_pointer(right.x, right.y - above, false, false);
    engine.end_pointer();
}

/// The guard on everything else here: out of the box the eraser is the one it was. Five
/// pixels off an edge takes the shape and thirty does not, as `ci_eraser.rs` pins for the
/// fixed tolerance this replaces.
#[test]
fn the_default_size_reaches_exactly_what_the_eraser_reached_before() {
    let engine = engine_with_scene(vec![]);
    assert_close(engine.eraser_size(), 20.0);

    let mut near = engine_with_scene(vec![hollow_box()]);
    sweep_above(&mut near, 9.5);
    assert!(alive(&near).is_empty(), "9.5px off the edge is inside 10");

    let mut far = engine_with_scene(vec![hollow_box()]);
    sweep_above(&mut far, 10.5);
    assert_eq!(alive(&far).len(), 1, "10.5px off the edge is outside 10");
}

#[test]
fn a_larger_eraser_takes_what_the_default_passes_by() {
    let mut engine = engine_with_scene(vec![hollow_box()]);
    engine.set_eraser_size(80.0);
    sweep_above(&mut engine, 30.0);
    assert!(
        alive(&engine).is_empty(),
        "an 80px eraser reaches 40px, and the edge was 30 away"
    );
}

#[test]
fn a_smaller_eraser_passes_by_what_the_default_takes() {
    let mut engine = engine_with_scene(vec![hollow_box()]);
    engine.set_eraser_size(8.0);
    sweep_above(&mut engine, 6.0);
    assert_eq!(
        alive(&engine).len(),
        1,
        "an 8px eraser reaches 4px, and the edge was 6 away"
    );
}

/// The setter answers with what it kept, so a host shows and stores the engine's number
/// rather than the one it asked for.
#[test]
fn the_size_is_clamped_to_its_range() {
    let mut engine = engine_with_scene(vec![]);
    assert_close(engine.set_eraser_size(1.0), ERASER_SIZE_MIN);
    assert_close(engine.eraser_size(), ERASER_SIZE_MIN);
    assert_close(engine.set_eraser_size(10_000.0), ERASER_SIZE_MAX);
    assert_close(engine.eraser_size(), ERASER_SIZE_MAX);

    engine.set_eraser_size(40.0);
    assert_close(engine.set_eraser_size(f64::NAN), 40.0);
    assert_close(engine.eraser_size(), 40.0);
}

/// A size is a width on the glass. Zoomed out to a half, the same thirty screen pixels
/// are sixty in the world, and the ring that covered them still does.
#[test]
fn the_reach_is_the_same_on_screen_at_any_zoom() {
    for factor in [0.5, 2.0] {
        let mut large = engine_with_scene(vec![hollow_box()]);
        large.zoom_at(0.0, 0.0, factor);
        large.set_eraser_size(80.0);
        sweep_above(&mut large, 30.0);
        assert!(alive(&large).is_empty(), "80px missed at zoom {factor}");

        let mut default = engine_with_scene(vec![hollow_box()]);
        default.zoom_at(0.0, 0.0, factor);
        sweep_above(&mut default, 30.0);
        assert_eq!(alive(&default).len(), 1, "20px reached 30 at zoom {factor}");
    }
}

/// The ring is where the pointer is and as wide as the size — in screen pixels, both, so
/// the painter has nothing to work out.
#[test]
fn the_ring_follows_a_hover_and_is_as_wide_as_the_size() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Eraser);
    assert!(
        engine.paint_view().eraser_ring.is_none(),
        "a ring with no pointer on the canvas"
    );

    engine.hover_pointer(300.0, 200.0);
    let (at, radius) = engine.paint_view().eraser_ring.expect("no ring on a hover");
    assert_point_close(at, Point { x: 300.0, y: 200.0 });
    assert_close(radius, 10.0);

    engine.set_eraser_size(40.0);
    let (_, radius) = engine.paint_view().eraser_ring.expect("the ring went");
    assert_close(radius, 20.0);

    engine.hover_pointer(310.0, 240.0);
    let (at, _) = engine.paint_view().eraser_ring.expect("the ring went");
    assert_point_close(at, Point { x: 310.0, y: 240.0 });
}

#[test]
fn the_ring_goes_with_the_sweep() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Eraser);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.move_pointer(180.0, 140.0, false, false);
    let (at, _) = engine.paint_view().eraser_ring.expect("no ring mid-sweep");
    assert_point_close(at, Point { x: 180.0, y: 140.0 });
    engine.end_pointer();
    let (at, _) = engine
        .paint_view()
        .eraser_ring
        .expect("the ring went at the release, with the pointer still there");
    assert_point_close(at, Point { x: 180.0, y: 140.0 });
}

#[test]
fn the_ring_goes_out_when_the_pointer_leaves() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Eraser);
    engine.hover_pointer(300.0, 200.0);
    assert!(
        engine.paint_view().eraser_ring.is_some(),
        "no ring to put out"
    );
    engine.end_hover();
    assert!(engine.paint_view().eraser_ring.is_none());
}

/// Only the eraser has a ring — and picking the eraser with the pointer already resting
/// on the canvas shows it without waiting for the pointer to move.
#[test]
fn only_the_eraser_has_a_ring() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Select);
    engine.hover_pointer(300.0, 200.0);
    assert!(
        engine.paint_view().eraser_ring.is_none(),
        "the selection tool drew a ring"
    );

    engine.set_tool(DrawTool::Eraser);
    assert!(
        engine.paint_view().eraser_ring.is_some(),
        "no ring until the pointer moved"
    );

    engine.set_tool(DrawTool::Rectangle);
    assert!(
        engine.paint_view().eraser_ring.is_none(),
        "the ring outlived the eraser"
    );
}

/// An export is the drawing, not the editor over it.
#[test]
fn an_export_shows_no_ring() {
    let mut engine = engine_with_scene(vec![hollow_box()]);
    engine.set_tool(DrawTool::Eraser);
    engine.hover_pointer(300.0, 200.0);
    assert!(engine.paint_view().eraser_ring.is_some());

    let scene = engine.get_scene();
    let all: Vec<&DrawElement> = scene.iter().collect();
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(engine.export_view_of(&frame, &all).eraser_ring.is_none());
}
