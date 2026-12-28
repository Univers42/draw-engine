//! Dynamic size: what is drawn zoomed out looks as it would at 100%.
//!
//! The invariant (`docs/reference/dynamic-size.md`): with the setting on, an element drawn
//! at zoom `z` is, on screen, the element the same gesture draws at 100% with the setting
//! off — same thickness, arrowheads, sloppiness, corners, dashes and text size. In drawing
//! units it is that element `1/z` times over, so its exported SVG is the 100% one with
//! every length multiplied by `1/z`.
//!
//! Every element here is made the way a person makes one: a tool, a camera, a gesture.

mod common;
use common::*;
use draw_engine::render::bounds::render_bounds;
use draw_engine::render::shape::element_drawable;
use draw_engine::*;

const SCALE: f64 = 10.0;

fn at_zoom(engine: &mut DrawEngine, zoom: f64) {
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: zoom,
    });
}

/// A browser's measure: glyph widths in proportion to the font size. The shared
/// `measure_text` adds a fixed 4 to every line, which no font does, and which would make
/// a 200px text a different shape from a 20px one.
fn in_proportion(text: &str, font_size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let widest = lines.iter().map(|line| line.len()).max().unwrap_or(0);
    (
        widest as f64 * font_size * 0.5,
        lines.len() as f64 * font_size * TEXT_LINE_HEIGHT,
    )
}

/// The scene after `gesture` runs with `tool` at `zoom`, the setting `dynamic`.
fn drawn(
    tool: DrawTool,
    zoom: f64,
    dynamic: bool,
    gesture: impl Fn(&mut DrawEngine),
) -> Vec<DrawElement> {
    let mut engine = engine_with_scene(vec![]);
    engine.set_measure_text(in_proportion);
    engine.set_dynamic_size(dynamic);
    at_zoom(&mut engine, zoom);
    engine.set_tool(tool);
    gesture(&mut engine);
    engine.get_scene()
}

fn drag(engine: &mut DrawEngine) {
    engine.begin_pointer(100.0, 100.0, false, false);
    for step in 1..=8 {
        let t = f64::from(step) / 8.0;
        engine.move_pointer(100.0 + 200.0 * t, 100.0 + 120.0 * t * t, false, false);
    }
    engine.end_pointer();
}

fn type_at(engine: &mut DrawEngine, text: &str) {
    engine.begin_pointer(225.0, 225.0, false, false);
    engine.end_pointer();
    engine.update_text_edit(text);
    engine.commit_text_edit(text, true);
}

fn union(elements: &[DrawElement]) -> WorldBounds {
    elements
        .iter()
        .map(render_bounds)
        .reduce(|a, b| WorldBounds {
            min_x: a.min_x.min(b.min_x),
            min_y: a.min_y.min(b.min_y),
            max_x: a.max_x.max(b.max_x),
            max_y: a.max_y.max(b.max_y),
        })
        .expect("something was drawn")
}

/// Every number in the attributes that carry a length.
fn lengths(svg: &str) -> Vec<f64> {
    const NAMES: [&str; 14] = [
        "d",
        "stroke-width",
        "stroke-dasharray",
        "font-size",
        "x",
        "y",
        "x1",
        "y1",
        "x2",
        "y2",
        "points",
        "transform",
        "width",
        "height",
    ];
    let mut out = Vec::new();
    for name in NAMES {
        let needle = format!(" {name}=\"");
        let mut rest = svg;
        while let Some(at) = rest.find(&needle) {
            rest = &rest[at + needle.len()..];
            let end = rest.find('"').expect("a closed attribute");
            let value = &rest[..end];
            let mut number = String::new();
            for c in value.chars().chain(std::iter::once(' ')) {
                let has_digit = number.chars().any(|d| d.is_ascii_digit());
                let sign = c == '-' && (number.is_empty() || number.ends_with('e'));
                if c.is_ascii_digit() || c == '.' || (c == 'e' && has_digit) || sign {
                    number.push(c);
                } else {
                    if has_digit {
                        out.push(number.parse::<f64>().expect("a number"));
                    }
                    number.clear();
                    if c == '-' {
                        number.push(c);
                    }
                }
            }
        }
    }
    out
}

/// Every coordinate of the rough sketch the canvas paints, in the element's own space.
fn sketch(element: &DrawElement) -> Vec<f64> {
    element_drawable(element)
        .map(|drawable| {
            drawable
                .sets
                .iter()
                .flat_map(|set| set.ops.iter().flat_map(|op| op.data().to_vec()))
                .collect()
        })
        .unwrap_or_default()
}

/// The invariant: drawn at 10% with the setting on, the scene exports as the 100% scene,
/// setting off, with every length ten times over. Seeds are the 100% scene's, so the two
/// are the same hand-drawn stroke.
fn assert_invariant(tool: DrawTool, gesture: impl Fn(&mut DrawEngine)) {
    assert_invariant_at(SCALE, tool, gesture);
}

