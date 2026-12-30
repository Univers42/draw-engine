//! An SVG picture's own shapes: what a pen draws it along, and what it is made of.
//!
//! **A fresh design (2026-12-29); no oracle** — Excalidraw brings an SVG in as a picture
//! and nothing more. A picture made of pixels has to be read for its lines
//! (`crates/draw-trace/src/plan`); an SVG **has** them. So nothing is traced here: its
//! paths are drawn along as they are.
//!
//! The document is the browser's to read: what each shape's path is, where its transforms
//! put it, and what colour and width the styles come to. The host asks it and hands the
//! answers over untouched, as [`SvgShapes`]
//! (`apps/web/src/lib/draw-chrome/svgShapes.ts`). Everything made of them is made here:
//!
//! - curves become points and sub-paths come apart (`scene/svg_path.rs`), and what sticks
//!   out of the picture is cut off at its edge, as the picture itself cuts it;
//! - [`SvgShapes::lines`] is the way a pen goes through them, as [`TraceLines`] — the very
//!   thing a traced picture comes with, so the plan kept with the picture and the
//!   uncovering along it are one mechanism for both (`scene/draw_plan.rs`);
//! - [`SvgShapes::pieces`] is what they are as things on the board
//!   (`engine/vectorize.rs` › `vectorize_to_own_shapes`).
//!
//! Lengths are in **widths of the picture**, `0, 0` its top-left corner, unless they say
//! otherwise: both ways the same size, so a distance is a distance.

use serde::{Deserialize, Serialize};

use super::bucket_fill::splice_hole_into_ring;
use super::draw_plan::TraceLines;
use super::svg_path::{self, Matrix, Pt, SubPath};
use crate::camera::Point;

/// How far a flattened curve may be from the curve, in widths of the picture: a
/// fifteenth of a unit on a picture three hundred units wide.
const FLAT: f64 = 0.0002;
/// Half the line a shape with no line of its own is outlined with, in widths: enough of
/// its edge to be seen being drawn.
const OUTLINE_HALF: f64 = 0.003;
/// How far apart a line is looked at for what lies over it, in widths.
const LOOK_EVERY: f64 = 0.006;
/// Nearer the picture's edge than this, in widths, and it is the edge.
const AT_THE_EDGE: f64 = 0.002;
/// No wider than this on average, in widths — a line two wide on an icon of twenty-four —
/// and this many times as much edge as a disc's for what it encloses, squared — a ring's —
/// and a filled shape is a line written as its outline.
const THIN: f64 = 0.09;
const STRETCHED: f64 = 6.0;
/// The most sub-paths a picture is drawn along. Past it there is no pen in it — a map, a
/// scatter plot, a traced photograph — and it is read as any picture is.
const MOST_DRAWN: usize = 1_500;
/// A shape at least this strong hides what is under it.
const HIDES: f64 = 0.99;
/// Weaker than this and nothing is there to see.
const SHOWS: f64 = 0.02;

/// An SVG's shapes as the browser has them, in document order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SvgShapes {
    /// The box the document was laid out in, in the numbers every `matrix` leads to:
    /// `x, y, width, height`.
    pub frame: [f64; 4],
    pub shapes: Vec<SvgShape>,
}

/// What a shape is before its transform, in its own numbers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "form")]
pub enum SvgForm {
    /// A `<path>`: its `d`.
    Path { d: String },
    /// `x, y, width, height, rx, ry`.
    Rect { at: [f64; 6] },
    /// `cx, cy, rx, ry`: a circle is one.
    Ellipse { at: [f64; 4] },
    /// A `<line>`, a `<polyline>` or — closed — a `<polygon>`: two numbers a corner.
    Corners { at: Vec<f64>, closed: bool },
}

fn whole() -> f64 {
    1.0
}

/// One shape: its form, where it goes, and what its styles come to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SvgShape {
    #[serde(flatten)]
    pub form: SvgForm,
    /// From the shape's own numbers to the picture's.
    pub matrix: Matrix,
    /// Its colour as CSS writes one; none when it has no fill, and a gradient's stops,
    /// which come to one flat colour.
    #[serde(default)]
    pub fill: Vec<String>,
    #[serde(default = "whole")]
    pub fill_opacity: f64,
    #[serde(default)]
    pub even_odd: bool,
    /// As `fill`.
    #[serde(default)]
    pub stroke: Vec<String>,
    #[serde(default = "whole")]
    pub stroke_opacity: f64,
    /// In the shape's own numbers, as its dashes are.
    #[serde(default)]
    pub stroke_width: f64,
    #[serde(default)]
    pub dashes: Vec<f64>,
    /// How far into its dashes the line begins.
    #[serde(default)]
    pub dash_from: f64,
    /// Its line stops flat at its ends (`stroke-linecap: butt`), which is what nothing
    /// said means.
    #[serde(default)]
    pub flat_ends: bool,
    /// Its own and that of every group it is in.
    #[serde(default = "whole")]
    pub opacity: f64,
    /// The groups it is in, outermost first: any number that tells one from another.
    #[serde(default)]
    pub groups: Vec<u32>,
    /// Somewhere the picture has what is no path — writing, a photograph. It is drawn in
    /// with the rest and is nothing on the board.
    #[serde(default)]
    pub unread: bool,
}

