//! Test the actual native solver across repeated calls, including a failure.

use sde_core::{Error, Interpretation, Method, NonlinearSolver, SdeSystem, Stepper};
use sde_sundials::Kinsol;

struct Coupled {
    analytic: bool,
    fail: bool,
}

impl SdeSystem for Coupled {
    fn dimension(&self) -> usize {
        2
    }
    fn noise_dimension(&self) -> usize {
        1
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, t: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        if self.fail {
            return Err(Error::Model("callback".into()));
        }
        out[0] = x[0] + 2. * x[1];
        out[1] = -3. * x[0] - 20. * x[1] + t;
        Ok(())
    }
    fn drift_jacobian(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<bool, Error> {
        if self.analytic {
            out.copy_from_slice(&[1., 2., -3., -20.]);
        }
        Ok(self.analytic)
    }
    fn diffusion(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.copy_from_slice(&[1., -1.]);
        Ok(())
    }
}

#[test]
fn agreement_with_pivoting_and_reuse_after_error() {
    for analytic in [true, false] {
        let mut model = Coupled {
            analytic,
            fail: false,
        };
        let method = Method::DriftImplicitEulerMaruyama;
        let mut rust = Stepper::new(&model, method).unwrap();
        let solver: Box<dyn NonlinearSolver> = Box::new(Kinsol::default());
        let mut native = Stepper::with_solver(&model, method, solver).unwrap();
        let mut x = [1., 2.];
        let mut y = x;
        for (i, h) in [1., 0.1, 0.5].into_iter().enumerate() {
            let t = i as f64;
            let old = y;
            model.fail = true;
            assert_eq!(
                native.step(&model, t, &mut y, h, &[0.25]),
                Err(Error::Model("callback".into()))
            );
            assert_eq!(old, y);
            model.fail = false;
            rust.step(&model, t, &mut x, h, &[0.25]).unwrap();
            native.step(&model, t, &mut y, h, &[0.25]).unwrap();
            for j in 0..2 {
                assert!((x[j] - y[j]).abs() < 1e-8, "{x:?} {y:?}");
            }
            if i == 0 {
                assert!((y[1] + 0.625).abs() < 1e-9);
            }
        }
    }
}

struct Cubic {
    singular: bool,
}

impl SdeSystem for Cubic {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        0
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = if self.singular {
            x[0]
        } else {
            -10. * x[0].powi(3)
        };
        Ok(())
    }
    fn drift_jacobian(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<bool, Error> {
        out[0] = if self.singular {
            1.
        } else {
            -30. * x[0].powi(2)
        };
        Ok(true)
    }
    fn diffusion(&self, _: f64, _: &[f64], _: &mut [f64]) -> Result<(), Error> {
        panic!("zero-channel equation evaluated diffusion")
    }
}

#[test]
fn rejects_singular_system_then_solves_nonlinear_equation() {
    let mut system = Cubic { singular: true };
    let mut stepper = Stepper::with_solver(
        &system,
        Method::DriftImplicitEulerMaruyama,
        Kinsol::default(),
    )
    .unwrap();
    let mut x = [3.];
    assert!(matches!(
        stepper.step(&system, 0., &mut x, 1., &[]),
        Err(Error::Nonlinear(_))
    ));
    assert_eq!(x, [3.]);
    system.singular = false;
    stepper.step(&system, 0., &mut x, 1., &[]).unwrap();
    assert!((x[0] + 10. * x[0].powi(3) - 3.).abs() < 3e-10);
}
