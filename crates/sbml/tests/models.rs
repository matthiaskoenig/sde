//! Exercise the same SBML fixtures as the language bindings.
use sde_core::{Interpretation, SdeSystem, SimulationOptions, simulate};
use sde_sbml::SbmlSystem;

const OU: &str = include_str!("../../../examples/ou.xml");
const STRAT: &str = include_str!("../../../examples/stratonovich.xml");
const TRANSFER: &str = include_str!("../../../examples/transfer.xml");

fn coefficients(model: &SbmlSystem) -> (Vec<f64>, Vec<f64>) {
    let mut drift = vec![0.; model.dimension()];
    let mut diffusion = vec![0.; model.dimension() * model.noise_dimension()];
    model.drift(0., &model.initial, &mut drift).unwrap();
    model.diffusion(0., &model.initial, &mut diffusion).unwrap();
    (drift, diffusion)
}

#[test]
fn fixture_coefficients_and_shared_reaction_channel() {
    let ou = SbmlSystem::from_xml(OU).unwrap();
    assert_eq!(ou.id, "ornstein_uhlenbeck");
    assert_eq!(ou.state_ids, ["x"]);
    assert_eq!(ou.noise_ids, ["rule:x"]);
    assert_eq!(ou.interpretation(), Interpretation::Ito);
    assert_eq!(coefficients(&ou), (vec![-2.], vec![0.6]));
    let strat = SbmlSystem::from_xml(STRAT).unwrap();
    assert_eq!(strat.interpretation(), Interpretation::Stratonovich);
    assert_eq!(coefficients(&strat), (vec![0.05], vec![0.3]));
    let model = SbmlSystem::from_xml(TRANSFER).unwrap();
    assert_eq!(model.noise_ids, ["reaction:transfer"]);
    assert_eq!(coefficients(&model), (vec![-3., 3.], vec![-0.2, 0.2]));
    let options = SimulationOptions {
        t_end: 1.,
        trajectories: 4,
        ..Default::default()
    };
    for state in simulate(&model, &model.initial, &options)
        .unwrap()
        .paths
        .iter()
        .flatten()
    {
        assert!((state[0] + state[1] - 10.).abs() < 1e-12);
    }
}

#[test]
fn direct_calls_validate_shapes() {
    let model = SbmlSystem::from_xml(TRANSFER).unwrap();
    assert!(model.drift(0., &[], &mut [0.; 2]).is_err());
    assert!(model.drift(0., &model.initial, &mut [0.]).is_err());
    assert!(model.diffusion(0., &model.initial, &mut []).is_err());
    assert!(
        model
            .diffusion(f64::NAN, &model.initial, &mut [0.; 2])
            .is_err()
    );
}

#[test]
fn rejects_malformed_documents() {
    for (before, after) in [
        ("version=\"2\"", "version=\"1\""),
        ("constant=\"false\"", ""),
        ("<listOfRules>", "<listOfRules><listOfRules/>"),
        ("<listOfRules>", "<listOfRules><species/>"),
        ("<annotation>", "<annotation/><annotation>"),
        ("</sde:stochastic>", "<junk/></sde:stochastic>"),
        ("<ci>sigma</ci>", "<ci>sigma<!-- split -->x</ci>"),
        ("<ci>sigma</ci>", "<cn type=\"integer\">1.2</cn>"),
        ("<ci>sigma</ci>", "<cn>1</cn>garbage"),
        (
            "<ci>sigma</ci>",
            "<ci definitionURL=\"unsupported\">sigma</ci>",
        ),
        ("<ci>sigma</ci>", "<math><cn>1</cn></math>"),
        (
            "<ci>sigma</ci>",
            "<apply><plus>junk</plus><cn>1</cn></apply>",
        ),
        (
            "id=\"mu\" value=\"1\" constant=\"true\"",
            "id=\"mu\" value=\"1\" constant=\"false\"",
        ),
        (
            "<rateRule variable=\"x\">",
            "<rateRule variable=\"x\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><cn>0</cn></math>",
        ),
    ] {
        let xml = OU.replace(before, after);
        assert!(
            SbmlSystem::from_xml(&xml).is_err(),
            "accepted {before} -> {after}"
        );
    }
}

