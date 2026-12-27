"""Validate release versions, package the static assets and checksum the complete set."""

import argparse
import hashlib
import json
import re
import tarfile
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# PyPI publishes the solver as sde-core. Wheels and sdists use the normalized name.
# The unscoped name is unavailable on npm. npm pack joins the scope and name with a dash.
PYTHON_NAME = "sde_core"
NPM_NAME = "@konigmatt/sde-core"
NPM_FILE = "konigmatt-sde-core"
WHEEL_PLATFORMS = (
    "manylinux_2_28_x86_64",
    "manylinux_2_28_aarch64",
    "macosx_*_arm64",
    "macosx_*_x86_64",
    "win_amd64",
)


def check_tag(tag: str) -> str:
    """Require one stable version across Cargo, Python and npm before building."""
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
    version = workspace["package"]["version"]
    if tag != f"v{version}" or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError(f"Expected a stable tag matching v{version}, got {tag}")
    for member in workspace["members"]:
        crate = tomllib.loads((ROOT / member / "Cargo.toml").read_text())["package"]
        if crate["version"] != {"workspace": True}:
            raise ValueError(f"{member} must inherit the workspace version")
    package = json.loads((ROOT / "js/package.json").read_text())
    if package["version"] != version:
        raise ValueError(f"npm version must match {version}")
    project = tomllib.loads((ROOT / "pyproject.toml").read_text())["project"]
    if project["name"].replace("-", "_") != PYTHON_NAME or package["name"] != NPM_NAME:
        raise ValueError(f"Package names must stay {PYTHON_NAME} and {NPM_NAME}")
    if not (ROOT / "releases" / f"{tag}.md").read_text(encoding="utf-8").strip():
        raise ValueError(f"Missing release notes for {tag}")
    return version


def bundle(dist: Path, site: Path, version: str) -> None:
    """Verify packaged model data and WASM, then archive the tested site and examples."""
    base = f"sde-{version}"
    python = f"{PYTHON_NAME}-{version}"
    with tarfile.open(dist / f"{NPM_FILE}-{version}.tgz") as package:
        for name in ("package.json", "loader.mjs", "runtime/sde.wasm"):
            member = package.extractfile(f"package/{name}")
            if member is None or member.read() != (ROOT / "js" / name).read_bytes():
                raise ValueError(f"npm package differs from the tested build for {name}")
    with (
        tarfile.open(dist / f"{python}.tar.gz") as source,
        zipfile.ZipFile(dist / f"{base}-examples.zip", "w", zipfile.ZIP_DEFLATED) as archive,
    ):
        archive.write(ROOT / "LICENSE", "LICENSE")
        for model in sorted((ROOT / "examples").glob("*.xml")):
            path = f"examples/{model.name}"
            member = source.extractfile(f"{python}/{path}")
            data = model.read_bytes()
            if member is None or member.read() != data or (site / path).read_bytes() != data:
                raise ValueError(f"Model differs between packages for {path}")
            archive.writestr(path, data)
    with zipfile.ZipFile(dist / f"{base}-site.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        archive.write(ROOT / "LICENSE", "LICENSE")
        for path in sorted(site.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(site))


def checksums(dist: Path, version: str) -> None:
    """Reject missing, duplicate or unrecognized packages before creating the manifest."""
    python = f"{PYTHON_NAME}-{version}"
    assets = {dist / f"sde-{version}{suffix}" for suffix in ("-examples.zip", "-site.zip")}
    assets |= {dist / f"{python}.tar.gz", dist / f"{NPM_FILE}-{version}.tgz"}
    for platform in WHEEL_PLATFORMS:
        wheels = list(dist.glob(f"{python}-cp313-abi3-{platform}.whl"))
        if len(wheels) != 1:
            raise ValueError(f"Expected one CPython 3.13 abi3 wheel for {platform}, got {wheels}")
        assets.add(wheels[0])
    manifest = dist / "SHA256SUMS"
    unexpected = set(dist.iterdir()) - assets - {manifest}
    if unexpected:
        raise ValueError(f"Unexpected release files: {unexpected}")
    lines = []
    for path in sorted(assets):
        if not path.stat().st_size:
            raise ValueError(f"Empty release file: {path.name}")
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        lines.append(f"{digest}  {path.name}\n")
    manifest.write_text("".join(lines), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["check", "bundle", "checksums"])
    parser.add_argument("tag")
    parser.add_argument("--dist", type=Path, default=Path("dist"))
    parser.add_argument("--site", type=Path, default=Path("site"))
    args = parser.parse_args()
    version = check_tag(args.tag)
    if args.command == "bundle":
        bundle(args.dist, args.site, version)
    elif args.command == "checksums":
        checksums(args.dist, version)
