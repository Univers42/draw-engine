//! Taking a capsule out of an area: what is left of a filled shape when a round eraser is
//! swept across it.
//!
//! The companion of [`path_cut`](super::path_cut), which does this to a stroke. Pure
//! geometry in world space, with no element in sight: a [`Region`] is an outline and the
//! holes in it, and [`carve`] answers with the regions left once one [`Capsule`] — one
//! segment of a sweep, and the eraser's reach around it — is taken out.
//!
//! **How.** A capsule is convex, so every edge of an outline is inside it for one stretch
//! at most, and [`kept_ranges`] already finds those stretches exactly. That leaves each
//! ring as chains that run from where the ring comes out of the capsule to where it goes
//! back in. The chains are joined round the capsule's own edge: from the end of one, the
//! way that keeps what is left on the same side as the ring had it, to the nearest start
//! of another. Each closed walk is an outline or a hole, by which way round it goes.
//!
//! This is Weiler–Atherton with one of the two polygons convex, which is what makes it
//! small. A general polygon difference — two arbitrary shapes — is not here; a boolean
//! operation between shapes needs one, and this is where it would go.
//!
//! **When it cannot tell, it changes nothing.** Walks that do not close are reported as
//! [`ClipFailure`], and the caller leaves the area as it was for that segment of the
//! sweep. A hole that is not rubbed out is a smaller wrong than a shape turned inside out.

use crate::camera::Point;
use crate::scene::geometry::{polygon_includes_point_non_zero, polygon_signed_area};
use crate::scene::path_cut::{kept_ranges, split_ranges, Capsule, PathPiece};

/// An area: one outline, and the holes in it. Rings do not repeat their first point.
///
/// The outline may be *keyholed* — a hole joined to it by a bridge walked out and back —
/// which is how a fill with a hole is stored as one element (`bucket_fill.rs`,
/// `vectorize.rs`). A keyholed ring is cut like any other; if the bridge is rubbed out
/// the hole comes apart from the outline and is carried in `holes` from then on.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub outer: Vec<Point>,
    pub holes: Vec<Vec<Point>>,
}

/// How fine and how small.
#[derive(Clone, Copy, Debug)]
pub struct CarveOptions {
    /// How far a chord of the capsule's round end may stray from the arc.
    pub max_error: f64,
    /// A ring enclosing less than this is dust, and is dropped: an island nobody could
    /// see, or a hole nobody could.
    pub min_area: f64,
    /// More points than this in what is left of one region, and the carve is refused.
    pub max_points: usize,
}

/// Why a carve changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipFailure {
    /// The pieces of the outline did not join up into closed rings: a shape that meets
    /// the capsule's edge in a way the walk cannot order.
    Unstable,
    /// What would be left has more points than an element may.
    TooComplex,
}

/// Rounding is not allowed to decide whether an edge lying *on* the capsule's edge is
/// inside it. The next segment of a sweep begins at the round end the last one left, so
/// outlines made by carving lie on the capsule's edge all the time; the cut is made with
/// a capsule this much fatter, and they are inside it.
const ON_THE_EDGE: f64 = 1e-7;

/// Two places closer than this are one place.
const SAME_POINT: f64 = 1e-9;

impl Region {
    /// A region from rings in any direction: the outline is turned to enclose a positive
    /// area and each hole a negative one, which is what [`carve`] walks by.
    pub fn new(outer: Vec<Point>, holes: Vec<Vec<Point>>) -> Self {
        Self {
            outer: wound(open(outer), true),
            holes: holes
                .into_iter()
                .map(|hole| wound(open(hole), false))
                .collect(),
        }
    }

    /// Whether `at` is in the area: inside the outline — by the non-zero rule the canvas
    /// fills with, so a keyholed outline answers for its own hole — and in no hole.
    pub fn contains(&self, at: Point) -> bool {
        polygon_includes_point_non_zero(at, &self.outer)
            && !self
                .holes
                .iter()
                .any(|hole| polygon_includes_point_non_zero(at, hole))
    }

    /// How many points its rings have between them.
    pub fn points(&self) -> usize {
        self.outer.len() + self.holes.iter().map(Vec::len).sum::<usize>()
    }

    /// The area enclosed: the outline's, less the holes'.
    pub fn area(&self) -> f64 {
        polygon_signed_area(&self.outer, 0.0).abs()
            - self
                .holes
                .iter()
                .map(|hole| polygon_signed_area(hole, 0.0).abs())
                .sum::<f64>()
    }
}

