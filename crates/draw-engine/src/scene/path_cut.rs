//! Taking a piece out of a path: what is left of a stroke when a round eraser is swept
//! across it.
//!
//! Pure geometry, in world space, and no element in sight. A [`PathPiece`] is a run of
//! points and how it is drawn through them; a [`Capsule`] is one segment of a sweep with
//! the eraser's reach around it. [`cut_path`] answers with the pieces that survive.
//!
//! It is split in two on purpose. [`kept_ranges`] says *where* along the path the
//! survivors are, and [`split_ranges`] builds pieces from ranges — so a tool that already
//! knows where to cut (a knife at the places it crossed, a trim between two crossings)
//! uses the second half without the first.

use crate::camera::{Point, WorldBounds};
use crate::math::{bezier_point, catmull_rom_cubics, CURVE_TIGHTNESS};
use crate::scene::geometry::{clip_segment, distance_to_segment};

/// How many straight chords stand in for each span of a curved path.
///
/// The same sixteen the hit test cuts a curve into (`CURVE_HIT_PIECES` in `geometry.rs`),
/// so a path is cut exactly where it can be clicked.
///
/// ponytail: a curve is located on its chords, not on the curve. A chord strays from the
/// curve by well under a pixel for anything a person drew, so the cut lands that far from
/// where the ring crossed the ink.
pub const CHORDS_PER_SPAN: usize = 16;

/// Two positions along a path closer than this are the same position.
const SAME_PLACE: f64 = 1e-9;

/// One segment of a sweep, and everything within `radius` of it: a stadium.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub a: Point,
    pub b: Point,
    pub radius: f64,
}

impl Capsule {
    /// `[min_x, min_y, max_x, max_y]`.
    pub fn bounds(&self) -> [f64; 4] {
        [
            self.a.x.min(self.b.x) - self.radius,
            self.a.y.min(self.b.y) - self.radius,
            self.a.x.max(self.b.x) + self.radius,
            self.a.y.max(self.b.y) + self.radius,
        ]
    }

    pub fn contains(&self, p: Point) -> bool {
        distance_to_segment(p.x, p.y, self.a.x, self.a.y, self.b.x, self.b.y) <= self.radius
    }

    /// The part of the segment `p`→`q` that is inside, as a pair of parameters along it
    /// (0 at `p`, 1 at `q`), or `None` when none of it is.
    ///
    /// Exact, and one interval at most: a capsule is convex, so a line enters it once and
    /// leaves it once. It is the union of two discs and the rectangle between them, and
    /// the interval is the hull of what the segment spends in each.
    pub fn clip_segment(&self, p: Point, q: Point) -> Option<(f64, f64)> {
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        if dx * dx + dy * dy <= f64::EPSILON {
            return self.contains(p).then_some((0.0, 1.0));
        }
        let mut hull: Option<(f64, f64)> = None;
        let mut take = |part: Option<(f64, f64)>| {
            if let Some((from, to)) = part {
                hull = Some(match hull {
                    Some((lo, hi)) => (lo.min(from), hi.max(to)),
                    None => (from, to),
                });
            }
        };
        take(clip_to_disc(p, q, self.a, self.radius));
        take(clip_to_disc(p, q, self.b, self.radius));
        take(self.clip_to_band(p, q));
        hull
    }

    /// The capsule's own axes: how long its segment is, the unit vector along it, and
    /// the unit vector across. A dab — a capsule of no length — is given the x axis.
    fn axes(&self) -> (f64, (f64, f64), (f64, f64)) {
        let (ax, ay) = (self.b.x - self.a.x, self.b.y - self.a.y);
        let length = ax.hypot(ay);
        if length <= f64::EPSILON {
            return (0.0, (1.0, 0.0), (0.0, 1.0));
        }
        let (ux, uy) = (ax / length, ay / length);
        (length, (ux, uy), (-uy, ux))
    }

    /// How long the capsule's edge is: its two straight sides and its two round ends.
    pub fn perimeter(&self) -> f64 {
        2.0 * self.axes().0 + std::f64::consts::TAU * self.radius
    }

    /// Where the four parts of the edge meet, as distances along it: the first side ends,
    /// the far cap ends, the second side ends, and the near cap ends back at the start.
    fn joints(&self) -> [f64; 4] {
        let length = self.axes().0;
        let cap = std::f64::consts::PI * self.radius;
        [
            length,
            length + cap,
            2.0 * length + cap,
            2.0 * length + 2.0 * cap,
        ]
    }

