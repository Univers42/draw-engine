//! Motion: what a thing that has arrived keeps doing while its scene is played.
//!
//! No oracle — Excalidraw animates nothing. `scene/motion.rs` is pure, so every rule of it
//! is a test here: a motion is a function of an element as it is stored and of the scene's
//! clock, and the painter is handed a matrix and, for a line that changes shape, its
//! points. The engine's part is the clock, who has arrived, and writing nothing.

mod common;
use common::*;
use draw_engine::render::reveal::fill_box;
use draw_engine::render::shape::element_drawable;
use draw_engine::scene::motion::*;
use draw_engine::*;
use draw_rough::ops::OpSetKind;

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

fn inside(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element
}

fn moving(mut element: DrawElement, motions: &[Motion]) -> DrawElement {
    element.motion = Some(motions.to_vec());
    element
}

fn sized(kind: MotionKind, amount: MotionAmount) -> Motion {
    Motion {
        amount: Some(amount),
        ..Motion::new(kind)
    }
}

fn paced(kind: MotionKind, speed: EnterSpeed) -> Motion {
    Motion {
        speed: Some(speed),
        ..Motion::new(kind)
    }
}

fn as_one(kind: MotionKind) -> Motion {
    Motion {
        together: Some(true),
        ..Motion::new(kind)
    }
}

/// A freehand stroke at (`x`, `y`) through `points`.
fn stroke(x: f64, y: f64, points: &[[f64; 2]]) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x,
            y,
            width: 0.0,
            height: 0.0,
        },
    );
    element.points = Some(points.to_vec());
    element
}

/// A straight stroke of `count` points, `length` long, going right from (`x`, `y`).
fn limb(x: f64, y: f64, length: f64, count: usize) -> DrawElement {
    let points: Vec<[f64; 2]> = (0..count)
        .map(|i| [length * i as f64 / (count - 1) as f64, 0.0])
        .collect();
    stroke(x, y, &points)
}

// The matrices a test expects are written out here, not taken from the module under test.

fn shifted(dx: f64, dy: f64) -> [f64; 6] {
    [1.0, 0.0, 0.0, 1.0, dx, dy]
}

fn turned_about(pivot: [f64; 2], degrees: f64) -> [f64; 6] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let [px, py] = pivot;
    [
        cos,
        sin,
        -sin,
        cos,
        px - cos * px + sin * py,
        py - sin * px - cos * py,
    ]
}

fn scaled_about(pivot: [f64; 2], sx: f64, sy: f64) -> [f64; 6] {
    [
        sx,
        0.0,
        0.0,
        sy,
        pivot[0] * (1.0 - sx),
        pivot[1] * (1.0 - sy),
    ]
}

fn assert_matrix(got: [f64; 6], want: [f64; 6], why: impl std::fmt::Display) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-9, "{why}: got {got:?}, wanted {want:?}");
    }
}

