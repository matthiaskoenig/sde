//! Transactional local SDE steps on packed spatial elements.
//!
//! Prepare one batch per worker and reuse it with the same model and element
//! ordering. The host owns transport, time, state, and interval numbering.

use sde_core::{Error, Method, Newton, NoiseStream, NonlinearSolver, SdeSystem, Stepper};
use serde::{Deserialize, Serialize};

/// Coordinate contract for a local model. Volume is a positive, dimensionless
/// ratio to its reference volume. Only scale density-dependent reaction models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Coordinates {
    /// Use coefficients and state exactly as supplied, ignoring volume.
    #[default]
    Native,
    /// Model and caller use concentrations. Multiply G by 1/sqrt(volume).
    Concentration,
    /// Same concentration model, caller stores amount = volume * concentration.
    Amount,
}

/// One fixed batch. The state and Wiener buffers are element-major, contiguous
/// within each element in model order. All elements share the same local model.
pub struct BatchStepper<S = Newton> {
    local: Stepper<S>,
    ids: Vec<u64>,
    volumes: Vec<f64>,
    coordinates: Coordinates,
    width: usize,
    staged: Vec<f64>,
    noise: Vec<f64>,
}

enum Driver<'a> {
    Supplied(&'a [f64]),
    Seeded(u64),
}

impl BatchStepper {
    /// Prepare a nonempty batch with distinct persistent IDs and a positive
    /// finite volume per element. Use unit volumes for native coefficients.
    pub fn new(
        system: &impl SdeSystem,
        method: Method,
        ids: &[u64],
        volumes: &[f64],
        coordinates: Coordinates,
    ) -> Result<Self, Error> {
        Self::with_solver(system, method, ids, volumes, coordinates, Newton::default())
    }
}

