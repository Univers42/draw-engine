//! Rig: a joint, what a thing is pinned to, and what it does once.
//!
//! No oracle — Excalidraw animates nothing. `scene/rig.rs` is pure, so every rule of it is
//! a test here, with what is expected written out and not taken from the module: where a
//! joint is in the world, that everything turns about it, what is pinned going with what
//! it is pinned to, an act's time, a bounce, a thing hidden, pointing and reaching. The
//! engine's part is the click — where a joint lands, what it is pinned to, a stroke cut
//! in two — one step of undo each, and a pose shown at rest that writes nothing.

mod common;
use common::*;
use draw_engine::scene::motion::{
    displaced_points_about, in_own_coordinates, joint_in_world, tip_in_world, FLAP_MS, SWING_MS,
};
use draw_engine::*;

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

fn acting(mut element: DrawElement, acts: &[Act]) -> DrawElement {
    element.acts = Some(acts.to_vec());
    element
}

/// `element` with a joint at (`x`, `y`) of its own coordinates.
fn jointed(mut element: DrawElement, x: f64, y: f64) -> DrawElement {
    element.joint = Some(Joint::at(x, y));
    element
}

/// `element` with a joint at (`x`, `y`) of its own coordinates, pinned to `to`.
fn pinned(mut element: DrawElement, x: f64, y: f64, to: &str) -> DrawElement {
    element.joint = Some(Joint {
        to: Some(to.into()),
        ..Joint::at(x, y)
    });
    element
}

fn loose(mut element: DrawElement, ms: f64) -> DrawElement {
    if let Some(joint) = element.joint.as_mut() {
        joint.loose = Some(ms);
    }
    element
}

