//! The weight, the letter spacing and the letter width of a text (`docs/reference/text.md`
//! › Weight, spacing and width): one rule in the engine, so the box, the wrap, the picture
//! and the file agree, and a text that carries none of the three is what it always was.
//!
//! A fresh design of 2026-12-29: the oracle has none of them. Everything here goes in as
//! JSON, as a board does, so a field the engine does not know fails the test for that and
//! not the compiler.

mod common;
use common::*;
use draw_engine::*;

/// A text of `words` at size 20, as a board stores one, with `more` fields beside it.
fn text_json(words: &str, more: serde_json::Value) -> serde_json::Value {
    let mut element = serde_json::to_value(text_at(0.0, 0.0, 10.0, 25.0)).expect("an element");
    let fields = element.as_object_mut().expect("an object");
    fields.insert("id".into(), "words".into());
    fields.insert("text".into(), words.into());
    fields.insert("originalText".into(), words.into());
    fields.insert("fontSize".into(), 20.0.into());
    fields.insert("fontFamily".into(), 6.into());
    for (key, value) in more.as_object().expect("an object") {
        fields.insert(key.clone(), value.clone());
    }
    element
}

/// A board of `elements`, loaded as a file is.
fn board(elements: &[serde_json::Value]) -> DrawEngine {
    let json = serde_json::json!({ "type": "osidraw", "version": 1, "elements": elements });
    let mut engine = engine_with_scene(Vec::new());
    engine.set_measure_line(even);
    assert!(engine.load_scene(&json.to_string()), "the board loads");
    engine
}

/// Every letter 0.6 of the size wide, whatever the face: 12 at size 20.
fn even(line: &str, font: draw_engine::text::FontKey) -> f64 {
    line.chars().count() as f64 * font.size() * 0.6
}

fn words(engine: &DrawEngine) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == "words")
        .expect("the text is on the board")
}

/// The text laid out again from what it says: a face arriving measures every text anew.
fn laid(more: serde_json::Value, says: &str) -> DrawElement {
    let mut engine = board(&[text_json(says, more)]);
    engine.fonts_loaded();
    words(&engine)
}

fn stored(engine: &DrawEngine) -> serde_json::Value {
    serde_json::to_value(words(engine)).expect("an element")
}

fn apply(engine: &mut DrawEngine, patch: serde_json::Value) {
    engine.apply_style(serde_json::from_value(patch).expect("a style patch"));
}

fn preview(engine: &mut DrawEngine, patch: serde_json::Value) {
    engine.preview_style(serde_json::from_value(patch).expect("a style patch"));
}

mod spacing {
    use super::*;

    #[test]
    fn letter_spacing_widens_a_line_by_one_gap_a_letter() {
        let plain = laid(serde_json::json!({}), "tenletters");
        let spaced = laid(serde_json::json!({ "letterSpacing": 0.1 }), "tenletters");
        assert_close(spaced.width - plain.width, 20.0);
        assert_close(spaced.height, plain.height);
        let tight = laid(serde_json::json!({ "letterSpacing": -0.05 }), "tenletters");
        assert_close(plain.width - tight.width, 10.0);
    }

    /// A letter is what a person counts as one: an accent typed apart, a flag and a family
    /// of four are one each. A joined script is drawn whole and takes no gap.
    #[test]
    fn a_gap_follows_a_letter_and_not_a_mark() {
        let extra = |says: &str| {
            laid(serde_json::json!({ "letterSpacing": 0.1 }), says).width
                - laid(serde_json::json!({}), says).width
        };
        assert_close(extra("cafe\u{301}"), 4.0 * 2.0);
        assert_close(extra("a\u{1F1EB}\u{1F1F7}b"), 3.0 * 2.0);
        assert_close(
            extra("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}"),
            2.0,
        );
        assert_close(extra("\u{645}\u{631}\u{62D}\u{628}\u{627}"), 0.0);
    }

