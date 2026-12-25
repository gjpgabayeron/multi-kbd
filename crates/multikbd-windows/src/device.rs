//! Device-identity mapping over Raw Input (T023).
//!
//! [`DeviceKeyboardSource`] wraps the Raw Input stream
//! ([`crate::raw_input`]) and implements the core's
//! `KeyboardEventSource` seam. Raw device handles change on every
//! replug (T013), so keyboards are tracked by the best-effort
//! identity key instead: the port-independent prefix of the device
//! name plus the keyboard descriptor tuple. The full last-seen
//! device name is stored alongside each identity in memory (never
//! persisted; handles are runtime-only).
//!
//! Two identical-model keyboards share one identity key and so
//! appear as a single entry — the documented ambiguity whose remedy
//! is manual reassignment. Presence events are emitted exactly when
//! the set of identities changes: a replug that keeps an identity
//! (even on a new handle) emits nothing, a second twin handle emits
//! no second `KeyboardAdded`, and removing one twin handle while the
//! other remains emits no `KeyboardRemoved`. A key whose handle a
//! fresh enumeration still cannot place is dropped: it cannot be
//! attributed to an identity, and enumeration itself succeeded, so
//! no `SourceFailed` is raised for it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use multikbd_core::PhysicalKeyboardId;
use multikbd_core::platform::{KeyboardEvent, KeyboardEventSource, PlatformError};

use crate::raw_input::{
    EnumeratedKeyboard, KeyboardDescriptor, RawInputSource, RawSourceEvent, enumerate_keyboards,
    is_key_up, key_from_vkey,
};

/// The port-independent prefix of a Raw Input device name.
///
/// HID device paths look like
/// `\\?\HID#VID_25A7&PID_FA61&MI_00#8&<instance>…`: everything
/// through the `VID_…&PID_…&MI_…` segment identifies the device
/// model, and the instance segment after it is port-dependent.
/// Other paths (for example the built-in ACPI keyboard,
/// `\\?\ACPI#DLLK09E1#<instance>`) use the generic fallback from
/// the T013 review: strip the last `#` segment (the parent-instance
/// segment). A name without `#` is its own prefix.
fn identity_prefix(name: &str) -> &str {
    let Some(first_hash) = name.find('#') else {
        return name;
    };
    let rest = &name[first_hash + 1..];
    let second_segment_end = rest.find('#').map_or(rest.len(), |i| first_hash + 1 + i);
    let second_segment = &name[first_hash + 1..second_segment_end];
    if second_segment.contains("VID_") {
        &name[..second_segment_end]
    } else {
        // Live paths end with an interface-GUID segment
        // (`…#{884b96c3-…}`): strip that first, otherwise the
        // last-segment strip below would remove only the GUID and
        // keep the port-dependent instance segment.
        let without_guid = match name.rfind('#') {
            Some(last_hash) if name[last_hash + 1..].starts_with('{') => &name[..last_hash],
            _ => name,
        };
        match without_guid.rfind('#') {
            Some(last_hash) => &without_guid[..last_hash],
            None => without_guid,
        }
    }
}

/// The T013 identity key for one enumerated keyboard: name prefix
/// plus descriptor tuple (`|k<kind>:<subtype>:<fkeys>:<total>`, or
/// `|kunknown` when no descriptor was read).
fn identity_key(name: &str, descriptor: Option<&KeyboardDescriptor>) -> String {
    let descriptor_part = match descriptor {
        Some(d) => format!(
            "{}:{}:{}:{}",
            d.kind, d.subtype, d.function_keys, d.total_keys
        ),
        None => "unknown".to_owned(),
    };
    format!("{}|k{}", identity_prefix(name), descriptor_part)
}

/// The [`PhysicalKeyboardId`] for one enumerated keyboard.
fn physical_id(keyboard: &EnumeratedKeyboard) -> PhysicalKeyboardId {
    // The key always carries the `|k…` suffix, so it is never empty
    // or whitespace-only and `new` cannot reject it.
    PhysicalKeyboardId::new(identity_key(&keyboard.name, Some(&keyboard.descriptor)))
        .expect("identity key is never empty")
}

/// Distinct identities of an enumeration, in enumeration order.
fn dedupe_ids(enumerated: &[EnumeratedKeyboard]) -> Vec<PhysicalKeyboardId> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for keyboard in enumerated {
        let id = physical_id(keyboard);
        if seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    ids
}

