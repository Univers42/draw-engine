use crate::camera::Point;
use crate::engine::types::Notice;
use crate::engine::DrawEngine;
use crate::scene::is_transparent;
use crate::scene::{
    bump_version, compute_bucket_fill, create_element_default, is_bucket_fill_compatible,
    is_restylable_fill, polygon_includes_point, BucketFill, BucketFillFailure, BucketFillOptions,
    DrawElement, DrawElementType, FillStyle, Geometry, Placement, BUCKET_FILL_WIDE_GAP,
    BUCKET_FILL_WIDE_GAP_LIMIT, BUCKET_FILL_WIDE_GAP_ON_SCREEN,
};

impl DrawEngine {
    /// Fill the region under a click.
    ///
    /// Returns `Ok(id)` with the element that now paints the region — a fresh polygon, or
    /// an existing one recoloured in place when the same region is clicked twice. The
    /// geometry is entirely `scene::bucket_fill`'s; this is only the part that turns a
    /// polygon into an element and puts it in the right place in the stack.
    ///
    /// `Held`, and nothing painted, where that element is there already and someone else
    /// in the room holds it. New paint is not laid over it instead: it would hide what they
    /// are working on, and stay behind when they move it.
    pub fn bucket_fill_at(&mut self, sx: f64, sy: f64) -> Result<String, BucketFillFailure> {
        let point = self.screen_to_world(sx, sy);
        let options = BucketFillOptions {
            wide_gap: self.wide_gap(),
            ..Default::default()
        };

        let live: Vec<DrawElement> = self
            .scene
            .ordered_cloned()
            .into_iter()
            .filter(|e| !e.is_deleted && !e.is_underlay())
            .collect();
        let refs: Vec<&DrawElement> = live.iter().collect();
        let found = compute_bucket_fill(point, &refs, &options);
        if !found.as_ref().is_ok_and(|fill| !fill.is_paper) {
            if let Some(paint) = paint_still_whole(point, &live, &options) {
                return self.recolour(paint);
            }
        }
        let fill = found?;

        // The region is exactly some shape's own inside: colour that shape rather than
        // laying a separate polygon over it. See `colour_the_shape_itself`.
        if let Some(id) = self.shape_to_colour(&fill, &live) {
            if self.is_held(&id) {
                return Err(BucketFillFailure::Held);
            }
            return Ok(self.colour_the_shape_itself(&id));
        }

        // Clicking a region that is already painted recolours that paint rather than
        // stacking an identical polygon on top of it — otherwise every click leaves
        // another invisible element behind and the scene grows without bound.
        if let Some(existing) = live
            .iter()
            .rev()
            .find(|e| is_restylable_fill(e, &fill.scene_points))
        {
            return self.recolour(existing);
        }

        let element = self.fill_element(&fill);
        let id = element.id.clone();
        self.scene.put(element);
        self.place_fill(&id, &fill);
        self.arrives_with_its_lines(&id, &fill);
        // After the scene is final, never before. `push_history` both snapshots and tells
        // the host what changed, so calling it first published the scene *without* the
        // fill in it — the paint appeared on the canvas, the autosaver was handed a scene
        // that did not contain it, and the fill was gone on the next load. It also left
        // the history top one state behind, so an undo went back too far.
        self.push_history();
        // A gap she could see was closed to make this region, so she is told: the bucket
        // guessed. Only here, where new paint is laid. Recolouring paint that is already
        // there closes nothing new, and that gap was said when the paint was laid.
        if fill.closed_gap > options.gap_tolerance {
            self.events.notice = Some(Notice::FillClosedAGap);
        }
        // Deliberately nothing selected. The tool stays active so that regions can be
        // painted one after another, and a selection left on the last one puts handles
        // over the paint, takes the next Delete, and keeps the overlay non-empty so every
        // frame has to be composited again. Excalidraw leaves nothing selected for the
        // same reason (`App.bucketFill.ts@1118751f:281-284`).
        //
        // This used to select the fill, and that was load-bearing for the wrong reason:
        // the style panel offered nothing while the bucket was the active tool, so the
        // selection was the only thing that brought the colour swatches back — *after*
        // the first fill had already been painted in a colour nobody chose.
        self.request_draw();
        Ok(id)
    }

    /// Give paint that is already there the next style's colour, unless someone else in the
    /// room holds it.
    fn recolour(&mut self, paint: &DrawElement) -> Result<String, BucketFillFailure> {
        if self.is_held(&paint.id) {
            return Err(BucketFillFailure::Held);
        }
        let mut next = paint.clone();
        let style = self.get_next_style();
        next.background_color = fill_color(&style.background_color);
        next.fill_style = paint_fill_style(style.fill_style);
        let id = next.id.clone();
        self.scene.put(bump_version(next, self.now_ms));
        self.push_history();
        self.request_draw();
        Ok(id)
    }

