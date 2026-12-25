//! Domain models: Slots, Presets, and Input Assignments.
//!
//! Terms follow `GLOSSARY.md` exactly: a **Slot** is one of up to four
//! player positions, a **Preset** is a named reusable set of key
//! assignments to Controller Functions, and an **Input Assignment**
//! binds a Slot to one Physical Keyboard identity together with one
//! Preset. Structural rules (overlap and friends) live in
//! [`crate::validation`]; this module only defines the shapes.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::controller::ControllerFunction;

/// A physical keyboard key, named platform-independently.
///
/// Names follow the W3C `KeyboardEvent.code` spellings (`KeyW`,
/// `ArrowUp`, `ShiftLeft`, …); the Windows adapter in Phase 3 maps Raw
/// Input virtual-key codes and scancodes onto these variants. Keys the
/// adapter cannot map are ignored there — they simply never reach a
/// Preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Key {
    /// `A` letter key.
    KeyA,
    /// `B` letter key.
    KeyB,
    /// `C` letter key.
    KeyC,
    /// `D` letter key.
    KeyD,
    /// `E` letter key.
    KeyE,
    /// `F` letter key.
    KeyF,
    /// `G` letter key.
    KeyG,
    /// `H` letter key.
    KeyH,
    /// `I` letter key.
    KeyI,
    /// `J` letter key.
    KeyJ,
    /// `K` letter key.
    KeyK,
    /// `L` letter key.
    KeyL,
    /// `M` letter key.
    KeyM,
    /// `N` letter key.
    KeyN,
    /// `O` letter key.
    KeyO,
    /// `P` letter key.
    KeyP,
    /// `Q` letter key.
    KeyQ,
    /// `R` letter key.
    KeyR,
    /// `S` letter key.
    KeyS,
    /// `T` letter key.
    KeyT,
    /// `U` letter key.
    KeyU,
    /// `V` letter key.
    KeyV,
    /// `W` letter key.
    KeyW,
    /// `X` letter key.
    KeyX,
    /// `Y` letter key.
    KeyY,
    /// `Z` letter key.
    KeyZ,
    /// `0` digit key (top row).
    Digit0,
    /// `1` digit key (top row).
    Digit1,
    /// `2` digit key (top row).
    Digit2,
    /// `3` digit key (top row).
    Digit3,
    /// `4` digit key (top row).
    Digit4,
    /// `5` digit key (top row).
    Digit5,
    /// `6` digit key (top row).
    Digit6,
    /// `7` digit key (top row).
    Digit7,
    /// `8` digit key (top row).
    Digit8,
    /// `9` digit key (top row).
    Digit9,
    /// `F1` function key.
    F1,
    /// `F2` function key.
    F2,
    /// `F3` function key.
    F3,
    /// `F4` function key.
    F4,
    /// `F5` function key.
    F5,
    /// `F6` function key.
    F6,
    /// `F7` function key.
    F7,
    /// `F8` function key.
    F8,
    /// `F9` function key.
    F9,
    /// `F10` function key.
    F10,
    /// `F11` function key.
    F11,
    /// `F12` function key.
    F12,
    /// Space bar.
    Space,
    /// Main `Enter` key.
    Enter,
    /// Numpad `Enter` key.
    NumpadEnter,
    /// `Escape` key.
    Escape,
    /// `Tab` key.
    Tab,
    /// `Backspace` key.
    Backspace,
    /// Up arrow key.
    ArrowUp,
    /// Down arrow key.
    ArrowDown,
    /// Left arrow key.
    ArrowLeft,
    /// Right arrow key.
    ArrowRight,
    /// Left `Shift` key.
    ShiftLeft,
    /// Right `Shift` key.
    ShiftRight,
    /// Left `Control` key.
    ControlLeft,
    /// Right `Control` key.
    ControlRight,
    /// Left `Alt` key.
    AltLeft,
    /// Right `Alt` key.
    AltRight,
    /// Left `Meta` (Windows) key.
    MetaLeft,
    /// Right `Meta` (Windows) key.
    MetaRight,
    /// `CapsLock` key.
    CapsLock,
    /// `NumLock` key.
    NumLock,
    /// `ScrollLock` key.
    ScrollLock,
    /// `PrintScreen` key.
    PrintScreen,
    /// `Pause` key.
    Pause,
    /// `Menu` key.
    Menu,
    /// `-`/`_` key.
    Minus,
    /// `=`/`+` key.
    Equal,
    /// `[`/`{` key.
    BracketLeft,
    /// `]`/`}` key.
    BracketRight,
    /// `\`/`|` key.
    Backslash,
    /// `;`/`:` key.
    Semicolon,
    /// `'`/`"` key.
    Quote,
    /// `,`/`<` key.
    Comma,
    /// `.`/`>` key.
    Period,
    /// `/`/`?` key.
    Slash,
    /// `` ` ``/`~` key.
    Backtick,
    /// `Home` key.
    Home,
    /// `End` key.
    End,
    /// `PageUp` key.
    PageUp,
    /// `PageDown` key.
    PageDown,
    /// `Insert` key.
    Insert,
    /// `Delete` key.
    Delete,
    /// Numpad `0` key.
    Numpad0,
    /// Numpad `1` key.
    Numpad1,
    /// Numpad `2` key.
    Numpad2,
    /// Numpad `3` key.
    Numpad3,
    /// Numpad `4` key.
    Numpad4,
    /// Numpad `5` key.
    Numpad5,
    /// Numpad `6` key.
    Numpad6,
    /// Numpad `7` key.
    Numpad7,
    /// Numpad `8` key.
    Numpad8,
    /// Numpad `9` key.
    Numpad9,
    /// Numpad `+` key.
    NumpadAdd,
    /// Numpad `-` key.
    NumpadSubtract,
    /// Numpad `*` key.
    NumpadMultiply,
    /// Numpad `/` key.
    NumpadDivide,
    /// Numpad `.` key.
    NumpadDecimal,
}

