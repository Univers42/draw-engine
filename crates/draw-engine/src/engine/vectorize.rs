//! Vectorizing an image already on the board: its trace, put where the image is.
//!
//! Four ways: every traced region as a filled shape ([`DrawEngine::vectorize_to_shapes`]),
//! the trace as one picture ([`DrawEngine::vectorize_to_picture`]), or — from the
//! picture's line plan rather than its regions — **drawn lines**
//! ([`DrawEngine::vectorize_to_lines`]): each mark a freehand stroke of the board's own,
//! as wide at each point as the mark was, over each colour area as a closed filled shape.
//! And for an SVG, which need not be traced at all, **its own shapes**
//! ([`DrawEngine::vectorize_to_own_shapes`]).
//!
//! The trace itself is made elsewhere — by `draw-trace`, in a Web Worker, from the
//! image's pixels — and arrives here as fractions of the traced picture. What is left
//! is everything that depends on the board: where those pixels are drawn (the image's
//! box, mirrored and turned exactly as the painter draws it), what the new elements look
//! like, which group and frame they join, where they sit in the stack, and what is
//! refused. One call is one commit, so one undo takes the whole trace away and gives the
//! original back. See `docs/reference/vectorize.md`.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::engine::DrawEngine;
use crate::freehand::{pressure_for_radius, THINNING};
use crate::scene::binding::release_bindings_to_removed;
use crate::scene::draw_plan::{TraceLines, TracedStroke};
use crate::scene::element::rand_int;
use crate::scene::geometry::{mirror_signs, rotation_center};
use crate::scene::svg_shapes::{with_corners_held, OwnForm, OwnPiece, SvgShapes};
use crate::scene::{
    create_element, default_element_style, local_box, new_element_id, DrawElement, DrawElementType,
    FillStyle, Geometry,
};
use crate::selection::{rotate_point, simplify_path};
use crate::Point;

/// The editable half of a trace, flat, as draw-trace's `TraceSession.rings()` hands it
/// over: typed arrays, not JSON, because a detailed trace is hundreds of thousands of
/// numbers.
///
/// Ring `i` is `lengths[i]` points in colour `colours[i]` (`0xRRGGBB`), taken in turn
/// from `coords` as `x, y` pairs. Rings are in paint order, each closed, any holes
/// already spliced in as zero-width keyholes. A coordinate is a **fraction of the traced
/// picture** — `0, 0` its top-left corner, `1, 1` its bottom-right — so the size it was
/// traced at does not matter here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceRings {
    pub colours: Vec<u32>,
    pub lengths: Vec<u32>,
    pub coords: Vec<f64>,
}

impl TraceRings {
    /// Whether the arrays describe rings at all — the check at the trust boundary.
    fn well_formed(&self) -> bool {
        let points: Option<usize> = self
            .lengths
            .iter()
            .try_fold(0usize, |sum, &n| sum.checked_add(n as usize));
        self.colours.len() == self.lengths.len()
            && points.and_then(|n| n.checked_mul(2)) == Some(self.coords.len())
            && self.colours.iter().all(|&rgb| rgb <= 0x00ff_ffff)
            && self.coords.iter().all(|value| value.is_finite())
    }

    /// Each ring's colour and its `x, y` pairs. Only for a trace that is [`Self::well_formed`].
    fn rings(&self) -> impl Iterator<Item = (u32, &[f64])> {
        let mut at = 0;
        self.colours
            .iter()
            .zip(&self.lengths)
            .map(move |(&rgb, &n)| {
                let end = at + 2 * n as usize;
                let ring = &self.coords[at..end];
                at = end;
                (rgb, ring)
            })
    }
}

/// What the board and the wire accept, handed in by the host from
/// `packages/contract/src/limits.ts` so the numbers exist once.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VectorizeLimits {
    /// Live elements on one board.
    pub max_elements: usize,
    /// Points on one line.
    pub max_points_per_element: usize,
    /// Elements one editable insert may add: past this a board slows for everyone, and
    /// the answer is a coarser trace rather than a slower board.
    pub max_trace_shapes: usize,
    /// Length of one picture's `data:` URL.
    pub max_data_url_length: usize,
    /// Groups one element may be nested in.
    pub max_group_depth: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VectorizeOptions {
    /// Leave the traced image where it was, under its trace. Off by default: a trace is
    /// asked for to replace a picture, and one left behind doubles what the board holds.
    pub keep_original: bool,
    pub limits: VectorizeLimits,
}

