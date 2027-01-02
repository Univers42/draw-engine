//! Bringing a cached picture up to date by painting on top of it.
//!
//! The painter keeps the board in an offscreen picture and redrew all of it whenever the
//! scene changed. Most changes to a big board are an element *added on top* — a shape
//! drawn, a stroke, a paste, every Ctrl+D of a stack of copies — and for those, the new
//! picture is the old one with the new elements painted over it: the same operations in
//! the same order, so the same pixels. Measured on a board of 9,000 shapes at 15%, a
//! duplicate went from ten milliseconds of rasterising the whole board to painting one
//! shape.
//!
//! Nor does it have to be at the top of the stack. What is drawn in a frame goes under that
//! frame and under everything above it, and where two things share no pixel, which of them
//! is painted first cannot be seen: painted last, it is the same picture as long as nothing
//! of what lies above it meets it.
//!
//! This decides *whether* that is so, from the scene's journal. It has to be right in the
//! conservative direction only: any change it cannot prove is on top means a redraw.

use std::collections::HashSet;

use crate::camera::{Camera, WorldBounds};
use crate::render::bounds::{intersects_viewport, render_bounds};
use crate::render::ink::PaintedFor;
use crate::render::opts::is_coloured_loop;
use crate::render::scroll::{
    chrome_digest, is_heavy_at, kept_key, layer_key, live_span, motion_repaint_camera, plan_carry,
    plan_layer, plan_motion_within, strips_are_light, strips_hold_at_most, Carry, KeptPart,
    LayerKey, LayerPlan, MotionBlit, Reach, HEAVY_AHEAD, HEAVY_VIEW, MOTION_AHEAD,
};
use crate::scene::geometry::Rect;
use crate::scene::{Change, DrawElement, DrawElementType, Scene};
use crate::PaintView;

/// What a cached picture holds, beyond the key it was painted under.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureBase {
    /// The scene revision it was painted at.
    pub revision: u64,
    /// Elements that are not in it: the live elements of a gesture, which are drawn over the
    /// picture every frame rather than into it, and what has been added since. Those out of
    /// sight too, carried off by a peer or wholly erased: when the gesture is called off they
    /// are in sight again, and nothing in the journal says so.
    pub left_out: Vec<String>,
}

impl PictureBase {
    /// A picture of all of `view`.
    pub fn whole(view: &PaintView) -> Self {
        Self {
            revision: view.scene_revision,
            left_out: Vec::new(),
        }
    }
}

/// Whether `view` is of what the kept picture is of but for its elements: the same place at
/// the same size and resolution, and the same chrome, whose digest then was `digest`.
///
/// Frames in sight are no matter: their names are painted on the screen and are in no kept
/// picture. The onion skin is one: what is drawn in a cel is ghosted in the next as well,
/// under what that one holds, which is nowhere on top.
fn same_view(painted: (LayerKey, Camera), digest: u64, view: &PaintView) -> bool {
    let (key, camera) = painted;
    camera == view.camera
        && key.scale == view.camera.scale
        && key.dpr == view.dpr
        && key.width == view.width
        && key.height == view.height
        && digest == chrome_digest(view)
        && view.onion.is_empty()
}

/// What to paint over the kept picture to make it `view`'s whole board, or `None` when it
/// already is that or has to be painted again.
///
/// `painted` is what the picture was painted under, `base` what it holds with the chrome
/// digest of then.
pub fn plan_on_top<'a>(
    painted: Option<(LayerKey, Camera)>,
    base: Option<&(PictureBase, u64)>,
    view: &PaintView<'a>,
) -> Option<Vec<&'a DrawElement>> {
    let (base, digest) = base?;
    let painted = painted?;
    // One that lacks nothing and has missed nothing is the board already, or it is not what
    // it says it is: nothing painted over it would help.
    let lacks_nothing = base.revision == view.scene_revision && base.left_out.is_empty();
    if !same_view(painted, *digest, view) || lacks_nothing {
        return None;
    }
    // In a show a thing is not where its box says: then only the top of the stack will do.
    let gap = if view.showing {
        f64::INFINITY
    } else {
        GAP / (view.camera.scale * view.dpr)
    };
    plan_append(base, view.scene, &view.elements, gap)
}

/// `base` as it says the same of the scene as it is now, or `None` when it already does or
/// when the picture is no longer one that can be painted over.
///
/// Asked at every frame of a gesture, which changes what is live at every move: otherwise a
/// stroke of a thousand points would outlive the journal, and its end draw the board again.
pub fn caught_up(base: &PictureBase, scene: &Scene) -> Option<PictureBase> {
    if base.revision == scene.revision() {
        return None;
    }
    let out = on_top(base, scene.changes_since(base.revision)?)?;
    Some(PictureBase {
        revision: scene.revision(),
        // All of them, seen or not: one that is out of sight now is not in the picture either.
        left_out: out.into_iter().map(str::to_string).collect(),
    })
}

/// How a frame is made while something is live: what the two kept pictures round it are to
/// hold, and whether they have to be painted for that.
pub struct LivePlan<'a> {
    /// The picture below is of `view.elements[..first]`.
    pub first: usize,
    pub paint_below: bool,
    /// What is painted between the two, fresh at every frame.
    pub live: Vec<&'a DrawElement>,
    /// What the picture above is of. There is none when this is empty.
    pub above: Vec<&'a DrawElement>,
    pub paint_above: bool,
}

