//! A CSS colour as channels, whatever way it is written.
//!
//! Nothing checks a colour on its way onto a board: the style takes any word
//! (`scene/element.rs` › `merge_style`), so does a loaded scene, and the canvas paints it if
//! it is a colour. [`parse_css_color`] reads the ways this app writes one; this reads the
//! rest too, for a question asked of the colours **somebody else** wrote: which of them is
//! under a point (`engine/sample.rs`).
//!
//! ponytail: `color()`, `color-mix()`, relative colours, `calc()` and the system's own words
//! (`CanvasText`, `currentColor`) are not read: what is painted in one is picked as the colour
//! of its pixel and not as it is written, and paper in one is taken for white. Nor are three
//! spellings a browser forgives: a comment inside a colour, numbers run together
//! (`rgb(10%20%30%)`), and a last bracket left out. A colour outside sRGB is cut to it channel
//! by channel, as a canvas stores it.
//!
//! What a browser does **not** paint is no colour here either: it left the ink as it was, and
//! an answer would be a colour nobody saw.

use super::palette::parse_hex;

/// `color` as channels and an alpha, or `None` for one this cannot read.
pub(crate) fn read_css_color(color: &str) -> Option<(u8, u8, u8, f64)> {
    // The spaces of CSS, which are ASCII's: another one makes it no colour.
    let color = color.trim_ascii();
    if let Some(hex) = color.strip_prefix('#') {
        return parse_hex(hex);
    }
    let color = color.to_ascii_lowercase();
    if color == "transparent" {
        return Some((0, 0, 0, 0.0));
    }
    if let Ok(found) = NAMED.binary_search_by_key(&color.as_str(), |(name, _)| name) {
        let [_, r, g, b] = NAMED[found].1.to_be_bytes();
        return Some((r, g, b, 1.0));
    }
    let (space, rest) = color.split_once('(')?;
    let (parts, alpha) = arguments(space, rest.strip_suffix(')')?)?;
    // Each with what 100% of it is.
    let of = |index: usize, whole: f64| number(parts[index], whole);
    let [r, g, b] = match space {
        "rgb" | "rgba" => [of(0, 255.0)?, of(1, 255.0)?, of(2, 255.0)?].map(|c| c / 255.0),
        "hsl" | "hsla" => hsl(turned(parts[0])?, of(1, 100.0)?, of(2, 100.0)?),
        "hwb" => hwb(turned(parts[0])?, of(1, 100.0)?, of(2, 100.0)?),
        "lab" => lab(of(0, 100.0)?, of(1, 125.0)?, of(2, 125.0)?),
        "lch" => {
            let (a, b) = round_the_grey(of(1, 150.0)?, turned(parts[2])?);
            lab(of(0, 100.0)?, a, b)
        }
        "oklab" => oklab(of(0, 1.0)?, of(1, 0.4)?, of(2, 0.4)?),
        "oklch" => {
            let (a, b) = round_the_grey(of(1, 0.4)?, turned(parts[2])?);
            oklab(of(0, 1.0)?, a, b)
        }
        _ => return None,
    }
    .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
    let alpha = match alpha {
        Some(part) => number(part, 1.0)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    Some((r, g, b, alpha))
}

/// The three channels between the brackets of `space`, and its alpha if it says one, by the
/// grammar of CSS Color 4: spaces between the channels and a slash before the alpha.
///
/// Commas between all of them is the old way (section 4.1.2), which only `rgb()` and `hsl()`
/// have: numbers or percentages and not both, percentages alone after a hue, and no `none`.
fn arguments<'a>(space: &str, inside: &'a str) -> Option<([&'a str; 3], Option<&'a str>)> {
    if !inside.contains(',') {
        let (channels, alpha) = match inside.split_once('/') {
            Some((channels, alpha)) => (channels, Some(alpha.trim_ascii())),
            None => (inside, None),
        };
        let channels: Vec<&str> = channels.split_ascii_whitespace().collect();
        return Some((channels.try_into().ok()?, alpha));
    }
    // A space or a slash left within one of them, or nothing at all, is no number.
    let parts: Vec<&str> = inside.split(',').map(str::trim_ascii).collect();
    let (channels, alpha) = match parts[..] {
        [a, b, c] => ([a, b, c], None),
        [a, b, c, alpha] => ([a, b, c], Some(alpha)),
        _ => return None,
    };
    let [first, second, third] = channels.map(|part| part.ends_with('%'));
    let old = match space {
        "rgb" | "rgba" => first == second && second == third,
        "hsl" | "hsla" => second && third,
        _ => false,
    };
    (old && !parts.contains(&"none")).then_some((channels, alpha))
}

/// A number as CSS writes one: Rust's, but for a point with no digit after it.
fn plain(text: &str) -> Option<f64> {
    if let Some((_, after)) = text.split_once('.') {
        if !after.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
    }
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

/// A number, or a share of `whole`. `none` is nothing of it.
fn number(part: &str, whole: f64) -> Option<f64> {
    match part.strip_suffix('%') {
        _ if part == "none" => Some(0.0),
        Some(share) => Some(plain(share)? * whole / 100.0),
        None => plain(part),
    }
}

/// A hue in degrees, from 0 to 360: an angle or a bare number, and never a percentage.
fn turned(part: &str) -> Option<f64> {
    if part == "none" {
        return Some(0.0);
    }
    // `grad` before `rad`, which it ends with.
    let units = [
        ("deg", 1.0),
        ("grad", 0.9),
        ("rad", 1f64.to_degrees()),
        ("turn", 360.0),
    ];
    let (angle, unit) = units
        .iter()
        .find_map(|(unit, degrees)| Some((part.strip_suffix(unit)?, *degrees)))
        .unwrap_or((part, 1.0));
    Some((plain(angle)? * unit).rem_euclid(360.0))
}

/// A strength and a hue as the two axes they lie between.
fn round_the_grey(chroma: f64, hue: f64) -> (f64, f64) {
    let (sin, cos) = hue.to_radians().sin_cos();
    (chroma.max(0.0) * cos, chroma.max(0.0) * sin)
}

/// CSS Color 4, section 7.1.
fn hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let (s, l) = (
        (saturation / 100.0).clamp(0.0, 1.0),
        (lightness / 100.0).clamp(0.0, 1.0),
    );
    [0.0, 8.0, 4.0].map(|n: f64| {
        let k = (n + hue / 30.0) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// CSS Color 4, section 8.1.
fn hwb(hue: f64, white: f64, black: f64) -> [f64; 3] {
    let (w, b) = ((white / 100.0).max(0.0), (black / 100.0).max(0.0));
    if w + b >= 1.0 {
        return [w / (w + b); 3];
    }
    hsl(hue, 100.0, 50.0).map(|channel| channel * (1.0 - w - b) + w)
}

/// CIE Lab, whose white is D50 (CSS Color 4, section 9.3), through XYZ to sRGB.
fn lab(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    let fy = (lightness.clamp(0.0, 100.0) + 16.0) / 116.0;
    let back = |f: f64| {
        if f > 6.0 / 29.0 {
            f.powi(3)
        } else {
            (116.0 * f - 16.0) * 27.0 / 24389.0
        }
    };
    let [x, y, z] = [
        back(fy + a / 500.0) * 0.964_295_7,
        back(fy),
        back(fy - b / 200.0) * 0.825_104_6,
    ];
    // XYZ of D50 to linear sRGB, the change of white in it.
    [
        3.134_136 * x - 1.617_386 * y - 0.490_662 * z,
        -0.978_795 * x + 1.916_254 * y + 0.033_443 * z,
        0.071_955 * x - 0.228_977 * y + 1.405_386 * z,
    ]
    .map(encoded)
}

/// Oklab (CSS Color 4, section 9.4), to sRGB.
fn oklab(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    let lightness = lightness.clamp(0.0, 1.0);
    let [l, m, s] = [
        lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b,
        lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b,
        lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b,
    ]
    .map(|cone| cone.powi(3));
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
    .map(encoded)
}

/// A linear channel as sRGB stores it.
fn encoded(linear: f64) -> f64 {
    if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// The named colours of CSS Color 4, section 6.1, by name.
const NAMED: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_in_order_and_each_is_found() {
        assert!(NAMED.is_sorted_by(|a, b| a.0 < b.0));
        assert_eq!(read_css_color("AliceBlue"), Some((240, 248, 255, 1.0)));
        assert_eq!(read_css_color("yellowgreen"), Some((154, 205, 50, 1.0)));
    }

    #[test]
    fn what_is_no_colour_is_not_read() {
        for word in [
            "",
            "redd",
            "rgb(1 2)",
            "rgb(a b c)",
            "hsl(0 1% 2%",
            "url(x)",
            "color(srgb 1 0 0)",
        ] {
            assert_eq!(read_css_color(word), None, "{word}");
        }
    }
}
