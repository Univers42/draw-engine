//! A stroke carries its own width.
//!
//! A freehand stroke's width used to be one thing only: worked out from the speed of the
//! hand (`freehand.rs` › `radius_at`), thinning as it went faster and drawn to a point at
//! its end. That cannot hold a tablet pen's real pressure, a line traced from a picture, or
//! a path brought in with a width of its own. So a stroke may now store how hard the pen
//! pressed at each of its points — Excalidraw's `pressures`
//! (`packages/element/src/types.ts@1118751f:434-435`) — and is then as wide at each point
//! as it was pressed, with round ends; one whose pressures are all one number is a line of
//! one width.
//!
//! Two things are held here above the rest:
//!
//! - **a stroke with no pressures is the stroke it always was**, to the character of the
//!   path the canvas fills — the fingerprints below were taken from the engine before a
//!   stroke could carry anything;
//! - **nothing that edits a stroke leaves its pressures a different length from its
//!   points**: every edit that changes how many points a stroke has is walked through, and
//!   the two lists are counted after each.

mod common;
use common::*;
use draw_engine::freehand::{
    pressure_for_radius, radius_at, radius_for_pressure, stroke_outline_corners, stroke_outline_of,
    Beyond, Ink, Pressed, THINNING,
};
use draw_engine::render::path_data::{
    freehand_key, freehand_key_cut, freehand_key_of, freehand_path_data, freehand_path_data_cut,
    freehand_path_data_of,
};
use draw_engine::render::reveal::{partial_points, partial_pressures};
use draw_engine::scene::rig::{ink_of, Cut};
use draw_engine::*;

// ---------------------------------------------------------------------------------------
// Strokes
// ---------------------------------------------------------------------------------------

/// A line a hand might draw: it wanders, and its samples are now close and now far.
///
/// Each number is rounded far below anything drawn, because what a sine's last bits are is
/// the machine's to say: the samples are then the same on all of them, to the bit, and so
/// is the key made from their bits.
fn hand() -> Vec<[f64; 2]> {
    let same = |v: f64| (v * f64::from(1 << 30)).round() / f64::from(1 << 30);
    (0..60)
        .map(|i| {
            let t = f64::from(i);
            [
                same(t * 3.0 + (t * 0.37).sin() * 9.0),
                same((t * 0.21).cos() * 40.0 + t * t * 0.02),
            ]
        })
        .collect()
}

/// A flick: every step further than the speed at which a line is thinnest.
fn fast() -> Vec<[f64; 2]> {
    (0..12)
        .map(|i| [f64::from(i) * 22.0, f64::from(i % 3) * 15.0])
        .collect()
}

/// A box written by a script, its samples on its sides: a loop that joins on a corner.
fn square() -> Vec<[f64; 2]> {
    vec![
        [0.0, 0.0],
        [30.0, 0.0],
        [60.0, 0.0],
        [60.0, 30.0],
        [60.0, 60.0],
        [30.0, 60.0],
        [0.0, 60.0],
        [0.0, 30.0],
        [0.0, 0.0],
    ]
}

fn pair() -> Vec<[f64; 2]> {
    vec![[0.0, 0.0], [5.0, 7.0]]
}

/// Eleven samples ten apart along y = 0, from x = 0 to x = 100.
fn run() -> Vec<[f64; 2]> {
    (0..=10).map(|i| [f64::from(i) * 10.0, 0.0]).collect()
}

/// A freehand stroke through `points` from (`x`, `y`), as one is stored once drawn.
fn stroke(id: &str, x: f64, y: f64, points: &[[f64; 2]]) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x,
            y,
            width: 0.0,
            height: 0.0,
        },
    );
    element.id = id.into();
    element.width = points.iter().map(|p| p[0]).fold(1.0, f64::max);
    element.height = points.iter().map(|p| p[1]).fold(1.0, f64::max);
    element.points = Some(points.to_vec());
    element
}

/// [`stroke`], pressed: lightly where it begins and as hard as a pen goes where it ends.
fn pressed_stroke(id: &str, x: f64, y: f64, points: &[[f64; 2]]) -> DrawElement {
    let mut element = stroke(id, x, y, points);
    element.pressures = Some(ramp(points.len()));
    element
}

/// `count` pressures from 0.2 up to 1, evenly: no two alike, so a pressure on the wrong
/// point is a pressure that can be seen to be wrong.
fn ramp(count: usize) -> Vec<f64> {
    (0..count)
        .map(|i| 0.2 + 0.8 * i as f64 / (count - 1) as f64)
        .collect()
}

fn alive(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect()
}

fn strokes(engine: &DrawEngine) -> Vec<DrawElement> {
    alive(engine)
        .into_iter()
        .filter(|element| element.kind == DrawElementType::Freedraw)
        .collect()
}

fn element_of(engine: &DrawEngine, id: &str) -> DrawElement {
    alive(engine)
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

/// The rule of this file: every element of the scene either has a pressure for each of
/// its points, or has none at all. `what` is the edit that was just made.
fn assert_in_step(engine: &DrawEngine, what: &str) {
    for element in alive(engine) {
        let Some(pressures) = element.pressures.as_ref() else {
            continue;
        };
        let points = element.points.as_ref().map_or(0, Vec::len);
        assert_eq!(
            pressures.len(),
            points,
            "{what}: {} ({:?}) has {} pressures for {points} points",
            element.id,
            element.kind,
            pressures.len()
        );
        assert_eq!(
            element.kind,
            DrawElementType::Freedraw,
            "{what}: only a stroke is pressed, and {} is not one",
            element.id
        );
    }
}

/// A pen drawn through `samples` — where it was and how hard it pressed — as the host
/// reports one: the pressure before the press and before each move.
fn pen(engine: &mut DrawEngine, samples: &[(f64, f64, f64)]) {
    pen_held(engine, samples);
    // A release reports nothing pressed. Nothing reads it.
    engine.set_pointer_pressure(0.0);
    engine.end_pointer();
}

/// [`pen`], the button still down.
fn pen_held(engine: &mut DrawEngine, samples: &[(f64, f64, f64)]) {
    let (x, y, pressure) = samples[0];
    engine.set_pointer_pressure(pressure);
    engine.begin_pointer(x, y, false, false);
    for &(x, y, pressure) in &samples[1..] {
        engine.set_pointer_pressure(pressure);
        engine.move_pointer(x, y, false, false);
    }
}

/// Six samples of a stroke going right from (100, 100), each pressed as `pressures` says.
fn samples(pressures: [f64; 6]) -> Vec<(f64, f64, f64)> {
    pressures
        .iter()
        .enumerate()
        .map(|(i, pressure)| (100.0 + 30.0 * i as f64, 100.0 + 4.0 * i as f64, *pressure))
        .collect()
}

fn pencil() -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Freedraw);
    engine
}

// ---------------------------------------------------------------------------------------
// The law: how wide a pressure is
// ---------------------------------------------------------------------------------------

mod the_law {
    use super::*;

    /// Pressed as hard as it goes, a stroke is exactly as wide as it says it is: what a
    /// path brought in with a width of its own needs to be drawn at that width.
    #[test]
    fn pressed_as_hard_as_it_goes_is_the_whole_width() {
        assert_close(radius_for_pressure(10.0, 1.0, THINNING), 5.0);
        assert_close(radius_for_pressure(3.0, 1.0, THINNING), 1.5);
    }

    /// And barely touching is the fastest flick a hand can make: two fifths of it.
    #[test]
    fn the_lightest_touch_is_the_fastest_flick() {
        assert_close(radius_for_pressure(10.0, 0.0, THINNING), 2.0);
        assert_close(
            radius_for_pressure(10.0, 0.0, THINNING),
            radius_at(10.0, 5000.0, THINNING),
        );
    }

    /// One law for both kinds of stroke: a pressure is the speed it stands for, so every
    /// width a hand's speed gives, a pressure can say — and a stroke a mouse drew can be
    /// written down as pressures without changing how wide it is anywhere.
    #[test]
    fn a_pressure_is_as_wide_as_the_speed_it_stands_for() {
        // 14 units a sample is the speed at which a line is thinnest (`FULL_SPEED`).
        for step in 0..=28 {
            let speed = f64::from(step) * 0.5;
            let pressure = 1.0 - speed / 14.0;
            let (by_speed, by_pressure) = (
                radius_at(8.0, speed, THINNING),
                radius_for_pressure(8.0, pressure, THINNING),
            );
            assert!(
                (by_speed - by_pressure).abs() < 1e-12,
                "at {speed} a sample: {by_speed} by its speed, {by_pressure} by its pressure"
            );
        }
    }

    /// Half way is half way: a straight line through the pressure, nothing eased.
    #[test]
    fn the_width_is_a_straight_line_through_the_pressure() {
        assert_close(radius_for_pressure(10.0, 0.5, THINNING), 3.5);
        assert_close(radius_for_pressure(10.0, 0.25, THINNING), 2.75);
        // With no thinning a pressure says nothing, as a speed does not.
        assert_close(radius_for_pressure(10.0, 0.1, 0.0), 5.0);
    }

