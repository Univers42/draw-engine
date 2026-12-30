//! From a thinned picture to pen strokes.
//!
//! A thinned line is a chain of pixels with two neighbours each. Where a pixel has one
//! neighbour a line ends, and where it has three or more lines meet: those are the
//! **nodes**, and the chains between them the **edges** of a graph. Three things are then
//! wrong with it, and each is put right here.
//!
//! - **Spurs.** Thinning leaves a short hair wherever a mark's edge has a bump. An edge
//!   that ends in the open and whose tip reaches no further than the mark's own edge at
//!   the fork it leaves, give or take a bump, is one, and goes. A short arm of a thick
//!   letter reaches past it and stays.
//! - **A crossing is two nodes.** Two lines crossing thin to a short stub with a fork at
//!   each end. A stub between two forks, shorter than the lines are wide, is drawn in to
//!   one node.
//! - **A crossing is four arms, not two strokes.** At every node the arms are paired by
//!   which two run most nearly straight on through it (whiteboard-animator's rule: sort
//!   the pairs by the cosine between their directions and take the most opposite first).
//!   A plus is then two strokes and a T is a bar and a stem. Through the node itself the
//!   stroke goes straight, because the thinned line there is pulled toward the other arm.
//!
//! What comes back is each stroke as the points along its middle with half its width at
//! each, smoothed off the pixel grid.

/// A pen stroke found in a picture: along its middle, in pixels of the picture (a pixel's
/// centre is at its number and a half), with half the mark's width at each point.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RawStroke {
    pub points: Vec<[f32; 2]>,
    pub half: Vec<f32>,
    /// It comes back to where it began. Its last point is its first again.
    pub closed: bool,
}

/// Where lines end or meet.
struct Node {
    at: [f32; 2],
    /// Half the mark's width here.
    radius: f32,
    /// No line leaves it: a dot.
    dot: bool,
}

struct Edge {
    a: usize,
    b: usize,
    /// From `a` to `b`, both nodes' own places included.
    points: Vec<[f32; 2]>,
    half: Vec<f32>,
    alive: bool,
}

/// One end of an edge: the edge, and whether it is the end it starts from.
type End = (usize, bool);

/// Two arms run on through a node when the turn between them is under this: the cosine
/// of 110 degrees between their outward directions.
const STRAIGHT_ON: f32 = -0.34;
/// An arm runs on along a stub when it leaves its fork within some forty-five degrees
/// of straight back from it: the cosine between the two ways out.
const ALONG: f32 = -0.7;
/// How far a point of an output stroke may stray from the smoothed line, in pixels.
const SIMPLIFY: f32 = 0.4;

fn length_of(points: &[[f32; 2]]) -> f32 {
    points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum()
}

/// The eight neighbours of a padded pixel that are set.
fn beside(image: &[u8], pw: usize, at: usize) -> impl Iterator<Item = usize> + '_ {
    // Along the sides before across the corners: a chain is followed the short way.
    let around = [
        at - pw,
        at + 1,
        at + pw,
        at - 1,
        at - pw + 1,
        at + pw + 1,
        at + pw - 1,
        at - pw - 1,
    ];
    around.into_iter().filter(|&to| image[to] != 0)
}

struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// Lines that close on themselves and meet nothing.
    rings: Vec<RawStroke>,
}

