---

status: completed
date: 2026-12-26
---

# Emulation engine state machine audit

> **Overall result (as-found): CONDITIONAL**
> Findings: 0 critical · 0 high · 2 medium · 2 low · 2 info

## Audit scope and method

- Machine(s) audited: the implicit flag-cluster machine introduced by
  Phase 4 (T024–T027) on branch `feat/engine-routing` at commit
  `09343c6` — the `EmulationEngine<S>` lifecycle and routing machine in
  `crates/multikbd-core/src/engine.rs`: engine-level `running` crossed
  with per-Slot `plugged[4]` / `failed[4]` / `last_sent[4]` and per-Slot
  held-input `ControllerState[4]`.
- Audit unit: the branch's changes as named by the user ("the changes
  made on this branch", `feat/engine-routing` vs `main`):
  `crates/multikbd-core/src/engine.rs`,
  `crates/multikbd-core/tests/engine.rs`,
  `crates/multikbd-core/src/lib.rs` (engine export), and the
  `docs/implementation-plan.md` Phase 4 progress entry. The engine and
  its per-Slot report state are tightly coupled around one aggregate
  lifecycle (start/stop/event routing), so they form one audit unit.
- Boundary — included: `engine.rs` whole file;
  `crates/multikbd-core/src/platform.rs` lines 132–178 (the
  `VirtualControllerSink` contract the machine drives) and lines 29–59
  (the `KeyboardEvent` ordering guarantee it relies on);
  `crates/multikbd-core/tests/engine.rs` whole file.
- Boundary — excluded: `vigem.rs` (T021 sink internals, audited under
  the platform-seam audit; treated here as a dependency surface);
  `controller.rs` (`ControllerState`, audited 2026-12-25 — an input,
  not re-audited); `model.rs` / `validation.rs` beyond the contracts
  the engine consumes (T017); the GPUI app crate (Phase 5, does not
  exist yet).
- External dependencies: any `VirtualControllerSink` implementation
  (production: `VigemSink`) and the `KeyboardEvent` stream produced by
  a `KeyboardEventSource` (T023). No persistence, timers, threads, or
  logging exist in the audited code.
- Source-of-truth hierarchy used: project docs
  (`docs/implementation-plan.md` Phase 4 rows T024–T027 and progress
  entry; `GLOSSARY.md` terms; ADR-0002/ADR-0003) > seam contracts
  (`platform.rs` sink/event docs) > tests > code patterns (anything
  resting only on these is labelled _inferred_).
- Mode: C — Audit + Document + Fix (selected by the user in the
  mandatory start prompt; target named by the user as this branch's
  changes). This document was created before any fix; as-found
  sections below are preserved verbatim through the loop.
- Evidence commands run (Mode C baseline, clean tree at `09343c6`,
  2026-12-26): `cargo fmt --all --check` → PASS (exit 0);
  `cargo clippy --all-targets --all-features -- -D warnings` → PASS
  (exit 0); `cargo test` → PASS (110 tests: 52 domain + 19 engine +
  9 platform + 30 windows-lib); `cargo build --release` → PASS
  (exit 0); `cog check` → FAIL (exit 1) on the 4 inherited GitHub
  merge commits only (PRs #1–#4 lack the Conventional Commits
  separator) — pre-existing, unrelated to this branch, recorded as a
  baseline fact and not a machine finding.
- Verification baseline (Mode C): the gate results above at the
  as-found tree. The working tree was clean at `09343c6` when the
  audit started (no dirty overlap).
- Commit authorization (Mode C): not authorized. `AGENTS.md` permits
  commits only on explicit instruction in the conversation, and none
  was given for cycle commits. The cycle log therefore records the
  prescribed file grouping and proposed subject instead of executed
  commits.
- Searched: `engine.rs` and `tests/engine.rs` in full; `platform.rs`
  contract lines 29–59 and 132–292; plan Phase 4 rows and progress
  entry; writer sites for every flag (`running`, `plugged`, `failed`,
  `last_sent`, `states`) by field search.
- Not searched: `vigem.rs` internals, `controller.rs` / `model.rs` /
  `validation.rs` beyond the consumed contracts, app crate (absent).

## Reconstructed state machine

