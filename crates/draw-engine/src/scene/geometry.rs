use std::cell::Cell;

use crate::camera::{Point, WorldBounds};
use crate::math::{bezier_point, catmull_rom_cubics, CURVE_TIGHTNESS};
use crate::scene::element::{DrawElement, DrawElementType};
use crate::scene::figure;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn normalize_rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x: if width < 0.0 { x + width } else { x },
        y: if height < 0.0 { y + height } else { y },
        width: width.abs(),
        height: height.abs(),
    }
}

/// Whether the element's geometry lives in its point list rather than in a width and
/// height.
///
/// For these, `x`/`y` is the position of the **first point**, not a corner of a box, and
/// `width`/`height` are the size of the point cloud rather than an offset from `x`. So
/// `x + width` is not the right edge and never was: an arrow whose tail is dragged past
/// its head has points running negative, and reading its box as `[x, x + width]` puts it
/// entirely to the right of where it is drawn.
pub fn is_point_based(element: &DrawElement) -> bool {
    matches!(
        element.kind,
        DrawElementType::Line | DrawElementType::Arrow | DrawElementType::Freedraw
    )
}

thread_local! {
    static POINT_BOXES: Cell<u64> = const { Cell::new(0) };
    static PATHS: Cell<u64> = const { Cell::new(0) };
}

/// How many times [`local_box`] has walked an element's points on this thread. A running
/// total, as [`crate::render::bounds::boxes_worked_out`] is: read it either side.
pub fn point_boxes_worked_out() -> u64 {
    POINT_BOXES.with(Cell::get)
}

/// How many paths [`drawn_path`] has built on this thread. A running total.
pub fn paths_walked() -> u64 {
    PATHS.with(Cell::get)
}

/// The boxes of one element, kept from one question to the next: [`local_box`] and
/// [`crate::render::bounds::render_bounds`], which read nothing but the element itself. And
/// the fingerprint of its shape, which reads nothing else either
/// ([`crate::render::cache::shape_fingerprint`]).
///
/// **Only an element the scene holds keeps any**, and only the scene says so: it empties
/// them wherever it changes an element, and it is the one place that does
/// (`scene/store.rs` › `held`, `change`). Every other element is somebody's own to edit
/// field by field, so its boxes are worked out each time they are asked for. A copy is
/// one of those: it starts with nothing kept.
#[derive(Default)]
pub struct KeptBoxes {
    on: Cell<bool>,
    local: Cell<Option<Rect>>,
    paints: Cell<Option<WorldBounds>>,
    shape: Cell<Option<u64>>,
}

impl KeptBoxes {
    pub(crate) fn on(&self) -> bool {
        self.on.get()
    }

    /// Keeps what is worked out from here on, and nothing from before.
    pub(in crate::scene) fn start(&self) {
        self.stop();
        self.on.set(true);
    }

    /// Lets go of what is kept, and keeps nothing until [`Self::start`].
    pub(in crate::scene) fn stop(&self) {
        self.on.set(false);
        self.local.set(None);
        self.paints.set(None);
        self.shape.set(None);
    }

    pub(crate) fn local(&self, work: impl FnOnce() -> Rect) -> Rect {
        self.kept(&self.local, work)
    }

    pub(crate) fn paints(&self, work: impl FnOnce() -> WorldBounds) -> WorldBounds {
        self.kept(&self.paints, work)
    }

    pub(crate) fn shape(&self, work: impl FnOnce() -> u64) -> u64 {
        self.kept(&self.shape, work)
    }

    fn kept<T: Copy>(&self, cell: &Cell<Option<T>>, work: impl FnOnce() -> T) -> T {
        if !self.on() {
            return work();
        }
        cell.get().unwrap_or_else(|| {
            let worked_out = work();
            cell.set(Some(worked_out));
            worked_out
        })
    }
}

/// A copy is its owner's to edit, so it keeps nothing.
impl Clone for KeptBoxes {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// What is kept of an element is no part of what it is.
impl PartialEq for KeptBoxes {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for KeptBoxes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptBoxes")
    }
}

/// Whether two boxes are the same one, number by number: a box kept and the one worked out
/// afresh. A number that is none is the same as another that is none.
pub(crate) fn same_box(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| *a == b || (a.is_nan() && b.is_nan()))
}

/// The points an element is measured by, when it is measured by its points.
fn measured_points(element: &DrawElement) -> Option<&[[f64; 2]]> {
    let points = element
        .points
        .as_deref()
        .filter(|_| is_point_based(element));
    points.filter(|points| !points.is_empty())
}

/// The element's own coordinate box, relative to `element.x` / `element.y`.
///
/// This is the region the geometry is generated into, and it is the single place that
/// knows how each kind of element is anchored. Everything that needs an element's extent
/// or its centre of rotation derives it from here, so the painter, the hit test and the
/// selection frame cannot disagree about where a shape is.
///
/// Worked out once for an element the scene holds, until it changes ([`KeptBoxes`]).
pub fn local_box(element: &DrawElement) -> Rect {
    let kept = element.boxes.local(|| {
        if measured_points(element).is_some() {
            POINT_BOXES.with(|boxes| boxes.set(boxes.get() + 1));
        }
        measured(element)
    });
    debug_assert!(
        {
            let now = measured(element);
            same_box(
                [kept.x, kept.y, kept.width, kept.height],
                [now.x, now.y, now.width, now.height],
            )
        },
        "the box kept of {} is not its own any more",
        element.id
    );
    kept
}

/// [`local_box`], worked out: nothing kept is read, and nothing is counted.
fn measured(element: &DrawElement) -> Rect {
    if let Some(points) = measured_points(element) {
        let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
        let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in points {
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
            max_x = max_x.max(p[0]);
            max_y = max_y.max(p[1]);
        }
        return Rect {
            x: min_x,
            y: min_y,
            width: max_x - min_x,
            height: max_y - min_y,
        };
    }
    // A shape is generated at the origin spanning its absolute size; the sign of the
    // extent is a mirror, applied by the painter, and does not move the local box.
    Rect {
        x: 0.0,
        y: 0.0,
        width: element.width.abs(),
        height: element.height.abs(),
    }
}

/// Where the element turns about, in its own coordinates.
///
/// Rotation happens about the centre of [`local_box`]. For a shape that is the middle of
/// its box, as before. For a line or arrow it is the middle of the points — which for a
/// leftward arrow is **behind** `x`, where `x + width / 2` would have put the pivot a
/// full width beyond its own tip.
pub fn local_center(element: &DrawElement) -> (f64, f64) {
    let b = local_box(element);
    (b.x + b.width / 2.0, b.y + b.height / 2.0)
}

/// Which axes the element is mirrored on, as a scale of +1 or -1.
///
/// A negative extent means "mirrored" **only for shapes**, where the extent is the whole
/// description of the geometry. A line or arrow carries its shape in its points, so
/// mirroring one reverses those points; the sign its width happens to have is a leftover
/// of how it was last written and means nothing. Reading it as a mirror would flip the
/// element twice, and would move its pivot outside itself.
pub fn mirror_signs(element: &DrawElement) -> (f64, f64) {
    if is_point_based(element) {
        return (1.0, 1.0);
    }
    (
        if element.width < 0.0 { -1.0 } else { 1.0 },
        if element.height < 0.0 { -1.0 } else { 1.0 },
    )
}

