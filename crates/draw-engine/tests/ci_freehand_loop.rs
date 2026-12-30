//! A stroke drawn back to where it began is a loop at every size.
//!
//! Its colour is painted only while its two ends are within 8 board units of each other
//! (`scene/geometry.rs` › `is_path_a_loop`). A hand never lands on the point it started
//! from, so a loop drawn with its ends 3 units apart lost all its colour once it was made
//! three times as large. So the last point is put on the first as the stroke ends:
//! `packages/excalidraw/actions/actionFinalize.tsx@1118751f:310-334`, "This ensures that loop
//! remains closed at different scales", which a freehand stroke goes through at the
//! release (`packages/excalidraw/components/App.tsx@1118751f:11670-11695`).

mod common;
use common::*;
use draw_engine::*;

/// Draws a leaf by hand: once round, stopping `short` of the point it began at, both as
/// the screen has them at 1:1.
fn leaf(engine: &mut DrawEngine, short: f64) -> DrawElement {
    let at = |i: u32| {
        let turn = std::f64::consts::TAU * f64::from(i) / 40.0;
        (200.0 + 30.0 * turn.cos(), 200.0 + 45.0 * turn.sin())
    };
    engine.set_tool(DrawTool::Freedraw);
    let (x, y) = at(0);
    engine.begin_pointer(x, y, false, false);
    for i in 1..40 {
        let (x, y) = at(i);
        engine.move_pointer(x, y, false, false);
    }
    // The pen lags behind the pointer: held where it stops until it has caught up.
    for _ in 0..40 {
        engine.move_pointer(x, y - short, false, false);
    }
    engine.end_pointer();
    engine.get_scene().pop().expect("a stroke was drawn")
}

fn ends_apart(element: &DrawElement) -> f64 {
    let points = element.points.as_ref().expect("a stroke has points");
    let (first, last) = (points[0], points[points.len() - 1]);
    (first[0] - last[0]).hypot(first[1] - last[1])
}

fn painted(element: &DrawElement) -> bool {
    render::opts::is_path_a_loop(element)
}

fn pink() -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(DrawElementStylePatch {
        background_color: Some("#ffc9c9".into()),
        ..Default::default()
    });
    engine
}

#[test]
fn a_filled_loop_keeps_its_colour_when_it_is_made_larger() {
    let mut engine = pink();
    let drawn = leaf(&mut engine, 5.0);
    assert!(painted(&drawn), "it holds colour as it is drawn");

    engine.set_tool(DrawTool::Select);
    engine.select(vec![drawn.id.clone()]);
    let layout = engine.paint_view().handle_layout;
    let corner = selection_handles(&drawn, layout)
        .into_iter()
        .find(|handle| handle.kind == HandleKind::Se)
        .expect("a corner to pull");
    engine.begin_pointer(corner.x, corner.y, false, false);
    engine.move_pointer(corner.x + 130.0, corner.y + 200.0, false, false);
    engine.end_pointer();

    let larger = engine.get_scene().pop().expect("still there");
    assert!(
        larger.height > drawn.height * 2.5,
        "it was made larger, or this proves nothing: {} from {}",
        larger.height,
        drawn.height
    );
    assert!(
        painted(&larger),
        "the colour went: the ends are {} apart, {} as drawn",
        ends_apart(&larger),
        ends_apart(&drawn)
    );
}

/// The oracle's radius, 8 pixels of the screen: how well a hand can aim is a fact about the
/// screen. A stroke that stops further off is an open one and stays as it was drawn.
#[test]
fn only_a_stroke_that_comes_back_to_its_start_is_closed() {
    for (scale, short, closes) in [
        (1.0, 5.0, true),
        (1.0, 7.5, true),
        (1.0, 9.0, false),
        (4.0, 7.5, true),
        (4.0, 9.0, false),
        (0.25, 7.5, true),
        (0.25, 9.0, false),
    ] {
        let mut engine = pink();
        engine.camera.scale = scale;
        let drawn = leaf(&mut engine, short);
        let apart = ends_apart(&drawn);
        assert_eq!(
            apart == 0.0,
            closes,
            "{short} px short at zoom {scale}: the ends are {apart} apart"
        );
        if !closes {
            assert!(
                (apart - short / scale).abs() < 0.5 / scale,
                "moved: {apart}"
            );
        }
    }
}
