//! Elements as paths, and paths as elements.
//!
//! [`path_cut`](super::path_cut) knows runs of points in the world and nothing about
//! elements. This is the way in and the way back: what a stroke, line or arrow is as a
//! path ([`path_piece_of`]), what a shape's outline is as paths ([`outline_pieces`]), and
//! what a piece of either is as an element ([`piece_element`], [`resolve_pieces`]) — what
//! it keeps of the element it was cut from, and what it must let go of.

use crate::camera::Point;
use crate::math::{bezier_point, catmull_rom_cubics, CURVE_TIGHTNESS};
use crate::render::arrowheads::default_arrowhead;
use crate::render::outline::{element_outline, Outline};
use crate::scene::binding::{set_anchor, End};
use crate::scene::clip::{keyholed, unkeyholed, Region};
use crate::scene::element::{Arrowhead, DrawElement, DrawElementType};
use crate::scene::geometry::{
    distance_to_segment, drawn_path, encloses_its_interior, is_path_a_loop, is_point_based,
    is_transparent, mirror_signs, rotation_center,
};
use crate::scene::path_cut::{nearest_on, pressure_at, PathPiece};
use crate::scene::rig::{carry_places, Cut};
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

/// The most points the eraser will give one element it writes. Under the ten thousand a
/// host allows any element (`MAX_POINTS_PER_ELEMENT`, in the host repository's contract),
/// with room for the bridges a fill's holes are joined by: an element past the host's
/// number is a scene the server will not save.
///
/// ponytail: a number of this engine's own, set below the host's rather than handed in
/// by it. A host with a lower cap is not known here; the one host there is has ten
/// thousand.
pub const MAX_PIECE_POINTS: usize = 8_000;

/// What cutting means for an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutClass {
    /// A stroke, a line or an arrow: the part under the eraser goes, the rest stays as
    /// pieces of the same kind.
    Path,
    /// A shape that is only its outline — a rectangle, ellipse, diamond or figure with no
    /// fill. The outline is cut as strokes are, and what is left of the shape is lines: a
    /// rectangle cannot have a gap in it.
    Outline,
    /// Something that paints its inside: a filled shape, or a closed line or stroke with
    /// a background. What is under the eraser is taken out of the *area* — a notch, a
    /// hole, or a cut in two — and what is left is filled as it was.
    Area,
}

/// What cutting means for `element`, or `None` when it is not cut at all: a text, an
/// image, a frame, a note.
///
/// A closed path or a shape that paints its inside is an area, not a stroke: cutting
/// only its edge would drop the fill, which is not what rubbing a hole in a shape means.
pub fn cut_class(element: &DrawElement) -> Option<CutClass> {
    if is_point_based(element) {
        return Some(if encloses_its_interior(element) {
            CutClass::Area
        } else {
            CutClass::Path
        });
    }
    let shape = matches!(
        element.kind,
        DrawElementType::Rectangle
            | DrawElementType::Diamond
            | DrawElementType::Ellipse
            | DrawElementType::Figure
    );
    shape.then(|| {
        if is_transparent(&element.background_color) {
            CutClass::Outline
        } else {
            CutClass::Area
        }
    })
}

/// Whether `element`'s stroke is ink: a colour, and a width.
pub fn has_visible_stroke(element: &DrawElement) -> bool {
    element.stroke_width > 0.0 && !is_transparent(&element.stroke_color)
}

/// What `element` is as strokes in the world: one for a stroke, line or arrow, and one
/// for each run of a shape's outline. For an area, only the strokes drawn *inside* its
/// silhouette (a cylinder's rim) — the silhouette itself is its [`regions_of`]. Empty for
/// what is not cut.
pub fn pieces_of(element: &DrawElement) -> Vec<PathPiece> {
    match cut_class(element) {
        Some(CutClass::Path) => path_piece_of(element).into_iter().collect(),
        Some(CutClass::Outline) => outline_pieces(element),
        Some(CutClass::Area) if !is_point_based(element) && has_visible_stroke(element) => {
            outline_pieces(element)
                .into_iter()
                .filter(|piece| !piece.closed)
                .collect()
        }
        Some(CutClass::Area) | None => Vec::new(),
    }
}

