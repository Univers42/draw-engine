use crate::camera::Point;
use crate::engine::{DrawEngine, Interaction};
use crate::interaction::constrain_to_angle;
use crate::interaction::{linear_from_drag, rect_from_drag, snap_move};
use crate::scene::binding::{anchor, anchor_for_drop, set_anchor, Anchor, End, EndDrop};
use crate::scene::rig::Places;
use crate::scene::{scene_bounds, DrawElement, DrawElementType};
use crate::selection::{
    elements_in_marquee_among, resize_element_within, rotate_element, HandleKind,
};

const MARQUEE_MIN_DRAG: f64 = 2.0;

impl DrawEngine {
    /// `invert_snap` is the host's Ctrl/Cmd: it flips object snapping for this move, on
    /// when it is off and off when it is on, exactly as Excalidraw's `isSnappingEnabled`.
    pub fn move_pointer(&mut self, sx: f64, sy: f64, square: bool, invert_snap: bool) {
        self.track_pointer(sx, sy);
        self.move_pointer_step(sx, sy, square, invert_snap);
        self.refresh_live();
    }

    fn move_pointer_step(&mut self, sx: f64, sy: f64, square: bool, invert_snap: bool) {
        let Some(it) = self.interaction.take() else {
            // No gesture in progress — but a path being placed point by point still
            // follows the cursor between its clicks, which is the whole of how it is
            // aimed. It is the only thing in the engine that moves with no button held.
            if self.multi_linear.is_some() {
                let world = self.snap_gesture(self.screen_to_world(sx, sy));
                self.track_multi_linear(world, square);
            }
            return;
        };
        let world = self.snap_gesture(self.screen_to_world(sx, sy));
        let next = self.advance_interaction(it, sx, sy, world, square, invert_snap);
        self.interaction = next;
    }

    fn advance_interaction(
        &mut self,
        it: Interaction,
        sx: f64,
        sy: f64,
        world: Point,
        square: bool,
        invert_snap: bool,
    ) -> Option<Interaction> {
        match it {
            // Same rubber-band as a shape: the box you drag out is the column you get.
            Interaction::TextDraft { ref id, start, .. }
            | Interaction::Draft { ref id, start, .. } => {
                let at = self.snap_draft(id, world, invert_snap);
                self.move_draft(id, start, at, square, &it);
                match it {
                    Interaction::Draft {
                        id, start, press, ..
                    } => Some(Interaction::Draft {
                        id,
                        start,
                        press,
                        shift: square,
                    }),
                    other => Some(other),
                }
            }
            Interaction::ResizeGroup {
                ref ids,
                handle,
                ref frame,
                grab,
            } => {
                let at = self.resize_pointer(sx, sy, grab);
                // A group is not a single element, so the oracle's angle gate is not its
                // gate, and it snaps like anything else.
                let at = self.snap_resize(ids, handle, frame.bounds, at, false, invert_snap);
                // Alt, as of the last move: every handle then grows the frame about its
                // own centre instead of the opposite corner or side.
                let from_center = self.alt_held;
                let elements: Vec<DrawElement> = ids
                    .iter()
                    .filter_map(|id| self.scene.get(id).cloned())
                    .collect();
                let resized = crate::selection::group_transform::resize_group(
                    &elements,
                    frame,
                    handle,
                    at,
                    square,
                    from_center,
                );
                let keep_aspect =
                    square || crate::selection::group_transform::resize_keeps_aspect(&elements);
                let (labels, members): (Vec<DrawElement>, Vec<DrawElement>) = resized
                    .into_iter()
                    .partition(|el| el.container_id.is_some() && el.kind == DrawElementType::Text);
                let notes: Vec<String> = members
                    .iter()
                    .filter(|el| crate::scene::sticky::is_sticky_note(el))
                    .map(|el| el.id.clone())
                    .collect();
                for next in members {
                    self.scene.put(next);
                }
                // `handleBindTextResize` forgets a shape's remembered height before it lays
                // the label out (`textElement.ts@1118751f:174`).
                self.forget_original_heights(ids);
                let flips = crate::selection::group_transform::resize_group_flips(
                    handle,
                    frame,
                    at,
                    from_center,
                );
                for label in labels {
                    // A note lays its label out itself, below.
                    if label
                        .container_id
                        .as_ref()
                        .is_some_and(|container| notes.contains(container))
                    {
                        continue;
                    }
                    self.relay_resized_label(label, handle, flips);
                }
                for note in &notes {
                    self.relay_group_resized_note(note, frame, handle, keep_aspect, flips);
                }
                self.release_ends_outside(ids);
                // Bound arrows have to keep up with the shapes they point at. Without
                // this they held their old attachment for the whole gesture and jumped
                // only on release, so a group could be scaled while its arrows sat
                // detached in mid-air.
                self.apply_bindings();
                self.request_draw();
                Some(it)
            }
            Interaction::RotateGroup { ref ids, ref frame } => {
                let elements: Vec<DrawElement> = ids
                    .iter()
                    .filter_map(|id| self.scene.get(id).cloned())
                    .collect();
                for next in
                    crate::selection::group_transform::rotate_group(&elements, frame, world, square)
                {
                    self.scene.put(next);
                }
                self.release_ends_outside(ids);
                self.apply_bindings();
                self.request_draw();
                Some(it)
            }
            Interaction::LinearPoint { ref id, handle }
                if self
                    .scene
                    .get(id)
                    .is_some_and(crate::scene::elbow::is_elbow) =>
            {
                let handle = self.drag_elbow_handle(id, handle, world, square);
                Some(Interaction::LinearPoint {
                    id: id.clone(),
                    handle,
                })
            }
            Interaction::LinearPoint { ref id, handle } => {
                self.move_linear_point(id, handle, world, square);
                // A midpoint drag inserts a point and then *becomes* a drag of that new
                // point, or the next pointer move would insert another one.
                let next = match handle {
                    crate::selection::LinearHandle::Midpoint(i) => {
                        crate::selection::LinearHandle::Point(i + 1)
                    }
                    point => point,
                };
                Some(Interaction::LinearPoint {
                    id: id.clone(),
                    handle: next,
                })
            }
            Interaction::LabelDrag { ref id, grab } => {
                self.move_label(id, grab, world);
                Some(Interaction::LabelDrag {
                    id: id.clone(),
                    grab,
                })
            }
            Interaction::Linear { ref id, start, .. } => {
                self.move_linear(id, start, world, square);
                Some(Interaction::Linear {
                    id: id.clone(),
                    start,
                    pointer: world,
                })
            }
            // Dragging with the button still down after a press that placed a point: the
            // preview keeps tracking, so a point can be nudged before the release fixes
            // it rather than having to be placed and then dragged again.
            Interaction::MultiLinearPress => {
                self.track_multi_linear(world, square);
                Some(it)
            }
            Interaction::Freedraw { ref id, start } => {
                if let Some(mut element) = self.scene.get(id).cloned() {
                    if let Some(mut points) = element.points.clone() {
                        // Streamlined as it arrives rather than smoothed afterwards, so
                        // what is stored is what is drawn and what is exported — a
                        // stroke smoothed only in the painter would change shape the
                        // moment it was saved and reloaded.
                        //
                        // From the **raw** pointer, as the oracle does
                        // (`App.tsx@1118751f:11181-11182` reads `pointerDownState
                        // .lastCoords` and no `getGridPoint`): a stroke's points are the
                        // pointer less its own origin, and that origin is unrounded
                        // (`:9899-9902`), so rounding either half without the other would
                        // move the stroke away from the cursor by up to half a cell.
                        let at = self.screen_to_world(sx, sy);
                        let raw = [at.x - start.x, at.y - start.y];
                        let next = match points.last() {
                            Some(&previous) => crate::freehand::streamline(
                                previous,
                                raw,
                                1.0 - crate::freehand::pull_for(self.pen_smoothing()),
                            ),
                            None => raw,
                        };
                        points.push(next);
                        element.points = Some(points);
                        // And how hard the pen pressed there, for a stroke that records
                        // it: `[...newElement.pressures, event.pressure]`
                        // (`App.tsx@1118751f:11189-11191`).
                        super::pointer::record_pressure(
                            &mut element,
                            self.pointer_pressure,
                            self.pressed_at,
                        );
                        self.scene.put(element);
                        self.request_draw();
                    }
                }
                Some(it)
            }
            Interaction::Erase { last, mode } => {
                let at = self.screen_to_world(sx, sy);
                match mode {
                    super::EraserMode::Cut => self.cut_along(last, at),
                    super::EraserMode::Trim => self.trim_along(last, at),
                    super::EraserMode::Object => self.mark_along(last, at),
                }
                Some(Interaction::Erase { last: at, mode })
            }
            Interaction::Pan { last_x, last_y } => {
                self.pan_by(sx - last_x, sy - last_y);
                Some(Interaction::Pan {
                    last_x: sx,
                    last_y: sy,
                })
            }
            Interaction::SecondaryPan => self.advance_secondary_pan(sx, sy),
            Interaction::Move { .. } => Some(self.move_selection(it, world, invert_snap)),
            Interaction::CornerRadius {
                ref id,
                corner,
                start_radius,
                grab,
            } => {
                self.move_corner_radius(id, corner, start_radius, grab, world);
                Some(it)
            }
            Interaction::Resize {
                ref id,
                handle,
                ratio,
                origin,
                ref origin_points,
                ref origin_places,
                grab,
                ref label_font,
                sticky,
            } => {
                let points = origin_points.clone();
                let places = origin_places.clone();
                let at = self.resize_pointer(sx, sy, grab);
                self.move_resize(
                    id,
                    at,
                    square,
                    invert_snap,
                    ResizeDrag {
                        handle,
                        ratio,
                        origin,
                        origin_points: points.as_deref(),
                        origin_places: &places,
                        label_font: label_font.as_ref(),
                        sticky,
                    },
                );
                Some(it)
            }
            Interaction::Rotate { ref id } => {
                let angle = self
                    .scene
                    .get(id)
                    .map(|element| rotate_element(element, world.x, world.y, square));
                if let Some(angle) = angle {
                    self.turn_to(id, angle);
                }
                Some(it)
            }
            Interaction::Lasso { mut path, base } => {
                // Sub-pixel moves add nothing the simplifier would keep, and a
                // high-polling pointer emits a great many of them.
                let keep = path.last().is_none_or(|last| {
                    (last.x - world.x).hypot(last.y - world.y) >= 0.5 * self.unit()
                });
                if keep {
                    path.push(world);
                }
                self.request_draw();
                Some(Interaction::Lasso { path, base })
            }
            Interaction::Laser => {
                // Unsnapped, and every sample kept: the trail's smoothing wants the raw
                // pointer stream, and thinning it here would flatten the curves the
                // streamlining exists to produce.
                let exact = self.screen_to_world(sx, sy);
                self.laser.add(exact.x, exact.y, self.now_ms);
                self.request_draw();
                Some(Interaction::Laser)
            }
            Interaction::Marquee { start, base, .. } => {
                // Resolve the band continuously, not only in `end_pointer`. This makes the
                // selection visible while the button is still held, which is important for
                // large boards: the user must be able to see which objects the live band will
                // capture before deciding where to release. Keep the original selection as
                // the additive base, so Shift-drag remains stable while the caught set changes.
                let rect = crate::selection::marquee_rect(start.x, start.y, world.x, world.y);
                let least = MARQUEE_MIN_DRAG * self.unit();
                let dragged = (rect.max_x - rect.min_x).abs() > least
                    || (rect.max_y - rect.min_y).abs() > least;
                let mut ids = base.clone();
                if dragged {
                    ids.extend(elements_in_marquee_among(
                        self.scene.iter_ordered().filter(|el| !self.untouchable(el)),
                        rect,
                    ));
                }
                self.select_caught(ids);
                // The rubber band is chrome: nothing in the scene changes as it grows, so
                // nothing else will mark the frame dirty. Without this the rectangle was
                // never painted at all — the state followed the pointer perfectly and the
                // screen showed nothing until release, while the lasso arm above, which
                // does ask, drew its trail the whole way.
                self.request_draw();
                Some(Interaction::Marquee {
                    start,
                    current: world,
                    base,
                })
            }
            Interaction::PointBox { ref id, start } => {
                // Re-derived from scratch on **every** move, as the oracle does
                // (`App.tsx:11275` is inside the pointer-move handler, and the reduce at
                // `linearElementEditor.ts:276-289` rebuilds the whole set from
                // `selectedPointsIndices` each time). That is what makes the shift latch
                // work across moves rather than only within one, and it is why the band
                // follows the pointer instead of only being judged at the release.
                let rect = crate::selection::marquee_rect(start.x, start.y, world.x, world.y);
                self.select_points_in_box(id, rect, square);
                Some(Interaction::PointBox {
                    id: id.clone(),
                    start,
                })
            }
        }
    }

