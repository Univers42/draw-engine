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
fn a_group_that_moves_as_one_turns_about_a_joint_only_when_the_whole_group_was_given_one() {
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
    // The hat's joint is (130, 150) in the world: the neck. The head has none, so the
    // group has none — a figure whose legs were given hips does not dance about a hip —
    // and sways about the middle of the bottom of its box, (130, 160).
    let scene = [scene_frame(), head.clone(), hat.clone()];
    let now = scene_motion(scene.iter(), |_| true, 600.0);
    for id in ["head", "hat"] {
        assert_matrix(
            now[id].matrix,
            turned_about([130.0, 160.0], 6.0),
            format!("{id}: one member's joint is not the group's"),
        );
    }

    // The head given a joint somewhere else, its own middle: still not one joint.
    let scene = [
        scene_frame(),
        jointed(head.clone(), 30.0, 30.0),
        hat.clone(),
    ];
    let now = scene_motion(scene.iter(), |_| true, 600.0);
    assert_matrix(
        now["hat"].matrix,
        turned_about([130.0, 160.0], 6.0),
        "two joints in two places are not the group's",
    );

    // The whole group given one — the same place in the world on each, as a joint put
    // on a group is written, give or take what a resize rounds: about the neck.
    let scene = [scene_frame(), jointed(head, 30.2, 50.0), hat];
    let now = scene_motion(scene.iter(), |_| true, 600.0);
    for id in ["head", "hat"] {
        assert_matrix(
            now[id].matrix,
            turned_about([130.2, 150.0], 6.0),
            format!("{id} turns with the group about the neck"),
        );
    }
}

#[test]
fn the_joints_of_a_group_are_one_joint_within_half_a_unit_at_any_depth() {
    assert_eq!(draw_engine::scene::motion::SAME_JOINT_UNITS, 0.5);
    let as_one = Motion {
        together: Some(true),
        ..Motion::new(MotionKind::Sway)
    };
    // The hat's joint is (130, 150) in the world; the head's is `apart` to its right.
    let pair = |apart: f64, depth: Option<f64>| {
        let mut head = jointed(
            moving(inside(box_at(100.0, 100.0, 60.0, 60.0), "head"), &[as_one]),
            30.0 + apart,
            50.0,
        );
        let mut hat = jointed(
            moving(inside(box_at(110.0, 60.0, 40.0, 40.0), "hat"), &[as_one]),
            20.0,
            90.0,
        );
        for part in [&mut head, &mut hat] {
            part.group_ids = vec!["face".into()];
            part.size_scale = depth;
        }
        [scene_frame(), head, hat]
    };
    // About the first member's joint when they are one, and about the middle of the
    // bottom of the group's box, (130, 160), when they are two.
    let about = |apart: f64, depth: Option<f64>| {
        let scene = pair(apart, depth);
        scene_motion(scene.iter(), |_| true, 600.0)["hat"].matrix
    };
    assert_matrix(
        about(0.4, None),
        turned_about([130.4, 150.0], 6.0),
        "0.4 apart: one joint",
    );
    assert_matrix(
        about(0.6, None),
        turned_about([130.0, 160.0], 6.0),
        "0.6 apart: two joints, and the group has none",
    );
    // Made a hundred times as big, a unit is a hundred times as long: half of one is 50.
    assert_matrix(
        about(40.0, Some(100.0)),
        turned_about([170.0, 150.0], 6.0),
        "40 apart at a depth of 100: one joint",
    );
    assert_matrix(
        about(60.0, Some(100.0)),
        turned_about([130.0, 160.0], 6.0),
        "60 apart at a depth of 100: two",
    );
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

    // A pin that leaves the group and comes back: the body and the hand are the group,
    // a prop in no group is pinned to the body, and the hand is pinned to the prop. The
    // group's bob reaches the hand through the prop — once.
    let scene = [
        scene_frame(),
        grouped(body.clone(), "bird"),
        grouped(
            pinned(
                inside(box_at(300.0, 200.0, 20.0, 20.0), "hand"),
                0.0,
                10.0,
                "prop",
            ),
            "bird",
        ),
        pinned(
            inside(box_at(180.0, 220.0, 120.0, 10.0), "prop"),
            0.0,
            5.0,
            "body",
        ),
    ];
    let now = scene_motion(scene.iter(), |_| true, 350.0);
    assert_matrix(now["body"].matrix, shifted(0.0, -6.0), "the body");
    assert_matrix(
        now["prop"].matrix,
        shifted(0.0, -6.0),
        "the prop it carries",
    );
    assert_matrix(
        now["hand"].matrix,
        shifted(0.0, -6.0),
        "the hand, through the prop: the group's motion once, not twice",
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
    // 10.8 pixels from its first end: that end, and nothing is cut. A line can be cut
    // further along, and the answer says the joint is on an end of one.
    assert_eq!(engine.set_joint_at(110.0, 104.0), JointPlaced::End);
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(0.0, 0.0)));
    assert_eq!(engine.set_joint_at(291.0, 95.0), JointPlaced::End);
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
        JointPlaced::End,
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
        JointPlaced::End,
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

#[test]
fn a_joint_on_an_end_says_so_only_of_a_stroke_that_can_be_cut() {
    let placed = |element: DrawElement, x: f64, y: f64| {
        let mut engine = engine_with_scene(vec![scene_frame(), element]);
        engine.select(vec!["arm".into()]);
        (engine.set_joint_at(x, y), joint_of(&engine, "arm"))
    };
    let on_first = Some(Joint::at(0.0, 0.0));
    assert_eq!(
        placed(drawn_arm(), 103.0, 100.0),
        (JointPlaced::End, on_first.clone()),
        "a stroke drawn by hand: the shoulder, with an elbow to come"
    );
    // Put again where it already is: still on an end.
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(100.0, 100.0), JointPlaced::End);
    assert_eq!(
        engine.set_joint_at(100.0, 100.0),
        JointPlaced::End,
        "already there"
    );
    // An arrow snaps to its end and is never cut: a joint, and no more to come.
    let arrow = inside(
        connector(100.0, 100.0, 300.0, 100.0, DrawElementType::Arrow),
        "arm",
    );
    assert_eq!(
        placed(arrow, 103.0, 100.0),
        (JointPlaced::Set, on_first.clone()),
        "an arrow"
    );
    // A loop is not cut either.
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
    assert_eq!(placed(ring, 103.0, 100.0).0, JointPlaced::Set, "a loop");
    // Off the line and away from both ends: a joint there, on no end.
    assert_eq!(
        placed(drawn_arm(), 200.0, 160.0).0,
        JointPlaced::Set,
        "off the line"
    );
    // Two things selected: the snap is for one stroke alone.
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        drawn_arm(),
        inside(box_at(400.0, 300.0, 50.0, 50.0), "box"),
    ]);
    engine.select(vec!["arm".into(), "box".into()]);
    assert_eq!(engine.set_joint_at(100.0, 100.0), JointPlaced::Set);
    assert_eq!(JointPlaced::End.word(), Some("end"));
    assert!(JointPlaced::End.placed());
}

#[test]
fn the_next_joint_along_a_stroke_cuts_it_and_a_click_off_it_changes_nothing() {
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    // The shoulder first, as a person does.
    assert_eq!(engine.set_joint_at(100.0, 100.0), JointPlaced::End);
    let jointed = drawing(&engine);

    // Off the line, and within the snap of either end: no cut, no joint moved, no step.
    for (x, y, why) in [
        (200.0, 160.0, "off the line"),
        (105.0, 100.0, "on its first end"),
        (295.0, 100.0, "on its last end"),
        (700.0, 500.0, "on bare paper"),
    ] {
        assert!(!engine.cut_joint_at(x, y), "{why}");
        assert_eq!(drawing(&engine), jointed, "{why}: nothing changed");
        assert_eq!(engine.get_selection(), vec!["arm".to_string()], "{why}");
    }

    // On the line: the elbow. The far piece is pinned to the arm and selected; the
    // shoulder is where it was put.
    assert!(engine.cut_joint_at(200.0, 104.0), "the elbow");
    let fore = far_piece(&engine);
    assert_eq!(engine.get_selection(), vec![fore.id.clone()]);
    assert_eq!(
        fore.joint.as_ref().and_then(|joint| joint.to.as_deref()),
        Some("arm")
    );
    assert_at(
        joint_in_world(&fore).expect("a joint"),
        [200.0, 100.0],
        "at the cut",
    );
    assert_eq!(
        joint_of(&engine, "arm"),
        Some(Joint::at(0.0, 0.0)),
        "the shoulder"
    );

    // Further along: the wrist, on the far piece.
    assert!(engine.cut_joint_at(250.0, 100.0), "the wrist");
    let hand_id = engine.get_selection()[0].clone();
    let hand = element_of(&engine, &hand_id);
    assert_eq!(
        hand.joint.as_ref().and_then(|joint| joint.to.clone()),
        Some(fore.id.clone()),
        "pinned to the piece before it"
    );
    assert_eq!(live(&engine).len(), 4, "the frame and three pieces");
    let three = drawing(&engine);

    // The click that ends it, wherever it lands, is not a joint: `set_joint_at` there
    // would carry the wrist off to the paper and unpin it.
    assert!(!engine.cut_joint_at(700.0, 500.0), "a click away");
    assert_eq!(drawing(&engine), three, "the wrist is where it was cut");

    // Each cut was one step, and the misses none.
    engine.undo();
    assert_eq!(live(&engine).len(), 3, "the wrist undone");
    engine.undo();
    assert_eq!(live(&engine).len(), 2, "the elbow undone");
    assert_eq!(drawing(&engine), jointed);

    // Nothing while a scene is played.
    engine.select(vec!["arm".into()]);
    engine.set_playback(FRAME, 5_000.0);
    assert!(!engine.cut_joint_at(200.0, 100.0), "playing");
    engine.clear_playback();
    assert_eq!(live(&engine).len(), 2);

    // Only one open stroke or line: not an arrow, not a box, not two things.
    let arrow = inside(
        connector(100.0, 100.0, 300.0, 100.0, DrawElementType::Arrow),
        "arm",
    );
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        arrow,
        inside(box_at(400.0, 300.0, 50.0, 50.0), "box"),
        inside(limb(100.0, 400.0, 200.0, 11), "leg"),
    ]);
    engine.select(vec!["arm".into()]);
    assert!(!engine.cut_joint_at(200.0, 100.0), "an arrow");
    engine.select(vec!["box".into()]);
    assert!(!engine.cut_joint_at(425.0, 300.0), "a box");
    engine.select(vec!["leg".into(), "box".into()]);
    assert!(!engine.cut_joint_at(200.0, 400.0), "two things");
    assert_eq!(live(&engine).len(), 4);
    engine.select(vec!["leg".into()]);
    assert!(engine.cut_joint_at(200.0, 400.0), "the stroke alone");
}

#[test]
fn the_panel_reads_whether_a_click_on_the_selection_would_cut_it() {
    let arrow = inside(
        connector(100.0, 300.0, 300.0, 300.0, DrawElementType::Arrow),
        "arrow",
    );
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        drawn_arm(),
        arrow,
        inside(box_at(400.0, 300.0, 50.0, 50.0), "box"),
        inside(ring("loop", 600.0, 400.0, None), "loop"),
    ]);
    let can_cut = |engine: &DrawEngine| {
        serde_json::to_value(engine.selection_style().enter.expect("it can enter")).expect("facts")
            ["canCut"]
            .clone()
    };
    for (ids, want, why) in [
        (vec!["arm"], true, "an open stroke"),
        (vec!["arrow"], false, "an arrow"),
        (vec!["box"], false, "a box"),
        (vec!["loop"], false, "a loop"),
        (vec!["arm", "box"], false, "two things"),
    ] {
        engine.select(ids.into_iter().map(String::from).collect());
        assert_eq!(can_cut(&engine), serde_json::json!(want), "{why}");
    }
    // The far piece of a cut can be cut again.
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Cut);
    assert_eq!(can_cut(&engine), serde_json::json!(true), "the far piece");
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
fn the_root_is_the_side_its_joint_is_on_and_with_none_the_side_that_touches_something() {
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
        JointPlaced::End,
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

    // The shoulder is clicked first, on an end that touches nothing — and the HAND end
    // rests on a ball. The person has said where the root is: the shoulder's side is
    // the root, whatever the other end touches.
    let ball = inside(filled(box_at(280.0, 80.0, 40.0, 40.0)), "ball");
    let mut engine = engine_with_scene(vec![scene_frame(), ball, drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(102.0, 100.0), JointPlaced::End);
    assert_eq!(joint_of(&engine, "arm"), Some(Joint::at(0.0, 0.0)));
    assert!(engine.cut_joint_at(200.0, 100.0));
    let root = element_of(&engine, "arm");
    assert_eq!(
        (world_points(&root).first(), world_points(&root).last()),
        (Some(&[100.0, 100.0]), Some(&[200.0, 100.0])),
        "the shoulder half kept the id"
    );
    assert_at(
        joint_in_world(&root).expect("a joint"),
        [100.0, 100.0],
        "its joint is on itself, where it was put",
    );
    let far = far_piece(&engine);
    assert_eq!(world_points(&far).last(), Some(&[300.0, 100.0]));
    assert_at(
        joint_in_world(&far).expect("a joint"),
        [200.0, 100.0],
        "the hand half turns about the elbow",
    );
    assert_eq!(
        far.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    assert_eq!(engine.get_selection(), vec![far.id.clone()]);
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
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        Some(0.5),
        None,
        None,
    );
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
    engine.set_motion_at(0, Some(MotionKind::Bob), None, None, None, None, None, None);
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
        *engine.paint_view().motion,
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
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        None,
        None,
    );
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
        None,
        None,
    );
    let bob = Motion {
        kind: MotionKind::Bob,
        speed: Some(EnterSpeed::Fast),
        amount: Some(MotionAmount::Small),
        together: None,
        offset: Some(0.5),
        ..Motion::new(MotionKind::Bob)
    };
    assert_eq!(
        motions_of(&engine, "arm"),
        vec![Motion::new(MotionKind::Swing), bob]
    );
    // Past the end: nothing.
    engine.set_motion_at(
        3,
        Some(MotionKind::Spin),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    engine.set_motion_at(
        5,
        Some(MotionKind::Spin),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(motions_of(&engine, "arm").len(), 2);
    // One that is there: what is said is set, what is not is left — its beat too.
    engine.set_motion_at(
        1,
        Some(MotionKind::Drift),
        None,
        Some(MotionAmount::Big),
        None,
        None,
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
        None,
        None,
    );
    assert_eq!(
        motions_of(&engine, "arm")[1],
        Motion::new(MotionKind::Drift)
    );
    engine.set_motion_at(
        2,
        Some(MotionKind::Blink),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(motions_of(&engine, "arm").len(), 3);
    engine.set_motion_at(
        3,
        Some(MotionKind::Talk),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(motions_of(&engine, "arm").len(), 3, "no fourth");
    // No kind takes that one away, and the rest close up.
    engine.set_motion_at(0, None, None, None, None, None, None, None);
    assert_eq!(
        motions_of(&engine, "arm"),
        vec![
            Motion::new(MotionKind::Drift),
            Motion::new(MotionKind::Blink)
        ]
    );
    engine.set_motion_at(1, None, None, None, None, None, None, None);
    engine.set_motion_at(0, None, None, None, None, None, None, None);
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
        ..Motion::new(MotionKind::Swing)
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
fn a_preset_says_how_far_what_is_pinned_trails_behind_in_the_same_step() {
    let mut scene = body_and_arm();
    scene.push(inside(box_at(600.0, 300.0, 50.0, 50.0), "other"));
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    engine.set_joint_at(160.0, 250.0);
    engine.select(vec!["other".into()]);
    engine.set_joint_at(900.0, 500.0);
    assert_eq!(
        joint_of(&engine, "other").expect("a joint").to,
        None,
        "on nothing: pinned to nothing"
    );
    engine.select(vec!["arm".into(), "other".into()]);
    engine.drain_events();
    let before = drawing(&engine);
    let loose_of = |engine: &DrawEngine, id: &str| joint_of(engine, id).expect("a joint").loose;

    // A wag: a swing, and a lag — one thing done, so one step.
    let swing = [Motion::new(MotionKind::Swing)];
    engine.set_animation_trailing(Some(&swing), Some(&[]), None, Some(120.0));
    assert_eq!(loose_of(&engine, "arm"), Some(120.0), "what is pinned");
    assert_eq!(
        loose_of(&engine, "other"),
        None,
        "what is pinned to nothing has nothing to trail behind"
    );
    assert_eq!(element_of(&engine, "arm").motion, Some(swing.to_vec()));
    engine.undo();
    assert_eq!(
        drawing(&engine),
        before,
        "the swing and the lag are one step"
    );
    engine.redo();

    // A preset that says nothing of it leaves it as it is.
    engine.set_animation(&[Motion::new(MotionKind::Bob)], &[], None);
    assert_eq!(loose_of(&engine, "arm"), Some(120.0), "left as it was");
    // Held in range, as `set_loose` holds it.
    engine.set_animation_trailing(Some(&[]), Some(&[]), None, Some(99_999.0));
    assert_eq!(
        loose_of(&engine, "arm"),
        Some(1000.0),
        "the longest a thing trails behind"
    );
    // Still says none, and none is not written.
    engine.set_animation_trailing(Some(&[]), Some(&[]), None, Some(0.0));
    assert_eq!(loose_of(&engine, "arm"), None, "not at all is not stored");
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").to.as_deref(),
        Some("body"),
        "and it is still pinned"
    );

    // Nothing while a scene is played.
    engine.set_playback(FRAME, 0.0);
    engine.set_animation_trailing(Some(&swing), Some(&[]), None, Some(260.0));
    assert_eq!(loose_of(&engine, "arm"), None);
}

#[test]
fn the_panel_reads_which_scene_the_selection_is_in() {
    let mut second = scene_frame();
    second.id = "later".into();
    second.x = 2000.0;
    let mut elsewhere = box_at(2100.0, 100.0, 50.0, 50.0);
    elsewhere.id = "elsewhere".into();
    elsewhere.frame_id = Some("later".into());
    let mut nowhere = box_at(-500.0, -500.0, 50.0, 50.0);
    nowhere.id = "nowhere".into();
    let mut gone = scene_frame();
    gone.id = "gone".into();
    gone.x = 4000.0;
    gone.is_deleted = true;
    let mut orphan = box_at(4100.0, 100.0, 50.0, 50.0);
    orphan.id = "orphan".into();
    orphan.frame_id = Some("gone".into());
    let mut astray = box_at(-900.0, -500.0, 50.0, 50.0);
    astray.id = "astray".into();
    astray.frame_id = Some("body".into());
    let mut scene = body_and_arm();
    scene.extend([second, elsewhere, nowhere, gone, orphan, astray]);
    let mut engine = engine_with_scene(scene);
    let scene_of = |engine: &mut DrawEngine, ids: &[&str]| {
        engine.select(ids.iter().map(|id| (*id).to_owned()).collect());
        serde_json::to_value(engine.selection_style().enter.expect("it can enter")).expect("facts")
            ["scene"]
            .clone()
    };

    assert_eq!(scene_of(&mut engine, &["arm"]), serde_json::json!(FRAME));
    assert_eq!(
        scene_of(&mut engine, &["arm", "body"]),
        serde_json::json!(FRAME),
        "all of it in the one scene"
    );
    assert_eq!(
        scene_of(&mut engine, &["elsewhere"]),
        serde_json::json!("later")
    );
    assert_eq!(
        scene_of(&mut engine, &["nowhere"]),
        serde_json::Value::Null,
        "in no frame: it is never played"
    );
    assert_eq!(
        scene_of(&mut engine, &["arm", "elsewhere"]),
        serde_json::json!("mixed"),
        "two scenes"
    );
    assert_eq!(
        scene_of(&mut engine, &["arm", "nowhere"]),
        serde_json::json!("mixed"),
        "only partly in one"
    );

    // A frame that is gone is no scene, whatever the element still says of it; nor is a
    // thing that is no frame.
    assert_eq!(
        scene_of(&mut engine, &["orphan"]),
        serde_json::Value::Null,
        "its frame is deleted"
    );
    assert_eq!(
        scene_of(&mut engine, &["astray"]),
        serde_json::Value::Null,
        "what it names is a box"
    );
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
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    engine.set_motion_at(
        1,
        Some(MotionKind::Blink),
        None,
        None,
        None,
        Some(0.5),
        None,
        None,
    );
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

// ---------------------------------------------------------------------------------------
// Pinned to what is really under the point
// ---------------------------------------------------------------------------------------

/// A level stroke two wide from (`x`, `y`), `length` long, of eleven points.
fn level_stroke(id: &str, x: f64, y: f64, length: f64) -> DrawElement {
    let mut stroke = inside(limb(x, y, length, 11), id);
    stroke.stroke_width = 2.0;
    stroke
}

/// Two arms crossed, each a stroke from one corner of the same square to the other: the
/// box of each is the box of the other. "down" runs from (200, 200) to (300, 300), "up"
/// from (200, 300) to (300, 200), and "up" is the one on top. A hat, far off, to pin.
fn crossed_arms() -> Vec<DrawElement> {
    let slant = |id: &str, rising: bool| {
        let points: Vec<[f64; 2]> = (0..=10)
            .map(|i| {
                let along = 10.0 * f64::from(i);
                [along, if rising { 100.0 - along } else { along }]
            })
            .collect();
        let mut arm = inside(stroke(200.0, 200.0, &points), id);
        arm.stroke_width = 2.0;
        arm
    };
    vec![
        scene_frame(),
        slant("down", false),
        slant("up", true),
        inside(box_at(700.0, 400.0, 40.0, 40.0), "hat"),
    ]
}

/// What the hat is pinned to once its joint is put at a screen point.
fn hat_pinned_at(engine: &mut DrawEngine, x: f64, y: f64) -> Option<String> {
    assert_eq!(engine.set_joint_at(x, y), JointPlaced::Set);
    joint_of(engine, "hat").expect("a joint").to
}

#[test]
fn a_joint_is_pinned_to_the_stroke_under_it_and_not_to_one_whose_box_it_is_in() {
    let mut engine = engine_with_scene(crossed_arms());
    engine.select(vec!["hat".into()]);
    // (220, 220) is on "down". It is in the box of "up" as well — which is on top, and
    // whose line is 42 units away.
    assert_eq!(
        hat_pinned_at(&mut engine, 220.0, 220.0).as_deref(),
        Some("down"),
        "on the line of the one underneath"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 220.0, 280.0).as_deref(),
        Some("up")
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 250.0, 250.0).as_deref(),
        Some("up"),
        "where they cross, the one on top"
    );
    // A click is ten pixels wide of its mark, and the line one each side of its path:
    // seven units off the line of "down" — (5, -5) from (270, 270) — is on it.
    assert_eq!(
        hat_pinned_at(&mut engine, 275.0, 265.0).as_deref(),
        Some("down"),
        "within a click of its line"
    );
    // In the box of both, on the line of neither, and 28 units from each: too far.
    assert_eq!(
        hat_pinned_at(&mut engine, 250.0, 210.0),
        None,
        "in a box is not on a line"
    );

    // Pinning by a click is the same rule.
    assert!(engine.pin_to_at(280.0, 280.0));
    assert_eq!(
        joint_of(&engine, "hat").expect("a joint").to.as_deref(),
        Some("down")
    );
    assert!(!engine.pin_to_at(250.0, 210.0), "on nothing");
    assert_eq!(
        joint_of(&engine, "hat").expect("a joint").to.as_deref(),
        Some("down"),
        "and what it was pinned to stands"
    );
}

/// A freehand ring of 24 samples, 50 from (`cx`, `cy`), closed on its first.
fn ring(id: &str, cx: f64, cy: f64, colour: Option<&str>) -> DrawElement {
    let points: Vec<[f64; 2]> = (0..=24)
        .map(|i| {
            let angle = std::f64::consts::TAU * f64::from(i % 24) / 24.0;
            [50.0 + 50.0 * angle.cos(), 50.0 + 50.0 * angle.sin()]
        })
        .collect();
    let mut ring = inside(stroke(cx - 50.0, cy - 50.0, &points), id);
    ring.stroke_width = 2.0;
    if let Some(colour) = colour {
        ring.background_color = colour.into();
    }
    ring
}

#[test]
fn a_shape_and_a_loop_carry_what_is_inside_them_coloured_or_not() {
    let mut words = inside(text_at(600.0, 100.0, 120.0, 30.0), "words");
    words.text = Some("Hello".into());
    let scene = vec![
        scene_frame(),
        // Bare: no colour inside either.
        inside(box_at(100.0, 100.0, 200.0, 120.0), "bare"),
        inside(ellipse_at(400.0, 100.0, 240.0, 160.0), "oval"),
        ring("hollow", 150.0, 400.0, None),
        ring("dot", 400.0, 400.0, Some("#a5d8ff")),
        words,
        inside(box_at(800.0, 500.0, 40.0, 40.0), "hat"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["hat".into()]);
    assert_eq!(
        hat_pinned_at(&mut engine, 200.0, 160.0).as_deref(),
        Some("bare"),
        "the middle of a shape with no colour is still the shape"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 520.0, 180.0).as_deref(),
        Some("oval")
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 402.0, 102.0),
        None,
        "the corner of an oval's box is not the oval: 39 units off its line"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 150.0, 400.0).as_deref(),
        Some("hollow"),
        "the middle of a loop with no colour is the loop: a body drawn by hand"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 200.0, 400.0).as_deref(),
        Some("hollow"),
        "and so is its line"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 150.0, 480.0),
        None,
        "30 below it is outside it"
    );
    // (A click still finds a stroke as it always did: only what a joint is ON is asked here.)
    assert_eq!(
        hat_pinned_at(&mut engine, 400.0, 400.0).as_deref(),
        Some("dot"),
        "the middle of a loop with a colour is the loop"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 660.0, 115.0).as_deref(),
        Some("words"),
        "a text by its box"
    );
    assert_eq!(hat_pinned_at(&mut engine, 700.0, 60.0), None, "40 above it");
}