    /// The point `distance` along the capsule's edge, measured from the start of its
    /// first side and going round by the far end.
    ///
    /// The edge is one closed walk: along the side to the left of `a`→`b`, round `b`,
    /// back along the other side, round `a`. A place on it is one number, which is what
    /// lets the places where a shape's outline crosses it be put in order.
    pub fn edge_point(&self, distance: f64) -> Point {
        let (_, (ux, uy), (nx, ny)) = self.axes();
        let r = self.radius;
        let [side, far_cap, back, _] = self.joints();
        let s = distance.rem_euclid(self.perimeter());
        // Round an end: from the first side's normal, through the direction pointing
        // away from the other end, to the opposite normal.
        let round = |centre: Point, turn: f64, sign: f64| Point {
            x: centre.x + sign * r * (nx * turn.cos() + ux * turn.sin()),
            y: centre.y + sign * r * (ny * turn.cos() + uy * turn.sin()),
        };
        if s < side {
            Point {
                x: self.a.x + nx * r + ux * s,
                y: self.a.y + ny * r + uy * s,
            }
        } else if s < far_cap {
            round(self.b, (s - side) / r, 1.0)
        } else if s < back {
            let t = s - far_cap;
            Point {
                x: self.b.x - nx * r - ux * t,
                y: self.b.y - ny * r - uy * t,
            }
        } else {
            round(self.a, (s - back) / r, -1.0)
        }
    }

    /// How far along the edge the place nearest `p` is: the inverse of
    /// [`Self::edge_point`] for a point on the edge, and a sound answer for one a
    /// rounding error off it.
    pub fn edge_distance(&self, p: Point) -> f64 {
        let (length, (ux, uy), (nx, ny)) = self.axes();
        let r = self.radius;
        let [side, far_cap, back, _] = self.joints();
        let (rx, ry) = (p.x - self.a.x, p.y - self.a.y);
        let along = rx * ux + ry * uy;
        let across = rx * nx + ry * ny;
        if along > length {
            let (bx, by) = (p.x - self.b.x, p.y - self.b.y);
            let turn = (bx * ux + by * uy).atan2(bx * nx + by * ny);
            side + r * turn.clamp(0.0, std::f64::consts::PI)
        } else if along < 0.0 {
            let turn = (-along).atan2(-across);
            back + r * turn.clamp(0.0, std::f64::consts::PI)
        } else if across >= 0.0 {
            along
        } else {
            far_cap + (length - along)
        }
    }

    /// The places along the edge a polygon standing in for it has corners at: where its
    /// parts meet, and round each end as many more as keep the chord between two of them
    /// within `max_error` of the arc. In order, each less than the perimeter.
    fn edge_stops(&self, max_error: f64) -> Vec<f64> {
        let r = self.radius;
        let [side, far_cap, back, _] = self.joints();
        // A chord's sagitta is r(1 - cos(step / 2)).
        let step = if r <= max_error {
            std::f64::consts::FRAC_PI_2
        } else {
            (2.0 * (1.0 - max_error / r).acos()).clamp(0.05, std::f64::consts::FRAC_PI_2)
        };
        let chords = (std::f64::consts::PI / step).ceil().max(2.0);
        let mut stops = vec![0.0];
        let cap = |from: f64, stops: &mut Vec<f64>| {
            for chord in 1..chords as usize {
                stops.push(from + std::f64::consts::PI * r * chord as f64 / chords);
            }
        };
        if side > SAME_PLACE {
            stops.push(side);
        }
        cap(side, &mut stops);
        stops.push(far_cap);
        if back - far_cap > SAME_PLACE {
            stops.push(back);
        }
        cap(back, &mut stops);
        stops
    }

    /// The capsule's edge as a polygon, corners in the order [`Self::edge_point`] walks
    /// them, the last not repeating the first.
    ///
    /// ponytail: the polygon is inscribed — its corners are on the edge and its chords
    /// cut inside the round ends by up to `max_error`. What is carved with it keeps a
    /// sliver that thin of what the true round end would have taken.
    pub fn ring(&self, max_error: f64) -> Vec<Point> {
        self.edge_stops(max_error)
            .into_iter()
            .map(|stop| self.edge_point(stop))
            .collect()
    }

    /// The corners of that polygon passed on the way from `from` along the edge, going
    /// `forward` (the way [`Self::edge_point`] walks) or back, for `travel` — neither end
    /// included.
    pub fn edge_between(
        &self,
        from: f64,
        travel: f64,
        forward: bool,
        max_error: f64,
    ) -> Vec<Point> {
        let around = self.perimeter();
        let mut passed: Vec<(f64, f64)> = self
            .edge_stops(max_error)
            .into_iter()
            .map(|stop| {
                let ahead = if forward { stop - from } else { from - stop };
                (ahead.rem_euclid(around), stop)
            })
            .filter(|(ahead, _)| *ahead > SAME_PLACE && *ahead < travel - SAME_PLACE)
            .collect();
        passed.sort_by(|a, b| a.0.total_cmp(&b.0));
        passed
            .into_iter()
            .map(|(_, stop)| self.edge_point(stop))
            .collect()
    }

