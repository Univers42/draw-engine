//! What is painted of an element far larger than the view.
//!
//! The camera goes ten decades in (`docs/reference/depth.md`), and at 100,000× a shape
//! drawn at 100% is tens of millions of pixels across. A canvas is handed its outline as a
//! path of curves in the element's own space and a transform; past about ten thousand
//! times it paints nothing of it. Measured in Chrome, on the edge of a rectangle followed
//! down a decade at a time: exact at 1000×, gone at 10,000×. The rasteriser works in
//! single precision and gives up on curves that long.
//!
//! So such an element is not handed over whole. Its geometry is taken through the
//! transform **here, in `f64`**, and only what lands on the view is given to the canvas,
//! in device pixels, as straight-sided polygons no bigger than the view:
//!
//! - [`flatten`] turns the curves into polylines, cutting a curve finer only where it
//!   passes near the view — a curve a billion pixels long is a handful of points;
//! - [`stroke_polygons`] is the stroke of those polylines, as polygons clipped to the
//!   view: a line two units wide at a million times is a band two million pixels across,
//!   and the view is a window in it;
//! - [`clip_polygon`] is a fill, clipped the same way.
//!
//! Pure, so it is tested on the host; `wasm/paint.rs` decides when an element is this
//! large ([`DEEP_PX`]) and fills what comes out.

/// A point, in whatever space the caller is in: local before [`flatten`], device after.
pub type Pt = [f64; 2];

/// An axis-aligned box in device pixels: the view, or the view grown by a stroke's reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl Rect {
    /// This box grown by `by` on every side.
    pub fn grown(self, by: f64) -> Self {
        Self {
            min_x: self.min_x - by,
            min_y: self.min_y - by,
            max_x: self.max_x + by,
            max_y: self.max_y + by,
        }
    }

    fn overlaps(self, other: Rect) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
    }
}

/// How large an element may be on the canvas, in device pixels along its longer side,
/// before its geometry is clipped here instead of handed to the canvas whole.
///
/// Half of where a canvas was seen to start failing. That is not at ten thousand times,
/// where an outline is plainly gone, but far sooner and far quieter: a 400-unit rectangle
/// at 100× — forty thousand pixels, just past 2^15 — had one of its sketch's two passes
/// missing along a side, for some seeds and not others, with nothing to say so. (Found by
/// following an edge down through the zoom and comparing where the ink began with where
/// the sketch's own geometry puts it: 28 pixels apart, on seed 296098727.) Under 2^15 no
/// such thing was seen in several hundred runs.
///
/// It is inside the oracle's own range for anything large: 3000% takes a shape 547 units
/// across past it. Such a shape is painted from here on, to the same geometry.
pub const DEEP_PX: f64 = 16_384.0;

/// How far a flattened curve may stray from the true one, in device pixels.
pub const FLATNESS_PX: f64 = 0.2;

/// One step of an outline, as rough gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Pt),
    Line(Pt),
    Cubic(Pt, Pt, Pt),
}

/// `p` through the affine `m`, in Canvas2D's `[a, b, c, d, e, f]` order.
pub fn through(m: [f64; 6], p: Pt) -> Pt {
    [
        m[0] * p[0] + m[2] * p[1] + m[4],
        m[1] * p[0] + m[3] * p[1] + m[5],
    ]
}

fn hull(points: &[Pt]) -> Rect {
    let mut rect = Rect {
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
    };
    for p in points {
        rect.min_x = rect.min_x.min(p[0]);
        rect.min_y = rect.min_y.min(p[1]);
        rect.max_x = rect.max_x.max(p[0]);
        rect.max_y = rect.max_y.max(p[1]);
    }
    rect
}

