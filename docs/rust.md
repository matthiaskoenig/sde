# Rust

## Run a conserved transfer

From the repository root, run the supplied example with
[transfer.xml](../examples/transfer.xml). The example reads SBML, runs an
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

## Choose a method

Use `Method::EulerHeun` for [stratonovich.xml](../examples/stratonovich.xml).
For [stiff_ou.xml](../examples/stiff_ou.xml), try
`Method::DriftImplicitEulerMaruyama` and check convergence by reducing `dt`.
See [numerical methods](numerics.md) for solver options.

For externally supplied increments and transport, use
[local stepping](spatial.md). To compile model coefficients in native code,
see the [sbmlsim-core backend](sbmlsim.md).
