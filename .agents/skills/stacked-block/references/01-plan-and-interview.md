# Phase 1 — Plan & Decision Interview

Use this phase to turn a broad feature goal into an unambiguous, ready-to-execute block dossier
without jumping into code prematurely.

## Step 1A — Scoped Research & Findings

1. **Delegate cross-file discovery** to read-only research/explore subagents available in your
   harness (fast/light tier for broad file/test scans; strong tier for subtle architecture/state
   comparisons) so the coordinator's context stays clean. When fanning out in parallel for read-only
   research or audit, cap concurrency at **3–5 simultaneous subagents**.
2. Collect **verified facts** before forming opinions:
   - Current repository state (`main`, open PR stack, relevant open GitHub issues/trackers).
   - Existing model docs (`docs/model.md`, `docs/diagram-model.md`, `docs/editing-model.md`,
     `docs/application-model.md`), contracts, and specs (`specs/NNN-<slug>.md`, `## Behavior` /
     `## What proves it`) that overlap with or constrain the requested features.
   - Available platform/API/runtime primitives (what already exists vs. what would require upstream
     changes or new dependencies).
   - Test suites, shared fixtures, and repo-specific invariants declared in `AGENTS.md` and
     `CONTRIBUTING.md`.
3. Flag any code-vs-doc disagreements immediately.

## Step 1B — Decision Interview (Mandatory After Main Analysis)

Do **not** silently invent product, UX, scope, or architecture decisions. After Step 1A:

1. **Present a concise findings summary** (what already exists, what is missing, blockers or
   zero-blocker opportunities, and proposed block partition).
2. **Interview the maintainer on every genuine fork** — choices with more than one defensible
   answer:
   - Scope boundaries (what enters this block vs. stays out of scope).
   - Base branch strategy (stack on `main`, wait for an open PR to merge, or stack on an existing
     branch).
   - UX / interaction choices, error/rollback semantics, shortcuts, and edge cases.
   - Issue/tracker linking (`Closes #N` vs. `Refs #T`), whether cross-cutting summaries need an
     optional catch-up branch, and any post-merge release or changelog work.
   - Live/external verification cut policy (what to do if an external credential or service check
     cannot run unattended).
3. **How to run the interview:**
   - Use your harness's question/multiple-choice tool for crisp forks (2–4 questions per round), or
     concise numbered questions with a **recommended default** on each item.
   - Keep rounds tight (1–2 rounds max); never ask trivia you can verify from the codebase.
   - **Low-time / default-driven shortcut:** if the maintainer explicitly states they have no time
     for decisions (or wants strict parity with an existing reference/spec), present the full list
     of proposed defaults in a single message so they can approve with one line ("accept defaults" /
     tweak 1–2 items).

## Step 1C — Write the Dossier & Draft Specs

Create `<drafts-root>/YYYY-MM-DD-<project>-<wave-slug>/` outside the target repo (see `SKILL.md`)
with:

### `00-contexto-y-hallazgos.md`

- Block goal and precondition (exact base branch/PR/dependency version).
- Verified codebase/API findings with exact file paths and symbols (no guessing).
- Table of relevant GitHub issues/trackers, affected docs, and existing contracts/tests.
- Explicit **Out of scope** list.

### `01-decisiones.md`

- Numbered closed decisions (`D1`, `D2`, ...), each recording: **Decision · Reason · Discarded
  alternative**.
- Canonical stack partition table:
  `| # | Branch | Base | Scope / Spec | Issues (Refs/Closes) | Model tier |`
- Ordering rationale (why branch `i` precedes branch `i+1`).

### `02-dudas-abiertas.md`

- Remaining risks, subtle edge cases, and interactions with existing tests and contracts (explicitly
  listing any existing spec rules or contract tests in `## What proves it` that must remain intact).
- Concrete technical mitigations per branch.
- Any unresolved items to confirm right before starting execution (each with a recommended default).

### `specs/NNN-<slug>.md` (only when the block adds new specs)

Follow Monospace's spec format strictly (`specs/README.md`, with `NNN` = GitHub issue number and the
exact 9 headings: `Why now`, `Scope`, `The decision`, `Model slice`, `Public surface`, `Behavior`,
`Examples`, `What proves it`, `Open questions`):

