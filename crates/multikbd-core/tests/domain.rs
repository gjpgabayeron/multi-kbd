//! Phase 2 domain tests (T019): controller aggregation, models,
//! overlap validation, and persistence round-trips.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use multikbd_core::controller::{
    ButtonSet, ControllerFunction as F, ControllerReport, ControllerState,
};
use multikbd_core::model::{
    Configuration, InputAssignment, Key, PhysicalKeyboardId, Preset, PresetBinding, PresetId, Slot,
    SlotId,
};
use multikbd_core::persistence::{self, ConfigStore, PersistenceError};
use multikbd_core::validation::{self, ValidationError};

// ---------- helpers ----------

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

fn slot_with(id: SlotId, keyboard: Option<&str>, preset_id: &str) -> Slot {
    Slot {
        id,
        assignment: Some(InputAssignment::new(
            keyboard.map(|value| PhysicalKeyboardId::new(value).expect("test keyboard id")),
            PresetId::new(preset_id).expect("test preset id"),
        )),
    }
}

fn config_with(slots: Vec<Slot>, presets: Vec<Preset>) -> Configuration {
    Configuration { slots, presets }
}

fn unassigned_slots() -> Vec<Slot> {
    SlotId::ALL.into_iter().map(Slot::unassigned).collect()
}

/// A unique temporary directory that cleans itself up on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test_name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "multikbd-domain-tests-{}-{test_name}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---------- controller (T015) ----------

#[test]
fn controller_functions_are_exactly_24_with_stable_indexes() {
    assert_eq!(F::ALL.len(), 24);
    let unique: HashSet<F> = F::ALL.into_iter().collect();
    assert_eq!(unique.len(), 24);
    for (index, function) in F::ALL.iter().enumerate() {
        assert_eq!(function.index(), index);
        assert_eq!(F::from_index(index), Some(*function));
    }
}

#[test]
fn controller_functions_from_index_rejects_out_of_range() {
    assert_eq!(F::from_index(24), None);
}

#[test]
fn default_report_is_neutral() {
    let report = ControllerReport::default();
    assert_eq!(report, ControllerReport::NEUTRAL);
    assert!(report.is_neutral());
}

#[test]
fn held_face_buttons_set_button_bits() {
    let report = ControllerReport::from_held_functions([F::A, F::Y]);
    assert!(report.buttons.contains(ButtonSet::A));
    assert!(report.buttons.contains(ButtonSet::Y));
    assert!(!report.buttons.contains(ButtonSet::B));
}

#[test]
fn left_stick_up_reports_full_positive_deflection() {
    let report = ControllerReport::from_held_functions([F::LeftStickUp]);
    assert_eq!(report.left_stick_y, ControllerReport::AXIS_MAX);
    assert_eq!(report.left_stick_x, 0);
}

#[test]
fn left_stick_down_reports_full_negative_deflection() {
    let report = ControllerReport::from_held_functions([F::LeftStickDown]);
    assert_eq!(report.left_stick_y, ControllerReport::AXIS_MIN);
}

#[test]
fn opposing_left_stick_directions_cancel_to_neutral() {
    let report = ControllerReport::from_held_functions([F::LeftStickLeft, F::LeftStickRight]);
    assert_eq!(report.left_stick_x, 0);
}

#[test]
fn opposing_left_stick_vertical_directions_cancel_to_neutral() {
    let report = ControllerReport::from_held_functions([F::LeftStickUp, F::LeftStickDown]);
    assert_eq!(report.left_stick_y, 0);
}

#[test]
fn right_stick_axes_are_independent_of_left_stick() {
    let report = ControllerReport::from_held_functions([F::RightStickLeft, F::LeftStickDown]);
    assert_eq!(report.right_stick_x, ControllerReport::AXIS_MIN);
    assert_eq!(report.left_stick_y, ControllerReport::AXIS_MIN);
    assert_eq!(report.left_stick_x, 0);
    assert_eq!(report.right_stick_y, 0);
}

#[test]
fn held_trigger_reports_full_press_and_released_trigger_reports_zero() {
    let mut state = ControllerState::new();
    state.press(F::LeftTrigger);
    assert_eq!(
        state.report().left_trigger,
        ControllerReport::TRIGGER_FULL_PRESS
    );
    assert_eq!(state.report().right_trigger, 0);
    state.release(F::LeftTrigger);
    assert_eq!(state.report().left_trigger, 0);
}

