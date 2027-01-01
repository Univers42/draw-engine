use std::collections::HashSet;

use crate::camera::Point;
use crate::engine::{DrawEngine, Interaction};
use crate::freehand::points_bounds;
use crate::interaction::DrawTool;
use crate::scene::is_path_a_loop_within;
use crate::selection::{elements_in_marquee_among, marquee_rect, LassoMode};

/// World units the pointer must travel before a drag counts as a marquee rather than a
/// click. Small enough that a deliberate rubber-band always registers, large enough to
/// absorb the jitter of a mouse being clicked.
const MARQUEE_MIN_DRAG: f64 = 2.0;

/// How wide a text gesture has to be before it means "a column this wide" rather than
/// "put the caret here". Wider than [`MARQUEE_MIN_DRAG`] because the consequence of
/// getting it wrong is worse: a marquee that selects nothing costs a click, a column
/// four pixels wide costs a retype.
const TEXT_BOX_MIN_DRAG: f64 = 12.0;

impl DrawEngine {
    pub fn end_pointer(&mut self) {
        self.end_pointer_step();
        self.pointer_open = false;
        self.settle_selection();
        self.refresh_live();
    }

    /// The pointer was let go at `(sx, sy)` on the canvas, pressed as last reported
    /// ([`Self::set_pointer_pressure`]). Every gesture ends as it does at
    /// [`Self::end_pointer`], which is the end of one nobody saw let go, but a stroke: it
    /// reaches the release (`App.tsx@1118751f:11670-11698`).
    ///
    /// The oracle adds the point wherever the release is. Here a stroke whose width is not the
    /// pen's gets none where it last moved: it would be the same place twice, which paints the
    /// same to the pixel, and its last move is put there instead (`end_freedraw`).
    pub fn release_pointer(&mut self, sx: f64, sy: f64) {
        if let Some(Interaction::Freedraw { id, start }) = &self.interaction {
            let further_on = self.pointer_at != Some(Point { x: sx, y: sy });
            let (id, start) = (id.clone(), *start);
            if further_on
                || self
                    .scene
                    .get(&id)
                    .is_some_and(super::pointer::reads_pressure)
            {
                self.draw_to_release(&id, start, sx, sy);
            }
        }
        self.end_pointer();
    }

    /// Adds to the stroke the point it was let go at. A pen's last move stays where it was
    /// smoothed to, short of the release, so the line thins over what is between them, as the
    /// oracle's does (it smooths as it paints, and ends on the release as it is).
    ///
    /// Its pressure joins a record there is and begins none: a lifted mouse presses 0 where
    /// it pressed a half all along, and that is not a device that reads pressure
    /// (`newElement.simulatePressure ? [] : [...newElement.pressures, childEvent.pressure]`).
    fn draw_to_release(&mut self, id: &str, start: Point, sx: f64, sy: f64) {
        self.track_pointer(sx, sy);
        let at = self.screen_to_world(sx, sy);
        let pressure = self.pointer_pressure;
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        let Some(points) = element.points.as_mut() else {
            return;
        };
        points.push([at.x - start.x, at.y - start.y]);
        if let Some(pressures) = element.pressures.as_mut() {
            let last = pressures.last().copied().unwrap_or_default();
            pressures.push(if pressure.is_finite() {
                super::pointer::recorded(pressure)
            } else {
                last
            });
        }
        self.scene.put(element);
    }

