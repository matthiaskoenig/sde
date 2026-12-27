<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/brand/logo-dark.svg">
  <img src="docs/images/brand/logo.svg" alt="SDE" width="200" height="96">
</picture>

# SDE

[![CI](https://github.com/matthiaskoenig/sde/actions/workflows/ci.yml/badge.svg)](https://github.com/matthiaskoenig/sde/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/matthiaskoenig/sde?label=release)](https://github.com/matthiaskoenig/sde/releases/latest)
[![PyPI](https://img.shields.io/pypi/v/sde-core?label=pypi)](https://pypi.org/project/sde-core/)
[![npm](https://img.shields.io/npm/v/@konigmatt/sde-core?label=npm)](https://www.npmjs.com/package/@konigmatt/sde-core)
[![crates.io](https://img.shields.io/crates/v/sde-core?label=crates.io)](https://crates.io/crates/sde-core)
[![Docs](https://img.shields.io/badge/docs-online-blue.svg)](https://matthiaskoenig.github.io/sde/)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Stochastic differential equations in Rust, Python, and WebAssembly. One numerical kernel
runs seeded ensembles, reads experimental SBML annotations, and supports caller-controlled
local stepping for spatial simulations.

[![Open the SDE web app: parameter sliders, stochastic trajectories and highlighted SBML](docs/images/webapp.png)](https://matthiaskoenig.github.io/sde/web/)

[Open the interactive web app](https://matthiaskoenig.github.io/sde/web/) to adjust parameters
and explore the models directly in your browser.

The implementation provides fixed-step Itô Euler-Maruyama, drift-implicit Euler-Maruyama,
and Stratonovich Euler-Heun with dense or sparse rectangular diffusion matrices.
Each reaction has one shared Wiener channel,
so stochastic transfers preserve the reaction's stoichiometric balance.

## Install

| Language | Package | Install |
| --- | --- | --- |
| Python | [sde-core](https://pypi.org/project/sde-core/) on PyPI, imported as `sde` | `pip install sde-core` |
| JavaScript | [@konigmatt/sde-core](https://www.npmjs.com/package/@konigmatt/sde-core) on npm | `npm install @konigmatt/sde-core` |
| Rust | [sde-core](https://crates.io/crates/sde-core), [sde-sbml](https://crates.io/crates/sde-sbml), [sde-spatial](https://crates.io/crates/sde-spatial) and [sde-sundials](https://crates.io/crates/sde-sundials) on crates.io | `cargo add sde-core sde-sbml` |

The package names differ from the project name because `sde` belongs to other projects on
these registries. All packages of a release share one version.

## Try the interactive examples

```bash
npm --prefix js run build
uv sync --locked --only-dev
uv run --no-sync python scripts/build_site.py site
uv run --no-sync python -m http.server 8000 --bind 127.0.0.1 --directory site
```

Open [the examples](http://127.0.0.1:8000/web/) or
[the Zensical documentation](http://127.0.0.1:8000/). The browser runs
the compiled Rust module in a Web Worker. Examples include mean reversion, geometric Brownian motion,
conserved transfer, stiff drift, Stratonovich noise, and a spatial lattice with local noise and transport.
Each example runs the SBML shown beside its result. Parameter sliders update the XML and
rerun the model with the same seed. The complete SDE terms, including their MathML, are
highlighted in the source pane. Rendered SDE equations and parameter values appear beside
the XML and update with the model.

## Python

Install the [sde-core](https://pypi.org/project/sde-core/) distribution from PyPI. It provides
the `sde` module. Prebuilt wheels cover CPython 3.13 and newer on Linux, macOS and Windows.

```bash
pip install sde-core
```

To build and install the native package from this checkout instead:

```bash
uv sync --locked --only-dev
uv run --no-sync maturin develop --release
```

```python
from pathlib import Path
import sde

result = sde.simulate(
    Path("examples/transfer.xml").read_text(),
    method="euler_maruyama",
    t_end=2.0,
    dt=0.01,
    trajectories=32,
    seed=42,
)
print(result["model"]["state_ids"])
print(result["mean"][-1])
```

Paths have layout `[trajectory][time][state]`. Means and population variances have layout
`[time][state]`. Invalid inputs raise `ValueError`. See [the Python reference](docs/python.md).

For large samples, `sde.simulate_array` returns selected states at chosen output times as one
float64 array of shape trajectories × variables × times. It runs on all cores, and blocks of
trajectories requested with `first_trajectory` combine to the same sample bit for bit.

## Rust

Use `sde-core` for custom systems implementing `SdeSystem`, and `sde-sbml` for the supported
SBML subset. `sde-spatial` provides reusable element batches and the Voxstrata CPU lane
adapter. Add the published crates from [crates.io](https://crates.io/crates/sde-core):

```bash
cargo add sde-core sde-sbml
```

`sde-sundials` is published too. `sde-api` exposes the same typed requests used by Python and
JavaScript. It is not on crates.io, so depend on it by git tag. In this checkout, run:

```bash
cargo run -p sde-api --example sbml -- examples/transfer.xml
cargo run -p sde-core --example transport
cargo run -p sde-spatial --example spatial_transfer
cargo test --locked
```

`Stepper::step` receives caller-owned state and Wiener increments. It owns neither a global
clock nor a transport scheduler. This makes local SDE systems embeddable in voxstrata
elements and other spatial solvers. See [spatial embedding](docs/spatial.md).

Implicit drift uses portable Rust Newton by default. The optional `sde-sundials` crate uses
vendored SUNDIALS 7.9.0 KINSOL. Both keep Wiener increments fixed during nonlinear solves.
Build native Python features with:

```bash
uv run --no-sync maturin develop --release --features extension-module,sundials,compiled-sbml
```

The optional `compiled-sbml` feature exposes the [sbmlsim-core compiler adapter](docs/sbmlsim.md).
It generates native drift, analytic Jacobians, and sparse noise coefficients using the
released compiler. Default Python and WASM builds do not need a runtime C compiler.

## JavaScript and WASM

Install the [@konigmatt/sde-core](https://www.npmjs.com/package/@konigmatt/sde-core) package from npm. It includes
the compiled WebAssembly module.

```bash
npm install @konigmatt/sde-core
```

Import `createSde` from `"@konigmatt/sde-core"`. In this checkout, build the WebAssembly module, save
this as `run.mjs` in the repository root and run `node run.mjs`. For a browser, see
[JavaScript](docs/javascript.md).

```javascript
import { readFile } from "node:fs/promises";
import { createSde } from "./js/loader.mjs";

const xml = await readFile("examples/ou.xml", "utf8");
const engine = await createSde();
const result = engine.simulate({
  model: { kind: "sbml", xml },
  options: { method: "euler_maruyama", t_end: 2, dt: 0.01, trajectories: 32, seed: 42 },
});
console.log(result.mean.at(-1));
```

`engine.prepare(config)` exposes packed `Float64Array` state and increment buffers for
repeated local element updates. Python's `sde.PreparedBatch` uses contiguous float64 buffers
such as `array.array('d')`. Models are prepared once; individual elements do not use JSON.

The module has no browser imports and runs in browsers, Web Workers, and Node.
See [the JavaScript package](js/README.md).

## Documentation and scope

- [Documentation](https://matthiaskoenig.github.io/sde/)
- [Download annotated SBML examples](docs/sbml.md#download-an-example)
- [Implementation plan and sbmlsim-core integration](docs/implementation-plan.md)
- [SBML annotation format and supported subset](docs/sbml.md)
- [Spatial embedding and physical noise scaling](docs/spatial.md)
- [Implicit drift, nonlinear solvers, and sparse coefficients](docs/numerics.md)
- [Compiled sbmlsim-core models](docs/sbmlsim.md)
- [Development and verification](docs/development.md)
- [Draft SBML specification](docs/SBML%20SDE%20Draft%20Specification.docx)

This is an experimental standalone package. The SBML reader is intentionally restricted;
unsupported dynamic constructs produce errors. The annotation namespace is not an official
SBML package. Adaptive Brownian paths, stochastic events, and full SBML semantics remain
planned extensions. Compiled coefficients currently use native C; the WASM binding uses
the standalone annotation evaluator. The Voxstrata adapter operates on CPU concentration
lanes; the spatial host owns lane commits, transport, and interval scheduling.

Timestep controls approximation error. There is no adaptive error estimate or automatic
positivity enforcement. Population spread is not a confidence interval for the mean.
Repeat seeds with the same model, dependency versions, grid, and target for reproducibility;
cross-platform floating-point results can differ.

## Copyright and license

Copyright © 2026 [Matthias König](https://livermetabolism.com).

SDE is distributed under the [MIT License](LICENSE).
Vendored SUNDIALS code retains its [BSD 3-Clause License](crates/sundials/vendor/LICENSE)
and [upstream notices](crates/sundials/vendor/NOTICE).
The bundled [Public Sans](docs/stylesheets/fonts/OFL-PublicSans.txt) and
[JetBrains Mono](docs/stylesheets/fonts/OFL-JetBrainsMono.txt) fonts use the
SIL Open Font License 1.1.
