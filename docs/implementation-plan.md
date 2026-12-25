# MultiKbd v1 implementation plan

Status: active
Date: 2026-12-25
Dialect: GitHub Flavored Markdown (tables and task lists)
Sources: [Glossary](../GLOSSARY.md), [ADR-0001 GPUI](adr/0001-gpui-frontend-pinned-pre1.md), [ADR-0002 Windows/Xbox 360/ViGEmBus](adr/0002-windows-only-xbox360-vigem.md), [ADR-0003 Raw Input observer-only](adr/0003-rawinput-observer-only-v1.md)

## Objective

Deliver MultiKbd v1: a Windows-only Rust application that turns one or more physical keyboards into up to four virtual Xbox 360 controllers for local multiplayer in controller-supported games, as agreed in the design session recorded by the glossary and ADRs above. "Done" means the verification gates in this plan ran and passed in a real named game — not merely that code was written.

## Scope and non-scope

- In scope: project scaffold (operations baseline only, first step once this plan is accepted); GPUI frontend; distinct Physical Keyboard handling (multiple keyboards, and one keyboard split across Slots); linked reusable Presets; global Emulation Start/Stop; virtual Xbox 360 controllers via ViGEmBus; JSON persistence; plain-language error handling.
- Non-scope (post-v1, each gets its own future plan): keyboard blocking via a kernel driver ([ADR-0003](adr/0003-rawinput-observer-only-v1.md)); games library, CLI autostart, auto-close; tray icon and global emergency hotkey; live input monitor and built-in controller tester; importing the reference `splitter_presets.xml`; macros, turbo, chords, multi-key bindings; partial/custom axis values and analog trigger values; non-Xbox pad types; per-Slot Emulation; public release, installer, driver bundling, code signing, final product naming.

## Approach summary

Once this plan is accepted, lay the operations scaffold first (following the `init-scaffold` skill as reference: git/ignore/editor rules, editor format-on-save, toolchain pin, agent rules, branching, CI), generating no application code and making no framework or layout choices. Then spike the riskiest unknowns (GPUI on Windows, ViGEmBus in Rust, Raw Input per-keyboard identity and background receipt), then build a pure-Rust domain core (Slots, Presets, Input Assignments, routing, validation, persistence) with no GPUI or Windows dependencies, then thin Windows platform adapters behind core-defined traits, then the Emulation engine, then the GPUI interface, then acceptance in a real game. This plan does not re-decide the design; the glossary and ADRs govern, and conflicts are resolved by amending those records, not by silently diverging in code.

Confirmed layout (T014, 2026-12-25 — created exactly as proposed):

- `Cargo.toml` — workspace root
- `crates/multikbd-core/` — domain model, validation, persistence, platform traits, Emulation engine, tests
- `crates/multikbd-windows/` — Raw Input and ViGEmBus implementations (Windows only)
- `crates/multikbd-app/` — GPUI binary and views

## Phases and tasks

### Phase 0: Project scaffold (operations baseline)

Entry criteria: this plan reviewed by the user and set to `active`; user gives the go-ahead to implement (implementation was explicitly deferred on 2026-12-25). Reference: the `init-scaffold` skill — this phase adds only the repository operations baseline; it creates no application code and chooses no framework architecture or crate layout.
Exit criteria: Step-0 detection and the user-confirmed decisions below are recorded in Progress; baseline files exist or are recorded as explicit gaps; `git status` shows only explicitly staged scaffold paths, with a first commit offered (explicit opt-in only, never push); Cargo gates are recorded as not yet run (no workspace exists yet) with verification carried into the Phase 1 exit criteria.