    #[test]
    fn a_spaced_line_wraps_where_its_gaps_put_its_end() {
        let column = |more: serde_json::Value| {
            let mut fields = serde_json::json!({ "autoResize": false, "width": 125.0 });
            for (key, value) in more.as_object().expect("an object") {
                fields[key] = value.clone();
            }
            laid(fields, "aaaa bbbb").text.expect("lines")
        };
        // Nine letters at 12 each are 108 wide: one line in 125, still one with gaps of 1,
        // and with gaps of 2 the end is at 126.
        assert_eq!(column(serde_json::json!({})), "aaaa bbbb");
        assert_eq!(
            column(serde_json::json!({ "letterSpacing": 0.05 })),
            "aaaa bbbb"
        );
        assert_eq!(
            column(serde_json::json!({ "letterSpacing": 0.1 })),
            "aaaa\nbbbb"
        );
    }

    /// The file places each letter itself, so a viewer has nothing to interpret.
    #[test]
    fn a_spaced_line_is_a_letter_at_a_time_in_the_file() {
        let mut engine = board(&[text_json(
            "abc",
            serde_json::json!({ "letterSpacing": 0.1 }),
        )]);
        engine.fonts_loaded();
        let svg = svg_of(&engine, 0.0);
        for (letter, at) in [("a", 0.0), ("b", 14.0), ("c", 28.0)] {
            let tspan = format!("<tspan x=\"{at}\">{letter}</tspan>");
            assert!(svg.contains(&tspan), "{tspan} in {svg}");
        }
        assert!(svg.contains("text-anchor=\"start\""));
    }
}

mod squeeze {
    use super::*;

    #[test]
    fn a_squeeze_narrows_the_box_and_wraps_later() {
        let plain = laid(serde_json::json!({}), "tenletters");
        let half = laid(serde_json::json!({ "squeeze": 0.5 }), "tenletters");
        assert_close(half.width, plain.width / 2.0);
        assert_close(half.height, plain.height);

        let column = serde_json::json!({ "autoResize": false, "width": 60.0 });
        assert_eq!(
            laid(column.clone(), "aaaa bbbb").text.as_deref(),
            Some("aaaa\nbbbb")
        );
        let mut squeezed = column;
        squeezed["squeeze"] = 0.5.into();
        assert_eq!(
            laid(squeezed, "aaaa bbbb").text.as_deref(),
            Some("aaaa bbbb")
        );
    }

    /// Told to keep the width it has, a text keeps its line at every letter width: the
    /// width divided back must not come out a hair under the line.
    #[test]
    fn a_text_kept_at_its_own_width_keeps_its_line() {
        for percent in 40..=200 {
            let squeeze = f64::from(percent) / 100.0;
            let mut engine = board(&[text_json(
                "some words, in a line",
                serde_json::json!({ "squeeze": squeeze, "letterSpacing": 0.07 }),
            )]);
            engine.fonts_loaded();
            engine.select(vec!["words".into()]);
            engine.set_text_auto_resize(false);
            assert_eq!(
                words(&engine).text.as_deref(),
                Some("some words, in a line"),
                "at {percent} %"
            );
        }
    }

    #[test]
    fn the_file_scales_a_squeezed_line_about_its_anchor() {
        let mut engine = board(&[text_json(
            "abcd",
            serde_json::json!({ "squeeze": 0.5, "textAlign": "center" }),
        )]);
        engine.fonts_loaded();
        let svg = svg_of(&engine, 0.0);
        // 48 wide, half of that drawn, anchored on 12: at 24 under a scale of a half.
        assert!(svg.contains("transform=\"scale(0.5 1)\""), "{svg}");
        assert!(svg.contains("<text x=\"24\""), "{svg}");
    }

    /// A label's lines are as narrow as its letters, so a shape that had to grow for them
    /// does not.
    #[test]
    fn a_shape_holds_more_of_a_squeezed_label() {
        let height = |more: serde_json::Value| {
            let mut shape = serde_json::to_value(box_at(0.0, 0.0, 100.0, 40.0)).expect("a shape");
            shape["id"] = "shape".into();
            shape["boundTextId"] = "words".into();
            let mut label = text_json("aaaa bbbb cccc", more);
            label["containerId"] = "shape".into();
            let mut engine = board(&[shape, label]);
            engine.fonts_loaded();
            let scene = engine.get_scene();
            scene.iter().find(|el| el.id == "shape").expect("it").height
        };
        assert!(height(serde_json::json!({})) > 40.0, "three lines grow it");
        assert_close(height(serde_json::json!({ "squeeze": 0.5 })), 40.0);
    }
}

