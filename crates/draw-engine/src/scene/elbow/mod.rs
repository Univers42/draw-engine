//! Elbow arrows: routed around the shapes they connect in horizontal and vertical runs.
//!
//! A port of Excalidraw's router at the pin (`packages/element/src/elbowArrow.ts@1118751f`
//! and what it reaches): the same arithmetic in the same order with the same constants, so
//! a board routes to the same points here as there. `tests/ci_elbow_oracle.rs` holds it to
//! routes recorded from the oracle's own code (`tools/elbow-oracle`) within 1e-9.
//!
//! An elbow arrow is an arrow with `elbowed: true`. Its points are the route's corners; it
//! is never turned (its angle stays 0); both of its bindings orbit, anchored where the end
//! snapped onto the outline. Segments the person has dragged are kept in
//! `fixed_segments` — the segment ending at point `index`, with its two ends — and the rest
//! of the route bends around them; `start_is_special`/`end_is_special` mark an extra
//! corner put in beside an end so a fixed route can still leave its shape square on.
//!
//! [`update`] is `updateElbowArrowPoints` and [`mutate`] the elbow branch of the oracle's
//! `mutateElement`, through which every change to an elbow arrow goes; the rest of this
//! module is the handful of editor gestures built on it.

mod heading;
mod outline;
mod route;
mod segments;
mod snap;

use serde::{Deserialize, Serialize};

pub use heading::Heading;
pub use outline::{hypot, Target};
pub use snap::{normalize_fixed_point, BASE_BINDING_GAP};

use crate::camera::Point;
use crate::scene::binding::{anchor, set_anchor, Anchor, End};
use crate::scene::element::{Arrowhead, BindMode, DrawElement, DrawElementType};
use outline::Pt;

/// `BASE_PADDING`: how far a route keeps from the shapes it leaves and reaches.
pub const BASE_PADDING: f64 = 40.0;

/// A segment the person moved and the router must keep: Excalidraw's `FixedSegment`.
/// `index` is the index of the point it ends at, so the first segment is 1; `start` and
/// `end` are relative to the arrow's `x`/`y`, like its points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixedSegment {
    pub index: usize,
    pub start: [f64; 2],
    pub end: [f64; 2],
}

/// Where one end of an elbow arrow is bound: a shape, and a point on it as a ratio of its
/// unrotated box (an elbow binding always orbits).
#[derive(Clone, Debug, PartialEq)]
pub struct ElbowBinding {
    pub element_id: String,
    pub fixed_point: [f64; 2],
}

/// The elbow arrow as the router reads it.
#[derive(Clone, Debug)]
pub(crate) struct Arrow {
    pub x: f64,
    pub y: f64,
    pub points: Vec<Pt>,
    pub start_binding: Option<ElbowBinding>,
    pub end_binding: Option<ElbowBinding>,
    /// Whether each end carries an arrowhead, which keeps the route six gaps clear of the
    /// shape rather than two.
    pub start_arrowhead: bool,
    pub end_arrowhead: bool,
    pub fixed_segments: Option<Vec<FixedSegment>>,
    pub start_is_special: Option<bool>,
    pub end_is_special: Option<bool>,
    /// The arrow's own unit ([`DrawElement::unit`]): what [`update`] routes it in.
    pub unit: f64,
}

impl Arrow {
    pub(crate) fn of(element: &DrawElement) -> Self {
        let binding = |end| {
            anchor(element, end).map(|a| ElbowBinding {
                element_id: a.element_id,
                fixed_point: a.fixed_point,
            })
        };
        let head = |h: Option<Arrowhead>| h.is_some_and(|h| h != Arrowhead::None);
        Self {
            x: element.x,
            y: element.y,
            points: element.points.clone().unwrap_or_default(),
            start_binding: binding(End::Start),
            end_binding: binding(End::End),
            start_arrowhead: head(element.start_arrowhead),
            end_arrowhead: head(element.end_arrowhead),
            fixed_segments: element.fixed_segments.clone(),
            start_is_special: element.start_is_special,
            end_is_special: element.end_is_special,
            unit: element.unit(),
        }
    }
}

/// The board as the router sees it: the shapes an arrow is bound to, and — only while an
/// end is dragged — whatever is under each end.
pub struct Board<'a> {
    /// Bottom of the z-order first.
    elements: Vec<&'a DrawElement>,
    by_id: std::collections::HashMap<&'a str, &'a DrawElement>,
}

impl<'a> Board<'a> {
    /// `elements` bottom of the z-order first, as a scene iterates them.
    pub fn new(elements: impl IntoIterator<Item = &'a DrawElement>) -> Self {
        let elements: Vec<&'a DrawElement> =
            elements.into_iter().filter(|e| !e.is_deleted).collect();
        let by_id = elements.iter().map(|e| (e.id.as_str(), *e)).collect();
        Self { elements, by_id }
    }

    /// This board with `element` put in its place, or on top when it is new: a `Map.set`.
    pub fn with(&self, element: &'a DrawElement) -> Self {
        let mut elements = self.elements.clone();
        match elements.iter().position(|e| e.id == element.id) {
            Some(i) => elements[i] = element,
            None => elements.push(element),
        }
        Self::new(elements)
    }

