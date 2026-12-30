//! A tracing picture: a picture to draw over, and nothing else.
//!
//! She puts a picture under her pen, draws over it, and takes it away. It is an image
//! element like any other — its bytes, its decoding and its frame are the image's — with
//! one word on it, `underlay` ([`DrawElement::is_underlay`]), that says what it is for. So
//! it is **on the board and in nothing the board makes**:
//!
//! - it is never picked by accident: a click, a marquee, a lasso, Select All, the eraser,
//!   the bucket, an arrow's end, a joint's pin and the snap guides pass through it
//!   ([`DrawEngine::out_of_reach`]);
//! - it is never played: it has no cue, and no moment of a scene paints it;
//! - it is in no export: not in a PNG, an SVG, the SVG that draws itself, the clipboard's
//!   picture, the gallery's thumbnail or a film — nor in the scene embedded in one.
//!
//! What keeps it is the board itself: a save, a share, "Save to disk".
//!
//! **Its faintness is its own.** It is stored as the element's `opacity`, written here and
//! never through the style path, so the pen never takes it: a picture made faint with the
//! Opacity row used to leave the next strokes faint too (`actionProperties.tsx@1118751f:
//! 956-974`: a style given to a selection is the next element's).
//!
//! **No oracle**: Excalidraw has no tracing layer; its nearest thing is a locked image. A
//! fresh design, 2026-12-29. `locked` is written too, so an app from before the field
//! shows a faint, locked picture.

use serde::Serialize;

use crate::camera::{Point, WorldBounds};
use crate::engine::DrawEngine;
use crate::scene::script::SceneShape;
use crate::scene::{
    create_element, default_element_style, default_frame_name, element_bounds, frame_style,
    is_frame, is_image, is_transparent, DrawElement, DrawElementType, Geometry,
};

/// How strongly a tracing picture shows until she says otherwise, in percent.
pub const UNDERLAY_STRENGTH: f64 = 30.0;
/// The faintest it goes: fainter, it is one she cannot see and cannot find.
pub const UNDERLAY_STRENGTH_MIN: f64 = 10.0;
/// How much of a scene has to be on screen for it to be the one she is still drawing in
/// ([`DrawEngine::drawing_scene`]).
const STILL_IN_VIEW: f64 = 0.5;

/// One tracing picture, for its rows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracingPicture {
    pub id: String,
    /// How strongly it shows, in percent.
    pub strength: f64,
}

/// What the tracing rows show, wherever they are.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracingFacts {
    /// How many there are on the board.
    pub count: usize,
    /// Whether they are shown ([`DrawEngine::set_underlays_shown`]).
    pub shown: bool,
    /// Whether they are kept off the board all the same, for as long as it is presented or
    /// recorded ([`DrawEngine::set_underlays_hushed`]).
    pub hushed: bool,
    /// The scene the rows are about: the one frame selected, or the drawing scene
    /// ([`DrawEngine::drawing_scene`]).
    pub scene: Option<String>,
    /// That scene's tracing picture — or, with no scene, one that lies in none.
    pub picture: Option<TracingPicture>,
    /// The one being moved or resized ([`DrawEngine::adjust_underlay`]).
    pub adjusting: Option<String>,
}

/// Where a tracing picture was put.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnderlayPlaced {
    pub id: String,
    pub frame_id: String,
    /// Whether the scene was made for it: there was none on the board.
    pub made_scene: bool,
}

fn overlap(a: WorldBounds, b: WorldBounds) -> f64 {
    let width = a.max_x.min(b.max_x) - a.min_x.max(b.min_x);
    let height = a.max_y.min(b.max_y) - a.min_y.max(b.min_y);
    width.max(0.0) * height.max(0.0)
}

fn area(of: WorldBounds) -> f64 {
    (of.max_x - of.min_x) * (of.max_y - of.min_y)
}

fn holds(bounds: WorldBounds, at: Point) -> bool {
    (bounds.min_x..=bounds.max_x).contains(&at.x) && (bounds.min_y..=bounds.max_y).contains(&at.y)
}

fn middle(of: WorldBounds) -> Point {
    Point {
        x: (of.min_x + of.max_x) / 2.0,
        y: (of.min_y + of.max_y) / 2.0,
    }
}

/// `natural` fitted whole inside `frame` and centred in it — the video's own way of
/// showing a picture that is not its shape.
fn contained(frame: &DrawElement, natural: (f64, f64)) -> Geometry {
    let into = element_bounds(frame);
    let (width, height) = (into.max_x - into.min_x, into.max_y - into.min_y);
    let by = (width / natural.0).min(height / natural.1);
    let (w, h) = (natural.0 * by, natural.1 * by);
    Geometry {
        x: into.min_x + (width - w) / 2.0,
        y: into.min_y + (height - h) / 2.0,
        width: w,
        height: h,
    }
}

