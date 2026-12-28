//! Depth: the board is the same board however far in or out the camera is.
//!
//! Excalidraw's camera runs from 10% to 3000% (`MIN_ZOOM`, `MAX_ZOOM`), and inside that
//! range this engine is held to it, constant for constant. Past it there is no oracle,
//! and the owner's rule (2026-12-28, "the depth entirely infinite") is the only one that
//! needs no second design: **past the oracle's range, the board behaves on screen exactly
//! as it does at the oracle's limit.** A hand that makes the same movements on the same
//! screen makes the same drawing, a thousand times smaller or larger in board units.
//!
//! So every test here runs one session twice — the same presses at the same pixels — once
//! at the oracle's limit and once far past it, and asks for the second scene to be the
//! first with every length multiplied by the ratio of the two zooms. Whatever still
//! thinks in fixed board units fails it: a draft thrown away because it is "under 2
//! units", an arrow that cannot reach a shape "15 units" away, a label padded by 5, a font
//! that may not go under 1.
//!
//! Both ways, and with Dynamic size on and off: off, the oracle's limit has no
//! `size_scale` and depth gives one, which is the same rule seen from the element's side.

mod common;
use common::*;
use draw_engine::engine::ArrowType;
use draw_engine::*;
use serde_json::Value;

/// The oracle's two limits, and how far past each a session is taken.
const DEEP: [(f64, f64); 2] = [(30.0, 1e4), (0.1, 1e-4)];

/// A browser's measure: glyph widths in proportion to the font size, as
/// `ci_dynamic_size`'s. The shared hook adds a fixed 4 a line, which no font does.
fn in_proportion(text: &str, font_size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let widest = lines.iter().map(|line| line.len()).max().unwrap_or(0);
    (
        widest as f64 * font_size * 0.5,
        lines.len() as f64 * font_size * TEXT_LINE_HEIGHT,
    )
}

fn engine_at(zoom: f64, dynamic: bool) -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_measure_text(in_proportion);
    engine.set_dynamic_size(dynamic);
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: zoom,
    });
    engine
}

/// A press at `from`, eight moves to `to`, and the release.
fn drag(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    engine.begin_pointer(from.0, from.1, false, false);
    for step in 1..=8 {
        let t = f64::from(step) / 8.0;
        engine.move_pointer(
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
            false,
            false,
        );
    }
    engine.end_pointer();
}

fn draw(engine: &mut DrawEngine, tool: DrawTool, from: (f64, f64), to: (f64, f64)) {
    engine.set_tool(tool);
    drag(engine, from, to);
}

fn click(engine: &mut DrawEngine, at: (f64, f64)) {
    engine.begin_pointer(at.0, at.1, false, false);
    engine.end_pointer();
}

/// Types into whatever the last gesture opened for typing.
fn type_text(engine: &mut DrawEngine, text: &str) {
    engine.update_text_edit(text);
    engine.commit_text_edit(text, true);
}

/// The fields that are lengths in board units, and so scale with the session.
const LENGTHS: [&str; 12] = [
    "x",
    "y",
    "width",
    "height",
    "strokeWidth",
    "fontSize",
    "sizeScale",
    "points",
    "cornerRadius",
    "baseHeight",
    "baseFontSize",
    "fixedSegments",
];

/// What changes with every run and says nothing of the drawing.
const VOLATILE: [&str; 5] = ["seed", "version", "versionNonce", "updated", "index"];

fn scaled(value: &Value, by: f64) -> Value {
    match value {
        Value::Number(n) => serde_json::json!(n.as_f64().expect("a number") * by),
        Value::Array(items) => Value::Array(items.iter().map(|item| scaled(item, by)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), scaled(item, by)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The live scene as a person would describe it: every length divided by `unit`, every
/// id replaced by the order its element was made in, and the run's own stamps dropped.
fn described(engine: &DrawEngine, unit: f64) -> Vec<Value> {
    let live: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect();
    let ids: Vec<String> = live.iter().map(|element| element.id.clone()).collect();
    let name = |id: &str| {
        ids.iter()
            .position(|known| known == id)
            .map(|at| format!("#{at}"))
    };
    fn rename(value: &Value, name: &dyn Fn(&str) -> Option<String>) -> Value {
        match value {
            Value::String(text) => Value::String(name(text).unwrap_or_else(|| text.clone())),
            Value::Array(items) => Value::Array(items.iter().map(|v| rename(v, name)).collect()),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), rename(item, name)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    live.iter()
        .map(|element| {
            let Value::Object(map) = serde_json::to_value(element).expect("an element") else {
                unreachable!("an element is an object");
            };
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                if VOLATILE.contains(&key.as_str()) {
                    continue;
                }
                let mut value = rename(&value, &name);
                if LENGTHS.contains(&key.as_str()) {
                    value = scaled(&value, 1.0 / unit);
                }
                // An element with no scale of its own is one at 1.
                if key == "sizeScale" && value.is_null() {
                    value = serde_json::json!(1.0 / unit);
                }
                out.insert(key, value);
            }
            out.entry("sizeScale")
                .or_insert_with(|| serde_json::json!(1.0 / unit));
            Value::Object(out)
        })
        .collect()
}

/// The first place two descriptions part, in words.
fn difference(at: &str, limit: &Value, deep: &Value) -> Option<String> {
    match (limit, deep) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64()?, b.as_f64()?);
            let close = (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()));
            (!close).then(|| format!("{at}: {a} at the limit, {b} at depth"))
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!(
                    "{at}: {} items at the limit, {} at depth",
                    a.len(),
                    b.len()
                ));
            }
            a.iter()
                .zip(b)
                .enumerate()
                .find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find_map(|key| {
                let null = Value::Null;
                difference(
                    &format!("{at}.{key}"),
                    a.get(key).unwrap_or(&null),
                    b.get(key).unwrap_or(&null),
                )
            })
        }
        (a, b) => (a != b).then(|| format!("{at}: {a} at the limit, {b} at depth")),
    }
}

