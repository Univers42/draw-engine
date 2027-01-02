use std::collections::{HashMap, HashSet};

use crate::camera::{Camera, Point, IDENTITY};
use crate::history::SnapshotHistory;
use crate::interaction::{DrawTool, SnapGuide};
use crate::render::{light_theme, DrawTheme, GridSettings};
use crate::scene::{
    create_element, default_element_style, DrawElement, DrawElementStyle, DrawElementStylePatch,
    DrawElementType, Geometry, Scene, TextAlign, VerticalAlign,
};
use crate::text::layout::DEFAULT_FONT_SIZE;

mod animate_preview;
mod arrange;
mod autoshape;
mod bound_text;
mod bucket;
mod clipboard;
mod convert;
mod cut;
mod debug;
mod edit_by_id;
mod elbow;
mod eraser;
mod film;
mod films;
pub use films::FilmPart;
mod flipbook;
mod flowchart;
mod frame;
mod frame_rename;
mod hand;
mod hover;
mod image;
mod insert;
mod library;
mod live;
pub use image::EmbedFrame;
pub use peers::Peer;
mod membership;
mod multi_linear;
mod pan_session;
mod paste_text;
mod peers;
mod picture_plan;
mod pieces;
mod playback;
mod point_edit;
mod pointer;
mod pointer_end;
mod pointer_move;
mod present_path;
mod radius;
mod ready;
mod rig;
mod sample;
mod scene_boxes;
mod script;
mod seen;
mod selection_style;
mod stamp;
mod style;
mod text;
mod text_session;
mod types;
mod underlay;
pub mod vectorize;
mod voice;

pub use animate_preview::{
    AnimationDraft, EntrancePatch, MotionDraft, PREVIEW_BLANK_MS, PREVIEW_MOVE_MS,
};
pub use convert::{ConvertTo, LinearType};
pub use debug::{DebugInteraction, DebugScene, DebugState, DebugViewport};
pub use edit_by_id::EditOutcome;
pub use eraser::{EraserMode, ERASER_SIZE_DEFAULT, ERASER_SIZE_MAX, ERASER_SIZE_MIN};
pub use film::FilmFacts;
pub use flipbook::{OnionGhost, CEL_GAP, CEL_HOLD_MS, ONION_OPACITY};
pub use flowchart::LinkDirection;
pub use frame::{NoopPainter, PaintView, Painter, PeerMark};
pub use hand::HandShown;
pub use hover::HoverCursor;
pub use library::SelectionItem;
pub use picture_plan::{PictureDraws, PlanRefusal};
pub use pieces::{NoPiece, PieceBegun, PieceFacts, PIECE_PAUSE_MS};
pub use playback::{EnterFacts, SceneFacts, ScenePlan};
pub use rig::{
    ActPatch, JointFacts, JointMark, JointPlaced, PosedSelection, RigFacts, Shared, ACT_GAP_MS,
    JOINT_SNAP_PX, PIN_NEAR_SNAPS,
};
pub use sample::{sampled_colour, Sampled, SAMPLE_SIDE};
pub use scene_boxes::{SceneBox, SceneSheet, TurnedScene};
pub use script::CaptionAfter;
pub(crate) use selection_style::Counted;
pub use selection_style::{ArrowType, ColorDomain, Edges, SelectionStyle, WidthUnit};
pub use text_session::{TextEditLayout, TextEditSession};
pub(crate) use types::{default_measure, Interaction, PointSelection};
pub use types::{
    merge_style_patch, EngineEvents, FrameRenameRequest, Notice, PointerKind, TextEditRequest,
};
pub use underlay::{
    TracingFacts, TracingPicture, UnderlayPlaced, UNDERLAY_STRENGTH, UNDERLAY_STRENGTH_MIN,
};

const HANDLE_PX: f64 = 8.0;
/// Reach for the handles that are not laid out by [`crate::selection::HandleLayout`] —
/// the point handles on a line or arrow, which sit *on* the geometry and so have no
/// element interior to stay clear of.
const HANDLE_HIT_PX: f64 = 10.0;
/// Excalidraw's `MINIMUM_ARROW_SIZE` (`constants.ts@1118751f:26`), used as they use it: the fork
/// between the two gestures a linear tool offers.
///
/// Below this the press and release was a **click**, which starts a path taken point by
/// point; above it, a **drag**, which draws one segment and ends. Measured in screen
/// pixels, because it is a statement about the hand rather than about the drawing — the
/// same wobble is the same wobble at every zoom.
const LINEAR_CLICK_PX: f64 = 20.0;
/// Excalidraw's `DRAGGING_THRESHOLD` (`packages/common/src/constants.ts@1118751f:25`): how far a
/// bound arrow has to be dragged before the drag is allowed to detach it.
///
/// The click that selects an arrow is never perfectly still, and without a floor that
/// click would quietly unbind it. Screen pixels, because it is about the hand.
const DRAGGING_THRESHOLD_PX: f64 = 10.0;
/// How long a segment must be on screen before it gets its own midpoint handle.
/// Two handles a few pixels apart cannot be aimed at deliberately.
const LINEAR_MIDPOINT_MIN_PX: f64 = 28.0;
/// How close, in screen pixels, a dropped arrow end must come to a side midpoint to snap
/// onto it. Excalidraw's reach is its binding distance, 15 scene units at ordinary zoom
/// (`packages/element/src/utils.ts@1118751f:788-808`); kept in pixels here so it feels the same at
/// every zoom, and capped per shape by `midpoint_snap_radius`.
const MIDPOINT_SNAP_PX: f64 = 16.0;
const ROTATE_GAP_PX: f64 = 26.0;
/// Excalidraw's `DEFAULT_COLLISION_THRESHOLD`: how near a click must be to an element.
const COLLISION_PX: f64 = 10.0;
/// Excalidraw's `DOUBLE_TAP_POSITION_THRESHOLD` (`packages/common/src/constants.ts@1118751f:609`):
/// how far apart, in screen pixels, the two clicks of a double click may land and still
/// be one (`shouldHandleBrowserCanvasDoubleClick`, `App.tsx@1118751f:7154-7176`).
const DOUBLE_TAP_PX: f64 = 35.0;
const SNAP_PX: f64 = 6.0;
const PASTE_OFFSET: f64 = 12.0;
const MOTION_MS: f64 = 140.0;
/// Excalidraw's `DEFAULT_TRANSFORM_HANDLE_SPACING * 2`: how far outside a multi-selection's
/// own bounds a right-click still counts as landing on it, before `COLLISION_PX` is added
/// on top (`isHittingCommonBoundingBoxOfSelectedElements`, `App.tsx@1118751f:9791-9812`).
const COMMON_BOX_PADDING_PX: f64 = 4.0;

