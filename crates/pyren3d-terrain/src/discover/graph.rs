//! The trail graph of the discovery, built from the US-19 extract.
//!
//! * Nodes: the vertices where ways meet (a way's ends, and any vertex two
//!   ways share or one way visits twice; OSM ways share their junction
//!   nodes, so equal coordinates mean the same node, to the centimetre).
//! * Edges: the stretch of one way between two nodes. Each keeps its
//!   geometry (for anchoring and for drawing) and a height profile at a
//!   uniform step of at most [`STEP_M`] (25 m, the US-25 « segments US-19 »)
//!   along the path, heights from the DEM the viewer has loaded, with the
//!   technicity `m_tech` of each piece (sac_scale of the way × the surface
//!   under the middle of the piece, the same table as the Réaliste).
//! * Places are anchored on the nearest point of an edge (rounded to its
//!   profile step) and the edge is split there, so a start or a destination
//!   is always a node.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::physio::model::{m_tech, Surface};
use crate::physio::params::Params;
use crate::trails::Difficulty;

/// Longest piece of the height profile, metres.
pub const STEP_M: f64 = 25.0;
/// Coordinates are keyed to the centimetre to find shared vertices.
const KEY_SCALE: f64 = 100.0;
/// Cell of the segment index, metres.
const CELL_M: f64 = 50.0;

/// One way of the extract, in local metres (east, north).
#[derive(Clone, Copy, Debug)]
pub struct WayInput<'a> {
    /// Index of the way in the trails list.
    pub way: usize,
    pub points: &'a [[f64; 2]],
    pub difficulty: Difficulty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub x: f64,
    pub y: f64,
    pub h: f64,
}

/// A stretch of one way between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub way: usize,
    pub difficulty: Difficulty,
    /// Geometry from `a` to `b`, local metres.
    pub line: Vec<[f64; 2]>,
    /// Length along the path, metres.
    pub length_m: f64,
    /// Heights every `step_m` along the path, from `a` (n + 1 values).
    pub heights: Vec<f64>,
    /// `m_tech` of each piece (n values).
    pub tech: Vec<f64>,
    /// Ground under each piece (n values): the US-30 grip rule needs it.
    pub surface: Vec<Surface>,
    pub step_m: f64,
}

impl Edge {
    pub fn pieces(&self) -> usize {
        self.tech.len()
    }

    pub fn max_altitude_m(&self) -> f64 {
        self.heights.iter().copied().fold(f64::MIN, f64::max)
    }

    /// D+ and D− from `a` to `b`.
    pub fn climb(&self) -> (f64, f64) {
        let mut up = 0.0;
        let mut down = 0.0;
        for w in self.heights.windows(2) {
            let d = w[1] - w[0];
            if d > 0.0 {
                up += d;
            } else {
                down -= d;
            }
        }
        (up, down)
    }
}

/// An edge taken in one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Leg {
    pub edge: usize,
    /// From `a` to `b`.
    pub forward: bool,
}

/// The nearest profile point of an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub edge: usize,
    /// Index of the profile point (0 … n).
    pub k: usize,
    /// From the anchored point to the edge, metres.
    pub distance_m: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Per node, its edges.
    adj: Vec<Vec<usize>>,
    /// Segment index: cell → (edge, segment of its line).
    cells: HashMap<(i64, i64), Vec<(u32, u32)>>,
}

impl Graph {
    /// How many edges meet at `node` (its connectivity; 0 out of range).
    pub fn degree(&self, node: usize) -> usize {
        self.adj.get(node).map_or(0, Vec::len)
    }
}

fn key(p: [f64; 2]) -> (i64, i64) {
    (
        (p[0] * KEY_SCALE).round() as i64,
        (p[1] * KEY_SCALE).round() as i64,
    )
}

