use crate::camera::Point;
use crate::edit::{expand_within, is_in_group};
use crate::engine::multi_linear::is_double_tap;
use crate::engine::{DrawEngine, Interaction, PointerKind};
use crate::freehand::Variability;
use crate::interaction::{is_linear_tool, is_shape_tool, DrawTool};
use crate::scene::binding::{set_anchor, End};
use crate::scene::{DrawElement, DrawElementType, Geometry, StrokeOptions};
use crate::selection::{hit_handle, selection_handles, HandleKind};

/// What the platform reports for a pointer that is down and cannot tell how hard: a
/// mouse, and a finger on most screens (Pointer Events, `pressure`).
pub const NO_PRESSURE: f64 = 0.5;

/// A pressure as it is written down: from 0 to 1, to a thousandth. A pen tells four
/// thousand levels at most and the width cannot show a thousandth of itself; written as
/// it comes — a 32-bit fraction in a 64-bit number — each would be seventeen digits in
/// every file.
pub(crate) fn recorded(pressure: f64) -> f64 {
    (crate::freehand::clean_pressure(pressure) * 1000.0).round() / 1000.0
}

/// Adds to a stroke being drawn how hard the pointer pressed at the point just added:
/// one pressure for each point, and never one without the other.
///
/// The first sample that differs from the press is what shows the device reads pressure
/// at all, and from then on the stroke is drawn from the record (`begin_freedraw`). A
/// stroke whose press began none — it was pressed as a mouse or a finger that cannot tell
/// would be (`pressed`) — begins it there, with every sample before it pressed as the press
/// was: it was a pen, and it had said so all along.
pub(crate) fn record_pressure(element: &mut DrawElement, pressure: f64, pressed: f64) {
    let points = element.points.as_ref().map_or(0, Vec::len);
    if element.pressures.is_none() {
        let pressed = recorded(pressed);
        if !pressure.is_finite() || recorded(pressure) == pressed {
            return;
        }
        element.pressures = Some(vec![pressed]);
    }
    let Some(pressures) = element.pressures.as_mut() else {
        return;
    };
    // A move that reports nothing readable is pressed as the one before it.
    let last = pressures.last().copied().unwrap_or(NO_PRESSURE);
    let pressure = if pressure.is_finite() {
        recorded(pressure)
    } else {
        last
    };
    pressures.resize(points.saturating_sub(1), last);
    pressures.push(pressure);
    if pressures.first().is_some_and(|first| *first != pressure) {
        element.simulate_pressure = None;
    }
}

/// Whether a stroke being drawn has shown that what draws it reads pressure: its width is then
/// its record's ([`record_pressure`]), and not worked out from the hand's speed.
pub(crate) fn reads_pressure(element: &DrawElement) -> bool {
    element.pressures.is_some() && element.simulate_pressure != Some(true)
}

/// Ends the record of a stroke's pressures at the release: kept when the device showed
/// that it reads pressure, and dropped when every sample said the same — the stroke is
/// then one a mouse drew, as the oracle drops the pressures of a simulated stroke
/// (`pressures = newElement.simulatePressure ? [] : …`, `App.tsx@1118751f:11686-11688`).
pub(crate) fn settle_pressures(element: &mut DrawElement) {
    let read = reads_pressure(element)
        && element
            .pressures
            .as_ref()
            .zip(element.points.as_ref())
            .is_some_and(|(pressures, points)| pressures.len() == points.len());
    if !read {
        element.pressures = None;
    }
    element.simulate_pressure = None;
}

impl DrawEngine {
    pub fn begin_pointer(&mut self, sx: f64, sy: f64, additive: bool, duplicate: bool) {
        // What the press selects is settled on the release, as the oracle captures at
        // pointer-up (`App.tsx@1118751f:12451-12464`): see `stamp.rs`.
        self.pointer_open = true;
        self.closing_press = false;
        self.track_pointer(sx, sy);
        self.begin_pointer_step(sx, sy, additive, duplicate);
        self.pressed_scene = None;
        // A press on the board is back to the drawing: the pose looked at is let go —
        // after the press has been read, so that what it landed on was found where it
        // was shown (`Self::element_at`).
        self.end_act_preview();
        self.refresh_live();
    }

    fn begin_pointer_step(&mut self, sx: f64, sy: f64, additive: bool, duplicate: bool) {
        // The press that lands where the finishing one did is the other half of its
        // double click; any other forgets the finished path.
        if !self
            .finished_by_press
            .as_ref()
            .is_some_and(|(_, at)| is_double_tap(*at, sx, sy))
        {
            self.finished_by_press = None;
        }
        // Snapped once, here, so every gesture that starts from a pointer position lands
        // on the grid together. Applying it per-tool is how one of them ends up exempt.
        let world = self.snap_gesture(self.screen_to_world(sx, sy));
        // …and then to the objects around it, for the tools the oracle gives that to; the
        // long form of why is on `snap_press` and the tool list on `snaps_press_origin`.
        let world = if self.snaps_press_origin() {
            self.snap_press(world)
        } else {
            world
        };
        if is_shape_tool(self.tool) {
            self.begin_shape(world);
            return;
        }
        if is_linear_tool(self.tool) {
            // Alt at the press, not as of the last move: with no button held, moves are
            // not reported, so that one can be long stale.
            self.alt_held = duplicate;
            self.begin_linear(world, Point { x: sx, y: sy });
            return;
        }
        match self.tool {
            DrawTool::Eraser => {
                let at = self.screen_to_world(sx, sy);
                self.clear_erasing();
                self.clear_cutting();
                let mode = self.eraser_mode();
                self.interaction = Some(Interaction::Erase { last: at, mode });
                match mode {
                    // A click is a dab: it takes what is under the ring.
                    super::EraserMode::Cut => self.cut_along(at, at),
                    super::EraserMode::Trim => self.trim_along(at, at),
                    super::EraserMode::Object => {
                        // The press marks what is under it whatever Alt says — a click
                        // erases it, Alt held or not, as Excalidraw's pointer-up does.
                        // Alt then governs the moves.
                        self.alt_held = false;
                        self.mark_along(at, at);
                    }
                }
                self.alt_held = duplicate;
            }
            // A freedraw press is the **raw** pointer, and is the one place the oracle
            // passes a bare `null` grid to `getGridPoint`
            // (`App.tsx@1118751f:9899-9902`; a `null` grid returns the point unchanged,
            // `packages/common/src/points.ts@1118751f:74-80`). It is unrounded *because*
            // the stroke's points are the raw pointer less this origin
            // (`:11181-11196`) — rounding the press alone would shift every point by up
            // to half a cell, which is the shake `points.ts:68` warns of. So the move
            // half goes with it, and neither is routed through the grid at all.
            DrawTool::Freedraw | DrawTool::AutoShape => {
                self.begin_freedraw(self.screen_to_world(sx, sy))
            }
            DrawTool::Text => self.begin_text(sx, sy, world),
            DrawTool::Lasso => {
                self.interaction = Some(Interaction::Lasso {
                    path: vec![world],
                    base: if additive {
                        self.selected_ids.clone()
                    } else {
                        Default::default()
                    },
                });
                if !additive {
                    // The level being edited outlives the empty selection a loop starts
                    // from, and the release resolves the loop at it (`select_caught`), as
                    // the oracle's does (`lasso/index.ts@1118751f:72-89`, `:119-127`). Cleared with
                    // the selection, a lasso inside a group took whole top-level groups.
                    let editing = self.editing_group_id.take();
                    self.clear_selection();
                    self.editing_group_id = editing;
                }
                self.request_draw();
            }
            DrawTool::Frame => self.begin_frame(world),
            DrawTool::StickyNote => self.begin_sticky(self.screen_to_world(sx, sy), world),
            // Nothing to do with a pointer. The image arrives from a file picker, and
            // until it does there is nothing to place — clicking must not start a
            // marquee either, or the selection changes behind the open dialog.
            DrawTool::Image | DrawTool::Embed => {}
            // The click *is* the gesture: there is nothing to drag, and starting a
            // marquee would change the selection under a fill that just happened.
            DrawTool::BucketFill => {
                if let Err(failure) = self.bucket_fill_at(sx, sy) {
                    self.report_fill_failure(failure);
                }
            }
            DrawTool::Laser => {
                // Deliberately the unsnapped point. A laser follows the cursor; snapping
                // it to the grid would make the beam jump between intersections while the
                // hand it is meant to be tracking moves smoothly.
                let exact = self.screen_to_world(sx, sy);
                self.interaction = Some(Interaction::Laser);
                self.laser.start(exact.x, exact.y, self.now_ms);
                self.request_draw();
            }
            DrawTool::Hand => {
                self.interaction = Some(Interaction::Pan {
                    last_x: sx,
                    last_y: sy,
                });
            }
            _ => self.begin_select(sx, sy, world, additive, duplicate),
        }
    }