pub struct DrawEngine {
    scene: Scene,
    theme: DrawTheme,
    grid: GridSettings,
    pub camera: Camera,
    width: f64,
    height: f64,
    dpr: f64,
    dirty: bool,
    motion_until: f64,
    disposed: bool,
    now_ms: f64,
    measure_text: fn(&str, f64) -> (f64, f64),
    /// The width of one line in a font — what layout measures with when the host gives
    /// one ([`Self::set_measure_line`]); otherwise `measure_text` stands in, per size.
    measure_line: Option<fn(&str, crate::text::FontKey) -> f64>,
    /// Char widths, wrapped lines and line widths measured with the above (`crate::text`).
    text_cache: crate::text::MeasureCache,
    tool: DrawTool,
    /// Where a toggle tool goes back to. Never a toggle tool itself, so pressing the
    /// eraser key three times enters, leaves, and enters again rather than oscillating.
    tool_before_toggle: DrawTool,
    tool_locked: bool,
    next_style: DrawElementStylePatch,
    /// A sticky note's colours are a domain of their own, with their own defaults and no
    /// transparent (`currentItemStickynote*Color`, `actions/colorTargets.ts@1118751f`):
    /// what the next note is made with, never the next shape.
    next_sticky_stroke: String,
    next_sticky_background: String,
    next_font_size: f64,
    /// Whether that size, and the next stroke's width, were **picked by name** and not typed.
    /// A name goes with her from the board into a scene and stands for more there
    /// ([`crate::scene::SCENE_KEY`]); a number is that number wherever she writes it. Held as
    /// what the name is on the board. True until she types one: M is the default in both.
    next_font_is_key: bool,
    next_width_is_key: bool,
    /// The family the next text is written in — Excalifont unless another was chosen
    /// with nothing selected.
    next_font_family: u8,
    /// The weight, the letter spacing and the letter width of the next text, as they were
    /// last picked; each unsaid until one is.
    next_lettering: crate::scene::Lettering,
    /// The alignments the next text will be created with, when one was chosen with
    /// nothing selected. `None` means nothing was chosen, so the new element is left
    /// unset too and keeps resolving through its role — picking an alignment must not be
    /// the same as never touching the control.
    next_text_align: Option<TextAlign>,
    next_vertical_align: Option<VerticalAlign>,
    /// The heads the next arrow is drawn with, once one was chosen — the oracle's
    /// `currentItemStartArrowhead` / `currentItemEndArrowhead`. `None` until then, so a
    /// new arrow stays unset and resolves to the defaults, as every arrow did before.
    next_start_arrowhead: Option<crate::scene::Arrowhead>,
    next_end_arrowhead: Option<crate::scene::Arrowhead>,
    /// `currentItemArrowType`: curved until another is chosen. See `style.rs`.
    next_arrow_type: ArrowType,
    /// What the next figure is drawn as, once a kind was chosen from the Shapes picker —
    /// the same "next element's own type-specific state" role `next_arrow_type` has for
    /// arrows. The default figure until then, same as a freshly-picked [`FigureParams`].
    next_figure: crate::scene::figure::FigureParams,
    /// Each shape's height from before a text was bound into it, which unbinding gives
    /// back — the oracle's `originalContainerCache`. Session state. See `bound_text.rs`.
    original_container_heights: HashMap<String, f64>,
    interaction: Option<Interaction>,
    /// The linear element whose individual points are currently on offer.
    ///
    /// A path of more than two points is a shape: it selects to a box that resizes and
    /// turns it. Its corners are still reachable, but behind a double click, so that the
    /// common gesture is the common one. Excalidraw calls this the line editor and enters
    /// it the same way.
    ///
    /// Held by id rather than by index because the scene is reordered underneath it.
    editing_linear: Option<String>,
    /// Which of that element's points are held, if any.
    ///
    /// The oracle's `appState.selectedLinearElement.selectedPointsIndices`
    /// (`packages/element/src/linearElementEditor.ts@1118751f:196`, set to `null` by the
    /// constructor at `:199`). **`None` means no point is held, and it is not the same
    /// thing as holding an empty set**: the difference is the entire first branch of the
    /// delete action — a `null` index list falls through to deleting whole elements,
    /// which is the common case and the one that must not be confused with "the points
    /// went" (`actionDeleteSelected.tsx@1118751f:225-231`). So this type has no
    /// `Some(vec![])`, and [`Self::select_point`] is the only thing that writes it.
    ///
    /// A press on a point is the only gesture that fills it, and that is faithful: the
    /// oracle's other writer, the marquee `handleBoxSelection`
    /// (`linearElementEditor.ts:248-309`), cannot run — its only call site is guarded by
    /// `!isEditing` (`:11274`) while its own guard needs a `selectionElement` that only
    /// the sibling branch on the other side of that same guard ever sets
    /// (`App.tsx:11282`, `:10497`).
    selected_points: Option<PointSelection>,
    /// The group that has been stepped into, if any.
    ///
    /// Session state, not document state: which level you are looking at is a property of
    /// your view, so it is never serialized. Every click and every group operation is
    /// resolved relative to it by `selected_group_for`.
    ///
    /// A claim about the selection — "what is held is inside this" — so `set_selection`
    /// drops it the moment that stops being true.
    editing_group_id: Option<String>,
    /// What the press in progress selects if it turns out to be a click.
    ///
    /// A press on something already selected might start a drag of the whole selection,
    /// so it leaves the selection alone; released without moving anything, it was a click,
    /// and a click selects what it hit — `App.tsx@1118751f:12191-12198`, `:12330-12353`. Without
    /// it, a click on one member of a multi-selection could never narrow it.
    narrow_on_click: Option<HashSet<String>>,
    /// The press in progress had Alt held: its first move copies what is selected and
    /// carries the copy off (`App.tsx@1118751f:11152-11155`). Not at the press, which may be
    /// a click, and a click copies nothing.
    copy_on_drag: bool,
    /// A text (or the label of a shape) the press hit while it was already the sole
    /// selection — so a release with no drag reopens it for typing at the click, rather
    /// than the whole-text selection every other entry point opens with
    /// (`App.tsx@1118751f:12402-12428`, `wasAddedToSelection`). Carries the world point
    /// the press landed at, to place the caret from. Cleared by any real move, the same
    /// way [`Self::narrow_on_click`] is (`App.tsx@1118751f:10926-10929`, "even one that comes back
    /// to where it started").
    reopen_text_on_click: Option<(String, Point)>,
    /// The path being placed point by point, if one is.
    ///
    /// Distinct from [`Self::interaction`] because this is the one gesture that spans
    /// several of them: press, release, move, press, release, and only then — perhaps a
    /// dozen clicks later — an end. Putting it in `Interaction` would have it thrown away
    /// by the release that places its second point.
    multi_linear: Option<types::MultiLinear>,
    /// The path a press finished, and where on screen that press landed: the double click
    /// it may be the first or second half of is about that path (see
    /// `handle_double_click`). Kept across the one press that lands on the same spot and
    /// forgotten by any other press, a pan, or another tool.
    finished_by_press: Option<(String, Point)>,
    selected_ids: HashSet<String>,
    clipboard_buffer: Option<String>,
    snap_guides: Vec<SnapGuide>,
    /// Whether a moving selection snaps to other elements' edges and centres.
    ///
    /// **Off by default**, as Excalidraw's `objectsSnapModeEnabled` is
    /// (`appState.ts@1118751f:129`). It used to be always on, and the guides pulled every drag a
    /// few pixels sideways toward whatever happened to be near — with no way to turn that off
    /// short of holding a modifier through every drag. Holding Ctrl/Cmd inverts it for one
    /// gesture either way; see `move_selection`.
    objects_snap: bool,
    /// Dynamic size: an element made zoomed out gets `size_scale = 1/zoom` and looks on
    /// screen as it would at 100% (`docs/reference/dynamic-size.md` in the app). Off by
    /// default, so an engine nobody configures makes Excalidraw's elements.
    dynamic_size: bool,
    /// The shape a dragged arrow endpoint would attach to, if released now.
    ///
    /// The painter outlines it, so the attachment is visible before it is committed —
    /// without that, binding is invisible until after the fact and feels like a
    /// coincidence rather than a tool.
    binding_highlight: Option<String>,
    /// Where the arrow end being placed — or the arrow tool hovering — is, for the painter
    /// to mark which side midpoint it would snap to. Set together with
    /// `binding_highlight` and cleared with it.
    binding_point: Option<crate::camera::Point>,
    /// Whether the end being dropped anchors at the side midpoint its dot marks — the
    /// drop decides, as Shift or the far end sharing the shape turns the snap off.
    /// `None` between gestures, where a press binds on the dot's own terms.
    binding_snaps: Option<bool>,
    /// Whether that end is an elbow arrow's, which snaps to the middles of a figure's box
    /// rather than to its outline — see [`crate::scene::binding::box_midpoints`].
    binding_elbow: bool,
    /// The other end's binding as it was when the drag of one end began, so a drag that
    /// passes over the shape the other end is on and moves on gives that end back.
    /// `(arrow id, the end being dragged, the other end's anchor)`. See `pointer_move.rs`.
    bind_drag_origin: Option<(
        String,
        crate::scene::binding::End,
        Option<crate::scene::binding::Anchor>,
    )>,
    /// Laser strokes on screen, drawn and fading.
    ///
    /// Not part of the scene and never serialized: a laser mark is a gesture, like a
    /// finger pointed at a slide, and putting it in the document would put it in the
    /// undo stack, the autosave and every other participant's board.
    laser: crate::interaction::LaserTrails,
    /// Each peer's laser trails, by peer id — see `peers.rs`. Session state like the
    /// local ones: in no scene, no history, no save.
    peer_lasers: HashMap<String, peers::PeerLaser>,
    /// What the eraser sweep in progress has marked, drawn faded until release deletes
    /// it. Session state, like the selection: nothing in the document changes until the
    /// sweep ends, so Escape can let it all go. See `eraser.rs`.
    erasing: HashSet<String>,
    /// Bumped whenever `erasing` changes, so the painter's cached layer, which holds the
    /// faded picture, is redrawn when the marks move.
    erasing_revision: u64,
    /// How wide the eraser is: a diameter in screen pixels. See `eraser.rs`, "The size".
    eraser_size_px: f64,
    /// Whether a sweep takes elements whole or only what is under the ring.
    eraser_mode: eraser::EraserMode,
    /// What the sweep in progress has cut, in Cut mode: session state, like `erasing`.
    /// See `cut.rs`.
    cutting: cut::CutSession,
    /// Where the pointer last was on the canvas, in screen pixels, or `None` once it has
    /// left. Only the eraser's ring is drawn from it.
    pointer_at: Option<Point>,
    /// What is still coming in while a scene is played, by id (`playback.rs`). Session
    /// state like the eraser's marks: in no scene, no history, no save.
    reveal: HashMap<String, crate::scene::playback::Reveal>,
    /// Bumped whenever `reveal` changes, for the same reason `erasing_revision` is.
    reveal_revision: u64,
    /// Bumped whenever **what has not begun** changes — the ids `reveal` holds at no
    /// progress — and when a show starts or ends. What the painter's kept layers are
    /// keyed on in place of `reveal_revision`, which moves at every moment something
    /// does: a thing that has not begun is in no picture, and nothing else of a moment
    /// changes a thing that stands still (`playback.rs` › `show_reveal`).
    waiting_revision: u64,
    /// What the show changes from one moment to the next, by id: everything that moves
    /// and everything still coming in. Live for the painter, as a gesture's elements are
    /// (`live.rs`), so that one thing moving is not the whole board painted again — and
    /// never a gesture, so never sent to a peer. Empty at rest with no act looked at.
    show_live: HashSet<String>,
    /// Whether a scene is being played. Not the same as `reveal` having something in it:
    /// a flipbook cel is shown whole, so nothing of it is ever "still coming in", and it
    /// is being played all the same.
    playing: bool,
    /// The scene being played, and the moment of it on screen: the `t_ms` of the last
    /// `set_playback`. What has been drawn and who has arrived are told by it; session
    /// state like the rest of playback.
    playback_frame: Option<String>,
    /// Where the hand that draws it is at that moment (`hand.rs`): `None` when it is not
    /// in the picture, and always when nothing is being played.
    hand: Option<crate::scene::hand::HandPose>,
    /// What of the hand is kept from one moment to the next. Derived, and never needed.
    hand_kept: hand::HandKept,
    scene_clock: f64,
    /// The show's clock: what a motion's phase runs from (`scene/motion.rs`). The time
    /// since the show began when the host says it (`set_playback_at`), and the scene's
    /// own clock when it does not.
    motion_clock: f64,
    /// Whether anything on screen moves at that moment.
    moving: bool,
    /// What was moving on screen in the last moment shown, and what each was doing
    /// (`playback.rs` › `set_playback`). Kept only to tell whether the next moment is
    /// another picture: a moment that leaves every mover where it was is not painted
    /// again. The painter is not handed this — it asks afresh, of the scene as it is.
    motion_shown: HashMap<String, crate::scene::motion::Moved>,
    /// What was worked out for the picture on screen, and the film it was worked out from
    /// (`seen.rs`). Derived, and never needed.
    seen: seen::SeenKept,
    /// Whether its frame cuts each still thing, from one frame painted to the next
    /// (`frame.rs` › `clips_of`). Derived, and never needed.
    cuts_kept: std::cell::RefCell<frame::CutsKept>,
    /// When each element of the scene being played has arrived, in the scene's clock: the
    /// end of its entrance. What its motion is taken up from. Empty at rest.
    arrivals: HashMap<String, f64>,
    /// The act being previewed at rest, and what is shown in place of what it says when a
    /// value of it is being tried (`rig.rs` › `preview_act`). A way of looking, like the
    /// rest of playback: in no scene, no history, no save.
    act_preview: Option<(usize, Option<rig::ActPatch>)>,
    /// The entrance or the motion being shown on the selection at rest, kept or only
    /// tried (`animate_preview.rs`). A way of looking, likewise.
    animation_preview: Option<animate_preview::AnimationPreview>,
    /// Whether the cel before is ghosted under each cel (`flipbook.rs`). A way of looking,
    /// like the grid: session state, in no scene and no save.
    onion_skin: bool,
    /// Whether the tracing pictures are shown (`underlay.rs`). A way of looking, like the
    /// onion skin: session state, in no scene and no save.
    underlays_shown: bool,
    /// Whether they are kept off it while it is presented or recorded. See
    /// [`Self::set_underlays_hushed`].
    underlays_hushed: bool,
    /// The tracing picture being moved or resized, if one is. Read through
    /// [`Self::is_adjusting`]: it is in hand only while it is what is selected.
    adjusting_underlay: Option<String>,
    /// The scene the last element made here landed in, `None` for one that landed in none.
    /// Told of nothing a peer made. See [`Self::drawing_scene`].
    last_made_in: Option<String>,
    /// The last element made here, when it landed in no scene, and the scene she was drawing
    /// in before it. See `PieceFacts::outside`.
    last_made_loose: Option<(String, Option<String>)>,
    /// Which piece each thing dragged out of its scene was in, by its id: that scene, and the
    /// key. Session state, so that dragged back it is where it was (`pieces.rs`).
    left_piece: HashMap<String, (String, Option<f64>)>,
    /// What lay in a scene when this board was opened: a film she has seen, whose order a
    /// first press leaves alone (`pieces.rs` › `Pieces::kept`).
    opened_with: HashSet<String>,
    /// The pieces asked for in each scene, by its frame (`pieces.rs`): what the next thing
    /// made there begins. Session state: nothing of it is stored but what is then made.
    piece_notes: HashMap<String, Vec<pieces::PieceNote>>,
    /// What the things made in the commit under way were made from. Empty between commits.
    made_from: HashMap<String, pieces::MadeFrom>,
    /// Alt, as of the last pointer move. See `set_alt_held`.
    alt_held: bool,
    /// How hard the pointer is pressing, as of the event about to be reported: the
    /// platform's `PointerEvent.pressure`. See `set_pointer_pressure`.
    pointer_pressure: f64,
    /// What [`Self::pointer_pressure`] was when the stroke being drawn was begun.
    pressed_at: f64,
    /// What is touching the board, as of the press about to be reported. See
    /// `set_pointer_kind`.
    pointer_kind: PointerKind,
    /// The press of the gesture in progress also shut a menu: see `press_only_closes`.
    closing_press: bool,
    /// How much the next stroke is smoothed, once she has said: `None` follows the pointer.
    /// See `pen_smoothing`.
    smoothing: Option<f64>,
    /// Where the last thing she made landed: in a scene, by id, or in none. `None` when she
    /// has made nothing since the board opened. See `drawing_scene`.
    made_in: Option<Option<String>>,
    /// Ctrl/Cmd, as of the last press or move: while held, an arrow end binds to nothing,
    /// as in Excalidraw (`App.tsx@1118751f:5754-5762`). See `set_ctrl_held`.
    ctrl_held: bool,
    history: SnapshotHistory<stamp::HistoryEntry>,
    history_seq: u64,
    /// The selection the next step of history begins with: as the last gesture or command
    /// left it. See `stamp.rs`, "Undo puts the selection back".
    settled_selection: std::rc::Rc<stamp::SelectionState>,
    /// Between a press and its release, when what the press selects is not settled yet.
    pointer_open: bool,
    /// The scene the next press takes, whatever is over its edge there
    /// ([`Self::press_scene`]).
    pressed_scene: Option<String>,
    /// While several edits are being made as one: each would commit a step of its own,
    /// and commits nothing until this is let go ([`Self::edit_elements`]).
    history_held: bool,
    /// The right-button session in progress, if one is. Outlives the gesture it holds,
    /// because the platform's `contextmenu` can arrive after the release that ended it —
    /// see [`Self::consumes_context_menu`] and [`crate::pan`].
    secondary_pan: Option<crate::pan::SecondaryPan>,
    /// A release that turned out to be a drag, whose platform `contextmenu` is still to
    /// come and is not a click. A latch rather than a flag: only that one event
    /// (`App.pan.ts@1118751f:216-219`).
    suppress_next_context_menu: bool,
    /// A peer's copy of an element with an uncommitted local change, refused because a
    /// gesture in progress wins, as in Excalidraw. The commit stamps above it, or adopts
    /// it if the gesture came to nothing. See `stamp.rs`.
    remote_refused: std::collections::HashMap<String, DrawElement>,
    events: EngineEvents,
    /// The other people in the room, and what they hold. See `peers.rs`.
    peers: Vec<peers::Peer>,
    /// Element id to the index in `peers` of whoever holds it.
    held: HashMap<String, usize>,
    /// Moves whenever the properties panel's summary may have. See `selection_style.rs`.
    style_revision: u32,
    /// What Copy styles took: an element, and the label it carried. See `selection_style.rs`.
    copied_styles: Option<Vec<DrawElement>>,
    /// What the style preview in progress — the opacity slider mid-drag, a font hovered —
    /// has changed and not committed, with what a font preview found when that was already
    /// a change of ours (`style.rs` › `preview_font_family`). Emptied by the commit. See
    /// `selection_style.rs` and `peers.rs`.
    style_preview: HashMap<String, Option<DrawElement>>,
    /// The text open in the host's editor. See `text_session.rs`.
    text_session: Option<TextEditSession>,
    /// Increments when a font face finishes loading and there is at least one text in a
    /// family. The layer key includes this so a frame painted with the fallback is never
    /// reused. Not part of the scene revision — it is local to this client.
    fonts_epoch: u64,
    /// The node cluster being previewed while Ctrl/Cmd+Arrow is held. `None` between
    /// gestures. See `flowchart.rs`.
    flowchart_creator: Option<flowchart::FlowchartCreator>,
    /// Alt+Arrow's same-level exploration state. See `flowchart.rs`.
    flowchart_navigator: flowchart::FlowchartNavigator,
    /// Each switched shape's label size while the shape switch is open, `None` while it
    /// is closed. See `convert.rs`.
    conversion_font_sizes: Option<HashMap<String, f64>>,
    /// Each selected line or arrow, under the linear type it had when the shape switch
    /// opened, so switching away and back hands the same element back rather than a
    /// rebuild of it. `None` while the switch is closed. The oracle's
    /// `LINEAR_ELEMENT_CONVERSION_CACHE`
    /// (`ConvertElementTypePopup.tsx@1118751f:157-161`). See `convert.rs`.
    conversion_lines: Option<HashMap<String, DrawElement>>,
    /// An in-flight eased camera move. See `style.rs`.
    camera_anim: Option<style::CameraAnim>,
    /// The film being made of the board, when one is: the viewport is its picture. See
    /// `film.rs`.
    film: Option<film::Film>,
    /// The host's UI over each side of the canvas, which a reveal keeps clear of. See
    /// `style.rs` › `set_viewport_offsets`.
    viewport_offsets: crate::Offsets,
    /// `prefers-reduced-motion`, set once by the host (`bindCanvas.ts`) and kept current on
    /// change. An eased camera move lands at once rather than animating; see `style.rs` ›
    /// `animate_camera_to`.
    reduced_motion: bool,
}

