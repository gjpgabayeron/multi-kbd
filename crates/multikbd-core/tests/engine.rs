//! Phase 4 engine tests (T027): routing from keyboard events through
//! Input Assignments and Presets into per-Slot reports (T024),
//! stuck-input safety (T025), and Virtual Controller lifecycle
//! (T026), driven through fakes at the platform seam — the same
//! seams the Windows adapters (T021–T023) and the app wiring (T032)
//! sit behind.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use multikbd_core::controller::{ControllerFunction as F, ControllerReport};
use multikbd_core::engine::{EmulationEngine, EngineError};
use multikbd_core::model::{
    Configuration, InputAssignment, Key, PhysicalKeyboardId, Preset, PresetBinding, PresetId, Slot,
    SlotId,
};
use multikbd_core::platform::{
    KeyboardEvent, KeyboardEventSource, PlatformError, VirtualControllerSink,
};

// ---------- helpers ----------

fn kb(value: &str) -> PhysicalKeyboardId {
    PhysicalKeyboardId::new(value).expect("test keyboard id")
}

fn preset(id: &str, bindings: &[(F, Key)]) -> Preset {
    Preset {
        id: PresetId::new(id).expect("test preset id"),
        name: id.to_owned(),
        bindings: bindings
            .iter()
            .map(|&(function, key)| PresetBinding::new(function, key))
            .collect(),
    }
}

/// A small Preset shared by several scenarios: A on `J`, left stick
/// up/down on `W`/`S`.
fn main_preset() -> Preset {
    preset(
        "main",
        &[
            (F::A, Key::KeyJ),
            (F::LeftStickUp, Key::KeyW),
            (F::LeftStickDown, Key::KeyS),
        ],
    )
}

fn assigned(id: SlotId, keyboard: Option<&str>, preset_id: &str) -> Slot {
    Slot {
        id,
        assignment: Some(InputAssignment::new(
            keyboard.map(kb),
            PresetId::new(preset_id).expect("test preset id"),
        )),
    }
}

fn config(slots: Vec<Slot>, presets: Vec<Preset>) -> Configuration {
    Configuration { slots, presets }
}

/// Slot 1 fed by kb1, Slot 2 by kb2, both through the main Preset
/// (the same keys on different keyboards are valid).
fn two_keyboard_config() -> Configuration {
    config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
            assigned(SlotId::ALL[1], Some("kb2"), "main"),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset()],
    )
}

fn down(keyboard: &str, key: Key) -> KeyboardEvent {
    KeyboardEvent::KeyDown {
        keyboard_id: kb(keyboard),
        key,
    }
}

fn up(keyboard: &str, key: Key) -> KeyboardEvent {
    KeyboardEvent::KeyUp {
        keyboard_id: kb(keyboard),
        key,
    }
}

fn added(keyboard: &str) -> KeyboardEvent {
    KeyboardEvent::KeyboardAdded {
        keyboard_id: kb(keyboard),
    }
}

fn removed(keyboard: &str) -> KeyboardEvent {
    KeyboardEvent::KeyboardRemoved {
        keyboard_id: kb(keyboard),
    }
}

fn held(functions: &[F]) -> ControllerReport {
    ControllerReport::from_held_functions(functions.iter().copied())
}

// ---------- fakes ----------

/// One recorded sink invocation (attempts included, successful or
/// not, so failure-path sequences can be asserted exactly).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Plug(SlotId),
    Update(SlotId, ControllerReport),
    Unplug(SlotId),
}

/// A fake Virtual Controller sink modelling the trait contract:
/// injected errors take precedence over lifecycle guards, a failed
/// plug/unplug leaves the plug state unchanged, and a one-shot
/// transient update failure can be armed.
struct RecordingSink {
    calls: Rc<RefCell<Vec<Call>>>,
    plugged: Vec<SlotId>,
    plug_errors: BTreeMap<SlotId, PlatformError>,
    update_errors: BTreeMap<SlotId, PlatformError>,
    fail_next_update_transiently: bool,
    unplug_error: Option<PlatformError>,
}

