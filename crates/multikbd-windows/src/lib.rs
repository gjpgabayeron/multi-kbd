//! Windows platform adapters for MultiKbd.
//!
//! Behind the platform traits defined in `multikbd-core` (Phase 3):
//! the ViGEmBus Virtual Controller sink ([`vigem`], T021) is implemented
//! here; Raw Input keyboard enumeration/events (T022) and the
//! device-identity mapping (T023) follow. Windows-only by design
//! (ADR-0002).

#![deny(missing_docs)]

/// ViGEmBus Virtual Controller sink (T021).
#[cfg(windows)]
pub mod vigem;
