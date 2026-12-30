//! A line of one width: what a stroke drawn by hand is, until she says otherwise.
//!
//! `strokeOptions.variability` is the oracle's (`packages/element/src/types.ts@1118751f:
//! 423-437`), "constant" by default (`appState.ts@1118751f:39`). A stroke that says so is
//! exactly its width everywhere with round ends, whatever pressures it carries; one that
//! says "variable" is as wide as the pen pressed or as the hand was slow; and one that says
//! nothing — every stroke on a board saved before 2026-12-30 — is drawn as it always was
//! (`ci_freehand_pressure.rs` › `todays_stroke` holds its path to the character).
//!
//! The oracle's constant line is 2.8 times `strokeWidth` wide. Ours is `strokeWidth`: what
//! a typed number means.

mod common;
use common::*;
use draw_engine::freehand::{Ink, Variability};
use draw_engine::render::path_data::{freehand_key_of, freehand_path_data, freehand_path_data_of};
use draw_engine::render::reveal::partial_points;
use draw_engine::scene::rig::ink_of;
use draw_engine::*;

/// Draws through `went` with the pencil, as far as the release.
fn hold(engine: &mut DrawEngine, went: &[[f64; 2]]) {
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(went[0][0], went[0][1], false, false);
    for at in &went[1..] {
        engine.move_pointer(at[0], at[1], false, false);
    }
}

fn draw(engine: &mut DrawEngine, went: &[[f64; 2]]) -> DrawElement {
    hold(engine, went);
    engine.end_pointer();
    engine.get_scene().pop().expect("a stroke")
}

/// A straight run 160 long, begun slowly and flicked at its end: what thinned to a point.
fn flick() -> Vec<[f64; 2]> {
    (0..=16)
        .map(|i| {
            let t = f64::from(i) / 16.0;
            [100.0 + 160.0 * t * t, 100.0]
        })
        .collect()
}

fn pencil(width: f64) -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_next_style(DrawElementStylePatch {
        stroke_width: Some(width),
        ..Default::default()
    });
    engine
}

fn says(variability: Variability) -> DrawElementStylePatch {
    DrawElementStylePatch {
        variability: Some(variability),
        ..Default::default()
    }
}

/// The ink of `stroke` as the canvas fills it at 100%, in the stroke's own coordinates.
fn ink(stroke: &DrawElement) -> Vec<[f64; 2]> {
    let data = freehand_path_data_of(ink_of(stroke), stroke.stroke_width, 1.0, 1.0);
    steps_of(&data.expect("ink"))
}

/// How wide a level run's ink is at `x`, looked for a fiftieth of a unit at a time.
fn width_at(ink: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let inside = (-500..=500)
        .filter(|step| inked(ink, [x, y + f64::from(*step) * 0.02]))
        .count();
    inside as f64 * 0.02
}

/// The variability a stroke's document says, and the document's own word for it.
fn written(stroke: &DrawElement) -> serde_json::Value {
    serde_json::to_value(stroke).unwrap()["strokeOptions"].clone()
}

#[test]
fn a_mouse_draws_one_width_from_end_to_end() {
    for width in [1.0, 2.4, 4.0, 12.0] {
        let stroke = draw(&mut pencil(width), &flick());
        assert_eq!(
            stroke.pressures, None,
            "with nothing stored of how it was pressed"
        );
        assert_eq!(
            written(&stroke),
            serde_json::json!({ "variability": "constant" })
        );
        let ink = ink(&stroke);
        for tenth in 0..=10 {
            let x = stroke.width * f64::from(tenth) / 10.0;
            let across = width_at(&ink, x, 0.0);
            assert!(
                (across - width).abs() < 0.05 * width + 0.05,
                "{across} at {x} along a line {width} wide"
            );
        }
        // Round ends: half the width further than the last point, and no corner there.
        let reach = width / 2.0;
        for (end, out) in [(0.0, -1.0), (stroke.width, 1.0)] {
            assert!(inked(&ink, [end + out * reach * 0.85, 0.0]), "past its end");
            assert!(!inked(&ink, [end + out * reach * 1.1, 0.0]), "and no more");
            let corner = reach * 0.9;
            assert!(
                !inked(&ink, [end + out * corner, corner]),
                "round, not square"
            );
        }
    }
}