- [x] T001 Record Step-0 detection (git state/branch/remote, existing baseline/editor/agent/license/toolchain files, installed rustc/cargo) — `docs/implementation-plan.md` (Progress section)
- [x] T002 Confirm the CI provider before any workflow is written (GitHub Actions assumed only on confirmation or a GitHub remote; if unconfirmed, record the gap and skip provider-specific tasks T008/T009) — `docs/implementation-plan.md` (Progress section) (depends: T001)
- [x] T003 Record commit-convention and license decisions (offer Cocogitto for Rust-only Conventional Commits, disclosing the `cargo install` and installing only on explicit confirmation; create no `LICENSE` while there is no public intent — v1 is personal use — and record the all-rights-reserved gap) — `docs/implementation-plan.md` (Progress section) (depends: T001)
- [x] T004 Preserve the existing git repository and its actual default branch (initialise only if detection finds none; never rename branches), and merge Rust `.gitignore`, `.editorconfig`, and one EOL mechanism — `.gitignore`, `.editorconfig`, `.gitattributes`
- [x] T005 Add or merge VS Code format-on-save/paste settings for rustfmt (via rust-analyzer) plus extensions, and the `.gitignore` exception that keeps `settings.json`/`extensions.json` tracked — `.vscode/settings.json`, `.vscode/extensions.json`, `.gitignore` (depends: T004)
- [x] T006 Pin the stable Rust toolchain (rustfmt and Clippy components, minimal profile) — `rust-toolchain.toml` (depends: T001)
- [x] T007 Create detection-filled `AGENTS.md` plus the thin `CLAUDE.md` shim (trunk-based branching on the actual default branch; Cargo gate commands listed as pending Phase 1 verification, not claimed verified) — `AGENTS.md`, `CLAUDE.md` (depends: T004, T005, T006)
- [x] T008 Add a PR template adapted to the gates actually wired — `.github/pull_request_template.md` (depends: T002)
- [x] T009 Add the Rust CI workflow on `windows-latest` (the target platform is Windows-only per ADR-0002) mirroring `cargo fmt --all --check`, Clippy with warnings denied by exactly one mechanism, `cargo test`, and release build — action majors verified from primary sources at scaffold time, `permissions: contents: read`, exactly one toolchain route and one cache mechanism — `.github/workflows/rust.yml` (depends: T002, T006, T007)

### Phase 1: Feasibility spikes and layout confirmation

Entry criteria: Phase 0 exit criteria met, including T002/T003 decisions recorded. Creating the minimal workspace needed to run the spikes belongs to this phase, not Phase 0.
Exit criteria: GPUI window runs on Windows; one virtual pad plugs in and updates; two keyboards are distinguished by Raw Input including while the window is minimised; device-identity behaviour across replug is recorded; crate versions and workspace layout are pinned and recorded in Progress; the Phase 0 scaffold is now verified against the created workspace (fmt/Clippy/test/build gates run, config discovery resolves, `AGENTS.md` commands and CI step commands updated where drift was found, toolchain pin checked against the pinned GPUI version).

- [x] T010 Prove GPUI hello-window on Windows (create, minimise, close) with a pinned GPUI version — `crates/multikbd-app/src/main.rs`
- [x] T011 Evaluate ViGEm Rust clients and prove one Xbox 360 target can plug in, update, and unplug — `crates/multikbd-windows/examples/vigem_spike.rs` (depends: T010)
- [x] T012 Prove Raw Input distinguishes two keyboards by device and still reports while minimised/background — `crates/multikbd-windows/examples/raw_input_spike.rs` (depends: T010)
- [x] T013 Record keyboard identity behaviour across unplug/replug (same and different port) and define the best-effort identity key — `docs/implementation-plan.md` (Progress section) (depends: T012)
- [x] T014 Confirm workspace layout and pin exact dependency versions; verify the Phase 0 toolchain pin, editor/agent/CI wiring, and gate commands against the created workspace — `Cargo.toml` (depends: T010, T011, T012)

### Phase 2: Domain core and persistence

Entry criteria: Phase 1 exit criteria met, including T013's identity definition.
Exit criteria: `cargo test` passes for the core crate; the core builds with no GPUI or Windows-only dependencies.

- [ ] T015 Define the 24 Controller Functions and the virtual report state (full-deflection axes, opposing directions cancel, triggers report full press) — `crates/multikbd-core/src/controller.rs`
- [ ] T016 Define Slot, Preset, and Input Assignment models plus Default/Empty built-in Presets (exact Default keys chosen and recorded in Progress) — `crates/multikbd-core/src/model.rs`
- [ ] T017 Implement overlap validation (same key twice in one Preset, or on one Physical Keyboard across Slots) — `crates/multikbd-core/src/validation.rs` (depends: T015, T016)
- [ ] T018 Implement JSON persistence in per-user app data with load, save-on-change (autosave), and missing/corrupt-file handling — `crates/multikbd-core/src/persistence.rs` (depends: T016)
- [ ] T019 Add unit tests for controller state aggregation, overlap validation, and persistence round-trip — `crates/multikbd-core/tests/domain.rs` (depends: T015, T016, T017, T018)

