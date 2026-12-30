//! A tap with the pen is a dot, and a short stroke is as long as the hand made it.
//!
//! The oracle keeps a press that never moved: its release adds a second point a ten
//! thousandth of a unit away, "Allows dots to avoid being flagged as infinitely small"
//! (`packages/excalidraw/components/App.tsx@1118751f:11670-11698`), and perfect-freehand
//! closes a stroke that short with its two round ends: a dot as wide as the pen.
//!
//! Ours threw it away, and had nothing to paint one with. A full stop, an eye, the dot of
//! an i each had to be a ring drawn round and round.

mod common;
use common::*;
use draw_engine::freehand::{Ink, Variability};
use draw_engine::render::path_data::freehand_path_data_of;
use draw_engine::scene::rig::ink_of;
use draw_engine::*;

fn pencil(width: f64) -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Freedraw);
    engine.set_next_style(DrawElementStylePatch {
        stroke_width: Some(width),
        ..Default::default()
    });
    engine
}

fn tap(engine: &mut DrawEngine, x: f64, y: f64) {
    engine.begin_pointer(x, y, false, false);
    engine.end_pointer();
}

fn strokes(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|el| el.kind == DrawElementType::Freedraw && !el.is_deleted)
        .collect()
}

/// A dot's path: its left end, and its radius off the first half turn — with the rest of
/// it what a circle of that radius is written as.
fn circle(data: &str) -> ([f64; 2], f64) {
    let (from, turns) = data.strip_prefix('M').unwrap().split_once('a').unwrap();
    let from: Vec<f64> = from.split(' ').map(|n| n.parse().unwrap()).collect();
    let radius: f64 = turns.split(' ').next().unwrap().parse().unwrap();
    assert_eq!(
        turns,
        format!(
            "{radius} {radius} 0 1 0 {0} 0a{radius} {radius} 0 1 0 -{0} 0Z",
            2.0 * radius
        )
    );
    ([from[0] + radius, from[1]], radius)
}

#[test]
fn a_tap_leaves_a_dot_and_the_pen_in_hand() {
    let mut engine = pencil(2.0);
    tap(&mut engine, 100.0, 100.0);
    let all = strokes(&engine);
    assert_eq!(all.len(), 1, "a tap is a dot, and a dot is kept");
    let points = all[0].points.as_deref().unwrap();
    assert_eq!(points.len(), 2, "two points, as the oracle writes one");
    let step = (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1]);
    assert!(step > 0.0 && step < 0.001, "{step} apart");
    assert_eq!(
        all[0].variability(),
        Some(Variability::Constant),
        "by the pen in hand"
    );
    assert_eq!(engine.get_tool(), DrawTool::Freedraw);
    engine.undo();
    assert!(strokes(&engine).is_empty(), "one undo takes it back");
}

/// Round, as wide as the pen and where it was put down: at every zoom, and whatever the
/// line's width is read from.
#[test]
fn it_is_a_disc_as_wide_as_the_pen() {
    for width in [1.0, 2.4, 4.0, 24.0] {
        for variability in [Variability::Constant, Variability::Variable] {
            let mut engine = pencil(width);
            engine.set_next_style(DrawElementStylePatch {
                variability: Some(variability),
                ..Default::default()
            });
            tap(&mut engine, 100.0, 100.0);
            let dot = strokes(&engine).pop().unwrap();
            for zoom in [0.25, 1.0, 4.0] {
                let data = freehand_path_data_of(ink_of(&dot), width, 1.0, zoom).expect("ink");
                let (centre, radius) = circle(&data);
                assert_close(radius, width / 2.0);
                assert!((dot.x + centre[0] - 100.0).abs() < 0.01, "{data}");
                assert!((dot.y + centre[1] - 100.0).abs() < 0.01, "{data}");
            }
        }
    }
}

/// Drawn at a hundredth or a hundred times over it is still a dot: how far is no travel is
/// a share of the line's width.
#[test]
fn it_is_a_dot_at_any_depth() {
    for zoom in [0.01, 0.1, 10.0, 1000.0, 1e6] {
        let mut engine = pencil(2.0);
        engine.set_dynamic_size(true);
        engine.set_camera(Camera {
            x: 0.0,
            y: 0.0,
            scale: zoom,
        });
        tap(&mut engine, 100.0, 100.0);
        let dot = strokes(&engine).pop().unwrap();
        assert!(ink_of(&dot).dot(dot.stroke_width).is_some(), "at {zoom}");
        let data = freehand_path_data_of(ink_of(&dot), dot.stroke_width, dot.unit(), zoom);
        assert_close_msg(circle(&data.unwrap()).1, 1.0, "the 100% one's");
    }
}

/// One press is one reading, however hard: there is nothing for it to vary with, so no
/// record of it is kept. A pen pressed harder where it stands has said more than one, and
/// keeps one for each point. Either is a dot as wide as the pen.
#[test]
fn a_dot_keeps_a_record_only_if_the_pen_pressed_harder_where_it_stood() {
    let mut engine = pencil(2.0);
    engine.set_pointer_kind(PointerKind::Pen);
    engine.set_pointer_pressure(0.3);
    tap(&mut engine, 100.0, 100.0);
    engine.begin_pointer(200.0, 100.0, false, false);
    for harder in [0.6, 0.9] {
        engine.set_pointer_pressure(harder);
        engine.move_pointer(200.0, 100.0, false, false);
    }
    engine.end_pointer();
    let dots = strokes(&engine);
    assert_eq!(dots[0].pressures, None);
    assert_eq!(dots[1].pressures, Some(vec![0.3, 0.6, 0.9]));
    assert_eq!(dots[1].points.as_ref().map(Vec::len), Some(3));
    for dot in &dots {
        assert!(ink_of(dot).dot(2.0).is_some());
    }
}

