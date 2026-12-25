---

status: completed
date: 2026-12-25
---

# Platform seam state machine audit

> **Overall result: CONDITIONAL**
> Findings: 0 critical · 0 high · 1 medium · 4 low · 1 info

## Audit scope and method

- Machine(s) audited: the two implicit, spec-only lifecycle contracts
  introduced by T020 on branch `feat/platform-traits` in
  `crates/multikbd-core/src/platform.rs` — (1) Physical Keyboard
  presence per `PhysicalKeyboardId` behind `KeyboardEventSource`, and
  (2) per-Slot Virtual Controller plug lifecycle behind
  `VirtualControllerSink`. Both are contract-level machines: no state
  enum exists in code; states are implicit in the trait docs and in
  `PlatformError` variants, and the only implementations are the test
  fakes in `crates/multikbd-core/tests/platform.rs`.
- Audit unit: the branch's changes as named by the user ("the changes
  made on this branch", `git diff main...HEAD` at `c8e000f`:
  `platform.rs`, `lib.rs` re-exports, `tests/platform.rs`, plan T020
  rows). The two machines are coupled only through the future Phase 4
  engine (T024–T026); `lib.rs` carries no machine.
- Boundary — included: `crates/multikbd-core/src/platform.rs` whole
  file; `crates/multikbd-core/tests/platform.rs` whole file;
  `docs/implementation-plan.md` T020–T023/T026 rows (lines 72–75, 84)
  and the T020 Progress entry (line 184) as spec evidence.
- Boundary — excluded: `ControllerState`
  (`crates/multikbd-core/src/controller.rs`, audited separately in
  `controller-state-state-machine-audit-2026-12-25.md`, unchanged on
  this branch); `model.rs` / `validation.rs` / `persistence.rs`
  (neighbouring machines, not read except `SlotId::index` at
  `model.rs:259` for the test fake); `crates/multikbd-windows/` and
  `crates/multikbd-app/` (no trait implementation exists there yet —
  grep for `impl VirtualControllerSink|KeyboardEventSource` finds only
  the two test fakes).
- External dependencies: none inside the boundary. No timers, queues,
  callbacks, persistence, or logging exist in the audited code; the
  future writers are the T021 ViGEmBus adapter and the T022/T023 Raw
  Input + identity mapping (`platform.rs:5-10`).
- Source-of-truth hierarchy used: project docs
  (`docs/implementation-plan.md` T020 at line 72 and Progress at line
  184; ADR-0002/ADR-0003 as cited in `platform.rs`; `GLOSSARY.md`
  terms) > tests (`crates/multikbd-core/tests/platform.rs`) > code
  patterns (anything resting only on these is labelled _inferred_).
  No rung-1 spec was supplied beyond the plan.
- Mode: C — Audit + Document + Fix (selected by the user in the
  mandatory start prompt; target named by the user as this branch's
  changes). This document was created before any fix; as-found
  sections below are preserved verbatim through the loop.
- Evidence commands run: `cargo fmt --all --check` → exit 0;
  `cargo clippy --all-targets --all-features -- -D warnings` → exit 0;
  `cargo build --release` → exit 0 (all three run on this HEAD tree
  during T020, same session); `cargo test -p multikbd-core` → 52
  passed + 7 passed, exit 0 (re-run at audit entry).
- Verification baseline (Mode C): `cargo test -p multikbd-core` →
  exit 0 (52 domain + 7 platform tests passed) at `c8e000f`, clean
  tree (`git status --porcelain` empty), before the first fix.
  fmt/clippy/build results above are from the identical tree earlier
  in this session.
- Commit authorization (Mode C): not authorized. `AGENTS.md` permits
  commits only on explicit instruction in the conversation, and none
  was given for cycle commits. The cycle log therefore records
  prescribed file groupings and proposed subjects instead of executed
  commits.
- Searched: `platform.rs` and `tests/platform.rs` in full; plan rows
  T020–T033 for cross-references; repo-wide grep for trait
  implementations (only the two fakes); grep for the Glossary term
  "pad" in `platform.rs` (no matches).
- Not searched: Windows adapter/spike code under
  `crates/multikbd-windows/examples/` (superseded spike artefacts, not
  writers of these contracts); GPUI app crate (no implementation).

