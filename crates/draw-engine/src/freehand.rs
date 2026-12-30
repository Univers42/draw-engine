//! Turning a stream of pointer samples into a stroke someone would call a line.
//!
//! The raw stream is not one. A pointer reports where it was, at whatever rate the
//! platform feels like, including every tremor of the hand holding it — so a stroke drawn
//! straight from the samples is a polyline of hard corners that shakes, and that is what
//! this engine drew before. Excalidraw does not draw the samples either; it runs them
//! through `perfect-freehand`, and the three things that library does are the three
//! things below.
//!
//! 1. **Streamline** — each sample is pulled toward the one before it, which is a
//!    one-pole low-pass filter on the input. This is what removes the tremble, and it is
//!    the single biggest difference between a drawn line and a recorded one.
//! 2. **Thinning** — the faster the pointer is moving, the thinner the line, because that
//!    is what a real nib does under a hand that is moving fast. A constant width reads as
//!    a cable rather than a stroke.
//! 3. **An outline, not a path** — a variable width cannot be stroked, only filled, so
//!    the stroke becomes a closed polygon: down one side and back up the other.
//!
//! All pure functions over slices, so they are tested on the host. The painter is
//! `wasm/paint.rs` and needs a canvas, which is why none of this lives there.

use std::f64::consts::PI;

/// How much a stroke drawn with a **mouse** is smoothed, 0 to 1, until she says otherwise:
/// Excalidraw's `DEFAULT_STROKE_STREAMLINE` (`packages/common/src/constants.ts@1118751f:618`).
/// Higher steadies the hand more and lags more. What it comes to is [`pull_for`].
pub const STREAMLINE: f64 = 0.5;

/// The same for a **pen or a finger**, which shake less than a mouse jumps:
/// `DEFAULT_STROKE_STREAMLINE_PRECISE` (`constants.ts@1118751f:619`), chosen by the
/// pointer's kind at the press (`App.tsx@1118751f:9929-9932`).
pub const STREAMLINE_PRECISE: f64 = 0.2;

/// How far each new point goes toward the pointer from the point before it, for a
/// smoothing from 0 to 1: `t = 0.15 + (1 - streamline) * 0.85`, as perfect-freehand 1.2.0
/// (`getStrokePoints`) reads the same setting. The whole way at 0, where the stored
/// points are the pointer's; 0.575 for a mouse and 0.83 for a pen.
///
/// The setting used to be taken as the share itself, half way at 0.5, which kept a ring
/// of eight samples at 0.68 of its size where the oracle's line keeps it at 0.76
/// (`ci_freehand_small_loop.rs`).
pub fn pull_for(smoothing: f64) -> f64 {
    0.15 + (1.0 - smoothing.clamp(0.0, 1.0)) * 0.85
}

/// How much speed is allowed to take off the width, 0 to 1.
///
/// At 0.6 a fast stroke is 40% of the width of a slow one — clearly tapered, without the
/// thin parts breaking up.
pub const THINNING: f64 = 0.6;

/// The speed, in world units per sample, at which thinning is fully applied.
///
/// Per sample rather than per second on purpose: the engine is handed samples, not
/// timestamps, and a rate that varied with the platform's event frequency would make the
/// same gesture draw differently on two machines.
const FULL_SPEED: f64 = 14.0;

/// Pulls a raw sample toward the previous smoothed one.
///
/// The whole of the tremble fix. `strength` 0 returns the sample untouched.
pub fn streamline(previous: [f64; 2], raw: [f64; 2], strength: f64) -> [f64; 2] {
    let keep = 1.0 - strength.clamp(0.0, 1.0);
    [
        previous[0] + (raw[0] - previous[0]) * keep,
        previous[1] + (raw[1] - previous[1]) * keep,
    ]
}

/// The half-width of the stroke at a point, given how fast the pointer was moving.
///
/// Clamped to a quarter of the nominal radius at the fast end. Letting it reach zero
/// makes a quick flick vanish mid-stroke, which reads as a dropped input rather than as
/// a taper.
pub fn radius_at(size: f64, speed: f64, thinning: f64) -> f64 {
    let nominal = size / 2.0;
    let fast = (speed / FULL_SPEED).clamp(0.0, 1.0);
    let scale = 1.0 - thinning.clamp(0.0, 1.0) * fast;
    nominal * scale.max(0.25)
}