/// An act at `at` that turns a thing `turn` degrees, at once.
fn turn_at(at: f64, turn: f64) -> Act {
    Act {
        over: Some(0.0),
        turn: Some(turn),
        ..Act::new(at)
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
    // As a stroke is stored once drawn: its box is the box of its points.
    element.width = points.iter().map(|p| p[0]).fold(0.0, f64::max);
    element.height = points.iter().map(|p| p[1]).fold(0.0, f64::max);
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

const STILL: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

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

/// `q` first, then `p`.
fn times(p: [f64; 6], q: [f64; 6]) -> [f64; 6] {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

fn put(matrix: [f64; 6], point: [f64; 2]) -> [f64; 2] {
    [
        matrix[0] * point[0] + matrix[2] * point[1] + matrix[4],
        matrix[1] * point[0] + matrix[3] * point[1] + matrix[5],
    ]
}

/// How far `matrix` turns what it moves, in degrees.
fn degrees_of(matrix: [f64; 6]) -> f64 {
    matrix[1].atan2(matrix[0]).to_degrees()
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

fn assert_near(got: f64, want: f64, why: impl std::fmt::Display) {
    assert!((got - want).abs() < 1e-9, "{why}: got {got}, wanted {want}");
}

/// The box every test turns: its middle is (140, 230).
fn crate_box() -> DrawElement {
    box_at(100.0, 200.0, 80.0, 60.0)
}
const CENTRE: [f64; 2] = [140.0, 230.0];

fn element_of(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

// ---------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------

#[test]
fn a_joint_and_acts_are_written_as_the_contract_says_and_never_as_nothing() {
    let plain = inside(crate_box(), "plain");
    let json = serde_json::to_value(&plain).expect("serialises");
    for key in ["joint", "acts", "actsEvery"] {
        assert!(
            json.get(key).is_none(),
            "an element nobody rigged writes no {key}"
        );
    }

    let mut rigged = inside(crate_box(), "arm");
    rigged.joint = Some(Joint {
        x: 10.0,
        y: 5.0,
        to: Some("body".into()),
        loose: Some(120.0),
    });
    rigged.acts = Some(vec![
        Act::new(0.0),
        Act {
            at: 1200.0,
            over: Some(250.0),
            turn: Some(40.0),
            dx: Some(3.0),
            dy: Some(-4.0),
            scale: Some(1.5),
            seen: Some(false),
            ease: Some(ActEase::Bounce),
        },
    ]);
    rigged.acts_every = Some(3000.0);
    let json = serde_json::to_value(&rigged).expect("serialises");
    assert_eq!(
        json["joint"],
        serde_json::json!({ "x": 10.0, "y": 5.0, "to": "body", "loose": 120.0 })
    );
    assert_eq!(
        json["acts"],
        serde_json::json!([
            { "at": 0.0 },
            {
                "at": 1200.0, "over": 250.0, "turn": 40.0, "dx": 3.0, "dy": -4.0,
                "scale": 1.5, "seen": false, "ease": "bounce"
            }
        ])
    );
    assert_eq!(json["actsEvery"], serde_json::json!(3000.0));
    let back: DrawElement = serde_json::from_value(json).expect("reads back");
    assert_eq!(back, rigged, "and reads back as it was written");

    // A board saved before any of this reads exactly as it did.
    let old: DrawElement =
        serde_json::from_value(serde_json::to_value(&plain).expect("serialises")).expect("reads");
    assert_eq!((old.joint, old.acts, old.acts_every), (None, None, None));
}

#[test]
fn what_the_defaults_already_say_is_never_stored() {
    let said = Act {
        at: 500.0,
        over: Some(400.0),
        turn: Some(0.0),
        dx: Some(0.0),
        dy: Some(0.0),
        scale: Some(1.0),
        seen: Some(true),
        ease: None,
    };
    assert_eq!(said.normalized(), Act::new(500.0));
    let joint = Joint {
        to: Some("body".into()),
        loose: Some(0.0),
        ..Joint::at(1.0, 2.0)
    };
    assert_eq!(joint.normalized().loose, None, "a lag of nothing");
    let alone = Joint {
        loose: Some(200.0),
        ..Joint::at(1.0, 2.0)
    };
    assert_eq!(
        alone.normalized().loose,
        None,
        "nothing to trail behind: pinned to nothing"
    );
    // Out of range is held inside it, as it is read.
    let wild = Act {
        at: -5.0,
        over: Some(90_000.0),
        turn: Some(5000.0),
        scale: Some(0.0),
        ..Act::new(0.0)
    };
    assert_eq!(
        (wild.at(), wild.over(), wild.turn(), wild.scale()),
        (0.0, 60_000.0, 1440.0, 0.05)
    );
    assert_eq!(
        Joint {
            to: Some("body".into()),
            loose: Some(5000.0),
            ..Joint::at(0.0, 0.0)
        }
        .loose(),
        1000.0
    );
}

// ---------------------------------------------------------------------------------------
// Where the joint is, and what turns about it
// ---------------------------------------------------------------------------------------

#[test]
fn a_joint_is_in_the_elements_own_coordinates_turned_or_mirrored() {
    // Unturned: the corner of the box plus the joint.
    let plain = jointed(crate_box(), 10.0, 5.0);
    assert_at(
        joint_in_world(&plain).expect("a joint"),
        [110.0, 205.0],
        "unturned",
    );
    assert_eq!(joint_in_world(&crate_box()), None, "nobody gave it one");

    // A quarter turn about the middle (140, 230): the corner (100, 200) is 40 left of it
    // and 30 above, and goes to 30 right of it and 40 above.
    let mut turned = jointed(crate_box(), 0.0, 0.0);
    turned.angle = std::f64::consts::FRAC_PI_2;
    assert_at(
        joint_in_world(&turned).expect("a joint"),
        [170.0, 190.0],
        "turned",
    );

    // Mirrored: a box whose width is negative is drawn leftwards from its x.
    let mut mirrored = jointed(box_at(180.0, 200.0, -80.0, 60.0), 10.0, 0.0);
    assert_at(
        joint_in_world(&mirrored).expect("a joint"),
        [170.0, 200.0],
        "mirrored",
    );
    mirrored.angle = std::f64::consts::PI;
    // Half a turn about the middle (140, 230) takes (170, 200) to (110, 260).
    assert_at(
        joint_in_world(&mirrored).expect("a joint"),
        [110.0, 260.0],
        "mirrored and turned",
    );

    // A stroke turns about the middle of its points: (100, 50) for this one. Its far end
    // is 50 to the right of that, and a quarter turn puts it 50 below.
    let mut arm = jointed(limb(50.0, 50.0, 100.0, 2), 100.0, 0.0);
    arm.angle = std::f64::consts::FRAC_PI_2;
    assert_at(
        joint_in_world(&arm).expect("a joint"),
        [100.0, 100.0],
        "a stroke",
    );

    // And back: a place in the world is the same joint again.
    for element in [&plain, &turned, &mirrored, &arm] {
        let world = joint_in_world(element).expect("a joint");
        let joint = element.joint.as_ref().expect("a joint");
        assert_at(
            in_own_coordinates(element, world),
            [joint.x, joint.y],
            "there and back",
        );
    }
}

#[test]
fn with_a_joint_everything_that_turns_or_scales_does_so_about_it() {
    let joint = [110.0, 205.0];
    let thing = jointed(crate_box(), 10.0, 5.0);
    let at =
        |kind: MotionKind, t: f64| moved(&moving(thing.clone(), &[Motion::new(kind)]), None, t);

    // Each where its table says, about the joint and not about the box.
    assert_matrix(
        at(MotionKind::Sway, 600.0).matrix,
        turned_about(joint, 6.0),
        "a sway, a quarter of 2,400 ms in",
    );
    assert_matrix(
        at(MotionKind::Spin, 2000.0).matrix,
        turned_about(joint, 90.0),
        "a spin, a quarter of a turn",
    );
    assert_matrix(
        at(MotionKind::Pulse, 400.0).matrix,
        scaled_about(joint, 1.06, 1.06),
        "a pulse at its largest",
    );
    assert_matrix(
        at(MotionKind::Swing, SWING_MS / 4.0).matrix,
        turned_about(joint, 20.0),
        "a swing",
    );
    // The far corner of the box, (180, 260), is to the right of the joint: down is
    // clockwise. A flap is down 35% of the way through its 360 ms.
    assert_matrix(
        at(MotionKind::Flap, FLAP_MS * 0.35).matrix,
        turned_about(joint, 28.0),
        "a flap at the bottom of its beat",
    );
    // A dance as it lands: 4% wider and 4% shorter, where it stands.
    assert_matrix(
        at(MotionKind::Dance, 640.0).matrix,
        scaled_about(joint, 1.04, 0.96),
        "a dance as it lands",
    );
    // An eye half-way through the 160 ms it is shut for, at the end of 3,600.
    assert_matrix(
        at(MotionKind::Blink, 3520.0).matrix,
        scaled_about(joint, 1.0, 0.08),
        "a blink",
    );

    // And whatever the moment, the joint is where it was — a mouth that talks included,
    // whichever bursts it says.
    for kind in [
        MotionKind::Sway,
        MotionKind::Swing,
        MotionKind::Flap,
        MotionKind::Spin,
        MotionKind::Pulse,
        MotionKind::Talk,
        MotionKind::Blink,
    ] {
        let mut ever = false;
        for step in 0..400 {
            let matrix = at(kind, f64::from(step) * 17.0).matrix;
            assert_at(
                put(matrix, joint),
                joint,
                format!("the joint of a {kind:?}"),
            );
            ever |= matrix != STILL;
        }
        assert!(ever, "a {kind:?} does move the rest of it");
    }

    // Without a joint nothing has changed: a sway is about where it stands.
    assert_matrix(
        moved(
            &moving(crate_box(), &[Motion::new(MotionKind::Sway)]),
            None,
            600.0,
        )
        .matrix,
        turned_about([140.0, 260.0], 6.0),
        "no joint: the middle of the bottom of its box",
    );
}

#[test]
fn a_group_that_moves_as_one_turns_about_the_joint_of_the_first_member_that_has_one() {
    let as_one = Motion {
        together: Some(true),
        ..Motion::new(MotionKind::Sway)
    };
    let mut head = moving(inside(box_at(100.0, 100.0, 60.0, 60.0), "head"), &[as_one]);
    let mut hat = jointed(
        moving(inside(box_at(110.0, 60.0, 40.0, 40.0), "hat"), &[as_one]),
        20.0,
        90.0,
    );
    head.group_ids = vec!["face".into()];
    hat.group_ids = vec!["face".into()];
    // The hat's joint is (130, 150) in the world: the neck.
    let scene = [scene_frame(), head, hat];
    let now = scene_motion(scene.iter(), |_| true, 600.0);
    for id in ["head", "hat"] {
        assert_matrix(
            now[id].matrix,
            turned_about([130.0, 150.0], 6.0),
            format!("{id} turns with the group about the neck"),
        );
    }
}

#[test]
fn a_stroke_with_a_joint_bends_by_how_far_each_point_is_from_it() {
    // Five points, 25 apart, drawn TOWARDS the shoulder: the joint is at its last point.
    let arm = limb(0.0, 0.0, 100.0, 5);
    let points = arm.points.clone().expect("points");
    let swing = Motion::new(MotionKind::Swing);
    // The moment the far end — a whole arm's length from the joint — is turned furthest:
    // `ωt − 0.9 = π/2`.
    let t = SWING_MS * (std::f64::consts::FRAC_PI_2 + 0.9) / std::f64::consts::TAU;
    let bent = displaced_points_about(&swing, &points, [100.0, 0.0], 1, 1.0, 1.0, t)
        .expect("three points or more bend");
    assert_at(
        bent[4],
        [100.0, 0.0],
        "the point at the joint does not move",
    );
    // The far end is turned its whole 20 degrees about the joint.
    let far = 20.0_f64.to_radians();
    assert_at(
        bent[0],
        [100.0 - 100.0 * far.cos(), -100.0 * far.sin()],
        "the point furthest from the joint",
    );
    // Half-way out: `20° · sin(π/2 + 0.9 − 0.45) · 0.5^0.6`, 11.88 degrees.
    let half = (20.0 * 0.45_f64.cos() * 0.5_f64.powf(0.6)).to_radians();
    assert_at(
        bent[2],
        [100.0 - 50.0 * half.cos(), -50.0 * half.sin()],
        "the point half-way out",
    );
    // Every point is as far from the joint as it was: an arm does not stretch.
    for (was, now) in points.iter().zip(&bent) {
        assert_near(
            (now[0] - 100.0).hypot(now[1]),
            (was[0] - 100.0).hypot(was[1]),
            "its distance from the joint",
        );
    }

    // The same through the element: its joint is what its points turn about.
    let jointed_arm = jointed(moving(arm.clone(), &[swing]), 100.0, 0.0);
    assert_eq!(moved(&jointed_arm, None, t).points, Some(bent));
    // Nobody gave it one: it still bends along its length from where the pen touched down.
    let plain = moved(&moving(arm, &[swing]), None, t)
        .points
        .expect("it bends");
    assert_at(plain[0], [0.0, 0.0], "no joint: its first point stays");
    assert_at(
        plain[4],
        [100.0 * far.cos(), 100.0 * far.sin()],
        "no joint: its last point is the tip",
    );
}

// ---------------------------------------------------------------------------------------
// Acts
// ---------------------------------------------------------------------------------------

fn rising(at: f64, turn: f64) -> Act {
    Act {
        turn: Some(turn),
        ..Act::new(at)
    }
}

#[test]
fn an_act_eases_there_along_a_smooth_step_and_stays() {
    let acts = [rising(1000.0, 40.0)];
    let turn = |since: f64| pose_at(&acts, None, since).turn;
    assert_eq!(pose_at(&acts, None, 0.0), Pose::REST, "before it, as drawn");
    assert_near(turn(999.0), 0.0, "a moment before");
    assert_near(turn(1000.0), 0.0, "as it begins");
    // `3u² − 2u³` at a quarter, a half and three quarters of its 400 ms.
    assert_near(turn(1100.0), 40.0 * 0.15625, "a quarter of the way");
    assert_near(turn(1200.0), 20.0, "half-way");
    assert_near(turn(1300.0), 40.0 * 0.84375, "three quarters");
    assert_near(turn(1400.0), 40.0, "there");
    assert_near(turn(90_000.0), 40.0, "and it stays");
    assert_near(
        turn(f64::INFINITY),
        40.0,
        "in a scene told earlier: where it was left",
    );
    assert_eq!(smooth_step(0.25), 0.15625);

    // No acts at all is as drawn, whatever the moment.
    assert_eq!(pose_at(&[], None, 5000.0), Pose::REST);
    assert_eq!(pose_at(&[], Some(1000.0), 5000.0), Pose::REST);
}

#[test]
fn an_acts_values_are_from_as_drawn_and_never_added_to_the_act_before() {
    // An act with nothing set is back to how it was drawn.
    let back = [rising(0.0, 40.0), Act::new(1000.0)];
    assert_eq!(pose_at(&back, None, 5000.0), Pose::REST);
    // 40 and then 10 is 10, not 50.
    let two = [turn_at(0.0, 40.0), turn_at(1000.0, 10.0)];
    assert_near(pose_at(&two, None, 999.0).turn, 40.0, "the first");
    assert_near(
        pose_at(&two, None, 1000.0).turn,
        10.0,
        "the second, at once",
    );
    // Written out of order, they are read in order.
    let unsorted = [turn_at(1000.0, 10.0), turn_at(0.0, 40.0)];
    assert_near(pose_at(&unsorted, None, 500.0).turn, 40.0, "read in order");
    // 270 goes the long way round: half-way there is 135.
    let long = [rising(0.0, 270.0)];
    assert_near(pose_at(&long, None, 200.0).turn, 135.0, "the long way");
    // Everything an act says, half-way there.
    let all = [Act {
        turn: Some(40.0),
        dx: Some(10.0),
        dy: Some(-20.0),
        scale: Some(3.0),
        ..Act::new(0.0)
    }];
    assert_eq!(
        pose_at(&all, None, 200.0),
        Pose {
            turn: 20.0,
            dx: 5.0,
            dy: -10.0,
            scale: 2.0,
            hidden: false
        }
    );
}

#[test]
fn an_act_that_begins_before_the_last_has_finished_starts_from_where_it_is() {
    // Up to 40 over 400 ms, and told to come back 200 ms in — half-way up, at 20.
    let acts = [rising(0.0, 40.0), rising(200.0, 0.0)];
    let turn = |since: f64| pose_at(&acts, None, since).turn;
    assert_near(turn(200.0), 20.0, "where the first had got to");
    assert_near(turn(400.0), 10.0, "half-way back from there");
    assert_near(turn(600.0), 0.0, "back");
    // Nothing jumps as one gives way to the other.
    assert!((turn(200.0) - turn(199.999)).abs() < 1e-3);
}

#[test]
fn a_bounce_overshoots_and_settles() {
    // `1 − e^(−6u)·cos(11u)`.
    assert_near(bounce_step(0.0), 0.0, "it begins where it was");
    assert!((bounce_step(0.1) - 0.751_061_170_474_524_3).abs() < 1e-12);
    assert!((bounce_step(0.24) - 1.207_742_497_543_503_4).abs() < 1e-12);
    assert!((bounce_step(0.5) - 0.964_717_409_497_122_4).abs() < 1e-12);
    assert!((bounce_step(0.75) - 1.004_285_272_501_790_8).abs() < 1e-12);
    assert_eq!(bounce_step(1.0), 1.0, "exactly there at the end");
    assert_eq!(bounce_step(3.0), 1.0);
    // It passes its mark by about a fifth, and from three quarters on is within a
    // hundredth of it.
    let highest = (0..=1000)
        .map(|step| bounce_step(f64::from(step) / 1000.0))
        .fold(0.0, f64::max);
    assert!((highest - 1.2077).abs() < 1e-3, "{highest}");
    for step in 750..=1000 {
        let at = bounce_step(f64::from(step) / 1000.0);
        assert!((at - 1.0).abs() < 0.01, "{step}: {at}");
    }

    let bounced = [Act {
        over: Some(1000.0),
        turn: Some(100.0),
        ease: Some(ActEase::Bounce),
        ..Act::new(0.0)
    }];
    let turn = |since: f64| pose_at(&bounced, None, since).turn;
    assert!(
        (turn(240.0) - 120.774_249_754_350_34).abs() < 1e-9,
        "past it"
    );
    assert!(
        (turn(500.0) - 96.471_740_949_712_24).abs() < 1e-9,
        "back under"
    );
    assert_eq!(turn(1000.0), 100.0, "exactly there");
    // Without the word it never passes its mark.
    let smooth = [Act {
        over: Some(1000.0),
        turn: Some(100.0),
        ..Act::new(0.0)
    }];
    for step in 0..=1000 {
        assert!(pose_at(&smooth, None, f64::from(step)).turn <= 100.0);
    }
}

#[test]
fn an_act_hides_a_thing_at_once_until_one_that_does_not() {
    let acts = [
        Act::new(0.0),
        Act {
            seen: Some(false),
            ..Act::new(500.0)
        },
        Act::new(1200.0),
    ];
    let hidden = |since: f64| pose_at(&acts, None, since).hidden;
    assert!(!hidden(499.0));
    assert!(hidden(500.0), "at once: nothing fades over its 400 ms");
    assert!(hidden(1199.0));
    assert!(!hidden(1200.0), "and it is back at once");
    assert!(!hidden(f64::INFINITY));
}

#[test]
fn acts_start_over_every_so_long_and_come_back_to_rest_first() {
    let acts = [Act {
        over: Some(200.0),
        turn: Some(30.0),
        ..Act::new(0.0)
    }];
    let turn = |every: f64, since: f64| pose_at(&acts, Some(every), since).turn;
    assert_eq!(acts_period(&acts, Some(1000.0)), Some(1000.0));
    assert_eq!(acts_period(&acts, None), None, "once, and it stays");
    assert_near(turn(1000.0, 100.0), 15.0, "half-way up");
    assert_near(turn(1000.0, 400.0), 30.0, "held");
    assert_near(
        turn(1000.0, 600.0),
        30.0,
        "held until 400 ms before it starts over",
    );
    assert_near(turn(1000.0, 800.0), 15.0, "half-way back to rest");
    assert_near(
        turn(1000.0, 900.0),
        30.0 * (1.0 - 0.84375),
        "three quarters back",
    );
    assert_near(turn(1000.0, 1000.0), 0.0, "and over again");
    assert_near(turn(1000.0, 1100.0), 15.0, "the second time");
    assert_near(turn(1000.0, 7100.0), 15.0, "and the eighth");

    // Never sooner than the last act is done: every 100 ms is read as every 200, and
    // with nothing left of the cycle to come back in, it snaps.
    assert_eq!(acts_period(&acts, Some(100.0)), Some(200.0));
    // `3u² − 2u³` at 0.995 is 0.99992525.
    assert_near(turn(100.0, 199.0), 30.0 * 0.999_925_25, "up");
    assert_near(turn(100.0, 200.0), 0.0, "it snaps");
    // Never sooner than every 200 ms. This one is there at once, has the whole 200 to
    // come back in, and is three quarters of the way back after 150.
    let at_once = [turn_at(0.0, 30.0)];
    assert_eq!(acts_period(&at_once, Some(50.0)), Some(200.0));
    assert_near(
        pose_at(&at_once, Some(50.0), 150.0).turn,
        30.0 * (1.0 - 0.84375),
        "not started over at 50",
    );

    // In a scene told earlier there is no moment to be at: it is where a cycle begins —
    // at rest, and seen or hidden as an act at its very start says.
    assert_near(turn(1000.0, f64::INFINITY), 0.0, "at rest");
    let first_mouth = [
        Act {
            over: Some(0.0),
            ..Act::new(0.0)
        },
        Act {
            over: Some(0.0),
            seen: Some(false),
            ..Act::new(300.0)
        },
    ];
    let second_mouth = [
        Act {
            over: Some(0.0),
            seen: Some(false),
            ..Act::new(0.0)
        },
        Act {
            over: Some(0.0),
            ..Act::new(300.0)
        },
    ];
    // Two mouths drawn on top of each other and hidden in turn: one is always there.
    for since in [
        0.0,
        150.0,
        299.0,
        300.0,
        450.0,
        599.0,
        600.0,
        750.0,
        f64::INFINITY,
    ] {
        let first = pose_at(&first_mouth, Some(600.0), since).hidden;
        let second = pose_at(&second_mouth, Some(600.0), since).hidden;
        assert_ne!(first, second, "exactly one mouth at {since}");
    }
    assert!(!pose_at(&first_mouth, Some(600.0), 150.0).hidden);
    assert!(pose_at(&first_mouth, Some(600.0), 450.0).hidden);
}

#[test]
fn an_act_is_a_shift_in_front_of_a_turn_and_a_scale_about_the_joint() {
    let does = [Act {
        over: Some(0.0),
        turn: Some(90.0),
        dx: Some(10.0),
        dy: Some(-20.0),
        scale: Some(2.0),
        ..Act::new(0.0)
    }];
    // About the joint, (110, 205): a quarter turn twice the size takes (x, y) to
    // (−2y, 2x), so the joint would go to (−410, 220), and is put back, and then shifted.
    let thing = acting(jointed(crate_box(), 10.0, 5.0), &does);
    assert_matrix(
        moved(&thing, None, 0.0).matrix,
        [
            0.0,
            2.0,
            -2.0,
            0.0,
            110.0 + 410.0 + 10.0,
            205.0 - 220.0 - 20.0,
        ],
        "about its joint",
    );
    // Nobody gave it one: about the middle of its box, (140, 230).
    let plain = acting(crate_box(), &does);
    assert_matrix(
        moved(&plain, None, 0.0).matrix,
        [
            0.0,
            2.0,
            -2.0,
            0.0,
            140.0 + 460.0 + 10.0,
            230.0 - 280.0 - 20.0,
        ],
        "about its middle",
    );
    // A length is in the element's unit at depth; an angle and a size are not lengths.
    let mut deep = plain.clone();
    deep.size_scale = Some(100.0);
    assert_matrix(
        moved(&deep, None, 0.0).matrix,
        [
            0.0,
            2.0,
            -2.0,
            0.0,
            140.0 + 460.0 + 1000.0,
            230.0 - 280.0 - 2000.0,
        ],
        "a hundred times the shift at a hundred times the unit",
    );
    assert_matrix(
        pose_matrix(&Pose::REST, [140.0, 230.0], 1.0),
        STILL,
        "as drawn is as drawn, exactly",
    );

    // Its own motions go in front of its acts: it is turned, and then bobs up the page.
    let both = moving(
        acting(crate_box(), &[turn_at(0.0, 90.0)]),
        &[Motion::new(MotionKind::Bob)],
    );
    assert_matrix(
        moved(&both, None, 350.0).matrix,
        times(shifted(0.0, -6.0), turned_about(CENTRE, 90.0)),
        "a bob in front of an act",
    );
}

#[test]
fn an_act_runs_from_the_arrival_and_is_not_taken_up_as_a_motion_is() {
    let scene = [
        scene_frame(),
        moving(
            acting(inside(crate_box(), "arm"), &[rising(0.0, 40.0)]),
            &[Motion::new(MotionKind::Bob)],
        ),
    ];
    // 200 ms after it arrived, at a moment of the show the bob is at its highest: the
    // act is half done — its own time — and the bob is half taken up.
    let now = scene_motion_since(scene.iter(), |_| Some(200.0), 350.0);
    assert_matrix(
        now["arm"].matrix,
        times(shifted(0.0, -3.0), turned_about(CENTRE, 20.0)),
        "half an act, and half a bob",
    );
    // Another moment of the show, the same arrival: the act is where it was.
    let later = scene_motion_since(scene.iter(), |_| Some(200.0), 0.0);
    assert_matrix(later["arm"].matrix, turned_about(CENTRE, 20.0), "the act");
    // It has not arrived: it does nothing at all.
    assert!(scene_motion_since(scene.iter(), |_| None, 350.0).is_empty());
    // A thing with an act and nothing else is among what moves from the moment it arrives.
    let only = [
        scene_frame(),
        acting(inside(crate_box(), "arm"), &[rising(1000.0, 40.0)]),
    ];
    let waiting = scene_motion_since(only.iter(), |_| Some(0.0), 0.0);
    assert_matrix(waiting["arm"].matrix, STILL, "there, and as drawn");
    // In no scene it never acts.
    let mut out = acting(crate_box(), &[turn_at(0.0, 40.0)]);
    out.id = "out".into();
    assert!(scene_motion([scene_frame(), out].iter(), |_| true, 0.0).is_empty());
}

// ---------------------------------------------------------------------------------------
// Pinned: forward kinematics
// ---------------------------------------------------------------------------------------

/// A body, and a head pinned to it at the neck, (140, 190) in the world.
fn body_and_head() -> (DrawElement, DrawElement) {
    (
        inside(crate_box(), "body"),
        pinned(
            inside(box_at(120.0, 150.0, 40.0, 40.0), "head"),
            20.0,
            40.0,
            "body",
        ),
    )
}

#[test]
fn what_is_pinned_goes_with_what_it_is_pinned_to() {
    let (body, head) = body_and_head();
    // The body bobs; the head has nothing of its own.
    let scene = [
        scene_frame(),
        moving(body.clone(), &[Motion::new(MotionKind::Bob)]),
        head.clone(),
    ];
    let now = scene_motion(scene.iter(), |_| true, 350.0);
    assert_matrix(now["body"].matrix, shifted(0.0, -6.0), "the body");
    assert_matrix(now["head"].matrix, shifted(0.0, -6.0), "the head rides it");
    let movers: Vec<&str> = scene_movers(scene.iter(), |_| true)
        .into_iter()
        .map(|element| element.id.as_str())
        .collect();
    assert_eq!(movers, ["body", "head"], "it is among what moves");

    // The body turns a quarter about its middle: the neck, 40 above the middle, goes to
    // 40 to the right of it, and the head with it.
    let scene = [
        scene_frame(),
        acting(body.clone(), &[turn_at(0.0, 90.0)]),
        head.clone(),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_matrix(
        now["head"].matrix,
        turned_about(CENTRE, 90.0),
        "carried round",
    );
    assert_at(
        put(now["head"].matrix, [140.0, 190.0]),
        [180.0, 230.0],
        "the neck",
    );

    // And the head turns back about its own joint, where the body has carried it: it is
    // as upright as it was drawn, 40 to the right and 40 down.
    let scene = [
        scene_frame(),
        acting(body.clone(), &[turn_at(0.0, 90.0)]),
        acting(head.clone(), &[turn_at(0.0, -90.0)]),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_matrix(
        now["head"].matrix,
        shifted(40.0, 40.0),
        "the parent's matrix in front of its own",
    );

    // Nothing up the chain does anything: nothing moves.
    let still = [
        scene_frame(),
        body,
        moving(head, &[]),
        acting(
            inside(box_at(500.0, 0.0, 10.0, 10.0), "other"),
            &[turn_at(0.0, 5.0)],
        ),
    ];
    let now = scene_motion(still.iter(), |_| true, 0.0);
    assert_eq!(now.keys().collect::<Vec<_>>(), ["other"]);
}

#[test]
fn a_chain_is_each_matrix_in_front_of_the_next() {
    // An upper arm from the shoulder (100, 100), a forearm from the elbow (200, 100), a
    // hand from the wrist (300, 100): each a stick, each jointed where it begins.
    let upper = jointed(inside(limb(100.0, 100.0, 100.0, 2), "upper"), 0.0, 0.0);
    let fore = pinned(
        inside(limb(200.0, 100.0, 100.0, 2), "fore"),
        0.0,
        0.0,
        "upper",
    );
    let hand = pinned(
        inside(limb(300.0, 100.0, 30.0, 2), "hand"),
        0.0,
        0.0,
        "fore",
    );
    let scene = [
        scene_frame(),
        acting(upper, &[turn_at(0.0, 90.0)]),
        acting(fore, &[turn_at(0.0, -90.0)]),
        acting(hand, &[turn_at(0.0, 45.0)]),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    let shoulder = turned_about([100.0, 100.0], 90.0);
    let elbow = turned_about([200.0, 100.0], -90.0);
    let wrist = turned_about([300.0, 100.0], 45.0);
    assert_matrix(now["upper"].matrix, shoulder, "the upper arm");
    assert_matrix(now["fore"].matrix, times(shoulder, elbow), "the forearm");
    assert_matrix(
        now["hand"].matrix,
        times(shoulder, times(elbow, wrist)),
        "the hand",
    );
    // The upper arm hangs down: its elbow is under the shoulder. The forearm is turned
    // back level, so the wrist is 100 to the right of the elbow.
    assert_at(
        put(now["fore"].matrix, [200.0, 100.0]),
        [100.0, 200.0],
        "the elbow",
    );
    assert_at(
        put(now["hand"].matrix, [300.0, 100.0]),
        [200.0, 200.0],
        "the wrist",
    );
}

#[test]
fn a_pin_to_nothing_live_reads_as_none_and_a_ring_is_harmless() {
    let (body, head) = body_and_head();
    let turning = acting(body, &[turn_at(0.0, 90.0)]);

    // What it names is not there.
    let gone = [scene_frame(), head.clone()];
    assert!(scene_motion(gone.iter(), |_| true, 0.0).is_empty());
    // It is deleted: the head is not edited, and is not carried.
    let mut deleted = turning.clone();
    deleted.is_deleted = true;
    let scene = [scene_frame(), deleted, head.clone()];
    assert!(scene_motion(scene.iter(), |_| true, 0.0).is_empty());
    // It has not arrived yet.
    let scene = [scene_frame(), turning.clone(), head.clone()];
    let now = scene_motion_since(
        scene.iter(),
        |element| (element.id != "body").then_some(f64::INFINITY),
        0.0,
    );
    assert!(now.is_empty(), "{:?}", now.keys());
    // Nor does what has not arrived carry a thing that has something of its own to do:
    // the head turns about its neck, and the body's quarter turn is not in it.
    let scene = [
        scene_frame(),
        turning.clone(),
        acting(head.clone(), &[turn_at(0.0, 10.0)]),
    ];
    let now = scene_motion_since(
        scene.iter(),
        |element| (element.id != "body").then_some(f64::INFINITY),
        0.0,
    );
    assert_matrix(
        now["head"].matrix,
        turned_about([140.0, 190.0], 10.0),
        "its own act, and nothing of a body that is not there yet",
    );
    // It is in no scene.
    let mut out = turning.clone();
    out.frame_id = None;
    let scene = [scene_frame(), out, head.clone()];
    assert!(scene_motion(scene.iter(), |_| true, 0.0).is_empty());
    // And it is back when what it names is: undo is the same scene again.
    let scene = [scene_frame(), turning, head];
    assert!(scene_motion(scene.iter(), |_| true, 0.0).contains_key("head"));

    // A ring: each pinned to the other. Each reads the other as pinned to nothing.
    let a = acting(
        pinned(inside(box_at(0.0, 0.0, 100.0, 100.0), "a"), 50.0, 50.0, "b"),
        &[turn_at(0.0, 10.0)],
    );
    let b = acting(
        pinned(
            inside(box_at(200.0, 0.0, 100.0, 100.0), "b"),
            50.0,
            50.0,
            "a",
        ),
        &[turn_at(0.0, 20.0)],
    );
    let ring = [scene_frame(), a, b];
    let now = scene_motion(ring.iter(), |_| true, 0.0);
    let (of_a, of_b) = (
        turned_about([50.0, 50.0], 10.0),
        turned_about([250.0, 50.0], 20.0),
    );
    assert_matrix(now["a"].matrix, times(of_b, of_a), "a, on b alone");
    assert_matrix(now["b"].matrix, times(of_a, of_b), "b, on a alone");
    // Pinned to itself is pinned to nothing.
    let own = acting(
        pinned(inside(crate_box(), "self"), 0.0, 0.0, "self"),
        &[turn_at(0.0, 10.0)],
    );
    let now = scene_motion([scene_frame(), own].iter(), |_| true, 0.0);
    assert_matrix(
        now["self"].matrix,
        turned_about([100.0, 200.0], 10.0),
        "itself",
    );

    // A chain is followed sixteen up and no further: the seventeenth above a thing is
    // read as nothing. Eighteen sticks, each pinned to the next, and the last one bobs.
    let mut chain = vec![scene_frame()];
    for index in 0..18 {
        let stick = inside(
            box_at(f64::from(index) * 20.0, 0.0, 10.0, 10.0),
            &format!("s{index}"),
        );
        chain.push(if index == 17 {
            moving(stick, &[Motion::new(MotionKind::Bob)])
        } else {
            pinned(stick, 0.0, 0.0, &format!("s{}", index + 1))
        });
    }
    let now = scene_motion(chain.iter(), |_| true, 350.0);
    assert_matrix(now["s1"].matrix, shifted(0.0, -6.0), "sixteen below it");
    assert!(!now.contains_key("s0"), "seventeen below it: past the walk");
}

#[test]
fn a_groups_motion_is_not_applied_twice_to_what_is_pinned_inside_it() {
    let bob = Motion {
        together: Some(true),
        ..Motion::new(MotionKind::Bob)
    };
    let grouped = |element: DrawElement, group: &str| {
        let mut element = moving(element, &[bob]);
        element.group_ids = vec![group.into()];
        element
    };
    let (body, head) = body_and_head();
    // The body and the head are one group that bobs, and the head is pinned to the body.
    let scene = [
        scene_frame(),
        grouped(body.clone(), "bird"),
        grouped(head.clone(), "bird"),
        // Pinned to the head from outside the group, with nothing of its own.
        pinned(
            inside(box_at(130.0, 130.0, 20.0, 20.0), "hat"),
            10.0,
            20.0,
            "head",
        ),
    ];
    let now = scene_motion(scene.iter(), |_| true, 350.0);
    assert_matrix(now["body"].matrix, shifted(0.0, -6.0), "the body");
    assert_matrix(now["head"].matrix, shifted(0.0, -6.0), "once, not twice");
    assert_matrix(
        now["hat"].matrix,
        shifted(0.0, -6.0),
        "and what rides the head",
    );

    // Pinned to a thing of ANOTHER group that moves as one: both groups' motions.
    let drift = Motion {
        together: Some(true),
        ..Motion::new(MotionKind::Drift)
    };
    let mut cloud = moving(head, &[drift]);
    cloud.group_ids = vec!["cloud".into()];
    let mut puff = moving(inside(box_at(400.0, 0.0, 10.0, 10.0), "puff"), &[drift]);
    puff.group_ids = vec!["cloud".into()];
    let scene = [scene_frame(), grouped(body, "bird"), cloud, puff];
    // 2,250 ms: a quarter of the drift's 9,000 and the bob's 1,400 gone round once and
    // 850 more — `sin(2π · 2250 / 1400)`.
    let rise = -6.0 * (std::f64::consts::TAU * 2250.0 / 1400.0).sin();
    let now = scene_motion(scene.iter(), |_| true, 2250.0);
    assert_matrix(now["body"].matrix, shifted(0.0, rise), "the bird bobs");
    assert_matrix(now["puff"].matrix, shifted(40.0, 0.0), "the cloud drifts");
    assert_matrix(
        now["head"].matrix,
        shifted(40.0, rise),
        "what it is pinned to, in front of its own group",
    );
}

#[test]
fn a_hidden_thing_still_carries_what_is_pinned_to_it_and_its_label_hides_with_it() {
    let (body, head) = body_and_head();
    let vanish = Act {
        over: Some(0.0),
        turn: Some(90.0),
        seen: Some(false),
        ..Act::new(0.0)
    };
    let mut body = acting(body, &[vanish]);
    body.bound_text_id = Some("name".into());
    let mut name = inside(text_at(120.0, 220.0, 40.0, 20.0), "name");
    name.container_id = Some("body".into());
    let scene = [scene_frame(), body, head, name];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert!(now["body"].hidden, "the body is not there");
    assert!(!now["head"].hidden, "the head is");
    assert_matrix(
        now["head"].matrix,
        turned_about(CENTRE, 90.0),
        "and carried",
    );
    assert!(now["name"].hidden, "what is written on it goes with it");
    assert_matrix(
        now["name"].matrix,
        turned_about(CENTRE, 90.0),
        "the label rides",
    );
    assert!(!now["body"].is_still(), "hidden is not still");
}

#[test]
fn what_is_pinned_to_a_bending_stroke_goes_where_that_place_on_it_goes() {
    // An upper arm of five points that swings — so it bends — and a forearm pinned at
    // its far end, (100, 100).
    let upper = moving(
        inside(limb(0.0, 100.0, 100.0, 5), "upper"),
        &[Motion::new(MotionKind::Swing)],
    );
    let fore = pinned(
        inside(limb(100.0, 100.0, 60.0, 2), "fore"),
        0.0,
        0.0,
        "upper",
    );
    // Pinned half-way along it, at (50, 100).
    let band = pinned(
        inside(box_at(45.0, 95.0, 10.0, 10.0), "band"),
        5.0,
        5.0,
        "upper",
    );
    let scene = [scene_frame(), upper, fore, band];
    // The moment its tip is turned its whole 20 degrees: `ωt − 0.9 = π/2`.
    let t = SWING_MS * (std::f64::consts::FRAC_PI_2 + 0.9) / std::f64::consts::TAU;
    let now = scene_motion(scene.iter(), |_| true, t);
    assert_matrix(
        now["upper"].matrix,
        STILL,
        "a bending line has no one matrix",
    );
    let bent = now["upper"].points.clone().expect("its points are moved");
    // The forearm is turned as the tip is, about the shoulder (0, 100): the elbow is on
    // the end of the upper arm.
    assert_matrix(
        now["fore"].matrix,
        turned_about([0.0, 100.0], 20.0),
        "the turn the bend gives the place it is pinned at",
    );
    assert_at(
        put(now["fore"].matrix, [100.0, 100.0]),
        [bent[4][0], 100.0 + bent[4][1]],
        "the elbow is where the upper arm ends",
    );
    // Half-way along it turns less — 11.88 degrees — and is on the line there too.
    let half = 20.0 * 0.45_f64.cos() * 0.5_f64.powf(0.6);
    assert_matrix(
        now["band"].matrix,
        turned_about([0.0, 100.0], half),
        "half-way along",
    );
    assert_at(
        put(now["band"].matrix, [50.0, 100.0]),
        [bent[2][0], 100.0 + bent[2][1]],
        "where the middle of the upper arm is",
    );
}

#[test]
fn what_is_pinned_to_a_waving_line_rises_with_that_place_and_a_boil_carries_nothing() {
    // Water, 90 long with a point every 22.5, and a boat pinned a quarter of a wave along
    // it, at (22.5, 100): the wave is 3 high there as it begins — `3·sin(2π · 22.5 / 90)`.
    let water = inside(limb(0.0, 100.0, 90.0, 5), "water");
    let boat = pinned(
        inside(box_at(12.5, 80.0, 20.0, 20.0), "boat"),
        10.0,
        20.0,
        "water",
    );
    let scene = [
        scene_frame(),
        moving(water.clone(), &[Motion::new(MotionKind::Wave)]),
        boat.clone(),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    let waved = now["water"].points.clone().expect("its points are moved");
    assert_at(waved[1], [22.5, 3.0], "the line, a quarter of a wave along");
    assert_matrix(
        now["boat"].matrix,
        shifted(0.0, 3.0),
        "the boat rises with it",
    );
    // Half a period later that place is as far down.
    let now = scene_motion(scene.iter(), |_| true, 900.0);
    assert_matrix(now["boat"].matrix, shifted(0.0, -3.0), "and falls with it");

    // A boil strays point by point: there is no place to go with.
    let scene = [
        scene_frame(),
        moving(water, &[Motion::new(MotionKind::Boil)]),
        boat,
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert!(now["water"].points.is_some(), "the line boils");
    assert_matrix(now["boat"].matrix, STILL, "and carries nothing");
}

#[test]
fn a_loose_thing_trails_behind_and_stays_attached() {
    let (body, head) = body_and_head();
    let neck = [140.0, 190.0];
    let rises = [rising(0.0, 40.0)];
    let scene = [
        scene_frame(),
        acting(body.clone(), &rises),
        loose(head.clone(), 120.0),
    ];
    // 300 ms after they arrived the body is `smooth(0.75)` of the way: 33.75 degrees.
    // 120 ms before that it was `smooth(0.45)` of the way: 17.01.
    let now = scene_motion_since(scene.iter(), |_| Some(300.0), 0.0);
    let carried = turned_about(CENTRE, 33.75);
    assert_matrix(now["body"].matrix, carried, "the body");
    assert_at(
        put(now["head"].matrix, neck),
        put(carried, neck),
        "its joint is on the body where the body is NOW",
    );
    assert_near(
        degrees_of(now["head"].matrix),
        17.01,
        "it is turned as far as the body WAS",
    );
    assert_matrix(
        now["head"].matrix,
        times(turned_about(put(carried, neck), 17.01 - 33.75), carried),
        "turned back about its own joint",
    );
    // The body has been still for longer than the lag: it has caught up.
    let now = scene_motion_since(scene.iter(), |_| Some(520.0), 0.0);
    assert_matrix(now["head"].matrix, turned_about(CENTRE, 40.0), "caught up");
    // A moment before the body arrived is read as the moment it did: at rest. 60 ms in,
    // the body is `smooth(0.15)` of the way, 2.43 degrees, and the head has not turned.
    let now = scene_motion_since(scene.iter(), |_| Some(60.0), 0.0);
    assert_near(
        degrees_of(now["body"].matrix),
        2.43,
        "the body, just set off",
    );
    assert_near(degrees_of(now["head"].matrix), 0.0, "the head, not yet");
    // As it arrives, nothing has moved.
    let now = scene_motion_since(scene.iter(), |_| Some(0.0), 0.0);
    assert_matrix(now["head"].matrix, STILL, "as it arrives");

    // A loop is looked back at on the show's clock. A sway of 6 degrees, a quarter of
    // its 2,400 ms in: 120 ms earlier it was at `6·sin(72°)`.
    let scene = [
        scene_frame(),
        moving(
            jointed(body.clone(), 40.0, 30.0),
            &[Motion::new(MotionKind::Sway)],
        ),
        loose(head.clone(), 120.0),
    ];
    let now = scene_motion(scene.iter(), |_| true, 600.0);
    assert_near(degrees_of(now["body"].matrix), 6.0, "the body sways");
    assert_near(
        degrees_of(now["head"].matrix),
        6.0 * 72.0_f64.to_radians().sin(),
        "the head, where the body was",
    );

    // Not loose: it is the body's matrix and nothing else.
    let scene = [scene_frame(), acting(body, &rises), head];
    let now = scene_motion_since(scene.iter(), |_| Some(300.0), 0.0);
    assert_matrix(now["head"].matrix, carried, "stiff");
}

// ---------------------------------------------------------------------------------------
// Pointing and reaching
// ---------------------------------------------------------------------------------------

#[test]
fn aiming_is_the_direction_to_the_target_less_the_direction_of_the_tip() {
    // Clockwise on the page is positive: y goes down.
    assert_near(
        aim_turn([0.0, 0.0], [100.0, 0.0], [0.0, 100.0]),
        90.0,
        "down",
    );
    assert_near(
        aim_turn([0.0, 0.0], [100.0, 0.0], [0.0, -100.0]),
        -90.0,
        "up",
    );
    assert_near(
        aim_turn([0.0, 0.0], [100.0, 0.0], [-100.0, 0.0]),
        180.0,
        "behind",
    );
    assert_near(
        aim_turn([0.0, 0.0], [0.0, 100.0], [100.0, 0.0]),
        -90.0,
        "from down",
    );
    assert_near(
        aim_turn([10.0, 20.0], [110.0, 20.0], [110.0, 120.0]),
        45.0,
        "about a pivot that is not the origin",
    );
    assert_near(
        aim_turn([0.0, 0.0], [50.0, 0.0], [300.0, 0.0]),
        0.0,
        "already there",
    );

    // Across the direction behind it, where an angle wraps: from just above the line to
    // the left to just below it is a little over one degree, not all but one.
    assert_near(
        aim_turn([0.0, 0.0], [-100.0, -1.0], [-100.0, 1.0]),
        -2.0 * 0.01_f64.atan().to_degrees(),
        "the short way across the wrap",
    );

    // Stored nearest the turn before it: the short way from the pose before.
    assert_near(
        nearest_turn(-170.0, 170.0),
        190.0,
        "20 further, not 340 back",
    );
    assert_near(nearest_turn(10.0, 350.0), 370.0, "on round");
    assert_near(nearest_turn(90.0, 0.0), 90.0, "from as drawn");
    assert_near(nearest_turn(-90.0, 720.0), 630.0, "after two whole turns");
    assert_near(
        nearest_turn(180.0, 0.0),
        180.0,
        "half a turn is the positive one",
    );
    assert_near(nearest_turn(-180.0, 0.0), 180.0, "either way it is said");

    // The tip of a thing is its point farthest from the pivot: a stroke's points, a
    // box's corners.
    assert_at(
        tip_in_world(&limb(100.0, 100.0, 80.0, 5), [100.0, 100.0]),
        [180.0, 100.0],
        "the far end of a stroke",
    );
    assert_at(
        tip_in_world(&limb(100.0, 100.0, 80.0, 5), [180.0, 100.0]),
        [100.0, 100.0],
        "from the other end",
    );
    assert_at(
        tip_in_world(&crate_box(), [110.0, 205.0]),
        [180.0, 260.0],
        "the far corner of a box",
    );
}

#[test]
fn reaching_bends_two_parts_to_put_the_tip_on_the_target() {
    let (root, elbow, tip) = ([0.0, 0.0], [100.0, 0.0], [200.0, 0.0]);
    let reach = |target: [f64; 2]| reach_turns(root, elbow, tip, target);
    let assert_turns = |got: (f64, f64), want: (f64, f64), why: &str| {
        assert!(
            (got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9,
            "{why}: got {got:?}, wanted {want:?}"
        );
    };
    // Drawn dead straight, it bends to the positive side. A target a hundred along and a
    // hundred down: the first part stays, the second turns a quarter.
    assert_turns(reach([100.0, 100.0]), (0.0, 90.0), "a right angle");
    // A hundred straight down: the first part 30 degrees, the second 120 on from it.
    assert_turns(reach([0.0, 100.0]), (30.0, 120.0), "folded");
    // Exactly at arm's length: straight at it.
    assert_turns(reach([0.0, 200.0]), (90.0, 0.0), "at full stretch");
    // Out of reach: it straightens towards it.
    assert_turns(reach([0.0, 900.0]), (90.0, 0.0), "out of reach");
    assert_turns(
        reach([300.0, 0.0]),
        (0.0, 0.0),
        "out of reach, where it points already",
    );

    // Drawn bent the other way, it bends that way — and where its tip is already, it
    // does not move.
    let bent_tip = [100.0, -100.0];
    assert_turns(
        reach_turns(root, elbow, bent_tip, bent_tip),
        (0.0, 0.0),
        "its own tip",
    );
    assert_turns(
        reach_turns(root, elbow, bent_tip, [0.0, -100.0]),
        (-30.0, -30.0),
        "bent to the side it was drawn bent to",
    );

    // And the two turns, played, put the tip there: an upper arm from the shoulder
    // (300, 300), a forearm pinned at the elbow (400, 300), its tip at (500, 300).
    for target in [
        [400.0, 400.0],
        [300.0, 400.0],
        [350.0, 250.0],
        [450.0, 380.0],
    ] {
        let (first, second) = reach_turns([300.0, 300.0], [400.0, 300.0], [500.0, 300.0], target);
        let scene = [
            scene_frame(),
            acting(
                jointed(inside(limb(300.0, 300.0, 100.0, 2), "upper"), 0.0, 0.0),
                &[turn_at(0.0, first)],
            ),
            acting(
                pinned(
                    inside(limb(400.0, 300.0, 100.0, 2), "fore"),
                    0.0,
                    0.0,
                    "upper",
                ),
                &[turn_at(0.0, second)],
            ),
        ];
        let now = scene_motion(scene.iter(), |_| true, 0.0);
        assert_at(
            put(now["fore"].matrix, [500.0, 300.0]),
            target,
            format!("the tip, reaching for {target:?}"),
        );
    }
}

// ---------------------------------------------------------------------------------------
// The engine: a click places a joint
// ---------------------------------------------------------------------------------------

fn joint_of(engine: &DrawEngine, id: &str) -> Option<Joint> {
    element_of(engine, id).joint
}

fn acts_of(engine: &DrawEngine, id: &str) -> Vec<Act> {
    element_of(engine, id).acts.unwrap_or_default()
}

/// Where the points of `element` are in the world.
fn world_points(element: &DrawElement) -> Vec<[f64; 2]> {
    let matrix = draw_engine::scene::motion::element_matrix(element);
    element
        .points
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|point| put(matrix, *point))
        .collect()
}

/// The drawing as it is, less what an edit stamps it with: an undo is a new edit, with
/// stamps of its own (`engine/stamp.rs`), of the same drawing.
fn drawing(engine: &DrawEngine) -> Vec<DrawElement> {
    live(engine)
        .into_iter()
        .map(|mut element| {
            element.version = 0;
            element.version_nonce = 0;
            element.updated = 0.0;
            element
        })
        .collect()
}

fn live(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|element| !element.is_deleted)
        .collect()
}

/// A body that can be clicked anywhere inside it, and an arm lying across its edge.
fn body_and_arm() -> Vec<DrawElement> {
    vec![
        scene_frame(),
        inside(filled(crate_box()), "body"),
        inside(box_at(150.0, 240.0, 100.0, 20.0), "arm"),
    ]
}

#[test]
fn a_click_places_the_joint_of_the_selection_in_its_own_coordinates() {
    let mut engine = engine_with_scene(body_and_arm());
    engine.select(vec!["arm".into()]);
    engine.drain_events();
    let before = drawing(&engine);

    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Set);
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint {
            x: 10.0,
            y: 10.0,
            to: Some("body".into()),
            loose: None,
        }),
        "ten in from its corner, and pinned to the body under it"
    );
    let delta = engine
        .drain_events()
        .scene_delta
        .expect("it syncs like any edit");
    assert_eq!(delta.updated.len(), 1, "the arm and nothing else");
    assert_eq!(joint_of(&engine, "body"), None);
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step of undo");
    engine.redo();
    assert!(joint_of(&engine, "arm").is_some());

    // Away from everything: pinned to nothing.
    assert_eq!(engine.set_joint_at(240.0, 250.0), JointPlaced::Set);
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(90.0, 10.0)));

    // Nothing selected, or only the scene: nothing.
    engine.select(vec![FRAME.into()]);
    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Nothing);
    assert_eq!(joint_of(&engine, FRAME), None, "a frame has no joint");
    engine.select(Vec::new());
    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Nothing);
}

#[test]
fn a_joint_lands_where_it_was_clicked_on_a_turned_thing_and_at_any_zoom() {
    let mut scene = body_and_arm();
    scene[2].angle = std::f64::consts::FRAC_PI_2;
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    // The arm stands upright about its middle, (200, 250). The click is 40 to its left:
    // in the arm's own unturned coordinates that is 40 below its middle, (50, 10).
    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Set);
    let joint = joint_of(&engine, "arm").expect("a joint");
    assert_at([joint.x, joint.y], [50.0, 50.0], "in its own coordinates");
    assert_at(
        joint_in_world(&element_of(&engine, "arm")).expect("a joint"),
        [160.0, 250.0],
        "where it was clicked",
    );

    // Zoomed to 200% and panned: the same place on the board is another pixel.
    engine.set_camera(Camera {
        x: 50.0,
        y: -20.0,
        scale: 2.0,
    });
    assert_eq!(
        engine.set_joint_at(50.0 + 2.0 * 170.0, -20.0 + 2.0 * 240.0),
        JointPlaced::Set
    );
    assert_at(
        joint_in_world(&element_of(&engine, "arm")).expect("a joint"),
        [170.0, 240.0],
        "at 200%",
    );
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").to.as_deref(),
        Some("body")
    );
}

