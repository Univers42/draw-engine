//! The font families a text can be drawn in: what CSS names them, and the metrics its
//! lines are placed with.
//!
//! One table, read by the measurer, the painter, the SVG exporter and the editor, so a
//! text is measured in the face it is drawn in. The ids, names and fallbacks are
//! Excalidraw's `FONT_FAMILY` / `getFontFamilyFallbacks`
//! (`packages/common/src/constants.ts@1118751f:137-194`), the metrics its `FONT_METADATA`
//! (`packages/common/src/font-metadata.ts@1118751f:35-134`).
//!
//! Two families are not the oracle's, which ships no condensed face: Oswald (60) and League
//! Gothic (61), a fresh design of 2026-12-29. Their ids are taken from the top of the range
//! the contract stores (`MAX_FONT_FAMILY`, 64), so the oracle's next id never meets them;
//! their metrics are read from the files themselves (`assets/fonts/LICENSES.md`).
//!
//! A text with no family — every text saved before families existed — is drawn with
//! [`LEGACY_CSS`], the system stack it always was.

use super::FontKey;

/// One family: its id, its CSS stack (name first, then the oracle's fallbacks) and the
/// head/hhea metrics its baseline is placed with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    pub id: u8,
    pub css: &'static str,
    /// Unitless, the family's default line height (`getLineHeight`).
    pub line_height: f64,
    pub units_per_em: f64,
    pub ascender: f64,
    pub descender: f64,
    /// The weight its file is drawn at when none is asked for (`OS/2.usWeightClass`).
    pub own_weight: u16,
    /// The lightest and the heaviest it can be asked for, for a face whose file holds a
    /// range of them; `None` for one with a single weight.
    pub weights: Option<(u16, u16)>,
}

/// Excalifont, the family new text is written in (`DEFAULT_FONT_FAMILY`,
/// `constants.ts@1118751f:265`).
pub const DEFAULT_FONT_FAMILY: u8 = 5;

/// The system stack text was drawn with before families existed.
pub const LEGACY_CSS: &str = "system-ui, -apple-system, Segoe UI, Roboto, sans-serif";

/// Every family the engine draws with. Id 4 is unused, as in the oracle; 10 (Assistant)
/// is the oracle's UI font, never a text's. 60 and 61 are this project's own.
pub const FAMILIES: [Family; 10] = [
    Family {
        id: 1,
        css: "Virgil, sans-serif, Segoe UI Emoji",
        line_height: 1.25,
        units_per_em: 1000.0,
        ascender: 886.0,
        descender: -374.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 2,
        css: "Helvetica, sans-serif, Segoe UI Emoji",
        line_height: 1.15,
        units_per_em: 2048.0,
        ascender: 1577.0,
        descender: -471.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 3,
        css: "Cascadia, monospace, Segoe UI Emoji",
        line_height: 1.2,
        units_per_em: 2048.0,
        ascender: 1900.0,
        descender: -480.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 5,
        css: "Excalifont, Xiaolai, sans-serif, Segoe UI Emoji",
        line_height: 1.25,
        units_per_em: 1000.0,
        ascender: 886.0,
        descender: -374.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 6,
        css: "Nunito, sans-serif, Segoe UI Emoji",
        line_height: 1.25,
        units_per_em: 1000.0,
        ascender: 1011.0,
        descender: -353.0,
        own_weight: 500,
        weights: None,
    },
    Family {
        id: 7,
        css: "Lilita One, sans-serif, Segoe UI Emoji",
        line_height: 1.15,
        units_per_em: 1000.0,
        ascender: 923.0,
        descender: -220.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 8,
        css: "Comic Shanns, monospace, Segoe UI Emoji",
        line_height: 1.25,
        units_per_em: 1000.0,
        ascender: 750.0,
        descender: -250.0,
        own_weight: 400,
        weights: None,
    },
    Family {
        id: 9,
        css: "Liberation Sans, sans-serif, Segoe UI Emoji",
        line_height: 1.15,
        units_per_em: 2048.0,
        ascender: 1854.0,
        descender: -434.0,
        own_weight: 400,
        weights: None,
    },
    // Oswald, "Version 4.103": `head.unitsPerEm` 1000, `hhea` 1193 / -289. Its line height
    // is its own ascent and descent, 1,482 / 1,000, to two places: at the 1.25 the
    // hand-drawn faces use, its accents would stand 0.12 em outside the line box
    // (`vertical_offset`). One variable file per shard, `wght` 200 to 700, drawn at 400
    // unless a text asks for another (`weight_plan`).
    Family {
        id: 60,
        css: "Oswald, sans-serif, Segoe UI Emoji",
        line_height: 1.48,
        units_per_em: 1000.0,
        ascender: 1193.0,
        descender: -289.0,
        own_weight: 400,
        weights: Some((200, 700)),
    },
    // League Gothic, "Version 2.001": `head.unitsPerEm` 2000, `hhea` 1935 / -465, so
    // 2,400 / 2,000. The name is a Reserved Font Name and goes in whole.
    Family {
        id: 61,
        css: "League Gothic, sans-serif, Segoe UI Emoji",
        line_height: 1.2,
        units_per_em: 2000.0,
        ascender: 1935.0,
        descender: -465.0,
        own_weight: 400,
        weights: None,
    },
];

