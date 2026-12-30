//! A picture's line plan: the strokes a pen would draw it with, kept with the picture.
//!
//! **A fresh design (2026-12-29); no oracle** — Excalidraw animates nothing. It is how the
//! tools made for whiteboard videos draw a picture someone brought in (Doodly's draw
//! path, VideoScribe's reveal stroke), worked out here instead of clicked in by hand.
//!
//! The plan is **read off the picture's pixels elsewhere** — by `draw-trace`, in a Web
//! Worker (`crates/draw-trace/src/plan`) — and arrives as [`TraceLines`]: each mark's
//! middle line with half its width at every point, each colour area's outline, object by
//! object in the order a hand would take them. Two things are made of that here.
//!
//! - **Kept with the picture** ([`DrawPlan`], `DrawElement::draw_plan`, `drawPlan` on the
//!   wire): what `Enter: Draw` uncovers the picture along (`render/reveal.rs` ›
//!   `uncover`). Only what an uncovering needs — where each line runs and how fat a line
//!   has to be to cover it, and each area's outline — packed small, because it travels
//!   with the element. Stored, not worked out again at play time, so every machine draws
//!   the picture in the same order: two browsers do not scale a picture down to the very
//!   same pixels.
//! - **Put on the board as lines** (`engine/vectorize.rs` › `vectorize_to_lines`), from
//!   the full [`TraceLines`], widths and colours and all.
//!
//! Every coordinate, in both, is a **fraction of the picture** — `0, 0` its top-left
//! corner, `1, 1` its bottom-right — and a width is a fraction of the picture's width, so
//! the plan is the picture's however its element is sized, turned or mirrored.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A picture's marks as `draw-trace` hands them over (`FlatLines` there): typed arrays,
/// not JSON, as a trace's rings are.
///
/// `objects` holds two numbers a thing in the picture: how many strokes it has, then how
/// many areas. Strokes and areas are listed object by object, in order. A stroke is
/// `stroke_lengths[i]` points in colour `stroke_colours[i]` (`0xRRGGBB`), taken in turn
/// from `strokes` three numbers a point: `x`, `y`, and half the mark's width there. An
/// area is `area_lengths[i]` points taken in turn from `areas`, two a point, closed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceLines {
    pub objects: Vec<u32>,
    pub stroke_colours: Vec<u32>,
    pub stroke_lengths: Vec<u32>,
    pub strokes: Vec<f64>,
    pub area_colours: Vec<u32>,
    pub area_lengths: Vec<u32>,
    pub areas: Vec<f64>,
    /// The outline of what the picture is drawn on, two numbers a point — empty when
    /// that is white paper, which the board is already — and its colour. No mark: laid
    /// under the drawn lines (`vectorize_to_lines`), and no part of a [`DrawPlan`], which
    /// is the way the marks are drawn.
    pub ground: Vec<f64>,
    pub ground_colour: u32,
    /// The picture's width over its height, as it was read.
    pub aspect: f64,
}

/// One stroke of a [`TraceLines`]: its colour, and its points as `x, y, half-width`.
pub struct TracedStroke<'a> {
    pub rgb: u32,
    pub points: &'a [[f64; 3]],
}

/// One area of a [`TraceLines`]: its colour, and its outline as `x, y`.
pub struct TracedArea<'a> {
    pub rgb: u32,
    pub ring: &'a [[f64; 2]],
}

