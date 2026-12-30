//! The ink of a stroke that says how it is drawn (`DrawElement::stroke_options`): **what a
//! round pen leaves** along the line, one width throughout or as wide as it was pressed.
//!
//! The line comes first and its two sides are laid from it. The samples are simplified for
//! the zoom, the turns between them are curved, and only then is a radius put either side.
//! So whatever simplifying and curving do to the line they do to both sides at once, and
//! the ink is as wide as it says everywhere.
//!
//! A stroke of before 2026-12-30 is painted the other way round (`freehand.rs` ›
//! `stroke_outline_of`): two sides from every sample, each then simplified and curved by
//! itself. For a line that thins with the hand it hardly shows. For a line of one width it
//! did: where a hand turned quickly one side kept its corner while the other was curved
//! from half way along one arm to half way along the next, and what lay between them was
//! filled — a black wedge at the point of a V (`ci_pen_ink.rs`). Those strokes keep that
//! path, to the pixel.
//!
//! What is filled is one closed path: up the left side, round the far end, back down the
//! right, round the near end. The sides of a tight turn cross themselves. That is meant:
//! every piece of the path goes the same way round, so by the canvas's non-zero rule the
//! overlaps add up and nothing is left out.

use std::f64::consts::PI;

use crate::freehand::{
    corners, radius_for_pressure, turn_between, whole_samples, Ink, Law, THINNING,
};

type Pt = [f64; 2];

/// One step of a [`Sweep`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SweepStep {
    Line(Pt),
    /// A quadratic: its control, then its end.
    Curve(Pt, Pt),
}

/// A closed path to be filled.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    pub from: Pt,
    pub steps: Vec<SweepStep>,
}

/// Past this a line turns at one sample as no curve does, whatever the samples beside it do
/// — a hand going back and forth to shade — and the pen goes round the sample itself, as it
/// does at a corner ([`corners`]).
const TURNS_BACK_DEG: f64 = 120.0;

/// The most a curve between two arms turns before it is laid in two halves: a quadratic
/// beside another is a hundredth of the distance out at this, and six at a right angle.
const CURVE_TURN: f64 = PI / 3.0;

/// A step shorter than this, in units at 100%, is none: two ways to work out one place.
const NO_STEP: f64 = 1e-6;

/// How often a curve may be cut in two for its sides to be laid ([`lay_curve`]).
const HALVINGS: u32 = 6;

fn plus(a: Pt, b: Pt, by: f64) -> Pt {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}

fn between(a: Pt, b: Pt, share: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share]
}

fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn less(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

/// A quarter turn to the left of `along`: the way out to the left side.
fn left_of(along: Pt) -> Pt {
    [-along[1], along[0]]
}

fn length_of(from: Pt, to: Pt) -> f64 {
    let [dx, dy] = less(to, from);
    dx.hypot(dy)
}

/// Which way `to` is from `from`, one long. `None` for one place.
fn way(from: Pt, to: Pt) -> Option<Pt> {
    let [dx, dy] = less(to, from);
    let length = dx.hypot(dy);
    (length > 0.0).then_some([dx / length, dy / length])
}

/// How far a line going `into` turns to go `out`, in radians: more than 0 to the left.
fn turn(into: Pt, out: Pt) -> f64 {
    (into[0] * out[1] - into[1] * out[0]).atan2(dot(into, out))
}

/// One side of the stroke as it is laid, from the start of the line to its end.
#[derive(Default)]
struct Side {
    at: Option<Pt>,
    /// Each step with the place it is from, for the way back.
    steps: Vec<(Pt, SweepStep)>,
}

impl Side {
    fn put(&mut self, step: SweepStep) {
        let (SweepStep::Line(to) | SweepStep::Curve(_, to)) = step;
        match self.at {
            Some(at) if (at[0] - to[0]).hypot(at[1] - to[1]) < NO_STEP => return,
            Some(at) => self.steps.push((at, step)),
            None => {}
        }
        self.at = Some(to);
    }

    fn line(&mut self, to: Pt) {
        self.put(SweepStep::Line(to));
    }

    fn arc(&mut self, centre: Pt, spoke: Pt, turn: f64, most: f64) {
        for step in arc(centre, spoke, turn, most) {
            self.put(step);
        }
    }
}

/// The curves round `centre` from the end of `spoke` by `turn`, none turning by more than
/// `most`. Each control is where the circle's tangents meet.
fn arc(centre: Pt, spoke: Pt, turn: f64, most: f64) -> impl Iterator<Item = SweepStep> {
    let steps = (turn.abs() / most - 1e-9).ceil().max(1.0);
    let half = turn / steps / 2.0;
    let at = move |by: f64, out: f64| {
        let (sin, cos) = by.sin_cos();
        [
            centre[0] + out * (spoke[0] * cos - spoke[1] * sin),
            centre[1] + out * (spoke[0] * sin + spoke[1] * cos),
        ]
    };
    (0..steps as usize).map(move |step| {
        let begun = 2.0 * step as f64;
        SweepStep::Curve(
            at(half * (begun + 1.0), 1.0 / half.cos()),
            at(half * (begun + 2.0), 1.0),
        )
    })
}

/// The most of a circle `radius` wide one quadratic may go round and stray from it by no
/// more than an eighth of `tolerance`: it strays by the fourth power of the turn over 122.
/// A quarter turn at most.
fn arc_turn(radius: f64, tolerance: f64) -> f64 {
    (122.0 * tolerance / 8.0 / radius.max(f64::MIN_POSITIVE))
        .powf(0.25)
        .min(PI / 2.0)
}

/// A place of the line: where, how wide the pen is to a side there, whether the line turns
/// a corner there, and how far the samples beside it were, before any was left out.
#[derive(Clone, Copy)]
struct Place {
    at: Pt,
    radius: f64,
    corner: bool,
    before: f64,
    after: f64,
}

/// The places of the line through the samples of `ink`: one for each, less those that say
/// what the one before them did.
fn places(ink: Ink<'_>, size: f64) -> Vec<Place> {
    let points = ink.points;
    // What is a corner is asked of the whole stroke, on both sides of a cut.
    let lead = ink.beyond.before.len();
    let turns = if ink.beyond.is_none() {
        corners(points)
    } else {
        corners(&whole_samples(points, ink.beyond))
    };
    let turns_at = |at: usize| {
        let cut = usize::from(lead > 0);
        let end = points.len() - usize::from(!ink.beyond.after.is_empty());
        (cut..end).contains(&at) && turns[lead + at - cut]
    };
    let law = ink.law();
    let mut places: Vec<Place> = Vec::with_capacity(points.len());
    for (index, &at) in points.iter().enumerate() {
        let radius = match law {
            Law::Pressed(pressures) => radius_for_pressure(size, pressures[index], THINNING),
            Law::Even | Law::Speed => size / 2.0,
        };
        if let Some(last) = places.last_mut() {
            if last.at == at {
                // Pressed again in one place: as wide as the hardest of them.
                last.radius = last.radius.max(radius);
                last.corner |= turns_at(index);
                continue;
            }
            last.after = (at[0] - last.at[0]).hypot(at[1] - last.at[1]);
        }
        let before = places.last().map_or(0.0, |last| last.after);
        places.push(Place {
            at,
            radius,
            corner: turns_at(index),
            before,
            after: 0.0,
        });
    }
    for index in 1..places.len().max(1) - 1 {
        let (a, b, c) = (places[index - 1].at, places[index].at, places[index + 1].at);
        places[index].corner |= turn_between(a, b, c) > TURNS_BACK_DEG;
    }
    places
}

/// The places that stand for the line when it may stray by `tolerance`, in where it goes and
/// in how wide it is.
fn simplified(places: Vec<Place>, tolerance: f64) -> Vec<Place> {
    let corners: Vec<bool> = places.iter().map(|place| place.corner).collect();
    let line: Vec<Pt> = places.iter().map(|place| place.at).collect();
    let mut kept = super::path_data::kept(&line, tolerance, &corners);
    if places.iter().any(|place| place.radius != places[0].radius) {
        let mut along = 0.0;
        let widths: Vec<Pt> = places
            .iter()
            .map(|place| {
                along += place.before;
                [along, place.radius]
            })
            .collect();
        kept = super::path_data::kept(&widths, tolerance, &kept);
    }
    places
        .into_iter()
        .zip(kept)
        .filter_map(|(place, kept)| kept.then_some(place))
        .collect()
}

/// What a round pen leaves along `ink`, for a line `size` wide at its widest: at most
/// `tolerance` from it, twice over — once for the samples left out and once for the curves
/// between them — and as wide as it says to a hundredth. `None` for no samples at all.
///
/// The line is curved as every freehand stroke is, from half way along one step to half way
/// along the next, and goes straight through a corner. Where samples are left out the curve
/// goes no further from the turn than it did, or than `tolerance` lets it: an arm of
/// ninety simplified steps is one, and half of that is not where its end begins to turn.
pub fn sweep(ink: Ink<'_>, size: f64, tolerance: f64) -> Option<Sweep> {
    let places = simplified_or_none(ink, size, tolerance)?;
    let (first, last) = (places[0], places[places.len() - 1]);
    if places.len() < 2 {
        // A pen put down and lifted.
        let spoke = [first.radius, 0.0];
        return Some(Sweep {
            from: plus(first.at, spoke, 1.0),
            steps: arc(
                first.at,
                spoke,
                -2.0 * PI,
                arc_turn(first.radius, tolerance),
            )
            .collect(),
        });
    }
    let ways: Vec<Pt> = places
        .windows(2)
        .map(|pair| way(pair[0].at, pair[1].at).unwrap_or([1.0, 0.0]))
        .collect();
    let mut sides = [Side::default(), Side::default()];
    let both = |sides: &mut [Side; 2], at: Pt, way: Pt, radius: f64| {
        let out = left_of(way);
        sides[0].line(plus(at, out, radius));
        sides[1].line(plus(at, out, -radius));
    };
    both(&mut sides, first.at, ways[0], first.radius);
    for index in 1..places.len() - 1 {
        let (before, here, after) = (places[index - 1], places[index], places[index + 1]);
        let (into, out) = (ways[index - 1], ways[index]);
        let turned = turn(into, out);
        if here.corner || turned.abs().to_degrees() > TURNS_BACK_DEG {
            both(&mut sides, here.at, into, here.radius);
            let most = arc_turn(here.radius, tolerance);
            for (side, sense) in sides.iter_mut().zip([1.0, -1.0]) {
                // Round the outside. Inside, the two arms lie over each other, and their
                // edges are joined as they come.
                if turned * sense <= 0.0 {
                    let spoke = left_of(into).map(|part| part * sense * here.radius);
                    side.arc(here.at, spoke, turned, most);
                }
            }
            both(&mut sides, here.at, out, here.radius);
            continue;
        }
        // How far from the sample the curve may begin and stray no more than `tolerance`
        // from it: it strays by half of that times the sine of half the turn, and in how
        // wide it is by a quarter of that times how much faster it widens after it.
        let widens = |from: Place, to: Place| {
            (to.radius - from.radius) / (to.at[0] - from.at[0]).hypot(to.at[1] - from.at[1])
        };
        let bends = (widens(here, after) - widens(before, here)).abs();
        let free = (2.0 * tolerance / (turned.abs() / 2.0).sin()).min(4.0 * tolerance / bends);
        let share = |sampled: f64, other: Place| {
            let arm = (other.at[0] - here.at[0]).hypot(other.at[1] - here.at[1]);
            ((sampled / 2.0).max(free) / arm).min(0.5)
        };
        let (from, to) = (share(here.before, before), share(here.after, after));
        let curve = [
            (
                between(here.at, before.at, from),
                here.radius + (before.radius - here.radius) * from,
            ),
            (here.at, here.radius),
            (
                between(here.at, after.at, to),
                here.radius + (after.radius - here.radius) * to,
            ),
        ];
        lay_curve(&mut sides, curve, tolerance, HALVINGS);
    }
    let end = ways[ways.len() - 1];
    both(&mut sides, last.at, end, last.radius);
    let [left, right] = sides;
    let from = plus(first.at, left_of(ways[0]), first.radius);
    let round = |place: Place, way: Pt, sense: f64| {
        let spoke = left_of(way).map(|part| part * sense * place.radius);
        arc(place.at, spoke, -PI, arc_turn(place.radius, tolerance))
    };
    let mut steps: Vec<SweepStep> = left.steps.into_iter().map(|(_, step)| step).collect();
    steps.extend(round(last, end, 1.0));
    steps.extend(
        right
            .steps
            .into_iter()
            .rev()
            .map(|(from, step)| match step {
                SweepStep::Line(_) => SweepStep::Line(from),
                SweepStep::Curve(control, _) => SweepStep::Curve(control, from),
            }),
    );
    steps.extend(round(first, ways[0], -1.0));
    Some(Sweep { from, steps })
}

fn simplified_or_none(ink: Ink<'_>, size: f64, tolerance: f64) -> Option<Vec<Place>> {
    let places = places(ink, size);
    (!places.is_empty()).then(|| simplified(places, tolerance))
}

/// How far from `reach` a quadratic laid `reach` outside another's bend is, where it has
/// turned half way. `arms` are how long the line's own is either side of its control, and
/// `turned` how far it turns between them.
///
/// Where a quadratic has turned half way it is `ab / (a + b) · sin(half)` short of its
/// control, for arms of `a` and `b`. The side's arms are the line's and the reach round half
/// the turn, and its control is `reach / cos(half)` from the line's.
fn strays(arms: (f64, f64), turned: f64, reach: f64) -> f64 {
    let (sin, cos) = (turned / 2.0).sin_cos();
    let short_of = |a: f64, b: f64| a * b / (a + b) * sin;
    let more = reach * sin / cos;
    let side = short_of(arms.0 + more, arms.1 + more);
    (reach / cos - side + short_of(arms.0, arms.1) - reach).abs()
}

/// Lays both sides of one curve of the line: a quadratic, each of its three places with how
/// wide the pen is to a side there. `halvings` is how often it may still be cut in two.
fn lay_curve(sides: &mut [Side; 2], curve: [(Pt, f64); 3], tolerance: f64, halvings: u32) {
    let [(from, wide_from), (control, wide), (to, wide_to)] = curve;
    let (Some(into), Some(out)) = (way(from, control), way(control, to)) else {
        return;
    };
    let half = |a: (Pt, f64), b: (Pt, f64)| (between(a.0, b.0, 0.5), (a.1 + b.1) / 2.0);
    let (a, b) = (half(curve[0], curve[1]), half(curve[1], curve[2]));
    let middle = half(a, b);
    let turned = turn(into, out);
    let (left_in, left_out) = (left_of(into), left_of(out));
    // Where the two sides' tangents meet, for a pen of one radius.
    let across = plus(left_in, left_out, 1.0);
    let meet = across.map(|part| part / (1.0 + dot(left_in, left_out)));
    // A side's three places, and whether it goes forward into its bend and out of it.
    let side_at = |sense: f64| {
        let start = plus(from, left_in, sense * wide_from);
        let bend = plus(control, meet, sense * wide);
        let end = plus(to, left_out, sense * wide_to);
        let forward = (
            dot(less(bend, start), into) > 0.0,
            dot(less(end, bend), out) > 0.0,
        );
        (start, bend, end, forward)
    };
    // Two halves of a curve that turns a long way are each nearer their quadratic. And
    // so are two of one with an arm shorter than the pen's reach round the turn and one
    // longer: its inside is neither a curve nor a crossing until it is cut between them,
    // and its outside turns at one end, where a quadratic turns in the middle.
    let (_, _, _, inside) = side_at(turned.signum());
    let arms = (length_of(from, control), length_of(control, to));
    let astray = strays(arms, turned.abs(), wide) > (wide / 100.0).max(tolerance / 4.0);
    if halvings > 0 && (turned.abs() > CURVE_TURN || inside.0 != inside.1 || astray) {
        lay_curve(sides, [curve[0], a, middle], tolerance, halvings - 1);
        lay_curve(sides, [middle, b, curve[2]], tolerance, halvings - 1);
        return;
    }
    for (side, sense) in sides.iter_mut().zip([1.0, -1.0]) {
        let (start, bend, end, forward) = side_at(sense);
        side.line(start);
        match forward {
            (true, true) => side.put(SweepStep::Curve(bend, end)),
            // The inside of a turn tighter than the pen is wide, its two ends crossed: by
            // way of the line, or what is between it and the crossing is left out.
            (false, false) => {
                side.line(middle.0);
                side.line(end);
            }
            _ => side.line(end),
        }
    }
}
