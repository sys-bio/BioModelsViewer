//! A model's network worked out from its SBML.
//!
//! - The balls are the model's species, and the variables its rate rules
//!   set (most models of the INFLECT database are written that way).
//! - A reaction joins what it uses up to what it makes ("becomes"), and each
//!   other ball its rate law reads to what it makes, or to what it uses up
//!   when it makes nothing.
//! - A rate or assignment rule joins each ball its formula reads to the ball
//!   it sets.
//!
//! The sign of an effect is found by evaluating the formula at a dozen
//! sample points and seeing which way it moves when that ball is raised. An
//! effect that moves it both ways is "either way". The effect of a ball on
//! itself, such as decay, is not drawn. Parameters set by assignment rules
//! are seen through: a rate law that reads one reads what its rule reads.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use mc_core::eval::{AVOGADRO, Eval, TIME};
use mc_core::fmt::infix;
use sbml_io::{Math, Model, Rule};

use crate::network::{Edge, Network, NetworkModel, Node};
use crate::transform;

/// How many sample points the signs are taken from.
const SAMPLES: usize = 12;
/// The relative step for the slope.
const STEP: f64 = 1e-4;

/// The effect of raising a ball on a formula.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Effect {
    Up,
    Down,
    /// Up at some sample points, down at others.
    Both,
    /// No change at any sample point that could be evaluated.
    Unknown,
}

impl Effect {
    fn flip(self) -> Self {
        match self {
            Effect::Up => Effect::Down,
            Effect::Down => Effect::Up,
            other => other,
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Effect::Up => "+",
            Effect::Down => "-",
            Effect::Both | Effect::Unknown => "mixed",
        }
    }

    fn relation(self) -> &'static str {
        match self {
            Effect::Up => "increases",
            Effect::Down => "decreases",
            Effect::Both => "affects either way",
            Effect::Unknown => "affects",
        }
    }
}

/// Evaluates formulas with the balls at one sample point.
struct Context<'a> {
    /// The value of each parameter, compartment and constant.
    base: HashMap<String, f64>,
    /// The balls, by id.
    nodes: HashMap<String, usize>,
    /// The value of each ball at each sample point.
    samples: Vec<Vec<f64>>,
    /// Assignment rules of what is not a ball, seen through.
    assign: HashMap<String, &'a Math>,
    /// The balls each of those rules reads, directly or not.
    depends: HashMap<String, HashSet<usize>>,
    /// Each rule's value at each sample point, with no ball moved.
    cache: RefCell<Vec<HashMap<String, f64>>>,
    /// The local parameters of the reaction being read.
    locals: RefCell<HashMap<String, f64>>,
    sample: Cell<usize>,
    /// One ball moved off its sample value.
    moved: Cell<Option<(usize, f64)>>,
    depth: Cell<usize>,
}