    /// A pressure outside what a pen can press is the nearest it can, which is ours; one
    /// that is no number is the middle, which is the oracle's
    /// (`packages/excalidraw/data/restore.ts@1118751f:209-212`).
    #[test]
    fn a_pressure_no_pen_could_give_is_read_as_one_it_could() {
        assert_close(radius_for_pressure(10.0, 7.0, THINNING), 5.0);
        assert_close(radius_for_pressure(10.0, -3.0, THINNING), 2.0);
        assert_close(radius_for_pressure(10.0, f64::NAN, THINNING), 3.5);
        assert_close(radius_for_pressure(10.0, f64::INFINITY, THINNING), 3.5);
    }

    /// The other way round, for whatever measured a width and has to write it down.
    #[test]
    fn a_width_is_written_down_as_the_pressure_that_gives_it() {
        for step in 0..=20 {
            let pressure = f64::from(step) / 20.0;
            let radius = radius_for_pressure(6.0, pressure, THINNING);
            assert!(
                (pressure_for_radius(6.0, radius, THINNING) - pressure).abs() < 1e-12,
                "{pressure} came back as {}",
                pressure_for_radius(6.0, radius, THINNING)
            );
        }
        // A line 6 wide measured 3 wide is half the width: a radius of 1.5 of 3.
        assert_close(pressure_for_radius(6.0, 1.5, THINNING), 1.0 - 0.5 / 0.6);
        // What the law cannot give is the nearest it can: no thinner than its lightest
        // touch, no wider than the stroke.
        assert_close(pressure_for_radius(6.0, 0.1, THINNING), 0.0);
        assert_close(pressure_for_radius(6.0, 99.0, THINNING), 1.0);
        // And nothing to divide by is not a number nobody can read.
        assert_close(pressure_for_radius(0.0, 1.0, THINNING), 1.0);
        assert_close(pressure_for_radius(6.0, 1.0, 0.0), 1.0);
        assert_close(pressure_for_radius(6.0, f64::NAN, THINNING), 1.0);
    }
}

// ---------------------------------------------------------------------------------------
// A stroke with no pressures is today's stroke
// ---------------------------------------------------------------------------------------

mod todays_stroke {
    use super::*;

    fn fnv(text: &str) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// A stroke's unit and the zoom it is seen at: 100%, far out, close in, and made at
    /// depth both ways.
    const VIEWS: [(f64, f64); 5] = [
        (1.0, 1.0),
        (1.0, 0.15),
        (1.0, 8.0),
        (0.25, 4.0),
        (4.0, 0.25),
    ];

    /// Every path the canvas would fill `points` from, three widths at five views, as one
    /// text: `path` is the function that writes one.
    fn told(path: impl Fn(f64, f64, f64) -> Option<String>) -> String {
        let mut all = String::new();
        for width in [1.0, 2.0, 4.0] {
            for (unit, detail) in VIEWS {
                all.push_str(&path(width, unit, detail).unwrap_or_default());
                all.push('|');
            }
        }
        all
    }

    /// The fingerprints of fifteen paths of each of four strokes, and of each one's cache
    /// key, **taken from the engine before a stroke could carry a width** (engine
    /// `feature/draw-vectors` at `cf5ffb7`, 2026-12-29). The path is the picture: a
    /// stroke that stores no pressure fills the same characters it filled then.
    const AS_IT_WAS: [(&str, u64, u64); 4] = [
        ("hand", 0xf5e5_d70a_52f5_1a81, 0x703c_e58e_8c58_91a4),
        ("fast", 0xc256_4e80_9c6a_8b93, 0x96c6_9421_a652_f00d),
        ("square", 0x188f_efaf_9e5e_be77, 0x8ea2_0c6b_0f76_e69d),
        ("pair", 0xb110_d0e3_e2bf_1e49, 0x5f40_ccd5_a3a4_bf5c),
    ];
    /// The same for a piece cut from the hand's line at a joint, the samples past a cut
    /// kept — cut at both of its ends, at its start alone, at its end alone: five paths
    /// each, and the key. (Whether it has samples before its first point, and after its
    /// last.)
    const A_CUT_PIECE_AS_IT_WAS: [(bool, bool, u64, u64); 3] = [
        (true, true, 0x0f48_4766_363c_b131, 0x20d5_6dd6_7215_95d0),
        (true, false, 0xc524_527a_4f07_6ce5, 0x4652_cd60_eb57_1c39),
        (false, true, 0xe0db_b041_5503_5da8, 0xa441_a588_bc16_2532),
    ];

    fn named(name: &str) -> Vec<[f64; 2]> {
        match name {
            "hand" => hand(),
            "fast" => fast(),
            "square" => square(),
            _ => pair(),
        }
    }

    #[test]
    fn a_stroke_with_no_pressures_is_filled_from_the_path_it_always_was() {
        for (name, path, key) in AS_IT_WAS {
            let points = named(name);
            assert_eq!(
                fnv(&told(|width, unit, detail| freehand_path_data(
                    &points, width, unit, detail
                ))),
                path,
                "{name}: the path a stroke with no pressures is filled from has changed"
            );
            assert_eq!(freehand_key(&points, 2.0, 1.0, 1.0), key, "{name}: its key");
        }
    }

    /// And by the way the painter now asks (`Ink`, `freehand_path_data_of`): the same.
    #[test]
    fn the_painters_own_road_to_it_is_the_same_path() {
        for (name, path, key) in AS_IT_WAS {
            let points = named(name);
            let ink = Ink::of(&points);
            assert_eq!(
                fnv(&told(|width, unit, detail| freehand_path_data_of(
                    ink, width, unit, detail
                ))),
                path,
                "{name}: asked as the painter asks"
            );
            assert_eq!(freehand_key_of(ink, 2.0, 1.0, 1.0), key, "{name}: its key");
        }
    }

    #[test]
    fn a_piece_cut_at_a_joint_with_no_pressures_is_as_it_was_too() {
        let whole = hand();
        for (lead, trail, path, key) in A_CUT_PIECE_AS_IT_WAS {
            let what = format!("cut at its start: {lead}, at its end: {trail}");
            let beyond = Beyond {
                before: if lead { &whole[8..10] } else { &[] },
                after: if trail { &whole[40..42] } else { &[] },
            };
            let mut all = String::new();
            let mut asked = String::new();
            for (unit, detail) in VIEWS {
                all.push_str(
                    &freehand_path_data_cut(&whole[10..40], beyond, 4.0, unit, detail)
                        .unwrap_or_default(),
                );
                all.push('|');
                let ink = Ink {
                    points: &whole[10..40],
                    beyond,
                    pressed: Pressed::NONE,
                };
                asked.push_str(&freehand_path_data_of(ink, 4.0, unit, detail).unwrap_or_default());
                asked.push('|');
            }
            assert_eq!(
                fnv(&all),
                path,
                "{what}: the path of a cut piece has changed"
            );
            assert_eq!(fnv(&asked), path, "{what}: asked as the painter asks");
            assert_eq!(
                freehand_key_cut(&whole[10..40], beyond, 4.0, 1.0, 1.0),
                key,
                "{what}: its key"
            );
        }
    }

    /// Pressures that are not one for each point say nothing about which point each is
    /// for: they are not read, and the stroke is the one a mouse drew.
    #[test]
    fn pressures_that_are_not_one_for_each_point_are_not_read() {
        let points = hand();
        let plain = freehand_path_data(&points, 2.0, 1.0, 1.0);
        for count in [1, 59, 61] {
            let pressures = vec![1.0; count];
            let ink = Ink {
                points: &points,
                beyond: Beyond::NONE,
                pressed: Pressed {
                    own: &pressures,
                    ..Pressed::NONE
                },
            };
            assert_eq!(
                freehand_path_data_of(ink, 2.0, 1.0, 1.0),
                plain,
                "{count} pressures for 60 points"
            );
            assert_eq!(
                freehand_key_of(ink, 2.0, 1.0, 1.0),
                freehand_key(&points, 2.0, 1.0, 1.0),
                "and it is keyed as the stroke it is drawn as"
            );
        }
    }

    /// A mouse reports a half for as long as its button is down. Nothing is recorded, and
    /// the stroke is written exactly as it was before there was anything to record.
    #[test]
    fn a_mouse_writes_no_pressure_at_all() {
        let mut told = pencil();
        pen(&mut told, &samples([0.5; 6]));
        // And a host that never says how hard: every host there was until now.
        let mut untold = pencil();
        untold.begin_pointer(100.0, 100.0, false, false);
        for i in 1..6 {
            let i = f64::from(i);
            untold.move_pointer(100.0 + 30.0 * i, 100.0 + 4.0 * i, false, false);
        }
        untold.end_pointer();

        for engine in [&told, &untold] {
            let drawn = strokes(engine);
            assert_eq!(drawn.len(), 1);
            let written = serde_json::to_value(&drawn[0]).expect("json");
            assert!(
                written.get("pressures").is_none() && written.get("simulatePressure").is_none(),
                "a mouse's stroke says nothing of pressure: {written}"
            );
        }
        assert_eq!(
            strokes(&told)[0].points,
            strokes(&untold)[0].points,
            "and it goes where it went"
        );
    }
}

