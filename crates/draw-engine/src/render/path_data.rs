//! Geometry as SVG path data, simplified to what the zoom can show.
//!
//! The painter used to build every path one call at a time — `moveTo`, `lineTo`,
//! `quadraticCurveTo` — and each call crosses from WASM into JavaScript. A freehand stroke
//! of 150 samples is an outline of 300 points, so 300 crossings; a board of 2,000 strokes
//! was 600,000 of them **per frame**, because freehand strokes were not cached at all.
//! Measured at 15% zoom on such a board, a frame took 105ms.
//!
//! Two changes live here, both pure so they are tested on the host:
//!
//! - **One string, one call.** A path is written out as SVG path data and handed to
//!   `new Path2D(d)` once. Building it is then a string in WASM memory and a single
//!   crossing, which matters for the paths that are rebuilt often — the stroke being drawn
//!   changes every frame.
//! - **Level of detail.** At 15% a 150-point stroke is a few dozen pixels long; three
//!   hundred curve segments draw it no better than thirty, and the browser rasterises every
//!   one of them. The outline is simplified to a tolerance in *device pixels*, so it is
//!   indistinguishable at the zoom it is drawn for and keeps full detail close up.

use std::fmt::Write;

use crate::freehand::{Beyond, Ink, Law, Pressed, Variability};
use crate::render::reveal::Uncovered;
use crate::render::sweep::{sweep, Sweep, SweepStep};

/// How far a simplified outline may stray from the true one, in device pixels.
///
/// A third of a pixel is below what antialiasing can show.
pub const LOD_TOLERANCE_PX: f64 = 0.33;

/// The most detail a path is built with: the level of the deepest zoom there is
/// (`MAX_ZOOM`, 2^33.2), on a display of two device pixels a pixel.
pub const MAX_LOD_LEVEL: i32 = 34;

/// The detail level for a zoom, as a power of two: 0 at 100%, -1 at 50%, -2 at 25%, and
/// so on down to -8; 1 at 200%, 2 at 400%, and so on up to [`MAX_LOD_LEVEL`].
///
/// Levels rather than the exact scale, so a cached path survives a zoom within its level
/// instead of being rebuilt on every wheel tick. Rounded **down**, so a path is always
/// built for a zoom at or below the one it is drawn at, and never shows less detail than
/// the tolerance allows.
///
/// It used to stop at 0, "never more detail than full" — which took a third of a *world*
/// unit for full, and that is ten pixels of error at 3000% and a third of a million at
/// 100,000,000%. The tolerance is a third of a device pixel at every zoom now.
pub fn lod_level(device_scale: f64) -> i32 {
    if !device_scale.is_finite() || device_scale <= 0.0 {
        return 0;
    }
    (device_scale.log2().floor() as i32).clamp(-8, MAX_LOD_LEVEL)
}

/// The decimals a path built at `level` is written with: two at 100% and under — a
/// hundredth of a unit, which nothing there can show — and one more for each factor of
/// ten the level zooms in by, so a written coordinate is never coarser than a thirtieth
/// of a device pixel.
pub fn decimals_for(level: i32) -> u32 {
    if level <= 0 {
        return 2;
    }
    // log10(2), rounded up: three levels are just under a decimal.
    2 + (f64::from(level) * std::f64::consts::LOG10_2).ceil() as u32
}

/// The simplification tolerance, in world units, for a detail level.
pub fn lod_tolerance(level: i32) -> f64 {
    LOD_TOLERANCE_PX / 2f64.powi(level)
}

/// Ramer-Douglas-Peucker: the fewest points that stay within `tolerance` of the line.
///
/// Iterative, so a stroke of thousands of samples cannot overflow the stack. The first
/// and last points are always kept.
pub fn simplify(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if points.len() <= 2 || tolerance <= 0.0 {
        return points.to_vec();
    }
    points
        .iter()
        .zip(kept(points, tolerance, &[]))
        .filter_map(|(p, kept)| kept.then_some(*p))
        .collect()
}

