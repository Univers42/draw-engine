//! What wrapping needs from a font, and the caches in front of it.
//!
//! In the browser every measure is a `measureText` round trip across the wasm boundary,
//! so what is measured twice should be measured once: char widths per font, as the oracle
//! caches them (`textMeasurements.ts@1118751f:179-208`), and whole wrapped hard lines, so that a
//! keystroke re-wraps the line it touched and looks the others up.
//!
//! Only single chars are summed from the cache. Anything longer is measured whole, kerning
//! included, exactly where the oracle does — a token-sum cache would be faster and would
//! break lines where the oracle does not (the `kern` fixtures fail it).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::wrap::{self, WrappedLine};

/// A font's measurements, as the canvas reports them.
pub trait TextMetrics {
    /// The advance width of `line` (never holding `\n`), kerning included:
    /// `measureText(line).width`.
    fn line_width(&self, line: &str) -> f64;

    /// The advance width of `c` measured alone — never kerned against a neighbour
    /// (`charWidth.calculate`).
    fn char_width(&self, c: char) -> f64 {
        self.line_width(c.encode_utf8(&mut [0; 4]))
    }
}

/// Which font a width belongs to: a family id, a size, the weight the face is asked for
/// and the space between its letters.
///
/// Family ids are Excalidraw's (`FONT_FAMILY`, 1 Virgil … 9 Liberation Sans), with
/// [`FontKey::LEGACY`] for the system stack text has been drawn with until now.
///
/// A text's is made in one place, [`super::layout::font_of`], and taken to another size
/// with [`FontKey::at_size`]: built again from a family and a size, it would lose the
/// weight and the spacing, and the box would be measured in another font than the one
/// drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontKey {
    family: u8,
    /// The weight asked of a face that has several; 0 is the face's own, asked for by
    /// saying nothing. What a face has not got is not here: it is drawn as a stroke and
    /// changes no width ([`super::font::weight_plan`]).
    weight: u16,
    size_bits: u64,
    /// The space after each letter, in em.
    spacing_bits: u64,
}

impl FontKey {
    /// The system font stack (`render::FONT_FAMILY`): no Excalidraw family.
    pub const LEGACY: u8 = 0;

    pub fn new(family: u8, size: f64) -> Self {
        Self {
            family,
            weight: 0,
            size_bits: size.to_bits(),
            spacing_bits: 0.0_f64.to_bits(),
        }
    }

    /// The same font at another size: its weight and its spacing with it.
    pub fn at_size(self, size: f64) -> Self {
        Self {
            size_bits: size.to_bits(),
            ..self
        }
    }

    /// The same font asked for at `weight`; `None` is the face's own.
    pub fn at_weight(self, weight: Option<u16>) -> Self {
        Self {
            weight: weight.unwrap_or(0),
            ..self
        }
    }

    /// The same font with `em` of its size after each letter.
    pub fn spaced(self, em: f64) -> Self {
        // `-0.0` is no spacing too, and has bits of its own.
        let em = if em == 0.0 { 0.0 } else { em };
        Self {
            spacing_bits: em.to_bits(),
            ..self
        }
    }

    pub fn legacy(size: f64) -> Self {
        Self::new(Self::LEGACY, size)
    }

    /// The family id, [`FontKey::LEGACY`] for the system stack.
    pub fn family(self) -> u8 {
        self.family
    }

    pub fn size(self) -> f64 {
        f64::from_bits(self.size_bits)
    }

    /// The weight asked of the face, `None` for its own.
    pub fn weight(self) -> Option<u16> {
        (self.weight != 0).then_some(self.weight)
    }

    /// The space after each letter, in em.
    pub fn spacing(self) -> f64 {
        f64::from_bits(self.spacing_bits)
    }
}

/// The advance of `line` in `font`, from the one its face gives it: `raw`, and one gap
/// after each letter ([`wrap::letters`]). `raw` itself, untouched, with no spacing.
///
/// Every width a layout reads goes through here, so the wrap, the box and where each
/// letter is painted are one number.
pub fn styled_width(raw: f64, line: &str, font: FontKey) -> f64 {
    let gap = font.spacing() * font.size();
    if gap == 0.0 {
        return raw;
    }
    let letters = wrap::letters(line).map_or(0, |letters| letters.len());
    raw + letters as f64 * gap
}

/// A line with space between its letters, as it is painted: each letter by itself, where
/// it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct SpacedLine {
    /// Each letter's bytes in the line, and where it starts from the line's own start.
    pub letters: Vec<(usize, usize, f64)>,
    /// How wide the whole line is, the gap after its last letter with it.
    pub width: f64,
}