impl TraceLines {
    /// Whether the arrays describe a picture's marks at all: the check at the trust
    /// boundary. The counts add up, every colour is one, every number is finite, and the
    /// shape is a shape.
    pub fn well_formed(&self) -> bool {
        let sum = |counts: &[u32]| {
            counts
                .iter()
                .try_fold(0usize, |sum, &n| sum.checked_add(n as usize))
        };
        let pairs = self.objects.as_chunks::<2>();
        let strokes: Option<usize> = pairs
            .0
            .iter()
            .try_fold(0usize, |sum, pair| sum.checked_add(pair[0] as usize));
        let areas: Option<usize> = pairs
            .0
            .iter()
            .try_fold(0usize, |sum, pair| sum.checked_add(pair[1] as usize));
        pairs.1.is_empty()
            && strokes == Some(self.stroke_lengths.len())
            && areas == Some(self.area_lengths.len())
            && self.stroke_colours.len() == self.stroke_lengths.len()
            && self.area_colours.len() == self.area_lengths.len()
            && sum(&self.stroke_lengths).and_then(|n| n.checked_mul(3)) == Some(self.strokes.len())
            && sum(&self.area_lengths).and_then(|n| n.checked_mul(2)) == Some(self.areas.len())
            && self
                .stroke_colours
                .iter()
                .chain(&self.area_colours)
                .all(|&rgb| rgb <= 0x00ff_ffff)
            && self
                .strokes
                .iter()
                .chain(&self.areas)
                .all(|value| value.is_finite())
            && stored_aspect(self.aspect).is_some()
            && self.ground.len().is_multiple_of(2)
            && (self.ground.is_empty() || self.ground.len() >= 6)
            && self.ground.iter().all(|value| value.is_finite())
            && self.ground_colour <= 0x00ff_ffff
    }

    /// What the picture is drawn on, when that is not white paper. Only for marks that
    /// are [`Self::well_formed`].
    pub fn ground(&self) -> Option<TracedArea<'_>> {
        (!self.ground.is_empty()).then(|| TracedArea {
            rgb: self.ground_colour,
            ring: self.ground.as_chunks::<2>().0,
        })
    }

    /// Each object's strokes and areas, in order. Only for marks that are
    /// [`Self::well_formed`].
    pub fn objects(&self) -> Vec<(Vec<TracedStroke<'_>>, Vec<TracedArea<'_>>)> {
        let (mut stroke, mut point) = (0usize, 0usize);
        let (mut area, mut corner) = (0usize, 0usize);
        let points = self.strokes.as_chunks::<3>().0;
        let corners = self.areas.as_chunks::<2>().0;
        self.objects
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[strokes, areas]| {
                let lines = (0..strokes)
                    .map(|_| {
                        let count = self.stroke_lengths[stroke] as usize;
                        let traced = TracedStroke {
                            rgb: self.stroke_colours[stroke],
                            points: &points[point..point + count],
                        };
                        stroke += 1;
                        point += count;
                        traced
                    })
                    .collect();
                let rings = (0..areas)
                    .map(|_| {
                        let count = self.area_lengths[area] as usize;
                        let traced = TracedArea {
                            rgb: self.area_colours[area],
                            ring: &corners[corner..corner + count],
                        };
                        area += 1;
                        corner += count;
                        traced
                    })
                    .collect();
                (lines, rings)
            })
            .collect()
    }
}

/// The order a picture's plan is drawn in. What nothing said means is the plan's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawOrder {
    /// As the plan has it: one thing at a time, as a page is read, the pen taking the
    /// nearest stroke next. "As it comes" to a person.
    #[default]
    Plan,
    /// From the left of the picture to its right.
    Across,
    /// From the top of the picture to its bottom.
    Down,
    /// From the edges of the picture in to its middle.
    Inward,
}

/// One line of a kept plan: where it runs, and how fat a line laid along it has to be to
/// cover the mark it was read from.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanLine {
    /// In fractions of the picture.
    pub points: Vec<[f64; 2]>,
    /// Half the covering line's width, as a fraction of the picture's width.
    pub half: f64,
}

/// One thing in the picture: its lines in the order a pen takes them, then its areas'
/// outlines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanObject {
    pub lines: Vec<PlanLine>,
    pub areas: Vec<Vec<[f64; 2]>>,
}

