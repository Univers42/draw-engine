//! Which elements the gesture in progress changes from frame to frame.
//!
//! The painter caches everything else and draws only these each frame, so a drag or a
//! stroke on a board of thousands of elements costs what it touches. Measured at 15% zoom
//! on 2,000 freehand strokes, every frame of drawing a new stroke repainted all 2,000 of
//! them.
//!
//! The set has to be complete. Anything that changes during the gesture but is left out
//! of it would be frozen in the cached layer at its old place — and the scene's
//! `static_revision` would give it away, since a change to a non-live element moves it
//! and throws the cache out, so the failure is a slow frame rather than a wrong one. The
//! set is recomputed at every input step, because a gesture can change what it touches:
//! an Alt-drag creates the copies it then moves.
//!
//! **A show is live too**: a scene being played, or an act being looked at
//! (`playback.rs`, `rig.rs`). What moves and what is still coming in are another picture
//! at every moment, and everything else on the board is not — so they are in the set,
//! and one thing bobbing among two thousand costs that one thing. They are worked out at
//! each moment shown, and again when the set is: a pan or a zoom changes which scenes can be
//! seen, and a scene that cannot is not worked out (`seen.rs`). A show writes
//! nothing, so the scene's `static_revision` cannot give a stale kept picture away as it
//! does for a gesture; the two things that do change one — a thing beginning or
//! arriving, and what has not begun — move the set here and the engine's
//! `waiting_revision`, and the painter keys on both.

use std::collections::HashSet;

use crate::engine::{DrawEngine, Interaction};
use crate::scene::DrawElement;

thread_local! {
    static LOOKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// What a gesture changes, as the walk of the board for what follows it asks: every look is
/// counted ([`DrawEngine::debug_follow_looks`]), since there can be one or more an element.
struct Changed<'a>(&'a HashSet<String>);

impl Changed<'_> {
    fn contains(&self, id: &String) -> bool {
        LOOKS.with(|looks| looks.set(looks.get() + 1));
        self.0.contains(id)
    }
}

impl DrawEngine {
    /// Recomputes the live set and hands it to the scene.
    ///
    /// What a show has live with it, while one is played: which scenes can be seen is the
    /// camera's to say, and a frame somebody is dragging's (`seen.rs`).
    pub(crate) fn refresh_live(&mut self) {
        if self.playing {
            let moved = self.motions_shown();
            self.show_live_from(&moved);
        }
        let live = self.live_ids();
        self.scene.set_live(live);
    }

    /// This engine's live elements and the ones peers are previewing: the painter draws
    /// both fresh each frame over its cached picture of everything else. With a line's
    /// label a peer is typing, the line too: its stroke is cut under the label as the
    /// label grows.
    fn live_ids(&self) -> HashSet<String> {
        // A press that has not been moved has changed nothing, so nothing of it is live: taken
        // out of the kept picture at the press, the board was painted again for every click on
        // a shape, and once more for an Alt-drag, which leaves what it pressed where it was.
        // Here and not in `local_live_ids`: what is pressed is already held against a peer.
        let begun = |it: &&Interaction| !matches!(it, Interaction::Move { landing: None, .. });
        let mut ids = self.changed_by(self.interaction.as_ref().filter(begun));
        // What the eraser is cutting is drawn as its pieces, which change with every
        // move — so it is live. Here and not in `local_live_ids`: the cut is in no
        // element until the release, and there is nothing of it to send a peer.
        for id in self.cutting.ids() {
            ids.insert(id.clone());
            ids.extend(self.scene.get(id).and_then(|cut| cut.bound_text_id.clone()));
        }
        for id in self.previewed_ids() {
            ids.insert(id.clone());
            let line = self
                .scene
                .get(id)
                .and_then(|label| label.container_id.as_deref())
                .and_then(|container| self.scene.get(container))
                .filter(|container| crate::scene::is_linear_element(container));
            if let Some(line) = line {
                ids.insert(line.id.clone());
            }
        }
        ids.extend(self.clipped_with(&ids));
        // What the show has moving or coming in. Here and not in `local_live_ids`: a show
        // is a way of looking, and what that hands out is sent to peers as our gesture.
        ids.extend(self.show_live.iter().cloned());
        ids
    }

    /// What stands still beside `live`, and may be cut off or shown whole by what those do.
    ///
    /// A thing wholly outside its frame is out of sight while one of its group is over that
    /// frame (`frame.rs` › `cut_with_its_group`), and what is dragged may be that one; and one
    /// of a dragged group that a peer holds is given the frame the drag would have
    /// ([`super::membership::Landing::frames`]), whether the drag is made here or by a peer.
    /// Neither changes itself, so nothing else would take it out of the kept picture. Here and
    /// not in `local_live_ids`: a peer works out its own.
    fn clipped_with(&self, live: &HashSet<String>) -> Vec<String> {
        let groups: HashSet<&String> = live
            .iter()
            .filter_map(|id| self.scene.get(id)?.group_ids.last())
            .collect();
        if groups.is_empty() {
            return Vec::new();
        }
        let outside = |element: &DrawElement| {
            element
                .frame_id
                .as_deref()
                .and_then(|id| self.scene.get(id))
                .is_some_and(|frame| !crate::scene::element_overlaps_frame(element, frame))
        };
        let given = self.frames_peers_give();
        let is_given = |el: &DrawElement| {
            let group = el.group_ids.last();
            group.is_some_and(|id| given.contains_key(id.as_str()))
        };
        self.scene
            .iter_ordered()
            .filter(|el| !live.contains(&el.id) && el.container_id.is_none())
            .filter(|el| el.group_ids.last().is_some_and(|id| groups.contains(id)))
            .filter(|el| self.lands(&el.id) || is_given(el) || outside(el))
            .flat_map(|el| std::iter::once(el.id.clone()).chain(el.bound_text_id.clone()))
            .collect()
    }