/// A flat colour and how strong it is, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Paint {
    rgb: u32,
    alpha: f64,
}

impl Paint {
    /// One colour as it is; several, the mean of them, each counting for how strong it
    /// is. `None` for none, and for one that cannot be seen.
    fn of(colours: &[String], opacity: f64) -> Option<Self> {
        let mut sum = [0.0; 4];
        for colour in colours {
            // A colour written a way this does not read is still a colour.
            let (r, g, b, a) =
                crate::export::palette::parse_css_color(colour).unwrap_or((0, 0, 0, 1.0));
            for (total, channel) in sum.iter_mut().zip([r, g, b]) {
                *total += f64::from(channel) * a;
            }
            sum[3] += a;
        }
        #[allow(clippy::cast_precision_loss)]
        let alpha = sum[3] / colours.len().max(1) as f64 * opacity;
        if alpha <= SHOWS {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let channel = |total: f64| (total / sum[3]).round().clamp(0.0, 255.0) as u32;
        Some(Self {
            rgb: channel(sum[0]) << 16 | channel(sum[1]) << 8 | channel(sum[2]),
            alpha: alpha.min(1.0),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    paint: Paint,
    width: f64,
    /// Empty for a line that is not broken.
    dashes: Vec<f64>,
    dash_from: f64,
    flat_ends: bool,
}

/// One sub-path as points; a closed one ends on the point it began on.
#[derive(Clone, Debug, PartialEq)]
struct Run {
    points: Vec<Pt>,
    closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    min: Pt,
    max: Pt,
}

impl Bounds {
    fn of<'a>(points: impl Iterator<Item = &'a Pt>) -> Self {
        points.fold(
            Self {
                min: [f64::INFINITY; 2],
                max: [f64::NEG_INFINITY; 2],
            },
            |b, p| Self {
                min: [b.min[0].min(p[0]), b.min[1].min(p[1])],
                max: [b.max[0].max(p[0]), b.max[1].max(p[1])],
            },
        )
    }

    fn meets(&self, other: &Self) -> bool {
        (0..2).all(|i| self.min[i] <= other.max[i] && other.min[i] <= self.max[i])
    }

    fn holds(&self, p: Pt) -> bool {
        (0..2).all(|i| self.min[i] <= p[i] && p[i] <= self.max[i])
    }
}

/// A shape read: what is seen of it, in widths of the picture.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    runs: Vec<Run>,
    bounds: Bounds,
    fill: Option<Paint>,
    even_odd: bool,
    line: Option<Line>,
    groups: Vec<u32>,
    unread: bool,
}

/// How many times `ring` goes round `p`, clockwise as a page sees it counting up.
fn turns_round(ring: &[Pt], p: Pt) -> i32 {
    let mut turns = 0;
    for pair in ring.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let side = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
        if a[1] <= p[1] {
            if b[1] > p[1] && side > 0.0 {
                turns += 1;
            }
        } else if b[1] <= p[1] && side < 0.0 {
            turns -= 1;
        }
    }
    turns
}

impl Part {
    fn hides(&self) -> bool {
        !self.unread && self.fill.is_some_and(|paint| paint.alpha >= HIDES)
    }

    /// Whether its colour covers `p`.
    fn colours(&self, p: Pt) -> bool {
        if self.fill.is_none() || !self.bounds.holds(p) {
            return false;
        }
        let turns: i32 = self
            .runs
            .iter()
            .map(|run| turns_round(&run.points, p))
            .sum();
        if self.even_odd {
            turns % 2 != 0
        } else {
            turns != 0
        }
    }

    /// Whether it covers `p`: with its colour, or with the unbroken line round it.
    fn covers(&self, p: Pt) -> bool {
        self.colours(p)
            || self.line.as_ref().is_some_and(|line| {
                let half = line.width / 2.0;
                line.dashes.is_empty()
                    && line.paint.alpha >= HIDES
                    && self.runs.iter().any(|run| {
                        run.points
                            .windows(2)
                            .any(|pair| from_line(p, pair[0], pair[1]) <= half)
                    })
            })
    }

    /// Whether anything of `over` lies on this one's colour.
    fn lies_under(&self, over: &Self) -> bool {
        self.fill.is_some()
            && self.bounds.meets(&over.bounds)
            && (over.looks().any(|p| self.colours(p)) || self.looks().any(|p| over.colours(p)))
    }

    /// Points all along it, never further apart than [`LOOK_EVERY`].
    fn looks(&self) -> impl Iterator<Item = Pt> + '_ {
        self.runs.iter().flat_map(|run| {
            run.points.first().copied().into_iter().chain(
                run.points
                    .windows(2)
                    .flat_map(|pair| between(pair[0], pair[1])),
            )
        })
    }
}

