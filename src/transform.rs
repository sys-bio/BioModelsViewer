//! Rewrites of a model for reading, offered as options on the Antimony and
//! SBML views:
//!
//! - [`globalize_locals`]: a reaction's local parameter `k1` becomes a global
//!   parameter `J1_k1` (named as the Antimony writer and Tellurium name it);
//! - [`inline_functions`]: each call to a function definition is replaced by
//!   the function's body, so rate laws are written out in full.

use std::collections::{HashMap, HashSet};

use sbml_io::{Math, Model, Rule};

/// Which rewrites to apply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    pub globalize_locals: bool,
    pub inline_functions: bool,
}

impl Options {
    pub fn any(self) -> bool {
        self.globalize_locals || self.inline_functions
    }
}

/// The model with the chosen rewrites applied.
pub fn apply(model: &Model, options: Options) -> Model {
    let mut m = model.clone();
    if options.inline_functions {
        inline_functions(&mut m);
    }
    if options.globalize_locals {
        globalize_locals(&mut m);
    }
    m
}

/// Moves every reaction's local parameters to the model's parameters, named
/// `reaction_local` (with `_` added until the name is unused), and renames
/// them in the rate law.
pub fn globalize_locals(m: &mut Model) {
    let mut used = all_ids(m);
    let mut globals = Vec::new();
    for r in &mut m.reactions {
        let Some(law) = &mut r.kinetic_law else { continue };
        let mut renamed: HashMap<String, Math> = HashMap::new();
        for p in std::mem::take(&mut law.parameters) {
            let mut id = format!("{}_{}", r.id, p.id);
            while used.contains(&id) {
                id.push('_');
            }
            used.insert(id.clone());
            renamed.insert(p.id.clone(), Math::Ident(id.clone()));
            globals.push(sbml_io::Parameter {
                id,
                name: p.name,
                value: p.value,
                units: p.units,
                constant: Some(true),
                meta: p.meta,
            });
        }
        if let Some(math) = &mut law.math {
            *math = substitute(math, &renamed);
        }
    }
    m.parameters.extend(globals);
}

/// Replaces every call to a function definition by the function's body, with
/// the call's arguments in place of the function's, and removes the
/// definitions so replaced. A definition that cannot be inlined (no lambda, or
/// a call with the wrong number of arguments) is kept, with its calls.
pub fn inline_functions(m: &mut Model) {
    let defs: HashMap<String, (Vec<String>, Math)> = m
        .function_definitions
        .iter()
        .filter_map(|f| match f.math.as_ref().map(unwrap_semantics) {
            Some(Math::Lambda { args, body }) => {
                Some((f.id.clone(), (args.clone(), (**body).clone())))
            }
            _ => None,
        })
        .collect();
    if defs.is_empty() {
        return;
    }
    let mut kept: HashSet<String> = HashSet::new();
    let mut inline = |math: &mut Option<Math>| {
        if let Some(x) = math {
            *x = expand(x, &defs, 0, &mut kept);
        }
    };
    for r in &mut m.reactions {
        if let Some(law) = &mut r.kinetic_law {
            inline(&mut law.math);
        }
        for sr in r.reactants.iter_mut().chain(r.products.iter_mut()) {
            inline(&mut sr.stoichiometry_math);
        }
    }
    for rule in &mut m.rules {
        match rule {
            Rule::Assignment { math, .. } | Rule::Rate { math, .. } | Rule::Algebraic { math, .. } => {
                inline(math)
            }
        }
    }
    for a in &mut m.initial_assignments {
        inline(&mut a.math);
    }
    for c in &mut m.constraints {
        inline(&mut c.math);
    }
    for e in &mut m.events {
        if let Some(t) = &mut e.trigger {
            inline(&mut t.math);
        }
        if let Some(d) = &mut e.delay {
            inline(&mut d.math);
        }
        if let Some(p) = &mut e.priority {
            inline(&mut p.math);
        }
        for a in &mut e.assignments {
            inline(&mut a.math);
        }
    }
    // A kept definition may call others, which are then kept too.
    let mut i = 0;
    let mut order: Vec<String> = kept.iter().cloned().collect();
    while i < order.len() {
        if let Some(f) = m.function_definitions.iter().find(|f| f.id == order[i])
            && let Some(math) = &f.math
        {
            math.visit_idents(&mut |id| {
                if m.function_definitions.iter().any(|g| g.id == id) && kept.insert(id.to_string()) {
                    order.push(id.to_string());
                }
            });
        }
        i += 1;
    }
    m.function_definitions
        .retain(|f| !defs.contains_key(&f.id) || kept.contains(&f.id));
}

