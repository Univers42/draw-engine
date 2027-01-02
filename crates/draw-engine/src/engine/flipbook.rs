//! The flipbook: frames that are cels, made one after another, each with the one before
//! ghosted under it while it is drawn on.
//!
//! **No oracle** — Excalidraw has no animation. A cel is a frame like any scene
//! (`scene/playback.rs`); what makes it a cel is its timing: what it holds is there at once
//! (`instant`), it stays an eighth of a second, and it gives way by cutting. So a flipbook
//! is nothing new to play, record or export: it is a run of short scenes.
//!
//! Two things are the engine's here, and both are geometry: where the next cel goes, and
//! where the cel before is drawn as a ghost.

use std::collections::HashMap;

use crate::engine::DrawEngine;
use crate::scene::element::bump_version;
use crate::scene::playback::{SceneTiming, SceneTransition};
use crate::scene::{element_bounds, is_frame, DrawElement};

/// How long a cel stays: an eighth of a second, eight drawings a second — "on threes" at
/// twenty-four, the rate hand-drawn animation is most often made at.
pub const CEL_HOLD_MS: u32 = 125;
/// The gap between a cel and the next, in world units.
pub const CEL_GAP: f64 = 40.0;
/// How strongly the cel before shows through: there, and plainly not the drawing.
pub const ONION_OPACITY: f64 = 0.25;

/// What is ghosted under one cel: the elements of the cel before it, and how far they are
/// moved to lie where this cel is.
#[derive(Clone)]
pub struct OnionGhost<'a> {
    pub elements: Vec<&'a DrawElement>,
    pub dx: f64,
    pub dy: f64,
}

/// `Walk` becomes `Walk 2`, and `Walk 2` becomes `Walk 3`. A frame nobody named stays
/// unnamed: the host shows it by its default.
fn next_name(name: Option<&str>) -> Option<String> {
    let name = name?.trim_end();
    let (stem, number) = match name.rsplit_once(' ') {
        Some((stem, last)) => match last.parse::<u32>() {
            Ok(number) => (stem, number),
            Err(_) => (name, 1),
        },
        None => (name, 1),
    };
    Some(format!("{stem} {}", number + 1))
}

fn cel(after: Option<String>) -> SceneTiming {
    SceneTiming {
        hold: Some(CEL_HOLD_MS),
        transition: Some(SceneTransition::Cut),
        instant: Some(true),
        after,
        ..SceneTiming::default()
    }
}

impl DrawEngine {
    /// Adds the cel after the selected frame, to its right, and selects it. `copy`: it
    /// starts with a copy of everything the selected frame holds, to be changed; without,
    /// it starts empty, to be drawn over the ghost. One step.
    ///
    /// The frame it follows becomes a cel too if nobody had timed it, so the first drawing
    /// of a flipbook flips like the rest. `None`, and nothing done, unless exactly one
    /// frame is selected.
    pub fn add_next_frame(&mut self, copy: bool) -> Option<String> {
        let source = match self.panel_selection().as_slice() {
            [only] if is_frame(only) => (*only).clone(),
            _ => return None,
        };
        let mut sources = vec![source.clone()];
        if copy {
            sources.extend(
                self.scene
                    .iter_ordered()
                    .filter(|el| !el.is_deleted && el.frame_id.as_deref() == Some(&source.id))
                    // As a copied scene does: the next cel is drawn over the ghost.
                    .filter(|el| !el.is_underlay())
                    .cloned(),
            );
        }

        // To the right, and past any frame already there.
        let own = element_bounds(&source);
        let (width, height) = (own.max_x - own.min_x, own.max_y - own.min_y);
        let mut left = own.max_x + CEL_GAP;
        loop {
            let in_the_way = self
                .scene
                .iter_ordered()
                .filter(|el| !el.is_deleted && is_frame(el))
                .map(element_bounds)
                .filter(|other| {
                    other.min_x < left + width
                        && other.max_x > left
                        && other.min_y < own.min_y + height
                        && other.max_y > own.min_y
                })
                .map(|other| other.max_x)
                .fold(None, |furthest: Option<f64>, x| {
                    Some(furthest.map_or(x, |f| f.max(x)))
                });
            match in_the_way {
                Some(edge) => left = edge + CEL_GAP,
                None => break,
            }
        }

        let mut copies = crate::edit::materialize(sources, left - own.min_x, 0.0, self.now_ms)?;
        let frame = copies.iter_mut().find(|el| is_frame(el))?;
        let made = frame.id.clone();
        frame.name = next_name(source.name.as_deref());
        frame.scene = Some(cel(Some(source.id.clone())));
        self.join_film(frame);
        // A cel is the next picture, not the scene said again: the copy keeps no voice.
        frame.sound = None;
        // On the path, the cel comes right after the frame it follows.
        frame.path_step = source.path_step.map(|step| step + 1);

        let mut patches: Vec<DrawElement> = Vec::new();
        if let Some(step) = source.path_step {
            patches.extend(
                self.scene
                    .iter_ordered()
                    .filter(|el| !el.is_deleted && is_frame(el))
                    .filter(|el| el.film == source.film)
                    .filter(|el| el.path_step.is_some_and(|other| other > step))
                    .map(|el| {
                        let mut later = el.clone();
                        later.path_step = el.path_step.map(|other| other + 1);
                        later
                    }),
            );
        }
        // Nobody has timed it: it says nothing, or only what the whole film is made with.
        let untimed = source.scene.clone().is_none_or(|mut timing| {
            (timing.rate, timing.paper, timing.pen) = (None, None, None);
            timing.is_default()
        });
        if untimed {
            let mut first = source.clone();
            first.scene = Some(SceneTiming {
                rate: source.scene.as_ref().and_then(|timing| timing.rate),
                paper: source
                    .scene
                    .as_ref()
                    .and_then(|timing| timing.paper.clone()),
                pen: source.scene.as_ref().and_then(|timing| timing.pen),
                ..cel(None)
            });
            patches.push(first);
        }

        // Above the frame it follows and everything that frame holds: array order is the
        // order frames nobody placed are played in (`docs/reference/presentation.md`), so
        // this is also what puts an unplaced cel right after its own.
        let anchor = self
            .scene
            .iter_ordered()
            .rev()
            .find(|el| el.id == source.id || el.frame_id.as_deref() == Some(&source.id))
            .map(|el| el.id.clone());
        let ids: Vec<String> = copies.iter().map(|el| el.id.clone()).collect();
        let now = self.now_ms;
        for patch in patches {
            self.scene.put(bump_version(patch, now));
        }
        for element in copies {
            self.scene.add(element);
        }
        if let Some(anchor) = anchor {
            self.scene.place_above(&ids, &anchor);
        }
        self.set_selection([made.clone()]);
        self.push_history();
        Some(made)
    }

