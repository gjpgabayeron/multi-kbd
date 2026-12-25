//! T012 spike (and T013 observation support): prove Raw Input can
//! distinguish two Physical Keyboards by device, and that events keep
//! arriving with `RIDEV_INPUTSINK` while the app has no visible/focused
//! window. The sink here is a message-only window, which proves
//! background/unfocused delivery; literal minimised-visible-window
//! receipt is deferred to T031 (plan Phase 4).
//!
//! Run it, then:
//! 1. Press keys on each keyboard — every `[input]` line names the exact
//!    device handle it came from. Two keyboards => two device handles.
//! 2. Focus another window / background everything — input must keep
//!    logging (INPUTSINK delivery does not need focus).
//! 3. Unplug and replug a keyboard (for T013): `[device-change]` lines
//!    re-enumerate live. Compare the device name and handle before and
//!    after, same port and different port, and record the outcome in the
//!    plan Progress section.
//!
//! Quit with Esc (any keyboard — logged first) or Ctrl+C.
//!
//! Note (ADR-0003): Raw Input is observer-only in v1. Registering here
//! does not stop keystrokes reaching the focused application.

use std::ffi::c_void;
use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};

/// Flush stdout now: when redirected to a file it may block-buffer, and a
/// `process::exit` / kill would lose the log. Spikes must log reliably.
fn flush_stdout() {
    let _ = std::io::stdout().flush();
}

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICELIST, RAWINPUTHEADER, RAWKEYBOARD, RID_DEVICE_INFO, RID_INPUT, RIDEV_DEVNOTIFY,
    RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    PostQuitMessage, PostThreadMessageW, RegisterClassW, TranslateMessage, UnregisterClassW,
    WM_DESTROY, WM_DEVICECHANGE, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT, WNDCLASSW,
};
use windows::core::{BOOL, PCWSTR};

/// `RI_KEY_BREAK` in `RAWKEYBOARD::Flags`: set on key-up.
const RI_KEY_BREAK: u16 = 0x0001;
/// `VK_ESCAPE`: the documented spike quit key.
const VK_ESCAPE: u16 = 0x1B;
/// `GetRawInput*` failure return.
const FAILURE: u32 = u32::MAX;

/// Main (message-loop) thread id, captured at startup so the console
/// control handler — which runs on a system-created thread — can wake
/// the loop with `PostThreadMessageW(WM_QUIT)`; `PostQuitMessage` from
/// the handler thread would target the wrong queue.
static MAIN_THREAD_ID: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Debug)]
struct DeviceInfo {
    handle: usize,
    kind: u32,
    name: String,
    /// `(dwType, dwSubType, dwNumberOfFunctionKeys, dwNumberOfKeysTotal)`
    /// from `RID_DEVICE_INFO_KEYBOARD` when the device is a keyboard.
    keyboard: Option<(u32, u32, u32, u32)>,
}

fn device_name(handle: HANDLE) -> String {
    unsafe {
        let mut cb: u32 = 0;
        let required = GetRawInputDeviceInfoW(Some(handle), RIDI_DEVICENAME, None, &mut cb);
        if required == FAILURE || cb == 0 {
            return format!("<name query failed: {}>", std::io::Error::last_os_error());
        }
        // `cb` is documented in bytes, but RIDI_DEVICENAME has a long-
        // standing character-count quirk — size with generous slack and
        // pass the real buffer size; an undersized buffer corrupts the heap.
        // If the read still fails (name longer than the slack), the API
        // reports the required size in `cb_buf`: resize and retry once.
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
            return format!("<name read failed: {}>", std::io::Error::last_os_error());
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }
}

fn device_keyboard(handle: HANDLE) -> Option<(u32, u32, u32, u32)> {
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
        Some((
            keyboard.dwType,
            keyboard.dwSubType,
            keyboard.dwNumberOfFunctionKeys,
            keyboard.dwNumberOfKeysTotal,
        ))
    }
}