### Phase 3: Windows platform adapters

Entry criteria: Phase 2 exit criteria met.
Exit criteria: a harness or example distinguishes two keyboards live and drives a pad visible in the Windows game-controllers panel; absent ViGEmBus produces the classified, actionable error.

- [ ] T020 Define platform traits and event types in the core (keyboard events with device identity; pad sink) — `crates/multikbd-core/src/platform.rs` (depends: T015)
- [ ] T021 Implement the ViGEmBus pad sink (plug, update, unplug) and classify missing/incompatible-driver errors — `crates/multikbd-windows/src/vigem.rs` (depends: T011, T020)
- [ ] T022 Implement Raw Input keyboard enumeration and event stream — `crates/multikbd-windows/src/raw_input.rs` (depends: T012, T020)
- [ ] T023 Implement device identity mapping and add/remove notifications on top of Raw Input enumeration — `crates/multikbd-windows/src/device.rs` (depends: T013, T022)

### Phase 4: Emulation engine

Entry criteria: Phase 3 exit criteria met.
Exit criteria: engine tests pass against fake input/pad implementations, covering both split modes, unplug-mid-press clearing, and neutral-on-stop.

- [ ] T024 Implement routing from keyboard events through Input Assignments and Presets into per-Slot report state — `crates/multikbd-core/src/engine.rs` (depends: T017, T020)
- [ ] T025 Implement stuck-input safety (clear a removed device's held keys, send neutral before unplug, send neutral on stop) — `crates/multikbd-core/src/engine.rs` (depends: T024)
- [ ] T026 Implement pad lifecycle (plug only assigned Slots in Slot order, assigned-but-absent stays plugged and neutral, unassigned gets no pad) — `crates/multikbd-core/src/engine.rs`, `crates/multikbd-windows/src/vigem.rs` (depends: T021, T024)
- [ ] T027 Add engine tests with fakes (one keyboard split across two Slots, two keyboards, unplug-mid-press, stop/unplug neutrality) — `crates/multikbd-core/tests/engine.rs` (depends: T025, T026)

### Phase 5: GPUI application

Entry criteria: Phase 4 exit criteria met.
Exit criteria: the application configures assignments and Presets, starts/stops Emulation, freezes configuration while running, and surfaces the missing-driver error — verified manually against the Phase 5 checklist in Verification.

- [ ] T028 Build the GPUI application shell (single process, window lifecycle, close stops Emulation) — `crates/multikbd-app/src/main.rs` (depends: T010, T014)
- [ ] T029 Build the Slot overview (four Slots, keyboard picker, Preset picker, present/absent indicators) — `crates/multikbd-app/src/ui/slot_overview.rs` (depends: T016, T023)
- [ ] T030 Build the Preset editor (24 functions, capture scoped to the Slot's keyboard, validation errors block apply) — `crates/multikbd-app/src/ui/preset_editor.rs` (depends: T017, T022)
- [ ] T031 Build Emulation controls (global Start/Stop, configuration frozen while running, minimise-safe) — `crates/multikbd-app/src/ui/emulation_controls.rs` (depends: T024, T028)
- [ ] T032 Wire live platform events into the engine and pads (keyboard add/remove updates the picker; absent assigned keyboard routes neutral) — `crates/multikbd-app/src/main.rs` (depends: T023, T026, T029)
- [ ] T033 Surface classified errors in the UI (missing/incompatible ViGEmBus with remediation steps, no partial Emulation start; corrupt config handling) — `crates/multikbd-app/src/ui/errors.rs` (depends: T021, T031)

### Phase 6: Integration and acceptance

Entry criteria: Phase 5 exit criteria met; acceptance game recorded — 2XKO, the first target game (selected by the user 2026-12-25); two Physical Keyboards available for the two-keyboard scenario.
Exit criteria: every acceptance scenario below has dated evidence recorded, or a dated, explicit waiver/defect entry.

- [ ] T034 Create the acceptance evidence record (build, OS, keyboard models/ports, ViGEmBus version, game title/version) — `docs/acceptance/v1-evidence.md`
- [ ] T035 Verify one Physical Keyboard split across two Slots drives two pads in the named game — `docs/acceptance/v1-evidence.md` (depends: T034)
- [ ] T036 Verify two Physical Keyboards each drive their own pad in one named-game session — `docs/acceptance/v1-evidence.md` (depends: T034)
- [ ] T037 Verify safety behaviour (unplug/stop mid-press leaves no stuck inputs; absent assigned Slot stays connected and neutral; unassigned Slot has no pad) — `docs/acceptance/v1-evidence.md` (depends: T034)
- [ ] T038 Verify missing-ViGEmBus error path and no-partial-start behaviour — `docs/acceptance/v1-evidence.md` (depends: T034)
- [ ] T039 Verify restart persistence (Assignments and Presets survive; overlap validation still blocks illegal states) — `docs/acceptance/v1-evidence.md` (depends: T034)

### Phase 7: Personal-use packaging and handover

Entry criteria: Phase 6 exit criteria met.
Exit criteria: a release binary runs on the target personal machine; user documentation exists; this plan is set to `completed` by the user after the final audit pass.

- [ ] T040 Produce the release build and record build/run prerequisites (ViGEmBus installed separately; runtime data location) — `README.md` (depends: T035–T039)
- [ ] T041 Write the user quick-start (assign, start, stop; observer-only leak warning; ghosting caveat) — `README.md` (depends: T040)
- [ ] T042 Run the final conformance pass (glossary terms, ADR compliance, evidence completeness) and freeze this plan — `docs/implementation-plan.md` (depends: T034–T041)

## Dependencies and blockers

- Gate: no scaffold or implementation starts until the user reviews this plan, sets it `active`, and gives the go-ahead (deferred 2026-12-25).
- Scaffold decisions (Phase 0 only): CI provider confirmation (T002) blocks only T008/T009; Cocogitto installation (T003) happens only on explicit confirmation; the license gap is recorded, not created, while v1 has no public intent. The toolchain pin (T006) is rechecked against the pinned GPUI version in Phase 1 (T014) because the exact GPUI version is not known yet.
- Acceptance game: 2XKO — selected by the user 2026-12-25 as the first target game to support and the Phase 6 acceptance test game (title/version recorded per scenario at T034). This replaces the earlier `NEEDS CLARIFICATION` marker.
- User hardware fact: keyboard models/ports for T013 and T036; T036 is blocked until two Physical Keyboards are available.
- Toolchain fact (Phase 1): Windows MSVC build tools and SDK for GPUI/ViGEm/Raw Input builds; ViGEmBus installed on the development machine for T011 onward.
- Ordering: Phases 0→1→2→3→4→5→6→7 are sequential; `[P]` parallel marking is intentionally unused because each phase's exit gate feeds the next.

## Risks

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Scaffold written before any workspace exists: `AGENTS.md` commands, CI steps, or toolchain pin drift from reality | Medium | Low | Phase 0 exit records Cargo gates as not yet run; T014/Phase 1 exit re-verifies and updates them against the created workspace. |
| GPUI pre-1.0 breaking changes destabilise the app ([ADR-0001](adr/0001-gpui-frontend-pinned-pre1.md)) | High | Medium | Pin exact versions (T010/T014); keep GPUI in the app crate only; treat upgrades as deliberate migrations. |
| Keyboard identity is unstable for identical keyboards across replugs | Medium | Medium | T013 spike defines the best-effort identity key; manual reassignment is the documented remedy. |
| Observer-only leak ([ADR-0003](adr/0003-rawinput-observer-only-v1.md)) makes the acceptance game double-react to keyboard + pad | Medium | High | Recorded acceptance gap; early pad visibility check in Phase 3 exit; blocking spike is the first post-v1 plan if the named game is affected. |
| Stuck pad inputs after unplug-mid-press (missed key-up) or abnormal exit | Medium | High | T025 clears per-device held keys on removal and sends neutral before unplug/on stop; T037 verifies. |
| Cheap-keyboard ghosting makes Default Preset combinations unreliable | High | Medium | Documented hardware limit; Default keys recorded with rationale (T016); UI validation prevents app-side conflicts only. |
| ViGEmBus missing or version-incompatible on the run machine | Medium | Medium | Classified errors with remediation (T021/T033); T038 verifies; driver is never bundled in v1. |
| Minimised/unelevated app misses Raw Input when an elevated fullscreen game has focus | Unknown | High | T012 must prove background/minimised receipt; Phase 6 (T035/T036) re-proves it in the named game before acceptance. |
| Scope creep toward reference parity (blocking, games library, tester) | Medium | Medium | Non-scope list above; parity additions require a new plan. |

## Rollout and rollback

Rollout is personal use only: a locally built release binary on one machine, configuration and Presets as JSON in per-user app data, ViGEmBus installed separately by the user. There is no installer, migration, or public release in v1, so rollout is: pass Phase 6, build release (T040), copy the binary, keep a backup copy of the JSON data before adopting a new build.
Rollback: stop Emulation (pads unplug, neutral is sent), revert to the previous binary, and restore the backed-up JSON data if a format change is suspected. Trigger: any Phase 6 safety failure (stuck inputs, wrong pad routing) or a crash on start; ViGEmBus itself is untouched by rollback.

## Verification and definition of done

- Phase gates: each phase's exit criteria above must be met and recorded before the next phase starts.
- Phase 0 scaffold checks: detection/decisions recorded, gaps explicit; `settings.json` parses and its formatter IDs match extensions; `git check-ignore` shows `settings.json` not ignored and a scratch `.vscode/` path ignored; no `<placeholder>` text in `AGENTS.md`/`CLAUDE.md`; the shim carries no duplicated rules; only the trunk-based branching variant is present; Cargo gates reported as not run (no workspace yet).
- Phase 1 scaffold re-verification: `cargo fmt --all --check`, Clippy with warnings denied, `cargo test`, and build run against the created workspace; config discovery actually resolves; every command named in `AGENTS.md` and every CI `run:` step exists.
- Automated: `cargo test` for the core crate (T019, T027) must pass; the core must build without GPUI/Windows-only dependencies.
- Phase 5 manual checklist: assign keyboard + Preset per Slot; capture a key from the wrong keyboard is ignored; overlapping assignment is refused; Start plugs assigned pads only; editing while running is disabled; minimise game-ward and confirm input still routes; Stop and window-close each leave neutral, unplugged pads; missing-driver error appears with no partial start.
- Whole-plan done (v1): T035, T036, T037 pass in the named real game with pads visible in the Windows game-controllers panel, plus T038 and T039 pass, all recorded in `docs/acceptance/v1-evidence.md` with date, build, OS, keyboards, ViGEmBus version, and game version per scenario.
- Audit minimum per scenario: date, build identifier, Windows version, keyboard model/connection per Slot, ViGEmBus version, game title/version, steps, observed result, PASS/FAIL.

## Traceability

| Decision | Source | Tasks | Verified by |
|---|---|---|---|
| Operations scaffold before application code | [Progress](#progress) (2026-12-25, `init-scaffold` reference) | T001–T009 | Phase 0 exit; re-verified at T014 |
| GPUI frontend, version pinned | [ADR-0001](adr/0001-gpui-frontend-pinned-pre1.md) | T010, T014, T028 | Phase 1 exit; Phase 5 checklist |
| Windows-only, Xbox 360 via ViGEmBus, max 4, no Guide | [ADR-0002](adr/0002-windows-only-xbox360-vigem.md) | T011, T015, T021, T026 | Phase 3 exit; T035/T036 |
| Raw Input observer-only v1, blocking deferred | [ADR-0003](adr/0003-rawinput-observer-only-v1.md) | T012, T022 | Phase 1/3 exits; leak recorded at T035 |
| Both split modes via Input Assignment | [Glossary](../GLOSSARY.md) | T016, T024 | T027, T035, T036 |
| Overlap is a validation error; one key per Controller Function | [Glossary](../GLOSSARY.md) | T017, T030 | T019, T039 |
| No stuck inputs (neutral/clear on stop, unplug, removal) | [Glossary](../GLOSSARY.md) | T025, T026 | T027, T037 |
| JSON persistence, autosave | [Progress](#progress) (2026-12-25 design confirmation) | T018 | T019, T039 |
| Missing ViGEmBus fails cleanly, never bundled | [Progress](#progress) (2026-12-25 design confirmation) | T021, T033 | T038 |

## Progress

- 2026-12-25: Plan created in `draft` from the confirmed design (Q1–Q30 all accepted as recommended); glossary and ADR-0001–0003 already recorded. No implementation started — user instruction: do not implement yet. Acceptance game(s) remain `NEEDS CLARIFICATION` before Phase 6.
- 2026-12-25: Standardised and audit-checked against the `standardize-markdown-docs` plan standard (full tier); clarified exact paths/dependencies on T002, T004, T026–T031 (pre-renumbering IDs). No scope or design change.
- 2026-12-25: Amended per user request — inserted Phase 0 project scaffold as the first step once accepted, following the `init-scaffold` skill as reference (operations baseline only; no application code, layout, or framework choices). Existing phases shifted to 1–7 and tasks renumbered T001–T042 while still `draft` (IDs become stable only on `active`). Scaffold task dependencies made explicit points: CI provider confirmation (T002), Cocogitto only on explicit confirmation and no `LICENSE` without public intent (T003), Phase 1 re-verification of scaffold gates/commands/toolchain pin (T014). Detection at amendment time: git repo present on `main`, no remote, docs untracked, no Cargo project or baseline files yet, rustc/cargo 1.92.0 installed. No scaffold executed yet.
- 2026-12-25: Acceptance game selected by the user — 2XKO is the first target game to support and the Phase 6 acceptance test game. `NEEDS CLARIFICATION` marker removed from Dependencies and Phase 6 entry criteria.
- 2026-12-25: User deferred the Phase 0 micro-decisions to scaffold execution — CI provider (T002), Cocogitto install yes/no (T003), and license posture (T003). No design decision remains blocking plan approval; remaining facts to confirm later are two-keyboard availability and MSVC SDK + ViGEmBus on the development machine.
- 2026-12-25: Phase 0 executed on user go-ahead via the `init-scaffold` skill (T001–T009 complete). Step-0 detection (T001): git repo present on actual default branch `main` (preserved, never renamed; configured `init.defaultBranch` is `master` but the existing branch wins), no remote, clean tree at `b60bafe` (`docs: record v1 design decisions and implementation plan`) with `GLOSSARY.md` + `docs/` tracked; no baseline/editor/agent/license/toolchain/Cargo files existed; rustc/cargo 1.92.0 on `x86_64-pc-windows-msvc` with rustfmt and Clippy components installed; Cocogitto not installed. Decisions confirmed by the user at scaffold time (T002/T003): CI provider is **GitHub Actions**; **Cocogitto installation confirmed and completed** (`cargo install cocogitto`, disclosed before running; installed `cocogitto v7.0.0`, `cog 7.0.0` verified); license posture is **no `LICENSE`** (personal use, all-rights-reserved recorded as an explicit gap — add before any public release). Files added (T004–T009): `.gitignore` (Rust patterns incl. `/target/`, `Cargo.lock` stays tracked, `.vscode/*` ignored with `settings.json`/`extensions.json` exceptions), `.editorconfig` (LF, 2-space default, 4-space Rust), `.gitattributes` (the one EOL mechanism: `* text=auto eol=lf`), `.vscode/settings.json` + `.vscode/extensions.json` (format-on-save/paste via rust-analyzer), `rust-toolchain.toml` (stable, minimal profile, rustfmt+Clippy — recheck against pinned GPUI at T014), detection-filled `AGENTS.md` (trunk-based on `main`; Cargo gates listed as pending Phase 1 verification, not claimed verified) plus thin `CLAUDE.md` shim (`@AGENTS.md`), `.github/pull_request_template.md` adapted to the wired gates, and `.github/workflows/rust.yml` on `windows-latest` (`permissions: contents: read`, one toolchain route via `actions-rust-lang/setup-rust-toolchain@v2` honouring the pin with its built-in cache as the one cache mechanism, `actions/checkout@v7` — both majors verified from primary sources at scaffold time via the GitHub API: checkout v7.0.1, setup-rust-toolchain v2.0.2; exactly one Clippy warnings-denial mechanism: CLI `-- -D warnings`; steps mirror `cargo fmt --all --check`, Clippy, `cargo test`, `cargo build --release`). Phase 0 verification: `settings.json` parses with formatter ID matching `extensions.json`; `git check-ignore -v` shows `.vscode/settings.json` decided by the `!` negation (not ignored), a scratch `.vscode/` path ignored, and `target/` ignored; rust workflow YAML parses; no scaffold `<placeholder>`/`<VERIFY-MAJOR>` text remains; the shim carries no duplicated rules; only the trunk-based variant is present. Cargo gates **not run** — no workspace exists yet (by design; verification carried into T014/Phase 1 exit). Known gaps carried forward: no `LICENSE` (above), no git remote (CI cannot run until one exists), no `cog check` step in CI yet (wire/verify at T014 alongside the cargo gates), `.env.example` not created (deferred scope).
- 2026-12-25: Phase 1 executed on branch `feat/feasibility-spikes` (T010–T014 complete; Phase 1 exit criteria met). Workspace layout confirmed as proposed (root `Cargo.toml`, resolver 3, edition 2024; `crates/multikbd-core|windows|app`); `multikbd-core` starts as pure vocabulary placeholders for Phase 2, `multikbd-windows` lib is a stub with the spikes as examples, spike-only deps sit in `dev-dependencies` until Phase 3. Exact pins (crates.io, verified 2026-12-25): `gpui =0.3.0` **plus** `gpui_platform =0.3.0` (crates.io 0.3.0 is split — no `Application::new()`; the spike follows upstream's `gpui_platform::application()` hello-world idiom), `vigem-client =0.1.4` (CasualX pure-Rust client; `vigem 0.9.1` rejected as staler with no advantage), `windows =0.101.0`. `serde =1.0.228` / `serde_json =1.0.149` verified current but deferred to Phase 2 persistence (unused-dependency gate; re-add pinned when used). Toolchain: `rust-toolchain.toml` keeps floating `stable`; GPUI 0.3.0 requires rustc ≥1.101 (`slice_as_array` stable — 1.92 failed `E0658` in `gpui_util`), dev machine updated 1.92.0 → 1.101.0; recheck this minimum on toolchain/GPUI bumps. T010: GPUI window create/minimise/restore/close verified by automated lifecycle check, clean exit 0. T011: correction to the Phase 0/early-Phase-1 probe — the dev machine initially carried only the legacy 2016 `ScpVBus` 1.7.1.2 (`oem59.inf`/`scpvbus.inf` 9.11.9.337), **not** modern ViGEmBus, so `vigem-client` correctly reported `BusNotFound` (its device-interface GUID `96E42B22-…` matches upstream `BusShared.h`; the modern bus was simply absent). User installed **ViGEmBus 1.22.0**; spike then PASSed connect → plugin → `wait_ready` → user index 0 → neutral/sweep updates → unplug, exit 0. T012: message-only Raw Input sink distinguished the built-in ACPI keyboard (`DLLK09E1`) from the USB keyboard (`VID_25A7&PID_FA61&MI_00`) by device handle and received events while unfocused/background. Spike bug found and fixed: `RIDI_DEVICENAME` buffer sizing caused heap corruption (exit `0xC0000374`) — now slack-sized with explicit buffer-size argument, plus stdout flushing for redirected logs. T013 identity behaviour (USB keyboard, same-port then different-port replug): the device **handle changes on every replug, even same port** (`0x10041 → 0x4d00cb → 0x6701db`) and is runtime-only; the device **name is identical for same-port replug** but its instance segment is port-dependent (`#7&132563d5&…` → `#7&2576c1b2&…`), so the full name is not a cross-port physical identity; the built-in ACPI name is fully stable. **Best-effort identity key (for T023):** port-independent device-name prefix (through `VID_…&PID_…&MI_…` for USB HID; full name for ACPI) + `RID_DEVICE_INFO_KEYBOARD` tuple `(dwType, dwSubType, dwNumberOfFunctionKeys, dwNumberOfKeysTotal)`, with the full last-seen device name stored alongside; handle never persisted. Two identical-model keyboards remain ambiguous under this key — manual reassignment is the documented remedy (risk table). T014 gates run 2026-12-25: `cargo fmt --all --check` PASS; `cargo clippy --all-targets --all-features -- -D warnings` PASS; `cargo test` PASS (0 tests — expected before Phase 2); `cargo build --release` PASS (7m 25s). `AGENTS.md` and the PR template updated (pending-verification language removed; git remote `origin` exists and `main` is pushed). Deferred with reason: the `cog check` CI step — no verified fast Cocogitto install route was checked in this phase; the local `cog check` gate remains, gap carried forward. Note: during T012/T013 testing the user's USB peripherals briefly stopped responding until a Windows restart; PnP/HID reported all present devices OK throughout and no spike process remained — recorded as a transient session/USB state issue, not a spike side effect (Raw Input registration is per-process and observer-only).
- 2026-12-25: Phase 1 two-axis code review (Standards: 3 hard violations + 9 judgement calls; Spec: 0 High / 2 Medium / 6 Low) — fixes applied on `feat/feasibility-spikes`: editor/config discovery re-verified live (`.vscode/settings.json` parses, formatter ID matches `extensions.json`, scratch/`target/` ignored as intended, toolchain resolves rustc 1.101.0 in-repo). `cog check` is now disclosed in `AGENTS.md` as a local-only gate (CI step still deferred — no verified fast install route checked; gap carried, not silently dropped). T012 wording corrected everywhere: the message-only sink proves background/unfocused delivery; literal minimised-visible-window receipt is deferred to T031. GPUI's minimum rustc is now enforced fail-fast via `workspace.package.rust-version` (floating `stable` kept). T013 identity-key fallback defined generically: strip the parent-instance segment from the device name (covers names without an `MI_` segment and non-HID formats), and the built-in ACPI name is recorded as unchanged across all enumerations (it cannot be replugged). Code fixes: Raw Input spike now reads `RAWINPUTHEADER`/`RAWKEYBOARD` at their own sizes (the whole-`RAWINPUT` read overran the 40-byte keyboard payload by 8 bytes), retries `RIDI_DEVICENAME` once at the API-reported size, and quits Ctrl+C via `PostThreadMessageW(WM_QUIT)` to the captured main thread (the handler-thread `PostQuitMessage` targeted the wrong queue); ViGEm spike no longer double-counts a failed neutral update as a sweep failure and now asserts attached/detached state and user-index range; Glossary avoid-term "pad" replaced with Virtual Controller in spike/lib docs; version literals removed from living docs (manifests + this dated Progress remain the records); lib docs rewritten future-tense (Phase 2/3) and the Phase 2 placeholder structs removed; unused `windows` feature `Win32_Security` dropped (`Win32_Graphics_Gdi` was tried and restored — `RegisterClassW`/`WNDCLASSW` are gated behind it in windows 0.101), `Win32_System_Threading` added for the Ctrl+C fix. Accepted without change (throwaway spike code; Phase 3 defines its own types): the keyboard identity tuple and some size-variable names (J2/J3, partially renamed in `handle_input`).
- 2026-12-25: CI correction (runs #1–#3 all failed: #1/#2 ran on the Phase 0 tree with no workspace — "could not find Cargo.toml" — superseded once this branch merges; #3 on `feat/feasibility-spikes` failed in the clippy step with "requires rustc 1.101" because the CI image's stable lagged the 1.101 floor added during review fixes). Reviewer challenge resolved by derivation: the pinned GPUI crates declare no `rust-version`; their unconditional uses of newly stabilized std APIs set the floor — `slice_as_array` (stable 1.93.0) in `gpui_util` and `trim_prefix_suffix` (stable 1.100.0) in `gpui-macros`. Empirical: rustc 1.92.0 fails `E0658` (`slice_as_array`), 1.93.0 fails `E0658` (`trim_prefix_suffix` in `gpui-macros`), 1.100.0 builds all of GPUI — the derived floor is 1.100.0; 1.101 was the dev machine's latest stable, chosen not derived. Fix: `rust-toolchain.toml` pins channel `1.100.0` exactly (rustup auto-installs it for contributors and CI, removing the image-lag failure mode) and `workspace.package.rust-version` is `1.100` as the fail-fast guard; bump both together only after re-verifying GPUI builds. Also evaluated a third-party crate recommendation (2026-12-25): keep the proven `vigem-client` (T011); `vigem-rust` 0.2.2 is a plausible Phase 3 swap-test behind the platform trait seam only; vJoy (>4 controllers) and interception (kernel-level blocking) remain explicit non-scope per ADR-0002/ADR-0003. Post-fix ViGEm reruns: the sweep intermittently failed with `ERROR_NO_MORE_ITEMS` (Windows error 259) at iteration 1, ~15 µs after the preceding neutral update (back-to-back IOCTL submits with no pacing); instrumented logging pinned this down, and pacing the neutral→sweep gap at the loop cadence made consecutive full PASSes repeatable. The Phase 4 engine must still classify transient update errors (T033) rather than treating one as fatal.