impl Context<'_> {
    fn value(&self, id: &str) -> Option<f64> {
        if let Some(v) = self.locals.borrow().get(id) {
            return Some(*v);
        }
        if let Some(&i) = self.nodes.get(id) {
            return Some(match self.moved.get() {
                Some((j, v)) if j == i => v,
                _ => self.samples[self.sample.get()][i],
            });
        }
        if let Some(math) = self.assign.get(id) {
            // A rule that does not read the moved ball has its value at the
            // sample point, worked out once.
            let fixed = match self.moved.get() {
                Some((j, _)) => !self.depends.get(id).is_some_and(|d| d.contains(&j)),
                None => true,
            };
            if fixed && let Some(&v) = self.cache.borrow()[self.sample.get()].get(id) {
                return Some(v);
            }
            // A loop of assignment rules is not valid SBML; stop it anyway.
            if self.depth.get() > 64 {
                return None;
            }
            self.depth.set(self.depth.get() + 1);
            let v = self.eval(math);
            self.depth.set(self.depth.get() - 1);
            if fixed {
                self.cache.borrow_mut()[self.sample.get()].insert(id.to_string(), v);
            }
            return Some(v);
        }
        self.base.get(id).copied()
    }

    fn eval(&self, math: &Math) -> f64 {
        let env = |id: &str| self.value(id);
        Eval::<f64>::new(&env).eval(math)
    }

    /// Which way `math` moves when ball `i` is raised.
    fn effect(&self, math: &Math, i: usize) -> Effect {
        let (mut up, mut down) = (false, false);
        for s in 0..self.samples.len() {
            self.sample.set(s);
            let v = self.samples[s][i];
            self.moved.set(Some((i, v * (1.0 + STEP))));
            let high = self.eval(math);
            self.moved.set(Some((i, v * (1.0 - STEP))));
            let low = self.eval(math);
            self.moved.set(None);
            let change = high - low;
            // Rounding noise is about 1e-16 of the value; a real effect,
            // however weak, is well above it.
            if !change.is_finite() || change.abs() <= 1e-13 * (high.abs() + low.abs()) {
                continue;
            }
            if change > 0.0 {
                up = true;
            } else {
                down = true;
            }
        }
        match (up, down) {
            (true, false) => Effect::Up,
            (false, true) => Effect::Down,
            (true, true) => Effect::Both,
            (false, false) => Effect::Unknown,
        }
    }

    /// The balls `math` reads, directly or through assignment rules.
    fn reads(&self, math: &Math) -> Vec<usize> {
        let mut found = HashSet::new();
        let mut seen = HashSet::new();
        let mut todo = vec![math];
        while let Some(m) = todo.pop() {
            let mut ids = HashSet::new();
            idents(m, &mut ids);
            for id in ids {
                if self.locals.borrow().contains_key(&id) {
                    continue;
                }
                if let Some(&i) = self.nodes.get(&id) {
                    found.insert(i);
                } else if let Some(rule) = self.assign.get(&id)
                    && seen.insert(id)
                {
                    todo.push(rule);
                }
            }
        }
        let mut found: Vec<usize> = found.into_iter().collect();
        found.sort_unstable();
        found
    }
}

/// The identifiers in `math`.
fn idents(math: &Math, out: &mut HashSet<String>) {
    if let Math::Ident(id) = math {
        out.insert(id.clone());
        return;
    }
    transform::map_children(math, &mut |child| {
        idents(child, out);
        Math::int(0)
    });
}

/// Numbers in `[0, 1)`, the same every time.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// One connection, before connections with the same ends and sign are merged.
struct Found {
    source: usize,
    target: usize,
    effect: Option<Effect>,
    detail: String,
    term: String,
    location: String,
}