impl Default for DrawEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawEngine {
    pub fn new() -> Self {
        Self {
            scene: Scene::new([]),
            theme: light_theme(),
            grid: GridSettings::default(),
            camera: IDENTITY,
            width: 0.0,
            height: 0.0,
            dpr: 1.0,
            dirty: true,
            motion_until: 0.0,
            disposed: false,
            now_ms: 0.0,
            measure_text: default_measure,
            measure_line: None,
            text_cache: crate::text::MeasureCache::new(),
            tool: DrawTool::Select,
            tool_before_toggle: DrawTool::Select,
            tool_locked: false,
            next_style: DrawElementStylePatch::default(),
            next_sticky_stroke: crate::scene::sticky::DEFAULT_STICKY_NOTE_STROKE.to_owned(),
            next_sticky_background: crate::scene::sticky::DEFAULT_STICKY_NOTE_BG.to_owned(),
            next_font_size: DEFAULT_FONT_SIZE,
            next_font_is_key: true,
            next_width_is_key: true,
            next_font_family: crate::text::font::DEFAULT_FONT_FAMILY,
            next_lettering: crate::scene::Lettering::default(),
            next_text_align: None,
            next_vertical_align: None,
            next_start_arrowhead: None,
            next_end_arrowhead: None,
            next_arrow_type: ArrowType::Round,
            next_figure: crate::scene::figure::FigureParams::default(),
            original_container_heights: HashMap::new(),
            interaction: None,
            editing_linear: None,
            selected_points: None,
            editing_group_id: None,
            narrow_on_click: None,
            copy_on_drag: false,
            reopen_text_on_click: None,
            multi_linear: None,
            finished_by_press: None,
            selected_ids: HashSet::new(),
            clipboard_buffer: None,
            snap_guides: Vec::new(),
            objects_snap: false,
            dynamic_size: false,
            binding_highlight: None,
            binding_point: None,
            binding_snaps: None,
            binding_elbow: false,
            bind_drag_origin: None,
            laser: crate::interaction::LaserTrails::default(),
            peer_lasers: HashMap::new(),
            erasing: HashSet::new(),
            erasing_revision: 0,
            eraser_size_px: eraser::ERASER_SIZE_DEFAULT,
            eraser_mode: eraser::EraserMode::Object,
            cutting: cut::CutSession::default(),
            pointer_at: None,
            reveal: HashMap::new(),
            reveal_revision: 0,
            waiting_revision: 0,
            show_live: HashSet::new(),
            playing: false,
            playback_frame: None,
            hand: None,
            hand_kept: hand::HandKept::default(),
            scene_clock: 0.0,
            motion_clock: 0.0,
            moving: false,
            motion_shown: HashMap::new(),
            seen: seen::SeenKept::default(),
            cuts_kept: std::cell::RefCell::default(),
            act_preview: None,
            animation_preview: None,
            arrivals: HashMap::new(),
            onion_skin: false,
            underlays_shown: true,
            underlays_hushed: false,
            adjusting_underlay: None,
            last_made_in: None,
            last_made_loose: None,
            left_piece: HashMap::new(),
            opened_with: HashSet::new(),
            piece_notes: HashMap::new(),
            made_from: HashMap::new(),
            alt_held: false,
            pointer_pressure: pointer::NO_PRESSURE,
            pressed_at: pointer::NO_PRESSURE,
            pointer_kind: PointerKind::default(),
            closing_press: false,
            smoothing: None,
            made_in: None,
            ctrl_held: false,
            history: SnapshotHistory::new(stamp::HistoryEntry::default(), |entry| entry.seq, 200),
            history_seq: 0,
            settled_selection: std::rc::Rc::default(),
            pointer_open: false,
            pressed_scene: None,
            history_held: false,
            secondary_pan: None,
            suppress_next_context_menu: false,
            remote_refused: std::collections::HashMap::new(),
            events: EngineEvents::default(),
            peers: Vec::new(),
            held: HashMap::new(),
            style_revision: 0,
            copied_styles: None,
            style_preview: HashMap::new(),
            text_session: None,
            fonts_epoch: 0,
            flowchart_creator: None,
            flowchart_navigator: flowchart::FlowchartNavigator::default(),
            conversion_font_sizes: None,
            conversion_lines: None,
            camera_anim: None,
            film: None,
            viewport_offsets: crate::Offsets::default(),
            reduced_motion: false,
        }
    }

