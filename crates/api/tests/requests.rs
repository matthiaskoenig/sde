//! End-user request validation, annotation equivalence, and spatial stepping contracts.

use sde_api::{
    ArrayRequest, ModelSpec, SimulationRequest, StepRequest, model_info_json, simulate,
    simulate_array, simulate_array_json, simulate_json, step,
};
use sde_core::{ArrayOptions, Method, SimulationOptions};

#[test]
fn annotated_reaction_preserves_total_through_json() {
    let request = serde_json::json!({"model":{"kind":"sbml","xml":include_str!("../../../examples/transfer.xml")},"options":{"dt":0.01,"t_end":1.0,"trajectories":4,"seed":23}});
    let response: serde_json::Value =
        serde_json::from_str(&simulate_json(&request.to_string()).unwrap()).unwrap();
    assert_eq!(
        response["model"]["noise_ids"],
        serde_json::json!(["reaction:transfer"])
    );
    for path in response["paths"].as_array().unwrap() {
        for state in path.as_array().unwrap() {
            assert!((state[0].as_f64().unwrap() + state[1].as_f64().unwrap() - 10.0).abs() < 1e-12);
        }
    }
}

#[test]
fn local_step_uses_external_increment() {
    let result = step(&StepRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Transfer {
            rate: 0.0,
            sigma: 2.0,
            initial_a: 5.0,
            initial_b: 0.0,
        },
        method: Method::EulerMaruyama,
        time: 0.0,
        dt: 0.1,
        state: vec![5.0, 0.0],
        increments: vec![0.25],
    })
    .unwrap();
    assert_eq!(result.state, [4.5, 0.5]);
    assert_eq!(result.time, 0.1);
}

#[test]
fn spatial_uniform_field_and_transport_conservation() {
    let model = ModelSpec::Spatial {
        initial: vec![1.0, 3.0, 2.0],
        transport: 0.5,
        mu: 2.0,
        tau: 1.0,
        sigma: 0.0,
    };
    let result = step(&StepRequest {
        nonlinear_solver: Default::default(),
        model,
        method: Method::EulerMaruyama,
        time: 0.0,
        dt: 0.1,
        state: vec![1.0, 3.0, 2.0],
        increments: vec![0.0; 3],
    })
    .unwrap();
    assert!((result.state.iter().sum::<f64>() - 6.0).abs() < 1e-14);
}

#[test]
fn rejects_unknown_fields_and_unstable_spatial_settings() {
    assert!(simulate_json(r#"{"model":{"kind":"ornstein_uhlenbeck","mu":0,"tau":1,"sigma":1,"initial":0,"typo":1}}"#).is_err());
    let request = SimulationRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Spatial {
            initial: vec![0.0; 4],
            transport: 10.0,
            mu: 0.0,
            tau: 1.0,
            sigma: 0.1,
        },
        options: SimulationOptions {
            dt: 1.0,
            ..Default::default()
        },
    };
    assert!(
        simulate(&request)
            .unwrap_err()
            .to_string()
            .contains("stability")
    );
}

#[test]
fn stratonovich_sbml_requires_matching_method() {
    let mut request = SimulationRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Sbml {
            xml: include_str!("../../../examples/stratonovich.xml").into(),
        },
        options: SimulationOptions {
            t_end: 0.1,
            ..Default::default()
        },
    };
    assert!(simulate(&request).is_err());
    request.options.method = Method::EulerHeun;
    assert!(simulate(&request).is_ok());
}

#[test]
fn external_spatial_step_rejects_unstable_drift_interval() {
    let request = StepRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Spatial {
            initial: vec![0.0, 1.0, 0.0],
            transport: 1.0,
            mu: 0.0,
            tau: 1.0,
            sigma: 0.0,
        },
        method: Method::EulerMaruyama,
        time: 0.0,
        state: vec![0.0, 1.0, 0.0],
        dt: 1.0,
        increments: vec![0.0; 3],
    };
    assert!(
        step(&request)
            .unwrap_err()
            .to_string()
            .contains("stability")
    );
}