/// [`simplify`], with the points `corners` marks never dropped: a corner is the one point
/// of a run that the line has to go through (`freehand::corners`). What is kept, and
/// which of it is a corner. With nothing marked it keeps exactly what [`simplify`] keeps.
///
/// Each stretch between two corners is simplified by itself. That can keep other points
/// than [`simplify`] would have between them — which of a run's points stand for it
/// depends on where the run is taken to begin — and never one further than `tolerance`
/// from the line.
pub fn simplify_keeping(
    points: &[[f64; 2]],
    tolerance: f64,
    corners: &[bool],
) -> (Vec<[f64; 2]>, Vec<bool>) {
    let corner = |index: usize| corners.get(index).copied().unwrap_or(false);
    if points.len() <= 2 || tolerance <= 0.0 {
        return (points.to_vec(), (0..points.len()).map(corner).collect());
    }
    kept(points, tolerance, corners)
        .into_iter()
        .enumerate()
        .filter(|(_, kept)| *kept)
        .map(|(index, _)| (points[index], corner(index)))
        .unzip()
}

/// Past this a kept point of an outline is rounded off by a curve that can be seen, in
/// degrees.
const ROUNDED_DEG: f64 = 10.0;

/// [`simplify_keeping`] for the outline of a stroke with a width of its own: a point the
/// line turns at brings the two that were beside it.
///
/// The path is smoothed through half-way points ([`smooth_closed_corners_at`]), so a turn is
/// rounded off by as much as its neighbours are far. A corner read off a picture is turned
/// over three or four samples a pixel apart, none of them a corner by itself; simplified to
/// one with the whole of a side to each hand, it was cut across from the middle of one side
/// to the middle of the next, and what lay between that and the line's other side was ink. A
/// turn that keeps its own neighbours is rounded off as it was drawn, at any zoom.
fn simplify_turning(
    points: &[[f64; 2]],
    tolerance: f64,
    corners: &[bool],
) -> (Vec<[f64; 2]>, Vec<bool>) {
    if points.len() <= 2 || tolerance <= 0.0 {
        return simplify_keeping(points, tolerance, corners);
    }
    let corner = |index: usize| corners.get(index).copied().unwrap_or(false);
    let mut keep = kept(points, tolerance, corners);
    let held: Vec<usize> = (0..points.len()).filter(|index| keep[*index]).collect();
    // An outline is closed: its last point is beside its first.
    let (count, all) = (held.len(), points.len());
    for (index, &at) in held.iter().enumerate() {
        let (before, after) = (held[(index + count - 1) % count], held[(index + 1) % count]);
        let turn = crate::freehand::turn_between(points[before], points[at], points[after]);
        if !corner(at) && turn > ROUNDED_DEG {
            keep[(at + all - 1) % all] = true;
            keep[(at + 1) % all] = true;
        }
    }
    (0..points.len())
        .filter(|index| keep[*index])
        .map(|index| (points[index], corner(index)))
        .unzip()
}

/// Which of `points` Ramer-Douglas-Peucker keeps: the ends, everything `always` marks,
/// and whatever strays further than `tolerance` from the line through what is kept.
pub(super) fn kept(points: &[[f64; 2]], tolerance: f64, always: &[bool]) -> Vec<bool> {
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    for (index, marked) in always.iter().enumerate().take(points.len()) {
        keep[index] |= *marked;
    }
    // One stretch between each two points kept from the start.
    let fixed: Vec<usize> = (0..points.len()).filter(|index| keep[*index]).collect();
    let mut stack: Vec<(usize, usize)> = fixed.windows(2).map(|pair| (pair[0], pair[1])).collect();
    let limit = tolerance * tolerance;
    while let Some((first, last)) = stack.pop() {
        let (a, b) = (points[first], points[last]);
        let mut farthest = 0.0;
        let mut index = first;
        for (i, p) in points.iter().enumerate().take(last).skip(first + 1) {
            let d = squared_distance_to_segment(*p, a, b);
            if d > farthest {
                farthest = d;
                index = i;
            }
        }
        if farthest > limit {
            keep[index] = true;
            if index - first > 1 {
                stack.push((first, index));
            }
            if last - index > 1 {
                stack.push((index, last));
            }
        }
    }
    keep
}

fn squared_distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (x, y) = (a[0] + t * dx - p[0], a[1] + t * dy - p[1]);
    x * x + y * y
}

