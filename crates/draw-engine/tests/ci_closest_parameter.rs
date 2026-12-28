//! The nearest place on a curve to a point.
//!
//! A label dragged along its arrow, and a label kept on the piece of an arrow the eraser
//! cut, are both put at "the place on the path nearest here" (`path_fraction_at_point`).
//! The search for it kept the wrong half of its interval as often as not, so the answer
//! was up to a sixty-fourth of the span from the nearest place — five units on a 340-unit
//! arrow.

use draw_engine::math::{bezier_point, chord_cubic, cubic_closest_parameter, Cubic};

fn away(curve: &Cubic, t: f64, at: [f64; 2]) -> f64 {
    let p = bezier_point(curve, t);
    (p[0] - at[0]).hypot(p[1] - at[1])
}

/// On a straight run the nearest place is the foot of the perpendicular, and the
/// parameter is how far along that is.
#[test]
fn the_nearest_place_on_a_straight_run_is_the_foot_of_the_perpendicular() {
    let run = chord_cubic([0.0, 0.0], [339.0, 0.0]);
    for x in [1.0, 100.0, 200.0, 237.3, 338.0] {
        let t = cubic_closest_parameter(&run, [x, 25.0]);
        assert!(
            (t * 339.0 - x).abs() < 1e-3,
            "nearest to x = {x} was put at {}",
            t * 339.0
        );
    }
    // Off either end, the end.
    assert!(cubic_closest_parameter(&run, [-40.0, 3.0]) < 1e-6);
    assert!(cubic_closest_parameter(&run, [400.0, 3.0]) > 1.0 - 1e-6);
}

/// On a curve there is no formula to hold it to, so it is held to a walk fine enough to
/// be the answer: nothing on the curve is nearer than what was found.
#[test]
fn nothing_on_a_curve_is_nearer_than_the_place_found() {
    let bow: Cubic = [[0.0, 0.0], [100.0, 180.0], [260.0, -140.0], [400.0, 40.0]];
    for at in [[50.0, 90.0], [199.0, 3.0], [310.0, -60.0], [390.0, 100.0]] {
        let found = away(&bow, cubic_closest_parameter(&bow, at), at);
        let nearest = (0..=20_000)
            .map(|i| away(&bow, f64::from(i) / 20_000.0, at))
            .fold(f64::INFINITY, f64::min);
        assert!(
            found <= nearest + 1e-3,
            "{found} from {at:?}, when the curve comes within {nearest}"
        );
    }
}
