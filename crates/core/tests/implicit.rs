//! Drift-implicit stepping, coefficient call boundaries and sparse noise.

use sde_core::{DiffusionLayout, Error, Interpretation, Method, SdeSystem, Stepper};
use std::cell::Cell;

const IMPLICIT: Method = Method::DriftImplicitEulerMaruyama;

struct Scalar {
    drift: fn(f64) -> f64,
    derivative: Option<fn(f64) -> f64>,
    diffusion_calls: Cell<usize>,
    jacobian_calls: Cell<usize>,
}

impl Scalar {
    fn new(drift: fn(f64) -> f64, derivative: Option<fn(f64) -> f64>) -> Self {
        Self {
            drift,
            derivative,
            diffusion_calls: Cell::new(0),
            jacobian_calls: Cell::new(0),
        }
    }
}

impl SdeSystem for Scalar {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        1
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, t: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        assert_eq!(t, 3.);
        out[0] = (self.drift)(x[0]);
        Ok(())
    }
    fn drift_jacobian(&self, t: f64, x: &[f64], out: &mut [f64]) -> Result<bool, Error> {
        assert_eq!(t, 3.);
        self.jacobian_calls.set(self.jacobian_calls.get() + 1);
        if let Some(f) = self.derivative {
            out[0] = f(x[0]);
        }
        Ok(self.derivative.is_some())
    }
    fn diffusion(&self, t: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        assert_eq!(t, 2.);
        self.diffusion_calls.set(self.diffusion_calls.get() + 1);
        out[0] = 2.;
        Ok(())
    }
}

#[test]
fn stiff_ou_matches_backward_euler_formula() {
    assert_eq!(
        serde_json::to_string(&IMPLICIT).unwrap(),
        r#""drift_implicit_euler_maruyama""#
    );
    for analytic in [true, false] {
        let model = Scalar::new(
            |x| -1000. * x,
            if analytic { Some(|_| -1000.) } else { None },
        );
        let mut stepper = Stepper::new(&model, IMPLICIT).unwrap();
        let mut x = [1.];
        stepper.step(&model, 2., &mut x, 1., &[0.25]).unwrap();
        assert!((x[0] - 1.5 / 1001.).abs() < 1e-12);
        assert!(model.jacobian_calls.get() > 0);
        assert_eq!(model.diffusion_calls.get(), 1);
    }
}

#[test]
fn line_search_keeps_one_wiener_increment() {
    // At z=0.1 the full Newton correction overshoots the root by a factor >30.
    let model = Scalar::new(|x| x - x.powi(3) + 1., Some(|x| 1. - 3. * x * x));
    let mut stepper = Stepper::new(&model, IMPLICIT).unwrap();
    let mut x = [0.];
    stepper.step(&model, 2., &mut x, 1., &[0.05]).unwrap();
    assert!((x[0].powi(3) - 1.1).abs() < 1e-10);
    assert!(model.jacobian_calls.get() > 1);
    assert_eq!(model.diffusion_calls.get(), 1);
}

#[test]
fn singular_system_and_bad_jacobian_leave_state_intact() {
    for slope in [1., f64::NAN] {
        let model = Scalar::new(
            |x| x,
            if slope.is_nan() {
                Some(|_| f64::NAN)
            } else {
                Some(|_| 1.)
            },
        );
        let mut stepper = Stepper::new(&model, IMPLICIT).unwrap();
        let mut x = [1.];
        let error = stepper.step(&model, 2., &mut x, 1., &[0.25]).unwrap_err();
        if slope.is_nan() {
            assert!(matches!(error, Error::NonFinite(_)));
        } else {
            assert!(matches!(error, Error::Nonlinear(_)));
        }
        assert_eq!(x, [1.]);
    }
}

struct Sparse(Interpretation);

impl SdeSystem for Sparse {
    fn dimension(&self) -> usize {
        3
    }
    fn noise_dimension(&self) -> usize {
        4
    }
    fn interpretation(&self) -> Interpretation {
        self.0
    }
    fn drift(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.fill(0.);
        Ok(())
    }
    fn diffusion_layout(&self) -> DiffusionLayout<'_> {
        DiffusionLayout::Csr {
            offsets: &[0, 2, 2, 3],
            channels: &[0, 3, 3],
        }
    }
    fn diffusion(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.copy_from_slice(&[x[0], 2., -1.]);
        Ok(())
    }
}

#[test]
fn sparse_diffusion_with_empty_row_and_shared_channel() {
    assert!(Stepper::new(&Sparse(Interpretation::Stratonovich), IMPLICIT).is_err());
    for method in [Method::EulerMaruyama, IMPLICIT, Method::EulerHeun] {
        let model = Sparse(method.interpretation());
        let mut stepper = Stepper::new(&model, method).unwrap();
        let mut x = [1., 2., 3.];
        stepper
            .step(&model, 0., &mut x, 1., &[2., 4., 5., 1.])
            .unwrap();
        assert_eq!(
            x,
            [if method == Method::EulerHeun { 9. } else { 5. }, 2., 2.]
        );
    }
}

#[test]
fn invalid_sparse_structures_return_errors() {
    for (offsets, channels) in [
        (&[0, 3, 2], &[0, 1]),
        (&[0, 2, 2], &[1, 1]),
        (&[0, 1, 2], &[1, 2]),
        (&[0, 2, 2], &[1, 0]),
        (&[1, 1, 2], &[0, 1]),
    ] {
        assert!(
            DiffusionLayout::Csr { offsets, channels }
                .entries(2, 2)
                .is_err()
        );
    }
}
