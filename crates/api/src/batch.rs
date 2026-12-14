use sde_core::{Error, Method, NonlinearSolver, SdeSystem};
use sde_spatial::{BatchStepper, Coordinates};
use serde::{Deserialize, Serialize};

use crate::{
    CONTRACT, ModelInfo, ModelSpec, NonlinearBackend, System, build, check_stability,
    nonlinear_solver,
};

/// A fixed local model, element identity and volume layout prepared once per worker.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRequest {
    /// Local model shared by all elements.
    pub model: ModelSpec,
    /// Integration method matching the model interpretation.
    pub method: Method,
    /// Stable element IDs. JSON also accepts decimal strings to preserve all 64 bits.
    #[serde(deserialize_with = "element_ids")]
    pub element_ids: Vec<u64>,
    /// Positive volume ratios to the local model's reference volume.
    pub volumes: Vec<f64>,
    /// Explicit coordinate and volume-scaling contract.
    #[serde(default)]
    pub coordinates: Coordinates,
    /// Nonlinear solver for drift-implicit integration.
    #[serde(default)]
    pub nonlinear_solver: NonlinearBackend,
}

fn element_ids<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<u64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        Number(u64),
        Decimal(String),
    }
    Vec::<Id>::deserialize(deserializer)?
        .into_iter()
        .map(|id| match id {
            Id::Number(value) => Ok(value),
            Id::Decimal(value) => value.parse().map_err(serde::de::Error::custom),
        })
        .collect()
}

/// Shape and mathematical contract of a prepared packed batch.
#[derive(Debug, Serialize)]
pub struct BatchInfo {
    /// Binding contract identifier.
    pub contract: &'static str,
    /// Local state and Wiener channel ordering.
    pub model: ModelInfo,
    /// Number of elements.
    pub elements: usize,
    /// State values per element.
    pub states_per_element: usize,
    /// Independent increments per element.
    pub channels_per_element: usize,
    /// Total number of packed state values.
    pub state_len: usize,
    /// Total number of packed increment values.
    pub increment_len: usize,
    /// Integration method.
    pub method: Method,
    /// Coordinate and volume-scaling contract.
    pub coordinates: Coordinates,
    /// Nonlinear solver selected at preparation.
    pub nonlinear_solver: NonlinearBackend,
}

/// A reusable local system and solver operating on element-major caller buffers.
pub struct PreparedBatch {
    system: System,
    stepper: BatchStepper<Box<dyn NonlinearSolver>>,
    initial: Vec<f64>,
    volumes: Vec<f64>,
    spec: ModelSpec,
    info: BatchInfo,
}

impl PreparedBatch {
    /// Validate and prepare a fixed batch. No random numbers are drawn.
    pub fn new(request: BatchRequest) -> Result<Self, Error> {
        if matches!(
            request.model,
            ModelSpec::Sbml { .. } | ModelSpec::CompiledSbml { .. }
        ) && request.coordinates != Coordinates::Native
        {
            return Err(Error::InvalidConfig(
                "SBML already defines quantity and compartment semantics; use native coordinates"
                    .into(),
            ));
        }
        let (system, initial, model) = build(&request.model)?;
        let elements = request.element_ids.len();
        let state_len = elements
            .checked_mul(system.dimension())
            .ok_or_else(|| Error::InvalidConfig("batch state size overflow".into()))?;
        let increment_len = elements
            .checked_mul(system.noise_dimension())
            .ok_or_else(|| Error::InvalidConfig("batch increment size overflow".into()))?;
        if state_len > 1_000_000 || increment_len > 1_000_000 {
            return Err(Error::InvalidConfig(
                "binding batches support at most 1000000 values per buffer".into(),
            ));
        }
        let solver = nonlinear_solver(request.nonlinear_solver, request.method)?;
        let stepper = BatchStepper::with_solver(
            &system,
            request.method,
            &request.element_ids,
            &request.volumes,
            request.coordinates,
            solver,
        )?;
        if request.coordinates == Coordinates::Amount
            && request
                .volumes
                .iter()
                .any(|v| initial.iter().any(|x| !(x * v).is_finite()))
        {
            return Err(Error::InvalidConfig(
                "volume-scaled initial amount is not finite".into(),
            ));
        }
        let info = BatchInfo {
            contract: CONTRACT,
            states_per_element: system.dimension(),
            channels_per_element: system.noise_dimension(),
            model,
            elements,
            state_len,
            increment_len,
            method: request.method,
            coordinates: request.coordinates,
            nonlinear_solver: request.nonlinear_solver,
        };
        Ok(Self {
            system,
            stepper,
            initial,
            volumes: request.volumes,
            spec: request.model,
            info,
        })
    }

    /// Decode a binding request and prepare its reusable batch.
    pub fn from_json(input: &str) -> Result<Self, String> {
        Self::new(crate::decode(input)?).map_err(|error| error.to_string())
    }

    /// Shape, state names and selected numerical method.
    pub fn info(&self) -> &BatchInfo {
        &self.info
    }

    /// Construct packed initial states in the configured coordinate system.
    pub fn initial_states(&self) -> Vec<f64> {
        let mut states = Vec::with_capacity(self.info.state_len);
        for volume in &self.volumes {
            for value in &self.initial {
                states.push(if self.info.coordinates == Coordinates::Amount {
                    value * volume
                } else {
                    *value
                });
            }
        }
        states
    }

    /// Advance using supplied Wiener increments. Failure leaves every state unchanged.
    pub fn step(
        &mut self,
        time: f64,
        dt: f64,
        states: &mut [f64],
        increments: &[f64],
    ) -> Result<(), Error> {
        check_stability(&self.spec, dt, self.info.method)?;
        self.stepper
            .step(&self.system, time, states, dt, increments)
    }

    /// Advance with noise keyed by base seed, interval index and stable element ID.
    pub fn step_seeded(
        &mut self,
        time: f64,
        dt: f64,
        states: &mut [f64],
        seed: u64,
        step_index: u64,
    ) -> Result<(), Error> {
        check_stability(&self.spec, dt, self.info.method)?;
        self.stepper
            .step_seeded(&self.system, time, states, dt, seed, step_index)
    }
}