    /// A frame is dragged out like a shape, but it is chrome rather than a drawing.
    ///
    /// It takes none of the current element style: a frame is always the same grey, at
    /// the same weight, with the same corners, so it reads as a boundary rather than as
    /// something someone drew. That is why this cannot just be another shape tool.
    fn begin_frame(&mut self, world: Point) {
        let size_scale = self.compute_size_scale();
        let mut element = self.create_element_with_dynamic_size(
            DrawElementType::Frame,
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            crate::scene::frame_style(),
            self.now_ms,
            size_scale,
        );
        element.name = Some(crate::scene::default_frame_name(self.scene.iter_ordered()));
        self.join_film(&mut element);
        let id = element.id.clone();
        self.scene.add(element);
        self.interaction = Some(Interaction::Draft {
            id,
            start: world,
            press: world,
            shift: false,
        });
        self.request_draw();
    }

    fn begin_shape(&mut self, world: Point) {
        let Some(kind) = crate::interaction::tool_to_element_type(self.tool) else {
            return;
        };
        let made = self.made_at(world);
        let style = self.next_style_made(made);
        let mut element = self.create_element_with_dynamic_size(
            kind,
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            style,
            self.now_ms,
            made.size_scale,
        );
        if kind == DrawElementType::Figure {
            element.figure = Some(self.next_figure.clone());
        }
        let id = element.id.clone();
        self.scene.add(element);
        self.interaction = Some(Interaction::Draft {
            id,
            start: world,
            press: world,
            shift: false,
        });
        self.request_draw();
    }

    /// A sticky note starts like a shape, 0×0 at the press, in the notes' own colours and
    /// always solid (`createGenericElementOnPointerDown` and `newStickyNoteElement`,
    /// `App.tsx@1118751f:10440-10486`, `newElement.ts@1118751f:230-243`). It is dated
    /// now, by the wall clock: the engine's own clock counts from the page's start.
    ///
    /// Only a note is dated. Every element of the oracle's carries `created`; ours would
    /// then change every element any board has ever sent, for a date only a note shows.
    fn begin_sticky(&mut self, press: Point, world: Point) {
        use crate::scene::sticky::{
            normalize_sticky_background, normalize_sticky_stroke, wall_clock_ms,
        };
        let made = self.made_at(world);
        let mut style = self.next_style_made(made);
        style.stroke_color = normalize_sticky_stroke(&self.next_sticky_stroke);
        style.background_color = normalize_sticky_background(&self.next_sticky_background);
        style.fill_style = crate::scene::FillStyle::Solid;
        let mut element = self.create_element_with_dynamic_size(
            DrawElementType::StickyNote,
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            style,
            self.now_ms,
            made.size_scale,
        );
        element.base_height = Some(0.0);
        element.created = Some(wall_clock_ms());
        let id = element.id.clone();
        self.scene.add(element);
        self.interaction = Some(Interaction::Draft {
            id,
            start: world,
            press,
            shift: false,
        });
        self.request_draw();
    }

    fn begin_linear(&mut self, world: Point, screen: Point) {
        // A path is already being placed: this press extends or ends it rather than
        // starting a second one on top.
        if self.multi_linear.is_some() {
            self.press_multi_linear(world, screen);
            return;
        }
        let Some(kind) = crate::interaction::tool_to_element_type(self.tool) else {
            return;
        };
        let made = self.made_at(world);
        let style = self.next_style_made(made);
        let mut element = self.create_element_with_dynamic_size(
            kind,
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            style,
            self.now_ms,
            made.size_scale,
        );
        if kind == DrawElementType::Arrow {
            self.style_new_arrow(&mut element);
        }
        element.points = Some(vec![[0.0, 0.0], [0.0, 0.0]]);
        if crate::scene::elbow::is_elbow(&element) {
            self.begin_elbow(&mut element, world);
        } else {
            // The tail binds on the same terms the head will, as Excalidraw's initial
            // binding does (`packages/excalidraw/components/App.tsx@1118751f:10325-10347`):
            // in or near a shape it orbits, aimed at the press and leaving by the outline;
            // with Alt it sits exactly where the press was.
            let (start, _) = self.drop_binding(&element, End::Start, world, false);
            set_anchor(&mut element, End::Start, start);
            set_anchor(&mut element, End::End, None);
        }
        self.bind_drag_origin = None;
        let id = element.id.clone();
        self.scene.add(element);
        self.interaction = Some(Interaction::Linear {
            id,
            start: world,
            pointer: world,
        });
        self.request_draw();
    }

    /// How hard the pointer is pressing, for the pointer event about to be reported: the
    /// platform's `PointerEvent.pressure`, as it came. The host forwards the number and
    /// nothing else; what it means is read here ([`Self::pen_reading`]).
    ///
    /// Reported before the press and before each move, as Alt and Ctrl are
    /// (`set_alt_held`), and read only by a freehand stroke.
    pub fn set_pointer_pressure(&mut self, pressure: f64) {
        self.pointer_pressure = pressure;
    }

