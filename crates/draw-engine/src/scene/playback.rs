//! Playback: when each element of a scene enters, and how far in it is at a moment.
//!
//! **No oracle.** Excalidraw has no animation; this is a design of this project's own, for
//! hand-drawn videos. The model is deliberately one idea: a scene is a frame, and a scene's
//! timeline is its children entering **one after another, in the order they were drawn**
//! (array order, which is creation order and z-order — `docs/reference/zorder.md`). So a
//! board she drew top to bottom plays top to bottom with nothing set, and the settings are
//! the three ways to depart from that: how an element enters, how fast, and whether it
//! waits for the one before it.
//!
//! Pure: no engine, no clock, no canvas. A timeline is a function of the scene, and a
//! reveal is a function of a timeline and a moment, so every rule here is a native test
//! (`tests/ci_playback.rs`). The painter only draws what [`reveal_at`] says.
//!
//! Approximation, stated once: a freehand stroke stores its points and not when each was
//! drawn (`scene/element.rs`), so a stroke is traced at an even speed along its length,
//! not in her original rhythm.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::draw_plan::DrawOrder;
use super::element::{DrawElement, DrawElementType};
use super::hand::{at_a_pens_pace, film_draws_with, DrawsWith, Walk, PEN_GROUP_MS};

/// How an element comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnterKind {
    /// Traced as it was drawn: a stroke along its path, a shape's outline then its fill,
    /// a text letter by letter. What nothing set means.
    Draw,
    /// From nothing to its own opacity.
    Fade,
    /// Fades in while growing to its size.
    Pop,
    /// Rises into its place from below, whole and opaque: a course of stone laid on the
    /// one under it. A group that builds, builds piece by piece.
    Build,
    /// Falls into its place from above and bounces once. A group drops piece by piece.
    Drop,
    /// Comes in from the left.
    Slide,
    /// Grows from its base to its size, a little past it, and settles.
    Grow,
    /// Whole from the first moment and covered: uncovered by a scribble going back and
    /// forth across it, as a scratch card is. A group is uncovered as one.
    Scratch,
    /// There, whole, at its turn: nothing is traced, faded or moved. What a cut-out film
    /// does and nothing else. A group cuts in as one.
    Cut,
    /// A group's parts one at a beat, each simply there at its turn; a text on its own,
    /// its lines. "In pieces" to a person.
    Pieces,
    /// Whole and covered, as a scratched thing is, and uncovered by one hard edge going
    /// across it from a side, or round it ([`WipeFrom`]). "Uncover" to a person.
    Wipe,
    /// There from the scene's first moment; takes no time and delays nothing.
    None,
    /// Whole and covered, and uncovered by a marker scribbling across it
    /// (`render/reveal.rs` › `scribble`). **Never said, and never stored**: it is what
    /// Draw comes to for a picture that is many flat colours and no line — a traced
    /// group — which has nothing to draw it along ([`scene_cues`]).
    #[serde(skip)]
    Scribble,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnterSpeed {
    Slow,
    Normal,
    Fast,
}

/// Where the edge of an Uncover ([`EnterKind::Wipe`]) sets off from: a side of the thing's
/// box, or twelve o'clock, going round it as a clock's hand does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WipeFrom {
    /// What nothing said means.
    #[default]
    Left,
    Right,
    Top,
    Bottom,
    Round,
}

/// An element's entrance. Every field is optional and absent means the default, so an
/// element nobody has animated carries nothing at all — and a board saved before any of
/// this reads exactly as it did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entrance {
    /// `None`: as its scene says everything in it enters ([`SceneTiming::enter`]), which
    /// is Draw when the scene says nothing either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<EnterKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<EnterSpeed>,
    /// Starts with the element before it rather than after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<bool>,
    /// Where an Uncover sets off from. Read by no other entrance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<WipeFrom>,
    /// The order a picture is drawn in along its plan (`scene/draw_plan.rs`). Read only
    /// of a picture that is drawn in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<DrawOrder>,
}

impl Entrance {
    /// How it enters in a scene that says nothing of how its things do.
    pub fn kind(&self) -> EnterKind {
        self.kind_in(EnterKind::Draw)
    }

    /// How it enters in a scene whose things enter as `scene` unless they say otherwise.
    pub fn kind_in(&self, scene: EnterKind) -> EnterKind {
        self.kind.unwrap_or(scene)
    }

    pub fn speed(&self) -> EnterSpeed {
        self.speed.unwrap_or(EnterSpeed::Normal)
    }

    pub fn with(&self) -> bool {
        self.with.unwrap_or(false)
    }

    pub fn from(&self) -> WipeFrom {
        self.from.unwrap_or_default()
    }

    pub fn order(&self) -> DrawOrder {
        self.order.unwrap_or_default()
    }

    /// Whether this says nothing the defaults do not: the entrance that is not stored.
    pub fn is_default(&self) -> bool {
        self.says_nothing_in(EnterKind::Draw)
    }

    /// [`Self::is_default`] in a scene whose things enter as `scene`. There, a thing told
    /// to be **drawn** has said something, and so its word is kept: left out, it would
    /// come in as the scene says. A kind other than Draw is always said.
    pub fn says_nothing_in(&self, scene: EnterKind) -> bool {
        self.kind
            .is_none_or(|kind| kind == EnterKind::Draw && scene == EnterKind::Draw)
            && self.speed() == EnterSpeed::Normal
            && !self.with()
            && self.from() == WipeFrom::default()
            && self.order() == DrawOrder::default()
    }
}