    pub fn get(&self, id: &str) -> Option<&'a DrawElement> {
        self.by_id.get(id).copied()
    }

    /// The shape an elbow arrow's end at `p` binds to at `zoom`, if any.
    pub fn shape_at(&self, p: [f64; 2], zoom: f64) -> Option<&'a DrawElement> {
        self.hovered(p, zoom).map(|t| t.element)
    }

    /// `getBindableElementForId`.
    fn bindable(&self, id: &str) -> Option<Target<'a>> {
        self.get(id).and_then(Target::of)
    }

    /// `getHoveredElementForBinding` (`collision.ts@1118751f:301-478`), measured on this
    /// module's outline. The engine's own [`crate::scene::binding::arrow_target_among`]
    /// makes the same choice on the exact outline, which near a diamond's tip or a rounded
    /// corner is a different shape by up to a unit — and a different shape under an end
    /// is a different route.
    fn hovered(&self, p: Pt, zoom: f64) -> Option<Target<'a>> {
        let tolerance = crate::scene::binding::max_binding_distance(zoom);
        // (shape, signed distance to its outline: positive inside), top first.
        let mut found: Vec<(Target<'a>, f64)> = Vec::new();
        for &element in self.elements.iter().rev() {
            let Some(t) = Target::of(element) else {
                continue;
            };
            let d = self.border_distance_if_close(&t, p, tolerance);
            if d > -tolerance {
                if element.locked != Some(true) {
                    found.push((t, d));
                }
                if d >= 0.0 && crate::scene::binding::occludes(element) {
                    break;
                }
            }
        }
        // Stable, as `Array.prototype.sort` is: equals keep the top of the stack first.
        found.sort_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
        let (nearest, distance) = found.first()?;
        let area =
            |[x1, y1, x2, y2]: outline::Bounds| ((x2 - x1).abs() * (y2 - y1).abs()).max(0.00001);
        let outer = outline::element_bounds(nearest);
        let outer_area = area(outer);
        let nested = found[1..].iter().find(|(t, d)| {
            if *d < 0.0 {
                return false;
            }
            let b = outline::element_bounds(t);
            let w = (b[2].min(outer[2]) - b[0].max(outer[0])).max(0.0);
            let h = (b[3].min(outer[3]) - b[1].max(outer[1])).max(0.0);
            let own = area(b);
            (h * w) / own > 0.25 && own / outer_area < 0.75
        });
        match nested {
            Some((t, _)) if *distance >= 0.0 => Some(*t),
            _ => Some(*nearest),
        }
    }

    /// `bindableElementBorderDistanceIfClose`: the distance to the outline, positive
    /// inside, or `-∞` when the point is beyond `tolerance`, clipped from view by the
    /// shape's frame, or inside a frame (bound only from outside).
    fn border_distance_if_close(&self, t: &Target, p: Pt, tolerance: f64) -> f64 {
        let reach = tolerance.max(1.0);
        let near = [p[0] - reach, p[1] - reach, p[0] + reach, p[1] + reach];
        if !outline::bounds_intersect(near, outline::element_bounds(t)) {
            return f64::NEG_INFINITY;
        }
        let frame = t.element.frame_id.as_deref().and_then(|id| self.get(id));
        let clipped = frame
            .filter(|f| f.kind == DrawElementType::Frame)
            .and_then(Target::of)
            .is_some_and(|f| !outline::inside_bounds(p, outline::element_bounds(&f)));
        if clipped {
            return f64::NEG_INFINITY;
        }
        let inside = outline::contains(t, p);
        if inside && t.element.kind == DrawElementType::Frame {
            return f64::NEG_INFINITY;
        }
        let distance = outline::distance_to(t, p);
        if inside {
            distance
        } else if distance > tolerance {
            f64::NEG_INFINITY
        } else {
            -distance
        }
    }
}

/// `updateElbowArrowPoints`'s options.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// An end is being dragged: each end snaps onto the outline of whatever is under it,
    /// found afresh, rather than sitting at its binding's anchor.
    pub is_dragging: bool,
    pub binding_enabled: bool,
    pub midpoint_snapping: bool,
    /// The oracle routes through `mutateElement`, which never carries the zoom, so every
    /// route measures at 1 (`elbowArrow.ts@1118751f:1220-1222`).
    pub zoom: f64,
    /// Each bound end leaves its shape by a side that does not face back across it
    /// ([`snap::leaving`]): the second try of [`update`] when the oracle's route crosses.
    pub leave_outward: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            is_dragging: false,
            binding_enabled: true,
            midpoint_snapping: true,
            zoom: 1.0,
            leave_outward: false,
        }
    }
}

/// What a change to an elbow arrow asks for: `ElementUpdate<ExcalidrawElbowArrowElement>`
/// restricted to the keys the router reads. `None` is a key left out; `Some(None)` is an
/// explicit `null`.
#[derive(Clone, Debug, Default)]
pub struct Updates {
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// Relative to the arrow's `x`/`y`. Two points move only the ends.
    pub points: Option<Vec<[f64; 2]>>,
    pub fixed_segments: Option<Option<Vec<FixedSegment>>>,
    pub start_binding: Option<Option<ElbowBinding>>,
    pub end_binding: Option<Option<ElbowBinding>>,
}

