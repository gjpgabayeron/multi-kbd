//! Phase 3 platform-seam tests (T020): keyboard events carry a Physical
//! Keyboard identity, and fake adapters can sit behind the traits exactly
//! as the Phase 4 engine tests (T027) and the Windows adapters (T021–
//! T023) will.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use multikbd_core::controller::{ButtonSet, ControllerReport};
use multikbd_core::model::{Key, PhysicalKeyboardId, SlotId};
use multikbd_core::platform::{
    KeyboardEvent, KeyboardEventSource, PlatformError, VirtualControllerSink,
};

fn keyboard_id(value: &str) -> PhysicalKeyboardId {
    PhysicalKeyboardId::new(value).expect("test keyboard id")
}

#[test]
fn key_events_carry_keyboard_identity_and_key() {
    let down = KeyboardEvent::KeyDown {
        keyboard_id: keyboard_id("usb-kbd"),
        key: Key::KeyW,
    };
    assert_eq!(down.keyboard_id(), &keyboard_id("usb-kbd"));
    assert_eq!(down.key(), Some(Key::KeyW));

    let up = KeyboardEvent::KeyUp {
        keyboard_id: keyboard_id("usb-kbd"),
        key: Key::KeyW,
    };
    assert_eq!(up.keyboard_id(), &keyboard_id("usb-kbd"));
    assert_eq!(up.key(), Some(Key::KeyW));
}

#[test]
fn presence_events_have_a_keyboard_but_no_key() {
    let removed = KeyboardEvent::KeyboardRemoved {
        keyboard_id: keyboard_id("built-in-kbd"),
    };
    assert_eq!(removed.keyboard_id(), &keyboard_id("built-in-kbd"));
    assert_eq!(removed.key(), None);
}

/// A fake keyboard source: the same shape a Phase 4 engine test drives.
struct FakeKeyboardSource {
    present: Vec<PhysicalKeyboardId>,
    pending: VecDeque<KeyboardEvent>,
    poll_error: Option<PlatformError>,
}

impl KeyboardEventSource for FakeKeyboardSource {
    fn present_keyboards(&self) -> Vec<PhysicalKeyboardId> {
        self.present.clone()
    }

    fn poll_event(&mut self) -> Result<Option<KeyboardEvent>, PlatformError> {
        match &self.poll_error {
            Some(error) => Err(error.clone()),
            None => Ok(self.pending.pop_front()),
        }
    }
}

#[test]
fn keyboard_source_reports_present_keyboards_and_drains_events_in_order() {
    // Both initially-present keyboards are announced first (the stream
    // is self-contained), then live key events follow.
    let mut source: Box<dyn KeyboardEventSource> = Box::new(FakeKeyboardSource {
        present: vec![keyboard_id("usb-kbd"), keyboard_id("built-in-kbd")],
        pending: VecDeque::from([
            KeyboardEvent::KeyboardAdded {
                keyboard_id: keyboard_id("usb-kbd"),
            },
            KeyboardEvent::KeyboardAdded {
                keyboard_id: keyboard_id("built-in-kbd"),
            },
            KeyboardEvent::KeyDown {
                keyboard_id: keyboard_id("usb-kbd"),
                key: Key::Enter,
            },
        ]),
        poll_error: None,
    });

    assert_eq!(
        source.present_keyboards(),
        vec![keyboard_id("usb-kbd"), keyboard_id("built-in-kbd")]
    );
    assert_eq!(
        source.poll_event(),
        Ok(Some(KeyboardEvent::KeyboardAdded {
            keyboard_id: keyboard_id("usb-kbd")
        }))
    );
    assert_eq!(
        source.poll_event(),
        Ok(Some(KeyboardEvent::KeyboardAdded {
            keyboard_id: keyboard_id("built-in-kbd")
        }))
    );
    assert_eq!(
        source.poll_event(),
        Ok(Some(KeyboardEvent::KeyDown {
            keyboard_id: keyboard_id("usb-kbd"),
            key: Key::Enter,
        }))
    );
    assert_eq!(source.poll_event(), Ok(None));
}

#[test]
fn keyboard_source_poll_failure_is_classified_not_empty() {
    let mut source = FakeKeyboardSource {
        present: Vec::new(),
        pending: VecDeque::new(),
        poll_error: Some(PlatformError::SourceFailed {
            message: "enumeration failed".to_owned(),
        }),
    };
    assert_eq!(
        source.poll_event(),
        Err(PlatformError::SourceFailed {
            message: "enumeration failed".to_owned()
        })
    );
}

/// Records every call in a shared log so a test can assert the exact
/// sequence driven through a trait object by an engine (or the app
/// wiring). Also models the contract's per-Slot plug state: injected
/// errors take precedence over lifecycle guards (as a real adapter
/// reports a driver fault before per-Slot state), a failed plug or
/// unplug leaves the plug state unchanged, and lifecycle violations
/// return `AlreadyPlugged`/`NotPlugged`.
struct RecordingSink {
    calls: Rc<RefCell<Vec<String>>>,
    plugged: Vec<SlotId>,
    plug_error: Option<PlatformError>,
    update_error: Option<PlatformError>,
    unplug_error: Option<PlatformError>,
}

