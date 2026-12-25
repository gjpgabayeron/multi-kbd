//! Raw Input enumeration and key event stream (T022).
//!
//! A dedicated pump thread owns a message-only window registered for
//! keyboard Raw Input (`RIDEV_INPUTSINK`, so events arrive while the
//! app is unfocused/background — the T012 requirement — plus
//! `RIDEV_DEVNOTIFY` for replug notifications, observer-only per
//! ADR-0003). The thread forwards each key movement and each
//! device-change notification to the owning [`RawInputSource`], which
//! the device-identity layer ([`crate::device`]) polls without ever
//! blocking.
//!
//! Handles below are raw Win32 device handles as `usize`. They are
//! runtime-only and never cross the platform seam: the device layer
//! maps them onto stable identities (T023) before anything reaches
//! the core.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICELIST, RAWINPUTHEADER, RAWKEYBOARD, RID_DEVICE_INFO, RID_INPUT, RIDEV_DEVNOTIFY,
    RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, PM_NOREMOVE,
    PeekMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassW, TranslateMessage,
    WM_DESTROY, WM_DEVICECHANGE, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT, WNDCLASSW,
};
use windows::core::PCWSTR;

use multikbd_core::Key;
use multikbd_core::platform::PlatformError;

/// `RI_KEY_BREAK` in `RAWKEYBOARD::Flags`: set on key-up.
const RI_KEY_BREAK: u16 = 0x0001;
/// `RI_KEY_E0` in `RAWKEYBOARD::Flags`: the key is an extended key
/// (right-hand modifiers, navigation cluster, numpad Enter, …).
const RI_KEY_E0: u16 = 0x0002;
/// `GetRawInput*` failure return.
const FAILURE: u32 = u32::MAX;
/// Win32 class name for the pump window. Window-class registration is
/// process-global, so later sources reuse the class instead of
/// failing (`ERROR_CLASS_ALREADY_EXISTS`, 1410).
const WINDOW_CLASS: &str = "MultiKbdRawInputSource";

/// What the pump thread reports to its owner.
#[derive(Debug)]
pub(crate) enum RawSourceEvent {
    /// One key movement on one device handle, still in Raw Input terms
    /// (virtual-key code, scancode, flags) for the device layer to map.
    Key {
        /// Raw device handle (`header.hDevice` as `usize`).
        handle: usize,
        /// `RAWKEYBOARD::VKey`.
        vkey: u16,
        /// `RAWKEYBOARD::MakeCode` (scancode).
        make_code: u16,
        /// `RAWKEYBOARD::Flags` (`RI_KEY_BREAK` marks key-up,
        /// `RI_KEY_E0` marks extended keys).
        flags: u16,
    },
    /// The device set may have changed (`WM_INPUT_DEVICE_CHANGE` or
    /// `WM_DEVICECHANGE`); re-enumerate to learn how.
    DevicesChanged,
    /// A single input could not be read. The pump keeps running; the
    /// device layer surfaces this after already-queued events.
    Failed(String),
}

/// The keyboard descriptor tuple from `RID_DEVICE_INFO_KEYBOARD` —
/// part of the T013 identity key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardDescriptor {
    /// `dwType` of the keyboard descriptor.
    pub kind: u32,
    /// `dwSubType` of the keyboard descriptor.
    pub subtype: u32,
    /// `dwNumberOfFunctionKeys`.
    pub function_keys: u32,
    /// `dwNumberOfKeysTotal`.
    pub total_keys: u32,
}

/// One keyboard found by [`enumerate_keyboards`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumeratedKeyboard {
    /// Raw device handle (`hDevice` as `usize`); runtime-only, valid
    /// until the device is removed.
    pub handle: usize,
    /// Full Raw Input device name (for example
    /// `\\?\HID#VID_25A7&PID_FA61&MI_00#…`). The stable part of this
    /// name feeds the T023 identity key; the whole string is kept as
    /// the last-seen name.
    pub name: String,
    /// The `RID_DEVICE_INFO_KEYBOARD` tuple for this device.
    pub descriptor: KeyboardDescriptor,
}

