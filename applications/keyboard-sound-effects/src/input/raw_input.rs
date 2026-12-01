use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::audio::wasapi::AudioDiagnostics;
use crate::state::config::log_event;
use crate::types::InputAudioEvent;

/// 512-bit fixed bitset for zero-allocation, O(1) physical key state tracking.
/// Bit = 1 means key is currently physically held down.
/// Bit = 0 means key is released.
struct ScancodeBitset {
    bits: [u64; 8], // 8 * 64 = 512 bits
}

impl ScancodeBitset {
    pub const fn new() -> Self {
        Self { bits: [0u64; 8] }
    }

    #[inline(always)]
    pub fn test_and_set(&mut self, scancode: usize) -> bool {
        if scancode >= 512 {
            return false;
        }
        let word = scancode / 64;
        let bit = 1u64 << (scancode % 64);
        let was_set = (self.bits[word] & bit) != 0;
        self.bits[word] |= bit;
        was_set
    }

    #[inline(always)]
    pub fn test_and_clear(&mut self, scancode: usize) -> bool {
        if scancode >= 512 {
            return false;
        }
        let word = scancode / 64;
        let bit = 1u64 << (scancode % 64);
        let was_set = (self.bits[word] & bit) != 0;
        self.bits[word] &= !bit;
        was_set
    }
}

static INITIAL_PRODUCER: Mutex<Option<rtrb::Producer<InputAudioEvent>>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(true);

thread_local! {
    static LISTENER_CONTEXT: RefCell<Option<(rtrb::Producer<InputAudioEvent>, ScancodeBitset)>> = const {
        RefCell::new(None)
    };
}

pub fn spawn_raw_input_thread(
    event_producer: rtrb::Producer<InputAudioEvent>,
    diagnostics: Arc<AudioDiagnostics>,
) -> thread::JoinHandle<()> {
    *INITIAL_PRODUCER.lock().unwrap_or_else(|e| e.into_inner()) = Some(event_producer);

    thread::Builder::new()
        .name("RawInputListener".to_string())
        .spawn(move || {
            run_raw_input_loop(diagnostics);
        })
        .expect("Failed to spawn raw input thread")
}

