//! What the painter asks of the page for a colour, and when it does not ask: a style already
//! set, and a stroke in no colour.

use draw_engine::export::dark_mode_filter;
use draw_engine::is_transparent;
use draw_engine::render::ink::{restyle, stroke_is_painted, PaintedFor};

#[test]
fn a_colour_already_set_is_not_turned_into_a_page_value() {
    let mut held = None;
    let mut turned = Vec::new();
    let mut set = |color: &str| {
        restyle(&mut held, color, |color| {
            turned.push(color.to_string());
            color.len()
        })
    };
    assert_eq!(set("#1e1e1e"), Some(7));
    assert_eq!(set("#1e1e1e"), None, "already set");
    assert_eq!(set("#1e1e1e"), None);
    assert_eq!(set("red"), Some(3), "another, shorter");
    assert_eq!(set("#1e1e1e"), Some(7), "and back");
    assert_eq!(turned, ["#1e1e1e", "red", "#1e1e1e"]);
}

/// Every way of writing no colour that a stored element may hold and the engine reads.
const CLEAR: [&str; 7] = [
    "transparent",
    "TRANSPARENT",
    " transparent ",
    "#00000000",
    "#ffffff00",
    "#1E1E1E00",
    "#0000",
];

#[test]
fn a_stroke_in_no_colour_is_left_out_of_the_board_and_of_no_file() {
    for color in CLEAR {
        assert!(!stroke_is_painted(color, PaintedFor::Board), "{color:?}");
        assert!(stroke_is_painted(color, PaintedFor::File), "{color:?}");
    }
    for picture in [PaintedFor::Board, PaintedFor::File] {
        for color in [
            "#1e1e1e",
            "#00000001",
            "#0001",
            "#000000",
            "red",
            "#000",
            "",
        ] {
            assert!(stroke_is_painted(color, picture), "{color:?} {picture:?}");
        }
    }
}

#[test]
fn a_dark_sheet_turns_no_clear_colour_into_one_that_shows_nor_the_other_way() {
    // The question is asked of the colour on the context, which a dark theme or a dark
    // export has turned by then: the answer has to be the stored colour's.
    for color in CLEAR {
        let turned = dark_mode_filter(color);
        assert!(is_transparent(&turned), "{color:?} became {turned:?}");
    }
    for color in ["#1e1e1e", "#ffffff", "#00000001", "#ff000080"] {
        let turned = dark_mode_filter(color);
        assert!(!is_transparent(&turned), "{color:?} became {turned:?}");
    }
}

#[test]
fn a_colour_that_is_no_colour_is_read_and_not_choked_on() {
    // Nine bytes, and the seventh is the middle of a letter. Any string can be stored, and
    // a board somebody else is on is painted from what they sent.
    assert!(!is_transparent("#ff000é0"));
    assert!(!is_transparent("#00é"));
}
