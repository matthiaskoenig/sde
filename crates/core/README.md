# sde-core

Fixed-step solvers for systems of stochastic differential equations driven by
independent Wiener processes. Use `simulate` for a seeded ensemble, or
`Stepper` to interleave local stochastic updates with transport and supply
your own Wiener increments.

The methods are Itô Euler-Maruyama, drift-implicit Euler-Maruyama with a
portable Newton solver, and Stratonovich Euler-Heun. Diffusion matrices are
dense or sparse and can be rectangular. Implement `SdeSystem` for a custom
model.

```sh
cargo add sde-core
```

Part of [SDE](https://github.com/matthiaskoenig/sde), which also provides Python and WebAssembly packages.
See the [Rust guide](https://matthiaskoenig.github.io/sde/rust/) and the [API reference](https://docs.rs/sde-core).