    /// The widest gap the bucket closes at this zoom, in world px.
    ///
    /// [`BUCKET_FILL_WIDE_GAP`] units, or [`BUCKET_FILL_WIDE_GAP_ON_SCREEN`] screen pixels
    /// when that is more, and never over [`BUCKET_FILL_WIDE_GAP_LIMIT`]. Zoomed out, a gap
    /// of 24 units is a pixel or two and she did not leave it on purpose; zoomed in, a gap
    /// stays a gap however large it looks, because the drawing is the same drawing.
    ///
    /// A fresh design, 2026-12-29, beyond Excalidraw, whose tolerance has "no
    /// zoom-dependent tuning" (`packages/element/src/bucketFill.ts@1118751f:92-99`).
    fn wide_gap(&self) -> f64 {
        let zoom = self.camera.scale.max(f64::EPSILON);
        (BUCKET_FILL_WIDE_GAP_ON_SCREEN / zoom)
            .clamp(BUCKET_FILL_WIDE_GAP, BUCKET_FILL_WIDE_GAP_LIMIT)
    }

    /// The shape whose own background *is* this region, if there is one.
    ///
    /// Three things have to hold. There must be an owner — a closed element the click
    /// landed inside. Nothing else may bound the region: a wall from any other element
    /// means the face is some sub-region, and no shape's background is a sub-region of
    /// itself. And the owner must be able to carry a background at all; a frame is a
    /// container with a fixed look, so filling one still makes paint.
    ///
    /// An island counts as a boundary, which is what keeps a ring with a hole in it on
    /// the polygon path — a background fills a shape solid and has no way to leave a hole.
    fn shape_to_colour(&self, fill: &BucketFill, live: &[DrawElement]) -> Option<String> {
        if !fill.boundary_element_ids.is_empty() {
            return None;
        }
        let id = fill.owner_id.as_ref()?;
        let owner = live.iter().find(|e| &e.id == id)?;
        crate::scene::has_background(owner.kind).then(|| owner.id.clone())
    }

    /// Paint a shape's own background, which is what "fill this shape" means.
    ///
    /// A deliberate divergence from Excalidraw, taken on instruction after the previous
    /// behaviour was reported three times. Upstream the bucket always inserts a polygon,
    /// even for a plain rectangle — `isBucketFillCompatible` rejects a rectangle outright
    /// — so the paint is an independent element with no back-reference to the shape it
    /// was traced from. Move the shape and the colour stays behind: a block sitting where
    /// the shape used to be, with square corners where the shape's were round, because
    /// the ring is a trace of the outline rather than the outline itself.
    ///
    /// That is defensible for a region that is not a shape, and indefensible for one that
    /// is. Written onto the shape, the colour moves, resizes, rotates and rounds with it,
    /// because it *is* the shape. Everything a background cannot express — a sub-region
    /// cut by a line, an overlap, a ring with a hole, a region walled in by loose strokes
    /// — still becomes a polygon, and that is most of what the tool is for.
    fn colour_the_shape_itself(&mut self, id: &str) -> String {
        let style = self.get_next_style();
        if let Some(mut shape) = self.scene.get(id).cloned() {
            shape.background_color = fill_color(&style.background_color);
            shape.fill_style = self.bucket_fill_style();
            self.scene.put(bump_version(shape, self.now_ms));
            self.push_history();
            self.request_draw();
        }
        id.to_string()
    }

