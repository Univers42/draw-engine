use std::collections::HashMap;

use draw_rough::ops::{Op, OpSetKind};
use draw_rough::{Drawable, Options as RoughOptions};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, Path2d};

use crate::engine::{PaintView, Painter};
use crate::freehand::{Beyond, Ink, Pressed};
use crate::interaction::Axis;
use crate::render::arrowheads::{
    arrowhead_dotted_dash, arrowhead_drawable, arrowhead_shapes, curve_path_ops,
    ArrowheadPrimitive, FillRole, Position,
};
use crate::render::cache::{shape_fingerprint, ShapeCache};
use crate::render::default_arrowhead;
use crate::render::ink::{restyle, stroke_is_painted, PaintedFor};
use crate::render::kept_paths::{Kept, PathRoom};
use crate::render::opts::{dash_array, generate_rough_options};
use crate::render::path_data::uncovered_clips;
use crate::render::reveal::{
    brush_sweeps, ease_out, fill_box, laying_in, laying_in_by_pen, outline_progress, partial_lines,
    partial_outline, partial_outline_by_pen, partial_points, partial_pressures, partial_text,
    picture_uncovered, picture_uncovered_by_pen, placed, pop_scale, scratch_marks, scribble,
    sketch_so_far, travels, uncovers, wipe_clip, Placed, Uncovered,
};
use crate::render::scroll::{chrome_digest, device_bounds, intersects_any, layer_key};
use crate::scene::element::StrokeStyle;
use crate::scene::motion::{element_matrix, mul};
use crate::scene::playback::{EnterKind, Reveal};
use crate::scene::ready::PictureState;
use crate::scene::{DrawElement, DrawElementType};
use crate::selection::{selection_corners_padded, selection_handles, HandleKind};

pub struct CanvasPainter<'a> {
    pub ctx: &'a CanvasRenderingContext2d,
    /// Whether the last picture had everything that is kept painted again.
    pub whole: bool,
    /// Whether the exact picture is still being painted, a part a frame, and the next frame
    /// is owed for it (`render/append.rs` › `Slices`).
    pub unfinished: bool,
}

thread_local! {
    /// Rough geometry, kept between frames.
    ///
    /// A thread-local rather than a field on the engine because the painter is
    /// constructed fresh each frame behind the `Painter` trait, and the cache must not
    /// be. WASM is single-threaded, so this is safe; it is the one piece of global
    /// state in the renderer and it holds nothing but derived data, so dropping it at
    /// any moment is correct, just slower.
    static SHAPES: std::cell::RefCell<ShapeCache> = std::cell::RefCell::new(ShapeCache::new());

    /// Decoded images, by the id of the element that shows them.
    ///
    /// Decoding happens once and is reused for every frame afterwards. Without this the
    /// painter would hand the canvas a fresh `HTMLImageElement` sixty times a second and
    /// the browser would decode the same megabyte over and over.
    ///
    /// By id, not by the URL itself: that hashed the whole URL — megabytes — for every
    /// image in every frame that painted it, which is every frame while anything near it
    /// moves. An element's picture does not change once it has one; the length is there
    /// to notice if it ever did.
    static IMAGES: std::cell::RefCell<HashMap<String, Picture>> =
        std::cell::RefCell::new(HashMap::new());
}

/// A picture handed to the browser.
struct Picture {
    /// The length of the `data:` URL it was made from.
    len: usize,
    image: web_sys::HtmlImageElement,
    /// Whether the browser gave it up. `complete` does not say: it is true of a picture
    /// that could not be read as well, and such a one paints nothing. Nor is it read off
    /// `naturalWidth`, which a browser may leave at 0 for a sound SVG that says no size.
    broken: std::rc::Rc<std::cell::Cell<bool>>,
    /// What the browser calls when the picture is there, and when it is given up. Owned
    /// here, and not handed to JavaScript as `Closure::once_into_js` does: such a closure
    /// holds itself until it is called, and of these two only ever one is — so every
    /// picture decoded left the other behind for the life of the page, its function and
    /// its place in the reference table with it.
    _heard: [wasm_bindgen::closure::Closure<dyn FnMut()>; 2],
}

impl Drop for Picture {
    /// Its handlers go with it, so the image must not call them: one let go of while it was
    /// still decoding has nobody waiting for it.
    fn drop(&mut self) {
        self.image.set_onload(None);
        self.image.set_onerror(None);
    }
}

impl Picture {
    fn state(&self) -> PictureState {
        if self.broken.get() {
            PictureState::Broken
        } else if self.image.complete() {
            PictureState::Ready
        } else {
            PictureState::Loading
        }
    }

    /// The picture, when it is there to be painted.
    fn ready(&self) -> Option<web_sys::HtmlImageElement> {
        (self.state() == PictureState::Ready).then(|| self.image.clone())
    }
}

/// The decoded picture of an image element, if it is ready yet.
///
/// Decoding is asynchronous even for a `data:` URL, so the first frame after an image is
/// inserted usually has nothing to draw. Rather than leave a hole until something else
/// happens to repaint, loading throws away the cached static layer and asks for another
/// frame.
///
/// Both halves are needed. Asking for a frame alone stopped working when the static
/// layer started being reused between frames: that layer is keyed by the scene revision,
/// which a decode does not change, so the "repaint" was served from the layer painted
/// *before* the image existed and the placeholder stayed on screen until something
/// unrelated edited the scene. Loading a board full of images showed only empty boxes.
///
/// A picture the browser gives up is never ready, and keeps its faint box.
fn decoded_image(element: &DrawElement) -> Option<web_sys::HtmlImageElement> {
    IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let cached = cache.get(&element.id);
        let Some(data_url) = element.data_url.as_deref() else {
            // A peer's gesture, sent without the picture it cannot change: the one
            // already decoded for this element.
            return cached.and_then(Picture::ready);
        };
        if let Some(cached) = cached.filter(|cached| cached.len == data_url.len()) {
            return cached.ready();
        }
        let Ok(image) = web_sys::HtmlImageElement::new() else {
            return None;
        };
        // Only a picture whose faint box somebody has seen changes what is on screen by
        // arriving: one got ready ahead of its scene (`pictures.rs`) repaints nothing.
        let id = element.id.clone();
        let on_load = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            if super::pictures::arrived(&id) {
                invalidate_layer();
                super::request_repaint();
            }
        });
        image.set_onload(Some(on_load.as_ref().unchecked_ref()));
        let broken = std::rc::Rc::new(std::cell::Cell::new(false));
        let gives_up = broken.clone();
        let on_error = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            gives_up.set(true);
            // It may have been painted between being done with and being given up, as
            // nothing: its faint box is still to come.
            invalidate_layer();
            super::request_repaint();
        });
        image.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        image.set_src(data_url);
        let picture = Picture {
            len: data_url.len(),
            image,
            broken,
            _heard: [on_load, on_error],
        };
        let ready = picture.ready();
        cache.insert(element.id.clone(), picture);
        ready
    })
}

/// Where an element's picture is on its way to being painted. Begins nothing.
pub(super) fn picture_state(element: &DrawElement) -> crate::scene::ready::PictureState {
    IMAGES.with(
        |cache| match (cache.borrow().get(&element.id), element.data_url.as_deref()) {
            (Some(picture), Some(url)) if picture.len == url.len() => picture.state(),
            _ => PictureState::Missing,
        },
    )
}

/// How many pictures the browser is still decoding, those of the elements `wanted` left out.
pub(super) fn pictures_loading_beside(wanted: &std::collections::HashSet<String>) -> usize {
    IMAGES.with(|cache| {
        cache
            .borrow()
            .iter()
            .filter(|(id, picture)| {
                picture.state() == PictureState::Loading && !wanted.contains(id.as_str())
            })
            .count()
    })
}

/// Hands an element's picture to the browser to decode, if it has not been.
pub(super) fn begin_picture(element: &DrawElement) {
    let _ = decoded_image(element);
}

/// How many decoded images to keep before dropping the ones that are off screen.
const MAX_CACHED_IMAGES: usize = 32;

/// Forget decoded images once there are too many of them.
///
/// Deliberately not "forget everything not on screen". The painter is handed the
/// **culled** element list, so an image scrolled just out of view would be evicted and
/// re-decoded the moment it came back — which is visible, as a blank where the picture
/// should be. Waiting until there are enough of them to matter trades a little memory
/// for a board that does not flicker while you pan.
fn evict_images(live: &[&DrawElement]) {
    IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() <= MAX_CACHED_IMAGES {
            return;
        }
        let visible: std::collections::HashSet<&str> =
            live.iter().map(|element| element.id.as_str()).collect();
        // And what a scene about to be shown, or a picture of the board, is waiting for.
        cache.retain(|id, _| visible.contains(id.as_str()) || super::pictures::is_kept(id));
    });
}

/// Forget the decoded pictures of `ids`: nobody will ask for them again.
pub(super) fn forget_pictures(ids: &std::collections::HashSet<String>) {
    IMAGES.with(|cache| cache.borrow_mut().retain(|id, _| !ids.contains(id)));
}

/// Draws an image element, or a placeholder while it is still decoding — and for good when
/// the browser cannot read it.
///
/// The placeholder is the element's own box, faint: it shows that something is arriving
/// and where it will land, so the board does not appear to have swallowed the file.
///
/// **Drawn in element-local space**, at `(0, 0, |w|, |h|)`, like every other element.
/// `with_element_transform` has already moved the origin to the element and applied its
/// mirror and rotation. This used to draw at the element's *world* position inside that
/// transform, so the translation was applied twice: the picture appeared at double the
/// element's coordinates, away from the element itself. Clicking the picture hit
/// nothing and the real, grabbable image sat in empty-looking space. That was the whole
/// of "an image cannot be dragged". Excalidraw draws it the same local way
/// (`renderElement.ts@1118751f:606-616`).
fn paint_image(ctx: &CanvasRenderingContext2d, view: [f64; 6], element: &DrawElement) {
    let (w, h) = (element.width.abs(), element.height.abs());
    let decoded = decoded_image(element);
    // Still being drawn in as its scene is played: what its plan — or, with none, a
    // scribble — has uncovered of it so far (`render/reveal.rs` › `picture_uncovered`).
    let drawing = tracing(element).map(|progress| {
        if drawn_by_pen() {
            picture_uncovered_by_pen(element, progress)
        } else {
            picture_uncovered(element, progress)
        }
    });

    with_element_transform(ctx, view, element, || match decoded {
        Some(image) => {
            let whole = |ctx: &CanvasRenderingContext2d| {
                let _ =
                    ctx.draw_image_with_html_image_element_and_dw_and_dh(&image, 0.0, 0.0, w, h);
            };
            match &drawing {
                Some(uncovered) => paint_uncovered(ctx, uncovered, (w, h), whole),
                None => whole(ctx),
            }
        }
        None => {
            super::pictures::placeholder_painted(&element.id);
            ctx.save();
            set_stroke(ctx, "#bbbbbb");
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.rect(0.0, 0.0, w, h);
            ctx.stroke();
            ctx.restore();
        }
    });
}

/// Paints a picture `w` by `h` that is being drawn in: `whole` paints all of it, and it is
/// seen where `uncovered` says — at full strength under the fat lines laid so far and in
/// the areas brushed in, and, at the very end, coming up everywhere else.
fn paint_uncovered(
    ctx: &CanvasRenderingContext2d,
    uncovered: &Uncovered,
    (w, h): (f64, f64),
    whole: impl Fn(&CanvasRenderingContext2d),
) {
    let matrix = ELEMENT_MATRIX.with(std::cell::Cell::get);
    let [a, b, c, d, ..] = matrix;
    let clips: Vec<Path2d> = uncovered_clips(uncovered, a.hypot(b).max(c.hypot(d)))
        .iter()
        .filter_map(|data| path_of(data))
        .collect();
    let drawn = |ctx: &CanvasRenderingContext2d| {
        if clips.is_empty() {
            return;
        }
        ctx.save();
        for clip in &clips {
            ctx.clip_with_path_2d(clip);
        }
        whole(ctx);
        ctx.restore();
    };
    if uncovered.rest > 0.0 {
        paint_coming_up(ctx, matrix, (w, h), uncovered.rest, &whole, &drawn);
    } else {
        drawn(ctx);
    }
}

thread_local! {
    /// The canvas a thing is put together on before it is laid on the board
    /// ([`on_a_layer`]) — a picture's last tenth, a thickened text at half strength — kept
    /// from one frame to the next and let go when the show is over ([`forget_coming_up`]).
    static COMING_UP: std::cell::RefCell<
        Option<(web_sys::HtmlCanvasElement, CanvasRenderingContext2d)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Lets go of the canvas [`paint_coming_up`] keeps.
pub(super) fn forget_coming_up() {
    COMING_UP.with(|kept| kept.borrow_mut().take());
}

/// Paints a picture of which `drawn` is there and the rest is coming up, `rest` of the way.
///
/// Put together on a canvas of its own, as large as what is seen of the picture, and laid
/// on the board in one go. `rest` of the whole and then `1 - rest` of what is drawn,
/// **added** — which is all of it where it is drawn, soft edges and all, and `rest` of it
/// where it is not. Painted one over the other on the board itself, a picture that lets
/// anything through — its own pixels, or an element at half strength — was darker where it
/// was drawn already, until the entrance ended and it dropped back.
fn paint_coming_up(
    ctx: &CanvasRenderingContext2d,
    matrix: [f64; 6],
    (w, h): (f64, f64),
    rest: f64,
    whole: &impl Fn(&CanvasRenderingContext2d),
    drawn: &impl Fn(&CanvasRenderingContext2d),
) {
    let together = |layer: &CanvasRenderingContext2d| {
        layer.set_global_alpha(rest);
        whole(layer);
        let _ = layer.set_global_composite_operation("lighter");
        layer.set_global_alpha(1.0 - rest);
        drawn(layer);
    };
    let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    // No canvas to be had: what is drawn is there, and the rest comes at the end.
    on_a_layer(ctx, matrix, corners, &together, || drawn(ctx));
}

/// Puts something together on a canvas of its own and lays it on the board in one go, at
/// the strength the context has. `corners` hold it, in the coordinates `matrix` takes to the
/// board's pixels: only what of them is on the board is made. `together` paints it on the
/// layer, whose matrix is set; `without` paints it when there is no canvas to be had.
///
/// One canvas, kept from one call to the next ([`forget_coming_up`]).
fn on_a_layer(
    ctx: &CanvasRenderingContext2d,
    matrix: [f64; 6],
    corners: [[f64; 2]; 4],
    together: &impl Fn(&CanvasRenderingContext2d),
    without: impl FnOnce(),
) {
    let Some(board) = ctx.canvas() else {
        return;
    };
    // The pixels of the board its box can reach.
    let corners = corners.map(|corner| crate::render::deep::through(matrix, corner));
    let span = |axis: usize, most: u32| {
        let along = corners.map(|corner| corner[axis]);
        let from = along.iter().copied().fold(f64::INFINITY, f64::min);
        let to = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let most = f64::from(most);
        (from.floor().clamp(0.0, most), to.ceil().clamp(0.0, most))
    };
    let ((left, right), (top, bottom)) = (span(0, board.width()), span(1, board.height()));
    let (width, height) = (right - left, bottom - top);
    if !(width > 0.0 && height > 0.0) {
        return;
    }
    COMING_UP.with(|kept| {
        let mut kept = kept.borrow_mut();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let need = (width as u32, height as u32);
        let held = kept
            .as_ref()
            .map_or((0, 0), |(canvas, _)| (canvas.width(), canvas.height()));
        if held.0 < need.0 || held.1 < need.1 {
            *kept = make_layer(held.0.max(need.0), held.1.max(need.1));
        }
        let Some((canvas, layer)) = kept.as_ref() else {
            without();
            return;
        };
        layer.save();
        layer.clear_rect(0.0, 0.0, width, height);
        let [a, b, c, d, e, f] = matrix;
        let _ = layer.set_transform(a, b, c, d, e - left, f - top);
        together(layer);
        layer.restore();

        // At the strength the element is painted at, which the context still has.
        ctx.save();
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        let _ = ctx.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            canvas, 0.0, 0.0, width, height, left, top, width, height,
        );
        ctx.restore();
    });
}

