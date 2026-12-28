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
}

impl SceneTiming {
    pub fn instant(&self) -> bool {
        self.instant.unwrap_or(false)
    }

    pub fn is_default(&self) -> bool {
        !self.instant() && self.after.is_none() && self.timing_is_default()
    }

    fn timing_is_default(&self) -> bool {
        self.hold
            .is_none_or(|hold| f64::from(hold) == DEFAULT_HOLD_MS)
            && self.transition.is_none_or(|t| t == SceneTransition::Fly)
    }
}

/// The pause between one element arriving and the next beginning.
pub const CUE_GAP_MS: f64 = 120.0;
/// A shape's outline and fill, traced.
pub const SHAPE_DRAW_MS: f64 = 700.0;
/// A stroke, a line or an arrow: this long for each world unit of its length…
pub const DRAW_MS_PER_UNIT: f64 = 1.4;
/// …and never quicker than this, so a dot is still seen being made…
pub const MIN_DRAW_MS: f64 = 300.0;
/// …nor slower than this, so a long scribble does not hold the scene up.
pub const MAX_DRAW_MS: f64 = 2400.0;
/// A text, for each character.
pub const TEXT_MS_PER_CHAR: f64 = 45.0;
pub const FADE_MS: f64 = 450.0;
pub const POP_MS: f64 = 350.0;
pub const SLOW_FACTOR: f64 = 1.8;
pub const FAST_FACTOR: f64 = 0.5;
/// How long a finished scene stays, when its frame says nothing.
pub const DEFAULT_HOLD_MS: f64 = 1200.0;
/// The longest a scene can be told to stay: ten minutes.
pub const MAX_HOLD_MS: u32 = 600_000;
/// The part of its shape's entrance a label fades in over: the last of it.
const LABEL_SHARE: f64 = 0.35;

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

fn entrance_ms(element: &DrawElement, entrance: &Entrance) -> f64 {
    let base = match entrance.kind() {
        EnterKind::None => return 0.0,
        EnterKind::Fade => FADE_MS,
        EnterKind::Pop => POP_MS,
        EnterKind::Draw => draw_ms(element),
    };
    base * match entrance.speed() {
        EnterSpeed::Slow => SLOW_FACTOR,
        EnterSpeed::Normal => 1.0,
        EnterSpeed::Fast => FAST_FACTOR,
    }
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
    // When the next element that waits its turn begins, and when the last one that did began.
    let mut next_start = 0.0_f64;
    let mut previous_start = 0.0_f64;
    for element in children
        .iter()
        .filter(|element| element.container_id.is_none())
    {
        let entrance = element.enter.as_ref().unwrap_or(&default);
        let duration = entrance_ms(element, entrance);
        let kind = entrance.kind();
        if kind == EnterKind::None {
            cues.push(Cue {
                id: element.id.clone(),
                start: 0.0,
                end: 0.0,
                kind,
            });
            continue;
        }
        let start = if entrance.with() {
            previous_start
        } else {
            next_start
        };
        let end = start + duration;
        previous_start = start;
        next_start = next_start.max(end + CUE_GAP_MS);
        cues.push(Cue {
            id: element.id.clone(),
            start,
            end,
            kind,
        });
    }
    // A label is part of its shape: it fades in as the shape finishes, never a step of its own.
    let labels: Vec<Cue> = children
        .iter()
        .filter_map(|label| {
            let container = label.container_id.as_deref()?;
            let of = cues.iter().find(|cue| cue.id == container)?;
            let (start, kind) = if of.kind == EnterKind::None {
                (0.0, EnterKind::None)
            } else {
                (of.end - (of.end - of.start) * LABEL_SHARE, EnterKind::Fade)
            };
            Some(Cue {
                id: label.id.clone(),
                start,
                end: of.end,
                kind,
            })
        })
        .collect();
    cues.extend(labels);
    cues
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