#[test]
fn a_joint_put_a_hair_short_of_a_thing_is_still_pinned_to_it() {
    let scene = vec![
        scene_frame(),
        // The body is 100..180 across; the leg begins 35 to its right, and is on top.
        inside(filled(crate_box()), "body"),
        level_stroke("leg", 215.0, 230.0, 100.0),
        inside(box_at(700.0, 400.0, 40.0, 40.0), "hat"),
    ];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["hat".into()]);
    // Twice the snap: 24 pixels.
    assert_eq!(PIN_NEAR_SNAPS * JOINT_SNAP_PX, 24.0);
    assert_eq!(
        hat_pinned_at(&mut engine, 196.0, 230.0).as_deref(),
        Some("body"),
        "16 from the body and 18 from the leg's ink: the nearer, not the one on top"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 200.0, 230.0).as_deref(),
        Some("leg"),
        "20 from the body and 14 from the leg"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 140.0, 284.0).as_deref(),
        Some("body"),
        "24 below it: just near enough"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 140.0, 285.0),
        None,
        "25: too far"
    );
    // On it beats near something else, whatever is on top.
    assert_eq!(
        hat_pinned_at(&mut engine, 178.0, 230.0).as_deref(),
        Some("body"),
        "on the body, with the leg's end 36 away"
    );

    // In pixels: at 200% eight units are sixteen pixels, and fifteen are thirty.
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 2.0,
    });
    assert_eq!(
        hat_pinned_at(&mut engine, 2.0 * 140.0, 2.0 * 268.0).as_deref(),
        Some("body"),
        "8 units, 16 px"
    );
    assert_eq!(
        hat_pinned_at(&mut engine, 2.0 * 140.0, 2.0 * 275.0),
        None,
        "15 units, 30 px"
    );
}

// ---------------------------------------------------------------------------------------
// The joint goes where the geometry goes
// ---------------------------------------------------------------------------------------

/// Where a place of `element`'s own coordinates is in the world.
fn in_world(element: &DrawElement, own: [f64; 2]) -> [f64; 2] {
    put(draw_engine::scene::motion::element_matrix(element), own)
}

fn world_joint(engine: &DrawEngine, id: &str) -> [f64; 2] {
    joint_in_world(&element_of(engine, id)).expect("a joint")
}

