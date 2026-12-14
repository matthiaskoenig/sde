import { format, heatmap, plot } from "./charts.mjs";
import { renderEquations } from "./equations.mjs";

const $ = id => document.getElementById(id);
const examples = {
  ou: ["Ornstein-Uhlenbeck", "Noise perturbs a state that relaxes toward a long-term mean."],
  geometric_brownian: ["Geometric Brownian", "Growth and noise both scale with the current state."],
  transfer: ["Conserved transfer", "A shared noise source moves material between A and B while preserving their sum."],
  spatial_lattice: ["Spatial field", "A central pulse spreads through 21 adjacent elements with no flux across the ends."],
  stiff_ou: ["Stiff OU", "Fast relaxation makes the drift implicit method useful at larger step sizes."],
  stratonovich: ["Stratonovich", "Multiplicative noise is interpreted in the Stratonovich sense."],
};
const namespace = "urn:sbmlsim:sde:0";
const worker = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
let ready = false;
let result;
let pending;
let revision = 0;
let timer;
let queued = false;
let example = "ou";
let loading;
let xml = "";
let custom = false;
const spatial = () => !custom && example === "spatial_lattice";
const ou = () => !custom && ["ou", "stiff_ou"].includes(example);

function status(text, available = false) {
  $("status").textContent = text;
  $("status").classList.toggle("ready", available);
}

function fail(message) {
  $("error").hidden = false;
  $("error").textContent = message;
  $("output").hidden = $("variable").hidden = true;
  status(ready ? "Check inputs" : "Load failed");
}

