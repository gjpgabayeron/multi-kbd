# Windows-only v1, Xbox 360 virtual controllers via ViGEmBus

V1 targets Windows 10/11 x64 only and presents up to four Xbox 360 virtual controllers through ViGEmBus (no Guide button), because that is the reference product's target, XInput's four-user limit, and the only stack with mature Rust clients today. The Windows backend is isolated internally, but no non-Windows port is promised; other pad types (e.g. DualShock 4) are post-v1 options.

## Considered Options

- Cross-platform from day one: rejected; the input and virtual-pad backends are Windows-only regardless of the UI toolkit.
- Multiple pad types in v1: rejected; Xbox 360 alone covers the reference behaviour and controller-only games.
