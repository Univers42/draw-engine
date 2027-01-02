//! The presentation path: the order a presentation visits the board's frames in.
//!
//! Prezi's path, over Excalidraw's frames. Each frame carries its own step
//! ([`DrawElement::path_step`](crate::scene::DrawElement::path_step)), so moving one
//! frame on the path changes only the frames whose step changed. Two people reordering
//! at once then merge like any other edit, element by element. Ordering the steps into
//! slides is the host's (`presentation.ts` › `slidesFromScene`); the engine only stores
//! them.

use crate::engine::DrawEngine;
use crate::scene::element::bump_version;
use crate::scene::playback::{film_order, MAX_PATH_STEP};
use crate::scene::{is_frame, DrawElement};

impl DrawEngine {
    /// Numbers the live frames among `ids` 0, 1, 2… in the order given, as one step that
    /// syncs and autosaves like any edit. Ids that are not live frames are skipped without
    /// taking a number. Frames not listed keep the step they had. A no-op, with no step
    /// taken, when every listed frame already has its number.
    pub fn set_presentation_path(&mut self, ids: &[String]) {
        let frames = ids
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| !el.is_deleted && is_frame(el));
        let changed: Vec<_> = frames
            .enumerate()
            .filter_map(|(step, frame)| {
                let step = u32::try_from(step).ok()?;
                (frame.path_step != Some(step)).then(|| {
                    let mut next = frame.clone();
                    next.path_step = Some(step);
                    next
                })
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Moves one scene to `place`, counted from 1, past either end being that end: what the
    /// Scenes list does with a stop that is dragged (`presentation.ts` › `moveStop`), and
    /// through its call. A scene that is there already is not written.
    pub(super) fn move_scene_to(&mut self, id: &str, place: usize) {
        let film = self.scene.get(id).and_then(crate::scene::film::film_of);
        let mut order: Vec<String> = film_order(self.scene.iter_ordered(), film)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let Some(from) = order.iter().position(|other| other == id) else {
            return;
        };
        let to = place.clamp(1, order.len()) - 1;
        if to != from {
            let moved = order.remove(from);
            order.insert(to, moved);
            self.set_presentation_path(&order);
        }
    }

    /// Gives `newcomers`, not in the scene yet, the `steps` they came with. They keep their
    /// order among themselves. One that is taken is the newcomer's, as a stop moved onto
    /// another's place has it in the path editor; the frame that had it moves on by one, and
    /// so does each one that is then in the way, and no other. Commits nothing.
    ///
    /// The steps are counted wider than they are kept: a step may be the largest its number
    /// can say, and the one after it has to be counted before all are numbered anew.
    pub(super) fn take_steps(&mut self, newcomers: &mut [DrawElement], steps: &[Option<u32>]) {
        let mut groups = std::collections::BTreeMap::<Option<String>, Vec<(u64, usize)>>::new();
        for (at, step) in steps.iter().enumerate() {
            if let Some(step) = step {
                groups
                    .entry(newcomers[at].film.clone())
                    .or_default()
                    .push((u64::from(*step), at));
            }
        }
        for (film, coming) in groups {
            self.take_film_steps(newcomers, film.as_deref(), coming);
        }
    }

    fn take_film_steps(
        &mut self,
        newcomers: &mut [DrawElement],
        film: Option<&str>,
        mut coming: Vec<(u64, usize)>,
    ) {
        coming.sort_by_key(|(step, _)| *step);
        let mut there: Vec<(u64, String)> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && is_frame(el) && el.film.as_deref() == film)
            .filter_map(|el| Some((u64::from(el.path_step?), el.id.clone())))
            .collect();
        there.sort_by_key(|(step, _)| *step);

        let mut free = 0;
        for (step, _) in &mut coming {
            *step = free.max(*step);
            free = *step + 1;
            let taken = there.partition_point(|(other, _)| *other < *step);
            for (next, (other, _)) in (free..).zip(&mut there[taken..]) {
                if *other >= next {
                    break;
                }
                *other = next;
            }
        }
        // Past the last step a document can hold, every one is numbered anew, in order.
        let last = |list: Option<u64>| list.is_some_and(|step| step > u64::from(MAX_PATH_STEP));
        if last(coming.last().map(|(step, _)| *step)) || last(there.last().map(|(step, _)| *step)) {
            let mut all: Vec<&mut u64> = coming.iter_mut().map(|(step, _)| step).collect();
            all.extend(there.iter_mut().map(|(step, _)| step));
            all.sort();
            for (step, held) in (0..).zip(all) {
                *held = step;
            }
        }

        // None is past the most a document holds now, so each fits the number it is kept in.
        let kept = |step: u64| u32::try_from(step).unwrap_or(MAX_PATH_STEP);
        for (step, at) in coming {
            newcomers[at].path_step = Some(kept(step));
        }
        for (step, id) in there {
            let step = kept(step);
            let moved = self.scene.get(&id).filter(|el| el.path_step != Some(step));
            if let Some(mut moved) = moved.cloned() {
                moved.path_step = Some(step);
                self.scene.put(bump_version(moved, self.now_ms));
            }
        }
    }
}