/// The family with this id, if the engine draws with it.
pub fn family(id: u8) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.id == id)
}

/// The CSS `font-family` value for a resolved family — `None` is the legacy stack.
pub fn css_stack(family_id: Option<u8>) -> &'static str {
    family_id
        .and_then(family)
        .map_or(LEGACY_CSS, |family| family.css)
}

/// The Canvas2D / CSS `font` shorthand for a measured font (`getFontString`,
/// `packages/common/src/utils.ts@1118751f:141-147`), the weight first when the face is
/// asked for one it has. Nothing is said for one it has not: a browser told `700` of a
/// face with a single weight makes a bold of its own, and each makes a different one.
pub fn font_string(font: FontKey) -> String {
    let family = (font.family() != FontKey::LEGACY).then_some(font.family());
    let weight = font
        .weight()
        .map_or(String::new(), |weight| format!("{weight} "));
    format!("{weight}{}px {}", font.size(), css_stack(family))
}

/// The weights a text may carry, the contract's (`fontWeight`): by the hundred.
pub const FONT_WEIGHTS: std::ops::RangeInclusive<u16> = 100..=900;

/// The weight a text with no family is drawn at: the system stack's normal.
const LEGACY_WEIGHT: u16 = 400;

/// How much wider a hundred of weight makes a stroke of the letters, in em.
///
/// Read off a face that has both (2026-12-29, by pixel count): Oswald's own 700 has 1.50
/// times the ink of its 400, and its 400 with a stroke of 0.04 em round it has 1.43 times,
/// with 0.05 em 1.54.
///
/// ponytail: one constant for every face, and a thickened letter keeps its advance where a
/// real bold is a little wider. Letter spacing is the knob for that.
const THICKEN_EM: f64 = 0.015;

/// How a face is drawn at a weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightPlan {
    /// What the face is asked for, when that is not what it gives unasked.
    pub ask: Option<u16>,
    /// The width of the stroke laid round the letters for what the face cannot give, in
    /// em; 0 for none.
    pub thicken: f64,
}

/// The weight a family is drawn at when nothing is asked, and the lightest it goes: its
/// own, for a face with one weight — nothing can be taken off a letter.
pub fn own_and_lightest(family_id: Option<u8>) -> (u16, u16) {
    family_id
        .and_then(family)
        .map_or((LEGACY_WEIGHT, LEGACY_WEIGHT), |face| {
            (
                face.own_weight,
                face.weights
                    .map_or(face.own_weight, |(lightest, _)| lightest),
            )
        })
}