    pub fn set_now(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
        // Faded laser strokes are dropped here rather than while painting, so the paint
        // view can stay borrow-only. Without it a long presentation keeps one dead stroke
        // per flick and walks all of them every frame to draw nothing.
        //
        // A dropped stroke may still be on the canvas, and a host call moves the clock here
        // between two frames: the drop asks for the frame that takes it off.
        let own = self.laser.prune(now_ms);
        if self.prune_peer_lasers(now_ms) || own {
            self.request_draw();
        }
        self.tick_camera_anim(now_ms);
    }

    /// [`Self::set_now`] for a host about to move the camera itself. What it asks for was worked
    /// out from the camera it can read, so an ease on its way ends there and not a step further.
    pub fn take_camera(&mut self, now_ms: f64) {
        self.camera_anim = None;
        self.set_now(now_ms);
    }

    /// Measures by size alone: every family is measured as one. Kept for hosts that
    /// have no fonts to tell apart; [`Self::set_measure_line`] replaces it.
    pub fn set_measure_text(&mut self, measure: fn(&str, f64) -> (f64, f64)) {
        self.measure_text = measure;
        self.measure_line = None;
        // Everything cached was measured by the hook this replaces.
        self.text_cache.clear();
    }

    /// Measures one line in a font: its advance width, kerning included — what the
    /// browser's `measureText` answers with `ctx.font` set to
    /// [`crate::text::font::font_string`].
    pub fn set_measure_line(&mut self, measure: fn(&str, crate::text::FontKey) -> f64) {
        self.measure_line = Some(measure);
        self.text_cache.clear();
    }

