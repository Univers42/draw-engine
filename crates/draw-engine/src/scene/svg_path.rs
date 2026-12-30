//! SVG path data, read: the `d` of a `<path>` as sub-paths of straight lines and cubic
//! curves, and those as points along them.
//!
//! The grammar is SVG 2's (<https://www.w3.org/TR/SVG2/paths.html#PathDataBNF>): every
//! command, numbers run together, an arc's two flags written with nothing between them. A
//! path that goes wrong part-way is what it was up to there, which is what a browser draws
//! of one (SVG 2 § 9.5.4) — so what is read here is what is on the screen.
//!
//! No dependency: the crate that reads a whole SVG (`usvg`) is six hundred kilobytes of
//! WASM, and the document around the paths is the browser's to read
//! (`scene/svg_shapes.rs`).

/// A point, `x, y`.
pub type Pt = [f64; 2];
/// A 2D matrix as SVG and the canvas write one: `a, b, c, d, e, f`.
pub type Matrix = [f64; 6];

/// `p` through `m`.
pub fn through(m: &Matrix, p: Pt) -> Pt {
    [
        m[0] * p[0] + m[2] * p[1] + m[4],
        m[1] * p[0] + m[3] * p[1] + m[5],
    ]
}

/// One piece of a sub-path, from where the piece before it ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Line(Pt),
    /// Its two control points and its end.
    Cubic(Pt, Pt, Pt),
}

/// One run of the pen without lifting it.
#[derive(Clone, Debug, PartialEq)]
pub struct SubPath {
    pub from: Pt,
    pub pieces: Vec<Piece>,
    /// Said to be closed (`Z`), which a run that merely ends where it began is not.
    pub closed: bool,
}

impl SubPath {
    fn at(from: Pt) -> Self {
        Self {
            from,
            pieces: Vec::new(),
            closed: false,
        }
    }

    /// The points along it, through `matrix`: every corner, and as many along a curve as
    /// keep the straight runs between them within `tolerance` of it. A closed one ends on
    /// the point it began on. Repeats are dropped, so a sub-path with no length is one
    /// point.
    pub fn points(&self, matrix: &Matrix, tolerance: f64) -> Vec<Pt> {
        self.points_up_to(matrix, tolerance, usize::MAX)
            .unwrap_or_default()
    }

    /// [`Self::points`], or `None` once they come to more than `most`: a curve is as many
    /// as [`MOST_STEPS`], and a short text can hold a great many curves.
    pub fn points_up_to(&self, matrix: &Matrix, tolerance: f64, most: usize) -> Option<Vec<Pt>> {
        let mut at = through(matrix, self.from);
        let mut points = vec![at];
        for piece in &self.pieces {
            if points.len() > most {
                return None;
            }
            let mut push = |point: Pt| {
                if points.last() != Some(&point) {
                    points.push(point);
                }
            };
            match *piece {
                Piece::Line(to) => {
                    at = through(matrix, to);
                    push(at);
                }
                Piece::Cubic(c1, c2, to) => {
                    // The matrix goes on the control points, so the tolerance is one of
                    // the picture's whatever the path's own units are.
                    let (c1, c2, to) = (
                        through(matrix, c1),
                        through(matrix, c2),
                        through(matrix, to),
                    );
                    let count = cubic_steps([at, c1, c2, to], tolerance);
                    for step in 1..=count {
                        #[allow(clippy::cast_precision_loss)]
                        let t = step as f64 / count as f64;
                        push(if step == count {
                            to
                        } else {
                            cubic_at([at, c1, c2, to], t)
                        });
                    }
                    at = to;
                }
            }
        }
        if self.closed {
            let first = points[0];
            if points.last() != Some(&first) {
                points.push(first);
            }
        }
        (points.len() <= most).then_some(points)
    }
}

fn cubic_at([a, b, c, d]: [Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let (wa, wb, wc, wd) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        wa * a[0] + wb * b[0] + wc * c[0] + wd * d[0],
        wa * a[1] + wb * b[1] + wc * c[1] + wd * d[1],
    ]
}

/// The most straight runs one curve is made of.
const MOST_STEPS: usize = 256;

