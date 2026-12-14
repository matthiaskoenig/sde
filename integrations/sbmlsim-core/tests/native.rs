use sde_core::{DiffusionLayout, Method, SdeSystem, Stepper};
use sde_sbml::SbmlSystem;
use sde_sbmlsim::{BuildOptions, CompiledSystem};

const TRANSFER: &str = include_str!("../../../examples/transfer.xml");
const OU: &str = include_str!("../../../examples/ou.xml");

fn compile(xml: &str) -> CompiledSystem {
    let dir = tempfile::tempdir().unwrap();
    CompiledSystem::compile(xml, &BuildOptions::with_cache_directory(dir.path().into())).unwrap()
}

#[test]
fn native_rule_and_jacobian_drive_a_step() {
    let sys = compile(OU);
    assert_eq!(sys.state_ids(), ["x"]);
    assert_eq!(sys.noise_ids(), ["rule:x"]);
    let mut jac = [0.];
    assert!(sys.drift_jacobian(0., sys.initial(), &mut jac).unwrap());
    assert_eq!(jac, [-1.]);
    let mut y = sys.initial().to_vec();
    Stepper::new(&sys, Method::EulerMaruyama)
        .unwrap()
        .step(&sys, 0., &mut y, 0.25, &[0.5])
        .unwrap();
    assert_eq!(y, [2.8]);
}

