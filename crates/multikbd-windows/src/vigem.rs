//! ViGEmBus Virtual Controller sink (T021): the Windows adapter behind
//! the core's [`VirtualControllerSink`] seam.
//!
//! One `vigem-client` Xbox 360 wired target per Slot, all sharing a
//! single connection to the ViGEmBus bus. The connection is opened
//! lazily on the first `plug`, so constructing the sink never fails and
//! never touches the driver; a missing or incompatible driver is
//! reported from that first `plug` as the driver-shaped
//! [`PlatformError`] variants, with every Slot left unplugged — the
//! "no partial start" surface T033 builds on. Retrying a `plug` after
//! fixing the driver situation re-attempts the connection.
//!
//! The per-Slot lifecycle follows the trait contract exactly: a failed
//! `plug` rolls back any partial presentation and leaves the Slot
//! unplugged, a failed `unplug` leaves it plugged for a retry, and the
//! sink synthesises nothing on the way out (the engine sends neutral
//! first, T025). Reports are forwarded unmapped: the core's button bit
//! layout already follows XInput (see `ButtonSet` in the core), so
//! conversion is a field-by-field copy.
//!
//! Submits are paced per Slot (see [`MIN_SUBMIT_INTERVAL`]): the T011
//! spike found that back-to-back report submits to one target can be
//! rejected with `ERROR_NO_MORE_ITEMS` (Windows error 259) when sent
//! ~15 µs apart. Pacing makes that rare; when a submit still fails,
//! [`PlatformError::UpdateFailed`] carries the transient classification
//! the contract defines instead of hiding the failure.

use std::sync::Arc;
use std::time::{Duration, Instant};

use multikbd_core::ControllerReport;
use multikbd_core::model::SlotId;
use multikbd_core::platform::{PlatformError, VirtualControllerSink};
use vigem_client::{Client, Error as VigemError, TargetId, XButtons, XGamepad, Xbox360Wired};

/// Minimum spacing between two submits to the same Virtual Controller.
///
/// The T011 spike's neutral→sweep gap at the loop cadence (10 ms) made
/// full PASSes repeatable, so the adapter enforces that spacing rather
/// than trusting the caller not to submit back-to-back.
const MIN_SUBMIT_INTERVAL: Duration = Duration::from_millis(10);

/// `ERROR_NO_MORE_ITEMS`: the transient submit rejection observed in
/// the T011 spike for back-to-back submits (see the module docs). The
/// target is still there; the next report supersedes the dropped one.
const ERROR_NO_MORE_ITEMS: u32 = 259;

/// Presents one Virtual Controller per Slot through ViGEmBus.
///
/// A new sink has every Slot unplugged and has not contacted the driver
/// yet; see the module docs for when driver errors surface.
pub struct VigemSink {
    client: Option<Arc<Client>>,
    targets: [Option<Xbox360Wired<Arc<Client>>>; SlotId::COUNT],
    last_submit_at: [Option<Instant>; SlotId::COUNT],
}

impl VigemSink {
    /// A sink with every Slot unplugged and no driver connection yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: None,
            targets: [None, None, None, None],
            last_submit_at: [None, None, None, None],
        }
    }

    /// The shared bus client, connecting on first use.
    fn ensure_client(&mut self) -> Result<Arc<Client>, PlatformError> {
        if let Some(client) = &self.client {
            return Ok(Arc::clone(client));
        }
        let client = Client::connect().map_err(classify_connect_error)?;
        let client = Arc::new(client);
        self.client = Some(Arc::clone(&client));
        Ok(client)
    }

    /// Wait until submitting to this Slot respects the pacing interval.
    fn pace_submit(&self, index: usize) {
        let delay = pacing_delay(self.last_submit_at[index], Instant::now());
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
    }

    /// Stamp this Slot's last-submit time as now (after pacing).
    fn record_submit(&mut self, index: usize) {
        self.last_submit_at[index] = Some(Instant::now());
    }
}

impl Default for VigemSink {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualControllerSink for VigemSink {
    fn plug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        let Some(index) = slot_index(slot) else {
            return Err(PlatformError::PlugFailed {
                slot,
                message: "slot index out of range".to_owned(),
            });
        };
        if self.targets[index].is_some() {
            return Err(PlatformError::AlreadyPlugged { slot });
        }

        let client = self.ensure_client()?;
        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        target
            .plugin()
            .map_err(|error| classify_plug_error(slot, &error))?;
        if let Err(error) = target.wait_ready() {
            // Roll back the partial presentation: the contract promises
            // a failed plug leaves the Slot clean and retryable.
            let _ = target.unplug();
            return Err(classify_plug_error(slot, &error));
        }

