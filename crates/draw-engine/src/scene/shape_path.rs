//! Elements as paths, and paths as elements.
//!
//! [`path_cut`](super::path_cut) knows runs of points in the world and nothing about
//! elements. This is the way in and the way back: what a stroke, line or arrow is as a
//! path ([`path_piece_of`]), and what a piece of one is as an element
//! ([`piece_element`], [`resolve_pieces`]) — what it keeps of the element it was cut
//! from, and what it must let go of.

use crate::camera::Point;
use crate::math::{bezier_point, catmull_rom_cubics, CURVE_TIGHTNESS};
use crate::render::arrowheads::default_arrowhead;
use crate::scene::binding::{set_anchor, End};
use crate::scene::element::{Arrowhead, DrawElement, DrawElementType};
use crate::scene::geometry::{
    distance_to_segment, drawn_path, encloses_its_interior, is_path_a_loop, is_point_based,
    is_transparent, rotation_center,
};
use crate::scene::path_cut::PathPiece;
use crate::selection::linear::{
    from_world_points, path_fraction_at_point, path_point_at_fraction, world_points,
};

/// How many points a span of a curve becomes when the curve is about to be cut.
///
/// A piece of a curve is drawn through its own points, and a curve through fewer points
/// is a different curve: cut one span out of five and what is left sags. Four points a
/// span pin the piece to where the line lay.
///
/// ponytail: the curve through the denser points is not the same curve — it is within a
/// fraction of a unit of it for spans a person drew (`ci_eraser_cut.rs` holds it to one
/// unit), and a cut line has four times the points to edit. Pinning exactly would mean
/// storing the cubics, which a line does not have.
const PINS_PER_SPAN: usize = 4;

/// What cutting means for an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutClass {
    /// A stroke, a line or an arrow: the part under the eraser goes, the rest stays as
    /// pieces of the same kind.
    Path,
}

/// What cutting means for `element`, or `None` when it is not cut at all: a text, an
/// image, a frame — and, until the eraser can carve an area, anything that is one.
///
/// A closed path that paints its inside is an area, not a stroke: cutting its edge would
/// drop the fill, which is not what rubbing a hole in a shape means.
pub fn cut_class(element: &DrawElement) -> Option<CutClass> {
    (is_point_based(element) && !encloses_its_interior(element)).then_some(CutClass::Path)
}

