//! What the pointer would do if you pressed it here.
//!
//! The canvas is one element, so the only way to tell someone that the pixel under their
//! pointer resizes rather than moves is the cursor. Without it every part of a selected
//! shape looks identical and the difference is only discovered by dragging — which is
//! exactly how a resize that was meant to be a move happens.
//!
//! This answers the question without mutating anything, so it can run on hover at pointer
//! rate. It is deliberately a `u8` rather than a string or JSON: it crosses the WASM
//! boundary on every mouse move, and a returned `String` would allocate on both sides
//! hundreds of times a second to say "default" over and over.

use crate::engine::{ArrowType, DrawEngine, Interaction};
use crate::interaction::{is_linear_tool, is_shape_tool, DrawTool};
use crate::scene::binding::arrow_target_among;
use crate::selection::HandleKind;

/// The cursor the host should show. Values are part of the JS contract — append only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HoverCursor {
    /// Nothing under the pointer; the host falls back to its per-tool cursor.
    Default = 0,
    /// Over something that would be picked up and dragged.
    Move = 1,
    ResizeNs = 2,
    ResizeEw = 3,
    ResizeNesw = 4,
    ResizeNwse = 5,
    /// Over the rotation handle, or panning.
    Grab = 6,
    /// A drag is in progress.
    Grabbing = 7,
    /// Over a point handle on a line or arrow.
    PointHandle = 8,
    Crosshair = 9,
    Text = 10,
}

impl HoverCursor {
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// The four resize cursors in the order they rotate through.
///
/// Excalidraw's `rotateResizeCursor`: the cursor is turned with the element to the
/// nearest 45 degrees, so the north handle of a shape lying on its side reads as
/// left-right rather than up-down. Without it a rotated shape's handles all claim to
/// resize along the screen axes, which is never what they do.
const CURSOR_ORDER: [HoverCursor; 4] = [
    HoverCursor::ResizeNs,
    HoverCursor::ResizeNesw,
    HoverCursor::ResizeEw,
    HoverCursor::ResizeNwse,
];

fn resize_cursor(kind: HandleKind, angle: f64) -> HoverCursor {
    let base = match kind {
        HandleKind::N | HandleKind::S => 0,
        HandleKind::Ne | HandleKind::Sw => 1,
        HandleKind::E | HandleKind::W => 2,
        HandleKind::Nw | HandleKind::Se => 3,
        HandleKind::Rotate => return HoverCursor::Grab,
    };
    let steps = (angle / std::f64::consts::FRAC_PI_4).round();
    // `rem_euclid` rather than `%`. Excalidraw indexes with a plain JS remainder, which
    // goes negative for a counter-clockwise angle and yields `undefined` — silently no
    // cursor at all. Wrapping properly is the same answer everywhere their version works
    // and a correct one where it does not.
    let index = (base as f64 + steps).rem_euclid(CURSOR_ORDER.len() as f64) as usize;
    CURSOR_ORDER[index]
}

impl DrawEngine {
    /// Lights up the shape an arrow started here would attach to, before anything is drawn.
    ///
    /// Excalidraw suggests the binding as soon as the arrow tool is over a shape
    /// (`packages/excalidraw/components/App.tsx@1118751f:7941-7979`). Without it the outline only
    /// lit once a drag had begun, so where an arrow would attach was a guess until it was
    /// already being drawn. Only the arrow tool, and only between gestures: a drag or a
    /// path being placed shows its own.
    ///
    /// **The pointer is read raw, and that is not a Ctrl question.** Their
    /// `handleCanvasPointerMove` computes `scenePointer = viewportCoordsToSceneCoords(event,
    /// this.state)` — a pure camera transform (`common/src/utils.ts@1118751f:317-337`) — reads
    /// it at `:7822` and hands it to `getHoveredElementForBinding` at `:7947-7954`. There is no
    /// `getGridPoint` on the way, and none inside the callee either: `scene` walks
    /// `getBindingCandidates` (`collision.ts@1118751f:432`), which reads no grid. Of their
    /// sixteen `getGridPoint` call sites none is on this path — the three a report named for
    /// it (`:9974`, `:10014`, `:10067`) are `insertIframeElement`,
    /// `insertEmbeddableElement` and `newImagePlaceholder`, which *create* an element from a
    /// paste, a drop and the AI magic-frame button, and are gated on
    /// `lastPointerDownEvent?.[CTRL_OR_CMD]` — an earlier press, not a hover.
    ///
    /// So this is deliberately not [`Self::snap_gesture`]. A hit test asks what is under the
    /// pointer, and rounding the pointer first asks a different question: with the grid on, an
    /// outline a few units off an intersection lights whatever that intersection is over, and
    /// near the tolerance's edge it lights **nothing** at all.
    pub fn hover_pointer(&mut self, sx: f64, sy: f64) {
        self.track_pointer(sx, sy);
        if self.tool != DrawTool::Arrow || self.interaction.is_some() || self.multi_linear.is_some()
        {
            return;
        }
        let world = self.screen_to_world(sx, sy);
        let target = if self.ctrl_held {
            None
        } else {
            arrow_target_among(
                self.scene.iter_ordered().rev(),
                &|id| self.scene.get(id),
                world.x,
                world.y,
                self.binding_tolerance(),
                None,
            )
            .map(|el| el.id.clone())
        };
        // Repainted only when what is drawn changes — the shape or its midpoint dot —
        // not on every move across it.
        let shown = (self.binding_highlight.clone(), self.binding_midpoint());
        self.binding_snaps = None;
        self.binding_elbow = self.next_arrow_type == ArrowType::Elbow;
        self.binding_point = target.as_ref().map(|_| world);
        self.binding_highlight = target;
        if shown != (self.binding_highlight.clone(), self.binding_midpoint()) {
            self.request_draw();
        }
    }