thread_local! {
    /// One `Path2D` per op set, rebuilt only when the shape's geometry changes.
    ///
    /// This is the single biggest win in the render path. Replaying a drawable op by op
    /// means a `move_to` / `line_to` / `bezier_curve_to` call **per op, per frame**, and
    /// every one of those crosses the WASM-to-JS boundary. A hachure-filled rectangle is
    /// a few thousand ops on its own; measured in the browser, a modest scene was
    /// issuing ~9,700 canvas calls per frame at roughly 2.7us each — about 26ms, which
    /// is a missed frame before any pixels are touched.
    ///
    /// A `Path2D` is built once and then drawn with a single `stroke`/`fill` call per op
    /// set per frame. Because the geometry is in element-local space and position, zoom
    /// and rotation are applied to the *context*, the same path object stays valid
    /// through panning, zooming and dragging — it is only rebuilt when the element
    /// genuinely changes shape.
    /// Keyed by the shape fingerprint, not by element id, so every copy of a duplicated
    /// shape shares one `Path2D`. A board made by holding Ctrl+D is hundreds of elements
    /// with identical geometry, and one path each was both the build cost and the memory.
    ///
    /// The paths of the engine whose picture is being painted, for as long as it is: they
    /// are its own, and are put here by [`with_paths_of`].
    static PATHS: std::cell::RefCell<BoardPaths> = std::cell::RefCell::default();

    /// The detail scale of the frame being painted. See `PaintView::detail_scale`. The
    /// scale and not its level: a stroke made at depth takes its level from this times
    /// its own scale (`path_data::freehand_outline`).
    static DETAIL_SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
    /// The transform the element being painted is drawn through, element to device, as
    /// `with_element_transform` set it — in `f64`, which the canvas does not keep. What an
    /// element far larger than the view is clipped through (`replay_deep`).
    static ELEMENT_MATRIX: std::cell::Cell<[f64; 6]> =
        const { std::cell::Cell::new([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) };

    /// This frame's clock, read at most once and shared by every sticky note painted in
    /// it.
    ///
    /// `sticky_footer` compares a note's `created` year against "now"'s, and each note
    /// used to call `wall_clock_ms` for its own copy of "now" — one `js_sys::Date`
    /// allocation per note per paint on top of the one its own `created` already cost.
    /// Reset to "not read yet" at the top of every frame in `paint_elements`.
    static FRAME_NOW: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Every path one engine keeps.
#[derive(Default)]
pub(crate) struct BoardPaths {
    /// By [`shape_fingerprint`].
    shapes: Kept<CachedPaths>,
    /// One per freehand stroke per detail level, by its geometry: see `paint_freedraw`.
    /// Before this, every stroke's outline was computed and replayed call by call on every
    /// frame.
    strokes: Kept<Option<Path2d>>,
    /// One per sticky note outline — a paper or a shadow — by
    /// [`crate::scene::sticky::sticky_fingerprint`].
    ///
    /// `paint_sticky` used to rebuild `sticky_path_commands` (two `Vec`s) and replay it as
    /// `move_to`/`line_to`/`quadratic_curve_to` calls straight onto the context, three
    /// times per note (fill, clip, stroke) — on every paint, panning included, since
    /// nothing about the note's shape had changed. Kept apart because a note's geometry
    /// comes from neither of the others'.
    notes: Kept<Option<Path2d>>,
}

impl BoardPaths {
    /// How many shapes have their paths kept.
    pub(crate) fn shapes(&self) -> usize {
        self.shapes.len()
    }
}

/// Runs `paint` with the paths `own` keeps, and gives them back with what it made.
///
/// Whoever paints says whose paths it paints from, so that two engines on a page — two
/// boards, or a board and the item pictured beside it — never keep or let go of each
/// other's. One picture begun inside another, by a script the browser calls back, has its
/// own for as long as it lasts.
pub(crate) fn with_paths_of<T>(
    own: &std::cell::RefCell<BoardPaths>,
    paint: impl FnOnce() -> T,
) -> T {
    let around = PATHS.with(|paths| paths.replace(own.take()));
    let painted = paint();
    own.replace(PATHS.with(|paths| paths.replace(around)));
    painted
}

/// This frame's wall clock, computed once from [`crate::scene::sticky::wall_clock_ms`] and
/// shared by every sticky note painted after the first. See `FRAME_NOW`.
fn frame_now() -> f64 {
    FRAME_NOW.with(|cell| {
        if let Some(now) = cell.get() {
            return now;
        }
        let now = crate::scene::sticky::wall_clock_ms();
        cell.set(Some(now));
        now
    })
}

/// The paths built for one piece of geometry.
///
/// The fingerprint covers geometry only, which is what makes a translate free: panning,
/// zooming and dragging leave it untouched and the cached paths stay valid.
type CachedPaths = Vec<(OpSetKind, Path2d)>;

/// Builds the `Path2D` objects for one drawable.
fn build_paths(drawable: &Drawable) -> Vec<(OpSetKind, Path2d)> {
    drawable
        .sets
        .iter()
        .filter_map(|set| {
            let path = new_path()?;
            for op in &set.ops {
                match *op {
                    Op::Move([x, y]) => path.move_to(x, y),
                    Op::LineTo([x, y]) => path.line_to(x, y),
                    Op::BCurveTo([x1, y1, x2, y2, x, y]) => {
                        path.bezier_curve_to(x1, y1, x2, y2, x, y)
                    }
                }
            }
            Some((set.kind, path))
        })
        .collect()
}

/// Draws one element's cached paths.
///
/// Mirrors rough's own `RoughCanvas.draw`: a `path` is stroked with the element's
/// stroke, a `fillPath` is filled with its background, and a `fillSketch` — which is how
/// every pattern fill arrives — is *stroked* with the background colour at `fillWeight`,
/// not filled. Treating a fillSketch as a fill turns a delicate hachure into a solid
/// block.
fn replay(ctx: &CanvasRenderingContext2d, element: &DrawElement) {
    if let Some(progress) = tracing(element) {
        replay_traced(ctx, element, progress);
        return;
    }
    // A line its motion has reshaped comes first: the deep painter reads the shape cache,
    // and this moment's points must never be put in it.
    if FRESH.with(std::cell::Cell::get) {
        replay_fresh(ctx, element);
        return;
    }
    if let Some(deep) = Deep::of(ctx, element) {
        replay_deep(ctx, element, deep);
        return;
    }
    let fingerprint = shape_fingerprint(element);

    PATHS.with(|cache| {
        let shapes = &mut cache.borrow_mut().shapes;
        count_path_lookup(shapes.has(fingerprint));
        let paths = shapes.get_or_make(fingerprint, || {
            SHAPES.with(|shapes| {
                shapes
                    .borrow_mut()
                    .get(element)
                    .map(build_paths)
                    .unwrap_or_default()
            })
        });

        for (kind, path) in paths {
            draw_set(ctx, element, *kind, path);
        }
    });
}

/// Draws one op set of `element` as rough's own canvas would: see [`replay`].
fn draw_set(ctx: &CanvasRenderingContext2d, element: &DrawElement, kind: OpSetKind, path: &Path2d) {
    match kind {
        OpSetKind::Path => {
            set_ink_stroke(ctx, &element.stroke_color);
            set_line_width_cached(ctx, element.stroke_width);
            set_dash_cached(ctx, dash_array(element));
            stroke_ink(ctx, path);
        }
        OpSetKind::FillPath => {
            set_ink_fill(ctx, &element.background_color);
            set_dash_cached(ctx, None);
            ctx.fill_with_path_2d(path);
        }
        OpSetKind::FillSketch => {
            set_ink_stroke(ctx, &element.background_color);
            set_line_width_cached(ctx, element.stroke_width / 2.0);
            set_dash_cached(ctx, None);
            stroke_ink(ctx, path);
        }
    }
}

/// Strokes `path` in an element's own colour, which is the stroke style set.
///
/// The one way an element's line reaches a canvas as a stroke. The colour is asked of what
/// was written on the context, so it is the colour after a dark theme or a dark export has
/// turned it.
fn stroke_ink(ctx: &CanvasRenderingContext2d, path: &Path2d) {
    let (painted, clear) = STATE.with(|s| line_in(s.borrow().stroke.as_deref()));
    if painted {
        issue_line(clear, || ctx.stroke_with_path(path));
    }
}

/// [`stroke_ink`] for a line that is painted as a fill, in the fill style set: a freehand's
/// ink, and a stroke far larger than the canvas.
fn fill_ink(fill: impl FnOnce()) {
    let (painted, clear) = STATE.with(|s| line_in(s.borrow().fill.as_deref()));
    if painted {
        issue_line(clear, fill);
    }
}

/// Whether a line in `color`, as it is on the context, is painted ([`stroke_is_painted`]),
/// and whether it is in no colour.
///
/// Asked once everything the line needs is set, and only the line left out: what the
/// context is left with is what it always was, for whatever is painted next and sets less.
fn line_in(color: Option<&str>) -> (bool, bool) {
    color.map_or((true, false), |color| {
        (
            stroke_is_painted(color, PICTURE.with(std::cell::Cell::get)),
            crate::scene::is_transparent(color),
        )
    })
}

/// Hands a line to the canvas, and counts it when it is in no colour: here and not where it
/// is decided, so that one painted whatever was decided is counted too.
fn issue_line(clear: bool, line: impl FnOnce()) {
    if clear {
        CLEAR_STROKES.with(|count| count.set(count.get() + 1));
    }
    line();
}

/// [`replay`] for a line a motion has changed the shape of (`scene/motion.rs` ›
/// `Moved::deformed`): water, the boil of a hand-drawn line, an arm that whips. `element`
/// is the copy with the displaced points, and everything drawn of it — its line, and the
/// colour inside a loop — is generated from those points here, so ink and colour move
/// together.
///
/// Built afresh and kept nowhere, for the reason [`replay_traced`] is. Both caches are
/// keyed by what the geometry is, and this geometry is another one at every moment of the
/// show: kept, a wave would leave sixty shapes and sixty paths a second behind it, each
/// drawn once. So neither [`SHAPES`] nor [`PATHS`] is asked, or told.
///
/// The seed is the element's own, so rough's hand is the same hand from one moment to the
/// next and only the points move under it.
fn replay_fresh(ctx: &CanvasRenderingContext2d, element: &DrawElement) {
    let Some(drawable) = crate::render::shape::element_drawable(element) else {
        return;
    };
    for (kind, path) in build_paths(&drawable) {
        draw_set(ctx, element, kind, &path);
    }
}

/// An element being painted far larger than the canvas: the transform it is drawn
/// through, the scale of that transform, and the canvas as a box of device pixels.
#[derive(Clone, Copy)]
struct Deep {
    matrix: [f64; 6],
    scale: f64,
    view: crate::render::deep::Rect,
}

impl Deep {
    /// `Some` when `element` is larger on this canvas than a canvas can be trusted with
    /// (`render::deep::DEEP_PX`): its own box, through the transform it is drawn with.
    fn of(ctx: &CanvasRenderingContext2d, element: &DrawElement) -> Option<Self> {
        let matrix = ELEMENT_MATRIX.with(std::cell::Cell::get);
        let scale = matrix[0].hypot(matrix[1]);
        let b = crate::scene::geometry::element_bounds(element);
        let side = (b.max_x - b.min_x).abs().max((b.max_y - b.min_y).abs());
        let on_canvas = side * scale;
        if on_canvas.is_nan() || on_canvas <= crate::render::deep::DEEP_PX {
            return None;
        }
        let canvas = ctx.canvas()?;
        Some(Self {
            matrix,
            scale,
            view: crate::render::deep::Rect {
                min_x: 0.0,
                min_y: 0.0,
                max_x: f64::from(canvas.width()),
                max_y: f64::from(canvas.height()),
            },
        })
    }

    /// Fills `polygons`, which are in device pixels, as one shape.
    fn fill(self, ctx: &CanvasRenderingContext2d, polygons: &[Vec<crate::render::deep::Pt>]) {
        if polygons.is_empty() {
            return;
        }
        let Some(path) = new_path() else {
            return;
        };
        for polygon in polygons {
            let mut points = polygon.iter();
            if let Some(first) = points.next() {
                path.move_to(first[0], first[1]);
                for p in points {
                    path.line_to(p[0], p[1]);
                }
                path.close_path();
            }
        }
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        ctx.fill_with_path_2d(&path);
        let m = self.matrix;
        let _ = ctx.set_transform(m[0], m[1], m[2], m[3], m[4], m[5]);
    }

    /// The stroke of `steps` at `width` element units, dashed by `dash` when there is
    /// one — in element units too, as `setLineDash` takes it — and filled with the fill
    /// style set.
    fn stroke(
        self,
        ctx: &CanvasRenderingContext2d,
        steps: impl IntoIterator<Item = crate::render::deep::Step>,
        width: f64,
        dash: Option<[f64; 2]>,
    ) {
        use crate::render::deep::{dashed, flatten, flatten_measured, stroke_polygons};
        let width = width * self.scale;
        // A corner's point can stand ten half-widths off the line it closes, so a curve
        // is followed that far out from the view, and a pixel more for the antialiasing.
        let near = self.view.grown(width * 5.0 + 2.0);
        // Only a dash pattern is laid out along the path's length: a plain line asks for none.
        let drawn: Vec<Vec<crate::render::deep::Pt>> = match dash {
            Some(pattern) => dashed(
                &flatten_measured(steps, self.matrix, near),
                &pattern.map(|part| part * self.scale),
                near,
            ),
            None => flatten(steps, self.matrix, near),
        };
        self.fill(ctx, &stroke_polygons(&drawn, width, self.view.grown(1.0)));
    }

    /// The fill of the closed outlines `steps` trace, with the fill style set.
    fn fill_outlines(
        self,
        ctx: &CanvasRenderingContext2d,
        steps: impl IntoIterator<Item = crate::render::deep::Step>,
    ) {
        use crate::render::deep::{clip_polygon, flatten};
        let outlines = flatten(steps, self.matrix, self.view.grown(2.0));
        let polygons: Vec<_> = outlines
            .iter()
            .map(|outline| clip_polygon(outline, self.view.grown(1.0)))
            .filter(|polygon| !polygon.is_empty())
            .collect();
        self.fill(ctx, &polygons);
    }
}

fn deep_steps(ops: &[Op]) -> impl Iterator<Item = crate::render::deep::Step> + '_ {
    use crate::render::deep::Step;
    ops.iter().map(|op| match *op {
        Op::Move(p) => Step::Move(p),
        Op::LineTo(p) => Step::Line(p),
        Op::BCurveTo([x1, y1, x2, y2, x, y]) => Step::Cubic([x1, y1], [x2, y2], [x, y]),
    })
}

/// [`replay`] for an element far larger than the canvas (`render/deep.rs`): its sketch
/// taken through the transform here, in `f64`, and only what lands on the canvas handed
/// over, as polygons in device pixels. The canvas paints nothing of a curve ten million
/// pixels long.
///
/// The same three kinds of set as [`replay`], with a stroke filled as the shape it is.
/// Built afresh every frame and kept nowhere: what is on the canvas changes with every
/// move of the camera, and an element this large is one of a handful.
///
/// A dashed outline is dashed where the canvas would dash it: the pattern is walked
/// along the path's own length from its start (`render::deep::dashed`), so far in that
/// the view is inside one dash it is ink, and inside one gap it is not.
fn replay_deep(ctx: &CanvasRenderingContext2d, element: &DrawElement, deep: Deep) {
    let fill_weight = element.stroke_width / 2.0;
    SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        let Some(drawable) = shapes.get(element) else {
            return;
        };
        for set in &drawable.sets {
            match set.kind {
                OpSetKind::Path => {
                    set_ink_fill(ctx, &element.stroke_color);
                    fill_ink(|| {
                        deep.stroke(
                            ctx,
                            deep_steps(&set.ops),
                            element.stroke_width,
                            dash_array(element),
                        );
                    });
                }
                OpSetKind::FillPath => {
                    set_ink_fill(ctx, &element.background_color);
                    deep.fill_outlines(ctx, deep_steps(&set.ops));
                }
                OpSetKind::FillSketch => {
                    set_ink_fill(ctx, &element.background_color);
                    fill_ink(|| deep.stroke(ctx, deep_steps(&set.ops), fill_weight, None));
                }
            }
        }
    });
}

/// [`replay`] for an element still being traced as its scene is played: its outline so
/// far, and its fill laid in under the end of it — a hatching stroke by stroke, a colour
/// sweep by sweep of the marker, each at full strength where it has been
/// (`render/reveal.rs`). Never at part strength: that is a fade.
///
/// Built afresh and kept nowhere. The path cache holds a shape's *whole* geometry, keyed
/// by what the geometry is; a part of it is a different path every frame for the second
/// or so an entrance lasts, and caching those would fill the cache with paths drawn once.
/// The rough geometry itself still comes from [`SHAPES`], so the jitter is the element's
/// own and the finished outline is exactly the one painted from then on.
fn replay_traced(ctx: &CanvasRenderingContext2d, element: &DrawElement, progress: f64) {
    let has_line = !crate::scene::is_transparent(&element.stroke_color);
    let fill = if drawn_by_pen() {
        laying_in_by_pen(progress, has_line)
    } else {
        laying_in(progress, has_line)
    };
    let fill_weight = element.stroke_width / 2.0;
    SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        let Some(drawable) = shapes.get(element) else {
            return;
        };
        if fill > 0.0 {
            // A hatching: the strokes drawn so far.
            let sketch = Drawable {
                shape: drawable.shape,
                sets: sketch_so_far(&drawable.sets, fill),
            };
            for (_, path) in build_paths(&sketch) {
                set_ink_stroke(ctx, &element.background_color);
                set_line_width_cached(ctx, fill_weight);
                set_dash_cached(ctx, None);
                stroke_ink(ctx, &path);
            }
            // A colour: all of it, cut to where the marker has been.
            let solid = Drawable {
                shape: drawable.shape,
                sets: drawable
                    .sets
                    .iter()
                    .filter(|set| set.kind == OpSetKind::FillPath)
                    .cloned()
                    .collect(),
            };
            if let Some((x, y, width, height)) = fill_box(&solid.sets) {
                ctx.save();
                ctx.begin_path();
                for quad in brush_sweeps(width, height, fill) {
                    ctx.move_to(x + quad[0][0], y + quad[0][1]);
                    for corner in &quad[1..] {
                        ctx.line_to(x + corner[0], y + corner[1]);
                    }
                    ctx.close_path();
                }
                ctx.clip();
                set_ink_fill(ctx, &element.background_color);
                for (_, path) in build_paths(&solid) {
                    ctx.fill_with_path_2d(&path);
                }
                ctx.restore();
                // `restore` put the context's styles back; the caches still hold what was
                // set inside the clip.
                STATE.with(|s| s.borrow_mut().reset());
            }
        }
        let outline = Drawable {
            shape: drawable.shape,
            // Round it once and then again when a pen is seen going round it.
            sets: if drawn_by_pen() {
                partial_outline_by_pen(&drawable.sets, outline_progress(progress))
            } else {
                partial_outline(&drawable.sets, outline_progress(progress))
            },
        };
        for (_, path) in build_paths(&outline) {
            set_ink_stroke(ctx, &element.stroke_color);
            set_line_width_cached(ctx, element.stroke_width);
            set_dash_cached(ctx, dash_array(element));
            stroke_ink(ctx, &path);
        }
    });
}

/// Drops cached geometry and paths the frame that just ran did not draw.
///
/// Without this both caches leak, and a long editing session churns through a lot of
/// shapes. Run once per frame, after painting.
///
/// Swept by *use* rather than by element id: a shape now belongs to no single element —
/// that is the point of keying on geometry — so the only thing that can be asked about it
/// is whether anything still draws it.
fn evict_paths(view: &PaintView) {
    // Nothing is let go of before there is a budget's worth. Sweeping eagerly costs far more
    // than it reclaims: during a pan the visible set changes every frame, so dropping what
    // the last frame missed regenerates each shape as it crosses the edge.
    let budget = view.elements.len().saturating_mul(2).max(64);
    SHAPES.with(|shapes| shapes.borrow_mut().sweep(budget));
    let room = PathRoom::of(view.scene);
    PATHS.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.shapes.sweep(room.shapes);
        cache.strokes.sweep(room.strokes);
        cache.notes.sweep(room.shapes);
    });
}

thread_local! {
    /// The empty dash pattern, allocated once rather than per shape per frame.
    static EMPTY_DASH: js_sys::Array = js_sys::Array::new();
}

fn dash_js(pattern: Option<[f64; 2]>) -> js_sys::Array {
    match pattern {
        None => js_sys::Array::new(),
        Some([a, b]) => [a, b].into_iter().map(JsValue::from_f64).collect(),
    }
}

/// Positions an element-local shape in world space.
///
/// This used to be `save` / `translate` / `rotate` / `restore` around every element —
/// four to six boundary crossings each, which at 8,000 elements is tens of thousands of
/// calls a frame doing nothing but bookkeeping. The whole chain is one 2x3 matrix, so it
/// is multiplied out in Rust and applied with a single `setTransform`.
///
/// `view_transform` is the device-pixel-ratio and camera part, computed once per frame.
///
/// # Mirroring
///
/// A negative `width` or `height` means the element is mirrored on that axis, and the
/// mirror is applied **here**, as a sign in the matrix. The geometry is generated from
/// the absolute size, so a flip regenerates nothing at all: the cached rough ops and the
/// cached `Path2D` both stay valid and the whole operation is one sign change per axis.
/// Baking the mirror into the geometry instead would rebuild every op — and, because
/// rough's jitter depends on the coordinates it is handed, would produce a *different*
/// hand-drawn stroke rather than the same one reversed.
///
/// `element.x` is the anchor corner, which is the left edge when the width is positive
/// and the right edge when it is negative. That is the same convention
/// [`crate::scene::geometry::normalize_rect`] already implements, so bounds, hit testing
/// and binding need no special case.
fn with_element_transform(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    body: impl FnOnce(),
) {
    let (entering, scale) = entrance_look(element);
    // Where the show has put it, when it has put it anywhere but where it rests: its
    // motion and an entrance that travels, as one matrix in place of its own
    // (`render/reveal.rs` › `placed`). Nothing here is worked out; it is asked for.
    let shown = PLACED.with(std::cell::Cell::get);
    let travelling = shown.map_or(1.0, |shown| shown.alpha);
    set_alpha_cached(ctx, own_alpha(element) * entering * travelling);

    let own = shown.map_or_else(|| element_matrix(element), |shown| shown.matrix);
    let mut m = mul(view, own);
    if (scale - 1.0).abs() > f64::EPSILON {
        // About the middle of its own box, so it grows where it stands.
        let (cx, cy) = (element.width.abs() / 2.0, element.height.abs() / 2.0);
        let about_centre = [
            scale,
            0.0,
            0.0,
            scale,
            cx * (1.0 - scale),
            cy * (1.0 - scale),
        ];
        m = mul(m, about_centre);
    }
    let _ = ctx.set_transform(m[0], m[1], m[2], m[3], m[4], m[5]);
    TRANSFORMS_SET.with(|count| count.set(count.get() + 1));
    ELEMENT_MATRIX.with(|matrix| matrix.set(m));

    body();
}

/// The alpha an element is painted at when nothing is playing: its own opacity, and the
/// eraser's fade while it is marked.
fn own_alpha(element: &DrawElement) -> f64 {
    (element.opacity / 100.0).clamp(0.0, 1.0) * ERASE_FADE.with(std::cell::Cell::get)
}

/// Whether playback **traces** this kind when it is drawn in — a stroke along its path, an
/// outline then its fill, a text letter by letter, a picture along its plan — or has
/// nothing to trace: a page, a note and a frame come in as a fade does
/// (`scene/playback.rs` › `draw_ms`).
fn is_traced(kind: DrawElementType) -> bool {
    !matches!(
        kind,
        DrawElementType::Embed | DrawElementType::StickyNote | DrawElementType::Frame
    )
}

/// How far the element being painted has been traced, when it is being traced at all.
fn tracing(element: &DrawElement) -> Option<f64> {
    REVEAL
        .with(std::cell::Cell::get)
        .filter(|reveal| reveal.kind == EnterKind::Draw && is_traced(element.kind))
        .map(|reveal| reveal.progress)
}

/// Whether a pen is seen drawing the element being painted (`scene/playback.rs` ›
/// `Cue::by_pen`).
fn drawn_by_pen() -> bool {
    REVEAL
        .with(std::cell::Cell::get)
        .is_some_and(|reveal| reveal.by_pen)
}

/// What an entrance that is not a tracing does to the element being painted: the factor
/// its alpha is multiplied by, and the scale it is drawn at.
fn entrance_look(element: &DrawElement) -> (f64, f64) {
    let Some(reveal) = REVEAL.with(std::cell::Cell::get) else {
        return (1.0, 1.0);
    };
    match reveal.kind {
        EnterKind::Fade => (ease_out(reveal.progress), 1.0),
        EnterKind::Pop => (ease_out(reveal.progress), pop_scale(reveal.progress)),
        EnterKind::Draw if !is_traced(element.kind) => (ease_out(reveal.progress), 1.0),
        // The four that move a thing into its place are whole here, and as strong as
        // `render/reveal.rs` › `placed` says: where each is at a moment, and how clear a
        // built thing still is, come to `with_element_transform` through `PLACED`. And a
        // scratched thing is whole and at full strength under its cover: what is seen of
        // it is the scene loop's clip (`paint_elements_faded`), never a strength. So is
        // an uncovered one; and what is cut in or comes in pieces is simply there, or not.
        EnterKind::Draw
        | EnterKind::Scratch
        | EnterKind::Scribble
        | EnterKind::Cut
        | EnterKind::Pieces
        | EnterKind::Wipe
        | EnterKind::None
        | EnterKind::Build
        | EnterKind::Drop
        | EnterKind::Slide
        | EnterKind::Grow => (1.0, 1.0),
    }
}

/// The canvas state the painter believes is currently set.
///
/// Every `strokeStyle`, `lineWidth` and `setLineDash` is a call across the WASM
/// boundary, and a scene overwhelmingly uses a handful of styles — 8,000 elements
/// sharing one stroke colour were setting it 8,000 times a frame. Tracking what is
/// already set turns that into one call.
#[derive(Default)]
struct PaintState {
    stroke: Option<String>,
    fill: Option<String>,
    line_width: Option<f64>,
    dash: Option<Option<[f64; 2]>>,
    alpha: Option<f64>,
}