/// The element's world-space centre of rotation.
pub fn rotation_center(element: &DrawElement) -> Point {
    let (lcx, lcy) = local_center(element);
    let (sx, sy) = mirror_signs(element);
    Point {
        x: element.x + sx * lcx,
        y: element.y + sy * lcy,
    }
}

/// The unrotated box the element occupies in the world.
pub fn element_bounds(element: &DrawElement) -> WorldBounds {
    if is_point_based(element) {
        let b = local_box(element);
        return WorldBounds {
            min_x: element.x + b.x,
            min_y: element.y + b.y,
            max_x: element.x + b.x + b.width,
            max_y: element.y + b.y + b.height,
        };
    }
    let rect = normalize_rect(element.x, element.y, element.width, element.height);
    WorldBounds {
        min_x: rect.x,
        min_y: rect.y,
        max_x: rect.x + rect.width,
        max_y: rect.y + rect.height,
    }
}

/// The union of every live element's bounds.
///
/// Generic over the iterable so it accepts both an owned slice and a list of borrowed
/// elements — the render path holds `&DrawElement` to avoid cloning the scene, and
/// should not have to clone it back just to measure it.
pub fn scene_bounds<'a>(
    elements: impl IntoIterator<Item = &'a DrawElement>,
) -> Option<WorldBounds> {
    elements.into_iter().fold(None, grown_by)
}

/// `bounds` with room made for `element`, which takes none when it is deleted: one step of
/// [`scene_bounds`].
pub(crate) fn grown_by(bounds: Option<WorldBounds>, element: &DrawElement) -> Option<WorldBounds> {
    if element.is_deleted {
        return bounds;
    }
    let next = element_bounds(element);
    Some(match bounds {
        None => next,
        Some(cur) => WorldBounds {
            min_x: cur.min_x.min(next.min_x),
            min_y: cur.min_y.min(next.min_y),
            max_x: cur.max_x.max(next.max_x),
            max_y: cur.max_y.max(next.max_y),
        },
    })
}

/// The union of every live element's *turned* bounds — Excalidraw's `getCommonBounds`
/// (`packages/element/src/bounds.ts@1118751f:1005-1027`), which folds `getElementBounds`
/// (our [`element_outline_bounds`]) over the selection rather than each element's
/// unrotated box.
///
/// [`scene_bounds`] is the wrong shape for a selection frame: with a turned element in
/// it, the union of unturned boxes reaches further than what is actually drawn, so the
/// frame — and its handles, and its hit test — sit somewhere a flip then has to shift
/// them back from (`docs/reference/resize.md` › the multi-selection frame).
pub fn scene_outline_bounds<'a>(
    elements: impl IntoIterator<Item = &'a DrawElement>,
) -> Option<WorldBounds> {
    let mut bounds: Option<WorldBounds> = None;
    for element in elements {
        if element.is_deleted {
            continue;
        }
        let next = element_outline_bounds(element);
        bounds = Some(match bounds {
            None => next,
            Some(cur) => WorldBounds {
                min_x: cur.min_x.min(next.min_x),
                min_y: cur.min_y.min(next.min_y),
                max_x: cur.max_x.max(next.max_x),
                max_y: cur.max_y.max(next.max_y),
            },
        });
    }
    bounds
}

pub fn distance_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let length_sq = dx * dx + dy * dy;
    if length_sq < 1e-9 {
        return (px - ax).hypot(py - ay);
    }
    let t = ((px - ax) * dx + (py - ay) * dy) / length_sq;
    let t = t.clamp(0.0, 1.0);
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// The pointer expressed in the element's own frame.
///
/// Every shape is defined unrotated and then turned about its centre by `angle`, so a hit
/// test only has to turn the *query* back by the same amount and can then work in the
/// simple axis-aligned space the shape is described in. Without this a rotated element is
/// tested against the box it would occupy if it had never been turned: a square rotated
/// 45 degrees is selectable from the empty space beyond its flat corners and dead along
/// its actual points.
pub fn to_element_local(element: &DrawElement, wx: f64, wy: f64) -> (f64, f64) {
    if element.angle == 0.0 {
        return (wx, wy);
    }
    // The same pivot the painter uses. Computing it here as `x + width / 2` is what put
    // the hit test a full width away from a leftward arrow.
    let c = rotation_center(element);
    let (sin, cos) = (-element.angle).sin_cos();
    let dx = wx - c.x;
    let dy = wy - c.y;
    (c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos)
}

/// The axis-aligned box an element occupies once its rotation is taken into account.
///
/// [`element_bounds`] deliberately returns the *unrotated* box, which is what resize and
/// the stored geometry are expressed in. Anything asking "where is this on the board" —
/// a marquee, a fit-to-content — wants this one instead.
pub fn element_rotated_bounds(element: &DrawElement) -> WorldBounds {
    let plain = element_bounds(element);
    if element.angle == 0.0 {
        return plain;
    }
    turned_box(&plain, rotation_center(element), element.angle)
}

/// The axis-aligned box around `plain` turned by `angle` about its middle, `centre`.
fn turned_box(plain: &WorldBounds, centre: Point, angle: f64) -> WorldBounds {
    let (sin, cos) = angle.sin_cos();
    let hw = (plain.max_x - plain.min_x) / 2.0;
    let hh = (plain.max_y - plain.min_y) / 2.0;
    // For an axis-aligned box turned by `angle`, the half-extent of the result has this
    // closed form — no need to walk the four corners.
    let ex = hw * cos.abs() + hh * sin.abs();
    let ey = hw * sin.abs() + hh * cos.abs();
    WorldBounds {
        min_x: centre.x - ex,
        min_y: centre.y - ey,
        max_x: centre.x + ex,
        max_y: centre.y + ey,
    }
}

/// A box nothing of [`painted_outline`] leaves, before the element is turned about its
/// middle, for one walk of its points. None for a path with no points to measure.
///
/// A rounded path leaves the box of its points: each control of a [`catmull_rom_cubics`]
/// piece is a point and a sixth of the way between two others, so by a sixth of the box at
/// most. A quarter is allowed it.
fn painted_box(element: &DrawElement) -> Option<WorldBounds> {
    let plain = element_bounds(element);
    if !is_point_based(element) {
        return Some(plain);
    }
    if element.points.as_ref().is_none_or(Vec::is_empty) {
        return None;
    }
    let bow_x = (plain.max_x - plain.min_x) / 4.0;
    let bow_y = (plain.max_y - plain.min_y) / 4.0;
    Some(WorldBounds {
        min_x: plain.min_x - bow_x,
        min_y: plain.min_y - bow_y,
        max_x: plain.max_x + bow_x,
        max_y: plain.max_y + bow_y,
    })
}

