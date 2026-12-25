//! `vigem_sink_harness` — T021 manual harness for `VigemSink`.
//!
//! Drives the sink only through the core's `VirtualControllerSink`
//! trait, the way the engine (T025+/T032) will: lifecycle guards,
//! two plugged Slots, back-to-back submits with no caller-side sleep
//! (the adapter's pacing must absorb them), neutral before unplug.
//!
//! Run it, then open the Windows game-controllers panel (`joy.cpl`):
//! two Xbox 360 controllers appear while it runs; controller 1 shows
//! the sweep (A held, stick deflected, left trigger) and controller 2
//! stays neutral. Pressing keys changes nothing — this harness never
//! touches a real keyboard.
//!
//! # Exit status
//! `0` = PASS. `1` = FAIL, including the absent-driver case: the
//! classified `PlatformError` is printed with a remediation hint,
//! which is the T021 evidence path for machines without ViGEmBus.

use std::process::ExitCode;
use std::time::Duration;

use multikbd_core::platform::{PlatformError, VirtualControllerSink};
use multikbd_core::{ButtonSet, ControllerReport, SlotId};
use multikbd_windows::vigem::VigemSink;

fn remediation_hint(error: &PlatformError) -> &'static str {
    match error {
        PlatformError::DriverMissing => {
            "install the ViGEmBus driver (https://vigem.org), then run again"
        }
        PlatformError::DriverVersionMismatch => {
            "update or reinstall the ViGEmBus driver to a supported version, then run again"
        }
        PlatformError::DriverAccessDenied { .. } => {
            "the driver is present but could not be opened; try again elevated, or reinstall ViGEmBus"
        }
        _ => "see the error above",
    }
}

struct Harness {
    failures: u32,
}

impl Harness {
    fn check(&mut self, label: &str, ok: bool) {
        if ok {
            println!("[PASS] {label}");
        } else {
            println!("[FAIL] {label}");
            self.failures += 1;
        }
    }

    /// A lifecycle call against an unplugged Slot must be `NotPlugged`.
    fn expect_not_plugged(&mut self, label: &str, result: Result<(), PlatformError>, slot: SlotId) {
        let ok = matches!(result, Err(PlatformError::NotPlugged { slot: s }) if s == slot);
        self.check(label, ok);
    }

    fn expect_ok(&mut self, label: &str, result: Result<(), PlatformError>) {
        match &result {
            Ok(()) => self.check(label, true),
            Err(error) => {
                println!("       got: {error} — {}", remediation_hint(error));
                self.check(label, false);
            }
        }
    }
}

fn main() -> ExitCode {
    let slot0 = SlotId::ALL[0];
    let slot1 = SlotId::ALL[1];
    let slot2 = SlotId::ALL[2];
    let mut harness = Harness { failures: 0 };

    // Through the trait object, exactly as the engine will hold it.
    let mut sink: Box<dyn VirtualControllerSink> = Box::new(VigemSink::new());

    // Guards before anything is plugged (no driver contact yet).
    harness.expect_not_plugged(
        "update before plug -> NotPlugged",
        sink.update(slot0, ControllerReport::NEUTRAL),
        slot0,
    );
    harness.expect_not_plugged(
        "unplug before plug -> NotPlugged",
        sink.unplug(slot0),
        slot0,
    );

    // Plug two Slots; a second plug of the same Slot is rejected.
    // A driver-shaped error here exits with the classified error (the
    // no-ViGEmBus evidence path) rather than a bare failure.
    for slot in [slot0, slot1] {
        match sink.plug(slot) {
            Ok(()) => harness.check(&format!("plug {slot:?}"), true),
            Err(error) => {
                println!("[FAIL] plug {slot:?}: {error}");
                println!("       hint: {}", remediation_hint(&error));
                println!("RESULT: FAIL");
                return ExitCode::from(1);
            }
        }
    }
    harness.check(
        "re-plug plugged slot -> AlreadyPlugged",
        matches!(
            sink.plug(slot0),
            Err(PlatformError::AlreadyPlugged { slot: s }) if s == slot0
        ),
    );
    harness.expect_not_plugged(
        "update still-unplugged slot -> NotPlugged",
        sink.update(slot2, ControllerReport::NEUTRAL),
        slot2,
    );

    // Visible-window pause so both pads can be found in joy.cpl.
    println!("two controllers plugged — check joy.cpl now (holding 2s)…");
    std::thread::sleep(Duration::from_secs(2));

    // Distinct report on slot 0 (A + stick right/forward + LT), neutral
    // on slot 1, then 20 back-to-back updates with NO caller sleep:
    // the adapter's submit pacing must make every one succeed.
    let held = ControllerReport {
        buttons: ButtonSet::A,
        left_stick_x: ControllerReport::AXIS_MAX,
        left_stick_y: ControllerReport::AXIS_MAX,
        left_trigger: ControllerReport::TRIGGER_FULL_PRESS,
        ..ControllerReport::NEUTRAL
    };
    harness.expect_ok("update slot 0 (held report)", sink.update(slot0, held));
    harness.expect_ok(
        "update slot 1 (neutral)",
        sink.update(slot1, ControllerReport::NEUTRAL),
    );
    let mut paced_ok = true;
    for _ in 0..20 {
        paced_ok &= sink.update(slot0, held).is_ok();
    }
    harness.check(
        "20 back-to-back updates accepted (adapter pacing)",
        paced_ok,
    );
    std::thread::sleep(Duration::from_secs(1));

    // Neutral first, then unplug (the engine's stop order, T025).
    harness.expect_ok(
        "neutral update slot 0 before unplug",
        sink.update(slot0, ControllerReport::NEUTRAL),
    );
    harness.expect_ok("unplug slot 0", sink.unplug(slot0));
    harness.expect_ok("unplug slot 1", sink.unplug(slot1));
    harness.expect_not_plugged(
        "update after unplug -> NotPlugged",
        sink.update(slot0, ControllerReport::NEUTRAL),
        slot0,
    );

    if harness.failures == 0 {
        println!("RESULT: PASS");
        ExitCode::SUCCESS
    } else {
        println!("RESULT: FAIL ({} check(s) failed)", harness.failures);
        ExitCode::FAILURE
    }
}