fn apart(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn toward(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// How far `p` is from the straight run between `a` and `b`.
fn from_line(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0] * d[0] + d[1] * d[1];
    let t = if length > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    apart(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

/// The most places one straight piece is looked at: more than cross any picture a person
/// would draw at [`LOOK_EVERY`]. A piece that runs a billion units past the picture's edge
/// is looked at this often and no oftener.
const MOST_LOOKS: f64 = 1024.0;

/// The points from `a` to `b`, `b` the last of them and `a` not among them.
fn between(a: Pt, b: Pt) -> impl Iterator<Item = Pt> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (apart(a, b) / LOOK_EVERY).ceil().clamp(1.0, MOST_LOOKS) as usize;
    #[allow(clippy::cast_precision_loss)]
    (1..=count).map(move |i| {
        if i == count {
            b
        } else {
            toward(a, b, i as f64 / count as f64)
        }
    })
}

/// The stretches of `points` where `seen` holds, looked at closely enough to stop where
/// it stops holding. All of it, untouched, when it holds everywhere.
fn seen_runs(points: &[Pt], seen: impl Fn(Pt) -> bool) -> Vec<Vec<Pt>> {
    let Some(&first) = points.first() else {
        return Vec::new();
    };
    let mut runs: Vec<Vec<Pt>> = Vec::new();
    let mut run: Vec<Pt> = if seen(first) { vec![first] } else { Vec::new() };
    let mut whole = !run.is_empty();
    for pair in points.windows(2) {
        let mut last_seen = None;
        for p in between(pair[0], pair[1]) {
            if seen(p) {
                if run.is_empty() {
                    run.push(p);
                }
                last_seen = Some(p);
            } else {
                whole = false;
                if let Some(end) = last_seen.take() {
                    run.push(end);
                }
                if run.len() >= 2 {
                    runs.push(std::mem::take(&mut run));
                }
                run.clear();
            }
        }
        // The corner itself, once, and not the looks between: they are on the line.
        if let Some(end) = last_seen {
            if run.last() != Some(&end) {
                run.push(end);
            }
        }
    }
    if whole {
        return vec![points.to_vec()];
    }
    if run.len() >= 2 {
        runs.push(run);
    }
    runs
}

/// `points` cut to the picture: the stretches of it inside `0, 0` to `1, height`.
fn line_in_picture(points: &[Pt], height: f64) -> Vec<Vec<Pt>> {
    let limits = [(0, 0.0, 1.0), (1, 0.0, height)];
    if points
        .iter()
        .all(|p| limits.iter().all(|&(i, lo, hi)| (lo..=hi).contains(&p[i])))
    {
        return vec![points.to_vec()];
    }
    let mut runs: Vec<Vec<Pt>> = Vec::new();
    let mut run: Vec<Pt> = Vec::new();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
        for (i, lo, hi) in limits {
            let d = b[i] - a[i];
            if d == 0.0 {
                if a[i] < lo || a[i] > hi {
                    leave = -1.0;
                }
                continue;
            }
            let (t0, t1) = ((lo - a[i]) / d, (hi - a[i]) / d);
            enter = enter.max(t0.min(t1));
            leave = leave.min(t0.max(t1));
        }
        if enter >= leave {
            if run.len() >= 2 {
                runs.push(std::mem::take(&mut run));
            }
            run.clear();
            continue;
        }
        if enter > 0.0 {
            if run.len() >= 2 {
                runs.push(std::mem::take(&mut run));
            }
            run.clear();
        }
        if run.is_empty() {
            run.push(toward(a, b, enter));
        }
        run.push(if leave < 1.0 { toward(a, b, leave) } else { b });
        if leave < 1.0 {
            runs.push(std::mem::take(&mut run));
        }
    }
    if run.len() >= 2 {
        runs.push(run);
    }
    runs
}

/// A closed ring cut to the picture (Sutherland and Hodgman), closed again. Where it is
/// cut it runs along the picture's edge.
fn ring_in_picture(ring: &[Pt], height: f64) -> Vec<Pt> {
    let mut points: Vec<Pt> = ring.to_vec();
    if points.first() == points.last() {
        points.pop();
    }
    for (i, edge, below) in [
        (0, 0.0, false),
        (0, 1.0, true),
        (1, 0.0, false),
        (1, height, true),
    ] {
        let inside = |p: Pt| if below { p[i] <= edge } else { p[i] >= edge };
        if points.iter().all(|&p| inside(p)) {
            continue;
        }
        let mut cut = Vec::with_capacity(points.len());
        for (index, &to) in points.iter().enumerate() {
            let from = points[(index + points.len() - 1) % points.len()];
            if inside(from) != inside(to) {
                cut.push(toward(from, to, (edge - from[i]) / (to[i] - from[i])));
            }
            if inside(to) {
                cut.push(to);
            }
        }
        points = cut;
    }
    if points.len() < 3 {
        return Vec::new();
    }
    points.push(points[0]);
    points
}

/// Twice what a ring encloses, positive clockwise as a page sees it.
fn enclosed(ring: &[Pt]) -> f64 {
    ring.windows(2)
        .map(|pair| pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1])
        .sum()
}

