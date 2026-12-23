//! A model's interaction network: which species changes which, with the sign,
//! the model term and where it is written. The network is worked out from the
//! SBML by [`crate::derive`]; this module holds its format and the layout of
//! the drawing, which is in `network_view`.
//!
//! The format is the one of the INFLECT network demo's hand-written
//! connection files, which the INFLECT Models Viewer also draws.

use serde::{Deserialize, Serialize};

/// One paper's network, as `build_data` saves it beside the model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    /// "FirstAuthor Year".
    pub short: String,
    pub title: String,
    /// The disease area, a key such as `sepsis`.
    pub area: String,
    pub model: NetworkModel,
    /// `complete`, `partial` or `none`.
    pub coverage: String,
    pub coverage_note: String,
    /// What a reviewer should check.
    pub flags: Vec<String>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Where the connection file can be read, if known.
    pub source_url: String,
    /// Worked out from the SBML by this page ([`crate::derive`]), not
    /// written by hand. Always so in this viewer.
    pub derived: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkModel {
    pub name: String,
    pub formalism: String,
    pub host: String,
    pub scope: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub symbol: String,
    /// `pathogen`, `cell`, `mediator`, `hormone`, `intracellular`, `tissue`,
    /// `physiology`, `drug`, `signal` or `other`.
    pub kind: String,
    pub compartment: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edge {
    pub source: String,
    pub target: String,
    /// `produces`, `activates`, `recruits`, `proliferation`, `becomes`,
    /// `infects`, `inhibits`, `kills` or `binds`.
    pub relation: String,
    /// `+`, `-`, `flow`, or `mixed` (either way): the effect on the target.
    pub sign: String,
    pub detail: String,
    pub term: String,
    #[serde(rename = "where")]
    pub location: String,
    pub basis: String,
}

/// The effect of a connection on its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Up,
    Down,
    Flow,
    /// Up or down, depending on the state of the model.
    Mixed,
}

impl Edge {
    pub fn sign(&self) -> Sign {
        match self.sign.trim() {
            "+" => Sign::Up,
            "-" => Sign::Down,
            "flow" => Sign::Flow,
            _ => Sign::Mixed,
        }
    }
}

/// The groups of node kinds that get a colour, in the order of the colours.
pub const GROUPS: [&str; 8] = [
    "Cells",
    "Pathogens",
    "Mediators and hormones",
    "Intracellular",
    "Tissue and physiology",
    "Drugs and signals",
    "Other",
    "Model variables",
];

/// The index in [`GROUPS`] of a node kind.
pub fn group(kind: &str) -> usize {
    match kind {
        "cell" => 0,
        "pathogen" => 1,
        "mediator" | "hormone" => 2,
        "intracellular" => 3,
        "tissue" | "physiology" => 4,
        "drug" | "signal" => 5,
        "variable" => 7,
        _ => 6,
    }
}

impl Network {
    /// The connections whose two ends are both nodes, as node indexes.
    pub fn links(&self) -> Vec<(usize, usize)> {
        let at = |id: &str| self.nodes.iter().position(|n| n.id == id);
        self.edges
            .iter()
            .map(|e| (at(&e.source).unwrap_or(usize::MAX), at(&e.target).unwrap_or(usize::MAX)))
            .collect()
    }

    /// The nodes whose name, label or symbol contains `query`, ignoring case,
    /// and ignoring punctuation and spaces when that finds more: `il6` finds
    /// "IL-6". Nothing for an empty query.
    pub fn find(&self, query: &str) -> Vec<usize> {
        let lower = query.trim().to_lowercase();
        let bare = |s: &str| -> String { s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase() };
        let q = bare(&lower);
        if lower.is_empty() {
            return Vec::new();
        }
        (0..self.nodes.len())
            .filter(|&i| {
                let n = &self.nodes[i];
                [self.label(i), n.name.clone(), n.symbol.clone(), n.id.clone()].iter().any(|text| {
                    text.to_lowercase().contains(&lower) || (!q.is_empty() && bare(text).contains(&q))
                })
            })
            .collect()
    }