/// The half-width of the stroke at a sample the pen **pressed** on, from 0 (it barely
/// touched) to 1 (as hard as it goes): what a stroke that carries its own width
/// (`DrawElement::pressures`) is as wide as, in place of [`radius_at`].
///
/// The same law, with the pen's pressure where the hand's speed was: pressing as hard as
/// it goes is moving as slowly as it goes, and gives the whole of the nominal width;
/// pressing on nothing is the fastest flick. So every width a hand's speed can give, a
/// pressure can say, and a stroke whose pressures are all 1 is exactly `size` wide.
///
/// The oracle's is `size * easing(0.5 - thinning * (0.5 - pressure))` with
/// `size = 4.25 * strokeWidth`, `thinning = 0.6` and a sine easing (perfect-freehand
/// 1.2.0 › `getStrokeRadius`, called from `packages/element/src/shape.ts@1118751f:1224-1245`):
/// the same straight line through the pressure, scaled and eased. Neither the 4.25 nor
/// the easing is here because this engine's line never had them — its width is
/// `strokeWidth` at most, by [`radius_at`], and one law has to serve both kinds of stroke.
///
/// A pressure that is not a number is read as the middle, as the oracle reads one
/// (`packages/excalidraw/data/restore.ts@1118751f:209-212`).
pub fn radius_for_pressure(size: f64, pressure: f64, thinning: f64) -> f64 {
    let nominal = size / 2.0;
    let light = 1.0 - clean_pressure(pressure);
    let scale = 1.0 - thinning.clamp(0.0, 1.0) * light;
    nominal * scale.max(0.25)
}

/// The pressure at which a stroke of `size` is `radius` to a side: [`radius_for_pressure`]
/// the other way round, for whatever has measured a width and has to write it down — a
/// line traced from a picture, a path brought in with a width of its own. From 0 to 1: a
/// width the law cannot give is the nearest it can (no thinner than its lightest touch,
/// no wider than `size`).
pub fn pressure_for_radius(size: f64, radius: f64, thinning: f64) -> f64 {
    let nominal = size / 2.0;
    let thinning = thinning.clamp(0.0, 1.0);
    if nominal.is_nan() || nominal <= 0.0 || !radius.is_finite() || thinning <= 0.0 {
        return 1.0;
    }
    (1.0 - (1.0 - radius / nominal) / thinning).clamp(0.0, 1.0)
}

/// A stored pressure as it is read: from 0 to 1, and the middle for one that is no number.
pub fn clean_pressure(pressure: f64) -> f64 {
    if pressure.is_finite() {
        pressure.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// How hard the pen pressed at each sample of a stroke, when the stroke has that stored
/// (`DrawElement::pressures`): one for each of its points, and one for each sample past a
/// cut end ([`Beyond`]). All empty — [`Pressed::NONE`] — for a stroke whose width is
/// worked out from the speed of the hand, which is every stroke a mouse draws.
///
/// Read only when there is one for **every** point: a list of any other length says
/// nothing about which sample each is for, and the stroke is then one whose width is
/// worked out, as if it had none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pressed<'a> {
    pub own: &'a [f64],
    pub before: &'a [f64],
    pub after: &'a [f64],
}

impl Pressed<'_> {
    /// No pressure stored: the width is the speed's.
    pub const NONE: Pressed<'static> = Pressed {
        own: &[],
        before: &[],
        after: &[],
    };

    pub fn is_none(&self) -> bool {
        self.own.is_empty()
    }
}

/// Whether a stroke is one width from end to end, or as wide as the hand made it:
/// Excalidraw's `StrokeVariability` (`packages/element/src/types.ts@1118751f:423`), and its
/// two words in a document (`DrawElement::stroke_options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variability {
    /// Exactly the stroke's width everywhere, with round ends, whatever pressures it holds.
    Constant,
    /// As wide as the pen pressed, or with no pressures as the hand was slow.
    Variable,
}

/// What a stroke's width is read from, sample by sample ([`Ink::law`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law<'a> {
    /// The speed of the hand ([`radius_at`]), drawn to a point at its ends.
    Speed,
    /// How hard the pen pressed, one pressure for each sample ([`radius_for_pressure`]).
    Pressed(&'a [f64]),
    /// Nothing: one width, as if every sample were pressed as hard as it goes.
    Even,
}

/// What a stroke's ink is made from: its samples, the samples it had past its cut ends,
/// how hard the pen pressed at each, and whether any of that is read at all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ink<'a> {
    pub points: &'a [[f64; 2]],
    pub beyond: Beyond<'a>,
    pub pressed: Pressed<'a>,
    /// `None` for a stroke that does not say: every one drawn before 2026-12-30, which is
    /// drawn exactly as it was.
    pub variability: Option<Variability>,
}

impl<'a> Ink<'a> {
    /// A stroke as it was drawn with a mouse: its samples and nothing else.
    pub fn of(points: &'a [[f64; 2]]) -> Self {
        Ink {
            points,
            beyond: Beyond::NONE,
            pressed: Pressed::NONE,
            variability: None,
        }
    }