/// Inlining nested this deep means a function calls itself (which SBML
/// forbids); the call is then left as it is.
const MAX_DEPTH: usize = 32;

/// `math` with calls to `defs` replaced by their bodies; the names of
/// functions whose calls had to be left go in `kept`.
fn expand(
    math: &Math,
    defs: &HashMap<String, (Vec<String>, Math)>,
    depth: usize,
    kept: &mut HashSet<String>,
) -> Math {
    if let Math::Call(name, args) = math {
        let args: Vec<Math> = args.iter().map(|a| expand(a, defs, depth, kept)).collect();
        match defs.get(name) {
            Some((params, body)) if params.len() == args.len() && depth < MAX_DEPTH => {
                let map: HashMap<String, Math> = params.iter().cloned().zip(args).collect();
                return expand(&substitute(body, &map), defs, depth + 1, kept);
            }
            _ => {
                kept.insert(name.clone());
                return Math::Call(name.clone(), args);
            }
        }
    }
    map_children(math, &mut |child| expand(child, defs, depth, kept))
}

/// `math` with each identifier in `map` replaced by its expression.
pub(crate) fn substitute(math: &Math, map: &HashMap<String, Math>) -> Math {
    match math {
        Math::Ident(id) => map.get(id).cloned().unwrap_or_else(|| math.clone()),
        _ => map_children(math, &mut |child| substitute(child, map)),
    }
}

/// `math` with `f` applied to each of its immediate subexpressions.
pub(crate) fn map_children(math: &Math, f: &mut impl FnMut(&Math) -> Math) -> Math {
    let mut each = |v: &[Math]| v.iter().map(&mut *f).collect::<Vec<_>>();
    match math {
        Math::Number { .. }
        | Math::Ident(_)
        | Math::Symbol(_)
        | Math::Constant(_)
        | Math::Raw(_)
        | Math::Lambda { .. } => math.clone(),
        Math::Apply(op, args) => Math::Apply(*op, each(args)),
        Math::Call(name, args) => Math::Call(name.clone(), each(args)),
        Math::CallSymbol(s, args) => Math::CallSymbol(s.clone(), each(args)),
        Math::Root { degree, arg } => Math::Root {
            degree: degree.as_ref().map(|d| Box::new(f(d))),
            arg: Box::new(f(arg)),
        },
        Math::Log { base, arg } => Math::Log {
            base: base.as_ref().map(|b| Box::new(f(b))),
            arg: Box::new(f(arg)),
        },
        Math::Piecewise { pieces, otherwise } => Math::Piecewise {
            pieces: pieces.iter().map(|(v, c)| (f(v), f(c))).collect(),
            otherwise: otherwise.as_ref().map(|o| Box::new(f(o))),
        },
        Math::Semantics { math: inner, annotations } => Math::Semantics {
            math: Box::new(f(inner)),
            annotations: annotations.clone(),
        },
    }
}

fn unwrap_semantics(m: &Math) -> &Math {
    match m {
        Math::Semantics { math, .. } => unwrap_semantics(math),
        _ => m,
    }
}