fn assert_about(got: [f64; 2], want: [f64; 2], why: impl std::fmt::Display) {
    assert!(
        (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
        "{why}: got {got:?}, wanted {want:?}"
    );
}

/// A zigzag of five points from (`x`, `y`), 200 across and 20 down, with its joint on
/// its fourth point — which is (150, 20) from where it begins.
fn zigzag(id: &str, x: f64, y: f64) -> DrawElement {
    jointed(
        inside(
            stroke(
                x,
                y,
                &[
                    [0.0, 0.0],
                    [50.0, 20.0],
                    [100.0, 0.0],
                    [150.0, 20.0],
                    [200.0, 0.0],
                ],
            ),
            id,
        ),
        150.0,
        20.0,
    )
}

/// That the joint of the zigzag `id` is still on its fourth point.
fn assert_on_its_point(engine: &DrawEngine, id: &str, why: &str) {
    let zigzag = element_of(engine, id);
    assert_about(
        joint_in_world(&zigzag).expect("a joint"),
        world_points(&zigzag)[3],
        format!("{why}: the joint is on the point it was put on"),
    );
}

/// Sizes `id` by number: the drag of its right side, or of its bottom.
fn size(engine: &mut DrawEngine, id: &str, side: &str, to: f64) {
    let edits = serde_json::json!({ "edits": [{ "id": id, side: to }] }).to_string();
    assert!(engine.edit_elements(&edits).is_some(), "{id} {side} {to}");
}

/// Where the handle `kind` of one selected element is drawn.
fn handle_of(element: &DrawElement, kind: HandleKind) -> Point {
    let handle = selection_handles(element, HandleLayout::screen(8.0, 26.0, 1.0))
        .into_iter()
        .find(|handle| handle.kind == kind)
        .expect("a handle");
    Point {
        x: handle.x,
        y: handle.y,
    }
}

/// Presses at `from` and drags by (`dx`, `dy`) in `steps` moves.
fn drag_by(engine: &mut DrawEngine, from: Point, dx: f64, dy: f64, steps: u32) {
    engine.begin_pointer(from.x, from.y, false, false);
    for step in 1..=steps {
        let share = f64::from(step) / f64::from(steps);
        engine.move_pointer(from.x + dx * share, from.y + dy * share, false, false);
    }
    engine.end_pointer();
}

#[test]
fn a_joint_keeps_its_place_in_a_box_that_is_resized_and_turned_over() {
    let arm = jointed(inside(box_at(100.0, 100.0, 200.0, 60.0), "arm"), 50.0, 15.0);
    let mut engine = engine_with_scene(vec![scene_frame(), arm]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    assert_about(world_joint(&engine, "arm"), [150.0, 115.0], "as it was put");

    // Twice as wide: a quarter of the way along is twice as far.
    size(&mut engine, "arm", "width", 400.0);
    assert_about(world_joint(&engine, "arm"), [200.0, 115.0], "twice as wide");
    size(&mut engine, "arm", "height", 120.0);
    assert_about(world_joint(&engine, "arm"), [200.0, 130.0], "twice as tall");
    engine.undo();
    engine.undo();
    assert_about(world_joint(&engine, "arm"), [150.0, 115.0], "undone");

    // Its right side dragged through its left, in three moves: it comes out mirrored,
    // 100 wide, and the joint a quarter of the way from the side that held still — on
    // the other side of it.
    let east = handle_of(&element_of(&engine, "arm"), HandleKind::E);
    drag_by(&mut engine, east, -300.0, 0.0, 3);
    let turned = element_of(&engine, "arm");
    assert_eq!(turned.width, -100.0, "turned over");
    assert_about(
        world_joint(&engine, "arm"),
        [75.0, 115.0],
        "mirrored with it",
    );
    engine.undo();
    assert_about(world_joint(&engine, "arm"), [150.0, 115.0], "one step");
}

#[test]
fn a_joint_on_a_stroke_stays_on_its_point_through_a_resize() {
    let mut engine = engine_with_scene(vec![scene_frame(), zigzag("arm", 100.0, 300.0)]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    assert_about(world_joint(&engine, "arm"), [250.0, 320.0], "as it was put");

    size(&mut engine, "arm", "width", 300.0);
    assert_about(
        world_points(&element_of(&engine, "arm"))[3],
        [325.0, 320.0],
        "the stroke is half as wide again",
    );
    assert_on_its_point(&engine, "arm", "wider");
    size(&mut engine, "arm", "height", 60.0);
    assert_on_its_point(&engine, "arm", "taller");

    // By its corner, through the corner opposite and out the other side, in five moves:
    // every move is measured from where the drag began.
    let corner = handle_of(&element_of(&engine, "arm"), HandleKind::Se);
    drag_by(&mut engine, corner, -500.0, -150.0, 5);
    let turned = world_points(&element_of(&engine, "arm"));
    assert!(
        turned[3][0] < 100.0 && turned[3][1] < 300.0,
        "turned over both ways: {turned:?}"
    );
    assert_on_its_point(&engine, "arm", "turned over");
}

#[test]
fn a_joint_goes_with_a_selection_that_is_resized_turned_and_flipped() {
    use draw_engine::selection::group_transform::{rotate_group, GroupFrame};

    // A box and a stroke, selected together: their frame is (100, 100) to (500, 220).
    let scene = vec![
        scene_frame(),
        jointed(inside(box_at(100.0, 100.0, 100.0, 50.0), "box"), 25.0, 10.0),
        zigzag("arm", 300.0, 200.0),
    ];
    let mut engine = engine_with_scene(scene.clone());
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["box".into(), "arm".into()]);
    assert_about(world_joint(&engine, "box"), [125.0, 110.0], "as it was put");

    // By the frame's corner, 8 pixels out of it, to twice as wide and half as tall again.
    let corner = Point { x: 508.0, y: 228.0 };
    drag_by(&mut engine, corner, 400.0, 60.0, 4);
    assert_about(
        world_joint(&engine, "box"),
        [150.0, 115.0],
        "scaled about the corner that held still",
    );
    assert_on_its_point(&engine, "arm", "the selection resized");

    // Through that corner and out the other side, half the size: both are mirrored.
    let corner = Point { x: 908.0, y: 288.0 };
    drag_by(&mut engine, corner, -1200.0, -270.0, 6);
    assert_about(
        world_joint(&engine, "box"),
        [75.0, 92.5],
        "through the corner",
    );
    assert_on_its_point(&engine, "arm", "the selection turned over");

    // Turned as one, a quarter round the middle of the frame, (300, 160): a stroke turns
    // through its points and keeps no angle, so its joint has to turn with them.
    let members: Vec<DrawElement> = scene[1..].to_vec();
    let frame = GroupFrame::capture(members.iter()).expect("a frame");
    let turned = rotate_group(&members, &frame, Point { x: 400.0, y: 160.0 }, false);
    let arm = turned.iter().find(|el| el.id == "arm").expect("the arm");
    assert_about(
        world_points(arm)[3],
        [240.0, 310.0],
        "the stroke's fourth point, a quarter round",
    );
    assert_about(
        joint_in_world(arm).expect("a joint"),
        [240.0, 310.0],
        "and its joint with it",
    );
    let boxed = turned.iter().find(|el| el.id == "box").expect("the box");
    assert_about(
        joint_in_world(boxed).expect("a joint"),
        [350.0, -15.0],
        "the box's joint, a quarter round",
    );

    // Flipped: mirrored across the middle of the selection, x = 300.
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["box".into(), "arm".into()]);
    engine.flip_selection(FlipAxis::Horizontal);
    assert_about(
        world_joint(&engine, "box"),
        [475.0, 110.0],
        "flipped side to side",
    );
    assert_on_its_point(&engine, "arm", "flipped side to side");
    engine.flip_selection(FlipAxis::Vertical);
    assert_about(
        world_joint(&engine, "box"),
        [475.0, 210.0],
        "and top to bottom, across y = 160",
    );
    assert_on_its_point(&engine, "arm", "flipped top to bottom");
    engine.flip_selection(FlipAxis::Vertical);
    engine.flip_selection(FlipAxis::Horizontal);
    assert_about(world_joint(&engine, "box"), [125.0, 110.0], "flipped back");
}

#[test]
fn a_joint_is_mirrored_with_a_turned_box_and_a_turned_stroke() {
    let mut boxed = jointed(inside(box_at(100.0, 100.0, 200.0, 40.0), "box"), 20.0, 10.0);
    boxed.angle = 0.4;
    let mut arm = zigzag("arm", 500.0, 300.0);
    arm.angle = -0.7;
    let mut engine = engine_with_scene(vec![scene_frame(), boxed, arm]);
    // The box alone: mirrored across its own middle, x = 200, which is where it turns
    // about — to the other side of the box, whose inside is not mirrored.
    let before = world_joint(&engine, "box");
    engine.select(vec!["box".into()]);
    engine.flip_selection(FlipAxis::Horizontal);
    assert_about(
        world_joint(&engine, "box"),
        [400.0 - before[0], before[1]],
        "the box: across its middle",
    );
    assert_eq!(
        element_of(&engine, "box").angle,
        -0.4,
        "turned the other way"
    );
    engine.flip_selection(FlipAxis::Horizontal);
    assert_about(world_joint(&engine, "box"), before, "and back");

    // The stroke alone, each way and back: on its point throughout.
    let before = world_joint(&engine, "arm");
    engine.select(vec!["arm".into()]);
    for axis in [FlipAxis::Horizontal, FlipAxis::Vertical] {
        engine.flip_selection(axis);
        assert_ne!(world_joint(&engine, "arm"), before, "it moved");
        assert_on_its_point(&engine, "arm", "a turned stroke flipped");
        engine.flip_selection(axis);
        assert_about(world_joint(&engine, "arm"), before, "and back");
    }
}

#[test]
fn moving_one_point_of_a_line_leaves_its_joint_where_it_is() {
    // A level line from (100, 100) to (300, 100), its joint at its middle.
    let mut engine = engine_with_scene(vec![scene_frame(), jointed(level_line(), 100.0, 0.0)]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    assert_about(world_joint(&engine, "arm"), [200.0, 100.0], "as it was put");

    // Its first point, dragged: the line's own origin is its first point and goes with
    // it, and the joint is not a point that moved.
    drag_by(&mut engine, Point { x: 100.0, y: 100.0 }, -40.0, 60.0, 2);
    let line = element_of(&engine, "arm");
    assert_eq!((line.x, line.y), (60.0, 160.0), "the point was moved");
    assert_about(
        world_joint(&engine, "arm"),
        [200.0, 100.0],
        "the joint is where it was",
    );
    // Its last point: the origin stands, and so does the joint.
    drag_by(&mut engine, Point { x: 300.0, y: 100.0 }, 50.0, 50.0, 2);
    assert_about(world_joint(&engine, "arm"), [200.0, 100.0], "still");

    // And a line whose ends are put somewhere else, as an arrow's are when the shape it
    // holds moves: rebuilt from where its points are, its joint where it was.
    let mut bent = jointed(level_line(), 100.0, 0.0);
    bent.points = Some(vec![[0.0, 0.0], [100.0, 40.0], [200.0, 0.0]]);
    bent.angle = 0.3;
    let was = joint_in_world(&bent).expect("a joint");
    let moved = linear_retarget(
        bent,
        Point { x: 60.0, y: 160.0 },
        Point { x: 320.0, y: 90.0 },
    );
    assert_eq!((moved.x, moved.y, moved.angle), (60.0, 160.0, 0.0));
    assert_about(
        joint_in_world(&moved).expect("a joint"),
        was,
        "a line rebuilt from its points keeps its joint in the world",
    );
}

#[test]
fn the_pieces_an_eraser_leaves_keep_the_joint_where_it_was() {
    // Level from (100, 200) to (500, 200), jointed at its second point, (140, 200).
    let arm = jointed(level_stroke("arm", 100.0, 200.0, 400.0), 40.0, 0.0);
    let mut engine = engine_with_scene(vec![scene_frame(), arm]);
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    engine.begin_pointer(300.0, 100.0, false, false);
    engine.move_pointer(300.0, 300.0, false, false);
    engine.end_pointer();
    let pieces: Vec<DrawElement> = live(&engine)
        .into_iter()
        .filter(|element| element.kind == DrawElementType::Freedraw)
        .collect();
    assert_eq!(pieces.len(), 2, "cut in two");
    for piece in &pieces {
        assert_about(
            joint_in_world(piece).expect("a joint"),
            [140.0, 200.0],
            format!("the piece that begins at {}", piece.x),
        );
    }
    assert!(
        pieces.iter().any(|piece| piece.x > 300.0),
        "one of them has an origin of its own"
    );
}

// ---------------------------------------------------------------------------------------
// A cut does not show
// ---------------------------------------------------------------------------------------

use draw_engine::freehand::{stroke_outline_corners, stroke_outline_cut, Beyond, THINNING};
use draw_engine::render::path_data::{
    freehand_key, freehand_key_cut, freehand_path_data, freehand_path_data_cut,
};
use draw_engine::scene::rig::beyond_of;

/// The ink of an unturned stroke as the painter fills it, in the world, built for a
/// zoom of 6400% so that what is compared is the line and not its simplifying.
fn ink_of(stroke: &DrawElement) -> Vec<[f64; 2]> {
    let points = stroke.points.as_deref().expect("points");
    let data = freehand_path_data_cut(points, beyond_of(stroke), stroke.stroke_width, 1.0, 64.0)
        .expect("ink");
    steps_of(&data)
        .into_iter()
        .map(|[x, y]| [stroke.x + x, stroke.y + y])
        .collect()
}

/// How far `at` is from the edge of `ink`.
fn from_edge(ink: &[[f64; 2]], at: [f64; 2]) -> f64 {
    (0..ink.len())
        .map(|index| {
            let (a, b) = (ink[index], ink[(index + 1) % ink.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx * dx + dy * dy;
            let t = if length > 0.0 {
                (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a[0] + dx * t - at[0]).hypot(a[1] + dy * t - at[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// How deep the worst place is where `pieces` together are not inked as `whole` is: the
/// furthest from the edge of `whole`'s ink that a place is inked by one and not by the
/// other, looked for every fifth of a unit within `reach` of `about`. Nothing when they
/// are one picture there.
fn worst_difference(
    whole: &DrawElement,
    pieces: &[&DrawElement],
    about: [f64; 2],
    reach: f64,
) -> f64 {
    let ink = ink_of(whole);
    let parts: Vec<Vec<[f64; 2]>> = pieces.iter().map(|piece| ink_of(piece)).collect();
    let mut worst: f64 = 0.0;
    let mut y = about[1] - reach;
    while y <= about[1] + reach {
        let mut x = about[0] - reach;
        while x <= about[0] + reach {
            let at = [x, y];
            if inked(&ink, at) != parts.iter().any(|part| inked(part, at)) {
                worst = worst.max(from_edge(&ink, at));
            }
            x += 0.2;
        }
        y += 0.2;
    }
    worst
}

/// A stroke four wide drawn as a hand draws one: an arc from (200, 300), its samples
/// between two and seven units apart, slow at its ends and quick in the middle.
fn hand_drawn_arm() -> DrawElement {
    let mut points: Vec<[f64; 2]> = vec![[0.0, 0.0]];
    let mut along: f64 = 0.0;
    while along < 220.0 {
        along += 2.0 + 5.0 * (std::f64::consts::PI * along / 220.0).sin().abs();
        points.push([along, 30.0 * (along / 70.0).sin()]);
    }
    let lowest = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let points: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1] - lowest]).collect();
    let mut arm = inside(stroke(200.0, 300.0, &points), "arm");
    arm.stroke_width = 4.0;
    arm
}

/// A stroke four wide as a script writes one: eighteen samples thirteen apart, round a
/// slow curve.
fn written_arm() -> DrawElement {
    let points: Vec<[f64; 2]> = (0..18)
        .map(|i| {
            let angle = 0.06 * f64::from(i);
            [220.0 * angle.sin(), 220.0 * (1.0 - angle.cos())]
        })
        .collect();
    let mut arm = inside(stroke(200.0, 300.0, &points), "arm");
    arm.stroke_width = 4.0;
    arm
}

/// `arm` cut a third of the way from its `sample`-th sample to the next: the stroke as
/// it was, its root piece, its far piece, and where the cut is.
fn cut_near(arm: DrawElement, sample: usize) -> (DrawElement, DrawElement, DrawElement, [f64; 2]) {
    let points = arm.points.clone().expect("points");
    let at = [
        arm.x + points[sample][0] + (points[sample + 1][0] - points[sample][0]) / 3.0,
        arm.y + points[sample][1] + (points[sample + 1][1] - points[sample][1]) / 3.0,
    ];
    let mut engine = engine_with_scene(vec![scene_frame(), arm.clone()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(at[0], at[1]), JointPlaced::Cut);
    (arm, element_of(&engine, "arm"), far_piece(&engine), at)
}

#[test]
fn the_two_pieces_of_a_cut_stroke_are_inked_as_the_stroke_was() {
    // About the cut: as far each way as the ink of either piece is made from anything
    // the cut changed — two samples, and the half-way points the outline is smoothed
    // through. Further off the two are the same samples and the same rule.
    for (what, arm, sample, about, within) in [
        // Drawn by hand, in its quick middle and where the pen was slow: to a twentieth
        // of a unit.
        ("drawn by hand", hand_drawn_arm(), 20, 16.0, 0.05),
        ("drawn by hand, slowly", hand_drawn_arm(), 8, 16.0, 0.05),
        // Written thirteen apart round a curve: the outline is smoothed between samples,
        // and a piece's goes straight to the cut. A tenth of a unit.
        ("written by a script", written_arm(), 8, 30.0, 0.1),
    ] {
        let (whole, root, far, cut) = cut_near(arm, sample);
        assert!(root.cut.is_some() && far.cut.is_some(), "{what}");
        let together = worst_difference(&whole, &[&root, &far], cut, about);
        assert!(
            together <= within,
            "{what}: the pieces differ from the stroke {together} deep, more than {within}"
        );

        // And that is the samples kept past the cut: without them each piece is inked as
        // a stroke of its own, wide where it begins and drawn to a point where it ends.
        let (mut bare_root, mut bare_far) = (root.clone(), far.clone());
        bare_root.cut = None;
        bare_far.cut = None;
        let apart = worst_difference(&whole, &[&bare_root, &bare_far], cut, about);
        assert!(
            apart > 0.5,
            "{what}: inked each as its own stroke they differ {apart} deep — the nick"
        );
    }
}

#[test]
fn a_cut_piece_keeps_the_samples_that_were_past_the_cut() {
    // Eleven points 20 apart from (100, 100): cut a third of the way from the sixth to
    // the seventh, at x = 206.67 — as `set_joint_at` puts it, on the line.
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(215.0, 100.0), JointPlaced::Cut);
    let (root, far) = (element_of(&engine, "arm"), far_piece(&engine));
    assert_eq!(
        root.cut,
        Some(Cut {
            before: None,
            after: Some(vec![[120.0, 0.0], [140.0, 0.0]]),
            ..Cut::default()
        }),
        "the root: the two samples after it, from where it begins at (100, 100)"
    );
    assert_eq!(
        far.cut,
        Some(Cut {
            before: Some(vec![[-35.0, 0.0], [-15.0, 0.0]]),
            after: None,
            ..Cut::default()
        }),
        "the far piece: the two before it, from where it begins at (215, 100)"
    );
    // As the contract says, and never as nothing.
    let written = serde_json::to_value(&far).expect("json");
    assert_eq!(
        written["cut"],
        serde_json::json!({ "before": [[-35.0, 0.0], [-15.0, 0.0]] })
    );
    let read: DrawElement = serde_json::from_value(written).expect("an element");
    assert_eq!(read.cut, far.cut);
    assert!(!serde_json::to_string(&drawn_arm())
        .expect("json")
        .contains("\"cut\""));

    // Cut again down the chain, ON a sample — (260, 100), its ninth: that sample is past
    // the cut on both sides, and the first cut's samples stay where they were.
    assert_eq!(engine.set_joint_at(260.0, 100.0), JointPlaced::Cut);
    let fore = element_of(&engine, &far.id);
    let hand = live(&engine)
        .into_iter()
        .find(|element| !["arm", FRAME, far.id.as_str()].contains(&element.id.as_str()))
        .expect("a hand");
    assert_eq!(
        fore.cut,
        Some(Cut {
            before: Some(vec![[-35.0, 0.0], [-15.0, 0.0]]),
            after: Some(vec![[45.0, 0.0], [65.0, 0.0]]),
            ..Cut::default()
        }),
        "the fore piece: what it had, and the sample it was cut on and the next"
    );
    assert_eq!(
        hand.cut,
        Some(Cut {
            before: Some(vec![[-20.0, 0.0], [0.0, 0.0]]),
            after: None,
            ..Cut::default()
        }),
        "the hand: the sample before, and the one it was cut on"
    );

    // A line is drawn at one width: it keeps nothing.
    let mut engine = engine_with_scene(vec![scene_frame(), level_line()]);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(200.0, 100.0), JointPlaced::Cut);
    assert!(live(&engine).iter().all(|element| element.cut.is_none()));
}

#[test]
fn the_samples_past_a_cut_go_where_the_piece_goes_and_end_where_it_is_erased() {
    let mut engine = engine_with_scene(vec![scene_frame(), drawn_arm()]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(215.0, 100.0), JointPlaced::Cut);
    let far = far_piece(&engine);
    // Where its samples are in the world: (180, 100) and (200, 100).
    let past = |engine: &DrawEngine| -> Vec<[f64; 2]> {
        let far = element_of(engine, &far.id);
        far.cut
            .as_ref()
            .and_then(|cut| cut.before.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|sample| in_world(&far, sample))
            .collect()
    };
    assert_eq!(past(&engine), [[180.0, 100.0], [200.0, 100.0]]);

    // Twice as wide, from its left side: they are twice as far from where it begins.
    size(&mut engine, &far.id, "width", 170.0);
    assert_eq!(past(&engine), [[145.0, 100.0], [185.0, 100.0]], "resized");
    // Flipped: on the other side of it, across its middle at x = 300.
    engine.flip_selection(FlipAxis::Horizontal);
    assert_eq!(past(&engine), [[455.0, 100.0], [415.0, 100.0]], "flipped");
    engine.flip_selection(FlipAxis::Horizontal);
    engine.undo();
    engine.undo();
    engine.undo();
    assert_eq!(past(&engine), [[180.0, 100.0], [200.0, 100.0]], "undone");

    // Rubbed through at x = 260: the piece that still begins at the cut keeps what was
    // past it, and the one the eraser made has an end of its own.
    engine.set_tool(DrawTool::Eraser);
    engine.set_eraser_mode(EraserMode::Cut);
    engine.begin_pointer(260.0, 50.0, false, false);
    engine.move_pointer(260.0, 150.0, false, false);
    engine.end_pointer();
    let mut pieces: Vec<DrawElement> = live(&engine)
        .into_iter()
        .filter(|element| element.kind == DrawElementType::Freedraw && element.id != "arm")
        .collect();
    pieces.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(pieces.len(), 2);
    assert_eq!(
        pieces[0]
            .cut
            .as_ref()
            .and_then(|cut| cut.before.clone())
            .map(|samples| samples
                .into_iter()
                .map(|sample| in_world(&pieces[0], sample))
                .collect::<Vec<_>>()),
        Some(vec![[180.0, 100.0], [200.0, 100.0]]),
        "the piece at the joint"
    );
    assert_eq!(
        pieces[0].cut.as_ref().and_then(|cut| cut.after.clone()),
        None
    );
    assert_eq!(pieces[1].cut, None, "the piece past the eraser");
}

#[test]
fn a_stroke_never_cut_is_inked_exactly_as_it_was_and_a_cut_end_is_round() {
    let arm = hand_drawn_arm();
    let points = arm.points.as_deref().expect("points");
    assert_eq!(
        stroke_outline_cut(points, 4.0, THINNING, Beyond::NONE),
        stroke_outline_corners(points, 4.0, THINNING),
        "nothing past its ends: the outline it always had"
    );
    assert_eq!(
        freehand_path_data_cut(points, Beyond::NONE, 4.0, 1.0, 1.0),
        freehand_path_data(points, 4.0, 1.0, 1.0)
    );
    // The path the painter keeps is kept under what it was made from: the samples past
    // a cut are part of that, or a piece would be painted with another piece's ink.
    let plain = freehand_key(points, 4.0, 1.0, 1.0);
    assert_eq!(freehand_key_cut(points, Beyond::NONE, 4.0, 1.0, 1.0), plain);
    let (one, other) = ([[-3.0, 1.0]], [[-4.0, 1.0]]);
    let keyed = |before: &[[f64; 2]], after: &[[f64; 2]]| {
        freehand_key_cut(points, Beyond { before, after }, 4.0, 1.0, 1.0)
    };
    assert_ne!(keyed(&one, &[]), plain, "cut at its start");
    assert_ne!(keyed(&one, &[]), keyed(&other, &[]), "by what was past it");
    assert_ne!(keyed(&one, &[]), keyed(&[], &one), "and at which end");

    // A level stroke, cut a quarter of the way from (40, 0) to (60, 0): the samples of
    // the whole stroke were 20 apart, so its line is as wide there as anywhere — and
    // the cut end is closed by a half turn of that radius round (45, 0).
    let level: Vec<[f64; 2]> = vec![[0.0, 0.0], [20.0, 0.0], [40.0, 0.0], [45.0, 0.0]];
    let past = [[60.0, 0.0], [80.0, 0.0]];
    let (outline, _) = stroke_outline_cut(
        &level,
        4.0,
        THINNING,
        Beyond {
            before: &[],
            after: &past,
        },
    );
    // At full speed a line is 0.4 of its width: a radius of 0.8.
    let reach = outline
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    assert_near(reach, 45.8, "the half turn reaches a radius past the cut");
    for place in outline.iter().filter(|place| place[0] > 45.0) {
        assert_near(
            (place[0] - 45.0).hypot(place[1]),
            0.8,
            "every point of it is on the half circle",
        );
    }
    assert!(
        outline.contains(&[45.0, 0.8]) && outline.contains(&[45.0, -0.8]),
        "and it meets the two sides of the line at the cut: {outline:?}"
    );
    // By itself the piece would be drawn to a point at (45, 0) and no further.
    let alone = stroke_outline_corners(&level, 4.0, THINNING).0;
    assert!(alone.iter().all(|place| place[0] <= 45.0 + 1e-9));
}

#[test]
fn an_element_at_another_scale_has_its_joint_and_its_cut_at_that_scale() {
    // What a rule written for 100% is run on (`DrawElement::scaled`): every length of it,
    // and a place in its own coordinates is two.
    let mut arm = jointed(drawn_arm(), 40.0, 6.0);
    arm.cut = Some(Cut {
        before: Some(vec![[-20.0, 2.0]]),
        after: Some(vec![[220.0, 0.0], [240.0, -4.0]]),
        ..Cut::default()
    });
    let doubled = arm.scaled(2.0);
    assert_eq!(doubled.joint, Some(Joint::at(80.0, 12.0)));
    assert_eq!(
        doubled.cut,
        Some(Cut {
            before: Some(vec![[-40.0, 4.0]]),
            after: Some(vec![[440.0, 0.0], [480.0, -8.0]]),
            ..Cut::default()
        })
    );
    assert_eq!(
        drawn_arm().scaled(2.0).cut,
        None,
        "and none for one with none"
    );
}

#[test]
fn the_samples_past_a_cut_turn_with_a_stroke_that_bends() {
    // A level stroke of three points from the origin, the samples past its far end
    // level beyond it.
    let rest = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]];
    let cut = Cut {
        before: Some(vec![[-10.0, 0.0]]),
        after: Some(vec![[30.0, 0.0], [40.0, 0.0]]),
        ..Cut::default()
    };
    // Its last step turned a quarter down: what is past that end is a quarter down too.
    let bent = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
    let carried = cut.carried(&rest, &bent);
    let after = carried.after.expect("samples");
    assert_at(
        after[0],
        [10.0, 20.0],
        "ten past the end, the way it now goes",
    );
    assert_at(after[1], [10.0, 30.0], "and twenty");
    assert_eq!(
        carried.before,
        Some(vec![[-10.0, 0.0]]),
        "the end that did not move"
    );
}

// ---------------------------------------------------------------------------------------
// What a person sees: the joint's mark
// ---------------------------------------------------------------------------------------

fn marks(engine: &DrawEngine) -> Vec<JointMark> {
    engine.paint_view().joint_marks
}

fn mark(at: [f64; 2], to: Option<[f64; 2]>) -> JointMark {
    let point = |[x, y]: [f64; 2]| Point { x, y };
    JointMark {
        at: point(at),
        to: to.map(point),
    }
}

fn assert_mark(got: &[JointMark], want: JointMark, why: &str) {
    assert_eq!(got.len(), 1, "{why}: one mark, got {got:?}");
    let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9;
    let same = near(got[0].at, want.at)
        && match (got[0].to, want.to) {
            (Some(a), Some(b)) => near(a, b),
            (None, None) => true,
            _ => false,
        };
    assert!(same, "{why}: got {:?}, wanted {want:?}", got[0]);
}

#[test]
fn a_selected_joint_is_marked_where_it_is_and_tied_to_what_holds_it() {
    let (body, head) = body_and_head();
    let mut engine = engine_with_scene(vec![scene_frame(), body, head]);
    assert!(marks(&engine).is_empty(), "nothing selected");
    engine.select(vec!["body".into()]);
    assert!(marks(&engine).is_empty(), "nothing with a joint selected");

    // The head's joint is its neck, (140, 190); the body has none, so it is held by the
    // body's middle, (140, 230).
    engine.select(vec!["head".into()]);
    assert_mark(
        &marks(&engine),
        mark([140.0, 190.0], Some([140.0, 230.0])),
        "pinned to a thing with no joint",
    );

    // An arm: the forearm's joint is the elbow, held by the upper arm's own joint.
    let mut engine = engine_with_scene(two_part_arm());
    engine.select(vec!["fore".into()]);
    assert_mark(
        &marks(&engine),
        mark([400.0, 300.0], Some([300.0, 300.0])),
        "pinned to a thing with a joint",
    );
    engine.select(vec!["upper".into()]);
    assert_mark(
        &marks(&engine),
        mark([300.0, 300.0], None),
        "pinned to nothing",
    );
    engine.select(vec!["upper".into(), "fore".into()]);
    assert_eq!(marks(&engine).len(), 2, "one for each joint selected");

    // What it was pinned to deleted: the joint is still marked, tied to nothing.
    engine.select(vec!["upper".into()]);
    engine.delete_selection();
    engine.select(vec!["fore".into()]);
    assert_mark(&marks(&engine), mark([400.0, 300.0], None), "its pin gone");
}

#[test]
fn a_whole_group_given_one_joint_shows_one_mark() {
    let mut a = inside(box_at(100.0, 100.0, 60.0, 60.0), "a");
    let mut b = inside(box_at(200.0, 120.0, 40.0, 80.0), "b");
    b.angle = 0.4;
    a.group_ids = vec!["pair".into()];
    b.group_ids = vec!["pair".into()];
    let mut engine = engine_with_scene(vec![scene_frame(), a, b]);
    engine.select(vec!["a".into(), "b".into()]);
    assert_eq!(engine.set_joint_at(180.0, 300.0), JointPlaced::Set);
    let seen = marks(&engine);
    assert_eq!(seen.len(), 1, "one place, one mark: {seen:?}");
    assert_about(
        [seen[0].at.x, seen[0].at.y],
        [180.0, 300.0],
        "where it was put",
    );
}

#[test]
fn the_mark_is_on_the_joint_as_it_is_posed_and_never_in_a_show_or_an_export() {
    // The upper arm hangs straight down at its act; the forearm, pinned at the elbow,
    // goes with it.
    let mut scene = two_part_arm();
    scene[1] = acting(scene[1].clone(), &[turn_at(0.0, 90.0)]);
    scene[2] = acting(scene[2].clone(), &[turn_at(0.0, 0.0)]);
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["fore".into()]);
    let at_rest = mark([400.0, 300.0], Some([300.0, 300.0]));
    assert_mark(&marks(&engine), at_rest, "at rest");

    engine.preview_act(Some(0), None);
    assert_mark(
        &marks(&engine),
        mark([300.0, 400.0], Some([300.0, 300.0])),
        "in the pose: the elbow is under the shoulder, which has not moved",
    );
    // Not in a picture of the drawing, pose or no pose.
    let drawing = engine.get_scene();
    let all: Vec<&DrawElement> = drawing.iter().collect();
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(
        engine.export_view_of(&frame, &all).joint_marks.is_empty(),
        "an export has no editor over it"
    );
    engine.preview_act(None, None);
    assert_mark(&marks(&engine), at_rest, "the preview over");
    assert!(engine.export_view_of(&frame, &all).joint_marks.is_empty());

    // Nor while a scene is played, though the selection stands.
    engine.set_playback(FRAME, 5_000.0);
    assert_eq!(engine.get_selection(), vec!["fore".to_string()]);
    assert!(marks(&engine).is_empty(), "a show has no editor over it");
    engine.clear_playback();
    assert_mark(&marks(&engine), at_rest, "the show over");
}

// ---------------------------------------------------------------------------------------
// Still coming in: pinned from the first of it
// ---------------------------------------------------------------------------------------

/// The two-part arm with a hand on the end of the forearm, each drawn after the one it is
/// pinned to: the upper arm hangs straight down the moment it has arrived.
fn arm_drawn_part_by_part() -> Vec<DrawElement> {
    let mut scene = two_part_arm();
    scene[1] = acting(scene[1].clone(), &[turn_at(0.0, 90.0)]);
    scene.push(pinned(
        inside(box_at(490.0, 290.0, 20.0, 20.0), "hand"),
        10.0,
        10.0,
        "fore",
    ));
    scene
}

/// The first moment of the scene, in steps of ten milliseconds, at which `wanted` holds.
fn moment_when(engine: &mut DrawEngine, wanted: impl Fn(&DrawEngine) -> bool) -> f64 {
    for step in 0..400 {
        let t = f64::from(step) * 10.0;
        engine.set_playback(FRAME, t);
        if wanted(engine) {
            return t;
        }
    }
    panic!("no such moment in four seconds");
}

/// How far `id` has come in: `None` once it has arrived.
fn come_in(engine: &DrawEngine, id: &str) -> Option<f64> {
    engine
        .playback_reveal()
        .get(id)
        .map(|reveal| reveal.progress)
}

fn under_way(engine: &DrawEngine, id: &str) -> bool {
    come_in(engine, id).is_some_and(|progress| progress > 0.0 && progress < 1.0)
}

#[test]
fn what_is_still_coming_in_goes_with_what_it_is_pinned_to() {
    let mut scene = arm_drawn_part_by_part();
    // The forearm turns back level the moment it has arrived — and not a moment sooner.
    scene[2] = acting(scene[2].clone(), &[turn_at(0.0, -90.0)]);
    let mut engine = engine_with_scene(scene);
    let hangs = turned_about([300.0, 300.0], 90.0);
    let level = times(hangs, turned_about([400.0, 300.0], -90.0));

    // The upper arm has arrived and hangs; the forearm is being drawn. It is drawn on the
    // end of the arm where the arm is, not where the arm was when it was put on paper.
    moment_when(&mut engine, |engine| {
        come_in(engine, "upper").is_none() && under_way(engine, "fore")
    });
    let now = engine.motions_now();
    assert_matrix(now["upper"].matrix, hangs, "the arm, arrived");
    let fore = now
        .get("fore")
        .expect("what is coming in is carried by what it is pinned to");
    assert_matrix(
        fore.matrix,
        hangs,
        "the arm's whole matrix, and nothing of its own: its act has not begun",
    );
    assert!(!fore.hidden && fore.points.is_none());
    // What has not begun is in no picture, and is not moved.
    assert_eq!(come_in(&engine, "hand"), Some(0.0));
    assert!(!now.contains_key("hand"), "not begun: {:?}", now.keys());

    // The forearm has arrived and is level again; the hand is coming in, on the end of it
    // — through a thing that has arrived and one before it.
    moment_when(&mut engine, |engine| {
        come_in(engine, "fore").is_none() && under_way(engine, "hand")
    });
    let now = engine.motions_now();
    assert_matrix(now["fore"].matrix, level, "the forearm, arrived");
    assert_matrix(
        now.get("hand").expect("the hand, coming in").matrix,
        level,
        "the hand is where the forearm has it",
    );

    // A thing coming in pinned to one that is coming in, pinned to one that moves: both
    // are carried. Here they start together — and the forearm's own act, which would turn
    // it level, has not begun: it carries the hand as it is drawn.
    let mut together = arm_drawn_part_by_part();
    together[2] = acting(together[2].clone(), &[turn_at(0.0, -90.0)]);
    for part in &mut together[2..] {
        part.enter = Some(Entrance {
            with: Some(true),
            ..Entrance::default()
        });
    }
    together[1].enter = Some(Entrance {
        kind: Some(EnterKind::None),
        ..Entrance::default()
    });
    let mut engine = engine_with_scene(together);
    moment_when(&mut engine, |engine| {
        come_in(engine, "upper").is_none() && under_way(engine, "fore") && under_way(engine, "hand")
    });
    let now = engine.motions_now();
    assert_matrix(now["fore"].matrix, hangs, "coming in, on the arm");
    assert_matrix(
        now.get("hand")
            .expect("carried through a thing that is itself coming in")
            .matrix,
        hangs,
        "coming in, on the forearm that is coming in",
    );

    // Nothing it is pinned to does anything: a thing coming in is not among what moves.
    let mut still = two_part_arm();
    still.push(acting(
        inside(box_at(700.0, 100.0, 50.0, 50.0), "other"),
        &[turn_at(0.0, 30.0)],
    ));
    let mut engine = engine_with_scene(still);
    moment_when(&mut engine, |engine| {
        come_in(engine, "upper").is_none() && under_way(engine, "fore")
    });
    assert!(
        !engine.motions_now().contains_key("fore"),
        "nothing carries it"
    );
}

#[test]
fn a_pose_carries_what_is_pinned_though_it_arrives_after_that_moment() {
    // The act is done the moment the upper arm arrives, when neither the forearm nor the
    // hand has been drawn yet. At rest all three are on the board: all three are posed.
    let mut engine = engine_with_scene(arm_drawn_part_by_part());
    engine.select(vec!["upper".into()]);
    engine.preview_act(Some(0), None);
    let pose = engine.motions_now();
    let hangs = turned_about([300.0, 300.0], 90.0);
    let mut posed: Vec<&str> = pose.keys().map(String::as_str).collect();
    posed.sort_unstable();
    assert_eq!(
        posed,
        ["fore", "hand", "upper"],
        "everything pinned to it, whenever it arrives"
    );
    for part in ["upper", "fore", "hand"] {
        assert_matrix(pose[part].matrix, hangs, part);
    }
    // And a forearm that has an act of its own is not shown doing it before it is there:
    // it is carried as it is drawn.
    let mut scene = arm_drawn_part_by_part();
    scene[2] = acting(scene[2].clone(), &[turn_at(0.0, -90.0)]);
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["upper".into()]);
    engine.preview_act(Some(0), None);
    let pose = engine.motions_now();
    assert_matrix(
        pose["fore"].matrix,
        hangs,
        "its own act has not begun at that moment",
    );
    assert_matrix(
        pose["hand"].matrix,
        hangs,
        "nor is it handed on to what is pinned to it",
    );
}

// ---------------------------------------------------------------------------------------
// What the review found
// ---------------------------------------------------------------------------------------

/// A body from (230, 260) to (310, 340), and an arm of 21 samples from its shoulder at
/// (300, 300), inside the body, level to (500, 300).
fn body_and_long_arm() -> Vec<DrawElement> {
    vec![
        scene_frame(),
        inside(filled(box_at(230.0, 260.0, 80.0, 80.0)), "body"),
        inside(limb(300.0, 300.0, 200.0, 21), "arm"),
    ]
}

/// The strokes on the board other than `known`: the pieces cuts have made.
fn pieces_but(engine: &DrawEngine, known: &[&str]) -> Vec<DrawElement> {
    live(engine)
        .into_iter()
        .filter(|element| {
            element.kind == DrawElementType::Freedraw && !known.contains(&element.id.as_str())
        })
        .collect()
}

#[test]
fn a_joint_put_in_nearer_the_root_takes_with_it_what_was_pinned_past_it() {
    let mut engine = engine_with_scene(body_and_long_arm());
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(301.0, 300.0), JointPlaced::End);
    // The wrist FIRST, then the elbow: not outwards, as the guide does it.
    assert!(engine.cut_joint_at(450.0, 300.0), "the wrist");
    let hand = pieces_but(&engine, &["arm"]).remove(0);
    assert_eq!(
        hand.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    engine.select(vec!["arm".into()]);
    engine.drain_events();
    let before = drawing(&engine);
    assert!(engine.cut_joint_at(400.0, 300.0), "the elbow");
    let fore = pieces_but(&engine, &["arm", hand.id.as_str()]).remove(0);

    // Three pieces, each on the end of the one before it.
    let upper = element_of(&engine, "arm");
    let hand = element_of(&engine, &hand.id);
    let spans = |piece: &DrawElement| {
        let points = world_points(piece);
        (points[0][0], points[points.len() - 1][0])
    };
    assert_eq!(
        (spans(&upper), spans(&fore), spans(&hand)),
        ((300.0, 400.0), (400.0, 450.0), (450.0, 500.0))
    );
    assert_eq!(
        upper.joint.as_ref().expect("a joint").to.as_deref(),
        Some("body")
    );
    assert_eq!(
        fore.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    assert_eq!(
        hand.joint.as_ref().expect("a joint").to.as_deref(),
        Some(fore.id.as_str()),
        "the hand's wrist is on the forearm now: it is pinned to the forearm"
    );
    assert_at(
        joint_in_world(&hand).expect("a joint"),
        [450.0, 300.0],
        "and its joint has not moved",
    );
    let delta = engine.drain_events().scene_delta.expect("it syncs");
    assert_eq!(
        delta.updated.len(),
        3,
        "the root, the new piece, and the hand that was pinned again"
    );

    // Bent a quarter turn at the elbow, the hand is on the end of the forearm.
    engine.select(vec![fore.id.clone()]);
    assert_eq!(engine.add_act(), Some(0));
    engine.set_act(
        0,
        ActPatch {
            over: Some(0.0),
            turn: Some(90.0),
            ..ActPatch::default()
        },
    );
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_at(
        put(now[fore.id.as_str()].matrix, [450.0, 300.0]),
        [400.0, 350.0],
        "the forearm's wrist end, a quarter turn about the elbow",
    );
    assert_at(
        put(now[hand.id.as_str()].matrix, [450.0, 300.0]),
        [400.0, 350.0],
        "the hand's wrist is on it",
    );
    engine.undo();
    engine.undo();
    engine.undo();
    assert_eq!(
        drawing(&engine),
        before,
        "the cut and the pin are one step of undo"
    );

    // The other way round: the root is the LAST end's side, and what is pinned before
    // the cut is what goes to the far piece.
    let mut scene = body_and_long_arm();
    scene[1] = inside(filled(box_at(490.0, 260.0, 80.0, 80.0)), "body");
    scene.push(pinned(
        inside(box_at(340.0, 290.0, 20.0, 20.0), "band"),
        10.0,
        10.0,
        "arm",
    ));
    scene.push(pinned(
        inside(box_at(440.0, 290.0, 20.0, 20.0), "watch"),
        10.0,
        10.0,
        "arm",
    ));
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(400.0, 300.0), JointPlaced::Cut);
    let far = pieces_but(&engine, &["arm"]).remove(0);
    assert_eq!(
        spans(&element_of(&engine, "arm")),
        (400.0, 500.0),
        "the half on the body is the root"
    );
    assert_eq!(
        joint_of(&engine, "band").expect("a joint").to.as_deref(),
        Some(far.id.as_str()),
        "at 350, on the far piece"
    );
    assert_eq!(
        joint_of(&engine, "watch").expect("a joint").to.as_deref(),
        Some("arm"),
        "at 450, on the root still"
    );
}

#[test]
fn a_point_that_is_not_one_places_nothing_and_writes_nothing() {
    let mut scene = two_part_arm();
    scene[2] = acting(scene[2].clone(), &[turn_at(0.0, 30.0)]);
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["fore".into()]);
    engine.drain_events();
    let before = engine.export_json();
    for (sx, sy) in [
        (f64::NAN, 300.0),
        (300.0, f64::NAN),
        (f64::INFINITY, 300.0),
        (300.0, f64::NEG_INFINITY),
    ] {
        assert_eq!(
            engine.set_joint_at(sx, sy),
            JointPlaced::Nothing,
            "{sx} {sy}"
        );
        assert!(!engine.cut_joint_at(sx, sy), "{sx} {sy}");
        assert!(!engine.pin_to_at(sx, sy), "{sx} {sy}");
        assert!(!engine.aim_act_at(0, sx, sy), "{sx} {sy}");
        assert!(!engine.reach_act_at(0, sx, sy), "{sx} {sy}");
    }
    assert_eq!(engine.export_json(), before, "nothing was written");
    assert_eq!(
        acts_of(&engine, "fore")[0].turn,
        Some(30.0),
        "the act's turn is as it was"
    );
    assert!(
        engine.drain_events().scene_delta.is_none(),
        "and the host is told of nothing"
    );
    // What is written can be read back: no number of a joint is ever `null`.
    let written: serde_json::Value =
        serde_json::from_str(&engine.export_json()).expect("a document");
    let back: Vec<DrawElement> =
        serde_json::from_value(written["elements"].clone()).expect("the scene reads back");
    assert_eq!(back.len(), 3);
    assert!(!Joint::at(f64::NAN, 0.0).is_place());
    assert!(!Joint::at(0.0, f64::INFINITY).is_place());
    assert!(Joint::at(0.0, -3.5).is_place());
}

/// Three boxes of one group, each with the group's one joint at (300, 320) in the world
/// and the same act: a quarter turn over 400 ms.
fn trio() -> Vec<DrawElement> {
    let part = |id: &str, x: f64| {
        let mut part = acting(
            jointed(
                inside(box_at(x, 100.0, 40.0, 40.0), id),
                300.0 - x,
                320.0 - 100.0,
            ),
            &[rising(0.0, 90.0)],
        );
        part.group_ids = vec!["trio".into()];
        part
    };
    vec![
        scene_frame(),
        part("a", 100.0),
        part("b", 200.0),
        part("c", 300.0),
    ]
}

#[test]
fn a_group_given_acts_does_them_as_one_from_when_the_last_of_it_arrived() {
    // They arrive 150 ms apart, as strokes of one drawing do.
    let scene = trio();
    let arrived = |t: f64| {
        move |element: &DrawElement| {
            let at = match element.id.as_str() {
                "a" => 0.0,
                "b" => 150.0,
                "c" => 300.0,
                _ => return None,
            };
            (t >= at).then_some(t - at)
        }
    };
    // 500 ms: the last of it came 200 ms ago, half way through the act — 45 degrees,
    // every one of them, about the one joint. Read member by member they were 90, 78
    // and 45 degrees: a group fanned out.
    let now = scene_motion_since(scene.iter(), arrived(500.0), 0.0);
    for id in ["a", "b", "c"] {
        assert_matrix(
            now[id].matrix,
            turned_about([300.0, 320.0], 45.0),
            format!("{id}, 200 ms after the last of the group arrived"),
        );
    }
    // Before the last of it has come, none of it has begun.
    let now = scene_motion_since(scene.iter(), arrived(250.0), 0.0);
    for id in ["a", "b"] {
        assert!(
            now.get(id).is_none_or(|moved| moved.matrix == STILL),
            "{id}: the group is not all there yet"
        );
    }
    let now = scene_motion_since(scene.iter(), arrived(700.0), 0.0);
    for id in ["a", "b", "c"] {
        assert_matrix(
            now[id].matrix,
            turned_about([300.0, 320.0], 90.0),
            format!("{id}, done"),
        );
    }

    // Played by the engine, with the entrances it has: at every moment the three are
    // turned alike.
    let mut engine = engine_with_scene(trio());
    let mut turned = false;
    for step in 0..120 {
        engine.set_playback(FRAME, f64::from(step) * 25.0);
        let now = engine.motions_now();
        let turn = |id: &str| now.get(id).map_or(0.0, |moved| degrees_of(moved.matrix));
        assert_near(turn("b"), turn("a"), format!("b beside a at step {step}"));
        assert_near(turn("c"), turn("a"), format!("c beside a at step {step}"));
        turned |= turn("a") > 89.0;
    }
    assert!(turned, "and it got there");
    engine.clear_playback();

    // Looked at, at rest: the act done, on every member.
    engine.select(vec!["a".into(), "b".into(), "c".into()]);
    engine.preview_act(Some(0), None);
    let pose = engine.motions_now();
    for id in ["a", "b", "c"] {
        assert_matrix(
            pose[id].matrix,
            turned_about([300.0, 320.0], 90.0),
            format!("{id}, in the pose"),
        );
    }
}

#[test]
fn a_group_with_no_joint_acts_about_the_middle_of_all_of_it() {
    let act = turn_at(0.0, 90.0);
    let part = |id: &str, x: f64, acts: &[Act]| {
        let mut part = acting(inside(box_at(x, 100.0, 60.0, 60.0), id), acts);
        part.group_ids = vec!["pair".into()];
        part
    };
    // The box round both is (100, 100) to (360, 160): its middle is (230, 130).
    let scene = [
        scene_frame(),
        part("a", 100.0, &[act]),
        part("b", 300.0, &[act]),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    for id in ["a", "b"] {
        assert_matrix(
            now[id].matrix,
            turned_about([230.0, 130.0], 90.0),
            format!("{id}: the group turns, not each box on its own middle"),
        );
    }

    // Acts that differ are each thing's own, as they always were.
    let scene = [
        scene_frame(),
        part("a", 100.0, &[act]),
        part("b", 300.0, &[turn_at(0.0, 45.0)]),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_matrix(
        now["a"].matrix,
        turned_about([130.0, 130.0], 90.0),
        "a, about its own middle",
    );
    assert_matrix(
        now["b"].matrix,
        turned_about([330.0, 130.0], 45.0),
        "b, about its own",
    );
    // And so are the acts of one member of a group whose other members have none.
    let mut still = inside(box_at(300.0, 100.0, 60.0, 60.0), "b");
    still.group_ids = vec!["pair".into()];
    let scene = [scene_frame(), part("a", 100.0, &[act]), still];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_matrix(
        now["a"].matrix,
        turned_about([130.0, 130.0], 90.0),
        "one member",
    );
    assert!(!now.contains_key("b"));

    // A figure whose arm is pinned to its body, the whole of it given one act: the arm
    // has the act through the body — once.
    let jump = Act {
        over: Some(0.0),
        dy: Some(-50.0),
        ..Act::new(0.0)
    };
    let mut body = acting(inside(crate_box(), "body"), &[jump]);
    let mut arm = acting(
        pinned(
            inside(box_at(180.0, 220.0, 60.0, 10.0), "arm"),
            0.0,
            5.0,
            "body",
        ),
        &[jump],
    );
    body.group_ids = vec!["figure".into()];
    arm.group_ids = vec!["figure".into()];
    let scene = [scene_frame(), body, arm];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_matrix(now["body"].matrix, shifted(0.0, -50.0), "the body jumps");
    assert_matrix(
        now["arm"].matrix,
        shifted(0.0, -50.0),
        "and the arm with it, not twice as far",
    );

    // A hidden group is hidden, every member of it, and its acts are aimed as one.
    let gone = Act {
        seen: Some(false),
        ..Act::new(0.0)
    };
    let scene = [
        scene_frame(),
        part("a", 100.0, &[gone]),
        part("b", 300.0, &[gone]),
    ];
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert!(now["a"].hidden && now["b"].hidden);
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        part("a", 100.0, &[act]),
        part("b", 300.0, &[act]),
    ]);
    engine.select(vec!["a".into(), "b".into()]);
    // Pointed straight up from the middle, (230, 130): the group's tip — one of the four
    // corners of its box, each as far from the middle as the others — is straight above
    // the middle, and the middle has not moved.
    assert!(engine.aim_act_at(0, 230.0, 0.0));
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    assert_at(
        put(now["a"].matrix, [230.0, 130.0]),
        [230.0, 130.0],
        "aimed about the middle of the group",
    );
    let far = 130f64.hypot(30.0);
    let above = [
        [100.0, 100.0],
        [360.0, 100.0],
        [360.0, 160.0],
        [100.0, 160.0],
    ]
    .into_iter()
    .map(|corner| put(now["a"].matrix, corner))
    .any(|at| (at[0] - 230.0).abs() < 1e-6 && (at[1] - (130.0 - far)).abs() < 1e-6);
    assert!(above, "a corner of the group is straight above its middle");
    assert_matrix(now["b"].matrix, now["a"].matrix, "b with it");
}

/// A body from (200, 250) to (300, 350) and an arm from its shoulder, (300, 300), level
/// to (400, 300), that lifts its hand: 60 degrees up and 10 to the right, at once.
fn figure_that_lifts_its_arm() -> Vec<DrawElement> {
    let lift = Act {
        over: Some(0.0),
        turn: Some(-60.0),
        dx: Some(10.0),
        ..Act::new(0.0)
    };
    vec![
        scene_frame(),
        inside(filled(box_at(200.0, 250.0, 100.0, 100.0)), "body"),
        acting(
            pinned(
                inside(limb(300.0, 300.0, 100.0, 5), "arm"),
                0.0,
                0.0,
                "body",
            ),
            &[lift],
        ),
    ]
}

/// Where the far end of the arm is in its pose.
fn posed_hand(engine: &DrawEngine) -> [f64; 2] {
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    let arm = element_of(engine, "arm");
    let joint = joint_in_world(&arm).expect("a joint");
    put(now["arm"].matrix, tip_in_world(&arm, joint))
}

#[test]
fn a_flipped_figure_does_the_mirror_image_of_what_it_did() {
    let mut engine = engine_with_scene(figure_that_lifts_its_arm());
    let up = 100.0 * 60f64.to_radians().sin();
    assert_about(
        posed_hand(&engine),
        [360.0, 300.0 - up],
        "as drawn: the hand is up and to the right of the shoulder",
    );
    engine.select(vec!["body".into(), "arm".into()]);
    engine.drain_events();
    let before = drawing(&engine);

    // Side to side, across the middle of the two, x = 300: the shoulder stays, the arm
    // reaches left — and lifts, up and to the left.
    engine.flip_selection(FlipAxis::Horizontal);
    assert_eq!(
        acts_of(&engine, "arm"),
        vec![Act {
            over: Some(0.0),
            turn: Some(60.0),
            dx: Some(-10.0),
            ..Act::new(0.0)
        }],
        "the turn the other way round, the shift to the other side"
    );
    assert_about(
        posed_hand(&engine),
        [240.0, 300.0 - up],
        "the mirror image of the pose: the hand is still above the shoulder",
    );
    engine.undo();
    assert_eq!(drawing(&engine), before, "in the same step as the flip");
    engine.redo();
    engine.flip_selection(FlipAxis::Horizontal);
    assert_eq!(drawing(&engine), before, "and twice is as it was");

    // Top to bottom, across y = 300: the arm lifts DOWN, which is the mirror of up, and
    // a shift to the right stays to the right.
    engine.flip_selection(FlipAxis::Vertical);
    assert_eq!(
        acts_of(&engine, "arm")[0],
        Act {
            over: Some(0.0),
            turn: Some(60.0),
            dx: Some(10.0),
            ..Act::new(0.0)
        }
    );
    assert_about(posed_hand(&engine), [360.0, 300.0 + up], "upside down");
}

#[test]
fn what_a_thing_does_is_turned_over_with_it_when_a_resize_turns_it_over() {
    let does = Act {
        over: Some(0.0),
        turn: Some(30.0),
        dx: Some(5.0),
        dy: Some(7.0),
        ..Act::new(0.0)
    };
    let mirrored = |turn: f64, dx: f64, dy: f64| Act {
        turn: Some(turn),
        dx: Some(dx),
        dy: Some(dy),
        ..does
    };
    // One box, its right side dragged through its left in three moves: mirrored side to
    // side once, however many moves it took.
    let arm = acting(inside(box_at(100.0, 100.0, 200.0, 60.0), "arm"), &[does]);
    let mut engine = engine_with_scene(vec![scene_frame(), arm]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    let east = handle_of(&element_of(&engine, "arm"), HandleKind::E);
    drag_by(&mut engine, east, -300.0, 0.0, 3);
    assert_eq!(element_of(&engine, "arm").width, -100.0, "turned over");
    assert_eq!(
        acts_of(&engine, "arm"),
        vec![mirrored(-30.0, -5.0, 7.0)],
        "its turn and its shift across, mirrored; its shift down is not"
    );
    engine.undo();
    assert_eq!(acts_of(&engine, "arm"), vec![does], "one step");
    // Not turned over: nothing of what it does changes.
    let east = handle_of(&element_of(&engine, "arm"), HandleKind::E);
    drag_by(&mut engine, east, 100.0, 0.0, 4);
    assert_eq!(acts_of(&engine, "arm"), vec![does], "only made wider");

    // A stroke, by its corner through the corner opposite in five moves: over both
    // ways, which is half a turn — the turn stands, the shift is the other way.
    let mut stroke = zigzag("arm", 100.0, 300.0);
    stroke.acts = Some(vec![does]);
    let mut engine = engine_with_scene(vec![scene_frame(), stroke]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["arm".into()]);
    let corner = handle_of(&element_of(&engine, "arm"), HandleKind::Se);
    drag_by(&mut engine, corner, -500.0, -150.0, 5);
    assert_eq!(
        acts_of(&engine, "arm"),
        vec![mirrored(30.0, -5.0, -7.0)],
        "over both ways"
    );

    // A selection of two, by its frame's corner (8 px out of (500, 220)) through the
    // left side and no further up: side to side only, both of them.
    let boxed = acting(inside(box_at(100.0, 100.0, 100.0, 50.0), "box"), &[does]);
    let mut stroke = zigzag("arm", 300.0, 200.0);
    stroke.acts = Some(vec![does]);
    let mut engine = engine_with_scene(vec![scene_frame(), boxed, stroke]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["box".into(), "arm".into()]);
    drag_by(&mut engine, Point { x: 508.0, y: 228.0 }, -800.0, 0.0, 4);
    for id in ["box", "arm"] {
        assert_eq!(
            acts_of(&engine, id),
            vec![mirrored(-30.0, -5.0, 7.0)],
            "{id}: the selection turned over side to side"
        );
    }

    // In its own box: a thing standing on end, mirrored along its own length, has its
    // shift mirrored along that — which on the board is up and down.
    assert_eq!(
        draw_engine::acts_turned_over(&[does], true, false, std::f64::consts::FRAC_PI_2)
            .into_iter()
            .map(|act| (act.turn(), act.dx().round(), act.dy().round()))
            .collect::<Vec<_>>(),
        vec![(-30.0, 5.0, -7.0)]
    );
    assert_eq!(
        draw_engine::acts_turned_over(&[does], false, false, 1.0),
        vec![does],
        "not turned over at all"
    );
}

#[test]
fn a_thing_in_no_scene_is_shown_in_the_pose_of_its_act() {
    let mut loose_box = acting(crate_box(), &[turn_at(0.0, 90.0)]);
    loose_box.id = "box".into();
    assert_eq!(loose_box.frame_id, None, "in no scene");
    let mut engine = engine_with_scene(vec![scene_frame(), loose_box]);
    engine.select(vec!["box".into()]);
    engine.drain_events();
    let before = engine.export_json();

    engine.preview_act(Some(0), None);
    let pose = engine.motions_now();
    assert_matrix(
        pose.get("box").expect("it is shown in its pose").matrix,
        turned_about(CENTRE, 90.0),
        "the act, done",
    );
    // A value being tried, and a thing hidden.
    let tried = ActPatch {
        turn: Some(-45.0),
        ..ActPatch::default()
    };
    engine.preview_act(Some(0), Some(tried));
    assert_matrix(
        engine.motions_now()["box"].matrix,
        turned_about(CENTRE, -45.0),
        "a draft",
    );
    let hidden = ActPatch {
        seen: Some(false),
        ..ActPatch::default()
    };
    engine.preview_act(Some(0), Some(hidden));
    assert!(engine.motions_now()["box"].hidden, "hidden, in the pose");
    engine.preview_act(None, None);
    assert!(engine.motions_now().is_empty());
    assert_eq!(engine.export_json(), before, "a way of looking");

    // It is still never played: a show is of scenes.
    engine.set_playback(FRAME, 5_000.0);
    assert!(!engine.motions_now().contains_key("box"));
}

#[test]
fn a_thing_is_picked_up_where_its_pose_shows_it() {
    // The upper arm hangs straight down in its pose: the forearm, level from (400, 300)
    // to (500, 300) as drawn, is shown from (300, 400) down to (300, 500).
    let mut scene = two_part_arm();
    scene[1] = acting(scene[1].clone(), &[turn_at(0.0, 90.0)]);
    let mut engine = engine_with_scene(scene);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["upper".into()]);
    let hit = |engine: &DrawEngine, x: f64, y: f64| engine.hit_test(x, y, 6.0).map(|hit| hit.id);

    assert_eq!(
        hit(&engine, 450.0, 300.0).as_deref(),
        Some("fore"),
        "at rest"
    );
    assert_eq!(hit(&engine, 300.0, 450.0), None, "at rest: nothing there");
    engine.preview_act(Some(0), None);
    assert_eq!(
        hit(&engine, 300.0, 450.0).as_deref(),
        Some("fore"),
        "in the pose: where it is shown"
    );
    assert_eq!(
        hit(&engine, 450.0, 300.0),
        None,
        "and not where it was drawn, where nothing is shown"
    );
    assert_eq!(hit(&engine, 300.0, 350.0).as_deref(), Some("upper"));

    // A click there selects it, and the pose is let go: it is where it was drawn again,
    // selected.
    engine.begin_pointer(300.0, 450.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection(), vec!["fore".to_string()]);
    assert_eq!(engine.previewed_act(), None, "the press let the pose go");
    assert!(engine.motions_now().is_empty());

    // A click on bare paper while a pose is shown — where the forearm was drawn, and is
    // not shown — selects nothing.
    engine.select(vec!["upper".into()]);
    engine.preview_act(Some(0), None);
    engine.begin_pointer(450.0, 300.0, false, false);
    engine.end_pointer();
    assert_eq!(engine.get_selection(), Vec::<String>::new());
    assert_eq!(engine.previewed_act(), None);

    // A press on the very thing that is selected changes no selection, and lets the
    // pose go all the same: the board is the drawing again.
    engine.select(vec!["upper".into()]);
    engine.preview_act(Some(0), None);
    engine.begin_pointer(300.0, 350.0, false, false);
    assert_eq!(
        engine.previewed_act(),
        None,
        "any press lets the pose go, and at the press: nothing is dragged in a pose"
    );
    engine.end_pointer();
    assert_eq!(engine.get_selection(), vec!["upper".to_string()]);

    // A thing hidden in the pose is not there to be picked up.
    engine.select(vec!["upper".into()]);
    engine.set_act(
        0,
        ActPatch {
            turn: Some(0.0),
            seen: Some(false),
            ..ActPatch::default()
        },
    );
    engine.preview_act(Some(0), None);
    assert_eq!(hit(&engine, 350.0, 300.0), None, "hidden");
    assert_eq!(
        hit(&engine, 450.0, 300.0).as_deref(),
        Some("fore"),
        "what is pinned to it is shown, and is there"
    );
}

#[test]
fn a_show_has_no_selection_drawn_over_it() {
    let mut scene = two_part_arm();
    scene[1] = acting(scene[1].clone(), &[turn_at(0.0, 90.0)]);
    scene.push(inside(box_at(600.0, 100.0, 80.0, 60.0), "box"));
    // A line of two points from (100, 100) to (300, 100): it is edited by its points.
    scene.push(level_line());
    let mut engine = engine_with_scene(scene);
    engine.set_tool(DrawTool::Select);
    let chrome = |engine: &DrawEngine| {
        let view = engine.paint_view();
        (
            view.selected.len(),
            view.group_box.is_some(),
            view.linear_handles.len(),
            view.radius_handles.len(),
        )
    };

    engine.select(vec!["upper".into(), "fore".into(), "box".into()]);
    assert_eq!(
        chrome(&engine),
        (3, true, 0, 0),
        "at rest: traced and framed"
    );
    engine.set_playback(FRAME, 5_000.0);
    assert_eq!(
        chrome(&engine),
        (0, false, 0, 0),
        "played: no second figure traced where the first one rests"
    );
    assert_eq!(engine.get_selection().len(), 3, "the selection stands");
    engine.clear_playback();
    assert_eq!(chrome(&engine), (3, true, 0, 0), "the show let go: back");

    // One thing: its frame, its point handles, its corner handles.
    engine.select(vec!["arm".into()]);
    let at_rest = chrome(&engine);
    assert_eq!(at_rest.0, 1, "a line");
    assert!(at_rest.2 >= 2, "and its points: {at_rest:?}");
    engine.set_playback(FRAME, 5_000.0);
    assert_eq!(chrome(&engine), (0, false, 0, 0));
    engine.clear_playback();
    engine.select(vec!["box".into()]);
    assert_eq!(chrome(&engine).3, 4, "a box's corners");
    engine.set_playback(FRAME, 5_000.0);
    assert_eq!(chrome(&engine), (0, false, 0, 0));
}

#[test]
fn a_frame_looks_the_selection_up_and_does_not_walk_the_board_for_it() {
    let walks = |engine: &DrawEngine| {
        let before = draw_engine::scene::store::scene_walks();
        engine.paint_view();
        draw_engine::scene::store::scene_walks() - before
    };
    let mut engine = engine_with_scene(two_part_arm());
    let bare = walks(&engine);
    engine.select(vec!["fore".into()]);
    assert_eq!(walks(&engine), bare);
}

/// What is found by looking up is told in the order of the scene, and each once.
#[test]
fn the_marks_of_a_selection_are_in_the_order_of_the_scene() {
    let at = |x: f64| box_at(x, 100.0, 40.0, 40.0);
    let held = || {
        vec![
            inside(box_at(500.0, 300.0, 100.0, 100.0), "first"),
            inside(box_at(700.0, 300.0, 100.0, 100.0), "last"),
            pinned(inside(at(100.0), "a"), 0.0, 0.0, "last"),
            pinned(inside(at(200.0), "b"), 0.0, 0.0, "first"),
            pinned(inside(at(300.0), "c"), 0.0, 0.0, "last"),
        ]
    };
    let mut drawn = held();
    let mut name = text_at(300.0, 100.0, 20.0, 20.0);
    (name.id, name.container_id) = ("name".into(), Some("c".into()));
    drawn[4].bound_text_id = Some("name".into());
    let mut word = text_at(700.0, 300.0, 20.0, 20.0);
    (word.id, word.container_id) = ("word".into(), Some("last".into()));
    drawn[1].bound_text_id = Some("word".into());
    drawn.extend([name, word]);
    let mut engine = engine_with_scene(drawn);
    let walks = |engine: &DrawEngine| {
        let before = draw_engine::scene::store::scene_walks();
        engine.paint_view();
        draw_engine::scene::store::scene_walks() - before
    };
    let bare = walks(&engine);

    engine.select(vec!["name".into(), "b".into(), "a".into()]);
    assert_eq!(walks(&engine), bare, "the board is not walked for it");
    let xs: Vec<f64> = marks(&engine).iter().map(|mark| mark.at.x).collect();
    assert_eq!(xs, [100.0, 200.0, 300.0]);
    let pinned_to = |engine: &DrawEngine| -> Vec<String> {
        let view = engine.paint_view();
        view.pinned_to.iter().map(|el| el.id.clone()).collect()
    };
    assert_eq!(pinned_to(&engine), ["last", "first"], "each once");

    engine.select(vec!["c".into(), "b".into(), "word".into()]);
    assert_eq!(pinned_to(&engine), ["first"], "its label selected is it");
}

#[test]
fn what_a_selected_joint_is_pinned_to_is_handed_to_the_painter_to_outline() {
    let held = |engine: &DrawEngine| -> Vec<String> {
        engine
            .paint_view()
            .pinned_to
            .iter()
            .map(|element| element.id.clone())
            .collect()
    };
    let mut engine = engine_with_scene(two_part_arm());
    assert!(held(&engine).is_empty(), "nothing selected");
    engine.select(vec!["upper".into()]);
    assert!(held(&engine).is_empty(), "pinned to nothing");
    engine.select(vec!["fore".into()]);
    assert_eq!(held(&engine), ["upper"], "the thing its joint names");
    engine.select(vec!["upper".into(), "fore".into()]);
    assert!(
        held(&engine).is_empty(),
        "what holds it is selected with it: it is traced as selected already"
    );

    // Not in an export, not in a show, and not once what held it is gone.
    engine.select(vec!["fore".into()]);
    let drawing = engine.get_scene();
    let all: Vec<&DrawElement> = drawing.iter().collect();
    let frame = engine.export_frame(&ExportOptions::default());
    assert!(engine.export_view_of(&frame, &all).pinned_to.is_empty());
    engine.set_playback(FRAME, 5_000.0);
    assert!(held(&engine).is_empty(), "a show has no editor over it");
    engine.clear_playback();
    assert_eq!(held(&engine), ["upper"]);
    engine.select(vec!["upper".into()]);
    engine.delete_selection();
    engine.select(vec!["fore".into()]);
    assert!(held(&engine).is_empty(), "its pin gone");

    // Two things pinned to one: it is outlined once.
    let mut scene = two_part_arm();
    scene.push(pinned(
        inside(box_at(390.0, 290.0, 20.0, 20.0), "band"),
        10.0,
        10.0,
        "upper",
    ));
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["fore".into(), "band".into()]);
    assert_eq!(held(&engine), ["upper"]);
}

