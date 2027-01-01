use serde::{Deserialize, Serialize};

use crate::math::clamp;

/// The oracle's zoom range, 10% to 3000% (`MIN_ZOOM`, `MAX_ZOOM`,
/// `packages/common/src/constants.ts@1118751f:359-360`). Inside it this engine is held to
/// Excalidraw, constant for constant. It is no longer where the camera stops: see
/// [`MIN_ZOOM`] and [`depth_unit`].
pub const ORACLE_MIN_ZOOM: f64 = 0.1;
pub const ORACLE_MAX_ZOOM: f64 = 30.0;

/// How far out and in the camera goes: ten decades each way of 100%.
///
/// **Beyond the oracle, by the owner's decision (2026-12-28):** the depth is meant to be
/// without end, as a zooming presentation's is. These two are where the arithmetic ends
/// rather than where the design does. A position on screen is `world * scale + offset` in
/// `f64`, which holds about 15.9 digits: at `1e10`, something a thousand units from the
/// origin is still placed to a ten-thousandth of a pixel, and at `1e-10` the screen is
/// `1e13` units across with a unit to spare. Past that, a pan no longer lands on the
/// pixel it was asked for. [`precise_zoom`] is the same limit away from the origin.
pub const MIN_ZOOM: f64 = 1e-10;
pub const MAX_ZOOM: f64 = 1e10;

/// The length, in world units at `scale`, that stands for one world unit at the nearest
/// zoom the oracle has.
///
/// **The one rule for everything past the oracle's range: the board behaves on screen as
/// it does at the oracle's limit.** Excalidraw states a good many of its thresholds in
/// world units — a draft under 2 across is a slip, an arrow reaches a shape 15 away, an
/// arrow key moves by 1 — and each of those is a number of *pixels* at any zoom the oracle
/// reaches: at most what it is at 3000%, at least what it is at 10%. Kept as world units
/// past those, a slip at 300,000% would be 6,000 pixels and nothing could be drawn; at
/// 0.001% an arrow key would move a ten-thousandth of a pixel. So each is multiplied by
/// this, which is exactly 1 anywhere the oracle goes — nothing inside its range changes —
/// and outside it holds the threshold at the pixels it had at the limit.
/// `tests/ci_depth.rs` is the rule as a test: one session, run at the limit and far past
/// it, makes one drawing.
pub fn depth_unit(scale: f64) -> f64 {
    clamp(scale, ORACLE_MIN_ZOOM, ORACLE_MAX_ZOOM) / scale
}

/// [`depth_unit`] as the power of ten a **grid** is taken at: what its cells are
/// multiplied by so that there is still a grid to see and to snap to past the oracle's
/// range.
///
/// A power of ten and not the unit itself, because a grid has to stay one grid: cells
/// that shrank with every notch of the wheel would leave everything snapped a notch ago
/// off the lines. In decades each finer grid divides the one before it in ten, so what was
/// put on a line stays on a line however far in the camera goes. Zoomed in, the cell is
/// between a tenth and the whole of what it is at 3000%; zoomed out, between what it is at
/// 10% and ten times that. Exactly 1 anywhere the oracle goes.
pub fn grid_decade(scale: f64) -> f64 {
    let unit = depth_unit(scale);
    // A hair's allowance: `30 / 300_000` is not the float `1e-4`, and a grid that
    // changed decade either side of a round zoom would flicker there.
    const HAIR: f64 = 1e-9;
    if unit < 1.0 {
        10f64.powf((unit.log10() + HAIR).floor())
    } else if unit > 1.0 {
        10f64.powf((unit.log10() - HAIR).ceil())
    } else {
        1.0
    }
}

/// The closest zoom at which the world point `(wx, wy)` is still placed on screen to
/// well under a pixel: where `f64` runs out *there*, which is sooner the further the
/// point is from the origin.
///
/// `world * scale` is exact to one part in 2^53. Held to 2^43 it leaves a thousandth of a
/// pixel, so a wheel notch anchored on a point always puts that point back under the
/// cursor. Never under the oracle's own limit: a board that Excalidraw can show is shown.
pub fn precise_zoom(wx: f64, wy: f64) -> f64 {
    const EXACT: f64 = 8_796_093_022_208.0; // 2^43
    let far = wx.abs().max(wy.abs());
    if far > 0.0 && far.is_finite() {
        (EXACT / far).clamp(ORACLE_MAX_ZOOM, MAX_ZOOM)
    } else {
        MAX_ZOOM
    }
}