impl PaintState {
    /// Forgets everything. Called once per frame, because the context's state is not
    /// ours to assume across frames.
    fn reset(&mut self) {
        *self = Self::default();
    }
}

thread_local! {
    static STATE: std::cell::RefCell<PaintState> =
        std::cell::RefCell::new(PaintState::default());

    /// The factor the element being painted is faded by: 1, or
    /// [`READY_TO_ERASE_OPACITY`] while the eraser has it marked.
    ///
    /// Set per element by the scene loop and read where every element sets its alpha, so
    /// no painting function has to take the eraser as a parameter.
    static ERASE_FADE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };

    /// How far in the element being painted is, while its scene is played
    /// (`scene/playback.rs`); `None` for one that has arrived, and whenever nothing is
    /// playing. Set per element by the scene loop and read where an element is drawn, as
    /// [`ERASE_FADE`] is, so no painting function takes the playback as a parameter.
    static REVEAL: std::cell::Cell<Option<Reveal>> = const { std::cell::Cell::new(None) };

    /// Where the show has put the element being painted, when that is not where it rests:
    /// moved by its motion, travelling in, or both (`render/reveal.rs` › `placed`). `None`
    /// for everything else — which is everything, whenever no scene is being played. Set
    /// per element by the scene loop and read where an element sets its transform, as
    /// [`REVEAL`] is.
    static PLACED: std::cell::Cell<Option<Placed>> = const { std::cell::Cell::new(None) };

    /// Whether the element being painted is a copy whose points a motion has displaced
    /// (`scene/motion.rs` › `Moved::deformed`). Its geometry is this moment's alone, so
    /// it is generated afresh and no cache is asked or told: see [`replay_fresh`].
    static FRESH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

    /// What the picture being painted is for, as its view says (`PaintView::painted_for`), for
    /// as long as it is painted: a frame sets it, and so does [`paint_static`], through which
    /// an export and a scene's small picture come without one.
    static PICTURE: std::cell::Cell<PaintedFor> =
        const { std::cell::Cell::new(PaintedFor::File) };

    /// Whether every colour set on the context goes through the dark-mode filter first.
    ///
    /// The oracle's `applyDarkModeFilter(color, renderConfig.theme === THEME.DARK)`, and it
    /// is put at the one place a colour becomes a paint style rather than at each of the
    /// ~35 that write one, for the oracle's own reason: the interactive canvas used to
    /// invert itself with a CSS filter and they moved the arithmetic into JS because a
    /// browser compositing in software cannot afford the filter
    /// (`renderer/interactiveScene.ts@1118751f:116-120`). There is no per-element copy to
    /// write and therefore no way for one element to be filtered and its neighbour not.
    ///
    /// **Off everywhere except an export that asked for a dark picture** — the oracle's
    /// `exportWithDarkMode`, whose default is `false` (`appState.ts@1118751f:72`), and which
    /// reaches here as [`crate::export::ExportOptions::dark_mode`]. The on-screen canvas
    /// already has a theme of its own and must not be filtered a second time. A theme that
    /// stores its ink for a light sheet is [`INK`]'s business, not this cell's: an export
    /// clears this one when it is done, and the screen's answer must outlive an export.
    ///
    /// **A sticky note's two shadows are not the same.** The edge shadow is written raw,
    /// past [`set_stroke`], and the oracle leaves it unfiltered too
    /// (`edgeShadow.setAttribute("stroke", "#000")`, `staticSvgScene.ts@1118751f:222-224`).
    /// The drop shadow goes through [`set_fill`], so a dark export filters it into a light
    /// glow, where the oracle (`createPath(commands, "#000", STICKY_NOTE_SHADOW_OPACITY)`,
    /// `:199-203`) and this engine's own SVG writer leave it black:
    /// <https://github.com/Univers42/draw-engine/issues/12>. Neither shadow is ink, so a
    /// theme that stores its ink for a light sheet filters neither.
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

    /// What each element colour is drawn in under the theme of the picture being painted
    /// ([`crate::render::DrawTheme::dark_ink`]).
    ///
    /// Followed from the view at the top of every picture — a frame or an export — and
    /// never left for the next one to inherit: two engines on one page share this thread
    /// and need not share a theme.
    static INK: std::cell::RefCell<crate::render::ink::InkMemo> =
        std::cell::RefCell::new(crate::render::ink::InkMemo::default());
}

/// Whether this render's colours go through the dark-mode filter.
pub(crate) fn dark_export(dark: bool) {
    DARK.with(|cell| cell.set(dark));
}

/// Draws element colours as `theme` draws ink on its `sheet`, until the next picture says
/// otherwise. A picture with no sheet under it holds the stored colours, as
/// [`crate::export::ExportPalette`] writes them for the same reason.
fn follow_ink(theme: &crate::render::DrawTheme, sheet: bool) {
    INK.with(|ink| {
        let mut ink = ink.borrow_mut();
        if sheet {
            ink.follow(theme);
        } else {
            ink.stored();
        }
    });
}

/// The colour to actually put on the context, as this render's palette paints it.
///
/// The filter's own arithmetic is [`crate::export::dark_mode_filter`] — one function, one
/// place — and this is only the decision about whether to call it, kept here so the on-screen
/// path pays a `Cell` read and a branch and never an allocation.
fn themed(color: &str) -> std::borrow::Cow<'_, str> {
    if DARK.with(|cell| cell.get()) {
        std::borrow::Cow::Owned(crate::export::dark_mode_filter(color))
    } else {
        std::borrow::Cow::Borrowed(color)
    }
}

/// How visible an element marked by the eraser stays — and a flowchart node not yet
/// added: Excalidraw's `ELEMENT_READY_TO_ERASE_OPACITY` (20), multiplied into the
/// element's own (`renderElement.ts@1118751f:185-192`).
const READY_TO_ERASE_OPACITY: f64 = 0.2;

fn set_line_width_cached(ctx: &CanvasRenderingContext2d, width: f64) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.line_width != Some(width) {
            ctx.set_line_width(width);
            s.line_width = Some(width);
        }
    });
}

fn set_alpha_cached(ctx: &CanvasRenderingContext2d, alpha: f64) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.alpha != Some(alpha) {
            ctx.set_global_alpha(alpha);
            s.alpha = Some(alpha);
        }
    });
}

fn set_dash_cached(ctx: &CanvasRenderingContext2d, dash: Option<[f64; 2]>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.dash != Some(dash) {
            let _ = ctx.set_line_dash(&dash_js(dash));
            s.dash = Some(dash);
        }
    });
}

thread_local! {
    /// Interned colour strings.
    ///
    /// `fillStyle` and `strokeStyle` are a union type in web-sys, so they can only be
    /// set reflectively — and that used to allocate a fresh `JsValue` from a Rust `&str`
    /// for every colour, on every element, on every frame. A scene has a handful of
    /// distinct colours and they almost never change, so they are allocated once.
    static COLORS: std::cell::RefCell<HashMap<String, JsValue>> =
        std::cell::RefCell::new(HashMap::new());

    /// The property-name keys, which were also being rebuilt per call.
    static FILL_KEY: JsValue = JsValue::from_str("fillStyle");
    static STROKE_KEY: JsValue = JsValue::from_str("strokeStyle");
}

fn color_value(color: &str) -> JsValue {
    COLOURS_LOOKED_UP.with(|count| count.set(count.get() + 1));
    COLORS.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache
            .entry(color.to_string())
            .or_insert_with(|| JsValue::from_str(color))
            .clone()
    })
}

/// The fill style, put through the dark filter when this render asked for one.
///
/// **The cache keys on the colour that is written, not the one asked for.** Deduplicating on
/// the input would let a render whose flag flips between two elements keep a stale style:
/// the cache would say "#1e1e1e is already set" and the canvas would still hold whatever
/// the first element put there. The flag cannot change inside one render today, so the two
/// agree — and this is the line that keeps them agreeing.
///
/// Compared before it is turned into a value of the page's (`render/ink.rs` › `restyle`).
fn set_fill(ctx: &CanvasRenderingContext2d, color: &str) {
    let color = themed(color);
    if let Some(value) = STATE.with(|s| restyle(&mut s.borrow_mut().fill, &color, color_value)) {
        FILL_KEY.with(|key| {
            let _ = js_sys::Reflect::set(ctx.as_ref(), key, &value);
        });
    }
}

/// The stroke style, filtered as [`set_fill`] is. See it for the cache key and the order.
fn set_stroke(ctx: &CanvasRenderingContext2d, color: &str) {
    let color = themed(color);
    if let Some(value) = STATE.with(|s| restyle(&mut s.borrow_mut().stroke, &color, color_value)) {
        STROKE_KEY.with(|key| {
            let _ = js_sys::Reflect::set(ctx.as_ref(), key, &value);
        });
    }
}

/// The fill style for a colour that is an element's own: what the picture's theme draws
/// that ink in, then [`set_fill`].
///
/// Only an element's stored colours come through here. The sheet, the grid, the accent,
/// the handles, a peer's mark and a sticky note's shadow are not ink and use [`set_fill`]
/// and [`set_stroke`] directly, so a theme that filters its ink cannot filter them.
fn set_ink_fill(ctx: &CanvasRenderingContext2d, color: &str) {
    INK.with(|ink| set_fill(ctx, ink.borrow_mut().drawn(color)));
}

/// The stroke style for a colour that is an element's own. See [`set_ink_fill`].
fn set_ink_stroke(ctx: &CanvasRenderingContext2d, color: &str) {
    INK.with(|ink| set_stroke(ctx, ink.borrow_mut().drawn(color)));
}

/// The offscreen layer the static scene is kept in.
///
/// A pan carries it through the second canvas, `above`, and the two change places
/// ([`carry_picture`]): copied onto itself offset, what came of it would depend on the order
/// pixels happen to be read in.
struct Layers {
    front: web_sys::HtmlCanvasElement,
    front_ctx: CanvasRenderingContext2d,
    /// The frame this layer actually holds, or `None` when nothing has been painted into
    /// it yet.
    ///
    /// An `Option` rather than a bare key, because an empty canvas that reports a key is
    /// indistinguishable to `plan_layer` from one that has the frame: it compares the key
    /// to itself, answers `Reuse`, nothing is painted, and the empty layer is blitted over
    /// the board. Everything vanishes and stays vanished, because the frame loop then has
    /// no reason to run again.
    ///
    /// That is not hypothetical — it is what a fresh layer used to be stamped with, and a
    /// layer is rebuilt whenever the device size changes, which is twice per pan on any
    /// screen above dpr 1. Making the empty state representable is what stops it coming
    /// back: there is no longer a value to write here that claims content the canvas does
    /// not have.
    painted: Option<(crate::render::scroll::LayerKey, crate::camera::Camera)>,
    device: (u32, u32),
    /// What the target canvas has over the layer (`render/scroll.rs` › `over_the_picture`):
    /// the frames' names as they were painted, or `None` with any chrome there.
    ///
    /// With the same names and no chrome, and nothing changed, the canvas already shows the
    /// right picture and the frame can be skipped entirely.
    over: Option<u64>,
    /// While a gesture runs or a show is on: what sits above the live elements, cached
    /// like `front`, which then holds what sits below them. Made the first time it is
    /// needed, and let go when nothing is live any more: it is a second canvas the size
    /// of the first, and a board at rest has no use for it. With `above_painted` empty
    /// nothing is kept in it, and a moving camera has the use of it.
    above: Option<(web_sys::HtmlCanvasElement, CanvasRenderingContext2d)>,
    above_painted: Option<(crate::render::scroll::LayerKey, crate::camera::Camera)>,
    /// What `front` holds in terms of the scene, for bringing it up to date by painting
    /// on top of it — with the chrome digest it was painted under. `None` when it holds
    /// something that cannot be: what is below a live element with more above it, or a
    /// picture carried along with a pan, which is not the board to the pixel.
    base: Option<(crate::render::append::PictureBase, u64)>,
    /// Where `front` holds what was live as it was shown, when its content is that
    /// (`render/append.rs` › `HOLDS_LIVE`): painted again at the next repair.
    lifted: Vec<crate::scene::geometry::Rect>,
    /// The exact picture of the board at rest, as far as it is painted into `above`, while
    /// `front` is shown where the camera is. Taken out at the start of every frame, and put
    /// back only by the frame that paints the next part of the same picture: anything else
    /// a frame does is free to use the second canvas.
    slices: Option<crate::render::append::Slices>,
    /// Or the picture of the board further out than a camera drawing back from it, as far as
    /// it is painted into `above`. Taken out and put back as `slices` is.
    later: Option<Later>,
}

/// A picture of the board further out than the camera, on its way
/// (`render/append.rs` › `Kept::Later`).
struct Later {
    slices: crate::render::append::Slices,
    /// What it holds, bottom first: what the frame it was begun in had where its camera
    /// looks. Each is found again in the frame that paints it, in the same order.
    ids: Vec<String>,
    /// The detail it is painted at, all of it: that of the frame it was begun in.
    detail: f64,
}

