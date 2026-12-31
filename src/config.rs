//! User settings, kept in the registry, and starting with Windows.

use crate::{canvas::*, layout::{BRIGHTNESS_LAYOUTS, EFFECTS, LAYOUTS, LOCK_STYLES, POSITIONS}, player::DESIGNS};
use std::ops::RangeInclusive;
use windows::{
    Win32::{Foundation::*, Graphics::Gdi::LOGFONTW, System::Registry::*},
    core::*,
};

const KEY: PCWSTR = w!("Software\\Glint");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager records the startup apps that the user turned off.
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_NAME: PCWSTR = w!("Glint");

/// The display of one lock key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lock {
    pub enabled: bool,
    /// Index in `LOCK_STYLES`.
    pub style: usize,
    /// Index in `EFFECTS`.
    pub effect: usize,
    /// On, background and text.
    pub colors: [COLORREF; 3],
}

/// The display of the screen brightness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brightness {
    pub enabled: bool,
    /// Index in `BRIGHTNESS_LAYOUTS`.
    pub layout: usize,
    /// Index in `POSITIONS`.
    pub position: usize,
    /// As in `Config::colors`.
    pub colors: [COLORREF; 4],
}

/// The display of what is playing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    pub enabled: bool,
    /// Whether it also comes up when the media starts, pauses or changes, not only with the volume.
    pub auto: bool,
    /// Index in `DESIGNS`.
    pub layout: usize,
    /// Index in `POSITIONS`.
    pub position: usize,
    /// As in `Config::colors`.
    pub colors: [COLORREF; 4],
}

/// The microphone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mic {
    pub enabled: bool,
    /// Whether the display stays on screen while it is muted.
    pub keep: bool,
    /// Index in `POSITIONS`.
    pub position: usize,
    /// The key that mutes it, times 256, plus its modifiers as in `HOT_KEY_MODIFIERS`. Or 0 for none.
    pub shortcut: u32,
    /// Muted, background and text.
    pub colors: [COLORREF; 3],
}

const LOCK_VALUES: [PCWSTR; 4] = [w!("CapsLock"), w!("NumLock"), w!("ScrollLock"), w!("FnLock")];
const FN_ON: PCWSTR = w!("FnOn");

/// The times that the user can choose, in milliseconds.
pub const DISPLAY_MS: RangeInclusive<u32> = 200..=10000;
pub const LIQUID_MS: RangeInclusive<u32> = 0..=10000;
pub const MEDIA_MS: RangeInclusive<u32> = 500..=30000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// How long the display stays on screen.
    pub display_ms: u32,
    /// How long the icon of a lock key takes to fill or to empty, with any effect.
    pub liquid_ms: u32,
    /// How long the display of what is playing stays on screen.
    pub media_ms: u32,
    /// Leaves the volume to the display of Windows.
    pub native_volume: bool,
    pub media: Media,
    pub mic: Mic,
    /// Shows nothing while a game is in front.
    pub game_mode: bool,
    pub brightness: Brightness,
    pub locks: [Lock; 4],
    /// Whether all the other displays take the colors of the volume instead of their own.
    pub same_colors: bool,
    /// Whether the lock keys always change their effect together.
    pub same_effect: bool,
    /// What the keyboard sends for Fn Lock, or 0 if unknown. See `locks::unknown_key`.
    pub fn_key: u32,
    pub layout: usize,
    /// Where the volume goes, as an index in `POSITIONS`.
    pub position: usize,
    /// Whether the level takes the accent color of Windows instead of its two colors below.
    pub accent: bool,
    /// Level start, level end, background and text, as the user chose them.
    pub colors: [COLORREF; 4],
    pub font: LOGFONTW,
}