/// A ring without its closing point, if it had one.
fn open(mut ring: Vec<Point>) -> Vec<Point> {
    if ring.len() > 1 && same(ring[0], ring[ring.len() - 1]) {
        ring.pop();
    }
    ring
}

/// A ring going the way round that encloses a positive area, or a negative one.
fn wound(mut ring: Vec<Point>, positive: bool) -> Vec<Point> {
    if (polygon_signed_area(&ring, 0.0) > 0.0) != positive {
        ring.reverse();
    }
    ring
}

fn same(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= SAME_POINT && (a.y - b.y).abs() <= SAME_POINT
}

/// A ring with nothing in it that draws nothing: no point twice running, no point on
/// the straight line between its neighbours, no spur walked out and straight back.
fn tidy(ring: Vec<Point>) -> Vec<Point> {
    let mut ring = ring;
    loop {
        let count = ring.len();
        if count < 3 {
            return ring;
        }
        let mut kept: Vec<Point> = Vec::with_capacity(count);
        let mut dropped = false;
        for index in 0..count {
            let here = ring[index];
            let before = kept
                .last()
                .copied()
                .unwrap_or(ring[(index + count - 1) % count]);
            let after = ring[(index + 1) % count];
            if same(here, before) {
                dropped = true;
                continue;
            }
            // On the line through its neighbours — between them, or a spur past one.
            let (ax, ay) = (after.x - before.x, after.y - before.y);
            let (hx, hy) = (here.x - before.x, here.y - before.y);
            let cross = ax * hy - ay * hx;
            let reach = ax.hypot(ay).max(hx.hypot(hy));
            if cross.abs() <= SAME_POINT * reach.max(1.0) {
                dropped = true;
                continue;
            }
            kept.push(here);
        }
        if !dropped {
            return kept;
        }
        ring = kept;
    }
}

/// A run of an outline that is outside the capsule: from where the outline leaves the
/// capsule to where it enters it again, with how far along the capsule's edge each is.
struct Chain {
    points: Vec<Point>,
    leaves_at: f64,
    enters_at: f64,
}

/// What the capsule did to one ring.
enum Cut {
    /// It never came near: the ring is as it was.
    Untouched,
    /// The ring is wholly inside it.
    Gone,
    Chains(Vec<Chain>),
}

fn cut_ring(ring: &[Point], cutter: &Capsule, edge: &Capsule) -> Cut {
    let mut closed = ring.to_vec();
    closed.push(ring[0]);
    let path = PathPiece::whole(closed, false, true);
    let Some(ranges) = kept_ranges(&path, cutter) else {
        return Cut::Untouched;
    };
    let chains: Vec<Chain> = split_ranges(&path, &ranges, 0.0)
        .into_iter()
        // A run too short to have a direction is the outline grazing the edge.
        .filter(|run| run.length() > SAME_POINT)
        .map(|run| {
            let mut points = run.points;
            let last = points.len() - 1;
            let leaves_at = edge.edge_distance(points[0]);
            let enters_at = edge.edge_distance(points[last]);
            // The cut was made a hair outside the capsule's edge (`ON_THE_EDGE`); what
            // is left ends on the edge itself, where the walk round it starts from.
            points[0] = edge.edge_point(leaves_at);
            points[last] = edge.edge_point(enters_at);
            Chain {
                points,
                leaves_at,
                enters_at,
            }
        })
        .collect();
    if chains.is_empty() {
        Cut::Gone
    } else {
        Cut::Chains(chains)
    }
}