    /// The part of `p`→`q` inside the rectangle between the two ends: within `radius` of
    /// the axis, and between the ends along it. Liang–Barsky on the capsule's own axes.
    fn clip_to_band(&self, p: Point, q: Point) -> Option<(f64, f64)> {
        let (ax, ay) = (self.b.x - self.a.x, self.b.y - self.a.y);
        let length = ax.hypot(ay);
        if length <= f64::EPSILON {
            return None;
        }
        let (ux, uy) = (ax / length, ay / length);
        let along = |point: Point| (point.x - self.a.x) * ux + (point.y - self.a.y) * uy;
        let across = |point: Point| (point.y - self.a.y) * ux - (point.x - self.a.x) * uy;
        let mut range = (0.0_f64, 1.0_f64);
        for (from, to, low, high) in [
            (along(p), along(q), 0.0, length),
            (across(p), across(q), -self.radius, self.radius),
        ] {
            let step = to - from;
            if step.abs() <= f64::EPSILON {
                if from < low || from > high {
                    return None;
                }
                continue;
            }
            let (enter, leave) = ((low - from) / step, (high - from) / step);
            let (enter, leave) = if enter <= leave {
                (enter, leave)
            } else {
                (leave, enter)
            };
            range = (range.0.max(enter), range.1.min(leave));
            if range.0 > range.1 {
                return None;
            }
        }
        Some(range)
    }
}

/// The part of `p`→`q` inside the disc at `centre`, as parameters along the segment.
fn clip_to_disc(p: Point, q: Point, centre: Point, radius: f64) -> Option<(f64, f64)> {
    let (dx, dy) = (q.x - p.x, q.y - p.y);
    let (fx, fy) = (p.x - centre.x, p.y - centre.y);
    let a = dx * dx + dy * dy;
    let b = 2.0 * (fx * dx + fy * dy);
    let c = fx * fx + fy * fy - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let (enter, leave) = ((-b - root) / (2.0 * a), (-b + root) / (2.0 * a));
    let (enter, leave) = (enter.max(0.0), leave.min(1.0));
    (enter <= leave).then_some((enter, leave))
}

/// A run of points in world space, and how a path is drawn through them.
#[derive(Clone, Debug, PartialEq)]
pub struct PathPiece {
    pub points: Vec<Point>,
    /// How hard the pen pressed at each point, for a freehand stroke that carries its own
    /// width (`DrawElement::pressures`): one for each point, or empty. A piece cut from
    /// this one has its own in step with its points — at a new end, the pressure that far
    /// between the two samples the cut fell between ([`split_ranges`]).
    pub pressures: Vec<f64>,
    /// Drawn as the Catmull-Rom curve through the points rather than straight between
    /// them — a line or arrow with round edges.
    pub smooth: bool,
    /// The last point is the first again and the path is one loop: a polygon.
    pub closed: bool,
    /// Still begins where the path it was cut from began. What was attached to that end —
    /// an arrow's binding, its head — belongs to the piece that has it.
    pub has_start: bool,
    /// Still ends where the path it was cut from ended.
    pub has_end: bool,
}

impl PathPiece {
    /// A whole path, uncut: both of its own ends.
    pub fn whole(points: Vec<Point>, smooth: bool, closed: bool) -> Self {
        Self {
            points,
            pressures: Vec::new(),
            smooth,
            closed,
            has_start: true,
            has_end: true,
        }
    }

    /// This path with how hard the pen pressed at each of its points. Taken only when
    /// there is one for each point and the path runs straight between them — a curve is
    /// cut along chords that are not its points, and nothing that curves is pressed.
    #[must_use]
    pub fn pressed(mut self, pressures: &[f64]) -> Self {
        if !self.smooth && pressures.len() == self.points.len() {
            self.pressures = pressures.to_vec();
        }
        self
    }

