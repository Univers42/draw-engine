//! Bucket fill: the region under a click, as a polygon.
//!
//! A raster bucket floods pixels. That is not available here — there are no pixels to
//! flood, only elements — so the region is derived geometrically instead, and the result
//! is a real polygon element that moves, scales and exports like anything else drawn.
//!
//! The pipeline, in order:
//!
//! 1. **Owner** — the closed element under the click, if there is one. The common case,
//!    and it bounds the search to that element's box.
//! 2. **Boundary segments** — every visible outline near the click, clipped to the parts
//!    that are actually on screen. Anything buried under opaque paint is not a boundary,
//!    because the person clicking cannot see it.
//! 3. **Planar arrangement** — those segments made into a graph: near-identical vertices
//!    merged, crossings split, T-junctions split, visible gaps bridged.
//! 4. **Face extraction** — a half-edge walk that traces every cell of the arrangement.
//! 5. **Face selection** — the smallest *bounded* face containing the click, plus the
//!    islands inside it, which become holes.
//! 6. **Simplification** — the ring reduced to a sane number of points, holes spliced in
//!    as zero-width keyholes so the result is still one closed polygon.
//! 7. **Z-order** — where the new element goes in the stack so it neither buries what is
//!    inside it nor lets older paint show through it.
//!
//! Transcribed from Excalidraw's `packages/element/src/bucketFill.ts`. The two places
//! this deliberately differs from theirs are marked at their definitions:
//! `line_element_ideal_segments` and `freedraw_ideal_segments`, both because our renderer
//! does not smooth paths the way theirs does, so the logical path *is* the drawn path.
//!
//! Two things go past it, fresh designs of 2026-12-29 (`docs/reference/bucket.md` in the
//! app's repository): `search_near`, for a board too full to count whole, and
//! `find_pocket`, which closes a wider gap when nothing else closes the region. Both run
//! only where the transcription has no answer, or where its answer runs along the outline
//! of the scene the click is in.

use std::collections::{HashMap, HashSet};

use crate::camera::{Point, WorldBounds};
use crate::scene::element::{DrawElement, DrawElementType, FillStyle};
use crate::scene::geometry::{
    distance_to_segment, element_outline, element_outline_bounds, is_transparent, outline_edges,
    outline_is_closed, polygon_area, polygon_includes_point, polygon_includes_point_non_zero,
    polygon_signed_area, segment_intersection_point,
};
// The same Ramer–Douglas–Peucker the lasso simplifies its trail with, and the same one
// Excalidraw's freedraw renderer uses. One implementation, so a fill's outline and a
// lasso's loop cannot disagree about what a redundant point is.
use crate::selection::lasso::simplify_path;

/// How big a visual gap between strokes still counts as closed, in world px.
///
/// This is a *bridging* radius, not a snapping one: gaps are closed by adding short
/// connector edges between loose stroke ends, never by relocating vertices — so a
/// generous value here does not distort the filled shape.
pub const BUCKET_FILL_GAP_TOLERANCE: f64 = 6.0;

/// The widest gap that is closed when nothing else closes the region, in world px.
///
/// A fresh design, 2026-12-29, beyond Excalidraw: its bucket stops at
/// [`BUCKET_FILL_GAP_TOLERANCE`] at every zoom (`bucketFill.ts@1118751f:92-99`). Unlike that
/// tolerance, this one is never used on a region that lines already close, and a fill that
/// rests on it says so.
///
/// The engine widens it to [`BUCKET_FILL_WIDE_GAP_ON_SCREEN`] screen pixels when that is
/// more, and never past [`BUCKET_FILL_WIDE_GAP_LIMIT`]: zoomed out, a gap she cannot see is
/// not one she left.
pub const BUCKET_FILL_WIDE_GAP: f64 = 24.0;
pub const BUCKET_FILL_WIDE_GAP_ON_SCREEN: f64 = 8.0;
pub const BUCKET_FILL_WIDE_GAP_LIMIT: f64 = 64.0;

/// How far apart two fills' bounds may lie and still count as the same region.
///
/// Covers the pipeline's own jitter — polygon simplification (~0.75px) and node merging
/// (`snap_epsilon`) — while staying under a typical stroke width, so "the same region"
/// means what it looks like it means.
pub const BUCKET_FILL_REGION_MATCH_TOLERANCE: f64 = 2.0;

/// How deep inside a coverer a stroke must lie before it counts as hidden.
///
/// A fill's polygon runs along the *centreline* of the strokes bounding it, so without a
/// margin the fill — itself a coverer — would clip its own boundary strokes on the next
/// click and adjacent regions would silently merge. A stroke sitting on a coverer's edge
/// still paints its outer half; only strokes buried deeper than this stay clipped.
pub const BUCKET_FILL_COVER_MARGIN: f64 = 2.0;

/// How close a path's ends must be for the renderer to treat it as closed.
///
/// Whether a fill treats a stroke as closed has to agree with whether the renderer paints
/// its background, or a shape that looks filled would not stop a fill — so this is
/// deliberately the renderer's rule and not `gap_tolerance`. Re-exported from the geometry
/// rather than restated, so the two cannot drift apart.
pub use crate::scene::geometry::LINE_CONFIRM_THRESHOLD;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BucketFillOptions {
    /// Geometric fidelity: vertices closer than this collapse to one graph node, and a
    /// node this close to a stroke splits it.
    ///
    /// Keep it **small**. Merging relocates a vertex to the first-seen position, so this
    /// is the upper bound on how far the filled shape may drift from the actual strokes.
    pub snap_epsilon: f64,
    /// Connectivity: loose stroke ends within this distance of other geometry are bridged
    /// with a connector edge so the region reads as closed.
    ///
    /// Unlike `snap_epsilon` this costs no fidelity — bridges add edges, they never move
    /// vertices — so it can afford to be generous.
    pub gap_tolerance: f64,
    /// Faces and polygons smaller than this are discarded.
    pub min_area: f64,
    /// Above this many input segments, give up rather than freeze on the click.
    pub max_boundary_segments: usize,
    /// Cap on the number of points in the generated polygon.
    pub max_generated_points: usize,
    /// Initial half-extent of the owner-less search box, doubled up to three times while
    /// the face found still touches the box frontier.
    pub fallback_search_radius: f64,
    /// Initial half-extent of the box searched when the board is too full to count whole,
    /// doubled up to six times. See `search_near`.
    pub near_search_radius: f64,
    /// The widest gap between stroke ends that is closed when nothing else closes the
    /// region under the click, and she is told. At or under `gap_tolerance`, no gap wider
    /// than `gap_tolerance` is ever closed. See `find_pocket`.
    pub wide_gap: f64,
}

impl Default for BucketFillOptions {
    fn default() -> Self {
        Self {
            snap_epsilon: 0.5,
            gap_tolerance: BUCKET_FILL_GAP_TOLERANCE,
            min_area: 4.0,
            max_boundary_segments: 2560,
            max_generated_points: 1536,
            fallback_search_radius: 512.0,
            near_search_radius: 64.0,
            wide_gap: BUCKET_FILL_WIDE_GAP,
        }
    }
}

/// Why no polygon came back.
///
/// Separate variants because the host says different things about them: an open region is
/// worth a word to the person clicking, whereas a click on empty canvas is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BucketFillFailure {
    /// Nothing closed under the pointer, and the fallback search found no region either.
    NoOwner,
    /// There is a shape here, but its outline does not enclose the click.
    OpenRegion,
    /// The arrangement was too big to resolve in the time a click may take.
    TooComplex,
    /// The click is inside a shape whose gap is too wide to close for her: wider than
    /// `wide_gap`, and no more than twice that.
    Leaking,
    /// A region, but smaller than `min_area`.
    TooSmall,
    /// The ring collapsed under simplification.
    InvalidPolygon,
    /// The region is a shape, or paint already there, that someone else in the room holds:
    /// colouring it would write on what is theirs (`engine/peers.rs`). The search itself
    /// never says so — it reads the board, not the room.
    Held,
}

/// Where the fill goes in the scene order, relative to an existing element.
///
/// Relative rather than absolute so the caller can resolve it against whatever array it
/// inserts into, including one that still holds deleted elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Above,
    Below,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BucketFillInsertion {
    pub placement: Placement,
    pub element_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BucketFill {
    /// The closed element under the click, or `None` for a region resolved by the
    /// owner-less fallback — a region formed by open lines belongs to no one element.
    pub owner_id: Option<String>,
    /// The elements, other than the owner, whose outlines actually bound the fill.
    pub boundary_element_ids: Vec<String>,
    /// The closed ring, in world coordinates.
    ///
    /// When the region contains islands this is a keyhole path: hole contours spliced in
    /// through zero-width bridges, so it still renders as one polygon with its holes
    /// unpainted.
    pub scene_points: Vec<Point>,
    pub insertion: BucketFillInsertion,
    /// The longest join the region rests on, in world px, and 0 when lines alone close it.
    /// Over `gap_tolerance`, a gap she could see was closed for her, and the host says so.
    pub closed_gap: f64,
    /// Whether the region runs along the outline of the scene the click is in: the scene's
    /// own paper, or a part of it, and not a shape that lines close.
    pub is_paper: bool,
}

// -----------------------------------------------------------------------------
// small geometry helpers
// -----------------------------------------------------------------------------

fn expand_bounds(b: WorldBounds, pad: f64) -> WorldBounds {
    WorldBounds {
        min_x: b.min_x - pad,
        min_y: b.min_y - pad,
        max_x: b.max_x + pad,
        max_y: b.max_y + pad,
    }
}

fn bounds_intersect(a: WorldBounds, b: WorldBounds) -> bool {
    a.min_x <= b.max_x && a.max_x >= b.min_x && a.min_y <= b.max_y && a.max_y >= b.min_y
}

fn point_distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Where `q` falls along the line through `a`-`b`, as a fraction of its length.
fn project_param(a: Point, b: Point, q: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return 0.0;
    }
    ((q.x - a.x) * dx + (q.y - a.y) * dy) / len2
}

fn point_at_param(a: Point, b: Point, t: f64) -> Point {
    Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

fn perpendicular_distance(p: Point, a: Point, b: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx.hypot(dy);
    if len == 0.0 {
        return point_distance(p, a);
    }
    ((p.x - a.x) * dy - (p.y - a.y) * dx).abs() / len
}

/// Visit every grid cell the `inflate`-expanded segment passes through.
///
/// Column by column rather than over the whole bounding box, so a long diagonal visits the
/// cells it actually passes near instead of the whole rectangle it spans — which for a
/// scene-crossing stroke is the difference between a handful of cells and thousands.
fn for_each_cell_along_segment(
    a: Point,
    b: Point,
    inflate: f64,
    cell_size: f64,
    mut visit: impl FnMut(i64, i64),
) {
    let min_x = a.x.min(b.x);
    let max_x = a.x.max(b.x);
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let from_cx = ((min_x - inflate) / cell_size).floor() as i64;
    let to_cx = ((max_x + inflate) / cell_size).floor() as i64;
    for cx in from_cx..=to_cx {
        // The segment's y-extent over this column's (inflated) x-interval.
        let (mut y0, mut y1) = (a.y, b.y);
        if dx != 0.0 {
            let t0 = (min_x.max(cx as f64 * cell_size - inflate) - a.x) / dx;
            let t1 = (max_x.min((cx + 1) as f64 * cell_size + inflate) - a.x) / dx;
            y0 = a.y + t0 * dy;
            y1 = a.y + t1 * dy;
        }
        let from_cy = ((y0.min(y1) - inflate) / cell_size).floor() as i64;
        let to_cy = ((y0.max(y1) + inflate) / cell_size).floor() as i64;
        for cy in from_cy..=to_cy {
            visit(cx, cy);
        }
    }
}

/// Remove the `cuts` intervals from the `base` intervals.
fn subtract_intervals(base: Vec<(f64, f64)>, cuts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut result = base;
    for &(c0, c1) in cuts {
        let mut next = Vec::new();
        for &(b0, b1) in &result {
            if c1 <= b0 || c0 >= b1 {
                next.push((b0, b1));
                continue;
            }
            if c0 > b0 {
                next.push((b0, c0));
            }
            if c1 < b1 {
                next.push((c1, b1));
            }
        }
        result = next;
    }
    result
}

/// Node store that merges points within `eps` into one node.
///
/// Cell-hashed rather than scanned, and that is not only for speed: "the first node
/// already within `eps` wins" is the rule, so the order candidates are examined in is part
/// of the answer whenever two existing nodes both sit within `eps` of a new point.
#[derive(Clone)]
struct NodeStore {
    nodes: Vec<Point>,
    cells: HashMap<(i64, i64), Vec<usize>>,
    eps: f64,
    cell_size: f64,
}

impl NodeStore {
    fn new(eps: f64) -> Self {
        Self {
            nodes: Vec::new(),
            cells: HashMap::new(),
            eps,
            // Never below 1: an epsilon of 0.5 with a matching cell size would put the
            // 3×3 neighbourhood at 1.5px, which is still wider than eps, but a much
            // smaller epsilon would make the grid enormous for no gain.
            cell_size: eps.max(1.0),
        }
    }

    fn get_or_create(&mut self, p: Point) -> usize {
        let cx = (p.x / self.cell_size).floor() as i64;
        let cy = (p.y / self.cell_size).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = self.cells.get(&(cx + dx, cy + dy)) {
                    for &idx in bucket {
                        if point_distance(self.nodes[idx], p) <= self.eps {
                            return idx;
                        }
                    }
                }
            }
        }
        let idx = self.nodes.len();
        self.nodes.push(p);
        self.cells.entry((cx, cy)).or_default().push(idx);
        idx
    }

    /// Visit every node within `radius` of `p`.
    ///
    /// A superset, at cell granularity — nodes slightly beyond `radius` come back too, so
    /// callers check the distance themselves.
    fn for_each_in_radius(&self, p: Point, radius: f64, mut visit: impl FnMut(usize)) {
        let from_cx = ((p.x - radius) / self.cell_size).floor() as i64;
        let to_cx = ((p.x + radius) / self.cell_size).floor() as i64;
        let from_cy = ((p.y - radius) / self.cell_size).floor() as i64;
        let to_cy = ((p.y + radius) / self.cell_size).floor() as i64;
        for cx in from_cx..=to_cx {
            for cy in from_cy..=to_cy {
                if let Some(bucket) = self.cells.get(&(cx, cy)) {
                    for &index in bucket {
                        visit(index);
                    }
                }
            }
        }
    }
}

