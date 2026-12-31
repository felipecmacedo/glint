//! The designs that the user can choose from.

use crate::{canvas::*, config::Lock, locks};
use std::f32::consts::{PI, TAU};
use windows::Win32::{Foundation::COLORREF, Graphics::{Direct2D::Common::D2D_RECT_F, DirectWrite::*}};
use windows_numerics::Vector2;

const ROUND: f32 = f32::MAX;

pub struct Layout {
    pub name: &'static str,
    pub width: f32,
    pub height: f32,
    radius: f32,
    /// Usually at the right edge of the screen instead of the bottom.
    pub at_side: bool,
    paint: fn(&Scene),
}

impl Layout {
    /// The index in `POSITIONS` where it goes until the user chooses another.
    pub const fn home(&self) -> usize {
        if self.at_side { 5 } else { BOTTOM }
    }
}

/// Three rows of three, as on the screen.
pub const POSITIONS: [&str; 9] = [
    "Superior Esquerdo", "Superior Centro", "Superior Direito",
    "Centro Esquerdo", "Centro", "Centro Direito",
    "Inferior Esquerdo", "Inferior Centro", "Inferior Direito",
];
/// "Inferior Centro".
pub const BOTTOM: usize = 7;

pub const LAYOUTS: [Layout; 6] = [
    Layout { name: "Traços", width: 292.0, height: 60.0, radius: ROUND, at_side: false, paint: ticks },
    Layout { name: "Linha", width: 264.0, height: 44.0, radius: ROUND, at_side: false, paint: line },
    Layout { name: "Blocos", width: 276.0, height: 56.0, radius: 16.0, at_side: false, paint: blocks },
    Layout { name: "Anel", width: 124.0, height: 124.0, radius: ROUND, at_side: false, paint: ring },
    Layout { name: "Número", width: 148.0, height: 100.0, radius: 26.0, at_side: false, paint: number },
    Layout { name: "Vertical", width: 56.0, height: 224.0, radius: ROUND, at_side: true, paint: vertical },
];

pub const BRIGHTNESS_LAYOUTS: [Layout; 6] = [
    Layout { name: "Raios", width: 124.0, height: 124.0, radius: ROUND, at_side: false, paint: rays },
    Layout { name: "Linha", width: 288.0, height: 48.0, radius: ROUND, at_side: false, paint: sun_line },
    Layout { name: "Blocos", width: 296.0, height: 56.0, radius: 16.0, at_side: false, paint: sun_blocks },
    Layout { name: "Cápsula", width: 248.0, height: 56.0, radius: ROUND, at_side: false, paint: capsule },
    Layout { name: "Sol", width: 132.0, height: 140.0, radius: 26.0, at_side: false, paint: big_sun },
    Layout { name: "Vertical", width: 60.0, height: 212.0, radius: 22.0, at_side: true, paint: column },
];

/// What to show. `level` and `mute` go from 0 to 1 and may be halfway through an animation.
#[derive(Clone, Copy)]
pub struct State {
    pub level: f32,
    pub mute: f32,
    pub muted: bool,
}

struct Scene<'a> {
    canvas: &'a Canvas,
    state: State,
    start: Rgb,
    end: Rgb,
    background: Rgb,
    text: Rgb,
    gray: Rgb,
}

/// Draws a layout with its top left corner at the origin.
/// The colors are those of the level start, the level end, the background and the text.
pub fn paint(canvas: &Canvas, layout: &Layout, colors: [COLORREF; 4], state: State, shadow: bool) {
    let [start, end, background, text] = colors.map(|c: COLORREF| rgb(c));
    card(canvas, layout.width, layout.height, layout.radius, background, text, shadow);
    (layout.paint)(&Scene { canvas, state, start, end, background, text, gray: mix_rgb(background, text, 0.55) });
}

pub fn card(canvas: &Canvas, width: f32, height: f32, radius: f32, background: Rgb, text: Rgb, shadow: bool) {
    let radius = radius.min(width).min(height);
    if shadow {
        canvas.color([0.0; 3], 0.022);
        for i in 1..=12 {
            let grow = i as f32 * 1.8;
            canvas.fill(-grow, 5.0 - grow, width + 2.0 * grow, height + 2.0 * grow, radius + grow);
        }
    }
    canvas.color(background, 0.95);
    canvas.fill(0.0, 0.0, width, height, radius);
    canvas.color(text, 0.09);
    canvas.stroke(0.0, 0.0, width, height, radius, 1.0);
}

