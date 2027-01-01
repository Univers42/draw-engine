use std::collections::{HashMap, HashSet};

use crate::camera::{Camera, Point, WorldBounds};
use crate::interaction::DrawTool;
use crate::scene::DrawElementStylePatch;
use crate::selection::HandleKind;

/// What the host needs to open a text editor over an element.
///
/// camelCase like every other struct the host reads (`engine/src/types.ts`). It was the
/// one that was not: the host read `fontSize`, `textAlign` and `containerId` as
/// `undefined`, so the overlay drew in the browser's default font, left-aligned, and
/// never wrapped a label. Pinned by `tests/ci_text_model_compat.rs`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEditRequest {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub font_size: f64,
    pub color: String,
    /// What was typed ([`source_text`](crate::scene::source_text)), not what is drawn.
    pub text: String,
    /// In screen px, the width the canvas wraps the lines at, with `x` its left edge:
    /// a label's [`bound_text_max_width`](crate::text::layout::bound_text_max_width), a
    /// fixed-width text's own. `None` for auto-sizing text, whose glyphs decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// **Resolved**, not the raw field: the overlay has to draw the text where the
    /// canvas will, and an unset element still has an alignment to honour. Sending
    /// `None` and letting the host guess is how the editor and the canvas end up
    /// disagreeing — the same failure the measured `width` above exists to prevent,
    /// where text visibly jumped the moment an edit was committed.
    pub text_align: crate::scene::TextAlign,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_id: Option<String>,
    /// The family the text is drawn in — an Excalidraw id, `0` for the system stack of a
    /// text with none — so the editor types in the face the canvas will draw
    /// (`fontFamily(id)` gives its CSS) and measures in it.
    pub font_family: u8,
    /// Unitless, [`resolved_line_height`](crate::scene::resolved_line_height): the
    /// editor's lines are as far apart as the canvas's.
    pub line_height: f64,
    /// Where the caret goes on open, a UTF-16 code unit offset into `text` — a click on a
    /// text that was already the sole selection, at the click
    /// (`getCaretIndexFromInitialSceneCoords`, `textWysiwyg.tsx@1118751f:491-538`). `None`
    /// selects the whole text instead, as every other entry point opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caret: Option<usize>,
}

/// Something the person should be told, as a code rather than a sentence.
///
/// A code because the wording is the host's half of the problem: it is the half that
/// knows the language, the tone and how much room there is on screen. The motor knows
/// only *what* happened, and every frontend built on it should be free to say it
/// differently — or, in a headless one, not at all.
///
/// Emitted only where silence would read as a bug. A gesture that does nothing because
/// there was nothing to do stays silent; one that does nothing because it could not do
/// what was asked says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Notice {
    /// There is a shape under the bucket, but its outline does not close around the
    /// click, so there is no region to paint. Worth saying: the rule that a region must
    /// be enclosed by *visible* strokes is not discoverable by looking.
    FillRegionNotClosed,
    /// Too much geometry near the click to resolve a region in the time a click may take.
    FillRegionTooComplex,
    /// The region was filled, and a gap between two lines wider than the bucket's own
    /// tolerance was closed to do it. Said because the bucket guessed: the paint is there,
    /// and it may not be where she meant. A fresh design, 2026-12-29.
    FillClosedAGap,
    /// The click is inside a shape with a gap too wide to close for her. Nothing was
    /// painted. A fresh design, 2026-12-29.
    FillRegionOpen,
    /// The click would have recoloured a shape, or paint, that someone else in the room
    /// holds. Nothing was painted. A fresh design, 2026-12-30.
    FillHeld,
    /// Undo took back a press of Next piece, which nothing on the board shows. A fresh
    /// design, 2026-12-30.
    PieceTakenBack,
    /// And redo pressed it again.
    PieceAskedAgain,
    /// A real pen drew for the first time, and the Pressure row, which she had not set,
    /// went from Constant to Variable by itself. Said because the lines now look different.
    /// The oracle does the same and says nothing (`App.tsx@1118751f:8668-8676`).
    PenFollowsPressure,
    /// The eraser went over something it takes no part of — a text, a frame, a picture; a
    /// fill, when it trims — and nothing went. A fresh design, 2026-12-30.
    EraseTakesNoPart,
}

