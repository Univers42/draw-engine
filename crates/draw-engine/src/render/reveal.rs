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

use crate::scene::motion::{element_matrix, mul, Moved, STILL};
use crate::scene::playback::{EnterKind, Reveal};
use crate::scene::DrawElement;
use crate::text::layout::unit_of;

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
    passes(
        width,
        height,
        share,
        BRUSH_SWEEPS,
        BRUSH_SLANT,
        BRUSH_OVERLAP,
    )
}

/// How many passes of the scribble uncover a thing that is scratched out.
pub const SCRATCH_PASSES: usize = 9;
/// The slant of a pass, in radians: steeper than the marker's, a hand scratching quickly.
const SCRATCH_SLANT: f64 = -0.6;
/// How far a pass reaches over the one beside it, as a share of its width.
const SCRATCH_OVERLAP: f64 = 0.1;

/// What a scribble has uncovered of a box `width` by `height` at `progress` (0 to 1) of
/// a scratch entrance: one four-cornered mark a pass, in the box's own coordinates.
///
/// [`SCRATCH_PASSES`] slanted passes side by side across the box, the first going out and
/// the next coming back, each as wide as its share of the box and a little over; the pass
/// under way reaches as far as it has got. The painter clips the **whole thing** to them —
/// line, colour and label, all of it there from the first moment and covered — so what a
/// pass has crossed is at full strength and the rest is paper. Nothing at 0, and at 1 the
/// whole box is under them.
pub fn scratch_marks(width: f64, height: f64, progress: f64) -> Vec<[[f64; 2]; 4]> {
    passes(
        width,
        height,
        progress,
        SCRATCH_PASSES,
        SCRATCH_SLANT,
        SCRATCH_OVERLAP,
    )
}

/// How far past its box a scratched thing is uncovered, in drawing units: a line is half
/// its width outside the box of its points, and a sketched one strays a little further.
pub const SCRATCH_MARGIN_UNITS: f64 = 6.0;

/// The box each thing being scratched out is uncovered over, in the world, by id: what
/// [`scratch_marks`] are laid across. Empty when `reveal` holds no scratch.
///
/// **A group is uncovered as one**: every member, and the label of each, is given the box
/// round all of them as they stand, so one scribble crosses the whole drawing — not nine
/// small ones each crossing a stroke of it. A group is the run of a scene's children that
/// share their outermost group, the run an entrance is (`scene/playback.rs` ›
/// `scene_cues`). The box is the one at rest, turned or not, and a little over
/// ([`SCRATCH_MARGIN_UNITS`] times the largest member's unit, and its widest line), so
/// the last pass leaves nothing of an edge still covered.
pub fn scratch_boxes<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    reveal: &std::collections::HashMap<String, Reveal>,
) -> std::collections::HashMap<String, crate::camera::WorldBounds> {
    use std::collections::HashMap;
    let mut boxes = HashMap::new();
    if !reveal.values().any(|at| at.kind == EnterKind::Scratch) {
        return boxes;
    }
    let scratched = |element: &DrawElement| {
        reveal
            .get(&element.id)
            .is_some_and(|at| at.kind == EnterKind::Scratch)
    };
    // Each scene's children in array order, and the labels by the shape they are on.
    let mut scenes: Vec<Vec<&DrawElement>> = Vec::new();
    let mut scene_of: HashMap<&str, usize> = HashMap::new();
    let mut labels: HashMap<&str, Vec<&DrawElement>> = HashMap::new();
    for element in ordered.filter(|element| !element.is_deleted) {
        let Some(frame) = element.frame_id.as_deref() else {
            continue;
        };
        if let Some(shape) = element.container_id.as_deref() {
            labels.entry(shape).or_default().push(element);
            continue;
        }
        let index = *scene_of.entry(frame).or_insert_with(|| {
            scenes.push(Vec::new());
            scenes.len() - 1
        });
        scenes[index].push(element);
    }
    for own in &scenes {
        let mut at = 0;
        while at < own.len() {
            let end = crate::scene::playback::unit_end(own, at);
            let unit = &own[at..end];
            at = end;
            let all: Vec<&DrawElement> = unit
                .iter()
                .copied()
                .chain(
                    unit.iter()
                        .filter_map(|member| labels.get(member.id.as_str()))
                        .flatten()
                        .copied(),
                )
                .collect();
            if !all.iter().any(|member| scratched(member)) {
                continue;
            }
            let mut bounds: Option<crate::camera::WorldBounds> = None;
            let mut margin = 0.0_f64;
            for member in &all {
                let b = crate::scene::element_rotated_bounds(member);
                bounds = Some(bounds.map_or(b, |a| crate::camera::WorldBounds {
                    min_x: a.min_x.min(b.min_x),
                    min_y: a.min_y.min(b.min_y),
                    max_x: a.max_x.max(b.max_x),
                    max_y: a.max_y.max(b.max_y),
                }));
                margin = margin.max(SCRATCH_MARGIN_UNITS * unit_of(member) + member.stroke_width);
            }
            let Some(bounds) = bounds else {
                continue;
            };
            let padded = crate::camera::WorldBounds {
                min_x: bounds.min_x - margin,
                min_y: bounds.min_y - margin,
                max_x: bounds.max_x + margin,
                max_y: bounds.max_y + margin,
            };
            for member in all {
                boxes.insert(member.id.clone(), padded);
            }
        }
    }
    boxes
}

