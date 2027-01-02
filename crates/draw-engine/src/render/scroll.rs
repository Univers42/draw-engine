//! Deciding how much of a frame has to be drawn again.
//!
//! The painter keeps the static part of the scene — background, grid, elements — in an
//! offscreen layer, and draws only the frame names, the selection chrome and the laser on
//! top of it each frame. That makes the interesting question "what changed since the last
//! frame", and there are three useful answers:
//!
//! - **nothing**, so the layer can be blitted as it is;
//! - **only where the camera is looking**, so the layer can be blitted *shifted* and only
//!   the strip that has come into view redrawn;
//! - **something else**, so it has to be drawn again.
//!
//! The middle one is the point. Panning a board of screen-sized shapes was the one thing
//! measured slower than Excalidraw, and it was slower because every frame re-stroked
//! every visible element — three quarters of that cost being pattern fills, which are
//! some eighty double-stroked lines apiece. A 20px pan exposes about a twentieth of the
//! viewport, so drawing only that strip is the difference between redrawing a hundred
//! screen-sized shapes and redrawing the two or three that have just appeared.
//!
//! A scroll by a whole number of device pixels is an exact copy, which is why it is this
//! rather than a per-element bitmap cache. What is not exact is the line where the copy
//! meets the strip, so it serves a camera that is moving ([`plan_carry`]), and the frame it
//! stops on is drawn whole. Rasterising elements into bitmaps and scaling them — Excalidraw's
//! approach — resamples, and at a zoom the bitmap was not rendered for it shows.
//!
//! This module decides; `wasm/paint.rs` carries it out. The decision is here because it
//! is arithmetic, and because every host that mounts this engine wants the same answer.

use crate::camera::{Camera, WorldBounds};
use crate::render::ink::PaintedFor;
use crate::scene::geometry::Rect;
use crate::scene::DrawElement;
use crate::PaintView;

/// Everything about a frame that, if it changes, invalidates the whole layer.
///
/// The camera's *position* is deliberately not in here — that is what the scroll path
/// exists to handle. Its scale is, because a different zoom is different geometry on
/// screen and nothing about the old layer can be reused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerKey {
    pub scale: f64,
    pub dpr: f64,
    pub width: f64,
    pub height: f64,
    /// A digest of what is drawn into the layer: which elements, where, and in what
    /// state. Whatever produces it must change when the picture does.
    pub content: u64,
    /// Theme and grid, which are painted into the layer but are not elements, and whether the
    /// layer is the board's or a film's.
    pub chrome: u64,
}

/// Marks a layer key as holding the whole scene (background, grid, elements).
pub const WHOLE_SCENE: u64 = 0x5ce3_e000;

/// Computes the chrome digest for a paint view — what it is painted for, theme, grid, eraser
/// marks, fonts epoch, and the moment of a show. This is the part of the layer key that
/// changes when non-element chrome changes.
pub fn chrome_digest(view: &PaintView) -> u64 {
    digest(view, Some(view.reveal_revision))
}

/// [`chrome_digest`] without the moment of a show: what a picture of things that **stand
/// still** depends on. The layers kept round what is live are keyed on this
/// ([`kept_key`]) — on [`chrome_digest`] they were painted again at every moment
/// something moved, which is every element of the board for one of them bobbing.
pub fn still_digest(view: &PaintView) -> u64 {
    digest(view, None)
}

/// Which of the two layers kept round what is live a key is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptPart {
    /// Everything under the first live element, on the paper and the grid.
    Below,
    /// Everything over the last, on nothing.
    Above,
}