fn annotated_rule(variable: &str, integral: &str, drift: &str, noise: &str) -> String {
    format!(
        r#"<rateRule variable="{variable}" xmlns:sde="urn:sbmlsim:sde:0" sde:integral="{integral}">
        <sde:driftTerm><math xmlns="http://www.w3.org/1998/Math/MathML">{drift}</math></sde:driftTerm>
        <sde:diffusionTerm><math xmlns="http://www.w3.org/1998/Math/MathML">{noise}</math></sde:diffusionTerm>
    </rateRule>"#
    )
}

#[test]
fn reaction_uses_local_parameters_and_concentration_with_amount_outputs() {
    let xml = TRANSFER
        .replace("size=\"1\"", "size=\"4\"")
        .replace(
            "initialAmount=\"10\" hasOnlySubstanceUnits=\"true\"",
            "initialConcentration=\"3\" hasOnlySubstanceUnits=\"false\"",
        )
        .replace(
            "</kineticLaw>",
            r#"<listOfLocalParameters>
            <localParameter id="rate" value="2"/>
            <localParameter id="sigma" value="0.5"/>
        </listOfLocalParameters></kineticLaw>"#,
        );
    let model = SbmlSystem::from_xml(&xml).unwrap();
    assert_eq!(model.initial, [12., 0.]);
    assert_eq!(coefficients(&model), (vec![-6., 6.], vec![-0.5, 0.5]));
}

#[test]
fn concentration_rate_rule_scales_drift_and_noise_with_volume() {
    let rule = annotated_rule("A", "ito", "<ci>A</ci>", "<cn>2</cn>");
    let xml = TRANSFER
        .replace("size=\"1\"", "size=\"4\"")
        .replacen(
            "hasOnlySubstanceUnits=\"true\" boundaryCondition=\"false\"",
            "hasOnlySubstanceUnits=\"false\" boundaryCondition=\"true\"",
            1,
        )
        .replace(
            "<listOfReactions>",
            &format!("<listOfRules>{rule}</listOfRules><listOfReactions>"),
        )
        .replace("value=\"0.3\"", "value=\"2\"");
    let model = SbmlSystem::from_xml(&xml).unwrap();
    assert_eq!(model.noise_ids, ["reaction:transfer", "rule:A"]);
    assert_eq!(coefficients(&model), (vec![10., 5.], vec![0., 8., 0.2, 0.]));
    assert!(
        SbmlSystem::from_xml(
            &xml.replace("boundaryCondition=\"true\"", "boundaryCondition=\"false\"")
        )
        .is_err()
    );
}

#[test]
fn equal_rate_rule_noise_is_independent_and_direct_extension_works() {
    let second = annotated_rule("mu", "ito", "<ci>x</ci>", "<ci>sigma</ci>");
    let xml = OU
        .replace(
            "id=\"mu\" value=\"1\" constant=\"true\"",
            "id=\"mu\" value=\"1\" constant=\"false\"",
        )
        .replace("</listOfRules>", &format!("{second}</listOfRules>"));
    let model = SbmlSystem::from_xml(&xml).unwrap();
    assert_eq!(model.state_ids, ["x", "mu"]);
    assert_eq!(model.noise_ids, ["rule:x", "rule:mu"]);
    assert_eq!(
        coefficients(&model),
        (vec![-2., 3.], vec![0.6, 0., 0., 0.6])
    );
    let mixed = xml.replace("sde:integral=\"ito\"", "sde:integral=\"stratonovich\"");
    assert!(
        SbmlSystem::from_xml(&mixed)
            .unwrap_err()
            .to_string()
            .contains("mixed")
    );
}