    /// The pressure a press begins a stroke with, when that alone says the device may read
    /// one: a number above nothing and other than a half.
    ///
    /// A half is what the platform reports for a pointer that cannot tell — a mouse, most
    /// fingers — and is the oracle's own test: `const simulatePressure = event.pressure
    /// === 0.5` (`App.tsx@1118751f:9910`). Nothing at all is the same answer from the
    /// platforms that report a finger as 0. A pen can land on either, though, and is told
    /// by the first sample that differs ([`record_pressure`]).
    fn pen_reading(&self) -> Option<f64> {
        let pressure = self.pointer_pressure;
        (pressure.is_finite() && pressure > 0.0 && pressure != NO_PRESSURE)
            .then(|| recorded(pressure))
    }

    /// What is touching the board, for the press about to be reported: the platform's
    /// `PointerEvent.pointerType`. Told before the press, as the pressure is. **Not** worked
    /// out from the pressure: a finger on most screens says 1, which is a reading by
    /// [`Self::pen_reading`] and no pen.
    pub fn set_pointer_kind(&mut self, kind: PointerKind) {
        if self.pointer_kind != kind {
            self.pointer_kind = kind;
            // The Smoothing row shows what the next stroke gets, which follows the pointer.
            self.touch_style();
        }
    }

    /// The press just reported also shut a menu or a popover the host had open. With the pen
    /// in hand that press reaches the board like any other, and a stroke begun by it is a
    /// stroke; but a tap was only the shutting, and must not leave a dot
    /// (`pointer_end.rs` › `end_freedraw`). Said as well of a press the platform is taking
    /// away (`pointercancel`, a palm on the glass): no tap either.
    pub fn press_only_closes(&mut self) {
        self.closing_press = self.pointer_open;
    }

    /// How much the next stroke is smoothed, 0 to 1: what she chose, or until she does the
    /// oracle's two, by what draws — 0.5 for a mouse, 0.2 for a pen or a finger
    /// (`App.tsx@1118751f:9929-9932`). The slider is ours, a fresh design of 2026-12-30.
    pub fn pen_smoothing(&self) -> f64 {
        self.smoothing.unwrap_or(match self.pointer_kind {
            PointerKind::Mouse => crate::freehand::STREAMLINE,
            PointerKind::Pen | PointerKind::Touch => crate::freehand::STREAMLINE_PRECISE,
        })
    }

    /// Sets it for the strokes to come, held to 0 to 1, and says what was kept. A stroke
    /// already drawn is not touched: its points are stored smoothed.
    pub fn set_pen_smoothing(&mut self, smoothing: f64) -> f64 {
        if smoothing.is_finite() {
            self.smoothing = Some(smoothing.clamp(0.0, 1.0));
            self.touch_style();
        }
        self.pen_smoothing()
    }

    /// Whether the next stroke is one width or varies with the hand: what the Pressure row
    /// says, and Constant until something does (`currentItemStrokeVariability`,
    /// `packages/excalidraw/appState.ts@1118751f:39`).
    pub(super) fn next_variability(&self) -> Variability {
        self.next_style.variability.unwrap_or(Variability::Constant)
    }

    /// The first real pen sets the Pressure row to Variable, once, and says so — unless she
    /// has set the row herself. As the oracle does (`App.tsx@1118751f:8667-8676`), but at the
    /// first stroke rather than the first press of any tool: what it changes is a line.
    fn meet_pen(&mut self) {
        if self.pointer_kind == PointerKind::Pen && self.next_style.variability.is_none() {
            self.next_style.variability = Some(Variability::Variable);
            self.events.notice = Some(super::Notice::PenFollowsPressure);
            self.touch_style();
        }
    }

    fn begin_freedraw(&mut self, world: Point) {
        self.meet_pen();
        let made = self.made_at(world);
        let style = self.next_style_made(made);
        let mut element = self.create_element_with_dynamic_size(
            DrawElementType::Freedraw,
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            style,
            self.now_ms,
            made.size_scale,
        );
        element.points = Some(vec![[0.0, 0.0]]);
        element.stroke_options = Some(StrokeOptions {
            variability: self.next_variability(),
        });
        // A press with a pressure of its own begins a record of them, one for each
        // point, as the oracle's does (`pressures: simulatePressure ? [] :
        // [event.pressure]`, `App.tsx@1118751f:9937-9939`).
        //
        // Not yet read, though (`simulatePressure`): a device that reports one number
        // for the whole stroke — a finger on most screens, which says 1 — has told
        // nothing, and drawn from that the stroke would be a line of one width where a
        // finger's has always thinned with its speed. The record is read from the first
        // sample that differs (`record_pressure`), and a stroke that ends with none is a
        // stroke a mouse drew (`end_freedraw`). The oracle reads any press that is not a
        // half, and no stroke whose press is one.
        if let Some(pressure) = self.pen_reading() {
            element.pressures = Some(vec![pressure]);
            element.simulate_pressure = Some(true);
        }
        self.pressed_at = self.pointer_pressure;
        let id = element.id.clone();
        self.scene.add(element);
        self.interaction = Some(Interaction::Freedraw { id, start: world });
        self.request_draw();
    }

    /// Whether this tool's **press** snaps to the objects around it, as Excalidraw's
    /// `isActiveToolNonLinearSnappable` decides (`snapping.ts@1118751f:1402-1414`).
    ///
    /// It lists rectangle, ellipse, diamond, frame, magicframe, image and text — and not
    /// a line, not the selection, and not a sticky note. The first two absences are not
    /// omissions: this engine's linear tools draft from a grid-snapped press and nothing
    /// else, which is what the oracle's `getGridPoint` at
    /// `App.tsx@1118751f:10235-10239` does, and a sticky note is absent from the oracle's
    /// list itself.
    ///
    /// **The figure tool is ours and has no oracle at all** — `rg '"figure"'` over
    /// Excalidraw @1118751f finds nothing — so nothing in that list speaks for it. It
    /// drafts as an ordinary shape and is given the shape's answer, which is the
    /// conservative reading of a tool that behaves like one. Its sibling
    /// [`DrawTool::AutoShape`] drafts as a *stroke* and takes the stroke's rule, because
    /// that is what it is made of. Both are one line to change if the owner says otherwise.
    pub(crate) fn snaps_press_origin(&self) -> bool {
        is_shape_tool(self.tool) || matches!(self.tool, DrawTool::Frame | DrawTool::Text)
    }