/// Writes a number with `decimals` decimals — two is a hundredth of a unit, below
/// anything that can be seen at 100% ([`decimals_for`]) — without going through the
/// general float formatter, which was a visible cost in the profile.
fn number(out: &mut String, value: f64, decimals: u32) {
    let unit = 10f64.powi(decimals as i32);
    let scaled = (value * unit).round();
    if !scaled.is_finite() {
        out.push('0');
        return;
    }
    // Past what an integer holds exactly, the general formatter has it: a coordinate that
    // large is no stroke's, and the digits lost are far under a pixel of anything.
    if scaled.abs() >= 9_007_199_254_740_992.0 {
        let _ = write!(out, "{value}");
        return;
    }
    let unit = unit as u64;
    let scaled = scaled as i64;
    if scaled < 0 {
        out.push('-');
    }
    let magnitude = scaled.unsigned_abs();
    let _ = write!(out, "{}", magnitude / unit);
    let fraction = magnitude % unit;
    if fraction != 0 {
        let _ = write!(out, ".{:0width$}", fraction, width = decimals as usize);
        // "1.50" and "1.5" are the same number; the shorter is less to parse.
        while out.ends_with('0') {
            out.pop();
        }
    }
}

fn point(out: &mut String, p: [f64; 2], decimals: u32) {
    number(out, p[0], decimals);
    out.push(' ');
    number(out, p[1], decimals);
}

/// A closed outline as path data, smoothed through the midpoints with quadratics — the
/// same curve the painter drew call by call: each point is the control point of a curve
/// ending half way to the next, which keeps the corners the samples would otherwise put
/// at every one of them.
pub fn smooth_closed_outline(outline: &[[f64; 2]]) -> String {
    smooth_closed_outline_at(outline, 2)
}

/// [`smooth_closed_outline`] written to `decimals` decimals: what a path built for a zoom
/// past 100% needs ([`decimals_for`]).
pub fn smooth_closed_outline_at(outline: &[[f64; 2]], decimals: u32) -> String {
    smooth_closed_corners_at(outline, &[], decimals)
}

/// [`smooth_closed_outline_at`], with the points `corners` marks **gone through** and not
/// rounded off: the line runs straight into a corner and straight out of it, to the
/// half-way point the next curve starts from. With nothing marked it is
/// [`smooth_closed_outline_at`], character for character.
///
/// A curve through the half-way points rounds every point off by as much as its
/// neighbours are far: nothing on a dense outline, and from the middle of one side to the
/// middle of the next on one simplified down to its corners — a square drawn as a
/// cushion. So where the line turns a corner (`freehand::corners`), it is a corner.
pub fn smooth_closed_corners_at(outline: &[[f64; 2]], corners: &[bool], decimals: u32) -> String {
    let mut out = String::with_capacity(outline.len() * 24);
    let Some(first) = outline.first() else {
        return out;
    };
    out.push('M');
    point(&mut out, *first, decimals);
    for i in 1..outline.len() {
        let current = outline[i];
        let next = outline[(i + 1) % outline.len()];
        let mid = [(current[0] + next[0]) / 2.0, (current[1] + next[1]) / 2.0];
        if corners.get(i).copied().unwrap_or(false) {
            out.push('L');
            point(&mut out, current, decimals);
            out.push('L');
            point(&mut out, mid, decimals);
        } else {
            out.push('Q');
            point(&mut out, current, decimals);
            out.push(' ');
            point(&mut out, mid, decimals);
        }
    }
    out.push('Z');
    out
}

/// The straight-sided closed outline through `corners`, written after what `out` has.
fn closed(out: &mut String, corners: &[[f64; 2]], decimals: u32) {
    for (index, corner) in corners.iter().enumerate() {
        out.push(if index == 0 { 'M' } else { 'L' });
        point(out, *corner, decimals);
    }
    if !corners.is_empty() {
        out.push('Z');
    }
}

/// A disc of radius `r` about `centre`, clockwise: two half turns, since an arc cannot be
/// a whole one.
fn disc(out: &mut String, [x, y, r]: [f64; 3], decimals: u32) {
    out.push('M');
    point(out, [x + r, y], decimals);
    for side in [x - r, x + r] {
        out.push('A');
        point(out, [r, r], decimals);
        out.push_str(" 0 1 1 ");
        point(out, [side, y], decimals);
    }
    out.push('Z');
}