// -----------------------------------------------------------------------------
// what an element is, for the purposes of a fill
// -----------------------------------------------------------------------------

/// Whether this element type paints its `background_color` at all.
/// Element kinds that can carry a background colour of their own.
pub fn has_background(kind: DrawElementType) -> bool {
    matches!(
        kind,
        DrawElementType::Rectangle
            | DrawElementType::StickyNote
            | DrawElementType::Ellipse
            | DrawElementType::Diamond
            | DrawElementType::Figure
            | DrawElementType::Line
            | DrawElementType::Freedraw
            | DrawElementType::Embed
    )
}

/// Element types whose outlines can take part in a fill, as owner or as boundary.
///
/// Text, image, embed and arrows are out: an arrow is a pointer rather than an enclosure,
/// and the rest have no outline a person would expect to hold paint.
fn is_fill_boundary_type(kind: DrawElementType) -> bool {
    matches!(
        kind,
        DrawElementType::Rectangle
            | DrawElementType::Diamond
            | DrawElementType::Ellipse
            | DrawElementType::Figure
            | DrawElementType::Frame
            | DrawElementType::Line
            | DrawElementType::Freedraw
    )
}

/// Whether a colour is fully opaque — not transparent, and carrying no alpha below 1.
///
/// Anything under a colour that is not opaque shows through, so such a colour cannot hide
/// an outline and must not count as a coverer.
fn is_opaque_color(color: &str) -> bool {
    let c = color.trim();
    if is_transparent(c) {
        return false;
    }
    if let Some(hex) = c.strip_prefix('#') {
        // #RGBA and #RRGGBBAA carry an alpha channel; #RGB and #RRGGBB do not.
        return match hex.len() {
            4 => u8::from_str_radix(&hex[3..4], 16)
                .map(|a| a == 0xf)
                .unwrap_or(false),
            8 => u8::from_str_radix(&hex[6..8], 16)
                .map(|a| a == 0xff)
                .unwrap_or(false),
            _ => true,
        };
    }
    if let Some(rest) = c.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        if let Some(alpha) = rest.split(',').nth(3) {
            return alpha
                .trim()
                .parse::<f64>()
                .map(|a| a >= 1.0)
                .unwrap_or(false);
        }
    }
    true
}

use crate::scene::geometry::{is_path_a_loop, is_valid_polygon};

fn element_points(element: &DrawElement) -> &[[f64; 2]] {
    element.points.as_deref().unwrap_or(&[])
}

fn is_invisible(element: &DrawElement) -> bool {
    element.opacity <= 0.0
}

/// Whether the element paints an opaque background — i.e. can actually hide what is under
/// it.
///
/// Types that never render a background, see-through fill styles, partial opacity and
/// colours carrying alpha all fail this, because anything beneath them still shows.
pub fn renders_opaque_fill(element: &DrawElement) -> bool {
    if !has_background(element.kind)
        || element.fill_style != FillStyle::Solid
        || element.opacity < 100.0
        || !is_opaque_color(&element.background_color)
    {
        return false;
    }
    // An open stroke never paints its background, whatever colour it is set to. Geometric,
    // not the `polygon` flag: `render/opts.rs`'s own fill decision for a line asks only
    // whether its points loop, so this has to ask the same question or a line whose loop
    // was never toggled would paint on canvas but not count as opaque here.
    if matches!(
        element.kind,
        DrawElementType::Line | DrawElementType::Freedraw
    ) && !is_path_a_loop(element_points(element))
    {
        return false;
    }
    true
}

/// Whether the element puts any pixels on the canvas at all.
fn renders_any_mark(element: &DrawElement) -> bool {
    !is_invisible(element)
        && (element.kind == DrawElementType::Image
            || !is_transparent(&element.stroke_color)
            || (has_background(element.kind) && !is_transparent(&element.background_color)))
}

/// Whether the element reads as pure paint the bucket could have produced.
///
/// Recognised by **shape, not by a marker**: a marker would go stale the moment someone
/// restyles a fill, and a hand-drawn strokeless background polygon is indistinguishable
/// from a generated one anyway. Such paint is never an owner, and is what the host
/// restyles in place when the same region is clicked again.
pub fn is_bucket_fill_compatible(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Line
        && is_valid_polygon(element_points(element))
        && !is_invisible(element)
        && !is_transparent(&element.background_color)
        && is_transparent(&element.stroke_color)
}

fn is_closed_owner_candidate(element: &DrawElement) -> bool {
    if !is_fill_boundary_type(element.kind) {
        return false;
    }
    match element.kind {
        DrawElementType::Line => is_valid_polygon(element_points(element)),
        DrawElementType::Freedraw => is_path_a_loop(element_points(element)),
        _ => true,
    }
}

/// Boundary and coverer roles are decided by **visibility, not provenance**: a generated
/// fill takes part like anything else. In practice its transparent stroke keeps it out of
/// the boundary set — but once someone gives a fill a visible stroke, that outline
/// genuinely bounds regions on screen and has to bound new fills too.
fn is_eligible_boundary(element: &DrawElement) -> bool {
    !is_invisible(element)
        && is_fill_boundary_type(element.kind)
        && !is_transparent(&element.stroke_color)
}

// -----------------------------------------------------------------------------
// element geometry
// -----------------------------------------------------------------------------

/// Boundary segments for a line element, from its logical path.
///
/// Not from its rough rendering: rough draws a line as two jittery passes, and filling to
/// those makes the fill hug the inner pass and leaves an unfilled sliver between them. The
/// logical path runs down the stroke's centreline, so the fill straddles the sketchy
/// stroke — which is how shape backgrounds are painted already. It also makes the
/// endpoints genuine degree-1 nodes, which is exactly what the bridging pass keys on.
///
/// **Differs from Excalidraw here:** theirs re-samples a curved line along the same bezier
/// fit the renderer uses. Ours has no curve fitting for lines, so the points *are* the
/// path and there is nothing to re-sample.
fn line_element_ideal_segments(element: &DrawElement) -> Vec<(Point, Point)> {
    let points = crate::selection::linear::world_points(element);
    points.windows(2).map(|w| (w[0], w[1])).collect()
}

/// Boundary segments for a freedraw element.
///
/// **Differs from Excalidraw here:** theirs uses perfect-freehand's smoothed centreline,
/// because their renderer smooths between raw points that can sit 20px apart. Ours draws
/// the raw points, so the raw points are what is on screen.
fn freedraw_ideal_segments(element: &DrawElement) -> Vec<(Point, Point)> {
    line_element_ideal_segments(element)
}

/// Every segment of the element's outline.
fn element_segments(element: &DrawElement) -> Vec<(Point, Point)> {
    match element.kind {
        DrawElementType::Line | DrawElementType::Arrow => line_element_ideal_segments(element),
        DrawElementType::Freedraw => freedraw_ideal_segments(element),
        _ => {
            let outline = element_outline(element);
            outline_edges(&outline, outline_is_closed(element))
        }
    }
}

/// The element's outline as a closed ring, for containment tests.
fn element_ring(element: &DrawElement) -> Vec<Point> {
    element_outline(element)
}

fn is_point_in_element(p: Point, element: &DrawElement) -> bool {
    let ring = element_ring(element);
    ring.len() >= 3 && polygon_includes_point(p, &ring)
}

/// Clip a segment down to the parts that are actually visible.
///
/// A portion only counts as covered when it lies inside the coverer by at least `margin`.
/// A stroke whose centreline sits *on* a coverer's edge — which is the shape a fill
/// bounded by that stroke takes — still paints its outer half, so it has to keep bounding;
/// without the margin a fill would clip away its own boundary on the next click and
/// neighbouring regions would quietly merge into one.
fn clip_segment_to_visible(
    a: Point,
    b: Point,
    coverers: &[std::rc::Rc<CovererShape>],
    eps: f64,
    margin: f64,
) -> Vec<(Point, Point)> {
    let mut intervals = vec![(0.0, 1.0)];
    // A coverer whose box the segment stays clear of neither crosses it nor holds any of
    // it, so it is not asked. Twice `eps`, because a crossing is accepted within `eps` of
    // each of the two segments.
    let reach = WorldBounds {
        min_x: a.x.min(b.x) - 2.0 * eps,
        min_y: a.y.min(b.y) - 2.0 * eps,
        max_x: a.x.max(b.x) + 2.0 * eps,
        max_y: a.y.max(b.y) + 2.0 * eps,
    };
    for coverer in coverers {
        if intervals.is_empty() {
            break;
        }
        if !bounds_intersect(reach, coverer.bounds) {
            continue;
        }
        let mut breaks: Vec<f64> = coverer
            .segments
            .iter()
            .filter_map(|&(c, d)| segment_intersection_point((a, b), (c, d), eps))
            .map(|p| project_param(a, b, p))
            .filter(|&t| t > 0.0 && t < 1.0)
            .collect();
        breaks.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        breaks.insert(0, 0.0);
        breaks.push(1.0);

        let mut covered = Vec::new();
        for k in 0..breaks.len() - 1 {
            let (t0, t1) = (breaks[k], breaks[k + 1]);
            if t1 - t0 < 1e-9 {
                continue;
            }
            let mid = point_at_param(a, b, (t0 + t1) / 2.0);
            if coverer.holds(mid) && coverer.distance_to(mid) > margin {
                covered.push((t0, t1));
            }
        }
        if !covered.is_empty() {
            intervals = subtract_intervals(intervals, &covered);
        }
    }
    intervals
        .into_iter()
        .filter(|&(t0, t1)| {
            point_distance(point_at_param(a, b, t0), point_at_param(a, b, t1)) >= eps
        })
        .map(|(t0, t1)| (point_at_param(a, b, t0), point_at_param(a, b, t1)))
        .collect()
}

// -----------------------------------------------------------------------------
// planar arrangement and face extraction
// -----------------------------------------------------------------------------

struct WorkingSegment {
    a: usize,
    b: usize,
    pa: Point,
    pb: Point,
    box_: WorldBounds,
    element_id: String,
    splits: Vec<(usize, f64)>,
}

/// A segment and the element it came from.
#[derive(Clone, PartialEq)]
struct SourceSegment {
    a: Point,
    b: Point,
    element_id: String,
}

/// A face ring plus the elements whose outlines bound it.
#[derive(Clone)]
struct Face {
    ring: Vec<Point>,
    /// The same ring as nodes of the arrangement it was walked from, so that a caller can
    /// ask what each of its edges is.
    nodes: Vec<usize>,
    contributors: HashSet<String>,
    /// Which connected component of the arrangement this face belongs to.
    ///
    /// Faces of *other* components lying inside a selected face are islands, and become
    /// holes. Faces of the same component are just its own subdivisions, and do not.
    component_id: usize,
}

fn edge_key(u: usize, v: usize) -> (usize, usize) {
    if u < v {
        (u, v)
    } else {
        (v, u)
    }
}

/// Live edges by the grid cells they pass through.
///
/// Entries are never removed: an edge that was split is still listed, and whoever reads a
/// cell checks each entry against the arrangement's own set of edges.
#[derive(Clone)]
struct EdgeGrid {
    cell_size: f64,
    cells: HashMap<(i64, i64), Vec<(usize, usize)>>,
}

impl EdgeGrid {
    fn new(cell_size: f64) -> Self {
        Self {
            cell_size,
            cells: HashMap::new(),
        }
    }

    fn insert(&mut self, a: Point, b: Point, u: usize, v: usize) {
        let cells = &mut self.cells;
        for_each_cell_along_segment(a, b, 0.0, self.cell_size, |cx, cy| {
            cells.entry((cx, cy)).or_default().push((u, v));
        });
    }

    fn cell_of(&self, p: Point) -> (i64, i64) {
        (
            (p.x / self.cell_size).floor() as i64,
            (p.y / self.cell_size).floor() as i64,
        )
    }
}

/// The planar straight-line graph a click's region is read from: every boundary segment
/// near the click, with near-identical vertices merged, crossings and T-junctions split,
/// and visible gaps bridged.
///
/// Collinear overlapping segments need no pass of their own: a 1D overlap always puts at
/// least one segment's endpoint on the other segment, so the T-junction pass splits them
/// and the node-pair dedupe in `add_edge` collapses the coincident pieces into one.
#[derive(Clone)]
struct Arrangement {
    eps: f64,
    store: NodeStore,
    edge_set: HashSet<(usize, usize)>,
    adjacency: HashMap<usize, Vec<usize>>,
    edge_to_elements: HashMap<(usize, usize), HashSet<String>>,
    /// The first element that produced each node, used to attribute bridge edges.
    node_element: HashMap<usize, String>,
    /// The longer side of the box the segments span.
    span: f64,
    /// What a bridge is attributed to when its end has no source. Every node gets a source
    /// when it is created; this is defensive.
    fallback_element: String,
    /// Every stroke end the arrangement began with, and the node the gap pass joined it
    /// to when it joined it. Read by the wide pass, which has to tell an end that was
    /// really closed from one that was only tied back to its own stroke.
    ends: Vec<(usize, Option<usize>)>,
    /// The joins the wide pass added, and how long each is.
    joins: HashMap<(usize, usize), f64>,
}

