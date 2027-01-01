//! Simulated Ctrl+V keystrokes (Single Responsibility: SendInput wiring).
//!
//! Releases held modifiers (Shift/Alt/Win) first so Ctrl+V never becomes
//! another shortcut, then sends Ctrl+V via `SendInput`.

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_CONTROL: u16 = 0x11;
const VK_V: u16 = 0x56;

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct KEYBDINPUT {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct INPUT {
    r#type: u32,
    ki: KEYBDINPUT,
    // MOUSEINPUT is the largest union member: 8 bytes more than KEYBDINPUT on x64.
    padding: [u8; 8],
}

// SendInput rejects every call whose cbSize differs from the real INPUT size.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<INPUT>() == 40);

#[link(name = "user32")]
extern "system" {
    fn SendInput(c_inputs: u32, p_inputs: *const INPUT, cb_size: i32) -> u32;
    fn GetAsyncKeyState(vk: i32) -> i16;
}

/// Keys that would turn Ctrl+V into another shortcut while the user still
/// holds them, e.g. Shift right after Ctrl+Shift+Z: Shift, Alt, both Win keys.
const OTHER_MODIFIERS: [u16; 4] = [0x10, 0x12, 0x5B, 0x5C];

/// Ctrl+V as (virtual key, flags), releasing the held modifiers first.
fn ctrl_v_strokes(is_down: impl Fn(u16) -> bool) -> Vec<(u16, u32)> {
    OTHER_MODIFIERS
        .into_iter()
        .filter(|vk| is_down(*vk))
        .map(|vk| (vk, KEYEVENTF_KEYUP))
        .chain([
            (VK_CONTROL, 0),
            (VK_V, 0),
            (VK_V, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ])
        .collect()
}

/// Simulate Ctrl+V key combination via Windows SendInput
pub fn simulate_ctrl_v() -> bool {
    let make_key = |vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        ki: KEYBDINPUT {
            w_vk: vk,
            w_scan: 0,
            dw_flags: flags,
            time: 0,
            dw_extra_info: 0,
        },
        padding: [0u8; 8],
    };

    // The high bit of the state is set while the key is down.
    let inputs: Vec<INPUT> = ctrl_v_strokes(|vk| unsafe { GetAsyncKeyState(vk.into()) } < 0)
        .into_iter()
        .map(|(vk, flags)| make_key(vk, flags))
        .collect();

    unsafe {
        let sent = SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        sent == inputs.len() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_modifiers_are_released_before_ctrl_v() {
        let ctrl_v = [
            (VK_CONTROL, 0),
            (VK_V, 0),
            (VK_V, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        assert_eq!(ctrl_v_strokes(|_| false), ctrl_v);
        let with_shift = ctrl_v_strokes(|vk| vk == 0x10);
        assert_eq!(with_shift[0], (0x10, KEYEVENTF_KEYUP));
        assert_eq!(with_shift[1..], ctrl_v);
    }
}
