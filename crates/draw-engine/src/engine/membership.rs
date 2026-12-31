//! Which frame an element is in, settled when something changes: the engine's half of
//! `scene/frame.rs`, which only answers questions of geometry.

use crate::engine::DrawEngine;

impl DrawEngine {
    /// Re-derive which frame owns what this commit touched.
    ///
    /// Derived rather than remembered, from where things are. What the commit changed —
    /// and every member of a group it changed, since a group is judged by its whole box
    /// — is judged again; a frame among them (moved, resized, drawn) judges the whole
    /// board, since a frame that grew or went elsewhere can take in or let go of
    /// anything. Nothing else is touched: re-judged by a click somewhere else, stale
    /// membership anywhere on the board was rewritten, stamped and sent as part of an
    /// edit that had nothing to do with it — and undone with it.
    pub(crate) fn refresh_frame_membership(&mut self) {
        let touched = self.scene.pending_ids();
        let everything = touched
            .iter()
            .any(|id| self.scene.get(id).is_some_and(crate::scene::is_frame));
        self.judge_frame_membership(&touched, everything);
    }

    /// What the commit in progress created is judged where it lands — drawn, typed,
    /// pasted, duplicated, dropped in — as the oracle gives a new element the frame it
    /// is created in (`createGenericElementOnPointerDown`, `App.tsx@1118751f:10451-10474`; a
    /// paste, `App.duplicate.ts@1118751f:124-135`). Nothing else judges it: membership is
    /// re-judged only for what a commit touches, so a shape drawn inside a frame stayed
    /// out of it — and was left behind when the frame moved — and a pasted copy kept the
    /// frame of an original it lay far from.
    ///
    /// A frame among them takes in only what was created with it: a pasted or duplicated
    /// frame adopts nothing it lands on, where a frame *drawn* over work does
    /// (`pointer_end.rs` › `end_draft`). Judged as a moved frame is, the whole board over, a frame
    /// duplicated a few units over its original took the original's children.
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
        if !created.is_empty() {
            self.judge_frame_membership(&created, false);
        }
    }

    /// Settles membership for `touched` and the members of their groups — or for every
    /// element, when `everything`.
    fn judge_frame_membership(
        &mut self,
        touched: &std::collections::HashSet<String>,
        everything: bool,
    ) {
        if !self.scene.iter_ordered().any(crate::scene::is_frame) {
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
            if !everything
                && !touched.contains(&element.id)
                && !element.group_ids.iter().any(|id| groups.contains(id))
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
        // A frame resized puts its children back in one run below it even when none joined:
        // the oracle takes them all out and adds them back on every resize
        // (`App.tsx@1118751f:12097-12117`), which also mends a child left above its frame.
        // Not a frame moved: a drag adds only what it carried (`:12040-12059`).
        let resized: Vec<String> = touched
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| crate::scene::is_frame(el))
            .filter(|el| {
                matches!(self.scene.committed(&el.id), Some(Some(before))
                    if before.width != el.width || before.height != el.height)
            })
            .map(|el| el.id.clone())
            .collect();
        for frame in resized {
            if !joined.iter().any(|(f, _)| *f == frame) {
                joined.push((frame, std::collections::HashSet::new()));
            }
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