    /// The pressures its width is read from: one for each point, or `None` for a stroke
    /// whose width is worked out from the speed of the hand.
    pub fn pressures(&self) -> Option<&'a [f64]> {
        (self.points.len() >= 2 && self.pressed.own.len() == self.points.len())
            .then_some(self.pressed.own)
    }

    /// What its width is read from.
    pub fn law(&self) -> Law<'a> {
        if self.variability == Some(Variability::Constant) {
            Law::Even
        } else {
            self.pressures().map_or(Law::Speed, Law::Pressed)
        }
    }

    /// Whether it is painted as **what a round pen leaves** (`render/sweep.rs`): a stroke
    /// that says how it is drawn, and whose width is not worked out from the hand's speed.
    /// Every other one is painted from the outline below, as it always was.
    pub fn is_swept(&self) -> bool {
        self.variability.is_some() && self.law() != Law::Speed
    }

    /// The middle of the **dot** this is, for a line `size` wide: a stroke that never went
    /// further than a tenth of its own width ([`DOT_TRAVEL`]) is the mark of a pen put down
    /// and lifted, round and as wide as the pen, whatever its width is read from. The
    /// oracle's is what its two round ends leave of a stroke with no length.
    ///
    /// Not for a stroke that does not say how it is drawn, which paints what it always has
    /// (a press that never moved was thrown away, so such a stroke is a click that shook,
    /// and showed as nothing); nor for a piece cut from a longer one, whose ends are the
    /// cut's.
    pub fn dot(&self, size: f64) -> Option<[f64; 2]> {
        if self.variability.is_none() || !self.beyond.is_none() || self.points.is_empty() {
            return None;
        }
        let [min_x, min_y, max_x, max_y] = points_bounds(self.points);
        ((max_x - min_x).hypot(max_y - min_y) < size * DOT_TRAVEL)
            .then_some([(min_x + max_x) / 2.0, (min_y + max_y) / 2.0])
    }
}

/// The furthest from its sample a corner's outline goes, in half-widths of the line: a
/// spike sharper than sixty degrees is cut short.
pub const FURTHEST_CORNER: f64 = 2.0;

/// How far a stroke may go, as a share of its width, and still be a dot ([`Ink::dot`]).
pub const DOT_TRAVEL: f64 = 0.1;

/// How far apart a tap's two points are, in the units of the stroke at 100%: the oracle's
/// ("Allows dots to avoid being flagged as infinitely small", `App.tsx@1118751f:11681-11685`).
pub const TAP_STEP: f64 = 0.0001;

/// The two sides of a stroke: for each sample that has a direction, a point a radius to
/// its left and one a radius to its right, and which sample that was.
///
/// As wide at each sample as the pen pressed there (`pressures`, one for each point), or
/// with none as the hand was slow ([`radius_at`]).
///
/// A sample with no direction — its two neighbours on one spot — has no sides and is left
/// out, which is why the samples are told: what is known of a sample ([`corners`]) has to
/// find its two points again.
///
/// `joined` is a loop that begins and ends **on a corner**: its first sample and its last
/// are one place, and each takes its direction from the samples either side of the join,
/// as any other corner takes its from its neighbours. So the two ends of the outline are
/// the same two points, and the line goes round the corner it began at as it goes round
/// the others. Left to end as an open line ends, the two ends are cut square across two
/// different runs and the outside of that corner is missing: a notch.
fn sides(
    points: &[[f64; 2]],
    size: f64,
    thinning: f64,
    joined: bool,
    pressures: Option<&[f64]>,
    turns: &[bool],
) -> (Vec<[f64; 2]>, Vec<[f64; 2]>, Vec<usize>) {
    let mut left: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    let mut right: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    let mut samples: Vec<usize> = Vec::with_capacity(points.len());
    let last = points.len() - 1;

    for (i, &[x, y]) in points.iter().enumerate() {
        // The direction through this point, taken from its neighbours so a corner gets
        // the average of the two segments meeting there rather than one of them.
        let previous = if joined && i == 0 {
            points[last - 1]
        } else {
            points[i.saturating_sub(1)]
        };
        let next = if joined && i == last {
            points[1]
        } else {
            points[(i + 1).min(last)]
        };
        let (dx, dy) = (next[0] - previous[0], next[1] - previous[1]);
        let length = dx.hypot(dy);
        if length < f64::EPSILON {
            continue;
        }
        // Speed is measured over the step actually taken, not over the two-sample span
        // used for direction, or every point would report the average of its neighbours.
        let radius = match pressures {
            Some(pressures) => radius_for_pressure(size, pressures[i], thinning),
            None => {
                let speed = (x - previous[0]).hypot(y - previous[1]);
                radius_at(size, speed, thinning)
            }
        };
        // A line that carries its own width is as wide going into a corner as along its
        // runs: its two sides meet half way between the runs, whichever is the longer, and
        // further out than the line is wide, by as much as the corner is sharp. (One whose
        // width is worked out keeps the outline it always had.)
        let mut along = (dx / length, dy / length);
        let radius = if pressures.is_some() && turns.get(i) == Some(&true) {
            let step = |a: [f64; 2], b: [f64; 2]| {
                let (x, y) = (b[0] - a[0], b[1] - a[1]);
                let long = x.hypot(y).max(f64::EPSILON);
                (x / long, y / long)
            };
            let (into, out) = (step(previous, [x, y]), step([x, y], next));
            let half_turn = ((1.0 + into.0 * out.0 + into.1 * out.1) / 2.0)
                .max(0.0)
                .sqrt();
            // A line that turns right back on itself has no way half between: it keeps the
            // one its neighbours give it.
            let (x, y) = (into.0 + out.0, into.1 + out.1);
            let both = x.hypot(y);
            if both > 1e-9 {
                along = (x / both, y / both);
            }
            radius / half_turn.max(1.0 / FURTHEST_CORNER)
        } else {
            radius
        };
        let (nx, ny) = (-along.1 * radius, along.0 * radius);
        left.push([x + nx, y + ny]);
        right.push([x - nx, y - ny]);
        samples.push(i);
    }
    (left, right, samples)
}