/// Inside a right angle the thinning line left a web of 13.65 units of ink; a line of one
/// width leaves the join's own, near the 2.83 across the corner that is exact.
#[test]
fn a_right_angle_has_no_web() {
    let along = (0..=20).map(|i| [100.0 + 4.0 * f64::from(i), 100.0]);
    let down = (1..=20).map(|i| [180.0, 100.0 + 4.0 * f64::from(i)]);
    let went: Vec<[f64; 2]> = along.chain(down).collect();
    let mut engine = pencil(2.0);
    engine.set_pen_smoothing(0.0);
    let stroke = draw(&mut engine, &went);
    let ink = ink(&stroke);
    // From the corner in, along the bisector.
    let web = (0..400)
        .take_while(|step| {
            let in_ = f64::from(*step) * 0.05 / std::f64::consts::SQRT_2;
            inked(&ink, [80.0 - in_, in_])
        })
        .count() as f64
        * 0.05;
    assert!(
        web < 2.0,
        "{web} units of ink in from the corner's own point"
    );
}

/// How far `at` is from the line through `points`.
fn from_the_line(points: &[[f64; 2]], at: [f64; 2]) -> f64 {
    points
        .windows(2)
        .map(|step| {
            let (dx, dy) = (step[1][0] - step[0][0], step[1][1] - step[0][1]);
            let along = ((at[0] - step[0][0]) * dx + (at[1] - step[0][1]) * dy)
                / (dx * dx + dy * dy).max(f64::EPSILON);
            let along = along.clamp(0.0, 1.0);
            (step[0][0] + along * dx - at[0]).hypot(step[0][1] + along * dy - at[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// `places` joined by straight runs, a sample every four units or so.
fn runs(places: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = vec![places[0]];
    for pair in places.windows(2) {
        let steps = ((pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]) / 4.0).ceil();
        out.extend((1..=steps as u32).map(|step| {
            let t = f64::from(step) / steps;
            [
                pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                pair[0][1] + (pair[1][1] - pair[0][1]) * t,
            ]
        }));
    }
    out
}

/// An even line is what a round pen leaves: every place within half a width of the line,
/// and no other. Round a corner too, where laying one place a side on the bisector pinched
/// it — to three quarters of its width at a right angle, a third at a star's tip — and
/// thinned the whole run up to it once the sides were simplified for the zoom.
#[test]
fn it_is_what_a_round_pen_leaves_round_every_corner() {
    let star: Vec<[f64; 2]> = (0..6)
        .map(|i| {
            let a = -std::f64::consts::FRAC_PI_2 + f64::from(i * 4) * std::f64::consts::PI / 5.0;
            [50.0 + 45.0 * a.cos(), 50.0 + 45.0 * a.sin()]
        })
        .collect();
    let shapes = [
        (
            "a right angle",
            runs(&[[0.0, 0.0], [60.0, 0.0], [60.0, 60.0]]),
        ),
        (
            "the other way",
            runs(&[[0.0, 60.0], [60.0, 60.0], [60.0, 0.0]]),
        ),
        (
            "a zigzag",
            runs(&[[0.0, 0.0], [20.0, 50.0], [40.0, 0.0], [60.0, 50.0]]),
        ),
        (
            "out and back",
            runs(&[[0.0, 0.0], [60.0, 0.0], [10.0, 0.0]]),
        ),
        ("a star", runs(&star)),
        (
            "a box",
            runs(&[
                [0.0, 0.0],
                [60.0, 0.0],
                [60.0, 40.0],
                [0.0, 40.0],
                [0.0, 0.0],
            ]),
        ),
    ];
    for (what, points) in &shapes {
        let ink = Ink {
            variability: Some(Variability::Constant),
            ..Ink::of(points)
        };
        for (width, zoom) in [(3.0, 1.0), (4.0, 2.0), (12.0, 1.0)] {
            let path = steps_of(&freehand_path_data_of(ink, width, 1.0, zoom).expect("ink"));
            // Off by no more than the outline is simplified by, and a hundredth.
            let slack = 0.34 / zoom + 0.02;
            for x in -20..120 {
                for y in -20..120 {
                    let at = [f64::from(x) * 0.9, f64::from(y) * 0.9];
                    let away = from_the_line(points, at) - width / 2.0;
                    if away.abs() > slack {
                        assert_eq!(
                            inked(&path, at),
                            away < 0.0,
                            "{what}, {width} wide: {at:?} is {away:.2} past the edge"
                        );
                    }
                }
            }
        }
    }
}

/// Two strokes through one run of points are two inks, and must not share a cached path.
#[test]
fn an_even_line_is_cached_apart_from_one_that_says_nothing() {
    let points = vec![[0.0, 0.0], [10.0, 0.0], [30.0, 2.0], [60.0, 0.0]];
    let key = |variability| {
        let ink = Ink {
            variability,
            ..Ink::of(&points)
        };
        freehand_key_of(ink, 2.0, 1.0, 1.0)
    };
    let (silent, even, varies) = (
        key(None),
        key(Some(Variability::Constant)),
        key(Some(Variability::Variable)),
    );
    assert_ne!(silent, even);
    assert_ne!(even, varies);
    // Saying it varies draws what saying nothing draws.
    let path = |variability| {
        let ink = Ink {
            variability,
            ..Ink::of(&points)
        };
        freehand_path_data_of(ink, 2.0, 1.0, 1.0)
    };
    assert_eq!(
        path(Some(Variability::Variable)),
        freehand_path_data(&points, 2.0, 1.0, 1.0)
    );
    assert_ne!(path(Some(Variability::Constant)), path(None));
}

/// Whatever it holds: a pen that drew an even line keeps its pressures, for the day she
/// turns the row to Variable, and the line is one width until then.
#[test]
fn it_is_even_whatever_pressures_it_carries() {
    let mut engine = pencil(4.0);
    engine.set_next_style(says(Variability::Constant));
    engine.set_pointer_kind(PointerKind::Pen);
    engine.set_tool(DrawTool::Freedraw);
    engine.set_pointer_pressure(0.2);
    engine.begin_pointer(100.0, 100.0, false, false);
    for step in 1..=10 {
        engine.set_pointer_pressure(0.2 + 0.08 * f64::from(step));
        engine.move_pointer(100.0 + 12.0 * f64::from(step), 100.0, false, false);
    }
    engine.end_pointer();
    let stroke = engine.get_scene().pop().unwrap();
    assert_eq!(stroke.pressures.as_ref().map(Vec::len), Some(11));
    let even = ink(&stroke);
    assert!((width_at(&even, 2.0, 0.0) - 4.0).abs() < 0.25);
    assert!((width_at(&even, 110.0, 0.0) - 4.0).abs() < 0.25);
    engine.select(vec![stroke.id.clone()]);
    engine.apply_style(says(Variability::Variable));
    let varies = ink(&engine.get_scene().pop().unwrap());
    assert!(
        width_at(&varies, 2.0, 0.0) < 2.8,
        "as lightly as it was pressed"
    );
}

#[test]
fn both_pieces_of_an_even_line_are_even() {
    let mut engine = pencil(4.0);
    let went: Vec<[f64; 2]> = (0..=40)
        .map(|i| [100.0 + 5.0 * f64::from(i), 100.0])
        .collect();
    draw(&mut engine, &went);
    engine.set_eraser_mode(EraserMode::Cut);
    engine.set_tool(DrawTool::Eraser);
    engine.begin_pointer(200.0, 60.0, false, false);
    engine.move_pointer(200.0, 140.0, false, false);
    engine.end_pointer();
    let pieces: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .collect();
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert_eq!(piece.variability(), Some(Variability::Constant));
        let ink = ink(piece);
        for x in [1.0, piece.width / 2.0, piece.width - 1.0] {
            assert!((width_at(&ink, x, 0.0) - 4.0).abs() < 0.25, "at {x}");
        }
    }
}

/// Halfway through being drawn in, the line so far is as wide as it will be.
#[test]
fn a_line_being_drawn_in_is_even_so_far() {
    let stroke = draw(&mut pencil(4.0), &flick());
    let points = stroke.points.as_deref().unwrap();
    let whole = ink_of(&stroke);
    let traced = partial_points(points, 0.5);
    let so_far = Ink {
        points: &traced,
        ..whole
    };
    let data = freehand_path_data_of(so_far, 4.0, 1.0, 1.0).unwrap();
    let nib = traced.last().unwrap()[0];
    assert!((width_at(&steps_of(&data), nib - 0.5, 0.0) - 4.0).abs() < 0.3);
}

#[test]
fn its_svg_is_its_outline() {
    let mut engine = pencil(4.0);
    draw(&mut engine, &flick());
    let svg = svg_of(&engine, 10.0);
    assert!(svg.contains("<path d=\"M"), "{svg}");
    assert!(!svg.contains("<polyline"), "{svg}");
    // One that says nothing is the line of one width the file always had.
    let mut old = engine.get_scene().pop().unwrap();
    old.stroke_options = None;
    assert!(svg_of(&engine_with_scene(vec![old]), 10.0).contains("<polyline"));
}

// --------------------------------------------------------------------- who chooses

#[test]
fn a_real_pen_turns_the_row_to_variable_once_and_says_so() {
    let mut engine = pencil(2.0);
    engine.set_pointer_kind(PointerKind::Pen);
    engine.drain_events();
    hold(&mut engine, &flick());
    assert_eq!(
        engine.drain_events().notice,
        Some(Notice::PenFollowsPressure)
    );
    engine.end_pointer();
    let first = engine.get_scene().pop().unwrap();
    assert_eq!(
        first.variability(),
        Some(Variability::Variable),
        "from the first stroke"
    );
    assert_eq!(
        engine.selection_style().variability,
        Some(Variability::Variable)
    );
    // She turns it back, and the pen does not turn it again.
    engine.apply_style(says(Variability::Constant));
    draw(&mut engine, &flick());
    let events = engine.drain_events();
    assert_eq!(events.notice, None, "told once");
    let second = engine.get_scene().pop().unwrap();
    assert_eq!(second.variability(), Some(Variability::Constant));
}

#[test]
fn a_row_she_has_set_is_hers() {
    let mut engine = pencil(2.0);
    engine.set_next_style(says(Variability::Constant));
    engine.set_pointer_kind(PointerKind::Pen);
    let stroke = draw(&mut engine, &flick());
    assert_eq!(stroke.variability(), Some(Variability::Constant));
    assert_eq!(engine.drain_events().notice, None);
}

/// A finger on most screens reports a pressure of 1 all the way, which is a reading by
/// `pen_reading`: it is the pointer's kind that says a pen, and a phone keeps its even line.
#[test]
fn a_finger_is_no_pen_whatever_it_presses() {
    for kind in [PointerKind::Touch, PointerKind::Mouse] {
        let mut engine = pencil(2.0);
        engine.set_pointer_kind(kind);
        engine.set_pointer_pressure(1.0);
        let stroke = draw(&mut engine, &flick());
        assert_eq!(
            stroke.variability(),
            Some(Variability::Constant),
            "{kind:?}"
        );
        assert_eq!(engine.drain_events().notice, None);
    }
}

#[test]
fn the_row_reads_and_writes_the_strokes_selected() {
    let mut engine = pencil(2.0);
    let even = draw(&mut engine, &flick());
    let mut old = even.clone();
    old.id = "old".into();
    old.stroke_options = None;
    let mut shape = box_at(0.0, 0.0, 50.0, 50.0);
    shape.id = "box".into();
    let mut engine = engine_with_scene(vec![even.clone(), old.clone(), shape]);
    let of = |engine: &mut DrawEngine, ids: &[&str]| {
        engine.select(ids.iter().map(|id| (*id).to_string()).collect());
        engine.selection_style().variability
    };
    assert_eq!(of(&mut engine, &[&even.id]), Some(Variability::Constant));
    // One from an older board is drawn by the hand's speed, and the row says so.
    assert_eq!(of(&mut engine, &["old"]), Some(Variability::Variable));
    assert_eq!(of(&mut engine, &[&even.id, "old"]), None, "they disagree");
    assert_eq!(of(&mut engine, &["box"]), None);
    // Told it varies, which it does, it is left alone, stamp and all.
    engine.select(vec!["old".into()]);
    engine.apply_style(says(Variability::Variable));
    let kept = engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == "old")
        .unwrap();
    assert_eq!(kept, old);
    // And turned to Constant it is an even line from then on, in one step.
    engine.select(vec!["old".into(), "box".into()]);
    engine.apply_style(says(Variability::Constant));
    let all = engine.get_scene();
    let now = |id: &str| all.iter().find(|el| el.id == id).unwrap().stroke_options;
    assert_eq!(now("old").unwrap().variability, Variability::Constant);
    assert_eq!(now("box"), None, "a shape has no pressure");
    engine.undo();
    assert_eq!(
        engine
            .get_scene()
            .into_iter()
            .find(|el| el.id == "old")
            .unwrap()
            .stroke_options,
        None
    );
}

#[test]
fn a_shape_recognised_from_a_stroke_keeps_none_of_it() {
    let mut engine = pencil(2.0);
    engine.set_tool(DrawTool::AutoShape);
    engine.begin_pointer(100.0, 100.0, false, false);
    for step in 1..=20 {
        engine.move_pointer(100.0 + 10.0 * f64::from(step), 100.0, false, false);
    }
    engine.end_pointer();
    let line = engine.get_scene().pop().unwrap();
    assert_eq!(line.kind, DrawElementType::Line);
    assert_eq!(line.stroke_options, None);
}

// ----------------------------------------------------------------- what a document may say

#[test]
fn a_document_may_say_anything_and_never_loses_the_board() {
    let stroke = draw(&mut pencil(2.0), &flick());
    let read = |options: serde_json::Value| {
        let mut element = serde_json::to_value(&stroke).unwrap();
        element["strokeOptions"] = options;
        let document = serde_json::json!({ "type": "osidraw", "elements": [element] }).to_string();
        elements_from_json(&document).expect("the board opens")[0].variability()
    };
    use serde_json::json;
    assert_eq!(
        read(json!({ "variability": "constant" })),
        Some(Variability::Constant)
    );
    // The oracle's own, with the field nothing here reads.
    assert_eq!(
        read(json!({ "variability": "constant", "streamline": 0.2 })),
        Some(Variability::Constant)
    );
    // A word it does not know is "variable", as the oracle's restore has it.
    assert_eq!(
        read(json!({ "variability": "wavy" })),
        Some(Variability::Variable)
    );
    assert_eq!(read(json!({})), Some(Variability::Variable));
    for nothing in [json!(null), json!("constant"), json!(3)] {
        assert_eq!(read(nothing), None);
    }
    // And on a thing with no width to vary it is dropped.
    let mut shape = serde_json::to_value(box_at(0.0, 0.0, 9.0, 9.0)).unwrap();
    shape["strokeOptions"] = json!({ "variability": "constant" });
    let document = json!({ "type": "osidraw", "elements": [shape] }).to_string();
    assert_eq!(
        elements_from_json(&document).unwrap()[0].stroke_options,
        None
    );
}
