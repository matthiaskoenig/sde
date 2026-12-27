//! Shared, versioned requests for the standalone SDE bindings.

use sde_core::{
    ArrayOptions, DiffusionLayout, Error, Interpretation, Method, Newton, NonlinearSolver,
    SdeSystem, SimulationOptions, SimulationResult, Stepper,
};
use sde_sbml::SbmlSystem;
use serde::{Deserialize, Serialize};

/// Binding contract version. Incompatible request or result changes require a new version.
pub const CONTRACT: &str = "sde/1";

mod batch;
pub use batch::{BatchInfo, BatchRequest, PreparedBatch};

/// Nonlinear backend used by drift-implicit methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NonlinearBackend {
    /// Portable damped Newton method, also available in WebAssembly.
    #[default]
    Rust,
    /// Native SUNDIALS KINSOL, available when built with the `sundials` feature.
    Sundials,
}

fn nonlinear_solver(
    backend: NonlinearBackend,
    method: Method,
) -> Result<Box<dyn NonlinearSolver>, Error> {
    if backend != NonlinearBackend::Rust && method != Method::DriftImplicitEulerMaruyama {
        return Err(Error::InvalidConfig(
            "nonlinear_solver applies only to drift_implicit_euler_maruyama".into(),
        ));
    }
    match backend {
        NonlinearBackend::Rust => Ok(Box::new(Newton::default())),
        NonlinearBackend::Sundials => {
            #[cfg(feature = "sundials")]
            {
                Ok(Box::new(sde_sundials::Kinsol::default()))
            }
            #[cfg(not(feature = "sundials"))]
            {
                Err(Error::InvalidConfig(
                    "SUNDIALS backend is unavailable in this build; enable the sundials feature"
                        .into(),
                ))
            }
        }
    }
}

/// A built-in example or an annotated SBML document.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModelSpec {
    /// Mean-reverting Itô process, `dx=(mu-x)/tau dt + sigma dW`.
    OrnsteinUhlenbeck {
        /// Long-term mean.
        mu: f64,
        /// Positive relaxation time.
        tau: f64,
        /// Nonnegative noise coefficient.
        sigma: f64,
        /// Initial state.
        initial: f64,
    },
    /// Itô geometric Brownian motion, `dx=mu*x dt + sigma*x dW`.
    GeometricBrownian {
        /// Drift rate.
        mu: f64,
        /// Nonnegative noise coefficient.
        sigma: f64,
        /// Initial state.
        initial: f64,
    },
    /// Conservative `A -> B` transfer with a single shared noise channel.
    Transfer {
        /// Nonnegative transfer rate.
        rate: f64,
        /// Nonnegative additive reaction noise coefficient.
        sigma: f64,
        /// Initial amount of A.
        initial_a: f64,
        /// Initial amount of B.
        initial_b: f64,
    },
    /// One-dimensional no-flux lattice with local OU kinetics and independent local noise.
    Spatial {
        /// Initial values in element order. Between 2 and 128 elements are supported.
        initial: Vec<f64>,
        /// Nonnegative nearest-neighbor exchange rate, without a spatial length factor.
        transport: f64,
        /// Local long-term mean.
        mu: f64,
        /// Positive local relaxation time.
        tau: f64,
        /// Nonnegative local noise coefficient.
        sigma: f64,
    },
    /// Trusted SBML compiled to native code with the optional sbmlsim-core backend.
    CompiledSbml {
        /// Complete annotated SBML document.
        xml: String,
        /// Private directory for compiled shared libraries.
        cache_directory: String,
        /// Compile the explicit deterministic Core rates instead of stochastic terms.
        #[serde(default)]
        ode: bool,
    },
    /// SBML Level 3 XML with experimental stochastic annotations.
    Sbml {
        /// The complete document, limited to 1 MiB by the reader.
        xml: String,
    },
}

/// An ensemble simulation request shared by Python and JavaScript.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SimulationRequest {
    /// Mathematical model and its parameters.
    pub model: ModelSpec,
    /// Numerical and sampling options. Omitted values use the documented defaults.
    #[serde(default)]
    pub options: SimulationOptions,
    /// Nonlinear solver for drift-implicit integration.
    #[serde(default)]
    pub nonlinear_solver: NonlinearBackend,
}

/// Model identity and the layouts of the result state and noise arrays.
#[derive(Debug, Serialize)]
pub struct ModelInfo {
    /// Model identifier.
    pub id: String,
    /// State identifiers in result order.
    pub state_ids: Vec<String>,
    /// Independent Wiener channel identifiers in increment order.
    pub noise_ids: Vec<String>,
    /// Mathematical interpretation of the model.
    pub interpretation: Interpretation,
}