/// The outline of a stroke, as one closed polygon.
///
/// Walks the points laying a radius either side of the direction of travel, then returns
/// down the far side. A variable width cannot be stroked — `lineWidth` is one number for
/// the whole path — so the only way to draw it is to fill the region between the two
/// sides.
///
/// Returns an empty vector for fewer than two points: a single sample has no direction,
/// and guessing one puts a dash on the canvas pointing somewhere arbitrary. The painter
/// draws a dot for that case, which is what a single tap means.
pub fn stroke_outline(points: &[[f64; 2]], size: f64, thinning: f64) -> Vec<[f64; 2]> {
    stroke_outline_corners(points, size, thinning).0
}

/// [`stroke_outline`], and which of its points are **corners**: the two points, one on
/// each side of the line, of every sample [`corners`] says the line turns a corner at.
/// The same outline, point for point; the second list is as long as the first.
///
/// Both sides, from the one sample: a corner kept on one side of a line and rounded on
/// the other leaves the line thick on the inside of the turn and thin on the outside.
pub fn stroke_outline_corners(
    points: &[[f64; 2]],
    size: f64,
    thinning: f64,
) -> (Vec<[f64; 2]>, Vec<bool>) {
    if points.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let turns = corners(points);
    // A loop that turns a corner where it joins: only then are its two ends one corner.
    let joined = points.len() >= 4 && points[0] == points[points.len() - 1] && turns[0];
    let (mut left, mut right, samples) = sides(points, size, thinning, joined, None, &[]);
    if left.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut marks: Vec<bool> = samples.iter().map(|&sample| turns[sample]).collect();
    let mut back = marks.clone();
    right.reverse();
    back.reverse();
    left.extend(right);
    marks.extend(back);
    (left, marks)
}

/// The half turn round `centre` that closes a **round end**: from `side`, the point of
/// the outline beside the end's sample, round the far side of the end to the point
/// opposite — the points in between, neither end.
///
/// Which way is the far side needs no telling. The two sides are laid a quarter turn
/// either way from the line's direction ([`sides`]), so from the left of the last sample
/// and from the right of the first, the same quarter turn points out of the stroke.
fn round_cap(centre: [f64; 2], side: [f64; 2]) -> Vec<[f64; 2]> {
    let (vx, vy) = (side[0] - centre[0], side[1] - centre[1]);
    cut_cap(centre, side, [vy, -vx])
}

/// [`stroke_outline_corners`] for a stroke that **carries its own width**: as wide at
/// each sample as the pen pressed there ([`radius_for_pressure`]), and with **round
/// ends** — a half turn round its first sample and one round its last, each as wide as
/// the line is there — where a stroke drawn with a mouse is drawn to a point. So a stroke
/// whose pressures are all one number is a line of one width from end to end: a marker's.
///
/// The oracle's stroke ends the same way: `getStroke` is called with no `start` or `end`
/// (`packages/element/src/shape.ts@1118751f:1236-1244`), and perfect-freehand's ends are
/// then round caps of the radius the line has there.
///
/// What is past a cut end (`ink.beyond`) is as [`stroke_outline_cut`] has it, the cut
/// closed by its own half turn; an end that was never cut gets the round one.
///
/// With no pressure for every point this is [`stroke_outline_cut`], point for point: a
/// stroke that stores none is the stroke it always was.
pub fn stroke_outline_of(ink: Ink<'_>, size: f64, thinning: f64) -> (Vec<[f64; 2]>, Vec<bool>) {
    let Some(pressures) = ink.pressures() else {
        return stroke_outline_cut(ink.points, size, thinning, ink.beyond);
    };
    let points = ink.points;
    if !ink.beyond.is_none() {
        return outline_cut(points, size, thinning, ink.beyond, Some(ink.pressed));
    }
    let turns = corners(points);
    let joined = points.len() >= 4 && points[0] == points[points.len() - 1] && turns[0];
    let (left, right, samples) = sides(points, size, thinning, joined, Some(pressures), &turns);
    let (Some(&first), Some(&last)) = (samples.first(), samples.last()) else {
        return (Vec::new(), Vec::new());
    };
    let end = left.len() - 1;
    let mut outline: Vec<[f64; 2]> = Vec::with_capacity(2 * left.len() + 2 * CUT_CAP_STEPS);
    let mut marks: Vec<bool> = Vec::with_capacity(outline.capacity());
    // Where a side meets a round end is kept, as a corner is ([`meets_round_end`]).
    let all = 0..left.len();
    let kept = |at: usize| turns[samples[at]] || meets_round_end(at, &all, !joined, !joined);
    // Down one side, round the far end, back up the other, round the near end.
    outline.extend(&left);
    marks.extend((0..=end).map(kept));
    if !joined {
        let cap = round_cap(points[last], left[end]);
        marks.extend(cap.iter().map(|_| false));
        outline.extend(cap);
    }
    outline.extend(right.iter().rev());
    marks.extend((0..=end).rev().map(kept));
    if !joined {
        let cap = round_cap(points[first], right[0]);
        marks.extend(cap.iter().map(|_| false));
        outline.extend(cap);
        begin_mid_side(&mut outline, &mut marks, 0, left.len());
    }
    (outline, marks)
}

