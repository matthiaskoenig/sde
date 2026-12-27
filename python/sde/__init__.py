"""Simulate stochastic differential equations with the native Rust solver."""

import json
from collections.abc import Buffer, Sequence
from typing import Any, TypedDict

from . import _native

__version__ = _native.__version__
__all__ = [
    "EngineInfo",
    "ModelInfo",
    "PreparedBatch",
    "SimulationResult",
    "StepResult",
    "__version__",
    "about",
    "model_info",
    "simulate",
    "simulate_array",
    "step",
]


class EngineInfo(TypedDict):
    """Capabilities and conventions of the installed engine."""

    contract: str
    version: str
    methods: list[str]
    examples: list[str]
    diffusion_layout: str
    variance: str
    sbml_namespace: str
    stepping: str
    nonlinear_solvers: list[str]
    packed_batch: str
    array: str
    compiled_sbml: bool


class ModelInfo(TypedDict):
    """Model metadata, including the order of states and noise channels."""

    id: str
    state_ids: list[str]
    noise_ids: list[str]
    interpretation: str


class SimulationResult(TypedDict):
    """Ensemble paths and statistics on a shared time grid."""

    contract: str
    model: ModelInfo
    times: list[float]
    paths: list[list[list[float]]]
    mean: list[list[float]]
    variance: list[list[float]]


class StepResult(TypedDict):
    """Time and state after one integration step."""

    contract: str
    time: float
    state: list[float]


def _model(model: dict[str, Any] | str) -> dict[str, Any]:
    if isinstance(model, str):
        return {"kind": "sbml", "xml": model}
    return model


def simulate(
    model: dict[str, Any] | str,
    *,
    t_start: float = 0.0,
    t_end: float = 10.0,
    dt: float = 0.01,
    trajectories: int = 32,
    seed: int = 42,
    method: str = "euler_maruyama",
    nonlinear_solver: str = "rust",
) -> SimulationResult:
    """Simulate a built-in model dictionary or an SBML XML string.

    The seed controls the ensemble of trajectories. Index paths by trajectory,
    time, then state. Index mean and variance by time, then state. The model
    metadata lists state IDs in array order. Invalid requests raise ValueError.
    """
    request = {
        "model": _model(model),
        "nonlinear_solver": nonlinear_solver,
        "options": {
            "t_start": t_start,
            "t_end": t_end,
            "dt": dt,
            "trajectories": trajectories,
            "seed": seed,
            "method": method,
        },
    }
    return json.loads(_native.simulate_json(json.dumps(request, allow_nan=False)))


def simulate_array(
    model: dict[str, Any] | str,
    *,
    times: Sequence[float],
    trajectories: int,
    variables: Sequence[str] | None = None,
    first_trajectory: int = 0,
    seed: int = 42,
    t_start: float = 0.0,
    dt: float = 0.01,
    method: str = "euler_maruyama",
    nonlinear_solver: str = "rust",
    threads: int | None = None,
    out: Buffer | None = None,
) -> memoryview:
    """Simulate sample paths into a float64 array at the output times only.

    The result has the C-order shape (trajectories, variables, times). Wrap it
    without a copy with numpy.asarray. The variables are state IDs in output
    order, by default all states of the model. The times are strictly
    increasing and the first may equal t_start. Each interval between output
    times is integrated with steps of dt and a shortened last step if needed.

    Trajectory i depends on the seed and i alone. A request for trajectories
    from first_trajectory therefore returns exactly those rows of one larger
    request, for any number of threads. The default uses all cores, and the
    GIL is released during the simulation. A writable contiguous float64
    buffer of the result size can be passed as out. Invalid requests raise
    ValueError and leave out unchanged.
    """
    times = [float(time) for time in times]
    if variables is None:
        variables = model_info(model)["state_ids"]
    variables = list(variables)
    shape = (trajectories, len(variables), len(times))
    if isinstance(trajectories, bool) or not isinstance(trajectories, int) or min(shape) < 1:
        raise ValueError("expected at least one trajectory, variable and output time")
    if out is None:
        view = memoryview(bytearray(8 * shape[0] * shape[1] * shape[2]))
    else:
        view = memoryview(out)
        if view.readonly or not view.c_contiguous or view.format != "d":
            raise ValueError("out must be a writable contiguous float64 buffer")
        if view.nbytes != 8 * shape[0] * shape[1] * shape[2]:
            raise ValueError(f"out must hold {shape[0]} x {shape[1]} x {shape[2]} values")
        view = view.cast("B")
    view = view.cast("d", shape)
    request = {
        "model": _model(model),
        "nonlinear_solver": nonlinear_solver,
        "variables": variables,
        "threads": threads,
        "options": {
            "t_start": t_start,
            "times": times,
            "dt": dt,
            "trajectories": trajectories,
            "first_trajectory": first_trajectory,
            "seed": seed,
            "method": method,
        },
    }
    _native.simulate_array(json.dumps(request, allow_nan=False), view)
    return view


