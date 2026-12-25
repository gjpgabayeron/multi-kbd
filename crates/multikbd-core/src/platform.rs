//! Platform seam: the traits and event types between the pure domain
//! core and the Windows adapters.
//!
//! The Emulation engine (Phase 4) and the app wiring (Phase 5) consume
//! only these types. The Windows crate implements them in two layers:
//! Raw Input enumeration and its event stream (T022) run inside that
//! crate, and the device-identity mapping with add/remove
//! notifications built on top of them (T023) is what implements
//! [`KeyboardEventSource`]; the ViGEmBus sink implements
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
///   lists the identities of the currently present Physical
///   Keyboards, one entry per distinct identity. Identities are
///   best-effort (T013): two identical-model Physical Keyboards can
///   share one identity and then appear as a single entry — the
///   documented ambiguity whose remedy is manual reassignment. Order
///   is adapter-defined and not significant; callers that need an
///   order (Slot order) impose their own.
/// - Polling returns pending events in the order they occurred, and
///   presence events are emitted exactly when the present set changes.
///   Keyboards already present when the source is created are
///   announced with a `KeyboardAdded` each, so the stream is
///   self-contained; applying one for an identity the caller already
///   seeded from the snapshot is idempotent. The snapshot may run
///   ahead of the polled stream (events queued but not yet polled), so
///   callers seed from the snapshot and then apply the stream rather
///   than diffing the two.
/// - Key events are emitted only for keyboards present when the key
///   moved: after a removal, no key event for that identity arrives
///   until it is added again.
/// - A failure to enumerate or pump input is reported as
///   [`PlatformError::SourceFailed`] from polling, never disguised as
///   "no keyboards" or "no events".
///
/// Note the observer-only posture (ADR-0003): sourcing events here
/// never blocks keystrokes from also reaching the focused app.
pub trait KeyboardEventSource {
    /// The identities of the Physical Keyboards present right now, one
    /// entry per distinct identity (see the trait docs on the
    /// identical-model ambiguity).
    fn present_keyboards(&self) -> Vec<PhysicalKeyboardId>;

    /// The next pending event, in occurrence order, or `None` when no
    /// event is pending. Never blocks. A pump/enumeration failure is
    /// [`PlatformError::SourceFailed`], distinct from `Ok(None)`.
    fn poll_event(&mut self) -> Result<Option<KeyboardEvent>, PlatformError>;
}

/// Sink presenting one Virtual Controller per Slot.
///
/// The engine owns the plug lifecycle (which Slots are assigned, in
/// what order — T026) and the neutral-report safety rules; the sink
/// only forwards. A new sink starts with every Slot unplugged. The
/// contract, in terms a caller must keep:
///
/// - [`plug`](VirtualControllerSink::plug) presents the Slot's Virtual
///   Controller; plugging a Slot that is already plugged in is
///   [`PlatformError::AlreadyPlugged`]. A failed plug leaves the Slot
///   not plugged in — the adapter rolls back any partial presentation
///   before returning the error — so the caller may assume the Slot is
///   clean and that retrying is safe (T026/T033 rollback relies on
///   this; no `is_plugged` query is needed).
/// - [`update`](VirtualControllerSink::update) forwards one report to
///   a plugged-in Virtual Controller; updating one that is not plugged
///   in is [`PlatformError::NotPlugged`], and any failure leaves the
///   plugged state unchanged. [`UpdateFailed`](PlatformError::UpdateFailed)
///   carries the adapter's classification: `transient: true` means the
///   submit likely failed spuriously (the T011 pacing finding —
///   back-to-back submits can be rejected) and the Virtual Controller
///   is still there; the adapter paces its submits to make this rare,
///   and the caller decides the response (reports are complete state,
///   so the next update supersedes a dropped one; a transient failure
///   must not be treated as fatal or as an unplug, T033).
///   `transient: false` means the Virtual Controller is gone or
///   unusable and the caller should stop reporting to that Slot.
///   The Slot nevertheless remains plugged in until it is
///   unplugged, so recovery is unplug (a failed unplug may be
///   retried) and then plug again.
/// - [`unplug`](VirtualControllerSink::unplug) removes the Virtual
///   Controller; unplugging one that is not plugged in is
///   [`PlatformError::NotPlugged`]. The sink synthesises nothing on
///   the way out: callers send
///   [`ControllerReport::NEUTRAL`] first (the engine does, T025). A
///   failed unplug leaves the Virtual Controller plugged in, so the
///   caller may retry the unplug.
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
/// not start partially (T033). [`SourceFailed`](PlatformError::SourceFailed)
/// likewise carries no Slot: the keyboard event source could not
/// enumerate or pump input. The per-Slot variants describe one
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
    /// Forwarding a report failed, classified by `transient`: see
    /// [`VirtualControllerSink`].
    UpdateFailed {
        /// The Slot whose Virtual Controller rejected the report.
        slot: SlotId,
        /// Human-readable detail from the adapter.
        message: String,
        /// `true` when the failure is likely spurious and the Virtual
        /// Controller is still plugged in (the next update supersedes
        /// the dropped report); `false` when it is gone or unusable.
        transient: bool,
    },
    /// Removing the Virtual Controller failed; it remains plugged in
    /// and the unplug may be retried.
    UnplugFailed {
        /// The Slot that could not be unplugged.
        slot: SlotId,
        /// Human-readable detail from the adapter.
        message: String,
    },
    /// The keyboard event source could not enumerate or pump input.
    SourceFailed {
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
            Self::UpdateFailed { slot, message, .. } => {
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
            Self::SourceFailed { message } => {
                write!(f, "the keyboard event source failed: {message}")
            }
        }
    }
}

impl std::error::Error for PlatformError {}
