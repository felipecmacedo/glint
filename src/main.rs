#![windows_subsystem = "windows"]

mod brightness;
mod canvas;
mod config;
mod game;
mod layout;
mod locks;
mod media;
mod mic;
mod osd;
mod panel;
mod picker;
mod player;
mod update;

use osd::Osd;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Media::Audio::{Endpoints::*, *},
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WM_VOLUME: u32 = WM_APP;
const WM_DEVICE: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// The settings changed. WPARAM: the tab of the panel, which tells what to show.
const WM_CONFIG: u32 = WM_APP + 3;
/// WPARAM: the new brightness of the screen, in percent.
const WM_BRIGHTNESS: u32 = WM_APP + 4;
/// WPARAM: 0 or the answer to `update::check`. LPARAM: a newer version, as in `update::unpack`.
const WM_UPDATE: u32 = WM_APP + 5;
const WM_BRIGHTNESS_READY: u32 = WM_APP + 6;
/// `media::track` changed.
const WM_MEDIA: u32 = WM_APP + 7;
/// Something about the microphone changed, or another one is the default.
const WM_MIC: u32 = WM_APP + 8;
const WM_MIC_DEVICE: u32 = WM_APP + 9;
const HIDE_TIMER: usize = 1;
const FRAME_TIMER: usize = 2;
const FRAME_MS: u32 = 10;
/// The shortcut of the microphone. The volume keys have their own codes, from 0xAD.
const MIC_SHORTCUT: i32 = 1;
const MENU_EXIT: usize = 1;
const MENU_PANEL: usize = 2;

struct Endpoint {
    id: String,
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        unsafe { _ = self.volume.UnregisterControlChangeNotify(&self.callback) };
    }
}

thread_local! {
    static ENDPOINT: RefCell<Option<Endpoint>> = const { RefCell::new(None) };
    static MAIN: Cell<HWND> = Cell::default();
    static OSD: RefCell<Osd> = RefCell::new(Osd::new());
    static ICON: Cell<HICON> = Cell::new(osd::icon(unsafe { GetSystemMetrics(SM_CXSMICON) }).unwrap_or_default());
    /// The last known states of the four lock keys.
    static LOCKS: Cell<[bool; 4]> = const { Cell::new([false; 4]) };
    static LISTENS_TO_BRIGHTNESS: Cell<bool> = const { Cell::new(false) };
    static BRIGHTNESS_READY: Cell<bool> = const { Cell::new(false) };
    static LAST_FN: Cell<Option<Instant>> = const { Cell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Audio callbacks run on system threads, so they only post to the window, with the message for a new volume.
#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Notifier(isize, u32);

impl Notifier {
    fn post(&self, message: u32) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.0 as _)), message, WPARAM(0), LPARAM(0)) }
    }
}

impl IAudioEndpointVolumeCallback_Impl for Notifier_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.post(self.1)
    }
}

impl IMMNotificationClient_Impl for Notifier_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.post(WM_DEVICE)?;
        } else if flow == eCapture {
            self.post(WM_MIC_DEVICE)?;
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn open_endpoint(hwnd: HWND, flow: EDataFlow, role: ERole, message: u32) -> Result<Endpoint> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(flow, role)?;
        let name = device.GetId()?;
        let id = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let callback: IAudioEndpointVolumeCallback = Notifier(hwnd.0 as isize, message).into();
        volume.RegisterControlChangeNotify(&callback)?;
        Ok(Endpoint { id, volume, callback })
    }
}

fn with_volume<T>(f: impl FnOnce(&IAudioEndpointVolume) -> Result<T>) -> Option<T> {
    ENDPOINT.with_borrow(|e| e.as_ref().and_then(|e| f(&e.volume).ok()))
}

fn handle_key(key: VIRTUAL_KEY) {
    with_volume(|v| unsafe {
        match key {
            VK_VOLUME_MUTE => v.SetMute(!v.GetMute()?.as_bool(), std::ptr::null()),
            VK_VOLUME_DOWN => v.VolumeStepDown(std::ptr::null()),
            _ => {
                v.SetMute(false, std::ptr::null())?;
                v.VolumeStepUp(std::ptr::null())
            }
        }
    });
}

/// Whether to show nothing now, because the user is in a game and asked for it.
fn quiet() -> bool {
    OSD.with_borrow(|osd| osd.config.game_mode) && game::running()
}

fn show_volume(hwnd: HWND) -> Result<()> {
    if OSD.with_borrow(|osd| osd.config.native_volume) || quiet() {
        return Ok(());
    }
    let Some((percent, muted)) = with_volume(|v| unsafe {
        let percent = (v.GetMasterVolumeLevelScalar()? * 100.0).round() as u32;
        Ok((percent, v.GetMute()?.as_bool()))
    }) else {
        return Ok(());
    };
    OSD.with_borrow_mut(|osd| osd.show_volume(percent, muted))?;
    start(hwnd);
    Ok(())
}

