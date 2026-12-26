//! The color and font pickers: what they hold and how a choice changes it.

use crate::canvas::{Rgb, first_name, mix_rgb};
use windows::{
    Win32::Graphics::{DirectWrite::*, Gdi::LOGFONTW},
    core::*,
};

/// A color as hue, saturation and value, each from 0 to 1.
/// Kept as such while editing, because grays and black have no hue to read back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl Hsv {
    pub fn from_rgb([r, g, b]: Rgb) -> Self {
        let max = r.max(g).max(b);
        let range = max - r.min(g).min(b);
        let hue = match () {
            _ if range == 0.0 => 0.0,
            _ if max == r => (g - b) / range,
            _ if max == g => (b - r) / range + 2.0,
            _ => (r - g) / range + 4.0,
        };
        Hsv {
            hue: (hue / 6.0).rem_euclid(1.0),
            saturation: if max == 0.0 { 0.0 } else { range / max },
            value: max,
        }
    }

    pub fn rgb(self) -> Rgb {
        mix_rgb([1.0; 3], hue_color(self.hue), self.saturation).map(|c| c * self.value)
    }
}

/// The pure color of a hue.
pub fn hue_color(hue: f32) -> Rgb {
    [0.0, 4.0, 2.0].map(|shift| (((hue * 6.0 + shift).rem_euclid(6.0) - 3.0).abs() - 1.0).clamp(0.0, 1.0))
}

pub struct Family {
    pub name: String,
    /// `name` in lower case, for the search.
    key: String,
    family: IDWriteFontFamily,
}

pub struct Face {
    pub name: String,
    font: IDWriteFont,
}

pub struct FontPicker {
    interop: IDWriteGdiInterop,
    pub families: Vec<Family>,
    /// The families that match the search, as indexes.
    pub shown: Vec<usize>,
    /// The first visible row.
    pub top: usize,
    pub family: Option<usize>,
    pub faces: Vec<Face>,
    pub face: usize,
}

impl FontPicker {
    pub const ROWS: usize = 6;

    /// Lists the installed fonts that have digits, and finds the current one.
    pub fn new(current: &LOGFONTW) -> Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut collection = None;
            write.GetSystemFontCollection(&mut collection, true)?;
            let collection = collection.ok_or(Error::empty())?;
            let mut families: Vec<Family> = (0..collection.GetFontFamilyCount())
                .filter_map(|i| {
                    let family = collection.GetFontFamily(i).ok()?;
                    let font = family.GetFont(0).ok()?;
                    let usable = !font.IsSymbolFont().as_bool() && font.HasCharacter('0' as u32).ok()?.as_bool();
                    let name = first_name(&family.GetFamilyNames().ok()?).ok()?;
                    usable.then(|| Family { key: name.to_lowercase(), name, family })
                })
                .collect();
            families.sort_by(|a, b| a.key.cmp(&b.key));