    /// Moves one point of a line or arrow to the pointer.
    ///
    /// Shift constrains the segment leading into the point to 45 degree steps, matching
    /// what drawing one does — so an arrow can be made exactly horizontal after the
    /// fact, not only while it is first drawn.
    fn move_linear_point(
        &mut self,
        id: &str,
        handle: crate::selection::LinearHandle,
        world: Point,
        square: bool,
    ) {
        let Some(element) = self.scene.get(id).cloned() else {
            return;
        };

        let target = if square {
            self.constrain_point(&element, handle, world)
        } else {
            world
        };

        let moved = crate::selection::linear::move_handle(&element, handle, target);

        // Re-resolve the binding for whichever end moved, so dropping an endpoint on a
        // shape attaches it and dragging it away releases it.
        let moved = self.rebind_endpoint(moved, handle, square);

        self.scene.put(moved);
        let label = crate::scene::binding::refresh_binding_of(&mut self.scene, id);
        self.rewrap_linear_labels(label);
        self.request_draw();
    }

    /// Puts `arrow`'s label where the pointer has carried it, along the arrow's own drawn
    /// path — `handleBoundTextDragging`
    /// (`linearElementEditor.ts@1118751f:1963-2030`).
    ///
    /// Three steps, in the oracle's order: take the pointer off the grab offset, read the
    /// fraction of the path nearest what is left, and put the label on the path at that
    /// fraction. Reading a fraction and *then* locating the point is what keeps the label on
    /// the curve; snapping the pointer's projection straight onto the geometry would put it
    /// on the polyline, which is a different place on anything bent.
    ///
    /// The arrow is read and never written: no points, no extent, no bindings, and no
    /// `apply_bindings`. The oracle mutates the bound text alone, and an arrow that followed
    /// its label would be an arrow whose ends no longer touch what they are bound to.
    fn move_label(&mut self, id: &str, grab: Point, world: Point) {
        let Some(arrow) = self.scene.get(id).cloned() else {
            return;
        };
        let Some(label) = self.live_label(&arrow).cloned() else {
            return;
        };
        let carried = Point {
            x: world.x - grab.x,
            y: world.y - grab.y,
        };
        let Some(fraction) = crate::selection::linear::path_fraction_at_point(&arrow, carried)
        else {
            return;
        };
        let Some(at) = crate::selection::linear::path_point_at_fraction(&arrow, fraction) else {
            return;
        };
        let mut next = label;
        next.label_position = Some(fraction);
        next.x = at.x - next.width / 2.0;
        next.y = at.y - next.height / 2.0;
        self.scene.put(next);
        self.request_draw();
    }