/// Why nothing was inserted. Returned rather than raised as a notice, because the dialog
/// that asked is still open and says it there, next to the dial that would fix it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorizeRefusal {
    /// No live image by that id.
    NotAnImage,
    Locked,
    /// Someone else has it selected.
    Held,
    /// The trace has nothing in it to insert.
    Empty,
    /// Not what draw-trace produces: lengths that do not add up to the coordinates, a
    /// number that is not finite, a colour that is not one.
    Malformed,
    TooManyShapes,
    BoardFull,
    /// The picture is not a base64 SVG `data:` URL.
    NotAPicture,
    TooLarge,
}

impl VectorizeRefusal {
    /// The name the host reads — `VectorizeRefusal` in `engine/src/vectorize.ts`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotAnImage => "not-an-image",
            Self::Locked => "locked",
            Self::Held => "held",
            Self::Empty => "empty",
            Self::Malformed => "malformed",
            Self::TooManyShapes => "too-many-shapes",
            Self::BoardFull => "board-full",
            Self::NotAPicture => "not-a-picture",
            Self::TooLarge => "too-large",
        }
    }
}

/// A freehand loop's colour is laid along a curve through its points simplified to three
/// quarters of a unit (`render/shape.rs` › `cornered_fill`): the line over it hides that
/// when it is at least this wide.
const LINE_HIDES_ITS_FILL: f64 = 1.5;

/// Hundredths of a unit: finer than any zoom shows, and it keeps a trace of thousands of
/// rings from spending most of its bytes on digits that mean nothing.
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// From the traced picture to the board, the way the painter draws the image: scaled to
/// its box, mirrored by the sign of its extent, turned about its centre.
///
/// `T(centre) · R(angle) · S(mirror) · T(−local centre)`, as `wasm/paint.rs`'s
/// `element_matrix`, after scaling the trace's fractions up to the box.
struct ImageMapping {
    scale: (f64, f64),
    half: (f64, f64),
    mirror: (f64, f64),
    angle: f64,
    centre: Point,
}

impl ImageMapping {
    fn new(image: &DrawElement) -> Self {
        let (w, h) = (image.width.abs(), image.height.abs());
        Self {
            scale: (w, h),
            half: (w / 2.0, h / 2.0),
            mirror: mirror_signs(image),
            angle: image.angle,
            centre: rotation_center(image),
        }
    }

    fn map(&self, u: f64, v: f64) -> Point {
        let lx = (u * self.scale.0 - self.half.0) * self.mirror.0;
        let ly = (v * self.scale.1 - self.half.1) * self.mirror.1;
        let turned = rotate_point(lx, ly, self.angle);
        Point {
            x: round2(self.centre.x + turned.x),
            y: round2(self.centre.y + turned.y),
        }
    }
}

/// The groups of its own each of `pieces` keeps, **innermost first** as an element has
/// them, at most `deepest` of them: those that tell some of what they are in from the rest.
fn kept_groups(pieces: &[OwnPiece], deepest: usize) -> Vec<Vec<String>> {
    // How many pieces are in each group, a group being its whole way in from the outside.
    let mut held: HashMap<&[u32], usize> = HashMap::new();
    for piece in pieces {
        for depth in 1..=piece.groups.len() {
            *held.entry(&piece.groups[..depth]).or_default() += 1;
        }
    }
    let mut ids: HashMap<&[u32], String> = HashMap::new();
    pieces
        .iter()
        .map(|piece| {
            let mut around = pieces.len();
            let mut kept: Vec<String> = Vec::new();
            for depth in 1..=piece.groups.len() {
                let way = &piece.groups[..depth];
                let holds = held[way];
                if holds >= 2 && holds < around && kept.len() < deepest {
                    kept.push(ids.entry(way).or_insert_with(new_element_id).clone());
                    around = holds;
                }
            }
            kept.reverse();
            kept
        })
        .collect()
}