thread_local! {
    static LAYERS: std::cell::RefCell<Option<Layers>> = const { std::cell::RefCell::new(None) };
    /// How each frame was served, since the counters were last read: redraws, scrolls,
    /// reuses. Exposed through `paintStatsJson` because the difference between "the
    /// scroll path is working" and "it is quietly never taken" is invisible from the
    /// outside and is exactly the thing a benchmark result hangs on.
    static PLAN_COUNTS: std::cell::Cell<(u32, u32, u32)> = const { std::cell::Cell::new((0, 0, 0)) };
    /// Path2D lookups: hits, then misses.
    ///
    /// **This is the cache that decides per-frame work**, not `SHAPES`. A `Path2D` is
    /// built once per piece of geometry and stroked with a single canvas call
    /// thereafter, so a hit here is the difference between one call and thousands.
    static PATH_COUNTS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
    /// Elements actually painted, ever: every call that put one on a canvas — into a
    /// kept layer, straight onto the board, as an onion ghost, in an export.
    ///
    /// Beside `PLAN_COUNTS` because that one cannot say it. A frame that kept both its
    /// layers and a frame that kept them and drew two thousand live elements between
    /// them are both a `reuse`; and the count of what a frame was *handed*
    /// (`elementsRendered`) is the same whether it painted all of it or none.
    static PAINTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Elements' lines issued in a colour that paints nothing, ever, on any canvas
    /// ([`issue_line`]).
    static CLEAR_STROKES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// `Path2D` objects made, ever: the kept ones, and the ones made for a single picture.
    static PATHS_MADE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Colours turned into a value of the page's ([`color_value`]), ever.
    static COLOURS_LOOKED_UP: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Matrices set to paint an element through ([`with_element_transform`]), ever.
    static TRANSFORMS_SET: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Running totals of what was asked of the page, as [`elements_painted`] is of what was
/// painted: strokes in no colour, paths, colours looked up, then elements' matrices.
pub fn asked_of_the_page() -> [u64; 4] {
    [
        CLEAR_STROKES.with(std::cell::Cell::get),
        PATHS_MADE.with(std::cell::Cell::get),
        COLOURS_LOOKED_UP.with(std::cell::Cell::get),
        TRANSFORMS_SET.with(std::cell::Cell::get),
    ]
}

/// An empty path of the browser's. This and [`path_of`] are where every one is made, which
/// is what makes the count of them right.
fn new_path() -> Option<Path2d> {
    PATHS_MADE.with(|made| made.set(made.get() + 1));
    Path2d::new().ok()
}

/// A path of the browser's from SVG path data.
fn path_of(data: &str) -> Option<Path2d> {
    PATHS_MADE.with(|made| made.set(made.get() + 1));
    Path2d::new_with_path_string(data).ok()
}

/// How many elements have been painted since the page loaded, on any canvas.
///
/// A running total, read and never reset: the difference across a frame is what that
/// frame painted, which is how it is used (`wasm/mod.rs` › `paint_frame`).
pub fn elements_painted() -> u64 {
    PAINTED.with(std::cell::Cell::get)
}

fn count_path_lookup(hit: bool) {
    PATH_COUNTS.with(|c| {
        let (hits, misses) = c.get();
        if hit {
            c.set((hits + 1, misses));
        } else {
            c.set((hits, misses + 1));
        }
    });
}

/// Path2D cache hits and misses, cumulative.
///
/// Read this to answer "is geometry being rebuilt". `shape_cache_stats` cannot answer it:
/// `SHAPES` sits *behind* this cache and is consulted only when this one misses, so its
/// hit count is normally zero however well everything is working — which reads exactly
/// backwards. The two are reported side by side and documented so nobody has to
/// rediscover the layering from a confusing number.
pub fn path_cache_stats() -> (u64, u64) {
    PATH_COUNTS.with(|c| c.get())
}

/// How many offscreen canvases the painter is holding, each the size of the board: none
/// before the first frame, one at rest, two while a gesture or a show has something
/// over what is live, a pan has carried the picture, or the exact picture of a heavy board
/// is being painted a part a frame.
///
/// The second is let go when nothing is live any more and the camera is still, and nothing else would say
/// whether it was: a canvas kept for no reason paints the same picture as one let go.
pub fn kept_layers() -> usize {
    LAYERS.with(|cell| {
        cell.borrow()
            .as_ref()
            .map_or(0, |layers| 1 + usize::from(layers.above.is_some()))
    })
}

/// Forgets the static layer, so the next frame redraws the scene instead of reusing it.
///
/// For changes to the picture that the layer's key cannot see. The key is the scene
/// revision plus theme and grid, and an image finishing its decode changes none of
/// them — so without this the frame after a decode was served from a layer painted
/// before the image existed.
fn invalidate_layer() {
    LAYERS.with(|cell| {
        if let Some(layers) = cell.borrow_mut().as_mut() {
            layers.painted = None;
            layers.base = None;
            // The layer above what is live holds elements too: a picture decoded while
            // a show is on stayed a placeholder there until something else repainted it.
            layers.above_painted = None;
        }
    });
}

/// Brings `front` up to the scene as it is by painting what is new on top of it, when
/// that is all that changed — see [`crate::render::append::plan_on_top`]. Returns whether
/// it did.
fn paint_on_top(
    layers: &mut Layers,
    view: &PaintView,
    key: crate::render::scroll::LayerKey,
    digest: u64,
) -> bool {
    let Some(top) = crate::render::append::plan_on_top(layers.painted, layers.base.as_ref(), view)
    else {
        return false;
    };
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    layers.front_ctx.save();
    layers.front_ctx.set_global_alpha(1.0);
    paint_elements(&layers.front_ctx, view, &top);
    layers.front_ctx.restore();
    layers.painted = Some((key, view.camera));
    layers.base = Some((crate::render::append::PictureBase::whole(view), digest));
    true
}

/// Redraws, scrolls and reuses since the last call, then resets.
pub fn take_plan_counts() -> (u32, u32, u32) {
    PLAN_COUNTS.with(|c| c.replace((0, 0, 0)))
}

/// The same counts, without resetting them.
///
/// **The top-line render number.** There are three caches stacked here, and this is the
/// outermost: on a `Reuse` frame the static layer's bitmap is kept and no element is
/// replayed at all, so neither the path cache nor the rough cache is even consulted.
/// A high `reuses` against `frames` is the renderer working; it also means the two
/// numbers below it will look frozen, which is correct rather than broken.
pub fn plan_counts() -> (u32, u32, u32) {
    PLAN_COUNTS.with(|c| c.get())
}

/// Cumulative rough-geometry cache hits and misses.
///
/// **Not the headline number.** `SHAPES` sits behind the `Path2D` cache and is consulted
/// only when *that* one misses, so its hit count stays at zero however well the renderer
/// is doing, and its miss count settles at the number of distinct pieces of geometry ever
/// drawn. Reading "0 hits" here as "the cache is broken" is exactly backwards — it means
/// the cache in front of it is never letting anything through.
///
/// Use [`path_cache_stats`] to ask whether geometry is being rebuilt per frame.
///
/// Read, not taken: a running total, so two reads either side of a gesture give that
/// gesture's cost without disturbing anyone else's measurement.
pub fn shape_cache_stats() -> (u64, u64) {
    SHAPES.with(|shapes| shapes.borrow().stats())
}

/// How many pieces of geometry are being kept alive.
pub fn shape_cache_len() -> usize {
    SHAPES.with(|shapes| shapes.borrow().len())
}

fn count_plan(redraw: u32, scroll: u32, reuse: u32) {
    PLAN_COUNTS.with(|c| {
        let (r, s, u) = c.get();
        c.set((r + redraw, s + scroll, u + reuse));
    });
}

/// A canvas of exactly `w` x `h` device pixels, with a 2D context.
///
/// The scrolling layer's target, and an export's too (`crate::wasm::export`): a fresh
/// offscreen canvas is what an export is, where the on-screen canvas is whatever the
/// camera happens to be showing.
pub(crate) fn make_layer(
    w: u32,
    h: u32,
) -> Option<(web_sys::HtmlCanvasElement, CanvasRenderingContext2d)> {
    let document = web_sys::window()?.document()?;
    let canvas: web_sys::HtmlCanvasElement =
        document.create_element("canvas").ok()?.dyn_into().ok()?;
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx = canvas
        .get_context("2d")
        .ok()??
        .dyn_into::<CanvasRenderingContext2d>()
        .ok()?;
    Some((canvas, ctx))
}

/// Paints a frame while a gesture runs or a show is on: cached pictures of everything
/// that stands still, and only what changes drawn fresh.
///
/// Everything below the first live element in stacking order is one cached layer.
///
/// - **In a gesture** everything above it that is not live is the other, and the live
///   elements are drawn between the two. What a gesture holds is one thing or a
///   selection, next to each other in the stack or not overlapping what lies between.
/// - **In a show** — a scene played, an act looked at — what is live is anywhere in the
///   stack, with still things among it that are over one mover and under the next. So
///   the other layer is everything above the **last** live element, and the whole span
///   from the first to the last is drawn between the two, in order, still things and
///   all (`render/scroll.rs` › `live_span`): exactly the stacking a full repaint gives.
///
/// Which of them has to be painted, and what the kept pictures then hold, is
/// `render/append.rs` › `plan_live`.
///
/// Both layers are keyed by `render/scroll.rs` › `kept_key`: on the scene's
/// `static_revision`, which stays put while only live elements change, and on nothing
/// that moves from one moment of a show to the next — so a frame of a drag, of a stroke
/// or of one thing bobbing copies two pictures and draws what moved, where it used to
/// repaint the whole board. Returns whether both layers had to be drawn from scratch.
fn paint_live(
    ctx: &CanvasRenderingContext2d,
    layers: &mut Layers,
    view: &PaintView,
    device: (u32, u32),
) -> bool {
    if layers.above.is_none() {
        layers.above_painted = None;
    }
    let kept = (layers.painted, layers.base.clone());
    // A picture that holds what was live as it was shown is the layer below nothing, whatever
    // is live now: repaired, or painted again.
    if kept
        .0
        .is_some_and(|(key, _)| key.content == crate::render::append::HOLDS_LIVE)
    {
        layers.base = None;
    }
    let crate::render::append::LivePlan {
        first,
        paint_below: drew_below,
        live,
        above,
        paint_above,
    } = crate::render::append::plan_live(
        &mut layers.painted,
        &mut layers.base,
        &mut layers.above_painted,
        view,
    );
    // A heavy board whose picture would be painted again for what is under the hand: the
    // picture it has is the board but for what the hand has moved, and is repaired there,
    // at this frame and at each one after. It holds what is live as well, in its place in
    // the stack and as it is shown, and is the frame.
    let repair = (drew_below.then_some(kept)).and_then(|(painted, base)| {
        crate::render::append::plan_repair(painted, base.as_ref(), view, &layers.lifted)
    });
    // Painted as it was, below, where the browser refuses the second canvas.
    let repaired = repair.filter(|repair| repair_picture(layers, view, &repair.parts).is_some());
    if let Some(repair) = repaired {
        let content = crate::render::append::HOLDS_LIVE;
        let key = crate::render::scroll::LayerKey {
            content,
            ..layer_key(view)
        };
        layers.painted = Some((key, view.camera));
        layers.lifted = repair.live;
        let whole = crate::render::append::PictureBase::whole(view);
        layers.base = Some((whole, crate::render::scroll::chrome_digest(view)));
        layers.above_painted = None;
        count_plan(0, 0, 1);
        STATE.with(|s| s.borrow_mut().reset());
        FONT.with(|f| *f.borrow_mut() = None);
        ctx.set_global_alpha(1.0);
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        ctx.clear_rect(0.0, 0.0, f64::from(device.0), f64::from(device.1));
        let _ = ctx.draw_image_with_html_canvas_element(&layers.front, 0.0, 0.0);
        let _ = ctx.set_transform(view.dpr, 0.0, 0.0, view.dpr, 0.0, 0.0);
        paint_frame_names(ctx, view);
        layers.over = None;
        return false;
    }
    if drew_below {
        paint_layer(&layers.front_ctx, view, &view.elements[..first], true);
    }
    if !above.is_empty() && layers.above.is_none() {
        layers.above = make_layer(device.0, device.1);
    }
    let mut drew_above = above.is_empty();
    if let (true, Some((_, above_ctx))) = (paint_above, &layers.above) {
        paint_layer(above_ctx, view, &above, false);
        drew_above = true;
    }
    // A redraw is a layer actually painted. `drew_above` also stands for "there is no
    // above", which is not one: counted as one, every frame of every gesture on the top
    // of the stack reported a redraw of the board that never happened.
    let redrew = drew_below || (drew_above && !above.is_empty());
    count_plan(u32::from(redrew), 0, u32::from(!redrew));

    // Composed on the target: what is below, what is live, what is above.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, f64::from(device.0), f64::from(device.1));
    let _ = ctx.draw_image_with_html_canvas_element(&layers.front, 0.0, 0.0);
    paint_elements(ctx, view, &live);
    if !above.is_empty() {
        if let Some((above_canvas, _)) = &layers.above {
            STATE.with(|s| s.borrow_mut().reset());
            ctx.set_global_alpha(1.0);
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            let _ = ctx.draw_image_with_html_canvas_element(above_canvas, 0.0, 0.0);
        }
    }
    let _ = ctx.set_transform(view.dpr, 0.0, 0.0, view.dpr, 0.0, 0.0);
    paint_frame_names(ctx, view);
    // The chrome is always redrawn over a live frame; nothing here is ever "already on
    // the canvas".
    layers.over = None;
    drew_below && drew_above
}

/// Moves the kept picture to where `carry` has it, in the second canvas, and takes that one for
/// the kept picture: the strips that came into view with all that spills out of them, then the
/// old picture over the spill. `None` when the browser refused the canvas.
fn carry_picture(
    layers: &mut Layers,
    view: &PaintView,
    carry: &crate::render::scroll::Carry,
) -> Option<()> {
    let (w, h) = layers.device;
    let (canvas, ctx) = match layers.above.take() {
        Some(spare) => spare,
        None => make_layer(w, h)?,
    };
    let there = PaintView {
        camera: carry.camera,
        ..view.clone()
    };
    paint_layer(&ctx, &there, &carry.elements, true);
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.set_global_alpha(1.0);
    ctx.clear_rect(carry.dx, carry.dy, f64::from(w), f64::from(h));
    let _ = ctx.draw_image_with_html_canvas_element(&layers.front, carry.dx, carry.dy);
    let front = std::mem::replace(&mut layers.front, canvas);
    let front_ctx = std::mem::replace(&mut layers.front_ctx, ctx);
    layers.above = Some((front, front_ctx));
    // A whole repaint lets go of the decoded pictures out of sight, and a pan carried all the
    // way across a board of them has none.
    evict_images(&view.elements);
    Some(())
}

/// Shows the kept picture where `blit` has it, on the paper, with what it does not reach
/// painted for real, or left bare, and the frames' names over it: the frame of a camera that
/// moves, and of one at rest whose exact picture is not whole yet.
fn show_kept(
    ctx: &CanvasRenderingContext2d,
    layers: &mut Layers,
    view: &PaintView,
    blit: &crate::render::scroll::MotionBlit,
    strips: crate::render::append::Strips,
) {
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let (w, h) = (f64::from(layers.device.0), f64::from(layers.device.1));
    // The paper first: a scaled picture's edge is a fraction of a pixel, and what shows
    // through it must be the paper.
    set_fill(ctx, &view.theme.background);
    ctx.fill_rect(0.0, 0.0, w, h);
    let _ = ctx.set_transform(blit.scale, 0.0, 0.0, blit.scale, blit.dx, blit.dy);
    let _ = ctx.draw_image_with_html_canvas_element(&layers.front, 0.0, 0.0);
    // Then what the picture does not reach, painted for real.
    let exposed = blit.exposed(w, h);
    if !exposed.is_empty() && strips == crate::render::append::Strips::Painted {
        paint_board(ctx, view, Some(&exposed), Sheet::Painted);
    }
    paint_frame_names(ctx, view);
    layers.over = None;
}

/// Paints the next part of the picture of the board for `camera`, further out than the
/// frame's, into the second canvas: what [`paint_slice`] does for the board at rest, of what
/// the frame it was begun in had where `camera` looks. Begun again when `later` is of another
/// camera or another board, or holds what this frame no longer has; `None` when the browser
/// refused the canvas.
fn paint_later(
    layers: &mut Layers,
    view: &PaintView,
    key: crate::render::scroll::LayerKey,
    later: Option<Later>,
    camera: crate::camera::Camera,
) -> Option<Later> {
    use crate::render::append::{Slices, SLICE_AT_MOST, SLICE_MS};
    if layers.above.is_none() {
        layers.above = make_layer(layers.device.0, layers.device.1);
    }
    let (_, ctx) = layers.above.as_ref()?;
    let scale = camera.scale;
    let key = crate::render::scroll::LayerKey { scale, ..key };
    let begin = || {
        let screen = crate::camera::visible_world_rect(camera, view.width, view.height);
        let shown = |element: &&&DrawElement| {
            let moved = view.motion.get(element.id.as_str());
            crate::render::bounds::intersects_viewport_shown(element, moved, &screen)
        };
        let ids: Vec<String> = view
            .elements
            .iter()
            .filter(shown)
            .map(|element| element.id.clone())
            .collect();
        let slices = Slices {
            key,
            camera,
            of: ids.len(),
            done: 0,
            over: None,
        };
        Later {
            slices,
            ids,
            detail: view.detail_scale,
        }
    };
    // Each where this frame has it, in the order they were taken in.
    let next = |later: &Later| {
        let most = (later.slices.done + SLICE_AT_MOST).min(later.slices.of);
        let mut here = view.elements.iter();
        let found: Option<Vec<&DrawElement>> = later.ids[later.slices.done..most]
            .iter()
            .map(|id| here.find(|element| element.id == *id).copied())
            .collect();
        found
    };
    let mut later = later
        .filter(|later| (later.slices.key, later.slices.camera) == (key, camera))
        .unwrap_or_else(begin);
    let elements = match next(&later) {
        Some(elements) => elements,
        None => {
            later = begin();
            next(&later)?
        }
    };
    let there = PaintView {
        camera,
        detail_scale: later.detail,
        ..view.clone()
    };
    if later.slices.done == 0 {
        paint_layer(ctx, &there, &[], true);
    }
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.save();
    ctx.set_global_alpha(1.0);
    let started = super::now_ms();
    for part in elements.chunks(64) {
        paint_elements(ctx, &there, part);
        later.slices.done += part.len();
        if super::now_ms() - started >= SLICE_MS {
            break;
        }
    }
    ctx.restore();
    Some(later)
}

/// Paints the next part of the exact picture of `view` into the second canvas: the paper and
/// the grid first, then the elements from where `slices` left them, for [`SLICE_MS`] or
/// [`SLICE_AT_MOST`] of them. The same operations in the same order as the board painted at
/// once, so the same picture. Begun again when `slices` is of another frame; `None` when the
/// browser refused the canvas.
///
/// [`SLICE_MS`]: crate::render::append::SLICE_MS
/// [`SLICE_AT_MOST`]: crate::render::append::SLICE_AT_MOST
fn paint_slice(
    layers: &mut Layers,
    view: &PaintView,
    key: crate::render::scroll::LayerKey,
    slices: Option<crate::render::append::Slices>,
) -> Option<crate::render::append::Slices> {
    use crate::render::append::{Slices, SLICE_AT_MOST, SLICE_MS};
    if layers.above.is_none() {
        layers.above = make_layer(layers.device.0, layers.device.1);
    }
    let (_, ctx) = layers.above.as_ref()?;
    let (camera, of) = (view.camera, view.elements.len());
    let begun = Slices {
        key,
        camera,
        of,
        done: 0,
        over: None,
    };
    let mut slices = slices
        .filter(|slices| (slices.key, slices.camera, slices.of) == (key, camera, of))
        .unwrap_or(begun);
    if slices.done == 0 {
        paint_layer(ctx, view, &[], true);
    }
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.save();
    ctx.set_global_alpha(1.0);
    let started = super::now_ms();
    let most = (slices.done + SLICE_AT_MOST).min(of);
    while slices.done < most {
        let next = (slices.done + 64).min(most);
        paint_elements(ctx, view, &view.elements[slices.done..next]);
        slices.done = next;
        if super::now_ms() - started >= SLICE_MS {
            break;
        }
    }
    ctx.restore();
    Some(slices)
}

/// Draws a cached layer from scratch: the paper and the grid when it is the bottom one,
/// then `elements`.
fn paint_layer(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    elements: &[&DrawElement],
    backdrop: bool,
) {
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.save();
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_transform(view.dpr, 0.0, 0.0, view.dpr, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, view.width, view.height);
    if backdrop {
        set_fill(ctx, &view.theme.background);
        ctx.fill_rect(0.0, 0.0, view.width, view.height);
        paint_grid(ctx, view);
    }
    paint_elements(ctx, view, elements);
    ctx.restore();
}

/// Draws `elements` in order, each with its own transform, frame clip and eraser fade.
///
/// The context's transform is left as the last element set it.
fn paint_elements(ctx: &CanvasRenderingContext2d, view: &PaintView, elements: &[&DrawElement]) {
    paint_elements_faded(ctx, view, elements, false);
}

/// [`paint_elements`], every element faded as a marked one is when `faded`.
fn paint_elements_faded(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    elements: &[&DrawElement],
    faded: bool,
) {
    let dpr = view.dpr;
    DETAIL_SCALE.with(|scale| scale.set(view.detail_scale));
    FRAME_NOW.with(|now| now.set(None));
    // Device pixel ratio and camera, folded into one matrix and combined with each
    // element's own transform rather than pushed and popped around every element.
    let s = view.camera.scale;
    let view_transform = [
        dpr * s,
        0.0,
        0.0,
        dpr * s,
        dpr * view.camera.x,
        dpr * view.camera.y,
    ];

    for element in elements {
        // While its scene is played, an element that has not begun is not there, and one
        // under way is drawn so far (`engine/playback.rs`). What has arrived is not in
        // the map at all, and is painted as it always is.
        let reveal = view.reveal.get(&element.id).copied();
        if reveal.is_some_and(|reveal| reveal.progress <= 0.0) {
            continue;
        }
        // An act has hidden it (`scene/rig.rs`): it is not there at this moment, though
        // whatever is pinned to it still goes where it would have carried it.
        if view
            .motion
            .get(&element.id)
            .is_some_and(|moved| moved.hidden)
        {
            continue;
        }
        // A child that pokes out of its frame is cut off at the frame's edge — that
        // is what makes a frame read as a window onto a region rather than as a
        // rectangle drawn behind things. The engine decides which children need it.
        let clip = view.frame_clips.get(&element.id);
        // Scratched out from under its cover, or uncovered by one hard edge: all of it is
        // painted, and cut to where the scribble has been (`render/reveal.rs` ›
        // `scratch_marks`) or to what the edge has passed (`wipe_clip`). The box either
        // crosses is the engine's — its own, or its group's.
        let scratch = reveal
            .filter(|reveal| uncovers(reveal.kind))
            .and_then(|reveal| Some((view.scratch.get(&element.id)?, reveal)));
        let clipped = clip.is_some() || scratch.is_some();
        if clipped {
            ctx.save();
            // Set under the plain device transform, because the previous element
            // left its own matrix on the context. A clip region is fixed in device
            // space once applied, so the element is free to set its own transform
            // afterwards without escaping it.
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        }
        if let Some(bounds) = clip {
            let tl = crate::world_to_screen(view.camera, bounds.min_x, bounds.min_y);
            let br = crate::world_to_screen(view.camera, bounds.max_x, bounds.max_y);
            ctx.begin_path();
            ctx.rect(tl.x, tl.y, br.x - tl.x, br.y - tl.y);
            ctx.clip();
        }
        if let Some((bounds, reveal)) = scratch {
            // A second clip narrows the first: inside its scene, and where it is uncovered.
            ctx.begin_path();
            let (width, height) = (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
            // A scribble's marker is a fat line: straight pieces, and discs where it
            // turns (`render/reveal.rs` › `scribble`).
            let scribbled = (reveal.kind == EnterKind::Scribble)
                .then(|| scribble(width, height, reveal.progress));
            let marks: Vec<Vec<[f64; 2]>> = match (&scribbled, reveal.kind) {
                (Some(uncovered), _) => uncovered.quads.iter().map(|quad| quad.to_vec()).collect(),
                (None, EnterKind::Wipe) => {
                    vec![wipe_clip(width, height, reveal.from, reveal.progress)]
                }
                (None, _) => scratch_marks(width, height, reveal.progress)
                    .into_iter()
                    .map(|mark| mark.to_vec())
                    .collect(),
            };
            for &[x, y, r] in scribbled.iter().flat_map(|uncovered| &uncovered.discs) {
                let centre =
                    crate::world_to_screen(view.camera, bounds.min_x + x, bounds.min_y + y);
                let radius = r * view.camera.scale;
                ctx.move_to(centre.x + radius, centre.y);
                let _ = ctx.arc(centre.x, centre.y, radius, 0.0, std::f64::consts::TAU);
                ctx.close_path();
            }
            for mark in marks.iter().filter(|mark| mark.len() >= 3) {
                let on_screen: Vec<crate::camera::Point> = mark
                    .iter()
                    .map(|&[x, y]| {
                        crate::world_to_screen(view.camera, bounds.min_x + x, bounds.min_y + y)
                    })
                    .collect();
                ctx.move_to(on_screen[0].x, on_screen[0].y);
                for corner in &on_screen[1..] {
                    ctx.line_to(corner.x, corner.y);
                }
                ctx.close_path();
            }
            ctx.clip();
        }
        // Faded while the eraser has it marked — or has marked the frame it is in, which
        // takes it too — as Excalidraw's `resolveElementRenderState` does.
        let marked = faded
            || view.erasing.contains(&element.id)
            || element
                .frame_id
                .as_ref()
                .is_some_and(|frame| view.erasing.contains(frame));
        ERASE_FADE.with(|fade| fade.set(if marked { READY_TO_ERASE_OPACITY } else { 1.0 }));
        REVEAL.with(|playing| playing.set(reveal));
        // While a scene is played, what has arrived may be moving and what is coming in
        // may be travelling. Where each is, is asked for and never worked out here; a
        // line whose shape its motion has changed is painted from a copy with the points
        // it has at this moment. At rest neither map holds anything, and nothing is asked.
        let moved = view.motion.get(&element.id);
        let reshaped = moved.and_then(|moved| moved.deformed(element));
        if moved.is_some() || reveal.is_some() {
            // A label travels as its piece does: it is asked about with its shape.
            let shape = reveal
                .filter(|reveal| travels(reveal.kind))
                .and(element.container_id.as_deref())
                .and_then(|container| view.scene.get(container));
            PLACED.with(|shown| shown.set(placed(element, shape, reveal, moved)));
            FRESH.with(|fresh| fresh.set(reshaped.is_some()));
        }
        paint_element(
            ctx,
            view_transform,
            reshaped.as_ref().unwrap_or(element),
            view,
        );
        PLACED.with(|shown| shown.set(None));
        FRESH.with(|fresh| fresh.set(false));
        // A flipbook cel: the cel before it, ghosted on its paper and under what it holds
        // — the frame is painted first, its children after (`engine/flipbook.rs`).
        if let Some(ghost) = view.onion.get(element.id.as_str()) {
            paint_onion(ctx, view, view_transform, element, ghost);
        }
        if clipped {
            ctx.restore();
            // `restore` put the context's alpha, stroke, fill, dash and font back to what
            // they were before the clip, and the caches still hold what was set inside
            // it. Left alone, the next element with the same values skipped setting them
            // and drew with the restored ones — a marked element at full strength, or an
            // unmarked one faded.
            STATE.with(|s| s.borrow_mut().reset());
            FONT.with(|f| *f.borrow_mut() = None);
        }
    }
    ERASE_FADE.with(|fade| fade.set(1.0));
    REVEAL.with(|playing| playing.set(None));
}

/// The cel before `cel`, drawn faintly where `cel` is and cut off at its edge.
fn paint_onion(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    view_transform: [f64; 6],
    cel: &DrawElement,
    ghost: &crate::engine::OnionGhost,
) {
    let dpr = view.dpr;
    ctx.save();
    // The clip is set under the plain device transform, as a frame's is: fixed in device
    // space, so each ghost is free to set its own transform afterwards.
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    let bounds = crate::scene::element_bounds(cel);
    let tl = crate::world_to_screen(view.camera, bounds.min_x, bounds.min_y);
    let br = crate::world_to_screen(view.camera, bounds.max_x, bounds.max_y);
    ctx.begin_path();
    ctx.rect(tl.x, tl.y, br.x - tl.x, br.y - tl.y);
    ctx.clip();
    // The same view, moved by the distance between the two cels.
    let v = view_transform;
    let shifted = [
        v[0],
        v[1],
        v[2],
        v[3],
        v[4] + v[0] * ghost.dx + v[2] * ghost.dy,
        v[5] + v[1] * ghost.dx + v[3] * ghost.dy,
    ];
    ERASE_FADE.with(|fade| fade.set(crate::engine::ONION_OPACITY));
    REVEAL.with(|playing| playing.set(None));
    for element in &ghost.elements {
        paint_element(ctx, shifted, element, view);
    }
    ctx.restore();
    // `restore` put the context back; the caches still hold what was set inside.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ERASE_FADE.with(|fade| fade.set(1.0));
}

/// The paper a picture is painted on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sheet {
    /// Painted here, under everything.
    Painted,
    /// Not painted here, but the picture is laid over a sheet that is: a run of a
    /// thumbnail (`thumbnail.rs`). Its ink is the ink of that sheet.
    Beneath,
    /// None at all, now or later: an export that asked for no background, whose colours
    /// are the stored ones.
    None,
}

impl Sheet {
    /// The sheet of an export whose options say `background`.
    pub(crate) fn of(background: bool) -> Self {
        if background {
            Self::Painted
        } else {
            Self::None
        }
    }
}

/// Draws the static scene — background, grid, elements, frame names — into `ctx`: a picture
/// that is whole as it is, for an export, a thumbnail, or a screen with no layer behind it.
pub(crate) fn paint_static(ctx: &CanvasRenderingContext2d, view: &PaintView, sheet: Sheet) {
    paint_board(ctx, view, None, sheet);
    paint_frame_names(ctx, view);
}

/// Draws the board — background, grid, elements — into `ctx`, without the frames' names:
/// what the kept picture is of. A name is a fixed size on the screen and over everything, so
/// it is painted after each copy of the picture, where the camera is then. In it, nothing
/// could be painted over the picture without covering a name, and a name was blown up or
/// shrunk with the rest while the camera moved.
///
/// `only` limits it to the strips that have just come into view — elements outside them
/// are skipped rather than clipped, because a clipped draw still builds every path before
/// the rasteriser discards it. Only the frames in motion pass strips, over a moved
/// picture that the frame after the motion replaces: see the note on
/// `LayerPlan::Scroll` in `paint` for why the persistent layer is never patched this way.
///
/// `sheet` is the paper. It is painted everywhere the picture is shown and off only for an
/// export that asked for none (`crate::wasm::export`), which leaves the fresh canvas as
/// transparent as it already was rather than filling it with something. An export is one
/// whole-scene pass with `only` empty: the layers above exist to keep a moving camera cheap
/// between frames, which is the opposite of what a one-shot export wants.
fn paint_board(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    only: Option<&[crate::scene::geometry::Rect]>,
    sheet: Sheet,
) {
    let dpr = view.dpr;
    // Here as well as at the top of a frame: an export paints through this function
    // without a frame, and may come before the first frame after `setTheme`.
    follow_ink(&view.theme, sheet != Sheet::None);
    let around = PICTURE.with(|picture| picture.replace(view.painted_for));
    // A fresh context has none of the state the cache believes it set.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);

    ctx.save();
    if let Some(rects) = only {
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        // Cleared before the clip is set, not after. A clipped clear antialiases against
        // the clip edge, so the boundary pixel ends up a blend of the shifted old content
        // and the new — a seam one pixel wide, which then travels with the picture on
        // every later scroll. Clearing the exact integer rectangle first means those
        // pixels are fully replaced rather than blended into.
        for rect in rects {
            ctx.clear_rect(rect.x, rect.y, rect.width, rect.height);
        }
        ctx.begin_path();
        for rect in rects {
            ctx.rect(rect.x, rect.y, rect.width, rect.height);
        }
        ctx.clip();
    }

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, view.width, view.height);
    if sheet == Sheet::Painted {
        set_fill(ctx, &view.theme.background);
        ctx.fill_rect(0.0, 0.0, view.width, view.height);
    }
    paint_grid(ctx, view);

    let elements: Vec<&DrawElement> = match only {
        Some(rects) => view
            .elements
            .iter()
            .filter(|element| intersects_any(device_bounds(view, element), rects))
            .copied()
            .collect(),
        // Moving, the frame holds what is around the screen too (`motion_cull`). On
        // screen where the show has a thing, as the frame was culled (`paint_view`): by
        // its box at rest, what an act had carried into sight went out of the picture
        // for as long as the camera moved.
        None if view.in_motion => {
            let screen = crate::camera::visible_world_rect(view.camera, view.width, view.height);
            view.elements
                .iter()
                .filter(|element| {
                    crate::render::bounds::intersects_viewport_shown(
                        element,
                        view.motion.get(element.id.as_str()),
                        &screen,
                    )
                })
                .copied()
                .collect()
        }
        None => view.elements.clone(),
    };
    paint_elements(ctx, view, &elements);
    ctx.restore();
    PICTURE.with(|picture| picture.set(around));
}