fn assert_at(got: [f64; 2], want: [f64; 2], why: impl std::fmt::Display) {
    assert!(
        (got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9,
        "{why}: got {got:?}, wanted {want:?}"
    );
}

/// The matrix `motion` gives `element`, moved by itself, at `t`.
fn matrix_of(element: &DrawElement, motion: Motion, t: f64) -> [f64; 6] {
    moved(&moving(element.clone(), &[motion]), None, t).matrix
}

/// The box every rigid test moves: its middle is (140, 230), it stands on (140, 260) and
/// hangs from (140, 200).
fn crate_box() -> DrawElement {
    box_at(100.0, 200.0, 80.0, 60.0)
}
const CENTRE: [f64; 2] = [140.0, 230.0];
const BASE: [f64; 2] = [140.0, 260.0];
const TOP: [f64; 2] = [140.0, 200.0];

#[test]
fn a_still_element_has_the_identity_and_a_moving_one_does_not() {
    let still = moved(&crate_box(), None, 777.0);
    assert!(still.is_still());
    assert_eq!(still.matrix, STILL);
    assert_eq!(still.points, None);
    assert_eq!(Moved::still(), still);

    // An empty list is still too.
    assert!(moved(&moving(crate_box(), &[]), None, 777.0).is_still());

    let bobbing = moved(
        &moving(crate_box(), &[Motion::new(MotionKind::Bob)]),
        None,
        BOB_MS / 4.0,
    );
    assert!(!bobbing.is_still(), "a quarter of the way through a bob");
}

#[test]
fn each_rigid_motion_is_where_its_table_says_at_its_quarter_periods() {
    let b = crate_box();
    let at = |kind: MotionKind, t: f64| matrix_of(&b, Motion::new(kind), t);

    // Sway: a sine about where it stands, 6° each way in 2,400 ms.
    assert_matrix(at(MotionKind::Sway, 0.0), STILL, "sway at 0");
    assert_matrix(
        at(MotionKind::Sway, 600.0),
        turned_about(BASE, 6.0),
        "sway at a quarter",
    );
    assert_matrix(at(MotionKind::Sway, 1200.0), STILL, "sway at a half");
    assert_matrix(
        at(MotionKind::Sway, 1800.0),
        turned_about(BASE, -6.0),
        "sway at three quarters",
    );

    // Bob: up the page first, 6 units, in 1,400 ms.
    assert_matrix(
        at(MotionKind::Bob, 350.0),
        shifted(0.0, -6.0),
        "bob at a quarter",
    );
    assert_matrix(at(MotionKind::Bob, 700.0), STILL, "bob at a half");
    assert_matrix(
        at(MotionKind::Bob, 1050.0),
        shifted(0.0, 6.0),
        "bob at three quarters",
    );

    // Drift: sideways and back, 40 units, in 9,000 ms.
    assert_matrix(
        at(MotionKind::Drift, 2250.0),
        shifted(40.0, 0.0),
        "drift at a quarter",
    );
    assert_matrix(at(MotionKind::Drift, 4500.0), STILL, "drift at a half");
    assert_matrix(
        at(MotionKind::Drift, 6750.0),
        shifted(-40.0, 0.0),
        "drift at three quarters",
    );

    // Spin: steadily round its middle, a turn in 8,000 ms.
    assert_matrix(at(MotionKind::Spin, 0.0), STILL, "spin at 0");
    assert_matrix(
        at(MotionKind::Spin, 2000.0),
        turned_about(CENTRE, 90.0),
        "spin at a quarter",
    );
    assert_matrix(
        at(MotionKind::Spin, 4000.0),
        turned_about(CENTRE, 180.0),
        "spin at a half",
    );
    assert_matrix(
        at(MotionKind::Spin, 6000.0),
        turned_about(CENTRE, 270.0),
        "spin at three quarters",
    );

    // Pulse: 6% larger and smaller about its middle, in 1,600 ms.
    assert_matrix(
        at(MotionKind::Pulse, 400.0),
        scaled_about(CENTRE, 1.06, 1.06),
        "pulse at a quarter",
    );
    assert_matrix(at(MotionKind::Pulse, 800.0), STILL, "pulse at a half");
    assert_matrix(
        at(MotionKind::Pulse, 1200.0),
        scaled_about(CENTRE, 0.94, 0.94),
        "pulse at three quarters",
    );

    // Swing: a box has no joint and hangs from the top of itself. 20° in 900 ms.
    assert_matrix(
        at(MotionKind::Swing, 225.0),
        turned_about(TOP, 20.0),
        "swing at a quarter",
    );
    assert_matrix(at(MotionKind::Swing, 450.0), STILL, "swing at a half");
    assert_matrix(
        at(MotionKind::Swing, 675.0),
        turned_about(TOP, -20.0),
        "swing at three quarters",
    );

    // Flap: 28° each way in 360 ms, from the top of its beat.
    assert_matrix(
        at(MotionKind::Flap, 0.0),
        turned_about(TOP, -28.0),
        "flap at the top",
    );
    assert_matrix(
        at(MotionKind::Flap, 360.0 * FLAP_DOWN_SHARE),
        turned_about(TOP, 28.0),
        "flap at the bottom",
    );

    // Dance: a hop every 640 ms. Landed, it is squashed 4% about where it stands…
    assert_matrix(
        at(MotionKind::Dance, 0.0),
        scaled_about(BASE, 1.04, 0.96),
        "dance as it lands",
    );
    // …at the top of the hop it is 12 up, leaning 8° and its own shape again…
    assert_matrix(
        at(MotionKind::Dance, 320.0),
        mul(shifted(0.0, -12.0), turned_about(BASE, 8.0)),
        "dance at the top of a hop",
    );
    assert_matrix(
        at(MotionKind::Dance, 640.0),
        scaled_about(BASE, 1.04, 0.96),
        "dance as it lands again",
    );
    // …and on the next hop it leans the other way.
    assert_matrix(
        at(MotionKind::Dance, 960.0),
        mul(shifted(0.0, -12.0), turned_about(BASE, -8.0)),
        "dance at the top of the next hop",
    );
}

#[test]
fn a_flap_is_faster_down_than_up_and_down_is_down_on_either_side() {
    const { assert!(FLAP_DOWN_SHARE < 0.5) };
    // 35% of the beat going down, as the table says: the number itself, not read back.
    assert_close(FLAP_DOWN_SHARE, 0.35);
    assert_close(flap_beat(0.0), -1.0);
    assert_close(flap_beat(0.35), 1.0);
    assert!(flap_beat(0.34) < 1.0 && flap_beat(0.36) < 1.0);
    assert_close(flap_beat(1.0), -1.0);
    // Half-way down, and half-way back up.
    assert_close(flap_beat(FLAP_DOWN_SHARE / 2.0), 0.0);
    assert_close(
        flap_beat(FLAP_DOWN_SHARE + (1.0 - FLAP_DOWN_SHARE) / 2.0),
        0.0,
    );

    // A wing reaching right of its joint, and one reaching left: at the bottom of the
    // beat the tip of each is below its joint, and at the top above it.
    let bottom = FLAP_MS * FLAP_DOWN_SHARE;
    for reach in [50.0, -50.0] {
        let wing = stroke(300.0, 300.0, &[[0.0, 0.0], [reach, 0.0]]);
        let tip = |t: f64| {
            apply(
                matrix_of(&wing, Motion::new(MotionKind::Flap), t),
                [300.0 + reach, 300.0],
            )
        };
        assert!(
            tip(bottom)[1] > 300.0 + 20.0,
            "reaching {reach}: {:?}",
            tip(bottom)
        );
        assert!(
            tip(0.0)[1] < 300.0 - 20.0,
            "reaching {reach}: {:?}",
            tip(0.0)
        );
    }
}

#[test]
fn a_dance_never_goes_below_the_ground_it_stands_on() {
    let b = crate_box();
    let mut highest = 0.0_f64;
    for step in 0..=1280 {
        let t = f64::from(step);
        let stands = apply(matrix_of(&b, Motion::new(MotionKind::Dance), t), BASE);
        assert!(
            stands[1] <= BASE[1] + 1e-9,
            "at {t} it stands at {stands:?}"
        );
        highest = highest.max(BASE[1] - stands[1]);
    }
    assert_close(highest, 12.0);
}

/// The joint of a swinging limb is where it was at every moment, and so is whatever each
/// other motion turns or grows about. And the rest of it is not.
#[test]
fn the_pivot_does_not_move() {
    // A stick: two points, so it swings as one stiff thing about its first. It leans, so
    // its first point is a corner of its box — nowhere near the middle of the top of it,
    // which is where a thing with no joint hangs from, and so where a stick whose joint
    // was not asked for would turn about.
    let stick = stroke(300.0, 120.0, &[[0.0, 0.0], [60.0, 80.0]]);
    let mut turned_stick = stick.clone();
    turned_stick.angle = 0.7;
    // An arm of many points bends: its points move, and its first is its shoulder.
    let arm = limb(300.0, 120.0, 80.0, 9);
    let at_rest = arm.points.clone().expect("points");
    let b = crate_box();

    for step in 0..=90 {
        let t = f64::from(step) * 23.0;
        for kind in [MotionKind::Swing, MotionKind::Flap] {
            for stick in [&stick, &turned_stick] {
                let joint = apply(element_matrix(stick), [0.0, 0.0]);
                let m = moved(&moving(stick.clone(), &[Motion::new(kind)]), None, t);
                assert_eq!(m.points, None, "a stick is not bent");
                assert_at(apply(m.matrix, joint), joint, format!("{kind:?} at {t}"));
            }
            let m = moved(&moving(arm.clone(), &[Motion::new(kind)]), None, t);
            assert_eq!(m.matrix, STILL, "a bent arm is moved by its points");
            let points = m.points.expect("an arm of nine points bends");
            assert_at(
                points[0],
                [0.0, 0.0],
                format!("the shoulder, {kind:?} at {t}"),
            );
            // And it is the shoulder the rest turns about: every point is as far from it
            // as it was. Turned about anywhere else, the arm would stretch from it.
            for (now, was) in points.iter().zip(&at_rest) {
                assert_close_msg(
                    now[0].hypot(now[1]),
                    was[0].hypot(was[1]),
                    format!("from the shoulder, {kind:?} at {t}"),
                );
            }
        }
        for (kind, pivot) in [
            (MotionKind::Sway, BASE),
            (MotionKind::Spin, CENTRE),
            (MotionKind::Pulse, CENTRE),
            (MotionKind::Swing, TOP),
        ] {
            let m = matrix_of(&b, Motion::new(kind), t);
            assert_at(apply(m, pivot), pivot, format!("{kind:?} at {t}"));
        }
    }

    // Not because nothing moves: a quarter of the way through a swing the far end of the
    // stick has gone 20° round its joint.
    let joint = [300.0, 120.0];
    let m = matrix_of(&stick, Motion::new(MotionKind::Swing), SWING_MS / 4.0);
    assert_matrix(m, turned_about(joint, 20.0), "the stick, a quarter through");
    let end = apply(m, [360.0, 200.0]);
    assert!(
        (end[0] - 360.0).hypot(end[1] - 200.0) > 30.0,
        "the far end is at {end:?}"
    );

    // A stick that is itself turned swings about where its first point really is.
    let joint = apply(element_matrix(&turned_stick), [0.0, 0.0]);
    assert!(
        (joint[0] - 300.0).abs() > 5.0,
        "turned, it starts at {joint:?}"
    );
    assert_matrix(
        matrix_of(
            &turned_stick,
            Motion::new(MotionKind::Swing),
            SWING_MS / 4.0,
        ),
        turned_about(joint, 20.0),
        "the turned stick, a quarter through",
    );
}

#[test]
fn a_period_later_it_is_where_it_began() {
    let arm = limb(300.0, 120.0, 80.0, 9);
    let b = crate_box();
    let t = 137.0;
    for kind in MOTION_KINDS {
        // A mouth is shut again after each syllable but never says the same bursts over,
        // and an eye is open through nearly all of its cycle: each has its own test below.
        if matches!(kind, MotionKind::Talk | MotionKind::Blink) {
            continue;
        }
        for speed in [EnterSpeed::Slow, EnterSpeed::Normal, EnterSpeed::Fast] {
            let motion = paced(kind, speed);
            for element in [&arm, &b] {
                let element = moving(element.clone(), &[motion]);
                // A wave on a box is no wave: it has its own clause below, with its own
                // numbers, because the period asked for here is the wave's.
                if kind == MotionKind::Wave && element.points.is_none() {
                    continue;
                }
                let period = period_ms(&motion);
                let now = moved(&element, None, t);
                let later = moved(&element, None, t + period);
                assert_matrix(later.matrix, now.matrix, format!("{kind:?} {speed:?}"));
                match (&now.points, &later.points) {
                    (Some(now), Some(later)) => {
                        for (a, b) in now.iter().zip(later) {
                            assert_at(*b, *a, format!("{kind:?} {speed:?}"));
                        }
                    }
                    (None, None) => {}
                    _ => panic!("{kind:?} bends at one moment and not a period later"),
                }
                // And it had gone somewhere in between — but for a boil on a box, which
                // has no line to boil.
                let boiling_box = kind == MotionKind::Boil && element.points.is_none();
                let between = moved(&element, None, t + period / 3.0);
                assert_eq!(between == now, boiling_box, "{kind:?} {speed:?}");
            }
        }
    }
    // A wave with no line to travel along is a bob in every way, its clock too: at each
    // speed it is back after a bob's 1,400 ms, and after the wave's own 1,800 it is not.
    for (speed, factor) in [
        (EnterSpeed::Slow, 1.8),
        (EnterSpeed::Normal, 1.0),
        (EnterSpeed::Fast, 0.5),
    ] {
        let wave = paced(MotionKind::Wave, speed);
        let on_a_box = moving(b.clone(), &[wave]);
        let now = moved(&on_a_box, None, t).matrix;
        assert_matrix(
            moved(&on_a_box, None, t + 1400.0 * factor).matrix,
            now,
            format!("a wave on a box, {speed:?}, a bob's period later"),
        );
        let a_waves_period_later = moved(&on_a_box, None, t + 1800.0 * factor).matrix;
        assert!(
            (a_waves_period_later[5] - now[5]).abs() > 0.1,
            "{speed:?}: after the wave's own period it is at {a_waves_period_later:?}, \
             from {now:?}"
        );
        // Which is what the module says it is made into, and that one's period is true.
        let instead = stiff(&wave).expect("a wave is something to a box");
        assert_eq!(instead, paced(MotionKind::Bob, speed));
        assert_close(period_ms(&instead), 1400.0 * factor);
        assert_close(period_ms(&wave), 1800.0 * factor);
    }
    assert_eq!(stiff(&Motion::new(MotionKind::Boil)), None);
    assert_eq!(
        stiff(&Motion::new(MotionKind::Sway)),
        Some(Motion::new(MotionKind::Sway))
    );
    assert_close(period_ms(&Motion::new(MotionKind::Sway)), 2400.0);
    assert_close(period_ms(&Motion::new(MotionKind::Bob)), 1400.0);
    assert_close(period_ms(&Motion::new(MotionKind::Drift)), 9000.0);
    assert_close(period_ms(&Motion::new(MotionKind::Spin)), 8000.0);
    assert_close(period_ms(&Motion::new(MotionKind::Pulse)), 1600.0);
    assert_close(period_ms(&Motion::new(MotionKind::Swing)), 900.0);
    assert_close(period_ms(&Motion::new(MotionKind::Flap)), 360.0);
    assert_close(period_ms(&Motion::new(MotionKind::Wave)), 1800.0);
    // Two hops: it leans one way and then the other.
    assert_close(period_ms(&Motion::new(MotionKind::Dance)), 1280.0);
    // Three sets of 150 ms.
    assert_close(period_ms(&Motion::new(MotionKind::Boil)), 450.0);
}

#[test]
fn amounts_and_speeds_scale_as_the_tables_say() {
    use MotionAmount::{Big, Normal, Small};
    let b = crate_box();
    let at = |kind: MotionKind, amount: MotionAmount, t: f64| matrix_of(&b, sized(kind, amount), t);

    for (amount, degrees) in [(Small, 3.0), (Normal, 6.0), (Big, 12.0)] {
        assert_matrix(
            at(MotionKind::Sway, amount, 600.0),
            turned_about(BASE, degrees),
            format!("sway {amount:?}"),
        );
    }
    for (amount, units) in [(Small, 3.0), (Normal, 6.0), (Big, 12.0)] {
        assert_matrix(
            at(MotionKind::Bob, amount, 350.0),
            shifted(0.0, -units),
            format!("bob {amount:?}"),
        );
    }
    for (amount, units) in [(Small, 20.0), (Normal, 40.0), (Big, 80.0)] {
        assert_matrix(
            at(MotionKind::Drift, amount, 2250.0),
            shifted(units, 0.0),
            format!("drift {amount:?}"),
        );
    }
    for (amount, share) in [(Small, 0.03), (Normal, 0.06), (Big, 0.12)] {
        assert_matrix(
            at(MotionKind::Pulse, amount, 400.0),
            scaled_about(CENTRE, 1.0 + share, 1.0 + share),
            format!("pulse {amount:?}"),
        );
    }
    for (amount, degrees) in [(Small, 10.0), (Normal, 20.0), (Big, 35.0)] {
        assert_matrix(
            at(MotionKind::Swing, amount, 225.0),
            turned_about(TOP, degrees),
            format!("swing {amount:?}"),
        );
    }
    for (amount, degrees) in [(Small, 16.0), (Normal, 28.0), (Big, 44.0)] {
        assert_matrix(
            at(MotionKind::Flap, amount, 360.0 * FLAP_DOWN_SHARE),
            turned_about(TOP, degrees),
            format!("flap {amount:?}"),
        );
    }
    for (amount, hop, tilt) in [(Small, 6.0, 4.0), (Normal, 12.0, 8.0), (Big, 22.0, 14.0)] {
        assert_matrix(
            at(MotionKind::Dance, amount, 320.0),
            mul(shifted(0.0, -hop), turned_about(BASE, tilt)),
            format!("dance {amount:?}"),
        );
        // The squash is the same whatever the amount.
        assert_matrix(
            at(MotionKind::Dance, amount, 0.0),
            scaled_about(BASE, 1.04, 0.96),
            format!("dance {amount:?}, landed"),
        );
    }
    // A turn is a turn: a spin's amount scales nothing.
    for amount in [Small, Normal, Big] {
        assert_matrix(
            at(MotionKind::Spin, amount, 2000.0),
            turned_about(CENTRE, 90.0),
            format!("spin {amount:?}"),
        );
    }

    // Slow is 1.8 times the period and fast half of it: the entrance's own factors.
    assert_close(SLOW_FACTOR, 1.8);
    assert_close(FAST_FACTOR, 0.5);
    for (kind, period) in [
        (MotionKind::Sway, 2400.0),
        (MotionKind::Bob, 1400.0),
        (MotionKind::Drift, 9000.0),
        (MotionKind::Spin, 8000.0),
        (MotionKind::Pulse, 1600.0),
        (MotionKind::Swing, 900.0),
    ] {
        let quarter = matrix_of(&b, Motion::new(kind), period / 4.0);
        assert_ne!(quarter, STILL);
        for (speed, factor) in [(EnterSpeed::Slow, 1.8), (EnterSpeed::Fast, 0.5)] {
            assert_matrix(
                matrix_of(&b, paced(kind, speed), factor * period / 4.0),
                quarter,
                format!("{kind:?} {speed:?}"),
            );
            assert_close(period_ms(&paced(kind, speed)), factor * period);
        }
    }
    // A flap is at the bottom of its beat, and a dance at the top of its hop, later or sooner.
    for (speed, factor) in [(EnterSpeed::Slow, 1.8), (EnterSpeed::Fast, 0.5)] {
        assert_matrix(
            matrix_of(
                &b,
                paced(MotionKind::Flap, speed),
                factor * 360.0 * FLAP_DOWN_SHARE,
            ),
            turned_about(TOP, 28.0),
            format!("flap {speed:?}"),
        );
        assert_matrix(
            matrix_of(&b, paced(MotionKind::Dance, speed), factor * 320.0),
            mul(shifted(0.0, -12.0), turned_about(BASE, 8.0)),
            format!("dance {speed:?}"),
        );
    }
}

/// A group of three in the scene, a wing among them, and a box that is no part of it.
fn bird() -> Vec<DrawElement> {
    let grouped = |mut element: DrawElement| {
        element.group_ids = vec!["bird".into()];
        element
    };
    vec![
        scene_frame(),
        grouped(inside(box_at(100.0, 100.0, 60.0, 40.0), "body")),
        grouped(inside(box_at(150.0, 80.0, 30.0, 30.0), "head")),
        grouped(inside(
            stroke(120.0, 110.0, &[[0.0, 0.0], [40.0, -30.0]]),
            "wing",
        )),
        inside(box_at(400.0, 100.0, 50.0, 50.0), "rock"),
    ]
}

fn with_motion(mut elements: Vec<DrawElement>, id: &str, motions: &[Motion]) -> Vec<DrawElement> {
    let element = elements
        .iter_mut()
        .find(|element| element.id == id)
        .expect("the element");
    element.motion = Some(motions.to_vec());
    elements
}

#[test]
fn a_group_that_moves_as_one_gives_every_member_the_same_matrix_and_a_non_member_none() {
    // The box round body, head and wing: x 100 to 180, y 80 to 140.
    let stands = [140.0, 140.0];

    let bobbing = with_motion(bird(), "body", &[as_one(MotionKind::Bob)]);
    let at = scene_motion(bobbing.iter(), |_| true, BOB_MS / 4.0);
    for member in ["body", "head", "wing"] {
        assert_matrix(at[member].matrix, shifted(0.0, -6.0), member);
        assert_eq!(at[member].points, None);
    }
    assert!(!at.contains_key("rock"), "the rock is no part of the bird");
    assert!(!at.contains_key(FRAME));
    assert_eq!(
        scene_movers(bobbing.iter(), |_| true)
            .iter()
            .map(|element| element.id.as_str())
            .collect::<Vec<_>>(),
        ["body", "head", "wing"]
    );

    // It turns about where the whole of it stands, not where each piece does.
    let swaying = with_motion(bird(), "head", &[as_one(MotionKind::Sway)]);
    let at = scene_motion(swaying.iter(), |_| true, SWAY_MS / 4.0);
    for member in ["body", "head", "wing"] {
        assert_matrix(at[member].matrix, turned_about(stands, 6.0), member);
    }

    // The panel writes the motion on every member it sets. It is still one bob, not three.
    let mut all = bird();
    for id in ["body", "head", "wing"] {
        all = with_motion(all, id, &[as_one(MotionKind::Bob)]);
    }
    let at = scene_motion(all.iter(), |_| true, BOB_MS / 4.0);
    for member in ["body", "head", "wing"] {
        assert_matrix(at[member].matrix, shifted(0.0, -6.0), member);
    }

    // Without `together` the same motion is the one element's, about its own box.
    let alone = with_motion(bird(), "head", &[Motion::new(MotionKind::Sway)]);
    let at = scene_motion(alone.iter(), |_| true, SWAY_MS / 4.0);
    assert_eq!(at.keys().collect::<Vec<_>>(), ["head"]);
    assert_matrix(
        at["head"].matrix,
        turned_about([165.0, 110.0], 6.0),
        "the head",
    );

    // A thing in no group is a group of one: `together` is then its own motion.
    let lone = with_motion(bird(), "rock", &[as_one(MotionKind::Sway)]);
    let at = scene_motion(lone.iter(), |_| true, SWAY_MS / 4.0);
    assert_eq!(at.keys().collect::<Vec<_>>(), ["rock"]);
    assert_matrix(
        at["rock"].matrix,
        turned_about([425.0, 150.0], 6.0),
        "the rock",
    );
}

/// An element's own motions first, then its group's: a wing flaps on a body that bobs.
#[test]
fn own_motions_come_first_and_the_groups_after() {
    let scene = with_motion(
        with_motion(bird(), "body", &[as_one(MotionKind::Bob)]),
        "wing",
        &[Motion::new(MotionKind::Flap)],
    );
    let t = 100.0;
    let at = scene_motion(scene.iter(), |_| true, t);
    let bob = at["body"].matrix;
    assert_ne!(bob, STILL);
    let wing = scene
        .iter()
        .find(|element| element.id == "wing")
        .expect("wing");
    let flap = matrix_of(wing, Motion::new(MotionKind::Flap), t);
    assert_ne!(flap, STILL);
    assert_matrix(at["wing"].matrix, mul(bob, flap), "the wing");
    assert_matrix(at["head"].matrix, bob, "the head only bobs");

    // In the order they are listed: turned, then moved, is not moved, then turned.
    let b = crate_box();
    let sway = Motion::new(MotionKind::Sway);
    let drift = Motion::new(MotionKind::Drift);
    let (s, d) = (matrix_of(&b, sway, 500.0), matrix_of(&b, drift, 500.0));
    assert_matrix(
        moved(&moving(b.clone(), &[sway, drift]), None, 500.0).matrix,
        mul(d, s),
        "sway then drift",
    );
    // Each about where the element is at rest: a drift does not carry the point a sway
    // turns about with it.
    assert_matrix(
        moved(&moving(b.clone(), &[drift, sway]), None, 500.0).matrix,
        mul(s, d),
        "drift then sway",
    );
    assert!(
        mul(d, s)
            .iter()
            .zip(mul(s, d))
            .any(|(a, b)| (a - b).abs() > 1e-3),
        "and the order is not nothing"
    );

    // Never more than three.
    let four = [
        Motion::new(MotionKind::Bob),
        Motion::new(MotionKind::Bob),
        Motion::new(MotionKind::Bob),
        Motion::new(MotionKind::Bob),
    ];
    assert_eq!(MAX_MOTIONS, 3);
    assert_matrix(
        moved(&moving(b, &four), None, BOB_MS / 4.0).matrix,
        shifted(0.0, -18.0),
        "four bobs listed, three made",
    );
}

/// A label goes where its shape goes.
#[test]
fn a_label_rides_the_shape_it_is_written_on() {
    let mut sign = moving(
        inside(box_at(100.0, 100.0, 200.0, 100.0), "sign"),
        &[Motion::new(MotionKind::Sway)],
    );
    let mut words = inside(text_at(120.0, 130.0, 100.0, 25.0), "words");
    words.text = Some("Cairo".into());
    sign.bound_text_id = Some("words".into());
    words.container_id = Some("sign".into());
    let scene = [scene_frame(), sign, words];
    let at = scene_motion(scene.iter(), |_| true, SWAY_MS / 4.0);
    assert_matrix(
        at["sign"].matrix,
        turned_about([200.0, 200.0], 6.0),
        "the sign",
    );
    assert_matrix(at["words"].matrix, at["sign"].matrix, "its words");
}

#[test]
fn a_wave_displaces_by_at_most_its_amplitude_and_its_crest_travels() {
    let wave = Motion::new(MotionKind::Wave);
    let water = moving(limb(100.0, 300.0, 360.0, 37), &[wave]);
    let rest = water.points.clone().expect("points");
    let mut furthest = 0.0_f64;
    for step in 0..=180 {
        let t = f64::from(step) * 10.0;
        let m = moved(&water, None, t);
        assert_eq!(m.matrix, STILL, "a wave moves the points, not the element");
        let points = m.points.expect("a line waves");
        assert_eq!(points.len(), rest.len());
        for (now, was) in points.iter().zip(&rest) {
            assert_close(now[0], was[0]);
            assert!(
                (now[1] - was[1]).abs() <= 3.0 + 1e-9,
                "at {t} a point is {} from its place",
                now[1] - was[1]
            );
            furthest = furthest.max((now[1] - was[1]).abs());
            assert_close(now[1] - was[1], wave_offset(&wave, was[0], 1.0, t));
        }
    }
    assert!(furthest > 2.99, "it reaches {furthest} of its 3");

    // From one crest to the next is 90 units, and a crest is back in 1,800 ms: the
    // numbers themselves, not read back from the module.
    assert_close(WAVE_LENGTH, 90.0);
    assert_close(WAVE_MS, 1800.0);
    assert_close(wave_offset(&wave, 22.5, 1.0, 0.0), 3.0);
    assert_close(wave_offset(&wave, 67.5, 1.0, 0.0), -3.0);
    assert_close(wave_offset(&wave, 0.0, 1.0, 1350.0), 3.0);

    // The crest travels along the line: what is at `x` now is a quarter of a wavelength
    // on, a quarter of a period later. That is what makes it water and not a bob.
    for (x, t) in [(0.0, 0.0), (17.0, 250.0), (200.0, 1234.0)] {
        assert_close(
            wave_offset(&wave, x, 1.0, t),
            wave_offset(&wave, x + WAVE_LENGTH / 4.0, 1.0, t + WAVE_MS / 4.0),
        );
    }
    // …and not the same everywhere at once, as a bob would be.
    let m = moved(&water, None, 0.0).points.expect("points");
    let offsets: Vec<f64> = m
        .iter()
        .zip(&rest)
        .map(|(now, was)| now[1] - was[1])
        .collect();
    assert!(offsets.iter().any(|dy| *dy > 2.0) && offsets.iter().any(|dy| *dy < -2.0));

    for (amount, units) in [
        (MotionAmount::Small, 1.5),
        (MotionAmount::Normal, 3.0),
        (MotionAmount::Big, 6.0),
    ] {
        // A crest: a quarter of a wavelength along, at the start.
        assert_close(
            wave_offset(
                &sized(MotionKind::Wave, amount),
                WAVE_LENGTH / 4.0,
                1.0,
                0.0,
            ),
            units,
        );
    }
}

#[test]
fn on_a_thing_with_no_line_a_wave_is_a_bob_and_a_boil_is_nothing() {
    let b = crate_box();
    for step in 0..20 {
        let t = f64::from(step) * 77.0;
        let wave = moved(
            &moving(b.clone(), &[Motion::new(MotionKind::Wave)]),
            None,
            t,
        );
        assert_eq!(wave.points, None);
        assert_matrix(
            wave.matrix,
            matrix_of(&b, Motion::new(MotionKind::Bob), t),
            format!("a wave on a box at {t}"),
        );
        assert!(moved(
            &moving(b.clone(), &[Motion::new(MotionKind::Boil)]),
            None,
            t
        )
        .is_still());
    }
    assert_ne!(
        matrix_of(&b, Motion::new(MotionKind::Wave), BOB_MS / 4.0),
        STILL
    );
    // A box that only boils is not among what moves.
    let scene = [
        scene_frame(),
        moving(inside(crate_box(), "box"), &[Motion::new(MotionKind::Boil)]),
    ];
    assert!(scene_movers(scene.iter(), |_| true).is_empty());
}

#[test]
fn a_boil_is_three_seeded_sets_of_small_strays() {
    let line = |seed: u32| {
        let mut element = moving(
            limb(100.0, 300.0, 200.0, 21),
            &[Motion::new(MotionKind::Boil)],
        );
        element.seed = seed;
        element
    };
    let at = |element: &DrawElement, t: f64| moved(element, None, t).points.expect("a line boils");
    let a = line(7);
    let rest = a.points.clone().expect("points");

    // A set is held for 150 ms, and there are three.
    assert_eq!(at(&a, 0.0), at(&a, 149.0));
    assert_ne!(at(&a, 0.0), at(&a, 150.0));
    assert_ne!(at(&a, 150.0), at(&a, 300.0));
    assert_ne!(at(&a, 0.0), at(&a, 300.0));
    assert_eq!(at(&a, 0.0), at(&a, 450.0));
    assert_eq!(at(&a, 150.0), at(&a, 600.0));

    // The same line boils the same way every time, and another line its own way.
    assert_eq!(at(&a, 0.0), at(&line(7), 0.0));
    assert_ne!(at(&a, 0.0), at(&line(8), 0.0));

    for (amount, units) in [
        (MotionAmount::Small, 0.5),
        (MotionAmount::Normal, 1.0),
        (MotionAmount::Big, 2.0),
    ] {
        let mut boiling = a.clone();
        boiling.motion = Some(vec![sized(MotionKind::Boil, amount)]);
        let mut furthest = 0.0_f64;
        for set in 0..3 {
            for (now, was) in at(&boiling, f64::from(set) * 150.0).iter().zip(&rest) {
                furthest = furthest.max((now[0] - was[0]).hypot(now[1] - was[1]));
            }
        }
        assert!(furthest <= units + 1e-9, "{amount:?} strays {furthest}");
        assert!(furthest > units / 2.0, "{amount:?} strays only {furthest}");
    }
    assert_eq!(moved(&a, None, 0.0).matrix, STILL);
}

/// Two strokes in the scene, in one group, each told the same thing.
fn pair_of_lines(motions: &[Motion]) -> Vec<DrawElement> {
    let grouped = |mut element: DrawElement| {
        element.group_ids = vec!["pair".into()];
        element
    };
    vec![
        scene_frame(),
        grouped(moving(inside(limb(100.0, 100.0, 200.0, 21), "a"), motions)),
        grouped(moving(inside(limb(100.0, 200.0, 200.0, 21), "b"), motions)),
    ]
}

/// A group that moves as one is one stiff body: it has no line of its own to travel along
/// or to boil. So as one, a wave is a bob — on strokes too — and a boil is nothing; and
/// what does nothing is not among what moves.
#[test]
fn as_one_a_wave_is_a_bob_and_a_boil_is_nothing_even_on_strokes() {
    let boiling = pair_of_lines(&[as_one(MotionKind::Boil)]);
    assert_eq!(group_motion(&[&boiling[1], &boiling[2]]), None);
    assert!(scene_movers(boiling.iter(), |_| true).is_empty());
    assert!(scene_motion(boiling.iter(), |_| true, 333.0).is_empty());

    // Each by itself, the same two strokes boil.
    let each = pair_of_lines(&[Motion::new(MotionKind::Boil)]);
    let at = scene_motion(each.iter(), |_| true, 333.0);
    assert!(at["a"].points.is_some() && at["b"].points.is_some());

    // As one they wave as a box does: a bob's 6 units and a bob's 1,400 ms, and no point
    // of either is moved.
    let waving = pair_of_lines(&[as_one(MotionKind::Wave)]);
    let at = scene_motion(waving.iter(), |_| true, 350.0);
    for member in ["a", "b"] {
        assert_matrix(at[member].matrix, shifted(0.0, -6.0), member);
        assert_eq!(at[member].points, None);
    }

    // A boil among a group's motions is left out, and the rest of them stand.
    let both = pair_of_lines(&[as_one(MotionKind::Boil), as_one(MotionKind::Bob)]);
    let group = group_motion(&[&both[1], &both[2]]).expect("it bobs");
    assert_eq!(group.motions, [as_one(MotionKind::Bob)]);
    let at = scene_motion(both.iter(), |_| true, 350.0);
    assert_matrix(at["a"].matrix, shifted(0.0, -6.0), "a");

    // Played: the picture never changes, so it is painted once, nothing is listed as
    // moving, and nothing is cut off at the frame for it.
    let mut engine = engine_with_scene(boiling);
    let arrived = 60_000.0;
    engine.set_playback(FRAME, arrived);
    assert!(engine.take_dirty(), "the scene itself is a picture");
    let mut repainted = 0;
    for moment in 1..=100 {
        engine.set_playback(FRAME, arrived + f64::from(moment) * 16.0);
        repainted += usize::from(engine.take_dirty());
        assert!(!engine.moving_now(), "nothing moves at moment {moment}");
    }
    assert_eq!(
        repainted, 0,
        "a hundred moments of one picture, painted again"
    );
    assert!(engine.motions_now().is_empty());
    assert!(engine.paint_view().frame_clips.is_empty());
}

/// A moment that is the same picture as the one before is not painted again: a boil holds
/// each of its sets for 150 ms, and the moments inside one are all that set.
#[test]
fn a_boiling_line_is_a_new_picture_when_its_set_changes_and_not_before() {
    let scene = vec![
        scene_frame(),
        moving(
            inside(limb(100.0, 100.0, 200.0, 21), "line"),
            &[Motion::new(MotionKind::Boil)],
        ),
    ];
    let mut engine = engine_with_scene(scene);
    // Long after it arrived, and at the start of a set: 400 sets of 150 ms have gone by.
    let set = 60_000.0;
    engine.set_playback(FRAME, set);
    assert!(engine.take_dirty());
    let first = engine.paint_view().reveal_revision;
    let shown = engine.motions_now();
    assert!(shown["line"].points.is_some(), "it boils");
    for later in [16.0, 33.0, 100.0, 149.0] {
        engine.set_playback(FRAME, set + later);
        assert!(
            !engine.take_dirty(),
            "{later} ms into the same set is the same picture"
        );
        assert!(engine.moving_now(), "it is boiling all the same");
        assert_eq!(engine.motions_now(), shown);
        assert_eq!(engine.paint_view().reveal_revision, first);
    }
    engine.set_playback(FRAME, set + 150.0);
    assert!(engine.take_dirty(), "the next set is the next picture");
    assert_ne!(engine.motions_now(), shown);
    assert_ne!(engine.paint_view().reveal_revision, first);

    // A hundred moments 16 ms apart are 1,600 ms: eleven sets, and so eleven pictures.
    let mut repainted = 0;
    for moment in 1..=100 {
        engine.set_playback(FRAME, set + 150.0 + f64::from(moment) * 16.0);
        repainted += usize::from(engine.take_dirty());
    }
    assert_eq!(repainted, 10, "one picture a set, after the one on screen");
}

/// The angle `now` has turned about `joint` from where `was` is.
fn turned(joint: [f64; 2], was: [f64; 2], now: [f64; 2]) -> f64 {
    let before = (was[1] - joint[1]).atan2(was[0] - joint[0]);
    let after = (now[1] - joint[1]).atan2(now[0] - joint[0]);
    after - before
}

/// The distortion during the movement: an arm is not a stiff stick. Its tip turns further
/// than its middle, and gets there later.
#[test]
fn a_bent_swing_turns_the_tip_further_and_later_than_the_middle() {
    let arm = moving(
        limb(300.0, 120.0, 100.0, 11),
        &[Motion::new(MotionKind::Swing)],
    );
    let rest = arm.points.clone().expect("points");
    let (middle, tip) = (5, 10);
    let mut most = [0.0_f64; 2];
    let mut when = [0.0_f64; 2];
    for step in 0..900 {
        let t = f64::from(step);
        let m = moved(&arm, None, t);
        assert_eq!(m.matrix, STILL);
        let points = m.points.expect("an arm bends");
        for (slot, index) in [middle, tip].into_iter().enumerate() {
            let angle = turned(rest[0], rest[index], points[index]);
            if angle > most[slot] {
                most[slot] = angle;
                when[slot] = t;
            }
            // What the rule says: θ(s) = A·sin(ωt − 0.9·s)·s^0.6.
            let s = index as f64 / 10.0;
            let rule = 20.0_f64.to_radians()
                * (std::f64::consts::TAU * t / 900.0 - 0.9 * s).sin()
                * s.powf(0.6);
            assert_close(angle, rule);
            assert_close(bend_angle(&Motion::new(MotionKind::Swing), s, t), rule);
            // It turns; it does not stretch.
            assert_close(
                (points[index][0] - points[0][0]).hypot(points[index][1] - points[0][1]),
                (rest[index][0] - rest[0][0]).hypot(rest[index][1] - rest[0][1]),
            );
        }
    }
    assert!(
        most[1] > most[0] * 1.4,
        "the tip turns {} and the middle {}",
        most[1].to_degrees(),
        most[0].to_degrees()
    );
    assert!((most[1].to_degrees() - 20.0).abs() < 0.01);
    assert!(
        when[1] > when[0] + 50.0,
        "the tip is furthest at {} ms and the middle at {} ms",
        when[1],
        when[0]
    );

    // Two points are a stick, and a stick swings as one.
    let stick = moving(
        stroke(300.0, 120.0, &[[0.0, 0.0], [100.0, 0.0]]),
        &[Motion::new(MotionKind::Swing)],
    );
    let m = moved(&stick, None, 225.0);
    assert_eq!(m.points, None);
    assert_matrix(m.matrix, turned_about([300.0, 120.0], 20.0), "the stick");

    // A wing bends too, to its own beat.
    let wing = moving(
        limb(300.0, 120.0, 100.0, 11),
        &[Motion::new(MotionKind::Flap)],
    );
    // Its tip is at the bottom of the beat later than its joint is, by the bend's lag.
    let tip_down = FLAP_MS * (FLAP_DOWN_SHARE + BEND_LAG / std::f64::consts::TAU);
    let bottom = moved(&wing, None, tip_down).points.expect("a wing bends");
    assert_close(
        turned(bottom[0], [100.0, 0.0], bottom[tip]).to_degrees(),
        28.0,
    );
    assert!(
        bottom[tip][1] > 20.0,
        "the tip is down at {:?}",
        bottom[tip]
    );
}

/// A closed loop of `count` points round (60, 60), in its own coordinates.
fn leaf(count: usize) -> DrawElement {
    let mut ring: Vec<[f64; 2]> = (0..count)
        .map(|i| {
            let angle = i as f64 / count as f64 * std::f64::consts::TAU;
            let reach = 60.0 * (0.8 + 0.15 * (3.0 * angle).sin() + 0.05 * (5.0 * angle).cos());
            [60.0 + reach * angle.cos(), 60.0 + reach * angle.sin()]
        })
        .collect();
    ring.push(ring[0]);
    let mut element = filled(stroke(100.0, 100.0, &ring));
    element.width = 120.0;
    element.height = 120.0;
    element.roughness = 0.0;
    element
}

fn box_of(points: &[[f64; 2]]) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    (x0, y0, x1, y1)
}