    /// Quantises the dragged point to 45 degrees from its neighbour.
    fn constrain_point(
        &self,
        element: &crate::scene::DrawElement,
        handle: crate::selection::LinearHandle,
        world: Point,
    ) -> Point {
        let points = crate::selection::linear::world_points(element);
        let anchor = match handle {
            crate::selection::LinearHandle::Point(0) => points.get(1),
            crate::selection::LinearHandle::Point(i) => points.get(i.wrapping_sub(1)),
            crate::selection::LinearHandle::Midpoint(i) => points.get(i),
        };
        let Some(anchor) = anchor else {
            return world;
        };

        let (dx, dy) = constrain_to_angle(world.x - anchor.x, world.y - anchor.y);
        Point {
            x: anchor.x + dx,
            y: anchor.y + dy,
        }
    }

    /// Attaches or releases a binding for whichever end just moved.
    ///
    /// Only the two ends of an arrow bind; a point in the middle of a path is not an end,
    /// and a line binds to nothing. Dragging an end onto a shape binds it, dragging it
    /// clear releases it — so the gesture is reversible.
    fn rebind_endpoint(
        &mut self,
        mut element: crate::scene::DrawElement,
        handle: crate::selection::LinearHandle,
        angle_locked: bool,
    ) -> crate::scene::DrawElement {
        let points = element.points.as_ref().map(Vec::len).unwrap_or(0);
        let which = match handle {
            crate::selection::LinearHandle::Point(0) => Some(End::Start),
            crate::selection::LinearHandle::Point(i) if i + 1 == points => Some(End::End),
            _ => None,
        };
        let Some(end) = which.filter(|_| crate::scene::binding::is_binding_element(&element))
        else {
            self.binding_highlight = None;
            self.binding_point = None;
            return element;
        };

        let world = crate::selection::linear::world_points(&element);
        let tip = match end {
            End::Start => world.first(),
            End::End => world.last(),
        };
        if let Some(&tip) = tip {
            self.bind_dropped_end(&mut element, end, tip, angle_locked);
        }
        element
    }

    /// How far from a shape an endpoint may be dropped and still attach, in world units:
    /// Excalidraw's reach at this zoom ([`crate::scene::binding::max_binding_distance`]).
    /// The same number for the hover outline, the press that starts an arrow and the drop
    /// that ends it, so the three agree on what counts as near.
    ///
    /// With dynamic size on, it is the 100% reach at the scale things are being made at
    /// (`compute_size_scale`) — the same fifteen pixels of screen at any zoom. The oracle's
    /// is fifteen *units* from 100% up, which at 10,000% is fifteen hundred pixels: an
    /// arrow dropped anywhere on the screen attached to whatever was on it.
    pub(crate) fn binding_tolerance(&self) -> f64 {
        match self.compute_size_scale() {
            Some(scale) => crate::scene::binding::max_binding_distance(1.0) * scale,
            None => crate::scene::binding::max_binding_distance(self.camera.scale),
        }
    }

    /// What dropping one end of `element` at `world` binds it to, with the modifiers
    /// held: nothing at all while Ctrl/Cmd is down, exactly where it is with Alt.
    ///
    /// Returns that end's binding and, when a drop on the other end's shape changes it,
    /// the other end's. See [`anchor_for_drop`].
    pub(crate) fn drop_binding(
        &self,
        element: &DrawElement,
        end: End,
        world: Point,
        angle_locked: bool,
    ) -> (Option<Anchor>, Option<Anchor>) {
        if self.ctrl_held || !crate::scene::binding::is_binding_element(element) {
            return (None, None);
        }
        let drop = EndDrop {
            pointer: world,
            tolerance: self.binding_tolerance(),
            snap: super::MIDPOINT_SNAP_PX / self.camera.scale,
            exact: self.alt_held,
            angle_locked,
            pixel: 1.0 / self.camera.scale,
            grid: self.grid.enabled && self.grid.snap,
        };
        let scene = &self.scene;
        anchor_for_drop(
            scene.iter_ordered().rev(),
            &|id| scene.get(id),
            element,
            end,
            &drop,
        )
    }

    /// Binds the end of `element` being dragged to wherever `world` is, and shows it.
    ///
    /// Dropping an end on the shape the other end is bound to puts both inside it — but
    /// only while it is there. The other end's binding as this drag found it is
    /// remembered, and given back the moment the drag moves on, so passing across the
    /// far shape on the way somewhere else leaves no trace. (Excalidraw keeps the other
    /// end inside for the rest of a new arrow's drag; nobody drawing across a shape means
    /// to pin the arrow's start to wherever it happened to begin.)
    fn bind_dropped_end(
        &mut self,
        element: &mut DrawElement,
        end: End,
        world: Point,
        angle_locked: bool,
    ) {
        let same_drag = self
            .bind_drag_origin
            .as_ref()
            .is_some_and(|(id, dragged, _)| id == &element.id && *dragged == end);
        if !same_drag {
            self.bind_drag_origin = Some((element.id.clone(), end, anchor(element, end.other())));
        }
        let original_other = self
            .bind_drag_origin
            .as_ref()
            .and_then(|(_, _, other)| other.clone());
        set_anchor(element, end.other(), original_other);

        let (this, other) = self.drop_binding(element, end, world, angle_locked);
        self.binding_snaps = Some(self.drop_snaps(this.as_ref(), world));
        self.binding_elbow = false;
        self.binding_highlight = this.as_ref().map(|a| a.element_id.clone());
        self.binding_point = Some(world);
        set_anchor(element, end, this);
        if let Some(other) = other {
            set_anchor(element, end.other(), Some(other));
        }
    }