#[test]
fn opposing_dpad_directions_cancel() {
    let report = ControllerReport::from_held_functions([F::DPadUp, F::DPadDown]);
    assert!(!report.buttons.contains(ButtonSet::DPAD_UP));
    assert!(!report.buttons.contains(ButtonSet::DPAD_DOWN));
}

#[test]
fn single_dpad_direction_sets_its_bit() {
    let report = ControllerReport::from_held_functions([F::DPadRight]);
    assert!(report.buttons.contains(ButtonSet::DPAD_RIGHT));
}

#[test]
fn state_release_of_unheld_function_is_harmless() {
    let mut state = ControllerState::new();
    state.release(F::B);
    assert_eq!(state.report(), ControllerReport::NEUTRAL);
    assert_eq!(state.held_count(), 0);
}

#[test]
fn state_clear_returns_report_to_neutral() {
    let mut state = ControllerState::new();
    state.press(F::A);
    state.press(F::RightTrigger);
    state.press(F::RightStickUp);
    state.clear();
    assert_eq!(state.report(), ControllerReport::NEUTRAL);
}

#[test]
fn state_press_release_cycle_updates_held_functions() {
    let mut state = ControllerState::new();
    state.press(F::Start);
    assert!(state.is_held(F::Start));
    assert_eq!(state.held_functions().collect::<Vec<_>>(), vec![F::Start]);
    state.release(F::Start);
    assert!(!state.is_held(F::Start));
}

#[test]
fn each_button_function_sets_exactly_its_bit() {
    for (function, bit) in [
        (F::A, ButtonSet::A),
        (F::B, ButtonSet::B),
        (F::X, ButtonSet::X),
        (F::Y, ButtonSet::Y),
        (F::LeftBumper, ButtonSet::LEFT_SHOULDER),
        (F::RightBumper, ButtonSet::RIGHT_SHOULDER),
        (F::Back, ButtonSet::BACK),
        (F::Start, ButtonSet::START),
        (F::LeftStickPress, ButtonSet::LEFT_THUMB),
        (F::RightStickPress, ButtonSet::RIGHT_THUMB),
    ] {
        assert_eq!(
            ControllerReport::from_held_functions([function]).buttons,
            bit
        );
    }
}

#[test]
fn right_trigger_reports_full_press_and_released_trigger_reports_zero() {
    let mut state = ControllerState::new();
    state.press(F::RightTrigger);
    assert_eq!(
        state.report().right_trigger,
        ControllerReport::TRIGGER_FULL_PRESS
    );
    assert_eq!(state.report().left_trigger, 0);
    state.release(F::RightTrigger);
    assert_eq!(state.report().right_trigger, 0);
}

#[test]
fn remaining_stick_directions_report_full_deflection() {
    assert_eq!(
        ControllerReport::from_held_functions([F::LeftStickRight]).left_stick_x,
        ControllerReport::AXIS_MAX
    );
    assert_eq!(
        ControllerReport::from_held_functions([F::LeftStickLeft]).left_stick_x,
        ControllerReport::AXIS_MIN
    );
    assert_eq!(
        ControllerReport::from_held_functions([F::RightStickRight]).right_stick_x,
        ControllerReport::AXIS_MAX
    );
    let right_up = ControllerReport::from_held_functions([F::RightStickUp]);
    assert_eq!(right_up.right_stick_y, ControllerReport::AXIS_MAX);
    assert_eq!(right_up.right_stick_x, 0);
    assert_eq!(
        ControllerReport::from_held_functions([F::RightStickDown]).right_stick_y,
        ControllerReport::AXIS_MIN
    );
}

#[test]
fn opposing_right_stick_directions_cancel_to_neutral() {
    let report = ControllerReport::from_held_functions([
        F::RightStickLeft,
        F::RightStickRight,
        F::RightStickUp,
        F::RightStickDown,
    ]);
    assert_eq!(report.right_stick_x, 0);
    assert_eq!(report.right_stick_y, 0);
}

#[test]
fn remaining_single_dpad_directions_set_their_bits() {
    for (function, bit) in [
        (F::DPadUp, ButtonSet::DPAD_UP),
        (F::DPadDown, ButtonSet::DPAD_DOWN),
        (F::DPadLeft, ButtonSet::DPAD_LEFT),
    ] {
        assert_eq!(
            ControllerReport::from_held_functions([function]).buttons,
            bit
        );
    }
}