mod weight {
    use super::*;

    /// Nunito ships at 500: 800 is three steps of 0.015 em, which is 0.9 at size 20.
    #[test]
    fn a_weight_the_face_lacks_is_a_stroke_in_the_file() {
        let engine = board(&[text_json("abc", serde_json::json!({ "fontWeight": 800 }))]);
        let svg = svg_of(&engine, 0.0);
        assert!(
            svg.contains("stroke-width=\"0.9\" stroke-linejoin=\"round\" paint-order=\"stroke\""),
            "{svg}"
        );
        assert!(!svg.contains("font-weight"), "nobody is asked to fake one");
        // Lighter than the only weight it has: as it is.
        let light = board(&[text_json("abc", serde_json::json!({ "fontWeight": 300 }))]);
        assert!(!svg_of(&light, 0.0).contains("stroke-width=\"0"));
    }

    /// Oswald's files hold 200 to 700: 700 is asked for by name and the face declared for
    /// its whole range, and past it the last one is thickened by the rest.
    #[test]
    fn a_weight_the_face_has_is_asked_for() {
        let bold = |weight: u16| {
            svg_of(
                &board(&[text_json(
                    "abc",
                    serde_json::json!({ "fontWeight": weight, "fontFamily": 60 }),
                )]),
                0.0,
            )
        };
        let real = bold(700);
        assert!(
            real.contains("font-weight=\"700\""),
            "{}",
            &real[real.len() - 400..]
        );
        assert!(!real.contains("paint-order"));
        assert_eq!(
            real.matches("font-family: Oswald; font-weight: 200 700; src:")
                .count(),
            2,
            "both of its files"
        );
        let past = bold(900);
        assert!(past.contains("font-weight=\"700\""));
        assert!(past.contains("stroke-width=\"0.6\""), "two steps more");
    }

    #[test]
    fn the_measurer_is_asked_in_the_weight_drawn() {
        fn by_weight(line: &str, font: draw_engine::text::FontKey) -> f64 {
            let per_letter = if draw_engine::text::font::font_string(font).starts_with("700 ") {
                0.7
            } else {
                0.5
            };
            line.chars().count() as f64 * font.size() * per_letter
        }
        let width = |more: serde_json::Value, scale: f64| {
            let mut fields = serde_json::json!({ "fontFamily": 60, "fontSize": 20.0 * scale });
            if scale != 1.0 {
                fields["sizeScale"] = scale.into();
            }
            for (key, value) in more.as_object().expect("an object") {
                fields[key] = value.clone();
            }
            let mut engine = board(&[text_json("abcde", fields)]);
            engine.set_measure_line(by_weight);
            engine.fonts_loaded();
            words(&engine).width
        };
        let bold = serde_json::json!({ "fontWeight": 700, "letterSpacing": 0.1 });
        assert_close(width(serde_json::json!({}), 1.0), 50.0);
        assert_close(width(bold.clone(), 1.0), 70.0 + 10.0);
        // A text with a size scale keeps both: made at 400 %, and far past any size a
        // browser shapes.
        assert_close(width(bold.clone(), 0.25), 80.0 * 0.25);
        assert_close(width(bold, 1e-5) * 1e5, 80.0);
    }
}

/// What the painter is handed (`render/lettering.rs`), which the file is written from too.
mod picture {
    use super::*;
    use draw_engine::render::lettering::text_plan;
    use draw_engine::text::{Measure, MeasureCache};

    fn measured<T>(body: impl FnOnce(&Measure) -> T) -> T {
        let cache = MeasureCache::new();
        body(&Measure {
            cache: &cache,
            line_width: &even,
        })
    }

