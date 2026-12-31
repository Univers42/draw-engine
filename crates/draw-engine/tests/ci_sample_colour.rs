//! A colour picked off the board (`engine/sample.rs`): what is under a point, and which
//! colour a few pixels of it are. The painting between the two is the browser's
//! (`e2e/eyedropper.spec.ts`).

mod common;
use common::*;
use draw_engine::*;

const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// The square of pixels a sample is read off, each as `of(x, y)` says.
fn square(of: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    (0..SAMPLE_SIDE)
        .flat_map(|y| (0..SAMPLE_SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| of(x, y))
        .collect()
}

#[test]
fn her_own_colour_comes_back_word_for_word() {
    // The edge of a line, smoothed: half its ink, and a level off after the browser has
    // multiplied by alpha and divided again.
    let edge = square(|x, _| if x <= 2 { [193, 65, 13, 140] } else { CLEAR });
    assert_eq!(
        sampled_colour(&edge, &["#c2410c", "transparent"]).as_deref(),
        Some("#c2410c")
    );
    // As stored, whatever way it is written.
    let shape = square(|_, _| [255, 0, 0, 255]);
    assert_eq!(sampled_colour(&shape, &["#F00"]).as_deref(), Some("#F00"));
    assert_eq!(
        sampled_colour(&shape, &["#1e1e1e", "#ff000066"]).as_deref(),
        Some("#ff000066")
    );
}

#[test]
fn a_filled_shape_answers_with_its_line_or_its_fill_by_which_is_there() {
    let own = ["#1e1e1e", "#ffc9c9"];
    let line = square(|_, _| [30, 30, 30, 255]);
    let fill = square(|_, _| [255, 201, 201, 255]);
    assert_eq!(sampled_colour(&line, &own).as_deref(), Some("#1e1e1e"));
    assert_eq!(sampled_colour(&fill, &own).as_deref(), Some("#ffc9c9"));
}

#[test]
fn a_thing_beside_the_point_does_not_answer() {
    assert_eq!(sampled_colour(&square(|_, _| CLEAR), &["#c2410c"]), None);
    // Two pixels off, and the faint side of an edge.
    let beside = square(|x, _| if x == 0 { [194, 65, 12, 255] } else { CLEAR });
    assert_eq!(sampled_colour(&beside, &["#c2410c"]), None);
    let faint = square(|_, _| [194, 65, 12, 90]);
    assert_eq!(sampled_colour(&faint, &["#c2410c"]), None);
    // One pixel off is under the point: a line one pixel wide can be picked.
    let near = square(|x, _| if x == 1 { [194, 65, 12, 255] } else { CLEAR });
    assert!(sampled_colour(&near, &["#c2410c"]).is_some());
}

#[test]
fn a_picture_answers_with_the_mean_round_the_point() {
    // Noise about one colour: a single pixel of it would be another code at every click.
    let grain = square(|x, y| {
        let level = if (x + y) % 2 == 0 { 110 } else { 90 };
        [level, 20, 200, 255]
    });
    assert_eq!(sampled_colour(&grain, &[]).as_deref(), Some("#6414c8"));
    assert_eq!(sampled_colour(&square(|_, _| CLEAR), &[]), None);
}

fn picture(id: &str, underlay: bool) -> DrawElement {
    let mut card = create_element_default(
        DrawElementType::Image,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        },
    );
    card.id = id.into();
    card.data_url = Some("data:image/png;base64,Q0FSRA==".into());
    card.opacity = 30.0;
    card.underlay = underlay.then_some(true);
    card
}

#[test]
fn what_is_under_a_point_is_asked_topmost_first_and_at_full_strength() {
    let mut mark = filled(box_at(20.0, 20.0, 100.0, 100.0));
    mark.id = "mark".into();
    mark.background_color = "#ff000066".into();
    mark.opacity = 40.0;
    let mut away = box_at(500.0, 500.0, 10.0, 10.0);
    away.id = "away".into();
    let mut gone = filled(box_at(20.0, 20.0, 100.0, 100.0));
    gone.id = "gone".into();
    gone.opacity = 0.0;
    let mut engine = engine_with_scene(vec![picture("card", true), mark, away, gone]);
    engine.set_viewport(800.0, 600.0, 2.0);

    let under = engine.sampled_at(60.0, 60.0);
    let ids: Vec<&str> = under.iter().map(|(el, _)| el.id.as_str()).collect();
    assert_eq!(ids, ["mark", "card"]);
    for (element, _) in &under {
        assert_close(element.opacity, 100.0);
    }
    // Painted solid, and answered for as it is stored.
    assert_eq!(under[0].0.background_color, "#ff0000");
    assert_eq!(under[0].1[1], "#ff000066");
    // The tracing picture is painted as any picture is, or an export's door would shut on it.
    assert!(!under[1].0.is_underlay());
    assert!(under[1].1.is_empty());

    engine.set_underlays_shown(false);
    let ids: Vec<String> = engine
        .sampled_at(60.0, 60.0)
        .into_iter()
        .map(|(el, _)| el.id)
        .collect();
    assert_eq!(ids, ["mark"], "one that is hidden is not picked");
}

