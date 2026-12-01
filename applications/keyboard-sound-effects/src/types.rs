use serde::{Deserialize, Serialize};

/// High-resolution event dispatched from the input thread to the audio thread
/// via the lock-free SPSC ring buffer.
/// Packed and Copy to ensure zero-allocation nanosecond transfer.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct InputAudioEvent {
    pub sound_id: u32,
    pub is_down: bool,
    pub is_repeat: bool,
    pub qpc_timestamp: u64,
}

/// Commands sent to the audio engine from the UI or device watcher
#[derive(Clone, Debug)]
pub enum EngineCommand {
    SetVolume(f32),
    SetEnabled(bool),
    SetSpatial(bool),
    SetRepeat(bool),
    SetRelease(bool),
    SwitchSoundpack(String),
    SetDevice(Option<String>),
    ReinitDevice,
    TriggerTestSound,
}

/// Snapshot of live diagnostics for UI display and benchmarking
#[derive(Clone, Copy, Debug)]
pub struct DiagnosticsSnapshot {
    pub dispatch_latency_us: f64,
    pub wasapi_buffer_latency_ms: f64,
    pub active_voices: u32,
    pub working_set_bytes: usize,
    pub cpu_usage_pct: f32,
    pub total_keystrokes: u64,
    pub underrun_count: u64,
    pub last_key_name: &'static str,
    pub last_pan_x: f32,
    pub last_pan_y: f32,
    pub audio_active: bool,
    pub input_active: bool,
}

impl Default for DiagnosticsSnapshot {
    fn default() -> Self {
        Self {
            dispatch_latency_us: 0.0,
            wasapi_buffer_latency_ms: 0.0,
            active_voices: 0,
            working_set_bytes: 0,
            cpu_usage_pct: 0.0,
            total_keystrokes: 0,
            underrun_count: 0,
            last_key_name: "None",
            last_pan_x: 0.0,
            last_pan_y: 0.0,
            audio_active: false,
            input_active: false,
        }
    }
}

/// Configuration settings stored in config/audio-settings.json
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub master_volume: f32,
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub spatial_audio: bool,
    #[serde(default = "default_false")]
    pub continuous_hold: bool,
    #[serde(default = "default_true")]
    pub release_sound: bool,
    pub selected_device_id: Option<String>,
    pub active_soundpack: String,
    pub global_mute_hotkey: String,
    pub start_with_windows: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_false() -> bool {
    false
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            master_volume: 0.85,
            sound_enabled: true,
            spatial_audio: true,
            continuous_hold: false,
            release_sound: true,
            selected_device_id: None,
            active_soundpack: "default".to_string(),
            global_mute_hotkey: "Ctrl+Shift+M".to_string(),
            start_with_windows: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_continuous_hold_disabled_by_default() {
        let default_cfg = AppConfig::default();
        assert!(!default_cfg.continuous_hold, "Continuous hold must be disabled by default");

        let json = r#"{"master_volume":0.8,"sound_enabled":true,"active_soundpack":"default","global_mute_hotkey":"Ctrl+Shift+M","start_with_windows":false}"#;
        let deserialized: AppConfig = serde_json::from_str(json).unwrap();
        assert!(!deserialized.continuous_hold, "Missing continuous_hold in JSON must default to false");
    }
}