def model_info(model: dict[str, Any] | str) -> ModelInfo:
    """Return the state and noise IDs and the interpretation of a model, without simulating."""
    return json.loads(_native.model_info_json(json.dumps(_model(model), allow_nan=False)))


def step(
    model: dict[str, Any] | str,
    state: Sequence[float],
    *,
    time: float,
    dt: float,
    increments: Sequence[float],
    method: str = "euler_maruyama",
    nonlinear_solver: str = "rust",
) -> StepResult:
    """Advance a state from time to time + dt using supplied Wiener increments.

    Supply state in state_ids order and one increment per entry in noise_ids.
    For independent standard normal draws, multiply each draw by sqrt(dt)
    before calling. Invalid requests raise ValueError.
    """
    request = {
        "model": _model(model),
        "nonlinear_solver": nonlinear_solver,
        "state": list(state),
        "time": time,
        "dt": dt,
        "increments": list(increments),
        "method": method,
    }
    return json.loads(_native.step_json(json.dumps(request, allow_nan=False)))


def about() -> EngineInfo:
    """Return metadata reported by the compiled engine."""
    return json.loads(_native.about_json())


class PreparedBatch:
    """Prepare one local model for repeated element-major float64 buffer updates.

    Use array.array('d'), writable contiguous memoryviews, or contiguous NumPy float64
    arrays for state. State updates commit only when every element succeeds. This
    worker-local object must remain on the Python thread that creates it.
    """

    def __init__(
        self,
        model: dict[str, Any] | str,
        *,
        element_ids: Sequence[int],
        volumes: Sequence[float],
        coordinates: str = "native",
        method: str = "euler_maruyama",
        nonlinear_solver: str = "rust",
    ) -> None:
        request = {
            "model": _model(model),
            "element_ids": list(element_ids),
            "volumes": list(volumes),
            "coordinates": coordinates,
            "method": method,
            "nonlinear_solver": nonlinear_solver,
        }
        self._native = _native.PreparedBatch(json.dumps(request, allow_nan=False))

    @property
    def info(self) -> dict[str, Any]:
        """Return local model ordering, packed dimensions, and selected method."""
        return json.loads(self._native.info_json())

    def initial_states(self) -> list[float]:
        """Return element-major initial states in the configured coordinates."""
        return self._native.initial_states()

    def step(self, states: Buffer, increments: Buffer, *, time: float, dt: float) -> float:
        """Update a writable state buffer with supplied Wiener increments; return end time."""
        return self._native.step(states, increments, time, dt)

    def step_seeded(
        self, states: Buffer, *, time: float, dt: float, seed: int, step_index: int
    ) -> float:
        """Update with noise keyed by seed, interval index, and stable element identity."""
        return self._native.step_seeded(states, time, dt, seed, step_index)
