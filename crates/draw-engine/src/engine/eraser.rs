//! The eraser: mark what the sweep touches, delete it on release.
//!
//! Excalidraw's, in two stages (`eraser/index.ts`, `App.tsx@1118751f:12162-12188`). While the
//! button is down, everything the stroke touches is **marked** and drawn at a fifth of its
//! opacity (`ELEMENT_READY_TO_ERASE_OPACITY`) — the document itself untouched. Releasing
//! deletes all of it as one step; Escape lets it all go. Sweeping back over marked
//! elements with Alt held un-marks them.
//!
//! This lived in the web host, and it was wrong in two ways. It asked the engine for the
//! element under each sample — the topmost one — so a stack of copies made with Ctrl+D
//! lost one copy per pass: the top copy, once marked, went on answering every sample
//! and the ones beneath were never reached. And it did the fading by rewriting each
//! element's opacity as if a peer had sent it, which undo then took for the element's
//! real state. Here the marking is session state beside the scene, like the selection,
//! and the fade exists only in the painter.

use std::collections::HashSet;

use crate::camera::Point;
use crate::engine::frame::Sight;
use crate::engine::DrawEngine;
use crate::scene::DrawElement;

/// What a sweep of the eraser does to what it touches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EraserMode {
    /// Takes every element it touches, whole. Excalidraw's eraser, and the default.
    #[default]
    Object,
    /// Takes only what is under the ring, and leaves the rest as pieces. See `cut.rs`.
    Cut,
    /// Takes the stretch of a stroke between the crossings either side of where it was
    /// touched: the overhang past a junction, the span between two. See `cut.rs`,
    /// `trim_along`.
    Trim,
}

/// The narrowest the eraser gets, as a diameter in screen pixels.
pub const ERASER_SIZE_MIN: f64 = 8.0;
/// The widest.
pub const ERASER_SIZE_MAX: f64 = 192.0;
/// What it is until someone changes it: twice the hit tolerance every tool shares, so the
/// eraser nobody has touched reaches exactly as far as it did before it had a size.
pub const ERASER_SIZE_DEFAULT: f64 = 2.0 * super::COLLISION_PX;

impl DrawEngine {
    /// Sets how wide the eraser is — a diameter in screen pixels, clamped to
    /// [`ERASER_SIZE_MIN`]..[`ERASER_SIZE_MAX`] — and answers with what it kept, so a
    /// host shows and stores the engine's number rather than the one it asked for.
    /// Anything that is not a number changes nothing.
    ///
    /// Session state, like the tool: a size is how one person likes to work, not part of
    /// the drawing, so it is in no scene, no history and no save.
    pub fn set_eraser_size(&mut self, size: f64) -> f64 {
        if size.is_finite() {
            let size = size.clamp(ERASER_SIZE_MIN, ERASER_SIZE_MAX);
            if (size - self.eraser_size_px).abs() > f64::EPSILON {
                self.eraser_size_px = size;
                self.redraw_eraser_ring();
            }
        }
        self.eraser_size_px
    }

    /// How wide the eraser is: a diameter in screen pixels.
    pub fn eraser_size(&self) -> f64 {
        self.eraser_size_px
    }

    /// Sets what a sweep does, and answers with the mode kept. Session state, like the
    /// size. A sweep already in progress finishes in the mode it began in.
    pub fn set_eraser_mode(&mut self, mode: EraserMode) -> EraserMode {
        self.eraser_mode = mode;
        self.eraser_mode
    }

    pub fn eraser_mode(&self) -> EraserMode {
        self.eraser_mode
    }

    /// How far from the pointer the eraser takes things, in world units: half its size,
    /// through the camera. A size is a width on the glass, so the reach in the world
    /// grows as the board is zoomed out — exactly as the fixed tolerance it replaces did.
    pub(crate) fn eraser_reach(&self) -> f64 {
        self.eraser_size_px / 2.0 / self.camera.scale
    }

    /// The ring drawn at the pointer: its centre and radius in **screen** pixels, or
    /// `None` unless the eraser is out and the pointer is on the canvas.
    ///
    /// The radius is [`Self::eraser_reach`] before the camera, the same number the sweep
    /// tests with: the ring is the reach, not a picture of one.
    pub(crate) fn eraser_ring(&self) -> Option<(Point, f64)> {
        if self.tool != crate::interaction::DrawTool::Eraser {
            return None;
        }
        self.pointer_at.map(|at| (at, self.eraser_size_px / 2.0))
    }