    /// A press origin, already on the grid, pulled onto the nearest nearby object's box.
    ///
    /// The oracle's `originSnapOffset`. Its press origin is
    /// `originInGrid + originSnapOffset` (`App.tsx@1118751f:13388-13394`, and
    /// `dragElements.ts@1118751f:390-391`), where the grid's half is the `originInGrid` of
    /// `:9228-9236` and the object's half comes from the **hover's**
    /// `getSnapLinesAtPointer` (`:7866-7897`).
    ///
    /// The oracle computes it on hover so the user sees the alignment before pressing. The
    /// **rule** it is applying is the press, so that is where it is applied here: the
    /// preview is the part left out, and leaving it out changes when the shape appears to
    /// settle, not where it settles.
    ///
    /// The reach is the same `SNAP_DISTANCE / zoom` a move's is, and the candidates are
    /// the same reference boxes, because both come out of `getPointSnaps`.
    fn snap_press(&self, point: Point) -> Point {
        if !self.objects_snap_gesture(self.ctrl_held) {
            return point;
        }
        let snap = crate::interaction::snap_points(
            &[point],
            &self.snap_targets(|_| false),
            super::SNAP_PX / self.camera.scale,
        );
        Point {
            x: point.x + snap.dx,
            y: point.y + snap.dy,
        }
    }

    /// Starts a text gesture, without yet knowing which of the two it is.
    ///
    /// A click makes text that grows with what you type; a drag makes a column fixed to
    /// the width you dragged. Which one it was is only knowable on release, so the
    /// editor cannot open here the way it used to — `end_text` opens it, once the
    /// gesture has said how wide the thing is.
    fn begin_text(&mut self, sx: f64, sy: f64, world: Point) {
        let made = self.made_at(world);
        let element = self.new_text_element(
            Geometry {
                x: world.x,
                y: world.y,
                width: 0.0,
                height: 0.0,
            },
            made,
        );
        let id = element.id.clone();
        self.scene.add(element);
        let press = self.screen_to_world(sx, sy);
        self.interaction = Some(Interaction::TextDraft {
            id,
            start: world,
            press,
        });
        self.request_draw();
    }

    pub fn begin_pan(&mut self, sx: f64, sy: f64) {
        self.finished_by_press = None;
        self.interaction = Some(Interaction::Pan {
            last_x: sx,
            last_y: sy,
        });
    }

    /// What a transform of the selection carries: see [`crate::edit::carried_by`].
    ///
    /// Read from the selected elements alone — what is carried is always part of the
    /// selection — because this runs on every hover move over a multi-selection, and a
    /// walk of the whole board there cost the size of the board per move.
    pub(crate) fn carried_selection(&self) -> std::collections::HashSet<String> {
        // The tracing picture in hand is stored locked, and is what this hand moves.
        if let Some(id) = self.underlay_in_hand() {
            return std::collections::HashSet::from([id.to_owned()]);
        }
        crate::edit::carried_by(
            self.selected_ids.iter().filter_map(|id| self.scene.get(id)),
            &self.selected_ids,
            self.editing_group_id.as_deref(),
        )
    }

    /// The box a multi-selection's handles sit on: around what it carries, so a loose
    /// locked element is neither framed nor grabbed. `None` below two carried elements.
    ///
    /// Turned bounds (`scene_outline_bounds`), not the unturned union: with a turned
    /// element carried, the unturned union reached past what is actually drawn, so the
    /// frame drifted sideways on a flip instead of staying where the oracle's does
    /// (`docs/reference/resize.md` › the multi-selection frame).
    pub(crate) fn group_box(&self) -> Option<crate::camera::WorldBounds> {
        let ids = self.carried_selection();
        if ids.len() < 2 {
            return None;
        }
        crate::scene_outline_bounds(ids.iter().filter_map(|id| self.scene.get(id)))
    }

    /// What the current multi-selection carries, with its shared frame.
    fn group_frame(&self) -> Option<(Vec<String>, crate::selection::GroupFrame)> {
        let ids: Vec<String> = self.carried_selection().into_iter().collect();
        if ids.len() < 2 {
            return None;
        }
        let frame =
            crate::selection::GroupFrame::capture(ids.iter().filter_map(|id| self.scene.get(id)))?;
        Some((ids, frame))
    }

    /// Which handle of the multi-selection's frame sits under `world`: the four corners
    /// and rotation always, plus a cardinal side once the frame is large enough along
    /// that axis (`group_selection_handles`).
    ///
    /// Shared with the hover cursor, so what the pointer reports and what a press
    /// actually starts are decided by one piece of code, and with the painter
    /// (`PaintView::group_box` plus this same layout), so nothing is hit-testable that is
    /// not also drawn.
    pub(crate) fn group_handle_at(&self, world: Point) -> Option<HandleKind> {
        let b = self.group_box()?;
        let layout = self.handle_layout();
        let points = crate::selection::group_selection_handles(b, layout);
        hit_handle(&points, world.x, world.y, layout.hit)
    }

    /// Corner and rotation handles for a multi-element selection.
    ///
    /// Without this a group could only be moved: dragging its corner fell through to
    /// the hit test and started a marquee instead, so a multi-selection could never be
    /// scaled or turned.
    ///
    /// A resize carries the labels of what it resizes, so it can lay them out again from
    /// the fonts they started with (`resizeMultipleElements`,
    /// `packages/element/src/resizeElements.ts@1118751f:1499-1514`) — the live ones: a
    /// shape can still name a label someone else deleted. They ride inside the frame that
    /// is drawn, never widening it, so the corner opposite the handle holds where it is
    /// drawn.
    fn begin_group_transform(&self, press: Point) -> Option<Interaction> {
        let kind = self.group_handle_at(press)?;
        let (mut ids, frame) = self.group_frame()?;
        if kind == HandleKind::Rotate {
            return Some(Interaction::RotateGroup { ids, frame });
        }
        // A corner, or the middle of a side for a cardinal handle — where a side's grab
        // is measured from the middle, as a single element's is (`docs/reference/
        // resize.md` › "The grab offset").
        let corner = crate::selection::group_handle_point(kind, frame.bounds);
        let carried: std::collections::HashSet<String> = ids.iter().cloned().collect();
        let labels = crate::edit::with_labels(self.scene.iter_ordered(), &carried);
        ids.extend(labels.into_iter().filter(|id| {
            !carried.contains(id)
                && self
                    .scene
                    .get(id)
                    .is_some_and(|label| !label.is_deleted && label.kind == DrawElementType::Text)
        }));
        let frame = crate::selection::GroupFrame {
            bounds: frame.bounds,
            ..crate::selection::GroupFrame::capture(ids.iter().filter_map(|id| self.scene.get(id)))?
        };
        Some(Interaction::ResizeGroup {
            ids,
            handle: kind,
            frame,
            grab: Point {
                x: press.x - corner.x,
                y: press.y - corner.y,
            },
        })
    }

    /// Which resize or rotation handle of `single` is under `world`: one drawn, or — for
    /// a free text, whose sides have none — the side whose frame line it is on
    /// (`resizeTest`, `packages/element/src/resizeTest.ts@1118751f:62-121`). Shared with
    /// the hover cursor, so the cursor promises what a press does.
    pub(crate) fn resize_handle_at(
        &self,
        single: &crate::scene::DrawElement,
        world: Point,
    ) -> Option<HandleKind> {
        let layout = self.handle_layout();
        hit_handle(
            &selection_handles(single, layout),
            world.x,
            world.y,
            layout.hit,
        )
        .or_else(|| {
            (single.kind == DrawElementType::Text && single.container_id.is_none())
                .then(|| {
                    crate::selection::side_at(
                        single,
                        world.x,
                        world.y,
                        crate::selection::SIDE_RESIZING_PX / self.camera.scale,
                    )
                })
                .flatten()
        })
    }

