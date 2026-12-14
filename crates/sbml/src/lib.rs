//! Experimental, deliberately restricted SBML SDE annotation reader.
//!
//! Reactions share one Wiener channel across all participating species. Species are stored
//! as amounts; identifiers in MathML use SBML amount or concentration semantics. Unsupported
//! dynamic constructs are rejected rather than ignored. This is not a full SBML validator.

mod math;
mod structure;

use std::collections::{HashMap, HashSet};

use math::{Binding, Expr};
use roxmltree::Node;
use sde_core::{Error, Interpretation, SdeSystem};

/// The experimental annotation namespace, independent of any future SBML package namespace.
pub const SDE_NAMESPACE: &str = "urn:sbmlsim:sde:0";
const CORE: &str = "http://www.sbml.org/sbml/level3/version2/core";
const CORE_V1: &str = "http://www.sbml.org/sbml/level3/version1/core";
pub(crate) const MATH: &str = "http://www.w3.org/1998/Math/MathML";

/// A coefficient contribution from one reaction or rate rule.
#[derive(Debug)]
pub struct Contribution<E> {
    /// State indices with signed stoichiometry or the rate-rule unit conversion.
    pub rows: Vec<(usize, f64)>,
    /// Deterministic coefficient in the stochastic equation.
    pub drift: E,
    /// Wiener channel and coefficient, when present.
    pub diffusion: Option<(usize, E)>,
}

/// A supported SBML model lowered to deterministic drift and diffusion expressions.
#[derive(Debug)]
pub struct CoefficientModel<E> {
    /// SBML model ID, or `sbml` when absent.
    pub id: String,
    /// State identifiers. Species are amounts even when their MathML value is concentration.
    pub state_ids: Vec<String>,
    /// Stable channel identifiers, prefixed with `reaction:` or `rule:`.
    pub noise_ids: Vec<String>,
    /// Initial amounts and rate-rule parameter values in state order.
    pub initial: Vec<f64>,
    dimensions: (usize, usize),
    interpretation: Interpretation,
    contributions: Vec<Contribution<E>>,
}

/// An expression evaluated by the standalone MathML reader.
#[derive(Debug)]
pub struct Expression(Expr);

/// A stochastic model using the standalone MathML evaluator.
pub type SbmlSystem = CoefficientModel<Expression>;

impl<E> CoefficientModel<E> {
    /// Integral convention common to all channels.
    pub fn integral(&self) -> Interpretation {
        self.interpretation
    }

    /// Contributions in document order within reactions, then within rate rules.
    pub fn contributions(&self) -> &[Contribution<E>] {
        &self.contributions
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::Model(message.into())
}

fn is_core(node: Node<'_, '_>, name: &str) -> bool {
    node.has_tag_name((CORE, name)) || node.has_tag_name((CORE_V1, name))
}

fn children<'a, 'i>(node: Node<'a, 'i>, name: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |n| is_core(*n, name))
}

fn items<'a, 'i>(node: Node<'a, 'i>, list: &str, item: &str) -> Vec<Node<'a, 'i>> {
    children(node, list)
        .flat_map(move |list| children(list, item))
        .collect()
}

fn required<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, Error> {
    node.attribute(name)
        .ok_or_else(|| invalid(format!("{} requires {name}", node.tag_name().name())))
}

fn number(node: Node<'_, '_>, name: &str, default: Option<f64>) -> Result<f64, Error> {
    let value = match node.attribute(name) {
        Some(value) => value
            .parse::<f64>()
            .map_err(|_| invalid(format!("invalid {name}: {value}")))?,
        None => {
            default.ok_or_else(|| invalid(format!("{} requires {name}", node.tag_name().name())))?
        }
    };
    if !value.is_finite() {
        return Err(invalid(format!("{name} must be finite")));
    }
    Ok(value)
}

fn flag(node: Node<'_, '_>, name: &str) -> Result<bool, Error> {
    match required(node, name)? {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        value => Err(invalid(format!("invalid boolean {name}: {value}"))),
    }
}