#[test]
fn a_whole_group_gets_one_joint_and_turns_as_one_about_it() {
    let mut a = inside(box_at(100.0, 100.0, 60.0, 60.0), "a");
    let mut b = inside(box_at(200.0, 120.0, 40.0, 80.0), "b");
    b.angle = 0.4;
    a.group_ids = vec!["pair".into()];
    b.group_ids = vec!["pair".into()];
    let mut engine = engine_with_scene(vec![scene_frame(), a, b]);
    engine.select(vec!["a".into(), "b".into()]);
    assert_eq!(engine.set_joint_at(180.0, 300.0), JointPlaced::Set);
    for id in ["a", "b"] {
        assert_at(
            joint_in_world(&element_of(&engine, id)).expect("a joint"),
            [180.0, 300.0],
            format!("{id}: the same place in the world"),
        );
    }
    // The same act on each, and each turns about that one place.
    assert_eq!(engine.add_act(), Some(0));
    let patch = ActPatch {
        over: Some(0.0),
        turn: Some(90.0),
        ..ActPatch::default()
    };
    assert_eq!(engine.set_act(0, patch), Some(0));
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    for id in ["a", "b"] {
        assert_matrix(
            now[id].matrix,
            turned_about([180.0, 300.0], 90.0),
            format!("{id} turns about the group's joint"),
        );
    }
}

