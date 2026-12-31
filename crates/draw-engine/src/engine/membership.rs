//! Which frame an element is in, settled when something changes: the engine's half of
//! `scene/frame.rs`, which only answers questions of geometry.
//!
//! Three moments, and each asks its own: a frame drawn or resized settles what it holds
//! ([`DrawEngine::settle_frame`]); a thing that was dragged is in the frame under the pointer
//! when it overlaps it ([`DrawEngine::landing_at`]); what a step created is judged where it lies
//! ([`DrawEngine::judge_created_frame_membership`]). Nothing else changes which frame a thing is
//! in: not a resize, a turn, an arrow re-routed after its shape, nor the arrow keys.

use std::collections::{HashMap, HashSet};

use crate::camera::Point;
use crate::engine::frame::Previews;
use crate::engine::{DrawEngine, Interaction};
use crate::scene::DrawElement;

/// What a drag took hold of when it began. The selection can be another by the time it ends:
/// Escape in an entered group steps out of it and selects the whole of it, with the drag of the
/// part going on.
#[derive(Clone, Debug, Default)]
pub(crate) struct Hand {
    /// What of the selection it carries ([`DrawEngine::carried_selection`]).
    pub(super) carried: HashSet<String>,
    /// The group that was being edited, which a part of it is dragged as a part of.
    pub(super) editing: Option<String>,
}

/// Where what is being dragged would be, let go of now. In no document until it is: Escape, a
/// crash or a peer mid-drag leaves nothing of it behind.
#[derive(Clone, Debug)]
pub(crate) struct Landing {
    /// Where the pointer was, in the drawing.
    at: Point,
    /// The frame under the pointer that would take what overlaps it: the one outlined.
    pub(super) target: Option<String>,
    /// The frame each thing dragged would be in, by id: `None` for none.
    pub(super) frames: HashMap<String, Option<String>>,
    /// The group being edited, when what is dragged is a part of it that would leave it.
    pub(super) leaves: Option<String>,
}

