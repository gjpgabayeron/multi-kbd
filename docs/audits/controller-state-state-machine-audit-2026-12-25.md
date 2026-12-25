---

status: completed
date: 2026-12-25
---

# ControllerState state machine audit

> **Overall result: CONDITIONAL**
> Findings: 0 critical · 0 high · 1 medium · 2 low · 1 info

## Audit scope and method

- Machine(s) audited: `ControllerState` — flag-cluster implicit machine
  (one held/not-held flag per Controller Function) plus its derived
  `ControllerReport` projection, in
  `crates/multikbd-core/src/controller.rs`.
- Audit unit: `ControllerState` (chosen by the user at audit start from
  the Step 0 inventory). The other Phase 2 candidates (persistence /
  `ConfigStore` lifecycle, Slot / InputAssignment lifecycle) are separate
  runs.
- Boundary — included: `crates/multikbd-core/src/controller.rs` whole
  file (the Controller Function universe at lines 17-138 defines the
  event alphabet; `ControllerState` at lines 280-404 is the machine;
  `report()` / `from_held_functions()` at lines 255-265 and 331-393 are
  its readers/projection); the controller section of
  `crates/multikbd-core/tests/domain.rs` (lines 78-197).
- Boundary — excluded: `model.rs`, `validation.rs`, `persistence.rs`
  (neighbouring machines, not read except for usage greps);
  `crates/multikbd-windows/` and `crates/multikbd-app/` (no finding
  refers to them); the future Phase 4 engine (`docs/implementation-plan.md`
  T024-T027, not yet implemented).
- External dependencies: none inside the boundary. No timers, queues,
  callbacks, persistence, or logging exist in the audited code.
- Source-of-truth hierarchy used: project docs (`docs/implementation-plan.md`
  T015 at line 61 and the Phase 2 Progress entry at line 183;
  ADR-0002 as cited in `controller.rs` lines 5-7; `GLOSSARY.md`
  "Controller Function" and "Virtual Controller" at lines 15-25) >
  tests (`crates/multikbd-core/tests/domain.rs`) > code patterns
  (anything resting only on these is labelled _inferred_). No rung-1
  spec was supplied for this run beyond the plan.
- Mode: C — Audit + Document + Fix (selected by the user in the
  mandatory start prompt). This document was created before any fix;
  as-found sections below are preserved verbatim through the loop.
- Evidence commands run: `cargo fmt --all --check` → exit 0;
  `cargo clippy --all-targets --all-features -- -D warnings` → exit 0;
  `cargo test -p multikbd-core` → 42 passed, 0 failed.
- Verification baseline (Mode C): same three commands, run before the
  first fix on a clean tree at `a74d5f5` (`feat: implement Phase 2
  domain core`, branch `feat/phase-2-domain-core`) → fmt exit 0,
  clippy exit 0, 42 tests passed. `git status` at entry: clean, no
  pre-existing dirty files, so no dirty-overlap warning applies.
- Commit authorization (Mode C): not authorized.
  `AGENTS.md` permits commits only on explicit instruction in the
  conversation, and none was given for cycle commits. The cycle log
  therefore records prescribed file groupings and proposed subjects
  instead of executed commits.
- Searched: all Rust sources under `crates/` (usage greps for
  `ControllerState`, `from_held_functions`, `.report()`,
  `held_functions`, `held_count`; glob of `crates/**/*.rs` — 10 files);
  `docs/implementation-plan.md` (T015, Phase 4 tasks, risk table);
  `GLOSSARY.md`.
- Not searched: third-party dependency internals; git history beyond
  `git log --oneline -3`; Windows spike/example behaviour (no
  `ControllerState` references exist there).

## Reconstructed state machine

### ControllerState (per-function projection)

Each Controller Function `f` has an independent two-state projection.
The aggregate state is the 24-flag combination; `clear()` is the only
event that touches every projection at once. The derived report is a
pure reader, reconstructed separately in the projection table below.

