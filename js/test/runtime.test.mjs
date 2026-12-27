import { strict as assert } from "node:assert";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createSde } from "@konigmatt/sde-core";

const url = new URL("../runtime/sde.wasm", import.meta.url);
const bytes = await readFile(url);
const model = { kind: "ornstein_uhlenbeck", mu: 2, tau: 1, sigma: 0.5, initial: 1 };
const options = {
  t_start: 0, t_end: 1, dt: 0.125, trajectories: 8, seed: 42, method: "euler_maruyama",
};

test("raw ABI has no imports and rejects invalid pointers and UTF-8", async () => {
  const { module, instance } = await WebAssembly.instantiate(bytes);
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const wasm = instance.exports;
  assert.equal(wasm.sde_alloc(0), 0);
  assert.equal(wasm.sde_alloc(8 * 1024 * 1024 + 1), 0);
  const ptr = wasm.sde_alloc(2);
  assert.ok(ptr);
  assert.equal(wasm.sde_alloc(1), 0);
  new Uint8Array(wasm.memory.buffer, ptr, 2).set([0xff, 0xff]);
  assert.equal(wasm.sde_simulate(ptr, 2), 1);
  const message = new Uint8Array(wasm.memory.buffer, wasm.sde_output_ptr(), wasm.sde_output_len());
  assert.match(JSON.parse(new TextDecoder().decode(message)).error, /utf-8/i);
  assert.equal(wasm.sde_step(ptr + 1, 2), 1);
  wasm.sde_free(ptr, 2);
  assert.equal(wasm.sde_simulate(ptr, 2), 1);
});

test("model info lists states and noise channels without simulating", async () => {
  const engine = await createSde();
  assert.deepEqual(engine.modelInfo(model), engine.simulate({ model, options }).model);
  assert.throws(() => engine.modelInfo({ kind: "unknown" }), /invalid simulation request/);
});

test("default, URL and byte loaders reproduce seeded ensembles", async () => {
  const engine = await createSde();
  assert.equal(engine.about().contract, "sde/1");
  const result = engine.simulate({ model, options });
  assert.equal(result.contract, "sde/1");
  assert.equal(result.paths.length, 8);
  assert.equal(result.times.at(-1), 1);
  assert.deepEqual(result.mean[0], [1]);
  assert.deepEqual(result.variance[0], [0]);
  assert.ok(result.variance.at(-1)[0] > 0);
  for (const config of [{ url }, { bytes }]) {
    assert.deepEqual((await createSde(config)).simulate({ model, options }), result);
  }
  assert.notDeepEqual(engine.simulate({ model, options: { ...options, seed: 43 } }).paths, result.paths);
});

test("errors release inputs and step uses the supplied Wiener increment", async () => {
  const engine = await createSde({ bytes });
  assert.throws(() => engine.simulate({ model, options: { ...options, dt: -1 } }));
  assert.throws(() => engine.step(undefined), /JSON request/);
  const step = { model, method: options.method, time: 0, state: [1], dt: 0.25, increments: [-0.25] };
  assert.throws(() => engine.step({ ...step, increments: [] }));
  const next = engine.step(step);
  assert.equal(next.time, 0.25);
  assert.deepEqual(next.state, [1.125]);
});

test("conservation and transport hold through the JS host", async () => {
  const engine = await createSde();
  const transfer = { kind: "transfer", rate: 0.1, sigma: 0.02, initial_a: 1, initial_b: 0 };
  const { paths } = engine.simulate({ model: transfer, options });
  for (const path of paths) {
    for (const [a, b] of path) assert.ok(Math.abs(a + b - 1) < 1e-12);
  }
  const spatial = { kind: "spatial", initial: [0, 1, 0], transport: 0.5, mu: 0, tau: 1, sigma: 0.1 };
  const { state } = engine.step({
    model: spatial, method: options.method, time: 0, state: spatial.initial,
    dt: 0.25, increments: [0, 0, 0],
  });
  assert.deepEqual(state, [0.125, 0.5, 0.125]);
});