#[test]
fn a_preset_that_is_a_way_of_moving_leaves_what_the_thing_does_once() {
    let mut scene = two_part_arm();
    scene[2] = acting(scene[2].clone(), &[rising(0.0, -47.0)]);
    scene[2].acts_every = Some(3000.0);
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["fore".into()]);
    engine.drain_events();
    let before = drawing(&engine);

    // The motions said and the acts left: a wag on an arm that points.
    let wag = [Motion::new(MotionKind::Swing)];
    engine.set_animation_trailing(Some(&wag), None, None, Some(120.0));
    let fore = element_of(&engine, "fore");
    assert_eq!(fore.motion, Some(wag.to_vec()));
    assert_eq!(fore.acts, Some(vec![rising(0.0, -47.0)]), "it still points");
    assert_eq!(fore.acts_every, Some(3000.0), "as often as it did");
    assert_eq!(fore.joint.expect("a joint").loose, Some(120.0));
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();

    // The acts said and the motions left: a nod on a head that sways.
    let nod = [rising(0.0, 12.0), Act::new(600.0)];
    engine.set_animation_trailing(None, Some(&nod), Some(2400.0), None);
    let fore = element_of(&engine, "fore");
    assert_eq!(fore.motion, Some(wag.to_vec()), "it still wags");
    assert_eq!(fore.acts, Some(nod.to_vec()));
    assert_eq!(fore.acts_every, Some(2400.0));

    // Both said, as nothing: still.
    engine.set_animation_trailing(Some(&[]), Some(&[]), None, Some(0.0));
    let fore = element_of(&engine, "fore");
    assert_eq!(
        (fore.motion, fore.acts, fore.acts_every),
        (None, None, None)
    );
    // And neither said changes neither.
    let before = drawing(&engine);
    engine.set_animation_trailing(None, None, Some(900.0), None);
    assert_eq!(drawing(&engine), before);
}

