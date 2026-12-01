use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::sync::Arc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::audio::wasapi::{enumerate_audio_devices, AudioDiagnostics};
use crate::diagnostics::monitor::SystemResourceMonitor;
use crate::state::config::{check_autostart, load_config, log_event, save_config, set_autostart, to_wide_null};
use crate::types::{AppConfig, EngineCommand};

const TBM_GETPOS: u32 = WM_USER;
const WM_TRAYICON: u32 = WM_USER + 1;
const ID_TRAY_TOGGLE_SOUND: usize = 2001;
const ID_TRAY_OPEN: usize = 2002;
const ID_TRAY_EXIT: usize = 2003;
const ID_TIMER_DIAGNOSTICS: usize = 3001;
const HOTKEY_MUTE_ID: i32 = 4001;

// Control IDs
const ID_BTN_TOGGLE_SOUND: isize = 101;
const ID_SLIDER_VOLUME: isize = 102;
const ID_COMBO_DEVICE: isize = 103;
const ID_COMBO_PACK: isize = 104;
const ID_BTN_TEST: isize = 105;
const ID_CHECK_STARTUP: isize = 107;
const ID_CHECK_SPATIAL: isize = 108;
const ID_CHECK_RELEASE: isize = 110;
const ID_BTN_ELEVATE: isize = 111;

// Theme Colors
const COLOR_BG: u32 = rgb(17, 19, 24);         // #111318 Deep Slate
const COLOR_CARD_BG: u32 = rgb(27, 30, 38);    // #1B1E26 Card Surface
const COLOR_CARD_BORDER: u32 = rgb(44, 49, 62);// #2C313E Card Outline
const COLOR_TILE_BG: u32 = rgb(34, 38, 48);    // #222630 Telemetry Tile
const COLOR_TEXT_WHITE: u32 = rgb(248, 250, 252); // #F8FAFC
const COLOR_TEXT_MUTED: u32 = rgb(148, 163, 184); // #94A3B8
const COLOR_TEXT_CYAN: u32 = rgb(56, 189, 248);   // #38BDF8
const COLOR_TEXT_EMERALD: u32 = rgb(16, 185, 129);// #10B981

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone, Copy)]
struct GdiTheme {
    brush_bg: HBRUSH,
    brush_card: HBRUSH,
    brush_tile: HBRUSH,
    pen_card: HPEN,
    pen_tile: HPEN,
    font_title: HFONT,
    font_subtitle: HFONT,
    font_section: HFONT,
    font_body: HFONT,
    font_metric_lbl: HFONT,
    font_metric_val: HFONT,
}

impl GdiTheme {
    const fn empty() -> Self {
        Self {
            brush_bg: null_mut(),
            brush_card: null_mut(),
            brush_tile: null_mut(),
            pen_card: null_mut(),
            pen_tile: null_mut(),
            font_title: null_mut(),
            font_subtitle: null_mut(),
            font_section: null_mut(),
            font_body: null_mut(),
            font_metric_lbl: null_mut(),
            font_metric_val: null_mut(),
        }
    }

    unsafe fn new() -> Self {
        Self {
            brush_bg: CreateSolidBrush(COLOR_BG),
            brush_card: CreateSolidBrush(COLOR_CARD_BG),
            brush_tile: CreateSolidBrush(COLOR_TILE_BG),
            pen_card: CreatePen(PS_SOLID as i32, 1, COLOR_CARD_BORDER),
            pen_tile: CreatePen(PS_SOLID as i32, 1, COLOR_CARD_BORDER),
            font_title: create_font("Segoe UI", -20, FW_BOLD as i32),
            font_subtitle: create_font("Segoe UI", -12, FW_NORMAL as i32),
            font_section: create_font("Segoe UI", -11, FW_SEMIBOLD as i32),
            font_body: create_font("Segoe UI", -13, FW_NORMAL as i32),
            font_metric_lbl: create_font("Segoe UI", -11, FW_SEMIBOLD as i32),
            font_metric_val: create_font("Segoe UI", -15, FW_BOLD as i32),
        }
    }

    unsafe fn cleanup(&self) {
        DeleteObject(self.brush_bg as _);
        DeleteObject(self.brush_card as _);
        DeleteObject(self.brush_tile as _);
        DeleteObject(self.pen_card as _);
        DeleteObject(self.pen_tile as _);
        DeleteObject(self.font_title as _);
        DeleteObject(self.font_subtitle as _);
        DeleteObject(self.font_section as _);
        DeleteObject(self.font_body as _);
        DeleteObject(self.font_metric_lbl as _);
        DeleteObject(self.font_metric_val as _);
    }
}

