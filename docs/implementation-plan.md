# SDE implementation plan

## Goal

Build a standalone Rust package with Python and WebAssembly bindings. The same numerical
kernel must support annotated SBML models, interactive browser examples, and local reaction
systems embedded in voxstrata spatial elements. Integrate the package into sbmlsim-core
after the standalone contracts and numerical behavior are validated.

The design follows [the SBML SDE draft](SBML%20SDE%20Draft%20Specification.docx).
SUNDIALS is an optional future provider of nonlinear and linear solves, not the owner of
Brownian noise or a replacement for an SDE integration method.

## Architecture

| Package | Responsibility |
| --- | --- |
| `sde-core` | Generic numerical methods, externally driven stepping, seeded noise, ensembles |
| `sde-sbml` | Strict supported SBML subset, annotation parsing, deterministic coefficient evaluation |
| `sde-spatial` | Atomic packed element stepping, volume scaling, and Voxstrata concentration lanes |
| `sde-sundials` | Optional native KINSOL nonlinear solver using a vendored serial subset |
| `sde-sbmlsim` | Optional sbmlsim-core compiler bridge for native coefficient kernels |
| `sde-api` | Shared versioned JSON requests, examples, validation, results |
| `sde-wasm` | Import-free WebAssembly ABI used by browsers and Node |
| `sde-python` | PyO3 extension with a typed Python facade |
| `js` | JavaScript host, actual WASM integration tests, embeddable stepping |
| `web` | Interactive examples executed in a Web Worker using the Rust WASM artifact |

Keep the numerical kernel independent of SBML, web APIs, Python, mesh storage, global random
state, and SUNDIALS. A host supplies coefficient functions and can supply each Wiener increment.
Store each reaction's noise as one channel, shared by every participating state.

## Phase 1: complete executable slice

- [x] Create the workspace, Python packaging, JS build, CI, and documentation entry points.
- [x] Implement fixed-step Itô Euler-Maruyama with general rectangular diffusion matrices.
- [x] Implement Stratonovich Euler-Heun with explicit interpretation validation.
- [x] Expose an allocation-reusing stepper accepting caller-owned state and Wiener increments.
- [x] Add independently seeded trajectory and element noise streams.
- [x] Add deterministic replay, finite-value checks, work and output allocation limits.
- [x] Add OU, geometric Brownian motion, conservative transfer, and spatial lattice examples.
- [x] Read a deliberately small, validated SBML subset with namespaced SDE annotations.
- [x] Execute the same request contract through Rust, Python, Node, and the browser.
- [x] Validate actual Python wheels and the built WASM artifact, not surrogate solvers.
- [x] Add an interactive page with parameter controls, sample paths, ensemble moments,
  conservation diagnostics, and a spatial example.

Phase 1 deliberately uses fixed steps. Its timestep is a numerical approximation parameter,
not an error tolerance. Population variance describes the ensemble, not uncertainty in the
estimated mean. Methods do not clip negative states or infer chemical noise from net fluxes.

## SBML semantics

Use the private namespace `urn:sbmlsim:sde:0` in `<annotation>` for now. It is an experimental
format, not a standardized SBML package. Normalize future package elements into the same
typed representation. On kinetic laws and rate rules, the container is `sde:stochastic`, with
an `integral` attribute of `ito` or `stratonovich`, and optional `sde:driftTerm` and
`sde:diffusionTerm` MathML children.

An annotated owner replaces its core math in SDE mode. An omitted annotated drift is zero;
an omitted annotated diffusion is zero. Unannotated owners retain deterministic core math.
Preserve core math as a separately authored ODE fallback when adding ODE mode in sbmlsim-core.
Do not treat core math as an exact equation for the ensemble mean.

Each reaction with a diffusion term supplies one independent Wiener channel. Apply the same increment
with the reaction's signed stoichiometry to all participating species. Each annotated rate
rule with a diffusion term supplies one independent channel. Equal formulas do not create shared channels.
The diffusion expression is the coefficient multiplying `dW`, not a variance or random draw.
Reaction coefficients use extent per square root of time; state coefficients use the state
quantity per square root of time. Formula evaluation must never draw random numbers.

The initial reader supports constant compartments and parameters, reaction species stored
as amounts, local kinetic parameters, and supported rate rules. Unsupported semantics must
produce errors naming the construct, not a silently simplified simulation. In particular,
stochastic compartment volumes, assignment and algebraic rules, events, delay, `rateOf`,
distributions in coefficient expressions, unsupported required packages, and mixed
interpretations require explicit rejection until implemented.

## Spatial embedding and voxstrata