thread_local! {
    /// The pump thread's event sender, reached from its window
    /// procedure (which only ever runs on that thread). `None`
    /// outside the pump thread.
    static SENDER: RefCell<Option<Sender<RawSourceEvent>>> = const { RefCell::new(None) };
}

/// Owns the Raw Input pump thread and its event channel.
///
/// Creating a source registers the pump window and blocks until the
/// pump thread reports ready (or fails, as
/// [`PlatformError::SourceFailed`]). Dropping the source posts
/// `WM_QUIT` to the pump thread and joins it.
pub struct RawInputSource {
    receiver: Receiver<RawSourceEvent>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl RawInputSource {
    /// Start the pump thread and register for keyboard input and
    /// device-change notifications.
    pub fn new() -> Result<Self, PlatformError> {
        let (events_tx, receiver) = std::sync::mpsc::channel::<RawSourceEvent>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, PlatformError>>();
        let thread = std::thread::spawn(move || pump_thread(events_tx, ready_tx));
        // Bounded handshake (SM-004): a pump thread stuck before
        // reporting ready must fail construction, not hang it. On
        // timeout the thread is detached rather than joined — once
        // the receivers are gone its sends fail and it posts itself
        // quit, so it terminates on its own.
        let thread_id = match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(thread_id)) => thread_id,
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(error);
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(PlatformError::SourceFailed {
                    message: "raw input pump thread did not start within 5s".to_owned(),
                });
            }
            Err(RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
                return Err(PlatformError::SourceFailed {
                    message: "raw input pump thread stopped during startup".to_owned(),
                });
            }
        };
        Ok(Self {
            receiver,
            thread_id,
            thread: Some(thread),
        })
    }

    /// The next raw event without blocking, or `Ok(None)` when the
    /// pump has nothing pending. A stopped pump thread is
    /// [`PlatformError::SourceFailed`], never a silent empty result.
    pub(crate) fn poll_event(&mut self) -> Result<Option<RawSourceEvent>, PlatformError> {
        match self.receiver.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(PlatformError::SourceFailed {
                message: "raw input pump thread stopped".to_owned(),
            }),
        }
    }
}

impl Drop for RawInputSource {
    fn drop(&mut self) {
        // Wake the pump thread's message loop and join it. Posting
        // can fail if the thread already exited; the join then
        // returns immediately on its own.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Pump-thread body: build the message-only window, register it,
/// report readiness, then run the message loop until `WM_QUIT`.
fn pump_thread(events: Sender<RawSourceEvent>, ready: Sender<Result<u32, PlatformError>>) {
    let fail = |message: String| {
        let _ = ready.send(Err(PlatformError::SourceFailed { message }));
    };

    let class_name: Vec<u16> = WINDOW_CLASS.encode_utf16().chain([0]).collect();
    let class_name_pc = PCWSTR(class_name.as_ptr());
    let module = match unsafe { GetModuleHandleW(PCWSTR::null()) } {
        Ok(module) => module,
        Err(error) => {
            fail(format!("GetModuleHandleW failed: {error}"));
            return;
        }
    };
    let hinstance = HINSTANCE(module.0);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name_pc,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        let error = std::io::Error::last_os_error();
        // 1410 = ERROR_CLASS_ALREADY_EXISTS: an earlier source in this
        // process registered the same class; creating a window of it
        // still works, so only other failures are fatal.
        if error.raw_os_error() != Some(1410) {
            fail(format!("RegisterClassW failed: {error}"));
            return;
        }
    }

    SENDER.with(|sender| {
        *sender.borrow_mut() = Some(events);
    });

    let hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            class_name_pc,
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(error) => {
            fail(format!("CreateWindowExW (message-only) failed: {error}"));
            return;
        }
    };

