//! A theme that stores element colours for a light sheet and draws them on a dark one.
//!
//! The oracle keeps one stored colour per element and filters it when the theme is dark —
//! `applyDarkModeFilter(element.strokeColor, renderConfig.theme === THEME.DARK)`
//! (`renderElement.ts@1118751f:447-450`) — so a stroke drawn on the light sheet still reads
//! on the dark one. This engine paints a stored colour as it is, which is right for its own
//! two themes (each stores the ink of the theme it was drawn under) and wrong for a host
//! that switches one board between a light and a dark sheet: `#1e1e1e` on a dark page is
//! not there. [`DrawTheme::dark_ink`] is that host asking for the oracle's model.
//!
//! Every behaviour here is asserted **against its own off state on the same input**: a test
//! that only looks at the flag-on answer is passed by an engine that always filters, which
//! is the regression a host that never set the flag must not see.

mod common;
use common::*;
use draw_engine::render::ink::{InkMemo, MEMO_LIMIT};
use draw_engine::render::scroll::{layer_key, plan_layer, LayerPlan};
use draw_engine::*;

/// The dark theme with element colours stored for a light sheet.
fn dark_ink() -> DrawTheme {
    DrawTheme {
        dark_ink: true,
        ..dark_theme()
    }
}

/// [`dark_ink`], drawing `kept` as stored.
fn dark_ink_keeping(kept: &[&str]) -> DrawTheme {
    DrawTheme {
        dark_ink_keep: kept.iter().map(|colour| colour.to_string()).collect(),
        ..dark_ink()
    }
}

/// What a host that knows nothing of the flag sends: the three colours, camelCase extras.
const OLD_HOST_THEME: &str = r##"{
    "background": "#191919",
    "grid": "rgba(255, 255, 255, 0.06)",
    "accent": "#a8a5ff",
    "bindingHighlight": "rgb(104, 182, 240)",
    "frameName": "#7a7a7a"
}"##;

#[test]
fn a_theme_that_does_not_say_stores_its_ink_as_drawn() {
    let theme: DrawTheme = serde_json::from_str(OLD_HOST_THEME).expect("an old host's theme");
    assert!(!theme.dark_ink);
    assert!(theme.dark_ink_keep.is_empty());
    assert_eq!(theme.binding_highlight, "rgb(104, 182, 240)");
    assert_eq!(theme.ink("#1e1e1e"), "#1e1e1e");
    for own in [light_theme(), dark_theme()] {
        assert!(!own.dark_ink, "the engine's own themes paint ink as stored");
        assert_eq!(own.ink("#1e1e1e"), "#1e1e1e");
    }
}

#[test]
fn the_host_asks_in_camel_case_or_in_snake_case() {
    let camel = OLD_HOST_THEME.replacen(
        '{',
        r##"{ "darkInk": true, "darkInkKeep": ["#f8f9fa"], "##,
        1,
    );
    let snake = OLD_HOST_THEME.replacen(
        '{',
        r##"{ "dark_ink": true, "dark_ink_keep": ["#f8f9fa"], "##,
        1,
    );
    for json in [camel, snake] {
        let theme: DrawTheme = serde_json::from_str(&json).expect("a theme with the flag");
        assert!(theme.dark_ink, "{json}");
        assert_eq!(theme.dark_ink_keep, ["#f8f9fa"], "{json}");
    }
}

#[test]
fn dark_ink_draws_a_stored_colour_through_the_oracles_filter() {
    let theme = dark_ink();
    // The oracle's own numbers (`colors.test.ts@1118751f:19, 25`, and the default stroke).
    assert_eq!(theme.ink("#1e1e1e"), "#d3d3d3");
    assert_eq!(theme.ink("#000000"), "#ededed");
    assert_eq!(theme.ink("#ffffff"), "#121212");
    assert_eq!(theme.ink("transparent"), "#ededed00");
    // A colour the filter cannot read is a colour it does not touch.
    assert_eq!(theme.ink("rebeccapurple"), "rebeccapurple");
    assert_eq!(dark_theme().ink("#1e1e1e"), "#1e1e1e");
}