/// An ensemble result together with its binding contract and model layout.
#[derive(Debug, Serialize)]
pub struct SimulationResponse {
    /// Binding contract identifier.
    pub contract: &'static str,
    /// Model state and noise metadata.
    pub model: ModelInfo,
    /// Time points, sample paths, ensemble means, and population variances.
    #[serde(flatten)]
    pub result: SimulationResult,
}

/// A request for sample paths as one array, shared by the native bindings.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArrayRequest {
    /// Mathematical model and its parameters.
    pub model: ModelSpec,
    /// Output times, integration step, trajectory range, seed and method.
    #[serde(default)]
    pub options: ArrayOptions,
    /// State identifiers in output order. All states in model order if omitted.
    #[serde(default)]
    pub variables: Option<Vec<String>>,
    /// Nonlinear solver for drift-implicit integration.
    #[serde(default)]
    pub nonlinear_solver: NonlinearBackend,
    /// Worker threads. All available cores if omitted. Results do not depend on it.
    #[serde(default)]
    pub threads: Option<usize>,
}

/// Layout of a filled sample array.
#[derive(Debug, Serialize)]
pub struct ArrayInfo {
    /// Binding contract identifier.
    pub contract: &'static str,
    /// Model state and noise metadata.
    pub model: ModelInfo,
    /// State identifiers along the second axis.
    pub variables: Vec<String>,
    /// Trajectories, variables and output times, in C order.
    pub shape: [usize; 3],
}

/// One externally orchestrated local step, suitable for transport/reaction splitting.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StepRequest {
    /// Local mathematical model.
    pub model: ModelSpec,
    /// Numerical method matching the model interpretation.
    pub method: Method,
    /// Start time.
    pub time: f64,
    /// Caller-owned state values in model order.
    pub state: Vec<f64>,
    /// Positive step interval.
    pub dt: f64,
    /// Wiener increments, not standard normal draws, in channel order.
    pub increments: Vec<f64>,
    /// Nonlinear solver for drift-implicit integration.
    #[serde(default)]
    pub nonlinear_solver: NonlinearBackend,
}

/// State returned from one successful externally orchestrated step.
#[derive(Debug, Serialize)]
pub struct StepResponse {
    /// Binding contract identifier.
    pub contract: &'static str,
    /// End time.
    pub time: f64,
    /// Updated state values in model order.
    pub state: Vec<f64>,
}

enum System {
    Example(ModelSpec),
    Sbml(Box<dyn SdeSystem + Send>),
}

fn finite(values: &[f64]) -> Result<(), Error> {
    if values.iter().any(|value| !value.is_finite()) {
        Err(Error::Model(
            "model parameters and initial values must be finite".into(),
        ))
    } else {
        Ok(())
    }
}

fn positive(value: f64, name: &str) -> Result<(), Error> {
    if value <= 0.0 {
        Err(Error::Model(format!("{name} must be positive")))
    } else {
        Ok(())
    }
}

fn nonnegative(value: f64, name: &str) -> Result<(), Error> {
    if value < 0.0 {
        Err(Error::Model(format!("{name} must be nonnegative")))
    } else {
        Ok(())
    }
}

