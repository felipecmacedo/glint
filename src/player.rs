//! The display of what is playing, with its buttons. Unlike the other display, it takes the mouse,
//! so it is a window of its own.

use crate::{
    OSD, WM_MEDIA,
    canvas::*,
    config::Config,
    layout::card,
    media::{self, Event, Track},
    osd::{self, MARGIN, Osd, PAD, SLIDE},
};
use std::{cell::RefCell, sync::mpsc::Sender, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::D2D_RECT_F, DirectWrite::*},
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Vector2;

const HIDE_TIMER: usize = 1;
const FRAME_TIMER: usize = 2;

const ROUND: f32 = f32::MAX;
const LEADING: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
const CENTER: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;

/// Three rows of three, as on the screen.
pub const POSITIONS: [&str; 9] = [
    "Superior Esquerdo", "Superior Centro", "Superior Direito",
    "Centro Esquerdo", "Centro", "Centro Direito",
    "Inferior Esquerdo", "Inferior Centro", "Inferior Direito",
];

pub struct Design {
    pub name: &'static str,
    pub width: f32,
    pub height: f32,
    radius: f32,
    /// Previous, play or pause, and next: the center and the radius of each.
    buttons: [(f32, f32, f32); 3],
    paint: fn(&Scene),
}

pub const DESIGNS: [Design; 6] = [
    Design {
        name: "Compacto", width: 340.0, height: 76.0, radius: 20.0,
        buttons: [(230.0, 38.0, 14.0), (268.0, 38.0, 18.0), (306.0, 38.0, 14.0)], paint: compact,
    },
    Design {
        name: "Cartão", width: 340.0, height: 132.0, radius: 24.0,
        // In the middle of what is beside the cover.
        buttons: [(184.0, 96.0, 15.0), (228.0, 96.0, 20.0), (272.0, 96.0, 15.0)], paint: wide,
    },
    Design {
        name: "Capa", width: 208.0, height: 208.0, radius: 26.0,
        buttons: [(64.0, 178.0, 14.0), (104.0, 178.0, 18.0), (144.0, 178.0, 14.0)], paint: full_cover,
    },
    Design {
        name: "Vertical", width: 204.0, height: 296.0, radius: 26.0,
        buttons: [(58.0, 266.0, 15.0), (102.0, 266.0, 19.0), (146.0, 266.0, 15.0)], paint: tall,
    },
    Design {
        name: "Cápsula", width: 300.0, height: 60.0, radius: ROUND,
        buttons: [(194.0, 30.0, 13.0), (228.0, 30.0, 16.0), (262.0, 30.0, 13.0)], paint: capsule,
    },
    Design {
        name: "Faixa", width: 360.0, height: 112.0, radius: 22.0,
        buttons: [(82.0, 84.0, 14.0), (122.0, 84.0, 18.0), (162.0, 84.0, 14.0)], paint: banner,
    },
];

struct Scene<'a> {
    canvas: &'a Canvas,
    track: &'a Track,
    start: Rgb,
    end: Rgb,
    background: Rgb,
    text: Rgb,
}

/// What to show when nothing plays, to choose a layout.
pub fn sample() -> Track {
    Track {
        title: "Nome da música".into(), artist: "Artista".into(), playing: true, previous: true, next: true, cover: None,
    }
}

/// Draws a layout with its top left corner at the origin. `hover` is the button under the mouse.
pub fn paint(canvas: &Canvas, design: &Design, config: &Config, track: &Track, hover: Option<usize>, shadow: bool) {
    let [start, end, background, text] = config.shown_colors().map(rgb);
    card(canvas, design.width, design.height, design.radius, background, text, shadow);
    let scene = Scene { canvas, track, start, end, background, text };
    (design.paint)(&scene);
    for (index, &(x, y, radius)) in design.buttons.iter().enumerate() {
        scene.button(index, x, y, radius, hover == Some(index));
    }
}