/// The area `element` paints, in the world: the silhouette of a filled shape, or the loop
/// of a filled line or stroke — as it is drawn, so a curve is its chords. Empty for what
/// is not an area.
///
/// A fill stored with its holes on bridges (`bucket_fill.rs`, `vectorize.rs`) comes back
/// with the holes off them, as holes ([`unkeyholed`]).
pub fn regions_of(element: &DrawElement) -> Vec<Region> {
    if cut_class(element) != Some(CutClass::Area) {
        return Vec::new();
    }
    let ring = if is_point_based(element) {
        path_piece_of(element).map(|path| path.flattened().0)
    } else {
        outline_pieces(element)
            .into_iter()
            .find(|piece| piece.closed)
            .map(|path| path.flattened().0)
    };
    ring.map(unkeyholed)
        .filter(|region| region.outer.len() >= 3)
        .map(|region| vec![region])
        .unwrap_or_default()
}

/// How many chords stand in for each curve of an outline — a rounded corner.
///
/// ponytail: a round corner becomes this many straight chords, and what is left of a
/// rounded shape is a line with sharp joints between them. At a corner radius of 32 a
/// chord strays 0.15 units from the arc; and a sketchy line draws each short chord as
/// its own stroke, so the corners of a cut shape are rougher than the shape's were.
const CHORDS_PER_CORNER: usize = 8;

/// How many points an ellipse's outline is drawn through, as a curved line.
///
/// ponytail: the curve through 32 points of an ellipse is within a thousandth of its
/// radius of it — a fifth of a unit on an ellipse 400 across.
const ELLIPSE_POINTS: usize = 32;

/// The value a rounded line carries. Only its presence is read (`drawn_path`).
const ROUND: f64 = 8.0;

/// A shape's outline as paths in the world, mirror and turn included: one closed run for
/// the silhouette, and one open run for each stroke drawn inside it (a cylinder's rim).
///
/// From the outline the painter traces (`render/outline.rs`), not the coarser one the hit
/// test walks: this one has the round corners.
pub fn outline_pieces(element: &DrawElement) -> Vec<PathPiece> {
    let (sx, sy) = mirror_signs(element);
    let place = |local: Vec<[f64; 2]>| {
        let world = local
            .into_iter()
            .map(|[u, v]| [element.x + sx * u, element.y + sy * v])
            .collect();
        turned(world, element)
    };
    match element_outline(element) {
        Some(Outline::Ellipse { w, h }) => {
            let (rx, ry) = (w / 2.0, h / 2.0);
            let ring = (0..=ELLIPSE_POINTS)
                .map(|i| {
                    // The last point is the first again, exactly: a loop.
                    let turn = (i % ELLIPSE_POINTS) as f64 / ELLIPSE_POINTS as f64;
                    let angle = turn * std::f64::consts::TAU;
                    [rx + rx * angle.cos(), ry + ry * angle.sin()]
                })
                .collect();
            vec![PathPiece::whole(place(ring), true, true)]
        }
        Some(Outline::Path(segments)) => runs_of(&segments)
            .into_iter()
            .map(|(run, closed)| PathPiece::whole(place(run), false, closed))
            .collect(),
        Some(Outline::Freehand) | None => Vec::new(),
    }
}