#[test]
fn opposing_horizontal_dpad_directions_cancel() {
    let report = ControllerReport::from_held_functions([F::DPadLeft, F::DPadRight]);
    assert!(!report.buttons.contains(ButtonSet::DPAD_LEFT));
    assert!(!report.buttons.contains(ButtonSet::DPAD_RIGHT));
}

#[test]
fn state_duplicate_press_is_idempotent_until_single_release() {
    let mut state = ControllerState::new();
    state.press(F::A);
    state.press(F::A);
    assert!(state.is_held(F::A));
    assert_eq!(state.held_count(), 1);
    state.release(F::A);
    assert!(!state.is_held(F::A));
    assert_eq!(
        ControllerReport::from_held_functions([F::A, F::A]).buttons,
        ButtonSet::A
    );
}

#[test]
fn state_releasing_one_opposing_direction_restores_the_other() {
    let mut state = ControllerState::new();
    state.press(F::LeftStickLeft);
    state.press(F::LeftStickRight);
    assert_eq!(state.report().left_stick_x, 0);
    state.release(F::LeftStickRight);
    assert_eq!(state.report().left_stick_x, ControllerReport::AXIS_MIN);
    state.press(F::DPadUp);
    state.press(F::DPadDown);
    assert!(!state.report().buttons.contains(ButtonSet::DPAD_UP));
    state.release(F::DPadDown);
    assert!(state.report().buttons.contains(ButtonSet::DPAD_UP));
}

#[test]
fn state_clear_on_empty_state_is_harmless_and_press_after_clear_works() {
    let mut state = ControllerState::new();
    state.clear();
    assert_eq!(state.report(), ControllerReport::NEUTRAL);
    state.press(F::B);
    assert_eq!(state.report().buttons, ButtonSet::B);
    state.clear();
    assert_eq!(state.report(), ControllerReport::NEUTRAL);
}

#[test]
fn state_default_matches_new_and_counts_multiple_held_functions() {
    assert_eq!(ControllerState::default(), ControllerState::new());
    let mut state = ControllerState::new();
    state.press(F::Y);
    state.press(F::A);
    state.press(F::DPadLeft);
    assert_eq!(state.held_count(), 3);
    assert_eq!(
        state.held_functions().collect::<Vec<_>>(),
        vec![F::A, F::Y, F::DPadLeft]
    );
}

// ---------- model (T016) ----------

#[test]
fn slot_ids_cover_zero_to_three_and_reject_four() {
    assert_eq!(SlotId::from_index(0), Some(SlotId::ALL[0]));
    assert_eq!(SlotId::from_index(3), Some(SlotId::ALL[3]));
    assert_eq!(SlotId::from_index(4), None);
    assert_eq!(SlotId::ALL[2].index(), 2);
}

#[test]
fn default_configuration_has_four_unassigned_slots_and_both_builtins() {
    let configuration = Configuration::default();
    assert_eq!(configuration.slots.len(), 4);
    assert!(
        configuration
            .slots
            .iter()
            .all(|slot| slot.assignment.is_none())
    );
    assert!(configuration.preset(&PresetId::default_builtin()).is_some());
    assert!(configuration.preset(&PresetId::empty_builtin()).is_some());
}

#[test]
fn empty_builtin_preset_has_no_bindings() {
    let preset = Preset::empty_builtin();
    assert_eq!(preset.name, "Empty");
    assert!(preset.bindings.is_empty());
    assert_eq!(preset.key_for_function(F::A), None);
}

#[test]
fn default_builtin_preset_binds_every_function_exactly_once() {
    let preset = Preset::default_builtin();
    assert_eq!(preset.name, "Default");
    assert_eq!(preset.bindings.len(), 24);
    for function in F::ALL {
        assert!(preset.key_for_function(function).is_some());
    }
    let keys: HashSet<Key> = preset.bindings.iter().map(|binding| binding.key).collect();
    assert_eq!(keys.len(), 24);
}