impl RecordingSink {
    fn new(calls: Rc<RefCell<Vec<Call>>>) -> Self {
        Self {
            calls,
            plugged: Vec::new(),
            plug_errors: BTreeMap::new(),
            update_errors: BTreeMap::new(),
            fail_next_update_transiently: false,
            unplug_error: None,
        }
    }
}

impl VirtualControllerSink for RecordingSink {
    fn plug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        self.calls.borrow_mut().push(Call::Plug(slot));
        if let Some(error) = self.plug_errors.get(&slot) {
            return Err(error.clone());
        }
        if self.plugged.contains(&slot) {
            return Err(PlatformError::AlreadyPlugged { slot });
        }
        self.plugged.push(slot);
        Ok(())
    }

    fn update(&mut self, slot: SlotId, report: ControllerReport) -> Result<(), PlatformError> {
        self.calls.borrow_mut().push(Call::Update(slot, report));
        if self.fail_next_update_transiently {
            self.fail_next_update_transiently = false;
            return Err(PlatformError::UpdateFailed {
                slot,
                message: "transient bus error 259".to_owned(),
                transient: true,
            });
        }
        if let Some(error) = self.update_errors.get(&slot) {
            return Err(error.clone());
        }
        if self.plugged.contains(&slot) {
            Ok(())
        } else {
            Err(PlatformError::NotPlugged { slot })
        }
    }

    fn unplug(&mut self, slot: SlotId) -> Result<(), PlatformError> {
        self.calls.borrow_mut().push(Call::Unplug(slot));
        if let Some(error) = &self.unplug_error {
            return Err(error.clone());
        }
        if self.plugged.contains(&slot) {
            self.plugged.retain(|plugged| *plugged != slot);
            Ok(())
        } else {
            Err(PlatformError::NotPlugged { slot })
        }
    }
}

/// A fake keyboard source: the pump shape the app wiring (T032)
/// drains into the engine.
struct FakeKeyboardSource {
    pending: VecDeque<KeyboardEvent>,
    poll_error: Option<PlatformError>,
}

impl KeyboardEventSource for FakeKeyboardSource {
    fn present_keyboards(&self) -> Vec<PhysicalKeyboardId> {
        Vec::new()
    }

    fn poll_event(&mut self) -> Result<Option<KeyboardEvent>, PlatformError> {
        match &self.poll_error {
            Some(error) => Err(error.clone()),
            None => Ok(self.pending.pop_front()),
        }
    }
}

fn pump(
    engine: &mut EmulationEngine<RecordingSink>,
    source: &mut FakeKeyboardSource,
) -> Result<(), EngineError> {
    loop {
        match source.poll_event() {
            Ok(Some(event)) => engine.handle_event(&event)?,
            Ok(None) => return Ok(()),
            Err(error) => return Err(EngineError::Platform(error)),
        }
    }
}

type TestEngine = EmulationEngine<RecordingSink>;

fn engine(configuration: Configuration) -> (TestEngine, Rc<RefCell<Vec<Call>>>) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let sink = RecordingSink::new(Rc::clone(&calls));
    (EmulationEngine::new(configuration, sink), calls)
}

fn calls(log: &Rc<RefCell<Vec<Call>>>) -> Vec<Call> {
    log.borrow().clone()
}

fn clear(log: &Rc<RefCell<Vec<Call>>>) {
    log.borrow_mut().clear();
}

fn started(configuration: Configuration) -> (TestEngine, Rc<RefCell<Vec<Call>>>) {
    let (mut engine, log) = engine(configuration);
    engine.start().expect("engine start");
    clear(&log);
    (engine, log)
}

// ---------- lifecycle (T026) ----------