    /// The pointer is at `(sx, sy)` on the canvas — pressed, dragged or only resting.
    pub(crate) fn track_pointer(&mut self, sx: f64, sy: f64) {
        let at = Some(Point { x: sx, y: sy });
        if self.pointer_at != at {
            self.pointer_at = at;
            self.redraw_eraser_ring();
        }
    }

    /// The pointer left the canvas.
    pub(crate) fn forget_pointer(&mut self) {
        // Asked for before the point is dropped: with it gone there is no ring to redraw,
        // and the one on the canvas would stay.
        self.redraw_eraser_ring();
        self.pointer_at = None;
    }

    /// Asks for a frame when the ring is on screen and has moved or changed size. With
    /// any other tool out it asks for nothing: every tool reports where the pointer is,
    /// and a frame per hover for a ring nobody draws would be a frame wasted.
    pub(crate) fn redraw_eraser_ring(&mut self) {
        if self.eraser_ring().is_some() {
            self.request_draw();
        }
    }

    /// Marks — or with Alt held, un-marks — everything the sweep from `from` to `to`
    /// touches.
    ///
    /// **Every** element it touches, not the topmost: a stack of identical copies is many
    /// elements under one point, and one sweep takes them all. A zero-length sweep is a
    /// click, and marks everything under the point, as Excalidraw's does.
    ///
    /// **Nothing nobody sees.** What a frame cuts off is out of a sweep's reach as it is out
    /// of a press's ([`Self::element_at`]). Ours: the oracle's sweep asks only whether a thing
    /// is locked (`eraser/index.ts@1118751f:101-103`), and over bare paper past a frame's edge it
    /// deletes what the frame hides there.
    pub(crate) fn mark_along(&mut self, from: Point, to: Point) {
        let tolerance = self.eraser_reach();
        let sight = self.sight();
        let touched: Vec<String> = self
            .scene
            .iter_ordered()
            // Not what someone else holds: erasing a shape a colleague is moving only for
            // their next edit to bring it back is correct by the merge rule, and nothing
            // like what either of them meant.
            .filter(|el| {
                !self.untouchable(el)
                    && crate::segment_hits_element(el, from, to, tolerance)
                    && self.hits_in_sight(el, from, to, tolerance, &sight)
            })
            .map(|el| el.id.clone())
            .collect();
        if touched.is_empty() {
            return;
        }

        let restore = self.alt_held;
        // Only what would change: restoring what is not marked, or marking what already
        // is, does nothing.
        let seeds: Vec<String> = touched
            .into_iter()
            .filter(|id| restore == self.erasing.contains(id))
            .collect();
        if seeds.is_empty() {
            return;
        }
        let mut changed = false;
        for member in self.erased_with(&seeds) {
            changed |= if restore {
                self.erasing.remove(&member)
            } else {
                self.erasing.insert(member)
            };
        }
        if changed {
            self.erasing_revision = self.erasing_revision.wrapping_add(1);
            self.request_draw();
        }
    }