unsafe fn create_font(name: &str, height: i32, weight: i32) -> HFONT {
    let wide = to_wide_null(name);
    CreateFontW(
        height, 0, 0, 0,
        weight, 0, 0, 0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        wide.as_ptr(),
    )
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
struct UiHandles {
    h_btn_toggle: HWND,
    h_slider_label: HWND,
    h_check_spatial: HWND,
    h_check_release: HWND,
    h_check_startup: HWND,
    h_combo_device: HWND,
    h_combo_pack: HWND,
    h_val_dispatch: HWND,
    h_val_buffer: HWND,
    h_val_voices: HWND,
    h_val_key_pos: HWND,
    h_val_ram_cpu: HWND,
    h_val_keys: HWND,
    h_footer_status: HWND,
    h_logo_icon: HICON,
    is_admin: bool,
}

impl UiHandles {
    const fn empty() -> Self {
        Self {
            h_btn_toggle: null_mut(),
            h_slider_label: null_mut(),
            h_check_spatial: null_mut(),
            h_check_release: null_mut(),
            h_check_startup: null_mut(),
            h_combo_device: null_mut(),
            h_combo_pack: null_mut(),
            h_val_dispatch: null_mut(),
            h_val_buffer: null_mut(),
            h_val_voices: null_mut(),
            h_val_key_pos: null_mut(),
            h_val_ram_cpu: null_mut(),
            h_val_keys: null_mut(),
            h_footer_status: null_mut(),
            h_logo_icon: null_mut(),
            is_admin: false,
        }
    }
}

thread_local! {
    static UI_HANDLES: Cell<UiHandles> = const { Cell::new(UiHandles::empty()) };
    static UI_THEME: Cell<GdiTheme> = const { Cell::new(GdiTheme::empty()) };
    static UI_CMD_TX: RefCell<Option<crossbeam_channel::Sender<EngineCommand>>> = const { RefCell::new(None) };
    static UI_DIAGNOSTICS: RefCell<Option<Arc<AudioDiagnostics>>> = const { RefCell::new(None) };
    static UI_CONFIG: RefCell<Option<AppConfig>> = const { RefCell::new(None) };
    static UI_MONITOR: RefCell<Option<SystemResourceMonitor>> = const { RefCell::new(None) };
    static UI_DEVICES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn with_cmd_tx<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&crossbeam_channel::Sender<EngineCommand>) -> R,
{
    UI_CMD_TX.with(|cell| {
        let opt = cell.borrow();
        opt.as_ref().map(f)
    })
}

fn with_config_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut AppConfig) -> R,
{
    UI_CONFIG.with(|cell| {
        let mut opt = cell.borrow_mut();
        opt.as_mut().map(f)
    })
}

fn with_diagnostics<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&AudioDiagnostics) -> R,
{
    UI_DIAGNOSTICS.with(|cell| {
        let opt = cell.borrow();
        opt.as_ref().map(|d| f(d))
    })
}

fn with_monitor<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut SystemResourceMonitor) -> R,
{
    UI_MONITOR.with(|cell| {
        let mut opt = cell.borrow_mut();
        opt.as_mut().map(f)
    })
}

