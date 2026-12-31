//! Which scenes of a film are worked out for a picture, and the answer kept for it.
//!
//! Everything a show moves is in a scene (`scene/rig.rs` › `Cast::of`), and what it moves is
//! cut at that scene's own frame (`frame.rs` › `frame_cutting`, asked of what has moved). So
//! nothing of a scene whose frame is out of the window is seen, wherever an act has taken it,
//! and there is nothing to work out for it: a film's thirtieth scene costs what its first
//! did. What **is** worked out:
//!
//! - the scene being played;
//! - every scene told whose frame meets the part of the world being painted;
//! - every scene one of those is **pinned** to, to the end of the chain: what carries a thing
//!   on screen may be off it. Whole scenes, so a group and a unit are never cut in two.
//!
//! Two more, so that this is the picture it was with every scene told worked out:
//!
//! - a scene with something **loose** on screen. A thing wholly outside its own frame is cut
//!   by it only while the show moves it; left out, it would be painted there at rest;
//! - a scene somebody at the board has a thing of in hand, and **every** scene while a frame
//!   is in hand or anything is changing frames: which frame cuts a thing is not then what
//!   the scene says.
//!
//! Each is worked out as it always was, among fewer: a matrix is the same to the last bit.
//!
//! **Asked once a picture.** `set_playback_at` asks to tell a new picture from the last, the
//! live set to tell what to paint afresh, and the frame to paint it. The answer is kept by
//! all it is worked out from: the scene's revision, the moment — the clocks, who has arrived
//! and what is coming in, all of them written by `set_playback_at` and by nothing else — and
//! the scenes asked for, which is all the window and the camera have to do with it.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::camera::WorldBounds;
use crate::engine::DrawEngine;
use crate::render::bounds::{overlaps, render_bounds};
use crate::scene::motion::{scene_motion_arriving, Moved};
use crate::scene::playback::scene_order;
use crate::scene::{frame_clip_bounds, needs_frame_clip, DrawElement, Scene};

/// One scene, as far as seeing it goes.
struct FilmScene {
    /// What it is a window onto: what everything it moves is cut at.
    window: WorldBounds,
    /// What it holds that is in a show, as places in the store, in stacking order.
    holds: Vec<usize>,
    /// The box of each thing it holds that its frame does not cut where it rests, though it
    /// reaches out of it.
    loose: Vec<WorldBounds>,
    /// The scenes anything in it is pinned to, as places in the film. Not itself.
    pinned_to: Vec<usize>,
}

/// The scenes in the order they are played, as they are at one revision of the scene.
struct FilmMap {
    revision: u64,
    place_of: HashMap<String, usize>,
    scenes: Vec<FilmScene>,
}

/// What was worked out, and what it was worked out from.
struct Answer {
    revision: u64,
    moment: u64,
    scenes: Vec<usize>,
    motions: Rc<HashMap<String, Moved>>,
}

/// What is kept from one question to the next: nothing that is not worked out again from the
/// scene when it is not here.
#[derive(Default)]
pub(super) struct SeenKept {
    film: RefCell<Option<FilmMap>>,
    answer: RefCell<Option<Answer>>,
    /// Which moment is being shown: another number at each one.
    moment: u64,
    times: Cell<u64>,
}

impl SeenKept {
    /// Another moment is being shown, or the same one told again.
    pub(super) fn another_moment(&mut self) {
        self.moment = self.moment.wrapping_add(1);
    }

    /// The show is over: a board at rest keeps nothing of it.
    pub(super) fn forget(&mut self) {
        *self.film.get_mut() = None;
        *self.answer.get_mut() = None;
    }

    /// How many things were worked out for the last picture, of how many scenes, and how
    /// many times since the board was opened anything was.
    pub(super) fn counts(&self) -> (usize, usize, u64) {
        let answer = self.answer.borrow();
        let (things, scenes) = answer
            .as_ref()
            .map_or((0, 0), |kept| (kept.motions.len(), kept.scenes.len()));
        (things, scenes, self.times.get())
    }
}

/// The scene `element` is seen through: its own frame's, and for a label its shape's, which
/// is what cuts it (`frame.rs` › `frame_cutting`) and what it rides.
fn owner_of<'a>(scene: &'a Scene, element: &'a DrawElement) -> &'a DrawElement {
    element
        .container_id
        .as_deref()
        .and_then(|shape| scene.get(shape))
        .filter(|shape| !shape.is_deleted)
        .unwrap_or(element)
}