test("annotated SBML runs in the same instance", async () => {
  const engine = await createSde();
  const xml = await readFile(new URL("../../examples/ou.xml", import.meta.url), "utf8");
  const response = engine.simulate({ model: { kind: "sbml", xml }, options });
  assert.equal(response.paths.length, options.trajectories);
  const next = engine.step({
    model: { kind: "sbml", xml }, method: options.method,
    state: [3], time: 0, dt: 0.25, increments: [0.5],
  });
  assert.equal(next.time, 0.25);
  assert.deepEqual(next.state, [2.8]);
});

test("the interpretation of an SBML model controls the integrator", async () => {
  const engine = await createSde({ bytes });
  const xml = await readFile(new URL("../../examples/stratonovich.xml", import.meta.url), "utf8");
  const sbml = { kind: "sbml", xml };
  assert.throws(() => engine.simulate({ model: sbml, options }));
  const response = engine.simulate({ model: sbml, options: { ...options, method: "euler_heun" } });
  assert.equal(response.paths.length, options.trajectories);
});

test("large outputs survive memory growth and subsequent calls", async () => {
  const engine = await createSde({ bytes });
  const input = {
    model: { kind: "geometric_brownian", initial: 1, mu: 0.1, sigma: 0.05 },
    options: { ...options, dt: 1 / 256, trajectories: 64 },
  };
  const response = engine.simulate(input);
  assert.equal(response.paths.at(-1).length, 257);
  assert.equal(engine.about().contract, response.contract);
});

test("caller-driven spatial steps enforce the explicit drift stability bound", async () => {
  const engine = await createSde({ bytes });
  const spatial = { kind: "spatial", initial: [0, 1, 0], transport: 1, mu: 0, tau: 1, sigma: 0 };
  assert.throws(() => engine.step({
    model: spatial, method: "euler_maruyama", time: 0, state: spatial.initial,
    dt: 1, increments: [0, 0, 0],
  }), /stability/);
});

test("annotated OU and built-in OU have matching trajectories", async () => {
  const engine = await createSde({ bytes });
  const xml = await readFile(new URL("../../examples/ou.xml", import.meta.url), "utf8");
  const builtin = engine.simulate({
    model: {kind:"ornstein_uhlenbeck",mu:1,tau:1,sigma:0.6,initial:3}, options,
  });
  const annotated = engine.simulate({model:{kind:"sbml",xml},options});
  assert.deepEqual(annotated.paths, builtin.paths);
  assert.deepEqual(annotated.variance, builtin.variance);
});

const packed = { model, method: options.method, element_ids: [4, 8], volumes: [1, 4] };
const implicit = "drift_implicit_euler_maruyama";

test("stiff OU uses implicit drift and Rust Newton in WebAssembly", async () => {
  const engine = await createSde();
  const stiff = { ...model, tau: 0.05, sigma: 0 };
  assert.deepEqual(engine.about().nonlinear_solvers, ["rust"]);
  const batch = engine.prepare({ ...packed, model: stiff, method: implicit });
  assert.equal(batch.info.method, implicit);
  assert.equal(batch.info.nonlinear_solver, "rust");
  batch.step(0, 0.25);
  assert.ok(Math.abs(batch.states[0] - 11 / 6) < 1e-10);
  const result = engine.simulate({ model: stiff, options: { ...options, dt: 0.25, method: implicit } });
  assert.ok(Math.abs(result.mean[1][0] - batch.states[0]) < 1e-10);
  batch.dispose();
});

test("prepared transfer shares one noise channel per element and commits atomically", async () => {
  const engine = await createSde();
  const transfer = { kind: "transfer", rate: 0.25, sigma: 0.5, initial_a: 1, initial_b: 0 };
  const batch = engine.prepare({ ...packed, model: transfer });
  assert.equal(batch.info.channels_per_element, 1);
  assert.equal(batch.info.states_per_element, 2);
  assert.ok(batch.states instanceof Float64Array);
  assert.ok(batch.increments instanceof Float64Array);
  batch.states.set([2, 1], 2);
  batch.increments.set([0.25, NaN]);
  assert.throws(() => batch.step(0, 0.5));
  assert.deepEqual([...batch.states], [1, 0, 2, 1]);
  batch.increments[1] = -0.25;
  assert.equal(batch.step(0, 0.5).time, 0.5);
  assert.deepEqual([...batch.states], [0.75, 0.25, 1.875, 1.125]);
  batch.dispose();
});