pub fn run_ui_loop(
    cmd_tx: crossbeam_channel::Sender<EngineCommand>,
    diagnostics: Arc<AudioDiagnostics>,
    start_minimized: bool,
    is_admin: bool,
) {
    let initial_cfg = load_config();
    let hinstance = unsafe { GetModuleHandleW(null_mut()) };
    let h_logo_icon = unsafe {
        let icon = LoadImageW(
            hinstance,
            1 as *const u16,
            IMAGE_ICON,
            48,
            48,
            LR_DEFAULTCOLOR,
        ) as HICON;
        if !icon.is_null() {
            icon
        } else {
            LoadIconW(null_mut(), IDI_APPLICATION)
        }
    };

    UI_CMD_TX.with(|c| *c.borrow_mut() = Some(cmd_tx));
    UI_DIAGNOSTICS.with(|d| *d.borrow_mut() = Some(diagnostics));
    UI_CONFIG.with(|cfg| *cfg.borrow_mut() = Some(initial_cfg));
    UI_MONITOR.with(|m| *m.borrow_mut() = Some(SystemResourceMonitor::new()));

    unsafe {
        let class_name = to_wide_null("KeyboardSoundStudioMainWnd");

        let h_icon_big = LoadImageW(
            hinstance,
            1 as *const u16,
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTCOLOR,
        ) as HICON;
        let h_icon_sm = LoadImageW(
            hinstance,
            1 as *const u16,
            IMAGE_ICON,
            16,
            16,
            LR_DEFAULTCOLOR,
        ) as HICON;

        let icon_big = if !h_icon_big.is_null() {
            h_icon_big
        } else {
            LoadIconW(null_mut(), IDI_APPLICATION)
        };
        let icon_sm = if !h_icon_sm.is_null() {
            h_icon_sm
        } else {
            LoadIconW(null_mut(), IDI_APPLICATION)
        };

        let wnd_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_window_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: icon_big,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(), // Custom painted in WM_PAINT
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon_sm,
        };

        RegisterClassExW(&wnd_class);

        // Modern 580 x 670 Window
        let title = to_wide_null("KeyboardSoundStudio - Low-Latency Engine");
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            580,
            670,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );

        if hwnd.is_null() {
            log_event("[UI] Failed to create main window");
            return;
        }

        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon_big as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon_sm as isize);

        // Initialize Windows 11 DWM Immersive Dark Mode for Title Bar
        let dark_mode: i32 = 1;
        DwmSetWindowAttribute(
            hwnd,
            20, // DWMWA_USE_IMMERSIVE_DARK_MODE
            &dark_mode as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            19, // Fallback for Windows 10 1809+
            &dark_mode as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        // Initialize Common Controls
        let icce = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        };
        InitCommonControlsEx(&icce);

        // Initialize GDI Theme
        let theme = GdiTheme::new();
        UI_THEME.set(theme);

        create_ui_controls(hwnd, hinstance, h_logo_icon, is_admin);
        setup_tray_icon(hwnd);

        // Register Global Mute Hotkey (Ctrl+Shift+M)
        RegisterHotKey(hwnd, HOTKEY_MUTE_ID, MOD_CONTROL | MOD_SHIFT, 0x4D);

        if !start_minimized {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }

        // Refresh telemetry every 250ms
        SetTimer(hwnd, ID_TIMER_DIAGNOSTICS, 250, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        UnregisterHotKey(hwnd, HOTKEY_MUTE_ID);
        theme.cleanup();
    }
}

