//! Fixed-step solvers for systems driven by independent Wiener processes.
//!
//! Use [`simulate`] for a seeded ensemble with statistics, [`simulate_array`] for
//! large samples at selected output times, or [`Stepper`] to interleave local
//! stochastic updates with transport and supply your own Wiener increments.

mod diffusion;
mod ensemble;
mod nonlinear;
mod stepper;

pub use diffusion::DiffusionLayout;
pub use ensemble::{
    ArrayOptions, NoiseStream, SimulationOptions, SimulationResult, simulate, simulate_array,
    simulate_array_parallel, simulate_with_solver,
};
pub use nonlinear::{ImplicitEquation, Newton, NonlinearSolver};
pub use stepper::Stepper;

use serde::{Deserialize, Serialize};
use std::fmt;

/// The stochastic integral used by the model.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpretation {
    /// Itô stochastic integral.
    Ito,
    /// Stratonovich stochastic integral.
    Stratonovich,
}

/// Each solver implements one interpretation. No drift conversion is applied.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Explicit Euler-Maruyama for Itô equations.
    #[default]
    EulerMaruyama,
    /// Backward Euler drift with explicit Itô diffusion.
    DriftImplicitEulerMaruyama,
    /// Euler drift and Heun diffusion correction for Stratonovich equations.
    EulerHeun,
}

impl Method {
    /// Required interpretation for this method.
    pub fn interpretation(self) -> Interpretation {
        match self {
            Self::EulerMaruyama | Self::DriftImplicitEulerMaruyama => Interpretation::Ito,
            Self::EulerHeun => Interpretation::Stratonovich,
        }
    }
}

/// Simulation, configuration or coefficient evaluation failure.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// A callback reported a model-specific error.
    Model(String),
    /// Dimensions, method or integration options are invalid.
    InvalidConfig(String),
    /// Inputs or computed values include NaN or infinity.
    NonFinite(String),
    /// The implicit drift equation could not be solved.
    Nonlinear(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(msg) => write!(f, "model error: {msg}"),
            Self::InvalidConfig(msg) => write!(f, "invalid configuration: {msg}"),
            Self::Nonlinear(msg) => write!(f, "nonlinear solve failed: {msg}"),
            Self::NonFinite(msg) => write!(f, "non-finite value in {msg}"),
        }
    }
}

impl std::error::Error for Error {}

/// A system dX = f(t, X) dt + G(t, X) dW with fixed dimensions.
/// Both callbacks must overwrite every entry of their output, including zeros.
pub trait SdeSystem {
    /// Number of state variables, n > 0.
    fn dimension(&self) -> usize;
    /// Number of independent Wiener processes, m. Set m = 0 for deterministic
    /// Euler steps with no random draws or diffusion callback.
    fn noise_dimension(&self) -> usize;
    /// Integral convention used to define these coefficients.
    fn interpretation(&self) -> Interpretation;
    /// Fill the n components of f.
    fn drift(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error>;
    /// Optionally fill the row-major n by n drift Jacobian and return true.
    /// Return false to request finite differences.
    fn drift_jacobian(&self, _t: f64, _state: &[f64], _out: &mut [f64]) -> Result<bool, Error> {
        Ok(false)
    }
    /// Storage for diffusion coefficients. Keep the structure fixed during a step.
    fn diffusion_layout(&self) -> DiffusionLayout<'_> {
        DiffusionLayout::Dense
    }
    /// Fill G in the specified layout. Dense entry i*m+j multiplies the
    /// increment of process j in equation i. For CSR, fill only stored entries.
    fn diffusion(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error>;
}

fn check_finite(values: &[f64], name: &str) -> Result<(), Error> {
    if let Some(i) = values.iter().position(|v| !v.is_finite()) {
        return Err(Error::NonFinite(format!("{name}[{i}]")));
    }
    Ok(())
}

fn check_step_size(h: f64) -> Result<(), Error> {
    if !h.is_finite() || h <= 0.0 {
        return Err(Error::InvalidConfig(
            "step size must be finite and positive".into(),
        ));
    }
    Ok(())
}
