---

status: completed
date: 2026-12-26
---

# Raw Input + device identity state machine audit

> **Overall result (as-found): CONDITIONAL**
> Findings: 0 critical · 0 high · 2 medium · 3 low · 1 info

## Audit scope and method

- Machine(s) audited: the two coupled machines introduced by T022/T023 on
  branch `feat/raw-input-devices` — (1) the `DeviceKeyboardSource`
  presence/event lifecycle in `crates/multikbd-windows/src/device.rs`
  (announced stream state, pending queue, reconcile/deferred flags), and
  (2) the `RawInputSource` pump-thread lifecycle in
  `crates/multikbd-windows/src/raw_input.rs` (handshake → pumping →
  stopped, observed through its mpsc channel). The machines are tightly
  coupled through the `RawSourceEvent` FIFO channel and the shared
  `enumerate_keyboards()` free function, so they form one audit unit.
- Audit unit: the branch's changes as named by the user ("the changes
  made on this branch", `feat/raw-input-devices` vs `c76bac0`):
  `device.rs`, `raw_input.rs`, `lib.rs` module wiring,
  `crates/multikbd-windows/Cargo.toml`, `examples/raw_input_harness.rs`.
  The branch base already contains T021 (`vigem.rs`, audited by
  behaviour under the platform-seam audit's contract, not re-audited
  here).
- Boundary — included: `device.rs` whole file; `raw_input.rs` whole file;
  `crates/multikbd-core/src/platform.rs` lines 94–129 (the seam contract
  these machines implement); `docs/implementation-plan.md` T013 Progress
  entry (identity intent) and T022/T023 rows.
- Boundary — excluded: `vigem.rs` (T021, separate machine); the spike
  examples (superseded artefacts whose patterns T022 deliberately
  reuses); `key_from_vkey` mapping completeness beyond its tests
  (a pure table — sampled, not line-audited); GPUI app crate (no caller
  of this seam exists yet).
- External dependencies: Win32 Raw Input APIs (`windows` 0.101),
  `std::thread` + `mpsc`, one message-only window per source. No
  persistence, timers, or logging exist in the audited code (SM-006 in
  the platform-seam audit deferred logging to T032/T033).
- Source-of-truth hierarchy used: project docs
  (`docs/implementation-plan.md` T013 entry, T022/T023 rows; ADR-0003) >
  seam contract (`platform.rs:94-129`) > tests > code patterns
  (anything resting only on these is labelled _inferred_).
- Mode: C — Audit + Document + Fix (selected by the user in the
  mandatory start prompt; target named by the user as this branch's
  changes). This document was created before any fix; as-found sections
  below are preserved verbatim through the loop.
- Evidence commands run (baseline, identical tree, 2026-12-26 during
  T022/T023 implementation): `cargo fmt --all --check` → PASS;
  `cargo clippy --all-targets --all-features -- -D warnings` → PASS;
  `cargo test` → PASS (85 tests: 52 domain + 9 platform + 24
  windows-lib); `cargo build --release` → PASS;
  `cargo run -p multikbd-windows --example raw_input_harness -- 5` →
  PASS (4 keyboards announced distinctly, 2 pads plugged).
- Verification baseline (Mode C): the same gate results above at the
  as-found tree. The working tree is dirty by construction — the
  audited implementation itself is uncommitted on this branch — so the
  "baseline" is file content, not a commit; fixes edit the target files
  directly and re-run the identical commands for the delta.
- Commit authorization (Mode C): not authorized. `AGENTS.md` permits
  commits only on explicit instruction in the conversation, and none
  was given for cycle commits. The cycle log therefore records
  prescribed file groupings and proposed subjects instead of executed
  commits.
- Searched: `device.rs` and `raw_input.rs` in full; `platform.rs`
  contract lines 94–129; plan T013/T022/T023 entries; harness output
  from the 2026-12-26 run (live device-name shapes).
