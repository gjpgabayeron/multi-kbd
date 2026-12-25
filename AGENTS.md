# MultiKbd — agent instructions

## Project & stack

- MultiKbd v1: a Windows-only Rust application turning one or more Physical Keyboards into up to four virtual Xbox 360 controllers via ViGEmBus, for local multiplayer in controller-supported games. Frontend is GPUI (pre-1.0, exact version pinned in `crates/multikbd-app/Cargo.toml`; the crates.io split also needs `gpui_platform` at the same pin).
- Governing records: `docs/implementation-plan.md` (phases, tasks, gates), `GLOSSARY.md` (domain terms — use them exactly), `docs/adr/` (ADR-0001 GPUI pinned, ADR-0002 Windows/Xbox 360/ViGEmBus, ADR-0003 Raw Input observer-only). Do not silently diverge from these; amend the record first.
- Crate layout (confirmed at T014, 2026-12-25): `crates/multikbd-core/` (pure Rust domain, no GPUI/Windows deps), `crates/multikbd-windows/` (Raw Input + ViGEmBus), `crates/multikbd-app/` (GPUI binary).
- Version sources of truth: `rust-toolchain.toml` (exact toolchain pin, derived — see its comment), the crate `Cargo.toml` files / `Cargo.lock`. Name the file, do not restate version literals that will drift. GPUI's minimum rustc is derived and recorded in the plan Progress (T014) and enforced fail-fast via `workspace.package.rust-version` in the root `Cargo.toml` — recheck that minimum when the toolchain or GPUI version moves.
- Personal-use project: no `LICENSE` (all rights reserved — recorded gap, revisit before any public release). Remote `origin` is `github.com/gjpgabayeron/multi-kbd`; development is trunk-based on `main`.

## Commands

The workspace exists (Phase 1, T014). These gates were run and passed on 2026-12-25 (`cargo test` runs 0 tests until Phase 2 adds the core suite); claim them only after actually running them:

```bash
cargo fmt --all --check                                   # format check (CI form)
cargo clippy --all-targets --all-features -- -D warnings  # lint, warnings denied
cargo test                                                # tests (core crate first)
cargo build --release                                     # release build
cog check                                                 # Conventional Commits check
```

CI (`.github/workflows/rust.yml`, GitHub Actions on `windows-latest`) mirrors the cargo commands above. `cog check` is a local-only gate for now: it is not wired into CI (no verified fast install route checked yet; the deferral is recorded in the plan Progress). If a command here and the workflow ever disagree, fix the doc — CI must mirror locally verified commands.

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

- Verify in order: format check → lint → tests → build (all four run and passing since the Phase 1 workspace landed at T014).
- "Done" for v1 means the acceptance gates in the plan passed in the named game (2XKO) with dated evidence — not merely that code was written.
- Hand off with: files changed, gates run with results, anything not run or pre-existing, and — when not committing — one suggested commit title matching Conventional Commits (e.g. `chore: initial project setup`).
