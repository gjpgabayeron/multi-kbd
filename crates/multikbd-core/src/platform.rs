//! Platform seam: the traits and event types between the pure domain
//! core and the Windows adapters.
//!
//! The Emulation engine (Phase 4) and the app wiring (Phase 5) consume
//! only these types. The Windows crate implements them: Raw Input
//! enumeration and its event stream behind [`KeyboardEventSource`]
//! (T022), device-identity mapping and add/remove notifications on top
//! of it (T023), and the ViGEmBus sink behind
//! [`VirtualControllerSink`] (T021). Tests substitute fakes at the same
//! seam (T027), so no Windows type — no device handle, no driver error
//! code — ever crosses it. Platform failures arrive classified as
//! [`PlatformError`] so the UI can explain them in plain language
//! (T033).

use std::fmt;

use crate::controller::ControllerReport;
use crate::model::{Key, PhysicalKeyboardId, SlotId};

/// One thing a Physical Keyboard did, identified by its best-effort
/// identity ([`PhysicalKeyboardId`]).
///
/// Key events are per-key press/release transitions. Adapters do not
/// filter hardware auto-repeat: a held key may produce repeated
/// [`KeyDown`](KeyboardEvent::KeyDown) events, so consumers treat a
/// press of an already-held key as harmless (the engine's held-key
/// state is idempotent, as is [`ControllerState`](crate::ControllerState)).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeyboardEvent {
    /// A Physical Keyboard is now present. (T023 add notification.)
    KeyboardAdded {
        /// The Physical Keyboard that appeared.
        keyboard_id: PhysicalKeyboardId,
    },
    /// A Physical Keyboard is no longer present. (T023 remove
    /// notification.) Consumers must forget any keys still held from
    /// this keyboard — no key-up will arrive for them — and no further
    /// key events for it follow until it is added again; the engine's
    /// stuck-input safety (T025) relies on this ordering.
    KeyboardRemoved {
        /// The Physical Keyboard that disappeared.
        keyboard_id: PhysicalKeyboardId,
    },
    /// A key went down on a Physical Keyboard.
    KeyDown {
        /// The Physical Keyboard the key belongs to.
        keyboard_id: PhysicalKeyboardId,
        /// The key that went down.
        key: Key,
    },
    /// A key went up on a Physical Keyboard.
    KeyUp {
        /// The Physical Keyboard the key belongs to.
        keyboard_id: PhysicalKeyboardId,
        /// The key that went up.
        key: Key,
    },
}

impl KeyboardEvent {
    /// The Physical Keyboard this event belongs to.
    #[must_use]
    pub fn keyboard_id(&self) -> &PhysicalKeyboardId {
        match self {
            Self::KeyboardAdded { keyboard_id }
            | Self::KeyboardRemoved { keyboard_id }
            | Self::KeyDown { keyboard_id, .. }
            | Self::KeyUp { keyboard_id, .. } => keyboard_id,
        }
    }

    /// The key involved, for key events; `None` for presence events.
    /// Capture flows (T030) match on this to ignore presence changes.
    #[must_use]
    pub const fn key(&self) -> Option<Key> {
        match self {
            Self::KeyDown { key, .. } | Self::KeyUp { key, .. } => Some(*key),
            Self::KeyboardAdded { .. } | Self::KeyboardRemoved { .. } => None,
        }
    }
}

/// Source of Physical Keyboard presence and key events.
///
/// A pull seam: callers drain events with
/// [`poll_event`](KeyboardEventSource::poll_event) whenever they run
/// (the app wiring does this from its event loop, T032; engine tests
/// feed a fake, T027). Implementations are non-blocking — polling must
/// never wait for input.
///
/// Contract every adapter keeps:
///
/// - [`present_keyboards`](KeyboardEventSource::present_keyboards)
///   lists each currently present Physical Keyboard exactly once.
///   Order is adapter-defined and not significant; callers that need
///   an order (Slot order) impose their own.
/// - Polling returns pending events in the order they occurred, and
///   presence events are emitted exactly when the present set changes.
/// - Key events are emitted only for keyboards present when the key
///   moved: after a removal, no key event for that identity arrives
///   until it is added again.
///
/// Note the observer-only posture (ADR-0003): sourcing events here
/// never blocks keystrokes from also reaching the focused app.
pub trait KeyboardEventSource {
    /// Every Physical Keyboard present right now, each exactly once.
    fn present_keyboards(&self) -> Vec<PhysicalKeyboardId>;

    /// The next pending event, in occurrence order, or `None` when no
    /// event is pending. Never blocks.
    fn poll_event(&mut self) -> Option<KeyboardEvent>;
}