/// What the router returns: each field `None` when it has nothing to say about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Routed {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub points: Option<Vec<[f64; 2]>>,
    pub fixed_segments: Option<Option<Vec<FixedSegment>>>,
    pub start_is_special: Option<Option<bool>>,
    pub end_is_special: Option<Option<bool>>,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// `clamp(value, -1e6, 1e6)`. `f64::clamp` keeps a NaN a NaN, as `Math.max` does.
fn clamp_position(value: f64) -> f64 {
    value.clamp(-1e6, 1e6)
}

/// `normalizeArrowElementUpdate`: global points made relative to the first, which becomes
/// the arrow's position. An empty route — no grid path, where the oracle throws — says
/// nothing, and the arrow keeps what it had.
pub(crate) fn normalize(
    global: Vec<Pt>,
    fixed_segments: Option<Vec<FixedSegment>>,
    start_is_special: Option<bool>,
    end_is_special: Option<bool>,
) -> Routed {
    let Some(&[ox, oy]) = global.first() else {
        return Routed::default();
    };
    let points: Vec<Pt> = global
        .iter()
        .map(|p| [clamp_position(p[0] - ox), clamp_position(p[1] - oy)])
        .collect();
    let xs: Vec<f64> = points.iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = points.iter().map(|p| p[1]).collect();
    Routed {
        x: Some(clamp_position(ox)),
        y: Some(clamp_position(oy)),
        width: Some(outline::js_max(&xs) - outline::js_min(&xs)),
        height: Some(outline::js_max(&ys) - outline::js_min(&ys)),
        points: Some(points),
        fixed_segments: Some(fixed_segments.filter(|s| !s.is_empty())),
        start_is_special: Some(start_is_special),
        end_is_special: Some(end_is_special),
    }
}

/// `validateElbowPoints`: every segment horizontal or vertical to within a unit.
pub fn validate_points(points: &[[f64; 2]]) -> bool {
    points.windows(2).all(|w| {
        (w[1][0] - w[0][0]).abs() < route::DEDUP_TRESHOLD
            || (w[1][1] - w[0][1]).abs() < route::DEDUP_TRESHOLD
    })
}

/// `shape` as it stands in the frame an arrow of another scale is routed in ([`update`]):
/// `origin` at the origin, lengths in `unit`s, and its scale the one it has beside `unit`.
fn in_frame(shape: &DrawElement, origin: Pt, unit: f64) -> DrawElement {
    let mut local = shape.clone();
    local.x = (shape.x - origin[0]) / unit;
    local.y = (shape.y - origin[1]) / unit;
    local.width /= unit;
    local.height /= unit;
    local.stroke_width /= unit;
    local.corner_radius = shape.corner_radius.map(|radius| radius / unit);
    // Its scale beside the arrow's. Of the same scale it has none in this frame; of
    // another it keeps the difference, which is what rounds its corners
    // (`render::shape::corner_radius`).
    let beside = shape.unit() / unit;
    local.size_scale = (beside != 1.0 && beside.is_finite()).then_some(beside);
    local
}