#[test]
fn start_plugs_only_assigned_slots_in_slot_order_and_sends_neutral() {
    // Stored Slot order is scrambled on purpose: plugging follows
    // Slot order, not storage order. Slot 4 has an assignment but no
    // keyboard picked, so it is not assigned a Virtual Controller.
    let configuration = config(
        vec![
            assigned(SlotId::ALL[3], None, "main"),
            assigned(SlotId::ALL[2], Some("kb2"), "main"),
            Slot::unassigned(SlotId::ALL[1]),
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
        ],
        vec![main_preset()],
    );
    let (mut engine, log) = engine(configuration);

    engine.start().expect("start");

    assert!(engine.is_running());
    assert_eq!(
        calls(&log),
        vec![
            Call::Plug(SlotId::ALL[0]),
            Call::Update(SlotId::ALL[0], ControllerReport::NEUTRAL),
            Call::Plug(SlotId::ALL[2]),
            Call::Update(SlotId::ALL[2], ControllerReport::NEUTRAL),
        ]
    );
    assert!(engine.is_plugged(SlotId::ALL[0]));
    assert!(!engine.is_plugged(SlotId::ALL[1]));
    assert!(engine.is_plugged(SlotId::ALL[2]));
    assert!(!engine.is_plugged(SlotId::ALL[3]));
}

#[test]
fn start_with_no_assigned_slots_runs_without_touching_the_sink() {
    let (mut engine, log) = engine(Configuration::default());

    engine.start().expect("start with nothing assigned");

    assert!(engine.is_running());
    assert_eq!(calls(&log), vec![]);
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("events route nowhere");
    assert_eq!(calls(&log), vec![]);
    engine.stop().expect("stop");
    assert_eq!(calls(&log), vec![]);
}

#[test]
fn start_with_missing_driver_leaves_nothing_plugged() {
    let (mut engine, log) = engine(two_keyboard_config());
    engine
        .sink_mut()
        .plug_errors
        .insert(SlotId::ALL[0], PlatformError::DriverMissing);

    // Events before a start never reach a sink.
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("ignored");
    assert_eq!(calls(&log), vec![]);

    assert_eq!(
        engine.start(),
        Err(EngineError::Platform(PlatformError::DriverMissing))
    );
    assert_eq!(calls(&log), vec![Call::Plug(SlotId::ALL[0])]);
    assert!(!engine.is_running());
    assert!(SlotId::ALL.iter().all(|slot| !engine.is_plugged(*slot)));

    // And a failed start routes nothing either.
    clear(&log);
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("ignored");
    assert_eq!(calls(&log), vec![]);
}

#[test]
fn start_rolls_back_plugged_slots_when_a_later_plug_fails() {
    let (mut engine, log) = engine(two_keyboard_config());
    engine.sink_mut().plug_errors.insert(
        SlotId::ALL[1],
        PlatformError::PlugFailed {
            slot: SlotId::ALL[1],
            message: "no bus".to_owned(),
        },
    );

    assert_eq!(
        engine.start(),
        Err(EngineError::Platform(PlatformError::PlugFailed {
            slot: SlotId::ALL[1],
            message: "no bus".to_owned(),
        }))
    );
    // Slot 1 was plugged and sent neutral, then the rollback unplugs
    // it: Emulation never stands partially started.
    assert_eq!(
        calls(&log),
        vec![
            Call::Plug(SlotId::ALL[0]),
            Call::Update(SlotId::ALL[0], ControllerReport::NEUTRAL),
            Call::Plug(SlotId::ALL[1]),
            Call::Unplug(SlotId::ALL[0]),
        ]
    );
    assert!(!engine.is_running());
    assert!(SlotId::ALL.iter().all(|slot| !engine.is_plugged(*slot)));

    // The rollback was complete, so a stop has nothing to clean up.
    clear(&log);
    engine.stop().expect("stop after rollback");
    assert_eq!(calls(&log), vec![]);
}

#[test]
fn start_rejects_invalid_configuration_before_touching_the_sink() {
    // The same key on the same keyboard in two Slots is overlap
    // (T017) — the engine re-runs validation rather than routing an
    // ambiguous key to two Virtual Controllers.
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "first"),
            assigned(SlotId::ALL[1], Some("kb1"), "second"),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![
            preset("first", &[(F::A, Key::KeyJ)]),
            preset("second", &[(F::B, Key::KeyJ)]),
        ],
    );
    let (mut engine, log) = engine(configuration);

    let result = engine.start();

    assert!(
        matches!(
            result,
            Err(EngineError::Validation(
                multikbd_core::validation::ValidationError::OverlappingKeyAcrossSlots { .. }
            ))
        ),
        "got {result:?}"
    );
    assert_eq!(calls(&log), vec![]);
    assert!(!engine.is_running());
}

