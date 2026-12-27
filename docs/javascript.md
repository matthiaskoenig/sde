# JavaScript

## Fetch and run SBML in a browser

[Build the site](development.md#build-the-browser-demo-and-zensical-documentation)
and open [the examples](web/index.html). Run this code in the browser
console on that page. It loads [ou.xml](examples/ou.xml) and selects
Euler-Maruyama for the model's Itô noise.

```js
const { createSde } = await import("../js/loader.mjs");
const response = await fetch("../examples/ou.xml");
if (!response.ok) throw new Error(response.statusText);
const xml = await response.text();
const engine = await createSde();
const result = engine.simulate({
  model: { kind: "sbml", xml },
  options: {
    method: "euler_maruyama", t_end: 2, dt: 0.01, trajectories: 32, seed: 42,
  },
});
console.log(result.model.state_ids);
console.table(result.times.flatMap((time, i) => i % 50 ? [] : [{
  time, firstPath: result.paths[0][i][0], mean: result.mean[i][0],
  variance: result.variance[i][0],
}]));
```

The table samples the first state every half time unit. All paths start at
3. The population variance starts at zero and grows as the paths separate.
For [transfer.xml](examples/transfer.xml), add the two entries of each
state vector to check that each path conserves the total.

For [stratonovich.xml](examples/stratonovich.xml), change the method to
`euler_heun`. For [stiff_ou.xml](examples/stiff_ou.xml), try
`drift_implicit_euler_maruyama`. WebAssembly uses the Rust Newton solver.
A method incompatible with the model's interpretation throws an error.

## Run in Node.js

Install the package from [npm](https://www.npmjs.com/package/@konigmatt/sde-core) with
`npm install @konigmatt/sde-core` and import `createSde` from
`"@konigmatt/sde-core"`. It includes
the compiled WebAssembly module and needs Node 20 or newer.

In a checkout, run `npm --prefix js run build`, save the following as
`run.mjs` at the repository root and run `node run.mjs`.

```js
import { readFile } from "node:fs/promises";
import { createSde } from "./js/loader.mjs";

const xml = await readFile("examples/transfer.xml", "utf8");
const engine = await createSde();
const result = engine.simulate({
  model: { kind: "sbml", xml },
  options: { method: "euler_maruyama", t_end: 2, dt: 0.01, trajectories: 32, seed: 42 },
});
console.log(result.model.state_ids, result.mean.at(-1));
```

`engine.modelInfo(model)` returns the state and noise IDs and the
interpretation of a model without simulating it.

Each instance owns independent WebAssembly memory. Simulation is synchronous
after initialization. Use a worker for large ensembles. For packed updates,
caller-supplied increments and the WebAssembly ABI, see the
[JavaScript package guide](https://github.com/matthiaskoenig/sde/blob/main/js/README.md).
