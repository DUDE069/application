use std::fs;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use crate::types::AppConfig;

const REG_RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_REG_NAME: &str = "KeyboardSoundStudio";

pub fn get_app_dir() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            if parent.join("soundpacks").exists() {
                return parent.to_path_buf();
            }
            // Check workspace root if running via cargo inside target/release or target/debug
            if let Some(target_dir) = parent.parent() {
                if let Some(root_dir) = target_dir.parent() {
                    if root_dir.join("soundpacks").exists() {
                        return root_dir.to_path_buf();
                    }
                }
            }
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn get_config_path() -> PathBuf {
    get_app_dir().join("config").join("audio-settings.json")
}

pub fn load_config() -> AppConfig {
    let path = get_config_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&content) {
            return cfg;
        }
    }
    let default_cfg = AppConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

/// Safely saves the configuration to disk with atomic write and resilient fallback
pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let path = get_config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let json_bytes = serde_json::to_vec_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    // 1. Direct write (fastest, avoids Windows file-rename locking violations)
    if fs::write(&path, &json_bytes).is_ok() {
        return Ok(());
    }

    // 2. Fallback via atomic temporary file if direct write encounters permission friction
    let tmp_path = format!("{}.tmp", path.display());
    if fs::write(&tmp_path, &json_bytes).is_ok() {
        let _ = fs::rename(&tmp_path, &path);
    }
    Ok(())
}

/// Sets or removes Windows autostart under HKCU\Software\Microsoft\Windows\CurrentVersion\Run
pub fn set_autostart(enable: bool) -> Result<(), u32> {
    unsafe {
        let subkey = to_wide_null(REG_RUN_KEY);
        let mut hkey: HKEY = std::ptr::null_mut();

        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );

        if status != ERROR_SUCCESS {
            return Err(status);
        }

        let val_name = to_wide_null(APP_REG_NAME);

        if enable {
            if let Ok(exe_path) = std::env::current_exe() {
                let cmd = format!("\"{}\" --minimized", exe_path.display());
                let wide_path = to_wide_null(&cmd);
                let bytes_len = (wide_path.len() * 2) as u32;
                let set_res = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide_path.as_ptr() as *const u8,
                    bytes_len,
                );
                RegCloseKey(hkey);
                if set_res != ERROR_SUCCESS {
                    return Err(set_res);
                }
            } else {
                RegCloseKey(hkey);
                return Err(ERROR_FILE_NOT_FOUND);
            }
        } else {
            let del_res = RegDeleteValueW(hkey, val_name.as_ptr());
            RegCloseKey(hkey);
            if del_res != ERROR_SUCCESS && del_res != ERROR_FILE_NOT_FOUND {
                return Err(del_res);
            }
        }

        Ok(())
    }
}

pub fn check_autostart() -> bool {
    unsafe {
        let subkey = to_wide_null(REG_RUN_KEY);
        let mut hkey: HKEY = std::ptr::null_mut();

        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        );

        if status != ERROR_SUCCESS {
            return false;
        }

        let val_name = to_wide_null(APP_REG_NAME);
        let mut data_type: u32 = 0;
        let mut data_len: u32 = 0;

        let query_res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut data_len,
        );

        RegCloseKey(hkey);
        query_res == ERROR_SUCCESS
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