/// The rule, for one session: at each of the oracle's limits and far past it, with
/// Dynamic size on and off, the same presses make the same drawing.
fn assert_the_same_at_depth(what: &str, session: impl Fn(&mut DrawEngine)) {
    for (limit, past) in DEEP {
        for dynamic in [true, false] {
            let how = format!(
                "{what}, {}% against {}%, dynamic size {}",
                limit * 100.0,
                limit * past * 100.0,
                if dynamic { "on" } else { "off" }
            );
            let mut at_limit = engine_at(limit, dynamic);
            session(&mut at_limit);
            let mut at_depth = engine_at(limit * past, dynamic);
            session(&mut at_depth);
            // A board unit at depth is `1 / past` of one at the limit.
            let limit_scene = described(&at_limit, 1.0);
            let depth_scene = described(&at_depth, 1.0 / past);
            assert!(
                !limit_scene.is_empty() || what.contains("nothing"),
                "{how}: the session drew nothing at the limit"
            );
            if let Some(parted) = difference(
                "scene",
                &Value::Array(limit_scene),
                &Value::Array(depth_scene),
            ) {
                panic!("{how}\n  {parted}");
            }
            let held = |engine: &DrawEngine| engine.get_selection().len();
            assert_eq!(held(&at_limit), held(&at_depth), "{how}: the selection");
            // And what each may paint into — its box, half its outline, the wander of
            // its sketch, an arrowhead's reach — is the same room, scaled: it is what
            // decides whether an element is drawn at all at the edge of the view.
            let room = |engine: &DrawEngine, unit: f64| -> Vec<[f64; 4]> {
                engine
                    .get_scene()
                    .iter()
                    .filter(|element| !element.is_deleted)
                    .map(draw_engine::render::bounds::render_bounds)
                    .map(|b| {
                        [
                            b.min_x / unit,
                            b.min_y / unit,
                            b.max_x / unit,
                            b.max_y / unit,
                        ]
                    })
                    .collect()
            };
            for (i, (limit, depth)) in room(&at_limit, 1.0)
                .iter()
                .zip(room(&at_depth, 1.0 / past))
                .enumerate()
            {
                for (a, b) in limit.iter().zip(depth) {
                    assert!(
                        (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs())),
                        "{how}: element #{i} may paint into {limit:?} at the limit, {depth:?} at depth"
                    );
                }
            }
        }
    }
}

// ------------------------------------------------------------------ drawing

#[test]
fn shapes_are_drawn_the_same() {
    assert_the_same_at_depth("three shapes", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 220.0));
        draw(engine, DrawTool::Diamond, (340.0, 100.0), (480.0, 240.0));
        draw(engine, DrawTool::Ellipse, (520.0, 120.0), (700.0, 200.0));
    });
}

#[test]
fn a_press_with_no_drag_draws_nothing() {
    assert_the_same_at_depth(
        "nothing: a shape tool pressed and let go a pixel on",
        |engine| {
            draw(engine, DrawTool::Rectangle, (100.0, 100.0), (101.0, 101.0));
            draw(engine, DrawTool::Ellipse, (300.0, 100.0), (300.5, 100.5));
        },
    );
}

#[test]
fn a_small_shape_is_still_a_shape() {
    // 70px on screen at 3000% is 2.3 board units: past the oracle's "under 2 is a slip".
    assert_the_same_at_depth("a shape 70px across", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (170.0, 170.0));
    });
}

#[test]
fn a_stroke_is_drawn_the_same() {
    assert_the_same_at_depth("a freehand wave", |engine| {
        engine.set_tool(DrawTool::Freedraw);
        engine.begin_pointer(100.0, 300.0, false, false);
        for step in 1..=60 {
            let x = 100.0 + f64::from(step) * 6.0;
            let y = 300.0 + (f64::from(step) / 4.0).sin() * 40.0;
            engine.move_pointer(x, y, false, false);
        }
        engine.end_pointer();
    });
}

#[test]
fn a_line_and_an_arrow_are_drawn_the_same() {
    assert_the_same_at_depth("a line and a free arrow", |engine| {
        draw(engine, DrawTool::Line, (100.0, 100.0), (300.0, 180.0));
        draw(engine, DrawTool::Arrow, (100.0, 300.0), (360.0, 340.0));
    });
}

// ------------------------------------------------------------------ text

#[test]
fn a_text_is_typed_the_same() {
    assert_the_same_at_depth("a text typed at a click", |engine| {
        engine.set_tool(DrawTool::Text);
        click(engine, (200.0, 200.0));
        type_text(engine, "Hello there\nsecond line");
    });
}

#[test]
fn a_label_is_laid_out_the_same() {
    assert_the_same_at_depth("a shape with a label that wraps", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 220.0));
        engine.handle_double_click(200.0, 160.0);
        type_text(engine, "a label long enough that it has to wrap in its box");
    });
}

// ------------------------------------------------------------------ joining

#[test]
fn an_arrow_finds_the_shapes_it_is_drawn_between() {
    assert_the_same_at_depth("two shapes and an arrow between them", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (260.0, 200.0));
        draw(engine, DrawTool::Ellipse, (480.0, 100.0), (640.0, 200.0));
        // Pressed just off the first and let go just off the second: near enough to hold.
        draw(engine, DrawTool::Arrow, (268.0, 150.0), (472.0, 150.0));
    });
}