/// The axis-aligned box around what a turned element draws — Excalidraw's
/// `getElementBounds` (`packages/element/src/bounds.ts@1118751f:147-240` at 1118751f): an ellipse
/// by its own curve, a diamond by its four corners, a line, arrow or freehand stroke by its
/// turned points, anything else by its turned box.
///
/// [`element_rotated_bounds`] turns the whole box for every kind, which reaches past all of
/// these: the cheap superset a hit test rejects with. This is the one to measure with where
/// the answer has to be excalidraw.com's. A line is measured by its points, where the
/// oracle walks its rendered rough path, a pixel or so either way.
pub fn element_outline_bounds(element: &DrawElement) -> WorldBounds {
    if element.angle == 0.0 {
        return element_bounds(element);
    }
    if is_point_based(element) {
        let points = crate::selection::linear::world_points(element);
        if !points.is_empty() {
            return points.iter().fold(
                WorldBounds {
                    min_x: f64::INFINITY,
                    min_y: f64::INFINITY,
                    max_x: f64::NEG_INFINITY,
                    max_y: f64::NEG_INFINITY,
                },
                |b, p| WorldBounds {
                    min_x: b.min_x.min(p.x),
                    min_y: b.min_y.min(p.y),
                    max_x: b.max_x.max(p.x),
                    max_y: b.max_y.max(p.y),
                },
            );
        }
    }
    let plain = element_bounds(element);
    let hw = (plain.max_x - plain.min_x) / 2.0;
    let hh = (plain.max_y - plain.min_y) / 2.0;
    let (sin, cos) = element.angle.sin_cos();
    let (ex, ey) = match element.kind {
        DrawElementType::Ellipse => ((hw * cos).hypot(hh * sin), (hh * cos).hypot(hw * sin)),
        DrawElementType::Diamond => (
            (hw * cos).abs().max((hh * sin).abs()),
            (hw * sin).abs().max((hh * cos).abs()),
        ),
        _ => return element_rotated_bounds(element),
    };
    let c = rotation_center(element);
    WorldBounds {
        min_x: c.x - ex,
        min_y: c.y - ey,
        max_x: c.x + ex,
        max_y: c.y + ey,
    }
}

/// How many points a curve is sampled at when it has to be described as a polygon.
///
/// Four box corners would let a loop drawn snugly around a circle miss it, and would let
/// a frame's edge appear to cross an ellipse it never touches.
const OUTLINE_SAMPLES: usize = 24;

/// The element's own outline, as a closed ring of world-space points.
///
/// The single answer to "what shape is this element, really" — used by the lasso to
/// decide what a loop encloses and by frames to decide what they contain. Two
/// definitions of an element's outline would eventually disagree, and the disagreement
/// would look like a selection bug rather than a geometry one.
///
/// A line, arrow or freehand stroke is its own path and comes back open; everything else
/// is its box, turned if it is turned.
pub fn element_outline(element: &DrawElement) -> Vec<Point> {
    if is_point_based(element) {
        let points = crate::selection::linear::world_points(element);
        if !points.is_empty() {
            return points;
        }
    }

    let rect = normalize_rect(element.x, element.y, element.width, element.height);
    let centre = rotation_center(element);
    let (sin, cos) = element.angle.sin_cos();
    let turn = |x: f64, y: f64| {
        let (dx, dy) = (x - centre.x, y - centre.y);
        Point {
            x: centre.x + dx * cos - dy * sin,
            y: centre.y + dx * sin + dy * cos,
        }
    };

    match element.kind {
        DrawElementType::Ellipse => {
            let (rx, ry) = (rect.width / 2.0, rect.height / 2.0);
            let (cx, cy) = (rect.x + rx, rect.y + ry);
            (0..OUTLINE_SAMPLES)
                .map(|i| {
                    let t = i as f64 / OUTLINE_SAMPLES as f64 * std::f64::consts::TAU;
                    turn(cx + rx * t.cos(), cy + ry * t.sin())
                })
                .collect()
        }
        DrawElementType::Diamond => {
            let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            vec![
                turn(cx, rect.y),
                turn(rect.x + rect.width, cy),
                turn(cx, rect.y + rect.height),
                turn(rect.x, cy),
            ]
        }
        DrawElementType::Figure => {
            let params = element.figure.clone().unwrap_or_default();
            figure::outline(params.kind, params.sides, params.ratio)
                .closed
                .into_iter()
                .map(|(u, v)| turn(rect.x + u * rect.width, rect.y + v * rect.height))
                .collect()
        }
        _ => vec![
            turn(rect.x, rect.y),
            turn(rect.x + rect.width, rect.y),
            turn(rect.x + rect.width, rect.y + rect.height),
            turn(rect.x, rect.y + rect.height),
        ],
    }
}

/// Whether the outline of this element closes back on itself.
///
/// Open paths must not have their last point joined to their first, or a line drawn
/// across a frame would appear to enclose the triangle between its ends.
pub fn outline_is_closed(element: &DrawElement) -> bool {
    !is_point_based(element)
}

/// `> 0` when `p` is left of the directed line `a -> b`.
pub fn cross(a: Point, b: Point, p: Point) -> f64 {
    (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y)
}

/// Whether two segments cross, touching included.
///
/// Collinear touching counts, so a loop drawn exactly along an edge still catches it.
pub fn segments_intersect(p1: Point, p2: Point, p3: Point, p4: Point) -> bool {
    let d1 = cross(p3, p4, p1);
    let d2 = cross(p3, p4, p2);
    let d3 = cross(p1, p2, p3);
    let d4 = cross(p1, p2, p4);

    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    let on = |a: Point, b: Point, p: Point, d: f64| {
        d == 0.0
            && p.x >= a.x.min(b.x)
            && p.x <= a.x.max(b.x)
            && p.y >= a.y.min(b.y)
            && p.y <= a.y.max(b.y)
    };
    on(p3, p4, p1, d1) || on(p3, p4, p2, d2) || on(p1, p2, p3, d3) || on(p1, p2, p4, d4)
}

/// The edges of an outline, respecting whether it closes.
pub fn outline_edges(outline: &[Point], closed: bool) -> Vec<(Point, Point)> {
    if outline.len() < 2 {
        return Vec::new();
    }
    let count = if closed {
        outline.len()
    } else {
        outline.len() - 1
    };
    (0..count)
        .map(|i| (outline[i], outline[(i + 1) % outline.len()]))
        .collect()
}

/// Whether a colour paints nothing.
///
/// Excalidraw's `isTransparent`: the literal keyword, or any hex that carries a fully
/// zero alpha channel. A shape painted in one of these is an outline and nothing more.
pub fn is_transparent(color: &str) -> bool {
    let c = color.trim();
    if c.eq_ignore_ascii_case("transparent") {
        return true;
    }
    // #RRGGBBAA and #RGBA, the two hex forms that can carry alpha.
    // Bytes and not slices of the string: any string can be stored as a colour, and a slice
    // that lands inside a letter is a panic.
    matches!(
        c.as_bytes(),
        [b'#', _, _, _, _, _, _, b'0', b'0'] | [b'#', _, _, _, b'0']
    )
}

/// Whether the element's inside is part of it, or only its outline is.
///
/// Excalidraw's `shouldTestInside`. A shape with a background is a solid object and can
/// be picked up anywhere; a transparent one is a drawn outline, and its middle is the
/// canvas showing through.
///
/// The hollow/solid distinction only means anything for the three shapes that have a
/// fill to leave out. Text, freehand strokes and images are their own content: their
/// "background" being transparent says nothing about whether their middle is clickable,
/// and treating a line of text as an outline would make it unselectable except at its
/// edges.
///
/// A **frame** is the exception in the other direction, and has to be stated rather than
/// left to the default. It is a boundary you reach through: its middle belongs to
/// whatever is inside it, so it is grabbed by its border. Counted as solid — which is
/// what the fall-through did, since a frame is not one of the three fillable shapes — a
/// frame swallows every click that lands in it, and the moment you framed a diagram its
/// contents became unselectable.
///
/// **Known divergence.** Excalidraw also treats a shape as solid when it carries bound
/// text, via `hasBoundTextElement`. That needs the container's `boundElements`
/// back-reference, which this schema does not have yet — the link only runs the other
/// way, from the label's `container_id`. So a *transparent* shape with a label is hollow
/// here and solid there. Its label is still clickable, so the shape is still reachable.
fn has_solid_interior(element: &DrawElement) -> bool {
    if element.kind == DrawElementType::Frame {
        return false;
    }
    if !matches!(
        element.kind,
        DrawElementType::Rectangle
            | DrawElementType::Diamond
            | DrawElementType::Ellipse
            | DrawElementType::Figure
    ) {
        return true;
    }
    !is_transparent(&element.background_color)
}

