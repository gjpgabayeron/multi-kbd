//! The Emulation engine (Phase 4): routes keyboard events through
//! Input Assignments and Presets into per-Slot report state, and owns
//! the Virtual Controller lifecycle behind the platform seam
//! ([`VirtualControllerSink`]).
//!
//! The engine is pure domain code: it consumes [`KeyboardEvent`]s and
//! drives any [`VirtualControllerSink`], so tests substitute fakes at
//! exactly the seam the Windows adapters and the GPUI app wiring
//! (T032) use. It never touches GPUI or Windows types.
//!
//! Routing (T024): a key event is matched against every Slot whose
//! Input Assignment names the event's Physical Keyboard; that Slot's
//! Preset maps the key to a Controller Function, which is pressed or
//! released in the Slot's held state. Validation (T017, re-run at
//! [`start`](EmulationEngine::start)) guarantees a key on one Physical
//! Keyboard drives at most one Slot, which is what makes splitting one
//! keyboard across Slots safe alongside the two-keyboard mode.
//!
//! Stuck-input safety (T025): a removed Physical Keyboard's held keys
//! can never produce key-ups, so [`KeyboardRemoved`] clears every Slot
//! fed by that keyboard and forwards the resulting neutral report;
//! [`stop`](EmulationEngine::stop) likewise sends neutral before every
//! unplug. Reports are complete state, and the engine only forwards a
//! report when it differs from the last one the sink accepted, so
//! hardware auto-repeat produces no redundant submits while a dropped
//! transient submit is retried a bounded number of times within the
//! same push. On the removal path — where no further event from the
//! removed keyboard will ever retry it — exhausted retries mark the
//! Slot failed and surface the error, so the caller can stop (whose
//! unplug removes the stuck Virtual Controller) instead of leaving
//! held input displayed silently.
//!
//! Lifecycle (T026): [`start`](EmulationEngine::start) plugs exactly
//! the assigned Slots (an Input Assignment with a Physical Keyboard
//! picked), in Slot order, and sends each a neutral report — an
//! assigned-but-absent keyboard therefore stays plugged in and
//! neutral. Unassigned Slots get no Virtual Controller. A failed
//! start unplugs whatever it already plugged, so Emulation never
//! starts partially (the no-partial-start surface T033 consumes).

use std::fmt;

use crate::controller::{ControllerReport, ControllerState};
use crate::model::{Configuration, PhysicalKeyboardId, SlotId};
use crate::platform::{KeyboardEvent, PlatformError, VirtualControllerSink};
use crate::validation::{self, ValidationError};