/// One ring on the board, closed, without repeated points, within the point cap —
/// `None` when nothing with an inside is left of it.
fn board_ring(flat: &[f64], mapping: &ImageMapping, max_points: usize) -> Option<Vec<Point>> {
    let mut ring: Vec<Point> = Vec::with_capacity(flat.len() / 2 + 1);
    for &[u, v] in flat.as_chunks::<2>().0 {
        let p = mapping.map(u, v);
        if ring.last() != Some(&p) {
            ring.push(p);
        }
    }
    let first = *ring.first()?;
    if ring.last() != Some(&first) {
        ring.push(first);
    }
    // draw-trace fits every ring under the cap before it splices holes in, which is the
    // order that keeps a keyhole zero-width. This is the guard for a payload from
    // anywhere else: simplified rather than refused, and the ends stay where they are.
    let mut tolerance = 0.1;
    while ring.len() > max_points {
        ring = simplify_path(&ring, tolerance);
        tolerance *= 2.0;
    }
    // Three corners and the point that closes them.
    (ring.len() >= 4).then_some(ring)
}

impl DrawEngine {
    /// Replaces an image with its trace as editable shapes: one filled, closed line per
    /// ring, grouped, directly above the image, selected.
    ///
    /// Returns the new elements' ids in paint order.
    pub fn vectorize_to_shapes(
        &mut self,
        image_id: &str,
        trace: &TraceRings,
        options: VectorizeOptions,
    ) -> Result<Vec<String>, VectorizeRefusal> {
        let image = self.vectorizable(image_id)?;
        let limits = options.limits;
        if trace.lengths.len() > limits.max_trace_shapes {
            return Err(VectorizeRefusal::TooManyShapes);
        }
        if !trace.well_formed() {
            return Err(VectorizeRefusal::Malformed);
        }

        let mapping = ImageMapping::new(&image);
        // One group of its own, so the trace moves as the picture did and a double-click
        // gets at one region — inside whatever groups the image was already in, unless
        // that is as deep as groups go.
        let mut group_ids = image.group_ids.clone();
        if group_ids.len() < limits.max_group_depth {
            group_ids.insert(0, new_element_id());
        }
        let lines: Vec<DrawElement> = trace
            .rings()
            .filter_map(|(rgb, ring)| {
                let points = board_ring(ring, &mapping, limits.max_points_per_element)?;
                Some(self.trace_line(&points, rgb, &image, &group_ids))
            })
            .collect();
        if lines.is_empty() {
            return Err(VectorizeRefusal::Empty);
        }
        self.check_room(lines.len(), options)?;

        let ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
        for line in lines {
            self.scene.put(line);
        }
        self.commit_trace(&image.id, &ids, options.keep_original);
        Ok(ids)
    }

    /// Replaces an image with its **drawn lines**: what its line plan found in it
    /// (`scene/draw_plan.rs` › `TraceLines`), as things of the board's own.
    ///
    /// - Each mark is a **freehand stroke** along its middle, as wide at each point as
    ///   the mark was measured there: its `strokeWidth` is the widest it gets, and its
    ///   `pressures` say the rest (`freehand.rs` › `pressure_for_radius`). So it has
    ///   round ends and no taper, a joint can be put on it and the eraser cuts it.
    /// - Each colour area is a **closed filled shape**, as a traced region is
    ///   ([`Self::trace_line`]).
    /// - They are stacked **object by object, in the plan's order**, each object's areas
    ///   under its lines — so drawn in a scene, the picture is drawn a thing at a time,
    ///   each thing's colour first and its lines over it. Colour first because the stack
    ///   is the order things are drawn in, and a colour laid after its line would cover
    ///   it.
    /// - What the picture is **drawn on**, when the plan says that is not white paper —
    ///   a dark board, a coloured tile — is one more closed filled shape under all of
    ///   them ([`TraceLines::ground`]).
    /// - All of it is one new group, directly above the image, selected; one step.
    ///
    /// Returns the new elements' ids in paint order.
    pub fn vectorize_to_lines(
        &mut self,
        image_id: &str,
        lines: &TraceLines,
        options: VectorizeOptions,
    ) -> Result<Vec<String>, VectorizeRefusal> {
        let image = self.vectorizable(image_id)?;
        let limits = options.limits;
        let shapes = lines.stroke_lengths.len()
            + lines.area_lengths.len()
            + usize::from(!lines.ground.is_empty());
        if shapes > limits.max_trace_shapes {
            return Err(VectorizeRefusal::TooManyShapes);
        }
        if !lines.well_formed() {
            return Err(VectorizeRefusal::Malformed);
        }
        let mapping = ImageMapping::new(&image);
        // A width of the picture as it was read, in units of the board: what a mark's
        // half-width is a fraction of. The mean of the two ways the box may have been
        // pulled, so a line is as wide as it looked whichever way that was.
        let unit = (image.width * image.height).abs().sqrt() * lines.aspect.sqrt();
        let mut group_ids = image.group_ids.clone();
        if group_ids.len() < limits.max_group_depth {
            group_ids.insert(0, new_element_id());
        }
        let mut made: Vec<DrawElement> = Vec::new();
        for (strokes, areas) in lines.objects() {
            for area in areas {
                if let Some(points) = board_ring(
                    area.ring.as_flattened(),
                    &mapping,
                    limits.max_points_per_element,
                ) {
                    made.push(self.trace_line(&points, area.rgb, &image, &group_ids));
                }
            }
            for stroke in strokes {
                made.extend(self.traced_stroke(
                    &stroke,
                    &mapping,
                    unit,
                    &image,
                    &group_ids,
                    limits.max_points_per_element,
                ));
            }
        }
        if made.is_empty() {
            return Err(VectorizeRefusal::Empty);
        }
        // What the picture is drawn on, when that is not the board's own white, goes
        // under everything drawn on it: white chalk without its board is white on white.
        // It is no mark, so a picture that is nothing else is still nothing.
        if let Some(points) = lines.ground().and_then(|ground| {
            board_ring(
                ground.ring.as_flattened(),
                &mapping,
                limits.max_points_per_element,
            )
            .map(|points| (points, ground.rgb))
        }) {
            made.insert(0, self.trace_line(&points.0, points.1, &image, &group_ids));
        }
        self.check_room(made.len(), options)?;

        let ids: Vec<String> = made.iter().map(|element| element.id.clone()).collect();
        for element in made {
            self.scene.put(element);
        }
        self.commit_trace(&image.id, &ids, options.keep_original);
        Ok(ids)
    }