impl Scene<'_> {
    fn cover(&self, rect: D2D_RECT_F, radius: f32) {
        if let Some(cover) = &self.track.cover {
            _ = self.canvas.image(cover, rect, radius);
        } else {
            _ = self.canvas.gradient(rect, radius, true, &[(self.start, 1.0), (self.end, 1.0)]);
            self.canvas.color(self.background, 0.7);
            let size = (rect.bottom - rect.top) * 0.5;
            _ = self.canvas.text("♪", &self.canvas.ui_font, size, CENTER, rect);
        }
    }

    fn title(&self, size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F) {
        self.canvas.color(self.text, 1.0);
        _ = self.canvas.short_text(&self.track.title, &self.canvas.font, size, align, rect);
    }

    fn artist(&self, size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F) {
        self.canvas.color(mix_rgb(self.background, self.text, 0.65), 1.0);
        _ = self.canvas.short_text(&self.track.artist, &self.canvas.font, size, align, rect);
    }

    fn button(&self, index: usize, x: f32, y: f32, radius: f32, hover: bool) {
        let circle = || self.canvas.fill(x - radius, y - radius, 2.0 * radius, 2.0 * radius, ROUND);
        let unit = radius * 0.38;
        let triangle = |left: f32, tip: f32| {
            let points = [(left, y - unit), (left, y + unit), (tip, y)].map(|(x, y)| Vector2 { x, y });
            _ = self.canvas.polygon(&points);
        };
        if index == 1 {
            self.canvas.color(if hover { mix_rgb(self.end, self.text, 0.25) } else { self.end }, 1.0);
            circle();
            self.canvas.color(self.background, 1.0);
            if self.track.playing {
                for left in [x - unit * 0.85, x + unit * 0.25] {
                    self.canvas.fill(left, y - unit, unit * 0.6, 2.0 * unit, 1.0);
                }
            } else {
                // A little to the right, where a triangle looks centered.
                triangle(x - unit * 0.6, x + unit * 1.05);
            }
            return;
        }
        if hover {
            self.canvas.color(self.text, 0.14);
            circle();
        }
        let enabled = if index == 0 { self.track.previous } else { self.track.next };
        self.canvas.color(self.text, if enabled { 1.0 } else { 0.3 });
        let side = if index == 0 { -1.0 } else { 1.0 };
        triangle(x - side * unit, x + side * unit * 0.6);
        self.canvas.fill(x + side * unit * 0.8 - 1.0, y - unit, 2.0, 2.0 * unit, 1.0);
    }
}

fn compact(scene: &Scene) {
    scene.cover(area(12.0, 12.0, 52.0, 52.0), 10.0);
    scene.title(15.0, LEADING, area(78.0, 17.0, 130.0, 22.0));
    scene.artist(12.5, LEADING, area(78.0, 39.0, 130.0, 18.0));
}

fn wide(scene: &Scene) {
    scene.cover(area(14.0, 14.0, 104.0, 104.0), 14.0);
    scene.title(18.0, LEADING, area(134.0, 17.0, 188.0, 26.0));
    scene.artist(13.0, LEADING, area(134.0, 43.0, 188.0, 20.0));
}

fn full_cover(scene: &Scene) {
    let all = area(0.0, 0.0, 208.0, 208.0);
    scene.cover(all, 26.0);
    // The texts must stand out on any picture.
    let shade = [0.0, 0.1, 0.85, 0.97].map(|alpha| (scene.background, alpha));
    _ = scene.canvas.gradient(all, 26.0, true, &shade);
    scene.title(17.0, LEADING, area(18.0, 111.0, 172.0, 24.0));
    scene.artist(12.5, LEADING, area(18.0, 135.0, 172.0, 18.0));
}

fn tall(scene: &Scene) {
    scene.cover(area(14.0, 14.0, 176.0, 176.0), 16.0);
    scene.title(17.0, CENTER, area(14.0, 198.0, 176.0, 24.0));
    scene.artist(12.5, CENTER, area(14.0, 222.0, 176.0, 18.0));
}

