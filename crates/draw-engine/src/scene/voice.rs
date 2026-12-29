//! A scene's voice: what is said over it, recorded or brought in.
//!
//! **No oracle** — Excalidraw plays nothing and stores no sound. A voice is two things on
//! a frame, kept apart because one is small and the other is not:
//!
//! - `scene.voice` ([`SceneVoice`]): which take it is, how long it is, how loud it is
//!   every [`ENV_STEP_MS`], the two ends she trimmed it to. A few hundred bytes to a few
//!   thousand; it rides every edit of the frame, as its name and its hold do.
//! - `sound` (`DrawElement::sound`): the bytes, as a `data:audio/…` URL. Hundreds of
//!   thousands of characters. It is **big bytes**, as an image's picture is: sent once
//!   and stored once, left off every later edit of the frame, and kept by whoever has it
//!   for an edit that arrives without it (`engine/voice.rs` › `inherit_sound`).
//!
//! The engine plays no sound and decodes none. It keeps the two together, says how long
//! the voice is to the one length rule (`scene/length.rs`), and tells the host that plays
//! or exports a scene which part of which take to lay at the scene's first moment
//! ([`VoicePlan`]).
//!
//! Pure: `tests/ci_voice.rs`.

use serde::{Deserialize, Serialize};

use super::element::DrawElement;
use super::playback::MAX_HOLD_MS;

/// How much sound one value of a voice's `env` stands for, in milliseconds.
pub const ENV_STEP_MS: u32 = 20;
/// The longest a voice may be: as long as the longest scene.
pub const MAX_VOICE_MS: u32 = MAX_HOLD_MS;
/// The longest a take's id may be.
pub const MAX_VOICE_ID_CHARS: usize = 64;
/// The longest `env` may be: a byte every [`ENV_STEP_MS`] of [`MAX_VOICE_MS`], in base64.
pub const MAX_VOICE_ENV_CHARS: usize = 40_000;
/// The longest a sound may be, as its `data:` URL: what a picture may be
/// (`MAX_IMAGE_DATA_URL_LENGTH`, `packages/contract/src/limits.ts`).
pub const MAX_SOUND_CHARS: usize = 6 * 1024 * 1024;
/// The gain that leaves a take as it was recorded, in percent.
pub const UNITY_GAIN: u16 = 100;
/// The least and the most a take may be turned down or up, in percent.
pub const MIN_GAIN: u16 = 10;
pub const MAX_GAIN: u16 = 800;

/// The small part of a scene's voice, as it is stored on the frame's `scene`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneVoice {
    /// Which take this is. A new recording is a new id, so a sound is never taken for the
    /// one before it: an edit that arrives without its sound keeps the sound here only
    /// when it names the same take.
    pub id: String,
    /// How long the whole take is, in milliseconds.
    pub ms: u32,
    /// How loud it is every [`ENV_STEP_MS`], a byte each, in base64: what a waveform is
    /// drawn from, and what a mouth will open to. Empty for a take nobody measured.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub env: String,
    /// What it is played at, in percent: the factor that brings a quiet take up to the
    /// level every other take is at. Absent is [`UNITY_GAIN`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain: Option<u16>,
    /// Where she trimmed its start and its end to, in milliseconds from the take's own
    /// start. Absent is the take's start, and its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
}

impl SceneVoice {
    /// The take's length, capped: a voice is never longer than a scene may be.
    pub fn whole_ms(&self) -> u32 {
        self.ms.min(MAX_VOICE_MS)
    }

    /// Where it is played from, inside the take.
    pub fn from_ms(&self) -> u32 {
        self.from.unwrap_or(0).min(self.whole_ms())
    }

    /// Where it is played to, inside the take and never before [`Self::from_ms`].
    pub fn to_ms(&self) -> u32 {
        self.to
            .unwrap_or(u32::MAX)
            .min(self.whole_ms())
            .max(self.from_ms())
    }

    /// How long it is heard for: the take between its two trimmed ends.
    pub fn played_ms(&self) -> u32 {
        self.to_ms() - self.from_ms()
    }

    /// What it is played at, as a factor.
    pub fn gain_factor(&self) -> f64 {
        f64::from(self.gain.unwrap_or(UNITY_GAIN).clamp(MIN_GAIN, MAX_GAIN)) / 100.0
    }

    /// The voice as it is kept: its fields inside their bounds, and nothing stored that
    /// says only what its absence says. `None` for one with no id or no length, which is
    /// no voice.
    pub fn kept(mut self) -> Option<Self> {
        if self.id.is_empty() || self.id.chars().count() > MAX_VOICE_ID_CHARS || self.ms == 0 {
            return None;
        }
        self.ms = self.whole_ms();
        if self.env.len() > MAX_VOICE_ENV_CHARS {
            self.env.clear();
        }
        self.gain = self
            .gain
            .map(|gain| gain.clamp(MIN_GAIN, MAX_GAIN))
            .filter(|gain| *gain != UNITY_GAIN);
        let (from, to) = (self.from_ms(), self.to_ms());
        self.from = (from > 0).then_some(from);
        self.to = (to < self.ms).then_some(to);
        Some(self)
    }
}

/// What a host that plays or exports a scene lays at the scene's first moment: the part
/// of the take between `from_ms` and `to_ms`, at `gain`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePlan {
    pub id: String,
    pub from_ms: f64,
    pub to_ms: f64,
    pub gain: f64,
}

/// A frame's voice as a panel lists it: the small part, and whether the bytes are here.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceFacts {
    pub frame_id: String,
    #[serde(flatten)]
    pub voice: SceneVoice,
    /// How long it is heard for, between its trimmed ends.
    pub played_ms: u32,
    /// Whether this scene has the sound itself. False while it is still on its way from
    /// whoever recorded it, or after an older page stripped it.
    pub has_sound: bool,
    /// How long the sound is as stored, in characters of its `data:` URL: what it weighs
    /// in a save and against a shared drawing's size.
    pub chars: usize,
    /// What a player lays at the scene's first moment ([`voice_plan`]): the same as the
    /// scene's plan carries, here so a host that plays one scene need not plan them all.
    /// Absent while the sound is not here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<VoicePlan>,
}

/// The voice of `frame`, when it has one.
pub fn voice_of(frame: &DrawElement) -> Option<&SceneVoice> {
    frame.scene.as_ref()?.voice.as_ref()
}

/// What to lay at the first moment of `frame` as a scene. `None` for a scene with no
/// voice, and for one whose sound is not here: there is nothing to play.
pub fn voice_plan(frame: &DrawElement) -> Option<VoicePlan> {
    let voice = voice_of(frame)?;
    frame.sound.as_ref()?;
    Some(VoicePlan {
        id: voice.id.clone(),
        from_ms: f64::from(voice.from_ms()),
        to_ms: f64::from(voice.to_ms()),
        gain: voice.gain_factor(),
    })
}

/// Whether `url` is a sound as it may be stored: a base64 `data:audio/…` URL, no longer
/// than [`MAX_SOUND_CHARS`]. The contract's pattern (`packages/contract/src/element.ts` ›
/// `soundDataUrl`), so nothing is written here that the server would refuse.
pub fn is_sound(url: &str) -> bool {
    if url.len() > MAX_SOUND_CHARS {
        return false;
    }
    let Some(rest) = url.strip_prefix("data:audio/") else {
        return false;
    };
    let Some((kind, data)) = rest.split_once(";base64,") else {
        return false;
    };
    let kind_ok = !kind.is_empty()
        && kind.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-')
        });
    let body = data.trim_end_matches('=');
    kind_ok
        && data.len() - body.len() <= 2
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}