    fn begin_select(&mut self, sx: f64, sy: f64, world: Point, additive: bool, duplicate: bool) {
        self.narrow_on_click = None;
        self.copy_on_drag = false;
        self.reopen_text_on_click = None;
        // Handles are hit where the pointer is, as the hover cursor reads them and as the
        // oracle does (`pointerDownState.origin`, `App.tsx@1118751f:9220`, `:9366-9404`):
        // hit where the grid put the press, a handle a few pixels off a grid line could not
        // be taken. Only what a gesture places is snapped.
        let press = self.screen_to_world(sx, sy);
        // No handle is taken off a thing a pose shows somewhere else (`rig.rs` ›
        // `selection_posed`): the press falls through to what is under it, as shown.
        let posed = self.selection_posed();
        // And nothing is picked up from where it is not (`Self::begin_press`): what the
        // pose being looked at shows somewhere other than where it rests.
        let shown_elsewhere = self.posed_now();
        if let Some(single) = self
            .single_selected()
            .filter(|_| self.selection_framed() && !posed)
        {
            if !self.locked_here(&single) {
                // Radius handles first. They sit *inside* the shape, so a press on one of
                // a filled rectangle would otherwise pick the whole shape up and move it.
                if let Some(corner) = self.radius_handle_at(press) {
                    self.begin_corner_radius(&single, corner, world);
                    return;
                }
                let world_tol = super::HANDLE_HIT_PX / self.camera.scale;

                // A line or arrow of two points is edited by its points, not a bounding
                // box, so the box handles never apply to it — Excalidraw gives one
                // circles on its ends and no selection rectangle at all. A longer one has
                // both, and the box handles are taken first (`App.tsx@1118751f:9406-9445`).
                // The five conditions behind that decision are
                // `offers_transform_handles`'.
                let handle = if self.offers_transform_handles(&single) {
                    // The same layout the painter uses, so a grab can only land on a
                    // handle that is actually on screen — and its own reach, which is
                    // sized to stay clear of the element so the outline still moves it.
                    self.resize_handle_at(&single, press)
                } else {
                    None
                };
                if handle.is_none() {
                    let handles = self.point_handles(&single);
                    if let Some(handle) =
                        crate::selection::linear::hit_handle(&handles, press.x, press.y, world_tol)
                    {
                        // A press on a point holds it, which is the gesture that makes a
                        // later Delete remove a point rather than the element
                        // (`LinearElementEditor.handlePointerDown`,
                        // `linearElementEditor.ts@1118751f:1204-1216`). Recorded on the
                        // press, as the oracle does — so dragging the point away still
                        // leaves it held, and a release without a move needs no special
                        // case. A midpoint is not a point, so it selects nothing.
                        if let crate::selection::LinearHandle::Point(index) = handle {
                            // A press on a point holds it, which is the gesture that makes a
                            // later Delete remove a point rather than the element
                            // (`LinearElementEditor.handlePointerDown`,
                            // `linearElementEditor.ts@1118751f:1204-1216`). Recorded on the
                            // press, as the oracle does — so dragging the point away still
                            // leaves it held, and a release without a move needs no special
                            // case.
                            self.select_point(&single.id, Some(index), additive);
                        }
                        if self.selecting_points_in_line_editor(&single.id, additive) {
                            // ...unless shift is held, which makes this a box over the
                            // points rather than a drag of one. See
                            // `selecting_points_in_line_editor` for the oracle's flag.
                            self.interaction = Some(Interaction::PointBox {
                                id: single.id,
                                start: press,
                            });
                            return;
                        }
                        self.interaction = Some(Interaction::LinearPoint {
                            id: single.id,
                            handle,
                        });
                        // The point pressed is filled in.
                        self.request_draw();
                        return;
                    }
                    // A press that reached the point branch and named no point, with no
                    // shift, leaves the points held as they were: the oracle's
                    // `clickedPointIndex > -1 || event.shiftKey` guard at `:1204` sits
                    // outside the assignment, so nothing is written at all.
                    self.select_point(&single.id, None, additive);
                }
                if handle == Some(HandleKind::Rotate) {
                    self.interaction = Some(Interaction::Rotate { id: single.id });
                    return;
                }
                if let Some(handle) = handle {
                    // From the unsnapped press, as the oracle measures it from the raw
                    // pointer-down (`App.tsx@1118751f:9406-9416`).
                    let edge =
                        crate::selection::handle_edge_point(&single, handle).unwrap_or(press);
                    let super::pointer_move::ResizeStart {
                        ratio,
                        origin,
                        origin_points,
                        origin_places,
                        label_font,
                        sticky,
                    } = self.resize_start(&single);
                    self.interaction = Some(Interaction::Resize {
                        id: single.id,
                        handle,
                        ratio,
                        origin,
                        origin_points,
                        origin_places: Box::new(origin_places),
                        grab: Point {
                            x: press.x - edge.x,
                            y: press.y - edge.y,
                        },
                        label_font,
                        sticky,
                    });
                    return;
                }
                // An arrow's label, last. Everything above has already said no: the box
                // handles, the point handles and the segment-midpoint knob. That is the
                // oracle's precedence exactly, its label losing to the handles sitting
                // under it so a labelled arrow can still be bent at its middle
                // (`App.tsx@1118751f:1149-1151`), and winning everywhere else, including
                // where it reaches past the arrow's own hit area.
                if let Some(grab) = self.label_grab(&single, press) {
                    self.interaction = Some(Interaction::LabelDrag {
                        id: single.id.clone(),
                        grab,
                    });
                    return;
                }
            }
        }
        // More than one element selected: the handles belong to the group's frame.
        if self.selected_ids.len() > 1 && !posed {
            if let Some(interaction) = self.begin_group_transform(press) {
                self.interaction = Some(interaction);
                return;
            }
        }

        let edge = self.pressed_scene.take();
        let hit = edge.and_then(|id| self.live_frame(&id));
        if let Some(hit) = hit.or_else(|| self.pressed_at(sx, sy)).cloned() {
            // A press on a text, or the shape of a label, that was *already* the sole
            // selection reopens it for typing at the click if the release turns out to be
            // one — `wasAddedToSelection` (`App.tsx@1118751f:12402-12428`). Read from the
            // selection as it is here, before anything below changes it: a hit this press
            // is about to select for the first time was added *by* it, not already there.
            if !additive
                && !duplicate
                && self.selected_ids.len() == 1
                && self.selected_ids.contains(&hit.id)
            {
                if let Some(id) = self.text_reopen_target(&hit, press) {
                    self.reopen_text_on_click = Some((id, world));
                }
            }
            // Ctrl or Cmd takes the one thing pressed, whatever it is in: its innermost
            // group is stepped into, and a drag from here is a band and carries nothing
            // (`App.tsx@1118751f:9614-9638`, `editGroupForSelectedElement`,
            // `groups.ts@1118751f:272-284`, `:10943-10950`). Not while a line is edited by its
            // points, which the oracle settles before it looks at the key (`:9592-9612`),
            // and not with Alt as well: that is the oracle's lasso, which is not here.
            if self.ctrl_held && !duplicate && self.editing_linear.is_none() {
                self.editing_group_id = hit.group_ids.first().cloned();
                self.set_selection([hit.id.clone()]);
                self.begin_band(world, Some(hit.id));
                return;
            }
            let kept = !self.selected_ids.contains(&hit.id)
                && !posed
                && self.press_is_on_selection(sx, sy, press);
            // Pressing something outside the group being edited steps back out of it,
            // before the selection is worked out — otherwise the click would be resolved
            // relative to a group it has nothing to do with and select nothing at all.
            //
            // By letting go of what is held, shift or not, which lets go of the group
            // too (`App.tsx@1118751f:9647-9658`): a shift-click that kept the pieces inside held
            // half of one group beside all of another. Not through `leave_group`, which
            // re-derives the selection: this click is about to compute its own, and a
            // re-derivation here would make the hit look already-selected and turn the
            // press into a drag of the wrong thing.
            if self
                .editing_group_id
                .as_deref()
                .is_some_and(|editing| !is_in_group(&hit, editing))
            {
                self.set_selection(Vec::new());
                // In the box of what was held there, it is still not taken by the press
                // (`App.tsx@1118751f:9649-9668`): nothing is held, so nothing is carried.
                if kept {
                    self.begin_band(world, Some(hit.id));
                    return;
                }
            }
            let editing = self.editing_group_id.clone();
            let hit_ids = expand_within(
                self.scene.iter_ordered(),
                [hit.id.clone()],
                editing.as_deref(),
            );
            // Not selected, and lying in what is: the selection stays and is what a drag
            // moves. Only a release with no drag before it takes what was hit
            // (`App.tsx@1118751f:9581-9590`, `:9665-9668`, `:10872-10925`, `:12191-12349`).
            if kept {
                let mut clicked = hit_ids;
                if additive {
                    clicked.extend(self.selected_beside(&hit));
                }
                self.narrow_on_click = Some(clicked);
                self.copy_on_drag = duplicate;
                self.begin_move(world);
                return;
            }
            if additive {
                let mut next = self.selected_ids.clone();
                let held = next.contains(&hit.id);
                if held {
                    next.retain(|id| !hit_ids.contains(id));
                } else {
                    next.extend(hit_ids);
                }
                if held {
                    // Taken out on the release, and only by a click: the oracle changes
                    // nothing on a shift-press over what is held (`App.tsx@1118751f:9664-9668`)
                    // and removes it on a release with no drag (`:12183-12260`). Taken
                    // out here, a shift-drag moved the rest and left this one behind.
                    self.narrow_on_click = Some(next);
                } else {
                    // Through the one door, so a shift-click that lets go of the last
                    // thing held lets go of the group being edited with it.
                    self.set_selection(next);
                }
            } else if !self.selected_ids.contains(&hit.id) {
                self.set_selection(hit_ids);
            } else if hit_ids != self.selected_ids {
                self.narrow_on_click = Some(hit_ids);
            }
            // Found where a pose shows it, and not where it is: selected, and not
            // picked up.
            if shown_elsewhere.contains_key(&hit.id) {
                self.begin_press(world);
                return;
            }
            self.copy_on_drag = duplicate;
            // A shift-press **on the line being edited** is a box over its points, even
            // when the press missed every handle and landed on the stroke: the oracle's
            // flag tests the element, not a handle (`:10898`). Without this the second half
            // of the gesture — dragging out from a point you did not press on — would fall
            // through to a move of the whole line.
            if self.selecting_points_in_line_editor(&hit.id, additive) {
                self.interaction = Some(Interaction::PointBox {
                    id: hit.id,
                    start: press,
                });
                self.request_draw();
                return;
            }
            self.begin_move(world);
            return;
        }
        // Nothing was hit — but the press may still be *inside what is selected*, which
        // the oracle hits as a whole: a selected element by its box, several by their
        // common box (`App.tsx@1118751f:6784-6808`, `:9791-9814`). A drag from there moves the
        // selection; a release without one was a click on nothing, and lets go of it
        // (`App.tsx@1118751f:12352-12395`).
        //
        // It matters because a shape with no fill is hit on its outline only, so the
        // middle of a selected empty rectangle is a hole, movable otherwise only by
        // aiming at a two-pixel line. Something else lying in the box is the branch above.
        // With Ctrl or Cmd nothing is moved, here as on a shape: a drag is a band
        // (`App.tsx@1118751f:10943-10950`).
        if !additive && (duplicate || !self.ctrl_held) && self.pointer_is_inside_selection(world) {
            // Inside its frame where a pose shows it: a click on nothing, as it is at
            // rest, and nothing to pick up — the selection is not there.
            if posed {
                self.narrow_on_click = Some(std::collections::HashSet::new());
                self.begin_press(world);
                return;
            }
            self.narrow_on_click = Some(std::collections::HashSet::new());
            self.copy_on_drag = duplicate;
            self.begin_move(world);
            return;
        }

        if !additive {
            self.clear_selection();
        }
        self.begin_band(world, None);
    }