#[test]
fn an_arrow_drawn_from_inside_one_shape_to_inside_another_keeps_its_gaps() {
    // Pressed and let go well inside each, so it holds both at any zoom — the reach is
    // not in question here, the gap it keeps from each outline is.
    assert_the_same_at_depth(
        "an arrow from inside a box to inside an ellipse",
        |engine| {
            draw(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 260.0));
            draw(engine, DrawTool::Ellipse, (500.0, 300.0), (720.0, 480.0));
            draw(engine, DrawTool::Arrow, (240.0, 200.0), (560.0, 380.0));
            // And the box moved: the arrow is routed again from its anchors.
            engine.set_tool(DrawTool::Select);
            engine.clear_selection();
            drag(engine, (102.0, 180.0), (82.0, 120.0));
        },
    );
}

#[test]
fn a_text_is_scaled_by_its_corner_the_same() {
    assert_the_same_at_depth("a text made smaller by its corner", |engine| {
        engine.set_tool(DrawTool::Text);
        click(engine, (200.0, 200.0));
        type_text(engine, "Shrink me");
        engine.set_tool(DrawTool::Select);
        let text = engine.get_scene().remove(0);
        let corner = world_to_screen(engine.camera, text.x + text.width, text.y + text.height);
        // The handle is drawn a few pixels out from the corner it holds.
        drag(
            engine,
            (corner.x + 6.0, corner.y + 6.0),
            (corner.x - 60.0, corner.y - 9.0),
        );
    });
}

#[test]
fn a_size_and_a_width_picked_in_the_panel_are_the_same_pick() {
    assert_the_same_at_depth("a text given size 36 and a shape made bold", |engine| {
        engine.set_tool(DrawTool::Text);
        click(engine, (200.0, 200.0));
        type_text(engine, "Bigger");
        engine.select_all();
        engine.set_font_size(36.0);
        engine.step_font_size(true);
        draw(engine, DrawTool::Rectangle, (400.0, 100.0), (600.0, 220.0));
        engine.apply_style(DrawElementStylePatch {
            stroke_width: Some(4.0),
            ..Default::default()
        });
    });
}

// ------------------------------------------------------------------ selecting and moving

/// Found in review: a size in a style patch was written as the world's while the panel's
/// own setter wrote it in the text's units — the same "36" two sizes ten thousand apart.
#[test]
fn a_size_given_in_a_style_is_the_size_picked_in_the_panel() {
    assert_the_same_at_depth("a text given size 36 through a style", |engine| {
        engine.set_tool(DrawTool::Text);
        click(engine, (200.0, 200.0));
        type_text(engine, "Bigger");
        engine.select_all();
        engine.apply_style(DrawElementStylePatch {
            font_size: Some(36.0),
            ..Default::default()
        });
    });
    // And the two routes agree, which the sessions above could both be wrong about.
    let size_by = |style: bool| {
        let mut engine = engine_at(300_000.0, false);
        engine.set_tool(DrawTool::Text);
        click(&mut engine, (200.0, 200.0));
        type_text(&mut engine, "Bigger");
        engine.select_all();
        if style {
            engine.apply_style(DrawElementStylePatch {
                font_size: Some(36.0),
                ..Default::default()
            });
        } else {
            engine.set_font_size(36.0);
        }
        engine.get_scene()[0].font_size
    };
    assert_eq!(size_by(true), size_by(false));
}

/// Found in review: "has it a height worth a ratio" was a hundredth of a world unit, and a
/// shape made far in is all under that — so Shift, which keeps a shape's proportions,
/// kept none.
#[test]
fn a_shape_resized_with_shift_keeps_its_proportions_the_same() {
    assert_the_same_at_depth("a corner dragged out with Shift held", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 220.0));
        engine.set_tool(DrawTool::Select);
        engine.begin_pointer(306.0, 226.0, false, false);
        for step in 1..=8 {
            let t = f64::from(step) / 8.0;
            engine.move_pointer(306.0 + 200.0 * t, 226.0 + 10.0 * t, true, false);
        }
        engine.end_pointer();
    });
}

#[test]
fn a_marquee_takes_what_it_covers_and_the_keys_move_it() {
    assert_the_same_at_depth("a marquee, then an arrow key", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (260.0, 200.0));
        draw(engine, DrawTool::Rectangle, (400.0, 100.0), (560.0, 200.0));
        engine.set_tool(DrawTool::Select);
        engine.clear_selection();
        drag(engine, (80.0, 80.0), (280.0, 220.0));
        let step = engine.nudge_step(false);
        engine.nudge_selection(step, 0.0);
        let leap = engine.nudge_step(true);
        engine.nudge_selection(0.0, leap);
    });
}

#[test]
fn a_copy_is_pasted_the_same_step_aside() {
    assert_the_same_at_depth("a copy pasted where no pointer is", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (260.0, 200.0));
        let copied = engine.copy_selection().expect("something is held");
        assert!(engine.paste_json(Some(&copied), None));
    });
}

#[test]
fn a_shape_is_resized_and_turned_the_same() {
    assert_the_same_at_depth("a corner dragged in, then the turn handle", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (300.0, 260.0));
        engine.set_tool(DrawTool::Select);
        // The handle sits outside the corner; the corner is dragged almost shut.
        drag(engine, (306.0, 266.0), (106.5, 106.5));
    });
}

#[test]
fn a_frame_takes_what_is_drawn_in_it() {
    assert_the_same_at_depth("a frame round a shape", |engine| {
        draw(engine, DrawTool::Rectangle, (140.0, 140.0), (260.0, 220.0));
        draw(engine, DrawTool::Frame, (100.0, 100.0), (400.0, 300.0));
    });
}

#[test]
fn a_shape_from_the_palette_lands_the_same() {
    assert_the_same_at_depth("a default shape placed at a point", |engine| {
        engine.insert_default_shape(DrawElementType::Rectangle, 400.0, 300.0);
    });
}