/// Paints `parts` of the kept picture again, where the board changed
/// (`render/append.rs` › `plan_repair`): everything that has ink in them, on paper, in the
/// second canvas, and from there the parts alone into the picture.
///
/// Not in place, cut to the parts. A canvas cut to a box smooths what crosses its edge
/// another way — along the edge, and all along a line that crosses it — so a part painted
/// under a cut is a shade off the board painted whole, and stays so. Nothing is cut here:
/// each thing is painted as the whole board has it, past the parts, into a canvas that is
/// never shown, and whole pixels are copied.
fn repair_picture(
    layers: &mut Layers,
    view: &PaintView,
    parts: &[crate::scene::geometry::Rect],
) -> Option<()> {
    if parts.is_empty() {
        return Some(());
    }
    if layers.above.is_none() {
        layers.above = make_layer(layers.device.0, layers.device.1);
    }
    let (scratch, ctx) = layers.above.as_ref()?;
    follow_ink(&view.theme, true);
    let around = PICTURE.with(|picture| picture.replace(view.painted_for));
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.save();
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    set_fill(ctx, &view.theme.background);
    for part in parts {
        ctx.clear_rect(part.x, part.y, part.width, part.height);
        ctx.fill_rect(part.x, part.y, part.width, part.height);
    }
    let _ = ctx.set_transform(view.dpr, 0.0, 0.0, view.dpr, 0.0, 0.0);
    paint_grid(ctx, view);
    let inked: Vec<&DrawElement> = (view.elements.iter())
        .filter(|element| crate::render::append::is_inked_in(view, element, parts))
        .copied()
        .collect();
    paint_elements(ctx, view, &inked);
    ctx.restore();
    PICTURE.with(|picture| picture.set(around));

    let front = &layers.front_ctx;
    STATE.with(|s| s.borrow_mut().reset());
    front.set_global_alpha(1.0);
    let _ = front.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    for part in parts {
        let (x, y, w, h) = (part.x, part.y, part.width, part.height);
        front.clear_rect(x, y, w, h);
        let _ = front
            .draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                scratch, x, y, w, h, x, y, w, h,
            );
    }
    Some(())
}

impl Painter for CanvasPainter<'_> {
    fn paint(&mut self, view: &PaintView) {
        use crate::render::append::{plan_moving, plan_slices, plan_still, Kept, Strips};
        use crate::render::scroll::{is_on_the_screen, over_the_picture, LayerPlan};

        follow_ink(&view.theme, true);
        PICTURE.with(|picture| picture.set(view.painted_for));
        let ctx = self.ctx;
        let dpr = view.dpr;
        let device = (
            (view.width * dpr).round().max(1.0) as u32,
            (view.height * dpr).round().max(1.0) as u32,
        );
        let key = layer_key(view);
        let unfinished = std::cell::Cell::new(false);

        let drew_everything = LAYERS.with(|cell| {
            let mut slot = cell.borrow_mut();
            // A layer of the wrong size is no layer at all.
            if slot.as_ref().is_none_or(|l| l.device != device) {
                let (front, front_ctx) = make_layer(device.0, device.1)?;
                *slot = Some(Layers {
                    front,
                    front_ctx,
                    // Nothing has been drawn into it, so it holds no frame. Saying so is
                    // what makes the plan below a `Redraw` instead of a `Reuse` of an
                    // empty canvas.
                    painted: None,
                    device,
                    over: None,
                    above: None,
                    above_painted: None,
                    base: None,
                    lifted: Vec::new(),
                    slices: None,
                    later: None,
                });
            }
            let layers = slot.as_mut().expect("just built");

            // What a gesture or a show changes at every frame is drawn over kept
            // pictures of the rest. Not a show under a moving camera: no kept picture
            // outlives a frame of that, and painting two of them and the span is more
            // than painting the screen once — which is what the frames below do, as they
            // did before a show kept anything.
            let live = !view.live.is_empty() && !(view.showing && view.in_motion);
            // A second canvas the size of the board is not held for a board at rest. While
            // the camera moves it is, with nothing kept in it, for the picture to be carried
            // through.
            // Nor while the exact picture is being painted into it, a part a frame.
            let (slices, later) = (layers.slices.take(), layers.later.take());
            let spare_is_free = !live || layers.above_painted.is_none();
            if !view.in_motion && slices.is_none() && later.is_none() && spare_is_free {
                layers.above = None;
            }
            if live {
                return Some(paint_live(ctx, layers, view, device));
            }
            layers.above_painted = None;

            // While the camera is moving, the last picture moved or scaled to where the
            // camera is now, instead of the whole board painted again — see `plan_moving`.
            let on_its_way = later.as_ref().map(|later| later.slices.camera);
            let moving = plan_moving(&mut layers.painted, &mut layers.base, view, on_its_way);
            if let Some(moving) = moving {
                let (mut blit, mut strips) = (moving.blit, Strips::Painted);
                let repainted = match moving.kept {
                    Kept::AsItIs => false,
                    Kept::Carried(carry) => {
                        if carry_picture(layers, view, &carry).is_none() {
                            // The picture is still where it was, and recorded elsewhere.
                            layers.painted = None;
                            return None;
                        }
                        false
                    }
                    Kept::Ahead(camera) => {
                        let ahead = PaintView {
                            camera,
                            ..view.clone()
                        };
                        paint_board(&layers.front_ctx, &ahead, None, Sheet::Painted);
                        true
                    }
                    Kept::Later(camera) => match paint_later(layers, view, key, later, camera) {
                        Some(later) if later.slices.done < later.slices.of => {
                            layers.later = Some(later);
                            strips = Strips::Bare;
                            unfinished.set(true);
                            false
                        }
                        // Whole, and the kept picture from here on. Or the canvas was
                        // refused, and it is painted at once, as it was before.
                        made => {
                            match (made, layers.above.take()) {
                                (Some(_), Some((canvas, canvas_ctx))) => {
                                    let front = std::mem::replace(&mut layers.front, canvas);
                                    let front_ctx =
                                        std::mem::replace(&mut layers.front_ctx, canvas_ctx);
                                    layers.above = Some((front, front_ctx));
                                }
                                (_, spare) => {
                                    layers.above = spare;
                                    let ahead = PaintView {
                                        camera,
                                        ..view.clone()
                                    };
                                    paint_board(&layers.front_ctx, &ahead, None, Sheet::Painted);
                                }
                            }
                            let scale = camera.scale;
                            let there = crate::render::scroll::LayerKey { scale, ..key };
                            layers.painted = Some((there, camera));
                            let whole = crate::render::append::PictureBase::whole(view);
                            layers.base = Some((whole, chrome_digest(view)));
                            let (w, h) = (f64::from(device.0), f64::from(device.1));
                            let reach = crate::render::scroll::Reach::HEAVY;
                            let shown = crate::render::scroll::plan_motion_within(
                                reach,
                                camera,
                                view.camera,
                                dpr,
                                w,
                                h,
                            );
                            let Some(shown) = shown else {
                                layers.painted = None;
                                return None;
                            };
                            blit = shown;
                            true
                        }
                    },
                };
                count_plan(u32::from(repainted), u32::from(!repainted), 0);
                show_kept(ctx, layers, view, &blit, strips);
                return Some(repainted);
            }

            let digest = chrome_digest(view);
            let appended = paint_on_top(layers, view, key, digest);
            let plan = plan_still(layers.painted, layers.base.as_ref(), view);
            let over = over_the_picture(view);
            let on_screen = is_on_the_screen(&plan, appended, layers.over, over);

            let full = match plan {
                LayerPlan::Reuse => {
                    count_plan(0, 0, 1);
                    // Nothing changed, nor the names over it: the canvas already
                    // holds this exact frame. Copying it onto itself would be a
                    // full-canvas memcpy to produce the picture that is already there.
                    // Unless the layer was just painted on: then the canvas does not
                    // have what is new yet.
                    if on_screen {
                        return Some(false);
                    }
                    false
                }
                // A picture moved by whole pixels is painted whole as well: joined to the
                // strips it does not reach it is near enough under a moving camera and no
                // further (`plan_moving`). Patched through a clip and kept, it left a seam
                // along the clip edge that travelled and accumulated: `e2e/layer.spec.ts`
                // compares a panned frame against a freshly drawn one, exactly.
                // A heavy board that changed where it stands is repaired there, and is
                // whole: an edit, a peer's, what a hand put down.
                LayerPlan::Redraw | LayerPlan::Scroll { .. }
                    if crate::render::append::plan_repair(
                        layers.painted,
                        layers.base.as_ref(),
                        view,
                        &layers.lifted,
                    )
                    .and_then(|repair| repair_picture(layers, view, &repair.parts))
                    .is_some() =>
                {
                    count_plan(0, 0, 1);
                    layers.base = Some((crate::render::append::PictureBase::whole(view), digest));
                    false
                }
                LayerPlan::Redraw | LayerPlan::Scroll { .. } => {
                    // A board too heavy to paint inside a frame is painted a part a frame
                    // into the second canvas, with the picture it had shown where the camera
                    // is: whole in one frame, it stood still each time the camera came to rest.
                    // What the kept picture does not reach is left bare if the frames before
                    // this one left it so: for a picture on its way, or for this very one.
                    let this_one =
                        slices.filter(|slices| (slices.key, slices.camera) == (key, view.camera));
                    let bare = later.is_some() || this_one.is_some();
                    let sliced = plan_slices(layers.painted, view, bare)
                        .and_then(|shown| Some((shown, paint_slice(layers, view, key, this_one)?)));
                    match sliced {
                        Some(((blit, strips), mut slices)) if slices.done < slices.of => {
                            // Shown once, and again when what is over it changes: the
                            // picture under it is the same for as long as this one is made.
                            if slices.over.is_none() || slices.over != over {
                                show_kept(ctx, layers, view, &blit, strips);
                            }
                            slices.over = over;
                            layers.slices = Some(slices);
                            layers.over = None;
                            unfinished.set(true);
                            return Some(false);
                        }
                        Some(_) => {
                            if let Some((canvas, canvas_ctx)) = layers.above.take() {
                                layers.front = canvas;
                                layers.front_ctx = canvas_ctx;
                            }
                        }
                        None => {
                            paint_board(&layers.front_ctx, view, None, Sheet::Painted);
                            if !view.in_motion {
                                layers.above = None;
                            }
                        }
                    }
                    count_plan(1, 0, 0);
                    layers.base = Some((crate::render::append::PictureBase::whole(view), digest));
                    true
                }
            };
            // Recorded only here, after the arm above has actually painted into it.
            layers.painted = Some((key, view.camera));
            layers.over = over;

            // The layer, one device pixel to one device pixel.
            STATE.with(|s| s.borrow_mut().reset());
            FONT.with(|f| *f.borrow_mut() = None);
            ctx.set_global_alpha(1.0);
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            ctx.clear_rect(0.0, 0.0, f64::from(device.0), f64::from(device.1));
            let _ = ctx.draw_image_with_html_canvas_element(&layers.front, 0.0, 0.0);
            paint_frame_names(ctx, view);
            Some(full)
        });

        // No layer — no document, no context, a browser that refused the canvas. Draw
        // straight to the target rather than showing nothing.
        let drew_everything = match drew_everything {
            Some(full) => full,
            None => {
                paint_static(ctx, view, Sheet::Painted);
                true
            }
        };

        // Only after a full redraw. On a reuse nothing was asked of the caches, and on a
        // scroll only the strip was — so "what this frame used" is not the set to keep.
        self.whole = drew_everything;
        self.unfinished = unfinished.get();
        if drew_everything {
            evict_paths(view);
            evict_images(&view.elements);
        }

        paint_flowchart_pending(ctx, view);
        STATE.with(|s| s.borrow_mut().reset());
        FONT.with(|f| *f.borrow_mut() = None);
        super::film_api::paint_bars(ctx, &view.theme.background, &view.film_bars);
        paint_hand(ctx, view);
        let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        paint_overlay(ctx, view);
        // Last, so the beam is over the selection chrome as well as the drawing. It is
        // pointing at the board, so nothing on the board should cover it.
        paint_laser(ctx, view);
        paint_eraser_ring(ctx, view);
        PICTURE.with(|picture| picture.set(PaintedFor::File));
    }
}

/// The hand that is drawing the scene being played: its strokes, by the painter every
/// stroke on the board goes through, over the finished picture.
fn paint_hand(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    let Some(hand) = &view.hand else {
        return;
    };
    let dpr = view.dpr;
    let device = mul([dpr, 0.0, 0.0, dpr, 0.0, 0.0], hand.matrix);
    DETAIL_SCALE.with(|scale| scale.set(device[0].hypot(device[1])));
    for stroke in hand.strokes.iter() {
        paint_freedraw(ctx, device, stroke);
    }
    STATE.with(|s| s.borrow_mut().reset());
}

/// The eraser's ring: a circle at the pointer as wide as the eraser reaches.
///
/// Its centre and radius arrive in screen pixels and are drawn as given — the radius is
/// the number the sweep tests with, so what is inside the ring is what goes. Two strokes,
/// a light one under a dark one, because the ring crosses whatever is on the board and
/// one colour disappears against half of it. The dark line sits on the last pixel inside
/// the reach, so its outer edge is where the eraser stops.
fn paint_eraser_ring(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    let Some((at, radius)) = view.eraser_ring else {
        return;
    };
    let radius = (radius - 0.5).max(0.5);
    ctx.save();
    let _ = ctx.set_line_dash(&dash_js(None));
    for (color, width) in [("rgba(255,255,255,0.85)", 3.0), ("rgba(0,0,0,0.75)", 1.0)] {
        set_stroke(ctx, color);
        ctx.set_line_width(width);
        ctx.begin_path();
        let _ = ctx.arc(at.x, at.y, radius, 0.0, std::f64::consts::TAU);
        ctx.stroke();
    }
    ctx.restore();
}

/// The flowchart cluster previewed while Ctrl/Cmd is held, faded as Excalidraw paints its
/// `pendingFlowchartNodes` (`renderElement.ts@1118751f:185-192`). Over the cached layer
/// rather than in it: the cluster changes on every press and the board beneath it does
/// not, so a press on a board of any size repaints a handful of shapes, not the board.
fn paint_flowchart_pending(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.flowchart_pending.is_empty() {
        return;
    }
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
    ctx.save();
    paint_elements_faded(ctx, view, &view.flowchart_pending, true);
    ctx.restore();
}

/// Frame names, written above each frame.
///
/// At a fixed size on screen rather than in world units, because a name is a label on the
/// board rather than something drawn on it — zooming out to see the whole layout is
/// exactly when you most need to read which frame is which.
fn paint_frame_names(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.frame_names.is_empty() {
        return;
    }
    // What was painted last may have been on the kept picture's context and not on this one.
    STATE.with(|s| s.borrow_mut().reset());
    ctx.save();
    let _ = ctx.set_transform(view.dpr, 0.0, 0.0, view.dpr, 0.0, 0.0);
    set_fill(ctx, &view.theme.frame_name);
    ctx.set_font(&crate::render::font_string(
        crate::scene::FRAME_NAME_FONT_SIZE,
    ));
    ctx.set_text_baseline("alphabetic");
    // Set, not inherited: `paint_text` leaves its own alignment on the context — setting it
    // per element and resetting it after would cost a call across the WASM boundary per
    // text — so every other text painter sets its own. After a centred label every name
    // sat centred on its frame's left edge, half outside it.
    ctx.set_text_align("left");
    for (anchor, name, frame) in &view.frame_names {
        // Set for each name, not inherited: the last element painted leaves its own
        // alpha behind, which faded every name whenever the eraser had marked it. A
        // name fades with its own frame, as Excalidraw's `renderFrameNames` does.
        ctx.set_global_alpha(if view.erasing.contains(frame) {
            READY_TO_ERASE_OPACITY
        } else {
            1.0
        });
        let at = crate::world_to_screen(view.camera, anchor.x, anchor.y);
        let _ = ctx.fill_text(name, at.x, at.y);
    }
    ctx.restore();
    // Neither cache matches what the context holds any longer.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
}

/// Laser trails, filled.
///
/// Each outline arrives already shaped by the engine — a closed loop whose width varies
/// along its length — so there is nothing to compute here and nothing a second host could
/// get differently. Filled rather than stroked: a stroke has one width, and the whole
/// point of the trail is that it tapers.
fn paint_laser(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    // The others' first, so a trail of one's own stays on top of theirs.
    for (color, outlines) in &view.peer_lasers {
        fill_outlines(ctx, view, color, outlines);
    }
    fill_outlines(ctx, view, &view.laser_color, &view.laser);
}

fn fill_outlines(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    color: &str,
    outlines: &[Vec<crate::interaction::LaserPoint>],
) {
    if outlines.is_empty() {
        return;
    }
    ctx.save();
    set_fill(ctx, color);
    for outline in outlines {
        let Some(first) = outline.first() else {
            continue;
        };
        let start = crate::world_to_screen(view.camera, first.x, first.y);
        ctx.begin_path();
        ctx.move_to(start.x, start.y);
        for point in &outline[1..] {
            let screen = crate::world_to_screen(view.camera, point.x, point.y);
            ctx.line_to(screen.x, screen.y);
        }
        ctx.close_path();
        ctx.fill();
    }
    ctx.restore();
}