impl<S: NonlinearSolver> BatchStepper<S> {
    /// Prepare a batch with a custom nonlinear solver for implicit drift.
    pub fn with_solver(
        system: &impl SdeSystem,
        method: Method,
        ids: &[u64],
        volumes: &[f64],
        coordinates: Coordinates,
        solver: S,
    ) -> Result<Self, Error> {
        let width = system.dimension();
        let channels = system.noise_dimension();
        if ids.is_empty() || ids.len().saturating_mul(width.max(channels).max(1)) > 16_000_000 {
            return Err(Error::InvalidConfig(
                "expected a nonempty batch with at most 16000000 entries per buffer".into(),
            ));
        }
        if ids.len() != volumes.len() || volumes.iter().any(|v| !v.is_finite() || *v <= 0.) {
            return Err(Error::InvalidConfig(
                "expected one finite positive volume per element".into(),
            ));
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::InvalidConfig("duplicate element ID".into()));
        }
        drop(sorted);
        Ok(Self {
            local: Stepper::with_solver(system, method, solver)?,
            ids: ids.to_vec(),
            volumes: volumes.to_vec(),
            coordinates,
            width,
            staged: vec![0.; ids.len() * width],
            noise: vec![0.; channels],
        })
    }

    /// Advance all elements or leave the entire caller state unchanged. Supply
    /// one increment of variance h per element and independent model channel.
    pub fn step(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        state: &mut [f64],
        h: f64,
        increments: &[f64],
    ) -> Result<(), Error> {
        self.packed(system, t, state, h, Driver::Supplied(increments))
    }

    /// Draw increments keyed by seed, global step index and persistent ID.
    /// The caller advances the index only on commit. Replaying a step consumes
    /// no hidden generator state and is independent of chunking or ordering.
    pub fn step_seeded(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        state: &mut [f64],
        h: f64,
        seed: u64,
        step_index: u64,
    ) -> Result<(), Error> {
        self.packed(
            system,
            t,
            state,
            h,
            Driver::Seeded(interval_seed(seed, step_index)),
        )
    }

    fn packed(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        state: &mut [f64],
        h: f64,
        driver: Driver<'_>,
    ) -> Result<(), Error> {
        if state.len() != self.staged.len() {
            return Err(Error::InvalidConfig("incorrect packed state length".into()));
        }
        self.staged.copy_from_slice(state);
        self.advance(system, t, h, driver)?;
        state.copy_from_slice(&self.staged);
        Ok(())
    }

    /// Advance the free tissue prefix of Voxstrata CPU Transport::state lanes
    /// in model order, preserving graph nodes. Prepare with PhasePlan tissue
    /// cells in order and the matching global voxel IDs. All lanes must share
    /// a phase, storage, and units (mM). Negative values fail atomically, as
    /// required by Transport::set_state. The caller commits lanes to Transport.
    pub fn step_voxstrata(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        lanes: &mut [Vec<f64>],
        h: f64,
        seed: u64,
        step_index: u64,
    ) -> Result<(), Error> {
        if self.coordinates == Coordinates::Amount || lanes.len() != self.width {
            return Err(Error::InvalidConfig(
                "expected one concentration lane per state".into(),
            ));
        }
        let cells = lanes[0].len();
        if cells < self.ids.len() || lanes.iter().any(|lane| lane.len() != cells) {
            return Err(Error::InvalidConfig(
                "incorrect transport lane lengths".into(),
            ));
        }
        for lane in lanes.iter() {
            check_concentrations(lane)?;
        }
        for (i, row) in self.staged.chunks_exact_mut(self.width).enumerate() {
            for (value, lane) in row.iter_mut().zip(lanes.iter()) {
                *value = lane[i];
            }
        }
        self.advance(
            system,
            t,
            h,
            Driver::Seeded(interval_seed(seed, step_index)),
        )?;
        check_concentrations(&self.staged)?;
        for (i, row) in self.staged.chunks_exact(self.width).enumerate() {
            for (value, lane) in row.iter().zip(lanes.iter_mut()) {
                lane[i] = *value;
            }
        }
        Ok(())
    }

    fn advance(
        &mut self,
        system: &impl SdeSystem,
        t: f64,
        h: f64,
        driver: Driver<'_>,
    ) -> Result<(), Error> {
        let m = self.noise.len();
        if let Driver::Supplied(dw) = driver
            && dw.len() != self.ids.len() * m
        {
            return Err(Error::InvalidConfig(
                "incorrect packed increment length".into(),
            ));
        }
        for (i, state) in self.staged.chunks_exact_mut(self.width).enumerate() {
            let v = self.volumes[i];
            if m > 0 {
                match driver {
                    Driver::Supplied(dw) => self.noise.copy_from_slice(&dw[i * m..(i + 1) * m]),
                    Driver::Seeded(key) => {
                        NoiseStream::new(key, self.ids[i]).fill(h, &mut self.noise)?
                    }
                }
                // Scale the shared increment once for every channel, including
                // both Heun evaluations and all species using that channel.
                if self.coordinates != Coordinates::Native {
                    let scale = v.sqrt();
                    for dw in &mut self.noise {
                        *dw /= scale;
                    }
                }
            }
            if self.coordinates == Coordinates::Amount {
                for x in state.iter_mut() {
                    *x /= v;
                }
            }
            self.local
                .step(system, t, state, h, &self.noise)
                .map_err(|mut err| {
                    let (Error::Model(msg)
                    | Error::NonFinite(msg)
                    | Error::Nonlinear(msg)
                    | Error::InvalidConfig(msg)) = &mut err;
                    *msg = format!("element {}: {msg}", self.ids[i]);
                    err
                })?;
            if self.coordinates == Coordinates::Amount {
                for x in state {
                    *x *= v;
                    if !x.is_finite() {
                        return Err(Error::NonFinite(format!(
                            "amount for element {}",
                            self.ids[i]
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

fn check_concentrations(values: &[f64]) -> Result<(), Error> {
    if values.iter().any(|x| !x.is_finite() || *x < 0.) {
        return Err(Error::Model(
            "transport requires finite nonnegative concentrations".into(),
        ));
    }
    Ok(())
}

// SplitMix64 finalizer, a bijection on 64-bit words. Mix the step before
// combining it with the seed to separate nearby intervals and nearby seeds.
fn interval_seed(seed: u64, step: u64) -> u64 {
    let x = step.wrapping_mul(0x9e3779b97f4a7c15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    seed ^ (x ^ (x >> 31))
}