// A slider changes attribute values only. Keep the other lines and the scroll
// position intact, especially in the 21-element lattice document.
function xmlViewer(tags) {
  let previous = [];
  return source => {
    xml = source;
    const tokens = xml.match(/<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>|<\?[\s\S]*?\?>|<(?:[^>"']|"[^"]*"|'[^']*')*>|[^<]+/g) ?? [];
    if (tokens.length === previous.length) {
      tokens.forEach((token, i) => {
        if (previous[i] !== token) $("xml").childNodes[i].textContent = token;
      });
    } else {
      const fragment = document.createDocumentFragment();
      let depth = 0;
      for (const token of tokens) {
        const element = token.match(/^<(\/?)([^\s/>!?]+)/);
        const highlighted = depth > 0 || (element && tags.has(element[2]));
        if (element) {
          if (element[1]) {
            if (depth > 0) depth--;
          } else if (highlighted && !/\/\s*>$/.test(token)) {
            depth++;
          }
        }
        if (!token.startsWith("<") && !highlighted) {
          fragment.append(document.createTextNode(token));
          continue;
        }
        const span = document.createElement("span");
        if (highlighted) span.className = "sde";
        span.textContent = token;
        fragment.append(span);
      }
      $("xml").replaceChildren(fragment);
      $("extension").disabled = !$("xml").querySelector(".sde");
    }
    previous = tokens;
  };
}

function addParameter(node, attribute, update) {
  const id = node.getAttribute("id");
  const names = {
    x: "Initial value", x10: "Center x10", A: "Initial A", B: "Initial B",
    mu: ou() || spatial() ? "Mean μ" : "Drift μ", tau: "Time scale τ",
    sigma: "Noise σ", rate: "Transfer rate", transport: "Transport",
  };
  const label = custom ? id : names[id] ?? id;
  const row = document.createElement("div");
  const title = document.createElement("label");
  const number = document.createElement("input");
  if (!custom) number.name = id;
  number.id = title.htmlFor = "parameter-" + id;
  title.textContent = label;
  number.type = "number";
  number.required = true;
  number.step = "any";
  number.value = node.getAttribute(attribute);
  if (!custom && ["sigma", "rate", "transport"].includes(id)) number.min = 0;
  if (!custom && id === "tau") number.min = 0.000001;
  const range = document.createElement("input");
  range.type = "range";
  range.setAttribute("aria-label", label + " slider");
  const limit = Math.max(2, Math.ceil(Math.abs(number.valueAsNumber) * 2));
  range.min = number.min || -limit;
  range.max = limit;
  range.step = "any";
  function sync() {
    if (!number.validity.valid) return;
    range.min = Math.min(Number(range.min), number.valueAsNumber);
    range.max = Math.max(Number(range.max), number.valueAsNumber);
    range.value = number.value;
    node.setAttribute(attribute, number.value);
    update();
  }
  range.value = number.value;
  number.oninput = sync;
  range.oninput = () => {
    number.value = Number(range.valueAsNumber.toFixed(3));
    if (number.min && number.valueAsNumber < Number(number.min)) number.value = number.min;
    sync();
  };
  row.append(title, number, range);
  $("parameters").append(row);
}

function installModel(source, edited = false) {
  const doc = new DOMParser().parseFromString(source, "application/xml");
  const root = doc.documentElement;
  const model = root.getElementsByTagNameNS(root.namespaceURI, "model")[0];
  if (root.localName !== "sbml" || !model || doc.querySelector("parsererror")) {
    throw new Error("Provide a well-formed SBML document containing a model.");
  }
  invalidate();
  custom = edited;
  $("title").textContent = edited ? model.getAttribute("id") || "Custom model" : examples[example][0];
  $("description").textContent = edited ? "Running the edited SBML document." : examples[example][1];
  $("output").hidden = $("variable").hidden = $("error").hidden = true;
  $("state").replaceChildren();
  $("parameters").replaceChildren();
  const extensions = Array.from(doc.getElementsByTagNameNS(namespace, "*"));
  const displayXML = xmlViewer(new Set(extensions.map(node => node.tagName)));
  const displayEquations = () => {
    renderEquations(model, $("equation-list"));
    $("equations").hidden = !$("equation-list").childElementCount;
  };
  const heun = extensions.some(node => node.getAttribute("integral") === "stratonovich");
  for (const option of $("method").options) {
    option.disabled = option.hidden = (option.value === "euler_heun") !== heun;
  }
  $("method").value = heun ? "euler_heun" :
    example === "stiff_ou" && !edited ? "drift_implicit_euler_maruyama" : "euler_maruyama";

  const declaration = source.match(/^<\?xml[^>]+>\s*/)?.[0] ?? "";
  const update = () => {
    // XMLSerializer includes the declaration in some browsers and omits it in others.
    const body = new XMLSerializer().serializeToString(doc).replace(/^<\?xml[^>]+>\s*/, "");
    displayXML(declaration + body);
    displayEquations();
  };
  for (const list of model.children) {
    if (!["listOfParameters", "listOfSpecies"].includes(list.localName)) continue;
    for (const node of list.children) {
      if (!["parameter", "species"].includes(node.localName)) continue;
      if (spatial() && node.getAttribute("constant") === "false" && node.id !== "x10") continue;
      const attr = ["value", "initialAmount", "initialConcentration"].find(key => node.hasAttribute(key));
      if (attr) addParameter(node, attr, update);
    }
  }
  displayXML(source);
  displayEquations();
  $("source").querySelector("pre").scrollTop = 0;
  for (const id of ["edit", "copy", "download"]) $(id).disabled = false;
  simulate();
}

async function chooseModel(id) {
  invalidate();
  loading?.abort();
  loading = new AbortController();
  const { signal } = loading;
  example = id;
  xml = "";
  $("equations").hidden = true;
  $("equation-list").replaceChildren();
  $("xml").textContent = "Loading SBML…";
  $("title").textContent = examples[id][0];
  $("description").textContent = examples[id][1];
  $("parameters").replaceChildren();
  $("output").hidden = $("variable").hidden = $("error").hidden = true;
  for (const action of ["edit", "copy", "download", "extension", "run"]) $(action).disabled = true;
  try {
    const response = await fetch(`../examples/${id}.xml`, { signal });
    if (!response.ok) throw new Error(`Could not load ${id}.xml (HTTP ${response.status}).`);
    const source = await response.text();
    if (!signal.aborted) installModel(source);
  } catch (error) {
    if (signal.aborted) return;
    $("xml").textContent = "";
    $("edit").disabled = false;
    fail(error.message);
  }
}

// A worker runs one synchronous simulation at a time. Invalidate its result as
// soon as an edit starts and read the newest settings when it becomes free.
function invalidate() {
  clearTimeout(timer);
  revision++;
  queued = false;
}

function simulate(scroll = false) {
  invalidate();
  if (!ready || !xml) return;
  if (!$("controls").checkValidity()) {
    fail("Complete the highlighted fields to resume the simulation. The XML keeps the last valid values.");
    return;
  }
  if (pending) {
    queued = true;
    return;
  }
  const model = { kind: "sbml", xml };
  const options = {
    t_start: 0, t_end: $("end").valueAsNumber, dt: $("dt").valueAsNumber,
    trajectories: $("paths").valueAsNumber, seed: $("seed").valueAsNumber, method: $("method").value,
  };
  if (Math.ceil(options.t_end / options.dt + 1) * options.trajectories > 100000) {
    fail("For this demo, keep the total below 100,000 samples. Reduce paths or increase the step size.");
    return;
  }
  pending = { revision, scroll, options, methodLabel: $("method").selectedOptions[0].textContent };
  status("Simulating");
  $("error").hidden = true;
  $("run").disabled = true;
  $("run").textContent = "Simulating…";
  worker.postMessage({ model, options });
}

function draw() {
  if (!result || $("output").hidden) return;
  const index = $("state").selectedIndex;
  $("axis").textContent = result.model.state_ids[index];
  $("axis").hidden = result.model.state_ids.length > 1;
  const count = Math.min(12, result.paths.length);
  $("sample").textContent = `${count} sample path${count === 1 ? "" : "s"}`;
  const variance = result.variance.at(-1)[index];
  $("mean").textContent = format(result.mean.at(-1)[index]);
  $("variance").textContent = format(variance);
  $("sd").textContent = format(Math.sqrt(variance));
  plot($("chart"), result, index, count);
  $("field").hidden = !spatial();
  if (spatial()) heatmap($("heat"), result);
}

worker.onmessage = ({ data }) => {
  if (data.ready) {
    ready = true;
    if (data.version) {
      $("release-version").textContent = data.version;
      $("release-version").href = `https://github.com/matthiaskoenig/sde/releases/tag/v${encodeURIComponent(data.version)}`;
    }
    $("run").disabled = !xml;
    status("WASM ready", true);
    simulate();
    return;
  }
  if (!pending) return fail(data.error);
  const { options, methodLabel, revision: submitted, scroll } = pending;
  pending = null;
  $("run").disabled = !ready || !xml;
  $("run").textContent = "Run simulation";
  if (queued) return simulate();
  if (submitted !== revision) return;
  if (data.error) return fail(data.error);
  result = data.result;
  if (ou()) {
    $("description").textContent = options.dt < 2 * $("parameter-tau").valueAsNumber ? examples[example][1]
      : options.method === "euler_maruyama"
        ? "At this step size the explicit drift fails to decay. Try drift-implicit EM or reduce the step size."
        : "Implicit drift stays stable even when the step spans several relaxation times. Use a smaller step to resolve fluctuations accurately.";
  }
  const ids = result.model.state_ids;
  const old = $("state").value;
  $("state").replaceChildren(...ids.map(id => new Option(id, id)));
  $("state").value = ids.includes(old) ? old : ids[spatial() ? 10 : 0];
  $("variable").hidden = ids.length < 2;
  $("output").hidden = false;
  $("caption").textContent = `${methodLabel} · Seed ${options.seed} · ${result.paths.length} paths · ${result.times.length} time points. Shading represents one standard deviation across all paths.`;
  draw();
  status("WASM ready", true);
  if (scroll && matchMedia("(max-width: 740px)").matches && scrollY > 200) $("title").scrollIntoView();
};
worker.onerror = () => {
  ready = false;
  $("run").disabled = true;
  fail("The simulation worker stopped. Reload this page to restart it.");
};
for (const [id, [title]] of Object.entries(examples)) {
  const label = document.createElement("label");
  const input = document.createElement("input");
  input.type = "radio";
  input.name = "kind";
  input.value = id;
  input.checked = id === example;
  input.onchange = () => chooseModel(id);
  const span = document.createElement("span");
  span.textContent = title;
  label.append(input, span);
  $("models").append(label);
}
$("settings").oninput = () => {
  invalidate();
  timer = setTimeout(simulate, 150);
};
$("controls").onsubmit = event => {
  event.preventDefault();
  simulate(true);
};
$("shuffle").onclick = () => {
  $("seed").value = crypto.getRandomValues(new Uint32Array(1))[0];
  simulate();
};
$("extension").onclick = () => {
  const pre = $("xml").parentElement;
  pre.scrollTop = $("xml").querySelector(".sde").offsetTop - 12;
};
$("reset").onclick = () => chooseModel(example);
$("edit").onclick = () => {
  $("draft").value = xml;
  $("xml-error").textContent = "";
  $("editor").showModal();
};
$("cancel").onclick = () => $("editor").close();
$("apply").onclick = () => {
  try {
    installModel($("draft").value, true);
    $("editor").close();
  } catch (error) {
    $("xml-error").textContent = error.message;
  }
};
$("copy").onclick = async () => {
  try {
    await navigator.clipboard.writeText(xml);
    $("copy").textContent = "Copied";
    setTimeout(() => { $("copy").textContent = "Copy"; }, 1600);
  } catch {
    $("edit").click();
    $("draft").select();
    $("xml-error").textContent = "Clipboard access unavailable. Copy the selected XML manually.";
  }
};
$("download").onclick = () => {
  const link = document.createElement("a");
  link.download = custom ? "model.xml" : example + ".xml";
  link.href = URL.createObjectURL(new Blob([xml], { type: "application/xml" }));
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
};
$("state").onchange = draw;
new ResizeObserver(draw).observe($("chart"));
chooseModel(example);
