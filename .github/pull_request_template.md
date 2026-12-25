## Summary

<!-- What changed and why, in 1-3 sentences. -->

## Changes

-

## Branching

- [ ] Short-lived branch off `main`, named e.g. `feat/slot-picker` (prefix matches commit type) — or a small direct-to-`main` change by the maintainer
- [ ] Title follows Conventional Commits (`cog check` passes)

## Verification

- [ ] `cargo fmt --all --check` passes
- [ ] `cargo clippy --all-targets --all-features -- -D warnings` passes
- [ ] `cargo test` passes
- [ ] `cargo build --release` passes
- [ ] CI (`.github/workflows/rust.yml`) is green