unsafe fn create_ui_controls(hwnd: HWND, hinstance: HMODULE, h_logo_icon: HICON, is_admin: bool) {
    let theme = UI_THEME.get();
    let (font_body, font_metric_val, font_metric_lbl) = (theme.font_body, theme.font_metric_val, theme.font_metric_lbl);
    let (master_vol, sound_en, spatial_en, release_en, selected_dev_id) = UI_CONFIG.with(|c| {
        let cfg = c.borrow();
        if let Some(cf) = cfg.as_ref() {
            (
                cf.master_volume,
                cf.sound_enabled,
                cf.spatial_audio,
                cf.release_sound,
                cf.selected_device_id.clone(),
            )
        } else {
            (0.85, true, true, true, None)
        }
    });

    let create_label = |text: &str, x: i32, y: i32, w: i32, h: i32, font: HFONT| -> HWND {
        let wide = to_wide_null(text);
        let h_lbl = CreateWindowExW(
            0,
            to_wide_null("STATIC").as_ptr(),
            wide.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            x, y, w, h,
            hwnd, null_mut(), hinstance, null_mut(),
        );
        SendMessageW(h_lbl, WM_SETFONT, font as usize, 1);
        h_lbl
    };

    // -------------------------------------------------------------
    // CARD 1 (Top Header): Master Sound Switch
    // -------------------------------------------------------------
    let toggle_txt = if sound_en {
        to_wide_null("[ SOUND: ACTIVE ]")
    } else {
        to_wide_null("[ SOUND: MUTED ]")
    };
    let h_btn_toggle = CreateWindowExW(
        0,
        to_wide_null("BUTTON").as_ptr(),
        toggle_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | (BS_PUSHBUTTON as u32),
        385, 28, 150, 36,
        hwnd,
        ID_BTN_TOGGLE_SOUND as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_btn_toggle, WM_SETFONT, font_body as usize, 1);

    // -------------------------------------------------------------
    // CARD 2: Sound Profile, Spatial Audio & Volume
    // -------------------------------------------------------------
    create_label("Sound Profile:", 38, 128, 95, 20, font_body);

    let h_combo_pack = CreateWindowExW(
        0,
        to_wide_null("COMBOBOX").as_ptr(),
        null_mut(),
        WS_CHILD | WS_VISIBLE | (CBS_DROPDOWNLIST as u32) | WS_VSCROLL,
        140, 125, 245, 180,
        hwnd,
        ID_COMBO_PACK as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_combo_pack, WM_SETFONT, font_body as usize, 1);
    let pack_default = to_wide_null("Cherry MX Blue (DSP Verified)");
    SendMessageW(h_combo_pack, CB_ADDSTRING, 0, pack_default.as_ptr() as isize);
    SendMessageW(h_combo_pack, CB_SETCURSEL, 0, 0);

    let btn_test_txt = to_wide_null("Play Test Sound");
    let h_btn_test = CreateWindowExW(
        0,
        to_wide_null("BUTTON").as_ptr(),
        btn_test_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | (BS_PUSHBUTTON as u32),
        395, 123, 140, 30,
        hwnd,
        ID_BTN_TEST as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_btn_test, WM_SETFONT, font_body as usize, 1);

    create_label("Master Volume:", 38, 168, 100, 20, font_body);

    let h_slider = CreateWindowExW(
        0,
        to_wide_null("msctls_trackbar32").as_ptr(),
        null_mut(),
        WS_CHILD | WS_VISIBLE | TBS_HORZ | TBS_AUTOTICKS,
        140, 165, 320, 28,
        hwnd,
        ID_SLIDER_VOLUME as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_slider, TBM_SETRANGE, 1, ((100 << 16) | 0) as isize);
    SendMessageW(h_slider, TBM_SETPOS, 1, (master_vol * 100.0) as isize);

    let h_slider_label = create_label(&format!("{}%", (master_vol * 100.0) as i32), 472, 168, 60, 20, font_metric_val);

    // 2 Audio Feature Checkboxes (Clean, spacious layout)
    let txt_spatial = to_wide_null("2D Spatial Panning (Acoustic Position)");
    let h_check_spatial = CreateWindowExW(
        0,
        to_wide_null("BUTTON").as_ptr(),
        txt_spatial.as_ptr(),
        WS_CHILD | WS_VISIBLE | (BS_AUTOCHECKBOX as u32),
        38, 204, 255, 22,
        hwnd,
        ID_CHECK_SPATIAL as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_check_spatial, WM_SETFONT, font_body as usize, 1);
    SendMessageW(h_check_spatial, BM_SETCHECK, if spatial_en { BST_CHECKED } else { BST_UNCHECKED } as usize, 0);

    let txt_release = to_wide_null("Upstroke Release Snap (Key Up Sound)");
    let h_check_release = CreateWindowExW(
        0,
        to_wide_null("BUTTON").as_ptr(),
        txt_release.as_ptr(),
        WS_CHILD | WS_VISIBLE | (BS_AUTOCHECKBOX as u32),
        305, 204, 235, 22,
        hwnd,
        ID_CHECK_RELEASE as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_check_release, WM_SETFONT, font_body as usize, 1);
    SendMessageW(h_check_release, BM_SETCHECK, if release_en { BST_CHECKED } else { BST_UNCHECKED } as usize, 0);

    create_label("Dynamic 2D spatial acoustic panning • Clean bottom-out strikes & release snaps • Zero repeat noise", 38, 236, 510, 18, font_metric_lbl);

    // -------------------------------------------------------------
    // CARD 3: Audio Output & Behavior
    // -------------------------------------------------------------
    create_label("Output Device:", 38, 290, 100, 20, font_body);

    let h_combo_device = CreateWindowExW(
        0,
        to_wide_null("COMBOBOX").as_ptr(),
        null_mut(),
        WS_CHILD | WS_VISIBLE | (CBS_DROPDOWNLIST as u32) | WS_VSCROLL,
        140, 287, 395, 180,
        hwnd,
        ID_COMBO_DEVICE as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_combo_device, WM_SETFONT, font_body as usize, 1);

    let def_dev = to_wide_null("Windows Default Output Endpoint (Auto)");
    SendMessageW(h_combo_device, CB_ADDSTRING, 0, def_dev.as_ptr() as isize);
    let devices = enumerate_audio_devices();
    let mut selected_idx = 0usize;
    for (idx, (dev_id, name)) in devices.iter().enumerate() {
        let wide_name = to_wide_null(name);
        SendMessageW(h_combo_device, CB_ADDSTRING, 0, wide_name.as_ptr() as isize);
        if selected_dev_id.as_deref() == Some(dev_id.as_str()) {
            selected_idx = idx + 1;
        }
    }
    SendMessageW(h_combo_device, CB_SETCURSEL, selected_idx, 0);
    UI_DEVICES.with(|d| *d.borrow_mut() = devices);

    let startup_txt = to_wide_null("Start with Windows (Tray)");
    let h_check_startup = CreateWindowExW(
        0,
        to_wide_null("BUTTON").as_ptr(),
        startup_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | (BS_AUTOCHECKBOX as u32),
        38, 332, 185, 24,
        hwnd,
        ID_CHECK_STARTUP as HMENU,
        hinstance,
        null_mut(),
    );
    SendMessageW(h_check_startup, WM_SETFONT, font_body as usize, 1);
    let is_autostart = check_autostart();
    SendMessageW(h_check_startup, BM_SETCHECK, if is_autostart { BST_CHECKED } else { BST_UNCHECKED } as usize, 0);

    if !is_admin {
        let btn_elev_txt = to_wide_null("Elevate for Genshin");
        let h_btn_elev = CreateWindowExW(
            0,
            to_wide_null("BUTTON").as_ptr(),
            btn_elev_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | (BS_PUSHBUTTON as u32),
            232, 330, 140, 26,
            hwnd,
            ID_BTN_ELEVATE as HMENU,
            hinstance,
            null_mut(),
        );
        SendMessageW(h_btn_elev, WM_SETFONT, font_body as usize, 1);
        create_label("Mute: Ctrl+Shift+M", 385, 335, 150, 20, font_metric_lbl);
    } else {
        create_label("Global Mute: Ctrl + Shift + M", 345, 333, 190, 20, font_metric_lbl);
    }

    // -------------------------------------------------------------
    // CARD 4: Real-Time Engine Telemetry (6 Metric Badges)
    // -------------------------------------------------------------
    // Row 1
    create_label("DISPATCH LATENCY", 48, 412, 135, 16, font_metric_lbl);
    let h_val_dispatch = create_label("-- ms", 48, 430, 135, 24, font_metric_val);

    create_label("WASAPI BUFFER", 213, 412, 135, 16, font_metric_lbl);
    let h_val_buffer = create_label("-- ms", 213, 430, 135, 24, font_metric_val);

    create_label("POLYPHONIC VOICES", 378, 412, 135, 16, font_metric_lbl);
    let h_val_voices = create_label("0 / 64", 378, 430, 135, 24, font_metric_val);

    // Row 2
    create_label("LAST KEY & 2D PAN", 48, 472, 135, 16, font_metric_lbl);
    let h_val_key_pos = create_label("Ready", 48, 490, 140, 24, font_metric_val);

    create_label("PROCESS RAM & CPU", 213, 472, 135, 16, font_metric_lbl);
    let h_val_ram_cpu = create_label("0.0M|0%", 213, 490, 135, 24, font_metric_val);

    create_label("TOTAL KEYSTROKES", 378, 472, 135, 16, font_metric_lbl);
    let h_val_keys = create_label("0", 378, 490, 135, 24, font_metric_val);

    // Footer status note (live backend health)
    let h_footer_status = create_label(
        "Initializing audio & input engines...",
        38,
        545,
        510,
        18,
        font_metric_lbl,
    );

    // Save handles into UI_HANDLES Cell
    UI_HANDLES.set(UiHandles {
        h_btn_toggle,
        h_slider_label,
        h_check_spatial,
        h_check_release,
        h_check_startup,
        h_combo_device,
        h_combo_pack,
        h_val_dispatch,
        h_val_buffer,
        h_val_voices,
        h_val_key_pos,
        h_val_ram_cpu,
        h_val_keys,
        h_footer_status,
        h_logo_icon,
        is_admin,
    });
}