#[test]
fn a_joint_is_pinned_to_the_topmost_thing_under_it_that_may_carry_it() {
    let mut sign = inside(filled(box_at(400.0, 100.0, 120.0, 80.0)), "sign");
    sign.bound_text_id = Some("words".into());
    let mut words = inside(text_at(420.0, 130.0, 80.0, 20.0), "words");
    words.container_id = Some("sign".into());
    words.text = Some("Hello".into());
    let mut gone = inside(filled(box_at(600.0, 100.0, 80.0, 80.0)), "gone");
    gone.is_deleted = true;
    let scene = vec![
        scene_frame(),
        inside(filled(crate_box()), "body"),
        // Over the body, and above it in the stack.
        inside(filled(box_at(120.0, 210.0, 40.0, 40.0)), "patch"),
        sign,
        words,
        gone,
        inside(box_at(700.0, 400.0, 100.0, 20.0), "arm"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    let pinned_at = |engine: &mut DrawEngine, x: f64, y: f64| {
        assert_eq!(engine.set_joint_at(x, y), JointPlaced::Set);
        joint_of(engine, "arm").expect("a joint").to
    };
    assert_eq!(
        pinned_at(&mut engine, 130.0, 220.0).as_deref(),
        Some("patch"),
        "topmost"
    );
    assert_eq!(
        pinned_at(&mut engine, 175.0, 255.0).as_deref(),
        Some("body"),
        "beside it"
    );
    assert_eq!(
        pinned_at(&mut engine, 460.0, 140.0).as_deref(),
        Some("sign"),
        "through its label, to the shape"
    );
    assert_eq!(
        pinned_at(&mut engine, 640.0, 140.0),
        None,
        "not to what is deleted"
    );
    // On the scene's own edge, and nothing else: a frame carries nothing.
    assert_eq!(pinned_at(&mut engine, 0.0, 500.0), None, "not to a frame");
    assert_eq!(
        pinned_at(&mut engine, 900.0, 500.0),
        None,
        "nothing under it"
    );

    // Nor to what someone else is holding: it is theirs to move, and may be gone.
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: vec!["patch".into()],
        preview: Vec::new(),
    }]);
    assert_eq!(
        pinned_at(&mut engine, 130.0, 220.0).as_deref(),
        Some("body"),
        "past what a peer holds, to what is under it"
    );
    engine.set_peers(Vec::new());

    // A ring cannot be made: the arm is pinned to the body, and the body's joint — put
    // on the arm — is pinned to nothing. Nor one step removed.
    assert_eq!(
        pinned_at(&mut engine, 175.0, 255.0).as_deref(),
        Some("body")
    );
    engine.select(vec!["patch".into()]);
    assert_eq!(engine.set_joint_at(170.0, 250.0), JointPlaced::Set);
    assert_eq!(
        joint_of(&engine, "patch").expect("a joint").to.as_deref(),
        Some("body")
    );
    engine.select(vec!["body".into()]);
    // (750, 410) is on the arm; (125, 215) on the patch, which is pinned to the body.
    assert_eq!(engine.set_joint_at(701.0, 401.0), JointPlaced::Set);
    assert_eq!(
        joint_of(&engine, "body").expect("a joint").to,
        None,
        "the arm is pinned to it"
    );
    assert!(!engine.pin_to_at(125.0, 215.0), "nor to the patch");
    assert_eq!(joint_of(&engine, "body").expect("a joint").to, None);
}

