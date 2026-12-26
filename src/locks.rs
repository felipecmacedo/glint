//! Caps Lock, Num Lock, Scroll Lock and Fn Lock.

use windows::{
    Win32::{
        Foundation::*,
        UI::{Input::{KeyboardAndMouse::*, *}},
    },
    core::*,
};

pub const NAMES: [&str; 4] = ["Caps Lock", "Num Lock", "Scroll Lock", "Fn Lock"];
pub const FN: usize = 3;

/// Sends WM_INPUT to `hwnd` for each key, also while other programs have the focus.
/// Unlike a keyboard hook, this does not delay the keys.
pub fn listen(hwnd: HWND, on: bool) -> Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { HWND::default() },
    };
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
}

/// Whether Caps Lock, Num Lock and Scroll Lock are on.
pub fn states() -> [bool; FN] {
    [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].map(|key| unsafe { GetKeyState(key.0 as i32) } & 1 != 0)
}

/// Windows has no Fn Lock: most keyboards handle it themselves. Some send a key that Windows does
/// not know, which is what this returns for a WM_INPUT message.
/// shortcut: misses keyboards that report it through a maker's own driver, add those one by one.
pub fn unknown_key(input: LPARAM) -> Option<u32> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(input.0 as _), RID_INPUT, Some(&mut raw as *mut _ as _), &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let key = unsafe { raw.data.keyboard };
    signal(key.MakeCode, key.Flags, key.VKey)
}

fn signal(scan: u16, flags: u16, key: u16) -> Option<u32> {
    let released = flags & 1 != 0;
    // Print Screen and the arrows come with fake Shift keys. 0 and 0xFF are not keys either.
    let noise = [0, 0x2A, 0x36, 0xFF].contains(&scan);
    (key == 0xFF && !released && !noise).then_some((flags as u32 & 6) << 16 | scan as u32)
}

#[cfg(test)]
mod tests {
    use super::signal;

    #[test]
    fn only_unknown_keys_can_be_fn_lock() {
        assert_eq!(signal(0x6E, 2, 0xFF), Some(0x2006E));
        assert_eq!(signal(0x6E, 3, 0xFF), None); // released
        assert_eq!(signal(0x2A, 2, 0xFF), None); // fake Shift
        assert_eq!(signal(0x01, 0, 0x1B), None); // Esc
    }
}