fn valid_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn register(ids: &mut HashSet<String>, node: Node<'_, '_>) -> Result<String, Error> {
    let id = required(node, "id")?;
    if !valid_id(id) || !ids.insert(id.to_owned()) {
        return Err(invalid(format!(
            "invalid or duplicate SBML identifier: {id}"
        )));
    }
    Ok(id.to_owned())
}

struct Terms<E> {
    drift: E,
    diffusion: Option<E>,
}

fn terms<E>(
    owner: Node<'_, '_>,
    parse: impl Fn(Node<'_, '_>) -> Result<E, Error>,
    zero: &impl Fn() -> E,
    integral: &mut Option<Interpretation>,
) -> Result<Terms<E>, Error> {
    let wrappers: Vec<_> = children(owner, "annotation")
        .flat_map(|a| {
            a.children()
                .filter(|n| n.has_tag_name((SDE_NAMESPACE, "stochastic")))
        })
        .collect();
    let direct = owner
        .children()
        .any(|n| n.is_element() && n.tag_name().namespace() == Some(SDE_NAMESPACE));
    if wrappers.len() > 1 || (direct && !wrappers.is_empty()) {
        return Err(invalid("duplicate SDE definitions on one owner"));
    }
    let container = wrappers.first().copied().or(direct.then_some(owner));
    let fallback = owner
        .children()
        .find(|n| n.has_tag_name((MATH, "math")))
        .map(&parse)
        .transpose()?;
    let integral_attrs: Vec<_> = owner
        .attributes()
        .filter(|a| a.name() == "integral")
        .collect();
    if integral_attrs.len() > 1 || (!direct && !integral_attrs.is_empty()) {
        return Err(invalid("duplicate or misplaced SDE integral"));
    }
    let Some(container) = container else {
        let drift = fallback
            .ok_or_else(|| invalid("unannotated kinetic law or rate rule requires MathML"))?;
        return Ok(Terms {
            drift,
            diffusion: None,
        });
    };
    let value = container
        .attribute("integral")
        .or_else(|| owner.attribute((SDE_NAMESPACE, "integral")))
        .ok_or_else(|| invalid("SDE definition requires integral='ito' or 'stratonovich'"))?;
    let interpretation = match value {
        "ito" => Interpretation::Ito,
        "stratonovich" => Interpretation::Stratonovich,
        _ => return Err(invalid(format!("unsupported SDE integral: {value}"))),
    };
    if integral.is_some_and(|previous| previous != interpretation) {
        return Err(invalid(
            "mixed SDE integral interpretations are not supported",
        ));
    }
    *integral = Some(interpretation);
    let mut drift = None;
    let mut diffusion = None;
    for child in container
        .children()
        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(SDE_NAMESPACE))
    {
        let slot = match child.tag_name().name() {
            "driftTerm" => &mut drift,
            "diffusionTerm" => &mut diffusion,
            other => return Err(invalid(format!("unsupported SDE element: {other}"))),
        };
        if slot.is_some() {
            return Err(invalid("duplicate SDE coefficient"));
        }
        let maths: Vec<_> = child.children().filter(Node::is_element).collect();
        if maths.len() != 1 || !maths[0].has_tag_name((MATH, "math")) {
            return Err(invalid("SDE coefficient requires exactly one MathML child"));
        }
        *slot = Some(parse(maths[0])?);
    }
    if drift.is_none() && diffusion.is_none() {
        return Err(invalid("empty SDE definition"));
    }
    Ok(Terms {
        drift: drift.unwrap_or_else(zero),
        diffusion,
    })
}

impl SbmlSystem {
    /// Read Level 3 core SBML and the experimental SDE annotations or direct extension terms.
    pub fn from_xml(xml: &str) -> Result<Self, Error> {
        Self::read(
            xml,
            |node, scope| math::parse(node, scope).map(Expression),
            || Expression(Expr::Constant(0.0)),
        )
    }
}

