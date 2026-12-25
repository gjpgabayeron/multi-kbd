//! Windows platform adapters for MultiKbd.
//!
//! Behind the platform traits defined in `multikbd-core` (Phase 3):
//! the ViGEmBus Virtual Controller sink ([`vigem`], T021), the Raw
//! Input enumeration/event stream ([`raw_input`], T022), and the
//! device-identity mapping that implements the
//! `KeyboardEventSource` seam ([`device`], T023). Windows-only by
//! design (ADR-0002).

#![deny(missing_docs)]

/// Device-identity mapping over Raw Input (T023).
#[cfg(windows)]
pub mod device;
/// Raw Input enumeration and per-device key event stream (T022).
#[cfg(windows)]
pub mod raw_input;
/// ViGEmBus Virtual Controller sink (T021).
#[cfg(windows)]
pub mod vigem;
