const MATH = "http://www.w3.org/1998/Math/MathML";
const SDE = "urn:sbmlsim:sde:0";

function math(name, ...parts) {
  const node = document.createElementNS(MATH, name);
  node.append(...parts);
  return node;
}

const op = text => math("mo", text);
const row = (...parts) => math("mrow", ...parts);
const group = node => row(op("("), node, op(")"));
const greek = new Map([["mu", "μ"], ["sigma", "σ"], ["tau", "τ"]]);

function differential(variable) {
  const d = math("mi", "d");
  d.setAttribute("mathvariant", "normal");
  return row(d, variable);
}

function symbol(id) {
  const index = /^x(0|[1-9]\d*)$/.exec(id);
  return index ? math("msub", math("mi", "x"), math("mn", index[1])) : math("mi", greek.get(id) ?? id);
}

function number(text) {
  if (!text || !Number.isFinite(Number(text))) throw new Error("Expected a finite number.");
  return math("mn", text.replace(/^-/, "−"));
}

function children(node, name, ns = node.namespaceURI) {
  return Array.from(node.children).filter(el => el.namespaceURI === ns && (!name || el.localName === name));
}

function items(parent, list, name) {
  return children(parent, list).flatMap(container => children(container, name));
}

// The minimum precedence comes from the surrounding operation. Fractions,
// radicals and superscripts have their own visual grouping in Presentation MathML.
const SUM = 1, PRODUCT = 2, SIGN = 3, POWER = 4, ATOM = 5;

function coefficient(term, bindings, referenced) {
  const root = term.firstElementChild;
  if (term.childElementCount !== 1 || root.namespaceURI !== MATH ||
      root.localName !== "math" || root.childElementCount !== 1) {
    throw new Error(`${term.localName} needs one MathML expression.`);
  }
  let remaining = 8192;
  function render(node, minimum, depth) {
    if (depth > 64 || --remaining < 0) throw new Error("MathML expression exceeds the size or depth limit.");
    if (node.namespaceURI !== MATH) throw new Error("Expected MathML.");
    const name = node.localName;
    if (name !== "apply") {
      const text = node.textContent.trim();
      if (node.childElementCount) throw new Error(`Unexpected children in ${name}.`);
      if (name === "ci") {
        const binding = bindings.get(text);
        if (!binding) throw new Error(`Unknown symbol ${text}.`);
        if (binding.localName === "localParameter" ||
            (binding.localName === "parameter" && ["true", "1"].includes(binding.getAttribute("constant")))) {
          referenced.set(text, binding.getAttribute("value"));
        }
        return symbol(text);
      }
      if (name === "cn" && [null, "real", "integer"].includes(node.getAttribute("type"))) {
        const value = number(text);
        return /^[+-]/.test(text) && minimum > SUM ? group(value) : value;
      }
      if (name === "csymbol" && node.getAttribute("definitionURL") === "http://www.sbml.org/sbml/symbols/time") {
        return math("mi", "t");
      }
      if (name === "pi" || name === "exponentiale") return math("mi", name === "pi" ? "π" : "e");
      throw new Error(`Unsupported MathML element ${name}.`);
    }

    const [operator, ...args] = node.children;
    if (operator?.namespaceURI !== MATH || operator.childElementCount) throw new Error("Invalid MathML operator.");
    const kind = operator.localName;
    const arg = (i, prec = 0) => render(args[i], prec, depth + 1);
    const wrap = (expr, prec) => minimum > prec ? group(expr) : expr;
    if ((kind === "plus" || kind === "times") && args.length) {
      if (args.length === 1) return arg(0, minimum);
      const prec = kind === "plus" ? SUM : PRODUCT;
      const result = row(arg(0, prec));
      for (let i = 1; i < args.length; i++) result.append(op(kind === "plus" ? "+" : "·"), arg(i, prec));
      return wrap(result, prec);
    }
    if (args.length === 2) {
      if (kind === "minus") return wrap(row(arg(0, SUM), op("−"), arg(1, PRODUCT)), SUM);
      if (kind === "divide") return math("mfrac", arg(0), arg(1));
      if (kind === "power") return wrap(math("msup", arg(0, ATOM), arg(1)), POWER);
    }
    if (args.length === 1) {
      if (kind === "minus") return wrap(row(op("−"), arg(0, POWER)), SIGN);
      if (kind === "root") return math("msqrt", arg(0));
      if (kind === "abs") return row(op("|"), arg(0), op("|"));
      if (["exp", "ln", "sin", "cos"].includes(kind)) {
        return wrap(row(math("mi", kind), group(arg(0))), POWER);
      }
    }
    throw new Error(`Unsupported MathML operator or argument count: ${kind} (${args.length}).`);
  }
  return render(root.firstElementChild, PRODUCT, 1);
}

