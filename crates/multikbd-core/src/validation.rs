//! Overlap and structural validation of the stored configuration.
//!
//! The headline rule (glossary: "Overlap is a validation error") has
//! two halves:
//!
//! - the same key may not appear twice in one Preset, and
//! - the same key may not be used on one Physical Keyboard by two
//!   different Slots — which is what makes splitting one keyboard
//!   across Slots safe only when the Presets' keys are disjoint.
//!
//! The same key on *different* Physical Keyboards is fine, as is the
//! same Preset applied to Slots fed by different keyboards.
//! Validation also catches the structural damage a hand-edited or
//! corrupt config file can contain (wrong Slot set, duplicate or empty
//! identifiers, references to Presets that do not exist), so
//! [`crate::persistence`] can refuse to load such a file. The first
//! problem found, in deterministic order, is the one reported.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::controller::ControllerFunction;
use crate::model::{Configuration, Key, PhysicalKeyboardId, Preset, PresetId, SlotId};

/// Why a Preset or configuration is not valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    /// The configuration does not hold exactly four Slots.
    WrongSlotCount {
        /// How many Slots were found.
        found: usize,
    },
    /// A Slot identifier outside `0..4` (only possible via storage).
    InvalidSlotId {
        /// The stored value.
        value: u8,
    },
    /// The same Slot identifier appears more than once.
    DuplicateSlot {
        /// The repeated Slot.
        slot: SlotId,
    },
    /// A Slot identifier is missing from the configuration.
    MissingSlot {
        /// The missing Slot.
        slot: SlotId,
    },
    /// A Preset identifier is empty (only possible via storage).
    EmptyPresetId,
    /// Two Presets share one identifier.
    DuplicatePresetId {
        /// The repeated identifier.
        preset_id: PresetId,
    },
    /// One Preset binds the same Controller Function twice.
    DuplicateFunctionInPreset {
        /// The offending Preset.
        preset_id: PresetId,
        /// The repeated function.
        function: ControllerFunction,
    },
    /// One Preset binds the same key to two Controller Functions.
    DuplicateKeyInPreset {
        /// The offending Preset.
        preset_id: PresetId,
        /// The repeated key.
        key: Key,
        /// First function the key was bound to.
        first: ControllerFunction,
        /// Second function the key was bound to.
        second: ControllerFunction,
    },
    /// An Input Assignment references a Preset that does not exist.
    UnknownPreset {
        /// The Slot holding the dangling reference.
        slot: SlotId,
        /// The missing Preset identifier.
        preset_id: PresetId,
    },
    /// An Input Assignment carries an empty keyboard identity (only
    /// possible via storage).
    EmptyKeyboardId {
        /// The Slot holding the assignment.
        slot: SlotId,
    },
    /// Two Slots use the same key on the same Physical Keyboard.
    OverlappingKeyAcrossSlots {
        /// The shared Physical Keyboard.
        keyboard_id: PhysicalKeyboardId,
        /// The key used by both Slots.
        key: Key,
        /// First Slot (in Slot order) using the key.
        first_slot: SlotId,
        /// Second Slot using the key.
        second_slot: SlotId,
        /// Function the key drives in the first Slot.
        first_function: ControllerFunction,
        /// Function the key drives in the second Slot.
        second_function: ControllerFunction,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongSlotCount { found } => {
                write!(
                    f,
                    "expected exactly {count} Slots, found {found}",
                    count = SlotId::COUNT
                )
            }
            Self::InvalidSlotId { value } => write!(f, "invalid Slot identifier {value}"),
            Self::DuplicateSlot { slot } => write!(f, "{slot} appears more than once"),
            Self::MissingSlot { slot } => write!(f, "{slot} is missing"),
            Self::EmptyPresetId => write!(f, "a Preset has an empty identifier"),
            Self::DuplicatePresetId { preset_id } => {
                write!(f, "Preset identifier '{preset_id}' is used more than once")
            }
            Self::DuplicateFunctionInPreset {
                preset_id,
                function,
            } => write!(f, "Preset '{preset_id}' binds {function:?} more than once"),
            Self::DuplicateKeyInPreset {
                preset_id,
                key,
                first,
                second,
            } => write!(
                f,
                "Preset '{preset_id}' binds key {key:?} to both {first:?} and {second:?}"
            ),
            Self::UnknownPreset { slot, preset_id } => {
                write!(f, "{slot} references unknown Preset '{preset_id}'")
            }
            Self::EmptyKeyboardId { slot } => {
                write!(f, "{slot} has an empty Physical Keyboard identity")
            }
            Self::OverlappingKeyAcrossSlots {
                keyboard_id,
                key,
                first_slot,
                second_slot,
                first_function,
                second_function,
            } => write!(
                f,
                "{first_slot} and {second_slot} both use key {key:?} on the same Physical \
                 Keyboard ({keyboard_id}): {first_function:?} versus {second_function:?}"
            ),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Validate one Preset on its own: no function bound twice, no key
/// bound twice.
pub fn validate_preset(preset: &Preset) -> Result<(), ValidationError> {
    let mut seen_functions: BTreeSet<ControllerFunction> = BTreeSet::new();
    let mut seen_keys: BTreeMap<Key, ControllerFunction> = BTreeMap::new();
    for binding in &preset.bindings {
        if !seen_functions.insert(binding.function) {
            return Err(ValidationError::DuplicateFunctionInPreset {
                preset_id: preset.id.clone(),
                function: binding.function,
            });
        }
        if let Some(first) = seen_keys.insert(binding.key, binding.function) {
            return Err(ValidationError::DuplicateKeyInPreset {
                preset_id: preset.id.clone(),
                key: binding.key,
                first,
                second: binding.function,
            });
        }
    }
    Ok(())
}

/// Validate a whole configuration: Slot structure, Preset validity and
/// identifiers, Input Assignment references, and cross-Slot key overlap
/// per Physical Keyboard.
pub fn validate_configuration(configuration: &Configuration) -> Result<(), ValidationError> {
    validate_slot_structure(configuration)?;

    let mut preset_ids: BTreeSet<PresetId> = BTreeSet::new();
    for preset in &configuration.presets {
        if preset.id.as_str().trim().is_empty() {
            return Err(ValidationError::EmptyPresetId);
        }
        if !preset_ids.insert(preset.id.clone()) {
            return Err(ValidationError::DuplicatePresetId {
                preset_id: preset.id.clone(),
            });
        }
        validate_preset(preset)?;
    }

    // Assignment references must resolve before overlap can be judged.
    for slot in ordered_slots(configuration) {
        if let Some(assignment) = &slot.assignment {
            if let Some(keyboard_id) = &assignment.keyboard_id
                && keyboard_id.as_str().trim().is_empty()
            {
                return Err(ValidationError::EmptyKeyboardId { slot: slot.id });
            }
            if configuration.preset(&assignment.preset_id).is_none() {
                return Err(ValidationError::UnknownPreset {
                    slot: slot.id,
                    preset_id: assignment.preset_id.clone(),
                });
            }
        }
    }

    validate_no_overlap(configuration)
}

/// Exactly the four Slot identifiers, once each, all in range.
fn validate_slot_structure(configuration: &Configuration) -> Result<(), ValidationError> {
    if configuration.slots.len() != SlotId::COUNT {
        return Err(ValidationError::WrongSlotCount {
            found: configuration.slots.len(),
        });
    }
    let mut seen: BTreeSet<SlotId> = BTreeSet::new();
    for slot in &configuration.slots {
        if slot.id.as_u8() >= SlotId::COUNT as u8 {
            return Err(ValidationError::InvalidSlotId {
                value: slot.id.as_u8(),
            });
        }
        if !seen.insert(slot.id) {
            return Err(ValidationError::DuplicateSlot { slot: slot.id });
        }
    }
    for expected in SlotId::ALL {
        if !seen.contains(&expected) {
            return Err(ValidationError::MissingSlot { slot: expected });
        }
    }
    Ok(())
}

/// No key may be used on one Physical Keyboard by two Slots. Entries
/// are recorded per keyboard in Slot order, so the reported pair is
/// deterministic regardless of stored Slot order.
fn validate_no_overlap(configuration: &Configuration) -> Result<(), ValidationError> {
    let mut used: BTreeMap<PhysicalKeyboardId, BTreeMap<Key, (SlotId, ControllerFunction)>> =
        BTreeMap::new();
    for slot in ordered_slots(configuration) {
        let Some(assignment) = &slot.assignment else {
            continue;
        };
        let Some(keyboard_id) = &assignment.keyboard_id else {
            continue;
        };
        let Some(preset) = configuration.preset(&assignment.preset_id) else {
            continue; // already reported by the reference check above
        };
        let keys_for_keyboard = used.entry(keyboard_id.clone()).or_default();
        for binding in &preset.bindings {
            if let Some(&(first_slot, first_function)) = keys_for_keyboard.get(&binding.key) {
                if first_slot != slot.id {
                    return Err(ValidationError::OverlappingKeyAcrossSlots {
                        keyboard_id: keyboard_id.clone(),
                        key: binding.key,
                        first_slot,
                        second_slot: slot.id,
                        first_function,
                        second_function: binding.function,
                    });
                }
                // Same Slot twice can only mean the Preset itself is
                // invalid, which validate_preset has already rejected.
                continue;
            }
            keys_for_keyboard.insert(binding.key, (slot.id, binding.function));
        }
    }
    Ok(())
}

/// The Slots in canonical SlotId order (structure has been validated).
fn ordered_slots(configuration: &Configuration) -> Vec<&crate::model::Slot> {
    SlotId::ALL
        .into_iter()
        .filter_map(|id| configuration.slot(id))
        .collect()
}