/// Presence diff between two handle→identity listings, as
/// `(removed, added)` identity lists. Removed identities keep their
/// old-list order, added ones their new-list order; each identity
/// appears at most once per list, and an identity present on any
/// handle in both listings produces no event (handle changes and
/// twin handles are invisible here, by design).
fn diff_presence(
    old: &[(usize, PhysicalKeyboardId)],
    new: &[(usize, PhysicalKeyboardId)],
) -> (Vec<PhysicalKeyboardId>, Vec<PhysicalKeyboardId>) {
    let old_ids: HashSet<&PhysicalKeyboardId> = old.iter().map(|(_, id)| id).collect();
    let new_ids: HashSet<&PhysicalKeyboardId> = new.iter().map(|(_, id)| id).collect();

    let mut removed = Vec::new();
    let mut seen = HashSet::new();
    for (_, id) in old {
        if !new_ids.contains(id) && seen.insert(id.clone()) {
            removed.push(id.clone());
        }
    }
    let mut added = Vec::new();
    let mut seen = HashSet::new();
    for (_, id) in new {
        if !old_ids.contains(id) && seen.insert(id.clone()) {
            added.push(id.clone());
        }
    }
    (removed, added)
}

/// The raw event pump the device layer polls. Production uses
/// [`RawInputSource`]; the private seam exists so the poll/reconcile
/// transitions can be driven deterministically in tests (SM-002 in
/// `docs/audits/raw-input-device-state-machine-audit-2026-12-26.md`).
trait RawEventPump {
    /// Next raw event without blocking, or `Ok(None)` when idle.
    fn poll_raw_event(&mut self) -> Result<Option<RawSourceEvent>, PlatformError>;
}

impl RawEventPump for RawInputSource {
    fn poll_raw_event(&mut self) -> Result<Option<RawSourceEvent>, PlatformError> {
        self.poll_event()
    }
}

/// `KeyboardEventSource` over Raw Input devices.
///
/// Construction registers the Raw Input pump first (so no change is
/// missed), then enumerates: keyboards already present are queued
/// as `KeyboardAdded` events, one per distinct identity.
pub struct DeviceKeyboardSource {
    raw: Box<dyn RawEventPump>,
    /// Enumeration source (production: [`enumerate_keyboards`]);
    /// injectable for deterministic reconcile tests.
    enumerate: Box<dyn Fn() -> Result<Vec<EnumeratedKeyboard>, PlatformError>>,
    /// Stream truth: handles the polled stream has announced,
    /// in enumeration order. `present_keyboards` snapshots are
    /// tracked separately and may run ahead of this list.
    announced: Vec<(usize, PhysicalKeyboardId)>,
    /// Full last-seen device name per identity (T013 storage).
    last_seen_name: HashMap<PhysicalKeyboardId, String>,
    /// Last successful snapshot, returned by `present_keyboards`
    /// when a fresh enumeration fails (the failure itself surfaces
    /// from polling, never disguised as an empty present set).
    snapshot_cache: Mutex<Vec<PhysicalKeyboardId>>,
    /// Synthesised presence/key events waiting to be polled, in
    /// occurrence order.
    pending: VecDeque<KeyboardEvent>,
    /// A device change (or a key from an unannounced handle) means
    /// the announced list must be reconciled against a fresh
    /// enumeration before further events are emitted.
    reconcile_pending: bool,
    /// A key from an unannounced handle, held until reconciliation
    /// has announced (or rejected) that handle.
    deferred_key: Option<RawSourceEvent>,
    /// A pump failure to surface once queued events have drained.
    deferred_error: Option<PlatformError>,
}

impl DeviceKeyboardSource {
    /// Create the source: start the Raw Input pump, enumerate the
    /// keyboards present now, and queue a `KeyboardAdded` for each
    /// distinct identity.
    pub fn new() -> Result<Self, PlatformError> {
        // Pump first, then enumerate: registering before the initial
        // enumeration means a change in between arrives as a
        // notification and reconciles instead of being missed.
        let raw = RawInputSource::new()?;
        let enumerated = enumerate_keyboards()?;
        Ok(Self::assemble(
            Box::new(raw),
            Box::new(enumerate_keyboards),
            enumerated,
        ))
    }