/// A straight line from (100, 100) to (300, 100).
fn level_line() -> DrawElement {
    let mut line = inside(
        connector(100.0, 100.0, 300.0, 100.0, DrawElementType::Line),
        "arm",
    );
    line.roundness = None;
    line
}

#[test]
fn a_click_near_an_end_of_a_stroke_is_that_end_exactly() {
    let mut engine = engine_with_scene(vec![scene_frame(), level_line()]);
    engine.select(vec!["arm".into()]);
    // 10.8 pixels from its first end: that end, and nothing is cut.
    assert_eq!(engine.set_joint_at(110.0, 104.0), JointPlaced::Set);
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(0.0, 0.0)));
    assert_eq!(engine.set_joint_at(291.0, 95.0), JointPlaced::Set);
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint::at(200.0, 0.0)),
        "its last end"
    );
    assert_eq!(live(&engine).len(), 2, "one line still");

    // The distance is in pixels: at 200% ten units are twenty pixels — too far — and
    // five are ten. At 50% twenty units are ten pixels.
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 2.0,
    });
    assert_eq!(
        engine.set_joint_at(210.0, 200.0),
        JointPlaced::Set,
        "5 units, 10 px"
    );
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(0.0, 0.0)));
    assert_eq!(
        engine.set_joint_at(220.0, 200.0),
        JointPlaced::Cut,
        "10 units, 20 px"
    );
    engine.undo();
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 0.5,
    });
    engine.select(vec!["arm".into()]);
    assert_eq!(
        engine.set_joint_at(60.0, 50.0),
        JointPlaced::Set,
        "20 units, 10 px"
    );
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(0.0, 0.0)));
    assert_eq!(live(&engine).len(), 2);

    // Thirteen pixels from the end at 100%: past the snap, and on the line — a cut.
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
    });
    assert_eq!(engine.set_joint_at(113.0, 100.0), JointPlaced::Cut);
    assert_eq!(live(&engine).len(), 3);
}

/// A freehand arm of eleven points, 20 apart, from (100, 100) to (300, 100), that swings
/// and has an act, in a group.
fn drawn_arm() -> DrawElement {
    let mut arm = acting(
        moving(
            inside(limb(100.0, 100.0, 200.0, 11), "arm"),
            &[Motion::new(MotionKind::Swing)],
        ),
        &[rising(0.0, 40.0)],
    );
    arm.group_ids = vec!["figure".into()];
    arm.stroke_color = "#e03131".into();
    arm.enter = Some(Entrance {
        kind: Some(EnterKind::Pop),
        ..Entrance::default()
    });
    arm
}

/// The other stroke on the board: the piece a cut made.
fn far_piece(engine: &DrawEngine) -> DrawElement {
    live(engine)
        .into_iter()
        .find(|element| element.id != "arm" && element.kind == DrawElementType::Freedraw)
        .expect("a far piece")
}