- Not searched: `vigem.rs`, core domain modules beyond the seam
  contract, spike sources (patterns already adjudicated at T012/T013).

## Reconstructed state machine

State names below are the auditor's labels for behaviour the code
expresses as flag clusters and channel states; every transition row
cites its evidence.

### Device presence / event stream (`DeviceKeyboardSource`)

Stream truth is the `announced` handle→identity list; `pending`,
`reconcile_pending`, `deferred_key`, and `deferred_error` are the
queueing flags around it (`device.rs:128-152`).

```mermaid
stateDiagram-v2
    [*] --> Announced: construction / enumerate + queue KeyboardAdded
    Announced --> Announced: key from known handle / KeyDown|KeyUp queued
    Announced --> Announced: handle change, same identity / no event (diff)
    Announced --> Reconciling: unknown-handle key, or DevicesChanged
    Reconciling --> Announced: reconcile ok / Removed+Added queued, deferred key resolved
    Reconciling --> Reconciling: reconcile fails / pending drains, then SourceFailed (retry next poll)
    Announced --> Announced: raw Failed / deferred_error after pending
```

```mermaid
stateDiagram-v2
    [*] --> Present: identity enters announced set / KeyboardAdded
    Present --> Absent: last handle of identity leaves / KeyboardRemoved
    Present --> Present: key event attributed / KeyDown|KeyUp
    Absent --> Absent: key from unknown handle / dropped after reconcile (SM-003)
```

| # | State | Event | Guard | Action / side effects | Next state (or rejection) | Evidence | Certainty |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | (creation) | `new()` | — | pump created first, then enumerate; queue one `KeyboardAdded` per distinct identity | Announced | `device.rs:158-185` | confirmed |
| 2 | Announced | raw `Key`, handle announced | handle in `announced` | map vkey (unmappable → drop silently), queue `KeyDown`/`KeyUp` by `RI_KEY_BREAK` | Announced | `device.rs:234-247`, `:307-338` | confirmed |
| 3 | Announced | raw `Key`, handle unknown | handle ∉ `announced` | defer key, set `reconcile_pending` | Reconciling | `device.rs:330-338` | confirmed |
| 4 | Announced | raw `DevicesChanged` | — | set `reconcile_pending` | Reconciling | `device.rs:326-329` | confirmed |
| 5 | Reconciling | reconcile (enumerate) | enumeration ok | diff identity sets; queue `KeyboardRemoved`s then `KeyboardAdded`s; update `last_seen_name`/`snapshot_cache`/`announced`; resolve deferred key (still unknown → drop) | Announced | `device.rs:198-223`, `:274-291` | confirmed |
| 6 | Reconciling | reconcile | enumeration fails | `announced` untouched; drain `pending` first, else return `SourceFailed`; flag retained for retry next poll | Reconciling (rejected, retry) | `device.rs:198-201`, `:275-283` | confirmed |
| 7 | Announced | raw `Failed(msg)` | — | stash `deferred_error`; surfaces after `pending` drains | Announced | `device.rs:323-325`, `:298-300` | confirmed |
| 8 | Announced | replug, same identity, new handle | identity set unchanged | no events (diff by identity, not handle) | Announced (handle updated) | `device.rs:99-121` | confirmed |
| 9 | Announced | twin add/remove (same identity, second handle) | identity still present via other handle | no second `KeyboardAdded` / no `KeyboardRemoved` | Announced | `device.rs:99-121` | inferred from pure `diff_presence` + tests |
| 10 | (any) | `present_keyboards()` | enumeration ok/fails | fresh snapshot returned/stored; on failure last-good cache returned; `announced` untouched (snapshot may run ahead) | unchanged (stream) | `device.rs:251-270`; contract `platform.rs:107-109` | confirmed |

Checked sound in passing: the single `deferred_key` slot cannot be
overwritten (it is only set together with `reconcile_pending` and is
taken at the loop top before the next raw poll); `deferred_error`
similarly cannot be overwritten before being taken; a failed reconcile
cannot starve its own error forever because `pending` receives no new
entries while reconciliation keeps failing; duplicate `DevicesChanged`
notifications reconcile idempotently; the channel FIFO preserves
occurrence order across key/presence/failure events.

