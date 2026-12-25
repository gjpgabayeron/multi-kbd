//! Controller Functions and the virtual report state they aggregate into.
//!
//! A [`ControllerFunction`] is one thing a Virtual Controller can report
//! (see `GLOSSARY.md`): a button, a trigger, a D-pad direction, or one
//! direction of a stick. There are exactly 24 for the Xbox 360 target
//! used here (ADR-0002): ten buttons (there is no Guide button), two
//! triggers, four directions per stick, and four D-pad directions.
//!
//! Keyboard keys are digital, so the report state is digital too:
//! stick axes always report full deflection, opposing directions on an
//! axis cancel to neutral, and a held trigger reports a full press.

use std::ops::{BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

/// One reportable function of a Virtual Controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ControllerFunction {
    /// Bottom face button.
    A,
    /// Right face button.
    B,
    /// Left face button.
    X,
    /// Top face button.
    Y,
    /// Left bumper.
    LeftBumper,
    /// Right bumper.
    RightBumper,
    /// Back button.
    Back,
    /// Start button.
    Start,
    /// Left stick pressed in (click).
    LeftStickPress,
    /// Right stick pressed in (click).
    RightStickPress,
    /// Left trigger, reported as a full press while held.
    LeftTrigger,
    /// Right trigger, reported as a full press while held.
    RightTrigger,
    /// Left stick pushed fully up.
    LeftStickUp,
    /// Left stick pushed fully down.
    LeftStickDown,
    /// Left stick pushed fully left.
    LeftStickLeft,
    /// Left stick pushed fully right.
    LeftStickRight,
    /// Right stick pushed fully up.
    RightStickUp,
    /// Right stick pushed fully down.
    RightStickDown,
    /// Right stick pushed fully left.
    RightStickLeft,
    /// Right stick pushed fully right.
    RightStickRight,
    /// D-pad up.
    DPadUp,
    /// D-pad down.
    DPadDown,
    /// D-pad left.
    DPadLeft,
    /// D-pad right.
    DPadRight,
}

impl ControllerFunction {
    /// All 24 Controller Functions, in declaration order.
    pub const ALL: [Self; 24] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::LeftBumper,
        Self::RightBumper,
        Self::Back,
        Self::Start,
        Self::LeftStickPress,
        Self::RightStickPress,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftStickUp,
        Self::LeftStickDown,
        Self::LeftStickLeft,
        Self::LeftStickRight,
        Self::RightStickUp,
        Self::RightStickDown,
        Self::RightStickLeft,
        Self::RightStickRight,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
    ];

    /// Stable position of this function within [`Self::ALL`] (0..24).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
            Self::X => 2,
            Self::Y => 3,
            Self::LeftBumper => 4,
            Self::RightBumper => 5,
            Self::Back => 6,
            Self::Start => 7,
            Self::LeftStickPress => 8,
            Self::RightStickPress => 9,
            Self::LeftTrigger => 10,
            Self::RightTrigger => 11,
            Self::LeftStickUp => 12,
            Self::LeftStickDown => 13,
            Self::LeftStickLeft => 14,
            Self::LeftStickRight => 15,
            Self::RightStickUp => 16,
            Self::RightStickDown => 17,
            Self::RightStickLeft => 18,
            Self::RightStickRight => 19,
            Self::DPadUp => 20,
            Self::DPadDown => 21,
            Self::DPadLeft => 22,
            Self::DPadRight => 23,
        }
    }

    /// The function at `index` in [`Self::ALL`], or `None` out of range.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index >= Self::ALL.len() {
            return None;
        }
        Some(Self::ALL[index])
    }
}

/// The digital buttons of a Virtual Controller, as a bit set.
///
/// Bit values follow the Xbox 360 XInput button layout (the target this
/// project presents, ADR-0002), so the Windows adapter in Phase 3 can
/// forward them without remapping. The Guide button is deliberately
/// absent: it is never assigned or reported in v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ButtonSet(u16);

impl ButtonSet {
    /// No button pressed.
    pub const EMPTY: Self = Self(0);
    /// D-pad up.
    pub const DPAD_UP: Self = Self(0x0001);
    /// D-pad down.
    pub const DPAD_DOWN: Self = Self(0x0002);
    /// D-pad left.
    pub const DPAD_LEFT: Self = Self(0x0004);
    /// D-pad right.
    pub const DPAD_RIGHT: Self = Self(0x0008);
    /// Start button.
    pub const START: Self = Self(0x0010);
    /// Back button.
    pub const BACK: Self = Self(0x0020);
    /// Left stick click.
    pub const LEFT_THUMB: Self = Self(0x0040);
    /// Right stick click.
    pub const RIGHT_THUMB: Self = Self(0x0080);
    /// Left bumper.
    pub const LEFT_SHOULDER: Self = Self(0x0100);
    /// Right bumper.
    pub const RIGHT_SHOULDER: Self = Self(0x0200);
    /// A button.
    pub const A: Self = Self(0x1000);
    /// B button.
    pub const B: Self = Self(0x2000);
    /// X button.
    pub const X: Self = Self(0x4000);
    /// Y button.
    pub const Y: Self = Self(0x8000);

