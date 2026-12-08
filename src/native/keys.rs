//! Keyboard: winit key codes to the Windows virtual-key codes the
//! engine (and the original programs) use.

use super::*;

/// Windows virtual-key code for a key, as delivered in `WM_KEYDOWN`.
pub(crate) fn vk(k: KeyCode) -> Option<u32> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const NUMPAD: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    const FKEYS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = LETTERS.iter().position(|c| *c == k) {
        return Some(b'A' as u32 + i as u32);
    }
    if let Some(i) = DIGITS.iter().position(|c| *c == k) {
        return Some(b'0' as u32 + i as u32);
    }
    if let Some(i) = NUMPAD.iter().position(|c| *c == k) {
        return Some(0x60 + i as u32);
    }
    if let Some(i) = FKEYS.iter().position(|c| *c == k) {
        return Some(0x70 + i as u32);
    }
    let v = match k {
        Space => 0x20,
        Backquote => 0xC0,
        Minus => 0xBD,
        Equal => 0xBB,
        BracketLeft => 0xDB,
        BracketRight => 0xDD,
        Backslash => 0xDC,
        Semicolon => 0xBA,
        Quote => 0xDE,
        Comma => 0xBC,
        Period => 0xBE,
        Slash => 0xBF,
        Pause => 0x13,
        Escape => 0x1B,
        Tab => 0x09,
        ControlLeft | ControlRight => 0x11,
        ShiftLeft | ShiftRight => 0x10,
        AltLeft | AltRight => 0x12,
        Backspace => 0x08,
        Enter | NumpadEnter => 0x0D,
        Home => 0x24,
        End => 0x23,
        Delete => 0x2E,
        Insert => 0x2D,
        PageUp => 0x21,
        PageDown => 0x22,
        ArrowUp => 0x26,
        ArrowDown => 0x28,
        ArrowLeft => 0x25,
        ArrowRight => 0x27,
        NumpadMultiply => 0x6A,
        NumpadDivide => 0x6F,
        NumpadAdd => 0x6B,
        NumpadSubtract => 0x6D,
        NumpadDecimal => 0x6E,
        _ => return None,
    };
    Some(v)
}