    /// `[min_x, min_y, max_x, max_y]` of the path as drawn: a curve bulges past its own
    /// points, so a curve is measured along its chords.
    pub fn bounds(&self) -> [f64; 4] {
        let (flat, _) = self.flattened();
        flat.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |[min_x, min_y, max_x, max_y], p| {
                [
                    min_x.min(p.x),
                    min_y.min(p.y),
                    max_x.max(p.x),
                    max_y.max(p.y),
                ]
            },
        )
    }

    /// The path as it is drawn, cut into straight chords, and how many chords each span
    /// between two points became.
    pub fn flattened(&self) -> (Vec<Point>, usize) {
        if !self.smooth || self.points.len() < 3 {
            return (self.points.clone(), 1);
        }
        let flat: Vec<[f64; 2]> = self.points.iter().map(|p| [p.x, p.y]).collect();
        let mut path = Vec::with_capacity((flat.len() - 1) * CHORDS_PER_SPAN + 1);
        path.push(self.points[0]);
        for cubic in catmull_rom_cubics(&flat, CURVE_TIGHTNESS) {
            for piece in 1..=CHORDS_PER_SPAN {
                let [x, y] = bezier_point(&cubic, piece as f64 / CHORDS_PER_SPAN as f64);
                path.push(Point { x, y });
            }
        }
        (path, CHORDS_PER_SPAN)
    }

    /// How long the path is, along its chords.
    pub fn length(&self) -> f64 {
        let (flat, _) = self.flattened();
        flat.windows(2)
            .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
            .sum()
    }
}

/// A stretch of a flattened path: from one position along its chords to another. A
/// position is a chord's index plus how far along that chord, so `2.5` is the middle of
/// the third chord and a whole number is a vertex.
pub type Range = (f64, f64);

/// The stretches of a flattened path that are inside `capsule`, in order, as positions
/// along its chords. Empty when the capsule touches none of it.
fn swept(flat: &[Point], capsule: &Capsule) -> Vec<Range> {
    let mut inside: Vec<Range> = Vec::new();
    for (index, chord) in flat.windows(2).enumerate() {
        let Some((from, to)) = capsule.clip_segment(chord[0], chord[1]) else {
            continue;
        };
        let (from, to) = (index as f64 + from, index as f64 + to);
        match inside.last_mut() {
            // Chords meet at a vertex, and a capsule over the vertex clips both: one gap.
            Some(last) if from <= last.1 + SAME_PLACE => last.1 = last.1.max(to),
            _ => inside.push((from, to)),
        }
    }
    inside
}

/// Where along `piece` the capsule lies over it: the stretches a sweep touched, as
/// positions along its flattened chords. What [`kept_ranges`] leaves out — and what a
/// trim asks instead of "what is left": *where* was the stroke touched.
pub fn swept_ranges(piece: &PathPiece, capsule: &Capsule) -> Vec<Range> {
    swept(&piece.flattened().0, capsule)
}

/// Where along `piece` the parts outside `capsule` are, in order, as positions along its
/// flattened chords. `None` when the capsule touches none of it — the piece is as it was,
/// and the caller keeps what it has.
///
/// An empty answer is a path the capsule covers entirely.
pub fn kept_ranges(piece: &PathPiece, capsule: &Capsule) -> Option<Vec<Range>> {
    let (flat, _) = piece.flattened();
    if let [dot] = flat.as_slice() {
        // A stroke of one point is all there or all gone.
        return capsule.contains(*dot).then(Vec::new);
    }
    if flat.len() < 2 {
        return None;
    }
    let erased = swept(&flat, capsule);
    if erased.is_empty() {
        return None;
    }
    let end = (flat.len() - 1) as f64;
    let mut kept = Vec::with_capacity(erased.len() + 1);
    let mut at = 0.0;
    for (from, to) in erased {
        if from > at + SAME_PLACE {
            kept.push((at, from));
        }
        at = to;
    }
    if end > at + SAME_PLACE {
        kept.push((at, end));
    }
    Some(kept)
}

/// Where the chord `a`→`b` is met by the chord `c`→`d`, as how far along `a`→`b` that
/// is — touching at an end counts. `None` when they do not meet, and when they run
/// along the same line: two strokes lying on each other cross nowhere in particular.
fn chord_crossing(a: Point, b: Point, c: Point, d: Point) -> Option<f64> {
    let (rx, ry) = (b.x - a.x, b.y - a.y);
    let (sx, sy) = (d.x - c.x, d.y - c.y);
    let cross = rx * sy - ry * sx;
    if cross.abs() <= f64::EPSILON * (rx.hypot(ry) * sx.hypot(sy)).max(1.0) {
        return None;
    }
    let (qx, qy) = (c.x - a.x, c.y - a.y);
    let t = (qx * sy - qy * sx) / cross;
    let u = (qx * ry - qy * rx) / cross;
    let within = |value: f64| (-SAME_PLACE..=1.0 + SAME_PLACE).contains(&value);
    (within(t) && within(u)).then(|| t.clamp(0.0, 1.0))
}

