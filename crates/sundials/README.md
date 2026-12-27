# sde-sundials

Native, serial SUNDIALS KINSOL backend for drift-implicit Euler-Maruyama.
Add it with `cargo add sde-sundials`. The build needs a C11 compiler.
In a checkout, run `cargo test --locked -p sde-sundials`.

The files under `vendor/` are an unmodified subset of SUNDIALS 7.9.0,
from the [upstream release](https://github.com/LLNL/sundials/releases/tag/v7.9.0).
See [LICENSE](vendor/LICENSE) and [NOTICE](vendor/NOTICE). Include the
upstream license and notice in binary distributions using this backend.

`sources.txt` lists the translation units relative to upstream `src/`.
The subset contains their transitive C headers, including the band matrix
implementation referenced by the KINSOL linear solver interface. The local
headers in `config/` select a static double-precision build with 32-bit
indices and no MPI. To update, copy the listed source files and their
headers from a single release, update the version and configuration together,
and repeat the native tests. The default Rust and WebAssembly solvers have
no dependency on this crate.
