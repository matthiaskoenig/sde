// Exercise the model/2 ABI with a single rate rule. The host supplies the
// memory for states, parameters, constants, masks and coefficient outputs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const memory = new WebAssembly.Memory({ initial: 1 });
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {
  env: { memory },
});
const model = instance.exports;
model.model_sizes(0);
const [n, np, m, , , constants] = new Uint32Array(memory.buffer, 0, 7);
assert.equal(n, 1);
assert.equal(m, 1);
const p = 32;
const y = p + 8 * (np + constants);
const drift = y + 8 * n;
const noise = drift + 8 * n;
const fixed = noise + 8 * m;
const mask = fixed + np + n;
new Uint8Array(memory.buffer, mask, m).fill(1);
model.model_defaults(p, y);
model.model_init(0, p, y, fixed);
const state = new Float64Array(memory.buffer, y, n);
assert.equal(state[0], 3);
for (const x of [3, 5]) {
  state[0] = x;
  model.model_rhs(0, y, p, drift);
  model.model_selections(0, y, p, mask, noise);
  assert.equal(new Float64Array(memory.buffer, drift, n)[0], 12 - x);
  assert.equal(new Float64Array(memory.buffer, noise, m)[0], 0.6 * x);
}