#[test]
fn a_click_on_the_middle_of_a_stroke_cuts_it_and_pins_the_far_piece() {
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    engine.drain_events();
    let before = drawing(&engine);

    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Cut);
    let root = element_of(&engine, "arm");
    let far = far_piece(&engine);
    assert_eq!(live(&engine).len(), 3, "two strokes where there was one");

    // Together they are the stroke there was: the same points, sharing the one at the cut.
    let near: Vec<[f64; 2]> = (0..=5)
        .map(|i| [100.0 + 20.0 * f64::from(i), 100.0])
        .collect();
    let beyond: Vec<[f64; 2]> = (5..=10)
        .map(|i| [100.0 + 20.0 * f64::from(i), 100.0])
        .collect();
    assert_eq!(world_points(&root), near, "the root piece");
    assert_eq!(world_points(&far), beyond, "the far piece");

    // The root keeps the id, the motions and the acts, and turns from its own root end.
    assert_eq!(root.motion, Some(vec![Motion::new(MotionKind::Swing)]));
    assert_eq!(root.acts, Some(vec![rising(0.0, 40.0)]));
    assert_at(
        joint_in_world(&root).expect("a joint"),
        [100.0, 100.0],
        "its root end",
    );
    assert_eq!(root.joint.as_ref().expect("a joint").to, None);
    // The far piece is new, alike, pinned to the root at the cut, and does nothing yet.
    assert_at(
        joint_in_world(&far).expect("a joint"),
        [200.0, 100.0],
        "the cut",
    );
    assert_eq!(
        far.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    assert_eq!(
        (far.motion.clone(), far.acts.clone(), far.acts_every),
        (None, None, None)
    );
    assert_eq!(far.stroke_color, "#e03131");
    assert_eq!(far.group_ids, vec!["figure".to_string()]);
    assert_eq!(far.frame_id.as_deref(), Some(FRAME));
    assert_eq!(far.enter, root.enter, "the same entrance");
    // Just above it in the stack, and it is what is selected now.
    let order: Vec<String> = live(&engine)
        .into_iter()
        .map(|element| element.id)
        .collect();
    assert_eq!(order, [FRAME.to_string(), "arm".into(), far.id.clone()]);
    assert_eq!(engine.get_selection(), vec![far.id.clone()]);
    let delta = engine.drain_events().scene_delta.expect("it syncs");
    assert_eq!(delta.updated.len(), 2, "the root and the far piece");

    // One step of undo: the stroke as it was, and selected.
    engine.undo();
    assert_eq!(drawing(&engine), before);
    assert_eq!(engine.get_selection(), vec!["arm".to_string()]);
    engine.redo();
    assert_eq!(live(&engine).len(), 3);

    // Clicking along it goes down the chain: the far piece is cut in its turn, and its
    // own far piece is pinned to it.
    engine.select(vec![far.id.clone()]);
    assert_eq!(engine.set_joint_at(250.0, 100.0), JointPlaced::Cut);
    let fore = element_of(&engine, &far.id);
    assert_eq!(world_points(&fore).first(), Some(&[200.0, 100.0]));
    assert_eq!(
        world_points(&fore).last(),
        Some(&[250.0, 100.0]),
        "cut between two points"
    );
    assert_eq!(
        fore.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    assert_at(
        joint_in_world(&fore).expect("a joint"),
        [200.0, 100.0],
        "the elbow stays",
    );
    let hand = live(&engine)
        .into_iter()
        .find(|element| !["arm", FRAME, far.id.as_str()].contains(&element.id.as_str()))
        .expect("a hand");
    assert_eq!(world_points(&hand).first(), Some(&[250.0, 100.0]));
    assert_eq!(world_points(&hand).last(), Some(&[300.0, 100.0]));
    assert_eq!(
        hand.joint.as_ref().expect("a joint").to.as_deref(),
        Some(far.id.as_str())
    );
    assert_at(
        joint_in_world(&hand).expect("a joint"),
        [250.0, 100.0],
        "the wrist",
    );
    assert_eq!(engine.get_selection(), vec![hand.id.clone()]);
}

#[test]
fn the_root_is_the_side_that_touches_something_then_the_side_of_its_joint() {
    // Something at its LAST end: that end is the root, whichever way the pen went.
    let body = inside(filled(box_at(290.0, 60.0, 80.0, 80.0)), "body");
    let mut engine = engine_with_scene(vec![scene_frame(), body.clone(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Cut);
    let root = element_of(&engine, "arm");
    assert_eq!(
        world_points(&root).first(),
        Some(&[200.0, 100.0]),
        "the far half is the root"
    );
    assert_eq!(world_points(&root).last(), Some(&[300.0, 100.0]));
    assert_at(
        joint_in_world(&root).expect("a joint"),
        [300.0, 100.0],
        "its root end",
    );
    assert_eq!(
        root.joint.as_ref().expect("a joint").to.as_deref(),
        Some("body"),
        "and the joint it was just given is pinned to what that end touches"
    );
    let far = far_piece(&engine);
    assert_eq!(world_points(&far).first(), Some(&[100.0, 100.0]));
    assert_at(
        joint_in_world(&far).expect("a joint"),
        [200.0, 100.0],
        "the cut",
    );
    assert_eq!(
        far.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );

    // Something at both ends says nothing: the side of its first point.
    let other = inside(filled(box_at(30.0, 60.0, 80.0, 80.0)), "other");
    let mut engine = engine_with_scene(vec![scene_frame(), body, other, drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Cut);
    assert_eq!(
        world_points(&element_of(&engine, "arm")).first(),
        Some(&[100.0, 100.0])
    );

    // Nothing at either end, and a joint it already has at its last end: that side, and
    // the joint stays where it was.
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(
        engine.set_joint_at(300.0, 100.0),
        JointPlaced::Set,
        "snapped to its end"
    );
    assert_eq!(engine.set_joint_at(180.0, 100.0), JointPlaced::Cut);
    let root = element_of(&engine, "arm");
    assert_eq!(world_points(&root).first(), Some(&[180.0, 100.0]));
    assert_at(
        joint_in_world(&root).expect("a joint"),
        [300.0, 100.0],
        "where it was",
    );
}

#[test]
fn a_turned_stroke_is_cut_where_it_is_drawn() {
    let mut arm = drawn_arm();
    arm.angle = std::f64::consts::FRAC_PI_2;
    // Upright about its middle (200, 100): from (200, 0) down to (200, 200).
    let mut engine = engine_with_scene(vec![scene_frame(), arm]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(200.0, 120.0), JointPlaced::Cut);
    let root = element_of(&engine, "arm");
    let far = far_piece(&engine);
    let near: Vec<[f64; 2]> = (0..=6).map(|i| [200.0, 20.0 * f64::from(i)]).collect();
    let beyond: Vec<[f64; 2]> = (6..=10).map(|i| [200.0, 20.0 * f64::from(i)]).collect();
    for (got, want) in world_points(&root).iter().zip(&near) {
        assert_at(*got, *want, "the root piece, in the world");
    }
    for (got, want) in world_points(&far).iter().zip(&beyond) {
        assert_at(*got, *want, "the far piece, in the world");
    }
    assert_eq!(world_points(&root).len(), 7);
    assert_eq!(world_points(&far).len(), 5);
    assert_at(
        joint_in_world(&far).expect("a joint"),
        [200.0, 120.0],
        "the cut",
    );
    assert_at(
        joint_in_world(&root).expect("a joint"),
        [200.0, 0.0],
        "its root end",
    );
}

#[test]
fn only_one_open_stroke_or_line_is_cut() {
    let cut = |element: DrawElement, x: f64, y: f64| {
        let mut engine = engine_with_scene(vec![scene_frame(), element]);
        engine.select(vec!["arm".into()]);
        let placed = engine.set_joint_at(x, y);
        (placed, live(&engine).len())
    };
    assert_eq!(
        cut(level_line(), 200.0, 100.0),
        (JointPlaced::Cut, 3),
        "a line"
    );
    // An arrow is not.
    let arrow = inside(
        connector(100.0, 100.0, 300.0, 100.0, DrawElementType::Arrow),
        "arm",
    );
    assert_eq!(cut(arrow, 200.0, 100.0), (JointPlaced::Set, 2), "an arrow");
    // A loop is not: it bends by distance from its joint instead.
    let ring = inside(
        stroke(
            100.0,
            100.0,
            &[
                [0.0, 0.0],
                [100.0, 0.0],
                [100.0, 100.0],
                [0.0, 100.0],
                [0.0, 0.0],
            ],
        ),
        "arm",
    );
    assert_eq!(cut(ring, 200.0, 150.0), (JointPlaced::Set, 2), "a loop");
    // Off the line: a joint there, and no cut.
    assert_eq!(
        cut(drawn_arm(), 200.0, 160.0),
        (JointPlaced::Set, 2),
        "off the line"
    );
    // Two things selected: a joint for both.
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        drawn_arm(),
        inside(box_at(400.0, 300.0, 50.0, 50.0), "box"),
    ]);
    engine.select(vec!["arm".into(), "box".into()]);
    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Set);
    assert_eq!(live(&engine).len(), 3);
}

#[test]
fn a_joint_is_taken_off_unpinned_and_made_loose() {
    let mut engine = engine_with_scene(body_and_arm());
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Set);
    engine.drain_events();

    engine.set_loose(Some(120.0));
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").loose,
        Some(120.0)
    );
    engine.set_loose(Some(5000.0));
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").loose,
        Some(1000.0),
        "held to a second"
    );
    // Moving the joint keeps how loose it is while it stays pinned.
    assert_eq!(engine.set_joint_at(170.0, 250.0), JointPlaced::Set);
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").loose,
        Some(1000.0)
    );
    engine.set_loose(None);
    assert_eq!(joint_of(&engine, "arm").expect("a joint").loose, None);
    engine.set_loose(Some(0.0));
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").loose,
        None,
        "nothing is not stored"
    );

    engine.set_loose(Some(260.0));
    engine.unpin();
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint::at(20.0, 10.0)),
        "the joint stays, pinned to nothing and trailing nothing"
    );
    engine.set_loose(Some(120.0));
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").loose,
        None,
        "nothing to trail behind"
    );

    // Pinned again by a click on what should carry it; the joint stays where it is.
    assert!(!engine.pin_to_at(900.0, 500.0), "nothing there");
    assert_eq!(joint_of(&engine, "arm").expect("a joint").to, None);
    assert!(engine.pin_to_at(120.0, 220.0));
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint {
            to: Some("body".into()),
            ..Joint::at(20.0, 10.0)
        })
    );
    // One with no joint is first given one where it was clicked.
    engine.clear_joint();
    assert_eq!(joint_of(&engine, "arm"), None);
    assert!(engine.pin_to_at(160.0, 250.0));
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint {
            to: Some("body".into()),
            ..Joint::at(10.0, 10.0)
        })
    );

    // Taking a joint off leaves what was pinned to it pinned.
    engine.select(vec!["body".into()]);
    assert_eq!(engine.set_joint_at(140.0, 230.0), JointPlaced::Set);
    engine.clear_joint();
    assert_eq!(joint_of(&engine, "body"), None);
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").to.as_deref(),
        Some("body")
    );
    // Each of them was one step: one undo puts the body's joint back.
    engine.undo();
    assert!(joint_of(&engine, "body").is_some());
}

// ---------------------------------------------------------------------------------------
// The engine: acts
// ---------------------------------------------------------------------------------------

#[test]
fn acts_are_added_set_and_removed_each_as_one_step() {
    let scene = vec![
        scene_frame(),
        inside(box_at(0.0, 0.0, 100.0, 80.0), "a"),
        inside(box_at(200.0, 0.0, 100.0, 80.0), "b"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["a".into(), "b".into(), FRAME.into()]);
    engine.drain_events();
    let before = drawing(&engine);

    assert_eq!(
        engine.add_act(),
        Some(0),
        "the first, at 0, with nothing set"
    );
    assert_eq!(acts_of(&engine, "a"), vec![Act::new(0.0)]);
    assert_eq!(acts_of(&engine, "b"), vec![Act::new(0.0)]);
    assert_eq!(
        element_of(&engine, FRAME).acts,
        None,
        "a scene does not act"
    );
    let delta = engine.drain_events().scene_delta.expect("it syncs");
    assert_eq!(delta.updated.len(), 2);
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();

    // The next is 600 ms after the last is done: 0 + 400 + 600.
    assert_eq!(engine.add_act(), Some(1));
    assert_eq!(acts_of(&engine, "a"), vec![Act::new(0.0), Act::new(1000.0)]);

    // Each thing said is set, each not said is left, and what the defaults say is not
    // stored.
    let said = ActPatch {
        turn: Some(40.0),
        dx: Some(12.0),
        scale: Some(1.5),
        seen: Some(false),
        bounce: Some(true),
        ..ActPatch::default()
    };
    assert_eq!(engine.set_act(1, said), Some(1));
    let wanted = Act {
        at: 1000.0,
        over: None,
        turn: Some(40.0),
        dx: Some(12.0),
        dy: None,
        scale: Some(1.5),
        seen: Some(false),
        ease: Some(ActEase::Bounce),
    };
    assert_eq!(acts_of(&engine, "a")[1], wanted);
    assert_eq!(
        acts_of(&engine, "b")[1],
        wanted,
        "a group's members are set alike"
    );
    // One thing said, and every other thing left as it was.
    let slower = ActPatch {
        over: Some(250.0),
        ..ActPatch::default()
    };
    assert_eq!(engine.set_act(1, slower), Some(1));
    assert_eq!(
        acts_of(&engine, "a")[1],
        Act {
            over: Some(250.0),
            ..wanted
        },
        "the rest is left"
    );
    let back = ActPatch {
        over: Some(400.0),
        turn: Some(0.0),
        scale: Some(1.0),
        seen: Some(true),
        bounce: Some(false),
        ..ActPatch::default()
    };
    assert_eq!(engine.set_act(1, back), Some(1));
    assert_eq!(
        acts_of(&engine, "a")[1],
        Act {
            dx: Some(12.0),
            ..Act::new(1000.0)
        },
        "only what it was not told to change"
    );

    // Out of range is held inside it.
    let wild = ActPatch {
        over: Some(1e9),
        turn: Some(-9999.0),
        scale: Some(500.0),
        ..ActPatch::default()
    };
    engine.set_act(1, wild);
    let held = acts_of(&engine, "a")[1];
    assert_eq!(
        (held.over, held.turn, held.scale),
        (Some(60_000.0), Some(-1440.0), Some(20.0))
    );

    // Moved before the first, it IS the first now, and that is the answer.
    let earlier = ActPatch {
        at: Some(-50.0),
        ..ActPatch::default()
    };
    engine.set_act(
        0,
        ActPatch {
            at: Some(300.0),
            ..ActPatch::default()
        },
    );
    assert_eq!(engine.set_act(1, earlier), Some(0), "in order again");
    let acts = acts_of(&engine, "a");
    assert_eq!((acts[0].at, acts[1].at), (0.0, 300.0));
    assert_eq!(acts[0].dx, Some(12.0), "the act that was moved");
    assert_eq!(engine.set_act(7, said), None, "no act there");

    engine.remove_act(0);
    assert_eq!(acts_of(&engine, "a"), vec![Act::new(300.0)]);
    engine.remove_act(5);
    assert_eq!(acts_of(&engine, "a").len(), 1, "no act there: nothing");

    // How often they start over: held between 200 ms and the longest a list can be.
    engine.set_acts_every(Some(2400.0));
    assert_eq!(element_of(&engine, "a").acts_every, Some(2400.0));
    engine.set_acts_every(Some(5.0));
    assert_eq!(element_of(&engine, "b").acts_every, Some(200.0));
    engine.set_acts_every(None);
    assert_eq!(element_of(&engine, "a").acts_every, None);
    engine.set_acts_every(Some(2400.0));
    // The last act gone, there is nothing to start over, and nothing is left written.
    engine.remove_act(0);
    let a = element_of(&engine, "a");
    assert_eq!(
        (a.acts, a.acts_every),
        (None, None),
        "an empty list is absent"
    );
    engine.set_acts_every(Some(2400.0));
    assert_eq!(
        element_of(&engine, "a").acts_every,
        None,
        "nothing to start over"
    );

    // A thing told how often to start over and given nothing to do — a document written
    // elsewhere — is not told again: what is stale is taken off.
    let mut stale = inside(box_at(400.0, 0.0, 100.0, 80.0), "stale");
    stale.acts_every = Some(500.0);
    let mut elsewhere = engine_with_scene(vec![scene_frame(), stale]);
    elsewhere.select(vec!["stale".into()]);
    elsewhere.set_acts_every(Some(1000.0));
    assert_eq!(element_of(&elsewhere, "stale").acts_every, None);

    // No more than eight.
    for index in 0..8 {
        assert_eq!(engine.add_act(), Some(index));
    }
    assert_eq!(engine.add_act(), None, "the ninth");
    assert_eq!(acts_of(&engine, "a").len(), 8);
    engine.clear_acts();
    assert_eq!(element_of(&engine, "a").acts, None);
    engine.undo();
    assert_eq!(acts_of(&engine, "b").len(), 8, "one step");
}

#[test]
fn editing_a_rig_changes_only_the_fields_that_were_set() {
    let mut engine = engine_with_scene(body_and_arm());
    engine.select(vec!["arm".into()]);
    let before: serde_json::Value = serde_json::from_str(&engine.export_json()).expect("the scene");
    engine.set_joint_at(160.0, 250.0);
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            turn: Some(30.0),
            ..ActPatch::default()
        },
    );
    engine.set_acts_every(Some(2000.0));
    engine.set_motion_at(0, Some(MotionKind::Swing), None, None, None, Some(0.5));
    engine.preview_act(Some(0), None);
    let after: serde_json::Value = serde_json::from_str(&engine.export_json()).expect("the scene");
    let elements =
        |scene: &serde_json::Value| scene["elements"].as_array().expect("elements").clone();
    for (was, now) in elements(&before).iter().zip(elements(&after)) {
        let (was, now) = (
            was.as_object().expect("an element"),
            now.as_object().expect("one"),
        );
        let mut changed: Vec<&str> = now
            .iter()
            .filter(|(key, value)| was.get(*key) != Some(value))
            .map(|(key, _)| key.as_str())
            .collect();
        changed.sort_unstable();
        if now["id"] == "arm" {
            assert_eq!(
                changed,
                [
                    "acts",
                    "actsEvery",
                    "joint",
                    "motion",
                    "version",
                    "versionNonce"
                ]
            );
        } else {
            assert!(changed.is_empty(), "{}: {changed:?}", now["id"]);
        }
    }
}