// ---------------------------------------------------------------------------------------
// The outline of a stroke that carries its width
// ---------------------------------------------------------------------------------------

mod its_outline {
    use super::*;

    pub(super) fn pressed<'a>(points: &'a [[f64; 2]], pressures: &'a [f64]) -> Ink<'a> {
        Ink {
            points,
            beyond: Beyond::NONE,
            pressed: Pressed {
                own: pressures,
                ..Pressed::NONE
            },
        }
    }

    /// How far `at` is from the run along y = 0 from x = 0 to x = 100.
    fn from_the_run(at: [f64; 2]) -> f64 {
        let x = at[0].clamp(0.0, 100.0);
        (at[0] - x).hypot(at[1])
    }

    /// The marker line: every pressure one number, and every point of the outline is one
    /// distance from the line — along its sides and round both of its ends.
    #[test]
    fn one_pressure_is_one_width_from_end_to_end_with_round_ends() {
        let points = run();
        let pressures = vec![0.5; points.len()];
        let (outline, _) = stroke_outline_of(pressed(&points, &pressures), 8.0, THINNING);
        // Half of 8, less three tenths for a pressure of a half.
        let radius = 2.8;
        assert!(outline.len() > 2 * points.len(), "sides and two round ends");
        for at in &outline {
            assert!(
                (from_the_run(*at) - radius).abs() < 1e-9,
                "{at:?} is {} from the line, not {radius}",
                from_the_run(*at)
            );
        }
        // Round ends reach a radius past the first and the last sample.
        let [min_x, min_y, max_x, max_y] = freehand::points_bounds(&outline);
        assert_close(min_x, -radius);
        assert_close(max_x, 100.0 + radius);
        assert_close(min_y, -radius);
        assert_close(max_y, radius);

        // Where the same line drawn by a mouse ends on its last sample, drawn to a point:
        // that is the taper a marker does not have.
        let (by_mouse, _) = stroke_outline_corners(&points, 8.0, THINNING);
        let [min_x, _, max_x, _] = freehand::points_bounds(&by_mouse);
        assert_close(min_x, 0.0);
        assert_close(max_x, 100.0);
    }

    /// The ends are round all the way: twelve steps of a half turn each, none of them a
    /// corner the line is taken straight through.
    #[test]
    fn a_round_end_is_a_half_turn_in_twelve_steps() {
        let points = run();
        let pressures = vec![1.0; points.len()];
        let (outline, corners) = stroke_outline_of(pressed(&points, &pressures), 8.0, THINNING);
        // Eleven samples a side, and eleven points between the two sides at each end.
        assert_eq!(outline.len(), 2 * 11 + 2 * 11);
        // Only the four points where a side meets a round end are kept as a corner is.
        let kept: Vec<[f64; 2]> = outline
            .iter()
            .zip(&corners)
            .filter_map(|(at, corner)| corner.then_some(*at))
            .collect();
        assert_eq!(kept.len(), 4, "{kept:?}");
        for at in &kept {
            assert!(
                (at[0] == 0.0 || at[0] == 100.0) && at[1].abs() == 4.0,
                "{at:?} is not where a side meets an end"
            );
        }
        let past_the_end: Vec<[f64; 2]> = outline
            .iter()
            .copied()
            .filter(|at| at[0] > 100.0 + 1e-9)
            .collect();
        assert_eq!(past_the_end.len(), 11);
        for pair in past_the_end.windows(2) {
            let turn = |at: [f64; 2]| at[1].atan2(at[0] - 100.0);
            assert_close(
                (turn(pair[1]) - turn(pair[0])).abs(),
                std::f64::consts::PI / 12.0,
            );
        }
    }

    /// Thick where it was pressed hard and thin where it was not: at each sample the two
    /// sides are as far apart as that sample's pressure says.
    #[test]
    fn it_is_as_wide_at_each_sample_as_the_pen_pressed_there() {
        let points = run();
        let pressures = ramp(points.len());
        let (outline, _) = stroke_outline_of(pressed(&points, &pressures), 8.0, THINNING);
        for (index, point) in points.iter().enumerate() {
            let radius = radius_for_pressure(8.0, pressures[index], THINNING);
            for side in [radius, -radius] {
                assert!(
                    outline
                        .iter()
                        .any(|at| (at[0] - point[0]).abs() < 1e-9 && (at[1] - side).abs() < 1e-9),
                    "sample {index}, pressed {}: no side at {side}",
                    pressures[index]
                );
            }
        }
        // 2.08 to a side where it begins, at a pressure of 0.2, and 4 where it ends, at 1.
        assert_close(radius_for_pressure(8.0, pressures[0], THINNING), 2.08);
        assert_close(radius_for_pressure(8.0, pressures[10], THINNING), 4.0);
    }

    /// The same of the path the canvas fills, curves and all, seen close: ink a tenth of
    /// a unit inside the width, and none a tenth outside it — beside the line, and past
    /// each of its ends.
    #[test]
    fn the_path_the_canvas_fills_is_that_line() {
        let points = run();
        let pressures = vec![0.5; points.len()];
        let data = freehand_path_data_of(pressed(&points, &pressures), 8.0, 1.0, 64.0)
            .expect("a path to fill");
        let ink = steps_of(&data);
        let radius = 2.8;
        for x in [0.0, 13.0, 50.0, 87.0, 100.0] {
            for side in [1.0, -1.0] {
                assert!(inked(&ink, [x, side * (radius - 0.1)]), "ink at {x}");
                assert!(
                    !inked(&ink, [x, side * (radius + 0.1)]),
                    "none past it at {x}"
                );
            }
        }
        for (end, out) in [(0.0, -1.0), (100.0, 1.0)] {
            assert!(
                inked(&ink, [end + out * (radius - 0.1), 0.0]),
                "a round end"
            );
            assert!(
                !inked(&ink, [end + out * (radius + 0.1), 0.0]),
                "and no more"
            );
            // Round, not square: nothing in the corner a square end would fill.
            let corner = radius * 0.85;
            assert!(!inked(&ink, [end + out * corner, corner]), "no corner");
        }
    }

    /// A line of one width is one width to its ends on the canvas too, where its outline
    /// has been simplified for the zoom and smoothed: 100%, and a line two wide. A point
    /// is rounded off by as much as its neighbours are far, and on a straight side
    /// simplified to its two ends that is half the stroke — so the points where a side
    /// meets a round end are gone straight through, and the side is the side to the end.
    #[test]
    fn a_line_of_one_width_is_one_width_to_its_ends_once_simplified() {
        let points = run();
        let pressures = vec![1.0; points.len()];
        let ink = pressed(&points, &pressures);
        let shape = draw_engine::render::path_data::freehand_shape_of(ink, 2.0, 1.0, 1.0);
        assert!(
            shape.outline.len() < 2 * points.len(),
            "simplified: {} points",
            shape.outline.len()
        );
        for corner in [[0.0, 1.0], [0.0, -1.0], [100.0, 1.0], [100.0, -1.0]] {
            assert!(
                shape
                    .outline
                    .iter()
                    .zip(&shape.corners)
                    .any(|(at, kept)| *kept
                        && (at[0] - corner[0]).abs() < 1e-9
                        && (at[1] - corner[1]).abs() < 1e-9),
                "{corner:?}, where a side meets a round end, is kept and gone straight through"
            );
        }
        // And so there is ink a twentieth inside its width all the way along, beside its
        // ends as in its middle.
        let data = freehand_path_data_of(ink, 2.0, 1.0, 1.0).expect("a path to fill");
        let filled = steps_of(&data);
        for x in [0.5, 2.0, 10.0, 25.0, 50.0, 75.0, 90.0, 98.0, 99.5] {
            for side in [0.95, -0.95] {
                assert!(inked(&filled, [x, side]), "its whole width at x = {x}");
            }
        }
    }

    /// Its two sides meet further out than the line is wide, so it does not draw in
    /// towards the corner from the point before it: eight wide a step from the corner is
    /// eight wide.
    #[test]
    fn a_line_is_as_wide_going_into_a_corner_as_along_its_run() {
        let points = [
            [0.0, 0.0],
            [50.0, 0.0],
            [80.0, 0.0],
            [100.0, 0.0],
            [100.0, 20.0],
            [100.0, 50.0],
            [100.0, 100.0],
        ];
        let (outline, _) = stroke_outline_of(pressed(&points, &[1.0; 7]), 8.0, THINNING);
        for along in [85.0, 90.0, 95.0] {
            for (side, there) in [(3.8, true), (-3.8, true), (4.2, false), (-4.2, false)] {
                assert_eq!(
                    inked(&outline, [along, side]),
                    there,
                    "{side} from the middle, {} short of the corner",
                    100.0 - along
                );
            }
        }
        // A spike is cut short, no further out than twice the half-width.
        let spike = [
            [0.0, 0.0],
            [50.0, 0.0],
            [100.0, 0.0],
            [50.0, 14.0],
            [0.0, 28.0],
        ];
        let (outline, _) = stroke_outline_of(pressed(&spike, &[1.0; 5]), 8.0, THINNING);
        let furthest = outline.iter().map(|p| p[0]).fold(0.0, f64::max);
        assert!(furthest <= 108.0 + 1e-9, "{furthest}");
    }

