# Native sbmlsim-core integration

The optional Rust crate `sde-sbmlsim` compiles [annotated SBML](sbml.md) into a
native model for `sde_core::Stepper` or `sde_core::simulate`. It lives in a separate
Cargo workspace under `integrations/sbmlsim-core`. Its lock file pins the compiler
and engine to [sbmlsim-core v0.100.0](https://github.com/matthiaskoenig/sbmlsim-core/releases/tag/v0.100.0).
Default Python, WebAssembly and Rust builds omit the native compiler. Cargo may
still fetch its pinned Git dependencies during dependency resolution.

## Use the Python backend

Install the tools in the [development guide](development.md) and activate the
environment. From the repository root, build and install the optional wheel.

```sh
maturin build --locked --release --features compiled-sbml --interpreter python --out "${CARGO_TARGET_DIR:-target}/compiled-wheels"
uv pip install --reinstall "${CARGO_TARGET_DIR:-target}"/compiled-wheels/*.whl
python -m pytest -qx python/tests/test_compiled.py
```

With a trusted model and a private cache directory, pass a model dictionary to
`simulate`, `step` or `PreparedBatch`. A plain XML string selects the portable
reader. The native backend runs a C compiler and loads the resulting shared
library into the Python process. Use a persistent private cache for repeated runs.

```python
from pathlib import Path
from tempfile import TemporaryDirectory

import sde

assert sde.about()["compiled_sbml"]
xml = Path("examples/ou.xml").read_text(encoding="utf-8")
with TemporaryDirectory() as cache:
    model = {"kind": "compiled_sbml", "xml": xml, "cache_directory": cache}
    paths = sde.simulate(model, t_end=1, trajectories=256)
    ode = sde.simulate({**model, "ode": True}, t_end=1, trajectories=1)
    print(paths["mean"][-1], ode["mean"][-1])
```

For repeated local updates, `PreparedBatch` reuses one compiled model across
elements and steps. Keep each Python batch on its creating thread. In Rust,
clone the compiled model once per worker. Clones share the loaded library and
own their state conversion, diffusion and Jacobian buffers. Use native coordinates because SBML defines the quantities.
The shared JSON API accepts the same model dictionary when `sde-api` has the
`compiled-sbml` feature on a native target. Portable builds report
`compiled_sbml: false` and reject these requests explicitly.

## Run the Rust example

Use a native Rust toolchain, Git and a C compiler. Run these commands from the
repository root. The first build fetches the tagged sbmlsim-core sources.

```sh
cargo run --locked --manifest-path integrations/sbmlsim-core/Cargo.toml --example native
cargo test --locked --manifest-path integrations/sbmlsim-core/Cargo.toml
```

The example runs 256 seeded trajectories of the Ornstein-Uhlenbeck model and one
deterministic trajectory. At time 1, the continuous SDE has mean
`1 + 2 exp(-1)` and variance `0.18 (1 - exp(-2))`. The finite ensemble and
fixed time step introduce sampling and discretization errors.

## Use the native model

```rust
use sde_core::{SimulationOptions, simulate};
use sde_sbmlsim::{BuildOptions, CompiledSystem};

fn ensemble(xml: &str, cache: std::path::PathBuf) -> Result<(), sde_core::Error> {
    let build = BuildOptions::with_cache_directory(cache);
    let system = CompiledSystem::compile(xml, &build)?;
    let result = simulate(&system, system.initial(), &SimulationOptions::default())?;
    println!("{:?} {:?}", system.state_ids(), result.mean.last());
    Ok(())
}
```

Use a trusted compiler, model and private cache directory. Compilation loads a
native shared library into this process. Set `CC` to choose the C compiler.
The default solver uses Itô Euler-Maruyama. Select `Method::EulerHeun` for
Stratonovich models.

- `CompiledSystem::compile` replaces each annotated rate with its stochastic
  drift, using zero for an omitted drift. Unannotated owners retain their
  deterministic rates.
- `CompiledSystem::compile_ode` uses only the explicitly authored Core rates.
  Every kinetic law and rate rule must have Core MathML. The returned model
  has zero noise channels. The fallback describes a separately chosen ODE.
  It need not track the ensemble mean.
- `state_ids()` lists dynamic states in compiler order. Frozen species can be
  parameters. The solver receives species amounts and rate-rule parameter
  values. The adapter converts concentration rate-rule states, derivatives and
  Jacobians using fixed compartment sizes.
- `noise_ids()` lists the independent channels in reaction order followed by
  rule order. A reaction's participants share one increment with signed
  stoichiometric weights. Direct callers of `diffusion` must use
  `diffusion_layout()` to allocate and interpret compressed sparse rows.

## Compiler path and scope

The shared `CoefficientModel` reader checks structure, annotation placement,
symbol scopes and channel ownership. The native backend reads MathML through
`sbmlsim-sbml` and lowers drift and diffusion separately with `sbmlsim-ir`.
It verifies the state and parameter slots match before adding the noise
expressions to the drift model's output selections. This keeps local
kinetic parameters in scope. One generated C library supplies initialization,
the drift, the analytic drift Jacobian when available, and one coefficient
per noise channel. Rust applies the sparse channel weights and advances the
solver. The tests include piecewise MathML beyond the standalone evaluator.

The integration supports the structural subset of the [standalone reader](sbml.md).
It rejects events, dynamic compartments, conversion factors, assignment and
algebraic rules, delays, rateOf, distribution draws, reaction-rate references
and mixed interpretations. Model parameters are fixed at compilation and
initialization. The adapter leaves the upstream sbmlsim-core ABI unchanged.

## Check WebAssembly coefficient generation

With Node.js, run the optional model-level test from the repository root.

```sh
cargo test --locked --manifest-path integrations/sbmlsim-core/Cargo.toml --features node-tests
```

The test emits a WebAssembly model from the same stochastic intermediate
representation with `sbmlsim-codegen`. Node instantiates the module and checks
the generated drift and diffusion outputs at two states. The fixture uses
arithmetic that needs no external math library. This check covers the compiler
and model interface only. Browser simulation still uses the portable reader.
