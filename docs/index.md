# SDE documentation

Run an annotated SBML model in [Python](python.md),
[JavaScript](javascript.md) or [Rust](rust.md). All three use the same Rust
solver. Try [the interactive examples](web/index.html) in a browser or
[choose an SBML file to download](sbml.md#download-an-example).
Each browser example displays its SBML beside the result. Parameter sliders change the
displayed XML and rerun that model automatically. The stochastic extension, including its
MathML, is highlighted. Rendered SDE equations and current parameter values appear beside
the XML.

[![Open the SDE web app: parameter sliders, stochastic trajectories and highlighted SBML](images/webapp.png)](web/index.html)

[Open the interactive web app](web/index.html) to try the models directly in your browser.

## Install

| Language | Package | Install |
| --- | --- | --- |
| Python | [sde-core](https://pypi.org/project/sde-core/) on PyPI, imported as `sde` | `pip install sde-core` |
| JavaScript | [@konigmatt/sde-core](https://www.npmjs.com/package/@konigmatt/sde-core) on npm | `npm install @konigmatt/sde-core` |
| Rust | [sde-core](https://crates.io/crates/sde-core), [sde-sbml](https://crates.io/crates/sde-sbml), [sde-spatial](https://crates.io/crates/sde-spatial) and [sde-sundials](https://crates.io/crates/sde-sundials) on crates.io | `cargo add sde-core sde-sbml` |

The package names differ from the project name because `sde` belongs to
other projects on these registries. All packages of a release share one
version.

## First simulation

1. Read [ou.xml](examples/ou.xml) as text. It describes a noisy state
   `x` that starts at 3 and relaxes toward 1.
2. Select Euler-Maruyama for this Itô model. Run 32 paths with a step of
   0.01 until time 2.
3. Compare one path with the ensemble mean. Individual paths fluctuate
   while the average tends toward equilibrium.

For a second experiment, run [transfer.xml](examples/transfer.xml).
Inspect both state trajectories and check that their sum stays constant.

## Guides

- [Embed local systems in spatial simulations](spatial.md).
- [Use implicit methods and optional SUNDIALS](numerics.md).
- [Compile coefficients with sbmlsim-core](sbmlsim.md).
- [Build and test the project](development.md).
- [Read the implementation plan](implementation-plan.md).

## Mathematical contract

For `n` states and `m` independent Wiener channels, solve

`dX = f(t, X) dt + G(t, X) dW`.

`G` has shape `n × m`. The Rust coefficient callback writes row-major matrix values.
For sparse systems, `diffusion_layout()` declares compressed sparse rows and the callback
writes only stored values. The layout is validated and remains fixed during a step.
Reaction models generally have non-diagonal noise: a single reaction increment contributes
to multiple species with their respective signed stoichiometries. State and channel orders
are explicit in model metadata.

| Method | Interpretation | Scope |
| --- | --- | --- |
| `euler_maruyama` | Itô | Fixed steps, general rectangular diffusion |
| `drift_implicit_euler_maruyama` | Itô | Backward Euler drift, explicit diffusion |
| `euler_heun` | Stratonovich | Fixed steps, general rectangular diffusion |

Implicit drift uses damped Rust Newton in all default builds. Native builds can select
the optional SUNDIALS KINSOL backend with `nonlinear_solver="sundials"`. This changes the
nonlinear equation solver, not the mathematical SDE or noise samples. See [numerics](numerics.md).

The method must match the model's integral interpretation. Selecting a different method
does not convert the mathematical model. Standard Euler-Maruyama strong order is one half
and weak order is one under appropriate regularity assumptions. Euler-Heun does not promise
strong order one for general noncommutative noise.

The built-in OU model is `dx=(mu-x)/tau dt + sigma dW`, so `sigma` is the diffusion coefficient
itself. It is not automatically divided by `tau`. Built-in examples use Itô interpretation.
The [Stratonovich fixture](examples/stratonovich.xml) explicitly selects Stratonovich
interpretation and requires `euler_heun`.

## Shared request and result contract

The binding contract is `sde/1`. `about()` reports version, methods, diffusion layout, and
supported example names. A simulation request has `model` and `options` objects:

```json
{
  "model": {
    "kind": "ornstein_uhlenbeck",
    "mu": 1.0,
    "tau": 1.0,
    "sigma": 0.6,
    "initial": 3.0
  },
  "options": {
    "t_start": 0.0,
    "t_end": 2.0,
    "dt": 0.01,
    "trajectories": 32,
    "seed": 42,
    "method": "euler_maruyama"
  }
}
```

Omitted numerical options use the values shown above, except the default `t_end` is `10.0`.
All listed model parameters are required. Unknown fields produce errors. Additional model
forms are documented in the Python and JavaScript references.

Responses include `contract`, `model`, `times`, `paths`, `mean`, and `variance`.
`model.state_ids` and `model.noise_ids` define array order. Paths use
`[trajectory][time][state]`; means and population variances use `[time][state]`.
The initial and final times are included. A shortened final step reaches `t_end` when the
nominal interval does not divide the simulation duration.

## Reproducibility and resource bounds

Each trajectory uses an independent ChaCha12 stream derived from the request seed and its
trajectory index. A Rust host can create persistent streams per spatial element. Noise
depends on the ordered channels and timestep grid. Changing the grid does not automatically
couple paths across resolutions. Keep dependency versions and target fixed for replay;
floating-point results can differ across platforms.

The ensemble solver limits trajectory samples, stored state values, and diffusion evaluation
work before allocation. The initial reader also limits XML size, states, channels, and
expression depth. Oversized requests fail instead of starting unbounded browser work.

## Current boundaries

Fixed steps have no automatic accuracy control. Refine `dt` and check stability and
convergence for the model. The spatial example checks a conservative explicit drift
stability bound. General user systems remain responsible for their stability requirements.

The solver does not clip negative states. Additive diffusion can produce negative quantities,
even for a chemically named example. Conservation and positivity are distinct properties.
The shaded browser band represents ensemble standard deviation, not a confidence interval
for the estimated mean.

The portable kernel has no SUNDIALS dependency. The optional native backend vendors its
serial KINSOL subset. The sbmlsim-core adapter compiles native coefficients; default WASM
uses the standalone evaluator. Packed element batches and the Voxstrata CPU lane adapter
are implemented. Adaptive stepping, stochastic events, and broader SBML semantics remain
separate milestones.