#[test]
fn nothing_of_a_rig_is_edited_while_a_scene_is_played() {
    let mut engine = engine_with_scene(body_and_arm());
    engine.select(vec!["arm".into()]);
    engine.add_act();
    let before = engine.export_json();
    engine.set_playback(FRAME, 60_000.0);
    assert_eq!(engine.set_joint_at(160.0, 250.0), JointPlaced::Nothing);
    assert!(!engine.pin_to_at(160.0, 250.0));
    engine.clear_joint();
    engine.unpin();
    engine.set_loose(Some(100.0));
    assert_eq!(engine.add_act(), None);
    engine.set_act(
        0,
        ActPatch {
            turn: Some(30.0),
            ..ActPatch::default()
        },
    );
    engine.remove_act(0);
    engine.clear_acts();
    engine.set_acts_every(Some(1000.0));
    assert!(!engine.aim_act_at(0, 10.0, 10.0));
    assert!(!engine.reach_act_at(0, 10.0, 10.0));
    engine.set_motion_at(0, Some(MotionKind::Bob), None, None, None, None);
    engine.set_animation(&[Motion::new(MotionKind::Bob)], &[], None);
    engine.preview_act(Some(0), None);
    assert_eq!(engine.previewed_act(), None);
    assert_eq!(engine.export_json(), before);
    engine.clear_playback();
    assert_eq!(engine.export_json(), before);
}

/// An upper arm from the shoulder (300, 300) to the elbow (400, 300), and a forearm
/// pinned to it there that ends at (500, 300): sticks, each jointed where it begins.
fn two_part_arm() -> Vec<DrawElement> {
    vec![
        scene_frame(),
        jointed(inside(limb(300.0, 300.0, 100.0, 2), "upper"), 0.0, 0.0),
        pinned(
            inside(limb(400.0, 300.0, 100.0, 2), "fore"),
            0.0,
            0.0,
            "upper",
        ),
    ]
}

#[test]
fn an_act_is_aimed_at_a_click_about_the_pivot_as_it_is_then() {
    let mut engine = engine_with_scene(two_part_arm());
    engine.select(vec!["upper".into()]);
    assert_eq!(engine.add_act(), Some(0));
    engine.drain_events();
    let before = drawing(&engine);
    // Straight down from the shoulder: a quarter turn.
    assert!(engine.aim_act_at(0, 300.0, 450.0));
    assert_eq!(acts_of(&engine, "upper")[0].turn, Some(90.0));
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();
    // The next pose, behind it: half a turn. And then straight up, which is the short
    // way ON from there — 270, not the 90 back.
    assert_eq!(engine.add_act(), Some(1));
    assert!(engine.aim_act_at(1, 100.0, 300.0));
    assert_eq!(acts_of(&engine, "upper")[1].turn, Some(180.0));
    assert_eq!(engine.add_act(), Some(2));
    assert!(engine.aim_act_at(2, 300.0, 100.0));
    assert_eq!(acts_of(&engine, "upper")[2].turn, Some(270.0));
    assert!(!engine.aim_act_at(9, 300.0, 100.0), "no act there");

    // The forearm, once the upper arm hangs down: its elbow is at (300, 400) then, and
    // it is aimed from there.
    let mut engine = engine_with_scene(two_part_arm());
    engine.select(vec!["upper".into()]);
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            over: Some(0.0),
            turn: Some(90.0),
            ..ActPatch::default()
        },
    );
    engine.select(vec!["fore".into()]);
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            at: Some(1000.0),
            ..ActPatch::default()
        },
    );
    // To the right of where the elbow will be.
    assert!(engine.aim_act_at(0, 460.0, 400.0));
    let turn = acts_of(&engine, "fore")[0].turn.expect("a turn");
    assert_near(turn, -90.0, "back level, on an arm that hangs");
    // And played, it points there: its tip, 100 from the elbow, is at (400, 400).
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_at(
        put(now["fore"].matrix, [500.0, 300.0]),
        [400.0, 400.0],
        "the tip",
    );
}

#[test]
fn a_two_part_limb_reaches_for_a_click() {
    let mut engine = engine_with_scene(two_part_arm());
    engine.select(vec!["fore".into()]);
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            at: Some(500.0),
            over: Some(250.0),
            ..ActPatch::default()
        },
    );
    engine.drain_events();
    let before = drawing(&engine);

    // A hundred straight down from the shoulder: the upper arm 30 degrees, the forearm
    // 120 on from it.
    assert!(engine.reach_act_at(0, 300.0, 400.0));
    let fore = acts_of(&engine, "fore");
    let upper = acts_of(&engine, "upper");
    assert_eq!(upper.len(), 1, "an act was made on what it is pinned to");
    assert_eq!(
        (upper[0].at, upper[0].over),
        (500.0, Some(250.0)),
        "at the same time, as long"
    );
    assert_near(upper[0].turn.expect("a turn"), 30.0, "the upper arm");
    assert_near(fore[0].turn.expect("a turn"), 120.0, "the forearm");
    let delta = engine.drain_events().scene_delta.expect("it syncs");
    assert_eq!(delta.updated.len(), 2);
    // Played, the tip is on the click.
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_at(
        put(now["fore"].matrix, [500.0, 300.0]),
        [300.0, 400.0],
        "the tip",
    );
    // One step of undo for the two of them.
    engine.undo();
    assert_eq!(drawing(&engine), before);
    engine.redo();

    // Again, somewhere else: the act the upper arm has at that time is the one set.
    assert!(engine.reach_act_at(0, 400.0, 400.0));
    let upper = acts_of(&engine, "upper");
    assert_eq!(upper.len(), 1, "no second act");
    assert_near(upper[0].turn.unwrap_or(0.0), 0.0, "the upper arm stays");
    assert_near(
        acts_of(&engine, "fore")[0].turn.expect("a turn"),
        90.0,
        "a right angle",
    );

    // Not pinned to a thing with a joint: nothing, and nothing changed.
    let facts = engine.selection_style().enter.expect("a stroke");
    assert_eq!(
        serde_json::to_value(&facts).expect("facts")["joint"]["canReach"],
        serde_json::json!(true)
    );
    engine.select(vec!["upper".into()]);
    let before = drawing(&engine);
    assert!(!engine.reach_act_at(0, 400.0, 400.0), "pinned to nothing");
    assert_eq!(drawing(&engine), before);
    engine.clear_joint();
    engine.select(vec!["fore".into()]);
    let before = drawing(&engine);
    assert!(
        !engine.reach_act_at(0, 400.0, 400.0),
        "what it is pinned to has no joint"
    );
    assert_eq!(drawing(&engine), before);
    let facts = engine.selection_style().enter.expect("a stroke");
    assert_eq!(
        serde_json::to_value(&facts).expect("facts")["joint"]["canReach"],
        serde_json::json!(false)
    );
}

#[test]
fn a_pose_is_previewed_at_rest_and_writes_nothing() {
    let mut scene = two_part_arm();
    scene[1] = acting(scene[1].clone(), &[turn_at(0.0, 90.0)]);
    scene[2] = moving(
        acting(
            scene[2].clone(),
            &[rising(1000.0, -90.0), rising(3000.0, 45.0)],
        ),
        &[Motion::new(MotionKind::Bob)],
    );
    // Pinned to the forearm, with nothing of its own; and a thing that has nothing to do
    // with any of it.
    scene.push(pinned(
        inside(box_at(490.0, 290.0, 20.0, 20.0), "hand"),
        10.0,
        10.0,
        "fore",
    ));
    scene.push(acting(
        inside(box_at(700.0, 100.0, 50.0, 50.0), "other"),
        &[turn_at(0.0, 30.0)],
    ));
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["fore".into()]);
    engine.drain_events();
    let before = engine.export_json();
    assert!(engine.motions_now().is_empty(), "at rest nothing moves");

    engine.preview_act(Some(0), None);
    assert_eq!(engine.previewed_act(), Some(0));
    let pose = engine.motions_now();
    let hangs = turned_about([300.0, 300.0], 90.0);
    let level = times(hangs, turned_about([400.0, 300.0], -90.0));
    let mut posed: Vec<&str> = pose.keys().map(String::as_str).collect();
    posed.sort_unstable();
    assert_eq!(
        posed,
        ["fore", "hand", "upper"],
        "its rig, and nothing else"
    );
    assert_matrix(
        pose["upper"].matrix,
        hangs,
        "what it is pinned to, as its acts have it",
    );
    assert_matrix(pose["fore"].matrix, level, "its own act, done — and no bob");
    assert_matrix(pose["hand"].matrix, level, "and what is pinned to it");
    assert_eq!(
        engine.paint_view().motion,
        pose,
        "the painter is handed the same"
    );
    // The second act, done.
    engine.preview_act(Some(1), None);
    assert_matrix(
        engine.motions_now()["fore"].matrix,
        times(hangs, turned_about([400.0, 300.0], 45.0)),
        "the act after it",
    );
    // A value being tried is shown in place of what the act says, and written nowhere.
    let tried = ActPatch {
        turn: Some(10.0),
        ..ActPatch::default()
    };
    engine.preview_act(Some(1), Some(tried));
    assert_matrix(
        engine.motions_now()["fore"].matrix,
        times(hangs, turned_about([400.0, 300.0], 10.0)),
        "a draft",
    );
    assert_eq!(acts_of(&engine, "fore")[1].turn, Some(45.0), "not written");

    // A way of looking: no element changed, no event, no step of undo.
    assert_eq!(engine.export_json(), before);
    assert!(engine.drain_events().scene_delta.is_none());
    engine.undo();
    assert_eq!(engine.export_json(), before, "nor is it a step of undo");
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(
        engine.export_view(&frame).motion.is_empty(),
        "an export is the drawing"
    );

    // Put back.
    engine.preview_act(None, None);
    assert!(engine.motions_now().is_empty());
    assert!(engine.paint_view().motion.is_empty());
    // An act that is not there shows nothing.
    engine.preview_act(Some(6), None);
    assert!(engine.motions_now().is_empty());

    // An edit ends it; so does another selection; so does a scene being played.
    engine.preview_act(Some(0), None);
    engine.set_act(
        0,
        ActPatch {
            turn: Some(-80.0),
            ..ActPatch::default()
        },
    );
    assert_eq!(engine.previewed_act(), None, "an edit");
    engine.preview_act(Some(0), None);
    engine.select(vec!["upper".into()]);
    assert_eq!(engine.previewed_act(), None, "another selection");
    engine.preview_act(Some(0), None);
    assert!(!engine.motions_now().is_empty());
    engine.set_playback(FRAME, 0.0);
    assert_eq!(engine.previewed_act(), None, "the show");
    engine.clear_playback();
    assert!(engine.motions_now().is_empty());
}