    /// A loop that begins and ends on a corner has no ends to round: it goes round the
    /// corner it began at as it goes round the others, as wide as it was pressed.
    #[test]
    fn a_loop_that_joins_on_a_corner_has_no_ends() {
        let points = square();
        let pressures = vec![1.0; points.len()];
        let (outline, corners) = stroke_outline_of(pressed(&points, &pressures), 4.0, THINNING);
        assert_eq!(
            outline.len(),
            2 * points.len(),
            "its two sides and nothing else"
        );
        assert!(corners.iter().any(|corner| *corner), "its corners are kept");
        let [min_x, min_y, max_x, max_y] = freehand::points_bounds(&outline);
        // No further out than a pen 4 wide reaches from a corner.
        for (edge, at) in [(min_x, 0.0), (min_y, 0.0), (max_x, 60.0), (max_y, 60.0)] {
            assert!((edge - at).abs() <= 2.0 + 1e-9, "{edge} from {at}");
        }
    }

    /// Two strokes through the same points pressed differently are two paths, and must
    /// be two entries of the painter's cache.
    #[test]
    fn how_hard_it_was_pressed_is_part_of_what_the_path_is_keyed_on() {
        let points = hand();
        let (light, hard) = (vec![0.2; points.len()], vec![0.9; points.len()]);
        let key = |pressures: &[f64]| freehand_key_of(pressed(&points, pressures), 2.0, 1.0, 1.0);
        assert_ne!(key(&light), key(&hard));
        assert_ne!(key(&light), freehand_key(&points, 2.0, 1.0, 1.0));
        assert_eq!(
            key(&light),
            key(&vec![0.2; points.len()]),
            "the same is the same"
        );
        let mut one_differs = light.clone();
        one_differs[59] = 0.21;
        assert_ne!(key(&light), key(&one_differs), "to the last sample");
    }

    /// A stroke made at depth is the stroke it stands for at 100%, scaled: a pressure is
    /// a share of the width and has no unit, so it is the same path, unit for unit.
    #[test]
    fn a_stroke_made_at_depth_has_the_pressures_it_would_have_at_100() {
        let points = run();
        let pressures = ramp(points.len());
        let at_100 = freehand_path_data_of(pressed(&points, &pressures), 8.0, 1.0, 64.0);
        let deep: Vec<[f64; 2]> = points.iter().map(|p| [p[0] * 0.01, p[1] * 0.01]).collect();
        let at_depth = freehand_path_data_of(pressed(&deep, &pressures), 0.08, 0.01, 6400.0);
        assert_eq!(at_depth, at_100);
    }
}

// ---------------------------------------------------------------------------------------
// What the pointer records
// ---------------------------------------------------------------------------------------

mod the_pointer {
    use super::*;

    #[test]
    fn a_pen_records_how_hard_it_pressed_at_every_point() {
        let mut engine = pencil();
        pen(&mut engine, &samples([0.2, 0.35, 0.6, 0.9, 0.7, 0.3]));
        let drawn = &strokes(&engine)[0];
        assert_eq!(
            drawn.pressures,
            Some(vec![0.2, 0.35, 0.6, 0.9, 0.7, 0.3]),
            "one for each point, in the order it was drawn"
        );
        assert_eq!(drawn.points.as_ref().map(Vec::len), Some(6));
        assert_eq!(
            drawn.simulate_pressure, None,
            "and they are what it is drawn from"
        );
        assert_eq!(drawn.pressed(), drawn.pressures.as_deref());
        // As the oracle's field is spelt.
        let written = serde_json::to_value(drawn).expect("json");
        assert_eq!(
            written["pressures"],
            serde_json::json!([0.2, 0.35, 0.6, 0.9, 0.7, 0.3])
        );
        assert!(written.get("simulatePressure").is_none(), "{written}");
    }

    /// One for each point at every moment of the stroke, not only once it is done: the
    /// stroke is painted, and sent to whoever is watching, while it is being drawn.
    #[test]
    fn the_two_lists_are_in_step_at_every_move() {
        let mut engine = pencil();
        let drawn = samples([0.2, 0.35, 0.6, 0.9, 0.7, 0.3]);
        engine.set_pointer_pressure(drawn[0].2);
        engine.begin_pointer(drawn[0].0, drawn[0].1, false, false);
        assert_in_step(&engine, "the press");
        for (index, &(x, y, pressure)) in drawn.iter().enumerate().skip(1) {
            engine.set_pointer_pressure(pressure);
            engine.move_pointer(x, y, false, false);
            assert_in_step(&engine, "a move");
            assert_eq!(
                strokes(&engine)[0].pressures.as_ref().map(Vec::len),
                Some(index + 1)
            );
        }
        engine.end_pointer();
        assert_in_step(&engine, "the release");
    }

    /// A mouse begins no record at all: while it draws, the stroke — which is painted,
    /// and sent to whoever is watching, at every move — says nothing of pressure, as it
    /// said nothing before there was anything to say.
    #[test]
    fn a_mouse_records_nothing_while_it_draws() {
        let mut engine = pencil();
        pen_held(&mut engine, &samples([0.5; 6]));
        let drawing = &strokes(&engine)[0];
        assert_eq!(drawing.pressures, None);
        assert_eq!(drawing.simulate_pressure, None);
        engine.end_pointer();
        assert_eq!(strokes(&engine)[0].pressures, None);
    }

    /// A finger on most screens says 1 for as long as it is down: one number for the
    /// whole stroke tells nothing, and the stroke is the one a finger has always drawn.
    #[test]
    fn a_device_that_says_one_number_for_the_whole_stroke_has_told_nothing() {
        for constant in [1.0, 0.25] {
            let mut engine = pencil();
            pen_held(&mut engine, &samples([constant; 6]));
            // While it is drawn it is being recorded, and not yet read.
            let drawing = &strokes(&engine)[0];
            assert_eq!(drawing.pressures.as_ref().map(Vec::len), Some(6));
            assert_eq!(
                drawing.pressed(),
                None,
                "drawn as a mouse's until it varies"
            );
            engine.end_pointer();
            let drawn = &strokes(&engine)[0];
            assert_eq!(drawn.pressures, None, "a constant {constant}");
            assert_eq!(drawn.simulate_pressure, None);
        }
    }

    /// The moment a second number comes, the device has shown it reads pressure, and the
    /// stroke is drawn from what it recorded — the samples before it included.
    #[test]
    fn it_is_read_from_the_first_sample_that_differs() {
        let mut engine = pencil();
        pen_held(&mut engine, &samples([0.4, 0.4, 0.4, 0.4, 0.4, 0.4])[..3]);
        assert_eq!(strokes(&engine)[0].pressed(), None);
        engine.set_pointer_pressure(0.41);
        engine.move_pointer(190.0, 112.0, false, false);
        assert_eq!(
            strokes(&engine)[0].pressed(),
            Some(&[0.4, 0.4, 0.4, 0.41][..])
        );
        engine.end_pointer();
        assert_eq!(
            strokes(&engine)[0].pressures,
            Some(vec![0.4, 0.4, 0.4, 0.41])
        );
    }

    /// A half is what a mouse says and nothing at all what some platforms say of a finger,
    /// so a press of either is no reading by itself. But a pen can land on either, and one
    /// that then says something else has been reading all along: the whole stroke is what it
    /// said, its first samples too.
    #[test]
    fn a_pen_that_lands_on_a_half_or_on_nothing_is_still_a_pen() {
        for press in [0.0, 0.5] {
            let mut engine = pencil();
            pen_held(
                &mut engine,
                &samples([press, press, press, 0.9, 0.7, 0.3])[..3],
            );
            let drawing = &strokes(&engine)[0];
            assert_eq!(drawing.pressures, None, "{press} so far, and no reading");
            for (x, y, pressure) in [(190.0, 112.0, 0.9), (220.0, 116.0, 0.3)] {
                engine.set_pointer_pressure(pressure);
                engine.move_pointer(x, y, false, false);
                assert_in_step(&engine, "a move");
            }
            engine.end_pointer();
            let drawn = &strokes(&engine)[0];
            assert_eq!(
                drawn.pressures,
                Some(vec![press, press, press, 0.9, 0.3]),
                "it landed at {press}"
            );
            assert_eq!(drawn.simulate_pressure, None);
        }
    }