impl Arrangement {
    /// Build the graph from the collected segments and bridge its gaps.
    ///
    /// `None` when the arrangement is too big to resolve. An arrangement with no usable
    /// edge is not an error: it has no faces, and that is all.
    fn build(raw_segments: &[SourceSegment], options: &BucketFillOptions) -> Option<Self> {
        let eps = options.snap_epsilon;
        // Two radii, deliberately decoupled. `eps` governs node merging and T-junctions,
        // and must stay small because merging *relocates* vertices and T-junctions route
        // edges *through* nodes — so it bounds how far the fill can drift from the real
        // strokes. `gap_tolerance` governs bridging, which only ever adds edges, so it
        // can be generous.
        let mut store = NodeStore::new(eps);
        let mut segments: Vec<WorkingSegment> = Vec::new();
        let mut node_element: HashMap<usize, String> = HashMap::new();

        for source in raw_segments {
            // Sub-epsilon segments are deliberately *not* dropped: their endpoints merge
            // into the same node, which collapses them while keeping the outline chain
            // connected. Dropping them would disconnect densely subdivided curves — the
            // tiny corner arcs a diamond has even with no roundness — and leave the
            // region open.
            let a = store.get_or_create(source.a);
            let b = store.get_or_create(source.b);
            node_element
                .entry(a)
                .or_insert_with(|| source.element_id.clone());
            node_element
                .entry(b)
                .or_insert_with(|| source.element_id.clone());
            if a == b {
                continue;
            }
            let pa = store.nodes[a];
            let pb = store.nodes[b];
            segments.push(WorkingSegment {
                a,
                b,
                pa,
                pb,
                element_id: source.element_id.clone(),
                box_: WorldBounds {
                    min_x: pa.x.min(pb.x),
                    min_y: pa.y.min(pb.y),
                    max_x: pa.x.max(pb.x),
                    max_y: pa.y.max(pb.y),
                },
                splits: vec![(a, 0.0), (b, 1.0)],
            });
        }

        // Transversal intersections. Broad phase: sort by bbox min-x and sweep, so each
        // candidate pair is tested once. A grid is a poor fit here — dense overlapping
        // segments share many consecutive cells, and deduping the geometry test still
        // re-enumerates every pair in every cell.
        let mut by_min_x: Vec<usize> = (0..segments.len()).collect();
        by_min_x.sort_by(|&a, &b| {
            segments[a]
                .box_
                .min_x
                .partial_cmp(&segments[b].box_.min_x)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for oi in 0..by_min_x.len() {
            let i = by_min_x[oi];
            let sweep_max_x = segments[i].box_.max_x + eps;
            for &j in by_min_x.iter().skip(oi + 1) {
                if segments[j].box_.min_x > sweep_max_x {
                    break;
                }
                if !bounds_intersect(expand_bounds(segments[i].box_, eps), segments[j].box_) {
                    continue;
                }
                let Some(intersection) = segment_intersection_point(
                    (segments[i].pa, segments[i].pb),
                    (segments[j].pa, segments[j].pb),
                    eps,
                ) else {
                    continue;
                };
                let node = store.get_or_create(intersection);
                // Intersection nodes need a source too: one may end up a loose end after
                // visibility clipping and get bridged, and bridge attribution reads this.
                node_element
                    .entry(node)
                    .or_insert_with(|| segments[i].element_id.clone());
                let p = store.nodes[node];
                let ti = project_param(segments[i].pa, segments[i].pb, p);
                let tj = project_param(segments[j].pa, segments[j].pb, p);
                segments[i].splits.push((node, ti));
                segments[j].splits.push((node, tj));
            }
        }

        // Intersection splitting can inflate the node count quadratically in pathological
        // scenes. Bail before the later passes turn a click into a multi-second freeze.
        if store.nodes.len() > options.max_boundary_segments * 4 {
            return None;
        }

        // Broad phase for T-junctions: put each segment in the cells along its path,
        // inflated by `eps`. The cell size scales with the scene so even a scene-spanning
        // segment walks a bounded number of cells.
        let mut scene_min_x = f64::INFINITY;
        let mut scene_min_y = f64::INFINITY;
        let mut scene_max_x = f64::NEG_INFINITY;
        let mut scene_max_y = f64::NEG_INFINITY;
        for s in &segments {
            scene_min_x = scene_min_x.min(s.box_.min_x);
            scene_min_y = scene_min_y.min(s.box_.min_y);
            scene_max_x = scene_max_x.max(s.box_.max_x);
            scene_max_y = scene_max_y.max(s.box_.max_y);
        }
        let scene_span = (scene_max_x - scene_min_x)
            .max(scene_max_y - scene_min_y)
            .max(0.0);
        let seg_cell_size = (eps * 2.0).max(scene_span / 128.0);
        let mut seg_grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, s) in segments.iter().enumerate() {
            for_each_cell_along_segment(s.pa, s.pb, eps, seg_cell_size, |cx, cy| {
                seg_grid.entry((cx, cy)).or_default().push(index);
            });
        }

        // T-junctions: split any segment passing within `eps` of an existing node.
        // Deliberately tight — routing an edge through a node further off the stroke would
        // visibly bend the filled shape. Wider gaps are the bridging pass's job instead.
        //
        // Each node tests only the segments in its own cell: the eps-inflated insertion
        // above guarantees any segment within `eps` of the node is there. No nodes are
        // created in this pass, so the grid stays complete throughout it.
        for (n, &q) in store.nodes.iter().enumerate() {
            let key = (
                (q.x / seg_cell_size).floor() as i64,
                (q.y / seg_cell_size).floor() as i64,
            );
            let Some(bucket) = seg_grid.get(&key) else {
                continue;
            };
            for &index in bucket {
                let segment = &segments[index];
                if n == segment.a || n == segment.b {
                    continue;
                }
                let t = project_param(segment.pa, segment.pb, q);
                if t <= 0.0 || t >= 1.0 {
                    continue;
                }
                if distance_to_segment(
                    q.x,
                    q.y,
                    segment.pa.x,
                    segment.pa.y,
                    segment.pb.x,
                    segment.pb.y,
                ) <= eps
                {
                    segments[index].splits.push((n, t));
                }
            }
        }

        let mut arrangement = Self {
            eps,
            store,
            edge_set: HashSet::new(),
            adjacency: HashMap::new(),
            edge_to_elements: HashMap::new(),
            node_element,
            span: scene_span,
            fallback_element: segments
                .first()
                .map(|s| s.element_id.clone())
                .unwrap_or_default(),
            ends: Vec::new(),
            joins: HashMap::new(),
        };

        // Emit atomic edges.
        for segment in &segments {
            let mut by_node: Vec<(usize, f64)> = Vec::new();
            let mut seen: HashSet<usize> = HashSet::new();
            for &(node, t) in &segment.splits {
                if seen.insert(node) {
                    by_node.push((node, t));
                }
            }
            by_node.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            for k in 0..by_node.len().saturating_sub(1) {
                arrangement.add_edge(by_node[k].0, by_node[k + 1].0, &segment.element_id);
            }
        }

        if !arrangement.edge_set.is_empty() {
            arrangement.bridge(eps.max(options.gap_tolerance));
        }
        Some(arrangement)
    }

    /// Add the edge `u`-`v`, attributed to `element`. `true` when the edge is new.
    fn add_edge(&mut self, u: usize, v: usize, element: &str) -> bool {
        if u == v || point_distance(self.store.nodes[u], self.store.nodes[v]) < self.eps {
            return false;
        }
        let key = edge_key(u, v);
        self.edge_to_elements
            .entry(key)
            .or_default()
            .insert(String::from(element));
        if self.edge_set.insert(key) {
            self.adjacency.entry(u).or_default().push(v);
            self.adjacency.entry(v).or_default().push(u);
            true
        } else {
            false
        }
    }

    /// Take the edge `u`-`v` out, and hand back who it belonged to.
    fn unlink(&mut self, u: usize, v: usize) -> HashSet<String> {
        let key = edge_key(u, v);
        self.edge_set.remove(&key);
        let owners = self.edge_to_elements.remove(&key).unwrap_or_default();
        if let Some(list) = self.adjacency.get_mut(&u) {
            if let Some(at) = list.iter().position(|&x| x == v) {
                list.remove(at);
            }
        }
        if let Some(list) = self.adjacency.get_mut(&v) {
            if let Some(at) = list.iter().position(|&x| x == u) {
                list.remove(at);
            }
        }
        owners
    }

    /// How many different nodes `node` is joined to.
    fn degree(&self, node: usize) -> usize {
        self.adjacency
            .get(&node)
            .map(|n| n.iter().collect::<HashSet<_>>().len())
            .unwrap_or(0)
    }

    /// The element a bridge from `node` is attributed to.
    fn source_of(&self, node: usize) -> String {
        self.node_element
            .get(&node)
            .cloned()
            .unwrap_or_else(|| self.fallback_element.clone())
    }

    /// Split the live edge `eu`-`ev` at `at`, a node lying on it, keeping its owners.
    fn split_edge(&mut self, grid: &mut EdgeGrid, eu: usize, ev: usize, at: usize, by: &str) {
        let key = edge_key(eu, ev);
        if !self.node_element.contains_key(&at) {
            let source = self
                .edge_to_elements
                .get(&key)
                .and_then(|owners| owners.iter().min().cloned())
                .unwrap_or_else(|| by.to_string());
            self.node_element.insert(at, source);
        }
        let owners = self.unlink(eu, ev);
        let owners: Vec<String> = if owners.is_empty() {
            vec![by.to_string()]
        } else {
            let mut sorted: Vec<String> = owners.into_iter().collect();
            sorted.sort();
            sorted
        };
        for owner in &owners {
            self.add_edge(eu, at, owner.as_str());
            self.add_edge(at, ev, owner.as_str());
        }
        grid.insert(self.store.nodes[eu], self.store.nodes[at], eu, at);
        grid.insert(self.store.nodes[at], self.store.nodes[ev], at, ev);
    }

    /// Every live edge, in an order that does not depend on a hash.
    fn edges_in_order(&self) -> Vec<(usize, usize)> {
        let mut edges: Vec<(usize, usize)> = self.edge_set.iter().copied().collect();
        edges.sort_unstable();
        edges
    }

    /// Bridging: close visual gaps up to `bridge_radius`, so a sketchy joint — a stroke
    /// stopping a few px short of another — still encloses a region.
    ///
    /// Additive by design. Each dangling end gets a short connector *edge* to its nearest
    /// reachable geometry: an existing node, or a point on a nearby edge, splitting that
    /// edge at the projection, which lies exactly on the stroke. Existing vertices are
    /// never relocated, so unlike snapping a generous radius here cannot distort the
    /// filled shape — the worst artefact is a tiny connector spanning the visual gap,
    /// usually hidden under the stroke width.
    ///
    /// A dangling end is just a degree-1 node. That relies on boundaries being
    /// single-pass paths, which is why the ideal-segment functions above exist: the rough
    /// renderer's double-pass geometry would make every end degree-2 and nothing would
    /// ever bridge.
    fn bridge(&mut self, bridge_radius: f64) {
        let eps = self.eps;
        let loose_ends: Vec<usize> = {
            let mut ends: Vec<usize> = self
                .adjacency
                .keys()
                .copied()
                .filter(|&node| self.degree(node) == 1)
                .collect();
            // A HashMap hands its keys back in an arbitrary order, and bridging is
            // order-dependent — an earlier bridge can close a later end. Sorting makes the
            // same scene give the same fill every time.
            ends.sort_unstable();
            ends
        };
        if loose_ends.is_empty() {
            return;
        }

        // Spatial hash of live edges, kept up to date as bridging splits them. Cells are
        // at least `bridge_radius` wide, so any edge within that radius of a query point
        // lies in the point's 3×3 neighbourhood. Entries are never removed — edges killed
        // by `unlink` are filtered out on lookup against `edge_set`.
        let mut grid = EdgeGrid::new(bridge_radius.max(self.span / 128.0).max(1.0));
        for (u, v) in self.edges_in_order() {
            grid.insert(self.store.nodes[u], self.store.nodes[v], u, v);
        }

        for &loose in &loose_ends {
            // Skip ends an earlier bridge already closed.
            if self.degree(loose) != 1 {
                self.ends.push((loose, None));
                continue;
            }
            let p = self.store.nodes[loose];
            let neighbours: HashSet<usize> = self
                .adjacency
                .get(&loose)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect();

            // Nearest non-adjacent node within the bridge radius. Candidates closer than
            // the snap epsilon are skipped: they are effectively the same point, and
            // `add_edge` refuses such a degenerate edge anyway.
            let mut best_node: Option<usize> = None;
            let mut best_node_distance = f64::INFINITY;
            self.store.for_each_in_radius(p, bridge_radius, |n| {
                if n == loose || neighbours.contains(&n) {
                    return;
                }
                let distance = point_distance(p, self.store.nodes[n]);
                if distance >= eps && distance <= bridge_radius && distance < best_node_distance {
                    best_node_distance = distance;
                    best_node = Some(n);
                }
            });

            // Nearest edge, not incident to this end, whose interior the end projects onto.
            let mut best_edge: Option<(usize, usize)> = None;
            let mut best_edge_distance = f64::INFINITY;
            let mut best_edge_t = 0.0;
            let (loose_cx, loose_cy) = grid.cell_of(p);
            // One edge spans several cells, so it can show up in several of the nine.
            let mut seen_edges: HashSet<(usize, usize)> = HashSet::new();
            for dcx in -1..=1 {
                for dcy in -1..=1 {
                    let Some(bucket) = grid.cells.get(&(loose_cx + dcx, loose_cy + dcy)) else {
                        continue;
                    };
                    for &(eu, ev) in bucket {
                        let key = edge_key(eu, ev);
                        if !seen_edges.insert(key) {
                            continue;
                        }
                        if !self.edge_set.contains(&key) || eu == loose || ev == loose {
                            continue;
                        }
                        let (pu, pv) = (self.store.nodes[eu], self.store.nodes[ev]);
                        let t = project_param(pu, pv, p);
                        if t <= 0.0 || t >= 1.0 {
                            continue;
                        }
                        let distance = distance_to_segment(p.x, p.y, pu.x, pu.y, pv.x, pv.y);
                        if distance <= bridge_radius && distance < best_edge_distance {
                            best_edge_distance = distance;
                            best_edge = Some((eu, ev));
                            best_edge_t = t;
                        }
                    }
                }
            }

            let bridge_element = self.source_of(loose);
            let mut joined: Option<usize> = None;

            match best_edge {
                Some((eu, ev)) if best_edge_distance < best_node_distance => {
                    // Split the edge at the projection — a point that lies on the stroke —
                    // and connect the loose end to it.
                    let projection = self.store.get_or_create(point_at_param(
                        self.store.nodes[eu],
                        self.store.nodes[ev],
                        best_edge_t,
                    ));
                    if projection != eu && projection != ev {
                        self.split_edge(&mut grid, eu, ev, projection, &bridge_element);
                    }
                    // When the projection merged into an endpoint this is a plain node
                    // bridge.
                    self.add_edge(loose, projection, &bridge_element);
                    grid.insert(p, self.store.nodes[projection], loose, projection);
                    joined = Some(projection);
                }
                _ => {
                    if let Some(node) = best_node {
                        self.add_edge(loose, node, &bridge_element);
                        grid.insert(p, self.store.nodes[node], loose, node);
                        joined = Some(node);
                    }
                }
            }
            self.ends.push((loose, joined));
        }
    }

    /// Walk the half-edges into face rings.
    ///
    /// Connected components are those of the graph as it stands, bridges included — so a
    /// bridged island shares a component with whatever it bridged to and cannot become a
    /// hole.
    fn faces(&self) -> Vec<Face> {
        if self.edge_set.is_empty() {
            return Vec::new();
        }
        let store = &self.store;
        let adjacency = &self.adjacency;

        let mut component_of: HashMap<usize, usize> = HashMap::new();
        let mut component_count = 0usize;
        let mut starts: Vec<usize> = adjacency.keys().copied().collect();
        starts.sort_unstable();
        for start in starts {
            if component_of.contains_key(&start) {
                continue;
            }
            let mut queue = vec![start];
            component_of.insert(start, component_count);
            while let Some(node) = queue.pop() {
                for &neighbour in adjacency.get(&node).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let std::collections::hash_map::Entry::Vacant(slot) =
                        component_of.entry(neighbour)
                    {
                        slot.insert(component_count);
                        queue.push(neighbour);
                    }
                }
            }
            component_count += 1;
        }

        // Sort each node's outgoing half-edges by angle.
        let mut sorted_out: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut position_of: HashMap<usize, HashMap<usize, usize>> = HashMap::new();
        for (&node, neighbours) in adjacency {
            let mut unique: Vec<usize> = Vec::new();
            let mut seen = HashSet::new();
            for &n in neighbours {
                if seen.insert(n) {
                    unique.push(n);
                }
            }
            if unique.is_empty() {
                continue;
            }
            let from = store.nodes[node];
            unique.sort_by(|&p, &q| {
                let ap = (store.nodes[p].y - from.y).atan2(store.nodes[p].x - from.x);
                let aq = (store.nodes[q].y - from.y).atan2(store.nodes[q].x - from.x);
                ap.partial_cmp(&aq).unwrap_or(std::cmp::Ordering::Equal)
            });
            let positions = unique.iter().enumerate().map(|(i, &n)| (n, i)).collect();
            sorted_out.insert(node, unique);
            position_of.insert(node, positions);
        }

        // Walk half-edges into face rings.
        let mut visited: HashSet<(usize, usize)> = HashSet::new();
        let mut faces: Vec<Face> = Vec::new();
        let max_steps = self.edge_set.len() * 2 + 4;
        let mut nodes_in_order: Vec<usize> = adjacency.keys().copied().collect();
        nodes_in_order.sort_unstable();
        for node in nodes_in_order {
            let firsts = adjacency.get(&node).cloned().unwrap_or_default();
            for first in firsts {
                if visited.contains(&(node, first)) {
                    continue;
                }
                let mut ring: Vec<usize> = Vec::new();
                let mut from = node;
                let mut to = first;
                let mut steps = 0;
                while steps <= max_steps {
                    steps += 1;
                    visited.insert((from, to));
                    ring.push(from);
                    let outs = &sorted_out[&to];
                    let twin_position = position_of[&to][&from];
                    // The next edge of the face is the one immediately clockwise from the
                    // reverse (twin) direction.
                    let next_position = (twin_position + outs.len() - 1) % outs.len();
                    let next = outs[next_position];
                    from = to;
                    to = next;
                    if from == node && to == first {
                        break;
                    }
                }
                if ring.len() >= 3 {
                    let mut contributors = HashSet::new();
                    for k in 0..ring.len() {
                        let key = edge_key(ring[k], ring[(k + 1) % ring.len()]);
                        if let Some(owners) = self.edge_to_elements.get(&key) {
                            for id in owners {
                                contributors.insert(id.clone());
                            }
                        }
                    }
                    faces.push(Face {
                        ring: ring.iter().map(|&i| store.nodes[i]).collect(),
                        nodes: ring,
                        contributors,
                        component_id: component_of.get(&node).copied().unwrap_or(usize::MAX),
                    });
                }
            }
        }

        faces
    }
}