```mermaid
stateDiagram-v2
    [*] --> NotHeld
    NotHeld --> Held: press(f)
    Held --> NotHeld: release(f)
    Held --> Held: press(f) / deliberate no-op
    NotHeld --> NotHeld: release(f) / deliberate no-op
    Held --> NotHeld: clear() (all functions)
    NotHeld --> NotHeld: clear() (all functions) / deliberate no-op
```

| #   | State                          | Event            | Guard | Action / side effects                     | Next state (or rejection)     | Evidence                            | Certainty |
| --- | ------------------------------ | ---------------- | ----- | ----------------------------------------- | ----------------------------- | ----------------------------------- | --------- |
| 1   | (creation)                     | `new()` / `Default` | —   | all 24 flags false                        | NotHeld (all functions)       | `controller.rs:285-295`             | confirmed |
| 2   | NotHeld(f)                     | `press(f)`       | none  | `held[index(f)] = true`; no side effects  | Held(f)                       | `controller.rs:298-300`             | confirmed |
| 3   | Held(f)                        | `release(f)`     | none  | `held[index(f)] = false`; no side effects | NotHeld(f)                    | `controller.rs:303-305`             | confirmed |
| 4   | Held(f)                        | `press(f)`       | none  | flag stays true (deliberate no-op)        | Held(f)                       | `controller.rs:283-284, 298-300`    | confirmed |
| 5   | NotHeld(f)                     | `release(f)`     | none  | flag stays false (deliberate no-op)       | NotHeld(f)                    | `controller.rs:283-284, 303-305`    | confirmed |
| 6   | Held (any subset)              | `clear()`        | none  | all 24 flags false                        | NotHeld (all functions)       | `controller.rs:308-310`             | confirmed |
| 7   | NotHeld (all functions)        | `clear()`        | none  | flags stay false (deliberate no-op)       | NotHeld (all functions)       | `controller.rs:308-310`             | confirmed |
| 8   | Held(f)                        | `press(g)` / `release(g)`, g ≠ f | none | flag f unchanged (projection independence) | Held(f)                       | `controller.rs:298-305` (single-flag writes) | confirmed |

No state is terminal: every projection has outgoing `press`/`release`
transitions and the aggregate always accepts `clear()`. There are no
rejection behaviours: the event alphabet is the closed
`ControllerFunction` enum, so an invalid function cannot be expressed;
`from_index` returns `Option` for out-of-range indexes
(`controller.rs:132-137`). Writer reconciliation: every writer found by
grep maps to a row — `press`/`release`/`clear` definitions
(`controller.rs:298-310`), the `from_held_functions` construction loop
(`controller.rs:259-265`, rows 1-2), and the test call sites in
`tests/domain.rs` (rows 2-7). No writer is unmapped, and no reader
assumes a state the table cannot reach.

#### Derived report projection (reader, not a state transition)

| #   | Input (held flags)                                | Output                                                                                                  | Evidence                            | Certainty |
| --- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ----------------------------------- | --------- |
| P1  | Held button function (A/B/X/Y, bumpers, Back, Start, stick presses) | corresponding `ButtonSet` bit set, others unchanged             | `controller.rs:337-352`             | confirmed |
| P2  | Exactly one D-pad direction of an axis held       | that direction's bit set; both directions held → neither bit (cancel) | `controller.rs:354-365`             | confirmed |
| P3  | Stick axis: positive only / negative only / both or neither | `AXIS_MAX` / `AXIS_MIN` / 0 (`axis()` helper)                       | `controller.rs:369-381, 398-404`    | confirmed |
| P4  | Trigger held / not held                           | `TRIGGER_FULL_PRESS` (255) / 0                                        | `controller.rs:382-391`             | confirmed |
| P5  | Nothing held                                      | report equals `ControllerReport::NEUTRAL` (all-zero)                  | `controller.rs:244-253, 267-277`    | confirmed |

## Layer verdicts