#[test]
fn second_start_is_a_noop() {
    let (mut engine, log) = started(two_keyboard_config());

    engine.start().expect("second start");

    assert!(engine.is_running());
    assert_eq!(calls(&log), vec![]);
}

// ---------- routing (T024) ----------

#[test]
fn two_keyboards_route_independently() {
    let (mut engine, log) = started(two_keyboard_config());
    let (slot0, slot1) = (SlotId::ALL[0], SlotId::ALL[1]);

    engine.handle_event(&down("kb1", Key::KeyW)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, held(&[F::LeftStickUp]))]
    );
    clear(&log);

    engine.handle_event(&down("kb2", Key::KeyJ)).expect("route");
    assert_eq!(calls(&log), vec![Call::Update(slot1, held(&[F::A]))]);
    clear(&log);

    // Opposing stick directions on kb1 cancel, through the engine.
    engine.handle_event(&down("kb1", Key::KeyS)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, ControllerReport::NEUTRAL)]
    );
    clear(&log);

    engine.handle_event(&up("kb1", Key::KeyS)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, held(&[F::LeftStickUp]))]
    );
    clear(&log);

    engine.handle_event(&up("kb1", Key::KeyW)).expect("route");
    engine.handle_event(&up("kb2", Key::KeyJ)).expect("route");
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot0, ControllerReport::NEUTRAL),
            Call::Update(slot1, ControllerReport::NEUTRAL),
        ]
    );
}

#[test]
fn one_keyboard_split_across_two_slots_routes_by_preset() {
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "left"),
            assigned(SlotId::ALL[1], Some("kb1"), "right"),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![
            preset("left", &[(F::LeftStickUp, Key::KeyW), (F::A, Key::KeyJ)]),
            preset(
                "right",
                &[(F::RightStickUp, Key::ArrowUp), (F::B, Key::KeyL)],
            ),
        ],
    );
    let (mut engine, log) = started(configuration);
    let (slot0, slot1) = (SlotId::ALL[0], SlotId::ALL[1]);

    engine.handle_event(&down("kb1", Key::KeyW)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, held(&[F::LeftStickUp]))]
    );
    clear(&log);

    engine
        .handle_event(&down("kb1", Key::ArrowUp))
        .expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot1, held(&[F::RightStickUp]))]
    );
    clear(&log);

    engine.handle_event(&down("kb1", Key::KeyL)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot1, held(&[F::RightStickUp, F::B]))]
    );
    clear(&log);

    // Releasing the Slot 1 key leaves Slot 2's report untouched.
    engine.handle_event(&up("kb1", Key::KeyW)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, ControllerReport::NEUTRAL)]
    );
    assert_eq!(engine.report(slot1), held(&[F::RightStickUp, F::B]));
}

#[test]
fn unbound_unassigned_and_repeated_events_produce_no_reports() {
    let (mut engine, log) = started(two_keyboard_config());
    let slot0 = SlotId::ALL[0];

    // A keyboard no Slot is assigned, and a key no Preset binds.
    engine
        .handle_event(&down("kb3", Key::KeyJ))
        .expect("ignored");
    engine
        .handle_event(&down("kb1", Key::KeyZ))
        .expect("ignored");
    assert_eq!(calls(&log), vec![]);

    engine.handle_event(&down("kb1", Key::KeyJ)).expect("route");
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::A]))]);
    clear(&log);

    // Hardware auto-repeat and a stray key-up change nothing.
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("repeat");
    engine.handle_event(&up("kb2", Key::KeyJ)).expect("release");
    assert_eq!(calls(&log), vec![]);

    engine.handle_event(&up("kb1", Key::KeyJ)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot0, ControllerReport::NEUTRAL)]
    );
    clear(&log);
    engine
        .handle_event(&up("kb1", Key::KeyJ))
        .expect("repeat release");
    assert_eq!(calls(&log), vec![]);
}

