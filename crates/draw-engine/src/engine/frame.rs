use crate::camera::{Camera, WorldBounds};
use crate::engine::DrawEngine;
use crate::interaction::SnapGuide;
use crate::render::ink::PaintedFor;
use crate::render::{DrawTheme, GridSettings};
use crate::scene::DrawElement;
use crate::selection::marquee_rect;

/// Everything a painter needs for one frame.
///
/// Elements are **borrowed from the scene**, not cloned. This used to own
/// `Vec<DrawElement>`, so every frame deep-copied the entire scene — three `String`s and
/// a point vector per element — whether anything had changed or not. Borrowing makes a
/// frame's setup cost proportional to the number of *visible* elements rather than to
/// the size of the document.
#[derive(Clone)]
pub struct PaintView<'a> {
    /// The scene itself, for the painter's one question the rest cannot answer: what
    /// changed since the picture it holds — see [`crate::scene::Scene::changes_since`].
    pub scene: &'a crate::scene::Scene,
    /// What the picture is for: the board, until something takes the view for a picture that
    /// is kept or sent. The painter reads it, and keys what it keeps on it: the two are not
    /// the same picture (`render/ink.rs` › `PaintedFor`).
    pub painted_for: PaintedFor,
    pub camera: Camera,
    pub theme: DrawTheme,
    pub grid: GridSettings,
    pub width: f64,
    pub height: f64,
    pub dpr: f64,
    /// Device pixels per world unit **at rest** — the camera scale times the quality
    /// device-pixel ratio. What geometry is simplified for.
    ///
    /// Not the scale actually being drawn at, which drops while things move: simplifying
    /// for that would rebuild every cached path when motion starts and again when it
    /// stops, which is exactly the hitch simplifying is meant to prevent.
    pub detail_scale: f64,
    pub in_motion: bool,
    /// Visible elements in z-order. Already culled to the viewport.
    pub elements: Vec<&'a DrawElement>,
    /// A number that changes whenever the scene does.
    ///
    /// The painter reuses its offscreen layer between frames and needs to know whether
    /// the picture is still the one in it. Deliberately taken from the whole scene rather
    /// than from the culled list above: panning changes which elements are visible, and a
    /// signal that moved with the camera would throw the layer away exactly when it was
    /// most worth keeping.
    pub scene_revision: u64,
    /// Increments when a font face finishes loading and there is at least one text in a
    /// family. The layer key includes this so a frame painted with the fallback is never
    /// reused. Not part of the scene revision — it is local to this client.
    pub fonts_epoch: u64,
    /// The widths the board's texts were laid out by, for the painter to place the letters
    /// of a spaced line without measuring them again (`render/lettering.rs`).
    pub text_cache: &'a crate::text::MeasureCache,
    /// The elements the gesture in progress changes each frame, drawn live over a cached
    /// picture of everything else. Empty between gestures. See `engine/live.rs`.
    pub live: &'a std::collections::HashSet<String>,
    /// Moves only when something *outside* `live` changes: what the cached picture of
    /// everything else is keyed on while a gesture runs.
    pub static_revision: u64,
    /// What the eraser sweep in progress has marked. Painted at a fifth of its opacity,
    /// and so is everything a marked frame holds.
    pub erasing: &'a std::collections::HashSet<String>,
    /// Changes whenever `erasing` does. The painter keys its cached layer on it.
    pub erasing_revision: u64,
    /// What is still coming in while a scene is played, by id: not drawn at 0, drawn so
    /// far in between. What has arrived is not in it. Empty unless a scene is playing.
    pub reveal: &'a std::collections::HashMap<String, crate::scene::playback::Reveal>,
    /// Changes whenever `reveal` does, and at every new moment while something on screen
    /// moves. The painter keys its cached layer on it — the whole picture's, kept while
    /// nothing is live. Not the two it keeps round what is live: see the next.
    pub reveal_revision: u64,
    /// Changes when **what has not begun** does — the ids `reveal` holds at no progress —
    /// and when a show starts or ends; never from one moment to the next of the same
    /// things moving. What the painter's kept layers below and above the live elements
    /// are keyed on (`render/scroll.rs` › `kept_key`): a thing that has not begun is in
    /// neither, and nothing else of a moment changes a thing that stands still.
    pub waiting_revision: u64,
    /// Whether a show is on: a scene being played, or an act looked at. Then what is
    /// live is the show's — things anywhere in the stack, with still things among them —
    /// and the painter draws the whole span from the first to the last of them in order
    /// (`render/scroll.rs` › `live_span`). False at rest and in an export.
    pub showing: bool,
    /// What every moving element is doing at the moment being played, by id
    /// (`scene/motion.rs` › `Moved`): a matrix to put in front of its own, and its points
    /// when its line changes shape. What is not in it is painted as it always is. Empty
    /// unless a scene is playing, and in an export: at rest nothing moves.
    ///
    /// Of the scenes that can be seen in this view and what carries them, and of no other
    /// (`engine/seen.rs`). Shared with the engine, which keeps it for the next question.
    pub motion: std::rc::Rc<std::collections::HashMap<String, crate::scene::motion::Moved>>,
    /// The hand that is drawing the scene being played, when it is in the picture
    /// (`engine/hand.rs`). Painted over everything, as it is over the paper.
    pub hand: Option<super::hand::HandShown>,
    /// The bars of a film's picture round a scene of another shape, in pixels
    /// (`film.rs` › `film_bars`): paper painted over the board, and **under the hand**,
    /// whose arm goes on over them to the edge of the picture. Empty unless one is made.
    pub film_bars: Vec<crate::scene::Rect>,
    /// The box each thing being scratched out or uncovered is uncovered over, in the
    /// world, by id (`render/reveal.rs` › `scratch_boxes`): its own, or its group's. The
    /// painter lays the scribble's marks across it, or an Uncover's one edge, and clips
    /// the thing to them. Empty unless a scene with such an entrance under way is playing.
    pub scratch: std::collections::HashMap<String, WorldBounds>,
    /// What is ghosted under each flipbook cel, by the cel's id: the cel before it, moved
    /// to lie where this one is (`flipbook.rs`). Empty unless the onion skin is on.
    pub onion: std::collections::HashMap<&'a str, super::OnionGhost<'a>>,
    /// Whether the tracing pictures are in `elements` (`underlay.rs`): not while a scene is
    /// played, not in an export, and not while they are hidden. The painter keys its kept
    /// pictures on it: hiding one changes no element.
    pub underlays: bool,
    /// The flowchart cluster previewed while Ctrl/Cmd is held (`engine/flowchart.rs`),
    /// culled to the viewport. Not in `elements`: it is painted faded over the cached
    /// picture of the board, which it changes on every press without touching.
    pub flowchart_pending: Vec<&'a DrawElement>,
    pub selected: Vec<&'a DrawElement>,
    /// Where a multi-selection's box and handles go: around what a transform carries,
    /// the same box the handles are hit on. `None` when fewer than two are carried.
    pub group_box: Option<WorldBounds>,
    pub marquee: Option<WorldBounds>,
    /// The lasso loop in progress, in world space. Empty unless one is being drawn.
    pub lasso: Vec<crate::camera::Point>,
    /// Clip boxes for children that stick out of the frame that owns them, by element id.
    ///
    /// Only the ones that need it. A child sitting wholly inside its frame has nothing to
    /// clip, and setting a clip path for it anyway costs a path per element every frame
    /// for no visible difference.
    pub frame_clips: std::collections::HashMap<String, WorldBounds>,
    /// Where each frame's name sits, and what it says.
    /// `(anchor, name, frame id)` — the id so a name fades with a frame the eraser has
    /// marked.
    pub frame_names: Vec<(crate::camera::Point, String, String)>,
    /// Laser strokes to fill, oldest first, in world space.
    ///
    /// Already shaped: each is a closed outline whose width varies along its length, not
    /// a centre line to be stroked. The engine computes them so that every host draws the
    /// same beam, and so that none of them has to own the fade.
    pub laser: Vec<Vec<crate::interaction::LaserPoint>>,
    /// The colour laser strokes are filled with.
    pub laser_color: String,
    /// Each peer's laser strokes, with the colour they are filled with: theirs.
    pub peer_lasers: Vec<(String, Vec<Vec<crate::interaction::LaserPoint>>)>,
    pub snap_guides: Vec<SnapGuide>,
    pub rotate_gap: f64,
    pub handle_px: f64,
    /// Where the frame and handles sit. Shared with the hit test so the painter can only
    /// ever draw handles that are actually grabbable, and vice versa.
    pub handle_layout: crate::selection::HandleLayout,
    /// The shape a dragged arrow endpoint would bind to. Painted as a halo on its
    /// outline, so the attachment is visible before it is committed.
    pub binding_highlight: Option<&'a DrawElement>,
    /// The side midpoint of `binding_highlight` the pointer is near, and whether an end
    /// let go there would snap onto it. See [`crate::scene::binding::midpoint_mark`].
    pub binding_midpoint: Option<(crate::camera::Point, bool)>,
    /// The frame that would take what is being dragged, were it let go of here
    /// (`membership.rs` › `landing_at`): outlined, so it is seen before the release, and seen
    /// **not** to be when a scene that is locked or covered will take nothing. `None` between
    /// drags, with a frame among what is dragged, and in an export.
    pub frame_highlight: Option<&'a DrawElement>,
    /// Point handles for a selected line or arrow, **or** for one being placed.
    ///
    /// Non-empty when exactly one linear element is selected, and while a path is being
    /// built point by point. A line of two points, or one open in the editor, is edited
    /// by its points alone and its frame is suppressed, as Excalidraw shows none; a
    /// longer one keeps its frame, see [`Self::linear_handles_framed`].
    pub linear_handles: Vec<crate::selection::LinearHandlePoint>,
    /// Whether the frame and box handles are painted beside `linear_handles`.
    pub linear_handles_framed: bool,
    /// The handle the pointer is currently moving, if any.
    ///
    /// Painted in the focus colour rather than the resting one, so that during a drag it
    /// is obvious *which* point is being moved. On a path whose points are a few pixels
    /// apart that is otherwise guesswork, and letting go of the wrong one is a bend in
    /// the wrong place.
    pub active_handle: Option<crate::selection::LinearHandle>,
    /// Corner-radius handles in world space, clockwise from the top-left; empty unless
    /// exactly one rectangle is selected and it is large enough on screen to hold them.
    pub radius_handles: Vec<crate::camera::Point>,
    /// The radius handle being dragged, painted in the focus colour.
    pub active_radius_handle: Option<usize>,
    /// Who else is here and what they hold: outlined in their colour, with their name.
    pub peer_marks: Vec<PeerMark<'a>>,
    /// What peers are doing right now, by id: painted in place of the scene's element.
    pub previews: std::collections::HashMap<&'a str, &'a DrawElement>,
    /// The eraser's ring: its centre and radius, both in **screen** pixels. `None` unless
    /// the eraser is the tool and the pointer is on the canvas. See `eraser.rs`.
    pub eraser_ring: Option<(crate::camera::Point, f64)>,
    /// The joints of what is selected, in the world: a ring at each and a dashed line to
    /// what it is pinned to, in the pose while an act is previewed (`engine/rig.rs` ›
    /// `joint_marks`). Empty with no joint selected, while a scene is played, and in an
    /// export.
    pub joint_marks: Vec<super::JointMark>,
    /// What the selection is pinned to (`engine/rig.rs` › `pinned_to`): each traced along
    /// its own shape, dashed, so it is plain **which** thing holds a joint where strokes
    /// cross. In the pose while an act is previewed. Empty with nothing pinned selected,
    /// while a scene is played, and in an export.
    pub pinned_to: Vec<&'a DrawElement>,
    /// The selection's frame **where a pose shows it** (`engine/rig.rs` ›
    /// `posed_selection`): while an act is looked at and moves anything selected, this
    /// is drawn in place of the frame at rest, and no handle is — `linear_handles` and
    /// `radius_handles` are empty then, and nothing is hit on one. `None` at rest,
    /// while a scene is played, and in an export.
    pub posed: Option<super::PosedSelection>,
}