/// One zoom step, as a *proportion* of the current scale: a notch is 10% more picture.
///
/// The proportion is the point. Excalidraw's `ZOOM_STEP` is a flat tenth of the *scale*,
/// which is a different thing to look at depending on where you already are — at 10% it
/// doubles the picture, at 1000% it is a hundredth of it. Their `log10` amplification
/// papers over the top half of that range and leaves the bottom half alone, so zooming
/// out stepped in leaps: 10% to 20% to 30% is 2.0x then 1.5x, in the range you are in
/// precisely when you are looking for something.
///
/// Applied geometrically here instead, which is the same thing `zoom_in`/`zoom_out`
/// already do for the toolbar buttons (x1.2), so the wheel is no longer the one control
/// that steps by a different rule than the rest of the app.
pub const ZOOM_STEP: f64 = 0.1;

/// The scroll distance, in pixels, worth one whole notch of zoom.
///
/// A Chrome mouse notch, which is the one device everything else is calibrated against.
/// `host/wheel.ts` converts lines and pages to pixels before any of this, so a Firefox
/// notch (3 lines) arrives here as 120 and a Windows mouse sends 120 directly.
const PIXELS_PER_NOTCH: f64 = 100.0;

/// The most zoom one event may spend, however far it claims to have scrolled.
///
/// This and `PIXELS_PER_NOTCH` used to be the same constant (`ZOOM_STEP * 100` = 10),
/// which quietly meant "any event of 10px or more is a whole notch". That is correct for
/// a plain mouse, which reports a notch as one event of 100 — and catastrophic for a
/// high-resolution or smooth-scroll wheel, which reports the same physical notch as a
/// dozen-odd events of 8 to 20. Each one became a full notch, so one notch of scroll was
/// fourteen notches of zoom: 1.1^14 = 3.8x per flick, at every zoom level.
///
/// They are separate now because they are answers to different questions. How much zoom
/// a delta is worth is a matter of *distance*, so it divides by `PIXELS_PER_NOTCH` and a
/// device that sends ten small events reaches the same place as one that sends a big one.
/// The clamp is a matter of *safety* — a trackpad fling coalesces into whatever delta it
/// likes and must not throw the board off screen in a single tick — so it bounds the
/// notches, not the delta that defines one.
const MAX_NOTCHES_PER_EVENT: f64 = 1.0;

/// `Math.sign`, which is 0 at 0 — unlike `f64::signum`, which is 1.0.
///
/// Not a nicety: the notch count below is multiplied by the sign, so borrowing `signum`'s
/// answer at zero would spend a whole notch of zoom on a purely horizontal wheel — a tilt
/// wheel, or a sideways two-finger scroll with ctrl still held from the last pinch.
fn js_sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Excalidraw's `getNormalizedZoom`: six decimal places, then the limits.
///
/// The rounding keeps a long run of wheel ticks from leaving the scale a hair off every
/// round number — visible as a toolbar reading 99% when the board is plainly at rest.
/// `+ f64::EPSILON` before rounding is theirs too; it is what makes 1.0000004999 land on
/// 1 rather than on the float below it.
///
/// Under 10%, the smallest zoom the oracle has, the places grow with the depth: eight
/// from 1% to 10%, nine in the decade below, and so on — seven figures of the scale,
/// whatever its decade. Six fixed places there would round a notch away: at 0.0005% one
/// notch moves the scale by less than a millionth, and the wheel would stop for no reason
/// a person could see. At 10% and over it is the oracle's rounding, digit for digit.
pub fn normalize_zoom(zoom: f64) -> f64 {
    const PLACES: f64 = 1e6;
    if zoom.is_nan() {
        return MIN_ZOOM;
    }
    let zoom = clamp(zoom, MIN_ZOOM, MAX_ZOOM);
    let places = if zoom < ORACLE_MIN_ZOOM {
        // Eight places from 1% to 10%, and one more for each decade under that: the
        // rounding is an absolute correction, so against a zoom ten times smaller it is
        // ten times coarser. At 1% six places bent a wheel notch from 1.1 to 1.10002,
        // and a notch back no longer undid a notch (`tests/ci_zoom_wheel.rs`).
        PLACES * 10f64.powf(1.0 - (zoom / ORACLE_MIN_ZOOM).log10().floor())
    } else {
        PLACES
    };
    // The oracle's nudge is a fixed sliver, which under 10% is no longer one: against a
    // zoom of 1e-10 it is two parts in a million, and showed in the seventh figure.
    let sliver = if zoom < ORACLE_MIN_ZOOM {
        zoom * f64::EPSILON
    } else {
        f64::EPSILON
    };
    clamp(
        ((zoom + sliver) * places).round() / places,
        MIN_ZOOM,
        MAX_ZOOM,
    )
}