/// How a thing goes once it has stayed its time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeaveKind {
    /// It is simply gone: the only way there is yet.
    #[default]
    Cut,
}

/// An element that does not stay to the end: it is gone `stay` after it has arrived.
/// Absent on everything that stays, which is everything nobody told to leave.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leave {
    #[serde(default)]
    pub kind: LeaveKind,
    /// How long it stays once it has arrived, in milliseconds. `None`: [`DEFAULT_STAY_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay: Option<u32>,
}

impl Leave {
    /// A leave that stays `ms`: what the default already says is not stored.
    pub fn after(ms: u32) -> Self {
        let ms = ms.min(MAX_STAY_MS);
        Self {
            kind: LeaveKind::Cut,
            stay: (f64::from(ms) != DEFAULT_STAY_MS).then_some(ms),
        }
    }

    /// How long it stays, in milliseconds, as it says or as nothing said means.
    pub fn stay_ms(&self) -> f64 {
        self.stay
            .map_or(DEFAULT_STAY_MS, |stay| f64::from(stay.min(MAX_STAY_MS)))
    }
}

/// How a scene gives way to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneTransition {
    /// The camera flies there: the presentation's own flight. What nothing set means.
    Fly,
    /// The next scene is simply there.
    Cut,
    /// Through the board's background.
    Fade,
}

/// A frame's timing as a scene. Optional and undefaulted, like [`Entrance`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneTiming {
    /// How long the finished scene stays before the next, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<SceneTransition>,
    /// Its children are there from its first moment, none drawn in: a flipbook's cel, which
    /// is a picture and not a scene being drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instant: Option<bool>,
    /// The frame this one follows as a cel (`engine/flipbook.rs`): whose content is ghosted
    /// under it while it is drawn on. Not the play order, which is the path's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Its rhythm: how many pictures of the video one **step** lasts ([`step_ms`]). With
    /// one, everything in the scene comes in a step at a time — it begins on a step,
    /// takes a whole number of them, and is the same picture all through each. `None`:
    /// smooth, as a scene always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    /// How everything in it enters that does not say how itself: in place of Draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<EnterKind>,
    /// What is said over the scene: its sentence of the script (`scene/script.rs`). A note
    /// and nothing more — it is not painted and times nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// How long the scene is meant to last, its drawing included, in milliseconds: the
    /// estimate from its sentence's words. Read by the one length rule (`scene/length.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<u32>,
    /// The small part of its voice (`scene/voice.rs`): which take, how long, how loud,
    /// trimmed to where. The sound itself is the frame's `sound`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<super::voice::SceneVoice>,
    /// What the **film** is drawn with (`scene/hand.rs`): one choice, written on every
    /// frame and read off all of them ([`film_draws_with`]). `None`: nothing is seen
    /// drawing, as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen: Option<DrawsWith>,
}

impl SceneTiming {
    pub fn instant(&self) -> bool {
        self.instant.unwrap_or(false)
    }

    /// How many pictures a step lasts, held to [`MAX_SCENE_STEP`]; `None` for a smooth
    /// scene, which a step of no pictures is too.
    pub fn step(&self) -> Option<u32> {
        self.step
            .filter(|pictures| *pictures > 0)
            .map(|pictures| pictures.min(MAX_SCENE_STEP))
    }

    /// How its things enter when they do not say.
    pub fn enter(&self) -> EnterKind {
        self.enter.unwrap_or(EnterKind::Draw)
    }

    pub fn is_default(&self) -> bool {
        !self.instant()
            && self.after.is_none()
            && self.note.is_none()
            && self.target.is_none()
            && self.voice.is_none()
            && self.pen.is_none()
            && self.timing_is_default()
            && self.step().is_none()
            && self.enter() == EnterKind::Draw
    }

    fn timing_is_default(&self) -> bool {
        self.hold
            .is_none_or(|hold| f64::from(hold) == DEFAULT_HOLD_MS)
            && self.transition.is_none_or(|t| t == SceneTransition::Fly)
    }
}

// The pace. **Measured, not chosen**: the timings of the series this is modelled on, read
// off one of its episodes at five frames a second (`docs/reference/playback.md` › "The
// pace"). A drawing there is on the page in a fifth to a half of a second, a keyword is
// written in under half of one, and a tableau is built in a second or two and then held.
// The first numbers here were a guess at "drawn by hand" — a stroke at 700 units a second,
// a shape in 0.7 s, a letter every 45 ms — and a scene spent five sixths of its time being
// built. That is the wrong way round.