/// A freehand loop with a colour is a shape: its colour is laid inside its line. When the
/// line changes shape the colour has to change with it — both are made from one element,
/// the one with the displaced points.
#[test]
fn a_filled_loops_fill_is_made_from_the_same_displaced_points_as_its_ink() {
    let fill_of = |element: &DrawElement| {
        let fill = element_drawable(element).expect("a coloured loop is filled");
        assert!(fill.sets.iter().any(|set| set.kind == OpSetKind::FillPath));
        let (x, y, width, height) = fill_box(&fill.sets).expect("a solid fill");
        (x, y, x + width, y + height)
    };
    let near = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), by: f64| {
        (a.0 - b.0).abs() < by
            && (a.1 - b.1).abs() < by
            && (a.2 - b.2).abs() < by
            && (a.3 - b.3).abs() < by
    };
    let resting = leaf(40);
    let rest = resting.points.clone().expect("points");
    assert!(near(fill_of(&resting), box_of(&rest), 2.0));

    for (kind, t) in [
        (MotionKind::Wave, 300.0),
        (MotionKind::Swing, 225.0),
        (MotionKind::Flap, 126.0),
        (MotionKind::Boil, 150.0),
    ] {
        let element = moving(resting.clone(), &[sized(kind, MotionAmount::Big)]);
        let m = moved(&element, None, t);
        let points = m.points.clone().expect("a loop is a line, and it deforms");
        assert_ne!(points, rest, "{kind:?} moved nothing");
        // Still closed, exactly as it was: a loop pulled open would lose its colour.
        assert_at(
            points[points.len() - 1],
            points[0],
            format!("{kind:?} opened the loop"),
        );

        // One element to draw: the ink is its points, and the fill is made from them.
        let drawn = m.deformed(&element).expect("the element as it is drawn");
        assert_eq!(drawn.points.as_deref(), Some(points.as_slice()));
        assert_eq!((drawn.x, drawn.y), (element.x, element.y));
        assert!(
            near(fill_of(&drawn), box_of(&points), 2.0),
            "{kind:?}: the fill spans {:?} and the ink {:?}",
            fill_of(&drawn),
            box_of(&points)
        );
        // Placed by the element at rest, whatever its points have done.
        assert_matrix(
            m.transform(&element),
            mul(m.matrix, element_matrix(&element)),
            format!("{kind:?}"),
        );
    }

    // And not where it was: a big swing takes the colour with the line.
    let swung = moving(
        resting.clone(),
        &[sized(MotionKind::Swing, MotionAmount::Big)],
    );
    let m = moved(&swung, None, 225.0);
    let drawn = m.deformed(&swung).expect("deformed");
    assert!(
        !near(fill_of(&drawn), fill_of(&resting), 5.0),
        "the fill stayed at {:?}",
        fill_of(&drawn)
    );
    // A still thing has nothing to draw differently.
    assert!(Moved::still().deformed(&resting).is_none());
}