#[test]
fn the_square_is_the_boards_own_pixels_round_the_point() {
    let mut engine = engine_with_scene(vec![box_at(0.0, 0.0, 10.0, 10.0)]);
    engine.set_viewport(800.0, 600.0, 2.0);
    engine.camera = Camera {
        x: 37.0,
        y: -12.0,
        scale: 3.0,
    };
    let at = engine.screen_to_world(140.0, 90.0);
    let view = engine.sample_view(140.0, 90.0, &[]);
    let middle = f64::from(SAMPLE_SIDE) / 2.0;
    let shown = world_to_screen(view.camera, at.x, at.y);
    assert_close(shown.x, middle);
    assert_close(shown.y, middle);
    assert!(view.elements.is_empty() && view.selected.is_empty());
    assert!(!view.grid.enabled);
}

#[test]
fn bare_paper_gives_the_stored_paper() {
    let mut engine = engine_with_scene(vec![]);
    let mut theme = light_theme();
    theme.background = "#FFF9DB".into();
    engine.set_theme(theme.clone());
    assert_eq!(engine.paper_colour(), "#fff9db");
    // A dark sheet whose colours are stored for a light one: its paper is stored white.
    theme.background = "#121212".into();
    theme.dark_ink = true;
    engine.set_theme(theme);
    assert_eq!(engine.paper_colour(), "#ffffff");
}

// ── Found by the reviewer of the pull request, 2026-12-30 ───────────────────────────

#[test]
fn a_colour_that_paints_nothing_is_no_answer_however_it_is_written() {
    let red = square(|_, _| [255, 0, 0, 255]);
    for clear in ["rgba(255,0,0,0)", "rgba(255 0 0 / 0)", "#ff000000", "#f000"] {
        assert_eq!(
            sampled_colour(&red, &[clear, "#ff0000"]).as_deref(),
            Some("#ff0000"),
            "{clear}"
        );
    }
}

#[test]
fn what_its_scene_cuts_off_is_not_under_the_point() {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        },
    );
    frame.id = "one".into();
    let mut child = filled(box_at(50.0, 20.0, 300.0, 60.0));
    child.id = "child".into();
    child.frame_id = Some("one".into());
    let mut engine = engine_with_scene(vec![child, frame]);
    engine.set_viewport(800.0, 600.0, 2.0);
    let under = |engine: &DrawEngine, x: f64| -> Vec<String> {
        let found = engine.sampled_at(x, 50.0);
        found.into_iter().map(|(el, _)| el.id).collect()
    };
    assert!(under(&engine, 70.0).contains(&"child".to_owned()));
    assert_eq!(under(&engine, 250.0), Vec::<String>::new());
    // At the edge itself both are there, and the painter has the edge to cut it off at.
    assert!(under(&engine, 100.0).contains(&"child".to_owned()));
    assert!(engine
        .sample_view(100.0, 50.0, &engine.sampled_at(100.0, 50.0))
        .frame_clips
        .contains_key("child"));
}

/// Nor is what goes out of sight with it: its label, and the rest of its group.
#[test]
fn what_is_cut_off_with_another_thing_is_not_under_the_point() {
    let mut frame = frame_at_origin(100.0);
    frame.id = "one".into();
    let mut child = filled(box_at(50.0, 20.0, 300.0, 60.0));
    child.id = "child".into();
    child.bound_text_id = Some("label".into());
    let mut label = text_at(170.0, 40.0, 60.0, 20.0);
    label.text = Some("words".into());
    label.id = "label".into();
    label.container_id = Some("child".into());
    let mut mate = filled(box_at(400.0, 20.0, 50.0, 60.0));
    mate.id = "mate".into();
    for element in [&mut child, &mut mate] {
        element.frame_id = Some("one".into());
        element.group_ids = vec!["g".into()];
    }
    let mut engine = engine_with_scene(vec![child, label, mate, frame]);
    engine.set_viewport(800.0, 600.0, 2.0);
    assert!(engine.sampled_at(200.0, 50.0).is_empty(), "the label");
    assert!(engine.sampled_at(425.0, 50.0).is_empty(), "the group");
}

