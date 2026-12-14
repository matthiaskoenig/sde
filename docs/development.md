# Development

Run commands from the repository root. Install stable Rust through rustup,
[uv](https://docs.astral.sh/uv/) and Node.js 22 with npm. The Python version
is pinned for development in `.python-version`.

```sh
rustup component add clippy rustfmt
rustup target add wasm32-unknown-unknown
```

Cargo and uv honor `CARGO_HOME`, `CARGO_TARGET_DIR`, `UV_CACHE_DIR` and
`UV_PROJECT_ENVIRONMENT`. On a workstation with a dedicated `/datam2`
mount, verify it with `mountpoint /datam2` and use isolated output directories
for each checkout. Skip these exports on other systems.

```sh
export CARGO_HOME=/datam2/cache/cargo
export UV_CACHE_DIR=/datam2/cache/uv
export CARGO_TARGET_DIR="$(mktemp -d /datam2/builds/sde.XXXXXXXX)"
export UV_PROJECT_ENVIRONMENT="$CARGO_TARGET_DIR/python-env"
```

## Rust

The full workspace includes the Python bindings. Run Cargo in the uv environment
so PyO3 finds Python 3.13 or newer even on systems with older default Python.
For Rust-only tests, `cargo test --locked` uses the default workspace members.

```sh
uv sync --locked --only-dev
uv run --no-sync cargo fmt --all --check
uv run --no-sync cargo clippy --locked --workspace --all-targets --quiet -- -D warnings
uv run --no-sync cargo test --locked --workspace --quiet
RUSTDOCFLAGS="-D warnings" uv run --no-sync cargo doc --locked --workspace --no-deps --quiet
```

The PyO3 extension-module feature is enabled by maturin when building Python
packages. Leave it off for workspace tests so Rust test executables can link
against Python.

## Python wheel

Use a fresh development environment with the locked tools only. Build the
wheel and install it explicitly to exercise the packaged native library.
The following commands use a POSIX shell.

```sh
uv sync --locked --only-dev
. "${UV_PROJECT_ENVIRONMENT:-.venv}/bin/activate"
ruff check python scripts src
ruff format --check python scripts src
maturin build --locked --release --out "${CARGO_TARGET_DIR:-target}/wheels" --interpreter python
uv pip install --reinstall "${CARGO_TARGET_DIR:-target}"/wheels/*.whl
python -m pytest -qx python/tests
```

To exercise native SUNDIALS and compiled sbmlsim-core coefficients, build a second wheel
with `--features extension-module,sundials,compiled-sbml`. Install that wheel and rerun
the Python tests; native-only cases check capabilities before running. The CI native job
also runs:

```sh
uv run --no-sync cargo test --locked --workspace --features sde-api/sundials,sde-api/compiled-sbml,sde-python/sundials,sde-python/compiled-sbml --quiet
cargo test --locked --manifest-path integrations/sbmlsim-core/Cargo.toml --features node-tests --quiet
```

The second command needs Node and a C compiler. It executes generated coefficient kernels
in native C and WebAssembly. SUNDIALS sources are vendored and compiled into the optional
native backend. Compiler integration is pinned to the latest released sbmlsim-core tag.
No native libraries are installed globally.

Use a fresh wheel output directory when changing package versions. To return
to an editable install, run `uv sync --locked`. Rebuild after Rust changes
with `uv run maturin develop`.

## Build the browser demo and Zensical documentation

```sh
npm --prefix js run build
npm --prefix js test
uv sync --locked --only-dev
uv run --no-sync python scripts/build_site.py site
uv run --no-sync python -m http.server 8000 --bind 127.0.0.1 --directory site
```

Open [the local demo](http://127.0.0.1:8000/web/) or the
[rendered documentation](http://127.0.0.1:8000/docs/). The site builder
runs `zensical build --strict` using `zensical.toml`. It combines the rendered
pages with the canonical XML files, browser demo and WebAssembly module, then
checks local links and the search index.
Pass a new destination directory to each build. Rebuild the WebAssembly module
after changing Rust code. The dev-only sync removes any previously installed
project wheel from the environment.

The landing page and README share `docs/images/webapp.png`. Refresh this screenshot
from the default Ornstein-Uhlenbeck example after the first simulation completes
and the status shows `WASM ready`. Use a 1440 × 1150 viewport with the SBML panel
and footer visible, then rebuild the site.

## GitHub Pages

In repository settings, choose GitHub Actions as the Pages source. CI runs
the Rust, Python and WebAssembly checks on pull requests. A successful push
to `main` can publish the site using the `github-pages` environment.