| Layer             | Verdict       | Basis                                                                             |
| ----------------- | ------------- | --------------------------------------------------------------------------------- |
| Structural        | PASS          | One info finding only (SM-001); graph is complete, deterministic, no dead ends  |
| Semantic / safety | PASS          | No findings; idempotence, determinism, and cancellation match documented intent |
| Verification      | FAIL — SM-002 | Medium test-coverage finding over projection rows P1/P2/P3/P4                    |

## Findings

### Structural findings

#### SM-001: Function-count literal 24 repeated across the machine definition

- Severity: info
- Confidence: confirmed
- Evidence: the literal 24 appears independently at
  `crates/multikbd-core/src/controller.rs:72` (`ALL: [Self; 24]`),
  `controller.rs:287` (`held: [bool; 24]`), `controller.rs:294`
  (`new()`), and `controller.rs:309` (`clear()`). The exhaustive match
  in `index()` (`controller.rs:101-128`, no wildcard arm) is a compiler
  guard for a missing variant, and the test at
  `crates/multikbd-core/tests/domain.rs:81-89` asserts exactly 24
  functions today.
- Affected: aggregate state definition; transition rows 1, 6
- Impact: none today. If a 25th Controller Function is ever added, the
  four literals must change together; `index()` would return 24 for
  the new variant, and an unsynchronised `held` array would panic on
  first press instead of failing to compile at the literal sites.
- Recommendation: defer. No current defect. When the function count
  next changes, derive the array lengths from one constant (for
  example `ControllerFunction::ALL.len()`) at the same time.

### Semantic / safety findings

None. Checks evidenced for this layer: guard correctness (no guards
exist; unrestricted press/release matches the documented intent at
`controller.rs:283-284` and plan T015 at
`docs/implementation-plan.md:61`); invalid-event handling (impossible
by typing, rows 4-5 are deliberate documented no-ops, not silent
drops); side-effect integrity (no external side effects; duplicate
events are idempotent by bool assignment); atomicity/concurrency
(`&mut self` exclusivity on every writer, `controller.rs:298-310`;
`report()` takes `&self` and returns a `Copy` snapshot, so no torn
state is producible by safe callers); invariant preservation (the
`index()` match at `controller.rs:101-128` keeps every index in
`0..24` by construction; `held_count()`/`held_functions()` recompute
from the flags at `controller.rs:320-329`, so no counter can drift);
persistence/rehydration, timers/zombies, and partial failure are N/A
with evidence: no fallible operation, timer, callback, or persistence
exists in the machine (`controller.rs:285-404` in full).

### Verification findings

#### SM-002: Material report-projection rows have no direct test

- Severity: medium
- Confidence: confirmed
- Evidence: the held→bit mapping loop at
  `crates/multikbd-core/src/controller.rs:337-352` (row P1) is directly
  tested only for A and Y (`tests/domain.rs:104-109`); B held, X,
  LeftBumper, RightBumper, Back, Start, LeftStickPress, and
  RightStickPress held are never asserted through `report()`. Right
  trigger held → 255 (row P4) is never asserted
  (`tests/domain.rs:146-156` covers left trigger only). Single-held
  directions LeftStickRight, LeftStickLeft, RightStickRight,
  RightStickUp, RightStickDown (row P3), DPadDown, DPadLeft,
  DPadUp alone, and the DPadLeft+DPadRight cancellation (row P2) are
  never asserted (`tests/domain.rs:111-169` covers the remaining
  directions). Some existing assertions are vacuous for the missing
  rows: the cancellation tests pass even if a bit/axis is never set.
  Exact evidence commands: `cargo test -p multikbd-core` → 42 passed
  (baseline, before any fix).
- Affected: projection rows P1 (six of ten button mappings), P2
  (three of four single directions, horizontal cancellation), P3
  (five of eight single directions, right-stick cancellation), P4
  (right trigger)
- Impact: a swapped or dropped bit/axis wiring (for example Back ↔
  Start, or right-stick Y wired to the X axis) would ship undetected
  and produce wrong game input for the affected function.
- Recommendation: add direct single-function report tests for every
  untested mapping above, asserting exact bit/axis/trigger values.
  This is a tests-only fix with a safe minimal shape (Mode C cycle 1).