/// Whether the point is inside the element's shape, grown by `grow`.
///
/// `grow` is signed: positive inflates the shape, negative shrinks it. Testing both
/// gives the band around the outline without needing a separate distance function per
/// shape.
pub(crate) fn within_shape(element: &DrawElement, wx: f64, wy: f64, grow: f64) -> bool {
    // Where it is, and not where `x` is: a freehand stroke may be kept by its first point,
    // with some of it above or to the left.
    let bounds = element_bounds(element);
    let (width, height) = (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
    let cx = bounds.min_x + width / 2.0;
    let cy = bounds.min_y + height / 2.0;
    let rx = width / 2.0 + grow;
    let ry = height / 2.0 + grow;
    if rx <= 0.0 || ry <= 0.0 {
        // Shrunk past nothing: the shape has no interior left at this inset.
        return false;
    }
    let nx = (wx - cx) / rx;
    let ny = (wy - cy) / ry;
    match element.kind {
        DrawElementType::Ellipse => nx * nx + ny * ny <= 1.0,
        DrawElementType::Diamond => nx.abs() + ny.abs() <= 1.0,
        DrawElementType::Figure => {
            let params = element.figure.clone().unwrap_or_default();
            let poly: Vec<Point> =
                figure::centered_vertices(params.kind, params.sides, params.ratio, 1.0, 1.0)
                    .into_iter()
                    .map(|(x, y)| Point { x, y })
                    .collect();
            polygon_includes_point_non_zero(Point { x: nx, y: ny }, &poly)
        }
        _ => nx.abs() <= 1.0 && ny.abs() <= 1.0,
    }
}

/// How close a path's ends must be for it to read as closed.
///
/// Excalidraw's `LINE_CONFIRM_THRESHOLD` (`packages/common/src/constants.ts@1118751f:27`). It lives
/// here, in the geometry, because three separate questions turn on it and they have to
/// give the same answer: whether the renderer paints a path's background, whether a fill
/// treats a stroke as a wall, and whether a click in the middle of a path belongs to it.
/// They used to be three constants in three files, which is how paint came to exist that
/// could not be clicked.
pub const LINE_CONFIRM_THRESHOLD: f64 = 8.0;

/// Whether a path's ends are close enough that it reads — and paints — as closed.
///
/// `isPathALoop`, `packages/element/src/utils.ts@1118751f:512-526`. Asks about a path that already
/// exists, where the threshold is a plain world distance.
pub fn is_path_a_loop(points: &[[f64; 2]]) -> bool {
    is_path_a_loop_within(points, LINE_CONFIRM_THRESHOLD)
}

/// [`is_path_a_loop`] against a caller-supplied tolerance.
///
/// The tolerance is a parameter for exactly one caller: a path still being placed, where
/// Excalidraw divides the threshold by the zoom so that closing a loop by hand is equally
/// easy at any magnification — the question there is how accurately a hand can aim, which
/// is a fact about the screen. Every other caller is asking about a finished path and
/// wants the static form above.
///
/// The **three-point minimum** is shared and load-bearing. Without it the second point of
/// every path closes a loop, because the second point is necessarily placed near the first
/// while the segment between them is still being aimed — so no path could get past two
/// points.
pub fn is_path_a_loop_within(points: &[[f64; 2]], tolerance: f64) -> bool {
    if points.len() < 3 {
        return false;
    }
    let first = points[0];
    let last = points[points.len() - 1];
    (first[0] - last[0]).hypot(first[1] - last[1]) <= tolerance
}

/// Whether a line's points meet every condition for `polygon: true` — closed **exactly**,
/// not merely within the confirm tolerance, and with at least three distinct vertices.
///
/// `isValidPolygon`, `packages/element/src/typeChecks.ts@1118751f:391-401`: a triangle is
/// three vertices plus the first point repeated, four points in all, so `length > 3` is
/// the same test as "more than three vertices". This is a shape check, not a permission
/// check — see [`can_become_polygon`] for whether points are *eligible* to become one.
pub fn is_valid_polygon(points: &[[f64; 2]]) -> bool {
    points.len() > 3 && points_equal(points[0], points[points.len() - 1])
}

/// Whether a line's points are eligible to be turned into a polygon by the toggle.
///
/// `canBecomePolygon`, `packages/element/src/typeChecks.ts@1118751f:403-410`: four points
/// or more always qualify — the toggle closes the loop itself — and exactly three qualify
/// unless they already close a loop, since three coincident-ended points cannot enclose
/// anything (all three would sit on one point).
pub fn can_become_polygon(points: &[[f64; 2]]) -> bool {
    points.len() > 3 || (points.len() == 3 && !points_equal(points[0], points[points.len() - 1]))
}

fn points_equal(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() <= PRECISION && (a[1] - b[1]).abs() <= PRECISION
}

/// Whether a point-based element encloses a region that belongs to it.
///
/// `shouldTestInside`, `packages/element/src/collision.ts@1118751f:85-105`: a line is grabbable
/// from the inside when it paints a background *and* its path is a loop, and an arrow
/// never is — it points at something, so its middle is not a region however closed and
/// however filled it happens to be.
///
/// This is what a bucket fill is made of. The paint it leaves behind is a closed line with
/// a background and no stroke, so without this it is hit only along its own edge — which
/// is exactly where the outline it was traced from is already answering for the same
/// click. The paint was visible and inert: it could not be selected, moved, recoloured or
/// deleted.
pub(crate) fn encloses_its_interior(element: &DrawElement) -> bool {
    if matches!(element.kind, DrawElementType::Arrow) {
        return false;
    }
    if is_transparent(&element.background_color) {
        return false;
    }
    element.points.as_deref().is_some_and(is_path_a_loop)
}

/// Whether the point is inside the ring the element's points trace.
///
/// Non-zero winding, because that is the rule `ctx.fill()` uses and the hit test has to
/// agree with what was actually painted. For the keyholed polygons a bucket fill produces
/// the choice does not matter — holes are spliced with the opposite winding precisely so
/// that both rules agree — but for a path that crosses itself the two disagree, and then
/// the painter is the authority.
fn interior_contains(element: &DrawElement, wx: f64, wy: f64) -> bool {
    let ring: Vec<Point> = drawn_path(element)
        .into_iter()
        .map(|[x, y]| Point { x, y })
        .collect();
    polygon_includes_point_non_zero(Point { x: wx, y: wy }, &ring)
}

/// Whether a click at `(wx, wy)` lands on the element.
///
/// A filled shape is solid: anywhere within it, plus `tolerance` beyond its edge. A
/// transparent one is only its outline, so the test is the band of width `tolerance`
/// either side of that outline and its middle belongs to whatever is behind it.
///
/// This is Excalidraw's rule, checked against the running app rather than inferred:
/// on a clean board holding one transparent rectangle, clicking its dead centre selects
/// nothing and clicking its border selects it. Treating the hollow middle as a hit meant
/// a large transparent shape swallowed every click meant for the things drawn inside it.
pub fn hit_test_element(element: &DrawElement, wx: f64, wy: f64, tolerance: f64) -> bool {
    let (wx, wy) = to_element_local(element, wx, wy);
    if matches!(element.kind, DrawElementType::Line | DrawElementType::Arrow) {
        // Its box first: a pointer over nothing asks this of every line on the board, and
        // almost none of them is worth tracing for the answer. Neither its stroke nor its
        // inside leaves it.
        let at = Point { x: wx, y: wy };
        let reach = tolerance + element.stroke_width / 2.0;
        return !painted_box(element)
            .is_some_and(|drawn| certainly_outside((at, at), &drawn, reach))
            && hit_traced(element, wx, wy, tolerance);
    }

    if !within_shape(element, wx, wy, tolerance) {
        return false;
    }
    if has_solid_interior(element) {
        return true;
    }
    // Outline only: inside the grown shape but not inside the shrunken one.
    !within_shape(element, wx, wy, -tolerance)
}

/// [`hit_test_element`] for a line or an arrow, at a point in its own frame, without the box
/// that spares it: what that must never change.
fn hit_traced(element: &DrawElement, wx: f64, wy: f64, tolerance: f64) -> bool {
    // The path itself first: it is the cheaper test, and it answers for the open paths that
    // are most of what these two kinds are.
    hit_linear(element, wx, wy, tolerance)
        || (encloses_its_interior(element) && interior_contains(element, wx, wy))
}

fn hit_linear(element: &DrawElement, wx: f64, wy: f64, tolerance: f64) -> bool {
    if element
        .points
        .as_ref()
        .is_none_or(|points| points.len() < 2)
    {
        return false;
    }
    // Half the stroke sits either side of the path, so that much is genuinely part of
    // the line; the tolerance is the aiming margin on top. This used to be
    // `max(tolerance, stroke) + 4`, which conflated the two and grew faster than either.
    let reach = tolerance + element.stroke_width / 2.0;
    drawn_path(element)
        .windows(2)
        .any(|w| distance_to_segment(wx, wy, w[0][0], w[0][1], w[1][0], w[1][1]) <= reach)
}

/// How many straight pieces each segment of a rounded path is measured as.
///
/// A segment is one span between two of the path's points, so a piece is a sixteenth of
/// something a person drew; its chord strays from the curve by well under a pixel, far
/// inside any aiming tolerance.
const CURVE_HIT_PIECES: usize = 16;

/// The path a line or arrow is drawn along, in world space before rotation: its own
/// points when its corners are sharp, the curve through them when it is rounded, and an
/// elbow's runs with its corners rounded off.
///
/// Rounded is the default, and the painter draws those points as a Catmull-Rom curve
/// (`render/shape.rs`), so testing the straight segments between them left the whole bow
/// of a curved arrow unclickable. The oracle hit-tests the same curve, rough's
/// `curve()` at roughness 0 (`generateLinearCollisionShape`,
/// `element/src/shape.ts@1118751f:621-700`), which is [`catmull_rom_cubics`].
pub(crate) fn drawn_path(element: &DrawElement) -> Vec<[f64; 2]> {
    PATHS.with(|paths| paths.set(paths.get() + 1));
    let world: Vec<[f64; 2]> = element
        .points
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|p| [element.x + p[0], element.y + p[1]])
        .collect();
    if crate::scene::elbow::is_elbow(element) {
        return elbow_path(&world);
    }
    if element.roundness.is_none() || world.len() < 3 {
        return world;
    }
    let mut path = Vec::with_capacity((world.len() - 1) * CURVE_HIT_PIECES + 1);
    path.push(world[0]);
    for cubic in catmull_rom_cubics(&world, CURVE_TIGHTNESS) {
        for piece in 1..=CURVE_HIT_PIECES {
            path.push(bezier_point(&cubic, piece as f64 / CURVE_HIT_PIECES as f64));
        }
    }
    path
}