/// What of a picture is uncovered (`render/reveal.rs` › `Uncovered`) as the clips that cut
/// the picture to it, one inside the other: none when nothing is, one path most of the
/// time, and two while a colour is being brushed in. `device_scale` is how many device
/// pixels one of the picture's own units is drawn over: what the coordinates are written
/// finely enough for ([`decimals_for`]). In hundredths whatever the zoom, a picture brought
/// in at 1,000,000% — a thousandth of a unit wide — was cut to nothing until it was all
/// there.
///
/// Every piece is closed and wound clockwise, as `Uncovered` hands them over, so the
/// canvas's non-zero rule reads each path as one region. The area being brushed in is the
/// picture where its outline **and** the marker's bands both are. That is not a region a
/// path can say, but it is what two clips leave: the lines with the outline, then the lines
/// with the bands — what is in both is the lines, and the outline where the marker has been.
pub fn uncovered_clips(uncovered: &Uncovered, device_scale: f64) -> Vec<String> {
    let decimals = decimals_for(lod_level(device_scale));
    let mut lines = String::with_capacity(64 * (uncovered.quads.len() + uncovered.discs.len()));
    for quad in &uncovered.quads {
        closed(&mut lines, quad, decimals);
    }
    for piece in &uncovered.discs {
        disc(&mut lines, *piece, decimals);
    }
    for area in &uncovered.areas {
        closed(&mut lines, area, decimals);
    }
    let Some(brushing) = &uncovered.brushing else {
        return if lines.is_empty() {
            Vec::new()
        } else {
            vec![lines]
        };
    };
    let mut with_outline = lines.clone();
    closed(&mut with_outline, &brushing.outline, decimals);
    let mut with_bands = lines;
    for band in &brushing.bands {
        closed(&mut with_bands, band, decimals);
    }
    vec![with_outline, with_bands]
}

/// One move, line or cubic of rough's output.
pub enum PathOp {
    Move([f64; 2]),
    Line([f64; 2]),
    Cubic([f64; 6]),
}

/// A sequence of ops as path data.
pub fn ops(ops: impl IntoIterator<Item = PathOp>) -> String {
    let mut out = String::new();
    for op in ops {
        match op {
            PathOp::Move(p) => {
                out.push('M');
                point(&mut out, p, 2);
            }
            PathOp::Line(p) => {
                out.push('L');
                point(&mut out, p, 2);
            }
            PathOp::Cubic([x1, y1, x2, y2, x, y]) => {
                out.push('C');
                point(&mut out, [x1, y1], 2);
                out.push(' ');
                point(&mut out, [x2, y2], 2);
                out.push(' ');
                point(&mut out, [x, y], 2);
            }
        }
    }
    out
}

/// The outline a freehand stroke is filled from when the view is at `detail_scale`, and
/// the scale that outline is drawn at.
///
/// A stroke made at depth (`size_scale`) is the stroke it stands for at 100%: its points
/// and its width are divided by its scale, the outline is built and simplified there, and
/// the canvas scales it back. Built in its own units it was wrong three ways at once —
/// the nib's taper is a speed in units a sample (`freehand::FULL_SPEED`), the
/// simplification is a third of a pixel *at 100%*, and the path is written in hundredths —
/// so a wave drawn at 10,000% was a straight hairline, and a stroke drawn at 10% was
/// always the thin end of the nib.
///
/// Empty when there is nothing to fill: fewer than two samples.
pub fn freehand_outline(
    points: &[[f64; 2]],
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> (Vec<[f64; 2]>, f64) {
    let shape = freehand_shape(points, stroke_width, size_scale, detail_scale);
    (shape.outline, shape.scale)
}

/// What a freehand stroke is filled from: its outline, which points of that are corners,
/// and the scale the outline is drawn at ([`freehand_outline`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FreehandShape {
    pub outline: Vec<[f64; 2]>,
    /// As long as `outline`: the points the line goes through and does not round off.
    pub corners: Vec<bool>,
    pub scale: f64,
}