/// Sink presenting one Virtual Controller per Slot.
///
/// The engine owns the plug lifecycle (which Slots are assigned, in
/// what order — T026) and the neutral-report safety rules; the sink
/// only forwards. The contract, in terms a caller must keep:
///
/// - [`plug`](VirtualControllerSink::plug) presents the Slot's Virtual
///   Controller; plugging a Slot that is already plugged in is
///   [`PlatformError::AlreadyPlugged`].
/// - [`update`](VirtualControllerSink::update) forwards one report to
///   a plugged-in Virtual Controller; updating one that is not plugged
///   in is [`PlatformError::NotPlugged`]. An
///   [`UpdateFailed`](PlatformError::UpdateFailed) may be transient —
///   a single failed submit does not mean the Virtual Controller is
///   gone — so callers classify it rather than treating it as fatal
///   (see T011/T033).
/// - [`unplug`](VirtualControllerSink::unplug) removes the Virtual
///   Controller; unplugging one that is not plugged in is
///   [`PlatformError::NotPlugged`]. The sink synthesises nothing on
///   the way out: callers send
///   [`ControllerReport::NEUTRAL`] first (the engine does, T025).
pub trait VirtualControllerSink {
    /// Present the Virtual Controller for `slot`.
    fn plug(&mut self, slot: SlotId) -> Result<(), PlatformError>;

    /// Forward `report` to the Virtual Controller for `slot`.
    fn update(&mut self, slot: SlotId, report: ControllerReport) -> Result<(), PlatformError>;

    /// Remove the Virtual Controller for `slot`.
    fn unplug(&mut self, slot: SlotId) -> Result<(), PlatformError>;
}

/// Why a platform operation failed, classified for the caller.
///
/// Driver-shaped variants ([`DriverMissing`](PlatformError::DriverMissing),
/// [`DriverVersionMismatch`](PlatformError::DriverVersionMismatch),
/// [`DriverAccessDenied`](PlatformError::DriverAccessDenied)) describe
/// the ViGEmBus bus itself and carry no Slot: the whole sink is
/// unusable until the driver situation is fixed, and Emulation must
/// not start partially (T033). The per-Slot variants describe one
/// Virtual Controller's lifecycle or reporting failure and carry the
/// adapter's human-readable detail in `message` — never a raw
/// platform error type, which stays inside the Windows adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// ViGEmBus is not installed on this machine.
    DriverMissing,
    /// ViGEmBus is installed, but its version is incompatible with
    /// this build.
    DriverVersionMismatch,
    /// ViGEmBus is present but access was denied (for example, the app
    /// needs elevation, or the install is damaged).
    DriverAccessDenied {
        /// Human-readable detail from the adapter.
        message: String,
    },
    /// The Slot's Virtual Controller is already plugged in.
    AlreadyPlugged {
        /// The Slot that is already plugged in.
        slot: SlotId,
    },
    /// The Slot has no Virtual Controller plugged in to operate on.
    NotPlugged {
        /// The Slot with nothing plugged in.
        slot: SlotId,
    },
    /// Presenting the Virtual Controller failed for a reason other
    /// than the driver-state variants above.
    PlugFailed {
        /// The Slot that could not be plugged in.
        slot: SlotId,
        /// Human-readable detail from the adapter.
        message: String,
    },
    /// Forwarding a report failed. Possibly transient: see
    /// [`VirtualControllerSink`].
    UpdateFailed {
        /// The Slot whose Virtual Controller rejected the report.
        slot: SlotId,
        /// Human-readable detail from the adapter.
        message: String,
    },
    /// Removing the Virtual Controller failed.
    UnplugFailed {
        /// The Slot that could not be unplugged.
        slot: SlotId,
        /// Human-readable detail from the adapter.
        message: String,
    },
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DriverMissing => write!(f, "the ViGEmBus driver was not found"),
            Self::DriverVersionMismatch => {
                write!(f, "the installed ViGEmBus driver version is not supported")
            }
            Self::DriverAccessDenied { message } => {
                write!(f, "access to the ViGEmBus driver was denied: {message}")
            }
            Self::AlreadyPlugged { slot } => {
                write!(f, "{slot} already has a Virtual Controller plugged in")
            }
            Self::NotPlugged { slot } => {
                write!(f, "{slot} has no Virtual Controller plugged in")
            }
            Self::PlugFailed { slot, message } => {
                write!(
                    f,
                    "failed to plug in the Virtual Controller for {slot}: {message}"
                )
            }
            Self::UpdateFailed { slot, message } => {
                write!(
                    f,
                    "failed to update the Virtual Controller for {slot}: {message}"
                )
            }
            Self::UnplugFailed { slot, message } => {
                write!(
                    f,
                    "failed to unplug the Virtual Controller for {slot}: {message}"
                )
            }
        }
    }
}

impl std::error::Error for PlatformError {}