/// Plans a frame of `view` while something is live, and records the kept pictures as they are
/// once that plan is carried out: `painted` and `base` of the one below, as [`plan_on_top`]
/// has them, and `above_painted` of the one above.
pub fn plan_live<'a>(
    painted: &mut Option<(LayerKey, Camera)>,
    base: &mut Option<(PictureBase, u64)>,
    above_painted: &mut Option<(LayerKey, Camera)>,
    view: &PaintView<'a>,
) -> LivePlan<'a> {
    let is_live = |element: &&DrawElement| view.live.contains(&element.id);
    let (first, end) = live_span(&view.elements, is_live);
    let (live, above): (Vec<&DrawElement>, Vec<&DrawElement>) = if view.showing {
        (
            view.elements[first..end].to_vec(),
            view.elements[end..].to_vec(),
        )
    } else {
        view.elements[first..]
            .iter()
            .partition(|element| view.live.contains(&element.id))
    };
    let stale = |kept: Option<(LayerKey, Camera)>, key: LayerKey| {
        !matches!(plan_layer(kept, key, view.camera), LayerPlan::Reuse)
    };

    if let Some((base, _)) = base {
        if let Some(now) = caught_up(base, view.scene) {
            *base = now;
        }
    }
    let below_key = kept_key(view, KeptPart::Below, first);
    let mut paint_below = false;
    if stale(*painted, below_key) {
        let adopted = plan_below(*painted, base.as_ref(), view, &live);
        paint_below = adopted.is_none();
        *base = adopted
            .or_else(|| {
                // Everything but the live elements, when they are the top of the stack: then
                // the whole scene is this picture with them painted over it, which is how the
                // frame after the gesture gets it. Never after a show: its picture is of a
                // moment, with what had not begun left out of it, and the board at rest is not
                // that picture with anything painted over it.
                (above.is_empty() && !view.showing).then(|| PictureBase {
                    revision: view.scene_revision,
                    left_out: view.live.iter().cloned().collect(),
                })
            })
            .map(|base| (base, chrome_digest(view)));
        *painted = Some((below_key, view.camera));
    }

    let mut paint_above = false;
    if !above.is_empty() {
        let above_key = kept_key(view, KeptPart::Above, above.len());
        paint_above = stale(*above_painted, above_key);
        *above_painted = Some((above_key, view.camera));
    }
    LivePlan {
        first,
        paint_below,
        live,
        above,
        paint_above,
    }
}

/// What is done to the kept picture before a frame in motion shows it.
pub enum Kept<'a> {
    /// Nothing: it is near enough as it is.
    AsItIs,
    /// It follows the pan.
    Carried(Carry<'a>),
    /// The board is painted whole, for this camera, further out than the frame's.
    Ahead(Camera),
    /// It is shown as it is, bare where it does not reach, while the board for this camera,
    /// further out than the frame's, is painted a part a frame ([`Slices`]): on a heavy
    /// board, painted there in one frame, a zoom out stood still at each notch of the wheel.
    Later(Camera),
}

/// What is done about the strips a kept picture does not reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strips {
    /// Painted for real, at every frame.
    Painted,
    /// Left as paper: the picture on its way has them.
    Bare,
}

/// Whether a picture of `view` can be made a part a frame: of the board as it stands, with
/// no hand on anything, no show, no ghost of another cel, and not for a film.
fn is_made_in_parts(view: &PaintView) -> bool {
    view.live.is_empty() && is_made_in_parts_of(view)
}

/// [`is_made_in_parts`], whether or not a hand is on something.
fn is_made_in_parts_of(view: &PaintView) -> bool {
    !view.showing && view.onion.is_empty() && view.painted_for == PaintedFor::Board
}

/// How a frame is made while the camera moves and nothing is live: what becomes of the kept
/// picture, and where it is then shown. What it does not cover is painted over it.
pub struct MovingPlan<'a> {
    pub kept: Kept<'a>,
    pub blit: MotionBlit,
}

