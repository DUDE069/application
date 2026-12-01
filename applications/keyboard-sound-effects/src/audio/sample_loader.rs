use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub struct PcmBuffer {
    pub samples: Vec<f32>, // interleaved stereo [L0, R0, L1, R1, ...]
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, Default)]
pub struct KeySoundPair {
    pub press_buffer_idx: Option<usize>,
    pub release_buffer_idx: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct LoadedSoundpack {
    pub name: String,
    pub buffers: Vec<PcmBuffer>,
    pub key_map: HashMap<String, KeySoundPair>,
    pub scancode_map: [KeySoundPair; 512], // Direct O(1) scancode lookup
    pub default_press_idx: usize,
    pub default_release_idx: usize,
}

#[derive(Deserialize, Serialize, Debug)]
struct SoundpackJson {
    pub name: Option<String>,
    pub format: Option<String>,
    pub keys: Option<HashMap<String, KeyDef>>,
}

#[derive(Deserialize, Serialize, Debug)]
struct KeyDef {
    pub press: Option<String>,
    pub release: Option<String>,
}

// Mechvibes schema compatibility
#[derive(Deserialize, Debug)]
struct MechvibesConfig {
    pub name: Option<String>,
    pub audio_file: Option<String>,
    pub definition_method: Option<String>,
    pub definitions: Option<HashMap<String, MechvibesKeyDef>>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
struct MechvibesKeyDef {
    pub timing: Option<Vec<[f64; 2]>>,
    pub audio_file: Option<String>,
}

/// Decodes an audio file (WAV or OGG) to 32-bit float interleaved stereo at target_sample_rate
pub fn decode_audio_file(path: &Path, target_rate: u32) -> Result<PcmBuffer, String> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    if ext == "wav" {
        decode_wav_hound(path, target_rate)
    } else {
        decode_symphonia(path, target_rate)
    }
}

fn decode_wav_hound(path: &Path, target_rate: u32) -> Result<PcmBuffer, String> {
    let reader = hound::WavReader::open(path)
        .map_err(|e| format!("Failed to open WAV {}: {}", path.display(), e))?;
    decode_wav_reader(reader, &path.display().to_string(), target_rate)
}

fn decode_wav_bytes(bytes: &[u8], label: &str, target_rate: u32) -> Result<PcmBuffer, String> {
    let cursor = std::io::Cursor::new(bytes);
    let reader = hound::WavReader::new(cursor)
        .map_err(|e| format!("Failed to decode embedded WAV {}: {}", label, e))?;
    decode_wav_reader(reader, label, target_rate)
}

fn decode_wav_reader<R: std::io::Read>(
    reader: hound::WavReader<R>,
    label: &str,
    target_rate: u32,
) -> Result<PcmBuffer, String> {
    let spec = reader.spec();
    let src_rate = spec.sample_rate;
    let channels = spec.channels;

    let float_samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => {
            reader.into_samples::<f32>().filter_map(Result::ok).collect()
        }
        hound::SampleFormat::Int => {
            let max_val = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader.into_samples::<i32>()
                .filter_map(Result::ok)
                .map(|s| (s as f32) / max_val)
                .collect()
        }
    };

    if float_samples.is_empty() {
        return Err(format!("Empty audio data in {}", label));
    }

    // Convert to stereo if mono
    let stereo_samples = if channels == 1 {
        let mut stereo = Vec::with_capacity(float_samples.len() * 2);
        for s in float_samples {
            stereo.push(s);
            stereo.push(s);
        }
        stereo
    } else if channels == 2 {
        float_samples
    } else {
        // Multi-channel downmix to stereo
        let ch = channels as usize;
        let mut stereo = Vec::with_capacity((float_samples.len() / ch) * 2);
        for frame in float_samples.chunks(ch) {
            stereo.push(frame[0]);
            stereo.push(frame[1]);
        }
        stereo
    };

    let resampled = resample_stereo_linear(&stereo_samples, src_rate, target_rate);
    Ok(PcmBuffer {
        samples: resampled,
        channels: 2,
        sample_rate: target_rate,
    })
}

