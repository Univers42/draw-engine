//! Faults a review found in the line plan, each on the smallest picture that shows it.

use draw_trace::{LinePlan, PlanStroke};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn picture(w: usize, h: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
    (0..w * h).flat_map(|at| pixel(at % w, at / w)).collect()
}

fn plan(w: usize, h: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> LinePlan {
    LinePlan::of(&picture(w, h, pixel), w, h).expect("a plan")
}

fn strokes(plan: &LinePlan) -> Vec<&PlanStroke> {
    plan.objects.iter().flat_map(|o| &o.strokes).collect()
}

/// A black line three wide across a sheet a hundred by a hundred.
fn on_the_line(x: usize, y: usize) -> bool {
    (10..90).contains(&x) && (20..23).contains(&y)
}

/// A hundredth of that sheet.
fn in_the_patch(x: usize, y: usize) -> bool {
    (60..70).contains(&x) && (60..70).contains(&y)
}

#[test]
fn a_small_clear_patch_is_the_sheet_showing_whatever_colour_it_is_stored_in() {
    let sheet = |patch: [u8; 4]| {
        plan(100, 100, |x, y| {
            match (on_the_line(x, y), in_the_patch(x, y)) {
                (true, _) => BLACK,
                (_, true) => patch,
                _ => WHITE,
            }
        })
    };
    let whole = sheet(WHITE);
    assert_eq!((whole.stats.lines, whole.stats.areas), (1, 0));
    for clear in [[0, 0, 0, 0], [255, 255, 255, 0], [200, 30, 30, 0]] {
        assert_eq!(sheet(clear), whole, "a patch of {clear:?}");
    }
}

#[test]
fn a_partly_see_through_stroke_is_the_colour_it_is_seen_in() {
    // Blue at three fifths, over the white it is seen on: 102, 102, 255.
    let plan = plan(100, 100, |x, y| {
        if on_the_line(x, y) {
            BLACK
        } else if (10..90).contains(&x) && (60..63).contains(&y) {
            [0, 0, 255, 153]
        } else {
            WHITE
        }
    });
    let colours: Vec<u32> = strokes(&plan).iter().map(|s| s.rgb).collect();
    assert_eq!(colours, [0x000000, 0x6666ff], "{colours:06x?}");
}

#[test]
fn a_small_clear_patch_does_not_put_a_picture_of_light_marks_on_a_dark_ground() {
    // Nothing here is dark, but it brings its own white sheet: only a picture that is
    // see-through is one of light marks with no ground.
    let sheet = |patch: [u8; 4]| {
        plan(100, 100, |x, y| {
            match (on_the_line(x, y), in_the_patch(x, y)) {
                (true, _) => [240, 170, 170, 255],
                (_, true) => patch,
                _ => WHITE,
            }
        })
    };
    assert_eq!(sheet([255, 255, 255, 0]), sheet(WHITE));
    assert_eq!(sheet([0, 0, 0, 0]), sheet(WHITE));
}

#[test]
fn a_clear_patch_in_a_sheet_that_is_nearly_white_is_not_a_white_mark() {
    // A cream sheet, near enough to white to be paper and not a ground of its own; the
    // patch, and the soft edge round it, show the board.
    const CREAM: [u8; 4] = [250, 240, 215, 255];
    let sheet = |patch: [u8; 4], soft: [u8; 4]| {
        plan(100, 100, |x, y| {
            let round = (59..71).contains(&x) && (59..71).contains(&y);
            match (on_the_line(x, y), in_the_patch(x, y), round) {
                (true, _, _) => BLACK,
                (_, true, _) => patch,
                (_, _, true) => soft,
                _ => CREAM,
            }
        })
    };
    let whole = sheet(CREAM, CREAM);
    assert_eq!((whole.stats.lines, whole.stats.areas), (1, 0));
    for clear in [[250, 240, 215, 0], [0, 0, 0, 0], [255, 255, 255, 0]] {
        for soft in [CREAM, [250, 240, 215, 100]] {
            let holed = sheet(clear, soft).stats;
            assert_eq!((holed.lines, holed.areas), (1, 0), "a patch of {clear:?}");
        }
    }
}

#[test]
fn a_pinhole_in_a_wash_is_the_wash_and_not_a_dot_of_ink() {
    // A wash, a black line along its top edge, and one white pixel in the wash.
    let sheet = |hole: Option<(usize, usize)>| {
        plan(100, 100, |x, y| {
            if on_the_line(x, y) {
                BLACK
            } else if (20..70).contains(&x) && (23..60).contains(&y) && Some((x, y)) != hole {
                [170, 230, 170, 255]
            } else {
                WHITE
            }
        })
    };
    let whole = sheet(None);
    assert_eq!((whole.stats.lines, whole.stats.areas), (1, 1));
    // In the middle of it, and against the line: there it has the line on one side only.
    for hole in [(45, 45), (45, 23)] {
        let holed = sheet(Some(hole));
        let colours: Vec<u32> = strokes(&holed).iter().map(|s| s.rgb).collect();
        assert_eq!(colours, [0x000000], "a hole at {hole:?}: {colours:06x?}");
        assert_eq!(strokes(&holed), strokes(&whole), "a hole at {hole:?}");
        let ring = |plan: &LinePlan| plan.objects[0].areas[0].ring.clone();
        assert_eq!(holed.stats.areas, 1);
        assert_eq!(ring(&holed), ring(&whole), "a hole at {hole:?}");
    }
}

#[test]
fn a_picture_one_pixel_wide_is_read_and_its_near_marks_are_one_thing() {
    // Two black runs two pixels apart: near enough to be one object.
    let run = |at: usize| {
        if (20..40).contains(&at) || (42..60).contains(&at) {
            BLACK
        } else {
            WHITE
        }
    };
    for (name, plan) in [
        ("tall", plan(1, 100, |_, y| run(y))),
        ("wide", plan(100, 1, |x, _| run(x))),
    ] {
        assert_eq!(plan.stats.lines, 2, "{name}: {:?}", plan.stats);
        assert_eq!(plan.objects.len(), 1, "{name}");
    }
}

#[test]
fn a_mark_two_pixels_square_is_a_dot() {
    for (w, h, left, top) in [(100, 100, 50, 50), (100, 100, 0, 0), (101, 99, 99, 97)] {
        let plan = plan(w, h, |x, y| {
            if (left..left + 2).contains(&x) && (top..top + 2).contains(&y) {
                BLACK
            } else {
                WHITE
            }
        });
        let found = strokes(&plan);
        assert_eq!(found.len(), 1, "at {left},{top}: {:?}", plan.stats);
        for point in &found[0].points {
            let off = (point[0] - left as f32 - 1.0).hypot(point[1] - top as f32 - 1.0);
            assert!(off <= 1.0, "at {left},{top}: {point:?}");
        }
        assert_eq!(found[0].rgb, 0);
    }
}
