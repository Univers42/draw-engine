use draw_rough::ops::Op;

use crate::export::{ExportFrame, ExportOptions, ExportPalette};
use crate::render::arrowheads::{
    arrowhead_shapes, curve_path_ops, ArrowheadPrimitive, FillRole, Position,
};
use crate::render::default_arrowhead;
use crate::render::shape::element_drawable;
use crate::scene::binding::linear_endpoints;
use crate::scene::element::{DrawElement, DrawElementType, StrokeStyle};
use crate::scene::geometry::normalize_rect;
use crate::text::Measure;

/// The export's dash pattern, in drawing units, so a dynamic-size element's grows with it.
fn dash(element: &DrawElement) -> String {
    let (on, off) = match element.stroke_style {
        StrokeStyle::Solid => return String::new(),
        StrokeStyle::Dashed => (8.0, 6.0),
        StrokeStyle::Dotted => (2.0, 4.0),
    };
    let s = element.size_scale.unwrap_or(1.0);
    format!(" stroke-dasharray=\"{} {}\"", on * s, off * s)
}

/// A flipped image's transform: the mirror the canvas applies, about the same centre.
///
/// A flip is stored as a negative width or height and the canvas draws it through a
/// scale of -1 (`with_element_transform`); an `<image>` with the normalized box and only
/// the rotation came out unflipped — and, rotated as well, turned the wrong way.
fn image_transform(
    element: &DrawElement,
    rect: &crate::scene::geometry::Rect,
    rotation_only: &str,
) -> String {
    let (sx, sy) = crate::scene::geometry::mirror_signs(element);
    if sx > 0.0 && sy > 0.0 {
        return rotation_only.to_string();
    }
    let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    format!(
        " transform=\"translate({cx} {cy}) rotate({}) scale({sx} {sy}) translate({} {})\"",
        (element.angle * 180.0) / std::f64::consts::PI,
        -cx,
        -cy
    )
}

/// Whether `c` is one XML 1.0 has no place for (<https://www.w3.org/TR/xml/#charsets>).
pub(super) fn not_in_xml(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// The picture `element` carries, when it carries one: its bytes, and never an address. A
/// board holds only the first, but one opened from a file is not checked for that, and an
/// SVG with an address in it sends for it whenever it is looked at.
pub(super) fn picture_in(element: &DrawElement) -> Option<&str> {
    element
        .data_url
        .as_deref()
        .filter(|url| url.starts_with("data:"))
}

/// `value` as it may stand in the file, in an attribute or between two tags. What XML has
/// no way to say at all — a control character, which a paste can bring in — is left out:
/// one of them in one word, and no reader opens the file.
pub(super) fn escape_xml(value: &str) -> String {
    value
        .replace(not_in_xml, "")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// One arrowhead's SVG, from the same [`arrowhead_shapes`] the canvas painter draws —
/// crisp rather than rough-sketched, like the rest of this exporter (`element_svg`'s
/// shapes are plain `<rect>`/`<polygon>`/`<ellipse>`, not sketched paths either).
///
/// `(dx, dy)` is the element-local-to-SVG-space translation: linear elements have no
/// rotation in this exporter (`linear_endpoints` doesn't apply one either — a pre-existing
/// SVG-export gap, not one this change introduces), so a translation is all that is
/// needed to place a primitive computed in element-local space.
///
/// `palette` is this export's own [`ExportPalette`]: the colour the paper behind everything
/// is, and whether every colour goes through the dark filter. An outline head is punched
/// through with the colour that will be behind it, so it needs the paper even when the
/// export has none.
fn arrowhead_svg(
    element: &DrawElement,
    ops: &[Op],
    position: Position,
    opacity: f64,
    dx: f64,
    dy: f64,
    palette: &ExportPalette<'_>,
) -> String {
    let end = if position == Position::Start {
        "start"
    } else {
        "end"
    };
    let kind = default_arrowhead(element, end);
    let points = element.points.as_deref().unwrap_or(&[[0.0, 0.0]]);
    let size_scale = element.size_scale.unwrap_or(1.0);
    let shapes = arrowhead_shapes(
        points,
        element.stroke_width,
        ops,
        position,
        kind,
        size_scale,
    );

    let stroke = palette.color(&element.stroke_color).into_owned();
    let fill_of = |role: FillRole| palette.arrowhead_fill(role, &element.stroke_color);
    let pt = |[x, y]: [f64; 2]| format!("{},{}", x + dx, y + dy);

    shapes
        .into_iter()
        .map(|shape| match shape {
            ArrowheadPrimitive::Line([a, b]) => format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\" opacity=\"{opacity}\"/>",
                a[0] + dx, a[1] + dy, b[0] + dx, b[1] + dy, element.stroke_width
            ),
            ArrowheadPrimitive::Polygon(pts, role) => format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linejoin=\"round\" opacity=\"{opacity}\"/>",
                pts.into_iter().map(pt).collect::<Vec<_>>().join(" "),
                fill_of(role),
                element.stroke_width
            ),
            ArrowheadPrimitive::Circle { center, diameter, role } => format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\" stroke=\"{stroke}\" stroke-width=\"{}\" opacity=\"{opacity}\"/>",
                center[0] + dx, center[1] + dy, diameter / 2.0, fill_of(role), element.stroke_width
            ),
        })
        .collect()
}

