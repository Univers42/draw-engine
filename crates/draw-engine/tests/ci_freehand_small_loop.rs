//! A small loop is kept the size it was drawn.
//!
//! Every pointer move adds one point to a stroke, pulled toward the pointer from the
//! point before it (`engine/pointer_move.rs`, the `Freedraw` arm; `freehand.rs` ›
//! `streamline`). That is a low-pass filter, and round a turn it cuts inside: a ring of
//! `n` moves is kept at `k / |1 − (1 − k)·e^(−2πi/n)|` of its size, `k` the share of the
//! way each point goes.
//!
//! The oracle's `k` is perfect-freehand's `t = 0.15 + (1 − streamline) × 0.85`
//! (`perfect-freehand@1.2.0`, `getStrokePoints`): 0.575 for a mouse, whose streamline is
//! 0.5, and 0.83 for a pen or a finger, whose streamline is 0.2
//! (`packages/common/src/constants.ts@1118751f:618-619`,
//! `packages/excalidraw/components/App.tsx@1118751f:9929-9932`). Its last point is the
//! release itself (`last: true`, `packages/element/src/shape.ts@1118751f:1236-1244`).
//! And it pulls only the **line**: what it stores is where the pointer went
//! (`App.tsx@1118751f:11179-11203`), so the box and the colour of a loop are as drawn
//! (`shape.ts@1118751f:580-581`, `:980-988`).
//!
//! Ours went half way, for every pointer, and never reached the release: a ring of eight
//! moves was kept at 0.68 of its size. It goes as far as the oracle's line now, and ends on
//! the release. It still stores the pulled points, so the box and the colour of a loop are
//! the line's and not the pointer's.

mod common;
use common::*;
use draw_engine::*;

/// A ring `across` wide round `(cx, cy)`, drawn in `moves` pointer moves and released
/// where it was pressed. The places the pointer went, the press first.
fn draw_ring(engine: &mut DrawEngine, cx: f64, cy: f64, across: f64, moves: u32) -> Vec<[f64; 2]> {
    let place = |k: u32| {
        let a = std::f64::consts::TAU * f64::from(k) / f64::from(moves);
        [cx + across / 2.0 * a.cos(), cy + across / 2.0 * a.sin()]
    };
    let mut went = vec![place(0)];
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(went[0][0], went[0][1], false, false);
    for k in 1..=moves {
        let at = place(k);
        engine.move_pointer(at[0], at[1], false, false);
        went.push(at);
    }
    engine.end_pointer();
    went
}

fn only_stroke(engine: &DrawEngine) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.kind == DrawElementType::Freedraw)
        .expect("the gesture left a stroke")
}

/// The line the oracle draws through the places a mouse went: perfect-freehand's
/// `getStrokePoints` with `streamline: 0.5` and `last: true`, less the points it leaves
/// out at the start of a stroke (which only makes the oracle's line larger than this).
fn oracle_line(went: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let t = 0.15 + (1.0 - 0.5) * 0.85;
    let mut line = vec![went[0]];
    for (index, at) in went.iter().enumerate().skip(1) {
        let before = *line.last().unwrap();
        line.push(if index == went.len() - 1 {
            *at
        } else {
            [
                before[0] + (at[0] - before[0]) * t,
                before[1] + (at[1] - before[1]) * t,
            ]
        });
    }
    line
}

/// The stroke ends where the pen was lifted: a loop drawn back onto its start closes.
#[test]
fn a_stroke_ends_on_the_place_the_pointer_was_released() {
    let mut engine = engine_with_scene(vec![]);
    let went = draw_ring(&mut engine, 200.0, 200.0, 8.0, 8);
    let stroke = only_stroke(&engine);
    let points = stroke.points.as_deref().unwrap();
    let last = points[points.len() - 1];
    let released = went[went.len() - 1];
    let short = (stroke.x + last[0] - released[0]).hypot(stroke.y + last[1] - released[1]);
    assert!(
        short < 1e-9,
        "the stroke stops {short:.2} units short of where the pointer was released"
    );
}

/// A ring 8 units across in eight moves — an eye, a full stop, drawn quickly — is kept
/// at least as large as the oracle's line through the same places.
#[test]
fn a_small_ring_is_kept_as_large_as_the_oracles_line() {
    let mut engine = engine_with_scene(vec![]);
    let went = draw_ring(&mut engine, 200.0, 200.0, 8.0, 8);
    let stroke = only_stroke(&engine);
    let [x0, y0, x1, y1] = points_bounds(&oracle_line(&went));
    assert!(
        stroke.width >= x1 - x0 - EPS && stroke.height >= y1 - y0 - EPS,
        "drawn 8.00 across; the oracle's line is {:.2} by {:.2}; kept {:.2} by {:.2}",
        x1 - x0,
        y1 - y0,
        stroke.width,
        stroke.height
    );
}