// ------------------------------------------------------------------ the rest of the tools

#[test]
fn a_sticky_note_is_dropped_and_written_the_same() {
    assert_the_same_at_depth(
        "a note dropped with a click, and one dragged out",
        |engine| {
            engine.set_tool(DrawTool::StickyNote);
            click(engine, (200.0, 200.0));
            type_text(engine, "remember the milk and the other thing too");
            draw(engine, DrawTool::StickyNote, (420.0, 100.0), (640.0, 300.0));
            type_text(engine, "a second");
        },
    );
}

/// Found in review: the two changes this file's rule was merged from each scaled the
/// note's floor, and merged they scaled it twice — a note made far in could not be made
/// smaller, it sprang out to its floor times the scale again.
#[test]
fn a_note_is_made_as_small_as_a_note_goes_the_same() {
    assert_the_same_at_depth(
        "a written note and a blank one, each dragged shut",
        |engine| {
            // A note is square: this one ends at (400, 400), its corner handle just outside.
            draw(engine, DrawTool::StickyNote, (100.0, 100.0), (400.0, 380.0));
            type_text(engine, "milk");
            engine.set_tool(DrawTool::Select);
            drag(engine, (406.0, 406.0), (110.0, 110.0));

            draw(engine, DrawTool::StickyNote, (500.0, 100.0), (800.0, 380.0));
            type_text(engine, "");
            engine.set_tool(DrawTool::Select);
            drag(engine, (806.0, 406.0), (510.0, 110.0));
        },
    );
}

#[test]
fn an_elbow_arrow_is_routed_the_same() {
    assert_the_same_at_depth("an elbow arrow between two shapes", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (240.0, 180.0));
        draw(engine, DrawTool::Rectangle, (460.0, 300.0), (600.0, 380.0));
        engine.set_arrow_type(ArrowType::Elbow);
        draw(engine, DrawTool::Arrow, (246.0, 140.0), (530.0, 294.0));
    });
}

#[test]
fn a_path_clicked_point_by_point_is_the_same() {
    assert_the_same_at_depth("a line placed by four clicks", |engine| {
        engine.set_tool(DrawTool::Line);
        click(engine, (100.0, 100.0));
        engine.move_pointer(200.0, 160.0, false, false);
        click(engine, (200.0, 160.0));
        engine.move_pointer(300.0, 110.0, false, false);
        click(engine, (300.0, 110.0));
        engine.move_pointer(380.0, 220.0, false, false);
        click(engine, (380.0, 220.0));
        engine.finish_linear();
    });
}

#[test]
fn a_column_of_text_wraps_the_same() {
    assert_the_same_at_depth("a text box dragged out and filled", |engine| {
        draw(engine, DrawTool::Text, (100.0, 100.0), (260.0, 130.0));
        type_text(engine, "a column of words that has to wrap more than once");
    });
}

#[test]
fn a_text_box_is_not_a_slip_of_the_hand() {
    // 9px of wobble on a click is a click; at 3000% it is a third of a board unit.
    assert_the_same_at_depth("a text tool pressed and let go 9px on", |engine| {
        draw(engine, DrawTool::Text, (100.0, 100.0), (109.0, 100.0));
        type_text(engine, "one line, however long it runs on");
    });
}

#[test]
fn an_arrows_label_is_laid_out_the_same() {
    assert_the_same_at_depth("an arrow with a label", |engine| {
        draw(engine, DrawTool::Arrow, (100.0, 200.0), (420.0, 200.0));
        engine.handle_double_click(260.0, 200.0);
        type_text(engine, "calls");
    });
}

#[test]
fn pasted_text_is_laid_out_the_same() {
    assert_the_same_at_depth("three lines pasted as text", |engine| {
        // Where the pointer is, which a host hands over in board units.
        let at = engine.screen_to_world(300.0, 200.0);
        assert!(engine.paste_text("first\nsecond line\nthird", Some((at.x, at.y))));
    });
}

#[test]
fn a_lasso_takes_what_it_loops() {
    assert_the_same_at_depth("a loop round one of two shapes, deleted", |engine| {
        draw(engine, DrawTool::Rectangle, (184.0, 190.0), (280.0, 262.0));
        draw(engine, DrawTool::Rectangle, (500.0, 190.0), (596.0, 262.0));
        engine.set_tool(DrawTool::Lasso);
        engine.begin_pointer(150.0, 160.0, false, false);
        for (x, y) in [
            (232.0, 150.0),
            (310.0, 164.0),
            (330.0, 226.0),
            (312.0, 290.0),
            (230.0, 304.0),
            (150.0, 288.0),
            (132.0, 224.0),
            (150.0, 160.0),
        ] {
            engine.move_pointer(x, y, false, false);
        }
        engine.end_pointer();
        engine.delete_selection();
    });
}

#[test]
fn an_eraser_swept_over_a_shape_takes_it() {
    assert_the_same_at_depth("an eraser across one of two shapes", |engine| {
        draw(engine, DrawTool::Rectangle, (184.0, 190.0), (280.0, 262.0));
        draw(engine, DrawTool::Rectangle, (500.0, 190.0), (596.0, 262.0));
        draw(engine, DrawTool::Eraser, (160.0, 225.0), (300.0, 225.0));
    });
}

#[test]
fn a_shape_dragged_takes_its_arrow_and_an_end_dropped_near_a_shape_holds_it() {
    assert_the_same_at_depth("an arrow's end dragged to a third shape", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 100.0), (220.0, 180.0));
        draw(engine, DrawTool::Rectangle, (400.0, 100.0), (520.0, 180.0));
        draw(engine, DrawTool::Rectangle, (400.0, 360.0), (520.0, 440.0));
        draw(engine, DrawTool::Arrow, (226.0, 140.0), (394.0, 140.0));
        engine.set_tool(DrawTool::Select);
        // The second shape, moved: its arrow follows.
        engine.clear_selection();
        drag(engine, (460.0, 102.0), (480.0, 60.0));
    });
}

