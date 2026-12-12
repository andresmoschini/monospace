#!/usr/bin/env bash
# Builds the wasm package the release attaches: monospace-wasm for
# wasm32-unknown-unknown, generated with the bundler target and packed with the
# hand-written facade as monospace-wasm-v<version>-bundler.tar.gz (+ .sha256)
# into the output directory (the current directory unless one is given).
#
# The wasm-bindgen CLI is pinned to the version the crate declares, because the
# generated JavaScript and the crate's macro must agree. By default the pinned
# prebuilt download for x86_64-unknown-linux-musl is fetched and checked against
# its pinned sha256; set WASM_BINDGEN_CLI to a local binary to reuse one instead
# (the version agreement is checked either way, so a wrong CLI still fails).
set -euo pipefail

version="${1:?usage: package-wasm.sh <version-without-v> [output-directory]}"
output_dir="${2:-.}"

# The one CLI version this job may use: the crate's pinned wasm-bindgen
# requirement below must equal it, and the CLI's own --version must too.
wasm_bindgen_version="0.2.130"
musl_tarball="wasm-bindgen-${wasm_bindgen_version}-x86_64-unknown-linux-musl.tar.gz"
# sha256 of the release asset above, from the publisher's own .sha256sum file
# for 0.2.130 (published 2026-10-30), so a substituted download fails here.
musl_sha256="9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f"

crate_version="$(sed -n 's/^wasm-bindgen[[:space:]]*=[[:space:]]*"=\([0-9][0-9.]*\)".*/\1/p' crates/monospace-wasm/Cargo.toml)"
if [ -z "$crate_version" ]; then
  echo "no pinned wasm-bindgen requirement found in crates/monospace-wasm/Cargo.toml" >&2
  exit 1
fi
if [ "$crate_version" != "$wasm_bindgen_version" ]; then
  echo "the crate pins wasm-bindgen $crate_version but this job pins CLI $wasm_bindgen_version" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [ -n "${WASM_BINDGEN_CLI:-}" ]; then
  cli="$WASM_BINDGEN_CLI"
else
  curl -fsSL -o "$work/$musl_tarball" \
    "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${wasm_bindgen_version}/${musl_tarball}"
  echo "${musl_sha256}  $work/$musl_tarball" | sha256sum -c - > /dev/null
  tar -xzf "$work/$musl_tarball" -C "$work"
  cli="$work/wasm-bindgen-${wasm_bindgen_version}-x86_64-unknown-linux-musl/wasm-bindgen"
fi

cli_version="$("$cli" --version | awk '{print $2}')"
if [ "$cli_version" != "$crate_version" ]; then
  echo "wasm-bindgen CLI is $cli_version but the crate pins $crate_version" >&2
  exit 1
fi

cargo build --release --locked -p monospace-wasm --target wasm32-unknown-unknown

stage="$work/package"
mkdir -p "$stage"
"$cli" --target bundler --out-dir "$stage" \
  target/wasm32-unknown-unknown/release/monospace_wasm.wasm
# The generated declarations stay behind the hand-written facade: they describe
# the glue wasm-bindgen emitted (a DTO arriving as `any`), not the objects a
# caller writes, so the facade is the only declaration the tarball ships — the
# contents spec #455 lists, asserted exact by the smoke script.
rm -f "$stage"/*.d.ts
cp crates/monospace-wasm/index.d.ts LICENSE README.md "$stage/"

# package.json is generated here, never committed: its version is the tag being
# released (or the workspace version, on a pull request), so the tarball cannot
# advertise a version no tag released.
cat > "$stage/package.json" <<EOF
{
  "name": "monospace-wasm",
  "version": "${version}",
  "description": "WebAssembly bindings rendering a typed diagram description to text and cell owners",
  "license": "MIT",
  "type": "module",
  "types": "./index.d.ts",
  "exports": {
    ".": {
      "types": "./index.d.ts",
      "import": "./monospace_wasm.js"
    }
  }
}
EOF

asset="monospace-wasm-v${version}-bundler.tar.gz"
tar -czf "$output_dir/$asset" -C "$stage" .
(cd "$output_dir" && sha256sum "$asset" > "$asset.sha256")
echo "$output_dir/$asset"
