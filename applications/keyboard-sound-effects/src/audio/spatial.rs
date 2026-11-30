//! 2D Keyboard Spatialization Engine
//! Maps physical keyboard hardware scancodes to normalized 2D spatial coordinates (X, Y)
//! and calculates multi-channel speaker gains (Stereo, Quadraphonic, 5.1, 7.1).

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2};

#[derive(Clone, Copy, Debug)]
pub struct KeyCoord {
    pub x: f32, // -1.0 (Far Left) to +1.0 (Far Right)
    pub y: f32, // -1.0 (Bottom/Space Row) to +1.0 (Top/Function Row)
    pub name: &'static str,
}

impl Default for KeyCoord {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            name: "UnknownKey",
        }
    }
}

/// Constant-power multichannel spatial gain calculator.
/// Returns precomputed gains for up to 8 channels.
#[inline]
pub fn calculate_spatial_gains(x: f32, y: f32, channel_count: usize, spatial_enabled: bool) -> [f32; 8] {
    let mut gains = [0.0f32; 8];
    if !spatial_enabled {
        // Centered stereo fallback
        gains[0] = FRAC_1_SQRT_2;
        gains[1] = FRAC_1_SQRT_2;
        return gains;
    }

    let h = ((x + 1.0) * 0.5).clamp(0.0, 1.0); // 0.0 = Far Left, 1.0 = Far Right
    let v = ((y + 1.0) * 0.5).clamp(0.0, 1.0); // 0.0 = Rear/Bottom, 1.0 = Front/Top

    match channel_count {
        1 => {
            gains[0] = 1.0;
        }
        2 => {
            // Stereo Constant-Power Panning Law:
            // cos(theta) for Left, sin(theta) for Right (Power sum = 1.0)
            let theta = h * FRAC_PI_2;
            gains[0] = theta.cos();
            gains[1] = theta.sin();
        }
        4 => {
            // 4.0 Quadraphonic 2D Vector Panning:
            // Ch 0: Front Left (Top-Left)
            // Ch 1: Front Right (Top-Right)
            // Ch 2: Rear Left (Bottom-Left)
            // Ch 3: Rear Right (Bottom-Right)
            let cos_h = (h * FRAC_PI_2).cos();
            let sin_h = (h * FRAC_PI_2).sin();
            let sin_v = (v * FRAC_PI_2).sin(); // Front / Top
            let cos_v = (v * FRAC_PI_2).cos(); // Rear / Bottom

            gains[0] = cos_h * sin_v; // Top-Left
            gains[1] = sin_h * sin_v; // Top-Right
            gains[2] = cos_h * cos_v; // Bottom-Left (e.g. Left Control: h=0, v=0 -> gains[2] = 1.0)
            gains[3] = sin_h * cos_v; // Bottom-Right
        }
        6 => {
            // 5.1 Surround Sound:
            // Ch 0: Front Left, Ch 1: Front Right, Ch 2: Center, Ch 3: LFE (sub), Ch 4: Rear Left, Ch 5: Rear Right
            let cos_h = (h * FRAC_PI_2).cos();
            let sin_h = (h * FRAC_PI_2).sin();
            let sin_v = (v * FRAC_PI_2).sin();
            let cos_v = (v * FRAC_PI_2).cos();

            gains[0] = cos_h * sin_v;
            gains[1] = sin_h * sin_v;
            // Center channel gets keys near the middle (e.g. B, Space, G, H)
            let center_weight = (1.0 - (x.abs() * 2.0)).max(0.0);
            gains[2] = center_weight * FRAC_1_SQRT_2;
            gains[3] = 0.20; // Subtle low-frequency mechanical punch
            gains[4] = cos_h * cos_v; // Rear Left
            gains[5] = sin_h * cos_v; // Rear Right
        }
        _ => {
            // 7.1 Surround Sound
            let cos_h = (h * FRAC_PI_2).cos();
            let sin_h = (h * FRAC_PI_2).sin();
            let sin_v = (v * FRAC_PI_2).sin();
            let cos_v = (v * FRAC_PI_2).cos();

            gains[0] = cos_h * sin_v;
            gains[1] = sin_h * sin_v;
            gains[2] = (1.0 - x.abs()).max(0.0) * 0.5;
            gains[3] = 0.20;
            gains[4] = cos_h * cos_v;
            gains[5] = sin_h * cos_v;
            gains[6] = cos_h * 0.707; // Side Left
            gains[7] = sin_h * 0.707; // Side Right
        }
    }

    gains
}