    /// A finger on the platforms that say 0 for one draws the stroke it always drew, and so
    /// does whatever says no number at all.
    #[test]
    fn a_device_that_says_nothing_all_the_way_is_no_pen() {
        for press in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut engine = pencil();
            pen(&mut engine, &samples([press; 6]));
            let drawn = &strokes(&engine)[0];
            assert_eq!(drawn.pressures, None, "a press of {press}");
            assert_eq!(drawn.simulate_pressure, None);
        }
    }

    /// Written to a thousandth, which is finer than a pen tells and than a width shows;
    /// and a move that reports no number is pressed as the one before it.
    #[test]
    fn a_pressure_is_written_to_a_thousandth() {
        let mut engine = pencil();
        // 0.3 as a browser hands it over: a 32-bit fraction in a 64-bit number.
        let as_it_comes = f64::from(0.3_f32);
        assert_ne!(as_it_comes, 0.3);
        pen(
            &mut engine,
            &samples([as_it_comes, 0.123_456, f64::NAN, 0.9, 1.7, 0.0]),
        );
        assert_eq!(
            strokes(&engine)[0].pressures,
            Some(vec![0.3, 0.123, 0.123, 0.9, 1.0, 0.0])
        );
    }

    /// The next stroke starts again: what one pen stroke recorded says nothing of the
    /// mouse stroke after it.
    #[test]
    fn a_mouse_after_a_pen_is_a_mouse() {
        let mut engine = pencil();
        pen(&mut engine, &samples([0.2, 0.35, 0.6, 0.9, 0.7, 0.3]));
        pen(
            &mut engine,
            &samples([0.5; 6])
                .iter()
                .map(|(x, y, p)| (*x, y + 200.0, *p))
                .collect::<Vec<_>>(),
        );
        let drawn = strokes(&engine);
        assert_eq!(drawn.len(), 2);
        assert!(drawn[0].pressures.is_some());
        assert_eq!(drawn[1].pressures, None);
    }

    /// One undo takes the stroke away, pressures and all, and redo puts back the stroke
    /// that was drawn.
    #[test]
    fn a_pen_stroke_is_one_step_of_history() {
        let mut engine = pencil();
        pen(&mut engine, &samples([0.2, 0.35, 0.6, 0.9, 0.7, 0.3]));
        let drawn = strokes(&engine)[0].clone();
        engine.undo();
        assert!(strokes(&engine).is_empty());
        engine.redo();
        assert_eq!(strokes(&engine)[0].pressures, drawn.pressures);
        assert_in_step(&engine, "redo");
    }

    /// A stroke the auto-shape tool turns into a shape is a shape: it has no points for
    /// a pressure to be for.
    #[test]
    fn a_stroke_that_becomes_a_shape_keeps_no_pressures() {
        let mut engine = engine_with_scene(vec![]);
        engine.set_tool(DrawTool::AutoShape);
        // A straight line 300 long, pressed harder as it goes: recognised as a line.
        let along: Vec<(f64, f64, f64)> = (0..=15)
            .map(|i| {
                let i = f64::from(i);
                (100.0 + 20.0 * i, 200.0, 0.2 + 0.05 * i)
            })
            .collect();
        pen(&mut engine, &along);
        let made = alive(&engine);
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].kind, DrawElementType::Line, "taken for a line");
        assert_eq!(made[0].pressures, None);
        assert_eq!(made[0].simulate_pressure, None);
        assert_in_step(&engine, "a stroke turned into a line");
    }
}

// ---------------------------------------------------------------------------------------
// What comes in from a document
// ---------------------------------------------------------------------------------------

mod a_document {
    use super::*;

    fn read(stroke: &serde_json::Value) -> DrawElement {
        let json = serde_json::json!({ "type": "osidraw", "version": 1, "elements": [stroke] });
        elements_from_json(&json.to_string())
            .expect("a document the engine reads")
            .remove(0)
    }

    fn written(points: usize) -> serde_json::Value {
        let mut element = serde_json::to_value(stroke("s", 0.0, 0.0, &run()[..points])).unwrap();
        element["pressures"] = serde_json::json!(ramp(points));
        element
    }

    #[test]
    fn a_stroke_comes_back_with_the_pressures_it_was_saved_with() {
        let pressed = pressed_stroke("s", 10.0, 20.0, &run());
        let json = scene_to_json(std::slice::from_ref(&pressed));
        let back = elements_from_json(&json).expect("a scene").remove(0);
        assert_eq!(back.pressures, pressed.pressures);
        assert_eq!(back.pressed(), pressed.pressures.as_deref());
        assert_eq!(back, pressed, "and nothing else of it has changed");
    }

    /// A pressure no pen could give is read as one it could, and one that is no number
    /// as the middle — never a reason to refuse the board
    /// (`packages/excalidraw/data/restore.ts@1118751f:209-212`).
    #[test]
    fn a_pressure_that_is_not_one_is_read_as_one() {
        let mut element = written(5);
        element["pressures"] = serde_json::json!([0.2, null, "hard", 7, -1]);
        assert_eq!(
            read(&element).pressures,
            Some(vec![0.2, 0.5, 0.5, 1.0, 0.0])
        );
    }

    /// The oracle writes an empty list for a stroke that has none
    /// (`App.tsx@1118751f:9937-9939`): read, it is none, and never written back.
    #[test]
    fn an_empty_list_is_no_pressures() {
        let mut element = written(5);
        element["pressures"] = serde_json::json!([]);
        element["simulatePressure"] = serde_json::json!(true);
        let back = read(&element);
        assert_eq!(back.pressures, None);
        assert_eq!(back.pressed(), None);
        assert!(serde_json::to_value(&back)
            .unwrap()
            .get("pressures")
            .is_none());
        // And read by itself, as a patch from someone else in the room is — a door with
        // nothing behind it to drop what cannot be read.
        let alone: DrawElement = serde_json::from_value(element).expect("an element");
        assert_eq!(alone.pressures, None);
    }

    #[test]
    fn what_is_not_a_list_is_dropped_and_the_board_still_opens() {
        for junk in [
            serde_json::json!("heavy"),
            serde_json::json!(0.5),
            serde_json::json!({ "0": 0.5 }),
            serde_json::Value::Null,
        ] {
            let mut element = written(5);
            element["pressures"] = junk.clone();
            assert_eq!(read(&element).pressures, None, "{junk}");
        }
    }

    /// What the engine holds is a stroke with a pressure for every point, or one with
    /// none: a list of another length is dropped at the door, and so is one on anything
    /// that is not a stroke.
    #[test]
    fn pressures_that_cannot_be_read_are_dropped_at_the_door() {
        let mut short = written(5);
        short["pressures"] = serde_json::json!([0.2, 0.4]);
        assert_eq!(read(&short).pressures, None, "two for five points");

        let mut line = written(5);
        line["type"] = serde_json::json!("line");
        assert_eq!(read(&line).pressures, None, "a line is not pressed");

        let mut none = written(5);
        none.as_object_mut().unwrap().remove("points");
        assert_eq!(read(&none).pressures, None, "no points to be for");
    }

    /// `simulatePressure: true` beside pressures is the oracle's way of saying they are
    /// not read (`packages/element/src/shape.ts@1118751f:1228-1234`): kept as they came,
    /// and the stroke is drawn as a mouse's.
    #[test]
    fn a_stroke_told_to_work_its_width_out_is_not_read_from_its_pressures() {
        let mut element = written(5);
        element["simulatePressure"] = serde_json::json!(true);
        let back = read(&element);
        assert_eq!(back.pressures, Some(ramp(5)), "kept");
        assert_eq!(back.pressed(), None, "not read");
        let points = back.points.clone().unwrap();
        assert_eq!(
            freehand_path_data_of(ink_of(&back), 2.0, 1.0, 1.0),
            freehand_path_data(&points, 2.0, 1.0, 1.0)
        );
        // And `false` is what absent already means.
        element["simulatePressure"] = serde_json::json!(false);
        assert_eq!(read(&element).pressed(), Some(&ramp(5)[..]));
    }

    #[test]
    fn only_a_stroke_with_one_for_each_point_is_pressed() {
        let pressed = pressed_stroke("s", 0.0, 0.0, &run());
        assert_eq!(pressed.pressed(), Some(&ramp(11)[..]));
        let mut line = pressed.clone();
        line.kind = DrawElementType::Line;
        assert_eq!(line.pressed(), None);
        let mut short = pressed.clone();
        short.pressures = Some(vec![0.5; 10]);
        assert_eq!(short.pressed(), None);
        let mut dot = pressed.clone();
        dot.points = Some(vec![[0.0, 0.0]]);
        dot.pressures = Some(vec![0.5]);
        assert_eq!(dot.pressed(), None, "one point is no line");
    }
}

// ---------------------------------------------------------------------------------------
// Everything that carries a stroke's points carries its pressures
// ---------------------------------------------------------------------------------------

mod carried {
    use super::*;
    use draw_engine::selection::linear::world_points;

    const FRAME: &str = "scene";