    /// Seed the stream state from an initial enumeration: every
    /// handle announced, one queued `KeyboardAdded` per distinct
    /// identity, snapshot primed.
    fn assemble(
        raw: Box<dyn RawEventPump>,
        enumerate: Box<dyn Fn() -> Result<Vec<EnumeratedKeyboard>, PlatformError>>,
        enumerated: Vec<EnumeratedKeyboard>,
    ) -> Self {
        let mut last_seen_name = HashMap::new();
        let mut announced = Vec::with_capacity(enumerated.len());
        for keyboard in &enumerated {
            let id = physical_id(keyboard);
            last_seen_name.insert(id.clone(), keyboard.name.clone());
            announced.push((keyboard.handle, id));
        }
        let pending = dedupe_ids(&enumerated)
            .into_iter()
            .map(|keyboard_id| KeyboardEvent::KeyboardAdded { keyboard_id })
            .collect::<VecDeque<_>>();
        let snapshot = dedupe_ids(&enumerated);

        Self {
            raw,
            enumerate,
            announced,
            last_seen_name,
            snapshot_cache: Mutex::new(snapshot),
            pending,
            reconcile_pending: false,
            deferred_key: None,
            deferred_error: None,
        }
    }

    /// The full last-seen Raw Input device name for an identity, if
    /// this source has seen one. For diagnostics and pickers; the
    /// identity itself is the stable part of the name, this is only
    /// the most recent full form.
    pub fn device_name(&self, keyboard_id: &PhysicalKeyboardId) -> Option<&str> {
        self.last_seen_name.get(keyboard_id).map(String::as_str)
    }

    /// Re-enumerate and emit the presence changes since the announced
    /// list. Removals are queued before additions. On failure the
    /// announced state is left untouched so the caller can retry.
    fn reconcile(&mut self) -> Result<(), PlatformError> {
        let enumerated = (self.enumerate)()?;
        let new_announced: Vec<(usize, PhysicalKeyboardId)> = enumerated
            .iter()
            .map(|keyboard| (keyboard.handle, physical_id(keyboard)))
            .collect();
        let (removed, added) = diff_presence(&self.announced, &new_announced);
        for keyboard_id in removed {
            self.pending
                .push_back(KeyboardEvent::KeyboardRemoved { keyboard_id });
        }
        for keyboard_id in added {
            self.pending
                .push_back(KeyboardEvent::KeyboardAdded { keyboard_id });
        }
        for keyboard in &enumerated {
            self.last_seen_name
                .insert(physical_id(keyboard), keyboard.name.clone());
        }
        *self
            .snapshot_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = dedupe_ids(&enumerated);
        self.announced = new_announced;
        Ok(())
    }

    fn announced_id(&self, handle: usize) -> Option<PhysicalKeyboardId> {
        self.announced
            .iter()
            .find(|(h, _)| *h == handle)
            .map(|(_, id)| id.clone())
    }

    /// Push one attributed key event, dropping keys the adapter
    /// cannot map (they never reach the core, per the model docs).
    fn push_key(&mut self, handle: usize, vkey: u16, make_code: u16, flags: u16) {
        let Some(keyboard_id) = self.announced_id(handle) else {
            return;
        };
        let Some(key) = key_from_vkey(vkey, make_code, flags) else {
            return;
        };
        let event = if is_key_up(flags) {
            KeyboardEvent::KeyUp { keyboard_id, key }
        } else {
            KeyboardEvent::KeyDown { keyboard_id, key }
        };
        self.pending.push_back(event);
    }
}

impl KeyboardEventSource for DeviceKeyboardSource {
    fn present_keyboards(&self) -> Vec<PhysicalKeyboardId> {
        match (self.enumerate)() {
            Ok(enumerated) => {
                let ids = dedupe_ids(&enumerated);
                *self
                    .snapshot_cache
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = ids.clone();
                ids
            }
            // The signature cannot report failure; the last good
            // snapshot is the honest answer here, and the failure
            // itself surfaces as SourceFailed from polling.
            Err(_) => self
                .snapshot_cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
        }
    }