fn capsule(scene: &Scene) {
    scene.cover(area(8.0, 8.0, 44.0, 44.0), ROUND);
    scene.title(14.0, LEADING, area(64.0, 0.0, 110.0, 60.0));
}

fn banner(scene: &Scene) {
    scene.cover(area(200.0, 0.0, 160.0, 112.0), 22.0);
    // The picture comes out of the background, which hides its left edge.
    let shade = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.75, 0.4, 0.15, 0.0].map(|alpha| (scene.background, alpha));
    _ = scene.canvas.gradient(area(0.0, 0.0, 360.0, 112.0), 22.0, false, &shade);
    scene.title(18.0, LEADING, area(22.0, 14.0, 200.0, 26.0));
    scene.artist(13.0, LEADING, area(22.0, 40.0, 200.0, 20.0));
}

struct Player {
    hwnd: HWND,
    config: Config,
    events: Option<Sender<Event>>,
    /// Whether the first track is known. That one is no news.
    started: bool,
    playing: bool,
    shown: Track,
    visible: bool,
    alpha: f32,
    last_frame: Instant,
    position: POINT,
    dpi: u32,
    canvas: Option<Canvas>,
    /// Whether the canvas must be drawn again.
    dirty: bool,
    /// Where the mouse was when it came up. It only counts as over it once it moves.
    still: POINT,
    inside: bool,
    hover: Option<usize>,
}

thread_local! {
    // Direct calls to Windows may send messages back, so `wndproc` only borrows it for posted ones.
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Player) -> T) -> Option<T> {
    PLAYER.with_borrow_mut(|player| player.as_mut().map(f))
}

pub fn create(instance: HINSTANCE, config: Config) -> Result<()> {
    let class = w!("GlintMedia");
    let hwnd = unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class, w!("Glint"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None,
        )?
    };
    PLAYER.set(Some(Player {
        hwnd, config, events: None, started: false, playing: false, shown: sample(), visible: false, alpha: 0.0,
        last_frame: Instant::now(), position: POINT::default(), dpi: 96, canvas: None, dirty: true,
        still: POINT::default(), inside: false, hover: None,
    }));
    configure(config);
    Ok(())
}

/// Direct2D crashes if it is released as late as the thread locals are.
pub fn release() {
    PLAYER.set(None);
}

pub fn configure(config: Config) {
    with(|player| {
        player.config = config;
        player.canvas = None;
        if !config.media.enabled {
            player.hide();
        } else if player.events.is_none() {
            player.events = Some(media::listen(player.hwnd));
        }
    });
}

/// Shows the current look, with an example if nothing plays.
pub fn preview() {
    with(|player| {
        if player.config.media.enabled {
            player.shown = media::track().unwrap_or_else(sample);
            _ = player.show();
        }
    });
}

/// The user did something with the volume. That also brings the buttons up, even for a paused track.
pub fn volume_changed() {
    with(|player| {
        if player.config.media.enabled && (player.visible || media::track().is_some()) {
            _ = player.show();
        }
    });
}

/// The other display came up, maybe in the same place.
pub fn make_room() {
    with(|player| {
        if player.visible && player.place().is_ok() {
            player.frame();
        }
    });
}