#### SM-003: Sequence and idempotence edges of the transition table are untested

- Severity: low
- Confidence: confirmed
- Evidence: the documented harmless-duplicate behaviour
  (`controller.rs:283-284`) is tested only for release-of-unheld
  (`tests/domain.rs:172-177`). Untested: press-of-held then single
  release (rows 2→4→3); both-opposing-held then releasing one
  direction restoring the other (rows 2,2,3 evaluated through P2/P3 —
  the flag-retention behaviour that makes cancellation reversible);
  `clear()` on an empty state and press-after-clear (rows 6-7);
  `ControllerState::default()` equals `new()` (row 1);
  `held_count()` and `held_functions()` ordering with several
  functions held (`controller.rs:320-329`; only the empty and
  single-Start cases are asserted).
- Affected: transition rows 1, 4, 6, 7 sequences; readers
  `held_count()`/`held_functions()`
- Impact: low. The logic is single bool assignments readable at
  `controller.rs:298-310`, so inspection proves current behaviour; a
  future refactor (for example to refcounts) could silently change
  duplicate-press semantics without any test failing.
- Recommendation: add sequence tests for the edges above. Tests-only,
  same fix cycle as SM-002.

#### SM-004: Transitions are silent — no observability record exists

- Severity: low
- Confidence: inferred — basis: catalogue observability check plus the
  plan's stuck-input risk (`docs/implementation-plan.md:137`,
  `docs/implementation-plan.md:168`); no project rung requires logging
  inside the pure domain core.
- Evidence: `press`/`release`/`clear` at
  `controller.rs:298-310` record nothing; the core crate has no
  logging facility or dependency (`crates/multikbd-core/Cargo.toml`
  declares only serde/serde_json).
- Affected: transition rows 2-8 (all accepted events)
- Impact: low today (the machine is a pure value type); if a future
  caller mishandles the event stream, the core offers no trace to
  reconstruct it. Incident reconstruction would depend entirely on
  caller-side logging that does not exist yet.
- Recommendation: defer. Do not add logging to the pure core. Revisit
  when the Phase 4 engine (plan T024) becomes the caller and owns
  observability; adding a dependency there needs the approval
  `AGENTS.md` requires for new dependencies. Inferred findings are
  never fixed on a guess in Mode C, so this is deferred, not looped on.

## Cross-machine interactions

- No production writer exists yet. Grep evidence: `ControllerState`
  is used only by `from_held_functions` (`controller.rs:259-265`),
  the public re-export (`crates/multikbd-core/src/lib.rs:20`), and
  tests. The Phase 4 engine (plan T024-T027) will become the writer;
  two interactions are recorded now as _inferred_ (future design, no
  code evidence):
  - `clear()` is all-or-nothing (row 6), while plan T025 needs
    per-device clearing on keyboard removal. The future engine must
    either release the removed keyboard's functions individually or
    hold per-device states and aggregate — using `clear()` for one
    device while another shares the state would wrongly neutralise
    the other device.
  - Flags are booleans, not refcounts (rows 4-5). If two sources ever
    press the same function into one `ControllerState`, a single
    release clears it even while the other source still holds. The
    engine must keep one writer per function per state, or count
    presses upstream.
- `ControllerFunction` derives `Serialize`/`Deserialize`
  (`controller.rs:18`), making it the persistence machine's event
  alphabet for stored Presets. Renaming a variant would break stored
  configurations; that machine is outside this audit unit.

## Fix loop and re-audit (Mode C only)

### Cycle log