#[test]
fn transient_update_failure_is_swallowed_and_retried_on_next_event() {
    let (mut engine, log) = started(two_keyboard_config());
    let slot0 = SlotId::ALL[0];
    engine.sink_mut().fail_next_update_transiently = true;

    // The submit is dropped transiently; the engine stays running
    // and reports the failure to no one, per the sink contract.
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("transient");
    assert!(engine.is_running());

    // The next event (here an auto-repeat of the same key) retries
    // the not-yet-accepted report instead of deduplicating it away.
    engine.handle_event(&down("kb1", Key::KeyJ)).expect("retry");
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot0, held(&[F::A])),
            Call::Update(slot0, held(&[F::A])),
        ]
    );
    assert_eq!(engine.report(slot0), held(&[F::A]));
}

// ---------- stuck-input safety (T025) ----------

#[test]
fn unplug_mid_press_clears_only_slots_fed_by_the_removed_keyboard() {
    // kb1 is split across Slot 1 (main) and Slot 3 (alt); kb2 feeds
    // Slot 2 (main).
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
            assigned(SlotId::ALL[1], Some("kb2"), "main"),
            assigned(SlotId::ALL[2], Some("kb1"), "alt"),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset(), preset("alt", &[(F::B, Key::KeyL)])],
    );
    let (mut engine, log) = started(configuration);
    let (slot0, slot1, slot2) = (SlotId::ALL[0], SlotId::ALL[1], SlotId::ALL[2]);

    engine.handle_event(&down("kb1", Key::KeyW)).expect("route");
    engine.handle_event(&down("kb1", Key::KeyL)).expect("route");
    engine.handle_event(&down("kb2", Key::KeyJ)).expect("route");
    clear(&log);

    // kb1 vanishes mid-press: no key-ups will arrive for W or L, so
    // both of its Slots clear and go neutral; kb2's Slot is untouched.
    engine.handle_event(&removed("kb1")).expect("removal");
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot0, ControllerReport::NEUTRAL),
            Call::Update(slot2, ControllerReport::NEUTRAL),
        ]
    );
    assert_eq!(engine.report(slot0), ControllerReport::NEUTRAL);
    assert_eq!(engine.report(slot2), ControllerReport::NEUTRAL);
    assert_eq!(engine.report(slot1), held(&[F::A]));
    clear(&log);

    // The surviving keyboard keeps routing on its Slot.
    engine.handle_event(&down("kb2", Key::KeyW)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(slot1, held(&[F::A, F::LeftStickUp]))]
    );
    clear(&log);

    // Re-adding kb1 resurrects nothing by itself; fresh key presses
    // route again from a clean state.
    engine.handle_event(&added("kb1")).expect("re-add");
    assert_eq!(calls(&log), vec![]);
    engine.handle_event(&down("kb1", Key::KeyJ)).expect("route");
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::A]))]);
    assert_eq!(engine.report(slot2), ControllerReport::NEUTRAL);
}

#[test]
fn removal_with_nothing_held_sends_no_report() {
    let (mut engine, log) = started(two_keyboard_config());

    engine.handle_event(&removed("kb1")).expect("removal");
    engine
        .handle_event(&removed("kb-unknown"))
        .expect("removal");

    assert_eq!(calls(&log), vec![]);
    assert_eq!(engine.report(SlotId::ALL[0]), ControllerReport::NEUTRAL);
}

#[test]
fn stop_sends_neutral_before_unplug_clears_state_and_restart_replugs() {
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
            Slot::unassigned(SlotId::ALL[1]),
            assigned(SlotId::ALL[2], Some("kb2"), "main"),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset()],
    );
    let (mut engine, log) = started(configuration);
    let (slot0, slot2) = (SlotId::ALL[0], SlotId::ALL[2]);

    engine.handle_event(&down("kb1", Key::KeyJ)).expect("route");
    engine.handle_event(&down("kb2", Key::KeyW)).expect("route");
    clear(&log);

    engine.stop().expect("stop");

    // Reverse Slot order teardown; neutral always precedes unplug.
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot2, ControllerReport::NEUTRAL),
            Call::Unplug(slot2),
            Call::Update(slot0, ControllerReport::NEUTRAL),
            Call::Unplug(slot0),
        ]
    );
    assert!(!engine.is_running());
    assert!(!engine.is_plugged(slot0) && !engine.is_plugged(slot2));
    assert_eq!(engine.report(slot0), ControllerReport::NEUTRAL);
    assert_eq!(engine.report(slot2), ControllerReport::NEUTRAL);

    // After stop, input reaches nothing; a second stop is a no-op.
    clear(&log);
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("ignored");
    engine.stop().expect("second stop");
    assert_eq!(calls(&log), vec![]);

    // Restart replugs the assigned Slots and routing resumes.
    engine.start().expect("restart");
    assert_eq!(
        calls(&log),
        vec![
            Call::Plug(slot0),
            Call::Update(slot0, ControllerReport::NEUTRAL),
            Call::Plug(slot2),
            Call::Update(slot2, ControllerReport::NEUTRAL),
        ]
    );
    clear(&log);
    engine.handle_event(&down("kb1", Key::KeyJ)).expect("route");
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::A]))]);
}