impl RecordingSink {
    fn new(calls: Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            calls,
            plugged: Vec::new(),
            plug_error: None,
            update_error: None,
            unplug_error: None,
        }
    }

    fn outcome(error: &Option<PlatformError>) -> Result<(), PlatformError> {
        match error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

impl VirtualControllerSink for RecordingSink {
    fn plug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        self.calls
            .borrow_mut()
            .push(format!("plug slot={}", slot.index()));
        Self::outcome(&self.plug_error)?;
        if self.plugged.contains(&slot) {
            return Err(PlatformError::AlreadyPlugged { slot });
        }
        self.plugged.push(slot);
        Ok(())
    }

    fn update(&mut self, slot: SlotId, report: ControllerReport) -> Result<(), PlatformError> {
        self.calls.borrow_mut().push(format!(
            "update slot={} buttons={:#06x} left_stick_x={} left_trigger={}",
            slot.index(),
            report.buttons.bits(),
            report.left_stick_x,
            report.left_trigger
        ));
        Self::outcome(&self.update_error)?;
        if self.plugged.contains(&slot) {
            Ok(())
        } else {
            Err(PlatformError::NotPlugged { slot })
        }
    }

    fn unplug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        self.calls
            .borrow_mut()
            .push(format!("unplug slot={}", slot.index()));
        Self::outcome(&self.unplug_error)?;
        if self.plugged.contains(&slot) {
            self.plugged.retain(|plugged| *plugged != slot);
            Ok(())
        } else {
            Err(PlatformError::NotPlugged { slot })
        }
    }
}

#[test]
fn controller_sink_forwards_plug_update_unplug_in_order() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut sink: Box<dyn VirtualControllerSink> = Box::new(RecordingSink::new(Rc::clone(&calls)));

    sink.plug(SlotId::ALL[1]).expect("plug");
    sink.update(
        SlotId::ALL[1],
        ControllerReport {
            buttons: ButtonSet::A,
            left_stick_x: ControllerReport::AXIS_MAX,
            left_trigger: ControllerReport::TRIGGER_FULL_PRESS,
            ..ControllerReport::NEUTRAL
        },
    )
    .expect("update");
    sink.unplug(SlotId::ALL[1]).expect("unplug");

    assert_eq!(
        *calls.borrow(),
        vec![
            "plug slot=1".to_owned(),
            "update slot=1 buttons=0x1000 left_stick_x=32767 left_trigger=255".to_owned(),
            "unplug slot=1".to_owned(),
        ]
    );
}

#[test]
fn platform_errors_keep_their_classification() {
    let mut sink = RecordingSink {
        plug_error: Some(PlatformError::DriverMissing),
        ..RecordingSink::new(Rc::new(RefCell::new(Vec::new())))
    };
    assert_eq!(sink.plug(SlotId::ALL[0]), Err(PlatformError::DriverMissing));

    let mut sink = RecordingSink {
        update_error: Some(PlatformError::UpdateFailed {
            slot: SlotId::ALL[2],
            message: "transient bus error 259".to_owned(),
            transient: true,
        }),
        ..RecordingSink::new(Rc::new(RefCell::new(Vec::new())))
    };
    assert_eq!(
        sink.update(SlotId::ALL[2], ControllerReport::NEUTRAL),
        Err(PlatformError::UpdateFailed {
            slot: SlotId::ALL[2],
            message: "transient bus error 259".to_owned(),
            transient: true,
        })
    );
}

#[test]
fn platform_error_display_names_the_driver_problem() {
    assert!(
        PlatformError::DriverMissing
            .to_string()
            .contains("ViGEmBus")
    );
    assert!(
        PlatformError::DriverVersionMismatch
            .to_string()
            .contains("version")
    );
    assert!(
        PlatformError::NotPlugged {
            slot: SlotId::ALL[0]
        }
        .to_string()
        .contains("Slot 1")
    );
}

#[test]
fn controller_sink_rejects_lifecycle_violations() {
    let mut sink = RecordingSink::new(Rc::new(RefCell::new(Vec::new())));
    let slot = SlotId::ALL[0];

    assert_eq!(
        sink.update(slot, ControllerReport::NEUTRAL),
        Err(PlatformError::NotPlugged { slot })
    );
    assert_eq!(sink.unplug(slot), Err(PlatformError::NotPlugged { slot }));

    sink.plug(slot).expect("plug");
    assert_eq!(sink.plug(slot), Err(PlatformError::AlreadyPlugged { slot }));
    sink.update(slot, ControllerReport::NEUTRAL)
        .expect("update");
    sink.unplug(slot).expect("unplug");
    assert_eq!(
        sink.update(slot, ControllerReport::NEUTRAL),
        Err(PlatformError::NotPlugged { slot })
    );
}

#[test]
fn failed_sink_operations_leave_plug_state_unchanged() {
    let slot = SlotId::ALL[0];
    let mut sink = RecordingSink {
        plug_error: Some(PlatformError::PlugFailed {
            slot,
            message: "no bus".to_owned(),
        }),
        ..RecordingSink::new(Rc::new(RefCell::new(Vec::new())))
    };

    assert!(sink.plug(slot).is_err());
    sink.plug_error = None;
    sink.plug(slot)
        .expect("failed plug left the Slot unplugged, so retry plugs");

    sink.update_error = Some(PlatformError::UpdateFailed {
        slot,
        message: "transient bus error 259".to_owned(),
        transient: true,
    });
    assert!(sink.update(slot, ControllerReport::NEUTRAL).is_err());
    sink.update_error = None;
    sink.update(slot, ControllerReport::NEUTRAL)
        .expect("failed update left the Slot plugged");

    sink.unplug_error = Some(PlatformError::UnplugFailed {
        slot,
        message: "unplug stuck".to_owned(),
    });
    assert!(sink.unplug(slot).is_err());
    sink.unplug_error = None;
    sink.unplug(slot)
        .expect("failed unplug left the Slot plugged, so retry unplugs");
    assert_eq!(
        sink.update(slot, ControllerReport::NEUTRAL),
        Err(PlatformError::NotPlugged { slot })
    );
}
