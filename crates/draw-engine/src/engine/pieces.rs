//! Pieces: a scene that comes in the order she draws it, with one key to begin the next.
//!
//! A cut-out film brings a drawing in a few lines at a time, on a beat, with a pause here
//! and there. Set by hand that was a group, an entrance and a typed time for each of them.
//! Here it is said while she draws: **Next piece**, and what she draws from then on is the
//! next piece; **Next, after a pause**, and that piece waits a second first.
//!
//! What is stored is two numbers of an element's entrance (`scene/playback.rs` ›
//! `Entrance::at`, `Entrance::wait`): the key of its piece and the pause before it. What
//! shares a key arrives together, and the keys are an order of their own — front to back is
//! not touched by any of this. So:
//!
//! - **Asking for the next piece writes nothing** ([`DrawEngine::next_piece`]). It is noted
//!   here, and the first thing made in the scene after it takes the new key. Pressed twice
//!   it is one new piece, and pressed and forgotten it is none.
//! - **What is made in a scene that has pieces is given its own at the commit**
//!   ([`DrawEngine::settle_pieces`]), whatever it is and however it was made: with the line
//!   it was laid under, when the bucket laid it; with the thing it was made from; else with
//!   the piece she is on.
//! - **A new key is a whole number and a bit**, the bit taken from the element's id, so two
//!   people who begin a piece at the same moment begin two.
//! - **Undo goes back over a press as over a stroke.** With the only stroke of a piece
//!   undone, or rubbed out, the next stroke begins that piece again; the undo after that is
//!   the press's own ([`DrawEngine::take_back_press`]), and the next stroke joins the piece
//!   before. Redo does each again.
//! - **A scene she had animated keeps its order.** What is only drawn becomes the first
//!   piece, together; where anything says how it comes in, goes or acts, each thing becomes
//!   a piece of its own, in the order they came ([`Pieces::kept`]).
//!
//! **No oracle**: Excalidraw animates nothing. A fresh design, 2026-12-29
//! (`docs/reference/pieces.md` in the app).

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::engine::DrawEngine;
use crate::scene::playback::{
    places, scene_rate, unit_end, EnterKind, Entrance, Place, SceneTiming, MAX_SCENE_STEP,
    MAX_WAIT_MS,
};
use crate::scene::{is_frame, DrawElement};

/// How long the pause of "Next, after a pause" is until she says otherwise.
pub const PIECE_PAUSE_MS: u32 = 1000;

/// About how long a step lasts in a scene set to play its pieces in steps that had no rhythm
/// of its own: a quarter of a second, in whole pictures of the video. On twos, as the Rhythm
/// row begins, four pieces are all there in a fifth of a second, and the button that makes
/// one piece come at a time seemed to make them all come at once.
const PIECES_STEP_MS: f64 = 250.0;

/// One press of Next piece: a piece asked for, and what became of it.
#[derive(Clone, Debug)]
pub(crate) struct PieceNote {
    /// The pause before it, when it was asked for with one.
    wait: Option<u32>,
    /// The key it was begun with: `None` until something is made in it.
    key: Option<f64>,
    /// The step of history she was on as she pressed.
    pressed_on: u64,
    /// Whether that step has been undone: she is back before the press.
    undone: bool,
}

/// What a thing made in this commit was made from, for the piece it belongs to.
#[derive(Clone, Debug)]
pub(super) enum MadeFrom {
    /// A part of something, and already says what that said.
    Itself,
    /// It goes with this one: a colour with its line, a shape with the words in it.
    With(String),
}

/// What the panel shows of a scene's pieces.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceFacts {
    /// The scene it is all about: the selection's, or with nothing selected the one she
    /// draws in ([`DrawEngine::drawing_scene`]). `None` when there is none.
    pub scene: Option<String>,
    /// Whether that scene has been cut in pieces, or is about to be: what there is to
    /// forget.
    pub cut: bool,
    /// How many there are, one asked for and not yet drawn among them.
    pub count: usize,
    /// Which one, from 1: the selection's, or with nothing selected the one that what she
    /// draws next is in. `None` for a selection of several.
    pub current: Option<usize>,
    /// Whether that one was asked for and has nothing in it yet.
    pub fresh: bool,
    /// The pause before it, in milliseconds.
    pub wait: Option<u32>,
    /// Whether the scene comes in a step at a time.
    pub steps: bool,
    /// Whether everything in it is there at once: a flipbook's cel, where nothing arrives.
    pub at_once: bool,
    /// Whether the last thing she made lies in no scene, and she was cutting one in pieces: it
    /// is in no piece, and in no video. Said of the board, not of `scene`, which is none when
    /// the one she missed is not in the middle of the screen.
    pub outside: bool,
}

