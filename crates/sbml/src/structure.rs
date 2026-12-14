//! Validate placement and cardinality before lowering a supported model.
use roxmltree::Node;
use sde_core::Error;
use std::collections::HashSet;

use super::{CORE, CORE_V1, MATH, SDE_NAMESPACE, invalid, is_core, required};

pub(super) fn check_supported(root: Node<'_, '_>) -> Result<(), Error> {
    let core = match root.tag_name().namespace() {
        Some(CORE) if required(root, "version")? == "2" => CORE,
        Some(CORE_V1) if required(root, "version")? == "1" => CORE_V1,
        _ => {
            return Err(invalid(
                "SBML version must match the Level 3 core namespace",
            ));
        }
    };
    check_core(root, core)
}

fn allowed(parent: &str, name: &str) -> bool {
    matches!(
        (parent, name),
        ("sbml", "model")
            | (
                "model",
                "listOfCompartments"
                    | "listOfSpecies"
                    | "listOfParameters"
                    | "listOfRules"
                    | "listOfReactions"
                    | "listOfUnitDefinitions"
            )
            | ("listOfUnitDefinitions", "unitDefinition")
            | ("unitDefinition", "listOfUnits")
            | ("listOfUnits", "unit")
            | ("listOfCompartments", "compartment")
            | ("listOfSpecies", "species")
            | ("listOfParameters", "parameter")
            | ("listOfRules", "rateRule")
            | ("listOfReactions", "reaction")
            | (
                "reaction",
                "listOfReactants" | "listOfProducts" | "listOfModifiers" | "kineticLaw"
            )
            | ("listOfReactants" | "listOfProducts", "speciesReference")
            | ("listOfModifiers", "modifierSpeciesReference")
            | ("kineticLaw", "listOfLocalParameters")
            | ("listOfLocalParameters", "localParameter")
            | (_, "annotation" | "notes")
    )
}

fn allowed_attribute(name: &str, key: &str) -> bool {
    matches!(key, "metaid" | "sboTerm" | "name" | "id")
        || matches!(
            (name, key),
            ("sbml", "level" | "version")
                | (
                    "model",
                    "substanceUnits"
                        | "timeUnits"
                        | "volumeUnits"
                        | "areaUnits"
                        | "lengthUnits"
                        | "extentUnits"
                )
                | (
                    "compartment",
                    "size" | "spatialDimensions" | "units" | "constant"
                )
                | (
                    "species",
                    "compartment"
                        | "initialAmount"
                        | "initialConcentration"
                        | "substanceUnits"
                        | "hasOnlySubstanceUnits"
                        | "boundaryCondition"
                        | "constant"
                )
                | ("parameter", "constant")
                | ("parameter" | "localParameter", "value" | "units")
                | ("reaction", "fast" | "compartment" | "reversible")
                | ("speciesReference", "stoichiometry" | "constant")
                | ("speciesReference" | "modifierSpeciesReference", "species")
                | ("rateRule", "variable")
                | ("kineticLaw" | "rateRule", "integral")
                | ("unit", "kind" | "exponent" | "scale" | "multiplier")
        )
}

fn check_core(node: Node<'_, '_>, core: &str) -> Result<(), Error> {
    let parent = node.tag_name().name();
    let owner = matches!(parent, "rateRule" | "kineticLaw");
    for attr in node.attributes() {
        let key = attr.name();
        match attr.namespace() {
            None if allowed_attribute(parent, key) => {}
            Some(SDE_NAMESPACE) if owner && key == "integral" => {}
            Some(ns) if parent == "sbml" && key == "required" => match attr.value() {
                "0" | "false" => {}
                "1" | "true" if ns == SDE_NAMESPACE => {}
                _ => return Err(invalid(format!("unsupported required SBML package: {ns}"))),
            },
            Some("http://www.w3.org/2001/XMLSchema-instance")
                if parent == "sbml" && key == "schemaLocation" => {}
            _ => {
                return Err(invalid(format!(
                    "unsupported SBML attribute {key} on {parent}"
                )));
            }
        }
    }
    reject_text(node)?;
    let mut seen = HashSet::new();
    for child in node.children().filter(Node::is_element) {
        let name = child.tag_name().name();
        let ns = child.tag_name().namespace();
        if (!parent.starts_with("listOf") || matches!(name, "annotation" | "notes"))
            && !seen.insert((ns, name))
        {
            return Err(invalid(format!("duplicate {name} on {parent}")));
        }
        match ns {
            Some(ns) if ns == core && allowed(parent, name) => {
                if matches!(name, "notes" | "annotation") {
                    check_metadata(child, owner && name == "annotation")?;
                } else {
                    check_core(child, core)?;
                }
            }
            Some(MATH) if owner && name == "math" => {} // Checked by the expression compiler.
            Some(SDE_NAMESPACE) if owner && matches!(name, "driftTerm" | "diffusionTerm") => {
                check_term(child)?
            }
            _ => {
                return Err(invalid(format!(
                    "unsupported SBML construct or placement: {name} on {parent} ({ns:?})"
                )));
            }
        }
    }
    Ok(())
}

pub(super) fn reject_text(node: Node<'_, '_>) -> Result<(), Error> {
    if node
        .children()
        .any(|n| n.is_text() && !n.text().unwrap_or("").trim().is_empty())
    {
        return Err(invalid(format!(
            "unexpected text in {}",
            node.tag_name().name()
        )));
    }
    Ok(())
}

fn check_metadata(node: Node<'_, '_>, owner: bool) -> Result<(), Error> {
    reject_text(node)?;
    for item in node.children().filter(Node::is_element) {
        if owner && item.has_tag_name((SDE_NAMESPACE, "stochastic")) {
            reject_text(item)?;
            if item
                .attributes()
                .any(|a| a.namespace().is_some() || a.name() != "integral")
            {
                return Err(invalid("unsupported SDE annotation attribute"));
            }
            for term in item.children().filter(Node::is_element) {
                if term.tag_name().namespace() != Some(SDE_NAMESPACE)
                    || !matches!(term.tag_name().name(), "driftTerm" | "diffusionTerm")
                {
                    return Err(invalid(format!(
                        "unsupported SDE term: {}",
                        term.tag_name().name()
                    )));
                }
                check_term(term)?;
            }
        } else {
            // Opaque RDF or XHTML must not hide a misplaced model definition.
            for descendant in item.descendants().filter(Node::is_element) {
                let name = descendant.tag_name().name();
                if is_core(descendant, name)
                    || matches!(
                        descendant.tag_name().namespace(),
                        Some(SDE_NAMESPACE | MATH)
                    )
                    || matches!(name, "stochastic" | "driftTerm" | "diffusionTerm")
                {
                    return Err(invalid(format!(
                        "unsupported annotation or misplaced element: {name}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn check_term(term: Node<'_, '_>) -> Result<(), Error> {
    reject_text(term)?;
    if term.attributes().len() != 0 {
        return Err(invalid("unsupported SDE coefficient attribute"));
    }
    Ok(())
}