/// Plans a frame of `view` from the picture kept of the same board, or `None` when that has to
/// be painted where the camera is, as at rest. Records the picture as it is once the plan is
/// carried out, as [`plan_live`] does.
///
/// A carried picture is for the motion alone. Its parts are joined on whole pixels, which is
/// not to the last level what painting it whole gives, so it is recorded with no base: nothing
/// is painted on top of it, and [`plan_still`] does not take it for the board.
///
/// `later` is the camera of a picture already on its way ([`Kept::Later`]): it is gone on
/// with for as long as it would serve this frame, so that a zoom out is not begun again at
/// every step of it. Nothing is recorded for a picture on its way: the painter records it
/// when it is whole.
pub fn plan_moving<'a>(
    painted: &mut Option<(LayerKey, Camera)>,
    base: &mut Option<(PictureBase, u64)>,
    view: &PaintView<'a>,
    later: Option<Camera>,
) -> Option<MovingPlan<'a>> {
    let (old_key, from) = (*painted)?;
    let key = layer_key(view);
    let scale = old_key.scale;
    if !view.in_motion || old_key != (LayerKey { scale, ..key }) {
        return None;
    }
    let reach = Reach::of(view);
    let device = |side: f64| (side * view.dpr).round().max(1.0);
    let (width, height) = (device(view.width), device(view.height));
    let shown =
        |from: Camera| plan_motion_within(reach, from, view.camera, view.dpr, width, height);
    let kept = |reach: Reach| {
        plan_motion_within(reach, from, view.camera, view.dpr, width, height)
            .filter(|blit| strips_are_light(view, reach, blit))
    };
    // A pan blurs nothing, and a picture that lacks nothing of what the window shows is the
    // board wherever it has gone: what it does not reach is paper. On a heavy board it is
    // kept so. Slid half off the screen the frame is a light one, and carried, the picture
    // was cut down to the window: the rest of the board was painted again to pan back to.
    let panned = from.scale == view.camera.scale && view.scene.total_len() >= HEAVY_VIEW;
    let whole = || {
        plan_motion_within(Reach::HEAVY, from, view.camera, view.dpr, width, height)
            .filter(|blit| panned && strips_hold_at_most(view, blit, 0))
    };
    if let Some(blit) = kept(reach).or_else(whole) {
        let kept = Kept::AsItIs;
        return Some(MovingPlan { kept, blit });
    }
    if let Some(carry) = plan_carry((old_key, from), view) {
        let blit = shown(carry.camera)?;
        *painted = Some((key, carry.camera));
        *base = None;
        let kept = Kept::Carried(carry);
        return Some(MovingPlan { kept, blit });
    }
    // Zooming out, the repaint is drawn further out than the camera, so the steps after this
    // one are served by it too.
    let further = |by: f64| motion_repaint_camera(from, view.camera, view.width, view.height, by);
    // Heavy by what the picture further out would hold, too: a camera drawing back from a
    // few things may have the crowd all around it.
    let heavy = reach == Reach::HEAVY
        || further(MOTION_AHEAD).is_some_and(|ahead| is_heavy_at(view, ahead));
    let reach = if heavy { Reach::HEAVY } else { reach };
    let shown =
        |from: Camera| plan_motion_within(reach, from, view.camera, view.dpr, width, height);
    let Some(ahead) = further(if heavy { HEAVY_AHEAD } else { MOTION_AHEAD }) else {
        // Nearer than a heavy frame keeps its picture, the board was painted where the
        // camera is in that one frame. The picture is shown all the same, softer, and the
        // board there is made a part a frame; the steps after go on with that one.
        let meanwhile = || {
            plan_motion_within(Reach::MEANWHILE, from, view.camera, view.dpr, width, height)
                .filter(|_| heavy && view.camera.scale > from.scale && is_made_in_parts(view))
        };
        if let Some(blit) = meanwhile() {
            let serves = |camera: &Camera| {
                shown(*camera).is_some_and(|blit| strips_are_light(view, reach, &blit))
            };
            let kept = Kept::Later(later.filter(serves).unwrap_or(view.camera));
            return Some(MovingPlan { kept, blit });
        }
        // Neither carried nor drawn further out: strips too full for a heavy frame are
        // still less to paint than the board, for as long as a light frame would keep them.
        let blit = plan_motion_within(Reach::LIGHT, from, view.camera, view.dpr, width, height)?;
        let kept = Kept::AsItIs;
        return Some(MovingPlan { kept, blit });
    };
    // A heavy board is not painted there in this frame: the picture it has is shown, and
    // the one further out is made a part a frame.
    if let Some(blit) = shown(from).filter(|_| heavy && is_made_in_parts(view)) {
        let serves = |camera: &Camera| {
            shown(*camera).is_some_and(|blit| strips_are_light(view, reach, &blit))
        };
        let kept = Kept::Later(later.filter(serves).unwrap_or(ahead));
        return Some(MovingPlan { kept, blit });
    }
    let blit = shown(ahead)?;
    let scale = ahead.scale;
    *painted = Some((LayerKey { scale, ..key }, ahead));
    *base = Some((PictureBase::whole(view), chrome_digest(view)));
    let kept = Kept::Ahead(ahead);
    Some(MovingPlan { kept, blit })
}

/// The exact picture of a frame at rest, painted into the second canvas a part at each frame
/// while the kept one is shown where the camera is: a board too heavy to paint inside a frame
/// ([`Reach::HEAVY`]) stood still for the whole of it each time the camera came to rest, which
/// is after every notch of a wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slices {
    /// The frame it is a picture of. Another one is another picture, begun again.
    pub key: LayerKey,
    pub camera: Camera,
    /// How many elements the frame holds, and how many of them are in it, from the bottom of
    /// the stack. The key says they are the same ones for as long as it is the same; counted
    /// all the same, since one more or one less would put every one after it out of step.
    pub of: usize,
    pub done: usize,
    /// What is on the screen over the kept picture shown meanwhile: the frames' names as they
    /// were painted, or `None` with any chrome there or nothing shown yet.
    pub over: Option<u64>,
}

/// How many elements a slice paints at most, whatever the clock says: a frame's worth on a slow
/// machine, and what makes a slice the same on every machine for a test.
pub const SLICE_AT_MOST: usize = 2_000;

/// How long a slice paints for, in milliseconds, before it leaves the rest to the next frame.
pub const SLICE_MS: f64 = 6.0;

/// Where the kept picture is shown while the exact one of `view` is painted in [`Slices`], or
/// `None` when that one is painted at once, as it always was: a frame that is not at rest, one
/// with something live, a show, a film's, one light enough to paint inside a frame, and one the
/// kept picture is not of.
///
/// Nor one it does not cover but for strips that hold little ([`strips_are_light`]), unless
/// the strips are `bare` already: the frames before this one left them so, for a picture on
/// its way ([`Kept::Later`]), and they are left so until this one is whole.
pub fn plan_slices(
    painted: Option<(LayerKey, Camera)>,
    view: &PaintView,
    bare: bool,
) -> Option<(MotionBlit, Strips)> {
    let (old_key, from) = painted?;
    let scale = old_key.scale;
    let reach = Reach::of(view);
    if view.in_motion || !is_made_in_parts(view) || reach != Reach::HEAVY {
        return None;
    }
    let key = layer_key(view);
    if old_key != (LayerKey { scale, ..key }) {
        return None;
    }
    let device = |side: f64| (side * view.dpr).round().max(1.0);
    let (width, height) = (device(view.width), device(view.height));
    // However soft: it is what the last frame of the move showed.
    let blit = plan_motion_within(Reach::MEANWHILE, from, view.camera, view.dpr, width, height)?;
    if strips_are_light(view, reach, &blit) {
        Some((blit, Strips::Painted))
    } else {
        bare.then_some((blit, Strips::Bare))
    }
}

/// How many separate parts a picture is repaired in. More are repaired as one: the box
/// round them all.
const REPAIRS_AT_MOST: usize = 32;