fn graph_of(skeleton: &[u8], far: &[f32], w: usize, h: usize) -> Graph {
    let (pw, ph) = (w + 2, h + 2);
    let mut image = vec![0u8; pw * ph];
    for y in 0..h {
        image[(y + 1) * pw + 1..(y + 1) * pw + 1 + w]
            .copy_from_slice(&skeleton[y * w..(y + 1) * w]);
    }
    let place = |at: usize| [(at % pw) as f32 - 0.5, (at / pw) as f32 - 0.5];
    // From a pixel's centre to the centre of the first clear one is half a pixel more
    // than to the mark's edge when the mark is an odd number of pixels wide, and no more
    // at all when it is even: a quarter, not knowing which.
    let half_at = |at: usize| (far[(at / pw - 1) * w + (at % pw - 1)] - 0.25).max(0.35);
    let set: Vec<usize> = (0..pw * ph).filter(|&at| image[at] != 0).collect();

    // A node is a run of touching pixels none of which has exactly two neighbours.
    const NONE: u32 = u32::MAX;
    let mut node_of = vec![NONE; pw * ph];
    let is_node = |at: usize| beside(&image, pw, at).count() != 2;
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for &start in &set {
        if node_of[start] != NONE || !is_node(start) {
            continue;
        }
        let id = nodes.len() as u32;
        let (mut sum, mut count, mut radius) = ([0.0f32; 2], 0.0f32, 0.0f32);
        node_of[start] = id;
        stack.push(start);
        while let Some(at) = stack.pop() {
            let [x, y] = place(at);
            sum = [sum[0] + x, sum[1] + y];
            count += 1.0;
            radius = radius.max(half_at(at));
            for to in beside(&image, pw, at) {
                if node_of[to] == NONE && is_node(to) {
                    node_of[to] = id;
                    stack.push(to);
                }
            }
        }
        nodes.push(Node {
            at: [sum[0] / count, sum[1] / count],
            radius,
            dot: false,
        });
    }

    // An edge is the chain from one node to the next.
    let mut seen = vec![false; pw * ph];
    let mut edges: Vec<Edge> = Vec::new();
    for &start in &set {
        if node_of[start] == NONE {
            continue;
        }
        let a = node_of[start] as usize;
        let firsts: Vec<usize> = beside(&image, pw, start)
            .filter(|&to| node_of[to] == NONE)
            .collect();
        for first in firsts {
            if seen[first] {
                continue;
            }
            let mut points = vec![nodes[a].at];
            let mut half = vec![nodes[a].radius];
            let (mut before, mut at) = (start, first);
            let b = loop {
                seen[at] = true;
                points.push(place(at));
                half.push(half_at(at));
                // It has two neighbours: where it came from, and where it goes.
                let Some(next) = beside(&image, pw, at).find(|&to| to != before) else {
                    break None;
                };
                if node_of[next] != NONE {
                    break Some(node_of[next] as usize);
                }
                if seen[next] {
                    break None;
                }
                before = at;
                at = next;
            };
            let Some(b) = b else { continue };
            points.push(nodes[b].at);
            half.push(nodes[b].radius);
            edges.push(Edge {
                a,
                b,
                points,
                half,
                alive: true,
            });
        }
    }

    // What is left is rings: every pixel with two neighbours and no node anywhere.
    let mut rings = Vec::new();
    for &start in &set {
        if node_of[start] != NONE || seen[start] {
            continue;
        }
        let (mut points, mut half) = (Vec::new(), Vec::new());
        let (mut before, mut at) = (start, start);
        loop {
            seen[at] = true;
            points.push(place(at));
            half.push(half_at(at));
            let Some(next) = beside(&image, pw, at).find(|&to| to != before && !seen[to]) else {
                break;
            };
            before = at;
            at = next;
        }
        if points.len() >= 3 {
            points.push(points[0]);
            half.push(half[0]);
            rings.push(RawStroke {
                points,
                half,
                closed: true,
            });
        }
    }
    let mut graph = Graph {
        nodes,
        edges,
        rings,
    };
    // A node no line leaves is a dot — told now, before any line is taken away.
    for (node, ends) in graph.ends_at().iter().enumerate() {
        graph.nodes[node].dot = ends.is_empty();
    }
    graph
}

impl Graph {
    fn ends_at(&self) -> Vec<Vec<End>> {
        let mut ends: Vec<Vec<End>> = vec![Vec::new(); self.nodes.len()];
        for (index, edge) in self.edges.iter().enumerate() {
            if edge.alive {
                ends[edge.a].push((index, true));
                ends[edge.b].push((index, false));
            }
        }
        ends
    }