/// Why an engine operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The configuration handed to the engine is not valid; nothing
    /// was plugged in or routed.
    Validation(ValidationError),
    /// A platform operation failed, classified exactly as the sink
    /// reported it.
    Platform(PlatformError),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(error) => write!(f, "invalid configuration: {error}"),
            Self::Platform(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<ValidationError> for EngineError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

impl From<PlatformError> for EngineError {
    fn from(error: PlatformError) -> Self {
        Self::Platform(error)
    }
}

/// Zero-based array index for `slot`, or `None` outside `0..4`
/// (identifiers deserialized from storage may be out of range; the
/// validation the engine re-runs at start rejects those, and this
/// guard keeps every accessor panic-free regardless).
const fn slot_index(slot: SlotId) -> Option<usize> {
    let index = slot.index();
    if index < SlotId::COUNT {
        Some(index)
    } else {
        None
    }
}

/// Total submit attempts for one forwarded report, transient failures
/// included. Reports are complete state, so re-submitting the same
/// report is idempotent; the bound keeps a persistently transient
/// sink from turning one event into a hang.
const MAX_TRANSIENT_ATTEMPTS: usize = 3;

/// What forwarding one Slot's current report came to.
enum PushOutcome {
    /// The sink accepted the report, or nothing needed sending (the
    /// report was already accepted, or the Slot is unplugged/failed).
    Sent,
    /// Transient failures exhausted the bounded retries without an
    /// acceptance; `last_sent` is unchanged, so a later push retries.
    TransientDropped(PlatformError),
}

/// The Emulation engine: keyboard-event routing plus the Virtual
/// Controller lifecycle for one sink.
///
/// Constructing the engine touches nothing: no validation, no
/// plugging, no driver contact. Call [`start`](Self::start) to plug
/// the assigned Slots, feed events with
/// [`handle_event`](Self::handle_event) while running, and
/// [`stop`](Self::stop) to return every Virtual Controller to
/// neutral and unplug it. The configuration is frozen while running —
/// [`set_configuration`](Self::set_configuration) applies only
/// between runs (the app additionally disables editing in the UI,
/// T031). The caller must stop the engine before dropping it; the
/// sink's own drop behaviour is otherwise the last word.
pub struct EmulationEngine<S> {
    configuration: Configuration,
    sink: S,
    states: [ControllerState; SlotId::COUNT],
    /// The last report each Slot's sink accepted; `None` when nothing
    /// has been accepted yet (freshly plugged, or the last submit
    /// failed), which is what makes the next push retry instead of
    /// deduplicating against a report that never arrived.
    last_sent: [Option<ControllerReport>; SlotId::COUNT],
    plugged: [bool; SlotId::COUNT],
    /// Slots whose Virtual Controller is gone or unusable (a
    /// non-transient update failure): the engine stops reporting to
    /// them and surfaces the failure once; a stop/start cycle is the
    /// recovery.
    failed: [bool; SlotId::COUNT],
    running: bool,
}

impl<S: VirtualControllerSink> EmulationEngine<S> {
    /// A stopped engine over `configuration`, driving `sink`.
    pub fn new(configuration: Configuration, sink: S) -> Self {
        Self {
            configuration,
            sink,
            states: [ControllerState::new(); SlotId::COUNT],
            last_sent: [None; SlotId::COUNT],
            plugged: [false; SlotId::COUNT],
            failed: [false; SlotId::COUNT],
            running: false,
        }
    }

    /// The configuration this engine routes with.
    #[must_use]
    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    /// Replace the configuration. Applies only while stopped: while
    /// running the configuration is frozen, the call is refused
    /// (`false`), and routing continues unchanged. Held state is
    /// cleared either way it applies, since routing history belongs
    /// to the old configuration.
    pub fn set_configuration(&mut self, configuration: Configuration) -> bool {
        if self.running {
            return false;
        }
        self.configuration = configuration;
        self.states = [ControllerState::new(); SlotId::COUNT];
        self.last_sent = [None; SlotId::COUNT];
        self.failed = [false; SlotId::COUNT];
        true
    }

    /// The sink this engine drives.
    #[must_use]
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// The sink this engine drives, mutably (for adapters that need
    /// configuration between runs).
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    /// Whether Emulation is running (started successfully and not
    /// yet stopped).
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Whether `slot` currently has a Virtual Controller plugged in,
    /// as far as the engine knows: true from a successful plug until
    /// a successful unplug, including for a failed Slot awaiting
    /// cleanup.
    #[must_use]
    pub fn is_plugged(&self, slot: SlotId) -> bool {
        slot_index(slot).is_some_and(|index| self.plugged[index])
    }

    /// The report `slot` would send right now, aggregated from its
    /// held keys. Neutral for a Slot with nothing held (and for an
    /// out-of-range identifier).
    #[must_use]
    pub fn report(&self, slot: SlotId) -> ControllerReport {
        match slot_index(slot) {
            Some(index) => self.states[index].report(),
            None => ControllerReport::NEUTRAL,
        }
    }

    /// Start Emulation: validate the configuration, then plug every
    /// assigned Slot in Slot order and send each a neutral report.
    ///
    /// Starting when already running is a no-op. On any failure —
    /// invalid configuration or a plug/neutral-submit error — every
    /// Slot this start plugged is unplugged again (in reverse order)
    /// and the engine stays stopped, so a failed start presents no
    /// Virtual Controllers at all. A rollback unplug that itself
    /// fails leaves that Slot marked plugged for a later
    /// [`stop`](Self::stop) retry, without masking the original
    /// error.
    pub fn start(&mut self) -> Result<(), EngineError> {
        if self.running {
            return Ok(());
        }
        validation::validate_configuration(&self.configuration)?;
        self.states = [ControllerState::new(); SlotId::COUNT];

        // A previous failed stop may have left a Slot plugged whose
        // assignment the (stopped-only) configuration change has since
        // removed. Unplug such leftovers first — an unassigned Slot
        // must get no Virtual Controller — and fail the start if even
        // the cleanup cannot present a clean slate; `stop` remains
        // the retry path for those.
        for slot in SlotId::ALL {
            let index = slot_index(slot).expect("SlotId::ALL is in range");
            if self.plugged[index] && !self.is_assigned(slot) {
                self.sink.unplug(slot).map_err(EngineError::Platform)?;
                self.plugged[index] = false;
                self.last_sent[index] = None;
                self.failed[index] = false;
            }
        }

        let mut plugged_now: Vec<SlotId> = Vec::new();
        for slot in SlotId::ALL {
            if !self.is_assigned(slot) {
                continue;
            }
            let index = slot_index(slot).expect("SlotId::ALL is in range");
            if !self.plugged[index] {
                if let Err(error) = self.sink.plug(slot) {
                    self.rollback(&plugged_now);
                    return Err(EngineError::Platform(error));
                }
                self.plugged[index] = true;
            }
            self.last_sent[index] = None;
            self.failed[index] = false;
            // A freshly plugged Virtual Controller is sent neutral
            // explicitly: an assigned-but-absent keyboard then reads
            // neutral everywhere, and `last_sent` records the truth
            // the dedupe in `push_report` relies on. A transient
            // failure here is not fatal even after the bounded retries
            // inside `push_report` (a freshly plugged controller reads
            // neutral by default and `last_sent` stays `None`, so the
            // next push retries); a non-transient one fails the start
            // with full rollback.
            match self.push_report(slot) {
                Ok(PushOutcome::Sent | PushOutcome::TransientDropped(_)) => plugged_now.push(slot),
                Err(error) => {
                    plugged_now.push(slot);
                    self.rollback(&plugged_now);
                    return Err(error);
                }
            }
        }
        self.running = true;
        Ok(())
    }

    /// Stop Emulation: for every plugged Slot, in reverse Slot
    /// order, send neutral and then unplug; clear all held state.
    ///
    /// Neutral is best-effort before the unplug: a transient neutral
    /// failure is not surfaced, because the unplug that follows
    /// removes the Virtual Controller outright — and if that unplug
    /// then fails, its error is surfaced and the Slot stays marked
    /// plugged, so calling `stop` again retries the cleanup. A Slot
    /// already known-failed skips the neutral submit and goes
    /// straight to unplug. Stopping when not running is a no-op
    /// unless a previous failed stop or start rollback left a Slot
    /// plugged, in which case those are cleaned up.
    pub fn stop(&mut self) -> Result<(), EngineError> {
        self.running = false;
        let mut first_error: Option<PlatformError> = None;

        for slot in SlotId::ALL.iter().rev() {
            let index = slot_index(*slot).expect("SlotId::ALL is in range");
            if !self.plugged[index] {
                continue;
            }
            if !self.failed[index] {
                match self.sink.update(*slot, ControllerReport::NEUTRAL) {
                    Ok(()) => self.last_sent[index] = Some(ControllerReport::NEUTRAL),
                    Err(PlatformError::UpdateFailed {
                        transient: true, ..
                    }) => {}
                    Err(error) => {
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            match self.sink.unplug(*slot) {
                Ok(()) => {
                    self.plugged[index] = false;
                    self.last_sent[index] = None;
                    self.failed[index] = false;
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }

        self.states = [ControllerState::new(); SlotId::COUNT];
        match first_error {
            Some(error) => Err(EngineError::Platform(error)),
            None => Ok(()),
        }
    }

    /// Apply one keyboard event to the routing state and forward any
    /// resulting reports.
    ///
    /// Outside a run (before a successful start, after stop) events
    /// are ignored: no keyboard input reaches any Virtual Controller
    /// while Emulation is not active. Presence events change no held
    /// state on arrival — a (re-)added keyboard starts from neutral —
    /// while a removal clears every Slot fed by that keyboard and
    /// forwards neutral to each (T025).
    ///
    /// Returns the first non-transient platform failure encountered
    /// (the affected Slot is then marked failed and receives no
    /// further reports; other Slots keep routing). Transient update
    /// failures are retried a bounded number of times within the same
    /// push (reports are complete state, so re-submitting is safe);
    /// if still dropped on a key path they are swallowed and the next
    /// event retries the current report, while on the removal path an
    /// exhausted transient marks the Slot failed and is surfaced —
    /// no further event from a removed keyboard can retry it.
    pub fn handle_event(&mut self, event: &KeyboardEvent) -> Result<(), EngineError> {
        if !self.running {
            return Ok(());
        }
        match event {
            KeyboardEvent::KeyboardAdded { .. } => Ok(()),
            KeyboardEvent::KeyboardRemoved { keyboard_id } => {
                self.handle_keyboard_removed(keyboard_id)
            }
            KeyboardEvent::KeyDown { keyboard_id, key } => self.route_key(keyboard_id, *key, true),
            KeyboardEvent::KeyUp { keyboard_id, key } => self.route_key(keyboard_id, *key, false),
        }
    }

    /// Whether `slot` has an Input Assignment with a Physical
    /// Keyboard picked — the T026 condition for getting a Virtual
    /// Controller at all. (An assigned Empty Preset still plugs; it
    /// simply routes no keys.)
    fn is_assigned(&self, slot: SlotId) -> bool {
        self.configuration
            .slot(slot)
            .is_some_and(|slot| slot.assigned_keyboard().is_some())
    }

    /// Unplug the given Slots in reverse order, best effort: the
    /// original error that triggered the rollback is the one the
    /// caller sees, so secondary failures only affect the plugged
    /// bookkeeping (a Slot whose unplug failed stays marked plugged
    /// for a later `stop` retry).
    fn rollback(&mut self, plugged_now: &[SlotId]) {
        for slot in plugged_now.iter().rev() {
            let index = slot_index(*slot).expect("SlotId::ALL is in range");
            if !self.plugged[index] {
                continue;
            }
            if self.sink.unplug(*slot).is_ok() {
                self.plugged[index] = false;
                self.last_sent[index] = None;
                self.failed[index] = false;
            }
        }
    }

    /// Forward `slot`'s current report if it differs from the last
    /// report the sink accepted. Transient failures are retried
    /// immediately, up to [`MAX_TRANSIENT_ATTEMPTS`] total attempts,
    /// because no later event is guaranteed to target this Slot
    /// again (after a removal, provably none will for a while). If
    /// every attempt is transiently dropped, `last_sent` is left
    /// untouched so a later push retries, and the caller decides
    /// what exhaustion means for its path (see `handle_event`). Any
    /// other failure marks the Slot failed and is returned.
    fn push_report(&mut self, slot: SlotId) -> Result<PushOutcome, EngineError> {
        let index = slot_index(slot).expect("SlotId::ALL is in range");
        if !self.plugged[index] || self.failed[index] {
            return Ok(PushOutcome::Sent);
        }
        let report = self.states[index].report();
        if self.last_sent[index] == Some(report) {
            return Ok(PushOutcome::Sent);
        }
        let mut attempts = 0;
        loop {
            attempts += 1;
            match self.sink.update(slot, report) {
                Ok(()) => {
                    self.last_sent[index] = Some(report);
                    return Ok(PushOutcome::Sent);
                }
                Err(error) => {
                    let transient = matches!(
                        error,
                        PlatformError::UpdateFailed {
                            transient: true,
                            ..
                        }
                    );
                    if transient && attempts < MAX_TRANSIENT_ATTEMPTS {
                        continue;
                    }
                    if transient {
                        return Ok(PushOutcome::TransientDropped(error));
                    }
                    self.failed[index] = true;
                    return Err(EngineError::Platform(error));
                }
            }
        }
    }

    /// Press/release `key` events from `keyboard_id` in every Slot
    /// assigned that keyboard whose Preset binds the key. Validation
    /// guarantees at most one such Slot per key; the loop keeps the
    /// engine correct even for a configuration it was never started
    /// against fairly.
    fn route_key(
        &mut self,
        keyboard_id: &PhysicalKeyboardId,
        key: crate::model::Key,
        pressed: bool,
    ) -> Result<(), EngineError> {
        let mut targets: Vec<(SlotId, crate::controller::ControllerFunction)> = Vec::new();
        for slot in SlotId::ALL {
            let Some(assignment) = self.configuration.assignment(slot) else {
                continue;
            };
            if assignment.keyboard_id.as_ref() != Some(keyboard_id) {
                continue;
            }
            let Some(preset) = self.configuration.preset(&assignment.preset_id) else {
                continue;
            };
            if let Some(function) = preset.function_for_key(key) {
                targets.push((slot, function));
            }
        }

        let mut first_error: Option<EngineError> = None;
        for (slot, function) in targets {
            let index = slot_index(slot).expect("SlotId::ALL is in range");
            if pressed {
                self.states[index].press(function);
            } else {
                self.states[index].release(function);
            }
            if let Err(error) = self.push_report(slot)
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Forget every key still held from a removed keyboard: its
    /// Slots' held functions can never see their key-ups, so each
    /// affected Slot is cleared and its (now neutral) report
    /// forwarded. Slots fed by other keyboards are untouched.
    fn handle_keyboard_removed(
        &mut self,
        keyboard_id: &PhysicalKeyboardId,
    ) -> Result<(), EngineError> {
        let mut first_error: Option<EngineError> = None;
        for slot in SlotId::ALL {
            let assigned = self
                .configuration
                .slot(slot)
                .and_then(|slot| slot.assigned_keyboard());
            if assigned != Some(keyboard_id) {
                continue;
            }
            let index = slot_index(slot).expect("SlotId::ALL is in range");
            self.states[index].clear();
            match self.push_report(slot) {
                Ok(PushOutcome::Sent) => {}
                Ok(PushOutcome::TransientDropped(error)) => {
                    // The neutral report could not be delivered even
                    // after bounded retries, and no further event from
                    // the removed keyboard will retry it: the Virtual
                    // Controller may still be showing held input.
                    // Mark the Slot failed (stopping further reports)
                    // and surface the error so the caller can stop —
                    // the unplug in `stop` removes the stuck controller.
                    self.failed[index] = true;
                    if first_error.is_none() {
                        first_error = Some(EngineError::Platform(error));
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}