    /// One mark of a picture as a freehand stroke that carries its own width — `None`
    /// for a mark with no point to it.
    fn traced_stroke(
        &self,
        stroke: &TracedStroke<'_>,
        mapping: &ImageMapping,
        unit: f64,
        image: &DrawElement,
        group_ids: &[String],
        max_points: usize,
    ) -> Option<DrawElement> {
        let mut points: Vec<Point> = Vec::with_capacity(stroke.points.len());
        let mut halves: Vec<f64> = Vec::with_capacity(stroke.points.len());
        for &[u, v, half] in stroke.points {
            let at = mapping.map(u, v);
            let half = half.max(0.0) * unit;
            if points.last() == Some(&at) {
                // Two samples on one spot: one point, as wide as the wider.
                if let Some(last) = halves.last_mut() {
                    *last = last.max(half);
                }
            } else {
                points.push(at);
                halves.push(half);
            }
        }
        let first = *points.first()?;
        if points.len() == 1 {
            // A dot: two points half a unit apart, which is what a dot is to a stroke
            // with round ends (`docs/reference/drawing.md`).
            points.push(Point {
                x: first.x + 0.5,
                y: first.y,
            });
            halves.push(halves[0]);
        }
        let most = max_points.max(2);
        if points.len() > most {
            // Every so-manieth point, its ends kept: a line this long is this finely
            // sampled nowhere a person would see. The last is one of the `most`, which
            // leaves one fewer to step to.
            let last = points.len() - 1;
            let step = last.div_ceil(most - 1);
            let keep = |index: &usize| index.is_multiple_of(step) || *index == last;
            points = (0..=last).filter(keep).map(|index| points[index]).collect();
            halves = (0..=last).filter(keep).map(|index| halves[index]).collect();
        }
        // As wide as the widest it gets; every other place is said by how hard the pen
        // pressed there. Never under a hair, so a mark that measured as nothing is seen.
        let width = round2((2.0 * halves.iter().copied().fold(0.0, f64::max)).max(0.2));
        let pressures: Vec<f64> = halves
            .iter()
            .map(|half| (pressure_for_radius(width, *half, THINNING) * 1000.0).round() / 1000.0)
            .collect();

        // Kept by the corner of its box, as `end_freedraw` keeps one drawn by hand.
        let corner = points.iter().fold(first, |corner, p| Point {
            x: corner.x.min(p.x),
            y: corner.y.min(p.y),
        });
        let mut line = create_element(
            DrawElementType::Freedraw,
            Geometry {
                x: corner.x,
                y: corner.y,
                width: 0.0,
                height: 0.0,
            },
            default_element_style(),
            self.now_ms,
        );
        line.points = Some(
            points
                .iter()
                .map(|p| [round2(p.x - corner.x), round2(p.y - corner.y)])
                .collect(),
        );
        let span = local_box(&line);
        line.width = span.width;
        line.height = span.height;
        line.pressures = Some(pressures);
        line.stroke_color = format!("#{:06x}", stroke.rgb);
        line.background_color = "transparent".into();
        line.stroke_width = width;
        line.roughness = 0.0;
        line.roundness = None;
        line.opacity = image.opacity;
        line.group_ids = group_ids.to_vec();
        line.frame_id = image.frame_id.clone();
        Some(line)
    }