/// How `family_id` is drawn at `weight` (`None` is its own): the weight itself where the
/// face has it, a stroke round the letters where it has not, and both past the heaviest a
/// range holds. Lighter than the lightest is the lightest.
pub fn weight_plan(family_id: Option<u8>, weight: Option<u16>) -> WeightPlan {
    let (own, lightest) = own_and_lightest(family_id);
    let weight = weight.unwrap_or(own).max(lightest);
    let heaviest = family_id
        .and_then(family)
        .and_then(|face| face.weights)
        .map_or(own, |(_, heaviest)| heaviest);
    let real = weight.min(heaviest);
    WeightPlan {
        ask: (real != own).then_some(real),
        thicken: f64::from(weight - real) / 100.0 * THICKEN_EM,
    }
}

/// The sizes a browser shapes a font at faithfully: what an element's size could be before
/// the zoom went past the oracle's (`packages/contract/src/element.ts`, `fontSize`).
const SHAPED_SIZES: std::ops::RangeInclusive<f64> = 1.0..=1000.0;
/// The size a font out of that range is shaped at instead.
const SHAPING_SIZE: f64 = 100.0;

/// The font a text is shaped in — measured, and painted — and what the result is scaled
/// by: `font` as the font it stands for at 100% (`size_scale`).
///
/// A font's advances are proportional to its size, and a browser's are not once the size
/// is out of its reach: a canvas asked for a fifth of a pixel — a text typed at 10,000% —
/// answers a measure with nothing and paints every glyph on the same spot. So the size
/// set is the one the text has at 100%, and the scale does the rest; a text with no scale
/// that is out of reach all the same is set at [`SHAPING_SIZE`]. A font in reach with no
/// scale comes back as it is, with 1: everything before depth, measured as it always was.
pub fn shaped(font: FontKey, size_scale: f64) -> (FontKey, f64) {
    let scale = if size_scale.is_finite() && size_scale > 0.0 {
        size_scale
    } else {
        1.0
    };
    let unit = font.size() / scale;
    if !unit.is_finite() || unit <= 0.0 {
        return (font, 1.0);
    }
    if SHAPED_SIZES.contains(&unit) {
        // Not divided and multiplied back when there is nothing to do.
        return if scale == 1.0 {
            (font, 1.0)
        } else {
            (font.at_size(unit), scale)
        };
    }
    (font.at_size(SHAPING_SIZE), font.size() / SHAPING_SIZE)
}