    /// Lets go of every arrow end in `ids` bound to a shape that is not in `ids`.
    ///
    /// For a group being resized or turned: its arrows move with it, rigidly, so an end
    /// bound to a shape left outside it can no longer be where that binding says. Excalidraw
    /// unbinds it (`packages/element/src/resizeElements.ts@1118751f:464-475`, `1550-1569`) rather
    /// than bend the arrow back to a shape the transform has carried it away from.
    fn release_ends_outside(&mut self, ids: &[String]) {
        let inside: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        let released: Vec<DrawElement> = ids
            .iter()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| crate::scene::binding::is_binding_element(el))
            .filter_map(|el| {
                let outside = |end: End| {
                    anchor(el, end).is_some_and(|a| !inside.contains(a.element_id.as_str()))
                };
                let (start, finish) = (outside(End::Start), outside(End::End));
                if !start && !finish {
                    return None;
                }
                let mut next = el.clone();
                if start {
                    set_anchor(&mut next, End::Start, None);
                }
                if finish {
                    set_anchor(&mut next, End::End, None);
                }
                Some(next)
            })
            .collect();
        for element in released {
            self.scene.put(element);
        }
    }

    /// Extends the arrow or line currently being drawn to the pointer.
    ///
    /// The end binds on the same terms as one dragged later — see [`Self::bind_dropped_end`]
    /// — so an arrow drawn onto a shape attaches exactly as it would if its end were
    /// dragged there afterwards. The shape it would attach to is recorded for the painter,
    /// so the outline lights up **while** the arrow is being drawn, not only afterwards.
    fn move_linear(&mut self, id: &str, start: Point, world: Point, square: bool) {
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        if crate::scene::elbow::is_elbow(&element) {
            self.drag_elbow_end(id, End::End, world, square);
            return;
        }
        let drag = linear_from_drag(start.x, start.y, world.x, world.y, square);
        element.x = drag.x;
        element.y = drag.y;
        element.width = drag.width;
        element.height = drag.height;
        element.points = Some(drag.points);
        if crate::scene::binding::is_binding_element(&element) {
            let tip = crate::selection::linear::world_points(&element)
                .last()
                .copied()
                .unwrap_or(world);
            self.bind_dropped_end(&mut element, End::End, tip, square);
        }
        self.scene.put(element);
        let label = crate::scene::binding::refresh_binding_of(&mut self.scene, id);
        self.rewrap_linear_labels(label);
        self.request_draw();
    }

    /// Detaches each end of a moving arrow whose shape is not moving with it.
    ///
    /// Without this a bound arrow could not be moved at all. The move put it somewhere
    /// new, then `apply_bindings` re-resolved its ends onto the shapes they were bound to
    /// and put it straight back — every frame — so from the outside it read as blocked.
    ///
    /// Excalidraw's rule, `packages/element/src/dragElements.ts@1118751f:110-157`: an end whose
    /// shape is also being dragged stays bound and the assembly moves as one; an end whose
    /// shape stays behind lets go, "otherwise we would have weird situations, like 0
    /// length arrow when the user moves the arrow outside a filled shape".
    ///
    /// One divergence: the oracle applies [`super::DRAGGING_THRESHOLD_PX`] only when the
    /// arrow is the *single* element dragged, and unbinds a multi-selection on the first
    /// pixel. Here the threshold always applies. The only observable difference is that a
    /// sub-ten-pixel wobble of a multi-selection no longer detaches anything — which is
    /// the outcome nobody who wobbled wanted.
    ///
    /// The moving set is `origins`, not the selection, because a frame carries its
    /// children: an arrow bound to a shape inside a frame being dragged stays bound.
    fn release_arrows_left_behind(
        &mut self,
        origins: &std::collections::HashMap<String, Point>,
        dx: f64,
        dy: f64,
    ) {
        let travelled = dx.abs().max(dy.abs()) * self.camera.scale;
        if travelled <= super::DRAGGING_THRESHOLD_PX {
            return;
        }
        let released: Vec<DrawElement> = origins
            .keys()
            .filter_map(|id| self.scene.get(id))
            .filter(|el| crate::scene::binding::is_binding_element(el))
            .filter_map(|el| {
                let left_behind = |bound: &Option<String>| {
                    bound.as_ref().is_some_and(|b| !origins.contains_key(b))
                };
                let (drop_start, drop_end) =
                    (left_behind(&el.start_binding), left_behind(&el.end_binding));
                if !drop_start && !drop_end {
                    return None;
                }
                let mut next = el.clone();
                if drop_start {
                    set_anchor(&mut next, End::Start, None);
                }
                if drop_end {
                    set_anchor(&mut next, End::End, None);
                }
                Some(next)
            })
            .collect();
        for element in released {
            self.scene.put(element);
        }
    }

    fn move_selection(&mut self, it: Interaction, world: Point, invert_snap: bool) -> Interaction {
        let Interaction::Move {
            ids,
            start,
            origins,
            static_bounds,
            hand,
            landing: _,
        } = it
        else {
            return it;
        };
        // Any move makes the press a drag, even one that comes back to where it started:
        // the oracle's `drag.hasOccurred` (`App.tsx@1118751f:10926-10929`). Judged by where the
        // elements ended, a drag home — or one shorter than a grid cell — read as a click.
        self.narrow_on_click = None;
        self.reopen_text_on_click = None;
        let mut dx = world.x - start.x;
        let mut dy = world.y - start.y;
        self.snap_guides.clear();
        // Alignment guides pull toward other elements' edges, which is a different answer
        // from the grid's; the gate is `objects_snap_gesture`, shared with drawing and
        // resizing so the three cannot drift apart.
        if self.objects_snap_gesture(invert_snap) {
            let moving: Vec<DrawElement> = ids
                .iter()
                .filter_map(|id| self.scene.get(id).cloned())
                .map(|mut el| {
                    if let Some(origin) = origins.get(&el.id) {
                        el.x = origin.x + dx;
                        el.y = origin.y + dy;
                    }
                    el
                })
                .collect();
            if let Some(bounds) = scene_bounds(&moving) {
                let snap = snap_move(bounds, &static_bounds, super::SNAP_PX / self.camera.scale);
                dx += snap.dx;
                dy += snap.dy;
                self.snap_guides = snap.guides;
            }
        }
        self.release_arrows_left_behind(&origins, dx, dy);
        for id in &ids {
            if let (Some(mut element), Some(origin)) =
                (self.scene.get(id).cloned(), origins.get(id))
            {
                element.x = origin.x + dx;
                element.y = origin.y + dy;
                self.scene.put(element);
            }
        }
        self.apply_bindings();
        self.request_draw();
        // A press inside a thing a pose shows elsewhere drags nothing ([`Self::begin_press`]).
        let landing = self
            .pointer_at
            .filter(|_| !ids.is_empty())
            .map(|at| self.landing_at(self.screen_to_world(at.x, at.y), &hand));
        Interaction::Move {
            ids,
            start,
            origins,
            static_bounds,
            hand,
            landing,
        }
    }

    /// Where a resize puts the edge it moves: the pointer, less where in the handle it was
    /// taken, then the grid unless Ctrl/Cmd is held (`App.tsx@1118751f:13578-13582` — the
    /// grab first, then `event[KEYS.CTRL_OR_CMD] ? null : this.getEffectiveGridSize()`).
    ///
    /// Both a single element (`:264`) and a group (`:89`) land here, and the oracle's one
    /// site serves both, so the gate is here rather than at either call site.
    fn resize_pointer(&self, sx: f64, sy: f64, grab: Point) -> Point {
        let raw = self.screen_to_world(sx, sy);
        self.snap_gesture(Point {
            x: raw.x - grab.x,
            y: raw.y - grab.y,
        })
    }

    /// Where the corner of a shape being drawn lands.
    ///
    /// The oracle's `snapNewElement` (`snapping.ts@1118751f:1246-1316`, from
    /// `App.tsx@1118751f:13383`), which offers exactly **one** point — the pointer — and
    /// adds the offset to the corner before the box is computed from it (`:13402-13417`).
    /// So the shape is sized from the **snapped** corner, and the snap decides where the
    /// shape lands and nothing else about it.
    ///
    /// No tool gate: `snapNewElement`'s only gate is `isSnappingEnabled`, unlike the
    /// press's (`isActiveToolNonLinearSnappable`, `snapping.ts@1118751f:1402-1414`).
    fn snap_draft(&mut self, id: &str, corner: Point, invert_snap: bool) -> Point {
        self.snap_guides.clear();
        if !self.objects_snap_gesture(invert_snap) {
            return corner;
        }
        // The element being drafted is in the scene already, so it is its own worst
        // candidate: at 0×0 under the press it would be a target of itself.
        let snap = crate::interaction::snap_points(
            &[corner],
            &self.snap_targets(|other| other == id),
            super::SNAP_PX / self.camera.scale,
        );
        self.snap_guides = snap.guides;
        Point {
            x: corner.x + snap.dx,
            y: corner.y + snap.dy,
        }
    }

    /// Where the edge a resize handle holds lands.
    ///
    /// The oracle's `snapResizingElements` (`snapping.ts@1118751f:1108-1244`, from
    /// `App.tsx@1118751f:13625`). Two things make it its own question rather than the
    /// move path's:
    ///
    /// - **the moving points are the dragged edge's, not the box's** — a side handle
    ///   offers its edge's two endpoints and a corner handle one point
    ///   (`snapping.ts@1118751f:1146-1183`), measured from the *origin's* bounds plus the
    ///   drag offset (`:1130-1144`). The box's other corners are not candidates, so a
    ///   resize is not a move in disguise;
    /// - **one turned element refuses outright** (`:1121-1122`), which is why `turned` is
    ///   an argument and not something [`Self::snap_draft`] also has.
    fn snap_resize(
        &mut self,
        moving: &[String],
        handle: HandleKind,
        from: crate::camera::WorldBounds,
        at: Point,
        turned: bool,
        invert_snap: bool,
    ) -> Point {
        self.snap_guides.clear();
        if turned || !self.objects_snap_gesture(invert_snap) {
            return at;
        }
        let snap = crate::interaction::snap_points(
            &resize_snap_points(&from, handle, at),
            &self.snap_targets(|other| moving.iter().any(|id| id == other)),
            super::SNAP_PX / self.camera.scale,
        );
        self.snap_guides = snap.guides;
        Point {
            x: at.x + snap.dx,
            y: at.y + snap.dy,
        }
    }

    /// The rubber band a drafted shape is stretched to. [`Self::snap_draft`] has already
    /// said where the corner lands.
    fn move_draft(
        &mut self,
        id: &str,
        start: Point,
        corner: Point,
        square: bool,
        it: &Interaction,
    ) {
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        // A note is square unless Shift frees it, where a shape is free unless Shift
        // squares it (`App.tsx@1118751f:13419-13425`).
        let sticky = element.kind == DrawElementType::StickyNote;
        // Alt, as of the last move: a drafted shape grows about the press instead of out
        // of it (`shouldResizeFromCenter`, `dragElements.ts@1118751f:371-376`). A text is
        // not one of these — the oracle anchors it at half its box and leaves its height
        // alone (`dragElements.ts@1118751f:352-366`), which is a different change.
        let from_center = self.alt_held && !matches!(it, Interaction::TextDraft { .. });
        let rect = rect_from_drag(
            start.x,
            start.y,
            corner.x,
            corner.y,
            square != sticky,
            from_center,
        );
        element.x = rect.x;
        element.y = rect.y;
        element.width = rect.width;
        element.height = rect.height;
        self.scene.put(element);
        self.request_draw();
    }

    /// What a resize of `single` is measured from, read as its drag begins: see
    /// [`Interaction::Resize`] for why each is held rather than read again.
    pub(super) fn resize_start(&self, single: &DrawElement) -> ResizeStart {
        ResizeStart {
            // A height worth a ratio: a hundredth of the element's own unit, which for a
            // shape made far in is far under a hundredth of the world's.
            ratio: (single.height.abs() > 0.01 * single.unit())
                .then(|| (single.width / single.height).abs()),
            origin: crate::selection::Geometry {
                x: single.x,
                y: single.y,
                width: single.width,
                height: single.height,
            },
            origin_points: single.points.clone(),
            origin_places: Places::of(single),
            label_font: self
                .live_label(single)
                .filter(|label| label.kind == DrawElementType::Text)
                .map(|label| (label.id.clone(), label.font_size)),
            sticky: crate::scene::sticky::is_sticky_note(single).then(|| {
                crate::scene::sticky::StickyOrigin::of(
                    single,
                    self.live_label(single)
                        .filter(|label| label.kind == DrawElementType::Text),
                )
            }),
        }
    }

    /// One side of `id` taken to where its box is `size` across: the drag of that side's
    /// handle, in one move, with no key held and nothing to snap to. `side` is
    /// [`HandleKind::E`] for a width and [`HandleKind::S`] for a height.
    ///
    /// For [`DrawEngine::edit_elements`], which sizes by number. It is the drag and not a
    /// box written over the element because the drag is where the rest of a resize is
    /// decided — a label laid out again and the smallest a shape holding one may be, a
    /// path's points scaled with its box, an arrow letting go of its shapes, a text
    /// wrapped by its side and its font scaled by its bottom, a picture keeping its
    /// proportions, the corner a turned shape is held by.
    ///
    /// `false`, with nothing changed, for an element that is not there or has no extent
    /// that way to scale — a level line has no height.
    pub(super) fn drag_side_to(&mut self, id: &str, side: HandleKind, size: f64) -> bool {
        let far = match side {
            HandleKind::E => HandleKind::W,
            HandleKind::S => HandleKind::N,
            _ => return false,
        };
        let Some(element) = self.scene.get(id).filter(|el| !el.is_deleted).cloned() else {
            return false;
        };
        let (Some(edge), Some(anchor)) = (
            crate::selection::handle_edge_point(&element, side),
            crate::selection::handle_edge_point(&element, far),
        ) else {
            return false;
        };
        let across = (edge.x - anchor.x).hypot(edge.y - anchor.y);
        if !(across > f64::EPSILON && size.is_finite() && size > 0.0) {
            return false;
        }
        let reach = size / across;
        let at = Point {
            x: anchor.x + (edge.x - anchor.x) * reach,
            y: anchor.y + (edge.y - anchor.y) * reach,
        };
        let start = self.resize_start(&element);
        let alt = std::mem::replace(&mut self.alt_held, false);
        // `invert_snap` set to the preference is the one value that snaps to nothing.
        let no_snap = self.objects_snap;
        self.move_resize(
            id,
            at,
            false,
            no_snap,
            ResizeDrag {
                handle: side,
                ratio: start.ratio,
                origin: start.origin,
                origin_points: start.origin_points.as_deref(),
                origin_places: &start.origin_places,
                label_font: start.label_font.as_ref(),
                sticky: start.sticky,
            },
        );
        self.alt_held = alt;
        self.snap_guides.clear();
        true
    }

    /// `id` turned to `angle`, about its middle: what the handle above a box does on
    /// every move of its drag, and what [`DrawEngine::edit_elements`] does by number.
    pub(super) fn turn_to(&mut self, id: &str, angle: f64) {
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        element.angle = angle;
        // An arrow turned on its own lets go of both ends, as in Excalidraw
        // (`packages/element/src/resizeElements.ts@1118751f:241-252`): its ends are
        // being placed by the turn, and holding them to shapes would fight it.
        if crate::scene::binding::is_binding_element(&element) {
            set_anchor(&mut element, End::Start, None);
            set_anchor(&mut element, End::End, None);
        }
        self.scene.put(element);
        // Turning a shape moves the perimeter its arrows attach to.
        self.apply_bindings();
        self.request_draw();
    }

    fn move_resize(
        &mut self,
        id: &str,
        world: Point,
        square: bool,
        invert_snap: bool,
        drag: ResizeDrag<'_>,
    ) {
        let (origin, origin_points, places) = (drag.origin, drag.origin_points, drag.origin_places);
        self.resize_geometry(id, world, square, invert_snap, drag);
        self.carry_resized(id, &origin, origin_points, places);
    }

    /// Takes the joint of `id`, and the samples past its cut ends, where the resize has
    /// taken the rest of it: from `places`, as they were when the drag began.
    ///
    /// A path's are places among its points and are scaled as its points were, from its
    /// first point — through to the other side when the drag has turned it over. A
    /// shape's are places in its box and keep their share of it; a shape turned over is
    /// mirrored by the sign of its extent, and its joint with it
    /// (`scene/motion.rs` › `element_matrix`).
    ///
    /// Its acts are turned over with it (`scene/rig.rs` › `Places::turned_over`): from
    /// what they were when the drag began, as everything here is.
    ///
    /// Read off what the resize left, whichever kind of resize it was — a text's, a
    /// note's, a shape's — so there is one place this is done.
    fn carry_resized(
        &mut self,
        id: &str,
        origin: &crate::selection::Geometry,
        origin_points: Option<&[[f64; 2]]>,
        places: &Places,
    ) {
        if places.is_empty() {
            return;
        }
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        // How many times over `axis` of the ring has been scaled: read off the point that
        // was furthest out on it. A ring with no extent that way was not scaled.
        let ring_scale = |was: &[[f64; 2]], now: &[[f64; 2]], axis: usize| {
            was.iter()
                .zip(now)
                .max_by(|a, b| a.0[axis].abs().total_cmp(&b.0[axis].abs()))
                .filter(|(was, _)| was[axis].abs() > f64::EPSILON)
                .map_or(1.0, |(was, now)| now[axis] / was[axis])
        };
        let box_scale = |was: f64, now: f64| {
            if was.abs() > f64::EPSILON {
                now.abs() / was.abs()
            } else {
                1.0
            }
        };
        let ring = origin_points
            .zip(element.points.as_deref())
            .filter(|(was, now)| {
                crate::scene::is_point_based(&element) && !was.is_empty() && was.len() == now.len()
            });
        let (sx, sy) = match ring {
            Some((was, now)) => (ring_scale(was, now, 0), ring_scale(was, now, 1)),
            None => (
                box_scale(origin.width, element.width),
                box_scale(origin.height, element.height),
            ),
        };
        // Turned over — a path by its points, a shape by the sign of its extent — what it
        // does is mirrored with it, in its own box: along the axes it is turned to.
        let (by_x, by_y) = match ring {
            Some(_) => (sx < 0.0, sy < 0.0),
            None => (
                (origin.width < 0.0) != (element.width < 0.0),
                (origin.height < 0.0) != (element.height < 0.0),
            ),
        };
        let carried =
            places
                .mapped(|[x, y]| [x * sx, y * sy])
                .turned_over(by_x, by_y, element.angle);
        if Places::of(&element) != carried {
            carried.put_on(&mut element);
            self.scene.put(element);
        }
    }

    fn resize_geometry(
        &mut self,
        id: &str,
        world: Point,
        square: bool,
        invert_snap: bool,
        drag: ResizeDrag<'_>,
    ) {
        let ResizeDrag {
            handle,
            ratio,
            origin,
            origin_points,
            origin_places: _,
            label_font,
            sticky,
        } = drag;
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        if element.kind == DrawElementType::Text && element.container_id.is_none() {
            self.resize_text(element, world, square, handle, &origin);
            return;
        }
        if let Some(sticky) = sticky.filter(|_| crate::scene::sticky::is_sticky_note(&element)) {
            self.resize_sticky(element, world, square, handle, &origin, &sticky);
            return;
        }
        let latest = element.clone();
        // Measured from where the element was when the drag started, so the anchor is
        // fixed for the whole gesture. Reading the live element instead let the anchor
        // follow the pointer the moment the element turned through it.
        let mut from = element.clone();
        from.x = origin.x;
        from.y = origin.y;
        from.width = origin.width;
        from.height = origin.height;
        // A path's `x`, `y` is its first point, which need not be a corner of its box: it
        // is resized from the box its handles are drawn on, as the oracle's is
        // (`previousOrigin`, `resizeElements.ts@1118751f:848-851`). From its first point,
        // a handle taken where it is drawn flattened a line whose first point was not its
        // top-left.
        if let Some(points) = origin_points.filter(|points| !points.is_empty()) {
            let ring = ring_box(points);
            (from.x, from.y, from.width, from.height) = (
                origin.x + ring.x,
                origin.y + ring.y,
                ring.width,
                ring.height,
            );
        }
        // Images hold their proportions unless Shift is held; every other shape is the
        // other way round. A photograph stretched by accident is a mistake you often do
        // not notice until much later.
        let lock = crate::scene::locks_aspect_ratio(&from, square);
        // The oracle refuses to snap one turned element's resize
        // (`snapResizingElements`); `snap_resize` says so, and takes the pointer untouched.
        let world = self.snap_resize(
            std::slice::from_ref(&id.to_string()),
            handle,
            crate::scene::element_bounds(&from),
            world,
            !crate::math::are_roughly_equal(element.angle, 0.0),
            invert_snap,
        );
        let label = element
            .bound_text_id
            .as_deref()
            .and_then(|label| self.scene.get(label))
            .filter(|label| !label.is_deleted && label.kind == DrawElementType::Text)
            .cloned();
        // A shape holding a label is never made smaller than one line of it
        // (`resizeSingleElement`, `resizeElements.ts@1118751f:778-803`) — unless it keeps
        // its proportions, when the label's font scales instead.
        let min_size = match &label {
            Some(label) if !lock => {
                self.with_measure(|measure| crate::text::layout::min_container_size(label, measure))
            }
            // One unit, of its own: an element made at depth is far under one of the
            // world's to begin with (`DrawElement::unit`).
            _ => (element.unit(), element.unit()),
        };
        let geom = resize_element_within(
            &from,
            handle,
            world.x,
            world.y,
            min_size,
            if lock { ratio } else { None },
            self.alt_held,
        );
        element.x = geom.x;
        element.y = geom.y;
        element.width = geom.width;
        element.height = geom.height;
        // A shape is generated into its box, so the box is the whole story. A path *is*
        // its points, so the box on its own moves nothing that is drawn — the ring has to
        // be scaled to match, from the ring the drag started with.
        if let Some(points) = origin_points {
            scale_ring(&mut element, points, &geom);
        }
        // Resizing an arrow by its box places its ends, so they let go of their shapes, as
        // in Excalidraw (`packages/element/src/resizeElements.ts@1118751f:930-946`).
        if crate::scene::binding::is_binding_element(&element) {
            set_anchor(&mut element, End::Start, None);
            set_anchor(&mut element, End::End, None);
        }
        // Resized, a shape keeps its new height when its label is let go, labelled now or
        // not (`resetOriginalContainerCache`, `textElement.ts@1118751f:174`).
        self.forget_original_heights([id]);
        let Some(mut label) = label else {
            self.scene.put(element);
            self.apply_bindings();
            self.request_draw();
            return;
        };
        if lock {
            // The label's font follows its room (`:815-833`), or an arrow's width
            // (`:904-915`), from where the last move left them.
            let size = crate::text::layout::font_size_of(&label);
            let scale = if crate::scene::is_linear_element(&element) {
                element.width.abs() / latest.width.abs()
            } else {
                crate::text::layout::bound_text_max_width(&element, size)
                    / crate::text::layout::bound_text_max_width(&latest, size)
            };
            let next = size * scale;
            let floor = crate::selection::MIN_FONT_SIZE * crate::text::layout::unit_of(&label);
            if !(next.is_finite() && next >= floor) {
                return;
            }
            label.font_size = Some(next);
        } else if let Some((_, font)) = label_font.filter(|(id, _)| *id == label.id) {
            // Every other move starts from the font the label had at the press (`:805-814`),
            // so letting go of Shift gives it back.
            label.font_size = *font;
        }
        let flips = (
            (geom.width < 0.0) != (from.width < 0.0),
            (geom.height < 0.0) != (from.height < 0.0),
        );
        self.scene.put(element);
        self.relay_resized_label(label, handle, flips);
        self.apply_bindings();
        self.request_draw();
    }

    /// A note a multi-selection resize just scaled, laid out again as the oracle's
    /// `resizeMultipleElements` does (`resizeElements.ts@1118751f:1536-1550`): with the
    /// intent of the gesture, measured from the note as the frame captured it — a flip
    /// keeps its base height and ceiling.
    fn relay_group_resized_note(
        &mut self,
        id: &str,
        frame: &crate::selection::GroupFrame,
        handle: HandleKind,
        keep_aspect: bool,
        flips: (bool, bool),
    ) {
        use crate::scene::sticky::{sticky_resize_intent, StickyOrigin};
        let Some(note) = self.scene.get(id).filter(|el| !el.is_deleted).cloned() else {
            return;
        };
        let origin_of = |id: &str| {
            frame
                .origins
                .iter()
                .find(|(origin, _)| origin == id)
                .map(|(_, origin)| origin)
        };
        let Some(from) = origin_of(id) else {
            return;
        };
        let label = self
            .live_label(&note)
            .filter(|label| label.kind == DrawElementType::Text)
            .cloned();
        let origin = StickyOrigin {
            width: from.width.abs(),
            base_height: from.base_height.unwrap_or(from.height.abs()),
            ceiling: label.as_ref().map(|label| {
                origin_of(&label.id)
                    .and_then(|at| at.base_font_size.or(at.font_size))
                    .unwrap_or_else(|| crate::scene::sticky::label_ceiling(label, Some(&note)))
            }),
        };
        let intent = sticky_resize_intent(
            &note,
            &origin,
            sticky_handle(handle),
            keep_aspect,
            false,
            flips.0 || flips.1,
        );
        let laid = self.with_measure(|measure| {
            crate::text::layout::sticky_layout(&note, label.as_ref(), &intent, measure)
        });
        self.scene.put(laid.container);
        if let Some(text) = laid.text {
            self.scene.put(text);
        }
    }

    /// A single note resized by a handle (`resizeSingleElement`,
    /// `resizeElements.ts@1118751f:758-806`, `:951-966`).
    ///
    /// A corner keeps the note's proportions unless Shift is held — its label's ceiling
    /// scales with it — and a side is free unless Shift is (`App.tsx@1118751f:13642-13650`).
    /// It never goes below one line at its label's ceiling, or the floor without a label,
    /// and a proportional minimum scales both sides alike. Turned through its anchor it
    /// comes out the right way round, its box moved rather than negative. Then its layout
    /// runs with what the gesture asks it to keep, and its arrows follow.
    fn resize_sticky(
        &mut self,
        mut note: DrawElement,
        world: Point,
        shift: bool,
        handle: HandleKind,
        origin: &crate::selection::Geometry,
        sticky: &crate::scene::sticky::StickyOrigin,
    ) {
        use crate::scene::sticky::{
            sticky_min_size_at, sticky_resize_intent, STICKY_NOTE_MIN_SIZE,
        };
        // The note's own unit: its floor and its one line are the 100% note's, scaled.
        let unit = note.unit();
        let corner = matches!(
            handle,
            HandleKind::Ne | HandleKind::Nw | HandleKind::Se | HandleKind::Sw
        );
        let proportional = shift != corner;
        let mut from = note.clone();
        (from.x, from.y, from.width, from.height) =
            (origin.x, origin.y, origin.width, origin.height);
        let label = self
            .live_label(&note)
            .filter(|label| label.kind == DrawElementType::Text)
            .cloned();
        // One line at the ceiling the gesture began with. The oracle reads the live
        // label's (`resizeElements.ts@1118751f:770-778`), which a proportional move has
        // already scaled — so each move of an inward drag lowered the floor for the next,
        // and the note stopped where the pointer's step count left it.
        // The floor is the 100% note's, at this note's scale — once: `sticky_min_size_at`
        // takes the ceiling as it is stored and answers in the note's own units.
        let (min_width, min_height) = match &label {
            Some(label) => sticky_min_size_at(
                sticky
                    .ceiling
                    .unwrap_or_else(|| crate::scene::sticky::label_ceiling(label, Some(&note))),
                crate::scene::resolved_line_height(label),
                unit,
            ),
            None => (STICKY_NOTE_MIN_SIZE * unit, STICKY_NOTE_MIN_SIZE * unit),
        };
        let (origin_width, origin_height) = (origin.width.abs(), origin.height.abs());
        let aspect = (proportional && origin_width > 0.0 && origin_height > 0.0)
            .then_some(origin_width / origin_height);
        let min_size = match aspect {
            Some(_) => {
                let scale = (min_width / origin_width).max(min_height / origin_height);
                (origin_width * scale, origin_height * scale)
            }
            None => (min_width, min_height),
        };
        let geom = resize_element_within(
            &from,
            handle,
            world.x,
            world.y,
            min_size,
            aspect,
            self.alt_held,
        );
        (note.x, note.width) = if geom.width < 0.0 {
            (geom.x + geom.width, -geom.width)
        } else {
            (geom.x, geom.width)
        };
        (note.y, note.height) = if geom.height < 0.0 {
            (geom.y + geom.height, -geom.height)
        } else {
            (geom.y, geom.height)
        };
        let intent = sticky_resize_intent(
            &note,
            sticky,
            sticky_handle(handle),
            proportional,
            false,
            false,
        );
        self.forget_original_heights([note.id.as_str()]);
        let laid = self.with_measure(|measure| {
            crate::text::layout::sticky_layout(&note, label.as_ref(), &intent, measure)
        });
        self.scene.put(laid.container);
        if let Some(text) = laid.text {
            self.scene.put(text);
        }
        self.apply_bindings();
        self.request_draw();
    }

    /// `label` laid out again in the shape a resize just changed, and the shape grown back
    /// to hold it from the side the drag holds (`handleBindTextResize`,
    /// `textElement.ts@1118751f:155-247`): a north handle holds the bottom, the others the
    /// top — and the other way round once the drag has turned the shape through its
    /// anchor. A label too wide for its room widens the shape the same way from the side a
    /// west handle holds.
    fn relay_resized_label(&mut self, label: DrawElement, handle: HandleKind, flips: (bool, bool)) {
        if label.is_deleted {
            return;
        }
        let Some(container) = label
            .container_id
            .as_deref()
            .and_then(|id| self.scene.get(id))
            .filter(|container| !container.is_deleted)
            .cloned()
        else {
            return;
        };
        let north = matches!(handle, HandleKind::N | HandleKind::Ne | HandleKind::Nw);
        let west = matches!(handle, HandleKind::W | HandleKind::Nw | HandleKind::Sw);
        let keep = (
            if west != flips.0 { 1.0 } else { 0.0 },
            if north != flips.1 { 1.0 } else { 0.0 },
        );
        let laid = self.with_measure(|measure| {
            crate::text::layout::bound_text_resize(&label, &container, keep, measure)
        });
        if let Some(grown) = laid.container {
            self.scene.put(grown);
        }
        if self.scene.get(&laid.text.id) != Some(&laid.text) {
            self.scene.put(laid.text);
        }
    }

    /// A free text resized (`resizeSingleTextElement`, `resizeElements.ts@1118751f:
    /// 317-409`):
    ///
    /// - a corner, the top or the bottom scales the font and the box by the height asked
    ///   for (`:328-358`) — the lines are the same lines, scaled. A drag that would take
    ///   the font below [`MIN_FONT_SIZE`](crate::selection::MIN_FONT_SIZE), past the
    ///   anchor included, leaves the text as the last move had it, so it never turns
    ///   inside out;
    /// - a side fixes the width and wraps what was typed at it (`:360-408`), never
    ///   narrower than a space and the padding. The width is the one the lines were
    ///   wrapped at, so laying them out again gives the same lines; a glyph wider than
    ///   that hangs out of the box, as it does in the oracle.
    ///
    /// The corner opposite the handle stays put, turned or not (`getResizedOrigin`).
    fn resize_text(
        &mut self,
        latest: DrawElement,
        world: Point,
        square: bool,
        handle: HandleKind,
        origin: &crate::selection::Geometry,
    ) {
        use crate::selection::{next_box_size, MIN_FONT_SIZE};
        use crate::text::layout::keep_point;
        // Alt, as of the last move (`self.alt_held`): the box grows from its own centre,
        // which is where `getResizedOrigin`'s "center" anchor already sits for every
        // kind — `keep_point`'s (0.5, 0.5) is exactly that point, turned or not.
        let from_center = self.alt_held;
        let (next_width, next_height) = next_box_size(
            origin,
            latest.angle,
            handle,
            world.x,
            world.y,
            square,
            from_center,
        );
        let keep = if from_center {
            (0.5, 0.5)
        } else {
            text_resize_anchor(handle)
        };
        let mut next = latest.clone();
        if matches!(handle, HandleKind::E | HandleKind::W) {
            let laid = self.with_measure(|measure| {
                let min_width = crate::text::layout::min_text_width(&latest, measure);
                let mut fixed = latest.clone();
                fixed.auto_resize = Some(false);
                fixed.width = next_width.max(min_width);
                crate::text::layout::layout_text(&fixed, None, measure).text
            });
            let at = keep_point(origin, latest.angle, laid.width, laid.height, keep);
            next = laid;
            next.x = at.x;
            next.y = at.y;
        } else {
            if !(latest.height > 0.0 && latest.width.is_finite()) {
                return;
            }
            let ratio = next_height / latest.height;
            let size = crate::text::layout::font_size_of(&latest) * ratio;
            if !(size.is_finite() && size >= MIN_FONT_SIZE * crate::text::layout::unit_of(&latest))
            {
                return;
            }
            let width = latest.width * ratio;
            let at = keep_point(origin, latest.angle, width, next_height, keep);
            next.font_size = Some(size);
            next.width = width;
            next.height = next_height;
            next.x = at.x;
            next.y = at.y;
        }
        self.scene.put(next);
        self.apply_bindings();
        self.request_draw();
    }
}