/// An elbow arrow's path as drawn, rounded corners and all (`generateElbowArrowShape`, which
/// the oracle hit-tests too), with each corner's quadratic cut into chords a tenth of a unit
/// or less from it.
fn elbow_path(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    const CHORDS: usize = 8;
    let corners = crate::scene::elbow::rounded_corners(points, crate::scene::elbow::CORNER_RADIUS);
    let mut path = vec![points[0]];
    for [a, b, c] in corners {
        path.extend((0..=CHORDS).map(|i| {
            let t = i as f64 / CHORDS as f64;
            let u = 1.0 - t;
            [
                u * u * a[0] + 2.0 * u * t * b[0] + t * t * c[0],
                u * u * a[1] + 2.0 * u * t * b[1] + t * t * c[1],
            ]
        }));
    }
    path.push(points[points.len() - 1]);
    path
}

pub fn hit_test(
    elements: &[DrawElement],
    wx: f64,
    wy: f64,
    tolerance: f64,
) -> Option<&DrawElement> {
    for element in elements.iter().rev() {
        if element.is_deleted {
            continue;
        }
        if hit_test_element(element, wx, wy, tolerance) {
            return Some(element);
        }
    }
    None
}

// -----------------------------------------------------------------------------
// polygon primitives
//
// Excalidraw's `packages/math/src/polygon.ts`, transcribed. These are the pieces the
// bucket fill decides on, and two of them are decided by *sign*, so the winding
// convention has to survive the port exactly — see `polygon_signed_area`.
// -----------------------------------------------------------------------------

/// Excalidraw's `PRECISION`: the tolerance at which two points count as the same.
pub const PRECISION: f64 = 10e-5;

/// Whether the ring already repeats its first vertex as its last.
pub fn polygon_is_closed(polygon: &[Point], tolerance: f64) -> bool {
    match (polygon.first(), polygon.last()) {
        (Some(first), Some(last)) => {
            (first.x - last.x).abs() <= tolerance && (first.y - last.y).abs() <= tolerance
        }
        _ => false,
    }
}

/// The signed area of a polygon by the shoelace formula.
///
/// **Positive when the vertices wind counter-clockwise in a y-down system.** The bucket
/// fill separates bounded faces from the outside contour by the sign of this and nothing
/// else, so flipping the convention here does not make fills slightly wrong — it makes
/// the tool select the outside of every region instead of the inside.
///
/// Accepts the ring open or closed; a repeated closing vertex is dropped first so it
/// cannot contribute a zero-width term.
pub fn polygon_signed_area(polygon: &[Point], tolerance: f64) -> f64 {
    let pts = if polygon_is_closed(polygon, tolerance) {
        &polygon[..polygon.len() - 1]
    } else {
        polygon
    };
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        sum += pts[j].x * pts[i].y - pts[i].x * pts[j].y;
        j = i;
    }
    sum / 2.0
}

/// The unsigned area of a polygon.
///
/// Wraps modulo rather than stripping a closing vertex, because a repeated vertex
/// contributes a zero term either way — so this accepts a ring open or closed and answers
/// the same for both.
pub fn polygon_area(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    (sum / 2.0).abs()
}

