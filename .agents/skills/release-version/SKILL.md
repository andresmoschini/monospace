---
name: release-version
description:
  Cut and publish a Monospace version to GitHub Releases and crates.io. Use when the user asks to
  publish, cut or prepare a new version, bump the version, put a tag, or release monospace-cli and
  the workspace crates.
---

# Cutting and Publishing a Version

A version reaches the public by merge plus tag, never by publishing by hand. The pull request to
`main` bumps the version everywhere it is quoted; the annotated tag on the merge commit then runs
`.github/workflows/release.yml`, which builds the binaries and the wasm package, creates the GitHub
Release, updates the Homebrew and Scoop tap, and publishes every publishable crate to crates.io.
This sequence is the one the earlier bump commits already follow; this skill only records it so the
next cut does not have to rediscover it from history.

An external tracker that records a "ship" publishes no code and is not a substitute for this work:
here, publishing means the tag and the workflow it triggers.

## Precondition

- The tree to release is already on `main`, gate-green there. `release.yml` deliberately does not
  run the gate: it assumes the tag names a commit that went through it on `main`. Never tag a
  feature or `-building` branch, however finished it looks.
- The maintainer has confirmed the exact next version. A version on crates.io can never be uploaded
  again or withdrawn and re-uploaded, so the number is the maintainer's call, not a detail to infer
  silently at the end.
- Start from the latest `origin/main`: fetch, fast-forward local `main`, then open the change branch
  from it.
- On a fresh checkout, `cargo xtask setup` has run: `cargo xtask fix` and `cargo xtask check` refuse
  to start without the Node tooling.

## Choose the next version

The workspace publishes together under one version, so there is one number for every crate, the
binary archives, the wasm tarball and the site's download URLs. The maintainer confirms the number
in every case below; the table says what to propose.

| Surface change in this cut                             | Before 1.0.0  | From 1.0.0    |
| ------------------------------------------------------ | ------------- | ------------- |
| Breaks someone who uses the project today              | minor         | major         |
| Backward-compatible addition                           | patch         | minor         |
| Fixes and internal changes only                        | patch         | patch         |
| An addition lands in a cut that was planned as a patch | patch         | **minor**     |
| Pre-release such as `v1.0.0-rc.1` (see the note below) | not supported | not supported |

- **The public surface** is the published crates' APIs, the `monospace-cli` commands and output, the
  JSON description format, and the wasm facade with its TypeScript types.
- **Before 1.0.0** every cut so far has raised only the patch component, whatever feat or fix
  commits it carried. Raising minor for a breaking change is the proposal; declaring `1.0.0` when
  the surface is stable is a separate maintainer decision, never a consequence of commit labels.
- **From 1.0.0** a cut planned as a patch that turns out to carry an addition is a minor: re-decide
  the number before the bump, not after the tag.
- **Pre-releases are not supported.** The workflow only fires on tags of the form `vN.N.N`
  (`release.yml`, `on.push.tags`), so a tag like `v1.0.0-rc.1` would run nothing.
- **Never reuse a published number, and never move a tag.** A tag that was pushed stays on the
  commit it was pushed on. If the tag already exists, `git tag` and `git push` refuse to overwrite
  it; do not delete and recreate it to get around that. The way out of any failure that needs a
  change to the repository is a new version number, whether or not anything was published (see
  _Watch the Release workflow_).

## Workflow

1. **Issue and branch.** Open an issue titled for the cut (`Cut vX.Y.Z: ...`) saying what ships and
   what the tag proves, then `cargo xtask change open <issue>` with no stage suffix. A release bump
   forces no design choice, so it is a one-stage change like the cuts before it. `change open`
   pushes the branch to GitHub; there is no local-only mode.