/// Depth (`docs/reference/dynamic-size.md`): a thing made zoomed in or out carries a
/// scale, and every length written in drawing units is multiplied by it. An angle and a
/// percentage are not lengths.
#[test]
fn depth_scales_every_length() {
    for s in [0.01, 100.0] {
        let deep = |mut element: DrawElement| {
            element.size_scale = Some(s);
            element
        };
        let b = deep(box_at(100.0 * s, 200.0 * s, 80.0 * s, 60.0 * s));
        let base = [140.0 * s, 260.0 * s];
        let close = |got: [f64; 6], want: [f64; 6], why: &str| {
            for (g, w) in got.iter().zip(want) {
                assert!(
                    (g - w).abs() < 1e-9 * s.max(1.0),
                    "{why} at {s}: {got:?}, wanted {want:?}"
                );
            }
        };
        close(
            matrix_of(&b, Motion::new(MotionKind::Bob), 350.0),
            shifted(0.0, -6.0 * s),
            "bob",
        );
        close(
            matrix_of(&b, Motion::new(MotionKind::Drift), 2250.0),
            shifted(40.0 * s, 0.0),
            "drift",
        );
        close(
            matrix_of(&b, Motion::new(MotionKind::Dance), 320.0),
            mul(shifted(0.0, -12.0 * s), turned_about(base, 8.0)),
            "dance",
        );
        // A wave on a box is a bob, and its bob is at depth too.
        close(
            matrix_of(&b, Motion::new(MotionKind::Wave), 350.0),
            shifted(0.0, -6.0 * s),
            "wave as a bob",
        );
        // Not lengths: the same angle, the same share.
        close(
            matrix_of(&b, Motion::new(MotionKind::Sway), 600.0),
            turned_about(base, 6.0),
            "sway",
        );
        close(
            matrix_of(&b, Motion::new(MotionKind::Pulse), 400.0),
            scaled_about([140.0 * s, 230.0 * s], 1.06, 1.06),
            "pulse",
        );

        // A line at depth is the line at 100%, scaled: how far its points go, and how
        // long its wave is.
        let unit_line = limb(100.0, 300.0, 360.0, 37);
        let mut deep_line = deep(limb(100.0 * s, 300.0 * s, 360.0 * s, 37));
        deep_line.seed = unit_line.seed;
        for kind in [
            MotionKind::Wave,
            MotionKind::Boil,
            MotionKind::Swing,
            MotionKind::Flap,
        ] {
            let t = 333.0;
            let at_unit = moved(&moving(unit_line.clone(), &[Motion::new(kind)]), None, t)
                .points
                .expect("deforms");
            let at_depth = moved(&moving(deep_line.clone(), &[Motion::new(kind)]), None, t)
                .points
                .expect("deforms");
            assert_ne!(at_unit, unit_line.points.clone().expect("points"));
            for (unit, deep) in at_unit.iter().zip(&at_depth) {
                assert!(
                    (deep[0] - unit[0] * s).abs() < 1e-9 * s.max(1.0)
                        && (deep[1] - unit[1] * s).abs() < 1e-9 * s.max(1.0),
                    "{kind:?} at {s}: {deep:?}, wanted {unit:?} times {s}"
                );
            }
        }
        assert_close(
            wave_offset(
                &Motion::new(MotionKind::Wave),
                WAVE_LENGTH / 4.0 * s,
                s,
                0.0,
            ) / s,
            3.0,
        );

        // A group that moves as one takes its unit from the member that says so.
        let mut scene = bird();
        for element in &mut scene {
            element.size_scale = Some(s);
        }
        let scene = with_motion(scene, "body", &[as_one(MotionKind::Bob)]);
        let at = scene_motion(scene.iter(), |_| true, 350.0);
        close(at["wing"].matrix, shifted(0.0, -6.0 * s), "the bird");
    }
}

/// A group of two depths is one body, and how far it goes cannot hang on which of its
/// members is in front: it is the unit of the largest of them, whose box the body's is.
#[test]
fn a_group_of_two_depths_moves_by_its_largest_unit_whichever_member_comes_first() {
    let grouped = |mut element: DrawElement| {
        element.group_ids = vec!["pair".into()];
        element.motion = Some(vec![as_one(MotionKind::Bob)]);
        element
    };
    let mut small = grouped(inside(box_at(110.0, 110.0, 0.8, 0.6), "small"));
    small.size_scale = Some(0.01);
    let big = grouped(inside(box_at(100.0, 100.0, 80.0, 60.0), "big"));
    for members in [[small.clone(), big.clone()], [big, small]] {
        let order = format!("{} first", members[0].id);
        let [first, second] = members;
        let scene = [scene_frame(), first, second];
        let at = scene_motion(scene.iter(), |_| true, 350.0);
        for member in ["small", "big"] {
            assert_matrix(
                at[member].matrix,
                shifted(0.0, -6.0),
                format!("{member}, {order}"),
            );
        }
    }
}

/// A coloured loop in its own coordinates whose ends are `gap` apart: up the page when
/// `upright`, across it otherwise.
fn nearly_closed(gap: f64, upright: bool, scale: Option<f64>) -> DrawElement {
    let s = scale.unwrap_or(1.0);
    let end = if upright { [0.0, gap] } else { [gap, 0.0] };
    let mut element = stroke(
        0.0,
        0.0,
        &[
            [0.0, 0.0],
            [-20.0 * s, 30.0 * s],
            [20.0 * s, 60.0 * s],
            [60.0 * s, 30.0 * s],
            end,
        ],
    );
    element.size_scale = scale;
    element
}

/// How far the last point of `element` is from its first, as `motion` leaves them at `t`.
fn ends_apart(element: &DrawElement, motion: Motion, t: f64) -> [f64; 2] {
    let points = moved(&moving(element.clone(), &[motion]), None, t)
        .points
        .expect("a stroke deforms");
    let last = points[points.len() - 1];
    [last[0] - points[0][0], last[1] - points[0][1]]
}

/// Whether a line closes on itself is asked **at its own scale**: the distance that counts
/// as "its ends meet" is 8 units for a line at 100%, 0.08 for one made at 1% and 800 for
/// one made at 10,000%. A closed line keeps its ends exactly as far apart as they are.
///
/// Not the question the fill asks, which is 8 units at every depth (`render/opts.rs` ›
/// `is_path_a_loop`): see the next test for what holds the two together.
#[test]
fn a_line_closes_at_its_own_scale_and_a_closed_one_stays_closed() {
    let boil = sized(MotionKind::Boil, MotionAmount::Big);
    // (depth, how far apart its ends are, whether that is closed at its scale)
    for (scale, gap, closed) in [
        (None, 7.0, true),
        (None, 9.0, false),
        (Some(0.01), 0.05, true),
        // Half a unit is fifty of its own: wide open.
        (Some(0.01), 0.5, false),
        // A hundred units is one of its own: closed.
        (Some(100.0), 100.0, true),
        (Some(100.0), 900.0, false),
    ] {
        let line = nearly_closed(gap, false, scale);
        let mut held = true;
        for set in 0..3 {
            let apart = ends_apart(&line, boil, f64::from(set) * 150.0);
            held &= (apart[0] - gap).abs() < 1e-9 && apart[1].abs() < 1e-9;
        }
        assert_eq!(
            held, closed,
            "at {scale:?} with its ends {gap} apart: kept exactly so through a boil"
        );
    }
}

/// A line's colour is laid inside it when the fill reads it as a loop, and the fill asks
/// that of the points it is handed — at a moment of the show, the displaced ones. So a
/// motion must never change the answer: a colour that came and went with a boil would
/// flash. A coloured line is read after it has moved exactly as it is read at rest.
#[test]
fn a_motion_never_changes_whether_a_line_takes_its_colour() {
    use draw_engine::render::opts::is_path_a_loop;
    for (scale, gap) in [
        // Just open, and just closed, at 100%.
        (None, 9.0),
        (None, 8.5),
        (None, 12.0),
        (None, 7.5),
        // At depth the fill's distance and the line's own differ: either side of both.
        (Some(0.5), 7.0),
        (Some(0.5), 3.0),
        (Some(0.01), 0.5),
        (Some(2.0), 9.0),
        (Some(2.0), 15.0),
        (Some(100.0), 100.0),
    ] {
        for upright in [false, true] {
            let line = filled(nearly_closed(gap, upright, scale));
            let at_rest = is_path_a_loop(&line);
            for kind in [
                MotionKind::Wave,
                MotionKind::Boil,
                MotionKind::Swing,
                MotionKind::Flap,
            ] {
                let motion = sized(kind, MotionAmount::Big);
                let moving_line = moving(line.clone(), &[motion]);
                let mut other_way = 0;
                for step in 0..2000 {
                    let now = moved(&moving_line, None, f64::from(step) * 7.0);
                    let drawn = now.deformed(&moving_line).expect("a stroke deforms");
                    other_way += usize::from(is_path_a_loop(&drawn) != at_rest);
                }
                assert_eq!(
                    other_way, 0,
                    "{kind:?} at {scale:?}, ends {gap} apart (upright: {upright}): at rest \
                     the fill reads a loop: {at_rest}, and at {other_way} of 2,000 moments \
                     it reads the other"
                );
            }
        }
    }

    // What the fill colours keeps its ends exactly as far apart as they are, even where
    // the line's own scale would call it open: at 1%, half a unit.
    let deep = filled(nearly_closed(0.5, false, Some(0.01)));
    assert!(is_path_a_loop(&deep));
    for kind in [MotionKind::Wave, MotionKind::Boil] {
        for step in 0..50 {
            let apart = ends_apart(
                &deep,
                sized(kind, MotionAmount::Big),
                f64::from(step) * 37.0,
            );
            assert_at(apart, [0.5, 0.0], format!("{kind:?}"));
        }
    }
}

// The engine: the clock, who has arrived, and writing nothing.

fn element_of(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

#[test]
fn nothing_moves_when_no_scene_is_playing() {
    let scene = vec![
        scene_frame(),
        moving(
            inside(crate_box(), "cloud"),
            &[Motion::new(MotionKind::Drift)],
        ),
    ];
    let mut engine = engine_with_scene(scene);
    engine.drain_events();
    let before = engine.export_json();
    assert!(engine.motions_now().is_empty(), "at rest nothing moves");
    assert!(!engine.moving_now());
    assert_close(engine.motion_clock_ms(), 0.0);
    assert!(engine.paint_view().motion.is_empty());

    // Played, long after it arrived, a quarter of the way through its drift.
    let t = 10.0 * DRIFT_MS + DRIFT_MS / 4.0;
    engine.set_playback(FRAME, t);
    assert!(engine.moving_now());
    assert_close(engine.motion_clock_ms(), t);
    let now = engine.motions_now();
    assert_eq!(now.keys().collect::<Vec<_>>(), ["cloud"]);
    assert_matrix(now["cloud"].matrix, shifted(40.0, 0.0), "the cloud");
    // The painter is handed the same.
    assert_eq!(*engine.paint_view().motion, now);
    // It is a way of looking: the cloud is where it was, to everything but the painter.
    let cloud = element_of(&engine, "cloud");
    assert_eq!((cloud.x, cloud.y), (100.0, 200.0));
    assert_eq!(engine.export_json(), before, "nothing was written");
    // An export is the drawing as it is, not a moment of it being played.
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(engine.export_view(&frame).motion.is_empty());

    engine.clear_playback();
    assert!(engine.motions_now().is_empty(), "and at rest again");
    assert!(!engine.moving_now());
    assert_close(engine.motion_clock_ms(), 0.0);
    assert_eq!(engine.export_json(), before);
    assert!(
        engine.drain_events().scene_delta.is_none(),
        "nothing is synced or saved: a motion is a way of looking"
    );
    engine.undo();
    assert_eq!(engine.export_json(), before, "nor is it a step of undo");
}

#[test]
fn an_element_that_has_not_arrived_does_not_move() {
    let bob = [Motion::new(MotionKind::Bob)];
    let scene = vec![
        scene_frame(),
        moving(inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), &bob),
        moving(inside(box_at(200.0, 0.0, 100.0, 80.0), "b"), &bob),
        // In no scene: it is always there, and it is not part of the show.
        {
            let mut loose = moving(box_at(400.0, 0.0, 100.0, 80.0), &bob);
            loose.id = "loose".into();
            loose
        },
    ];
    let mut engine = engine_with_scene(scene);
    let moving_ids = |engine: &DrawEngine| {
        let mut ids: Vec<String> = engine.motions_now().into_keys().collect();
        ids.sort();
        ids
    };

    // `a` is half drawn, `b` has not begun.
    engine.set_playback(FRAME, SHAPE_DRAW_MS / 2.0);
    assert!(moving_ids(&engine).is_empty());
    assert!(!engine.moving_now());

    // `a` has arrived and `b` is under way.
    engine.set_playback(FRAME, SHAPE_DRAW_MS + CUE_GAP_MS + 10.0);
    assert_eq!(moving_ids(&engine), ["a"]);
    assert!(engine.moving_now());
    // Its phase runs from the scene's clock, not from its arrival — and it is a hundred
    // milliseconds into taking the motion up, which is 5/32 of it (`SETTLE_MS`).
    let full = matrix_of(
        &box_at(0.0, 0.0, 100.0, 80.0),
        bob[0],
        SHAPE_DRAW_MS + CUE_GAP_MS + 10.0,
    );
    assert!(full[5].abs() > 3.0, "the bob is well off its rest by then");
    assert_matrix(
        engine.motions_now()["a"].matrix,
        shifted(0.0, full[5] * 5.0 / 32.0),
        "a, a hundred milliseconds after it arrived",
    );

    // The moment it arrives it is among what moves, and exactly where it was drawn.
    engine.set_playback(FRAME, SHAPE_DRAW_MS);
    assert_eq!(moving_ids(&engine), ["a"]);
    assert_matrix(engine.motions_now()["a"].matrix, STILL, "a, as it arrives");

    // And once it has taken the motion up it is where the clock says, in full.
    let settled = SHAPE_DRAW_MS + SETTLE_MS;
    engine.set_playback(FRAME, settled);
    assert_matrix(
        engine.motions_now()["a"].matrix,
        matrix_of(&box_at(0.0, 0.0, 100.0, 80.0), bob[0], settled),
        "a, settled",
    );

    engine.set_playback(FRAME, 1e6);
    assert_eq!(moving_ids(&engine), ["a", "b"]);
}