    /// Replaces an SVG picture with **its own shapes** (`scene/svg_shapes.rs`), as things
    /// of the board's own, where the picture shows them. Nothing is traced.
    ///
    /// - A line is a **freehand stroke of one width**: every point pressed as hard as a
    ///   pen presses, which is exactly `strokeWidth` from end to end, round at its ends.
    /// - A colour is a **closed filled shape**. With a line round it, it is that line, its
    ///   ends together and coloured in: one thing to pick up, and one to change. Under a
    ///   line too thin to hide how such a colour is laid
    ///   ([`LINE_HIDES_ITS_FILL`]) it is the two, one over the other.
    /// - A **broken line** is its dashes, each a stroke, in a group of their own: a
    ///   freehand stroke has no dashes, and the board's own are of one length whatever the
    ///   picture's were.
    /// - Its groups are kept, inside one new group for the whole of it. One that holds a
    ///   single thing, or everything its own group holds, says nothing and is left out.
    /// - Bottom first, in the document's order; directly above the image, selected; one
    ///   step.
    ///
    /// Returns the new elements' ids in paint order.
    pub fn vectorize_to_own_shapes(
        &mut self,
        image_id: &str,
        shapes: &SvgShapes,
        options: VectorizeOptions,
    ) -> Result<Vec<String>, VectorizeRefusal> {
        let image = self.vectorizable(image_id)?;
        let limits = options.limits;
        let Some(aspect) = shapes.aspect() else {
            return Err(VectorizeRefusal::Malformed);
        };
        // A colour this cannot read would be put on the board as another.
        if !shapes.colours_read() {
            return Err(VectorizeRefusal::Malformed);
        }
        let Some(pieces) = shapes.pieces_up_to(limits.max_trace_shapes) else {
            return Err(VectorizeRefusal::TooManyShapes);
        };
        let mapping = ImageMapping::new(&image);
        // A width of the picture in units of the board, as `vectorize_to_lines` has it.
        let unit = (image.width * image.height).abs().sqrt() * aspect.sqrt();
        let mut outer = image.group_ids.clone();
        if outer.len() < limits.max_group_depth {
            outer.insert(0, new_element_id());
        }
        let groups = kept_groups(&pieces, limits.max_group_depth - outer.len());
        let made: Vec<DrawElement> = pieces
            .iter()
            .zip(groups)
            .flat_map(|(piece, inner)| {
                let group_ids: Vec<String> = inner.into_iter().chain(outer.clone()).collect();
                let mut made = self.own_piece(piece, &mapping, unit, &image, &group_ids, limits);
                for element in &mut made {
                    element.opacity = round2(image.opacity * piece.alpha);
                }
                made
            })
            .collect();
        if made.is_empty() {
            return Err(VectorizeRefusal::Empty);
        }
        // A colour under a line too thin to hide it is two things.
        if made.len() > limits.max_trace_shapes {
            return Err(VectorizeRefusal::TooManyShapes);
        }
        self.check_room(made.len(), options)?;

        let ids: Vec<String> = made.iter().map(|element| element.id.clone()).collect();
        for element in made {
            self.scene.put(element);
        }
        self.commit_trace(&image.id, &ids, options.keep_original);
        Ok(ids)
    }