    fn scene_frame() -> DrawElement {
        let mut frame = create_element_default(
            DrawElementType::Frame,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 600.0,
            },
        );
        frame.id = FRAME.into();
        frame
    }

    /// The stroke every cut is made in: 21 samples 20 apart along y = 200, from x = 100
    /// to x = 500, 4 wide, pressed from 0.2 where it begins to 1 where it ends.
    fn long_stroke() -> DrawElement {
        let points: Vec<[f64; 2]> = (0..=20).map(|i| [f64::from(i) * 20.0, 0.0]).collect();
        let mut element = pressed_stroke("line", 100.0, 200.0, &points);
        element.stroke_width = 4.0;
        element.frame_id = Some(FRAME.into());
        element
    }

    fn cutter(elements: Vec<DrawElement>, mode: EraserMode) -> DrawEngine {
        let mut engine = engine_with_scene(elements);
        engine.set_tool(DrawTool::Eraser);
        assert_eq!(engine.set_eraser_mode(mode), mode);
        engine
    }

    /// The pieces of a horizontal stroke, leftmost first.
    fn pieces(engine: &DrawEngine) -> Vec<DrawElement> {
        let mut left = strokes(engine);
        left.sort_by(|a, b| a.x.total_cmp(&b.x));
        left
    }

    /// The eraser's ring is 10 to a side and the stroke 2: swept down through x = 305, a
    /// cut from 293 to 317 — part of the way from the tenth sample to the eleventh, and
    /// part of the way from the eleventh to the twelfth.
    #[test]
    fn the_erasers_pieces_are_pressed_as_the_stroke_was() {
        let whole = long_stroke();
        let pressed = whole.pressures.clone().unwrap();
        let mut engine = cutter(vec![whole], EraserMode::Cut);
        engine.begin_pointer(305.0, 100.0, false, false);
        engine.move_pointer(305.0, 300.0, false, false);
        engine.end_pointer();
        assert_in_step(&engine, "a cut");

        let left = pieces(&engine);
        assert_eq!(left.len(), 2, "cut in two");
        let (before, after) = (&left[0], &left[1]);
        // The first piece: the ten samples up to x = 280, and the end the cut made.
        let had = before
            .pressures
            .as_ref()
            .expect("the first piece is pressed");
        assert_eq!(had.len(), 11);
        assert_eq!(
            had[..10],
            pressed[..10],
            "its own samples, as they were pressed"
        );
        // 0.65 of the way from the tenth sample (0.56) to the eleventh (0.6).
        assert_close(world_points(before)[10].x, 293.0);
        assert_close(had[10], 0.586);
        // The second: the end the cut made, 0.85 of the way from 0.6 to 0.64, and the
        // ten samples from x = 320 on.
        let had = after
            .pressures
            .as_ref()
            .expect("the second piece is pressed");
        assert_eq!(had.len(), 11);
        assert_close(world_points(after)[0].x, 317.0);
        assert_close(had[0], 0.634);
        assert_eq!(had[1..], pressed[11..], "and the rest as they were");

        // One step: undone, the stroke is whole and pressed as it was.
        engine.undo();
        assert_eq!(strokes(&engine).len(), 1);
        assert_eq!(strokes(&engine)[0].pressures, Some(pressed));
    }

    /// While the button is still down the pieces are only a preview, and the document
    /// is as it was — and a second pass over what is left cuts the pieces again.
    #[test]
    fn a_stroke_cut_twice_in_one_sweep_is_three_pieces_each_in_step() {
        let mut engine = cutter(vec![long_stroke()], EraserMode::Cut);
        engine.begin_pointer(205.0, 100.0, false, false);
        engine.move_pointer(205.0, 300.0, false, false);
        engine.move_pointer(405.0, 300.0, false, false);
        engine.move_pointer(405.0, 100.0, false, false);
        engine.end_pointer();
        assert_in_step(&engine, "two cuts in one sweep");
        let left = pieces(&engine);
        assert_eq!(left.len(), 3);
        for piece in &left {
            assert!(
                piece.pressed().is_some(),
                "{} is drawn as it was pressed",
                piece.id
            );
        }
        // Each piece is pressed harder than the one before it, as the stroke was.
        let first = |piece: &DrawElement| piece.pressures.as_ref().unwrap()[0];
        assert!(first(&left[0]) < first(&left[1]) && first(&left[1]) < first(&left[2]));
    }

    /// Trim takes the stretch between two crossings; what is left is pieces all the same.
    #[test]
    fn a_trimmed_stroke_is_in_step() {
        // A post across it at x = 310, half way from its eleventh sample to its twelfth.
        let mut post = connector(310.0, 100.0, 310.0, 300.0, DrawElementType::Line);
        post.id = "post".into();
        post.roundness = None;
        let mut engine = cutter(vec![long_stroke(), post], EraserMode::Trim);
        // On the stroke, right of where the post crosses it: that side goes.
        engine.begin_pointer(420.0, 200.0, false, false);
        engine.end_pointer();
        assert_in_step(&engine, "a trim");
        let left = strokes(&engine);
        assert_eq!(left.len(), 1, "the far side is gone");
        let had = left[0].pressures.as_ref().expect("still pressed");
        assert_eq!(
            had.len(),
            12,
            "its eleven samples, and the end the trim made"
        );
        assert_eq!(had[..11], ramp(21)[..11]);
        // Half way from 0.6 to 0.64.
        assert_close(had[11], 0.62);
        assert!(world_points(&left[0]).iter().all(|at| at.x <= 310.0 + 1e-9));
    }

    /// A stroke that closes on itself and has a colour is an area, and the eraser carves
    /// it: what is left is a new run of points, part of it along the eraser's ring. Each
    /// is pressed as the stroke was nearest to it — never left with the pressures of the
    /// points it replaced.
    #[test]
    fn what_is_left_of_a_carved_loop_is_pressed_point_for_point() {
        let ring: Vec<[f64; 2]> = (0..=40)
            .map(|i| {
                let turn = f64::from(i % 40) / 40.0 * std::f64::consts::TAU;
                [100.0 + 100.0 * turn.cos(), 100.0 + 100.0 * turn.sin()]
            })
            .collect();
        let mut pond = pressed_stroke("pond", 200.0, 100.0, &ring);
        pond.background_color = "#a5d8ff".into();
        let pressed = pond.pressures.clone().unwrap();
        let mut engine = cutter(vec![pond], EraserMode::Cut);
        // Across its right-hand edge, at (400, 200).
        engine.begin_pointer(380.0, 200.0, false, false);
        engine.move_pointer(420.0, 200.0, false, false);
        engine.end_pointer();
        assert_in_step(&engine, "a carve");

        let left = strokes(&engine);
        assert_eq!(left.len(), 1, "a notch, and still one pond");
        let had = left[0].pressures.as_ref().expect("still pressed");
        assert_ne!(had.len(), pressed.len(), "a new run of points");
        assert_eq!(had.len(), left[0].points.as_ref().unwrap().len());
        let (lightest, hardest) = (0.2, 1.0);
        assert!(
            had.iter().all(|p| (lightest..=hardest).contains(p)),
            "each is a pressure the stroke had somewhere: {had:?}"
        );
        // A point of the edge that was a sample of the stroke is pressed as it was: the
        // far side of the pond, half way round, was the twenty-first sample.
        let far_side = world_points(&left[0])
            .iter()
            .position(|at| (at.x - 200.0).abs() < 1e-6 && (at.y - 200.0).abs() < 1e-6)
            .expect("the far side is untouched");
        assert_close(had[far_side], pressed[20]);
    }

    /// Eleven samples 20 apart from (100, 100), 8 wide: the arm the joint tests cut.
    fn arm() -> DrawElement {
        let points: Vec<[f64; 2]> = (0..=10).map(|i| [f64::from(i) * 20.0, 0.0]).collect();
        let mut element = pressed_stroke("arm", 100.0, 100.0, &points);
        element.stroke_width = 8.0;
        element.frame_id = Some(FRAME.into());
        element
    }

    fn far_piece(engine: &DrawEngine) -> DrawElement {
        strokes(engine)
            .into_iter()
            .find(|element| element.id != "arm")
            .expect("the far piece")
    }

    /// A joint clicked on a stroke cuts it there, and each piece keeps the samples that
    /// were past the cut so the cut does not show. A stroke that carries its width keeps
    /// with them how hard the pen pressed at each.
    #[test]
    fn a_joints_cut_keeps_the_pressures_of_the_samples_past_it() {
        let whole = arm();
        let pressed = whole.pressures.clone().unwrap();
        let mut engine = engine_with_scene(vec![scene_frame(), whole]);
        engine.select(vec!["arm".into()]);
        // Three quarters of the way from the sixth sample (x = 200) to the seventh.
        assert_eq!(engine.set_joint_at(215.0, 100.0), JointPlaced::Cut);
        assert_in_step(&engine, "a joint's cut");
        let (root, far) = (element_of(&engine, "arm"), far_piece(&engine));

        // The root: its six samples, and the end the cut made between 0.6 and 0.68.
        let had = root.pressures.as_ref().expect("the root is pressed");
        assert_eq!(had[..6], pressed[..6]);
        assert_close(had[6], 0.66);
        // The far piece: the end the cut made, and the four samples from x = 220.
        let had = far.pressures.as_ref().expect("the far piece is pressed");
        assert_close(had[0], 0.66);
        assert_eq!(had[1..], pressed[6..]);

        // Past the cut: the two samples after it for the root, the two before it for the
        // far piece — and how hard each was pressed.
        let cut = root
            .cut
            .as_ref()
            .expect("the root keeps what was past its end");
        assert_eq!(cut.after, Some(vec![[120.0, 0.0], [140.0, 0.0]]));
        assert_eq!(cut.after_pressures, Some(pressed[6..8].to_vec()));
        assert_eq!((&cut.before, &cut.before_pressures), (&None, &None));
        let cut = far
            .cut
            .as_ref()
            .expect("the far piece keeps what was before it");
        assert_eq!(cut.before, Some(vec![[-35.0, 0.0], [-15.0, 0.0]]));
        assert_eq!(cut.before_pressures, Some(pressed[4..6].to_vec()));
        assert_eq!((&cut.after, &cut.after_pressures), (&None, &None));
        // As the contract spells them.
        let written = serde_json::to_value(&far).expect("json");
        assert_eq!(
            written["cut"]["beforePressures"],
            serde_json::json!(pressed[4..6])
        );
        assert!(written["cut"].get("afterPressures").is_none(), "{written}");
    }

    /// And so the cut does not show: at the cut each piece is exactly as wide as the
    /// whole stroke was there — the width that far between the two samples the cut fell
    /// between, one of which is past the cut.
    #[test]
    fn a_cut_stroke_is_as_wide_at_the_cut_as_it_was() {
        let whole = arm();
        let pressed = whole.pressures.clone().unwrap();
        let mut engine = engine_with_scene(vec![scene_frame(), whole]);
        engine.select(vec!["arm".into()]);
        assert_eq!(engine.set_joint_at(215.0, 100.0), JointPlaced::Cut);
        let (root, far) = (element_of(&engine, "arm"), far_piece(&engine));

        // The whole stroke's side at the cut: three quarters of the way from its side at
        // the sixth sample to its side at the seventh.
        let side = |index: usize| radius_for_pressure(8.0, pressed[index], THINNING);
        let at_the_cut = side(5) + 0.75 * (side(6) - side(5));
        for (piece, cut_x) in [(&root, 115.0), (&far, 0.0)] {
            let (outline, _) = stroke_outline_of(ink_of(piece), 8.0, THINNING);
            for side in [at_the_cut, -at_the_cut] {
                assert!(
                    outline
                        .iter()
                        .any(|at| (at[0] - cut_x).abs() < 1e-9 && (at[1] - side).abs() < 1e-9),
                    "{}: no side {side} from the line at its cut",
                    piece.id
                );
            }
        }
        // And each still has the round end the pen made, at the end no cut made.
        let (outline, _) = stroke_outline_of(ink_of(&root), 8.0, THINNING);
        let [min_x, ..] = freehand::points_bounds(&outline);
        assert_close(min_x, -side(0));
    }

    /// Cut again, a piece is read as the stroke it was drawn as: the samples past its
    /// first cut in their places, pressed as they were.
    #[test]
    fn a_piece_cut_again_keeps_what_it_had_at_its_other_end() {
        let whole = arm();
        let pressed = whole.pressures.clone().unwrap();
        let mut engine = engine_with_scene(vec![scene_frame(), whole]);
        engine.select(vec!["arm".into()]);
        assert_eq!(engine.set_joint_at(215.0, 100.0), JointPlaced::Cut);
        let fore = far_piece(&engine);
        // The far piece is the selection now: cut it on its sample at x = 260.
        assert_eq!(engine.set_joint_at(260.0, 100.0), JointPlaced::Cut);
        assert_in_step(&engine, "a second cut");
        let fore = element_of(&engine, &fore.id);
        let cut = fore.cut.as_ref().expect("cut at both ends");
        assert_eq!(cut.before_pressures, Some(pressed[4..6].to_vec()), "kept");
        // A cut on a sample has that sample on both sides: the ninth, and the tenth.
        assert_eq!(cut.after_pressures, Some(pressed[8..10].to_vec()));
    }

    /// A point taken out of a stroke takes its pressure with it.
    #[test]
    fn a_point_taken_out_takes_its_pressure() {
        let whole = pressed_stroke("s", 100.0, 100.0, &run());
        let pressed = whole.pressures.clone().unwrap();
        let mut engine = engine_with_scene(vec![whole]);
        engine.delete_points("s", &[0, 3, 10]);
        assert_in_step(&engine, "three points deleted");
        let left = element_of(&engine, "s");
        let kept: Vec<f64> = [1, 2, 4, 5, 6, 7, 8, 9]
            .iter()
            .map(|i| pressed[*i])
            .collect();
        assert_eq!(left.pressures, Some(kept));
    }

    /// What moves, sizes, turns, mirrors or copies a stroke leaves each point the point
    /// it was, and so pressed as it was.
    #[test]
    fn a_stroke_resized_flipped_turned_and_copied_is_pressed_as_it_was() {
        let whole = pressed_stroke("s", 100.0, 100.0, &hand());
        let pressed = whole.pressures.clone();
        let mut engine = engine_with_scene(vec![whole]);
        engine.set_tool(DrawTool::Select);
        engine.select(vec!["s".into()]);
        let check = |engine: &DrawEngine, what: &str| {
            assert_in_step(engine, what);
            for element in strokes(engine) {
                assert_eq!(element.pressures, pressed, "{what}: {}", element.id);
            }
        };

        // Sized by number, each way.
        for (side, to) in [("width", 400.0), ("height", 30.0)] {
            let edits = serde_json::json!({ "edits": [{ "id": "s", side: to }] }).to_string();
            assert!(engine.edit_elements(&edits).is_some());
            check(&engine, side);
        }
        // By a corner, through the corner opposite: mirrored both ways.
        let corner = selection_handles(
            &element_of(&engine, "s"),
            HandleLayout::screen(8.0, 26.0, 1.0),
        )
        .into_iter()
        .find(|handle| handle.kind == HandleKind::Se)
        .expect("a corner");
        engine.begin_pointer(corner.x, corner.y, false, false);
        for step in 1..=4 {
            let share = f64::from(step) / 4.0;
            engine.move_pointer(
                corner.x - 900.0 * share,
                corner.y - 200.0 * share,
                false,
                false,
            );
        }
        engine.end_pointer();
        check(&engine, "dragged through its corner");

        engine.flip_selection(FlipAxis::Horizontal);
        check(&engine, "flipped side to side");
        engine.flip_selection(FlipAxis::Vertical);
        check(&engine, "flipped top to bottom");

        engine.duplicate_selection(20.0, 20.0);
        assert_eq!(strokes(&engine).len(), 2);
        check(&engine, "duplicated");

        let copied = engine.copy_selection().expect("something to copy");
        assert!(engine.paste_json(Some(&copied), Some((600.0, 400.0))));
        assert_eq!(strokes(&engine).len(), 3);
        check(&engine, "copied and pasted");

        // Read at another scale, as a rule written for 100% reads it.
        let scaled = element_of(&engine, "s").scaled(0.25);
        assert_eq!(scaled.pressures, pressed);
        assert_eq!(scaled.pressed().map(<[f64]>::len), Some(60));

        engine.undo();
        engine.undo();
        engine.undo();
        check(&engine, "undone");
    }

    /// The samples past a cut end are read two an end at most, and their pressures with
    /// them, sample for sample — and never without them.
    #[test]
    fn the_pressures_past_a_cut_are_kept_one_for_each_sample_kept() {
        let cut = Cut {
            before: Some(vec![[-30.0, 0.0], [-20.0, 0.0], [-10.0, 0.0]]),
            before_pressures: Some(vec![0.1, 0.2, 0.3]),
            after: Some(vec![[10.0, 0.0], [20.0, 0.0], [30.0, 0.0]]),
            after_pressures: Some(vec![0.7, 0.8, 0.9]),
        };
        // The last two before, the first two after.
        assert_eq!(cut.before_pressures(), &[0.2, 0.3]);
        assert_eq!(cut.after_pressures(), &[0.7, 0.8]);
        let stored = cut.normalized().expect("something past each end");
        assert_eq!(stored.before_pressures, Some(vec![0.2, 0.3]));
        assert_eq!(stored.after_pressures, Some(vec![0.7, 0.8]));

        // Not one for each sample: not read, and not written.
        let astray = Cut {
            before_pressures: Some(vec![0.1, 0.2]),
            after_pressures: Some(vec![0.5; 4]),
            ..cut.clone()
        };
        assert!(astray.before_pressures().is_empty() && astray.after_pressures().is_empty());
        let stored = astray.normalized().expect("the samples stand");
        assert_eq!(
            (stored.before_pressures, stored.after_pressures),
            (None, None)
        );

        // No samples past an end: no pressures past it either.
        let one_end = Cut { after: None, ..cut };
        assert_eq!(one_end.normalized().expect("one end").after_pressures, None);
    }
}

