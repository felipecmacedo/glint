//! The on-screen display: position and animation.

use crate::{
    canvas::*,
    config::{Config, DISPLAY_MS},
    layout::{self, BRIGHTNESS_LAYOUTS, LAYOUTS, LOCK_STYLES, Layout, LockStyle, State},
};
use std::time::Instant;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::*,
};

// Sizes in 96-dpi pixels. PAD leaves room for the shadow around the layout.
pub const PAD: f32 = 28.0;
pub const MARGIN: f32 = 36.0;
pub const SLIDE: f32 = 10.0;

/// What is on screen.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Volume,
    Brightness,
    /// The index of a lock key, and whether it is on.
    Lock(usize, bool),
}

pub struct Osd {
    pub config: Config,
    shown: Shown,
    percent: u32,
    /// Windows only tells it when it changes, so until then this is just an example.
    brightness: u32,
    muted: bool,
    visible: bool,
    // Animated values, each from 0 to 1.
    level: f32,
    brightness_level: f32,
    mute: f32,
    light: f32,
    alpha: f32,
    /// Whether the last frame asked for another one.
    moving: bool,
    last_frame: Instant,
    position: POINT,
    dpi: u32,
    canvas: Option<Canvas>,
}

impl Osd {
    pub fn new() -> Self {
        Osd {
            config: Config::load(),
            shown: Shown::Volume,
            percent: 0,
            brightness: 65,
            muted: false,
            visible: false,
            level: 0.0,
            brightness_level: 0.0,
            mute: 0.0,
            light: 0.0,
            alpha: 0.0,
            moving: false,
            last_frame: Instant::now(),
            position: POINT::default(),
            dpi: 96,
            canvas: None,
        }
    }

    pub fn reload_config(&mut self) {
        self.config = Config::load();
        self.release();
    }

    pub fn release(&mut self) {
        self.canvas = None;
    }

    pub fn show_volume(&mut self, percent: u32, muted: bool) -> Result<()> {
        (self.percent, self.muted) = (percent, muted);
        self.show(Shown::Volume)
    }

    /// Without `percent`, shows the last one.
    pub fn show_brightness(&mut self, percent: Option<u32>) -> Result<()> {
        self.brightness = percent.unwrap_or(self.brightness);
        self.show(Shown::Brightness)
    }

    /// `replay` runs the whole animation even if the key is already on screen.
    pub fn show_lock(&mut self, index: usize, on: bool, replay: bool) -> Result<()> {
        if replay || self.alpha == 0.0 || !matches!(self.shown, Shown::Lock(shown, _) if shown == index) {
            self.light = !on as u8 as f32;
        }
        self.show(Shown::Lock(index, on))
    }

    /// How long a lock key takes to go from off to on. Without an icon, only the text changes color.
    fn light_ms(&self) -> u32 {
        match self.shown {
            Shown::Lock(index, _) if self.config.locks[index].style != 0 => self.config.liquid_ms,
            _ => *DISPLAY_MS.start(),
        }
    }

    /// How long to stay on screen: the chosen time, or longer if the liquid needs it.
    pub fn display_ms(&self) -> u32 {
        self.config.display_ms.max(self.light_ms())
    }

    /// Width, height, and whether it goes to the side of the screen.
    fn shape(&self) -> (f32, f32, bool) {
        let layout: &Layout = match self.shown {
            Shown::Lock(index, _) => {
                let LockStyle { width, height, .. } = LOCK_STYLES[self.config.locks[index].style];
                return (width, height, false);
            }
            Shown::Volume => &LAYOUTS[self.config.layout],
            Shown::Brightness => &BRIGHTNESS_LAYOUTS[self.config.brightness.layout],
        };
        (layout.width, layout.height, layout.at_side)
    }