#[test]
fn a_kept_colour_is_drawn_as_stored_and_only_that_colour() {
    let theme = dark_ink_keeping(&["#f8f9fa", "#E7E9EA"]);
    assert_eq!(theme.ink("#f8f9fa"), "#f8f9fa");
    assert_eq!(theme.ink("#F8F9FA"), "#F8F9FA", "ASCII case aside");
    assert_eq!(theme.ink("#e7e9ea"), "#e7e9ea");
    // One digit off is another colour, and it is filtered like any other.
    assert_eq!(theme.ink("#f8f9fb"), dark_mode_filter("#f8f9fb"));
    assert_ne!(theme.ink("#f8f9fb"), "#f8f9fb");
    assert_eq!(theme.ink("#1e1e1e"), "#d3d3d3");
    // The list means nothing without the flag.
    let off = DrawTheme {
        dark_ink: false,
        ..theme
    };
    assert_eq!(off.ink("#1e1e1e"), "#1e1e1e");
}

/// The colours a scene is likely to hold: the picker's, the kept one, one unreadable.
const PALETTE: [&str; 8] = [
    "#1e1e1e",
    "#e03131",
    "#2f9e44",
    "#1971c2",
    "#f08c00",
    "#ffec99",
    "#f8f9fa",
    "transparent",
];

#[test]
fn the_memo_answers_as_the_theme_does_and_filters_each_colour_once() {
    let theme = dark_ink_keeping(&["#f8f9fa"]);
    let mut memo = InkMemo::default();
    memo.follow(&theme);
    for _ in 0..3 {
        for colour in PALETTE {
            assert_eq!(memo.drawn(colour), theme.ink(colour), "{colour}");
        }
    }
    assert_eq!(memo.computed(), PALETTE.len() as u64);
}

#[test]
fn the_memo_costs_nothing_while_the_theme_does_not_ask() {
    let mut memo = InkMemo::default();
    for theme in [light_theme(), dark_theme()] {
        memo.follow(&theme);
        for colour in PALETTE {
            assert_eq!(memo.drawn(colour), colour);
        }
    }
    assert_eq!(memo.computed(), 0);
}

#[test]
fn the_memo_forgets_when_the_theme_changes_what_it_asks() {
    let mut memo = InkMemo::default();
    memo.follow(&dark_ink());
    assert_eq!(memo.drawn("#f8f9fa"), dark_mode_filter("#f8f9fa"));
    // Same flag, another keep set: the remembered answer is no longer the answer.
    memo.follow(&dark_ink_keeping(&["#f8f9fa"]));
    assert_eq!(memo.drawn("#f8f9fa"), "#f8f9fa");
    memo.follow(&dark_theme());
    assert_eq!(memo.drawn("#1e1e1e"), "#1e1e1e");
    // Following the same theme again keeps what is known.
    memo.follow(&dark_ink());
    let _ = memo.drawn("#1e1e1e");
    let known = memo.computed();
    memo.follow(&dark_ink());
    assert_eq!(memo.drawn("#1e1e1e"), "#d3d3d3");
    assert_eq!(memo.computed(), known);
}

#[test]
fn the_memo_is_bounded_and_still_right_past_its_bound() {
    let theme = dark_ink();
    let mut memo = InkMemo::default();
    memo.follow(&theme);
    for n in 0..(MEMO_LIMIT * 2 + 7) {
        let colour = format!("#{:06x}", n * 97);
        assert_eq!(memo.drawn(&colour), theme.ink(&colour), "{colour}");
        assert!(memo.len() <= MEMO_LIMIT, "{} entries", memo.len());
    }
}

