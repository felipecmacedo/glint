//! The microphone: whether it is muted, the shortcut that changes it, and its display. That one is
//! a window of its own, because it can stay on screen while the others come and go.

use crate::{Endpoint, FRAME_MS, WM_MIC, config::Mic, open_endpoint, osd::Osd};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{Foundation::*, Media::Audio::*, UI::WindowsAndMessaging::*},
    core::*,
};

const HIDE_TIMER: usize = 1;
const FRAME_TIMER: usize = 2;
/// Checks whether a game came to the front or left it.
const GAME_TIMER: usize = 3;

thread_local! {
    static WINDOW: Cell<HWND> = Cell::default();
    static DISPLAY: RefCell<Osd> = RefCell::new(Osd::new());
    /// The default microphone, and the one for calls if it is another.
    static DEVICES: RefCell<Vec<Endpoint>> = const { RefCell::new(Vec::new()) };
    /// Nothing without a microphone.
    static MUTED: Cell<Option<bool>> = const { Cell::new(None) };
}

pub fn create(instance: HINSTANCE) -> Result<()> {
    let class = w!("GlintMic");
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        WINDOW.set(CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class, w!("Glint"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None,
        )?);
    }
    configure();
    Ok(())
}

pub fn release() {
    DISPLAY.with_borrow_mut(Osd::release);
    DEVICES.set(Vec::new());
}

/// The settings changed.
pub fn configure() {
    DISPLAY.with_borrow_mut(Osd::reload_config);
    if settings().enabled && DEVICES.with_borrow(Vec::is_empty) {
        open_devices();
    } else if !settings().enabled {
        DEVICES.set(Vec::new());
    }
    refresh(false);
}

/// Another microphone is the default one.
pub fn device_changed() {
    if settings().enabled {
        open_devices();
        refresh(false);
    }
}

/// Mutes every microphone in use, or none if all of them were muted.
pub fn toggle() {
    let muted = read() == Some(true);
    DEVICES.with_borrow(|devices| {
        for device in devices {
            unsafe { _ = device.volume.SetMute(!muted, std::ptr::null()) };
        }
    });
}

pub fn area() -> Option<RECT> {
    DISPLAY.with_borrow(Osd::area)
}

fn settings() -> Mic {
    DISPLAY.with_borrow(|display| display.config.mic)
}

fn open_devices() {
    let mut devices: Vec<Endpoint> = Vec::new();
    for role in [eMultimedia, eCommunications] {
        if let Ok(device) = open_endpoint(WINDOW.get(), eCapture, role, WM_MIC)
            && devices.iter().all(|other| other.id != device.id)
        {
            devices.push(device);
        }
    }
    DEVICES.set(devices);
}

fn read() -> Option<bool> {
    DEVICES.with_borrow(|devices| {
        let muted = devices.iter().map(|device| unsafe { device.volume.GetMute() }.is_ok_and(|muted| muted.as_bool()));
        (!devices.is_empty()).then(|| muted.fold(true, |all, one| all && one))
    })
}

/// Shows or hides the display for the current state. `preview` shows it even if nothing changed.
pub fn refresh(preview: bool) {
    let hwnd = WINDOW.get();
    let (now, game_mode) = (read(), DISPLAY.with_borrow(|display| display.config.game_mode));
    let before = MUTED.replace(now);
    let news = preview || before.is_some() && now.is_some() && before != now;
    let Mic { enabled, keep, .. } = settings();
    let stays = enabled && keep && now == Some(true);
    let visible = DISPLAY.with_borrow(|display| display.area().is_some());
    unsafe {
        if stays && game_mode {
            SetTimer(Some(hwnd), GAME_TIMER, 1000, None);
        } else {
            _ = KillTimer(Some(hwnd), GAME_TIMER);
        }
        match now {
            Some(muted) if enabled && !crate::quiet() => {
                if news || stays && !visible {
                    _ = DISPLAY.with_borrow_mut(|display| display.show_mic(muted));
                    frame(hwnd);
                    // It keeps its place, and the others move.
                    crate::make_room();
                }
                if stays {
                    _ = KillTimer(Some(hwnd), HIDE_TIMER);
                } else if news || visible {
                    SetTimer(Some(hwnd), HIDE_TIMER, DISPLAY.with_borrow(Osd::display_ms), None);
                }
            }
            _ if visible => hide(hwnd),
            _ => {}
        }
    }
}

fn hide(hwnd: HWND) {
    unsafe { _ = KillTimer(Some(hwnd), HIDE_TIMER) };
    DISPLAY.with_borrow_mut(Osd::hide);
    frame(hwnd);
}

fn frame(hwnd: HWND) {
    let moving = DISPLAY.with_borrow_mut(|display| display.frame(hwnd));
    unsafe {
        if moving {
            SetTimer(Some(hwnd), FRAME_TIMER, FRAME_MS, None);
        } else {
            _ = KillTimer(Some(hwnd), FRAME_TIMER);
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MIC => refresh(false),
        // It can be on screen for hours, so it follows the changes of the screen.
        WM_DISPLAYCHANGE => {
            if DISPLAY.with_borrow_mut(|display| display.area().is_some() && display.place().is_ok()) {
                frame(hwnd);
            }
        }
        WM_TIMER if wparam.0 == HIDE_TIMER => hide(hwnd),
        WM_TIMER if wparam.0 == GAME_TIMER => refresh(false),
        WM_TIMER => frame(hwnd),
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}
