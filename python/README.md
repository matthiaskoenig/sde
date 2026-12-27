# SDE for Python

Seeded stochastic differential equation ensembles from one Rust kernel. The
`sde-core` distribution installs the `sde` module. It has no Python
dependencies and returns plain lists and dictionaries.

```sh
pip install sde-core
```

Prebuilt `cp313-abi3` wheels support CPython 3.13 and newer on Linux x86-64
and ARM64 with glibc 2.28 or later, macOS on Intel or Apple Silicon, and
Windows x64. Other platforms build the source distribution, which needs
stable Rust.

```python
import sde

model = {
    "kind": "ornstein_uhlenbeck",
    "mu": 1.0,
    "tau": 2.0,
    "sigma": 0.5,
    "initial": 0.0,
}
result = sde.simulate(model, method="euler_maruyama", t_end=2.0, dt=0.01, trajectories=32, seed=42)
print(result["model"]["state_ids"])
print(result["times"][-1], result["mean"][-1], result["variance"][-1])
```

Pass annotated SBML as an XML string in place of the dictionary. Download
[ou.xml](https://matthiaskoenig.github.io/sde/examples/ou.xml) or read the
[SBML annotation format](https://matthiaskoenig.github.io/sde/sbml/).

For large samples, `sde.simulate_array` returns selected states at chosen
output times as one float64 array of shape trajectories × variables × times,
simulated on all cores. `numpy.asarray` wraps it without a copy. Blocks of
trajectories requested with `first_trajectory` combine to the same sample
bit for bit.

The methods are fixed-step Itô Euler-Maruyama, drift-implicit
Euler-Maruyama and Stratonovich Euler-Heun. Paths have layout
`[trajectory][time][state]`. Means and population variances have layout
`[time][state]`. Invalid inputs raise `ValueError`.

- [Python guide](https://matthiaskoenig.github.io/sde/python/)
- [Numerical methods](https://matthiaskoenig.github.io/sde/numerics/)
- [Interactive web app](https://matthiaskoenig.github.io/sde/web/)
- [Source and issues](https://github.com/matthiaskoenig/sde)

The wheels use the portable Rust solver. Optional SUNDIALS KINSOL and
compiled SBML support need a
[source build](https://matthiaskoenig.github.io/sde/development/).

SDE is distributed under the MIT License. Vendored SUNDIALS code in the
source distribution retains its BSD 3-Clause License.