#[test]
fn flipping_only_the_flag_repaints_the_layer() {
    let mut engine = engine_with_scene(vec![box_at(100.0, 100.0, 200.0, 120.0)]);
    engine.set_theme(dark_theme());
    let stored = layer_key(&engine.paint_view());

    engine.set_theme(dark_ink());
    let flagged = layer_key(&engine.paint_view());
    assert_eq!(
        plan_layer(Some((stored, engine.camera)), flagged, engine.camera),
        LayerPlan::Redraw,
        "same sheet, same elements, another ink: the cached layer is the wrong picture"
    );

    engine.set_theme(dark_ink_keeping(&["#f8f9fa"]));
    let keeping = layer_key(&engine.paint_view());
    assert_eq!(
        plan_layer(Some((flagged, engine.camera)), keeping, engine.camera),
        LayerPlan::Redraw,
        "the keep set decides colours too"
    );

    engine.set_theme(dark_ink_keeping(&["#f8f9fa"]));
    let again = layer_key(&engine.paint_view());
    assert_eq!(
        plan_layer(Some((keeping, engine.camera)), again, engine.camera),
        LayerPlan::Reuse,
        "the same theme set twice is the same picture"
    );
}

/// A text on the board, opened in the editor. Returns the engine and the text's id.
fn typing_under(theme: DrawTheme) -> (DrawEngine, String) {
    let mut text = text_at(100.0, 100.0, 120.0, 25.0);
    text.text = Some("hello".into());
    let mut engine = engine_with_measure(vec![text]);
    engine.set_theme(theme);
    engine.handle_double_click(110.0, 110.0);
    let id = engine
        .drain_events()
        .text_edit
        .expect("the double click opens the text")
        .id;
    (engine, id)
}

#[test]
fn the_editor_types_in_the_colour_the_canvas_draws() {
    let (stored, _) = typing_under(dark_theme());
    assert_eq!(
        stored.text_edit_layout().expect("open").color,
        "#1e1e1e",
        "a theme that does not ask shows the stored colour"
    );

    let (mut engine, id) = typing_under(dark_ink());
    assert_eq!(engine.text_edit_layout().expect("open").color, "#d3d3d3");

    engine.commit_text_edit("hello there", true);
    let committed = engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .expect("the text is in the scene");
    assert_eq!(
        committed.stroke_color, "#1e1e1e",
        "what is stored is still the colour for a light sheet"
    );
}

/// A sheet no theme of the engine's has, so a paper found in a picture is this theme's.
const HOST_SHEET: &str = "#101418";

/// `theme` over [`HOST_SHEET`].
fn on_host_sheet(theme: DrawTheme) -> DrawTheme {
    DrawTheme {
        background: HOST_SHEET.into(),
        ..theme
    }
}

/// The SVG `theme` exports of `elements`, with no scene embedded unless `options` asks.
fn picture(theme: DrawTheme, elements: Vec<DrawElement>, options: ExportOptions) -> String {
    let mut engine = engine_with_scene(elements);
    engine.set_theme(on_host_sheet(theme));
    let scope = engine.export_scope(false, &options);
    engine
        .export_svg_of(&scope, &options)
        .expect("a scene with an element exports")
}

/// The export options of a picture that carries no scene: what is in the text is drawn.
fn bare() -> ExportOptions {
    ExportOptions {
        embed_scene: false,
        ..Default::default()
    }
}

fn one_box() -> Vec<DrawElement> {
    vec![filled(box_at(40.0, 40.0, 120.0, 80.0))]
}

#[test]
fn a_picture_with_its_sheet_is_drawn_as_the_screen_shows_it() {
    let stored = picture(dark_theme(), one_box(), bare());
    assert!(stored.contains("stroke=\"#1e1e1e\""), "{stored}");
    assert!(
        stored.contains(&format!("fill=\"{HOST_SHEET}\"")),
        "{stored}"
    );

    let shown = picture(dark_ink(), one_box(), bare());
    assert!(
        shown.contains("stroke=\"#d3d3d3\""),
        "the stroke as the dark sheet shows it: {shown}"
    );
    assert!(
        shown.contains(&dark_mode_filter("#ffec99")),
        "and the fill: {shown}"
    );
    assert!(!shown.contains("#1e1e1e"), "no stored ink is left: {shown}");
    assert!(
        shown.contains(&format!("fill=\"{HOST_SHEET}\"")),
        "the sheet is the theme's own and is not filtered: {shown}"
    );
}