impl<'a> PaintView<'a> {
    /// A line or arrow's label as it is painted — a peer's preview of it when there is
    /// one — when it has one: what its stroke is cut away under, so the cut follows a
    /// label being typed or dragged on another screen.
    pub fn linear_label(&self, linear: &DrawElement) -> Option<&'a DrawElement> {
        let (scene, previews) = (self.scene, &self.previews);
        crate::render::linear_label(linear, |id| {
            previews.get(id).copied().or_else(|| scene.get(id))
        })
    }
}

thread_local! {
    static CUTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The edge of its frame for each child that pokes out of it, by child id.
type FrameClips = std::collections::HashMap<String, WorldBounds>;
/// What peers are doing right now, by id (`peers.rs`).
pub(super) type Previews<'a> = std::collections::HashMap<&'a str, &'a DrawElement>;
/// What of the board is in sight, asked of many things in one go ([`DrawEngine::sight`]): the
/// peers' previews, where what is dragged here would land, and the groups as they come to be
/// asked after. Good for as long as nothing changes, so it is made for a frame painted or a point
/// hit, and dropped. The default is the board as it is stored, which is what a picture of it is of.
#[derive(Default)]
pub(super) struct Sight<'a> {
    pub(super) previews: Previews<'a>,
    /// [`DrawEngine::landing`]: on screen, what is dragged is in the frame and the groups it
    /// would be let go of in.
    landing: Option<&'a super::membership::Landing>,
    /// [`DrawEngine::frames_peers_give`] of those previews.
    given: std::cell::OnceCell<std::collections::HashMap<&'a str, Option<&'a str>>>,
    /// Each outermost group with its members, as shown: one pass over the board, made for the
    /// first grouped thing that lies outside its frame, and none for a board without one.
    groups: std::cell::OnceCell<std::collections::HashMap<&'a str, Vec<&'a DrawElement>>>,
    /// Whether any of a group overlaps a frame, by the two ids, as far as it has been asked.
    reached: std::cell::RefCell<std::collections::HashMap<(&'a str, &'a str), bool>>,
}
/// Whether its frame cuts each still thing of the board, by its place in the scene: what
/// [`DrawEngine::clips_of`] keeps from one frame painted to the next, for a board that is only
/// panned over, or has one thing of it dragged, has the same answers.
///
/// The yes or no alone. The edge it is cut at is looked up for every frame.
#[derive(Default)]
pub(super) struct CutsKept {
    /// The static revision these are of and, while a show is on, the revision as well: what a
    /// show moves is live and its group is not ([`DrawEngine::live_ids`]), so one of a group can
    /// be written then with the static revision standing still.
    of: (u64, Option<u64>),
    /// Read with `get`, and a place that is not there is one to work out: an index out of range
    /// would be a board that never paints again.
    cut: Vec<Option<bool>>,
}
/// Each frame's name anchor, with its label and the frame it belongs to.
type FrameNames = Vec<(crate::camera::Point, String, String)>;

