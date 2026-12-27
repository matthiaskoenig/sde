import { strict as assert } from "node:assert";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createSde } from "@konigmatt/sde-core";

const options = { t_end: 0.5, dt: 0.05, trajectories: 2, seed: 42 };
const examples = [
  ["ou", "euler_maruyama", 1, 1],
  ["geometric_brownian", "euler_maruyama", 1, 1],
  ["transfer", "euler_maruyama", 2, 1],
  ["spatial_lattice", "euler_maruyama", 21, 21],
  ["stiff_ou", "drift_implicit_euler_maruyama", 1, 1],
  ["stratonovich", "euler_heun", 1, 1],
];

for (const [name, method, states, channels] of examples) {
  test(`load and run bundled ${name} SBML through WASM`, async () => {
    const engine = await createSde();
    const xml = await readFile(new URL(`../../examples/${name}.xml`, import.meta.url), "utf8");
    const result = engine.simulate({ model: { kind: "sbml", xml }, options: { ...options, method } });
    assert.equal(result.model.state_ids.length, states);
    assert.equal(result.model.noise_ids.length, channels);
    assert.equal(result.times.at(-1), options.t_end);
    assert.equal(result.paths.length, options.trajectories);
    assert.ok(result.paths.flat().every(state => state.length === states));
  });
}