struct FaceSelection {
    face: Face,
    holes: Vec<Face>,
}

/// Pick the smallest bounded face containing the click, and the islands inside it.
///
/// The walk rule — "next is the neighbour immediately clockwise of the twin", in screen
/// coordinates with y pointing down — traces every **bounded** face with negative shoelace
/// area and every component's **outside contour** with positive area. That is a structural
/// invariant of the walk, and bounded-versus-unbounded is decided by that sign *alone*.
///
/// Not by comparing areas: the outermost outline's interior face and its outside contour
/// trace the same polygon with the same absolute area, so any size-based rule degenerates
/// into a coin flip decided by enumeration order — which is exactly how hole detection
/// ends up depending on the order elements happen to sit in the scene.
fn select_face_from_arrangement(
    faces: &[Face],
    point: Point,
    options: &BucketFillOptions,
) -> Option<FaceSelection> {
    if faces.is_empty() {
        return None;
    }
    // Negated: `polygon_signed_area` is CCW-positive, while the invariant above is stated
    // the other way round, with bounded faces negative.
    let areas: Vec<f64> = faces
        .iter()
        .map(|face| -polygon_signed_area(&face.ring, 0.0))
        .collect();

    let mut best: Option<usize> = None;
    let mut best_area = f64::INFINITY;
    for (i, face) in faces.iter().enumerate() {
        let area = areas[i];
        if area > 0.0 {
            continue;
        }
        let abs_area = area.abs();
        if abs_area < options.min_area {
            continue;
        }
        if !polygon_includes_point_non_zero(point, &face.ring) {
            continue;
        }
        if abs_area < best_area {
            best_area = abs_area;
            best = Some(i);
        }
    }

    let selected = best?;
    let selected_component = faces[selected].component_id;

    let candidates: Vec<usize> = (0..faces.len())
        .filter(|&i| {
            faces[i].component_id != selected_component
                // A component's outside contour shares the unbounded face's orientation.
                && areas[i] > 0.0
                && areas[i].abs() >= options.min_area
                // The clicked face never sits inside one of its own holes. Defensive: the
                // smallest-containing-face rule above already guarantees it.
                && !polygon_includes_point_non_zero(point, &faces[i].ring)
                // Components never intersect — a crossing would have merged them — so one
                // vertex settles containment.
                && polygon_includes_point_non_zero(faces[i].ring[0], &faces[selected].ring)
        })
        .collect();

    // Only outermost islands count: one nested inside another already sits in a hole.
    let holes: Vec<Face> = candidates
        .iter()
        .filter(|&&hole| {
            !candidates.iter().any(|&other| {
                other != hole
                    && polygon_includes_point_non_zero(faces[hole].ring[0], &faces[other].ring)
            })
        })
        .map(|&i| faces[i].clone())
        .collect();

    Some(FaceSelection {
        face: faces[selected].clone(),
        holes,
    })
}

// -----------------------------------------------------------------------------
// a wider gap, closed when nothing else closes the region
//
// A fresh design, 2026-12-29, beyond Excalidraw (its bucket bridges 6 units and has "no
// zoom-dependent tuning", `packages/element/src/bucketFill.ts@1118751f:92-99`). Nothing
// here runs for a region that lines alone close: see `compute_bucket_fill`.
// -----------------------------------------------------------------------------

/// How many joins one fill may rest on. Four is a shape drawn as four lines none of which
/// touches the next; a click that needs more is not inside a shape with gaps, it is among
/// loose marks.
const WIDE_JOIN_LIMIT: usize = 4;

/// The most of a region's outline that may be joins rather than lines.
///
/// Two short marks side by side are not a shape: closing both their ends would make a
/// region that is half invented. With this, what is filled is a shape somebody drew, with
/// gaps in it. A fifth is a square of 100 whose four sides each stop 20 short.
const WIDE_JOIN_SHARE: f64 = 0.2;

/// How many places one stroke end may be joined to: other ends, and other strokes.
const WIDE_JOINS_AN_END: usize = 4;

/// One join the wide pass may add: from a stroke end to a place on a stroke.
struct JoinCandidate {
    length: f64,
    from: usize,
    to: Point,
}

impl NodeStore {
    /// The node already within `eps` of `p`, if there is one. `get_or_create` without the
    /// create.
    fn find(&self, p: Point) -> Option<usize> {
        let cx = (p.x / self.cell_size).floor() as i64;
        let cy = (p.y / self.cell_size).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = self.cells.get(&(cx + dx, cy + dy)) {
                    for &idx in bucket {
                        if point_distance(self.nodes[idx], p) <= self.eps {
                            return Some(idx);
                        }
                    }
                }
            }
        }
        None
    }
}

/// The closest point of the segment `a`-`b` to `p`: the fraction along it, and how far.
fn closest_on_segment(p: Point, a: Point, b: Point) -> (f64, f64) {
    let t = project_param(a, b, p).clamp(0.0, 1.0);
    (t, point_distance(p, point_at_param(a, b, t)))
}

impl Arrangement {
    /// The stroke ends the gap pass left open.
    ///
    /// Not simply the nodes with one neighbour. A stroke sampled every unit or two has its
    /// own last-but-one point nearer its end than any other stroke is, so the gap pass
    /// ties the end back to its own line — a sliver of no area — and the end reads as
    /// closed when nothing was closed. Such an end is still open here.
    fn open_ends(&self) -> Vec<usize> {
        let mut open: Vec<usize> = self
            .ends
            .iter()
            .filter(|&&(end, joined)| match self.degree(end) {
                1 => true,
                2 => joined.is_some_and(|target| self.is_own_stroke_near(end, target)),
                _ => false,
            })
            .map(|&(end, _)| end)
            .collect();
        open.sort_unstable();
        open.dedup();
        open
    }

    /// How far it is from `end` to every node of its own stroke, along the stroke, up to
    /// `limit`. Never by a join of the wide pass, and never by the step from `end`
    /// straight to `skip`: the question asked of a bridge is how far round it is without
    /// the bridge.
    fn along_own_stroke(&self, end: usize, skip: Option<usize>, limit: f64) -> HashMap<usize, f64> {
        let own = self.source_of(end);
        let mut reached: HashMap<usize, f64> = HashMap::new();
        reached.insert(end, 0.0);
        let mut queue: Vec<usize> = vec![end];
        while let Some(node) = queue.pop() {
            let so_far = reached[&node];
            for &next in self
                .adjacency
                .get(&node)
                .map(|v| v.as_slice())
                .unwrap_or(&[])
            {
                if (node == end && Some(next) == skip) || (Some(node) == skip && next == end) {
                    continue;
                }
                let key = edge_key(node, next);
                if self.joins.contains_key(&key)
                    || !self
                        .edge_to_elements
                        .get(&key)
                        .is_some_and(|owners| owners.contains(&own))
                {
                    continue;
                }
                let length =
                    so_far + point_distance(self.store.nodes[node], self.store.nodes[next]);
                if length > limit {
                    continue;
                }
                if reached.get(&next).is_none_or(|&known| length < known) {
                    reached.insert(next, length);
                    queue.push(next);
                }
            }
        }
        reached
    }

    /// Whether `target` is `end`'s own stroke a few steps back: true when the way there
    /// along the stroke is under three times the straight distance.
    fn is_own_stroke_near(&self, end: usize, target: usize) -> bool {
        let straight = point_distance(self.store.nodes[end], self.store.nodes[target]);
        self.along_own_stroke(end, Some(target), straight * 3.0)
            .contains_key(&target)
    }

    /// Whether a join from `p` to `q` would run through a line on its way.
    ///
    /// A join may only span paper. One that crosses a stroke would tie an end to something
    /// behind a wall, and the arrangement would no longer be planar. Touching at either
    /// end is what a join does and is not a crossing.
    fn join_is_blocked(&self, grid: &EdgeGrid, p: Point, q: Point) -> bool {
        let mut blocked = false;
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for_each_cell_along_segment(p, q, self.eps, grid.cell_size, |cx, cy| {
            if blocked {
                return;
            }
            let Some(bucket) = grid.cells.get(&(cx, cy)) else {
                return;
            };
            for &(eu, ev) in bucket {
                let key = edge_key(eu, ev);
                if !seen.insert(key) || !self.edge_set.contains(&key) {
                    continue;
                }
                let Some(hit) = segment_intersection_point(
                    (p, q),
                    (self.store.nodes[eu], self.store.nodes[ev]),
                    1e-9,
                ) else {
                    continue;
                };
                if point_distance(hit, p) > self.eps && point_distance(hit, q) > self.eps {
                    blocked = true;
                    return;
                }
            }
        });
        blocked
    }