/// How far `p` is from the chord `a`–`b` — from `a` itself when they coincide.
///
/// From the chord and not the line through it: a control point on that line but past an
/// end pulls the curve out past the end and back, which a chord does not do.
fn off_the_chord(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    if length <= f64::EPSILON {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    let along = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length;
    let aside = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / length;
    let past = (-along).max(along - length).max(0.0);
    aside.hypot(past)
}

fn mid(a: Pt, b: Pt) -> Pt {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// `steps` through `m` as polylines in device pixels, one for each `Move`.
///
/// A curve is cut in two only while it is both bent by more than [`FLATNESS_PX`] and
/// passing `near` — its control points' box overlaps it. A curve that goes nowhere near
/// is a single chord, however long: nothing of it can be seen, and nothing clipped
/// against `near` can tell the difference. So the points made are in proportion to what
/// crosses the view, not to how big the element is.
///
/// A curve bounds its own hull, so the test never throws away a piece that reaches the
/// view. Forty-eight halvings is a curve of ten thousand billion pixels cut to one.
///
/// No length is worked out here: nothing that is filled reads one, and the length of a curve
/// that goes nowhere near is the dearest thing there is to know about it.
pub fn flatten(steps: impl IntoIterator<Item = Step>, m: [f64; 6], near: Rect) -> Vec<Vec<Pt>> {
    flattened(steps, m, near, false)
        .into_iter()
        .map(|line| line.points)
        .collect()
}

/// A flattened polyline, and how long the path really is between each two of its points:
/// `lengths[i]` from `points[i]` to `points[i + 1]`. Near the view that is the chord's own
/// length; for a curve taken in one chord because it goes nowhere near, it is the curve's
/// — which is what a dash pattern is laid out along ([`dashed`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    pub points: Vec<Pt>,
    pub lengths: Vec<f64>,
}

impl Measured {
    fn starting(at: Pt) -> Self {
        Self {
            points: vec![at],
            lengths: Vec::new(),
        }
    }

    fn to(&mut self, p: Pt, length: f64) {
        if self.points.is_empty() {
            self.points.push(p);
        } else {
            self.points.push(p);
            self.lengths.push(length);
        }
    }
}

fn span(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn halves(curve: [Pt; 4]) -> ([Pt; 4], [Pt; 4]) {
    let [p0, p1, p2, p3] = curve;
    let (a, b, c) = (mid(p0, p1), mid(p1, p2), mid(p2, p3));
    let (ab, bc) = (mid(a, b), mid(b, c));
    let middle = mid(ab, bc);
    ([p0, a, ab, middle], [middle, bc, c, p3])
}

thread_local! {
    static MEASURED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many curves have had their length worked out ([`curve_length`]) on this thread. A
/// length costs hundreds of halvings, and only a dash pattern reads it: a fill, and a line
/// with no dashes, measure none.
pub fn curves_measured() -> u64 {
    MEASURED.with(std::cell::Cell::get)
}

/// How long a cubic is, to about a part in ten million: halved until its chord and the
/// polygon of its control points, which bracket the length between them, agree to that.
/// A dash is a few units long and a path at most tens of thousands of them, so that is a
/// small fraction of a dash however long the path.
fn curve_length(curve: [Pt; 4]) -> f64 {
    const DEEPEST: u32 = 28;
    const CLOSE: f64 = 1e-7;
    MEASURED.with(|count| count.set(count.get() + 1));
    let mut total = 0.0;
    let mut waiting = vec![(curve, 0u32)];
    while let Some((piece, depth)) = waiting.pop() {
        let [p0, p1, p2, p3] = piece;
        let chord = span(p0, p3);
        let polygon = span(p0, p1) + span(p1, p2) + span(p2, p3);
        if depth >= DEEPEST || polygon - chord <= CLOSE * polygon {
            total += (2.0 * chord + polygon) / 3.0;
            continue;
        }
        let (first, second) = halves(piece);
        waiting.push((second, depth + 1));
        waiting.push((first, depth + 1));
    }
    total
}

/// [`flatten`], keeping the path's true length along each chord.
pub fn flatten_measured(
    steps: impl IntoIterator<Item = Step>,
    m: [f64; 6],
    near: Rect,
) -> Vec<Measured> {
    flattened(steps, m, near, true)
}

/// The points of [`flatten`], and with `measured` the lengths between them; without, every
/// length is 0. The points are the same either way: no cut is decided by a length.
fn flattened(
    steps: impl IntoIterator<Item = Step>,
    m: [f64; 6],
    near: Rect,
    measured: bool,
) -> Vec<Measured> {
    const DEEPEST: u32 = 48;
    let span = |a: Pt, b: Pt| if measured { span(a, b) } else { 0.0 };
    let mut lines: Vec<Measured> = Vec::new();
    let mut at: Option<Pt> = None;
    for step in steps {
        match step {
            Step::Move(p) => {
                let p = through(m, p);
                lines.push(Measured::starting(p));
                at = Some(p);
            }
            Step::Line(p) => {
                let p = through(m, p);
                let length = at.map_or(0.0, |from| span(from, p));
                match lines.last_mut() {
                    Some(line) => line.to(p, length),
                    None => lines.push(Measured::starting(p)),
                }
                at = Some(p);
            }
            Step::Cubic(c1, c2, end) => {
                let (c1, c2, end) = (through(m, c1), through(m, c2), through(m, end));
                let Some(start) = at else {
                    lines.push(Measured::starting(end));
                    at = Some(end);
                    continue;
                };
                if lines.is_empty() {
                    lines.push(Measured::starting(start));
                }
                let line = lines.last_mut().expect("there is a line to add to");
                // The second half waits on the stack while the first is cut, so the
                // points come out in the order the curve runs.
                let mut waiting = vec![([start, c1, c2, end], 0u32)];
                while let Some((curve, depth)) = waiting.pop() {
                    let [p0, p1, p2, p3] = curve;
                    let bent = off_the_chord(p1, p0, p3).max(off_the_chord(p2, p0, p3));
                    if depth >= DEEPEST || bent <= FLATNESS_PX {
                        line.to(p3, span(p0, p3));
                        continue;
                    }
                    if !hull(&curve).overlaps(near) {
                        line.to(p3, if measured { curve_length(curve) } else { 0.0 });
                        continue;
                    }
                    let (first, second) = halves(curve);
                    waiting.push((second, depth + 1));
                    waiting.push((first, depth + 1));
                }
                at = Some(end);
            }
        }
    }
    lines
}

/// The stretch of the segment `a`–`b` that is inside `rect`, as two fractions of the way
/// along it (Liang–Barsky), or `None` when none of it is.
fn inside(a: Pt, b: Pt, rect: Rect) -> Option<(f64, f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (step, low, high) in [
        (dx, rect.min_x - a[0], rect.max_x - a[0]),
        (dy, rect.min_y - a[1], rect.max_y - a[1]),
    ] {
        if step == 0.0 {
            if low > 0.0 || high < 0.0 {
                return None;
            }
            continue;
        }
        let (enter, leave) = if step > 0.0 {
            (low / step, high / step)
        } else {
            (high / step, low / step)
        };
        from = from.max(enter);
        to = to.min(leave);
        if from > to {
            return None;
        }
    }
    Some((from, to))
}

/// The shortest a dash and its gap may be together, in device pixels, and still be walked
/// ([`dashed`]).
pub const FINEST_DASHES: f64 = 0.1;

/// The parts of `lines` a dash pattern leaves drawn, as polylines of their own: `pattern`
/// is dash, gap, dash, gap… in device pixels, begun afresh at the start of each line as a
/// canvas begins it at each subpath.
///
/// The pattern is walked along the path's true length, so a dash lands where the canvas
/// would put it however much of the path before it is far out of sight and was never cut
/// up ([`Measured`]). A stretch that cannot reach `near` is stepped over whole; what is
/// drawn of a dash that began before the view is the part from where the path comes near.
///
/// With a pattern that is not one — empty, or with nothing in it but zeros — every line
/// comes back whole. So does one whose dash and gap together are under [`FINEST_DASHES`]:
/// **that is an approximation**. A canvas would paint such a line as a paler one; here it
/// is solid. Nobody can see a dash a twentieth of a pixel long, and a view's width of them
/// is tens of thousands of pieces a frame.
pub fn dashed(lines: &[Measured], pattern: &[f64], near: Rect) -> Vec<Vec<Pt>> {
    let period: f64 = pattern.iter().sum();
    let usable = !pattern.is_empty()
        && pattern.iter().all(|part| part.is_finite() && *part >= 0.0)
        && period >= FINEST_DASHES;
    if !usable {
        return lines.iter().map(|line| line.points.clone()).collect();
    }
    // An odd count is laid out twice over, as a canvas does it: dash, gap, dash | gap…
    let pattern: Vec<f64> = if pattern.len() % 2 == 1 {
        pattern.iter().chain(pattern).copied().collect()
    } else {
        pattern.to_vec()
    };
    let period: f64 = pattern.iter().sum();
    // Where along the pattern a length falls: which part, and how far into it.
    let place = |length: f64| -> (usize, f64) {
        let mut into = length.rem_euclid(period);
        for (index, part) in pattern.iter().enumerate() {
            if into < *part {
                return (index, into);
            }
            into -= part;
        }
        (0, 0.0)
    };
    let mut out: Vec<Vec<Pt>> = Vec::new();
    for line in lines {
        let mut travelled = 0.0;
        let mut drawing: Option<Vec<Pt>> = None;
        for (pair, &length) in line.points.windows(2).zip(&line.lengths) {
            let (a, b) = (pair[0], pair[1]);
            // Only the stretch of it that comes near is walked: a straight side ten
            // million pixels long has a million dashes on it and the view sees two.
            let reach = if length > 0.0 {
                inside(a, b, near)
            } else {
                None
            };
            let Some((enters, leaves)) = reach else {
                // Out of sight, or of no length: the pattern moves on, nothing is drawn.
                out.extend(drawing.take());
                travelled += length.max(0.0);
                continue;
            };
            let along = |from_start: f64| -> Pt {
                let t = (from_start / length).clamp(0.0, 1.0);
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            let (mut done, until_here) = (enters * length, leaves * length);
            if done > 0.0 {
                // What was being drawn went out of sight before this stretch.
                out.extend(drawing.take());
            }
            // The pattern is asked where it is once, on coming into sight, and counted
            // through from there. Asked again after each part, a part that ended a
            // rounding error short of its end answered "a sliver left" — too little to
            // move by — and the rest of the stretch was never drawn.
            let (mut index, into) = place(travelled + done);
            let mut left = pattern[index] - into;
            // Parts in a row that were too short to move by. So far along a path that a
            // whole pattern is under what the arithmetic can tell apart, there is no dash
            // to place: the stretch is left as it stands rather than walked for ever.
            let mut stuck = 0;
            while done < until_here {
                let until = (done + left).min(until_here);
                let ends_here = done + left <= until_here;
                if index % 2 == 0 {
                    if until > done || drawing.is_some() {
                        let piece = drawing.get_or_insert_with(|| vec![along(done)]);
                        piece.push(along(until));
                    }
                    // The dash ends inside this stretch: the piece is whole.
                    if ends_here && until < until_here {
                        out.extend(drawing.take());
                    }
                } else if let Some(finished) = drawing.take() {
                    out.push(finished);
                }
                if !ends_here {
                    break;
                }
                stuck = if until > done { 0 } else { stuck + 1 };
                if stuck > pattern.len() {
                    break;
                }
                done = until;
                // On to the next part. The pattern has something in it that is longer
                // than nothing (`usable`), so this comes round to a part that moves.
                index = (index + 1) % pattern.len();
                left = pattern[index];
            }
            if until_here < length {
                // And it goes out of sight again before the segment ends.
                out.extend(drawing.take());
            }
            travelled += length;
        }
        out.extend(drawing.take());
    }
    out.retain(|piece| piece.len() >= 2);
    out
}

/// A closed outline as the painter smooths it (`path_data::smooth_closed_outline`): from
/// the first point, each next one is the control of a quadratic ending half way to the
/// one after — written here as the cubic that is the same curve, for [`flatten`].
pub fn smooth_closed_steps(outline: &[Pt]) -> Vec<Step> {
    smooth_closed_steps_cornered(outline, &[])
}

/// [`smooth_closed_steps`], straight through the points `corners` marks, as the painter
/// goes through them (`path_data::smooth_closed_corners_at`): a line into the corner and
/// a line out of it to the half-way point.
pub fn smooth_closed_steps_cornered(outline: &[Pt], corners: &[bool]) -> Vec<Step> {
    let Some(&first) = outline.first() else {
        return Vec::new();
    };
    let mut steps = Vec::with_capacity(outline.len() + 1);
    steps.push(Step::Move(first));
    let mut pen = first;
    for i in 1..outline.len() {
        let control = outline[i];
        let end = mid(control, outline[(i + 1) % outline.len()]);
        if corners.get(i).copied().unwrap_or(false) {
            steps.push(Step::Line(control));
            steps.push(Step::Line(end));
        } else {
            steps.push(quadratic(pen, control, end));
        }
        pen = end;
    }
    steps
}

/// What a round pen leaves (`render/sweep.rs`) as steps for [`flatten`].
pub fn sweep_steps(sweep: &crate::render::sweep::Sweep) -> Vec<Step> {
    use crate::render::sweep::SweepStep;
    let mut pen = sweep.from;
    let mut steps = vec![Step::Move(pen)];
    steps.extend(sweep.steps.iter().map(|step| match *step {
        SweepStep::Line(to) => {
            pen = to;
            Step::Line(to)
        }
        SweepStep::Curve(control, to) => quadratic(std::mem::replace(&mut pen, to), control, to),
    }));
    steps
}

/// The quadratic from `pen` through `control` to `end`, as the cubic that is the same
/// curve: each inner control two thirds of the way from its end to the one it had.
pub fn quadratic(pen: Pt, control: Pt, end: Pt) -> Step {
    let toward = |from: Pt| -> Pt {
        [
            from[0] + (control[0] - from[0]) * 2.0 / 3.0,
            from[1] + (control[1] - from[1]) * 2.0 / 3.0,
        ]
    };
    Step::Cubic(toward(pen), toward(end), end)
}

/// `polygon` clipped to `view`: Sutherland–Hodgman, one side of the view at a time.
///
/// The view is convex, which is all the method asks; the polygon may be any shape, and
/// one that crosses itself is clipped edge by edge like any other. Empty when nothing of
/// it is inside.
pub fn clip_polygon(polygon: &[Pt], view: Rect) -> Vec<Pt> {
    // Each side as (axis, bound, whether inside is below the bound).
    let sides = [
        (0, view.min_x, false),
        (0, view.max_x, true),
        (1, view.min_y, false),
        (1, view.max_y, true),
    ];
    let mut points = polygon.to_vec();
    for (axis, bound, below) in sides {
        if points.is_empty() {
            break;
        }
        let inside = |p: Pt| {
            if below {
                p[axis] <= bound
            } else {
                p[axis] >= bound
            }
        };
        let crossing = |a: Pt, b: Pt| -> Pt {
            let t = (bound - a[axis]) / (b[axis] - a[axis]);
            let mut p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            // Exactly on the side: the division above need not land there to the bit.
            p[axis] = bound;
            p
        };
        let mut kept = Vec::with_capacity(points.len() + 4);
        for (i, &current) in points.iter().enumerate() {
            let previous = points[(i + points.len() - 1) % points.len()];
            match (inside(previous), inside(current)) {
                (true, true) => kept.push(current),
                (true, false) => kept.push(crossing(previous, current)),
                (false, true) => {
                    kept.push(crossing(previous, current));
                    kept.push(current);
                }
                (false, false) => {}
            }
        }
        points = kept;
    }
    if points.len() < 3 {
        points.clear();
    }
    points
}

fn signed_area(polygon: &[Pt]) -> f64 {
    let mut twice = 0.0;
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    twice / 2.0
}

/// The canvas's default `miterLimit`: past it a corner is cut off flat.
const MITER_LIMIT: f64 = 10.0;

/// The stroke of `lines` at `width`, as polygons clipped to `view`, all wound the same
/// way — filled together with the nonzero rule they are one shape, with no part painted
/// twice.
///
/// Each segment is the rectangle `width` across it, and each corner the wedge that closes
/// the gap on its outer side: out to the point the two edges meet at (a mitre, the
/// canvas's default join) unless that is further than the canvas's own limit, where the
/// corner is cut flat. Ends are square, the canvas's default cap.
///
/// A segment is skipped when its rectangle cannot reach the view, so a stroke two million
/// pixels wide costs what crosses the window in it.
pub fn stroke_polygons(lines: &[Vec<Pt>], width: f64, view: Rect) -> Vec<Vec<Pt>> {
    let half = width / 2.0;
    let mut out = Vec::new();
    if !(half.is_finite() && half > 0.0) {
        return out;
    }
    let mut keep = |mut polygon: Vec<Pt>| {
        if !hull(&polygon).overlaps(view) {
            return;
        }
        // One winding for all of them: the nonzero rule then adds, never cancels.
        if signed_area(&polygon) < 0.0 {
            polygon.reverse();
        }
        let clipped = clip_polygon(&polygon, view);
        if !clipped.is_empty() {
            out.push(clipped);
        }
    };
    // The unit normal to the left of a segment, scaled to half the width.
    let normal = |a: Pt, b: Pt| -> Option<Pt> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        // Worked out either way and thrown away for a segment of no length: a division
        // by nothing is a number nobody reads.
        (length > f64::EPSILON).then_some([-dy / length * half, dx / length * half])
    };
    for line in lines {
        let mut before: Option<(Pt, Pt)> = None;
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let Some(n) = normal(a, b) else {
                continue;
            };
            keep(vec![
                [a[0] + n[0], a[1] + n[1]],
                [b[0] + n[0], b[1] + n[1]],
                [b[0] - n[0], b[1] - n[1]],
                [a[0] - n[0], a[1] - n[1]],
            ]);
            if let Some((from, n0)) = before {
                // Which way the path turns at `a`: the gap is on the other side.
                let turn = (a[0] - from[0]) * (b[1] - a[1]) - (a[1] - from[1]) * (b[0] - a[0]);
                if turn != 0.0 {
                    let side = if turn > 0.0 { -1.0 } else { 1.0 };
                    let o0 = [a[0] + side * n0[0], a[1] + side * n0[1]];
                    let o1 = [a[0] + side * n[0], a[1] + side * n[1]];
                    // `h² + n0·n` is `2h²cos²(θ/2)`: the mitre is `1 / cos(θ/2)` halves long.
                    let cos2 = (half * half + n0[0] * n[0] + n0[1] * n[1]) / (2.0 * half * half);
                    if cos2 > 1.0 / (MITER_LIMIT * MITER_LIMIT) {
                        let reach = 1.0 / (2.0 * cos2);
                        let tip = [
                            a[0] + side * (n0[0] + n[0]) * reach,
                            a[1] + side * (n0[1] + n[1]) * reach,
                        ];
                        keep(vec![a, o0, tip, o1]);
                    } else {
                        keep(vec![a, o0, o1]);
                    }
                }
            }
            before = Some((a, n));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rect = Rect {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 1000.0,
        max_y: 800.0,
    };
    const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    /// Whether `p` is inside any of `polygons`: what the nonzero fill of them paints.
    fn painted(polygons: &[Vec<Pt>], p: Pt) -> bool {
        polygons.iter().any(|polygon| {
            let mut winding = 0i32;
            for (i, a) in polygon.iter().enumerate() {
                let b = polygon[(i + 1) % polygon.len()];
                let left = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
                if a[1] <= p[1] && b[1] > p[1] && left > 0.0 {
                    winding += 1;
                } else if a[1] > p[1] && b[1] <= p[1] && left < 0.0 {
                    winding -= 1;
                }
            }
            winding != 0
        })
    }

    fn inside_the_view(polygons: &[Vec<Pt>]) {
        for polygon in polygons {
            for p in polygon {
                assert!(
                    (VIEW.min_x..=VIEW.max_x).contains(&p[0])
                        && (VIEW.min_y..=VIEW.max_y).contains(&p[1]),
                    "{p:?} was handed to the canvas from outside the view"
                );
            }
        }
    }

    #[test]
    fn a_curve_that_goes_nowhere_near_the_view_is_one_chord() {
        // A billion pixels long, a million above the view.
        let far = [
            Step::Move([-5e8, -1e6]),
            Step::Cubic([-2e8, -3e8], [2e8, -3e8], [5e8, -1e6]),
        ];
        let lines = flatten(far, IDENTITY, VIEW.grown(10.0));
        assert_eq!(lines, vec![vec![[-5e8, -1e6], [5e8, -1e6]]]);
    }

    #[test]
    fn a_curve_through_the_view_is_followed_to_a_fifth_of_a_pixel_there() {
        // An arc of a circle a billion pixels across, through the middle of the view:
        // the cubic for a quarter turn about (500, 400 + r).
        let r = 5e8;
        let k = 0.552_284_749_830_793_6 * r;
        let centre = [500.0, 400.0 + r];
        let arc = [
            Step::Move([centre[0] - r, centre[1]]),
            Step::Cubic(
                [centre[0] - r, centre[1] - k],
                [centre[0] - k, centre[1] - r],
                [centre[0], centre[1] - r],
            ),
            Step::Cubic(
                [centre[0] + k, centre[1] - r],
                [centre[0] + r, centre[1] - k],
                [centre[0] + r, centre[1]],
            ),
        ];
        let lines = flatten(arc, IDENTITY, VIEW.grown(10.0));
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert!(
            line.len() < 400,
            "{} points for one arc: it was cut where nothing can be seen",
            line.len()
        );
        // And it is where the arc is: over the middle of the view, the polyline is at
        // the arc's top, level with it, to well under a pixel.
        let across = line
            .windows(2)
            .find(|pair| pair[0][0] <= 500.0 && pair[1][0] >= 500.0)
            .expect("the arc crosses the middle of the view");
        let (a, b) = (across[0], across[1]);
        let t = (500.0 - a[0]) / (b[0] - a[0]);
        let y = a[1] + (b[1] - a[1]) * t;
        assert!((y - 400.0).abs() < 0.5, "the arc is drawn at {y} there");
        // The chord that crosses the view is as long as the flatness lets it be — tens of
        // thousands of pixels on a circle this size, far wider than the view — and no
        // longer. The pieces either side of it, which the view never sees, are longer.
        let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
        let sag = chord * chord / (8.0 * r);
        assert!(
            sag <= FLATNESS_PX * 1.5,
            "a chord of {chord}px sags {sag}px"
        );
    }

    #[test]
    fn a_fill_is_clipped_to_the_view() {
        let whole = [[-1e9, -1e9], [1e9, -1e9], [1e9, 1e9], [-1e9, 1e9]];
        let clipped = clip_polygon(&whole, VIEW);
        assert_eq!(signed_area(&clipped).abs(), 1000.0 * 800.0);
        inside_the_view(std::slice::from_ref(&clipped));

        let beside = [
            [2000.0, 0.0],
            [3000.0, 0.0],
            [3000.0, 800.0],
            [2000.0, 800.0],
        ];
        assert!(clip_polygon(&beside, VIEW).is_empty());

        // Half of it, by a side that runs through the view on a slant.
        let slant = [[-1e7, -1e7], [1e7, 1e7], [-1e7, 1e7]];
        let half = clip_polygon(&slant, VIEW);
        inside_the_view(std::slice::from_ref(&half));
        assert!(painted(std::slice::from_ref(&half), [100.0, 700.0]));
        assert!(!painted(std::slice::from_ref(&half), [900.0, 100.0]));
    }

    #[test]
    fn a_stroke_wider_than_the_view_is_the_view_where_it_covers_it() {
        // A line through the view, two million pixels wide: the view is inside its ink.
        let line = vec![vec![[-1e9, 300.0], [1e9, 420.0]]];
        let ink = stroke_polygons(&line, 2e6, VIEW);
        inside_the_view(&ink);
        for p in [[1.0, 1.0], [999.0, 799.0], [500.0, 400.0], [3.0, 790.0]] {
            assert!(
                painted(&ink, p),
                "{p:?} is inside the stroke and was not painted"
            );
        }
        // And one whose edge crosses the view: ink one side of it, paper the other.
        let edge = vec![vec![[-1e9, 400.0 + 1e6], [1e9, 400.0 + 1e6]]];
        let band = stroke_polygons(&edge, 2e6, VIEW);
        inside_the_view(&band);
        assert!(painted(&band, [500.0, 401.0]));
        assert!(!painted(&band, [500.0, 399.0]));
    }

    #[test]
    fn a_stroke_that_misses_the_view_is_nothing() {
        let line = vec![vec![[-1e9, -500.0], [1e9, -500.0]]];
        assert!(stroke_polygons(&line, 40.0, VIEW).is_empty());
    }

    #[test]
    fn a_corner_is_closed_out_to_its_point() {
        // A right angle in the middle of the view, 40 wide: the square at the outside of
        // the corner is ink, as a mitre makes it, and nothing beyond it is.
        let corner = vec![vec![[200.0, 600.0], [200.0, 300.0], [700.0, 300.0]]];
        let ink = stroke_polygons(&corner, 40.0, VIEW);
        inside_the_view(&ink);
        assert!(
            painted(&ink, [185.0, 285.0]),
            "the outside of the corner is open"
        );
        assert!(painted(&ink, [215.0, 315.0]), "the inside of the corner");
        assert!(painted(&ink, [200.0, 450.0]) && painted(&ink, [450.0, 300.0]));
        assert!(
            !painted(&ink, [175.0, 275.0]),
            "ink past the corner's point"
        );
        assert!(!painted(&ink, [300.0, 400.0]), "ink inside the angle");
        // A hairpin is past the limit and is cut flat: no spike a hundred widths long.
        let hairpin = vec![vec![[100.0, 400.0], [500.0, 400.0], [100.0, 404.0]]];
        let ink = stroke_polygons(&hairpin, 40.0, VIEW);
        assert!(!painted(&ink, [700.0, 402.0]), "a hairpin's mitre ran away");
        assert!(
            !painted(&ink, [505.0, 402.0]),
            "cut flat, it ends at the turn"
        );
        assert!(painted(&ink, [495.0, 402.0]));
    }

    #[test]
    fn every_piece_is_wound_the_same_way() {
        // Drawn one way and then back: with mixed winding the nonzero rule would leave a
        // hole where the two passes overlap, which is every rough stroke there is.
        let there_and_back = vec![
            vec![[100.0, 100.0], [900.0, 500.0]],
            vec![[900.0, 505.0], [100.0, 105.0]],
        ];
        let ink = stroke_polygons(&there_and_back, 30.0, VIEW);
        assert!(ink.iter().all(|polygon| signed_area(polygon) > 0.0));
        assert!(painted(&ink, [500.0, 302.0]));
    }

    #[test]
    fn a_dashed_line_is_its_dashes_and_nothing_between() {
        let line = flatten_measured(
            [Step::Move([0.0, 400.0]), Step::Line([1000.0, 400.0])],
            IDENTITY,
            VIEW.grown(10.0),
        );
        assert_eq!(line[0].lengths, vec![1000.0]);
        let pieces = dashed(&line, &[100.0, 50.0], VIEW.grown(10.0));
        let spans: Vec<(f64, f64)> = pieces
            .iter()
            .map(|piece| (piece[0][0], piece[piece.len() - 1][0]))
            .collect();
        assert_eq!(
            spans,
            vec![
                (0.0, 100.0),
                (150.0, 250.0),
                (300.0, 400.0),
                (450.0, 550.0),
                (600.0, 700.0),
                (750.0, 850.0),
                (900.0, 1000.0),
            ]
        );
        // Three parts are laid out twice over: dash, gap, dash, then gap, dash, gap.
        let odd = dashed(&line, &[100.0, 50.0, 30.0], VIEW.grown(10.0));
        let spans: Vec<(f64, f64)> = odd.iter().map(|p| (p[0][0], p[p.len() - 1][0])).collect();
        assert_eq!(&spans[..3], &[(0.0, 100.0), (150.0, 180.0), (280.0, 330.0)]);
        // And what is no pattern leaves the line whole, as does one too fine to be seen.
        for none in [&[][..], &[0.0, 0.0], &[f64::NAN, 4.0], &[0.04, 0.05]] {
            assert_eq!(dashed(&line, none, VIEW), vec![line[0].points.clone()]);
        }
    }

    /// Found in review of the change that added this file: the walk asked the pattern
    /// where it was after every part, and where a part ended on a rounding error short of
    /// its end the answer was "a sliver left", too small to move by — and the rest of the
    /// stretch was dropped. A 2,000-unit dashed line at 1010% lost its dashes past 444px.
    #[test]
    fn every_dash_in_sight_is_drawn_whatever_the_pattern_rounds_to() {
        for tenths in 10..=300 {
            let scale = f64::from(tenths) / 10.0;
            let (dash, gap) = (8.0 * scale, 10.0 * scale);
            let line = flatten_measured(
                [
                    Step::Move([0.0, 400.0]),
                    Step::Line([2000.0 * scale, 400.0]),
                ],
                IDENTITY,
                VIEW.grown(10.0),
            );
            let pieces = dashed(&line, &[dash, gap], VIEW.grown(10.0));
            // What is in sight of it: from its start to the right edge of `near`.
            let in_sight = (2000.0 * scale).min(1010.0);
            let expected: Vec<(f64, f64)> = (0..)
                .map(|k| f64::from(k) * (dash + gap))
                .take_while(|start| *start < in_sight - 1e-6)
                .map(|start| (start, (start + dash).min(in_sight)))
                .collect();
            assert_eq!(pieces.len(), expected.len(), "at {scale}: {pieces:?}");
            for (piece, (from, to)) in pieces.iter().zip(&expected) {
                let (first, last) = (piece[0][0], piece[piece.len() - 1][0]);
                assert!(
                    (first - from).abs() < 1e-6 && (last - to).abs() < 1e-6,
                    "at {scale}: a dash from {first} to {last}, not {from} to {to}"
                );
            }
        }
    }

    /// Four thousand million million pixels along, two numbers half a pixel apart are
    /// the same number, and a pattern finer than that has no part long enough to move by.
    #[test]
    fn a_pattern_finer_than_the_arithmetic_is_given_up_not_walked_for_ever() {
        let line = flatten_measured(
            [Step::Move([-4e15, 400.0]), Step::Line([4e15, 400.0])],
            IDENTITY,
            VIEW.grown(10.0),
        );
        let pieces = dashed(&line, &[0.06, 0.06], VIEW.grown(10.0));
        assert!(pieces.len() < 100_000, "{} pieces", pieces.len());
    }

    /// Found in review: flatness was measured to the line through the ends, and control
    /// points on that line but past an end are on it too — so a curve that runs on past
    /// where it finishes and comes back was taken for its chord, and the part past the
    /// end was never drawn. A rounded line through three points in a row makes one.
    #[test]
    fn a_curve_that_runs_past_its_end_and_back_is_followed_there() {
        let line = flatten(
            [
                Step::Move([0.0, 400.0]),
                Step::Cubic([300.0, 400.0], [300.0, 400.0], [100.0, 400.0]),
            ],
            IDENTITY,
            VIEW,
        );
        let furthest = line[0].iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        // 900t(1 - t) + 100t^3 is at its most a little under 240.
        assert!(furthest > 235.0, "it went no further than {furthest}");
        assert_eq!(line[0].last(), Some(&[100.0, 400.0]));
    }

    #[test]
    fn a_dash_runs_on_across_a_bend_as_one_piece() {
        let bend = flatten_measured(
            [
                Step::Move([100.0, 100.0]),
                Step::Line([160.0, 100.0]),
                Step::Line([160.0, 200.0]),
            ],
            IDENTITY,
            VIEW.grown(10.0),
        );
        let pieces = dashed(&bend, &[100.0, 20.0], VIEW.grown(10.0));
        assert_eq!(
            pieces,
            vec![
                vec![[100.0, 100.0], [160.0, 100.0], [160.0, 140.0]],
                vec![[160.0, 160.0], [160.0, 200.0]],
            ]
        );
    }

    #[test]
    fn a_dash_is_where_the_whole_path_puts_it_however_far_the_path_began() {
        // A line a billion pixels long that the view sees a thousand of, dashed in
        // stretches far longer than the view: the view is inside one dash, or one gap,
        // and which is decided by everything before it.
        let far = |start: f64| {
            flatten_measured(
                [Step::Move([start, 400.0]), Step::Line([1e9, 400.0])],
                IDENTITY,
                VIEW.grown(10.0),
            )
        };
        let pattern = [800_000.0, 400_000.0];
        // From -1,200,000,000 the view is 1000 periods on: at the start of a dash.
        let on = dashed(&far(-1.2e9), &pattern, VIEW.grown(10.0));
        assert_eq!(
            on.len(),
            1,
            "one dash, and only the part of it near the view"
        );
        assert!(on[0][0][0] <= 0.0 && on[0][0][0] >= -11.0);
        assert!(on[0][1][0] >= 1000.0 && on[0][1][0] <= 1011.0);
        // From 900,000 further back it is 100,000 into a gap.
        let off = dashed(&far(-1.2e9 - 900_000.0), &pattern, VIEW.grown(10.0));
        assert!(
            off.iter()
                .all(|piece| piece.iter().all(|p| !(0.0..=1000.0).contains(&p[0]))),
            "ink in the view, which is inside a gap: {off:?}"
        );
    }

    #[test]
    fn a_curve_taken_in_one_chord_is_still_as_long_as_it_is() {
        // A half circle of radius a million, out of sight: one chord two million long,
        // and a length of pi times the radius.
        let r = 1e6;
        let k = 0.552_284_749_830_793_6 * r;
        let arc = [
            Step::Move([1e8 - r, 1e8]),
            Step::Cubic([1e8 - r, 1e8 - k], [1e8 - k, 1e8 - r], [1e8, 1e8 - r]),
            Step::Cubic([1e8 + k, 1e8 - r], [1e8 + r, 1e8 - k], [1e8 + r, 1e8]),
        ];
        let lines = flatten_measured(arc, IDENTITY, VIEW.grown(10.0));
        assert_eq!(lines[0].points.len(), 3, "each quarter in one chord");
        let length: f64 = lines[0].lengths.iter().sum();
        // A cubic's quarter circle is 0.03% off a true one, and no more.
        assert!(
            (length / (std::f64::consts::PI * r) - 1.0).abs() < 4e-4,
            "a half circle of radius {r} measured {length}"
        );
        // To a part in a million of the cubic itself, measured the slow way.
        let slow = |c: [Pt; 4]| -> f64 {
            let at = |t: f64| -> Pt {
                let u = 1.0 - t;
                [
                    u * u * u * c[0][0]
                        + 3.0 * u * u * t * c[1][0]
                        + 3.0 * u * t * t * c[2][0]
                        + t * t * t * c[3][0],
                    u * u * u * c[0][1]
                        + 3.0 * u * u * t * c[1][1]
                        + 3.0 * u * t * t * c[2][1]
                        + t * t * t * c[3][1],
                ]
            };
            (1..=2_000_000)
                .map(|i| span(at(f64::from(i - 1) / 2e6), at(f64::from(i) / 2e6)))
                .sum()
        };
        let quarter = [
            [1e8 - r, 1e8],
            [1e8 - r, 1e8 - k],
            [1e8 - k, 1e8 - r],
            [1e8, 1e8 - r],
        ];
        let truth = slow(quarter);
        assert!(
            (curve_length(quarter) / truth - 1.0).abs() < 1e-6,
            "{} against {truth}",
            curve_length(quarter)
        );
    }

    /// A thousand bent curves a long way from the view, as the outline of a pen stroke drawn
    /// far out and looked at from near is.
    fn far_curves() -> Vec<Step> {
        let mut steps = vec![Step::Move([1e6, 1e6])];
        for i in 0..1000 {
            let x = 1e6 + f64::from(i) * 100.0;
            steps.push(Step::Cubic(
                [x + 30.0, 1e6 + 80.0],
                [x + 70.0, 1e6 - 80.0],
                [x + 100.0, 1e6],
            ));
        }
        steps
    }

    #[test]
    fn a_fill_measures_no_curve_and_has_the_points_of_a_measured_line() {
        let before = curves_measured();
        let measured = flatten_measured(far_curves(), IDENTITY, VIEW);
        let lengths = curves_measured() - before;
        assert_eq!(lengths, 1000, "setup: every curve is far off, and measured");

        let before = curves_measured();
        let outlines = flatten(far_curves(), IDENTITY, VIEW);
        assert_eq!(curves_measured() - before, 0, "a fill reads no length");
        let points: Vec<Vec<Pt>> = measured.into_iter().map(|line| line.points).collect();
        assert_eq!(outlines, points, "the same points, measured or not");
    }

    #[test]
    fn a_smoothed_outline_is_the_curve_the_painter_draws() {
        // The quadratic through (10, 0) with control (10, 10) ending at (5, 10) — the
        // midpoint to the next — passes through its own middle at t = 1/2.
        let outline = [[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let steps = smooth_closed_steps(&outline);
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0], Step::Move([10.0, 0.0]));
        let Step::Cubic(c1, c2, end) = steps[1] else {
            panic!("a curve");
        };
        assert_eq!(end, [5.0, 10.0]);
        // B(1/2) of the quadratic: (P0 + 2C + P2) / 4.
        let quadratic = [(10.0 + 20.0 + 5.0) / 4.0, (0.0 + 20.0 + 10.0) / 4.0];
        let cubic = [
            (10.0 + 3.0 * c1[0] + 3.0 * c2[0] + end[0]) / 8.0,
            (0.0 + 3.0 * c1[1] + 3.0 * c2[1] + end[1]) / 8.0,
        ];
        assert!((quadratic[0] - cubic[0]).abs() < 1e-12 && (quadratic[1] - cubic[1]).abs() < 1e-12);
        assert!(smooth_closed_steps(&[]).is_empty());
    }

    #[test]
    fn a_transform_carries_local_points_to_the_device() {
        // Ten thousand times, with the origin far off the canvas: the sum cancels and
        // what is left is exact to well under a pixel.
        let m = [1e4, 0.0, 0.0, 1e4, -3_004_580.0, -1_996_000.0];
        let p = through(m, [300.5, 200.0]);
        assert!((p[0] - 420.0).abs() < 1e-6 && (p[1] - 4000.0).abs() < 1e-6);
    }
}
