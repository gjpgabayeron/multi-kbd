//! MultiKbd domain core.
//!
//! Pure Rust: no GPUI, no Windows-only dependencies. Phase 2 defines
//! the domain vocabulary ([`controller`], [`model`]), its validation
//! rules ([`validation`]), and JSON persistence ([`persistence`]).
//! Phase 3 adds the platform seam ([`platform`], T020): keyboard
//! events and the Virtual Controller sink the Windows adapters
//! implement and the Phase 4 Emulation engine consumes.

#![deny(missing_docs)]

/// Controller Functions and virtual report state (T015).
pub mod controller;
/// The Emulation engine: event routing and Virtual Controller
/// lifecycle (T024–T026).
pub mod engine;
/// Slot, Preset, and Input Assignment models (T016).
pub mod model;
/// JSON persistence in per-user app data (T018).
pub mod persistence;
/// Platform seam: keyboard events, event source, Virtual Controller
/// sink, and classified platform errors (T020).
pub mod platform;
/// Overlap and structural validation (T017).
pub mod validation;

pub use controller::{ButtonSet, ControllerFunction, ControllerReport, ControllerState};
pub use engine::{EmulationEngine, EngineError};
pub use model::{
    Configuration, InputAssignment, Key, PhysicalKeyboardId, Preset, PresetBinding, PresetId, Slot,
    SlotId,
};
pub use persistence::{ConfigStore, PersistenceError};
pub use platform::{KeyboardEvent, KeyboardEventSource, PlatformError, VirtualControllerSink};
pub use validation::ValidationError;