/// The key of a layer kept round what is live — a gesture's elements, or a show's — and
/// holding `count` of the frame's elements.
///
/// What such a picture is good for:
///
/// - the same zoom, size and resolution, as any layer;
/// - the same things standing still: `content` is the scene's `static_revision`, which
///   moves when anything outside the live set changes and when the set itself does — a
///   thing arriving in a show, or beginning to;
/// - the same chrome, **less the moment of a show** ([`still_digest`]);
/// - the same things not begun, and a show on or off (`waiting_revision`, `showing`):
///   what has not begun is painted in neither layer, and a seek from a blank scene to a
///   finished one changes nothing else a still thing could tell it by;
/// - the same still things cut at the same edges: a frame can be shown somewhere else by a
///   peer with what is in it standing still, and a preview is in no revision;
/// - the same part, and the same `count`. The cuts are where the first and the last live
///   element are in the stack, and a live element can go — deleted by someone else,
///   mid-gesture — without anything above moving: the layer would then be a picture of
///   fewer elements than it is asked for. With everything else here equal, how many it
///   holds says which.
pub fn kept_key(view: &PaintView, part: KeptPart, count: usize) -> LayerKey {
    let mut hash = still_digest(view);
    let mut eat = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x1000_0000_01b3);
        }
    };
    eat(&view.waiting_revision.to_le_bytes());
    eat(&[u8::from(view.showing)]);
    eat(&(count as u64).to_le_bytes());
    eat(&still_cuts(view).to_le_bytes());
    let part = match part {
        KeptPart::Below => BELOW_LIVE,
        KeptPart::Above => ABOVE_LIVE,
    };
    LayerKey {
        scale: view.camera.scale,
        dpr: view.dpr,
        width: view.width,
        height: view.height,
        content: view.static_revision,
        chrome: hash ^ part,
    }
}

/// Where everything that is not live is cut, in no order: the map has none.
fn still_cuts(view: &PaintView) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let still = view
        .frame_clips
        .iter()
        .filter(|(id, _)| !view.live.contains(*id));
    still.fold(0, |all, (id, edge)| {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        for side in [edge.min_x, edge.min_y, edge.max_x, edge.max_y] {
            side.to_bits().hash(&mut hasher);
        }
        all ^ hasher.finish()
    })
}

/// Marks a layer key with what it holds, so a picture of one part of the scene can never
/// be taken for a picture of another that happens to share the numbers.
const BELOW_LIVE: u64 = 0xb3_10e0;
const ABOVE_LIVE: u64 = 0xab_0e00;

/// Where the first and the last live element are in `elements`, as `(first, end)`:
/// `elements[..first]` is under every one of them, `elements[end..]` over every one, and
/// `elements[first..end]` is the span that holds them. `(len, len)` when none is live.
///
/// While a show is on the span is painted whole at every moment, in order, still things
/// and all: what moves is anywhere in the stack, and a still thing between two movers has
/// to be over the one and under the other. Two kept pictures cannot say that; one span
/// painted in order can, and is never wrong, only slower the further apart the first and
/// the last mover are.
pub fn live_span<T>(elements: &[T], is_live: impl Fn(&T) -> bool) -> (usize, usize) {
    let Some(first) = elements.iter().position(&is_live) else {
        return (elements.len(), elements.len());
    };
    let last = elements.iter().rposition(&is_live).unwrap_or(first);
    (first, last + 1)
}

fn digest(view: &PaintView, moment: Option<u64>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x1000_0000_01b3);
        }
    };
    // A film is painted out of the layers the board keeps, and is given strokes the board is
    // not. Here it is in every key, and in the digest the painter compares before it paints
    // on top of a picture or takes one for the layer under a gesture.
    eat(&[u8::from(view.painted_for == PaintedFor::File)]);
    eat(view.theme.background.as_bytes());
    eat(view.theme.grid.as_bytes());
    // What an element's colour is drawn in is the theme's decision, and the elements are
    // in the layer. Each kept colour is closed with a byte no colour holds, so two lists
    // cannot run together into the same bytes.
    eat(&[u8::from(view.theme.dark_ink)]);
    for kept in &view.theme.dark_ink_keep {
        eat(kept.as_bytes());
        eat(&[0xff]);
    }
    eat(&[u8::from(view.grid.enabled)]);
    // How far apart its lines are only while there are lines: the cell changes with the zoom
    // (`DrawEngine::grid_here`) whether the grid is on or not.
    if view.grid.enabled {
        eat(&view.grid.size.to_bits().to_le_bytes());
        eat(&(view.grid.step as u64).to_le_bytes());
    }
    // The eraser's marks are painted into the layer, faded, so the layer is only good
    // for the marks it was painted with.
    eat(&view.erasing_revision.to_le_bytes());
    // And so is a scene being played: each moment of it is a different picture — of
    // what moves. A picture of what stands still is asked for without it.
    if let Some(moment) = moment {
        eat(&moment.to_le_bytes());
    }
    // And the onion skin: what it ghosts is the scene's, which the content digest
    // covers, but whether it is on is not.
    eat(&[u8::from(!view.onion.is_empty())]);
    // Nor is whether the tracing pictures are shown: hiding them changes no element.
    eat(&[u8::from(view.underlays)]);
    // The fonts epoch changes when a font face finishes loading. A layer painted with
    // the fallback must not be reused after the real face arrives.
    eat(&view.fonts_epoch.to_le_bytes());
    hash
}