#[test]
fn a_flowchart_grows_the_same() {
    assert_the_same_at_depth("a node grown to the right of a shape", |engine| {
        draw(engine, DrawTool::Rectangle, (100.0, 200.0), (240.0, 270.0));
        engine.flowchart_create(LinkDirection::Right);
        engine.flowchart_commit();
    });
}

#[test]
fn the_grid_holds_what_is_drawn_the_same() {
    assert_the_same_at_depth("a shape drawn on the grid", |engine| {
        let mut grid = engine.grid();
        grid.enabled = true;
        grid.snap = true;
        engine.set_grid(grid);
        // A cell is 20 board units, which is 600px at 3000% and 2px at 10%: one shape
        // wide enough to hold a cell at the first, and it holds hundreds at the second.
        draw(engine, DrawTool::Rectangle, (16.0, 8.0), (712.0, 664.0));
    });
}

// ------------------------------------------------------------------ the camera itself

/// The unit is exactly 1 wherever the oracle goes: nothing inside its range is touched.
#[test]
fn the_unit_is_one_anywhere_the_oracle_goes() {
    for zoom in [0.1, 0.11, 0.5, 1.0, 2.159, 29.99, 30.0] {
        assert_eq!(depth_unit(zoom), 1.0, "at {zoom}");
        assert_eq!(grid_decade(zoom), 1.0, "the grid at {zoom}");
    }
    // Past it, a threshold of `n` world units is `n` units of this: the pixels it had at
    // the limit.
    assert_close(depth_unit(300.0) * 300.0, 30.0);
    assert_close(depth_unit(3e6) * 3e6, 30.0);
    assert_close(depth_unit(0.01) * 0.01, 0.1);
    assert_close(depth_unit(1e-7) * 1e-7, 0.1);
}

/// A grid goes finer and coarser by tens, so that what was put on a line stays on one.
#[test]
fn the_grid_divides_in_tens_and_never_slides() {
    // Zoomed in: a cell is between a tenth and the whole of what it is at 3000%.
    for (zoom, decade) in [
        (31.0, 0.1),
        (299.0, 0.1),
        (301.0, 0.01),
        (3e5, 1e-4),
        (2.9e9, 1e-8),
    ] {
        assert_close(grid_decade(zoom) / decade, 1.0);
        let on_screen = 20.0 * grid_decade(zoom) * zoom;
        assert!(
            (59.0..=601.0).contains(&on_screen),
            "at {zoom} a cell is {on_screen}px"
        );
    }
    // Zoomed out: between what it is at 10% and ten times that.
    for (zoom, decade) in [(0.09, 10.0), (0.011, 10.0), (0.009, 100.0), (1e-5, 1e4)] {
        assert_close(grid_decade(zoom) / decade, 1.0);
        let on_screen = 20.0 * grid_decade(zoom) * zoom;
        assert!(
            (1.99..=20.1).contains(&on_screen),
            "at {zoom} a cell is {on_screen}px"
        );
    }
    // And a round zoom is on one side of its decade, the same side every time.
    assert_eq!(grid_decade(300.0), grid_decade(299.999_999));
    assert_eq!(grid_decade(3e5), grid_decade(3e5 * (1.0 - 1e-12)));

    // What snapped a decade out is still on a line a decade in.
    let mut engine = engine_at(200.0, false);
    let mut grid = engine.grid();
    grid.enabled = true;
    grid.snap = true;
    engine.set_grid(grid);
    draw(
        &mut engine,
        DrawTool::Rectangle,
        (13.0, 7.0),
        (707.0, 461.0),
    );
    let made = engine.get_scene().remove(0);
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 2000.0,
    });
    let finer = engine.grid().size * grid_decade(2000.0);
    for value in [made.x, made.y, made.x + made.width, made.y + made.height] {
        let cells = value / finer;
        assert!(
            (cells - cells.round()).abs() < 1e-6,
            "{value} is off the grid of {finer} it is looked at on"
        );
    }
}

/// The wheel stops where a point can no longer be put back under the cursor — which is
/// the limit at the origin, and sooner the further out the point is.
#[test]
fn the_zoom_goes_as_deep_as_the_arithmetic_does_where_the_pointer_is() {
    assert_eq!(precise_zoom(0.0, 0.0), MAX_ZOOM);
    assert_eq!(precise_zoom(700.0, -300.0), MAX_ZOOM);
    // A million units out there are ten decades fewer to give.
    let far = precise_zoom(1e9, 0.0);
    assert!(far < MAX_ZOOM && far > 1000.0, "{far}");
    // Never under what the oracle itself can show.
    assert_eq!(precise_zoom(1e300, 1e300), ORACLE_MAX_ZOOM);

    // Anchored far out, a zoom stops there, and the anchor has not moved a pixel.
    let camera = Camera {
        x: -1e9,
        y: 0.0,
        scale: 1.0,
    };
    let anchor = screen_to_world(camera, 400.0, 300.0);
    let deep = zoom_to(camera, 400.0, 300.0, MAX_ZOOM);
    assert!(deep.scale < MAX_ZOOM);
    assert_close(deep.scale, precise_zoom(anchor.x, anchor.y));
    let back = world_to_screen(deep, anchor.x, anchor.y);
    assert!(
        (back.x - 400.0).abs() < 0.01 && (back.y - 300.0).abs() < 0.01,
        "the anchor is at {back:?}"
    );
    // A camera already deeper than that is left where it is, and goes no deeper.
    let past = Camera {
        scale: deep.scale * 50.0,
        ..deep
    };
    assert_eq!(zoom_to(past, 400.0, 300.0, MAX_ZOOM).scale, past.scale);
    assert!(zoom_to(past, 400.0, 300.0, 1.0).scale == 1.0);
}

