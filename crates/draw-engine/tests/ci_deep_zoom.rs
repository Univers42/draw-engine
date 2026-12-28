//! Depth: the zoom goes from 1% to 10,000%, and what a hand does at either end is what it
//! does at 100%.
//!
//! **No oracle.** Excalidraw stops at 10% and 3,000% (`camera.rs` › `MIN_ZOOM`), and its
//! thresholds — the least a drag must be to keep a shape, the smallest a text may be made —
//! are in drawing units, which is harmless over its range and not over this one: at
//! 10,000% two drawing units are two hundred pixels of drag.
//!
//! So this file is `ci_dynamic_size.rs`'s invariant, asked of whole gestures rather than of
//! one stroke: with dynamic size on, the scene a run of gestures makes at zoom `z` is the
//! scene they make at 100% with it off, `1/z` times over — the same elements, kept or
//! thrown away alike, each with every length multiplied.

mod common;
use common::*;
use draw_engine::*;

/// The scales at the two ends of the zoom — 1% and 10,000% — and the one the range had.
const SCALES: [f64; 3] = [100.0, 0.01, 10.0];

/// A browser's measure: widths in proportion to the font size (`ci_dynamic_size.rs`).
fn in_proportion(text: &str, font_size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let widest = lines.iter().map(|line| line.len()).max().unwrap_or(0);
    (
        widest as f64 * font_size * 0.5,
        lines.len() as f64 * font_size * TEXT_LINE_HEIGHT,
    )
}

/// What a browser does with a font it cannot shape: under a pixel it answers nothing, and
/// over a thousand it stops growing. Proportional in between.
fn like_a_browser(text: &str, font_size: f64) -> (f64, f64) {
    if font_size < 1.0 {
        return (0.0, 0.0);
    }
    in_proportion(text, font_size.min(1000.0))
}

fn made(zoom: f64, dynamic: bool, gestures: &dyn Fn(&mut DrawEngine)) -> Vec<DrawElement> {
    made_measuring(in_proportion, zoom, dynamic, gestures)
}

fn made_measuring(
    measure: fn(&str, f64) -> (f64, f64),
    zoom: f64,
    dynamic: bool,
    gestures: &dyn Fn(&mut DrawEngine),
) -> Vec<DrawElement> {
    let mut engine = engine_with_scene(vec![]);
    engine.set_measure_text(measure);
    engine.set_dynamic_size(dynamic);
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: zoom,
    });
    gestures(&mut engine);
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect()
}

fn drag(engine: &mut DrawEngine, tool: DrawTool, from: (f64, f64), to: (f64, f64)) {
    engine.set_tool(tool);
    engine.begin_pointer(from.0, from.1, false, false);
    for step in 1..=6 {
        let t = f64::from(step) / 6.0;
        engine.move_pointer(
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
            false,
            false,
        );
    }
    engine.end_pointer();
}

fn close(zoomed: f64, normal: f64, scale: f64) -> bool {
    let wanted = normal * scale;
    (zoomed - wanted).abs() <= 1e-6 * wanted.abs() + 1e-9 * scale
}