    /// The wide pass: join every stroke end still open to what lies within `reach` of it.
    ///
    /// To another open end, and to the nearest point of each of the nearest strokes. Every
    /// join is recorded with its length and none is a wall yet: `find_pocket` decides
    /// which of them, if any, the region under the click needs, and drops the rest. So a
    /// join made here costs nothing by being made.
    ///
    /// Shortest first, and a join that would cross a line or an earlier join is not made.
    /// Returns how many were.
    fn join_wide(&mut self, reach: f64) -> usize {
        let ends = self.open_ends();
        if ends.is_empty() {
            return 0;
        }
        let eps = self.eps;
        // The open ends by cells `reach` wide, so that the ends near an end are in the
        // nine cells round it. The node store's own cells are `eps` wide: asking it for
        // everything within `reach` walks thousands of empty ones.
        let end_cell = |p: Point| ((p.x / reach).floor() as i64, (p.y / reach).floor() as i64);
        let mut ends_by_cell: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for &end in &ends {
            ends_by_cell
                .entry(end_cell(self.store.nodes[end]))
                .or_default()
                .push(end);
        }

        let mut grid = EdgeGrid::new((reach / 2.0).max(self.span / 128.0).max(1.0));
        for (u, v) in self.edges_in_order() {
            grid.insert(self.store.nodes[u], self.store.nodes[v], u, v);
        }
        let cells_out = (reach / grid.cell_size).ceil() as i64;

        let mut candidates: Vec<JoinCandidate> = Vec::new();
        for &end in &ends {
            let p = self.store.nodes[end];
            let own = self.along_own_stroke(end, None, reach * 3.0);
            // A place on the end's own stroke is worth joining only when the way there
            // along the stroke is long against the join: a hook, a loop. Otherwise it is
            // the stroke itself, and the join a sliver.
            let is_own_sliver = |node: usize, straight: f64| {
                own.get(&node).is_some_and(|&along| along < straight * 3.0)
            };

            // Other open ends.
            let mut to_ends: Vec<(f64, usize)> = Vec::new();
            let (ecx, ecy) = end_cell(p);
            for dcx in -1..=1 {
                for dcy in -1..=1 {
                    let Some(bucket) = ends_by_cell.get(&(ecx + dcx, ecy + dcy)) else {
                        continue;
                    };
                    for &other in bucket {
                        if other <= end {
                            continue;
                        }
                        let length = point_distance(p, self.store.nodes[other]);
                        if length >= eps && length <= reach && !is_own_sliver(other, length) {
                            to_ends.push((length, other));
                        }
                    }
                }
            }
            to_ends.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.1.cmp(&b.1))
            });
            for &(length, other) in to_ends.iter().take(WIDE_JOINS_AN_END) {
                candidates.push(JoinCandidate {
                    length,
                    from: end,
                    to: self.store.nodes[other],
                });
            }

            // The nearest point of each stroke near by.
            let mut by_stroke: HashMap<&str, (f64, Point)> = HashMap::new();
            let (cx, cy) = grid.cell_of(p);
            let mut seen: HashSet<(usize, usize)> = HashSet::new();
            for dcx in -cells_out..=cells_out {
                for dcy in -cells_out..=cells_out {
                    let Some(bucket) = grid.cells.get(&(cx + dcx, cy + dcy)) else {
                        continue;
                    };
                    for &(eu, ev) in bucket {
                        let key = edge_key(eu, ev);
                        if !seen.insert(key)
                            || !self.edge_set.contains(&key)
                            || eu == end
                            || ev == end
                        {
                            continue;
                        }
                        let (pu, pv) = (self.store.nodes[eu], self.store.nodes[ev]);
                        let (t, length) = closest_on_segment(p, pu, pv);
                        if length < eps || length > reach {
                            continue;
                        }
                        if is_own_sliver(eu, length) || is_own_sliver(ev, length) {
                            continue;
                        }
                        let Some(stroke) = self
                            .edge_to_elements
                            .get(&key)
                            .and_then(|owners| owners.iter().min())
                        else {
                            continue;
                        };
                        let at = point_at_param(pu, pv, t);
                        let better = by_stroke
                            .get(stroke.as_str())
                            .is_none_or(|&(known, _)| length < known);
                        if better {
                            by_stroke.insert(stroke.as_str(), (length, at));
                        }
                    }
                }
            }
            let mut to_strokes: Vec<(f64, &str, Point)> = by_stroke
                .into_iter()
                .map(|(stroke, (length, at))| (length, stroke, at))
                .collect();
            to_strokes.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.1.cmp(b.1))
            });
            for &(length, _, at) in to_strokes.iter().take(WIDE_JOINS_AN_END) {
                candidates.push(JoinCandidate {
                    length,
                    from: end,
                    to: at,
                });
            }
        }

        candidates.sort_by(|a, b| {
            a.length
                .partial_cmp(&b.length)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.from.cmp(&b.from))
                .then_with(|| {
                    a.to.x
                        .partial_cmp(&b.to.x)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| {
                    a.to.y
                        .partial_cmp(&b.to.y)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

        let mut made = 0;
        for candidate in &candidates {
            if self.make_join(&mut grid, candidate) {
                made += 1;
            }
        }
        made
    }

    /// Add one join of the wide pass, splitting the stroke it lands on when it lands
    /// between two of its points. `false` when it would cross a line, or is already there.
    fn make_join(&mut self, grid: &mut EdgeGrid, candidate: &JoinCandidate) -> bool {
        let from = candidate.from;
        let p = self.store.nodes[from];
        if self.join_is_blocked(grid, p, candidate.to) {
            return false;
        }
        let by = self.source_of(from);
        let target = match self.store.find(candidate.to) {
            Some(node) => node,
            None => {
                // Between two points of a stroke: find the live edge it lies on. An
                // earlier join may have split the edge it was measured on, so it is
                // looked for again by place.
                let (cx, cy) = grid.cell_of(candidate.to);
                let mut host: Option<(usize, usize)> = None;
                let mut host_distance = 1e-6;
                for dcx in -1..=1 {
                    for dcy in -1..=1 {
                        let Some(bucket) = grid.cells.get(&(cx + dcx, cy + dcy)) else {
                            continue;
                        };
                        for &(eu, ev) in bucket {
                            if !self.edge_set.contains(&edge_key(eu, ev)) {
                                continue;
                            }
                            let (pu, pv) = (self.store.nodes[eu], self.store.nodes[ev]);
                            let distance = distance_to_segment(
                                candidate.to.x,
                                candidate.to.y,
                                pu.x,
                                pu.y,
                                pv.x,
                                pv.y,
                            );
                            if distance < host_distance {
                                host_distance = distance;
                                host = Some((eu, ev));
                            }
                        }
                    }
                }
                let Some((eu, ev)) = host else {
                    return false;
                };
                let node = self.store.get_or_create(candidate.to);
                if node != eu && node != ev {
                    self.split_edge(grid, eu, ev, node, &by);
                }
                node
            }
        };
        if target == from || self.edge_set.contains(&edge_key(from, target)) {
            return false;
        }
        if !self.add_edge(from, target, &by) {
            return false;
        }
        grid.insert(p, self.store.nodes[target], from, target);
        self.joins.insert(
            edge_key(from, target),
            point_distance(p, self.store.nodes[target]),
        );
        true
    }

    /// Drop every join of the wide pass that is not in `keep`.
    fn keep_joins(&mut self, keep: &HashSet<(usize, usize)>) {
        let mut all: Vec<(usize, usize)> = self.joins.keys().copied().collect();
        all.sort_unstable();
        for key in all {
            if !keep.contains(&key) {
                self.unlink(key.0, key.1);
                self.joins.remove(&key);
            }
        }
    }
}

/// What counts as the open outside of an arrangement: the edge of the box it was
/// collected in, and the outline of the scene the click is in.
///
/// A region whose ring reaches either is not closed by lines. It may still be a region to
/// fill (the paper under a line of ground, held by the line and the scene's own bottom
/// edge), but it is where colour would escape to from a shape with a gap in it.
#[derive(Clone, Copy)]
struct Outside<'a> {
    /// The box the segments were collected in, when what lies past it was left out.
    frontier: Option<WorldBounds>,
    /// How far inside the box a ring must stay to be trusted: the longest join or bridge
    /// that something just past the box could have changed.
    margin: f64,
    /// The scene's frame.
    outline: Option<&'a str>,
}

impl Outside<'_> {
    fn clear_of_frontier(&self, ring: &[Point]) -> bool {
        let Some(box_) = self.frontier else {
            return true;
        };
        ring.iter().all(|p| {
            p.x > box_.min_x + self.margin
                && p.y > box_.min_y + self.margin
                && p.x < box_.max_x - self.margin
                && p.y < box_.max_y - self.margin
        })
    }

    fn runs_along_outline(&self, arrangement: &Arrangement, face: &Face) -> bool {
        let Some(outline) = self.outline else {
            return false;
        };
        (0..face.nodes.len()).any(|k| {
            let key = edge_key(face.nodes[k], face.nodes[(k + 1) % face.nodes.len()]);
            arrangement
                .edge_to_elements
                .get(&key)
                .is_some_and(|owners| owners.contains(outline))
        })
    }

    fn reaches(&self, arrangement: &Arrangement, face: &Face) -> bool {
        !self.clear_of_frontier(&face.ring) || self.runs_along_outline(arrangement, face)
    }
}

/// The least total length of joins that part `source` from `sink`, and which side of
/// them each node is on. `None` when no set of joins parts them.
///
/// Edmonds–Karp on a graph of a few dozen nodes. `edges` are two-way, each with the length
/// of its join as its capacity.
fn least_cut(
    nodes: usize,
    source: usize,
    sink: usize,
    edges: &[(usize, usize, f64)],
) -> Option<Vec<bool>> {
    // One arc each way a join, each the other's reverse.
    let mut to: Vec<usize> = Vec::with_capacity(edges.len() * 2);
    let mut room: Vec<f64> = Vec::with_capacity(edges.len() * 2);
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for &(a, b, capacity) in edges {
        out[a].push(to.len());
        to.push(b);
        room.push(capacity);
        out[b].push(to.len());
        to.push(a);
        room.push(capacity);
    }
    let reach = |room: &[f64]| -> Vec<Option<usize>> {
        // Breadth first from the source over arcs with room left: for each node, the arc
        // it was reached by.
        let mut by: Vec<Option<usize>> = vec![None; nodes];
        let mut seen = vec![false; nodes];
        seen[source] = true;
        let mut queue = std::collections::VecDeque::from([source]);
        while let Some(node) = queue.pop_front() {
            for &arc in &out[node] {
                let next = to[arc];
                if !seen[next] && room[arc] > 1e-9 {
                    seen[next] = true;
                    by[next] = Some(arc);
                    queue.push_back(next);
                }
            }
        }
        by
    };
    // A pocket has a few ways out. A click with dozens is among loose marks, and is not
    // worth the search.
    for _ in 0..64 {
        let by = reach(&room);
        let Some(mut arc) = by[sink] else {
            let mut side = vec![false; nodes];
            side[source] = true;
            for (node, reached) in by.iter().enumerate() {
                if reached.is_some() {
                    side[node] = true;
                }
            }
            return Some(side);
        };
        // The narrowest arc of the path, then take that much along it.
        let mut path: Vec<usize> = Vec::new();
        let mut narrowest = f64::INFINITY;
        loop {
            path.push(arc);
            narrowest = narrowest.min(room[arc]);
            let from = to[arc ^ 1];
            if from == source {
                break;
            }
            arc = by[from]?;
        }
        for arc in path {
            room[arc] -= narrowest;
            room[arc ^ 1] += narrowest;
        }
    }
    None
}

/// What the wide pass found under the click.
enum Pocket {
    /// Nothing a few joins would close: bare paper, or a region that is what it is.
    None,
    /// A shape whose gap is too wide to close for her, and narrow enough to say so.
    Leaks,
    /// A shape closed by joins no longer than the wide gap: the region, and its longest
    /// join.
    Closed(FaceSelection, f64),
}

/// Look for the shape with gaps the click is inside.
///
/// The question is whether a few short joins between stroke ends would part the click
/// from the outside. Every join the wide pass can make is made, the faces are walked once,
/// and the joins become the only doors between faces: a line is a wall, a join is a door
/// that can be shut at the cost of its length. The cheapest set of doors that shuts the
/// click in is the answer (`least_cut`), and every other join is dropped again. So one gap
/// in an outline is closed by one join, and a hatch line that stops short of a wall inside
/// the shape is not made into one: shutting it would cost more and part nothing.
///
/// ponytail: the cheapest set is by length, so where a short mark stands in a gap the
/// outline may go round by the mark; and a click between two long marks whose ends are
/// within the wide gap of each other is "a shape with two gaps". The notice says a gap was
/// closed and to undo; the upper bounds are `WIDE_JOIN_LIMIT` and `WIDE_JOIN_SHARE`.
fn find_pocket(
    arrangement: &Arrangement,
    point: Point,
    outside: Outside,
    options: &BucketFillOptions,
) -> Pocket {
    let close = options.wide_gap;
    if close <= options.gap_tolerance {
        return Pocket::None;
    }
    if let Some((selection, widest)) = pocket_within(arrangement, point, outside, options, close) {
        return Pocket::Closed(selection, widest);
    }
    // Twice the gap that is closed: far enough to tell her about a gap she can see, and
    // no further, or every click on paper would be "open".
    match pocket_within(arrangement, point, outside, options, close * 2.0) {
        Some(_) => Pocket::Leaks,
        None => Pocket::None,
    }
}