fn holds_whole(window: &WorldBounds, it: &WorldBounds) -> bool {
    it.min_x >= window.min_x
        && it.min_y >= window.min_y
        && it.max_x <= window.max_x
        && it.max_y <= window.max_y
}

impl FilmMap {
    fn of(scene: &Scene) -> Self {
        let order = scene_order(scene.iter_ordered());
        let frames: Vec<&DrawElement> = order.iter().filter_map(|id| scene.get(id)).collect();
        let place_of: HashMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(place, id)| (*id, place))
            .collect();
        let mut scenes: Vec<FilmScene> = frames
            .iter()
            .map(|frame| FilmScene {
                window: frame_clip_bounds(frame),
                holds: Vec::new(),
                loose: Vec::new(),
                pinned_to: Vec::new(),
            })
            .collect();
        let home = |element: &DrawElement| place_of.get(element.frame_id.as_deref()?).copied();
        for (place, element) in scene.iter_places() {
            // As `Cast::of` reads the board: a thing in no frame and a tracing picture are
            // in no show.
            if element.frame_id.is_none() || element.is_underlay() {
                continue;
            }
            let owner = owner_of(scene, element);
            let Some(at) = home(owner) else { continue };
            scenes[at].holds.push(place);
            if !needs_frame_clip(owner, frames[at]) {
                let reach = render_bounds(element);
                if !holds_whole(&scenes[at].window, &reach) {
                    scenes[at].loose.push(reach);
                }
            }
            let pin = element.joint.as_ref().and_then(|joint| joint.to.as_deref());
            let leads_to = pin.and_then(|to| scene.get(to)).and_then(home);
            if let Some(to) = leads_to.filter(|to| *to != at) {
                if !scenes[at].pinned_to.contains(&to) {
                    scenes[at].pinned_to.push(to);
                }
            }
        }
        Self {
            revision: scene.revision(),
            place_of: order
                .iter()
                .enumerate()
                .map(|(place, id)| ((*id).to_owned(), place))
                .collect(),
            scenes,
        }
    }

    /// The scenes to work out, in the order they are played: of those up to `playing`, the
    /// ones to be seen in `view` and the ones in `hand`, with what they are pinned to.
    fn seen(&self, playing: usize, view: &WorldBounds, hand: &HashSet<usize>) -> Vec<usize> {
        let told = &self.scenes[..=playing];
        let mut asked: Vec<bool> = told
            .iter()
            .enumerate()
            .map(|(place, scene)| {
                place == playing
                    || hand.contains(&place)
                    || overlaps(&scene.window, view)
                    || scene.loose.iter().any(|reach| overlaps(reach, view))
            })
            .collect();
        let mut to_follow: Vec<usize> = (0..told.len()).filter(|place| asked[*place]).collect();
        while let Some(place) = to_follow.pop() {
            for &to in &told[place].pinned_to {
                // A scene still to come carries nothing yet.
                if to <= playing && !asked[to] {
                    asked[to] = true;
                    to_follow.push(to);
                }
            }
        }
        (0..told.len()).filter(|place| asked[*place]).collect()
    }
}

impl DrawEngine {
    /// What every moving element that can be seen is doing at the moment being shown, by id:
    /// one matrix each, and its points when its line changes shape (`scene/motion.rs` ›
    /// `scene_motion`). Empty when nothing is being played — at rest nothing moves — and
    /// what is not in it is painted as it always is.
    ///
    /// Of the scenes that can be seen and what carries them, and no other (this module):
    /// what is left out is out of sight. Always of the scene as it is, so a motion set while
    /// a scene is held is the next picture's.
    ///
    /// The one thing shown at rest is the **pose** of an act being set
    /// (`rig.rs` › `preview_act`): the selection's rig as its acts have it, by the same
    /// map, so the painter shows it with nothing more to know.
    pub fn motions_now(&self) -> HashMap<String, Moved> {
        self.motions_shown().as_ref().clone()
    }