/// The invariant, over a whole run of gestures. Every difference is reported, at every
/// scale, rather than the first: what fails at 10,000% and not at 1% is half the finding.
fn assert_same_at_every_depth(what: &str, gestures: impl Fn(&mut DrawEngine)) {
    let normal = made(1.0, false, &gestures);
    let mut wrong: Vec<String> = Vec::new();
    for scale in SCALES {
        let percent = 100.0 / scale;
        let zoomed = made(1.0 / scale, true, &gestures);
        let kinds = |scene: &[DrawElement]| scene.iter().map(|e| e.kind).collect::<Vec<_>>();
        if kinds(&zoomed) != kinds(&normal) {
            wrong.push(format!(
                "at {percent}%: {:?} was made, and {:?} at 100%",
                kinds(&zoomed),
                kinds(&normal)
            ));
            continue;
        }
        for (z, n) in zoomed.iter().zip(&normal) {
            let mut lengths = vec![
                ("x", z.x, n.x),
                ("y", z.y, n.y),
                ("width", z.width, n.width),
                ("height", z.height, n.height),
                (
                    "fontSize",
                    z.font_size.unwrap_or(0.0),
                    n.font_size.unwrap_or(0.0),
                ),
            ];
            // A text has no outline: its width is whatever the style was, and means nothing.
            if z.kind != DrawElementType::Text {
                lengths.push(("strokeWidth", z.stroke_width, n.stroke_width));
            }
            let (zp, np) = (
                z.points.clone().unwrap_or_default(),
                n.points.clone().unwrap_or_default(),
            );
            if zp.len() != np.len() {
                wrong.push(format!(
                    "at {percent}%: a {:?} has {} points, and {} at 100%",
                    z.kind,
                    zp.len(),
                    np.len()
                ));
            } else if let Some(last) = np.len().checked_sub(1) {
                lengths.push(("last point's x", zp[last][0], np[last][0]));
                lengths.push(("last point's y", zp[last][1], np[last][1]));
            }
            for (name, zoomed, normal) in lengths {
                if !close(zoomed, normal, scale) {
                    wrong.push(format!(
                        "at {percent}%: a {:?}'s {name} is {zoomed}, and {normal} at 100% — {} times over, not {scale}",
                        z.kind,
                        zoomed / normal,
                    ));
                }
            }
            if z.text != n.text {
                wrong.push(format!(
                    "at {percent}%: a {:?} reads {:?}, and {:?} at 100%",
                    z.kind, z.text, n.text
                ));
            }
            if z.auto_resize != n.auto_resize {
                wrong.push(format!(
                    "at {percent}%: a {:?}'s box is {:?}, and {:?} at 100%",
                    z.kind, z.auto_resize, n.auto_resize
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{what}:\n  {}", wrong.join("\n  "));
}

#[test]
fn a_small_shape_is_kept_at_every_depth_and_a_click_is_not_one() {
    for tool in [DrawTool::Rectangle, DrawTool::Diamond, DrawTool::Ellipse] {
        // Thirty pixels across: a small box, plainly meant.
        assert_same_at_every_depth("a small shape", |engine| {
            drag(engine, tool, (100.0, 100.0), (130.0, 120.0));
        });
        let kept = made(100.0, true, &|engine| {
            drag(engine, tool, (100.0, 100.0), (130.0, 120.0));
        });
        assert_eq!(
            kept.len(),
            1,
            "{tool:?}: thirty pixels at 10,000% is a shape"
        );
        // One pixel: a click that wobbled, at any zoom.
        assert_same_at_every_depth("a click", |engine| {
            drag(engine, tool, (100.0, 100.0), (101.0, 101.0));
        });
    }
}

#[test]
fn a_frame_is_kept_at_every_depth() {
    assert_same_at_every_depth("a frame", |engine| {
        drag(engine, DrawTool::Frame, (100.0, 100.0), (300.0, 220.0));
    });
    let kept = made(100.0, true, &|engine| {
        drag(engine, DrawTool::Frame, (100.0, 100.0), (300.0, 220.0));
    });
    assert_eq!(kept.len(), 1, "two hundred pixels at 10,000% is a frame");
    // Ten pixels is not, anywhere.
    assert_same_at_every_depth("a frame too small to hold anything", |engine| {
        drag(engine, DrawTool::Frame, (100.0, 100.0), (110.0, 110.0));
    });
}

#[test]
fn a_text_box_dragged_out_is_a_column_at_every_depth() {
    assert_same_at_every_depth("a dragged text box", |engine| {
        drag(engine, DrawTool::Text, (100.0, 100.0), (220.0, 100.0));
        engine.update_text_edit("one two three four five six");
        engine.commit_text_edit("one two three four five six", true);
    });
    let column = made(100.0, true, &|engine| {
        drag(engine, DrawTool::Text, (100.0, 100.0), (220.0, 100.0));
        engine.update_text_edit("one two three four five six");
        engine.commit_text_edit("one two three four five six", true);
    });
    assert_eq!(
        column[0].auto_resize,
        Some(false),
        "a hundred and twenty pixels of drag is a column, at 10,000% too"
    );
}

#[test]
fn a_label_typed_into_a_shape_sits_in_it_the_same_at_every_depth() {
    assert_same_at_every_depth("a labelled rectangle", |engine| {
        drag(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 220.0));
        assert!(engine.edit_selected_text(), "Enter opens the label");
        engine.update_text_edit("label");
        engine.commit_text_edit("label", true);
    });
    // A label too long for its shape grows it, and by the same amount on screen.
    assert_same_at_every_depth("a rectangle grown by its label", |engine| {
        drag(engine, DrawTool::Ellipse, (100.0, 100.0), (160.0, 140.0));
        assert!(engine.edit_selected_text(), "Enter opens the label");
        engine.update_text_edit("a label longer than the shape");
        engine.commit_text_edit("a label longer than the shape", true);
    });
}

#[test]
fn a_note_and_what_is_written_on_it_are_the_same_at_every_depth() {
    let write = |engine: &mut DrawEngine, text: &str| {
        engine.set_tool(DrawTool::StickyNote);
        engine.begin_pointer(225.0, 225.0, false, false);
        engine.end_pointer();
        engine.update_text_edit(text);
        engine.commit_text_edit(text, true);
    };
    assert_same_at_every_depth("a note", |engine| write(engine, "Hi"));
    // Enough words that the fit has to step the size down.
    assert_same_at_every_depth("a crowded note", |engine| {
        write(
            engine,
            "one two three four five six seven eight nine ten eleven twelve thirteen",
        )
    });
    // And a note dragged out to its own size.
    assert_same_at_every_depth("a dragged note", |engine| {
        drag(engine, DrawTool::StickyNote, (100.0, 100.0), (320.0, 280.0));
        engine.update_text_edit("Hi");
        engine.commit_text_edit("Hi", true);
    });
}

#[test]
fn an_arrow_between_two_shapes_binds_the_same_at_every_depth() {
    assert_same_at_every_depth("a bound arrow", |engine| {
        drag(engine, DrawTool::Rectangle, (100.0, 100.0), (200.0, 180.0));
        drag(engine, DrawTool::Ellipse, (400.0, 300.0), (520.0, 400.0));
        drag(engine, DrawTool::Arrow, (150.0, 140.0), (460.0, 350.0));
    });
}

#[test]
fn a_text_can_be_made_smaller_at_every_depth() {
    let shrink = |engine: &mut DrawEngine| {
        engine.set_tool(DrawTool::Text);
        engine.begin_pointer(225.0, 225.0, false, false);
        engine.end_pointer();
        engine.update_text_edit("Hydrawn");
        engine.commit_text_edit("Hydrawn", true);
        let zoom = engine.camera.scale;
        let text = engine.get_scene()[0].clone();
        engine.set_tool(DrawTool::Select);
        engine.select_all();
        // The south-east handle — the ring sits eight pixels out of the corner — dragged a
        // third of the way to the north-west one.
        let from = handle_world(&text, HandleKind::Se);
        let to = handle_world(&text, HandleKind::Nw);
        let at = |t: f64| {
            (
                (from.x + (to.x - from.x) * t) * zoom + 8.0,
                (from.y + (to.y - from.y) * t) * zoom + 8.0,
            )
        };
        engine.begin_pointer(at(0.0).0, at(0.0).1, false, false);
        for step in 1..=4 {
            let (x, y) = at(f64::from(step) / 12.0);
            engine.move_pointer(x, y, false, false);
        }
        engine.end_pointer();
    };
    assert_same_at_every_depth("a text made smaller", shrink);
    let smaller = made(100.0, true, &shrink);
    assert!(
        smaller[0].font_size.unwrap() < 0.2 * 0.9,
        "a text typed at 10,000% and dragged smaller is smaller: {:?}",
        smaller[0].font_size
    );
}

/// Nothing asks a browser for a font it cannot shape. A text typed at 10,000% is a fifth of
/// a unit tall, and one typed at 1% two thousand: both are measured as the text they stand
/// for at 100%, twenty units tall, and the answer scaled.
#[test]
fn a_text_at_either_end_is_measured_at_a_size_a_browser_can_shape() {
    let write = |engine: &mut DrawEngine| {
        engine.set_tool(DrawTool::Text);
        engine.begin_pointer(225.0, 225.0, false, false);
        engine.end_pointer();
        engine.update_text_edit("Hydrawn");
        engine.commit_text_edit("Hydrawn", true);
    };
    let normal = made_measuring(like_a_browser, 1.0, false, &write);
    for scale in [0.01, 100.0] {
        let zoomed = made_measuring(like_a_browser, 1.0 / scale, true, &write);
        for (name, zoomed, normal) in [
            ("width", zoomed[0].width, normal[0].width),
            ("height", zoomed[0].height, normal[0].height),
        ] {
            assert!(
                close(zoomed, normal, scale),
                "a text typed at {}%: its {name} is {zoomed}, and {normal} at 100%",
                100.0 / scale
            );
        }
    }
}

/// And the font it is drawn in is that same one, scaled on the canvas — a canvas cannot
/// rasterise a font of a fifth of a pixel either.
#[test]
fn a_text_is_shaped_in_the_font_it_stands_for_at_100_percent() {
    use draw_engine::text::font::shaped;
    use draw_engine::text::FontKey;
    let font = |size: f64| FontKey::new(1, size);
    // Nothing made at depth: the font as it is.
    assert_eq!(shaped(font(20.0), 1.0), (font(20.0), 1.0));
    // Typed at 10,000% and at 1%: twenty pixels, drawn a hundredth and a hundred times over.
    let (near, by) = shaped(font(0.2), 0.01);
    assert!((near.size() - 20.0).abs() < 1e-9 && by == 0.01);
    let (far, by) = shaped(font(2000.0), 100.0);
    assert!((far.size() - 20.0).abs() < 1e-9 && by == 100.0);
    // A text with no scale that is still out of a browser's reach — dragged down to
    // nothing, or pasted in — is shaped at a size it has and scaled the rest of the way.
    for size in [0.05, 0.5, 4000.0] {
        let (set, by) = shaped(font(size), 1.0);
        assert!(
            (1.0..=1000.0).contains(&set.size()),
            "{size}px is set as {}px",
            set.size()
        );
        assert!((set.size() * by - size).abs() < 1e-9 * size.max(1.0));
    }
}

/// A freehand stroke drawn at 10,000% is filled from the outline of the stroke it stands
/// for at 100% — its wave, its taper — a hundredth the size. Built in its own units, the
/// outline was simplified to a third of a *unit*, thirty pixels there: a wave fourteen
/// pixels high came out a straight hairline.
#[test]
fn a_freehand_wave_drawn_at_10_000_percent_keeps_its_wave() {
    use draw_engine::render::path_data::freehand_outline;
    let wave = |engine: &mut DrawEngine| {
        engine.set_tool(DrawTool::Freedraw);
        engine.begin_pointer(100.0, 300.0, false, false);
        for step in 1..=24 {
            let t = f64::from(step);
            engine.move_pointer(
                100.0 + t * 10.0,
                300.0 + (t * 0.8).sin() * 14.0,
                false,
                false,
            );
        }
        engine.end_pointer();
    };
    let extent = |outline: &[[f64; 2]]| {
        let ys = outline.iter().map(|p| p[1]);
        ys.clone().fold(f64::NEG_INFINITY, f64::max) - ys.fold(f64::INFINITY, f64::min)
    };
    let normal = &made(1.0, false, &wave)[0];
    let (at_100, by) = freehand_outline(
        normal.points.as_deref().unwrap(),
        normal.stroke_width,
        1.0,
        1.0,
    );
    assert_eq!(by, 1.0);
    for zoom in [100.0, 0.01] {
        let zoomed = &made(zoom, true, &wave)[0];
        let (outline, by) = freehand_outline(
            zoomed.points.as_deref().unwrap(),
            zoomed.stroke_width,
            zoomed.size_scale.unwrap(),
            zoom,
        );
        assert_eq!(by, 1.0 / zoom, "drawn at the scale it was made at");
        assert_eq!(
            outline.len(),
            at_100.len(),
            "at {}%: the same outline, point for point",
            zoom * 100.0
        );
        for (z, n) in outline.iter().zip(&at_100) {
            assert!(
                (z[0] - n[0]).abs() < 1e-6 && (z[1] - n[1]).abs() < 1e-6,
                "at {}%: an outline point is {z:?}, and {n:?} at 100%",
                zoom * 100.0
            );
        }
        // On screen — the outline's height, times its scale, times the zoom — the wave is
        // as high as the one drawn at 100%, and that one is a wave.
        let on_screen = extent(&outline) * by * zoom;
        assert!(
            (on_screen - extent(&at_100)).abs() < 1e-6 && on_screen > 15.0,
            "at {}%: the wave is {on_screen} pixels high on screen, and {} at 100%",
            zoom * 100.0,
            extent(&at_100)
        );
    }
}