#[test]
fn start_unplugs_a_leftover_from_a_failed_stop_when_its_slot_is_no_longer_assigned() {
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
            Slot::unassigned(SlotId::ALL[1]),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset()],
    );
    let (mut engine, log) = engine(configuration);
    let slot0 = SlotId::ALL[0];
    engine.start().expect("start");

    // A failed stop leaves the Slot plugged (retryable) but stopped.
    let failure = PlatformError::UnplugFailed {
        slot: slot0,
        message: "unplug stuck".to_owned(),
    };
    engine.sink_mut().unplug_error = Some(failure.clone());
    assert_eq!(engine.stop(), Err(EngineError::Platform(failure)));
    assert!(!engine.is_running());
    assert!(engine.is_plugged(slot0));

    // Unassigning the Slot while stopped must not strand its Virtual
    // Controller across the next start.
    engine.sink_mut().unplug_error = None;
    assert!(engine.set_configuration(Configuration::default()));
    clear(&log);
    engine.start().expect("restart");

    assert_eq!(calls(&log), vec![Call::Unplug(slot0)]);
    assert!(!engine.is_plugged(slot0));
    assert!(engine.is_running());
}

// ---------- failure handling at the seam ----------

#[test]
fn non_transient_update_failure_stops_reporting_to_that_slot_only() {
    let (mut engine, log) = started(two_keyboard_config());
    let (slot0, slot1) = (SlotId::ALL[0], SlotId::ALL[1]);
    let failure = PlatformError::UpdateFailed {
        slot: slot0,
        message: "target gone".to_owned(),
        transient: false,
    };
    engine
        .sink_mut()
        .update_errors
        .insert(slot0, failure.clone());

    assert_eq!(
        engine.handle_event(&down("kb1", Key::KeyJ)),
        Err(EngineError::Platform(failure))
    );
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::A]))]);
    clear(&log);

    // The failed Slot receives no further reports (its internal
    // state still tracks held keys), while the other Slot routes on.
    engine
        .handle_event(&down("kb1", Key::KeyW))
        .expect("tracked only");
    assert_eq!(calls(&log), vec![]);
    assert_eq!(engine.report(slot0), held(&[F::A, F::LeftStickUp]));

    engine.handle_event(&down("kb2", Key::KeyJ)).expect("route");
    assert_eq!(calls(&log), vec![Call::Update(slot1, held(&[F::A]))]);

    // Stop still unplugs the failed Slot (skipping its neutral
    // submit, which is known-undeliverable) alongside the healthy one.
    engine.sink_mut().update_errors.clear();
    clear(&log);
    engine.stop().expect("stop");
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot1, ControllerReport::NEUTRAL),
            Call::Unplug(slot1),
            Call::Unplug(slot0),
        ]
    );
}

// ---------- assigned-but-absent, Empty, frozen config ----------