/// Without `percent`, shows the last one.
fn show_brightness(hwnd: HWND, percent: Option<u32>) -> Result<()> {
    if OSD.with_borrow(|osd| osd.config.brightness.enabled) {
        if percent.is_some() {
            brightness::hide_native();
        }
        if !quiet() {
            OSD.with_borrow_mut(|osd| osd.show_brightness(percent))?;
            start(hwnd);
        }
    }
    Ok(())
}

fn show_lock(hwnd: HWND, index: usize, replay: bool) -> Result<()> {
    if OSD.with_borrow(|osd| osd.config.locks[index].enabled) && !quiet() {
        OSD.with_borrow_mut(|osd| osd.show_lock(index, LOCKS.get()[index], replay))?;
        start(hwnd);
    }
    Ok(())
}

/// Shows the display and starts the time until it hides.
fn start(hwnd: HWND) {
    unsafe { SetTimer(Some(hwnd), HIDE_TIMER, OSD.with_borrow(Osd::display_ms), None) };
    player::make_room();
    frame(hwnd);
}

/// The microphone came up, maybe where the others are.
fn make_room() {
    if OSD.with_borrow_mut(|osd| osd.area().is_some() && osd.place().is_ok()) {
        frame(MAIN.get());
    }
    player::make_room();
}

/// A key went down or up somewhere. Comparing the states finds each change, whatever caused it.
fn key_input(hwnd: HWND, input: LPARAM) -> Result<()> {
    let before = LOCKS.get();
    let [caps, num, scroll] = locks::states();
    let mut now = [caps, num, scroll, before[locks::FN]];
    let fn_key = OSD.with_borrow(|osd| osd.config.fn_key);
    if fn_key != 0 && locks::unknown_key(input) == Some(fn_key) {
        // A key that is held down repeats.
        let last = LAST_FN.replace(Some(Instant::now()));
        if last.is_none_or(|last| last.elapsed() > Duration::from_millis(300)) {
            now[locks::FN] = !now[locks::FN];
            config::set_fn_lock(now[locks::FN])?;
        }
    }
    LOCKS.set(now);
    match (0..now.len()).find(|&i| now[i] != before[i]) {
        Some(index) => show_lock(hwnd, index, false),
        None => Ok(()),
    }
}

/// Takes only the keys that the settings need.
fn listen(hwnd: HWND) {
    let config = OSD.with_borrow(|osd| osd.config);
    // Taking the volume keys keeps the native flyout away. If another app owns one,
    // the OSD still shows through the volume callback.
    for key in [VK_VOLUME_MUTE, VK_VOLUME_DOWN, VK_VOLUME_UP] {
        unsafe {
            _ = UnregisterHotKey(Some(hwnd), key.0 as i32);
            if !config.native_volume {
                _ = RegisterHotKey(Some(hwnd), key.0 as i32, HOT_KEY_MODIFIERS(0), key.0 as u32);
            }
        }
    }
    unsafe {
        _ = UnregisterHotKey(Some(hwnd), MIC_SHORTCUT);
        let (modifiers, key) = (HOT_KEY_MODIFIERS(config.mic.shortcut & 0xFF), config.mic.shortcut >> 8);
        if config.mic.enabled && key != 0 {
            // Another program may have it. The panel tells that when the user chooses one.
            _ = RegisterHotKey(Some(hwnd), MIC_SHORTCUT, modifiers | MOD_NOREPEAT, key);
        }
    }
    let [caps, num, scroll] = locks::states();
    LOCKS.set([caps, num, scroll, config::fn_lock()]);
    _ = locks::listen(hwnd, config.locks.iter().any(|lock| lock.enabled));
    if config.brightness.enabled && !LISTENS_TO_BRIGHTNESS.replace(true) {
        brightness::listen(hwnd);
    }
    watch_flyout();
}

fn watch_flyout() {
    let config = OSD.with_borrow(|osd| osd.config);
    brightness::watch_flyout(BRIGHTNESS_READY.get() && config.brightness.enabled && !config.native_volume);
}

/// Draws one frame and keeps the frame timer only while something moves.
fn frame(hwnd: HWND) {
    let moving = OSD.with_borrow_mut(|osd| osd.frame(hwnd));
    unsafe {
        if moving {
            SetTimer(Some(hwnd), FRAME_TIMER, FRAME_MS, None);
        } else {
            _ = KillTimer(Some(hwnd), FRAME_TIMER);
        }
    }
}

fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: ICON.get(),
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("Glint".encode_utf16()) {
            *to = from;
        }
        _ = Shell_NotifyIconW(action, &data);
    }
}

fn notify_update(hwnd: HWND, version: update::Version) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    let title = format!("Glint {} disponível", update::name(version));
    for (to, from) in data.szInfoTitle.iter_mut().zip(title.encode_utf16()) {
        *to = from;
    }
    for (to, from) in data.szInfo.iter_mut().zip("Clique para abrir o painel e instalar.".encode_utf16()) {
        *to = from;
    }
    unsafe { _ = Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn tray_menu(hwnd: HWND) -> Result<()> {
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        let menu = CreatePopupMenu()?;
        AppendMenuW(menu, MF_STRING, MENU_PANEL, w!("Configurações"))?;
        AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Sair"))?;
        // Without foreground, the menu would not close on an outside click.
        _ = SetForegroundWindow(hwnd);
        _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, cursor.x, cursor.y, None, hwnd, None);
        DestroyMenu(menu)
    }
}

