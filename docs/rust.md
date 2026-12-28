# Rust

## Add the crates

The solver crates are on crates.io. Use `sde-core` for the numerical methods
and custom systems, `sde-sbml` to read annotated SBML, `sde-spatial` for
packed local steps and `sde-sundials` for the native KINSOL backend.

```sh
cargo add sde-core sde-sbml
```

`sde-api` combines them behind the typed requests shared with Python and
JavaScript. Its optional compiled SBML backend, `sde-sbmlsim`, is not on
crates.io, so neither is `sde-api`. Depend on it by tag, replacing `vX.Y.Z` with a
[release](https://github.com/matthiaskoenig/sde/releases):

```sh
cargo add sde-api --git https://github.com/matthiaskoenig/sde --tag vX.Y.Z
```

## Run a conserved transfer

From the repository root, run the supplied example with
[transfer.xml](examples/transfer.xml). The example reads SBML, runs an
Euler-Maruyama ensemble and prints the state names, noise channels and final
means.

```sh
cargo run --locked -p sde-api --example sbml -- examples/transfer.xml
```

For control over the method and sampling, save the following as
`crates/api/examples/ensemble.rs` and run
`cargo run --locked -p sde-api --example ensemble`.

```rust
use sde_api::{ModelSpec, SimulationRequest, simulate};
use sde_core::{Method, SimulationOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let xml = std::fs::read_to_string("examples/transfer.xml")?;
    let response = simulate(&SimulationRequest {
        model: ModelSpec::Sbml { xml },
        options: SimulationOptions {
            method: Method::EulerMaruyama,
            t_end: 2.0,
            dt: 0.01,
            trajectories: 32,
            seed: 42,
            ..Default::default()
        },
        nonlinear_solver: Default::default(),
    })?;
    println!("{:?}", response.model.state_ids);
    let result = response.result;
    for (time, mean) in result.times.iter().zip(&result.mean).step_by(50) {
        println!("{time:.2}  {mean:?}  total = {}", mean.iter().sum::<f64>());
    }
    Ok(())
}
```

Both states share one Wiener channel with opposite signs. Their sum should
remain constant up to rounding. Each row of `result.mean` and
`result.variance` follows `response.model.state_ids`. For one realization,
read `result.paths[0]` in the same time and state order.

## Sample an array at output times

For large samples, `sde_core::simulate_array` writes selected states at the
output times into a caller-owned slice of shape trajectories × variables ×
times, without statistics. `ArrayOptions::first_trajectory` selects a block
of trajectories. Trajectory `i` depends on the seed and `i` alone, so blocks
combine to the same sample bit for bit. `simulate_array_parallel` splits a
request over scoped threads, and `sde_api::simulate_array` does this for the
shared model requests. See the [Python guide](python.md#sample-an-array-at-output-times)
for the time grid and the guarantees.

## Choose a method

Use `Method::EulerHeun` for [stratonovich.xml](examples/stratonovich.xml).
For [stiff_ou.xml](examples/stiff_ou.xml), try
`Method::DriftImplicitEulerMaruyama` and check convergence by reducing `dt`.
See [numerical methods](numerics.md) for solver options.

For externally supplied increments and transport, use
[local stepping](spatial.md). To compile model coefficients in native code,
see the [sbmlsim-core backend](sbmlsim.md).