    /// Puts the binding suggestion out, and forgets what the drag remembered of the far
    /// end — when a gesture ends, is cancelled or taken over by a peer, when the tool
    /// changes, and when undo replaces the scene under a drag.
    pub(crate) fn clear_binding_suggestion(&mut self) {
        // Asked for here, since not every caller changes the picture otherwise: a key that
        // changes the tool does nothing else to it.
        if self.binding_highlight.take().is_some() {
            self.request_draw();
        }
        self.binding_point = None;
        self.binding_snaps = None;
        self.binding_elbow = false;
        self.bind_drag_origin = None;
    }

    /// The pointer left the canvas: whatever [`Self::hover_pointer`] lit goes out, and
    /// so does the eraser's ring.
    pub fn end_hover(&mut self) {
        self.forget_pointer();
        if self.interaction.is_some() || self.multi_linear.is_some() {
            return;
        }
        if self.binding_highlight.take().is_some() {
            self.binding_point = None;
            self.request_draw();
        }
    }

    /// Ctrl/Cmd, as held for the pointer event about to be reported: while it is down an
    /// arrow binds to nothing, as in Excalidraw (`App.tsx@1118751f:5754-5762`).
    pub fn set_ctrl_held(&mut self, held: bool) {
        self.ctrl_held = held;
    }

