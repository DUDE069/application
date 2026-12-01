#![windows_subsystem = "windows"]

use std::sync::{Arc, RwLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

use keyboard_sound_studio::audio::sample_loader::LoadedSoundpack;
use keyboard_sound_studio::audio::wasapi::{spawn_audio_engine, AudioDiagnostics};
use keyboard_sound_studio::input::raw_input::spawn_raw_input_thread;
use keyboard_sound_studio::state::config::{
    get_app_dir, is_elevated, load_config, log_event, set_autostart, to_wide_null,
};
use keyboard_sound_studio::types::{EngineCommand, InputAudioEvent};
use keyboard_sound_studio::ui::window::run_ui_loop;

fn main() {
    // 0. Install panic logger so background/UI panics are always captured in logs/engine.log
    std::panic::set_hook(Box::new(|info| {
        log_event(&format!("[PANIC] {}", info));
    }));

    // 1. Anchor current working directory to app folder (crucial for autostart or standalone exe copies)
    let app_dir = get_app_dir();
    let _ = std::env::set_current_dir(&app_dir);

    let args: Vec<String> = std::env::args().collect();
    let is_admin = is_elevated();
    let start_minimized = args.iter().any(|arg| {
        arg == "--minimized" || arg == "--tray" || arg == "--background" || arg == "-m"
    });
    let wait_for_handoff = args.iter().any(|arg| arg == "--wait-for-handoff");

    log_event(&format!(
        "[Startup] KeyboardSoundStudio starting (elevated={}, minimized={}, app_dir={})",
        is_admin,
        start_minimized,
        app_dir.display()
    ));

    // 2. Single-instance guard (with handoff wait when switching to elevated mode on demand)
    let _h_mutex = unsafe {
        let mutex_name = to_wide_null("Local\\KeyboardSoundStudioSingletonMutex");
        let mut h_mutex = CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if wait_for_handoff {
                let mut acquired = false;
                for _ in 0..25 {
                    if !h_mutex.is_null() {
                        CloseHandle(h_mutex);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                    h_mutex = CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr());
                    if GetLastError() != ERROR_ALREADY_EXISTS {
                        acquired = true;
                        break;
                    }
                }
                if !acquired {
                    return;
                }
            } else {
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
        h_mutex
    };

    // 3. Load Configuration
    let config = load_config();

    // If elevated and autostart is enabled, ensure silent elevated Task Scheduler autostart is configured
    if is_admin && config.start_with_windows {
        let _ = set_autostart(true);
    }

    // 4. Preload and Decode Active Soundpack (with embedded WAV fallback if disk pack is missing)
    let soundpack_path = app_dir.join("soundpacks").join(&config.active_soundpack);
    let soundpack = match LoadedSoundpack::load_pack(&soundpack_path, 48000) {
        Ok(sp) => {
            log_event(&format!("[Init] Loaded soundpack '{}' ({} buffers)", sp.name, sp.buffers.len()));
            sp
        }
        Err(e) => {
            log_event(&format!(
                "[Init] Disk soundpack load failed ({}): {}. Using embedded fallback.",
                soundpack_path.display(),
                e
            ));
            LoadedSoundpack::embedded_fallback(48000)
        }
    };

    let soundpack_arc = Arc::new(RwLock::new(soundpack));

    // 5. Create Lock-Free SPSC Ring Buffer (1024 slots for zero-latency burst handling)
    let (event_producer, event_consumer) = rtrb::RingBuffer::<InputAudioEvent>::new(1024);

    // 6. Create Engine Command Channel & Diagnostics
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<EngineCommand>();
    let diagnostics = Arc::new(AudioDiagnostics::new());

    // Send initial volume, device & audio feature states
    let _ = cmd_tx.send(EngineCommand::SetDevice(config.selected_device_id.clone()));
    let _ = cmd_tx.send(EngineCommand::SetVolume(config.master_volume));
    let _ = cmd_tx.send(EngineCommand::SetEnabled(config.sound_enabled));
    let _ = cmd_tx.send(EngineCommand::SetSpatial(config.spatial_audio));
    let _ = cmd_tx.send(EngineCommand::SetRepeat(false));
    let _ = cmd_tx.send(EngineCommand::SetRelease(config.release_sound));

    // 7. Spawn Audio Engine Thread (WASAPI Event-Driven Shared Mode + MMCSS Pro Audio)
    let _audio_thread = spawn_audio_engine(
        soundpack_arc.clone(),
        event_consumer,
        cmd_rx,
        diagnostics.clone(),
    );

    // 8. Spawn Raw Input Listener Thread (Win32 RIDEV_INPUTSINK + Scancode Bitset)
    let _input_thread = spawn_raw_input_thread(event_producer, diagnostics.clone());

    // 9. Run Native Win32 UI & System Tray Loop (Main Thread)
    run_ui_loop(cmd_tx, diagnostics, start_minimized, is_admin);
}