/// Identifier of one of the (at most four) Slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SlotId(u8);

impl SlotId {
    /// How many Slots exist in total.
    pub const COUNT: usize = 4;

    /// All four Slot identifiers, in order.
    pub const ALL: [Self; 4] = [Self(0), Self(1), Self(2), Self(3)];

    /// The Slot for a zero-based `index`, or `None` outside `0..4`.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < Self::COUNT {
            Some(Self(index as u8))
        } else {
            None
        }
    }

    /// Zero-based position of this Slot (`0..4` for valid identifiers).
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The raw stored value. Identifiers deserialized from storage may
    /// be out of range; validation rejects those (see
    /// [`crate::validation`]).
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Slots are numbered from 1 in every user-facing surface.
        write!(f, "Slot {}", self.index() + 1)
    }
}

/// Stable identifier of a Preset within the stored configuration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PresetId(String);

impl PresetId {
    /// Create an identifier, rejecting empty/whitespace-only values.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let value = value.into();
        if value.trim().is_empty() {
            None
        } else {
            Some(Self(value))
        }
    }

    /// The identifier of the built-in Default Preset.
    #[must_use]
    pub fn default_builtin() -> Self {
        Self("builtin-default".to_owned())
    }

    /// The identifier of the built-in Empty Preset.
    #[must_use]
    pub fn empty_builtin() -> Self {
        Self("builtin-empty".to_owned())
    }

    /// The identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PresetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Best-effort identity of one Physical Keyboard.
///
/// The opaque value is the identity key defined by the Phase 1 replug
/// spike (T013: port-independent device-name prefix plus keyboard
/// descriptor tuple, with the full last-seen device name stored
/// alongside by the Phase 3 mapping). The domain core treats it as an
/// opaque string; producing and updating it is the platform layer's job
/// (T023). Device handles are runtime-only and are never stored here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhysicalKeyboardId(String);