pub struct LockStyle {
    pub name: &'static str,
    pub width: f32,
    pub height: f32,
}

pub const LOCK_STYLES: [LockStyle; 3] = [
    LockStyle { name: "Nome", width: 212.0, height: 52.0 },
    LockStyle { name: "Indicador", width: 72.0, height: 72.0 },
    LockStyle { name: "Nome e indicador", width: 256.0, height: 60.0 },
];

/// How the icon of a lock key goes from off to on, and back.
pub const EFFECTS: [&str; 6] = ["Líquido", "Onda", "Giro", "Pixels", "Salto", "Faíscas"];
const LIQUID: usize = 0;
const WAVE: usize = 1;
const TURN: usize = 2;
const PIXELS: usize = 3;
const JUMP: usize = 4;
const SPARKS: usize = 5;

/// Draws the icon of a lock key: a square with its top left corner at `x` and `y`.
pub fn paint_key(canvas: &Canvas, index: usize, lock: &Lock, light: f32, x: f32, y: f32, size: f32) {
    let [on, background, text]: [Rgb; 3] = lock.colors.map(|c: COLORREF| rgb(c));
    let gray = mix_rgb(background, text, 0.55);
    let (center_x, center_y) = (x + size / 2.0, y + size / 2.0);
    let smooth = light * light * (3.0 - 2.0 * light);
    let middle = (PI * light).sin();
    let scale = if lock.effect == JUMP { 1.0 - 0.3 * middle } else { 1.0 };
    let (x, y, size) = (center_x - size * scale / 2.0, center_y - size * scale / 2.0, size * scale);
    let symbol = |color| {
        let text = ["A", "1", "↕", "Fn"][index];
        canvas.color(color, 1.0);
        _ = canvas.text(text, &canvas.font, 19.0 * scale, DWRITE_TEXT_ALIGNMENT_CENTER, area(x, y, size, size));
    };
    let fill = |opacity| {
        canvas.color(on, opacity);
        canvas.fill(x, y, size, size, 10.0 * scale);
    };
    // The full key, but only inside these parts, and a pale one inside others.
    let reveal = |pale: &[Vec<Vector2>], parts: &[Vec<Vector2>]| {
        _ = canvas.within(pale, || fill(0.4));
        _ = canvas.within(parts, || {
            fill(1.0);
            symbol(background);
        });
    };
    // Part of a turn around the center, from the top.
    let pie = |radius: f32, turn: f32| -> Vec<Vector2> {
        let around = (0..=48).map(|i| {
            let (sin, cos) = (TAU * turn * i as f32 / 48.0).sin_cos();
            Vector2 { x: center_x + radius * sin, y: center_y - radius * cos }
        });
        around.chain((turn < 1.0).then_some(Vector2 { x: center_x, y: center_y })).collect()
    };
    canvas.color(mix_rgb(gray, on, light), 1.0);
    canvas.stroke(x, y, size, size, 10.0 * scale, 1.5);
    symbol(gray);
    if light >= 1.0 {
        fill(1.0);
        symbol(background);
    } else if light > 0.0 {
        match lock.effect {
            LIQUID => reveal(&[liquid(x, y, size, light, PI)], &[liquid(x, y, size, light, 0.0)]),
            WAVE => {
                // Reaches the corners at the end.
                let radius = size * 0.71 * smooth;
                reveal(&[pie(radius + size * 0.16 * middle, 1.0)], &[pie(radius, 1.0)]);
            }
            TURN => reveal(&[pie(size, (smooth + 0.1 * middle).min(1.0))], &[pie(size, smooth)]),
            PIXELS => reveal(&pixels(x, y, size, (light * 1.15).min(1.0)), &pixels(x, y, size, light)),
            _ => {
                fill(smooth);
                symbol(mix_rgb(gray, background, smooth));
            }
        }
        if lock.effect == SPARKS {
            for i in 0..12 {
                let far = if i % 2 == 0 { 0.82 } else { 0.7 };
                let (sin, cos) = (TAU * i as f32 / 12.0).sin_cos();
                let (distance, dot) = (size * mix(0.4, far, smooth), size * 0.1 * middle);
                canvas.color(on, middle);
                let (x, y) = (center_x + sin * distance, center_y - cos * distance);
                canvas.fill(x - dot / 2.0, y - dot / 2.0, dot, dot, ROUND);
            }
        }
    }
}