/// Builds the `LayerKey` for a whole-scene paint view.
pub fn layer_key(view: &PaintView) -> LayerKey {
    LayerKey {
        scale: view.camera.scale,
        dpr: view.dpr,
        width: view.width,
        height: view.height,
        content: view.scene_revision,
        chrome: chrome_digest(view) ^ WHOLE_SCENE,
    }
}

/// What the painter should do with the layer it already has.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerPlan {
    /// Draw the whole static scene again.
    Redraw,
    /// Blit it unchanged.
    Reuse,
    /// Blit it offset by `(dx, dy)` device pixels, then draw `exposed` again.
    Scroll {
        dx: f64,
        dy: f64,
        /// The strips that have come into view, in device pixels. One or two of them —
        /// a diagonal pan exposes an L.
        exposed: Vec<Rect>,
    },
}

/// How close to a whole device pixel a shift has to be to count as one.
///
/// A scroll is only lossless if it is an exact pixel copy. A fractional offset resamples
/// the whole layer, which both blurs it and compounds — twenty frames of quarter-pixel
/// drift and the board is visibly soft. Anything that is not whole is redrawn instead.
const PIXEL_EPSILON: f64 = 1e-6;

fn is_whole(value: f64) -> bool {
    (value - value.round()).abs() < PIXEL_EPSILON
}

/// What to do, given the layer's state and the frame that is wanted now.
pub fn plan_layer(
    previous: Option<(LayerKey, Camera)>,
    next: LayerKey,
    camera: Camera,
) -> LayerPlan {
    let Some((old_key, old_camera)) = previous else {
        return LayerPlan::Redraw;
    };
    if old_key != next {
        return LayerPlan::Redraw;
    }

    // Screen pixels first, then device pixels: the camera is in CSS pixels and the layer
    // is in device pixels, and it is the device-pixel shift that has to be whole.
    let dx = (camera.x - old_camera.x) * next.dpr;
    let dy = (camera.y - old_camera.y) * next.dpr;
    if !is_whole(dx) || !is_whole(dy) {
        return LayerPlan::Redraw;
    }
    let (dx, dy) = (dx.round(), dy.round());
    if dx == 0.0 && dy == 0.0 {
        return LayerPlan::Reuse;
    }

    let width = next.width * next.dpr;
    let height = next.height * next.dpr;
    // A jump of a whole viewport leaves nothing worth keeping, and the blit would cost
    // more than the redraw it saves.
    if dx.abs() >= width || dy.abs() >= height {
        return LayerPlan::Redraw;
    }

    LayerPlan::Scroll {
        dx,
        dy,
        exposed: exposed_rects(dx, dy, width, height),
    }
}

