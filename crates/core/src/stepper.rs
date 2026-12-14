use crate::{
    Error, ImplicitEquation, Method, Newton, NonlinearSolver, SdeSystem, check_finite,
    check_step_size,
};

/// Reusable scratch space for one system shape. The built-in solver
/// allocates during construction only. Matrices may have up to 1,000,000 entries.
pub struct Stepper<S = Newton> {
    solver: S,
    perturbed: Vec<f64>,
    differences: Vec<f64>,
    baseline: Vec<f64>,
    method: Method,
    channels: usize,
    drift: Vec<f64>,
    matrix: Vec<f64>,
    candidate: Vec<f64>,
    predictor: Vec<f64>,
}

impl Stepper {
    /// Allocate scratch space and validate model dimensions and interpretation.
    pub fn new(system: &impl SdeSystem, method: Method) -> Result<Self, Error> {
        Self::with_solver(system, method, Newton::default())
    }
}

impl<S: NonlinearSolver> Stepper<S> {
    /// Select a nonlinear solver. Explicit methods never invoke it.
    pub fn with_solver(
        system: &impl SdeSystem,
        method: Method,
        mut solver: S,
    ) -> Result<Self, Error> {
        let n = system.dimension();
        let channels = system.noise_dimension();
        let entries = system.diffusion_layout().entries(n, channels)?;
        check_method(system, method)?;
        let implicit_size = if method == Method::DriftImplicitEulerMaruyama {
            solver.prepare(n)?;
            n
        } else {
            0
        };
        Ok(Self {
            solver,
            perturbed: vec![0.0; implicit_size],
            differences: vec![0.0; implicit_size],
            baseline: vec![0.0; implicit_size],
            method,
            channels,
            drift: vec![0.0; n],
            matrix: vec![0.0; entries],
            candidate: vec![0.0; n],
            predictor: if channels > 0 && method == Method::EulerHeun {
                vec![0.0; n]
            } else {
                Vec::new()
            },
        })
    }

    /// Advance from t to t+h. Supply one Wiener increment per channel,
    /// already scaled to variance h. For zero channels, supply an empty slice
    /// to take a deterministic step. Errors leave the state untouched.
    ///
    /// Euler-Heun predicts Y = X + G(t,X) ΔW, then uses the average of
    /// G(t,X) and G(t+h,Y) for the noise term. Explicit methods use f(t,X) h.
    /// Drift-implicit Euler-Maruyama solves Y = X + G(t,X) ΔW + h f(t+h,Y).
    pub fn step(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        state: &mut [f64],
        h: f64,
        increments: &[f64],
    ) -> Result<(), Error> {
        check_step_size(h)?;
        let end = t + h;
        if !t.is_finite() || !end.is_finite() || end <= t {
            return Err(Error::InvalidConfig(
                "step must advance time to a finite value".into(),
            ));
        }
        check_method(system, self.method)?;
        if state.len() != self.drift.len()
            || system.dimension() != state.len()
            || increments.len() != self.channels
            || system.noise_dimension() != self.channels
        {
            return Err(Error::InvalidConfig(
                "state or noise dimensions do not match stepper".into(),
            ));
        }
        let layout = system.diffusion_layout();
        if layout.entries(state.len(), self.channels)? != self.matrix.len() {
            return Err(Error::InvalidConfig(
                "diffusion storage size changed".into(),
            ));
        }
        check_finite(state, "state")?;
        check_finite(increments, "increments")?;

        let implicit = self.method == Method::DriftImplicitEulerMaruyama;
        if implicit {
            self.candidate.copy_from_slice(state);
        } else {
            self.drift.fill(f64::NAN);
            system.drift(t, state, &mut self.drift)?;
            check_finite(&self.drift, "drift")?;
            for ((value, x), f) in self.candidate.iter_mut().zip(state.iter()).zip(&self.drift) {
                *value = x + h * f;
            }
        }
        if self.channels != 0 {
            evaluate_diffusion(system, t, state, &mut self.matrix)?;
            for i in 0..state.len() {
                let noise = layout.apply(i, &self.matrix, increments);
                self.candidate[i] += match self.method {
                    Method::EulerMaruyama | Method::DriftImplicitEulerMaruyama => noise,
                    Method::EulerHeun => {
                        self.predictor[i] = state[i] + noise;
                        0.5 * noise
                    }
                };
            }
            if self.method == Method::EulerHeun {
                check_finite(&self.predictor, "predictor")?;
                evaluate_diffusion(system, end, &self.predictor, &mut self.matrix)?;
                for (i, value) in self.candidate.iter_mut().enumerate() {
                    *value += 0.5 * layout.apply(i, &self.matrix, increments);
                }
            }
        }
        if implicit {
            check_finite(&self.candidate, "implicit right-hand side")?;
            self.drift.copy_from_slice(&self.candidate);
            let mut equation = ImplicitEquation {
                system,
                end,
                h,
                rhs: &self.drift,
                perturbed: &mut self.perturbed,
                differences: &mut self.differences,
                baseline: &mut self.baseline,
            };
            self.solver.solve(&mut equation, &mut self.candidate)?;
        }
        check_finite(&self.candidate, "updated state")?;
        state.copy_from_slice(&self.candidate);
        Ok(())
    }
}

fn check_method(system: &impl SdeSystem, method: Method) -> Result<(), Error> {
    if system.interpretation() != method.interpretation() {
        return Err(Error::InvalidConfig(format!(
            "{method:?} requires {:?} interpretation",
            method.interpretation()
        )));
    }
    Ok(())
}

fn evaluate_diffusion(
    system: &impl SdeSystem,
    t: f64,
    state: &[f64],
    matrix: &mut [f64],
) -> Result<(), Error> {
    matrix.fill(f64::NAN);
    system.diffusion(t, state, matrix)?;
    check_finite(matrix, "diffusion")
}
