//! A structured view of what the engine is doing, for an agent or a human to inspect.
//!
//! # Why this exists
//!
//! The scene, geometry, hit testing and selection all live in Rust compiled to WASM.
//! None of it is reachable from the DOM, so anyone debugging this editor from outside —
//! a person in devtools, or an agent driving a browser — has had to infer state from
//! pixels. Inferring "that is probably a rectangle" from a screenshot is not engineering,
//! and a screenshot cannot answer the questions that actually matter: which element is
//! selected, what the camera is, how many elements were drawn, whether the shape cache is
//! being hit.
//!
//! So the engine says what it knows, in one call.
//!
//! # What is here and what is not
//!
//! Everything in [`DebugState`] is state the engine **already holds** — no work is done to
//! produce it and nothing is cached for it. Timings live in the WASM layer instead
//! ([`crate::wasm`]), because a frame is only visible from the frame loop, and clocks
//! belong to the host rather than to a runtime-agnostic core.
//!
//! Three things a debugger usually wants are deliberately absent, and their absence is
//! itself worth recording:
//!
//! - **Dirty regions.** There are none. `take_dirty` is a boolean and the whole canvas
//!   repaints, so "half the screen updated" is not a failure this architecture can have.
//! - **Allocation counts.** Not observable from inside WASM without an allocator shim,
//!   which would cost more than it tells.
//! - **State-update counts.** There is no reconciler to count. [`DebugScene::revision`] is
//!   the closest true analogue: it changes when the scene does.

use serde::Serialize;

use crate::engine::{DrawEngine, Interaction};

/// Which points of which line or arrow are held, as [`DebugState::selected_points`]
/// reports it. Split out so the debug view does not hand out the engine's own state
/// object, and so the JSON keeps the two names the oracle has — the element, and the
/// indices on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedPointsDebug {
    pub element_id: String,
    /// Sorted and without duplicates, as `normalizeSelectedPoints` keeps them
    /// (`linearElementEditor.ts@1118751f:2373`).
    pub indices: Vec<usize>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugState {
    pub scene: DebugScene,
    pub viewport: DebugViewport,
    pub interaction: DebugInteraction,
    pub show: DebugShow,
}

/// What a played picture costs to work out (`engine/seen.rs`): counts, so what says a film
/// keeps its pace does not depend on the machine it is asked on.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugShow {
    pub playing: bool,
    /// How many things of a show the last picture has the place of. None at rest.
    pub things_worked_out: usize,
    /// Of how many scenes: the ones that can be seen, and what carries them.
    pub scenes_worked_out: usize,
    /// How many times anything was worked out, since the board was opened. Once a picture.
    pub times_worked_out: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugScene {
    /// Live elements. Tombstones are excluded, because they are a synchronisation
    /// detail rather than something anyone drew.
    pub element_count: usize,
    pub deleted_count: usize,
    pub selected_count: usize,
    pub selected_ids: Vec<String>,
    /// Changes whenever the scene does. The nearest thing here to "state updates" in a
    /// framework that has them.
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugViewport {
    pub x: f64,
    pub y: f64,
    /// The camera scale. 1.0 is 100%.
    pub zoom: f64,
    /// CSS pixels. The backing store is this times `dpr`, and a factor-of-two error
    /// between the two is always a device-pixel-ratio mistake.
    pub width: f64,
    pub height: f64,
    pub dpr: f64,
    /// World-space rectangle currently on screen — what culling keeps.
    pub visible_world: [f64; 4],
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugInteraction {
    pub tool: String,
    pub tool_locked: bool,
    /// The gesture in progress, by name, or `null` between gestures.
    pub kind: Option<&'static str>,
    pub dragging: bool,
    pub resizing: bool,
    /// The linear element being placed point by point, if one is.
    pub placing_linear: Option<String>,
    /// The linear element whose points are on offer.
    pub editing_linear: Option<String>,
    /// Which of that element's points are held, and which element they belong to.
    ///
    /// The oracle's `selectedLinearElement.selectedPointsIndices` reached through its
    /// `elementId` (`linearElementEditor.ts@1118751f:196-197`). `null` for "no point is
    /// held", which is **not** the same as holding none of an empty list — the delete
    /// action's first branch turns on exactly that difference
    /// (`actionDeleteSelected.tsx@1118751f:229-231`), so a debug view that flattened it
    /// to `[]` would hide the one state that matters most.
    pub selected_points: Option<SelectedPointsDebug>,
    /// The group that has been stepped into, if any. Session state, never serialized:
    /// which level you are looking at is a property of your view, not of the drawing.
    pub editing_group_id: Option<String>,
    /// Whether a move snaps to other elements. Off by default, and the first thing to
    /// check when a drag lands a few pixels from where the pointer let go.
    pub objects_snap: bool,
    /// What the eraser sweep in progress has marked, sorted. Empty between sweeps.
    pub marked_for_erasure: Vec<String>,
    /// How wide the eraser is: a diameter in screen pixels.
    pub eraser_size: f64,
    /// Whether a sweep takes elements whole (`object`) or only what is under the ring
    /// (`cut`).
    pub eraser_mode: crate::engine::EraserMode,
    /// What the cut in progress has left of each element it touched. Empty between
    /// sweeps, and in Object mode.
    pub cut_preview: Vec<CutPreviewDebug>,
    /// How many times the sweep in progress could not carve an area and left it as it
    /// was. A sweep across a fill that seems to skip a stretch is this.
    pub carves_refused: usize,
    /// The eraser's ring as it is painted, `[x, y, radius]` in screen pixels, or `null`
    /// when there is none: another tool, or the pointer off the canvas.
    pub eraser_ring: Option<[f64; 3]>,
}

/// One element the eraser is cutting: how many pieces are left of it, and how many points
/// those pieces have between them. No pieces is an element the sweep has taken whole.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutPreviewDebug {
    pub id: String,
    pub pieces: usize,
    pub points: usize,
}

/// The name of a gesture, for a human reading a snapshot.
///
/// A plain `&'static str` rather than the enum: the variants carry gesture state that is
/// meaningless outside the engine, and a debugger wants to know *which* gesture, not its
/// contents.
fn interaction_kind(interaction: &Interaction) -> &'static str {
    match interaction {
        Interaction::Draft { .. } => "draft",
        Interaction::TextDraft { .. } => "text-draft",
        Interaction::Linear { .. } => "linear",
        Interaction::MultiLinearPress => "multi-linear-press",
        Interaction::Freedraw { .. } => "freedraw",
        Interaction::Erase { .. } => "erase",
        Interaction::Pan { .. } => "pan",
        Interaction::SecondaryPan => "secondary-pan",
        Interaction::Move { .. } => "move",
        Interaction::Resize { .. } => "resize",
        Interaction::Rotate { .. } => "rotate",
        Interaction::ResizeGroup { .. } => "resize-group",
        Interaction::RotateGroup { .. } => "rotate-group",
        Interaction::LinearPoint { .. } => "linear-point",
        Interaction::LabelDrag { .. } => "label-drag",
        Interaction::Lasso { .. } => "lasso",
        Interaction::Laser => "laser",
        Interaction::Marquee { .. } => "marquee",
        Interaction::PointBox { .. } => "point-box",
        Interaction::CornerRadius { .. } => "corner-radius",
    }
}

