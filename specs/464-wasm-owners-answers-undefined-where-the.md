---
status: implemented
decided: "#481"
implemented: "#481"
date: 2026-12-15
---

# Owners answers undefined where the facade promises null

## Why now

The hand-written facade declares `owners` as `(number | null)[][]`, and #454's behavior says an
untouched cell is `null`, but against `monospace-wasm` v0.1.8 a JavaScript consumer observed
`undefined` instead: `serde_wasm_bindgen::to_value` serializes `Option::None` as `undefined`, and
the crate's own tests could not see it because they serialize through `serde_json`, where `None` is
`null`. The violating consumer worked around it (`cell ?? null`); the fix belongs at this boundary.

Measured on 2026-12-15 against the v0.1.9 release tarball in Node, the runtime answer is already
`null` — `typeof owners[0][0]` is `object` and `owners[0][0] === null` — on both `renderDescription`
and `session.render`. The change that repaired it is the `to_js` serializer with
`serialize_missing_as_null(true)` introduced by #450, which every object answer at this boundary now
passes through. What remains, in the classification of _Four kinds of gap_ in
[`CONTRIBUTING.md`](../CONTRIBUTING.md), is **partial**: the behavior exists but nothing holds it.
No test executes the exported functions, so a serializer change tomorrow reintroduces `undefined`
silently, and the one native test that names this contract proves only the `serde_json` spelling,
which cannot fail this way.

This lands together with #479 on one branch and in one pull request, by the maintainer's choice of
2026-12-15: #479 adds a new `null` answer (`footprint()` of an empty diagram) whose correctness is
exactly this contract, both ship in v0.1.10, and the boundary assertions this spec adds are the
evidence that answer stands on. The companion spec is
`specs/479-wasm-expose-the-diagram-footprint-on-mon.md`, on this same branch.

## Scope

### In

- Runtime assertions in `crates/monospace-wasm/example.ts` that an untouched cell is `null` — not
  `undefined` — in the picture `renderDescription` answers and in the picture `session.render`
  answers. The example is typechecked against the facade by the gate and executed against the
  packaged module by the release smoke test, so the assertions hold the contract at the boundary a
  JavaScript caller actually crosses.
- The native test's own account corrected where it overstates: it serializes the wire picture
  through `serde_json`, so it holds the shape of the DTO, and its comment says so; the boundary half
  is the example's.
- An audit, recorded in the pull request body, that every object answer at this boundary passes
  through the one `to_js` serializer (or answers `JsValue::NULL` explicitly, as the id-returning
  calls do), so no path still serializes `None` as `undefined`.

### Out

- Any change to the facade's declared types: `(number | null)[][]` already says what the runtime
  must do, and #454's behavior already promised it.
- Removing the studio consumer's `cell ?? null` workaround. That is studio's change, after the
  v0.1.10 pin bump that carries this fix's proof.
- The footprint surface itself, which is #479, the companion on this branch. This spec's assertions
  are kept separate from #479's so each contract can fail on its own evidence.

## The decision

**D1 — the contract is held by executing the exported functions, not only by serializing DTOs
natively.**

**Answer:** the example asserts `owners` cells are `null` in pictures produced by the exported
JavaScript functions, executed against the packaged module. **Why not** a native test alone: the
defect lives in `serde_wasm_bindgen`'s serializer, and a `serde_json` round trip answers `null` for
`None` by construction — the gap is only observable across the wasm boundary, which is where the
issue observed it and where the proof must run. The example is the one vehicle the gate and the
release smoke test both execute against the real module. **Answered by** the maintainer, in #464.

**D2 — one serializer door for every object answer, kept as it stands.**

**Answer:** `to_js`, with `serialize_missing_as_null(true)` and maps as objects, remains the only
way a DTO becomes a JavaScript object at this boundary, exactly as #450 introduced it. **Why not**
the per-call fix the issue nominated at filing time (`serialize_missing_as_null` in
`render_description_js` alone): that call site no longer serializes for itself, and a fix scoped to
one export would leave the session's render — the same picture type, the same promise — to drift
separately. One door is what makes the audit in _Scope_ a checkable claim. Keeping the option also
covers a `None` at the root of a value, not only in fields: in serde-wasm-bindgen 0.6.5
`serialize_none` delegates to `serialize_unit`, which honors the same flag — the mechanism #479's
empty-footprint `null` relies on, verified in the crate's source and again by the example's runtime
assertion there. **Answered by** the maintainer, 2026-12-15, on the measurement recorded in _Why
now_.