/// Whether `element` is the ground of `frame`: paint over the whole of it. A tracing
/// picture goes over that and under everything else — under it, it would not be seen.
///
/// ponytail: told by its box, with a hundredth of the frame's size to spare for a wobbly
/// outline. A ring round the scene with a hole in it counts as a ground too.
fn is_ground(element: &DrawElement, frame: WorldBounds) -> bool {
    let paints = is_image(element) || !is_transparent(&element.background_color);
    let own = element_bounds(element);
    let spare = (frame.max_x - frame.min_x).max(frame.max_y - frame.min_y) / 100.0;
    paints
        && own.min_x <= frame.min_x + spare
        && own.min_y <= frame.min_y + spare
        && own.max_x >= frame.max_x - spare
        && own.max_y >= frame.max_y - spare
}

impl DrawEngine {
    /// Whether `element` is a tracing picture nobody is adjusting: then nothing that picks,
    /// erases, fills, binds or snaps finds it.
    pub(crate) fn out_of_reach(&self, element: &DrawElement) -> bool {
        element.is_underlay() && !self.is_adjusting(&element.id)
    }

    /// Whether `id` is a tracing picture still: an undo or a peer can make the one in hand an
    /// ordinary picture again, or take it away.
    pub(super) fn is_live_underlay(&self, id: &str) -> bool {
        self.scene
            .get(id)
            .is_some_and(|el| el.is_underlay() && !el.is_deleted)
    }

    /// The tracing picture being moved or resized: it was asked for, is one still, and is
    /// still what is selected.
    pub(super) fn underlay_in_hand(&self) -> Option<&str> {
        self.adjusting_underlay
            .as_deref()
            .filter(|id| self.selected_ids.contains(*id) && self.is_live_underlay(id))
    }

    /// Whether the tracing picture `id` is the one in hand.
    pub(crate) fn is_adjusting(&self, id: &str) -> bool {
        self.underlay_in_hand() == Some(id)
    }

    /// `locked`, as the hand finds it: a tracing picture is stored locked for good, and is
    /// free exactly while it is being adjusted.
    pub(crate) fn locked_here(&self, element: &DrawElement) -> bool {
        if element.is_underlay() {
            return !self.is_adjusting(&element.id);
        }
        element.locked()
    }

    /// Whether a painted moment of the board has its tracing pictures in it: not while a
    /// scene is played or a film made, and not while she has them hidden.
    pub(crate) fn paints_underlays(&self) -> bool {
        self.underlays_shown && !self.underlays_hushed && !self.playing && self.film.is_none()
    }

    /// The topmost scene a point lies in.
    pub(crate) fn frame_under(&self, at: Point) -> Option<&DrawElement> {
        self.scene
            .iter_ordered()
            .rev()
            .find(|el| !el.is_deleted && is_frame(el) && holds(element_bounds(el), at))
    }

    /// **The drawing scene**: the scene her next mark is taken to belong to while nothing is
    /// selected. The one the last element she made landed in, while it is still what she is
    /// looking at; else the one that holds the middle of the view; else none.
    ///
    /// "Still what she is looking at" is half of it on screen, or half the screen on it.
    /// Without that, she would finish one scene, go to the next, choose a picture to trace
    /// — and it would land in the scene she had left.
    pub fn drawing_scene(&self) -> Option<&str> {
        let view = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        let last = self
            .last_made_in
            .as_deref()
            .and_then(|id| self.live_frame(id))
            .filter(|frame| {
                let own = element_bounds(frame);
                let seen = overlap(own, view);
                seen > 0.0
                    && (seen >= STILL_IN_VIEW * area(own) || seen >= STILL_IN_VIEW * area(view))
            });
        last.or_else(|| self.frame_under(middle(view)))
            .map(|frame| frame.id.as_str())
    }

    /// Notes which scene what this commit made landed in: called once membership is settled.
    /// A frame is no mark of hers, and a tracing picture is not one either.
    pub(super) fn note_where_made(&mut self) {
        let landed = self.scene.pending_ids().into_iter().find_map(|id| {
            let made = self.scene.get(&id).filter(|el| {
                self.scene.created_since_commit(&id)
                    && !el.is_deleted
                    && !is_frame(el)
                    && !el.is_underlay()
            })?;
            Some((id, made.frame_id.clone()))
        });
        if let Some((id, frame)) = landed {
            self.last_made_loose = frame.is_none().then(|| {
                let before = self.last_made_loose.take().and_then(|(_, scene)| scene);
                let scene = self.last_made_in.take().or(before);
                (
                    id,
                    scene.or_else(|| self.drawing_scene().map(str::to_owned)),
                )
            });
            self.last_made_in = frame;
        }
    }