#[test]
fn an_arm_begun_inside_a_body_drawn_by_hand_is_pinned_to_the_body() {
    // The body is a loop with no colour, 50 round (400, 300); the arm starts in the
    // middle of it and goes out to the right, through its line at (450, 300).
    let mut arm = inside(limb(400.0, 300.0, 200.0, 21), "arm");
    arm.stroke_width = 2.0;
    let scene = vec![scene_frame(), ring("body", 400.0, 300.0, None), arm];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    // "Where it leaves the body": on the arm's own line, so it is cut there — and the
    // piece left inside the body, whose end touches nothing but the body's inside, is
    // the root, pinned to the body.
    assert_eq!(engine.set_joint_at(450.0, 300.0), JointPlaced::Cut);
    let root = element_of(&engine, "arm");
    assert_eq!(world_points(&root).first(), Some(&[400.0, 300.0]));
    assert_eq!(world_points(&root).last(), Some(&[450.0, 300.0]));
    assert_eq!(
        root.joint.as_ref().expect("a joint").to.as_deref(),
        Some("body"),
        "the stub in the body goes with the body"
    );
    let far = pieces_but(&engine, &["arm", "body"]).remove(0);
    assert_eq!(
        far.joint.as_ref().expect("a joint").to.as_deref(),
        Some("arm")
    );
    // The body bobs: the stub and the arm go with it.
    engine.select(vec!["body".into()]);
    engine.set_motion_at(0, Some(MotionKind::Bob), None, None, None, None, None, None);
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 350.0);
    for id in ["body", "arm", far.id.as_str()] {
        assert_matrix(now[id].matrix, shifted(0.0, -6.0), id);
    }

    // The shoulder itself, clicked on the arm's end in the middle of the body: on that
    // end, and the body's.
    let mut arm = inside(limb(400.0, 300.0, 200.0, 21), "arm");
    arm.stroke_width = 2.0;
    let scene = vec![scene_frame(), ring("body", 400.0, 300.0, None), arm];
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["arm".into()]);
    assert_eq!(engine.set_joint_at(402.0, 301.0), JointPlaced::End);
    assert_eq!(
        joint_of(&engine, "arm").expect("a joint").to.as_deref(),
        Some("body")
    );
}