    /// Turn the computed polygon into a line element carrying the region as its points.
    ///
    /// A line rather than a new element type on purpose: a closed line with a background
    /// and no stroke already renders as exactly this, so the fill moves, scales, exports
    /// and serialises like anything else on the board, with no schema change and nothing
    /// for another frontend to special-case.
    fn fill_element(&self, fill: &BucketFill) -> DrawElement {
        // The origin is the ring's *first* point and deliberately not its top-left corner:
        // a point-based element is anchored so that `points[0]` is `[0, 0]`, so the rest
        // of the ring may well be negative. Excalidraw anchors it the same way and does
        // not normalise either (`App.bucketFill.ts@1118751f:216-222`).
        let origin = fill.scene_points[0];
        let points: Vec<[f64; 2]> = fill
            .scene_points
            .iter()
            .map(|p| [p.x - origin.x, p.y - origin.y])
            .collect();
        // The extent the ring actually spans. This used to be hard-coded to zero, and the
        // engine did not notice because `local_box` derives a point-based element's box
        // from its points and ignores these two numbers — but everything that cannot see
        // the points has only these to go on. The API has no WASM, so its bounds mirror
        // read a fill as a zero-area box and framed board thumbnails on it.
        let (width, height) = span_of(&points);
        let mut element = create_element_default(
            DrawElementType::Line,
            Geometry {
                x: origin.x,
                y: origin.y,
                width,
                height,
            },
        );
        element.points = Some(points);
        // A closed ring is exactly the shape `polygon: true` names — and, now that the
        // toggle exists, `is_bucket_fill_compatible` requires it explicitly rather than
        // inferring "paint" from the ring's geometry alone.
        element.polygon = Some(true);
        let style = self.get_next_style();
        element.background_color = fill_color(&style.background_color);
        element.fill_style = paint_fill_style(style.fill_style);
        // No stroke: the region is bounded by strokes that are already there, and drawing
        // another one along the ring would double every line it was derived from.
        element.stroke_color = "transparent".into();
        // Sharp corners. Every vertex of this ring is a real junction between two strokes
        // that were traced to find it, so rounding them pulls the paint away from the
        // outline it was derived from — visibly, at exactly the corners the eye checks.
        //
        // It also decides how the renderer builds the shape: with a roundness a line is
        // drawn as a curve, and rough has no pattern fill for a curve at all.
        element.roundness = None;
        // Paint follows the region it was traced from, exactly. Roughness would wobble the
        // ring away from the strokes that bound it, at precisely the edges the eye checks,
        // and the ring is already a faithful trace of those strokes.
        // `App.bucketFill.ts@1118751f:245-265` sets the same.
        element.roughness = 0.0;
        element.stroke_width = 1.0;
        self.inherit_belonging(&mut element, fill);
        element
    }

    /// The two things a fill inherits from what it was painted inside.
    ///
    /// Nothing links a fill back to the shape it was traced from — no back-reference, no
    /// marker — because a region is frequently not a shape at all: the overlap of two
    /// rectangles, an area walled in by four loose lines, a ring with a hole through it.
    /// None of those can be written as some element's background, so the paint has to be
    /// its own element and moving the shape leaves it behind. That is the design, here
    /// and upstream.
    ///
    /// Frame and group are the exceptions, and they are *membership* rather than a link:
    /// the paint joins whatever its region already belonged to. That is what makes a fill
    /// travel with a frame that is dragged, and with a group that is moved — without it,
    /// paint inside a frame is abandoned the instant the frame moves, which reads as the
    /// colour coming unstuck from the drawing. Excalidraw inherits these two and nothing
    /// else (`App.bucketFill.ts@1118751f:227-243`).
    fn inherit_belonging(&self, element: &mut DrawElement, fill: &BucketFill) {
        if let Some(owner) = fill.owner_id.as_ref().and_then(|id| self.scene.get(id)) {
            // A frame is a container, so paint filling one belongs *inside* it rather
            // than beside it. Anything else passes on the frame it is itself in.
            element.frame_id = if crate::scene::is_frame(owner) {
                Some(owner.id.clone())
            } else {
                owner.frame_id.clone()
            };
            element.group_ids = owner.group_ids.clone();
            return;
        }

        // No owner: the region is held up by loose walls, so it belongs wherever *all* of
        // them agree it does. Anything less than unanimous means there is no one place
        // the region sits, and guessing would drag a stranger's shape along with the
        // paint every time the group moved.
        // Only the groups *every* wall agrees on. Anything less than unanimous means
        // there is no one place the region sits, and guessing would drag a stranger's
        // shape along with the paint every time the group moved.
        element.group_ids = shared_groups_among(
            fill.boundary_element_ids
                .iter()
                .map(|id| self.scene.get(id).map(|el| el.group_ids.as_slice())),
        );
        // The frame is asked of the finished ring rather than of the walls, because a
        // frame holds whatever is drawn within its bounds — which is the same question
        // asked of every other element the moment it is created.
        element.frame_id = crate::scene::frame_for_element(self.scene.iter_ordered(), element);
    }