    /// One of an SVG's own shapes as what it is on the board, bottom first — nothing, when
    /// nothing is left of it there.
    fn own_piece(
        &self,
        piece: &OwnPiece,
        mapping: &ImageMapping,
        unit: f64,
        image: &DrawElement,
        group_ids: &[String],
        limits: VectorizeLimits,
    ) -> Vec<DrawElement> {
        let most = limits.max_points_per_element;
        let stroke = |points: &[[f64; 2]], rgb: u32, width: f64| {
            // Its corners are held in widths of the picture both ways: a fraction of the
            // height is not as long as one of the width.
            let aspect = unit / (image.width * image.height).abs().sqrt();
            let aspect = aspect * aspect;
            let square: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1] / aspect]).collect();
            let traced: Vec<[f64; 3]> = with_corners_held(&square, width)
                .iter()
                .map(|p| [p[0], p[1] * aspect, width / 2.0])
                .collect();
            let points = &traced;
            self.traced_stroke(
                &TracedStroke { rgb, points },
                mapping,
                unit,
                image,
                group_ids,
                most,
            )
        };
        match &piece.form {
            OwnForm::Area { ring, rgb, line } => {
                let line = line.and_then(|(rgb, width)| stroke(ring, rgb, width));
                match line {
                    Some(mut line) if line.stroke_width >= LINE_HIDES_ITS_FILL => {
                        line.background_color = format!("#{rgb:06x}");
                        line.fill_style = FillStyle::Solid;
                        vec![line]
                    }
                    line => board_ring(ring.as_flattened(), mapping, most)
                        .map(|points| self.trace_line(&points, *rgb, image, group_ids))
                        .into_iter()
                        .chain(line)
                        .collect(),
                }
            }
            OwnForm::Stroke { points, rgb, width } => {
                stroke(points, *rgb, *width).into_iter().collect()
            }
        }
    }

    /// Replaces an image with its trace as one picture: an SVG in the same box, mirror
    /// and turn, which stays sharp however far it is zoomed.
    pub fn vectorize_to_picture(
        &mut self,
        image_id: &str,
        data_url: &str,
        options: VectorizeOptions,
    ) -> Result<String, VectorizeRefusal> {
        let image = self.vectorizable(image_id)?;
        // Base64, as the contract's `dataUrl` pattern requires: a `;utf8,` SVG would be
        // accepted here and refused by every save after.
        if !data_url.starts_with("data:image/svg+xml;base64,") {
            return Err(VectorizeRefusal::NotAPicture);
        }
        if data_url.len() > options.limits.max_data_url_length {
            return Err(VectorizeRefusal::TooLarge);
        }
        self.check_room(1, options)?;

        // Everything the image was — box, mirror, turn, opacity, group, frame — as a new
        // element, because a new picture under an old id would reach a peer that has the
        // old picture cached against that id and be drawn as the raster it replaced.
        let mut picture = image.clone();
        picture.id = new_element_id();
        picture.data_url = Some(data_url.into());
        // How the old one is drawn in was read off its pixels; the new one has paths.
        picture.draw_plan = None;
        picture.version = 1;
        picture.version_nonce = rand_int();
        picture.updated = self.now_ms;
        let id = picture.id.clone();
        self.scene.put(picture);
        self.commit_trace(&image.id, std::slice::from_ref(&id), options.keep_original);
        Ok(id)
    }

    /// The image by that id, if it may be replaced by its trace.
    fn vectorizable(&self, image_id: &str) -> Result<DrawElement, VectorizeRefusal> {
        let image = self
            .scene
            .get(image_id)
            .filter(|el| el.kind == DrawElementType::Image && !el.is_deleted)
            .ok_or(VectorizeRefusal::NotAnImage)?;
        if image.locked() {
            return Err(VectorizeRefusal::Locked);
        }
        if self.untouchable(image) {
            return Err(VectorizeRefusal::Held);
        }
        Ok(image.clone())
    }

    /// Whether the board has room for `adding` more, counting the image that goes.
    fn check_room(&self, adding: usize, options: VectorizeOptions) -> Result<(), VectorizeRefusal> {
        let live = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted)
            .count();
        let leaving = usize::from(!options.keep_original);
        if live - leaving + adding > options.limits.max_elements {
            return Err(VectorizeRefusal::BoardFull);
        }
        Ok(())
    }

    /// One traced region as the element a bucket fill makes (`bucket.rs`'s
    /// `fill_element`): a closed line with a solid background and nothing else.
    ///
    /// **No stroke**, and not for looks alone. The trace's regions are stacked — each
    /// colour is painted over the ones below it rather than cut out of them — so the
    /// edges are already where the colours meet. A stroke would widen every region by
    /// half its width, eating into the one above, and draw along each keyhole's bridge,
    /// where a hole was spliced in as a zero-width cut. The SVG vtracer writes has none
    /// either, so the two insert modes look alike.
    fn trace_line(
        &self,
        ring: &[Point],
        rgb: u32,
        image: &DrawElement,
        group_ids: &[String],
    ) -> DrawElement {
        // Anchored on its first point, as a line is (`points[0] == [0, 0]`).
        let origin = ring[0];
        let points: Vec<[f64; 2]> = ring
            .iter()
            .map(|p| [round2(p.x - origin.x), round2(p.y - origin.y)])
            .collect();
        let mut line = create_element(
            DrawElementType::Line,
            Geometry {
                x: origin.x,
                y: origin.y,
                width: 0.0,
                height: 0.0,
            },
            default_element_style(),
            self.now_ms,
        );
        line.points = Some(points);
        // The span the points cover, for everything that cannot read them — the API's
        // bounds mirror frames thumbnails with it.
        let span = local_box(&line);
        line.width = span.width;
        line.height = span.height;
        line.background_color = format!("#{rgb:06x}");
        line.fill_style = FillStyle::Solid;
        line.stroke_color = "transparent".into();
        line.stroke_width = 1.0;
        line.roughness = 0.0;
        line.roundness = None;
        line.opacity = image.opacity;
        line.group_ids = group_ids.to_vec();
        line.frame_id = image.frame_id.clone();
        line
    }

    /// The part both modes share: directly above the image, the image gone unless kept,
    /// the trace selected — all one step of history.
    ///
    /// The image going is a delete, so it takes the arrows bound to it with it: they are
    /// let go, exactly as the Delete key and the eraser let them go, and **not** moved to
    /// the trace's new ids. The oracle does the same on a deletion — nothing
    /// `fixBindingsAfterDeletion` reaches rewrites a bound id
    /// (`binding.ts@1118751f:2569`) — and where it does substitute an `elementId`
    /// (`fixDuplicatedBindingsAfterDuplication`, `:2256-2281`) the shape was copied too.
    /// A vectorize is not a duplication: the arrow
    /// is not part of what was replaced. See `docs/reference/binding.md` › When the shape
    /// is deleted. With `keep_original` the image is still on the board under its own id,
    /// so every binding on it is still good and is left alone.
    fn commit_trace(&mut self, image_id: &str, ids: &[String], keep_original: bool) {
        self.scene.place_above(ids, image_id);
        if !keep_original {
            release_bindings_to_removed(&mut self.scene, &HashSet::from([image_id.to_string()]));
            self.scene.remove(image_id, self.now_ms);
        }
        self.set_selection(ids.to_vec());
        // It arrives when the picture did, whatever she has drawn since (`pieces.rs`).
        for id in ids {
            self.made_from(id, super::pieces::MadeFrom::With(image_id.to_owned()));
        }
        // In the picture's frame, and in its place, which `place_above` has given it: not
        // judged where it lies, which is across the frame's edge if the picture was.
        self.push_history_keeping_frames(ids);
        self.request_draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_that_do_not_add_up_are_malformed() {
        let square = vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0];
        let good = TraceRings {
            colours: vec![0xc83c3c],
            lengths: vec![4],
            coords: square.clone(),
        };
        assert!(good.well_formed());
        assert_eq!(
            good.rings().collect::<Vec<_>>(),
            vec![(0xc83c3c, &square[..])]
        );
        let short = TraceRings {
            lengths: vec![5],
            ..good.clone()
        };
        let uncoloured = TraceRings {
            colours: Vec::new(),
            ..good.clone()
        };
        let alpha = TraceRings {
            colours: vec![0x01c8_3c3c],
            ..good.clone()
        };
        let overflowing = TraceRings {
            colours: vec![0, 0],
            lengths: vec![u32::MAX, u32::MAX],
            coords: Vec::new(),
        };
        let mut nan = good.clone();
        nan.coords[2] = f64::NAN;
        for bad in [short, uncoloured, alpha, overflowing, nan] {
            assert!(!bad.well_formed(), "{bad:?}");
        }
    }

    #[test]
    fn a_ring_that_collapses_to_a_point_is_dropped() {
        let image = crate::create_element_default(
            DrawElementType::Image,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        );
        // A thousandth of a one-unit image: this ring rounds to a single point.
        let mapping = ImageMapping::new(&image);
        assert_eq!(
            board_ring(
                &[0.0, 0.0, 0.001, 0.0, 0.001, 0.001, 0.0, 0.0],
                &mapping,
                10_000
            ),
            None
        );
    }
}
