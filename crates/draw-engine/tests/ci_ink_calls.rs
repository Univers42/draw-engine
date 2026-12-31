//! What the painter asks of the page for a colour, and when it does not ask.

use draw_engine::render::ink::restyle;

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