/// Whether the side point `at`, of the run `side`, is where a side **meets a round end**:
/// the first of the run when its start is round, the last when its finish is. Such a
/// point is marked as a corner is — kept when the outline is simplified for the zoom, and
/// gone straight through rather than rounded off (`render/path_data.rs` ›
/// `simplify_keeping`, `smooth_closed_corners_at`).
///
/// A point that is not a corner is rounded off by as much as its neighbours are far, and
/// once a straight side has been simplified the neighbour of its last point is half the
/// stroke away. The rounding then began there: the line drew in towards its end over all
/// of that run — a sixth of a unit a side on a line 3.8 wide, measured on the canvas —
/// and a line of one width was not one. Gone straight through, a side is the side to its
/// last sample, and only the round end itself is smoothed.
fn meets_round_end(
    at: usize,
    side: &std::ops::Range<usize>,
    round_start: bool,
    round_finish: bool,
) -> bool {
    (round_start && at == side.start) || (round_finish && at + 1 == side.end)
}

/// Turns a closed outline round so that it **begins half way along a side** — the run of
/// `side` points from `from` — and not beside a round end.
///
/// Where an outline begins is the one place its path is not smoothed: the path is moved
/// to its first point and closed back to it with a straight step
/// (`render/path_data.rs` › `smooth_closed_corners_at`). Half way along a side that is a
/// point among points nearly in line with it, and nothing shows. Beside a round end it
/// is where the line turns right round, on an outline simplified to a handful of points
/// for the zoom: the end came out with one flat side. The same points in the same order,
/// begun somewhere else.
fn begin_mid_side(outline: &mut [[f64; 2]], marks: &mut [bool], from: usize, side: usize) {
    let by = from + side / 2;
    if by < outline.len() {
        outline.rotate_left(by);
        marks.rotate_left(by);
    }
}

/// The samples a stroke had **past its ends** before it was cut there: the ones before
/// its first point in the order they were drawn, and the ones after its last. Both empty
/// for a stroke that was never cut. In the units of its points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beyond<'a> {
    pub before: &'a [[f64; 2]],
    pub after: &'a [[f64; 2]],
}

impl Beyond<'_> {
    /// Nothing past either end: a stroke as it was drawn.
    pub const NONE: Beyond<'static> = Beyond {
        before: &[],
        after: &[],
    };

    pub fn is_none(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }
}

/// How many straight steps the half turn round a cut end is drawn in.
///
/// ponytail: a half circle as twelve chords strays from the circle by under a hundredth
/// of its radius — a fiftieth of a unit on a line four wide. It is seen only where two
/// pieces are bent apart at a joint, and at a zoom where a line is hundreds of pixels
/// wide the elbow is a polygon of twenty-four sides.
pub const CUT_CAP_STEPS: usize = 12;

/// How far along the step from `from` to `to` the place `at` is, from 0 to 1.
pub(crate) fn share_along(from: [f64; 2], to: [f64; 2], at: [f64; 2]) -> f64 {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx * dx + dy * dy;
    if length < f64::EPSILON {
        return 0.0;
    }
    (((at[0] - from[0]) * dx + (at[1] - from[1]) * dy) / length).clamp(0.0, 1.0)
}

fn between(from: [f64; 2], to: [f64; 2], share: f64) -> [f64; 2] {
    [
        from[0] + (to[0] - from[0]) * share,
        from[1] + (to[1] - from[1]) * share,
    ]
}