    /// [`Self::motions_now`], shared: worked out once for a picture, and kept.
    pub(super) fn motions_shown(&self) -> Rc<HashMap<String, Moved>> {
        if !self.playing {
            return Rc::new(self.posed_now());
        }
        let film = self.film_map();
        let Some(&playing) = self
            .playback_frame
            .as_deref()
            .and_then(|id| film.place_of.get(id))
        else {
            // The frame being played has gone: there is no show.
            return Rc::default();
        };
        let scenes = self.scenes_seen(&film, playing);
        let revision = self.scene.revision();
        if let Some(kept) = self.seen.answer.borrow().as_ref() {
            if kept.revision == revision && kept.moment == self.seen.moment && kept.scenes == scenes
            {
                return Rc::clone(&kept.motions);
            }
        }
        let motions = Rc::new(self.motions_of(&film, playing, &scenes));
        self.seen.times.set(self.seen.times.get().wrapping_add(1));
        *self.seen.answer.borrow_mut() = Some(Answer {
            revision,
            moment: self.seen.moment,
            scenes,
            motions: Rc::clone(&motions),
        });
        motions
    }

    /// The film as the scene has it now.
    fn film_map(&self) -> Ref<'_, FilmMap> {
        let revision = self.scene.revision();
        let good = |film: &Option<FilmMap>| film.as_ref().is_some_and(|f| f.revision == revision);
        if !good(&self.seen.film.borrow()) {
            *self.seen.film.borrow_mut() = Some(FilmMap::of(&self.scene));
        }
        Ref::map(self.seen.film.borrow(), |film| {
            film.as_ref().expect("made just above")
        })
    }

    /// The scenes to work out for the part of the world being painted, `playing` the one
    /// being played.
    fn scenes_seen(&self, film: &FilmMap, playing: usize) -> Vec<usize> {
        if self.frames_in_hand() {
            return (0..=playing).collect();
        }
        let hand: HashSet<usize> = self
            .current_previews()
            .filter_map(|shown| self.scene.get(&shown.id))
            .filter_map(|here| owner_of(&self.scene, here).frame_id.as_deref())
            .filter_map(|frame| film.place_of.get(frame).copied())
            .collect();
        film.seen(playing, &self.painted_rect(), &hand)
    }

    /// Whether which frame cuts what may not be what the scene says: something dragged here
    /// would land somewhere, or a peer has hold of a frame, or of a thing that is changing
    /// frames — which takes the rest of its group, of whatever scene, with it (`frame.rs` ›
    /// `given_by_a_peer`). One that is only going, or changing shapes, changes nothing but
    /// what is of its own scene, and that is asked for already.
    fn frames_in_hand(&self) -> bool {
        self.landing().is_some()
            || self.current_previews().any(|shown| {
                self.scene.get(&shown.id).is_some_and(|here| {
                    crate::scene::is_frame(here) || shown.frame_id != here.frame_id
                })
            })
    }

    /// What everything of `scenes` is doing. Those are of the ones told — the one being
    /// played, `playing`, and every one before it.
    fn motions_of(
        &self,
        film: &FilmMap,
        playing: usize,
        scenes: &[usize],
    ) -> HashMap<String, Moved> {
        let mut places: Vec<usize> = scenes
            .iter()
            .flat_map(|place| film.scenes[*place].holds.iter().copied())
            .collect();
        places.sort_unstable();
        let told = |element: &DrawElement| {
            let own = element.frame_id.as_deref();
            own.and_then(|frame| film.place_of.get(frame))
                .is_some_and(|place| *place <= playing)
        };
        scene_motion_arriving(
            places.iter().filter_map(|place| self.scene.at(*place)),
            |element| self.arrived_since(element, told(element)),
            |element| told(element) && self.coming_in(element),
            self.motion_clock,
        )
    }

    /// How long ago `element` arrived in the show, in milliseconds, and `None` while it has
    /// not: it is in a scene that is `told` — the one being played or one before it — and is
    /// not still coming in. In the scene being played that is the time since its entrance
    /// ended; in an earlier one it has been there for as long as anyone need know.
    fn arrived_since(&self, element: &DrawElement, told: bool) -> Option<f64> {
        if !told || self.reveal.contains_key(&element.id) {
            return None;
        }
        let arrived = (self.playback_frame == element.frame_id)
            .then(|| self.arrivals.get(&element.id))
            .flatten();
        // By the scene's clock, never the show's: an arrival is a moment of its scene.
        Some(arrived.map_or(f64::INFINITY, |end| (self.scene_clock - end).max(0.0)))
    }

    /// Whether `element` is on its way in: begun, and not arrived. It does nothing of its own
    /// yet, and goes with what it is pinned to (`scene/rig.rs` › `scene_motion_arriving`).
    /// What has not begun is in no picture.
    fn coming_in(&self, element: &DrawElement) -> bool {
        self.reveal
            .get(&element.id)
            .is_some_and(|reveal| reveal.progress > 0.0)
    }
}