/// The content of a picture that holds what is live as it was shown
/// ([`Repair::live`]), which is no revision of a scene: the board at rest is never that
/// picture as it is, and it is the layer below nothing.
pub const HOLDS_LIVE: u64 = u64::MAX;

/// Where a kept picture is painted again ([`plan_repair`]), in whole device pixels.
pub struct Repair {
    pub parts: Vec<Rect>,
    /// Those of them something live is shown in, or was before it was live. The next repair
    /// paints them again whatever the journal says: nothing in it speaks of a peer's
    /// preview, of the pieces an eraser leaves before the release, of what stands still and
    /// is cut off by what moves.
    pub live: Vec<Rect>,
}

/// `world` in the window of `view`, in whole device pixels and those an edge is smoothed
/// over: a part that ends inside a pixel leaves it a blend of what was there and what is.
/// `None` for what is outside the window.
fn device_part(view: &PaintView, world: WorldBounds) -> Option<Rect> {
    let device = |side: f64| (side * view.dpr).round().max(1.0);
    let (width, height) = (device(view.width), device(view.height));
    let from = crate::world_to_screen(view.camera, world.min_x, world.min_y);
    let to = crate::world_to_screen(view.camera, world.max_x, world.max_y);
    let x = ((from.x * view.dpr).floor() - 2.0).max(0.0);
    let y = ((from.y * view.dpr).floor() - 2.0).max(0.0);
    let right = ((to.x * view.dpr).ceil() + 2.0).min(width);
    let bottom = ((to.y * view.dpr).ceil() + 2.0).min(height);
    let part = Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    };
    // A box that is not a number is the whole window.
    let part = if part.width.is_nan() || part.height.is_nan() {
        Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    } else {
        part
    };
    (part.width > 0.0 && part.height > 0.0).then_some(part)
}

/// The parts of the kept picture that are no longer the board, when it can be repaired there
/// instead of painted again; `None` when it is painted again.
///
/// A board too heavy to paint inside a frame was painted whole for every change to something
/// in its picture: a shape picked up, and put down, a colour, a peer's edit. The scene's
/// journal says what changed since the picture and where each thing was
/// ([`Scene::was_since`]); where it was and where it is are cleared and painted again, with
/// everything that has ink there, in the order of the stack ([`is_inked_in`]). The rest of the
/// picture is the board already.
///
/// What is live is another picture at every frame, and not all of it by the journal: it is
/// painted again where it is shown, where the scene has it, and where the repair before this
/// one showed it — `lifted`, of a picture that [`HOLDS_LIVE`].
///
/// Not a light board, which is painted inside a frame. Not a camera that moves, a show, a
/// ghost of another cel, a film: those have their own pictures. Not a picture that is not
/// the whole board where the camera is, nor one the journal no longer reaches, nor after a
/// change of order that is not said of its elements. And not when the parts hold more than
/// a frame paints of a board ([`SLICE_AT_MOST`]).
pub fn plan_repair(
    painted: Option<(LayerKey, Camera)>,
    base: Option<&(PictureBase, u64)>,
    view: &PaintView,
    lifted: &[Rect],
) -> Option<Repair> {
    let (old_key, camera) = painted?;
    let (base, digest) = base?;
    let content = old_key.content;
    let same = old_key
        == (LayerKey {
            content,
            ..layer_key(view)
        })
        && camera == view.camera;
    let heavy = view.scene.total_len() >= HEAVY_VIEW;
    if !heavy || view.in_motion || !is_made_in_parts_of(view) || !same {
        return None;
    }
    if !base.left_out.is_empty() || *digest != chrome_digest(view) {
        return None;
    }
    if view.live.len() > SLICE_AT_MOST {
        return None;
    }
    let changes = view.scene.changes_since(base.revision)?;
    let was = view.scene.was_since(base.revision)?;
    let add = |parts: &mut Vec<Rect>, part: Option<Rect>| {
        parts.extend(part.filter(|part| !parts.contains(part)));
    };
    let mut parts: Vec<Rect> = Vec::new();
    if content == HOLDS_LIVE {
        lifted.iter().for_each(|part| add(&mut parts, Some(*part)));
    }
    for ((_, change), was) in changes.iter().zip(was) {
        add(&mut parts, was.and_then(|was| device_part(view, was)));
        let now = match change {
            Change::Appended(id) | Change::Touched(id) => std::slice::from_ref(id),
            Change::Placed(ids) => ids.as_slice(),
            Change::Removed(_) => &[],
            Change::Rearranged => return None,
        };
        for element in now.iter().filter_map(|id| view.scene.get(id)) {
            if !element.is_deleted {
                add(&mut parts, device_part(view, ink_bounds(element)));
            }
        }
    }
    let mut live: Vec<Rect> = Vec::new();
    let shown = view.elements.iter().copied();
    let shown = shown.filter(|element| view.live.contains(&element.id));
    let stored = view.live.iter().filter_map(|id| view.scene.get(id));
    for element in shown.chain(stored.filter(|stored| !stored.is_deleted)) {
        add(&mut live, device_part(view, ink_bounds(element)));
    }
    live.iter().for_each(|part| add(&mut parts, Some(*part)));
    if parts.len() > REPAIRS_AT_MOST {
        let right = parts.iter().map(|p| p.x + p.width).fold(0.0, f64::max);
        let bottom = parts.iter().map(|p| p.y + p.height).fold(0.0, f64::max);
        let x = parts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let y = parts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        parts = vec![Rect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }];
    }
    let inked = view
        .elements
        .iter()
        .filter(|element| is_inked_in(view, element, &parts));
    (inked.take(SLICE_AT_MOST + 1).count() <= SLICE_AT_MOST).then_some(Repair { parts, live })
}

