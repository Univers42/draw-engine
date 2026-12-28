//! Drawing part of something: the first stretch of a path, of a stroke, of a text.
//!
//! What playback paints of an element that is still coming in (`scene/playback.rs`). Pure
//! geometry, so that "half of this outline" is a native test and the painter is left with
//! nothing to decide: it asks for the part, and draws what it is given.
//!
//! **No oracle** — Excalidraw animates nothing. The shape of an entrance is this project's:
//! an outline is traced first, as a hand would draw it, and its fill comes in under the
//! end of that, so a shape is never a block of colour with no edge.
//!
//! A path is cut **by length**, not by how many operations it has: a rectangle's side is
//! one curve and its corner another a tenth as long, and tracing an operation at a time
//! would crawl round the corners and leap down the sides.

use draw_rough::ops::{Op, OpSet, OpSetKind};

/// The part of an entrance spent tracing the outline; the rest lets the fill finish.
pub const OUTLINE_SHARE: f64 = 0.7;
/// Where in an entrance the fill begins to show.
pub const FILL_FROM: f64 = 0.55;
// The fill begins under an outline still being traced. Held at compile time: the other way
// round, a shape would be an edge with nothing in it and then a block appearing at once.
const _: () = assert!(FILL_FROM < OUTLINE_SHARE);
/// The size a popped element starts at, as a fraction of its own.
pub const POP_FROM: f64 = 0.6;

/// How much of the outline is traced at `progress` of an entrance.
pub fn outline_progress(progress: f64) -> f64 {
    (progress / OUTLINE_SHARE).clamp(0.0, 1.0)
}

/// How much of the fill has been laid in at `progress` of an entrance.
///
/// A share of the *work*, not an opacity: a colour is brushed in sweep by sweep
/// ([`brush_sweeps`]) and a hatching drawn stroke by stroke ([`sketch_so_far`]), each at
/// full strength where the marker has been. It used to be the fill's alpha, and a colour
/// that brightens from nothing is a fade — the one thing a hand cannot do.
pub fn fill_progress(progress: f64) -> f64 {
    ((progress - FILL_FROM) / (1.0 - FILL_FROM)).clamp(0.0, 1.0)
}

/// [`fill_progress`] for an element that has a line round it, and the whole of the
/// entrance for one that has none: a wash has no outline to wait for.
pub fn laying_in(progress: f64, has_line: bool) -> f64 {
    if has_line {
        fill_progress(progress)
    } else {
        progress.clamp(0.0, 1.0)
    }
}

/// How many sweeps of the marker lay a colour in.
pub const BRUSH_SWEEPS: usize = 6;
/// The slant of a sweep, in radians: up to the right, the way a right hand colours.
const BRUSH_SLANT: f64 = -0.35;
/// How far a sweep reaches over the one beside it, as a share of its width, so no hairline
/// of paper shows between two.
const BRUSH_OVERLAP: f64 = 0.08;

/// Where the marker has been when `share` (0 to 1) of a colour is laid into a box
/// `width` by `height`: one four-cornered band a sweep, in the box's own coordinates.
///
/// The sweeps are slanted bands stacked across the box, the first going out and the next
/// coming back, as a hand colours without lifting. The painter clips the fill to them; the
/// bands reach past the box, and the fill's own shape cuts them to it. Nothing at 0, and
/// at 1 the whole box is under them.
pub fn brush_sweeps(width: f64, height: f64, share: f64) -> Vec<[[f64; 2]; 4]> {
    let share = share.clamp(0.0, 1.0);
    if !(width > 0.0 && height > 0.0 && share > 0.0) {
        return Vec::new();
    }
    let (sin, cos) = BRUSH_SLANT.sin_cos();
    let (cx, cy) = (width / 2.0, height / 2.0);
    // The box's reach along a sweep and across it, from its middle.
    let along = (cx * cos).abs() + (cy * sin).abs();
    let across = (cx * sin).abs() + (cy * cos).abs();
    #[allow(clippy::cast_precision_loss)]
    let sweeps = BRUSH_SWEEPS as f64;
    let band = 2.0 * across / sweeps;
    let done = share * sweeps;
    (0..BRUSH_SWEEPS)
        .filter_map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let k_f = k as f64;
            let part = (done - k_f).clamp(0.0, 1.0);
            if part <= 0.0 {
                return None;
            }
            let v0 = -across + k_f * band - band * BRUSH_OVERLAP;
            let v1 = -across + (k_f + 1.0) * band + band * BRUSH_OVERLAP;
            let reach = 2.0 * along * part;
            let (u0, u1) = if k % 2 == 0 {
                (-along, -along + reach)
            } else {
                (along - reach, along)
            };
            let at = |u: f64, v: f64| [cx + u * cos - v * sin, cy + u * sin + v * cos];
            Some([at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)])
        })
        .collect()
}

