//! Which frame an element is in, settled when something changes: the engine's half of
//! `scene/frame.rs`, which only answers questions of geometry.

use crate::engine::DrawEngine;

impl DrawEngine {
    /// Settles which frame holds what this commit touched.
    ///
    /// A frame that changed size settles what it holds itself ([`Self::settle_frame`]).
    /// What else the commit changed — and every member of a group it changed, since a group
    /// is judged by its whole box — is judged by where it is, but not the children of a
    /// frame that changed: they went with it, and it judges none of them
    /// (`App.tsx@1118751f:10915-10925`). Nothing else is touched: a frame drawn, moved or resized
    /// used to have the whole board judged, and each time every other frame let go of what
    /// crossed its edge.
    pub(crate) fn refresh_frame_membership(&mut self) {
        let touched = self.scene.pending_ids();
        let (resized, moved): (Vec<_>, Vec<_>) = touched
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
        let went = |frame: &str| resized.iter().chain(&moved).any(|(id, _)| id == frame);
        self.judge_frame_membership(&touched, went);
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
        let children: Vec<&crate::scene::DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && el.frame_id.as_deref() == Some(frame))
            .collect();
        let reached = |el: &crate::scene::DrawElement| {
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
    /// paste, `App.duplicate.ts@1118751f:124-135`). Nothing else judges it: membership is
    /// re-judged only for what a commit touches, so a shape drawn inside a frame stayed
    /// out of it — and was left behind when the frame moved — and a pasted copy kept the
    /// frame of an original it lay far from.
    ///
    /// A frame among them brings what was created with it, wherever that lies
    /// (`bindElementsToFramesAfterDuplication`, `frame.ts@1118751f:50-73`), in the run its copy
    /// was placed in, and adopts nothing it lands on, where a frame *drawn* over work does
    /// ([`Self::settle_frame`]).
    ///
    /// Except `given`, whose creator set the frame the oracle gives it
    /// ([`Self::push_history_keeping_frames`]).
    pub(super) fn judge_created_frame_membership(&mut self, given: &[String]) {
        let created: std::collections::HashSet<String> = self
            .scene
            .pending_ids()
            .into_iter()
            .filter(|id| self.scene.created_since_commit(id) && !given.contains(id))
            .collect();
        let came_with = |frame: &str| created.contains(frame);
        self.judge_frame_membership(&created, came_with);
    }

    /// Settles membership for `touched` and the members of their groups, by where they are —
    /// but for the children of a frame that `carried` them here.
    fn judge_frame_membership(
        &mut self,
        touched: &std::collections::HashSet<String>,
        carried: impl Fn(&str) -> bool,
    ) {
        if touched.is_empty() || !self.scene.iter_ordered().any(crate::scene::is_frame) {
            return;
        }
        let groups: std::collections::HashSet<&String> = touched
            .iter()
            .filter_map(|id| self.scene.get(id))
            .flat_map(|el| el.group_ids.iter())
            .collect();
        let owners = crate::scene::frame::FrameOwners::new(self.scene.iter_ordered());
        let mut changes: Vec<(String, Option<String>)> = Vec::new();
        for element in self.scene.iter_ordered() {
            if element.is_deleted || crate::scene::is_frame(element) {
                continue;
            }
            // A tracing picture is its scene's until it is taken away. Made larger than the
            // scene to trace one part of it, it lies wholly within nothing, and judged so it
            // would be in no scene's rows. One that has just come is judged where it landed.
            if element.is_underlay()
                && !self.scene.created_since_commit(&element.id)
                && element
                    .frame_id
                    .as_deref()
                    .and_then(|id| self.scene.get(id))
                    .is_some_and(|frame| !frame.is_deleted && crate::scene::is_frame(frame))
            {
                continue;
            }
            if !touched.contains(&element.id)
                && !element.group_ids.iter().any(|id| groups.contains(id))
            {
                continue;
            }
            if element.frame_id.as_deref().is_some_and(&carried) {
                continue;
            }
            let owner = owners.of(element);
            if owner != element.frame_id {
                changes.push((element.id.clone(), owner));
            }
        }
        // Stamped by the commit, as every change is (`stamp.rs`) — so one created here
        // keeps the stamp it was created with.
        let mut joined: Vec<(String, std::collections::HashSet<String>)> = Vec::new();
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
            self.stack_under_frame(&frame, &ids, touched);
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
        joined: &std::collections::HashSet<String>,
        touched: &std::collections::HashSet<String>,
    ) {
        let whole = touched.contains(frame);
        let carried = if whole {
            std::collections::HashSet::new()
        } else {
            self.moving_selection()
        };
        let members = self
            .scene
            .iter_ordered()
            .filter(|el| el.container_id.is_none() && el.frame_id.as_deref() == Some(frame));
        let run: Vec<&crate::scene::DrawElement> = if whole {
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
            let moving: std::collections::HashSet<&str> =
                block.iter().map(String::as_str).collect();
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

    /// Part of the edited group dragged into a frame, or out of one, leaves the group:
    /// `updateGroupIdsAfterEditingGroup` (`App.tsx@1118751f:11949-12075`), through
    /// [`crate::edit::leave_edited_group`].
    ///
    /// Judged as membership always is here, by where the dragged part lies — the oracle
    /// asks which frame is under the pointer — and only when the part is not a whole
    /// top-level group, which joins or leaves a frame whole with no surgery at all.
    ///
    /// The part goes with its labels. A label carries its shape's groups and is never
    /// what a drag holds, so read without them it stayed in the group its shape left —
    /// keeping that group alive as the rest plus those words — and a whole labelled group
    /// counted its labels as members left behind. The oracle hands its surgery the
    /// selection without bound text (`App.tsx@1118751f:12009`) and shares the first half of that.
    ///
    /// What a peer holds is theirs, as it is to `group_selection`: a member left behind
    /// under their hands keeps the group id rather than be rewritten and restamped, and a
    /// group of one is no group ([`crate::edit::is_live_group`]).
    pub(super) fn leave_edited_group_across_a_frame(&mut self, moved: &[String]) {
        let Some(editing) = self.editing_group_id.clone() else {
            return;
        };
        let moved =
            crate::edit::with_labels(self.scene.iter_ordered(), &moved.iter().cloned().collect());
        let pending = self.scene.pending_ids();
        let part: Vec<&crate::scene::DrawElement> = moved
            .iter()
            .filter(|id| pending.contains(*id))
            .filter_map(|id| self.scene.get(id))
            .filter(|el| el.container_id.is_none() && crate::edit::is_in_group(el, &editing))
            .collect();
        let Some(top) = part.first().and_then(|el| el.group_ids.last()) else {
            return;
        };
        let whole = self
            .scene
            .iter_ordered()
            .filter(|el| crate::edit::is_in_group(el, top))
            .all(|el| moved.contains(&el.id));
        if whole || part.iter().any(|el| crate::scene::is_frame(el)) {
            return;
        }
        let Some(judged) = part
            .iter()
            .map(|el| crate::scene::element_rotated_bounds(el))
            .reduce(crate::scene::frame::union)
        else {
            return;
        };
        let target =
            crate::scene::frame::FrameOwners::new(self.scene.iter_ordered()).of_bounds(judged);
        if part.iter().all(|el| el.frame_id == target) {
            return;
        }
        let mut left = crate::edit::leave_edited_group(self.scene.iter_ordered(), &moved, &editing);
        left.retain(|el| !self.held.contains_key(&el.id));
        for element in left {
            self.scene.put(element);
        }
        self.editing_group_id = None;
    }
}