/// An older board may hold a click that shook: points in one place, which showed as
/// nothing. It still does — no mark appears on a drawing by itself.
#[test]
fn a_stroke_that_says_nothing_is_never_a_dot() {
    let points = [[0.0, 0.0], [0.0, 0.0]];
    assert_eq!(Ink::of(&points).dot(4.0), None);
    assert_eq!(freehand_path_data_of(Ink::of(&points), 4.0, 1.0, 1.0), None);
}

#[test]
fn the_shape_recogniser_leaves_nothing_for_a_tap() {
    let mut engine = pencil(2.0);
    engine.set_tool(DrawTool::AutoShape);
    tap(&mut engine, 100.0, 100.0);
    assert!(strokes(&engine).is_empty());
}

/// A press that was taken back — a second finger, Escape — is no tap.
#[test]
fn a_press_that_was_cancelled_leaves_nothing() {
    let mut engine = pencil(2.0);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.cancel_pointer();
    engine.end_pointer();
    assert!(strokes(&engine).is_empty());
}

/// The press that shuts a popover reaches the board with the pen in hand. A tap was only
/// the shutting: no dot, however the finger shook. A stroke begun with it is a stroke.
#[test]
fn a_tap_that_shut_a_menu_leaves_nothing_and_the_next_one_does() {
    let mut engine = pencil(2.0);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.press_only_closes();
    engine.end_pointer();
    assert!(strokes(&engine).is_empty());
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.press_only_closes();
    engine.move_pointer(103.0, 102.0, false, false);
    engine.end_pointer();
    assert!(strokes(&engine).is_empty(), "a tap that shook");
    assert_eq!(
        engine.get_tool(),
        DrawTool::Freedraw,
        "the pen is still in hand"
    );
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.press_only_closes();
    engine.move_pointer(130.0, 100.0, false, false);
    engine.end_pointer();
    assert_eq!(strokes(&engine).len(), 1, "a stroke is drawn");
    tap(&mut engine, 200.0, 200.0);
    assert_eq!(strokes(&engine).len(), 2, "and so is the next tap");
    // Told with no press open — the press was on the panel — it means nothing.
    engine.press_only_closes();
    tap(&mut engine, 300.0, 200.0);
    assert_eq!(strokes(&engine).len(), 3);
}

#[test]
fn a_dot_is_picked_erased_and_exported() {
    let mut engine = pencil(4.0);
    tap(&mut engine, 100.0, 100.0);
    let svg = svg_of(&engine, 10.0);
    assert!(
        svg.contains("<circle ") && svg.contains(" r=\"2\""),
        "{svg}"
    );
    assert!(!svg.contains("<polyline"), "{svg}");
    // By a click at its edge, and by a box round it.
    engine.set_tool(DrawTool::Select);
    tap(&mut engine, 102.0, 101.0);
    assert_eq!(engine.get_selection().len(), 1, "a click takes it");
    engine.clear_selection();
    engine.begin_pointer(80.0, 80.0, false, false);
    engine.move_pointer(120.0, 120.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection().len(), 1, "and a box");
    for mode in [EraserMode::Object, EraserMode::Cut, EraserMode::Trim] {
        let mut engine = pencil(4.0);
        tap(&mut engine, 100.0, 100.0);
        engine.set_eraser_mode(mode);
        engine.set_tool(DrawTool::Eraser);
        tap(&mut engine, 100.0, 100.0);
        assert!(strokes(&engine).is_empty(), "{mode:?}");
    }
}

/// Its turn when its scene is played.
#[test]
fn a_dot_takes_its_turn_in_a_scene() {
    let mut frame = frame_at_origin(400.0);
    frame.id = "scene".into();
    let mut engine = engine_with_scene(vec![frame]);
    engine.set_tool(DrawTool::Freedraw);
    tap(&mut engine, 100.0, 100.0);
    let plan = engine.scene_plan();
    assert_eq!(plan.len(), 1);
    assert!(plan[0].draw_ms.is_finite() && plan[0].draw_ms > 0.0);
    // The first moment of it on, it is whole: there is nothing of a dot to trace.
    let dot = strokes(&engine).pop().unwrap();
    let points = dot.points.as_deref().unwrap();
    let traced = draw_engine::render::reveal::partial_points(points, 0.1);
    let so_far = Ink {
        points: &traced,
        ..ink_of(&dot)
    };
    assert!(so_far.dot(dot.stroke_width).is_some());
}

fn area(path: &[[f64; 2]]) -> f64 {
    path.iter()
        .zip(path.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        .abs()
        / 2.0
}

/// A press that moved a little is a short stroke, as long as the hand went: round ends make
/// it a capsule, where it was a sliver a quarter to a half of one.
#[test]
fn a_short_stroke_is_the_capsule_the_hand_made() {
    for travel in [3.0, 6.0, 8.0, 12.0] {
        let mut engine = pencil(4.0);
        engine.begin_pointer(100.0, 100.0, false, false);
        for step in 1..=3 {
            engine.move_pointer(100.0 + travel * f64::from(step) / 3.0, 100.0, false, false);
        }
        engine.end_pointer();
        let stroke = strokes(&engine).pop().unwrap();
        let data = freehand_path_data_of(ink_of(&stroke), 4.0, 1.0, 1.0).unwrap();
        let whole = std::f64::consts::PI * 4.0 + 4.0 * travel;
        let painted = area(&steps_of(&data));
        assert!(
            (painted / whole - 1.0).abs() < 0.05,
            "{travel} px: {painted:.2} of {whole:.2}"
        );
    }
}