fn decode_symphonia(path: &Path, target_rate: u32) -> Result<PcmBuffer, String> {
    use symphonia::core::audio::{AudioBufferRef, Signal};
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = File::open(path).map_err(|e| format!("Cannot open {}: {}", path.display(), e))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("Probe failed for {}: {}", path.display(), e))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "No supported audio tracks found".to_string())?;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Decoder init failed: {}", e))?;

    let track_id = track.id;
    let mut collected_samples = Vec::new();
    let mut actual_channels = 2u16;
    let mut src_rate = 44100u32;

    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                if collected_samples.is_empty() {
                    src_rate = decoded.spec().rate;
                    actual_channels = decoded.spec().channels.count() as u16;
                }
                match decoded {
                    AudioBufferRef::F32(buf) => {
                        let frames = buf.frames();
                        for frame in 0..frames {
                            for ch in 0..buf.spec().channels.count() {
                                collected_samples.push(buf.chan(ch)[frame]);
                            }
                        }
                    }
                    AudioBufferRef::S16(buf) => {
                        let frames = buf.frames();
                        for frame in 0..frames {
                            for ch in 0..buf.spec().channels.count() {
                                collected_samples.push((buf.chan(ch)[frame] as f32) / 32768.0);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Err(_) => break,
        }
    }

    if collected_samples.is_empty() {
        return Err("No samples decoded".to_string());
    }

    let stereo_samples = if actual_channels == 1 {
        let mut stereo = Vec::with_capacity(collected_samples.len() * 2);
        for s in collected_samples {
            stereo.push(s);
            stereo.push(s);
        }
        stereo
    } else {
        collected_samples
    };

    let resampled = resample_stereo_linear(&stereo_samples, src_rate, target_rate);
    Ok(PcmBuffer {
        samples: resampled,
        channels: 2,
        sample_rate: target_rate,
    })
}

/// Fast high-quality linear interpolation resampler for interleaved stereo
fn resample_stereo_linear(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate {
        return input.to_vec();
    }

    let in_frames = input.len() / 2;
    let out_frames = ((in_frames as f64) * (to_rate as f64) / (from_rate as f64)).round() as usize;
    let mut output = Vec::with_capacity(out_frames * 2);
    let ratio = (from_rate as f64) / (to_rate as f64);

    for out_idx in 0..out_frames {
        let in_pos = (out_idx as f64) * ratio;
        let in_frame0 = in_pos.floor() as usize;
        let frac = (in_pos - in_frame0 as f64) as f32;
        let in_frame1 = (in_frame0 + 1).min(in_frames - 1);

        let l0 = input[in_frame0 * 2];
        let r0 = input[in_frame0 * 2 + 1];
        let l1 = input[in_frame1 * 2];
        let r1 = input[in_frame1 * 2 + 1];

        output.push(l0 + (l1 - l0) * frac);
        output.push(r0 + (r1 - r0) * frac);
    }

    output
}

impl LoadedSoundpack {
    /// Embedded mechanical soundpack fallback so the binary remains fully functional
    /// even if executed standalone without an adjacent `soundpacks/` folder.
    pub fn embedded_fallback(target_rate: u32) -> Self {
        let mut buffers = Vec::new();
        let mut key_map = HashMap::new();

        let press_wav = include_bytes!("../../soundpacks/default/KeyA_press.wav");
        let release_wav = include_bytes!("../../soundpacks/default/KeyA_release.wav");
        let space_press_wav = include_bytes!("../../soundpacks/default/Space_press.wav");
        let space_release_wav = include_bytes!("../../soundpacks/default/Space_release.wav");

        if let Ok(b) = decode_wav_bytes(press_wav, "embedded_press", target_rate) {
            buffers.push(b);
        }
        let default_press_idx = 0;

        let default_release_idx = if let Ok(b) = decode_wav_bytes(release_wav, "embedded_release", target_rate) {
            buffers.push(b);
            buffers.len() - 1
        } else {
            0
        };

        let mut scancode_map: [KeySoundPair; 512] = std::array::from_fn(|_| KeySoundPair::default());

        if let (Ok(sp), Ok(sr)) = (
            decode_wav_bytes(space_press_wav, "embedded_space_press", target_rate),
            decode_wav_bytes(space_release_wav, "embedded_space_release", target_rate),
        ) {
            let sp_idx = buffers.len();
            buffers.push(sp);
            let sr_idx = buffers.len();
            buffers.push(sr);
            let space_pair = KeySoundPair {
                press_buffer_idx: Some(sp_idx),
                release_buffer_idx: Some(sr_idx),
            };
            key_map.insert("Space".to_string(), space_pair.clone());
            scancode_map[0x39] = space_pair;
        }

        Self {
            name: "Cherry MX Blue (Embedded Fallback)".to_string(),
            buffers,
            key_map,
            scancode_map,
            default_press_idx,
            default_release_idx,
        }
    }

    pub fn load_pack(pack_dir: &Path, target_rate: u32) -> Result<Self, String> {
        let pack_json_path = pack_dir.join("soundpack.json");
        let config_json_path = pack_dir.join("config.json");

        if pack_json_path.exists() {
            Self::load_json_pack(&pack_json_path, pack_dir, target_rate)
        } else if config_json_path.exists() {
            Self::load_mechvibes_pack(&config_json_path, pack_dir, target_rate)
        } else {
            Err(format!("No soundpack manifest in {}", pack_dir.display()))
        }
    }

    fn load_json_pack(manifest_path: &Path, base_dir: &Path, target_rate: u32) -> Result<Self, String> {
        let content = std::fs::read_to_string(manifest_path)
            .map_err(|e| format!("Failed to read manifest: {}", e))?;
        let parsed: SoundpackJson = serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse JSON: {}", e))?;

        let mut buffers = Vec::new();
        let mut file_to_buf_idx: HashMap<String, usize> = HashMap::new();
        let mut key_map = HashMap::new();

        let keys = parsed.keys.unwrap_or_default();
        for (code, key_def) in keys {
            let mut pair = KeySoundPair::default();

            if let Some(press_file) = key_def.press {
                if let Some(&idx) = file_to_buf_idx.get(&press_file) {
                    pair.press_buffer_idx = Some(idx);
                } else {
                    let full_path = base_dir.join(&press_file);
                    if let Ok(buf) = decode_audio_file(&full_path, target_rate) {
                        let idx = buffers.len();
                        buffers.push(buf);
                        file_to_buf_idx.insert(press_file, idx);
                        pair.press_buffer_idx = Some(idx);
                    }
                }
            }

            if let Some(rel_file) = key_def.release {
                if let Some(&idx) = file_to_buf_idx.get(&rel_file) {
                    pair.release_buffer_idx = Some(idx);
                } else {
                    let full_path = base_dir.join(&rel_file);
                    if let Ok(buf) = decode_audio_file(&full_path, target_rate) {
                        let idx = buffers.len();
                        buffers.push(buf);
                        file_to_buf_idx.insert(rel_file, idx);
                        pair.release_buffer_idx = Some(idx);
                    }
                }
            }

            key_map.insert(code, pair);
        }

        let mut scancode_map: [KeySoundPair; 512] = std::array::from_fn(|_| KeySoundPair::default());
        populate_scancode_map(&key_map, &mut scancode_map);

        let default_press_idx = key_map.get("KeyA")
            .and_then(|p| p.press_buffer_idx)
            .or_else(|| key_map.get("Space").and_then(|p| p.press_buffer_idx))
            .or_else(|| key_map.values().find_map(|p| p.press_buffer_idx))
            .unwrap_or(0);

        let default_release_idx = key_map.get("KeyA")
            .and_then(|p| p.release_buffer_idx)
            .or_else(|| key_map.get("Space").and_then(|p| p.release_buffer_idx))
            .or_else(|| key_map.values().find_map(|p| p.release_buffer_idx))
            .unwrap_or(default_press_idx);

        Ok(Self {
            name: parsed.name.unwrap_or_else(|| "Default Pack".to_string()),
            buffers,
            key_map,
            scancode_map,
            default_press_idx,
            default_release_idx,
        })
    }

    fn load_mechvibes_pack(config_path: &Path, base_dir: &Path, target_rate: u32) -> Result<Self, String> {
        let content = std::fs::read_to_string(config_path)
            .map_err(|e| format!("Failed to read config: {}", e))?;
        let parsed: MechvibesConfig = serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse config.json: {}", e))?;

        let method = parsed.definition_method.unwrap_or_else(|| "single".to_string());
        if method == "single" {
            let audio_file = parsed.audio_file.ok_or_else(|| "No audio_file in single pack".to_string())?;
            let full_path = base_dir.join(&audio_file);
            let master_pcm = decode_audio_file(&full_path, target_rate)?;

            let mut buffers = Vec::new();
            let mut key_map = HashMap::new();
            let defs = parsed.definitions.unwrap_or_default();

            for (code, key_def) in defs {
                let mut pair = KeySoundPair::default();
                if let Some(timings) = key_def.timing {
                    if let Some(press_t) = timings.get(0) {
                        let start_frame = ((press_t[0] / 1000.0) * (target_rate as f64)) as usize;
                        let end_frame = ((press_t[1] / 1000.0) * (target_rate as f64)) as usize;
                        let _max_frame = master_pcm.samples.len() / 2;
                        let s_idx = (start_frame * 2).min(master_pcm.samples.len());
                        let e_idx = (end_frame * 2).min(master_pcm.samples.len());
                        if s_idx < e_idx {
                            let slice = master_pcm.samples[s_idx..e_idx].to_vec();
                            let idx = buffers.len();
                            buffers.push(PcmBuffer {
                                samples: slice,
                                channels: 2,
                                sample_rate: target_rate,
                            });
                            pair.press_buffer_idx = Some(idx);
                        }
                    }
                    if let Some(rel_t) = timings.get(1) {
                        let start_frame = ((rel_t[0] / 1000.0) * (target_rate as f64)) as usize;
                        let end_frame = ((rel_t[1] / 1000.0) * (target_rate as f64)) as usize;
                        let s_idx = (start_frame * 2).min(master_pcm.samples.len());
                        let e_idx = (end_frame * 2).min(master_pcm.samples.len());
                        if s_idx < e_idx {
                            let slice = master_pcm.samples[s_idx..e_idx].to_vec();
                            let idx = buffers.len();
                            buffers.push(PcmBuffer {
                                samples: slice,
                                channels: 2,
                                sample_rate: target_rate,
                            });
                            pair.release_buffer_idx = Some(idx);
                        }
                    }
                }
                key_map.insert(code, pair);
            }

            let mut scancode_map: [KeySoundPair; 512] = std::array::from_fn(|_| KeySoundPair::default());
            populate_scancode_map(&key_map, &mut scancode_map);

            let default_press_idx = key_map.values().find_map(|p| p.press_buffer_idx).unwrap_or(0);
            let default_release_idx = key_map.values().find_map(|p| p.release_buffer_idx).unwrap_or(default_press_idx);

            Ok(Self {
                name: parsed.name.unwrap_or_else(|| "Mechvibes Single Pack".to_string()),
                buffers,
                key_map,
                scancode_map,
                default_press_idx,
                default_release_idx,
            })
        } else {
            Err("Multi mechvibes pack not yet required".to_string())
        }
    }
}

/// Pre-populates the direct 512-entry scancode table from key_map
fn populate_scancode_map(key_map: &HashMap<String, KeySoundPair>, scancodes: &mut [KeySoundPair; 512]) {
    for (name, pair) in key_map {
        if let Some(idx) = scancode_for_key_name(name) {
            if idx < 512 {
                scancodes[idx] = pair.clone();
            }
        }
    }
}

/// Maps standard W3C KeyCode string to physical hardware MakeCode index (0..512)
pub fn scancode_for_key_name(name: &str) -> Option<usize> {
    // 0..255: standard makecodes; 256..511: E0 extended makecodes
    match name {
        "Escape" => Some(0x01),
        "Digit1" => Some(0x02),
        "Digit2" => Some(0x03),
        "Digit3" => Some(0x04),
        "Digit4" => Some(0x05),
        "Digit5" => Some(0x06),
        "Digit6" => Some(0x07),
        "Digit7" => Some(0x08),
        "Digit8" => Some(0x09),
        "Digit9" => Some(0x0A),
        "Digit0" => Some(0x0B),
        "Minus" => Some(0x0C),
        "Equal" => Some(0x0D),
        "Backspace" => Some(0x0E),
        "Tab" => Some(0x0F),
        "KeyQ" => Some(0x10),
        "KeyW" => Some(0x11),
        "KeyE" => Some(0x12),
        "KeyR" => Some(0x13),
        "KeyT" => Some(0x14),
        "KeyY" => Some(0x15),
        "KeyU" => Some(0x16),
        "KeyI" => Some(0x17),
        "KeyO" => Some(0x18),
        "KeyP" => Some(0x19),
        "BracketLeft" => Some(0x1A),
        "BracketRight" => Some(0x1B),
        "Enter" => Some(0x1C),
        "ControlLeft" => Some(0x1D),
        "KeyA" => Some(0x1E),
        "KeyS" => Some(0x1F),
        "KeyD" => Some(0x20),
        "KeyF" => Some(0x21),
        "KeyG" => Some(0x22),
        "KeyH" => Some(0x23),
        "KeyJ" => Some(0x24),
        "KeyK" => Some(0x25),
        "KeyL" => Some(0x26),
        "Semicolon" => Some(0x27),
        "Quote" => Some(0x28),
        "Backquote" => Some(0x29),
        "ShiftLeft" => Some(0x2A),
        "Backslash" => Some(0x2B),
        "KeyZ" => Some(0x2C),
        "KeyX" => Some(0x2D),
        "KeyC" => Some(0x2E),
        "KeyV" => Some(0x2F),
        "KeyB" => Some(0x30),
        "KeyN" => Some(0x31),
        "KeyM" => Some(0x32),
        "Comma" => Some(0x33),
        "Period" => Some(0x34),
        "Slash" => Some(0x35),
        "ShiftRight" => Some(0x36),
        "NumpadMultiply" => Some(0x37),
        "AltLeft" => Some(0x38),
        "Space" => Some(0x39),
        "CapsLock" => Some(0x3A),
        "F1" => Some(0x3B),
        "F2" => Some(0x3C),
        "F3" => Some(0x3D),
        "F4" => Some(0x3E),
        "F5" => Some(0x3F),
        "F6" => Some(0x40),
        "F7" => Some(0x41),
        "F8" => Some(0x42),
        "F9" => Some(0x43),
        "F10" => Some(0x44),
        "NumLock" => Some(0x45),
        "ScrollLock" => Some(0x46),
        "Numpad7" => Some(0x47),
        "Numpad8" => Some(0x48),
        "Numpad9" => Some(0x49),
        "NumpadSubtract" => Some(0x4A),
        "Numpad4" => Some(0x4B),
        "Numpad5" => Some(0x4C),
        "Numpad6" => Some(0x4D),
        "NumpadAdd" => Some(0x4E),
        "Numpad1" => Some(0x4F),
        "Numpad2" => Some(0x50),
        "Numpad3" => Some(0x51),
        "Numpad0" => Some(0x52),
        "NumpadDecimal" => Some(0x53),
        "F11" => Some(0x57),
        "F12" => Some(0x58),

        // E0 Extended Keys (+256)
        "NumpadEnter" => Some(256 + 0x1C),
        "ControlRight" => Some(256 + 0x1D),
        "NumpadDivide" => Some(256 + 0x35),
        "AltRight" => Some(256 + 0x38),
        "Home" => Some(256 + 0x47),
        "ArrowUp" => Some(256 + 0x48),
        "PageUp" => Some(256 + 0x49),
        "ArrowLeft" => Some(256 + 0x4B),
        "ArrowRight" => Some(256 + 0x4D),
        "End" => Some(256 + 0x4F),
        "ArrowDown" => Some(256 + 0x50),
        "PageDown" => Some(256 + 0x51),
        "Insert" => Some(256 + 0x52),
        "Delete" => Some(256 + 0x53),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_fallback_soundpack_decodes_cleanly() {
        let pack = LoadedSoundpack::embedded_fallback(48000);
        assert_eq!(pack.buffers.len(), 4, "Expected 4 embedded fallback buffers");
        assert!(!pack.buffers[pack.default_press_idx].samples.is_empty());
        assert!(!pack.buffers[pack.default_release_idx].samples.is_empty());
        assert!(pack.scancode_map[0x39].press_buffer_idx.is_some());
        assert!(pack.scancode_map[0x39].release_buffer_idx.is_some());
    }
}