/// The place on a flattened path nearest `at`: its position along the chords, and how
/// far from `at` it is.
pub fn nearest_on(flat: &[Point], at: Point) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    for (index, chord) in flat.windows(2).enumerate() {
        let (dx, dy) = (chord[1].x - chord[0].x, chord[1].y - chord[0].y);
        let length = dx * dx + dy * dy;
        let t = if length <= f64::EPSILON {
            0.0
        } else {
            (((at.x - chord[0].x) * dx + (at.y - chord[0].y) * dy) / length).clamp(0.0, 1.0)
        };
        let away = (chord[0].x + dx * t - at.x).hypot(chord[0].y + dy * t - at.y);
        if away < best.1 {
            best = (index as f64 + t, away);
        }
    }
    best
}

/// Something a stroke can be trimmed back to: another stroke as it is drawn.
#[derive(Clone, Debug)]
pub struct Boundary {
    /// Its path, chord by chord, in world space.
    pub path: Vec<Point>,
    /// A loop has no ends to stop at.
    pub closed: bool,
    /// Half the width of its ink, which reaches past its ends. 0 for the edge of a fill, and
    /// for an end that is cut off square.
    pub half_width: f64,
}

impl Boundary {
    /// What `window` leaves in sight of it, as boundaries: the runs of its path, the ends it
    /// has, and — for ink — the ends the window gives it, where it is seen to stop. A path and
    /// an end are in sight while their ink is, half its width past the window.
    pub fn seen_through(&self, window: &WorldBounds) -> Vec<Boundary> {
        let half = self.half_width;
        let inked = WorldBounds {
            min_x: window.min_x - half,
            min_y: window.min_y - half,
            max_x: window.max_x + half,
            max_y: window.max_y + half,
        };
        let end = |at: Point, half_width: f64| Boundary {
            path: vec![at],
            closed: false,
            half_width,
        };
        let own: Vec<Point> = [self.path.first(), self.path.last()]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        let mut seen: Vec<Boundary> = Vec::new();
        if !self.closed {
            seen.extend(
                own.iter()
                    .filter(|at| clip_segment(**at, **at, &inked).is_some())
                    .map(|at| end(*at, half)),
            );
        }
        if half > 0.0 {
            seen.extend(
                self.runs_in(window)
                    .iter()
                    .flat_map(|run| [run[0], run[run.len() - 1]])
                    .filter(|at| !own.contains(at))
                    .map(|at| end(at, 0.0)),
            );
        }
        seen.extend(self.runs_in(&inked).into_iter().map(|path| Boundary {
            path,
            // Its ends are the ones above.
            closed: true,
            half_width: half,
        }));
        seen
    }

    /// The runs of its path inside `window`, in order.
    fn runs_in(&self, window: &WorldBounds) -> Vec<Vec<Point>> {
        let mut runs: Vec<Vec<Point>> = Vec::new();
        for chord in self.path.windows(2) {
            let Some((from, to)) = clip_segment(chord[0], chord[1], window) else {
                continue;
            };
            match runs.last_mut() {
                Some(run) if run.last() == Some(&from) => run.push(to),
                _ => runs.push(vec![from, to]),
            }
        }
        runs
    }
}

/// Where along `piece` the `boundary` meets it, as positions along its chords.
///
/// Where the two cross — and where the boundary *stops* on the piece. A line drawn up to
/// another one ends on its ink, not on its centre line, and an end that close is a
/// junction: within `reach` and the half-width of the boundary's own ink, and the caller
/// makes `reach` the piece's half-width and a pixel.
///
/// ponytail: only an end of the boundary is given that allowance. A boundary that runs
/// *alongside* the piece within `reach` without crossing it meets it nowhere.
pub fn crossings(piece: &PathPiece, boundary: &Boundary, reach: f64) -> Vec<f64> {
    let (flat, _) = piece.flattened();
    if flat.len() < 2 || boundary.path.is_empty() {
        return Vec::new();
    }
    let mut met = Vec::new();
    for (index, chord) in flat.windows(2).enumerate() {
        for other in boundary.path.windows(2) {
            if let Some(t) = chord_crossing(chord[0], chord[1], other[0], other[1]) {
                met.push(index as f64 + t);
            }
        }
    }
    if !boundary.closed {
        for end in [boundary.path[0], boundary.path[boundary.path.len() - 1]] {
            let (position, away) = nearest_on(&flat, end);
            if away <= reach + boundary.half_width {
                met.push(position);
            }
        }
    }
    met
}