/// Draws the grid, when there is one to draw.
///
/// Two passes, minor lines then major, so every `step`-th line reads as heavier. A single
/// uniform weight is what makes a fine grid turn into a grey wash at anything but the
/// coarsest spacing — the emphasis is what you count squares against.
///
/// The spacing is in **world** units and converted here, so the grid belongs to the
/// drawing rather than to the viewport: zoom in and the squares grow with the shapes,
/// and a line stays on the same world coordinate while you pan.
fn paint_grid(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if !view.grid.enabled {
        return;
    }

    let world_size = view.grid.effective_size();
    let spacing = world_size * view.camera.scale;
    // Below a few pixels apart the lines merge into a solid field, which is worse than
    // no grid at all.
    if spacing < 4.0 {
        return;
    }

    let step = view.grid.step.max(1) as i64;
    let is_major = |n: i64| step > 1 && n.rem_euclid(step) == 0;
    // When the minor lines would be too dense to tell apart, draw only the majors —
    // those are `step` times further apart, so they stay legible.
    let draw_minors = spacing >= 8.0 || step == 1;

    let to_screen_x = |wx: f64| wx * view.camera.scale + view.camera.x;
    let to_screen_y = |wy: f64| wy * view.camera.scale + view.camera.y;

    // The inclusive index range whose lines fall inside the viewport.
    let i0 = ((-view.camera.x / view.camera.scale) / world_size).floor() as i64;
    let i1 = (((view.width - view.camera.x) / view.camera.scale) / world_size).ceil() as i64;
    let j0 = ((-view.camera.y / view.camera.scale) / world_size).floor() as i64;
    let j1 = (((view.height - view.camera.y) / view.camera.scale) / world_size).ceil() as i64;

    for major in [false, true] {
        if (!major && !draw_minors) || (major && step == 1) {
            continue;
        }

        ctx.save();
        set_stroke(ctx, &view.theme.grid);
        // The theme colour is tuned for the minor lines; a major is the same hue drawn
        // heavier rather than a second colour, so a custom grid colour stays coherent.
        ctx.set_line_width(if major { 1.6 } else { 1.0 });
        ctx.set_global_alpha(if major { 1.0 } else { 0.6 });
        ctx.begin_path();

        for i in i0..=i1 {
            if is_major(i) == major {
                let px = to_screen_x(i as f64 * world_size).round() + 0.5;
                ctx.move_to(px, 0.0);
                ctx.line_to(px, view.height);
            }
        }
        for j in j0..=j1 {
            if is_major(j) == major {
                let py = to_screen_y(j as f64 * world_size).round() + 0.5;
                ctx.move_to(0.0, py);
                ctx.line_to(view.width, py);
            }
        }

        ctx.stroke();
        ctx.restore();
    }
}

fn paint_element(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    frame: &PaintView,
) {
    PAINTED.with(|painted| painted.set(painted.get() + 1));
    match element.kind {
        DrawElementType::Line | DrawElementType::Arrow => match frame.linear_label(element) {
            Some(label) => paint_linear_around(ctx, view, element, label, &frame.theme.background),
            None => paint_linear(ctx, view, element, &frame.theme.background),
        },
        DrawElementType::Freedraw => paint_freedraw(ctx, view, element),
        DrawElementType::Image => paint_image(ctx, view, element),
        DrawElementType::Text => paint_text(ctx, view, element, frame.text_cache),
        DrawElementType::StickyNote => paint_sticky(ctx, view, element),
        _ => paint_shape(ctx, view, element),
    }
}

/// A sticky note, painted directly as the oracle paints one (`renderElement.ts@1118751f:
/// 387-472`): its shadow, its paper, an edge shadow clipped to the paper, and the date in
/// its ink. Never through rough.js.
fn paint_sticky(ctx: &CanvasRenderingContext2d, view: [f64; 6], element: &DrawElement) {
    use crate::scene::sticky::{
        sticky_footer, STICKY_NOTE_EDGE_SHADOW_OPACITY, STICKY_NOTE_FOOTER_FONT_FAMILY,
        STICKY_NOTE_SHADOW_OPACITY,
    };
    if element.width == 0.0 && element.height == 0.0 {
        return;
    }
    with_element_transform(ctx, view, element, || {
        // Far larger than the canvas: its paper and its shadow clipped here, as a shape
        // is (`render/deep.rs`), and nothing of them left to a canvas that would drop
        // them. The shading along its edge is not drawn: far inside a note there is no
        // edge in sight, and where there is, it is a line of a note a thousand screens
        // wide. The date below is drawn as ever.
        if let Some(deep) = Deep::of(ctx, element) {
            for (shadow, colour) in [
                (true, format!("rgba(0, 0, 0, {STICKY_NOTE_SHADOW_OPACITY})")),
                (false, element.background_color.clone()),
            ] {
                let commands = crate::scene::sticky::sticky_path_commands(element, shadow);
                // The shadow is not ink and the paper is, as below.
                if shadow {
                    set_fill(ctx, &colour);
                } else {
                    set_ink_fill(ctx, &colour);
                }
                deep.fill_outlines(ctx, sticky_steps(&commands));
            }
        } else {
            let Some(shadow) = sticky_outline(element, true) else {
                return;
            };
            set_fill(ctx, &format!("rgba(0, 0, 0, {STICKY_NOTE_SHADOW_OPACITY})"));
            ctx.fill_with_path_2d(&shadow);

            let Some(paper) = sticky_outline(element, false) else {
                return;
            };
            set_ink_fill(ctx, &element.background_color);
            ctx.fill_with_path_2d(&paper);

            // Set raw inside the save: `restore` puts back what the caches believe is set.
            ctx.save();
            ctx.clip_with_path_2d(&paper);
            ctx.set_line_width(crate::scene::sticky::sticky_edge_width(element));
            let _ = ctx.set_line_dash(&js_sys::Array::new());
            let _ = js_sys::Reflect::set(
                ctx.as_ref(),
                &JsValue::from_str("strokeStyle"),
                &JsValue::from_str(&format!("rgba(0, 0, 0, {STICKY_NOTE_EDGE_SHADOW_OPACITY})")),
            );
            ctx.stroke_with_path(&paper);
            ctx.restore();
        }

        if let Some(footer) = sticky_footer(element, frame_now()) {
            // The 100% note's date, scaled with the note: a canvas cannot paint the font
            // of a tenth of a pixel a note made at 10,000% would ask for (`font::shaped`).
            let by = crate::text::layout::unit_of(element);
            ctx.set_font(&format!(
                "{}px {STICKY_NOTE_FOOTER_FONT_FAMILY}",
                footer.font_size / by
            ));
            FONT.with(|f| *f.borrow_mut() = None);
            ctx.set_text_align("right");
            ctx.set_text_baseline("alphabetic");
            set_ink_fill(ctx, &element.stroke_color);
            if by != 1.0 {
                let _ = ctx.scale(by, by);
            }
            let _ = ctx.fill_text(&footer.text, footer.x / by, footer.y / by);
        }
    });
}

/// The cached outline for `element`'s paper (`shadow = false`) or its shadow, built once
/// per distinct [`crate::scene::sticky::sticky_fingerprint`] and reused every later frame.
///
/// Mirrors what `replay` keeps for rough shapes and `paint_freedraw` for strokes — see
/// `BoardPaths`.
fn sticky_outline(element: &DrawElement, shadow: bool) -> Option<Path2d> {
    let fingerprint = crate::scene::sticky::sticky_fingerprint(element, shadow);
    PATHS.with(|cache| {
        let notes = &mut cache.borrow_mut().notes;
        count_path_lookup(notes.has(fingerprint));
        notes
            .get_or_make(fingerprint, || {
                build_sticky_path(&crate::scene::sticky::sticky_path_commands(element, shadow))
            })
            .clone()
    })
}

/// A note's outline as the steps `render::deep` flattens: what `build_sticky_path` hands
/// a canvas, with each quadratic as the cubic it is.
fn sticky_steps(
    commands: &[crate::scene::sticky::StickyPathCommand],
) -> Vec<crate::render::deep::Step> {
    use crate::render::deep::{quadratic, Step};
    use crate::scene::sticky::StickyPathCommand;
    let mut pen = [0.0, 0.0];
    commands
        .iter()
        .map(|command| match *command {
            StickyPathCommand::Move(point) => {
                pen = [point.x, point.y];
                Step::Move(pen)
            }
            StickyPathCommand::Line(point) => {
                pen = [point.x, point.y];
                Step::Line(pen)
            }
            StickyPathCommand::Quadratic { control, point } => {
                let step = quadratic(pen, [control.x, control.y], [point.x, point.y]);
                pen = [point.x, point.y];
                step
            }
        })
        .collect()
}

/// Traces a note's outline (`drawStickyNotePath`) into a fresh `Path2D`, closed.
fn build_sticky_path(commands: &[crate::scene::sticky::StickyPathCommand]) -> Option<Path2d> {
    use crate::scene::sticky::StickyPathCommand;
    let path = new_path()?;
    for command in commands {
        match *command {
            StickyPathCommand::Move(point) => path.move_to(point.x, point.y),
            StickyPathCommand::Line(point) => path.line_to(point.x, point.y),
            StickyPathCommand::Quadratic { control, point } => {
                path.quadratic_curve_to(control.x, control.y, point.x, point.y);
            }
        }
    }
    path.close_path();
    Some(path)
}

/// A line or arrow with its stroke cut away under its label, as the oracle clips it
/// (`renderElement.ts@1118751f:784-812`; there only an arrow takes a label, here a line
/// can too, and is cut the same way): an even-odd region of a box around the arrow
/// less the label's padded box — here a clockwise box and a counter-clockwise hole under
/// the default non-zero rule, which is the same region.
///
/// It replaces a backdrop painted behind the label in the board's colour, which covered
/// whatever else lay under an arrow's label, not only the arrow.
fn paint_linear_around(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    label: &DrawElement,
    background: &str,
) {
    let hole = crate::render::label_hole(label);
    let reach = crate::render::label_cut_reach(element);
    ctx.save();
    // In the world — and, while a scene is played, wherever the show has carried the
    // arrow: its label rides it (`scene/motion.rs`), so the gap goes with the words.
    let world = PLACED
        .with(std::cell::Cell::get)
        .map_or(view, |shown| mul(view, shown.lead));
    let _ = ctx.set_transform(world[0], world[1], world[2], world[3], world[4], world[5]);
    ctx.begin_path();
    ctx.rect(reach.x, reach.y, reach.width, reach.height);
    ctx.move_to(hole.x, hole.y);
    ctx.line_to(hole.x, hole.y + hole.height);
    ctx.line_to(hole.x + hole.width, hole.y + hole.height);
    ctx.line_to(hole.x + hole.width, hole.y);
    ctx.close_path();
    ctx.clip();
    paint_linear(ctx, view, element, background);
    ctx.restore();
    // `restore` put back what the caches believe was set inside.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
}

/// Paints a rectangle, diamond or ellipse as rough.js would.
///
/// Previously this issued `ctx.rect()` / `ctx.ellipse()` directly, which is why every
/// shape came out with crisp CAD edges and why `seed`, `roughness` and `fillStyle` were
/// stored on the element and read by nothing.
fn paint_shape(ctx: &CanvasRenderingContext2d, view: [f64; 6], element: &DrawElement) {
    if element.width == 0.0 && element.height == 0.0 {
        return;
    }
    with_element_transform(ctx, view, element, || replay(ctx, element));
}

/// Paints a line or arrow, including every point of a multi-point path.
///
/// The previous implementation drew one `move_to`/`line_to` between the two endpoints,
/// so a multi-point line rendered as a straight segment, dashes were ignored, and
/// `default_arrowhead` was computed and discarded (`let _ = ...`) so arrows were
/// indistinguishable from lines on screen while the SVG export drew them correctly.
fn paint_linear(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    background: &str,
) {
    with_element_transform(ctx, view, element, || {
        replay(ctx, element);
        // An arrow's head is put on once its line is drawn, as a hand would.
        let line_drawn = tracing(element).is_none_or(|progress| outline_progress(progress) >= 1.0);
        if element.kind == DrawElementType::Arrow && line_drawn {
            paint_arrowheads(ctx, element, background);
        }
    });
}

/// Draws one arrowhead primitive: a rough shape generated fresh (see the seeding note on
/// [`crate::render::arrowheads`]), then painted through the same `Op` → `Path2d` step the
/// body uses ([`build_paths`]), so a `path` set is stroked and a `fillPath` filled —
/// exactly [`replay`]'s own rule, just with the primitive's own colours instead of the
/// element's.
fn paint_arrowhead_primitive(
    ctx: &CanvasRenderingContext2d,
    element: &DrawElement,
    base: &RoughOptions,
    dotted_dash: Option<[f64; 2]>,
    primitive: &ArrowheadPrimitive,
    background: &str,
) {
    let drawable = arrowhead_drawable(base, primitive);

    for (kind, path) in build_paths(&drawable) {
        match kind {
            OpSetKind::Path => {
                set_ink_stroke(ctx, &element.stroke_color);
                set_line_width_cached(ctx, element.stroke_width);
                let dash = match primitive {
                    ArrowheadPrimitive::Line(_) => dotted_dash,
                    _ => None,
                };
                set_dash_cached(ctx, dash);
                stroke_ink(ctx, &path);
            }
            OpSetKind::FillPath => {
                let role = match primitive {
                    ArrowheadPrimitive::Polygon(_, role)
                    | ArrowheadPrimitive::Circle { role, .. } => *role,
                    ArrowheadPrimitive::Line(_) => FillRole::Solid,
                };
                // The two candidates of `arrowhead_fill_color`, set apart because they are
                // not the same kind of colour: the stroke is the element's and is drawn as
                // the theme draws ink, the hole is the sheet's and is the sheet's.
                match role {
                    FillRole::Solid => set_ink_fill(ctx, &element.stroke_color),
                    FillRole::Outline => set_fill(ctx, background),
                }
                set_dash_cached(ctx, None);
                ctx.fill_with_path_2d(&path);
            }
            // Neither shape is pattern-filled — always `Solid` (`arrowhead_options`).
            OpSetKind::FillSketch => {}
        }
    }
}

/// Strokes (and, for a triangle/diamond/circle head, fills) the arrowhead at each end
/// that has one.
///
/// Runs inside the element transform, so the points are element-local — the same space
/// the SVG exporter works in, which is what lets both consume one source
/// ([`arrowhead_shapes`]).
fn paint_arrowheads(ctx: &CanvasRenderingContext2d, element: &DrawElement, background: &str) {
    let points = element.points.as_deref().unwrap_or(&[]);
    if points.len() < 2 {
        return;
    }

    // The body's own rough curve was just drawn by `replay` — its ops are what
    // `getArrowheadPoints` reads a head's tip and direction from, not the element's raw
    // points (see the module doc on `crate::render::arrowheads`).
    let ops: Vec<Op> = if FRESH.with(std::cell::Cell::get) {
        // An arrow whose line a motion has reshaped: the same line [`replay_fresh`] drew,
        // generated again from the same points and the same seed, and kept nowhere.
        crate::render::shape::element_drawable(element)
            .map(|drawable| curve_path_ops(&drawable).to_vec())
    } else {
        SHAPES.with(|shapes| {
            shapes
                .borrow_mut()
                .get(element)
                .map(|drawable| curve_path_ops(drawable).to_vec())
        })
    }
    .unwrap_or_default();
    if ops.is_empty() {
        return;
    }

    let base = generate_rough_options(element, false);
    let dotted_dash = (element.stroke_style == StrokeStyle::Dotted)
        .then(|| arrowhead_dotted_dash(element.stroke_width));

    for (position, end) in [(Position::Start, "start"), (Position::End, "end")] {
        let kind = default_arrowhead(element, end);
        let size_scale = element.size_scale.unwrap_or(1.0);
        for primitive in arrowhead_shapes(
            points,
            element.stroke_width,
            &ops,
            position,
            kind,
            size_scale,
        ) {
            paint_arrowhead_primitive(ctx, element, &base, dotted_dash, &primitive, background);
        }
    }
}

fn paint_freedraw(ctx: &CanvasRenderingContext2d, view: [f64; 6], element: &DrawElement) {
    let points = element.points.as_deref().unwrap_or(&[]);
    if points.is_empty() {
        return;
    }
    let detail = DETAIL_SCALE.with(std::cell::Cell::get);
    // The outline is the 100% stroke's, and the canvas scales it (`freehand_outline`).
    let unit = crate::text::layout::unit_of(element);
    // A stroke cut in two at a joint: its ink at the cut is the whole stroke's
    // (`freehand::stroke_outline_cut`). And one that carries its own width is as wide as
    // the pen pressed (`freehand::stroke_outline_of`).
    let ink = crate::scene::rig::ink_of(element);
    let beyond = ink.beyond;
    // A loop with a colour: the colour first, under the ink, as the oracle paints its two
    // shapes in order (`renderElement.ts@1118751f:496-520`). The fill is a drawable like
    // any shape's (`render/shape.rs`), cached and brushed in the same way.
    let coloured = crate::render::opts::is_coloured_loop(element);
    let traced_or_reshaped = tracing(element).is_some() || FRESH.with(std::cell::Cell::get);
    if coloured && traced_or_reshaped {
        with_element_transform(ctx, view, element, || replay(ctx, element));
    }
    // Still being traced as its scene is played: the stroke so far, along its length. Not
    // cached, for the reason `replay_traced` is not. With a colour to lay in afterwards
    // the line takes the outline's share of the entrance, as a shape's does.
    if let Some(progress) = tracing(element) {
        let line = if coloured {
            outline_progress(progress)
        } else {
            progress
        };
        let traced = partial_points(points, line);
        if traced.len() < 2 {
            return;
        }
        // So far: its far end is where the pen is, not where a cut was. Pressed, place
        // for place, as the whole stroke is — the nib is as wide as the line will be.
        let pressed = partial_pressures(points, ink.pressed.own, line);
        let so_far = Ink {
            variability: ink.variability,
            points: &traced,
            beyond: Beyond {
                before: beyond.before,
                after: &[],
            },
            pressed: Pressed {
                own: &pressed,
                before: ink.pressed.before,
                after: &[],
            },
        };
        fill_stroke_fresh(ctx, view, element, so_far, unit, detail);
        return;
    }
    // A stroke its motion has reshaped (`Moved::deformed`): these points are this moment's
    // alone. Not cached, for the reason a traced one is not — the cache is keyed on the
    // points, and a stroke that waves would leave a path behind it at every frame.
    if FRESH.with(std::cell::Cell::get) {
        fill_stroke_fresh(ctx, view, element, ink, unit, detail);
        return;
    }
    let key = crate::render::path_data::freehand_key_of(ink, element.stroke_width, unit, detail);
    with_element_transform(ctx, view, element, || {
        // Through the one matrix, and the ink last: a size scale is laid on top of it. The
        // colour leaves it as it found it, far larger than the canvas too (`Deep::fill`).
        if coloured {
            replay(ctx, element);
        }
        // Far larger than the canvas: its outline clipped here, as a shape's is.
        if let Some(deep) = Deep::of(ctx, element) {
            let width = element.stroke_width;
            let steps = if ink.is_swept() || ink.dot(width).is_some() {
                crate::render::path_data::freehand_sweep(ink, width, unit, detail)
                    .map(|sweep| crate::render::deep::sweep_steps(&sweep))
                    .unwrap_or_default()
            } else {
                let at_100 = |samples: &[[f64; 2]]| -> Vec<[f64; 2]> {
                    samples.iter().map(|p| [p[0] / unit, p[1] / unit]).collect()
                };
                let (before, after) = (at_100(beyond.before), at_100(beyond.after));
                let (outline, corners) = crate::freehand::stroke_outline_of(
                    Ink {
                        points: &at_100(points),
                        beyond: Beyond {
                            before: &before,
                            after: &after,
                        },
                        ..ink
                    },
                    width / unit,
                    crate::freehand::THINNING,
                );
                if outline.len() < 3 {
                    return;
                }
                crate::render::deep::smooth_closed_steps_cornered(&outline, &corners)
            };
            // The outline is in the stroke's own units; the transform takes them too.
            let m = deep.matrix;
            let through_unit = [
                m[0] * unit,
                m[1] * unit,
                m[2] * unit,
                m[3] * unit,
                m[4],
                m[5],
            ];
            set_ink_fill(ctx, &element.stroke_color);
            let deep = Deep {
                matrix: through_unit,
                ..deep
            };
            fill_ink(|| deep.fill_outlines(ctx, steps));
            // `fill` put the context back to the matrix it was given: the stroke's own
            // is the one everything after this expects.
            let _ = ctx.set_transform(m[0], m[1], m[2], m[3], m[4], m[5]);
            return;
        }
        // Filled, not stroked. The width varies along the stroke — faster means thinner,
        // the way a real nib behaves — and `lineWidth` is one number for a whole path,
        // so the only way to draw a varying width is to fill the region between the two
        // sides of it.
        set_ink_fill(ctx, &element.stroke_color);
        fill_ink(|| {
            PATHS.with(|cache| {
                let strokes = &mut cache.borrow_mut().strokes;
                let path = strokes.get_or_make(key, || {
                    count_path_lookup(false);
                    freehand_path(ink, element.stroke_width, unit, detail)
                });
                if let Some(path) = path {
                    if unit != 1.0 {
                        let _ = ctx.scale(unit, unit);
                    }
                    ctx.fill_with_path_2d(path);
                }
            });
        });
    });
}