impl Player {
    fn design(&self) -> &'static Design {
        &DESIGNS[self.config.media.layout]
    }

    fn update(&mut self) {
        let track = media::track();
        let was_playing = std::mem::replace(&mut self.playing, track.as_ref().is_some_and(|track| track.playing));
        let started = std::mem::replace(&mut self.started, true);
        let Some(track) = track else {
            return self.hide();
        };
        let another = (&track.title, &track.artist) != (&self.shown.title, &self.shown.artist);
        self.shown = track;
        self.dirty = true;
        if started && self.config.media.enabled && (was_playing != self.playing || another && self.playing) {
            _ = self.show();
        } else if self.visible {
            self.frame();
        }
    }


    fn show(&mut self) -> Result<()> {
        self.place()?;
        if !self.visible {
            unsafe { _ = GetCursorPos(&mut self.still) };
            self.last_frame = Instant::now();
        }
        self.visible = true;
        self.dirty = true;
        unsafe { SetTimer(Some(self.hwnd), HIDE_TIMER, self.config.media_ms, None) };
        self.frame();
        Ok(())
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            (self.inside, self.hover) = (false, None);
            self.last_frame = Instant::now();
            self.frame();
        }
    }

    fn place(&mut self) -> Result<()> {
        let (work, dpi) = osd::monitor()?;
        if self.dpi != dpi {
            self.dpi = dpi;
            self.canvas = None;
        }
        let px = |v: f32| (v * dpi as f32 / 96.0) as i32;
        let Design { width, height, .. } = self.design();
        let size = SIZE { cx: px(*width), cy: px(*height) };
        let mut place = position(work, self.config.media.position, size, px(MARGIN));
        if let Some((other, at_side)) = OSD.with_borrow(Osd::area) {
            place = beside(place, size, other, at_side, px(12.0));
        }
        self.position = POINT { x: place.x - px(PAD), y: place.y - px(PAD) };
        Ok(())
    }

    /// Advances and draws one frame, and keeps the frame timer only while something moves.
    fn frame(&mut self) {
        let elapsed = osd::elapsed(&mut self.last_frame);
        let moving = osd::ease(&mut self.alpha, self.visible as u8 as f32, elapsed);
        if self.alpha > 0.0 && self.draw().is_err() {
            // The next frame starts again with a new canvas.
            self.canvas = None;
        }
        unsafe {
            _ = ShowWindow(self.hwnd, if self.alpha > 0.0 { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if moving {
                SetTimer(Some(self.hwnd), FRAME_TIMER, crate::FRAME_MS, None);
            } else {
                _ = KillTimer(Some(self.hwnd), FRAME_TIMER);
            }
        }
    }

    fn draw(&mut self) -> Result<()> {
        let design = self.design();
        if self.canvas.is_none() {
            let (width, height) = (design.width + 2.0 * PAD, design.height + 2.0 * PAD);
            self.canvas = Some(Canvas::new(width, height, self.dpi, &self.config.font)?);
            self.dirty = true;
        }
        let canvas = self.canvas.as_ref().unwrap();
        if self.dirty {
            canvas.draw(|canvas| {
                canvas.clear();
                canvas.place(1.0, PAD, PAD);
                paint(canvas, design, &self.config, &self.shown, self.hover, true);
            })?;
            self.dirty = false;
        }
        // It comes in from the edge that it is closest to.
        let slide = ((1.0 - self.alpha) * SLIDE * self.dpi as f32 / 96.0) as i32;
        let (column, row) = (self.config.media.position as i32 % 3 - 1, self.config.media.position as i32 / 3 - 1);
        let mut position = self.position;
        position.y += slide * row;
        position.x += if row == 0 { slide * column } else { 0 };
        osd::present(self.hwnd, canvas, position, self.alpha)
    }

    /// The button at a position in the window, in real pixels.
    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        let at = |v: i32| v as f32 * 96.0 / self.dpi as f32 - PAD;
        let (x, y) = (at(x), at(y));
        let found = self.design().buttons.iter().position(|b| (x - b.0).hypot(y - b.1) <= b.2)?;
        [self.shown.previous, true, self.shown.next][found].then_some(found)
    }

    fn mouse_moved(&mut self, x: i32, y: i32) {
        let mut cursor = POINT::default();
        unsafe { _ = GetCursorPos(&mut cursor) };
        let hover = self.button_at(x, y);
        unsafe { SetCursor(LoadCursorW(None, if hover.is_some() { IDC_HAND } else { IDC_ARROW }).ok()) };
        if !self.visible || !self.inside && cursor == self.still {
            return;
        }
        if !self.inside {
            self.inside = true;
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0,
            };
            unsafe { _ = TrackMouseEvent(&mut track) };
        }
        self.set_hover(hover);
    }

    fn mouse_left(&mut self) {
        self.inside = false;
        self.set_hover(None);
        if self.visible {
            unsafe { SetTimer(Some(self.hwnd), HIDE_TIMER, self.config.media_ms, None) };
        }
    }

    fn set_hover(&mut self, hover: Option<usize>) {
        if self.hover != hover {
            self.hover = hover;
            self.dirty = true;
            self.frame();
        }
    }
}

