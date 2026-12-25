//! MultiKbd domain core.
//!
//! Pure Rust: no GPUI, no Windows-only dependencies. Slots, Presets,
//! Input Assignments, routing, validation, and persistence live here;
//! platform access sits behind traits defined in this crate (Phase 3).

/// Domain vocabulary shared across the workspace, named after `GLOSSARY.md`.
pub mod glossary {
    /// A real keyboard treated as distinct from every other keyboard
    /// connected to the same computer.
    pub struct PhysicalKeyboard;

    /// One of up to four player positions presenting exactly one
    /// Virtual Controller to a game.
    pub struct Slot;

    /// An Xbox 360 controller presented to Windows and games as if it
    /// were real hardware, driven entirely by keyboard input.
    pub struct VirtualController;

    /// A named, reusable set of assignments from keys to Virtual
    /// Controller functions, applied to a Slot's input.
    pub struct Preset;

    /// One thing a Virtual Controller can report: a button, a trigger,
    /// a D-pad direction, or one direction of a stick.
    pub struct ControllerFunction;

    /// A Slot's binding to exactly one Physical Keyboard identity
    /// together with one Preset.
    pub struct InputAssignment;

    /// The active state in which assigned keyboard input drives the
    /// Virtual Controllers.
    pub struct Emulation;
}