/// The pause between one element arriving and the next beginning.
pub const CUE_GAP_MS: f64 = 90.0;
/// A shape's outline and fill, traced.
pub const SHAPE_DRAW_MS: f64 = 450.0;
/// A stroke, a line or an arrow: this long for each world unit of its length…
pub const DRAW_MS_PER_UNIT: f64 = 0.6;
/// …and never quicker than this, so a dot is still seen being made…
pub const MIN_DRAW_MS: f64 = 150.0;
/// …nor slower than this, so a long scribble does not hold the scene up.
pub const MAX_DRAW_MS: f64 = 1200.0;
/// A text, for each character.
pub const TEXT_MS_PER_CHAR: f64 = 30.0;
/// A group, the whole of it: a figure of twenty strokes is one drawing, not twenty.
pub const GROUP_DRAW_MS: f64 = 450.0;
pub const FADE_MS: f64 = 350.0;
pub const POP_MS: f64 = 280.0;
// The four entrances that move a thing into its place (`render/reveal.rs` › `arrival`).
// No episode to measure these off — the series draws everything — so they are set beside
// a shape's 450 ms: long enough to see the thing travel, short enough not to hold a scene.
pub const BUILD_MS: f64 = 420.0;
/// Longer than the others: the fall and then the bounce.
pub const DROP_MS: f64 = 520.0;
pub const SLIDE_MS: f64 = 420.0;
pub const GROW_MS: f64 = 420.0;
/// A thing scratched out from under its cover (`render/reveal.rs` › `scratch_marks`):
/// nine passes of the scribble, long enough to see it go back and forth.
pub const SCRATCH_MS: f64 = 700.0;
/// A group that builds or drops, the whole of it: its pieces one after another, and a
/// wall of many courses still up in about a second.
pub const GROUP_BUILD_MS: f64 = 1100.0;
/// A picture scribbled in (`render/reveal.rs` › `scribble`): a dozen rows of the marker
/// and more, long enough to see it go back and forth and short enough not to hold a scene.
pub const SCRIBBLE_MS: f64 = 900.0;
/// A picture drawn along its plan is never quicker than this…
pub const MIN_PICTURE_MS: f64 = 600.0;
/// …nor slower than this: a whole drawing, where [`MAX_DRAW_MS`] is one stroke.
pub const MAX_PICTURE_MS: f64 = 2400.0;
/// How many beats an Uncover takes ([`EnterKind::Wipe`]): four, so that in a stepped
/// scene it comes in four chunks, and going round, in the four quarters of its box.
pub const WIPE_BEATS: f64 = 4.0;
/// An Uncover in a smooth scene: [`WIPE_BEATS`] of the gap between two entrances.
pub const WIPE_MS: f64 = WIPE_BEATS * CUE_GAP_MS;
pub const SLOW_FACTOR: f64 = 1.8;
pub const FAST_FACTOR: f64 = 0.5;
/// How long a finished scene stays, when its frame says nothing.
pub const DEFAULT_HOLD_MS: f64 = 1200.0;
/// The longest a scene can be told to stay: ten minutes.
pub const MAX_HOLD_MS: u32 = 600_000;
/// How long a thing told to leave stays once it has arrived, when it does not say.
pub const DEFAULT_STAY_MS: f64 = 1200.0;
/// The longest a thing can be told to stay before it leaves: ten minutes.
pub const MAX_STAY_MS: u32 = 600_000;

// The rhythm. **A fresh design, 2026-12-29** — beyond the pace above, which was read off
// a series that draws everything in: a cut-out film draws nothing and moves on a beat, a
// thing there whole at each. A step is a count of **pictures of the video**, not of
// milliseconds, because that is the only length that is the same in every picture of an
// export: a step of 80 ms in a video of 30 pictures a second is two pictures and three by
// turns (`docs/reference/playback.md` › "The rhythm").

/// How many pictures of the video are shown a second, when nothing says: what a scene's
/// step is counted in. **It is the export's own rate** (`apps/web/src/lib/export/
/// boardExport.ts` › `EXPORT_FPS.webm`), so a step is a whole number of an exported
/// video's pictures; a test on the web's side holds the two together.
pub const PICTURES_A_SECOND: f64 = 30.0;
/// The most pictures one step lasts: at 25 a second, about half a second.
pub const MAX_SCENE_STEP: u32 = 12;

/// How many pictures a second the scene `frame` is shown at: what its step is counted in.
///
/// One place, on purpose. Today it is [`PICTURES_A_SECOND`] for every scene. A rate a
/// board can choose (`scene.rate`: 24, 25, 30 or 60) is read **here** when it exists, and
/// nowhere else has to change: 25 then makes a step of two pictures the 80 ms a cut-out
/// film moves on.
pub fn scene_rate(_frame: &DrawElement) -> f64 {
    PICTURES_A_SECOND
}

/// How long a step of `pictures` lasts at `rate` pictures a second, in milliseconds.
pub fn step_ms(pictures: u32, rate: f64) -> f64 {
    f64::from(pictures) * 1000.0 / rate
}

/// How long one step of the scene `frame` lasts, in milliseconds: `None` for a smooth one.
pub fn scene_step_ms(frame: &DrawElement) -> Option<f64> {
    let pictures = frame.scene.as_ref().and_then(SceneTiming::step)?;
    Some(step_ms(pictures, scene_rate(frame)))
}

/// How near the end of a step a moment has to be to count as the next one's, as a share
/// of a step: a picture's time is its number over the rate, in floating point, and the
/// picture a step begins on must not fall a hair before it.
const STEP_SLACK: f64 = 1e-6;

/// The moment a stepped scene shows at `t`: the start of the step `t` is in. All through
/// a step the picture is the one of its first moment. `t` itself for a smooth scene.
pub fn on_step(t: f64, step: Option<f64>) -> f64 {
    match step {
        Some(step) if step > 0.0 && t.is_finite() => (t / step + STEP_SLACK).floor() * step,
        _ => t,
    }
}

/// `at`, put exactly on the step it is a hair off: a whole number of steps, written the
/// one way [`on_step`] writes it, so the two compare as equal and not by their last bit.
/// A moment between two steps — a member of a group part-way through its drawing — is
/// left where it is, and so is every moment of a smooth scene.
fn settled(at: f64, step: Option<f64>) -> f64 {
    let Some(step) = step.filter(|step| *step > 0.0) else {
        return at;
    };
    let steps = (at / step).round();
    if (at / step - steps).abs() < STEP_SLACK {
        steps * step
    } else {
        at
    }
}