    fn end_pointer_step(&mut self) {
        // Where an elbow arrow's end was dragged to, which its release binds on.
        let released_at = self.binding_point;
        // The binding hint belongs to the drag, not to the document.
        self.clear_binding_suggestion();
        let Some(it) = self.interaction.take() else {
            return;
        };
        self.snap_guides.clear();
        match it {
            Interaction::Draft {
                id,
                start,
                press,
                shift,
            } => {
                if self
                    .scene
                    .get(&id)
                    .is_some_and(crate::scene::sticky::is_sticky_note)
                {
                    self.end_sticky(&id, start, press, shift);
                } else {
                    self.end_draft(&id);
                }
            }
            Interaction::TextDraft { id, press, .. } => self.end_text(&id, press),
            Interaction::Linear { id, start, pointer } => self.end_linear(&id, start, pointer),
            // The release is what places a point. Committing on the press instead would
            // freeze it where the button went down, so it could never be nudged before
            // being let go of.
            Interaction::MultiLinearPress => self.commit_multi_point(),
            Interaction::CornerRadius { id, .. } => self.end_corner_radius(&id),
            Interaction::Freedraw { id, start } => self.end_freedraw(&id, start),
            Interaction::Erase {
                mode: super::EraserMode::Object,
                ..
            } => self.erase_marked(),
            // A cut and a trim are written the same way: what is left, as one step.
            Interaction::Erase { .. } => self.commit_cut(),
            Interaction::Lasso { path, base } => {
                // The engine decides what the loop caught, not the host: this is
                // geometry, and every frontend on this engine must answer it the same.
                let mut ids = base;
                ids.extend(crate::selection::lasso::elements_in_lasso_at(
                    self.scene.iter_ordered(),
                    &path,
                    LassoMode::Contain,
                    self.unit(),
                ));
                self.select_caught(ids);
                self.settle_tool();
            }
            Interaction::Laser => {
                // The stroke is finished, not gone: it keeps fading on its own, so the
                // frame loop has to stay awake until it has.
                self.laser.end();
                self.request_draw();
                // Deliberately no `settle_tool`. The laser is a mode you stay in while
                // presenting — Excalidraw keeps it selected too — and a tool that
                // reverted to Select after every flick would be unusable for it.
            }
            Interaction::Marquee {
                start,
                current,
                base,
                from,
            } => {
                // A click that hit nothing is not a marquee. Without this, releasing
                // without dragging leaves a zero-area rect, and a zero-area rect
                // "overlaps" any bounding box containing the point — so clicking empty
                // space well away from a diagonal line still selected it, because the
                // click fell inside the line's bounding box. Lines and arrows felt
                // grabby for exactly this reason.
                let ids = self.held_by_band(start, current, base, from.as_deref());
                self.select_caught(ids);
            }
            Interaction::LinearPoint { id, handle }
                if self
                    .scene
                    .get(&id)
                    .is_some_and(crate::scene::elbow::is_elbow) =>
            {
                self.end_elbow_handle(&id, handle, released_at);
                self.let_go_of_a_line(&id);
                self.settle_gesture();
            }
            Interaction::LinearPoint { id, .. } => {
                self.let_go_of_a_line(&id);
                self.settle_gesture();
            }
            // The oracle's `pointerDownState.drag.hasOccurred`: a press on a label that
            // never travelled is a **click** on the label, which is how it is reopened for
            // typing (`App.tsx@1118751f:11564`, `:11622`). Anything that did travel is one
            // step of history and nothing else.
            Interaction::LabelDrag { .. } => {
                if let Some((id, at)) = self.reopen_text_on_click.take() {
                    self.reopen_text_at(&id, at);
                } else {
                    self.settle_gesture();
                }
            }
            Interaction::Move {
                ids, hand, landing, ..
            } => {
                self.renormalize_elbows_of(&ids);
                self.settle_drag(landing, &hand);
                self.settle_gesture();
                // Still pending only if the pointer never moved: a click.
                if let Some(ids) = self.narrow_on_click.take() {
                    self.set_selection(ids);
                }
                if let Some((id, at)) = self.reopen_text_on_click.take() {
                    self.reopen_text_at(&id, at);
                }
            }
            _ => self.settle_gesture(),
        }
    }

    /// What a band from `start` to `to` holds: what the press kept (`base`) and what it
    /// encloses — or, pressed on something it did not carry off (`from`), that thing for as
    /// long as it encloses nothing.
    pub(super) fn held_by_band(
        &self,
        start: Point,
        to: Point,
        base: HashSet<String>,
        from: Option<&str>,
    ) -> HashSet<String> {
        let rect = marquee_rect(start.x, start.y, to.x, to.y);
        let least = MARQUEE_MIN_DRAG * self.unit();
        let dragged =
            (rect.max_x - rect.min_x).abs() > least || (rect.max_y - rect.min_y).abs() > least;
        let mut ids = base;
        let kept = ids.len();
        if dragged {
            // By reference: this used to clone the whole document twice, once to
            // test the rectangle against it and once to expand groups.
            ids.extend(elements_in_marquee_among(
                self.scene.iter_ordered().filter(|el| !self.untouchable(el)),
                rect,
            ));
        }
        if let Some(from) = from {
            if ids.len() == kept {
                ids.insert(from.to_owned());
            } else {
                ids.remove(from);
            }
        }
        ids
    }

