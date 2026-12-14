//! Integration tests for external increments, matrix layout and failure atomicity.

use sde_core::{
    Error, Interpretation, Method, NoiseStream, SdeSystem, SimulationOptions, Stepper, simulate,
};

struct Matrix {
    n: usize,
    m: usize,
    values: &'static [f64],
}

impl SdeSystem for Matrix {
    fn dimension(&self) -> usize {
        self.n
    }
    fn noise_dimension(&self) -> usize {
        self.m
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.fill(0.0);
        Ok(())
    }
    fn diffusion(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[..self.values.len()].copy_from_slice(self.values);
        Ok(())
    }
}

#[test]
fn rectangular_noise_uses_pre_scaled_increments_in_channel_order() {
    let model = Matrix {
        n: 2,
        m: 3,
        values: &[1., 2., 3., 4., 5., 6.],
    };
    let mut stepper = Stepper::new(&model, Method::EulerMaruyama).unwrap();
    let mut state = [1., -1.];
    stepper
        .step(&model, 0., &mut state, 0.25, &[2., -1., 0.5])
        .unwrap();
    assert_eq!(state, [2.5, 5.]);
}

#[test]
fn one_shared_reaction_channel_conserves_total_amount() {
    let model = Matrix {
        n: 2,
        m: 1,
        values: &[-1., 1.],
    };
    let mut stepper = Stepper::new(&model, Method::EulerMaruyama).unwrap();
    let mut state = [10., 20.];
    let mut stream = NoiseStream::new(1, 0);
    let mut dw = [0.];
    for i in 0..1000 {
        stream.fill(0.01, &mut dw).unwrap();
        stepper
            .step(&model, i as f64 * 0.01, &mut state, 0.01, &dw)
            .unwrap();
        assert!((state[0] + state[1] - 30.).abs() < 1e-12);
    }
    assert_ne!(state, [10., 20.]);
}

#[test]
fn invalid_inputs_and_incomplete_callbacks_do_not_corrupt_state() {
    let model = Matrix {
        n: 1,
        m: 1,
        values: &[2.],
    };
    for (n, m) in [
        (0, 1),
        (0, 0),
        (1_000_001, 0),
        (usize::MAX, 2),
        (1, 1_000_001),
    ] {
        assert!(Stepper::new(&Matrix { n, m, ..model }, Method::EulerMaruyama).is_err());
    }
    assert!(Stepper::new(&model, Method::EulerHeun).is_err());
    let mut stepper = Stepper::new(&model, Method::EulerMaruyama).unwrap();
    let mut state = [3.];
    for (t, h, dw) in [
        (0., 0., 1.),
        (0., -1., 1.),
        (0., f64::NAN, 1.),
        (1., f64::MIN_POSITIVE, 1.),
        (f64::INFINITY, 1., 1.),
        (0., 1., f64::INFINITY),
        (0., 1., f64::MAX),
    ] {
        assert!(stepper.step(&model, t, &mut state, h, &[dw]).is_err());
        assert_eq!(state, [3.]);
    }
    assert!(stepper.step(&model, 0., &mut state, 1., &[]).is_err());
    assert!(stepper.step(&model, 0., &mut [], 1., &[0.]).is_err());
    let incomplete = Matrix {
        values: &[],
        ..model
    };
    assert!(matches!(
        stepper.step(&incomplete, 0., &mut state, 1., &[1.]),
        Err(Error::NonFinite(_))
    ));
    assert_eq!(state, [3.]);
}

struct Restricted;

impl SdeSystem for Restricted {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        1
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Stratonovich
    }
    fn drift(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = 4.;
        Ok(())
    }
    fn diffusion(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        if state[0] < 0. {
            return Err(Error::Model("negative predictor".into()));
        }
        out[0] = state[0] + t;
        Ok(())
    }
}

#[test]
fn heun_reuses_the_increment_and_recovers_after_a_failed_predictor() {
    let mut stepper = Stepper::new(&Restricted, Method::EulerHeun).unwrap();
    let mut state = [2.];
    let err = stepper
        .step(&Restricted, 0., &mut state, 0.25, &[-2.])
        .unwrap_err();
    assert_eq!(err, Error::Model("negative predictor".into()));
    assert_eq!(state, [2.]);
    stepper
        .step(&Restricted, 0., &mut state, 0.25, &[0.5])
        .unwrap();
    // Predictor = 3, g(0,2) = 2, g(0.25,3) = 3.25.
    assert_eq!(state, [4.3125]);
}

#[test]
fn rejects_excessive_work_and_output_before_calling_the_model() {
    // Each shape fits the stepper. The default 32,000 steps exceed the
    // ensemble work limit for many channels or the output limit for many states.
    for (n, m) in [(1, 4096), (256, 1)] {
        let model = Matrix { n, m, values: &[] };
        assert!(Stepper::new(&model, Method::EulerMaruyama).is_ok());
        let error = simulate(&model, &vec![0.; n], &SimulationOptions::default()).unwrap_err();
        assert!(matches!(error, Error::InvalidConfig(_)));
    }
}

struct Decay(Interpretation);

impl SdeSystem for Decay {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        0
    }
    fn interpretation(&self) -> Interpretation {
        self.0
    }
    fn drift(&self, _: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = -state[0];
        Ok(())
    }
    fn diffusion(&self, _: f64, _: &[f64], _: &mut [f64]) -> Result<(), Error> {
        panic!("zero-channel systems must skip diffusion evaluation");
    }
}

#[test]
fn no_channels_use_only_euler_drift_for_both_interpretations() {
    for method in [Method::EulerMaruyama, Method::EulerHeun] {
        let model = Decay(method.interpretation());
        let mut stepper = Stepper::new(&model, method).unwrap();
        let mut x = [4.];
        assert!(stepper.step(&model, 0., &mut x, 0.25, &[0.]).is_err());
        stepper.step(&model, 0., &mut x, 0.25, &[]).unwrap();
        assert_eq!(x, [3.]);
        let mut options = SimulationOptions {
            method,
            dt: 0.25,
            t_end: 0.5,
            trajectories: 2,
            ..Default::default()
        };
        let result = simulate(&model, &[4.], &options).unwrap();
        assert_eq!(result.mean[2], [2.25]);
        assert_eq!(result.paths[0], result.paths[1]);
        options.seed += 1;
        assert_eq!(result, simulate(&model, &[4.], &options).unwrap());
    }
    assert!(Stepper::new(&Decay(Interpretation::Ito), Method::EulerHeun).is_err());
}

#[test]
fn filling_no_increments_leaves_the_stream_untouched() {
    let mut stream = NoiseStream::new(42, 0);
    stream.fill(0.25, &mut []).unwrap();
    let mut draws = [0.; 3];
    let mut reference = [0.; 3];
    stream.fill(0.25, &mut draws).unwrap();
    NoiseStream::new(42, 0).fill(0.25, &mut reference).unwrap();
    assert_eq!(draws, reference);
}