/// [`route_as_the_oracle`], for an arrow whose unit is not the world's.
///
/// The oracle's router is written in world units from end to end: it keeps 40 clear of a
/// shape, calls two points a unit apart the same point, tells straight from bent to a
/// ten-thousandth, and holds every coordinate within a million of the origin. An arrow
/// made at 100,000% is a thousandth of a unit long, and one made at 0.001% may sit ten
/// million units out; neither can be routed by those numbers.
///
/// So it is not routed by them in the world. It is routed **in a frame of its own** — the
/// arrow at the origin, lengths in its own units ([`DrawElement::unit`]) — where it is
/// the arrow the oracle would have been handed at 100%, with the shapes round it as they
/// stand from there, and the answer is carried back. Every constant in these five files
/// is then right for it without one of them being touched, including whichever nobody has
/// thought of. An arrow with no scale of its own is in that frame already, and is routed
/// where it stands, as before, digit for digit.
///
/// ponytail: the shapes are copied into the frame, every one an arrow could bind to, each
/// time an arrow of another scale is routed — once per pointer move while one is dragged.
/// Linear in the board. Upgrade path: copy only the shapes its ends are bound to or over,
/// which is all the router reads (`Board::hovered`, `Board::bindable`).
pub(crate) fn update(arrow: &Arrow, board: &Board, updates: &Updates, options: &Options) -> Routed {
    let unit = arrow.unit;
    if unit == 1.0 || !(unit.is_finite() && unit > 0.0) {
        return route_as_the_oracle(arrow, board, updates, options);
    }
    let origin = [arrow.x, arrow.y];
    let length = |p: Pt| [p[0] / unit, p[1] / unit];
    let segments = |list: &[FixedSegment]| -> Vec<FixedSegment> {
        list.iter()
            .map(|segment| FixedSegment {
                index: segment.index,
                start: length(segment.start),
                end: length(segment.end),
            })
            .collect()
    };
    let shapes: Vec<DrawElement> = board
        .elements
        .iter()
        .filter(|element| outline::Target::of(element).is_some())
        .map(|element| in_frame(element, origin, unit))
        .collect();
    let local_board = Board::new(shapes.iter());
    let local_arrow = Arrow {
        x: 0.0,
        y: 0.0,
        points: arrow.points.iter().copied().map(length).collect(),
        fixed_segments: arrow.fixed_segments.as_deref().map(segments),
        unit: 1.0,
        ..arrow.clone()
    };
    let local_updates = Updates {
        x: updates.x.map(|x| (x - origin[0]) / unit),
        y: updates.y.map(|y| (y - origin[1]) / unit),
        points: updates
            .points
            .as_ref()
            .map(|points| points.iter().copied().map(length).collect()),
        fixed_segments: updates
            .fixed_segments
            .as_ref()
            .map(|list| list.as_deref().map(segments)),
        start_binding: updates.start_binding.clone(),
        end_binding: updates.end_binding.clone(),
    };
    // `options.zoom` goes in as it is: it is not the camera's but the oracle's fixed 1
    // (see [`Options::zoom`]), "a route measures at 100%", which is the frame's own zoom.
    let routed = route_as_the_oracle(&local_arrow, &local_board, &local_updates, options);
    let back = |p: Pt| [p[0] * unit, p[1] * unit];
    Routed {
        x: routed.x.map(|x| x * unit + origin[0]),
        y: routed.y.map(|y| y * unit + origin[1]),
        points: routed
            .points
            .map(|points| points.into_iter().map(back).collect()),
        fixed_segments: routed.fixed_segments.map(|list| {
            list.map(|list| {
                list.into_iter()
                    .map(|segment| FixedSegment {
                        index: segment.index,
                        start: back(segment.start),
                        end: back(segment.end),
                    })
                    .collect()
            })
        }),
        width: routed.width.map(|width| width * unit),
        height: routed.height.map(|height| height * unit),
        start_is_special: routed.start_is_special,
        end_is_special: routed.end_is_special,
    }
}

/// `updateElbowArrowPoints`.
///
/// Two differences from the oracle, neither reachable from its callers: its "no-op"
/// shortcut fires only when a caller hands back the arrow's own binding objects, which no
/// caller does, so it is not reproduced; and its first case, an empty scene, cannot occur
/// here, where the arrow is always on the board it is routed on.
fn route_as_the_oracle(
    arrow: &Arrow,
    board: &Board,
    updates: &Updates,
    options: &Options,
) -> Routed {
    if arrow.points.len() < 2 {
        return Routed {
            points: Some(
                updates
                    .points
                    .clone()
                    .unwrap_or_else(|| arrow.points.clone()),
            ),
            ..Routed::default()
        };
    }
    let fixed: Vec<FixedSegment> = match &updates.fixed_segments {
        Some(Some(list)) => list.clone(),
        _ => arrow.fixed_segments.clone().unwrap_or_default(),
    };
    let updated: Vec<Pt> = match &updates.points {
        Some(p) if p.len() == 2 => {
            let last = arrow.points.len() - 1;
            arrow
                .points
                .iter()
                .enumerate()
                .map(|(i, &q)| {
                    if i == 0 {
                        p[0]
                    } else if i == last {
                        p[1]
                    } else {
                        q
                    }
                })
                .collect()
        }
        Some(p) => p.clone(),
        None => arrow.points.clone(),
    };
    let start_binding = updates
        .start_binding
        .clone()
        .unwrap_or_else(|| arrow.start_binding.clone());
    let end_binding = updates
        .end_binding
        .clone()
        .unwrap_or_else(|| arrow.end_binding.clone());
    let start_missing = start_binding
        .as_ref()
        .is_some_and(|b| board.bindable(&b.element_id).is_none());
    let end_missing = end_binding
        .as_ref()
        .is_some_and(|b| board.bindable(&b.element_id).is_none());
    let valid = validate_points(&updated);
    let rest_empty = updates.x.is_none()
        && updates.y.is_none()
        && updates.points.is_none()
        && updates.fixed_segments.is_none();
    if ((start_missing || end_missing) && valid) || (rest_empty && (start_missing || end_missing)) {
        return normalize(
            updated
                .iter()
                .map(|p| [arrow.x + p[0], arrow.y + p[1]])
                .collect(),
            arrow.fixed_segments.clone(),
            arrow.start_is_special,
            arrow.end_is_special,
        );
    }

    // 1. Renormalise.
    let falsy = |b: &Option<Option<ElbowBinding>>| !matches!(b, Some(Some(_)));
    if updates.points.is_none()
        && !matches!(updates.fixed_segments, Some(Some(_)))
        && falsy(&updates.start_binding)
        && falsy(&updates.end_binding)
    {
        return segments::renormalize(arrow, board);
    }

    let rebound = Arrow {
        start_binding,
        end_binding,
        ..arrow.clone()
    };
    let e = route::ends(&rebound, board, &updated, options);

    // Routed again with each end leaving its shape outward and nothing fixed — see
    // [`clear_of_shapes`].
    let outward = || {
        let e = route::ends(
            &rebound,
            board,
            &updated,
            &Options {
                leave_outward: true,
                ..*options
            },
        );
        let corners = route::corners_of(arrow.start_binding.is_some(), &e);
        (normalize(corners, None, None, None), e)
    };

    // 2. No fixed segments: route.
    if fixed.is_empty() {
        let corners = route::corners_of(arrow.start_binding.is_some(), &e);
        return clear_of_shapes(normalize(corners, Some(fixed), None, None), &e, outward);
    }
    // 3. A segment released.
    if arrow.fixed_segments.as_ref().map_or(0, Vec::len) > fixed.len() {
        return segments::release(arrow, &fixed, board);
    }
    // 4. A segment moved.
    if updates.points.is_none() {
        return segments::move_segment(
            arrow,
            &fixed,
            e.start_heading,
            e.end_heading,
            e.start_target.as_ref(),
            e.end_target.as_ref(),
        );
    }
    // 5. Resized: taken as given.
    if let Some(Some(list)) = &updates.fixed_segments {
        return Routed {
            x: updates.x,
            y: updates.y,
            points: updates.points.clone(),
            fixed_segments: Some(Some(list.clone())),
            ..Routed::default()
        };
    }
    // 6. An end moved with segments fixed.
    let dragged = segments::drag_endpoint(
        arrow,
        &updated,
        &fixed,
        e.start_heading,
        e.end_heading,
        e.start,
        e.end,
        e.start_target.as_ref(),
        e.end_target.as_ref(),
    );
    clear_of_shapes(dragged, &e, outward)
}