/// `count` slanted bands side by side across a box `width` by `height`, the first `share`
/// (0 to 1) of them gone over: the first going out and the next coming back, the one
/// under way as far as it has got. One four-cornered band each, in the box's own
/// coordinates. What a marker's sweeps and a scribble's passes both are.
fn passes(
    width: f64,
    height: f64,
    share: f64,
    count: usize,
    slant: f64,
    overlap: f64,
) -> Vec<[[f64; 2]; 4]> {
    let share = share.clamp(0.0, 1.0);
    if !(width > 0.0 && height > 0.0 && share > 0.0) {
        return Vec::new();
    }
    let (sin, cos) = slant.sin_cos();
    let (cx, cy) = (width / 2.0, height / 2.0);
    // The box's reach along a sweep and across it, from its middle.
    let along = (cx * cos).abs() + (cy * sin).abs();
    let across = (cx * sin).abs() + (cy * cos).abs();
    #[allow(clippy::cast_precision_loss)]
    let sweeps = count as f64;
    let band = 2.0 * across / sweeps;
    let done = share * sweeps;
    (0..count)
        .filter_map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let k_f = k as f64;
            let part = (done - k_f).clamp(0.0, 1.0);
            if part <= 0.0 {
                return None;
            }
            let v0 = -across + k_f * band - band * overlap;
            let v1 = -across + (k_f + 1.0) * band + band * overlap;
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

// The four entrances that **move** a thing into its place: it is whole and opaque, as a
// faded or popped thing is, and it travels. Every length is in drawing units and is
// multiplied by the element's `unit_of`, as every other length is.

/// How far below its own height a built thing starts, in units: clear of where it will
/// stand, so the first thing seen of it is its top edge coming up.
pub const BUILD_RISE_UNITS: f64 = 24.0;
/// The share of a build that also brings the thing from clear to opaque, so that it does
/// not show under the ground it rises through.
pub const BUILD_CLEAR_SHARE: f64 = 0.25;
/// How far above its place a dropped thing starts, in units.
pub const DROP_UNITS: f64 = 260.0;
/// The share of a drop spent falling; the rest is the bounce.
pub const DROP_LANDS_AT: f64 = 0.6;
/// How high the one bounce goes, as a share of the fall.
pub const DROP_BOUNCE: f64 = 0.12;
/// How far to the left of its place a slid thing starts, in units.
pub const SLIDE_UNITS: f64 = 320.0;
/// How far past its size a grown thing goes before it settles.
pub const GROW_OVERSHOOT: f64 = 0.06;
/// Where in a grow it is at its largest.
pub const GROW_PEAK_AT: f64 = 0.7;

/// How much of its fall a dropped thing has made at `progress`: 0 where it starts, 1 in
/// its place. It falls as a thing falls, quicker all the way down, lands at
/// [`DROP_LANDS_AT`], and bounces once — up by [`DROP_BOUNCE`] of the fall and back.
pub fn drop_fall(progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    if progress < DROP_LANDS_AT {
        let fallen = progress / DROP_LANDS_AT;
        fallen * fallen
    } else {
        let bounce = (progress - DROP_LANDS_AT) / (1.0 - DROP_LANDS_AT);
        1.0 - DROP_BOUNCE * 4.0 * bounce * (1.0 - bounce)
    }
}

/// The size a grown thing is drawn at, about its base: from nothing up to
/// [`GROW_OVERSHOOT`] past its own at [`GROW_PEAK_AT`], then back to exactly its own.
pub fn grow_scale(progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    let peak = 1.0 + GROW_OVERSHOOT;
    if progress < GROW_PEAK_AT {
        peak * ease_out(progress / GROW_PEAK_AT)
    } else {
        let settled = (progress - GROW_PEAK_AT) / (1.0 - GROW_PEAK_AT);
        peak - GROW_OVERSHOOT * settled * settled * (3.0 - 2.0 * settled)
    }
}

/// Where a thing that moves into its place is at a moment of its entrance: how far from
/// its place, in the world; the size it is drawn at, about the middle of its bottom edge;
/// and the factor its own opacity is multiplied by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    pub alpha: f64,
}