/// One thing an SVG is, on the board, in **fractions of the picture** — `y` of its height
/// — with every width still in widths of it.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnPiece {
    pub form: OwnForm,
    /// 0 to 1.
    pub alpha: f64,
    /// The groups it is in, outermost first.
    pub groups: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OwnForm {
    /// A closed outline and its colour — holes cut in along a line of no width — with the
    /// line round it when it has one: its colour and its width.
    Area {
        ring: Vec<Pt>,
        rgb: u32,
        line: Option<(u32, f64)>,
    },
    /// A line of one width.
    Stroke {
        points: Vec<Pt>,
        rgb: u32,
        width: f64,
    },
}

/// What the dialog says of an SVG's own shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnStats {
    /// Lines, each a stroke of its own.
    pub lines: usize,
    /// Filled shapes, with a line round them or not.
    pub areas: usize,
    /// Points across all of them.
    pub points: usize,
}

impl SvgShapes {
    /// The picture's width over its height, or `None` for a box that is not one.
    pub fn aspect(&self) -> Option<f64> {
        let [x, y, width, height] = self.frame;
        ([x, y, width, height].iter().all(|v| v.is_finite()) && width > 0.0 && height > 0.0)
            .then_some(width / height)
    }

    /// Every shape that can be seen, read into points.
    fn parts(&self) -> Vec<Part> {
        let Some(aspect) = self.aspect() else {
            return Vec::new();
        };
        let height = 1.0 / aspect;
        let [left, top, width, _] = self.frame;
        self.shapes
            .iter()
            .filter(|shape| shape.matrix.iter().all(|v| v.is_finite()))
            .filter_map(|shape| {
                let subs: Vec<SubPath> = match &shape.form {
                    SvgForm::Path { d } => svg_path::parse(d),
                    &SvgForm::Rect {
                        at: [x, y, w, h, rx, ry],
                    } => svg_path::rect(x, y, w, h, rx, ry),
                    &SvgForm::Ellipse {
                        at: [cx, cy, rx, ry],
                    } => svg_path::ellipse(cx, cy, rx, ry),
                    SvgForm::Corners { at, closed } => svg_path::corners(at, *closed),
                };
                let m = shape.matrix;
                // Straight to widths of the picture, so a curve is flattened in them.
                let to_picture = [
                    m[0] / width,
                    m[1] / width,
                    m[2] / width,
                    m[3] / width,
                    (m[4] - left) / width,
                    (m[5] - top) / width,
                ];
                let grown = (to_picture[0] * to_picture[3] - to_picture[1] * to_picture[2])
                    .abs()
                    .sqrt();
                let opacity = shape.opacity.clamp(0.0, 1.0);
                let line_width = shape.stroke_width.max(0.0) * grown;
                let line = Paint::of(&shape.stroke, shape.stroke_opacity * opacity)
                    .filter(|_| line_width > 0.0)
                    .map(|paint| Line {
                        paint,
                        width: line_width,
                        dashes: pattern(&shape.dashes, grown),
                        dash_from: shape.dash_from * grown,
                        flat_ends: shape.flat_ends,
                    });
                let fill = if shape.unread {
                    Some(Paint { rgb: 0, alpha: 1.0 })
                } else {
                    Paint::of(&shape.fill, shape.fill_opacity * opacity)
                };
                if fill.is_none() && line.is_none() {
                    return None;
                }
                let runs: Vec<Run> = subs
                    .iter()
                    .map(|sub| {
                        let points = sub.points(&to_picture, FLAT);
                        // One that ends where it began is as closed as one that says so.
                        let closed = points.len() >= 4 && points.first() == points.last();
                        Run { points, closed }
                    })
                    .filter(|run| !run.points.is_empty())
                    .collect();
                let bounds = Bounds::of(runs.iter().flat_map(|run| &run.points));
                let picture = Bounds {
                    min: [0.0, 0.0],
                    max: [1.0, height],
                };
                (!runs.is_empty() && bounds.meets(&picture)).then_some(Part {
                    runs,
                    bounds,
                    fill,
                    even_odd: shape.even_odd,
                    line,
                    groups: shape.groups.clone(),
                    unread: shape.unread,
                })
            })
            .collect()
    }

