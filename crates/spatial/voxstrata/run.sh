#!/usr/bin/env bash
# Build against a local Voxstrata checkout without adding it to the SDE workspace.
set -euo pipefail
vox=$(cd "${1:?usage: run.sh PATH_TO_VOXSTRATA}" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
base=${TMPDIR:-/tmp}
if mountpoint -q /datam2 2>/dev/null; then base=/datam2/tmp; fi
work=$(mktemp -d "$base/agent.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cp "$vox/Cargo.lock" "$work/"
cat > "$work/Cargo.toml" <<TOML
[package]
name = "voxel-sde-example"
version = "0.1.0"
edition = "2024"

[[bin]]
name = "voxel-sde-example"
path = "$here/main.rs"

[dependencies]
voxel = { path = "$vox/crates/voxel" }
contracts = { path = "$vox/crates/contracts" }
serde_json = "1"
sde-core = { path = "$here/../../core" }
sde-spatial = { path = "$here/.." }
TOML
cargo run --quiet --manifest-path "$work/Cargo.toml"
