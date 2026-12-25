# GPUI frontend, pinned despite pre-1.0 status

We will build the frontend with GPUI (Rust) and pin an exact version, accepting breaking-change churn, because a native Rust/GPUI stack matches the all-Rust backend and performance goals better than a web or alternative Rust UI toolkit.

## Considered Options

- Tauri + React: the route taken by an existing modern KeyboardSplitterXbox reimplementation; rejected in favour of a single-language Rust UI.
- egui / iced: rejected; GPUI was the stated preference despite its pre-1.0 maturity.

## Consequences

GPUI upgrades are deliberate events, not automatic: an upgrade may be a migration task, and v1 must not float on latest.