/// The network of `model`, worked out from its reactions and rules.
pub fn derive(model: &Model) -> Network {
    let mut m = model.clone();
    transform::inline_functions(&mut m);

    // The balls: species, then what rate rules set that is not a species.
    let mut ids: Vec<String> = m.species.iter().map(|s| s.id.clone()).collect();
    for rule in &m.rules {
        if let Rule::Rate { variable, .. } = rule
            && !ids.contains(variable)
        {
            ids.push(variable.clone());
        }
    }
    let nodes: HashMap<String, usize> = ids.iter().enumerate().map(|(i, id)| (id.clone(), i)).collect();

    let mut base = HashMap::new();
    for c in &m.compartments {
        base.insert(c.id.clone(), c.size.unwrap_or(1.0));
    }
    for p in &m.parameters {
        base.insert(p.id.clone(), p.value.unwrap_or(1.0));
    }
    base.insert(TIME.to_string(), 10.0);
    base.insert(AVOGADRO.to_string(), 6.02214076e23);
    for s in &m.species {
        if let Some(v) = s.initial_concentration.or(s.initial_amount) {
            base.insert(s.id.clone(), v);
        }
    }
    // Initial assignments set many starting values and constants; one may
    // read another, so a few rounds.
    for _ in 0..4 {
        let found: Vec<(String, f64)> = m
            .initial_assignments
            .iter()
            .filter_map(|ia| {
                let env = |id: &str| base.get(id).copied();
                let v = Eval::<f64>::new(&env).eval(ia.math.as_ref()?);
                v.is_finite().then(|| (ia.symbol.clone(), v))
            })
            .collect();
        base.extend(found);
    }

    // Each ball's starting value sets the scale of its samples.
    let scales: Vec<f64> = ids
        .iter()
        .map(|id| {
            let v = base.get(id).copied().unwrap_or(1.0).abs();
            if v > 0.0 && v.is_finite() { v } else { 1.0 }
        })
        .collect();
    let mut draw = Draw(0x5eed);
    let samples: Vec<Vec<f64>> = (0..SAMPLES)
        .map(|_| scales.iter().map(|s| s * 10f64.powf(2.0 * draw.next() - 1.0)).collect())
        .collect();

    let assign: HashMap<String, &Math> = m
        .rules
        .iter()
        .filter_map(|r| match r {
            Rule::Assignment { variable, math: Some(math), .. } if !nodes.contains_key(variable) => {
                Some((variable.clone(), math))
            }
            _ => None,
        })
        .collect();
    let mut cx = Context {
        base,
        nodes,
        cache: RefCell::new(vec![HashMap::new(); samples.len()]),
        samples,
        assign,
        depends: HashMap::new(),
        locals: RefCell::new(HashMap::new()),
        sample: Cell::new(0),
        moved: Cell::new(None),
        depth: Cell::new(0),
    };
    cx.depends = cx.assign.keys().map(|id| (id.clone(), cx.reads(&Math::ident(id)).into_iter().collect())).collect();

    let names: Vec<String> = ids
        .iter()
        .map(|id| {
            m.species
                .iter()
                .find(|s| &s.id == id)
                .and_then(|s| s.name.clone())
                .or_else(|| m.parameters.iter().find(|p| &p.id == id).and_then(|p| p.name.clone()))
                .or_else(|| m.compartments.iter().find(|c| &c.id == id).and_then(|c| c.name.clone()))
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    let name = |i: usize| names[i].as_str();

    let mut found = Vec::new();
    for r in &m.reactions {
        let rid = r.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| r.id.clone());
        let side = |refs: &[sbml_io::SpeciesReference]| -> Vec<usize> {
            let mut v: Vec<usize> = refs.iter().filter_map(|s| cx.nodes.get(&s.species).copied()).collect();
            v.dedup();
            v
        };
        let (used, made) = (side(&r.reactants), side(&r.products));
        let law = r.kinetic_law.as_ref();
        let rate = law.and_then(|k| k.math.as_ref());
        let term = rate.map(infix).unwrap_or_default();
        let location = format!("reaction {}", r.id);
        for &a in &used {
            for &b in made.iter().filter(|&&b| b != a) {
                found.push(Found {
                    source: a,
                    target: b,
                    effect: None,
                    detail: format!("Reaction {rid} turns {} into {}.", name(a), name(b)),
                    term: term.clone(),
                    location: location.clone(),
                });
            }
        }
        let Some(rate) = rate else { continue };
        *cx.locals.borrow_mut() = law.map(|k| k.parameters.iter().map(|p| (p.id.clone(), p.value.unwrap_or(1.0))).collect()).unwrap_or_default();
        for i in cx.reads(rate) {
            if used.contains(&i) || made.contains(&i) {
                continue;
            }
            let effect = cx.effect(rate, i);
            let speeds = match effect {
                Effect::Up => "speeds up",
                Effect::Down => "slows down",
                Effect::Both => "speeds up or slows down",
                Effect::Unknown => "appears in the rate of",
            };
            // Onto what the reaction makes; onto what it uses up when it
            // makes nothing, where speeding it up lowers the target.
            let (targets, effect, what) = if made.is_empty() {
                (&used, effect.flip(), "uses up")
            } else {
                (&made, effect, "makes")
            };
            for &t in targets.iter().filter(|&&t| t != i) {
                found.push(Found {
                    source: i,
                    target: t,
                    effect: Some(effect),
                    detail: format!("{} {speeds} reaction {rid}, which {what} {}.", name(i), name(t)),
                    term: term.clone(),
                    location: location.clone(),
                });
            }
        }
        cx.locals.borrow_mut().clear();
    }

    for rule in &m.rules {
        let (variable, math, kind) = match rule {
            Rule::Rate { variable, math: Some(math), .. } => (variable, math, "rate rule"),
            Rule::Assignment { variable, math: Some(math), .. } => (variable, math, "assignment rule"),
            _ => continue,
        };
        let Some(&x) = cx.nodes.get(variable) else { continue };
        for i in cx.reads(math).into_iter().filter(|&i| i != x) {
            let effect = cx.effect(math, i);
            let detail = match (kind, effect) {
                ("rate rule", Effect::Up) => format!("Raising {} makes {} rise faster or fall slower.", name(i), name(x)),
                ("rate rule", Effect::Down) => format!("Raising {} makes {} fall faster or rise slower.", name(i), name(x)),
                (_, Effect::Up) => format!("Raising {} raises {}.", name(i), name(x)),
                (_, Effect::Down) => format!("Raising {} lowers {}.", name(i), name(x)),
                (_, Effect::Both) => format!("{} acts on {} in both directions, depending on the state of the model.", name(i), name(x)),
                (_, Effect::Unknown) => format!("{} appears in the {kind} for {}; its sign could not be found.", name(i), name(x)),
            };
            found.push(Found {
                source: i,
                target: x,
                effect: Some(effect),
                detail,
                term: infix(math),
                location: format!("{kind} for {variable}"),
            });
        }
    }

    // Merge connections with the same ends and sign, keeping where each is.
    let mut edges: Vec<(Found, Vec<String>)> = Vec::new();
    let mut index: HashMap<(usize, usize, &str), usize> = HashMap::new();
    for f in found {
        let key = (f.source, f.target, f.effect.map_or("flow", Effect::sign));
        match index.get(&key) {
            Some(&k) => edges[k].1.push(f.location),
            None => {
                index.insert(key, edges.len());
                let place = f.location.clone();
                edges.push((f, vec![place]));
            }
        }
    }

    // Draw only the balls that take part in a connection.
    let mut used = vec![false; ids.len()];
    for (e, _) in &edges {
        used[e.source] = true;
        used[e.target] = true;
    }
    let left_out: Vec<&str> = (0..ids.len()).filter(|&i| !used[i]).map(name).collect();
    let several = m.compartments.len() > 1;
    let nodes: Vec<Node> = (0..ids.len())
        .filter(|&i| used[i])
        .map(|i| {
            let species = m.species.iter().find(|s| s.id == ids[i]);
            let compartment = match species {
                Some(s) if several => m
                    .compartments
                    .iter()
                    .find(|c| c.id == s.compartment)
                    .and_then(|c| c.name.clone())
                    .unwrap_or_else(|| s.compartment.clone()),
                _ => String::new(),
            };
            Node {
                id: ids[i].clone(),
                name: names[i].clone(),
                symbol: ids[i].clone(),
                kind: "variable".into(),
                compartment,
                note: match species {
                    Some(s) if s.boundary_condition == Some(true) || s.constant == Some(true) => {
                        "Held fixed (a boundary or constant species).".into()
                    }
                    Some(_) => String::new(),
                    None => "A variable set by a rate rule.".into(),
                },
            }
        })
        .collect();
    let edges: Vec<Edge> = edges
        .into_iter()
        .map(|(f, places)| {
            let location = match places.len() {
                0..=3 => places.join("; "),
                n => format!("{}; and {} more", places[..3].join("; "), n - 3),
            };
            Edge {
                source: ids[f.source].clone(),
                target: ids[f.target].clone(),
                relation: f.effect.map_or("becomes", Effect::relation).into(),
                sign: f.effect.map_or("flow", Effect::sign).into(),
                detail: f.detail,
                term: f.term,
                location,
                basis: "derived from the SBML".into(),
            }
        })
        .collect();

    let rate_rules = m.rules.iter().filter(|r| matches!(r, Rule::Rate { .. })).count();
    let mut parts = Vec::new();
    if !m.reactions.is_empty() {
        parts.push(format!("{} reactions", m.reactions.len()));
    }
    if rate_rules > 0 {
        parts.push(format!("{rate_rules} rate rules"));
    }
    let coverage_note = if left_out.is_empty() {
        String::new()
    } else {
        let shown: Vec<&str> = left_out.iter().take(12).copied().collect();
        let more = if left_out.len() > 12 { format!(" and {} more", left_out.len() - 12) } else { String::new() };
        format!(
            "{} species or variables act on nothing and are acted on by nothing, so are not drawn: {}{more}.",
            left_out.len(),
            shown.join(", ")
        )
    };

    Network {
        model: NetworkModel {
            name: m.name.clone().or_else(|| m.id.clone()).unwrap_or_default(),
            formalism: parts.join(", "),
            ..Default::default()
        },
        coverage: "derived".into(),
        coverage_note,
        flags: vec![
            "Worked out by this page from the SBML, not checked against the paper.".into(),
            "Names are the model's own, so the same molecule may have different names in different models.".into(),
            format!(
                "Each sign comes from evaluating the formula at {SAMPLES} sample points around the model's starting values. \
                 'Either way' means it changed direction between them; 'affects' means no change was seen."
            ),
            "The effect of a species on itself, such as decay or growth, is not drawn.".into(),
            "Constant parameters are not drawn; parameters set by assignment rules are followed through to what they read.".into(),
        ],
        nodes,
        edges,
        derived: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(antimony: &str) -> Network {
        let xml = mc_core::from_antimony::antimony_sbml(antimony).expect("antimony");
        let doc = sbml_io::read(&xml).expect("sbml").document;
        derive(doc.model.as_ref().unwrap())
    }

    fn find<'a>(n: &'a Network, from: &str, to: &str) -> Vec<&'a Edge> {
        n.edges.iter().filter(|e| e.source == from && e.target == to).collect()
    }

    #[test]
    fn reactions_give_flows_and_signed_effects() {
        let n = network(
            "model m
               species I
               J1: R -> A; k1*R*P/(1 + I)
               J2: P -> ; k2*P*A
               R = 10; A = 0; P = 1; I = 2; k1 = 1; k2 = 1
             end",
        );
        assert_eq!(find(&n, "R", "A")[0].sign, "flow");
        assert_eq!(find(&n, "P", "A")[0].sign, "+", "P speeds up R -> A");
        assert_eq!(find(&n, "I", "A")[0].sign, "-", "I slows R -> A");
        // Killing: A speeds up the removal of P.
        assert_eq!(find(&n, "A", "P")[0].sign, "-");
        assert!(find(&n, "P", "P").is_empty(), "no self effect");
        assert!(n.derived);
    }

    #[test]
    fn rate_rules_and_hidden_assignments() {
        let n = network(
            "model m
               x' = a*y - x + h
               y' = -x*y
               h := 3*z
               z = 1; x = 1; y = 1; a = 2
               z' = 0
             end",
        );
        assert_eq!(find(&n, "y", "x")[0].sign, "+");
        assert_eq!(find(&n, "x", "y")[0].sign, "-");
        // h is a parameter set by an assignment rule: seen through to z.
        assert_eq!(find(&n, "z", "x")[0].sign, "+");
        assert!(n.nodes.iter().all(|node| node.id != "h" && node.id != "a"));
    }

    #[test]
    fn a_sign_that_changes_is_either_way() {
        let n = network(
            "model m
               x' = y*(2 - y)
               y' = 0
               x = 0; y = 1
             end",
        );
        assert_eq!(find(&n, "y", "x")[0].sign, "mixed");
    }
}