#[test]
fn what_moves_is_in_the_scene_being_played_or_an_earlier_one() {
    let frame = |id: &str, step: u32| {
        let mut frame = scene_frame();
        frame.id = id.into();
        frame.path_step = Some(step);
        frame
    };
    let within = |id: &str, frame: &str| {
        let mut element = moving(
            box_at(0.0, 0.0, 100.0, 80.0),
            &[Motion::new(MotionKind::Bob)],
        );
        element.id = id.into();
        element.frame_id = Some(frame.into());
        element
    };
    let mut engine = engine_with_scene(vec![
        frame("one", 0),
        frame("two", 1),
        frame("three", 2),
        within("in-one", "one"),
        within("in-two", "two"),
        within("in-three", "three"),
    ]);
    engine.set_playback("two", 1e6);
    let mut ids: Vec<String> = engine.motions_now().into_keys().collect();
    ids.sort();
    assert_eq!(
        ids,
        ["in-one", "in-two"],
        "the scene after is still blank paper"
    );
}

/// A group is one body, and a body still being put together does not set off.
#[test]
fn a_group_moves_as_one_once_the_last_of_it_has_arrived() {
    let scene = with_motion(bird(), "body", &[as_one(MotionKind::Bob)]);
    let arrived_but = |late: &'static str| move |element: &DrawElement| element.id != late;
    assert!(scene_motion(scene.iter(), arrived_but("wing"), 350.0).is_empty());
    assert!(scene_movers(scene.iter(), arrived_but("wing")).is_empty());
    assert_eq!(scene_motion(scene.iter(), |_| true, 350.0).len(), 3);
    // The rock is no part of the bird, and does not hold it up.
    assert_eq!(
        scene_motion(scene.iter(), arrived_but("rock"), 350.0).len(),
        3
    );
}

#[test]
fn a_new_moment_is_a_new_picture_only_while_something_on_screen_moves() {
    let still = vec![scene_frame(), inside(box_at(0.0, 0.0, 100.0, 80.0), "a")];
    let end = SHAPE_DRAW_MS + 100.0;

    // Nothing moves: once everything has arrived, every later moment is the same picture.
    let mut engine = engine_with_scene(still.clone());
    engine.set_playback(FRAME, end);
    assert!(engine.take_dirty());
    engine.set_playback(FRAME, end + 500.0);
    assert!(
        !engine.take_dirty(),
        "a scene of still things is painted once"
    );
    assert!(!engine.moving_now());

    // One thing moves: each moment is its own picture, and the painter's layer of the
    // whole of it is not kept. The two it keeps round what moves are (`ci_show_layers.rs`).
    let moving_scene = with_motion(still.clone(), "a", &[Motion::new(MotionKind::Sway)]);
    let mut engine = engine_with_scene(moving_scene.clone());
    engine.set_playback(FRAME, end);
    assert!(engine.take_dirty());
    let first = engine.paint_view().reveal_revision;
    engine.set_playback(FRAME, end + 500.0);
    assert!(engine.take_dirty(), "it has moved: a second picture");
    assert!(engine.moving_now());
    assert_ne!(engine.paint_view().reveal_revision, first);
    assert_ne!(
        engine.motions_now()["a"],
        moved(&moving_scene[1], None, end),
        "and it is somewhere else"
    );
    // The same moment again is the same picture.
    engine.set_playback(FRAME, end + 500.0);
    assert!(!engine.take_dirty());

    // What moves off screen is nobody's picture.
    let mut far = with_motion(still, "a", &[Motion::new(MotionKind::Sway)]);
    far[1].x = 50_000.0;
    let mut engine = engine_with_scene(far);
    engine.set_playback(FRAME, end);
    engine.take_dirty();
    engine.set_playback(FRAME, end + 500.0);
    assert!(!engine.take_dirty());
    assert!(!engine.moving_now());
}

#[test]
fn a_motion_is_written_as_the_contract_says_and_never_for_a_still_element() {
    let flap = Motion::new(MotionKind::Flap);
    let full = Motion {
        kind: MotionKind::Dance,
        speed: Some(EnterSpeed::Fast),
        amount: Some(MotionAmount::Big),
        together: Some(true),
        offset: None,
        stiff: None,
        going: None,
    };
    let scene = vec![
        scene_frame(),
        moving(inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), &[flap, full]),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "plain"),
    ];
    let engine = engine_with_scene(scene);
    let json = engine.export_json();
    let document: serde_json::Value = serde_json::from_str(&json).expect("a JSON document");
    let written = |id: &str| {
        document["elements"]
            .as_array()
            .expect("elements")
            .iter()
            .find(|element| element["id"] == id)
            .expect("the element")
            .clone()
    };
    assert_eq!(
        written("a")["motion"],
        serde_json::json!([
            { "kind": "flap" },
            { "kind": "dance", "speed": "fast", "amount": "big", "together": true }
        ])
    );
    assert!(
        written("plain").get("motion").is_none(),
        "an element nobody set moving carries nothing"
    );
    assert_eq!(json.matches("\"motion\":").count(), 1, "{json}");

    let back = elements_from_json(&json).expect("the document it wrote");
    let a = back.iter().find(|el| el.id == "a").expect("a");
    assert_eq!(a.motion, Some(vec![flap, full]));
    let plain = back.iter().find(|el| el.id == "plain").expect("plain");
    assert_eq!(plain.motion, None);

    // Every kind and every amount by the word the contract uses.
    let words: Vec<String> = MOTION_KINDS
        .iter()
        .map(|kind| {
            serde_json::to_value(kind)
                .expect("a word")
                .as_str()
                .expect("a word")
                .to_owned()
        })
        .collect();
    assert_eq!(
        words,
        [
            "sway", "bob", "drift", "wave", "swing", "flap", "dance", "spin", "pulse", "boil",
            "talk", "blink"
        ]
    );
    let words: Vec<String> = MOTION_AMOUNTS
        .iter()
        .map(|amount| {
            serde_json::to_value(amount)
                .expect("a word")
                .as_str()
                .expect("a word")
                .to_owned()
        })
        .collect();
    assert_eq!(words, ["small", "normal", "big"]);
}

fn motion_of(engine: &DrawEngine, id: &str) -> Option<Vec<Motion>> {
    element_of(engine, id).motion
}

#[test]
fn a_motion_is_set_on_the_selection_as_one_step_and_a_default_is_not_stored() {
    let scene = vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["a".into(), "b".into(), FRAME.into()]);
    engine.drain_events();

    let facts = engine.selection_style().enter.expect("two shapes");
    assert_eq!(facts.motion, None, "nothing moves");
    assert!(!facts.motion_mixed);
    assert_eq!(facts.motion_speed, Some(EnterSpeed::Normal));
    assert_eq!(facts.motion_amount, Some(MotionAmount::Normal));
    assert_eq!(facts.motion_together, Some(false));

    engine.set_motion(
        Some(MotionKind::Sway),
        Some(EnterSpeed::Slow),
        Some(MotionAmount::Big),
        None,
    );
    let slow_big_sway = Motion {
        kind: MotionKind::Sway,
        speed: Some(EnterSpeed::Slow),
        amount: Some(MotionAmount::Big),
        together: None,
        offset: None,
        stiff: None,
        going: None,
    };
    assert_eq!(motion_of(&engine, "a"), Some(vec![slow_big_sway]));
    assert_eq!(motion_of(&engine, "b"), Some(vec![slow_big_sway]));
    assert_eq!(
        motion_of(&engine, FRAME),
        None,
        "a scene does not move; what is in it does"
    );
    let delta = engine
        .drain_events()
        .scene_delta
        .expect("it syncs like any edit");
    assert_eq!(delta.updated.len(), 2);

    let facts = engine.selection_style().enter.expect("two shapes");
    assert_eq!(facts.motion, Some(MotionKind::Sway));
    assert!(!facts.motion_mixed);
    assert_eq!(facts.motion_speed, Some(EnterSpeed::Slow));
    assert_eq!(facts.motion_amount, Some(MotionAmount::Big));
    assert_eq!(facts.motion_together, Some(false));

    // A row sets its own thing and leaves the rest: the kind changes, the pace stays.
    engine.set_motion(Some(MotionKind::Bob), None, None, Some(true));
    assert_eq!(
        motion_of(&engine, "a"),
        Some(vec![Motion {
            kind: MotionKind::Bob,
            speed: Some(EnterSpeed::Slow),
            amount: Some(MotionAmount::Big),
            together: Some(true),
            offset: None,
            stiff: None,
            going: None,
        }])
    );
    assert_eq!(
        engine
            .selection_style()
            .enter
            .expect("shapes")
            .motion_together,
        Some(true)
    );

    // What the defaults already say is not stored.
    engine.set_motion(
        Some(MotionKind::Bob),
        Some(EnterSpeed::Normal),
        Some(MotionAmount::Normal),
        Some(false),
    );
    assert_eq!(
        motion_of(&engine, "a"),
        Some(vec![Motion::new(MotionKind::Bob)])
    );

    // Each change was one step back.
    engine.undo();
    assert_eq!(
        motion_of(&engine, "a").map(|list| list[0].together),
        Some(Some(true))
    );
    assert_eq!(
        motion_of(&engine, "b").map(|list| list[0].together),
        Some(Some(true))
    );
    engine.undo();
    assert_eq!(motion_of(&engine, "a"), Some(vec![slow_big_sway]));
    engine.undo();
    assert_eq!(motion_of(&engine, "a"), None);
    assert_eq!(motion_of(&engine, "b"), None);
    engine.redo();
    assert_eq!(motion_of(&engine, "b"), Some(vec![slow_big_sway]));

    // Still: the field is gone, not empty.
    engine.set_motion(None, Some(EnterSpeed::Fast), None, None);
    assert_eq!(motion_of(&engine, "a"), None);
    assert!(!engine.export_json().contains("\"motion\":"));
    // And setting what is already so is not an edit.
    engine.drain_events();
    engine.set_motion(None, None, None, None);
    assert!(engine.drain_events().scene_delta.is_none());
}

#[test]
fn setting_a_motion_replaces_a_scripts_list_and_a_mixed_selection_reads_as_mixed() {
    let scripted = [
        Motion::new(MotionKind::Flap),
        Motion::new(MotionKind::Bob),
        Motion::new(MotionKind::Boil),
    ];
    let scene = vec![
        scene_frame(),
        moving(inside(box_at(0.0, 0.0, 100.0, 80.0), "a"), &scripted),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
        moving(
            inside(box_at(400.0, 0.0, 100.0, 80.0), "c"),
            &[paced(MotionKind::Flap, EnterSpeed::Fast)],
        ),
    ];
    let mut engine = engine_with_scene(scene);

    // The panel shows the first of a list.
    engine.select(vec!["a".into()]);
    let facts = engine.selection_style().enter.expect("a shape");
    assert_eq!(facts.motion, Some(MotionKind::Flap));
    assert!(!facts.motion_mixed);

    // One that moves and one that does not: neither Still nor a kind.
    engine.select(vec!["a".into(), "b".into()]);
    let facts = engine.selection_style().enter.expect("two shapes");
    assert_eq!(facts.motion, None);
    assert!(facts.motion_mixed);

    // The same kind at two speeds: the kind is shared and the speed is not.
    engine.select(vec!["a".into(), "c".into()]);
    let facts = engine.selection_style().enter.expect("two shapes");
    assert_eq!(facts.motion, Some(MotionKind::Flap));
    assert!(!facts.motion_mixed);
    assert_eq!(facts.motion_speed, None);
    assert_eq!(facts.motion_amount, Some(MotionAmount::Normal));

    engine.select(vec!["a".into()]);
    engine.set_motion(Some(MotionKind::Spin), None, None, None);
    assert_eq!(
        motion_of(&engine, "a"),
        Some(vec![Motion::new(MotionKind::Spin)]),
        "one motion now, whatever a script had written"
    );
    engine.undo();
    assert_eq!(motion_of(&engine, "a"), Some(scripted.to_vec()));
}

// ---- Taking a motion up ---------------------------------------------------------------

/// A moment of the clock at which `kind` has `element` somewhere other than at rest. Any
/// moment does for most; an eye is open but for the end of each cycle, and a mouth is
/// shut through the bursts it does not say.
fn a_moment_it_moves(kind: MotionKind, element: &DrawElement) -> f64 {
    match kind {
        MotionKind::Blink => BLINK_MS - BLINK_SHUT_MS / 2.0,
        MotionKind::Talk => {
            let burst = (0..64)
                .find(|burst| talk_said(element.seed, *burst))
                .expect("a mouth that says something in its first sixty-four bursts");
            // Half-way through the first syllable of it: wide open.
            #[allow(clippy::cast_precision_loss)]
            let syllables = burst as f64 * TALK_BURST + 0.5;
            syllables * TALK_MS
        }
        _ => 777.0,
    }
}

/// A thing does not snap into its motion: the moment it arrives it is where it was drawn,
/// whatever the clock says, and it takes the motion up over [`SETTLE_MS`].
#[test]
fn a_thing_takes_its_motion_up_and_does_not_snap_into_it() {
    let things = [
        ("a box", crate_box()),
        ("a stick", limb(100.0, 200.0, 80.0, 2)),
        ("a stroke", limb(100.0, 200.0, 80.0, 12)),
        ("a filled loop", leaf(24)),
    ];
    for kind in MOTION_KINDS {
        for (what, element) in &things {
            let scene = [
                scene_frame(),
                moving(inside(element.clone(), "a"), &[Motion::new(kind)]),
            ];
            // No motion is at rest at this moment of the clock.
            let t = a_moment_it_moves(kind, element);
            let full = scene_motion(scene.iter(), |_| true, t);
            let Some(whole) = full.get("a") else {
                // A boil on a thing with no line: nothing to take up.
                continue;
            };
            assert!(!whole.is_still(), "{kind:?} on {what} is somewhere at {t}");

            let arriving = scene_motion_since(scene.iter(), |_| Some(0.0), t);
            let now = &arriving["a"];
            assert_matrix(
                now.matrix,
                STILL,
                format!("{kind:?} on {what}, as it arrives"),
            );
            if let Some(points) = &now.points {
                for (got, want) in points.iter().zip(element.points.as_ref().expect("points")) {
                    assert_at(*got, *want, format!("{kind:?} on {what}, as it arrives"));
                }
            }

            assert_eq!(
                scene_motion_since(scene.iter(), |_| Some(SETTLE_MS), t),
                full,
                "{kind:?} on {what}, once it has taken the motion up"
            );
            assert_eq!(
                scene_motion_since(scene.iter(), |_| Some(f64::INFINITY), t),
                full,
                "{kind:?} on {what}, from a scene told long ago"
            );
            assert!(
                scene_motion_since(scene.iter(), |_| None, t).is_empty(),
                "{kind:?} on {what}, not arrived"
            );
        }
    }
}