/// The strips that come into view when the layer is shifted by `(dx, dy)`.
///
/// Shifting the old picture right by `dx` leaves a `dx`-wide band uncovered down the left
/// edge; shifting it down by `dy` leaves a `dy`-tall band across the top. A diagonal pan
/// exposes both, and they are returned whole rather than as an exact L — the small
/// overlap in the corner is cheaper to draw twice than to describe.
pub fn exposed_rects(dx: f64, dy: f64, width: f64, height: f64) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(2);
    if dx > 0.0 {
        rects.push(Rect {
            x: 0.0,
            y: 0.0,
            width: dx,
            height,
        });
    } else if dx < 0.0 {
        rects.push(Rect {
            x: width + dx,
            y: 0.0,
            width: -dx,
            height,
        });
    }
    if dy > 0.0 {
        rects.push(Rect {
            x: 0.0,
            y: 0.0,
            width,
            height: dy,
        });
    } else if dy < 0.0 {
        rects.push(Rect {
            x: 0.0,
            y: height + dy,
            width,
            height: -dy,
        });
    }
    rects
}

/// Whether a box on screen touches any of the strips being redrawn.
///
/// The saving comes from here as much as from the clip: a clipped draw still builds every
/// path before the rasteriser throws it away, and building a hachure fill's paths is most
/// of what a pattern-filled shape costs.
pub fn intersects_any(bounds: Rect, rects: &[Rect]) -> bool {
    rects.iter().any(|r| {
        bounds.x < r.x + r.width
            && bounds.x + bounds.width > r.x
            && bounds.y < r.y + r.height
            && bounds.y + bounds.height > r.y
    })
}

/// The box an element can paint into, in device pixels: where the show has it at this
/// moment, when one moves it (`render/bounds.rs` › `shown_bounds`).
pub fn device_bounds(view: &PaintView, element: &DrawElement) -> Rect {
    let world = match view.motion.get(element.id.as_str()) {
        Some(moved) if !moved.is_still() => crate::render::bounds::shown_bounds(element, moved),
        _ => crate::render::bounds::render_bounds(element),
    };
    let top_left = crate::world_to_screen(view.camera, world.min_x, world.min_y);
    let bottom_right = crate::world_to_screen(view.camera, world.max_x, world.max_y);
    Rect {
        x: top_left.x * view.dpr,
        y: top_left.y * view.dpr,
        width: (bottom_right.x - top_left.x) * view.dpr,
        height: (bottom_right.y - top_left.y) * view.dpr,
    }
}

/// Whether redrawing only the exposed strips is cheaper than redrawing the frame.
///
/// It usually is, and on a board of small shapes it is dramatically so. But a strip runs
/// the full width or height of the viewport, so on a board of *large overlapping* shapes
/// it crosses nearly all of them — and then the scroll path pays for the blit, builds
/// almost every path anyway, and comes out behind a plain redraw. Measured on 300
/// screen-sized shapes: 1592ms scrolling against 1006ms redrawing.
///
/// So the choice is made on what the strip actually contains rather than assumed. Half is
/// the threshold because the blit and the clip are not free: below it the saving is real,
/// above it the work is being done twice.
pub fn scroll_is_worth_it(intersecting: usize, visible: usize) -> bool {
    visible > 0 && intersecting * 2 <= visible
}

/// Whether anything is drawn on top of the static layer this frame.
///
/// Selection chrome, what other people hold, a marquee, a lasso, snap guides, a binding
/// halo or a frame about to take what is dragged, the laser, the eraser's ring. When
/// none of them is there, a frame whose static layer is unchanged has nothing new to show
/// at all — the canvas already holds exactly the right pixels — and the whole frame can be
/// skipped, blit included.
///
/// Worth the trouble because those frames are common and not free. A pan keeps asking for
/// frames for 140ms after the last event so that motion settles smoothly, and on a board
/// of screen-sized shapes each of those was costing a full-canvas copy: 243 of them in a
/// measured pan, against 120 that actually had something to draw.
///
/// `outlined` counts what is outlined: the selection, and each peer's hold.
/// `pointer_marks` counts what is drawn at a pointer: laser strokes, and the eraser's ring.
pub fn overlay_is_empty(
    outlined: usize,
    has_marquee: bool,
    lasso_points: usize,
    pointer_marks: usize,
    snap_guides: usize,
    has_highlight: bool,
    linear_handles: usize,
) -> bool {
    outlined == 0
        && !has_marquee
        && lasso_points == 0
        && pointer_marks == 0
        && snap_guides == 0
        && !has_highlight
        && linear_handles == 0
}