    /// The way a pen draws the picture along its own shapes, or `None` when that is no way
    /// to draw it: nothing in it can be seen, there is far too much of it
    /// ([`MOST_DRAWN`]), or it is **line art written as outlines** ([`outlines_of_lines`])
    /// — each line of the drawing a thin filled shape, both edges of which a pen would go
    /// along. Such a picture is read as pixels are, for the middle of its lines.
    ///
    /// In document order: each shape's line — or the edge of one that has only a colour —
    /// and then its colour. Two things depart from that, both because what is uncovered is
    /// the finished picture, in which the shapes already lie over one another:
    ///
    /// - **a colour waits for everything that lies on it.** Laid in at its own turn, the
    ///   sky would show the whole landscape at once; so a face is outlined, its eyes are
    ///   drawn, and then it is coloured round them;
    /// - **a line is drawn only where it is seen.** Where a shape hides it there is
    ///   nothing of it in the picture.
    pub fn lines(&self) -> Option<TraceLines> {
        let aspect = self.aspect()?;
        let height = 1.0 / aspect;
        let parts = self.parts();
        let count: usize = parts.iter().map(|part| part.runs.len()).sum();
        if parts.is_empty() || count > MOST_DRAWN || outlines_of_lines(&parts) {
            return None;
        }

        // The shape each colour is laid in after: the last that has to be drawn before it.
        let mut after: Vec<usize> = (0..parts.len()).collect();
        for under in (0..parts.len()).rev() {
            for over in (under + 1..parts.len()).rev() {
                if after[over] > after[under] && parts[under].lies_under(&parts[over]) {
                    after[under] = after[over];
                }
            }
        }

        let mut lines = TraceLines {
            aspect,
            ..TraceLines::default()
        };
        let fraction = |p: Pt| [p[0], p[1] * aspect];
        let mut drawn = false;
        for (index, part) in parts.iter().enumerate() {
            let hiding: Vec<&Part> = parts[index + 1..]
                .iter()
                .filter(|over| over.hides() && over.bounds.meets(&part.bounds))
                .collect();
            // The edge of a colour that ends where the picture does is no edge of anything.
            let on_the_edge = |p: Pt| {
                part.line.is_none()
                    && (p[0].min(1.0 - p[0]) < AT_THE_EDGE || p[1].min(height - p[1]) < AT_THE_EDGE)
            };
            let seen = |p: Pt| !on_the_edge(p) && !hiding.iter().any(|over| over.covers(p));
            let half = part
                .line
                .as_ref()
                .map_or(OUTLINE_HALF, |line| line.width / 2.0);
            let rgb = part
                .line
                .as_ref()
                .map(|line| line.paint)
                .or(part.fill)
                .map_or(0, |paint| paint.rgb);
            let mut strokes = 0;
            // What is no path has no edge to go along: it is only laid in.
            for run in part.runs.iter().filter(|_| !part.unread) {
                let mut points = run.points.clone();
                if part.line.is_none() && points.first() != points.last() {
                    // A colour closes the path it fills.
                    points.push(points[0]);
                }
                for stretch in line_in_picture(&points, height) {
                    for run in seen_runs(&stretch, seen) {
                        strokes += 1;
                        lines.stroke_colours.push(rgb);
                        lines.stroke_lengths.push(length_of(&run));
                        for p in run {
                            let [x, y] = fraction(p);
                            lines.strokes.extend([x, y, half]);
                        }
                    }
                }
            }
            let mut areas = 0;
            // Its own colour, then those that were waiting for it: the topmost first, as
            // each may be lying on the next.
            for under in (0..=index).rev().filter(|&under| after[under] == index) {
                let Some(paint) = parts[under].fill else {
                    continue;
                };
                for ring in filled_rings(&parts[under], height) {
                    areas += 1;
                    lines.area_colours.push(paint.rgb);
                    lines.area_lengths.push(length_of(&ring));
                    lines.areas.extend(ring.into_iter().flat_map(fraction));
                }
            }
            drawn |= strokes + areas > 0;
            lines.objects.extend([strokes, areas]);
        }
        drawn.then_some(lines)
    }

