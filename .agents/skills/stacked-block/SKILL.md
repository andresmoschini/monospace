---
name: stacked-block
description: >-
  Plan, interview, execute unattended, resume, and resolve PR reviews for multi-PR feature blocks
  using an external drafts dossier, atomic Kent Beck commits, sequential subagent delegation, and
  linear stacked branches. Use whenever the user asks to work in a stacked block ("trabajo en
  bloque", "ola", "wave"), create a block dossier and draft specs, run or continue an unattended PR
  stack, or resolve review feedback across an open PR stack.
---

# Stacked Block Workflow

> **Synced from:** `monospace-studio` commit `d2455f9` (`monospace-studio` owns the canonical copy
> of this skill; adapted here to Monospace's `cargo xtask verify` / `cargo xtask check` gate
> commands, native living models, and `specs/NNN-<slug>.md` / stacked-PR contracts).

Run multi-feature increments as clean, bisectable PR stacks with an external planning dossier
(`<drafts-root>/YYYY-MM-DD-<project>-<wave-slug>/`). This skill supports **any** kind of feature
block (new capabilities, UX improvements, architecture refactors, parity waves, or bug-fix waves),
not only migrations.

## Choose the Active Mode

Read **only** the reference file for the phase you are running:

| User intent                                                                                                    | Mode                                | Reference to read                                                                                                                                                            |
| -------------------------------------------------------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Plan a new feature block, research codebase, run decision interview, write dossier and draft specs             | **Plan & Interview**                | [references/01-plan-and-interview.md](./references/01-plan-and-interview.md) (loads [references/04-post-stack-prompts.md](./references/04-post-stack-prompts.md) in Step 1C) |
| Execute a planned block unattended, or resume an interrupted stack from `04-plan-de-commits.md`                | **Execute / Continue**              | [references/02-execute-stack.md](./references/02-execute-stack.md)                                                                                                           |
| Run post-stack review, fixes, re-stack, final `GO`/`NO-GO` audit, or explicitly authorized merge (`PS1`–`PS5`) | **Review & Re-stack (`PS1`–`PS5`)** | [references/03-review-and-restack.md](./references/03-review-and-restack.md)                                                                                                 |

When starting a brand-new block from scratch, **always finish Plan & Interview (including user
confirmation of open decisions)** before writing repo commits or opening PRs, unless the user
explicitly hands you an already-approved dossier and asks to execute directly.

## Non-Negotiable Guardrails (All Modes)

- **Never** merge PRs or branches, deploy, pass `--no-verify`, add dependencies without prior
  approval, edit `node_modules` or external repos, close issues manually, or invoke state-changing
  release tools unless explicitly authorized.
- **Keep the external dossier outside git.** Files in `<drafts-root>/.../` (especially
  `04-plan-de-commits.md`) must never be committed to any branch.
- **Respect the repo's language split.** Planning dossiers, interviews, and status reports use the
  maintainer's language; repository artifacts (code, specs, comments, commit messages, PR bodies)
  use the repository's required language (English).
- **Living docs first.** Amend the owning living document (`docs/model.md`, `docs/diagram-model.md`,
  `docs/editing-model.md`, or `docs/application-model.md`) in the same PR that changes a rule. In
  `## Model slice`, list the changed rules and link to the amended sections, or explain why the
  current models still apply. Follow `AGENTS.md` and `CONTRIBUTING.md`; this skill describes the
  procedure.
- **Verify preconditions before mutating.** Confirm clean working tree, synced base branch, and
  required prior PRs/tooling before cutting branches. If a precondition is missing, stop and report.
- **One green definition.** Use `cargo xtask verify` (`fix` then `check`) during local iteration and
  at every commit and PR boundary, while keeping `cargo xtask check` (the full quality gate) as the
  single definition of green. Never call a focused test run "gate green"; report what actually ran.
- **Sequential single-writer, bounded parallel readers.** Run at most **one** write subagent at a
  time (`1` branch = `1` fresh subagent). Parallel fan-out is allowed only for read-only
  research/audit subagents, capped at **3–5 simultaneous subagents**.
- **Provider-agnostic model tiers and auto-escalation.** Use a **fast/light** tier for bounded
  exploration, verification, and mechanical branches, and a **strong** tier for design, complex
  implementation, and adjudication. Automatically escalate to a fresh strong-tier subagent after **2
  consecutive failures** of the full gate.
- **Compact handoff contract.** Every delegated subagent returns **<=10 lines** containing the
  minimum fields: `status`, `tier/model`, `attempts`, `gate`, `files`, and `blockers`.
- **Stop on spec/code conflicts.** If a spec contradicts existing code or a criterion cannot be
  satisfied, do not reconcile silently — stop at that point, document the conflict in the PR/issue
  or handoff, and report it.
- **Linear history only.** Never `git merge` or merge-based `git pull` on working branches. Rebase
  with `--update-refs` or `--onto`, and push rewritten branches with `git push --force-with-lease`.
  Never rewrite commits already merged into `main`.
- **Post-merge handoff.** Deploying, live production verification, and post-deploy release logging
  belong outside the unattended stack.

## Standard Dossier Layout

`<drafts-root>` is a directory outside the target repository (not every repository has a companion
drafts repo). If `<drafts-root>` is not already known from the session or maintainer instructions,
ask the maintainer before creating files.

```text
<drafts-root>/YYYY-MM-DD-<project>-<wave-slug>/
├── 00-contexto-y-hallazgos.md      # Verified repo findings, affected docs/tests, out of scope
├── 01-decisiones.md                # Closed decisions (D1..Dn: decision · reason · alternative) + stack table
├── 02-dudas-abiertas.md            # Open questions, risks, spec/test interactions, mitigations
├── 03-prompt-agente-desatendido.md # Self-contained execution (or post-merge resume) prompt
├── 04-plan-de-commits.md           # Living commit checklist (never committed to repo)
├── prompts-post-stack/             # Always generated in Phase 1 (customized to the block)
│   ├── ps1-revisor-pr.md           # Independent read-only PR reviewer
│   ├── ps2-fixer-comentarios-pr.md # Bottom-up comment fixer (no intermediate rebase)
│   ├── ps3-rebase-pila.md          # Worktree-safe linear re-stack & SHA reconciliation
│   ├── ps4-auditoria-final-go-nogo.md # Final strong-tier audit & binding GO/NO-GO gate
│   └── ps5-merge-pila.md           # Commit-merge executor (only after PS4 GO + explicit authorization)
└── specs/
    └── NNN-<slug>.md               # Optional repo-ready draft specs (NNN = GitHub issue number)
```

Optional file added only when needed: `05-prompt-continuacion.md` (mid-stack resume).

## Canonical Stack Topology

1. **Branch 0 (`docs/specs-XXX-YYY`, base `main` or agreed base — optional, only when the block
   needs upfront combined review of new specs):** copies `specs/NNN-<slug>.md` (`NNN` = GitHub issue
   number, using the 9 exact headings from `specs/README.md`) in `status: draft`, stages them with
   `git add specs/...` before running `cargo xtask verify` (`specs`, `numbering`, and `render` read
   `git ls-files`), and opens a draft PR via `gh pr create --base main` (**not merged standalone**).
   When upfront combined review is not needed, placing each spec directly on its implementing branch
   avoids leaving temporary `draft` specs on `main`.
2. **Feature branches (`feat/NNN-<slug>` or `chore/...`, base = previous branch, or the agreed base
   for the first branch without Branch 0):** implement one slice per branch using Kent Beck commit
   order (`prep` → `beh` → `docs`). Amend the owning living docs (`docs/model.md`,
   `docs/diagram-model.md`, `docs/editing-model.md`, or `docs/application-model.md`) in that PR.
   When serving a spec (`specs/NNN-<slug>.md`), resolve `_pending_` and populate `## What proves it`
   with the tests proving each rule in `## Behavior`, keeping a draft spec in `status: draft` (or
   preserving `status: agreed` and its `decided` PR if already agreed) through
   `gh pr create --base <previous-branch>` (do **not** use `cargo xtask pr open`, which hardcodes
   `--base main`). Once GitHub assigns `#<PR>`, add a closing
   `docs(spec): mark NNN implemented in #<PR>` commit setting `status: implemented`,
   `decided: "#<PR>"` (or `"#<deciding-PR>"` if an earlier `-deciding` PR merged — never point
   `decided` at an unmerged Branch 0 draft PR), and `implemented: "#<PR>"` (required by
   `xtask/src/spec.rs`), run `cargo xtask verify`, and push before cutting the next branch. Do not
   amend existing historical specs as living documentation.
3. **Optional final branch (`docs/<wave>-catchup`, base = last feature branch):** update
   cross-cutting summaries such as the README or overview diagrams. Feature rules already live in
   the owning documents.