/// The runs of a traced outline, each as its points and whether it closes on itself.
fn runs_of(segments: &[draw_rough::renderer::Segment]) -> Vec<(Vec<[f64; 2]>, bool)> {
    use draw_rough::renderer::Segment;
    let mut runs: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
    for segment in segments {
        match *segment {
            Segment::MoveTo(at) => runs.push((vec![at], false)),
            Segment::LineTo(to) => {
                if let Some((run, _)) = runs.last_mut() {
                    run.push(to);
                }
            }
            Segment::CurveTo([x1, y1, x2, y2, x, y]) => {
                if let Some((run, _)) = runs.last_mut() {
                    let Some(&from) = run.last() else { continue };
                    let cubic = [from, [x1, y1], [x2, y2], [x, y]];
                    run.extend((1..=CHORDS_PER_CORNER).map(|chord| {
                        bezier_point(&cubic, chord as f64 / CHORDS_PER_CORNER as f64)
                    }));
                }
            }
            Segment::Close => {
                if let Some((run, closed)) = runs.last_mut() {
                    if let (Some(&first), Some(&last)) = (run.first(), run.last()) {
                        if first != last {
                            run.push(first);
                        }
                        *closed = true;
                    }
                }
            }
        }
    }
    runs.retain(|(run, _)| run.len() >= 2);
    runs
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
    // Pinned, unless pinning would make it more than an element may hold: a curve of
    // thousands of points is cut as it is, and its pieces sag a little where a span was
    // cut — the lesser harm beside a scene that cannot be saved.
    let pinned_count = points.len().saturating_sub(1) * PINS_PER_SPAN + 1;
    if smooth && points.len() >= 3 && pinned_count <= MAX_PIECE_POINTS {
        return Some(PathPiece::whole(pinned(&points), true, closed));
    }
    // A stroke that carries its own width is cut with it: every piece keeps, point for
    // point, how hard the pen pressed.
    let whole = PathPiece::whole(points, smooth, closed);
    Some(match element.pressed() {
        Some(pressures) => whole.pressed(pressures),
        None => whole,
    })
}

/// How hard the pen pressed at each of `world`, read off `source`: a stroke that carries
/// its own width, and places in the world that are on it or beside it. Each takes the
/// pressure of the place on the stroke nearest to it. `None` for a source that carries
/// none.
///
/// For what is left of a stroke's **area** when the eraser has carved it
/// ([`area_elements`]): its edge is a new run of points, part of it along the stroke and
/// part along the eraser's ring, and no point of it is one the stroke had.
///
/// ponytail: nearest, not "the same place along the line". Where a stroke crosses itself
/// a point of the edge takes the pressure of whichever pass is first found, and the edge
/// the eraser made takes the pressure of the stroke where the ring left it. A step in
/// width there is the worst of it, on an edge that was never drawn.
fn pressures_along(source: &DrawElement, world: &[Point]) -> Option<Vec<f64>> {
    let pressures = source.pressed()?;
    let path = world_points(source);
    if path.len() != pressures.len() {
        return None;
    }
    Some(
        world
            .iter()
            .map(|at| pressure_at(pressures, nearest_on(&path, *at).0))
            .collect(),
    )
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
/// - **A piece of a shape is a line.** With the shape's look, and none of what only a
///   shape has: no figure, no label (a line cannot hold one — the caller frees it).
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
    if !is_point_based(&base) {
        base.kind = DrawElementType::Line;
        base.figure = None;
        base.bound_text_id = None;
        base.roundness = piece.smooth.then_some(ROUND);
        base.polygon = piece.closed.then_some(true);
    }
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
    // How hard the pen pressed goes with the points, one for one — or not at all: a
    // piece is never left with the pressures of the stroke it was cut from.
    let in_step = next.kind == DrawElementType::Freedraw
        && !piece.pressures.is_empty()
        && piece.pressures.len() == piece.points.len();
    next.pressures = in_step.then(|| piece.pressures.clone());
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
    settle_places(source, &mut next, piece.has_start, piece.has_end);
    next
}

