//! A script made into scenes: the shape of a scene, how long a sentence takes to say, and
//! where a run of new scenes is laid on the board.
//!
//! **No oracle** — Excalidraw has no scenes. The numbers are the whiteboard-video trade's
//! own published rule: a sentence a scene, a hundred and fifty words a minute.
//!
//! Pure: sizes, a count of words and a grid (`tests/ci_script.rs`). Making the frames and
//! their captions is `engine/script.rs`.

use serde::{Deserialize, Serialize};

use super::element::Geometry;
use super::playback::MAX_HOLD_MS;

/// The shape of a video's scenes. **A frame's shape is its own proportions**: nothing of
/// this is stored on the frame, which is simply made this size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneShape {
    /// 16:9, a laptop and a video site.
    Landscape,
    /// 9:16, a phone held upright.
    Vertical,
    /// 1:1.
    Square,
}

impl SceneShape {
    /// The frame's width and height in world units: 1080 on its short side, which is also
    /// the picture an export at 1080 makes of it, one unit a pixel.
    pub fn size(self) -> (f64, f64) {
        match self {
            SceneShape::Landscape => (1920.0, 1080.0),
            SceneShape::Vertical => (1080.0, 1920.0),
            SceneShape::Square => (1080.0, 1080.0),
        }
    }
}

/// A word takes this long to say: a hundred and fifty words a minute.
pub const TARGET_MS_PER_WORD: u32 = 400;
/// And no scene is meant to be shorter than this, however few its words.
pub const MIN_TARGET_MS: u32 = 2_000;

/// How long a scene of `words` words is meant to last, in milliseconds:
/// `max(2 s, words × 0.4 s)`, and never past the longest a scene can stay.
pub fn target_ms(words: u32) -> u32 {
    words
        .saturating_mul(TARGET_MS_PER_WORD)
        .clamp(MIN_TARGET_MS, MAX_HOLD_MS)
}

/// The most scenes one script makes at once.
pub const MAX_SCRIPT_SCENES: usize = 200;
/// The longest a scene's sentence is kept, in UTF-16 units: the contract's limit for a
/// text (`packages/contract/src/limits.ts` › `MAX_TEXT_LENGTH`), so a board with a long
/// sentence in it can still be saved.
pub const MAX_NOTE_UNITS: usize = 10_000;
/// The longest a scene's name is kept, in characters.
pub const MAX_SCENE_NAME_CHARS: usize = 80;

/// The gap between two scenes of a sheet, and between the sheet and what was already on
/// the board, in world units.
pub const SCENE_GAP: f64 = 160.0;

/// A caption's size, in world units: a twentieth of a scene's short side.
pub const CAPTION_FONT_SIZE: f64 = 54.0;
/// How much of the scene's width a caption may take before it wraps.
pub const CAPTION_WIDTH: f64 = 0.84;
/// How far the caption's foot is from the scene's, as a share of the scene's height.
pub const CAPTION_FOOT: f64 = 0.07;

/// How many scenes go side by side, so that `count` scenes of `shape` make a sheet about
/// as wide as it is tall — which is the sheet an overview shows best, whatever the shape.
pub fn scenes_a_row(count: usize, shape: SceneShape) -> usize {
    let (width, height) = shape.size();
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let columns = (count as f64 * height / width).sqrt().ceil() as usize;
    columns.clamp(1, count.max(1))
}

/// Where `count` scenes of `shape` go: row after row from `(left, top)`, left to right
/// and then down, [`SCENE_GAP`] apart, in the order they are played.
pub fn scene_places(count: usize, shape: SceneShape, left: f64, top: f64) -> Vec<Geometry> {
    let (width, height) = shape.size();
    let columns = scenes_a_row(count, shape);
    (0..count)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let (column, row) = ((index % columns) as f64, (index / columns) as f64);
            Geometry {
                x: left + column * (width + SCENE_GAP),
                y: top + row * (height + SCENE_GAP),
                width,
                height,
            }
        })
        .collect()
}

/// `text` cut to at most `units` UTF-16 units, never inside a character.
pub fn within_units(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (at, character) in text.char_indices() {
        used += character.len_utf16();
        if used > units {
            return &text[..at];
        }
    }
    text
}

/// One sentence of a script, as the host hands it over: the host has the browser's own
/// rules for where a sentence ends and what a word is, and the engine has none.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptLine {
    /// The sentence: the scene's note, and its caption.
    pub note: String,
    /// How many words it has.
    pub words: u32,
    /// What the scene is called in the list of scenes; the default name without one.
    #[serde(default)]
    pub name: Option<String>,
}