fn turned(points: Vec<[f64; 2]>, element: &DrawElement) -> Vec<Point> {
    if element.angle == 0.0 {
        return points.into_iter().map(|[x, y]| Point { x, y }).collect();
    }
    let centre = rotation_center(element);
    let (sin, cos) = element.angle.sin_cos();
    points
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

/// A curve's points with [`PINS_PER_SPAN`] to a span, all of them on the curve.
fn pinned(points: &[Point]) -> Vec<Point> {
    let flat: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
    let mut dense = Vec::with_capacity((points.len() - 1) * PINS_PER_SPAN + 1);
    dense.push(points[0]);
    for cubic in catmull_rom_cubics(&flat, CURVE_TIGHTNESS) {
        for pin in 1..=PINS_PER_SPAN {
            let [x, y] = bezier_point(&cubic, pin as f64 / PINS_PER_SPAN as f64);
            dense.push(Point { x, y });
        }
    }
    dense
}

/// A stroke, line or arrow as the path it is drawn along, in world space — rotation and
/// all. `None` for anything else, and for one with no points.
///
/// An elbow arrow is its drawn route, round corners included, as plain points: a piece of
/// one is no longer routed (see [`piece_element`]).
pub fn path_piece_of(element: &DrawElement) -> Option<PathPiece> {
    if !is_point_based(element) {
        return None;
    }
    if crate::scene::elbow::is_elbow(element) {
        let route = turned(drawn_path(element), element);
        return (!route.is_empty()).then(|| PathPiece::whole(route, false, false));
    }
    let points = world_points(element);
    if points.is_empty() {
        return None;
    }
    let smooth = element.kind != DrawElementType::Freedraw && element.roundness.is_some();
    let closed = element.is_polygon();
    if smooth && points.len() >= 3 {
        return Some(PathPiece::whole(pinned(&points), true, closed));
    }
    Some(PathPiece::whole(points, smooth, closed))
}

/// A freehand stroke through `world`: its origin at the corner of its points, as a stroke
/// is stored once drawn (`end_freedraw`), and never thinner than one unit either way so
/// a flat stroke still has a box to be found by.
fn stroke_through(source: &DrawElement, world: &[Point]) -> DrawElement {
    let mut next = source.clone();
    let (min_x, min_y, max_x, max_y) = world.iter().fold(
        (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |(min_x, min_y, max_x, max_y), p| {
            (
                min_x.min(p.x),
                min_y.min(p.y),
                max_x.max(p.x),
                max_y.max(p.y),
            )
        },
    );
    next.x = min_x;
    next.y = min_y;
    next.angle = 0.0;
    next.width = (max_x - min_x).max(1.0);
    next.height = (max_y - min_y).max(1.0);
    next.points = Some(world.iter().map(|p| [p.x - min_x, p.y - min_y]).collect());
    next
}

/// `piece` as an element: `source` in every way but its geometry, and what a cut end
/// cannot keep. The id is `source`'s; the caller renames the pieces that are new.
///
/// - **No turn.** The piece's points are where they are in the world, so the turn is in
///   them already (`from_world_points`).
/// - **An elbow is no longer one.** An elbow's corners are worked out from its ends, and
///   a piece has an end in mid-air: routed again, what was left would move.
/// - **A cut end holds nothing and has no head.** A binding belongs to the end that
///   reaches the shape. The head is written `none` rather than cleared, because an arrow
///   whose end head is unset is drawn with one (`default_arrowhead`).
/// - **A loop opened is not a polygon**, and a piece that happens to close on itself does
///   not start painting an inside the line never had.
pub fn piece_element(source: &DrawElement, piece: &PathPiece) -> DrawElement {
    let mut base = source.clone();
    if crate::scene::elbow::is_elbow(&base) {
        base.elbowed = None;
        base.fixed_segments = None;
        base.start_is_special = None;
        base.end_is_special = None;
        base.roundness = None;
    }
    let mut next = if base.kind == DrawElementType::Freedraw {
        stroke_through(&base, &piece.points)
    } else {
        from_world_points(&base, &piece.points)
    };
    if !piece.closed && next.polygon == Some(true) {
        next.polygon = Some(false);
    }
    for (end, name, kept) in [
        (End::Start, "start", piece.has_start),
        (End::End, "end", piece.has_end),
    ] {
        if kept {
            continue;
        }
        set_anchor(&mut next, end, None);
        if default_arrowhead(source, name) != Arrowhead::None {
            match end {
                End::Start => next.start_arrowhead = Some(Arrowhead::None),
                End::End => next.end_arrowhead = Some(Arrowhead::None),
            }
        }
    }
    let closes = next.points.as_deref().is_some_and(is_path_a_loop);
    if next.kind != DrawElementType::Arrow && closes && !is_transparent(&next.background_color) {
        next.background_color = "transparent".into();
    }
    next
}

fn distance_to_path(at: Point, path: &[Point]) -> f64 {
    match path {
        [] => f64::INFINITY,
        [only] => (at.x - only.x).hypot(at.y - only.y),
        _ => path
            .windows(2)
            .map(|w| distance_to_segment(at.x, at.y, w[0].x, w[0].y, w[1].x, w[1].y))
            .fold(f64::INFINITY, f64::min),
    }
}

/// The pieces of `source` as elements, and which of them **is** `source`: the one that
/// keeps its id, and with it whatever names that id.
///
/// The piece under the label, when there is a label — the label names its container, so
/// that is the only piece it can stay on — and it stays where it was on the board, not
/// at the middle of a shorter arrow. Otherwise the longest: the one a person would still
/// call "the line". The rest are new elements, and carry no label.
pub fn resolve_pieces(source: &DrawElement, pieces: &[PathPiece]) -> (Vec<DrawElement>, usize) {
    let mut elements: Vec<DrawElement> = pieces
        .iter()
        .map(|piece| piece_element(source, piece))
        .collect();
    if elements.is_empty() {
        return (elements, 0);
    }
    let label_at = source
        .bound_text_id
        .as_ref()
        .and_then(|_| path_point_at_fraction(source, source.label_fraction().unwrap_or(0.5)));
    let keeper = match label_at {
        Some(at) => pieces
            .iter()
            .map(|piece| distance_to_path(at, &piece.flattened().0))
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(index, _)| index),
        None => {
            pieces
                .iter()
                .map(PathPiece::length)
                .enumerate()
                // The first of the longest, not the last: `max_by` keeps the later of equals.
                .fold((0, f64::NEG_INFINITY), |best, (index, length)| {
                    if length > best.1 {
                        (index, length)
                    } else {
                        best
                    }
                })
                .0
        }
    };
    for (index, element) in elements.iter_mut().enumerate() {
        if index != keeper {
            element.bound_text_id = None;
            element.label_position = None;
        }
    }
    if let Some(at) = label_at {
        let fraction = path_fraction_at_point(&elements[keeper], at);
        elements[keeper].label_position = fraction.or(elements[keeper].label_position);
    }
    (elements, keeper)
}