State names below are the auditor's labels for behaviour the code
expresses as a flag cluster; every transition row cites its evidence.
Engine-level states are crossed with per-Slot substates: for each
Slot, `Unplugged` (`plugged = false`), `Plugged` (`plugged = true`,
`failed = false`, `last_sent = Some(..)` — last accepted report
known), `PluggedUnconfirmed` (`plugged = true`, `failed = false`,
`last_sent = None` — a submit is outstanding), and `Failed`
(`failed = true` — non-transient update failure; reporting stopped,
unplug still owed). There are no terminal states: `StoppedClean` is
the initial/quiescent state and exits via `start`.

### Emulation engine lifecycle + per-Slot reporting (`EmulationEngine<S>`)

```mermaid
stateDiagram-v2
    [*] --> StoppedClean
    StoppedClean --> Running: start [valid configuration] / plug + neutral each assigned Slot in Slot order
    StoppedClean --> StoppedClean: start [invalid / plug or neutral fails, rollback unplug ok] / rejected, Err surfaced
    StoppedClean --> StoppedLeftover: start [rollback unplug fails] / Err(original) surfaced
    Running --> Running: start (no-op)
    Running --> Running: handle_event KeyDown/KeyUp / press-release + push if changed
    Running --> Running: handle_event KeyboardRemoved / clear fed Slots + push neutral
    Running --> Running: handle_event KeyboardAdded / no-op
    Running --> StoppedClean: stop / neutral + unplug every plugged Slot (reverse order)
    Running --> StoppedLeftover: stop [an unplug fails] / Err(first) surfaced
    StoppedClean --> StoppedClean: stop (no-op) / set_configuration (clears held state)
    StoppedLeftover --> StoppedClean: stop (retry) / start cleanup of unassigned leftover
    StoppedLeftover --> StoppedLeftover: start [cleanup unplug fails] / stop [unplug fails again]
    StoppedLeftover --> Running: start [leftover assigned] / no re-plug, reset + push neutral
```