/// One element's place on a scene's timeline, in milliseconds from the scene's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub id: String,
    /// Its turn: before it, nothing of it is there.
    pub start: f64,
    /// When it has arrived. The same as `start` for what is simply there at its turn.
    pub end: f64,
    pub kind: EnterKind,
    /// How much of its entrance is behind it **at its turn**, in milliseconds: at `start`
    /// it is `lead` of the way through `lead + end - start`. Nothing in a smooth scene,
    /// where an entrance begins from nothing. In a stepped one it is the step's worth
    /// that is there on the first step, so that no step shows nothing new; and for a text
    /// in pieces, its first line.
    pub lead: f64,
    /// Where it is uncovered from, when it is uncovered.
    pub from: WipeFrom,
    /// When it is gone again, for a thing told to leave ([`Leave`]): `None` for
    /// everything that stays.
    pub gone: Option<f64>,
    /// Whether a pen is seen drawing it: its outline is then gone along in the order a pen
    /// would (`render/reveal.rs` › `pen_outline`).
    pub by_pen: bool,
}

/// How far in an element is at a moment: 0 not begun — or gone again — and 1 arrived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reveal {
    pub progress: f64,
    pub kind: EnterKind,
    /// The side an Uncover comes from. The default for every other kind.
    pub from: WipeFrom,
    /// Whether a pen is seen drawing it ([`Cue::by_pen`]).
    pub by_pen: bool,
}

impl Reveal {
    /// Not there: what has not begun, and what has left.
    pub const BLANK: Self = Self {
        progress: 0.0,
        kind: EnterKind::None,
        from: WipeFrom::Left,
        by_pen: false,
    };
}

fn path_length(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum()
}

/// How long `element` takes to be traced at normal speed.
fn draw_ms(element: &DrawElement) -> f64 {
    match element.kind {
        DrawElementType::Freedraw | DrawElementType::Line | DrawElementType::Arrow => {
            match element.points.as_deref() {
                Some(points) if points.len() >= 2 => {
                    (path_length(points) * DRAW_MS_PER_UNIT).clamp(MIN_DRAW_MS, MAX_DRAW_MS)
                }
                _ => SHAPE_DRAW_MS,
            }
        }
        DrawElementType::Text => {
            let characters = element
                .text
                .as_deref()
                .map_or(0, |text| text.chars().count());
            #[allow(clippy::cast_precision_loss)]
            let ms = characters as f64 * TEXT_MS_PER_CHAR;
            ms.clamp(MIN_DRAW_MS, MAX_DRAW_MS)
        }
        // A picture is drawn along its plan, for as long as the pen's way through it is —
        // as a stroke is, by its length — and scribbled in when it has none.
        DrawElementType::Image => {
            match element.draw_plan.as_deref().filter(|plan| !plan.scribble) {
                Some(plan) => {
                    // A width of the picture, in units of the board: what a way through the
                    // plan is measured in.
                    let width = (element.width * element.height).abs().sqrt() * plan.aspect.sqrt();
                    (plan.way() * width * DRAW_MS_PER_UNIT).clamp(MIN_PICTURE_MS, MAX_PICTURE_MS)
                }
                None => SCRIBBLE_MS,
            }
        }
        // Nothing to trace: a page, a note and a frame come in as a fade does.
        DrawElementType::Embed | DrawElementType::StickyNote | DrawElementType::Frame => FADE_MS,
        _ => SHAPE_DRAW_MS,
    }
}

/// What a duration at normal speed is multiplied by at `speed`. An entrance's, and a
/// motion's period (`scene/motion.rs`): one meaning for Slow and Fast everywhere.
pub fn speed_factor(speed: EnterSpeed) -> f64 {
    match speed {
        EnterSpeed::Slow => SLOW_FACTOR,
        EnterSpeed::Normal => 1.0,
        EnterSpeed::Fast => FAST_FACTOR,
    }
}

/// How long `element` takes to come in as `kind`, at `entrance`'s speed. Nothing for what
/// is simply there: at once, cut in, or in pieces. `gap` is the scene's pause between two
/// entrances — a step, in a stepped scene — which is what an Uncover is counted in.
/// With `by_pen`, at the pace a hand can be seen to keep (`scene/hand.rs`).
fn entrance_ms(
    element: &DrawElement,
    kind: EnterKind,
    entrance: &Entrance,
    gap: f64,
    by_pen: bool,
) -> f64 {
    let base = match kind {
        EnterKind::None | EnterKind::Cut | EnterKind::Pieces => return 0.0,
        EnterKind::Fade => FADE_MS,
        EnterKind::Pop => POP_MS,
        EnterKind::Build => BUILD_MS,
        EnterKind::Drop => DROP_MS,
        EnterKind::Slide => SLIDE_MS,
        EnterKind::Grow => GROW_MS,
        EnterKind::Scratch => SCRATCH_MS,
        EnterKind::Scribble => SCRIBBLE_MS,
        EnterKind::Wipe => WIPE_BEATS * gap,
        EnterKind::Draw => draw_ms(element),
    };
    let base = if by_pen {
        at_a_pens_pace(element, kind, base)
    } else {
        base
    };
    base * speed_factor(entrance.speed())
}

/// How long there is between one piece and the next of a thing that comes in pieces: the
/// gap between two entrances at this speed, and in a stepped scene a whole number of
/// steps — one, and two when it is slow.
fn piece_beat(entrance: &Entrance, step: Option<f64>) -> f64 {
    let factor = speed_factor(entrance.speed());
    match step {
        Some(step) => step * factor.round().max(1.0),
        None => CUE_GAP_MS * factor,
    }
}