/// A closed line's flat SVG shape — its full path as a filled `<polygon>`, the same shape
/// `render::opts::generate_rough_options` fills on canvas.
///
/// `None` for an open line, so [`element_svg`] falls back to [`linear_svg`]'s straight
/// shaft. Gated on geometry (a loop, `is_path_a_loop`), not on the `polygon` field: canvas
/// paint decides whether to draw a line as a closed shape the same way, by its points
/// alone (`render/opts.rs`'s `generate_rough_options`), so the export has to draw what the
/// canvas shows regardless of whether the flag happens to be set. `linear_svg` only ever
/// draws a straight two-point shaft with arrowheads — correct for an open line or an
/// arrow, but it silently dropped every waypoint of a closed one and never painted its
/// fill at all.
fn closed_line_svg(element: &DrawElement, palette: &ExportPalette<'_>) -> Option<String> {
    let points = element.points.as_deref()?;
    if !crate::scene::geometry::is_path_a_loop(points) {
        return None;
    }
    let rect = normalize_rect(element.x, element.y, element.width, element.height);
    let fill = palette.fill(&element.background_color);
    let pts = points
        .iter()
        .map(|&[px, py]| format!("{},{}", element.x + px, element.y + py))
        .collect::<Vec<_>>()
        .join(" ");
    let transform = if element.angle != 0.0 {
        format!(
            " transform=\"rotate({} {} {})\"",
            (element.angle * 180.0) / std::f64::consts::PI,
            rect.x + rect.width / 2.0,
            rect.y + rect.height / 2.0
        )
    } else {
        String::new()
    };
    Some(format!(
        "<polygon points=\"{pts}\" stroke=\"{}\" stroke-width=\"{}\" fill=\"{fill}\"{} opacity=\"{}\"{transform}/>",
        palette.color(&element.stroke_color),
        element.stroke_width,
        dash(element),
        element.opacity / 100.0
    ))
}

fn linear_svg(
    element: &DrawElement,
    label: Option<&DrawElement>,
    palette: &ExportPalette<'_>,
) -> String {
    let body = linear_body_svg(element, palette);
    let Some(label) = label.filter(|_| !body.is_empty()) else {
        return body;
    };
    let id = escape_xml(&format!("mask-{}", element.id));
    format!(
        "{}<g mask=\"url(#{id})\">{body}</g>",
        label_mask(element, label, &id)
    )
}

/// The mask called `id` that cuts a line's stroke away under its label.
pub(super) fn label_mask(element: &DrawElement, label: &DrawElement, id: &str) -> String {
    // The stroke cut away under the label, as the canvas cuts it: a mask white
    // everywhere around the arrow but for the label's padded box
    // (`staticSvgScene.ts@1118751f:404-470`). In user space, or an axis-aligned arrow's
    // zero-height bounding box would mask it away entirely (#11439 there).
    let hole = crate::render::label_hole(label);
    let crate::scene::geometry::Rect {
        x,
        y,
        width,
        height,
    } = crate::render::label_cut_reach(element);
    format!(
        "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\"><rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"#fff\"/><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#000\"/></mask>",
        hole.x, hole.y, hole.width, hole.height
    )
}