    /// The shapes as things on the board, bottom first, in fractions of the picture.
    ///
    /// A shape's colour is one closed outline for each separate part of it, its holes cut
    /// in. A plain line round a shape with one outline goes with it — one thing to a
    /// person, and one to change — and every other line is one of its own over it. What is
    /// no path is not here.
    pub fn pieces(&self) -> Vec<OwnPiece> {
        let Some(aspect) = self.aspect() else {
            return Vec::new();
        };
        let height = 1.0 / aspect;
        let placed = |points: Vec<Pt>| -> Vec<Pt> {
            points.into_iter().map(|p| [p[0], p[1] * aspect]).collect()
        };
        let mut pieces = Vec::new();
        for (index, part) in self.parts().iter().enumerate() {
            if part.unread {
                continue;
            }
            let mut put = |form: OwnForm, alpha: f64| {
                pieces.push(OwnPiece {
                    form,
                    alpha,
                    groups: part.groups.clone(),
                });
            };
            let rings = part.fill.map_or(Vec::new(), |_| filled_rings(part, height));
            // The line goes with the colour when they are round the same one outline, as
            // strong as each other, and nothing of either was cut off.
            let inside = part.bounds.min[0] >= 0.0
                && part.bounds.min[1] >= 0.0
                && part.bounds.max[0] <= 1.0
                && part.bounds.max[1] <= height;
            let together = part.line.as_ref().filter(|line| {
                inside
                    && line.dashes.is_empty()
                    && part.runs.len() == 1
                    && part.runs[0].closed
                    && rings.len() == 1
                    && part
                        .fill
                        .is_some_and(|fill| (fill.alpha - line.paint.alpha).abs() < 0.005)
            });
            if let Some(fill) = part.fill {
                for ring in rings {
                    put(
                        OwnForm::Area {
                            ring: placed(ring),
                            rgb: fill.rgb,
                            line: together.map(|line| (line.paint.rgb, line.width)),
                        },
                        fill.alpha,
                    );
                }
            }
            let Some(line) = part.line.as_ref().filter(|_| together.is_none()) else {
                continue;
            };
            let mut groups = part.groups.clone();
            if !line.dashes.is_empty() {
                // One line to a person, so its dashes are a group of their own.
                groups.push(u32::MAX - u32::try_from(index).unwrap_or(0));
            }
            for run in &part.runs {
                // Cut into its dashes along the whole of it, and then to the picture: a
                // line that begins outside is as far into its pattern where it comes in.
                for dash in dashed(&run.points, line) {
                    for stretch in line_in_picture(&dash, height) {
                        let whole = run.closed && stretch.len() == run.points.len();
                        let points = if line.flat_ends && !whole {
                            shortened(&stretch, line.width / 2.0)
                        } else {
                            stretch
                        };
                        if points.is_empty() {
                            continue;
                        }
                        pieces.push(OwnPiece {
                            form: OwnForm::Stroke {
                                points: placed(points),
                                rgb: line.paint.rgb,
                                width: line.width,
                            },
                            alpha: line.paint.alpha,
                            groups: groups.clone(),
                        });
                    }
                }
            }
        }
        pieces
    }

    /// What [`Self::pieces`] comes to, for the dialog.
    pub fn stats(&self) -> OwnStats {
        self.pieces()
            .iter()
            .fold(OwnStats::default(), |mut stats, piece| {
                match &piece.form {
                    OwnForm::Area { ring, .. } => {
                        stats.areas += 1;
                        stats.points += ring.len();
                    }
                    OwnForm::Stroke { points, .. } => {
                        stats.lines += 1;
                        stats.points += points.len();
                    }
                }
                stats
            })
    }

    /// A picture of [`Self::pieces`], for the dialog: what would be put on the board, with
    /// what is lost of the original already lost.
    pub fn preview(&self) -> String {
        use std::fmt::Write;
        let aspect = self.aspect().unwrap_or(1.0);
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1000\" height=\"{0:.1}\" viewBox=\"0 0 1000 {0:.1}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
            1000.0 / aspect
        );
        for piece in self.pieces() {
            let points = match &piece.form {
                OwnForm::Area { ring, .. } => ring,
                OwnForm::Stroke { points, .. } => points,
            };
            let mut d = String::new();
            for (index, p) in points.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{:.2} {:.2}",
                    if index == 0 { "M" } else { "L" },
                    p[0] * 1000.0,
                    p[1] * 1000.0 / aspect
                );
            }
            let line = |rgb: u32, width: f64| {
                format!(
                    "stroke=\"#{rgb:06x}\" stroke-width=\"{:.2}\"",
                    width * 1000.0
                )
            };
            let look = match &piece.form {
                OwnForm::Area { rgb, line: own, .. } => format!(
                    "fill=\"#{rgb:06x}\" {}",
                    own.map_or(String::new(), |(rgb, width)| line(rgb, width))
                ),
                OwnForm::Stroke { rgb, width, .. } => {
                    format!("fill=\"none\" {}", line(*rgb, *width))
                }
            };
            let _ = write!(
                svg,
                "<path d=\"{d}\" {look} opacity=\"{:.3}\"/>",
                piece.alpha
            );
        }
        svg.push_str("</svg>");
        svg
    }
}

fn length_of(points: &[Pt]) -> u32 {
    u32::try_from(points.len()).unwrap_or(u32::MAX)
}

/// Whether the picture is line art written as outlines: no line anywhere, and most of what
/// edge there is goes round shapes far thinner than they are long.
///
/// ponytail: a guess from two numbers a sub-path — how wide it is on average (twice what
/// it encloses over its edge) and how far from a disc. A page of thin separate bars (a bar
/// chart, a barcode) reads as line art too, and is drawn along the middle of each bar.
fn outlines_of_lines(parts: &[Part]) -> bool {
    let (mut thin, mut all) = (0.0, 0.0);
    for part in parts.iter().filter(|part| !part.unread) {
        if part.line.is_some() {
            return false;
        }
        // All of a shape's rings together: a ring drawn as two circles is a thin line.
        let edge: f64 = part
            .runs
            .iter()
            .flat_map(|run| run.points.windows(2))
            .map(|pair| apart(pair[0], pair[1]))
            .sum();
        let height = part.bounds.max[1].max(0.0) + 1.0;
        let area: f64 = filled_rings(part, height)
            .iter()
            .map(|ring| enclosed(ring).abs() / 2.0)
            .sum();
        if edge <= 0.0 || area <= 0.0 {
            continue;
        }
        let width = 2.0 * area / edge;
        let stretched = edge * edge / (4.0 * std::f64::consts::PI * area);
        if width < THIN && stretched > STRETCHED {
            thin += edge;
        }
        all += edge;
    }
    all > 0.0 && thin / all > 0.6
}