fn without(xml: &str, element: &str) -> String {
    let end = format!("</{element}>");
    let start = xml.find(&format!("<{element}>")).unwrap();
    let mut result = xml.to_string();
    result.replace_range(start..xml.find(&end).unwrap() + end.len(), "");
    result
}

#[test]
fn annotated_owners_replace_core_math_and_only_explicit_diffusions_have_channels() {
    let model = SbmlSystem::from_xml(&without(OU, "sde:driftTerm")).unwrap();
    assert_eq!(coefficients(&model), (vec![0.], vec![0.6]));
    let model = SbmlSystem::from_xml(&without(OU, "sde:diffusionTerm")).unwrap();
    assert_eq!(coefficients(&model), (vec![-2.], vec![]));
    let model = SbmlSystem::from_xml(&without(OU, "annotation")).unwrap();
    assert_eq!(coefficients(&model), (vec![-2.], vec![]));
    let model = SbmlSystem::from_xml(&OU.replace("<ci>sigma</ci>", "<cn>0</cn>")).unwrap();
    assert_eq!(coefficients(&model), (vec![-2.], vec![0.]));
}

#[test]
fn unsupported_constructs_are_named_in_errors() {
    for (before, after, expected) in [
        ("</model>", "<listOfEvents/></model>", "listOfEvents"),
        (
            "<listOfRules>",
            "<listOfRules><assignmentRule/>",
            "assignmentRule",
        ),
        (
            "<listOfRules>",
            "<listOfRules><algebraicRule/>",
            "algebraicRule",
        ),
        (
            "<listOfRules>",
            "<listOfRules><rateRule variable=\"x\"/>",
            "duplicate",
        ),
        (
            "<sde:driftTerm>",
            "<sde:diffusionTerm><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><cn>0</cn></math></sde:diffusionTerm><sde:driftTerm>",
            "duplicate",
        ),
        ("<ci>sigma</ci>", "<ci>unknown</ci>", "unknown"),
        (
            "<ci>sigma</ci>",
            "<apply><divide/><cn>1</cn></apply>",
            "arguments",
        ),
        (
            "<ci>sigma</ci>",
            "<apply><csymbol definitionURL=\"http://www.sbml.org/sbml/symbols/rateOf\">rateOf</csymbol><ci>x</ci></apply>",
            "rateOf",
        ),
        (
            "<ci>sigma</ci>",
            "<apply><csymbol definitionURL=\"http://www.sbml.org/sbml/symbols/delay\">delay</csymbol><ci>x</ci><cn>1</cn></apply>",
            "delay",
        ),
        (
            "<ci>sigma</ci>",
            "<apply><csymbol definitionURL=\"http://www.sbml.org/sbml/symbols/distrib/normal\">normal</csymbol><cn>0</cn><cn>1</cn></apply>",
            "distrib",
        ),
        (
            "level=\"3\"",
            "level=\"3\" xmlns:p=\"urn:test-package\" p:required=\"true\"",
            "urn:test-package",
        ),
        (
            "<model id=",
            "<model conversionFactor=\"mu\" id=",
            "conversionFactor",
        ),
    ] {
        let xml = OU.replace(before, after);
        let err = SbmlSystem::from_xml(&xml).unwrap_err().to_string();
        assert!(err.contains(expected), "{expected} missing from {err}");
    }
}