/// Where `piece` crosses itself: a scribble's loops, a figure of eight.
pub fn self_crossings(piece: &PathPiece) -> Vec<f64> {
    let (flat, _) = piece.flattened();
    let chords = flat.len().saturating_sub(1);
    let mut met = Vec::new();
    for one in 0..chords {
        // Neighbours meet at the point they share, which is no crossing; on a loop the
        // first and last chord are neighbours too.
        for other in one + 2..chords {
            if piece.closed && one == 0 && other == chords - 1 {
                continue;
            }
            let (a, b, c, d) = (flat[one], flat[one + 1], flat[other], flat[other + 1]);
            if let Some(t) = chord_crossing(a, b, c, d) {
                met.push(one as f64 + t);
            }
            if let Some(t) = chord_crossing(c, d, a, b) {
                met.push(other as f64 + t);
            }
        }
    }
    met
}

/// What is left of `piece` when the stretch touched at `at` is trimmed back to the
/// nearest of `met` either side of it: the ranges to keep, for [`split_ranges`].
///
/// With nothing met on a side, the stretch runs to that end of the path; with nothing
/// met at all, the whole path goes. A loop has no ends: it is trimmed between the two
/// crossings either side, the long way round included, and with fewer than two crossings
/// there is no "between" and the loop goes whole.
pub fn trimmed_ranges(piece: &PathPiece, at: f64, met: &[f64]) -> Vec<Range> {
    let (flat, _) = piece.flattened();
    if flat.len() < 2 {
        return Vec::new();
    }
    let end = (flat.len() - 1) as f64;
    let before = met
        .iter()
        .copied()
        .filter(|&place| place <= at)
        .fold(f64::NEG_INFINITY, f64::max);
    let after = met
        .iter()
        .copied()
        .filter(|&place| place >= at)
        .fold(f64::INFINITY, f64::min);
    if piece.closed {
        // Round the loop: with nothing behind, the last crossing ahead of the seam; with
        // nothing ahead, the first one past it.
        let last = met.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let first = met.iter().copied().fold(f64::INFINITY, f64::min);
        if !first.is_finite() {
            return Vec::new();
        }
        let from = if before.is_finite() {
            before
        } else {
            last - end
        };
        let to = if after.is_finite() {
            after
        } else {
            first + end
        };
        if to - from >= end - SAME_PLACE {
            return Vec::new();
        }
        return if from < 0.0 {
            vec![(to, from + end)]
        } else if to > end {
            vec![(to - end, from)]
        } else {
            vec![(0.0, from), (to, end)]
        }
        .into_iter()
        .filter(|range| range.1 - range.0 > SAME_PLACE)
        .collect();
    }
    let mut kept = Vec::new();
    if before.is_finite() && before > SAME_PLACE {
        kept.push((0.0, before));
    }
    if after.is_finite() && after < end - SAME_PLACE {
        kept.push((after, end));
    }
    kept
}

/// The point at a position along a flattened path.
pub fn point_at(flat: &[Point], position: f64) -> Point {
    let last = flat.len() - 1;
    let index = (position.floor() as usize).min(last.saturating_sub(1));
    let t = position - index as f64;
    let (from, to) = (flat[index], flat[(index + 1).min(last)]);
    Point {
        x: from.x + (to.x - from.x) * t,
        y: from.y + (to.y - from.y) * t,
    }
}

/// The pressure at a position along a path that has one for each of its points: a
/// point's own on that point, and between two points that far between theirs, to a
/// thousandth — finer than any pen tells.
pub fn pressure_at(pressures: &[f64], position: f64) -> f64 {
    let last = pressures.len() - 1;
    let index = (position.floor().max(0.0) as usize).min(last.saturating_sub(1));
    let t = position - index as f64;
    let (from, to) = (pressures[index], pressures[(index + 1).min(last)]);
    if t <= SAME_PLACE {
        from
    } else if t >= 1.0 - SAME_PLACE {
        to
    } else {
        ((from + (to - from) * t) * 1000.0).round() / 1000.0
    }
}

