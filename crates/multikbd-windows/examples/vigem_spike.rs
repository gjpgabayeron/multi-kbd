//! T011 spike: prove one virtual Xbox 360 controller can plug in,
//! accept updates, and unplug through ViGEmBus from Rust.
//!
//! Client evaluation (2026-12-25, crates.io):
//! - `vigem-client = "=0.1.4"` (CasualX/vigem-client, 2022-08-01): a pure
//!   Rust ViGEmBus client implementing the same bus protocol as the C SDK,
//!   with typed errors (`BusNotFound`, `BusVersionMismatch`,
//!   `BusAccessFailed`, `WinError`, ...) that the Phase 3 error
//!   classification (T021/T033) needs. No C DLL to bundle — right for a
//!   personal-use binary that never bundles the driver itself.
//! - `vigem = "0.9.1"` (2020): the older alternative; rejected as staler
//!   with no compensating advantage.
//!
//! The known risk is age: `vigem-client` is verified here against the
//! installed ViGEmBus on the dev machine. A `BusVersionMismatch` at
//! runtime is the classified failure mode, not a panic. (The dev machine
//! initially carried only the legacy 2016 `ScpVBus` driver that SCP-era
//! tools bound to — the modern bus was installed to unblock this spike.)
//!
//! Manual verification while this runs (~6 s): the Virtual Controller
//! appears in the Windows game-controllers panel (`joy.cpl`), the buttons/sticks/
//! triggers animate, and the Device Disconnect sound plays on unplug.
//! Exit code 0 means every stage PASSed.

use std::cell::Cell;
use std::time::{Duration, Instant};

use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

fn classify(error: &vigem_client::Error) -> String {
    use vigem_client::Error;
    match error {
        Error::BusNotFound => {
            "ViGEmBus driver not found — install ViGEmBus (https://vigem.org/) and retry"
                .to_string()
        }
        Error::BusVersionMismatch => {
            "ViGEmBus version mismatch — update ViGEmBus to a release this build supports"
                .to_string()
        }
        Error::BusAccessFailed(code) => format!(
            "ViGEmBus access failed (code {code}) — try running elevated, or reinstall ViGEmBus"
        ),
        Error::WinError(code) => format!("Windows error {code}"),
        other => format!("{other}"),
    }
}

fn main() {
    let failures = Cell::new(0);
    let check = |stage: &str, result: &Result<(), vigem_client::Error>| match result {
        Ok(()) => println!("[PASS] {stage}"),
        Err(error) => {
            failures.set(failures.get() + 1);
            println!("[FAIL] {stage}: {} ({})", classify(error), error);
        }
    };

    println!("T011 ViGEm spike — connecting to ViGEmBus…");
    let client = match Client::connect() {
        Ok(client) => {
            println!("[PASS] connect");
            client
        }
        Err(error) => {
            println!("[FAIL] connect: {} ({})", classify(&error), error);
            std::process::exit(1);
        }
    };

    let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);

    let plugged = target.plugin();
    check(
        "plugin (Virtual Controller appears; play Device Connect sound)",
        &plugged,
    );
    if failures.get() > 0 {
        std::process::exit(1);
    }
    if target.is_attached() {
        println!("[PASS] attached after plugin");
    } else {
        failures.set(failures.get() + 1);
        println!("[FAIL] attached after plugin");
    }

    let ready = target.wait_ready();
    check("wait_ready", &ready);
    if failures.get() > 0 {
        let _ = target.unplug();
        std::process::exit(1);
    }

    match target.get_user_index() {
        Ok(index) if index <= 3 => println!("[PASS] user_index = {index} (in 0..=3)"),
        Ok(index) => {
            failures.set(failures.get() + 1);
            println!("[FAIL] user_index = {index} (out of range 0..=3)");
        }
        Err(error) => {
            failures.set(failures.get() + 1);
            println!("[FAIL] user_index: {} ({})", classify(&error), error);
        }
    }

    // ~5 s of updates at 100 Hz: neutral first, then a slow circle on the
    // left stick, right stick mirrored, triggers breathing, and the A
    // button held for the middle stretch. Every update is checked and a
    // single failure stops the sweep so the output stays readable. The
    // sweep is only checked if its loop actually ran: if the neutral
    // update failed, that failure is already counted and must not be
    // counted again as a sweep failure.
    let neutral = XGamepad::default();
    let neutral_result = target.update(&neutral);
    check("update (neutral)", &neutral_result);
    // Pace the first back-to-back submit: two IOCTLs with no gap between
    // them intermittently fail with ERROR_NO_MORE_ITEMS (259) in the
    // client (observed at sweep iteration 1, ~15 µs after neutral).
    std::thread::sleep(Duration::from_millis(10));

    let start = Instant::now();
    let sweep = Duration::from_secs(5);
    let mut sweep_result: Option<Result<(), vigem_client::Error>> = None;
    let mut iteration: u32 = 0;
    while neutral_result.is_ok() && start.elapsed() < sweep {
        iteration += 1;
        let t = start.elapsed().as_secs_f32();
        let angle = t * std::f32::consts::TAU / 4.0; // one revolution per 4 s
        let lx = (angle.cos() * 30_000.0) as i16;
        let ly = (angle.sin() * 30_000.0) as i16;
        let trigger = ((t.sin() * 0.5 + 0.5) * 255.0) as u8;
        let held =
            start.elapsed() > Duration::from_secs(1) && start.elapsed() < Duration::from_secs(3);
        let state = XGamepad {
            buttons: if held {
                XButtons!(A)
            } else {
                XButtons { raw: 0 }
            },
            left_trigger: trigger,
            right_trigger: 255 - trigger,
            thumb_lx: lx,
            thumb_ly: ly,
            thumb_rx: -lx,
            thumb_ry: -ly,
        };
        let result = target.update(&state);
        let failed = result.is_err();
        if failed {
            println!(
                "[sweep] update failed at iteration {iteration}, elapsed {:?}, held={held}: {:?}",
                start.elapsed(),
                result
            );
        }
        sweep_result = Some(result);
        std::thread::sleep(Duration::from_millis(10));
        if failed {
            break;
        }
    }
    match &sweep_result {
        Some(result) => check("update (5 s sweep, 100 Hz)", result),
        None if neutral_result.is_ok() => {
            println!("[SKIP] update (5 s sweep, 100 Hz) — loop never ran");
        }
        None => {}
    }

    // Leave the Virtual Controller neutral before unplug (the same rule
    // T025 requires of the real engine).
    let neutralised = target.update(&neutral);
    check("update (neutral before unplug)", &neutralised);

    let unplugged = target.unplug();
    check("unplug (Device Disconnect sound)", &unplugged);
    if unplugged.is_ok() && !target.is_attached() {
        println!("[PASS] detached after unplug");
    } else if unplugged.is_ok() {
        failures.set(failures.get() + 1);
        println!("[FAIL] detached after unplug (still attached)");
    }

    if failures.get() == 0 {
        println!("T011 PASS — Xbox 360 target plugged in, updated, and unplugged.");
    } else {
        println!(
            "T011 FAIL — {} stage(s) failed (see above).",
            failures.get()
        );
        std::process::exit(1);
    }
}
