//! Ensemble validation against analytic SDE solutions and replayed noise.

use sde_core::{
    Error, Interpretation, Method, NoiseStream, SdeSystem, SimulationOptions, Stepper, simulate,
};

enum Process {
    OrnsteinUhlenbeck,
    Geometric(Interpretation),
}

impl SdeSystem for Process {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        1
    }
    fn interpretation(&self) -> Interpretation {
        match self {
            Self::OrnsteinUhlenbeck => Interpretation::Ito,
            Self::Geometric(i) => *i,
        }
    }
    fn drift(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = match self {
            Self::OrnsteinUhlenbeck => -x[0],
            Self::Geometric(_) => 0.1 * x[0],
        };
        Ok(())
    }
    fn diffusion(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = match self {
            Self::OrnsteinUhlenbeck => 1.,
            Self::Geometric(_) => 0.4 * x[0],
        };
        Ok(())
    }
}

#[test]
fn matches_analytic_moments_at_unit_time() {
    let ito_mean = 0.1_f64.exp();
    let strat_mean = 0.18_f64.exp();
    let gbm_var_factor = 0.16_f64.exp_m1();
    for (model, method, mean, variance) in [
        (
            Process::OrnsteinUhlenbeck,
            Method::EulerMaruyama,
            (-1_f64).exp(),
            -0.5 * (-2_f64).exp_m1(),
        ),
        (
            Process::Geometric(Interpretation::Ito),
            Method::EulerMaruyama,
            ito_mean,
            ito_mean.powi(2) * gbm_var_factor,
        ),
        (
            Process::Geometric(Interpretation::Stratonovich),
            Method::EulerHeun,
            strat_mean,
            strat_mean.powi(2) * gbm_var_factor,
        ),
    ] {
        let options = SimulationOptions {
            t_end: 1.,
            dt: 0.02,
            trajectories: 10_000,
            method,
            ..Default::default()
        };
        let result = simulate(&model, &[1.], &options).unwrap();
        // Allow both sampling error and fixed-step bias.
        let mu = result.mean.last().unwrap()[0];
        let var = result.variance.last().unwrap()[0];
        assert!((mu - mean).abs() < 0.035, "{mu} vs {mean}");
        assert!((var - variance).abs() < 0.035, "{var} vs {variance}");
    }
}

#[test]
fn replay_stream_identity_population_variance_and_short_final_step() {
    let model = Process::OrnsteinUhlenbeck;
    let mut options = SimulationOptions {
        t_start: 2.,
        t_end: 2.625,
        dt: 0.25,
        trajectories: 2,
        ..Default::default()
    };
    let result = simulate(&model, &[0.], &options).unwrap();
    assert_eq!(result, simulate(&model, &[0.], &options).unwrap());
    assert_eq!(result.times, [2., 2.25, 2.5, 2.625]);
    assert_ne!(result.paths[0], result.paths[1]);
    for i in 0..result.times.len() {
        let a = result.paths[0][i][0];
        let b = result.paths[1][i][0];
        assert!((result.mean[i][0] - (a + b) / 2.).abs() < 1e-14);
        assert!((result.variance[i][0] - (a - b).powi(2) / 4.).abs() < 1e-14);
    }
    let mut stream = NoiseStream::new(options.seed, 1);
    let mut dw = [0.];
    let mut x = 0.;
    for h in [0.25, 0.25, 0.125] {
        stream.fill(h, &mut dw).unwrap();
        x = x - x * h + dw[0];
    }
    assert_eq!(x, result.paths[1][3][0]);
    options.trajectories = 3;
    assert_eq!(
        simulate(&model, &[0.], &options).unwrap().paths[..2],
        result.paths
    );
    options.seed += 1;
    assert_ne!(
        simulate(&model, &[0.], &options).unwrap().paths[0],
        result.paths[0]
    );
}

#[test]
fn rejects_bad_configuration_before_allocating_paths() {
    let defaults = SimulationOptions::default();
    let model = Process::OrnsteinUhlenbeck;
    for options in [
        SimulationOptions {
            trajectories: 0,
            ..defaults
        },
        SimulationOptions {
            trajectories: usize::MAX,
            ..defaults
        },
        SimulationOptions {
            trajectories: 1000,
            ..defaults
        },
        SimulationOptions {
            dt: f64::MIN_POSITIVE,
            ..defaults
        },
        SimulationOptions {
            dt: f64::NAN,
            ..defaults
        },
        SimulationOptions {
            t_end: 0.,
            ..defaults
        },
        SimulationOptions {
            t_end: f64::INFINITY,
            ..defaults
        },
        SimulationOptions {
            t_start: 1e16,
            t_end: 1e16 + 4.,
            dt: 0.5,
            ..defaults
        },
        SimulationOptions {
            method: Method::EulerHeun,
            ..defaults
        },
    ] {
        assert!(matches!(
            simulate(&model, &[0.], &options),
            Err(Error::InvalidConfig(_))
        ));
    }
    assert!(simulate(&model, &[], &defaults).is_err());
    assert!(matches!(
        simulate(&model, &[f64::NAN], &defaults),
        Err(Error::NonFinite(_))
    ));
}

#[test]
fn serde_applies_defaults_and_rejects_unknown_fields() {
    let options: SimulationOptions = serde_json::from_str(r#"{"method":"euler_heun"}"#).unwrap();
    assert_eq!(options.method, Method::EulerHeun);
    assert_eq!(options.trajectories, 32);
    assert_eq!(options.seed, 42);
    assert!(serde_json::from_str::<SimulationOptions>(r#"{"step_size":1}"#).is_err());
    assert_eq!(
        serde_json::to_string(&Interpretation::Ito).unwrap(),
        r#""ito""#
    );
}

#[test]
fn refinement_reduces_path_error_for_the_same_brownian_motion() {
    for method in [
        Method::EulerMaruyama,
        Method::EulerHeun,
        Method::DriftImplicitEulerMaruyama,
    ] {
        let model = Process::Geometric(method.interpretation());
        let mut solver = Stepper::new(&model, method).unwrap();
        let mut squared_error = [0.; 2];
        for id in 0..128 {
            let mut dw = [0.; 128];
            NoiseStream::new(73, id).fill(1. / 128., &mut dw).unwrap();
            let log_drift = match method {
                Method::EulerMaruyama | Method::DriftImplicitEulerMaruyama => 0.1 - 0.5 * 0.4 * 0.4,
                Method::EulerHeun => 0.1,
            };
            let exact = (log_drift + 0.4 * dw.iter().sum::<f64>()).exp();
            for (error, width) in squared_error.iter_mut().zip([16, 1]) {
                let h = width as f64 / 128.;
                let mut x = [1.];
                for (i, chunk) in dw.chunks_exact(width).enumerate() {
                    solver
                        .step(&model, i as f64 * h, &mut x, h, &[chunk.iter().sum()])
                        .unwrap();
                }
                *error += (x[0] - exact).powi(2);
            }
        }
        assert!(
            squared_error[1] < 0.25 * squared_error[0],
            "{method:?} {squared_error:?}"
        );
    }
}

#[test]
fn nonzero_start_does_not_duplicate_the_endpoint() {
    let options = SimulationOptions {
        t_start: 100.,
        t_end: 100.01,
        dt: 0.01,
        ..Default::default()
    };
    let result = simulate(&Process::OrnsteinUhlenbeck, &[0.], &options).unwrap();
    assert_eq!(result.times, [100., 100.01]);
}