impl Default for Config {
    fn default() -> Self {
        let mut font = LOGFONTW { lfHeight: -20, lfWeight: 300, ..Default::default() };
        for (to, from) in font.lfFaceName.iter_mut().zip("Bahnschrift Light".encode_utf16()) {
            *to = from;
        }
        let colors = [0xC7E8FF, 0x3D6BFF, 0x120F0E, 0xFFFFFF].map(COLORREF);
        let lock = Lock { enabled: true, style: 2, effect: 0, colors: [colors[1], colors[2], colors[3]] };
        // Fn Lock starts to work once its key is known.
        let locks = [lock, lock, lock, Lock { enabled: false, ..lock }];
        Config {
            display_ms: 1500, liquid_ms: 800, media_ms: 4000, native_volume: false, same_effect: false,
            media: Media { enabled: true, auto: true, layout: 0, position: 2, colors },
            // Ctrl + Alt + M.
            mic: Mic { enabled: true, keep: false, position: 1, shortcut: 0x4D03, colors: lock.colors }, game_mode: false,
            position: LAYOUTS[0].home(),
            brightness: Brightness { enabled: true, layout: 0, position: BRIGHTNESS_LAYOUTS[0].home(), colors }, locks, same_colors: false, fn_key: 0, layout: 0,
            accent: false, colors, font,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        Self::load_from(KEY)
    }

    /// The colors to draw with. It asks Windows each time, so a new accent color shows up at once.
    pub fn shown_colors(&self) -> [COLORREF; 4] {
        let accent = read::<u32>(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"), RRF_RT_REG_DWORD);
        match accent {
            Some(accent) if self.accent => with_accent(self.colors, COLORREF(accent & 0xFFFFFF)),
            _ => self.colors,
        }
    }

    /// A lock key with the colors to draw it with.
    pub fn shown_lock(&self, index: usize) -> Lock {
        let mut lock = self.locks[index];
        if self.same_colors {
            lock.colors = without_start(self.shown_colors());
        }
        lock
    }

    pub fn shown_brightness(&self) -> [COLORREF; 4] {
        if self.same_colors { self.shown_colors() } else { self.brightness.colors }
    }

    pub fn shown_media(&self) -> [COLORREF; 4] {
        if self.same_colors { self.shown_colors() } else { self.media.colors }
    }

    pub fn shown_mic(&self) -> [COLORREF; 3] {
        if self.same_colors { without_start(self.shown_colors()) } else { self.mic.colors }
    }

    /// Chooses the effect of a lock key, and of the others too with `same_effect`.
    pub fn set_effect(&mut self, index: usize, effect: usize) {
        self.locks[index].effect = effect;
        if self.same_effect {
            self.locks.iter_mut().for_each(|lock| lock.effect = effect);
        }
    }

    /// Ends `same_colors`, with each color as it is on screen.
    pub fn separate_colors(&mut self) {
        self.brightness.colors = self.shown_brightness();
        self.locks = std::array::from_fn(|i| self.shown_lock(i));
        self.media.colors = self.shown_media();
        self.mic.colors = self.shown_mic();
        self.same_colors = false;
    }

    /// Each color that the user can edit: those of the volume, of the brightness,
    /// of each lock key, of the microphone, and of the media.
    pub fn color(&mut self, index: usize) -> &mut COLORREF {
        match index {
            0..4 => &mut self.colors[index],
            4..8 => &mut self.brightness.colors[index - 4],
            8..20 => &mut self.locks[(index - 8) / 3].colors[(index - 8) % 3],
            20..23 => &mut self.mic.colors[index - 20],
            _ => &mut self.media.colors[index - 23],
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(KEY)
    }

    /// Any value that is missing or invalid falls back to its default.
    fn load_from(key: PCWSTR) -> Self {
        let mut config = Config::default();
        if let Some(layout) = read::<u32>(key, w!("Layout"), RRF_RT_REG_DWORD)
            && (layout as usize) < LAYOUTS.len()
        {
            config.layout = layout as usize;
        }
        config.accent = read::<u32>(key, w!("Accent"), RRF_RT_REG_DWORD) == Some(1);
        if let Some(colors) = read::<[u32; 4]>(key, w!("Colors"), RRF_RT_REG_BINARY) {
            config.colors = colors.map(|c| COLORREF(c & 0xFFFFFF));
        }
        if let Some(font) = read::<LOGFONTW>(key, w!("Font"), RRF_RT_REG_BINARY) {
            config.font = font;
            config.font.lfFaceName[31] = 0;
        }
        config.native_volume = read::<u32>(key, w!("NativeVolume"), RRF_RT_REG_DWORD) == Some(1);
        config.same_colors = read::<u32>(key, w!("SameColors"), RRF_RT_REG_DWORD) == Some(1);
        for (time, name, range) in [
            (&mut config.display_ms, w!("DisplayMs"), DISPLAY_MS),
            (&mut config.liquid_ms, w!("LiquidMs"), LIQUID_MS),
            (&mut config.media_ms, w!("MediaMs"), MEDIA_MS),
        ] {
            *time = read(key, name, RRF_RT_REG_DWORD).filter(|ms| range.contains(ms)).unwrap_or(*time);
        }
        config.fn_key = read(key, w!("FnKey"), RRF_RT_REG_DWORD).unwrap_or(0);
        if let Some([enabled, layout, position]) = read::<[u32; 3]>(key, w!("Media"), RRF_RT_REG_BINARY)
            && (layout as usize) < DESIGNS.len()
            && (position as usize) < POSITIONS.len()
        {
            config.media = Media {
                enabled: enabled == 1, layout: layout as usize, position: position as usize, ..config.media
            };
        }
        config.media.auto = read::<u32>(key, w!("MediaAuto"), RRF_RT_REG_DWORD) != Some(0);
        if let Some([enabled, layout, colors @ ..]) = read::<[u32; 6]>(key, w!("Brightness"), RRF_RT_REG_BINARY)
            && (layout as usize) < BRIGHTNESS_LAYOUTS.len()
        {
            let colors = colors.map(|c| COLORREF(c & 0xFFFFFF));
            config.brightness =
                Brightness { enabled: enabled == 1, layout: layout as usize, colors, ..config.brightness };
        }
        // Older versions had no positions: each layout had its own.
        config.position = LAYOUTS[config.layout].home();
        config.brightness.position = BRIGHTNESS_LAYOUTS[config.brightness.layout].home();
        for (position, name) in [
            (&mut config.position, w!("Position")),
            (&mut config.brightness.position, w!("BrightnessPosition")),
        ] {
            let saved = read::<u32>(key, name, RRF_RT_REG_DWORD).map(|saved| saved as usize);
            *position = saved.filter(|&saved| saved < POSITIONS.len()).unwrap_or(*position);
        }
        config.game_mode = read::<u32>(key, w!("GameMode"), RRF_RT_REG_DWORD) == Some(1);
        if let Some([enabled, keep, position, shortcut]) = read::<[u32; 4]>(key, w!("Mic"), RRF_RT_REG_BINARY)
            && (position as usize) < POSITIONS.len()
            && shortcut <= 0xFFFF
        {
            config.mic = Mic {
                enabled: enabled == 1, keep: keep == 1, position: position as usize, shortcut, ..config.mic
            };
        }
        // Older versions gave both the colors of the volume.
        let volume = config.shown_colors();
        config.media.colors = read::<[u32; 4]>(key, w!("MediaColors"), RRF_RT_REG_BINARY)
            .map_or(volume, |colors| colors.map(|c| COLORREF(c & 0xFFFFFF)));
        config.mic.colors = read::<[u32; 3]>(key, w!("MicColors"), RRF_RT_REG_BINARY)
            .map_or(without_start(volume), |colors| colors.map(|c| COLORREF(c & 0xFFFFFF)));
        for (lock, name) in config.locks.iter_mut().zip(LOCK_VALUES) {
            if let Some([enabled, style, colors @ ..]) = read::<[u32; 5]>(key, name, RRF_RT_REG_BINARY)
                && (style as usize) < LOCK_STYLES.len()
            {
                let colors = colors.map(|c| COLORREF(c & 0xFFFFFF));
                *lock = Lock { enabled: enabled == 1, style: style as usize, colors, ..*lock };
            }
        }
        config.same_effect = read::<u32>(key, w!("SameEffect"), RRF_RT_REG_DWORD) == Some(1);
        // Apart from the keys, so that the settings of older versions still count.
        if let Some(effects) = read::<[u32; 4]>(key, w!("LockEffects"), RRF_RT_REG_BINARY)
            && effects.iter().all(|&effect| (effect as usize) < EFFECTS.len())
        {
            for (lock, effect) in config.locks.iter_mut().zip(effects) {
                lock.effect = effect as usize;
            }
        }
        config
    }

    fn save_to(&self, key: PCWSTR) -> Result<()> {
        write(key, w!("Layout"), REG_DWORD, &(self.layout as u32))?;
        write(key, w!("Accent"), REG_DWORD, &(self.accent as u32))?;
        write(key, w!("Colors"), REG_BINARY, &self.colors)?;
        write(key, w!("Font"), REG_BINARY, &self.font)?;
        write(key, w!("NativeVolume"), REG_DWORD, &(self.native_volume as u32))?;
        write(key, w!("SameColors"), REG_DWORD, &(self.same_colors as u32))?;
        write(key, w!("FnKey"), REG_DWORD, &self.fn_key)?;
        write(key, w!("DisplayMs"), REG_DWORD, &self.display_ms)?;
        write(key, w!("LiquidMs"), REG_DWORD, &self.liquid_ms)?;
        write(key, w!("MediaMs"), REG_DWORD, &self.media_ms)?;
        write(key, w!("SameEffect"), REG_DWORD, &(self.same_effect as u32))?;
        write(key, w!("LockEffects"), REG_BINARY, &self.locks.map(|lock| lock.effect as u32))?;
        let Media { enabled, auto, layout, position, colors } = self.media;
        write(key, w!("MediaAuto"), REG_DWORD, &(auto as u32))?;
        write(key, w!("MediaColors"), REG_BINARY, &colors)?;
        write(key, w!("Media"), REG_BINARY, &[enabled as u32, layout as u32, position as u32])?;
        write(key, w!("GameMode"), REG_DWORD, &(self.game_mode as u32))?;
        write(key, w!("Position"), REG_DWORD, &(self.position as u32))?;
        let Mic { enabled, keep, position, shortcut, colors } = self.mic;
        write(key, w!("MicColors"), REG_BINARY, &colors)?;
        write(key, w!("Mic"), REG_BINARY, &[enabled as u32, keep as u32, position as u32, shortcut])?;
        let Brightness { enabled, layout, position, colors } = self.brightness;
        write(key, w!("BrightnessPosition"), REG_DWORD, &(position as u32))?;
        let [start, end, background, text] = colors.map(|c| c.0);
        let brightness = [enabled as u32, layout as u32, start, end, background, text];
        write(key, w!("Brightness"), REG_BINARY, &brightness)?;
        for (lock, name) in self.locks.iter().zip(LOCK_VALUES) {
            let [on, background, text] = lock.colors.map(|c| c.0);
            write(key, name, REG_BINARY, &[lock.enabled as u32, lock.style as u32, on, background, text])?;
        }
        Ok(())
    }
}

/// Keyboards do not tell whether Fn Lock is on, so it is kept from one start to the next.
pub fn fn_lock() -> bool {
    read::<u32>(KEY, FN_ON, RRF_RT_REG_DWORD) == Some(1)
}

pub fn set_fn_lock(on: bool) -> Result<()> {
    write(KEY, FN_ON, REG_DWORD, &(on as u32))
}

/// The level goes from a light tint of the accent color to the color itself.
fn with_accent([_, _, background, text]: [COLORREF; 4], accent: COLORREF) -> [COLORREF; 4] {
    [colorref(mix_rgb(rgb(accent), [1.0; 3], 0.7)), accent, background, text]
}

/// The colors for what shows no level: the end of the level, the background and the text.
fn without_start([_, end, background, text]: [COLORREF; 4]) -> [COLORREF; 3] {
    [end, background, text]
}

/// Reads a value only if it has exactly the size of `T`: plain integers, for which any bytes are valid.
fn read<T: Copy + Default>(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, Some(&mut value as *mut T as _), Some(&mut size))
    };
    (status == ERROR_SUCCESS && size as usize == size_of::<T>()).then_some(value)
}

fn write<T: ?Sized>(key: PCWSTR, name: PCWSTR, kind: REG_VALUE_TYPE, value: &T) -> Result<()> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER, key, name, kind.0, Some(value as *const T as _), size_of_val(value) as u32,
        )
        .ok()
    }
}

