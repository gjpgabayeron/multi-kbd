//! MultiKbd domain core.
//!
//! Pure Rust: no GPUI, no Windows-only dependencies. Phase 2 defines
//! the domain vocabulary ([`controller`], [`model`]), its validation
//! rules ([`validation`]), and JSON persistence ([`persistence`]).
//! Platform traits arrive in Phase 3 (T020) and the Emulation engine in
//! Phase 4, both behind the traits defined here.

#![deny(missing_docs)]

/// Controller Functions and virtual report state (T015).
pub mod controller;
/// Slot, Preset, and Input Assignment models (T016).
pub mod model;
/// JSON persistence in per-user app data (T018).
pub mod persistence;
/// Overlap and structural validation (T017).
pub mod validation;

pub use controller::{ButtonSet, ControllerFunction, ControllerReport, ControllerState};
pub use model::{
    Configuration, InputAssignment, Key, PhysicalKeyboardId, Preset, PresetBinding, PresetId, Slot,
    SlotId,
};
pub use persistence::{ConfigStore, PersistenceError};
pub use validation::ValidationError;