/// It eases in and out of taking it up: a smooth step, 5/32 of the way a quarter through,
/// half at the half, 27/32 at three quarters.
#[test]
fn a_motion_is_taken_up_along_a_smooth_step() {
    let scene = |kind| {
        vec![
            scene_frame(),
            moving(inside(crate_box(), "a"), &[Motion::new(kind)]),
        ]
    };
    // A bob at the top of its rise is 6 up.
    for (share, of_it) in [(0.25, 5.0 / 32.0), (0.5, 0.5), (0.75, 27.0 / 32.0)] {
        let at = scene_motion_since(
            scene(MotionKind::Bob).iter(),
            |_| Some(SETTLE_MS * share),
            BOB_MS / 4.0,
        );
        assert_matrix(
            at["a"].matrix,
            shifted(0.0, -6.0 * of_it),
            format!("a bob, {share} of the way into taking it up"),
        );
    }
    // A sway is an angle: half of 6 degrees, about where it stands.
    let at = scene_motion_since(
        scene(MotionKind::Sway).iter(),
        |_| Some(SETTLE_MS / 2.0),
        SWAY_MS / 4.0,
    );
    assert_matrix(
        at["a"].matrix,
        turned_about([140.0, 260.0], 3.0),
        "a sway, half taken up",
    );
    // A pulse is a size: half of 6%.
    let at = scene_motion_since(
        scene(MotionKind::Pulse).iter(),
        |_| Some(SETTLE_MS / 2.0),
        PULSE_MS / 4.0,
    );
    assert_matrix(
        at["a"].matrix,
        scaled_about(CENTRE, 1.03, 1.03),
        "a pulse, half taken up",
    );
    // A spin has no reach to grow into: it turns to where the clock has it the short way
    // round — a quarter turn on, it is an eighth; three quarters on, an eighth back.
    for (turn, degrees) in [(0.25, 45.0), (0.75, -45.0)] {
        let at = scene_motion_since(
            scene(MotionKind::Spin).iter(),
            |_| Some(SETTLE_MS / 2.0),
            SPIN_MS * turn,
        );
        assert_matrix(
            at["a"].matrix,
            turned_about(CENTRE, degrees),
            format!("a spin {turn} of a turn on, half taken up"),
        );
    }
}

/// A stroke that bends takes up the angle, not a straight line to where it would be: it is
/// as long half-way in as it is at rest.
#[test]
fn a_bending_stroke_keeps_its_length_while_it_takes_the_bend_up() {
    let arm = limb(100.0, 200.0, 80.0, 12);
    let scene = [
        scene_frame(),
        moving(
            inside(arm, "arm"),
            &[sized(MotionKind::Swing, MotionAmount::Big)],
        ),
    ];
    let at = scene_motion_since(scene.iter(), |_| Some(SETTLE_MS / 2.0), SWING_MS / 4.0);
    let points = at["arm"].points.as_ref().expect("an arm bends");
    for (index, point) in points.iter().enumerate() {
        let from_shoulder = point[0].hypot(point[1]);
        assert_close(from_shoulder, 80.0 * index as f64 / 11.0);
    }
    assert!(points[11][1].abs() > 5.0, "and it is bent by then");
}

/// A group is one body: it takes its motion up from when the **last** of it arrived, and a
/// member's own motion from when that member did.
#[test]
fn a_group_takes_its_motion_up_from_when_the_last_of_it_arrived() {
    let scene = with_motion(bird(), "body", &[as_one(MotionKind::Bob)]);
    let scene = with_motion(scene, "head", &[Motion::new(MotionKind::Drift)]);
    // The wing has only just arrived; the rest has been there long enough.
    let since = |element: &DrawElement| Some(if element.id == "wing" { 0.0 } else { SETTLE_MS });
    let t = BOB_MS / 4.0;
    let at = scene_motion_since(scene.iter(), since, t);
    assert_matrix(at["body"].matrix, STILL, "the body waits for the wing");
    assert_matrix(at["wing"].matrix, STILL, "the wing has just arrived");
    // The head's own drift is its own, and it has been there: all of it, and none of the bob.
    assert_matrix(
        at["head"].matrix,
        matrix_of(
            &box_at(150.0, 80.0, 30.0, 30.0),
            Motion::new(MotionKind::Drift),
            t,
        ),
        "the head's own drift",
    );
    // Half-way on from the wing, the whole bird is half-way up, together.
    let since = |element: &DrawElement| {
        Some(if element.id == "wing" {
            SETTLE_MS / 2.0
        } else {
            9.0 * SETTLE_MS
        })
    };
    let at = scene_motion_since(scene.iter(), since, t);
    assert_matrix(at["body"].matrix, shifted(0.0, -3.0), "the body");
    assert_matrix(at["wing"].matrix, shifted(0.0, -3.0), "the wing");
}

// Offset, talk and blink: what two legs, a mouth and an eye need
// (`docs/reference/motion.md` › "On the other beat", "A mouth and an eye").

fn on_beat(kind: MotionKind, offset: f64) -> Motion {
    Motion {
        offset: Some(offset),
        ..Motion::new(kind)
    }
}

/// An offset is a share of the motion's cycle it is already through when the clock
/// starts: `turns(motion, t) + offset`.
#[test]
fn an_offset_starts_a_motion_that_share_of_its_cycle_on() {
    let arm = limb(300.0, 120.0, 80.0, 9);
    let b = crate_box();
    let t = 137.0;
    for kind in MOTION_KINDS {
        for speed in [EnterSpeed::Slow, EnterSpeed::Normal, EnterSpeed::Fast] {
            let plain = paced(kind, speed);
            for share in [0.25, 0.5, 1.0] {
                let ahead = Motion {
                    offset: Some(share),
                    ..plain
                };
                for element in [&arm, &b] {
                    // A share of the cycle of what the motion is **made into**: a wave
                    // with no line to travel along is a bob, on the bob's clock.
                    let made_into = if element.points.is_none() {
                        stiff(&plain).map_or(kind, |instead| instead.kind)
                    } else {
                        kind
                    };
                    let cycle = cycle_ms(made_into) * speed_factor(speed);
                    let why = format!("{kind:?} {speed:?}, {share} of a cycle on");
                    let now = moved(&moving(element.clone(), &[ahead]), None, t);
                    let later = moved(&moving(element.clone(), &[plain]), None, t + share * cycle);
                    assert_matrix(now.matrix, later.matrix, &why);
                    match (&now.points, &later.points) {
                        (Some(now), Some(later)) => {
                            for (a, b) in now.iter().zip(later) {
                                assert_at(*a, *b, &why);
                            }
                        }
                        (None, None) => {}
                        _ => panic!("{why}: bent with the offset and not without"),
                    }
                }
            }
        }
    }

    // Two legs with the same swing, one of them half a cycle on, step: where one is
    // forward the other is as far back. A stick, so it swings stiffly about its top.
    let leg = limb(100.0, 200.0, 80.0, 2);
    let hip = [100.0, 200.0];
    let quarter = SWING_MS / 4.0;
    assert_matrix(
        matrix_of(&leg, Motion::new(MotionKind::Swing), quarter),
        turned_about(hip, 20.0),
        "the leg on the beat",
    );
    assert_matrix(
        matrix_of(&leg, on_beat(MotionKind::Swing, 0.5), quarter),
        turned_about(hip, -20.0),
        "the leg on the other beat",
    );
    // A quarter of a cycle on, a bob starts at the top of its rise.
    assert_matrix(
        matrix_of(&b, on_beat(MotionKind::Bob, 0.25), 0.0),
        shifted(0.0, -6.0),
        "a bob a quarter on",
    );

    // What is not a share of a cycle is read as the nearest that is, and nothing said is 0.
    assert_close(Motion::new(MotionKind::Bob).offset(), 0.0);
    assert_close(on_beat(MotionKind::Bob, 0.5).offset(), 0.5);
    assert_close(on_beat(MotionKind::Bob, 7.0).offset(), 1.0);
    assert_close(on_beat(MotionKind::Bob, -3.0).offset(), 0.0);
    assert_close(on_beat(MotionKind::Bob, f64::NAN).offset(), 0.0);
}

