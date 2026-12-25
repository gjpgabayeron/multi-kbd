# Raw Input observer-only in v1; keyboard blocking deferred

V1 uses Windows Raw Input to distinguish physical keyboards and observe their input, without suppressing that input from other applications, because reliable blocking requires a kernel-class driver (such as Interception or a custom signed driver) whose cost and risk should not gate proving the core split-to-pad loop in real games. Blocking is an explicit parity gap with the reference, to be decided after v1 by a driver-feasibility spike.

## Considered Options

- Interception (or custom kernel driver) first, for full reference parity including blocking: rejected for v1 due to driver signing, stability, and maintenance burden before the core loop is proven.

## Consequences

In v1, keys assigned to a Slot also reach the foreground game as ordinary keyboard input; games that listen to both keyboard and controller may double-react. This is a known, accepted gap, not a bug.