    fn poll_event(&mut self) -> Result<Option<KeyboardEvent>, PlatformError> {
        loop {
            if self.reconcile_pending {
                match self.reconcile() {
                    Ok(()) => self.reconcile_pending = false,
                    Err(error) => {
                        if let Some(event) = self.pending.pop_front() {
                            return Ok(Some(event));
                        }
                        return Err(error);
                    }
                }
                // A held key is emitted only after the presence
                // events its reconciliation produced; if its handle
                // is still unknown after a fresh enumeration it
                // cannot be attributed and is dropped.
                if let Some(RawSourceEvent::Key {
                    handle,
                    vkey,
                    make_code,
                    flags,
                }) = self.deferred_key.take()
                {
                    self.push_key(handle, vkey, make_code, flags);
                }
                continue;
            }

            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            if let Some(error) = self.deferred_error.take() {
                return Err(error);
            }

            match self.raw.poll_raw_event()? {
                None => return Ok(None),
                Some(RawSourceEvent::Failed(message)) => {
                    self.deferred_error = Some(PlatformError::SourceFailed { message });
                }
                Some(RawSourceEvent::DevicesChanged) => {
                    self.reconcile_pending = true;
                }
                Some(
                    key @ RawSourceEvent::Key {
                        handle,
                        vkey,
                        make_code,
                        flags,
                    },
                ) => {
                    if self.announced_id(handle).is_some() {
                        self.push_key(handle, vkey, make_code, flags);
                    } else {
                        // Present when the key moved but not yet
                        // announced in the stream: reconcile first so
                        // its KeyboardAdded precedes the key. A key
                        // whose handle a fresh enumeration still
                        // cannot place is dropped there.
                        debug_assert!(matches!(key, RawSourceEvent::Key { .. }));
                        self.deferred_key = Some(key);
                        self.reconcile_pending = true;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> PhysicalKeyboardId {
        PhysicalKeyboardId::new(text).expect("test id")
    }

    fn descriptor() -> KeyboardDescriptor {
        KeyboardDescriptor {
            kind: 1,
            subtype: 0,
            function_keys: 12,
            total_keys: 101,
        }
    }

    fn enumerated(handle: usize, name: &str) -> EnumeratedKeyboard {
        EnumeratedKeyboard {
            handle,
            name: name.to_owned(),
            descriptor: descriptor(),
        }
    }

    const USB_A: &str = r"\\?\HID#VID_25A7&PID_FA61&MI_00#8&PORT_ONE&0&0000";
    const USB_B: &str = r"\\?\HID#VID_25A7&PID_FA61&MI_00#8&PORT_TWO&0&0000";
    const ACPI: &str = r"\\?\ACPI#DLLK09E1#4&21C4739&0";

    #[test]
    fn identity_prefix_keeps_model_and_drops_instance_segment() {
        assert_eq!(identity_prefix(USB_A), r"\\?\HID#VID_25A7&PID_FA61&MI_00");
        assert_eq!(identity_prefix(ACPI), r"\\?\ACPI#DLLK09E1");
        assert_eq!(identity_prefix("KEYBOARD"), "KEYBOARD");
    }

    #[test]
    fn same_model_on_another_port_keeps_its_identity() {
        // The T013 case: device name differs only in the
        // port-dependent instance segment, so the identity holds
        // across the replug that changed the handle.
        assert_eq!(
            identity_key(USB_A, Some(&descriptor())),
            identity_key(USB_B, Some(&descriptor()))
        );
        assert_eq!(
            identity_key(ACPI, Some(&descriptor())),
            identity_key(r"\\?\ACPI#DLLK09E1#5&999&1", Some(&descriptor()))
        );
        // A different descriptor is a different keyboard identity.
        let other = KeyboardDescriptor {
            total_keys: 104,
            ..descriptor()
        };
        assert_ne!(
            identity_key(USB_A, Some(&descriptor())),
            identity_key(USB_A, Some(&other))
        );
    }

    #[test]
    fn guid_suffixed_live_names_keep_their_identity_across_instance_changes() {
        // Live Raw Input names end with an interface-GUID segment
        // (`…#{884b96c3-…}`); the generic fallback must strip the GUID
        // *and* the instance segment before it, or the identity would
        // change with the port-dependent instance (SM-001).
        assert_eq!(
            identity_prefix(
                r"\\?\ACPI#DLLK09E1#4&1c05bbf0&0#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}"
            ),
            r"\\?\ACPI#DLLK09E1"
        );
        assert_eq!(
            identity_key(
                r"\\?\HID#ConvertedDevice&Col01#5&379854aa&0&0000#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}",
                Some(&descriptor())
            ),
            identity_key(
                r"\\?\HID#ConvertedDevice&Col01#5&abcdef01&0&0000#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}",
                Some(&descriptor())
            )
        );
    }

    #[test]
    fn diff_reports_only_identity_set_changes() {
        let a = id("a");
        let b = id("b");
        let c = id("c");
        let d = id("d");

        // Unchanged.
        assert_eq!(
            diff_presence(&[(1, a.clone())], &[(1, a.clone())]),
            (vec![], vec![])
        );
        // Handle changed (replug), identity did not: no events.
        assert_eq!(
            diff_presence(&[(1, a.clone())], &[(9, a.clone())]),
            (vec![], vec![])
        );
        // Arrival and removal.
        assert_eq!(
            diff_presence(&[(1, a.clone())], &[(1, a.clone()), (2, b.clone())]),
            (vec![], vec![b.clone()])
        );
        assert_eq!(
            diff_presence(&[(1, a.clone()), (2, b.clone())], &[(1, a.clone())]),
            (vec![b.clone()], vec![])
        );
        // Replacement: removal listed before the addition.
        assert_eq!(
            diff_presence(&[(1, a.clone())], &[(2, b.clone())]),
            (vec![a.clone()], vec![b.clone()])
        );
        // Multiple changes keep listing order, identities once each.
        assert_eq!(
            diff_presence(
                &[(1, a.clone()), (2, b.clone()), (3, c.clone())],
                &[(4, d.clone()), (5, id("e"))]
            ),
            (
                vec![a.clone(), b.clone(), c.clone()],
                vec![d.clone(), id("e")]
            )
        );
    }

    #[test]
    fn twin_handles_share_one_identity_without_spurious_events() {
        let a = id("a");
        // Second identical-model handle arrives: no second Added.
        assert_eq!(
            diff_presence(&[(1, a.clone())], &[(1, a.clone()), (2, a.clone())]),
            (vec![], vec![])
        );
        // One twin removed, the other remains: no Removed.
        assert_eq!(
            diff_presence(&[(1, a.clone()), (2, a.clone())], &[(2, a.clone())]),
            (vec![], vec![])
        );
        // Last twin removed: one Removed.
        assert_eq!(
            diff_presence(&[(1, a.clone()), (2, a.clone())], &[]),
            (vec![a.clone()], vec![])
        );
    }

    #[test]
    fn dedupe_keeps_first_occurrence_order() {
        let enumerated = vec![
            enumerated(1, USB_A),
            enumerated(2, USB_B), // same identity as USB_A
            enumerated(3, ACPI),
        ];
        let ids = dedupe_ids(&enumerated);
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], physical_id(&enumerated[0]));
        assert_eq!(ids[1], physical_id(&enumerated[2]));
    }

    struct FakePump {
        events: VecDeque<Result<Option<RawSourceEvent>, PlatformError>>,
    }

    impl RawEventPump for FakePump {
        fn poll_raw_event(&mut self) -> Result<Option<RawSourceEvent>, PlatformError> {
            self.events.pop_front().unwrap_or(Ok(None))
        }
    }

    fn raw_key(handle: usize, vkey: u16) -> RawSourceEvent {
        RawSourceEvent::Key {
            handle,
            vkey,
            make_code: 0,
            flags: 0,
        }
    }

    fn test_source(
        pump_events: Vec<Result<Option<RawSourceEvent>, PlatformError>>,
        enumerate_script: Vec<Result<Vec<EnumeratedKeyboard>, PlatformError>>,
        initial: Vec<EnumeratedKeyboard>,
    ) -> DeviceKeyboardSource {
        let script = std::cell::RefCell::new(enumerate_script.into_iter().collect::<VecDeque<_>>());
        DeviceKeyboardSource::assemble(
            Box::new(FakePump {
                events: pump_events.into_iter().collect(),
            }),
            Box::new(move || {
                script
                    .borrow_mut()
                    .pop_front()
                    .expect("enumerate script exhausted")
            }),
            initial,
        )
    }

    #[test]
    fn deferred_key_is_emitted_after_the_added_it_triggered() {
        let kb1 = enumerated(1, USB_A);
        let kb2 = enumerated(2, ACPI);
        let id1 = physical_id(&kb1);
        let id2 = physical_id(&kb2);
        let mut source = test_source(
            vec![Ok(Some(raw_key(2, 0x41)))],
            vec![Ok(vec![enumerated(1, USB_A), enumerated(2, ACPI)])],
            vec![kb1],
        );

        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id1 }))
        );
        // The key arrived before its keyboard was announced; the
        // Added from reconciliation must precede the attributed key.
        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded {
                keyboard_id: id2.clone()
            }))
        );
        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyDown {
                keyboard_id: id2,
                key: multikbd_core::Key::KeyA,
            }))
        );
        assert_eq!(source.poll_event(), Ok(None));
    }

    #[test]
    fn reconcile_failure_surfaces_then_retries_and_drops_the_key() {
        let kb1 = enumerated(1, USB_A);
        let id1 = physical_id(&kb1);
        let mut source = test_source(
            vec![Ok(Some(raw_key(9, 0x41)))],
            vec![
                Err(PlatformError::SourceFailed {
                    message: "boom".to_owned(),
                }),
                Ok(vec![enumerated(1, USB_A)]),
            ],
            vec![kb1],
        );

        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id1 }))
        );
        assert_eq!(
            source.poll_event(),
            Err(PlatformError::SourceFailed {
                message: "boom".to_owned()
            })
        );
        // Retry succeeds; handle 9 is still unknown, so the deferred
        // key is dropped and no event is invented for it.
        assert_eq!(source.poll_event(), Ok(None));
    }

    #[test]
    fn pump_failure_surfaces_after_queued_events_drain() {
        let kb1 = enumerated(1, USB_A);
        let kb2 = enumerated(2, ACPI);
        let id1 = physical_id(&kb1);
        let id2 = physical_id(&kb2);
        let mut source = test_source(
            vec![Ok(Some(RawSourceEvent::Failed(
                "pump parse failed".to_owned(),
            )))],
            vec![],
            vec![kb1, kb2],
        );

        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id1 }))
        );
        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id2 }))
        );
        assert_eq!(
            source.poll_event(),
            Err(PlatformError::SourceFailed {
                message: "pump parse failed".to_owned()
            })
        );
        assert_eq!(source.poll_event(), Ok(None));
    }

    #[test]
    fn pump_death_is_a_sticky_source_failed() {
        let stopped = || {
            Err(PlatformError::SourceFailed {
                message: "raw input pump thread stopped".to_owned(),
            })
        };
        let mut source = test_source(vec![stopped(), stopped()], vec![], vec![]);

        assert_eq!(
            source.poll_event(),
            Err(PlatformError::SourceFailed {
                message: "raw input pump thread stopped".to_owned()
            })
        );
        assert_eq!(
            source.poll_event(),
            Err(PlatformError::SourceFailed {
                message: "raw input pump thread stopped".to_owned()
            })
        );
    }

    #[test]
    fn snapshot_may_run_ahead_without_announcing() {
        let kb1 = enumerated(1, USB_A);
        let kb2 = enumerated(2, ACPI);
        let id1 = physical_id(&kb1);
        let id2 = physical_id(&kb2);
        let mut source = test_source(
            vec![Ok(Some(RawSourceEvent::DevicesChanged))],
            vec![
                Ok(vec![enumerated(1, USB_A), enumerated(2, ACPI)]),
                Ok(vec![enumerated(1, USB_A), enumerated(2, ACPI)]),
            ],
            vec![kb1],
        );

        // The snapshot sees both keyboards immediately…
        assert_eq!(source.present_keyboards(), vec![id1.clone(), id2.clone()]);
        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id1 }))
        );
        // …but the stream still announces the second keyboard itself.
        assert_eq!(
            source.poll_event(),
            Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id: id2 }))
        );
    }

    #[test]
    fn live_source_announces_exactly_the_present_keyboards() {
        // Adaptive: passes with zero keyboards (bare VM session) and
        // on the dev machine with real keyboards, asserting the
        // construction-time Added stream matches the snapshot.
        let mut source = DeviceKeyboardSource::new().expect("live source");
        let mut announced = HashSet::new();
        for _ in 0..4096 {
            match source.poll_event() {
                Ok(Some(KeyboardEvent::KeyboardAdded { keyboard_id })) => {
                    announced.insert(keyboard_id);
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => panic!("poll failed: {error}"),
            }
        }
        let present: HashSet<PhysicalKeyboardId> = source.present_keyboards().into_iter().collect();
        assert_eq!(announced, present);
        for keyboard_id in &present {
            assert!(
                source.device_name(keyboard_id).is_some(),
                "last-seen name stored for {keyboard_id:?}"
            );
        }
    }
}