pub const MIC_SIZE: (f32, f32) = (256.0, 60.0);

/// Draws the state of the microphone. The colors are as in `Mic::colors`.
pub fn paint_mic(canvas: &Canvas, muted: bool, colors: [COLORREF; 3], shadow: bool) {
    let [end, background, text] = colors.map(|c: COLORREF| rgb(c));
    let (width, height) = MIC_SIZE;
    card(canvas, width, height, 22.0, background, text, shadow);
    let color = if muted { end } else { text };
    let (x, y) = (32.0, 30.0);
    canvas.color(color, 1.0);
    canvas.fill(x - 4.5, y - 13.0, 9.0, 16.0, ROUND);
    let around: [Vector2; 13] = std::array::from_fn(|i| {
        let (sin, cos) = (PI * i as f32 / 12.0).sin_cos();
        Vector2 { x: x + 8.5 * cos, y: y - 1.0 + 8.5 * sin }
    });
    for pair in around.windows(2) {
        canvas.line(pair[0], pair[1], 2.0);
    }
    canvas.fill(x - 1.0, y + 7.0, 2.0, 5.0, 0.0);
    canvas.fill(x - 5.0, y + 11.0, 10.0, 2.0, 1.0);
    if muted {
        let line = |shift: f32| {
            let at = |v: f32| Vector2 { x: x + v + shift, y: y + v - shift };
            canvas.line(at(-12.0), at(12.0), 2.2);
        };
        // The gap beside it keeps the line apart from the icon.
        canvas.color(background, 1.0);
        line(1.6);
        canvas.color(color, 1.0);
        line(0.0);
    }
    let line = area(60.0, 0.0, width - 82.0, height);
    canvas.color(text, 1.0);
    _ = canvas.text("Microfone", &canvas.font, 18.0, DWRITE_TEXT_ALIGNMENT_LEADING, line);
    canvas.color(if muted { end } else { mix_rgb(background, text, 0.55) }, 1.0);
    _ = canvas.text(if muted { "mudo" } else { "ativo" }, &canvas.font, 14.0, DWRITE_TEXT_ALIGNMENT_TRAILING, line);
}

fn rectangle(left: f32, top: f32, right: f32, bottom: f32) -> Vec<Vector2> {
    [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| Vector2 { x, y }).to_vec()
}

/// The tiles of a square that are visible at `light`. Each one grows from its center.
fn pixels(x: f32, y: f32, size: f32, light: f32) -> Vec<Vec<Vector2>> {
    /// When each tile comes, without a visible pattern.
    const ORDER: [u8; 25] =
        [14, 3, 20, 9, 17, 6, 23, 0, 12, 2, 18, 10, 5, 21, 15, 1, 24, 13, 7, 19, 11, 4, 16, 22, 8];
    // Several grow at the same time.
    const TOGETHER: f32 = 5.0;
    let tile = size / 5.0;
    let grown = |i: usize| ((light * (24.0 + TOGETHER) - ORDER[i] as f32) / TOGETHER).clamp(0.0, 1.0);
    let square = |i: usize| {
        let (x, y) = (x + (i % 5) as f32 * tile + tile / 2.0, y + (i / 5) as f32 * tile + tile / 2.0);
        // Slightly larger at the end, so that no lines remain between them.
        let half = (tile / 2.0 + 0.2) * grown(i);
        rectangle(x - half, y - half, x + half, y + half)
    };
    (0..25).filter(|&i| grown(i) > 0.0).map(square).collect()
}