/// A default is never stored: an offset of nothing is not written, and one that is said
/// is written as the contract has it and read back.
#[test]
fn an_offset_is_written_when_it_is_said_and_never_as_nothing() {
    assert_eq!(on_beat(MotionKind::Swing, 0.0).normalized().offset, None);
    assert_eq!(
        on_beat(MotionKind::Swing, 0.5).normalized().offset,
        Some(0.5)
    );
    assert_eq!(
        on_beat(MotionKind::Swing, 7.0).normalized().offset,
        Some(1.0)
    );
    assert_eq!(
        on_beat(MotionKind::Swing, f64::NAN).normalized().offset,
        None
    );

    let scene = vec![
        scene_frame(),
        moving(
            inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
            &[
                on_beat(MotionKind::Swing, 0.5),
                Motion::new(MotionKind::Blink),
            ],
        ),
    ];
    let json = engine_with_scene(scene).export_json();
    let document: serde_json::Value = serde_json::from_str(&json).expect("a JSON document");
    let written = document["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|element| element["id"] == "a")
        .expect("the element")
        .clone();
    assert_eq!(
        written["motion"],
        serde_json::json!([{ "kind": "swing", "offset": 0.5 }, { "kind": "blink" }])
    );
    assert_eq!(json.matches("\"offset\":").count(), 1, "{json}");
    let back = elements_from_json(&json).expect("the document it wrote");
    let a = back.iter().find(|el| el.id == "a").expect("a");
    assert_eq!(
        a.motion,
        Some(vec![
            on_beat(MotionKind::Swing, 0.5),
            Motion::new(MotionKind::Blink)
        ])
    );
}

/// The panel's rows set a kind, a pace, an amount: none of them says the beat, and none
/// of them takes it away.
#[test]
fn setting_a_motion_keeps_the_beat_it_was_on() {
    let scene = vec![
        scene_frame(),
        moving(
            inside(box_at(0.0, 0.0, 100.0, 80.0), "leg"),
            &[on_beat(MotionKind::Swing, 0.5)],
        ),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "other"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["leg".into(), "other".into()]);
    engine.set_motion(Some(MotionKind::Flap), Some(EnterSpeed::Fast), None, None);
    assert_eq!(
        motion_of(&engine, "leg"),
        Some(vec![Motion {
            speed: Some(EnterSpeed::Fast),
            ..on_beat(MotionKind::Flap, 0.5)
        }]),
        "the leg is still on the other beat"
    );
    assert_eq!(
        motion_of(&engine, "other"),
        Some(vec![paced(MotionKind::Flap, EnterSpeed::Fast)]),
        "and what had none is given none"
    );
    // Taking the motion away takes its beat with it.
    engine.set_motion(None, None, None, None);
    assert_eq!(motion_of(&engine, "leg"), None);
}

/// The first burst a mouth with this seed says, and the first it does not.
fn bursts_of(seed: u32) -> (f64, f64) {
    let said = (0..64)
        .find(|burst| talk_said(seed, *burst))
        .expect("it says something");
    let unsaid = (0..64)
        .find(|burst| !talk_said(seed, *burst))
        .expect("it pauses somewhere");
    #[allow(clippy::cast_precision_loss)]
    (said as f64, unsaid as f64)
}

/// `talk`: a mouth. `scale_y = 1 − A·|sin(π·turns)|` about the middle of its box through
/// a burst it says, and shut — as drawn — through one it does not.
#[test]
fn a_mouth_opens_and_shuts_a_syllable_at_a_time_in_bursts() {
    use MotionAmount::{Big, Normal, Small};
    let mut mouth = crate_box();
    mouth.seed = 20_240_611;
    let (said, unsaid) = bursts_of(mouth.seed);
    let syllable = |burst: f64, into: f64| (burst * TALK_BURST + into) * TALK_MS;
    assert_close(TALK_MS, 170.0);
    assert_close(cycle_ms(MotionKind::Talk), 170.0);
    assert_close(period_ms(&Motion::new(MotionKind::Talk)), 170.0);

    // Half-way through a syllable it is as far as it goes: 35%, 60%, 80% of its height
    // gone, about its middle, and as wide as it was.
    for (amount, share) in [(Small, 0.35), (Normal, 0.6), (Big, 0.8)] {
        assert_matrix(
            matrix_of(&mouth, sized(MotionKind::Talk, amount), syllable(said, 0.5)),
            scaled_about(CENTRE, 1.0, 1.0 - share),
            format!("a mouth talking {amount:?}"),
        );
    }
    // A quarter through, `sin(π/4)` of that; and the second and third syllables of the
    // burst are said like the first.
    let part = 1.0 - 0.6 * std::f64::consts::FRAC_1_SQRT_2;
    for into in [0.25, 0.75, 1.25, 2.75] {
        assert_matrix(
            matrix_of(&mouth, Motion::new(MotionKind::Talk), syllable(said, into)),
            scaled_about(CENTRE, 1.0, part),
            format!("{into} syllables into a burst"),
        );
    }
    // Shut at every whole syllable, so a pause begins and ends on a shut mouth.
    for whole in 0..24 {
        assert_matrix(
            matrix_of(
                &mouth,
                Motion::new(MotionKind::Talk),
                f64::from(whole) * TALK_MS,
            ),
            STILL,
            format!("after {whole} syllables"),
        );
    }
    // And shut all through a burst it does not say.
    for into in [0.25, 0.5, 1.5, 2.75] {
        assert_matrix(
            matrix_of(&mouth, sized(MotionKind::Talk, Big), syllable(unsaid, into)),
            STILL,
            format!("{into} syllables into a pause"),
        );
    }

    // About five bursts in seven are said, the same ones every time, and another mouth
    // says others.
    let count = (0..7000)
        .filter(|burst| talk_said(mouth.seed, *burst))
        .count();
    assert!(
        (4700..=5300).contains(&count),
        "{count} bursts of 7000 said: not five in seven"
    );
    assert!((0..64).all(|burst| talk_said(mouth.seed, burst) == talk_said(mouth.seed, burst)));
    assert!(
        (0..64).any(|burst| talk_said(mouth.seed, burst) != talk_said(mouth.seed + 1, burst)),
        "two mouths pause at the very same bursts"
    );

    // Fast is half the syllable: wide open after 42.5 ms of a said burst.
    assert_matrix(
        matrix_of(
            &mouth,
            paced(MotionKind::Talk, EnterSpeed::Fast),
            syllable(said, 0.5) * FAST_FACTOR,
        ),
        scaled_about(CENTRE, 1.0, 0.4),
        "a mouth talking fast",
    );

    // Along its own upright: a mouth on a head turned a quarter round shuts sideways.
    let mut turned = mouth.clone();
    turned.angle = std::f64::consts::FRAC_PI_2;
    assert_matrix(
        matrix_of(&turned, Motion::new(MotionKind::Talk), syllable(said, 0.5)),
        scaled_about(CENTRE, 0.4, 1.0),
        "a mouth turned a quarter round",
    );

    // Stiff on anything: a stroke's points are not moved, and it is something to a group.
    let mut line = limb(100.0, 200.0, 80.0, 9);
    line.seed = mouth.seed;
    let talking = moved(
        &moving(line, &[Motion::new(MotionKind::Talk)]),
        None,
        syllable(said, 0.5),
    );
    assert!(talking.points.is_none(), "a talking line keeps its shape");
    assert!(!talking.is_still());
    assert_eq!(
        stiff(&Motion::new(MotionKind::Talk)),
        Some(Motion::new(MotionKind::Talk))
    );
}

/// `blink`: an eye. As drawn but for the last 160 ms of each 3,600, where it dips to 8%
/// of its height and back along half a sine.
#[test]
fn an_eye_is_open_but_for_the_end_of_each_cycle() {
    let eye = crate_box();
    let blink = Motion::new(MotionKind::Blink);
    assert_close(BLINK_MS, 3600.0);
    assert_close(BLINK_SHUT_MS, 160.0);
    assert_close(BLINK_SHUT, 0.08);
    assert_close(period_ms(&blink), 3600.0);

    for open in [0.0, 1.0, 1000.0, 3439.0, 3440.0, 3600.0, 4000.0] {
        assert_matrix(
            matrix_of(&eye, blink, open),
            STILL,
            format!("open at {open}"),
        );
    }
    // Shut in the middle of those 160 ms, in every cycle.
    for cycle in [1.0, 2.0, 5.0] {
        assert_matrix(
            matrix_of(&eye, blink, cycle * 3600.0 - 80.0),
            scaled_about(CENTRE, 1.0, 0.08),
            format!("shut at the end of cycle {cycle}"),
        );
    }
    // Half a sine: a quarter of the way in, and as far from the end, it is `sin(π/4)` shut.
    let part = 1.0 - 0.92 * std::f64::consts::FRAC_1_SQRT_2;
    for t in [3600.0 - 120.0, 3600.0 - 40.0] {
        assert_matrix(
            matrix_of(&eye, blink, t),
            scaled_about(CENTRE, 1.0, part),
            format!("part shut at {t}"),
        );
    }
    // Amount does nothing: an eye shuts or it does not.
    for amount in [MotionAmount::Small, MotionAmount::Big] {
        assert_matrix(
            matrix_of(&eye, sized(MotionKind::Blink, amount), 3520.0),
            scaled_about(CENTRE, 1.0, 0.08),
            format!("{amount:?}"),
        );
    }
    // Slow is a blink less often, not a slower one: every 6,480 ms, and still 160 long.
    let slow = paced(MotionKind::Blink, EnterSpeed::Slow);
    assert_close(period_ms(&slow), 6480.0);
    assert_matrix(matrix_of(&eye, slow, 3520.0), STILL, "slow, at 3520");
    assert_matrix(matrix_of(&eye, slow, 6480.0 - 170.0), STILL, "slow, before");
    assert_matrix(
        matrix_of(&eye, slow, 6480.0 - 80.0),
        scaled_about(CENTRE, 1.0, 0.08),
        "slow, shut",
    );
    // The eye of a second thing, half a cycle on, blinks at another time.
    let other = on_beat(MotionKind::Blink, 0.5);
    assert_matrix(
        matrix_of(&eye, other, 3520.0),
        STILL,
        "the other eye at 3520",
    );
    assert_matrix(
        matrix_of(&eye, other, 1800.0 - 80.0),
        scaled_about(CENTRE, 1.0, 0.08),
        "the other eye, shut",
    );
    // Stiff on anything.
    let line = limb(100.0, 200.0, 80.0, 9);
    let blinking = moved(&moving(line, &[blink]), None, 3520.0);
    assert!(blinking.points.is_none() && !blinking.is_still());
}

/// The show's clock (`set_playback_at`): what every loop's phase runs from. The scene's
/// own clock still says what has been drawn, who has arrived and how long ago.
#[test]
fn the_shows_clock_runs_the_loops_and_the_scenes_clock_the_arrivals() {
    let cloud = moving(
        entering_none(inside(crate_box(), "cloud")),
        &[Motion::new(MotionKind::Drift)],
    );
    let scene = vec![scene_frame(), cloud.clone()];
    let mut engine = engine_with_scene(scene);
    let before = engine.export_json();

    // With no clock of the show's, the scene's is the one: as it always was.
    let t = 5000.0;
    engine.set_playback(FRAME, t);
    assert_close(engine.motion_clock_ms(), t);
    assert_eq!(engine.motions_now()["cloud"], moved(&cloud, None, t));
    engine.set_playback_at(FRAME, t, None);
    assert_close(engine.motion_clock_ms(), t);

    // Told the show's clock, the cloud is where *that* has it — the same moment of the
    // scene, and another picture.
    let show = 3.0 * DRIFT_MS + DRIFT_MS / 4.0;
    engine.take_dirty();
    engine.set_playback_at(FRAME, t, Some(show));
    assert_close(engine.motion_clock_ms(), show);
    assert_matrix(
        engine.motions_now()["cloud"].matrix,
        shifted(40.0, 0.0),
        "a quarter of a drift by the show's clock",
    );
    assert_ne!(engine.motions_now()["cloud"], moved(&cloud, None, t));
    assert!(
        engine.take_dirty(),
        "the same scene moment, another picture"
    );
    // The same two clocks again are the same picture.
    engine.set_playback_at(FRAME, t, Some(show));
    assert!(!engine.take_dirty());
    // What is not a number is no clock: the scene's is used.
    engine.set_playback_at(FRAME, t, Some(f64::NAN));
    assert_close(engine.motion_clock_ms(), t);
    assert_eq!(engine.export_json(), before, "and nothing was written");

    // The next scene, at its first moment: the cloud of the scene before is still moving,
    // from where the show's clock has it, and has not gone back to where its drift begins.
    let mut second = scene_frame();
    second.id = "second".into();
    second.x = 2000.0;
    let mut engine = engine_with_scene(vec![scene_frame(), cloud.clone(), second]);
    engine.set_playback_at("second", 0.0, Some(show));
    assert_matrix(
        engine.motions_now()["cloud"].matrix,
        shifted(40.0, 0.0),
        "the cloud of the scene before, as the next one begins",
    );
    engine.set_playback("second", 0.0);
    assert_matrix(
        engine.motions_now()["cloud"].matrix,
        STILL,
        "and with no show clock it starts again",
    );
}

fn entering_none(mut element: DrawElement) -> DrawElement {
    element.enter = Some(Entrance {
        kind: Some(EnterKind::None),
        ..Entrance::default()
    });
    element
}

/// An entrance and the taking up of a motion are moments of the **scene**: the show's
/// clock, however far on, neither draws a thing sooner nor has it moving before it has
/// taken its motion up.
#[test]
fn the_shows_clock_neither_draws_a_thing_nor_takes_its_motion_up() {
    let bobbing = moving(
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        &[Motion::new(MotionKind::Bob)],
    );
    let mut engine = engine_with_scene(vec![scene_frame(), bobbing.clone()]);
    // A moment of the show at which a bob is at the top of its rise.
    let show = 70_000.0 + BOB_MS / 4.0;

    // Half-way through being drawn, by the scene's clock: still coming in, and not moving.
    engine.set_playback_at(FRAME, SHAPE_DRAW_MS / 2.0, Some(show));
    assert_close(engine.playback_reveal()["a"].progress, 0.5);
    assert!(engine.motions_now().is_empty(), "not arrived, not moving");

    // The moment it arrives it is exactly where it was drawn, whatever the show's clock.
    engine.set_playback_at(FRAME, SHAPE_DRAW_MS, Some(show));
    assert!(!engine.playback_reveal().contains_key("a"), "arrived");
    assert_matrix(engine.motions_now()["a"].matrix, STILL, "as it arrives");
    // Half the settle later it has taken up half of it; and all of it once settled.
    engine.set_playback_at(FRAME, SHAPE_DRAW_MS + SETTLE_MS / 2.0, Some(show));
    assert_matrix(
        engine.motions_now()["a"].matrix,
        shifted(0.0, -3.0),
        "half taken up",
    );
    engine.set_playback_at(FRAME, SHAPE_DRAW_MS + SETTLE_MS, Some(show));
    assert_matrix(
        engine.motions_now()["a"].matrix,
        shifted(0.0, -6.0),
        "taken up",
    );
    assert_eq!(engine.motions_now()["a"], moved(&bobbing, None, show));
}

// ---------------------------------------------------------------------------------------
// Stiff: a limb that does not bend
// ---------------------------------------------------------------------------------------

/// A thigh drawn by hand: five points down and a little forward from its hip at
/// (300, 200), not in a line — so a rigid turn of it is told apart from anything else.
fn thigh() -> DrawElement {
    inside(
        stroke(
            300.0,
            200.0,
            &[
                [0.0, 0.0],
                [6.0, 25.0],
                [9.0, 50.0],
                [7.0, 75.0],
                [2.0, 100.0],
            ],
        ),
        "thigh",
    )
}

fn stiffly(kind: MotionKind) -> Motion {
    Motion {
        stiff: Some(true),
        ..Motion::new(kind)
    }
}

/// `point` of the world turned `degrees` clockwise about `pivot`, written out.
fn turned_point(pivot: [f64; 2], degrees: f64, point: [f64; 2]) -> [f64; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (point[0] - pivot[0], point[1] - pivot[1]);
    [
        pivot[0] + dx * cos - dy * sin,
        pivot[1] + dx * sin + dy * cos,
    ]
}

#[test]
fn a_stiff_swing_turns_the_whole_line_as_one_piece_and_does_not_bend_it() {
    let bending = moving(thigh(), &[Motion::new(MotionKind::Swing)]);
    let stiff = moving(thigh(), &[stiffly(MotionKind::Swing)]);
    let rest: Vec<[f64; 2]> = thigh()
        .points
        .expect("points")
        .iter()
        .map(|p| [300.0 + p[0], 200.0 + p[1]])
        .collect();
    let hip = rest[0];

    // The same stroke without it bends, as it always did: its points move, and the far
    // end is not where a rigid turn would put it.
    let quarter = SWING_MS / 4.0;
    let bent = moved(&bending, None, quarter);
    assert!(bent.points.is_some(), "a swing bends a line of five points");
    assert_matrix(bent.matrix, shifted(0.0, 0.0), "and has no matrix");

    // Stiff: at every sampled moment of two cycles its points stand, and the one matrix
    // is a turn about the hip — the end the bend hangs from — by the reach a stiff body
    // gets: 20 degrees times the sine of the cycle.
    for step in 0..=72 {
        let t = SWING_MS * 2.0 * f64::from(step) / 72.0;
        let now = moved(&stiff, None, t);
        assert_eq!(now.points, None, "at {t}: it is not bent");
        let degrees = SWING_DEG[1] * (std::f64::consts::TAU * t / SWING_MS).sin();
        assert_matrix(
            now.matrix,
            turned_about(hip, degrees),
            format!("at {t}: a turn about the hip"),
        );
        // And so every point of it, the far end too, is a rigid turn of where it was
        // drawn: as far from the hip, and as far from each other, as at rest.
        for point in &rest {
            let got = [
                now.matrix[0] * point[0] + now.matrix[2] * point[1] + now.matrix[4],
                now.matrix[1] * point[0] + now.matrix[3] * point[1] + now.matrix[5],
            ];
            assert_at(got, turned_point(hip, degrees, *point), format!("at {t}"));
        }
    }
    // The far end really goes somewhere: 20 degrees at the quarter.
    let foot = rest[4];
    let now = moved(&stiff, None, quarter);
    let got = [
        now.matrix[0] * foot[0] + now.matrix[2] * foot[1] + now.matrix[4],
        now.matrix[1] * foot[0] + now.matrix[3] * foot[1] + now.matrix[5],
    ];
    assert!(
        (got[0] - foot[0]).hypot(got[1] - foot[1]) > 30.0,
        "the foot swings: {got:?}"
    );

    // About its joint when it was given one: here its middle point, (309, 250).
    let mut jointed = stiff.clone();
    jointed.joint = Some(Joint::at(9.0, 50.0));
    assert_matrix(
        moved(&jointed, None, quarter).matrix,
        turned_about([309.0, 250.0], SWING_DEG[1]),
        "about the joint it was given",
    );

    // A flap too, by a flap's reach and beat: at the top of its beat when the clock
    // starts, 28 degrees up. This thigh reaches to the right of its hip, so up is
    // anticlockwise.
    let flapping = moving(thigh(), &[stiffly(MotionKind::Flap)]);
    let top = moved(&flapping, None, 0.0);
    assert_eq!(top.points, None);
    assert_matrix(
        top.matrix,
        turned_about(hip, -FLAP_DEG[1]),
        "a stiff flap at the top of its beat",
    );

    // The points it would move are not moved, asked for directly.
    let points = thigh().points.expect("points");
    assert!(displaced_points(
        &Motion::new(MotionKind::Swing),
        &points,
        1,
        1.0,
        1.0,
        quarter
    )
    .is_some());
    assert_eq!(
        displaced_points(&stiffly(MotionKind::Swing), &points, 1, 1.0, 1.0, quarter),
        None
    );

    // On anything else it changes nothing: a stiff wave still waves, a stiff bob bobs,
    // and a box that swings swings as it did.
    let waving = moved(&moving(thigh(), &[stiffly(MotionKind::Wave)]), None, 300.0);
    assert_eq!(
        waving,
        moved(
            &moving(thigh(), &[Motion::new(MotionKind::Wave)]),
            None,
            300.0
        )
    );
    assert_eq!(
        matrix_of(&crate_box(), stiffly(MotionKind::Swing), quarter),
        matrix_of(&crate_box(), Motion::new(MotionKind::Swing), quarter)
    );
}

#[test]
fn the_engine_says_whether_a_motion_bends_a_thing() {
    let swing = Motion::new(MotionKind::Swing);
    // A line of three points or more: it bends, unless told to be stiff.
    assert_eq!(bending(&swing, &thigh()), Some(true));
    assert_eq!(bending(&stiffly(MotionKind::Swing), &thigh()), Some(false));
    assert_eq!(
        bending(&Motion::new(MotionKind::Flap), &thigh()),
        Some(true)
    );
    // Nothing to bend: two points are a stick, a box has no line, and no other kind
    // bends anything — stiff or not.
    assert_eq!(bending(&swing, &limb(0.0, 0.0, 100.0, 2)), None);
    assert_eq!(bending(&swing, &crate_box()), None);
    assert_eq!(bending(&stiffly(MotionKind::Swing), &crate_box()), None);
    for kind in MOTION_KINDS {
        if !matches!(kind, MotionKind::Swing | MotionKind::Flap) {
            assert_eq!(bending(&Motion::new(kind), &thigh()), None, "{kind:?}");
        }
    }
    // A group's motion moves it as part of one stiff body: it bends nothing.
    assert_eq!(bending(&as_one(MotionKind::Swing), &thigh()), None);
}

#[test]
fn stiff_and_going_are_stored_only_when_true() {
    let said = Motion {
        stiff: Some(true),
        going: Some(true),
        ..Motion::new(MotionKind::Swing)
    };
    assert_eq!(said.normalized(), said);
    assert_eq!(
        serde_json::to_value(said).expect("json"),
        serde_json::json!({ "kind": "swing", "stiff": true, "going": true })
    );
    let unsaid = Motion {
        stiff: Some(false),
        going: Some(false),
        ..Motion::new(MotionKind::Swing)
    };
    assert_eq!(unsaid.normalized(), Motion::new(MotionKind::Swing));
    assert_eq!(
        serde_json::to_value(unsaid.normalized()).expect("json"),
        serde_json::json!({ "kind": "swing" })
    );
    // And read back; a board saved before either existed reads as neither.
    let read: Motion =
        serde_json::from_value(serde_json::json!({ "kind": "flap", "stiff": true })).expect("it");
    assert!(read.stiff() && !read.going());
    let old: Motion = serde_json::from_value(serde_json::json!({ "kind": "flap" })).expect("it");
    assert!(!old.stiff() && !old.going());
}

// ---------------------------------------------------------------------------------------
// Going: a motion only while the thing is going somewhere
// ---------------------------------------------------------------------------------------

/// An act that puts a thing `dx` to the right from `at`, over `over`.
fn travel(at: f64, over: f64, dx: f64) -> Act {
    Act {
        over: Some(over),
        dx: Some(dx),
        ..Act::new(at)
    }
}

#[test]
fn going_is_nothing_before_all_of_it_in_the_middle_and_nothing_after() {
    // Across the scene from 1,000 to 3,000 ms after it arrived.
    let walk = [travel(1000.0, 2000.0, 300.0)];
    let going = |since: f64| going_at(&walk, None, since);
    for before in [0.0, 500.0, 999.0, 1000.0] {
        assert_eq!(going(before), 0.0, "before it sets off, at {before}");
    }
    for middle in [1200.0, 1500.0, 2000.0, 2800.0] {
        assert_eq!(going(middle), 1.0, "under way, at {middle}");
    }
    for after in [3000.0, 3001.0, 10_000.0] {
        assert_eq!(going(after), 0.0, "once it is there, at {after}");
    }
    // Up over the first 200 ms and down over the last 200, along a smooth step — inside
    // the travel, so the legs are at rest the moment it ends.
    assert_eq!(GOING_SETTLE_MS, 200.0);
    assert_close(going(1100.0), 0.5);
    assert_close(going(1050.0), 0.15625);
    assert_close(going(2900.0), 0.5);
    assert_close(going(2950.0), 0.15625);

    // Continuous, and never by more than the smooth step's steepest — 1.5 / 200 — a
    // millisecond: no leg jumps.
    let steepest = 1.5 / GOING_SETTLE_MS + 1e-12;
    let mut most: f64 = 0.0;
    for ms in 0..4000 {
        let step = (going(f64::from(ms + 1)) - going(f64::from(ms))).abs();
        assert!(step <= steepest, "at {ms}: a jump of {step}");
        most = most.max(step);
    }
    assert!(most > 0.007, "and it does change: {most}");

    // A travel shorter than twice the settle never reaches 1: 300 ms peaks at the smooth
    // step of 150 / 200.
    let hop = [travel(0.0, 300.0, 40.0)];
    assert_close(going_at(&hop, None, 150.0), 0.84375);
    assert!((0..=300).all(|ms| going_at(&hop, None, f64::from(ms)) <= 0.84375 + 1e-12));
    // And one that takes no time is no travel at all.
    assert_eq!(going_at(&[travel(0.0, 0.0, 40.0)], None, 0.0), 0.0);
}

#[test]
fn only_an_act_that_changes_where_a_thing_is_is_going_somewhere() {
    // A turn, a change of size and hiding are no travel.
    let stay = [Act {
        over: Some(1000.0),
        turn: Some(90.0),
        scale: Some(2.0),
        ..Act::new(0.0)
    }];
    assert!((0..=1000).all(|ms| going_at(&stay, None, f64::from(ms)) == 0.0));

    // It goes right, stays there through an act that only turns it — its `dx` is the
    // same as the act before, since an act's values are from as drawn — and comes back.
    let there_and_back = [
        travel(0.0, 1000.0, 200.0),
        Act {
            turn: Some(45.0),
            ..travel(2000.0, 1000.0, 200.0)
        },
        travel(4000.0, 1000.0, 0.0),
    ];
    let going = |since: f64| going_at(&there_and_back, None, since);
    assert_eq!(going(500.0), 1.0, "going there");
    assert_eq!(going(2500.0), 0.0, "turning where it stands");
    assert_eq!(going(4500.0), 1.0, "going back: 0 differs from 200");
    assert_eq!(going(6000.0), 0.0);
    // Up and down count as well as across.
    let up = [Act {
        over: Some(1000.0),
        dy: Some(-50.0),
        ..Act::new(0.0)
    }];
    assert_eq!(going_at(&up, None, 500.0), 1.0);

    // Again and again: each cycle the same, and being eased back to rest at the end of
    // one is going back — the last 400 ms of a cycle of 3,000.
    let walk = [travel(0.0, 1000.0, 200.0)];
    for cycle in [0.0, 3000.0, 9000.0] {
        let going = |into: f64| going_at(&walk, Some(3000.0), cycle + into);
        assert_eq!(going(500.0), 1.0, "cycle at {cycle}: going");
        assert_eq!(going(1500.0), 0.0, "there");
        assert_close(going(2800.0), 1.0);
        assert_close(going(2700.0), 0.5);
        assert_eq!(going(0.0), 0.0, "a cycle begins at rest");
    }
    // Nothing to come back from: no travel at the end of the cycle.
    assert_eq!(going_at(&stay, Some(3000.0), 2800.0), 0.0);

    // A thing of a scene told earlier has been there for ever, and is going nowhere; so
    // is one with no acts.
    assert_eq!(going_at(&walk, None, f64::INFINITY), 0.0);
    assert_eq!(going_at(&walk, Some(3000.0), f64::INFINITY), 0.0);
    assert_eq!(going_at(&[], None, 500.0), 0.0);
}

#[test]
fn going_multiplies_how_far_a_motion_reaches_and_never_its_time() {
    // A box that bobs only while it is going somewhere, and goes from 1,000 to 3,000.
    let only_going = Motion {
        going: Some(true),
        ..Motion::new(MotionKind::Bob)
    };
    let mut walker = moving(inside(crate_box(), "walker"), &[only_going]);
    walker.acts = Some(vec![travel(1000.0, 2000.0, 300.0)]);
    let mut bobber = moving(
        inside(crate_box(), "bobber"),
        &[Motion::new(MotionKind::Bob)],
    );
    bobber.acts = walker.acts.clone();
    // What each does at a moment of the show, having arrived when the clock began.
    let at = |element: &DrawElement, t: f64| moved_since(element, None, t, t, t).matrix;
    // The act's own shift at that moment, written out: a smooth step of 300.
    let across = |t: f64| {
        let u: f64 = ((t - 1000.0) / 2000.0).clamp(0.0, 1.0);
        300.0 * u * u * (3.0 - 2.0 * u)
    };

    // Before it sets off and once it is there: where its act has it, and still.
    for t in [0.0, 600.0, 1000.0, 3000.0, 3500.0, 9000.0] {
        assert_matrix(
            at(&walker, t),
            shifted(across(t), 0.0),
            format!("at {t}: it stands"),
        );
    }
    // Under way: exactly the bob a thing that always bobs has at that moment.
    for t in [1200.0, 1700.0, 2345.0, 2800.0] {
        assert_matrix(at(&walker, t), at(&bobber, t), format!("at {t}: in full"));
    }
    // And on the way up, that same bob at that same moment, times how far it is going:
    // the phase is the clock's, only the reach is less.
    for (t, share) in [(1050.0, 0.15625), (1100.0, 0.5), (2900.0, 0.5)] {
        let full = at(&bobber, t)[5];
        assert!(full.abs() > 0.5, "at {t} the bob is somewhere: {full}");
        assert_matrix(
            at(&walker, t),
            shifted(across(t), full * share),
            format!("at {t}: {share} of the bob"),
        );
    }

    // Two legs on opposite beats stay opposite all the way through, ramp included.
    let leg = |offset: Option<f64>| Motion {
        going: Some(true),
        offset,
        ..stiffly(MotionKind::Swing)
    };
    let mut near = moving(thigh(), &[leg(None)]);
    let mut far = moving(thigh(), &[leg(Some(0.5))]);
    near.acts = walker.acts.clone();
    far.acts = walker.acts.clone();
    let degrees = |element: &DrawElement, t: f64| {
        let matrix = at(element, t);
        matrix[1].atan2(matrix[0]).to_degrees()
    };
    let mut widest: f64 = 0.0;
    for ms in (900..=3100).step_by(7) {
        let t = f64::from(ms);
        let (a, b) = (degrees(&near, t), degrees(&far, t));
        assert!((a + b).abs() < 1e-9, "at {t}: {a} and {b} are opposite");
        widest = widest.max(a.abs());
    }
    assert_close(widest.round(), SWING_DEG[1]);
    assert_close(degrees(&near, 3000.0), 0.0);
    assert_close(degrees(&near, 1000.0), 0.0);
}

#[test]
fn an_act_cut_short_by_the_next_is_not_going_where_it_was_going() {
    // Sent 100 across over two seconds — and, half a second in, sent on to 300 in 400 ms.
    // The second act begins from wherever the first has got it to, and the first is
    // abandoned: the thing is there at 900 and stands.
    let hurried = [travel(0.0, 2000.0, 100.0), travel(500.0, 400.0, 300.0)];
    assert_eq!(pose_at(&hurried, None, 900.0).dx, 300.0, "it is there");
    assert_eq!(pose_at(&hurried, None, 1500.0).dx, 300.0, "and stays");
    let going = |since: f64| going_at(&hurried, None, since);
    for after in [900.0, 1000.0, 1500.0, 1900.0, 2000.0] {
        assert_eq!(going(after), 0.0, "at {after} it stands: nothing steps");
    }
    // The first act's stretch ends where the second begins, eased down inside it; the
    // second's is its own 400 ms.
    assert_eq!(going(250.0), 1.0, "the first act, under way");
    assert_close(going(400.0), 0.5);
    assert_eq!(going(500.0), 0.0, "one ends where the next begins");
    assert_close(going(600.0), 0.5);
    assert_eq!(going(700.0), 1.0, "the second act, under way");
    assert_close(going(800.0), 0.5);
    let steepest = 1.5 / GOING_SETTLE_MS + 1e-12;
    for ms in 0..2100 {
        let step = (going(f64::from(ms + 1)) - going(f64::from(ms))).abs();
        assert!(step <= steepest, "at {ms}: a jump of {step}");
    }

    // An act that says the place of the one it cut short still has the thing to take
    // there: it is going. What counts is where the thing **is** as the act begins.
    let finishing = [travel(0.0, 2000.0, 100.0), travel(500.0, 400.0, 100.0)];
    assert!(
        pose_at(&finishing, None, 500.0).dx < 20.0,
        "nowhere near yet"
    );
    assert_eq!(going_at(&finishing, None, 700.0), 1.0, "still on its way");
    assert_eq!(going_at(&finishing, None, 900.0), 0.0, "there");
    // And one that begins once the first is done, saying the same place, is no travel.
    let staying = [travel(0.0, 400.0, 100.0), travel(1000.0, 400.0, 100.0)];
    assert_eq!(going_at(&staying, None, 1200.0), 0.0);
    // Two acts at one moment: the first takes no time at all, and is no travel.
    let at_once = [travel(0.0, 1000.0, 100.0), travel(0.0, 1000.0, 300.0)];
    assert_eq!(going_at(&at_once, None, 500.0), 1.0);
    assert_eq!(going_at(&at_once, None, 1000.0), 0.0);
}

#[test]
fn how_long_a_thing_has_been_going_is_its_going_added_up() {
    // Across the scene from 1,000 to 3,000: 200 ms up, 1,600 in full, 200 down — each
    // ramp is worth half of itself.
    let walk = [travel(1000.0, 2000.0, 300.0)];
    let gone = |since: f64| gone_at(&walk, None, since);
    for before in [-50.0, 0.0, 999.0, 1000.0, f64::NAN] {
        assert_eq!(gone(before), 0.0, "nothing before it sets off, at {before}");
    }
    assert_close(gone(1100.0), 18.75);
    assert_close(gone(1200.0), 100.0);
    assert_close(gone(2000.0), 900.0);
    assert_close(gone(2800.0), 1700.0);
    assert_close(gone(2900.0), 1781.25);
    for after in [3000.0, 3001.0, 60_000.0, f64::INFINITY] {
        assert_close(gone(after), 1800.0);
    }
    // It is `going_at` added up: from one millisecond to the next it grows by how far
    // the thing is going between them, never shrinks, and never by more than the
    // millisecond.
    for ms in 0..3200 {
        let t = f64::from(ms);
        let grown = gone(t + 1.0) - gone(t);
        assert!((0.0..=1.0 + 1e-9).contains(&grown), "at {ms}: {grown}");
        let going = going_at(&walk, None, t + 0.5);
        assert!((grown - going).abs() < 1e-4, "at {ms}: {grown} for {going}");
    }
    // A hop of 300 ms never reaches 1, and is worth what it reaches.
    let hop = [travel(0.0, 300.0, 40.0)];
    assert_close(gone_at(&hop, None, 150.0), 52.734_375);
    assert_close(gone_at(&hop, None, 300.0), 105.468_75);
    // A stretch cut short by the next act is worth what there was of it.
    let hurried = [travel(0.0, 2000.0, 100.0), travel(500.0, 400.0, 300.0)];
    assert_close(gone_at(&hurried, None, 500.0), 300.0);
    assert_close(gone_at(&hurried, None, 5000.0), 300.0 + 200.0);
    // Again and again: 800 going there and 200 coming back, every cycle of 3,000.
    let there = [travel(0.0, 1000.0, 200.0)];
    assert_close(gone_at(&there, Some(3000.0), 3000.0), 1000.0);
    assert_close(gone_at(&there, Some(3000.0), 6500.0), 2000.0 + 400.0);
    // Where a cycle begins, for a thing that has been there for ever.
    assert_eq!(gone_at(&there, Some(3000.0), f64::INFINITY), 0.0);
    assert_eq!(gone_at(&[], None, 500.0), 0.0);
}

#[test]
fn a_spin_is_taken_up_without_a_jump() {
    // A box that spins, a turn in 8,000 ms, arriving 3,800 ms into the show: the clock
    // has it at 171 degrees then and passes half a turn 200 ms later, part taken up.
    let spinner = moving(
        inside(crate_box(), "spinner"),
        &[Motion::new(MotionKind::Spin)],
    );
    let degrees = |t: f64| {
        let matrix = moved_since(&spinner, None, t, t - 3800.0, t - 3800.0).matrix;
        matrix[1].atan2(matrix[0]).to_degrees()
    };
    assert_close(degrees(3800.0), 0.0);
    let mut last = degrees(3800.0);
    for ms in 3801..=4400 {
        let here = degrees(f64::from(ms));
        let step = (here - last + 180.0).rem_euclid(360.0) - 180.0;
        assert!(
            step.abs() < 1.0,
            "at {ms}: it turned {step} in a millisecond"
        );
        last = here;
    }
    // Taken up, it is where the clock has it, as a thing that was always there is.
    for t in [4200.0_f64, 4300.0, 5000.0, 7999.0] {
        let clock = (360.0 * t / 8000.0 + 180.0).rem_euclid(360.0) - 180.0;
        assert_close(degrees(t), clock);
    }
    // Arriving as the clock is the other side of half a turn, it goes the other way
    // round: the shorter, as it was that moment.
    let other = |t: f64| {
        let matrix = moved_since(&spinner, None, t, t - 4400.0, t - 4400.0).matrix;
        matrix[1].atan2(matrix[0]).to_degrees()
    };
    assert!(
        other(4600.0) < 0.0 && other(4600.0) > -90.0,
        "{}",
        other(4600.0)
    );
    assert_close(other(4800.0), 360.0 * 4800.0 / 8000.0 - 360.0);
}