impl Arrival {
    /// Arrived: exactly in its place, at its size, at its own opacity.
    pub const IN_PLACE: Self = Self {
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        alpha: 1.0,
    };
}

/// Where a thing `height` tall that enters by `kind` is at `progress`, `unit` being what a
/// length in drawing units is multiplied by for it.
///
/// - **Build**: below its place by its own height and [`BUILD_RISE_UNITS`], rising and
///   easing out; clear at first and opaque by [`BUILD_CLEAR_SHARE`].
/// - **Drop**: above its place by [`DROP_UNITS`], falling as [`drop_fall`] says.
/// - **Slide**: to the left of its place by [`SLIDE_UNITS`], easing out.
/// - **Grow**: in its place, at [`grow_scale`] of its size about its base.
///
/// [`Arrival::IN_PLACE`] at 1 for every kind, and at any moment for the kinds that do not
/// move a thing: a tracing, a fade and a pop are the painter's own (`entrance_look`), and
/// a scratched thing stands where it rests under its cover ([`scratch_marks`]).
pub fn arrival(kind: EnterKind, progress: f64, height: f64, unit: f64) -> Arrival {
    let progress = progress.clamp(0.0, 1.0);
    let left = 1.0 - ease_out(progress);
    match kind {
        EnterKind::Build => Arrival {
            dy: (height.abs() + BUILD_RISE_UNITS * unit) * left,
            alpha: (progress / BUILD_CLEAR_SHARE).min(1.0),
            ..Arrival::IN_PLACE
        },
        EnterKind::Drop => Arrival {
            dy: -DROP_UNITS * unit * (1.0 - drop_fall(progress)),
            ..Arrival::IN_PLACE
        },
        EnterKind::Slide => Arrival {
            dx: -SLIDE_UNITS * unit * left,
            ..Arrival::IN_PLACE
        },
        EnterKind::Grow => Arrival {
            scale: grow_scale(progress),
            ..Arrival::IN_PLACE
        },
        EnterKind::Draw
        | EnterKind::Fade
        | EnterKind::Pop
        | EnterKind::Scratch
        | EnterKind::None => Arrival::IN_PLACE,
    }
}