fn cell(v: f64) -> i64 {
    (v / CELL_M).floor() as i64
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Nearest point of segment `a`–`b` to `p`: (parameter 0…1, distance).
fn nearest_on(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (t, dist(p, [a[0] + dx * t, a[1] + dy * t]))
}

/// Points at the arc distances `at` (ascending) along `line`.
fn points_at(line: &[[f64; 2]], at: &[f64]) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(at.len());
    let mut seg = 0usize;
    let mut start = 0.0;
    for &d in at {
        while seg + 1 < line.len() - 1 && start + dist(line[seg], line[seg + 1]) < d {
            start += dist(line[seg], line[seg + 1]);
            seg += 1;
        }
        let (a, b) = (line[seg], line[(seg + 1).min(line.len() - 1)]);
        let len = dist(a, b);
        let t = if len > 0.0 {
            ((d - start) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out
}

fn polyline_length(line: &[[f64; 2]]) -> f64 {
    line.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Splits `line` at arc distance `s`: (`[..s]`, `[s..]`).
fn split_line(line: &[[f64; 2]], s: f64) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let mut acc = 0.0;
    for i in 0..line.len().saturating_sub(1) {
        let len = dist(line[i], line[i + 1]);
        if acc + len >= s || i + 2 == line.len() {
            let t = if len > 0.0 {
                ((s - acc) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let p = [
                line[i][0] + (line[i + 1][0] - line[i][0]) * t,
                line[i][1] + (line[i + 1][1] - line[i][1]) * t,
            ];
            let mut head = line[..=i].to_vec();
            if dist(*head.last().expect("head"), p) > 1e-9 {
                head.push(p);
            }
            let mut tail = vec![p];
            for q in &line[i + 1..] {
                if dist(*tail.last().expect("tail"), *q) > 1e-9 {
                    tail.push(*q);
                }
            }
            if tail.len() < 2 {
                tail.push(p);
            }
            if head.len() < 2 {
                head.push(p);
            }
            return (head, tail);
        }
        acc += len;
    }
    (line.to_vec(), vec![*line.last().expect("line"); 2])
}

#[derive(Clone, Copy, PartialEq)]
struct Item(f64, usize);

impl Eq for Item {}

impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Item {
    /// Min-heap on the cost, then on the node (deterministic).
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

/// Shortest paths from one node.
#[derive(Clone, Debug)]
pub struct Tree {
    pub source: usize,
    /// Cost from the source (∞ when unreached).
    pub cost: Vec<f64>,
    /// The leg arriving at each node.
    pub via: Vec<Option<Leg>>,
}

impl Tree {
    pub fn reached(&self, node: usize) -> bool {
        self.cost.get(node).is_some_and(|c| c.is_finite())
    }
}

impl Graph {
    /// Builds the graph. `height` gives the ground height (`None` where no
    /// tile covers the point: the previous height is kept); `surface` the
    /// ground under a point (glacier, scree, rock…), as in the Réaliste.
    pub fn build(
        ways: &[WayInput<'_>],
        height: impl Fn(f64, f64) -> Option<f64>,
        surface: impl Fn(f64, f64) -> Surface,
        params: &Params,
    ) -> Graph {
        let clean: Vec<Vec<[f64; 2]>> = ways
            .iter()
            .map(|w| {
                let mut out: Vec<[f64; 2]> = Vec::with_capacity(w.points.len());
                for &p in w.points {
                    if p[0].is_finite()
                        && p[1].is_finite()
                        && out.last().is_none_or(|q| key(*q) != key(p))
                    {
                        out.push(p);
                    }
                }
                out
            })
            .collect();
        let mut count: HashMap<(i64, i64), u32> = HashMap::new();
        for line in clean.iter().filter(|l| l.len() >= 2) {
            let last = line.len() - 1;
            for (i, p) in line.iter().enumerate() {
                let add = if i == 0 || i == last { 2 } else { 1 };
                *count.entry(key(*p)).or_default() += add;
            }
        }
        let mut graph = Graph::default();
        let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
        let mut last_h = 0.0;
        let mut node_of = |graph: &mut Graph, p: [f64; 2], last_h: &mut f64| -> usize {
            *ids.entry(key(p)).or_insert_with(|| {
                let h = height(p[0], p[1]).unwrap_or(*last_h);
                *last_h = h;
                graph.nodes.push(Node {
                    x: p[0],
                    y: p[1],
                    h,
                });
                graph.adj.push(Vec::new());
                graph.nodes.len() - 1
            })
        };
        for (w, line) in ways.iter().zip(&clean) {
            if line.len() < 2 {
                continue;
            }
            let mut piece: Vec<[f64; 2]> = vec![line[0]];
            for (i, &p) in line.iter().enumerate().skip(1) {
                piece.push(p);
                let is_node = i == line.len() - 1 || count.get(&key(p)).copied().unwrap_or(0) >= 2;
                if !is_node {
                    continue;
                }
                let a = node_of(&mut graph, piece[0], &mut last_h);
                let b = node_of(&mut graph, p, &mut last_h);
                let length = polyline_length(&piece);
                if length > 0.01 {
                    let n = ((length / STEP_M).ceil() as usize).max(1);
                    let step = length / n as f64;
                    let at: Vec<f64> = (0..=n).map(|k| k as f64 * step).collect();
                    let pts = points_at(&piece, &at);
                    let mut heights = Vec::with_capacity(n + 1);
                    for (k, q) in pts.iter().enumerate() {
                        let h = if k == 0 {
                            graph.nodes[a].h
                        } else if k == n {
                            graph.nodes[b].h
                        } else {
                            height(q[0], q[1]).unwrap_or(last_h)
                        };
                        last_h = h;
                        heights.push(h);
                    }
                    let mids: Vec<f64> = (0..n).map(|k| (k as f64 + 0.5) * step).collect();
                    let surfaces: Vec<Surface> = points_at(&piece, &mids)
                        .iter()
                        .map(|q| surface(q[0], q[1]))
                        .collect();
                    let tech = surfaces
                        .iter()
                        .map(|&s| m_tech(params, Some(w.difficulty), s))
                        .collect();
                    graph.push_edge(Edge {
                        a,
                        b,
                        way: w.way,
                        difficulty: w.difficulty,
                        line: std::mem::take(&mut piece),
                        length_m: length,
                        heights,
                        tech,
                        surface: surfaces,
                        step_m: step,
                    });
                }
                piece = vec![p];
            }
        }
        graph.reindex();
        graph
    }

    fn push_edge(&mut self, edge: Edge) -> usize {
        let id = self.edges.len();
        self.adj[edge.a].push(id);
        if edge.b != edge.a {
            self.adj[edge.b].push(id);
        }
        self.edges.push(edge);
        id
    }

    /// Rebuilds the segment index (after splits).
    pub fn reindex(&mut self) {
        self.cells.clear();
        for (e, edge) in self.edges.iter().enumerate() {
            for (s, w) in edge.line.windows(2).enumerate() {
                let (x0, x1) = (cell(w[0][0].min(w[1][0])), cell(w[0][0].max(w[1][0])));
                let (y0, y1) = (cell(w[0][1].min(w[1][1])), cell(w[0][1].max(w[1][1])));
                for cx in x0..=x1 {
                    for cy in y0..=y1 {
                        self.cells
                            .entry((cx, cy))
                            .or_default()
                            .push((e as u32, s as u32));
                    }
                }
            }
        }
    }

    pub fn edges_of(&self, node: usize) -> &[usize] {
        self.adj.get(node).map_or(&[], Vec::as_slice)
    }

    /// Nearest profile point of any edge within `radius` of `p`.
    pub fn nearest(&self, p: [f64; 2], radius: f64) -> Option<Anchor> {
        let mut best: Option<(f64, usize, f64)> = None;
        for cx in cell(p[0] - radius)..=cell(p[0] + radius) {
            for cy in cell(p[1] - radius)..=cell(p[1] + radius) {
                let Some(list) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                // A segment over several cells is seen again: same result.
                for &(e, s) in list {
                    let line = &self.edges[e as usize].line;
                    let (a, b) = (line[s as usize], line[s as usize + 1]);
                    let (t, d) = nearest_on(p, a, b);
                    if d <= radius && best.is_none_or(|(bd, be, _)| (d, e as usize) < (bd, be)) {
                        let before: f64 = polyline_length(&line[..=s as usize]);
                        best = Some((d, e as usize, before + t * dist(a, b)));
                    }
                }
            }
        }
        best.map(|(d, e, s)| {
            let edge = &self.edges[e];
            let k = ((s / edge.step_m).round() as usize).min(edge.pieces());
            Anchor {
                edge: e,
                k,
                distance_m: d,
            }
        })
    }

    /// US-37: the nearest profile point of each edge within `radius` of
    /// `p`, nearest first (ties by edge id): the candidates of an off-trail
    /// approach.
    pub fn nearest_per_edge(&self, p: [f64; 2], radius: f64) -> Vec<Anchor> {
        let mut best: HashMap<usize, (f64, f64)> = HashMap::new();
        for cx in cell(p[0] - radius)..=cell(p[0] + radius) {
            for cy in cell(p[1] - radius)..=cell(p[1] + radius) {
                let Some(list) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                for &(e, s) in list {
                    let line = &self.edges[e as usize].line;
                    let (a, b) = (line[s as usize], line[s as usize + 1]);
                    let (t, d) = nearest_on(p, a, b);
                    if d > radius {
                        continue;
                    }
                    let slot = best.entry(e as usize).or_insert((f64::INFINITY, 0.0));
                    if d < slot.0 {
                        let before: f64 = polyline_length(&line[..=s as usize]);
                        *slot = (d, before + t * dist(a, b));
                    }
                }
            }
        }
        let mut out: Vec<Anchor> = best
            .into_iter()
            .map(|(e, (_, s))| {
                let edge = &self.edges[e];
                let k = ((s / edge.step_m).round() as usize).min(edge.pieces());
                let q = self.point_at(e, k);
                Anchor {
                    edge: e,
                    k,
                    distance_m: dist(p, q),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            a.distance_m
                .total_cmp(&b.distance_m)
                .then(a.edge.cmp(&b.edge))
        });
        out
    }

    /// US-37: the profile point `k` of edge `e` (local metres).
    pub fn point_at(&self, e: usize, k: usize) -> [f64; 2] {
        let edge = &self.edges[e];
        let s = (k as f64 * edge.step_m).min(edge.length_m);
        points_at(&edge.line, &[s])[0]
    }

    /// Nearest profile point to any of `rings` (a lake shore, densified
    /// every 20 m), within `radius`.
    pub fn nearest_to_outline(&self, rings: &[Vec<[f64; 2]>], radius: f64) -> Option<Anchor> {
        let mut best: Option<Anchor> = None;
        for ring in rings {
            for w in ring.windows(2) {
                let len = dist(w[0], w[1]);
                let n = ((len / 20.0).ceil() as usize).max(1);
                for k in 0..=n {
                    let t = k as f64 / n as f64;
                    let p = [
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                    ];
                    if let Some(a) = self.nearest(p, radius) {
                        if best.is_none_or(|b| a.distance_m < b.distance_m) {
                            best = Some(a);
                        }
                    }
                }
            }
        }
        best
    }

    /// Makes every anchor a node (splitting edges), and returns the node of
    /// each. The segment index is rebuilt.
    pub fn split(&mut self, anchors: &[Anchor]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..anchors.len()).collect();
        // Per edge, from the far end back: the head keeps the edge id and
        // the smaller indices stay valid.
        order.sort_by(|&i, &j| {
            (anchors[i].edge, std::cmp::Reverse(anchors[i].k))
                .cmp(&(anchors[j].edge, std::cmp::Reverse(anchors[j].k)))
        });
        let mut out = vec![0usize; anchors.len()];
        let mut done: HashMap<(usize, usize), usize> = HashMap::new();
        for i in order {
            let Anchor { edge, k, .. } = anchors[i];
            if let Some(&node) = done.get(&(edge, k)) {
                out[i] = node;
                continue;
            }
            let node = self.split_edge(edge, k);
            done.insert((edge, k), node);
            out[i] = node;
        }
        self.reindex();
        out
    }

    /// Splits edge `e` at profile point `k`; the node there.
    fn split_edge(&mut self, e: usize, k: usize) -> usize {
        let n = self.edges[e].pieces();
        if k == 0 {
            return self.edges[e].a;
        }
        if k >= n {
            return self.edges[e].b;
        }
        let edge = self.edges[e].clone();
        let s = k as f64 * edge.step_m;
        let (head, tail) = split_line(&edge.line, s);
        let p = head[head.len() - 1];
        let node = self.nodes.len();
        self.nodes.push(Node {
            x: p[0],
            y: p[1],
            h: edge.heights[k],
        });
        self.adj.push(Vec::new());
        // The head keeps the id: a → node.
        let old_b = edge.b;
        if let Some(list) = self.adj.get_mut(old_b) {
            if let Some(pos) = list.iter().position(|&x| x == e) {
                if old_b != edge.a {
                    list.remove(pos);
                } else {
                    // A closed way (a == b): keep the one entry for `a`.
                }
            }
        }
        self.adj[node].push(e);
        {
            let h = &mut self.edges[e];
            h.b = node;
            h.line = head;
            h.length_m = s;
            h.heights.truncate(k + 1);
            h.tech.truncate(k);
            h.surface.truncate(k);
        }
        self.push_edge(Edge {
            a: node,
            b: old_b,
            way: edge.way,
            difficulty: edge.difficulty,
            line: tail,
            length_m: edge.length_m - s,
            heights: edge.heights[k..].to_vec(),
            tech: edge.tech[k..].to_vec(),
            surface: edge.surface[k..].to_vec(),
            step_m: edge.step_m,
        });
        node
    }

    /// The other end of edge `e` from `node`, and the leg taken.
    pub fn across(&self, e: usize, node: usize) -> Option<(usize, Leg)> {
        let edge = self.edges.get(e)?;
        if edge.a == node {
            Some((
                edge.b,
                Leg {
                    edge: e,
                    forward: true,
                },
            ))
        } else if edge.b == node {
            Some((
                edge.a,
                Leg {
                    edge: e,
                    forward: false,
                },
            ))
        } else {
            None
        }
    }

    /// Dijkstra on the path length, up to `max_m`. `penalty(edge)` scales
    /// the cost of an edge (1 for none).
    pub fn shortest(&self, source: usize, max_m: f64, penalty: impl Fn(usize) -> f64) -> Tree {
        let mut cost = vec![f64::INFINITY; self.nodes.len()];
        let mut via: Vec<Option<Leg>> = vec![None; self.nodes.len()];
        let mut heap = BinaryHeap::new();
        if source < cost.len() {
            cost[source] = 0.0;
            heap.push(Item(0.0, source));
        }
        while let Some(Item(c, u)) = heap.pop() {
            if c > cost[u] {
                continue;
            }
            for &e in self.edges_of(u) {
                let Some((v, leg)) = self.across(e, u) else {
                    continue;
                };
                let next = c + self.edges[e].length_m * penalty(e);
                if next <= max_m && next < cost[v] {
                    cost[v] = next;
                    via[v] = Some(leg);
                    heap.push(Item(next, v));
                }
            }
        }
        Tree { source, cost, via }
    }

    /// The legs from the tree's source to `target`.
    pub fn path(&self, tree: &Tree, target: usize) -> Option<Vec<Leg>> {
        if !tree.reached(target) {
            return None;
        }
        let mut legs = Vec::new();
        let mut at = target;
        while at != tree.source {
            let leg = tree.via[at]?;
            legs.push(leg);
            let edge = &self.edges[leg.edge];
            at = if leg.forward { edge.a } else { edge.b };
            if legs.len() > self.edges.len() {
                return None;
            }
        }
        legs.reverse();
        Some(legs)
    }

    /// Geometry of `legs`, in order, without repeated joints.
    pub fn legs_line(&self, legs: &[Leg]) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for leg in legs {
            let line = &self.edges[leg.edge].line;
            let pts: Box<dyn Iterator<Item = &[f64; 2]>> = if leg.forward {
                Box::new(line.iter())
            } else {
                Box::new(line.iter().rev())
            };
            for &p in pts {
                if out.last().is_none_or(|q| dist(*q, p) > 1e-6) {
                    out.push(p);
                }
            }
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A plane rising 0.1 m per metre north, 1 000 m at y = 0.
    pub fn plane(_x: f64, y: f64) -> Option<f64> {
        Some(1_000.0 + 0.1 * y)
    }

    /// A small network (metres):
    ///
    /// ```text
    ///        D (0, 1000)
    ///        |  way 1 (T3)
    ///        C (0, 500) ---- way 2 (T1) ---- E (600, 500)
    ///        |  way 0 (T2), passes through C          |
    ///        A (0, 0)  ---- way 3 (unrated) --------- F (600, 0) — way 4 up to E
    /// ```
    pub fn network() -> Vec<(Vec<[f64; 2]>, Difficulty)> {
        vec![
            // Way 0: A → C → G (0, 700): C is an interior vertex shared.
            (
                vec![[0.0, 0.0], [0.0, 250.0], [0.0, 500.0], [0.0, 700.0]],
                Difficulty::T2,
            ),
            (vec![[0.0, 700.0], [0.0, 1_000.0]], Difficulty::T3),
            (vec![[0.0, 500.0], [600.0, 500.0]], Difficulty::T1),
            (vec![[0.0, 0.0], [600.0, 0.0]], Difficulty::Unrated),
            (vec![[600.0, 0.0], [600.0, 500.0]], Difficulty::T1),
        ]
    }

    pub fn build_network() -> Graph {
        let net = network();
        let inputs: Vec<WayInput<'_>> = net
            .iter()
            .enumerate()
            .map(|(i, (pts, d))| WayInput {
                way: i,
                points: pts,
                difficulty: *d,
            })
            .collect();
        Graph::build(&inputs, plane, |_, _| Surface::Normal, Params::v1())
    }

    #[test]
    fn junctions_split_ways_into_edges() {
        let g = build_network();
        // Nodes: A, C, G, D, E, F.
        assert_eq!(g.nodes.len(), 6);
        // Way 0 is split at C: A–C and C–G; plus G–D, C–E, A–F, F–E.
        assert_eq!(g.edges.len(), 6);
        let c = g
            .nodes
            .iter()
            .position(|n| n.x == 0.0 && n.y == 500.0)
            .unwrap();
        assert_eq!(g.edges_of(c).len(), 3);
        for e in &g.edges {
            assert!(e.step_m <= STEP_M + 1e-9);
            assert_eq!(e.heights.len(), e.pieces() + 1);
            assert!((e.step_m * e.pieces() as f64 - e.length_m).abs() < 1e-6);
        }
        // Heights from the DEM: 1 000 m at A, 1 050 m at C.
        assert_eq!(g.nodes[c].h, 1_050.0);
        let ac = g
            .edges
            .iter()
            .find(|e| e.way == 0 && e.line[0] == [0.0, 0.0])
            .unwrap();
        assert_eq!(ac.length_m, 500.0);
        assert_eq!(ac.pieces(), 20);
        assert_eq!(ac.climb(), (50.0, 0.0));
        assert_eq!(ac.max_altitude_m(), 1_050.0);
        // m_tech from the sac_scale table: T2 × 1,00; the T3 way × 1,10.
        assert!(ac.tech.iter().all(|&t| t == 1.0));
        let gd = g.edges.iter().find(|e| e.way == 1).unwrap();
        assert!(gd.tech.iter().all(|&t| (t - 1.1).abs() < 1e-12));
    }

    #[test]
    fn surface_adds_its_malus() {
        let pts = vec![[0.0, 0.0], [0.0, 100.0]];
        let input = [WayInput {
            way: 0,
            points: &pts,
            difficulty: Difficulty::T4,
        }];
        let g = Graph::build(
            &input,
            plane,
            |_, y| {
                if y > 50.0 {
                    Surface::Glacier
                } else {
                    Surface::Normal
                }
            },
            Params::v1(),
        );
        let e = &g.edges[0];
        assert_eq!(e.tech, vec![1.25, 1.25, 1.45, 1.45]);
    }

    #[test]
    fn anchoring_and_splitting_make_nodes() {
        let mut g = build_network();
        // 30 m east of the A–C edge at y = 210: anchored at the 200 m point.
        let a = g.nearest([30.0, 210.0], 100.0).expect("anchored");
        assert!((a.distance_m - 30.0).abs() < 1e-9);
        assert_eq!(a.k, 8);
        assert!(g.nearest([300.0, 250.0], 100.0).is_none());
        let before = g.nodes.len();
        let nodes = g.split(&[a, a]);
        assert_eq!(nodes[0], nodes[1]);
        assert_eq!(g.nodes.len(), before + 1);
        let n = g.nodes[nodes[0]];
        assert_eq!((n.x, n.y, n.h), (0.0, 200.0, 1_020.0));
        assert_eq!(g.edges_of(nodes[0]).len(), 2);
        let lengths: f64 = g.edges.iter().map(|e| e.length_m).sum();
        assert!((lengths - (700.0 + 300.0 + 600.0 + 600.0 + 500.0)).abs() < 1e-6);
        // An anchor at an end is that node.
        let end = g.nearest([0.0, -5.0], 50.0).unwrap();
        assert_eq!(end.k, 0);
        let again = g.split(&[end]);
        assert_eq!(g.nodes[again[0]].y, 0.0);
    }

    #[test]
    fn two_anchors_on_one_edge() {
        let mut g = build_network();
        let a1 = g.nearest([0.0, 100.0], 10.0).unwrap();
        let a2 = g.nearest([0.0, 400.0], 10.0).unwrap();
        assert_eq!(a1.edge, a2.edge);
        let nodes = g.split(&[a1, a2]);
        assert_eq!(g.nodes[nodes[0]].y, 100.0);
        assert_eq!(g.nodes[nodes[1]].y, 400.0);
        let tree = g.shortest(nodes[0], f64::INFINITY, |_| 1.0);
        assert!((tree.cost[nodes[1]] - 300.0).abs() < 1e-6);
    }

    #[test]
    fn shortest_paths_and_their_legs() {
        let g = build_network();
        let find = |x: f64, y: f64| g.nodes.iter().position(|n| n.x == x && n.y == y).unwrap();
        let (a, e, d) = (find(0.0, 0.0), find(600.0, 500.0), find(0.0, 1_000.0));
        let tree = g.shortest(a, f64::INFINITY, |_| 1.0);
        assert!((tree.cost[e] - 1_100.0).abs() < 1e-6);
        assert!((tree.cost[d] - 1_000.0).abs() < 1e-6);
        let legs = g.path(&tree, d).unwrap();
        assert_eq!(legs.len(), 3);
        let line = g.legs_line(&legs);
        assert_eq!(line.first(), Some(&[0.0, 0.0]));
        assert_eq!(line.last(), Some(&[0.0, 1_000.0]));
        // Bounded: D is out of reach within 900 m.
        let short = g.shortest(a, 900.0, |_| 1.0);
        assert!(!short.reached(d));
        // A penalty moves the path: A → E avoiding A–C goes by F.
        let penalised = g.shortest(a, f64::INFINITY, |edge| {
            if g.edges[edge].way == 0 {
                10.0
            } else {
                1.0
            }
        });
        let legs = g.path(&penalised, e).unwrap();
        assert!(legs.iter().all(|l| g.edges[l.edge].way != 0));
    }

    #[test]
    fn split_line_keeps_the_geometry() {
        let line = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let (h, t) = split_line(&line, 15.0);
        assert_eq!(h, vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]);
        assert_eq!(t, vec![[10.0, 5.0], [10.0, 10.0]]);
        assert_eq!(
            points_at(&line, &[0.0, 5.0, 10.0, 20.0]),
            vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 10.0]]
        );
    }
}