function equation(owner, globals) {
  const wrappers = children(owner, "annotation").flatMap(el => children(el, "stochastic", SDE));
  if (children(owner, null, SDE).length) wrappers.push(owner);
  if (!wrappers.length) return null;

  const reaction = owner.localName === "kineticLaw";
  const id = reaction ? owner.parentElement.getAttribute("id") : owner.getAttribute("variable");
  const block = document.createElement("div");
  block.className = "equation";
  const heading = document.createElement("h4");
  heading.textContent = reaction ? `Reaction ${id} (extent)` : `Rate rule for ${id}`;
  block.append(heading);
  try {
    if (wrappers.length !== 1) throw new Error("Multiple SDE definitions.");
    const [container] = wrappers;
    const integral = container.getAttribute("integral") ?? owner.getAttributeNS(SDE, "integral");
    if (!["ito", "stratonovich"].includes(integral)) throw new Error("Expected Itô or Stratonovich integration.");
    const stratonovich = integral === "stratonovich";
    heading.append(stratonovich ? " · Stratonovich" : " · Itô");
    const locals = items(owner, "listOfLocalParameters", "localParameter");
    const bindings = locals.length ? new Map(globals) : globals;
    for (const local of locals) bindings.set(local.getAttribute("id"), local);
    const referenced = new Map();
    const terms = new Map();
    for (const term of children(container, null, SDE)) {
      const name = term.localName;
      if (!["driftTerm", "diffusionTerm"].includes(name) || terms.has(name)) {
        throw new Error(`Unexpected or repeated SDE term ${name}.`);
      }
      terms.set(name, coefficient(term, bindings, referenced));
    }
    if (!terms.size) throw new Error("Missing SDE terms.");

    const state = reaction ? math("msub", math("mi", "ξ"), symbol(id)) : symbol(id);
    const formula = math("math", differential(state), op("="));
    formula.setAttribute("displaystyle", "true");
    // Missing coefficients are zero. Omit their contributions, including any
    // absent noise channel. Core fallback math never enters an annotated SDE.
    if (terms.has("driftTerm")) formula.append(terms.get("driftTerm"), differential(math("mi", "t")));
    if (terms.has("diffusionTerm")) {
      if (terms.has("driftTerm")) formula.append(op("+"));
      formula.append(terms.get("diffusionTerm"));
      if (stratonovich) formula.append(op("∘"));
      formula.append(differential(math("msub", math("mi", "W"), symbol(id))));
    }
    block.append(formula);
    if (referenced.size) {
      const values = document.createElement("div");
      values.className = "equation-parameters";
      for (const [name, value] of referenced) {
        if (values.childElementCount) values.append(", ");
        values.append(math("math", symbol(name), op("="), number(value)));
      }
      block.append(values);
    }
  } catch (error) {
    const message = document.createElement("p");
    message.className = "equation-error";
    message.textContent = error.message;
    block.replaceChildren(heading, message);
  }
  return block;
}

export function renderEquations(model, target) {
  const globals = new Map();
  for (const [list, name] of [["listOfParameters", "parameter"], ["listOfSpecies", "species"], ["listOfCompartments", "compartment"]]) {
    for (const node of items(model, list, name)) globals.set(node.getAttribute("id"), node);
  }
  const owners = items(model, "listOfReactions", "reaction").flatMap(node => children(node, "kineticLaw"));
  owners.push(...items(model, "listOfRules", "rateRule"));
  const fragment = document.createDocumentFragment();
  for (const owner of owners) {
    const block = equation(owner, globals);
    if (block) fragment.append(block);
  }
  target.replaceChildren(fragment);
}