/// What is over the kept picture on the screen in a frame of `view` at rest: a digest of the
/// frames' names, or `None` with anything else there, which is drawn again at every frame.
pub fn over_the_picture(view: &PaintView) -> Option<u64> {
    let bare = overlay_is_empty(
        // The hand that draws a scene is over the picture as chrome is.
        view.selected.len()
            + view.peer_marks.len()
            + view.flowchart_pending.len()
            + usize::from(view.hand.is_some()),
        view.marquee.is_some(),
        view.lasso.len(),
        view.laser.len() + view.peer_lasers.len() + usize::from(view.eraser_ring.is_some()),
        view.snap_guides.len(),
        view.binding_highlight.is_some() || view.frame_highlight.is_some(),
        view.linear_handles.len(),
    );
    bare.then(|| names_digest(view))
}

/// Everything the frames' names are painted from. They are on the screen and not in the kept
/// picture, so no [`LayerKey`] answers for them. Not their font: it is the system's, which is
/// never late.
fn names_digest(view: &PaintView) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    view.theme.frame_name.hash(&mut hasher);
    for (anchor, name, frame) in &view.frame_names {
        let at = crate::world_to_screen(view.camera, anchor.x, anchor.y);
        (at.x.to_bits(), at.y.to_bits()).hash(&mut hasher);
        name.hash(&mut hasher);
        view.erasing.contains(frame).hash(&mut hasher);
    }
    hasher.finish()
}

/// Whether the screen holds this very frame already, so that nothing has to be painted: the
/// kept picture is the one that was copied there, with nothing `appended` to it since, and
/// what is over it `now` is what was put over it then.
pub fn is_on_the_screen(
    plan: &LayerPlan,
    appended: bool,
    shown: Option<u64>,
    now: Option<u64>,
) -> bool {
    *plan == LayerPlan::Reuse && !appended && now.is_some() && shown == now
}

/// How to show a cached layer under a camera it was not drawn for: scale it by `scale`
/// and move it by `(dx, dy)` device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionBlit {
    pub scale: f64,
    pub dx: f64,
    pub dy: f64,
}

impl MotionBlit {
    /// The parts of a `width` × `height` device canvas the moved picture does not cover,
    /// in whole device pixels, rounded outward so they overlap the picture's edge.
    ///
    /// They are painted for real, over the moved picture. Left bare, a pan showed a strip
    /// of empty paper along the edge the board was coming in from until the camera
    /// stopped — at the edge someone is looking at, because it is where they are going.
    pub fn exposed(&self, width: f64, height: f64) -> Vec<Rect> {
        let left = self.dx;
        let right = self.dx + width * self.scale;
        let top = self.dy;
        let bottom = self.dy + height * self.scale;
        let mut rects = Vec::with_capacity(4);
        let mut strip = |x0: f64, y0: f64, x1: f64, y1: f64| {
            let (x0, y0) = (x0.floor().max(0.0), y0.floor().max(0.0));
            let (x1, y1) = (x1.ceil().min(width), y1.ceil().min(height));
            if x1 > x0 && y1 > y0 {
                rects.push(Rect {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                });
            }
        };
        if left > 0.0 {
            strip(0.0, 0.0, left, height);
        }
        if right < width {
            strip(right, 0.0, width, height);
        }
        if top > 0.0 {
            strip(0.0, 0.0, width, top);
        }
        if bottom < height {
            strip(0.0, bottom, width, height);
        }
        rects
    }
}

/// How much a reused picture may leave uncovered before it is repainted instead.
const MOTION_MIN_COVERAGE: f64 = 0.85;
/// How far the zoom may drift from the picture's before it is repainted instead: the
/// picture is resampled, which a quarter either way hides while it is moving.
const MOTION_MAX_DRIFT: f64 = 1.25;