2. **Bump the version in the files that quote it — and only those.** Past bumps touch the same
   fifteen files every time, sixteen when `README.md` carries a recount (below); a global
   search-and-replace of the old number is not the method, because specs are historical records that
   legitimately keep quoting the version they were written against (for example the spec that names
   an older version's wasm asset). The list:
   - `Cargo.toml`: `workspace.package.version` and the five `workspace.dependencies` pins
     (`=X.Y.Z`). The comment there is the rule: the crates are released together, and bumping the
     version means bumping the five with it.
   - `Cargo.lock`: run `cargo check --workspace` once the pins move. A command that only reads
     metadata, such as `cargo metadata --no-deps`, does not rewrite it. Check the diff names only
     workspace members (the publishable crates, `monospace-wasm` and `xtask`).
   - The contract snapshots in `crates/monospace/src/snapshots/contract/` whose status bar shows the
     version: four quote it (`monospace__frame__tests__*.snap`), and a fifth,
     `the_drop_down_open_over_the_region`, shows the end of the same bar under an open menu. The bar
     is cut at the window width, so **when the new version has more characters than the old one (a
     patch going from one digit to two, `0.9.x` to `0.10.0`, `0.x` to `1.0.0`), the cut moves too
     and more than the version changes**. Run
     `INSTA_UPDATE=always cargo test -p monospace --bin monospace frame::tests` (or
     `cargo insta review`, which needs `cargo-insta` installed by hand), read the diff, delete any
     leftover `*.snap.new`, and report in the pull request's sweep how many cases moved and why. If
     a snapshot moves for a reason other than the version, that is a sweep to report, not a release
     detail.
   - `docs/contextual-ui.md`: the two status rows that quote the version.
   - The five specs that show the status bar: `specs/238-...`, `specs/279-...`, `specs/292-...`,
     `specs/307-...` and `specs/308-...`. A longer version can unalign a table column;
     `cargo xtask fix` repairs that.
   - `site/README.md`, `site/config.js` (version, release URL, the five download URLs and the
     fallback text) and `site/index.html` (version span and the five download links). The site
     comment says it plainly: change the version when cutting a release.
   - `README.md`, only its measured claims: if it quotes test counts or the gate's step count,
     recount them now, update the number or drop it, and record how it was counted in the pull
     request. A number shipped to crates.io inside the packaged README is a claim the release makes,
     and an old one is wrong on arrival.
   - Afterwards, search for the old version and classify every remaining hit as current or
     historical before committing. Current hits that remain are the bug this step exists to catch.

3. **Format, render and run the whole gate.** `cargo xtask fix` first (it re-renders the pictures
   the docs and specs carry, so their status rows take the new version from the binary), then read
   the diff — it should be version lines, the recounts, the snapshot cut described above, and
   nothing else — then `cargo xtask check` with no arguments. Never `git commit --no-verify`. If
   snapshot tests point at a copy of the workspace in a temporary directory, the `target/` cache was
   compiled from that copy (`CARGO_MANIFEST_DIR` is embedded at compile time): clean the affected
   packages, rebuild in this tree and rerun, rather than accepting snapshots from the wrong tree.

4. **Commit.** Conventional Commits, subject `chore(release): prepare vX.Y.Z` (the earliest cuts
   used `build: bump version to vX.Y.Z`; the `chore(release)` form is the one to keep), body saying
   why this release is cut now and what it proves end to end, in the manner of the earlier
   `chore(release)` bumps. Structural and behavioral changes never share this commit; it carries
   neither, only the version.

5. **Open and merge the pull request.** `cargo xtask pr body`, fill every section (the version
   decision and its rejected alternative, what proves it, the sweep if snapshots moved, what was
   observed), then `cargo xtask pr open`. The pull request already runs the `wasm` job of
   `release.yml`, so the package and its smoke test are rehearsed before the tag; wait for it. Merge
   to `main` with a merge commit (the repository allows no other kind) and wait for CI on `main` to
   pass before tagging.

6. **Rehearse the publication, then tag the merge commit and push only the tag.** Fast-forward local
   `main`, confirm its version is `X.Y.Z`, and run `cargo publish --workspace --locked --dry-run` on
   the clean tree: it packages every publishable crate the way the `crates-io` job will, and uploads
   nothing. Then create an annotated tag (`git tag -a vX.Y.Z -m "Release vX.Y.Z"`) on the merge
   commit and push it (`git push origin vX.Y.Z`). Earlier cuts also used lightweight tags and the
   workflow accepts either; annotated is the form to keep. The workflow refuses a tag that does not
   match the workspace version, so a mismatch failing early is the check working.

7. **Watch the Release workflow, do not pre-empt it.** Pushing the tag runs the five binary builds
   and the wasm package build with its smoke test in parallel, then the GitHub Release with every
   archive and checksum once both finish, then the tap update and
   `cargo publish --workspace --locked` as two independent jobs that each need only the release job.
   Publishing by hand first only collides with the `crates-io` job. Read failures from the job logs.
   **A re-run of a failed job keeps the same commit and the same tag, so it never moves anything:**
   use it when the cause is outside the repository (a runner that died, an expired token). Any
   failure whose fix needs a commit is fixed forward in a new pull request and a **new version
   number**; the tag that failed stays where it is. What each job's failure means:

   | Job                           | What already happened                           | What to do                                                                                                                                                                                  |
   | ----------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `build` (any of the five)     | Nothing published; `fail-fast` cancels the rest | Cause outside the repo: re-run failed jobs. Cause in the repo: new number.                                                                                                                  |
   | `wasm`                        | Nothing published                               | Same as `build`.                                                                                                                                                                            |
   | `publish` (the Release)       | Possibly a Release with some archives           | Check `gh release view vX.Y.Z`. A re-run fails with "release already exists": the maintainer decides between deleting that Release for a re-run and a new number. Nothing on crates.io yet. |
   | `tap`                         | Release exists, crates.io is unaffected         | Re-run this job alone once the cause (token `HOMEBREW_TAP_TOKEN`, the tap's own gate) is fixed; it does nothing if the tap is already current.                                              |
   | `crates-io`, nothing uploaded | Release and tap are out                         | Re-run this job once the cause is fixed.                                                                                                                                                    |
   | `crates-io`, partly uploaded  | Some crates are on crates.io for good           | Do not re-run: it fails on the crates already there. The maintainer chooses (below).                                                                                                        |

   **Partial crates.io upload.** The maintainer picks one of two ways out. Either **complete the
   missing crates by hand** with `cargo publish -p <crate> --locked`, from the tagged commit, with a
   crates.io token and in dependency order, because the crates pin each other with `=X.Y.Z`:
   `monospace-core` first, then `monospace-diagram` and `monospace-glyph-sets`, then
   `monospace-description` and `monospace-editing`, then `monospace`, then `monospace-cli` (the
   order `cargo publish --workspace --dry-run` printed; confirm it again). Wait for each crate to
   appear in the index before publishing a dependent. Or **cut a new number** and let the whole
   workflow run again. Do not guess which: the first leaves one version fully published, the second
   leaves a half-published number behind.

8. **Verify the release landed everywhere it should.** Each check has a command:
   - The GitHub Release has five binary archives and their `.sha256` files plus
     `monospace-wasm-vX.Y.Z-bundler.tar.gz` and its checksum, twelve assets in all:
     `gh release view vX.Y.Z --json assets --jq '.assets[].name'`.
   - crates.io shows the new version for every publishable crate (`monospace`, `monospace-cli`,
     `monospace-core`, `monospace-description`, `monospace-diagram`, `monospace-editing`,
     `monospace-glyph-sets`; `monospace-wasm` and `xtask` are `publish = false`). For each one,
     `curl -sA "release-check" -o /dev/null -w "%{http_code}\n" https://crates.io/api/v1/crates/<crate>/X.Y.Z`
     must print `200` (a version that is not there prints `404`).
   - The Homebrew and Scoop tap moved:
     `gh api repos/andresmoschini/homebrew-tap/commits --jq '.[0].commit.message'` reads
     `chore(monospace): release vX.Y.Z`.
   - The site's download URLs resolve: `curl -sIL -o /dev/null -w "%{http_code}\n" <url>` prints
     `200` for each of the five archive links in `site/config.js`, and for the site itself.

## What this skill must not become

- A place to restate `release.yml`. The workflow is the executable version of this process; when
  they disagree, stop, say so in the first paragraph, and ask which of the two is wrong before
  changing either.
- A version number carried in prose. This skill names no current version on purpose: the workspace
  `Cargo.toml` is the only place the current number lives, and a copy here would go stale at the
  next cut.