/// "In, up to 100%" is 100% of what is being fitted: a detail drawn at 200,000% is
/// brought to 200,000%, not left a speck at the board's 100%.
#[test]
fn a_fit_brings_what_was_made_at_depth_to_its_own_hundred_percent() {
    for dynamic in [true, false] {
        let mut engine = engine_at(2000.0, dynamic);
        engine.set_now(0.0);
        engine.set_reduced_motion(true);
        draw(
            &mut engine,
            DrawTool::Rectangle,
            (300.0, 250.0),
            (380.0, 310.0),
        );
        let made = engine.get_scene().remove(0);
        engine.set_camera(Camera {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
        });
        engine.zoom_to_fit();
        let natural = 1.0 / made.size_scale.expect("made at depth, it has a scale");
        // To the sixth place, as every zoom is kept (`normalize_zoom`).
        assert_eq!(engine.camera.scale, normalize_zoom(natural));
        let middle = world_to_screen(
            engine.camera,
            made.x + made.width / 2.0,
            made.y + made.height / 2.0,
        );
        assert_close(middle.x, 400.0);
        assert_close(middle.y, 300.0);

        // Beside something the oracle could have made, 100% is the board's again.
        engine.set_tool(DrawTool::Rectangle);
        drag(&mut engine, (100.0, 100.0), (300.0, 200.0));
        engine.zoom_to_fit();
        assert!(engine.camera.scale <= natural);
    }
}

/// A text made at depth is measured at a size a browser can measure, and scaled.
#[test]
fn a_text_far_from_any_size_a_browser_measures_is_measured_at_one_it_can() {
    use std::cell::RefCell;
    thread_local! {
        static ASKED: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    }
    fn recording(text: &str, font_size: f64) -> (f64, f64) {
        ASKED.with(|asked| asked.borrow_mut().push(font_size));
        in_proportion(text, font_size)
    }
    for (zoom, least, most) in [
        (1.0, 20.0, 20.0),
        (40_000.0, 1.0, 1000.0),
        (1e-6, 1.0, 1000.0),
    ] {
        ASKED.with(|asked| asked.borrow_mut().clear());
        let mut engine = engine_at(zoom, true);
        engine.set_measure_text(recording);
        engine.set_tool(DrawTool::Text);
        click(&mut engine, (200.0, 200.0));
        type_text(&mut engine, "measured");
        let text = engine.get_scene().remove(0);
        // Eight glyphs at half the font each, whatever the font.
        assert_close(text.width / text.font_size.expect("a font"), 4.0);
        ASKED.with(|asked| {
            let asked = asked.borrow();
            assert!(!asked.is_empty(), "at {zoom} nothing was measured");
            for size in asked.iter() {
                assert!(
                    (least..=most).contains(size),
                    "at {zoom} the host was asked to measure at {size}px"
                );
            }
        });
    }
}

/// An arrow reaches as far for a shape, on screen, as it does at the oracle's limit.
#[test]
fn an_arrow_reaches_as_far_on_screen_as_at_the_limit() {
    use draw_engine::scene::binding::max_binding_distance;
    assert_eq!(max_binding_distance(1.0), 15.0);
    assert_eq!(max_binding_distance(30.0), 15.0);
    assert_eq!(max_binding_distance(0.1), 30.0);
    assert_close(max_binding_distance(3000.0) * 3000.0, 15.0 * 30.0);
    assert_close(max_binding_distance(1e-4) * 1e-4, 30.0 * 0.1);
}

/// The editor a host puts over a text being typed is a browser's own, and a browser lays
/// text out between about a pixel and a thousand of font. So it is handed the text as it
/// is at a size it can — and at any depth that is the same editor, on the same pixels.
#[test]
fn the_editor_over_a_text_is_the_same_editor_at_any_depth() {
    let open = |zoom: f64, dynamic: bool| {
        let mut engine = engine_at(zoom, dynamic);
        draw(
            &mut engine,
            DrawTool::Rectangle,
            (100.0, 100.0),
            (360.0, 240.0),
        );
        engine.handle_double_click(230.0, 170.0);
        engine.update_text_edit("typing");
        let label = serde_json::to_value(engine.text_edit_layout().expect("a label is open"))
            .expect("a layout");
        engine.commit_text_edit("typing", true);
        engine.set_tool(DrawTool::Text);
        click(&mut engine, (480.0, 300.0));
        engine.update_text_edit("free");
        let free = serde_json::to_value(engine.text_edit_layout().expect("a text is open"))
            .expect("a layout");
        (label, free)
    };
    for (limit, past) in DEEP {
        for dynamic in [true, false] {
            let how = format!("{}% against {}%", limit * 100.0, limit * past * 100.0);
            let (label, free) = open(limit, dynamic);
            let (deep_label, deep_free) = open(limit * past, dynamic);
            for (what, at_limit, at_depth) in [
                ("a label", &label, &deep_label),
                ("a text", &free, &deep_free),
            ] {
                // As it comes out on screen: the box and the font times the zoom the
                // editor is scaled by. How the two are split is the browser's business
                // — a font of 200 at 10% and one of 20 at 100% are the same glyphs.
                let strip = |layout: &Value| {
                    let mut layout = layout.clone();
                    let map = layout.as_object_mut().expect("an object");
                    map.remove("id");
                    map.remove("containerId");
                    let zoom = map
                        .remove("zoom")
                        .and_then(|zoom| zoom.as_f64())
                        .expect("a zoom");
                    for key in ["width", "height", "fontSize"] {
                        let on_screen = map[key].as_f64().expect("a length") * zoom;
                        map.insert(key.into(), serde_json::json!(on_screen));
                    }
                    layout
                };
                if let Some(parted) = difference("editor", &strip(at_limit), &strip(at_depth)) {
                    panic!("{what}, {how}, dynamic size {dynamic}\n  {parted}");
                }
                let font = at_depth["fontSize"].as_f64().expect("a font size");
                assert!(
                    (1.0..=1000.0).contains(&font),
                    "{what}, {how}: the editor is handed a font of {font}px"
                );
            }
        }
    }
}