/// Draws a lock key. `light` goes from 0 (off) to 1 (on) and may be halfway to what `active` says.
pub fn paint_lock(canvas: &Canvas, index: usize, lock: &Lock, active: bool, light: f32, shadow: bool) {
    let LockStyle { width, height, .. } = LOCK_STYLES[lock.style];
    let [on, background, text]: [Rgb; 3] = lock.colors.map(|c: COLORREF| rgb(c));
    let gray = mix_rgb(background, text, 0.55);
    card(canvas, width, height, 22.0, background, text, shadow);

    let mut left = 24.0;
    if lock.style != 0 {
        let (x, y, size) = if lock.style == 1 { (16.0, 16.0, 40.0) } else { (14.0, 12.0, 36.0) };
        paint_key(canvas, index, lock, light, x, y, size);
        left = x + size + 14.0;
    }
    if lock.style != 1 {
        let line = area(left, 0.0, width - left - 22.0, height);
        canvas.color(mix_rgb(gray, text, light), 1.0);
        _ = canvas.text(locks::NAMES[index], &canvas.font, 18.0, DWRITE_TEXT_ALIGNMENT_LEADING, line);
        canvas.color(mix_rgb(gray, on, light), 1.0);
        let state = if active { "ativo" } else { "inativo" };
        _ = canvas.text(state, &canvas.font, 14.0, DWRITE_TEXT_ALIGNMENT_TRAILING, line);
    }
}

/// The outline of a liquid that fills a square up to `light`, with waves that calm down at both ends.
fn liquid(x: f32, y: f32, size: f32, light: f32, phase: f32) -> Vec<Vector2> {
    const STEPS: usize = 24;
    let level = light * light * (3.0 - 2.0 * light);
    let wave = size * 0.07 * (PI * level).sin();
    let surface = (0..=STEPS).map(|i| {
        let across = i as f32 / STEPS as f32;
        let height = wave * (TAU * (across + 2.0 * light) + phase).sin();
        Vector2 { x: x + size * across, y: y + size * (1.0 - level) + height }
    });
    surface.chain([Vector2 { x: x + size, y: y + size }, Vector2 { x, y: y + size }]).collect()
}

/// How lit mark `index` of `count` is, so that the edge moves smoothly between marks.
fn lit(index: usize, count: usize, level: f32) -> f32 {
    (level * count as f32 - index as f32).clamp(0.0, 1.0)
}

impl Scene<'_> {
    /// The level color at `position`, from 0 to 1.
    fn accent(&self, position: f32) -> Rgb {
        mix_rgb(mix_rgb(self.start, self.end, position), self.gray, self.state.mute)
    }

    /// Percentage, or "mudo" in a smaller size.
    fn label(&self, size: f32, muted_size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F) {
        let percent = self.percent();
        let (text, size, color) =
            if self.state.muted { ("mudo", muted_size, self.gray) } else { (&*percent, size, self.text) };
        self.canvas.color(color, 1.0);
        _ = self.canvas.text(text, &self.canvas.font, size, align, rect);
    }

    /// A sun whose rays grow from nothing as `rays` goes from 0 to 1.
    fn sun(&self, x: f32, y: f32, radius: f32, rays: f32, color: Rgb) {
        let disc = radius * 0.48;
        self.canvas.color(color, 1.0);
        self.canvas.fill(x - disc, y - disc, 2.0 * disc, 2.0 * disc, ROUND);
        if rays > 0.0 {
            for i in 0..8 {
                self.ray(x, y, i as f32 / 8.0, radius * 0.68, radius * mix(0.68, 1.0, rays), radius * 0.15);
            }
        }
    }

    /// A line away from a center. `turn` goes clockwise from the top, from 0 to 1.
    fn ray(&self, x: f32, y: f32, turn: f32, from: f32, to: f32, width: f32) {
        let (sin, cos) = (TAU * turn).sin_cos();
        let at = |distance: f32| Vector2 { x: x + sin * distance, y: y - cos * distance };
        self.canvas.line(at(from), at(to), width);
    }

    /// Fills the whole card up to the level. What `paint` draws takes a color that stands out on each part.
    fn flood(&self, layout: &Layout, vertical: bool, paint: impl Fn(Rgb)) {
        let (width, height, level) = (layout.width, layout.height, self.state.level);
        let (right, top) = if vertical { (width, height * (1.0 - level)) } else { (width * level, 0.0) };
        paint(self.text);
        _ = self.canvas.within(&[rectangle(0.0, top, right, height)], || {
            self.canvas.color(self.accent(level), 1.0);
            self.canvas.fill(0.0, 0.0, width, height, layout.radius);
            paint(self.background);
        });
    }

    fn percent(&self) -> String {
        ((self.state.level * 100.0).round() as u32).to_string()
    }

    /// A continuous horizontal bar.
    fn bar(&self, left: f32, center: f32, width: f32, thickness: f32) {
        let height = mix(thickness, 2.0, self.state.mute);
        let color = self.accent(self.state.level);
        self.canvas.color(color, 0.16);
        self.canvas.fill(left, center - height / 2.0, width, height, ROUND);
        self.canvas.color(color, 1.0);
        self.canvas.fill(left, center - height / 2.0, width * self.state.level, height, ROUND);
    }
}