/// The oracle's `routed`, unless it runs through a shape the arrow is bound to and routing
/// again as `outward` does keeps clear of them.
///
/// A divergence, and only where it helps. The oracle picks the side an end leaves by which
/// quarter of its shape's box the end is in, and with segments fixed it redraws only the
/// runs next to each end, square, with nothing in their way considered. Round a shape
/// turned partway — or a diamond with an end on its point, as imported diagrams anchor
/// them — either can send the arrow through its own shape (measured on Excalidraw's router
/// at the pinned SHA: a diamond turned 145° to 225°). The second try leaves each shape
/// outward and lets go of the segments moved by hand, which kept could only be drawn
/// through the shape. Where the shapes overlap, or one holds the other, no route is clear
/// and the oracle's stands.
fn clear_of_shapes<'a>(
    routed: Routed,
    e: &route::Ends<'a>,
    outward: impl FnOnce() -> (Routed, route::Ends<'a>),
) -> Routed {
    let crosses = |routed: &Routed, e: &route::Ends<'_>| {
        [e.start_target.as_ref(), e.end_target.as_ref()]
            .into_iter()
            .flatten()
            .any(|t| runs_through(routed, t))
    };
    if !crosses(&routed, e) {
        return routed;
    }
    let (again, e) = outward();
    if crosses(&again, &e) {
        routed
    } else {
        again
    }
}

/// Whether the route in `routed` runs through `t`, but for its first and last few units:
/// an end anchored on the outline itself, as imported diagrams anchor them, sits a hair
/// inside a rounded corner, and the run to it is not a crossing.
fn runs_through(routed: &Routed, t: &Target) -> bool {
    const ENDS: f64 = 2.0 * snap::BASE_BINDING_GAP;
    let (Some(points), Some(x), Some(y)) = (&routed.points, routed.x, routed.y) else {
        return false;
    };
    let global: Vec<Pt> = points.iter().map(|p| [x + p[0], y + p[1]]).collect();
    let (Some(&first), Some(&last)) = (global.first(), global.last()) else {
        return false;
    };
    global.windows(2).any(|run| {
        let length = outline::distance(run[0], run[1]);
        let steps = (length / 2.0).ceil().max(1.0) as usize;
        (1..steps).any(|i| {
            let t_ = i as f64 / steps as f64;
            let q = [
                run[0][0] + (run[1][0] - run[0][0]) * t_,
                run[0][1] + (run[1][1] - run[0][1]) * t_,
            ];
            outline::distance(q, first) > ENDS
                && outline::distance(q, last) > ENDS
                && outline::contains(t, q)
        })
    })
}

fn apply_binding(element: &mut DrawElement, end: End, binding: Option<ElbowBinding>) {
    set_anchor(
        element,
        end,
        binding.map(|b| Anchor {
            element_id: b.element_id,
            fixed_point: b.fixed_point,
            mode: BindMode::Orbit,
        }),
    );
}

/// The elbow branch of the oracle's `mutateElement`: the change as asked, the angle
/// straightened, then whatever the router made of it written over both.
pub fn mutate(element: &mut DrawElement, board: &Board, updates: Updates, options: &Options) {
    let mut arrow = Arrow::of(element);
    // `updates.x || element.x`: a zero is not a position here either.
    if let Some(x) = updates.x.filter(|x| *x != 0.0 && !x.is_nan()) {
        arrow.x = x;
    }
    if let Some(y) = updates.y.filter(|y| *y != 0.0 && !y.is_nan()) {
        arrow.y = y;
    }
    let routed = update(&arrow, board, &updates, options);
    if let Some(x) = updates.x {
        element.x = x;
    }
    if let Some(y) = updates.y {
        element.y = y;
    }
    if let Some(points) = updates.points {
        element.points = Some(points);
    }
    if let Some(fixed) = updates.fixed_segments {
        element.fixed_segments = fixed;
    }
    if let Some(binding) = updates.start_binding {
        apply_binding(element, End::Start, binding);
    }
    if let Some(binding) = updates.end_binding {
        apply_binding(element, End::End, binding);
    }
    element.angle = 0.0;
    apply(element, routed);
}

