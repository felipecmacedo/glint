//! The brightness of a built-in screen, such as that of a laptop.

use crate::{WM_BRIGHTNESS, WM_BRIGHTNESS_READY};
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Rpc::*, Variant::*, Wmi::*},
        UI::{Accessibility::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::*,
};

/// Posts WM_BRIGHTNESS to `hwnd` with the new percentage each time it changes, whatever changed it.
/// shortcut: stops if the WMI service restarts, connect again if that ever shows up in practice.
pub fn listen(hwnd: HWND) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd as _);
        _ = watch(hwnd);
        unsafe { _ = PostMessageW(Some(hwnd), WM_BRIGHTNESS_READY, WPARAM(0), LPARAM(0)) };
    });
}

fn subscribe() -> Result<IEnumWbemClassObject> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        let services = locator.ConnectServer(&"root\\wmi".into(), &none, &none, &none, 0, &none, None)?;
        allow(&services)?;
        let events = services.ExecNotificationQuery(
            &"WQL".into(), &"SELECT * FROM WmiMonitorBrightnessEvent".into(),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None,
        )?;
        allow(&events)?;
        Ok(events)
    }
}

fn watch(hwnd: HWND) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let events = subscribe()?;
        PostMessageW(Some(hwnd), WM_BRIGHTNESS_READY, WPARAM(1), LPARAM(0))?;
        loop {
            let (mut event, mut count) = ([None], 0);
            events.Next(WBEM_INFINITE, &mut event, &mut count).ok()?;
            let [Some(event)] = event else { continue };
            let mut value = VARIANT::default();
            event.Get(w!("Brightness"), 0, &mut value, None, None)?;
            let percent = VariantToUInt32(&value)?.min(100);
            PostMessageW(Some(hwnd), WM_BRIGHTNESS, WPARAM(percent as usize), LPARAM(0))?;
        }
    }
}

/// Set impersonation on the interface that makes the WMI calls. Querying for
/// IUnknown can return a different proxy and leave the original one unchanged.
fn allow(proxy: impl Param<IUnknown>) -> Result<()> {
    unsafe {
        CoSetProxyBlanket(
            proxy, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE,
        )
    }
}

thread_local! {
    static HOOK: Cell<HWINEVENTHOOK> = Cell::default();
}

/// Windows shows its shared volume/brightness flyout before the WMI event arrives.
/// Listen only to Explorer, and only while Glint replaces both indicators.
pub fn watch_flyout(enabled: bool) {
    unsafe {
        let old = HOOK.take();
        if !old.is_invalid() {
            _ = UnhookWinEvent(old);
        }
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        if enabled && shell != 0 {
            HOOK.set(SetWinEventHook(
                EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), shell, 0, WINEVENT_OUTOFCONTEXT,
            ));
        }
    }
}

const FLYOUT_CLASS: PCWSTR = w!("XamlExplorerHostIslandWindow");

extern "system" fn on_show(hook: HWINEVENTHOOK, _: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || hook != HOOK.get() {
        return;
    }
    unsafe {
        let mut class = [0; 64];
        let len = GetClassNameW(window, &mut class) as usize;
        if &class[..len] == FLYOUT_CLASS.as_wide() && GetWindowTextLengthW(window) == 0 {
            hide_if_flyout(window);
        }
    }
}

/// When Windows handles volume, wait for a brightness event to identify the flyout.
pub fn hide_native() {
    unsafe {
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        let mut after = None;
        while let Ok(window) = FindWindowExW(None, after, FLYOUT_CLASS, w!("")) {
            after = Some(window);
            let mut owner = 0;
            GetWindowThreadProcessId(window, Some(&mut owner));
            if shell != 0 && owner == shell && IsWindowVisible(window).as_bool() {
                hide_if_flyout(window);
            }
        }
    }
}

/// The task switcher also uses this class. Only hide the small non-activating flyout.
fn hide_if_flyout(window: HWND) {
    unsafe {
        let mut rect = RECT::default();
        let style = WINDOW_EX_STYLE(GetWindowLongW(window, GWL_EXSTYLE) as u32);
        if GetWindowRect(window, &mut rect).is_ok()
            && is_flyout(style, rect.right - rect.left, rect.bottom - rect.top, GetDpiForWindow(window))
        {
            _ = ShowWindowAsync(window, SW_HIDE);
        }
    }
}

fn is_flyout(style: WINDOW_EX_STYLE, width: i32, height: i32, dpi: u32) -> bool {
    let required = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    let dips = |px: i32| px * 96 / dpi as i32;
    dpi > 0 && style.contains(required) && (140..=320).contains(&dips(width)) && (40..=100).contains(&dips(height))
}

#[test]
fn recognizes_the_flyout_at_different_scales_but_not_the_task_switcher() {
    let style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
    assert!(is_flyout(style, 211, 76, 120));
    assert!(is_flyout(style, 266, 76, 120));
    assert!(is_flyout(style, 432, 120, 192));
    assert!(!is_flyout(style, 1920, 1140, 120));
    assert!(!is_flyout(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, 266, 76, 120));
    assert!(!is_flyout(style, 266, 76, 0));
}

#[test]
#[ignore = "requires access to the local WMI brightness provider"]
fn subscribes_to_brightness_changes() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let result = subscribe().map(drop);
    unsafe { CoUninitialize() };
    result
}