/// A mark set with nothing in it, for a view that must not inherit the editor's.
///
/// [`PaintView::erasing`] is a borrow, so an export cannot hand it an empty set it made —
/// but it must: the oracle exports the committed scene, and an eraser sweep in progress
/// has marked the elements it is about to remove (`export.ts@1118751f:277`). A `OnceLock`
/// rather than a per-call `HashSet` because the set is never written, only read.
fn no_marks() -> &'static std::collections::HashSet<String> {
    static NONE: std::sync::OnceLock<std::collections::HashSet<String>> =
        std::sync::OnceLock::new();
    NONE.get_or_init(Default::default)
}

/// No playback, for the same view: an export is the drawing as it is, not a moment of it
/// being played. A `OnceLock` for the reason [`no_marks`] is one.
fn no_reveal() -> &'static std::collections::HashMap<String, crate::scene::playback::Reveal> {
    static NONE: std::sync::OnceLock<
        std::collections::HashMap<String, crate::scene::playback::Reveal>,
    > = std::sync::OnceLock::new();
    NONE.get_or_init(Default::default)
}

/// Strips a view of everything that is the editor over the drawing rather than the
/// drawing: no selection, no handles, no marquee, no guides, no peers, no laser, no
/// previews, no eraser ring. For [`DrawEngine::bare_view`] alone, which keeps the clips of the
/// frame on screen: an export starts with none of it ([`DrawEngine::empty_view`]).
fn without_editor_chrome(view: &mut PaintView<'_>) {
    view.painted_for = PaintedFor::File;
    view.selected = Vec::new();
    view.group_box = None;
    view.marquee = None;
    view.lasso = Vec::new();
    view.flowchart_pending = Vec::new();
    view.laser = Vec::new();
    view.peer_lasers = Vec::new();
    view.peer_marks = Vec::new();
    view.snap_guides = Vec::new();
    view.linear_handles = Vec::new();
    view.linear_handles_framed = false;
    view.active_handle = None;
    view.radius_handles = Vec::new();
    view.active_radius_handle = None;
    view.previews = std::collections::HashMap::new();
    view.binding_highlight = None;
    view.binding_midpoint = None;
    view.frame_highlight = None;
    view.erasing = no_marks();
    view.eraser_ring = None;
    view.joint_marks = Vec::new();
    view.pinned_to = Vec::new();
    view.posed = None;
    view.reveal = no_reveal();
    view.showing = false;
    view.motion = std::rc::Rc::default();
    view.hand = None;
    view.scratch = std::collections::HashMap::new();
    view.onion = std::collections::HashMap::new();
    view.underlays = false;
}

/// One peer's hold, as the painter draws it. See `peers.rs`.
#[derive(Clone)]
pub struct PeerMark<'a> {
    pub name: &'a str,
    pub color: &'a str,
    /// What they hold, as it is shown — their preview of it, when they have one.
    pub elements: Vec<&'a DrawElement>,
}

pub trait Painter {
    fn paint(&mut self, view: &PaintView<'_>);
}

pub struct NoopPainter;

impl Painter for NoopPainter {
    fn paint(&mut self, _view: &PaintView<'_>) {}
}

impl DrawEngine {
    pub fn take_dirty(&mut self) -> bool {
        let dirty = self.dirty;
        self.dirty = false;
        dirty
    }

    /// The side midpoint of the suggested shape to mark, and whether a drop would snap
    /// to it. Alt binds exactly where the end is, so there is no snap to promise.
    pub(crate) fn binding_midpoint(&self) -> Option<(crate::camera::Point, bool)> {
        let shape = self.binding_shape()?;
        let pointer = self.binding_point.filter(|_| !self.alt_held)?;
        let (mark, snaps) = crate::scene::binding::midpoint_mark(
            shape,
            pointer,
            super::MIDPOINT_SNAP_PX / self.camera.scale,
            self.binding_elbow,
        )?;
        // Only the snap a drop would really make: none on the grid (`binding.ts@1118751f:885-887`),
        // and in a drag, the anchor it chose.
        let grid = self.grid.enabled && self.grid.snap;
        Some((mark, snaps && !grid && self.binding_snaps.unwrap_or(true)))
    }

    /// The shape the suggestion lights, while it is still there: an undo can delete it
    /// under the pointer.
    fn binding_shape(&self) -> Option<&DrawElement> {
        self.scene
            .get(self.binding_highlight.as_deref()?)
            .filter(|shape| !shape.is_deleted)
    }

    /// Whether `anchor`, dropped at `pointer`, is the side midpoint snap.
    pub(crate) fn drop_snaps(
        &self,
        anchor: Option<&crate::scene::binding::Anchor>,
        pointer: crate::camera::Point,
    ) -> bool {
        use crate::scene::binding::{focus_point, snapped_midpoint};
        let Some(anchor) = anchor.filter(|a| a.mode == crate::scene::BindMode::Orbit) else {
            return false;
        };
        let Some(shape) = self.scene.get(&anchor.element_id) else {
            return false;
        };
        let focus = focus_point(shape, anchor.fixed_point);
        snapped_midpoint(shape, pointer, super::MIDPOINT_SNAP_PX / self.camera.scale)
            .is_some_and(|m| (m.x - focus.x).hypot(m.y - focus.y) < 0.01 / self.camera.scale)
    }