/// Writes what the router returned onto `element`.
fn apply(element: &mut DrawElement, routed: Routed) {
    if let Some(x) = routed.x {
        element.x = x;
    }
    if let Some(y) = routed.y {
        element.y = y;
    }
    if let Some(points) = routed.points {
        element.points = Some(points);
    }
    if let Some(fixed) = routed.fixed_segments {
        element.fixed_segments = fixed;
    }
    if let Some(special) = routed.start_is_special {
        element.start_is_special = special;
    }
    if let Some(special) = routed.end_is_special {
        element.end_is_special = special;
    }
    if let Some(width) = routed.width {
        element.width = width;
    }
    if let Some(height) = routed.height {
        element.height = height;
    }
}

/// Where the segment `a`–`b` crosses `shape`'s outline, in the oracle's order —
/// `intersectElementWithLineSegment` with no offset — for callers outside the router.
/// Empty for anything an arrow cannot bind to.
pub fn outline_intersections(shape: &DrawElement, a: Point, b: Point) -> Vec<Point> {
    let Some(target) = Target::of(shape) else {
        return Vec::new();
    };
    outline::intersect(&target, [[a.x, a.y], [b.x, b.y]], 0.0)
        .into_iter()
        .map(|[x, y]| Point { x, y })
        .collect()
}

/// Whether `element` is an elbow arrow.
pub fn is_elbow(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Arrow && element.elbowed == Some(true)
}

/// How round an elbow arrow's corners are drawn: the `16` both of the oracle's callers
/// pass to `generateElbowArrowShape` (`shape.ts@1118751f:648, 917`).
pub const CORNER_RADIUS: f64 = 16.0;

/// The corners `generateElbowArrowShape(points, radius)` rounds
/// (`shape.ts@1118751f:1018-1080`): for each point between the ends, where the run into it
/// stops, the point itself — the quadratic's control — and where the run out of it
/// starts. Each is up to `radius` from the corner, and never past half of either run.
pub fn rounded_corners(points: &[[f64; 2]], radius: f64) -> Vec<[[f64; 2]; 3]> {
    // Beside `point`, `corner` along the run toward `other`.
    let toward = |point: Pt, other: Pt, horizontal: bool, corner: f64| {
        if horizontal {
            if other[0] < point[0] {
                [point[0] - corner, point[1]]
            } else {
                [point[0] + corner, point[1]]
            }
        } else if other[1] < point[1] {
            [point[0], point[1] - corner]
        } else {
            [point[0], point[1] + corner]
        }
    };
    points
        .windows(3)
        .map(|w| {
            let [prev, point, next] = [w[0], w[1], w[2]];
            let corner = outline::js_min(&[
                radius,
                outline::distance(point, next) / 2.0,
                outline::distance(point, prev) / 2.0,
            ]);
            [
                toward(
                    point,
                    prev,
                    heading::heading_for_point_is_horizontal(point, prev),
                    corner,
                ),
                point,
                toward(
                    point,
                    next,
                    heading::heading_for_point_is_horizontal(next, point),
                    corner,
                ),
            ]
        })
        .collect()
}

/// Moves an elbow arrow's ends, as the oracle's `LinearElementEditor.movePoints` does:
/// `start`/`end` are relative to its `x`/`y`, `None` leaves that end where it is. The
/// route follows; while `options.is_dragging`, each end also snaps to the outline under it.
pub fn move_ends(
    element: &mut DrawElement,
    board: &Board,
    start: Option<[f64; 2]>,
    end: Option<[f64; 2]>,
    options: &Options,
) {
    let points = element.points.clone().unwrap_or_default();
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return;
    };
    let updates = Updates {
        points: Some(vec![start.unwrap_or(first), end.unwrap_or(last)]),
        ..Updates::default()
    };
    mutate(element, board, updates, options);
}

/// The anchor an elbow arrow's `end` gets on `shape` where it is now:
/// `calculateFixedPointForElbowArrowBinding`, snapping onto the outline at `zoom`.
pub fn fixed_point_for(
    element: &DrawElement,
    shape: &DrawElement,
    end: End,
    zoom: f64,
    midpoint_snapping: bool,
) -> Option<[f64; 2]> {
    let points = element.points.as_deref().unwrap_or(&[]);
    let local = match end {
        End::Start => points.first(),
        End::End => points.last(),
    }
    .copied()
    .unwrap_or([0.0, 0.0]);
    // In the arrow's own frame, as its route is ([`update`]): the snap onto the outline
    // is the oracle's, with the oracle's distances, for the arrow it is at 100%. The
    // anchor is a ratio of the shape's box, the same in any frame.
    let unit = element.unit();
    if unit != 1.0 {
        let shape = in_frame(shape, [element.x, element.y], unit);
        let target = Target::of(&shape)?;
        return Some(snap::fixed_point_for(
            [local[0] / unit, local[1] / unit],
            points.len(),
            &target,
            zoom * unit,
            true,
            midpoint_snapping,
        ));
    }
    let target = Target::of(shape)?;
    let point = [element.x + local[0], element.y + local[1]];
    Some(snap::fixed_point_for(
        point,
        points.len(),
        &target,
        zoom,
        true,
        midpoint_snapping,
    ))
}