/// One piece of a path, sampled: the two ends of `range` (`at`, by their position along
/// the chords), and between them the path's own points that fall inside it (`own`, by
/// which point). Asked once for where the piece's points are and once for how hard each
/// was pressed, so the two lists cannot fall out of step.
///
/// On a curve, a point closer than half a span to a new end is left out. The curve through
/// a run of points bends by how far apart they are, and a point crowding an end pulls the
/// curve into a hook there; spans of even length keep the piece on the curve it was cut
/// from.
fn sampled_within<T>(
    chords: usize,
    range: Range,
    ends_are_cuts: (bool, bool),
    at: impl Fn(f64) -> T,
    own: impl Fn(usize) -> T,
) -> Vec<T> {
    let (from, to) = range;
    let mut points = vec![at(from)];
    let clear = if chords > 1 {
        chords as f64 / 2.0
    } else {
        SAME_PLACE
    };
    let first = (from / chords as f64).floor() as usize;
    let last = (to / chords as f64).ceil() as usize;
    for vertex in first..=last {
        let position = (vertex * chords) as f64;
        let after_start = position - from;
        let before_end = to - position;
        let near_start = after_start < if ends_are_cuts.0 { clear } else { SAME_PLACE };
        let near_end = before_end < if ends_are_cuts.1 { clear } else { SAME_PLACE };
        if near_start || near_end {
            continue;
        }
        points.push(own(vertex));
    }
    points.push(at(to));
    points
}

/// The pieces of `piece` that `ranges` name. A piece shorter than `min_len` is dropped: a
/// sliver between two passes is debris, not something anyone would keep.
///
/// A loop cut open is still one path: when the first range starts where the loop starts
/// and the last ends where it ends, the two are one piece through the seam.
pub fn split_ranges(piece: &PathPiece, ranges: &[Range], min_len: f64) -> Vec<PathPiece> {
    let (flat, chords) = piece.flattened();
    if flat.len() < 2 {
        return Vec::new();
    }
    let end = (flat.len() - 1) as f64;
    let at_start = |range: &Range| range.0 <= SAME_PLACE;
    let at_end = |range: &Range| range.1 >= end - SAME_PLACE;
    // One pressure for each point of the path as it is walked: a path of straight steps.
    let pressed = (chords == 1 && piece.pressures.len() == flat.len()).then_some(&piece.pressures);
    let build = |range: &Range| {
        let cuts = (!at_start(range), !at_end(range));
        PathPiece {
            points: sampled_within(
                chords,
                *range,
                cuts,
                |position| point_at(&flat, position),
                |vertex| flat[vertex * chords],
            ),
            pressures: pressed.map_or_else(Vec::new, |pressures| {
                sampled_within(
                    chords,
                    *range,
                    cuts,
                    |position| pressure_at(pressures, position),
                    |vertex| pressures[vertex],
                )
            }),
            smooth: piece.smooth,
            closed: false,
            has_start: piece.has_start && at_start(range),
            has_end: piece.has_end && at_end(range),
        }
    };

    let mut pieces: Vec<PathPiece> = ranges.iter().map(build).collect();
    if piece.closed && pieces.len() >= 2 {
        let through_seam =
            ranges.first().is_some_and(at_start) && ranges.last().is_some_and(at_end);
        if through_seam {
            let head = pieces.remove(0);
            if let Some(tail) = pieces.last_mut() {
                // The seam is one place: the loop's last point and its first.
                tail.points.extend(head.points.into_iter().skip(1));
                tail.pressures.extend(head.pressures.into_iter().skip(1));
            }
        }
    }
    if piece.closed {
        // Neither end of an opened loop is an end it had: it had none.
        for part in &mut pieces {
            part.has_start = false;
            part.has_end = false;
        }
    }
    pieces.retain(|part| part.points.len() >= 2 && part.length() >= min_len);
    pieces
}