| # | State | Event | Guard | Action / side effects | Next state (or rejection) | Evidence | Certainty |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | StoppedClean | `start` | valid config; ≥1 assigned Slot | plug + explicit neutral per assigned Slot, Slot order; `running = true` | Running | `engine.rs:207-261` | confirmed |
| 2 | StoppedClean | `start` | valid; none assigned | no sink calls; `running = true` | Running | `engine.rs:232-234,260` | confirmed |
| 3 | StoppedClean | `start` | invalid configuration | rejection: `Err(Validation)`, zero sink calls | StoppedClean | `engine.rs:211` | confirmed |
| 4 | StoppedClean | `start` | plug of Slot _k_ fails | rollback previously plugged Slots (reverse unplug, best-effort); `Err(original)` | StoppedClean (rollback unplugs ok) | `engine.rs:237-240,363-375` | confirmed |
| 5 | StoppedClean | `start` | plug fails; a rollback unplug also fails | failed Slot stays `plugged`; original error kept | StoppedLeftover | `engine.rs:369-373` | confirmed |
| 6 | StoppedClean | `start` | initial neutral submit to Slot _k_ fails non-transiently | Slot _k_ joins rollback; reverse unplug; `Err` returned | StoppedClean (unplugs ok) | `engine.rs:251-257,398-401` | confirmed |
| 7 | StoppedClean | `start` | initial neutral submit fails transiently | swallowed on proceed; `last_sent = None` (PluggedUnconfirmed) | Running | `engine.rs:248-252,395-397` | confirmed |
| 8 | Running | `start` | — | deliberate no-op, `Ok` | Running | `engine.rs:208-210` | confirmed |
| 9 | Running | `stop` | every unplug succeeds (neutral ok or transient-swallowed) | neutral then unplug, reverse Slot order; held state cleared | StoppedClean, `Ok` | `engine.rs:276-317` | confirmed |
| 10 | Running | `stop` | a non-transient neutral submit fails; its unplug succeeds | unplug proceeds; neutral error kept as `first_error` and returned (SM-004) | StoppedClean + `Err` | `engine.rs:291-309,313-316` | confirmed |
| 11 | Running | `stop` | an unplug fails | that Slot stays `plugged`; remaining Slots still attempted; `Err(first)` | StoppedLeftover | `engine.rs:298-316` | confirmed |
| 12 | StoppedClean | `stop` | nothing plugged | no-op, `Ok` | StoppedClean | `engine.rs:282-284` | confirmed |
| 13 | StoppedLeftover | `stop` | retry; unplug now succeeds | neutral (unless Failed) + unplug leftover Slots | StoppedClean, `Ok` | `engine.rs:276-317` | confirmed |
| 14 | StoppedLeftover | `start` | leftover Slot no longer assigned; cleanup unplug ok | unplug leftover first, then rows 1–7 plug loop | Running / as rows 4–7 | `engine.rs:220-228` | confirmed |
| 15 | StoppedLeftover | `start` | cleanup unplug fails | abort before plug loop; `Err(UnplugFailed)` | StoppedLeftover | `engine.rs:223` | confirmed |
| 16 | StoppedLeftover | `start` | leftover Slot still assigned | no re-plug; `last_sent = None`, `failed = false`, push neutral | Running (or rollback rows 4–6, which also unplug the leftover) | `engine.rs:236-258` | confirmed |
| 17 | Running | `set_configuration` | — | rejection: returns `false`, configuration unchanged | Running | `engine.rs:147-149` | confirmed |
| 18 | StoppedClean/Leftover | `set_configuration` | — | replace config; clear `states`/`last_sent`/`failed`; keep `plugged` flags; returns `true` | same stopped state | `engine.rs:150-155` | confirmed |
| 19 | Running | `KeyDown` | keyboard bound to Slot preset | press function; push report if changed (row 23/24 on sink error) | Running | `engine.rs:343,410-450,381-403` | confirmed |
| 20 | Running | `KeyUp` | keyboard bound | release function; push if changed | Running | `engine.rs:344,410-450` | confirmed |
| 21 | Running | `KeyDown`/`KeyUp` | key unbound, or keyboard assigned to no Slot | no targets; deliberate no-op, `Ok` | Running | `engine.rs:417-430` | confirmed |
| 22 | Running | `KeyDown`/`KeyUp` | report unchanged vs last accepted (auto-repeat, stray key-up) | dedupe: no submit | Running | `engine.rs:387-389` | confirmed |
| 23 | Running | push (rows 19/20) | sink returns transient `UpdateFailed` | swallowed as-found; `last_sent` unchanged, retry deferred to next event for that Slot (SM-003) | Running (PluggedUnconfirmed) | `engine.rs:395-397` | confirmed |
| 24 | Running | push (rows 19/20) | sink returns non-transient error | Slot marked `failed`; `Err` (first only); other target Slots still processed | Running + that Slot Failed | `engine.rs:398-401,440-449` | confirmed |
| 25 | Running (Slot Failed) | `KeyDown`/`KeyUp` | Slot failed | held state still tracked internally; no submit | Running + Failed | `engine.rs:383-385,435-439` | confirmed |
| 26 | Running | `KeyboardRemoved` | keyboard feeds Slot(s) | clear each fed Slot; push its (neutral) report | Running | `engine.rs:340-342,456-481` | confirmed |
| 27 | Running | removal push | transient drop swallowed as-found (SM-003) / non-transient → Slot Failed + `Err`, remaining Slots continue | Running (+ Failed on non-transient) | `engine.rs:395-401,471-480` | confirmed |
| 28 | Running | `KeyboardRemoved` | unknown keyboard, or nothing held | no clear effect; dedupe suppresses submit | Running | `engine.rs:462-468,387-389` | confirmed |
| 29 | Running | `KeyboardAdded` | — | deliberate no-op, `Ok` (re-added keyboard starts neutral) | Running | `engine.rs:339` | confirmed |
| 30 | StoppedClean/Leftover | any `KeyboardEvent` | not running | deliberate ignore, `Ok`, no state change | unchanged | `engine.rs:335-337` | confirmed |
| 31 | Running (Slot Failed) | `KeyboardRemoved` | keyboard feeds the failed Slot | clear internal held state; push skipped by failed guard | Running + Failed, Slot neutral internally | `engine.rs:470,383-385` | confirmed |