/// A picture's plan as it is kept with the picture.
///
/// Holds the text it is stored as beside what that text says, so that an element is
/// written back byte for byte as it was read and nothing is decoded twice.
#[derive(Clone, Debug)]
pub struct DrawPlan {
    text: String,
    /// The picture's width over its height, as the plan was read.
    pub aspect: f64,
    /// No lines to draw it along: a photograph. It is scribbled in.
    pub scribble: bool,
    pub objects: Vec<PlanObject>,
    /// [`Self::way`], worked out once.
    way: f64,
}

/// Two plans are one plan when they are stored as the same text.
impl PartialEq for DrawPlan {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

/// What a stored plan begins with: the first generation of the format.
const PREFIX: &str = "p1:";
/// The longest a stored plan may be, in characters — `MAX_DRAW_PLAN_LENGTH` in
/// `packages/contract/src/limits.ts`. A plan that would be longer is simplified until it
/// is not.
pub const MAX_DRAW_PLAN_LENGTH: usize = 48_000;
/// A covering line is this much wider than the widest the mark was measured, and a
/// little, so that a mark's soft edge is under it too.
const COVER: f64 = 1.25;
/// …and this fraction of the picture's width more: a pixel and a half of a picture a
/// thousand wide.
const COVER_MORE: f64 = 0.0015;
/// A coordinate is stored in sixteen bits: a sixty-five-thousandth of the picture.
const STEPS: f64 = 65_535.0;
/// A half-width is stored in sixteen bits of this many to the picture's width.
const HALF_STEPS: f64 = 16_384.0;
/// The most objects, and lines or areas in one, a stored plan counts in sixteen bits.
const MOST: usize = 65_535;

/// An aspect as a plan stores it, in thirty-two bits — `None` for one that is no aspect,
/// or is none any more once it is that short: too large for them, or too near nothing.
fn stored_aspect(aspect: f64) -> Option<f32> {
    #[allow(clippy::cast_possible_truncation)]
    let stored = aspect as f32;
    (stored.is_finite() && stored > 0.0).then_some(stored)
}

fn perpendicular(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    if length == 0.0 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / length
}

/// How many points of a line are simplified together: more than a pen's line has.
const STRETCH: usize = 1024;

/// Ramer, Douglas and Peucker's simplification of an open run: its two ends kept, and
/// where each [`STRETCH`] of it ends.
fn simplified(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let last = points.len() - 1;
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[last] = true;
    // A stretch at a time: a line can be written of which every point is asked about for
    // each one kept.
    let mut spans: Vec<(usize, usize)> = (0..last)
        .step_by(STRETCH)
        .map(|from| (from, (from + STRETCH).min(last)))
        .collect();
    for &(from, _) in &spans {
        keep[from] = true;
    }
    while let Some((from, to)) = spans.pop() {
        let (mut worst, mut index) = (0.0, from);
        for middle in from + 1..to {
            let gap = perpendicular(points[middle], points[from], points[to]);
            if gap > worst {
                worst = gap;
                index = middle;
            }
        }
        if worst > tolerance {
            keep[index] = true;
            spans.push((from, index));
            spans.push((index, to));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(point, kept)| kept.then_some(*point))
        .collect()
}

/// A ring, which begins and ends on one point, simplified in two halves so that it
/// keeps a far side to be measured against.
fn simplified_ring(ring: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if ring.len() < 5 {
        return ring.to_vec();
    }
    let middle = ring.len() / 2;
    let mut out = simplified(&ring[..=middle], tolerance);
    out.pop();
    out.extend(simplified(&ring[middle..], tolerance));
    out
}

impl DrawPlan {
    /// The plan of a picture with no lines to draw it along: it is scribbled in.
    pub fn scribbled() -> Self {
        Self::decode(&packed(1.0, true, &[])).expect("an empty plan reads back")
    }

    /// The plan to keep of `lines`: every stroke as a line fat enough to cover its mark,
    /// every area as its outline, simplified until the whole is short enough to store.
    /// `None` for marks that are not [`TraceLines::well_formed`], that hold nothing, or
    /// whose plan could not be read back from what it is stored as.
    pub fn of(lines: &TraceLines) -> Option<Self> {
        if !lines.well_formed() {
            return None;
        }
        let clamp = |v: f64| v.clamp(0.0, 1.0);
        let objects: Vec<PlanObject> = lines
            .objects()
            .into_iter()
            .take(MOST)
            .map(|(strokes, areas)| PlanObject {
                lines: strokes
                    .iter()
                    .take(MOST)
                    .filter(|stroke| !stroke.points.is_empty())
                    .map(|stroke| {
                        let widest = stroke.points.iter().map(|p| p[2]).fold(0.0, f64::max);
                        PlanLine {
                            points: stroke
                                .points
                                .iter()
                                .map(|p| [clamp(p[0]), clamp(p[1])])
                                .collect(),
                            half: COVER * widest.max(0.0) + COVER_MORE,
                        }
                    })
                    .collect(),
                areas: areas
                    .iter()
                    .take(MOST)
                    .filter(|area| area.ring.len() >= 3)
                    .map(|area| {
                        area.ring
                            .iter()
                            .map(|p| [clamp(p[0]), clamp(p[1])])
                            .collect()
                    })
                    .collect(),
            })
            .filter(|object| !object.lines.is_empty() || !object.areas.is_empty())
            .collect();
        if objects.is_empty() {
            return None;
        }
        // A thousandth of the picture is finer than a covering line needs; coarser by
        // half again each time, until it fits.
        let mut tolerance = 0.001;
        loop {
            let fitted: Vec<PlanObject> = objects
                .iter()
                .map(|object| PlanObject {
                    lines: object
                        .lines
                        .iter()
                        .map(|line| PlanLine {
                            points: simplified(&line.points, tolerance),
                            half: line.half,
                        })
                        .collect(),
                    areas: object
                        .areas
                        .iter()
                        .map(|ring| simplified_ring(ring, tolerance))
                        .filter(|ring| ring.len() >= 3)
                        .collect(),
                })
                .collect();
            let text = packed(lines.aspect, false, &fitted);
            if text.len() <= MAX_DRAW_PLAN_LENGTH {
                // Read back, so what is held is exactly what the text says.
                return Self::decode(&text);
            }
            if tolerance > 0.05 {
                return None;
            }
            tolerance *= 1.5;
        }
    }

    /// The text it is stored as.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Reads a stored plan. `None` for anything that is not one — a text of some other
    /// generation, one cut short, or one longer than [`MAX_DRAW_PLAN_LENGTH`], which this
    /// engine never writes and every save of the board would be refused for: a plan that
    /// cannot be read is no plan, and its picture is scribbled in.
    pub fn decode(text: &str) -> Option<Self> {
        if text.len() > MAX_DRAW_PLAN_LENGTH {
            return None;
        }
        let bytes = base64_decode(text.strip_prefix(PREFIX)?)?;
        let mut at = 0usize;
        let mut word = |bytes: &[u8]| -> Option<f64> {
            let pair = bytes.get(at..at + 2)?;
            at += 2;
            Some(f64::from(u16::from_le_bytes([pair[0], pair[1]])))
        };
        let aspect = f64::from(f32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?));
        let scribble = *bytes.get(4)? != 0;
        if !(aspect.is_finite() && aspect > 0.0) {
            return None;
        }
        let rest = &bytes[5..];
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let mut count = |rest: &[u8]| word(rest).map(|n| n as usize);
        let mut objects = Vec::new();
        for _ in 0..count(rest)? {
            let (lines, areas) = (count(rest)?, count(rest)?);
            let mut object = PlanObject::default();
            for _ in 0..lines {
                let half = count(rest)? as f64 / HALF_STEPS;
                let points = count(rest)?;
                let mut line = PlanLine {
                    points: Vec::with_capacity(points),
                    half,
                };
                for _ in 0..points {
                    #[allow(clippy::cast_precision_loss)]
                    line.points
                        .push([count(rest)? as f64 / STEPS, count(rest)? as f64 / STEPS]);
                }
                object.lines.push(line);
            }
            for _ in 0..areas {
                let points = count(rest)?;
                let mut ring = Vec::with_capacity(points);
                for _ in 0..points {
                    #[allow(clippy::cast_precision_loss)]
                    ring.push([count(rest)? as f64 / STEPS, count(rest)? as f64 / STEPS]);
                }
                object.areas.push(ring);
            }
            objects.push(object);
        }
        Some(Self {
            text: text.to_string(),
            aspect,
            scribble,
            way: way_through(&objects, aspect),
            objects,
        })
    }

    /// How long the pen's way through the plan is, in widths of the picture: every line's
    /// length, and for every area a way across it and back ([`area_way`]). What a
    /// picture's drawing takes its time from (`scene/playback.rs` › `draw_ms`).
    pub fn way(&self) -> f64 {
        self.way
    }

    /// The plan's objects in the order `order` draws them, each with its lines in that
    /// order too. Sorted afresh, not kept: a plan is some hundreds of lines.
    pub fn in_order(&self, order: DrawOrder) -> Vec<PlanObject> {
        let mut objects = self.objects.clone();
        let key = |points: &mut dyn Iterator<Item = [f64; 2]>| -> f64 {
            let (mut left, mut top, mut right, mut bottom) =
                (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for [x, y] in points {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
            match order {
                DrawOrder::Plan => 0.0,
                DrawOrder::Across => left,
                DrawOrder::Down => top,
                // The furthest from the middle first.
                DrawOrder::Inward => {
                    -((left + right) / 2.0 - 0.5).hypot(((top + bottom) / 2.0 - 0.5) / self.aspect)
                }
            }
        };
        if order == DrawOrder::Plan {
            return objects;
        }
        for object in &mut objects {
            object.lines.sort_by(|a, b| {
                key(&mut a.points.iter().copied()).total_cmp(&key(&mut b.points.iter().copied()))
            });
            object.areas.sort_by(|a, b| {
                key(&mut a.iter().copied()).total_cmp(&key(&mut b.iter().copied()))
            });
        }
        let all = |object: &PlanObject| -> Vec<[f64; 2]> {
            object
                .lines
                .iter()
                .flat_map(|line| line.points.iter().copied())
                .chain(object.areas.iter().flatten().copied())
                .collect()
        };
        objects
            .sort_by(|a, b| key(&mut all(a).into_iter()).total_cmp(&key(&mut all(b).into_iter())));
        behind_what_lies_on_them(objects)
    }
}

/// A plan as the text it is stored as, every number to the sixteen bits it is kept in.
fn packed(aspect: f64, scribble: bool, objects: &[PlanObject]) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    let word = |bytes: &mut Vec<u8>, value: f64| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let stored = value.round().clamp(0.0, STEPS) as u16;
        bytes.extend(stored.to_le_bytes());
    };
    #[allow(clippy::cast_possible_truncation)]
    bytes.extend((aspect as f32).to_le_bytes());
    bytes.push(u8::from(scribble));
    #[allow(clippy::cast_precision_loss)]
    let count = |n: usize| n.min(MOST) as f64;
    word(&mut bytes, count(objects.len()));
    for object in objects {
        word(&mut bytes, count(object.lines.len()));
        word(&mut bytes, count(object.areas.len()));
        for line in &object.lines {
            word(&mut bytes, line.half * HALF_STEPS);
            word(&mut bytes, count(line.points.len()));
            for point in &line.points {
                word(&mut bytes, point[0] * STEPS);
                word(&mut bytes, point[1] * STEPS);
            }
        }
        for ring in &object.areas {
            word(&mut bytes, count(ring.len()));
            for point in ring {
                word(&mut bytes, point[0] * STEPS);
                word(&mut bytes, point[1] * STEPS);
            }
        }
    }
    format!("{PREFIX}{}", crate::export::base64::encode(&bytes))
}

/// `objects`, each colour area that others lie wholly inside of — up to its very edge, as
/// a line that begins where the picture does — moved to after the last of them. What is
/// uncovered is the finished picture: an SVG's sky, sorted to the front as the leftmost
/// thing there is, would show the whole landscape in one go. The plan's own order has it
/// so already (`scene/svg_shapes.rs` › `SvgShapes::lines`).
fn behind_what_lies_on_them(mut objects: Vec<PlanObject>) -> Vec<PlanObject> {
    let bounds = |points: &[[f64; 2]]| {
        points.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(l, t, r, b), p| (l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1])),
        )
    };
    let boxes: Vec<_> = objects
        .iter()
        .map(|object| {
            let points: Vec<[f64; 2]> = object
                .lines
                .iter()
                .flat_map(|line| line.points.iter().copied())
                .chain(object.areas.iter().flatten().copied())
                .collect();
            bounds(&points)
        })
        .collect();
    let mut waiting: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
    for (index, object) in objects.iter_mut().enumerate() {
        for ring in std::mem::take(&mut object.areas) {
            let (l, t, r, b) = bounds(&ring);
            let last = (index + 1..boxes.len()).rev().find(|&later| {
                let (x0, y0, x1, y1) = boxes[later];
                l <= x0 && t <= y0 && x1 <= r && y1 <= b
            });
            match last {
                Some(last) => waiting.push((last, ring)),
                None => object.areas.push(ring),
            }
        }
    }
    // Of two that wait for the same thing, the one that may lie on the other first.
    waiting.sort_by(|a, b| area_way(&a.1, 1.0).total_cmp(&area_way(&b.1, 1.0)));
    for (last, ring) in waiting {
        objects[last].areas.push(ring);
    }
    objects
}

