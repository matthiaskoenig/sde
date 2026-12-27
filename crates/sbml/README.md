# sde-sbml

Experimental, deliberately restricted reader for SBML models with SDE
annotations. It builds a system for [sde-core](https://crates.io/crates/sde-core).
Reactions share one Wiener channel across all participating species, so
stochastic transfers preserve the stoichiometric balance. Unsupported dynamic
constructs produce errors. This is not a full SBML validator.

See the [annotation format and supported subset](https://matthiaskoenig.github.io/sde/sbml/).

```sh
cargo add sde-sbml
```

Part of [SDE](https://github.com/matthiaskoenig/sde), which also provides Python and WebAssembly packages.
See the [Rust guide](https://matthiaskoenig.github.io/sde/rust/) and the [API reference](https://docs.rs/sde-sbml).