Writer reconciliation: every writer of the flag cluster maps to rows
above — `running` (`engine.rs:131` initial false, `:260` set true
only on full start success, `:277` cleared at stop entry); `plugged`
(`:241` plug ok, `:224` cleanup ok, `:370` rollback ok, `:300` stop
unplug ok); `failed` (`:153`, `:226`, `:244` resets, `:302`, `:372`
clears on unplug ok, `:399` set on non-transient push error);
`last_sent` (`:152`, `:225`, `:243` resets to `None`; `:287` stop
neutral ok; `:301`, `:371` clears; `:392` set on accepted push);
`states` (`:151`, `:212`, `:312` resets; `:436-438` press/release;
`:470` clear on removal). Readers: `is_running` (`:172`),
`is_plugged` (`:182`), `report` (`:189-194`), `is_assigned`
(`:352-356`), push guards (`:383`, `:387`). No writer is unmapped.
Uncertain/inferred elements: thread affinity (ownership via `&mut
self` implies single-writer, T032 wiring does not exist yet) and
process-crash fate of Virtual Controllers (dependency behaviour
outside the boundary) — see Coverage and limitations.

Test mapping (rows → covering tests in `tests/engine.rs`): rows 1–2
(`start_plugs_only_assigned_slots_...`,
`start_with_no_assigned_slots_...`), 3
(`start_rejects_invalid_configuration_...`), 4
(`start_rolls_back_plugged_slots_...`), 8 (`second_start_is_a_noop`),
9/12/29/30-KeyDown (partially) (`stop_sends_neutral_...`), 17–18
(`configuration_is_frozen_...`), 19–22 (`two_keyboards_...`,
`one_keyboard_split_...`, `unbound_unassigned_and_repeated_...`), 23
(`transient_update_failure_...`, key path only), 24–25
(`non_transient_update_failure_...`), 26/28/29
(`unplug_mid_press_...`, `removal_with_nothing_held_...`,
`assigned_but_absent_keyboard_...`), 14
(`start_unplugs_a_leftover_...`), 21 + source seam
(`events_pumped_from_a_fake_source_...`). Rows without a direct test:
5, 6, 7, 10, 13, 15, 16, 27-transient, 30-Removed, 31 — see SM-005.

## Layer verdicts

| Layer | Verdict | Basis |
| --- | --- | --- |
| Structural | PASS | Every state reachable; state×event complete with deliberate no-ops evidenced; deterministic guards/orderings; no dead end (Failed exits via stop/start). Info findings SM-001/SM-002 only. |
| Semantic / safety | FAIL | SM-003 (medium): transient-dropped reports rely on a future event that may never arrive for that Slot — provably absent on the removal path. SM-004 low. |
| Verification | FAIL | SM-005 (medium): material transitions (start neutral-failure rollback, failed-stop recovery paths) have no tests. SM-006 low. |

Catalogue account: Layer 1 — inventory/initial/reachability/
completeness/determinism/dead-ends/traps all PASS on the evidence
above; self-transition side effects are deduped (`last_sent`,
`engine.rs:387-389`) except the documented always-neutral stop submit
(rows 9–13, deliberate T025 behaviour with test evidence). Layer 2 —
guard correctness (validation before any plug `:211`; frozen-config
guard `:147`; running guard `:335`), idempotency (dedupe + complete-
state reports), atomicity (`&mut self` single-writer by ownership),
invariant preservation (`last_sent` written only on accepted submits
`:392` and stop-neutral ok `:287`), partial-failure continuation
(rows 4, 11, 24, 27) all PASS except SM-003/SM-004; persistence N/A
(in-memory only, no rehydration path by design); timers/zombies N/A
(none in engine; sink pacing is `VigemSink` territory). Layer 3 —
negative tests present for invalid config / frozen config / failed
start (no crash-only assertions); evidence commands in scope above;
observability SM-006; artefact drift none found (plan T024–T027 rows
and Phase 4 progress entry match the reconstructed machine; glossary
terms used as defined).

## Findings

### Structural findings

#### SM-001: Flag cluster admits an unreachable, benign combination (`plugged = false` ∧ `failed = true`)

- Severity: info
- Confidence: confirmed
- Evidence: fields at `engine.rs:103-119`; `failed` is set only inside
  `push_report` after the `plugged` guard (`engine.rs:383,399`), and
  every successful unplug path clears it (`engine.rs:226,302,372`);
  no path reaches `plugged = false ∧ failed = true`. `last_sent` is
  likewise retained (stale) while a Slot is `Failed`
  (`engine.rs:398-401`).