/// Retrieves physical 2D key coordinates for a given scancode index (0..512).
#[inline]
pub fn get_key_coord(scancode_index: usize) -> KeyCoord {
    if scancode_index < 512 {
        let coord = SCANCODE_COORDS[scancode_index];
        if coord.name != "UnknownKey" {
            return coord;
        }
    }
    KeyCoord {
        x: 0.0,
        y: 0.0,
        name: "GenericKey",
    }
}

pub static SCANCODE_COORDS: [KeyCoord; 512] = init_scancode_coords();

const fn init_scancode_coords() -> [KeyCoord; 512] {
    let mut coords = [KeyCoord { x: 0.0, y: 0.0, name: "UnknownKey" }; 512];

    // --- ROW 5: Function Row (Y = +1.0) ---
    coords[0x01] = KeyCoord { x: -1.00, y: 1.00, name: "Escape" };
    coords[0x3B] = KeyCoord { x: -0.78, y: 1.00, name: "F1" };
    coords[0x3C] = KeyCoord { x: -0.68, y: 1.00, name: "F2" };
    coords[0x3D] = KeyCoord { x: -0.58, y: 1.00, name: "F3" };
    coords[0x3E] = KeyCoord { x: -0.48, y: 1.00, name: "F4" };
    coords[0x3F] = KeyCoord { x: -0.30, y: 1.00, name: "F5" };
    coords[0x40] = KeyCoord { x: -0.20, y: 1.00, name: "F6" };
    coords[0x41] = KeyCoord { x: -0.10, y: 1.00, name: "F7" };
    coords[0x42] = KeyCoord { x:  0.00, y: 1.00, name: "F8" };
    coords[0x43] = KeyCoord { x:  0.20, y: 1.00, name: "F9" };
    coords[0x44] = KeyCoord { x:  0.30, y: 1.00, name: "F10" };
    coords[0x57] = KeyCoord { x:  0.40, y: 1.00, name: "F11" };
    coords[0x58] = KeyCoord { x:  0.50, y: 1.00, name: "F12" };
    coords[0x46] = KeyCoord { x:  0.75, y: 1.00, name: "ScrollLock" };

    // --- ROW 4: Number Row (Y = +0.60) ---
    coords[0x29] = KeyCoord { x: -0.95, y: 0.60, name: "Backquote" };
    coords[0x02] = KeyCoord { x: -0.82, y: 0.60, name: "Digit1" };
    coords[0x03] = KeyCoord { x: -0.69, y: 0.60, name: "Digit2" };
    coords[0x04] = KeyCoord { x: -0.56, y: 0.60, name: "Digit3" };
    coords[0x05] = KeyCoord { x: -0.43, y: 0.60, name: "Digit4" };
    coords[0x06] = KeyCoord { x: -0.30, y: 0.60, name: "Digit5" };
    coords[0x07] = KeyCoord { x: -0.17, y: 0.60, name: "Digit6" };
    coords[0x08] = KeyCoord { x: -0.04, y: 0.60, name: "Digit7" };
    coords[0x09] = KeyCoord { x:  0.09, y: 0.60, name: "Digit8" };
    coords[0x0A] = KeyCoord { x:  0.22, y: 0.60, name: "Digit9" };
    coords[0x0B] = KeyCoord { x:  0.35, y: 0.60, name: "Digit0" };
    coords[0x0C] = KeyCoord { x:  0.48, y: 0.60, name: "Minus" };
    coords[0x0D] = KeyCoord { x:  0.61, y: 0.60, name: "Equal" };
    coords[0x0E] = KeyCoord { x:  0.85, y: 0.60, name: "Backspace" };

    // --- ROW 3: Tab / QWERTY Row (Y = +0.20) ---
    coords[0x0F] = KeyCoord { x: -0.92, y: 0.20, name: "Tab" };
    coords[0x10] = KeyCoord { x: -0.78, y: 0.20, name: "KeyQ" };
    coords[0x11] = KeyCoord { x: -0.65, y: 0.20, name: "KeyW" };
    coords[0x12] = KeyCoord { x: -0.52, y: 0.20, name: "KeyE" };
    coords[0x13] = KeyCoord { x: -0.39, y: 0.20, name: "KeyR" };
    coords[0x14] = KeyCoord { x: -0.26, y: 0.20, name: "KeyT" };
    coords[0x15] = KeyCoord { x: -0.13, y: 0.20, name: "KeyY" };
    coords[0x16] = KeyCoord { x:  0.00, y: 0.20, name: "KeyU" };
    coords[0x17] = KeyCoord { x:  0.13, y: 0.20, name: "KeyI" };
    coords[0x18] = KeyCoord { x:  0.26, y: 0.20, name: "KeyO" };
    coords[0x19] = KeyCoord { x:  0.39, y: 0.20, name: "KeyP" };
    coords[0x1A] = KeyCoord { x:  0.52, y: 0.20, name: "BracketLeft" };
    coords[0x1B] = KeyCoord { x:  0.65, y: 0.20, name: "BracketRight" };
    coords[0x2B] = KeyCoord { x:  0.82, y: 0.20, name: "Backslash" };

    // --- ROW 2: Home / ASDF Row (Y = -0.20) ---
    coords[0x3A] = KeyCoord { x: -0.92, y: -0.20, name: "CapsLock" };
    coords[0x1E] = KeyCoord { x: -0.75, y: -0.20, name: "KeyA" };
    coords[0x1F] = KeyCoord { x: -0.62, y: -0.20, name: "KeyS" };
    coords[0x20] = KeyCoord { x: -0.49, y: -0.20, name: "KeyD" };
    coords[0x21] = KeyCoord { x: -0.36, y: -0.20, name: "KeyF" };
    coords[0x22] = KeyCoord { x: -0.23, y: -0.20, name: "KeyG" };
    coords[0x23] = KeyCoord { x: -0.10, y: -0.20, name: "KeyH" };
    coords[0x24] = KeyCoord { x:  0.03, y: -0.20, name: "KeyJ" };
    coords[0x25] = KeyCoord { x:  0.16, y: -0.20, name: "KeyK" };
    coords[0x26] = KeyCoord { x:  0.29, y: -0.20, name: "KeyL" };
    coords[0x27] = KeyCoord { x:  0.42, y: -0.20, name: "Semicolon" };
    coords[0x28] = KeyCoord { x:  0.55, y: -0.20, name: "Quote" };
    coords[0x1C] = KeyCoord { x:  0.85, y: -0.20, name: "Enter" };

    // --- ROW 1: Shift / ZXCV Row (Y = -0.60) ---
    coords[0x2A] = KeyCoord { x: -0.92, y: -0.60, name: "ShiftLeft" };
    coords[0x2C] = KeyCoord { x: -0.70, y: -0.60, name: "KeyZ" };
    coords[0x2D] = KeyCoord { x: -0.57, y: -0.60, name: "KeyX" };
    coords[0x2E] = KeyCoord { x: -0.44, y: -0.60, name: "KeyC" };
    coords[0x2F] = KeyCoord { x: -0.31, y: -0.60, name: "KeyV" };
    coords[0x30] = KeyCoord { x: -0.05, y: -0.60, name: "KeyB" }; // Middle key
    coords[0x31] = KeyCoord { x:  0.08, y: -0.60, name: "KeyN" };
    coords[0x32] = KeyCoord { x:  0.21, y: -0.60, name: "KeyM" };
    coords[0x33] = KeyCoord { x:  0.34, y: -0.60, name: "Comma" };
    coords[0x34] = KeyCoord { x:  0.47, y: -0.60, name: "Period" };
    coords[0x35] = KeyCoord { x:  0.60, y: -0.60, name: "Slash" };
    coords[0x36] = KeyCoord { x:  0.85, y: -0.60, name: "ShiftRight" };

    // --- ROW 0: Bottom Row (Y = -1.00) ---
    coords[0x1D] = KeyCoord { x: -1.00, y: -1.00, name: "ControlLeft" }; // Left-side bottom!
    coords[0x38] = KeyCoord { x: -0.65, y: -1.00, name: "AltLeft" };
    coords[0x39] = KeyCoord { x:  0.00, y: -1.00, name: "Space" }; // Middle key (both speakers)!

    // --- EXTENDED KEYS (E0: 256 + Code) ---
    coords[256 + 0x38] = KeyCoord { x: 0.65, y: -1.00, name: "AltRight" };
    coords[256 + 0x1D] = KeyCoord { x: 0.85, y: -1.00, name: "ControlRight" };

    // Navigation Cluster
    coords[256 + 0x52] = KeyCoord { x: 0.72, y:  0.40, name: "Insert" };
    coords[256 + 0x53] = KeyCoord { x: 0.72, y:  0.10, name: "Delete" };
    coords[256 + 0x47] = KeyCoord { x: 0.82, y:  0.40, name: "Home" };
    coords[256 + 0x4F] = KeyCoord { x: 0.82, y:  0.10, name: "End" };
    coords[256 + 0x49] = KeyCoord { x: 0.92, y:  0.40, name: "PageUp" };
    coords[256 + 0x51] = KeyCoord { x: 0.92, y:  0.10, name: "PageDown" };

    // Arrow Cluster
    coords[256 + 0x4B] = KeyCoord { x: 0.72, y: -0.90, name: "ArrowLeft" };
    coords[256 + 0x50] = KeyCoord { x: 0.82, y: -0.90, name: "ArrowDown" };
    coords[256 + 0x4D] = KeyCoord { x: 0.92, y: -0.90, name: "ArrowRight" };
    coords[256 + 0x48] = KeyCoord { x: 0.82, y: -0.65, name: "ArrowUp" };

    // Numpad Cluster (Far Right: X in [0.85, 1.0])
    coords[0x45]       = KeyCoord { x: 0.85, y:  0.30, name: "NumLock" };
    coords[256 + 0x35] = KeyCoord { x: 0.90, y:  0.30, name: "NumpadDivide" };
    coords[0x37]       = KeyCoord { x: 0.95, y:  0.30, name: "NumpadMultiply" };
    coords[0x4A]       = KeyCoord { x: 1.00, y:  0.30, name: "NumpadSubtract" };

    coords[0x47]       = KeyCoord { x: 0.85, y:  0.00, name: "Numpad7" };
    coords[0x48]       = KeyCoord { x: 0.90, y:  0.00, name: "Numpad8" };
    coords[0x49]       = KeyCoord { x: 0.95, y:  0.00, name: "Numpad9" };
    coords[0x4E]       = KeyCoord { x: 1.00, y:  0.00, name: "NumpadAdd" };

    coords[0x4B]       = KeyCoord { x: 0.85, y: -0.30, name: "Numpad4" };
    coords[0x4C]       = KeyCoord { x: 0.90, y: -0.30, name: "Numpad5" };
    coords[0x4D]       = KeyCoord { x: 0.95, y: -0.30, name: "Numpad6" };

    coords[0x4F]       = KeyCoord { x: 0.85, y: -0.60, name: "Numpad1" };
    coords[0x50]       = KeyCoord { x: 0.90, y: -0.60, name: "Numpad2" };
    coords[0x51]       = KeyCoord { x: 0.95, y: -0.60, name: "Numpad3" };
    coords[256 + 0x1C] = KeyCoord { x: 1.00, y: -0.60, name: "NumpadEnter" };

    coords[0x52]       = KeyCoord { x: 0.88, y: -0.90, name: "Numpad0" };
    coords[0x53]       = KeyCoord { x: 0.96, y: -0.90, name: "NumpadDecimal" };

    coords
}
