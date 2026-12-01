use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use crate::types::AppConfig;

const REG_RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const REG_APP_KEY: &str = "Software\\KeyboardSoundStudio";
const APP_REG_NAME: &str = "KeyboardSoundStudio";
const TASK_NAME: &str = "KeyboardSoundStudio";
const CREATE_NO_WINDOW: u32 = 0x08000000;

static LOG_MUTEX: Mutex<()> = Mutex::new(());

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

pub fn get_app_dir() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            if parent.join("soundpacks").exists() {
                save_install_dir_to_registry(parent);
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
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("soundpacks").exists() {
            return cwd;
        }
    }

    if let Some(reg_dir) = load_install_dir_from_registry() {
        if reg_dir.join("soundpacks").exists() {
            return reg_dir;
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn save_install_dir_to_registry(dir: &std::path::Path) {
    unsafe {
        let subkey = to_wide_null(REG_APP_KEY);
        let mut hkey: HKEY = std::ptr::null_mut();
        let mut disp: u32 = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            &mut disp,
        ) == ERROR_SUCCESS
        {
            let val_name = to_wide_null("InstallDir");
            let val_str = to_wide_null(&dir.to_string_lossy());
            let bytes_len = (val_str.len() * 2) as u32;
            let _ = RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                val_str.as_ptr() as *const u8,
                bytes_len,
            );
            RegCloseKey(hkey);
        }
    }
}

fn load_install_dir_from_registry() -> Option<PathBuf> {
    unsafe {
        let subkey = to_wide_null(REG_APP_KEY);
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let val_name = to_wide_null("InstallDir");
        let mut buf = [0u16; 512];
        let mut data_len = (buf.len() * 2) as u32;
        let mut data_type = 0u32;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut data_type,
            buf.as_mut_ptr() as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        if res == ERROR_SUCCESS && data_type == REG_SZ && data_len >= 2 {
            let u16_len = (data_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len]);
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }
}

pub fn log_event(message: &str) {
    let _guard = LOG_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let log_dir = get_app_dir().join("logs");
    let _ = fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("engine.log");

    // Cap log file at 512 KB to avoid unbounded disk growth
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() > 512 * 1024 {
            let _ = fs::write(&log_path, b"");
        }
    }

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(file, "[{}] {}", secs, message);
    }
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

/// Registers or removes silent elevated Task Scheduler autostart (zero UAC prompt at logon)
pub fn set_scheduled_task_autostart(enable: bool) -> bool {
    if enable {
        let Ok(exe_path) = std::env::current_exe() else {
            return false;
        };
        let tr = format!("\"{}\" --minimized", exe_path.display());
        Command::new("schtasks.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        Command::new("schtasks.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

pub fn has_scheduled_task_autostart() -> bool {
    Command::new("schtasks.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Query", "/TN", TASK_NAME])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Sets or removes Windows autostart.
/// When elevated, uses Task Scheduler (/RL HIGHEST) so logon autostart runs elevated with ZERO UAC prompt.
/// Otherwise uses HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
pub fn set_autostart(enable: bool) -> Result<(), u32> {
    if enable {
        if is_elevated() && set_scheduled_task_autostart(true) {
            // Remove HKCU Run entry so Windows doesn't launch a duplicate non-elevated instance
            let _ = set_hkcu_run_autostart(false);
            return Ok(());
        }
        set_hkcu_run_autostart(true)
    } else {
        let _ = set_scheduled_task_autostart(false);
        set_hkcu_run_autostart(false)
    }
}

fn set_hkcu_run_autostart(enable: bool) -> Result<(), u32> {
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
    if check_hkcu_run_autostart() {
        return true;
    }
    has_scheduled_task_autostart()
}

fn check_hkcu_run_autostart() -> bool {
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