#[test]
fn the_dark_switch_of_an_export_decides_nothing_under_dark_ink() {
    let dark = ExportOptions {
        dark_mode: true,
        ..bare()
    };
    // Without the flag the switch is the whole difference, as it always was.
    assert_ne!(
        picture(dark_theme(), one_box(), bare()),
        picture(dark_theme(), one_box(), dark)
    );
    // With it the picture is already the dark one: filtering it again would turn the
    // sheet light and the ink back to dark.
    assert_eq!(
        picture(dark_ink(), one_box(), bare()),
        picture(dark_ink(), one_box(), dark)
    );
}

/// Caveat: a picture with no sheet has no dark sheet to be read on, and is pasted on
/// someone else's — most often a light one. It holds the stored colours, which are the
/// ones for a light sheet. On a dark document it reads as badly as it always did.
#[test]
fn a_picture_without_a_sheet_holds_the_stored_colours() {
    let transparent = ExportOptions {
        background: false,
        ..bare()
    };
    let shown = picture(dark_ink(), one_box(), transparent);
    assert!(shown.contains("stroke=\"#1e1e1e\""), "{shown}");
    assert!(!shown.contains("#d3d3d3"), "{shown}");
    assert!(!shown.contains(HOST_SHEET), "{shown}");
}

#[test]
fn a_kept_colour_is_exported_as_stored() {
    let elements = vec![tinted(box_at(40.0, 40.0, 120.0, 80.0), "#f8f9fa")];
    let kept = picture(dark_ink_keeping(&["#f8f9fa"]), elements.clone(), bare());
    assert!(kept.contains("stroke=\"#f8f9fa\""), "{kept}");
    let filtered = picture(dark_ink(), elements, bare());
    assert!(!filtered.contains("#f8f9fa"), "{filtered}");
}

#[test]
fn a_hollow_arrowhead_is_punched_with_the_sheet_and_a_solid_one_takes_the_ink() {
    let mut hollow = connector(40.0, 40.0, 240.0, 40.0, DrawElementType::Arrow);
    hollow.end_arrowhead = Some(Arrowhead::CircleOutline);
    let shown = picture(dark_ink(), vec![hollow.clone()], bare());
    assert!(
        shown.contains(&format!("fill=\"{HOST_SHEET}\" stroke=\"#d3d3d3\"")),
        "the hole is the sheet's colour, its rim the ink's: {shown}"
    );

    let mut solid = hollow;
    solid.end_arrowhead = Some(Arrowhead::Circle);
    let shown = picture(dark_ink(), vec![solid], bare());
    assert!(
        shown.contains("fill=\"#d3d3d3\" stroke=\"#d3d3d3\""),
        "{shown}"
    );
}

#[test]
fn the_scene_inside_a_picture_and_on_the_clipboard_is_the_stored_one() {
    let mut engine = engine_with_scene(one_box());
    engine.set_theme(on_host_sheet(dark_ink()));
    let options = ExportOptions::default();
    assert!(options.embed_scene, "a file carries its scene by default");
    let scope = engine.export_scope(false, &options);
    let svg = engine.export_svg_of(&scope, &options).expect("a picture");
    let json = match restore(svg.as_bytes()) {
        Restore::Payload(json) => json,
        Restore::Refused(why) => panic!("our own export should restore, got {why:?}"),
    };
    let restored = elements_from_json(&json).expect("our own schema");
    assert_eq!(restored[0].stroke_color, "#1e1e1e");
    assert_eq!(restored[0].background_color, "#ffec99");

    let id = restored[0].id.clone();
    engine.select(vec![id]);
    let copied = engine.copy_selection().expect("a selection copies");
    assert!(copied.contains("#1e1e1e"), "{copied}");
    assert!(!copied.contains("#d3d3d3"), "{copied}");
}

#[test]
fn a_keep_list_is_read_up_to_its_limit() {
    use draw_engine::render::ink::KEEP_LIMIT;
    let mut kept: Vec<String> = (0..KEEP_LIMIT).map(|n| format!("#{n:06x}")).collect();
    kept.push("#abcdef".into());
    let theme = DrawTheme {
        dark_ink_keep: kept,
        ..dark_ink()
    };
    let last_read = format!("#{:06x}", KEEP_LIMIT - 1);
    assert_eq!(theme.ink(&last_read), last_read.as_str());
    assert_eq!(theme.ink("#abcdef"), dark_mode_filter("#abcdef"));
}