    /// The names to paint: of every frame `visible` reaches. Decided here, as the clips
    /// are, so every host paints the same ones.
    fn frame_names(&self, visible: &WorldBounds) -> FrameNames {
        // Not while a scene is played: a frame is the camera's, and its name would be
        // a caption nobody wrote (`engine/playback.rs` › `set_playback`).
        if self.playing {
            return Vec::new();
        }
        self.scene
            .iter_ordered()
            .filter(|el| {
                crate::scene::is_frame(el)
                    && !el.is_deleted
                    && crate::render::bounds::intersects_viewport(el, visible)
            })
            // Never blank: a rename emptied to nothing shows the generic default, exactly
            // as the oracle's `getFrameLikeTitle` does.
            .map(|frame| {
                (
                    crate::scene::frame_name_anchor(frame),
                    crate::scene::frame_display_name(frame),
                    frame.id.clone(),
                )
            })
            .collect()
    }

    /// The edge of its frame for each of `painted` that pokes out of it, wherever that frame
    /// is: a window onto a region hides what is past its edge when the edge itself is out of
    /// sight too.
    ///
    /// Asked of what is painted, one parent looked up for each, and never of the frames in
    /// view, as the oracle does it: every visible element, its containing frame out of the
    /// whole scene, a clip if it needs one
    /// (`packages/excalidraw/renderer/staticScene.ts@1118751f:330-391`,
    /// `packages/element/src/frame.ts@1118751f:790-813`).
    ///
    /// `sight` has what of it a peer is changing, as `painted` has it: a frame is where it
    /// is **shown**, as its children are (`staticScene.ts@1118751f:361-365`). The default one
    /// for a picture of the stored scene, whatever is being dragged ([`Self::export_view_of`]).
    ///
    /// `places` has the place in the scene of each of `painted` that is the stored element
    /// itself, for its answer to be kept ([`CutsKept`]): `None`, or nothing that far along, for
    /// a piece, a copy or a peer's preview, which has the id of a stored one and not its shape.
    ///
    /// A kept answer holds while something else is live, since what it was worked out from
    /// cannot change without the static revision. The thing and its shape are not live, or
    /// nothing is kept of it. Its frame is not, for what changes a frame has its children live
    /// with it (`live.rs` › `changed_by`). Its group is asked only for one that lies outside its
    /// frame, which is live itself as soon as one of the group is (`live.rs` › `clipped_with`).
    /// The painter's picture of everything else rests on the same. With a peer's preview in
    /// sight no kept answer is read and none is written: a preview is in no revision.
    pub(super) fn clips_of<'a>(
        &'a self,
        painted: &[&DrawElement],
        places: &[Option<usize>],
        sight: &Sight<'a>,
    ) -> FrameClips {
        let mut kept = self.cuts_kept.borrow_mut();
        let showing = !self.show_live.is_empty();
        let of = (
            self.scene.static_revision(),
            showing.then(|| self.scene.revision()),
        );
        if kept.of != of {
            kept.of = of;
            kept.cut.clear();
            kept.cut.resize(self.scene.total_len(), None);
        }
        let live = self.scene.live();
        let is_live = |child: &DrawElement| {
            live.contains(&child.id)
                || (child.container_id.as_ref()).is_some_and(|shape| live.contains(shape))
        };
        let mut clips = FrameClips::new();
        for (i, child) in painted.iter().enumerate() {
            let place = places.get(i).copied().flatten();
            let row = place
                .filter(|_| sight.previews.is_empty())
                .and_then(|place| kept.cut.get_mut(place));
            let known = row.as_ref().and_then(|row| **row);
            debug_assert!(
                known.is_none_or(|cut| cut
                    == self
                        .frame_over(child, sight)
                        .is_some_and(|(owner, frame)| self.cuts(frame, owner, sight))),
                "a kept cut is not the one there is now: {}",
                child.id
            );
            let frame = match known {
                Some(false) => None,
                Some(true) => self.frame_over(child, sight).map(|(_, frame)| frame),
                None => self.frame_cutting(child, false, sight),
            };
            if let (Some(row), None) = (row, known) {
                *row = (!is_live(child)).then_some(frame.is_some());
            }
            if let Some(frame) = frame {
                clips.insert(child.id.clone(), crate::scene::frame_clip_bounds(frame));
            }
        }
        clips
    }