impl SpacedLine {
    /// Each letter stands after what comes before it, **measured whole**, so a pair the
    /// face kerns is still kerned, and after that many gaps. A line in a joined script is
    /// one piece and takes no gap, as CSS has it.
    ///
    /// ponytail: a ligature is measured as one and drawn as its letters, so the letter
    /// after it may stand a hair off; no face this engine ships has one in Latin that
    /// changes the width by more.
    fn measured(line: &str, font: FontKey, line_width: &dyn Fn(&str) -> f64) -> Self {
        let width = styled_width(line_width(line), line, font);
        let gap = font.spacing() * font.size();
        let letters = match wrap::letters(line) {
            Some(spans) => spans
                .into_iter()
                .enumerate()
                .map(|(index, (start, end))| {
                    let before = if start == 0 {
                        0.0
                    } else {
                        line_width(&line[..start])
                    };
                    (start, end, before + index as f64 * gap)
                })
                .collect(),
            None => vec![(0, line.len(), 0.0)],
        };
        Self { letters, width }
    }

    /// The width of the first letters of the line, up to byte `end`: where the next one
    /// stands.
    pub fn width_to(&self, end: usize) -> f64 {
        self.letters
            .iter()
            .find(|(start, _, _)| *start >= end)
            .map_or(self.width, |(_, _, x)| *x)
    }
}

/// How many wrapped hard lines the memo holds before it starts over.
///
/// ponytail: cleared wholesale when full rather than evicting the least recently used —
/// a board being typed into re-fills it in one pass; an LRU is the upgrade if profiles
/// ever show it thrashing.
pub const MEMO_LIMIT: usize = 4096;

/// How many bytes of text the memo holds before it starts over: each hard line plus the
/// lines it wrapped to. The entry count alone does not bound it — with a peer watching,
/// every keystroke previews the whole hard line typed so far, and 4,096 of a long
/// paragraph is tens of MB that a wasm memory, which never shrinks, keeps for good.
/// Table and allocator overhead is not counted; [`MEMO_LIMIT`] bounds that.
pub const MEMO_BYTES: usize = 1 << 20;

type Memo = HashMap<(FontKey, u64), HashMap<String, Vec<WrappedLine>>>;

/// The spaced lines worked out so far, by font and then by what they say.
type Spaced = HashMap<FontKey, HashMap<Box<str>, Rc<SpacedLine>>>;

/// Char widths, wrapped hard lines and the widths of laid-out lines, for ONE measurer: a
/// cache outlives no change of the function it caches — [`clear`](Self::clear) it when
/// that changes, or when a font finishes loading and the same string starts measuring
/// differently.
#[derive(Default)]
pub struct MeasureCache {
    chars: RefCell<HashMap<(FontKey, char), f64>>,
    lines: RefCell<Memo>,
    memo_len: Cell<usize>,
    memo_bytes: Cell<usize>,
    /// The widths of lines as laid out — each rendered line of a text, measured whole
    /// for its box (`measureText`, `textMeasurements.ts@1118751f:12-27`). Only final lines go in,
    /// never the candidates the wrapper tries, so it holds what is on the board. Bounded
    /// by [`MEMO_BYTES`] of text like the wrap memo, and cleared wholesale when full.
    widths: RefCell<HashMap<FontKey, HashMap<Box<str>, f64>>>,
    widths_len: Cell<usize>,
    widths_bytes: Cell<usize>,
    /// Where the letters of a spaced line stand ([`SpacedLine`]), for the painter: worked
    /// out the first time the line is drawn, so a frame measures nothing. Bounded by
    /// [`MEMO_BYTES`] of letters, and cleared wholesale when full.
    spaced: RefCell<Spaced>,
    spaced_bytes: Cell<usize>,
}