/// The region a few joins no longer than `reach` close round the click, and the longest of
/// those joins. The search `find_pocket` describes.
fn pocket_within(
    arrangement: &Arrangement,
    point: Point,
    outside: Outside,
    options: &BucketFillOptions,
    reach: f64,
) -> Option<(FaceSelection, f64)> {
    let mut wide = arrangement.clone();
    if wide.join_wide(reach) == 0 {
        return None;
    }
    let faces = wide.faces();
    // Negated, as in `select_face_from_arrangement`: bounded faces are negative.
    let areas: Vec<f64> = faces
        .iter()
        .map(|face| -polygon_signed_area(&face.ring, 0.0))
        .collect();
    let bounds: Vec<WorldBounds> = faces.iter().map(|face| ring_box(&face.ring)).collect();
    let holds = |i: usize, p: Point| -> bool {
        p.x >= bounds[i].min_x
            && p.x <= bounds[i].max_x
            && p.y >= bounds[i].min_y
            && p.y <= bounds[i].max_y
            && polygon_includes_point_non_zero(p, &faces[i].ring)
    };
    // The smallest bounded face of some other component that holds `p`.
    let smallest_round = |p: Point, component: Option<usize>, least: f64| -> Option<usize> {
        let mut best: Option<usize> = None;
        for i in 0..faces.len() {
            if areas[i] > 0.0
                || areas[i].abs() < least
                || Some(faces[i].component_id) == component
                || !holds(i, p)
            {
                continue;
            }
            if best.is_none_or(|b| areas[i].abs() < areas[b].abs()) {
                best = Some(i);
            }
        }
        best
    };

    let source = smallest_round(point, None, options.min_area)?;
    if outside.reaches(&wide, &faces[source]) {
        return None;
    }

    // Which ring each half-edge is walked by.
    let mut ring_of: HashMap<(usize, usize), usize> = HashMap::new();
    for (index, face) in faces.iter().enumerate() {
        for k in 0..face.nodes.len() {
            ring_of.insert(
                (face.nodes[k], face.nodes[(k + 1) % face.nodes.len()]),
                index,
            );
        }
    }
    // A ring as a place a door leads to. A bounded face is itself, unless it reaches the
    // outside. The outer contour of a group of strokes is the face that group lies in.
    const OUT: usize = usize::MAX;
    let mut place_of: HashMap<usize, usize> = HashMap::new();
    let mut place = |ring: usize| -> usize {
        if let Some(&known) = place_of.get(&ring) {
            return known;
        }
        let face = if areas[ring] <= 0.0 {
            Some(ring)
        } else {
            smallest_round(
                faces[ring].ring[0],
                Some(faces[ring].component_id),
                f64::MIN_POSITIVE,
            )
        };
        let found = match face {
            Some(face) if !outside.reaches(&wide, &faces[face]) => face,
            _ => OUT,
        };
        place_of.insert(ring, found);
        found
    };

    let mut joins: Vec<((usize, usize), f64)> = wide.joins.iter().map(|(&k, &l)| (k, l)).collect();
    joins.sort_by_key(|&(key, _)| key);
    // The doors: each join, between the two places it has on its sides.
    let mut index_of: HashMap<usize, usize> = HashMap::new();
    let number = |place: usize, index_of: &mut HashMap<usize, usize>| -> usize {
        let next = index_of.len();
        *index_of.entry(place).or_insert(next)
    };
    let source_index = number(source, &mut index_of);
    let sink_index = number(OUT, &mut index_of);
    let mut doors: Vec<(usize, usize, f64, (usize, usize))> = Vec::new();
    for &((u, v), length) in &joins {
        let (Some(&one), Some(&other)) = (ring_of.get(&(u, v)), ring_of.get(&(v, u))) else {
            continue;
        };
        let (a, b) = (place(one), place(other));
        if a == b {
            continue;
        }
        let a = number(a, &mut index_of);
        let b = number(b, &mut index_of);
        doors.push((a, b, length, (u, v)));
    }
    if doors.is_empty() {
        return None;
    }

    // The joins to shut.
    let edges: Vec<(usize, usize, f64)> = doors
        .iter()
        .map(|&(a, b, length, _)| (a, b, length))
        .collect();
    let side = least_cut(index_of.len(), source_index, sink_index, &edges)?;
    let cut: Vec<((usize, usize), f64)> = doors
        .iter()
        .filter(|&&(a, b, _, _)| side[a] != side[b])
        .map(|&(_, _, length, key)| (key, length))
        .collect();
    if cut.is_empty() || cut.len() > WIDE_JOIN_LIMIT {
        return None;
    }

    // The region they leave under the click, when it is a shape: closed, and mostly drawn.
    wide.keep_joins(&cut.iter().map(|&(key, _)| key).collect());
    let faces = wide.faces();
    let selection = select_face_from_arrangement(&faces, point, options)?;
    // What the cut parts from the outside cannot reach it. Not one of 20,000 random boards
    // came back here (2026-12-30), so it is said and not asked.
    debug_assert!(!outside.reaches(&wide, &selection.face));
    let ring = &selection.face.ring;
    let around: f64 = (0..ring.len())
        .map(|k| point_distance(ring[k], ring[(k + 1) % ring.len()]))
        .sum();
    let joined: f64 = cut.iter().map(|&(_, length)| length).sum();
    let widest = cut.iter().map(|&(_, length)| length).fold(0.0, f64::max);
    (joined <= around * WIDE_JOIN_SHARE).then_some((selection, widest))
}

fn ring_box(ring: &[Point]) -> WorldBounds {
    ring.iter().fold(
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
    )
}

// -----------------------------------------------------------------------------
// simplification
// -----------------------------------------------------------------------------

fn dedupe_consecutive(pts: &[Point], eps: f64) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for &p in pts {
        if out
            .last()
            .map(|&last| point_distance(last, p) >= eps)
            .unwrap_or(true)
        {
            out.push(p);
        }
    }
    while out.len() > 1 && point_distance(out[0], out[out.len() - 1]) < eps {
        out.pop();
    }
    out
}

fn remove_collinear(pts: &[Point], tolerance: f64) -> Vec<Point> {
    if pts.len() <= 3 {
        return pts.to_vec();
    }
    let mut out: Vec<Point> = Vec::new();
    for i in 0..pts.len() {
        let prev = *out.last().unwrap_or(&pts[pts.len() - 1]);
        let next = pts[(i + 1) % pts.len()];
        if perpendicular_distance(pts[i], prev, next) >= tolerance {
            out.push(pts[i]);
        }
    }
    if out.len() >= 3 {
        out
    } else {
        pts.to_vec()
    }
}

/// Simplify an open ring under a point budget.
///
/// `None` when it collapses below a triangle, or cannot be made to fit.
fn simplify_ring(ring: &[Point], options: &BucketFillOptions, budget: usize) -> Option<Vec<Point>> {
    let pts = dedupe_consecutive(ring, options.snap_epsilon);
    if pts.len() < 3 {
        return None;
    }

    // Ramer–Douglas–Peucker at the same default tolerance the freedraw renderer uses,
    // escalating until it fits the cap.
    let mut tolerance = 0.75;
    let mut simplified = simplify_path(&pts, tolerance);
    while simplified.len() > budget && tolerance < 1e6 {
        tolerance *= 2.0;
        simplified = simplify_path(&pts, tolerance);
    }
    if simplified.len() > budget {
        return None;
    }

    let simplified = remove_collinear(&simplified, 0.05);
    if simplified.len() >= 3 {
        Some(simplified)
    } else {
        None
    }
}

/// Splice a hole into the ring as a zero-width keyhole.
///
/// Walk the ring to the attachment vertex, bridge across to the hole, go round it, and
/// bridge back along the same line. The doubled bridge cancels under the even-odd rule the
/// renderer fills with, so the hole's interior stays unpainted while the result is still a
/// single closed polygon — which is what lets a fill with holes be one ordinary element.
pub(crate) fn splice_hole_into_ring(ring: &[Point], hole: &[Point]) -> Vec<Point> {
    // Opposite winding. Even-odd does not care, but this keeps the path correct under the
    // non-zero rule too, which is what an SVG export may well use.
    let oriented: Vec<Point> =
        if polygon_signed_area(hole, 0.0).signum() == polygon_signed_area(ring, 0.0).signum() {
            hole.iter().rev().copied().collect()
        } else {
            hole.to_vec()
        };

    // The shortest bridge, so the invisible channel never spans the region.
    let mut best_ring_index = 0;
    let mut best_hole_index = 0;
    let mut best_distance = f64::INFINITY;
    for (i, &r) in ring.iter().enumerate() {
        for (j, &h) in oriented.iter().enumerate() {
            let distance = point_distance(r, h);
            if distance < best_distance {
                best_distance = distance;
                best_ring_index = i;
                best_hole_index = j;
            }
        }
    }

    let mut out: Vec<Point> = ring[..=best_ring_index].to_vec();
    // The full hole loop, ending back on its attachment vertex.
    for k in 0..=oriented.len() {
        out.push(oriented[(best_hole_index + k) % oriented.len()]);
    }
    out.push(ring[best_ring_index]);
    out.extend_from_slice(&ring[best_ring_index + 1..]);
    out
}

/// Simplify the face ring and its holes, splice the holes in, and close the result.
///
/// Each ring is simplified *independently*, so the keyhole bridges stay exactly
/// zero-width. Holes that cannot fit the remaining budget are dropped — the island then
/// simply gets painted over, which is the behaviour from before holes were supported and
/// is better than refusing to fill at all.
fn finalize_polygon(
    outer_ring: &[Point],
    hole_rings: &[Vec<Point>],
    options: &BucketFillOptions,
) -> Option<(Vec<Point>, Vec<usize>)> {
    let mut ring = simplify_ring(outer_ring, options, options.max_generated_points)?;

    // Largest first, so a tight budget drops the least visible islands.
    let mut by_area: Vec<(usize, &Vec<Point>)> = hole_rings.iter().enumerate().collect();
    by_area.sort_by(|a, b| {
        polygon_area(b.1)
            .partial_cmp(&polygon_area(a.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut spliced = Vec::new();
    for (index, hole_ring) in by_area {
        // A spliced hole costs its own points plus the two bridge duplicates.
        let budget = options.max_generated_points.saturating_sub(ring.len() + 2);
        if budget < 3 {
            break;
        }
        let Some(hole) = simplify_ring(hole_ring, options, budget) else {
            continue;
        };
        ring = splice_hole_into_ring(&ring, &hole);
        spliced.push(index);
    }

    // Close the polygon exactly once.
    let first = ring[0];
    ring.push(first);
    Some((ring, spliced))
}

// -----------------------------------------------------------------------------
// what is near the click
// -----------------------------------------------------------------------------

/// An opaque element's outline, built the first time a segment is clipped against it.
struct CovererShape {
    ring: Vec<Point>,
    segments: Vec<(Point, Point)>,
    bounds: WorldBounds,
}

impl CovererShape {
    fn of(element: &DrawElement) -> Self {
        let ring = element_ring(element);
        Self {
            bounds: ring_box(&ring),
            segments: element_segments(element),
            ring,
        }
    }

    fn holds(&self, p: Point) -> bool {
        self.ring.len() >= 3 && polygon_includes_point(p, &self.ring)
    }

    fn distance_to(&self, p: Point) -> f64 {
        self.segments
            .iter()
            .map(|(a, b)| distance_to_segment(p.x, p.y, a.x, a.y, b.x, b.y))
            .fold(f64::INFINITY, f64::min)
    }
}

/// Whether segments are taken an element at a time or one at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Take {
    /// Every segment of every element whose box meets the search box: Excalidraw's rule
    /// (`packages/element/src/bucketFill.ts@1118751f:1493-1505`).
    WholeElements,
    /// Only the segments that themselves meet the search box. A stroke that passes the
    /// box by one corner then costs that corner, not its whole length.
    NearSegments,
}

/// What a click needs to know about every element, read once: its box, whether its line can
/// hold paint in, whether its colour hides what is under it.
///
/// The box is of the element **as it stands, turned** (`element_outline_bounds`), as
/// Excalidraw's is (`getElementBounds`, at each of its uses in
/// `packages/element/src/bucketFill.ts@1118751f`). `element_bounds` is the box before the
/// turn: a long line turned upright was left out of a search it ran right through, and the
/// paint went across it.
struct Board<'a> {
    elements: &'a [&'a DrawElement],
    options: &'a BucketFillOptions,
    bounds: Vec<WorldBounds>,
    eligible: Vec<bool>,
    covers: Vec<bool>,
    shapes: std::cell::RefCell<HashMap<usize, std::rc::Rc<CovererShape>>>,
}

impl<'a> Board<'a> {
    fn new(elements: &'a [&'a DrawElement], options: &'a BucketFillOptions) -> Self {
        Self {
            elements,
            options,
            bounds: elements.iter().map(|e| element_outline_bounds(e)).collect(),
            eligible: elements.iter().map(|e| is_eligible_boundary(e)).collect(),
            covers: elements.iter().map(|e| renders_opaque_fill(e)).collect(),
            shapes: std::cell::RefCell::new(HashMap::new()),
        }
    }

    fn shape(&self, index: usize) -> std::rc::Rc<CovererShape> {
        self.shapes
            .borrow_mut()
            .entry(index)
            .or_insert_with(|| std::rc::Rc::new(CovererShape::of(self.elements[index])))
            .clone()
    }

    /// How many elements could bound a region at all, and how many of those `bounds` meets.
    fn eligible_in(&self, bounds: WorldBounds) -> (usize, usize) {
        let total = self.eligible.iter().filter(|&&e| e).count();
        let in_range = (0..self.elements.len())
            .filter(|&i| self.eligible[i] && bounds_intersect(bounds, self.bounds[i]))
            .count();
        (total, in_range)
    }

    /// Steps 2 and 3: the boundary segments inside `bounds`, tagged with their source and
    /// clipped to their visible parts — what is hidden behind opaque paint is not a
    /// boundary, because only what a person can see should stop a fill. `None` means the
    /// segment cap was hit.
    ///
    /// `primary` is the element the click is inside. Its outline is taken first and
    /// whatever it looks like: a frame with no line is still where its scene ends.
    fn collect(
        &self,
        bounds: WorldBounds,
        primary: Option<usize>,
        take: Take,
    ) -> Option<Vec<SourceSegment>> {
        let cap = self.options.max_boundary_segments;
        let in_range = |i: usize| bounds_intersect(bounds, self.bounds[i]);
        // The opaque elements that hide outlines under them — existing fills included: an
        // outline buried under one is invisible, so it must not stop a new fill either.
        // In scene order, so "above this element" is everything after a point in the list.
        let coverers: Vec<usize> = (0..self.elements.len())
            .filter(|&i| self.covers[i] && in_range(i))
            .collect();

        let mut raw: Vec<SourceSegment> = Vec::new();
        if let Some(primary) = primary {
            self.collect_element(primary, &coverers, bounds, take, &mut raw);
        }
        for index in 0..self.elements.len() {
            if raw.len() > cap {
                break;
            }
            if Some(index) == primary || !self.eligible[index] || !in_range(index) {
                continue;
            }
            self.collect_element(index, &coverers, bounds, take, &mut raw);
        }
        (raw.len() <= cap).then_some(raw)
    }

    fn collect_element(
        &self,
        index: usize,
        coverers: &[usize],
        bounds: WorldBounds,
        take: Take,
        raw: &mut Vec<SourceSegment>,
    ) {
        let element = self.elements[index];
        let options = self.options;
        let above: Vec<std::rc::Rc<CovererShape>> = coverers
            [coverers.partition_point(|&c| c <= index)..]
            .iter()
            .map(|&c| self.shape(c))
            .collect();
        // Half this element's stroke still renders when its centreline lies on a
        // coverer's edge, so that band is never hidden.
        let clip_margin = options
            .snap_epsilon
            .max(element.stroke_width / 2.0)
            .max(BUCKET_FILL_COVER_MARGIN);

        let mut segments = element_segments(element);
        // A freedraw or a non-polygon line renders closed once its ends are within
        // `LINE_CONFIRM_THRESHOLD`, but its segment chain leaves that closure gap open —
        // so close it explicitly. Deliberately the renderer's own rule and not
        // `gap_tolerance`: whether an element paints its background has to match whether
        // a fill treats it as closed.
        if matches!(
            element.kind,
            DrawElementType::Freedraw | DrawElementType::Line
        ) && is_path_a_loop(element_points(element))
            && !segments.is_empty()
        {
            let first = segments[0].0;
            let last = segments[segments.len() - 1].1;
            if point_distance(first, last) >= options.snap_epsilon {
                segments.push((last, first));
            }
        }

        for (a, b) in segments {
            // Enforce the budget *while* collecting: without this a huge scene does all
            // the expensive visibility clipping before the cap is ever consulted.
            if raw.len() > options.max_boundary_segments {
                return;
            }
            // Sub-epsilon segments stay — the arrangement collapses them through node
            // merging without breaking the chain. Only true zero-length ones are noise.
            if point_distance(a, b) == 0.0 {
                continue;
            }
            if take == Take::NearSegments
                && !bounds_intersect(
                    bounds,
                    WorldBounds {
                        min_x: a.x.min(b.x),
                        min_y: a.y.min(b.y),
                        max_x: a.x.max(b.x),
                        max_y: a.y.max(b.y),
                    },
                )
            {
                continue;
            }
            if above.is_empty() {
                raw.push(SourceSegment {
                    a,
                    b,
                    element_id: element.id.clone(),
                });
                continue;
            }
            for (ca, cb) in clip_segment_to_visible(a, b, &above, options.snap_epsilon, clip_margin)
            {
                raw.push(SourceSegment {
                    a: ca,
                    b: cb,
                    element_id: element.id.clone(),
                });
            }
        }
    }
}