/// Binds `end` of an elbow arrow to `shape` where it is: `bindBindingElement` for an
/// elbow arrow. The route is left for the caller's next move of the ends.
pub fn bind(
    element: &mut DrawElement,
    shape: &DrawElement,
    end: End,
    zoom: f64,
    midpoint_snapping: bool,
) {
    if let Some(fixed_point) = fixed_point_for(element, shape, end, zoom, midpoint_snapping) {
        apply_binding(
            element,
            end,
            Some(ElbowBinding {
                element_id: shape.id.clone(),
                fixed_point,
            }),
        );
    }
}

/// Re-routes an elbow arrow after a shape it is bound to moved or changed size, as the
/// oracle's `updateBoundElements` does: each bound end is put at its anchor and the route
/// follows.
///
/// ponytail: a bound end is put at its anchor, where `updateBoundPoint` would put it where
/// the line between both anchors crosses the outline. The router reads that point only to
/// tell whether it is within 15 of the outline, and an elbow anchor always is — it is
/// snapped a gap out — so the route is the same. Upgrade path: port `updateBoundPoint`
/// if an anchor can ever be set further out.
pub fn reroute(element: &mut DrawElement, board: &Board) {
    let arrow = Arrow::of(element);
    let (Some(&first), Some(&last)) = (arrow.points.first(), arrow.points.last()) else {
        return;
    };
    // `updateBoundPoint` leaves the ends of a just-pressed arrow where they are.
    let pressed = last[0].abs() < 1e-4 && last[1].abs() < 1e-4;
    let at = |binding: &Option<ElbowBinding>, fallback: Pt| match binding {
        _ if pressed => fallback,
        Some(b) => match board.bindable(&b.element_id) {
            Some(t) => {
                let p = snap::global_fixed_point(b.fixed_point, &t);
                [p[0] - arrow.x, p[1] - arrow.y]
            }
            None => fallback,
        },
        None => fallback,
    };
    let start = at(&arrow.start_binding, first);
    let end = at(&arrow.end_binding, last);
    move_ends(element, board, Some(start), Some(end), &Options::default());
}

/// Drags segment `index` (the one ending at point `index`) through `(x, y)`:
/// `LinearElementEditor.moveFixedSegment`. The segment keeps its orientation, so only
/// the coordinate across it moves. Returns the segment's index in the new route, which
/// the rest of the drag goes on moving: the route can gain or lose corners before it.
pub fn move_segment(
    element: &mut DrawElement,
    board: &Board,
    index: usize,
    x: f64,
    y: f64,
) -> Option<usize> {
    let points = element.points.clone().unwrap_or_default();
    if index == 0 || index >= points.len() {
        return None;
    }
    let horizontal = heading::heading_for_point_is_horizontal(points[index], points[index - 1]);
    let mut fixed: Vec<FixedSegment> = element.fixed_segments.clone().unwrap_or_default();
    fixed.retain(|s| s.index != index);
    fixed.push(FixedSegment {
        index,
        start: [
            if horizontal {
                points[index - 1][0]
            } else {
                x - element.x
            },
            if horizontal {
                y - element.y
            } else {
                points[index - 1][1]
            },
        ],
        end: [
            if horizontal {
                points[index][0]
            } else {
                x - element.x
            },
            if horizontal {
                y - element.y
            } else {
                points[index][1]
            },
        ],
    });
    // `Object.values` of an index-keyed record, then sorted by index.
    fixed.sort_by_key(|s| s.index);
    let before = fixed.iter().filter(|s| s.index < index).count();
    let updates = Updates {
        fixed_segments: Some(Some(fixed)),
        ..Updates::default()
    };
    mutate(element, board, updates, &Options::default());
    element
        .fixed_segments
        .as_ref()
        .and_then(|list| list.get(before))
        .map(|s| s.index)
}

/// Lets go of fixed segment `index`: `LinearElementEditor.deleteFixedSegment`. The route
/// between its neighbours is worked out afresh. An arrow with no fixed segments is left as
/// it is: the oracle's update then carries an `undefined`, which routes nothing.
pub fn release_segment(element: &mut DrawElement, board: &Board, index: usize) {
    let Some(list) = element.fixed_segments.clone() else {
        return;
    };
    let fixed = list.into_iter().filter(|s| s.index != index).collect();
    let updates = Updates {
        fixed_segments: Some(Some(fixed)),
        ..Updates::default()
    };
    mutate(element, board, updates, &Options::default());
}

/// Renormalises an elbow arrow — merges the corners a changed route no longer turns at —
/// as the oracle's empty `mutateElement` does after an indirect change.
pub fn renormalize(element: &mut DrawElement, board: &Board) {
    mutate(element, board, Updates::default(), &Options::default());
}

