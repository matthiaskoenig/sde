//! Native sbmlsim-core coefficient backend for trusted SBML models.
mod lower;

use sbmlsim_abi::{JacobianKind, SparsityPattern};
pub use sbmlsim_c::BuildOptions;
use sbmlsim_c::{CModel, Library};
use sbmlsim_engine::ModelFns;
use sbmlsim_ir::{EntityKind, SpeciesValue};
use sde_core::{DiffusionLayout, Error, Interpretation, SdeSystem};
use std::cell::{RefCell, RefMut};

use lower::invalid;

#[derive(Clone)]
struct Workspace {
    scaled: Vec<f64>,
    values: Vec<f64>,
}

/// A compiled model. The solver sees amounts for all dynamic species, including
/// species for which the native rate-rule state is a concentration.
/// Each instance reuses its own buffers. Clone once per worker to share the
/// native library while retaining independent coefficient storage.
#[derive(Clone)]
pub struct CompiledSystem {
    workspace: RefCell<Workspace>,
    id: String,
    native: CModel,
    parameters: Vec<f64>,
    state_ids: Vec<String>,
    noise_ids: Vec<String>,
    initial: Vec<f64>,
    integral: Interpretation,
    offsets: Vec<usize>,
    channels: Vec<usize>,
    weights: Vec<f64>,
    mask: Vec<u8>,
    scales: Vec<f64>,
    analytic: Option<SparsityPattern>,
}

fn finite(values: &[f64]) -> Result<(), Error> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(Error::NonFinite(
            "compiled SBML coefficients or state".into(),
        ))
    }
}

impl CompiledSystem {
    /// Generate C, compile and load it using a trusted compiler and cache.
    pub fn compile(xml: &str, options: &BuildOptions) -> Result<Self, Error> {
        Self::from_model(lower::lower(xml, lower::Mode::Stochastic)?, options)
    }

    /// Compile only the authored core rates. This mode requires explicit core
    /// MathML for every owner and exposes a zero-channel system.
    pub fn compile_ode(xml: &str, options: &BuildOptions) -> Result<Self, Error> {
        Self::from_model(lower::lower(xml, lower::Mode::Core)?, options)
    }

    fn from_model(model: lower::Lowered, options: &BuildOptions) -> Result<Self, Error> {
        let lower::Lowered {
            id,
            drift,
            integral,
            noise_ids,
            rows,
        } = model;
        let source = sbmlsim_c::generate_model(&drift).map_err(invalid)?;
        let desc = source.description;
        let library = Library::build_with(&source.code, options).map_err(invalid)?;
        let native = CModel::new(library, &desc).map_err(invalid)?;
        let mut initial = vec![0.; desc.states.len()];
        let mut parameters = vec![0.; desc.parameters.len() + desc.n_constants as usize];
        native.defaults(&mut parameters, &mut initial);
        let fixed = vec![0; desc.parameters.len() + initial.len()];
        native.init(0., &mut parameters, &mut initial, &fixed);
        native.check_error().map_err(invalid)?;
        let scales: Vec<_> = drift
            .states
            .iter()
            .map(|state| match state.kind {
                EntityKind::Species {
                    value: SpeciesValue::Concentration,
                    compartment,
                    ..
                } => drift.entity(compartment).default,
                _ => 1.,
            })
            .collect();
        for (x, scale) in initial.iter_mut().zip(&scales) {
            *x *= scale;
        }
        finite(&initial)?;
        let mut offsets = vec![0];
        let mut channels = Vec::new();
        let mut weights = Vec::new();
        for row in rows {
            for (channel, factor) in row {
                if factor != 0. {
                    channels.push(channel);
                    weights.push(factor);
                }
            }
            offsets.push(channels.len());
        }
        finite(&weights)?;
        let analytic = match desc.jacobian {
            JacobianKind::Analytic(pattern) => Some(pattern),
            _ => None,
        };
        let jac_len = analytic.as_ref().map_or(0, |p| p.row_idx.len());
        let scaled_len = if scales.iter().any(|&v| v != 1.) {
            initial.len()
        } else {
            0
        };
        Ok(Self {
            workspace: RefCell::new(Workspace {
                scaled: vec![0.; scaled_len],
                values: vec![0.; noise_ids.len().max(jac_len)],
            }),
            id,
            native,
            parameters,
            initial,
            scales,
            state_ids: desc.states.into_iter().map(|s| s.id).collect(),
            integral,
            mask: vec![1; noise_ids.len()],
            noise_ids,
            offsets,
            channels,
            weights,
            analytic,
        })
    }