/// Every way of writing a colour a board can hold: nothing checks one on its way in, and a
/// canvas paints them all.
#[test]
fn a_line_is_picked_whatever_way_its_colour_is_written() {
    let red = square(|_, _| [255, 0, 0, 255]);
    for own in [
        "red",
        "RED",
        "rgb(255 0 0)",
        "RGB(100%, 0%, 0%)",
        "rgba(255, 0, 0, 80%)",
        "hsl(0, 100%, 50%)",
        "hsla(1turn 100% 50% / 0.5)",
        "hwb(0 0% 0%)",
        "lab(54.29% 80.8 69.9)",
        "lch(54.29 106.8 40.86)",
        "oklab(62.8% 0.2249 0.1258)",
        "oklch(0.628 0.2577 29.23)",
    ] {
        assert_eq!(
            sampled_colour(&red, &[own, "#ffffff"]).as_deref(),
            Some(own),
            "{own}"
        );
    }
    let purple = square(|_, _| [102, 51, 153, 255]);
    assert_eq!(
        sampled_colour(&purple, &["darkslateblue", "rebeccapurple"]).as_deref(),
        Some("rebeccapurple")
    );
    // And one of those that paints nothing is no answer.
    for clear in ["rgba(255, 0, 0, 0%)", "hsl(0 100% 50% / 0)"] {
        assert_eq!(
            sampled_colour(&red, &[clear, "crimson"]).as_deref(),
            Some("crimson"),
            "{clear}"
        );
    }
}

#[test]
fn a_see_through_mark_is_painted_solid_whatever_way_its_colour_is_written() {
    let mut mark = filled(box_at(20.0, 20.0, 100.0, 100.0));
    mark.background_color = "hsl(0 100% 50% / 0.3)".into();
    let mut engine = engine_with_scene(vec![mark]);
    engine.set_viewport(800.0, 600.0, 2.0);
    let under = engine.sampled_at(60.0, 60.0);
    assert_eq!(under[0].0.background_color, "#ff0000");
    assert_eq!(under[0].1[1], "hsl(0 100% 50% / 0.3)");
}

#[test]
fn paper_named_by_a_word_is_that_paper() {
    let mut engine = engine_with_scene(vec![]);
    let mut theme = light_theme();
    theme.background = "ivory".into();
    engine.set_theme(theme);
    assert_eq!(engine.paper_colour(), "#fffff0");
}

/// A canvas paints more ways of writing a colour than the engine reads. One of a thing's
/// colours unread, the other is the answer only where it is what is there.
#[test]
fn a_colour_that_cannot_be_read_never_gives_the_other_one_for_it() {
    let red = square(|_, _| [255, 0, 0, 255]);
    let white = square(|_, _| [254, 255, 255, 255]);
    for unread in ["currentColor", "color(srgb 1 0 0)", "rgb(calc(255) 0 0)"] {
        for own in [[unread, "#ffffff"], ["#ffffff", unread]] {
            assert_eq!(
                sampled_colour(&red, &own).as_deref(),
                Some("#ff0000"),
                "{own:?}: the colour that is seen"
            );
            assert_eq!(
                sampled_colour(&white, &own).as_deref(),
                Some("#ffffff"),
                "{own:?}"
            );
        }
        // Nothing read at all: the pixel under the point, and no mean with what is round it.
        let edge = square(|x, _| {
            if x <= 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        assert_eq!(sampled_colour(&edge, &[unread]).as_deref(), Some("#ff0000"));
    }
}

/// The square reaches 2.5 pixels past the window. A thing painted only there is not on the
/// screen, so the screen has no edge to cut it off at, and its ink within a pixel of the
/// point answers.
#[test]
fn what_sticks_out_of_its_scene_just_past_the_window_is_cut_off_too() {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: -1000.0,
            y: 0.0,
            width: 982.0,
            height: 1000.0,
        },
    );
    frame.id = "scene".into();
    // Its ink ends 0.6 pixels left of the window, and its scene 1.8.
    let mut child = filled(box_at(-500.0, 200.0, 494.0, 600.0));
    child.id = "child".into();
    child.frame_id = Some("scene".into());
    let mut engine = engine_with_scene(vec![child, frame.clone()]);
    engine.set_viewport(300.0, 300.0, 1.0);
    engine.camera = Camera {
        x: 0.0,
        y: 0.0,
        scale: 0.1,
    };
    assert!(engine.paint_view().elements.is_empty(), "out of the window");
    let under = engine.sampled_at(0.0, 50.0);
    assert!(under.iter().any(|(el, _)| el.id == "child"));
    let view = engine.sample_view(0.0, 50.0, &under);
    assert_eq!(
        view.frame_clips.get("child"),
        Some(&frame_clip_bounds(&frame))
    );
}

