# SDE for JavaScript

Run the Rust solver in Node 20+ or a browser, with no WebAssembly imports or JavaScript runtime dependencies.

```sh
npm install @konigmatt/sde-core
```

The package includes the compiled WebAssembly module. Import the loader with `import { createSde } from "@konigmatt/sde-core";`.

To build from a checkout, install the `wasm32-unknown-unknown` Rust target and run the following from the repository root:

```sh
npm --prefix js run build
npm --prefix js test
```

## Run SBML in Node.js

Save this as `run.mjs` in the repository root and run `node run.mjs`. With the installed package, import from `"@konigmatt/sde-core"` instead.
The [Ornstein-Uhlenbeck model](https://matthiaskoenig.github.io/sde/examples/ou.xml) uses Itô noise.

```js
import { readFile } from "node:fs/promises";
import { createSde } from "./js/loader.mjs";

const xml = await readFile("examples/ou.xml", "utf8");
const model = { kind: "sbml", xml };
const engine = await createSde();
const result = engine.simulate({
  model,
  options: {
    t_start: 0, t_end: 10, dt: 0.05, trajectories: 64, seed: 42,
    method: "euler_maruyama",
  },
});
console.log(result.times.at(-1), result.mean.at(-1), result.variance.at(-1));
```

Each call to `createSde()` instantiates an independent module. Use `createSde({ url })` for another module location or `createSde({ bytes })` for an ArrayBuffer or Uint8Array. All methods on the initialized instance are synchronous. `engine.modelInfo(model)` returns the state and noise IDs of a model without simulating it. Calls throw on invalid input. Keep large ensembles off the main browser thread.

`paths[trajectory][time][state]` contains individual paths. The mean and population variance use `[time][state]` order. State names are in `model.state_ids`. For annotated SBML, pass `{ kind: "sbml", xml }` as the model. For Stratonovich models choose `euler_heun`. For Itô models use `euler_maruyama` or `drift_implicit_euler_maruyama`. The latter uses Rust Newton iteration for the drift and evaluates diffusion at the start of the step. WebAssembly provides only the Rust nonlinear solver.

In a browser, [fetch the model](https://matthiaskoenig.github.io/sde/javascript/) and pass its text to the same API. To install a local build, run `npm install ./js`. For an unbundled page, keep `loader.mjs` and `runtime/sde.wasm` together in that relative layout.

For [stiff_ou.xml](https://matthiaskoenig.github.io/sde/examples/stiff_ou.xml), try drift-implicit Euler-Maruyama. With a time scale of 0.05 and a step of 0.25, the deterministic deviation from the mean shrinks by a factor of six per implicit step. Switching to explicit Euler-Maruyama multiplies it by -4. Stable drift alone does not ensure accurate fluctuations. Reduce the step and compare final variances.

## Embed a local process in a voxel update

For a single element, use `engine.step({ model, method: "euler_maruyama", time: 0, dt: 0.01, state: [1], increments: [0.07] })`. For repeated updates, prepare one model and layout per worker. The host owns transport and the time step. Using the instance and model above:

```js
const batch = engine.prepare({
  model, method: "drift_implicit_euler_maruyama",
  element_ids: [1, 2, 9007199254740993n], volumes: [1, 1, 1],
  coordinates: "native",
});
try {
  batch.states.set([1, 2, 1]);
  batch.increments.set([0.07, -0.02, 0.11]);
  const { time } = batch.step(0, 0.01);
  batch.stepSeeded(time, 0.01, 42n, 1n);
  console.log(batch.info.model.state_ids, batch.states.slice());
} finally {
  batch.dispose();
}
```

`states` and `increments` are writable zero-copy Float64Array views of WebAssembly memory. Both are element-major, ordered within each element by `batch.info.model.state_ids` and `noise_ids` respectively. Reacquire views after calls that may grow memory. Copy values with `.slice()` before keeping them or releasing the batch. Never access a saved view after disposal. Failed updates leave all states unchanged.

Supply Wiener increments with variance `dt` (multiply standard normal draws by `Math.sqrt(dt)` once), or use `stepSeeded(time, dt, seed, stepIndex)` for reproducible noise keyed by stable element ID. Use unique unsigned 64-bit IDs and pass BigInt for IDs, seeds and step indices above the safe integer range.

Volumes are finite positive ratios to a reference volume. SBML requires `native` coordinates because the model defines its own quantity and compartment semantics. For density-dependent concentration models, `concentration` scales noise by `1 / sqrt(volume)`. The `amount` option applies the same model while storing volume times concentration. Avoid double scaling if the model already accounts for volume.

Apply any host transport to a separate buffer so updates do not depend on voxel traversal order. To advance a coupled 1D field in one call instead, use `{ kind: "spatial", initial: [1, 2, 1], transport: 0.5, mu: 1, tau: 2, sigma: 0.3 }` as the model and pass the entire state and increment vectors. This model already applies nearest-neighbor transport with no-flux ends.

## Raw WebAssembly ABI

Reserve 1 byte to 8 MiB with `sde_alloc(len)`. Zero indicates failure. Write UTF-8 JSON at the returned address. Call `sde_simulate(ptr, len)`, `sde_step(ptr, len)`, `sde_model_info(ptr, len)` with a model object or the input-free `sde_about()`. Status 0 means success and 1 means a JSON error object with an `error` string. Read `sde_output_len()` bytes from `sde_output_ptr()` using a fresh memory view after the call. The module owns this output until the next operation. Release each input with `sde_free(ptr, len)` before allocating another.

For packed updates, call `sde_prepare(ptr, len)` with the configuration above, using decimal strings for large IDs in JSON. Read `handle` from the output and free the input. The addresses from `sde_batch_state_ptr(handle)` and `sde_batch_increment_ptr(handle)` are byte offsets. Their matching `_len` functions count float64 values. Call `sde_batch_step(handle, time, dt)` or `sde_batch_step_seeded(handle, time, dt, seed, stepIndex)` and check status before reading the end time. The seeded function takes two WebAssembly i64 arguments for the unsigned seed and step index. Use `sde_batch_release(handle)` to release both buffers and the model.