### Pump lifecycle (`RawInputSource`)

```mermaid
stateDiagram-v2
    [*] --> Starting: thread spawn
    Starting --> Pumping: window+devices registered, ready handshake (thread id)
    Starting --> Stopped: setup failure / ready Err, constructor SourceFailed
    Pumping --> Pumping: WM_INPUT / Key event; device-change / DevicesChanged; parse error / Failed event
    Pumping --> Stopped: WM_QUIT (Drop) or WM_DESTROY or GetMessage -1 (Failed then exit) or receiver gone
    Stopped --> [*]: thread joined in Drop (or detached if never handed out)
```

| # | State | Event | Guard | Action / side effects | Next state (or rejection) | Evidence | Certainty |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Starting | thread spawn | — | create message-only window, register keyboard `INPUTSINK\|DEVNOTIFY`, force queue, send ready(thread id) | Pumping | `raw_input.rs:179-279` | confirmed |
| 2 | Starting | setup failure / thread dies pre-ready | — | send/die → constructor `SourceFailed`, thread joined | Stopped (rejected) | `raw_input.rs:127-149` | confirmed |
| 3 | Pumping | `WM_INPUT` | keyboard, parse ok | send `Key{handle,vkey,make,flags}` | Pumping | `raw_input.rs:297-347`, `:349-372` | confirmed |
| 4 | Pumping | `WM_INPUT_DEVICE_CHANGE` / `WM_DEVICECHANGE` | — | send `DevicesChanged` | Pumping | `raw_input.rs:349-372` | confirmed |
| 5 | Pumping | parse failure | short buffer / query fails | send `Failed(msg)`, pump continues | Pumping | `raw_input.rs:282-292`, `:297-347` | confirmed |
| 6 | Pumping | receiver dropped | — | `PostQuitMessage`, loop exits | Stopped | `raw_input.rs:282-292` | confirmed |
| 7 | Pumping | `Drop` of source | — | `PostThreadMessageW(WM_QUIT)`, join (errors ignored) | Stopped | `raw_input.rs:165-175` | confirmed |
| 8 | (consumer view) | channel disconnected | pump stopped | every `poll_event` returns `SourceFailed` (sticky) | — | `raw_input.rs:154-162` | confirmed |
| 9 | Starting | handshake wait | pump neither ready nor dead | constructor blocks unbounded (SM-004) | Starting | `raw_input.rs:131` | confirmed |

Writer reconciliation: the only writers are the pump thread (rows
3–6) and the owning thread (`Drop`, enumeration, registration at
creation). `enumerate_keyboards()` runs on the caller's thread and is
thread-safe against the pump; its failure modes are SM-005.

## Layer verdicts

| Layer | Verdict | Basis |
| --- | --- | --- |
| Structural | PASS | SM-004 low only; both machines' state×event tables complete, guards disjoint, no unreachable or non-terminal stuck state found |
| Semantic / safety | FAIL | SM-001 medium (identity instability on live GUID-suffixed names); SM-003, SM-005 low |
| Verification | FAIL | SM-002 medium (poll/reconcile transitions untested, no injection seam); SM-006 info |

## Findings

### Semantic / safety findings

#### SM-001: Generic identity fallback leaves the port-dependent instance segment on live GUID-suffixed device names