/// [`freehand_outline`], with its corners (`freehand::corners`): the two points of each,
/// one on each side of the line, are never simplified away, so both sides keep the corner
/// at the same place and the line is as wide round it as it is along a side.
pub fn freehand_shape(
    points: &[[f64; 2]],
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> FreehandShape {
    freehand_shape_cut(points, Beyond::NONE, stroke_width, size_scale, detail_scale)
}

/// [`freehand_shape`] for a stroke cut from a longer one: `beyond` are the samples that
/// stroke had past each cut end, in the units of `points` (`freehand::stroke_outline_cut`).
/// With none it is [`freehand_shape`].
pub fn freehand_shape_cut(
    points: &[[f64; 2]],
    beyond: Beyond<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> FreehandShape {
    freehand_shape_of(
        Ink {
            points,
            beyond,
            pressed: Pressed::NONE,
            variability: None,
        },
        stroke_width,
        size_scale,
        detail_scale,
    )
}

/// [`freehand_shape_cut`] for any stroke, one that carries its own width included
/// (`ink.pressed`, `freehand::stroke_outline_of`): as wide at each sample as the pen
/// pressed there, with round ends. A pressure is a share of the width and has no unit, so
/// a stroke made at depth has the pressures it would have at 100%. With none stored it is
/// [`freehand_shape_cut`].
pub fn freehand_shape_of(
    ink: Ink<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> FreehandShape {
    let (points, beyond) = (ink.points, ink.beyond);
    let scale = if size_scale.is_finite() && size_scale > 0.0 {
        size_scale
    } else {
        1.0
    };
    let at_100 = |samples: &[[f64; 2]]| -> Vec<[f64; 2]> {
        samples
            .iter()
            .map(|p| [p[0] / scale, p[1] / scale])
            .collect()
    };
    let unit: std::borrow::Cow<[[f64; 2]]> = if scale == 1.0 {
        points.into()
    } else {
        at_100(points).into()
    };
    let (outline, corners) = if beyond.is_none() && ink.pressures().is_none() {
        crate::freehand::stroke_outline_corners(
            &unit,
            stroke_width / scale,
            crate::freehand::THINNING,
        )
    } else {
        let (before, after) = (at_100(beyond.before), at_100(beyond.after));
        crate::freehand::stroke_outline_of(
            Ink {
                points: &unit,
                beyond: Beyond {
                    before: &before,
                    after: &after,
                },
                ..ink
            },
            stroke_width / scale,
            crate::freehand::THINNING,
        )
    };
    if outline.len() < 3 {
        return FreehandShape {
            outline: Vec::new(),
            corners: Vec::new(),
            scale,
        };
    }
    let tolerance = lod_tolerance(lod_level(detail_scale * scale));
    // A stroke whose width is worked out keeps the outline it always had, to the character.
    let (simplified, kept_corners) = if ink.pressures().is_some() {
        simplify_turning(&outline, tolerance, &corners)
    } else {
        simplify_keeping(&outline, tolerance, &corners)
    };
    // A stroke so small it simplifies away entirely still has to show up as something.
    if simplified.len() >= 3 {
        FreehandShape {
            outline: simplified,
            corners: kept_corners,
            scale,
        }
    } else {
        FreehandShape {
            outline,
            corners,
            scale,
        }
    }
}

/// The path a freehand stroke's ink is filled from, as path data in the units of the
/// stroke it stands for at 100% — the painter scales the canvas by `size_scale` — or
/// `None` for a stroke with no outline to fill. Smoothed through its half-way points and
/// straight through its corners ([`smooth_closed_corners_at`]), and written as finely as
/// the zoom it is built for can show ([`decimals_for`]): to hundredths, a short stroke
/// seen at 100,000% was a staircase of thousand-pixel steps.
pub fn freehand_path_data(
    points: &[[f64; 2]],
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> Option<String> {
    freehand_path_data_cut(points, Beyond::NONE, stroke_width, size_scale, detail_scale)
}

/// [`freehand_path_data`] for a stroke cut from a longer one ([`freehand_shape_cut`]).
pub fn freehand_path_data_cut(
    points: &[[f64; 2]],
    beyond: Beyond<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> Option<String> {
    freehand_path_data_of(
        Ink {
            points,
            beyond,
            pressed: Pressed::NONE,
            variability: None,
        },
        stroke_width,
        size_scale,
        detail_scale,
    )
}

/// [`freehand_path_data_cut`] for any stroke, one that carries its own width included
/// ([`freehand_shape_of`]).
pub fn freehand_path_data_of(
    ink: Ink<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> Option<String> {
    let level = lod_level(detail_scale * size_scale);
    if let Some([x, y]) = ink.dot(stroke_width) {
        // A dot is a circle, and is written as one.
        let scale = resolved_scale(size_scale);
        return Some(circle_path(
            [x / scale, y / scale],
            stroke_width / scale / 2.0,
            decimals_for(level),
        ));
    }
    if ink.is_swept() {
        let sweep = freehand_sweep(ink, stroke_width, size_scale, detail_scale)?;
        return Some(sweep_path(&sweep, decimals_for(level)));
    }
    let shape = freehand_shape_of(ink, stroke_width, size_scale, detail_scale);
    if shape.outline.len() < 3 {
        return None;
    }
    Some(smooth_closed_corners_at(
        &shape.outline,
        &shape.corners,
        decimals_for(level),
    ))
}

/// The scale a stroke's outline is built at: its own, or 1 for one that is no number.
fn resolved_scale(size_scale: f64) -> f64 {
    if size_scale.is_finite() && size_scale > 0.0 {
        size_scale
    } else {
        1.0
    }
}

/// What a round pen leaves along a stroke that says how it is drawn (`Ink::is_swept`), in
/// the units of the stroke it stands for at 100% and as fine as the view at `detail_scale`
/// shows: [`freehand_shape_of`] for those.
pub fn freehand_sweep(
    ink: Ink<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> Option<Sweep> {
    let scale = resolved_scale(size_scale);
    let at_100 = |samples: &[[f64; 2]]| -> Vec<[f64; 2]> {
        samples
            .iter()
            .map(|p| [p[0] / scale, p[1] / scale])
            .collect()
    };
    let points = at_100(ink.points);
    let (before, after) = (at_100(ink.beyond.before), at_100(ink.beyond.after));
    sweep(
        Ink {
            points: &points,
            beyond: Beyond {
                before: &before,
                after: &after,
            },
            ..ink
        },
        stroke_width / scale,
        lod_tolerance(lod_level(detail_scale * scale)),
    )
}

fn sweep_path(sweep: &Sweep, decimals: u32) -> String {
    let mut out = String::with_capacity(sweep.steps.len() * 24 + 16);
    out.push('M');
    point(&mut out, sweep.from, decimals);
    for step in &sweep.steps {
        match step {
            SweepStep::Line(to) => {
                out.push('L');
                point(&mut out, *to, decimals);
            }
            SweepStep::Curve(control, to) => {
                out.push('Q');
                point(&mut out, *control, decimals);
                out.push(' ');
                point(&mut out, *to, decimals);
            }
        }
    }
    out.push('Z');
    out
}

/// A circle as path data: two half turns.
fn circle_path(centre: [f64; 2], radius: f64, decimals: u32) -> String {
    let mut out = String::from("M");
    let write = |out: &mut String, value: f64| number(out, value, decimals);
    write(&mut out, centre[0] - radius);
    out.push(' ');
    write(&mut out, centre[1]);
    for across in [2.0 * radius, -2.0 * radius] {
        out.push('a');
        write(&mut out, radius);
        out.push(' ');
        write(&mut out, radius);
        out.push_str(" 0 1 0 ");
        write(&mut out, across);
        out.push_str(" 0");
    }
    out.push('Z');
    out
}

/// The cache key of [`freehand_outline`]: everything it is made from.
pub fn freehand_key(
    points: &[[f64; 2]],
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> u64 {
    let key = freehand_fingerprint(points, stroke_width, lod_level(detail_scale * size_scale));
    if size_scale == 1.0 {
        key
    } else {
        key ^ size_scale.to_bits().rotate_left(21)
    }
}

/// [`freehand_key`] for a stroke cut from a longer one: the samples past its cut ends are
/// what its ink is made from too. With none it is [`freehand_key`], bit for bit.
pub fn freehand_key_cut(
    points: &[[f64; 2]],
    beyond: Beyond<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> u64 {
    let key = freehand_key(points, stroke_width, size_scale, detail_scale);
    if beyond.is_none() {
        return key;
    }
    // Each end told apart: the same samples before a stroke and after it are two inks.
    let past = |samples: &[[f64; 2]], salt: i32| {
        freehand_fingerprint(samples, stroke_width, salt).rotate_left(17)
    };
    key ^ past(beyond.before, -1) ^ past(beyond.after, -2).rotate_left(23)
}

/// [`freehand_key_cut`] for any stroke: how hard the pen pressed at each sample is what
/// the ink of a stroke that carries its own width is made from too, so two strokes
/// through the same points pressed differently are two paths. With none stored it is
/// [`freehand_key_cut`], bit for bit.
pub fn freehand_key_of(ink: Ink<'_>, stroke_width: f64, size_scale: f64, detail_scale: f64) -> u64 {
    let key = freehand_key_cut(
        ink.points,
        ink.beyond,
        stroke_width,
        size_scale,
        detail_scale,
    );
    // And what its width is read from: an even line, a line that varies and one that does
    // not say can go through the same points and are three inks — the last two only when
    // they are a dot ([`Ink::dot`]).
    let key = match ink.variability {
        None => key,
        Some(Variability::Constant) => return key ^ 0xa076_1d64_78bd_642f,
        Some(Variability::Variable) => key ^ 0xe703_7ed1_a0b4_28db,
    };
    if ink.law() == Law::Speed {
        return key;
    }
    // Each list told apart, as the samples past each end are.
    let pressed = ink.pressed;
    key ^ pressure_fingerprint(pressed.own, 0x9e37_79b9_7f4a_7c15)
        ^ pressure_fingerprint(pressed.before, 0xc2b2_ae3d_27d4_eb4f).rotate_left(29)
        ^ pressure_fingerprint(pressed.after, 0x1656_67b1_9e37_79f9).rotate_left(41)
}

/// A fingerprint of a list of pressures, as [`freehand_fingerprint`] is of the samples.
fn pressure_fingerprint(pressures: &[f64], salt: u64) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h: u64 = salt;
    let mut eat = |word: u64| {
        h = (h.rotate_left(5) ^ word).wrapping_mul(K);
    };
    eat(pressures.len() as u64);
    for pressure in pressures {
        eat(pressure.to_bits());
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h
}

/// A fast fingerprint of a freehand stroke's geometry at one detail level.
///
/// Word by word rather than byte by byte: the rough-shape key hashes bytes, which is fine
/// for a rectangle's handful of numbers and a real cost over a board of freehand strokes,
/// where it runs over every sample of every stroke on every frame. Everything that
/// changes the outline is in it — the samples, the width, the level — and nothing that
/// does not, so moving a stroke never rebuilds it.
pub fn freehand_fingerprint(points: &[[f64; 2]], stroke_width: f64, level: i32) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |word: u64| {
        h = (h.rotate_left(5) ^ word).wrapping_mul(K);
    };
    eat(points.len() as u64);
    eat(stroke_width.to_bits());
    eat(level as u64);
    for p in points {
        eat(p[0].to_bits());
        eat(p[1].to_bits());
    }
    // A final avalanche, so fingerprints that differ in one late word differ everywhere.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_built_for_a_deeper_zoom_is_written_finer() {
        assert_eq!(decimals_for(-8), 2);
        assert_eq!(decimals_for(0), 2);
        assert_eq!(decimals_for(1), 3);
        assert_eq!(
            decimals_for(4),
            4,
            "3000% is sixteen times: two more figures"
        );
        assert_eq!(decimals_for(MAX_LOD_LEVEL), 13);
        // Never coarser than a thirtieth of a device pixel at the level it is for.
        for level in 0..=MAX_LOD_LEVEL {
            let step = 10f64.powi(-(decimals_for(level) as i32)) * 2f64.powi(level);
            assert!(step <= 0.034, "level {level} writes steps of {step}px");
        }
        let mut out = String::new();
        number(&mut out, 0.000_123_456, 7);
        assert_eq!(out, "0.0001235");
        out.clear();
        number(&mut out, -12.5, 7);
        assert_eq!(out, "-12.5");
        out.clear();
        number(&mut out, 3.0, 13);
        assert_eq!(out, "3");
        // Too large for the fast path's integer: written whole rather than wrapped.
        out.clear();
        number(&mut out, 1e9, 13);
        assert_eq!(out, "1000000000");
        let fine = smooth_closed_outline_at(&[[0.0, 0.0], [0.001, 0.0], [0.001, 0.002]], 5);
        assert!(fine.contains("0.001") && fine.contains("0.002"), "{fine}");
        // At two decimals the same outline is a row of zeros: what a stroke made at
        // depth was, written in world units.
        assert_eq!(
            smooth_closed_outline(&[[0.0, 0.0], [0.001, 0.0], [0.001, 0.002]]),
            "M0 0Q0 0 0 0Q0 0 0 0Z"
        );
    }

    #[test]
    fn levels_are_powers_of_two_rounded_down() {
        assert_eq!(lod_level(1.0), 0);
        assert_eq!(lod_level(3.0), 1, "200% and over is built for 200%");
        assert_eq!(lod_level(30.0), 4);
        assert_eq!(lod_level(1e12), MAX_LOD_LEVEL);
        assert_eq!(lod_level(0.5), -1);
        assert_eq!(lod_level(0.15), -3, "15% is built for 12.5%, never for 25%");
        assert_eq!(lod_level(0.0001), -8);
        assert_eq!(lod_level(0.0), 0);
        assert_eq!(lod_level(f64::NAN), 0);
    }

    #[test]
    fn tolerance_is_a_third_of_a_pixel_at_the_level() {
        assert!((lod_tolerance(0) - LOD_TOLERANCE_PX).abs() < 1e-12);
        assert!((lod_tolerance(-3) - LOD_TOLERANCE_PX * 8.0).abs() < 1e-12);
    }

    #[test]
    fn simplifying_a_straight_run_keeps_its_ends() {
        let line: Vec<[f64; 2]> = (0..50).map(|i| [f64::from(i), 0.0]).collect();
        assert_eq!(simplify(&line, 0.1), vec![[0.0, 0.0], [49.0, 0.0]]);
    }

    #[test]
    fn simplifying_keeps_a_corner() {
        let mut path: Vec<[f64; 2]> = (0..20).map(|i| [f64::from(i), 0.0]).collect();
        path.extend((1..20).map(|i| [19.0, f64::from(i)]));
        assert_eq!(
            simplify(&path, 0.1),
            vec![[0.0, 0.0], [19.0, 0.0], [19.0, 19.0]]
        );
    }

    #[test]
    fn simplified_points_stay_within_the_tolerance() {
        // A wobbly curve: every original point must lie within the tolerance of the
        // simplified polyline, or the drawing visibly changed.
        let wobble: Vec<[f64; 2]> = (0..400)
            .map(|i| {
                let t = f64::from(i) * 0.05;
                [t * 10.0, (t * 3.0).sin() * 8.0 + (t * 17.0).sin() * 0.4]
            })
            .collect();
        let tolerance = 1.0;
        let kept = simplify(&wobble, tolerance);
        assert!(
            kept.len() < wobble.len() / 3,
            "{} of {}",
            kept.len(),
            wobble.len()
        );
        for p in &wobble {
            let nearest = kept
                .windows(2)
                .map(|w| squared_distance_to_segment(*p, w[0], w[1]))
                .fold(f64::INFINITY, f64::min);
            assert!(
                nearest.sqrt() <= tolerance + 1e-9,
                "{p:?} strayed {}",
                nearest.sqrt()
            );
        }
    }

    #[test]
    fn numbers_are_written_short_and_exact_to_a_hundredth() {
        let mut out = String::new();
        for v in [0.0, 1.0, -1.0, 1.5, 1.25, -0.004, 12.345, 1e6] {
            number(&mut out, v, 2);
            out.push(',');
        }
        assert_eq!(out, "0,1,-1,1.5,1.25,0,12.35,1000000,");
    }

    #[test]
    fn a_closed_outline_is_curves_through_midpoints() {
        let d = smooth_closed_outline(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        assert_eq!(d, "M0 0Q10 0 10 5Q10 10 5 5Z");
    }

    #[test]
    fn ops_are_written_in_order() {
        let d = ops([
            PathOp::Move([0.0, 0.0]),
            PathOp::Line([1.0, 2.0]),
            PathOp::Cubic([1.0, 1.0, 2.0, 2.0, 3.0, 3.0]),
        ]);
        assert_eq!(d, "M0 0L1 2C1 1 2 2 3 3");
    }

    #[test]
    fn the_fingerprint_changes_with_the_geometry_and_the_level_only() {
        let a = [[0.0, 0.0], [1.0, 1.0], [2.0, 0.5]];
        let mut b = a;
        b[2][1] = 0.6;
        let base = freehand_fingerprint(&a, 2.0, -3);
        assert_eq!(base, freehand_fingerprint(&a, 2.0, -3));
        assert_ne!(base, freehand_fingerprint(&b, 2.0, -3));
        assert_ne!(base, freehand_fingerprint(&a, 4.0, -3));
        assert_ne!(base, freehand_fingerprint(&a, 2.0, -2));
    }
}