fn enumerate() -> Vec<DeviceInfo> {
    unsafe {
        let mut count: u32 = 0;
        let first = GetRawInputDeviceList(None, &mut count, size_of::<RAWINPUTDEVICELIST>() as u32);
        if first == FAILURE {
            eprintln!(
                "[enumerate] GetRawInputDeviceList(count) failed: {}",
                std::io::Error::last_os_error()
            );
            return Vec::new();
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
            eprintln!(
                "[enumerate] GetRawInputDeviceList(list) failed: {}",
                std::io::Error::last_os_error()
            );
            return Vec::new();
        }
        list.truncate(got as usize);
        list.into_iter()
            .map(|entry| DeviceInfo {
                handle: entry.hDevice.0 as usize,
                kind: entry.dwType.0,
                name: device_name(entry.hDevice),
                keyboard: device_keyboard(entry.hDevice),
            })
            .collect()
    }
}

fn print_devices(label: &str) {
    let devices = enumerate();
    println!("[enumerate] {label}: {} raw-input device(s)", devices.len());
    for (index, device) in devices.iter().enumerate() {
        let kind = match device.kind {
            0 => "mouse",
            1 => "KEYBOARD",
            2 => "hid",
            _other => "?",
        };
        println!(
            "  #{index} handle=0x{:x} type={kind}({}) name={} keyboard={:?}",
            device.handle, device.kind, device.name, device.keyboard
        );
        flush_stdout();
    }
    flush_stdout();
}

fn handle_input(lparam: LPARAM) {
    unsafe {
        let hraw = HRAWINPUT(lparam.0 as *mut c_void);
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut size: u32 = 0;
        let first = GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size);
        if first == FAILURE {
            eprintln!(
                "[input] GetRawInputData(size) failed: {}",
                std::io::Error::last_os_error()
            );
            return;
        }
        let mut buf = vec![0u8; size as usize];
        let bytes_read = GetRawInputData(
            hraw,
            RID_INPUT,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            &mut size,
            header_size,
        );
        if bytes_read == FAILURE {
            eprintln!(
                "[input] GetRawInputData(data) failed: {}",
                std::io::Error::last_os_error()
            );
            return;
        }
        // `buf` is byte-aligned only, so copy the structs out unaligned.
        // Read the header and the keyboard payload at their own sizes:
        // `RAWINPUT` is larger than a keyboard payload (its union holds
        // the 24-byte `RAWMOUSE`), so reading it whole would overread
        // past this buffer on every keyboard event.
        if buf.len() < size_of::<RAWINPUTHEADER>() {
            eprintln!("[input] short raw-input buffer: {} byte(s)", buf.len());
            return;
        }
        let header = std::ptr::read_unaligned(buf.as_ptr().cast::<RAWINPUTHEADER>());
        let device = header.hDevice.0 as usize;
        if header.dwType != RIM_TYPEKEYBOARD.0 {
            println!(
                "[input] device=0x{device:x} non-keyboard type={}",
                header.dwType
            );
            return;
        }
        let keyboard_offset = size_of::<RAWINPUTHEADER>();
        if buf.len() < keyboard_offset + size_of::<RAWKEYBOARD>() {
            eprintln!("[input] short keyboard payload: {} byte(s)", buf.len());
            return;
        }
        let keyboard =
            std::ptr::read_unaligned(buf.as_ptr().add(keyboard_offset).cast::<RAWKEYBOARD>());
        let direction = if keyboard.Flags & RI_KEY_BREAK != 0 {
            "up"
        } else {
            "down"
        };
        println!(
            "[input] device=0x{device:x} vkey=0x{:04x} make=0x{:02x} flags=0x{:02x} {direction}",
            keyboard.VKey, keyboard.MakeCode, keyboard.Flags
        );
        if keyboard.VKey == VK_ESCAPE && direction == "down" {
            println!(
                "[input] Esc pressed — quitting (close the console or press Ctrl+C otherwise)"
            );
            flush_stdout();
            PostQuitMessage(0);
        }
        flush_stdout();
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
            WM_INPUT => {
                handle_input(lparam);
                LRESULT(0)
            }
            // wParam: GIDC_ARRIVAL = 1, GIDC_REMOVAL = 2; lParam is the
            // device handle that changed.
            WM_INPUT_DEVICE_CHANGE => {
                println!(
                    "[device-change] WM_INPUT_DEVICE_CHANGE wparam={} handle=0x{:x}",
                    wparam.0, lparam.0 as usize
                );
                print_devices("after WM_INPUT_DEVICE_CHANGE");
                LRESULT(0)
            }
            // wParam: DBT_DEVICEARRIVAL = 0x8000,
            // DBT_DEVICEREMOVECOMPLETE = 0x8004.
            WM_DEVICECHANGE => {
                println!("[device-change] WM_DEVICECHANGE wparam=0x{:x}", wparam.0);
                print_devices("after WM_DEVICECHANGE");
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn ctrl_handler(kind: u32) -> BOOL {
    unsafe {
        match kind {
            CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT
            | CTRL_SHUTDOWN_EVENT => {
                // This handler runs on a system-created thread;
                // PostQuitMessage would target that thread's queue, not
                // the message loop. Post WM_QUIT to the main thread.
                let thread_id = MAIN_THREAD_ID.load(Ordering::Relaxed);
                if thread_id != 0
                    && PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)).is_ok()
                {
                    BOOL(1)
                } else {
                    BOOL(0)
                }
            }
            _ => BOOL(0),
        }
    }
}