/// [`arrival`] for `element`, worked out: the matrix that goes **in front of** its own
/// transform, in world space, and the factor for its opacity. The identity and 1 once it
/// has arrived.
///
/// **"Its box" is the box as it stands, turned or not, for all of it.** Its height is that
/// box's, so a built thing starts wholly below its place; and its base is the middle of
/// that box's bottom edge, so a grown thing comes up from the ground under it whichever
/// way it is turned. Read off its own upright instead, the base of a thing on its side is
/// the middle of its left edge and of one on its head the middle of its top — it grew
/// sideways, or downwards from the ceiling. An entrance is about the page, not about the
/// thing: a motion's pivot is the other way about, and is the thing's own (`Body::base`).
///
/// A label is on its shape and has the shape's cue (`scene/playback.rs`): ask for the
/// **shape's** arrival and move the label by it, or the words rise by their own height
/// while the stone rises by its own.
pub fn arriving(element: &DrawElement, kind: EnterKind, progress: f64) -> ([f64; 6], f64) {
    let stands = crate::scene::element_rotated_bounds(element);
    let at = arrival(
        kind,
        progress,
        stands.max_y - stands.min_y,
        unit_of(element),
    );
    let (bx, by) = ((stands.min_x + stands.max_x) / 2.0, stands.max_y);
    // Scaled about its base, then carried to where it is.
    let about_base = [
        at.scale,
        0.0,
        0.0,
        at.scale,
        bx * (1.0 - at.scale),
        by * (1.0 - at.scale),
    ];
    (
        mul([1.0, 0.0, 0.0, 1.0, at.dx, at.dy], about_base),
        at.alpha,
    )
}

/// Whether an entrance of `kind` **moves** a thing into its place — built, dropped, slid
/// or grown — rather than tracing, fading or popping it where it stands. What travels can
/// be anywhere on its way, so it is what the painter asks [`placed`] about and what its
/// scene cuts off at the edge (`engine/frame.rs`).
pub fn travels(kind: EnterKind) -> bool {
    matches!(
        kind,
        EnterKind::Build | EnterKind::Drop | EnterKind::Slide | EnterKind::Grow
    )
}

/// Where the painter puts an element that the show has moved from where it rests: by its
/// motion (`scene/motion.rs`), by an entrance that travels, or by both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// What the show does to it, in world space: its motion in front of its entrance.
    /// Whatever is cut round the element in the world — the gap in an arrow under its
    /// label — is moved by this, so the gap stays under the words.
    pub lead: [f64; 6],
    /// From the element's own coordinates to the world: `lead` in front of its own
    /// transform **at rest**. What the painter sets in place of the element's own matrix.
    pub matrix: [f64; 6],
    /// The factor its own opacity is multiplied by.
    pub alpha: f64,
}

/// [`Placed`] for `element` at a moment of the show, or `None` when the show leaves it
/// where it rests — nearly every element of every frame, which the painter then draws
/// exactly as it always has.
///
/// `reveal` is how far in it is, when it is still coming in, and `moved` what its motion
/// is doing to it, when it has one. `shape` is the shape `element` is the label of: a
/// label has its piece's cue and travels as far as its piece does, not as far as its own
/// height would take it ([`arriving`]).
///
/// The matrix is always of the element at rest. A line whose points a motion has displaced
/// is drawn from those points under this very matrix — worked out from the displaced copy
/// instead, a turned line would turn about a middle that moves with its own wave.
pub fn placed(
    element: &DrawElement,
    shape: Option<&DrawElement>,
    reveal: Option<Reveal>,
    moved: Option<&Moved>,
) -> Option<Placed> {
    let travelling = reveal.filter(|reveal| travels(reveal.kind));
    if travelling.is_none() && moved.is_none() {
        return None;
    }
    let (way, alpha) = travelling.map_or((STILL, 1.0), |reveal| {
        arriving(shape.unwrap_or(element), reveal.kind, reveal.progress)
    });
    let lead = moved.map_or(way, |moved| mul(moved.matrix, way));
    Some(Placed {
        lead,
        matrix: mul(lead, element_matrix(element)),
        alpha,
    })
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
