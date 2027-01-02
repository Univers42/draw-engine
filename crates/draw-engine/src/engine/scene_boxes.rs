//! Where each scene is on the screen, for what a host lays over one: the back of its card
//! and the button that turns it (`docs/reference/flip.md` of the web app).
//!
//! No oracle: Excalidraw has no scenes. The camera is the engine's, and so is what a frame
//! looks like at this instant: a host that worked either out would drift from the rectangle
//! painted under it, as an embed's page would ([`super::image::EmbedFrame`]).

use crate::camera::{Point, WorldBounds};
use crate::engine::{DrawEngine, PaintView};
use crate::export::{thumbnail_options, ExportFrame, ExportScope, ExportScopeKind};
use crate::render::bounds::intersects_viewport;
use crate::render::ink::PaintedFor;
use crate::scene::geometry::{
    element_outline_bounds, element_rotated_bounds, hit_test_element, segment_hits_clipped,
    segment_hits_measured,
};
use crate::scene::{frame_clip_bounds, frame_display_name, is_frame, scene_order, DrawElement};
use std::cell::OnceCell;
use std::collections::HashMap;

/// The part of a scene's box its words are written in. From the box's own corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct SceneSheet {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One scene, as it is painted now. Lengths and places in screen pixels.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneBox {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub film: Option<String>,
    /// Which scene of the film it is, from 1.
    pub step: usize,
    /// Where it lies in the stack: the higher of two is over the other.
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// How wide its name is painted, from the frame's left edge.
    pub name_width: f64,
    /// Whether any of it is on screen.
    pub visible: bool,
    /// The scene it lies in, when it lies in one.
    pub within: Option<String>,
    /// How round its corners are painted.
    pub radius: f64,
    /// All of it while it fits in the room the host's chrome leaves; larger than that, as
    /// much as the room holds, kept in it as long as the scene reaches there.
    pub sheet: SceneSheet,
    /// Whether the whole sheet is in that room.
    pub clear: bool,
}

/// The scene that is turned over under a point of the screen.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TurnedScene {
    pub id: String,
    /// The point is on the edge of its frame, where a press takes the scene
    /// ([`DrawEngine::press_scene`]), and not on the back of it.
    pub edge: bool,
}

/// The room from `from` to `to`, or all of a window `length` long when the chrome leaves none.
fn room_between(from: f64, to: f64, length: f64) -> (f64, f64) {
    if to > from {
        (from, to)
    } else {
        (0.0, length)
    }
}

/// Along one side: where the sheet of a box that begins at `at` and is `length` long goes,
/// from the box's own edge, and how long it is, with room from `from` to `to`.
fn sheet_along(at: f64, length: f64, from: f64, to: f64) -> (f64, f64) {
    let size = length.min(to - from);
    ((from - at).clamp(0.0, length - size), size)
}

/// Where the button beside a scene's name goes: the middle of it, on the board.
struct ButtonPlace<'a> {
    id: &'a str,
    layer: usize,
    at: Point,
    drawn: bool,
}

/// Whether all of `inner` is in `outer`.
fn holds(outer: WorldBounds, inner: WorldBounds) -> bool {
    outer.min_x <= inner.min_x
        && outer.min_y <= inner.min_y
        && outer.max_x >= inner.max_x
        && outer.max_y >= inner.max_y
}

/// Whether the two have any of their room in common.
fn overlaps(one: WorldBounds, other: WorldBounds) -> bool {
    one.min_x < other.max_x
        && one.max_x > other.min_x
        && one.min_y < other.max_y
        && one.max_y > other.min_y
}

impl DrawEngine {
    /// Every scene's box, in the order the film plays them.
    ///
    /// Each frame **as it is seen**: where a drag has it, and where a peer who is moving it
    /// has it now ([`Self::as_shown`]), neither of which is a change of the scene yet.
    ///
    /// Asked for on every step of a pan, of any board: one with no scene costs a look at
    /// what each element is, and nothing more.
    pub fn scene_boxes(&self) -> Vec<SceneBox> {
        let frames: Vec<(usize, &DrawElement)> = self
            .scene
            .iter_ordered()
            .enumerate()
            .filter(|(_, element)| !element.is_deleted && is_frame(element))
            .collect();
        if frames.is_empty() {
            return Vec::new();
        }
        let previews = self.previews();
        let view = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        let by_id: HashMap<&str, (usize, &DrawElement)> = frames
            .iter()
            .map(|&(layer, frame)| (frame.id.as_str(), (layer, frame)))
            .collect();
        let mut places = HashMap::new();
        scene_order(frames.iter().map(|&(_, frame)| frame))
            .into_iter()
            .filter_map(|id| by_id.get(id))
            .map(|&(layer, element)| {
                let step = places.entry(element.film.as_deref()).or_insert(0);
                *step += 1;
                let frame = Self::as_shown(element, &previews);
                let bounds = frame_clip_bounds(frame);
                let at = crate::world_to_screen(self.camera, bounds.min_x, bounds.min_y);
                let end = crate::world_to_screen(self.camera, bounds.max_x, bounds.max_y);
                let (width, height) = (end.x - at.x, end.y - at.y);
                let (_, _, name_width, _) = self.frame_name_box(frame);
                let side = (bounds.max_x - bounds.min_x).min(bounds.max_y - bounds.min_y);
                let (sheet, clear) = self.sheet_in_the_room(at.x, at.y, width, height);
                SceneBox {
                    id: frame.id.clone(),
                    name: frame_display_name(frame),
                    step: *step,
                    film: element.film.clone(),
                    layer,
                    x: at.x,
                    y: at.y,
                    width,
                    height,
                    name_width,
                    visible: intersects_viewport(frame, &view),
                    within: frame
                        .frame_id
                        .clone()
                        .filter(|id| by_id.contains_key(id.as_str())),
                    radius: crate::render::shape::corner_radius(side, frame) * self.camera.scale,
                    sheet,
                    clear,
                }
            })
            .collect()
    }

