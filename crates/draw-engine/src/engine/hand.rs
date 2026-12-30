//! The hand that draws, on the engine: which one the film has, where it is at the moment
//! being shown, and what the painter is handed of it. The rules are `scene/hand.rs` and
//! `render/hand.rs`; `docs/reference/hand.md` is the page.
//!
//! It is a way of looking, as the rest of playback is: in no scene, no history and no save,
//! never sent to anyone, and **never there while nothing is being played** — so a board
//! being drawn on, a preview of an act and an export of the board at rest have none. What
//! is stored is the choice, on the frames ([`DrawEngine::set_draws_with`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::engine::DrawEngine;
use crate::render::hand::{arm_length, placed_hand, track_of};
use crate::render::hand_art::{hand_art, HandColours};
use crate::scene::hand::{film_draws_with, DrawsWith, HandPose, Holding, Track};
use crate::scene::playback::{Cue, Reveal};
use crate::scene::{is_frame, DrawElement};

/// The hand as the painter draws it: its strokes, behind first, and the transform from
/// their units to the screen, in CSS pixels.
#[derive(Clone, Debug)]
pub struct HandShown {
    pub strokes: Rc<Vec<DrawElement>>,
    pub matrix: [f64; 6],
}

/// The scene and the fonts as they were, and the track of each scene asked about since, by
/// its frame.
type Tracks = ((u64, u64), HashMap<String, Rc<Track>>);

/// What one drawing of the hand is of: whose it is, what it holds, the ink in the marker,
/// how long its arm is and the colours of the sheet.
type ArtOf = (DrawsWith, Holding, String, u64, HandColours);

/// What the hand keeps from one moment to the next: nothing that is not worked out again
/// from the scene when it is not here.
#[derive(Default)]
pub(crate) struct HandKept {
    tracks: RefCell<Tracks>,
    art: RefCell<Option<(ArtOf, Rc<Vec<DrawElement>>)>>,
}

impl DrawEngine {
    /// What the film is drawn with: nothing, a pen, or a hand holding one.
    pub fn draws_with(&self) -> Option<DrawsWith> {
        film_draws_with(self.scene.iter_ordered())
    }

    /// Sets what the film is drawn with, on every frame of the board and as one step.
    /// `None` takes it off all of them, and writes nothing in its place.
    pub fn set_draws_with(&mut self, with: Option<DrawsWith>) {
        let changed: Vec<DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element))
            .filter_map(|frame| {
                let mut timing = frame.scene.clone().unwrap_or_default();
                if timing.pen == with {
                    return None;
                }
                timing.pen = with;
                let mut patched = frame.clone();
                patched.scene = (!timing.is_default()).then_some(timing);
                Some(patched)
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// The track of the hand through the scene `frame_id`, whose timeline is `cues`: empty
    /// for a film nothing is seen drawing.
    pub(crate) fn hand_track(&self, frame_id: &str, cues: &[Cue]) -> Rc<Track> {
        // The cues say whether a pen is on, so a film with none costs this look at them.
        if !cues.iter().any(|cue| cue.by_pen) {
            return Rc::default();
        }
        let as_it_is = (self.scene.revision(), self.fonts_epoch);
        {
            let mut kept = self.hand_kept.tracks.borrow_mut();
            if kept.0 != as_it_is {
                *kept = (as_it_is, HashMap::new());
            }
            if let Some(track) = kept.1.get(frame_id) {
                return Rc::clone(track);
            }
        }
        // Part-way in, all of them: whose box is asked, not how far it has got.
        let uncovered: HashMap<String, Reveal> = cues
            .iter()
            .filter(|cue| crate::render::reveal::uncovers(cue.kind))
            .map(|cue| {
                (
                    cue.id.clone(),
                    Reveal {
                        progress: 0.5,
                        kind: cue.kind,
                        from: cue.from,
                        by_pen: cue.by_pen,
                    },
                )
            })
            .collect();
        let over = crate::render::reveal::scratch_boxes(self.scene.iter_ordered(), &uncovered);
        let track = Rc::new(self.with_measure(|measure| {
            track_of(cues, |id| self.scene.get(id), &over, &|text, font| {
                (measure.line_width)(text, font)
            })
        }));
        self.hand_kept
            .tracks
            .borrow_mut()
            .1
            .insert(frame_id.to_owned(), Rc::clone(&track));
        track
    }

    /// Where the hand is in the scene being played, `t` into it. Carried by whatever moves
    /// the thing being drawn: an arm drawn on a body that sways has the hand sway with it.
    pub(super) fn hand_at(&self, frame_id: &str, cues: &[Cue], t: f64) -> Option<HandPose> {
        self.hand_track(frame_id, cues).at(t)
    }

    /// The hand as it is to be painted: `None` when it is not in the picture, which is
    /// always while nothing is being played.
    pub(super) fn hand_shown(
        &self,
        motion: &HashMap<String, crate::scene::motion::Moved>,
    ) -> Option<HandShown> {
        let mut pose = self.hand.clone()?;
        let with = self.draws_with()?;
        let frame = self.scene.get(self.playback_frame.as_deref()?)?;
        if let Some(moved) = pose.on.as_ref().and_then(|id| motion.get(id)) {
            pose.at = crate::scene::motion::apply(moved.matrix, pose.at);
        }
        Some(self.hand_over(
            &pose,
            with,
            self.camera,
            [frame.width, frame.height],
            [self.width, self.height],
            HandColours::on(&self.theme),
        ))
    }

    /// `pose` drawn over a scene `frame` wide and high in a picture `view` wide and high.
    pub(crate) fn hand_over(
        &self,
        pose: &HandPose,
        with: DrawsWith,
        camera: crate::camera::Camera,
        frame: [f64; 2],
        view: [f64; 2],
        colours: HandColours,
    ) -> HandShown {
        let arm = arm_length(frame, view, camera.scale);
        let of = (
            with_side(with),
            pose.holding,
            pose.ink.clone(),
            arm.to_bits(),
            colours,
        );
        let kept = self
            .hand_kept
            .art
            .borrow()
            .as_ref()
            .filter(|(kept, _)| *kept == of)
            .map(|(_, strokes)| Rc::clone(strokes));
        let strokes = kept.unwrap_or_else(|| {
            let strokes = Rc::new(hand_art(of.0, pose.holding, &pose.ink, arm, colours));
            *self.hand_kept.art.borrow_mut() = Some((of, Rc::clone(&strokes)));
            strokes
        });
        HandShown {
            strokes,
            matrix: placed_hand(pose, with, camera, frame, view),
        }
    }
}

/// Which drawing a hand is of: a left hand is the right one's mirror.
fn with_side(with: DrawsWith) -> DrawsWith {
    match with {
        DrawsWith::Left => DrawsWith::Right,
        with => with,
    }
}