// ---------------------------------------------------------------------------------------
// Drawn in, and written out
// ---------------------------------------------------------------------------------------

mod drawn_in_and_written_out {
    use super::*;

    /// The Draw entrance draws a stroke along its length: at every moment the part drawn
    /// so far has a pressure for each of its points, and at the nib the pressure that
    /// far between the two samples it is between.
    #[test]
    fn the_part_drawn_so_far_is_pressed_point_for_point() {
        let points = hand();
        let pressures = ramp(points.len());
        for step in 0..=200 {
            let share = f64::from(step) / 200.0;
            let (so_far, pressed) = (
                partial_points(&points, share),
                partial_pressures(&points, &pressures, share),
            );
            assert_eq!(
                pressed.len(),
                so_far.len(),
                "at {share}: {} pressures for {} points",
                pressed.len(),
                so_far.len()
            );
            if so_far.len() >= 3 && share < 1.0 {
                let whole = so_far.len() - 1;
                assert_eq!(pressed[..whole], pressures[..whole], "at {share}");
                let (from, to) = (pressures[whole - 1], pressures[whole]);
                assert!(
                    (from..=to).contains(&pressed[whole]),
                    "the nib at {share}: {} is not between {from} and {to}",
                    pressed[whole]
                );
            }
        }
        assert_eq!(partial_pressures(&points, &pressures, 1.0), pressures);
        assert!(partial_pressures(&points, &pressures, 0.0).is_empty());
    }