/// The pieces of a group that comes in pieces: each member by itself, and **a group
/// inside the group as one piece**. `unit` is a run of siblings that share their
/// outermost group; a piece is a run of them that share the group one in from it.
fn pieces<'a, 'b>(unit: &'b [&'a DrawElement]) -> Vec<&'b [&'a DrawElement]> {
    fn inner(element: &DrawElement) -> Option<&str> {
        let groups = &element.group_ids;
        groups.len().checked_sub(2).map(|at| groups[at].as_str())
    }
    let mut pieces = Vec::new();
    let mut at = 0;
    while at < unit.len() {
        let group = inner(unit[at]);
        let mut end = at + 1;
        if group.is_some() {
            while end < unit.len() && inner(unit[end]) == group {
                end += 1;
            }
        }
        pieces.push(&unit[at..end]);
        at = end;
    }
    pieces
}

/// How many lines a text has to come in by: what a text on its own is in pieces of.
fn lines_of(element: &DrawElement) -> usize {
    if element.kind != DrawElementType::Text {
        return 1;
    }
    element
        .text
        .as_deref()
        .map_or(1, |text| text.split('\n').count())
}

/// Whether `element` is a flat colour with no line round it: a closed line, filled, its
/// stroke clear. What a traced region is (`engine/vectorize.rs` › `trace_line`).
fn is_flat_colour(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Line
        && crate::scene::is_transparent(&element.stroke_color)
        && !crate::scene::is_transparent(&element.background_color)
        && element
            .points
            .as_deref()
            .is_some_and(|points| points.len() >= 4 && points.first() == points.last())
}

/// Whether `unit` — one entrance's worth of a scene — is a **picture made of flat
/// colours**: a group every member of which is one ([`is_flat_colour`]). The traced
/// shapes of an image are that, and there is no line in them to draw: laid down colour by
/// colour in the order they are stacked, the picture comes in as a pile of patches.
fn is_flat_picture(unit: &[&DrawElement]) -> bool {
    unit.len() >= 2 && unit.iter().all(|element| is_flat_colour(element))
}

/// Whether `label` has anything to write.
fn has_words(label: &DrawElement) -> bool {
    label
        .text
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty())
}

/// Where the unit that begins at `own[at]` ends: one element, or the run of siblings after
/// it that share its outermost group. `own` is a scene's children in array order, without
/// their labels. An entrance is one unit ([`scene_cues`]), and so is a body that moves as
/// one (`scene/motion.rs` › `group_motion`): the two must cut a scene the same way.
pub(crate) fn unit_end(own: &[&DrawElement], at: usize) -> usize {
    let group = own[at].group_ids.last();
    let mut end = at + 1;
    if group.is_some() {
        while end < own.len() && own[end].group_ids.last() == group {
            end += 1;
        }
    }
    end
}

/// One entrance on the scene's clock: whose turn it is when, and how a stretch of what
/// it takes falls from there. What [`scene_cues`] lays every cue of a unit by.
struct Turn {
    /// The moment it is this entrance's turn.
    at: f64,
    /// What a millisecond of the entrance comes to on the scene's clock.
    scale: f64,
    /// When the entrance begins, on the scene's clock: `at`, and in a stepped scene one
    /// step before it — a step's worth of it is there at its turn.
    from: f64,
    /// When the whole of it has arrived.
    done: f64,
    /// The scene's step, in a stepped one.
    step: Option<f64>,
    kind: EnterKind,
    side: WipeFrom,
    /// Whether a pen is seen drawing it.
    by_pen: bool,
}

impl Turn {
    /// The entrance takes `whole` milliseconds and begins at `at` — in a smooth scene. In
    /// one of `step`, it takes the whole number of steps nearest that, never fewer than
    /// one, and the first step's worth is there at its turn: no step shows nothing new,
    /// and an entrance of one step is a thing cut in.
    fn of(at: f64, whole: f64, step: Option<f64>, kind: EnterKind, side: WipeFrom) -> Self {
        let (scale, from, done) = match step {
            Some(step) if whole > 0.0 => {
                let steps = (whole / step).round().max(1.0);
                (steps * step / whole, at - step, at + (steps - 1.0) * step)
            }
            _ => (1.0, at, at + whole),
        };
        Self {
            at,
            scale,
            from,
            done: settled(done, step),
            step,
            kind,
            side,
            by_pen: false,
        }
    }

    /// The same, seen drawn by a pen when `by_pen`.
    fn by_pen(self, by_pen: bool) -> Self {
        Self { by_pen, ..self }
    }

    /// Where the clock an entrance's stretches are laid on begins ([`Self::cue`]).
    ///
    /// **A smooth scene is laid on the scene's own clock**, one stretch added to the end
    /// of the one before, as it was before a scene could have a rhythm: the same sums in
    /// the same order, so a board made before then plays what it played to the last bit
    /// of a double (`e2e/stories/worldTour.spec.ts` holds a whole story to that). Laid
    /// from nought and moved to its turn afterwards — the same moments on paper — it came
    /// out a few million-millionths of a millisecond off. A stepped scene is laid from
    /// nought, in the entrance's own milliseconds, and scaled onto its steps.
    fn zero(&self) -> f64 {
        if self.step.is_some() {
            0.0
        } else {
            self.at
        }
    }

    /// When the whole of it has arrived, its last stretch having ended at `clock`: in a
    /// smooth scene that moment itself, and in a stepped one the step it is whole on.
    fn ended(&self, clock: f64) -> f64 {
        if self.step.is_some() {
            self.done
        } else {
            clock
        }
    }