// -----------------------------------------------------------------------------
// public API
// -----------------------------------------------------------------------------

fn find_owner<'a>(point: Point, elements: &'a [&'a DrawElement]) -> Option<usize> {
    for (index, element) in elements.iter().enumerate().rev() {
        // Fill-compatible paint is deliberately never an *owner*, unlike its boundary and
        // coverer roles: re-clicking a filled region should either restyle that paint or
        // re-derive the region from the actual strokes, not from the previous fill's ring
        // — and a keyhole ring makes a degenerate owner outline.
        //
        // An element that renders no pixels cannot own either, or a click on what looks
        // like empty canvas would conjure a fill out of an invisible shape.
        if !renders_any_mark(element) || is_bucket_fill_compatible(element) {
            continue;
        }
        if !is_closed_owner_candidate(element) {
            continue;
        }
        if is_point_in_element(point, element) {
            return Some(index);
        }
    }
    None
}

fn box_round(point: Point, radius: f64) -> WorldBounds {
    WorldBounds {
        min_x: point.x - radius,
        min_y: point.y - radius,
        max_x: point.x + radius,
        max_y: point.y + radius,
    }
}

/// What a search of the paper round the click came back with.
struct Searched {
    /// The region under the click, when one was found that is final.
    selection: Option<FaceSelection>,
    /// The last arrangement built under the cap, and the box it was collected in when
    /// things past that box were left out of it.
    last: Option<(Arrangement, Option<WorldBounds>)>,
    /// Whether the search stopped because there was too much to count.
    capped: bool,
}

/// Excalidraw's search for a click that no shape owns: an expanding box round the click,
/// every element whose box meets it taken whole
/// (`packages/element/src/bucketFill.ts@1118751f:1625-1697`).
///
/// A face is final once its ring stays clear of the box frontier — anything that could
/// still subdivide it would intersect the box and is already included, whereas a ring
/// touching the frontier may be missing boundaries further out.
fn search_whole_elements(board: &Board, point: Point) -> Searched {
    let options = board.options;
    let mut searched = Searched {
        selection: None,
        last: None,
        capped: false,
    };
    let mut radius = options.fallback_search_radius;
    for attempt in 0..4 {
        let box_ = box_round(point, radius);
        let (total_eligible, in_range) = board.eligible_in(box_);
        // Once every eligible element is in range, whatever this box yields is final: a
        // bigger box would rebuild the identical arrangement, and the frontier check
        // below only exists to approximate exactly this condition.
        let is_final_attempt = attempt == 3 || in_range == total_eligible;
        radius *= 2.0;
        if in_range == 0 {
            // Empty at this radius, but the region may still lie further out — a distant
            // enclosure whose strokes are all beyond the first box.
            continue;
        }
        let built = board
            .collect(box_, None, Take::WholeElements)
            .and_then(|raw| Arrangement::build(&raw, options));
        let Some(arrangement) = built else {
            searched.capped = true;
            return searched;
        };
        let faces = arrangement.faces();
        let selected = select_face_from_arrangement(&faces, point, options);
        let outside = Outside {
            frontier: Some(box_),
            margin: options.gap_tolerance,
            outline: None,
        };
        let found = selected
            .filter(|selected| is_final_attempt || outside.clear_of_frontier(&selected.face.ring));
        let complete = in_range == total_eligible;
        searched.last = Some((arrangement, (!complete).then_some(box_)));
        if found.is_some() || is_final_attempt {
            searched.selection = found;
            return searched;
        }
    }
    searched
}

/// How many times the box of `search_near` doubles: 64 units to 4,096, the reach of
/// Excalidraw's own search.
const NEAR_DOUBLINGS: i32 = 6;

/// How many boxes are tried between the last one under the cap and the first one over it.
///
/// Doubling steps over a region a little bigger than a box that fits: in a dense drawing
/// the next box is over the cap and the one that would have held the region was never
/// tried. Three steps find the largest box that fits to an eighth of its size.
const NEAR_STEPS_BACK: usize = 3;

/// The search of a board too full to count whole: an expanding box round the click, and
/// only the segments that meet it.
///
/// A fresh design, 2026-12-29, beyond Excalidraw, whose search takes whole elements and
/// gives up at the cap. The rule for a final face is its rule: a ring clear of the box
/// frontier has every line that could divide it already in the box. Starting at 64 units
/// and not 512, because here the cap is met by what is round the click and a small region
/// in a dense drawing is found in a small box.
///
/// `primary` is the shape the click is inside. Its outline is a boundary like any other.
fn search_near(board: &Board, point: Point, primary: Option<usize>) -> Searched {
    let options = board.options;
    let mut searched = Searched {
        selection: None,
        last: None,
        capped: false,
    };
    let mut faces: Vec<Face> = Vec::new();
    let mut built_from: Vec<SourceSegment> = Vec::new();
    let widest = options.near_search_radius * 2f64.powi(NEAR_DOUBLINGS);
    let mut radius = options.near_search_radius;
    // The widest box under the cap so far, and the narrowest over it.
    let mut fits = 0.0;
    let mut over: Option<f64> = None;
    let mut steps_back = 0;
    loop {
        let box_ = box_round(point, radius);
        let raw = board.collect(box_, primary, Take::NearSegments);
        // `None` when the box is over the cap; otherwise whether it holds anything to read.
        // A bigger box that brought nothing new is the arrangement already built, read
        // against a wider frontier.
        let read = match raw {
            None => None,
            Some(raw) if raw.is_empty() => Some(false),
            Some(raw) if raw == built_from => {
                if let Some(last) = searched.last.as_mut() {
                    last.1 = Some(box_);
                }
                Some(true)
            }
            Some(raw) => Arrangement::build(&raw, options).map(|arrangement| {
                built_from = raw;
                faces = arrangement.faces();
                searched.last = Some((arrangement, Some(box_)));
                true
            }),
        };
        match read {
            None => {
                searched.capped = true;
                over = Some(radius);
            }
            Some(holds_lines) => {
                fits = radius;
                if holds_lines {
                    let outside = Outside {
                        frontier: Some(box_),
                        margin: options.gap_tolerance,
                        outline: None,
                    };
                    searched.selection = select_face_from_arrangement(&faces, point, options)
                        .filter(|selected| {
                            radius >= widest || outside.clear_of_frontier(&selected.face.ring)
                        });
                }
                if searched.selection.is_some() || radius >= widest {
                    return searched;
                }
            }
        }
        radius = match over {
            None => radius * 2.0,
            Some(over) => {
                if steps_back == NEAR_STEPS_BACK {
                    return searched;
                }
                steps_back += 1;
                (fits + over) / 2.0
            }
        };
    }
}

/// The region under `point`, as a polygon ready to become an element.
///
/// `elements` must be in scene order, bottom-most first, and hold no deleted elements.
///
/// Which search runs, in order:
///
/// 1. **Excalidraw's**, as long as it answers. With a shape under the click: every
///    element in that shape's box (`bucketFill.ts@1118751f:1607-1624`). With none: the
///    expanding box (`:1625-1697`). A board with few elements is answered here and nowhere
///    else, which is what keeps it the oracle's answer.
/// 2. **What is near**, when the first stopped at the segment cap (`search_near`).
/// 3. **A wider gap**, only when the region found is not closed by lines: there is none,
///    or it runs along the scene's own outline (`find_pocket`). The scene's outline is
///    where the paper ends, not a line somebody drew, and inside a scene every leak ends
///    there.
pub fn compute_bucket_fill(
    point: Point,
    elements: &[&DrawElement],
    options: &BucketFillOptions,
) -> Result<BucketFill, BucketFillFailure> {
    // 1. The owner under the pointer — the fast common case. Without one (a region formed
    // by open lines, or a self-intersecting outline whose hit test fails) the owner-less
    // fallback below builds the arrangement from everything near the click instead.
    let owner_index = find_owner(point, elements);
    let owner = owner_index.map(|index| elements[index]);
    let owner_id: Option<String> = owner.map(|o| o.id.clone());
    let board = Board::new(elements, options);
    // The scene the click is in, when it is in one. Its outline is the one boundary that
    // is not a line: a region that runs along it may be a shape that leaks.
    let scene: Option<&str> = owner
        .filter(|o| crate::scene::is_frame(o))
        .map(|o| o.id.as_str());

    // 4. Resolve the face under the click.
    let searched: Searched = if let Some((index, owner)) = owner_index.zip(owner) {
        let pad = options.gap_tolerance + 2.0 + owner.stroke_width.max(1.0);
        let search_bounds = expand_bounds(board.bounds[index], pad);
        let built = board
            .collect(search_bounds, owner_index, Take::WholeElements)
            .and_then(|raw| Arrangement::build(&raw, options));
        match built {
            Some(arrangement) => {
                let faces = arrangement.faces();
                let selection = select_face_from_arrangement(&faces, point, options)
                    .ok_or(BucketFillFailure::OpenRegion)?;
                Searched {
                    selection: Some(selection),
                    last: Some((arrangement, None)),
                    capped: false,
                }
            }
            None => search_near(&board, point, owner_index),
        }
    } else {
        if !board.eligible.iter().any(|&e| e) {
            return Err(BucketFillFailure::NoOwner);
        }
        let whole = search_whole_elements(&board, point);
        if whole.capped {
            search_near(&board, point, None)
        } else {
            whole
        }
    };

    // A region closed by lines alone is filled as it is found. One that is not — none, or
    // one that runs along the scene's outline — may be a shape with a gap in it.
    let open = match (&searched.selection, &searched.last) {
        (Some(selection), Some((arrangement, frontier))) => Outside {
            frontier: *frontier,
            margin: options.gap_tolerance,
            outline: scene,
        }
        .runs_along_outline(arrangement, &selection.face),
        (Some(_), None) => false,
        (None, _) => true,
    };
    let mut closed_gap = 0.0;
    let mut is_paper = open;
    let capped = searched.capped;
    let mut selection = searched.selection;
    if open {
        if let Some((arrangement, frontier)) = &searched.last {
            let outside = Outside {
                frontier: *frontier,
                margin: options.gap_tolerance,
                outline: scene,
            };
            match find_pocket(arrangement, point, outside, options) {
                Pocket::Closed(pocket, widest) => {
                    selection = Some(pocket);
                    closed_gap = widest;
                    is_paper = false;
                }
                Pocket::Leaks => return Err(BucketFillFailure::Leaking),
                Pocket::None => {}
            }
        }
    }
    let selection = match selection {
        Some(selection) => selection,
        // Inside a shape, and there was too much inside it to count: said. On open
        // canvas, nothing: the search there is speculative, so its failures are never
        // "too complex" — clicking open canvas should not complain about scene size, or
        // nag about a region that is not there.
        None if owner.is_some() && capped => return Err(BucketFillFailure::TooComplex),
        None if owner.is_some() => return Err(BucketFillFailure::OpenRegion),
        None => return Err(BucketFillFailure::NoOwner),
    };

    let FaceSelection { face, holes } = selection;

    // 5. Simplify and validate. The ring may be a keyhole path, in which case its signed
    // area is the *net* filled area — which is exactly what the size check should measure.
    let hole_rings: Vec<Vec<Point>> = holes.iter().map(|h| h.ring.clone()).collect();
    let (scene_points, spliced) = finalize_polygon(&face.ring, &hole_rings, options)
        .ok_or(BucketFillFailure::InvalidPolygon)?;
    if polygon_area(&scene_points) < options.min_area {
        return Err(BucketFillFailure::TooSmall);
    }

    // Spliced islands genuinely bound the visible fill, so they join the boundary metadata.
    let mut contributors = face.contributors.clone();
    for &index in &spliced {
        for id in &holes[index].contributors {
            contributors.insert(id.clone());
        }
    }

    // 6. Z-order. Two constraints, over *all* scene elements rather than just the region's
    // participants:
    //
    // - the fill goes **above** the topmost opaque element whose paint overlaps the region
    //   anywhere. After a fill the region should read uniformly filled — that is what a
    //   raster flood would have produced — so older paint must not poke through it;
    // - otherwise it goes **below** the lowest element that has to stay visible: every
    //   participant, plus any visible non-participant whose mark lies inside the region. A
    //   floating label or icon would otherwise be buried. A stroke merely *crossing* the
    //   region would have subdivided the face and be a participant already, so sampling
    //   centres and path points catches the wholly-inside marks that remain.
    //
    // When the two conflict, above-the-coverer wins: a mark under opaque paint was mostly
    // hidden already, whereas paint poking through a fresh fill always reads as failure.
    let mut participant_ids: HashSet<String> = contributors.clone();
    if let Some(id) = &owner_id {
        participant_ids.insert(id.clone());
    }
    for hole in &holes {
        for id in &hole.contributors {
            participant_ids.insert(id.clone());
        }
    }

    let region_bounds = {
        let mut b = WorldBounds {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
        };
        for p in &scene_points {
            b.min_x = b.min_x.min(p.x);
            b.min_y = b.min_y.min(p.y);
            b.max_x = b.max_x.max(p.x);
            b.max_y = b.max_y.max(p.y);
        }
        b
    };

    let mark_inside_region = |element: &DrawElement, b: WorldBounds| -> bool {
        if !bounds_intersect(region_bounds, b) {
            return false;
        }
        let mut samples = vec![Point {
            x: (b.min_x + b.max_x) / 2.0,
            y: (b.min_y + b.max_y) / 2.0,
        }];
        if matches!(
            element.kind,
            DrawElementType::Line | DrawElementType::Arrow | DrawElementType::Freedraw
        ) {
            let world = crate::selection::linear::world_points(element);
            let step = (world.len() / 8).max(1);
            samples.extend(world.iter().step_by(step).copied());
        }
        samples
            .iter()
            .any(|&s| polygon_includes_point(s, &scene_points))
    };

    // Whether the element's paint overlaps the region anywhere. Sampled both ways —
    // outline inside the region, region ring inside the element — so partial overlap and
    // containment either way are caught. Exactness does not matter for a z-order call.
    let paint_overlaps_region = |element: &DrawElement, b: WorldBounds| -> bool {
        if !bounds_intersect(region_bounds, b) {
            return false;
        }
        if is_point_in_element(point, element) {
            return true;
        }
        let outline = element_segments(element);
        let outline_step = (outline.len() / 16).max(1);
        if outline
            .iter()
            .step_by(outline_step)
            .any(|&(a, _)| polygon_includes_point(a, &scene_points))
        {
            return true;
        }
        let ring_step = (scene_points.len() / 16).max(1);
        scene_points
            .iter()
            .step_by(ring_step)
            .any(|&p| is_point_in_element(p, element))
    };

    let mut lowest_above: Option<&DrawElement> = None;
    let mut covering: Option<&DrawElement> = None;
    for (element, &bounds) in elements.iter().zip(&board.bounds) {
        // The coverer constraint is evaluated for every element, not just the ones that
        // must stay above: an opaque element overlapping the region away from the click —
        // or straddling its edge, centre outside — is neither a participant nor a sampled
        // in-region mark, and missing it would put the fill underneath it and let its
        // paint show through.
        if renders_opaque_fill(element) && paint_overlaps_region(element, bounds) {
            covering = Some(element);
        }
        let must_stay_above = participant_ids.contains(&element.id)
            || (renders_any_mark(element) && mark_inside_region(element, bounds));
        if must_stay_above && lowest_above.is_none() {
            lowest_above = Some(element);
        }
    }

    // A face always has contributors drawn from `elements`, so a participant exists; the
    // last-element fallback is defensive only.
    let insertion = match covering {
        Some(element) => BucketFillInsertion {
            placement: Placement::Above,
            element_id: element.id.clone(),
        },
        None => BucketFillInsertion {
            placement: Placement::Below,
            element_id: lowest_above
                .or_else(|| elements.last().copied())
                .map(|e| e.id.clone())
                .ok_or(BucketFillFailure::NoOwner)?,
        },
    };

    let mut boundary_element_ids: Vec<String> = contributors
        .into_iter()
        .filter(|id| Some(id.as_str()) != owner_id.as_deref())
        .collect();
    // A set has no order of its own, and this list reaches the host and the wire.
    boundary_element_ids.sort();

    Ok(BucketFill {
        owner_id,
        boundary_element_ids,
        scene_points,
        insertion,
        closed_gap,
        is_paper,
    })
}