## Reconstructed state machine

State names below are the auditor's labels for states the contract
describes only in prose; every transition row cites its evidence.

### Physical Keyboard presence (per `PhysicalKeyboardId`)

```mermaid
stateDiagram-v2
    [*] --> Absent
    Absent --> Present: KeyboardAdded / emit presence event
    Present --> Absent: KeyboardRemoved / emit presence event
    Present --> Present: KeyDown / emit key event
    Present --> Present: KeyUp / emit key event
```

Labels are inferred state names; the transitions themselves are
confirmed by the cited contract prose.

| # | State | Event | Guard | Action / side effects | Next state (or rejection) | Evidence | Certainty |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Absent | arrival, incl. present at source creation (synthesized `KeyboardAdded`) | identity enters the present set | emit `KeyboardAdded` | Present | `platform.rs:94-110` | confirmed (initial Absent inferred from `:94-96`) |
| 2 | Present | removal | identity leaves the present set | emit `KeyboardRemoved`; consumers forget held keys | Absent | `platform.rs:36-44`, `:111-113` | confirmed |
| 3 | Present | `KeyDown` | keyboard present when key moved | emit `KeyDown` | Present | `platform.rs:45-51`, `:111-113` | confirmed |
| 4 | Present | `KeyUp` | keyboard present when key moved | emit `KeyUp` | Present | `platform.rs:52-58`, `:111-113` | confirmed |
| 5 | Present | `KeyboardAdded` re-applied (synthesized initial event for a snapshot-seeded identity) | caller seeded from snapshot | consumer no-op (idempotent) | Present | `platform.rs:104-110` | confirmed |
| 6 | Absent | `KeyDown`/`KeyUp` | — | never emitted by adapter; consumer handling undefined (SM-003) | impossible-by-invariant (adapter side) | `platform.rs:111-113` | uncertain (consumer side) |
| 7 | Absent | duplicate `KeyboardRemoved` | — | never emitted (exactly at set change); consumer re-application unstated (SM-003) | impossible-by-invariant (adapter side) | `platform.rs:102-103` | uncertain (consumer side) |

### Virtual Controller plug lifecycle (per `Slot`)

```mermaid
stateDiagram-v2
    [*] --> Unplugged
    Unplugged --> Plugged: plug / present Virtual Controller
    Unplugged --> Unplugged: plug [failure] / rollback (rejected)
    Plugged --> Plugged: plug (rejected AlreadyPlugged)
    Plugged --> Plugged: update / forward report
    Plugged --> Plugged: update [permanent failure] / caller stops reporting (rejected)
    Plugged --> Unplugged: unplug / remove Virtual Controller
    Plugged --> Plugged: unplug [failure] / retryable (rejected)
    Unplugged --> Unplugged: update or unplug (rejected NotPlugged)
```

Initial `Unplugged` is inferred (unstated — SM-001); all transitions
confirmed by the cited contract prose.

| # | State | Event | Guard | Action / side effects | Next state (or rejection) | Evidence | Certainty |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Unplugged | `plug` success | not plugged | present the Virtual Controller | Plugged | `platform.rs:138-144`, `:166-167` | confirmed |
| 2 | Unplugged | `plug` failure (`PlugFailed` / driver variants) | not plugged | adapter rolls back partial presentation | Unplugged (rejected, state unchanged) | `platform.rs:140-144`, `:212-219` | confirmed |
| 3 | Plugged | `plug` | plugged | none | Plugged (rejected: `AlreadyPlugged`) | `platform.rs:138-140`, `:202-206` | confirmed |
| 4 | Plugged | `update` success | plugged | forward one report | Plugged | `platform.rs:145-147` | confirmed |
| 5 | Plugged | `update` failure, `transient: true` | plugged | report dropped; next update supersedes | Plugged (rejected, transient) | `platform.rs:147-155`, `:220-231` | confirmed |
| 6 | Plugged | `update` failure, `transient: false` | plugged | caller stops reporting to the Slot | Plugged (rejected; recovery path unstated — SM-002) | `platform.rs:147-148`, `:156-157` | confirmed (recovery inferred) |
| 7 | Plugged | `unplug` success | plugged | remove Virtual Controller (caller sent `NEUTRAL` first) | Unplugged | `platform.rs:158-164` | confirmed |
| 8 | Plugged | `unplug` failure (`UnplugFailed`) | plugged | none | Plugged (rejected, retryable) | `platform.rs:162-164`, `:232-239` | confirmed |
| 9 | Unplugged | `update` | not plugged | none | Unplugged (rejected: `NotPlugged`) | `platform.rs:146-147`, `:207-211` | confirmed |
| 10 | Unplugged | `unplug` | not plugged | none | Unplugged (rejected: `NotPlugged`) | `platform.rs:159-160` | confirmed |