    /// Commits what a move, resize, rotation or point drag did to the scene.
    ///
    /// Which frame a dragged thing is in is settled before this ([`Self::settle_drag`]), and
    /// only a drag asks: what is resized or turned stays in the frame it was in and joins none
    /// (`App.tsx@1118751f:12096-12102`, `frame.ts@1118751f:845-855`).
    fn settle_gesture(&mut self) {
        self.settle_changed_frames();
        self.apply_bindings();
        self.push_history();
        self.request_draw();
    }

    fn end_draft(&mut self, id: &str) {
        let is_frame = self.scene.get(id).is_some_and(crate::scene::is_frame);
        // A frame needs more than a click's worth of drag to be worth keeping: below
        // this it captures nothing and is almost impossible to grab again.
        //
        // Both floors are judged at the camera's scale, as the gesture was made: two drawing
        // units are two hundred pixels of drag at 10,000%, where a plainly meant box was
        // thrown away. Not at the element's own (`size_scale`), which inside a scene is a
        // pixel of the video and says nothing of how far the hand went.
        let hand = self.compute_size_scale().unwrap_or(1.0);
        let too_small = match self.scene.get(id) {
            Some(element) if is_frame => {
                let floor = crate::scene::FRAME_MIN_SIZE * hand;
                element.width.abs() < floor && element.height.abs() < floor
            }
            Some(element) => {
                let floor = 2.0 * hand;
                element.width < floor && element.height < floor
            }
            None => false,
        };
        if too_small {
            self.scene.discard(id);
            self.set_tool(DrawTool::Select);
            self.request_draw();
            return;
        }
        if is_frame {
            // Drawing a frame over existing work adopts it. This is the whole point of
            // the tool, and it is why capture is on containment rather than overlap:
            // a frame that swept in everything it merely touched would take the
            // neighbouring diagram with it.
            self.settle_frame(id);
            // And it is where she is now: a scene is made to be drawn in.
            self.now_drawing_in(Some(id.to_string()));
        }
        self.settle_tool();
        self.set_selection(vec![id.to_string()]);
        self.push_history();
    }

    /// Settles a new sticky note (`App.tsx@1118751f:11812-11890`). A gesture under the drag
    /// threshold is a click: the default square, centred on the press and then snapped. A
    /// drag keeps its size, grown to the least that holds one line at the next text's size
    /// — or the note would grow on the first keystroke — and squared unless Shift was
    /// held, growing away from the far edge the drag left where it was.
    ///
    /// Then the note is its own step of undo, and the tool, unless it is locked, gives way
    /// to typing into it. Its label is not made here: `edit_label` makes it, and a label
    /// left empty is thrown away with no trace.
    fn end_sticky(&mut self, id: &str, start: Point, press: Point, shift: bool) {
        use crate::scene::sticky::{sticky_min_size, DEFAULT_STICKY_NOTE_SIZE};
        let Some(mut note) = self.scene.get(id).cloned() else {
            return;
        };
        let zoom = self.camera.scale;
        let click = note.width * zoom < super::DRAGGING_THRESHOLD_PX
            && note.height * zoom < super::DRAGGING_THRESHOLD_PX;
        // A dynamic-size note is the 100% note at its scale (`size_scale`).
        let scale = note.size_scale.unwrap_or(1.0);
        if click {
            let size = DEFAULT_STICKY_NOTE_SIZE * scale;
            // Centred on the raw press, then the grid — and Ctrl takes the grid away, the
            // oracle's `childEvent[KEYS.CTRL_OR_CMD] ? null : this.getEffectiveGridSize()` at
            // `App.tsx@1118751f:11825`. Half the default size need not be on the grid, so the
            // snap comes after the centring and not before it.
            let at = self.snap_gesture(Point {
                x: press.x - size / 2.0,
                y: press.y - size / 2.0,
            });
            (note.x, note.y, note.width, note.height) = (at.x, at.y, size, size);
        } else {
            let line_height = crate::text::font::family(self.next_font_family)
                .map_or(crate::render::TEXT_LINE_HEIGHT, |family| family.line_height);
            let (min_width, min_height) =
                sticky_min_size(self.next_font_size_in(self.next_unit()), line_height);
            let mut width = note.width.max(min_width * scale);
            let mut height = note.height.max(min_height * scale);
            if !shift {
                width = width.max(height);
                height = width;
            }
            note.x = if note.x < start.x {
                start.x - width
            } else {
                note.x
            };
            note.y = if note.y < start.y {
                start.y - height
            } else {
                note.y
            };
            note.width = width;
            note.height = height;
        }
        note.base_height = Some(note.height);
        self.scene.put(note.clone());
        if self.tool_locked {
            self.clear_selection();
            self.push_history();
            self.request_draw();
            return;
        }
        self.settle_tool();
        self.set_selection(vec![id.to_string()]);
        self.push_history();
        self.edit_label(&note);
        self.request_draw();
    }