/// A picture of what was drawn at depth is the size it was drawn at. At the board's own
/// scale a box drawn at 30,000,000% has no pixels to be exported into, and one drawn at
/// 0.001% asks for a canvas twenty-six million across.
#[test]
fn a_picture_of_what_was_drawn_at_depth_is_the_size_it_was_drawn_at() {
    use draw_engine::export::{ExportFrame, ExportOptions};
    let pixels = |zoom: f64, dynamic: bool| {
        let mut engine = engine_at(zoom, dynamic);
        draw(
            &mut engine,
            DrawTool::Rectangle,
            (100.0, 100.0),
            (360.0, 240.0),
        );
        let scene = engine.get_scene();
        let frame = ExportFrame::for_scene(scene.iter(), &ExportOptions::default());
        (frame.pixel_width(), frame.pixel_height())
    };
    // 260 by 140 on screen, and the oracle's ten of padding all round. With Dynamic size
    // on that is the picture: what is made is made as at 100%.
    for zoom in [300_000.0, 4e7, 1e-3, 1e-5] {
        let (width, height) = pixels(zoom, true);
        assert!(
            (278..=283).contains(&width) && (158..=163).contains(&height),
            "drawn at {zoom}: a picture of {width} by {height}"
        );
    }
    // With it off, what is made past the range is made as at the oracle's limit — and a
    // picture of that is what the oracle's is there: a thirtieth of what was on screen
    // at 3000%, ten times it at 10%.
    for zoom in [300_000.0, 4e7] {
        assert_eq!(pixels(zoom, false), pixels(30.0, false), "drawn at {zoom}");
    }
    for zoom in [1e-3, 1e-5] {
        let (width, height) = pixels(zoom, false);
        let (limit_width, limit_height) = pixels(0.1, false);
        assert!(
            width.abs_diff(limit_width) <= 1 && height.abs_diff(limit_height) <= 1,
            "drawn at {zoom}: a picture of {width} by {height}, not {limit_width} by {limit_height}"
        );
    }
    assert_eq!(pixels(30.0, false), (28, 24));
    assert_eq!(pixels(0.1, false), (2620, 1420));
    // Anywhere the oracle goes, a picture is the board's own scale, as it has always
    // been: what is drawn at 50% is twice as many pixels as it was on screen.
    assert_eq!(pixels(1.0, false), (280, 160));
    assert_eq!(pixels(0.5, false), (540, 300));
    assert_eq!(pixels(0.5, true), (540, 300));
    assert_eq!(pixels(20.0, true), (33, 27));
}

/// Found in review: the SVG wrote the frame's world size as its own, so a drawing made at
/// 30,000,000% was a picture 0.00028 pixels wide — all there, and nothing to look at. Its
/// declared size is the picture's; its `viewBox` and everything in it stay in world units.
#[test]
fn an_svg_of_what_was_drawn_at_depth_is_the_size_the_picture_is() {
    use draw_engine::export::{ExportFrame, ExportOptions};
    let svg = |zoom: f64| {
        let mut engine = engine_at(zoom, true);
        draw(
            &mut engine,
            DrawTool::Rectangle,
            (100.0, 100.0),
            (360.0, 240.0),
        );
        let scene = engine.get_scene();
        let options = ExportOptions {
            embed_scene: false,
            ..Default::default()
        };
        let frame = ExportFrame::for_scene(scene.iter(), &options);
        let borrowed: Vec<&DrawElement> = scene.iter().collect();
        let svg = draw_engine::scene_to_svg(&borrowed, &frame, &options, &light_theme());
        let number = |name: &str| -> f64 {
            let from = svg.find(&format!(" {name}=\"")).expect(name) + name.len() + 3;
            let to = from + svg[from..].find('"').unwrap();
            svg[from..to].parse().expect(name)
        };
        let view_box: Vec<f64> = {
            let from = svg.find("viewBox=\"").unwrap() + 9;
            let to = from + svg[from..].find('"').unwrap();
            svg[from..to]
                .split(' ')
                .map(|n| n.parse().unwrap())
                .collect()
        };
        (number("width"), number("height"), view_box, frame)
    };
    for zoom in [300_000.0, 4e7, 1e-3, 1e-5] {
        let (width, height, view_box, frame) = svg(zoom);
        assert!(
            (width - 280.0).abs() < 1.0 && (height - 160.0).abs() < 1.0,
            "drawn at {zoom}: an SVG of {width} by {height}"
        );
        // What is inside is untouched: the box is the frame's, in world units.
        assert_eq!(view_box, vec![0.0, 0.0, frame.width, frame.height]);
    }
    // Anywhere the oracle goes, nothing changes: the size is the frame's, as written.
    for zoom in [1.0, 0.5, 20.0] {
        let (width, height, view_box, frame) = svg(zoom);
        assert_eq!((width, height), (frame.width, frame.height), "at {zoom}");
        assert_eq!(view_box, vec![0.0, 0.0, frame.width, frame.height]);
    }
}

// ------------------------------------------------------------------ far inside something large