A local system has no ownership of mesh layout, transport, global time, or scheduler. The
host can alternate transport and local SDE steps, or supply a coupled drift across elements.
The coupled lattice example uses no-flux boundaries, nearest-neighbor transport and local
Wiener channels. The packed adapter additionally uses Voxstrata's CPU concentration lane
layout: free tissue first, graph nodes afterward. An opt-in executable exercises actual
Voxstrata transport with local conservative SDE reactions. It does not own mesh generation
or commit lane buffers back to a running transport object automatically.

The Rust stepper and packed Python/WASM APIs accept caller-owned states and increments.
Prepared batches retain scratch per worker and derive noise from stable element IDs and
explicit interval indices. Python uses float64 buffers and WASM exposes Float64Array views.
No element uses individual JSON calls. Volume scaling is explicit and supported for
unit-reference density-dependent local models. General SBML uses native quantity semantics.

Specify physical noise scaling separately from transport discretization. For chemical
Langevin models in concentration coordinates, volume changes the noise amplitude. Refining
the mesh must not reuse unchanged noise amplitudes automatically. Local independent noise,
shared environmental noise, stochastic transport, and spatially correlated forcing are
different models. Do not equate an SDE diffusion coefficient with spatial diffusion.

Adaptive transport or SDE step rejection must preserve the Brownian path. Introduce a
Brownian tree or bridges before supporting rejected or subdivided stochastic steps. A
conservative remeshing policy must specify how state and stochastic drivers transfer.

## Phase 2: numerical and spatial extensions

- [x] Add drift-implicit Euler-Maruyama using the residual
  `z - x - h*f(t+h,z) - G(t,x)*dW = 0`, with Jacobian `I - h*J_f`.
- [x] Supply a nonlinear solver trait, with Rust and optional SUNDIALS implementations.
- [x] Keep each Wiener increment fixed during Newton and line-search iterations.
- [x] Add sparse diffusion application and packed buffer batch stepping for spatial elements.
- [ ] Add Brownian path subdivision, coupled coarse/fine paths, and adaptive SDE error control.
- [ ] Add scheduled events, then explicitly defined stochastic state-trigger semantics.
- [ ] Add scalar and verified commutative Milstein methods before general Lévy-area methods.
- [ ] Add named shared channels and optional correlated noise with validated covariance.
- [x] Add voxel volume-aware chemical Langevin examples and a conservative transport smoke test.
- [ ] Quantify transport splitting convergence against coupled reference solutions.

## Phase 3: sbmlsim-core integration

The executable adapter currently lives in `integrations/sbmlsim-core`, pinned to the latest
released sbmlsim-core tag. It compiles separate stochastic and deterministic fallback modes,
exposes native kernels through Rust and optional Python features, and keeps upstream ABI
changes separate. See [the compiled model interface](sbmlsim.md).

- [x] Share typed annotation and coefficient ownership parsing with the standalone reader.
- [x] Compile stochastic drift and sparse diffusion selections through sbmlsim-core IR.
- [x] Use compiled native drift, analytic Jacobians and fixed-compartment quantity conversions.
- [x] Expose optional compiled models through shared requests and Python prepared batches.
- [x] Keep authored core rates available as an explicit deterministic fallback.
- [ ] Add compiled coefficient kernels to the browser/WASM model host.

Upstream integration and broader SBML semantics:

- [ ] Extend SBML model types and normalize annotations into typed SDE definitions.
- [ ] Compile stochastic drift separately from core ODE rates.
- [ ] Lower reaction channel contributions with stoichiometry and SBML conversion factors.
- [ ] Compile drift, diffusion application, and optional drift Jacobians into native/WASM kernels.
- [ ] Version model capabilities and ABI; reject unsupported stochastic features at load time.
- [ ] Reuse initialization, selections, parameter updates, and ensemble infrastructure.
- [ ] Keep initial distribution draws, event ordering, and SDE noise in separate seed domains.
- [ ] Add concentration transformations for stochastic volumes only with correct Itô terms.
- [ ] Extend events, delays, algebraic constraints, and sensitivities with explicit SDE semantics.

## Validation and release gates

Validate the end-user path from annotated XML through installed Python and built WASM to
simulation output. Check exact conservation for a shared reaction channel, analytic OU and
GBM moments with fixed seeds and statistically justified tolerances, deterministic replay,
general non-diagonal noise, method/interpretation mismatches, and invalid input errors.
Use common Wiener paths for strong convergence checks; independent samples do not measure
pathwise error. Compare distributions and moments against Julia StochasticDiffEq separately.

Run Rust formatting, clippy with warnings denied, tests, and rustdoc. Build and install a
Python wheel before running Python tests. Run Node tests against the compiled WASM binary.
Test browser examples for console errors, controls, worker behavior, and mobile layout.
Document numerical limitations and unsupported SBML semantics next to examples.

Keep generated artifacts generated by build tools. Check in dependency locks. Build on
supported platforms in CI, assemble static documentation and the interactive page for
GitHub Pages, and keep publication as a separate release action.