    /// The live tracing pictures of `frame`, bottom first; with `None`, those in no scene.
    fn underlays_of(&self, frame: Option<&str>) -> Vec<&DrawElement> {
        self.scene
            .iter_ordered()
            .filter(|el| el.is_underlay() && !el.is_deleted)
            .filter(|el| {
                el.frame_id
                    .as_deref()
                    .filter(|id| self.live_frame(id).is_some())
                    == frame
            })
            .collect()
    }

    /// What the tracing rows show. See [`TracingFacts`].
    pub fn tracing_facts(&self) -> TracingFacts {
        let selected = match self.panel_selection().as_slice() {
            [only] if is_frame(only) => Some(only.id.clone()),
            _ => None,
        };
        let scene = selected.or_else(|| self.drawing_scene().map(str::to_owned));
        let adjusting = self.underlay_in_hand().map(str::to_owned);
        // The one in hand speaks first: its rows are the ones on screen.
        let shown = adjusting
            .as_deref()
            .and_then(|id| self.scene.get(id))
            .or_else(|| self.underlays_of(scene.as_deref()).last().copied());
        TracingFacts {
            count: self
                .scene
                .iter_ordered()
                .filter(|el| el.is_underlay() && !el.is_deleted)
                .count(),
            shown: self.underlays_shown,
            hushed: self.underlays_hushed,
            picture: shown.map(|el| TracingPicture {
                id: el.id.clone(),
                strength: el.opacity,
            }),
            scene,
            adjusting,
        }
    }

    /// Puts a picture under the pen, in the scene `frame` — or, with none given, in the
    /// drawing scene ([`Self::drawing_scene`]), and on a board with no scene at all in one
    /// made for it, of the video's shape and never the picture's. **One step of undo.**
    ///
    /// Whole inside the scene and centred, over its ground and under everything drawn in it.
    /// It takes the place of the scene's own tracing picture when it has one: choosing again
    /// is choosing another. One that somebody else holds is theirs, and stays under it.
    /// Nothing is selected: what comes next is drawing.
    ///
    /// `None` for a picture that could not be measured.
    pub fn insert_underlay(
        &mut self,
        data_url: &str,
        natural_width: f64,
        natural_height: f64,
        frame: Option<&str>,
    ) -> Option<UnderlayPlaced> {
        let measured = |side: f64| side.is_finite() && side > 0.0;
        if !measured(natural_width) || !measured(natural_height) || self.playing {
            return None;
        }
        self.end_adjusting();
        let into = frame
            .filter(|id| self.live_frame(id).is_some())
            .or_else(|| self.drawing_scene())
            .map(str::to_owned)
            .or_else(|| self.first_scene());
        let (frame_id, made_scene) = match into {
            Some(id) => (id, false),
            None => (self.make_scene_in_view(), true),
        };
        let frame = self.live_frame(&frame_id)?.clone();

        let mut picture = create_element(
            DrawElementType::Image,
            contained(&frame, (natural_width, natural_height)),
            default_element_style(),
            self.now_ms,
        );
        picture.data_url = Some(data_url.into());
        picture.roughness = 0.0;
        picture.background_color = "transparent".into();
        picture.roundness = None;
        picture.frame_id = Some(frame_id.clone());
        picture.underlay = Some(true);
        picture.locked = Some(true);
        picture.opacity = UNDERLAY_STRENGTH;
        let id = picture.id.clone();

        let before: Vec<String> = self
            .underlays_of(Some(&frame_id))
            .iter()
            .filter(|el| !self.is_held(&el.id))
            .map(|el| el.id.clone())
            .collect();
        for old in before {
            self.scene.remove(&old, self.now_ms);
        }
        self.scene.add(picture);
        self.lay_underlay(&id, &frame);
        self.underlays_shown = true;
        self.clear_selection();
        self.push_history_keeping_frames(std::slice::from_ref(&id));
        // It is where she is about to draw, before there is a stroke to say so.
        self.last_made_in = Some(frame_id.clone());
        self.last_made_loose = None;
        self.request_draw();
        Some(UnderlayPlaced {
            id,
            frame_id,
            made_scene,
        })
    }