    /// Starts the band of the selection tool: beside what is selected, or from a thing under
    /// the press that stays where it is ([`Interaction::Marquee`]).
    fn begin_band(&mut self, world: Point, from: Option<String>) {
        let base = match from {
            Some(_) => std::collections::HashSet::new(),
            None => self.selected_ids.clone(),
        };
        self.interaction = Some(Interaction::Marquee {
            start: world,
            current: world,
            base,
            from,
        });
        self.request_draw();
    }

    /// What stays selected beside `hit`, taken with Shift: everything but the frame it is in
    /// and what is grouped with that frame. A frame and a thing in it are never held together
    /// (`App.tsx@1118751f:12271-12315`).
    fn selected_beside(&self, hit: &DrawElement) -> Vec<String> {
        let frame = hit
            .frame_id
            .as_ref()
            .filter(|frame| self.selected_ids.contains(*frame))
            .and_then(|frame| self.scene.get(frame));
        self.selected_ids
            .iter()
            .filter(|id| {
                frame.is_none_or(|frame| {
                    **id != frame.id
                        && !self.scene.get(id).is_some_and(|el| {
                            frame.group_ids.iter().any(|group| is_in_group(el, group))
                        })
                })
            })
            .cloned()
            .collect()
    }

    /// Whether a press is on what is selected, whatever else it hits: in the common box of
    /// two or more (`isHittingCommonBoundingBoxOfSelectedElements`,
    /// `App.tsx@1118751f:9791-9814`), or on something selected — which one selected thing is
    /// anywhere in its own box (`someHitElementIsSelected`, `:9572-9580`; `hitElement`,
    /// `:6784-6808`).
    ///
    /// That box is turned with the thing and reaches no further than a click does
    /// (`hitElementBoundingBox`, `packages/element/src/collision.ts@1118751f:236-244`): the
    /// padded one of [`Self::pointer_is_inside_selection`] would hold on to the selection
    /// from a neighbour's edge. A line or arrow edited by its points has none
    /// (`hasBoundingBox`, `transformHandles.ts@1118751f:328-353`).
    fn press_is_on_selection(&self, sx: f64, sy: f64, press: Point) -> bool {
        if !self.selection_framed() {
            return false;
        }
        let reach = self.collision_tolerance();
        let on_one = self.element_at(sx, sy, reach, |el| {
            self.selected_ids.contains(&el.id) && !self.untouchable(el)
        });
        if on_one.is_some() {
            return true;
        }
        let Some(single) = self.single_selected() else {
            return self.pointer_is_inside_selection(press);
        };
        if self.locked_here(&single) || self.shows_point_handles(&single) {
            return false;
        }
        let centre = crate::scene::rotation_center(&single);
        let back =
            crate::selection::rotate_point(press.x - centre.x, press.y - centre.y, -single.angle);
        let (x, y) = (centre.x + back.x, centre.y + back.y);
        let bounds = crate::scene::element_bounds(&single);
        x >= bounds.min_x - reach
            && x <= bounds.max_x + reach
            && y >= bounds.min_y - reach
            && y <= bounds.max_y + reach
    }