    /// The cursor for the pointer at `(sx, sy)`, in screen pixels.
    pub fn hover_cursor(&self, sx: f64, sy: f64) -> HoverCursor {
        // A drag in progress outranks whatever is under the pointer: the cursor must not
        // flicker as a dragged shape passes over other things.
        if let Some(active) = self.cursor_for_active_interaction() {
            return active;
        }

        match self.tool {
            DrawTool::Hand => return HoverCursor::Grab,
            DrawTool::Text => return HoverCursor::Text,
            DrawTool::Eraser | DrawTool::Freedraw | DrawTool::Lasso | DrawTool::StickyNote => {
                return HoverCursor::Crosshair
            }
            tool if is_shape_tool(tool) || is_linear_tool(tool) => {
                return HoverCursor::Crosshair;
            }
            _ => {}
        }

        let world = self.screen_to_world(sx, sy);

        // No handle is offered on a thing a pose shows somewhere else, as none is taken
        // by a press (`rig.rs` › `selection_posed`).
        let posed = self.selection_posed();
        if let Some(single) = self
            .single_selected()
            .filter(|_| self.selection_framed() && !posed)
        {
            if !self.locked_here(&single) {
                // Same order as `begin_select`, so what the cursor promises is what a
                // press does.
                if self.radius_handle_at(world).is_some() {
                    return HoverCursor::PointHandle;
                }
                if !self.shows_point_handles(&single) {
                    if let Some(kind) = self.resize_handle_at(&single, world) {
                        return resize_cursor(kind, single.angle);
                    }
                }
                let handles = self.point_handles(&single);
                let tol = super::HANDLE_HIT_PX / self.camera.scale;
                if crate::selection::linear::hit_handle(&handles, world.x, world.y, tol).is_some() {
                    return HoverCursor::PointHandle;
                }
                // A grabbable label reads as grabbable, last and for the same reason the
                // press that starts a label drag is last: the handles under it keep their
                // own cursor. `App.tsx@1118751f:8432-8449` sets `CURSOR_TYPE.GRAB` here.
                if self.label_grab(&single, world).is_some() {
                    return HoverCursor::Grab;
                }
            }
        } else if self.selected_ids.len() > 1 && !posed {
            if let Some(kind) = self.group_handle_at(world) {
                // A group's frame is axis-aligned however its members are turned, so the
                // cursor is too.
                return resize_cursor(kind, 0.0);
            }
        }

        // Inside the selection's box a press picks the selection up, hit or hole, so it
        // reads as movable there too (`App.tsx@1118751f:8288-8294`). Not where a pose
        // shows it: nothing is picked up from where it is not (`pointer.rs` ›
        // `begin_press`), nor with Ctrl or Cmd held, which carries nothing (`:8302-8303`),
        // and the cursor promises what a press does.
        if self.pointer_is_inside_selection(world) {
            return if posed || self.ctrl_held {
                HoverCursor::Default
            } else {
                HoverCursor::Move
            };
        }

        // Anything a press would pick up reads as movable, a label standing for its shape
        // ([`Self::pressed_at`]). Locked elements deliberately do not: they are not
        // draggable, so promising otherwise is worse than saying nothing — and neither
        // does the label of one, nor what a locked one lies over.
        if let Some(hit) = self.pressed_at(sx, sy) {
            // What a pose shows somewhere else is clicked there, and not carried off.
            return if self.ctrl_held || self.posed_now().contains_key(&hit.id) {
                HoverCursor::Default
            } else {
                HoverCursor::Move
            };
        }

        HoverCursor::Default
    }

    fn cursor_for_active_interaction(&self) -> Option<HoverCursor> {
        let it = self.interaction.as_ref()?;
        Some(match it {
            Interaction::Pan { .. } => HoverCursor::Grabbing,
            // Not grabbing yet: a right-click must not flash a pan cursor under the
            // pointer (`App.pan.ts:130-132` sets it only for a session that is not
            // secondary, and `:145` for one that has engaged).
            Interaction::SecondaryPan => HoverCursor::Default,
            // A press that picked nothing up (`pointer.rs` › `begin_press`) carries
            // nothing.
            Interaction::Move { ids, .. } if ids.is_empty() => HoverCursor::Default,
            Interaction::Move { .. } => HoverCursor::Grabbing,
            Interaction::Rotate { .. } | Interaction::RotateGroup { .. } => HoverCursor::Grabbing,
            Interaction::LinearPoint { .. } | Interaction::CornerRadius { .. } => {
                HoverCursor::PointHandle
            }
            // A label is being carried: `CURSOR_TYPE.GRABBING`, set by
            // `arrowText.maybeDragLabel` (`App.arrowText.ts@1118751f:294`).
            Interaction::LabelDrag { .. } => HoverCursor::Grabbing,
            Interaction::Resize { id, handle, .. } => {
                let angle = self.scene.get(id).map(|el| el.angle).unwrap_or(0.0);
                resize_cursor(*handle, angle)
            }
            Interaction::ResizeGroup { handle, .. } => resize_cursor(*handle, 0.0),
            Interaction::Draft { .. }
            | Interaction::TextDraft { .. }
            | Interaction::Linear { .. }
            | Interaction::MultiLinearPress
            | Interaction::Freedraw { .. } => HoverCursor::Crosshair,
            Interaction::Erase { .. } => HoverCursor::Crosshair,
            Interaction::Marquee { .. } | Interaction::PointBox { .. } => HoverCursor::Default,
            Interaction::Lasso { .. } => HoverCursor::Crosshair,
            // The trail is the pointer here, so a crosshair marks exactly where the beam
            // comes from — an arrow would sit beside its own tip.
            Interaction::Laser => HoverCursor::Crosshair,
        })
    }
}