    /// The first scene there is, when she is looking at none: a board with scenes on it is
    /// never given another for a picture.
    fn first_scene(&self) -> Option<String> {
        crate::scene::playback::scene_order(self.scene.iter_ordered())
            .first()
            .map(|id| (*id).to_owned())
    }

    /// A scene in the middle of the view, of the shape the app's scenes are made in.
    fn make_scene_in_view(&mut self) -> String {
        let (width, height) = SceneShape::Landscape.size();
        let at = middle(crate::camera::visible_world_rect(
            self.camera,
            self.width,
            self.height,
        ));
        let mut frame = create_element(
            DrawElementType::Frame,
            Geometry {
                x: at.x - width / 2.0,
                y: at.y - height / 2.0,
                width,
                height,
            },
            frame_style(),
            self.now_ms,
        );
        frame.name = Some(default_frame_name(self.scene.iter_ordered()));
        self.join_film(&mut frame);
        let id = frame.id.clone();
        self.scene.add(frame);
        id
    }

    /// Lays the tracing picture `id` under everything drawn in `frame`, and over its
    /// ground ([`is_ground`]).
    fn lay_underlay(&mut self, id: &str, frame: &DrawElement) {
        let bounds = element_bounds(frame);
        let under = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && el.id != id)
            .find(|el| {
                el.id == frame.id
                    || (el.frame_id.as_deref() == Some(&frame.id)
                        && !el.is_underlay()
                        && !is_ground(el, bounds))
            })
            .map(|el| el.id.clone());
        if let Some(under) = under {
            self.scene.place_below(&[id.to_owned()], &under);
        }
    }

    /// Makes the picture `id`, already on the board, a tracing picture of the scene it lies
    /// in — or an ordinary picture again. **One step**; whether anything changed. How a
    /// picture she pasted or dropped, and one made faint and locked by hand, become one.
    ///
    /// It stays where it is and as large as it is. What held on to it lets go: its group,
    /// and the arrows bound to it, which would otherwise point at something in no export.
    pub fn set_underlay(&mut self, id: &str, on: bool) -> bool {
        let Some(mut picture) = self
            .scene
            .get(id)
            .filter(|el| is_image(el) && !el.is_deleted && !self.held.contains_key(&el.id))
            .cloned()
        else {
            return false;
        };
        if picture.is_underlay() == on || self.playing {
            return false;
        }
        self.end_adjusting();
        if !on {
            picture.underlay = None;
            picture.locked = None;
            picture.opacity = 100.0;
            self.scene.put(picture);
            self.set_selection(vec![id.to_owned()]);
            self.push_history();
            self.request_draw();
            return true;
        }
        let frame = picture
            .frame_id
            .as_deref()
            .and_then(|frame| self.live_frame(frame))
            .or_else(|| self.frame_under(middle(element_bounds(&picture))))
            .cloned();
        picture.underlay = Some(true);
        picture.locked = Some(true);
        picture.opacity = UNDERLAY_STRENGTH;
        picture.group_ids = Vec::new();
        picture.frame_id = frame.as_ref().map(|frame| frame.id.clone());
        self.scene.put(picture);
        crate::scene::binding::release_bindings_to_removed(
            &mut self.scene,
            &std::collections::HashSet::from([id.to_owned()]),
        );
        if let Some(frame) = &frame {
            self.lay_underlay(id, frame);
        }
        self.underlays_shown = true;
        self.clear_selection();
        self.push_history();
        self.last_made_in = frame.map(|frame| frame.id);
        self.last_made_loose = None;
        self.request_draw();
        true
    }

    /// Shows the tracing picture `id` at `percent` without committing it: the slider in
    /// motion. [`Self::set_underlay_strength`] on release makes the whole drag one step.
    pub fn preview_underlay_strength(&mut self, id: &str, percent: f64) {
        if self.write_strength(id, percent) {
            self.touch_style();
            self.request_draw();
        }
    }

    /// Sets how strongly the tracing picture `id` shows, in percent, held to
    /// [`UNDERLAY_STRENGTH_MIN`]..100. One step.
    ///
    /// **Not the style path**: the next element's style is not touched, whatever this is.
    pub fn set_underlay_strength(&mut self, id: &str, percent: f64) {
        self.write_strength(id, percent);
        self.push_history();
        self.request_draw();
    }

    fn write_strength(&mut self, id: &str, percent: f64) -> bool {
        if !percent.is_finite() {
            return false;
        }
        let strength = percent.round().clamp(UNDERLAY_STRENGTH_MIN, 100.0);
        let Some(mut picture) = self
            .scene
            .get(id)
            .filter(|el| el.is_underlay() && !el.is_deleted && !self.held.contains_key(&el.id))
            .cloned()
        else {
            return false;
        };
        if (picture.opacity - strength).abs() < f64::EPSILON {
            return false;
        }
        picture.opacity = strength;
        self.style_preview.entry(id.to_owned()).or_insert(None);
        self.scene.put(picture);
        true
    }

    /// Takes tracing pictures away: those of the scene `frame`, or every one on the board
    /// with `None`. **One step**; how many went.
    pub fn remove_underlays(&mut self, frame: Option<&str>) -> usize {
        let doomed: Vec<String> = match frame {
            Some(frame) => self.underlays_of(Some(frame)),
            None => self
                .scene
                .iter_ordered()
                .filter(|el| el.is_underlay() && !el.is_deleted)
                .collect(),
        }
        .into_iter()
        .filter(|el| !self.held.contains_key(&el.id))
        .map(|el| el.id.clone())
        .collect();
        self.remove_underlays_by_id(&doomed)
    }

    /// Takes one tracing picture away, by id. One step; whether it went.
    pub fn remove_underlay(&mut self, id: &str) -> bool {
        let is_one = self.scene.get(id).is_some_and(|el| {
            el.is_underlay() && !el.is_deleted && !self.held.contains_key(&el.id)
        });
        is_one && self.remove_underlays_by_id(&[id.to_owned()]) == 1
    }

    fn remove_underlays_by_id(&mut self, doomed: &[String]) -> usize {
        if doomed.is_empty() {
            return 0;
        }
        self.end_adjusting();
        for id in doomed {
            self.scene.remove(id, self.now_ms);
        }
        self.push_history();
        self.request_draw();
        doomed.len()
    }

    /// Takes the tracing picture `id` in hand, to be moved and resized by the ordinary
    /// handles, until something else is selected or nothing is. What is stored stays
    /// locked: only this hand, for this while, finds it free ([`Self::locked_here`]).
    /// Whether it was taken.
    pub fn adjust_underlay(&mut self, id: &str) -> bool {
        let free = self.scene.get(id).is_some_and(|el| {
            el.is_underlay() && !el.is_deleted && !self.held.contains_key(&el.id)
        });
        if !free || self.playing || self.underlays_hushed {
            return false;
        }
        self.underlays_shown = true;
        self.set_tool(crate::interaction::DrawTool::Select);
        self.adjusting_underlay = Some(id.to_owned());
        self.set_selection(vec![id.to_owned()]);
        true
    }

    /// Lets go of the tracing picture in hand, if one is.
    pub fn end_adjusting(&mut self) {
        if let Some(id) = self.adjusting_underlay.take() {
            if self.selected_ids.contains(&id) {
                self.set_selection(Vec::new());
            }
        }
    }

    /// The topmost tracing picture a screen point lies on that she can do something to: what
    /// the canvas menu's rows are about. Not a hit — nothing is selected by it, and what is
    /// drawn over it is what a press finds.
    pub fn underlay_at(&self, sx: f64, sy: f64) -> Option<&str> {
        if !self.paints_underlays() {
            return None;
        }
        let at = self.screen_to_world(sx, sy);
        self.scene
            .iter_ordered()
            .rev()
            .filter(|el| el.is_underlay() && !el.is_deleted && !self.is_held(&el.id))
            .find(|el| crate::hit_test_element(el, at.x, at.y, 0.0))
            .map(|el| el.id.as_str())
    }

    /// Shows the tracing pictures, or hides them to look at the drawing alone. A way of
    /// looking, like the onion skin: nothing in the scene changes, and nobody else's screen.
    pub fn set_underlays_shown(&mut self, shown: bool) {
        if self.underlays_shown == shown {
            return;
        }
        if !shown {
            self.end_adjusting();
        }
        self.underlays_shown = shown;
        self.touch_style();
        self.request_draw();
    }

    pub fn underlays_shown(&self) -> bool {
        self.underlays_shown
    }

    /// Keeps the tracing pictures off the board while it is somebody else's to look at: the
    /// page is presenting it, or recording it. Beside her own Show or Hide and not over it,
    /// so that is what comes back when this is let go. The page says so, because the engine
    /// has no presentation of its own to know of (`present_path.rs` is the path alone).
    pub fn set_underlays_hushed(&mut self, hushed: bool) {
        if self.underlays_hushed == hushed {
            return;
        }
        if hushed {
            self.end_adjusting();
        }
        self.underlays_hushed = hushed;
        self.touch_style();
        self.request_draw();
    }
}