    /// What a press at a screen point picks up: the topmost element under it that is ours
    /// to move, a label standing for its shape ([`Self::element_at`]) — unless a locked
    /// element lies over it and nothing under the point is selected. A locked element
    /// shields what is behind it (`hitElementMightBeLocked`, `App.tsx@1118751f:9488-9525`);
    /// reaching through, a press on a locked outline or text picked up whatever lay behind
    /// it. Shared with the hover cursor, so the cursor promises what a press does.
    ///
    /// The tracing picture in hand comes before anything over it: it is under her whole
    /// drawing, and pressing where a stroke lies would let go of it.
    pub(crate) fn pressed_at(&self, sx: f64, sy: f64) -> Option<&DrawElement> {
        let tolerance = self.collision_tolerance();
        // Only when there is one: a look for what is not there goes through the whole board.
        if self.underlay_in_hand().is_some() {
            if let Some(held) = self.element_at(sx, sy, tolerance, |el| self.is_adjusting(&el.id)) {
                return Some(held);
            }
        }
        let top = self.element_at(sx, sy, tolerance, |_| true)?;
        if !self.untouchable(top) {
            return Some(top);
        }
        let ours = |element: &DrawElement| !self.untouchable(element);
        if top.locked()
            && self
                .element_at(sx, sy, tolerance, |el| {
                    ours(el) && self.selected_ids.contains(&el.id)
                })
                .is_none()
        {
            return None;
        }
        self.element_at(sx, sy, tolerance, ours)
    }

    /// Whether a world point falls within the frame drawn around the current selection.
    ///
    /// The same box the painter outlines, so what you can grab is what you can see. The
    /// collision tolerance is added on top for the same reason it is added everywhere
    /// else: the frame is a line, and a line is not something anyone can aim at exactly.
    ///
    /// For one element as for several: the oracle hits a selected element anywhere in
    /// its box (`hitElement`, `App.tsx@1118751f:6784-6808`) and several in their common box
    /// (`isHittingCommonBoundingBoxOfSelectedElements`, `App.tsx@1118751f:9791-9814`). Except a
    /// line or arrow edited by its points, which has no box drawn round it and so none to
    /// grab (`hasBoundingBox`, `packages/element/src/transformHandles.ts@1118751f:328-353`).
    ///
    /// By reference: the hover cursor asks this on every move, and cloning the selection
    /// there cost the size of a select-all per move.
    ///
    /// **In a pose, the frame where it is shown** (`rig.rs` › `posed_selection`): the
    /// same question, asked of each selected thing as the pose shows it — and for one
    /// thing, of the point taken back through its turn, since a pose turns its frame.
    pub(crate) fn pointer_is_inside_selection(&self, world: Point) -> bool {
        if !self.selection_framed() {
            return false;
        }
        if self.selection_posed() {
            return self.pointer_is_inside_posed_selection(world);
        }
        let selected = || {
            self.selected_ids
                .iter()
                .filter_map(|id| self.scene.get(id))
                .filter(|el| !el.is_deleted)
        };
        // Also true of an empty selection.
        if selected().all(|el| self.locked_here(el)) {
            return false;
        }
        let mut live = selected();
        let first = live.next();
        let multi = live.next().is_some();
        if let (Some(single), false) = (first, multi) {
            if self.shows_point_handles(single) {
                return false;
            }
        }
        // Turned bounds for a multi-selection, matching the frame `group_box` draws and
        // hit-tests (`docs/reference/resize.md` › the multi-selection frame); a single
        // element keeps the box it always had here.
        let Some(bounds) = (if multi {
            crate::scene_outline_bounds(selected())
        } else {
            crate::scene_bounds(selected())
        }) else {
            return false;
        };
        let pad = self.handle_layout().frame_pad + self.collision_tolerance();
        world.x >= bounds.min_x - pad
            && world.x <= bounds.max_x + pad
            && world.y >= bounds.min_y - pad
            && world.y <= bounds.max_y + pad
    }

    /// [`Self::pointer_is_inside_selection`] while a pose shows the selection somewhere
    /// other than where it rests.
    fn pointer_is_inside_posed_selection(&self, world: Point) -> bool {
        let shown = self.shown_in_pose(&self.selected_ids, &self.posed_now());
        if shown.iter().all(|element| element.locked()) {
            return false;
        }
        let pad = self.handle_layout().frame_pad + self.collision_tolerance();
        let (bounds, at) = match shown.as_slice() {
            [single] => {
                if self.shows_point_handles(single) {
                    return false;
                }
                // Its frame is turned with it: the point, taken back through that turn.
                let centre = crate::scene::rotation_center(single);
                let back = crate::selection::rotate_point(
                    world.x - centre.x,
                    world.y - centre.y,
                    -single.angle,
                );
                (
                    crate::scene::element_bounds(single),
                    Point {
                        x: centre.x + back.x,
                        y: centre.y + back.y,
                    },
                )
            }
            several => match crate::scene_outline_bounds(several.iter()) {
                Some(bounds) => (bounds, world),
                None => return false,
            },
        };
        at.x >= bounds.min_x - pad
            && at.x <= bounds.max_x + pad
            && at.y >= bounds.min_y - pad
            && at.y <= bounds.max_y + pad
    }