    /// The frame that cuts off what sticks out of it of `element`, or `None` when nothing is
    /// cut: the painter's answer, and a hand's through [`Self::frame_hiding`].
    ///
    /// A label is cut by its shape's frame, when its shape is: the oracle paints the two under
    /// one clip (`renderer/staticScene.ts@1118751f:330-391`), and here a label carries no frame of
    /// its own (`scene/frame.rs` › `can_belong_to_frame`). `moved` for a thing shown
    /// somewhere other than where it rests, which is cut whatever its own box says
    /// ([`Self::clip_what_the_show_moves`]).
    ///
    /// While something is dragged the frame is the one it would be let go of in, and not the
    /// one it was in ([`Sight::landing`]; `getTargetFrame`, `frame.ts@1118751f:790-813`).
    pub(super) fn frame_cutting<'a>(
        &'a self,
        element: &DrawElement,
        moved: bool,
        sight: &Sight<'a>,
    ) -> Option<&'a DrawElement> {
        let (owner, frame) = self.frame_over(element, sight)?;
        if !moved {
            CUTS.with(|cuts| cuts.set(cuts.get() + 1));
        }
        (moved || self.cuts(frame, owner, sight)).then_some(frame)
    }

    /// The frame `element` is in as it is shown, with what of it is held against that frame: its
    /// shape, for a label.
    fn frame_over<'e, 'a: 'e>(
        &'a self,
        element: &'e DrawElement,
        sight: &Sight<'a>,
    ) -> Option<(&'e DrawElement, &'a DrawElement)> {
        let shape = element.container_id.as_deref().and_then(|id| {
            sight
                .previews
                .get(id)
                .copied()
                .or_else(|| self.scene.get(id))
                .filter(|shape| !shape.is_deleted)
        });
        let owner = shape.unwrap_or(element);
        let holder = match sight.landing.and_then(|to| to.frames.get(&owner.id)) {
            Some(frame) => frame.as_deref(),
            None => self
                .given_by_a_peer(owner, sight)
                .unwrap_or(owner.frame_id.as_deref()),
        };
        Some((owner, self.shown_frame(holder?, &sight.previews)?))
    }

    /// Whether `frame` cuts `owner`, which is in it: by its own shape, or by its group's.
    fn cuts<'a>(&'a self, frame: &'a DrawElement, owner: &DrawElement, sight: &Sight<'a>) -> bool {
        crate::scene::needs_frame_clip(owner, frame) || self.cut_with_its_group(owner, frame, sight)
    }

    /// How many times a thing in a frame was asked whether the frame cuts it, on this thread. A
    /// running total, for tests: read it either side.
    pub fn debug_cuts_worked_out() -> u64 {
        CUTS.with(std::cell::Cell::get)
    }

    /// The frame `element` will be in, once a peer lets go of others of its group that they drag:
    /// a group is in one frame, and the release writes it on all of it, with what someone else
    /// holds ([`super::membership::Landing::frames`]). `None` when no peer's drag says. One whose
    /// own preview is in another frame than it was goes by that.
    fn given_by_a_peer<'a>(
        &'a self,
        element: &DrawElement,
        sight: &Sight<'a>,
    ) -> Option<Option<&'a str>> {
        if sight.previews.is_empty() {
            return None;
        }
        let group = element.group_ids.last()?;
        let given = sight.given.get_or_init(|| self.frames_peers_give());
        let frame = given.get(group.as_str())?;
        (!self.changes_frame(element)).then_some(*frame)
    }

    /// Whether `shown`, as a peer has it, is in another frame than it is in here.
    fn changes_frame(&self, shown: &DrawElement) -> bool {
        self.scene
            .get(&shown.id)
            .is_some_and(|here| here.frame_id != shown.frame_id)
    }

    /// The frame that what peers drag is about to give each group, by outermost group.
    ///
    /// Worked out here and not sent: a member nobody drags is not the dragger's to preview, for a
    /// preview holds what it shows and is painted in place of its holder's own.
    ///
    /// ponytail: read off a member whose frame changes. Of a group that is in two frames already,
    /// one dragged about inside its own says nothing here of the rest until it is let go of.
    pub(super) fn frames_peers_give(&self) -> std::collections::HashMap<&str, Option<&str>> {
        self.current_previews()
            .filter(|shown| self.changes_frame(shown))
            .filter_map(|shown| {
                let group = shown.group_ids.last()?;
                Some((group.as_str(), shown.frame_id.as_deref()))
            })
            .collect()
    }

    /// Whether `element`, which `frame` holds and does not reach, goes out of sight for being
    /// one of a group that is partly in it: a group joins a frame when any one of it overlaps,
    /// and the rest of it would else float whole beside the part that is cut
    /// (`shouldApplyFrameClip`, `frame.ts@1118751f:938-968`).
    ///
    /// Ours, where the oracle hides it whether or not any of its group is in the frame: the
    /// arrow keys move a group without asking which frame it is in
    /// (`arrange.rs` › `nudge_selection`), so by that rule one nudged clear of its frame would
    /// go out of sight with nothing to say where.
    fn cut_with_its_group<'a>(
        &'a self,
        element: &DrawElement,
        frame: &'a DrawElement,
        sight: &Sight<'a>,
    ) -> bool {
        let Some(group) = self.groups_shown(element, sight.landing).last() else {
            return false;
        };
        if crate::scene::element_in_frame_bounds(element, frame) {
            return false;
        }
        let groups = sight.groups.get_or_init(|| self.groups_on_the_board(sight));
        let Some((&group, members)) = groups.get_key_value(group.as_str()) else {
            return false;
        };
        let mut reached = sight.reached.borrow_mut();
        *reached.entry((group, &frame.id)).or_insert_with(|| {
            members
                .iter()
                .any(|el| crate::scene::element_overlaps_frame(el, frame))
        })
    }

    /// The outermost group of everything on the board that is shown in one, with its members.
    fn groups_on_the_board<'a>(
        &'a self,
        sight: &Sight<'a>,
    ) -> std::collections::HashMap<&'a str, Vec<&'a DrawElement>> {
        let mut groups = std::collections::HashMap::<_, Vec<_>>::new();
        for element in self.scene.iter_ordered() {
            let shown = sight
                .previews
                .get(element.id.as_str())
                .copied()
                .unwrap_or(element);
            let group = self
                .groups_shown(shown, sight.landing)
                .last()
                .filter(|_| !shown.is_deleted);
            if let Some(group) = group {
                groups.entry(group.as_str()).or_default().push(shown);
            }
        }
        groups
    }

    /// What the painter and a hand ask what is in sight with, as the board is now.
    ///
    /// A film is a picture of the board as an export is, and can be begun by the keys with the
    /// button still down: it is not told where a drag would land.
    pub(super) fn sight(&self) -> Sight<'_> {
        Sight {
            previews: self.previews(),
            landing: self.landing().filter(|_| !self.filming()),
            ..Sight::default()
        }
    }

    /// The groups `element` is shown in, innermost first: its own, less the ones that letting go
    /// of it at `landing` would take it out of ([`super::membership::Landing::leaves`]).
    pub(super) fn groups_shown<'a>(
        &self,
        element: &'a DrawElement,
        landing: Option<&super::membership::Landing>,
    ) -> &'a [String] {
        let groups = &element.group_ids;
        let left = landing
            .and_then(|to| to.leaves.as_deref())
            .filter(|_| self.lands(&element.id))
            .and_then(|editing| groups.iter().position(|id| id == editing));
        &groups[..left.unwrap_or(groups.len())]
    }

    /// The frame that puts out of a hand's reach what sticks out of it of `element`: what
    /// cuts it off ([`Self::frame_cutting`]), for nobody sees it there.
    ///
    /// Not an embed: the box under its page is cut like any other, but the page is laid over the
    /// canvas by the host ([`Self::embed_frames`]) and no frame cuts it off, so it is seen, and
    /// in reach, whole (`!isIframeLikeElement(element)`, `App.tsx@1118751f:6746-6752`).
    pub(super) fn frame_hiding<'a>(
        &'a self,
        element: &DrawElement,
        moved: bool,
        sight: &Sight<'a>,
    ) -> Option<&'a DrawElement> {
        if element.kind == crate::scene::DrawElementType::Embed {
            return None;
        }
        self.frame_cutting(element, moved, sight)
    }

    /// Whether `element` is not hidden by its frame at `at`, in world units.
    pub(super) fn in_sight_at<'a>(
        &'a self,
        element: &DrawElement,
        at: crate::camera::Point,
        moved: bool,
        sight: &Sight<'a>,
    ) -> bool {
        self.frame_hiding(element, moved, sight)
            .is_none_or(|frame| {
                let seen = crate::scene::frame_clip_bounds(frame);
                (seen.min_x..=seen.max_x).contains(&at.x)
                    && (seen.min_y..=seen.max_y).contains(&at.y)
            })
    }

    /// The frame `id` as it is on the screen: a peer's preview of it when there is one.
    pub(super) fn shown_frame<'a>(
        &'a self,
        id: &str,
        previews: &Previews<'a>,
    ) -> Option<&'a DrawElement> {
        previews
            .get(id)
            .copied()
            .or_else(|| self.scene.get(id))
            .filter(|frame| crate::scene::is_frame(frame) && !frame.is_deleted)
    }

    /// Adds to `clips` the edge of its scene for everything the show has moved from where
    /// it rests: what is in `motion`, and what is travelling in — built, dropped, slid or
    /// grown (`render/reveal.rs` › `travels`).
    ///
    /// [`Self::clips_of`] clips a child only when it pokes out of its frame **as it
    /// is stored**, and that is the one thing the show changes: a cloud wholly inside its
    /// scene drifts past the edge, and a sign that slides in starts outside the window it
    /// slides into. A frame is a window onto a region, moving or not, so each of them is
    /// cut off at it for as long as the show has it somewhere else — and not a frame
    /// longer: at rest, and once it has arrived and stands still, it costs no clip.
    ///
    /// Only on screen (`paint_view`). An export is the drawing as it is, and none of the
    /// show is in it.
    fn clip_what_the_show_moves<'a>(
        &'a self,
        clips: &mut FrameClips,
        motion: &std::collections::HashMap<String, crate::scene::motion::Moved>,
        sight: &Sight<'a>,
    ) {
        let travelling = self
            .reveal
            .iter()
            .filter(|(_, reveal)| {
                reveal.progress > 0.0 && crate::render::reveal::travels(reveal.kind)
            })
            .map(|(id, _)| id);
        for id in motion.keys().chain(travelling) {
            if clips.contains_key(id) {
                continue;
            }
            let frame = self
                .scene
                .get(id)
                .and_then(|element| self.frame_cutting(element, true, sight));
            if let Some(frame) = frame {
                clips.insert(id.clone(), crate::scene::frame_clip_bounds(frame));
            }
        }
    }

    /// The scene as a whole-scene export paints it: framed by `frame` rather than by the
    /// viewport, and with none of the editor's own furniture. See [`Self::export_view_of`]
    /// for the same picture of a subset.
    pub fn export_view(&self, frame: &crate::export::ExportFrame) -> PaintView<'_> {
        let elements: Vec<&DrawElement> = self.scene.iter_ordered().collect();
        self.export_view_of(frame, &elements)
    }

    /// [`Self::export_view`] of `elements` rather than of the whole scene: the same
    /// picture, cut to a subset — a selection, or one frame (4.2).
    ///
    /// The subset is carried, not filtered down to: what the caller hands over is what gets
    /// painted, and the target is `frame`, so a shape outside that box is the caller's
    /// business rather than the camera's. The oracle's own SVG entry point says the same
    /// requirement in as many words — "it also requires that the exportToSvg is being
    /// supplied with only the elements that we're exporting, and no extra"
    /// (`packages/excalidraw/scene/export.ts@1118751f:384-385`).
    ///
    /// An export is a picture of the drawing, not of the editor over it, and of the
    /// committed scene rather than of what is in flight: a peer's shape still being dragged
    /// is not in it, the frame a drag would give a thing cuts nothing in it, the flowchart
    /// cluster being previewed is not in it, and neither is the
    /// erasure an in-progress sweep has marked — the oracle hands the renderer an empty
    /// `elementsPendingErasure` for exactly this (`export.ts@1118751f:277`), so an element
    /// about to be deleted exports undeleted and at full strength. The grid goes too (the
    /// oracle passes `renderGrid: false`, `export.ts@1118751f:272`).
    pub fn export_view_of<'a>(
        &'a self,
        frame: &crate::export::ExportFrame,
        elements: &[&'a DrawElement],
    ) -> PaintView<'a> {
        let camera = frame.camera();
        let visible = crate::camera::visible_world_rect(camera, frame.width, frame.height);
        let elements = self.export_elements(elements);
        let (frame_clips, frame_names) = self.export_frame_chrome(&visible, &elements, frame);
        let mut view = self.empty_view();
        view.camera = camera;
        view.width = frame.width;
        view.height = frame.height;
        self.set_export_view_scale(&mut view, frame);
        view.elements = elements;
        view.frame_clips = frame_clips;
        view.frame_names = frame_names;
        view
    }

    /// A view of nothing: what an export takes from the engine, and no element, no clip and
    /// none of the editor's furniture. What [`Self::export_view_of`] starts from, so that a
    /// picture of eight elements does not first work out the board's own frame
    /// ([`Self::paint_view`]) to throw it away: every field here is read, and none
    /// walks the scene (while a show is on, its paper asks the frames: [`Self::theme_shown`]).
    ///
    /// Written out to the last field, with no `..`: a new field of [`PaintView`] does not
    /// compile until somebody says what an export does with it.
    fn empty_view(&self) -> PaintView<'_> {
        PaintView {
            // The engine's, as a frame has them.
            scene: &self.scene,
            theme: self.theme_shown(),
            scene_revision: self.scene.revision(),
            fonts_epoch: self.fonts_epoch,
            text_cache: &self.text_cache,
            live: self.scene.live(),
            static_revision: self.scene.static_revision(),
            erasing_revision: self.erasing_revision,
            reveal_revision: self.reveal_revision,
            waiting_revision: self.waiting_revision,
            film_bars: self.film_bars(),
            laser_color: crate::interaction::DEFAULT_LASER_COLOR.to_string(),
            rotate_gap: super::ROTATE_GAP_PX / self.camera.scale,
            handle_px: super::HANDLE_PX,
            handle_layout: self.handle_layout(),
            // The picture's own, which whoever asked fills in.
            camera: self.camera,
            width: self.width,
            height: self.height,
            dpr: 1.0,
            detail_scale: 1.0,
            in_motion: false,
            grid: GridSettings {
                enabled: false,
                ..self.grid
            },
            elements: Vec::new(),
            frame_clips: FrameClips::new(),
            frame_names: Vec::new(),
            // The editor's, and a show's: none of it is the drawing.
            painted_for: PaintedFor::File,
            selected: Vec::new(),
            group_box: None,
            marquee: None,
            lasso: Vec::new(),
            flowchart_pending: Vec::new(),
            laser: Vec::new(),
            peer_lasers: Vec::new(),
            peer_marks: Vec::new(),
            snap_guides: Vec::new(),
            linear_handles: Vec::new(),
            linear_handles_framed: false,
            active_handle: None,
            radius_handles: Vec::new(),
            active_radius_handle: None,
            previews: std::collections::HashMap::new(),
            binding_highlight: None,
            binding_midpoint: None,
            frame_highlight: None,
            erasing: no_marks(),
            eraser_ring: None,
            joint_marks: Vec::new(),
            pinned_to: Vec::new(),
            posed: None,
            reveal: no_reveal(),
            showing: false,
            motion: std::rc::Rc::default(),
            hand: None,
            scratch: std::collections::HashMap::new(),
            onion: std::collections::HashMap::new(),
            underlays: false,
        }
    }

    /// The elements an export paints: the subset, less the text being typed.
    ///
    /// **Not culled to a viewport.** Every element handed over is kept, because the export's
    /// box is its own and culling to the editor's camera would cut off whatever the person
    /// had scrolled away from — the mutation `ci_export_scope.rs` makes on purpose to show
    /// its invariant is load-bearing rather than decorative.
    ///
    /// The text being typed stays out, as on screen: it is the host editor's to show, and
    /// painted as well it showed twice (`Renderer.ts@1118751f:259-267`).
    fn export_elements<'a>(&'a self, elements: &[&'a DrawElement]) -> Vec<&'a DrawElement> {
        elements
            .iter()
            .copied()
            .filter(|element| self.editing_text_id() != Some(element.id.as_str()))
            // The one door every painted export goes through, so none can have a tracing
            // picture in it, whatever it was asked for.
            .filter(|element| !element.is_underlay())
            .collect()
    }

    /// The scale and the grid an export draws at, which are not the editor's.
    ///
    /// The scale is the **device** ratio and the camera stays at 1, because that is how the
    /// oracle splits the two: `scale` goes to the renderer as the factor it draws at, and
    /// `zoom` stays at the default (`export.ts@1118751f:259, 266`). Putting it in the camera
    /// instead would have scaled the _layout_ and drawn the scene at 1× — the same bug
    /// wearing a different hat, and the one the IHDR cannot see.
    ///
    /// The grid goes because the oracle passes `renderGrid: false` (`export.ts@1118751f:272`).
    fn set_export_view_scale(&self, view: &mut PaintView<'_>, frame: &crate::export::ExportFrame) {
        view.dpr = frame.scale;
        view.detail_scale = frame.scale;
        view.in_motion = false;
        view.grid = GridSettings {
            enabled: false,
            ..self.grid
        };
    }

    /// The frame chrome an export shows, which is not all of it.
    ///
    /// Two of the editor's own decisions are withdrawn for an export, and both come off the
    /// `ExportFrame` rather than being decided here:
    ///
    /// - **the labels.** Off when the export says not to draw a frame's name, the oracle's
    ///   `getFrameRenderingConfig` gate (`export.ts@1118751f:169-172`);
    /// - **the clips.** Off for an export *of* a frame, or the frame's own corners cut the
    ///   content inside them: "for canvas export, don't clip if exporting a specific frame
    ///   as it would clip the corners of the content" (`export.ts@1118751f:217-219`).
    ///
    /// Everywhere else both stand, and that is what crops a child poking out of its frame
    /// on screen and in a whole-scene export alike.
    fn export_frame_chrome(
        &self,
        visible: &WorldBounds,
        painted: &[&DrawElement],
        frame: &crate::export::ExportFrame,
    ) -> (FrameClips, FrameNames) {
        let clips = if frame.frame_clip {
            self.clips_of(painted, &[], &Sight::default())
        } else {
            FrameClips::new()
        };
        let names = if frame.frame_labels {
            self.frame_names(visible)
        } else {
            Vec::new()
        };
        (clips, names)
    }

    /// The board through `camera` onto a square of `side` pixels, one to one, with none of
    /// the editor's furniture and **no element in it**: what a colour is sampled by
    /// (`sample.rs`), which puts one in at a time. Cut off at the edge of its frame, as on
    /// screen: the clips are the ones the screen has, and what is only past its edge has none
    /// yet ([`Self::sample_view`]).
    pub(super) fn bare_view(&self, camera: Camera, side: f64) -> PaintView<'_> {
        let mut view = self.paint_view();
        view.camera = camera;
        view.width = side;
        view.height = side;
        view.dpr = 1.0;
        view.detail_scale = camera.scale;
        view.in_motion = false;
        view.grid.enabled = false;
        view.elements = Vec::new();
        view.frame_names = Vec::new();
        without_editor_chrome(&mut view);
        view
    }

    /// The part of the world a frame is painted from: what is in the window, and moving, as
    /// much around it as a repaint drawn for a camera further out than this one shows.
    pub(super) fn painted_rect(&self) -> WorldBounds {
        let visible = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        if self.in_motion() {
            let ahead = crate::render::scroll::ahead_of(self.scene.total_len());
            crate::render::scroll::motion_cull(visible, ahead)
        } else {
            visible
        }
    }

    pub fn paint_view(&self) -> PaintView<'_> {
        // The text being typed is the host's editor's to show: painted as well, it showed
        // twice (`Renderer.ts@1118751f:259-267`). Nor is it framed — see `text_session.rs`.
        let editing = self.editing_text_id();
        // A show has no editor over it: while a scene is played nothing is framed,
        // traced or given handles, as nothing is marked with a joint. The selection is
        // kept — it is what the panel is still showing — and is framed again when the
        // show is let go. Played from the panel with a figure selected, every selected
        // stroke used to be traced where it rests, a second figure over the one moving.
        let selected: Vec<&DrawElement> = self
            .selected_ids
            .iter()
            .filter(|_| !self.playing)
            .filter(|id| editing != Some(id.as_str()))
            .filter_map(|id| self.scene.get(id))
            .filter(|el| !el.is_deleted)
            .collect();
        let lasso = match &self.interaction {
            Some(super::Interaction::Lasso { path, .. }) => path.clone(),
            _ => Vec::new(),
        };
        let marquee = match &self.interaction {
            Some(super::Interaction::Marquee { start, current, .. }) => {
                Some(marquee_rect(start.x, start.y, current.x, current.y))
            }
            _ => None,
        };
        // Fewer pixels while it moves, for a board that is painted at every frame of the
        // move. A heavy one is not: it keeps its picture (`Reach::HEAVY`), and a picture of
        // another size is not kept — the whole board was painted when a move began and
        // again when it ended, at every notch of a wheel on a screen of two pixels a pixel.
        let light = self.scene.total_len() < crate::render::scroll::HEAVY_VIEW;
        let dpr = if self.in_motion() && light {
            self.interactive_dpr()
        } else {
            self.quality_dpr()
        };
        let visible = self.painted_rect();
        let scene_revision = self.scene.revision();
        let fonts_epoch = self.fonts_epoch;

        // Computed before the struct literal takes ownership of `selected`.
        let group_box = if selected.len() > 1 {
            self.group_box()
        } else {
            None
        };
        let linear_handles = match self.multi_linear.as_ref() {
            // A path being placed shows a joint on every point it has taken, so the
            // articulation of what is being drawn is visible while it is being drawn —
            // without them a polyline is an anonymous run of segments and there is no
            // way to see where the corners you placed actually landed.
            //
            // Committed points only: the last one follows the cursor and a circle riding
            // under the pointer would obscure exactly the spot being aimed at. Midpoints
            // are left out for the same reason — they add a point when dragged, which is
            // not a thing to offer on a path that is still growing.
            Some(state) => self
                .scene
                .get(&state.id)
                .map(|element| {
                    let mut handles = crate::selection::linear::handle_points(element, f64::MAX);
                    handles.truncate(state.committed);
                    handles
                })
                .unwrap_or_default(),
            None => match selected.as_slice() {
                [single] => self.point_handles(single),
                _ => Vec::new(),
            },
        };
        let radius_handles = if self.playing {
            Vec::new()
        } else {
            self.radius_handles()
        };
        let linear_handles_framed = self.multi_linear.is_none()
            && matches!(selected.as_slice(), [single] if !self.shows_point_handles(single));
        let active_handle = match &self.interaction {
            Some(super::Interaction::LinearPoint { handle, .. }) => Some(*handle),
            _ => None,
        };
        let active_radius_handle = match &self.interaction {
            Some(super::Interaction::CornerRadius { corner, .. }) => Some(*corner),
            _ => None,
        };
        let motion = self.motions_shown();
        // A show has no editor over it: no joint of what is selected, and nothing it is
        // pinned to.
        let entering = if self.playing {
            Vec::new()
        } else {
            self.entering_selection()
        };
        let jointed = self.jointed(&entering);
        let joint_marks = self.joint_marks(&motion, &jointed);
        let hand = self.hand_shown(&motion);
        // A pose that moves what is selected: its frame goes where it is shown, and no
        // handle is drawn — none can be taken there (`rig.rs` › `selection_posed`).
        let posed = self.posed_selection(&motion);
        let (linear_handles, radius_handles) = if posed.is_some() {
            (Vec::new(), Vec::new())
        } else {
            (linear_handles, radius_handles)
        };

        // What peers are doing right now, painted in place of what is committed: a shape
        // moves on every screen while it is being moved. See `peers.rs`.
        let sight = self.sight();
        let previews = &sight.previews;
        let cutting = !self.cutting.is_empty();
        let underlays = self.paints_underlays();
        let mut elements: Vec<&DrawElement> = Vec::new();
        // Beside them, where in the scene each is that is painted as it is stored.
        let mut places: Vec<Option<usize>> = Vec::new();
        for (place, stored) in self.scene.iter_places() {
            if cutting {
                // What the eraser is cutting is painted as the pieces left of it, in its
                // place in the stack: the document is not touched until the release, and
                // this is the only place the cut shows before then (`cut.rs`). A label
                // goes with an arrow the sweep has taken whole.
                if let Some(pieces) = self.cutting.preview_of(&stored.id) {
                    elements.extend(pieces.iter().filter(|piece| {
                        crate::render::bounds::intersects_viewport(piece, &visible)
                    }));
                    continue;
                }
                let container_gone = stored
                    .container_id
                    .as_deref()
                    .and_then(|container| self.cutting.preview_of(container))
                    .is_some_and(<[DrawElement]>::is_empty);
                if container_gone {
                    continue;
                }
            }
            let element = previews
                .get(stored.id.as_str())
                .copied()
                .unwrap_or_else(|| self.as_previewed(stored));
            // On screen where the show has it at this moment, not where it is drawn: an
            // act carries a thing into sight, and out of it.
            if !element.is_deleted
                && (underlays || !element.is_underlay())
                && editing != Some(element.id.as_str())
                && crate::render::bounds::intersects_viewport_shown(
                    element,
                    motion.get(element.id.as_str()),
                    &visible,
                )
            {
                places.resize(elements.len(), None);
                // None for what stands in for it: a previewed entrance goes on showing the copy it
                // was asked of, arrived and no longer live, wherever the stored one has gone.
                places.push(std::ptr::eq(element, stored).then_some(place));
                elements.push(element);
            }
        }
        // What a peer is drawing that is not in the scene yet goes on top, where it will be.
        for peer in self.peers() {
            for element in &peer.preview {
                if self.scene.get(&element.id).is_none()
                    && !element.is_deleted
                    && (underlays || !element.is_underlay())
                    && crate::render::bounds::intersects_viewport(element, &visible)
                {
                    elements.push(element);
                }
            }
        }
        // The painter asks for these and is not in a native build. Asked here, one that is no
        // longer its element's own is caught by whatever test draws the board.
        #[cfg(debug_assertions)]
        for element in elements.iter().filter(|element| element.boxes.on()) {
            crate::render::cache::shape_fingerprint(element);
        }
        let mut frame_clips = self.clips_of(&elements, &places, &sight);
        self.clip_what_the_show_moves(&mut frame_clips, &motion, &sight);
        // The flowchart cluster being previewed while Ctrl/Cmd is held: not in the scene
        // either, until the commit adds it. See `engine/flowchart.rs`.
        let flowchart_pending: Vec<&DrawElement> = self
            .flowchart_creator
            .iter()
            .flat_map(|creator| &creator.pending)
            .filter(|element| crate::render::bounds::intersects_viewport(element, &visible))
            .collect();
        let peer_marks = self
            .peers()
            .iter()
            .filter_map(|peer| {
                let held: Vec<&DrawElement> = peer
                    .holds
                    .iter()
                    .chain(peer.preview.iter().map(|element| &element.id))
                    .filter_map(|id| {
                        previews
                            .get(id.as_str())
                            .copied()
                            .or_else(|| self.scene.get(id))
                    })
                    .filter(|element| !element.is_deleted)
                    .collect();
                (!held.is_empty()).then_some(PeerMark {
                    name: &peer.name,
                    color: &peer.color,
                    elements: held,
                })
            })
            .collect();

        self.as_filmed(PaintView {
            scene: &self.scene,
            painted_for: PaintedFor::Board,
            camera: self.camera,
            theme: self.theme_shown(),
            grid: self.grid_here(),
            width: self.width,
            height: self.height,
            dpr,
            detail_scale: self.camera.scale * self.quality_dpr(),
            in_motion: self.in_motion(),
            // Culled here rather than in the painter: an element off-screen costs a
            // bounds check instead of a full path replay, which is what keeps a large
            // document responsive when you are zoomed in on one corner of it.
            elements,
            scene_revision,
            fonts_epoch,
            text_cache: &self.text_cache,
            live: self.scene.live(),
            static_revision: self.scene.static_revision(),
            erasing: &self.erasing,
            erasing_revision: self.erasing_revision,
            reveal: &self.reveal,
            reveal_revision: self.reveal_revision,
            waiting_revision: self.waiting_revision,
            showing: self.playing || self.act_preview.is_some() || self.previews_animation(),
            motion,
            hand,
            film_bars: self.film_bars(),
            scratch: self.uncovered_boxes(),
            onion: self.onion_ghosts(),
            underlays,
            flowchart_pending,
            selected,
            group_box,
            marquee,
            lasso,
            frame_clips,
            frame_names: self.frame_names(&visible),
            laser: self.laser.outlines(self.now_ms, self.camera.scale),
            laser_color: crate::interaction::DEFAULT_LASER_COLOR.to_string(),
            peer_lasers: self.peer_laser_outlines(),
            snap_guides: self.snap_guides.clone(),
            rotate_gap: super::ROTATE_GAP_PX / self.camera.scale,
            handle_px: super::HANDLE_PX,
            handle_layout: self.handle_layout(),
            binding_highlight: self.binding_shape(),
            binding_midpoint: self.binding_midpoint(),
            frame_highlight: self
                .landing()
                .and_then(|to| self.shown_frame(to.target.as_deref()?, previews)),
            linear_handles,
            linear_handles_framed,
            active_handle,
            radius_handles,
            active_radius_handle,
            peer_marks,
            previews: sight.previews,
            eraser_ring: self.eraser_ring(),
            joint_marks,
            pinned_to: self.pinned_to(&jointed, &entering),
            posed,
        })
    }

    pub fn paint_if_dirty(&mut self, painter: &mut impl Painter) {
        if self.disposed || !self.dirty {
            return;
        }
        self.dirty = false;
        painter.paint(&self.paint_view());
        if self.needs_frame() {
            self.dirty = true;
        }
    }
}