    /// Every run of the text as it is painted, in board units from its own left: where it
    /// starts and what it says.
    fn runs(text: &DrawElement, shown: &str) -> Vec<(f64, String)> {
        measured(|measure| {
            let plan = text_plan(text, shown, measure);
            plan.lines
                .iter()
                .flat_map(|line| &line.runs)
                .map(|(x, run)| {
                    let x = x * plan.by * plan.squeeze;
                    ((x * 1e6).round() / 1e6, (*run).to_owned())
                })
                .collect()
        })
    }

    fn run(x: f64, says: &str) -> (f64, String) {
        (x, says.to_owned())
    }

    #[test]
    fn a_plain_line_is_one_run_at_its_anchor() {
        let text = laid(serde_json::json!({ "textAlign": "center" }), "abc");
        assert_eq!(runs(&text, "abc"), [run(18.0, "abc")]);
        measured(|measure| {
            let plan = text_plan(&text, "abc", measure);
            assert_eq!((plan.by, plan.squeeze, plan.thickening), (1.0, 1.0, 0.0));
            assert_eq!(plan.align, TextAlign::Center);
        });
    }

    /// Three letters of 12 with 2 after each are 42 wide, at any alignment the same ink;
    /// squeezed to half, at half the places.
    #[test]
    fn a_spaced_line_is_a_run_a_letter() {
        for align in ["left", "center", "right"] {
            let fields = |squeeze: f64| {
                serde_json::json!({
                    "textAlign": align, "letterSpacing": 0.1, "squeeze": squeeze
                })
            };
            let text = laid(fields(1.0), "abc");
            assert_eq!(
                runs(&text, "abc"),
                [run(0.0, "a"), run(14.0, "b"), run(28.0, "c")],
                "{align}"
            );
            let half = laid(fields(0.5), "abc");
            assert_eq!(
                runs(&half, "abc"),
                [run(0.0, "a"), run(7.0, "b"), run(14.0, "c")],
                "{align}, squeezed"
            );
        }
    }

    /// Written in while its scene is played, a line's letters stand where they will stay,
    /// however it is aligned: where the scene's own file has them come in
    /// (`ci_scene_svg.rs`).
    #[test]
    fn a_line_being_written_in_has_the_letters_it_will_have() {
        let left = laid(serde_json::json!({ "letterSpacing": 0.1 }), "abc\nde");
        assert_eq!(runs(&left, "ab"), [run(0.0, "a"), run(14.0, "b")]);
        assert_eq!(runs(&left, "abc\nd").last(), Some(&run(0.0, "d")));
        for align in ["center", "right"] {
            let aligned = laid(
                serde_json::json!({ "letterSpacing": 0.1, "textAlign": align }),
                "abc",
            );
            assert_eq!(
                runs(&aligned, "ab"),
                [run(0.0, "a"), run(14.0, "b")],
                "{align}"
            );
        }
    }

    /// Nor does one with no space between its letters slide along as each is added: it is
    /// begun where the whole line begins, and ends on the very run it is drawn as at rest.
    #[test]
    fn a_plain_aligned_line_is_begun_where_it_will_stand() {
        for (align, second, at_rest) in [("center", 6.0, 18.0), ("right", 12.0, 36.0)] {
            let text = laid(serde_json::json!({ "textAlign": align }), "abc\nde");
            assert_eq!(runs(&text, "ab"), [run(0.0, "ab")], "{align}");
            assert_eq!(
                runs(&text, "abc\nd"),
                [run(0.0, "abc"), run(second, "d")],
                "{align}"
            );
            assert_eq!(runs(&text, "abc\nde")[0], run(at_rest, "abc"), "{align}");
        }
        // What runs right to left begins at its right end, which is where it is held.
        let hebrew = laid(serde_json::json!({ "textAlign": "right" }), "שלום");
        assert_eq!(runs(&hebrew, "של"), [run(48.0, "של")]);
    }

