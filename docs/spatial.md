# Embedding SDEs in spatial simulations

Use `sde_spatial::BatchStepper` to apply one local model to many elements
between transport steps. The host owns the mesh, time, scheduling and state.
A single `sde_core::Stepper` also works for [one element at a time](../crates/core/examples/transport.rs).

## Run the two-volume example

```bash
cargo run -p sde-spatial --example spatial_transfer
```

In `crates/spatial/examples/spatial_transfer.rs`, A converts to B in two unequal
volumes. One Wiener channel transfers particles between species within each
element. A deterministic exchange then transfers an amount
`dt * conductance * (c_left - c_right)` of each species across the face. The
concentration changes divide that amount by the receiving and donating volumes.
The example checks the volume-weighted total after each step.

## Packed local steps

```rust
let mut batch = BatchStepper::new(
    &model,
    Method::EulerMaruyama,
    &[13, 47],
    &[10., 40.],
    Coordinates::Concentration,
)?;
let mut state = [100., 1., 10., 2.]; // A13, B13, A47, B47
let dt = 0.01;
batch.step_seeded(&model, 0., &mut state, dt, 42, 0)?;
```

Prepare once per worker. Pass the same compiled system on every step. The local
solver reuses its scratch, including sparse diffusion storage when supplied by
the model. Use `BatchStepper::with_solver` to supply a nonlinear solver for
drift-implicit Euler-Maruyama. Neither method serializes individual elements.

For E elements, n states and m independent Wiener channels, pack state at
`e*n+i` and increments at `e*m+j`. Call
`batch.step(&model, time, &mut state, dt, &increments)` to use host-generated
increments with variance `dt`. Supply an empty slice for deterministic models.
A reaction uses the same increment in every affected species. To correlate
drivers across elements, generate the joint increments in the host.

The native Rust batch requires at least one element and supports up to 16 million
scalars per packed buffer. The binding API uses `sde_api::PreparedBatch` with
a one-million-scalar limit per buffer. It binds the model, IDs, volumes and
coordinate convention at preparation. Use decimal strings for JSON IDs above
JavaScript's safe integer range.

A bad shape, non-finite value, failed model evaluation or failed nonlinear solve
leaves the entire caller state unchanged. This guarantee covers the local step.
Keep coefficient callbacks free of side effects. If transport can fail after
the reaction step, checkpoint the full coupled state before starting the interval.

## Reproducible noise

Assign each element a persistent, globally unique 64-bit ID. Keep the same seed
and global interval index across workers. `step_seeded` derives an interval key
from the seed and index and selects a ChaCha12 stream by element ID. It draws in
model channel order. To reorder or repartition, prepare new batches with the
corresponding ID, volume and state rows. The same interval can be replayed
without saving per-element generators. Increment the index once per accepted
interval. A different ensemble member needs a different seed.

Splitting an interval after seeing its noise requires a Brownian bridge or tree
to preserve the sampled path. Remeshing requires explicit transfer rules for
both state and drivers. Check the transport stability limit and splitting error
by timestep refinement, including with implicit local drift.

## Coordinates and physical volume

Every element needs a finite positive volume ratio V relative to the reference
volume of the model. The coordinate choice applies to every channel.

| Coordinates | Caller state | Local equation |
| --- | --- | --- |
| `native` (default) | model state | Use the model's drift and diffusion unchanged |
| `concentration` | c | dc = f(c) dt + G(c) dW / sqrt(V) |
| `amount` | N = V c | dN = V f(N/V) dt + sqrt(V) G(N/V) dW |

The last two options assume a reference concentration model for
density-dependent reactions. For channel j with stoichiometry S and propensity
V a(c), its reference column is S sqrt(a(c)). Forward and reverse reactions
typically need distinct channels. The net rate alone does not determine noise.
Adjust V when refining the mesh. Use native coordinates for mixed scaling,
environmental noise or models that already account for compartment size.
The binding API requires native coordinates for SBML.

## Voxstrata CPU transport

Run the optional integration against a local Voxstrata checkout with its
`voxel` and `contracts` crates. The script builds a temporary Cargo project
so the SDE workspace needs no Voxstrata dependency.

```bash
crates/spatial/voxstrata/run.sh /path/to/voxstrata
```

`crates/spatial/voxstrata/main.rs` builds a closed two-voxel blood phase with
two diffusing fields. Ten local reaction steps alternate with real
`Transport::advance` calls. The example verifies diffusion across the face
and conservation of 900 mM µm³ of A+B. It was tested with Voxstrata revisions
`31469b20` and `35f52ac1`.

1. Build IDs by mapping global `Grid::index` positions through
   `PhasePlan::cell_of_voxel`. Skip held and absent voxels. Prepare exactly
   `plan.tissue_cells()` elements in cell order.
2. Use fields with the same phase and storage. For mM concentrations and
   molecular counts, multiply `plan.storage(cell, porosity)` in µm³ by
   602214.076 molecules per mM µm³ to obtain V.
3. Read one `Transport::state(k)` lane per model state in model order.
   `batch.step_voxstrata(&model, t, &mut lanes, dt, seed, index)` gathers the
   free tissue prefix, advances it and scatters only on success. It checks
   for finite nonnegative concentrations and preserves the graph node suffix.
4. Commit successful lanes with `Transport::set_state` and advance transport
   to `t + dt`. These host calls are separate from the batch transaction.

The adapter operates on owned double-precision CPU lane snapshots. The host
pays for copying those lanes. It does not replace Voxstrata's intracellular
solver or manage CUDA fixed-point remainders. Gaussian steps can cross zero.
The adapter reports such a step as an error without clipping concentrations.

## Coupled lattice example

The browser's spatial model integrates a coupled one-dimensional lattice. Its drift is

`f_i = (mu - x_i) / tau + k * sum(x_j - x_i)`, where the sum runs over adjacent elements.

There is no flux beyond either boundary. Each element has an independent additive local
Wiener channel with coefficient `sigma`. `transport` is an exchange rate, without an implicit
cell size factor. For a finite difference discretization of physical diffusion, the host
must supply the appropriate diffusion coefficient divided by squared cell spacing.

The example uses a conservative explicit stability bound `dt*(1/tau+4*transport)<2`.
This is not a general stochastic stability criterion. The interface checks this bound for
the example, but user-defined Rust systems require their own appropriate timestep choice.

The page plots the ensemble mean as a field. It demonstrates local fluctuations combined
with deterministic transport.