/// Where the first line's alphabetic baseline sits below the top of its line box
/// (`getVerticalOffset`, `font-metadata.ts@1118751f:155-170`): half the line gap above
/// the ascender. A family the table does not hold is placed with Excalifont's metrics,
/// as the oracle does.
pub fn vertical_offset(family_id: u8, font_size: f64, line_height_px: f64) -> f64 {
    let metrics = family(family_id)
        .or_else(|| family(DEFAULT_FONT_FAMILY))
        .copied()
        .unwrap_or(FAMILIES[3]);
    let em = font_size / metrics.units_per_em;
    let line_gap = (line_height_px - em * metrics.ascender + em * metrics.descender) / 2.0;
    em * metrics.ascender + line_gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_excalifont_and_every_id_is_known_once() {
        assert_eq!(family(DEFAULT_FONT_FAMILY).map(|f| f.id), Some(5));
        for (i, a) in FAMILIES.iter().enumerate() {
            assert!(FAMILIES[i + 1..].iter().all(|b| b.id != a.id));
        }
    }

    #[test]
    fn the_baseline_is_the_oracles() {
        // Excalifont at 20px, line height 1.25: em 0.02, ascent 17.72, descent 7.48,
        // gap (25 - 17.72 - 7.48) / 2 = -0.1 → 17.62.
        assert!((vertical_offset(5, 20.0, 25.0) - 17.62).abs() < 1e-9);
        // An unknown family falls back to Excalifont's metrics.
        assert_eq!(
            vertical_offset(42, 20.0, 25.0),
            vertical_offset(5, 20.0, 25.0)
        );
    }

    /// The two condensed faces are placed by their own files' metrics, and each one's line
    /// height is the one its file asks for: ascender less descender, over the units per em.
    #[test]
    fn a_condensed_faces_line_box_holds_its_own_ascent_and_descent() {
        // League Gothic at 20px, line height 1.2: em 0.01, ascent 19.35, descent 4.65,
        // gap (24 - 19.35 - 4.65) / 2 = 0 → 19.35.
        assert!((vertical_offset(61, 20.0, 24.0) - 19.35).abs() < 1e-9);
        // Oswald at 20px, line height 1.48: em 0.02, ascent 23.86, descent 5.78,
        // gap (29.6 - 23.86 - 5.78) / 2 = -0.02 → 23.84.
        assert!((vertical_offset(60, 20.0, 29.6) - 23.84).abs() < 1e-9);
        for id in [60, 61] {
            let face = family(id).unwrap_or_else(|| panic!("family {id} is not in the table"));
            let its_own = (face.ascender - face.descender) / face.units_per_em;
            assert!(
                (face.line_height - its_own).abs() < 0.005,
                "family {id}: {} for a face that asks for {its_own}",
                face.line_height
            );
        }
    }

    #[test]
    fn a_weight_is_asked_of_a_face_that_has_it_and_drawn_round_one_that_has_not() {
        let plan = |family, weight| {
            let plan = weight_plan(family, weight);
            (plan.ask, (plan.thicken * 1e6).round() / 1e6)
        };
        assert_eq!(plan(Some(60), None), (None, 0.0));
        assert_eq!(plan(Some(60), Some(400)), (None, 0.0), "its own, unasked");
        assert_eq!(plan(Some(60), Some(700)), (Some(700), 0.0));
        assert_eq!(plan(Some(60), Some(200)), (Some(200), 0.0));
        assert_eq!(plan(Some(60), Some(100)), (Some(200), 0.0));
        assert_eq!(plan(Some(60), Some(900)), (Some(700), 0.03));
        assert_eq!(plan(Some(6), Some(800)), (None, 0.045));
        assert_eq!(plan(Some(6), Some(300)), (None, 0.0));
        assert_eq!(plan(None, Some(700)), (None, 0.045), "the system stack");
    }

    /// Taken to a size the browser shapes, a font keeps what else it is.
    #[test]
    fn a_shaped_font_keeps_its_weight_and_its_spacing() {
        for (size, scale) in [(80.0, 4.0), (0.0002, 1.0), (5e6, 1.0)] {
            let font = FontKey::new(60, size).at_weight(Some(700)).spaced(0.1);
            let (shaped, by) = shaped(font, scale);
            assert_eq!(shaped.weight(), Some(700));
            assert_eq!(shaped.spacing(), 0.1);
            assert!((shaped.size() * by - size).abs() <= size * 1e-12);
        }
    }

    #[test]
    fn a_font_string_names_the_stack() {
        assert_eq!(
            font_string(FontKey::new(5, 20.0)),
            "20px Excalifont, Xiaolai, sans-serif, Segoe UI Emoji"
        );
        // A name with a space goes in as it is, as Lilita One's does: the canvas reads an
        // unquoted family of several words as one name.
        assert_eq!(
            font_string(FontKey::new(61, 20.0)),
            "20px League Gothic, sans-serif, Segoe UI Emoji"
        );
        assert_eq!(
            font_string(FontKey::new(60, 20.0)),
            "20px Oswald, sans-serif, Segoe UI Emoji"
        );
        assert_eq!(
            font_string(FontKey::new(60, 20.0).at_weight(Some(700)).spaced(0.1)),
            "700 20px Oswald, sans-serif, Segoe UI Emoji"
        );
        assert_eq!(
            font_string(FontKey::legacy(16.0)),
            format!("16px {LEGACY_CSS}")
        );
    }
}