/// Fills the ink of a freehand stroke made from `ink`, built for this frame and kept
/// nowhere: a stroke so far while it is traced, or one a motion has reshaped.
fn fill_stroke_fresh(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    ink: Ink<'_>,
    unit: f64,
    detail: f64,
) {
    with_element_transform(ctx, view, element, || {
        set_ink_fill(ctx, &element.stroke_color);
        fill_ink(|| {
            if let Some(path) = freehand_path(ink, element.stroke_width, unit, detail) {
                if unit != 1.0 {
                    let _ = ctx.scale(unit, unit);
                }
                ctx.fill_with_path_2d(&path);
            }
        });
    });
}

/// The `Path2D` of a freehand stroke at one detail level, or `None` for a stroke with no
/// outline to fill.
///
/// Built once and kept: it depends on the samples and the width, not on where the stroke
/// is or how it is turned — those are the context's transform — so panning, zooming
/// within a level and dragging all reuse it. It used to be recomputed and replayed call
/// by call on every frame, for every stroke on the board.
/// The path a stroke is filled from, in the units of the stroke it stands for at 100%:
/// the caller scales the canvas by `size_scale` (`path_data::freehand_outline`).
fn freehand_path(
    ink: Ink<'_>,
    stroke_width: f64,
    size_scale: f64,
    detail_scale: f64,
) -> Option<Path2d> {
    let data = crate::render::path_data::freehand_path_data_of(
        ink,
        stroke_width,
        size_scale,
        detail_scale,
    )?;
    path_of(&data)
}

/// Draws a text element.
///
/// # The baseline
///
/// A text in a family is placed as the oracle places it: `alphabetic`, each line's
/// baseline at `i * lineHeightPx + getVerticalOffset` (`renderElement.ts@1118751f:626-676`),
/// which is what puts the glyphs where the box measured them. A text with none — every
/// board saved before families — keeps `"top"`, the top of each line on the top of its
/// line box, exactly as it has always been drawn. See [`crate::render::text_line_placement`].
///
/// # The letters
///
/// What is put down is the engine's plan ([`crate::render::lettering::text_plan`]), which
/// the SVG writes too: the font asked for, one run a line or one a letter where they are
/// spaced, a scale across for their width, and a stroke round them for a weight the face
/// has not got.
fn paint_text(
    ctx: &CanvasRenderingContext2d,
    view: [f64; 6],
    element: &DrawElement,
    cache: &crate::text::MeasureCache,
) {
    let text = element.text.as_deref().unwrap_or("");
    // Still being traced as its scene is played: letter by letter.
    let text = tracing(element).map_or(text, |progress| partial_text(text, progress));
    // Or coming in pieces: the lines that are there, each whole.
    let text = REVEAL
        .with(std::cell::Cell::get)
        .filter(|reveal| reveal.kind == EnterKind::Pieces)
        .map_or(text, |reveal| partial_lines(text, reveal.progress));
    if text.is_empty() {
        return;
    }
    let plan = crate::render::lettering::text_plan(
        element,
        text,
        &crate::text::Measure {
            cache,
            line_width: &super::measure_font_line,
        },
    );

    with_element_transform(ctx, view, element, || {
        let baseline = crate::render::text_baseline(element);
        if plan.thickening > 0.0 {
            let ink =
                INK.with(|ink| themed(ink.borrow_mut().drawn(&element.stroke_color)).into_owned());
            let (solid, through) = crate::export::palette::solid_and_alpha(&ink);
            let alpha = STATE.with(|s| s.borrow().alpha).unwrap_or(1.0);
            if through < 1.0 || alpha < 1.0 {
                paint_thickened_through(ctx, element, &plan, baseline, &solid, alpha * through);
                return;
            }
        }
        // In the font the text has at 100%, scaled: a canvas asked for a font of a fifth
        // of a pixel — a text typed at 10,000% — paints every glyph on one spot
        // (`font::shaped`). The measure asks for the same font, so the box still fits.
        set_font_cached(ctx, plan.font);
        if plan.by != 1.0 || plan.squeeze != 1.0 {
            let _ = ctx.scale(plan.by * plan.squeeze, plan.by);
        }
        ctx.set_text_baseline(baseline);
        set_ink_fill(ctx, &element.stroke_color);
        // The two used to be a hard-coded pair chosen by `container_id`: centre for a
        // label, left for anything else. They are element properties now, and the anchor
        // and the canvas setting have to be derived from the same value — `fill_text`
        // places the line's anchor at x, and which end that is depends on `textAlign`.
        ctx.set_text_align(crate::render::canvas_text_align(plan.align));
        if plan.thickening > 0.0 {
            set_ink_stroke(ctx, &element.stroke_color);
            set_line_width_cached(ctx, plan.thickening);
            set_dash_cached(ctx, None);
            // Its own, given back: every other stroke on this context has the corner a
            // context is made with.
            ctx.set_line_join("round");
        }
        put_down(ctx, &plan);
        if plan.thickening > 0.0 {
            ctx.set_line_join("miter");
        }
    });
}

/// Writes every run of `plan` on a context set for it: the letters, and the stroke round
/// them when they are thickened.
fn put_down(ctx: &CanvasRenderingContext2d, plan: &crate::render::lettering::TextPlan<'_>) {
    for line in &plan.lines {
        for &(x, run) in &line.runs {
            let _ = ctx.fill_text(run, x, line.y);
            if plan.thickening > 0.0 {
                let _ = ctx.stroke_text(run, x, line.y);
            }
        }
    }
}

/// A thickened text that something shows through: put together solid, off the board, and
/// laid on it in one go at `alpha`. The stroke lies over the fill along every edge, so
/// painted on the board itself at half strength each letter had a darker rim — and in the
/// SVG, whose opacity is the whole text's, it has none.
fn paint_thickened_through(
    ctx: &CanvasRenderingContext2d,
    element: &DrawElement,
    plan: &crate::render::lettering::TextPlan<'_>,
    baseline: &str,
    solid: &str,
    alpha: f64,
) {
    let matrix = ELEMENT_MATRIX.with(std::cell::Cell::get);
    // Its box, and the room letters take outside theirs: a stroke's half, an accent, a
    // tail. One letter's size on every side holds all of them.
    let air = crate::text::layout::font_size_of(element) * plan.squeeze.max(1.0);
    let (w, h) = (element.width.abs(), element.height.abs());
    let corners = [
        [-air, -air],
        [w + air, -air],
        [w + air, h + air],
        [-air, h + air],
    ];
    let letters = |layer: &CanvasRenderingContext2d| {
        layer.set_font(&crate::text::font::font_string(plan.font));
        let _ = layer.scale(plan.by * plan.squeeze, plan.by);
        layer.set_text_baseline(baseline);
        layer.set_text_align(crate::render::canvas_text_align(plan.align));
        let ink = color_value(solid);
        FILL_KEY
            .with(|key| js_sys::Reflect::set(layer.as_ref(), key, &ink))
            .ok();
        STROKE_KEY
            .with(|key| js_sys::Reflect::set(layer.as_ref(), key, &ink))
            .ok();
        layer.set_line_width(plan.thickening);
        layer.set_line_join("round");
        put_down(layer, plan);
    };
    set_alpha_cached(ctx, alpha);
    on_a_layer(ctx, matrix, corners, &letters, || letters(ctx));
    // With no canvas to be had the letters went straight on, in a font, a colour and a
    // width set past the caches.
    STATE.with(|s| s.borrow_mut().reset());
    FONT.with(|f| *f.borrow_mut() = None);
}

thread_local! {
    /// The font currently set, so `format!` and the property write only happen when the
    /// family or the size actually changes.
    static FONT: std::cell::RefCell<Option<crate::text::FontKey>> =
        const { std::cell::RefCell::new(None) };
}

/// Makes the next text painted set its font afresh — see `forget_measure_font`: a face
/// that has just loaded draws under the same `ctx.font` the fallback did.
pub(crate) fn forget_font(ctx: &CanvasRenderingContext2d) {
    ctx.set_font("1px serif");
    FONT.with(|f| *f.borrow_mut() = None);
}

fn set_font_cached(ctx: &CanvasRenderingContext2d, font: crate::text::FontKey) {
    FONT.with(|f| {
        let mut f = f.borrow_mut();
        if *f != Some(font) {
            // The same string the measurer uses. Drawing in one face while measuring
            // in another is how a text box ends up the wrong size for its glyphs.
            ctx.set_font(&crate::text::font::font_string(font));
            *f = Some(font);
        }
    });
}

/// Radius of a point handle on a line or arrow.
const POINT_HANDLE_R: f64 = 5.0;

/// Fill for the point being moved right now.
///
/// Excalidraw's `POINT_HANDLE_SELECTED_FILL` — `rgba(134, 131, 226, 0.9)`, read off
/// `interactiveScene.ts` at the pinned SHA. A resting joint is white and a moving one is
/// violet, which is the whole of what the colour is for: on a path whose points are a few
/// pixels apart, knowing which one is under the pointer is otherwise guesswork, and
/// letting go of the wrong one puts a bend somewhere nobody meant.
const POINT_HANDLE_ACTIVE_FILL: &str = "rgba(134, 131, 226, 0.9)";

/// Draws everything that is not the document itself: the marquee, snap guides, the
/// selection frame and handles, and the binding hint.
///
/// The selection UI is modelled on Excalidraw's, observed directly rather than guessed
/// at, because the differences are not cosmetic:
///
/// - A **line or arrow gets no bounding box at all** — just a circle on each point and
///   a filled circle at each midpoint. Scaling a box cannot express "point this end
///   somewhere else", and for a dead-horizontal arrow the box is degenerate so every
///   box handle lands on the same spot.
/// - A **shape gets four corner handles and a rotation handle**, not eight. Excalidraw
///   omits the cardinal handles by default; drawing them adds four targets that mostly
///   get in the way of the corners.
fn paint_overlay(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    // Under this engine's own chrome: what someone else holds is context, what you hold
    // is what you are working on.
    paint_peer_marks(ctx, view);

    set_stroke(ctx, &view.theme.accent);
    ctx.set_line_width(1.0);
    // Solid, said rather than assumed. The dash is sticky canvas state and the element
    // pass leaves it wherever the last element wanted it, so selecting a dashed or dotted
    // shape drew its own selection frame in that shape's dash — a frame made of widely
    // spaced dots, which reads as nothing at all. Every piece of chrome below that wants
    // something other than solid sets it and puts it back.
    set_dash_cached(ctx, None);

    if let Some(rect) = view.marquee {
        let tl = crate::world_to_screen(view.camera, rect.min_x, rect.min_y);
        let br = crate::world_to_screen(view.camera, rect.max_x, rect.max_y);
        ctx.save();
        ctx.set_global_alpha(0.12);
        set_fill(ctx, &view.theme.accent);
        ctx.fill_rect(tl.x, tl.y, br.x - tl.x, br.y - tl.y);
        ctx.set_global_alpha(1.0);
        ctx.stroke_rect(tl.x, tl.y, br.x - tl.x, br.y - tl.y);
        ctx.restore();
    }

    for guide in &view.snap_guides {
        let (a, b) = if guide.axis == Axis::X {
            (
                crate::world_to_screen(view.camera, guide.at, guide.from),
                crate::world_to_screen(view.camera, guide.at, guide.to),
            )
        } else {
            (
                crate::world_to_screen(view.camera, guide.from, guide.at),
                crate::world_to_screen(view.camera, guide.to, guide.at),
            )
        };
        ctx.begin_path();
        ctx.move_to(a.x, a.y);
        ctx.line_to(b.x, b.y);
        ctx.stroke();
    }

    paint_lasso(ctx, view);
    paint_binding_highlight(ctx, view);
    paint_frame_highlight(ctx, view);

    // A pose that moves what is selected: its frame where it is shown, and no handle.
    if let Some(posed) = view.posed {
        paint_posed_selection(ctx, view, posed);
        paint_joint_marks(ctx, view);
        return;
    }

    // A line of two points, or one open in the editor, is edited by its points and gets
    // no frame. A longer one keeps its frame, drawn over its points as the oracle draws
    // it (`interactiveScene.ts@1118751f:1805-1830`).
    if !view.linear_handles.is_empty() {
        paint_linear_handles(ctx, view);
        if !view.linear_handles_framed {
            // A line of two points has no frame, and has a joint like anything else.
            paint_joint_marks(ctx, view);
            return;
        }
    }

    if view.selected.len() == 1 {
        paint_shape_selection(ctx, view, view.selected[0]);
        paint_radius_handles(ctx, view);
    } else if view.selected.len() > 1 {
        paint_group_selection(ctx, view);
    }
    // Last, over the frame and its handles: a joint on a corner is still seen.
    paint_joint_marks(ctx, view);
}

/// The selection **where a pose shows it** (`engine/rig.rs` › `posed_selection`), in
/// place of its frame at rest: several things each traced along their own shape as
/// shown, with the dotted box round all of them; one thing its own frame, turned and
/// sized as it is shown — or its trace, when it is a line that has no frame.
///
/// **No handle**: none can be taken while the pose is on, and what is drawn here is
/// only what can be. The corners are the engine's, in the world; this converts them
/// and strokes.
fn paint_posed_selection(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    posed: crate::engine::PosedSelection,
) {
    if posed.several || posed.frame.is_none() {
        trace_outlines_where(ctx, view, &view.selected, MEMBER_OUTLINE_PX, true);
    }
    let Some(corners) = posed.frame else {
        return;
    };
    // Dotted round several, as the box round a multi-selection is at rest.
    set_dash_cached(ctx, posed.several.then_some([2.0, 2.0]));
    ctx.begin_path();
    for (index, corner) in corners.iter().enumerate() {
        let at = crate::world_to_screen(view.camera, corner.x, corner.y);
        if index == 0 {
            ctx.move_to(at.x, at.y);
        } else {
            ctx.line_to(at.x, at.y);
        }
    }
    ctx.close_path();
    ctx.stroke();
    set_dash_cached(ctx, None);
}

/// The radius of the ring a joint is shown as, in screen pixels: wider than a point
/// handle ([`POINT_HANDLE_R`]), so a joint on the end of a line is a ring round the
/// handle and not one more handle.
const JOINT_RING_R: f64 = 7.0;
/// The radius of the dot at its middle, and of the one where it is pinned.
const JOINT_DOT_R: f64 = 2.0;
/// The dashes of the line from a joint to what it is pinned to.
const JOINT_PIN_DASH: [f64; 2] = [4.0, 3.0];

/// The joints of what is selected (`engine/rig.rs` › `joint_marks`): for each a thin
/// dashed line to where the thing it is pinned to holds it, with a dot there, and over
/// that a ring at the joint with a dot at its middle.
///
/// Every size here is a number of screen pixels and the camera's scale is never in the
/// transform, so a joint is as big at 10% as at 3000%. The ring is the accent colour
/// over a wider one of the paper's, so it shows on ink of any colour in either theme.
/// The places are the engine's, in the world; this only converts and strokes.
///
/// Sticky state is put back as it was found: solid, one pixel, the accent.
fn paint_joint_marks(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.joint_marks.is_empty() {
        return;
    }
    paint_pinned_to(ctx, view);
    let full = std::f64::consts::PI * 2.0;
    let on_screen = |at: crate::camera::Point| crate::world_to_screen(view.camera, at.x, at.y);
    set_stroke(ctx, &view.theme.accent);
    set_fill(ctx, &view.theme.accent);
    ctx.set_line_width(1.0);
    for mark in &view.joint_marks {
        let Some(to) = mark.to.map(on_screen) else {
            continue;
        };
        let at = on_screen(mark.at);
        // From the ring's edge, not from its middle: what is inside the ring is the
        // joint, and the place it is on.
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        let away = dx.hypot(dy);
        if away > JOINT_RING_R {
            set_dash_cached(ctx, Some(JOINT_PIN_DASH));
            ctx.begin_path();
            ctx.move_to(
                at.x + dx / away * JOINT_RING_R,
                at.y + dy / away * JOINT_RING_R,
            );
            ctx.line_to(to.x, to.y);
            ctx.stroke();
            set_dash_cached(ctx, None);
        }
        ctx.begin_path();
        let _ = ctx.arc(to.x, to.y, JOINT_DOT_R, 0.0, full);
        ctx.fill();
    }
    for mark in &view.joint_marks {
        let at = on_screen(mark.at);
        ctx.begin_path();
        let _ = ctx.arc(at.x, at.y, JOINT_RING_R, 0.0, full);
        set_stroke(ctx, &view.theme.background);
        ctx.set_line_width(4.0);
        ctx.stroke();
        set_stroke(ctx, &view.theme.accent);
        ctx.set_line_width(2.0);
        ctx.stroke();
        ctx.begin_path();
        let _ = ctx.arc(at.x, at.y, JOINT_DOT_R, 0.0, full);
        ctx.fill();
    }
    ctx.set_line_width(1.0);
}

/// How wide the trace round what a joint is pinned to is, in CSS pixels — as wide as the
/// one round what a peer holds, because it lies on the thing's own line, which is as
/// often dark as not — and its dashes are the dashes of the line that runs to it
/// ([`JOINT_PIN_DASH`]), so the two read as one mark: "this, held by that".
const PINNED_TO_PX: f64 = 2.0;

/// What the selection is pinned to (`engine/rig.rs` › `pinned_to`), each traced along
/// its own shape in dashes of the accent colour — in the pose while an act is looked at,
/// where the thing is shown. On strokes that cross, the dashed line to a middle does not
/// say which of them holds the joint; the whole of it traced does.
fn paint_pinned_to(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.pinned_to.is_empty() {
        return;
    }
    set_stroke(ctx, &view.theme.accent);
    // The trace is drawn in the element's own units, where a pixel is `1 / scale`.
    let s = view.camera.scale.max(f64::MIN_POSITIVE);
    let dash = js_sys::Array::of2(
        &JsValue::from_f64(JOINT_PIN_DASH[0] / s),
        &JsValue::from_f64(JOINT_PIN_DASH[1] / s),
    );
    let _ = ctx.set_line_dash(&dash);
    trace_outlines_where(ctx, view, &view.pinned_to, PINNED_TO_PX, true);
    // Behind the cache's back, so put back as the cache has it: solid.
    let _ = ctx.set_line_dash(&dash_js(None));
    set_dash_cached(ctx, None);
}

/// The free-form selection loop, while one is being drawn.
///
/// Drawn closed — the segment back to the start is shown dashed — because that is the
/// loop the engine will actually test against. Leaving it open would let someone aim a
/// gap that does not exist.
fn paint_lasso(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.lasso.len() < 2 {
        return;
    }
    ctx.save();
    set_stroke(ctx, &view.theme.accent);
    ctx.set_line_width(1.0);

    ctx.begin_path();
    let first = crate::world_to_screen(view.camera, view.lasso[0].x, view.lasso[0].y);
    ctx.move_to(first.x, first.y);
    for p in &view.lasso[1..] {
        let s = crate::world_to_screen(view.camera, p.x, p.y);
        ctx.line_to(s.x, s.y);
    }
    ctx.stroke();

    // The closing segment, dashed so it reads as implied rather than drawn.
    let last = view.lasso[view.lasso.len() - 1];
    let end = crate::world_to_screen(view.camera, last.x, last.y);
    let _ = ctx.set_line_dash(&dash_js(Some([4.0, 4.0])));
    ctx.begin_path();
    ctx.move_to(end.x, end.y);
    ctx.line_to(first.x, first.y);
    ctx.stroke();

    // Shade the enclosed area, as the marquee does, so what is caught is visible.
    let _ = ctx.set_line_dash(&dash_js(None));
    ctx.set_global_alpha(0.1);
    set_fill(ctx, &view.theme.accent);
    ctx.begin_path();
    ctx.move_to(first.x, first.y);
    for p in &view.lasso[1..] {
        let s = crate::world_to_screen(view.camera, p.x, p.y);
        ctx.line_to(s.x, s.y);
    }
    ctx.close_path();
    ctx.fill();
    ctx.restore();
}

/// The frame and its handles for a single shape.
///
/// The frame sits `frame_pad` outside the element, not on it, so the element's own
/// outline is still a move target — and every handle drawn here comes from the same
/// [`selection_handles`] call the pointer code hit-tests against, so the two cannot
/// drift. They did: the cardinal handles were hit-testable but never painted, which made
/// grabbing the middle of an edge resize a shape you were only trying to move.
/// The outline around one element, turned with it.
///
/// Pulled out of [`paint_shape_selection`] because a multi-selection needs exactly this
/// and nothing else: Excalidraw gives every selected element its own border and *then*
/// draws the group's box around all of them (`interactiveScene.ts@1118751f:1864-1890` and
/// `:2027-2052`). Only the single-element case adds handles on top.
fn paint_element_outline(ctx: &CanvasRenderingContext2d, view: &PaintView, element: &DrawElement) {
    let corners = selection_corners_padded(element, view.handle_layout.frame_pad);
    ctx.begin_path();
    let first = crate::world_to_screen(view.camera, corners[0].x, corners[0].y);
    ctx.move_to(first.x, first.y);
    for corner in &corners[1..] {
        let p = crate::world_to_screen(view.camera, corner.x, corner.y);
        ctx.line_to(p.x, p.y);
    }
    ctx.close_path();
    ctx.stroke();
}