#[test]
fn annotated_ou_and_builtin_use_identical_coefficients_and_noise() {
    let options = SimulationOptions {
        t_end: 1.0,
        dt: 0.125,
        trajectories: 8,
        seed: 42,
        ..Default::default()
    };
    let builtin = simulate(&SimulationRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::OrnsteinUhlenbeck {
            mu: 1.0,
            tau: 1.0,
            sigma: 0.6,
            initial: 3.0,
        },
        options: options.clone(),
    })
    .unwrap();
    let annotated = simulate(&SimulationRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Sbml {
            xml: include_str!("../../../examples/ou.xml").into(),
        },
        options,
    })
    .unwrap();
    assert_eq!(builtin.result, annotated.result);
}

fn transfer_array(first_trajectory: u64, trajectories: usize, threads: usize) -> ArrayRequest {
    ArrayRequest {
        model: ModelSpec::Sbml {
            xml: include_str!("../../../examples/transfer.xml").into(),
        },
        options: ArrayOptions {
            times: vec![0.0, 0.5, 1.0],
            first_trajectory,
            trajectories,
            seed: 23,
            ..Default::default()
        },
        variables: Some(vec!["B".into(), "A".into()]),
        nonlinear_solver: Default::default(),
        threads: Some(threads),
    }
}

#[test]
fn array_matches_ensemble_paths_for_selected_variables() {
    let mut out = vec![0.0; 4 * 2 * 3];
    let info = simulate_array(&transfer_array(0, 4, 1), &mut out).unwrap();
    assert_eq!(info.shape, [4, 2, 3]);
    assert_eq!(info.variables, ["B", "A"]);
    let reference = simulate(&SimulationRequest {
        model: transfer_array(0, 4, 1).model,
        options: SimulationOptions {
            t_end: 0.5,
            trajectories: 4,
            seed: 23,
            ..Default::default()
        },
        nonlinear_solver: Default::default(),
    })
    .unwrap();
    assert_eq!(reference.model.state_ids, ["A", "B"]);
    for (trajectory, path) in reference.result.paths.iter().enumerate() {
        let block = &out[trajectory * 6..][..6];
        assert_eq!([block[0], block[3]], [path[0][1], path[0][0]]);
        assert_eq!([block[1], block[4]], [path[50][1], path[50][0]]);
        assert!((block[2] + block[5] - 10.0).abs() < 1e-12);
    }
}

#[test]
fn array_is_independent_of_blocks_and_threads() {
    let mut all = vec![0.0; 50 * 6];
    simulate_array(&transfer_array(0, 50, 1), &mut all).unwrap();
    for threads in [1, 3, 8] {
        let mut first = vec![0.0; 20 * 6];
        let mut second = vec![0.0; 30 * 6];
        simulate_array(&transfer_array(0, 20, threads), &mut first).unwrap();
        simulate_array(&transfer_array(20, 30, threads), &mut second).unwrap();
        first.extend(second);
        assert!(
            first
                .iter()
                .zip(&all)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}

#[test]
fn array_json_defaults_to_all_states_and_names_unknown_variables() {
    let model = serde_json::json!({"kind":"transfer","rate":0.2,"sigma":0.1,"initial_a":8.0,"initial_b":2.0});
    let info: serde_json::Value =
        serde_json::from_str(&model_info_json(&model.to_string()).unwrap()).unwrap();
    assert_eq!(info["state_ids"], serde_json::json!(["A", "B"]));
    assert_eq!(info["interpretation"], "ito");

    let request = serde_json::json!({"model":model,"options":{"times":[1.0],"trajectories":3}});
    let mut out = [0.0; 6];
    let info: serde_json::Value =
        serde_json::from_str(&simulate_array_json(&request.to_string(), &mut out).unwrap())
            .unwrap();
    assert_eq!(info["shape"], serde_json::json!([3, 2, 1]));
    assert_eq!(info["variables"], serde_json::json!(["A", "B"]));
    for pair in out.chunks(2) {
        assert!((pair[0] + pair[1] - 10.0).abs() < 1e-12);
    }

    let request = serde_json::json!({"model":model,"options":{"times":[1.0]},"variables":["C"]});
    let error = simulate_array_json(&request.to_string(), &mut out).unwrap_err();
    assert!(error.contains("unknown variable \"C\"") && error.contains("[\"A\", \"B\"]"));
    let request =
        serde_json::json!({"model":model,"options":{"times":[1.0],"trajectories":3},"threads":0});
    assert!(simulate_array_json(&request.to_string(), &mut out).is_err());
}
