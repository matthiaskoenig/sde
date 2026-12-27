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
        let steps = step_count(self.t_start, self.t_end, self.dt);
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

/// Steps of size `dt` from `start` to a later `end`, the last one shortened if needed.
fn step_count(start: f64, end: f64, dt: f64) -> f64 {
    // Avoid adding an extra tiny step for roundoff near an integer. The difference of the
    // times is off by a unit in the last place of the times, not of the difference, so the
    // tolerance of the ratio scales with their magnitude.
    let ratio = (end - start) / dt;
    let rounded = ratio.round();
    let tolerance = 4.0 * f64::EPSILON * start.abs().max(end.abs()) / dt;
    if start + rounded * dt == end || (ratio - rounded).abs() <= tolerance {
        rounded
    } else {
        ratio.ceil()
    }
    .max(1.0)
}

/// Settings for [`simulate_array`]. The default has no output times.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArrayOptions {
    /// Initial time.
    pub t_start: f64,
    /// Strictly increasing output times. The first may equal the initial time.
    pub times: Vec<f64>,
    /// Nominal positive integration step, independent of the output times.
    pub dt: f64,
    /// Number of independent paths.
    pub trajectories: usize,
    /// Index of the first path. Path `i` always uses noise stream `i` of the seed.
    pub first_trajectory: u64,
    /// Base seed shared by all trajectory streams.
    pub seed: u64,
    /// Method compatible with the model interpretation.
    pub method: Method,
}

impl Default for ArrayOptions {
    fn default() -> Self {
        Self {
            t_start: 0.0,
            times: Vec::new(),
            dt: 0.01,
            trajectories: 32,
            first_trajectory: 0,
            seed: 42,
            method: Method::EulerMaruyama,
        }
    }
}

/// Start and size of every integration step, and the step count before each output.
struct Grid {
    steps: Vec<(f64, f64)>,
    outputs: Vec<usize>,
}

impl ArrayOptions {
    fn check_trajectories(&self) -> Result<(), Error> {
        if self.trajectories == 0
            || self
                .first_trajectory
                .checked_add(self.trajectories as u64 - 1)
                .is_none()
        {
            return Err(Error::InvalidConfig(
                "expected at least one trajectory with indices below 2^64".into(),
            ));
        }
        Ok(())
    }

    /// Values for one trajectory, and a check of the caller's buffer.
    fn stride(&self, variables: usize, out: &[f64]) -> Result<usize, Error> {
        self.check_trajectories()?;
        let stride = variables.saturating_mul(self.times.len());
        if stride == 0 {
            return Err(Error::InvalidConfig(
                "expected at least one variable and one output time".into(),
            ));
        }
        if self.trajectories.checked_mul(stride) != Some(out.len()) {
            return Err(Error::InvalidConfig(format!(
                "expected an output of {} trajectories x {variables} variables x {} times",
                self.trajectories,
                self.times.len()
            )));
        }
        Ok(stride)
    }

    fn grid(&self) -> Result<Grid, Error> {
        check_step_size(self.dt)?;
        if !self.t_start.is_finite() {
            return Err(Error::InvalidConfig("t_start must be finite".into()));
        }
        let mut steps = Vec::new();
        let mut outputs = Vec::with_capacity(self.times.len());
        let mut current = self.t_start;
        for (index, &target) in self.times.iter().enumerate() {
            if !target.is_finite() || target < current || (index > 0 && target == current) {
                return Err(Error::InvalidConfig(
                    "output times must be finite, strictly increasing and not before t_start"
                        .into(),
                ));
            }
            if target > current {
                let count = step_count(current, target, self.dt);
                if steps.len() as f64 + count > 999_999.0 {
                    return Err(Error::InvalidConfig("too many time steps".into()));
                }
                let (start, count) = (current, count as usize);
                for i in 1..=count {
                    let next = if i == count {
                        target
                    } else {
                        start + i as f64 * self.dt
                    };
                    if next <= current || next > target {
                        return Err(Error::InvalidConfig(
                            "dt is too small to advance the time grid".into(),
                        ));
                    }
                    steps.push((current, next - current));
                    current = next;
                }
            }
            outputs.push(steps.len());
        }
        Ok(Grid { steps, outputs })
    }
}