fn paint_shape_selection(ctx: &CanvasRenderingContext2d, view: &PaintView, element: &DrawElement) {
    paint_element_outline(ctx, view, element);

    let half = view.handle_px / 2.0;
    for point in selection_handles(element, view.handle_layout) {
        let s = crate::world_to_screen(view.camera, point.x, point.y);
        ctx.begin_path();
        if point.kind == HandleKind::Rotate {
            // A circle, so it reads as "turn" rather than "resize".
            let _ = ctx.arc(s.x, s.y, half, 0.0, std::f64::consts::PI * 2.0);
        } else {
            // Square to the *element*, not to the screen. Handle positions already turn
            // with the shape; leaving the boxes axis-aligned left them visibly askew
            // against a rotated frame, as if they belonged to something else.
            handle_square(ctx, s.x, s.y, half, element.angle);
        }
        set_fill(ctx, &view.theme.background);
        ctx.fill();
        ctx.stroke();
    }
}

/// Corner-radius handles: a small circle inside each corner of a selected rectangle.
///
/// Circles, where the resize handles are squares, so the two read as different tools at
/// a glance — one changes the size, the other the shape of the corner. Smaller than the
/// resize handles because they sit *inside* the shape, over the drawing. The one being
/// dragged takes the same focus fill as a moving line point.
fn paint_radius_handles(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.radius_handles.is_empty() {
        return;
    }
    set_dash_cached(ctx, None);
    for (corner, handle) in view.radius_handles.iter().enumerate() {
        let s = crate::world_to_screen(view.camera, handle.x, handle.y);
        ctx.begin_path();
        let _ = ctx.arc(s.x, s.y, RADIUS_HANDLE_R, 0.0, std::f64::consts::PI * 2.0);
        if view.active_radius_handle == Some(corner) {
            set_fill(ctx, POINT_HANDLE_ACTIVE_FILL);
        } else {
            set_fill(ctx, &view.theme.background);
        }
        ctx.fill();
        ctx.stroke();
    }
}

/// Radius of a corner-radius handle, in screen pixels.
const RADIUS_HANDLE_R: f64 = 4.0;

/// A `half`-radius square centred on `(cx, cy)` and turned by `angle`.
///
/// Built as an explicit path rather than `save`/`rotate`/`rect`/`restore`, which would be
/// four boundary crossings per handle instead of five cheap ones.
fn handle_square(ctx: &CanvasRenderingContext2d, cx: f64, cy: f64, half: f64, angle: f64) {
    if angle == 0.0 {
        ctx.rect(cx - half, cy - half, half * 2.0, half * 2.0);
        return;
    }
    let (sin, cos) = angle.sin_cos();
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
    let mut first = true;
    for (dx, dy) in corners {
        let x = cx + dx * cos - dy * sin;
        let y = cy + dx * sin + dy * cos;
        if first {
            ctx.move_to(x, y);
            first = false;
        } else {
            ctx.line_to(x, y);
        }
    }
    ctx.close_path();
}

/// How wide a member's trace is, in CSS pixels.
const MEMBER_OUTLINE_PX: f64 = 1.5;

/// Traces each member of a multi-selection along its own shape, in the selection colour.
///
/// It used to be a padded box around each member — Excalidraw's look — which on a board of
/// neighbouring shapes was a lattice of rectangles over everything, the same for a circle
/// as for a scribble, hiding what it was meant to point at. The trace is the shape itself:
/// the edge of a rectangle, the curve of an ellipse or a line, the ink of a stroke. See
/// [`crate::render::outline`].
fn paint_member_outlines(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    trace_outlines(ctx, view, &view.selected, MEMBER_OUTLINE_PX);
}

/// How wide the trace around what a peer holds is, in CSS pixels: wider than a member's,
/// because it has to read against whatever colour that peer was given.
const PEER_OUTLINE_PX: f64 = 2.0;

/// What other people hold, each traced in their colour with their name above it — the
/// way Figma shows who is working where. See `engine/peers.rs`.
fn paint_peer_marks(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    if view.peer_marks.is_empty() {
        return;
    }
    set_dash_cached(ctx, None);
    for mark in &view.peer_marks {
        // Set outside the trace's save/restore, so the cache and the context agree after.
        set_stroke(ctx, mark.color);
        trace_outlines(ctx, view, &mark.elements, PEER_OUTLINE_PX);
    }
    for mark in &view.peer_marks {
        paint_name_tag(ctx, view, mark);
    }
    // The tags set the font behind the cache's back.
    FONT.with(|f| *f.borrow_mut() = None);
}

/// Height of a peer's name tag, and the size of the name in it, in CSS pixels.
const NAME_TAG_PX: f64 = 18.0;
const NAME_TAG_FONT: &str = "600 11px system-ui, -apple-system, 'Segoe UI', sans-serif";

/// A peer's name on a tag of their colour, sitting on the top-left corner of what they
/// hold. At a fixed size on screen, like a frame's name: it labels the board rather than
/// being drawn on it.
fn paint_name_tag(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    mark: &crate::engine::PeerMark,
) {
    let Some(bounds) = crate::scene_bounds(mark.elements.iter().copied()) else {
        return;
    };
    let pad = view.handle_layout.frame_pad;
    let corner = crate::world_to_screen(view.camera, bounds.min_x - pad, bounds.min_y - pad);
    ctx.set_font(NAME_TAG_FONT);
    let text_w = ctx
        .measure_text(mark.name)
        .map(|metrics| metrics.width())
        .unwrap_or(0.0);
    let (w, h) = (text_w + 12.0, NAME_TAG_PX);
    // Above the corner, or inside the top of the screen when that is off it.
    let x = corner.x.max(0.0);
    let y = (corner.y - h - 2.0).max(0.0);
    set_fill(ctx, mark.color);
    ctx.begin_path();
    let _ = ctx.round_rect_with_f64(x, y, w, h, 4.0);
    ctx.fill();
    set_fill(ctx, PEER_TAG_TEXT);
    ctx.set_text_baseline("middle");
    // Set, not inherited, like the baseline: during a gesture `paint_text` draws what moves
    // straight onto this context and leaves its alignment behind, and a centred label
    // centred the name on the tag's inset, half of it outside the tag.
    ctx.set_text_align("left");
    let _ = ctx.fill_text(mark.name, x + 6.0, y + h / 2.0);
}

/// The name on a peer's tag. White reads on every colour the host hands out.
const PEER_TAG_TEXT: &str = "#ffffff";

/// Traces `elements` along their own shapes in the current stroke colour, `width_px` CSS
/// pixels wide. See [`paint_member_outlines`].
fn trace_outlines(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    elements: &[&DrawElement],
    width_px: f64,
) {
    trace_outlines_where(ctx, view, elements, width_px, false);
}

/// [`trace_outlines`], and with `posed` each element is traced **where the show has
/// it** — its matrix of the moment in front of its own (`scene/motion.rs` ›
/// `Moved::transform`) — and not where it rests.
fn trace_outlines_where(
    ctx: &CanvasRenderingContext2d,
    view: &PaintView,
    elements: &[&DrawElement],
    width_px: f64,
    posed: bool,
) {
    use crate::render::outline::{element_outline, Outline};
    use draw_rough::renderer::Segment;

    let dpr = view.dpr;
    let s = view.camera.scale;
    let view_transform = [
        dpr * s,
        0.0,
        0.0,
        dpr * s,
        dpr * view.camera.x,
        dpr * view.camera.y,
    ];
    let selected: std::collections::HashSet<&str> =
        elements.iter().map(|e| e.id.as_str()).collect();

    ctx.save();
    // In the element's own units, where one CSS pixel is `1 / scale`.
    ctx.set_line_width(width_px / s.max(f64::MIN_POSITIVE));
    ctx.set_line_join("round");
    ctx.set_line_cap("round");
    for element in elements.iter().copied() {
        // A label is traced by its container, which is the shape someone sees.
        if element
            .container_id
            .as_deref()
            .is_some_and(|id| selected.contains(id))
        {
            continue;
        }
        let Some(outline) = element_outline(element) else {
            continue;
        };
        let moved = view.motion.get(&element.id).filter(|_| posed);
        // What the pose hides is not there to be traced.
        if moved.is_some_and(|moved| moved.hidden) {
            continue;
        }
        let own = moved.map_or_else(|| element_matrix(element), |moved| moved.transform(element));
        let m = mul(view_transform, own);
        let _ = ctx.set_transform(m[0], m[1], m[2], m[3], m[4], m[5]);
        match outline {
            Outline::Path(segments) => {
                ctx.begin_path();
                for segment in segments {
                    match segment {
                        Segment::MoveTo([x, y]) => ctx.move_to(x, y),
                        Segment::LineTo([x, y]) => ctx.line_to(x, y),
                        Segment::CurveTo([x1, y1, x2, y2, x, y]) => {
                            ctx.bezier_curve_to(x1, y1, x2, y2, x, y)
                        }
                        Segment::Close => ctx.close_path(),
                    }
                }
                ctx.stroke();
            }
            Outline::Ellipse { w, h } => {
                ctx.begin_path();
                let _ = ctx.ellipse(
                    w / 2.0,
                    h / 2.0,
                    w / 2.0,
                    h / 2.0,
                    0.0,
                    0.0,
                    std::f64::consts::PI * 2.0,
                );
                ctx.stroke();
            }
            Outline::Freehand => {
                // The same `Path2D` the ink is filled from, so the trace hugs the stroke
                // exactly and costs no new geometry.
                let unit = crate::text::layout::unit_of(element);
                let ink = crate::scene::rig::ink_of(element);
                let key = crate::render::path_data::freehand_key_of(
                    ink,
                    element.stroke_width,
                    unit,
                    view.detail_scale,
                );
                PATHS.with(|cache| {
                    let strokes = &mut cache.borrow_mut().strokes;
                    let path = strokes.get_or_make(key, || {
                        freehand_path(ink, element.stroke_width, unit, view.detail_scale)
                    });
                    if let Some(path) = path {
                        // The path is the 100% stroke's (`freehand_outline`): scaled here,
                        // with the line that traces it thinned by as much so it stays the
                        // width it is everywhere else.
                        let line = width_px / s.max(f64::MIN_POSITIVE);
                        if unit != 1.0 {
                            let _ = ctx.scale(unit, unit);
                            ctx.set_line_width(line / unit);
                        }
                        ctx.stroke_with_path(path);
                        ctx.set_line_width(line);
                    }
                });
            }
        }
    }
    ctx.restore();
}

/// The frame, corner handles and rotation handle for a multi-element selection.
///
/// These used to be absent entirely: a multi-selection got a bare rectangle with no
/// handles, so dragging its corner fell through to the hit test and started a marquee.
/// A group could only ever be moved, never scaled or turned.
fn paint_group_selection(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    // Every member is traced first. Without it a multi-selection showed only the box
    // around the whole lot, so you could see *that* a region was held but not *which*
    // shapes in it were — and an unselected shape sitting inside those bounds was
    // indistinguishable from a selected one.
    paint_member_outlines(ctx, view);

    // The box the handles are hit on, so they are drawn where a press finds them: a loose
    // locked element is outlined as held, but nothing transforms it.
    let Some(bounds) = view.group_box else {
        return;
    };

    let pad = view.handle_layout.frame_pad;
    let tl = crate::world_to_screen(view.camera, bounds.min_x - pad, bounds.min_y - pad);
    let br = crate::world_to_screen(view.camera, bounds.max_x + pad, bounds.max_y + pad);
    // Dotted, so the group's box reads as chrome around the outlines rather than as a
    // sixth rectangle someone drew. Excalidraw dots this one and only this one
    // (`setLineDash([2 / zoom])`, `interactiveScene.ts@1118751f:1979`) for the same reason.
    set_dash_cached(ctx, Some([2.0, 2.0]));
    ctx.stroke_rect(tl.x, tl.y, br.x - tl.x, br.y - tl.y);
    set_dash_cached(ctx, None);

    let half = view.handle_px / 2.0;
    // Corners and rotation always, plus a cardinal side once the frame is large enough
    // along that axis not to crowd its corners — the same list the hit test and the
    // hover cursor read (`group_handle_at`), so nothing here is unhittable and nothing
    // hittable goes undrawn.
    for point in crate::selection::group_selection_handles(bounds, view.handle_layout) {
        let s = crate::world_to_screen(view.camera, point.x, point.y);
        ctx.begin_path();
        if point.kind == HandleKind::Rotate {
            let _ = ctx.arc(s.x, s.y, half, 0.0, std::f64::consts::PI * 2.0);
        } else {
            ctx.rect(s.x - half, s.y - half, view.handle_px, view.handle_px);
        }
        set_fill(ctx, &view.theme.background);
        ctx.fill();
        ctx.stroke();
    }
}

/// A circle on each point of a line or arrow, filled at the midpoints.
///
/// Hollow for a real point, filled for a midpoint, which is how Excalidraw
/// distinguishes "move this" from "add one here".
fn paint_linear_handles(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    for handle in &view.linear_handles {
        let s = crate::world_to_screen(view.camera, handle.x, handle.y);
        let is_midpoint = matches!(handle.handle, crate::selection::LinearHandle::Midpoint(_));

        ctx.begin_path();
        let _ = ctx.arc(s.x, s.y, POINT_HANDLE_R, 0.0, std::f64::consts::PI * 2.0);

        if is_midpoint {
            set_fill(ctx, &view.theme.accent);
            ctx.save();
            ctx.set_global_alpha(0.55);
            ctx.fill();
            ctx.restore();
        } else if view.active_handle == Some(handle.handle) {
            set_fill(ctx, POINT_HANDLE_ACTIVE_FILL);
            ctx.fill();
        } else {
            set_fill(ctx, &view.theme.background);
            ctx.fill();
        }
        ctx.stroke();
    }
}

/// Outlines the frame that would take what is being dragged, over the frame's own line
/// (`renderFrameHighlight`, `renderer/interactiveScene.ts@1118751f:1009-1037`): never thinner than
/// that line, or than two pixels of the screen.
fn paint_frame_highlight(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    let Some(frame) = view.frame_highlight else {
        return;
    };
    let area = crate::scene::frame_clip_bounds(frame);
    let scale = view.camera.scale;
    let from = crate::world_to_screen(view.camera, area.min_x, area.min_y);
    let (width, height) = (area.max_x - area.min_x, area.max_y - area.min_y);
    let radius = crate::render::shape::corner_radius(width.min(height), frame) * scale;
    ctx.save();
    set_stroke(ctx, &view.theme.ink(crate::scene::FRAME_HIGHLIGHT));
    ctx.set_line_width(crate::scene::FRAME_STROKE_WIDTH * scale.max(1.0));
    let _ = ctx.set_line_dash(&EMPTY_DASH.with(Clone::clone));
    ctx.begin_path();
    let _ = ctx.round_rect_with_f64(from.x, from.y, width * scale, height * scale, radius);
    ctx.stroke();
    ctx.restore();
}

/// Outlines the shape a dragged arrow endpoint would attach to.
///
/// Transcribed from Excalidraw's `renderBindingHighlightForBindableElement`, after
/// sampling the real thing: the highlight is a **thin, fully opaque stroke that traces
/// the element's own outline**, not a glow and not a box. Reading their source gives
/// `lineWidth = clamp(1.75, strokeWidth, 4)` and `rgba(BINDING_HIGHLIGHT_RGB, 1)`;
/// sampling excalidraw.com's interactive canvas gives rgb(106, 189, 252), which is
/// exactly their light-theme constant.
///
/// It reuses the same segment builders the shape itself is drawn from, so the highlight
/// follows a rounded rectangle's actual corners rather than a sharp box around it —
/// they cannot drift apart.
fn paint_binding_highlight(ctx: &CanvasRenderingContext2d, view: &PaintView) {
    let Some(element) = view.binding_highlight else {
        return;
    };

    let rect =
        crate::scene::geometry::normalize_rect(element.x, element.y, element.width, element.height);
    let scale = view.camera.scale;

    ctx.save();
    set_stroke(ctx, view.theme.binding_highlight.as_str());
    // Excalidraw: clamp(1.75, strokeWidth, 4), held constant in screen pixels.
    ctx.set_line_width(element.stroke_width.clamp(1.75, 4.0));
    let _ = ctx.set_line_dash(&EMPTY_DASH.with(Clone::clone));

    // The overlay paints in screen space, so the element transform is applied here
    // rather than to the context in world units.
    let to_screen = |x: f64, y: f64| {
        let (x, y) = if element.angle == 0.0 {
            (x, y)
        } else {
            let cx = rect.x + rect.width / 2.0;
            let cy = rect.y + rect.height / 2.0;
            let (sin, cos) = element.angle.sin_cos();
            let dx = x - cx;
            let dy = y - cy;
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        };
        crate::world_to_screen(view.camera, x, y)
    };

    ctx.begin_path();
    match element.kind {
        DrawElementType::Ellipse => {
            // Traced as a polyline so the element's rotation can be applied per point;
            // ctx.ellipse cannot express a rotation about a different centre.
            let steps = 64;
            for i in 0..=steps {
                let t = (i as f64 / steps as f64) * std::f64::consts::PI * 2.0;
                let p = to_screen(
                    rect.x + rect.width / 2.0 + (rect.width / 2.0) * t.cos(),
                    rect.y + rect.height / 2.0 + (rect.height / 2.0) * t.sin(),
                );
                if i == 0 {
                    ctx.move_to(p.x, p.y);
                } else {
                    ctx.line_to(p.x, p.y);
                }
            }
        }
        DrawElementType::Diamond => {
            let pts = crate::render::shape::diamond_points(rect.width, rect.height);
            let first = to_screen(rect.x + pts[0][0], rect.y + pts[0][1]);
            ctx.move_to(first.x, first.y);
            for p in &pts[1..] {
                let s = to_screen(rect.x + p[0], rect.y + p[1]);
                ctx.line_to(s.x, s.y);
            }
            ctx.close_path();
        }
        DrawElementType::Figure => {
            let params = element.figure.clone().unwrap_or_default();
            let outline = crate::scene::figure::outline(params.kind, params.sides, params.ratio);
            let mut points = outline.closed.iter();
            if let Some(&(u, v)) = points.next() {
                let first = to_screen(rect.x + u * rect.width, rect.y + v * rect.height);
                ctx.move_to(first.x, first.y);
                for &(u, v) in points {
                    let s = to_screen(rect.x + u * rect.width, rect.y + v * rect.height);
                    ctx.line_to(s.x, s.y);
                }
                ctx.close_path();
            }
        }
        _ => {
            if element.roundness.is_some() {
                // The same path the shape itself is generated from, so the highlight
                // hugs the real rounded corners.
                let r = crate::render::shape::corner_radius(rect.width.min(rect.height), element);
                replay_segments(
                    ctx,
                    &crate::render::shape::rounded_rect_segments(rect.width, rect.height, r),
                    rect.x,
                    rect.y,
                    &to_screen,
                );
                ctx.close_path();
            } else {
                let tl = to_screen(rect.x, rect.y);
                let tr = to_screen(rect.x + rect.width, rect.y);
                let br = to_screen(rect.x + rect.width, rect.y + rect.height);
                let bl = to_screen(rect.x, rect.y + rect.height);
                ctx.move_to(tl.x, tl.y);
                ctx.line_to(tr.x, tr.y);
                ctx.line_to(br.x, br.y);
                ctx.line_to(bl.x, bl.y);
                ctx.close_path();
            }
        }
    }

    ctx.stroke();

    // The side midpoint an end would snap to, filled in the highlight's colour, or a
    // quieter dot for one it is only near.
    if let Some((m, snaps)) = view.binding_midpoint {
        let at = crate::world_to_screen(view.camera, m.x, m.y);
        let colour = if snaps {
            view.theme.binding_highlight.as_str()
        } else {
            view.theme.binding_midpoint.as_str()
        };
        set_fill(ctx, colour);
        ctx.begin_path();
        let _ = ctx.arc(at.x, at.y, 4.0, 0.0, std::f64::consts::TAU);
        ctx.fill();
    }
    ctx.restore();
    let _ = scale;
}

/// Replays path segments into the context, mapped through `to_screen`.
///
/// Cubics are flattened rather than passed to `bezier_curve_to`, because each control
/// point has to go through the same world-to-screen mapping and a rotation cannot be
/// applied to a bezier by transforming its endpoints alone.
fn replay_segments(
    ctx: &CanvasRenderingContext2d,
    segments: &[draw_rough::renderer::Segment],
    ox: f64,
    oy: f64,
    to_screen: &dyn Fn(f64, f64) -> crate::camera::Point,
) {
    use draw_rough::renderer::Segment;
    let mut cur = [0.0f64, 0.0];

    for seg in segments {
        match *seg {
            Segment::MoveTo(p) => {
                let s = to_screen(ox + p[0], oy + p[1]);
                ctx.move_to(s.x, s.y);
                cur = p;
            }
            Segment::LineTo(p) => {
                let s = to_screen(ox + p[0], oy + p[1]);
                ctx.line_to(s.x, s.y);
                cur = p;
            }
            Segment::CurveTo([x1, y1, x2, y2, x, y]) => {
                const STEPS: usize = 12;
                for i in 1..=STEPS {
                    let t = i as f64 / STEPS as f64;
                    let mt = 1.0 - t;
                    let a = mt * mt * mt;
                    let b = 3.0 * mt * mt * t;
                    let c = 3.0 * mt * t * t;
                    let d = t * t * t;
                    let px = a * cur[0] + b * x1 + c * x2 + d * x;
                    let py = a * cur[1] + b * y1 + c * y2 + d * y;
                    let s = to_screen(ox + px, oy + py);
                    ctx.line_to(s.x, s.y);
                }
                cur = [x, y];
            }
            Segment::Close => ctx.close_path(),
        }
    }
}