fn way_through(objects: &[PlanObject], aspect: f64) -> f64 {
    objects
        .iter()
        .map(|object| {
            object
                .lines
                .iter()
                .map(|line| line_way(&line.points, aspect))
                .sum::<f64>()
                + object
                    .areas
                    .iter()
                    .map(|ring| area_way(ring, aspect))
                    .sum::<f64>()
        })
        .sum()
}

/// How long a line is, in widths of the picture: its `y` is a fraction of the picture's
/// height, which is `1 / aspect` of its width.
pub fn line_way(points: &[[f64; 2]], aspect: f64) -> f64 {
    points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot((pair[1][1] - pair[0][1]) / aspect))
        .sum()
}

/// How long laying an area in counts for, in widths of the picture: once and a half
/// round half its box. A colour is brushed in quicker than its outline was drawn.
pub fn area_way(ring: &[[f64; 2]], aspect: f64) -> f64 {
    let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &[x, y] in ring {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    if ring.is_empty() {
        return 0.0;
    }
    1.5 * ((right - left) + (bottom - top) / aspect)
}

/// How much quicker a pen goes from one line of a picture to the next than along one.
const LIFTED_SPEED: f64 = 3.0;

/// One line or one colour area of a picture a pen is seen drawing: when, as shares of the
/// time its plan is drawn in, and which stretch of the way through the plan it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenPiece {
    pub begins: f64,
    pub ends: f64,
    /// How far along the plan's way it begins, in widths of the picture, and how long it is.
    pub gone: f64,
    pub way: f64,
}