#[test]
fn default_builtin_preset_uses_the_recorded_keys() {
    let preset = Preset::default_builtin();
    // Clusters recorded at T016: WASD left stick, arrows right stick,
    // IJKL face diamond, TFGH D-pad, Q/E bumpers, 1/2 triggers.
    assert_eq!(preset.key_for_function(F::LeftStickUp), Some(Key::KeyW));
    assert_eq!(preset.key_for_function(F::LeftStickLeft), Some(Key::KeyA));
    assert_eq!(preset.key_for_function(F::RightStickUp), Some(Key::ArrowUp));
    assert_eq!(
        preset.key_for_function(F::RightStickRight),
        Some(Key::ArrowRight)
    );
    assert_eq!(preset.key_for_function(F::A), Some(Key::KeyK));
    assert_eq!(preset.key_for_function(F::B), Some(Key::KeyL));
    assert_eq!(preset.key_for_function(F::X), Some(Key::KeyJ));
    assert_eq!(preset.key_for_function(F::Y), Some(Key::KeyI));
    assert_eq!(preset.key_for_function(F::DPadUp), Some(Key::KeyT));
    assert_eq!(preset.key_for_function(F::DPadDown), Some(Key::KeyG));
    assert_eq!(preset.key_for_function(F::DPadLeft), Some(Key::KeyF));
    assert_eq!(preset.key_for_function(F::DPadRight), Some(Key::KeyH));
    assert_eq!(preset.key_for_function(F::LeftBumper), Some(Key::KeyQ));
    assert_eq!(preset.key_for_function(F::RightBumper), Some(Key::KeyE));
    assert_eq!(preset.key_for_function(F::LeftTrigger), Some(Key::Digit1));
    assert_eq!(preset.key_for_function(F::RightTrigger), Some(Key::Digit2));
    assert_eq!(preset.key_for_function(F::Back), Some(Key::Tab));
    assert_eq!(preset.key_for_function(F::Start), Some(Key::Enter));
    assert_eq!(
        preset.key_for_function(F::LeftStickPress),
        Some(Key::ShiftLeft)
    );
    assert_eq!(
        preset.key_for_function(F::RightStickPress),
        Some(Key::ShiftRight)
    );
}

#[test]
fn preset_bind_replaces_the_key_for_a_function() {
    let mut preset = preset("p1", &[(F::A, Key::KeyW)]);
    preset.bind(F::A, Key::Space);
    assert_eq!(preset.bindings.len(), 1);
    assert_eq!(preset.key_for_function(F::A), Some(Key::Space));
}

#[test]
fn preset_unbind_removes_only_that_function() {
    let mut preset = preset("p1", &[(F::A, Key::KeyW), (F::B, Key::KeyE)]);
    assert_eq!(preset.unbind(F::A), Some(Key::KeyW));
    assert_eq!(preset.function_for_key(Key::KeyW), None);
    assert_eq!(preset.function_for_key(Key::KeyE), Some(F::B));
}

#[test]
fn identifiers_reject_empty_values() {
    assert_eq!(PresetId::new(""), None);
    assert_eq!(PresetId::new("   "), None);
    assert_eq!(PhysicalKeyboardId::new(""), None);
    assert!(PresetId::new("my-preset").is_some());
}

// ---------- validation (T017) ----------

#[test]
fn validation_accepts_the_default_configuration() {
    assert_eq!(
        validation::validate_configuration(&Configuration::default()),
        Ok(())
    );
}

#[test]
fn validation_rejects_same_key_twice_in_one_preset() {
    let bad = preset("p1", &[(F::A, Key::KeyW), (F::B, Key::KeyW)]);
    assert_eq!(
        validation::validate_preset(&bad),
        Err(ValidationError::DuplicateKeyInPreset {
            preset_id: PresetId::new("p1").unwrap(),
            key: Key::KeyW,
            first: F::A,
            second: F::B,
        })
    );
}

#[test]
fn validation_rejects_same_function_twice_in_one_preset() {
    let bad = preset("p1", &[(F::A, Key::KeyW), (F::A, Key::KeyE)]);
    assert_eq!(
        validation::validate_preset(&bad),
        Err(ValidationError::DuplicateFunctionInPreset {
            function: F::A,
            preset_id: PresetId::new("p1").unwrap(),
        })
    );
}

#[test]
fn validation_rejects_same_key_on_one_keyboard_across_slots() {
    let slots = vec![
        slot_with(SlotId::ALL[0], Some("keyboard-1"), "p1"),
        slot_with(SlotId::ALL[1], Some("keyboard-1"), "p2"),
        Slot::unassigned(SlotId::ALL[2]),
        Slot::unassigned(SlotId::ALL[3]),
    ];
    let configuration = config_with(
        slots,
        vec![
            preset("p1", &[(F::A, Key::KeyW)]),
            preset("p2", &[(F::B, Key::KeyW)]),
        ],
    );
    assert_eq!(
        validation::validate_configuration(&configuration),
        Err(ValidationError::OverlappingKeyAcrossSlots {
            keyboard_id: PhysicalKeyboardId::new("keyboard-1").unwrap(),
            key: Key::KeyW,
            first_slot: SlotId::ALL[0],
            second_slot: SlotId::ALL[1],
            first_function: F::A,
            second_function: F::B,
        })
    );
}