/// Whether a frame **in motion** can reuse a layer drawn for another camera — moved, or
/// scaled about the new camera — and how.
///
/// A pan or a zoom used to repaint every visible element on every frame, which at 15% on
/// a board of 2,000 strokes was the whole board, fourteen milliseconds a frame and more
/// with every stroke added. While the camera is moving the eye cannot tell a moved or
/// slightly scaled picture from a repainted one, so the picture is reused — with the
/// edges it no longer covers painted for real, see [`MotionBlit::exposed`] — until those
/// edges would be more than a sixth of the screen or it has been scaled by more than a
/// quarter; then the picture is carried after a pan ([`plan_carry`]) or there is one real
/// repaint, and reuse again from that. The frame after motion stops is
/// always drawn from scratch, so nothing approximate is ever left on screen.
///
/// `None` means repaint.
pub fn plan_motion(
    painted: Camera,
    now: Camera,
    dpr: f64,
    device_width: f64,
    device_height: f64,
) -> Option<MotionBlit> {
    plan_motion_within(Reach::LIGHT, painted, now, dpr, device_width, device_height)
}

/// How many elements a frame holds from which painting them all again is no longer a matter
/// of a frame: on a board of 18,500 one repaint was 50 to 100 ms, and a wheel zoom asked for
/// one in seven steps.
pub const HEAVY_VIEW: usize = 2_000;

/// How many elements the strips a kept picture does not reach may hold, on a heavy frame,
/// and still be painted at every frame of the move.
pub const STRIPS_AT_MOST: usize = 256;

/// How far from the camera a kept picture may be and still be shown for it while the camera
/// moves: how much smaller or larger than it was painted, and how much of the screen it has
/// to cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub shrunk: f64,
    pub stretched: f64,
    pub covered: f64,
}

impl Reach {
    /// A frame that is painted again inside a frame: the picture is kept sharp, a quarter
    /// either way, and covering five sixths of the screen.
    pub const LIGHT: Self = Self {
        shrunk: 1.0 / MOTION_MAX_DRIFT,
        stretched: MOTION_MAX_DRIFT,
        covered: MOTION_MIN_COVERAGE,
    };
    /// A frame too heavy for that ([`HEAVY_VIEW`]): the picture is stretched to three times
    /// its size, soft for as long as the hand moves, rather than the board stand still for a
    /// repaint every few steps. Shrunk it loses nothing the eye follows, and what it leaves
    /// bare is judged by what is there ([`strips_are_light`]), not by how much.
    pub const HEAVY: Self = Self {
        shrunk: 0.125,
        stretched: 3.0,
        covered: 0.0,
    };

    /// A heavy frame whose next picture is on its way, a part a frame: the one it has is
    /// shown however far it is stretched, softer rather than still.
    pub const MEANWHILE: Self = Self {
        stretched: f64::INFINITY,
        ..Self::HEAVY
    };

    /// By what is on the screen: moving, a frame holds what is around it too
    /// ([`motion_cull`]), and that is not what a repaint where the camera is would paint.
    pub fn of(view: &PaintView) -> Self {
        let heavy = view.elements.len() >= HEAVY_VIEW
            && (!view.in_motion || {
                let screen = [Rect {
                    x: 0.0,
                    y: 0.0,
                    width: view.width * view.dpr,
                    height: view.height * view.dpr,
                }];
                let on_screen = view
                    .elements
                    .iter()
                    .filter(|element| intersects_any(device_bounds(view, element), &screen));
                on_screen.take(HEAVY_VIEW).count() == HEAVY_VIEW
            });
        if heavy {
            Self::HEAVY
        } else {
            Self::LIGHT
        }
    }
}

/// Whether the board painted for `camera`, which is not the frame's, would be a heavy frame's
/// worth: what a camera drawing back from a few things may have all around it.
pub fn is_heavy_at(view: &PaintView, camera: Camera) -> bool {
    let screen = crate::camera::visible_world_rect(camera, view.width, view.height);
    let there = view.elements.iter().filter(|element| {
        let moved = view.motion.get(element.id.as_str());
        crate::render::bounds::intersects_viewport_shown(element, moved, &screen)
    });
    view.elements.len() >= HEAVY_VIEW && there.take(HEAVY_VIEW).count() == HEAVY_VIEW
}