    /// Works out what the show changes at the moment being shown, and makes it live.
    ///
    /// What every motion and every act moves — what is carried along, pinned or as a
    /// label, and what an act has hidden with it — and what is still coming in. **Not**
    /// what has not begun: that is in no picture, and making it live would paint every
    /// thing of every scene not yet told at every moment.
    ///
    /// **Of the scenes that can be seen**, as what moves is worked out (`seen.rs`): so it
    /// goes by the camera, and is worked out again at the next moment shown when a pan, a
    /// zoom or a flight has brought another scene into view. Until then the show stands
    /// still, or is painted whole under the moving camera. What has come into view is in a
    /// kept picture meanwhile, as it is at that moment, and no kept picture outlives a move
    /// of the camera; at the next moment it is live, and the layers' cut is elsewhere.
    ///
    /// Called wherever the moment changes — `clear_playback`, `preview_act`, the end of a
    /// preview, and `set_playback_at` through [`Self::refresh_live`], which asks again at
    /// every step of a gesture and of a peer's.
    pub(crate) fn refresh_show_live(&mut self) {
        let moved = self.motions_shown();
        self.show_live_from(&moved);
        self.refresh_live();
    }

    /// Makes `moved`, and what is coming in, what the show has live.
    fn show_live_from(
        &mut self,
        moved: &std::collections::HashMap<String, crate::scene::motion::Moved>,
    ) {
        // What is coming in has not arrived, and so does not move yet: the two do not
        // meet, but nothing here leans on it.
        let coming_in = self
            .reveal
            .iter()
            .filter(|(id, reveal)| reveal.progress > 0.0 && !moved.contains_key(*id))
            .map(|(id, _)| id);
        // Most moments change nothing: the same things move, somewhere else.
        let same = self.show_live.len() == moved.len() + coming_in.clone().count()
            && moved
                .keys()
                .chain(coming_in.clone())
                .all(|id| self.show_live.contains(id));
        if !same {
            self.show_live = moved.keys().chain(coming_in).cloned().collect();
        }
    }

    /// What this engine's own gesture changes — never a peer's preview, which would be
    /// sent back to them as ours.
    pub(crate) fn local_live_ids(&self) -> HashSet<String> {
        self.changed_by(self.interaction.as_ref())
    }

    /// What `gesture` changes, and what follows the pointer or the keys with no gesture at all.
    fn changed_by(&self, gesture: Option<&Interaction>) -> HashSet<String> {
        let mut ids: HashSet<String> = HashSet::new();
        match gesture {
            Some(
                Interaction::Draft { id, .. }
                | Interaction::TextDraft { id, .. }
                | Interaction::Linear { id, .. }
                | Interaction::Freedraw { id, .. }
                | Interaction::Resize { id, .. }
                | Interaction::Rotate { id }
                | Interaction::LinearPoint { id, .. }
                | Interaction::LabelDrag { id, .. }
                | Interaction::CornerRadius { id, .. },
            ) => {
                ids.insert(id.clone());
            }
            Some(
                Interaction::Move { ids: moving, .. }
                | Interaction::ResizeGroup { ids: moving, .. }
                | Interaction::RotateGroup { ids: moving, .. },
            ) => ids.extend(moving.iter().cloned()),
            _ => {}
        }
        // A path placed point by point follows the pointer between clicks, with no
        // gesture in progress at all.
        if let Some(path) = self.linear_in_progress() {
            ids.insert(path);
        }
        // So does a text being typed, and the shape it grows. See `text_session.rs`.
        if let Some(text) = self.editing_text_id().and_then(|id| self.scene.get(id)) {
            ids.insert(text.id.clone());
            ids.extend(text.container_id.clone());
        }
        if ids.is_empty() {
            return ids;
        }

        // What moves with them: a label with its shape and a shape with its label, an
        // arrow re-routed after a shape it is bound to, the contents of a frame. Their own
        // labels are looked up; one pass finds what is attached to them, and then come the
        // labels of everything found.
        let mut follow: Vec<String> = ids
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|element| !element.is_deleted)
            .filter_map(|element| element.bound_text_id.clone())
            .collect();
        {
            // Under the name of what it stands for, so that no look of the walk goes uncounted.
            let ids = Changed(&ids);
            for element in self.scene.iter_ordered() {
                let attached =
                    |other: &Option<String>| other.as_ref().is_some_and(|id| ids.contains(id));
                if attached(&element.container_id)
                    || attached(&element.start_binding)
                    || attached(&element.end_binding)
                    || attached(&element.frame_id)
                {
                    follow.push(element.id.clone());
                }
            }
        }
        ids.extend(follow);
        let labels: Vec<String> = ids
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter_map(|element| element.bound_text_id.clone())
            .collect();
        ids.extend(labels);
        ids
    }

    /// How many ids the walks for what follows a gesture have looked for on this thread. A
    /// running total, for tests: read it either side.
    pub fn debug_follow_looks() -> u64 {
        LOOKS.with(std::cell::Cell::get)
    }

    /// The live set, for tests and the debug snapshot.
    pub fn debug_live(&self) -> HashSet<String> {
        self.scene.live().clone()
    }

    /// The scene's `static_revision`, for tests.
    pub fn debug_static_revision(&self) -> u64 {
        self.scene.static_revision()
    }
}