// ---------------------------------------------------------------------------------------
// The engine: every motion, a preset, and what the panel reads
// ---------------------------------------------------------------------------------------

fn motions_of(engine: &DrawEngine, id: &str) -> Vec<Motion> {
    element_of(engine, id).motion.unwrap_or_default()
}

#[test]
fn each_of_three_motions_is_set_by_its_place() {
    let mut engine = engine_with_scene(body_and_arm());
    engine.select(vec!["arm".into()]);
    engine.drain_events();
    let before = drawing(&engine);
    // Its place equal to how many it has adds one.
    engine.set_motion_at(0, Some(MotionKind::Swing), None, None, None, None);
    assert_eq!(
        motions_of(&engine, "arm"),
        vec![Motion::new(MotionKind::Swing)]
    );
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();
    engine.set_motion_at(
        1,
        Some(MotionKind::Bob),
        Some(EnterSpeed::Fast),
        Some(MotionAmount::Small),
        None,
        Some(0.5),
    );
    let bob = Motion {
        kind: MotionKind::Bob,
        speed: Some(EnterSpeed::Fast),
        amount: Some(MotionAmount::Small),
        together: None,
        offset: Some(0.5),
    };
    assert_eq!(
        motions_of(&engine, "arm"),
        vec![Motion::new(MotionKind::Swing), bob]
    );
    // Past the end: nothing.
    engine.set_motion_at(3, Some(MotionKind::Spin), None, None, None, None);
    engine.set_motion_at(5, Some(MotionKind::Spin), None, None, None, None);
    assert_eq!(motions_of(&engine, "arm").len(), 2);
    // One that is there: what is said is set, what is not is left — its beat too.
    engine.set_motion_at(
        1,
        Some(MotionKind::Drift),
        None,
        Some(MotionAmount::Big),
        None,
        None,
    );
    assert_eq!(
        motions_of(&engine, "arm")[1],
        Motion {
            kind: MotionKind::Drift,
            amount: Some(MotionAmount::Big),
            ..bob
        }
    );
    // A beat of nothing takes it off; a default is not stored.
    engine.set_motion_at(
        1,
        Some(MotionKind::Drift),
        Some(EnterSpeed::Normal),
        Some(MotionAmount::Normal),
        None,
        Some(0.0),
    );
    assert_eq!(
        motions_of(&engine, "arm")[1],
        Motion::new(MotionKind::Drift)
    );
    engine.set_motion_at(2, Some(MotionKind::Blink), None, None, None, None);
    assert_eq!(motions_of(&engine, "arm").len(), 3);
    engine.set_motion_at(3, Some(MotionKind::Talk), None, None, None, None);
    assert_eq!(motions_of(&engine, "arm").len(), 3, "no fourth");
    // No kind takes that one away, and the rest close up.
    engine.set_motion_at(0, None, None, None, None, None);
    assert_eq!(
        motions_of(&engine, "arm"),
        vec![
            Motion::new(MotionKind::Drift),
            Motion::new(MotionKind::Blink)
        ]
    );
    engine.set_motion_at(1, None, None, None, None, None);
    engine.set_motion_at(0, None, None, None, None, None);
    assert_eq!(
        element_of(&engine, "arm").motion,
        None,
        "none left is absent"
    );
}

#[test]
fn a_preset_replaces_the_motions_and_the_acts_in_one_step() {
    let mut scene = body_and_arm();
    scene[2] = moving(
        acting(scene[2].clone(), &[rising(0.0, 10.0)]),
        &[Motion::new(MotionKind::Bob)],
    );
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into(), "body".into()]);
    engine.drain_events();
    let before = drawing(&engine);

    // A wave: it rises 70 degrees and stays up, with a small fast swing.
    let swing = Motion {
        kind: MotionKind::Swing,
        speed: Some(EnterSpeed::Fast),
        amount: Some(MotionAmount::Small),
        together: None,
        offset: None,
    };
    engine.set_animation(
        &[swing],
        &[rising(600.0, -70.0), Act::new(0.0)],
        Some(2400.0),
    );
    for id in ["arm", "body"] {
        let element = element_of(&engine, id);
        assert_eq!(element.motion, Some(vec![swing]), "{id}");
        assert_eq!(
            element.acts,
            Some(vec![Act::new(0.0), rising(600.0, -70.0)]),
            "{id}: in order"
        );
        assert_eq!(element.acts_every, Some(2400.0));
    }
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();

    // Held to what each may be: three motions, eight acts, every value in range, and
    // what the defaults say left out.
    let many_motions = [Motion::new(MotionKind::Bob); 5];
    let many_acts: Vec<Act> = (0..12)
        .map(|index| Act {
            turn: Some(9000.0),
            over: Some(400.0),
            ..Act::new(f64::from(index) * 100.0)
        })
        .collect();
    engine.set_animation(&many_motions, &many_acts, Some(1.0));
    let arm = element_of(&engine, "arm");
    assert_eq!(arm.motion.as_ref().map(Vec::len), Some(3));
    let acts = arm.acts.expect("acts");
    assert_eq!(acts.len(), 8);
    assert_eq!(acts[7], rising(700.0, 1440.0));
    assert_eq!(arm.acts_every, Some(200.0));

    // Still: everything goes, and nothing is left written.
    engine.set_animation(&[], &[], Some(2400.0));
    let arm = element_of(&engine, "arm");
    assert_eq!((arm.motion, arm.acts, arm.acts_every), (None, None, None));
}

#[test]
fn the_panel_reads_the_rig_of_the_selection() {
    let mut scene = body_and_arm();
    scene.push(inside(box_at(600.0, 300.0, 50.0, 50.0), "other"));
    let mut engine = engine_with_scene(scene);
    let facts = |engine: &DrawEngine| {
        serde_json::to_value(
            engine
                .selection_style()
                .enter
                .expect("something that can enter"),
        )
        .expect("facts")
    };
    engine.select(vec!["arm".into()]);
    let plain = facts(&engine);
    assert_eq!(plain["joint"], serde_json::Value::Null, "no joint");
    assert_eq!(plain["acts"], serde_json::json!([]));
    assert_eq!(plain["actsEvery"], serde_json::Value::Null);
    assert_eq!(plain["motions"], serde_json::json!([]));
    // What was there before is still there.
    assert_eq!(plain["motion"], serde_json::Value::Null);
    assert_eq!(plain["motionMixed"], serde_json::json!(false));

    engine.set_joint_at(160.0, 250.0);
    engine.set_loose(Some(120.0));
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            turn: Some(40.0),
            ..ActPatch::default()
        },
    );
    engine.set_acts_every(Some(2400.0));
    engine.set_motion_at(0, Some(MotionKind::Swing), None, None, None, None);
    engine.set_motion_at(1, Some(MotionKind::Blink), None, None, None, Some(0.5));
    let rigged = facts(&engine);
    assert_eq!(
        rigged["joint"],
        serde_json::json!({ "to": "body", "toKind": "rectangle", "loose": 120.0, "canReach": false })
    );
    assert_eq!(
        rigged["acts"],
        serde_json::json!([{ "at": 0.0, "turn": 40.0 }])
    );
    assert_eq!(rigged["actsEvery"], serde_json::json!(2400.0));
    assert_eq!(
        rigged["motions"],
        serde_json::json!([{ "kind": "swing" }, { "kind": "blink", "offset": 0.5 }])
    );

    // With something that has none of it, each reads as mixed.
    engine.select(vec!["arm".into(), "other".into()]);
    let mixed = facts(&engine);
    for key in ["joint", "acts", "actsEvery", "motions"] {
        assert_eq!(mixed[key], serde_json::json!("mixed"), "{key}");
    }

    // What it is pinned to is deleted: it reads as pinned to nothing, the element is not
    // edited, and it is pinned again when that comes back.
    engine.select(vec!["body".into()]);
    engine.delete_selection();
    engine.select(vec!["arm".into()]);
    assert_eq!(
        facts(&engine)["joint"],
        serde_json::json!({ "to": null, "toKind": null, "loose": 0.0, "canReach": false })
    );
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").to.as_deref(),
        Some("body"),
        "the pinned thing is not edited"
    );
    engine.undo();
    engine.select(vec!["arm".into()]);
    assert_eq!(facts(&engine)["joint"]["to"], serde_json::json!("body"));
}

// ---------------------------------------------------------------------------------------
// Copies
// ---------------------------------------------------------------------------------------

#[test]
fn a_copy_is_pinned_to_the_copy_of_what_it_was_pinned_to() {
    let (body, head) = body_and_head();
    let hat = pinned(
        inside(box_at(130.0, 130.0, 20.0, 20.0), "hat"),
        10.0,
        20.0,
        "head",
    );
    let scene = vec![scene_frame(), body, head, hat];

    // The head and its hat, duplicated: the new hat is pinned to the new head, and the
    // new head — whose body was not copied — still to the body that is there.
    let mut engine = engine_with_scene(scene.clone());
    engine.select(vec!["head".into(), "hat".into()]);
    engine.duplicate_selection(300.0, 0.0);
    let copies: Vec<DrawElement> = engine
        .get_selection()
        .iter()
        .map(|id| element_of(&engine, id))
        .collect();
    assert_eq!(copies.len(), 2);
    let new_head = copies
        .iter()
        .find(|copy| copy.width == 40.0)
        .expect("a head");
    let new_hat = copies
        .iter()
        .find(|copy| copy.width == 20.0)
        .expect("a hat");
    assert_eq!(
        new_hat.joint.as_ref().expect("a joint").to.as_deref(),
        Some(new_head.id.as_str()),
        "inside what was copied: to the copy"
    );
    assert_eq!(
        new_head.joint.as_ref().expect("a joint").to.as_deref(),
        Some("body"),
        "outside it, and there: kept"
    );
    assert_eq!(
        joint_of(&engine, "hat").expect("a joint").to.as_deref(),
        Some("head"),
        "the originals are as they were"
    );

    // Copied and pasted onto the same board: the same.
    let mut engine = engine_with_scene(scene.clone());
    engine.select(vec!["head".into(), "hat".into()]);
    let copied = engine.copy_selection().expect("something to copy");
    assert!(engine.paste_json(Some(&copied), None));
    let pasted: Vec<DrawElement> = engine
        .get_selection()
        .iter()
        .map(|id| element_of(&engine, id))
        .collect();
    let new_head = pasted
        .iter()
        .find(|copy| copy.width == 40.0)
        .expect("a head");
    let new_hat = pasted
        .iter()
        .find(|copy| copy.width == 20.0)
        .expect("a hat");
    assert_eq!(
        new_hat.joint.as_ref().expect("a joint").to.as_deref(),
        Some(new_head.id.as_str())
    );
    assert_eq!(
        new_head.joint.as_ref().expect("a joint").to.as_deref(),
        Some("body")
    );

    // Pasted onto a board that has no such body: the head is pinned to nothing, and its
    // joint stays; the hat is still pinned to the head.
    let mut elsewhere = engine_with_scene(vec![scene_frame()]);
    assert!(elsewhere.paste_json(Some(&copied), None));
    let pasted: Vec<DrawElement> = elsewhere
        .get_selection()
        .iter()
        .map(|id| element_of(&elsewhere, id))
        .collect();
    let new_head = pasted
        .iter()
        .find(|copy| copy.width == 40.0)
        .expect("a head");
    let new_hat = pasted
        .iter()
        .find(|copy| copy.width == 20.0)
        .expect("a hat");
    assert_eq!(
        new_head.joint,
        Some(Joint::at(20.0, 40.0)),
        "let go, joint kept"
    );
    assert_eq!(
        new_hat.joint.as_ref().expect("a joint").to.as_deref(),
        Some(new_head.id.as_str())
    );

    // Inserted as a drawing made elsewhere: the same rule.
    let mut library = engine_with_scene(vec![scene_frame()]);
    assert!(library.insert_json(&copied, None));
    let inserted = live(&library);
    let new_head = inserted
        .iter()
        .find(|copy| copy.width == 40.0)
        .expect("a head");
    let new_hat = inserted
        .iter()
        .find(|copy| copy.width == 20.0)
        .expect("a hat");
    assert_eq!(new_head.joint.as_ref().expect("a joint").to, None);
    assert_eq!(
        new_hat.joint.as_ref().expect("a joint").to.as_deref(),
        Some(new_head.id.as_str())
    );
}