    /// Decides which text gesture just happened, and opens the editor for it.
    ///
    /// Below `TEXT_BOX_MIN_DRAG` the gesture was a click and the element auto-sizes;
    /// above it, the box that was dragged out is the column, fixed to that width.
    ///
    /// The threshold is not cosmetic. A click is never perfectly still, and without it a
    /// two-pixel wobble would produce a two-pixel column that wraps every character onto
    /// its own line — indistinguishable from a click to the person who made it, and the
    /// worst of the available outcomes.
    fn end_text(&mut self, id: &str, press: Point) {
        let Some(mut element) = self.scene.get(id).cloned() else {
            return;
        };
        // At the camera's scale, as the hand made it: see `end_draft`.
        let hand = self.compute_size_scale().unwrap_or(1.0);
        let dragged = element.width.abs() >= TEXT_BOX_MIN_DRAG * hand;
        if dragged {
            element.auto_resize = Some(false);
            element.width = element.width.abs();
            // One line to start with. The height follows the text from here on, because
            // a column's height is a consequence of its width, never a thing you set.
            element.height = crate::text::layout::font_size_of(&element)
                * crate::scene::resolved_line_height(&element);
        } else {
            // Put back the click-sized box `begin_text` could not commit to — its first
            // line centred on the click, or, with the grid on, its top-left grid point
            // (`text_creation_point`). From `press`, the unsnapped position, not `start`:
            // the oracle floors the raw scene point, and `start` is already rounded to
            // the grid by the per-gesture snap every gesture shares. The width first: the
            // box is placed by its anchor, which is as far along it as its alignment says.
            element.width = 4.0 * element.unit();
            let at = self.text_creation_point(&element, press);
            element.x = at.x;
            element.y = at.y;
            element.height = crate::text::layout::font_size_of(&element);
        }
        self.scene.put(element.clone());
        self.set_selection(vec![id.to_string()]);
        self.request_text_edit(&element, None);
        self.settle_tool();
    }

    /// The fork between a linear tool's two gestures, decided on release.
    ///
    /// Above [`LINEAR_CLICK_PX`] of travel the gesture was a **drag**: one segment, drawn
    /// and done, which is what this always used to do. Below it, it was a **click**, and a
    /// click starts a path that keeps taking points — so the element it left behind is
    /// handed to `begin_multi_linear` rather than thrown away for being too small.
    ///
    /// Measured in screen pixels from the press to the release, because the threshold is a
    /// statement about the hand rather than about the drawing. Read off the drawing, a
    /// bound arrow — its ends pulled onto two outlines a few pixels apart, or collapsed
    /// between overlapping shapes — turned a real drag into a click, and a drag past the
    /// threshold was thrown away as too small once zoomed in far enough.
    fn end_linear(&mut self, id: &str, start: Point, pointer: Point) {
        if self.scene.get(id).is_none() {
            return;
        }
        let travelled = (pointer.x - start.x).hypot(pointer.y - start.y) * self.camera.scale;
        if travelled < super::LINEAR_CLICK_PX {
            self.begin_multi_linear(id);
            return;
        }
        if self
            .scene
            .get(id)
            .is_some_and(crate::scene::elbow::is_elbow)
        {
            let shape = self.elbow_target_at(pointer);
            self.drop_elbow_end(id, crate::scene::binding::End::End, shape.as_deref());
            if self.discard_invisible_elbow(id) {
                self.settle_tool();
                self.request_draw();
                return;
            }
        }
        self.settle_tool();
        self.apply_bindings();
        self.set_selection(vec![id.to_string()]);
        self.push_history();
    }