/// Whether `p` is inside any of `polygons`: what their nonzero fill paints.
fn filled(polygons: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    polygons.iter().any(|polygon| {
        let mut winding = 0i32;
        for (i, a) in polygon.iter().enumerate() {
            let b = polygon[(i + 1) % polygon.len()];
            let left = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
            if a[1] <= p[1] && b[1] > p[1] && left > 0.0 {
                winding += 1;
            } else if a[1] > p[1] && b[1] <= p[1] && left < 0.0 {
                winding -= 1;
            }
        }
        winding != 0
    })
}

/// How far `p` is from the sketched outline of `ops`, measured the slow way: every curve
/// cut into four hundred pieces, in the element's own units.
fn distance_to_sketch(ops: &[draw_rough::ops::Op], p: [f64; 2]) -> f64 {
    use draw_rough::ops::Op;
    let to_segment = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1])
    };
    let mut nearest = f64::INFINITY;
    let mut at = [0.0, 0.0];
    for op in ops {
        match *op {
            Op::Move(to) => at = to,
            Op::LineTo(to) => {
                nearest = nearest.min(to_segment(at, to));
                at = to;
            }
            Op::BCurveTo([x1, y1, x2, y2, x, y]) => {
                let mut previous = at;
                for step in 1..=400 {
                    let t = f64::from(step) / 400.0;
                    let u = 1.0 - t;
                    let next = [
                        u * u * u * at[0]
                            + 3.0 * u * u * t * x1
                            + 3.0 * u * t * t * x2
                            + t * t * t * x,
                        u * u * u * at[1]
                            + 3.0 * u * u * t * y1
                            + 3.0 * u * t * t * y2
                            + t * t * t * y,
                    ];
                    nearest = nearest.min(to_segment(previous, next));
                    previous = next;
                }
                at = [x, y];
            }
        }
    }
    nearest
}

/// Ten thousand and ten million times into the outline of a shape drawn at 100%: what
/// is handed to the canvas is ink exactly where the outline's own geometry says there is
/// ink, and every point of it is on the canvas. A canvas given the outline whole paints
/// nothing of it at this depth.
#[test]
fn far_inside_a_shape_its_outline_is_where_its_geometry_says() {
    use draw_engine::render::deep::{flatten, stroke_polygons, Rect, Step};
    use draw_rough::ops::{Op, OpSetKind};
    let view = Rect {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 1200.0,
        max_y: 800.0,
    };
    for shape in [
        box_at(300.0, 250.0, 400.0, 300.0),
        ellipse_at(300.0, 250.0, 400.0, 300.0),
    ] {
        let drawable = draw_engine::render::shape::element_drawable(&shape).expect("a sketch");
        let outline = drawable
            .sets
            .iter()
            .find(|set| set.kind == OpSetKind::Path)
            .expect("an outline");
        // Whether any view had both ink and paper in it: the edge of the ink on screen,
        // which is what a canvas gets wrong first.
        let mut saw_an_edge = false;
        for (scale, off) in [(1e3, 1.3), (1e3, -1.2), (1e4, 0.0), (1e7, 0.0), (1e7, 1.0)] {
            // The view put on the outline: a point of the sketch at the middle of the
            // canvas, or `off` units beside it — where the edge of the ink runs through.
            let on_it = match outline.ops[0] {
                Op::Move(p) => p,
                _ => panic!("a sketch starts with a move"),
            };
            let focus = [on_it[0] + off + 0.3 / scale, on_it[1] + off - 0.2 / scale];
            // Element units to device pixels, the element at its own place on the board.
            let matrix = [
                scale,
                0.0,
                0.0,
                scale,
                600.0 - focus[0] * scale,
                400.0 - focus[1] * scale,
            ];
            let width = shape.stroke_width * scale;
            let steps = outline.ops.iter().map(|op| match *op {
                Op::Move(p) => Step::Move(p),
                Op::LineTo(p) => Step::Line(p),
                Op::BCurveTo([x1, y1, x2, y2, x, y]) => Step::Cubic([x1, y1], [x2, y2], [x, y]),
            });
            let lines = flatten(steps, matrix, view.grown(width * 5.0 + 2.0));
            let ink = stroke_polygons(&lines, width, view.grown(1.0));
            for polygon in &ink {
                for p in polygon {
                    assert!(
                        (-1.0..=1201.0).contains(&p[0]) && (-1.0..=801.0).contains(&p[1]),
                        "{:?} at {scale}: {p:?} was handed to the canvas from off it",
                        shape.kind
                    );
                }
            }
            // A grid of the canvas, each point asked both ways. Within two pixels of the
            // edge of the ink either answer is fair: the flattening is allowed a fifth.
            let (mut inked, mut bare) = (0, 0);
            for row in 0..=16 {
                for column in 0..=24 {
                    let device = [f64::from(column) * 50.0, f64::from(row) * 50.0];
                    let local = [
                        (device[0] - matrix[4]) / scale,
                        (device[1] - matrix[5]) / scale,
                    ];
                    let from_edge = (distance_to_sketch(&outline.ops, local)
                        - shape.stroke_width / 2.0)
                        * scale;
                    if from_edge.abs() < 2.0 {
                        continue;
                    }
                    let should = from_edge < 0.0;
                    assert_eq!(
                        filled(&ink, device),
                        should,
                        "{:?} at {scale}: {device:?} is {from_edge:.1}px from the edge of the ink",
                        shape.kind
                    );
                    if should {
                        inked += 1;
                    } else {
                        bare += 1;
                    }
                }
            }
            // On the outline the view is ink; beside it, the edge of the ink runs
            // through the view and there is paper too.
            assert!(
                inked > 0 || off != 0.0,
                "{:?} at {scale}: the view is on the outline and none of it is ink",
                shape.kind
            );
            saw_an_edge |= inked > 0 && bare > 0;
        }
        assert!(
            saw_an_edge,
            "{:?}: no view had the edge of the ink in it, so none was checked",
            shape.kind
        );
    }
}