/// Whether any of `element` may be painted in one of `parts`, which are in device pixels: by
/// the box nothing of it is painted outside of ([`ink_bounds`]), where a strip that has come
/// into sight under a moving camera asks the one it is culled by.
pub fn is_inked_in(view: &PaintView, element: &DrawElement, parts: &[Rect]) -> bool {
    let ink = ink_bounds(element);
    let from = crate::world_to_screen(view.camera, ink.min_x, ink.min_y);
    let to = crate::world_to_screen(view.camera, ink.max_x, ink.max_y);
    let (x, y) = (from.x * view.dpr, from.y * view.dpr);
    let (right, bottom) = (to.x * view.dpr, to.y * view.dpr);
    // A box that is not a number is in every part.
    !(x.is_finite() && y.is_finite() && right.is_finite() && bottom.is_finite())
        || parts.iter().any(|part| {
            x < part.x + part.width && right > part.x && y < part.y + part.height && bottom > part.y
        })
}

/// What to do with the kept picture when `view` is to be shown exactly. One without a base is
/// not the board to the pixel, whatever its key says ([`plan_moving`]).
pub fn plan_still(
    painted: Option<(LayerKey, Camera)>,
    base: Option<&(PictureBase, u64)>,
    view: &PaintView,
) -> LayerPlan {
    plan_layer(painted.and(base).and(painted), layer_key(view), view.camera)
}

/// What the kept picture holds as the layer below a gesture whose elements are `live`, when
/// it already is that layer ([`holds_all_but`]), or `None` when it has to be painted.
fn plan_below(
    painted: Option<(LayerKey, Camera)>,
    base: Option<&(PictureBase, u64)>,
    view: &PaintView,
    live: &[&DrawElement],
) -> Option<PictureBase> {
    let (base, digest) = base?;
    if !same_view(painted?, *digest, view) || !holds_all_but(base, view.scene, &view.elements, live)
    {
        return None;
    }
    // One that is live and out of sight is not in `live`, and the picture has it all the same
    // where it was before — unless that was out of sight as well. Nothing else changed it: the
    // journal would have said so.
    let out = on_top(base, view.scene.changes_since(base.revision)?)?;
    let sight = crate::camera::visible_world_rect(view.camera, view.width, view.height);
    let holds = |id: &String| {
        !out.contains(id.as_str())
            && (view.scene.get(id))
                .is_some_and(|el| !el.is_deleted && intersects_viewport(el, &sight))
    };
    // Nor is what stands still cut where it was, when its frame is live.
    let cut_by_live = |element: &&DrawElement| {
        let frame = cut_as(element, view.scene).frame_id.as_ref();
        !view.live.contains(&element.id) && frame.is_some_and(|id| view.live.contains(id))
    };
    if view.live.iter().any(holds) || view.elements.iter().any(cut_by_live) {
        return None;
    }
    let left_out: HashSet<&String> = base.left_out.iter().chain(view.live).collect();
    Some(PictureBase {
        revision: base.revision,
        left_out: left_out.into_iter().cloned().collect(),
    })
}

/// What `element` is cut at a frame as: its shape, for a label (`engine/frame.rs`).
fn cut_as<'a>(element: &'a DrawElement, scene: &'a Scene) -> &'a DrawElement {
    let shape = element.container_id.as_ref().and_then(|id| scene.get(id));
    shape.unwrap_or(element)
}

/// How far apart, in device pixels, two things are taken to share no pixel: what an edge is
/// smoothed over, and a line thinner than a pixel.
const GAP: f64 = 6.0;

/// The elements the picture of `base` does not hold after `changes`, or `None` when something
/// it does hold is no longer as it was, or where.
fn on_top<'a>(base: &'a PictureBase, changes: &'a [(u64, Change)]) -> Option<HashSet<&'a str>> {
    let mut out: HashSet<&str> = base.left_out.iter().map(String::as_str).collect();
    for (_, change) in changes {
        let held = match change {
            Change::Appended(id) => {
                out.insert(id.as_str());
                false
            }
            // A change to something already in the picture cannot be painted over it:
            // the old version is in there.
            Change::Touched(id) => !out.contains(id.as_str()),
            Change::Placed(ids) => !ids.iter().all(|id| out.contains(id.as_str())),
            Change::Removed(id) => !out.remove(id.as_str()),
            Change::Rearranged => true,
        };
        if held {
            return None;
        }
    }
    Some(out)
}

/// The elements to paint over the picture to make it the scene as it is now, in order, or
/// `None` when painting on top cannot get there.
///
/// `visible` is what the frame draws of `scene`, in stacking order, and `gap` the least
/// distance at which two things share no pixel: without end, they have to be the top of the
/// stack.
pub fn plan_append<'a>(
    base: &PictureBase,
    scene: &Scene,
    visible: &[&'a DrawElement],
    gap: f64,
) -> Option<Vec<&'a DrawElement>> {
    let out = on_top(base, scene.changes_since(base.revision)?)?;
    let is_out = |element: &DrawElement| out.contains(element.id.as_str());
    let top: Vec<&DrawElement> = visible.iter().copied().filter(|el| is_out(el)).collect();
    // A group is cut at a frame or shown whole for what of it is in the frame
    // (`engine/frame.rs`), so one more in it may change how the picture has the others: seen or
    // not, for the part of the frame it is over may be out of sight.
    let groups: HashSet<&String> = (out.iter())
        .filter_map(|id| scene.get(id)?.group_ids.last())
        .collect();
    // And what is in a frame is cut where that is, a label with its shape: a frame the picture
    // does not hold may be elsewhere than it was when what is held was cut.
    let cut_anew = |element: &DrawElement| {
        let owner = cut_as(element, scene);
        owner.frame_id.as_ref().is_some_and(|frame| {
            out.contains(frame.as_str())
                || (owner.group_ids.last()).is_some_and(|group| groups.contains(group))
        })
    };
    // ponytail: one box round all that is new so far, so a paste at two ends of a board is
    // painted again for what lies between; a box each would do, at their number times the
    // board's.
    let mut new: Option<WorldBounds> = None;
    for element in visible {
        if is_out(element) {
            let ink = ink_bounds(element);
            let ink = WorldBounds {
                min_x: ink.min_x - gap,
                min_y: ink.min_y - gap,
                max_x: ink.max_x + gap,
                max_y: ink.max_y + gap,
            };
            new = Some(new.map_or(ink, |new| WorldBounds {
                min_x: new.min_x.min(ink.min_x),
                min_y: new.min_y.min(ink.min_y),
                max_x: new.max_x.max(ink.max_x),
                max_y: new.max_y.max(ink.max_y),
            }));
        } else if new.is_some_and(|new| meets(element, &new)) || cut_anew(element) {
            return None;
        }
    }
    Some(top)
}