/// The point of a text's box that a resize by `handle` keeps where it is, as fractions of
/// its width and height: the corner opposite the handle, and for a side the corner that
/// `getResizeAnchor` gives it (`resizeElements.ts@1118751f:580-619`) — the top-left for
/// the east, the bottom-right for the west, so a text wrapped from its west side grows
/// upward.
fn text_resize_anchor(handle: HandleKind) -> (f64, f64) {
    match handle {
        HandleKind::N | HandleKind::Nw | HandleKind::W => (1.0, 1.0),
        HandleKind::Ne => (0.0, 1.0),
        HandleKind::Sw => (1.0, 0.0),
        HandleKind::E | HandleKind::Se | HandleKind::S | HandleKind::Rotate => (0.0, 0.0),
    }
}

/// [`ResizeDrag`] as its drag holds it between moves, owned.
pub(super) struct ResizeStart {
    pub(super) ratio: Option<f64>,
    pub(super) origin: crate::selection::Geometry,
    pub(super) origin_points: Option<Vec<[f64; 2]>>,
    pub(super) origin_places: Places,
    pub(super) label_font: Option<(String, Option<f64>)>,
    pub(super) sticky: Option<crate::scene::sticky::StickyOrigin>,
}

/// Everything a resize drag remembers from the moment it began.
///
/// Grouped rather than passed one by one because they are one thing — the state of a
/// gesture in progress — and because every one of them exists for the same reason: a
/// resize must be measured from where the element *was*, never from where it has got to.
struct ResizeDrag<'a> {
    handle: HandleKind,
    ratio: Option<f64>,
    origin: crate::selection::Geometry,
    origin_points: Option<&'a [[f64; 2]]>,
    origin_places: &'a Places,
    label_font: Option<&'a (String, Option<f64>)>,
    sticky: Option<crate::scene::sticky::StickyOrigin>,
}