    /// The cue of `element`, which takes the stretch from `begins` to `ends` on the
    /// entrance's clock ([`Self::zero`]): the scene's own in a smooth scene, and the
    /// entrance's own milliseconds in a stepped one.
    fn cue(&self, element: &DrawElement, begins: f64, ends: f64) -> Cue {
        if self.step.is_none() {
            return Cue {
                id: element.id.clone(),
                start: begins,
                end: ends,
                kind: self.kind,
                lead: 0.0,
                from: self.side,
                gone: None,
                by_pen: self.by_pen,
            };
        }
        let (begins, ends) = (
            self.from + begins * self.scale,
            self.from + ends * self.scale,
        );
        let (begins, ends) = (settled(begins, self.step), settled(ends, self.step));
        Cue {
            id: element.id.clone(),
            start: begins.max(self.at),
            end: ends.max(self.at),
            kind: self.kind,
            lead: (self.at - begins).max(0.0),
            from: self.side,
            gone: None,
            by_pen: self.by_pen,
        }
    }

    /// The cue of `element`, simply there at `at`.
    fn there(&self, element: &DrawElement, at: f64) -> Cue {
        Cue {
            id: element.id.clone(),
            start: at,
            end: at,
            kind: self.kind,
            lead: 0.0,
            from: self.side,
            gone: None,
            by_pen: self.by_pen,
        }
    }
}

/// The timeline of the scene `frame_id`: a cue for each live child, in the order
/// `ordered` yields them, and one for each child's label, riding its shape's.
///
/// `ordered` is the scene in array order. A frame's children are the elements whose
/// `frame_id` names it; the frame itself, and what is in no frame or another, have no cue.
///
/// The frame says two things of all of it (`SceneTiming`): how everything in it enters
/// that does not say how itself, and its rhythm — smooth, or in steps of so many pictures
/// at the rate it is shown at ([`scene_rate`]).
///
/// And the film one ([`film_draws_with`]): with a pen seen drawing it, what is drawn waits
/// for the pen to get there and goes at its pace (`scene/hand.rs`).
pub fn scene_cues<'a>(ordered: impl Iterator<Item = &'a DrawElement>, frame_id: &str) -> Vec<Cue> {
    scene_cues_at(ordered, frame_id, None)
}