/// Gives `next`, a piece of `source`, what `source` keeps in its own coordinates beside
/// its points (`scene/rig.rs` › `Places`): its joint **where it is in the world** — a
/// piece has an origin of its own, and the joint's numbers are not the same place from
/// there — and, of the samples past a cut, those past an end the piece still has. An end
/// this cut made is an end: nothing is past it.
fn settle_places(source: &DrawElement, next: &mut DrawElement, has_start: bool, has_end: bool) {
    carry_places(source, next, |place| place);
    next.cut = next.cut.take().and_then(|cut| {
        Cut {
            before: cut.before.filter(|_| has_start),
            after: cut.after.filter(|_| has_end),
            before_pressures: cut.before_pressures.filter(|_| has_start),
            after_pressures: cut.after_pressures.filter(|_| has_end),
        }
        .normalized()
    });
}

/// `source` as a closed path through `ring`, with nothing a shape has that a path does
/// not. The ring is closed here: its first point again at its end.
fn loop_through(source: &DrawElement, ring: &[Point]) -> DrawElement {
    let mut closed = ring.to_vec();
    closed.push(ring[0]);
    let mut base = source.clone();
    if !is_point_based(&base) {
        base.kind = DrawElementType::Line;
        base.figure = None;
    }
    base.bound_text_id = None;
    // The ring is the outline as drawn, chord by chord: a curve through its corners
    // would bow every one of them.
    base.roundness = None;
    let mut next = if base.kind == DrawElementType::Freedraw {
        stroke_through(&base, &closed)
    } else {
        from_world_points(&base, &closed)
    };
    // A new run of points: each is pressed as the stroke was nearest to it, or the
    // stroke's pressures would be left on points they were never for.
    next.pressures = (next.kind == DrawElementType::Freedraw)
        .then(|| pressures_along(source, &closed))
        .flatten();
    if next.kind == DrawElementType::Line {
        next.polygon = Some(true);
    }
    // A loop has no end for anything to be past.
    settle_places(source, &mut next, false, false);
    next
}

/// What is left of an area, as elements: for each region its fill, and — when the fill
/// could not carry it — its stroke. The first element of the first region is the one the
/// caller lets keep `source`'s id; regions come largest first.
///
/// **One element where one will do.** A region with no hole is a closed path with the
/// source's fill and stroke: the edge the eraser made is stroked like the rest, as the
/// edge of a shape is.
///
/// **A hole needs more.** A fill with a hole is one ring with the hole on a bridge
/// (`keyholed`), which fills correctly and would *stroke* the bridge — a line from the
/// outline to the hole that nobody drew. So when the stroke is ink, the fill is written
/// without one, and each ring of the region is stroked by a closed line of its own; the
/// lot is one group, so it still moves as the shape it was.
///
/// ponytail: the rings are polygons. A carved ellipse or rounded shape keeps the chords
/// its outline was flattened to, and its sketchy stroke is drawn chord by chord.
pub fn area_elements(source: &DrawElement, regions: &[Region]) -> Vec<DrawElement> {
    let mut ordered: Vec<&Region> = regions.iter().collect();
    ordered.sort_by(|a, b| b.area().total_cmp(&a.area()));
    let stroked = has_visible_stroke(source);
    let mut elements = Vec::new();
    for region in ordered {
        if region.holes.is_empty() {
            elements.push(loop_through(source, &region.outer));
            continue;
        }
        let mut fill = loop_through(source, &keyholed(region));
        if !stroked {
            elements.push(fill);
            continue;
        }
        let together = crate::scene::element::new_element_id();
        fill.stroke_color = "transparent".into();
        fill.group_ids.insert(0, together.clone());
        elements.push(fill);
        for ring in std::iter::once(&region.outer).chain(&region.holes) {
            let mut edge = loop_through(source, ring);
            edge.background_color = "transparent".into();
            edge.group_ids.insert(0, together.clone());
            elements.push(edge);
        }
    }
    elements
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
    // Only a line or an arrow carries its label along itself. A shape's label is inside
    // it, and what is left of a shape cannot hold one.
    let label_at = source
        .bound_text_id
        .as_ref()
        .filter(|_| is_point_based(source))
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