/// The box nothing of `element` is painted outside of.
///
/// Wider than [`render_bounds`], which is what is culled by: a sketched line bows with its
/// length, a rounded one swings past its points, a pen is several strokes wide, a note has a
/// shadow and a letter may lean out of its line. There a pixel too few is a thing that goes a
/// pixel early; here it would be one painted over what hides it.
pub(crate) fn ink_bounds(element: &DrawElement) -> WorldBounds {
    let b = render_bounds(element);
    let span = (b.max_x - b.min_x).hypot(b.max_y - b.min_y);
    let mut reach =
        element.stroke_width + 8.0 * element.unit() + 0.05 * element.roughness.max(0.0) * span;
    match element.kind {
        // A sharp turn of a line comes to a point, five widths out at most; a pen is over four
        // of them wide, and its colour is the inside of a rounded line.
        DrawElementType::Line | DrawElementType::Arrow | DrawElementType::Freedraw => {
            reach += 5.0 * element.stroke_width;
            if element.kind != DrawElementType::Freedraw || is_coloured_loop(element) {
                reach += 0.25 * span;
            }
        }
        DrawElementType::Text => reach += crate::text::layout::font_size_of(element) / 2.0,
        _ => {}
    }
    // A box that is not a number is every box.
    if !(span + reach).is_finite() {
        return WorldBounds {
            min_x: f64::NEG_INFINITY,
            min_y: f64::NEG_INFINITY,
            max_x: f64::INFINITY,
            max_y: f64::INFINITY,
        };
    }
    WorldBounds {
        min_x: b.min_x - reach,
        min_y: b.min_y - reach,
        max_x: b.max_x + reach,
        max_y: b.max_y + reach,
    }
}

/// Whether any of `element` may be painted in `area`.
///
/// A frame is its edge alone, as it is never filled (`render/opts.rs`): what is well inside
/// one does not meet it. A turned one is taken for its whole box.
fn meets(element: &DrawElement, area: &WorldBounds) -> bool {
    let ink = ink_bounds(element);
    if element.kind == DrawElementType::Frame && element.angle == 0.0 {
        let edge = crate::scene::element_bounds(element);
        // As far inside the edge as the ink reaches outside it, and clear of the corners.
        let corner = crate::render::shape::corner_radius(
            (edge.max_x - edge.min_x).min(edge.max_y - edge.min_y),
            element,
        ) * 0.3;
        let inside = area.min_x > 2.0 * edge.min_x - ink.min_x + corner
            && area.min_y > 2.0 * edge.min_y - ink.min_y + corner
            && area.max_x < 2.0 * edge.max_x - ink.max_x - corner
            && area.max_y < 2.0 * edge.max_y - ink.max_y - corner;
        if inside {
            return false;
        }
    }
    let apart = ink.min_x > area.max_x
        || ink.max_x < area.min_x
        || ink.min_y > area.max_y
        || ink.max_y < area.min_y;
    !apart
}

