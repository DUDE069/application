#![windows_subsystem = "windows"]

use std::sync::{Arc, RwLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};

use keyboard_sound_studio::audio::sample_loader::LoadedSoundpack;
use keyboard_sound_studio::audio::wasapi::{spawn_audio_engine, AudioDiagnostics};
use keyboard_sound_studio::input::raw_input::spawn_raw_input_thread;
use keyboard_sound_studio::state::config::{get_app_dir, load_config, to_wide_null};
use keyboard_sound_studio::types::{EngineCommand, InputAudioEvent};
use keyboard_sound_studio::ui::window::run_ui_loop;

fn is_elevated() -> bool {
    unsafe {
        let mut token = std::ptr::null_mut();
        if windows_sys::Win32::System::Threading::OpenProcessToken(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            windows_sys::Win32::Security::TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return false;
        }
        let mut elevation = windows_sys::Win32::Security::TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0;
        let ok = windows_sys::Win32::Security::GetTokenInformation(
            token,
            windows_sys::Win32::Security::TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<windows_sys::Win32::Security::TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        windows_sys::Win32::Foundation::CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn relaunch_elevated() -> bool {
    if let Ok(exe_path) = std::env::current_exe() {
        let exe_str = exe_path.to_string_lossy().to_string();
        let exe_wide = to_wide_null(&exe_str);
        let verb_wide = to_wide_null("runas");
        let args: Vec<String> = std::env::args().skip(1).collect();
        let args_str = args.join(" ");
        let args_wide = to_wide_null(&args_str);

        unsafe {
            let res = windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb_wide.as_ptr(),
                exe_wide.as_ptr(),
                if args.is_empty() {
                    std::ptr::null()
                } else {
                    args_wide.as_ptr()
                },
                std::ptr::null(),
                SW_SHOW,
            );
            (res as usize) > 32
        }
    } else {
        false
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let is_admin = is_elevated();
    let no_elevate = args.iter().any(|arg| arg == "--no-elevate");

    // 0. Game compatibility elevation guard:
    // Anti-cheat protected games like Genshin Impact run with Administrator privileges.
    // Windows UIPI blocks lower-integrity processes from receiving keyboard Raw Input.
    // If not elevated and not explicitly disabled, prompt for elevation.
    if !is_admin && !no_elevate {
        if relaunch_elevated() {
            return;
        }
    }

    // 1. Single-instance guard: if already running, bring existing window to front & exit cleanly
    unsafe {
        let mutex_name = to_wide_null("Local\\KeyboardSoundStudioSingletonMutex");
        let _h_mutex = CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let class_name = to_wide_null("KeyboardSoundStudioMainWnd");
            let existing_hwnd = FindWindowW(class_name.as_ptr(), std::ptr::null_mut());
            if !existing_hwnd.is_null() {
                ShowWindow(existing_hwnd, SW_SHOW);
                ShowWindow(existing_hwnd, SW_RESTORE);
                SetForegroundWindow(existing_hwnd);
            }
            return;
        }
    }

    // 2. Anchor current working directory to executable folder (crucial for autostart from System32)
    let app_dir = get_app_dir();
    let _ = std::env::set_current_dir(&app_dir);

    // 3. Check startup arguments for background / tray mode
    let start_minimized = args.iter().any(|arg| {
        arg == "--minimized" || arg == "--tray" || arg == "--background" || arg == "-m"
    });

    // 4. Load Configuration
    let config = load_config();

    // 5. Preload and Decode Active Soundpack from app directory
    let soundpack_path = app_dir.join("soundpacks").join(&config.active_soundpack);

    let soundpack = match LoadedSoundpack::load_pack(&soundpack_path, 48000) {
        Ok(sp) => sp,
        Err(e) => {
            eprintln!("[Init] Warning: Could not load default soundpack: {}. Falling back to empty.", e);
            LoadedSoundpack {
                name: "Fallback Empty".to_string(),
                buffers: Vec::new(),
                key_map: std::collections::HashMap::new(),
                scancode_map: std::array::from_fn(|_| Default::default()),
                default_press_idx: 0,
                default_release_idx: 0,
            }
        }
    };

    let soundpack_arc = Arc::new(RwLock::new(soundpack));

    // 6. Create Lock-Free SPSC Ring Buffer (1024 slots for zero-latency burst handling)
    let (event_producer, event_consumer) = rtrb::RingBuffer::<InputAudioEvent>::new(1024);

    // 7. Create Engine Command Channel & Diagnostics
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<EngineCommand>();
    let diagnostics = Arc::new(AudioDiagnostics::new());

    // Send initial volume & audio feature states
    let _ = cmd_tx.send(EngineCommand::SetVolume(config.master_volume));
    let _ = cmd_tx.send(EngineCommand::SetEnabled(config.sound_enabled));
    let _ = cmd_tx.send(EngineCommand::SetSpatial(config.spatial_audio));
    let _ = cmd_tx.send(EngineCommand::SetRepeat(config.continuous_hold));
    let _ = cmd_tx.send(EngineCommand::SetRelease(config.release_sound));

    // 8. Spawn Audio Engine Thread (WASAPI Event-Driven Shared Mode + MMCSS Pro Audio)
    let _audio_thread = spawn_audio_engine(
        soundpack_arc.clone(),
        event_consumer,
        cmd_rx,
        diagnostics.clone(),
    );

    // 9. Spawn Raw Input Listener Thread (Win32 RIDEV_INPUTSINK + Scancode Bitset)
    let _input_thread = spawn_raw_input_thread(event_producer);

    // 10. Run Native Win32 UI & System Tray Loop (Main Thread)
    run_ui_loop(cmd_tx, diagnostics, start_minimized, is_admin);
}
