# Keyboard Splitting

Turning keyboard input from one or more **Physical Keyboards** into **Virtual Controllers**, so several players can share one computer in games that expect controllers.

## Language

**Physical Keyboard**:
A real keyboard treated as distinct from every other keyboard connected to the same computer, so its keys can feed a different **Slot** than another keyboard's keys.
_Avoid_: input device, keyboard device

**Slot**:
One of up to four player positions, supplied by assigned keyboard input and presenting exactly one **Virtual Controller** to a game.
_Avoid_: player (reserved for the human, if needed), port, pad

**Virtual Controller**:
An Xbox 360 controller presented to Windows and games as if it were real hardware, driven entirely by keyboard input.
_Avoid_: virtual pad, virtual gamepad, emulator

**Preset**:
A named, reusable set of assignments from keys to **Virtual Controller** functions (buttons, sticks, D-pad, triggers), applied to a **Slot**'s input.
_Avoid_: profile, binding set, layout

**Controller Function**:
One thing a **Virtual Controller** can report: a button, a trigger, a D-pad direction, or one direction of a stick — to which a **Preset** assigns exactly one key.
_Avoid_: Xbox function, control

**Input Assignment**:
A **Slot**'s binding to exactly one **Physical Keyboard** identity together with one **Preset**; the same keyboard may hold assignments in several **Slot**s under different **Preset**s.
_Avoid_: mapping, configuration, setup

**Emulation**:
The active state in which assigned keyboard input drives the **Virtual Controller**s; outside it, no keyboard input reaches any **Virtual Controller**.
_Avoid_: play mode, session
