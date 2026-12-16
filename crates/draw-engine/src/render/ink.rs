//! The colour a stored element colour is drawn in, remembered per colour.
//!
//! [`DrawTheme::ink`] is the decision; this is the same decision made once per distinct
//! colour instead of once per element per frame, for the painter.

use std::collections::HashMap;

use crate::render::DrawTheme;

/// How many distinct stored colours are remembered before the memo starts over.
pub const MEMO_LIMIT: usize = 1024;

/// What each stored colour is drawn in under the theme last followed.
#[derive(Debug, Default)]
pub struct InkMemo {
    asked: bool,
    keep: Vec<String>,
    index: HashMap<String, usize>,
    drawn: Vec<String>,
    computed: u64,
}

impl InkMemo {
    /// Answers for `theme` from now on.
    pub fn follow(&mut self, _theme: &DrawTheme) {}

    /// The colour `color` is drawn in.
    pub fn drawn<'a>(&'a mut self, color: &'a str) -> &'a str {
        color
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