    pub fn drain_events(&mut self) -> EngineEvents {
        std::mem::take(&mut self.events)
    }

    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
        self.act_preview = None;
        self.made_in = None;
        self.last_made_in = None;
        self.last_made_loose = None;
        self.adjusting_underlay = None;
        self.end_animation_preview();
        // Whatever the painter holds is a picture of the scene this replaced.
        self.scene.start_journal();
        self.opened_with = self
            .scene
            .iter_ordered()
            .filter(|el| el.frame_id.is_some() && !el.is_deleted)
            .map(|el| el.id.clone())
            .collect();
        // Built by adding every element, so every element was pending for the host —
        // and the first edit after loading a board sent the whole board as its delta:
        // five megabytes of JSON for one stroke on a board of 2,000, serialised here and
        // parsed twice more on the other side. The host supplied this scene; it has it.
        self.scene.forget_pending();
        // Whatever was being typed was typed into the scene this replaced.
        self.drop_text_session(None);
        self.reset_history();
        self.revalidate_editing();
        self.touch_style();
        // A show being looked at is of this scene now: the one replaced took its live
        // set with it.
        self.refresh_show_live();
        self.request_draw();
    }

    pub fn get_scene(&self) -> Vec<DrawElement> {
        self.scene.to_array()
    }

    pub fn set_theme(&mut self, theme: DrawTheme) {
        self.theme = theme;
        self.request_draw();
    }

    pub fn theme(&self) -> &DrawTheme {
        &self.theme
    }

    pub fn set_grid(&mut self, grid: GridSettings) {
        self.grid = grid;
        self.request_draw();
    }

    pub fn grid(&self) -> GridSettings {
        self.grid
    }

    /// Turns snapping to other elements on or off.
    ///
    /// A preference, like the grid: not part of the drawing, and not undoable.
    pub fn set_objects_snap(&mut self, on: bool) {
        self.objects_snap = on;
        if !on {
            self.snap_guides.clear();
        }
        self.request_draw();
    }

    pub fn objects_snap(&self) -> bool {
        self.objects_snap
    }

    /// Turns dynamic size on or off. Elements already made keep the scale they have.
    pub fn set_dynamic_size(&mut self, on: bool) {
        self.dynamic_size = on;
        // What a width is counted in changes with it (`selection_style.rs` › `WidthUnit`).
        self.touch_style();
    }

    pub fn dynamic_size(&self) -> bool {
        self.dynamic_size
    }

    /// The `size_scale` a new element gets.
    ///
    /// With the setting on it is `1/zoom`, at any zoom: what is made looks on screen as it
    /// would at 100%. With it off it is [`crate::camera::depth_unit`] — nothing anywhere
    /// the oracle goes, so an element drawn there is the oracle's, field for field, and
    /// past its range the scale that makes the element look as it would at the oracle's
    /// limit. Without that, a stroke drawn at 1,000,000% would be twenty thousand pixels
    /// wide and one drawn at 0.001% a fifty-thousandth of one.
    ///
    /// `None` at exactly 1.
    pub(crate) fn compute_size_scale(&self) -> Option<f64> {
        let scale = if self.dynamic_size {
            1.0 / self.camera.scale
        } else {
            self.unit()
        };
        (scale != 1.0 && scale.is_finite() && scale > 0.0).then_some(scale)
    }

    /// The scene the point `at` is in, if it is in one.
    fn scene_at(&self, at: Point) -> Option<&DrawElement> {
        crate::scene::frame_at(self.scene.iter_ordered(), at)
    }

    /// The `size_scale` a new element begun at `at` gets.
    ///
    /// **Inside a scene it is the scene's own**, whatever the zoom and whether dynamic size
    /// is on or off: one pixel of the video ([`crate::scene::scene_pixel`]). So a width, a
    /// font size or a corner chosen for something made inside a scene is that many pixels of
    /// the film, and zooming in to draw a detail does not thin its line. Anywhere else it is
    /// the camera's ([`Self::compute_size_scale`]). The owner's decision, 2026-12-30; it
    /// narrows the one of 2026-10-21 inside frames only (`docs/reference/dynamic-size.md`).
    pub(crate) fn size_scale_at(&self, at: Point) -> Option<f64> {
        match self.scene_at(at).and_then(crate::scene::scene_pixel) {
            Some(pixel) => (pixel != 1.0).then_some(pixel),
            None => self.compute_size_scale(),
        }
    }

    /// How something she is making at `at` now is counted, which is also where her next
    /// mark is counted ([`Self::counting_scene`]).
    pub(crate) fn made_at(&mut self, at: Point) -> Counted {
        self.now_drawing_in(self.scene_at(at).map(|frame| frame.id.clone()));
        let size_scale = self.size_scale_at(at);
        Counted {
            unit: self.next_unit(),
            scale: size_scale.unwrap_or(1.0),
            size_scale,
        }
    }

    /// Says which scene she is drawing in, or that it is none.
    pub(crate) fn now_drawing_in(&mut self, scene: Option<String>) {
        let made_in = Some(scene);
        if self.made_in != made_in {
            self.made_in = made_in;
            self.touch_style();
        }
    }

    /// The scene the size of her next mark is counted in while nothing is selected: the one
    /// her last gesture began in, and none when it began in none; if she has made nothing
    /// since the board opened — or
    /// that scene is gone — the one that holds the middle of the view; else none.
    ///
    /// Not "the scene the pointer is over": a finger is over nothing until it draws. Nor
    /// [`Self::drawing_scene`], which goes with what she is looking at: that is where a
    /// tracing picture is put and a piece begun, and a line she drew beside her scene is
    /// counted beside it.
    pub fn counting_scene(&self) -> Option<&DrawElement> {
        if self.drawing_where_she_looks() {
            return self.scene_at(self.screen_to_world(self.width / 2.0, self.height / 2.0));
        }
        let id = self.made_in.as_ref()?.as_deref()?;
        self.scene.get(id)
    }

    /// Whether [`Self::counting_scene`] follows the view: she has made nothing yet, or the
    /// scene she made it in is gone.
    fn drawing_where_she_looks(&self) -> bool {
        match &self.made_in {
            None => true,
            Some(None) => false,
            Some(Some(id)) => self.scene.get(id).is_none_or(|frame| frame.is_deleted),
        }
    }

    /// One world unit of the oracle's, at this camera: [`crate::camera::depth_unit`]. What
    /// a threshold a gesture is judged by is multiplied by, so it is the same number of
    /// pixels past the oracle's range as at its limit. Exactly 1 inside the range.
    pub(crate) fn unit(&self) -> f64 {
        crate::camera::depth_unit(self.camera.scale)
    }

    /// [`create_element`] at `size_scale` ([`Self::made_at`], and the camera's
    /// for a frame, which is in no scene): the width and the size the gesture starts from
    /// are multiplied, and the scale recorded.
    fn create_element_with_dynamic_size(
        &self,
        kind: DrawElementType,
        geometry: Geometry,
        mut style: DrawElementStyle,
        now: f64,
        size_scale: Option<f64>,
    ) -> DrawElement {
        let mut geometry = geometry;
        if let Some(scale) = size_scale {
            style.stroke_width *= scale;
            geometry.width *= scale;
            geometry.height *= scale;
        }
        let mut element = create_element(kind, geometry, style, now);
        element.size_scale = size_scale;
        element
    }

    /// `prefers-reduced-motion`: a preference like the grid and object-snap above, kept
    /// current by the host rather than read from here — WASM has no `matchMedia`.
    pub fn set_reduced_motion(&mut self, on: bool) {
        self.reduced_motion = on;
    }

    /// A world point rounded onto the grid, or unchanged when the grid is not snapping.
    ///
    /// Every gesture that positions something goes through this, so turning the grid on
    /// changes drawing, dragging and resizing together rather than only one of them.
    pub(crate) fn snap(&self, point: Point) -> Point {
        let (x, y) = self.grid_here().snap_point(point.x, point.y);
        Point { x, y }
    }

    /// The grid as it stands at this camera: the person's own, with its cell taken at the
    /// decade there is something to see at ([`crate::camera::grid_decade`]). Theirs exactly
    /// anywhere the oracle goes. What snaps, what is painted and what an arrow key steps
    /// by all read this one, so they cannot disagree about where the lines are.
    pub(crate) fn grid_here(&self) -> GridSettings {
        GridSettings {
            size: self.grid.effective_size() * crate::camera::grid_decade(self.camera.scale),
            ..self.grid
        }
    }

    /// Where a **pointer gesture** lands: the grid, unless Ctrl/Cmd is held.
    ///
    /// The oracle gates a grid lookup on a held modifier, in two spellings, and
    /// **not everywhere**: `getGridPoint(..., event[KEYS.CTRL_OR_CMD] ? null : gridSize)`
    /// where the live event carries it (`points.ts@1118751f:74-80` is where the `null` grid
    /// returns the point unchanged), and
    /// `getGridPoint(..., lastPointerDownEvent?.[KEYS.CTRL_OR_CMD] ? null : gridSize)`
    /// where the call happens on a key event and reads the modifier of an *earlier press* --
    /// `:9974`, `:10014`, `:10067`, `:10443`, `:10512`. Two sites differ again: `:9229` ORs in
    /// `|| isElbowArrowOnly`, and `:9899` passes **bare `null`**, so a freedraw press origin is
    /// never rounded at all.
    ///
    /// Counting it as "fifteen call sites that all do this" was my error, and it became a
    /// comment in this file by way of a brief. 6.4 measured the real shape: **16 sites, 12 on
    /// the event, 5 on `lastPointerDownEvent`, one on a disjunction, and one that opts out.**
    ///
    /// **6.3 settled the opt-out.** It was filed as "a behaviour change rather than a gate",
    /// which was right about the mechanism and wrong about the scope: the freedraw press
    /// origin and the freedraw move are **one** rule, because a stroke's points are the raw
    /// pointer less the raw origin (`App.tsx@1118751f:11181-11196`). A freedraw stroke no
    /// longer comes through here at all, press and move alike, so this gate has fifteen
    /// sites behind it — which is what the count above means. `docs/reference/drawing.md`
    /// › "A freedraw stroke is outside the grid entirely", and `ci_freedraw_origin.rs`.
    ///
    /// Deliberately not [`Self::snap`], which the paste path uses. Duplicating and
    /// pasting grid-snap with no modifier test at all (`App.duplicate.ts@1118751f:97-101`
    /// passes `getEffectiveGridSize()` bare), and a Ctrl+V would then arrive as a paste
    /// that had silently stopped snapping.
    pub(crate) fn snap_gesture(&self, point: Point) -> Point {
        if self.ctrl_held {
            return point;
        }
        self.snap(point)
    }

    /// Whether **objects** snap for the gesture about to be reported.
    ///
    /// The preference, inverted for as long as Ctrl/Cmd is held, and never while the grid
    /// is snapping. The oracle's own expression
    /// (`snapping.ts@1118751f:178-184`) consults the grid only for the *inverted* case;
    /// this one refuses both, because a grid and a nearby object give different answers
    /// and a result that depends on which won by a pixel is worse than either.
    ///
    /// One function for all three paths — moving (`pointer_move.rs` › `move_selection`),
    /// drawing (`move_draft`) and resizing (`move_resize`) — so the rule cannot drift
    /// between them, which is the way this codebase got a move-only gate in the first
    /// place.
    pub(crate) fn objects_snap_gesture(&self, invert_snap: bool) -> bool {
        if self.grid().enabled && self.grid().snap {
            return false;
        }
        self.objects_snap != invert_snap
    }

    /// The objects a snap may aim at, as boxes: on screen, and none of the gesture's own.
    ///
    /// `moving` says whether an id belongs to the gesture — a predicate rather than a
    /// collection because a move has a set, a draft has one id and a resize one or a
    /// group, and this runs on every frame of every one of them.
    ///
    /// Culled to the viewport for the two reasons `begin_move` already gave, and the
    /// oracle's `getVisibleAndNonSelectedElements` for the same two
    /// (`snapping.ts@1118751f:315-326`): a guide to something off screen is drawn where
    /// nobody can see it, and gathering candidates from the whole document makes the snap
    /// cost the size of the board on *every frame of every drag*.
    pub(crate) fn snap_targets(
        &self,
        moving: impl Fn(&str) -> bool,
    ) -> Vec<crate::camera::WorldBounds> {
        let view = crate::visible_world_rect(self.camera, self.width, self.height);
        self.scene
            .iter_ordered()
            .filter(|el| !el.is_underlay())
            .filter(|el| !moving(&el.id) && el.container_id.as_ref().is_none_or(|id| !moving(id)))
            .map(crate::scene::element_bounds)
            .filter(|b| {
                b.min_x <= view.max_x
                    && b.max_x >= view.min_x
                    && b.min_y <= view.max_y
                    && b.max_y >= view.min_y
            })
            .collect()
    }

    pub fn set_viewport(&mut self, width: f64, height: f64, dpr: f64) {
        if self.film_keeps_window(width, height, dpr) {
            return;
        }
        self.width = width;
        self.height = height;
        self.dpr = dpr;
        self.request_draw();
    }

    pub fn viewport(&self) -> (f64, f64, f64) {
        (self.width, self.height, self.dpr)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn in_motion(&self) -> bool {
        self.film.is_none() && self.now_ms < self.motion_until
    }

    /// Whether another frame is owed, for any reason.
    ///
    /// The single question a host's frame loop should ask. `is_dirty` alone is not it:
    /// dirtiness means "something changed", and a fading laser changes with no input at
    /// all, so a loop that stopped at `dirty || in_motion` would freeze a trail
    /// part-faded until something unrelated happened to repaint.
    ///
    /// Answering here rather than in each host is the point — otherwise every frontend
    /// has to learn, separately, every reason the engine might still have work to do.
    pub fn needs_frame(&self) -> bool {
        !self.disposed && (self.owes_a_picture() || self.in_motion())
    }

    /// Whether the picture on the canvas is not, or will not stay, the one to show. Motion is
    /// no reason here: a camera that has stopped shows the same picture until it has settled.
    fn owes_a_picture(&self) -> bool {
        self.dirty
            || self.laser.is_active(self.now_ms)
            || self.peer_laser_active()
            || self.camera_anim.is_some()
    }

    /// Starts the frame at `now_ms`: moves the clock there, and says whether there is
    /// anything to paint. When there is not, the host paints nothing and lets its loop turn
    /// for as long as [`Self::needs_frame`] says, so the settled picture is reached.
    ///
    /// Everything that changes the picture calls `request_draw`, and so does the clock for
    /// what ends as it moves: a stroke that has faded, a camera that has landed. Out of
    /// motion every frame is due: the settled picture, and each one of a film (`in_motion` is
    /// false while one is made), which the host takes off the canvas.
    pub fn frame_due(&mut self, now_ms: f64) -> bool {
        self.set_now(now_ms);
        self.owes_a_picture() || !self.in_motion()
    }

    pub fn is_disposed(&self) -> bool {
        self.disposed
    }

    pub fn destroy(&mut self) {
        self.disposed = true;
        self.dirty = false;
    }

    pub(crate) fn request_draw(&mut self) {
        if !self.disposed {
            self.dirty = true;
        }
    }

    fn bump_motion(&mut self) {
        self.motion_until = self.now_ms + MOTION_MS;
    }

    pub fn screen_to_world(&self, sx: f64, sy: f64) -> Point {
        crate::screen_to_world(self.camera, sx, sy)
    }

    /// Topmost element under the pointer, locked ones included, a label standing for its
    /// shape ([`Self::element_at`]) — what a right-click selects and opens the menu on
    /// (`openContextMenu`, `App.tsx@1118751f:13276-13279`; `hitElementBoundText`,
    /// `packages/element/src/collision.ts@1118751f:252-278`).
    ///
    /// By reference, like [`Self::element_at`]: this is called from JS on hover and on
    /// every click, and cloning the document to answer one question about one element made
    /// the cost of a click scale with the size of the board.
    pub fn hit_test(&self, sx: f64, sy: f64, tolerance: f64) -> Option<DrawElement> {
        self.element_at(sx, sy, tolerance, |_| true).cloned()
    }

    /// Whether a screen point falls inside the padded common bounding box of the current
    /// selection, with no element itself under it — a right-click there still opens the
    /// element menu, not the board's (`isHittingCommonBoundingBoxOfSelectedElements`,
    /// `App.tsx@1118751f:9791-9812`). `None` with fewer than two selected, as the oracle's
    /// does: a single element is already caught by [`Self::hit_test`] itself.
    pub fn hits_selection_box(&self, sx: f64, sy: f64) -> bool {
        if self.selected_ids.len() < 2 {
            return false;
        }
        let Some(bounds) = crate::scene::geometry::scene_outline_bounds(
            self.scene
                .iter_ordered()
                .filter(|element| self.selected_ids.contains(&element.id)),
        ) else {
            return false;
        };
        let at = self.screen_to_world(sx, sy);
        let padding = COMMON_BOX_PADDING_PX / self.camera.scale;
        let threshold = self.collision_tolerance();
        at.x > bounds.min_x - padding - threshold
            && at.x < bounds.max_x + padding + threshold
            && at.y > bounds.min_y - padding - threshold
            && at.y < bounds.max_y + padding + threshold
    }

    /// The topmost element under a screen point that `eligible` accepts, a label standing
    /// for its shape. The oracle leaves bound text out of what a point hits and hits a
    /// shape through its label instead (`getElementsAtPosition`, `hitElement`,
    /// `App.tsx@1118751f:6713-6737`, `:6784-6829`), so a press or a right-click on a label
    /// picks up the shape — which a command then acts on whole, as a label on its own
    /// moves only with its shape.
    ///
    /// Nor is a thing hit where its frame cuts it off, which nobody sees (`:6738-6757`): the
    /// press goes to what is under it. Not so an embed, whose page no frame cuts off
    /// ([`Self::frame_hiding`]). Asked by the painter's own answer
    /// ([`Self::frame_cutting`]), so one painted whole is hit: a child of its frame that lies
    /// wholly outside it, which the oracle's press never finds, could not be picked up by
    /// hand again.
    ///
    /// What a peer is changing is hit where they have it now ([`Self::previews`]), which is where
    /// it is seen; its place in the stack is the scene's, and so is what is handed back. What they
    /// are drawing that is in no scene yet is not found: it has no place in the stack.
    pub(crate) fn element_at(
        &self,
        sx: f64,
        sy: f64,
        tolerance: f64,
        eligible: impl Fn(&DrawElement) -> bool,
    ) -> Option<&DrawElement> {
        let at = self.screen_to_world(sx, sy);
        // **Where it is shown.** While an act is looked at, the rig stands in its pose
        // (`rig.rs` › `posed_now`), and a click on the raised hand is a click on the
        // hand: each posed thing is asked about the point taken back through its pose,
        // and a hidden one is not there. At rest, and while nothing is posed, this is
        // the point itself — the map is empty.
        let posed = self.posed_now();
        let hits = |element: &DrawElement| {
            let (x, y, reach) = match posed.get(&element.id) {
                None => (at.x, at.y, tolerance),
                Some(moved) if moved.hidden => return false,
                Some(moved) => {
                    let Some(back) = crate::scene::motion::invert(moved.matrix) else {
                        return false;
                    };
                    let [x, y] = crate::scene::motion::apply(back, [at.x, at.y]);
                    // A pose can make a thing bigger: the reach of a click is in pixels.
                    let grown = (moved.matrix[0] * moved.matrix[3]
                        - moved.matrix[1] * moved.matrix[2])
                        .abs()
                        .sqrt();
                    (x, y, tolerance / grown.max(f64::MIN_POSITIVE))
                }
            };
            crate::hit_test_element(element, x, y, reach)
        };
        let sight = self.sight();
        let seen = |element| Self::as_shown(element, &sight.previews);
        let in_sight = |element: &DrawElement| {
            let moved = posed.contains_key(&element.id);
            self.in_sight_at(element, at, moved, &sight)
        };
        self.scene.iter_ordered().rev().find(|element| {
            if !eligible(element)
                || self.out_of_reach(element)
                || (element.kind == crate::scene::DrawElementType::Text
                    && self.container_of(element).is_some())
            {
                return false;
            }
            let shown = seen(element);
            let hit = hits(shown)
                || shown
                    .bound_text_id
                    .as_deref()
                    .and_then(|id| self.scene.get(id))
                    .map(seen)
                    .is_some_and(|label| !label.is_deleted && hits(label));
            hit && !shown.is_deleted && in_sight(shown)
        })
    }

    /// What a double click at `at`, in world units, may open: nothing its frame hides there,
    /// as a press finds nothing there ([`Self::element_at`]).
    fn selectable_at(&self, at: crate::camera::Point) -> Vec<DrawElement> {
        let sight = self.sight();
        self.scene
            .iter_ordered()
            .filter(|el| !self.untouchable(el) && self.in_sight_at(el, at, false, &sight))
            .cloned()
            .collect()
    }

    /// How close a click has to be to count as landing on an element.
    ///
    /// Excalidraw's `DEFAULT_COLLISION_THRESHOLD`, in screen pixels so it does not shrink
    /// to nothing when zoomed out. It matters more than it used to: a transparent shape
    /// is hit only on its outline, and a two-pixel band around a hand-drawn stroke is not
    /// something anyone can aim at.
    pub(crate) fn collision_tolerance(&self) -> f64 {
        COLLISION_PX / self.camera.scale
    }

    /// Where the selection frame and handles sit, for both painting and hit testing.
    pub(crate) fn handle_layout(&self) -> crate::selection::HandleLayout {
        crate::selection::HandleLayout::screen(HANDLE_PX, ROTATE_GAP_PX, self.camera.scale)
    }

    pub fn set_tool(&mut self, tool: DrawTool) {
        self.set_tool_step(tool);
        self.refresh_live();
    }

    fn set_tool_step(&mut self, tool: DrawTool) {
        if tool == self.tool {
            return;
        }
        self.finished_by_press = None;
        // Reaching for another tool is an answer to "is this path finished?" too, and
        // leaving it open would strand it: nothing else would ever end it, and the next
        // click of the line tool would carry on from wherever it was abandoned. Not
        // `finish_linear`, which settles the tool — the caller is already choosing one.
        self.finish_multi_linear();
        // Leaving the eraser mid-sweep lets its marks go, as Excalidraw's `endPath` on a
        // tool change does: with the eraser gone, nothing would ever delete them or
        // clear them, and they would stay faded.
        if self.tool == DrawTool::Eraser {
            self.abandon_sweep();
        }
        // Remembered before the move, and never the tool being left if that tool is
        // itself a toggle — otherwise pressing E twice would bounce the eraser against
        // itself instead of returning you to what you were drawing.
        if !crate::is_toggle_tool(self.tool) {
            self.tool_before_toggle = self.tool;
        }
        // The eraser's ring comes and goes with it, wherever the pointer is resting: a
        // frame for the one that was there, and one for the one that now is.
        self.redraw_eraser_ring();
        self.tool = tool;
        self.redraw_eraser_ring();
        self.events.tool = Some(tool);
        // The arrow tool's hover suggestion goes with it.
        self.clear_binding_suggestion();
        // Picking any tool but select puts down whatever was being held.
        // `setActiveTool` does the same (`App.tsx@1118751f:6213-6228`), and the reason is the
        // style panel: it offers the union of what the active tool can style and what the
        // selection can, and a swatch applies to the selection whenever there is one. So
        // a shape left selected from a moment ago silently captures the colour meant for
        // the next thing drawn — choosing a green for the bucket recoloured the rectangle
        // behind it, and the fill still came out the fallback shade.
        //
        // Going back to select is how a person picks up what they have just made, so that
        // one direction keeps it.
        //
        // What was held stays what the next step begins with: the oracle's `setActiveTool`
        // captures nothing for a shape tool (`App.tsx@1118751f:6110-6256`), so undoing the
        // shape it draws selects again what the tool put down. See `stamp.rs`.
        //
        // The pencil is the exception: picking it records the selection it lets go of
        // (`App.tsx@1118751f:6204-6206`; "should create entry when selecting freedraw",
        // `history.test.tsx@1118751f:1249`), so undoing a stroke leaves nothing selected
        // and the colour then picked for the pencil restyles nothing. Settled even when
        // nothing was held: a shape tool picked before it may have kept an older one.
        // Auto-shape, which the oracle lacks, goes with the shape tools — like them, it
        // leaves what it made selected.
        if tool == DrawTool::Freedraw {
            self.clear_selection();
            self.settle_selection();
        } else if tool != DrawTool::Select {
            let settled = std::rc::Rc::clone(&self.settled_selection);
            self.clear_selection();
            self.settled_selection = settled;
        }
    }

    /// Choose a tool the way a keyboard shortcut does.
    ///
    /// The difference from [`set_tool`](Self::set_tool) is the return trip: pressing the
    /// hand or the eraser key while that tool is already active goes back to the tool it
    /// interrupted. A toolbar button must *not* do this — the button shows the tool as
    /// active, so switching away on a second click would contradict what is on screen —
    /// which is why the two doors are separate.
    pub fn activate_tool(&mut self, tool: DrawTool) {
        self.activate_tool_step(tool);
        self.refresh_live();
    }

    fn activate_tool_step(&mut self, tool: DrawTool) {
        if tool == self.tool && crate::is_toggle_tool(tool) {
            // Toggling back is leaving the tool too, and skips `set_tool`: pressing E
            // again mid-sweep switched to select while the sweep went on marking, and
            // the release deleted what it had marked.
            if tool == DrawTool::Eraser {
                self.abandon_sweep();
            }
            let back = self.tool_before_toggle;
            self.redraw_eraser_ring();
            self.tool = back;
            self.events.tool = Some(back);
            self.redraw_eraser_ring();
            return;
        }
        // The arrow key again, with the arrow tool already out, moves the next arrow on to
        // the next type (`App.tsx@1118751f:5706-5714`). The tool is announced again, as
        // the oracle sets it again (`:5735-5737`): nothing else tells the host its panel
        // is stale.
        if tool == DrawTool::Arrow && self.tool == DrawTool::Arrow {
            self.next_arrow_type = self.next_arrow_type.cycled();
            self.touch_style();
            self.events.tool = Some(tool);
            return;
        }
        self.set_tool(tool);
    }

    pub fn get_tool(&self) -> DrawTool {
        self.tool
    }

    pub fn set_next_style(&mut self, patch: DrawElementStylePatch) {
        self.take_next_style(&patch);
        self.touch_style();
    }

    pub fn get_next_style(&self) -> DrawElementStyle {
        crate::merge_style(&default_element_style(), &self.next_style)
    }

    pub fn get_selection(&self) -> Vec<String> {
        self.selected_ids.iter().cloned().collect()
    }

    pub fn get_selected_elements(&self) -> Vec<DrawElement> {
        self.selected_ids
            .iter()
            .filter_map(|id| self.scene.get(id).cloned())
            .filter(|el| !el.is_deleted)
            .collect()
    }

    fn set_selection(&mut self, ids: impl IntoIterator<Item = String>) {
        // The one door every selection goes through — a click, a marquee, a lasso, select
        // all, a group expanding — so what someone else holds can never be let in, and
        // nothing that acts on the selection can touch it. See `peers.rs`.
        // Nor can a tracing picture nobody is adjusting. What is asked for decides: beside
        // anything else, or in place of nothing, the one in hand is let go.
        let mut ids: HashSet<String> = ids.into_iter().filter(|id| !self.is_held(id)).collect();
        let in_hand = self
            .adjusting_underlay
            .take()
            .filter(|id| ids.len() == 1 && ids.contains(id) && self.is_live_underlay(id));
        ids.retain(|id| {
            in_hand.as_ref() == Some(id)
                || !self.scene.get(id).is_some_and(DrawElement::is_underlay)
        });
        self.adjusting_underlay = in_hand;
        self.selected_ids = ids;
        // A pose is of what was selected: another selection has none to show.
        self.end_act_preview();
        // The point editor belongs to one element, and closes the moment that element
        // stops being the only thing held. Without this it survives onto whatever is
        // picked up next, which shows a stranger's corners over the new selection.
        if let Some(editing) = self.editing_linear.as_deref() {
            if self.selected_ids.len() != 1 || !self.selected_ids.contains(editing) {
                self.editing_linear = None;
            }
        }
        // The points held belong to the editor that is closing. Left behind, a fresh
        // `LinearElementEditor` over the next line would open already holding indices
        // that name somebody else's points, and the first Delete would remove them —
        // the oracle never has this state to get wrong, because it constructs a new
        // editor with `selectedPointsIndices: null` on every selection change
        // (`linearElementEditor.ts@1118751f:199`, `_getLinearElementEditor`,
        // `selection.ts@1118751f:248-266`).
        self.selected_points = None;
        self.revalidate_editing();
        self.settle_selection();
        self.touch_style();
        self.events.selection = Some(self.get_selection());
        self.request_draw();
    }

    /// Drops the group being edited unless it is still true: everything held is inside
    /// it and it is still a group. Checked on every selection change rather than at each
    /// way out — an empty click, select-all, an undo — because it used to be cleared at
    /// two of them, and every one it missed left clicks and marquees board-wide resolving
    /// inside a group they had nothing to do with. The scene changing under a selection —
    /// a peer's patch, a board loaded, the eraser — checks it too.
    pub(crate) fn revalidate_editing(&mut self) {
        if let Some(editing) = self.editing_group_id.as_deref() {
            if !crate::edit::keeps_editing(self.scene.iter_ordered(), &self.selected_ids, editing) {
                self.editing_group_id = None;
            }
        }
    }

    /// Selects what a marquee or lasso caught, grown to whole groups.
    ///
    /// At the level being edited when all of it lies inside that group; otherwise the
    /// group is left first and it grows at the top level. Growing inside and then leaving
    /// held whatever was caught outside without its group, beside *part* of the one being
    /// edited — the state Ctrl+G turns into groups that overlap instead of nesting.
    ///
    /// A deliberate divergence for a shift-drag that reaches outside the group: the oracle
    /// keeps the group there and grows each side differently (`App.tsx@1118751f:11339-11353`),
    /// which is that same state.
    fn select_caught(&mut self, ids: HashSet<String>) {
        if let Some(editing) = self.editing_group_id.as_deref() {
            if !crate::edit::keeps_editing(self.scene.iter_ordered(), &ids, editing) {
                self.editing_group_id = None;
            }
        }
        let editing = self.editing_group_id.as_deref();
        let grown = crate::edit::expand_within(self.scene.iter_ordered(), ids, editing);
        self.set_selection(grown);
    }

    /// Whether this element offers its individual points rather than a bounding box.
    ///
    /// The shape of the element decides it — two points or fewer — plus the one element
    /// the person has explicitly opened by double clicking it.
    pub(crate) fn shows_point_handles(&self, element: &DrawElement) -> bool {
        !self.offers_transform_handles(element)
    }

    /// Whether a press on this element offers a bounding box with handles on it.
    ///
    /// The negation of [`Self::shows_point_handles`], named for what the five gates on
    /// `handleSelectionOnPointerDown` are about
    /// (`packages/excalidraw/components/App.tsx@1118751f:9351-9364`):
    ///
    /// ```ts
    /// if (
    ///   selectedElements.length === 1 &&                        // :9352
    ///   !this.state.selectedLinearElement?.isEditing &&          // :9353
    ///   !isElbowArrow(selectedElements[0]) &&                    // :9354
    ///   !(isLinearElement(selectedElements[0]) &&
    ///     (this.editorInterface.userAgent.isMobileDevice ||
    ///      selectedElements[0].points.length === 2)) &&          // :9355-9359
    ///   !(this.state.selectedLinearElement &&
    ///     this.state.selectedLinearElement.hoverPointIndex !== -1)  // :9360-9363
    /// ) {
    /// ```
    ///
    /// The first four of those, read one at a time:
    ///
    /// - **`:9352`** is about the *selection*, not the element, so it is
    ///   [`Self::selection_offers_transform_handles`] — five gates in a row, and this one
    ///   is about what is held rather than what was pressed.
    /// - **`:9353`** is this element's point editor being open, which is
    ///   [`Self::editing_linear`] — the same `isEditing` the oracle keeps beside
    ///   `selectedPointsIndices` in one object (`linearElementEditor.ts:196-197`).
    /// - **`:9354`** and **`:9355-9359`** are both [`is_point_edited`], which is the
    ///   elbow and the two-point rule in one predicate: an elbow arrow of any length is
    ///   routed rather than drawn, and two points make a degenerate box, so neither is
    ///   offered one (`transformHandles.ts@1118751f:352` is
    ///   `element.points.length > 2`). The oracle's `isMobileDevice` half of `:9357` has
    ///   no counterpart and needs none — a touch device gets its own treatment of the
    ///   point handles rather than a different answer to this question.
    /// - **`:9360-9363`** is `hoverPointIndex`, which **this engine does not have**. The
    ///   oracle's is `-1` until a point drag sets it (`linearElementEditor.ts:214`), and
    ///   it exists so that a press on a point under the cursor is not read as a resize.
    ///   Here that press is routed by the point-hit test in `pointer.rs` instead, which
    ///   is the same answer reached a different way, so the gate is trivially true and
    ///   **no field was invented to satisfy it**.
    pub fn offers_transform_handles(&self, element: &DrawElement) -> bool {
        !crate::selection::linear::is_point_edited(element)
            && self.editing_linear.as_deref() != Some(element.id.as_str())
    }

    /// Whether the press path would offer a bounding box for what is selected — gate one
    /// on top of [`Self::offers_transform_handles`] (`App.tsx@1118751f:9352`).
    ///
    /// `selectedElements.length === 1` and nothing else in the branch, so with a
    /// multi-selection the whole block is skipped: a press that misses a handle is a
    /// marquee, and no element in it is offered its points.
    pub fn selection_offers_transform_handles(&self) -> bool {
        match self.get_selected_elements().as_slice() {
            [single] => self.offers_transform_handles(single),
            _ => false,
        }
    }

    /// The points of a line or arrow that are held, if any — the oracle's
    /// `selectedPointsIndices`. `None` for "none", never an empty set; see
    /// [`Self::selected_points`].
    pub fn selected_points(&self) -> Option<Vec<usize>> {
        self.selected_points
            .as_ref()
            .map(|held| held.indices.clone())
    }

    /// Which element those points belong to, if any — the oracle's
    /// `selectedLinearElement.elementId`, reached through the index list
    /// (`actionDeleteSelected.tsx@1118751f:215`).
    pub fn selected_points_of(&self) -> Option<&str> {
        self.selected_points.as_ref().map(|held| held.id.as_str())
    }

    /// Open a longer path for point editing, if this element is one.
    ///
    /// A line always does; a (simple, non-elbow — this engine has no other kind yet) arrow
    /// only with Ctrl/Cmd held, or a double click would never reach an arrow's label at
    /// all: `takes_double_click_text`/`label_target_at` both hit the very same points a
    /// double click on a 3+-point arrow's own line lands on. Excalidraw's rule
    /// (`App.tsx@1118751f:7218-7226`, `isSimpleArrow`, `typeChecks.ts@1118751f:139-141`).
    ///
    /// Returns whether it did, so the double-click handler knows the gesture was spent.
    pub(crate) fn open_linear_points(&mut self, element: &DrawElement) -> bool {
        let opens = match element.kind {
            crate::scene::DrawElementType::Line => true,
            crate::scene::DrawElementType::Arrow => self.ctrl_held,
            _ => false,
        };
        let has_points = element.points.as_deref().is_some_and(|p| p.len() > 2);
        if !opens || !has_points {
            return false;
        }
        self.set_selection(vec![element.id.clone()]);
        self.editing_linear = Some(element.id.clone());
        self.request_draw();
        true
    }

    /// The point handles currently on offer, if any.
    ///
    /// The same list the painter draws and the pointer tests, so a host — or a test —
    /// can ask what is actually grabbable rather than infer it.
    pub fn linear_points(&self) -> Vec<crate::selection::linear::LinearHandlePoint> {
        match self.get_selected_elements().as_slice() {
            [single] => self.point_handles(single),
            _ => Vec::new(),
        }
    }
    pub fn clear_selection(&mut self) {
        if !self.selected_ids.is_empty() {
            self.set_selection(Vec::new());
        }
    }

    pub fn select(&mut self, ids: Vec<String>) {
        self.set_selection(ids);
    }

    /// Selects `id` as a press on it does — with its group, at the level being edited —
    /// whatever it is, locked included: a right-click reaches every element, so the menu
    /// can unlock one (`openContextMenu` through `selectGroupsForSelectedElements`,
    /// `App.tsx@1118751f:13276-13319`). Selected on its own, a group member took the
    /// menu's Unlock, Delete, Duplicate and Copy without the rest of its group.
    pub fn select_element(&mut self, id: &str) {
        self.select_caught(HashSet::from([id.to_string()]));
    }

    /// Everything that can be picked up, grown to whole groups (`actionSelectAll.ts@1118751f:
    /// 31-53`): not a locked element, nor the label of one, though a locked member comes
    /// in with its group as a click on the group takes it. Taking every locked element
    /// handed a locked background to the Delete, Ctrl+D and Ctrl+G that follow a Select
    /// All — grouped with everything, it was dragged off by the next click. A right-click
    /// and "Unlock all" reach locked elements instead.
    ///
    /// A top-level selection even when everything is inside the group being edited
    /// (`actionSelectAll.ts@1118751f:49` passes `editingGroupId: null`), so Ctrl+G on it groups at
    /// the top rather than nesting a new level inside that group.
    pub fn select_all(&mut self) {
        self.editing_group_id = None;
        let free: Vec<String> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_underlay())
            .filter(|el| !el.locked() && self.container_of(el).is_none_or(|shape| !shape.locked()))
            .map(|el| el.id.clone())
            .collect();
        let ids = crate::edit::expand_within(self.scene.iter_ordered(), free, None);
        self.set_selection(ids);
    }

    fn single_selected(&self) -> Option<DrawElement> {
        if self.selected_ids.len() != 1 {
            return None;
        }
        let id = self.selected_ids.iter().next()?;
        self.scene.get(id).cloned()
    }

    /// Re-resolves the bindings of what the commit in progress touched — see
    /// [`crate::scene::binding::refresh_bindings_in_place`]. On a peer's patch that is the
    /// patch's elements too, still pending when this runs.
    fn apply_bindings(&mut self) {
        let touched = self.scene.pending_ids();
        let linear_labels =
            crate::scene::binding::refresh_bindings_in_place(&mut self.scene, &touched);
        self.rewrap_linear_labels(linear_labels);
    }

    fn settle_tool(&mut self) {
        if !self.tool_locked {
            self.set_tool(DrawTool::Select);
        }
    }

    pub fn set_tool_locked(&mut self, locked: bool) {
        self.tool_locked = locked;
    }

    pub fn get_tool_locked(&self) -> bool {
        self.tool_locked
    }

    /// The group currently stepped into, if any.
    pub fn editing_group_id(&self) -> Option<String> {
        self.editing_group_id.clone()
    }

    /// Steps back out of the group being edited, **one** level: into the group directly
    /// around it, or to the top from the outermost — `actionDeselect.ts@1118751f:36-62`, `:72-111`.
    /// Leaving every level at once made three double clicks down a one-key trip back to
    /// nothing.
    ///
    /// What is held is kept, grown to the level stepped out to, so the next click behaves
    /// normally rather than the selection vanishing under you.
    pub(crate) fn leave_group(&mut self) -> bool {
        let Some(editing) = self.editing_group_id.take() else {
            return false;
        };
        // Everything held is inside `editing` (`set_selection` sees to it), so whatever
        // is around it is around all of them: the first one that has a next id out says.
        self.editing_group_id = self
            .scene
            .iter_ordered()
            .filter(|el| self.selected_ids.contains(&el.id))
            .find_map(|el| crate::edit::parent_group(el, &editing))
            .cloned();
        // The selection is re-derived at the new level, so stepping out leaves you
        // holding the group you stepped out of rather than the pieces you were looking
        // at inside it. Without this the old inner selection survives, and the next
        // click on one of its members reads as "grab what is already selected" and never
        // re-expands — so the group could be entered but never properly left.
        let ids = crate::edit::expand_within(
            self.scene.iter_ordered(),
            self.selected_ids.iter().cloned(),
            self.editing_group_id.as_deref(),
        );
        self.set_selection(ids);
        true
    }

    pub fn snap_guides(&self) -> &[SnapGuide] {
        &self.snap_guides
    }

    pub fn quality_dpr(&self) -> f64 {
        self.dpr.min(2.0)
    }

    pub fn interactive_dpr(&self) -> f64 {
        1.0_f64.max(self.quality_dpr() * 0.5)
    }
}
