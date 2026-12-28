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

/// How hard each sample is pulled toward the previous one, 0 to 1.
///
/// `perfect-freehand`'s own default is 0.5, which Excalidraw keeps for freedraw. Higher
/// smooths more and lags more: at 1.0 the line never reaches the pointer at all.
pub const STREAMLINE: f64 = 0.5;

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

/// The two sides of a stroke: for each sample that has a direction, a point a radius to
/// its left and one a radius to its right, and which sample that was.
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
        let speed = (x - previous[0]).hypot(y - previous[1]);
        let radius = radius_at(size, speed, thinning);
        let (nx, ny) = (-dy / length * radius, dx / length * radius);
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
    let (mut left, mut right, samples) = sides(points, size, thinning, joined);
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
fn turn_between(before: [f64; 2], at: [f64; 2], after: [f64; 2]) -> f64 {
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