fn startup_command() -> Result<HSTRING> {
    let path = std::env::current_exe().map_err(|_| Error::from(E_FAIL))?;
    Ok(HSTRING::from(format!("\"{}\"", path.display())))
}

pub fn starts_with_windows() -> bool {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, RUN, RUN_NAME, RRF_RT_REG_SZ, None,
            Some(value.as_mut_ptr() as _), Some(&mut size),
        )
    };
    let length = value.iter().position(|&c| c == 0).unwrap_or(0);
    let turned_off = read::<[u8; 12]>(APPROVED, RUN_NAME, RRF_RT_REG_BINARY).is_some_and(|v| v[0] & 1 == 1);
    status == ERROR_SUCCESS && !turned_off && startup_command().is_ok_and(|c| *c == value[..length])
}

pub fn set_starts_with_windows(on: bool) -> Result<()> {
    if on {
        let command = startup_command()?;
        let text: Vec<u16> = command.iter().copied().chain([0]).collect();
        write(RUN, RUN_NAME, REG_SZ, text.as_slice())?;
        // Undo an earlier "disable" from Task Manager, or Windows would ignore the entry.
        delete(APPROVED, RUN_NAME)
    } else {
        delete(RUN, RUN_NAME)
    }
}

fn delete(key: PCWSTR, name: PCWSTR) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        status => status.ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_replaces_only_the_level_colors() {
        let colors = [1, 2, 3, 4].map(COLORREF);
        assert_eq!(with_accent(colors, COLORREF(0xD47800)), [0xF2D7B3, 0xD47800, 3, 4].map(COLORREF));
    }

    #[test]
    fn other_displays_can_share_the_volume_colors() {
        let mut config = Config { colors: [1, 2, 3, 4].map(COLORREF), ..Default::default() };
        assert_eq!(config.shown_lock(1), config.locks[1]);
        config.same_colors = true;
        assert_eq!(config.shown_lock(1), Lock { colors: [2, 3, 4].map(COLORREF), ..config.locks[1] });
        assert_eq!((config.shown_brightness(), config.shown_media()), (config.colors, config.colors));
        assert_eq!(config.shown_mic(), [2, 3, 4].map(COLORREF));
        config.separate_colors();
        assert_eq!((config.brightness.colors, config.locks[3].colors[0]), (config.colors, COLORREF(2)));
        assert_eq!((config.media.colors, config.mic.colors), (config.colors, [2, 3, 4].map(COLORREF)));
    }

    #[test]
    fn effects_change_together_only_when_asked() {
        let mut config = Config::default();
        config.set_effect(1, 3);
        assert_eq!(config.locks.map(|lock| lock.effect), [0, 3, 0, 0]);
        config.same_effect = true;
        config.set_effect(2, 5);
        assert_eq!(config.locks.map(|lock| lock.effect), [5; 4]);
    }

    #[test]
    fn config_round_trips_and_rejects_bad_values() {
        let key = w!("Software\\GlintTest");
        let mut config = Config { layout: 3, accent: true, native_volume: true, same_colors: true, fn_key: 7, display_ms: 3000, liquid_ms: 0, ..Default::default() };
        config.locks[1] = Lock { enabled: false, style: 1, effect: 5, colors: [5, 6, 7].map(COLORREF) };
        (config.media_ms, config.same_effect) = (9000, true);
        config.brightness = Brightness { enabled: false, layout: 5, position: 0, colors: [8, 9, 10, 11].map(COLORREF) };
        config.mic = Mic { enabled: false, keep: true, position: 6, shortcut: 0x7802, colors: [12, 13, 14].map(COLORREF) };
        (config.position, config.game_mode) = (3, true);
        config.media = Media { enabled: false, auto: false, layout: 5, position: 8, colors: [15, 16, 17, 18].map(COLORREF) };
        assert_eq!((*config.color(4 + 4 + 3 + 2), *config.color(4 + 1)), (COLORREF(7), COLORREF(9)));
        assert_eq!((*config.color(22), *config.color(23)), (COLORREF(14), COLORREF(15)));
        config.colors[1] = COLORREF(0x123456);
        config.save_to(key).unwrap();
        assert_eq!(Config::load_from(key), config);

        write(key, w!("Layout"), REG_DWORD, &99u32).unwrap();
        write(key, w!("Font"), REG_BINARY, &[1u8; 5]).unwrap();
        write(key, w!("DisplayMs"), REG_DWORD, &50u32).unwrap();
        write(key, w!("Brightness"), REG_BINARY, &[1u32, 6, 0, 0, 0, 0]).unwrap();
        write(key, w!("NumLock"), REG_BINARY, &[1u32, 99, 0, 0, 0]).unwrap();
        write(key, w!("Media"), REG_BINARY, &[0u32, 1, 9]).unwrap();
        write(key, w!("LockEffects"), REG_BINARY, &[0u32, 6, 0, 0]).unwrap();
        write(key, w!("Mic"), REG_BINARY, &[0u32, 1, 9, 0]).unwrap();
        // As in a version that had no positions, with a vertical layout.
        write(key, w!("Brightness"), REG_BINARY, &[1u32, 5, 0, 0, 0, 0]).unwrap();
        delete(key, w!("BrightnessPosition")).unwrap();
        // As in a version where the media and the microphone had no colors, and the media always came up.
        delete(key, w!("MediaAuto")).unwrap();
        delete(key, w!("MediaColors")).unwrap();
        delete(key, w!("MicColors")).unwrap();
        let old = Config::load_from(key);
        let volume = old.shown_colors();
        assert_eq!((old.brightness.position, old.position, old.mic), (5, 3, Mic { colors: without_start(volume), ..Config::default().mic }));
        delete(key, w!("Brightness")).unwrap();
        let loaded = Config::load_from(key);
        assert_eq!(loaded.locks[1], Config::default().locks[1]);
        assert_eq!(loaded.brightness, Config::default().brightness);
        assert_eq!(loaded.media, Media { colors: volume, ..Config::default().media });
        assert_eq!((loaded.display_ms, loaded.liquid_ms), (1500, 0));
        assert_eq!((loaded.layout, loaded.font), (0, Config::default().font));
        unsafe { _ = RegDeleteKeyW(HKEY_CURRENT_USER, key) };
    }
}