/// [`scene_cues`], with the scene shown at `rate` pictures a second when that is said and
/// at its own ([`scene_rate`]) when it is not: what one step of a stepped scene lasts.
pub fn scene_cues_at<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    frame_id: &str,
    rate: Option<f64>,
) -> Vec<Cue> {
    let mut frame: Option<&DrawElement> = None;
    let mut frames: Vec<&DrawElement> = Vec::new();
    let children: Vec<&DrawElement> = ordered
        .filter(|element| {
            if element.id == frame_id {
                frame = Some(*element);
            }
            if crate::scene::is_frame(element) {
                frames.push(*element);
            }
            !element.is_deleted && element.frame_id.as_deref() == Some(frame_id)
        })
        .collect();
    let timing = frame.and_then(|frame| frame.scene.as_ref());
    // A cel: everything it holds is there at once, whatever each would do in a scene.
    if timing.is_some_and(SceneTiming::instant) {
        return children
            .into_iter()
            .map(|element| Cue {
                id: element.id.clone(),
                start: 0.0,
                end: 0.0,
                kind: EnterKind::None,
                lead: 0.0,
                from: WipeFrom::default(),
                gone: None,
                by_pen: false,
            })
            .collect();
    }
    // Where the hand that draws it is, when one does: what is drawn waits for it.
    let mut walk = film_draws_with(frames.into_iter())
        .and(frame)
        .map(Walk::over);
    let by_pen = walk.is_some();
    // How its things enter when they do not say, and its rhythm.
    let scene_kind = timing.map_or(EnterKind::Draw, SceneTiming::enter);
    let step = frame.and_then(|frame| {
        let pictures = frame.scene.as_ref().and_then(SceneTiming::step)?;
        Some(step_ms(pictures, rate.unwrap_or_else(|| scene_rate(frame))))
    });
    // The pause between one entrance and the next: in a stepped scene, one step.
    let gap = step.unwrap_or(CUE_GAP_MS);
    // A turn is on a step: the first at or after the moment it would have had.
    let on_beat = |at: f64| step.map_or(at, |step| (at / step - STEP_SLACK).ceil() * step);

    let default = Entrance::default();
    let mut cues: Vec<Cue> = Vec::with_capacity(children.len());
    // When the next entrance that waits its turn begins, and when the last one that did began.
    let mut next_start = 0.0_f64;
    let mut previous_start = 0.0_f64;
    // When the pen was done with the last thing it drew.
    let mut pen_free = 0.0_f64;
    let label_of = |element: &DrawElement| {
        children
            .iter()
            .copied()
            .find(|label| label.container_id.as_deref() == Some(element.id.as_str()))
    };
    // An entrance is one element, or one **group**: a run of children that share their
    // outermost group. A drawing is many strokes and arrives as one thing — the first
    // member says how (its kind, its speed, whether it waits), and the rest follow it.
    let own: Vec<&DrawElement> = children
        .iter()
        .copied()
        .filter(|element| element.container_id.is_none())
        .collect();
    let mut at = 0;
    while at < own.len() {
        let end_of_unit = unit_end(&own, at);
        let unit = &own[at..end_of_unit];
        at = end_of_unit;

        let entrance = unit[0].enter.as_ref().unwrap_or(&default);
        let kind = entrance.kind_in(scene_kind);
        // A group of flat colours with no line is a picture, with nothing to draw it
        // along: drawn, it is scribbled in as one.
        let kind = if kind == EnterKind::Draw && is_flat_picture(unit) {
            EnterKind::Scribble
        } else {
            kind
        };
        let side = entrance.from();
        // Every member with its label behind it: a label is written once its shape is
        // drawn, as a text on its own is — a speech bubble, then what is said in it.
        let members = unit
            .iter()
            .flat_map(|element| std::iter::once(*element).chain(label_of(element)));
        let first = cues.len();
        if kind == EnterKind::None {
            let there = Turn::of(0.0, 0.0, None, kind, side);
            cues.extend(members.map(|element| there.there(element, 0.0)));
            leaving(&mut cues[first..], unit, &label_of, 0.0, step);
            continue;
        }
        // The hand's own first: how long it takes to be at the first thing of these it
        // draws. It comes in from outside once a scene, and goes across after that.
        let waits = walk.as_ref().map_or(0.0, |walk| {
            let takes = unit
                .iter()
                .map(|element| walk.takes(element, kind))
                .find(|takes| *takes > 0.0)
                .unwrap_or(0.0);
            if walk.begun() {
                pen_free + takes
            } else {
                takes
            }
        });
        let start = on_beat(if entrance.with() {
            if walk.as_ref().is_some_and(|walk| !walk.begun()) {
                previous_start.max(waits)
            } else {
                previous_start
            }
        } else {
            next_start.max(waits)
        });
        let done = match kind {
            EnterKind::Draw => {
                // One after another, end to end. A label with nothing to write takes no
                // time. And with a pen on, the time it takes to get from one to the next
                // before each: less what was left of the one before once its line was drawn.
                let mut idle = 0.0_f64;
                let mut first_of_all = true;
                let timed: Vec<(&DrawElement, f64, f64)> = members
                    .map(|element| {
                        let silent = element.container_id.is_some() && !has_words(element);
                        let ms = if silent {
                            0.0
                        } else {
                            entrance_ms(element, kind, entrance, gap, by_pen)
                        };
                        let mut wait = 0.0;
                        if let Some(walk) = walk.as_mut().filter(|_| !silent) {
                            if super::hand::holds_for(element, kind).is_some() {
                                if !first_of_all {
                                    wait = (walk.takes(element, kind) - idle).max(0.0);
                                }
                                first_of_all = false;
                                idle = ms * (1.0 - super::hand::drawn_by(element, kind));
                                walk.drew(element, kind);
                            } else {
                                idle += ms;
                            }
                        }
                        (element, wait, ms)
                    })
                    .collect();
                let total: f64 = timed.iter().map(|(_, wait, ms)| wait + ms).sum();
                // A group has one short entrance for the whole of it, and is never slower
                // than its members one after another would be.
                let whole = if unit.len() > 1 {
                    let whole = if by_pen { PEN_GROUP_MS } else { GROUP_DRAW_MS };
                    total.min(whole * speed_factor(entrance.speed()))
                } else {
                    total
                };
                let share = if total > 0.0 { whole / total } else { 0.0 };
                let turn = Turn::of(start, whole, step, kind, side).by_pen(by_pen);
                let mut clock = turn.zero();
                for (element, wait, ms) in timed {
                    let begins = clock + wait * share;
                    let end = begins + ms * share;
                    cues.push(turn.cue(element, begins, end));
                    clock = end;
                }
                let done = turn.ended(clock);
                if !first_of_all {
                    pen_free = done - idle * share;
                }
                done
            }
            EnterKind::Build | EnterKind::Drop => {
                // Piece by piece, in the author's order — the bottom course first — each with
                // an equal share: a piece moves into place, it is not traced, so its length
                // says nothing about how long it takes. A group has one entrance for the
                // whole of it and is never slower than its pieces one after another would be.
                let each = entrance_ms(unit[0], kind, entrance, gap, false);
                #[allow(clippy::cast_precision_loss)]
                let count = unit.len() as f64;
                let whole = if unit.len() > 1 {
                    (each * count).min(GROUP_BUILD_MS * speed_factor(entrance.speed()))
                } else {
                    each
                };
                let share = whole / count;
                let turn = Turn::of(start, whole, step, kind, side);
                let mut clock = turn.zero();
                for element in unit {
                    let end = clock + share;
                    // A label rides the piece it is written on.
                    cues.extend(
                        std::iter::once(*element)
                            .chain(label_of(element))
                            .map(|element| turn.cue(element, clock, end)),
                    );
                    clock = end;
                }
                turn.ended(clock)
            }
            EnterKind::Pieces => {
                // One piece a beat, each simply there at its turn: nothing is traced and
                // nothing travels. A group inside the group is one piece, and a label is
                // on its piece. The first is there at the entrance's own turn.
                let beat = piece_beat(entrance, step);
                let turn = Turn::of(start, 0.0, step, kind, side);
                let lines = if unit.len() == 1 {
                    lines_of(unit[0])
                } else {
                    1
                };
                if lines > 1 {
                    // A text on its own comes in line by line: its first is there at its
                    // turn, which is one beat of the lot behind it, and each beat one more.
                    #[allow(clippy::cast_precision_loss)]
                    let last = settled(start + (lines - 1) as f64 * beat, step);
                    cues.push(Cue {
                        end: last,
                        lead: beat,
                        ..turn.there(unit[0], start)
                    });
                    last
                } else {
                    let mut clock = start;
                    let mut last = start;
                    for piece in pieces(unit) {
                        cues.extend(
                            piece
                                .iter()
                                .flat_map(|element| {
                                    std::iter::once(*element).chain(label_of(element))
                                })
                                .map(|element| turn.there(element, clock)),
                        );
                        last = clock;
                        clock = settled(clock + beat, step);
                    }
                    last
                }
            }
            EnterKind::Cut
            | EnterKind::Fade
            | EnterKind::Pop
            | EnterKind::Slide
            | EnterKind::Grow
            | EnterKind::Scratch
            | EnterKind::Scribble
            | EnterKind::Wipe
            | EnterKind::None => {
                // Cut in, faded, popped, slid, grown, scratched out or uncovered: all of
                // it over the same moment, labels with their shapes. A thing cut in takes
                // none: it is there at its turn.
                let whole = entrance_ms(unit[0], kind, entrance, gap, by_pen);
                let turn = Turn::of(start, whole, step, kind, side).by_pen(by_pen);
                let (begins, ends) = (turn.zero(), turn.zero() + whole);
                cues.extend(members.map(|element| turn.cue(element, begins, ends)));
                let done = turn.ended(ends);
                if let Some(walk) = walk.as_mut() {
                    if super::hand::holds_for(unit[0], kind).is_some() {
                        walk.drew(unit[0], kind);
                        pen_free = done;
                    }
                }
                done
            }
        };
        leaving(&mut cues[first..], unit, &label_of, done, step);
        previous_start = start;
        next_start = next_start.max(done + gap);
    }
    cues
}