impl MeasureCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) {
        self.chars.borrow_mut().clear();
        self.lines.borrow_mut().clear();
        self.memo_len.set(0);
        self.memo_bytes.set(0);
        self.widths.borrow_mut().clear();
        self.widths_len.set(0);
        self.widths_bytes.set(0);
        self.spaced.borrow_mut().clear();
        self.spaced_bytes.set(0);
    }

    /// Where the letters of `line` stand in `font`, once and then remembered.
    /// `line_width` is the face's own width of a run, with no spacing in it.
    pub fn spaced_line(
        &self,
        font: FontKey,
        line: &str,
        line_width: &dyn Fn(&str) -> f64,
    ) -> Rc<SpacedLine> {
        let hit = self
            .spaced
            .borrow()
            .get(&font)
            .and_then(|lines| lines.get(line).cloned());
        if let Some(found) = hit {
            return found;
        }
        let made = Rc::new(SpacedLine::measured(line, font, line_width));
        let bytes = line.len() + made.letters.len() * std::mem::size_of::<(usize, usize, f64)>();
        let mut spaced = self.spaced.borrow_mut();
        if self.spaced_bytes.get() + bytes > MEMO_BYTES {
            spaced.clear();
            self.spaced_bytes.set(0);
        }
        spaced
            .entry(font)
            .or_default()
            .insert(Box::from(line), made.clone());
        self.spaced_bytes.set(self.spaced_bytes.get() + bytes);
        made
    }

    /// The width of one laid-out line (never holding `\n`) in `font`, measured whole —
    /// kerning included — once and then remembered, so laying the same text out again
    /// (a drag, a relayout of every label) crosses to the measurer for nothing.
    pub fn line_width(&self, font: FontKey, line: &str, line_width: &dyn Fn(&str) -> f64) -> f64 {
        let hit = self
            .widths
            .borrow()
            .get(&font)
            .and_then(|widths| widths.get(line).copied());
        if let Some(width) = hit {
            return width;
        }
        let width = line_width(line);
        let bytes = line.len() + std::mem::size_of::<(Box<str>, f64)>();
        let mut widths = self.widths.borrow_mut();
        if self.widths_len.get() >= MEMO_LIMIT * 4 || self.widths_bytes.get() + bytes > MEMO_BYTES {
            widths.clear();
            self.widths_len.set(0);
            self.widths_bytes.set(0);
        }
        widths
            .entry(font)
            .or_default()
            .insert(Box::from(line), width);
        self.widths_len.set(self.widths_len.get() + 1);
        self.widths_bytes.set(self.widths_bytes.get() + bytes);
        width
    }

    /// `line_width` for `font`, with char widths cached per full char. The oracle keys its
    /// cache by the first UTF-16 unit (`textMeasurements.ts@1118751f:183`), so astral chars
    /// sharing a high surrogate share one width there; here each char has its own.
    pub fn metrics<'a>(
        &'a self,
        font: FontKey,
        line_width: &'a dyn Fn(&str) -> f64,
    ) -> CachedMetrics<'a> {
        CachedMetrics {
            cache: self,
            font,
            line_width,
        }
    }

    /// [`wrap::wrap_text`] through the memo. A hard line found there is joined straight
    /// out of it, not copied line by line first: laying out a board of labels is mostly
    /// hits.
    pub fn wrap_text(
        &self,
        text: &str,
        max_width: f64,
        font: FontKey,
        line_width: &dyn Fn(&str) -> f64,
    ) -> String {
        // An invalid width keeps the hard lines (`wrap::wrap_lines`): the text as is.
        if !(max_width.is_finite() && max_width >= 0.0) {
            return text.to_owned();
        }
        let key = (font, max_width.to_bits());
        let metrics = self.metrics(font, line_width);
        let mut out = String::with_capacity(text.len() + 8);
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let hit = self
                .lines
                .borrow()
                .get(&key)
                .and_then(|lines| lines.get(line))
                .map(|wrapped| wrap::push_joined(&mut out, wrapped))
                .is_some();
            if !hit {
                let wrapped = wrap::wrap_hard_line(line, max_width, &metrics);
                self.remember(key, line, &wrapped);
                wrap::push_joined(&mut out, &wrapped);
            }
        }
        out
    }

    fn remember(&self, key: (FontKey, u64), line: &str, wrapped: &[WrappedLine]) {
        let bytes = line.len()
            + wrapped
                .iter()
                .map(|w| w.text.len() + std::mem::size_of::<WrappedLine>())
                .sum::<usize>();
        let mut lines = self.lines.borrow_mut();
        if self.memo_len.get() >= MEMO_LIMIT || self.memo_bytes.get() + bytes > MEMO_BYTES {
            lines.clear();
            self.memo_len.set(0);
            self.memo_bytes.set(0);
        }
        lines
            .entry(key)
            .or_default()
            .insert(line.to_string(), wrapped.to_vec());
        self.memo_len.set(self.memo_len.get() + 1);
        self.memo_bytes.set(self.memo_bytes.get() + bytes);
    }
}

/// [`MeasureCache::metrics`]: a measurer with its char widths cached.
pub struct CachedMetrics<'a> {
    cache: &'a MeasureCache,
    font: FontKey,
    line_width: &'a dyn Fn(&str) -> f64,
}

impl TextMetrics for CachedMetrics<'_> {
    fn line_width(&self, line: &str) -> f64 {
        (self.line_width)(line)
    }

    fn char_width(&self, c: char) -> f64 {
        let key = (self.font, c);
        if let Some(&width) = self.cache.chars.borrow().get(&key) {
            return width;
        }
        let width = (self.line_width)(c.encode_utf8(&mut [0; 4]));
        self.cache.chars.borrow_mut().insert(key, width);
        width
    }
}