/// Whether a click landed on a fill the bucket should restyle in place, rather than
/// stacking an identical one on top.
///
/// Fill-compatibility is decided by shape, so a fill someone gave a stroke to has been
/// repurposed into an outline and bounds the new fill instead of being recoloured.
///
/// The area and bounds guard on top is what stops a click inside a shape drawn *over* a
/// filled region from recolouring the fill underneath it, and makes a click on a
/// since-subdivided part of an old fill create a new, smaller fill instead.
pub fn is_restylable_fill(hit: &DrawElement, scene_points: &[Point]) -> bool {
    if !is_bucket_fill_compatible(hit) {
        return false;
    }
    let ring = crate::selection::linear::world_points(hit);
    if ring.len() < 3 {
        return false;
    }
    let tolerance = BUCKET_FILL_REGION_MATCH_TOLERANCE;
    let area_a = polygon_area(&ring);
    let area_b = polygon_area(scene_points);
    // Relative, because a region-sized absolute tolerance would be far too tight on a
    // large fill and far too loose on a small one.
    if (area_a - area_b).abs() > tolerance * (area_a.max(area_b)).sqrt().max(1.0) {
        return false;
    }
    let bounds_of = |pts: &[Point]| {
        pts.iter().fold(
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
        )
    };
    let a = bounds_of(&ring);
    let b = bounds_of(scene_points);
    (a.min_x - b.min_x).abs() <= tolerance
        && (a.min_y - b.min_y).abs() <= tolerance
        && (a.max_x - b.max_x).abs() <= tolerance
        && (a.max_y - b.max_y).abs() <= tolerance
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `design.md:1773` (Projection) and `design.md:1775` (Closest point), two rows of §44
    /// "Geometry engine — build reusable primitives". Everything else in that section is
    /// reachable from outside the crate; these two are not, so they are asserted here
    /// where the functions themselves are visible. What they are for is downstream
    /// behaviour — bucket filling, binding anchors — and both of those already have tests
    /// (`ci_bucket_fill.rs`, `ci_binding_dense.rs`), which is exactly why these two rows
    /// could read as covered while the primitives themselves were never called and checked
    /// by name.
    ///
    /// The oracle has both, and they are the pair a distance is built from:
    /// `lineSegmentClosestParameter` is the projection parameter
    /// (`packages/math/src/segment.ts@1118751f:185-204`) and `lineSegmentPointAt` the point
    /// at that parameter (`:133-140`); `distanceToLineSegment` is the two composed
    /// (`:119-127`).
    mod projection {
        use super::*;

        fn at(x: f64, y: f64) -> Point {
            Point { x, y }
        }

        /// The parameter is a *fraction of the segment*, so 0 is its start, 1 its end and
        /// 1/2 its midpoint — whichever way round the segment is given. Checked on all
        /// three, because a sign error in the dot product would show up on two of them and
        /// not the third.
        #[test]
        fn the_parameter_is_where_the_point_lands_as_a_fraction_of_the_segment() {
            let a = at(0.0, 0.0);
            let b = at(10.0, 0.0);

            assert!(
                (project_param(a, b, at(0.0, 7.0)) - 0.0).abs() < 1e-12,
                "at the start"
            );
            assert!(
                (project_param(a, b, at(5.0, 7.0)) - 0.5).abs() < 1e-12,
                "above the middle"
            );
            assert!(
                (project_param(a, b, at(10.0, -3.0)) - 1.0).abs() < 1e-12,
                "at the end, from the other side of the line"
            );

            // Order-independent: swapping the ends mirrors the fraction about 1/2.
            assert!(
                (project_param(b, a, at(5.0, 7.0)) - 0.5).abs() < 1e-12,
                "the midpoint is the midpoint whichever end is first"
            );
            assert!(
                (project_param(b, a, at(0.0, 7.0)) - 1.0).abs() < 1e-12,
                "and the start is the other end's 1"
            );
        }

        /// On a slanted segment, so a formula that accidentally used the x or y extent
        /// instead of the dot product would pass the horizontal case above. The 3-4-5
        /// triangle keeps every number exact: the foot of the perpendicular from (4, 0)
        /// onto the line through the origin along (4, 3) is 16/25 of the way along it.
        #[test]
        fn on_a_slanted_segment_the_parameter_is_the_dot_product_over_the_length_squared() {
            let a = at(0.0, 0.0);
            let b = at(4.0, 3.0);
            let t = project_param(a, b, at(4.0, 0.0));
            assert!((t - 16.0 / 25.0).abs() < 1e-12, "expected 16/25, got {t}");
        }

        /// A zero-length segment has no direction, and `len_sq` divides by zero here. The
        /// oracle guards the same division the same way — `if (len_sq !== 0)`
        /// (`packages/math/src/segment.ts@1118751f:199-201`) — and lands on 0, so both ends
        /// of a collapsed segment are reported as the parameter.
        #[test]
        fn a_zero_length_segment_reports_the_start_rather_than_dividing_by_zero() {
            let a = at(7.0, 9.0);
            assert_eq!(project_param(a, a, at(100.0, -100.0)), 0.0);
            assert!(project_param(a, a, at(100.0, -100.0)).is_finite());
        }

        /// **Where this engine and the oracle differ, and it is not a bug here.** The
        /// oracle clamps its parameter to `[0, 1]`
        /// (`packages/math/src/segment.ts@1118751f:203`), because for it the segment is a
        /// finite edge and the closest point on a *segment* is its end when the projection
        /// falls beyond it. This one does not clamp: it projects onto the infinite line,
        /// which is what the bucket fill needs — the query points are already known to be
        /// within a cell's span, and an unclamped parameter keeps the perpendicular
        /// distance below correct for a point past the end instead of silently reporting
        /// the distance to the endpoint. Pinned so the difference is a decision on the
        /// record rather than an accident: **not** the oracle's clamped answer.
        #[test]
        fn the_parameter_is_unclamped_which_is_not_what_the_oracle_returns() {
            let a = at(0.0, 0.0);
            let b = at(10.0, 0.0);

            // Well past the end: the oracle would say 1, this says 2.
            assert!(
                (project_param(a, b, at(20.0, 0.0)) - 2.0).abs() < 1e-12,
                "a projection, not a segment parameter"
            );
            // Well before the start: the oracle would say 0, this says -1.
            assert!(
                (project_param(a, b, at(-10.0, 0.0)) + 1.0).abs() < 1e-12,
                "and it goes negative before the start rather than stopping"
            );
        }

        /// `design.md:1775` (Closest point): the point at the parameter *is* the foot of
        /// the perpendicular, so the segment and the foot meet at a right angle. On the
        /// 3-4-5 segment the foot is (64/25, 48/25) and the vector from it to (4, 0) is
        /// (36/25, -48/25) — which is perpendicular to the segment's own (4, 3): 4·36/25
        /// + 3·(-48/25) = 0.
        #[test]
        fn the_point_at_the_parameter_is_the_foot_of_the_perpendicular() {
            let a = at(0.0, 0.0);
            let b = at(4.0, 3.0);
            let q = at(4.0, 0.0);

            let foot = point_at_param(a, b, project_param(a, b, q));
            assert!(
                (foot.x - 64.0 / 25.0).abs() < 1e-12,
                "foot x expected 64/25, got {}",
                foot.x
            );
            assert!(
                (foot.y - 48.0 / 25.0).abs() < 1e-12,
                "foot y expected 48/25, got {}",
                foot.y
            );

            // Perpendicular: the dot product of the segment's direction with the vector
            // back to the query point is zero.
            let along = (b.x - a.x, b.y - a.y);
            let back = (q.x - foot.x, q.y - foot.y);
            let dot = along.0 * back.0 + along.1 * back.1;
            assert!(dot.abs() < 1e-12, "not perpendicular: dot is {dot}");
        }

        /// And the two together are the oracle's `distanceToLineSegment`: the distance
        /// from the point to its projection onto the line
        /// (`packages/math/src/segment.ts@1118751f:119-127`). 12/5 on the 3-4-5, 4 on the
        /// flat one — and the two routes to it must agree, or the bucket fill's own
        /// perpendicular formula and its projection formula are describing different lines.
        #[test]
        fn the_perpendicular_distance_agrees_with_the_projection_it_is_computed_from() {
            let flat = (at(0.0, 0.0), at(10.0, 0.0), at(3.0, 4.0), 4.0);
            let slanted = (at(0.0, 0.0), at(4.0, 3.0), at(4.0, 0.0), 12.0 / 5.0);

            for (a, b, q, expected) in [flat, slanted] {
                let foot = point_at_param(a, b, project_param(a, b, q));
                let by_projection = point_distance(q, foot);
                let by_formula = perpendicular_distance(q, a, b);
                assert!(
                    (by_formula - expected).abs() < 1e-12,
                    "expected {expected}, formula gave {by_formula}"
                );
                assert!(
                    (by_formula - by_projection).abs() < 1e-12,
                    "the two routes disagree: {by_formula} vs {by_projection}"
                );
            }
        }

        /// The degenerate case again, from the distance side: a collapsed segment has no
        /// perpendicular, so the answer is the distance to the single point it is.
        #[test]
        fn a_zero_length_segment_measures_to_the_point_itself() {
            let a = at(2.0, 5.0);
            assert!((perpendicular_distance(at(5.0, 9.0), a, a) - 5.0).abs() < 1e-12);
        }
    }
}