| Cycle | Findings addressed | Files changed | Verification (exact command → result) | Delta re-audit result | Commit |
| ----- | ------------------ | ------------- | ------------------------------------- | --------------------- | ------ |
| 1     | SM-002, SM-003 attempted and fixed (tests only). SM-001 (info) and SM-004 (low, inferred) deferred with reasons below; neither was fixed on a guess. | `crates/multikbd-core/tests/domain.rs` (+145 lines, 10 new tests); this document | `cargo fmt --all --check` → exit 0; `cargo clippy --all-targets --all-features -- -D warnings` → exit 0; `cargo test -p multikbd-core` → 52 passed (pre-fix baseline: 42 passed; no regression) | SM-002 resolved (every P1-P4 mapping now has a direct held-function assertion); SM-003 resolved (duplicate-press, opposing-release-restores, clear-on-empty/press-after-clear, Default/new, multi-held count+order all tested); no new in-boundary findings appended | Not committed — `AGENTS.md` permits commits only on explicit instruction and none was given for cycle commits. Prescribed grouping for cycle 1: this document plus `crates/multikbd-core/tests/domain.rs`, proposed subject `fix(controller-state): audit fixes for SM-002, SM-003` |

### Final re-audit

- Loop exit: SOUND reached. Cycle 1 closed the only medium finding;
  the closing gate re-ran Workflows A-C in full (inventory,
  reconstruction regenerated from current code, all three catalogue
  layers) rather than resting on the delta round alone.
- Final rollup: **SOUND within audited scope and evidence**.
  Structural PASS (SM-001 info only), Semantic / safety PASS (no
  findings), Verification PASS (SM-002 and SM-003 resolved; SM-004
  low/inferred remains, which does not block the rollup). This is a
  bounded claim over the stated boundary and evidence, not a claim
  that the machine is correct in all contexts.
- Resolved: SM-002 and SM-003, both in cycle 1 (tests only; no
  production code changed, so no behaviour was redesigned).
- Residual findings deferred:
  - SM-001 (info, confirmed): repeated `24` literal. Deferred
    because there is no current defect; cheapest correct moment is
    the next Controller Function count change, when lengths should be
    derived from `ControllerFunction::ALL.len()`.
  - SM-004 (low, inferred): silent transitions / no observability in
    the pure core. Deferred because intent is inferred and the fix
    belongs to the future Phase 4 engine caller; adding logging or a
    dependency to the core now would need an intent decision and the
    approval `AGENTS.md` requires for new dependencies.
- Final-state reconstruction (regenerated and labelled final; the
  as-found reconstruction above is preserved): the final machine is
  **identical** to the as-found reconstruction. Evidence:
  `git diff --stat` at loop close shows the only modified tracked
  file is `crates/multikbd-core/tests/domain.rs` (+145 lines);
  `crates/multikbd-core/src/controller.rs` is unchanged, so states,
  events, guards, and projection rows P1-P5 are exactly as
  reconstructed above. The 10 added tests (42 → 52 passing) now
  exercise every row.
- Document format check (separate from the machine verdict above):
  generated with the audit template under the
  `standardize-markdown-docs` universal rules for a research/audit
  report. Companion audit checklist run at close: checks 1
  (classification), 2 (tier), 3 (frontmatter), 4 (skeleton), 7
  (naming/links), 8 (GFM/style), 9 (lifecycle), and 10 (honesty)
  PASS; checks 5 (spec testability) and 6 (taskability) N/A — this is
  not a spec or a plan. Format result: PASS. Preservation verified by
  searching this file for every finding ID (SM-001-SM-004), the
  severity counts, the `stateDiagram-v2` diagram, and both
  reconstruction tables.

## Coverage and limitations

- Not verifiable: multi-threaded usage by a future engine caller
  (concurrency beyond `&mut` exclusivity cannot be evidenced — no
  caller exists); caller-side observability (no caller exists yet).
  Persistence/rehydration, timer, and partial-failure checks are N/A
  with the evidence stated in the Semantic layer section.
- Inferred intent: SM-004's observability expectation (catalogue +
  plan risk table, rung 2/2-label only); both cross-machine
  interactions (future Phase 4 design, no code). Everything else in
  the reconstruction and in SM-001-SM-003 is confirmed from code,
  tests, or plan text.
- Commands not run: `cargo test` (workspace), `cargo build --release`,
  and `cog check` were not run as audit evidence in this run; the
  audit baseline is the three commands listed in Audit scope and
  method. No command was claimed beyond what was executed.
- Audit date: 2026-12-25
