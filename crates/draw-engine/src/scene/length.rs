//! How long a scene lasts: **one rule**, read here and nowhere else.
//!
//! **No oracle** — Excalidraw plays nothing. A scene is its drawing (`scene/playback.rs` ›
//! `scene_cues`, `cues_end`) and then a hold, and the rule says what the hold is:
//!
//! 1. **a hold she typed** ("Stays for"): the scene is its drawing plus that hold, as it
//!    always was;
//! 2. else **a voice** on the scene: the scene lasts as long as its voice and
//!    [`VOICE_TAIL_MS`] more, and never less than its drawing;
//! 3. else **a target** (the estimate from the words of its sentence, `scene/script.rs` ›
//!    `target_ms`): the scene lasts that long, and never less than its drawing;
//! 4. else the default hold, [`DEFAULT_HOLD_MS`], after its drawing.
//!
//! So a board made before a scene could have a voice or a target changes by nothing: its
//! frames say a hold or say nothing, and both of those read exactly as they did — the
//! typed hold is handed back as it is stored, never worked out through a sum.
//!
//! Pure: a function of what the frame says and how long its drawing takes
//! (`tests/ci_script.rs`).

use serde::Serialize;

use super::element::DrawElement;
use super::playback::{DEFAULT_HOLD_MS, MAX_HOLD_MS};

/// What a scene keeps of the paper after its voice has ended: a breath before the next.
pub const VOICE_TAIL_MS: f64 = 300.0;

/// Which line of the rule gives a scene its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthFrom {
    /// A hold she typed.
    Hold,
    /// The voice recorded on it.
    Voice,
    /// The words of its sentence.
    Words,
    /// Nothing said: the default hold.
    Default,
    /// What the things in it do (`scene/rig.rs`), which goes on past what the rule comes
    /// to: the scene waits for it. Never [`LengthSays::source`]'s own answer.
    Acts,
    /// The hand that draws it (`scene/hand.rs`), which has to leave the picture: the scene
    /// waits for that too. Never [`LengthSays::source`]'s own answer either.
    Pen,
}

/// What a frame says about its length, in milliseconds. The drawing is not here: it is
/// the timeline's, and is asked for apart.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LengthSays {
    /// The hold typed, already capped.
    pub hold: Option<f64>,
    /// How long its voice is.
    pub voice: Option<f64>,
    /// How long it is meant to last, its drawing included.
    pub target: Option<f64>,
}

impl LengthSays {
    /// The line of the rule that applies: the first of the four that has something to say.
    pub fn source(self) -> LengthFrom {
        if self.hold.is_some() {
            LengthFrom::Hold
        } else if self.voice.is_some() {
            LengthFrom::Voice
        } else if self.target.is_some() {
            LengthFrom::Words
        } else {
            LengthFrom::Default
        }
    }

    /// How long the finished scene stays once its `drawing` is done: the rule above, as a
    /// hold — which is what a player and an exporter are handed (`ScenePlan::hold_ms`).
    /// Never negative: a scene whose drawing outlasts its voice or its target simply ends
    /// with its drawing.
    pub fn hold_after(self, drawing: f64) -> f64 {
        if let Some(hold) = self.hold {
            return hold;
        }
        if let Some(voice) = self.voice {
            return (voice + VOICE_TAIL_MS - drawing).max(0.0);
        }
        if let Some(target) = self.target {
            return (target - drawing).max(0.0);
        }
        DEFAULT_HOLD_MS
    }
}

/// What `frame` says about its length.
///
/// Its voice is as long as it is heard for — the take between the two ends she trimmed it
/// to (`scene/voice.rs` › `SceneVoice::played_ms`) — and counts whether or not the sound
/// itself is here yet: a scene whose sound is still on its way from whoever recorded it
/// is already as long as it will be.
pub fn length_says(frame: &DrawElement) -> LengthSays {
    let scene = frame.scene.as_ref();
    LengthSays {
        hold: scene
            .and_then(|scene| scene.hold)
            .map(|hold| f64::from(hold.min(MAX_HOLD_MS))),
        voice: scene
            .and_then(|scene| scene.voice.as_ref())
            .map(|voice| f64::from(voice.played_ms())),
        target: scene
            .and_then(|scene| scene.target)
            .map(|target| f64::from(target.min(MAX_HOLD_MS))),
    }
}

/// How long the finished scene `frame` stays, given that its drawing takes `draw_ms`.
pub fn scene_hold_ms(frame: &DrawElement, draw_ms: f64) -> f64 {
    length_says(frame).hold_after(draw_ms)
}