/// The scale one wheel event moves to, given the scale it starts from.
///
/// Two deliberate divergences from Excalidraw's `App.wheel.ts::zoomBy`, both pinned in
/// `tests/ci_zoom_wheel.rs`: the step is geometric rather than linear, and the bound is on
/// the notches an event may spend rather than on the delta that defines a notch.
/// Positive `delta_y` zooms out, matching the event.
///
/// Pure, and takes the scale rather than reading the camera, because wheel events arrive
/// faster than frames: each one has to be applied to the scale the one before it produced
/// or a burst of ticks all start from the same scale and collapse into a single step.
pub fn wheel_zoom_scale(scale: f64, delta_y: f64) -> f64 {
    // How much of a notch this event is worth, signed. Proportional to the distance
    // scrolled, so ten events of 10px are worth exactly what one event of 100px is —
    // the device's reporting granularity must not change how far the zoom travels.
    // Negative `delta_y` zooms in, hence the flip.
    //
    // The sign comes from `js_sign` rather than `f64::signum`, which answers 1.0 at zero
    // where `Math.sign` answers 0 — a purely horizontal wheel would otherwise be worth a
    // whole notch of zoom while you are plainly scrolling sideways.
    let notches = -js_sign(delta_y) * (delta_y.abs() / PIXELS_PER_NOTCH).min(MAX_NOTCHES_PER_EVENT);

    // Geometric, so the step is the same share of the picture at every zoom, and the
    // step out is the exact inverse of the step in — one notch back undoes one notch.
    // No amplification term: a proportional step needs no correction for where it is,
    // which is the whole reason `log10(max(1, zoom))` existed.
    normalize_zoom(scale * (1.0 + ZOOM_STEP).powf(notches))
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

impl Default for Camera {
    fn default() -> Self {
        IDENTITY
    }
}

pub const IDENTITY: Camera = Camera {
    x: 0.0,
    y: 0.0,
    scale: 1.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl WorldBounds {
    pub fn width(self) -> f64 {
        self.max_x - self.min_x
    }

    pub fn height(self) -> f64 {
        self.max_y - self.min_y
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn world_to_screen(camera: Camera, wx: f64, wy: f64) -> Point {
    Point {
        x: wx * camera.scale + camera.x,
        y: wy * camera.scale + camera.y,
    }
}

pub fn screen_to_world(camera: Camera, sx: f64, sy: f64) -> Point {
    Point {
        x: (sx - camera.x) / camera.scale,
        y: (sy - camera.y) / camera.scale,
    }
}

pub fn zoom_at(camera: Camera, sx: f64, sy: f64, factor: f64) -> Camera {
    zoom_to(camera, sx, sy, camera.scale * factor)
}

/// The camera at `next_scale` with the world point under `(sx, sy)` left where it is.
///
/// Stops at the limits, and — zooming in — where the point it is anchored on can no longer
/// be placed exactly ([`precise_zoom`]). A camera already past that is not pulled back:
/// it only goes no deeper.
pub fn zoom_to(camera: Camera, sx: f64, sy: f64, next_scale: f64) -> Camera {
    let anchor = screen_to_world(camera, sx, sy);
    let deepest = precise_zoom(anchor.x, anchor.y).max(camera.scale.min(MAX_ZOOM));
    let scale = clamp(next_scale, MIN_ZOOM, deepest);
    let ratio = scale / camera.scale;
    Camera {
        scale,
        x: sx - (sx - camera.x) * ratio,
        y: sy - (sy - camera.y) * ratio,
    }
}

pub fn pan_by(camera: Camera, dx_screen: f64, dy_screen: f64) -> Camera {
    Camera {
        x: camera.x + dx_screen,
        y: camera.y + dy_screen,
        scale: camera.scale,
    }
}

/// The camera that holds `bounds` in a `width` x `height` canvas, `padding` clear all round.
///
/// A box with no extent one way is fitted by the other; one with none at all — a single
/// point — is centred at 100%.
pub fn fit_bounds(bounds: WorldBounds, width: f64, height: f64, padding: f64) -> Camera {
    let (world_w, world_h) = match (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y) {
        (w, h) if w > 0.0 && h > 0.0 => (w, h),
        (w, _) if w > 0.0 => (w, f64::MIN_POSITIVE),
        (_, h) if h > 0.0 => (f64::MIN_POSITIVE, h),
        _ => (width - padding * 2.0, height - padding * 2.0),
    };
    let scale = clamp(
        ((width - padding * 2.0) / world_w).min((height - padding * 2.0) / world_h),
        MIN_ZOOM,
        MAX_ZOOM,
    );
    let center_x = (bounds.min_x + bounds.max_x) / 2.0;
    let center_y = (bounds.min_y + bounds.max_y) / 2.0;
    Camera {
        scale,
        x: width / 2.0 - center_x * scale,
        y: height / 2.0 - center_y * scale,
    }
}

pub fn visible_world_rect(camera: Camera, width: f64, height: f64) -> WorldBounds {
    let top_left = screen_to_world(camera, 0.0, 0.0);
    let bottom_right = screen_to_world(camera, width, height);
    WorldBounds {
        min_x: top_left.x,
        min_y: top_left.y,
        max_x: bottom_right.x,
        max_y: bottom_right.y,
    }
}

/// Screen space, in CSS pixels, kept clear on each side of the canvas — Excalidraw's
/// `Offsets`: what its own UI covers there, and a margin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offsets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// How [`zoom_to_fit_bounds`] picks the zoom: Excalidraw's `SetViewportOptions["fit"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportFit {
    /// Zoomed out to hold what is too big, and in, up to 100%, on what is small.
    ScaleDown,
    /// Whatever zoom fills the room, however far in.
    Contain,
}

/// The camera that centres `bounds` in the room `offsets` leave on a `width` x `height`
/// canvas, at the zoom `fit` picks there. Excalidraw's `zoomToFitBounds`, then
/// `centerScrollOn` (`packages/excalidraw/viewport.ts@1118751f:262-368`, `:397-424`), in
/// its own order of operations; its `scrollX` is `x / scale` here. Empty bounds divide by
/// zero as the oracle's do: `ScaleDown` lands on 100%, `Contain` on the zoom limit.
pub fn zoom_to_fit_bounds(
    bounds: WorldBounds,
    width: f64,
    height: f64,
    offsets: Offsets,
    fit: ViewportFit,
) -> Camera {
    zoom_to_fit_bounds_at(bounds, width, height, offsets, fit, 1.0)
}

/// [`zoom_to_fit_bounds`] for what was made at depth: `natural` is the zoom at which the
/// content is at its own 100% — 1 for anything the oracle could have made, `1 / size_scale`
/// for what was drawn far in or out ([`depth_unit`]).
///
/// The oracle's two fixed zooms are measured from it. `ScaleDown` comes "in, up to 100%"
/// on something small, and 100% of a detail drawn at 100,000% is 100,000% — stopped at
/// the board's 100% it would be fitted to a speck. And the zoom empty bounds land on with
/// `Contain`, the oracle's limit, is that limit seen from the content's own scale rather
/// than the edge of the arithmetic.
pub fn zoom_to_fit_bounds_at(
    bounds: WorldBounds,
    width: f64,
    height: f64,
    offsets: Offsets,
    fit: ViewportFit,
    natural: f64,
) -> Camera {
    let room_w = width - offsets.left - offsets.right;
    let room_h = height - offsets.top - offsets.bottom;
    let fills =
        (room_w / (bounds.max_x - bounds.min_x)).min(room_h / (bounds.max_y - bounds.min_y));
    let zoom = normalize_zoom(match fit {
        ViewportFit::ScaleDown => fills.min(natural),
        ViewportFit::Contain if fills.is_finite() => fills,
        ViewportFit::Contain => ORACLE_MAX_ZOOM * natural,
    });
    camera_centred_on(bounds, width, height, offsets, zoom)
}

/// The camera at `zoom` that has the middle of `bounds` in the middle of the room `offsets`
/// leave: the oracle's `centerScrollOn` (`viewport.ts@1118751f:397-424`).
pub fn camera_centred_on(
    bounds: WorldBounds,
    width: f64,
    height: f64,
    offsets: Offsets,
    zoom: f64,
) -> Camera {
    let center_x = (bounds.min_x + bounds.max_x) / 2.0;
    let center_y = (bounds.min_y + bounds.max_y) / 2.0;
    let scroll_x = (width - offsets.right) / 2.0 / zoom - center_x + offsets.left / 2.0 / zoom;
    let scroll_y = (height - offsets.bottom) / 2.0 / zoom - center_y + offsets.top / 2.0 / zoom;
    Camera {
        x: scroll_x * zoom,
        y: scroll_y * zoom,
        scale: zoom,
    }
}

/// Where a camera move is `factor` of the way (already eased) from `from` to `to`.
/// Excalidraw's `interpolateViewport` (`components/App.viewport.ts@1118751f:262-301`): the
/// zoom moves geometrically, and the pan by the share of the zoom change made so far, so
/// every point on the board travels a straight line on screen; a pure pan moves by
/// `factor`. Lands exactly on `to` at 1.
pub fn interpolate_camera(from: Camera, to: Camera, factor: f64) -> Camera {
    if factor >= 1.0 {
        return to;
    }
    let scale = from.scale * (to.scale / from.scale).powf(factor);
    let m = if to.scale == from.scale {
        factor
    } else {
        (scale - from.scale) / (to.scale - from.scale)
    };
    Camera {
        x: (1.0 - m) * from.x + m * to.x,
        y: (1.0 - m) * from.y + m * to.y,
        scale,
    }
}