    fn end_freedraw(&mut self, id: &str, start: Point) {
        // The press that shut a menu, released where it was made, or one the platform took
        // away before it moved: she tapped the board to be rid of the menu, or rested her
        // palm on it, and a dot there would be one she never drew.
        if std::mem::take(&mut self.closing_press) {
            let press = crate::camera::world_to_screen(self.camera, start.x, start.y);
            let travelled = self
                .pointer_at
                .map_or(0.0, |at| (at.x - press.x).hypot(at.y - press.y));
            if travelled < super::DRAGGING_THRESHOLD_PX {
                self.scene.discard(id);
                self.request_draw();
                return;
            }
        }
        if let Some(mut element) = self.scene.get(id).cloned() {
            if let Some(mut points) = element.points.clone() {
                if points.len() > 1 {
                    // The stroke ends where the pen was lifted, not a part of a step short
                    // of it: the oracle's last point is the release itself
                    // (`App.tsx@1118751f:11690-11692`, drawn with `last: true`), so a loop
                    // drawn back onto its start closes on it. Where the release added no point
                    // of its own (`release_pointer`), the last move is put there, so the
                    // pressures stay one for each.
                    if let Some(at) = self.pointer_at {
                        let lifted = self.screen_to_world(at.x, at.y);
                        let end = points.len() - 1;
                        points[end] = [lifted.x - start.x, lifted.y - start.y];
                    }
                } else if self.get_tool() == DrawTool::Freedraw {
                    // A press that never moved is a dot, and a dot is kept: two points as
                    // good as in one place, as the oracle writes one (`:11681-11685`). How hard
                    // it was pressed is not kept: one reading varies with nothing
                    // (`settle_pressures`). The pen's only: a tap with the shape recogniser
                    // has drawn no shape.
                    let [x, y] = points[0];
                    points.push([x + crate::freehand::TAP_STEP * element.unit(), y]);
                }
                if points.len() > 1 {
                    // Back where it began, the stroke is shut exactly, as a line is
                    // (`multi_linear.rs`): its colour is painted while its ends are 8
                    // units apart or nearer, and a gap of three is nine once the loop is
                    // made three times as large (`actionFinalize.tsx@1118751f:310-334`).
                    // Not the stroke auto-shape is about to read: it judges the drawing.
                    if self.get_tool() == DrawTool::Freedraw
                        && is_path_a_loop_within(&points, self.confirm_tolerance())
                        && comes_back(&points)
                    {
                        let first = points[0];
                        *points.last_mut().expect("checked non-empty") = first;
                    }
                    let [min_x, min_y, max_x, max_y] = points_bounds(&points);
                    let shifted: Vec<[f64; 2]> = points
                        .iter()
                        .map(|&[px, py]| [px - min_x, py - min_y])
                        .collect();
                    element.x += min_x;
                    element.y += min_y;
                    // Never flat: a unit of its own at least, which is one of the world's
                    // for a stroke made anywhere the oracle goes (`DrawElement::unit`).
                    let least = element.unit();
                    element.width = (max_x - min_x).max(least);
                    element.height = (max_y - min_y).max(least);
                    element.points = Some(shifted);
                    // The record of how hard the pen pressed is kept only if the device
                    // showed it reads pressure at all.
                    super::pointer::settle_pressures(&mut element);
                    let id = element.id.clone();
                    self.scene.put(element.clone());
                    // The whole gesture is one history entry: the stroke is never
                    // committed on its own, so one undo takes the shape away rather
                    // than turning it back into a scribble nobody drew.
                    // Auto-shape watches one stroke and hands back a shape, so the
                    // gesture ends with something you will want to place: it settles and
                    // leaves the result selected, like every shape tool.
                    //
                    // The pencil does not. Drawing by hand is many strokes with the pen
                    // lifted between them, so settling would make every stroke after the
                    // first a marquee and you would reach for the tool again between
                    // every mark. Nor is the stroke left selected: a frame and eight
                    // handles over the drawing you are still making would swallow the
                    // next stroke that began inside them.
                    if self.get_tool() == DrawTool::AutoShape {
                        self.convert_to_shape(&id);
                        self.settle_tool();
                        self.set_selection(vec![element.id]);
                    }
                    self.push_history();
                    self.request_draw();
                    return;
                }
            }
            self.scene.discard(id);
        }
        // A tap too short to keep must not take the tool with it either.
        if self.get_tool() != DrawTool::Freedraw {
            self.set_tool(DrawTool::Select);
        }
        self.request_draw();
    }