- Severity: medium
- Confidence: confirmed
- Evidence: `identity_prefix` (`device.rs:51-54`) strips only the last
  `#`-segment for non-`VID_` names. Live device names from the
  2026-12-26 harness run end with an extra interface-GUID segment,
  e.g. `\?\ACPI#DLLK09E1#4&1c05bbf0&0#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}`
  and `\?\HID#ConvertedDevice&Col01#5&379854aa&0&0000#{884b96c3-…}`.
  Stripping the last segment removes only the GUID and keeps the
  instance segment (`4&1c05bbf0&0`, `5&379854aa&0&0000`) — exactly the
  port-dependent segment T013's recorded generic fallback ("strip the
  parent-instance segment", implementation-plan T013 Progress entry)
  exists to remove. The `VID_` branch is unaffected (first two
  segments). Existing unit vectors (`device.rs` tests) use
  GUID-less names, so the suite passes while the live shape fails.
- Affected: identity stability for ACPI/converted/non-VID HID
  keyboards; contract `platform.rs:103` (presence events exactly when
  the present set changes — an unstable identity manufactures
  remove+add pairs on replug/re-enumeration).
- Impact: a non-VID keyboard can change `PhysicalKeyboardId` when its
  instance segment changes, breaking Slot assignment continuity
  (T032) and contradicting the T013 best-effort key. The built-in ACPI
  keyboard cannot be replugged, which limits today's blast radius;
  virtual/converted and future non-VID HID keyboards are exposed.
- Recommendation: strip a trailing `{…}` GUID segment before applying
  the generic last-segment strip, and add GUID-suffixed vectors for
  ACPI and non-VID HID names to the identity tests.

#### SM-003: Key from a handle still unknown after fresh enumeration is dropped silently

- Severity: low
- Confidence: inferred
- Evidence: the deferred-key path reconciles, then `push_key`
  returns silently when the handle is still not announced
  (`device.rs:235-237`, documented at `:231-233`). The seam contract
  requires key events only for present keyboards
  (`platform.rs:111-113`) and enumeration failures as `SourceFailed`
  (`platform.rs:115`) — but here enumeration _succeeded_; the device
  simply is not in it (vanished between event and enumeration, or an
  enumeration miss). Whether silence or a `SourceFailed` is the
  intended outcome is unstated anywhere.
- Affected: row 5's deferred-key resolution; machine 1.
- Impact: worst case a rare key event is lost without signal — the
  consuming engine sees a missing key-up only if the dropped event was
  a release (stuck-key consequence is the engine's T025 concern, and
  removal handling clears held keys). Behaviour is defensible; the
  gap is that no document adjudicates it.
- Recommendation: state the rule in the `device.rs` module docs (drop,
  with rationale). Defer the code path itself unchanged.

#### SM-005: `enumerate_keyboards()` is all-or-nothing — one failing device fails the whole enumeration

- Severity: low
- Confidence: confirmed
- Evidence: a name-query failure returns `Err` for the entire list
  (`raw_input.rs:420-422`); a descriptor that no longer resolves also
  fails the whole list (`raw_input.rs:423-427`). The likeliest trigger
  is a device vanishing mid-enumeration — i.e. precisely during the
  replug/reconcile this code exists to handle.
- Affected: reconcile (row 6), `present_keyboards()` fallback,
  construction.
- Impact: self-healing by design — reconcile retries next poll,
  snapshots fall back to cache, construction fails classified. The
  cost is transient `SourceFailed` polls during hotplug churn and a
  construction that can fail because an unrelated device flickered.
  A per-device skip would instead silently drop a present keyboard,
  which the contract forbids disguising — all-or-nothing is the safer
  failure direction.
- Recommendation: none in this loop (accepted, documented at
  `raw_input.rs:376-379`); revisit only if hotplug churn proves noisy
  in Phase 5 use.

### Structural findings

#### SM-004: `RawInputSource::new()` handshake receive is unbounded

- Severity: low
- Confidence: confirmed
- Evidence: `ready_rx.recv()` (`raw_input.rs:131`) blocks forever if
  the pump thread stays alive but stuck before sending ready (all
  pre-ready steps are Win32 calls that return promptly in practice,
  and thread death closes the channel into the error arm — so this
  needs a pathological hang, e.g. a blocked window creation).
- Affected: pump lifecycle row 9; construction of every
  `DeviceKeyboardSource`.