fn linear_body_svg(element: &DrawElement, palette: &ExportPalette<'_>) -> String {
    let (start, end) = linear_endpoints(element);
    let length = (end.x - start.x).hypot(end.y - start.y);
    if length < 0.5 {
        return String::new();
    }
    let opacity = element.opacity / 100.0;
    let stroke = palette.color(&element.stroke_color);
    let shaft = format!(
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\" fill=\"none\" opacity=\"{opacity}\"{}/>",
        start.x, start.y, end.x, end.y, element.stroke_width, dash(element)
    );

    if element.kind != DrawElementType::Arrow {
        return shaft;
    }

    // The same body ops `getArrowheadPoints` reads on canvas (see the module doc on
    // `crate::render::arrowheads`) — read fresh rather than through the painter's cache,
    // which is a WASM-canvas-only, per-frame concern this one-shot export does not share.
    let drawable = element_drawable(element);
    let ops: &[Op] = drawable.as_ref().map_or(&[] as &[Op], curve_path_ops);
    let heads = [Position::End, Position::Start]
        .iter()
        .map(|end| arrowhead_svg(element, ops, *end, opacity, element.x, element.y, palette))
        .collect::<String>();
    format!("{shaft}{heads}")
}

/// The zoom the outline of a stroke that carries its own width is written for: four
/// times, so a file opened large still shows a round end as round. A line of one width
/// needs none — the reader strokes it at whatever size it is shown.
///
/// ponytail: an outline is simplified to a third of a pixel at the zoom it is built for
/// (`render/path_data.rs`), so this one strays up to a twelfth of a unit from the true
/// one, and shows facets on its round ends past about 800%. A larger number here is a
/// larger file for every stroke.
pub(super) const PRESSED_STROKE_DETAIL: f64 = 4.0;

/// The ink of a freehand stroke that carries its own width (`freehand::Ink::law`), as
/// the filled outline the canvas paints (`path_data::freehand_path_data_of`): one width, or
/// as wide at each point as the pen pressed there, with round ends. A dot is a `<circle>`.
/// `None` for a stroke whose width is worked out, which is written as it always was.
fn pressed_stroke_svg(
    element: &DrawElement,
    rect: &crate::scene::geometry::Rect,
    palette: &ExportPalette<'_>,
) -> Option<String> {
    let ink = crate::scene::rig::ink_of(element);
    if let Some([x, y]) = ink.dot(element.stroke_width) {
        return Some(format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\" stroke=\"none\" opacity=\"{}\"/>",
            rect.x + x,
            rect.y + y,
            element.stroke_width / 2.0,
            palette.color(&element.stroke_color),
            element.opacity / 100.0
        ));
    }
    if ink.law() == crate::freehand::Law::Speed {
        return None;
    }
    let unit = crate::text::layout::unit_of(element);
    let outline = crate::render::path_data::freehand_path_data_of(
        ink,
        element.stroke_width,
        unit,
        PRESSED_STROKE_DETAIL / unit,
    )?;
    // The outline is the stroke's at 100%, as the painter's is: scaled back here.
    let scale = if unit == 1.0 {
        String::new()
    } else {
        format!(" scale({unit})")
    };
    Some(format!(
        "<path d=\"{outline}\" transform=\"translate({} {}){scale}\" fill=\"{}\" stroke=\"none\" opacity=\"{}\"/>",
        rect.x,
        rect.y,
        palette.color(&element.stroke_color),
        element.opacity / 100.0
    ))
}