/// When a pen draws each line and each area of `objects`, in order: with the time it takes
/// to be lifted and put down again between them. By itself a picture is drawn without a
/// moment between its lines (`render/reveal.rs` › `uncover`), and the pen would be half-way
/// across it while the next line was already being drawn.
pub fn pen_pieces(objects: &[PlanObject], aspect: f64) -> Vec<PenPiece> {
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot((a[1] - b[1]) / aspect);
    let mut pieces = Vec::new();
    let mut at: Option<[f64; 2]> = None;
    let (mut clock, mut gone) = (0.0, 0.0);
    let mut piece = |from: [f64; 2], to: [f64; 2], way: f64| {
        clock += at.map_or(0.0, |at| far(at, from) / LIFTED_SPEED);
        pieces.push(PenPiece {
            begins: clock,
            ends: clock + way,
            gone,
            way,
        });
        clock += way;
        gone += way;
        at = Some(to);
    };
    for object in objects {
        for line in &object.lines {
            if let (Some(from), Some(to)) = (line.points.first(), line.points.last()) {
                piece(*from, *to, line_way(&line.points, aspect));
            }
        }
        for ring in &object.areas {
            let (mut first, mut last) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in ring {
                first = [first[0].min(p[0]), first[1].min(p[1])];
                last = [last[0].max(p[0]), last[1].max(p[1])];
            }
            if !ring.is_empty() {
                piece(first, last, area_way(ring, aspect));
            }
        }
    }
    let whole = pieces
        .last()
        .map_or(1.0, |last| last.ends)
        .max(f64::MIN_POSITIVE);
    for piece in &mut pieces {
        piece.begins /= whole;
        piece.ends /= whole;
    }
    pieces
}