/// The points a resize offers to the snap: the corner the handle holds, or both ends of
/// the edge it holds.
///
/// The oracle's switch on the transform handle (`snapResizingElements`,
/// `snapping.ts@1118751f:1148-1183`), restated over [`HandleKind`]. Its `includes("e")`
/// spelling is a substring test on the handle's name, so a corner handle is on both
/// axes — which is the one thing that turns two points into one.
fn resize_snap_points(
    from: &crate::camera::WorldBounds,
    handle: HandleKind,
    at: Point,
) -> Vec<Point> {
    let mut xs = vec![from.min_x, from.max_x];
    let mut ys = vec![from.min_y, from.max_y];
    if handle.has_ew() {
        xs = vec![at.x];
    }
    if handle.has_ns() {
        ys = vec![at.y];
    }
    xs.into_iter()
        .flat_map(|x| ys.iter().map(move |y| Point { x, y: *y }))
        .collect()
}

/// The handle a resize holds, as far as a note's layout cares.
fn sticky_handle(handle: HandleKind) -> crate::scene::sticky::StickyHandle {
    crate::scene::sticky::StickyHandle {
        north: matches!(handle, HandleKind::N | HandleKind::Ne | HandleKind::Nw),
        south: matches!(handle, HandleKind::S | HandleKind::Se | HandleKind::Sw),
        east_or_west_side: matches!(handle, HandleKind::E | HandleKind::W),
    }
}