/// Whether the picture already *is* everything below a gesture's live elements: every
/// element it lacks is live and on top, and every live element is one it lacks.
///
/// Then the layer a gesture draws over needs no painting at all. The first frame of every
/// new shape, stroke or Alt-drag copy used to paint all the rest of the board afresh —
/// ten milliseconds on 9,000 shapes, for a picture that was already on screen.
fn holds_all_but(
    base: &PictureBase,
    scene: &Scene,
    visible: &[&DrawElement],
    live: &[&DrawElement],
) -> bool {
    let Some(top) = plan_append(base, scene, visible, f64::INFINITY) else {
        return false;
    };
    // The same elements: a live one the picture holds would show twice — once where it
    // was, in the picture, and once where it is going.
    top.len() == live.len() && top.iter().zip(live).all(|(a, b)| a.id == b.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::element::{create_element, DrawElementStyle, DrawElementType, Geometry};
    use crate::scene::Scene;

    fn shape(id: &str) -> DrawElement {
        let mut element = create_element(
            DrawElementType::Rectangle,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
            },
            DrawElementStyle::default(),
            0.0,
        );
        element.id = id.into();
        element
    }

    fn board() -> Scene {
        Scene::new(["a", "b", "c"].map(shape))
    }

    fn ids(elements: Option<Vec<&DrawElement>>) -> Option<Vec<String>> {
        elements.map(|all| all.into_iter().map(|e| e.id.clone()).collect())
    }

    fn plan(scene: &Scene, base: &PictureBase) -> Option<Vec<String>> {
        let visible = scene.ordered_refs();
        ids(plan_append(base, scene, &visible, 6.0))
    }

    fn painted(scene: &Scene) -> PictureBase {
        PictureBase {
            revision: scene.revision(),
            left_out: Vec::new(),
        }
    }

    #[test]
    fn an_element_added_on_top_is_painted_over_the_picture() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.add(shape("e"));
        assert_eq!(plan(&scene, &base), Some(vec!["d".into(), "e".into()]));
    }

    #[test]
    fn a_new_element_changed_again_is_still_only_on_top() {
        // A commit stamps what it made: the new element is touched after it is added,
        // and it is painted as it is now.
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.update("d", |e| e.version += 1);
        assert_eq!(plan(&scene, &base), Some(vec!["d".into()]));
    }

    #[test]
    fn a_change_to_anything_in_the_picture_redraws_it() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.update("b", |e| e.x += 1.0);
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn a_reorder_or_a_hard_delete_of_what_is_in_the_picture_redraws_it() {
        let changes: [fn(&mut Scene); 3] = [
            |scene| scene.bring_to_front("a"),
            |scene| scene.place_above(&["a".into()], "b"),
            |scene| scene.discard("c"),
        ];
        for change in changes {
            let mut scene = board();
            let base = painted(&scene);
            change(&mut scene);
            assert_eq!(plan(&scene, &base), None);
        }
    }

    #[test]
    fn what_was_never_in_the_picture_goes_without_a_trace() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.discard("d");
        assert_eq!(plan(&scene, &base), Some(vec![]));
    }

    #[test]
    fn nothing_changed_is_nothing_to_paint() {
        let scene = board();
        assert_eq!(plan(&scene, &painted(&scene)), Some(vec![]));
    }

    #[test]
    fn a_picture_of_another_scene_is_never_painted_over() {
        // The trap: a new scene's journal is nothing but additions — its own elements —
        // so a picture of the old board would take them all, painted over the old board.
        let old = board();
        let base = painted(&old);
        let mut replacement = Scene::new(["x"].map(shape));
        replacement.add(shape("y"));
        assert_eq!(plan(&replacement, &base), None);
    }

    #[test]
    fn what_a_gesture_left_out_is_painted_on_top_when_it_ends() {
        // The live elements were drawn over the picture while the gesture ran; when it
        // ends they are painted into it, which is the whole scene again.
        let mut scene = board();
        let base = PictureBase {
            revision: scene.revision(),
            left_out: vec!["c".into()],
        };
        scene.update("c", |e| e.x += 5.0);
        assert_eq!(plan(&scene, &base), Some(vec!["c".into()]));
    }

    #[test]
    fn what_was_left_out_must_still_be_over_what_it_meets() {
        // Left out of the picture, with something of the picture above it in the same place:
        // painting it over would put that one underneath.
        let scene = board();
        let base = PictureBase {
            revision: scene.revision(),
            left_out: vec!["b".into()],
        };
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn a_journal_that_no_longer_reaches_back_redraws_it() {
        let mut scene = board();
        let base = painted(&scene);
        for i in 0..2000 {
            scene.add(shape(&format!("n{i}")));
        }
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn a_deleted_new_element_is_not_painted() {
        // A soft delete keeps the element, marked; nothing draws a tombstone.
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.add(shape("e"));
        scene.remove("d", 0.0);
        assert_eq!(plan(&scene, &base), Some(vec!["e".into()]));
    }

    fn live<'a>(scene: &'a Scene, ids: &[&str]) -> Vec<&'a DrawElement> {
        scene
            .ordered_refs()
            .into_iter()
            .filter(|e| ids.contains(&e.id.as_str()))
            .collect()
    }

    fn holds(scene: &Scene, base: &PictureBase, ids: &[&str]) -> bool {
        holds_all_but(base, scene, &scene.ordered_refs(), &live(scene, ids))
    }

    #[test]
    fn a_new_element_being_drawn_leaves_the_picture_as_it_is() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.update("d", |e| e.width += 5.0);
        assert!(holds(&scene, &base, &["d"]));
    }

    #[test]
    fn an_element_the_picture_holds_cannot_be_live_over_it() {
        // Dragging something already drawn: the picture has it where it was.
        let scene = board();
        let base = painted(&scene);
        assert!(!holds(&scene, &base, &["c"]));
    }

    #[test]
    fn something_new_that_is_not_live_is_not_in_the_picture_either() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.add(shape("e"));
        assert!(!holds(&scene, &base, &["e"]));
    }

    fn at(kind: DrawElementType, id: &str, x: f64, y: f64, side: f64) -> DrawElement {
        let place = Geometry {
            x,
            y,
            width: side,
            height: side,
        };
        let mut element = create_element(kind, place, DrawElementStyle::default(), 0.0);
        element.id = id.into();
        element
    }

    /// Whether a new box at (100, 100), 100 on a side, put under `above`, is painted over a
    /// picture that holds that one.
    fn goes_over(above: DrawElement) -> bool {
        new_goes_over(above, |_| {})
    }

    fn new_goes_over(above: DrawElement, change: fn(&mut DrawElement)) -> bool {
        let over = above.id.clone();
        let mut scene = Scene::new([shape("a"), above]);
        let base = painted(&scene);
        let mut new = at(DrawElementType::Rectangle, "new", 100.0, 100.0, 100.0);
        change(&mut new);
        scene.add(new);
        scene.place_below(&["new".into()], &over);
        let plan = plan(&scene, &base);
        assert!(plan.is_none() || plan == Some(vec!["new".into()]));
        plan.is_some()
    }

    #[test]
    fn what_goes_under_something_is_painted_over_the_picture_when_the_two_do_not_meet() {
        use DrawElementType::{Ellipse, Rectangle};
        assert!(goes_over(at(Rectangle, "far", 400.0, 100.0, 50.0)));
        assert!(!goes_over(at(Rectangle, "on it", 150.0, 150.0, 200.0)));
        assert!(!goes_over(at(Ellipse, "round it", 50.0, 50.0, 200.0)));
    }

    #[test]
    fn two_that_meet_by_the_width_of_a_line_alone_do_meet() {
        // Their boxes are 40 apart.
        let beside = || at(DrawElementType::Rectangle, "beside", 250.0, 100.0, 50.0);
        assert!(goes_over(beside()));
        let mut thick = beside();
        thick.stroke_width = 90.0;
        assert!(!goes_over(thick));
        assert!(!new_goes_over(beside(), |new| new.stroke_width = 90.0));
    }

    #[test]
    fn a_turned_thing_is_where_it_is_seen() {
        // Flat it passes 60 above the new one; stood on its end it goes through it.
        let bar = |angle: f64| {
            let mut bar = at(DrawElementType::Rectangle, "bar", 50.0, 0.0, 20.0);
            (bar.width, bar.angle) = (200.0, angle);
            bar
        };
        assert!(goes_over(bar(0.0)));
        assert!(!goes_over(bar(std::f64::consts::FRAC_PI_2)));
    }

    #[test]
    fn a_frame_is_met_at_its_edge_and_not_inside_it() {
        let frame = |x: f64, side: f64| {
            let mut frame = at(DrawElementType::Frame, "f", x, x, side);
            frame.roughness = 0.0;
            frame
        };
        assert!(goes_over(frame(20.0, 300.0)));
        assert!(!goes_over(frame(95.0, 300.0)), "by its edge");
        assert!(!goes_over(frame(150.0, 300.0)), "through its edge");
        assert!(
            !goes_over(frame(140.0, 10.0)),
            "smaller than what it is over"
        );
        let mut turned = frame(20.0, 300.0);
        turned.angle = 0.3;
        assert!(!goes_over(turned));
    }

    #[test]
    fn what_a_frame_cuts_is_judged_by_all_of_it() {
        // Both are seen in part only, and the parts may be apart: painted again all the same.
        let child = || {
            let mut child = at(DrawElementType::Rectangle, "child", 150.0, 150.0, 200.0);
            child.frame_id = Some("g".into());
            child
        };
        assert!(!goes_over(child()));
        assert!(!new_goes_over(child(), |new| new.frame_id = Some("f".into())));
    }

    #[test]
    fn a_label_and_a_tracing_picture_are_met_as_anything_is() {
        let mut label = at(DrawElementType::Text, "label", 210.0, 120.0, 20.0);
        label.container_id = Some("a".into());
        assert!(!goes_over(label.clone()), "a letter leans out of its line");
        label.x = 400.0;
        assert!(goes_over(label));

        let mut picture = at(DrawElementType::Image, "p", 0.0, 0.0, 500.0);
        picture.opacity = 30.0;
        assert!(!goes_over(picture.clone()));
        // Under what is drawn, where it belongs, it is no matter.
        let mut scene = Scene::new([picture, shape("a")]);
        let base = painted(&scene);
        scene.add(at(DrawElementType::Rectangle, "new", 100.0, 100.0, 100.0));
        scene.place_below(&["new".into()], "a");
        assert_eq!(plan(&scene, &base), Some(vec!["new".into()]));
    }

    #[test]
    fn one_more_in_a_group_that_a_frame_cuts_redraws_it() {
        let mate = |frame: Option<&str>| {
            let mut mate = at(DrawElementType::Rectangle, "mate", 400.0, 400.0, 20.0);
            mate.group_ids = vec!["inner".into(), "g".into()];
            mate.frame_id = frame.map(str::to_string);
            mate
        };
        let join: fn(&mut DrawElement) = |new| new.group_ids = vec!["g".into()];
        assert!(new_goes_over(mate(None), join));
        assert!(new_goes_over(mate(Some("f")), |_| {}));
        assert!(!new_goes_over(mate(Some("f")), join));
        // Under it in the stack as much as over it.
        let mut scene = Scene::new([mate(Some("f"))]);
        let base = painted(&scene);
        let mut new = at(DrawElementType::Rectangle, "new", 100.0, 100.0, 100.0);
        join(&mut new);
        scene.add(new);
        assert_eq!(plan(&scene, &base), None);
        scene.discard("new");
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn what_is_nowhere_is_everywhere() {
        let mut lost = at(DrawElementType::Rectangle, "lost", 400.0, 400.0, 20.0);
        lost.width = f64::NAN;
        assert!(!goes_over(lost));
        let far = at(DrawElementType::Rectangle, "far", 400.0, 100.0, 50.0);
        assert!(!new_goes_over(far.clone(), |new| new.width = f64::INFINITY));

        // One of several, whose place is known.
        let mut scene = Scene::new([far]);
        let base = painted(&scene);
        for (id, width) in [("lost", f64::NAN), ("new", 100.0)] {
            let mut new = at(DrawElementType::Rectangle, id, 100.0, 100.0, 100.0);
            new.width = width;
            scene.add(new);
            scene.place_below(&[id.into()], "far");
        }
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn a_picture_brought_up_to_date_at_each_change_is_never_too_old() {
        let mut scene = board();
        let mut base = painted(&scene);
        scene.add(shape("d"));
        for _ in 0..1000 {
            // A frame is seldom one change: whichever of them fills the journal.
            for _ in 0..7 {
                scene.update("d", |e| e.x += 1.0);
            }
            base = caught_up(&base, &scene).expect("only what is new has changed");
        }
        assert_eq!(caught_up(&base, &scene), None, "it is up to date");
        assert_eq!(plan(&scene, &base), Some(vec!["d".into()]));
        scene.update("b", |e| e.x += 1.0);
        assert_eq!(caught_up(&base, &scene), None);
        assert_eq!(plan(&scene, &base), None);
    }

    #[test]
    fn what_is_out_of_sight_when_it_is_brought_up_to_date_is_still_not_in_it() {
        let mut scene = board();
        let base = painted(&scene);
        scene.add(shape("d"));
        scene.remove("d", 0.0);
        let base = caught_up(&base, &scene).expect("only what is new has changed");
        scene.update("d", |e| e.is_deleted = false);
        assert_eq!(plan(&scene, &base), Some(vec!["d".into()]));
    }
}