#[test]
fn native_reaction_preserves_scope_amounts_and_one_shared_channel() {
    let xml = TRANSFER.replace("size=\"1\"", "size=\"2\"")
        .replace("hasOnlySubstanceUnits=\"true\"", "hasOnlySubstanceUnits=\"false\"")
        .replacen("stoichiometry=\"1\"", "stoichiometry=\"3\"",1)
        .replace("<ci>sigma</ci>", "<apply><times/><ci>sigma</ci><ci>A</ci></apply>")
        .replace("</kineticLaw>",r#"<listOfLocalParameters><localParameter id="sigma" value="2"/></listOfLocalParameters></kineticLaw>"#);
    let sys = compile(&xml);
    assert_eq!(sys.state_ids(), ["A", "B"]);
    assert_eq!(sys.noise_ids(), ["reaction:transfer"]);
    assert_eq!(sys.initial(), [10., 0.]);
    let mut out = [0.; 2];
    sys.drift(0., sys.initial(), &mut out).unwrap();
    assert_eq!(out, [-4.5, 1.5]);
    sys.diffusion(0., sys.initial(), &mut out).unwrap();
    assert_eq!(out, [-30., 10.]);
}

#[test]
fn native_math_outside_the_standalone_interpreter() {
    let xml = OU.replacen("<ci>sigma</ci>", "<piecewise><piece><cn>7</cn><apply><gt/><ci>x</ci><cn>0</cn></apply></piece><otherwise><cn>0</cn></otherwise></piecewise>",1)
        .replacen("<ci>mu</ci>", "<cn>12</cn>",1);
    assert!(SbmlSystem::from_xml(&xml).is_err());
    let sys = compile(&xml);
    let mut out = [0.];
    sys.drift(0., sys.initial(), &mut out).unwrap();
    assert_eq!(out, [9.]);
    sys.diffusion(0., sys.initial(), &mut out).unwrap();
    assert_eq!(out, [7.]);
    sys.diffusion(0., &[-2.], &mut out).unwrap();
    assert_eq!(out, [0.]);
}

#[test]
fn direct_rule_and_annotated_reaction_use_separate_channels() {
    let xml = TRANSFER.replace("size=\"1\"", "size=\"4\"")
        .replace("level=\"3\"", r#"level="3" xmlns:sde="urn:sbmlsim:sde:0" sde:required="true" xmlns:m="http://www.w3.org/1998/Math/MathML""#)
        .replacen(r#"hasOnlySubstanceUnits="true" boundaryCondition="false""#,r#"hasOnlySubstanceUnits="false" boundaryCondition="true""#,1)
        .replace("<listOfReactions>",r#"<listOfRules><rateRule variable="A" sde:integral="ito">
        <sde:driftTerm><m:math><m:ci>A</m:ci></m:math></sde:driftTerm>
        <sde:diffusionTerm><m:math><m:cn>2</m:cn></m:math></sde:diffusionTerm>
        </rateRule></listOfRules><listOfReactions>"#)
        .replace("value=\"0.3\"", "value=\"2\"");
    let sys = compile(&xml);
    assert_eq!(sys.noise_ids(), ["reaction:transfer", "rule:A"]);
    let a = sys.state_ids().iter().position(|id| id == "A").unwrap();
    let b = sys.state_ids().iter().position(|id| id == "B").unwrap();
    assert_eq!(sys.initial()[a], 10.);
    let mut drift = [0.; 2];
    let mut matrix = [0.; 4];
    sys.drift(0., sys.initial(), &mut drift).unwrap();
    assert_eq!((drift[a], drift[b]), (10., 5.));
    let mut sparse = [0.; 2];
    let DiffusionLayout::Csr { offsets, channels } = sys.diffusion_layout() else {
        panic!()
    };
    assert_eq!(offsets, [0, 1, 2]);
    assert_eq!((channels[a], channels[b]), (1, 0));
    sys.diffusion(0., sys.initial(), &mut sparse).unwrap();
    assert_eq!((sparse[a], sparse[b]), (8., 0.2));
    assert!(sys.drift_jacobian(0., sys.initial(), &mut matrix).unwrap());
    assert_eq!(matrix[b * 2 + a], 0.5);
    let worker = sys.clone();
    for x in [12., -4., 10.] {
        let mut state = sys.initial().to_vec();
        state[a] = x;
        sys.drift(0., &state, &mut drift).unwrap();
        assert_eq!((drift[a], drift[b]), (x, x / 2.));
        sys.diffusion(0., &state, &mut sparse).unwrap();
        assert_eq!((sparse[a], sparse[b]), (8., 0.2));
        assert!(sys.drift_jacobian(0., &state, &mut matrix).unwrap());
        assert_eq!((matrix[b * 2 + a], matrix[a * 2 + a]), (0.5, 1.));
        worker.drift(0., worker.initial(), &mut drift).unwrap();
        assert_eq!((drift[a], drift[b]), (10., 5.));
    }
    assert!(sys.diffusion(0., &[], &mut matrix).is_err());
    assert!(sys.drift(f64::NAN, sys.initial(), &mut drift).is_err());
}

#[test]
fn rejects_unsupported_operators_and_interactions() {
    let dir = tempfile::tempdir().unwrap();
    let options = BuildOptions::with_cache_directory(dir.path().into());
    for (xml,message) in [
        (OU.replace("<ci>sigma</ci>",r#"<csymbol definitionURL="http://www.sbml.org/sbml/symbols/delay">delay</csymbol>"#),"unsupported csymbol"),
        (OU.replace("<ci>sigma</ci>","<ci>unknown</ci>"),"not in scope"),
        (OU.replace("</model>","<listOfEvents/></model>"),"listOfEvents"),
    ] {
        let err = CompiledSystem::compile(&xml,&options).err().unwrap();
        assert!(err.to_string().contains(message),"{err}");
    }
}

#[test]
fn no_drift_term_means_zero_and_plain_ode_uses_core_math() {
    fn remove(xml: &str, tag: &str) -> String {
        let start = xml.find(&format!("<{tag}>")).unwrap();
        let end = xml.find(&format!("</{tag}>")).unwrap() + tag.len() + 3;
        format!("{}{}", &xml[..start], &xml[end..])
    }
    let noisy = compile(&remove(OU, "sde:driftTerm"));
    let mut out = [1.];
    noisy.drift(0., noisy.initial(), &mut out).unwrap();
    assert_eq!(out, [0.]);
    let ode = compile(&remove(OU, "annotation"));
    assert_eq!(ode.noise_dimension(), 0);
    ode.drift(0., ode.initial(), &mut out).unwrap();
    assert_eq!(out, [-2.]);
    ode.diffusion(0., ode.initial(), &mut []).unwrap();
}

#[test]
fn stratonovich_step_matches_standalone() {
    let xml = include_str!("../../../examples/stratonovich.xml");
    let native = compile(xml);
    let reference = SbmlSystem::from_xml(xml).unwrap();
    fn step(sys: &impl SdeSystem) -> [f64; 1] {
        let mut y = [1.];
        Stepper::new(sys, Method::EulerHeun)
            .unwrap()
            .step(sys, 0., &mut y, 0.25, &[0.5])
            .unwrap();
        y
    }
    assert_eq!(step(&native), step(&reference));
}

#[test]
fn ode_fallback_is_compiled_independently_and_must_exist() {
    let dir = tempfile::tempdir().unwrap();
    let options = BuildOptions::with_cache_directory(dir.path().into());
    let xml = OU.replacen("<ci>mu</ci>", "<cn>12</cn>", 1);
    let mut out = [0.];
    let sde = CompiledSystem::compile(&xml, &options).unwrap();
    let ode = CompiledSystem::compile_ode(&xml, &options).unwrap();
    sde.drift(0., sde.initial(), &mut out).unwrap();
    assert_eq!(out, [9.]);
    ode.drift(0., ode.initial(), &mut out).unwrap();
    assert_eq!(out, [-2.]);
    assert_eq!(ode.noise_dimension(), 0);

    let mut missing = xml;
    missing.replace_range(
        missing.rfind("<math ").unwrap()..missing.rfind("</math>").unwrap() + 7,
        "",
    );
    assert!(
        CompiledSystem::compile_ode(&missing, &options)
            .err()
            .unwrap()
            .to_string()
            .contains("explicit core MathML")
    );
}

#[test]
fn singular_analytic_derivative_is_reported() {
    let xml = OU.replacen("<ci>x</ci>", "<apply><root/><ci>x</ci></apply>", 1);
    let system = compile(&xml);
    let mut jac = [0.];
    assert!(matches!(
        system.drift_jacobian(0., &[0.], &mut jac),
        Err(sde_core::Error::NonFinite(_))
    ));
}