/// Whether what `blit` leaves bare of the screen is little enough to paint at every frame.
/// On a light frame [`plan_motion_within`] has said so already, by the area. On a heavy one
/// it is what the strips hold that costs: none, when the whole board is in the picture and
/// the camera draws back from it.
pub fn strips_are_light(view: &PaintView, reach: Reach, blit: &MotionBlit) -> bool {
    reach == Reach::LIGHT || strips_hold_at_most(view, blit, STRIPS_AT_MOST)
}

/// Whether what `blit` leaves bare of the screen holds no more than `most` elements: none,
/// when it is paper.
pub fn strips_hold_at_most(view: &PaintView, blit: &MotionBlit, most: usize) -> bool {
    let device = |side: f64| (side * view.dpr).round().max(1.0);
    let exposed = blit.exposed(device(view.width), device(view.height));
    if exposed.is_empty() {
        return true;
    }
    let meeting = view
        .elements
        .iter()
        .filter(|element| intersects_any(device_bounds(view, element), &exposed));
    meeting.take(most + 1).count() <= most
}

/// [`plan_motion`] for a frame of this `reach`.
pub fn plan_motion_within(
    reach: Reach,
    painted: Camera,
    now: Camera,
    dpr: f64,
    device_width: f64,
    device_height: f64,
) -> Option<MotionBlit> {
    if painted.scale <= 0.0 || device_width <= 0.0 || device_height <= 0.0 {
        return None;
    }
    let scale = now.scale / painted.scale;
    if !(reach.shrunk..=reach.stretched).contains(&scale) {
        return None;
    }
    // A screen point s under the old camera shows world point (s - c_old) / s_old, which
    // the new camera puts at (s - c_old) * scale + c_new.
    let dx = (now.x - scale * painted.x) * dpr;
    let dy = (now.y - scale * painted.y) * dpr;
    let covered_w = (dx + device_width * scale).min(device_width) - dx.max(0.0);
    let covered_h = (dy + device_height * scale).min(device_height) - dy.max(0.0);
    if covered_w <= 0.0 || covered_h <= 0.0 {
        return None;
    }
    let coverage = (covered_w * covered_h) / (device_width * device_height);
    (coverage >= reach.covered).then_some(MotionBlit { scale, dx, dy })
}

/// How the kept picture follows a pan that has left it behind: moved by whole pixels over
/// the strips that came into view, which alone are painted. See [`plan_carry`].
pub struct Carry<'a> {
    /// How far the old picture is moved, in device pixels, whole ones.
    pub dx: f64,
    pub dy: f64,
    /// The camera the new picture is of: the one that makes the move whole, up to half a
    /// pixel from the frame's.
    pub camera: Camera,
    /// What the old picture does not reach, in device pixels.
    pub exposed: Vec<Rect>,
    /// What meets those strips, in stacking order. Painted unclipped and before the old
    /// picture is put down, which then covers what spilled out of them: a clip would leave a
    /// seam along its edge, and the seam would travel with the picture.
    pub elements: Vec<&'a DrawElement>,
}