/// How many equal steps keep a cubic within `tolerance` of the chords between them: the
/// bound from its second differences (Fischer), as the tracer flattens by.
fn cubic_steps([a, b, c, d]: [Pt; 4], tolerance: f64) -> usize {
    let bend = |p: Pt, q: Pt, r: Pt| (p[0] - 2.0 * q[0] + r[0]).hypot(p[1] - 2.0 * q[1] + r[1]);
    let most = bend(a, b, c).max(bend(b, c, d));
    let steps = (0.75 * most / tolerance.max(1e-12)).sqrt().ceil();
    if !steps.is_finite() {
        return 1;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = steps as usize;
    steps.clamp(1, MOST_STEPS)
}

/// How far along a quarter turn a cubic's control points stand, for a radius of one.
const QUARTER: f64 = 0.552_284_749_830_793_4;

/// An ellipse, clockwise from three o'clock — where SVG says an `<ellipse>` begins.
pub fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<SubPath> {
    if !(rx > 0.0 && ry > 0.0) {
        return Vec::new();
    }
    let (kx, ky) = (rx * QUARTER, ry * QUARTER);
    vec![SubPath {
        from: [cx + rx, cy],
        pieces: vec![
            Piece::Cubic([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]),
            Piece::Cubic([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]),
            Piece::Cubic([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]),
            Piece::Cubic([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]),
        ],
        closed: true,
    }]
}

/// A rectangle, clockwise from its top left, its corners rounded by `rx` and `ry` — held
/// to half a side, as SVG holds them.
pub fn rect(x: f64, y: f64, width: f64, height: f64, rx: f64, ry: f64) -> Vec<SubPath> {
    if !(width > 0.0 && height > 0.0) {
        return Vec::new();
    }
    let (rx, ry) = (rx.clamp(0.0, width / 2.0), ry.clamp(0.0, height / 2.0));
    let (r, b) = (x + width, y + height);
    if rx == 0.0 || ry == 0.0 {
        return vec![SubPath {
            from: [x, y],
            pieces: vec![
                Piece::Line([r, y]),
                Piece::Line([r, b]),
                Piece::Line([x, b]),
            ],
            closed: true,
        }];
    }
    let (kx, ky) = (rx * (1.0 - QUARTER), ry * (1.0 - QUARTER));
    vec![SubPath {
        from: [x + rx, y],
        pieces: vec![
            Piece::Line([r - rx, y]),
            Piece::Cubic([r - kx, y], [r, y + ky], [r, y + ry]),
            Piece::Line([r, b - ry]),
            Piece::Cubic([r, b - ky], [r - kx, b], [r - rx, b]),
            Piece::Line([x + rx, b]),
            Piece::Cubic([x + kx, b], [x, b - ky], [x, b - ry]),
            Piece::Line([x, y + ry]),
            Piece::Cubic([x, y + ky], [x + kx, y], [x + rx, y]),
        ],
        closed: true,
    }]
}

/// A run of corners, two numbers a corner, as a `<polyline>` or a `<polygon>` has them.
pub fn corners(numbers: &[f64], closed: bool) -> Vec<SubPath> {
    let points = numbers.as_chunks::<2>().0;
    let Some((&first, rest)) = points.split_first() else {
        return Vec::new();
    };
    vec![SubPath {
        from: first,
        pieces: rest.iter().map(|&point| Piece::Line(point)).collect(),
        closed,
    }]
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.text.get(self.at)?;
        if c.is_ascii_alphabetic() {
            self.at += 1;
            return Some(c);
        }
        None
    }

    /// Whether another number comes next: the command goes round again.
    fn more(&mut self) -> bool {
        self.skip();
        self.text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.'))
    }

    fn digits(&mut self) -> usize {
        let from = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at - from
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        let from = self.at;
        if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let mut digits = self.digits();
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            digits += self.digits();
        }
        if digits == 0 {
            self.at = from;
            return None;
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            let mantissa = self.at;
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                self.at = mantissa;
            }
        }
        std::str::from_utf8(&self.text[from..self.at])
            .ok()?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }

    /// One of an arc's flags: a single `0` or `1`, whatever stands right behind it.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let flag = match self.text.get(self.at)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.at += 1;
        Some(flag)
    }
}

/// The sub-paths of a path's `d`. Empty for one that says nothing, and what stands before
/// the fault for one that goes wrong.
pub fn parse(d: &str) -> Vec<SubPath> {
    parse_up_to(d, usize::MAX).unwrap_or_default()
}

/// [`parse`], or `None` for one of more than `most` steps of the pen.
pub fn parse_up_to(d: &str, most: usize) -> Option<Vec<SubPath>> {
    let mut read = Reader {
        text: d.as_bytes(),
        at: 0,
    };
    let mut paths: Vec<SubPath> = Vec::new();
    // Where the pen is, and the control point a smooth curve reflects: the last of the
    // curve before it, when that was one of its own kind.
    let mut pen: Pt = [0.0, 0.0];
    let mut cubic: Option<Pt> = None;
    let mut quadratic: Option<Pt> = None;
    let mut steps = 0;
    while let Some(command) = read.command() {
        let relative = command.is_ascii_lowercase();
        let kind = command.to_ascii_uppercase();
        // A path begins with a move, or is not one.
        if paths.is_empty() && kind != b'M' {
            break;
        }
        if kind == b'Z' {
            if let Some(path) = paths.last_mut() {
                path.closed = true;
                pen = path.from;
            }
            (cubic, quadratic) = (None, None);
            continue;
        }
        let mut first = true;
        while first || read.more() {
            steps += 1;
            if steps > most {
                return None;
            }
            let Some(()) = step(
                &mut read,
                &mut paths,
                &mut pen,
                (&mut cubic, &mut quadratic),
                kind,
                relative,
                first,
            ) else {
                paths.retain(|path| !path.pieces.is_empty() || path.closed);
                return Some(paths);
            };
            first = false;
        }
    }
    paths.retain(|path| !path.pieces.is_empty() || path.closed);
    Some(paths)
}