fn run_raw_input_loop(diagnostics: Arc<AudioDiagnostics>) {
    let producer_opt = INITIAL_PRODUCER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(producer) = producer_opt {
        LISTENER_CONTEXT.with(|ctx| {
            *ctx.borrow_mut() = Some((producer, ScancodeBitset::new()));
        });
    }

    unsafe {
        let hinstance = GetModuleHandleW(null_mut());
        let class_name = to_wide_null("KeyboardSoundStudioRawInput");

        let wnd_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(raw_input_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };

        if RegisterClassExW(&wnd_class) == 0 {
            let err = GetLastError();
            if err != ERROR_CLASS_ALREADY_EXISTS {
                log_event(&format!("[RawInput] RegisterClassExW failed (err={})", err));
                return;
            }
        }

        while RUNNING.load(Ordering::Relaxed) {
            diagnostics.input_active.store(false, Ordering::Relaxed);

            // Top-level unshown window: required for RIDEV_INPUTSINK to receive WM_INPUT reliably
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                null_mut(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );

            if hwnd.is_null() {
                log_event(&format!("[RawInput] CreateWindowExW failed (err={}); retrying...", GetLastError()));
                thread::sleep(Duration::from_millis(500));
                continue;
            }

            // Allow WM_INPUT through User Interface Privilege Isolation (UIPI)
            ChangeWindowMessageFilterEx(hwnd, WM_INPUT, MSGFLT_ALLOW, null_mut());

            // Register Raw Input for Keyboard (Usage Page 0x01, Usage 0x06)
            let rid = RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x06,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };

            let reg_ok = RegisterRawInputDevices(
                &rid,
                1,
                std::mem::size_of::<RAWINPUTDEVICE>() as u32,
            );

            if reg_ok == 0 {
                log_event(&format!("[RawInput] RegisterRawInputDevices failed (err={}); retrying...", GetLastError()));
                DestroyWindow(hwnd);
                thread::sleep(Duration::from_millis(500));
                continue;
            }

            diagnostics.input_active.store(true, Ordering::Relaxed);
            log_event(&format!("[RawInput] Registered successfully with RIDEV_INPUTSINK (HWND={:?})", hwnd));

            let mut msg: MSG = std::mem::zeroed();
            while RUNNING.load(Ordering::Relaxed) {
                let res = GetMessageW(&mut msg, null_mut(), 0, 0);
                if res <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        diagnostics.input_active.store(false, Ordering::Relaxed);
    }
}

unsafe extern "system" fn raw_input_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            // Immediate QPC timestamp right upon WM_INPUT arrival for true measurement
            let mut qpc_now: i64 = 0;
            QueryPerformanceCounter(&mut qpc_now);

            handle_raw_input(lparam, qpc_now as u64);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[inline(always)]
unsafe fn handle_raw_input(lparam: LPARAM, qpc_timestamp: u64) {
    let mut size: u32 = 0;
    GetRawInputData(
        lparam as HRAWINPUT,
        RID_INPUT,
        null_mut(),
        &mut size,
        std::mem::size_of::<RAWINPUTHEADER>() as u32,
    );

    if size == 0 {
        return;
    }

    let capacity = (size as usize).max(std::mem::size_of::<RAWINPUT>());
    let words = (capacity + 7) / 8;
    let mut buffer: [u64; 16] = [0u64; 16]; // Stack allocation for zero heap overhead

    let buf_ptr = if words <= 16 {
        buffer.as_mut_ptr() as *mut std::ffi::c_void
    } else {
        return; // Guard against abnormal large buffers
    };

    let read = GetRawInputData(
        lparam as HRAWINPUT,
        RID_INPUT,
        buf_ptr,
        &mut size,
        std::mem::size_of::<RAWINPUTHEADER>() as u32,
    );

    if read != size {
        return;
    }

    let raw = &*(buf_ptr as *const RAWINPUT);
    if raw.header.dwType != RIM_TYPEKEYBOARD {
        return;
    }

    let kbd = &raw.data.keyboard;

    // Filter synthetic terminal services flags
    if (kbd.Flags as u32 & (RI_KEY_TERMSRV_SET_LED | RI_KEY_TERMSRV_SHADOW)) != 0 {
        return;
    }

    let is_break = (kbd.Flags as u32 & RI_KEY_BREAK) != 0;
    let is_e0 = (kbd.Flags as u32 & RI_KEY_E0) != 0;

    let mut make_code = (kbd.MakeCode as usize) & 0xFF;
    if make_code == 0 && kbd.VKey != 0 {
        make_code = (windows_sys::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW(
            kbd.VKey as u32,
            0, // MAPVK_VK_TO_VSC
        ) as usize) & 0xFF;
    }
    let scancode_index = make_code + if is_e0 { 256 } else { 0 };

    if scancode_index >= 512 {
        return;
    }

    LISTENER_CONTEXT.with(|ctx| {
        let mut borrow = ctx.borrow_mut();
        if let Some((producer, bitset)) = borrow.as_mut() {
            if !is_break {
                // Physical Key Down
                let was_down = bitset.test_and_set(scancode_index);
                if was_down {
                    // Filter OS typematic auto-repeat: if key is already physically pressed,
                    // drop repeat event completely so there is NO continuous sound chatter.
                    return;
                }

                // Push genuine physical downstroke to lock-free SPSC ring buffer
                let _ = producer.push(InputAudioEvent {
                    sound_id: scancode_index as u32,
                    is_down: true,
                    is_repeat: false,
                    qpc_timestamp,
                });
            } else {
                // Physical Key Up (Release)
                let _was_down = bitset.test_and_clear(scancode_index);

                let _ = producer.push(InputAudioEvent {
                    sound_id: scancode_index as u32,
                    is_down: false,
                    is_repeat: false,
                    qpc_timestamp,
                });
            }
        }
    });
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scancode_bitset_repeat_filtering() {
        let mut bitset = ScancodeBitset::new();
        let key_a = 30; // Scancode for 'A'

        // 1. Initial key press: must report was_down = false (sound plays)
        let was_set = bitset.test_and_set(key_a);
        assert!(!was_set, "Initial physical key press must report was_set == false");

        // 2. Continuous key hold (typematic auto-repeats): must report was_down = true (filtered out, zero sound)
        for _ in 0..10 {
            let was_set_repeat = bitset.test_and_set(key_a);
            assert!(was_set_repeat, "Continuous key hold must report was_set == true to drop repeat chatter");
        }

        // 3. Key release: clears bit
        let was_set_release = bitset.test_and_clear(key_a);
        assert!(was_set_release, "Key release must clear active state");

        // 4. Subsequent physical press after release: must report was_down = false again
        let was_set_again = bitset.test_and_set(key_a);
        assert!(!was_set_again, "New press after release must report was_set == false");
    }

    #[test]
    fn test_scancode_bitset_independent_keys() {
        let mut bitset = ScancodeBitset::new();
        let key_w = 17;
        let key_d = 32;

        // Press W
        assert!(!bitset.test_and_set(key_w));
        // Hold W
        assert!(bitset.test_and_set(key_w));

        // Press D while W is held
        assert!(!bitset.test_and_set(key_d));
        // Hold D
        assert!(bitset.test_and_set(key_d));

        // Release W
        assert!(bitset.test_and_clear(key_w));
        // D is still held
        assert!(bitset.test_and_set(key_d));

        // Release D
        assert!(bitset.test_and_clear(key_d));
    }
}