    let devices = [RAWINPUTDEVICE {
        usUsagePage: 0x01, // Generic Desktop
        usUsage: 0x06,     // Keyboard
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: hwnd,
    }];
    if let Err(error) =
        unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }
    {
        fail(format!("RegisterRawInputDevices failed: {error}"));
        return;
    }

    let thread_id = unsafe { GetCurrentThreadId() };
    // Force this thread's message queue to exist before reporting
    // ready, so the owner's WM_QUIT post cannot race queue creation.
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }
    if ready.send(Ok(thread_id)).is_err() {
        return;
    }

    loop {
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 == 0 {
            break; // WM_QUIT
        }
        if got.0 == -1 {
            send_event(RawSourceEvent::Failed(format!(
                "GetMessageW failed: {}",
                std::io::Error::last_os_error()
            )));
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Forward one event to the owner; if the owner is gone, quit the pump.
fn send_event(event: RawSourceEvent) {
    let sent = SENDER.with(|sender| match sender.borrow().as_ref() {
        Some(channel) => channel.send(event).is_ok(),
        None => false,
    });
    if !sent {
        unsafe {
            PostQuitMessage(0);
        }
    }
}

/// Parse one `WM_INPUT` into a raw key event. `Err` is a read failure
/// worth surfacing; `Ok(None)` is input that is not a keyboard (this
/// source only registers for keyboards, so it should not happen).
fn parse_input(lparam: LPARAM) -> Result<Option<RawSourceEvent>, String> {
    unsafe {
        let hraw = HRAWINPUT(lparam.0 as *mut c_void);
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut size: u32 = 0;
        if GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size) == FAILURE {
            return Err(format!(
                "GetRawInputData(size) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut buf = vec![0u8; size as usize];
        if GetRawInputData(
            hraw,
            RID_INPUT,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            &mut size,
            header_size,
        ) == FAILURE
        {
            return Err(format!(
                "GetRawInputData(data) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        // `buf` is byte-aligned only, so copy the structs out
        // unaligned. Read the header and the keyboard payload at
        // their own sizes: `RAWINPUT` is larger than a keyboard
        // payload (its union holds the 24-byte `RAWMOUSE`), so reading
        // it whole would overread past this buffer (T012 spike bug).
        if buf.len() < size_of::<RAWINPUTHEADER>() {
            return Err(format!("short raw-input buffer: {} byte(s)", buf.len()));
        }
        let header = std::ptr::read_unaligned(buf.as_ptr().cast::<RAWINPUTHEADER>());
        if header.dwType != RIM_TYPEKEYBOARD.0 {
            return Ok(None);
        }
        let keyboard_offset = size_of::<RAWINPUTHEADER>();
        if buf.len() < keyboard_offset + size_of::<RAWKEYBOARD>() {
            return Err(format!("short keyboard payload: {} byte(s)", buf.len()));
        }
        let keyboard =
            std::ptr::read_unaligned(buf.as_ptr().add(keyboard_offset).cast::<RAWKEYBOARD>());
        Ok(Some(RawSourceEvent::Key {
            handle: header.hDevice.0 as usize,
            vkey: keyboard.VKey,
            make_code: keyboard.MakeCode,
            flags: keyboard.Flags,
        }))
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_INPUT => match parse_input(lparam) {
                Ok(Some(event)) => send_event(event),
                Ok(None) => {}
                Err(message) => send_event(RawSourceEvent::Failed(message)),
            },
            // A keyboard arrived or was removed; the device layer
            // re-enumerates to diff identities (T023).
            WM_INPUT_DEVICE_CHANGE | WM_DEVICECHANGE => {
                send_event(RawSourceEvent::DevicesChanged);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// Every keyboard Raw Input currently reports, with its device name
/// and descriptor.
///
/// A failed query is [`PlatformError::SourceFailed`], never a partial
/// or placeholder list: the device layer retries reconciliation on
/// the next poll rather than announcing a wrong present set.
pub fn enumerate_keyboards() -> Result<Vec<EnumeratedKeyboard>, PlatformError> {
    unsafe {
        let mut count: u32 = 0;
        let first = GetRawInputDeviceList(None, &mut count, size_of::<RAWINPUTDEVICELIST>() as u32);
        if first == FAILURE {
            return Err(source_failed(format!(
                "GetRawInputDeviceList(count) failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        // Retry if the device set grew between the two calls.
        let mut list = Vec::new();
        let mut got = FAILURE;
        for _attempt in 0..3 {
            list = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let mut want = count;
            got = GetRawInputDeviceList(
                Some(list.as_mut_ptr()),
                &mut want,
                size_of::<RAWINPUTDEVICELIST>() as u32,
            );
            if got != FAILURE {
                break;
            }
            count = want.max(count);
        }
        if got == FAILURE {
            return Err(source_failed(format!(
                "GetRawInputDeviceList(list) failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        list.truncate(got as usize);

        let mut keyboards = Vec::new();
        for entry in list {
            if entry.dwType != RIM_TYPEKEYBOARD {
                continue;
            }
            let handle = entry.hDevice.0 as usize;
            let name = device_name(entry.hDevice).map_err(|message| {
                source_failed(format!("device name for handle 0x{handle:x}: {message}"))
            })?;
            let descriptor = device_descriptor(entry.hDevice).ok_or_else(|| {
                source_failed(format!(
                    "keyboard descriptor for handle 0x{handle:x} unavailable"
                ))
            })?;
            keyboards.push(EnumeratedKeyboard {
                handle,
                name,
                descriptor,
            });
        }
        Ok(keyboards)
    }
}

fn source_failed(message: String) -> PlatformError {
    PlatformError::SourceFailed { message }
}

/// Full device name for one handle, or the failure text. Sizes the
/// buffer with generous slack and retries once at the API-reported
/// size (RIDI_DEVICENAME's documented character-count quirk — an
/// undersized buffer corrupts the heap, the T012/T013 spike bug).
fn device_name(handle: HANDLE) -> Result<String, String> {
    unsafe {
        let mut cb: u32 = 0;
        let required = GetRawInputDeviceInfoW(Some(handle), RIDI_DEVICENAME, None, &mut cb);
        if required == FAILURE || cb == 0 {
            return Err(format!("size query: {}", std::io::Error::last_os_error()));
        }
        let mut buf = vec![0u16; (cb / 2) as usize + 64];
        let mut cb_buf = (buf.len() * 2) as u32;
        let mut got = GetRawInputDeviceInfoW(
            Some(handle),
            RIDI_DEVICENAME,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            &mut cb_buf,
        );
        if got == FAILURE {
            buf = vec![0u16; (cb_buf / 2) as usize + 64];
            cb_buf = (buf.len() * 2) as u32;
            got = GetRawInputDeviceInfoW(
                Some(handle),
                RIDI_DEVICENAME,
                Some(buf.as_mut_ptr().cast::<c_void>()),
                &mut cb_buf,
            );
        }
        if got == FAILURE {
            return Err(format!("read: {}", std::io::Error::last_os_error()));
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(String::from_utf16_lossy(&buf[..end]))
    }
}

/// The `RID_DEVICE_INFO_KEYBOARD` tuple for one handle, or `None`
/// when the device is not (or is no longer) a keyboard.
fn device_descriptor(handle: HANDLE) -> Option<KeyboardDescriptor> {
    unsafe {
        let mut info = RID_DEVICE_INFO {
            cbSize: size_of::<RID_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let mut cb = info.cbSize;
        let got = GetRawInputDeviceInfoW(
            Some(handle),
            RIDI_DEVICEINFO,
            Some((&mut info as *mut RID_DEVICE_INFO).cast::<c_void>()),
            &mut cb,
        );
        if got == FAILURE || info.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        let keyboard = info.Anonymous.keyboard;
        Some(KeyboardDescriptor {
            kind: keyboard.dwType,
            subtype: keyboard.dwSubType,
            function_keys: keyboard.dwNumberOfFunctionKeys,
            total_keys: keyboard.dwNumberOfKeysTotal,
        })
    }
}

/// Map one Raw Input key movement onto the core's [`Key`], or `None`
/// when the adapter cannot map it (such keys never reach a Preset,
/// per the core model docs — the device layer drops them silently).
///
/// `vkey` is `RAWKEYBOARD::VKey`, `make_code` the scancode, and
/// `flags` the Raw Input flags (`RI_KEY_E0` distinguishes the
/// right-hand modifiers and numpad Enter from their left/main
/// counterparts; generic Shift is split by scancode: `0x2A` left,
/// `0x36` right).
#[must_use]
pub fn key_from_vkey(vkey: u16, make_code: u16, flags: u16) -> Option<Key> {
    const LETTERS: [Key; 26] = [
        Key::KeyA,
        Key::KeyB,
        Key::KeyC,
        Key::KeyD,
        Key::KeyE,
        Key::KeyF,
        Key::KeyG,
        Key::KeyH,
        Key::KeyI,
        Key::KeyJ,
        Key::KeyK,
        Key::KeyL,
        Key::KeyM,
        Key::KeyN,
        Key::KeyO,
        Key::KeyP,
        Key::KeyQ,
        Key::KeyR,
        Key::KeyS,
        Key::KeyT,
        Key::KeyU,
        Key::KeyV,
        Key::KeyW,
        Key::KeyX,
        Key::KeyY,
        Key::KeyZ,
    ];
    const DIGITS: [Key; 10] = [
        Key::Digit0,
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
        Key::Digit8,
        Key::Digit9,
    ];
    const NUMPAD_DIGITS: [Key; 10] = [
        Key::Numpad0,
        Key::Numpad1,
        Key::Numpad2,
        Key::Numpad3,
        Key::Numpad4,
        Key::Numpad5,
        Key::Numpad6,
        Key::Numpad7,
        Key::Numpad8,
        Key::Numpad9,
    ];
    // F1..F11 only: the core has no F12 variant, so VK_F12 is one of
    // the keys this adapter deliberately cannot map.
    const FUNCTION_KEYS: [Key; 11] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
    ];

    let extended = flags & RI_KEY_E0 != 0;
    Some(match vkey {
        0x41..=0x5A => LETTERS[(vkey - 0x41) as usize],
        0x30..=0x39 => DIGITS[(vkey - 0x30) as usize],
        0x70..=0x7A => FUNCTION_KEYS[(vkey - 0x70) as usize],
        0x60..=0x69 => NUMPAD_DIGITS[(vkey - 0x60) as usize],
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        // VK_CLEAR and VK_DECIMAL both report the numpad decimal point.
        0x0C | 0x6E => Key::NumpadDecimal,
        0x0D => {
            if extended {
                Key::NumpadEnter
            } else {
                Key::Enter
            }
        }
        // VK_SHIFT: split left/right by scancode (0x2A / 0x36); an
        // unexpected scancode falls back to left rather than dropping
        // the key.
        0x10 | 0xA0 | 0xA1 => {
            if vkey == 0xA1 || make_code == 0x36 {
                Key::ShiftRight
            } else {
                Key::ShiftLeft
            }
        }
        0x11 | 0xA2 | 0xA3 => {
            if vkey == 0xA3 || extended {
                Key::ControlRight
            } else {
                Key::ControlLeft
            }
        }
        0x12 | 0xA4 | 0xA5 => {
            if vkey == 0xA5 || extended {
                Key::AltRight
            } else {
                Key::AltLeft
            }
        }
        0x13 => Key::Pause,
        0x14 => Key::CapsLock,
        0x1B => Key::Escape,
        0x20 => Key::Space,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::ArrowLeft,
        0x26 => Key::ArrowUp,
        0x27 => Key::ArrowRight,
        0x28 => Key::ArrowDown,
        0x2C => Key::PrintScreen,
        0x2D => Key::Insert,
        0x2E => Key::Delete,
        0x5B => Key::MetaLeft,
        0x5C => Key::MetaRight,
        0x5D => Key::Menu,
        0x6A => Key::NumpadMultiply,
        0x6B => Key::NumpadAdd,
        0x6D => Key::NumpadSubtract,
        0x6F => Key::NumpadDivide,
        0x90 => Key::NumLock,
        0x91 => Key::ScrollLock,
        // US-layout OEM punctuation; other layouts still produce
        // these virtual-key codes for the same physical positions.
        0xBA => Key::Semicolon,
        0xBB => Key::Equal,
        0xBC => Key::Comma,
        0xBD => Key::Minus,
        0xBE => Key::Period,
        0xBF => Key::Slash,
        0xC0 => Key::Backtick,
        0xDB => Key::BracketLeft,
        0xDC => Key::Backslash,
        0xDD => Key::BracketRight,
        0xDE => Key::Quote,
        _ => return None,
    })
}

/// Whether a Raw Input flags word marks a key-up (`RI_KEY_BREAK`).
#[must_use]
pub fn is_key_up(flags: u16) -> bool {
    flags & RI_KEY_BREAK != 0
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const E0: u16 = RI_KEY_E0;

    #[test]
    fn letters_digits_and_function_keys_map_by_range() {
        assert_eq!(key_from_vkey(0x41, 0x1E, 0), Some(Key::KeyA));
        assert_eq!(key_from_vkey(0x5A, 0x2C, 0), Some(Key::KeyZ));
        assert_eq!(key_from_vkey(0x30, 0x0B, 0), Some(Key::Digit0));
        assert_eq!(key_from_vkey(0x39, 0x0A, 0), Some(Key::Digit9));
        assert_eq!(key_from_vkey(0x70, 0x3B, 0), Some(Key::F1));
        assert_eq!(key_from_vkey(0x7A, 0x57, 0), Some(Key::F11));
        // The core has no F12 variant: deliberately unmappable.
        assert_eq!(key_from_vkey(0x7B, 0x58, 0), None);
    }

    #[test]
    fn modifiers_split_left_and_right() {
        // Shift arrives as generic VK_SHIFT; the scancode splits it.
        assert_eq!(key_from_vkey(0x10, 0x2A, 0), Some(Key::ShiftLeft));
        assert_eq!(key_from_vkey(0x10, 0x36, 0), Some(Key::ShiftRight));
        // Control/Alt split on the E0 extended flag.
        assert_eq!(key_from_vkey(0x11, 0x1D, 0), Some(Key::ControlLeft));
        assert_eq!(key_from_vkey(0x11, 0x1D, E0), Some(Key::ControlRight));
        assert_eq!(key_from_vkey(0x12, 0x38, 0), Some(Key::AltLeft));
        assert_eq!(key_from_vkey(0x12, 0x38, E0), Some(Key::AltRight));
        // Explicit left/right virtual-key codes agree.
        assert_eq!(key_from_vkey(0xA0, 0x2A, 0), Some(Key::ShiftLeft));
        assert_eq!(key_from_vkey(0xA1, 0x36, 0), Some(Key::ShiftRight));
        assert_eq!(key_from_vkey(0xA3, 0x1D, E0), Some(Key::ControlRight));
        assert_eq!(key_from_vkey(0xA5, 0x38, E0), Some(Key::AltRight));
        assert_eq!(key_from_vkey(0x5B, 0x5B, E0), Some(Key::MetaLeft));
        assert_eq!(key_from_vkey(0x5C, 0x5C, E0), Some(Key::MetaRight));
        assert_eq!(key_from_vkey(0x5D, 0x5D, E0), Some(Key::Menu));
    }

    #[test]
    fn enter_splits_main_and_numpad_on_e0() {
        assert_eq!(key_from_vkey(0x0D, 0x1C, 0), Some(Key::Enter));
        assert_eq!(key_from_vkey(0x0D, 0x1C, E0), Some(Key::NumpadEnter));
    }

    #[test]
    fn navigation_and_numpad_keys_map() {
        for (vkey, expected) in [
            (0x21, Key::PageUp),
            (0x22, Key::PageDown),
            (0x23, Key::End),
            (0x24, Key::Home),
            (0x25, Key::ArrowLeft),
            (0x26, Key::ArrowUp),
            (0x27, Key::ArrowRight),
            (0x28, Key::ArrowDown),
            (0x2C, Key::PrintScreen),
            (0x2D, Key::Insert),
            (0x2E, Key::Delete),
        ] {
            assert_eq!(
                key_from_vkey(vkey, 0, E0),
                Some(expected),
                "VK 0x{vkey:02X}"
            );
        }
        assert_eq!(key_from_vkey(0x60, 0x52, 0), Some(Key::Numpad0));
        assert_eq!(key_from_vkey(0x69, 0x4E, 0), Some(Key::Numpad9));
        assert_eq!(key_from_vkey(0x6A, 0x37, 0), Some(Key::NumpadMultiply));
        assert_eq!(key_from_vkey(0x6B, 0x4E, 0), Some(Key::NumpadAdd));
        assert_eq!(key_from_vkey(0x6D, 0x4A, 0), Some(Key::NumpadSubtract));
        assert_eq!(key_from_vkey(0x6F, 0x35, E0), Some(Key::NumpadDivide));
        assert_eq!(key_from_vkey(0x6E, 0x53, 0), Some(Key::NumpadDecimal));
        assert_eq!(key_from_vkey(0x0C, 0x53, 0), Some(Key::NumpadDecimal));
    }

    #[test]
    fn editing_and_oem_punctuation_map() {
        for (vkey, expected) in [
            (0x08, Key::Backspace),
            (0x09, Key::Tab),
            (0x13, Key::Pause),
            (0x14, Key::CapsLock),
            (0x1B, Key::Escape),
            (0x20, Key::Space),
            (0x90, Key::NumLock),
            (0x91, Key::ScrollLock),
            (0xBA, Key::Semicolon),
            (0xBB, Key::Equal),
            (0xBC, Key::Comma),
            (0xBD, Key::Minus),
            (0xBE, Key::Period),
            (0xBF, Key::Slash),
            (0xC0, Key::Backtick),
            (0xDB, Key::BracketLeft),
            (0xDC, Key::Backslash),
            (0xDD, Key::BracketRight),
            (0xDE, Key::Quote),
        ] {
            assert_eq!(key_from_vkey(vkey, 0, 0), Some(expected), "VK 0x{vkey:02X}");
        }
    }

    #[test]
    fn unknown_virtual_key_codes_are_unmappable() {
        assert_eq!(key_from_vkey(0x00, 0, 0), None);
        assert_eq!(key_from_vkey(0xFFFF, 0, 0), None);
        // VK_SEPARATOR has no core Key.
        assert_eq!(key_from_vkey(0x6C, 0, 0), None);
    }

    #[test]
    fn key_up_flag_is_break() {
        assert!(is_key_up(RI_KEY_BREAK));
        assert!(!is_key_up(0));
        assert!(!is_key_up(E0));
    }

    #[test]
    fn enumerate_finds_keyboards_with_names_live() {
        // Live enumeration: on any Windows host this succeeds (the
        // list may legitimately be empty in a bare VM session).
        let keyboards = enumerate_keyboards().expect("enumeration");
        let handles: HashSet<usize> = keyboards.iter().map(|k| k.handle).collect();
        assert_eq!(handles.len(), keyboards.len(), "handles must be distinct");
        for keyboard in &keyboards {
            assert!(!keyboard.name.is_empty(), "name query must succeed");
        }
    }
}