/// Fast, then settling: the curve every entrance that is not a tracing follows.
pub fn ease_out(progress: f64) -> f64 {
    let left = 1.0 - progress.clamp(0.0, 1.0);
    1.0 - left * left * left
}

/// The scale a popped element is drawn at, about its centre.
pub fn pop_scale(progress: f64) -> f64 {
    POP_FROM + (1.0 - POP_FROM) * ease_out(progress)
}

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn end_of(op: &Op) -> [f64; 2] {
    match *op {
        Op::Move(at) | Op::LineTo(at) => at,
        Op::BCurveTo([_, _, _, _, x, y]) => [x, y],
    }
}

/// How long `op` is, drawn from `from`. A curve's is the mean of its chord and its control
/// polygon, which brackets the true length from below and above and is exact for a line.
fn length_of(from: [f64; 2], op: &Op) -> f64 {
    match *op {
        Op::Move(_) => 0.0,
        Op::LineTo(to) => distance(from, to),
        Op::BCurveTo([x1, y1, x2, y2, x, y]) => {
            let (c1, c2, to) = ([x1, y1], [x2, y2], [x, y]);
            let polygon = distance(from, c1) + distance(c1, c2) + distance(c2, to);
            (distance(from, to) + polygon) / 2.0
        }
    }
}

/// `op`, drawn from `from`, cut at `t` of the way along it (de Casteljau for a curve).
fn cut(from: [f64; 2], op: &Op, t: f64) -> Op {
    match *op {
        Op::Move(at) => Op::Move(at),
        Op::LineTo(to) => Op::LineTo(lerp(from, to, t)),
        Op::BCurveTo([x1, y1, x2, y2, x, y]) => {
            let (c1, c2, to) = ([x1, y1], [x2, y2], [x, y]);
            let a = lerp(from, c1, t);
            let b = lerp(c1, c2, t);
            let c = lerp(c2, to, t);
            let ab = lerp(a, b, t);
            let bc = lerp(b, c, t);
            let end = lerp(ab, bc, t);
            Op::BCurveTo([a[0], a[1], ab[0], ab[1], end[0], end[1]])
        }
    }
}

fn total_length(ops: &[Op]) -> f64 {
    let mut at = [0.0, 0.0];
    ops.iter()
        .map(|op| {
            let length = length_of(at, op);
            at = end_of(op);
            length
        })
        .sum()
}

/// The first `budget` units of `ops` by length, the operation it ends inside cut where it
/// ends. Returns what is left of the budget — positive when all of `ops` fitted.
fn take(ops: &[Op], mut budget: f64, into: &mut Vec<Op>) -> f64 {
    let mut at = [0.0, 0.0];
    for op in ops {
        let length = length_of(at, op);
        if length <= budget {
            into.push(*op);
            budget -= length;
        } else {
            if budget > 0.0 {
                into.push(cut(at, op, budget / length));
            }
            return 0.0;
        }
        at = end_of(op);
    }
    budget
}

/// The first `share` (0 to 1) of `ops`, by length. Nothing at 0, and `ops` itself at 1.
pub fn partial_ops(ops: &[Op], share: f64) -> Vec<Op> {
    if share >= 1.0 {
        return ops.to_vec();
    }
    let mut traced = Vec::new();
    if share > 0.0 {
        take(ops, total_length(ops) * share, &mut traced);
    }
    // A path that ends on a move draws nothing with it.
    while matches!(traced.last(), Some(Op::Move(_))) {
        traced.pop();
    }
    traced
}

