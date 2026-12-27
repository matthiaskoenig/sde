//! CPython bindings for the shared JSON simulation API.

use pyo3::buffer::PyBuffer;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// A prepared local system operating on contiguous Python float64 buffers.
#[pyclass(name = "PreparedBatch", unsendable)]
struct NativeBatch {
    batch: sde_api::PreparedBatch,
    states: Vec<f64>,
    increments: Vec<f64>,
}

fn writable_states(object: &Bound<'_, PyAny>, length: usize) -> PyResult<PyBuffer<f64>> {
    let buffer = PyBuffer::<f64>::get(object)?;
    if buffer.readonly() || !buffer.is_c_contiguous() || buffer.item_count() != length {
        return Err(PyValueError::new_err(
            "states must be a writable contiguous float64 buffer of the prepared length",
        ));
    }
    Ok(buffer)
}

#[pymethods]
impl NativeBatch {
    #[new]
    fn new(request: &str) -> PyResult<Self> {
        let batch = sde_api::PreparedBatch::from_json(request).map_err(PyValueError::new_err)?;
        let states = batch.initial_states();
        let increments = vec![0.0; batch.info().increment_len];
        Ok(Self {
            batch,
            states,
            increments,
        })
    }

    fn info_json(&self) -> PyResult<String> {
        serde_json::to_string(self.batch.info())
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    fn initial_states(&self) -> Vec<f64> {
        self.batch.initial_states()
    }

    fn step(
        &mut self,
        py: Python<'_>,
        states: &Bound<'_, PyAny>,
        increments: &Bound<'_, PyAny>,
        time: f64,
        dt: f64,
    ) -> PyResult<f64> {
        let states = writable_states(states, self.states.len())?;
        let increments = PyBuffer::<f64>::get(increments)?;
        if !increments.is_c_contiguous() || increments.item_count() != self.increments.len() {
            return Err(PyValueError::new_err(
                "increments must be a contiguous float64 buffer of the prepared length",
            ));
        }
        states.copy_to_slice(py, &mut self.states)?;
        increments.copy_to_slice(py, &mut self.increments)?;
        self.batch
            .step(time, dt, &mut self.states, &self.increments)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        states.copy_from_slice(py, &self.states)?;
        Ok(time + dt)
    }

    fn step_seeded(
        &mut self,
        py: Python<'_>,
        states: &Bound<'_, PyAny>,
        time: f64,
        dt: f64,
        seed: u64,
        step_index: u64,
    ) -> PyResult<f64> {
        let states = writable_states(states, self.states.len())?;
        states.copy_to_slice(py, &mut self.states)?;
        self.batch
            .step_seeded(time, dt, &mut self.states, seed, step_index)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        states.copy_from_slice(py, &self.states)?;
        Ok(time + dt)
    }
}

/// Simulate a model given a serialized request.
#[pyfunction]
fn simulate_json(py: Python<'_>, request: &str) -> PyResult<String> {
    py.detach(|| sde_api::simulate_json(request))
        .map_err(PyValueError::new_err)
}

/// Fill a writable contiguous float64 buffer with sample paths; return the layout as JSON.
#[pyfunction]
fn simulate_array(py: Python<'_>, request: &str, out: &Bound<'_, PyAny>) -> PyResult<String> {
    let buffer = PyBuffer::<f64>::get(out)?;
    if buffer.readonly() || !buffer.is_c_contiguous() {
        return Err(PyValueError::new_err(
            "out must be a writable contiguous float64 buffer",
        ));
    }
    // The worker threads fill private memory, so a failed request leaves out unchanged.
    let mut values = vec![0.0; buffer.item_count()];
    let info = py
        .detach(|| sde_api::simulate_array_json(request, &mut values))
        .map_err(PyValueError::new_err)?;
    buffer.copy_from_slice(py, &values)?;
    Ok(info)
}

/// Describe the states and noise channels of a serialized model.
#[pyfunction]
fn model_info_json(py: Python<'_>, model: &str) -> PyResult<String> {
    py.detach(|| sde_api::model_info_json(model))
        .map_err(PyValueError::new_err)
}

/// Advance one step given a serialized request with Wiener increments.
#[pyfunction]
fn step_json(py: Python<'_>, request: &str) -> PyResult<String> {
    py.detach(|| sde_api::step_json(request))
        .map_err(PyValueError::new_err)
}

/// Describe the compiled engine as JSON.
#[pyfunction]
fn about_json() -> String {
    sde_api::about_json()
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_function(wrap_pyfunction!(simulate_json, module)?)?;
    module.add_function(wrap_pyfunction!(simulate_array, module)?)?;
    module.add_function(wrap_pyfunction!(model_info_json, module)?)?;
    module.add_function(wrap_pyfunction!(step_json, module)?)?;
    module.add_function(wrap_pyfunction!(about_json, module)?)?;
    module.add_class::<NativeBatch>()?;
    Ok(())
}