    /// 0.045 em for Nunito at 800, three steps past the only weight it has: 0.9 at size 20.
    /// Made zoomed out, the text is set at its size at 100 % and the stroke with it.
    #[test]
    fn a_weight_the_face_lacks_is_drawn_as_a_stroke() {
        let stroke = |more: serde_json::Value| {
            let text = laid(more, "abc");
            measured(|measure| {
                let plan = text_plan(&text, "abc", measure);
                (plan.thickening * plan.by, plan.font.weight())
            })
        };
        let (width, asked) = stroke(serde_json::json!({ "fontWeight": 800 }));
        assert_close(width, 0.9);
        assert_eq!(asked, None);
        let (width, _) = stroke(serde_json::json!({
            "fontWeight": 800, "sizeScale": 4.0, "fontSize": 80.0
        }));
        assert_close(width, 3.6);
        let (width, asked) = stroke(serde_json::json!({ "fontWeight": 700, "fontFamily": 60 }));
        assert_eq!((width, asked), (0.0, Some(700)));
    }

    /// Letters set close end past the box their advances come to, and a stroke stands half
    /// outside: neither is cut off at the edge of the screen.
    #[test]
    fn the_room_a_text_paints_in_holds_its_last_letter_and_its_stroke() {
        let reach = |more: serde_json::Value| {
            let text = laid(more, "abc");
            render::bounds::render_bounds(&text).max_x - (text.x + text.width)
        };
        let plain = reach(serde_json::json!({}));
        assert_close(
            reach(serde_json::json!({ "letterSpacing": -0.1 })),
            plain + 2.0,
        );
        assert_close(
            reach(serde_json::json!({ "fontWeight": 800 })),
            plain + 0.45,
        );
    }
}

/// The caret goes where the press is, on letters as they are drawn (`caret_index_at`).
#[test]
fn a_press_on_a_letter_puts_the_caret_beside_it() {
    let caret = |more: serde_json::Value, share: f64| {
        let mut engine = board(&[text_json("abcdefghij", more)]);
        engine.fonts_loaded();
        let text = words(&engine);
        engine.select(vec!["words".into()]);
        let at = (text.x + text.width * share, text.y + text.height / 2.0);
        engine.begin_pointer(at.0, at.1, false, false);
        engine.end_pointer();
        engine.drain_events().text_edit.expect("it opens").caret
    };
    for more in [
        serde_json::json!({}),
        serde_json::json!({ "squeeze": 0.5 }),
        serde_json::json!({ "letterSpacing": 0.5 }),
        serde_json::json!({ "letterSpacing": 0.2, "squeeze": 2.0 }),
    ] {
        assert_eq!(caret(more.clone(), 0.31), Some(3), "{more}");
        assert_eq!(caret(more.clone(), 0.69), Some(7), "{more}");
    }
}

/// What the editor is told, so its letters are the canvas's.
#[test]
fn the_editor_is_told_how_the_letters_are_drawn() {
    let told = |more: serde_json::Value, says: &str| {
        let mut engine = board(&[text_json(says, more)]);
        engine.fonts_loaded();
        engine.select(vec!["words".into()]);
        assert!(engine.edit_selected_text());
        serde_json::to_value(engine.text_edit_layout().expect("open")).expect("it")
    };
    let plain = told(serde_json::json!({}), "abc");
    assert!(plain.get("fontWeight").is_none());
    assert_eq!(plain["thickening"], 0.0);
    assert_eq!(plain["letterSpacing"], 0.0);
    assert_eq!(plain["squeeze"], 1.0);
    let thick = told(
        serde_json::json!({ "fontWeight": 800, "letterSpacing": 0.1, "squeeze": 0.5 }),
        "abc",
    );
    assert!(thick.get("fontWeight").is_none(), "not one it is asked for");
    assert_close(thick["thickening"].as_f64().expect("a width"), 0.9);
    assert_eq!(thick["letterSpacing"], 0.1);
    assert_eq!(thick["squeeze"], 0.5);
    let bold = told(
        serde_json::json!({ "fontWeight": 700, "fontFamily": 60, "letterSpacing": 0.1 }),
        "\u{645}\u{631}",
    );
    assert_eq!(bold["fontWeight"], 700);
    assert_eq!(
        bold["letterSpacing"], 0.0,
        "a joined script is not taken apart"
    );
}