            let mut picker = FontPicker {
                interop: write.GetGdiInterop()?,
                shown: (0..families.len()).collect(),
                families,
                top: 0,
                family: None,
                faces: Vec::new(),
                face: 0,
            };
            if let Ok(font) = picker.interop.CreateFontFromLOGFONT(current) {
                let name = first_name(&font.GetFontFamily()?.GetFamilyNames()?)?;
                if let Some(index) = picker.families.iter().position(|f| f.name == name) {
                    picker.set_family(index, &font)?;
                }
            }
            picker.reveal();
            Ok(picker)
        }
    }

    /// Selects a family, with the face that is closest to `like`.
    fn set_family(&mut self, index: usize, like: &IDWriteFont) -> Result<()> {
        unsafe {
            let family = &self.families[index].family;
            let looks = |f: &IDWriteFont| (f.GetWeight(), f.GetStretch(), f.GetStyle());
            let (weight, stretch, style) = looks(like);
            let closest = looks(&family.GetFirstMatchingFont(weight, stretch, style)?);
            let mut faces = Vec::new();
            for i in 0..family.GetFontCount() {
                let font = family.GetFont(i)?;
                // Bold and italic that Windows would fake are not real faces.
                if font.GetSimulations() == DWRITE_FONT_SIMULATIONS_NONE {
                    faces.push(Face { name: first_name(&font.GetFaceNames()?)?, font });
                }
            }
            if faces.is_empty() {
                return Err(Error::empty());
            }
            self.face = faces.iter().position(|f| looks(&f.font) == closest).unwrap_or(0);
            (self.faces, self.family) = (faces, Some(index));
        }
        Ok(())
    }

    /// The position of the selected family in the search results.
    pub fn row(&self) -> Option<usize> {
        self.shown.iter().position(|&i| Some(i) == self.family)
    }

    pub fn select_row(&mut self, row: usize) -> Result<()> {
        let Some(&index) = self.shown.get(row) else { return Ok(()) };
        let like = match self.faces.get(self.face) {
            Some(face) => face.font.clone(),
            None => unsafe { self.families[index].family.GetFont(0)? },
        };
        self.set_family(index, &like)?;
        self.reveal();
        Ok(())
    }

    pub fn step_face(&mut self, forward: bool) {
        let count = self.faces.len().max(1);
        self.face = (self.face + if forward { 1 } else { count - 1 }) % count;
    }

    pub fn search(&mut self, text: &str) {
        self.shown = matches(self.families.iter().map(|f| &*f.key), text);
        self.top = 0;
        self.reveal();
    }

    pub fn scroll_to(&mut self, top: usize) {
        self.top = top.min(self.shown.len().saturating_sub(Self::ROWS));
    }

    /// Scrolls as little as needed to show the selected row.
    fn reveal(&mut self) {
        if let Some(row) = self.row() {
            self.scroll_to(self.top.clamp((row + 1).saturating_sub(Self::ROWS), row));
        }
    }

    /// The selected font, in the form that the settings keep.
    pub fn logfont(&self) -> Option<LOGFONTW> {
        let mut font = LOGFONTW::default();
        unsafe {
            self.interop
                .ConvertFontToLOGFONT(&self.faces.get(self.face)?.font, &mut font, &mut BOOL(0))
                .ok()?;
        }
        Some(font)
    }
}

fn matches<'a>(keys: impl Iterator<Item = &'a str>, text: &str) -> Vec<usize> {
    let text = text.trim().to_lowercase();
    keys.enumerate().filter(|(_, key)| key.contains(&text)).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::*, config::Config};
    use windows::Win32::Foundation::COLORREF;

    #[test]
    fn colors_survive_hsv() {
        for color in [0x000000, 0xFFFFFF, 0x3D6BFF, 0xC7E8FF, 0x120F0E, 0x00FF00, 0xFF0000, 0x808080] {
            assert_eq!(colorref(Hsv::from_rgb(rgb(COLORREF(color))).rgb()), COLORREF(color));
        }
    }

    #[test]
    fn search_ignores_case_and_outer_spaces() {
        let keys = ["arial", "segoe ui", "segoe print"];
        assert_eq!(matches(keys.into_iter(), " SEGOE "), [1, 2]);
        assert_eq!(matches(keys.into_iter(), "").len(), 3);
        assert!(matches(keys.into_iter(), "xyz").is_empty());
    }

    #[test]
    fn every_installed_font_can_be_saved_and_found_again() {
        let mut picker = FontPicker::new(&Config::default().font).unwrap();
        let mut wrong = Vec::new();
        for row in 0..picker.shown.len() {
            picker.select_row(row).unwrap();
            let again = FontPicker::new_selection(&picker, &picker.logfont().unwrap());
            if again.as_deref() != Some(&*picker.families[row].name) {
                wrong.push((picker.families[row].name.clone(), again));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    impl FontPicker {
        fn new_selection(&self, font: &LOGFONTW) -> Option<String> {
            unsafe {
                let font = self.interop.CreateFontFromLOGFONT(font).ok()?;
                first_name(&font.GetFontFamily().ok()?.GetFamilyNames().ok()?).ok()
            }
        }
    }
}