/// What a press of Next piece came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceBegun {
    pub scene: String,
    /// Its number, from 1.
    pub piece: usize,
    /// Whether it is this press that cuts the scene in pieces.
    pub first: bool,
    /// Whether what the scene already held keeps the order and the entrances it had, each
    /// thing a piece of its own; with `first` and not this, all of it is piece 1.
    pub kept: bool,
    /// Whether the scene comes in a step at a time.
    pub steps: bool,
    pub wait: Option<u32>,
}

/// Why a press of Next piece came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoPiece {
    /// There is no scene to draw in, or none she is looking at.
    NoScene,
    /// Everything in the scene is there at once.
    AtOnce,
}

/// What enters together: a piece's key, and whether it is what of that piece is there from
/// the start.
type Together = (Option<f64>, bool);

/// The pieces of a scene as they stand: its things, each with its key, and the keys.
struct Pieces<'a> {
    places: Vec<Place<'a>>,
    index: HashMap<&'a str, usize>,
    /// Each key once, in order; `None`, the first piece of a scene, first.
    keys: Vec<Option<f64>>,
}

impl<'a> Pieces<'a> {
    fn of(own: &[&'a DrawElement], scene: EnterKind) -> Self {
        let places = places(own, scene);
        let mut keys: Vec<Option<f64>> = places.iter().map(|place| place.key).collect();
        keys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        keys.dedup();
        let index = places
            .iter()
            .enumerate()
            .map(|(at, place)| (place.element.id.as_str(), at))
            .collect();
        Self {
            places,
            index,
            keys,
        }
    }

    /// Whether anything in the scene has a key: without one it has no pieces, and plays in
    /// the order of its stack.
    fn cut(&self) -> bool {
        self.keys.iter().any(Option::is_some)
    }

    fn highest(&self) -> Option<f64> {
        self.keys.last().copied().flatten()
    }

    fn number(&self, key: Option<f64>) -> Option<usize> {
        self.keys
            .iter()
            .position(|own| *own == key)
            .map(|at| at + 1)
    }

    fn has(&self, key: f64) -> bool {
        self.keys.contains(&Some(key))
    }

    /// The one that says how the piece `key` enters: its first of what is not there from the
    /// start. `None` for a backdrop alone, which speaks for nothing drawn on it.
    fn speaker(&self, key: Option<f64>) -> Option<&'a DrawElement> {
        self.places
            .iter()
            .find(|place| place.key == key && !place.there)
            .map(|place| place.element)
    }

    fn place(&self, id: &str) -> Option<&Place<'a>> {
        self.index.get(id).map(|at| &self.places[*at])
    }

    /// The keys that keep a scene with no pieces playing as it does, one for each of its
    /// entrances in turn and one to a place: whole numbers from 1, the same whoever begins.
    /// What is there from the start has the key beside it, and is there from the start still.
    ///
    /// `None` for a scene **only drawn, and all of it since the board was opened**, whose
    /// things a first press makes one piece: that is what it is for. Anything there before
    /// (`opened`) is a film she has seen, and anything that says how it comes in, when it goes
    /// or what it does was arranged; together at once, that would be lost without a word.
    /// Beside what was there before, what she has only drawn since is one piece, after it.
    fn kept(&self, scene: EnterKind, opened: &HashSet<String>) -> Option<Vec<f64>> {
        let says = |place: &Place<'_>| {
            let element = place.element;
            let enters = element.enter.as_ref();
            !place.there
                && (enters.is_some_and(|enter| !enter.says_nothing_in(scene))
                    || element.leave.is_some()
                    || element.acts.as_ref().is_some_and(|acts| !acts.is_empty()))
        };
        let from_before = |place: &Place<'_>| !place.there && opened.contains(&place.element.id);
        let arranged = self.places.iter().any(says);
        if self.cut() || !(arranged || self.places.iter().any(from_before)) {
            return None;
        }
        let own: Vec<&DrawElement> = self.places.iter().map(|place| place.element).collect();
        let mut keys: Vec<Option<f64>> = Vec::with_capacity(own.len());
        let mut entrances = 0u32;
        while keys.len() < own.len() {
            let from = keys.len();
            let to = unit_end(&own, from);
            let there = self.places[from].there;
            let new = !there && !arranged && !self.places[from..to].iter().any(from_before);
            entrances += u32::from(!there && !new);
            keys.resize(to, (!new).then(|| f64::from(entrances.max(1))));
        }
        let since = f64::from(entrances + 1);
        Some(keys.into_iter().map(|key| key.unwrap_or(since)).collect())
    }
}