/// What is left of `piece` with `capsule` taken out of it: `None` when the capsule does
/// not touch it, and otherwise the pieces — none at all when it covered the lot.
pub fn cut_path(piece: &PathPiece, capsule: &Capsule, min_len: f64) -> Option<Vec<PathPiece>> {
    let ranges = kept_ranges(piece, capsule)?;
    Some(split_ranges(piece, &ranges, min_len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_segment_through_a_capsule_is_clipped_where_it_crosses_the_edge() {
        // A dab at (5, 0), radius 2: the x axis is inside from 3 to 7.
        let dab = Capsule {
            a: p(5.0, 0.0),
            b: p(5.0, 0.0),
            radius: 2.0,
        };
        let (from, to) = dab.clip_segment(p(0.0, 0.0), p(10.0, 0.0)).unwrap();
        assert!(close(from, 0.3) && close(to, 0.7), "{from}..{to}");

        // A sweep along y = 0 from x = 4 to 6: the round ends reach 2 past each.
        let sweep = Capsule {
            a: p(4.0, 0.0),
            b: p(6.0, 0.0),
            radius: 2.0,
        };
        let (from, to) = sweep.clip_segment(p(0.0, 0.0), p(10.0, 0.0)).unwrap();
        assert!(close(from, 0.2) && close(to, 0.8), "{from}..{to}");

        // Across the middle of a long sweep, where only the band answers.
        let long = Capsule {
            a: p(0.0, 0.0),
            b: p(100.0, 0.0),
            radius: 2.0,
        };
        let (from, to) = long.clip_segment(p(50.0, -10.0), p(50.0, 10.0)).unwrap();
        assert!(close(from, 0.4) && close(to, 0.6), "{from}..{to}");
    }

    #[test]
    fn a_segment_clear_of_a_capsule_is_not_clipped() {
        let sweep = Capsule {
            a: p(0.0, 0.0),
            b: p(10.0, 0.0),
            radius: 2.0,
        };
        assert_eq!(sweep.clip_segment(p(0.0, 5.0), p(10.0, 5.0)), None);
        assert_eq!(sweep.clip_segment(p(20.0, -5.0), p(20.0, 5.0)), None);
        // Past the round end, diagonally: outside the corner a square end would have.
        assert_eq!(sweep.clip_segment(p(11.9, 1.9), p(20.0, 10.0)), None);
    }

    #[test]
    fn a_path_cut_in_the_middle_is_two_pieces_each_with_one_of_its_ends() {
        let path = PathPiece::whole(vec![p(0.0, 0.0), p(10.0, 0.0), p(20.0, 0.0)], false, false);
        let dab = Capsule {
            a: p(10.0, 0.0),
            b: p(10.0, 0.0),
            radius: 3.0,
        };
        let pieces = cut_path(&path, &dab, 0.0).unwrap();
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].points, vec![p(0.0, 0.0), p(7.0, 0.0)]);
        assert_eq!(pieces[1].points, vec![p(13.0, 0.0), p(20.0, 0.0)]);
        assert!(pieces[0].has_start && !pieces[0].has_end);
        assert!(!pieces[1].has_start && pieces[1].has_end);
    }

    #[test]
    fn a_path_the_capsule_misses_is_untouched_and_one_it_covers_is_gone() {
        let path = PathPiece::whole(vec![p(0.0, 0.0), p(10.0, 0.0)], false, false);
        let far = Capsule {
            a: p(5.0, 50.0),
            b: p(5.0, 50.0),
            radius: 3.0,
        };
        assert_eq!(cut_path(&path, &far, 0.0), None);
        let over = Capsule {
            a: p(0.0, 0.0),
            b: p(10.0, 0.0),
            radius: 3.0,
        };
        assert_eq!(cut_path(&path, &over, 0.0), Some(Vec::new()));
    }

    #[test]
    fn a_loop_cut_once_is_one_piece_through_its_seam() {
        let square = PathPiece::whole(
            vec![
                p(0.0, 0.0),
                p(10.0, 0.0),
                p(10.0, 10.0),
                p(0.0, 10.0),
                p(0.0, 0.0),
            ],
            false,
            true,
        );
        // On the right-hand edge, away from the seam at the origin.
        let dab = Capsule {
            a: p(10.0, 5.0),
            b: p(10.0, 5.0),
            radius: 1.0,
        };
        let pieces = cut_path(&square, &dab, 0.0).unwrap();
        assert_eq!(pieces.len(), 1);
        let expected = [
            p(10.0, 6.0),
            p(10.0, 10.0),
            p(0.0, 10.0),
            p(0.0, 0.0),
            p(10.0, 0.0),
            p(10.0, 4.0),
        ];
        assert_eq!(pieces[0].points.len(), expected.len());
        for (got, want) in pieces[0].points.iter().zip(expected) {
            assert!(
                close(got.x, want.x) && close(got.y, want.y),
                "{got:?} for {want:?}"
            );
        }
        assert!(!pieces[0].closed && !pieces[0].has_start && !pieces[0].has_end);
    }

    #[test]
    fn a_sliver_is_dropped() {
        let path = PathPiece::whole(vec![p(0.0, 0.0), p(100.0, 0.0)], false, false);
        let first = Capsule {
            a: p(40.0, 0.0),
            b: p(40.0, 0.0),
            radius: 5.0,
        };
        let pieces = cut_path(&path, &first, 2.0).unwrap();
        // The right-hand piece runs from 45; a second dab at 51 leaves 45..46 of it.
        let second = Capsule {
            a: p(51.0, 0.0),
            b: p(51.0, 0.0),
            radius: 5.0,
        };
        let again = cut_path(&pieces[1], &second, 2.0).unwrap();
        assert_eq!(again.len(), 1, "the one-unit sliver was kept");
        assert_eq!(again[0].points[0], p(56.0, 0.0));
    }
}