impl DrawEngine {
    /// Everything the engine knows about its own state, in one call.
    ///
    /// Cheap enough to poll: one scene walk for the counts, and nothing else. Nothing is
    /// computed that is not already held.
    pub fn debug_state(&self) -> DebugState {
        // `iter_ordered` already excludes tombstones, so the difference is the dead.
        let element_count = self.scene.iter_ordered().count();
        let deleted_count = self.scene.total_len().saturating_sub(element_count);

        let view = crate::visible_world_rect(self.camera, self.width, self.height);
        let kind = self.interaction.as_ref().map(interaction_kind);
        let (things_worked_out, scenes_worked_out, times_worked_out) = self.seen.counts();

        DebugState {
            scene: DebugScene {
                element_count,
                deleted_count,
                selected_count: self.selected_ids.len(),
                selected_ids: {
                    // Sorted, so two snapshots of the same selection compare equal. A
                    // HashSet's order is not stable between runs and would make every
                    // differential comparison fail for no reason.
                    let mut ids: Vec<String> = self.selected_ids.iter().cloned().collect();
                    ids.sort();
                    ids
                },
                revision: self.scene.revision(),
                can_undo: self.history.can_undo(),
                can_redo: self.history.can_redo(),
            },
            viewport: DebugViewport {
                x: self.camera.x,
                y: self.camera.y,
                zoom: self.camera.scale,
                width: self.width,
                height: self.height,
                dpr: self.dpr,
                visible_world: [view.min_x, view.min_y, view.max_x, view.max_y],
            },
            interaction: DebugInteraction {
                tool: self.tool.as_str().to_string(),
                tool_locked: self.tool_locked,
                kind,
                dragging: matches!(kind, Some("move" | "draft" | "freedraw" | "linear")),
                resizing: matches!(
                    kind,
                    Some("resize" | "resize-group" | "linear-point" | "corner-radius")
                ),
                placing_linear: self.linear_in_progress(),
                editing_linear: self.editing_linear.clone(),
                selected_points: self
                    .selected_points
                    .as_ref()
                    .map(|held| SelectedPointsDebug {
                        element_id: held.id.clone(),
                        indices: held.indices.clone(),
                    }),
                editing_group_id: self.editing_group_id.clone(),
                objects_snap: self.objects_snap,
                marked_for_erasure: self.marked_for_erasure(),
                eraser_size: self.eraser_size(),
                eraser_mode: self.eraser_mode(),
                cut_preview: self
                    .cut_preview()
                    .into_iter()
                    .map(|(id, pieces, points)| CutPreviewDebug { id, pieces, points })
                    .collect(),
                carves_refused: self.carves_refused(),
                eraser_ring: self.eraser_ring().map(|(at, r)| [at.x, at.y, r]),
            },
            show: DebugShow {
                playing: self.playing,
                things_worked_out,
                scenes_worked_out,
                times_worked_out,
            },
        }
    }

    /// [`Self::debug_state`] as JSON, for the WASM boundary.
    pub fn debug_state_json(&self) -> String {
        serde_json::to_string(&self.debug_state()).unwrap_or_else(|_| "{}".into())
    }
}