- Affected: per-Slot substates; rows 24–25, 31.
- Impact: none evidenced today — all readers guard on `plugged`
  first (`engine.rs:282,383`) and `start` resets `failed`/`last_sent`
  before pushing (`engine.rs:243-244`), so the unreachable
  combination is inert. Recorded because the implicit encoding makes
  the invariant reviewer-load-bearing.
- Recommendation: none required. If the machine grows (Phase 5/6
  recovery states), consider an explicit per-Slot enum; not a minimal
  fix and not attempted in this loop.

#### SM-002: No reconciliation if the sink's plug state diverges from the engine's `plugged` flags

- Severity: info
- Confidence: inferred — reachability requires the sink to violate
  its contract (`platform.rs:139-168`) or `sink_mut()` misuse; no
  in-boundary path diverges (every `plugged` write follows a sink
  Ok, per Writer reconciliation above)
- Evidence: engine trusts its own flags at `engine.rs:236-242`
  (plug skipped when flagged plugged), `:282` (stop iterates flagged
  Slots only), `:383` (push guard); `PlatformError::AlreadyPlugged` /
  `NotPlugged` from a diverged sink would fail `start` and strand the
  diverged Slot (flag false, never unplugged by `stop`); `sink_mut`
  is public at `engine.rs:163-167`.
- Affected: rows 1, 4, 9–16.
- Impact: a contract-violating sink (or direct sink manipulation
  between runs) can wedge a Slot permanently short of process exit.
  The production `VigemSink` was audited under the platform-seam
  audit and is not evidenced to diverge.
- Recommendation: defer. If T032 wiring ever manipulates the sink
  directly, adopt-on-`AlreadyPlugged` or a documented trust boundary
  needs an intent decision; do not guess it here.

### Semantic / safety findings

#### SM-003: Transient-dropped report has no guaranteed retry — on the removal path the retry trigger provably never comes

- Severity: medium
- Confidence: confirmed
- Evidence: `push_report` swallows transient failures leaving
  `last_sent` unchanged "so the next push retries"
  (`engine.rs:107-110,395-397`); but retries only happen when a later
  event targets that Slot (`route_key` `:433-445`, removal
  `:471-475`). After `KeyboardRemoved`, the platform contract
  guarantees no further key events for that keyboard until re-added
  (`platform.rs:36-40,111-113`), and `KeyboardAdded` is a no-op in
  the engine (`engine.rs:339`) — so a transient drop of the
  removal-neutral submit leaves the Virtual Controller displaying
  the last accepted (held) report indefinitely, silently, until the
  user stops Emulation or presses a key on the re-added keyboard.
  The same unguaranteed-retry shape exists on the key-release path
  (row 23) when the user touches nothing further. This is the exact
  stuck-input hazard T025 exists to prevent (`engine.rs:19-26`;
  plan T025). `VigemSink` pacing makes a transient drop rare, not
  impossible (one-shot transient is modelled in the fake sink,
  `tests/engine.rs:162-169`).
- Affected: row 23 (key paths), row 27 (removal path — the provable
  case); PluggedUnconfirmed substate.
- Impact: a Virtual Controller can remain stuck showing held
  buttons/stick direction after its keyboard is unplugged mid-press,
  with no error surfaced — recovery requires an unrelated `stop`.
- Recommendation (scoped for Mode C): retry transient failures a
  bounded number of times inside `push_report` (complete-state
  reports make re-submit idempotent; the sink contract expressly
  leaves the response to the caller, `platform.rs:150-156`); on the
  removal path, if the bounded retries are exhausted, mark the Slot
  failed and surface the error so the caller can stop (unplug
  removes the stuck controller) — detectable and recoverable
  instead of silent. Key paths keep swallow-and-carry-over after
  bounded retries (next event / stop still pending), preserving
  existing call-site semantics.

#### SM-004: `stop` surfaces a non-transient neutral-submit error even when the following unplug succeeds and teardown ends clean

- Severity: low
- Confidence: inferred — basis: `stop` docs call neutral
  "best-effort before the unplug" (`engine.rs:264-275`) and justify
  swallowing transient errors because "the unplug that follows
  removes the Virtual Controller outright"; the same rationale
  arguably covers any neutral failure once unplug succeeds, but no
  rung-1/2 text settles it
- Evidence: `engine.rs:285-317` — neutral errors (non-transient) are
  recorded in `first_error` and returned even when the subsequent
  `unplug` succeeds and clears the Slot (`:298-303`); retrying
  `stop` is then a clean no-op.
