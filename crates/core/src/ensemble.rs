use crate::{
    Error, Method, Newton, NonlinearSolver, SdeSystem, Stepper, check_finite, check_step_size,
};
use rand::SeedableRng;
use rand_chacha::ChaCha12Rng;
use rand_distr::{Distribution, StandardNormal};
use serde::{Deserialize, Serialize};

/// A reproducible source of Wiener increments. Give each trajectory or
/// spatial element a unique stream ID so scheduling cannot change its noise.
///
/// ChaCha12 uses `seed_from_u64(seed)` and `set_stream(stream)`. Each channel
/// draws a `rand_distr::StandardNormal` in slice order. Reproduce runs with
/// the same dependency versions and target. Floating-point results may vary
/// between platforms.
pub struct NoiseStream(ChaCha12Rng);

impl NoiseStream {
    /// Start a stream at its first sample.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut rng = ChaCha12Rng::seed_from_u64(seed);
        rng.set_stream(stream);
        Self(rng)
    }

    /// Fill the provided slice with independent N(0, h) increments.
    pub fn fill(&mut self, h: f64, increments: &mut [f64]) -> Result<(), Error> {
        check_step_size(h)?;
        let scale = h.sqrt();
        for increment in increments {
            let z: f64 = StandardNormal.sample(&mut self.0);
            *increment = scale * z;
        }
        Ok(())
    }
}

/// Ensemble settings. The default simulates 32 Itô paths from 0 to 10.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationOptions {
    /// Initial time.
    pub t_start: f64,
    /// Final time, strictly greater than the initial time.
    pub t_end: f64,
    /// Nominal positive step size.
    pub dt: f64,
    /// Number of independent paths.
    pub trajectories: usize,
    /// Base seed shared by all trajectory streams.
    pub seed: u64,
    /// Method compatible with the model interpretation.
    pub method: Method,
}

impl Default for SimulationOptions {
    fn default() -> Self {
        Self {
            t_start: 0.0,
            t_end: 10.0,
            dt: 0.01,
            trajectories: 32,
            seed: 42,
            method: Method::EulerMaruyama,
        }
    }
}

/// Complete ensemble including initial conditions and per-time moments.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SimulationResult {
    /// Includes both t_start and t_end.
    pub times: Vec<f64>,
    /// Indexed by trajectory, time, then state variable.
    pub paths: Vec<Vec<Vec<f64>>>,
    /// Indexed by time, then state variable.
    pub mean: Vec<Vec<f64>>,
    /// Population variance indexed by time, then state variable.
    pub variance: Vec<Vec<f64>>,
}

/// Simulate independent trajectories with a shortened final step if needed.
///
/// Limits are 1,000,000 trajectory samples, 8,000,000 state values including
/// moments and 100,000,000 evaluated diffusion matrix entries per call.
pub fn simulate(
    system: &impl SdeSystem,
    initial: &[f64],
    options: &SimulationOptions,
) -> Result<SimulationResult, Error> {
    simulate_with_solver(system, initial, options, Newton::default())
}

/// Simulate an ensemble with a reusable nonlinear solver for implicit steps.
pub fn simulate_with_solver(
    system: &impl SdeSystem,
    initial: &[f64],
    options: &SimulationOptions,
    solver: impl NonlinearSolver,
) -> Result<SimulationResult, Error> {
    let n = system.dimension();
    let m = system.noise_dimension();
    if initial.len() != n {
        return Err(Error::InvalidConfig(format!("expected {n} initial values")));
    }
    let steps = options.validate(n, m, system.diffusion_layout().entries(n, m)?)?;
    check_finite(initial, "initial")?;
    let mut stepper = Stepper::with_solver(system, options.method, solver)?;
    let mut times = Vec::with_capacity(steps + 1);
    times.push(options.t_start);
    for i in 1..=steps {
        let next = if i == steps {
            options.t_end
        } else {
            options.t_start + i as f64 * options.dt
        };
        if next <= times[i - 1] || next > options.t_end {
            return Err(Error::InvalidConfig(
                "dt is too small to advance the time grid".into(),
            ));
        }
        times.push(next);
    }
    let mut paths = Vec::with_capacity(options.trajectories);
    let mut mean = vec![vec![0.0; n]; times.len()];
    let mut variance = vec![vec![0.0; n]; times.len()];
    let mut increments = vec![0.0; m];
    for id in 0..options.trajectories {
        let mut stream = (m > 0).then(|| NoiseStream::new(options.seed, id as u64));
        let mut state = initial.to_vec();
        let mut path = Vec::with_capacity(times.len());
        path.push(state.clone());
        for interval in times.windows(2) {
            let h = interval[1] - interval[0];
            if let Some(stream) = &mut stream {
                stream.fill(h, &mut increments)?;
            }
            stepper.step(system, interval[0], &mut state, h, &increments)?;
            path.push(state.clone());
        }

        // Welford's recurrence avoids cancellation for narrow distributions.
        for (i, sample) in path.iter().enumerate() {
            for (j, value) in sample.iter().enumerate() {
                let delta = value - mean[i][j];
                mean[i][j] += delta / (id + 1) as f64;
                variance[i][j] += delta * (value - mean[i][j]);
            }
        }
        paths.push(path);
    }
    for (mu, row) in mean.iter().zip(&mut variance) {
        check_finite(mu, "mean")?;
        check_finite(row, "variance")?;
        for value in row {
            *value /= options.trajectories as f64;
        }
    }
    Ok(SimulationResult {
        times,
        paths,
        mean,
        variance,
    })
}

impl SimulationOptions {
    fn validate(&self, n: usize, m: usize, entries: usize) -> Result<usize, Error> {
        check_step_size(self.dt)?;
        let duration = self.t_end - self.t_start;
        if !duration.is_finite() || duration <= 0.0 {
            return Err(Error::InvalidConfig(
                "time interval must be finite and increasing".into(),
            ));
        }
        if self.trajectories == 0 || self.trajectories > 500_000 {
            return Err(Error::InvalidConfig(
                "expected 1 to 500000 trajectories".into(),
            ));
        }
        // Avoid adding an extra tiny step for roundoff near an integer.
        let ratio = duration / self.dt;
        let rounded = ratio.round();
        let steps = if self.t_start + rounded * self.dt == self.t_end
            || (ratio - rounded).abs() <= 4.0 * f64::EPSILON * ratio
        {
            rounded
        } else {
            ratio.ceil()
        }
        .max(1.0);
        if steps > 999_999.0 {
            return Err(Error::InvalidConfig("too many time steps".into()));
        }
        let steps = steps as usize;
        let samples = steps + 1;
        let evaluations = match self.method {
            Method::EulerMaruyama | Method::DriftImplicitEulerMaruyama => 1,
            Method::EulerHeun => 2,
        };
        if samples.saturating_mul(self.trajectories) > 1_000_000
            || samples
                .saturating_mul(self.trajectories + 2)
                .saturating_mul(n)
                > 8_000_000
            || steps
                .saturating_mul(self.trajectories)
                .saturating_mul(entries.max(m))
                .saturating_mul(evaluations)
                > 100_000_000
        {
            return Err(Error::InvalidConfig(
                "simulation exceeds output or work limits".into(),
            ));
        }
        Ok(steps)
    }
}