/// What is touching the board: the platform's `PointerEvent.pointerType`. A freehand
/// stroke is smoothed by it, and the first real pen sets the Pressure row
/// (`pointer.rs` › `begin_freedraw`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerKind {
    /// And anything the platform does not name.
    #[default]
    Mouse,
    Pen,
    Touch,
}

impl PointerKind {
    pub fn parse(kind: &str) -> Self {
        match kind {
            "pen" => PointerKind::Pen,
            "touch" => PointerKind::Touch,
            _ => PointerKind::Mouse,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EngineEvents {
    /// Only the elements that changed. Preferred over `scene_json`.
    pub scene_delta: Option<crate::scene::store::SceneDelta>,
    pub camera: Option<Camera>,
    pub tool: Option<DrawTool>,
    pub selection: Option<Vec<String>>,
    pub text_edit: Option<TextEditRequest>,
    /// A double click on a frame's name label: see [`FrameRenameRequest`].
    pub frame_rename: Option<FrameRenameRequest>,
    pub scene_json: Option<String>,
    /// Something to tell the person about, if anything.
    pub notice: Option<Notice>,
}

/// What the host needs to open an input over a frame's name label — Excalidraw's
/// `editingFrame` (`App.tsx@1118751f:2219-2261`, `:2334-2340`). Screen space, like
/// [`TextEditRequest`], but fixed pixels rather than world units: a frame's name is never
/// scaled by zoom (`FRAME_STYLE`, `scene/frame.rs`), so the host needs no transform to
/// place it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameRenameRequest {
    pub id: String,
    /// The name to open the input on: the stored name, or the generic default when there
    /// is none — the oracle's `getFrameLikeTitle` (`frame.ts@1118751f:979-981`), what a
    /// person actually reads on the board.
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub font_size: f64,
    pub color: String,
}

pub(crate) enum Interaction {
    Draft {
        id: String,
        start: Point,
        /// The press before the grid had it: a sticky note placed by a click is centred on
        /// it, then snapped (`App.tsx@1118751f:11820-11836`).
        press: Point,
        /// Shift, as of the last move. A note is squared on release unless it was held
        /// (`:11839-11850`), and the release carries no keys of its own.
        shift: bool,
    },
    /// A text gesture in progress, before it is known to be a click or a drag.
    ///
    /// Separate from `Draft` because the two end differently: a drafted shape that is
    /// too small is thrown away, whereas a text gesture that is too small is a *click*,
    /// which is the commonest way to make text and must not be discarded.
    TextDraft {
        id: String,
        /// Where the draft box starts, snapped like every other gesture
        /// (`begin_pointer_step`) — what a drag grows the column from.
        start: Point,
        /// The unsnapped press, kept alongside `start` only for the click case:
        /// `text_creation_point` floors this raw position itself, as the oracle's
        /// `getTextCreationGridPoint` does (`App.tsx@1118751f:1524-1542`); flooring the
        /// already-rounded `start` a second time would land a click on whatever cell
        /// rounding picked instead.
        press: Point,
    },
    Linear {
        id: String,
        start: Point,
        /// Where the pointer is now. Click or drag is read off the hand, `start` to here —
        /// not off the arrow, whose bound ends are pulled onto outlines.
        pointer: Point,
    },
    Freedraw {
        id: String,
        start: Point,
    },
    Erase {
        /// What this sweep does — mark (`eraser.rs`), cut or trim (`cut.rs`): the mode as
        /// it was at the press, so a sweep ends in the mode it began in.
        mode: crate::engine::EraserMode,
        /// Where the last sample landed, so the next one erases the segment between them
        /// rather than a point. Frames are coalesced, so that segment is most of the
        /// gesture.
        last: Point,
    },
    Pan {
        last_x: f64,
        last_y: f64,
    },
    /// A right-button press that has not yet decided whether it is a right-click.
    ///
    /// Becomes [`Interaction::Pan`] the moment the pointer travels past the threshold, with
    /// its origin at that move — a right-click has to leave the board where it found it.
    /// See [`crate::pan`].
    SecondaryPan,
    Move {
        ids: Vec<String>,
        start: Point,
        origins: HashMap<String, Point>,
        static_bounds: Vec<WorldBounds>,
        /// What was taken hold of, for who is asked which frame it is in.
        hand: super::membership::Hand,
        /// Which frame each thing dragged would be in, were it let go of now
        /// (`membership.rs`). `None` until the pointer moves: a press is no drag.
        landing: Option<super::membership::Landing>,
    },
    Resize {
        id: String,
        handle: HandleKind,
        ratio: Option<f64>,
        /// The element's geometry when the drag began.
        ///
        /// Resizing reads from this, never from the live element. The anchor is the
        /// corner opposite the handle, and deriving it from the *current* geometry works
        /// only while the element stays the right way round: once a drag carries the
        /// pointer past the anchor and the element turns through, "the corner opposite
        /// the handle" names the far side of the new box, so the anchor walks along with
        /// the pointer and the element can never grow past it. Holding the original also
        /// keeps a long drag free of accumulated rounding.
        origin: crate::selection::Geometry,
        /// The ring as it was when the drag began, for a point-based element.
        ///
        /// A shape's geometry is generated from its box, so moving the box is the whole
        /// resize. A line's geometry *is* its points, so the box alone changes nothing
        /// that is drawn — which is why this went unnoticed for as long as point-based
        /// elements had no box to drag. Held for the same reason as `origin`: scaling the
        /// live points every move would compound, and a drag that passes through zero
        /// would collapse the ring and never recover it.
        origin_points: Option<Vec<[f64; 2]>>,
        /// Its joint, the samples past its cut ends and its acts when the drag began
        /// (`scene/rig.rs` › `Places`): scaled — and turned over — from here on every
        /// move, as the points are. Boxed: it is the one long thing a gesture holds.
        origin_places: Box<crate::scene::rig::Places>,
        /// Where in the handle the press landed, from the edge it moves: taken off every
        /// move, so the edge goes as far as the pointer does and never leaps out to the
        /// handle drawn beyond it (`getResizeOffsetXY`,
        /// `packages/element/src/resizeElements.ts@1118751f:497-554`).
        grab: Point,
        /// The element's label and its font when the drag began: a move that does not
        /// keep the proportions lays the label out at that font, whatever an earlier move
        /// with Shift made it (`resizeSingleElement`, `resizeElements.ts@1118751f:805-814`).
        label_font: Option<(String, Option<f64>)>,
        /// A sticky note's width, base height and label ceiling when the drag began: every
        /// move's layout is measured from them (`getStickyNoteResizeIntent`).
        sticky: Option<crate::scene::sticky::StickyOrigin>,
    },
    Rotate {
        id: String,
    },
    /// Resizing a multi-element selection within its frame.
    ///
    /// Carries the frame captured at the start of the gesture rather than recomputing
    /// it per move: recomputing from the elements as they change compounds rounding on
    /// every pointer event, and the group slowly drifts.
    ResizeGroup {
        ids: Vec<String>,
        handle: HandleKind,
        frame: crate::selection::GroupFrame,
        /// As [`Interaction::Resize`]'s, from the frame's corner.
        grab: Point,
    },
    /// Rotating a multi-element selection about its centre.
    RotateGroup {
        ids: Vec<String>,
        frame: crate::selection::GroupFrame,
    },
    /// Dragging one point of a line or arrow.
    ///
    /// Separate from `Resize` because a linear element is edited by its points, not by
    /// its bounding box: scaling a box cannot express "point this end somewhere else",
    /// and for a dead-horizontal or dead-vertical element the box is degenerate, so
    /// every box handle collapses onto the same line.
    LinearPoint {
        id: String,
        handle: crate::selection::LinearHandle,
    },
    /// Dragging an arrow's label along the arrow.
    ///
    /// The label's position along the path is the *only* thing this writes: the arrow keeps
    /// its points, its extent and its bindings, which is what separates a label drag from a
    /// drag of the arrow — the oracle's `handleBoundTextDragging`
    /// (`linearElementEditor.ts@1118751f:1963-2030`) mutates the bound text alone.
    ///
    /// `grab` is the press measured from the label's **centre**, so the label follows the
    /// pointer by the delta from the grab rather than jumping its centre onto the cursor —
    /// `boundTextGrabOffset`, `linearElementEditor.ts@1118751f:1170-1176`.
    LabelDrag {
        id: String,
        grab: Point,
    },
    /// A free-form selection loop in progress.
    ///
    /// The path is world-space and accumulates as the pointer moves; the engine
    /// simplifies it when deciding what it selects, so the raw trail is kept here and
    /// the host never has to thin it.
    Lasso {
        path: Vec<crate::camera::Point>,
        base: std::collections::HashSet<String>,
    },
    /// A laser stroke in progress.
    ///
    /// Carries nothing: the trail itself lives on the engine, because it has to outlive
    /// the gesture. Releasing the pointer ends the stroke but not the fade, and a second
    /// flick can start while the first is still on screen.
    Laser,
    /// `from` is what was under a press that carries nothing off: with Ctrl or Cmd, or
    /// outside the group stepped into but inside the box of what was held there. It is held
    /// until the band has caught something and then let go of
    /// (`App.tsx@1118751f:11317-11325`); released without a band, it was clicked.
    Marquee {
        start: Point,
        current: Point,
        base: HashSet<String>,
        from: Option<String>,
    },
    /// A box drawn over the points of a line being edited, to hold several of them at once.
    ///
    /// Separate from [`Interaction::Marquee`] because it selects **points** rather than
    /// elements, and the two are mutually exclusive: the oracle draws the same rectangle for
    /// both and tells them apart at the call site — `handleBoxSelection` on one side of an
    /// `if`, "regular box-select" on the other (`App.tsx@1118751f:11273-11282`). Folding
    /// them into one variant would put a flag on it that says which, which is the same
    /// question asked in the wrong place.
    ///
    /// Carries no `base`: the element being edited was already the only thing selected
    /// before the drag began, and it stays selected — the band takes points off it, it does
    /// not take elements onto the selection. Nor a `current`: the selection is re-derived
    /// from `start` and the incoming pointer position on every move, and the release has
    /// nothing left to settle — the last move already left the right points held.
    PointBox {
        id: String,
        start: Point,
    },
    /// Dragging a corner-radius handle.
    ///
    /// Holds the radius and the pointer position at the grab, and every move is measured
    /// from those — never from the previous move, so the drag cannot compound.
    CornerRadius {
        id: String,
        /// Which handle, clockwise from the top-left. Each measures inward from its own
        /// corner, though all four drive the one radius.
        corner: usize,
        start_radius: f64,
        grab: Point,
    },
    /// A press while a path is being placed point by point.
    ///
    /// Carries nothing, because the path itself is not part of the gesture: it lives on
    /// the engine and outlives every click that extends it. The variant exists so the
    /// *release* has somewhere to land — without it the press would fall through to the
    /// marquee arm, which would drop the selection and rubber-band across the drawing.
    MultiLinearPress,
}

/// A line or arrow being placed point by point, between the clicks that place them.
///
/// Held on the engine rather than in [`Interaction`] because it is the one gesture that
/// spans several of them: press, release, move, press, release, and only then — perhaps
/// a dozen clicks later — an end.
#[derive(Clone, Debug)]
pub(crate) struct MultiLinear {
    pub id: String,
    /// How many of the element's points have been placed.
    ///
    /// The path also carries at most one *preview* point, which follows the cursor and
    /// sits at exactly this index. So `points.len() == committed` means the cursor is
    /// resting inside the last point's commit zone with nothing pending, and
    /// `points.len() == committed + 1` means a segment is being aimed. Counting rather
    /// than holding the point itself is what makes "throw the preview away" a truncate,
    /// with no chance of dropping a point somebody placed.
    pub committed: usize,
}

/// Which points of which line or arrow are held.
///
/// The oracle keeps this in one place — `appState.selectedLinearElement`, which carries
/// `elementId`, `isEditing` and `selectedPointsIndices` together
/// (`linearElementEditor.ts@1118751f:196-197`) — so the element is reached *through* the
/// index list rather than beside it. That is why the id travels here too: the delete
/// action resolves `linearElementEditor.elementId` to the element it is about to take
/// points off (`actionDeleteSelected.tsx@1118751f:215-221`), and the element a set of
/// points belongs to is not always the open one — a two-point line is edited by its
/// points without a point editor ever being opened, which is what gate four of
/// `handleSelectionOnPointerDown` is for (`App.tsx:9355-9359`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PointSelection {
    pub id: String,
    /// Sorted and without duplicates — [`super::selection::linear::normalize_selected_points`]
    /// keeps it that way, so `indices[0]` is the lowest held index.
    pub indices: Vec<usize>,
}

/// The measurement used when no browser is available — host tests, and a server-side
/// render.
///
/// An estimate, unavoidably, but over **characters** rather than bytes. `str::len()` is
/// the UTF-8 byte length, which made "café" a fifth too wide, "日本語" three times too
/// wide and every emoji four times too wide. In the browser this is replaced by a real
/// `measureText` against the font the painter draws with.
pub(crate) fn default_measure(text: &str, font_size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let width = lines
        .iter()
        .map(|line| line.chars().count() as f64 * font_size * 0.6)
        .fold(0.0_f64, f64::max);
    (
        width.max(4.0),
        (lines.len() as f64 * font_size * crate::TEXT_LINE_HEIGHT).max(font_size),
    )
}

pub fn merge_style_patch(
    base: &DrawElementStylePatch,
    patch: &DrawElementStylePatch,
) -> DrawElementStylePatch {
    DrawElementStylePatch {
        stroke_color: patch
            .stroke_color
            .clone()
            .or_else(|| base.stroke_color.clone()),
        background_color: patch
            .background_color
            .clone()
            .or_else(|| base.background_color.clone()),
        fill_style: patch.fill_style.or(base.fill_style),
        // The next width's number and whether it was picked are the engine's own
        // (`take_next_width`); what is merged is the number.
        stroke_width: patch.stroke_width.or(base.stroke_width),
        stroke_width_key: None,
        stroke_style: patch.stroke_style.or(base.stroke_style),
        roughness: patch.roughness.or(base.roughness),
        opacity: patch.opacity.or(base.opacity),
        variability: patch.variability.or(base.variability),
        roundness: patch.roundness.or(base.roundness),
        // Never carried in `next_style`: the next text's font lives in the engine's own
        // `next_font_size`/`next_font_family`/`next_text_align`/`next_lettering`, which
        // `apply_style` writes directly — see `engine/selection_style.rs`.
        font_family: None,
        font_size: None,
        font_size_key: None,
        text_align: None,
        font_weight: None,
        letter_spacing: None,
        squeeze: None,
        // Never carried either: a figure's kind/sides/ratio edit only ever reaches an
        // already selected figure. The next figure's own params live in the engine's
        // `next_figure`, which `apply_style` writes directly for a kind pick.
        figure_kind: None,
        figure_sides: None,
        figure_ratio: None,
    }
}