    pub fn cancel_pointer(&mut self) {
        self.cancel_pointer_step();
        self.pointer_open = false;
        self.settle_selection();
        self.refresh_live();
    }

    fn cancel_pointer_step(&mut self) {
        self.clear_binding_suggestion();
        // A right-button session is over with the gesture that cancelled it, as it is in
        // the oracle (`App.pan.ts@1118751f:65-67`, `pan.end`, called from the
        // missing-pointerup cleanup at `App.tsx:9119`). Left live it would answer for
        // every `contextmenu` after it, and none of them would open a menu again.
        //
        // Without the release's latch, unlike the oracle's `pan.end`: there is no release
        // here, so there is no platform event for the latch to swallow.
        self.secondary_pan = None;
        // A press Escape interrupted is no click, and what it would have narrowed to was
        // worked out at a level Escape may be about to leave.
        self.narrow_on_click = None;
        self.copy_on_drag = false;
        self.reopen_text_on_click = None;
        // Escape ends an open path rather than throwing it away, which is Excalidraw's
        // binding too: both Escape and Enter run `actionFinalize`. A path of six points
        // lost to a reflexive Escape is six points of work gone, and undo is the thing
        // that exists for changing your mind.
        if self.multi_linear.is_some() {
            self.finish_linear();
            return;
        }
        // A sweep in progress is backed out of first. Escape is how you change your mind
        // about what the eraser has marked, and stepping out of a group instead — the
        // next rule down — left the sweep running, and the release deleted it all.
        if matches!(self.interaction, Some(Interaction::Erase { .. })) {
            self.interaction = None;
            self.clear_erasing();
            self.clear_cutting();
            return;
        }
        // Escape steps out of a group before it does anything else. It is the way back
        // up, and without it the only exit is clicking something outside — which is
        // awkward when the group fills the screen.
        if self.leave_group() {
            return;
        }
        let it = self.interaction.take();
        self.snap_guides.clear();
        match it {
            Some(
                Interaction::Draft { id, .. }
                | Interaction::Freedraw { id, .. }
                | Interaction::Linear { id, .. },
            ) => {
                self.scene.discard(&id);
                self.set_tool(DrawTool::Select);
            }
            // A gesture that already changed elements is committed, not abandoned: the
            // elements stay where the drag left them either way, and leaving that
            // uncommitted meant it was never saved — and, pending, it kept refusing
            // every peer's edit of those elements until some unrelated commit came.
            Some(Interaction::CornerRadius { id, .. }) => self.end_corner_radius(&id),
            // Escape mid-sweep lets the marks go: nothing was deleted yet, and the point
            // of marking first is that you can still back out.
            Some(Interaction::Erase { .. }) => {
                self.clear_erasing();
                self.clear_cutting();
            }
            Some(Interaction::Move { hand, landing, .. }) => {
                self.settle_drag(landing, &hand);
                self.settle_gesture();
            }
            Some(Interaction::LinearPoint { id, .. }) => {
                self.let_go_of_a_line(&id);
                self.settle_gesture();
            }
            Some(
                Interaction::Resize { .. }
                | Interaction::Rotate { .. }
                | Interaction::ResizeGroup { .. }
                | Interaction::RotateGroup { .. }
                | Interaction::LabelDrag { .. },
            ) => self.settle_gesture(),
            _ => {}
        }
        self.clear_selection();
        self.request_draw();
    }
}

/// Whether a stroke came back towards where it began: its end is nearer its start than half
/// of the furthest it went. A dash shorter than the tolerance a loop is closed within ends
/// at its furthest, and shut like one it was folded back on itself, half as long.
///
/// `ponytail:` a loop under 16 pixels whose ends are as far apart as it is wide is left open.
/// The oracle shuts the dash too (`actionFinalize.tsx@1118751f:310-334`).
fn comes_back(points: &[[f64; 2]]) -> bool {
    let from_start = |at: &[f64; 2]| (at[0] - points[0][0]).hypot(at[1] - points[0][1]);
    let furthest = points.iter().map(from_start).fold(0.0, f64::max);
    points
        .last()
        .is_some_and(|end| from_start(end) * 2.0 < furthest)
}
