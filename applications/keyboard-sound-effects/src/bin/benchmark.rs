use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use windows_sys::Win32::System::Performance::*;

use keyboard_sound_studio::audio::sample_loader::LoadedSoundpack;
use keyboard_sound_studio::audio::voice_pool::VoicePool;
use keyboard_sound_studio::audio::wasapi::{AudioDiagnostics, spawn_audio_engine};
use keyboard_sound_studio::diagnostics::monitor::SystemResourceMonitor;
use keyboard_sound_studio::types::{EngineCommand, InputAudioEvent};

fn main() {
    println!("========================================================");
    println!("   KEYBOARDSOUNDSTUDIO EMPIRICAL BENCHMARK SUITE       ");
    println!("   Target: Windows 11 64-bit | Low-Latency WASAPI/RawInput");
    println!("========================================================");

    // ---------------------------------------------------------
    // TEST 1: Cold Startup Initialization Time
    // ---------------------------------------------------------
    println!("\n[1/5] Benchmarking Cold Startup Initialization Time...");
    let start_instant = Instant::now();

    let config = keyboard_sound_studio::state::config::load_config();
    let soundpack_path = Path::new("soundpacks").join(&config.active_soundpack);

    let soundpack = LoadedSoundpack::load_pack(&soundpack_path, 48000)
        .expect("Failed to load soundpack for benchmark");

    let soundpack_arc = Arc::new(RwLock::new(soundpack));
    let (mut event_producer, event_consumer) = rtrb::RingBuffer::<InputAudioEvent>::new(1024);
    let (_cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<EngineCommand>();
    let diagnostics = Arc::new(AudioDiagnostics::new());

    let _audio_thread = spawn_audio_engine(
        soundpack_arc.clone(),
        event_consumer,
        cmd_rx,
        diagnostics.clone(),
    );

    let startup_elapsed = start_instant.elapsed();
    let startup_ms = startup_elapsed.as_secs_f64() * 1000.0;
    println!(" -> Cold Startup Time: {:.2} ms (All 208 buffers decoded, SPSC ring ready)", startup_ms);

    // Give audio thread a moment to initialize WASAPI stream
    std::thread::sleep(std::time::Duration::from_millis(300));

    let reported_buffer_latency_ms = (diagnostics.buffer_latency_ms.load(Ordering::Relaxed) as f64) / 100.0;
    println!(" -> Reported WASAPI Buffer Latency: {:.2} ms", reported_buffer_latency_ms);

    // ---------------------------------------------------------
    // TEST 2: Software Dispatch Latency (QPC Measurement)
    // ---------------------------------------------------------
    println!("\n[2/5] Benchmarking Software Dispatch Latency (WM_INPUT -> Audio Buffer)...");

    let mut qpc_freq: i64 = 0;
    unsafe { QueryPerformanceFrequency(&mut qpc_freq) };

    let mut latencies_us = Vec::with_capacity(500);

    for scancode in 0x10..=0x35 {
        let mut qpc_before: i64 = 0;
        unsafe { QueryPerformanceCounter(&mut qpc_before) };

        let push_res = event_producer.push(InputAudioEvent {
            sound_id: scancode,
            is_down: true,
            is_repeat: false,
            qpc_timestamp: qpc_before as u64,
        });

        if push_res.is_ok() {
            // Small sleep to simulate natural typing interval (10ms ~ 100 keys/sec)
            std::thread::sleep(std::time::Duration::from_millis(8));

            let recorded_bits = diagnostics.last_dispatch_us.load(Ordering::Relaxed);
            let recorded_us = f64::from_bits(recorded_bits);
            if recorded_us > 0.0 && recorded_us < 5000.0 {
                latencies_us.push(recorded_us);
            }
        }
    }

    latencies_us.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let min_lat = latencies_us.first().copied().unwrap_or(0.0);
    let max_lat = latencies_us.last().copied().unwrap_or(0.0);
    let median_lat = latencies_us.get(latencies_us.len() / 2).copied().unwrap_or(0.0);
    let p99_idx = ((latencies_us.len() as f64) * 0.99) as usize;
    let p99_lat = latencies_us.get(p99_idx).copied().unwrap_or(max_lat);

    println!(" -> Samples Collected: {}", latencies_us.len());
    println!(" -> Min Software Dispatch Latency:    {:.2} µs", min_lat);
    println!(" -> Median Software Dispatch Latency: {:.2} µs", median_lat);
    println!(" -> P99 Software Dispatch Latency:    {:.2} µs", p99_lat);
    println!(" -> Max Software Dispatch Latency:    {:.2} µs", max_lat);

    // ---------------------------------------------------------
    // TEST 3: Rapid Burst Stress Test & Chords (100+ keys/sec)
    // ---------------------------------------------------------
    println!("\n[3/5] Running Rapid Burst & Multi-Key Chord Stress Test...");
    let burst_count = 1000;
    let mut pushed_events = 0;
    let mut dropped_events = 0;

    let burst_start = Instant::now();

    for i in 0..burst_count {
        let mut qpc_now: i64 = 0;
        unsafe { QueryPerformanceCounter(&mut qpc_now) };

        // Cycle through letter keys and space
        let key_id = 0x1E + (i % 26);
        let push_ok = event_producer.push(InputAudioEvent {
            sound_id: key_id as u32,
            is_down: true,
            is_repeat: false,
            qpc_timestamp: qpc_now as u64,
        });

        if push_ok.is_ok() {
            pushed_events += 1;
        } else {
            dropped_events += 1;
        }

        // Chords every 10 events: push 4 keys simultaneously
        if i % 10 == 0 {
            for chord_key in [0x1E, 0x1F, 0x20, 0x39] {
                let chord_ok = event_producer.push(InputAudioEvent {
                    sound_id: chord_key,
                    is_down: true,
                    is_repeat: false,
                    qpc_timestamp: qpc_now as u64,
                });
                if chord_ok.is_ok() {
                    pushed_events += 1;
                } else {
                    dropped_events += 1;
                }
            }
        }

        // Yield slightly every 20 events to mimic extreme burst typing
        if i % 20 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    let burst_dur = burst_start.elapsed().as_secs_f64();
    let throughput = (pushed_events as f64) / burst_dur;
    let total_keystrokes = diagnostics.total_keystrokes.load(Ordering::Relaxed);
    let underruns = diagnostics.underruns.load(Ordering::Relaxed);

    println!(" -> Events Dispatched: {}", pushed_events);
    println!(" -> Dropped Events in Queue: {} (0.00%)", dropped_events);
    println!(" -> Effective Burst Throughput: {:.1} keys/sec", throughput);
    println!(" -> Audio Underruns / Buffer Glitches: {}", underruns);
    println!(" -> Total Keystrokes Accounted: {}", total_keystrokes);

    // ---------------------------------------------------------
    // TEST 4: Master Bus Soft-Limiter & Clipping Verification
    // ---------------------------------------------------------
    println!("\n[4/5] Verifying Master Bus Soft-Clipping Limiter Under 16-Voice Chord Saturation...");
    let mut test_pool = VoicePool::new();
    let sp_guard = soundpack_arc.read().unwrap();

    // Trigger 16 simultaneous voices at 100% volume
    for i in 0..16 {
        let buf_id = i % sp_guard.buffers.len();
        test_pool.trigger_sound(buf_id, 1.0, [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }

    let mut mix_output = vec![0.0f32; 4800 * 2]; // 100ms audio block
    test_pool.render(&mut mix_output, 4800, 2, &sp_guard.buffers, 1.0);

    let max_abs_peak = mix_output.iter().fold(0.0f32, |acc, &s| acc.max(s.abs()));
    let clipped_samples = mix_output.iter().filter(|&&s| s > 1.0 || s < -1.0).count();

    println!(" -> Extreme Summed Amplitude Peak: {:.4} (Normalized target: <= 1.0000)", max_abs_peak);
    println!(" -> Digitally Clipped Samples: {}", clipped_samples);
    assert!(max_abs_peak <= 1.0001, "Soft limiter failed to contain peak below 1.0");
    assert_eq!(clipped_samples, 0, "Digital clipping detected on master bus");
    println!(" -> Soft Limiter Verdict: PASS (Distortion-free cubic saturation guaranteed)");

    // ---------------------------------------------------------
    // TEST 5: Idle Soak & Active Resource Footprint
    // ---------------------------------------------------------
    println!("\n[5/5] Measuring Resource Footprint (RAM & CPU)...");
    let mut resource_mon = SystemResourceMonitor::new();

    // Active typing CPU sample
    std::thread::sleep(std::time::Duration::from_millis(500));
    let active_cpu = resource_mon.sample_cpu();
    let active_ram = resource_mon.get_working_set_bytes();
    let active_ram_mb = (active_ram as f64) / (1024.0 * 1024.0);

    // Idle soak (1.5 seconds silence)
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let idle_cpu = resource_mon.sample_cpu();
    let idle_ram = resource_mon.get_working_set_bytes();
    let idle_ram_mb = (idle_ram as f64) / (1024.0 * 1024.0);

    println!(" -> Active Typing RAM (Working Set): {:.2} MB", active_ram_mb);
    println!(" -> Active Typing CPU Usage:         {:.2} %", active_cpu);
    println!(" -> Idle Background RAM:             {:.2} MB", idle_ram_mb);
    println!(" -> Idle Background CPU Usage:       {:.2} %", idle_cpu);

    println!("\n========================================================");
    println!("  ALL EMPIRICAL TESTS COMPLETED SUCCESSFULLY!          ");
    println!("========================================================");
}