    /// Whether the selection's frame is drawn, and so takes a press: not while what is
    /// selected is the text being typed, which the painter leaves unframed (`paint_view`,
    /// `text_session.rs`). Its handles and the box around it then offer nothing, to the
    /// cursor or to a press — the host ends the edit on a press on the board and lets go
    /// of it, as the oracle's selection is empty while it types
    /// (`App.tsx@1118751f:6509-6510`).
    pub(crate) fn selection_framed(&self) -> bool {
        self.editing_text_id()
            .is_none_or(|id| !self.selected_ids.contains(id))
    }

    /// What moving the selection moves, by drag or by arrow key: what it carries, plus
    /// everything a frame in it contains.
    ///
    /// A frame carries what it contains. Expanding the set here rather than moving
    /// children separately means one code path moves everything: the children snap,
    /// re-bind and undo exactly as they would if you had selected them yourself.
    ///
    /// Locked children included, as a group's locked members are: the oracle adds every
    /// child of a dragged frame with no lock filter (`packages/element/src/
    /// dragElements.ts@1118751f:75-84`), and one left behind would sit outside the frame that
    /// still claims it. A child a peer holds stays where they have it: what a peer holds
    /// is untouchable, and moving it anyway left the two sides stamping the same version.
    pub(crate) fn moving_selection(&self) -> std::collections::HashSet<String> {
        let mut moving = self.carried_selection();
        let children: Vec<String> = moving
            .iter()
            .filter(|id| self.scene.get(id).is_some_and(crate::scene::is_frame))
            .flat_map(|id| crate::scene::frame_children(self.scene.iter_ordered(), id))
            .filter(|child| !self.held.contains_key(child))
            .collect();
        moving.extend(children);
        moving
    }

    /// A press that **picks nothing up**: on a thing, or inside the frame of one, that a
    /// pose shows somewhere other than where it rests (`rig.rs` › `posed_now`).
    ///
    /// The press lets the pose go ([`Self::begin_pointer`]), so the thing is back where
    /// it rests before the first move of a drag — and a drag begun where it was shown
    /// would be moving, from somewhere else on the board, a thing that is no longer
    /// under the pointer: after "Move it to…" a figure pressed where it stood jumped
    /// back to where it was drawn and was dragged from there, 340 pixels from the hand.
    /// The same reason no handle is taken there (`rig.rs` › `selection_posed`). So the
    /// press is a click and no more: it selects what it landed on, or lets go of the
    /// selection inside whose frame it landed, exactly as a click at rest does — and a
    /// drag from it moves nothing. The thing is then where it is, to be picked up.
    ///
    /// A move of nothing, so that the release settles the click as a move's does.
    fn begin_press(&mut self, world: Point) {
        self.interaction = Some(Interaction::Move {
            ids: Vec::new(),
            start: world,
            origins: std::collections::HashMap::new(),
            static_bounds: Vec::new(),
            hand: super::membership::Hand::default(),
            landing: None,
        });
        self.request_draw();
    }

    pub(super) fn begin_move(&mut self, world: Point) {
        let mut moving = self.moving_selection();
        self.pin_elbows(&mut moving);
        let origins: std::collections::HashMap<String, Point> = moving
            .iter()
            .filter_map(|id| {
                let element = self.scene.get(id)?;
                Some((
                    id.clone(),
                    Point {
                        x: element.x,
                        y: element.y,
                    },
                ))
            })
            .collect();
        // By reference: this runs once per drag-start but touches every element in the
        // document, and cloning them only to read four numbers off each was the single
        // most expensive thing about picking up a shape on a large board.
        //
        // Once, here, rather than per frame: the viewport does not move during a drag.
        // The culling itself, and the two reasons for it, are in `snap_targets` — which
        // drawing and resizing now share, so the candidate set is gathered one way.
        let static_bounds = self.snap_targets(|id| moving.contains(id));
        self.interaction = Some(Interaction::Move {
            ids: origins.keys().cloned().collect(),
            start: world,
            origins,
            static_bounds,
            hand: super::membership::Hand {
                carried: self.carried_selection(),
                editing: self.editing_group_id.clone(),
            },
            landing: None,
        });
        self.request_draw();
    }

    /// The text a click at `press` on `hit` reopens for typing: `hit` itself if it
    /// already is one, else its shape's label, but only when the label — not merely the
    /// shape — is what the press landed on: `getSelectedTextEditingContainerAtPosition`
    /// requires `getTextElementAtPosition` (`getElementAtPosition` with
    /// `includeBoundTextElement`) to resolve to that same label
    /// (`App.tsx@1118751f:6551-6582`), i.e. the topmost thing under the press, labels
    /// counted, must be the label itself — a text is hit on its box, like
    /// [`Self::element_at`] hits one. A click elsewhere on the shape (its outline, a
    /// corner) selects it and stops there; only a second click on the label reopens it.
    /// Filtered exactly as [`Self::edit_selected_text`] filters otherwise (deleted,
    /// locked, held by a peer, or a label of a shape that is).
    fn text_reopen_target(&self, hit: &DrawElement, press: Point) -> Option<String> {
        let text = if hit.kind == DrawElementType::Text {
            hit.clone()
        } else {
            let text = self.scene.get(hit.bound_text_id.as_deref()?)?.clone();
            if !crate::hit_test_element(&text, press.x, press.y, self.collision_tolerance()) {
                return None;
            }
            text
        };
        (!text.is_deleted && !self.untouchable(&text) && !self.in_untouchable_shape(&text))
            .then_some(text.id)
    }

    /// Where in `element`'s label a press at `world` landed: the press measured from the
    /// label's centre, which is the whole of `boundTextGrabOffset`
    /// (`linearElementEditor.ts@1118751f:1170-1176`).
    ///
    /// `None` unless the press is on the label of an **arrow**: the oracle's guard is
    /// `boundTextElement && isArrowElement(element)`
    /// (`linearElementEditor.ts@1118751f:1157-1165`), so a line's label is not draggable
    /// and neither is anything but a text. Read with [`crate::hit_test_element`], the same
    /// test [`Self::text_reopen_target`] reads, because it is the oracle's
    /// `hitElementBoundText` and a text is hit on its box. Nor where its frame hides it, as no
    /// press finds it there ([`Self::element_at`]).
    pub(crate) fn label_grab(&self, element: &DrawElement, world: Point) -> Option<Point> {
        if !crate::scene::binding::is_binding_element(element) {
            return None;
        }
        let label = self.live_label(element)?;
        if !crate::hit_test_element(label, world.x, world.y, self.collision_tolerance())
            || !self.in_sight_at(label, world, false, &self.sight())
        {
            return None;
        }
        let centre = Point {
            x: label.x + label.width / 2.0,
            y: label.y + label.height / 2.0,
        };
        Some(Point {
            x: world.x - centre.x,
            y: world.y - centre.y,
        })
    }
}
