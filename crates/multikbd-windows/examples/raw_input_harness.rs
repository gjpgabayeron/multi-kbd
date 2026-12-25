//! `raw_input_harness` — Phase 3 exit harness for T022/T023.
//!
//! Combines the Raw Input device source (`DeviceKeyboardSource`)
//! with the ViGEmBus sink (`VigemSink`) end to end:
//!
//! - the first present keyboard is statically assigned to Slot 1
//!   (its held keys press `A` on controller 1),
//! - the second present keyboard is assigned to Slot 2 (`B` on
//!   controller 2),
//!
//! so the two keyboards are visibly distinguished in `joy.cpl`:
//! type on one keyboard and only its controller reacts. Every event
//! is printed with the keyboard's last-seen device name. Presence
//! events print live if a keyboard is unplugged/replugged during
//! the run (an identity-stable replug prints nothing — that is the
//! T013 behaviour working as designed). Dynamic reassignment on
//! hotplug is T032's job, not this harness's.
//!
//! Raw Input is observer-only (ADR-0003): keystrokes still reach the
//! focused application while this runs.
//!
//! # Usage
//! `cargo run -p multikbd-windows --example raw_input_harness -- [seconds]`
//!
//! Runs until the optional seconds budget expires (default 120),
//! an `Escape` key-down is seen, or Ctrl+C is pressed.
//!
//! # Exit status
//! `0` = PASS. `1` = FAIL: a source failure, or a plug failure
//! printed with its classified `PlatformError` and remediation hint
//! (the absent-driver evidence path from T021).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows::core::BOOL;

use multikbd_core::platform::{
    KeyboardEvent, KeyboardEventSource, PlatformError, VirtualControllerSink,
};
use multikbd_core::{ButtonSet, ControllerReport, Key, PhysicalKeyboardId, SlotId};
use multikbd_windows::device::DeviceKeyboardSource;
use multikbd_windows::vigem::VigemSink;

static QUIT: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn ctrl_handler(kind: u32) -> BOOL {
    match kind {
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT
        | CTRL_SHUTDOWN_EVENT => {
            QUIT.store(true, Ordering::Relaxed);
            BOOL(1)
        }
        _ => BOOL(0),
    }
}

fn flush_stdout() {
    let _ = std::io::stdout().flush();
}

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

fn describe(source: &DeviceKeyboardSource, event: &KeyboardEvent) -> String {
    let id = event.keyboard_id();
    let name = source.device_name(id).unwrap_or("<unknown device>");
    match event {
        KeyboardEvent::KeyboardAdded { .. } => format!("ADDED    {name}"),
        KeyboardEvent::KeyboardRemoved { .. } => format!("REMOVED  {name}"),
        KeyboardEvent::KeyDown { key, .. } => format!("KEY DOWN {key:?} on {name}"),
        KeyboardEvent::KeyUp { key, .. } => format!("KEY UP   {key:?} on {name}"),
    }
}

fn main() -> ExitCode {
    let budget_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(120);
    if let Err(error) = unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), true) } {
        eprintln!("warning: SetConsoleCtrlHandler failed: {error}");
    }

    let mut source = match DeviceKeyboardSource::new() {
        Ok(source) => source,
        Err(error) => {
            println!("[FAIL] create keyboard source: {error}");
            println!("RESULT: FAIL");
            return ExitCode::from(1);
        }
    };

    // Drain the construction-time announcements first.
    println!("keyboards present at startup:");
    loop {
        match source.poll_event() {
            Ok(Some(event)) => println!("  {}", describe(&source, &event)),
            Ok(None) => break,
            Err(error) => {
                println!("[FAIL] poll during startup drain: {error}");
                println!("RESULT: FAIL");
                return ExitCode::from(1);
            }
        }
    }

    let present = source.present_keyboards();
    if present.is_empty() {
        println!("  (none — plug a keyboard in; its arrival will be announced)");
    }

    // Static assignment: first two present keyboards drive Slots 1
    // and 2, A and B buttons respectively, so each keyboard is
    // distinguishable in joy.cpl by which control reacts.
    let assignments: Vec<(PhysicalKeyboardId, SlotId, ButtonSet)> = present
        .iter()
        .take(2)
        .enumerate()
        .map(|(index, keyboard_id)| {
            let button = if index == 0 {
                ButtonSet::A
            } else {
                ButtonSet::B
            };
            (keyboard_id.clone(), SlotId::ALL[index], button)
        })
        .collect();

    let mut sink = VigemSink::new();
    for (keyboard_id, slot, button) in &assignments {
        match sink.plug(*slot) {
            Ok(()) => println!(
                "assigned {slot:?} <- {} (button {:?}) — check joy.cpl",
                source
                    .device_name(keyboard_id)
                    .unwrap_or("<unknown device>"),
                if *button == ButtonSet::A { "A" } else { "B" }
            ),
            Err(error) => {
                println!("[FAIL] plug {slot:?}: {error}");
                println!("       hint: {}", remediation_hint(&error));
                println!("RESULT: FAIL");
                return ExitCode::from(1);
            }
        }
    }
    flush_stdout();

    let assignment_of: HashMap<PhysicalKeyboardId, (SlotId, ButtonSet)> = assignments
        .iter()
        .map(|(id, slot, button)| (id.clone(), (*slot, *button)))
        .collect();
    let mut held: HashMap<PhysicalKeyboardId, HashSet<Key>> = HashMap::new();
    let deadline = Instant::now() + Duration::from_secs(budget_secs);
    let mut failed = false;

    println!(
        "type on each keyboard — watch its controller in joy.cpl. \
         Esc or Ctrl+C quits (running up to {budget_secs}s)."
    );
    flush_stdout();

    while !QUIT.load(Ordering::Relaxed) && Instant::now() < deadline {
        let event = match source.poll_event() {
            Ok(Some(event)) => event,
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(error) => {
                println!("[FAIL] keyboard source: {error}");
                failed = true;
                break;
            }
        };
        println!("{}", describe(&source, &event));
        flush_stdout();

        let keyboard_id = event.keyboard_id().clone();
        match &event {
            KeyboardEvent::KeyboardRemoved { .. } => {
                held.remove(&keyboard_id);
            }
            KeyboardEvent::KeyDown { key, .. } => {
                held.entry(keyboard_id.clone()).or_default().insert(*key);
                if *key == Key::Escape {
                    QUIT.store(true, Ordering::Relaxed);
                }
            }
            KeyboardEvent::KeyUp { key, .. } => {
                if let Some(keys) = held.get_mut(&keyboard_id) {
                    keys.remove(key);
                }
            }
            KeyboardEvent::KeyboardAdded { .. } => {}
        }

        if let Some((slot, button)) = assignment_of.get(&keyboard_id) {
            let any_held = held.get(&keyboard_id).is_some_and(|keys| !keys.is_empty());
            let report = ControllerReport {
                buttons: if any_held { *button } else { ButtonSet::EMPTY },
                ..ControllerReport::NEUTRAL
            };
            if let Err(error) = sink.update(*slot, report) {
                println!("[FAIL] update {slot:?}: {error}");
                failed = true;
                break;
            }
        }
    }

    for (_, slot, _) in &assignments {
        let _ = sink.update(*slot, ControllerReport::NEUTRAL);
        let _ = sink.unplug(*slot);
    }

    if failed {
        println!("RESULT: FAIL");
        ExitCode::from(1)
    } else {
        println!("RESULT: PASS");
        ExitCode::SUCCESS
    }
}
