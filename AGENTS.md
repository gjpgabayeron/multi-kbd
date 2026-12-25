# MultiKbd — agent instructions

## Project & stack

- MultiKbd v1: a Windows-only Rust application turning one or more Physical Keyboards into up to four virtual Xbox 360 controllers via ViGEmBus, for local multiplayer in controller-supported games. Frontend is GPUI (pre-1.0, exact version pinned in Phase 1).
- Governing records: `docs/implementation-plan.md` (phases, tasks, gates), `GLOSSARY.md` (domain terms — use them exactly), `docs/adr/` (ADR-0001 GPUI pinned, ADR-0002 Windows/Xbox 360/ViGEmBus, ADR-0003 Raw Input observer-only). Do not silently diverge from these; amend the record first.
- Proposed crate layout (unconfirmed until T014 in the plan): `crates/multikbd-core/` (pure Rust domain, no GPUI/Windows deps), `crates/multikbd-windows/` (Raw Input + ViGEmBus), `crates/multikbd-app/` (GPUI binary).
- Version sources of truth: `rust-toolchain.toml` (stable pin), `Cargo.toml`/`Cargo.lock` once the Phase 1 workspace exists. Name the file, do not restate version literals that will drift.
- Personal-use project: no `LICENSE` (all rights reserved — recorded gap, revisit before any public release). No git remote yet.

## Commands

No Cargo workspace exists yet (Phase 0 scaffold only). The commands below are the planned gates from `docs/implementation-plan.md`; they are **pending Phase 1 verification** (T014) and must not be claimed as run or passing until the workspace exists and they have actually run:

```bash
cargo fmt --all --check                                   # format check (CI form)
cargo clippy --all-targets --all-features -- -D warnings  # lint, warnings denied
cargo test                                                # tests (core crate first)
cargo build --release                                     # release build
cog check                                                 # Conventional Commits check
```

CI (`.github/workflows/rust.yml`, GitHub Actions on `windows-latest`) mirrors the cargo commands above. If a command here and the workflow ever disagree, fix the doc — CI must mirror locally verified commands.

## Working rules

- Preserve existing patterns and deliberate tool choices; smallest change that meets the request. Do not reformat or refactor unrelated code.
- Work phase by phase per `docs/implementation-plan.md`: a phase's exit criteria must be met and recorded before the next phase starts. Non-scope items (kernel blocking driver, tray/hotkey, games library, macros/turbo/chords, installer, code signing) require their own future plan — do not build them here.
- No new dependencies without disclosing and getting approval first; GPUI stays in the app crate only, and its version is pinned exactly.
- Never weaken a gate (lint rule, strict flag, hook, CI check) to make it pass. Report pre-existing failures as findings instead.
- The domain core (`multikbd-core`) must build with no GPUI or Windows-only dependencies; platform access goes behind the core's traits.

## Code style & formatting

- `.editorconfig` and rustfmt are the style authority; run `cargo fmt --all` rather than hand-adjusting style. Format-on-save/paste is configured in `.vscode/settings.json` (rust-analyzer/rustfmt) for VS Code-family editors.
- One EOL mechanism: `.gitattributes` (`* text=auto eol=lf`). Do not also set `core.autocrlf`.

## Git & branching

- Development is trunk-based: short-lived branches off `main` (the actual default branch) named with a lowercase-kebab description, e.g. `feat/slot-picker`, `fix/stuck-input`, `chore/scaffold`, `docs/evidence`, `refactor/engine-routing`.
- Merge by PR once the commands above and CI pass; update the branch with `main` first; squash merge into a single commit; delete the branch after merging. PR titles follow Conventional Commits (the local commit-message gate is Cocogitto, `cog check`).
- Solo exception: the maintainer may commit directly to `main` for small, low-risk changes, gates run first.
- Stage specific files only — never `git add -A` blindly. `Cargo.lock` is tracked for this application workspace; lockfiles change only through Cargo, never by hand.

## Agent behaviour & ask-before

- Run the relevant commands above before claiming work is done; report any command you did not run. Never bypass hooks (e.g. `--no-verify`).
- Commit only when explicitly instructed in the conversation; push never without an explicit instruction. (An instruction given in the current conversation overrides this file.)
- Ask before: installing packages/tooling, overwriting or changing tool/CI config, anything touching secrets or `.env*` files, editing lockfiles by hand, changing toolchain pins, and destructive git operations (amend, force-push, deleting branches, reset).
- Never rename or delete branches as a side effect of unrelated work.

## Verification & handoff

- Verify in order: format check → lint → tests → build (Phase 0: Cargo gates reported as not run — no workspace yet; verification lands at T014).
- "Done" for v1 means the acceptance gates in the plan passed in the named game (2XKO) with dated evidence — not merely that code was written.
- Hand off with: files changed, gates run with results, anything not run or pre-existing, and — when not committing — one suggested commit title matching Conventional Commits (e.g. `chore: initial project setup`).