    /// Sets what to show and where: the monitor that has the cursor.
    fn show(&mut self, shown: Shown) -> Result<()> {
        if self.shown != shown {
            // The size may be another one.
            self.canvas = None;
        }
        self.shown = shown;
        let (area, dpi) = monitor()?;
        if self.dpi != dpi {
            self.dpi = dpi;
            self.canvas = None;
        }
        let (width, height, at_side) = self.shape();
        let px = |v: f32| (v * dpi as f32 / 96.0) as i32;
        let (width, height) = (px(width + 2.0 * PAD), px(height + 2.0 * PAD));
        self.position = if at_side {
            POINT { x: area.right - width - px(MARGIN - PAD), y: (area.top + area.bottom - height) / 2 }
        } else {
            POINT { x: (area.left + area.right - width) / 2, y: area.bottom - height - px(MARGIN - PAD) }
        };
        if !self.moving {
            // Do not count the time spent still as animation time.
            self.last_frame = Instant::now();
        }
        self.visible = true;
        Ok(())
    }

    /// Where it is on screen, without its shadow, and whether that is at the side.
    pub fn area(&self) -> Option<(RECT, bool)> {
        let (width, height, at_side) = self.shape();
        let px = |v: f32| (v * self.dpi as f32 / 96.0) as i32;
        let (left, top) = (self.position.x + px(PAD), self.position.y + px(PAD));
        self.visible.then(|| (RECT { left, top, right: left + px(width), bottom: top + px(height) }, at_side))
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.last_frame = Instant::now();
    }

    /// Advances and draws one frame. Returns whether another one is needed.
    pub fn frame(&mut self, hwnd: HWND) -> bool {
        let elapsed = elapsed(&mut self.last_frame);
        let on = matches!(self.shown, Shown::Lock(_, true));
        let light_time = self.light_ms().max(1) as f32 / 1000.0;
        let moving = [
            ease(&mut self.level, self.percent as f32 / 100.0, elapsed),
            ease(&mut self.brightness_level, self.brightness as f32 / 100.0, elapsed),
            approach(&mut self.light, on as u8 as f32, elapsed / light_time),
            ease(&mut self.mute, self.muted as u8 as f32, elapsed),
            ease(&mut self.alpha, self.visible as u8 as f32, elapsed),
        ];
        if self.draw(hwnd).is_err() {
            // The next frame starts again with a new canvas.
            self.canvas = None;
        }
        unsafe { _ = ShowWindow(hwnd, if self.alpha > 0.0 { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        self.moving = moving.contains(&true);
        self.moving
    }

    fn draw(&mut self, hwnd: HWND) -> Result<()> {
        let (width, height, at_side) = self.shape();
        if self.canvas.is_none() {
            let (width, height) = (width + 2.0 * PAD, height + 2.0 * PAD);
            self.canvas = Some(Canvas::new(width, height, self.dpi, &self.config.font)?);
        }
        let canvas = self.canvas.as_ref().unwrap();
        canvas.draw(|canvas| {
            canvas.clear();
            canvas.place(1.0, PAD, PAD);
            let config = &self.config;
            match self.shown {
                Shown::Lock(index, on) => {
                    layout::paint_lock(canvas, index, &config.shown_lock(index), on, self.light, true);
                }
                Shown::Volume => {
                    let state = State { level: self.level, mute: self.mute, muted: self.muted };
                    layout::paint(canvas, &LAYOUTS[config.layout], config.shown_colors(), state, true);
                }
                Shown::Brightness => {
                    let state = State { level: self.brightness_level, mute: 0.0, muted: false };
                    let layout = &BRIGHTNESS_LAYOUTS[config.brightness.layout];
                    layout::paint(canvas, layout, config.shown_brightness(), state, true);
                }
            }
        })?;
        // It comes in from the edge that it sits on.
        let slide = ((1.0 - self.alpha) * SLIDE * self.dpi as f32 / 96.0) as i32;
        let mut position = self.position;
        *(if at_side { &mut position.x } else { &mut position.y }) += slide;
        present(hwnd, canvas, position, self.alpha)
    }
}

/// Puts what is on the canvas on screen.
pub fn present(hwnd: HWND, canvas: &Canvas, position: POINT, alpha: f32) -> Result<()> {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: (alpha * 255.0) as u8,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    unsafe {
        // Other topmost windows may have covered it since the last time.
        SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)?;
        UpdateLayeredWindow(
            hwnd, None, Some(&position), Some(&canvas.size), Some(canvas.dc),
            Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA,
        )
    }
}

/// The free area and the scale of the monitor that has the cursor.
pub fn monitor() -> Result<(RECT, u32)> {
    unsafe {
        let mut cursor = POINT::default();
        _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
        Ok((info.rcWork, dpi))
    }
}

/// The seconds since the last frame, or infinity to skip the animation.
pub fn elapsed(last_frame: &mut Instant) -> f32 {
    if animations_enabled() {
        let now = Instant::now();
        now.duration_since(std::mem::replace(last_frame, now)).as_secs_f32()
    } else {
        f32::INFINITY
    }
}

/// Follows the system setting "Animation effects".
fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    unsafe {
        _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION, 0, Some(&mut enabled as *mut _ as _), Default::default(),
        );
    }
    enabled.as_bool()
}