    /// SBML model identifier, or `sbml` when omitted.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Dynamic states in native compiler order.
    pub fn state_ids(&self) -> &[String] {
        &self.state_ids
    }
    /// Independent channels in reaction, then rule order.
    pub fn noise_ids(&self) -> &[String] {
        &self.noise_ids
    }
    /// Initial amounts and rate-rule parameter values.
    pub fn initial(&self) -> &[f64] {
        &self.initial
    }

    fn workspace(&self) -> Result<RefMut<'_, Workspace>, Error> {
        self.workspace
            .try_borrow_mut()
            .map_err(|_| invalid("reentrant compiled model callback"))
    }

    fn inputs<'a>(
        &self,
        t: f64,
        state: &'a [f64],
        out: &[f64],
        entries: usize,
        scaled: &'a mut [f64],
    ) -> Result<&'a [f64], Error> {
        if state.len() != self.dimension() || out.len() != entries {
            return Err(invalid("wrong compiled coefficient dimensions"));
        }
        finite(&[t])?;
        if scaled.is_empty() {
            finite(state)?;
            return Ok(state);
        }
        for ((target, value), scale) in scaled.iter_mut().zip(state).zip(&self.scales) {
            *target = value / scale;
        }
        finite(scaled)?;
        Ok(scaled)
    }
}

impl SdeSystem for CompiledSystem {
    fn dimension(&self) -> usize {
        self.initial.len()
    }
    fn noise_dimension(&self) -> usize {
        self.noise_ids.len()
    }
    fn interpretation(&self) -> Interpretation {
        self.integral
    }

    fn drift(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        let mut work = self.workspace()?;
        let y = self.inputs(t, state, out, self.dimension(), &mut work.scaled)?;
        self.native.rhs(t, y, &self.parameters, out);
        self.native.check_error().map_err(invalid)?;
        for (x, scale) in out.iter_mut().zip(&self.scales) {
            *x *= scale;
        }
        finite(out)
    }

    fn drift_jacobian(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<bool, Error> {
        let Some(pattern) = &self.analytic else {
            return Ok(false);
        };
        let n = self.dimension();
        let Workspace { scaled, values } = &mut *self.workspace()?;
        let y = self.inputs(t, state, out, n * n, scaled)?;
        let values = &mut values[..pattern.row_idx.len()];
        self.native.jac(t, y, &self.parameters, values);
        self.native.check_error().map_err(invalid)?;
        out.fill(0.);
        for (col, bounds) in pattern.col_ptr.windows(2).enumerate() {
            for i in bounds[0]..bounds[1] {
                let row = pattern.row_idx[i as usize] as usize;
                out[row * n + col] = values[i as usize] * self.scales[row] / self.scales[col];
            }
        }
        finite(out)?;
        Ok(true)
    }

    fn diffusion_layout(&self) -> DiffusionLayout<'_> {
        DiffusionLayout::Csr {
            offsets: &self.offsets,
            channels: &self.channels,
        }
    }

    fn diffusion(&self, t: f64, state: &[f64], out: &mut [f64]) -> Result<(), Error> {
        let m = self.noise_dimension();
        let Workspace { scaled, values } = &mut *self.workspace()?;
        let y = self.inputs(t, state, out, self.weights.len(), scaled)?;
        if m == 0 {
            return Ok(());
        }
        let values = &mut values[..m];
        self.native
            .selections(t, y, &self.parameters, &self.mask, values);
        self.native.check_error().map_err(invalid)?;
        finite(values)?;
        for ((entry, &channel), &weight) in out.iter_mut().zip(&self.channels).zip(&self.weights) {
            *entry = values[channel] * weight;
        }
        finite(out)
    }
}