/// How far along its plan's way a picture is at `share` of the time a pen draws it in.
pub fn pen_gone(pieces: &[PenPiece], share: f64) -> f64 {
    let begun = pieces.partition_point(|piece| piece.begins <= share);
    begun.checked_sub(1).map_or(0.0, |index| {
        let piece = &pieces[index];
        let part = (share - piece.begins) / (piece.ends - piece.begins).max(f64::MIN_POSITIVE);
        piece.gone + piece.way * part.clamp(0.0, 1.0)
    })
}

/// Standard base64 with padding, read strictly: the alphabet `export/base64.rs` writes.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if text.len() % 4 != 0 {
        return None;
    }
    let value = |c: u8| -> Option<u32> {
        crate::export::base64::ALPHABET
            .iter()
            .position(|&letter| letter == c)
            .map(|index| index as u32)
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for (index, group) in text.chunks(4).enumerate() {
        let last = index + 1 == text.len() / 4;
        let padding = group.iter().rev().take_while(|&&c| c == b'=').count();
        if padding > 2 || (padding > 0 && !last) {
            return None;
        }
        let mut packed = 0u32;
        for &c in &group[..4 - padding] {
            packed = (packed << 6) | value(c)?;
        }
        packed <<= 6 * padding;
        let bytes = packed.to_be_bytes();
        out.extend_from_slice(&bytes[1..4 - padding]);
    }
    Some(out)
}

/// A plan on an element, as serde reads and writes it: a text, or nothing. **Anything
/// that is not a plan reads as no plan** — a number, a text of a later generation, a
/// text cut short — and never fails the element it is on: a picture with no plan is a
/// picture, scribbled in.
pub mod stored {
    use super::{Arc, DrawPlan};
    use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
    use serde::Serializer;

    pub fn serialize<S: Serializer>(
        plan: &Option<Arc<DrawPlan>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match plan {
            Some(plan) => serializer.serialize_str(plan.text()),
            None => serializer.serialize_none(),
        }
    }

    struct Reads;

    impl<'de> Visitor<'de> for Reads {
        type Value = Option<Arc<DrawPlan>>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a stored draw plan, or anything else for none")
        }

        fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
            Ok(DrawPlan::decode(text).map(Arc::new))
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D: Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            deserializer.deserialize_any(Reads)
        }

        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(None)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(None)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Arc<DrawPlan>>, D::Error> {
        deserializer.deserialize_any(Reads)
    }
}