/// Even-odd containment, which is the rule the renderer fills with.
///
/// This is the one to ask when the question is "does the paint cover this point", because
/// it answers *no* inside a keyhole's hole — matching what is actually painted.
pub fn polygon_includes_point(point: Point, polygon: &[Point]) -> bool {
    if polygon.is_empty() {
        return false;
    }
    let (x, y) = (point.x, point.y);
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = (polygon[i].x, polygon[i].y);
        let (xj, yj) = (polygon[j].x, polygon[j].y);
        if ((yi > y && yj <= y) || (yi <= y && yj > y)) && x < (xj - xi) * (y - yi) / (yj - yi) + xi
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Non-zero winding containment.
///
/// Used for face selection, where the ring is a simple cell of the arrangement and the
/// two rules agree — but a winding test is insensitive to which way the face was walked,
/// and the walk hands back bounded and unbounded faces in opposite orientations.
pub fn polygon_includes_point_non_zero(point: Point, polygon: &[Point]) -> bool {
    let (x, y) = (point.x, point.y);
    let mut winding = 0i32;
    for i in 0..polygon.len() {
        let j = (i + 1) % polygon.len();
        let (xi, yi) = (polygon[i].x, polygon[i].y);
        let (xj, yj) = (polygon[j].x, polygon[j].y);
        if yi <= y {
            if yj > y && (xj - xi) * (y - yi) - (x - xi) * (yj - yi) > 0.0 {
                winding += 1;
            }
        } else if yj <= y && (xj - xi) * (y - yi) - (x - xi) * (yj - yi) < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

/// Where two segments cross, if they do.
///
/// Excalidraw's `lineSegmentIntersectionPoints`: intersect the infinite lines, then keep
/// the point only if it lies on *both* segments within `threshold`. Parallel lines give
/// `None`, including collinear overlapping ones — those are handled instead by the
/// T-junction pass, which finds the endpoint that necessarily lies on the other segment.
pub fn segment_intersection_point(
    a: (Point, Point),
    b: (Point, Point),
    threshold: f64,
) -> Option<Point> {
    let a1 = a.1.y - a.0.y;
    let b1 = a.0.x - a.1.x;
    let a2 = b.1.y - b.0.y;
    let b2 = b.0.x - b.1.x;
    let d = a1 * b2 - a2 * b1;
    if d == 0.0 {
        return None;
    }
    let c1 = a1 * a.0.x + b1 * a.0.y;
    let c2 = a2 * b.0.x + b2 * b.0.y;
    let candidate = Point {
        x: (c1 * b2 - c2 * b1) / d,
        y: (a1 * c2 - a2 * c1) / d,
    };
    let on = |seg: (Point, Point)| {
        let distance =
            distance_to_segment(candidate.x, candidate.y, seg.0.x, seg.0.y, seg.1.x, seg.1.y);
        distance == 0.0 || distance < threshold
    };
    if on(a) && on(b) {
        Some(candidate)
    } else {
        None
    }
}

/// Whether the swept segment `a -> b` touches `element`.
///
/// The eraser's question, and the reason it is a *segment* rather than a point: pointer
/// moves are coalesced to one per animation frame, so a quick drag across the board
/// arrives as a handful of samples tens of pixels apart. Asking about the samples steps
/// straight over everything between them, which is what made the eraser feel like it had
/// to be swept again and again over the same place.
///
/// Exact rather than sampled. Sampling the segment would reintroduce the same gap at a
/// smaller scale, and the step needed to close it properly would be a hit test every few
/// pixels of a drag — the cost of which is paid on every frame of every sweep.
///
/// The fill rule is the same one the rest of hit-testing uses, because it comes from the
/// same place: `hit_test_element` on the endpoints covers a click and a sweep that begins
/// or ends inside a filled shape. A hollow rectangle is therefore erased by its outline
/// and not by its empty middle, exactly as it is selected by its outline and not by its
/// middle.
///
/// **The same reach all along the sweep.** The endpoints were tested with the aiming
/// tolerance and the rest of the segment only for an exact crossing, so an element passed
/// within a few pixels was erased by a slow sweep — some sample landed near it — and
/// missed by a fast one over the same path. On a pile of offset copies, which copies went
/// depended on where the frames happened to sample. Now the sweep is a band of the same
/// width everywhere, as Excalidraw's `lineSegmentsDistance` test is.
///
/// **A freehand stroke is its ink.** Its hit test for clicking is its box, deliberately
/// (`ci_hit_fill.rs`), and the eraser inherited that: a sweep through the empty middle of
/// a scribble erased it from a hundred pixels away. Excalidraw's eraser tests the stroke
/// itself, and only a filled loop by its inside (`eraserTest`, `shouldTestInside`).
pub fn segment_hits_element(element: &DrawElement, a: Point, b: Point, tolerance: f64) -> bool {
    segment_hits_measured(element, &element_rotated_bounds(element), a, b, tolerance)
}

/// [`segment_hits_element`] for an element whose [`element_rotated_bounds`] are known: for
/// whoever asks of many places about one element.
pub(crate) fn segment_hits_measured(
    element: &DrawElement,
    bounds: &WorldBounds,
    a: Point,
    b: Point,
    tolerance: f64,
) -> bool {
    let reach = sweep_reach(element, tolerance);
    // Boxes first. The tests below build an outline — a fresh allocation per element —
    // and a sweep asks this of every element on the board on every frame, so almost all
    // of that work is for elements the segment comes nowhere near.
    if !segment_overlaps(a, b, bounds, reach) {
        return false;
    }
    if element.kind == DrawElementType::Freedraw {
        if encloses_its_interior(element) {
            let inside = |p: Point| {
                let (x, y) = to_element_local(element, p.x, p.y);
                interior_contains(element, x, y)
            };
            if inside(a) || inside(b) {
                return true;
            }
        }
    } else if hit_test_element(element, a.x, a.y, tolerance)
        || hit_test_element(element, b.x, b.y, tolerance)
    {
        return true;
    }
    let outline = element_outline(element);
    if let [only] = outline.as_slice() {
        return distance_to_segment(only.x, only.y, a.x, a.y, b.x, b.y) <= reach;
    }
    outline_edges(&outline, outline_is_closed(element))
        .into_iter()
        .any(|(from, to)| segment_distance(a, b, from, to) <= reach)
}

/// How far from its outline a sweep touches `element`. A path carries half its stroke
/// either side of it, which is genuinely part of it; the tolerance is the aiming margin on
/// top, as `hit_linear` has it.
fn sweep_reach(element: &DrawElement, tolerance: f64) -> f64 {
    if is_point_based(element) {
        tolerance + element.stroke_width / 2.0
    } else {
        tolerance
    }
}

/// The outline of `element` as it is painted, in world space: a line's or an arrow's is the
/// path it is drawn along ([`drawn_path`]), turned with it, and anything else's is its
/// [`element_outline`]. A curve leaves the straight runs between its points by as much as a
/// person bowed it, and one of the two can be out of a frame with the other in sight.
pub(crate) fn painted_outline(element: &DrawElement) -> Vec<Point> {
    let drawn = matches!(element.kind, DrawElementType::Line | DrawElementType::Arrow)
        && element.points.as_ref().is_some_and(|p| p.len() > 1);
    if !drawn {
        return element_outline(element);
    }
    let centre = rotation_center(element);
    let (sin, cos) = element.angle.sin_cos();
    drawn_path(element)
        .into_iter()
        .map(|[x, y]| {
            let (dx, dy) = (x - centre.x, y - centre.y);
            Point {
                x: centre.x + dx * cos - dy * sin,
                y: centre.y + dx * sin + dy * cos,
            }
        })
        .collect()
}

/// Whether the swept segment `a -> b` comes within `tolerance` of what `clip` leaves in sight
/// of `element`. Of what [`segment_hits_element`] says is touched, what is touched where it can
/// be seen.
///
/// The ink of its line is cut and not the middle of it: a wide stroke whose middle runs just
/// outside the clip is seen by the half of its width that is in. What paints its inside — a
/// text, a picture, a filled shape — is in reach by the part of its area in sight too. An open
/// stroke or a hollow shape is not: closed into an area at the edge of the clip, it would be
/// touched where nothing is drawn.
///
/// ponytail: a filled shape cut into several parts has them joined along the edge of the clip
/// (`clip_polygon`), so a sweep on that edge between two of them touches it.
pub(crate) fn segment_hits_clipped(
    element: &DrawElement,
    a: Point,
    b: Point,
    tolerance: f64,
    clip: &WorldBounds,
) -> bool {
    // What is in sight is inside the clip, whatever the element is: a sweep that misses the
    // one has missed the other, and its outline need not be traced to say so. Nor need it
    // for a sweep that misses all of the ink, in sight or not.
    if certainly_outside((a, b), clip, tolerance) {
        return false;
    }
    let missed = painted_box(element).is_some_and(|plain| {
        let middle = Point {
            x: (plain.min_x + plain.max_x) / 2.0,
            y: (plain.min_y + plain.max_y) / 2.0,
        };
        let drawn = turned_box(&plain, middle, element.angle);
        certainly_outside((a, b), &drawn, tolerance + half_ink(element))
    });
    !missed && sweep_hits_in_sight(element, a, b, tolerance, clip)
}

/// [`segment_hits_clipped`] without the boxes that spare it: what they must never change.
fn sweep_hits_in_sight(
    element: &DrawElement,
    a: Point,
    b: Point,
    tolerance: f64,
    clip: &WorldBounds,
) -> bool {
    let outline = painted_outline(element);
    let half = half_ink(element);
    let inked = if let [only] = outline.as_slice() {
        ink_in_reach((*only, *only), half, (a, b), tolerance, clip)
    } else {
        outline_edges(&outline, outline_is_closed(element))
            .into_iter()
            .any(|edge| ink_in_reach(edge, half, (a, b), tolerance, clip))
    };
    let paints_inside = if is_point_based(element) {
        encloses_its_interior(element)
    } else {
        has_solid_interior(element)
    };
    inked || (paints_inside && area_in_reach(&outline, (a, b), tolerance, clip))
}

/// How far the ink of `element`'s line reaches either side of it. None for what has no line of
/// its own: a text or a picture carries a stroke width that nothing is drawn with. A path's is
/// counted whatever its colour, as [`sweep_reach`] counts it.
fn half_ink(element: &DrawElement) -> f64 {
    let lined = is_point_based(element)
        || (crate::scene::shape_path::has_visible_stroke(element)
            && matches!(
                element.kind,
                DrawElementType::Rectangle
                    | DrawElementType::Diamond
                    | DrawElementType::Ellipse
                    | DrawElementType::Figure
            ));
    if lined {
        element.stroke_width / 2.0
    } else {
        0.0
    }
}

/// Whether `sweep` comes within `tolerance` of what `clip` leaves of the ink `half` either side
/// of the segment `from -> to`, round at its ends.
fn ink_in_reach(
    (from, to): (Point, Point),
    half: f64,
    sweep: (Point, Point),
    tolerance: f64,
    clip: &WorldBounds,
) -> bool {
    /// Chords to each round end. The most one strays from the arc is a two-hundredth of `half`.
    const CHORDS: usize = 16;
    if segment_distance(sweep.0, sweep.1, from, to) > tolerance + half {
        return false;
    }
    let whole = |p: Point| {
        (clip.min_x + half..=clip.max_x - half).contains(&p.x)
            && (clip.min_y + half..=clip.max_y - half).contains(&p.y)
    };
    if whole(from) && whole(to) {
        return true;
    }
    let along = (to.y - from.y).atan2(to.x - from.x);
    let cap = |at: Point, facing: f64| {
        (0..=CHORDS).map(move |i| {
            let turn = facing + (i as f64 / CHORDS as f64 - 0.5) * std::f64::consts::PI;
            Point {
                x: at.x + half * turn.cos(),
                y: at.y + half * turn.sin(),
            }
        })
    };
    let ink: Vec<Point> = cap(to, along)
        .chain(cap(from, along + std::f64::consts::PI))
        .collect();
    area_in_reach(&ink, sweep, tolerance, clip)
}

/// Whether `sweep` comes within `tolerance` of what `clip` leaves of the area inside `ring`.
fn area_in_reach(
    ring: &[Point],
    (a, b): (Point, Point),
    tolerance: f64,
    clip: &WorldBounds,
) -> bool {
    let ring: Vec<[f64; 2]> = ring.iter().map(|p| [p.x, p.y]).collect();
    let window = crate::render::deep::Rect {
        min_x: clip.min_x,
        min_y: clip.min_y,
        max_x: clip.max_x,
        max_y: clip.max_y,
    };
    let seen: Vec<Point> = crate::render::deep::clip_polygon(&ring, window)
        .into_iter()
        .map(|[x, y]| Point { x, y })
        .collect();
    polygon_includes_point_non_zero(a, &seen)
        || polygon_includes_point_non_zero(b, &seen)
        || outline_edges(&seen, true)
            .into_iter()
            .any(|(from, to)| segment_distance(a, b, from, to) <= tolerance)
}

/// The part of the segment `a -> b` inside `window`, edges included, or `None` when it stays
/// outside. A segment of no length is a point, inside or not. Liang and Barsky's.
pub(crate) fn clip_segment(a: Point, b: Point, window: &WorldBounds) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut enters, mut leaves) = (0.0_f64, 1.0_f64);
    for (along, room) in [
        (-dx, a.x - window.min_x),
        (dx, window.max_x - a.x),
        (-dy, a.y - window.min_y),
        (dy, window.max_y - a.y),
    ] {
        if along == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if along < 0.0 {
            enters = enters.max(room / along);
        } else {
            leaves = leaves.min(room / along);
        }
    }
    let at = |t: f64| match t {
        // The end itself and not a rounding of it: a run of chords is joined by its ends.
        1.0 => b,
        _ => Point {
            x: a.x + dx * t,
            y: a.y + dy * t,
        },
    };
    (enters <= leaves).then(|| (at(enters), at(leaves)))
}

/// The shortest distance between two segments: zero when they cross, otherwise the
/// nearest of each one's ends to the other.
fn segment_distance(a: Point, b: Point, p: Point, q: Point) -> f64 {
    if segments_intersect(a, b, p, q) {
        return 0.0;
    }
    distance_to_segment(a.x, a.y, p.x, p.y, q.x, q.y)
        .min(distance_to_segment(b.x, b.y, p.x, p.y, q.x, q.y))
        .min(distance_to_segment(p.x, p.y, a.x, a.y, b.x, b.y))
        .min(distance_to_segment(q.x, q.y, a.x, a.y, b.x, b.y))
}

/// Whether the segment `a -> b` is further than `reach` from everything inside `bounds`, by
/// enough that no rounding could say otherwise: twice `reach` past one of its sides.
///
/// Only ever a reason not to look. Asked as being past a side and not as overlapping, so that
/// a number that is not one is past none of them and what it belongs to is looked at.
fn certainly_outside((a, b): (Point, Point), bounds: &WorldBounds, reach: f64) -> bool {
    let room = 2.0 * reach.max(0.0);
    a.x.max(b.x) < bounds.min_x - room
        || a.x.min(b.x) > bounds.max_x + room
        || a.y.max(b.y) < bounds.min_y - room
        || a.y.min(b.y) > bounds.max_y + room
}

/// Whether the segment's bounding box overlaps the element's, allowing `tolerance`.
///
/// A cheap reject, and only a reject: two boxes overlapping says nothing about whether
/// the segment touches the shape. It is worth having because it is arithmetic on six
/// numbers where the alternative allocates an outline.
pub(crate) fn segment_box_overlaps(
    a: Point,
    b: Point,
    element: &DrawElement,
    tolerance: f64,
) -> bool {
    segment_overlaps(a, b, &element_rotated_bounds(element), tolerance)
}

/// [`segment_box_overlaps`] for a box worked out already.
fn segment_overlaps(a: Point, b: Point, bounds: &WorldBounds, tolerance: f64) -> bool {
    a.x.min(b.x) <= bounds.max_x + tolerance
        && a.x.max(b.x) >= bounds.min_x - tolerance
        && a.y.min(b.y) <= bounds.max_y + tolerance
        && a.y.max(b.y) >= bounds.min_y - tolerance
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::element::{create_element, DrawElementStyle, Geometry};
    use DrawElementType::{Arrow, Diamond, Ellipse, Figure, Freedraw, Line, Rectangle};

    fn of(kind: DrawElementType, points: &[[f64; 2]]) -> DrawElement {
        let place = Geometry {
            x: 100.0,
            y: 100.0,
            width: 120.0,
            height: 80.0,
        };
        let style = DrawElementStyle {
            stroke_width: 2.0,
            roundness: None,
            ..DrawElementStyle::default()
        };
        let mut element = create_element(kind, place, style, 0.0);
        if !points.is_empty() {
            element.points = Some(points.to_vec());
        }
        element
    }

    fn with(mut element: DrawElement, change: impl FnOnce(&mut DrawElement)) -> DrawElement {
        change(&mut element);
        element
    }

    /// One of everything whose box could be taken for less than what is drawn.
    fn zoo() -> Vec<DrawElement> {
        const BENT: [[f64; 2]; 4] = [[0.0, 0.0], [120.0, 0.0], [120.0, 80.0], [0.0, 80.0]];
        const RING: [[f64; 2]; 4] = [[0.0, 0.0], [120.0, 10.0], [60.0, 80.0], [0.0, 0.0]];
        let round = |element: &mut DrawElement| element.roundness = Some(8.0);
        let filled = |element: &mut DrawElement| element.background_color = "#ff0000".into();
        let elbow = |element: &mut DrawElement| element.elbowed = Some(true);
        let mut every = vec![
            of(Line, &BENT),
            with(of(Line, &BENT), round),
            with(
                of(Arrow, &[[0.0, 0.0], [-120.0, 80.0], [-90.0, 0.0]]),
                round,
            ),
            with(of(Arrow, &[[0.0, 0.0], [60.0, 0.0], [60.0, 80.0]]), elbow),
            with(of(Arrow, &[[0.0, 0.0], [60.0, 50.0], [-20.0, 80.0]]), elbow),
            with(of(Line, &RING), filled),
            with(with(of(Line, &RING), filled), round),
            with(of(Line, &BENT), |line| line.stroke_width = 60.0),
            of(Line, &[[0.0, 0.0], [120.0, 0.0]]),
            of(Line, &[[0.0, 0.0], [0.0, -80.0]]),
            of(Line, &[[30.0, 40.0]]),
            with(of(Line, &[]), |line| line.width = -120.0),
            with(of(Line, &BENT), |line| line.x = f64::NAN),
            of(
                Line,
                &[[0.0, 0.0], [120.0, 0.0], [f64::NAN, 5.0], [0.0, 80.0]],
            ),
            of(Freedraw, &BENT),
            with(of(Freedraw, &RING), filled),
            of(Rectangle, &[]),
            with(of(Rectangle, &[]), |shape| shape.width = -120.0),
            with(of(Ellipse, &[]), filled),
            with(of(Diamond, &[]), filled),
            with(of(Figure, &[]), filled),
            with(of(Figure, &[]), |shape| shape.height = -80.0),
        ];
        let turned = every
            .iter()
            .cloned()
            .map(|element| with(element, |it| it.angle = 0.7));
        every.extend(turned.collect::<Vec<_>>());
        every
    }

    /// Everywhere on and around [`zoo`].
    fn everywhere() -> impl Iterator<Item = Point> {
        (-10..38)
            .flat_map(|i| (-10..33).map(move |j| (i, j)))
            .map(|(i, j)| Point {
                x: f64::from(i) * 10.0,
                y: f64::from(j) * 10.0,
            })
    }

    #[test]
    fn a_box_never_spares_a_look_at_what_a_sweep_touches_in_sight() {
        let clip = |min_x, max_x| WorldBounds {
            min_x,
            min_y: 90.0,
            max_x,
            max_y: 300.0,
        };
        let mut touched = 0;
        // One that cuts them, and one that leaves in sight what bows out of their points.
        for clip in [clip(60.0, 190.0), clip(-500.0, 500.0)] {
            for (i, element) in zoo().iter().enumerate() {
                for (a, tolerance) in everywhere().flat_map(|a| [(a, 0.0), (a, 4.0), (a, 60.0)]) {
                    let past = Point {
                        x: a.x + 30.0,
                        y: a.y - 20.0,
                    };
                    for b in [a, past] {
                        let want = sweep_hits_in_sight(element, a, b, tolerance, &clip);
                        let got = segment_hits_clipped(element, a, b, tolerance, &clip);
                        assert_eq!(got, want, "{i}: {element:?} from {a:?} within {tolerance}");
                        touched += u32::from(want);
                    }
                }
            }
        }
        assert!(touched > 1_000, "only {touched} touches to tell apart");
    }

    #[test]
    fn a_box_never_spares_a_look_at_a_line_under_the_pointer() {
        let mut hit = 0;
        for (i, line) in zoo().iter().enumerate() {
            if !matches!(line.kind, Line | Arrow) {
                continue;
            }
            for at in everywhere() {
                let (x, y) = to_element_local(line, at.x, at.y);
                for tolerance in [-2.0, 0.0, 4.0, 135.0] {
                    let want = hit_traced(line, x, y, tolerance);
                    let got = hit_test_element(line, at.x, at.y, tolerance);
                    assert_eq!(got, want, "{i}: {line:?} at {at:?} within {tolerance}");
                    hit += u32::from(want);
                }
            }
        }
        assert!(hit > 1_000, "only {hit} hits to tell apart");
    }
}