type Scope<'a> = dyn Fn(&str) -> Option<Binding> + 'a;

impl<E> CoefficientModel<E> {
    /// Validate model structure, scopes and channel layout with a backend's MathML parser.
    /// The parser receives a MathML root and a predicate for symbols visible in that scope.
    /// It also visits an explicit ODE fallback, which is never added to annotated drift.
    pub fn from_mathml(
        xml: &str,
        parse: impl Fn(Node<'_, '_>, &dyn Fn(&str) -> bool) -> Result<E, Error>,
        zero: impl Fn() -> E,
    ) -> Result<Self, Error> {
        Self::read(
            xml,
            |node, scope| parse(node, &|id| scope(id).is_some()),
            zero,
        )
    }

    fn read(
        xml: &str,
        parse: impl Fn(Node<'_, '_>, &Scope<'_>) -> Result<E, Error>,
        zero: impl Fn() -> E,
    ) -> Result<Self, Error> {
        if xml.len() > 1_048_576 {
            return Err(invalid("SBML input exceeds 1 MiB"));
        }
        let document = roxmltree::Document::parse(xml)
            .map_err(|e| invalid(format!("invalid SBML XML: {e}")))?;
        let root = document.root_element();
        if !is_core(root, "sbml") || root.attribute("level") != Some("3") {
            return Err(invalid("standalone reader requires SBML Level 3 core"));
        }
        structure::check_supported(root)?;
        let models: Vec<_> = children(root, "model").collect();
        if models.len() != 1 {
            return Err(invalid("SBML requires exactly one model"));
        }
        let model = models[0];
        if model.attribute("id").is_some_and(|id| !valid_id(id)) {
            return Err(invalid("invalid SBML model identifier"));
        }
        let mut ids = HashSet::new();
        let mut bindings = HashMap::new();
        let mut compartments = HashMap::new();
        for node in items(model, "listOfCompartments", "compartment") {
            let id = register(&mut ids, node)?;
            if !flag(node, "constant")? {
                return Err(invalid("nonconstant compartments are not supported"));
            }
            if number(node, "spatialDimensions", Some(3.0))? != 3.0 {
                return Err(invalid("only three-dimensional compartments are supported"));
            }
            let volume = number(node, "size", None)?;
            if volume <= 0.0 {
                return Err(invalid("compartment size must be positive"));
            }
            compartments.insert(id.clone(), volume);
            bindings.insert(id, Binding::Constant(volume));
        }
        let mut parameters = HashMap::new();
        for node in items(model, "listOfParameters", "parameter") {
            let id = register(&mut ids, node)?;
            let value = number(node, "value", None)?;
            parameters.insert(id.clone(), (value, flag(node, "constant")?));
            bindings.insert(id, Binding::Constant(value));
        }
        let mut state_ids = Vec::new();
        let mut initial = Vec::new();
        let mut species = HashMap::new();
        for node in items(model, "listOfSpecies", "species") {
            let id = register(&mut ids, node)?;
            let compartment = required(node, "compartment")?;
            let volume = *compartments
                .get(compartment)
                .ok_or_else(|| invalid(format!("unknown compartment {compartment}")))?;
            let scale = if flag(node, "hasOnlySubstanceUnits")? {
                1.0
            } else {
                1.0 / volume
            };
            if !scale.is_finite() {
                return Err(invalid("compartment size is too small"));
            }
            let index = state_ids.len();
            let amount = match (
                node.attribute("initialAmount"),
                node.attribute("initialConcentration"),
            ) {
                (Some(_), Some(_)) => {
                    return Err(invalid(
                        "species cannot have both initialAmount and initialConcentration",
                    ));
                }
                (Some(_), None) => number(node, "initialAmount", None)?,
                (None, Some(_)) => number(node, "initialConcentration", None)? * volume,
                (None, None) => {
                    return Err(invalid(format!("species {id} requires an initial value")));
                }
            };
            if !amount.is_finite() {
                return Err(invalid("initial species amount must be finite"));
            }
            species.insert(
                id.clone(),
                (
                    index,
                    flag(node, "boundaryCondition")?,
                    flag(node, "constant")?,
                    scale,
                ),
            );
            bindings.insert(id.clone(), Binding::State { index, scale });
            state_ids.push(id);
            initial.push(amount);
        }
        let rules = items(model, "listOfRules", "rateRule");
        let mut rule_targets = HashSet::new();
        for rule in &rules {
            let variable = required(*rule, "variable")?;
            if !rule_targets.insert(variable.to_owned()) {
                return Err(invalid(format!("duplicate rate rule for {variable}")));
            }
            if let Some((_, _, constant, _)) = species.get(variable) {
                if *constant {
                    return Err(invalid(format!(
                        "rate rule targets constant species {variable}"
                    )));
                }
            } else if let Some((value, constant)) = parameters.get(variable) {
                if *constant {
                    return Err(invalid(format!(
                        "rate rule targets constant parameter {variable}"
                    )));
                }
                let index = state_ids.len();
                state_ids.push(variable.to_owned());
                initial.push(*value);
                bindings.insert(variable.to_owned(), Binding::State { index, scale: 1.0 });
            } else {
                return Err(invalid(format!("unsupported rate rule target: {variable}")));
            }
        }
        for (id, (_, constant)) in &parameters {
            if !constant && !rule_targets.contains(id) {
                return Err(invalid(format!(
                    "nonconstant parameter {id} needs a rate rule"
                )));
            }
        }
        if state_ids.is_empty() || state_ids.len() > 512 {
            return Err(invalid("SBML must contain between 1 and 512 states"));
        }
        let mut contributions = Vec::new();
        let mut noise_ids = Vec::new();
        let mut integral = None;
        for reaction in items(model, "listOfReactions", "reaction") {
            let id = register(&mut ids, reaction)?;
            flag(reaction, "reversible")?;
            if reaction
                .attribute("compartment")
                .is_some_and(|id| !compartments.contains_key(id))
            {
                return Err(invalid("unknown reaction compartment"));
            }
            if (root.tag_name().namespace() == Some(CORE_V1) || reaction.has_attribute("fast"))
                && flag(reaction, "fast")?
            {
                return Err(invalid("fast reactions are not supported"));
            }
            for modifier in items(reaction, "listOfModifiers", "modifierSpeciesReference") {
                if modifier.has_attribute("id") {
                    register(&mut ids, modifier)?;
                }
                let name = required(modifier, "species")?;
                if !species.contains_key(name) {
                    return Err(invalid(format!("unknown modifier species {name}")));
                }
            }
            let mut rows = Vec::new();
            for (list, sign) in [("listOfReactants", -1.0), ("listOfProducts", 1.0)] {
                for reference in items(reaction, list, "speciesReference") {
                    if reference.has_attribute("id") {
                        register(&mut ids, reference)?;
                    }
                    if !flag(reference, "constant")? {
                        return Err(invalid("variable stoichiometry is not supported"));
                    }
                    let name = required(reference, "species")?;
                    let &(index, boundary, constant, _) = species
                        .get(name)
                        .ok_or_else(|| invalid(format!("unknown species {name}")))?;
                    if constant && !boundary {
                        return Err(invalid(format!(
                            "constant reaction species {name} must be a boundary species"
                        )));
                    }
                    if rule_targets.contains(name) && !boundary {
                        return Err(invalid(format!(
                            "rate-rule species {name} also participates in reactions"
                        )));
                    }
                    let coefficient = number(reference, "stoichiometry", None)?;
                    if coefficient < 0.0 {
                        return Err(invalid("stoichiometry must be nonnegative"));
                    }
                    if !boundary && !constant {
                        rows.push((index, sign * coefficient));
                    }
                }
            }
            let laws: Vec<_> = children(reaction, "kineticLaw").collect();
            if laws.len() > 1 {
                return Err(invalid("reaction has duplicate kinetic laws"));
            }
            let law = laws
                .first()
                .copied()
                .ok_or_else(|| invalid(format!("reaction {id} requires a kineticLaw")))?;
            let locals = items(law, "listOfLocalParameters", "localParameter");
            let mut local_bindings = HashMap::new();
            let mut local_ids = HashSet::new();
            for local in locals {
                let id = register(&mut local_ids, local)?;
                local_bindings.insert(id, Binding::Constant(number(local, "value", None)?));
            }
            let lookup = |name: &str| {
                local_bindings
                    .get(name)
                    .or_else(|| bindings.get(name))
                    .copied()
            };
            let terms = terms(law, |n| parse(n, &lookup), &zero, &mut integral)?;
            let diffusion = terms.diffusion.map(|expression| {
                let index = noise_ids.len();
                noise_ids.push(format!("reaction:{id}"));
                (index, expression)
            });
            contributions.push(Contribution {
                rows,
                drift: terms.drift,
                diffusion,
            });
        }
        for rule in rules {
            let variable = required(rule, "variable")?;
            let Some(&Binding::State { index, scale }) = bindings.get(variable) else {
                return Err(invalid(format!("unsupported rate rule target: {variable}")));
            };
            let terms = terms(
                rule,
                |n| parse(n, &|name| bindings.get(name).copied()),
                &zero,
                &mut integral,
            )?;
            let diffusion = terms.diffusion.map(|expression| {
                let channel = noise_ids.len();
                noise_ids.push(format!("rule:{variable}"));
                (channel, expression)
            });
            contributions.push(Contribution {
                rows: vec![(index, 1.0 / scale)],
                drift: terms.drift,
                diffusion,
            });
        }
        if noise_ids.len() > 512 || contributions.len() > 2048 {
            return Err(invalid("SBML exceeds coefficient limits"));
        }
        Ok(Self {
            dimensions: (state_ids.len(), noise_ids.len()),
            id: model.attribute("id").unwrap_or("sbml").to_owned(),
            state_ids,
            noise_ids,
            initial,
            interpretation: integral.unwrap_or(Interpretation::Ito),
            contributions,
        })
    }
}

fn validate_inputs(
    t: f64,
    state: &[f64],
    out: &[f64],
    n: usize,
    columns: usize,
) -> Result<(), Error> {
    if state.len() != n || out.len() != n * columns {
        return Err(invalid("incorrect SBML state or coefficient dimensions"));
    }
    if !t.is_finite() || !state.iter().all(|x| x.is_finite()) {
        return Err(invalid("SBML input must be finite"));
    }
    Ok(())
}

impl SdeSystem for SbmlSystem {
    fn dimension(&self) -> usize {
        self.dimensions.0
    }
    fn noise_dimension(&self) -> usize {
        self.dimensions.1
    }
    fn interpretation(&self) -> Interpretation {
        self.interpretation
    }
    fn drift(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        validate_inputs(t, state, out, self.dimension(), 1)?;
        out.fill(0.0);
        for contribution in &self.contributions {
            let value = contribution.drift.0.evaluate(t, state)?;

            for &(row, coefficient) in &contribution.rows {
                out[row] += coefficient * value;
            }
        }
        if !out.iter().all(|x| x.is_finite()) {
            return Err(invalid("non-finite SBML coefficient"));
        }
        Ok(())
    }
    fn diffusion(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        validate_inputs(t, state, out, self.dimension(), self.noise_dimension())?;
        out.fill(0.0);
        for contribution in &self.contributions {
            if let Some((channel, expression)) = &contribution.diffusion {
                let value = expression.0.evaluate(t, state)?;

                for &(row, coefficient) in &contribution.rows {
                    out[row * self.noise_dimension() + channel] += coefficient * value;
                }
            }
        }
        if !out.iter().all(|x| x.is_finite()) {
            return Err(invalid("non-finite SBML coefficient"));
        }
        Ok(())
    }
}