        self.targets[index] = Some(target);
        // `wait_ready` was the last bus traffic for this target; pace
        // the first report from it like any other submit.
        self.record_submit(index);
        Ok(())
    }

    fn update(&mut self, slot: SlotId, report: ControllerReport) -> Result<(), PlatformError> {
        let Some(index) = slot_index(slot) else {
            return Err(PlatformError::NotPlugged { slot });
        };
        if self.targets[index].is_none() {
            return Err(PlatformError::NotPlugged { slot });
        }

        self.pace_submit(index);
        self.record_submit(index);
        let target = self.targets[index].as_mut().expect("checked above");
        target
            .update(&xgamepad_from_report(report))
            .map_err(|error| classify_update_error(slot, &error))
    }

    fn unplug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        let Some(index) = slot_index(slot) else {
            return Err(PlatformError::NotPlugged { slot });
        };
        if self.targets[index].is_none() {
            return Err(PlatformError::NotPlugged { slot });
        }

        self.pace_submit(index);
        let result = self.targets[index]
            .as_mut()
            .expect("checked above")
            .unplug();
        match result {
            Ok(()) => {
                self.targets[index] = None;
                self.last_submit_at[index] = None;
                Ok(())
            }
            // The bus already considers this target gone, which is the
            // end state unplug was asked for: drop the stale handle so
            // the Slot can plug again, instead of offering a retry
            // that can never succeed.
            Err(VigemError::NotPluggedIn) => {
                self.targets[index] = None;
                self.last_submit_at[index] = None;
                Ok(())
            }
            Err(error) => Err(classify_unplug_error(slot, &error)),
        }
    }
}

/// Zero-based array index for `slot`, or `None` outside `0..4`.
///
/// Identifiers deserialized from storage may be out of range (the core
/// validation rejects them); the adapter guards instead of panicking.
const fn slot_index(slot: SlotId) -> Option<usize> {
    let index = slot.index();
    if index < SlotId::COUNT {
        Some(index)
    } else {
        None
    }
}

/// How long to wait before submitting, given the previous submit time.
fn pacing_delay(last_submit_at: Option<Instant>, now: Instant) -> Duration {
    match last_submit_at {
        None => Duration::ZERO,
        Some(last) => MIN_SUBMIT_INTERVAL
            .checked_sub(now.checked_duration_since(last).unwrap_or_default())
            .unwrap_or_default(),
    }
}

/// Forward one core report to the bus unchanged.
///
/// Button bits already follow the XInput layout and the Guide bit is
/// never set by the core, so the raw value carries over directly.
fn xgamepad_from_report(report: ControllerReport) -> XGamepad {
    XGamepad {
        buttons: XButtons {
            raw: report.buttons.bits(),
        },
        left_trigger: report.left_trigger,
        right_trigger: report.right_trigger,
        thumb_lx: report.left_stick_x,
        thumb_ly: report.left_stick_y,
        thumb_rx: report.right_stick_x,
        thumb_ry: report.right_stick_y,
    }
}

/// Human-readable detail for a bus failure, without leaking the bus
/// client's error type across the seam.
fn describe(error: &VigemError) -> String {
    match error {
        VigemError::WinError(code) => format!("Windows error {code}"),
        other => format!("{other}"),
    }
}

/// The driver-shaped variant for a bus-level failure, if it is one.
///
/// Shared by connect and plug: either way the whole sink is unusable,
/// never just one Slot, so no partial start can be mistaken for success.
fn classify_driver_error(error: &VigemError) -> Option<PlatformError> {
    match error {
        VigemError::BusNotFound => Some(PlatformError::DriverMissing),
        VigemError::BusVersionMismatch => Some(PlatformError::DriverVersionMismatch),
        VigemError::BusAccessFailed(code) => Some(PlatformError::DriverAccessDenied {
            message: format!("Windows error {code}"),
        }),
        _ => None,
    }
}

/// Classify a `Client::connect` failure. Anything not recognised as a
/// specific driver state is still driver-shaped (the bus could not be
/// opened at all), with the detail preserved for the UI message.
fn classify_connect_error(error: VigemError) -> PlatformError {
    classify_driver_error(&error).unwrap_or_else(|| PlatformError::DriverAccessDenied {
        message: describe(&error),
    })
}

/// Classify a failure to present one Slot's Virtual Controller.
fn classify_plug_error(slot: SlotId, error: &VigemError) -> PlatformError {
    match error {
        VigemError::AlreadyConnected => PlatformError::AlreadyPlugged { slot },
        _ => classify_driver_error(error).unwrap_or_else(|| PlatformError::PlugFailed {
            slot,
            message: describe(error),
        }),
    }
}

