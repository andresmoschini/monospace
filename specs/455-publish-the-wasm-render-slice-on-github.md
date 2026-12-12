---
status: implemented
decided: "#457"
implemented: "#461"
date: 2026-12-12
---

# Publish the WASM render slice on GitHub Releases

## Why now

The precursor slice (#454) ends with a crate on `main` that a TypeScript app still cannot install.
Its consumer needs the artifact now, ahead of the full editing facade (#450): a tarball it can point
`npm i` at, produced by the same release machinery that already publishes the binaries. That makes
distribution its own precursor spec rather than the last step of #450's building stage, and it takes
the name, contents and job shape #450's D6 already reserved — so the fuller facade later extends
this job instead of replacing it.

Two facts set the terms. The release workflow runs only on a `v#.#.#` tag, and its `publish` job
already verifies every archive and checksum before attaching `dist/*` to the Release
(`.github/workflows/release.yml`). So distribution here is: one new producer job, the existing
verification loop extended to the new asset, and a smoke test of the extracted tarball before
`publish` is allowed to attach it. Merging this spec's building stage publishes nothing by itself —
the first real asset appears at the next version tag, which is a separate, deliberate release cut.

## Scope

### In

- A `wasm` job in `.github/workflows/release.yml`: builds `monospace-wasm` for
  `wasm32-unknown-unknown`, runs `wasm-bindgen` with the **bundler** target, and packages the
  generated module with the hand-written `index.d.ts` and a generated `package.json` as
  `monospace-wasm-v<tag>-bundler.tar.gz` plus its `.sha256`, uploaded as a workflow artifact.
- `publish` needing the new job, its verification loop extended to require the wasm archive and
  checksum explicitly, and the existing `gh release create ... dist/*` attaching them unchanged.
- A smoke check inside the release path: the tarball is extracted to a clean directory, the slice's
  example is typechecked against the extracted facade and executed, and a failure stops the release
  before anything is attached.
- The `wasm-bindgen` CLI used by the job pinned to the crate's `wasm-bindgen` version, reported to
  the maintainer with its publication date before pinning, per `CONTRIBUTING.md`.

### Out

- Publishing to the npm registry, a `web` or Node target, and server-side rendering support —
  rejected for the same reasons as in #450's D6, which this spec inherits for the slice.
- Cutting the next release itself: the version bump and tag that first exercise this job are the
  ordinary release operation, named here so nobody reads "merged" as "published".
- Anything about the crate's contents beyond packaging what #454 built: no new exports, no session,
  no facade changes riding along with the job.
- A second distribution channel for later stages to maintain: #450's building stage grows this job's
  tarball, it does not add another.

### Depends on

The slice spec (#454) implemented on `main`: the crate, its facade and its example must exist before
a job can package them. This spec can be reviewed and agreed in any order relative to it; its
building branch opens only after the slice has landed.

## The decision

**D1 — the asset is the one #450 reserved, produced by a sibling job.**

**Answer:** `monospace-wasm-v<tag>-bundler.tar.gz` and its `.sha256`, built by a new `wasm` job and
attached by the existing `publish` job, which gains the new job in its `needs` and one more named
archive in its verification loop. **Why not** fold the wasm build into the `build` job's matrix:
that job is per-platform binary packaging with a target matrix, and a single wasm build would run
five times or force the matrix to special-case it; a sibling job keeps one producer per artifact
kind, which is the shape the file already has. **Why not** a separate workflow file: the tag check,
the verification loop and the publish step are the guarantees this asset needs, and they live in
this file — a second workflow would re-derive them or, worse, skip them.

**D2 — contents are generated at packaging time, version from the tag.**

**Answer:** the tarball root is the package: `package.json` (name `monospace-wasm`, version the tag
being released, `types`/`exports` pointing at the facade), the hand-written `index.d.ts`, the
`wasm-bindgen` bundler output and the `.wasm` itself, with `LICENSE`/`README` alongside as the
binary archives carry. The version in `package.json` is written by the job from the tag — the same
value the existing check already proves equals the `monospace` package version (`release.yml:35-43`)
— never hand-maintained in the crate. **Why not** commit a `package.json` in the crate and ship it
as-is: its version would be whatever someone last remembered to bump, and the tarball would
advertise a version the tag disowns. **Why not** pack with `npm pack` from committed files: the
generated module does not exist in the repository, and npm's lifecycle is a second toolchain in a
job that needs none of it.

**D3 — the bundler target, because the consumer is a Vite SPA.**

**Answer:** `wasm-bindgen --target bundler`, so the package imports as an ES module with the wasm as
an asset the bundler resolves — no `init()` call before first use. **Why not** the `web` target: it
exists for pages without a bundler and makes the caller await initialization, a ceremony the
consumer's Vite build removes. **Why not** the `nodejs` target: there is no Node server in this
distribution's story; the app is a single-page application, and a target chosen for SSR would
constrain the package for a consumer that does not exist. This inherits #450's D6 reasoning for the
slice's artifact, and the fuller facade later keeps the same target.

**D4 — smoke-verified before publish, or not published.**

**Answer:** before `publish` may attach the asset, a step extracts the built tarball into a clean
directory, the slice's example is typechecked against the extracted `index.d.ts`, and its render is
executed. A facade that lies about the module, a missing export, or a tarball missing a file fails
the release at that step — the Release is never created with a broken asset inside. **Why not**
verify only the checksum, as the binary archives do: their contents are one executable whose
existence the loop proves; this asset is a small package whose _shape_ is the contract, and a
checksum happily attests a tarball with the wrong file at its root. **Why not** smoke-test from the
working tree instead of the tarball: the point is that the consumer receives what the example ran
against, and only the extracted artifact proves the two are the same bytes.

**D5 — the CLI version is pinned to the crate's, and reported before it is pinned.**

**Answer:** the job obtains `wasm-bindgen` CLI at exactly the version the crate depends on — the
version `Cargo.lock` resolves from the pinned `=` requirement #454's building stage reports before
pinning — and the job fails if the two disagree. **Why not** track the latest CLI release: the
generated JS and the crate's macro must agree, and a tool upgrade in CI would silently change the
artifact for a release whose code did not change. **Why not** `cargo install wasm-bindgen-cli` at
job time: it compiles the tool from source on every release, minutes of runner time to produce a
binary whose sole job is version agreement; a pinned prebuilt download with its checksum verified is
the same guarantee — exact version, integrity checked — at a fraction of the cost. Either way the
version and its publication date (at least seven days old) are reported to the maintainer before the
pin lands, per `CONTRIBUTING.md`.

**D6 — merging publishes nothing; the next tag is the first proof.**

**Answer:** this building stage lands the job and proves it by assembling and smoke-testing the
tarball outside a release — the packaging steps run on a pull request or locally by the same steps
the job executes — and the first end-to-end proof is the next `v#.#.#` tag, whose release is cut by
the ordinary version-bump operation after this lands. Until that tag, no asset URL exists and none
is claimed. **Why not** add a `workflow_dispatch` trigger to fake a release on demand: a dispatch
that publishes tags nothing and verifies the tag-equals-version check against nothing; the honest
dry run is the packaging and smoke steps themselves, and the tag path is already exercised by every
binary release. **Why not** cut the version bump inside this change: a release cut is its own
deliberate act with its own record, and coupling it to a workflow change would make the first wasm
asset ride on a version number chosen for workflow reasons.

**D7 — one job, grown later; never a second channel.**

**Answer:** when #450's building stage adds the session facade to the crate, it extends this job —
same tarball name, same layout, an example that has grown — and this spec is superseded in contents
while its mechanics stand. **Why not** wait and distribute only once, with the full facade: the
slice's consumer needs the artifact now, and the job's mechanics (producer, verification, smoke) are
identical at slice size; waiting would make the first objective wait for the largest stage. **Why
not** publish the slice to npm as a stopgap and migrate later: two channels for one package is two
version histories to keep honest, for a consumer the Release URL already serves.

## Model slice

No model section is touched: this spec changes no diagram, editing or rendering rule, and implements
none. It inherits the slice it packages (#454, implementing `docs/diagram-model.md` §2, §7, §8) and
the distribution decision of #450's D6, narrowed to the slice's artifact. The only documents it
changes are the workflow and, in its building stage, possibly the packaging steps' home if a script
file serves better than inline YAML — a building detail, not a decision.

## Public surface

Nothing in Rust or TypeScript gains a new name. What appears is an artifact and a URL shape:

```text
monospace-wasm-v<tag>-bundler.tar.gz
monospace-wasm-v<tag>-bundler.tar.gz.sha256
```

attached to the GitHub Release for `<tag>`, containing at its root: `package.json`
(`name: "monospace-wasm"`, `version: "<tag without the v>"`, types/exports to the facade),
`index.d.ts`, the bundler-target JavaScript and `.wasm`, `LICENSE` and `README.md`. A consumer
installs it with `npm i <release-asset-url>` and imports `renderDescription` from `monospace-wasm`
exactly as the slice's example does from the working tree.

## Behavior

1. Pushing a `v#.#.#` tag whose version matches the workspace produces, beside the five binary
   archives, `monospace-wasm-v<tag>-bundler.tar.gz` and
   `monospace-wasm-v<tag>-bundler.tar.gz.sha256` on the Release, and `publish` refuses to create the
   Release if either is missing or its checksum does not verify.
2. The tarball's `package.json` version equals the tag without its `v`, and the name is
   `monospace-wasm`; no committed file carries that version.
3. The extracted package imports `renderDescription` under the bundler target with no initialization
   call, and the slice's example — typechecked against the extracted facade — renders the same
   picture from the tarball that the native tests answer from the crate.
4. A tarball that fails the smoke check — a missing file at its root, a facade naming an export the
   module lacks, a render that throws — fails the workflow before `publish`, and no Release is
   created for that tag by this run.
5. The job's `wasm-bindgen` CLI version equals the crate's pinned `wasm-bindgen` version; a job that
   cannot obtain exactly that version stops rather than substituting another.
6. The crates.io publication is unaffected: `monospace-wasm` remains `publish = false`, and the
   existing `crates-io` job's `--workspace` publish still skips it.
7. Until the first tag cut after this lands, no asset exists and no document claims a URL: the
   packaging and smoke steps are demonstrated on the pull request that adds them, and the tag run is
   the end-to-end proof.

## Examples

What the consumer writes — unchanged from the slice's example, now against the installed package:

```ts
import { renderDescription } from "monospace-wasm";

const picture = renderDescription(drawing, { x: -1, y: -1, width: 62, height: 31 });
```

where `drawing` is the `Description` literal of the slice spec. What the release writes, per tag:

```text
monospace-v0.1.8-x86_64-unknown-linux-gnu.tar.gz (+ .sha256)   …four more binaries…
monospace-wasm-v0.1.8-bundler.tar.gz (+ .sha256)               ← this spec's asset
```

None of this has been run: the slice crate does not exist yet, and no tag has exercised the job. It
is what the building stage's pull request demonstrates locally and the next release proves.

## What proves it

- Rule 1 and rule 2 by the modified verification loop itself, read in the tag run's log, and before
  that by the packaging steps executed on the building pull request: tarball assembled, checksum
  file verified with `sha256sum -c`, contents listed and asserted.
- Rule 3 and rule 4 by the smoke step: extraction to a clean directory, `tsc` against the extracted
  facade over the slice's example, and its execution answering the expected owners grid. A facade
  made to lie on purpose in a local rehearsal — an export renamed in the extracted `index.d.ts` —
  must fail that step; that failure, observed, is the evidence the check checks.
- Rule 5 by the job's own version comparison step failing when handed a wrong CLI version in
  rehearsal.
- Rule 6 by the unchanged crates-io job definition and the crate's `publish = false` from the slice.
- Rule 7 is named, not proven: the first tag after this lands is the proof, and the building pull
  request says so rather than calling the local rehearsal a release.

## Open questions

- How the example executes without a browser against a bundler-target module — a Vite build of the
  example in the job, a Node loader for the wasm import, or both — is the building stage's to settle
  and report. It is the one mechanism this spec cannot name honestly in advance, and the smoke
  step's value depends on it: a typecheck alone would pass a facade whose module traps.
- Whether the job should also upload the tarball as a workflow artifact on pull requests, so a
  reviewer can download and try it before merge: cheap, and plausibly what the building stage wants;
  left to it, because it changes no promise made here.
- When #450's full facade lands, whether the smoke example grows in place or the session gets its
  own example beside the slice's: a building detail of that stage, recorded here only so the job's
  shape is not mistaken for a promise about its contents.