Writer reconciliation: the only writers in the repo are the two test
fakes (`tests/platform.rs:53`, `:156`); the production writers
(T021/T023) do not exist yet, so every rejection/failure row above is
a contract obligation on future code, not observed behaviour.

## Layer verdicts

| Layer | Verdict | Basis |
| --- | --- | --- |
| Structural | PASS | SM-001 low only; all states reachable, M2 state×event complete, guards disjoint |
| Semantic / safety | PASS | SM-002, SM-003 low only; rejection and partial-failure semantics are explicit in prose (`platform.rs:138-164`) |
| Verification | FAIL | SM-004 medium (untested rejection transitions) |

## Findings

### Structural findings

#### SM-001: Sink initial state (every Slot Unplugged in a new sink) is unstated

- Severity: low
- Confidence: confirmed
- Evidence: `platform.rs:132-164` defines plug/update/unplug
  behaviour per current state but never states the state a Slot is
  in when a sink is created; contrast the source contract, which
  pins its initial behaviour explicitly (`platform.rs:104-106`,
  synthesized `KeyboardAdded` for keyboards present at creation).
- Affected: plug lifecycle, initial state; table row 1 entry.
- Impact: T021/T026 implementers must guess the entry state; the
  natural reading (all Unplugged) is almost certainly intended, but
  the contract the engine will rely on does not say it.
- Recommendation: one sentence in the `VirtualControllerSink` docs:
  a new sink starts with every Slot unplugged.

### Semantic / safety findings

#### SM-002: Permanent `UpdateFailed` recovery path is undocumented