/// Simulate independent trajectories into a caller-owned array, at the output times only.
///
/// `out` has the C-order shape trajectories x variables x times. `variables`
/// selects state indices in output order. Each interval between consecutive
/// output times, starting at `t_start`, is integrated with steps of `dt` and a
/// shortened last step if needed. No ensemble statistics are computed.
///
/// Trajectory `i` draws from [`NoiseStream`] `i` of the seed alone. The request
/// `(seed, first_trajectory = a, trajectories = n)` therefore returns exactly
/// the trajectories `a..a + n` of the request `(seed, 0, a + n)`. An error leaves
/// `out` partially written. A grid may have up to 999,999 steps.
pub fn simulate_array(
    system: &impl SdeSystem,
    initial: &[f64],
    options: &ArrayOptions,
    variables: &[usize],
    solver: impl NonlinearSolver,
    out: &mut [f64],
) -> Result<(), Error> {
    let n = system.dimension();
    let m = system.noise_dimension();
    if initial.len() != n {
        return Err(Error::InvalidConfig(format!("expected {n} initial values")));
    }
    if let Some(variable) = variables.iter().find(|&&variable| variable >= n) {
        return Err(Error::InvalidConfig(format!(
            "variable index {variable} exceeds the {n} states"
        )));
    }
    let stride = options.stride(variables.len(), out)?;
    let grid = options.grid()?;
    check_finite(initial, "initial")?;
    let mut stepper = Stepper::with_solver(system, options.method, solver)?;
    let samples = options.times.len();
    let mut increments = vec![0.0; m];
    let mut state = vec![0.0; n];
    for (index, block) in out.chunks_exact_mut(stride).enumerate() {
        let id = options.first_trajectory + index as u64;
        let mut stream = (m > 0).then(|| NoiseStream::new(options.seed, id));
        state.copy_from_slice(initial);
        let mut done = 0;
        for (sample, &count) in grid.outputs.iter().enumerate() {
            for &(t, h) in &grid.steps[done..count] {
                if let Some(stream) = &mut stream {
                    stream.fill(h, &mut increments)?;
                }
                stepper.step(system, t, &mut state, h, &increments)?;
            }
            done = count;
            for (row, &variable) in variables.iter().enumerate() {
                block[row * samples + sample] = state[variable];
            }
        }
    }
    Ok(())
}

/// Split an array request into contiguous blocks of trajectories on scoped threads.
///
/// `block` receives the options and the part of `out` for one block. It creates
/// the system and solver of its thread and calls [`simulate_array`]. `variables`
/// is the number of selected states. The result does not depend on `threads`,
/// because every trajectory owns its noise stream. With one thread, `block` runs
/// on the calling thread. Of several failing blocks, the first one is reported.
pub fn simulate_array_parallel(
    options: &ArrayOptions,
    variables: usize,
    threads: usize,
    out: &mut [f64],
    block: impl Fn(&ArrayOptions, &mut [f64]) -> Result<(), Error> + Sync,
) -> Result<(), Error> {
    let stride = options.stride(variables, out)?;
    if threads == 0 {
        return Err(Error::InvalidConfig("expected at least one thread".into()));
    }
    let size = options
        .trajectories
        .div_ceil(threads.min(options.trajectories));
    if size == options.trajectories {
        return block(options, out);
    }
    let block = &block;
    std::thread::scope(|scope| {
        let workers: Vec<_> = out
            .chunks_mut(size * stride)
            .enumerate()
            .map(|(index, part)| {
                let options = ArrayOptions {
                    first_trajectory: options.first_trajectory + (index * size) as u64,
                    trajectories: part.len() / stride,
                    ..options.clone()
                };
                scope.spawn(move || block(&options, part))
            })
            .collect();
        let results: Vec<_> = workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect();
        results.into_iter().collect()
    })
}
