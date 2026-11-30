use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::{implement, w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows_sys::Win32::System::Performance::*;

use crate::audio::sample_loader::LoadedSoundpack;
use crate::audio::spatial::{calculate_spatial_gains, get_key_coord};
use crate::audio::voice_pool::VoicePool;
use crate::types::{DiagnosticsSnapshot, EngineCommand, InputAudioEvent};

#[link(name = "avrt")]
unsafe extern "system" {
    fn AvSetMmThreadCharacteristicsW(TaskName: *const u16, TaskIndex: *mut u32) -> *mut core::ffi::c_void;
    fn AvRevertMmThreadCharacteristics(AvrtHandle: *mut core::ffi::c_void) -> i32;
}

static DEVICE_CHANGE_FLAG: AtomicBool = AtomicBool::new(false);

#[implement(IMMNotificationClient)]
struct HotplugNotifier;

impl IMMNotificationClient_Impl for HotplugNotifier_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> Result<()> {
        DEVICE_CHANGE_FLAG.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        DEVICE_CHANGE_FLAG.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        DEVICE_CHANGE_FLAG.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _pwstrdefaultdeviceid: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            DEVICE_CHANGE_FLAG.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct WasapiAudioEngine {
    pub soundpack: Arc<std::sync::RwLock<LoadedSoundpack>>,
    pub diagnostics: Arc<AudioDiagnostics>,
}

pub struct AudioDiagnostics {
    pub last_dispatch_us: AtomicU64,
    pub buffer_latency_ms: AtomicU32, // stored as ms * 100
    pub active_voices: AtomicU32,
    pub underruns: AtomicU64,
    pub total_keystrokes: AtomicU64,
    pub last_scancode: AtomicU32,
}

impl AudioDiagnostics {
    pub fn new() -> Self {
        Self {
            last_dispatch_us: AtomicU64::new(0),
            buffer_latency_ms: AtomicU32::new(0),
            active_voices: AtomicU32::new(0),
            underruns: AtomicU64::new(0),
            total_keystrokes: AtomicU64::new(0),
            last_scancode: AtomicU32::new(0),
        }
    }

    pub fn snapshot(&self) -> DiagnosticsSnapshot {
        let sc = self.last_scancode.load(Ordering::Relaxed) as usize;
        let coord = get_key_coord(sc);
        DiagnosticsSnapshot {
            dispatch_latency_us: f64::from_bits(self.last_dispatch_us.load(Ordering::Relaxed)),
            wasapi_buffer_latency_ms: (self.buffer_latency_ms.load(Ordering::Relaxed) as f64) / 100.0,
            active_voices: self.active_voices.load(Ordering::Relaxed),
            working_set_bytes: 0,
            cpu_usage_pct: 0.0,
            total_keystrokes: self.total_keystrokes.load(Ordering::Relaxed),
            underrun_count: self.underruns.load(Ordering::Relaxed),
            last_key_name: coord.name,
            last_pan_x: coord.x,
            last_pan_y: coord.y,
        }
    }
}

pub fn spawn_audio_engine(
    soundpack: Arc<std::sync::RwLock<LoadedSoundpack>>,
    mut event_consumer: rtrb::Consumer<InputAudioEvent>,
    cmd_rx: crossbeam_channel::Receiver<EngineCommand>,
    diagnostics: Arc<AudioDiagnostics>,
) -> std::thread::JoinHandle<()> {
    thread::Builder::new()
        .name("WASAPI-ProAudio".to_string())
        .spawn(move || {
            run_audio_thread(soundpack, &mut event_consumer, cmd_rx, diagnostics);
        })
        .expect("Failed to spawn WASAPI audio thread")
}

fn run_audio_thread(
    soundpack: Arc<std::sync::RwLock<LoadedSoundpack>>,
    event_consumer: &mut rtrb::Consumer<InputAudioEvent>,
    cmd_rx: crossbeam_channel::Receiver<EngineCommand>,
    diagnostics: Arc<AudioDiagnostics>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        // 1. MMCSS Pro Audio scheduling
        let mut task_index = 0u32;
        let mmcss_task = w!("Pro Audio");
        let h_mmcss = AvSetMmThreadCharacteristicsW(mmcss_task.as_ptr(), &mut task_index);
        if !h_mmcss.is_null() {
            println!("[Audio Engine] MMCSS Pro Audio scheduling active (TaskIndex={})", task_index);
        }

        let mut qpc_freq: i64 = 0;
        QueryPerformanceFrequency(&mut qpc_freq);

        let mut voice_pool = VoicePool::new();
        let mut master_volume = 0.85f32;
        let mut sound_enabled = true;
        let mut spatial_audio_enabled = true;
        let mut release_sound_enabled = true;
        let target_device_id: Option<String> = None;

        // Loop handles device reinitialization and hot-plug recovery
        'device_loop: loop {
            DEVICE_CHANGE_FLAG.store(false, Ordering::SeqCst);

            let enumerator_res: Result<IMMDeviceEnumerator> = CoCreateInstance(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            );
            let Ok(enumerator) = enumerator_res else {
                eprintln!("[Audio Engine] Failed to create MMDeviceEnumerator. Retrying in 1s...");
                thread::sleep(Duration::from_millis(1000));
                continue 'device_loop;
            };

            // Register hotplug notifier
            let notifier: IMMNotificationClient = HotplugNotifier.into();
            let _ = enumerator.RegisterEndpointNotificationCallback(&notifier);

            let device = match &target_device_id {
                Some(id) => {
                    let wide_id: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                    enumerator.GetDevice(PCWSTR(wide_id.as_ptr())).unwrap_or_else(|_| {
                        enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).expect("Default audio endpoint")
                    })
                }
                None => {
                    match enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                        Ok(d) => d,
                        Err(e) => {
                            eprintln!("[Audio Engine] No default audio device: {}. Retrying...", e);
                            thread::sleep(Duration::from_millis(1000));
                            continue 'device_loop;
                        }
                    }
                }
            };

            let client_res: Result<IAudioClient> = device.Activate(CLSCTX_ALL, None);
            let Ok(client) = client_res else {
                eprintln!("[Audio Engine] Failed to activate IAudioClient. Retrying...");
                thread::sleep(Duration::from_millis(1000));
                continue 'device_loop;
            };

            let Ok(mix_format_ptr) = client.GetMixFormat() else {
                eprintln!("[Audio Engine] Failed to get mix format. Retrying...");
                thread::sleep(Duration::from_millis(1000));
                continue 'device_loop;
            };

            let wave_format = *mix_format_ptr;
            let sample_rate = wave_format.nSamplesPerSec;
            let channels = wave_format.nChannels;

            // Initialize Event-Driven Shared Mode
            // 0 = minimum engine period requested
            let init_res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST,
                0,
                0,
                mix_format_ptr,
                None,
            );

            if let Err(e) = init_res {
                eprintln!("[Audio Engine] client.Initialize failed: {}. Retrying...", e);
                thread::sleep(Duration::from_millis(1000));
                continue 'device_loop;
            };

            let Ok(buffer_event) = windows::Win32::System::Threading::CreateEventW(None, false, false, None) else {
                eprintln!("[Audio Engine] Failed to create buffer event");
                break;
            };

            if let Err(e) = client.SetEventHandle(buffer_event) {
                eprintln!("[Audio Engine] SetEventHandle failed: {}", e);
                let _ = CloseHandle(buffer_event);
                continue 'device_loop;
            }

            let buffer_frame_count: u32 = client.GetBufferSize().unwrap_or(480);

            let reported_latency_ms = ((buffer_frame_count as f64 / sample_rate as f64) * 1000.0) as u32;
            diagnostics.buffer_latency_ms.store(reported_latency_ms * 100, Ordering::Relaxed);
            println!(
                "[Audio Engine] WASAPI Event-Driven Shared Mode initialized: {}Hz, {}ch, Buffer: {} frames ({:.2}ms buffer latency)",
                sample_rate, channels, buffer_frame_count, (buffer_frame_count as f64 / sample_rate as f64) * 1000.0
            );

            let render_client: IAudioRenderClient = match client.GetService() {
                Ok(rc) => rc,
                Err(e) => {
                    eprintln!("[Audio Engine] GetService(IAudioRenderClient) failed: {}", e);
                    let _ = CloseHandle(buffer_event);
                    continue 'device_loop;
                }
            };

            let _ = client.Start();

            // REAL-TIME AUDIO RENDER LOOP
            'render_loop: loop {
                let wait_res = WaitForSingleObject(buffer_event, 2000);
                if wait_res != WAIT_OBJECT_0 {
                    // Timeout or error: check hotplug flag
                    if DEVICE_CHANGE_FLAG.load(Ordering::SeqCst) {
                        println!("[Audio Engine] Audio device changed or disconnected. Re-initializing...");
                        break 'render_loop;
                    }
                    continue 'render_loop;
                }

                // 1. Process asynchronous engine commands from UI
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        EngineCommand::SetVolume(vol) => {
                            master_volume = vol.clamp(0.0, 1.0);
                        }
                        EngineCommand::SetEnabled(en) => {
                            sound_enabled = en;
                        }
                        EngineCommand::SetSpatial(sp) => {
                            spatial_audio_enabled = sp;
                        }
                        EngineCommand::SetRepeat(_rp) => {
                            // Typematic repeat audio is disabled by design
                        }
                        EngineCommand::SetRelease(rel) => {
                            release_sound_enabled = rel;
                        }
                        EngineCommand::SwitchSoundpack(pack_id) => {
                            println!("[Audio Engine] Switching soundpack to: {}", pack_id);
                            // Soundpack is safely updated via Arc<RwLock>
                        }
                        EngineCommand::ReinitDevice => {
                            println!("[Audio Engine] Device reinit requested");
                            break 'render_loop;
                        }
                        EngineCommand::TriggerTestSound => {
                            let sp_guard = soundpack.read().unwrap();
                            if !sp_guard.buffers.is_empty() {
                                let center_gains = calculate_spatial_gains(0.0, 0.0, channels as usize, spatial_audio_enabled);
                                voice_pool.trigger_sound(sp_guard.default_press_idx, 1.0, center_gains);
                            }
                        }
                    }
                }

                // 2. Check hot-plug flag
                if DEVICE_CHANGE_FLAG.load(Ordering::SeqCst) {
                    println!("[Audio Engine] Audio endpoint notification received. Reinitializing...");
                    break 'render_loop;
                }

                // 3. Zero-Allocation SPSC Input Queue Consumption
                let mut current_qpc: i64 = 0;
                QueryPerformanceCounter(&mut current_qpc);

                {
                    let sp_guard = soundpack.read().unwrap();
                    let scancodes = &sp_guard.scancode_map;

                    while let Ok(event) = event_consumer.pop() {
                        diagnostics.total_keystrokes.fetch_add(1, Ordering::Relaxed);
                        diagnostics.last_scancode.store(event.sound_id, Ordering::Relaxed);

                        // Calculate measured software dispatch latency (from WM_INPUT to audio queue pop)
                        if event.qpc_timestamp > 0 && current_qpc >= event.qpc_timestamp as i64 {
                            let delta_ticks = current_qpc - (event.qpc_timestamp as i64);
                            let latency_us = (delta_ticks as f64 * 1_000_000.0) / (qpc_freq as f64);
                            diagnostics.last_dispatch_us.store(latency_us.to_bits(), Ordering::Relaxed);
                        }

                        if !sound_enabled || event.is_repeat {
                            continue;
                        }

                        let sound_id = event.sound_id as usize;
                        let coord = get_key_coord(sound_id);
                        let gains = calculate_spatial_gains(coord.x, coord.y, channels as usize, spatial_audio_enabled);

                        let mut buf_idx = None;

                        if sound_id < 512 {
                            let pair = &scancodes[sound_id];
                            buf_idx = if event.is_down {
                                pair.press_buffer_idx
                            } else if release_sound_enabled {
                                pair.release_buffer_idx
                            } else {
                                None
                            };
                        }

                        // Guaranteed Fallback: if this specific key is not individually mapped in the soundpack,
                        // ALWAYS play the default mechanical sound so no keystroke is ever silent!
                        if buf_idx.is_none() && !sp_guard.buffers.is_empty() {
                            buf_idx = if event.is_down {
                                Some(sp_guard.default_press_idx)
                            } else if release_sound_enabled {
                                Some(sp_guard.default_release_idx)
                            } else {
                                None
                            };
                        }

                        if let Some(idx) = buf_idx {
                            let vol = if !event.is_down {
                                0.85 // crisp upstroke return snap
                            } else {
                                1.00 // full bottom-out strike
                            };
                            voice_pool.trigger_sound(idx, vol, gains);
                        }
                    }

                    diagnostics.active_voices.store(voice_pool.active_voice_count(), Ordering::Relaxed);

                    // 4. WASAPI Multichannel Buffer Fill
                    if let Ok(padding) = client.GetCurrentPadding() {
                        let available = buffer_frame_count.saturating_sub(padding) as usize;
                        if available > 0 {
                            if let Ok(p_data) = render_client.GetBuffer(available as u32) {
                                let num_ch = channels as usize;
                                let output_slice = std::slice::from_raw_parts_mut(
                                    p_data as *mut f32,
                                    available * num_ch,
                                );

                                voice_pool.render(
                                    output_slice,
                                    available,
                                    num_ch,
                                    &sp_guard.buffers,
                                    master_volume,
                                );

                                let _ = render_client.ReleaseBuffer(available as u32, 0);
                            } else {
                                diagnostics.underruns.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
            }

            // Cleanup before loop re-init
            let _ = client.Stop();
            let _ = enumerator.UnregisterEndpointNotificationCallback(&notifier);
            let _ = CloseHandle(buffer_event);
            thread::sleep(Duration::from_millis(100));
        }

        if !h_mmcss.is_null() {
            AvRevertMmThreadCharacteristics(h_mmcss);
        }
        CoUninitialize();
    }
}

/// Enumerate available Windows audio output devices for UI selection
pub fn enumerate_audio_devices() -> Vec<(String, String)> {
    let mut devices = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                if let Ok(count) = collection.GetCount() {
                    for i in 0..count {
                        if let Ok(device) = collection.Item(i) {
                            let mut name = format!("Device #{}", i + 1);
                            let mut id_str = format!("endpoint_{}", i);

                            if let Ok(id_ptr) = device.GetId() {
                                id_str = id_ptr.to_string().unwrap_or_else(|_| id_str);
                            }

                            // Try getting friendly name from property store
                            if let Ok(props) = device.OpenPropertyStore(STGM_READ) {
                                // PKEY_Device_FriendlyName GUID: {a45c254e-df1c-4efd-8020-67d146a850e0}, 14
                                let key = PROPERTYKEY {
                                    fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
                                    pid: 14,
                                };
                                if let Ok(val) = props.GetValue(&key) {
                                    let pwsz = val.Anonymous.Anonymous.Anonymous.pwszVal;
                                    if !pwsz.is_null() {
                                        name = pwsz.to_string().unwrap_or(name);
                                    }
                                }
                            }

                            devices.push((id_str, name));
                        }
                    }
                }
            }
        }
    }
    devices
}