/// The half turn round `centre` that closes a cut end: from `side`, a point of the
/// outline beside the centre, round the way `ahead` points to the point opposite it —
/// the points in between, neither end.
fn cut_cap(centre: [f64; 2], side: [f64; 2], ahead: [f64; 2]) -> Vec<[f64; 2]> {
    let (vx, vy) = (side[0] - centre[0], side[1] - centre[1]);
    if vx.hypot(vy) < f64::EPSILON {
        return Vec::new();
    }
    // A quarter turn of `side` one way or the other: the way that goes `ahead`.
    let sense = if -vy * ahead[0] + vx * ahead[1] >= 0.0 {
        1.0
    } else {
        -1.0
    };
    (1..CUT_CAP_STEPS)
        .map(|step| {
            let (sin, cos) = (sense * PI * step as f64 / CUT_CAP_STEPS as f64).sin_cos();
            [
                centre[0] + vx * cos - vy * sin,
                centre[1] + vx * sin + vy * cos,
            ]
        })
        .collect()
}

/// One cut end of a stroke's outline: its two places at the cut, where the cut is, and
/// which way is out of the piece.
struct CutEnd {
    left: [f64; 2],
    right: [f64; 2],
    centre: [f64; 2],
    out: [f64; 2],
}

/// How near a sample a cut is taken to be on it, as a share of the step it is in.
const ON_A_SAMPLE: f64 = 1e-9;

/// [`stroke_outline_corners`] for a stroke that was **cut** from a longer one: `beyond`
/// are the samples the longer stroke had past each cut end (`scene/rig.rs` › `Cut`).
/// With none it is [`stroke_outline_corners`], point for point.
///
/// A piece drawn by itself starts over at the cut: its first sample has no speed, so it
/// is as wide as the pen ever is, and its end leans along its own last step and is drawn
/// to a point. Two pieces of one stroke then meet at a step. So the ink of a piece is
/// the ink **the whole stroke had**:
///
/// - the sides are laid from the samples of the whole stroke — the piece's own, less the
///   one a cut made, with the ones from beyond in their places — so each has the
///   direction and the width it had before the cut;
/// - the outline stops at the cut, at the place on each side of the line that far along
///   the step the cut is in. Both pieces work out the same two places;
/// - and the end is closed by a half turn round the cut, as wide as the line is there
///   ([`cut_cap`]). At rest it lies inside the other piece's ink and nothing of it shows;
///   bent at the joint, the two half turns are a round elbow.
///
/// What it gets wrong: the outline is smoothed through its half-way points
/// (`render/path_data.rs`), and the two places a cut adds are gone straight through, so
/// where the whole stroke's side curved between two samples a piece's runs straight to
/// the cut. On a line drawn by hand that is a hundredth of a unit; on one written with
/// its samples thirteen units apart round a curve 220 across, four hundredths
/// (`ci_rig.rs` holds each). And a piece is simplified for the zoom from its own first
/// point (`render/path_data.rs`), which is not the whole stroke's: a tip far from the cut
/// can differ by a tenth of a unit, as any stroke's does from one zoom to the next.
pub fn stroke_outline_cut(
    points: &[[f64; 2]],
    size: f64,
    thinning: f64,
    beyond: Beyond<'_>,
) -> (Vec<[f64; 2]>, Vec<bool>) {
    outline_cut(points, size, thinning, beyond, None)
}

/// The whole stroke's samples about a cut piece: the piece's own, less the points a cut
/// made, with the ones from beyond in their places.
pub(crate) fn whole_samples(points: &[[f64; 2]], beyond: Beyond<'_>) -> Vec<[f64; 2]> {
    let own = usize::from(!beyond.before.is_empty())
        ..points.len() - usize::from(!beyond.after.is_empty());
    let mut whole = beyond.before.to_vec();
    whole.extend(&points[own]);
    whole.extend(beyond.after);
    whole
}

/// The pressures of the whole stroke's samples about a cut piece: the piece's own, less
/// the ones of the points a cut made, with the ones from beyond in their places — as the
/// samples themselves are put together. A sample from beyond that came with no pressure
/// is given the one the piece has at that end, which the cut worked out from it.
fn whole_pressures(pressed: Pressed<'_>, beyond: Beyond<'_>, lead: bool, trail: bool) -> Vec<f64> {
    let own = pressed.own;
    let past = |stored: &[f64], samples: &[[f64; 2]], at_end: f64| -> Vec<f64> {
        if stored.len() == samples.len() {
            stored.to_vec()
        } else {
            vec![at_end; samples.len()]
        }
    };
    let mut whole = past(pressed.before, beyond.before, own[0]);
    whole.extend(&own[usize::from(lead)..own.len() - usize::from(trail)]);
    whole.extend(past(pressed.after, beyond.after, own[own.len() - 1]));
    whole
}