#[test]
fn assigned_but_absent_keyboard_stays_plugged_and_neutral_until_keys_arrive() {
    let (mut engine, log) = engine(two_keyboard_config());
    engine.start().expect("start");
    // Slot 1's keyboard never announced itself: the Virtual
    // Controller is plugged in and neutral, exactly as started.
    assert!(engine.is_plugged(SlotId::ALL[1]));
    assert_eq!(engine.report(SlotId::ALL[1]), ControllerReport::NEUTRAL);
    clear(&log);

    engine.handle_event(&added("kb2")).expect("arrival");
    assert_eq!(calls(&log), vec![]);

    engine.handle_event(&down("kb2", Key::KeyJ)).expect("route");
    assert_eq!(
        calls(&log),
        vec![Call::Update(SlotId::ALL[1], held(&[F::A]))]
    );
}

#[test]
fn empty_preset_slot_plugs_but_routes_nothing() {
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "builtin-empty"),
            Slot::unassigned(SlotId::ALL[1]),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset(), Preset::empty_builtin()],
    );
    let (mut engine, log) = started(configuration);

    assert!(engine.is_plugged(SlotId::ALL[0]));
    engine.handle_event(&down("kb1", Key::KeyJ)).expect("route");
    engine.handle_event(&down("kb1", Key::KeyW)).expect("route");

    assert_eq!(calls(&log), vec![]);
    assert_eq!(engine.report(SlotId::ALL[0]), ControllerReport::NEUTRAL);
}

#[test]
fn configuration_is_frozen_while_running_and_applies_after_stop() {
    let alt_config = || {
        config(
            vec![
                assigned(SlotId::ALL[0], Some("kb1"), "alt"),
                Slot::unassigned(SlotId::ALL[1]),
                Slot::unassigned(SlotId::ALL[2]),
                Slot::unassigned(SlotId::ALL[3]),
            ],
            vec![preset("alt", &[(F::B, Key::KeyL)])],
        )
    };
    let (mut engine, log) = started(two_keyboard_config());
    let slot0 = SlotId::ALL[0];

    assert!(!engine.set_configuration(alt_config()));
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("old routing");
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::A]))]);
    clear(&log);
    engine
        .handle_event(&down("kb1", Key::KeyL))
        .expect("unbound");
    assert_eq!(calls(&log), vec![]);

    engine.stop().expect("stop");
    assert!(engine.set_configuration(alt_config()));
    clear(&log);
    engine.start().expect("restart");
    clear(&log);

    engine
        .handle_event(&down("kb1", Key::KeyL))
        .expect("new routing");
    assert_eq!(calls(&log), vec![Call::Update(slot0, held(&[F::B]))]);
    clear(&log);
    engine
        .handle_event(&down("kb1", Key::KeyJ))
        .expect("now unbound");
    assert_eq!(calls(&log), vec![]);
}

// ---------- fake input source integration ----------

#[test]
fn events_pumped_from_a_fake_source_reach_the_sink_and_source_failure_is_classified() {
    let configuration = config(
        vec![
            assigned(SlotId::ALL[0], Some("kb1"), "main"),
            Slot::unassigned(SlotId::ALL[1]),
            Slot::unassigned(SlotId::ALL[2]),
            Slot::unassigned(SlotId::ALL[3]),
        ],
        vec![main_preset()],
    );
    let (mut engine, log) = started(configuration);
    let slot0 = SlotId::ALL[0];

    let mut source = FakeKeyboardSource {
        pending: VecDeque::from([
            added("kb1"),
            down("kb1", Key::KeyJ),
            down("kb1", Key::KeyW),
            up("kb1", Key::KeyJ),
        ]),
        poll_error: None,
    };
    pump(&mut engine, &mut source).expect("pump");
    assert_eq!(
        calls(&log),
        vec![
            Call::Update(slot0, held(&[F::A])),
            Call::Update(slot0, held(&[F::A, F::LeftStickUp])),
            Call::Update(slot0, held(&[F::LeftStickUp])),
        ]
    );

    // A pump failure surfaces classified — never as an empty stream —
    // and leaves the running engine's state untouched.
    source.poll_error = Some(PlatformError::SourceFailed {
        message: "pump died".to_owned(),
    });
    assert_eq!(
        pump(&mut engine, &mut source),
        Err(EngineError::Platform(PlatformError::SourceFailed {
            message: "pump died".to_owned(),
        }))
    );
    assert!(engine.is_running());
    assert_eq!(engine.report(slot0), held(&[F::LeftStickUp]));
}