fn ticks(scene: &Scene) {
    const COUNT: usize = 34;
    for i in 0..COUNT {
        let position = i as f32 / (COUNT - 1) as f32;
        let height = mix(5.0 + 23.0 * position.powf(1.5), 2.5, scene.state.mute);
        scene.canvas.color(scene.accent(position), mix(0.16, 1.0, lit(i, COUNT, scene.state.level)));
        scene.canvas.fill(30.0 + i as f32 * 5.5, 30.0 - height / 2.0, 2.5, height, ROUND);
    }
    scene.label(26.0, 17.0, DWRITE_TEXT_ALIGNMENT_TRAILING, area(212.0, 0.0, 56.0, 60.0));
}

fn line(scene: &Scene) {
    scene.bar(24.0, 22.0, 172.0, 6.0);
    scene.label(18.0, 14.0, DWRITE_TEXT_ALIGNMENT_TRAILING, area(196.0, 0.0, 46.0, 44.0));
}

fn blocks(scene: &Scene) {
    const COUNT: usize = 10;
    for i in 0..COUNT {
        let height = mix(22.0, 4.0, scene.state.mute);
        scene.canvas.color(
            scene.accent(i as f32 / (COUNT - 1) as f32), mix(0.16, 1.0, lit(i, COUNT, scene.state.level)),
        );
        scene.canvas.fill(20.0 + i as f32 * 18.0, 28.0 - height / 2.0, 13.0, height, 4.0);
    }
    scene.label(24.0, 16.0, DWRITE_TEXT_ALIGNMENT_TRAILING, area(200.0, 0.0, 56.0, 56.0));
}

fn ring(scene: &Scene) {
    // Overlapping dots make a smooth arc. They are opaque, so the overlaps do not show.
    const COUNT: usize = 150;
    let size = mix(5.0, 2.5, scene.state.mute);
    for i in 0..COUNT {
        let position = i as f32 / (COUNT - 1) as f32;
        let (sin, cos) = (135.0 + 270.0 * position).to_radians().sin_cos();
        let strength = mix(0.16, 1.0, lit(i, COUNT, scene.state.level));
        scene.canvas.color(mix_rgb(scene.background, scene.accent(position), strength), 1.0);
        scene.canvas.fill(62.0 + 47.0 * cos - size / 2.0, 62.0 + 47.0 * sin - size / 2.0, size, size, ROUND);
    }
    scene.label(32.0, 19.0, DWRITE_TEXT_ALIGNMENT_CENTER, area(12.0, 12.0, 100.0, 100.0));
}

fn number(scene: &Scene) {
    scene.label(48.0, 28.0, DWRITE_TEXT_ALIGNMENT_CENTER, area(0.0, 10.0, 148.0, 60.0));
    scene.bar(32.0, 80.0, 84.0, 4.0);
}

fn vertical(scene: &Scene) {
    let (height, width) = (150.0, mix(6.0, 2.0, scene.state.mute));
    let color = scene.accent(scene.state.level);
    let filled = height * scene.state.level;
    scene.canvas.color(color, 0.16);
    scene.canvas.fill(28.0 - width / 2.0, 52.0, width, height, ROUND);
    scene.canvas.color(color, 1.0);
    scene.canvas.fill(28.0 - width / 2.0, 52.0 + height - filled, width, filled, ROUND);
    scene.label(18.0, 14.0, DWRITE_TEXT_ALIGNMENT_CENTER, area(0.0, 16.0, 56.0, 28.0));
}

