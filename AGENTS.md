# Monospace — instructions for agents

Follow the rules below in every session. Rules live **only** in `AGENTS.md` and `CONTRIBUTING.md` (a
rule written in another file is not a rule; if the two disagree, flag it in the first paragraph and
ask while `CONTRIBUTING.md` governs meanwhile). `docs/` and `.agents/skills/` hold technical
reference and task-routed procedures — read them only when your task touches their area:

| When working on                                                                     | Read                                     |
| ----------------------------------------------------------------------------------- | ---------------------------------------- |
| Gate steps, `xtask`, formatters, dependencies, `.githooks/`, or rules               | `CONTRIBUTING.md`                        |
| Domain vocabulary, rendering rules, and diagram model                               | `docs/model.md`, `docs/diagram-model.md` |
| End-to-end change walkthrough                                                       | `docs/workflow.md`                       |
| Specification format (for `-deciding` stages)                                       | `specs/README.md`                        |
| Pull request body                                                                   | `.github/pull_request_template.md`       |
| Task procedures (`decide-spec`, `build-change`, `release-version`, `stacked-block`) | `.agents/skills/`                        |

## Gate and commands

- `cargo xtask check` is the single definition of green (`pre-commit` and CI run it with no
  arguments). Never commit with `--no-verify`, and never add a check outside the gate.
- At commit and PR boundaries, run `cargo xtask verify` (runs `fix`, then `check`); run
  `cargo xtask setup` after lockfile changes, and `cargo xtask render` when a change moves a tracked
  picture.
- Iterate with focused loops: `cargo check -p <crate>`, `cargo test -p <crate>`, and
  `cargo xtask check [step...]` (stage new specs first so `specs`, `numbering`, and `render` see
  them via `git ls-files`). Never call a focused run "gate green"; report what actually ran.
- Change and PR helpers: `cargo xtask change open|use|status <issue>`, `cargo xtask pr body|open`,
  and `cargo run -p monospace-cli` (bare `cargo run` is ambiguous).
- Ask before adding any dependency (see `CONTRIBUTING.md` for pinning and release-age rules).

## Domain invariants

- **English in the repository.** Code, comments, `README`, `docs/`, specs, commits, PR bodies, CLI
  output, and error messages are American English; conversation with the maintainer may use any
  language.
- **Portable core.** `monospace-core` holds all domain logic and may not assume a CLI, TUI, or
  terminal (`wasm` enforces portability); `monospace-cli` holds no domain logic; `monospace` is
  reserved for the interactive TUI.
- **Pinned toolchain.** Rust edition 2024 pinned in `rust-toolchain.toml` (no nightly-only
  features); Node pinned in `.nvmrc`.
- **Dependency-free `xtask`.** `xtask` uses Rust `std` only so it never bends the dependency policy
  it guards.

## Habits and session hygiene

Context cost scales quadratically with session length.

- **Flag disagreements first.** When code and a document or spec disagree, say so in the first
  paragraph and ask which is right rather than reconciling silently.
- **No hand-waved cost arguments.** Do not argue that changing something repeatedly is expensive;
  where true, a test, migration, or public API pays that cost and names it.
- **Read the part, not the file.** Use line ranges or grep with context on large docs
  (`docs/model.md`, `docs/diagram-model.md`, `docs/glyph-sets.md`); name files rather than copying
  counts into prose.
- **Delegate cross-file discovery** to a read-only `research` subagent so broad lookups stay out of
  the primary context.
- **Scope git output and wait reactively.** Prefer `git status -s` and `git diff --stat`; never poll
  background tasks. Keep one session per stage or task (`/compact` or `/new` when scope shifts).

## Change flow and commits

- **Default to one stage (`NNN-slug`, `Closes #NNN`)** for _Two-Way Doors_ (reversible fixes,
  refactors, incremental features, tooling/doc changes). Use two stages (`NNN-slug-deciding` with
  `Refs #NNN` → `NNN-slug-building` with `Closes #NNN`) only for _One-Way Doors_ (hard-to-reverse
  contracts or upfront consensus), and `stacked-block` optionally for planned multi-PR blocks.
- **Read the model first.** If a change needs a rule `docs/model.md` or `docs/diagram-model.md`
  lacks, update the model in the same increment. Derive the slug once from the issue title.
- **Atomic commits (Kent Beck order).** Conventional Commits, each passing `cargo xtask check`: keep
  preparatory refactors (no behavior change) separate from small behavior commits with tests. Split
  any subject that needs "and".
- **Linear history.** Never `git merge` or merge-based `git pull` on working branches; rebase
  instead and push rewritten branches with `--force-with-lease`.