/// Works out and lays out the network of every SBML file under a folder, to
/// catch a panic (which would stop the page) before it ships:
/// `BIOMODELS_DIR=path/to/sbml cargo test --release networks_corpus -- --ignored --nocapture`.
#[cfg(test)]
mod corpus {
    fn find(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()) {
            let p = e.path();
            if p.is_dir() {
                find(&p, out);
            } else if p.extension().is_some_and(|x| x == "xml") {
                out.push(p);
            }
        }
    }

    #[test]
    #[ignore]
    fn networks_corpus() {
        let dir = std::env::var("BIOMODELS_DIR").expect("set BIOMODELS_DIR to a folder of SBML files");
        let mut paths = Vec::new();
        find(std::path::Path::new(&dir), &mut paths);
        paths.sort();
        let (mut drawn, mut empty, mut slowest, mut panics) = (0, 0, (0u128, String::new()), Vec::new());
        for path in &paths {
            let Ok(xml) = std::fs::read_to_string(path) else { continue };
            let Ok(read) = sbml_io::read(&xml) else { continue };
            let Some(model) = read.document.model else { continue };
            let start = std::time::Instant::now();
            match std::panic::catch_unwind(|| {
                let net = super::derive(&model);
                if net.nodes.len() <= 150 {
                    let layout = crate::network::layout(&net);
                    let _ = crate::network::edge_paths(&net.links(), &layout.positions);
                }
                net
            }) {
                Ok(net) if net.edges.is_empty() => empty += 1,
                Ok(_) => drawn += 1,
                Err(_) => panics.push(path.display().to_string()),
            }
            let ms = start.elapsed().as_millis();
            if ms > 100 {
                println!("  {ms} ms {}", path.file_name().unwrap().to_string_lossy());
            }
            if ms > slowest.0 {
                slowest = (ms, path.display().to_string());
            }
        }
        println!("{} files: {drawn} networks, {empty} with no connections, {} panics; slowest {} ms ({})",
            paths.len(), panics.len(), slowest.0, slowest.1);
        assert!(panics.is_empty(), "panics: {panics:#?}");
    }
}