    /// Whether a sweep that touches `element` touches it where it is painted: cut off as the
    /// painter cuts it ([`Self::frame_hiding`]), or not at all. `sight` is read once for
    /// a sweep ([`Self::sight`]).
    pub(super) fn hits_in_sight<'a>(
        &'a self,
        element: &DrawElement,
        from: Point,
        to: Point,
        reach: f64,
        sight: &Sight<'a>,
    ) -> bool {
        self.frame_hiding(element, false, sight)
            .is_none_or(|frame| {
                let clip = crate::scene::frame_clip_bounds(frame);
                crate::scene::geometry::segment_hits_clipped(element, from, to, reach, &clip)
            })
    }

    /// What goes with the elements touched: each one's whole outermost group, everything
    /// a touched frame holds, and a container with its label either way round — as
    /// `updateElementsToBeErased` and `eraseElements` take them. A group is one thing, a
    /// frame is what its contents live in, and a label left behind is debris pinned to a
    /// shape that is gone.
    ///
    /// One pass over the scene for all of them, not one per group: a sweep through a
    /// pile of grouped copies touches every group at once, and a scan per group made one
    /// pointer move cost the square of the board.
    fn erased_with(&self, seeds: &[String]) -> HashSet<String> {
        let touched: Vec<&DrawElement> = seeds.iter().filter_map(|id| self.scene.get(id)).collect();
        let groups: HashSet<&str> = touched
            .iter()
            .filter_map(|el| el.group_ids.last().map(String::as_str))
            .collect();
        let frames: HashSet<&str> = touched
            .iter()
            .filter(|el| crate::scene::is_frame(el))
            .map(|el| el.id.as_str())
            .collect();

        let mut members: HashSet<String> = seeds.iter().cloned().collect();
        if !groups.is_empty() || !frames.is_empty() {
            for el in self.scene.iter_ordered() {
                let grouped = el.group_ids.iter().any(|g| groups.contains(g.as_str()));
                let framed = el
                    .frame_id
                    .as_deref()
                    .is_some_and(|frame| frames.contains(frame));
                if grouped || framed {
                    members.insert(el.id.clone());
                }
            }
        }
        // Labels last, so a frame's shapes bring theirs: a label carries no frame of its
        // own, only its container.
        let partners: Vec<String> = members
            .iter()
            .filter_map(|member| self.scene.get(member))
            .flat_map(|el| [el.bound_text_id.clone(), el.container_id.clone()])
            .flatten()
            .collect();
        members.extend(partners);
        members
    }

    /// Deletes everything marked, as one step, and clears the marks.
    ///
    /// Also what a marked frame holds, as Excalidraw's `eraseElements` takes it; and an
    /// arrow that stays is let go of a shape that does not, so it does not go on naming
    /// an element nobody can see. That release is part of the same step, so undo binds
    /// it again.
    pub(super) fn erase_marked(&mut self) {
        let marked = std::mem::take(&mut self.erasing);
        self.erasing_revision = self.erasing_revision.wrapping_add(1);
        if marked.is_empty() {
            self.request_draw();
            return;
        }

        // What a marked frame holds was marked with it; taken again here, with every
        // label of what is going, so nothing marked while a peer's patch moved things
        // around is left behind as an orphan.
        let mut doomed = marked.clone();
        for id in &marked {
            if self.scene.get(id).is_some_and(crate::scene::is_frame) {
                doomed.extend(crate::scene::frame_children(self.scene.iter_ordered(), id));
            }
        }
        let labels: Vec<String> = doomed
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter_map(|el| el.bound_text_id.clone())
            .collect();
        doomed.extend(labels);
        // A tracing picture goes with its scene, and not out of somebody else's hand.
        doomed.retain(|id| !(self.is_held(id) && self.is_live_underlay(id)));
        crate::scene::binding::release_bindings_to_removed(&mut self.scene, &doomed);

        let now = self.now_ms;
        let mut selection_changed = false;
        for id in &doomed {
            if self.scene.get(id).is_some_and(|el| !el.is_deleted) {
                self.scene.remove(id, now);
                selection_changed |= self.selected_ids.remove(id);
            }
        }
        if selection_changed {
            self.revalidate_editing();
            self.events.selection = Some(self.get_selection());
        }
        self.push_history();
        self.request_draw();
    }

    /// Lets go of every mark without deleting anything — Escape, or a gesture that ends
    /// some other way.
    pub(super) fn clear_erasing(&mut self) {
        if !self.erasing.is_empty() {
            self.erasing.clear();
            self.erasing_revision = self.erasing_revision.wrapping_add(1);
            self.request_draw();
        }
    }

    /// Ends a sweep without deleting anything: drops the gesture and lets its marks go.
    /// For leaving the eraser by any route, as Excalidraw's `endPath` on a tool change.
    pub(super) fn abandon_sweep(&mut self) {
        if matches!(self.interaction, Some(super::Interaction::Erase { .. })) {
            self.interaction = None;
        }
        self.clear_erasing();
        self.clear_cutting();
    }

    /// What the sweep in progress has marked, sorted. Empty between sweeps.
    pub fn marked_for_erasure(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.erasing.iter().cloned().collect();
        ids.sort();
        ids
    }

    /// Alt, as held during the current pointer move.
    ///
    /// Only the eraser reads it: sweeping back over marked elements with Alt held
    /// un-marks them, as in Excalidraw. Set by the host before each move rather than
    /// passed to `move_pointer`, which a hundred call sites use without it.
    pub fn set_alt_held(&mut self, held: bool) {
        // Alt also takes off the midpoint a binding would snap to.
        let marked = self.binding_midpoint();
        self.alt_held = held;
        if marked != self.binding_midpoint() {
            self.request_draw();
        }
    }
}