/// [`stroke_outline_cut`], and — with `pressed`, one pressure for each point — the same
/// for a stroke that carries its own width ([`stroke_outline_of`]): its sides as wide as
/// the pen pressed, and an end no cut made closed by a round one.
fn outline_cut(
    points: &[[f64; 2]],
    size: f64,
    thinning: f64,
    beyond: Beyond<'_>,
    pressed: Option<Pressed<'_>>,
) -> (Vec<[f64; 2]>, Vec<bool>) {
    let pressed = pressed.filter(|pressed| pressed.own.len() == points.len());
    if beyond.is_none() || points.len() < 2 {
        return match pressed {
            Some(pressed) => stroke_outline_of(
                Ink {
                    points,
                    beyond: Beyond::NONE,
                    pressed,
                    variability: None,
                },
                size,
                thinning,
            ),
            None => stroke_outline_corners(points, size, thinning),
        };
    }
    let (lead, trail) = (!beyond.before.is_empty(), !beyond.after.is_empty());
    // The whole stroke's samples about here: the cut made the piece's end, not the pen.
    let own = &points[usize::from(lead)..points.len() - usize::from(trail)];
    let samples = whole_samples(points, beyond);
    let pressures = pressed.map(|pressed| whole_pressures(pressed, beyond, lead, trail));
    let turns = corners(&samples);
    let (left, right, of) = sides(
        &samples,
        size,
        thinning,
        false,
        pressures.as_deref(),
        &corners(&samples),
    );
    let slot = |sample: usize| of.iter().position(|&at| at == sample);
    // The cut at `at`, in the step from sample `step` to the next.
    let end_at = |step: usize, at: [f64; 2], outward: f64| -> Option<(CutEnd, usize, usize, f64)> {
        let (from, to) = (slot(step)?, slot(step + 1)?);
        let share = share_along(samples[step], samples[step + 1], at);
        let ahead = [
            (samples[step + 1][0] - samples[step][0]) * outward,
            (samples[step + 1][1] - samples[step][1]) * outward,
        ];
        Some((
            CutEnd {
                left: between(left[from], left[to], share),
                right: between(right[from], right[to], share),
                centre: between(samples[step], samples[step + 1], share),
                out: ahead,
            },
            from,
            to,
            share,
        ))
    };
    // The sides kept: from the first sample past the start's cut to the last before the
    // end's. A cut on a sample has that sample's two places already.
    let (mut first, mut past) = (0, left.len());
    let mut start = None;
    if lead {
        let Some((end, _, to, share)) = end_at(beyond.before.len() - 1, points[0], -1.0) else {
            return outline_cut(points, size, thinning, Beyond::NONE, pressed);
        };
        first = if share >= 1.0 - ON_A_SAMPLE {
            to + 1
        } else {
            to
        };
        start = Some(end);
    }
    let mut finish = None;
    if trail {
        let step = beyond.before.len() + own.len() - 1;
        let Some((end, from, _, share)) = end_at(step, points[points.len() - 1], 1.0) else {
            return outline_cut(points, size, thinning, Beyond::NONE, pressed);
        };
        past = if share <= ON_A_SAMPLE { from } else { from + 1 };
        finish = Some(end);
    }
    let kept = first.min(past)..past;
    let mut outline: Vec<[f64; 2]> = Vec::with_capacity(2 * kept.len() + 4 * CUT_CAP_STEPS);
    let mut marks: Vec<bool> = Vec::with_capacity(outline.capacity());
    let mut put = |outline: &mut Vec<[f64; 2]>, place: [f64; 2], corner: bool| {
        outline.push(place);
        marks.push(corner);
    };
    // An end no cut made, of a stroke that carries its width, is a round one
    // ([`stroke_outline_of`]): the sample it is round, and that sample's two places.
    let round = |at: Option<usize>| at.filter(|_| pressures.is_some());
    // And where a side meets a round end is kept, as a corner is ([`meets_round_end`]).
    let pressed = pressures.is_some();
    let (round_start, round_finish) = (pressed && start.is_none(), pressed && finish.is_none());
    let met = |at: usize| meets_round_end(at, &kept, round_start, round_finish);
    // Down one side, round the far end, back up the other, round the near end.
    if let Some(end) = &start {
        put(&mut outline, end.left, true);
    }
    for at in kept.clone() {
        put(&mut outline, left[at], turns[of[at]] || met(at));
    }
    if let Some(end) = &finish {
        put(&mut outline, end.left, true);
        for place in cut_cap(end.centre, end.left, end.out) {
            put(&mut outline, place, true);
        }
        put(&mut outline, end.right, true);
    } else if let Some(at) = round(kept.clone().next_back()) {
        for place in round_cap(samples[of[at]], left[at]) {
            put(&mut outline, place, false);
        }
    }
    for at in kept.clone().rev() {
        put(&mut outline, right[at], turns[of[at]] || met(at));
    }
    if let Some(end) = &start {
        put(&mut outline, end.right, true);
        for place in cut_cap(end.centre, end.right, end.out) {
            put(&mut outline, place, true);
        }
    } else if let Some(at) = round(kept.clone().next()) {
        for place in round_cap(samples[of[at]], right[at]) {
            put(&mut outline, place, false);
        }
    }
    if outline.len() < 3 {
        return (Vec::new(), Vec::new());
    }
    // A stroke that carries its width has a round end wherever no cut made one, and is
    // not begun beside it ([`begin_mid_side`]). One whose width is worked out begins
    // where it always did.
    if pressures.is_some() && !(start.is_some() && finish.is_some()) {
        let side = kept.len();
        begin_mid_side(&mut outline, &mut marks, usize::from(start.is_some()), side);
    }
    (outline, marks)
}