pub(super) fn element_svg<'a>(
    element: &DrawElement,
    lookup: impl Fn(&str) -> Option<&'a DrawElement>,
    palette: &ExportPalette<'_>,
    measure: &Measure,
) -> String {
    if element.kind == DrawElementType::Line {
        if let Some(svg) = closed_line_svg(element, palette) {
            return svg;
        }
    }
    if matches!(element.kind, DrawElementType::Line | DrawElementType::Arrow) {
        return linear_svg(
            element,
            crate::render::linear_label(element, lookup),
            palette,
        );
    }
    if element.kind == DrawElementType::StickyNote {
        return sticky_svg(element, crate::scene::sticky::wall_clock_ms(), palette);
    }
    let rect = normalize_rect(element.x, element.y, element.width, element.height);
    let common = format!(
        "stroke=\"{}\" stroke-width=\"{}\" fill=\"{}\" opacity=\"{}\"",
        palette.color(&element.stroke_color),
        element.stroke_width,
        palette.fill(&element.background_color),
        element.opacity / 100.0
    );
    let dash = dash(element);
    let transform = if element.angle != 0.0 {
        format!(
            " transform=\"rotate({} {} {})\"",
            (element.angle * 180.0) / std::f64::consts::PI,
            rect.x + rect.width / 2.0,
            rect.y + rect.height / 2.0
        )
    } else {
        String::new()
    };
    match element.kind {
        DrawElementType::Ellipse => format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {common}{dash}{transform}/>",
            rect.x + rect.width / 2.0,
            rect.y + rect.height / 2.0,
            rect.width / 2.0,
            rect.height / 2.0
        ),
        DrawElementType::Diamond => format!(
            "<polygon points=\"{},{} {},{} {},{} {},{}\" {common}{dash}{transform}/>",
            rect.x + rect.width / 2.0,
            rect.y,
            rect.x + rect.width,
            rect.y + rect.height / 2.0,
            rect.x + rect.width / 2.0,
            rect.y + rect.height,
            rect.x,
            rect.y + rect.height / 2.0
        ),
        DrawElementType::Freedraw => {
            let pts = element
                .points
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|&[px, py]| format!("{},{}", rect.x + px, rect.y + py))
                .collect::<Vec<_>>()
                .join(" ");
            // A loop with a colour is filled, under its ink (`render/shape.rs`): the same
            // points as a polygon, with no edge of its own.
            let fill = if crate::render::opts::is_path_a_loop(element)
                && !crate::scene::is_transparent(&element.background_color)
            {
                format!(
                    "<polygon points=\"{pts}\" stroke=\"none\" fill=\"{}\" opacity=\"{}\"/>",
                    palette.fill(&element.background_color),
                    element.opacity / 100.0
                )
            } else {
                String::new()
            };
            // A stroke that carries its own width is not a line of one width, and a
            // `<polyline>` can be nothing else: its ink is written as the outline the
            // canvas fills.
            if let Some(ink) = pressed_stroke_svg(element, &rect, palette) {
                return format!("{fill}{ink}");
            }
            format!(
                "{fill}<polyline points=\"{pts}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\" opacity=\"{}\"/>",
                palette.color(&element.stroke_color),
                element.stroke_width,
                element.opacity / 100.0
            )
        }
        DrawElementType::Text => text_svg(element, palette, measure),
        // The picture itself. This fell through to the arm below and was written as a
        // stroked `<rect>`, so a board with a photo on it exported an empty box. An image
        // with no picture yet — a board loaded without its file — exports as nothing
        // rather than as a reference to nowhere.
        DrawElementType::Image => match picture_in(element) {
            Some(url) => format!(
                "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" href=\"{}\" preserveAspectRatio=\"none\" opacity=\"{}\"{}/>",
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                escape_xml(url),
                element.opacity / 100.0,
                image_transform(element, &rect, &transform)
            ),
            None => String::new(),
        },
        DrawElementType::Figure => {
            let params = element.figure.clone().unwrap_or_default();
            let outline =
                crate::scene::figure::outline(params.kind, params.sides, params.ratio);
            let pts = |ring: &[(f64, f64)]| -> String {
                ring.iter()
                    .map(|&(u, v)| format!("{},{}", rect.x + u * rect.width, rect.y + v * rect.height))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let mut svg = format!(
                "<polygon points=\"{}\" {common}{dash}{transform}/>",
                pts(&outline.closed)
            );
            // The cylinder's open front rim: never filled, so it is its own stroked
            // polyline rather than folded into the polygon above.
            for stroke in &outline.extra {
                svg.push_str(&format!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" opacity=\"{}\"{dash}{transform}/>",
                    pts(stroke),
                    palette.color(&element.stroke_color),
                    element.stroke_width,
                    element.opacity / 100.0
                ));
            }
            svg
        }
        _ => {
            // The same radius the canvas draws, from the same function. This used to be
            // `roundness.unwrap_or(0.0)` — the `8` every rounded shape carries and the
            // canvas has always ignored — so an exported rectangle had an 8px corner
            // while the board showed 32, and an explicit corner radius did not export
            // at all.
            let radius = crate::render::shape::corner_radius(rect.width.min(rect.height), element);
            format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{radius}\" {common}{dash}{transform}/>",
                rect.x, rect.y, rect.width, rect.height
            )
        }
    }
}

