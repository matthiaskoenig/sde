//! Lower stochastic terms in their original SBML scopes.
use roxmltree::Node;
use sbmlsim_ir::{Model, SelectionDef, SelectionKind, Symbol};
use sbmlsim_sbml::{Document, Rule, SBML_NS_L3V2, math::Node as Math};
use sde_core::{Error, Interpretation};
use sde_sbml::{CoefficientModel, SDE_NAMESPACE};
use std::collections::BTreeMap;

pub(crate) fn invalid(message: impl std::fmt::Display) -> Error {
    Error::Model(message.to_string())
}

// sbmlsim-sbml exposes a document reader, but no standalone MathML reader.
// Keep inherited namespace bindings when placing the fragment in a temporary rule.
fn parse_math(node: Node<'_, '_>, visible: &dyn Fn(&str) -> bool) -> Result<Math, Error> {
    for element in node.descendants().filter(Node::is_element) {
        if element.tag_name().name() == "csymbol"
            && !matches!(
                element.attribute("definitionURL"),
                Some(
                    "http://www.sbml.org/sbml/symbols/time"
                        | "http://www.sbml.org/sbml/symbols/avogadro"
                )
            )
        {
            return Err(invalid(
                "unsupported csymbol in stochastic model (delay, rateOf or random draw)",
            ));
        }
    }
    let mut core = "core".to_string();
    while node.lookup_namespace_uri(Some(&core)).is_some() {
        core.push('_');
    }
    let mut fragment = format!(
        r#"<sbml xmlns="{SBML_NS_L3V2}" level="3" version="2"><model><listOfRules><{core}:rateRule xmlns:{core}="{SBML_NS_L3V2}" variable="x""#
    );
    for ns in node.namespaces() {
        let suffix = ns.name().map_or_else(String::new, |p| format!(":{p}"));
        let uri = ns
            .uri()
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        fragment.push_str(&format!(r#" xmlns{suffix}="{uri}""#));
    }
    fragment.push('>');
    fragment.push_str(&node.document().input_text()[node.range()]);
    fragment.push_str(&format!("</{core}:rateRule></listOfRules></model></sbml>"));
    let doc = sbmlsim_sbml::read(&fragment).map_err(invalid)?;
    let math = doc
        .model
        .rules
        .first()
        .and_then(Rule::math)
        .ok_or_else(|| invalid("missing coefficient MathML"))?;
    if let Some(id) = math.symbols().into_iter().find(|id| !visible(id)) {
        return Err(invalid(format!("symbol {id} is not in scope")));
    }
    Ok(math.clone())
}

fn document(xml: &str) -> Result<Document, Error> {
    // The extension is required in some direct-form documents. Its semantics have
    // already been checked by CoefficientModel, so consume that flag before reading core.
    let parsed = roxmltree::Document::parse(xml).map_err(invalid)?;
    let mut core = xml.to_owned();
    if let Some(required) = parsed
        .root_element()
        .attribute_node((SDE_NAMESPACE, "required"))
    {
        core.replace_range(required.range(), "");
    }
    sbmlsim_sbml::read(&core).map_err(invalid)
}

type Layout = CoefficientModel<Math>;

fn build(doc: &mut Document, layout: &Layout, noise: bool) -> Result<Model, Error> {
    let rules = &mut doc.model.rules;
    let reactions = &mut doc.model.reactions;
    if reactions.len() + rules.len() != layout.contributions().len() {
        return Err(invalid("coefficient owner count differs between readers"));
    }
    for (i, term) in layout.contributions().iter().enumerate() {
        let math = if noise {
            term.diffusion
                .as_ref()
                .map_or_else(|| Math::number(0.), |(_, expr)| expr.clone())
        } else {
            term.drift.clone()
        };
        if let Some(reaction) = reactions.get_mut(i) {
            reaction
                .kinetic_law
                .as_mut()
                .ok_or_else(|| invalid("missing kinetic law"))?
                .math = Some(math);
        } else if let Rule::Rate { math: slot, .. } = &mut rules[i - reactions.len()] {
            *slot = Some(math);
        } else {
            return Err(invalid("expected a rate rule"));
        }
    }
    sbmlsim_ir::build(doc).map_err(invalid)
}

pub(crate) enum Mode {
    Stochastic,
    Core,
}

pub(crate) struct Lowered {
    pub id: String,
    pub drift: Model,
    pub noise_ids: Vec<String>,
    pub integral: Interpretation,
    pub rows: Vec<BTreeMap<usize, f64>>,
}

pub(crate) fn lower(xml: &str, mode: Mode) -> Result<Lowered, Error> {
    let layout = Layout::from_mathml(xml, parse_math, || Math::number(0.))?;
    let mut doc = document(xml)?;
    let (mut drift, integral, noise_ids) = match mode {
        Mode::Stochastic => (
            build(&mut doc, &layout, false)?,
            layout.integral(),
            layout.noise_ids.clone(),
        ),
        Mode::Core => {
            if doc.model.rules.iter().any(|r| r.math().is_none())
                || doc.model.reactions.iter().any(|r| {
                    r.kinetic_law
                        .as_ref()
                        .and_then(|k| k.math.as_ref())
                        .is_none()
                })
            {
                return Err(invalid(
                    "ODE mode requires explicit core MathML for every rate rule and kinetic law",
                ));
            }
            (
                sbmlsim_ir::build(&doc).map_err(invalid)?,
                Interpretation::Ito,
                Vec::new(),
            )
        }
    };
    if drift.states.is_empty() {
        return Err(invalid("compiled model has no dynamic states"));
    }
    drift.selections.clear();
    let mut rows = vec![BTreeMap::new(); drift.states.len()];
    if !noise_ids.is_empty() {
        // A second lowering lets the compiler resolve all local parameters and
        // concentration reads. Expression symbols must index the same y and p.
        let noise = build(&mut doc, &layout, true)?;
        // Computed defaults may be NaN. Only symbol identity and units matter.
        fn slots(e: &sbmlsim_ir::Entity) -> (&str, &sbmlsim_ir::EntityKind) {
            (&e.id, &e.kind)
        }
        if noise
            .states
            .iter()
            .map(slots)
            .ne(drift.states.iter().map(slots))
            || noise
                .parameters
                .iter()
                .map(slots)
                .ne(drift.parameters.iter().map(slots))
        {
            return Err(invalid(
                "incompatible coefficient state or parameter layouts",
            ));
        }
        for term in layout.contributions() {
            let Some((channel, _)) = term.diffusion else {
                continue;
            };
            let id = &noise_ids[channel];
            let expr = if let Some(reaction) = id.strip_prefix("reaction:") {
                noise.selection(reaction).map(|s| &s.expr)
            } else {
                id.strip_prefix("rule:")
                    .and_then(|variable| noise.rate(variable))
            }
            .ok_or_else(|| invalid(format!("no compiled expression for {id}")))?;
            drift.selections.push(SelectionDef {
                id: id.clone(),
                kind: SelectionKind::ReactionRate,
                expr: expr.clone(),
                unit: None,
            });

            for &(row, factor) in &term.rows {
                let Some(Symbol::State(index)) = drift.symbol(&layout.state_ids[row]) else {
                    return Err(invalid(format!(
                        "no compiled state for {}",
                        layout.state_ids[row]
                    )));
                };
                *rows[index as usize].entry(channel).or_insert(0.) += factor;
            }
        }
    }
    Ok(Lowered {
        id: layout.id,
        drift,
        integral,
        noise_ids,
        rows,
    })
}

#[cfg(all(test, feature = "node-tests"))]
#[test]
fn wasm_coefficients_run_in_node() {
    // The test uses a model whose scalar arithmetic needs no mathlib imports.
    let xml = include_str!("../../../examples/ou.xml")
        .replacen("<ci>mu</ci>", "<cn>12</cn>", 1)
        .replace(
            "<ci>sigma</ci>",
            "<apply><times/><ci>sigma</ci><ci>x</ci></apply>",
        );
    let lowered = lower(&xml, Mode::Stochastic).unwrap();
    let (wasm, model) = sbmlsim_codegen::emit(&lowered.drift).unwrap();
    assert_eq!(model.states[0].id, "x");
    assert_eq!(model.selections[0].id, "rule:x");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.wasm");
    std::fs::write(&path, wasm).unwrap();
    let status = std::process::Command::new("node")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wasm.mjs"))
        .arg(path)
        .status()
        .expect("node-tests requires Node.js");
    assert!(status.success());
}