/// The same at any zoom: drawn at `1 / scale`, every length is `scale` times over.
fn assert_invariant_at(scale: f64, tool: DrawTool, gesture: impl Fn(&mut DrawEngine)) {
    let normal = drawn(tool, 1.0, false, &gesture);
    let mut zoomed = drawn(tool, 1.0 / scale, true, &gesture);
    assert_eq!(normal.len(), zoomed.len(), "{tool:?}: the same elements");
    for (z, n) in zoomed.iter_mut().zip(&normal) {
        assert_eq!(z.kind, n.kind, "{tool:?}: in the same order");
        assert_eq!(
            n.size_scale, None,
            "{tool:?}: the setting off scales nothing"
        );
        assert_eq!(
            z.size_scale,
            Some(scale),
            "{tool:?}: drawn at {}%, scale {scale}",
            100.0 / scale
        );
        z.seed = n.seed;
    }
    let bounds = union(&normal);
    let scaled = WorldBounds {
        min_x: bounds.min_x * scale,
        min_y: bounds.min_y * scale,
        max_x: bounds.max_x * scale,
        max_y: bounds.max_y * scale,
    };
    // The canvas paints the sketch; the export draws clean geometry. Both are checked.
    for (z, n) in zoomed.iter().zip(&normal) {
        let (z_ops, n_ops) = (sketch(z), sketch(n));
        assert_eq!(z_ops.len(), n_ops.len(), "{tool:?}: the same sketch");
        for (i, (z, n)) in z_ops.iter().zip(&n_ops).enumerate() {
            assert!(
                (z - n * scale).abs() <= 1e-6 * (1.0 + z.abs()),
                "{tool:?}: sketch value #{i} is {z} zoomed, {n} at 100% — not {scale} times over"
            );
        }
    }
    let at_100 = lengths(&svg_at(&normal, bounds, 0.0));
    let at_10 = lengths(&svg_at(&zoomed, scaled, 0.0));
    assert_eq!(at_100.len(), at_10.len(), "{tool:?}: the same markup");
    for (i, (z, n)) in at_10.iter().zip(&at_100).enumerate() {
        // The export writes hundredths (`render/path_data.rs`), so each side is off by up
        // to half of one: the 100% length's half, `scale` times over, and the zoomed one's.
        assert!(
            (z - n * scale).abs() <= 0.005 * scale + 0.01 + 1e-9 * z.abs(),
            "{tool:?}: length #{i} is {z} zoomed, {n} at 100% — not {scale} times over"
        );
    }
}

#[test]
fn a_rectangle_drawn_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Rectangle, drag);
}

#[test]
fn a_diamond_drawn_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Diamond, drag);
}

#[test]
fn an_ellipse_drawn_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Ellipse, drag);
}

#[test]
fn a_line_drawn_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Line, drag);
}

#[test]
fn an_arrow_and_its_head_drawn_at_ten_percent_are_the_hundred_percent_ones_ten_times_over() {
    assert_invariant(DrawTool::Arrow, drag);
}

#[test]
fn a_freehand_stroke_drawn_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Freedraw, drag);
}

#[test]
fn a_text_typed_at_ten_percent_is_the_hundred_percent_one_ten_times_over() {
    assert_invariant(DrawTool::Text, |engine| type_at(engine, "Hydrawn"));
}

#[test]
fn a_note_and_its_label_made_at_ten_percent_are_the_hundred_percent_ones_ten_times_over() {
    assert_invariant(DrawTool::StickyNote, |engine| type_at(engine, "Hi"));
}

#[test]
fn a_dashed_rectangle_keeps_its_dashes_on_screen() {
    let dashed = |engine: &mut DrawEngine| {
        engine.set_next_style(DrawElementStylePatch {
            stroke_style: Some(StrokeStyle::Dashed),
            ..Default::default()
        });
        drag(engine);
    };
    assert_invariant(DrawTool::Rectangle, dashed);
}

#[test]
fn at_one_hundred_percent_the_setting_changes_nothing() {
    let on = drawn(DrawTool::Rectangle, 1.0, true, drag);
    assert_eq!(
        on[0].size_scale, None,
        "no field at 100%: the oracle's element"
    );
}

/// The two ends of the zoom, 1% and 10,000%: what is drawn there is still the 100% drawing,
/// a hundred times over or a hundredth of it. Depth is only worth having if the pen is the
/// same pen all the way down.
#[test]
fn every_kind_keeps_the_invariant_at_both_ends_of_the_zoom() {
    for scale in [100.0, 0.01] {
        for tool in [
            DrawTool::Rectangle,
            DrawTool::Diamond,
            DrawTool::Ellipse,
            DrawTool::Line,
            DrawTool::Arrow,
            DrawTool::Freedraw,
        ] {
            assert_invariant_at(scale, tool, drag);
        }
        assert_invariant_at(scale, DrawTool::Text, |engine| type_at(engine, "Hydrawn"));
        assert_invariant_at(scale, DrawTool::StickyNote, |engine| type_at(engine, "Hi"));
    }
}