    /// The fill style a bucket lays down.
    ///
    /// Solid unless someone actually chose otherwise. A bucket means paint, and taking the
    /// merged style at face value gave a click a shape crosshatched in faint diagonal lines
    /// with white between them, which reads as the tool having half worked — it did, while
    /// the default fill style was hachure. Caught by looking at the screen: a pixel probe in
    /// the middle of a "filled" shape came back white, because it landed in a gap.
    ///
    /// The *raw* patch is what distinguishes the two cases. `get_next_style` merges over
    /// the defaults, so by the time it is read "nobody chose" and "somebody chose
    /// hachure" look identical; the patch still has `None` for the first. So an explicit
    /// choice is honoured — the Fill style row exists to be used — and an absent one
    /// becomes solid rather than inheriting a default meant for drawing shapes.
    fn bucket_fill_style(&self) -> FillStyle {
        self.next_style.fill_style.unwrap_or(FillStyle::Solid)
    }

    /// Say why a click painted nothing — when it is worth saying.
    ///
    /// A click on bare canvas is deliberately silent, and so is one whose fallback search
    /// found nothing: aiming at empty space is not a mistake worth interrupting someone
    /// over, and a tool that complains every time the pointer slips is one people stop
    /// reading. Excalidraw draws the line in the same place (`App.bucketFill.ts@1118751f:197`).
    ///
    /// Everything else means the person aimed at something and it did not work, which is
    /// the case where silence reads as a broken tool.
    pub(crate) fn report_fill_failure(&mut self, failure: BucketFillFailure) {
        self.events.notice = match failure {
            BucketFillFailure::NoOwner => None,
            BucketFillFailure::TooComplex => Some(Notice::FillRegionTooComplex),
            // She aimed at a shape and its gap is one she can see. Told what to do about
            // it, which "no enclosed region" does not.
            BucketFillFailure::Leaking => Some(Notice::FillRegionOpen),
            // Whose it is, and that it can be coloured once they let go.
            BucketFillFailure::Held => Some(Notice::FillHeld),
            // All three mean the same thing to the person clicking: there is no region
            // here to paint. Which stage refused is a fact about the algorithm.
            BucketFillFailure::OpenRegion
            | BucketFillFailure::TooSmall
            | BucketFillFailure::InvalidPolygon => Some(Notice::FillRegionNotClosed),
        };
    }

    /// The colour comes with its lines, whenever she lays it: it is of the piece
    /// (`pieces.rs`) of the last of them to appear, since until then the region is not
    /// there to be coloured. The hat, whose brim lies on the face, comes with the hat.
    ///
    /// Of the lines **round** it, not of what stands in it: the eyes are drawn on a face
    /// that is coloured already. Nothing to say when only its scene's frame is round it.
    ///
    /// ponytail: what stands in it is told by its box, clear of the region's on every side.
    /// A line across a corner of a large region counts as in it, and the colour then comes
    /// with the rest of the outline, before that line.
    fn arrives_with_its_lines(&mut self, id: &str, fill: &BucketFill) {
        let ring: Vec<[f64; 2]> = fill.scene_points.iter().map(|p| [p.x, p.y]).collect();
        let [min_x, min_y, max_x, max_y] = crate::freehand::points_bounds(&ring);
        let stands_in_it = |element: &DrawElement| {
            let own = crate::scene::element_rotated_bounds(element);
            let clear = crate::scene::BUCKET_FILL_COVER_MARGIN + element.stroke_width;
            own.min_x > min_x + clear
                && own.min_y > min_y + clear
                && own.max_x < max_x - clear
                && own.max_y < max_y - clear
        };
        let last = fill
            .boundary_element_ids
            .iter()
            .chain(&fill.owner_id)
            .filter_map(|id| self.scene.get(id))
            .filter(|element| !crate::scene::is_frame(element) && !stands_in_it(element))
            .map(|element| (element.enter.as_ref().and_then(|enter| enter.at), element))
            .reduce(|last, next| if next.0 > last.0 { next } else { last })
            .map(|(_, element)| element.id.clone());
        if let Some(line) = last {
            self.made_from(id, super::pieces::MadeFrom::With(line));
        }
    }

    /// Move the new fill to where the geometry said it belongs in the stack.
    fn place_fill(&mut self, id: &str, fill: &BucketFill) {
        let mut order = self.scene.ordered_cloned();
        let Some(from) = order.iter().position(|e| e.id == id) else {
            return;
        };
        let element = order.remove(from);
        let Some(anchor) = order.iter().position(|e| e.id == fill.insertion.element_id) else {
            // The anchor is gone, which should not happen — a face always has
            // contributors. Leave the fill on top rather than dropping it.
            order.push(element);
            self.scene.set_order(order);
            return;
        };
        let target = match fill.insertion.placement {
            Placement::Above => anchor + 1,
            Placement::Below => anchor,
        };
        order.insert(target.min(order.len()), element);
        self.scene.set_order(order);
    }
}