- Affected: row 10.
- Impact: a spurious error from an otherwise successful stop (the
  app may present a failure for a clean teardown); machine state
  itself ends correct in `StoppedClean`.
- Recommendation: decide intent (surface-always vs surface-only-
  when-unplug-also-fails) in the plan/app layer. Deferred in this
  loop: fixing it requires choosing semantics the hierarchy does not
  evidence, and Mode C does not fix inferred findings.

### Verification findings

#### SM-005: Material lifecycle/recovery transitions have no test coverage

- Severity: medium
- Confidence: confirmed
- Evidence: test inventory in `tests/engine.rs` (19 tests, mapped
  under Reconstructed state machine above) vs rows: row 6 (start
  initial-neutral non-transient failure → rollback including that
  Slot — the no-partial-start surface T033 consumes), row 7 (start
  transient neutral proceeds), row 16 (failed-stop leftover still
  assigned → restart without re-plug), row 13 (stop retry after a
  failed stop — the documented retry path, `engine.rs:270-271`),
  row 15 (start cleanup-unplug failure aborts start), row 5
  (rollback-unplug failure leaves Slot plugged for `stop`), row 9
  transient variant (stop neutral transient swallowed), row 27
  transient variant (removal-path transient — interacts with
  SM-003), row 31 (removal clears a Failed Slot internally), row 30
  for `KeyboardRemoved` (only `KeyDown` is asserted after stop).
  The fake sink already supports every scenario except counting
  consecutive transient failures (one-shot bool at
  `tests/engine.rs:130,162-169`).
- Affected: rows 5–7, 9 (transient variant), 13, 15, 16, 27
  (transient variant), 30, 31.
- Impact: the failed-start-never-partial guarantee and the
  failed-stop recovery paths — the paths users hit exactly when
  hardware/driver behaviour is already going wrong — are unproven;
  a regression there ships silently.
- Recommendation (scoped for Mode C): extend the fake with a
  transient-failure counter and add one deterministic test per row
  above, asserting exact sink call sequences and engine flags.

#### SM-006: Core transitions are unobservable in-process (no logging of accepted/swallowed transitions)

- Severity: low
- Confidence: confirmed
- Evidence: full read of `engine.rs` — no logging/tracing facility
  exists in the core crate (by architecture: pure domain, no
  platform deps; `AGENTS.md` crate rules). Failures *are* returned
  to the caller (`EngineError`) and state is queryable
  (`is_running`/`is_plugged`/`report`), but accepted transitions and
  swallowed transient drops (row 23) leave no record.
- Affected: all rows; principally row 23 (silent drop).
- Impact: post-hoc reconstruction of routing behaviour from the
  engine alone is impossible; the app layer must log call/return
  pairs to compensate.
- Recommendation: defer to the app wiring (T032/T033), which owns
  user-visible logging and error presentation — the same deferral
  recorded for the platform seam in earlier audits. Adding a logger
  to the core would breach the crate boundary; not attempted.

## Cross-machine interactions

- `VirtualControllerSink` (`platform.rs:169-178`): the engine is the
  sole lifecycle driver (plug order, neutral-before-unplug,
  transient/non-transient response); it relies on the contract's
  guarantees — failed plug leaves the Slot clean (`:141-145`),
  transient means still-plugged (`:150-156`), non-transient means
  gone-but-plugged-until-unplugged (`:157-161`), failed unplug
  leaves the VC plugged (`:166-168`). SM-002 covers divergence.
- `ControllerState` (`controller.rs`, audited 2026-12-25): engine
  presses/releases/clears per-Slot held state; opposing-direction
  cancellation surfaces through `report()` (row 20 tests). No shared
  fields; engine owns the instances.
- `validate_configuration` (T017): re-run at `start`
  (`engine.rs:211`); the engine relies on its
  no-overlapping-key guarantee for single-Slot routing, while
  `route_key` remains defensive for multi-target configurations
  (`engine.rs:405-450`).
- `KeyboardEventSource` stream (T023): FIFO order and "no key events
  between removal and re-add" (`platform.rs:102-116`) are load-bearing
  for rows 26–29; SM-003 is precisely the gap when the neutral
  resubmit cannot ride that stream.

## Fix loop and re-audit (Mode C only)