/// Classify a failed report submit. Only the failures the T011 spike
/// observed to be spurious — the target not ready yet, or the
/// `ERROR_NO_MORE_ITEMS` pacing rejection — are transient; anything
/// else means the Virtual Controller is gone or unusable and the
/// caller should stop reporting to that Slot (recovery is unplug,
/// then plug again).
fn classify_update_error(slot: SlotId, error: &VigemError) -> PlatformError {
    PlatformError::UpdateFailed {
        slot,
        message: describe(error),
        transient: matches!(
            error,
            VigemError::TargetNotReady | VigemError::WinError(ERROR_NO_MORE_ITEMS)
        ),
    }
}

/// Classify a failed removal; the target stays plugged for a retry.
fn classify_unplug_error(slot: SlotId, error: &VigemError) -> PlatformError {
    PlatformError::UnplugFailed {
        slot,
        message: describe(error),
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::FromRawHandle;

    use multikbd_core::ButtonSet;

    use super::*;

    fn slot() -> SlotId {
        SlotId::ALL[1]
    }

    #[test]
    fn neutral_report_converts_to_a_neutral_gamepad() {
        assert_eq!(
            xgamepad_from_report(ControllerReport::NEUTRAL),
            XGamepad::default()
        );
    }

    #[test]
    fn report_fields_forward_unmapped_and_never_set_guide() {
        let report = ControllerReport {
            buttons: ButtonSet::A | ButtonSet::DPAD_UP | ButtonSet::RIGHT_SHOULDER,
            left_stick_x: ControllerReport::AXIS_MAX,
            left_stick_y: ControllerReport::AXIS_MIN,
            right_stick_x: ControllerReport::AXIS_MIN,
            right_stick_y: ControllerReport::AXIS_MAX,
            left_trigger: ControllerReport::TRIGGER_FULL_PRESS,
            right_trigger: 0,
        };

        let gamepad = xgamepad_from_report(report);

        assert_eq!(gamepad.buttons.raw, report.buttons.bits());
        // XInput Guide is 0x0400; the core has no such button, so the
        // forwarded bits must never carry it into a report.
        assert_eq!(gamepad.buttons.raw & XButtons::GUIDE, 0);
        assert_eq!(gamepad.left_trigger, 255);
        assert_eq!(gamepad.right_trigger, 0);
        assert_eq!(gamepad.thumb_lx, i16::MAX);
        assert_eq!(gamepad.thumb_ly, i16::MIN);
        assert_eq!(gamepad.thumb_rx, i16::MIN);
        assert_eq!(gamepad.thumb_ry, i16::MAX);
    }

    #[test]
    fn connect_errors_classify_by_driver_state() {
        assert_eq!(
            classify_connect_error(VigemError::BusNotFound),
            PlatformError::DriverMissing
        );
        assert_eq!(
            classify_connect_error(VigemError::BusVersionMismatch),
            PlatformError::DriverVersionMismatch
        );
        assert_eq!(
            classify_connect_error(VigemError::BusAccessFailed(5)),
            PlatformError::DriverAccessDenied {
                message: "Windows error 5".to_owned()
            }
        );
        // An unrecognised connect failure is still driver-shaped, with
        // its detail kept for the user-facing message.
        assert_eq!(
            classify_connect_error(VigemError::WinError(5)),
            PlatformError::DriverAccessDenied {
                message: "Windows error 5".to_owned()
            }
        );
    }

    #[test]
    fn plug_errors_classify_per_slot_unless_driver_shaped() {
        assert_eq!(
            classify_plug_error(slot(), &VigemError::AlreadyConnected),
            PlatformError::AlreadyPlugged { slot: slot() }
        );
        assert_eq!(
            classify_plug_error(slot(), &VigemError::BusNotFound),
            PlatformError::DriverMissing
        );
        assert_eq!(
            classify_plug_error(slot(), &VigemError::NoFreeSlot),
            PlatformError::PlugFailed {
                slot: slot(),
                message: "no free slot".to_owned()
            }
        );
        assert_eq!(
            classify_plug_error(slot(), &VigemError::WinError(31)),
            PlatformError::PlugFailed {
                slot: slot(),
                message: "Windows error 31".to_owned()
            }
        );
    }

    #[test]
    fn only_observed_spurious_submit_failures_are_transient() {
        for error in [
            VigemError::TargetNotReady,
            VigemError::WinError(ERROR_NO_MORE_ITEMS),
        ] {
            assert_eq!(
                classify_update_error(slot(), &error),
                PlatformError::UpdateFailed {
                    slot: slot(),
                    message: describe(&error),
                    transient: true,
                },
                "{error:?} must classify transient"
            );
        }
        for error in [
            VigemError::NotPluggedIn,
            VigemError::WinError(5),
            VigemError::WinError(1167),
        ] {
            assert_eq!(
                classify_update_error(slot(), &error),
                PlatformError::UpdateFailed {
                    slot: slot(),
                    message: describe(&error),
                    transient: false,
                },
                "{error:?} must classify permanent"
            );
        }
    }

    #[test]
    fn unplug_errors_classify_per_slot() {
        assert_eq!(
            classify_unplug_error(slot(), &VigemError::WinError(5)),
            PlatformError::UnplugFailed {
                slot: slot(),
                message: "Windows error 5".to_owned()
            }
        );
    }

    #[test]
    fn pacing_delay_respects_the_minimum_submit_interval() {
        let start = Instant::now();
        assert_eq!(pacing_delay(None, start), Duration::ZERO);
        assert_eq!(pacing_delay(Some(start), start), MIN_SUBMIT_INTERVAL);
        assert_eq!(
            pacing_delay(Some(start), start + MIN_SUBMIT_INTERVAL / 2),
            MIN_SUBMIT_INTERVAL / 2
        );
        assert_eq!(
            pacing_delay(Some(start), start + MIN_SUBMIT_INTERVAL),
            Duration::ZERO
        );
        assert_eq!(
            pacing_delay(Some(start), start + MIN_SUBMIT_INTERVAL * 2),
            Duration::ZERO
        );
    }

    #[test]
    fn fresh_sink_rejects_update_and_unplug_without_touching_the_driver() {
        // Construction is lazy (no bus connection), so these lifecycle
        // guards are deterministic even where ViGEmBus is absent.
        let mut sink = VigemSink::new();
        assert_eq!(
            sink.update(slot(), ControllerReport::NEUTRAL),
            Err(PlatformError::NotPlugged { slot: slot() })
        );
        assert_eq!(
            sink.unplug(slot()),
            Err(PlatformError::NotPlugged { slot: slot() })
        );
    }

    #[test]
    fn plugged_slot_rejects_a_second_plug() {
        // A stand-in target that is never submitted to the bus: its
        // serial number is 0, so the client library's own guards make
        // every operation (including drop) a no-op without bus traffic.
        // The sink's AlreadyPlugged guard must fire before any of that.
        let fake_client = Arc::new(unsafe { Client::from_raw_handle(std::ptr::null_mut()) });
        let mut sink = VigemSink::new();
        sink.targets[slot().index()] =
            Some(Xbox360Wired::new(fake_client, TargetId::XBOX360_WIRED));

        assert_eq!(
            sink.plug(slot()),
            Err(PlatformError::AlreadyPlugged { slot: slot() })
        );
    }

    #[test]
    fn plug_is_live_or_classified_and_always_leaves_a_clean_slot() {
        // Environment-adaptive: on a machine with ViGEmBus this plugs a
        // real Virtual Controller; without one it must surface the
        // classified driver error instead. Either way the Slot's final
        // state is asserted, never assumed.
        let mut sink = VigemSink::new();
        match sink.plug(slot()) {
            Ok(()) => {
                assert!(sink.targets[slot().index()].is_some());
                assert_eq!(
                    sink.plug(slot()),
                    Err(PlatformError::AlreadyPlugged { slot: slot() })
                );
                sink.update(
                    slot(),
                    ControllerReport {
                        buttons: ButtonSet::A,
                        ..ControllerReport::NEUTRAL
                    },
                )
                .expect("live update");
                sink.update(slot(), ControllerReport::NEUTRAL)
                    .expect("live neutral update");
                sink.unplug(slot()).expect("live unplug");
                assert!(sink.targets[slot().index()].is_none());
                assert_eq!(
                    sink.unplug(slot()),
                    Err(PlatformError::NotPlugged { slot: slot() })
                );
            }
            Err(error) => {
                assert!(
                    matches!(
                        error,
                        PlatformError::DriverMissing
                            | PlatformError::DriverVersionMismatch
                            | PlatformError::DriverAccessDenied { .. }
                            | PlatformError::PlugFailed { .. }
                    ),
                    "plug failure must be classified, got {error:?}"
                );
                assert!(sink.targets[slot().index()].is_none());
                assert_eq!(
                    sink.update(slot(), ControllerReport::NEUTRAL),
                    Err(PlatformError::NotPlugged { slot: slot() })
                );
            }
        }
    }
}