fn build(spec: &ModelSpec) -> Result<(System, Vec<f64>, ModelInfo), Error> {
    let (id, initial, state_ids, noise_ids) = match spec {
        ModelSpec::OrnsteinUhlenbeck {
            mu,
            tau,
            sigma,
            initial,
        } => {
            finite(&[*mu, *tau, *sigma, *initial])?;
            positive(*tau, "tau")?;
            nonnegative(*sigma, "sigma")?;
            (
                "ornstein_uhlenbeck",
                vec![*initial],
                vec!["x".to_owned()],
                vec!["local:x".to_owned()],
            )
        }
        ModelSpec::GeometricBrownian { mu, sigma, initial } => {
            finite(&[*mu, *sigma, *initial])?;
            nonnegative(*sigma, "sigma")?;
            (
                "geometric_brownian",
                vec![*initial],
                vec!["x".to_owned()],
                vec!["local:x".to_owned()],
            )
        }
        ModelSpec::Transfer {
            rate,
            sigma,
            initial_a,
            initial_b,
        } => {
            finite(&[*rate, *sigma, *initial_a, *initial_b])?;
            nonnegative(*rate, "rate")?;
            nonnegative(*sigma, "sigma")?;
            (
                "conserved_transfer",
                vec![*initial_a, *initial_b],
                vec!["A".to_owned(), "B".to_owned()],
                vec!["reaction:transfer".to_owned()],
            )
        }
        ModelSpec::Spatial {
            initial,
            transport,
            mu,
            tau,
            sigma,
        } => {
            finite(initial)?;
            finite(&[*transport, *mu, *tau, *sigma])?;
            positive(*tau, "tau")?;
            nonnegative(*transport, "transport")?;
            nonnegative(*sigma, "sigma")?;
            if !(2..=128).contains(&initial.len()) {
                return Err(Error::Model(
                    "spatial example requires between 2 and 128 elements".into(),
                ));
            }
            (
                "spatial_lattice",
                initial.clone(),
                (0..initial.len()).map(|i| format!("element_{i}")).collect(),
                (0..initial.len()).map(|i| format!("local:{i}")).collect(),
            )
        }
        ModelSpec::CompiledSbml {
            xml,
            cache_directory,
            ode,
        } => return build_compiled(xml, cache_directory, *ode),
        ModelSpec::Sbml { xml } => {
            let system = SbmlSystem::from_xml(xml)?;
            let info = ModelInfo {
                id: system.id.clone(),
                state_ids: system.state_ids.clone(),
                noise_ids: system.noise_ids.clone(),
                interpretation: system.interpretation(),
            };
            let initial = system.initial.clone();
            return Ok((System::Sbml(Box::new(system)), initial, info));
        }
    };
    let info = ModelInfo {
        id: id.into(),
        state_ids,
        noise_ids,
        interpretation: Interpretation::Ito,
    };
    Ok((System::Example(spec.clone()), initial, info))
}

#[cfg(all(feature = "compiled-sbml", not(target_arch = "wasm32")))]
fn build_compiled(
    xml: &str,
    cache_directory: &str,
    ode: bool,
) -> Result<(System, Vec<f64>, ModelInfo), Error> {
    use sde_sbmlsim::{BuildOptions, CompiledSystem};
    if cache_directory.trim().is_empty() {
        return Err(Error::InvalidConfig(
            "compiled_sbml requires a private cache directory".into(),
        ));
    }
    let options = BuildOptions::with_cache_directory(cache_directory.into());
    let system = if ode {
        CompiledSystem::compile_ode(xml, &options)?
    } else {
        CompiledSystem::compile(xml, &options)?
    };
    let info = ModelInfo {
        id: system.id().to_owned(),
        state_ids: system.state_ids().to_vec(),
        noise_ids: system.noise_ids().to_vec(),
        interpretation: system.interpretation(),
    };
    let initial = system.initial().to_vec();
    Ok((System::Sbml(Box::new(system)), initial, info))
}

#[cfg(not(all(feature = "compiled-sbml", not(target_arch = "wasm32"))))]
fn build_compiled(_: &str, _: &str, _: bool) -> Result<(System, Vec<f64>, ModelInfo), Error> {
    Err(Error::InvalidConfig(
        "compiled_sbml requires a native build with the compiled-sbml feature".into(),
    ))
}