/// Scale a path's points so its ring follows the box the handle just dragged.
///
/// The awkward part is the anchor. A point-based element stores `points[0]` at `[0, 0]`
/// and puts `x`/`y` where that first point sits, so the ring's own box is offset from the
/// element's origin by however far the first point is from the ring's corner — and for a
/// bucket fill that offset is whatever vertex the region walk happened to start on. So
/// the points are scaled about `points[0]`, and then the origin is moved by exactly the
/// amount that scaling shifted the ring's corner, which puts the corner back where the
/// handle asked for it.
fn scale_ring(
    element: &mut DrawElement,
    origin_points: &[[f64; 2]],
    geom: &crate::selection::Geometry,
) {
    if origin_points.is_empty() {
        return;
    }
    // Measured from the ring the drag *started* with, never from the live one. The live
    // ring has already been scaled by every earlier move of this same gesture, so a scale
    // derived from it and then applied to the original points compounds: the second move
    // divides by a span the first move had already stretched, and the ring drifts away
    // from the box under the hand. A single-step drag cannot see this, which is why the
    // first test of it passed.
    let before = ring_box(origin_points);
    // A ring with no extent on an axis has no scale to speak of on it: leave it alone
    // rather than divide by zero and send every point to infinity.
    let sx = if before.width.abs() > f64::EPSILON {
        geom.width / before.width
    } else {
        1.0
    };
    let sy = if before.height.abs() > f64::EPSILON {
        geom.height / before.height
    } else {
        1.0
    };
    element.points = Some(
        origin_points
            .iter()
            .map(|p| [p[0] * sx, p[1] * sy])
            .collect(),
    );
    element.x = geom.x - before.x * sx;
    element.y = geom.y - before.y * sy;
    element.width = geom.width;
    element.height = geom.height;
}

/// The box a ring covers, relative to its own first point.
fn ring_box(points: &[[f64; 2]]) -> crate::scene::geometry::Rect {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    crate::scene::geometry::Rect {
        x: min_x,
        y: min_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}