/// A second instance of the program shows the panel instead of another display.
fn open_panel() {
    let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn());
    if let Ok(process) = started {
        unsafe { _ = AllowSetForegroundWindow(process.id()) };
    }
}

extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_HOTKEY if wparam.0 as i32 == MIC_SHORTCUT => mic::toggle(),
        WM_MIC_DEVICE => mic::device_changed(),
        WM_HOTKEY => {
            handle_key(VIRTUAL_KEY(wparam.0 as u16));
            // At 0% or 100% nothing changes, so no callback comes: show it here.
            _ = show_volume(hwnd);
            player::volume_changed();
        }
        WM_VOLUME => {
            _ = show_volume(hwnd);
            player::volume_changed();
        }
        WM_BRIGHTNESS => _ = show_brightness(hwnd, Some(wparam.0 as u32)),
        WM_BRIGHTNESS_READY => {
            BRIGHTNESS_READY.set(wparam.0 != 0);
            LISTENS_TO_BRIGHTNESS.set(wparam.0 != 0);
            watch_flyout();
        }
        WM_INPUT => {
            _ = key_input(hwnd, lparam);
            // Windows frees the input there.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        WM_DEVICE => ENDPOINT.set(open_endpoint(hwnd, eRender, eMultimedia, WM_VOLUME).ok()),
        WM_TIMER if wparam.0 == HIDE_TIMER => {
            unsafe { _ = KillTimer(Some(hwnd), HIDE_TIMER) };
            OSD.with_borrow_mut(Osd::hide);
            frame(hwnd);
        }
        WM_TIMER => frame(hwnd),
        WM_CONFIG => {
            OSD.with_borrow_mut(Osd::reload_config);
            listen(hwnd);
            player::configure(OSD.with_borrow(|osd| osd.config));
            mic::configure();
            let in_use = || OSD.with_borrow(|osd| osd.config.locks.iter().position(|lock| lock.enabled));
            _ = match wparam.0 {
                panel::VOLUME_TAB => show_volume(hwnd),
                panel::MEDIA_TAB => {
                    player::preview();
                    Ok(())
                }
                panel::MIC_TAB => {
                    mic::refresh(true);
                    Ok(())
                }
                panel::BRIGHTNESS_TAB => show_brightness(hwnd, None),
                // The times: a lock key in use shows both of them.
                panel::TIME_TAB => match in_use() {
                    Some(lock) => show_lock(hwnd, lock, true),
                    None => show_volume(hwnd),
                },
                panel::GAME_TAB => Ok(()),
                tab => show_lock(hwnd, tab - panel::FIRST_LOCK_TAB, true),
            };
        }
        WM_TRAY if [WM_LBUTTONUP, NIN_BALLOONUSERCLICK].contains(&(lparam.0 as u32)) => open_panel(),
        WM_UPDATE => {
            if let Some(version) = update::unpack(lparam) {
                notify_update(hwnd, version);
            }
        }
        WM_TRAY if lparam.0 as u32 == WM_RBUTTONUP => _ = tray_menu(hwnd),
        WM_COMMAND if wparam.0 & 0xFFFF == MENU_PANEL => open_panel(),
        WM_COMMAND if wparam.0 & 0xFFFF == MENU_EXIT => unsafe { _ = DestroyWindow(hwnd) },
        WM_DESTROY => {
            brightness::watch_flyout(false);
            tray(hwnd, NIM_DELETE);
            panel::close();
            unsafe { PostQuitMessage(0) };
        }
        // Explorer restarted and lost the tray icon.
        _ if message == TASKBAR_CREATED.get() => {
            tray(hwnd, NIM_ADD);
            watch_flyout();
        }
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let class = w!("GlintOsd");
        if let Ok(running) = FindWindowW(class, None) {
            return panel::run(running);
        }
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW,
            class, w!("Glint"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None,
        )?;
        MAIN.set(hwnd);
        ENDPOINT.set(open_endpoint(hwnd, eRender, eMultimedia, WM_VOLUME).ok());
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let watcher: IMMNotificationClient = Notifier(hwnd.0 as isize, WM_VOLUME).into();
        devices.RegisterEndpointNotificationCallback(&watcher)?;

        listen(hwnd);
        player::create(instance, OSD.with_borrow(|osd| osd.config))?;
        mic::create(instance)?;
        tray(hwnd, NIM_ADD);
        update::look(hwnd, true);
        // The installer asks for it after an update.
        if std::env::args().any(|arg| arg == "--panel") {
            open_panel();
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        // Direct2D crashes if it is released as late as the thread locals are.
        OSD.with_borrow_mut(Osd::release);
        player::release();
        mic::release();
        ENDPOINT.set(None);
        devices.UnregisterEndpointNotificationCallback(&watcher)
    }
}