/// Whether the kept picture can be carried to where `view` is, and how, or `None` when the
/// board has to be painted whole.
///
/// Only the picture of this very board, at this zoom, size and resolution, with nothing live:
/// anything else about the frame changing means painting it. And only when the strips hold few
/// enough of what is on the screen ([`scroll_is_worth_it`]).
pub fn plan_carry<'a>(painted: (LayerKey, Camera), view: &PaintView<'a>) -> Option<Carry<'a>> {
    if !view.live.is_empty() || view.showing || !view.onion.is_empty() {
        return None;
    }
    let dpr = view.dpr;
    let reached = |now: f64, then: f64| then + ((now - then) * dpr).round() / dpr;
    let camera = Camera {
        x: reached(view.camera.x, painted.1.x),
        y: reached(view.camera.y, painted.1.y),
        ..view.camera
    };
    let LayerPlan::Scroll { dx, dy, exposed } = plan_layer(Some(painted), layer_key(view), camera)
    else {
        return None;
    };
    let screen = [Rect {
        x: 0.0,
        y: 0.0,
        width: view.width * dpr,
        height: view.height * dpr,
    }];
    let (mut elements, mut on_screen) = (Vec::new(), 0);
    for element in view.elements.iter().copied() {
        let bounds = device_bounds(view, element);
        on_screen += usize::from(intersects_any(bounds, &screen));
        if intersects_any(bounds, &exposed) {
            elements.push(element);
        }
    }
    scroll_is_worth_it(elements.len(), on_screen).then_some(Carry {
        dx,
        dy,
        camera,
        exposed,
        elements,
    })
}

/// How much further out than the camera a picture repainted while zooming out is drawn —
/// under [`MOTION_MAX_DRIFT`], so [`plan_motion`] takes it at once.
pub const MOTION_AHEAD: f64 = 1.2;

/// And on a heavy frame ([`Reach::HEAVY`]), whose picture is shown stretched further than
/// that: twice as far out, so that a zoom out is served by it for twice as long.
pub const HEAVY_AHEAD: f64 = 2.0;

/// How much further out than the camera a frame in motion may be painted, on a board of
/// `elements`: what [`motion_cull`] makes room for. A board too small to have a heavy frame
/// is never painted further out than a light one is.
pub fn ahead_of(elements: usize) -> f64 {
    if elements >= HEAVY_VIEW {
        HEAVY_AHEAD
    } else {
        MOTION_AHEAD
    }
}

/// While zooming out, the camera to repaint the layer for — `None` means the camera the
/// frame is at.
///
/// A picture drawn for the camera it is at covers the screen exactly, so a zoom out
/// leaves its edges bare at the next step and [`plan_motion`] repaints it a few steps
/// later. On a board of 2,000 shapes that was a full repaint in one frame of every
/// sixteen, each one longer than a frame on a slow machine (`e2e/cameraBudget.spec.ts`).
/// So it is drawn further out, about the point the zoom holds still: shown enlarged at
/// first, then as drawn, then covering less and less until the next repaint — about
/// three times as much zoom out between repaints. The frame after motion stops is drawn
/// for its own camera, as every frame at rest is.
pub fn motion_repaint_camera(
    painted: Camera,
    now: Camera,
    width: f64,
    height: f64,
    ahead: f64,
) -> Option<Camera> {
    const ZOOMING_OUT: f64 = 0.99;
    let ratio = now.scale / painted.scale;
    if ratio.is_nan() || ratio >= ZOOMING_OUT {
        return None;
    }
    // The screen point both cameras show the same world point at: the zoom's centre.
    let still = |painted: f64, now: f64, size: f64| {
        ((now - ratio * painted) / (1.0 - ratio)).clamp(0.0, size)
    };
    let (fx, fy) = (
        still(painted.x, now.x, width),
        still(painted.y, now.y, height),
    );
    let k = 1.0 / ahead;
    Some(Camera {
        x: fx - (fx - now.x) * k,
        y: fy - (fy - now.y) * k,
        scale: now.scale * k,
    })
}

/// What a frame in motion takes from the scene: `visible` and as much around it as a
/// picture [`motion_repaint_camera`] draws `ahead` can show, since that picture is painted
/// from the same frame.
pub fn motion_cull(visible: WorldBounds, ahead: f64) -> WorldBounds {
    let margin_x = (visible.max_x - visible.min_x) * (ahead - 1.0);
    let margin_y = (visible.max_y - visible.min_y) * (ahead - 1.0);
    WorldBounds {
        min_x: visible.min_x - margin_x,
        min_y: visible.min_y - margin_y,
        max_x: visible.max_x + margin_x,
        max_y: visible.max_y + margin_y,
    }
}