#[test]
fn validation_allows_one_keyboard_split_across_slots_with_disjoint_keys() {
    let slots = vec![
        slot_with(SlotId::ALL[0], Some("keyboard-1"), "p1"),
        slot_with(SlotId::ALL[1], Some("keyboard-1"), "p2"),
        Slot::unassigned(SlotId::ALL[2]),
        Slot::unassigned(SlotId::ALL[3]),
    ];
    let configuration = config_with(
        slots,
        vec![
            preset("p1", &[(F::A, Key::KeyW)]),
            preset("p2", &[(F::B, Key::KeyE)]),
        ],
    );
    assert_eq!(validation::validate_configuration(&configuration), Ok(()));
}

#[test]
fn validation_allows_same_key_on_different_keyboards() {
    let slots = vec![
        slot_with(SlotId::ALL[0], Some("keyboard-1"), "p1"),
        slot_with(SlotId::ALL[1], Some("keyboard-2"), "p1"),
        Slot::unassigned(SlotId::ALL[2]),
        Slot::unassigned(SlotId::ALL[3]),
    ];
    let configuration = config_with(slots, vec![preset("p1", &[(F::A, Key::KeyW)])]);
    assert_eq!(validation::validate_configuration(&configuration), Ok(()));
}

#[test]
fn validation_rejects_same_preset_applied_twice_to_one_keyboard() {
    let slots = vec![
        slot_with(SlotId::ALL[0], Some("keyboard-1"), "p1"),
        slot_with(SlotId::ALL[1], Some("keyboard-1"), "p1"),
        Slot::unassigned(SlotId::ALL[2]),
        Slot::unassigned(SlotId::ALL[3]),
    ];
    let configuration = config_with(slots, vec![preset("p1", &[(F::A, Key::KeyW)])]);
    assert!(matches!(
        validation::validate_configuration(&configuration),
        Err(ValidationError::OverlappingKeyAcrossSlots { .. })
    ));
}

#[test]
fn validation_rejects_assignment_to_an_unknown_preset() {
    let slots = vec![
        slot_with(SlotId::ALL[0], Some("keyboard-1"), "missing"),
        Slot::unassigned(SlotId::ALL[1]),
        Slot::unassigned(SlotId::ALL[2]),
        Slot::unassigned(SlotId::ALL[3]),
    ];
    let configuration = config_with(slots, vec![preset("p1", &[(F::A, Key::KeyW)])]);
    assert_eq!(
        validation::validate_configuration(&configuration),
        Err(ValidationError::UnknownPreset {
            slot: SlotId::ALL[0],
            preset_id: PresetId::new("missing").unwrap(),
        })
    );
}

#[test]
fn validation_rejects_wrong_slot_count() {
    let mut configuration = Configuration::default();
    configuration.slots.pop();
    assert_eq!(
        validation::validate_configuration(&configuration),
        Err(ValidationError::WrongSlotCount { found: 3 })
    );
}

#[test]
fn validation_rejects_duplicate_preset_identifiers() {
    let configuration = config_with(
        unassigned_slots(),
        vec![preset("p1", &[]), preset("p1", &[])],
    );
    assert_eq!(
        validation::validate_configuration(&configuration),
        Err(ValidationError::DuplicatePresetId {
            preset_id: PresetId::new("p1").unwrap(),
        })
    );
}

// ---------- persistence (T018) ----------

#[test]
fn persistence_load_of_missing_file_returns_default_configuration() {
    let dir = TempDir::new("missing-file");
    let path = dir.file("nested").join("config.json");
    let loaded = persistence::load_from(&path).expect("missing file loads as default");
    assert_eq!(loaded, Configuration::default());
}

