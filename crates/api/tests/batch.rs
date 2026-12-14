//! Prepared batches through the same requests used by Python and WebAssembly.

use sde_api::{PreparedBatch, simulate_json};

fn request(ids: serde_json::Value) -> String {
    serde_json::json!({"model":{"kind":"transfer","rate":0.0,"sigma":2.0,"initial_a":5.0,"initial_b":0.0},
        "method":"euler_maruyama","element_ids":ids,"volumes":[1.0,4.0],"coordinates":"native"}).to_string()
}

#[test]
fn packed_reaction_step_preserves_every_elements_total() {
    let mut batch = PreparedBatch::from_json(&request(serde_json::json!([10, 20]))).unwrap();
    let mut states = batch.initial_states();
    batch.step(0.0, 0.1, &mut states, &[0.25, -0.5]).unwrap();
    assert_eq!(states, [4.5, 0.5, 6.0, -1.0]);
    let saved = states.clone();
    assert!(batch.step(0.1, 0.1, &mut states, &[f64::NAN, 0.0]).is_err());
    assert_eq!(states, saved);
}

#[test]
fn element_identity_accepts_full_uint64_decimal_strings() {
    let mut batch =
        PreparedBatch::from_json(&request(serde_json::json!(["18446744073709551615", "2"])))
            .unwrap();
    let mut states = batch.initial_states();
    batch.step_seeded(0.0, 0.01, &mut states, 42, 0).unwrap();
    assert!(states.iter().all(|x| x.is_finite()));
    assert!(PreparedBatch::from_json(&request(serde_json::json!(["2", 2]))).is_err());
}

#[test]
fn implicit_stiff_ou_matches_backward_euler_equation() {
    let request = serde_json::json!({"model":{"kind":"ornstein_uhlenbeck","mu":1.0,"tau":0.001,"sigma":0.0,"initial":3.0},
        "options":{"t_end":1.0,"dt":1.0,"trajectories":1,"method":"drift_implicit_euler_maruyama"}});
    let result: serde_json::Value =
        serde_json::from_str(&simulate_json(&request.to_string()).unwrap()).unwrap();
    assert!((result["mean"][1][0].as_f64().unwrap() - (3.0 + 1000.0) / 1001.0).abs() < 1e-12);
}

#[cfg(feature = "sundials")]
#[test]
fn native_kinsol_backend_available_through_shared_api() {
    let request = serde_json::json!({"model":{"kind":"ornstein_uhlenbeck","mu":1.0,"tau":0.001,"sigma":0.1,"initial":3.0},
        "nonlinear_solver":"sundials","options":{"t_end":1.0,"dt":0.1,"trajectories":2,"method":"drift_implicit_euler_maruyama"}});
    let actual: serde_json::Value =
        serde_json::from_str(&simulate_json(&request.to_string()).unwrap()).unwrap();
    let mut reference = request;
    reference["nonlinear_solver"] = "rust".into();
    let expected: serde_json::Value =
        serde_json::from_str(&simulate_json(&reference.to_string()).unwrap()).unwrap();
    for (a, b) in actual["mean"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["mean"].as_array().unwrap())
    {
        assert!((a[0].as_f64().unwrap() - b[0].as_f64().unwrap()).abs() < 1e-9);
    }
}