/// What a browser does not paint is not answered as a colour: CSS Color 4, sections 4 to 9.
/// Commas are the old way of `rgb()` and `hsl()` alone, and it is stricter than the new one.
#[test]
fn what_a_browser_would_not_paint_is_no_colour() {
    let red = square(|_, _| [255, 0, 0, 255]);
    let answered: Vec<&str> = [
        // Never with commas.
        "hwb(0,0%,0%,0.5)",
        "hwb(0, 0%, 0%)",
        "lab(54.29%, 80.8, 69.9)",
        "lch(54.29, 106.8, 40.86)",
        "oklab(62.8%, 0.2249, 0.1258)",
        "oklch(0.628, 0.2577, 29.23)",
        // Commas and spaces mixed, and the slash with commas.
        "rgb(255, 0 0)",
        "rgb(255 0, 0)",
        "rgb(255 0 0, 0.5)",
        "rgba(255, 0, 0 / 0.5)",
        "hsla(0, 100%, 50% / 0.5)",
        // No slash, two, or one with nothing after it.
        "rgb(255 0 0 0.5)",
        "hwb(0 0% 0% 0.5)",
        "rgb(255 / 0 0)",
        "rgb(255 0 0 / 0.5 / 0.5)",
        "rgb(255 0 0 /)",
        // One missing between commas, or one too many.
        "rgb(255,,0,0)",
        "rgb(255, 0, 0,)",
        "rgb(,255, 0, 0)",
        "rgb(255, 0, 0, 1, 1)",
        "rgb(255 0)",
        // With commas: numbers or percentages and not both, no `none`, and `hsl` in percent.
        "rgb(100%, 0, 0)",
        "rgb(255, none, 0)",
        "rgba(255, 0, 0, none)",
        "hsl(none, 100%, 50%)",
        "hsl(0, 100, 50)",
        // A hue is an angle, and `none` has no unit.
        "hsl(0% 100% 50%)",
        "hsl(nonedeg 100% 50%)",
        "rgb(255 none% 0)",
        // No number of CSS, and no hex.
        "rgb(255. 0 0)",
        "rgb(255\u{a0}0 0)",
        "#ff0000\u{a0}",
        "#ff+0+0",
    ]
    .into_iter()
    .filter(|own| sampled_colour(&red, &[own, "#ffffff"]).as_deref() != Some("#ff0000"))
    .collect();
    assert_eq!(answered, Vec::<&str>::new());
}

/// The other side of it: all of these are painted.
#[test]
fn both_ways_of_writing_a_colour_function_are_read() {
    let red = square(|_, _| [255, 0, 0, 255]);
    for own in [
        "rgb(255,0,0)",
        "rgb( 255 , 0 , 0 , .8 )",
        "rgba(100%,0%,0%,80%)",
        "rgb(255 0 0/80%)",
        "rgb(100% 0 none)",
        "rgba(+255\t-0\n0e3 / 1)",
        "hsl(0deg,100%,50%,0.5)",
        "hsl(0 100 50)",
        "hsla(none 100% 50%)",
        "hsl(400grad 100% 50%)",
        "hwb(0 0 0 / 50%)",
        "oklch(62.8% 0.2577 29.23deg / 0.5)",
    ] {
        assert_eq!(
            sampled_colour(&red, &[own, "#ffffff"]).as_deref(),
            Some(own),
            "{own}"
        );
    }
}