#[test]
fn time_symbol_and_coefficient_domain_errors() {
    let xml = OU.replace("<ci>sigma</ci>",r#"<csymbol encoding="text" definitionURL="http://www.sbml.org/sbml/symbols/time">t</csymbol>"#);
    let model = SbmlSystem::from_xml(&xml).unwrap();
    let mut noise = [0.];
    model.diffusion(0.75, &model.initial, &mut noise).unwrap();
    assert_eq!(noise, [0.75]);
    let invalid = OU.replace(
        "<ci>sigma</ci>",
        "<apply><power/><apply><divide/><cn>1</cn><cn>0</cn></apply><cn>0</cn></apply>",
    );
    let model = SbmlSystem::from_xml(&invalid).unwrap();
    assert!(model.diffusion(0., &model.initial, &mut noise).is_err());
}

#[test]
fn rejects_missing_reaction_inputs_and_unsupported_stoichiometry() {
    for (before, after) in [
        ("size=\"1\"", ""),
        ("size=\"1\"", "size=\"0\""),
        ("reversible=\"false\"", ""),
        ("reversible=\"false\"", "reversible=\"false\" fast=\"true\""),
        (
            "stoichiometry=\"1\" constant=\"true\"",
            "stoichiometry=\"1\" constant=\"false\"",
        ),
        ("stoichiometry=\"1\"", "stoichiometry=\"-1\""),
        (
            "initialAmount=\"10\"",
            "initialAmount=\"10\" initialConcentration=\"1\"",
        ),
        ("hasOnlySubstanceUnits=\"true\"", ""),
        ("<kineticLaw>", "<kineticLaw/><kineticLaw>"),
        (
            "<kineticLaw>",
            "<listOfModifiers><modifierSpeciesReference species=\"unknown\"/></listOfModifiers><kineticLaw>",
        ),
    ] {
        assert!(
            SbmlSystem::from_xml(&TRANSFER.replace(before, after)).is_err(),
            "accepted {before} -> {after}"
        );
    }
    assert!(SbmlSystem::from_xml(&without(TRANSFER, "kineticLaw")).is_err());
}

#[test]
fn supports_consistent_level_three_versions_and_rejects_mixed_namespaces() {
    let v1 = OU
        .replace("version2/core", "version1/core")
        .replace("version=\"2\"", "version=\"1\"");
    assert_eq!(
        coefficients(&SbmlSystem::from_xml(&v1).unwrap()),
        (vec![-2.], vec![0.6])
    );
    let mixed = OU.replace(
        "<listOfRules>",
        r#"<listOfRules xmlns="http://www.sbml.org/sbml/level3/version1/core">"#,
    );
    assert!(SbmlSystem::from_xml(&mixed).is_err());
    let wrong = OU.replace("urn:sbmlsim:sde:0", "urn:unknown");
    assert!(SbmlSystem::from_xml(&wrong).is_err());
    let bad_fallback = OU.replace("</rateRule>", "<math/></rateRule>");
    assert!(SbmlSystem::from_xml(&bad_fallback).is_err());
    let bad_fallback = OU.replace(
        "</math>\n      </rateRule>",
        "<cn>1</cn></math>\n      </rateRule>",
    );
    assert!(SbmlSystem::from_xml(&bad_fallback).is_err());
}

#[test]
fn input_and_expression_limits_are_enforced() {
    let oversized = " ".repeat(1_048_577);
    assert!(
        SbmlSystem::from_xml(&oversized)
            .unwrap_err()
            .to_string()
            .contains("1 MiB")
    );
    for expression in [
        format!(
            "{}<cn>1</cn>{}",
            "<apply><plus/>".repeat(65),
            "</apply>".repeat(65)
        ),
        format!("<apply><plus/>{}</apply>", "<cn>1</cn>".repeat(8192)),
    ] {
        let xml = OU.replace("<ci>sigma</ci>", &expression);
        assert!(
            SbmlSystem::from_xml(&xml)
                .unwrap_err()
                .to_string()
                .contains("limit")
        );
    }
}

#[test]
fn drift_only_or_unannotated_reactions_advance_without_noise_channels() {
    for element in ["annotation", "sde:diffusionTerm"] {
        let model = SbmlSystem::from_xml(&without(TRANSFER, element)).unwrap();
        assert_eq!(model.noise_dimension(), 0);
        let options = SimulationOptions {
            dt: 0.25,
            t_end: 0.25,
            trajectories: 2,
            ..Default::default()
        };
        let result = simulate(&model, &model.initial, &options).unwrap();
        assert_eq!(result.mean[1], [9.25, 0.75]);
        assert_eq!(result.paths[0], result.paths[1]);
        assert_eq!(result.variance[1], [0., 0.]);
    }
}