/// The route-and-binding half of `actionChangeArrowType` for one arrow whose type changes
/// to or from elbow (`actionProperties.tsx@1118751f:2062-2213`); its roundness is the
/// caller's. Made elbow, it is laid straight between its two ends, every bound end is
/// anchored again where it snaps onto its shape at `zoom`, and it is routed; its moved
/// segments are forgotten. Made sharp or curved, it is laid straight between its two ends
/// and each bound end is anchored where it is.
pub fn retype(element: &mut DrawElement, elbow: bool, board: &Board, zoom: f64) {
    let world = crate::selection::linear::world_points(element);
    let (Some(&start), Some(&end)) = (world.first(), world.last()) else {
        return;
    };
    if !elbow {
        let was = is_elbow(element);
        element.elbowed = None;
        if was {
            *element = crate::selection::linear::from_world_points(element, &[start, end]);
        }
        for (which, at) in [(End::Start, start), (End::End, end)] {
            let Some(a) = anchor(element, which) else {
                continue;
            };
            if let Some(shape) = board.get(&a.element_id) {
                let fixed_point = crate::scene::binding::fixed_point_at(shape, at);
                set_anchor(
                    element,
                    which,
                    Some(Anchor {
                        fixed_point,
                        mode: BindMode::Orbit,
                        ..a
                    }),
                );
            }
        }
        return;
    }
    element.x = start.x;
    element.y = start.y;
    element.angle = 0.0;
    element.elbowed = Some(true);
    element.fixed_segments = None;
    let points = vec![[0.0, 0.0], [end.x - start.x, end.y - start.y]];
    element.points = Some(points.clone());
    // Each binding keeps its shape and mode, re-anchored — or is dropped with its shape.
    let rebound = |which: End| {
        anchor(element, which).and_then(|a| {
            let shape = board.get(&a.element_id)?;
            let fixed_point = fixed_point_for(element, shape, which, zoom, true)?;
            Some(Anchor { fixed_point, ..a })
        })
    };
    let (start_anchor, end_anchor) = (rebound(End::Start), rebound(End::End));
    let as_binding = |a: &Option<Anchor>| {
        Some(a.as_ref().map(|a| ElbowBinding {
            element_id: a.element_id.clone(),
            fixed_point: a.fixed_point,
        }))
    };
    let updates = Updates {
        points: Some(points),
        start_binding: as_binding(&start_anchor),
        end_binding: as_binding(&end_anchor),
        fixed_segments: Some(None),
        ..Updates::default()
    };
    mutate(element, board, updates, &Options::default());
    // `mutate` writes an elbow binding as orbiting; the oracle's spread keeps the mode.
    set_anchor(element, End::Start, start_anchor);
    set_anchor(element, End::End, end_anchor);
}

/// Binds a new elbow arrow to `start` and `end` and routes it between them: the binding
/// and routing half of the oracle's flowchart `createBindingArrow`
/// (`flowchart.ts@1118751f:310-448`). `arrow` comes with its position and its two points
/// already at the two shapes, and `elbowed` set; `board` is the scene, which need not
/// hold either shape yet.
///
/// Routed twice, as the oracle does: `movePoints` over the scene alone, where a new `end`
/// is not yet — so an arrow that is already straight stays where it was put — then
/// `updateElbowArrowPoints` over the scene with both shapes in it. The second pass starts
/// from where the first left the ends, and an end further than a binding distance from
/// its shape (a turned node's) heads away from the shape's middle rather than out of the
/// side it is beside.
pub fn bind_and_route<'a>(
    arrow: &mut DrawElement,
    start: &'a DrawElement,
    end: &'a DrawElement,
    board: &Board<'a>,
    zoom: f64,
) {
    bind(arrow, start, End::Start, zoom, true);
    bind(arrow, end, End::End, zoom, true);
    move_ends(arrow, board, None, None, &Options::default());
    let updates = Updates {
        points: arrow.points.clone(),
        ..Updates::default()
    };
    mutate(
        arrow,
        &board.with(start).with(end),
        updates,
        &Options::default(),
    );
}

#[cfg(test)]
mod frame {
    use super::*;

    /// Found in review. A shape keeps the scale it has *beside the arrow's* in the arrow's
    /// frame: its corners are rounded by a rule that reads it, and with none a shape made
    /// at 100% had, to an arrow made at 10,000%, corners a hundredth of their size.
    #[test]
    fn a_shape_of_another_scale_keeps_its_own_corners_in_the_arrows_frame() {
        let mut shape = crate::scene::element::create_element_default(
            DrawElementType::Rectangle,
            crate::scene::element::Geometry::default(),
        );
        (shape.width, shape.height) = (200.0, 200.0);
        let local = in_frame(&shape, [0.0, 0.0], 0.01);
        assert_eq!(local.width, 20_000.0);
        assert_eq!(local.unit(), 100.0);
        // And one of the arrow's own scale is, in its frame, a shape with none.
        shape.size_scale = Some(0.01);
        assert_eq!(in_frame(&shape, [0.0, 0.0], 0.01).size_scale, None);
    }
}