/// A sticky note as the oracle exports one (`staticSvgScene.ts@1118751f:158-266`): its
/// shadow, its paper, an edge shadow clipped to the paper, and the date — in a group
/// placed at the note and turned about its centre. The date is absolute, so an export
/// never goes stale; `now` only decides whether it shows the year.
pub(crate) fn sticky_svg(element: &DrawElement, now: f64, palette: &ExportPalette<'_>) -> String {
    use crate::scene::sticky::{
        sticky_edge_width, sticky_footer, sticky_path_commands, sticky_path_data,
        STICKY_NOTE_EDGE_SHADOW_OPACITY, STICKY_NOTE_FOOTER_FONT_FAMILY,
        STICKY_NOTE_FOOTER_OPACITY, STICKY_NOTE_SHADOW_OPACITY,
    };
    let opacity = element.opacity / 100.0;
    let opacity = if opacity == 1.0 {
        String::new()
    } else {
        format!(" opacity=\"{opacity}\"")
    };
    let shadow = sticky_path_data(&sticky_path_commands(element, true));
    let paper = sticky_path_data(&sticky_path_commands(element, false));
    let clip = format!("sticky-note-clipPath-{}", escape_xml(&element.id));
    let footer = sticky_footer(element, now).map_or(String::new(), |footer| {
        format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"{STICKY_NOTE_FOOTER_FONT_FAMILY}\" font-size=\"{}px\" text-anchor=\"end\" direction=\"ltr\" fill=\"{}\" fill-opacity=\"{STICKY_NOTE_FOOTER_OPACITY}\">{}</text>",
            footer.x,
            footer.y,
            footer.font_size,
            escape_xml(&palette.color(&element.stroke_color)),
            escape_xml(&footer.text)
        )
    });
    format!(
        "<clipPath id=\"{clip}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"{paper}\" fill=\"#000\" stroke=\"none\"/></clipPath>\
<g transform=\"translate({} {}) rotate({} {} {})\"{opacity}>\
<path d=\"{shadow}\" fill=\"#000\" fill-opacity=\"{STICKY_NOTE_SHADOW_OPACITY}\" stroke=\"none\"/>\
<path d=\"{paper}\" fill=\"{}\" stroke=\"none\"/>\
<path d=\"{paper}\" fill=\"none\" stroke=\"#000\" stroke-opacity=\"{STICKY_NOTE_EDGE_SHADOW_OPACITY}\" stroke-width=\"{}\" clip-path=\"url(#{clip})\"/>\
{footer}</g>",
        element.x,
        element.y,
        (element.angle * 180.0) / std::f64::consts::PI,
        element.width / 2.0,
        element.height / 2.0,
        escape_xml(&palette.fill(&element.background_color)),
        sticky_edge_width(element),
    )
}

/// A text, one `<text>` per line, placed as the canvas places it
/// (`staticSvgScene.ts@1118751f:776-832`): in the family it was measured in, each line at
/// its alignment's anchor and its baseline ([`crate::render::text_line_placement`]),
/// whitespace kept as typed. A text with no family is drawn on the canvas from the top of
/// each line; here its first baseline stays 0.85 of the size below the top, where this
/// export has always put it.
///
/// Its weight, its letter spacing and its letter width are the canvas's own plan written
/// down ([`crate::render::lettering::text_plan`]): a real weight is asked of the face, one
/// it has not got is a stroke round the letters, the width is a scale about the anchor and
/// a spaced line is one `<tspan>` a letter, each at the place the engine gave it. Nothing is
/// left for a viewer to interpret, and a text with none of the three is written as it
/// always was.
///
/// ponytail: no `direction` — the canvas does not lay out right-to-left text either.
fn text_svg(element: &DrawElement, palette: &ExportPalette<'_>, measure: &Measure) -> String {
    text_svg_with(element, palette, measure, |_, run| escape_xml(run))
}

