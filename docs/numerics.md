# Drift-implicit Euler-Maruyama

Use this fixed-step Itô method when fast drift makes explicit Euler-Maruyama
unstable. For a mean-reverting process with relaxation time `tau`, the drift
multiplies deviations from the mean by `1 / (1 + h/tau)`. This damps them even
for large positive steps. A large step can still bias the distribution.
Check accuracy by refining the grid with coupled Wiener increments.

## Example request

```json
{
  "model": {
    "kind": "ornstein_uhlenbeck",
    "mu": 0.0,
    "tau": 0.001,
    "sigma": 2.0,
    "initial": 1.0
  },
  "options": {
    "method": "drift_implicit_euler_maruyama",
    "dt": 0.01,
    "t_end": 0.1,
    "trajectories": 4,
    "seed": 42
  },
  "nonlinear_solver": "rust"
}
```

The default `rust` solver works in native builds and WebAssembly. A native
build with the `sundials` feature on `sde-api` also accepts
`"nonlinear_solver": "sundials"`. The backend belongs at the top level
of the request. An unavailable backend produces an error.

## One step

Given a state `x` at time `t` and increments with variance `h`, compute
`b = x + G(t,x) ΔW` once. Starting at `z = b`, solve

```text
R(z) = z - b - h f(t+h,z) = 0
J(z) = I - h J_f(t+h,z)
```

For the example above, a supplied increment of 0.25 at the first step yields
`(1 + 2 * 0.25) / (1 + 0.01 / 0.001) = 1.5 / 11`.
Diffusion is explicit and each line-search trial uses the same `b`.
With zero channels the method reduces to backward Euler. Stratonovich
systems require a compatible method such as Euler-Heun.

`Stepper::step` writes the result only after convergence and finite-value
checks. A failure leaves the input state unchanged. The caller retains the
increments. The solver never retries with freshly sampled noise or subdivides
a failed step. Ensemble simulation returns the error without partial paths.

## Solver interface

`Stepper::new` and `simulate` use `sde_core::Newton`. For native KINSOL use
`Stepper::with_solver(&system, method, sde_sundials::Kinsol::default())` or
`simulate_with_solver(&system, &initial, &options, sde_sundials::Kinsol::default())`.
Both implementations reuse workspace prepared for a fixed state dimension.
A custom `NonlinearSolver` receives an `ImplicitEquation` with methods for
the fixed right-hand side, residual and row-major Jacobian.

Implement `SdeSystem::drift_jacobian` by filling every entry of the row-major
drift derivative and returning `Ok(true)`. The default `Ok(false)` requests
forward differences of the drift with perturbations proportional to
`sqrt(f64::EPSILON) * max(1, abs(z[j]))`. Drift evaluation must be deterministic
at a given time and state. A dense finite-difference Jacobian costs one baseline
evaluation plus one evaluation per state.

Both backends use dense matrices, at most 1,000 states and a limit of 32 Newton
iterations. Rust uses Gaussian elimination with partial pivoting, halving the
correction until the scaled residual decreases. KINSOL uses its own line search
and dense linear solver. Both target a maximum componentwise residual scaled
by `max(1, abs(b[i]))` of at most `1e-10`. A KINSOL small-step warning
alone does not establish convergence. Ill-conditioned or singular problems
can fail, and nonlinear problems can have multiple roots.

## Sparse diffusion

By default `SdeSystem::diffusion` fills all `n*m` entries in row-major order.
For a fixed sparsity pattern, return `DiffusionLayout::Csr { offsets, channels }`
from `diffusion_layout`. Supply `n+1` nondecreasing offsets from zero to the
number of stored coefficients. Each row lists strictly increasing zero-based
channel indices below `m`. The callback fills a value for each listed index.

For example, offsets `[0, 2, 2, 3]`, channels `[0, 3, 3]` and coefficients
`[a, b, c]` give `[a ΔW₀ + b ΔW₃, 0, c ΔW₃]`. Channels remain in the
original Wiener vector, including unused channels. Storage scales with the
number of listed entries. Sparse diffusion leaves the drift solve dense.
