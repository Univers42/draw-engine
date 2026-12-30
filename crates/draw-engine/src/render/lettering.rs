//! What a text is painted as: which font its letters are set in, how wide and how heavy
//! they are drawn, and where each line — or each letter of a spaced one — goes.
//!
//! One plan, carried out by the canvas (`wasm/paint.rs` › `paint_text`) and written down by
//! the SVG (`export/svg.rs` › `text_svg`), so a file cannot set a text another way than the
//! board does. None of the weight, the spacing and the width is handed to a browser to
//! interpret: Safari before 18.4 has no letter spacing on a canvas, and every browser makes
//! its own bold of a face that has none (`docs/reference/text.md`).

use crate::scene::element::{resolved_text_align, DrawElement, TextAlign};
use crate::text::layout::{setting_of, thickening_of, unit_of};
use crate::text::{FontKey, Measure};

/// A text, ready to be put down.
///
/// Every length is in units of the font **as it is shaped** ([`crate::text::font::shaped`]):
/// the painter scales by `by` first, and by `squeeze` across.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPlan<'a> {
    pub font: FontKey,
    /// The font the text stands for is this many times the one it is shaped in.
    pub by: f64,
    /// How wide the letters are drawn, 1 as the face has them.
    pub squeeze: f64,
    /// The width of the stroke laid round every letter, in the text's own colour, for a
    /// weight the face has not got; 0 for none.
    pub thickening: f64,
    /// Which end of a line its `x` is. A spaced line is placed from its left, whichever
    /// way the text is aligned: each letter is a run of its own. So is one still being
    /// written in.
    pub align: TextAlign,
    pub lines: Vec<PlannedLine<'a>>,
}

/// One line of a [`TextPlan`].
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedLine<'a> {
    /// The baseline ([`super::text_line_placement`]).
    pub y: f64,
    /// What is written, and where: the whole line at its anchor, or a spaced line letter
    /// by letter.
    pub runs: Vec<(f64, &'a str)>,
}

/// How to put down `shown` of `element`'s text: all of it, or what is there of it while its
/// scene is played — a beginning of it, letter by letter or line by line.
pub fn text_plan<'a>(element: &DrawElement, shown: &'a str, measure: &Measure) -> TextPlan<'a> {
    let set = setting_of(element);
    let (font, by) = crate::text::font::shaped(set.font, unit_of(element));
    let squeeze = set.squeeze;
    let align = resolved_text_align(element);
    let anchor = super::text_anchor_x(align, element.width) / (by * squeeze);
    let (first, line_height) = super::text_line_placement(element);
    let spaced = font.spacing() != 0.0;
    // A line under way is placed as the whole one is: its letters come in where they will
    // stand, as the scene's own file has them (`export/scene_svg.rs`), and writing it
    // measures nothing that laying it out had not. A plain line that is begun is so placed
    // from its left; what runs right to left is held at the end it begins at, as at rest.
    let text = element.text.as_deref().unwrap_or("");
    let begun = !spaced
        && align != TextAlign::Left
        && shown.len() < text.len()
        && crate::text::takes_spacing(text);
    let mut whole = text.split('\n');
    let lines = shown
        .split('\n')
        .enumerate()
        .map(|(index, line)| {
            let y = (index as f64 * line_height + first) / by;
            let whole = whole.next().unwrap_or(line);
            let whole = if whole.starts_with(line) { whole } else { line };
            if !spaced {
                let x = if begun {
                    anchor - super::text_anchor_x(align, measure.advance(whole, font))
                } else {
                    anchor
                };
                return PlannedLine {
                    y,
                    runs: vec![(x, line)],
                };
            }
            let set = measure
                .cache
                .spaced_line(font, whole, &|run| (measure.line_width)(run, font));
            let start = anchor - super::text_anchor_x(align, set.width);
            let runs = set
                .letters
                .iter()
                .filter(|(from, _, _)| *from < line.len())
                .map(|&(from, to, x)| (start + x, &line[from..to.min(line.len())]))
                .collect();
            PlannedLine { y, runs }
        })
        .collect();
    TextPlan {
        font,
        by,
        squeeze,
        thickening: thickening_of(element) * font.size(),
        align: if spaced || begun {
            TextAlign::Left
        } else {
            align
        },
        lines,
    }
}

/// One line of a text as a pen writes it, in the units of the text's own box: where the
/// nib is as each letter of it is done.
#[derive(Clone, Debug, PartialEq)]
pub struct WrittenLine {
    /// What the letters stand on.
    pub base: f64,
    /// Where the first letter begins.
    pub left: f64,
    /// Where each character ends, the space after it left out.
    pub ends: Vec<f64>,
}

/// Where the letters of `element`'s text are put down, line by line: read off its
/// [`text_plan`], so that a pen is under the letter that comes in however the text is
/// aligned, spaced or widened. Left to right: what runs the other way is not followed.
pub fn written_lines(element: &DrawElement, measure: &Measure) -> Vec<WrittenLine> {
    let text = element.text.as_deref().unwrap_or("");
    let plan = text_plan(element, text, measure);
    let across = plan.by * plan.squeeze;
    // A text from before families is placed by the top of its line.
    let drop = if crate::scene::resolved_font_family(element).is_some() {
        0.0
    } else {
        crate::text::layout::font_size_of(element) * 0.8
    };
    plan.lines
        .iter()
        .map(|line| {
            let mut left = None;
            let mut ends = Vec::new();
            for &(x, run) in &line.runs {
                let from = x - super::text_anchor_x(plan.align, measure.advance(run, plan.font));
                left.get_or_insert(from * across);
                ends.extend(run.char_indices().map(|(at, letter)| {
                    let so_far = &run[..at + letter.len_utf8()];
                    (from + (measure.line_width)(so_far, plan.font)) * across
                }));
            }
            WrittenLine {
                base: line.y * plan.by + drop,
                left: left.unwrap_or(0.0),
                ends,
            }
        })
        .collect()
}