    /// Makes the selected scenes cels — what they hold is there at once — or scenes that
    /// are drawn in again. One step. The hold and the transition are left as they are.
    pub fn set_scene_instant(&mut self, instant: bool) {
        let changed: Vec<DrawElement> = self
            .panel_selection()
            .into_iter()
            .filter(|element| is_frame(element))
            .filter_map(|frame| {
                let mut timing = frame.scene.clone().unwrap_or_default();
                timing.instant = Some(instant);
                let next = (!timing.is_default()).then_some(timing);
                (next != frame.scene).then(|| {
                    let mut patched = frame.clone();
                    patched.scene = next;
                    patched
                })
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Whether the cel before is ghosted under each cel. A way of looking, like a grid:
    /// nothing in the scene changes, and it is never in an export or a play.
    pub fn set_onion_skin(&mut self, on: bool) {
        if self.onion_skin != on {
            self.onion_skin = on;
            self.request_draw();
        }
    }

    pub fn onion_skin(&self) -> bool {
        self.onion_skin
    }

    /// What is ghosted under each cel, by the cel's id: empty unless the onion skin is on,
    /// and while a scene is being played.
    pub(super) fn onion_ghosts(&self) -> HashMap<&str, OnionGhost<'_>> {
        if !self.onion_skin || self.playing {
            return HashMap::new();
        }
        self.scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && is_frame(el))
            .filter_map(|frame| {
                let before = frame.scene.as_ref()?.after.as_deref()?;
                let before = self.scene.get(before).filter(|el| !el.is_deleted)?;
                let elements: Vec<&DrawElement> = self
                    .scene
                    .iter_ordered()
                    .filter(|el| !el.is_deleted && el.frame_id.as_deref() == Some(&before.id))
                    .filter(|el| !el.is_underlay())
                    .collect();
                if elements.is_empty() {
                    return None;
                }
                let (here, there) = (element_bounds(frame), element_bounds(before));
                Some((
                    frame.id.as_str(),
                    OnionGhost {
                        elements,
                        dx: here.min_x - there.min_x,
                        dy: here.min_y - there.min_y,
                    },
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::next_name;

    #[test]
    fn a_name_is_counted_on_and_an_unnamed_frame_stays_unnamed() {
        assert_eq!(next_name(Some("Walk")).as_deref(), Some("Walk 2"));
        assert_eq!(next_name(Some("Walk 2")).as_deref(), Some("Walk 3"));
        assert_eq!(next_name(Some("Walk 19")).as_deref(), Some("Walk 20"));
        assert_eq!(next_name(Some("Take two")).as_deref(), Some("Take two 2"));
        assert_eq!(next_name(None), None);
    }
}