/// Moves `value` toward `target`. Returns whether it is still on its way.
pub fn ease(value: &mut f32, target: f32, elapsed: f32) -> bool {
    *value += (target - *value) * (1.0 - (-elapsed / 0.06).exp());
    if (target - *value).abs() < 0.004 {
        *value = target;
    }
    *value != target
}

/// Moves `value` toward `target` by `step` at most. Returns whether it is still on its way.
fn approach(value: &mut f32, target: f32, step: f32) -> bool {
    *value += (target - *value).clamp(-step, step);
    *value != target
}

/// The icon of the installer, at `size` pixels.
pub fn icon(size: i32) -> Result<HICON> {
    let file = include_bytes!("../installer/icon.ico");
    let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    // After 6 bytes, 16 about each image, from the smallest to the largest. A width of 0 means 256.
    let mut images = file[6..6 + file[4] as usize * 16].chunks(16).enumerate();
    let last = file[4] as usize - 1;
    let found = images.find(|(_, image)| image[0] == 0 || image[0] as i32 >= size).map_or(last, |(i, _)| i);
    let entry = 6 + found * 16;
    let image = &file[number(entry + 12)..][..number(entry + 8)];
    unsafe { CreateIconFromResourceEx(image, true, 0x30000, size, size, LR_DEFAULTCOLOR) }
}

#[cfg(test)]
mod tests {
    use super::{BRIGHTNESS_LAYOUTS, Osd, Shown, approach, ease, icon};

    #[test]
    fn brightness_uses_the_selected_layout() {
        let mut osd = Osd::new();
        osd.shown = Shown::Brightness;
        for (index, layout) in BRIGHTNESS_LAYOUTS.iter().enumerate() {
            osd.config.brightness.layout = index;
            assert_eq!(osd.shape(), (layout.width, layout.height, layout.at_side), "{}", layout.name);
        }
    }

    #[test]
    fn icon_comes_in_every_size() {
        assert!([16, 17, 32, 256, 300].into_iter().all(|size| icon(size).is_ok()));
    }

    #[test]
    fn approach_takes_the_chosen_time() {
        let mut value = 0.0;
        let frames = (0..200).take_while(|_| approach(&mut value, 1.0, 0.016 / 0.8)).count();
        assert!((49..=51).contains(&frames) && value == 1.0);
        assert!(!approach(&mut value, 0.0, f32::INFINITY) && value == 0.0);
    }

    #[test]
    fn ease_reaches_target_and_stops() {
        let mut value = 0.0;
        let frames = (0..200).take_while(|_| ease(&mut value, 1.0, 0.016)).count();
        assert!(frames < 60 && value == 1.0);
        assert!(!ease(&mut value, 0.25, f32::INFINITY) && value == 0.25);
    }
}
