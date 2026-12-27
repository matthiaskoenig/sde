# sde-spatial

Transactional local SDE steps on packed spatial elements, built on
[sde-core](https://crates.io/crates/sde-core). Prepare one batch per worker
and reuse it with the same model and element ordering. The host owns
transport, time, state and interval numbering.

See [spatial embedding](https://matthiaskoenig.github.io/sde/spatial/).

```sh
cargo add sde-spatial
```

Part of [SDE](https://github.com/matthiaskoenig/sde), which also provides Python and WebAssembly packages.
See the [Rust guide](https://matthiaskoenig.github.io/sde/rust/) and the [API reference](https://docs.rs/sde-spatial).