    /// The scenes in sight with something drawn where a button beside their name goes: a
    /// square `size` pixels wide, `gap` after the name.
    ///
    /// What a press there would be for: neither what is cut off at the edge of its own scene,
    /// nor what is locked, nor a sheet the whole scene is laid on.
    ///
    /// Every drawing is looked at, so not for every frame of a pan: which only the scene and
    /// the zoom change, and not where the camera is, but for what comes into sight.
    pub fn scenes_drawn_beside(&self, gap: f64, size: f64) -> Vec<String> {
        let view = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        let previews = self.previews();
        let half = size / 2.0 / self.camera.scale;
        let frames: HashMap<&str, WorldBounds> = self
            .scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element))
            .map(|frame| {
                let bounds = frame_clip_bounds(Self::as_shown(frame, &previews));
                (frame.id.as_str(), bounds)
            })
            .collect();
        let mut places: Vec<ButtonPlace> = self
            .scene
            .iter_ordered()
            .enumerate()
            .filter(|(_, element)| !element.is_deleted && is_frame(element))
            .filter(|(_, frame)| intersects_viewport(Self::as_shown(frame, &previews), &view))
            .map(|(layer, element)| {
                let (x, y, width, height) = self.frame_name_box(Self::as_shown(element, &previews));
                let left = x + width + gap;
                let middle = y + height - size / 2.0;
                ButtonPlace {
                    id: &element.id,
                    layer,
                    at: self.screen_to_world(left + size / 2.0, middle),
                    drawn: false,
                }
            })
            .collect();
        for (layer, element) in self.scene.iter_ordered().enumerate() {
            if element.is_deleted || element.locked == Some(true) || is_frame(element) {
                continue;
            }
            let shown = Self::as_shown(element, &previews);
            let owner = element.frame_id.as_deref();
            let clip = owner.and_then(|id| frames.get(id));
            // Each measured once, and only for a place that asks.
            let (bounds, turned) = (OnceCell::new(), OnceCell::new());
            for place in places.iter_mut().filter(|place| !place.drawn) {
                if owner == Some(place.id) {
                    continue;
                }
                let at = place.at;
                place.drawn = match clip {
                    Some(clip) => segment_hits_clipped(shown, at, at, half, clip),
                    None => {
                        let turned = turned.get_or_init(|| element_rotated_bounds(shown));
                        segment_hits_measured(shown, turned, at, at, half)
                    }
                } && !(layer < place.layer
                    && holds(
                        *bounds.get_or_init(|| element_outline_bounds(shown)),
                        frames[place.id],
                    ));
            }
        }
        places
            .into_iter()
            .filter(|place| place.drawn)
            .map(|place| place.id.to_owned())
            .collect()
    }

    /// Which of the scenes `turned` over a point of the screen is on, the one on top where two
    /// lie over each other: on its back, or on its edge, which answers **where the edge of its
    /// front does** — to the tool that takes things, as far out of the line and as far in as
    /// any outline ([`Self::collision_tolerance`]), and not when it is locked or somebody else
    /// has it. But never further in than a quarter of its shorter side: the middle of the
    /// smallest is its back.
    ///
    /// Out of the line only over the back of another: anywhere else what is there is the
    /// board's to find, as it is on the front.
    pub fn turned_scene_at(&self, turned: &[String], sx: f64, sy: f64) -> Option<TurnedScene> {
        let at = self.screen_to_world(sx, sy);
        let previews = self.previews();
        let reach = self.collision_tolerance();
        let mut beside: Option<&str> = None;
        for element in self.scene.iter_ordered().rev() {
            if element.is_deleted || !is_frame(element) || !turned.contains(&element.id) {
                continue;
            }
            let frame = Self::as_shown(element, &previews);
            let bounds = frame_clip_bounds(frame);
            let (wide, high) = (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
            let inside = at.x >= bounds.min_x
                && at.x <= bounds.max_x
                && at.y >= bounds.min_y
                && at.y <= bounds.max_y;
            let reach = if inside {
                reach.min(wide.min(high) / 4.0)
            } else {
                reach
            };
            let edge = self.tool == crate::engine::DrawTool::Select
                && !self.untouchable(element)
                && hit_test_element(frame, at.x, at.y, reach);
            if inside {
                return Some(TurnedScene {
                    id: beside.unwrap_or(&element.id).to_owned(),
                    edge: edge || beside.is_some(),
                });
            }
            if edge && beside.is_none() {
                beside = Some(&element.id);
            }
        }
        None
    }

    /// The press about to begin takes scene `frame` ([`Self::begin_pointer`]): it is on the
    /// edge of its card ([`Self::turned_scene_at`]), which covers what is drawn over that edge.
    pub fn press_scene(&mut self, frame: &str) {
        self.pressed_scene = Some(frame.to_owned());
    }

    /// A picture of what is drawn in scene `frame`, `longest` pixels on its longer side: what is
    /// its own, what is in a scene in it, and what lies over it and is in no scene. Not a scene
    /// that only lies over it, nor what that holds. `None` for what is not a scene.
    pub fn scene_picture(&self, frame: &str, longest: f64) -> Option<ExportScope<'_>> {
        let frame = self.live_frame(frame)?;
        let options = thumbnail_options(false);
        // The scene and every one in it, however deep. Each is added once, so frames that say
        // they are in each other end it.
        let mut scenes = std::collections::HashSet::from([frame.id.as_str()]);
        loop {
            let known = scenes.len();
            for inner in self.scene.iter_ordered().filter(|el| is_frame(el)) {
                if inner
                    .frame_id
                    .as_deref()
                    .is_some_and(|id| scenes.contains(id))
                {
                    scenes.insert(&inner.id);
                }
            }
            if scenes.len() == known {
                break;
            }
        }
        let area = frame_clip_bounds(frame);
        let elements = self
            .scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && !element.is_underlay() && !is_frame(element))
            .filter(|element| match element.frame_id.as_deref() {
                Some(owner) => scenes.contains(owner),
                None => overlaps(element_outline_bounds(element), area),
            })
            .collect();
        let mut target = ExportFrame::of_frame(frame, &options);
        target.frame_labels = false;
        target.frame_clip = true;
        target.scale = longest / target.width.max(target.height);
        target.scale.is_finite().then_some(ExportScope {
            frame: target,
            elements,
            kind: ExportScopeKind::Selection,
        })
    }

    /// What a picture of `scope` ([`Self::scene_picture`]) is painted from: framed as an
    /// export of it is, and **the board's picture, not a file's**. It is looked at on the
    /// board, beside what it is of, and is neither kept nor sent, so the lines in no colour
    /// are left out of it as they are there (`render/ink.rs` › `PaintedFor`).
    pub fn scene_picture_view<'a>(&'a self, scope: &ExportScope<'a>) -> PaintView<'a> {
        let mut view = self.export_view_of(&scope.frame, &scope.elements);
        view.painted_for = PaintedFor::Board;
        view
    }

    /// What a picture of `scope` ([`Self::scene_picture`]) is painted from, in one number: the
    /// same as long as the same is drawn there, whatever else on the board has changed. So a
    /// host paints again only the scene that is another, and none for a word written on one.
    pub fn scene_picture_stamp(&self, scope: &ExportScope) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut stamp = std::collections::hash_map::DefaultHasher::new();
        // A font that arrives changes what is painted and nothing in the scene.
        self.fonts_epoch().hash(&mut stamp);
        format!("{:?}", self.theme()).hash(&mut stamp);
        for side in [
            scope.frame.width,
            scope.frame.height,
            scope.frame.scale,
            scope.frame.camera().x,
            scope.frame.camera().y,
        ] {
            side.to_bits().hash(&mut stamp);
        }
        for element in &scope.elements {
            (&element.id, element.version, element.version_nonce).hash(&mut stamp);
        }
        stamp.finish()
    }

    /// Where the words of a box on the screen go, and whether they are all in the room the
    /// host's chrome leaves ([`Self::set_viewport_offsets`]).
    fn sheet_in_the_room(&self, x: f64, y: f64, width: f64, height: f64) -> (SceneSheet, bool) {
        // A pixel's edge is not off the screen.
        const NEAR: f64 = 0.5;
        let ui = self.viewport_offsets;
        let (left, right) = room_between(ui.left, self.width - ui.right, self.width);
        let (top, bottom) = room_between(ui.top, self.height - ui.bottom, self.height);
        let (in_x, wide) = sheet_along(x, width, left, right);
        let (in_y, high) = sheet_along(y, height, top, bottom);
        let clear = x + in_x >= left - NEAR
            && x + in_x + wide <= right + NEAR
            && y + in_y >= top - NEAR
            && y + in_y + high <= bottom + NEAR;
        let sheet = SceneSheet {
            x: in_x,
            y: in_y,
            width: wide,
            height: high,
        };
        (sheet, clear)
    }
}