Status at document creation: as-found audit complete (above), no fix
applied yet. Cycle log and final re-audit are appended below as they
happen; as-found sections are not edited.

### Cycle 1 — fix pass (2026-12-26)

- Findings attempted: **SM-003** (medium, confirmed) and **SM-005**
  (medium, confirmed). No other findings were attempted: SM-001/SM-002
  are deferred info findings, SM-004 is inferred (not fixable in
  Mode C), SM-006 is deferred to app wiring (T032/T033).
- Fix for SM-003 (`crates/multikbd-core/src/engine.rs`):
  `push_report` now retries transient submit failures immediately
  within the same push, up to `MAX_TRANSIENT_ATTEMPTS = 3` total
  attempts (`engine.rs:99`, `:414-450`); reports are complete-state
  snapshots, so retrying is idempotent per the sink contract.
  Exhausted transients return `PushOutcome::TransientDropped`
  (`engine.rs:102-108`) with `last_sent` untouched. Callers decide
  what exhaustion means: key paths swallow it (the next event for
  that Slot retries via the `last_sent` mismatch), `start` proceeds
  (a freshly plugged Virtual Controller defaults neutral and
  `last_sent` stays `None`), and the **removal path is strict** —
  on `TransientDropped` it marks the Slot failed and surfaces the
  error (`engine.rs:518-538`), so a stuck Virtual Controller is
  detectable and `stop`'s unplug removes it. `stop`'s own
  neutral-before-unplug submit is unchanged (one attempt; a
  transient drop there is moot because the unplug follows).
- Fix for SM-005 (`crates/multikbd-core/tests/engine.rs`): the fake
  sink's one-shot transient bool became a counted
  `transient_update_failures`; the existing transient test was
  rewritten to assert the in-event retry; 11 new deterministic tests
  cover rows 5, 6, 7, 9 (transient variant), 13, 15, 16, 27
  (transient retry + exhaustion), 30 (removal variant), and 31,
  asserting exact sink `Call` sequences and engine flags.
- Verification (all run 2026-12-26, compared with the as-found
  baseline): `cargo fmt --all --check` → PASS (exit 0);
  `cargo clippy --all-targets --all-features -- -D warnings` → PASS
  (exit 0); `cargo test` → PASS (121 tests: 52 domain + 30 engine +
  9 platform + 30 windows-lib; was 110 at baseline, +11 new);
  `cargo build --release` → PASS (exit 0); `git diff --check` → PASS
  (exit 0); `cog check` → FAIL (exit 1) on the same 4 inherited
  GitHub merge commits (PRs #1–#4) only — unchanged from baseline,
  pre-existing, not a machine finding, gate not weakened.
- Delta re-audit: SM-003 resolved (rows 23/27 amended below; the
  key-release variant of the as-found shape now also retries
  in-event, and only the removal path can strand a report — which
  is now failed-and-surfaced). SM-005 resolved (every row listed
  above has a passing deterministic test). Neighbours re-checked:
  `stop`'s bypass of `push_report` (transient neutral drop followed
  by unplug — sound), `route_key`'s swallow of
  `TransientDropped` on key paths (sound, documented), and `start`
  proceeding on `TransientDropped` (sound: fresh VC neutral
  default, `last_sent` remains `None` so the next push retries).
  One new writer was mapped during reconciliation:
  `failed[index] = true` on removal-path exhaustion
  (`engine.rs:528`) — same field, same Failed-substate semantics.
  No new in-boundary medium-or-higher confirmed finding arose.
- Commit prescription (Mode C): one cycle commit containing this
  document plus the fixes — `docs/audits/emulation-engine-state-machine-audit-2026-12-26.md`,
  `crates/multikbd-core/src/engine.rs`,
  `crates/multikbd-core/tests/engine.rs`; proposed subject
  `fix(core): audit fixes for SM-003, SM-005 (emulation engine)`.
  **Not executed**: `AGENTS.md` permits committing only when
  explicitly instructed in the conversation, and no such instruction
  was given (Mode C selection is not a commit instruction). The
  branch remains uncommitted for the maintainer to commit or PR.

### Final re-audit (2026-12-26)

- **Loop exit: SOUND** — no critical, high, or medium confirmed
  findings remain in the audited scope. Reached in one cycle:
  SM-003 and SM-005 resolved in Cycle 1 (above); the fresh
  Workflows A–C re-audit of the final code found no new
  in-boundary confirmed findings at medium severity or above.