fn main() {
    MAIN_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);

    // Wide class name, kept alive in this frame for register/create/
    // unregister.
    let class_name: Vec<u16> = "MultiKbdRawInputSpike\0".encode_utf16().collect();
    let class_name_pc = PCWSTR(class_name.as_ptr());

    if let Err(error) = unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), true) } {
        eprintln!("warning: SetConsoleCtrlHandler failed: {error}");
    }

    let module = match unsafe { GetModuleHandleW(PCWSTR::null()) } {
        Ok(module) => module,
        Err(error) => {
            eprintln!("GetModuleHandleW failed: {error}");
            std::process::exit(1);
        }
    };
    let hinstance = HINSTANCE(module.0);

    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name_pc,
        ..Default::default()
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        eprintln!("RegisterClassW failed: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }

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
            eprintln!("CreateWindowExW (message-only) failed: {error}");
            let _ = unsafe { UnregisterClassW(class_name_pc, Some(hinstance)) };
            std::process::exit(1);
        }
    };

    println!(
        "T012 Raw Input spike — message-only sink registered for keyboards + device notifications."
    );
    print_devices("at startup");

    // RIDEV_INPUTSINK: deliver even when unfocused/background — exactly
    // the T012 requirement. RIDEV_DEVNOTIFY: WM_DEVICECHANGE /
    // WM_INPUT_DEVICE_CHANGE on replug (T013 input).
    let devices = [RAWINPUTDEVICE {
        usUsagePage: 0x01, // Generic Desktop
        usUsage: 0x06,     // Keyboard
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: hwnd,
    }];
    if let Err(error) =
        unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }
    {
        eprintln!("RegisterRawInputDevices failed: {error}");
        std::process::exit(1);
    }

    println!(
        "Press keys on each keyboard (device handle must differ). Background the console — events must continue. Press Esc or Ctrl+C to quit."
    );

    let mut msg = MSG::default();
    loop {
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 == 0 {
            break; // WM_QUIT
        }
        if got.0 == -1 {
            eprintln!("GetMessageW failed: {}", std::io::Error::last_os_error());
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = unsafe { UnregisterClassW(class_name_pc, Some(hinstance)) };
    println!("T012 spike exited.");
}