- Severity: low
- Confidence: confirmed
- Evidence: `platform.rs:147-148` ("any failure leaves the plugged
  state unchanged") vs `platform.rs:156-157` (`transient: false` =
  "the Virtual Controller is gone or unusable and the caller should
  stop reporting to that Slot"). The Slot therefore remains Plugged
  (and a re-`plug` would return `AlreadyPlugged`, rows 3/6), with
  `unplug` as the only exit — but the contract never says recovery
  is unplug-then-replug.
- Affected: Plugged + `update` (permanent failure), row 6.
- Impact: T021/T026 implementers (and T033's error surfacing) can
  diverge: one adapter may treat permanent failure as an implicit
  unplug, another keeps the Slot plugged; the caller cannot tell
  which from the contract.
- Recommendation: state that the Slot remains plugged until
  unplugged and that recovery is unplug (retryable) then plug.

#### SM-003: Consumer behaviour for key events of an absent identity is undefined

- Severity: low
- Confidence: inferred — basis: none; the adapter-side invariant
  (`platform.rs:111-113`, no key events while absent) is confirmed,
  but no consumer exists in the core yet, so rejection/ignore
  behaviour at the consumer seam has no evidence either way.
- Evidence: `platform.rs:111-113` (invariant); absence of any
  consumer code (`crates/multikbd-core/src/` has no engine —
  T024/T025 are future work, `implementation-plan.md:82-83`).
- Affected: presence rows 6–7 (`KeyDown`/`KeyUp` or duplicate
  `KeyboardRemoved` reaching a caller for an absent identity).
- Impact: if a future adapter ever violates the invariant, an
  engine that applies a stray `KeyDown` would resurrect held keys
  after T025's removal clearing; today this is untestable and
  undecidable.
- Recommendation: define at T024 (deferred in this audit — fixing
  it here would invent lifecycle semantics without intent
  evidence); cheapest form is "consumers ignore key events for
  absent identities".

### Verification findings

#### SM-004: Sink rejection and failure-state transitions have no test coverage

- Severity: medium
- Confidence: confirmed
- Evidence: `RecordingSink` (`tests/platform.rs:133-181`) records
  calls and returns injected errors, but tracks no plugged state:
  `plug`/`update` return `Ok` on any Slot (`:157-173`) and `unplug`
  unconditionally returns `Ok` (`:175-180`). No test drives a second
  `plug` (`AlreadyPlugged`, row 3), `update`/`unplug` while
  unplugged (`NotPlugged`, rows 9–10), a failed plug leaving the
  Slot unplugged (row 2 — the rollback semantics T026/T033 rely
  on, `platform.rs:140-144`), or a failed unplug leaving the Slot
  plugged (row 8).
- Affected: plug lifecycle rows 2, 3, 6, 8, 9, 10 (all rejection
  rows); the load-bearing row-2/row-8 state-retention semantics.
- Impact: the contract's most safety-relevant sentences (failed
  plug = clean Slot, failed unplug = still plugged) are currently
  prose only; a future fake or adapter drift would not be caught,
  and T027's engine tests will inherit the blind spot if the fake
  stays stateless.
- Recommendation: give `RecordingSink` a plugged-Slot set modelled
  on the contract (injected errors take precedence, matching the
  existing classification test at `tests/platform.rs:211-235`) and
  add tests asserting the rejection rows and state retention.

#### SM-005: Plan rows for the sink/lifecycle still say "pad" against the Glossary term

- Severity: low
- Confidence: confirmed
- Evidence: `GLOSSARY.md` ("Virtual Controller", avoid "virtual
  pad") and AGENTS.md ("use them exactly") vs
  `docs/implementation-plan.md:73` ("ViGEmBus pad sink"), `:84`
  ("unassigned gets no pad"), `:96` ("engine and pads"). The T020
  row itself was corrected during review (`:72`); these rows were
  not.
- Affected: artefact drift over plug-lifecycle rows 1–10 naming.
- Impact: documentation-only; the T020 review already treated this
  class as worth fixing, and T021/T026 implementers read these rows.
- Recommendation: replace "pad(s)" with "Virtual Controller(s)" in
  the T021, T026 and T032 rows.

#### SM-006: No transition observability mechanism exists at the seam

- Severity: info
- Confidence: inferred — basis: returned events/errors are the
  observable surface; logging belongs to app wiring
  (T032/T033, `implementation-plan.md:96-97`).
- Evidence: `platform.rs:120-174` — transitions are observable only
  as returned `KeyboardEvent`s/`PlatformError`s; the pure core has
  no logging dependency and should not gain one for this.
- Affected: both machines (all rows).
- Impact: none within the boundary; noted so T032/T033 explicitly
  own logging of acceptance/rejection when they land.
- Recommendation: none in the core; deferred to T032/T033.

## Cross-machine interactions

- Presence → plug: `KeyboardRemoved` ordering
  (`platform.rs:36-40`: forget held keys, no further key events
  until re-added) is the precondition for T025's stuck-input
  safety, which clears held keys and sends `NEUTRAL` before
  `unplug` (`platform.rs:160-164`). No code implements this yet;
  the contract states both halves.
- Plug → presence: a permanently failed Virtual Controller
  (row 6) does not affect presence events; the engine keeps
  receiving key events and must simply stop reporting to that Slot.
- Snapshot/stream coherence (`platform.rs:107-110`: seed from
  snapshot, then apply stream; never diff) is the only defined
  reconciliation between `present_keyboards()` and the polled
  stream; row 5 makes the resulting duplicate `KeyboardAdded`
  application idempotent.
- Identical-model twins sharing one identity
  (`platform.rs:96-99`, T013 finding) collapse two physical
  keyboards into one presence instance: events from either twin
  arrive under the shared identity. Documented accepted ambiguity
  with manual reassignment as remedy — recorded here as a known
  cross-machine limitation, not a finding.

## Fix loop and re-audit (Mode C only)

Document created before any fix, per Workflow F. Cycle entries are
appended below as labelled loop material; the as-found sections
above are preserved verbatim.

### Cycle log

| Cycle | Findings addressed | Files changed | Verification (exact command → result) | Delta re-audit result | Commit |
| --- | --- | --- | --- | --- | --- |
| 1 | SM-001, SM-002, SM-004, SM-005 | `crates/multikbd-core/src/platform.rs` (initial-state sentence `:136`, permanent-failure recovery `:159-161`); `crates/multikbd-core/tests/platform.rs` (`RecordingSink` plugged-state model + `controller_sink_rejects_lifecycle_violations`, `failed_sink_operations_leave_plug_state_unchanged`); `docs/implementation-plan.md` (T021/T026/T032 wording); this document | `cargo fmt --all` → exit 0; `cargo fmt --all --check` → exit 0; `cargo clippy --all-targets --all-features -- -D warnings` → exit 0; `cargo test -p multikbd-core` → 52 + 9 passed, exit 0 (baseline 52 + 7; +2 new tests, no regression) | Delta re-audit: SM-001/SM-002 evidence re-checked at `platform.rs:136`, `:159-161`; SM-004 rows 2, 3, 5, 8, 9, 10 now exercised (row 6 shares the proven state-retention mechanism); SM-005 re-checked at plan lines 73, 84, 96. No new findings. | not committed — commits not authorized (see scope). Prescribed grouping: one commit containing this document state plus the fixes above — `fix(core): audit fixes for SM-001, SM-002, SM-004, SM-005 (platform seam)` |

### Final re-audit

- Loop exit: SOUND reached after the full re-audit gate (Workflows A–C
  re-run over a regenerated reconstruction; not a delta-only claim).
- Final rollup: **SOUND within audited scope and evidence** —
  Structural PASS, Semantic/safety PASS, Verification PASS. The
  as-found CONDITIONAL above is preserved verbatim; this section is
  the loop's final state.
- Resolved: SM-001, SM-002, SM-004, SM-005 (all cycle 1).
- Residual findings deferred: SM-003 (low, inferred — consumer-side
  absent-identity handling needs a T024 intent decision; fixing it
  here would invent lifecycle semantics) and SM-006 (info — no
  observability mechanism in the pure core by design; T032/T033 own
  logging). Neither blocks SOUND per the rollup rules (low/info
  only, no critical/high/medium confirmed findings remain).
- Final-state reconstruction: identical to the as-found
  reconstruction above. Evidence: `git diff --stat` for cycle 1
  touches only doc comments in `platform.rs` (no signature, variant,
  or state change), the test fake and two tests, and plan wording;
  the regenerated diagrams/tables therefore match rows 1–7 and
  1–10 as-found, with SM-001's initial state now confirmed at
  `platform.rs:136` and row 6's recovery now stated at
  `platform.rs:159-161`.
- Verification at close: `cargo fmt --all --check` → exit 0;
  `cargo clippy --all-targets --all-features -- -D warnings` →
  exit 0; `cargo test -p multikbd-core` → 52 + 9 passed, exit 0.
  Preservation check: all finding IDs SM-001…SM-006, both Mermaid
  diagrams, and both transition tables present in this document
  (verified by search at creation and again at close).

## Coverage and limitations

- Not verifiable: production behaviour of every row — no adapter or
  engine implementation exists yet (grep evidence above); Layer 2
  implementation-half checks (guard placement, rollback atomicity,
  side-effect ordering inside adapters) are contract-only.
  Persistence/rehydration and concurrency checks are N/A with
  evidence: nothing is persisted across runs by these machines
  (identities live in `Configuration`; handles are never persisted,
  `model.rs` PhysicalKeyboardId docs) and the `&mut self` trait
  signatures (`platform.rs:124-129`, `:165-173`) make each instance
  single-writer at its seam.
- Inferred intent: sink initial state (SM-001 basis: prose
  symmetry with the source contract); consumer rejection behaviour
  (SM-003 — no basis, deferred); observability ownership (SM-006 —
  basis: plan T032/T033).
- Commands not run: full workspace `cargo test` (only
  `-p multikbd-core` bears on this boundary; the windows/app crates
  contain no implementation of these traits); `cog check`
  (unrelated to machine behaviour; known pre-existing inherited
  failure on `2f35c76`, recorded in the plan at Phase 2).
- Audit date: 2026-12-25
