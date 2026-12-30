//! How much the hand is steadied, and what it costs a corner.
//!
//! One number from 0 to 1, with the meaning the oracle's `streamline` has: each point goes
//! `0.15 + (1 - smoothing) * 0.85` of the way to the pointer (`freehand::pull_for`). Until
//! she moves the slider it follows what draws, 0.5 for a mouse and 0.2 for a pen or a
//! finger (`App.tsx@1118751f:9929-9932`). The slider is ours, a fresh design of 2026-12-30.

mod common;
use common::*;
use draw_engine::freehand::{corners, pull_for};
use draw_engine::*;

/// The board places of the points a stroke through `went` is stored with.
fn drawn(engine: &mut DrawEngine, went: &[[f64; 2]]) -> Vec<[f64; 2]> {
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(went[0][0], went[0][1], false, false);
    for at in &went[1..] {
        engine.move_pointer(at[0], at[1], false, false);
    }
    engine.end_pointer();
    let stroke = engine.get_scene().pop().expect("a stroke");
    stroke
        .points
        .unwrap()
        .iter()
        .map(|[x, y]| [stroke.x + x, stroke.y + y])
        .collect()
}

fn by(kind: PointerKind) -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_pointer_kind(kind);
    engine
}

/// A right angle, a pixel and a half a step: along 60, then down 60.
fn right_angle() -> Vec<[f64; 2]> {
    let along = (0..=40).map(|i| [100.0 + 1.5 * f64::from(i), 100.0]);
    let down = (1..=40).map(|i| [160.0, 100.0 + 1.5 * f64::from(i)]);
    along.chain(down).collect()
}

fn ring(across: f64, moves: u32) -> Vec<[f64; 2]> {
    (0..=moves)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k) / f64::from(moves);
            [
                200.0 + across / 2.0 * a.cos(),
                200.0 + across / 2.0 * a.sin(),
            ]
        })
        .collect()
}

fn area(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        .abs()
        / 2.0
}

fn nearest_to(points: &[[f64; 2]], at: [f64; 2]) -> f64 {
    points
        .iter()
        .map(|p| (p[0] - at[0]).hypot(p[1] - at[1]))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn the_setting_means_what_the_oracles_does() {
    assert_close(pull_for(0.5), 0.575);
    assert_close(pull_for(0.2), 0.83);
    assert_close(pull_for(0.0), 1.0);
    assert_close(pull_for(1.0), 0.15);
    assert_close_msg(pull_for(7.0), 0.15, "held to its range");
}

#[test]
fn until_she_says_it_follows_what_draws() {
    assert_close(by(PointerKind::Mouse).pen_smoothing(), 0.5);
    assert_close(by(PointerKind::Pen).pen_smoothing(), 0.2);
    assert_close(by(PointerKind::Touch).pen_smoothing(), 0.2);
    // Once she has, it is hers whatever draws, and the panel shows it.
    let mut engine = by(PointerKind::Mouse);
    assert_close(engine.set_pen_smoothing(0.35), 0.35);
    engine.set_pointer_kind(PointerKind::Pen);
    assert_close(engine.pen_smoothing(), 0.35);
    assert_close(engine.selection_style().smoothing, 0.35);
    assert_close(engine.set_pen_smoothing(4.0), 1.0);
    assert_close_msg(
        engine.set_pen_smoothing(f64::NAN),
        1.0,
        "no number, no change",
    );
    // And the names the platform gives are the three.
    assert_eq!(PointerKind::parse("pen"), PointerKind::Pen);
    assert_eq!(PointerKind::parse("touch"), PointerKind::Touch);
    assert_eq!(PointerKind::parse(""), PointerKind::Mouse);
}

#[test]
fn at_nothing_the_stored_points_are_the_pointers() {
    let mut engine = by(PointerKind::Mouse);
    engine.set_pen_smoothing(0.0);
    let went = right_angle();
    let kept = drawn(&mut engine, &went);
    assert_eq!(kept.len(), went.len());
    for (kept, went) in kept.iter().zip(&went) {
        assert!((kept[0] - went[0]).hypot(kept[1] - went[1]) < 1e-9);
    }
}

#[test]
fn lower_keeps_the_corner() {
    let corner = [160.0, 100.0];
    let kept = |smoothing: f64| {
        let mut engine = by(PointerKind::Mouse);
        engine.set_pen_smoothing(smoothing);
        drawn(&mut engine, &right_angle())
    };
    let pen = kept(0.2);
    assert!(
        nearest_to(&pen, corner) < 0.4,
        "a pen's is within {:.2} of the corner",
        nearest_to(&pen, corner)
    );
    let turns = |points: &[[f64; 2]]| corners(points).into_iter().filter(|turn| *turn).count();
    assert_eq!(turns(&pen), 1, "and is drawn as one");
    let steadied = kept(0.9);
    assert!(
        nearest_to(&steadied, corner) > 1.5,
        "steadied, it is rounded"
    );
}

#[test]
fn a_small_loop_keeps_its_area() {
    let went = ring(8.0, 24);
    let kept = |smoothing: f64| {
        let mut engine = by(PointerKind::Mouse);
        engine.set_pen_smoothing(smoothing);
        area(&drawn(&mut engine, &went)) / area(&went)
    };
    assert!(kept(0.2) > 0.95, "a pen's keeps {:.3}", kept(0.2));
    assert_close(kept(0.0), 1.0);
    assert!(kept(0.5) > kept(0.8), "the more steadied, the smaller");
}

/// The setting is for the strokes to come: one on the board is stored as it was drawn.
#[test]
fn a_stroke_already_drawn_is_not_touched() {
    let mut engine = by(PointerKind::Mouse);
    drawn(&mut engine, &right_angle());
    let before = engine.get_scene();
    engine.set_pen_smoothing(0.0);
    assert_eq!(engine.get_scene(), before);
}