fn rays(scene: &Scene) {
    const COUNT: usize = 28;
    for i in 0..COUNT {
        let position = i as f32 / (COUNT - 1) as f32;
        let strength = lit(i, COUNT, scene.state.level);
        scene.canvas.color(scene.accent(position), mix(0.16, 1.0, strength));
        scene.ray(62.0, 62.0, i as f32 / COUNT as f32, 38.0, mix(44.0, 51.0, strength), 3.0);
    }
    scene.label(30.0, 19.0, DWRITE_TEXT_ALIGNMENT_CENTER, area(12.0, 12.0, 100.0, 100.0));
}

fn sun_line(scene: &Scene) {
    scene.sun(32.0, 24.0, 10.0, scene.state.level, scene.accent(scene.state.level));
    scene.bar(54.0, 24.0, 166.0, 6.0);
    scene.label(18.0, 14.0, DWRITE_TEXT_ALIGNMENT_TRAILING, area(220.0, 0.0, 46.0, 48.0));
}

fn sun_blocks(scene: &Scene) {
    const COUNT: usize = 10;
    scene.sun(31.0, 28.0, 11.0, scene.state.level, scene.accent(scene.state.level));
    for i in 0..COUNT {
        // Each block is taller than the one before.
        let (height, strength) = (8.0 + 2.0 * i as f32, lit(i, COUNT, scene.state.level));
        scene.canvas.color(scene.accent(i as f32 / (COUNT - 1) as f32), mix(0.16, 1.0, strength));
        scene.canvas.fill(56.0 + i as f32 * 17.0, 28.0 - height / 2.0, 12.0, height, 4.0);
    }
    scene.label(24.0, 16.0, DWRITE_TEXT_ALIGNMENT_TRAILING, area(222.0, 0.0, 54.0, 56.0));
}

fn capsule(scene: &Scene) {
    scene.flood(&BRIGHTNESS_LAYOUTS[3], false, |color| {
        scene.sun(32.0, 28.0, 11.0, 1.0, color);
        let line = area(150.0, 0.0, 74.0, 56.0);
        _ = scene.canvas.text(&scene.percent(), &scene.canvas.font, 22.0, DWRITE_TEXT_ALIGNMENT_TRAILING, line);
    });
}

fn big_sun(scene: &Scene) {
    let level = scene.state.level;
    scene.sun(66.0, 56.0, mix(26.0, 36.0, level), level, scene.accent(level));
    scene.label(24.0, 17.0, DWRITE_TEXT_ALIGNMENT_CENTER, area(0.0, 98.0, 132.0, 32.0));
}

fn column(scene: &Scene) {
    scene.flood(&BRIGHTNESS_LAYOUTS[5], true, |color| {
        scene.sun(30.0, 182.0, 11.0, 1.0, color);
        let line = area(0.0, 14.0, 60.0, 28.0);
        _ = scene.canvas.text(&scene.percent(), &scene.canvas.font, 19.0, DWRITE_TEXT_ALIGNMENT_CENTER, line);
    });
}

#[cfg(test)]
mod tests {
    use super::{liquid, lit, pixels};

    #[test]
    fn pixels_come_one_by_one_until_they_cover_the_key() {
        assert_eq!([0.0, 0.5, 1.0].map(|light| pixels(0.0, 0.0, 40.0, light).len()), [0, 15, 25]);
        let area: f32 = pixels(0.0, 0.0, 40.0, 1.0).iter().map(|p| (p[1].x - p[0].x) * (p[2].y - p[1].y)).sum();
        assert!(area >= 1600.0);
    }

    #[test]
    fn liquid_is_flat_when_empty_or_full() {
        let surface = |light| {
            let heights = liquid(10.0, 10.0, 40.0, light, 0.0).into_iter().take(25).map(|p| p.y);
            heights.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)))
        };
        let near = |(low, high): (f32, f32), y: f32| (low - y).abs() < 0.01 && (high - y).abs() < 0.01;
        assert!(near(surface(0.0), 50.0) && near(surface(1.0), 10.0));
        let (low, high) = surface(0.5);
        assert!(high - low > 4.0 && low > 10.0 && high < 50.0);
    }

    #[test]
    fn marks_follow_level() {
        let total = |level| (0..34).map(|i| lit(i, 34, level)).sum::<f32>();
        assert_eq!([0.0, 0.5, 1.0].map(total), [0.0, 17.0, 34.0]);
    }
}