#[test]
fn however_a_stroke_is_cut_every_piece_is_pinned_to_the_piece_its_joint_is_on() {
    // A level stroke of 201 samples from (100, 300) to (900, 300), cut 36 times at places
    // drawn from a seed: any piece, anywhere along it, in any order — not only outwards.
    for seed in [1_u32, 7, 2026] {
        let mut draws = Draws(seed);
        let mut engine = engine_with_scene(vec![
            scene_frame(),
            inside(limb(100.0, 300.0, 800.0, 201), "arm"),
        ]);
        let mut cuts = 0;
        for _ in 0..400 {
            if cuts == 36 {
                break;
            }
            let pieces = pieces_but(&engine, &[]);
            let piece =
                &pieces[((draws.next() * pieces.len() as f64) as usize).min(pieces.len() - 1)];
            let points = world_points(piece);
            let (from, to) = (points[0][0], points[points.len() - 1][0]);
            engine.select(vec![piece.id.clone()]);
            let at = draws.between(from.min(to), from.max(to));
            let cut = if cuts == 0 {
                engine.set_joint_at(at, 300.0) == JointPlaced::Cut
            } else {
                engine.cut_joint_at(at, 300.0)
            };
            cuts += usize::from(cut);
        }
        assert_eq!(cuts, 36, "seed {seed}: thirty-six cuts were made");
        let pieces = pieces_but(&engine, &[]);
        assert_eq!(pieces.len(), 37, "seed {seed}");
        let mut roots = 0;
        for piece in &pieces {
            let joint = joint_in_world(piece).expect("every piece has a joint");
            let own = world_points(piece);
            let on = |points: &[[f64; 2]]| {
                points
                    .iter()
                    .any(|end| (end[0] - joint[0]).abs() < 1e-6 && (end[1] - joint[1]).abs() < 1e-6)
            };
            let ends = |points: &[[f64; 2]]| [points[0], points[points.len() - 1]];
            assert!(
                on(&ends(&own)),
                "seed {seed}: a piece's joint is on one of its own ends"
            );
            let Some(to) = piece.joint.as_ref().and_then(|joint| joint.to.clone()) else {
                roots += 1;
                continue;
            };
            let parent = pieces
                .iter()
                .find(|other| other.id == to)
                .expect("pinned to a piece");
            assert!(
                on(&ends(&world_points(parent))),
                "seed {seed}: {} is pinned to {} at {joint:?}, which is not an end of it",
                piece.id,
                parent.id
            );
        }
        assert_eq!(
            roots, 1,
            "seed {seed}: one root, and every other piece hangs from it"
        );
        // And turned at any one joint, the whole of what hangs from it goes with it: the
        // far end of the stroke is where a quarter turn about that joint puts it.
        let turning = &pieces[pieces.len() / 2];
        let joint = joint_in_world(turning).expect("a joint");
        engine.select(vec![turning.id.clone()]);
        assert_eq!(engine.add_act(), Some(0));
        engine.set_act(
            0,
            ActPatch {
                over: Some(0.0),
                turn: Some(90.0),
                ..ActPatch::default()
            },
        );
        let scene = engine.get_scene();
        let now = scene_motion(scene.iter(), |_| true, 0.0);
        // Every piece is either carried by the turn — with exactly its matrix — or still.
        let turned = turned_about(joint, 90.0);
        let mut carried = 0;
        for piece in &pieces {
            if let Some(moved) = now.get(&piece.id) {
                assert_matrix(moved.matrix, turned, format!("seed {seed}: {}", piece.id));
                carried += 1;
            }
        }
        assert!(carried >= 1, "seed {seed}: the piece itself turns");
        // Whatever is carried is one unbroken run of the stroke from the joint outwards (as
        // far as a chain is followed: sixteen pieces, `MAX_CHAIN`).
        let mut spans: Vec<(f64, f64)> = pieces
            .iter()
            .filter(|piece| now.contains_key(&piece.id))
            .map(|piece| {
                let points = world_points(piece);
                let (a, b) = (points[0][0], points[points.len() - 1][0]);
                (a.min(b), a.max(b))
            })
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in spans.windows(2) {
            assert_near(
                pair[0].1,
                pair[1].0,
                format!("seed {seed}: no gap in what turns"),
            );
        }
        let (first, last) = (spans[0].0, spans[spans.len() - 1].1);
        assert!(
            (first - joint[0]).abs() < 1e-6 || (last - joint[0]).abs() < 1e-6,
            "seed {seed}: and begins at the joint it turns about"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Round two: a limb that does not bend, going somewhere, moved by pointing, and the
// selection's frame where a pose shows it
// ---------------------------------------------------------------------------------------

use draw_engine::scene::motion::{taken_up, SWING_DEG};

const HIP: [f64; 2] = [300.0, 200.0];
const KNEE: [f64; 2] = [302.0, 300.0];

fn stiffly(kind: MotionKind) -> Motion {
    Motion {
        stiff: Some(true),
        ..Motion::new(kind)
    }
}

/// A thigh drawn by hand from its hip at (300, 200) to its knee at (302, 300): five
/// points, not in a line, with its joint on the hip.
fn thigh() -> DrawElement {
    jointed(
        inside(
            stroke(
                HIP[0],
                HIP[1],
                &[
                    [0.0, 0.0],
                    [6.0, 25.0],
                    [9.0, 50.0],
                    [7.0, 75.0],
                    [2.0, 100.0],
                ],
            ),
            "thigh",
        ),
        0.0,
        0.0,
    )
}

/// A shin from the knee down, four points, pinned to the thigh at the knee.
fn shin() -> DrawElement {
    pinned(
        inside(
            stroke(
                KNEE[0],
                KNEE[1],
                &[[0.0, 0.0], [-3.0, 30.0], [-4.0, 60.0], [0.0, 90.0]],
            ),
            "shin",
        ),
        0.0,
        0.0,
        "thigh",
    )
}

#[test]
fn what_is_pinned_to_a_stiff_piece_stays_on_its_joint_at_every_millisecond() {
    // A leg with a knee: the thigh swings stiff about the hip; the shin is pinned to it
    // at the knee, trails behind it and swings stiff itself.
    let scene = [
        scene_frame(),
        moving(thigh(), &[stiffly(MotionKind::Swing)]),
        moving(loose(shin(), 120.0), &[stiffly(MotionKind::Swing)]),
    ];
    let mut widest: f64 = 0.0;
    let mut trailed: f64 = 0.0;
    // Every millisecond of two cycles, both having arrived as the clock began.
    for ms in 0..=(2.0 * SWING_MS) as u32 {
        let t = f64::from(ms);
        let now = scene_motion_since(scene.iter(), |_| Some(t), t);
        let (upper, lower) = (&now["thigh"], &now["shin"]);
        assert_eq!(upper.points, None, "at {t}: the thigh is not bent");
        assert_eq!(lower.points, None, "at {t}: nor the shin");
        // The thigh is one matrix: a turn about the hip, by what it has taken up of 20
        // degrees times the sine of the cycle.
        let swung = SWING_DEG[1] * (std::f64::consts::TAU * t / SWING_MS).sin() * taken_up(t);
        assert_matrix(
            upper.matrix,
            turned_about(HIP, swung),
            format!("at {t}: the thigh turns about the hip"),
        );
        // The knee is closed: where the thigh has its far end is where the shin has its
        // joint.
        assert_at(
            put(lower.matrix, KNEE),
            put(upper.matrix, KNEE),
            format!("at {t}: the knee"),
        );
        widest = widest.max((put(upper.matrix, KNEE)[0] - KNEE[0]).abs());
        trailed = trailed.max((degrees_of(lower.matrix) - degrees_of(upper.matrix)).abs());
    }
    assert!(widest > 30.0, "the knee really swings: {widest}");
    assert!(trailed > 15.0, "and the shin really bends at it: {trailed}");

    // What a stiff piece hands down is its matrix and nothing more: a band pinned
    // half-way down the thigh, at (309, 250), is turned exactly as the thigh is — not by
    // the lesser turn a bending line gives its middle.
    let band = pinned(
        inside(box_at(304.0, 245.0, 10.0, 10.0), "band"),
        5.0,
        5.0,
        "thigh",
    );
    let scene = [
        scene_frame(),
        moving(thigh(), &[stiffly(MotionKind::Swing)]),
        band,
    ];
    let now = scene_motion(scene.iter(), |_| true, SWING_MS / 4.0);
    assert_matrix(
        now["band"].matrix,
        turned_about(HIP, SWING_DEG[1]),
        "the band goes through the thigh's matrix",
    );
    assert_matrix(now["band"].matrix, now["thigh"].matrix, "the very same one");
}

/// An act that puts a thing `dx` to the right from `at`, over `over`.
fn travel(at: f64, over: f64, dx: f64) -> Act {
    Act {
        over: Some(over),
        dx: Some(dx),
        ..Act::new(at)
    }
}

/// How far across an act from 1,000 to 3,000 has put a thing 300 away, written out.
fn across(clock: f64) -> f64 {
    let u: f64 = ((clock - 1000.0) / 2000.0).clamp(0.0, 1.0);
    300.0 * u * u * (3.0 - 2.0 * u)
}

fn walking(kind: MotionKind) -> Motion {
    Motion {
        going: Some(true),
        ..stiffly(kind)
    }
}

/// The turn a swing gives a thing at `t` of the show, in degrees, at full reach.
fn swung(t: f64) -> f64 {
    SWING_DEG[1] * (std::f64::consts::TAU * t / SWING_MS).sin()
}

#[test]
fn a_leg_is_going_where_what_it_is_pinned_to_is_going_on_that_things_own_clock() {
    // A body that an act carries 300 to the right from 1,000 to 3,000 ms after IT
    // arrived, and a leg pinned to it that swings only while it is going somewhere.
    let body = acting(
        inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "body"),
        &[travel(1000.0, 2000.0, 300.0)],
    );
    let mut leg = moving(thigh(), &[walking(MotionKind::Swing)]);
    leg.joint = Some(Joint {
        to: Some("body".into()),
        ..Joint::at(0.0, 0.0)
    });
    let scene = [scene_frame(), body, leg];
    // The leg arrives as the clock begins, the body 500 ms later: the body's travel is
    // from 1,500 to 3,500 of the show.
    let arrived = |t: f64| {
        move |element: &DrawElement| match element.id.as_str() {
            "thigh" => Some(t),
            "body" => (t >= 500.0).then_some(t - 500.0),
            _ => None,
        }
    };
    let at = |t: f64| scene_motion_since(scene.iter(), arrived(t), t);

    // 1,250: by the leg's own clock the travel would have begun. By the body's it has
    // not, and the body is whose travel it is: the leg hangs still.
    let now = at(1250.0);
    assert_matrix(now["body"].matrix, STILL, "the body has not set off");
    assert_matrix(now["thigh"].matrix, STILL, "and the leg does not step");

    // 1,600: a hundred milliseconds into it, half-way up the ramp — half the swing the
    // show's clock gives that moment, on top of where the body has carried the hip.
    let now = at(1600.0);
    assert_matrix(
        now["body"].matrix,
        shifted(across(1100.0), 0.0),
        "the body sets off",
    );
    assert_matrix(
        now["thigh"].matrix,
        times(
            shifted(across(1100.0), 0.0),
            turned_about(HIP, 0.5 * swung(1600.0)),
        ),
        "half a step as it sets off",
    );
    // 2,500: under way, in full.
    let now = at(2500.0);
    assert!(swung(2500.0).abs() > 15.0, "a moment the leg is out");
    assert_matrix(
        now["thigh"].matrix,
        times(
            shifted(across(2000.0), 0.0),
            turned_about(HIP, swung(2500.0)),
        ),
        "a whole step while the body travels",
    );
    // 3,500 and after: the body is there, and the leg is exactly where a leg drawn at
    // rest and shifted would be — straight.
    for t in [3500.0, 3700.0, 9000.0] {
        let now = at(t);
        assert_matrix(now["body"].matrix, shifted(300.0, 0.0), "arrived");
        assert_matrix(
            now["thigh"].matrix,
            shifted(300.0, 0.0),
            format!("at {t}: the leg stands"),
        );
    }
    // And it never jumps: from one millisecond to the next the foot moves a little.
    let foot = [302.0, 300.0];
    let mut last = put(at(1400.0)["thigh"].matrix, foot);
    for ms in 1401..=3600 {
        let here = put(at(f64::from(ms))["thigh"].matrix, foot);
        let step = (here[0] - last[0]).hypot(here[1] - last[1]);
        assert!(step < 1.0, "at {ms}: the foot jumped {step}");
        last = here;
    }
}

#[test]
fn a_leg_is_going_where_its_group_is_going_as_one_on_the_groups_clock() {
    // A torso, a pack and a leg, one group, every one given the same act: the group's.
    // The leg has a step of its own that it takes only while going somewhere.
    let member = |element: DrawElement| {
        let mut element = acting(element, &[travel(1000.0, 2000.0, 300.0)]);
        element.group_ids = vec!["walker".into()];
        element
    };
    let mut leg = thigh();
    leg.joint = None;
    let scene = [
        scene_frame(),
        member(inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "torso")),
        member(moving(leg, &[walking(MotionKind::Swing)])),
        member(inside(box_at(360.0, 110.0, 30.0, 60.0), "pack")),
    ];
    // The pack is the last of it, 400 ms after the rest: the group's acts count from
    // then, so its travel is from 1,400 to 3,400 of the show.
    let arrived = |t: f64| {
        move |element: &DrawElement| match element.id.as_str() {
            "torso" | "thigh" => Some(t),
            "pack" => (t >= 400.0).then_some(t - 400.0),
            _ => None,
        }
    };
    let at = |t: f64| scene_motion_since(scene.iter(), arrived(t), t);
    // 1,200: the leg has been there 1,200 ms and its own copy of the act says 1,000 —
    // but the act is the group's, and the group has been whole for 800.
    assert_matrix(
        at(1200.0)["thigh"].matrix,
        STILL,
        "not by its own clock: the group has not set off",
    );
    // 2,400: 2,000 on the group's clock, the middle of it. The leg is at the first
    // point of its line, the hip, and swings about it with no joint given.
    assert!(swung(2400.0).abs() > 15.0);
    let now = at(2400.0);
    assert_matrix(now["torso"].matrix, shifted(across(2000.0), 0.0), "torso");
    assert_matrix(
        now["thigh"].matrix,
        times(
            shifted(across(2000.0), 0.0),
            turned_about(HIP, swung(2400.0)),
        ),
        "the leg steps while its group travels",
    );
    assert_matrix(at(3400.0)["thigh"].matrix, shifted(300.0, 0.0), "there");

    // The group's own motion, moved as one, asks the same: a bob only while going.
    let bob = Motion {
        together: Some(true),
        going: Some(true),
        ..Motion::new(MotionKind::Bob)
    };
    let bobbing = |element: DrawElement| {
        let mut element = moving(element, &[bob]);
        element.group_ids = vec!["walker".into()];
        element
    };
    let torso = inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "torso");
    let pack = inside(box_at(360.0, 110.0, 30.0, 60.0), "pack");
    let acts = [travel(1000.0, 2000.0, 300.0)];
    let scene = [
        scene_frame(),
        bobbing(acting(torso.clone(), &acts)),
        bobbing(acting(pack.clone(), &acts)),
    ];
    let whole = |t: f64| scene_motion_since(scene.iter(), |_| Some(t), t);
    // A bob at 350 ms of a 1,400 ms cycle is at the top, 6 up; 1,750 is such a moment.
    for id in ["torso", "pack"] {
        assert_matrix(whole(350.0)[id].matrix, STILL, "standing: no bob");
        assert_matrix(
            whole(1750.0)[id].matrix,
            shifted(across(1750.0), -6.0),
            "travelling: the bounce of a walk",
        );
        assert_matrix(whole(3850.0)[id].matrix, shifted(300.0, 0.0), "arrived");
    }
    // One body: when only the torso was given the act and the pack is pinned to it, the
    // group is still going where the torso goes.
    let scene = [
        scene_frame(),
        bobbing(acting(torso.clone(), &acts)),
        bobbing(pinned(pack.clone(), 0.0, 0.0, "torso")),
    ];
    let now = scene_motion_since(scene.iter(), |_| Some(1750.0), 1750.0);
    for id in ["torso", "pack"] {
        assert_matrix(
            now[id].matrix,
            shifted(across(1750.0), -6.0),
            format!("{id}: carried by one of its own"),
        );
    }
    // And a group nothing carries anywhere never bobs — but is among what moves all the
    // while, so the painter has it live before it sets off.
    let scene = [scene_frame(), bobbing(torso), bobbing(pack)];
    let now = scene_motion_since(scene.iter(), |_| Some(1750.0), 1750.0);
    assert_matrix(now["torso"].matrix, STILL, "going nowhere");
}

/// Where the show has `place` of the element `id` once every act is done.
fn landed(engine: &DrawEngine, id: &str, place: [f64; 2]) -> [f64; 2] {
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    now.get(id).map_or(place, |moved| put(moved.matrix, place))
}

#[test]
fn an_act_is_moved_to_a_click_and_the_things_place_lands_on_it() {
    // A free thing: its place is its middle, (140, 230). A turn and a change of size
    // on the same act leave that point where it is.
    let mut engine = engine_with_scene(vec![scene_frame(), inside(crate_box(), "crate")]);
    engine.select(vec!["crate".into()]);
    assert_eq!(engine.add_act(), Some(0));
    engine.set_act(
        0,
        ActPatch {
            turn: Some(30.0),
            scale: Some(1.5),
            ..ActPatch::default()
        },
    );
    engine.drain_events();
    let before = drawing(&engine);
    assert!(engine.move_act_to_at(0, 640.0, 410.0));
    let act = acts_of(&engine, "crate")[0];
    assert_eq!((act.dx, act.dy), (Some(500.0), Some(180.0)));
    assert_eq!((act.turn, act.scale), (Some(30.0), Some(1.5)), "left alone");
    assert_about(landed(&engine, "crate", CENTRE), [640.0, 410.0], "free");
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();
    assert_about(landed(&engine, "crate", CENTRE), [640.0, 410.0], "redone");

    // A screen point, at any zoom: the same place on the board is another pixel.
    engine.set_camera(Camera {
        x: 50.0,
        y: -20.0,
        scale: 2.0,
    });
    assert!(engine.move_act_to_at(0, 50.0 + 2.0 * 700.0, -20.0 + 2.0 * 300.0));
    assert_about(landed(&engine, "crate", CENTRE), [700.0, 300.0], "at 200%");
    engine.set_camera(Camera {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
    });
    // Back onto where it was drawn is no shift at all, and none is stored.
    assert!(engine.move_act_to_at(0, CENTRE[0], CENTRE[1]));
    let act = acts_of(&engine, "crate")[0];
    assert_eq!((act.dx, act.dy), (None, None));

    // Refused, with nothing changed: a point that is not one, an act that is not
    // there, and while a scene is played.
    let before = drawing(&engine);
    assert!(!engine.move_act_to_at(0, f64::NAN, 10.0));
    assert!(!engine.move_act_to_at(0, 10.0, f64::INFINITY));
    assert!(!engine.move_act_to_at(9, 10.0, 10.0));
    engine.set_playback(FRAME, 100.0);
    assert!(!engine.move_act_to_at(0, 640.0, 410.0));
    engine.clear_playback();
    assert_eq!(drawing(&engine), before);

    // With a joint, its place is the joint.
    let flag = jointed(inside(box_at(300.0, 300.0, 100.0, 40.0), "flag"), 0.0, 20.0);
    let mut engine = engine_with_scene(vec![scene_frame(), flag]);
    engine.select(vec!["flag".into()]);
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            turn: Some(-75.0),
            ..ActPatch::default()
        },
    );
    assert!(engine.move_act_to_at(0, 123.25, 456.5));
    assert_about(
        landed(&engine, "flag", [300.0, 320.0]),
        [123.25, 456.5],
        "the joint",
    );
}

