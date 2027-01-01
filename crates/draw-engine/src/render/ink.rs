//! The colour a stored element colour is drawn in.
//!
//! [`ink_under`] is the one decision. [`DrawTheme::ink`] asks it for a theme, and
//! [`InkMemo`] asks it once per distinct colour instead of once per element per frame,
//! for the painter — so the canvas, an export and the text editor cannot disagree.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::render::DrawTheme;

/// How many kept colours are read. A longer list is cut here, not refused.
pub const KEEP_LIMIT: usize = 64;

/// What `color` is drawn in: itself, or — when the theme `asked` and does not `keep` it —
/// itself through [`crate::export::dark_mode_filter`].
///
/// Caveat: a kept colour is matched as a whole string, ASCII case aside, so `rgb(248, 249,
/// 250)` is not the kept `#f8f9fa` and is filtered. A colour someone picked on purpose that
/// happens to be kept is drawn as stored too: the list cannot tell a choice from a legacy.
/// A colour the filter cannot read (a CSS name) is drawn as stored.
pub fn ink_under<'a>(asked: bool, keep: &[String], color: &'a str) -> Cow<'a, str> {
    let stored = !asked
        || keep
            .iter()
            .take(KEEP_LIMIT)
            .any(|kept| kept.eq_ignore_ascii_case(color));
    if stored {
        Cow::Borrowed(color)
    } else {
        Cow::Owned(crate::export::dark_mode_filter(color))
    }
}

/// How many distinct stored colours are remembered before the memo starts over.
pub const MEMO_LIMIT: usize = 1024;

/// What each stored colour is drawn in under the theme last followed.
///
/// Caveat: bounded by starting over, not by evicting the oldest. A scene with more than
/// [`MEMO_LIMIT`] distinct colours works every one of them out again each time the limit
/// is reached, so such a scene pays the filter more than once per colour. The answers
/// stay right; only the saving is lost.
#[derive(Debug, Default)]
pub struct InkMemo {
    asked: bool,
    keep: Vec<String>,
    index: HashMap<String, usize>,
    drawn: Vec<String>,
    computed: u64,
}

impl InkMemo {
    /// Answers for `theme` from now on, forgetting what another theme's answers were.
    pub fn follow(&mut self, theme: &DrawTheme) {
        if self.asked == theme.dark_ink && self.keep == theme.dark_ink_keep {
            return;
        }
        self.asked = theme.dark_ink;
        self.keep.clone_from(&theme.dark_ink_keep);
        self.forget();
    }

    /// Answers every colour with itself from now on.
    pub fn stored(&mut self) {
        if self.asked {
            self.asked = false;
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.index.clear();
        self.drawn.clear();
    }

    /// The colour `color` is drawn in.
    pub fn drawn<'a>(&'a mut self, color: &'a str) -> &'a str {
        if !self.asked {
            return color;
        }
        let at = match self.index.get(color) {
            Some(at) => *at,
            None => self.work_out(color),
        };
        &self.drawn[at]
    }

    fn work_out(&mut self, color: &str) -> usize {
        if self.drawn.len() >= MEMO_LIMIT {
            self.forget();
        }
        self.drawn
            .push(ink_under(true, &self.keep, color).into_owned());
        self.computed += 1;
        let at = self.drawn.len() - 1;
        self.index.insert(color.to_string(), at);
        at
    }

    /// How many colours are remembered.
    pub fn len(&self) -> usize {
        self.drawn.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.drawn.is_empty()
    }

    /// How many times a colour was worked out rather than remembered.
    pub fn computed(&self) -> u64 {
        self.computed
    }
}

/// Sets a canvas style: `value` of `color` when it is not the one `held` — what the context
/// is known to have — and `None` when there is nothing to set.
///
/// The comparison comes first. `value` turns a string into one of the page's, which the
/// painter did for every colour of every element it painted, the ones already set too: tens
/// of thousands of look-ups in a repaint of a large board, to find that nothing changes.
pub fn restyle<V>(
    held: &mut Option<String>,
    color: &str,
    value: impl FnOnce(&str) -> V,
) -> Option<V> {
    match held {
        Some(held) if held == color => return None,
        // In the string there is: the fills of a coloured drawing change at every element.
        Some(held) => {
            held.clear();
            held.push_str(color);
        }
        None => *held = Some(color.to_string()),
    }
    Some(value(color))
}

/// What a picture is painted for: the board as it is looked at, or something that is kept
/// or sent — an export, the gallery's picture, a colour picked off the board, a film.
///
/// **It is part of what a kept picture is** ([`crate::PaintView::painted_for`],
/// `render/scroll.rs` › `chrome_digest`, `still_digest`): a film is painted out of the layers
/// the board keeps, and a board at the film's size, camera and moment once handed it the
/// picture without its clear strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintedFor {
    Board,
    File,
}

/// Whether a stroke in `color` is painted at all.
///
/// A line in no colour paints nothing, and costs what any line does. An element with no
/// outline has one all the same, stored as `transparent`: on a board of filled shapes that
/// was 9,000 strokes a repaint. So the board leaves them out.
///
/// **A file does not.** WebKit rounds what is under such a stroke, now and then, by 1 or 2 of
/// 255, and a picture that is kept or sent is the one it always was, value for value.
///
/// **The one place this is decided**, for every element's line on every canvas.
///
/// Caveat: `color` is read by [`crate::scene::is_transparent`], so a clear colour written
/// another way — `rgba(0, 0, 0, 0)` — is stroked on the board too.
pub fn stroke_is_painted(color: &str, picture: PaintedFor) -> bool {
    picture == PaintedFor::File || !crate::scene::is_transparent(color)
}