impl SdeSystem for System {
    fn diffusion_layout(&self) -> DiffusionLayout<'_> {
        match self {
            Self::Sbml(system) => system.diffusion_layout(),
            Self::Example(_) => DiffusionLayout::Dense,
        }
    }

    fn dimension(&self) -> usize {
        match self {
            Self::Sbml(system) => system.dimension(),
            Self::Example(ModelSpec::Transfer { .. }) => 2,
            Self::Example(ModelSpec::Spatial { initial, .. }) => initial.len(),
            Self::Example(_) => 1,
        }
    }
    fn noise_dimension(&self) -> usize {
        match self {
            Self::Sbml(system) => system.noise_dimension(),
            Self::Example(ModelSpec::Spatial { initial, .. }) => initial.len(),
            Self::Example(_) => 1,
        }
    }
    fn interpretation(&self) -> Interpretation {
        match self {
            Self::Sbml(system) => system.interpretation(),
            Self::Example(_) => Interpretation::Ito,
        }
    }
    fn drift(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        match self {
            Self::Sbml(system) => return system.drift(t, state, out),
            Self::Example(ModelSpec::OrnsteinUhlenbeck { mu, tau, .. }) => {
                out[0] = (mu - state[0]) / tau
            }
            Self::Example(ModelSpec::GeometricBrownian { mu, .. }) => out[0] = mu * state[0],
            Self::Example(ModelSpec::Transfer { rate, .. }) => {
                let transfer = rate * state[0];
                out[0] = -transfer;
                out[1] = transfer;
            }
            Self::Example(ModelSpec::Spatial {
                transport, mu, tau, ..
            }) => {
                for i in 0..state.len() {
                    let mut exchange = 0.0;
                    if i > 0 {
                        exchange += state[i - 1] - state[i];
                    }
                    if i + 1 < state.len() {
                        exchange += state[i + 1] - state[i];
                    }
                    out[i] = (mu - state[i]) / tau + transport * exchange;
                }
            }
            Self::Example(ModelSpec::Sbml { .. } | ModelSpec::CompiledSbml { .. }) => {
                unreachable!()
            }
        }
        Ok(())
    }
    fn diffusion(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.fill(0.0);
        match self {
            Self::Sbml(system) => return system.diffusion(t, state, out),
            Self::Example(ModelSpec::OrnsteinUhlenbeck { sigma, .. }) => out[0] = *sigma,
            Self::Example(ModelSpec::GeometricBrownian { sigma, .. }) => out[0] = sigma * state[0],
            Self::Example(ModelSpec::Transfer { sigma, .. }) => {
                out[0] = -sigma;
                out[1] = *sigma;
            }
            Self::Example(ModelSpec::Spatial { sigma, .. }) => {
                for i in 0..state.len() {
                    out[i * state.len() + i] = *sigma;
                }
            }
            Self::Example(ModelSpec::Sbml { .. } | ModelSpec::CompiledSbml { .. }) => {
                unreachable!()
            }
        }
        Ok(())
    }

    fn drift_jacobian(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<bool, Error> {
        out.fill(0.0);
        match self {
            Self::Sbml(system) => return system.drift_jacobian(t, state, out),
            Self::Example(ModelSpec::OrnsteinUhlenbeck { tau, .. }) => out[0] = -1.0 / tau,
            Self::Example(ModelSpec::GeometricBrownian { mu, .. }) => out[0] = *mu,
            Self::Example(ModelSpec::Transfer { rate, .. }) => {
                out[0] = -rate;
                out[2] = *rate;
            }
            Self::Example(ModelSpec::Spatial { transport, tau, .. }) => {
                let n = state.len();
                for i in 0..n {
                    let mut diagonal = -1.0 / tau;
                    if i > 0 {
                        out[i * n + i - 1] = *transport;
                        diagonal -= transport;
                    }
                    if i + 1 < n {
                        out[i * n + i + 1] = *transport;
                        diagonal -= transport;
                    }
                    out[i * n + i] = diagonal;
                }
            }
            Self::Example(ModelSpec::Sbml { .. } | ModelSpec::CompiledSbml { .. }) => {
                unreachable!()
            }
        }
        Ok(true)
    }
}

/// Simulate an ensemble using the shared request contract.
pub fn simulate(request: &SimulationRequest) -> Result<SimulationResponse, Error> {
    let (system, initial, info) = build(&request.model)?;
    check_stability(&request.model, request.options.dt, request.options.method)?;
    let solver = nonlinear_solver(request.nonlinear_solver, request.options.method)?;
    let result = sde_core::simulate_with_solver(&system, &initial, &request.options, solver)?;
    Ok(SimulationResponse {
        contract: CONTRACT,
        model: info,
        result,
    })
}

/// Read the state and noise layout of a model without simulating it.
pub fn model_info(model: &ModelSpec) -> Result<ModelInfo, Error> {
    Ok(build(model)?.2)
}