/// Says when each thing of a unit that was told to leave is gone: `stay` after **the
/// whole unit** has arrived, so a drawing of many strokes leaves as it came, as one. In a
/// stepped scene it stays the whole number of steps nearest that, and never fewer than
/// one. A label is on its shape, and goes when its shape does.
///
/// `cues` are the unit's own, labels among them; `unit` its members without their labels.
fn leaving<'a>(
    cues: &mut [Cue],
    unit: &[&'a DrawElement],
    label_of: &impl Fn(&DrawElement) -> Option<&'a DrawElement>,
    arrived: f64,
    step: Option<f64>,
) {
    for element in unit {
        let Some(leave) = element.leave.as_ref() else {
            continue;
        };
        let stay = match step {
            Some(step) => (leave.stay_ms() / step).round().max(1.0) * step,
            None => leave.stay_ms(),
        };
        let gone = Some(settled(arrived + stay, step));
        let label = label_of(element).map(|label| label.id.as_str());
        for cue in cues.iter_mut() {
            if cue.id == element.id || Some(cue.id.as_str()) == label {
                cue.gone = gone;
            }
        }
    }
}

/// The scenes in the order they are played: by the step the path gave each, then, for the
/// frames nobody placed, in the order they were made. The host's `slidesFromScene`
/// (`apps/web/src/lib/draw-chrome/presentation.ts`), which orders the slides; here for
/// the one thing the engine has to know of it — which scenes come after the one on screen.
pub fn scene_order<'a>(ordered: impl Iterator<Item = &'a DrawElement>) -> Vec<&'a str> {
    let mut frames: Vec<&DrawElement> = ordered
        .filter(|element| !element.is_deleted && crate::scene::is_frame(element))
        .collect();
    // Stable, so frames with no step keep the order they were made in.
    frames.sort_by_key(|frame| frame.path_step.map_or(u64::MAX, u64::from));
    frames.into_iter().map(|frame| frame.id.as_str()).collect()
}

/// When the last element has arrived: how long the scene takes to draw.
pub fn cues_end(cues: &[Cue]) -> f64 {
    cues.iter().map(|cue| cue.end).fold(0.0, f64::max)
}

/// How long the finished scene stays, as `frame` says or as nothing said means.
pub fn resolved_hold_ms(frame: &DrawElement) -> f64 {
    frame
        .scene
        .as_ref()
        .and_then(|scene| scene.hold)
        .map_or(DEFAULT_HOLD_MS, |hold| f64::from(hold.min(MAX_HOLD_MS)))
}

pub fn resolved_transition(frame: &DrawElement) -> SceneTransition {
    frame
        .scene
        .as_ref()
        .and_then(|scene| scene.transition)
        .unwrap_or(SceneTransition::Fly)
}

/// What is not all there at `t`, by id: 0 for what has not begun and for what has left, a
/// fraction for what is under way. What has arrived and stays is **not** in the map — it
/// is painted as it always is, so the scene at its end is the scene, byte for byte.
///
/// `t` is a moment of the scene's own clock. A stepped scene is asked about the start of
/// the step that moment is in ([`on_step`]), which is what keeps its picture the same all
/// through a step.
pub fn reveal_at(cues: &[Cue], t: f64) -> HashMap<String, Reveal> {
    cues.iter()
        .filter_map(|cue| {
            if cue.gone.is_some_and(|gone| t >= gone) {
                return Some((cue.id.clone(), Reveal::BLANK));
            }
            if t >= cue.end {
                return None;
            }
            let progress = if t < cue.start {
                0.0
            } else {
                // From nothing at its turn — or from what was there at it (`Cue::lead`).
                (t - cue.start + cue.lead) / (cue.end - cue.start + cue.lead)
            };
            Some((
                cue.id.clone(),
                Reveal {
                    progress,
                    kind: cue.kind,
                    from: cue.from,
                    by_pen: cue.by_pen,
                },
            ))
        })
        .collect()
}
