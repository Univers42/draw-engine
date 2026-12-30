//! A new text is anchored on the click.
//!
//! The oracle makes a new text with its **anchor** on the point clicked: `x: opts.x −
//! metrics.width × ratio`, the ratio a half for centred text and one for right-aligned
//! (`packages/element/src/newElement.ts@1118751f:303-333`, `:361-377`). Typing then grows
//! it about that anchor (`getAdjustedDimensions`), so the middle of a centred line is the
//! click, and a right-aligned line ends on it.
//!
//! Ours put the empty box's **left edge** on the click whatever the alignment
//! (`engine/text.rs` › `text_creation_point`, for the Text tool's click through
//! `engine/pointer_end.rs` › `end_text` and for a double click through
//! `handle_double_click`), and the box is four units wide: a centred text's middle was
//! two units right of the click — two screen pixels at any zoom, the box being four
//! pixels on screen — and a right-aligned text's end four.
//!
//! With the grid on the point is the grid's, floored from the click
//! (`getTextCreationGridPoint`, `App.tsx@1118751f:1524-1542`), and the oracle hands that
//! point to the same `newTextElement` (`:7019-7027`, `:7045-7047`): the anchor goes on
//! the grid point.

mod common;
use common::*;
use draw_engine::*;

const CLICK: (f64, f64) = (400.0, 60.0);

/// How the text is begun: a click with the Text tool, or a double click on bare paper
/// with the Selection tool.
#[derive(Clone, Copy, Debug)]
enum By {
    TextTool,
    DoubleClick,
}

/// Begin a text at `at` in `engine`, type a word, and finish.
fn write_in(engine: &mut DrawEngine, by: By, at: (f64, f64), align: TextAlign) -> DrawElement {
    engine.set_text_align(align);
    match by {
        By::TextTool => {
            engine.set_tool(DrawTool::Text);
            engine.begin_pointer(at.0, at.1, false, false);
            engine.end_pointer();
        }
        By::DoubleClick => {
            engine.set_tool(DrawTool::Select);
            engine.handle_double_click(at.0, at.1);
        }
    }
    let id = engine
        .drain_events()
        .text_edit
        .unwrap_or_else(|| panic!("{by:?} at {at:?} opens a text for typing"))
        .id;
    engine.update_text_edit("Hello");
    engine.commit_text_edit("Hello", true);
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .expect("the text is kept")
}

/// [`write_in`] on an empty board at [`CLICK`].
fn write(by: By, align: TextAlign) -> DrawElement {
    write_in(&mut engine_with_measure(vec![]), by, CLICK, align)
}

/// Where the text's alignment pins it: its left edge, its middle or its right edge.
fn anchor_of(text: &DrawElement, align: TextAlign) -> f64 {
    match align {
        TextAlign::Left => text.x,
        TextAlign::Center => text.x + text.width / 2.0,
        TextAlign::Right => text.x + text.width,
    }
}

#[test]
fn a_left_aligned_text_begins_on_the_click() {
    for by in [By::TextTool, By::DoubleClick] {
        let text = write(by, TextAlign::Left);
        assert!(
            (text.x - CLICK.0).abs() < 1e-9,
            "{by:?}: clicked at {}, the line begins at {}",
            CLICK.0,
            text.x
        );
    }
}

#[test]
fn a_centred_text_is_centred_on_the_click() {
    let text = write(By::TextTool, TextAlign::Center);
    let middle = text.x + text.width / 2.0;
    assert!(
        (middle - CLICK.0).abs() < 1e-9,
        "clicked at {}, the line's middle is at {middle}",
        CLICK.0
    );
}

#[test]
fn a_right_aligned_text_ends_on_the_click() {
    let text = write(By::TextTool, TextAlign::Right);
    let end = text.x + text.width;
    assert!(
        (end - CLICK.0).abs() < 1e-9,
        "clicked at {}, the line ends at {end}",
        CLICK.0
    );
}

/// A double click on bare paper makes the same text by the same rule
/// (`startTextEditing`, `App.tsx@1118751f:7019-7047`).
#[test]
fn a_double_click_anchors_its_text_on_the_click_too() {
    for align in [TextAlign::Center, TextAlign::Right] {
        let text = write(By::DoubleClick, align);
        let anchor = anchor_of(&text, align);
        assert!(
            (anchor - CLICK.0).abs() < 1e-9,
            "{align:?}: double-clicked at {}, the line's anchor is at {anchor}",
            CLICK.0
        );
    }
}

/// The first line is still centred on the click from top to bottom, whatever the
/// alignment: the anchor moves the box sideways only.
#[test]
fn the_alignment_moves_a_new_text_sideways_only() {
    for by in [By::TextTool, By::DoubleClick] {
        let top = write(by, TextAlign::Left).y;
        for align in [TextAlign::Center, TextAlign::Right] {
            let text = write(by, align);
            assert!(
                (text.y - top).abs() < 1e-9,
                "{by:?}, {align:?}: the line's top is at {}, a left-aligned one's at {top}",
                text.y
            );
        }
    }
}

/// With the grid on, the anchor goes on the grid point the click is floored to: the
/// middle of a centred text, the end of a right-aligned one. The grid is 20; a click at
/// 407 is floored to 400.
#[test]
fn with_the_grid_on_the_anchor_goes_on_the_grid_point() {
    let mut off = Vec::new();
    for by in [By::TextTool, By::DoubleClick] {
        for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
            let mut engine = engine_with_measure(vec![]);
            engine.set_grid(GridSettings {
                enabled: true,
                size: 20.0,
                step: 5,
                snap: true,
            });
            let text = write_in(&mut engine, by, (407.0, 67.0), align);
            assert_close(text.y, 60.0);
            let anchor = anchor_of(&text, align);
            if (anchor - 400.0).abs() > 1e-9 {
                off.push(format!("{by:?}, {align:?}: {anchor}"));
            }
        }
    }
    assert!(
        off.is_empty(),
        "clicked at 407 on a grid of 20, the line's anchor is not at 400: {}",
        off.join("; ")
    );
}

/// Zoomed in, the anchor is still the click: nothing of the empty box's width is left
/// between the two, however wide that box is on screen.
#[test]
fn zoomed_in_a_centred_text_is_still_centred_on_the_click() {
    for by in [By::TextTool, By::DoubleClick] {
        let mut engine = engine_with_measure(vec![]);
        engine.set_camera(Camera {
            scale: 4.0,
            x: 0.0,
            y: 0.0,
        });
        // The pointer is in screen pixels: 400 on screen is 100 on the board at 400 %.
        let text = write_in(&mut engine, by, CLICK, TextAlign::Center);
        let middle = text.x + text.width / 2.0;
        assert!(
            (middle - 100.0).abs() < 1e-9,
            "{by:?}: clicked at 100 on the board, the line's middle is at {middle}"
        );
    }
}