- Final layer verdicts: Structural **PASS** (SM-001/SM-002 info
  residuals, unchanged); Semantic/Safety **PASS** (SM-003 resolved;
  SM-004 low/inferred deferred below); Verification **PASS**
  (SM-005 resolved; SM-006 low deferred below).
- Final rollup: 0 critical · 0 high · 0 medium · 2 low · 2 info
  (as-found was 0 · 0 · 2 · 2 · 2).
- Resolved: SM-003 (Cycle 1), SM-005 (Cycle 1).
- Deferred residuals, with reasons:
  - SM-004 (low, inferred): `stop` surfaces a non-transient
    neutral-submit error even when the following unplug succeeds.
    Intended behaviour is inferred only; fixing it needs an owner
    semantics decision (surface-always vs. surface-only-on-unplug-
    failure). Not attempted in Mode C.
  - SM-006 (low, confirmed): no transition logging in the pure
    core. Deferred to T032/T033 app wiring, which owns logging;
    unchanged by Cycle 1 (the new retry loop is observable via
    sink call counts in tests and returned errors at exhaustion).
  - SM-001 (info, confirmed): unreachable benign flag combination
    `plugged=false ∧ failed=true` plus stale `last_sent` while
    Failed. Inert; an explicit per-Slot enum is a redesign, out of
    Mode C scope.
  - SM-002 (info, inferred): no reconciliation if sink plug state
    diverges from engine flags. Reachability requires a sink
    contract violation or `sink_mut()` misuse; any reconciliation
    policy is an intent decision. Not attempted.
- Final-state reconstruction: the machine shape is unchanged —
  engine states StoppedClean / StoppedLeftover / Running and
  per-Slot substates Unplugged / Plugged / PluggedUnconfirmed /
  Failed, same events, guards, and writers, with two changes
  inside `push_report` and one at its removal call site. Rows
  amended from the as-found table (final wording):
  - Row 23 (transient push failure): transient failures retry
    immediately within the same push up to 3 total attempts; on
    acceptance `last_sent` records the report (`Sent`); on
    exhaustion the outcome is `TransientDropped(error)` with
    `last_sent` untouched, and the caller decides (key paths
    swallow and rely on a later event for that Slot; `start`
    proceeds). Non-transient failures are unchanged: mark Failed,
    stop reporting to that Slot, return the first error.
  - Row 27 (removal resubmit): as row 23 for the retry, but on
    exhaustion the Slot is additionally marked Failed and the
    transient error is surfaced as the removal's returned error,
    so the caller can `stop` and unplug the potentially stuck
    Virtual Controller. A successful retry or a deduped neutral
    report is `Ok`, exactly as found.
  - Row 7 (start initial-neutral transient failure): amended
    only in that the bounded in-push retry now applies first;
    exhaustion still proceeds to Running with the Slot
    PluggedUnconfirmed, as found.

## Coverage and limitations

- Covered: full-file reconstruction and writer reconciliation for
  `engine.rs`; contract cross-check against `platform.rs`; test
  mapping over all 31 rows; baseline gates run with exact results
  (above). The 19 existing engine tests all pass at baseline.
- Not verifiable: process-crash behaviour (in-memory machine; what
  the OS/driver does with Virtual Controllers when the client dies
  is `VigemSink`/ViGEmBus behaviour outside this boundary — Layer 2
  persistence/rehydration is N/A by design, restart-by-`new` is the
  only rehydration); thread-affinity claims for the future T032
  wiring (no caller exists yet — `&mut self` ownership is the only
  evidence); live-hardware behaviour of any transition (fakes only,
  by design at this phase).
- Inferred intent: SM-004 (stop error surfacing) and SM-002
  (divergence reachability), labelled in their records. SM-003's
  remedy adds bounded retries — a mechanism choice inside the
  caller's contractual discretion (`platform.rs:150-156`); it
  creates no new state or lifecycle semantics.
- Commands not run: none of the repo-defined gates were skipped at
  baseline (fmt/clippy/test/build run; `cog check` run, FAIL
  pre-existing as recorded). No live harness exists for the engine
  (Phase 6 acceptance in 2XKO is the named future evidence).
- Audit date: 2026-12-26.