- Keep every rule in `## Behavior` concrete, testable, and free of ambiguous wording so
  `## What proves it` can name the test holding each rule cleanly.
- Keep historical specs as records of their original changes; record consolidated domain rules in
  `docs/model.md`, `docs/diagram-model.md`, `docs/editing-model.md`, or `docs/application-model.md`
  instead.

### `04-plan-de-commits.md`

- Header stating: external working file only (never commit), exact precondition, and Kent Beck split
  rule (`prep` / `beh` / `docs`).
- Numbered branch sections matching the stack table, each with `- [ ]` items representing small,
  independently green commits.
  - Put test fixture/isolation migrations in their own `prep:` commit(s).
  - Never mix unrelated layers (e.g., UI + backend + docs) in one commit.
  - Plan the living-doc amendment in each feature PR that changes a rule. Identify the owning
    sections in `## Model slice`.
  - When a branch creates or serves a spec (`specs/NNN-<slug>.md`), stage new specs with
    `git add specs/...` before running `cargo xtask verify` (`specs`, `numbering`, and `render` read
    `git ls-files`), keep a draft spec in `status: draft` (or preserve `status: agreed` and its
    `decided` PR if already agreed) through `gh pr create --base <previous-branch>`, and schedule a
    closing `docs(spec): mark NNN implemented in #<PR>` commit setting `status: implemented`,
    `decided`, and `implemented` with real `#<PR>` numbers once GitHub returns `#<PR>`.
  - Keep coupled doc-and-test invariants declared by the repo in a single commit when tests assert
    parity between them.
- Closing `## Al cerrar cada rama` gate checklist (`cargo xtask verify` / `cargo xtask check`) and
  `## Notas de ejecución` section.

### `03-prompt-agente-desatendido.md` (or post-merge resume prompt)

A copy-pasteable prompt containing:

- Instruction to load the `stacked-block` skill (`references/02-execute-stack.md`).
- Exact preconditions to verify before starting (and any delta check if waiting on a prior PR
  merge).
- Reading list (dossier files + repo `AGENTS.md` / `CONTRIBUTING.md`).
- Hard guardrails, stack table, per-branch implementation hints, cut policy (if any), and required
  closing report format.
- If the block is paused pending a PR merge or final interview confirmation, name it clearly (e.g.
  `03-prompt-retomar-tras-pr<N>.md`) and make the confirmation step explicit before cutting the
  first branch.

### `prompts-post-stack/` (always required)

Load [04-post-stack-prompts.md](./04-post-stack-prompts.md) and generate **all five** post-stack
prompts for every block (both multi-PR stacks and single-PR dossiers):

- `prompts-post-stack/ps1-revisor-pr.md`
- `prompts-post-stack/ps2-fixer-comentarios-pr.md`
- `prompts-post-stack/ps3-rebase-pila.md`
- `prompts-post-stack/ps4-auditoria-final-go-nogo.md`
- `prompts-post-stack/ps5-merge-pila.md`

Customize every prompt to the block — never emit generic boilerplate. Populate the exact dossier
path, repository/worktree and anti-parallel-stack PR filter, bottom-up branch order, closed
decisions (`D1..Dn`) that must not be reopened, PR-specific audit axes derived from `00`–`02`, and
Monospace's native verification and CI signals. Generating `ps5-merge-pila.md` does **not**
authorize merging; keep the explicit `PS4` `VERDICT: GO` + maintainer authorization barrier intact.

## Validation Before Finishing Phase 1

- Confirm every dossier file is consistent (same branch names, spec IDs, issue numbers, and
  out-of-scope boundaries across `00`–`04`).
- Confirm all five files in `prompts-post-stack/` (`ps1-revisor-pr.md` through `ps5-merge-pila.md`)
  exist and match `01-decisiones.md` and `04-plan-de-commits.md`:
  - Zero hardcoded vendor or model names (only `_Review by: <tool> (<model>)_` and functional
    tiers).
  - Exact branch names, base order, issue links, and block-specific audit axes.
  - Explicit American English requirement for all GitHub reviews, inline comments, thread replies,
    and `GO`/`NO-GO` verdicts.
  - Explicit `PS4` `GO` verdict plus maintainer authorization barrier in `ps5-merge-pila.md`.
- Confirm no files were accidentally created or modified inside the target git repo.