    /// The raw button bits.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether every button in `other` is pressed in this set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no button is pressed.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for ButtonSet {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ButtonSet {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// One snapshot of a Virtual Controller's reported state.
///
/// Neutral (nothing held) is all-zero: no buttons, centred sticks, and
/// released triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ControllerReport {
    /// Digital buttons (including D-pad directions) currently pressed.
    pub buttons: ButtonSet,
    /// Left stick horizontal axis: full deflection only.
    pub left_stick_x: i16,
    /// Left stick vertical axis: full deflection only (up is positive).
    pub left_stick_y: i16,
    /// Right stick horizontal axis: full deflection only.
    pub right_stick_x: i16,
    /// Right stick vertical axis: full deflection only (up is positive).
    pub right_stick_y: i16,
    /// Left trigger: `TRIGGER_FULL_PRESS` while held, otherwise 0.
    pub left_trigger: u8,
    /// Right trigger: `TRIGGER_FULL_PRESS` while held, otherwise 0.
    pub right_trigger: u8,
}

impl ControllerReport {
    /// Fully deflected positive axis value (right / up).
    pub const AXIS_MAX: i16 = i16::MAX;
    /// Fully deflected negative axis value (left / down).
    pub const AXIS_MIN: i16 = i16::MIN;
    /// Trigger value reporting a full press.
    pub const TRIGGER_FULL_PRESS: u8 = u8::MAX;

    /// The neutral report: nothing pressed, centred, released.
    pub const NEUTRAL: Self = Self {
        buttons: ButtonSet::EMPTY,
        left_stick_x: 0,
        left_stick_y: 0,
        right_stick_x: 0,
        right_stick_y: 0,
        left_trigger: 0,
        right_trigger: 0,
    };

    /// Aggregate a set of held Controller Functions into a report.
    ///
    /// Opposing directions cancel: holding both directions of one axis
    /// (or one D-pad axis) reports neutral on that axis.
    pub fn from_held_functions(functions: impl IntoIterator<Item = ControllerFunction>) -> Self {
        let mut state = ControllerState::new();
        for function in functions {
            state.press(function);
        }
        state.report()
    }

    /// Whether this report is neutral (nothing is being reported).
    #[must_use]
    pub const fn is_neutral(&self) -> bool {
        self.buttons.is_empty()
            && self.left_stick_x == 0
            && self.left_stick_y == 0
            && self.right_stick_x == 0
            && self.right_stick_y == 0
            && self.left_trigger == 0
            && self.right_trigger == 0
    }
}

/// Tracks which Controller Functions are currently held and aggregates
/// them into a [`ControllerReport`].
///
/// Pressing an already-held function or releasing one that is not held
/// is harmless, which suits event streams that can repeat or race.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ControllerState {
    held: [bool; 24],
}

impl ControllerState {
    /// A state with nothing held.
    #[must_use]
    pub const fn new() -> Self {
        Self { held: [false; 24] }
    }

    /// Mark `function` as held.
    pub const fn press(&mut self, function: ControllerFunction) {
        self.held[function.index()] = true;
    }

    /// Mark `function` as no longer held.
    pub const fn release(&mut self, function: ControllerFunction) {
        self.held[function.index()] = false;
    }

    /// Forget every held function (report returns to neutral).
    pub const fn clear(&mut self) {
        self.held = [false; 24];
    }

    /// Whether `function` is currently held.
    #[must_use]
    pub const fn is_held(&self, function: ControllerFunction) -> bool {
        self.held[function.index()]
    }

    /// How many functions are currently held.
    #[must_use]
    pub fn held_count(&self) -> usize {
        self.held.iter().filter(|held| **held).count()
    }

    /// The currently held functions, in [`ControllerFunction::ALL`] order.
    pub fn held_functions(&self) -> impl Iterator<Item = ControllerFunction> + '_ {
        ControllerFunction::ALL
            .into_iter()
            .filter(|function| self.is_held(*function))
    }

    /// Aggregate the held functions into a report snapshot.
    #[must_use]
    pub fn report(&self) -> ControllerReport {
        use ControllerFunction as F;

        let mut buttons = ButtonSet::EMPTY;
        for (function, button) in [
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
            if self.is_held(function) {
                buttons |= button;
            }
        }
        // Opposing D-pad directions cancel, matching the stick axes.
        if self.is_held(F::DPadUp) && !self.is_held(F::DPadDown) {
            buttons |= ButtonSet::DPAD_UP;
        }
        if self.is_held(F::DPadDown) && !self.is_held(F::DPadUp) {
            buttons |= ButtonSet::DPAD_DOWN;
        }
        if self.is_held(F::DPadLeft) && !self.is_held(F::DPadRight) {
            buttons |= ButtonSet::DPAD_LEFT;
        }
        if self.is_held(F::DPadRight) && !self.is_held(F::DPadLeft) {
            buttons |= ButtonSet::DPAD_RIGHT;
        }

        ControllerReport {
            buttons,
            left_stick_x: axis(
                self.is_held(F::LeftStickRight),
                self.is_held(F::LeftStickLeft),
            ),
            left_stick_y: axis(self.is_held(F::LeftStickUp), self.is_held(F::LeftStickDown)),
            right_stick_x: axis(
                self.is_held(F::RightStickRight),
                self.is_held(F::RightStickLeft),
            ),
            right_stick_y: axis(
                self.is_held(F::RightStickUp),
                self.is_held(F::RightStickDown),
            ),
            left_trigger: if self.is_held(F::LeftTrigger) {
                ControllerReport::TRIGGER_FULL_PRESS
            } else {
                0
            },
            right_trigger: if self.is_held(F::RightTrigger) {
                ControllerReport::TRIGGER_FULL_PRESS
            } else {
                0
            },
        }
    }
}

/// Full deflection in one direction, cancelling to neutral when both
/// opposing directions are held (or neither is).
const fn axis(positive_held: bool, negative_held: bool) -> i16 {
    match (positive_held, negative_held) {
        (true, false) => ControllerReport::AXIS_MAX,
        (false, true) => ControllerReport::AXIS_MIN,
        _ => 0,
    }
}