/// One over the zoom, however far. It was clamped to `[0.1, 10]` while the contract
/// capped a width at 100 and a font between 1 and 1000; it no longer does, and a clamp
/// here was the invariant above broken past 1000% and under 10%.
#[test]
fn the_scale_is_one_over_the_zoom_however_far() {
    let far = drawn(DrawTool::Rectangle, 0.01, true, drag);
    assert_eq!(far[0].size_scale, Some(100.0));
    let near = drawn(DrawTool::Rectangle, 400.0, true, drag);
    assert_eq!(near[0].size_scale, Some(1.0 / 400.0));
    assert_close(near[0].stroke_width * 400.0, far[0].stroke_width / 100.0);
}

/// With the setting off an element is the oracle's anywhere the oracle goes, and past
/// its range is made as it would be at the limit: `depth_unit`.
#[test]
fn with_the_setting_off_the_scale_begins_where_the_oracle_ends() {
    for zoom in [0.1, 0.5, 1.0, 7.0, 30.0] {
        let made = drawn(DrawTool::Rectangle, zoom, false, drag);
        assert_eq!(made[0].size_scale, None, "at {zoom}");
    }
    let deep = drawn(DrawTool::Rectangle, 3000.0, false, drag);
    assert_close(deep[0].size_scale.expect("a scale past 3000%"), 0.01);
    let high = drawn(DrawTool::Rectangle, 0.001, false, drag);
    assert_close(high[0].size_scale.expect("a scale under 10%"), 100.0);
}

#[test]
fn a_label_typed_into_a_shape_takes_the_shapes_scale() {
    let mut engine = engine_with_measure(vec![]);
    engine.set_dynamic_size(true);
    at_zoom(&mut engine, 0.1);
    engine.set_tool(DrawTool::Rectangle);
    drag(&mut engine);
    at_zoom(&mut engine, 1.0);
    assert!(engine.edit_selected_text(), "Enter opens the shape's label");
    engine.update_text_edit("label");
    engine.commit_text_edit("label", true);
    let scene = engine.get_scene();
    let label = scene
        .iter()
        .find(|e| e.kind == DrawElementType::Text)
        .expect("the label");
    assert_eq!(
        label.size_scale,
        Some(SCALE),
        "the shape's scale, not the camera's"
    );
}

#[test]
fn a_paste_keeps_the_scale_it_came_with() {
    let mut engine = engine_with_measure(vec![]);
    engine.set_dynamic_size(true);
    at_zoom(&mut engine, 0.1);
    engine.set_tool(DrawTool::Rectangle);
    drag(&mut engine);
    let copied = engine.copy_selection().expect("the rectangle is selected");
    at_zoom(&mut engine, 0.5);
    assert!(engine.paste_json(Some(&copied), None));
    let scene = engine.get_scene();
    assert_eq!(scene.len(), 2);
    assert!(scene.iter().all(|e| e.size_scale == Some(SCALE)));
    assert_eq!(scene[0].stroke_width, scene[1].stroke_width);
}

#[test]
fn the_style_panel_speaks_in_keys_relative_to_the_scale() {
    let mut engine = engine_with_measure(vec![]);
    engine.set_dynamic_size(true);
    at_zoom(&mut engine, 0.1);
    engine.set_tool(DrawTool::Rectangle);
    drag(&mut engine);
    let width = engine.get_scene()[0].stroke_width;
    assert_eq!(width, 20.0, "the default 2, ten times over");
    assert_eq!(
        engine.selection_style().stroke_width,
        Some(2.0),
        "shown as bold"
    );
    engine.apply_style(DrawElementStylePatch {
        stroke_width: Some(4.0),
        ..Default::default()
    });
    assert_eq!(
        engine.get_scene()[0].stroke_width,
        40.0,
        "extra bold, at its scale"
    );
}

/// A picture or an embed is already fitted to the view it is placed in (`fit_image`), so it
/// looks the same on screen at any zoom without a scale — and it has no outline to thicken.
/// Scaling it again would make it `1/z` times too big and move it off the point it was
/// placed at.
#[test]
fn a_picture_or_an_embed_is_placed_as_without_the_setting() {
    const PIXEL: &str = "data:image/png;base64,iVBORw0KGgo=";
    let place = |dynamic: bool| {
        let mut engine = engine_with_scene(vec![]);
        engine.set_dynamic_size(dynamic);
        at_zoom(&mut engine, 0.5);
        engine.insert_image(PIXEL, 400.0, 300.0, 300.0, 200.0);
        engine.insert_embed("https://youtu.be/dQw4w9WgXcQ", 600.0, 450.0);
        engine.get_scene()
    };
    let (on, off) = (place(true), place(false));
    assert_eq!(on.len(), 2, "both were placed");
    for (on, off) in on.iter().zip(&off) {
        assert_eq!(on.size_scale, None, "{:?}: no scale", on.kind);
        assert_eq!(
            (on.x, on.y, on.width, on.height),
            (off.x, off.y, off.width, off.height),
            "{:?}: fitted to the view, once",
            on.kind
        );
    }
}
