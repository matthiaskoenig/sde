use crate::{Error, SdeSystem, check_finite};

/// The equation z - rhs - h f(t+h,z) = 0 for one step.
/// The right-hand side already contains the fixed stochastic increment.
pub struct ImplicitEquation<'a> {
    pub(crate) system: &'a dyn SdeSystem,
    pub(crate) end: f64,
    pub(crate) h: f64,
    pub(crate) rhs: &'a [f64],
    pub(crate) perturbed: &'a mut [f64],
    pub(crate) differences: &'a mut [f64],
    pub(crate) baseline: &'a mut [f64],
}

impl ImplicitEquation<'_> {
    /// Fixed x + G(t,x) ΔW.
    pub fn rhs(&self) -> &[f64] {
        self.rhs
    }

    /// Evaluate the residual at a trial state.
    pub fn residual(&self, z: &[f64], out: &mut [f64]) -> Result<(), Error> {
        if z.len() != self.rhs.len() || out.len() != z.len() {
            return Err(Error::InvalidConfig("incorrect residual dimensions".into()));
        }
        check_finite(z, "trial state")?;
        out.fill(f64::NAN);
        self.system.drift(self.end, z, out)?;
        check_finite(out, "drift")?;
        for ((r, x), b) in out.iter_mut().zip(z).zip(self.rhs) {
            *r = (x - b) - self.h * *r;
        }
        check_finite(out, "residual")
    }

    /// Fill the row-major residual Jacobian I - h J_f.
    /// Uses forward differences of the drift if the system omits J_f.
    pub fn jacobian(&mut self, z: &[f64], out: &mut [f64]) -> Result<(), Error> {
        let n = self.rhs.len();
        if z.len() != n || n.checked_mul(n) != Some(out.len()) {
            return Err(Error::InvalidConfig("incorrect Jacobian dimensions".into()));
        }
        check_finite(z, "trial state")?;
        out.fill(f64::NAN);
        if !self.system.drift_jacobian(self.end, z, out)? {
            self.baseline.fill(f64::NAN);
            self.system.drift(self.end, z, self.baseline)?;
            check_finite(self.baseline, "drift")?;
            self.perturbed.copy_from_slice(z);
            for (j, &x) in z.iter().enumerate() {
                let delta = f64::EPSILON.sqrt() * x.abs().max(1.0);
                self.perturbed[j] = if (x + delta).is_finite() {
                    x + delta
                } else {
                    x - delta
                };
                let step = self.perturbed[j] - x;
                self.differences.fill(f64::NAN);
                self.system
                    .drift(self.end, self.perturbed, self.differences)?;
                self.perturbed[j] = x;
                for (i, row) in out.chunks_exact_mut(n).enumerate() {
                    row[j] = (self.differences[i] - self.baseline[i]) / step;
                }
            }
        }
        for (i, row) in out.chunks_exact_mut(n).enumerate() {
            for value in row.iter_mut() {
                *value *= -self.h;
            }
            row[i] += 1.0;
        }
        check_finite(out, "residual Jacobian")
    }
}

/// A reusable implicit solver. Implementations must only report success
/// when the supplied candidate satisfies the equation to solver tolerance.
pub trait NonlinearSolver {
    /// Allocate work buffers for this state dimension.
    fn prepare(&mut self, dimension: usize) -> Result<(), Error>;
    /// Solve in place starting from the fixed right-hand side.
    fn solve(
        &mut self,
        equation: &mut ImplicitEquation<'_>,
        candidate: &mut [f64],
    ) -> Result<(), Error>;
}

impl<S: NonlinearSolver + ?Sized> NonlinearSolver for Box<S> {
    fn prepare(&mut self, dimension: usize) -> Result<(), Error> {
        (**self).prepare(dimension)
    }
    fn solve(
        &mut self,
        equation: &mut ImplicitEquation<'_>,
        candidate: &mut [f64],
    ) -> Result<(), Error> {
        (**self).solve(equation, candidate)
    }
}

/// Damped Newton iteration with partial pivoting and residual backtracking.
/// Stops when each |residual_i| <= 1e-10 max(1, |rhs_i|).
#[derive(Default)]
pub struct Newton {
    matrix: Vec<f64>,
    step: Vec<f64>,
    trial: Vec<f64>,
    residual: Vec<f64>,
}

fn norm(values: &[f64], rhs: &[f64]) -> f64 {
    values
        .iter()
        .zip(rhs)
        .map(|(r, b)| r.abs() / b.abs().max(1.0))
        .fold(0.0, f64::max)
}

impl NonlinearSolver for Newton {
    fn prepare(&mut self, n: usize) -> Result<(), Error> {
        if n == 0 || n > 1000 {
            return Err(Error::InvalidConfig(
                "dense Newton requires 1 to 1000 states".into(),
            ));
        }
        self.matrix.resize(n * n, 0.0);
        self.step.resize(n, 0.0);
        self.trial.resize(n, 0.0);
        self.residual.resize(n, 0.0);
        Ok(())
    }

    fn solve(&mut self, equation: &mut ImplicitEquation<'_>, z: &mut [f64]) -> Result<(), Error> {
        equation.residual(z, &mut self.residual)?;
        let mut current = norm(&self.residual, equation.rhs());
        for _ in 0..32 {
            if current <= 1e-10 {
                return Ok(());
            }
            equation.jacobian(z, &mut self.matrix)?;
            self.step.copy_from_slice(&self.residual);
            linear_solve(&mut self.matrix, &mut self.step)?;
            let mut damping = 1.0;
            loop {
                for ((trial, x), delta) in self.trial.iter_mut().zip(z.iter()).zip(&self.step) {
                    *trial = x - damping * delta;
                }
                equation.residual(&self.trial, &mut self.residual)?;
                let next = norm(&self.residual, equation.rhs());
                if next < current {
                    z.copy_from_slice(&self.trial);
                    current = next;
                    break;
                }
                damping *= 0.5;
                if damping < 1.0 / 65536.0 {
                    return Err(Error::Nonlinear("Newton line search failed".into()));
                }
            }
        }
        if current <= 1e-10 {
            Ok(())
        } else {
            Err(Error::Nonlinear("Newton iteration limit reached".into()))
        }
    }
}

// Gaussian elimination. Earlier columns are never referenced again after elimination.
fn linear_solve(a: &mut [f64], b: &mut [f64]) -> Result<(), Error> {
    let n = b.len();
    for i in 0..n {
        let mut pivot = i;
        for j in i + 1..n {
            if a[j * n + i].abs() > a[pivot * n + i].abs() {
                pivot = j;
            }
        }
        if a[pivot * n + i] == 0.0 {
            return Err(Error::Nonlinear("singular residual Jacobian".into()));
        }
        if pivot != i {
            b.swap(i, pivot);
            for k in i..n {
                a.swap(i * n + k, pivot * n + k);
            }
        }
        for j in i + 1..n {
            let multiplier = a[j * n + i] / a[i * n + i];
            for k in i + 1..n {
                a[j * n + k] -= multiplier * a[i * n + k];
            }
            b[j] -= multiplier * b[i];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..n {
            b[i] -= a[i * n + j] * b[j];
        }
        b[i] /= a[i * n + i];
    }
    check_finite(b, "Newton correction")
}