- Impact: a hung startup hangs the caller (Phase 5 wiring thread)
  with no diagnostic and no recovery short of process exit.
- Recommendation: bounded `recv_timeout`; on timeout return
  `SourceFailed` and detach rather than join (the abandoned pump
  self-terminates: its ready/event sends fail once the receiver is
  gone, and `send_event` posts quit).

### Verification findings

#### SM-002: Poll/reconcile state transitions have no automated coverage and no injection seam

- Severity: medium
- Confidence: confirmed
- Evidence: `device.rs` tests cover the pure helpers
  (`identity_prefix`/`identity_key`/`diff_presence`/`dedupe_ids`) and
  one adaptive live drain; nothing exercises `poll_event` ordering —
  deferred key emitted after its `KeyboardAdded`, reconcile-failure
  retry preserving `deferred_key`, `deferred_error` draining after
  `pending`, snapshot-ahead not advancing `announced`, pump-death
  stickiness at the device layer. `RawInputSource` is a concrete
  field type and `enumerate_keyboards()` a direct call, so none of
  these transitions _can_ be driven deterministically today.
- Affected: machine 1 rows 3–7, 10; the flag-cluster invariants
  recorded as "checked sound in passing" above rest on reading, not
  tests.
- Impact: the subtlest logic in Phase 3 (ordering of presence vs key
  vs failure events under retry) can regress silently; the platform
  seam contract's ordering promises (`platform.rs:100-115`) are
  currently verified only by the core fakes, not against this
  implementation.
- Recommendation: introduce a minimal internal seam — the device
  layer depends on a `poll_event` trait object and an enumeration
  function value, both private fields with production defaults — and
  add deterministic fake-driven tests for the five transitions above.
  No public API change.

#### SM-006: Live-only transitions (real key routing, hotplug, pump death) remain manual-harness evidence

- Severity: info
- Confidence: confirmed
- Evidence: the 2026-12-26 harness run exercised startup announce +
  plug + clean exit; no key events occurred in the automated 5 s run,
  and no hotplug or pump-death was induced. Live key-press routing to
  `joy.cpl` pads is recorded in the plan as the remaining human check.
- Affected: machine 1 row 2 end-to-end; machine 2 rows 3–4 live.
- Impact: residual risk confined to "does the real OS deliver as the
  model assumes" — mitigated by the T012/T013 spikes on the same
  machine; not closable by unit tests.
- Recommendation: none beyond running the harness interactively once
  (keys on each keyboard, one replug) before Phase 5 wiring relies on
  it.

## Cross-machine interactions

- Ordering across the channel: raw FIFO order is the occurrence
  order; the device layer preserves it because `pending` is drained
  before any further raw poll, and deferred items are resolved at the
  exact loop position their cause occurred. The one deliberate
  reordering: a deferred key is emitted _after_ the presence events
  of the reconcile it triggered — required by the contract (key only
  for present keyboards), not a violation.
- Failure propagation: pump `Failed` → device `deferred_error` →
  `SourceFailed` after queued events; pump death → channel disconnect
  → persistent `SourceFailed`. Enumeration failure during reconcile →
  retry flag → `SourceFailed` once `pending` drains. No path converts
  a failure into `Ok(None)` (checked: every `Err` arm either returns
  `Err` or stores it for return).
- Snapshot vs stream: `present_keyboards()` may run ahead of
  `announced` (contract-sanctioned); the only shared state is the
  snapshot cache, which `announced` never reads — so the snapshot can
  neither inject nor suppress stream events.
- Threading: exactly one writer thread per machine half (pump) plus
  the owner thread; `snapshot_cache` is mutex-guarded and poison-safe;
  `announced`/`pending`/flags are owner-thread-confined behind
  `&mut self` polling. The pump thread touches no shared mutable state
  besides its channel and thread-local sender.

## Fix loop and re-audit (Mode C only)