/// How far a line has to turn at one sample for that sample to be a corner, in degrees.
pub const CORNER_TURN_DEG: f64 = 50.0;
/// Past this it is not turning a corner, it is doubling back on itself: an arm drawn out
/// and back. The two steps lie on each other, and there is no outside of the turn to keep.
pub const CORNER_DOUBLING_BACK_DEG: f64 = 170.0;
/// How little the sample next to a corner turns on the side the line comes in, or goes
/// out, **straight**.
pub const CORNER_STRAIGHT_DEG: f64 = 5.0;

/// How far the line turns at `at`, from the step into it to the step out of it, in
/// degrees from 0 to 180. Nothing where either step has no length.
pub(crate) fn turn_between(before: [f64; 2], at: [f64; 2], after: [f64; 2]) -> f64 {
    let into = [at[0] - before[0], at[1] - before[1]];
    let out = [after[0] - at[0], after[1] - at[1]];
    let lengths = into[0].hypot(into[1]) * out[0].hypot(out[1]);
    if lengths < f64::EPSILON {
        return 0.0;
    }
    let cross = into[0] * out[1] - into[1] * out[0];
    let dot = into[0] * out[0] + into[1] * out[1];
    cross.abs().atan2(dot).to_degrees()
}

/// Which samples of a stroke are **corners**: where two straight runs meet — a house's
/// eaves, a box's four, the teeth of a zigzag. One answer for each point.
///
/// A corner is a sample where
///
/// - the line turns by more than [`CORNER_TURN_DEG`], and by no more than
///   [`CORNER_DOUBLING_BACK_DEG`];
/// - it comes in straight or goes out straight: the sample next to it on one side turns
///   by no more than [`CORNER_STRAIGHT_DEG`];
/// - and the sample on its other side turns by no more than half as much as it does.
///
/// The last two are what tell a corner from a **curve drawn with few samples**, which is
/// most of what turns this sharply: a small circle is six samples turning 60° each, and
/// kept as corners it would be a hexagon. A curve turns at every sample; a corner turns
/// at one, between two runs that do not.
///
/// A stroke whose last point is its first is a loop, and its first sample is asked like
/// any other, with the samples across the join for neighbours; both ends say the same.
///
/// A heuristic, and this is what it gets wrong. Two corners one step apart — a box
/// narrower than the samples are spaced — are each other's turning neighbour, and are not
/// kept. A corner a hand draws is spread over two or three samples by the streamline
/// ([`STREAMLINE`]) and is seldom one: this finds the corners of a stroke written with
/// its samples on the runs, which is what a script's pen writes.
pub fn corners(points: &[[f64; 2]]) -> Vec<bool> {
    let count = points.len();
    let mut found = vec![false; count];
    if count < 3 {
        return found;
    }
    let looped = count >= 4 && points[0] == points[count - 1];
    // The places the line goes through: a loop's last is its first again.
    let places = if looped { count - 1 } else { count };
    let place = |index: isize| -> Option<[f64; 2]> {
        #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
        if looped {
            Some(points[index.rem_euclid(places as isize) as usize])
        } else {
            (index >= 0 && (index as usize) < places).then(|| points[index as usize])
        }
    };
    let turn = |index: isize| -> f64 {
        match (place(index - 1), place(index), place(index + 1)) {
            (Some(before), Some(at), Some(after)) => turn_between(before, at, after),
            // The end of an open line turns nowhere.
            _ => 0.0,
        }
    };
    for (index, corner) in found.iter_mut().enumerate().take(places) {
        #[allow(clippy::cast_possible_wrap)]
        let index = index as isize;
        let here = turn(index);
        if here <= CORNER_TURN_DEG || here > CORNER_DOUBLING_BACK_DEG {
            continue;
        }
        let (before, after) = (turn(index - 1), turn(index + 1));
        *corner = before.min(after) <= CORNER_STRAIGHT_DEG && before.max(after) <= here / 2.0;
    }
    if looped {
        found[count - 1] = found[0];
    }
    found
}

pub fn points_bounds(points: &[[f64; 2]]) -> [f64; 4] {
    if points.is_empty() {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &[x, y] in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    [min_x, min_y, max_x, max_y]
}