    /// The node's name, with its compartment when another node has the same
    /// name.
    pub fn label(&self, i: usize) -> String {
        let n = &self.nodes[i];
        let twin = self.nodes.iter().enumerate().any(|(j, m)| j != i && m.name == n.name);
        if twin && !n.compartment.is_empty() {
            format!("{} [{}]", n.name, n.compartment)
        } else {
            n.name.clone()
        }
    }
}

// ------------------------------------------------------------------- layout

/// The radius of a node's ball.
pub const RADIUS: f64 = 11.0;
/// The ideal length of a connection.
const SPRING: f64 = 120.0;
/// Space kept around the drawing.
const MARGIN: f64 = 24.0;
/// The label's approximate width per character, and the height of a line.
const CHAR_WIDTH: f64 = 6.6;
pub const LINE_HEIGHT: f64 = 14.0;
/// A label longer than this is broken into lines.
const LINE_CHARS: usize = 22;

/// Node positions and the size of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub positions: Vec<(f64, f64)>,
    pub width: f64,
    pub height: f64,
}

/// The half-width of the box a node and its label take, and how far it
/// reaches above and below the node's centre.
fn extent(label: &str) -> (f64, f64, f64) {
    let lines = label_lines(label);
    let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let half = (widest as f64 * CHAR_WIDTH / 2.0).max(RADIUS + 4.0);
    (half, RADIUS + 4.0, RADIUS + 6.0 + LINE_HEIGHT * lines.len() as f64)
}