    /// Takes the spurs off, draws each crossing in to one node, and makes one edge of two
    /// that meet at a node nothing else does — until nothing changes. Every round takes an
    /// edge away, so there is a last one.
    ///
    /// All the crossings there are in one round, and all the nodes passed through: a
    /// picture of a thousand crossings is not a thousand rounds. Only what a join has
    /// changed the ends of waits for the next.
    fn tidy(&mut self, scale: f32) {
        loop {
            let mut changed = false;
            let ends = self.ends_at();
            // Spurs: open at one end, at a fork at the other, and adding nothing — the ink
            // round its tip is ink the fork already accounts for, give or take a bump.
            let bump = (3.0 * scale).max(1.5);
            for edge in &mut self.edges {
                if !edge.alive || edge.a == edge.b {
                    continue;
                }
                let (open_a, open_b) = (ends[edge.a].len() == 1, ends[edge.b].len() == 1);
                let (fork, tip) = match (open_a, open_b) {
                    (true, false) => (edge.b, edge.a),
                    (false, true) => (edge.a, edge.b),
                    _ => continue,
                };
                if ends[fork].len() < 3 {
                    continue;
                }
                let reach = length_of(&edge.points) + self.nodes[tip].radius;
                if reach <= self.nodes[fork].radius + bump {
                    edge.alive = false;
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            // A loop back to the node it left, no bigger than the node: a pinhole's. With
            // nothing else at the node, what is left of it is a dot.
            for edge in &mut self.edges {
                if edge.alive
                    && edge.a == edge.b
                    && length_of(&edge.points) < 4.0 * self.nodes[edge.a].radius + 4.0
                {
                    edge.alive = false;
                    self.nodes[edge.a].dot = ends[edge.a].len() == 2;
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            // A stub between two forks: one crossing, thinned to two. A short one always;
            // and a longer one when every other arm at both its ends runs on along it —
            // two lines crossing at a slant are one thinned line for as long as they
            // overlap, where the bar of an H, as long, has its arms square to it.
            let mut settled = vec![true; self.nodes.len()];
            for index in 0..self.edges.len() {
                if self.is_stub(index, &ends, &settled) {
                    self.draw_in(index, &ends, &mut settled);
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            // Two edges and nothing else at a node: one line passing through.
            for node in 0..self.nodes.len() {
                let &[first, second] = ends[node].as_slice() else {
                    continue;
                };
                if !settled[node] || first.0 == second.0 {
                    continue;
                }
                let mut tail = self.take_from(second, node);
                let head = &mut self.edges[first.0];
                // The first edge, turned so that it ends at the node.
                if first.1 {
                    head.points.reverse();
                    head.half.reverse();
                    std::mem::swap(&mut head.a, &mut head.b);
                }
                head.points.extend(tail.points.drain(1..));
                head.half.extend(tail.half.drain(1..));
                head.b = tail.b;
                // Which end of which edge is at these has changed.
                settled[head.a] = false;
                settled[head.b] = false;
                changed = true;
            }
            if !changed {
                break;
            }
        }
    }

    /// Whether the edge `index` is the stub of a crossing, asked of ends that are as they
    /// were when `ends` was made: `settled` says of each node whether its are.
    fn is_stub(&self, index: usize, ends: &[Vec<End>], settled: &[bool]) -> bool {
        let edge = &self.edges[index];
        if !(edge.alive
            && edge.a != edge.b
            && settled[edge.a]
            && settled[edge.b]
            && ends[edge.a].len() >= 3
            && ends[edge.b].len() >= 3)
        {
            return false;
        }
        let length = length_of(&edge.points);
        let wide = self.nodes[edge.a].radius + self.nodes[edge.b].radius;
        if length < 0.6 * wide + 2.0 {
            return true;
        }
        length < 4.0 * wide + 4.0
            && [(edge.a, true), (edge.b, false)]
                .iter()
                .all(|&(node, start)| {
                    let out = self.leaving((index, start));
                    ends[node].iter().filter(|end| end.0 != index).all(|&end| {
                        // From further off than a pairing asks: an arm bends on its way
                        // in to a fork, to meet the other half way between them.
                        let way = self.leaving_by(end, 2.0);
                        way[0] * out[0] + way[1] * out[1] < ALONG
                    })
                })
    }

    /// Draws the stub `index` in to one node, half way along it.
    fn draw_in(&mut self, index: usize, ends: &[Vec<End>], settled: &mut [bool]) {
        let (a, b) = (self.edges[index].a, self.edges[index].b);
        let length = length_of(&self.edges[index].points);
        self.edges[index].alive = false;
        let (pa, pb) = (self.nodes[a].at, self.nodes[b].at);
        let middle = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
        self.nodes[a].at = middle;
        // As wide as the whole of what it stands for: the two forks and the stub between
        // them, so that a stroke goes straight across all of it.
        self.nodes[a].radius = self.nodes[a].radius.max(self.nodes[b].radius) + length / 2.0;
        settled[a] = false;
        settled[b] = false;
        for &(at, starts) in ends[a].iter().chain(&ends[b]) {
            let edge = &mut self.edges[at];
            let last = edge.points.len() - 1;
            if starts {
                edge.a = a;
                edge.points[0] = middle;
                settled[edge.b] = false;
            } else {
                edge.b = a;
                edge.points[last] = middle;
                settled[edge.a] = false;
            }
        }
    }

    /// Removes the edge of `end` and hands it back turned so that it starts at `node`.
    fn take_from(&mut self, end: End, node: usize) -> Edge {
        let edge = &mut self.edges[end.0];
        edge.alive = false;
        let mut taken = Edge {
            a: edge.a,
            b: edge.b,
            points: std::mem::take(&mut edge.points),
            half: std::mem::take(&mut edge.half),
            alive: false,
        };
        if !end.1 {
            taken.points.reverse();
            taken.half.reverse();
            std::mem::swap(&mut taken.a, &mut taken.b);
        }
        debug_assert_eq!(taken.a, node);
        taken
    }

    /// The way an edge leaves its node at `end`: a unit vector toward the point a little
    /// along it — far enough to be clear of the node's own muddle.
    fn leaving(&self, end: End) -> [f32; 2] {
        self.leaving_by(end, 1.0)
    }

    /// [`Self::leaving`], told by a point `times` as far along.
    fn leaving_by(&self, end: End, times: f32) -> [f32; 2] {
        let edge = &self.edges[end.0];
        let node = if end.1 { edge.a } else { edge.b };
        let along = times * (2.0 * self.nodes[node].radius + 2.0).max(5.0);
        let from = self.nodes[node].at;
        let mut walked = 0.0;
        let mut to = from;
        let count = edge.points.len();
        for step in 1..count {
            let index = if end.1 { step } else { count - 1 - step };
            let previous = if end.1 { step - 1 } else { count - step };
            walked += (edge.points[index][0] - edge.points[previous][0])
                .hypot(edge.points[index][1] - edge.points[previous][1]);
            to = edge.points[index];
            if walked >= along {
                break;
            }
        }
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy).max(1e-6);
        [dx / length, dy / length]
    }

    /// Which end each end runs on into, through its node.
    fn pairs(&self) -> std::collections::HashMap<End, End> {
        let mut partner = std::collections::HashMap::new();
        for ends in self.ends_at() {
            if ends.len() < 2 {
                continue;
            }
            let ways: Vec<[f32; 2]> = ends.iter().map(|&end| self.leaving(end)).collect();
            let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
            for i in 0..ends.len() {
                for j in i + 1..ends.len() {
                    // The two ends of one edge are a loop, not a line going through.
                    if ends[i].0 == ends[j].0 {
                        continue;
                    }
                    let cosine = ways[i][0] * ways[j][0] + ways[i][1] * ways[j][1];
                    pairs.push((cosine, i, j));
                }
            }
            pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut taken = vec![false; ends.len()];
            for (cosine, i, j) in pairs {
                if cosine > STRAIGHT_ON {
                    break;
                }
                if !taken[i] && !taken[j] {
                    taken[i] = true;
                    taken[j] = true;
                    partner.insert(ends[i], ends[j]);
                    partner.insert(ends[j], ends[i]);
                }
            }
        }
        partner
    }

    /// The edge as a run of points from `end`, with the part inside a node it runs on
    /// through cut away at that side: the stroke goes straight across.
    fn run(&self, from: End, cut_start: bool, cut_end: bool) -> (Vec<[f32; 2]>, Vec<f32>) {
        let edge = &self.edges[from.0];
        let (mut points, mut half) = (edge.points.clone(), edge.half.clone());
        let (mut first, mut last) = (edge.a, edge.b);
        if !from.1 {
            points.reverse();
            half.reverse();
            std::mem::swap(&mut first, &mut last);
        }
        let whole = length_of(&points);
        let cut = |node: usize| (self.nodes[node].radius + 0.5).min(0.4 * whole);
        if cut_end {
            let keep = cut(last);
            let mut walked = 0.0;
            while points.len() > 2 && walked < keep {
                let n = points.len();
                walked += (points[n - 1][0] - points[n - 2][0])
                    .hypot(points[n - 1][1] - points[n - 2][1]);
                points.pop();
                half.pop();
            }
        }
        if cut_start {
            let keep = cut(first);
            let mut walked = 0.0;
            let mut drop = 0;
            while points.len() - drop > 2 && walked < keep {
                walked += (points[drop + 1][0] - points[drop][0])
                    .hypot(points[drop + 1][1] - points[drop][1]);
                drop += 1;
            }
            points.drain(..drop);
            half.drain(..drop);
        }
        (points, half)
    }

    fn strokes(&self) -> Vec<RawStroke> {
        let partner = self.pairs();
        let mut used = vec![false; self.edges.len()];
        let mut strokes = Vec::new();
        let walk = |start: End, used: &mut Vec<bool>| {
            let (mut points, mut half) = (Vec::new(), Vec::new());
            let mut end = start;
            let mut closed = false;
            loop {
                used[end.0] = true;
                let far_end = (end.0, !end.1);
                let on = partner.get(&far_end).copied();
                let (run, widths) = self.run(end, partner.contains_key(&end), on.is_some());
                points.extend(run);
                half.extend(widths);
                match on {
                    Some(next) if !used[next.0] => end = next,
                    Some(next) if next == start => {
                        closed = true;
                        break;
                    }
                    _ => break,
                }
            }
            if closed {
                points.push(points[0]);
                half.push(half[0]);
            }
            RawStroke {
                points,
                half,
                closed,
            }
        };
        // From every end nothing runs on into: the tip of a line, the foot of a T.
        for (index, edge) in self.edges.iter().enumerate() {
            if !edge.alive {
                continue;
            }
            for end in [(index, true), (index, false)] {
                if !used[index] && !partner.contains_key(&end) {
                    strokes.push(walk(end, &mut used));
                }
            }
        }
        // What is left runs on at every node: a wheel's rim through its spokes.
        for index in 0..self.edges.len() {
            if self.edges[index].alive && !used[index] {
                strokes.push(walk((index, true), &mut used));
            }
        }
        strokes
    }
}

/// The middle of three, twice over, the two ends held (or, of a ring, carried round).
fn smooth(points: &mut [[f32; 2]], closed: bool) {
    let n = points.len();
    if n < 4 {
        return;
    }
    for _ in 0..2 {
        let before = points.to_vec();
        // A ring's last point is its first: one place, moved once.
        let count = if closed { n - 1 } else { n };
        for at in 0..count {
            let (previous, next) = if closed {
                (before[(at + count - 1) % count], before[(at + 1) % count])
            } else if at == 0 || at == n - 1 {
                continue;
            } else {
                (before[at - 1], before[at + 1])
            };
            points[at] = [
                (previous[0] + 2.0 * before[at][0] + next[0]) / 4.0,
                (previous[1] + 2.0 * before[at][1] + next[1]) / 4.0,
            ];
        }
        if closed {
            points[n - 1] = points[0];
        }
    }
}

/// Each width, the median of the five round it and then the mean of those: a thinned
/// line wanders a pixel off the middle and its width with it.
fn steady(half: &mut [f32]) {
    let n = half.len();
    if n < 3 {
        return;
    }
    let window = |values: &[f32], at: usize| -> [f32; 5] {
        let pick = |offset: isize| values[(at as isize + offset).clamp(0, n as isize - 1) as usize];
        [pick(-2), pick(-1), pick(0), pick(1), pick(2)]
    };
    let before = half.to_vec();
    for (at, middle) in half.iter_mut().enumerate() {
        let mut five = window(&before, at);
        five.sort_by(f32::total_cmp);
        *middle = five[2];
    }
    let before = half.to_vec();
    for (at, steadied) in half.iter_mut().enumerate() {
        *steadied = window(&before, at).iter().sum::<f32>() / 5.0;
    }
}

/// Ramer, Douglas and Peucker's simplification over place and width together: a point
/// goes only if both its place and its width are what a straight run between its
/// neighbours would give, to within [`SIMPLIFY`].
fn simplify(stroke: &RawStroke) -> RawStroke {
    let n = stroke.points.len();
    if n < 3 {
        return stroke.clone();
    }
    let at = |index: usize| {
        [
            stroke.points[index][0],
            stroke.points[index][1],
            stroke.half[index],
        ]
    };
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    // A ring's two ends are one point: keep its far side too, or it has no chord.
    let mut spans = vec![(0, n - 1)];
    if stroke.closed {
        keep[n / 2] = true;
        spans = vec![(0, n / 2), (n / 2, n - 1)];
    }
    while let Some((from, to)) = spans.pop() {
        let (a, b) = (at(from), at(to));
        let chord = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let squared: f32 = chord.iter().map(|c| c * c).sum();
        let (mut worst, mut index) = (0.0f32, from);
        for middle in from + 1..to {
            let p = at(middle);
            let offset = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let along = if squared > 0.0 {
                ((offset[0] * chord[0] + offset[1] * chord[1] + offset[2] * chord[2]) / squared)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let gap: f32 = (0..3)
                .map(|c| (offset[c] - chord[c] * along).powi(2))
                .sum::<f32>()
                .sqrt();
            if gap > worst {
                worst = gap;
                index = middle;
            }
        }
        if worst > SIMPLIFY {
            keep[index] = true;
            spans.push((from, index));
            spans.push((index, to));
        }
    }
    RawStroke {
        points: (0..n)
            .filter(|&i| keep[i])
            .map(|i| stroke.points[i])
            .collect(),
        half: (0..n)
            .filter(|&i| keep[i])
            .map(|i| stroke.half[i])
            .collect(),
        closed: stroke.closed,
    }
}

/// Every pen stroke of a thinned picture, each point still a pixel of the thinned line
/// (smoothed off the grid) and its width still the distance map's: [`finish`] it once
/// its widths are settled. `skeleton` is the thinned mask and `far` the distance map of
/// the marks it was thinned from, both `w` by `h`; `scale` is the picture's longest side
/// over the size the lengths here were set for.
pub(crate) fn strokes(
    skeleton: &[u8],
    far: &[f32],
    w: usize,
    h: usize,
    scale: f32,
) -> Vec<RawStroke> {
    let mut graph = graph_of(skeleton, far, w, h);
    graph.tidy(scale);
    let mut found = graph.strokes();
    // A dot is two points half a pixel apart, which is what a dot is to everything that
    // draws a stroke.
    for node in &graph.nodes {
        if node.dot {
            found.push(RawStroke {
                points: vec![
                    [node.at[0] - 0.25, node.at[1]],
                    [node.at[0] + 0.25, node.at[1]],
                ],
                half: vec![node.radius; 2],
                closed: false,
            });
        }
    }
    found.append(&mut graph.rings);
    found
        .into_iter()
        .filter(|stroke| stroke.points.len() >= 2)
        .map(|mut stroke| {
            smooth(&mut stroke.points, stroke.closed);
            stroke
        })
        .collect()
}

/// A stroke as it is handed on: its widths steadied, and every point gone that a
/// straight run between its neighbours would give anyway.
pub(crate) fn finish(mut stroke: RawStroke) -> RawStroke {
    steady(&mut stroke.half);
    simplify(&stroke)
}

#[cfg(test)]
mod tests {
    use super::super::grid::distance;
    use super::super::thin::thin;
    use super::*;

    /// A picture of straight marks `thick` wide, as a mask.
    fn marks(w: usize, h: usize, lines: &[([f32; 2], [f32; 2])], thick: f32) -> Vec<u8> {
        (0..w * h)
            .map(|at| {
                let p = [(at % w) as f32 + 0.5, (at / w) as f32 + 0.5];
                u8::from(lines.iter().any(|&(a, b)| {
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy))
                        .clamp(0.0, 1.0);
                    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t) <= thick / 2.0
                }))
            })
            .collect()
    }

    fn strokes_of(
        w: usize,
        h: usize,
        lines: &[([f32; 2], [f32; 2])],
        thick: f32,
    ) -> Vec<RawStroke> {
        let mask = marks(w, h, lines, thick);
        found_in(&mask, w, h)
    }

    fn found_in(mask: &[u8], w: usize, h: usize) -> Vec<RawStroke> {
        strokes(&thin(mask, w, h), &distance(mask, w, h), w, h, 1.0)
            .into_iter()
            .map(finish)
            .collect()
    }

    fn span(stroke: &RawStroke) -> ([f32; 2], [f32; 2]) {
        (stroke.points[0], *stroke.points.last().unwrap())
    }

    #[test]
    fn one_line_is_one_stroke_along_its_middle_with_its_width() {
        let found = strokes_of(120, 40, &[([20.0, 20.0], [100.0, 20.0])], 5.0);
        assert_eq!(found.len(), 1, "{found:?}");
        let stroke = &found[0];
        assert!(!stroke.closed);
        for (point, half) in stroke.points.iter().zip(&stroke.half) {
            assert!((point[1] - 20.0).abs() <= 0.5, "{point:?}");
            assert!((half - 2.5).abs() <= 0.5, "{half}");
        }
        let (a, b) = span(stroke);
        let (left, right) = (a[0].min(b[0]), a[0].max(b[0]));
        // It stops about half its width short of the ink at each end, where a round end
        // will put the ink back.
        assert!((20.0..=24.0).contains(&left), "{left}");
        assert!((96.0..=100.0).contains(&right), "{right}");
    }

    #[test]
    fn a_plus_is_two_strokes_each_straight_through() {
        let found = strokes_of(
            100,
            100,
            &[([10.0, 50.0], [90.0, 50.0]), ([50.0, 10.0], [50.0, 90.0])],
            5.0,
        );
        assert_eq!(found.len(), 2, "{found:?}");
        for stroke in &found {
            let (a, b) = span(stroke);
            let across = (a[1] - 50.0).abs() < 1.5 && (b[1] - 50.0).abs() < 1.5;
            let down = (a[0] - 50.0).abs() < 1.5 && (b[0] - 50.0).abs() < 1.5;
            assert!(across || down, "{a:?} {b:?}");
            // Straight: no point of it is pulled off its line at the crossing.
            for point in &stroke.points {
                let off = if across {
                    point[1] - 50.0
                } else {
                    point[0] - 50.0
                };
                assert!(off.abs() < 1.5, "{point:?}");
            }
            assert!(length_of(&stroke.points) > 70.0);
        }
    }

    #[test]
    fn a_t_is_a_bar_and_a_stem() {
        let found = strokes_of(
            100,
            100,
            &[([10.0, 20.0], [90.0, 20.0]), ([50.0, 20.0], [50.0, 90.0])],
            5.0,
        );
        assert_eq!(found.len(), 2, "{found:?}");
        let mut lengths: Vec<f32> = found.iter().map(|s| length_of(&s.points)).collect();
        lengths.sort_by(f32::total_cmp);
        assert!((lengths[0] - 68.0).abs() < 6.0, "the stem: {lengths:?}");
        assert!((lengths[1] - 76.0).abs() < 6.0, "the bar: {lengths:?}");
    }

    #[test]
    fn a_thick_h_is_two_stems_and_a_bar() {
        // As a marker writes it: strokes as wide as a fifth of the letter.
        for thick in [5.0, 9.0, 13.0, 17.0] {
            let found = strokes_of(
                120,
                130,
                &[
                    ([30.0, 15.0], [30.0, 115.0]),
                    ([90.0, 15.0], [90.0, 115.0]),
                    ([30.0, 65.0], [90.0, 65.0]),
                ],
                thick,
            );
            let mut lengths: Vec<f32> = found.iter().map(|s| length_of(&s.points)).collect();
            lengths.sort_by(f32::total_cmp);
            assert_eq!(found.len(), 3, "{thick} thick: {lengths:?}");
            assert!(
                (lengths[0] - 60.0).abs() < 4.0,
                "{thick}: the bar, {lengths:?}"
            );
            assert!(
                lengths[1] > 100.0 - thick - 2.0,
                "{thick}: a stem, {lengths:?}"
            );
            assert!(
                lengths[2] > 100.0 - thick - 2.0,
                "{thick}: a stem, {lengths:?}"
            );
        }
    }

    #[test]
    fn a_short_arm_of_a_thick_letter_is_kept() {
        // A stem eleven thick with an arm that leaves it for twenty: shorter than the
        // stem is wide twice over, and still an arm.
        let found = strokes_of(
            100,
            120,
            &[([40.0, 15.0], [40.0, 105.0]), ([40.0, 60.0], [66.0, 60.0])],
            11.0,
        );
        assert_eq!(found.len(), 2, "{found:?}");
        let arm = found
            .iter()
            .min_by(|a, b| length_of(&a.points).total_cmp(&length_of(&b.points)))
            .unwrap();
        assert!(length_of(&arm.points) > 14.0, "{arm:?}");
    }

    #[test]
    fn a_square_ended_bar_is_one_stroke_not_a_fork_at_each_end() {
        // Thinning sends a hair into each corner of a square end. They add nothing: the
        // bar's own width already reaches the corners.
        let (w, h) = (120, 60);
        for thick in [9usize, 13, 17] {
            let mask: Vec<u8> = (0..w * h)
                .map(|at| {
                    let (x, y) = (at % w, at / w);
                    u8::from((15..105).contains(&x) && (20..20 + thick).contains(&y))
                })
                .collect();
            let found = found_in(&mask, w, h);
            assert_eq!(found.len(), 1, "{thick} thick: {found:?}");
        }
    }

    #[test]
    fn two_lines_crossing_at_a_slant_are_two_strokes_each_still_straight() {
        // Thirty degrees apart: thinned, the crossing is a short stub with a fork at
        // each end, not a point.
        let a = ([10.0, 40.0], [190.0, 40.0]);
        let b = ([20.0, 15.0], [180.0, 65.0]);
        let found = strokes_of(200, 80, &[a, b], 5.0);
        assert_eq!(found.len(), 2, "{found:?}");
        for stroke in &found {
            let (from, to) = span(stroke);
            let along_a = (from[1] - 40.0).abs() < 2.0 && (to[1] - 40.0).abs() < 2.0;
            let line = if along_a { a } else { b };
            for point in &stroke.points {
                let (dx, dy) = (line.1[0] - line.0[0], line.1[1] - line.0[1]);
                let off = ((point[0] - line.0[0]) * dy - (point[1] - line.0[1]) * dx).abs()
                    / dx.hypot(dy);
                assert!(off < 2.0, "{point:?} is {off} off its line");
            }
            assert!(length_of(&stroke.points) > 150.0);
        }
    }

    #[test]
    fn a_bump_on_a_line_is_not_a_stroke() {
        // A wart three by three on a line's upper edge — and a hair one wide and three
        // tall, which thinning does send a spur up into.
        for (wide, tall, thick) in [(3usize, 3usize, 5.0f32), (1, 3, 5.0), (1, 3, 9.0)] {
            let mut mask = marks(120, 40, &[([20.0, 20.0], [100.0, 20.0])], thick);
            let top = (20.0 - thick / 2.0).ceil() as usize;
            for y in top - tall..top {
                for x in 58..58 + wide {
                    mask[y * 120 + x] = 1;
                }
            }
            let found = found_in(&mask, 120, 40);
            assert_eq!(
                found.len(),
                1,
                "a bump {wide} by {tall} on {thick}: {found:?}"
            );
        }
    }

    #[test]
    fn a_ring_is_one_closed_stroke_and_a_dot_is_a_dot() {
        let (w, h) = (80, 80);
        let mask: Vec<u8> = (0..w * h)
            .map(|at| {
                let r = ((at % w) as f32 + 0.5 - 40.0).hypot((at / w) as f32 + 0.5 - 40.0);
                u8::from((22.0..=26.0).contains(&r) || r <= 2.5)
            })
            .collect();
        let found = found_in(&mask, w, h);
        assert_eq!(found.len(), 2, "{found:?}");
        let ring = found.iter().find(|s| s.closed).expect("the ring");
        assert_eq!(ring.points[0], *ring.points.last().unwrap());
        for point in &ring.points {
            let r = (point[0] - 40.0).hypot(point[1] - 40.0);
            assert!((r - 24.0).abs() < 1.0, "{r}");
        }
        let dot = found.iter().find(|s| !s.closed).expect("the dot");
        assert!(length_of(&dot.points) <= 1.0);
        assert!((dot.points[0][0] - 40.0).abs() < 1.0 && (dot.points[0][1] - 40.0).abs() < 1.0);
        // Four pixels across: two to a side, to within the quarter nothing here can tell.
        assert!((dot.half[0] - 2.0).abs() <= 0.25, "{}", dot.half[0]);
    }
}