unsafe fn setup_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;

    let hinstance = GetModuleHandleW(null_mut());
    let h_tray_icon = LoadImageW(
        hinstance,
        1 as *const u16,
        IMAGE_ICON,
        16,
        16,
        LR_DEFAULTCOLOR,
    ) as HICON;
    nid.hIcon = if !h_tray_icon.is_null() {
        h_tray_icon
    } else {
        LoadIconW(null_mut(), IDI_APPLICATION)
    };

    let tip = to_wide_null("KeyboardSoundStudio (Active - Click to open)");
    let len = tip.len().min(nid.szTip.len());
    nid.szTip[..len].copy_from_slice(&tip[..len]);

    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_tip(hwnd: HWND, is_enabled: bool) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_TIP;

    let tip = if is_enabled {
        to_wide_null("KeyboardSoundStudio (Active - Click to open)")
    } else {
        to_wide_null("KeyboardSoundStudio (Muted - Click to open)")
    };
    let len = tip.len().min(nid.szTip.len());
    nid.szTip[..len].copy_from_slice(&tip[..len]);

    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn relaunch_elevated_on_demand(hwnd: HWND) {
    if let Ok(exe_path) = std::env::current_exe() {
        let exe_wide = to_wide_null(&exe_path.to_string_lossy());
        let verb_wide = to_wide_null("runas");
        let args_wide = to_wide_null("--wait-for-handoff");
        let res = ShellExecuteW(
            hwnd,
            verb_wide.as_ptr(),
            exe_wide.as_ptr(),
            args_wide.as_ptr(),
            null_mut(),
            SW_SHOW,
        );
        if (res as usize) > 32 {
            DestroyWindow(hwnd);
        }
    }
}

