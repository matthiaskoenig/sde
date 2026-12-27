const defaultURL = new URL("./runtime/sde.wasm", import.meta.url);
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });

async function readModule(url) {
  if (typeof process !== "undefined" && process.versions?.node) {
    const source = new URL(url, import.meta.url);
    if (source.protocol === "file:") {
      const { readFile } = await import("node:fs/promises");
      return readFile(source);
    }
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Could not load SDE module (HTTP ${response.status})`);
  return response.arrayBuffer();
}

/** Create an isolated instance. Calls after initialization are synchronous. */
export async function createSde({ url = defaultURL, bytes } = {}) {
  const { instance } = await WebAssembly.instantiate(bytes ?? await readModule(url), {});
  const wasm = instance.exports;

  function result(status) {
    // Operations can grow memory, detaching any views created before the call.
    const view = new Uint8Array(wasm.memory.buffer, wasm.sde_output_ptr(), wasm.sde_output_len());
    const value = JSON.parse(decoder.decode(view));
    if (status !== 0) throw new Error(value.error);
    return value;
  }

  function invoke(operation, request) {
    const json = JSON.stringify(request, (_key, value) => typeof value === "bigint" ? value.toString() : value);
    if (!json) throw new TypeError("Expected a JSON request");
    const data = encoder.encode(json);
    const ptr = wasm.sde_alloc(data.length);
    if (!ptr) throw new RangeError("Cannot allocate SDE request (8 MiB maximum)");
    try {
      new Uint8Array(wasm.memory.buffer, ptr, data.length).set(data);
      return result(operation(ptr, data.length));
    } finally {
      wasm.sde_free(ptr, data.length);
    }
  }

  function uint64(value, name) {
    if (typeof value === "number" && !Number.isSafeInteger(value)) {
      throw new RangeError(`${name} must be a safe integer or BigInt`);
    }
    const integer = BigInt(value);
    if (integer < 0n || integer > 0xffffffffffffffffn) throw new RangeError(`${name} must fit an unsigned 64-bit integer`);
    return integer;
  }

  function prepare(request) {
    if (request?.element_ids?.some(id => typeof id === "number" && !Number.isSafeInteger(id))) {
      throw new RangeError("element IDs must be safe integers or BigInt");
    }
    const info = invoke(wasm.sde_prepare, request);
    const handle = info.handle;
    let active = true;
    function check() { if (!active) throw new Error("Batch has been released"); }
    return {
      info,
      get states() {
        check();
        return new Float64Array(wasm.memory.buffer, wasm.sde_batch_state_ptr(handle), wasm.sde_batch_state_len(handle));
      },
      get increments() {
        check();
        return new Float64Array(wasm.memory.buffer, wasm.sde_batch_increment_ptr(handle), wasm.sde_batch_increment_len(handle));
      },
      step(time, dt) { check(); return result(wasm.sde_batch_step(handle, time, dt)); },
      stepSeeded(time, dt, seed, stepIndex) {
        check();
        return result(wasm.sde_batch_step_seeded(handle, time, dt, uint64(seed, "seed"), uint64(stepIndex, "step index")));
      },
      dispose() { check(); result(wasm.sde_batch_release(handle)); active = false; },
    };
  }

  return {
    about: () => result(wasm.sde_about()),
    modelInfo: model => invoke(wasm.sde_model_info, model),
    simulate: request => invoke(wasm.sde_simulate, request),
    step: request => invoke(wasm.sde_step, request),
    prepare,
  };
}