/// `count` places along `points`, as far apart as each other.
fn spread_along(points: &[Pt], count: usize) -> Vec<Pt> {
    let length: f64 = points.windows(2).map(|p| apart(p[0], p[1])).sum();
    #[allow(clippy::cast_precision_loss)]
    let each = length / count as f64;
    let mut out = Vec::with_capacity(count);
    let mut next = each / 2.0;
    for pair in points.windows(2) {
        let step = apart(pair[0], pair[1]);
        while next < step && out.len() < count {
            out.push(toward(pair[0], pair[1], next / step));
            next += each;
        }
        next -= step;
    }
    out
}

/// The outlines a shape's colour is laid in by: one for each separate part of it, cut to
/// the picture, its holes cut in along a line of no width.
///
/// ponytail: sub-paths that cross each other are taken as standing apart or one inside the
/// other, whichever most of their points say. Right for letters, rings and icons; a
/// self-crossing star filled even-odd keeps its middle.
fn filled_rings(part: &Part, height: f64) -> Vec<Vec<Pt>> {
    let rings: Vec<Vec<Pt>> = part
        .runs
        .iter()
        .filter(|run| run.points.len() >= 3)
        .map(|run| {
            let mut ring = run.points.clone();
            if ring.first() != ring.last() {
                ring.push(ring[0]);
            }
            ring
        })
        .collect();
    // Asked all along its length and not at its corners: two bars that cross at their ends
    // have most of their corners in each other and next to nothing else.
    let looks: Vec<Vec<Pt>> = rings.iter().map(|ring| spread_along(ring, 32)).collect();
    let held_by = |inner: usize, outer: usize| {
        let held = looks[inner]
            .iter()
            .filter(|&&p| turns_round(&rings[outer], p) != 0)
            .count();
        2 * held > looks[inner].len()
    };
    let mut outers: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut holes: Vec<usize> = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        let way = |ring: &[Pt]| if enclosed(ring) < 0.0 { -1 } else { 1 };
        let (mut turns, mut depth) = (0, 0);
        for (other, outer) in rings.iter().enumerate() {
            // Of two that lie on each other, the first holds the second.
            let holds = other != index
                && held_by(index, other)
                && !(other > index && held_by(other, index));
            if holds {
                turns += way(outer);
                depth += 1;
            }
        }
        let (outside, within) = if part.even_odd {
            (depth % 2 != 0, depth % 2 == 0)
        } else {
            (turns != 0, turns + way(ring) != 0)
        };
        match (outside, within) {
            (false, true) => outers.push((index, Vec::new())),
            (true, false) => holes.push(index),
            // The same on both sides of it: no edge of the colour at all.
            _ => {}
        }
    }
    for hole in holes {
        // In the smallest it is in.
        if let Some((_, inside)) = outers
            .iter_mut()
            .filter(|(outer, _)| held_by(hole, *outer))
            .min_by(|a, b| {
                enclosed(&rings[a.0])
                    .abs()
                    .total_cmp(&enclosed(&rings[b.0]).abs())
            })
        {
            inside.push(hole);
        }
    }
    let open = |ring: Vec<Pt>| -> Vec<Point> {
        ring[..ring.len().saturating_sub(1)]
            .iter()
            .map(|p| Point { x: p[0], y: p[1] })
            .collect()
    };
    outers
        .into_iter()
        .filter_map(|(outer, holes)| {
            let mut ring = open(ring_in_picture(&rings[outer], height));
            if ring.len() < 3 {
                return None;
            }
            for hole in holes {
                let hole = open(ring_in_picture(&rings[hole], height));
                if hole.len() >= 3 {
                    ring = splice_hole_into_ring(&ring, &hole);
                }
            }
            let mut ring: Vec<Pt> = ring.iter().map(|p| [p.x, p.y]).collect();
            ring.push(ring[0]);
            Some(ring)
        })
        .collect()
}

/// The finest a pattern of dashes may be, in widths: under it a broken line is a line.
const FINEST: f64 = 0.0005;

/// A line's dashes in widths of the picture, `grown` from the shape's own numbers: twice
/// over when there is an odd number of them, as SVG reads them. Empty for none, and for a
/// pattern with no gap in it or too fine to be one.
fn pattern(dashes: &[f64], grown: f64) -> Vec<f64> {
    let mut dashes: Vec<f64> = dashes.iter().map(|d| d.max(0.0) * grown).collect();
    if dashes.len() % 2 != 0 {
        dashes.extend(dashes.clone());
    }
    let gaps: f64 = dashes.iter().skip(1).step_by(2).sum();
    if gaps <= 0.0 || dashes.iter().sum::<f64>() < FINEST {
        return Vec::new();
    }
    dashes
}