mod panel {
    use super::*;

    fn selected(more: serde_json::Value) -> DrawEngine {
        let mut engine = board(&[text_json("tenletters", more)]);
        engine.fonts_loaded();
        engine.select(vec!["words".into()]);
        engine
    }

    fn shown(engine: &DrawEngine) -> serde_json::Value {
        serde_json::to_value(engine.selection_style()).expect("a summary")
    }

    #[test]
    fn the_three_are_set_laid_out_and_read_back_and_one_undo_takes_each_away() {
        let mut engine = selected(serde_json::json!({}));
        let before = words(&engine);
        apply(&mut engine, serde_json::json!({ "letterSpacing": 0.1 }));
        assert_close(words(&engine).width, before.width + 20.0);
        apply(&mut engine, serde_json::json!({ "squeeze": 0.5 }));
        assert_close(words(&engine).width, (before.width + 20.0) / 2.0);
        apply(&mut engine, serde_json::json!({ "fontWeight": 800 }));
        let now = shown(&engine);
        assert_eq!(now["fontWeight"], 800);
        assert_eq!(now["letterSpacing"], 0.1);
        assert_eq!(now["squeeze"], 0.5);
        assert_eq!(now["fontWeightThickened"], true);
        assert_eq!(now["fontWeightMin"], 500, "Nunito has no lighter");

        for (key, was) in [
            ("fontWeight", 500.0),
            ("squeeze", 1.0),
            ("letterSpacing", 0.0),
        ] {
            engine.undo();
            assert_eq!(shown(&engine)[key].as_f64(), Some(was), "{key}");
        }
        assert_close(words(&engine).width, before.width);
    }

    /// Back at the face's own, the field goes: the text is again what an old app knows.
    #[test]
    fn a_value_that_says_nothing_is_not_written() {
        let mut engine = selected(serde_json::json!({
            "fontWeight": 800, "letterSpacing": 0.1, "squeeze": 0.5
        }));
        apply(
            &mut engine,
            serde_json::json!({ "fontWeight": 500, "letterSpacing": 0, "squeeze": 1 }),
        );
        let now = stored(&engine);
        for key in ["fontWeight", "letterSpacing", "squeeze"] {
            assert!(now.get(key).is_none(), "{key} in {now}");
        }
    }

    /// Dragging a slider shows each value from where the text started, and the release is
    /// one step: a shape grown by a width passed through does not stay grown.
    #[test]
    fn a_slider_previews_and_commits_once() {
        let mut shape = serde_json::to_value(box_at(0.0, 0.0, 200.0, 40.0)).expect("a shape");
        shape["id"] = "shape".into();
        shape["boundTextId"] = "words".into();
        let mut label = text_json("aaaa bbbb cc", serde_json::json!({}));
        label["containerId"] = "shape".into();
        let mut engine = board(&[shape, label]);
        engine.fonts_loaded();
        engine.select(vec!["shape".into()]);
        let height = |engine: &DrawEngine| {
            let scene = engine.get_scene();
            scene.iter().find(|el| el.id == "shape").expect("it").height
        };
        let before = words(&engine);
        for spacing in [0.2, 0.5, 0.05] {
            preview(&mut engine, serde_json::json!({ "letterSpacing": spacing }));
        }
        assert_close(height(&engine), 40.0);
        assert_close(words(&engine).width, before.width + 12.0);
        apply(&mut engine, serde_json::json!({ "letterSpacing": 0.05 }));
        assert_eq!(stored(&engine)["letterSpacing"], 0.05);
        assert_close(height(&engine), 40.0);
        engine.undo();
        assert_eq!(
            words(&engine).width,
            before.width,
            "the whole drag is one step"
        );
    }