Status at document creation: as-found audit complete (above), no fix
applied yet. Cycle 1 and the final re-audit are appended below as they
happen; as-found sections are not edited.

### Cycle log

- Cycle 1 (2026-12-26): SM-001, SM-002, SM-004 fixed; SM-003
  documentation rider applied; SM-005 accepted as-is; SM-006 residual.
  Files: `crates/multikbd-windows/src/device.rs`,
  `crates/multikbd-windows/src/raw_input.rs`. Fixes: (a) SM-001 —
  `identity_prefix` generic branch now also strips a trailing
  `{...}` GUID segment before the last-segment strip, with a new
  GUID-vector unit test. (b) SM-004 — `RawInputSource::new` waits on
  `recv_timeout(5s)`; on timeout it returns `SourceFailed` without
  joining (the abandoned pump self-terminates when its sends fail),
  while a disconnected handshake still joins. (c) SM-002 — a private
  `RawEventPump` trait plus a scriptable `enumerate` closure field
  (production defaults: the real pump and `enumerate_keyboards`; no
  public API change) let five deterministic poll-loop tests cover
  deferred-key-after-`KeyboardAdded` ordering, reconcile-failure
  surfacing + retry + key drop, pump-failure drain order, sticky
  pump death, and snapshot-ahead-without-announcing; the SM-003
  drop policy is now stated in the module docs. Gates vs baseline,
  all run 2026-12-26: `cargo fmt --all --check` PASS; `cargo clippy
  --all-targets --all-features -- -D warnings` PASS; `cargo test`
  PASS (91 tests, up from 85: +1 SM-001, +5 SM-002); `cargo build
  --release` PASS; `raw_input_harness` (3 s) PASS with the same four
  keyboards announced. No gate regressed. Prescribed commit grouping
  (NOT executed — `AGENTS.md` permits commits only on explicit
  instruction, none given this round): (1) this audit document —
  `docs(audits): record raw-input device state-machine audit`;
  (2) `device.rs` + `raw_input.rs` fixes —
  `fix(windows): stabilise raw-input device identity and startup`.

### Final re-audit

Full re-audit after cycle 1 (2026-12-26). The final reconstruction
is unchanged in shape from the as-found machines above: same states,
same transitions, same flag cluster and pump lifecycle — cycle 1
changed a pure function, a bounded wait, and test seams, not the
machine. Final layer verdicts:

- Structural: PASS (unchanged; SM-004's hang path is now bounded).
- Semantic: PASS (SM-001 resolved, SM-003 documented, SM-005
  accepted; no medium-or-above semantic finding remains).
- Verification: PASS (SM-002 resolved by five deterministic
  poll-loop tests plus one identity-vector test; SM-006 remains an
  info-level manual-evidence residual).

Final rollup: **SOUND**, within the audited scope and evidence.
Resolved: SM-001, SM-002, SM-004 (SM-003 by documentation). Residuals
accepted/deferred: SM-005 (all-or-nothing enumeration, self-healing
by retry) and SM-006 (live key routing/hotplug verifiable only by
running the harness with hands on keyboards). Loop exit: SOUND —
stop criteria met (no unresolved critical/high/medium; gates at or
above baseline). As-found sections above are preserved unedited;
SM-001…SM-006 identities are unchanged.

## Coverage and limitations

- Covered: both machines' reconstruction from full-file reads;
  contract cross-check against `platform.rs:94-129`; pure-helper
  tests; live enumeration/announce on the dev machine via the
  adaptive tests and harness run.
- Not covered: real key routing and hotplug (SM-006); `key_from_vkey`
  exhaustiveness against every physical keyboard's scancode quirks
  (table sampled); behaviour under session-end/logoff broadcasts;
  concurrent `present_keyboards()` from a second thread (legal by
  `&self`, exercised by no caller yet — reasoning says safe via the
  mutex + thread-safe enumeration APIs).
- Evidence limit: queue-ordering invariants for machine 1 rows 3–7
  rest on code reading until SM-002's seam lands.