/// [`text_svg`], with what is written of each run — a line of the text, or one letter of a
/// spaced one, and which line it is of — written by `written`, in the order they are read:
/// a scene that draws itself has its letters appear in turn (`export/scene_svg.rs`). Where a
/// run stands is not `written`'s to say, so a letter that waits its turn waits in its place.
pub(super) fn text_svg_with(
    element: &DrawElement,
    palette: &ExportPalette<'_>,
    measure: &Measure,
    mut written: impl FnMut(usize, &str) -> String,
) -> String {
    let text = element.text.as_deref().unwrap_or("");
    let font_size = crate::text::layout::font_size_of(element);
    let family = crate::scene::resolved_font_family(element);
    let plan = crate::render::lettering::text_plan(element, text, measure);
    let (first, line_height) = crate::render::text_line_placement(element);
    let first = if family.is_some() {
        first
    } else {
        font_size * 0.85
    };
    let text_anchor = match plan.align {
        crate::scene::TextAlign::Left => "start",
        crate::scene::TextAlign::Center => "middle",
        crate::scene::TextAlign::Right => "end",
    };
    let css = crate::text::font::css_stack(family);
    let color = palette.color(&element.stroke_color);
    let weight = plan
        .font
        .weight()
        .map_or(String::new(), |weight| format!(" font-weight=\"{weight}\""));
    // The stroke lies over the fill along every edge. In a colour that lets something
    // through, the two would be darker there: both are drawn solid, and the text as one is
    // let through by that much.
    let (color, thickened) = if plan.thickening > 0.0 {
        let (solid, alpha) = crate::export::palette::solid_and_alpha(&color);
        let through = if alpha < 1.0 {
            format!(" opacity=\"{alpha}\"")
        } else {
            String::new()
        };
        let stroke = format!(
            " stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\" paint-order=\"stroke\"{through}",
            escape_xml(&solid),
            tidy(plan.thickening * plan.by)
        );
        (solid.into(), stroke)
    } else {
        (color, String::new())
    };
    let fill = escape_xml(&color);
    let squeezed = if plan.squeeze == 1.0 {
        String::new()
    } else {
        format!(" transform=\"scale({} 1)\"", plan.squeeze)
    };
    let spaced = plan.font.spacing() != 0.0;
    let lines = plan
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let x = if spaced {
                0.0
            } else {
                crate::render::text_anchor_x(plan.align, element.width) / plan.squeeze
            };
            let words: String = if spaced {
                line.runs
                    .iter()
                    .map(|&(x, letter)| {
                        format!(
                            "<tspan x=\"{}\">{}</tspan>",
                            tidy(x * plan.by),
                            written(i, letter)
                        )
                    })
                    .collect()
            } else {
                line.runs.iter().map(|&(_, run)| written(i, run)).collect()
            };
            format!(
                "<text x=\"{x}\" y=\"{}\" font-family=\"{css}\" font-size=\"{font_size}px\"{weight} fill=\"{fill}\"{thickened} text-anchor=\"{text_anchor}\"{squeezed} style=\"white-space: pre;\" dominant-baseline=\"alphabetic\">{words}</text>",
                i as f64 * line_height + first,
            )
        })
        .collect::<String>();
    format!(
        "<g transform=\"translate({} {}) rotate({} {} {})\" opacity=\"{}\">{lines}</g>",
        element.x,
        element.y,
        (element.angle * 180.0) / std::f64::consts::PI,
        element.width / 2.0,
        element.height / 2.0,
        element.opacity / 100.0
    )
}

/// A length worked out by several multiplications, without the rounding they leave: ten
/// digits of it, which is a billionth of the size a text is.
fn tidy(length: f64) -> f64 {
    if length == 0.0 || !length.is_finite() {
        return 0.0;
    }
    let digits = 10_f64.powf(9.0 - length.abs().log10().floor());
    let tidied = (length * digits).round() / digits;
    if tidied.is_finite() {
        tidied
    } else {
        length
    }
}