/// The top left corner of a card of this size at one of `POSITIONS`.
fn position(work: RECT, index: usize, size: SIZE, margin: i32) -> POINT {
    let along = |cell: usize, start: i32, end: i32, length: i32| match cell {
        0 => start + margin,
        1 => (start + end - length) / 2,
        _ => end - length - margin,
    };
    POINT { x: along(index % 3, work.left, work.right, size.cx), y: along(index / 3, work.top, work.bottom, size.cy) }
}

/// Moves a card away from the other display if it would cover it: to its left if that one
/// is at the side of the screen, or else above it.
fn beside(at: POINT, size: SIZE, other: RECT, at_side: bool, gap: i32) -> POINT {
    let apart = at.x + size.cx <= other.left || other.right <= at.x || at.y + size.cy <= other.top || other.bottom <= at.y;
    match (apart, at_side) {
        (true, _) => at,
        (_, true) => POINT { x: other.left - gap - size.cx, ..at },
        _ => POINT { y: other.top - gap - size.cy, ..at },
    }
}

extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    match message {
        WM_MEDIA => _ = with(Player::update),
        WM_TIMER if wparam.0 == HIDE_TIMER => {
            unsafe { _ = KillTimer(Some(hwnd), HIDE_TIMER) };
            with(|player| {
                if !player.inside {
                    player.hide();
                }
            });
        }
        WM_TIMER => _ = with(Player::frame),
        WM_MOUSEMOVE => _ = with(|player| player.mouse_moved(x, y)),
        WM_MOUSELEAVE => _ = with(Player::mouse_left),
        WM_LBUTTONUP => {
            with(|player| {
                if let (Some(button), Some(events)) = (player.button_at(x, y), &player.events) {
                    _ = events.send(Event::Press(button));
                }
            });
        }
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_stay_inside_and_apart() {
        for design in &DESIGNS {
            for &(x, y, r) in &design.buttons {
                assert!(x - r > 0.0 && y - r > 0.0 && x + r < design.width && y + r < design.height, "{}", design.name);
            }
            assert!(design.buttons.windows(2).all(|b| b[0].0 + b[0].2 < b[1].0 - b[1].2), "{}", design.name);
        }
    }

    #[test]
    fn every_position_is_on_the_right_part_of_the_screen() {
        let work = RECT { left: 100, top: 50, right: 1100, bottom: 650 };
        let at = |index| {
            let p = position(work, index, SIZE { cx: 200, cy: 100 }, 10);
            (p.x, p.y)
        };
        assert_eq!([0, 1, 2].map(at), [(110, 60), (500, 60), (890, 60)]);
        assert_eq!([3, 4, 5].map(at), [(110, 300), (500, 300), (890, 300)]);
        assert_eq!([6, 7, 8].map(at), [(110, 540), (500, 540), (890, 540)]);
    }

    #[test]
    fn moves_only_when_it_would_cover_the_other_display() {
        let (at, size) = (POINT { x: 500, y: 500 }, SIZE { cx: 200, cy: 100 });
        let other = RECT { left: 550, top: 560, right: 650, bottom: 600 };
        assert_eq!(beside(at, size, other, false, 10), POINT { x: 500, y: 450 });
        assert_eq!(beside(at, size, other, true, 10), POINT { x: 340, y: 500 });
        assert_eq!(beside(at, size, RECT { top: 600, bottom: 640, ..other }, false, 10), at);
    }
}