impl DrawEngine {
    /// Settles what the frames this commit changed hold: one that changed size settles its
    /// content ([`Self::settle_frame`]), and one that only moved judges nothing it carried
    /// (`App.tsx@1118751f:10915-10925`) and lets go of who stayed behind. No other frame is asked, and
    /// nothing else the commit changed: a frame drawn, moved or resized used to have the whole
    /// board judged, and each time every other frame let go of what crossed its edge.
    pub(super) fn settle_changed_frames(&mut self) {
        let (resized, moved): (Vec<_>, Vec<_>) = self
            .scene
            .pending_ids()
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| crate::scene::is_frame(el) && !el.is_deleted)
            .filter_map(|el| {
                let before = self.scene.committed(&el.id)??;
                let sized = before.width != el.width || before.height != el.height;
                Some((el.id.clone(), sized))
            })
            .partition(|(_, sized)| *sized);
        for (frame, _) in &resized {
            self.settle_frame(frame);
        }
        for (frame, _) in &moved {
            self.let_go_of_who_stayed(frame);
        }
    }

    /// The frame that would take a thing let go of at `at`, in world units: the topmost
    /// unlocked one there, edges included, unless something covers it
    /// (`getTopLayerFrameAtSceneCoords`, `App.tsx@1118751f:7643-7720`).
    ///
    /// What covers it is the topmost thing hit at `at`, locked or not, that is not in
    /// `moving` and lies above that frame. Then it is `current`, the frame all that is dragged
    /// is in, when that is there too, so a child can be moved about under what covers its
    /// frame; else the frame the cover is in; else none. A tracing picture nobody has in hand
    /// covers nothing, and neither does what a frame cuts off there ([`Self::element_at`]).
    ///
    /// A frame a peer is moving is where `previews` has it ([`Self::shown_frame`]), which is
    /// where it is seen and outlined. So is what covers it, and in the frame they have it in.
    ///
    /// Not [`crate::scene::frame_at`], which is the scene the hand is in: a stroke in a locked
    /// scene is sized by it and is not in it.
    fn frame_to_join(
        &self,
        at: Point,
        moving: &HashSet<String>,
        current: Option<&str>,
        previews: &Previews<'_>,
    ) -> Option<String> {
        // First, and by itself: with no frame there the board is not hit-tested at all.
        let under: Vec<&DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|el| crate::scene::is_frame(el) && !el.locked())
            .filter(|el| {
                self.shown_frame(&el.id, previews)
                    .is_some_and(|frame| holds(frame, at))
            })
            .collect();
        let top = *under.last()?;
        let there = crate::camera::world_to_screen(self.camera, at.x, at.y);
        // The search goes from the top down, and what is below the frame covers nothing of it.
        let past_the_frame = std::cell::Cell::new(false);
        let cover = self
            .element_at(there.x, there.y, self.collision_tolerance(), |el| {
                if el.id == top.id {
                    past_the_frame.set(true);
                }
                !past_the_frame.get() && !moving.contains(&el.id)
            })
            .filter(|hit| !crate::scene::is_frame(hit) || hit.locked());
        let Some(cover) = cover.map(|hit| Self::as_shown(hit, previews)) else {
            return Some(top.id.clone());
        };
        let is_there = |id: &str| under.iter().any(|frame| frame.id == id);
        current
            .filter(|id| is_there(id))
            .or_else(|| cover.frame_id.as_deref().filter(|id| is_there(id)))
            .map(str::to_string)
    }

    /// Where what `hand` took hold of would be, let go of at `at`: the one answer the
    /// release writes ([`Self::settle_drag`]) and the drag shows before it.
    ///
    /// The frame there ([`Self::frame_to_join`]) has what overlaps it, and everything else that
    /// was in a frame is in none (`App.tsx@1118751f:11988-12082`, `frame.ts@1118751f:697-744`). A group
    /// is in it whole when any one of it overlaps, and never when it holds a frame (`:747-787`,
    /// `:857-908`). Part of the group being edited is in it with no test of overlap
    /// (`:872-884`), and out of that group when its frame changes. With a frame dragged there
    /// is no frame there for anything (`App.tsx@1118751f:10915-10925`), and its children stay its own.
    ///
    /// What is judged is what was taken hold of: an arrow a drag only re-routes is not. The
    /// oracle asks of all that is selected, and drags all of it (`App.tsx@1118751f:10907-10925`); here
    /// a loose locked thing in the selection stays ([`Self::carried_selection`]), and a frame that
    /// stays is no frame in the hand. And there a selection that grows with the drag going on, by
    /// Escape in an entered group (`actionDeselect.ts@1118751f:72-111`), is dragged whole from the
    /// next move; here the drag stays of the part, and the rest is not asked about.
    pub(super) fn landing_at(&self, at: Point, hand: &Hand) -> Landing {
        let previews = self.previews();
        let dragged: Vec<&DrawElement> = hand
            .carried
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| !el.is_deleted && el.container_id.is_none())
            .collect();
        let held: HashSet<&str> = dragged
            .iter()
            .filter(|el| crate::scene::is_frame(el))
            .map(|el| el.id.as_str())
            .collect();
        let target = if held.is_empty() {
            let first = dragged.first().and_then(|el| el.frame_id.as_deref());
            let common =
                first.filter(|id| dragged.iter().all(|el| el.frame_id.as_deref() == Some(*id)));
            self.frame_to_join(at, &hand.carried, common, &previews)
        } else {
            None
        };
        let live_frame = |id: Option<&str>| self.shown_frame(id?, &previews);
        // A tracing picture is its scene's until it is taken away, wherever it is put.
        let traced =
            |el: &DrawElement| el.is_underlay() && live_frame(el.frame_id.as_deref()).is_some();
        let judged: Vec<&DrawElement> = dragged
            .into_iter()
            .filter(|el| !crate::scene::is_frame(el))
            .filter(|el| el.frame_id.as_deref().is_none_or(|id| !held.contains(id)))
            .filter(|el| !traced(el))
            .collect();
        let into = target.as_deref().and_then(|id| live_frame(Some(id)));
        // Read once, and only when a locked frame is there to be compared: asked by each thing
        // dragged, at every move, it read the board twice for each.
        let stack = std::cell::OnceCell::<HashMap<&str, usize>>::new();
        let z_of = |frame: &DrawElement| {
            let stack = stack.get_or_init(|| {
                let places = self.scene.iter_ordered().enumerate();
                places
                    .filter(|(_, el)| crate::scene::is_frame(el))
                    .map(|(z, el)| (el.id.as_str(), z))
                    .collect()
            });
            stack.get(frame.id.as_str()).copied()
        };
        // Ours: a locked frame takes nothing, and the oracle lets go of its own unlocked child
        // with the rest (`App.tsx@1118751f:7656-7664`). There such a child hardly exists; here
        // whatever was drawn in a locked scene is one, and a nudge would take it out of the
        // film. So for its own it is as if it were not locked.
        let locked_own = |el: &DrawElement| {
            live_frame(el.frame_id.as_deref())
                .filter(|own| own.locked() && holds(own, at))
                .filter(|own| into.is_none_or(|into| z_of(own) > z_of(into)))
        };
        let lands = |own: Option<&DrawElement>, those: &[&DrawElement]| {
            [own, into]
                .into_iter()
                .flatten()
                .find(|frame| {
                    those
                        .iter()
                        .any(|el| crate::scene::element_overlaps_frame(el, frame))
                })
                .map(|frame| frame.id.clone())
        };

        let part = self.part_of_the_group(hand.editing.as_deref(), &judged);
        let mut frames: HashMap<String, Option<String>> = HashMap::new();
        let mut groups: HashMap<&str, Vec<&DrawElement>> = HashMap::new();
        for element in &judged {
            if part.is_some() {
                let kept = lands(locked_own(element), &[element]);
                frames.insert(element.id.clone(), kept.or_else(|| target.clone()));
            } else if let Some(group) = element.group_ids.last() {
                groups.entry(group).or_default();
            } else {
                frames.insert(element.id.clone(), lands(locked_own(element), &[element]));
            }
        }
        if !groups.is_empty() {
            for element in self.scene.iter_ordered() {
                let group = element.group_ids.last();
                if let Some(members) = group.and_then(|id| groups.get_mut(id.as_str())) {
                    members.push(element);
                }
            }
        }
        for members in groups.into_values() {
            let frame = if members.iter().any(|el| crate::scene::is_frame(el)) {
                None
            } else {
                lands(members.iter().find_map(|el| locked_own(el)), &members)
            };
            // All of it, with what of it a peer holds: a group is in one frame.
            let whole = members
                .into_iter()
                .filter(|el| el.container_id.is_none() && !crate::scene::is_frame(el))
                .filter(|el| el.frame_id.as_deref().is_none_or(|id| !held.contains(id)));
            frames.extend(whole.map(|el| (el.id.clone(), frame.clone())));
        }
        let leaves = part.filter(|_| judged.iter().any(|el| frames[&el.id] != el.frame_id));
        Landing {
            at,
            target,
            frames,
            leaves,
        }
    }

    /// `editing`, the group that was being edited, when what is dragged is a part of it and not a
    /// whole top-level group, which joins or leaves a frame as one with no surgery at all.
    ///
    /// Labels are read in: a label carries its shape's groups and is never what a drag holds,
    /// so a whole labelled group counted its labels as members left behind.
    fn part_of_the_group(&self, editing: Option<&str>, dragged: &[&DrawElement]) -> Option<String> {
        let editing = editing?;
        let top = dragged
            .iter()
            .find(|el| crate::edit::is_in_group(el, editing))
            .and_then(|el| el.group_ids.last())?;
        let ids = dragged.iter().map(|el| el.id.clone()).collect();
        let moved = crate::edit::with_labels(self.scene.iter_ordered(), &ids);
        let whole = self
            .scene
            .iter_ordered()
            .filter(|el| crate::edit::is_in_group(el, top))
            .all(|el| moved.contains(&el.id));
        (!whole).then(|| editing.to_string())
    }

    /// Where what is being dragged would be let go of, once it has been moved.
    pub(super) fn landing(&self) -> Option<&Landing> {
        match &self.interaction {
            Some(Interaction::Move { landing, .. }) => landing.as_ref(),
            _ => None,
        }
    }

    /// Whether `id`, or the shape it is the label of, is being dragged and judged.
    pub(super) fn lands(&self, id: &str) -> bool {
        self.landing().is_some_and(|to| {
            to.frames.contains_key(id)
                || self
                    .scene
                    .get(id)
                    .and_then(|el| el.container_id.as_ref())
                    .is_some_and(|shape| to.frames.contains_key(shape))
        })
    }

    /// Writes where what was dragged is let go of, `last` being where the last move had it.
    /// `None`, a press that never moved, changes nothing.
    ///
    /// Asked again where the pointer is now: a peer may have moved the frame since, or deleted or
    /// locked it. A pointer that has left the board was let go of where it was last seen, and is
    /// asked of the board as it is by then too (`App.tsx@1118751f:7663-7671`, `:11988-11998`).
    ///
    /// What joined a frame goes under it in the stack ([`Self::stack_under_frame`]); what was
    /// its already, or leaves, keeps its place (`frame.ts@1118751f:598-606`).
    pub(super) fn settle_drag(&mut self, last: Option<Landing>, hand: &Hand) {
        let Some(last) = last else {
            return;
        };
        let at = self
            .pointer_at
            .map_or(last.at, |at| self.screen_to_world(at.x, at.y));
        let landing = self.landing_at(at, hand);
        // Before the frames are written: which part leaves was told by the frames it was in.
        if let Some(editing) = &landing.leaves {
            self.leave_the_edited_group(landing.frames.keys().cloned().collect(), editing);
        }
        let mut joined: HashMap<String, HashSet<String>> = HashMap::new();
        for (id, frame) in landing.frames {
            if self.scene.get(&id).is_none_or(|el| el.frame_id == frame) {
                continue;
            }
            if let Some(frame) = &frame {
                joined.entry(frame.clone()).or_default().insert(id.clone());
            }
            self.scene.update(&id, |element| element.frame_id = frame);
        }
        for (frame, ids) in joined {
            self.stack_under_frame(&frame, &ids, &ids);
        }
    }

    /// A line whose point was dragged leaves its frame when it no longer overlaps it, and every
    /// group it was in with it; it joins none (`App.tsx@1118751f:11955-11987`). The rest of the group is
    /// not touched, for a group left with one member is none ([`crate::edit::is_live_group`]).
    ///
    /// Its label leaves the groups too, which is ours: a label carries its shape's
    /// (`edit/group.rs` › `with_labels`), and left behind it kept the group alive as the rest
    /// plus those words.
    pub(super) fn let_go_of_a_line(&mut self, id: &str) {
        let clear = self
            .scene
            .get(id)
            // A press on the point with no drag moved nothing.
            .filter(|line| self.scene.committed(id).is_some() && !line.is_deleted)
            .and_then(|line| Some((line, self.scene.get(line.frame_id.as_deref()?)?)))
            .filter(|(_, frame)| crate::scene::is_frame(frame) && !frame.is_deleted)
            .is_some_and(|(line, frame)| !crate::scene::element_overlaps_frame(line, frame));
        if !clear {
            return;
        }
        let label = self
            .scene
            .get(id)
            .and_then(|line| self.live_label(line))
            .map(|label| label.id.clone());
        self.scene.update(id, |line| {
            line.frame_id = None;
            line.group_ids.clear();
        });
        if let Some(label) = label {
            self.scene.update(&label, |label| label.group_ids.clear());
        }
    }

    /// What `frame` holds once it is drawn or has changed size: what it had and still
    /// reaches ([`crate::scene::kept_by`]), and what it takes in
    /// ([`crate::scene::taken_in_by`]), all of it in one run directly below it
    /// (`replaceAllElementsInFrame`, `frame.ts@1118751f:684-694`, for a drag at
    /// `App.tsx@1118751f:12096-12117`, a typed size at `Stats/Dimension.tsx@1118751f:200-216` and a new
    /// frame at `App.tsx@1118751f:11920-11933`). The run is put back even when nothing joined, which
    /// also mends a child left above its frame.
    ///
    /// A tracing picture is its scene's until it is taken away. Made larger than the scene to
    /// trace one part of it, or put aside, it is still what is traced there.
    pub(super) fn settle_frame(&mut self, frame: &str) {
        let Some(area) = self.scene.get(frame) else {
            return;
        };
        let kept = crate::scene::kept_by(self.scene.iter_ordered(), area);
        let taken = crate::scene::taken_in_by(self.scene.iter_ordered(), area);
        let let_go: Vec<String> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && el.frame_id.as_deref() == Some(frame))
            .filter(|el| !kept.contains(&el.id) && !el.is_underlay())
            .map(|el| el.id.clone())
            .collect();
        for id in let_go {
            self.scene.update(&id, |element| element.frame_id = None);
        }
        for id in &taken {
            self.scene
                .update(id, |element| element.frame_id = Some(frame.to_string()));
        }
        let joined = taken.into_iter().collect();
        self.stack_under_frame(frame, &joined, &[frame.to_string()].into());
    }

    /// A child of `frame` that stayed where it was while the frame moved — someone else holds
    /// it ([`Self::moving_selection`]) — is let go once the frame has gone clear of it, a group
    /// once it is clear of all of it. Left a member of a frame that is elsewhere, it would
    /// jump with that frame's next move. Ours: the oracle has no holds.
    fn let_go_of_who_stayed(&mut self, frame: &str) {
        let Some(area) = self.scene.get(frame) else {
            return;
        };
        let pending = self.scene.pending_ids();
        let children: Vec<&DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && el.frame_id.as_deref() == Some(frame))
            .collect();
        let reached = |el: &DrawElement| {
            crate::scene::element_overlaps_frame(el, area)
                || el.group_ids.last().is_some_and(|group| {
                    children.iter().any(|other| {
                        other.group_ids.last() == Some(group)
                            && crate::scene::element_overlaps_frame(other, area)
                    })
                })
        };
        let left: Vec<String> = children
            .iter()
            .filter(|el| !pending.contains(&el.id) && !el.is_underlay() && !reached(el))
            .map(|el| el.id.clone())
            .collect();
        for id in left {
            self.scene.update(&id, |element| element.frame_id = None);
        }
    }

    /// What the commit in progress created is judged where it lands — drawn, typed,
    /// pasted, duplicated, dropped in — as the oracle gives a new element the frame it
    /// is created in (`createGenericElementOnPointerDown`, `App.tsx@1118751f:10451-10474`; a
    /// paste, `App.duplicate.ts@1118751f:124-135`).
    /// Nothing else judges it: a drag is asked about what it drags alone, so a shape drawn
    /// inside a frame stayed out of it — and was left behind when the frame moved — and a pasted copy kept the
    /// frame of an original it lay far from.
    ///
    /// A frame among them brings what was created with it, wherever that lies
    /// (`bindElementsToFramesAfterDuplication`, `frame.ts@1118751f:50-73`), in the run its copy
    /// was placed in, and adopts nothing it lands on, where a frame *drawn* over work does
    /// ([`Self::settle_frame`]).
    ///
    /// What was made **in** a group that was there is not asked, and neither is that group: a
    /// copy inside an entered group keeps the frame of what it is a copy of
    /// (`actionDuplicateSelection.tsx@1118751f:60-82`, `App.duplicate.ts@1118751f:187-201`), and a
    /// label has none of its own (`App.tsx@1118751f:7060-7112`). Judged with the rest of it, which
    /// may well lie across the frame's edge, either one threw the whole group out.
    ///
    /// Except `given`, whose creator set the frame the oracle gives it
    /// ([`Self::push_history_keeping_frames`]).
    pub(super) fn judge_created_frame_membership(&mut self, given: &[String]) {
        let created: HashSet<String> = self
            .scene
            .pending_ids()
            .into_iter()
            .filter(|id| self.scene.created_since_commit(id) && !given.contains(id))
            .collect();
        if created.is_empty() {
            return;
        }
        // With no frame there is none to join, but one to let go of: what was taken out of
        // another drawing's scene names a frame that is not here.
        if !self.scene.iter_ordered().any(crate::scene::is_frame) {
            for id in &created {
                let names_one = |element: &DrawElement| element.frame_id.is_some();
                if self.scene.get(id).is_some_and(names_one) {
                    self.scene.update(id, |element| element.frame_id = None);
                }
            }
            return;
        }
        let standing: HashSet<&String> = self
            .scene
            .iter_ordered()
            .filter(|el| !self.scene.created_since_commit(&el.id))
            .filter_map(|el| el.group_ids.last())
            .collect();
        let owners = crate::scene::frame::FrameOwners::new(self.scene.iter_ordered());
        let mut changes: Vec<(String, Option<String>)> = Vec::new();
        for element in self.scene.iter_ordered() {
            if !created.contains(&element.id)
                || element.is_deleted
                || crate::scene::is_frame(element)
                || element
                    .group_ids
                    .last()
                    .is_some_and(|id| standing.contains(id))
            {
                continue;
            }
            if element
                .frame_id
                .as_ref()
                .is_some_and(|frame| created.contains(frame))
            {
                continue;
            }
            let owner = owners.of(element);
            if owner != element.frame_id {
                changes.push((element.id.clone(), owner));
            }
        }
        // Stamped by the commit, as every change is (`stamp.rs`) — so one created here
        // keeps the stamp it was created with.
        let mut joined: Vec<(String, HashSet<String>)> = Vec::new();
        for (id, frame_id) in changes {
            if let Some(frame) = &frame_id {
                match joined.iter_mut().find(|(f, _)| f == frame) {
                    Some((_, ids)) => {
                        ids.insert(id.clone());
                    }
                    None => joined.push((frame.clone(), [id.clone()].into())),
                }
            }
            self.scene
                .update(&id, |element| element.frame_id = frame_id);
        }
        for (frame, ids) in joined {
            self.stack_under_frame(&frame, &ids, &created);
        }
    }

    /// What joined `frame` goes directly below it, as the oracle keeps a frame's children
    /// in one run under it: a new element is inserted there (`insertNewElements`,
    /// `App.tsx@1118751f:7754-7782`), and one dragged in, pasted in or taken in by a new
    /// frame is moved there (`addElementsToFrame`, `packages/element/src/frame.ts@1118751f:
    /// 538-635`). Drawn, pasted or dragged in, a shape used to stay on top of the board,
    /// above the frame it belonged to.
    ///
    /// The run is what joined, with what the gesture carried of the frame's — a selection
    /// dragged in partly from inside goes together, in its own order, since the oracle
    /// adds the selected elements that are in the frame (`App.tsx@1118751f:12046-12059`)
    /// and reorders whenever they do not all share it already (`getCommonFrameId`,
    /// `frame.ts@1118751f:503-519`). A member the commit only re-routed, an arrow bound to
    /// what was dragged, keeps its place. When the frame itself was drawn, resized or
    /// moved, the run is every member: the children it had, in their order, then what it
    /// took in (`replaceAllElementsInFrame`, `:684-694`, over `getElementsInResizingFrame`,
    /// `:283-377`, which lists loose newcomers before grouped ones where these keep the
    /// stack's order). Each shape takes its label, directly above it (`:578-582`).
    ///
    /// Directly below the frame, or directly above its highest member when one sits above
    /// it (`getFrameChildrenInsertionIndex`, `frame.ts@1118751f:521-536`). A label counts
    /// with its shape's frame, since here only the shape carries it.
    pub(super) fn stack_under_frame(
        &mut self,
        frame: &str,
        joined: &HashSet<String>,
        touched: &HashSet<String>,
    ) {
        let whole = touched.contains(frame);
        let carried = if whole {
            HashSet::new()
        } else {
            self.moving_selection()
        };
        let members = self
            .scene
            .iter_ordered()
            .filter(|el| el.container_id.is_none() && el.frame_id.as_deref() == Some(frame));
        let run: Vec<&DrawElement> = if whole {
            let (newcomers, had): (Vec<_>, Vec<_>) =
                members.partition(|el| joined.contains(&el.id));
            had.into_iter().chain(newcomers).collect()
        } else {
            members
                .filter(|el| joined.contains(&el.id) || carried.contains(&el.id))
                .collect()
        };
        let mut block: Vec<String> = Vec::new();
        for element in run {
            block.push(element.id.clone());
            let label = element.bound_text_id.as_ref().filter(|label| {
                self.scene.get(label).is_some_and(|text| {
                    !text.is_deleted && text.container_id.as_deref() == Some(&element.id)
                })
            });
            block.extend(label.cloned());
        }
        let anchor = {
            let moving: HashSet<&str> = block.iter().map(String::as_str).collect();
            self.scene
                .iter_ordered()
                .rev()
                .filter(|el| !moving.contains(el.id.as_str()))
                .find_map(|el| {
                    if el.id == frame {
                        return Some((el.id.clone(), false));
                    }
                    let shape = match &el.container_id {
                        Some(container) => self.scene.get(container),
                        None => Some(el),
                    };
                    shape
                        .is_some_and(|shape| shape.frame_id.as_deref() == Some(frame))
                        .then(|| (el.id.clone(), true))
                })
        };
        match anchor {
            Some((child, true)) => self.scene.place_above(&block, &child),
            Some((frame, false)) => self.scene.place_below(&block, &frame),
            None => {}
        }
    }

    /// Part of the group being edited, `part`, dragged into a frame or out of one leaves that
    /// group: `updateGroupIdsAfterEditingGroup` (`App.tsx@1118751f:11999-12069`), through
    /// [`crate::edit::leave_edited_group`]. The oracle takes a part out that is moved inside its
    /// own frame as well; here it stays, or a group in a frame could not be edited.
    ///
    /// The part goes with its labels: read without them a label stayed in the group its shape
    /// left, keeping that group alive as the rest plus those words. The oracle hands its surgery
    /// the selection without bound text (`App.tsx@1118751f:12009`) and has that.
    ///
    /// What a peer holds is theirs, as it is to `group_selection`: a member left behind
    /// under their hands keeps the group id rather than be rewritten and restamped, and a
    /// group of one is no group ([`crate::edit::is_live_group`]).
    fn leave_the_edited_group(&mut self, part: HashSet<String>, editing: &str) {
        let part = crate::edit::with_labels(self.scene.iter_ordered(), &part);
        let mut left = crate::edit::leave_edited_group(self.scene.iter_ordered(), &part, editing);
        left.retain(|el| !self.held.contains_key(&el.id));
        for element in left {
            self.scene.put(element);
        }
        self.editing_group_id = None;
    }
}

/// Whether `at` is in the box of `frame`, its edges included (`isCursorInFrame`,
/// `frame.ts@1118751f:160-175`).
fn holds(frame: &DrawElement, at: Point) -> bool {
    let area = crate::scene::element_rotated_bounds(frame);
    (area.min_x..=area.max_x).contains(&at.x) && (area.min_y..=area.max_y).contains(&at.y)
}