impl PhysicalKeyboardId {
    /// Create an identity, rejecting empty/whitespace-only values.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let value = value.into();
        if value.trim().is_empty() {
            None
        } else {
            Some(Self(value))
        }
    }

    /// The identity as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PhysicalKeyboardId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One key assignment: `key` reports `function` while held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PresetBinding {
    /// The Controller Function this binding drives.
    pub function: ControllerFunction,
    /// The key that drives it.
    pub key: Key,
}

impl PresetBinding {
    /// Create a binding of `key` to `function`.
    #[must_use]
    pub const fn new(function: ControllerFunction, key: Key) -> Self {
        Self { function, key }
    }
}

/// A named, reusable set of key assignments to Controller Functions.
///
/// Bindings are stored as a list (not a map) so that a hand-edited or
/// corrupt configuration file with duplicate functions or keys survives
/// loading long enough for validation to reject it explicitly, instead
/// of silently dropping entries during deserialization. A well-formed
/// Preset binds each Controller Function at most once, and no key twice
/// (enforced by [`crate::validation`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    /// Stable identifier, referenced by Input Assignments.
    pub id: PresetId,
    /// User-visible name.
    pub name: String,
    /// Key assignments, in stored order.
    pub bindings: Vec<PresetBinding>,
}

impl Preset {
    /// An empty Preset (no bindings) with the given identity and name.
    #[must_use]
    pub fn new(id: PresetId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            bindings: Vec::new(),
        }
    }

    /// The built-in **Default** Preset: every Controller Function bound
    /// exactly once. The exact keys are recorded in the plan's Progress
    /// section (T016); the layout clusters around WASD (left stick),
    /// the arrow keys (right stick), and the IJKL diamond mirroring the
    /// Xbox face-button layout.
    #[must_use]
    pub fn default_builtin() -> Self {
        use ControllerFunction as F;
        use Key as K;
        let keys = [
            (F::A, K::KeyK),
            (F::B, K::KeyL),
            (F::X, K::KeyJ),
            (F::Y, K::KeyI),
            (F::LeftBumper, K::KeyQ),
            (F::RightBumper, K::KeyE),
            (F::Back, K::Tab),
            (F::Start, K::Enter),
            (F::LeftStickPress, K::ShiftLeft),
            (F::RightStickPress, K::ShiftRight),
            (F::LeftTrigger, K::Digit1),
            (F::RightTrigger, K::Digit2),
            (F::LeftStickUp, K::KeyW),
            (F::LeftStickDown, K::KeyS),
            (F::LeftStickLeft, K::KeyA),
            (F::LeftStickRight, K::KeyD),
            (F::RightStickUp, K::ArrowUp),
            (F::RightStickDown, K::ArrowDown),
            (F::RightStickLeft, K::ArrowLeft),
            (F::RightStickRight, K::ArrowRight),
            (F::DPadUp, K::KeyT),
            (F::DPadDown, K::KeyG),
            (F::DPadLeft, K::KeyF),
            (F::DPadRight, K::KeyH),
        ];
        Self {
            id: PresetId::default_builtin(),
            name: "Default".to_owned(),
            bindings: keys
                .into_iter()
                .map(|(function, key)| PresetBinding::new(function, key))
                .collect(),
        }
    }

    /// The built-in **Empty** Preset: no bindings at all. Applying it is
    /// how a Slot is deliberately left driving nothing.
    #[must_use]
    pub fn empty_builtin() -> Self {
        Self {
            id: PresetId::empty_builtin(),
            name: "Empty".to_owned(),
            bindings: Vec::new(),
        }
    }

    /// Bind `key` to `function`, replacing any previous key for that
    /// function. Whether the resulting Preset is valid (no key used
    /// twice) is for [`crate::validation`] to judge.
    pub fn bind(&mut self, function: ControllerFunction, key: Key) {
        if let Some(binding) = self
            .bindings
            .iter_mut()
            .find(|binding| binding.function == function)
        {
            binding.key = key;
        } else {
            self.bindings.push(PresetBinding::new(function, key));
        }
    }

    /// Remove the binding for `function`, returning its key if present.
    pub fn unbind(&mut self, function: ControllerFunction) -> Option<Key> {
        let position = self
            .bindings
            .iter()
            .position(|binding| binding.function == function)?;
        Some(self.bindings.remove(position).key)
    }

    /// The key bound to `function`, if any.
    #[must_use]
    pub fn key_for_function(&self, function: ControllerFunction) -> Option<Key> {
        self.bindings
            .iter()
            .find(|binding| binding.function == function)
            .map(|binding| binding.key)
    }

    /// The function driven by `key`, if any.
    #[must_use]
    pub fn function_for_key(&self, key: Key) -> Option<ControllerFunction> {
        self.bindings
            .iter()
            .find(|binding| binding.key == key)
            .map(|binding| binding.function)
    }
}