/// A label broken at spaces into lines of about [`LINE_CHARS`] characters.
pub fn label_lines(label: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in label.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= LINE_CHARS => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// A force-directed layout. It depends only on the network, so a model is
/// always drawn the same way.
pub fn layout(net: &Network) -> Layout {
    let n = net.nodes.len();
    if n == 0 {
        return Layout { positions: Vec::new(), width: 2.0 * MARGIN, height: 2.0 * MARGIN };
    }
    let labels: Vec<String> = (0..n).map(|i| net.label(i)).collect();
    let mut pairs: Vec<(usize, usize)> = net
        .links()
        .into_iter()
        .filter(|&(a, b)| a < n && b < n && a != b)
        .map(|(a, b)| (a.min(b), a.max(b)))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();

    // Start on a circle, in the file's order.
    let ring = SPRING * (n as f64).sqrt() * 0.6;
    let mut pos: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            (ring * a.cos(), ring * a.sin())
        })
        .collect();

    // Fruchterman-Reingold, with a weak pull to the centre so that parts not
    // joined to the rest stay near it.
    let steps = 500;
    let k2 = SPRING * SPRING;
    for step in 0..steps {
        let heat = SPRING * 0.5 * (1.0 - step as f64 / steps as f64) + 0.5;
        let mut push = vec![(0.0, 0.0); n];
        for i in 0..n {
            for j in i + 1..n {
                let (dx, dy) = (pos[i].0 - pos[j].0, pos[i].1 - pos[j].1);
                let d2 = (dx * dx + dy * dy).max(1.0);
                // Only near nodes push, so that parts not joined to the rest
                // are not driven far away.
                if d2 > REACH * REACH {
                    continue;
                }
                let f = k2 / d2;
                push[i].0 += dx * f;
                push[i].1 += dy * f;
                push[j].0 -= dx * f;
                push[j].1 -= dy * f;
            }
        }
        for &(a, b) in &pairs {
            let (dx, dy) = (pos[a].0 - pos[b].0, pos[a].1 - pos[b].1);
            let d = (dx * dx + dy * dy).sqrt().max(1.0);
            let f = d / SPRING;
            push[a].0 -= dx * f;
            push[a].1 -= dy * f;
            push[b].0 += dx * f;
            push[b].1 += dy * f;
        }
        for i in 0..n {
            push[i].0 -= pos[i].0 * GRAVITY;
            push[i].1 -= pos[i].1 * GRAVITY;
            let len = (push[i].0 * push[i].0 + push[i].1 * push[i].1).sqrt();
            if len > 0.0 {
                let moved = len.min(heat);
                pos[i].0 += push[i].0 / len * moved;
                pos[i].1 += push[i].1 / len * moved;
            }
        }
    }

    // Turn the drawing so that it is wider than tall, as screens are: its
    // long axis becomes horizontal.
    let (mx, my) = pos.iter().fold((0.0, 0.0), |(x, y), p| (x + p.0 / n as f64, y + p.1 / n as f64));
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in &pos {
        let (x, y) = (p.0 - mx, p.1 - my);
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (sin, cos) = angle.sin_cos();
    for p in &mut pos {
        let (x, y) = (p.0 - mx, p.1 - my);
        *p = (x * cos + y * sin, -x * sin + y * cos);
    }

    // Move apart the nodes whose labels overlap.
    let boxes: Vec<(f64, f64, f64)> = labels.iter().map(|l| extent(l)).collect();
    for _ in 0..200 {
        let mut moved = false;
        for i in 0..n {
            for j in i + 1..n {
                let (wi, ui, di) = boxes[i];
                let (wj, uj, dj) = boxes[j];
                let dx = pos[j].0 - pos[i].0;
                let dy = pos[j].1 - pos[i].1;
                let over_x = wi + wj + 6.0 - dx.abs();
                // j below i: i's lower part meets j's upper part.
                let over_y = if dy >= 0.0 { di + uj } else { ui + dj } + 2.0 - dy.abs();
                if over_x > 0.0 && over_y > 0.0 {
                    moved = true;
                    if over_x < over_y {
                        let s = if dx >= 0.0 { 1.0 } else { -1.0 } * over_x / 2.0;
                        pos[i].0 -= s;
                        pos[j].0 += s;
                    } else {
                        let s = if dy >= 0.0 { 1.0 } else { -1.0 } * over_y / 2.0;
                        pos[i].1 -= s;
                        pos[j].1 += s;
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }

    // Shift into view, leaving room for the labels.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (p, (w, up, down)) in pos.iter().zip(&boxes) {
        x0 = x0.min(p.0 - w);
        x1 = x1.max(p.0 + w);
        y0 = y0.min(p.1 - up - SELF_LOOP);
        y1 = y1.max(p.1 + down);
    }
    for p in &mut pos {
        p.0 += MARGIN - x0;
        p.1 += MARGIN - y0;
    }
    Layout { positions: pos, width: x1 - x0 + 2.0 * MARGIN, height: y1 - y0 + 2.0 * MARGIN }
}

/// How far apart two nodes still push each other away.
const REACH: f64 = SPRING * 2.5;
/// The pull towards the centre.
const GRAVITY: f64 = 0.08;

/// How far a self-connection's loop reaches above its node.
const SELF_LOOP: f64 = 34.0;

/// The SVG path of each connection: straight when it is the only one between
/// its two nodes, bowed apart when there are several, and a loop above the
/// node when it acts on itself. Each path ends at the edge of the target's
/// ball, where the arrow or bar goes.
pub fn edge_paths(links: &[(usize, usize)], pos: &[(f64, f64)]) -> Vec<String> {
    // How many connections join each pair of nodes, either way round, and
    // which of them each one is.
    let mut counts = std::collections::HashMap::<(usize, usize), (usize, usize)>::new();
    for &(a, b) in links {
        counts.entry((a.min(b), a.max(b))).or_default().0 += 1;
    }
    links
        .iter()
        .map(|&(a, b)| {
            if a >= pos.len() || b >= pos.len() {
                return String::new();
            }
            let key = (a.min(b), a.max(b));
            let slot = counts.get_mut(&key).unwrap();
            let (count, k) = (slot.0, slot.1);
            slot.1 += 1;
            let (x, y) = pos[a];
            if a == b {
                let s = RADIUS * 0.7;
                let r = RADIUS + 4.0;
                return format!(
                    "M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
                    x - s,
                    y - s,
                    x - s - 20.0,
                    y - SELF_LOOP - 6.0,
                    x + s + 20.0,
                    y - SELF_LOOP - 6.0,
                    x + s + 2.0,
                    y - r + 1.0,
                );
            }
            let (tx, ty) = pos[b];
            // The bend is measured on the pair taken in a fixed order, so the
            // two directions of a pair bow to opposite sides.
            let (p, q) = (pos[key.0], pos[key.1]);
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let (nx, ny) = (-dy / len, dx / len);
            let bend = (k as f64 - (count as f64 - 1.0) / 2.0) * 26.0;
            let (cx, cy) = ((x + tx) / 2.0 + nx * bend, (y + ty) / 2.0 + ny * bend);
            let toward = |from: (f64, f64), to: (f64, f64), by: f64| {
                let (ex, ey) = (to.0 - from.0, to.1 - from.1);
                let l = (ex * ex + ey * ey).sqrt().max(1e-6);
                (from.0 + ex / l * by, from.1 + ey / l * by)
            };
            let start = toward((x, y), (cx, cy), RADIUS);
            let end = toward((tx, ty), (cx, cy), RADIUS + 3.0);
            if bend == 0.0 {
                format!("M {:.1} {:.1} L {:.1} {:.1}", start.0, start.1, end.0, end.1)
            } else {
                format!(
                    "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}",
                    start.0, start.1, cx, cy, end.0, end.1
                )
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net() -> Network {
        let node = |id: &str, name: &str| Node { id: id.into(), name: name.into(), kind: "cell".into(), ..Default::default() };
        let edge = |s: &str, t: &str, sign: &str| Edge { source: s.into(), target: t.into(), sign: sign.into(), ..Default::default() };
        Network {
            nodes: vec![node("a", "Alpha"), node("b", "Beta"), node("c", "Gamma"), node("d", "Delta")],
            edges: vec![edge("a", "b", "+"), edge("b", "a", "-"), edge("b", "c", "flow"), edge("c", "c", "+"), edge("a", "x", "+")],
            ..Default::default()
        }
    }

    #[test]
    fn layout_is_inside_and_repeatable() {
        let n = net();
        let l = layout(&n);
        assert_eq!(l, layout(&n));
        assert_eq!(l.positions.len(), 4);
        for &(x, y) in &l.positions {
            assert!(x.is_finite() && y.is_finite());
            assert!(x > 0.0 && x < l.width && y > 0.0 && y < l.height);
        }
        // No two balls on top of each other.
        for i in 0..4 {
            for j in i + 1..4 {
                let (a, b) = (l.positions[i], l.positions[j]);
                assert!(((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() > 2.0 * RADIUS);
            }
        }
    }

    #[test]
    fn paths_for_every_kind_of_connection() {
        let n = net();
        let l = layout(&n);
        let paths = edge_paths(&n.links(), &l.positions);
        assert_eq!(paths.len(), 5);
        assert!(paths[0].contains('Q') && paths[1].contains('Q'), "two ways between a and b are bowed");
        assert!(paths[2].contains('L'), "one connection is straight");
        assert!(paths[3].contains('C'), "a self-connection is a loop");
        assert!(paths[4].is_empty(), "an unknown node is not drawn");
        assert_eq!(n.edges[1].sign(), Sign::Down);
        assert_eq!(group("hormone"), group("mediator"));
    }

    #[test]
    fn finds_species_by_name_or_symbol() {
        let mut n = net();
        n.nodes[0].name = "IL-6".into();
        n.nodes[1].symbol = "TNF_a".into();
        assert_eq!(n.find("il6"), vec![0]);
        assert_eq!(n.find("IL-6"), vec![0]);
        assert_eq!(n.find("tnf"), vec![1]);
        assert_eq!(n.find("  "), Vec::<usize>::new());
        assert_eq!(n.find("zzz"), Vec::<usize>::new());
        assert_eq!(n.find("a").len(), 4, "every name has an a");
    }

    #[test]
    fn twin_names_get_their_compartment() {
        let mut n = net();
        n.nodes[1].name = "Alpha".into();
        n.nodes[1].compartment = "nucleus".into();
        assert_eq!(n.label(1), "Alpha [nucleus]");
        assert_eq!(n.label(2), "Gamma");
    }
}