/// The most dashes one line is cut into. One that asks for more — a line that runs a
/// billion units past the picture's edge does — is taken as whole: what it would come to is
/// more than a board holds, and counting it out would stop the page.
const MOST_DASHES: f64 = 20_000.0;

/// `points` cut into `line`'s dashes — or as they are, for one that is not broken, or that
/// is broken into too many ([`MOST_DASHES`]). A dash of no length is a dot, and is there
/// only for a line with round ends.
fn dashed(points: &[Pt], line: &Line) -> Vec<Vec<Pt>> {
    let whole: f64 = line.dashes.iter().sum();
    let long: f64 = points.windows(2).map(|pair| apart(pair[0], pair[1])).sum();
    #[allow(clippy::cast_precision_loss)]
    let count = long / whole * line.dashes.len() as f64;
    // Said this way round, a length that is not a number is too many as well.
    if line.dashes.is_empty() || !(count <= MOST_DASHES) {
        return vec![points.to_vec()];
    }
    let mut into = line.dash_from.rem_euclid(whole);
    let mut index = 0;
    while into >= line.dashes[index] && index + 1 < line.dashes.len() {
        into -= line.dashes[index];
        index += 1;
    }
    let mut left = line.dashes[index] - into;
    let mut out: Vec<Vec<Pt>> = Vec::new();
    let mut dash: Vec<Pt> = if index % 2 == 0 {
        vec![points[0]]
    } else {
        Vec::new()
    };
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = apart(a, b);
        let mut gone = 0.0;
        while length - gone > left {
            gone += left;
            let at = toward(a, b, gone / length);
            if index % 2 == 0 {
                dash.push(at);
                out.push(std::mem::take(&mut dash));
            } else {
                dash = vec![at];
            }
            index = (index + 1) % line.dashes.len();
            left = line.dashes[index];
        }
        left -= length - gone;
        if index % 2 == 0 {
            dash.push(b);
        }
    }
    let dot = |dash: &[Pt]| dash.windows(2).all(|pair| apart(pair[0], pair[1]) < 1e-9);
    // One that would begin where the line ends is not begun.
    if dash.len() >= 2 && !dot(&dash) {
        out.push(dash);
    }
    out.retain(|dash| !(line.flat_ends && dot(dash)));
    out
}

/// `points` with `by` taken off each end along its length — for a line whose ends are flat
/// drawn by a pen whose ends are round, so that it still ends where it did. One no longer
/// than it is wide comes to a dot in its middle, and a sliver of one to nothing.
fn shortened(points: &[Pt], by: f64) -> Vec<Pt> {
    let length: f64 = points.windows(2).map(|p| apart(p[0], p[1])).sum();
    if length < 0.7 * by {
        return Vec::new();
    }
    // Never quite to its middle, so that something is left of it.
    let by = by.min(length * 0.49);
    let trimmed = |points: Vec<Pt>| -> Vec<Pt> {
        let mut left = by;
        for (index, pair) in points.windows(2).enumerate() {
            let step = apart(pair[0], pair[1]);
            if step > left {
                let mut kept = vec![toward(pair[0], pair[1], left / step)];
                kept.extend_from_slice(&points[index + 1..]);
                return kept;
            }
            left -= step;
        }
        points
    };
    let mut back = trimmed(points.to_vec());
    back.reverse();
    let mut out = trimmed(back);
    out.reverse();
    out
}

/// The turn at `b` between `a` and `c`, in radians, 0 straight on.
fn turn_at(a: Pt, b: Pt, c: Pt) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0])
        .atan2(u[0] * v[0] + u[1] * v[1])
        .abs()
}

/// Sharper than this is a corner, in radians: forty degrees.
const CORNER: f64 = 0.7;

/// `points`, those of a line `width` wide, with two more on each straight run beside a
/// corner, close to it: what a pen's stroke needs to keep the corner sharp, as its line is
/// smoothed through its points (`freehand.rs` › `corners`) — and close, because a stroke
/// narrows into a corner from the point before it.
pub(crate) fn with_corners_held(points: &[Pt], width: f64) -> Vec<Pt> {
    let count = points.len();
    if count < 3 {
        return points.to_vec();
    }
    let looped = points[0] == points[count - 1];
    let sharp = |index: usize| {
        let (before, after) = if index == 0 || index + 1 == count {
            if !looped {
                return false;
            }
            (points[count - 2], points[1])
        } else {
            (points[index - 1], points[index + 1])
        };
        turn_at(before, points[index], after) > CORNER
    };
    let mut out = vec![points[0]];
    for index in 1..count {
        let (a, b) = (points[index - 1], points[index]);
        // A step from the corner and another, or a fifth of the run when it is short.
        let step = (0.6 * width / apart(a, b).max(1e-9)).min(0.2);
        if sharp(index - 1) {
            out.extend([toward(a, b, step), toward(a, b, 2.0 * step)]);
        }
        if sharp(index) {
            out.extend([toward(a, b, 1.0 - 2.0 * step), toward(a, b, 1.0 - step)]);
        }
        out.push(b);
    }
    out
}