/// A Slot's binding to exactly one Physical Keyboard identity (once one
/// is picked) together with one Preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputAssignment {
    /// The Physical Keyboard feeding this Slot, once picked.
    pub keyboard_id: Option<PhysicalKeyboardId>,
    /// The Preset interpreting that keyboard's keys for this Slot.
    pub preset_id: PresetId,
}

impl InputAssignment {
    /// Create an assignment; `keyboard_id` may still be undecided.
    #[must_use]
    pub fn new(keyboard_id: Option<PhysicalKeyboardId>, preset_id: PresetId) -> Self {
        Self {
            keyboard_id,
            preset_id,
        }
    }

    /// Whether a Physical Keyboard has been picked for this Slot.
    /// Slots without one receive no pads during Emulation (T026).
    #[must_use]
    pub fn has_keyboard(&self) -> bool {
        self.keyboard_id.is_some()
    }
}

/// One player position and its (optional) Input Assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// Which of the four Slots this is.
    pub id: SlotId,
    /// The keyboard + Preset binding, once configured.
    pub assignment: Option<InputAssignment>,
}

impl Slot {
    /// An unassigned Slot with the given identifier.
    #[must_use]
    pub const fn unassigned(id: SlotId) -> Self {
        Self {
            id,
            assignment: None,
        }
    }

    /// The assigned Physical Keyboard, if this Slot has one picked.
    #[must_use]
    pub fn assigned_keyboard(&self) -> Option<&PhysicalKeyboardId> {
        self.assignment
            .as_ref()
            .and_then(|assignment| assignment.keyboard_id.as_ref())
    }
}

/// The complete stored configuration: the four Slots plus every Preset.
///
/// A fresh configuration has four unassigned Slots and the two built-in
/// Presets (Default and Empty). Validity rules live in
/// [`crate::validation`]; this type deliberately allows constructing
/// invalid values so that loading a corrupt file can be reported rather
/// than panic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configuration {
    /// The Slots; a valid configuration holds exactly the four
    /// [`SlotId::ALL`] identifiers, once each.
    pub slots: Vec<Slot>,
    /// Every Preset an Input Assignment may reference.
    pub presets: Vec<Preset>,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            slots: SlotId::ALL.into_iter().map(Slot::unassigned).collect(),
            presets: vec![Preset::default_builtin(), Preset::empty_builtin()],
        }
    }
}

impl Configuration {
    /// The Slot with `id`, if present in this configuration.
    #[must_use]
    pub fn slot(&self, id: SlotId) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.id == id)
    }

    /// The Slot with `id`, mutably, if present.
    pub fn slot_mut(&mut self, id: SlotId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|slot| slot.id == id)
    }

    /// The Preset with `id`, if present in this configuration.
    #[must_use]
    pub fn preset(&self, id: &PresetId) -> Option<&Preset> {
        self.presets.iter().find(|preset| &preset.id == id)
    }

    /// The Preset with `id`, mutably, if present.
    pub fn preset_mut(&mut self, id: &PresetId) -> Option<&mut Preset> {
        self.presets.iter_mut().find(|preset| &preset.id == id)
    }

    /// The Input Assignment of the Slot with `id`, if that Slot exists
    /// and is configured.
    #[must_use]
    pub fn assignment(&self, id: SlotId) -> Option<&InputAssignment> {
        self.slot(id).and_then(|slot| slot.assignment.as_ref())
    }
}