    /// A little over half way along a run of eleven samples pressed from 0.2 to 1: the six
    /// samples drawn so far and the nib, half way from the sixth (0.6) to the seventh
    /// (0.68).
    #[test]
    fn the_nib_is_pressed_as_the_line_will_be_there() {
        let (points, pressures) = (run(), ramp(11));
        // 0.55 of the way: half way between the sixth sample and the seventh.
        let pressed = partial_pressures(&points, &pressures, 0.55);
        assert_eq!(pressed.len(), 7);
        assert_close(pressed[6], 0.64);
        assert_close(partial_points(&points, 0.55)[6][0], 55.0);
    }

    /// A stroke whose width is worked out has no pressures to trace.
    #[test]
    fn a_stroke_with_none_has_none_drawn_in() {
        assert!(partial_pressures(&run(), &[], 0.5).is_empty());
        assert!(partial_pressures(&run(), &[0.5; 3], 0.5).is_empty());
    }

    fn bounds() -> WorldBounds {
        WorldBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 110.0,
            max_y: 30.0,
        }
    }

    /// An SVG draws a stroke as a line of one width. A stroke that carries its own is
    /// not one, so its ink is written as the outline the canvas fills: filled with the
    /// stroke's colour, placed where the stroke is.
    #[test]
    fn the_svg_of_a_pressed_stroke_is_its_outline() {
        let mut pressed = pressed_stroke("s", 5.0, 10.0, &run());
        pressed.stroke_color = "#e03131".into();
        pressed.stroke_width = 8.0;
        let svg = svg_at(std::slice::from_ref(&pressed), bounds(), 0.0);
        assert!(!svg.contains("<polyline"), "no line of one width: {svg}");
        let path = svg
            .split("<path ")
            .nth(1)
            .and_then(|rest| rest.split("/>").next())
            .expect("a path");
        assert!(path.contains("fill=\"#e03131\""), "{path}");
        assert!(path.contains("stroke=\"none\""), "{path}");
        assert!(path.contains("transform=\"translate(5 10)\""), "{path}");
        // The outline the canvas fills, built for a view four times as close.
        let outline = freehand_path_data_of(ink_of(&pressed), 8.0, 1.0, 4.0).expect("ink");
        assert!(path.contains(&format!("d=\"{outline}\"")), "{path}");
    }

    /// A stroke made at depth is written as the stroke it stands for, scaled back.
    #[test]
    fn the_svg_of_a_pressed_stroke_made_at_depth_is_scaled() {
        let deep: Vec<[f64; 2]> = run().iter().map(|p| [p[0] * 4.0, p[1] * 4.0]).collect();
        let mut pressed = pressed_stroke("s", 0.0, 0.0, &deep);
        pressed.stroke_width = 32.0;
        pressed.size_scale = Some(4.0);
        let svg = svg_at(std::slice::from_ref(&pressed), bounds(), 0.0);
        assert!(
            svg.contains("transform=\"translate(0 0) scale(4)\""),
            "{svg}"
        );
        let outline = freehand_path_data_of(ink_of(&pressed), 32.0, 4.0, 1.0).expect("ink");
        assert!(svg.contains(&format!("d=\"{outline}\"")), "{svg}");
    }

    /// And a stroke with none is written exactly as it always was.
    #[test]
    fn the_svg_of_a_stroke_with_no_pressures_is_the_line_it_always_was() {
        let plain = stroke("s", 5.0, 10.0, &[[0.0, 0.0], [25.0, 30.0], [50.0, 50.0]]);
        let svg = svg_at(std::slice::from_ref(&plain), bounds(), 0.0);
        assert!(
            svg.contains(
                "<polyline points=\"5,10 30,40 55,60\" fill=\"none\" stroke=\"#1e1e1e\" \
                 stroke-width=\"2\" stroke-linejoin=\"round\" stroke-linecap=\"round\" \
                 opacity=\"1\"/>"
            ),
            "{svg}"
        );
        assert!(!svg.contains("<path"), "{svg}");
    }
}

// ---------------------------------------------------------------------------------------
// A corner read off a picture
// ---------------------------------------------------------------------------------------

mod a_traced_corner {
    use super::its_outline::pressed;
    use super::*;

    /// The curve a painter fills, as straight steps: `M`, `L`, `Q` and `Z`, which is all a
    /// stroke's path has.
    fn flattened(path: &str) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::new();
        let mut rest = path;
        while let Some(command) = rest.chars().next() {
            let end = rest[1..]
                .find(|c: char| c.is_ascii_alphabetic())
                .map_or(rest.len(), |at| at + 1);
            let numbers: Vec<f64> = rest[1..end]
                .split([' ', ','])
                .filter(|text| !text.is_empty())
                .map(|text| text.parse().expect("a number"))
                .collect();
            match command {
                'M' | 'L' => out.push([numbers[0], numbers[1]]),
                'Q' => {
                    let from = *out.last().unwrap();
                    for step in 1..=16 {
                        let t = f64::from(step) / 16.0;
                        out.push([0, 1].map(|i| {
                            (1.0 - t) * (1.0 - t) * from[i]
                                + 2.0 * t * (1.0 - t) * numbers[i]
                                + t * t * numbers[2 + i]
                        }));
                    }
                }
                _ => {}
            }
            rest = &rest[end..];
        }
        out
    }

    /// A window's outline as the tracer hands one over: long straight sides, and each corner
    /// turned over three or four samples a pixel or two apart, none of which turns enough to
    /// be a corner by itself.
    fn window() -> (Vec<[f64; 2]>, Vec<f64>) {
        let points = vec![
            [201.3, 0.0],
            [394.5, 0.0],
            [397.5, 0.06],
            [399.1, 1.06],
            [399.5, 5.0],
            [399.5, 297.0],
            [399.1, 298.94],
            [396.5, 300.0],
            [197.7, 300.0],
            [4.5, 300.0],
            [1.5, 299.94],
            [-0.1, 298.94],
            [-0.5, 295.0],
            [-0.5, 4.0],
            [0.6, 1.06],
            [3.5, 0.0],
            [201.3, 0.0],
        ];
        let pressures = vec![
            0.75, 0.82, 0.95, 1.0, 0.82, 0.87, 0.93, 0.87, 0.82, 0.82, 0.98, 1.0, 0.82, 0.88, 1.0,
            0.88, 0.73,
        ];
        (points, pressures)
    }

    #[test]
    fn it_is_not_filled_in_at_any_zoom() {
        let (points, pressures) = window();
        for zoom in [0.25, 0.5, 0.83, 1.0, 1.4, 2.0, 4.0] {
            let ink = pressed(&points, &pressures);
            let path = freehand_path_data_of(ink, 6.7, 1.0, zoom).expect("a path");
            let outline = flattened(&path);
            for corner in [[0.0, 0.0], [399.0, 0.0], [399.0, 300.0], [0.0, 300.0]] {
                let inward = [
                    if corner[0] > 0.0 { -1.0 } else { 1.0 },
                    if corner[1] > 0.0 { -1.0 } else { 1.0 },
                ];
                // From just inside the line to well inside it: paper.
                for step in 0..30 {
                    let off = 5.5 + f64::from(step);
                    let at = [corner[0] + inward[0] * off, corner[1] + inward[1] * off];
                    assert!(
                        !inked(&outline, at),
                        "ink {off} inside the corner at {corner:?}, at a zoom of {zoom}"
                    );
                }
                // And the line itself is there, into the corner.
                for off in [4.0, 8.0, 40.0] {
                    for at in [
                        [corner[0] + inward[0] * off, corner[1]],
                        [corner[0], corner[1] + inward[1] * off],
                    ] {
                        assert!(inked(&outline, at), "no ink at {at:?}, at {zoom}");
                    }
                }
            }
        }
    }
}
