//! The brightness of a built-in screen, such as that of a laptop.

use crate::WM_BRIGHTNESS;
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Rpc::*, Variant::*, Wmi::*},
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

/// Posts WM_BRIGHTNESS to `hwnd` with the new percentage each time it changes, whatever changed it.
/// shortcut: stops if the WMI service restarts, connect again if that ever shows up in practice.
pub fn listen(hwnd: HWND) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || watch(HWND(hwnd as _)));
}

fn watch(hwnd: HWND) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        let services = locator.ConnectServer(&"root\\wmi".into(), &none, &none, &none, 0, &none, None)?;
        allow(&services)?;
        let events = services.ExecNotificationQuery(
            &"WQL".into(), &"SELECT * FROM WmiMonitorBrightnessEvent".into(),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None,
        )?;
        allow(&events)?;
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

/// WMI has to know who asks.
fn allow(proxy: &impl Interface) -> Result<()> {
    unsafe {
        CoSetProxyBlanket(
            &proxy.cast::<IUnknown>()?, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE,
        )
    }
}