/// One command's worth of numbers, drawn. `None` when they are not all there.
fn step(
    read: &mut Reader<'_>,
    paths: &mut Vec<SubPath>,
    pen: &mut Pt,
    (cubic, quadratic): (&mut Option<Pt>, &mut Option<Pt>),
    kind: u8,
    relative: bool,
    first: bool,
) -> Option<()> {
    let from = *pen;
    let base = if relative { from } else { [0.0, 0.0] };
    let point = |read: &mut Reader<'_>| Some([base[0] + read.number()?, base[1] + read.number()?]);
    let mirrored = |control: Option<Pt>| {
        control.map_or(from, |c| [2.0 * from[0] - c[0], 2.0 * from[1] - c[1]])
    };
    // A piece drawn after a `Z` with no move between begins where that one did.
    fn draw(paths: &mut Vec<SubPath>, from: Pt, piece: Piece) {
        if paths.last().is_none_or(|path| path.closed) {
            paths.push(SubPath::at(from));
        }
        if let Some(path) = paths.last_mut() {
            path.pieces.push(piece);
        }
    }
    let (mut next_cubic, mut next_quadratic) = (None, None);
    match kind {
        b'M' => {
            *pen = point(read)?;
            // More numbers after a move are lines.
            if first {
                paths.push(SubPath::at(*pen));
            } else {
                draw(paths, from, Piece::Line(*pen));
            }
        }
        b'L' => {
            *pen = point(read)?;
            draw(paths, from, Piece::Line(*pen));
        }
        b'H' => {
            *pen = [base[0] + read.number()?, from[1]];
            draw(paths, from, Piece::Line(*pen));
        }
        b'V' => {
            *pen = [from[0], base[1] + read.number()?];
            draw(paths, from, Piece::Line(*pen));
        }
        b'C' | b'S' => {
            let c1 = if kind == b'C' {
                point(read)?
            } else {
                mirrored(*cubic)
            };
            let c2 = point(read)?;
            *pen = point(read)?;
            draw(paths, from, Piece::Cubic(c1, c2, *pen));
            next_cubic = Some(c2);
        }
        b'Q' | b'T' => {
            let c = if kind == b'Q' {
                point(read)?
            } else {
                mirrored(*quadratic)
            };
            *pen = point(read)?;
            let toward = |p: Pt| {
                [
                    p[0] + (c[0] - p[0]) * 2.0 / 3.0,
                    p[1] + (c[1] - p[1]) * 2.0 / 3.0,
                ]
            };
            draw(paths, from, Piece::Cubic(toward(from), toward(*pen), *pen));
            next_quadratic = Some(c);
        }
        b'A' => {
            let (rx, ry, turn) = (read.number()?, read.number()?, read.number()?);
            let (large, sweep) = (read.flag()?, read.flag()?);
            *pen = point(read)?;
            for piece in arc(
                from,
                rx.abs(),
                ry.abs(),
                turn.to_radians(),
                large,
                sweep,
                *pen,
            ) {
                draw(paths, from, piece);
            }
        }
        _ => return None,
    }
    *cubic = next_cubic;
    *quadratic = next_quadratic;
    Some(())
}

/// An elliptical arc as cubics, a quarter turn or less each: the endpoint form turned into
/// a centre, a start and a sweep (SVG 2 § B.2.4), the radii grown when they do not reach.
fn arc(from: Pt, rx: f64, ry: f64, turn: f64, large: bool, sweep: bool, to: Pt) -> Vec<Piece> {
    if from == to {
        return Vec::new();
    }
    if rx == 0.0 || ry == 0.0 {
        return vec![Piece::Line(to)];
    }
    let (sin, cos) = turn.sin_cos();
    let (hx, hy) = ((from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0);
    let (x1, y1) = (cos * hx + sin * hy, -sin * hx + cos * hy);
    let reach = (x1 / rx).powi(2) + (y1 / ry).powi(2);
    let grow = reach.sqrt().max(1.0);
    let (rx, ry) = (rx * grow, ry * grow);
    let below = (rx * y1).powi(2) + (ry * x1).powi(2);
    let above = ((rx * ry).powi(2) - below).max(0.0);
    let side = if large == sweep { -1.0 } else { 1.0 };
    let k = side * (above / below).sqrt();
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let centre = [
        cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2.0,
        sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2.0,
    ];
    let begins = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let ends = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let tau = std::f64::consts::TAU;
    let mut swept = (ends - begins).rem_euclid(tau);
    if !sweep && swept > 0.0 {
        swept -= tau;
    }
    let count = (swept.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .max(1.0);
    let each = swept / count;
    let handle = 4.0 / 3.0 * (each / 4.0).tan();
    let on = |x: f64, y: f64| {
        [
            centre[0] + cos * rx * x - sin * ry * y,
            centre[1] + sin * rx * x + cos * ry * y,
        ]
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = count as usize;
    (0..count)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let a = begins + each * index as f64;
            let b = a + each;
            let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
            Piece::Cubic(
                on(ca - handle * sa, sa + handle * ca),
                on(cb + handle * sb, sb - handle * cb),
                // Exactly where the path says it ends, whatever the sums came to.
                if index + 1 == count { to } else { on(cb, sb) },
            )
        })
        .collect()
}
