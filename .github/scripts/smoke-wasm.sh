#!/usr/bin/env bash
# Smoke-tests a packaged wasm tarball before a release may attach it: extracts
# it into a clean directory, typechecks the slice's example against the
# extracted facade, and executes the example against the extracted module.
#
# The example imports the package by name, as a consumer would; its one
# working-tree-relative import is rewritten to the package name so the file
# that runs is the slice's own example. Execution uses Node's wasm module
# support to load the bundler target's .wasm import — no browser, no bundler —
# under the version .nvmrc pins. Run from the repository root, with the Node
# tooling installed (`cargo xtask setup`), so tsc is the gate's own.
set -euo pipefail

tarball="${1:?usage: smoke-wasm.sh <tarball> <version-without-v>}"
version="${2:?usage: smoke-wasm.sh <tarball> <version-without-v>}"
tarball_dir="$(cd "$(dirname "$tarball")" && pwd)"
tarball="$tarball_dir/$(basename "$tarball")"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

consumer="$work/consumer"
package="$consumer/node_modules/monospace-wasm"
mkdir -p "$package"
tar -xzf "$tarball" -C "$package"

# The tarball root is the package, and its contents are the list spec #455
# states — asserted exact, so a file the packaging stage neither lists nor
# should ship (a generated declaration, say) fails here rather than silently
# reaching a consumer.
expected_contents="LICENSE
README.md
index.d.ts
monospace_wasm.js
monospace_wasm_bg.js
monospace_wasm_bg.wasm
package.json"
actual_contents="$(cd "$package" && ls -1A | sort)"
expected_sorted="$(printf '%s\n' "$expected_contents" | sort)"
if [ "$actual_contents" != "$expected_sorted" ]; then
  echo "the extracted tarball root is not the stated contents:" >&2
  echo "expected:" >&2
  echo "$expected_sorted" >&2
  echo "found:" >&2
  echo "$actual_contents" >&2
  exit 1
fi
if ! grep -Fq '"name": "monospace-wasm"' "$package/package.json"; then
  echo "the extracted package.json does not name monospace-wasm" >&2
  exit 1
fi
if ! grep -Fq "\"version\": \"$version\"" "$package/package.json"; then
  echo "the extracted package.json does not carry version $version" >&2
  exit 1
fi

printf '{\n  "type": "module"\n}\n' > "$consumer/package.json"
sed 's|from "./index.js"|from "monospace-wasm"|' \
  crates/monospace-wasm/example.ts > "$consumer/example.ts"
if ! grep -Fq 'from "monospace-wasm"' "$consumer/example.ts"; then
  echo "the example's import was not rewritten to the package name" >&2
  exit 1
fi

# One tsc run both typechecks the example against the extracted facade and
# emits the JavaScript that executes: a facade naming an export the module
# lacks fails here, before any picture is drawn.
node_modules/.bin/tsc "$consumer/example.ts" \
  --strict --target ES2022 --module ESNext --moduleResolution bundler \
  --lib ES2022 --lib DOM --outDir "$consumer/dist"

node --experimental-wasm-modules "$consumer/dist/example.js" > "$work/rendered.txt"

# A literal can come from another realm (for example, a browser frame). Its
# Object.prototype differs from ours, but a class instance still isn't a record.
(
  cd "$consumer"
  node --experimental-wasm-modules --input-type=module <<'JS'
import assert from "node:assert/strict";
import { runInNewContext } from "node:vm";
import { MonospaceSession } from "monospace-wasm";

const foreign = runInNewContext(`({
  next_id: 2,
  shapes: [{ kind: "line", id: 1, at: { x: 0, y: 0 }, len: 3,
             orientation: "horizontal", stroke: "light" }],
})`);
const session = MonospaceSession.open(foreign);
assert.equal(session.describe().shapes[0].id, 1);
session.free();

const withoutPrototype = Object.assign(Object.create(null), { next_id: 1, shapes: [] });
const empty = MonospaceSession.open(withoutPrototype);
assert.equal(empty.describe().next_id, 1);
empty.free();

const instance = runInNewContext("new (class { next_id = 1; shapes = []; })()");
const customPrototype = Object.assign(Object.create(null), { constructor: Object });
const custom = Object.assign(Object.create(customPrototype), { next_id: 1, shapes: [] });
for (const invalid of [instance, custom]) {
  assert.throws(() => MonospaceSession.open(invalid), /plain description object/);
}
JS
)

# The example asserts its expected cell itself and throws when it is wrong;
# this names the picture it printed, so an empty run cannot pass as a render.
if ! grep -Fq "Hello" "$work/rendered.txt"; then
  echo "the executed example did not render the expected picture" >&2
  exit 1
fi
echo "smoke test passed: the extracted tarball typechecks and renders"