#[test]
fn persistence_round_trip_preserves_custom_configuration() {
    let dir = TempDir::new("round-trip");
    let path = dir.file("config.json");
    let mut configuration = Configuration::default();
    configuration
        .slot_mut(SlotId::ALL[1])
        .expect("slot exists")
        .assignment = Some(InputAssignment::new(
        Some(PhysicalKeyboardId::new("USB keyboard identity").unwrap()),
        PresetId::default_builtin(),
    ));
    configuration.presets.push(preset(
        "fighter",
        &[(F::A, Key::Space), (F::LeftStickUp, Key::KeyW)],
    ));
    persistence::save_to(&path, &configuration).expect("save succeeds");
    let loaded = persistence::load_from(&path).expect("load succeeds");
    assert_eq!(loaded, configuration);
}

#[test]
fn persistence_second_save_overwrites_the_first() {
    let dir = TempDir::new("overwrite");
    let path = dir.file("config.json");
    persistence::save_to(&path, &Configuration::default()).expect("first save");
    let mut updated = Configuration::default();
    updated.presets[0].name = "Renamed".to_owned();
    persistence::save_to(&path, &updated).expect("second save");
    assert_eq!(persistence::load_from(&path).expect("load"), updated);
}

#[test]
fn persistence_load_of_corrupt_file_errors_and_leaves_it_untouched() {
    let dir = TempDir::new("corrupt");
    let path = dir.file("config.json");
    fs::write(&path, "{ this is not json").expect("write corrupt file");
    let result = persistence::load_from(&path);
    assert!(matches!(result, Err(PersistenceError::Corrupt { .. })));
    assert_eq!(
        fs::read_to_string(&path).expect("read back"),
        "{ this is not json"
    );
}

#[test]
fn persistence_save_rejects_invalid_configuration_without_writing() {
    let dir = TempDir::new("invalid-save");
    let path = dir.file("config.json");
    let mut configuration = Configuration::default();
    configuration.slots.pop();
    let result = persistence::save_to(&path, &configuration);
    assert!(matches!(result, Err(PersistenceError::Invalid { .. })));
    assert!(!path.exists());
}

#[test]
fn persistence_load_rejects_stored_configuration_with_overlap() {
    let dir = TempDir::new("stored-overlap");
    let path = dir.file("config.json");
    let json = r#"{
        "slots": [
            {"id": 0, "assignment": {"keyboard_id": "kb1", "preset_id": "p1"}},
            {"id": 1, "assignment": {"keyboard_id": "kb1", "preset_id": "p2"}},
            {"id": 2, "assignment": null},
            {"id": 3, "assignment": null}
        ],
        "presets": [
            {"id": "p1", "name": "P1", "bindings": [{"function": "A", "key": "KeyW"}]},
            {"id": "p2", "name": "P2", "bindings": [{"function": "B", "key": "KeyW"}]}
        ]
    }"#;
    fs::write(&path, json).expect("write stored config");
    let result = persistence::load_from(&path);
    assert!(matches!(
        result,
        Err(PersistenceError::Invalid {
            source: ValidationError::OverlappingKeyAcrossSlots { .. },
            ..
        })
    ));
}

#[test]
fn config_store_update_autosaves_to_disk() {
    let dir = TempDir::new("autosave");
    let path = dir.file("config.json");
    let mut store = ConfigStore::load_from(&path).expect("store loads default");
    store
        .update(|configuration| {
            configuration
                .slot_mut(SlotId::ALL[0])
                .expect("slot exists")
                .assignment = Some(InputAssignment::new(
                Some(PhysicalKeyboardId::new("keyboard-1").unwrap()),
                PresetId::empty_builtin(),
            ));
        })
        .expect("update saves");
    let reloaded = persistence::load_from(&path).expect("reload from disk");
    assert_eq!(reloaded, *store.configuration());
    assert!(reloaded.assignment(SlotId::ALL[0]).is_some());
}

#[test]
fn config_store_failed_update_leaves_state_and_file_unchanged() {
    let dir = TempDir::new("autosave-rollback");
    let path = dir.file("config.json");
    let mut store = ConfigStore::load_from(&path).expect("store loads default");
    let result = store.update(|configuration| {
        configuration.slots.pop();
    });
    assert!(matches!(result, Err(PersistenceError::Invalid { .. })));
    assert_eq!(store.configuration().slots.len(), 4);
    assert!(!path.exists());
}

#[test]
fn default_config_path_is_multikbd_config_json_in_app_data() {
    let path = persistence::default_config_path().expect("APPDATA path resolves");
    assert_eq!(path.file_name().expect("file name"), "config.json");
    assert_eq!(
        path.parent()
            .and_then(|parent| parent.file_name())
            .expect("parent name"),
        "MultiKbd"
    );
}