/// Simulate sample paths into `out` in the C-order shape trajectories x variables x times.
///
/// See [`sde_core::simulate_array`] for the time grid and the trajectory streams.
/// The array does not depend on the thread count or on how a range of
/// trajectories is split over requests. An error leaves `out` partially written.
pub fn simulate_array(request: &ArrayRequest, out: &mut [f64]) -> Result<ArrayInfo, Error> {
    let (system, initial, info) = build(&request.model)?;
    let options = &request.options;
    check_stability(&request.model, options.dt, options.method)?;
    nonlinear_solver(request.nonlinear_solver, options.method)?;
    let variables = request
        .variables
        .as_ref()
        .unwrap_or(&info.state_ids)
        .clone();
    let indices = variables
        .iter()
        .map(|variable| {
            info.state_ids
                .iter()
                .position(|id| id == variable)
                .ok_or_else(|| {
                    Error::InvalidConfig(format!(
                        "unknown variable {variable:?}; the states are {:?}",
                        info.state_ids
                    ))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let threads = match request.threads {
        Some(threads) => threads,
        None => std::thread::available_parallelism().map_or(1, usize::from),
    };
    // The first worker takes the validated system. Others build their own,
    // since a system keeps scratch space which threads cannot share.
    let built = std::sync::Mutex::new(Some((system, initial)));
    sde_core::simulate_array_parallel(options, indices.len(), threads, out, |part, block| {
        let taken = built.lock().ok().and_then(|mut slot| slot.take());
        let (system, initial) = match taken {
            Some(pair) => pair,
            None => {
                let (system, initial, _) = build(&request.model)?;
                (system, initial)
            }
        };
        let solver = nonlinear_solver(request.nonlinear_solver, part.method)?;
        sde_core::simulate_array(&system, &initial, part, &indices, solver, block)
    })?;
    Ok(ArrayInfo {
        contract: CONTRACT,
        model: info,
        shape: [options.trajectories, variables.len(), options.times.len()],
        variables,
    })
}

/// Apply one caller-driven step without drawing random numbers or owning transport state.
pub fn step(request: &StepRequest) -> Result<StepResponse, Error> {
    let (system, _, _) = build(&request.model)?;
    check_stability(&request.model, request.dt, request.method)?;
    let mut state = request.state.clone();
    let solver = nonlinear_solver(request.nonlinear_solver, request.method)?;
    let mut stepper = Stepper::with_solver(&system, request.method, solver)?;
    stepper.step(
        &system,
        request.time,
        &mut state,
        request.dt,
        &request.increments,
    )?;
    Ok(StepResponse {
        contract: CONTRACT,
        time: request.time + request.dt,
        state,
    })
}

fn check_stability(model: &ModelSpec, dt: f64, method: Method) -> Result<(), Error> {
    if let ModelSpec::Spatial { transport, tau, .. } = model
        && method != Method::DriftImplicitEulerMaruyama
        && dt * (1.0 / tau + 4.0 * transport) >= 2.0
    {
        return Err(Error::InvalidConfig(
            "dt exceeds the explicit stability bound for the spatial example; reduce dt".into(),
        ));
    }
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned>(input: &str) -> Result<T, String> {
    if input.len() > 2_097_152 {
        return Err("JSON input exceeds 2 MiB".into());
    }
    serde_json::from_str(input).map_err(|error| format!("invalid simulation request: {error}"))
}

/// Decode and execute an ensemble request, returning its JSON response.
pub fn simulate_json(input: &str) -> Result<String, String> {
    let response = simulate(&decode(input)?).map_err(|error| error.to_string())?;
    serde_json::to_string(&response).map_err(|error| error.to_string())
}

/// Decode and execute a caller-driven step, returning its JSON response.
pub fn step_json(input: &str) -> Result<String, String> {
    let response = step(&decode(input)?).map_err(|error| error.to_string())?;
    serde_json::to_string(&response).map_err(|error| error.to_string())
}

/// Decode a model and return its state and noise layout as JSON.
pub fn model_info_json(input: &str) -> Result<String, String> {
    let info = model_info(&decode(input)?).map_err(|error| error.to_string())?;
    serde_json::to_string(&info).map_err(|error| error.to_string())
}

/// Decode and execute an array request into `out`, returning its layout as JSON.
pub fn simulate_array_json(input: &str, out: &mut [f64]) -> Result<String, String> {
    let info = simulate_array(&decode(input)?, out).map_err(|error| error.to_string())?;
    serde_json::to_string(&info).map_err(|error| error.to_string())
}

/// Return binding capabilities without loading a model or drawing random numbers.
pub fn about_json() -> String {
    serde_json::json!({
        "contract": CONTRACT,
        "compiled_sbml": cfg!(all(feature = "compiled-sbml", not(target_arch = "wasm32"))),
        "version": env!("CARGO_PKG_VERSION"),
        "methods": ["euler_maruyama", "euler_heun", "drift_implicit_euler_maruyama"],
        "nonlinear_solvers": if cfg!(feature = "sundials") {vec!["rust", "sundials"]} else {vec!["rust"]},
        "examples": ["ornstein_uhlenbeck", "geometric_brownian", "transfer", "spatial", "sbml"],
        "diffusion_layout": "row_major_states_by_channels",
        "variance": "population",
        "sbml_namespace": sde_sbml::SDE_NAMESPACE,
        "stepping": "fixed_step_caller_supplied_wiener_increments",
        "packed_batch": "element_major_f64",
        "array": "trajectory_variable_time_f64",
    })
    .to_string()
}
