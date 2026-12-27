# Python

The `sde` package runs the Rust solver in the Python process. It accepts Python
dictionaries and SBML XML strings. Results contain plain Python lists and
dictionaries, so there is no NumPy dependency. The extension releases the GIL
during `simulate` and `step` on individual models.

## Install

Install the `sde-core` distribution from [PyPI](https://pypi.org/project/sde-core/).
It provides the `sde` module and has no Python dependencies.

```sh
pip install sde-core
```

Prebuilt `cp313-abi3` wheels support CPython 3.13 and newer on Linux x86-64
and ARM64 with glibc 2.28 or later, macOS on Intel or Apple Silicon, and
Windows x64. Other platforms build the source distribution with stable Rust.
The examples below read models from the
[examples directory](https://github.com/matthiaskoenig/sde/tree/main/examples)
of the repository.

## Run from a checkout

Install [uv](https://docs.astral.sh/uv/) and stable Rust. From the repository
root, run `uv sync --locked` to build the native module for Python 3.13 or
newer. Run the examples below in `uv run python`. See the
[development guide](development.md) to build a distributable wheel.

## Run an SBML ensemble

Read [ou.xml](examples/ou.xml) from disk. The model starts at 3 and
reverts toward 1. Its annotation specifies Itô noise, so use Euler-Maruyama.

```python
from pathlib import Path

import sde

xml = Path("examples/ou.xml").read_text(encoding="utf-8")
result = sde.simulate(
    xml, method="euler_maruyama", t_end=2.0, dt=0.01, trajectories=32, seed=42
)
print(result["model"]["state_ids"])
print(result["times"][-1], result["mean"][-1], result["variance"][-1])
print(result["paths"][0][-1])  # Final state of the first trajectory
```

A string must contain the XML itself. Invalid models, method mismatches or
incorrect increment counts raise `ValueError`.

All arguments after the model are keyword-only. Defaults are `t_start=0`,
`t_end=10`, `dt=0.01`, `trajectories=32`, `seed=42`,
`method="euler_maruyama"` and `nonlinear_solver="rust"`. Repeat a request with the same seed to replay
the ensemble. Use `sde.about()` to inspect available methods and
`sde.__version__` to record the package version.

The shape of `paths` is trajectory × time × state. Both `mean` and
population `variance` have shape time × state. The first time point holds the initial
state. Use `result["model"]["state_ids"]` to label the state axis.

To plot the ensemble mean and one path, run `uv run --with matplotlib python`
and execute the previous example followed by this code.

```python
import matplotlib.pyplot as plt

plt.plot(result["times"], [row[0] for row in result["paths"][0]], label="One path")
plt.plot(result["times"], [row[0] for row in result["mean"]], label="Mean")
plt.xlabel("Time")
plt.ylabel(result["model"]["state_ids"][0])
plt.legend()
plt.show()
```

For [stratonovich.xml](examples/stratonovich.xml), select Euler-Heun.
For [stiff_ou.xml](examples/stiff_ou.xml), use the implicit drift method.

```python
for name, method in [
    ("stratonovich", "euler_heun"),
    ("stiff_ou", "drift_implicit_euler_maruyama"),
]:
    xml = Path(f"examples/{name}.xml").read_text(encoding="utf-8")
    print(name, sde.simulate(xml, method=method, t_end=0.5)["mean"][-1])
```

## Use a built-in model

For quick parameter experiments, a dictionary can replace the XML string.
This example changes the initial value, relaxation time and noise strength.

```python
ou = {
    "kind": "ornstein_uhlenbeck",
    "mu": 1.0,
    "tau": 2.0,
    "sigma": 0.5,
    "initial": 0.0,
}
result = sde.simulate(ou, t_end=1.0, dt=0.01, trajectories=12, seed=7)
```

The `kind` selects the model and all its parameters are required. Every
built-in model uses Itô noise. `sde.about()["examples"]` lists the kinds.

| `kind` | Parameters | States |
| --- | --- | --- |
| `ornstein_uhlenbeck` | `mu`, `tau`, `sigma`, `initial` | `x` |
| `geometric_brownian` | `mu`, `sigma`, `initial` | `x` |
| `transfer` | `rate`, `sigma`, `initial_a`, `initial_b` | `A`, `B` |
| `spatial` | `initial` (2 to 128 values), `transport`, `mu`, `tau`, `sigma` | `element_0`, `element_1`, ... |

`sde.model_info(model)` returns the `state_ids`, the `noise_ids` and the
`interpretation` of a dictionary or an SBML string without simulating. Use
it to check variable names before a long run.

## Sample an array at output times

`sde.simulate` returns nested lists for every integration step, with
statistics, and limits the size of a request. For large samples use
`sde.simulate_array`. It returns the selected states at the output times
only, as one float64 array without statistics.

```python
times = [0.5 * k for k in range(41)]
samples = sde.simulate_array(
    ou, times=times, variables=["x"], trajectories=10_000, seed=7, dt=0.01
)
print(samples.shape)  # (10000, 1, 41)
print(samples[0, 0, 40])  # First trajectory, x, at time 20
```

The result is a `memoryview` with the C-order shape trajectories × variables
× times. The package has no NumPy dependency. `numpy.asarray(samples)` wraps
the same memory without a copy. Note that `simulate` orders `paths` as
trajectory × time × state.

`times` and `trajectories` are required. `variables` are state IDs in the
order of the second axis, by default all states in `state_ids` order. An
unknown ID raises `ValueError` and names the states. The other defaults are
`first_trajectory=0`, `seed=42`, `t_start=0`, `dt=0.01`,
`method="euler_maruyama"`, `nonlinear_solver="rust"`, `threads=None` and
`out=None`.

The output times are strictly increasing and independent of the integration
step. The first may equal `t_start` and then returns the initial state. Each
interval between consecutive output times, starting at `t_start`, is
integrated with steps of `dt`. If the interval is not a multiple of `dt`, its
last step is shortened to reach the output time exactly. A grid may have up
to 999,999 steps.

### Request trajectories in blocks

Trajectory `i` uses noise stream `i` of the seed and depends on nothing else.
This is a guarantee of the package:

- A request with `first_trajectory=a` and `trajectories=n` returns exactly
  the trajectories `a` to `a + n - 1` of a request which starts at 0, bit
  for bit. Blocks of any size therefore combine to the same sample.
- The result does not depend on `threads`.

```python
first = sde.simulate_array(ou, times=times, trajectories=5000, seed=7)
second = sde.simulate_array(
    ou, times=times, trajectories=5000, first_trajectory=5000, seed=7
)
assert first.tobytes() + second.tobytes() == samples.tobytes()
```

Different seeds give unrelated streams. Trajectory `i` of `simulate_array`
also equals path `i` of `simulate` for the same seed when both use the same
steps, for example with the time grid of `simulate` as output times.

These guarantees hold for one package version on one platform. Results are
not guaranteed to be bit-identical between operating systems, processor
architectures or package versions, because mathematical functions of the
platform and the dependency versions enter the arithmetic. Compare such runs
in distribution, not bit by bit.

### Threads and buffers

Trajectories are simulated in parallel on `threads` worker threads, by
default on all available cores. `simulate_array`, `simulate` and `step`
release the GIL while the native code runs. `simulate` and `step` use one
thread.

Pass a writable C-contiguous float64 buffer of the result size as `out` to
reuse memory, for example a NumPy array of the result shape or an
`array.array("d")`. The returned view then shares its memory. A failed
request raises `ValueError` and leaves `out` unchanged.

## Supply your own noise

```python
next_point = sde.step(ou, [2.0], time=1.0, dt=0.25, increments=[0.4])
print(next_point["time"], next_point["state"])  # 1.25 [2.075]
```

Pass a Wiener increment for each channel in `result["model"]["noise_ids"]`
order. For independent Gaussian noise, multiply each standard normal draw by
`sqrt(dt)` once. You can also replay recorded increments. Feed the returned
time and state into the next call.

## Resolve stiff Itô drift

For rapid mean reversion, use drift-implicit Euler-Maruyama. The nonlinear
solver evaluates drift at the end of the step. Diffusion uses the initial state.

```python
stiff = {**ou, "tau": 0.05}
point = sde.step(stiff, [0.0], time=0, dt=0.25, increments=[0.0],
                 method="drift_implicit_euler_maruyama")
print(point["state"])  # Approximately [0.8333333333333334]
```

At this step size the explicit drift amplifies deviations from equilibrium by
a factor of four. The implicit drift damps them, but the step is still large
for estimating variance. Check convergence with smaller steps. Rust Newton is
the default. If `"sundials"` appears in `sde.about()["nonlinear_solvers"]`, pass
`nonlinear_solver="sundials"` with the implicit method to use native KINSOL.

## Advance a packed field

Prepare one local model per worker and use it on the Python thread that
created it. Each step reads contiguous float64 buffers, updates the writable
state buffer only after every element succeeds, and returns the end time.
The host can apply transport between local updates.

```python
from array import array

batch = sde.PreparedBatch(
    ou, element_ids=[10, 11, 12], volumes=[1, 4, 1], coordinates="concentration",
)
states = array("d", batch.initial_states())
increments = array("d", [0.07, -0.02, 0.11])
time = batch.step(states, memoryview(increments), time=0, dt=0.01)
time = batch.step_seeded(states, time=time, dt=0.01, seed=42, step_index=1)
print(batch.info["model"]["state_ids"], time, list(states))
```

Pack each element's states together in `batch.info["model"]["state_ids"]`
order. Pack Wiener increments similarly using `noise_ids`. Read-only increments
and C-contiguous NumPy float64 arrays are supported. Stable unique unsigned
64-bit element IDs preserve seeded streams across permutations. Use the same
seed and advance the step index for each interval.

Supply one finite positive volume ratio per element. The default `native`
leaves coefficients unchanged. For density-dependent concentration models,
`concentration` scales noise by the inverse square root of the volume ratio.
With `amount`, the model still runs in concentration units and the state
buffer stores concentration times the volume ratio.