/// The drawing as one SVG document, cut to `frame`, carrying the scene when `options` says so.
///
/// `frame` rather than a bounds and a padding, so the box is arithmetic this engine has
/// already done in one place. `exportToSvg` builds the very same
/// `getCanvasSize(getRootElements(...), exportPadding)` the canvas path builds
/// (`export.ts@1118751f:341-344` against `:232-235`) — one framing decision, two formats —
/// and a function taking `(bounds, padding)` can only ever be the second one.
///
/// **The paper is `options.background` and the theme's own colour, or nothing at all.** It
/// used to always draw a `<rect>`, in a colour a caller handed it, which is the one place a
/// background could be *decided* outside this engine's own theme. `ExportPalette::paper` is
/// that decision now, and there is no argument left to pass a second opinion through:
/// `exportBackground && viewBackgroundColor` (`export.ts@1118751f:458`).
///
/// The `<metadata>` element is written either way, because `exportToSvg` appends it
/// unconditionally (`:363-369`), so the document has one shape and "has a metadata element"
/// is not a second thing to be right about. The root also carries a `svg-source` comment,
/// which is the oracle's `createHTMLComment("svg-source:excalidraw")` at `:368`.
///
/// The payload is built here from **these** elements rather than handed in, because they
/// are the elements the document draws and the oracle's own entry point says the export
/// "is being supplied with only the elements that we're exporting, and no extra"
/// (`export.ts@1118751f:384-385`). A caller could otherwise pass `embed_scene: true` and
/// no payload and get a file with no scene in it; the option is now the only switch, and
/// the clipboard's own `embed_scene: false` (`data/index.ts@1118751f:132`) is what decides.
///
/// The `<defs>` is written whether or not it holds anything, for the oracle's own reason:
/// `exportToSvg` creates the `<style>` and appends it unconditionally (`:445-451`), so a
/// shapes-only drawing has a `<defs>` with an empty `<style>`. What is in it is
/// [`crate::export::font_face`]'s decision, made from the elements — the host is given no
/// way to add a family, because it is not asked for one.
///
/// Measured by nobody: the letters of a spaced line are taken to be as wide as the
/// engine's fallback has them. An engine that has a measurer goes through
/// [`scene_to_svg_measured`].
pub fn scene_to_svg(
    elements: &[&DrawElement],
    frame: &ExportFrame,
    options: &ExportOptions,
    theme: &crate::render::DrawTheme,
) -> String {
    let cache = crate::text::MeasureCache::new();
    let measure = Measure {
        cache: &cache,
        line_width: &|line, font| crate::engine::default_measure(line, font.size()).0,
    };
    scene_to_svg_measured(elements, frame, options, theme, &measure)
}

/// [`scene_to_svg`], the letters of a spaced line placed by `measure`.
pub fn scene_to_svg_measured(
    elements: &[&DrawElement],
    frame: &ExportFrame,
    options: &ExportOptions,
    theme: &crate::render::DrawTheme,
    measure: &Measure,
) -> String {
    let width = frame.width;
    let height = frame.height;
    // The size the picture says it is. The frame's own, anywhere the oracle goes — this
    // export has never applied `exportScale`, and still does not. Past that the frame
    // carries the scale its subject was made at over the options' (`export::png` ›
    // `at_depth`), and that part is applied: a drawing made at 30,000,000% was otherwise
    // an SVG 0.00028 pixels wide. The `viewBox` and all inside it stay in world units.
    let depth = if options.scale > 0.0 && frame.scale.is_finite() {
        frame.scale / options.scale
    } else {
        1.0
    };
    let (shown_width, shown_height) = (width * depth, height * depth);
    let camera = frame.camera();
    let defs = crate::export::font_face::font_face_defs(elements);
    let palette = ExportPalette::of(theme, options);
    // Labels by id, for the arrows whose stroke is cut away under theirs.
    let labels: std::collections::HashMap<&str, &DrawElement> = elements
        .iter()
        .filter(|el| el.kind == DrawElementType::Text && el.container_id.is_some())
        .map(|el| (el.id.as_str(), *el))
        .collect();
    let body = elements
        .iter()
        .filter(|el| !el.is_deleted && !el.is_underlay())
        .map(|el| element_svg(el, |id| labels.get(id).copied(), &palette, measure))
        .collect::<Vec<_>>()
        .join("\n");
    let scene = options
        .embed_scene
        .then(|| crate::export::scene_payload(elements));
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{shown_width}\" height=\"{shown_height}\" viewBox=\"0 0 {width} {height}\">{source}{metadata}{defs}{paper}<g transform=\"translate({x} {y})\">{body}</g></svg>",
        x = camera.x,
        y = camera.y,
        source = crate::export::roundtrip::svg_source_comment(),
        metadata = crate::export::roundtrip::svg_metadata_element(scene.as_deref()),
        // Between the `<metadata>` and the paper, as in `exportToSvg`: it appends the comment,
        // the metadata and then the `<defs>` (`:368-370`), and the background `<rect>` after
        // that (`:458-468`) — or, with no paper, nothing there at all.
        paper = palette.paper().map_or(String::new(), |fill| {
            format!("<rect width=\"{width}\" height=\"{height}\" fill=\"{fill}\"/>")
        }),
    )
}