**D3 — one branch and one pull request for #464 and #479, with both spec files landing in it.**

**Answer:** as in the companion spec's D5: both specs committed here as `draft` with decisions
answered, implemented on this branch, and moved to `implemented` naming this pull request as both
agreement and implementation when it opens. **Why not** two changes in sequence: the footprint's
`null` answer should not ship before the boundary proof that `null` reaches JavaScript as `null`,
and both fixes target v0.1.10. The deviation from one-issue-one-branch-one-pull-request is the
maintainer's, recorded here and in the pull request body. **Answered by** the maintainer,
2026-12-15.

## Model slice

None. No section of [`docs/model.md`](../docs/model.md) or
[`docs/diagram-model.md`](../docs/diagram-model.md) changes: ownership of a cell is the buffer's
existing fact, and this spec is about how that fact is spelled across the wasm boundary. The promise
being held was made by #454's behavior and the facade's types, which this change does not amend.

## Public surface

Nothing changes. `RenderedPicture.owners` remains `(number | null)[][]`; `renderDescription` and
`session.render` keep their signatures; the only surface movement is that the runtime now provably
answers what the types already declared. Internally, `to_js` remains the boundary's one object
serializer.

## Behavior

1. An untouched cell in a `renderDescription` picture is `null` at the JavaScript boundary:
   `owners[r][c] === null` holds and `undefined` never appears, including for an empty window, where
   every cell is `null`.
2. An untouched cell in a `session.render` picture is `null` by the same measure.
3. A decided cell still answers its front-most figure's id as a number, in both pictures — the
   existing example assertions over decided cells hold unchanged.
4. The id a call has none of (`perform` on a no-op command, `undo` at the oldest position, `redo` at
   the newest) remains `null` and never `undefined`; these already answer an explicit
   `JsValue::NULL` and are covered here as a regression, not a change.
5. If the reproduction step — packaging the current code and executing the example against it —
   contradicts the measurement in _Why now_ and shows `undefined` on any path, that path is fixed at
   the `to_js` door only, and the example's assertions must be shown to fail before the fix and pass
   after it. No per-call serializer is introduced.
6. No other answer at the boundary changes: texts, ids, descriptions and refusals are byte-for-byte
   what they were, and the portable crates' suites pass unchanged.

## Examples

Observed against the v0.1.9 tarball in Node on 2026-12-15, and to be asserted by the example on this
branch against its own packaged build:

```ts
const picture = renderDescription({ next_id: 1, shapes: [] }, { x: 0, y: 0, width: 2, height: 2 });
picture.owners[0][0] === null; // true; typeof picture.owners[0][0] === "object"
```

```ts
const session = MonospaceSession.open({ next_id: 1, shapes: [] });
session.render({ x: 0, y: 0, width: 2, height: 2 }).owners[0][0] === null; // true
```

Against v0.1.8 the same probes answered `undefined`, which is the observation that distinguishes a
holding assertion from a vacuous one.

## What proves it

- Rules 1 and 2 by assertions in `crates/monospace-wasm/example.ts` over untouched cells from both
  exported surfaces, executed by the release smoke test against the packaged module (the `wasm` job
  of the release workflow runs it on every pull request) and typechecked by the gate's `types` step.
  Rule 3 is held by the example's pre-existing decided-cell assertions, which pass unchanged.
- Rule 4 by runtime assertions in `crates/monospace-wasm/example.ts` that `perform` on a no-op
  command, `undo()` at the oldest position, and `redo()` at the newest position each answer `null`
  (strict `=== null`), complementing the example's existing history assertions.
- The native wire-shape test remains as the DTO-level half, with its comment corrected to say it
  serializes through `serde_json` and proves the shape, not the JavaScript spelling.
- Rule 5 is conditional on the reproduction contradicting _Why now_; if it does not, the measurement
  stands as this spec's record and no serializer code changes — the sweep then reports `Unchanged.`
  for product code, with the new assertions as the only change in behavior coverage.
- Rule 6 by the full gate (`cargo xtask check`) on the branch — with the portable crates' suites
  passing unchanged — and the pull-request CI run of the packaged smoke test, which is the
  authoritative execution of the example against this branch's build.

## Open questions

- None blocking. Whether the example should also assert the footprint `null` shape belongs to #479's
  spec, where it is listed; the two assertions fail for different reasons and are kept on their own
  evidence.
- Studio removes its `cell ?? null` workaround once it pins a release carrying this proof. That
  cleanup is studio's, sequenced after the v0.1.10 bump, and is not this change's to make.