/// How many pieces the keys of [`Pieces::kept`] come to.
fn kept_count(keys: &[f64]) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let last = keys.iter().copied().fold(0.0, f64::max) as usize;
    last
}

/// `enter` as it is stored: nothing, when it says nothing in a scene of `scene`.
fn stored(enter: Entrance, scene: EnterKind) -> Option<Entrance> {
    (!enter.says_nothing_in(scene)).then_some(enter)
}

/// The bit of a new key that is its own: from an element's id, over nothing and under a
/// half, so that the whole part of it is the piece's place in the order.
fn own_bit(id: &str) -> f64 {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let millionths = u32::try_from(hash % 499_998).unwrap_or(0) + 1;
    f64::from(millionths) / 1_000_000.0
}

/// The key of a piece after `highest`, begun by the element `id`: six decimals and no more.
/// A sum of two numbers can take seventeen digits to print, and `serde_json` as it is shipped
/// (without `float_roundtrip`) reads some of those back one unit in the last place off — so
/// another person's stroke in a piece came back in a piece of its own.
fn key_after(highest: f64, id: &str) -> f64 {
    let key = highest.floor() + 1.0 + own_bit(id);
    (key * 1_000_000.0).round() / 1_000_000.0
}

impl DrawEngine {
    /// The pieces of the scene `frame`, less what `without` says is not of it yet.
    fn pieces_of(&self, frame: &str, without: &HashSet<String>) -> Pieces<'_> {
        let own: Vec<&DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|el| {
                el.frame_id.as_deref() == Some(frame)
                    && el.container_id.is_none()
                    && !el.is_underlay()
                    && !without.contains(&el.id)
            })
            .collect();
        Pieces::of(&own, self.entrance_in(frame))
    }

    /// The last of `lines` to appear as they are **played**: a group's go by what its first
    /// member says, and what is there from the start is before all the rest. `beside` is not
    /// of the scene yet.
    pub(super) fn last_to_appear<'a>(
        &'a self,
        lines: impl Iterator<Item = &'a DrawElement>,
        beside: &str,
    ) -> Option<String> {
        let without = HashSet::from([beside.to_owned()]);
        let mut scenes: HashMap<&str, Pieces<'_>> = HashMap::new();
        lines
            .map(|line| {
                let place = line.frame_id.as_deref().and_then(|frame| {
                    let pieces = scenes
                        .entry(frame)
                        .or_insert_with(|| self.pieces_of(frame, &without));
                    pieces
                        .place(&line.id)
                        .map(|place| (!place.there, place.key))
                });
                (place, line)
            })
            .reduce(|last, next| if next.0 > last.0 { next } else { last })
            .map(|(_, line)| line.id.clone())
    }

    /// How things enter in the scene `frame` that do not say.
    fn entrance_in(&self, frame: &str) -> EnterKind {
        self.scene
            .get(frame)
            .and_then(|frame| frame.scene.as_ref())
            .map_or(EnterKind::Draw, SceneTiming::enter)
    }

    /// The piece asked for in `frame` that has nothing in it: not begun, or begun and
    /// everything in it gone again.
    fn piece_asked(&self, frame: &str, pieces: &Pieces<'_>) -> Option<&PieceNote> {
        self.piece_notes
            .get(frame)?
            .iter()
            .rev()
            .find(|note| !note.undone)
            .filter(|note| note.key.is_none_or(|key| !pieces.has(key)))
    }

    /// The scene the pieces shown are of, and whether it is the selection that says so.
    fn piece_scene(&self) -> Option<(&str, bool)> {
        let selected = self.panel_selection();
        if selected.is_empty() {
            return self.drawing_scene().map(|frame| (frame, false));
        }
        if let [only] = selected.as_slice() {
            if is_frame(only) {
                return Some((self.live_frame(&only.id)?.id.as_str(), false));
            }
        }
        let frame = selected[0].frame_id.as_deref()?;
        selected
            .iter()
            .all(|el| !is_frame(el) && el.frame_id.as_deref() == Some(frame))
            .then(|| self.live_frame(frame))
            .flatten()
            .map(|frame| (frame.id.as_str(), true))
    }

    /// The one piece all of the selection is in: its key, or `None` when it is in several.
    fn selected_piece(&self, pieces: &Pieces<'_>) -> Option<Option<f64>> {
        let mut keys = self
            .entering_selection()
            .into_iter()
            .map(|element| pieces.place(&element.id).map(|place| place.key));
        let first = keys.next()??;
        keys.all(|key| key == Some(first)).then_some(first)
    }

    /// What the panel shows. See [`PieceFacts`].
    pub fn piece_facts(&self) -> PieceFacts {
        let outside = self.drew_outside();
        let Some((frame, selected)) = self.piece_scene() else {
            return PieceFacts {
                outside,
                ..PieceFacts::default()
            };
        };
        let pieces = self.pieces_of(frame, &HashSet::new());
        let asked = self.piece_asked(frame, &pieces);
        let timing = self.scene.get(frame).and_then(|el| el.scene.as_ref());
        let count = match asked {
            Some(_) => {
                let kept = pieces.kept(self.entrance_in(frame), &self.opened_with);
                kept.map_or(pieces.keys.len(), |keys| kept_count(&keys)) + 1
            }
            None => pieces.keys.len(),
        };
        let waits = |key: Option<f64>| {
            pieces
                .speaker(key)
                .and_then(|speaker| speaker.enter.as_ref())
                .and_then(|enter| enter.wait)
        };
        let (current, wait) = if selected {
            match self.selected_piece(&pieces) {
                Some(key) => (pieces.number(key), waits(key)),
                None => (None, None),
            }
        } else if let Some(note) = asked {
            (Some(count), note.wait)
        } else {
            // An empty scene has a first piece: the one she is about to draw.
            (Some(count.max(1)), waits(pieces.highest()))
        };
        PieceFacts {
            scene: Some(frame.to_owned()),
            cut: pieces.cut() || asked.is_some(),
            count: count.max(1),
            current,
            fresh: !selected && asked.is_some(),
            wait,
            steps: timing.and_then(SceneTiming::step).is_some(),
            at_once: timing.is_some_and(SceneTiming::instant),
            outside,
        }
    }

    /// Whether, with nothing selected, the last thing she made missed the scene she was
    /// cutting in pieces: wherever she is looking since.
    fn drew_outside(&self) -> bool {
        let Some((id, Some(scene))) = &self.last_made_loose else {
            return false;
        };
        let loose = self
            .scene
            .get(id)
            .is_some_and(|made| !made.is_deleted && made.frame_id.is_none());
        if !loose || !self.selected_ids.is_empty() || self.live_frame(scene).is_none() {
            return false;
        }
        let pieces = self.pieces_of(scene, &HashSet::new());
        pieces.cut() || self.piece_asked(scene, &pieces).is_some()
    }

    /// The next thing made in the scene she draws in begins a new piece, after a pause when
    /// `after_pause`. **Writes nothing**: not an element, not a step of undo. Asked for
    /// again before anything is made it is the same new piece, with the pause of the last
    /// asking.
    pub fn next_piece(&mut self, after_pause: bool) -> Result<PieceBegun, NoPiece> {
        let frame = (!self.playing)
            .then(|| self.piece_scene().map(|(frame, _)| frame.to_owned()))
            .flatten()
            .ok_or(NoPiece::NoScene)?;
        let timing = self.scene.get(&frame).and_then(|el| el.scene.as_ref());
        if timing.is_some_and(SceneTiming::instant) {
            return Err(NoPiece::AtOnce);
        }
        let steps = timing.and_then(SceneTiming::step).is_some();
        let wait = after_pause.then_some(PIECE_PAUSE_MS);
        let pieces = self.pieces_of(&frame, &HashSet::new());
        let kept = pieces
            .kept(self.entrance_in(&frame), &self.opened_with)
            .map(|keys| kept_count(&keys));
        let (piece, asked) = (
            kept.unwrap_or(pieces.keys.len()) + 1,
            self.piece_asked(&frame, &pieces).is_some(),
        );
        let first = !pieces.cut() && !asked && !pieces.places.is_empty();
        let pressed_on = self.history.current().seq;
        // The last asking is the one that counts: a press before it began nothing.
        let notes = self.piece_notes.entry(frame.clone()).or_default();
        notes.push(PieceNote {
            wait,
            key: None,
            pressed_on,
            undone: false,
        });
        self.last_made_in = Some(frame.clone());
        self.last_made_loose = None;
        self.touch_style();
        Ok(PieceBegun {
            scene: frame,
            piece,
            first,
            kept: first && kept.is_some(),
            steps,
            wait,
        })
    }

    /// Sets the pause before a piece, in milliseconds, held to [`MAX_WAIT_MS`]; none and
    /// nought are no pause of its own, and it follows the one before by the scene's gap.
    /// The selection's piece, or with nothing selected the one she is on — and then, when
    /// it was asked for and is not begun, nothing is written: it will begin so. **One
    /// step.** Whether there was a piece to set it on.
    pub fn set_piece_wait(&mut self, ms: Option<u32>) -> bool {
        let wait = ms.filter(|ms| *ms > 0).map(|ms| ms.min(MAX_WAIT_MS));
        let Some((frame, selected)) = self
            .piece_scene()
            .map(|(frame, selected)| (frame.to_owned(), selected))
        else {
            return false;
        };
        let pieces = self.pieces_of(&frame, &HashSet::new());
        let key = if selected {
            match self.selected_piece(&pieces) {
                Some(key) => key,
                None => return false,
            }
        } else {
            if self.piece_asked(&frame, &pieces).is_some() {
                let notes = self.piece_notes.get_mut(&frame);
                if let Some(note) = notes.into_iter().flatten().rev().find(|note| !note.undone) {
                    note.wait = wait;
                }
                self.touch_style();
                return true;
            }
            pieces.highest()
        };
        let scene = self.entrance_in(&frame);
        let changed: Vec<DrawElement> = pieces
            .places
            .iter()
            .filter(|place| place.key == key && !place.there && !self.is_held(&place.element.id))
            .filter_map(|place| {
                let mut enter = place.element.enter.clone().unwrap_or_default();
                enter.wait = wait;
                if wait.is_some() {
                    // It waits for the one before, so it does not start with it.
                    enter.with = None;
                }
                with_entrance(place.element, stored(enter, scene))
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
        true
    }

    /// Takes the pieces of the scene `frame` away: every key and every pause in it. **One
    /// step**; how many things it was written on. The scene plays in the order of its stack
    /// again, as it did before the first press.
    pub fn forget_pieces(&mut self, frame: &str) -> usize {
        if self.live_frame(frame).is_none() {
            return 0;
        }
        let scene = self.entrance_in(frame);
        let changed: Vec<DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|el| el.frame_id.as_deref() == Some(frame) && !self.is_held(&el.id))
            .filter_map(|el| {
                let mut enter = el.enter.clone()?;
                (enter.at, enter.wait) = (None, None);
                with_entrance(el, stored(enter, scene))
            })
            .collect();
        self.piece_notes.remove(frame);
        self.left_piece.retain(|_, (of, _)| of != frame);
        self.touch_style();
        let count = changed.len();
        if count > 0 {
            self.apply_patches(changed);
        }
        count
    }

    /// Has the scene `frame` bring its pieces in one a step, each simply there at its turn:
    /// its Rhythm, In steps, and Everything here enters as, Cut in, as the one step the two
    /// rows would be. A rhythm it has is kept. Whether anything changed.
    pub fn play_in_steps(&mut self, frame: &str) -> bool {
        let Some(mut patched) = self.writable_frame(frame).cloned() else {
            return false;
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pictures = (PIECES_STEP_MS * scene_rate(&patched) / 1000.0).round() as u32;
        let timing = patched.scene.get_or_insert_with(SceneTiming::default);
        timing.step = timing.step().or(Some(pictures.clamp(1, MAX_SCENE_STEP)));
        timing.enter = Some(EnterKind::Cut);
        if self.scene.get(frame).and_then(|el| el.scene.as_ref()) == patched.scene.as_ref() {
            return false;
        }
        self.apply_patches(vec![patched]);
        true
    }

    /// Says what `id`, made in the commit under way, was made from.
    pub(super) fn made_from(&mut self, id: &str, from: MadeFrom) {
        self.made_from.insert(id.to_owned(), from);
    }

    /// Gives what this commit made, brought into a scene or let go of a shape its piece.
    /// Called once membership is settled, before the step is taken, so the key is part of
    /// what is undone and nothing is written twice.
    ///
    /// In a scene with no pieces and none asked for nothing is given, and a key brought
    /// from another scene is dropped: alone, it would make all the rest one piece. A frame
    /// that came with what it holds, and one drawn round things, keep their order.
    pub(super) fn settle_pieces(&mut self) {
        let from = std::mem::take(&mut self.made_from);
        let mut landed: HashMap<String, HashSet<String>> = HashMap::new();
        let mut left = Vec::new();
        for id in self.scene.pending_ids() {
            let Some(element) = self.scene.get(&id) else {
                continue;
            };
            if element.is_deleted || element.is_underlay() || element.container_id.is_some() {
                continue;
            }
            if let Some(Some(was)) = self.scene.committed(&id) {
                if let Some(of) = was
                    .frame_id
                    .clone()
                    .filter(|_| was.frame_id != element.frame_id)
                {
                    left.push((
                        id.clone(),
                        of,
                        was.enter.as_ref().and_then(|enter| enter.at),
                    ));
                }
            }
            let Some(frame) = element
                .frame_id
                .clone()
                .filter(|frame| !self.scene.created_since_commit(frame))
            else {
                continue;
            };
            // Made here, or moved in from elsewhere, or a label until now.
            let news = match self.scene.committed(&id) {
                Some(Some(was)) => {
                    was.frame_id.as_deref() != Some(frame.as_str()) || was.container_id.is_some()
                }
                Some(None) => !matches!(from.get(&id), Some(MadeFrom::Itself)),
                None => false,
            };
            if news {
                landed.entry(frame).or_default().insert(id);
            }
        }
        for (frame, news) in landed {
            for (id, enter) in self.entrances_of(&frame, &news, &from) {
                self.scene.update(&id, |element| element.enter = enter);
            }
        }
        for (id, of, key) in left {
            self.left_piece.insert(id, (of, key));
        }
    }

    /// What each of `news` says of its entrance once it is in its piece of `frame`: only
    /// those that have to change. Notes the piece they began, when they began one — and when
    /// that is the first of a scene she had animated, what was there before says its key too.
    fn entrances_of(
        &mut self,
        frame: &str,
        news: &HashSet<String>,
        from: &HashMap<String, MadeFrom>,
    ) -> Vec<(String, Option<Entrance>)> {
        let scene = self.entrance_in(frame);
        let pieces = self.pieces_of(frame, news);
        let asked = self.piece_asked(frame, &pieces).cloned();
        let cut = pieces.cut();
        let kept = asked
            .as_ref()
            .and_then(|_| pieces.kept(scene, &self.opened_with));
        // In the order of the stack: the first of a new piece speaks for it.
        let mut given: Vec<(&DrawElement, Entrance)> = Vec::new();
        let mut begun: Option<Entrance> = None;
        let mut key_begun = None;
        for element in self.scene.iter_ordered().filter(|el| news.contains(&el.id)) {
            let own = element.enter.clone().unwrap_or_default();
            // Its own order along its lines is a picture's, whatever piece it is in.
            let (order, own_kind) = (own.order, own.kind);
            let as_piece = |key: Option<f64>| Entrance {
                at: key,
                order,
                ..pieces
                    .speaker(key)
                    .and_then(|speaker| speaker.enter.clone())
                    .unwrap_or_default()
            };
            let with = match from.get(&element.id) {
                Some(MadeFrom::With(id)) => Some(id.as_str()),
                _ => self
                    .scene
                    .committed(&element.id)
                    .flatten()
                    .and_then(|was| was.container_id.as_deref()),
            }
            .and_then(|id| self.scene.get(id));
            let left = self
                .left_piece
                .get(&element.id)
                .filter(|(of, _)| of == frame)
                .map(|(_, key)| *key);
            // What has a line to go with goes where that line is in the stack, in a scene
            // that plays in the order of it still. But the scene is only without a piece until
            // this is back in it, when the one key it had was this one's, or that of what this
            // stands in for.
            let had_the_key = left.flatten().is_some()
                || with.is_some_and(|with| {
                    pieces.place(&with.id).is_none()
                        && with.frame_id.as_deref() == Some(frame)
                        && with.enter.as_ref().is_some_and(|enter| enter.at.is_some())
                });
            let in_the_stack =
                !had_the_key && (asked.is_none() || (kept.is_some() && with.is_some()));
            let enter = if !cut && in_the_stack {
                Entrance {
                    at: None,
                    wait: own.wait.filter(|_| own.at.is_none()),
                    ..own
                }
            } else if let Some(with) = with {
                // A line of the scene speaks as its piece does; what it stood in for and
                // is gone, as it said itself.
                match pieces.place(&with.id) {
                    // Laid on what is there from the start, it is there with it.
                    Some(place) if place.there => Entrance {
                        kind: Some(EnterKind::None),
                        ..as_piece(place.key)
                    },
                    Some(place) => as_piece(place.key),
                    None => Entrance {
                        order,
                        ..with.enter.clone().unwrap_or_default()
                    },
                }
            } else if let Some(key) = left {
                // Dragged out of the scene and back: to the piece it was in, whoever else is
                // in it now, and never the one she has just asked for.
                if kept.is_none() && pieces.keys.contains(&key) {
                    as_piece(key)
                } else {
                    Entrance { at: key, ..own }
                }
            } else if let Some(note) = &asked {
                let begun = begun.get_or_insert_with(|| {
                    let keys = pieces.keys.iter().flatten().chain(kept.iter().flatten());
                    let highest = keys.copied().fold(0.0, f64::max);
                    // What has no key counts as 1: the first piece.
                    let highest = if pieces.places.is_empty() {
                        highest
                    } else {
                        highest.max(1.0)
                    };
                    let key = note
                        .key
                        .filter(|key| *key > highest)
                        .unwrap_or_else(|| key_after(highest, &element.id));
                    key_begun = Some(key);
                    Entrance {
                        at: Some(key),
                        wait: note.wait,
                        with: own.with.filter(|_| note.wait.is_none()),
                        ..own.clone()
                    }
                });
                Entrance {
                    order,
                    ..begun.clone()
                }
            } else if own.at.is_some_and(|key| pieces.has(key))
                && self.scene.committed(&element.id).flatten().is_some()
            {
                // And back on another day, when who left it is not remembered: to its piece
                // if there is one still.
                own
            } else {
                as_piece(pieces.highest())
            };
            // A backdrop brought in is one still, whatever piece it is of.
            let enter = if own_kind == Some(EnterKind::None) && from.get(&element.id).is_none() {
                Entrance {
                    kind: own_kind,
                    ..enter
                }
            } else {
                enter
            };
            given.push((element, enter));
        }
        // Written with the stroke, so that one undo takes both away. What somebody else
        // holds is theirs to write, and is of the first piece until they let go of it.
        let before = pieces
            .places
            .iter()
            .zip(kept.iter().flatten())
            .filter(|(place, _)| key_begun.is_some() && !self.is_held(&place.element.id))
            .map(|(place, key)| {
                let own = place.element.enter.clone().unwrap_or_default();
                let at = Some(*key);
                (place.element, Entrance { at, ..own })
            });
        let changed = given
            .into_iter()
            .chain(before)
            .map(|(element, enter)| (element, stored(enter, scene)))
            .filter(|(element, enter)| *enter != element.enter)
            .map(|(element, enter)| (element.id.clone(), enter))
            .collect();
        if key_begun.is_some() {
            let notes = self.piece_notes.get_mut(frame);
            if let Some(note) = notes.into_iter().flatten().rev().find(|note| !note.undone) {
                note.key = key_begun;
            }
        }
        changed
    }

    /// A step was taken: what was asked for before an undo is not come back to.
    pub(super) fn drop_undone_notes(&mut self) {
        for notes in self.piece_notes.values_mut() {
            notes.retain(|note| !note.undone);
        }
    }

    /// The step `seq` was undone: she is back before what she pressed on it. Redo comes to
    /// the press by itself ([`Self::press_again`]).
    pub(super) fn step_undone(&mut self, seq: u64) {
        for note in self.piece_notes.values_mut().flatten() {
            note.undone |= note.pressed_on == seq;
        }
    }

    /// Undo, with a press of Next piece the last thing she did — nothing is in the piece, and
    /// nothing was done since — takes the press back and nothing else: whether there was one.
    /// A press writes nothing, and undo went past it to the line she had drawn before.
    pub(super) fn take_back_press(&mut self) -> bool {
        let on = self.history.current().seq;
        let pressed: Vec<String> = self
            .piece_notes
            .iter()
            .filter(|(_, notes)| {
                notes
                    .iter()
                    .any(|note| note.pressed_on == on && !note.undone)
            })
            .map(|(frame, _)| frame.clone())
            .filter(|frame| {
                let pieces = self.pieces_of(frame, &HashSet::new());
                self.piece_asked(frame, &pieces)
                    .is_some_and(|note| note.pressed_on == on)
            })
            .collect();
        self.set_pressed(&pressed, on, true)
    }

    /// Redo, where a press was taken back: it is pressed again. Whether there was one.
    pub(super) fn press_again(&mut self) -> bool {
        let on = self.history.current().seq;
        let undone: Vec<String> = self
            .piece_notes
            .iter()
            .filter(|(_, notes)| {
                notes
                    .iter()
                    .any(|note| note.pressed_on == on && note.undone)
            })
            .map(|(frame, _)| frame.clone())
            .collect();
        self.set_pressed(&undone, on, false)
    }

    /// Marks what was pressed in `frames` on the step `on` as taken back or not, and says so:
    /// nothing on the board shows it.
    fn set_pressed(&mut self, frames: &[String], on: u64, undone: bool) -> bool {
        for frame in frames {
            for note in self.piece_notes.get_mut(frame).into_iter().flatten() {
                if note.pressed_on == on {
                    note.undone = undone;
                }
            }
        }
        if frames.is_empty() {
            return false;
        }
        self.touch_style();
        self.events.notice = Some(if undone {
            super::Notice::PieceTakenBack
        } else {
            super::Notice::PieceAskedAgain
        });
        true
    }

    /// `selected` and everything that arrives with it: in a scene with pieces, how one thing
    /// enters is how its piece does, and is written on all of it. What is there from the
    /// start goes with what else of its piece is, and never with what is drawn over it.
    /// The selection as it is where no scene has pieces.
    pub(super) fn with_their_pieces(&self, selected: Vec<&DrawElement>) -> Vec<DrawElement> {
        let mut seen: HashSet<&str> = selected.iter().map(|el| el.id.as_str()).collect();
        let mut mates: Vec<DrawElement> = Vec::new();
        for (pieces, taken) in self.scenes_of(&selected) {
            for mate in &pieces.places {
                let taken = taken.contains(&(mate.key, mate.there));
                if taken && !self.is_held(&mate.element.id) && seen.insert(&mate.element.id) {
                    mates.push(mate.element.clone());
                }
            }
        }
        selected.into_iter().cloned().chain(mates).collect()
    }

    /// Who says how each of `selected` enters, by id, where that is not itself: in a scene
    /// with pieces, the first of its piece, which is what is played.
    pub(super) fn who_speaks(&self, selected: &[&DrawElement]) -> HashMap<String, Entrance> {
        let mut says = HashMap::new();
        for (pieces, taken) in self.scenes_of(selected) {
            let mut speakers: Vec<(Together, Entrance)> = Vec::new();
            for place in &pieces.places {
                let piece = (place.key, place.there);
                if !taken.contains(&piece) {
                    continue;
                }
                if !speakers.iter().any(|(of, _)| *of == piece) {
                    speakers.push((piece, place.element.enter.clone().unwrap_or_default()));
                }
                if let Some((_, enter)) = speakers.iter().find(|(of, _)| *of == piece) {
                    says.insert(place.element.id.clone(), enter.clone());
                }
            }
        }
        says
    }

    /// Each scene with pieces that something of `selected` is in, and which pieces those
    /// are: their keys, and whether they are there from the start.
    fn scenes_of(&self, selected: &[&DrawElement]) -> Vec<(Pieces<'_>, Vec<Together>)> {
        let mut ids: HashMap<&str, HashSet<&str>> = HashMap::new();
        for element in selected {
            if let Some(frame) = element.frame_id.as_deref() {
                ids.entry(frame).or_default().insert(&element.id);
            }
        }
        ids.into_iter()
            .map(|(frame, ids)| (self.pieces_of(frame, &HashSet::new()), ids))
            .filter(|(pieces, _)| pieces.cut())
            .map(|(pieces, ids)| {
                let mut taken: Vec<Together> = Vec::new();
                for place in &pieces.places {
                    let piece = (place.key, place.there);
                    if ids.contains(place.element.id.as_str()) && !taken.contains(&piece) {
                        taken.push(piece);
                    }
                }
                (pieces, taken)
            })
            .collect()
    }
}

/// `element` with `enter`, or `None` when that is what it says already.
fn with_entrance(element: &DrawElement, enter: Option<Entrance>) -> Option<DrawElement> {
    (enter != element.enter).then(|| {
        let mut patched = element.clone();
        patched.enter = enter;
        patched
    })
}