/// Every id in the model, so a new parameter's name does not clash.
fn all_ids(m: &Model) -> HashSet<String> {
    let mut ids = HashSet::new();
    ids.extend(m.function_definitions.iter().map(|f| f.id.clone()));
    ids.extend(m.unit_definitions.iter().map(|u| u.id.clone()));
    ids.extend(m.compartments.iter().map(|c| c.id.clone()));
    ids.extend(m.species.iter().map(|s| s.id.clone()));
    ids.extend(m.parameters.iter().map(|p| p.id.clone()));
    ids.extend(m.events.iter().filter_map(|e| e.id.clone()));
    for r in &m.reactions {
        ids.insert(r.id.clone());
        ids.extend(r.reactants.iter().chain(&r.products).filter_map(|s| s.id.clone()));
        ids.extend(r.kinetic_law.iter().flat_map(|k| &k.parameters).map(|p| p.id.clone()));
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::fmt::infix;

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<sbml xmlns="http://www.sbml.org/sbml/level2/version4" level="2" version="4">
  <model id="m">
    <listOfFunctionDefinitions>
      <functionDefinition id="MM">
        <math xmlns="http://www.w3.org/1998/Math/MathML">
          <lambda><bvar><ci>V</ci></bvar><bvar><ci>S</ci></bvar><bvar><ci>Km</ci></bvar>
            <apply><divide/><apply><times/><ci>V</ci><ci>S</ci></apply>
              <apply><plus/><ci>Km</ci><ci>S</ci></apply></apply>
          </lambda>
        </math>
      </functionDefinition>
    </listOfFunctionDefinitions>
    <listOfCompartments><compartment id="cell" size="1"/></listOfCompartments>
    <listOfSpecies>
      <species id="A" compartment="cell" initialConcentration="1"/>
      <species id="B" compartment="cell" initialConcentration="0"/>
    </listOfSpecies>
    <listOfParameters><parameter id="J1_Vm" value="3"/></listOfParameters>
    <listOfReactions>
      <reaction id="J1" reversible="false">
        <listOfReactants><speciesReference species="A"/></listOfReactants>
        <listOfProducts><speciesReference species="B"/></listOfProducts>
        <kineticLaw>
          <math xmlns="http://www.w3.org/1998/Math/MathML">
            <apply><times/><ci>cell</ci>
              <apply><ci>MM</ci><ci>Vm</ci><ci>A</ci><apply><plus/><ci>Km</ci><cn>1</cn></apply></apply>
            </apply>
          </math>
          <listOfParameters>
            <parameter id="Vm" value="2"/>
            <parameter id="Km" value="0.5"/>
          </listOfParameters>
        </kineticLaw>
      </reaction>
    </listOfReactions>
  </model>
</sbml>"#;

    fn model() -> Model {
        sbml_io::read(XML).unwrap().document.model.unwrap()
    }

    fn rate(m: &Model) -> String {
        infix(m.reactions[0].kinetic_law.as_ref().unwrap().math.as_ref().unwrap())
    }

    #[test]
    fn inlines_calls_and_drops_the_definitions() {
        let mut m = model();
        inline_functions(&mut m);
        assert!(m.function_definitions.is_empty());
        assert_eq!(rate(&m), "cell*Vm*A/(Km + 1 + A)");
    }

    #[test]
    fn moves_locals_to_globals_without_clashes() {
        let mut m = model();
        globalize_locals(&mut m);
        let law = m.reactions[0].kinetic_law.as_ref().unwrap();
        assert!(law.parameters.is_empty());
        let ids: Vec<&str> = m.parameters.iter().map(|p| p.id.as_str()).collect();
        // J1_Vm is taken by a global already.
        assert_eq!(ids, ["J1_Vm", "J1_Vm_", "J1_Km"]);
        assert_eq!(m.parameters[1].value, Some(2.0));
        assert_eq!(rate(&m), "cell*MM(J1_Vm_, A, J1_Km + 1)");
    }

    #[test]
    fn both_rewrites_still_make_valid_sbml() {
        let mut doc = sbml_io::read(XML).unwrap().document;
        let options = Options { globalize_locals: true, inline_functions: true };
        doc.model = Some(apply(doc.model.as_ref().unwrap(), options));
        let xml = sbml_io::write(&doc);
        assert!(sbml_io::validate(&doc).is_empty(), "{:?}", sbml_io::validate(&doc));
        let again = sbml_io::read(&xml).unwrap().document.model.unwrap();
        assert_eq!(rate(&again), "cell*J1_Vm_*A/(J1_Km + 1 + A)");
    }
}
