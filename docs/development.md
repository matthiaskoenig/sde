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
native backend. Compiler integration is pinned to the latest sbmlsim-core release on crates.io.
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
[rendered documentation](http://127.0.0.1:8000/). The site builder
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

## Install a GitHub release

The registries serve the same files: `pip install sde-core`,
`npm install @konigmatt/sde-core` and `cargo add sde-core`. To install from
[GitHub Releases](https://github.com/matthiaskoenig/sde/releases) instead,
download the wheel for your platform and the examples ZIP. The
`cp313-abi3` wheels support regular CPython 3.13 and newer on Linux x86-64
and ARM64 with glibc 2.28 or later, macOS on Intel or Apple Silicon, and
Windows x64.
Use a fresh directory containing just the selected wheel and examples ZIP.
For example, on a POSIX shell with Python 3.13 installed, run the following.

```sh
uv venv --python 3.13
uv pip install ./sde_core-*.whl
unzip sde-*-examples.zip
uv run --no-project python - <<'PY'
from pathlib import Path
import sde

xml = Path("examples/ou.xml").read_text(encoding="utf-8")
result = sde.simulate(xml, method="euler_maruyama", t_end=2, seed=42)
print(result["model"]["state_ids"], result["mean"][-1])
PY
```

The wheels use the portable Rust solver. For optional SUNDIALS or compiled
SBML support, follow the native build instructions above from a matching
source checkout. The `.tar.gz` file is the Python source distribution.
Install the JavaScript package with `npm install ./konigmatt-sde-core-X.Y.Z.tgz`,
replacing `X.Y.Z` with the release version. It includes the compiled
WebAssembly module. To run the
static site locally, extract the site ZIP into an empty directory, switch to
that directory and run `python -m http.server 8000 --bind 127.0.0.1`.

## Prepare a draft release

1. Set the workspace version in `Cargo.toml`, update local dependency versions,
   the integration crate and `js/package.json`, and refresh both Cargo locks.
   Add release notes at `releases/vX.Y.Z.md`.
2. Run `uv run --no-sync python scripts/release.py check vX.Y.Z` from the
   repository root with the development environment installed. Replace
   `vX.Y.Z` with the actual tag throughout. Wait for CI to pass on the
   release commit before creating and pushing its annotated tag.
3. The Release workflow tests the five installed wheels, the installed
   Python source package and the JavaScript package, then creates a draft
   containing those files, the examples and site ZIPs and `SHA256SUMS`.
   It does not publish to the registries.
4. Download the draft assets to an empty directory and run
   `sha256sum --check SHA256SUMS` there. Review the notes and test the
   downloads before publishing the draft on GitHub.
5. Publishing the draft starts the Publish workflow. It verifies the
   checksums of the published files, then uploads the wheels and source
   distribution to PyPI, the JavaScript package to npm and the crates
   `sde-core`, `sde-sbml`, `sde-spatial` and `sde-sundials` to crates.io.
   Registry versions are permanent, so review the draft before this step.

If an upload is interrupted, rerun the failed draft job. Existing assets
must have identical checksums. A conflict requires review of the draft
before retrying. The workflow refuses to replace a published release.

If a Publish job fails, rerun it, or start the workflow manually from `main`
with the release tag to use the current workflow file. Versions which a
registry already holds are skipped.

## Registry publishing

The Publish workflow authenticates with OpenID Connect trusted publishing
and stores no registry tokens. Each registry trusts the repository
`matthiaskoenig/sde`, the workflow `publish.yml` and one GitHub environment.
Required reviewers on an environment add an approval before each upload.

| Registry | Packages | Environment |
| --- | --- | --- |
| [PyPI](https://pypi.org/project/sde-core/) | `sde-core` | `pypi` |
| [npm](https://www.npmjs.com/package/@konigmatt/sde-core) | `@konigmatt/sde-core` | `npm` |
| [crates.io](https://crates.io/crates/sde-core) | `sde-core`, `sde-sbml`, `sde-spatial`, `sde-sundials` | `crates-io` |

The names `sde` on all three registries belong to other projects. npm also
rejects the unscoped name `sde-core` as too similar to an existing package,
so the JavaScript package uses the scope of the publishing npm account.
Version 0.1.2 is on PyPI and GitHub only. `sde-api` is not published to
crates.io because its optional compiled SBML backend is the crate
`sde-sbmlsim`, a separate Cargo workspace which is not published.

The trusted publishers are configured in the settings of the PyPI project,
of the npm package and of each crate. Check these settings first if a
Publish job fails to authenticate. npm does not verify them when they are
saved.

### Add a package

PyPI accepts a pending trusted publisher for a project which does not exist
yet. The first workflow run then creates the project.

On npm and crates.io a package must exist before it can trust a workflow.
Publish the draft release, let the Publish job of the new package fail and
upload its first version by hand:

- For npm, download the `.tgz` file of the release, run `npm login` and
  `npm publish ./konigmatt-sde-core-X.Y.Z.tgz --access public`. The leading
  `./` matters, since npm reads other relative paths as a GitHub repository.
- For crates.io, create an API token in the account settings and paste it
  into `cargo login`, which does not echo the input. From a checkout of the
  release tag, run `cargo publish --locked -p` for each crate after its
  dependencies. The current order is `sde-core`, `sde-sbml`, `sde-spatial`
  and `sde-sundials`. Add a new crate to the list in `publish.yml`.

Then add the trusted publisher in the settings of the package and start the
Publish workflow manually from `main` with the release tag. Every job skips
the versions which exist and passes. A rerun of the failed run would use
the workflow file of the release instead.
