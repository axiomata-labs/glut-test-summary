#!/bin/sh
# Builds the plugin into dist/: plugin.wasm and plugin.json (plugin.base.json with the version and the SHA-256 of
# plugin.wasm) — the two assets of a release Glut installs. `scripts/release.sh 0.1.0`; the workflow runs it for a
# tag `v0.1.0`. Needs the target wasm32-wasip2 (`rustup target add wasm32-wasip2`) and jq.
set -eu
cd "$(dirname "$0")/.."
VERSION="${1:?the version, such as 0.1.0}"
mkdir -p dist
# rustup's own cargo and rustc where rustup is there: a Rust from Homebrew first on the PATH has no wasm targets.
CARGO=cargo
if command -v rustup >/dev/null 2>&1 || [ -x /opt/homebrew/opt/rustup/bin/rustup ]; then
  RUSTUP="$(command -v rustup || echo /opt/homebrew/opt/rustup/bin/rustup)"
  SYSROOT="$("$RUSTUP" run stable rustc --print sysroot)"
  export RUSTC="$SYSROOT/bin/rustc"
  CARGO="$SYSROOT/bin/cargo"
fi
"$CARGO" build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/test_summary.wasm dist/plugin.wasm
SHA="$( (sha256sum dist/plugin.wasm 2>/dev/null || shasum -a 256 dist/plugin.wasm) | cut -d' ' -f1)"
jq --arg version "$VERSION" --arg sha "$SHA" '. + {version: $version, sha256: $sha}' plugin.base.json > dist/plugin.json
ls -l dist