    #[test]
    fn a_value_out_of_reach_is_held_at_the_end_the_contract_stores() {
        let mut engine = selected(serde_json::json!({}));
        apply(
            &mut engine,
            serde_json::json!({ "fontWeight": 5000, "letterSpacing": 9, "squeeze": 0.01 }),
        );
        let now = stored(&engine);
        assert_eq!(now["fontWeight"], 900);
        assert_eq!(now["letterSpacing"], 1.0);
        assert_eq!(now["squeeze"], 0.4);
        apply(&mut engine, serde_json::json!({ "fontWeight": 640 }));
        assert_eq!(stored(&engine)["fontWeight"], 600);
    }

    /// With nothing selected the rows are the next text's, as the size is; and a style
    /// copied from one text to another takes the three.
    #[test]
    fn the_next_text_and_a_pasted_style_take_them() {
        let mut engine = board(&[]);
        apply(
            &mut engine,
            serde_json::json!({ "letterSpacing": 0.1, "squeeze": 0.5, "fontWeight": 700 }),
        );
        engine.handle_double_click(300.0, 300.0);
        let id = engine.drain_events().text_edit.expect("an editor").id;
        engine.set_element_text(&id, "ab");
        let made = engine.get_scene().remove(0);
        assert_close(made.width, (24.0 + 4.0) / 2.0);
        assert_eq!(serde_json::to_value(&made).expect("it")["fontWeight"], 700);

        let mut to = text_json("ab", serde_json::json!({}));
        to["id"] = "to".into();
        let mut engine = board(&[
            text_json(
                "ab",
                serde_json::json!({ "letterSpacing": 0.1, "fontWeight": 800 }),
            ),
            to,
        ]);
        engine.select(vec!["words".into()]);
        assert!(engine.copy_styles());
        engine.select(vec!["to".into()]);
        engine.paste_styles();
        let scene = engine.get_scene();
        let to = scene.iter().find(|el| el.id == "to").expect("it");
        assert_close(to.width, 28.0);
        assert_eq!(serde_json::to_value(to).expect("it")["fontWeight"], 800);
    }
}

mod stored {
    use super::*;

    /// What the contract would refuse is dropped where it comes in, and nothing else with
    /// it: the server refuses a whole patch for one such value.
    #[test]
    fn a_value_the_contract_refuses_is_dropped_where_it_comes_in() {
        let kept = |key: &str, value: serde_json::Value| {
            let mut fields = serde_json::json!({});
            fields[key] = value;
            stored(&board(&[text_json("abc", fields)]))
                .get(key)
                .cloned()
        };
        for good in [100, 400, 900] {
            assert_eq!(kept("fontWeight", good.into()), Some(good.into()));
        }
        for bad in [
            serde_json::json!(0),
            serde_json::json!(450),
            serde_json::json!(1000),
            serde_json::json!("700"),
            serde_json::json!(null),
        ] {
            assert_eq!(kept("fontWeight", bad.clone()), None, "{bad}");
        }
        assert_eq!(kept("letterSpacing", (-0.1).into()), Some((-0.1).into()));
        assert_eq!(kept("letterSpacing", 1.0.into()), Some(1.0.into()));
        assert_eq!(kept("letterSpacing", 1.01.into()), None);
        assert_eq!(kept("squeeze", 0.4.into()), Some(0.4.into()));
        assert_eq!(kept("squeeze", 2.0.into()), Some(2.0.into()));
        assert_eq!(kept("squeeze", 0.39.into()), None);
    }

    /// Nothing changes for a text that carries none: the file it exports, to the byte, as
    /// this engine wrote it before the three existed.
    #[test]
    fn nothing_changes_for_a_text_that_carries_none() {
        let mut engine = board(&[text_json(
            "Plain words\nin two lines",
            serde_json::json!({ "textAlign": "center", "angle": 0.5, "opacity": 50 }),
        )]);
        engine.fonts_loaded();
        let svg = svg_of(&engine, 0.0);
        let body = &svg[svg.find("<g transform=\"translate(").expect("the drawing")..];
        assert_eq!(body, include_str!("fixtures/plain-text.svg").trim_end());
        assert!(!svg.contains("font-weight"));
        let json = stored(&engine);
        for key in ["fontWeight", "letterSpacing", "squeeze"] {
            assert!(json.get(key).is_none());
        }
    }
}