test("concentrations and amounts scale the same local update by volume", async () => {
  const engine = await createSde();
  for (const [coordinates, expected] of [
    ["native", [1.75, 1.75]], ["concentration", [1.75, 1.5]], ["amount", [1.75, 6]],
  ]) {
    const batch = engine.prepare({ ...packed, coordinates });
    batch.increments.fill(1);
    batch.step(0, 0.25);
    assert.deepEqual([...batch.states], expected);
    batch.dispose();
  }
});

test("permutations preserve noise for distinct full-width 64-bit element IDs", async () => {
  const engine = await createSde();
  const max = 2n ** 64n - 1n;
  assert.throws(() => engine.prepare({ ...packed, element_ids: [1, 1] }), /duplicate/);
  assert.throws(() => engine.prepare({ ...packed, element_ids: [1, 2 ** 53] }), /safe integer/);
  function advance(ids) {
    const batch = engine.prepare({ ...packed, element_ids: ids });
    assert.throws(() => batch.stepSeeded(0, 0.25, max + 1n, 0), RangeError);
    assert.equal(batch.stepSeeded(0, 0.25, max, max).time, 0.25);
    const values = [...batch.states];
    batch.dispose();
    return values;
  }
  const values = advance([max, max - 1n]);
  assert.notEqual(values[0], values[1]);
  assert.deepEqual(values, advance([max - 1n, max]).reverse());
});

test("fresh views survive memory growth and released batches cannot affect live models", async () => {
  const engine = await createSde();
  const batch = engine.prepare(packed);
  const previous = batch.states;
  previous[1] = 2;
  engine.simulate({ model, options: { ...options, dt: 1 / 256, trajectories: 64 } });
  assert.notEqual(batch.states.buffer, previous.buffer);
  batch.increments.fill(0.5);
  batch.step(0, 0.25);
  assert.deepEqual([...batch.states], [1.5, 2.25]);
  const other = engine.prepare({ ...packed, model: { ...model, initial: 4 } });
  batch.dispose();
  const replacement = engine.prepare(packed);
  assert.notEqual(batch.info.handle, replacement.info.handle);
  assert.throws(() => batch.states, /released/);
  assert.throws(() => batch.step(0, 1), /released/);
  assert.throws(() => batch.dispose(), /released/);
  other.step(0, 0.5);
  assert.deepEqual([...other.states], [3, 3]);
  assert.deepEqual([...replacement.states], [1, 1]);
  replacement.dispose();
  other.dispose();
});

test("the raw ABI rejects stale handles after preparing another batch", async () => {
  const { instance } = await WebAssembly.instantiate(bytes);
  const wasm = instance.exports;
  function prepare() {
    const data = new TextEncoder().encode(JSON.stringify(packed));
    const ptr = wasm.sde_alloc(data.length);
    new Uint8Array(wasm.memory.buffer, ptr, data.length).set(data);
    assert.equal(wasm.sde_prepare(ptr, data.length), 0);
    const output = new Uint8Array(wasm.memory.buffer, wasm.sde_output_ptr(), wasm.sde_output_len());
    const { handle } = JSON.parse(new TextDecoder().decode(output));
    wasm.sde_free(ptr, data.length);
    return handle;
  }
  const old = prepare();
  assert.equal(wasm.sde_batch_release(old), 0);
  const current = prepare();
  assert.equal(wasm.sde_batch_state_ptr(old), 0);
  assert.equal(wasm.sde_batch_increment_len(old), 0);
  assert.equal(wasm.sde_batch_step(old, 0, 0.25), 1);
  assert.equal(wasm.sde_batch_release(old), 1);
  assert.equal(wasm.sde_batch_step(current, 0, 0.25), 0);
  assert.equal(wasm.sde_batch_release(current), 0);
});