#[test]
fn a_pinned_thing_and_a_whole_group_land_on_the_click_too() {
    // The forearm, once the upper arm hangs straight down: what it is pinned to is
    // where its own act has it, and the shift is said before that carries it — so it
    // is along the turned arm, and lands on the point all the same.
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
            turn: Some(20.0),
            ..ActPatch::default()
        },
    );
    assert!(engine.move_act_to_at(0, 520.0, 440.0));
    assert_about(
        landed(&engine, "fore", [400.0, 300.0]),
        [520.0, 440.0],
        "its joint, carried by the arm it is pinned to",
    );
    // (520, 440) taken back through a quarter turn about the shoulder (300, 300) is
    // (440, 80): 40 right and 220 up of the elbow as drawn.
    let act = acts_of(&engine, "fore")[0];
    assert_about(
        [act.dx.expect("dx"), act.dy.expect("dy")],
        [40.0, -220.0],
        "in the convention a shift always had: before what it is pinned to",
    );
    assert_eq!(
        acts_of(&engine, "upper")[0].dx,
        None,
        "the arm is not moved"
    );

    // Both selected, each with an act there: the arm is placed, and the forearm — which
    // the arm carries — is not shifted as well, or it would go twice.
    let mut engine = engine_with_scene(two_part_arm());
    engine.select(vec!["fore".into(), "upper".into()]);
    engine.add_act();
    assert!(engine.move_act_to_at(0, 350.0, 500.0));
    assert_eq!(
        acts_of(&engine, "fore")[0],
        Act::new(0.0),
        "carried, not shifted"
    );
    assert_about(
        landed(&engine, "upper", [300.0, 300.0]),
        [350.0, 500.0],
        "arm",
    );
    assert_about(
        landed(&engine, "fore", [400.0, 300.0]),
        [450.0, 500.0],
        "the elbow is still on the end of it",
    );

    // A whole group that acts as one: its one place — the joint the whole group was
    // given, (300, 320) — lands on the point, every member is written alike, and so
    // they are still one body.
    for inner_pin in [false, true] {
        let mut scene = trio();
        if inner_pin {
            // One of them pinned to another of its own group: carried by it already.
            scene[3].joint.as_mut().expect("a joint").to = Some("a".into());
        }
        let mut engine = engine_with_scene(scene);
        engine.select(vec!["a".into(), "b".into(), "c".into()]);
        engine.drain_events();
        let before = drawing(&engine);
        assert!(engine.move_act_to_at(0, 600.0, 400.0));
        let moved_and_turned = times(shifted(300.0, 80.0), turned_about([300.0, 320.0], 90.0));
        let scene = engine.get_scene();
        let now = scene_motion(scene.iter(), |_| true, 0.0);
        for id in ["a", "b", "c"] {
            let act = acts_of(&engine, id)[0];
            assert_about(
                [act.dx.expect("dx"), act.dy.expect("dy")],
                [300.0, 80.0],
                format!("{id}: written alike (pinned inside: {inner_pin})"),
            );
            assert_matrix(
                now[id].matrix,
                moved_and_turned,
                format!("{id}: one body (pinned inside: {inner_pin})"),
            );
        }
        assert_about(
            landed(&engine, "a", [300.0, 320.0]),
            [600.0, 400.0],
            "the group's place",
        );
        engine.undo();
        assert_eq!(drawing(&engine), before, "one step for all of it");
    }
}

#[test]
fn a_flip_mirrors_where_an_act_was_moved_to() {
    // The crate, whose middle is (140, 230), is moved to (340, 230) by its act; beside
    // it a post, so that the two are flipped across x = 300.
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        inside(crate_box(), "crate"),
        inside(box_at(400.0, 200.0, 100.0, 60.0), "post"),
    ]);
    engine.select(vec!["crate".into()]);
    engine.add_act();
    assert!(engine.move_act_to_at(0, 340.0, 230.0));
    assert_eq!(acts_of(&engine, "crate")[0].dx, Some(200.0));
    engine.select(vec!["crate".into(), "post".into()]);
    engine.flip_selection(FlipAxis::Horizontal);
    // The crate is now about (460, 230), and goes to the mirror of where it went: 260.
    let crate_now = element_of(&engine, "crate");
    let middle = [crate_now.x + crate_now.width.abs() / 2.0, 230.0];
    assert_about(middle, [460.0, 230.0], "the crate, mirrored");
    assert_eq!(acts_of(&engine, "crate")[0].dx, Some(-200.0));
    assert_about(
        landed(&engine, "crate", middle),
        [260.0, 230.0],
        "and so is where its act takes it",
    );
}

fn facts_of(engine: &DrawEngine) -> serde_json::Value {
    serde_json::to_value(
        engine
            .selection_style()
            .enter
            .expect("something that can enter"),
    )
    .expect("facts")
}

#[test]
fn a_motion_is_told_to_be_stiff_and_to_go_only_while_going_and_the_panel_reads_it() {
    let mut other = thigh();
    other.id = "other".into();
    other.joint = None;
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        thigh(),
        other,
        inside(crate_box(), "crate"),
    ]);
    let none = serde_json::Value::Null;
    engine.select(vec!["thigh".into()]);
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([]));
    assert_eq!(facts_of(&engine)["motionGoing"], serde_json::json!(false));

    // A swing on a line of five points bends it: the engine says so.
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([true]));
    engine.drain_events();
    let before = drawing(&engine);

    // Told to be stiff, and to move only while going somewhere: one step.
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        Some(true),
        Some(true),
    );
    let walk = Motion {
        going: Some(true),
        ..stiffly(MotionKind::Swing)
    };
    assert_eq!(motions_of(&engine, "thigh"), vec![walk]);
    let facts = facts_of(&engine);
    assert_eq!(
        facts["motions"],
        serde_json::json!([{ "kind": "swing", "stiff": true, "going": true }])
    );
    assert_eq!(
        facts["bends"],
        serde_json::json!([false]),
        "it does not bend"
    );
    assert_eq!(facts["motionGoing"], serde_json::json!(true));
    engine.undo();
    assert_eq!(drawing(&engine), before, "one step");
    engine.redo();

    // What is not said is left: another kind, another pace, and it is still both.
    engine.set_motion_at(
        0,
        Some(MotionKind::Flap),
        Some(EnterSpeed::Fast),
        None,
        None,
        None,
        None,
        None,
    );
    let kept = motions_of(&engine, "thigh")[0];
    assert!(kept.stiff() && kept.going(), "left as they were: {kept:?}");
    // So does the one-motion setter, which replaces the list.
    engine.set_motion(Some(MotionKind::Swing), None, None, None);
    let kept = motions_of(&engine, "thigh")[0];
    assert!(
        kept.stiff() && kept.going(),
        "kept through set_motion: {kept:?}"
    );
    // `false` takes each off, and neither is stored then.
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        Some(EnterSpeed::Normal),
        None,
        None,
        None,
        Some(false),
        None,
    );
    assert_eq!(
        facts_of(&engine)["motions"],
        serde_json::json!([{ "kind": "swing", "going": true }])
    );
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([true]));
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        None,
        Some(false),
    );
    assert_eq!(
        motions_of(&engine, "thigh"),
        vec![Motion::new(MotionKind::Swing)]
    );

    // A second motion that bends nothing has no answer: `null`, and no row.
    engine.set_motion_at(
        1,
        Some(MotionKind::Bob),
        None,
        None,
        None,
        None,
        None,
        Some(true),
    );
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([true, none]));
    assert_eq!(
        facts_of(&engine)["motionGoing"],
        serde_json::json!(false),
        "of the first motion"
    );

    // A preset writes both in its one step.
    engine.set_animation(&[walk, Motion::new(MotionKind::Bob)], &[], None);
    assert_eq!(
        motions_of(&engine, "thigh"),
        vec![walk, Motion::new(MotionKind::Bob)]
    );
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([false, none]));

    // On a box a swing bends nothing, stiff or not.
    engine.select(vec!["crate".into()]);
    engine.set_animation(&[walk], &[], None);
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([none]));
    // With the thigh: the answer is of what it can bend, and the box is not asked.
    engine.select(vec!["thigh".into(), "crate".into()]);
    assert_eq!(facts_of(&engine)["bends"], serde_json::json!([false, none]));
    // Two lines, one stiff and one not: they differ.
    engine.select(vec!["other".into()]);
    engine.set_animation(&[Motion::new(MotionKind::Swing)], &[], None);
    engine.select(vec!["thigh".into(), "other".into()]);
    let facts = facts_of(&engine);
    assert_eq!(facts["motions"], serde_json::json!("mixed"));
    assert_eq!(facts["bends"], serde_json::json!(["mixed", none]));
    assert_eq!(facts["motionGoing"], none, "they differ");

    // Nothing of it while a scene is played.
    engine.select(vec!["other".into()]);
    engine.set_playback(FRAME, 100.0);
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        Some(true),
        Some(true),
    );
    engine.clear_playback();
    assert_eq!(
        motions_of(&engine, "other"),
        vec![Motion::new(MotionKind::Swing)]
    );
}

#[test]
fn a_thing_as_a_pose_shows_it_is_an_element_where_the_pose_has_it() {
    // A pose: sized, turned about a place, and shifted — of a thing and of what it is
    // pinned to, so any product of those.
    let place = [210.0, 190.0];
    let pose = times(
        shifted(30.0, -12.0),
        times(turned_about(place, 70.0), scaled_about(place, 1.5, 1.5)),
    );
    let mut turned = jointed(crate_box(), 10.0, 5.0);
    turned.angle = 0.6;
    let mut mirrored = jointed(box_at(180.0, 200.0, -80.0, 60.0), 10.0, 0.0);
    mirrored.angle = -1.1;
    let mut drawn = thigh();
    drawn.angle = 2.0;
    for element in [&crate_box(), &turned, &mirrored, &drawn] {
        let shown = shown_as(element, pose);
        // Every place of it — its corners, its points — is where the pose has that
        // place: it is half as big again, so a place of its own is half as far again.
        let own: Vec<[f64; 2]> = element.points.clone().unwrap_or_else(|| {
            let (w, h) = (element.width.abs(), element.height.abs());
            vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h], [w / 3.0, h / 4.0]]
        });
        for place in own {
            assert_at(
                in_world(&shown, [place[0] * 1.5, place[1] * 1.5]),
                put(pose, in_world(element, place)),
                "a place of it, where the pose has it",
            );
        }
        if let Some(joint) = joint_in_world(element) {
            assert_at(
                joint_in_world(&shown).expect("a joint"),
                put(pose, joint),
                "and its joint is where the pose has it",
            );
        }
        assert_near(shown.width, element.width * 1.5, "as big as it is shown");
    }
}

fn is_resize(cursor: HoverCursor) -> bool {
    matches!(
        cursor,
        HoverCursor::ResizeNs
            | HoverCursor::ResizeEw
            | HoverCursor::ResizeNesw
            | HoverCursor::ResizeNwse
    )
}

/// A flag that turns a quarter turn about its joint at (300, 320), at once: at rest it
/// lies from (300, 300) to (400, 340); in its pose it hangs from (280, 320) to (320, 420).
fn flag() -> DrawElement {
    acting(
        jointed(inside(box_at(300.0, 300.0, 100.0, 40.0), "flag"), 0.0, 20.0),
        &[turn_at(0.0, 90.0)],
    )
}

#[test]
fn the_selections_frame_is_where_the_pose_shows_it_and_no_handle_is_taken_there() {
    let mut engine = engine_with_scene(vec![scene_frame(), flag()]);
    engine.select(vec!["flag".into()]);
    let rest = element_of(&engine, "flag");
    let corner = handle_of(&rest, HandleKind::Se);
    assert!(engine.paint_view().posed.is_none(), "at rest: its frame");
    assert!(
        is_resize(engine.hover_cursor(corner.x, corner.y)),
        "at rest a corner is a handle"
    );

    engine.preview_act(Some(0), None);
    let quarter = turned_about([300.0, 320.0], 90.0);
    let view = engine.paint_view();
    let pad = view.handle_layout.frame_pad;
    let posed = view.posed.expect("a pose that moves the selection");
    assert!(!posed.several);
    // Its frame, corner for corner, is the frame at rest put through the pose.
    let at_rest = [
        [300.0 - pad, 300.0 - pad],
        [400.0 + pad, 300.0 - pad],
        [400.0 + pad, 340.0 + pad],
        [300.0 - pad, 340.0 + pad],
    ];
    let frame = posed.frame.expect("a frame");
    for (got, was) in frame.iter().zip(at_rest) {
        assert_about([got.x, got.y], put(quarter, was), "a corner of the frame");
    }
    // No handle is drawn: no points, no corner radius.
    assert!(view.linear_handles.is_empty() && view.radius_handles.is_empty());
    // Not in a picture of the drawing.
    let drawing_now = engine.get_scene();
    let all: Vec<&DrawElement> = drawing_now.iter().collect();
    let export = engine.export_frame(&ExportOptions::default());
    assert!(engine.export_view_of(&export, &all).posed.is_none());

    // No handle is offered: not where the corner is at rest — bare paper now — and not
    // where a corner of the frame is shown.
    assert_eq!(
        engine.hover_cursor(corner.x, corner.y),
        HoverCursor::Default,
        "the corner at rest is bare paper in the pose"
    );
    let shown_corner = put(quarter, [corner.x, corner.y]);
    assert!(!is_resize(
        engine.hover_cursor(shown_corner[0], shown_corner[1])
    ));
    // Nothing is picked up either way: inside its frame at rest is bare paper, and
    // inside its frame as shown it is not there to be carried off
    // (`a_thing_is_not_picked_up_from_where_a_pose_shows_it`).
    assert_eq!(engine.hover_cursor(300.0, 400.0), HoverCursor::Default);
    assert_eq!(engine.hover_cursor(385.0, 320.0), HoverCursor::Default);

    // A drag from where the corner is at rest resizes nothing…
    drag_by(&mut engine, corner, 60.0, 50.0, 3);
    let after = element_of(&engine, "flag");
    assert_eq!((after.width, after.height), (100.0, 40.0), "not resized");
    assert_eq!(
        engine.previewed_act(),
        None,
        "and the press let the pose go"
    );
    // …and neither does one from where it is shown.
    engine.select(vec!["flag".into()]);
    engine.preview_act(Some(0), None);
    drag_by(
        &mut engine,
        Point {
            x: shown_corner[0],
            y: shown_corner[1],
        },
        60.0,
        50.0,
        3,
    );
    let after = element_of(&engine, "flag");
    assert_eq!((after.width, after.height), (100.0, 40.0), "not resized");
    assert_eq!(after.angle, 0.0, "nor turned");

    // The pose over, the handle is a handle again.
    engine.select(vec!["flag".into()]);
    let rest = element_of(&engine, "flag");
    let corner = handle_of(&rest, HandleKind::Se);
    assert!(engine.paint_view().posed.is_none());
    assert!(is_resize(engine.hover_cursor(corner.x, corner.y)));
    // Nor is there one while a scene is played.
    engine.preview_act(Some(0), None);
    engine.set_playback(FRAME, 5_000.0);
    assert!(engine.paint_view().posed.is_none(), "a show has no editor");
    engine.clear_playback();

    // A pose that leaves the selection as it is drawn changes nothing: an act with
    // nothing set. Its handles are where it is.
    let mut still = flag();
    still.acts = Some(vec![Act::new(0.0)]);
    let mut engine = engine_with_scene(vec![scene_frame(), still]);
    engine.select(vec!["flag".into()]);
    engine.preview_act(Some(0), None);
    assert!(engine.paint_view().posed.is_none());
    let corner = handle_of(&element_of(&engine, "flag"), HandleKind::Se);
    assert!(is_resize(engine.hover_cursor(corner.x, corner.y)));
    assert_eq!(engine.previewed_act(), Some(0), "with the pose still on");
}

#[test]
fn several_things_are_framed_together_where_the_pose_shows_them() {
    // Three boxes of one group that turn a quarter turn about (300, 320): at rest they
    // lie in a row from (100, 100) to (340, 140); in the pose they stand in a column
    // from (480, 120) to (520, 360).
    let mut engine = engine_with_scene(trio());
    engine.select(vec!["a".into(), "b".into(), "c".into()]);
    let at_rest = engine.paint_view().group_box.expect("a box at rest");
    assert_about(
        [at_rest.max_x, at_rest.max_y],
        [340.0, 140.0],
        "the row at rest",
    );
    let layout = engine.paint_view().handle_layout;
    let corner = draw_engine::selection::group_selection_handles(at_rest, layout)
        .into_iter()
        .find(|handle| handle.kind == HandleKind::Se)
        .expect("a corner");
    assert!(is_resize(engine.hover_cursor(corner.x, corner.y)));

    engine.preview_act(Some(0), None);
    let view = engine.paint_view();
    let pad = view.handle_layout.frame_pad;
    let posed = view.posed.expect("a pose that moves the selection");
    assert!(posed.several);
    let frame = posed.frame.expect("the box round all of them");
    let want = [
        [480.0 - pad, 120.0 - pad],
        [520.0 + pad, 120.0 - pad],
        [520.0 + pad, 360.0 + pad],
        [480.0 - pad, 360.0 + pad],
    ];
    for (got, want) in frame.iter().zip(want) {
        assert_about([got.x, got.y], want, "round the column as shown");
    }
    // The corner of the row at rest is no handle, and the row is not what is picked up.
    assert_eq!(
        engine.hover_cursor(corner.x, corner.y),
        HoverCursor::Default
    );
    assert_eq!(engine.hover_cursor(170.0, 120.0), HoverCursor::Default);
    // Nor is the column, which is only where they are shown.
    assert_eq!(engine.hover_cursor(500.0, 300.0), HoverCursor::Default);
    drag_by(
        &mut engine,
        Point {
            x: corner.x,
            y: corner.y,
        },
        80.0,
        60.0,
        3,
    );
    let a = element_of(&engine, "a");
    assert_eq!((a.width, a.height), (40.0, 40.0), "nothing was resized");
}

// ---------------------------------------------------------------------------------------
// What review found of round two
// ---------------------------------------------------------------------------------------

/// A wheel on the cart: a circle about (300, 200) that spins only while it is going
/// somewhere, pinned to the cart at its middle.
fn wheel() -> DrawElement {
    let spin = Motion {
        going: Some(true),
        ..Motion::new(MotionKind::Spin)
    };
    pinned(
        moving(
            inside(ellipse_at(280.0, 180.0, 40.0, 40.0), "wheel"),
            &[spin],
        ),
        20.0,
        20.0,
        "cart",
    )
}

fn cart(acts: &[Act]) -> DrawElement {
    acting(
        inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "cart"),
        acts,
    )
}

