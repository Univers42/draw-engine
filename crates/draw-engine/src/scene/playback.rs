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

use super::element::{DrawElement, DrawElementType};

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
    /// There from the scene's first moment; takes no time and delays nothing.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnterSpeed {
    Slow,
    Normal,
    Fast,
}

/// An element's entrance. Every field is optional and absent means the default, so an
/// element nobody has animated carries nothing at all — and a board saved before any of
/// this reads exactly as it did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entrance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<EnterKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<EnterSpeed>,
    /// Starts with the element before it rather than after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<bool>,
}

impl Entrance {
    pub fn kind(&self) -> EnterKind {
        self.kind.unwrap_or(EnterKind::Draw)
    }

    pub fn speed(&self) -> EnterSpeed {
        self.speed.unwrap_or(EnterSpeed::Normal)
    }

    pub fn with(&self) -> bool {
        self.with.unwrap_or(false)
    }

    /// Whether this says nothing the defaults do not: the entrance that is not stored.
    pub fn is_default(&self) -> bool {
        self.kind() == EnterKind::Draw && self.speed() == EnterSpeed::Normal && !self.with()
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
}

impl SceneTiming {
    pub fn instant(&self) -> bool {
        self.instant.unwrap_or(false)
    }

    pub fn is_default(&self) -> bool {
        !self.instant()
            && self.after.is_none()
            && self.note.is_none()
            && self.target.is_none()
            && self.voice.is_none()
            && self.timing_is_default()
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
pub const SLOW_FACTOR: f64 = 1.8;
pub const FAST_FACTOR: f64 = 0.5;
/// How long a finished scene stays, when its frame says nothing.
pub const DEFAULT_HOLD_MS: f64 = 1200.0;
/// The longest a scene can be told to stay: ten minutes.
pub const MAX_HOLD_MS: u32 = 600_000;

/// One element's place on a scene's timeline, in milliseconds from the scene's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub kind: EnterKind,
}

/// How far in an element is at a moment: 0 not begun, 1 arrived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reveal {
    pub progress: f64,
    pub kind: EnterKind,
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
        // Nothing to trace: a picture, a page, a note and a frame come in as a fade does.
        DrawElementType::Image
        | DrawElementType::Embed
        | DrawElementType::StickyNote
        | DrawElementType::Frame => FADE_MS,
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

fn entrance_ms(element: &DrawElement, entrance: &Entrance) -> f64 {
    let base = match entrance.kind() {
        EnterKind::None => return 0.0,
        EnterKind::Fade => FADE_MS,
        EnterKind::Pop => POP_MS,
        EnterKind::Build => BUILD_MS,
        EnterKind::Drop => DROP_MS,
        EnterKind::Slide => SLIDE_MS,
        EnterKind::Grow => GROW_MS,
        EnterKind::Scratch => SCRATCH_MS,
        EnterKind::Draw => draw_ms(element),
    };
    base * speed_factor(entrance.speed())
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

/// The timeline of the scene `frame_id`: a cue for each live child, in the order
/// `ordered` yields them, and one for each child's label, riding its shape's.
///
/// `ordered` is the scene in array order. A frame's children are the elements whose
/// `frame_id` names it; the frame itself, and what is in no frame or another, have no cue.
pub fn scene_cues<'a>(ordered: impl Iterator<Item = &'a DrawElement>, frame_id: &str) -> Vec<Cue> {
    let mut instant = false;
    let children: Vec<&DrawElement> = ordered
        .filter(|element| {
            if element.id == frame_id {
                instant = element.scene.as_ref().is_some_and(SceneTiming::instant);
            }
            !element.is_deleted && element.frame_id.as_deref() == Some(frame_id)
        })
        .collect();
    // A cel: everything it holds is there at once, whatever each would do in a scene.
    if instant {
        return children
            .into_iter()
            .map(|element| Cue {
                id: element.id.clone(),
                start: 0.0,
                end: 0.0,
                kind: EnterKind::None,
            })
            .collect();
    }
    let default = Entrance::default();
    let mut cues: Vec<Cue> = Vec::with_capacity(children.len());
    // When the next entrance that waits its turn begins, and when the last one that did began.
    let mut next_start = 0.0_f64;
    let mut previous_start = 0.0_f64;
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
        let kind = entrance.kind();
        // Every member with its label behind it: a label is written once its shape is
        // drawn, as a text on its own is — a speech bubble, then what is said in it.
        let members = unit
            .iter()
            .flat_map(|element| std::iter::once(*element).chain(label_of(element)));
        if kind == EnterKind::None {
            cues.extend(members.map(|element| Cue {
                id: element.id.clone(),
                start: 0.0,
                end: 0.0,
                kind,
            }));
            continue;
        }
        let start = if entrance.with() {
            previous_start
        } else {
            next_start
        };
        let done =
            if kind == EnterKind::Draw {
                // One after another, end to end. A label with nothing to write takes no time.
                let timed: Vec<(&DrawElement, f64)> = members
                    .map(|element| {
                        let silent = element.container_id.is_some() && !has_words(element);
                        let ms = if silent {
                            0.0
                        } else {
                            entrance_ms(element, entrance)
                        };
                        (element, ms)
                    })
                    .collect();
                let total: f64 = timed.iter().map(|(_, ms)| ms).sum();
                // A group has one short entrance for the whole of it, and is never slower
                // than its members one after another would be.
                let whole = if unit.len() > 1 {
                    total.min(GROUP_DRAW_MS * speed_factor(entrance.speed()))
                } else {
                    total
                };
                let scale = if total > 0.0 { whole / total } else { 0.0 };
                let mut clock = start;
                for (element, ms) in timed {
                    let end = clock + ms * scale;
                    cues.push(Cue {
                        id: element.id.clone(),
                        start: clock,
                        end,
                        kind,
                    });
                    clock = end;
                }
                clock
            } else if matches!(kind, EnterKind::Build | EnterKind::Drop) {
                // Piece by piece, in the author's order — the bottom course first — each with
                // an equal share: a piece moves into place, it is not traced, so its length
                // says nothing about how long it takes. A group has one entrance for the
                // whole of it and is never slower than its pieces one after another would be.
                let each = entrance_ms(unit[0], entrance);
                #[allow(clippy::cast_precision_loss)]
                let pieces = unit.len() as f64;
                let whole = if unit.len() > 1 {
                    (each * pieces).min(GROUP_BUILD_MS * speed_factor(entrance.speed()))
                } else {
                    each
                };
                let share = whole / pieces;
                let mut clock = start;
                for element in unit {
                    let end = clock + share;
                    // A label rides the piece it is written on.
                    cues.extend(std::iter::once(*element).chain(label_of(element)).map(
                        |element| Cue {
                            id: element.id.clone(),
                            start: clock,
                            end,
                            kind,
                        },
                    ));
                    clock = end;
                }
                clock
            } else {
                // Faded, popped, slid, grown or scratched: all of it over the same moment,
                // labels with their shapes.
                let end = start + entrance_ms(unit[0], entrance);
                cues.extend(members.map(|element| Cue {
                    id: element.id.clone(),
                    start,
                    end,
                    kind,
                }));
                end
            };
        previous_start = start;
        next_start = next_start.max(done + CUE_GAP_MS);
    }
    cues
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

/// What is still coming in at `t`, by id: 0 for what has not begun, a fraction for what is
/// under way. What has arrived is **not** in the map — it is painted as it always is, so
/// the scene at its end is the scene, byte for byte.
pub fn reveal_at(cues: &[Cue], t: f64) -> HashMap<String, Reveal> {
    cues.iter()
        .filter_map(|cue| {
            if t >= cue.end {
                return None;
            }
            let progress = if t <= cue.start {
                0.0
            } else {
                (t - cue.start) / (cue.end - cue.start)
            };
            Some((
                cue.id.clone(),
                Reveal {
                    progress,
                    kind: cue.kind,
                },
            ))
        })
        .collect()
}