/// The outline of a drawable — its [`OpSetKind::Path`] sets, the ones that are stroked —
/// traced to `share` as one line: the first set whole before the second begins. rough
/// strokes a shape twice, and this is what makes the second pass follow the first, as a
/// hand going over its own line does. The fills are not here: a hatching has its own
/// tracing ([`sketch_so_far`]) and a colour is brushed in ([`brush_sweeps`]).
pub fn partial_outline(sets: &[OpSet], share: f64) -> Vec<OpSet> {
    traced_sets(sets, OpSetKind::Path, share)
}

/// A drawable's hatching — its [`OpSetKind::FillSketch`] sets, every pattern fill — drawn
/// to `share`, stroke by stroke in the order rough laid them.
pub fn sketch_so_far(sets: &[OpSet], share: f64) -> Vec<OpSet> {
    traced_sets(sets, OpSetKind::FillSketch, share)
}

/// The box round every point of a drawable's solid fills ([`OpSetKind::FillPath`]), as
/// `(x, y, width, height)` in its own coordinates: what the marker has to cover.
pub fn fill_box(sets: &[OpSet]) -> Option<(f64, f64, f64, f64)> {
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    for op in sets
        .iter()
        .filter(|set| set.kind == OpSetKind::FillPath)
        .flat_map(|set| set.ops.iter())
    {
        for &[x, y] in op.data().as_chunks::<2>().0 {
            bounds = Some(match bounds {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    bounds.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
}

fn traced_sets(sets: &[OpSet], kind: OpSetKind, share: f64) -> Vec<OpSet> {
    let outline: Vec<&OpSet> = sets.iter().filter(|set| set.kind == kind).collect();
    if share >= 1.0 {
        return outline.into_iter().cloned().collect();
    }
    let total: f64 = outline.iter().map(|set| total_length(&set.ops)).sum();
    let mut budget = total * share.max(0.0);
    let mut traced = Vec::new();
    for set in outline {
        if budget <= 0.0 {
            break;
        }
        let mut ops = Vec::new();
        budget = take(&set.ops, budget, &mut ops);
        while matches!(ops.last(), Some(Op::Move(_))) {
            ops.pop();
        }
        if !ops.is_empty() {
            traced.push(OpSet { kind, ops });
        }
    }
    traced
}

/// The first `share` of a freehand stroke's samples, by length along it, ending on a
/// point between two samples so the nib moves smoothly rather than sample to sample.
/// Fewer than two points means there is nothing to draw yet.
pub fn partial_points(points: &[[f64; 2]], share: f64) -> Vec<[f64; 2]> {
    if share >= 1.0 || points.len() < 2 {
        return points.to_vec();
    }
    if share <= 0.0 {
        return Vec::new();
    }
    let total: f64 = points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum();
    let mut budget = total * share;
    let mut traced = vec![points[0]];
    for pair in points.windows(2) {
        let length = distance(pair[0], pair[1]);
        if length <= budget {
            traced.push(pair[1]);
            budget -= length;
        } else {
            if budget > 0.0 {
                traced.push(lerp(pair[0], pair[1], budget / length));
            }
            break;
        }
    }
    if traced.len() < 2 {
        return Vec::new();
    }
    traced
}

/// The first `share` of `text`'s characters, as a prefix of it: letter by letter, a line
/// break costing nothing. Never cut inside a character.
pub fn partial_text(text: &str, share: f64) -> &str {
    if share >= 1.0 {
        return text;
    }
    let letters = text.chars().filter(|c| *c != '\n').count();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let shown = (letters as f64 * share.max(0.0)).ceil() as usize;
    let mut seen = 0;
    for (index, character) in text.char_indices() {
        // Checked before a line break is passed over, so a text cut at the end of a line
        // ends on its last letter and not on the break after it.
        if seen == shown {
            return &text[..index];
        }
        if character != '\n' {
            seen += 1;
        }
    }
    text
}