/// `degrees` as the same direction from −180 to 180.
fn short_way(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

#[test]
fn a_wheel_that_turns_only_while_going_turns_as_far_as_it_has_gone_and_never_flips() {
    // The travels review found a flip in — a ramp of each meets the half turn of the
    // show's clock at 4,000 ms — and one it did not.
    for (at, over, gone) in [
        (3000.0, 1100.0, 900.0),
        (3900.0, 300.0, 105.468_75),
        (1000.0, 2000.0, 1800.0),
    ] {
        let scene = [scene_frame(), cart(&[travel(at, over, 300.0)]), wheel()];
        let turned = |t: f64| {
            let now = scene_motion_since(scene.iter(), |_| Some(t), t);
            degrees_of(now["wheel"].matrix)
        };
        // Standing: as it is drawn.
        for before in [0.0, at / 2.0, at] {
            assert_near(turned(before), 0.0, format!("at {before}: not gone yet"));
        }
        // Every millisecond of it: forwards, and never faster than a spin turns — a
        // turn in 8,000 ms is 0.045 degrees a millisecond.
        let mut last = turned(at);
        let mut fastest: f64 = 0.0;
        for ms in 1..=(over as u32 + 600) {
            let here = turned(at + f64::from(ms));
            let step = short_way(here - last);
            assert!(
                (-1e-9..=0.045 + 1e-9).contains(&step),
                "a travel of {over} from {at}: at {ms} ms into it the wheel turned {step}"
            );
            fastest = fastest.max(step);
            last = here;
        }
        assert!(fastest > 0.03, "and it does turn: {fastest}");
        // There: it has turned for as long as the cart was going, and stays where it
        // stopped.
        let stopped = short_way(360.0 * gone / 8000.0);
        for after in [at + over, at + over + 1.0, at + over + 5000.0] {
            assert_near(turned(after), stopped, format!("at {after}: stopped"));
        }
    }

    // It turns about its joint, on the cart, where the cart has carried it.
    let scene = [
        scene_frame(),
        cart(&[travel(1000.0, 2000.0, 300.0)]),
        wheel(),
    ];
    let now = scene_motion_since(scene.iter(), |_| Some(2000.0), 2000.0);
    assert_matrix(
        now["wheel"].matrix,
        times(
            shifted(across(2000.0), 0.0),
            turned_about(HIP, 360.0 * 900.0 / 8000.0),
        ),
        "half-way: 900 ms of going",
    );
    // A wheel drawn once the cart is under way begins as it is drawn, and turns from
    // then: it arrives 1,500 ms into the show, the cart having gone 400 ms by then.
    let late = |t: f64| {
        let arrived = move |element: &DrawElement| match element.id.as_str() {
            "wheel" => (t >= 1500.0).then_some(t - 1500.0),
            _ => Some(t),
        };
        scene_motion_since(scene.iter(), arrived, t)
    };
    assert_near(
        degrees_of(late(1500.0)["wheel"].matrix),
        0.0,
        "as drawn, the moment it arrives",
    );
    assert_near(
        degrees_of(late(2000.0)["wheel"].matrix),
        360.0 * 500.0 / 8000.0,
        "and 500 ms of going later",
    );
    // In a scene told earlier it is where it stopped.
    let told = scene_motion(scene.iter(), |_| true, 123_456.0);
    assert_near(
        degrees_of(told["wheel"].matrix),
        360.0 * 1800.0 / 8000.0,
        "told earlier",
    );

    // A whole group that spins as one only while it is going: the same, on the group's
    // clock, its one set of acts counted once.
    let spin = Motion {
        together: Some(true),
        going: Some(true),
        ..Motion::new(MotionKind::Spin)
    };
    let member = |element: DrawElement| {
        let mut element = moving(acting(element, &[travel(1000.0, 2000.0, 300.0)]), &[spin]);
        element.group_ids = vec!["top".into()];
        element
    };
    let scene = [
        scene_frame(),
        member(inside(box_at(250.0, 100.0, 100.0, 100.0), "a")),
        member(inside(box_at(350.0, 100.0, 100.0, 100.0), "b")),
    ];
    let whole = |t: f64| degrees_of(scene_motion_since(scene.iter(), |_| Some(t), t)["a"].matrix);
    assert_near(whole(900.0), 0.0, "the group stands");
    assert_near(whole(2000.0), 360.0 * 900.0 / 8000.0, "the group, half-way");
    assert_near(whole(9000.0), 360.0 * 1800.0 / 8000.0, "the group, there");
}

#[test]
fn a_leg_stops_stepping_when_the_next_act_stops_its_body() {
    // The body is sent 100 across over two seconds and, half a second in, on to 300 in
    // 400 ms: it is there at 900 and stands. Its leg steps only while it is going.
    let body = acting(
        inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "body"),
        &[travel(0.0, 2000.0, 100.0), travel(500.0, 400.0, 300.0)],
    );
    let mut leg = moving(thigh(), &[walking(MotionKind::Swing)]);
    leg.joint = Some(Joint {
        to: Some("body".into()),
        ..Joint::at(0.0, 0.0)
    });
    let scene = [scene_frame(), body, leg];
    let at = |t: f64| scene_motion_since(scene.iter(), |_| Some(t), t);
    assert!(
        degrees_of(at(700.0)["thigh"].matrix).abs() > 5.0,
        "it steps while the body goes"
    );
    for ms in (900..=2100).step_by(25) {
        let now = at(f64::from(ms));
        assert_matrix(now["body"].matrix, shifted(300.0, 0.0), "the body is there");
        assert_matrix(
            now["thigh"].matrix,
            shifted(300.0, 0.0),
            format!("at {ms}: the leg stands under a body that stands"),
        );
    }
}

/// Three boxes in a row, one group, each given the same quarter turn: the group's, about
/// the middle of the box round all of it, (220, 120).
fn row() -> Vec<DrawElement> {
    let part = |id: &str, x: f64| {
        let mut part = acting(
            inside(box_at(x, 100.0, 40.0, 40.0), id),
            &[rising(0.0, 90.0)],
        );
        part.group_ids = vec!["row".into()];
        part
    };
    vec![
        scene_frame(),
        part("a", 100.0),
        part("b", 200.0),
        part("c", 300.0),
    ]
}

#[test]
fn part_of_a_group_that_acts_as_one_is_moved_and_aimed_as_what_it_will_be() {
    // One of the three, as a double click into the group leaves it. Its act is written
    // on it alone, so the three are no longer one body: it acts by itself from then on,
    // about its own middle — and that, not the group's, is what lands on the click.
    let mut engine = engine_with_scene(row());
    engine.select(vec!["a".into()]);
    assert!(engine.move_act_to_at(0, 600.0, 400.0));
    assert_eq!(acts_of(&engine, "b"), vec![rising(0.0, 90.0)], "b is left");
    let act = acts_of(&engine, "a")[0];
    assert_about(
        [act.dx.expect("dx"), act.dy.expect("dy")],
        [480.0, 280.0],
        "from its own middle, (120, 120)",
    );
    assert_about(
        landed(&engine, "a", [120.0, 120.0]),
        [600.0, 400.0],
        "its own place is on the click",
    );
    // And it is shown there at once.
    engine.preview_act(Some(0), None);
    assert_about(
        put(engine.motions_now()["a"].matrix, [120.0, 120.0]),
        [600.0, 400.0],
        "in the pose",
    );

    // Two of the three: the first is placed, the second keeps its place beside it — each
    // about its own middle now.
    let mut engine = engine_with_scene(row());
    engine.select(vec!["a".into(), "b".into()]);
    assert!(engine.move_act_to_at(0, 600.0, 400.0));
    assert_eq!(
        acts_of(&engine, "a"),
        acts_of(&engine, "b"),
        "the same shift"
    );
    assert_eq!(acts_of(&engine, "c"), vec![rising(0.0, 90.0)], "c is left");
    assert_about(landed(&engine, "a", [120.0, 120.0]), [600.0, 400.0], "a");
    assert_about(landed(&engine, "b", [220.0, 120.0]), [700.0, 400.0], "b");

    // All three is the group still, about the group's place: nothing of that changed.
    let mut engine = engine_with_scene(row());
    engine.select(vec!["a".into(), "b".into(), "c".into()]);
    assert!(engine.move_act_to_at(0, 600.0, 400.0));
    assert_about(
        landed(&engine, "b", [220.0, 120.0]),
        [600.0, 400.0],
        "the group's middle",
    );

    // Pointed, one of the three turns about its own middle too: the corner of it that
    // is turned to the click — straight down the page from its middle — ends there.
    let mut engine = engine_with_scene(row());
    engine.select(vec!["a".into()]);
    assert!(engine.aim_act_at(0, 120.0, 500.0));
    assert_eq!(acts_of(&engine, "b"), vec![rising(0.0, 90.0)], "b is left");
    let scene = engine.get_scene();
    let now = scene_motion(scene.iter(), |_| true, 0.0);
    let below = [120.0, 120.0 + 20.0 * std::f64::consts::SQRT_2];
    let nearest = [
        [100.0, 100.0],
        [140.0, 100.0],
        [140.0, 140.0],
        [100.0, 140.0],
    ]
    .into_iter()
    .map(|corner| put(now["a"].matrix, corner))
    .map(|corner| (corner[0] - below[0]).hypot(corner[1] - below[1]))
    .fold(f64::INFINITY, f64::min);
    assert!(
        nearest < 1e-6,
        "a corner points at the click from its own middle: the nearest is {nearest} off"
    );
}

#[test]
fn the_pose_shown_after_a_click_is_the_moment_that_was_solved() {
    // A shin drawn under the thigh it is pinned to — so first in the stack — whose act
    // is done in 200 ms. The thigh's takes two seconds, and turns it an eighth.
    let quick = Act {
        over: Some(200.0),
        ..Act::new(0.0)
    };
    let slow = Act {
        over: Some(2000.0),
        turn: Some(45.0),
        ..Act::new(0.0)
    };
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        acting(shin(), &[quick]),
        acting(thigh(), &[slow]),
    ]);
    engine.select(vec!["shin".into(), "thigh".into()]);
    assert!(engine.move_act_to_at(0, 500.0, 150.0));
    assert_eq!(
        acts_of(&engine, "shin"),
        vec![quick],
        "carried, not shifted"
    );
    assert_about(
        landed(&engine, "thigh", HIP),
        [500.0, 150.0],
        "the hip, once everything is done",
    );
    // Shown at once in the pose: the same moment — the end of the act of the thing that
    // was placed, not of whichever comes first in the stack.
    engine.preview_act(Some(0), None);
    let posed = engine.motions_now();
    assert_about(
        put(posed["thigh"].matrix, HIP),
        [500.0, 150.0],
        "the hip is on the click in the pose",
    );
    assert_matrix(
        posed["shin"].matrix,
        posed["thigh"].matrix,
        "and the shin is on its knee",
    );
}

#[test]
fn a_motion_that_says_no_reads_as_one_that_says_nothing() {
    // Two strokes alike, each with a swing. One says nothing more; the other was
    // written by something else, which said every "no" out loud. They move alike.
    let said = Motion {
        together: Some(false),
        stiff: Some(false),
        going: Some(false),
        ..Motion::new(MotionKind::Swing)
    };
    let mut other = thigh();
    other.id = "other".into();
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        moving(thigh(), &[Motion::new(MotionKind::Swing)]),
        moving(other, &[said]),
    ]);
    engine.select(vec!["thigh".into(), "other".into()]);
    let facts = facts_of(&engine);
    assert_eq!(
        facts["motions"],
        serde_json::json!([{ "kind": "swing" }]),
        "not mixed: they are the same motion"
    );
    assert_eq!(facts["bends"], serde_json::json!([true]));
    assert_eq!(facts["motionGoing"], serde_json::json!(false));
    // One of them alone is said as it is stored: with nothing the defaults say.
    engine.select(vec!["other".into()]);
    assert_eq!(
        facts_of(&engine)["motions"],
        serde_json::json!([{ "kind": "swing" }])
    );
    // The document itself is not rewritten by being read.
    assert_eq!(motions_of(&engine, "other"), vec![said]);
}

#[test]
fn a_thing_is_not_picked_up_from_where_a_pose_shows_it() {
    // The crate — its middle at (140, 230) — sent 300 across and 100 down by its act: in
    // the pose it is shown about (440, 330).
    let sent = Act {
        dx: Some(300.0),
        dy: Some(100.0),
        ..Act::new(0.0)
    };
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        acting(inside(filled(crate_box()), "crate"), &[sent]),
    ]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["crate".into()]);
    engine.drain_events();
    let rest = drawing(&engine);
    assert_eq!(engine.hover_cursor(140.0, 230.0), HoverCursor::Move);

    engine.preview_act(Some(0), None);
    // Where it is shown, it is not a thing to carry off: the cursor does not say so…
    assert_eq!(engine.hover_cursor(440.0, 330.0), HoverCursor::Default);
    // …and a drag from there moves nothing. The press lets the pose go, so it is back
    // where it rests — 300 away from the hand — and stays there, still selected.
    engine.begin_pointer(440.0, 330.0, false, false);
    assert_eq!(engine.previewed_act(), None, "the press let the pose go");
    engine.move_pointer(470.0, 350.0, false, false);
    assert_eq!(
        engine.hover_cursor(470.0, 350.0),
        HoverCursor::Default,
        "nothing is being carried"
    );
    assert_eq!(drawing(&engine), rest, "mid-drag: where it rests");
    engine.move_pointer(500.0, 370.0, false, false);
    engine.end_pointer();
    assert_eq!(
        drawing(&engine),
        rest,
        "it was not moved, and its act is as it was"
    );
    assert_eq!(engine.get_selection(), ["crate"], "still selected");
    engine.undo();
    assert_eq!(drawing(&engine), rest, "and no step was taken");

    // Where it is, it is picked up as ever.
    drag_by(&mut engine, Point { x: 140.0, y: 230.0 }, 60.0, 40.0, 3);
    let moved = element_of(&engine, "crate");
    assert_eq!((moved.x, moved.y), (160.0, 240.0));
    assert_eq!(acts_of(&engine, "crate"), vec![sent]);

    // Inside its frame as shown, off its ink — an empty box, hit on its line only: a
    // click there is a click on nothing, as at rest, and a drag moves nothing.
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        acting(inside(crate_box(), "crate"), &[sent]),
    ]);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["crate".into()]);
    engine.preview_act(Some(0), None);
    let rest = drawing(&engine);
    drag_by(&mut engine, Point { x: 440.0, y: 330.0 }, 60.0, 40.0, 3);
    assert_eq!(drawing(&engine), rest, "a hole in its frame as shown");
    assert_eq!(engine.get_selection(), ["crate"]);
    engine.preview_act(Some(0), None);
    engine.begin_pointer(440.0, 330.0, false, false);
    engine.end_pointer();
    assert!(
        engine.get_selection().is_empty(),
        "a click on nothing lets go"
    );

    // Something else of the rig, found where the pose has it: selected by the press,
    // and not carried off either. The upper arm hangs down in the pose — from its
    // shoulder at (300, 300) to (300, 400) — with the forearm on from there.
    let mut arm = two_part_arm();
    arm[1] = acting(arm[1].clone(), &[turn_at(0.0, 90.0)]);
    arm[2] = acting(arm[2].clone(), &[Act::new(0.0)]);
    let mut engine = engine_with_scene(arm);
    engine.set_tool(DrawTool::Select);
    engine.select(vec!["fore".into()]);
    engine.preview_act(Some(0), None);
    let rest = drawing(&engine);
    assert_eq!(
        engine.hover_cursor(300.0, 350.0),
        HoverCursor::Default,
        "the upper arm as shown is clicked, not carried"
    );
    drag_by(&mut engine, Point { x: 300.0, y: 350.0 }, 80.0, 0.0, 3);
    assert_eq!(
        drawing(&engine),
        rest,
        "the upper arm is where it was drawn"
    );
    assert!(
        engine.get_selection() == ["upper"],
        "and is what is selected"
    );
}

#[test]
fn the_panel_is_told_when_a_motion_that_waits_to_go_will_never_go() {
    let body = || inside(filled(box_at(250.0, 100.0, 100.0, 100.0)), "body");
    let leg = |to: Option<&str>| {
        let mut leg = moving(thigh(), &[walking(MotionKind::Swing)]);
        leg.joint = Some(Joint {
            to: to.map(Into::into),
            ..Joint::at(0.0, 0.0)
        });
        leg
    };
    let nowhere = |engine: &DrawEngine| facts_of(engine)["goingNowhere"].clone();
    let yes = serde_json::json!(true);
    let no = serde_json::json!(false);

    // A leg told to walk, pinned to a body that has no act: it will never step.
    let mut engine = engine_with_scene(vec![scene_frame(), body(), leg(Some("body"))]);
    engine.select(vec!["thigh".into()]);
    assert_eq!(nowhere(&engine), yes, "the body goes nowhere");
    // The body is not asked: it has no motion that waits.
    engine.select(vec!["body".into()]);
    assert_eq!(nowhere(&engine), no);
    // An act that only turns the body takes it nowhere.
    engine.add_act();
    engine.set_act(
        0,
        ActPatch {
            turn: Some(30.0),
            ..ActPatch::default()
        },
    );
    engine.select(vec!["thigh".into()]);
    assert_eq!(nowhere(&engine), yes, "a turn is no travel");
    // Sent somewhere, it takes the leg with it.
    engine.select(vec!["body".into()]);
    assert!(engine.move_act_to_at(0, 700.0, 150.0));
    engine.select(vec!["thigh".into()]);
    assert_eq!(nowhere(&engine), no, "the body travels");
    // Both selected: one of them waits, and it will go.
    engine.select(vec!["thigh".into(), "body".into()]);
    assert_eq!(nowhere(&engine), no);

    // The same leg pinned to nothing beside a body that travels: nothing takes it.
    let walker = acting(body(), &[travel(0.0, 1000.0, 300.0)]);
    let mut engine = engine_with_scene(vec![scene_frame(), walker.clone(), leg(None)]);
    engine.select(vec!["thigh".into()]);
    assert_eq!(nowhere(&engine), yes, "pinned to nothing");
    // A swing that always goes is not asked.
    engine.set_motion_at(
        0,
        Some(MotionKind::Swing),
        None,
        None,
        None,
        None,
        None,
        Some(false),
    );
    assert_eq!(nowhere(&engine), no, "it does not wait to go");
    // Its own act moving it is going somewhere.
    let mut own = leg(None);
    own.acts = Some(vec![travel(0.0, 1000.0, 300.0)]);
    let mut engine = engine_with_scene(vec![scene_frame(), own]);
    engine.select(vec!["thigh".into()]);
    assert_eq!(nowhere(&engine), no);

    // A whole group that bobs as one only while going, one member of which is pinned
    // to a body that travels: the group goes where that goes.
    let bob = Motion {
        together: Some(true),
        going: Some(true),
        ..Motion::new(MotionKind::Bob)
    };
    let member = |element: DrawElement| {
        let mut element = moving(element, &[bob]);
        element.group_ids = vec!["pair".into()];
        element
    };
    let hat = || member(inside(box_at(260.0, 60.0, 40.0, 30.0), "hat"));
    let scarf = |to: Option<&str>| {
        let mut scarf = member(inside(box_at(260.0, 200.0, 40.0, 30.0), "scarf"));
        scarf.joint = Some(Joint {
            to: to.map(Into::into),
            ..Joint::at(0.0, 0.0)
        });
        scarf
    };
    let mut engine = engine_with_scene(vec![scene_frame(), walker, hat(), scarf(Some("body"))]);
    engine.select(vec!["hat".into(), "scarf".into()]);
    assert_eq!(
        nowhere(&engine),
        no,
        "carried by what one of them is pinned to"
    );
    let mut engine = engine_with_scene(vec![scene_frame(), body(), hat(), scarf(None)]);
    engine.select(vec!["hat".into(), "scarf".into()]);
    assert_eq!(nowhere(&engine), yes, "a group nothing carries anywhere");
}

#[test]
fn a_pose_that_puts_the_selection_outside_its_scene_says_so() {
    // The scene is 1,000 by 600 from the corner; the crate is 80 by 60.
    let mut engine = engine_with_scene(vec![scene_frame(), inside(crate_box(), "crate")]);
    engine.select(vec!["crate".into()]);
    engine.add_act();
    // Below the scene: it is written — a thing may well leave its scene…
    assert!(engine.move_act_to_at(0, 900.0, 700.0));
    assert!(!engine.posed_out_of_scene(), "no pose is on");
    // …and, looked at, the engine says nothing of it is seen there.
    engine.preview_act(Some(0), None);
    assert!(engine.posed_out_of_scene());
    // Not in a show.
    engine.set_playback(FRAME, 100.0);
    assert!(!engine.posed_out_of_scene());
    engine.clear_playback();
    // Half out is seen.
    assert!(engine.move_act_to_at(0, 990.0, 300.0));
    engine.preview_act(Some(0), None);
    assert!(!engine.posed_out_of_scene(), "half of it shows");
    assert!(engine.move_act_to_at(0, 500.0, 300.0));
    engine.preview_act(Some(0), None);
    assert!(!engine.posed_out_of_scene(), "inside");
    // Two things, one of which stays in sight.
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        inside(crate_box(), "crate"),
        inside(box_at(400.0, 200.0, 100.0, 60.0), "post"),
    ]);
    engine.select(vec!["crate".into()]);
    engine.add_act();
    assert!(engine.move_act_to_at(0, 900.0, 700.0));
    engine.select(vec!["crate".into(), "post".into()]);
    engine.preview_act(Some(0), None);
    assert!(!engine.posed_out_of_scene(), "the post is where it was");
    // A thing in no scene is cut off by nothing.
    let mut engine = engine_with_scene(vec![scene_frame(), {
        let mut free = crate_box();
        free.id = "free".into();
        free
    }]);
    engine.select(vec!["free".into()]);
    engine.add_act();
    assert!(engine.move_act_to_at(0, 900.0, 700.0));
    engine.preview_act(Some(0), None);
    assert!(!engine.posed_out_of_scene());
}