/// Joins the chains into closed rings round the capsule's edge.
///
/// From where a chain enters the capsule the walk goes along the capsule's edge — the
/// way that keeps the capsule's inside on the far side from what is left — to the nearest
/// place a chain leaves it, and on along that chain. The rings are wound positive
/// outside, so the edge is walked backwards.
fn stitch(
    chains: Vec<Chain>,
    capsule: &Capsule,
    max_error: f64,
) -> Result<Vec<Vec<Point>>, ClipFailure> {
    let around = capsule.perimeter();
    let forward = polygon_signed_area(&capsule.ring(max_error), 0.0) < 0.0;
    // A ring enters and leaves the capsule at one and the same place only where it is
    // walked both ways: the bridge a hole is joined to its outline by, out and back.
    // The two walks are the two banks of a channel with no width, and what the capsule
    // takes there is its whole disc out of the area either side — so each walk goes on
    // round the capsule to where it leaves *further on*, never straight back out where
    // the other came in. A place of leaving at the same spot is a whole lap away.
    let slack = around * 1e-9 + SAME_POINT;
    let travel = |from: f64, to: f64| {
        let ahead = if forward { to - from } else { from - to }.rem_euclid(around);
        if ahead < slack {
            around
        } else {
            ahead
        }
    };
    let mut used = vec![false; chains.len()];
    let mut rings = Vec::new();
    for first in 0..chains.len() {
        if used[first] {
            continue;
        }
        let mut ring: Vec<Point> = Vec::new();
        let mut at = first;
        loop {
            used[at] = true;
            ring.extend(chains[at].points.iter().copied());
            let entered = chains[at].enters_at;
            let (next, distance) = (0..chains.len())
                .map(|other| (other, travel(entered, chains[other].leaves_at)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .ok_or(ClipFailure::Unstable)?;
            // A lap is the chain meeting nothing but itself; a part of one is the way
            // round to the next.
            ring.extend(capsule.edge_between(entered, distance.min(around), forward, max_error));
            if next == first {
                break;
            }
            if used[next] {
                // The walk came back into a ring it is not closing.
                return Err(ClipFailure::Unstable);
            }
            at = next;
        }
        rings.push(ring);
    }
    Ok(rings)
}

/// `region` with `capsule` taken out of it: `Ok(None)` when the capsule does not touch
/// it, and otherwise what is left — nothing, when it covered the lot; one region with a
/// notch or a hole in it; or several, when it cut the region apart.
pub fn carve(
    region: &Region,
    capsule: &Capsule,
    options: &CarveOptions,
) -> Result<Option<Vec<Region>>, ClipFailure> {
    let cutter = Capsule {
        radius: capsule.radius + ON_THE_EDGE,
        ..*capsule
    };
    if region.outer.len() < 3 {
        return Ok(None);
    }
    let outline = cut_ring(&region.outer, &cutter, capsule);
    if matches!(outline, Cut::Gone) {
        return Ok(Some(Vec::new()));
    }
    let mut chains: Vec<Chain> = Vec::new();
    let mut outlines: Vec<Vec<Point>> = Vec::new();
    let mut holes: Vec<Vec<Point>> = Vec::new();
    let mut swallowed = false;
    match outline {
        Cut::Chains(cut) => chains.extend(cut),
        _ => outlines.push(region.outer.clone()),
    }
    for hole in &region.holes {
        match cut_ring(hole, &cutter, capsule) {
            Cut::Untouched => holes.push(hole.clone()),
            // A hole the capsule covers is part of what the capsule takes.
            Cut::Gone => swallowed = true,
            Cut::Chains(cut) => chains.extend(cut),
        }
    }
    if chains.is_empty() {
        // The capsule's edge crosses no ring. It is wholly outside the area, or in one
        // of its holes, and there is nothing to do; or it is wholly inside the area —
        // over a hole or not — and its own edge is the hole it leaves.
        if !swallowed && !region.contains(capsule.a) {
            return Ok(None);
        }
        holes.push(wound(capsule.ring(options.max_error), false));
    }

    for ring in stitch(chains, capsule, options.max_error)? {
        let ring = tidy(ring);
        if ring.len() < 3 {
            continue;
        }
        let area = polygon_signed_area(&ring, 0.0);
        if area.abs() < options.min_area {
            continue;
        }
        if area > 0.0 {
            outlines.push(ring);
        } else {
            holes.push(ring);
        }
    }

    let mut left: Vec<Region> = outlines
        .into_iter()
        .map(|outer| Region {
            outer,
            holes: Vec::new(),
        })
        .collect();
    for hole in holes {
        // A hole is in the outline that one of its points is in. One that is in none
        // was cut off with what the capsule took.
        if let Some(home) = left
            .iter_mut()
            .find(|part| polygon_includes_point_non_zero(hole[0], &part.outer))
        {
            home.holes.push(hole);
        }
    }
    if left.iter().any(|part| part.points() > options.max_points) {
        return Err(ClipFailure::TooComplex);
    }
    Ok(Some(left))
}

/// `region` as one ring, each hole joined to the outline by a bridge walked out and back:
/// the form a fill with holes is stored in as a single element.
pub fn keyholed(region: &Region) -> Vec<Point> {
    region
        .holes
        .iter()
        .fold(region.outer.clone(), |ring, hole| {
            crate::scene::bucket_fill::splice_hole_into_ring(&ring, hole)
        })
}

/// The region a stored ring is, with its holes taken off their bridges: the inverse of
/// [`keyholed`], for a ring that was made by it or by anything that joins holes the same
/// way (`bucket_fill.rs`, `vectorize.rs`). A ring with no bridge comes back as it is.
///
/// A bridge is an edge walked one way and then, further round, straight back. What the
/// ring walks between the two is a ring of its own, and what is left without it is
/// another; each may hold bridges of its own, so both are looked at again. The largest
/// ring is the outline and the rest are its holes.
///
/// Carving is done on this form and not on the stored one. A keyholed ring is cut
/// correctly as a set of points, but a cut that opens a hole to the outside leaves the
/// bridge as a seam, and the area comes out as two elements where there is one shape.
pub fn unkeyholed(ring: Vec<Point>) -> Region {
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut waiting = vec![open(ring)];
    while let Some(ring) = waiting.pop() {
        match split_at_bridge(&ring) {
            Some((one, other)) => {
                waiting.push(one);
                waiting.push(other);
            }
            None => rings.push(ring),
        }
    }
    rings.retain(|ring| ring.len() >= 3);
    let largest = rings
        .iter()
        .enumerate()
        .max_by(|a, b| {
            polygon_signed_area(a.1, 0.0)
                .abs()
                .total_cmp(&polygon_signed_area(b.1, 0.0).abs())
        })
        .map(|(index, _)| index);
    let Some(largest) = largest else {
        return Region::new(Vec::new(), Vec::new());
    };
    let outer = rings.swap_remove(largest);
    Region::new(outer, rings)
}

/// The two rings a ring is either side of its first bridge, or `None` when it has none.
///
/// A bridge shows as the same point twice — its near end, where the ring sets out along
/// it and where it comes back — with the same point next to each on the inside: its far
/// end. Points are matched through a grid a thousand times finer than any drawing unit
/// of use, so the search is by lookup rather than by comparing every pair.
fn split_at_bridge(ring: &[Point]) -> Option<(Vec<Point>, Vec<Point>)> {
    let count = ring.len();
    if count < 8 {
        // Two rings of three points and a bridge between them is eight.
        return None;
    }
    let key = |p: Point| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64);
    let mut places: std::collections::HashMap<(i64, i64), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, point) in ring.iter().enumerate() {
        places.entry(key(*point)).or_default().push(index);
    }
    for near in 0..count {
        let Some(again) = places.get(&key(ring[near])) else {
            continue;
        };
        for &back in again {
            // The far end, the ring beyond the bridge, and the far end again: five steps
            // at the least, and as many left over for the ring on this side.
            let steps = (back + count - near) % count;
            if steps < 5 || count - steps < 3 {
                continue;
            }
            let out = (near + 1) % count;
            let home = (back + count - 1) % count;
            if key(ring[out]) != key(ring[home]) {
                continue;
            }
            let beyond: Vec<Point> = (1..steps - 1).map(|k| ring[(near + k) % count]).collect();
            let here: Vec<Point> = (0..count - steps)
                .map(|k| ring[(back + k) % count])
                .collect();
            if beyond.len() >= 3 && here.len() >= 3 {
                return Some((beyond, here));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    const FINE: CarveOptions = CarveOptions {
        max_error: 0.05,
        min_area: 1e-6,
        max_points: 100_000,
    };

    fn square() -> Region {
        Region::new(
            vec![p(0.0, 0.0), p(100.0, 0.0), p(100.0, 100.0), p(0.0, 100.0)],
            Vec::new(),
        )
    }

    fn dab(x: f64, y: f64, radius: f64) -> Capsule {
        Capsule {
            a: p(x, y),
            b: p(x, y),
            radius,
        }
    }

    fn total(regions: &[Region]) -> f64 {
        regions.iter().map(Region::area).sum()
    }

    /// How far the area a round end takes may be from the disc's: its edge is a polygon
    /// inside the arc, and falls short of it by no more than the edge is long times the
    /// error allowed.
    fn slack(radius: f64) -> f64 {
        std::f64::consts::TAU * radius * FINE.max_error
    }

    #[test]
    fn a_capsule_clear_of_an_area_leaves_it_as_it_was() {
        assert_eq!(carve(&square(), &dab(300.0, 300.0, 10.0), &FINE), Ok(None));
    }

    #[test]
    fn a_dab_inside_an_area_leaves_a_hole() {
        let left = carve(&square(), &dab(50.0, 50.0, 10.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].holes.len(), 1);
        assert_eq!(left[0].outer, square().outer, "the outline changed");
        let hole = std::f64::consts::PI * 100.0;
        assert!((left[0].area() - (10_000.0 - hole)).abs() < slack(10.0));
        assert!(!left[0].contains(p(50.0, 50.0)));
        assert!(left[0].contains(p(50.0, 80.0)));
    }

    #[test]
    fn a_dab_on_the_edge_leaves_a_notch() {
        let left = carve(&square(), &dab(100.0, 50.0, 10.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(left.len(), 1);
        assert!(left[0].holes.is_empty());
        let half = std::f64::consts::PI * 100.0 / 2.0;
        assert!((left[0].area() - (10_000.0 - half)).abs() < slack(10.0));
        assert!(!left[0].contains(p(95.0, 50.0)));
        assert!(left[0].contains(p(85.0, 50.0)));
    }

    #[test]
    fn a_sweep_across_an_area_leaves_two() {
        let through = Capsule {
            a: p(50.0, -30.0),
            b: p(50.0, 130.0),
            radius: 10.0,
        };
        let left = carve(&square(), &through, &FINE).unwrap().unwrap();
        assert_eq!(left.len(), 2, "a square cut through is two rectangles");
        for part in &left {
            assert!((part.area() - 4_000.0).abs() < 1e-6, "{}", part.area());
            assert_eq!(part.outer.len(), 4, "a straight cut left a crooked edge");
        }
        assert!(total(&left) < 10_000.0);
    }

    #[test]
    fn a_carve_that_would_leave_too_many_points_is_refused() {
        let few = CarveOptions {
            max_points: 6,
            ..FINE
        };
        assert_eq!(
            carve(&square(), &dab(100.0, 50.0, 10.0), &few),
            Err(ClipFailure::TooComplex)
        );
    }

    #[test]
    fn a_capsule_over_the_whole_area_leaves_nothing() {
        let left = carve(&square(), &dab(50.0, 50.0, 200.0), &FINE)
            .unwrap()
            .unwrap();
        assert!(left.is_empty());
    }

    #[test]
    fn a_dab_that_opens_a_hole_to_the_outside_makes_it_a_notch() {
        let holed = carve(&square(), &dab(80.0, 50.0, 10.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(holed[0].holes.len(), 1);
        // Between the hole and the right-hand edge.
        let left = carve(&holed[0], &dab(95.0, 50.0, 8.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(left.len(), 1);
        assert!(left[0].holes.is_empty(), "the hole is still closed");
        assert!(!left[0].contains(p(80.0, 50.0)));
        assert!(!left[0].contains(p(97.0, 50.0)));
        assert!(left[0].contains(p(50.0, 50.0)));
    }

    #[test]
    fn a_second_dab_in_a_hole_changes_nothing_and_one_over_it_takes_it() {
        let holed = carve(&square(), &dab(50.0, 50.0, 10.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(carve(&holed[0], &dab(50.0, 50.0, 4.0), &FINE), Ok(None));
        let wider = carve(&holed[0], &dab(50.0, 50.0, 20.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(wider[0].holes.len(), 1);
        let hole = std::f64::consts::PI * 400.0;
        assert!((wider[0].area() - (10_000.0 - hole)).abs() < slack(20.0));
    }

    #[test]
    fn a_stored_ring_comes_off_its_bridges_as_the_region_it_was() {
        let holed = Region::new(
            square().outer,
            vec![
                vec![p(20.0, 20.0), p(30.0, 20.0), p(30.0, 30.0), p(20.0, 30.0)],
                vec![p(60.0, 60.0), p(80.0, 60.0), p(80.0, 80.0), p(60.0, 80.0)],
            ],
        );
        let back = unkeyholed(keyholed(&holed));
        assert_eq!(back.holes.len(), 2);
        assert_eq!(back.outer.len(), 4);
        assert!((back.area() - holed.area()).abs() < 1e-9);
        for probe in [p(25.0, 25.0), p(70.0, 70.0)] {
            assert!(!back.contains(probe), "the hole at {probe:?} is gone");
        }
        assert!(back.contains(p(50.0, 50.0)));

        // And a ring with no bridge is left as it is.
        let plain = unkeyholed(square().outer);
        assert_eq!(plain.outer.len(), 4);
        assert!(plain.holes.is_empty());
    }

    /// A hole opened to the outside is a notch in one shape — not two shapes meeting
    /// along the bridge the hole used to hang by.
    #[test]
    fn a_stored_hole_opened_to_the_outside_leaves_one_area() {
        let holed = carve(&square(), &dab(50.0, 50.0, 10.0), &FINE)
            .unwrap()
            .unwrap();
        let stored = unkeyholed(keyholed(&holed[0]));
        let channel = Capsule {
            a: p(50.0, 50.0),
            b: p(130.0, 50.0),
            radius: 8.0,
        };
        let left = carve(&stored, &channel, &FINE).unwrap().unwrap();
        assert_eq!(left.len(), 1, "the area came apart along its bridge");
        assert!(left[0].holes.is_empty());
        assert!(!left[0].contains(p(80.0, 50.0)));
        assert!(left[0].contains(p(80.0, 20.0)));
        assert!(left[0].contains(p(80.0, 80.0)));
    }

    /// A fill with a hole, as it is stored: one ring, the hole on a bridge. Carved as it
    /// is — bridge and all — rubbing the bridge out must not let the hole fill in.
    #[test]
    fn a_keyholed_area_cut_through_its_bridge_keeps_its_hole() {
        let holed = Region::new(
            square().outer,
            vec![vec![
                p(40.0, 40.0),
                p(60.0, 40.0),
                p(60.0, 60.0),
                p(40.0, 60.0),
            ]],
        );
        let stored = Region::new(keyholed(&holed), Vec::new());
        assert!(
            !stored.contains(p(50.0, 50.0)),
            "setup: the keyhole is a hole"
        );
        // The bridge runs from a corner of the outline to the hole's nearest corner.
        let left = carve(&stored, &dab(20.0, 20.0, 5.0), &FINE)
            .unwrap()
            .unwrap();
        assert_eq!(left.len(), 1);
        assert!(!left[0].contains(p(50.0, 50.0)), "the hole filled in");
        assert!(!left[0].contains(p(20.0, 20.0)));
        assert!(left[0].contains(p(80.0, 80.0)));
        let dab_area = std::f64::consts::PI * 25.0;
        assert!((left[0].area() - (10_000.0 - 400.0 - dab_area)).abs() < slack(5.0));
    }

    /// The property the rest are cases of: a place is in what is left exactly when it was
    /// in the area and is not in the capsule. Held for sweeps of many segments, where
    /// each segment starts on the round end the last one left — the case rounding breaks.
    #[test]
    fn what_is_left_is_what_was_there_and_not_under_the_sweep() {
        // A small generator of its own: the same sweeps every run, and no dependency.
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for sweep in 0..60 {
            let start = Region::new(
                vec![
                    p(0.0, 0.0),
                    p(120.0, 10.0),
                    p(100.0, 60.0),
                    p(140.0, 110.0),
                    p(40.0, 120.0),
                    p(60.0, 60.0),
                    p(-10.0, 70.0),
                ],
                vec![vec![
                    p(70.0, 25.0),
                    p(95.0, 25.0),
                    p(95.0, 45.0),
                    p(70.0, 45.0),
                ]],
            );
            let radius = 3.0 + random() * 9.0;
            let mut at = p(random() * 160.0 - 20.0, random() * 160.0 - 20.0);
            let mut capsules = Vec::new();
            let mut left = vec![start.clone()];
            for _ in 0..12 {
                let to = p(
                    (at.x + random() * 60.0 - 30.0).clamp(-20.0, 150.0),
                    (at.y + random() * 60.0 - 30.0).clamp(-20.0, 150.0),
                );
                let capsule = Capsule {
                    a: at,
                    b: to,
                    radius,
                };
                let mut next = Vec::new();
                for region in &left {
                    match carve(region, &capsule, &FINE) {
                        Ok(Some(parts)) => next.extend(parts),
                        Ok(None) => next.push(region.clone()),
                        Err(failure) => panic!("sweep {sweep}: {failure:?} at {capsule:?}"),
                    }
                }
                left = next;
                capsules.push(capsule);
                at = to;
            }
            for _ in 0..400 {
                let probe = p(random() * 180.0 - 30.0, random() * 180.0 - 30.0);
                // A probe within the polygon's error of a capsule's edge is neither side.
                let depth = capsules
                    .iter()
                    .map(|c| {
                        crate::scene::geometry::distance_to_segment(
                            probe.x, probe.y, c.a.x, c.a.y, c.b.x, c.b.y,
                        ) - c.radius
                    })
                    .fold(f64::INFINITY, f64::min);
                if depth.abs() < 0.2 {
                    continue;
                }
                let expected = start.contains(probe) && depth > 0.0;
                let found = left.iter().any(|region| region.contains(probe));
                assert_eq!(
                    found, expected,
                    "sweep {sweep}: {probe:?} is {depth:.3} from the sweep"
                );
            }
        }
    }
}