unsafe extern "system" fn main_window_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1, // Prevent flickering, custom drawn in WM_PAINT
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);

            let theme = UI_THEME.get();
            let handles = UI_HANDLES.get();

            // 1. Paint Window Background
            let mut rc_client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc_client);
            FillRect(hdc, &rc_client, theme.brush_bg);

            // Setup pen & brush for cards
            SelectObject(hdc, theme.pen_card as _);
            SelectObject(hdc, theme.brush_card as _);
            SetBkMode(hdc, TRANSPARENT as i32);

            // 2. Draw 4 Rounded Card Containers
            // Card 1: Header / Master Switch
            RoundRect(hdc, 22, 14, 552, 88, 12, 12);
            // Card 2: Sound Profile, Spatial & Volume
            RoundRect(hdc, 22, 98, 552, 260, 12, 12);
            // Card 3: Output Device & Autostart
            RoundRect(hdc, 22, 270, 552, 376, 12, 12);
            // Card 4: Real-Time Telemetry
            RoundRect(hdc, 22, 386, 552, 532, 12, 12);

            // 3. Draw 6 Telemetry Tiles inside Card 4
            SelectObject(hdc, theme.pen_tile as _);
            SelectObject(hdc, theme.brush_tile as _);
            // Row 1
            RoundRect(hdc, 36, 404, 192, 458, 8, 8);
            RoundRect(hdc, 201, 404, 357, 458, 8, 8);
            RoundRect(hdc, 366, 404, 522, 458, 8, 8);
            // Row 2
            RoundRect(hdc, 36, 464, 192, 518, 8, 8);
            RoundRect(hdc, 201, 464, 357, 518, 8, 8);
            RoundRect(hdc, 366, 464, 522, 518, 8, 8);

            // 4. Draw Logo and Card Header Text
            if !handles.h_logo_icon.is_null() {
                DrawIconEx(hdc, 34, 20, handles.h_logo_icon, 48, 48, 0, null_mut(), DI_NORMAL);
            }

            SelectObject(hdc, theme.font_title as _);
            SetTextColor(hdc, COLOR_TEXT_WHITE);
            TextOutW(hdc, 92, 20, to_wide_null("KeyboardSoundStudio").as_ptr(), 19);

            SelectObject(hdc, theme.font_subtitle as _);
            SetTextColor(hdc, COLOR_TEXT_MUTED);
            TextOutW(hdc, 92, 44, to_wide_null("Ultra-Low Latency Windows 11 Sound Engine").as_ptr(), 41);

            SelectObject(hdc, theme.font_section as _);
            if handles.is_admin {
                SetTextColor(hdc, COLOR_TEXT_EMERALD);
                let badge = to_wide_null("[ GAME READY: ELEVATED ]  Genshin & Anti-Cheat Ready");
                TextOutW(hdc, 92, 64, badge.as_ptr(), (badge.len() - 1) as i32);
            } else {
                SetTextColor(hdc, COLOR_TEXT_CYAN);
                let badge = to_wide_null("[ STANDARD MODE ]  Zero UAC Prompt • Ready for Desktop");
                TextOutW(hdc, 92, 64, badge.as_ptr(), (badge.len() - 1) as i32);
            }

            SelectObject(hdc, theme.font_section as _);
            SetTextColor(hdc, COLOR_TEXT_CYAN);
            TextOutW(hdc, 38, 106, to_wide_null("SOUND PROFILE & 2D SPATIAL ACOUSTICS").as_ptr(), 36);
            TextOutW(hdc, 38, 278, to_wide_null("AUDIO OUTPUT & BEHAVIOR").as_ptr(), 23);
            TextOutW(hdc, 38, 394, to_wide_null("REAL-TIME ENGINE TELEMETRY").as_ptr(), 26);

            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let h_ctl = lparam as HWND;
            let theme = UI_THEME.get();
            let handles = UI_HANDLES.get();

            let is_tile_val = h_ctl == handles.h_val_dispatch
                || h_ctl == handles.h_val_buffer
                || h_ctl == handles.h_val_voices
                || h_ctl == handles.h_val_key_pos
                || h_ctl == handles.h_val_ram_cpu
                || h_ctl == handles.h_val_keys
                || h_ctl == handles.h_slider_label;

            SetBkMode(hdc, TRANSPARENT as i32);

            let (brush, text_color) = if h_ctl == handles.h_footer_status {
                (theme.brush_bg, COLOR_TEXT_MUTED)
            } else if is_tile_val {
                if h_ctl == handles.h_val_ram_cpu {
                    (theme.brush_tile, COLOR_TEXT_EMERALD)
                } else if h_ctl == handles.h_val_keys {
                    (theme.brush_tile, COLOR_TEXT_WHITE)
                } else {
                    (theme.brush_tile, COLOR_TEXT_CYAN)
                }
            } else {
                (theme.brush_card, COLOR_TEXT_WHITE)
            };

            SetTextColor(hdc, text_color);
            brush as LRESULT
        }
        WM_CTLCOLORDLG => {
            let theme = UI_THEME.get();
            theme.brush_bg as LRESULT
        }
        WM_CTLCOLORBTN => {
            let theme = UI_THEME.get();
            theme.brush_card as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as isize;
            match id {
                ID_BTN_TOGGLE_SOUND => {
                    toggle_sound_state(hwnd);
                }
                ID_CHECK_SPATIAL => {
                    let handles = UI_HANDLES.get();
                    let checked = SendMessageW(handles.h_check_spatial, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    with_config_mut(|cfg| {
                        cfg.spatial_audio = checked;
                        let _ = save_config(cfg);
                    });
                    with_cmd_tx(|tx| {
                        let _ = tx.send(EngineCommand::SetSpatial(checked));
                    });
                }
                ID_CHECK_RELEASE => {
                    let handles = UI_HANDLES.get();
                    let checked = SendMessageW(handles.h_check_release, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    with_config_mut(|cfg| {
                        cfg.release_sound = checked;
                        let _ = save_config(cfg);
                    });
                    with_cmd_tx(|tx| {
                        let _ = tx.send(EngineCommand::SetRelease(checked));
                    });
                }
                ID_CHECK_STARTUP => {
                    let handles = UI_HANDLES.get();
                    let checked = SendMessageW(handles.h_check_startup, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    let _ = set_autostart(checked);
                    with_config_mut(|cfg| {
                        cfg.start_with_windows = checked;
                        let _ = save_config(cfg);
                    });
                }
                ID_BTN_ELEVATE => {
                    relaunch_elevated_on_demand(hwnd);
                }
                ID_BTN_TEST => {
                    with_cmd_tx(|tx| {
                        let _ = tx.send(EngineCommand::TriggerTestSound);
                    });
                }
                ID_COMBO_DEVICE => {
                    let code = (wparam >> 16) & 0xFFFF;
                    if code == 1 {
                        // CBN_SELCHANGE
                        let handles = UI_HANDLES.get();
                        let sel = SendMessageW(handles.h_combo_device, CB_GETCURSEL, 0, 0);
                        let dev_id = if sel <= 0 {
                            None
                        } else {
                            UI_DEVICES.with(|d| {
                                d.borrow().get((sel - 1) as usize).map(|(id, _)| id.clone())
                            })
                        };
                        with_config_mut(|cfg| {
                            cfg.selected_device_id = dev_id.clone();
                            let _ = save_config(cfg);
                        });
                        with_cmd_tx(|tx| {
                            let _ = tx.send(EngineCommand::SetDevice(dev_id));
                        });
                    }
                }
                _ => {}
            }
            0
        }
        WM_HSCROLL => {
            let h_slider = lparam as HWND;
            let pos = SendMessageW(h_slider, TBM_GETPOS, 0, 0) as f32;
            let vol = (pos / 100.0).clamp(0.0, 1.0);

            // 1. Immediately dispatch volume change to audio engine
            with_cmd_tx(|tx| {
                let _ = tx.send(EngineCommand::SetVolume(vol));
            });

            // 2. Update visual slider percentage label
            let handles = UI_HANDLES.get();
            if !handles.h_slider_label.is_null() {
                let wide_label = to_wide_null(&format!("{}%", pos as i32));
                SetWindowTextW(handles.h_slider_label, wide_label.as_ptr());
            }

            // 3. Update config in memory and save
            with_config_mut(|cfg| {
                cfg.master_volume = vol;
                let _ = save_config(cfg);
            });

            0
        }
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_MUTE_ID {
                toggle_sound_state(hwnd);
            }
            0
        }
        WM_TIMER => {
            if wparam == ID_TIMER_DIAGNOSTICS {
                update_diagnostics_display();
            }
            0
        }
        WM_TRAYICON => {
            let event = (lparam & 0xFFFF) as u32;
            match event {
                WM_LBUTTONDBLCLK | WM_LBUTTONUP => {
                    ShowWindow(hwnd, SW_SHOW);
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
                WM_RBUTTONUP => {
                    show_tray_popup_menu(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            // Hide to system tray without terminating or muting the sound engine
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn toggle_sound_state(hwnd: HWND) {
    let mut new_state = true;
    with_config_mut(|cfg| {
        cfg.sound_enabled = !cfg.sound_enabled;
        new_state = cfg.sound_enabled;
        let _ = save_config(cfg);
    });

    with_cmd_tx(|tx| {
        let _ = tx.send(EngineCommand::SetEnabled(new_state));
    });

    let handles = UI_HANDLES.get();
    if !handles.h_btn_toggle.is_null() {
        let txt = if new_state {
            to_wide_null("[ SOUND: ACTIVE ]")
        } else {
            to_wide_null("[ SOUND: MUTED ]")
        };
        SetWindowTextW(handles.h_btn_toggle, txt.as_ptr());
    }

    update_tray_tip(hwnd, new_state);
    InvalidateRect(hwnd, null_mut(), 1);
}

unsafe fn show_tray_popup_menu(hwnd: HWND) {
    let hmenu = CreatePopupMenu();
    let is_enabled = UI_CONFIG.with(|c| {
        c.borrow().as_ref().map(|cfg| cfg.sound_enabled).unwrap_or(true)
    });

    let check_flag = if is_enabled { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(hmenu, MF_STRING | check_flag, ID_TRAY_TOGGLE_SOUND, to_wide_null("Sound Enabled").as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null_mut());
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_OPEN, to_wide_null("Open Dashboard").as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null_mut());
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_EXIT, to_wide_null("Exit").as_ptr());

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenuEx(
        hmenu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        hwnd,
        null_mut(),
    ) as usize;

    DestroyMenu(hmenu);

    match cmd {
        ID_TRAY_TOGGLE_SOUND => {
            toggle_sound_state(hwnd);
        }
        ID_TRAY_OPEN => {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
        ID_TRAY_EXIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe fn update_diagnostics_display() {
    let handles = UI_HANDLES.get();
    if handles.h_val_dispatch.is_null() {
        return;
    }

    let diag = with_diagnostics(|d| d.snapshot()).unwrap_or_default();
    let (ram_mb, cpu_pct) = with_monitor(|mon| {
        let bytes = mon.get_working_set_bytes();
        let cpu = mon.sample_cpu();
        ((bytes as f64) / (1024.0 * 1024.0), cpu)
    }).unwrap_or((0.0, 0.0));

    // 1. Dispatch Latency
    let disp_text = if diag.dispatch_latency_us > 0.0 {
        format!("{:.2} ms", diag.dispatch_latency_us / 1000.0)
    } else {
        "-- ms".to_string()
    };
    SetWindowTextW(handles.h_val_dispatch, to_wide_null(&disp_text).as_ptr());

    // 2. Buffer Latency
    let buf_text = format!("{:.2} ms", diag.wasapi_buffer_latency_ms);
    SetWindowTextW(handles.h_val_buffer, to_wide_null(&buf_text).as_ptr());

    // 3. Voices
    let voc_text = format!("{} / 64", diag.active_voices);
    SetWindowTextW(handles.h_val_voices, to_wide_null(&voc_text).as_ptr());

    // 4. Last Key & 2D Spatial Pan
    let key_pos_text = if diag.last_key_name != "None" && diag.last_key_name != "UnknownKey" {
        format!("{}[{:.1},{:.1}]", diag.last_key_name, diag.last_pan_x, diag.last_pan_y)
    } else {
        "Center [0,0]".to_string()
    };
    SetWindowTextW(handles.h_val_key_pos, to_wide_null(&key_pos_text).as_ptr());

    // 5. RAM & CPU
    let ram_cpu_text = format!("{:.1}M|{:.0}%", ram_mb, cpu_pct);
    SetWindowTextW(handles.h_val_ram_cpu, to_wide_null(&ram_cpu_text).as_ptr());

    // 6. Keys
    let keys_text = format!("{}", diag.total_keystrokes);
    SetWindowTextW(handles.h_val_keys, to_wide_null(&keys_text).as_ptr());

    // 7. Backend Health Footer
    if !handles.h_footer_status.is_null() {
        let audio_lbl = if diag.audio_active { "Audio: Online" } else { "Audio: Recovering..." };
        let input_lbl = if diag.input_active { "RawInput: Active" } else { "RawInput: Starting..." };
        let footer = format!("{} • {} • Lock-free SPSC • Non-keylogging", audio_lbl, input_lbl);
        SetWindowTextW(handles.h_footer_status, to_wide_null(&footer).as_ptr());
    }
}