/// The paint under the click, when nothing has parted it since it was laid.
///
/// Asked only when lines do not close a region here: they close none, or the click reads as
/// the scene's own paper. The paint may have been laid zoomed out, where wider gaps are
/// closed ([`DrawEngine::wide_gap`]), and at 100 % the same click then said the shape was
/// open, or laid a second fill over the whole scene.
///
/// So the paint's own edge is taken for a wall. Undivided, the region under the click is
/// then the paint itself, however it came to be closed; with a line drawn across it since,
/// or a shape drawn over it, it is something smaller and the paint is left alone.
///
/// Our own, 2026-12-30: Excalidraw closes the same gaps at every zoom, so it never meets
/// this (`packages/element/src/bucketFill.ts@1118751f:92-99`).
fn paint_still_whole<'a>(
    point: Point,
    live: &'a [DrawElement],
    options: &BucketFillOptions,
) -> Option<&'a DrawElement> {
    let index = live.iter().rposition(|e| {
        is_bucket_fill_compatible(e)
            && polygon_includes_point(point, &crate::selection::linear::world_points(e))
    })?;
    let paint = &live[index];
    let mut outlined = paint.clone();
    outlined.stroke_color = "#000000".into();
    let refs: Vec<&DrawElement> = live
        .iter()
        .enumerate()
        .map(|(i, e)| if i == index { &outlined } else { e })
        .collect();
    let region = compute_bucket_fill(point, &refs, options).ok()?;
    is_restylable_fill(paint, &region.scene_points).then_some(paint)
}

/// The fill style a bucket actually paints with.
///
/// A bucket is paint. A hatched one would leave the region looking half-filled, which is
/// never what the tool is for, so hachure and cross-hatch become solid whatever the
/// current style says.
///
/// Shared by both paths on purpose. This rule used to be spelled out only where a fill is
/// created, and the restyle branch assigned the raw style instead — and since the default
/// style *is* hachure, a second click on a painted region turned its paint into a
/// pattern-filled curve, which rough has no implementation for. The module aborted and
/// the board stopped responding until the page was reloaded.
fn paint_fill_style(style: FillStyle) -> FillStyle {
    match style {
        FillStyle::Hachure | FillStyle::CrossHatch => FillStyle::Solid,
        other => other,
    }
}

/// The one value every item agrees on, or `None`.
///
/// Unanimity rather than a majority or a first-wins: the question is "is there a single
/// place this region sits", and anything short of every wall saying the same place means
/// there is not one.
/// The groups every wall agrees on, in the order the first wall lists them.
///
/// An intersection rather than a common prefix: walls at different depths of the same
/// nesting share their outer groups while differing on the inner ones, and the paint
/// belongs to exactly the levels they all sit inside. A wall that is not in the scene at
/// all yields nothing, because "all of them agree" cannot be true of a set with a hole in
/// it.
///
/// Order is taken from the first wall, which keeps the innermost-first convention the
/// rest of the engine relies on.
fn shared_groups_among<'a>(values: impl IntoIterator<Item = Option<&'a [String]>>) -> Vec<String> {
    let mut items = values.into_iter();
    let Some(Some(first)) = items.next() else {
        return Vec::new();
    };
    let mut shared: Vec<String> = first.to_vec();
    for value in items {
        let Some(groups) = value else {
            return Vec::new();
        };
        shared.retain(|id| groups.contains(id));
        if shared.is_empty() {
            break;
        }
    }
    shared
}

/// The box a ring of points spans, as a width and a height.
///
/// Signed extents are not a thing here: a ring has no drag direction to remember, so the
/// span is always positive and `normalize_rect` has nothing to undo.
fn span_of(points: &[[f64; 2]]) -> (f64, f64) {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    if !min_x.is_finite() {
        return (0.0, 0.0);
    }
    (max_x - min_x, max_y - min_y)
}

/// Default paint for the bucket, for when nothing else is chosen.
///
/// Excalidraw's green swatch, which is what their bucket falls back to when the shared
/// background colour is transparent (`App.bucketFill.ts@1118751f:293-300`) — not the first swatch
/// in the picker, which is what this used to be.
pub const DEFAULT_BUCKET_FILL_COLOR: &str = "#b2f2bb";

/// The colour a fill should actually paint with.
///
/// The current background is used when there is one, but it starts out transparent — and
/// a bucket that produces invisible paint reads as a tool that silently did nothing. The
/// element is there, selected, and undoable; it just cannot be seen, which is the worst
/// of the available failures.
fn fill_color(background: &str) -> String {
    if is_transparent(background) {
        DEFAULT_BUCKET_FILL_COLOR.to_string()
    } else {
        background.to_string()
    }
}
