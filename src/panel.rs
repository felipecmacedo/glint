//! The settings panel. Its controls are real windows that we draw ourselves,
//! so keyboard focus and screen readers work as usual.
//!
//! It runs in its own process, because Windows reserves about 50 MB for the first
//! window with a title bar. That memory goes away when the panel closes.

use crate::{
    ICON, WM_CONFIG, WM_UPDATE,
    canvas::*,
    config::{self, Config, DISPLAY_MS, LIQUID_MS, MEDIA_MS},
    layout::{self, BRIGHTNESS_LAYOUTS, EFFECTS, LAYOUTS, LOCK_STYLES, Layout, MIC_SIZE, POSITIONS, State},
    locks, osd,
    picker::*,
    player::{self, DESIGNS},
    update::{self, Version},
};
use std::{cell::{Cell, RefCell}, ops::RangeInclusive, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::D2D_RECT_F, DirectWrite::*, Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Vector2;

const CLASS: PCWSTR = w!("GlintPanel");
/// For the controls that are not buttons: the color areas and the font list.
const SURFACE_CLASS: PCWSTR = w!("GlintSurface");

// Sizes in 96-dpi pixels.
const WIDTH: f32 = 620.0;
const HEIGHT: f32 = 676.0;
const LEFT: f32 = 28.0;
const CONTENT: f32 = WIDTH - 2.0 * LEFT;
const GAP: f32 = 12.0;
const PICKER_TOP: f32 = 228.0;
const PAD_WIDTH: f32 = 372.0;
const SIDE: f32 = LEFT + PAD_WIDTH + 16.0;
const THUMB: f32 = 18.0;
const ROW: f32 = 36.0;
/// The height of a select, and of each option in its list.
const OPTION: f32 = 44.0;
const LIST_PADDING: f32 = 8.0;
const MENU_WIDTH: f32 = 232.0;
const MENU_MS: f32 = 180.0;
const MENU_TIMER: usize = 1;
const POPUP: D2D_RECT_F = D2D_RECT_F { left: 122.0, top: 230.0, right: 498.0, bottom: 402.0 };
const STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0);

const BACKGROUND: COLORREF = COLORREF(0x120F0E);
const CARD: COLORREF = COLORREF(0x211C1B);
const PRESSED: Rgb = [0.15, 0.155, 0.18];
const OFF: Rgb = [0.27, 0.28, 0.32];
const WHITE: Rgb = [1.0, 1.0, 1.0];
const GRAY: Rgb = [0.6, 0.61, 0.65];
const SELECTED: Rgb = [1.0, 0.42, 0.24];

const LEADING: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
const CENTER: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;
const TRAILING: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_TRAILING;

const AUTHOR: &str = "Felipe Cimardi Macedo";

const COLOR_NAMES: [&str; 4] = ["Início do nível", "Fim do nível", "Fundo", "Texto"];
const LOCK_COLOR_NAMES: [&str; 3] = ["Ativo", "Fundo", "Texto"];
// As in `Config::color`.
const FIRST_LOCK_COLOR: usize = 2 * COLOR_NAMES.len();
const MIC_COLOR: usize = FIRST_LOCK_COLOR + locks::NAMES.len() * LOCK_COLOR_NAMES.len();
const MEDIA_COLOR: usize = MIC_COLOR + LOCK_COLOR_NAMES.len();
const PRESETS: [u32; 12] = [
    0xC7E8FF, 0x47B3FF, 0x3D6BFF, 0x5A38F2, 0xC76BE8, 0xFF7B9B, 0xFF8D4D, 0xE0C638, 0xA0D93D, 0x5AE0B5,
    0xFFFFFF, 0x120F0E,
];

// The tabs, from top to bottom in the menu.
pub const VOLUME_TAB: usize = 0;
pub const MEDIA_TAB: usize = 1;
pub const BRIGHTNESS_TAB: usize = 2;
pub const MIC_TAB: usize = 3;
pub const FIRST_LOCK_TAB: usize = 4;
pub const TIME_TAB: usize = FIRST_LOCK_TAB + locks::NAMES.len();
pub const GAME_TAB: usize = TIME_TAB + 1;

// Control ids. 1 and 2 are Enter and Esc.
const MENU: usize = 100;
const TAB: usize = MENU + 1;

const NATIVE: usize = TAB + GAME_TAB + 1;
const LAYOUT: usize = NATIVE + 1;
const ACCENT: usize = LAYOUT + LAYOUTS.len();
const SAME: usize = ACCENT + 1;
const COLOR: usize = SAME + 1;
const FONT: usize = COLOR + COLOR_NAMES.len();
const STARTUP: usize = FONT + 1;
const RESET: usize = STARTUP + 1;
const ENABLED: usize = RESET + 1;
const LOCK_STYLE: usize = ENABLED + 1;
const SAME_EFFECT: usize = LOCK_STYLE + LOCK_STYLES.len();
const EFFECT: usize = SAME_EFFECT + 1;
/// The same setting as SAME, in the place where the lock keys and the microphone have it.
const SAME_KEYS: usize = EFFECT + 1;
/// The three colors of a lock key or of the microphone.
const LOCK_COLOR: usize = SAME_KEYS + 1;
const DETECT: usize = LOCK_COLOR + LOCK_COLOR_NAMES.len();
const DISPLAY: usize = DETECT + 1;
const LIQUID: usize = DISPLAY + 1;
const MEDIA_TIME: usize = LIQUID + 1;
/// Restore the default of the time field with the same distance from DISPLAY.
const RESET_DISPLAY: usize = MEDIA_TIME + 1;
const RESET_LIQUID: usize = RESET_DISPLAY + 1;
const RESET_MEDIA: usize = RESET_LIQUID + 1;
const INSTALL: usize = RESET_MEDIA + 1;
const LINK: usize = INSTALL + 1;
const CHECK: usize = LINK + 1;
// The buttons of the pop-up.
const NOT_NOW: usize = CHECK + 1;
const UPDATE_NOW: usize = NOT_NOW + 1;
const CLOSE: usize = UPDATE_NOW + 1;
const KEEP: usize = CLOSE + 1;
const SHORTCUT: usize = KEEP + 1;
const POSITION: usize = SHORTCUT + 1;
const AUTO: usize = POSITION + 1;
const PAD: usize = AUTO + 1;
const HUE: usize = PAD + 1;
const HEX: usize = HUE + 1;
const PRESET: usize = HEX + 1;
const SEARCH: usize = PRESET + PRESETS.len();
const LIST: usize = SEARCH + 1;
const PREVIOUS_FACE: usize = LIST + 1;
const NEXT_FACE: usize = PREVIOUS_FACE + 1;
const CANCEL: usize = NEXT_FACE + 1;
const APPLY: usize = CANCEL + 1;
/// The text fields.
const FIELDS: [usize; 5] = [DISPLAY, LIQUID, MEDIA_TIME, HEX, SEARCH];

enum View {
    Main,
    Media,
    Brightness,
    Mic,
    /// The settings of the lock key with this index.
    Lock(usize),
    Time,
    Game,

    /// Edits the color with this index, as in `Config::color`.
    Color(usize, Hsv),
    Font(FontPicker),
}

#[derive(Clone, Copy)]
enum Answer {
    Newer(Version),
    UpToDate,
    Failed,
}

enum Update {
    /// Also while it is not known whether there is one.
    None,
    Available(Version),
    Installing(Version),
    Failed(Version),
}

struct Ui {
    view: View,
    /// The saved settings, or a draft while a picker is open.
    config: Config,
    /// Waits for the user to press Fn Lock.
    detecting: bool,
    /// Waits for the new shortcut of the microphone.
    capturing: bool,
    /// Another program has the shortcut that the user pressed.
    taken: bool,
    update: Update,
    /// Waits for the answer to "Verificar atualizações".
    checking: bool,
    /// That answer, in front of the menu.
    popup: Option<Answer>,
    /// The menu is open, or on its way there. It covers the tab, whose controls hide meanwhile.
    menu: bool,
    /// How much of the way the menu has come, from 0 to 1, and when it last moved.
    slide: f32,
    moved: Instant,
}

impl Ui {
    fn covered(&self) -> bool {
        self.menu || self.slide > 0.0
    }
    fn latest(&self) -> Option<Version> {
        match self.update {
            Update::None => None,
            Update::Available(version) | Update::Installing(version) | Update::Failed(version) => Some(version),
        }
    }

    fn shows(&self, id: usize) -> bool {
        if let Some(answer) = self.popup {
            return answer.has(id);
        }
        if self.covered() {
            // While it moves, there is only a picture of it.
            return self.menu && self.slide >= 1.0 && in_menu(id);
        }
        self.shows_in(&self.view, id)
    }

    fn shows_in(&self, view: &View, id: usize) -> bool {
        let install = matches!(self.update, Update::Available(_) | Update::Failed(_));
        view.has(id) && (id != INSTALL || install)
    }
}

thread_local! {
    static OSD_WINDOW: Cell<HWND> = Cell::default();
    static CANVAS: RefCell<Option<Canvas>> = const { RefCell::new(None) };
    // Never borrow it across a call that sends messages: those come back to this window.
    static UI: RefCell<Ui> = RefCell::new(Ui {
        view: View::Main, config: Config::load(), detecting: false, capturing: false, taken: false, update: Update::None, checking: false, popup: None,
        menu: false, slide: 0.0, moved: Instant::now(),
    });
    static EDIT_FONT: Cell<HFONT> = Cell::default();
    static CARD_BRUSH: HBRUSH = unsafe { CreateSolidBrush(CARD) };
    static DRAGS_SCROLLBAR: Cell<bool> = const { Cell::new(false) };
}

fn in_menu(id: usize) -> bool {
    id < NATIVE || [LINK, CHECK].contains(&id)
}

impl Answer {
    /// Whether the pop-up has this button.
    fn has(self, id: usize) -> bool {
        match self {
            Answer::Newer(_) => [NOT_NOW, UPDATE_NOW].contains(&id),
            _ => id == CLOSE,
        }
    }
}

fn bounds(id: usize) -> D2D_RECT_F {
    let third = |column: usize, top, height| {
        let width = (CONTENT - 2.0 * GAP) / 3.0;
        area(LEFT + column as f32 * (width + GAP), top, width, height)
    };
    match id {
        NATIVE | ENABLED => area(LEFT, 64.0, CONTENT, 52.0),
        MENU => area(LEFT - 8.0, 14.0, 36.0, 36.0),
        TAB..NATIVE => area(12.0, 64.0 + (id - TAB) as f32 * 44.0, MENU_WIDTH - 24.0, 40.0),
        LAYOUT..ACCENT => {
            let (column, row) = ((id - LAYOUT) % 3, (id - LAYOUT) / 3);
            third(column, 128.0 + row as f32 * 96.0, 88.0)
        }
        ACCENT => area(LEFT + CONTENT - 444.0, 318.0, 232.0, 32.0),
        SAME => area(LEFT + CONTENT - 200.0, 318.0, 200.0, 32.0),
        SAME_KEYS => area(LEFT + CONTENT - 200.0, 328.0, 200.0, 32.0),
        COLOR..FONT => {
            let width = (CONTENT - 3.0 * GAP) / 4.0;
            area(LEFT + (id - COLOR) as f32 * (width + GAP), 354.0, width, 52.0)
        }
        FONT => area(LEFT, 414.0, CONTENT, 40.0),
        STARTUP | RESET => {
            let width = (CONTENT - GAP) / 2.0;
            area(LEFT + (id - STARTUP) as f32 * (width + GAP), 608.0, width, 32.0)
        }

        KEEP => area(LEFT, 128.0, CONTENT, 52.0),
        SHORTCUT => area(LEFT, 192.0, CONTENT, 52.0),
        POSITION => area(LEFT, 484.0, CONTENT, OPTION),
        AUTO => area(LEFT, 540.0, CONTENT, 52.0),

        LOCK_STYLE..SAME_EFFECT => third(id - LOCK_STYLE, 128.0, 100.0),
        SAME_EFFECT => area(LEFT + CONTENT - 270.0, 232.0, 270.0, 32.0),
        EFFECT => area(LEFT, 268.0, CONTENT, OPTION),
        LOCK_COLOR..DETECT => third(id - LOCK_COLOR, 366.0, 60.0),
        DETECT => area(LEFT, 446.0, CONTENT, 52.0),

        DISPLAY | LIQUID | MEDIA_TIME => {
            let r = field(id);
            area(r.left + 12.0, r.top + 10.0, 52.0, 20.0)
        }

        RESET_DISPLAY | RESET_LIQUID | RESET_MEDIA => {
            let r = field(id - RESET_DISPLAY + DISPLAY);
            area(r.left - 44.0, r.top + 2.0, 36.0, 36.0)
        }

        LINK => area(12.0, 582.0, MENU_WIDTH - 24.0, 28.0),
        CHECK => area(12.0, 620.0, MENU_WIDTH - 24.0, 40.0),
        INSTALL => area(LEFT + CONTENT - 96.0, 643.0, 96.0, 26.0),

        NOT_NOW => area(POPUP.left + 24.0, POPUP.bottom - 60.0, 160.0, 36.0),
        UPDATE_NOW => area(POPUP.right - 184.0, POPUP.bottom - 60.0, 160.0, 36.0),
        CLOSE => area((WIDTH - 160.0) / 2.0, POPUP.bottom - 60.0, 160.0, 36.0),

        PAD => area(LEFT, PICKER_TOP, PAD_WIDTH, 276.0),
        HUE => area(LEFT, 520.0, PAD_WIDTH, 28.0),
        HEX => area(SIDE + 16.0, PICKER_TOP + 12.0, WIDTH - LEFT - SIDE - 32.0, 20.0),
        PRESET..SEARCH => {
            let (column, row) = ((id - PRESET) % 4, (id - PRESET) / 4);
            area(SIDE + column as f32 * 46.0, 316.0 + row as f32 * 46.0, 38.0, 38.0)
        }

        SEARCH => area(LEFT + 72.0, PICKER_TOP + 12.0, CONTENT - 88.0, 20.0),
        LIST => area(LEFT, 284.0, CONTENT, ROW * FontPicker::ROWS as f32 + 2.0 * LIST_PADDING),
        PREVIOUS_FACE => area(LEFT + CONTENT - 268.0, 534.0, 36.0, 36.0),
        NEXT_FACE => area(LEFT + CONTENT - 44.0, 534.0, 36.0, 36.0),

        CANCEL => area(LEFT + CONTENT - 252.0, 610.0, 120.0, 34.0),
        _ => area(LEFT + CONTENT - 120.0, 610.0, 120.0, 34.0),
    }
}

/// The card around a text field.
fn field(id: usize) -> D2D_RECT_F {
    match id {
        HEX => area(SIDE, PICKER_TOP, WIDTH - LEFT - SIDE, 44.0),
        DISPLAY | LIQUID | MEDIA_TIME => area(LEFT + CONTENT - 122.0, 82.0 + (id - DISPLAY) as f32 * 88.0, 106.0, 40.0),
        _ => area(LEFT, PICKER_TOP, CONTENT, 44.0),
    }
}

impl View {
    fn has(&self, id: usize) -> bool {
        if id == INSTALL {
            // Below every tab, but not below the pickers.
            return self.has(MENU);
        }
        match self {
            View::Main => id == MENU || (NATIVE..=RESET).contains(&id) || id == POSITION,
            View::Mic => {
                id == MENU || id == ENABLED || (SAME_KEYS..DETECT).contains(&id) || (KEEP..=POSITION).contains(&id)
            }
            View::Game => id == MENU || id == ENABLED,
            View::Media | View::Brightness => {
                id == MENU
                    || (LAYOUT..ACCENT).contains(&id)
                    || (SAME..FONT).contains(&id)
                    || id == ENABLED
                    || id == POSITION
                    || id == AUTO && matches!(self, View::Media)
            }
            View::Lock(lock) => {
                id == MENU || (ENABLED..DETECT).contains(&id) || (id == DETECT && *lock == locks::FN)
            }
            View::Time => id == MENU || (DISPLAY..INSTALL).contains(&id),

            View::Color(..) => (PAD..SEARCH).contains(&id) || id >= CANCEL,
            View::Font(_) => id >= SEARCH,
        }
    }
}

/// The text that screen readers announce.
fn caption(id: usize, ui: &Ui) -> String {
    let config = &ui.config;
    let popup = || ui.popup.map_or(String::new(), |answer| message(answer).join(". "));
    let on_off = |name: &str, on| format!("{name}, {}", if on { "ligado" } else { "desligado" });
    match (id, &ui.view) {
        (MENU, _) if ui.menu => "Fechar o menu".into(),
        (MENU, _) => "Abrir o menu".into(),
        (TAB..NATIVE, view) => {
            let selected = if id - TAB == tab(view) { ", selecionado" } else { "" };
            format!("{}{selected}", tab_name(id - TAB))
        }
        (SAME | SAME_KEYS, _) => on_off("Mesmas cores em tudo", config.same_colors),
        (ENABLED, View::Media) => on_off("Mostrar a multimídia", config.media.enabled),
        (LAYOUT..ACCENT, View::Media) => {
            let selected = if id - LAYOUT == config.media.layout { ", selecionado" } else { "" };
            format!("Layout {}{selected}", DESIGNS[id - LAYOUT].name)
        }
        (ENABLED, View::Mic) => on_off("Mostrar e controlar o microfone", config.mic.enabled),
        (ENABLED, View::Game) => on_off("Modo Jogo", config.game_mode),
        (AUTO, _) => on_off("Mostrar ao tocar, pausar ou trocar de mídia", config.media.auto),
        (KEEP, _) => on_off("Manter na tela enquanto estiver mudo", config.mic.keep),
        (SHORTCUT, _) => format!("Atalho para silenciar ou ativar, {}", shortcut_state(ui)),
        (POSITION, view) => format!("Posição na tela: {}. Alterar", POSITIONS[chosen(config, tab(view), id)]),
        (ENABLED, View::Brightness) => on_off("Mostrar o brilho", config.brightness.enabled),
        (NATIVE, _) => on_off("Usar o layout do Glint", !config.native_volume),
        (ENABLED, View::Lock(i)) => {
            on_off(&format!("Mostrar o {}", locks::NAMES[*i]), config.locks[*i].enabled)
        }
        (LOCK_STYLE..SAME_EFFECT, View::Lock(i)) => {
            let selected = if id - LOCK_STYLE == config.locks[*i].style { ", selecionado" } else { "" };
            format!("Estilo {}{selected}", LOCK_STYLES[id - LOCK_STYLE].name)
        }
        (SAME_EFFECT, _) => on_off("Mesmo efeito em todas as teclas", config.same_effect),
        (EFFECT, View::Lock(_)) => format!("Efeito ao pressionar: {}. Alterar", EFFECTS[chosen(config, tab(&ui.view), id)]),
        (COLOR..FONT | LOCK_COLOR..DETECT, view) if view.has(id) => {
            let tab = tab(view);
            format!("Cor: {}, {}", color_name(tab, id), hex(shown_color(config, tab, id)))
        }
        (DETECT, View::Lock(_)) => format!("Tecla Fn Lock, {}", detection(ui)),
        (LAYOUT..ACCENT, view) => {
            let (layouts, chosen) = design(config, tab(view));
            let selected = if id - LAYOUT == chosen { ", selecionado" } else { "" };
            format!("Layout {}{selected}", layouts[id - LAYOUT].name)
        }
        (ACCENT, _) if config.accent => "Usar a cor de destaque do Windows, ligado".into(),
        (ACCENT, _) => "Usar a cor de destaque do Windows, desligado".into(),
        (FONT, _) => format!("Fonte: {}", font_name(config)),
        (STARTUP, _) if config::starts_with_windows() => "Iniciar com o Windows, ligado".into(),
        (STARTUP, _) => "Iniciar com o Windows, desligado".into(),
        (RESET, _) => "Restaurar padrão".into(),
        (PAD, View::Color(_, c)) => {
            format!("Saturação {:.0}%, brilho {:.0}%", c.saturation * 100.0, c.value * 100.0)
        }
        (HUE, View::Color(_, c)) => format!("Matiz {:.0} graus", c.hue * 360.0),

        (RESET_DISPLAY, _) => format!("Restaurar o tempo de exibição, {} ms", Config::default().display_ms),
        (RESET_LIQUID, _) => format!("Restaurar o tempo do efeito, {} ms", Config::default().liquid_ms),
        (RESET_MEDIA, _) => format!("Restaurar o tempo da multimídia, {} ms", Config::default().media_ms),
        (INSTALL, _) => "Instalar a nova versão".into(),
        // Only this text reaches a screen reader, so it has all that the menu tells about the program.
        (LINK, _) => {
            let version = update::name(update::current());
            format!("Glint {version}, de {AUTHOR}. Abrir o repositório, github.com/{}", update::REPOSITORY)
        }
        (CHECK, _) => check_name(ui).into(),
        (NOT_NOW, _) => "Cancelar".into(),
        (UPDATE_NOW, _) => format!("{} Atualizar agora", popup()),
        (CLOSE, _) => format!("{} OK", popup()),
        (HEX | SEARCH, _) => String::new(),
        (PRESET..SEARCH, _) => format!("Sugestão {}", hex(COLORREF(PRESETS[id - PRESET]))),
        (LIST, View::Font(p)) => format!("Fontes, {}", p.family.map_or("nenhuma", |i| &p.families[i].name)),
        (PREVIOUS_FACE, View::Font(p)) => format!("Estilo anterior, atual {}", face_name(p)),
        (NEXT_FACE, View::Font(p)) => format!("Próximo estilo, atual {}", face_name(p)),
        (CANCEL, _) => "Cancelar".into(),
        (APPLY, _) => "Aplicar".into(),
        _ => String::new(),
    }
}

fn check_name(ui: &Ui) -> &'static str {
    if ui.checking { "Verificando…" } else { "Verificar atualizações" }
}

/// The title and the text of the pop-up.
fn message(answer: Answer) -> [String; 2] {
    let current = update::name(update::current());
    match answer {
        Answer::Newer(new) => {
            ["Nova atualização disponível".into(), format!("Versão {}. Você tem a {current}.", update::name(new))]
        }
        Answer::UpToDate => {
            ["Sem atualizações disponíveis".into(), format!("Você já tem a versão mais recente, {current}.")]
        }
        Answer::Failed => {
            ["Não foi possível verificar".into(), "Confira sua conexão com a internet e tente de novo.".into()]
        }
    }
}

fn tab_name(tab: usize) -> &'static str {
    match tab {
        VOLUME_TAB => "Volume",
        MEDIA_TAB => "Multimídia",
        BRIGHTNESS_TAB => "Brilho",
        MIC_TAB => "Microfone",
        GAME_TAB => "Modo Jogo",
        TIME_TAB => "Tempo",

        _ => locks::NAMES[tab - FIRST_LOCK_TAB],
    }
}

/// The layouts to choose from in the tab of the brightness or else of the volume,
/// and the index of the chosen one.
fn design(config: &Config, tab: usize) -> (&'static [Layout; 6], usize) {
    if tab == BRIGHTNESS_TAB {
        (&BRIGHTNESS_LAYOUTS, config.brightness.layout)
    } else {
        (&LAYOUTS, config.layout)
    }
}

/// The color that one of the color controls of a tab shows.
fn shown_color(config: &Config, tab: usize, id: usize) -> COLORREF {
    match tab {
        VOLUME_TAB => config.shown_colors()[id - COLOR],
        MEDIA_TAB => config.shown_media()[id - COLOR],
        BRIGHTNESS_TAB => config.shown_brightness()[id - COLOR],
        MIC_TAB => config.shown_mic()[id - LOCK_COLOR],
        _ => config.shown_lock(tab - FIRST_LOCK_TAB).colors[id - LOCK_COLOR],
    }
}

/// The option of a select, POSITION or EFFECT, that is chosen in a tab.
fn chosen(config: &Config, tab: usize, id: usize) -> usize {
    if id == EFFECT { config.locks[tab - FIRST_LOCK_TAB].effect } else { *place(&mut { *config }, tab) }
}

/// The position that the user edits in a tab, as an index in `POSITIONS`.
fn place(config: &mut Config, tab: usize) -> &mut usize {
    match tab {
        MEDIA_TAB => &mut config.media.position,
        BRIGHTNESS_TAB => &mut config.brightness.position,
        MIC_TAB => &mut config.mic.position,
        _ => &mut config.position,
    }
}

/// The tab that a view belongs to.
fn tab(view: &View) -> usize {
    match view {
        View::Main | View::Font(_) => VOLUME_TAB,
        View::Media => MEDIA_TAB,
        View::Brightness => BRIGHTNESS_TAB,
        View::Mic => MIC_TAB,
        View::Game => GAME_TAB,
        View::Lock(lock) => FIRST_LOCK_TAB + lock,
        View::Time => TIME_TAB,

        View::Color(index, _) => match *index {
            MEDIA_COLOR.. => MEDIA_TAB,
            MIC_COLOR.. => MIC_TAB,
            FIRST_LOCK_COLOR.. => FIRST_LOCK_TAB + (index - FIRST_LOCK_COLOR) / LOCK_COLOR_NAMES.len(),
            index if index < COLOR_NAMES.len() => VOLUME_TAB,
            _ => BRIGHTNESS_TAB,
        },
    }
}

/// The control that opens the picker for a color, as in `Config::color`.
fn color_control(index: usize) -> usize {
    match index {
        MEDIA_COLOR.. => COLOR + index - MEDIA_COLOR,
        FIRST_LOCK_COLOR.. => LOCK_COLOR + (index - FIRST_LOCK_COLOR) % LOCK_COLOR_NAMES.len(),
        _ => COLOR + index % COLOR_NAMES.len(),
    }
}

/// The name of one of the color controls of a tab.
fn color_name(tab: usize, id: usize) -> &'static str {
    match id {
        COLOR..FONT => COLOR_NAMES[id - COLOR],
        LOCK_COLOR if tab == MIC_TAB => "Mudo",
        _ => LOCK_COLOR_NAMES[id - LOCK_COLOR],
    }
}

fn detection(ui: &Ui) -> &'static str {
    match ui.detecting {
        true => "Ligue o Fn Lock agora…",
        false if ui.config.fn_key != 0 => "Detectada. Detectar de novo",
        false => "Detectar",
    }
}

fn shortcut_state(ui: &Ui) -> String {
    match (ui.capturing, ui.taken) {
        (true, true) => "Em uso por outro programa. Pressione outro…".into(),
        (true, _) => "Pressione o atalho…".into(),
        _ => shortcut_name(ui.config.mic.shortcut),
    }
}

/// The name of a shortcut, as in `Mic::shortcut`.
fn shortcut_name(shortcut: u32) -> String {
    let key = shortcut >> 8;
    if key == 0 {
        return "Nenhum".into();
    }
    let modifiers = [(MOD_CONTROL, "Ctrl + "), (MOD_ALT, "Alt + "), (MOD_SHIFT, "Shift + "), (MOD_WIN, "Win + ")];
    let used = modifiers.iter().filter(|(modifier, _)| shortcut & modifier.0 != 0).map(|(_, name)| *name);
    let mut name = [0; 64];
    let length = unsafe {
        let scan = MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX);
        // Bit 24 tells the arrows and their neighbors from the numeric keypad.
        GetKeyNameTextW(((scan & 0xFF) << 16 | ((scan > 0xFF) as u32) << 24) as i32, &mut name)
    };
    let name = if length > 0 { String::from_utf16_lossy(&name[..length as usize]) } else { format!("Tecla {key}") };
    used.collect::<String>() + &name
}

/// Whether these keys can be a shortcut without getting in the way of typing.
fn is_shortcut(modifiers: HOT_KEY_MODIFIERS, key: VIRTUAL_KEY) -> bool {
    let alone = (VK_F1.0..=VK_F24.0).contains(&key.0) || [VK_PAUSE, VK_INSERT].contains(&key);
    alone || (modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN)).0 != 0
}

/// Takes the next key as the shortcut of the microphone, if the user asked for it.
fn capture(hwnd: HWND, message: &MSG) -> Result<bool> {
    if !UI.with_borrow(|ui| ui.capturing) || ![WM_KEYDOWN, WM_SYSKEYDOWN].contains(&message.message) {
        return Ok(false);
    }
    let key = VIRTUAL_KEY(message.wParam.0 as u16);
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    for (held, modifier) in [
        (down(VK_CONTROL), MOD_CONTROL), (down(VK_MENU), MOD_ALT), (down(VK_SHIFT), MOD_SHIFT),
        (down(VK_LWIN) || down(VK_RWIN), MOD_WIN),
    ] {
        if held {
            modifiers |= modifier;
        }
    }
    let shortcut = match key {
        VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN => return Ok(true),
        VK_ESCAPE | VK_TAB if modifiers.0 & !MOD_SHIFT.0 == 0 => {
            UI.with_borrow_mut(|ui| (ui.capturing, ui.taken) = (false, false));
            refresh(hwnd);
            // Tab still goes to the next control.
            return Ok(key == VK_ESCAPE);
        }
        VK_BACK | VK_DELETE if modifiers.0 == 0 => 0,
        _ if !is_shortcut(modifiers, key) => return Ok(true),
        _ => {
            unsafe {
                if RegisterHotKey(Some(hwnd), 1, modifiers, key.0 as u32).is_err() {
                    UI.with_borrow_mut(|ui| ui.taken = true);
                    refresh(hwnd);
                    return Ok(true);
                }
                _ = UnregisterHotKey(Some(hwnd), 1);
            }
            (key.0 as u32) << 8 | modifiers.0
        }
    };
    let mut config = UI.with_borrow(|ui| ui.config);
    config.mic.shortcut = shortcut;
    config.save()?;
    unsafe { PostMessageW(Some(OSD_WINDOW.get()), WM_CONFIG, WPARAM(MIC_TAB), LPARAM(0))? };
    open_view(hwnd, View::Mic, SHORTCUT);
    Ok(true)
}

fn hex(color: COLORREF) -> String {
    format!("#{:06X}", color.0.swap_bytes() >> 8)
}

fn parse_hex(text: &str) -> Option<COLORREF> {
    let digits = text.trim().trim_start_matches('#');
    // from_str_radix would also take a sign.
    let valid = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| COLORREF(u32::from_str_radix(digits, 16).unwrap().swap_bytes() >> 8))
}

fn font_name(config: &Config) -> String {
    let name = &config.font.lfFaceName;
    String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())])
}

fn face_name(picker: &FontPicker) -> &str {
    picker.faces.get(picker.face).map_or("", |f| &f.name)
}

/// Shows the panel until the user closes it, or brings an open one to the front.
pub fn run(osd_window: HWND) -> Result<()> {
    unsafe {
        if let Ok(open) = FindWindowW(CLASS, None) {
            _ = ShowWindow(open, SW_RESTORE);
            _ = SetForegroundWindow(open);
            return Ok(());
        }
        OSD_WINDOW.set(osd_window);

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: CLASS,
            hIcon: osd::icon(GetSystemMetrics(SM_CXICON)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(surface_wndproc),
            hInstance: instance,
            lpszClassName: SURFACE_CLASS,
            hCursor: LoadCursorW(None, IDC_HAND)?,
            ..Default::default()
        });

        let mut cursor = POINT::default();
        _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
        let mut frame = RECT { right: px(WIDTH, dpi), bottom: px(HEIGHT, dpi), ..Default::default() };
        AdjustWindowRectExForDpi(&mut frame, STYLE, false, WINDOW_EX_STYLE(0), dpi)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let work = info.rcWork;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0), CLASS, w!("Glint"), STYLE,
            (work.left + work.right - width) / 2, work.top.max((work.top + work.bottom - height) / 2),
            width, height, None, None, Some(instance), None,
        )?;
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(ICON.get().0 as isize)));
        // Older versions of Windows keep their usual title bar.
        let dark = BOOL(1);
        _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &BACKGROUND as *const _ as _, 4);

        for id in MENU..=APPLY {
            let (class, style) = match id {
                PAD | HUE | LIST => (SURFACE_CLASS, 0),
                HEX => (w!("EDIT"), ES_AUTOHSCROLL | ES_UPPERCASE),
                SEARCH => (w!("EDIT"), ES_AUTOHSCROLL),
                DISPLAY | LIQUID | MEDIA_TIME => (w!("EDIT"), ES_NUMBER | ES_RIGHT),
                _ => (w!("BUTTON"), BS_OWNERDRAW),
            };
            CreateWindowExW(
                WINDOW_EX_STYLE(0), class, None, WS_CHILD | WS_TABSTOP | WINDOW_STYLE(style as u32),
                0, 0, 0, 0, Some(hwnd), Some(HMENU(id as _)), Some(instance), None,
            )?;
        }
        for (id, limit) in [(HEX, 7), (SEARCH, 40), (DISPLAY, 5), (LIQUID, 5), (MEDIA_TIME, 5)] {
            SendMessageW(control(hwnd, id), EM_SETLIMITTEXT, Some(WPARAM(limit)), None);
        }
        place_controls(hwnd);
        // Show the focus ring only for whoever uses the keyboard.
        SendMessageW(hwnd, WM_CHANGEUISTATE, Some(WPARAM(UIS_INITIALIZE as usize)), None);
        _ = ShowWindow(hwnd, SW_SHOW);
        // After an update, Windows may refuse the foreground. This still puts it above the other windows.
        for order in [HWND_TOPMOST, HWND_NOTOPMOST] {
            _ = SetWindowPos(hwnd, Some(order), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        _ = SetForegroundWindow(hwnd);
        open_view(hwnd, View::Main, LAYOUT + Config::load().layout);
        update::look(hwnd, false);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match capture(hwnd, &message) {
                Ok(true) => continue,
                result => report(hwnd, result.map(|_| ())),
            }
            // Gives the panel its keyboard navigation.
            if !IsDialogMessageW(hwnd, &message).as_bool() {
                DispatchMessageW(&message);
            }
        }
        // Direct2D crashes if it is released as late as the thread locals are.
        CANVAS.set(None);
        UI.with_borrow_mut(|ui| ui.view = View::Main);
    }
    Ok(())
}

/// Closes the panel, if it is open.
pub fn close() {
    unsafe {
        if let Ok(open) = FindWindowW(CLASS, None) {
            _ = PostMessageW(Some(open), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn px(value: f32, dpi: u32) -> i32 {
    (value * dpi as f32 / 96.0) as i32
}

fn px_rect(r: D2D_RECT_F, dpi: u32) -> RECT {
    RECT { left: px(r.left, dpi), top: px(r.top, dpi), right: px(r.right, dpi), bottom: px(r.bottom, dpi) }
}

fn control(hwnd: HWND, id: usize) -> HWND {
    unsafe { GetDlgItem(Some(hwnd), id as i32) }.unwrap_or_default()
}

fn text_of(hwnd: HWND, id: usize) -> String {
    let mut text = [0; 256];
    let length = unsafe { GetWindowTextW(control(hwnd, id), &mut text) };
    String::from_utf16_lossy(&text[..length as usize])
}

/// Fits the controls to the scale of the monitor.
fn place_controls(hwnd: HWND) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let font = CreateFontW(
            -px(14.0, dpi), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        for id in MENU..=APPLY {
            let r = px_rect(bounds(id), dpi);
            _ = MoveWindow(control(hwnd, id), r.left, r.top, r.right - r.left, r.bottom - r.top, true);
        }
        for id in FIELDS {
            SendMessageW(control(hwnd, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        _ = DeleteObject(EDIT_FONT.replace(font).into());
    }
    CANVAS.set(None);
}

/// Switches to another view and focuses one of its controls.
fn open_view(hwnd: HWND, view: View, focus: usize) {
    UI.with_borrow_mut(|ui| {
        ui.config = Config::load();
        ui.view = view;
        ui.detecting = false;
        (ui.capturing, ui.taken) = (false, false);
    });
    CANVAS.set(None);
    unsafe { _ = SetWindowTextW(control(hwnd, SEARCH), w!("")) };
    show_controls(hwnd, focus);
}

/// Shows the controls that belong on screen now, and focuses one of them.
fn show_controls(hwnd: HWND, focus: usize) {
    unsafe {
        let shown = |id| UI.with_borrow(|ui| ui.shows(id));
        // Show first and hide last, so that the focus always has somewhere to be.
        for id in (MENU..=APPLY).filter(|&id| shown(id)) {
            _ = ShowWindow(control(hwnd, id), SW_SHOWNA);
        }
        _ = SetFocus(Some(if shown(focus) { control(hwnd, focus) } else { hwnd }));
        for id in (MENU..=APPLY).filter(|&id| !shown(id)) {
            _ = ShowWindow(control(hwnd, id), SW_HIDE);
        }
    }
    refresh(hwnd);
}

/// Slides the menu in or out.
fn set_menu(hwnd: HWND, open: bool) {
    UI.with_borrow_mut(|ui| {
        ui.menu = open;
        ui.moved = Instant::now();
        // Covered from the start, so that the controls hide before anything moves.
        ui.slide = ui.slide.max(f32::EPSILON);
    });
    show_controls(hwnd, MENU);
    unsafe { SetTimer(Some(hwnd), MENU_TIMER, 10, None) };
}

fn move_menu(hwnd: HWND) {
    let focus = UI.with_borrow_mut(|ui| {
        let step = ui.moved.elapsed().as_secs_f32() * 1000.0 / MENU_MS;
        ui.moved = Instant::now();
        ui.slide = (ui.slide + if ui.menu { step } else { -step }).clamp(0.0, 1.0);
        let arrived = ui.slide == if ui.menu { 1.0 } else { 0.0 };
        arrived.then(|| if ui.menu { TAB + tab(&ui.view) } else { MENU })
    });
    unsafe {
        if let Some(focus) = focus {
            _ = KillTimer(Some(hwnd), MENU_TIMER);
            show_controls(hwnd, focus);
            refresh(hwnd);
        }
        _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Updates the texts and draws everything again.
fn refresh(hwnd: HWND) {
    update_captions(hwnd, MENU..=APPLY);
    update_hex(hwnd);
    for id in [DISPLAY, LIQUID, MEDIA_TIME] {
        let current = UI.with_borrow_mut(|ui| *time(&mut ui.config, id).0);
        if text_of(hwnd, id).parse() != Ok(current) {
            unsafe { _ = SetWindowTextW(control(hwnd, id), &HSTRING::from(current.to_string())) };
        }
    }
    unsafe { _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN) };
}

fn update_captions(hwnd: HWND, ids: impl Iterator<Item = usize>) {
    for id in ids.filter(|id| !FIELDS.contains(id)) {
        let text = UI.with_borrow(|ui| caption(id, ui));
        // A button draws itself again for each new text, even if it is the same.
        if text != text_of(hwnd, id) {
            unsafe { _ = SetWindowTextW(control(hwnd, id), &HSTRING::from(text)) };
        }
    }
}

/// The setting that a time field edits, and what it can be.
fn time(config: &mut Config, id: usize) -> (&mut u32, RangeInclusive<u32>) {
    match id {
        DISPLAY => (&mut config.display_ms, DISPLAY_MS),
        LIQUID => (&mut config.liquid_ms, LIQUID_MS),
        _ => (&mut config.media_ms, MEDIA_MS),
    }
}

/// Saves the typed time. While the user still types, only a valid one counts;
/// afterwards the nearest valid one replaces it, or the current one if the field is empty.
fn edit_time(hwnd: HWND, id: usize, finished: bool) -> Result<()> {
    let typed = text_of(hwnd, id).parse::<u32>().ok();
    let config = UI.with_borrow_mut(|ui| {
        let (value, range) = time(&mut ui.config, id);
        let typed = typed.map(|ms| if finished { ms.clamp(*range.start(), *range.end()) } else { ms });
        let new = typed.filter(|ms| range.contains(ms) && ms != value)?;
        *value = new;
        Some(ui.config)
    });
    if let Some(config) = config {
        config.save()?;
        let shown = if id == MEDIA_TIME { MEDIA_TAB } else { TIME_TAB };
        unsafe { PostMessageW(Some(OSD_WINDOW.get()), WM_CONFIG, WPARAM(shown), LPARAM(0))? };
    }
    // Also when saved, because the button beside the field shows whether the time is the default.
    if finished || config.is_some() {
        refresh(hwnd);
    }
    Ok(())
}

/// Shows the current color in the text field, unless that is what is typed there.
fn update_hex(hwnd: HWND) {
    let color = UI.with_borrow_mut(|ui| match ui.view {
        View::Color(index, _) => Some(*ui.config.color(index)),
        _ => None,
    });
    if color.is_some() && parse_hex(&text_of(hwnd, HEX)) != color {
        unsafe { _ = SetWindowTextW(control(hwnd, HEX), &HSTRING::from(hex(color.unwrap()))) };
    }
}

/// Changes the color being edited, in the draft only.
fn edit_color(hwnd: HWND, change: impl FnOnce(&mut Hsv)) {
    UI.with_borrow_mut(|ui| {
        if let View::Color(index, color) = &mut ui.view {
            change(color);
            *ui.config.color(*index) = colorref(color.rgb());
        }
    });
    update_captions(hwnd, PAD..=HUE);
    update_hex(hwnd);
    // Not the other controls: this runs for each mouse movement.
    unsafe {
        for window in [hwnd, control(hwnd, PAD), control(hwnd, HUE)] {
            _ = InvalidateRect(Some(window), None, false);
        }
    }
}

/// Changes the font picker, and the font in the draft if the selection moved.
fn edit_font(hwnd: HWND, change: impl FnOnce(&mut FontPicker) -> Result<()>) -> Result<()> {
    let mut selected = false;
    let result = UI.with_borrow_mut(|ui| {
        let View::Font(picker) = &mut ui.view else { return Ok(()) };
        let before = (picker.family, picker.face);
        change(picker)?;
        if before != (picker.family, picker.face)
            && let Some(font) = picker.logfont()
        {
            ui.config.font = font;
            CANVAS.set(None);
            selected = true;
        }
        Ok(())
    });
    if selected {
        refresh(hwnd);
    } else {
        // Scrolling and searching only change the list.
        unsafe { _ = InvalidateRect(Some(control(hwnd, LIST)), None, false) };
    }
    result
}

fn set_update(hwnd: HWND, update: Update) {
    let shown = UI.with_borrow_mut(|ui| {
        ui.update = update;
        ui.shows(INSTALL)
    });
    unsafe {
        let button = control(hwnd, INSTALL);
        if !shown && GetFocus() == button {
            _ = SetFocus(Some(control(hwnd, MENU)));
        }
        _ = ShowWindow(button, if shown { SW_SHOWNA } else { SW_HIDE });
    }
    refresh(hwnd);
}

/// The view that a tab opens.
fn tab_view(tab: usize) -> View {
    match tab {
        VOLUME_TAB => View::Main,
        MEDIA_TAB => View::Media,
        BRIGHTNESS_TAB => View::Brightness,
        MIC_TAB => View::Mic,
        GAME_TAB => View::Game,
        TIME_TAB => View::Time,

        _ => View::Lock(tab - FIRST_LOCK_TAB),
    }
}

/// Opens the picker for a color that `Config::same_colors` can replace.
/// Choosing one of those separates them all, starting from what was on screen.
fn open_own_color(hwnd: HWND, mut config: Config, index: usize) {
    if config.same_colors {
        config.separate_colors();
    }
    open_view(hwnd, View::Color(index, Hsv::from_rgb(rgb(*config.color(index)))), PAD);
    UI.with_borrow_mut(|ui| ui.config = config);
    refresh(hwnd);
}

/// Opens the list of a select, POSITION or EFFECT, and waits for the choice.
/// It is a menu of Windows, so the keyboard and screen readers work as usual.
fn select(hwnd: HWND, id: usize) -> Result<Option<usize>> {
    let current = UI.with_borrow(|ui| chosen(&ui.config, tab(&ui.view), id));
    let names: &[&str] = if id == EFFECT { &EFFECTS } else { &POSITIONS };
    unsafe {
        let menu = CreatePopupMenu()?;
        let fill = || -> Result<()> {
            SetMenuInfo(menu, &MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND, hbrBack: CARD_BRUSH.with(|brush| *brush),
                ..Default::default()
            })?;
            for (i, name) in names.iter().enumerate() {
                // `paint_option` draws it. The text is for screen readers.
                let name = HSTRING::from(*name);
                InsertMenuItemW(menu, i as u32, true, &MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING | MIIM_DATA,
                    fType: MFT_OWNERDRAW,
                    fState: if i == current { MFS_CHECKED } else { MFS_UNCHECKED },
                    // 0 means that the user chose nothing.
                    wID: i as u32 + 1,
                    dwItemData: id,
                    dwTypeData: PWSTR(name.as_ptr() as _),
                    ..Default::default()
                })?;
            }
            Ok(())
        };
        let filled = fill();
        let button = control(hwnd, id);
        let mut around = TPMPARAMS { cbSize: size_of::<TPMPARAMS>() as u32, ..Default::default() };
        _ = GetWindowRect(button, &mut around.rcExclude);
        let r = around.rcExclude;
        let flags = (TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL).0;
        let choice = if filled.is_ok() { TrackPopupMenuEx(menu, flags, r.left, r.bottom, hwnd, Some(&around)).0 } else { 0 };
        _ = DestroyMenu(menu);
        // A click on the select closes the list. Without this, it would also open it again.
        _ = PeekMessageW(&mut MSG::default(), Some(button), WM_LBUTTONDOWN, WM_LBUTTONDBLCLK, PM_REMOVE);
        filled.map(|_| (choice as usize).checked_sub(1))
    }
}

fn click(hwnd: HWND, id: usize) -> Result<()> {
    let mut config = UI.with_borrow(|ui| ui.config);
    let current = UI.with_borrow(|ui| tab(&ui.view));
    match id {
        MENU => {
            set_menu(hwnd, !UI.with_borrow(|ui| ui.menu));
            return Ok(());
        }
        TAB..NATIVE => {
            open_view(hwnd, tab_view(id - TAB), id);
            set_menu(hwnd, false);
            return Ok(());
        }
        NATIVE => config.native_volume = !config.native_volume,
        SAME | SAME_KEYS => config.same_colors = !config.same_colors,
        ENABLED if current == MIC_TAB => config.mic.enabled = !config.mic.enabled,
        ENABLED if current == GAME_TAB => config.game_mode = !config.game_mode,
        KEEP => config.mic.keep = !config.mic.keep,
        AUTO => config.media.auto = !config.media.auto,
        SHORTCUT => {
            UI.with_borrow_mut(|ui| (ui.capturing, ui.taken) = (!ui.capturing, false));
            refresh(hwnd);
            return Ok(());
        }
        ENABLED if current == MEDIA_TAB => config.media.enabled = !config.media.enabled,
        LAYOUT..ACCENT if current == MEDIA_TAB => config.media.layout = id - LAYOUT,
        POSITION | EFFECT => {
            let Some(choice) = select(hwnd, id)? else { return Ok(()) };
            // Fn Lock may have been detected meanwhile.
            config = UI.with_borrow(|ui| ui.config);
            if id == EFFECT {
                config.set_effect(current - FIRST_LOCK_TAB, choice);
            } else {
                *place(&mut config, current) = choice;
            }
        }
        ENABLED if current == BRIGHTNESS_TAB => config.brightness.enabled = !config.brightness.enabled,
        LAYOUT..ACCENT if current != MEDIA_TAB => {
            let (layouts, chosen) = design(&config, current);
            let layout = id - LAYOUT;
            // Each layout has its usual position, unless the user chose another.
            let position = place(&mut config, current);
            if *position == layouts[chosen].home() {
                *position = layouts[layout].home();
            }
            *(if current == BRIGHTNESS_TAB { &mut config.brightness.layout } else { &mut config.layout }) = layout;
        }
        COLOR..FONT if current == BRIGHTNESS_TAB => {
            open_own_color(hwnd, config, COLOR_NAMES.len() + id - COLOR);
            return Ok(());
        }
        COLOR..FONT if current == MEDIA_TAB => {
            open_own_color(hwnd, config, MEDIA_COLOR + id - COLOR);
            return Ok(());
        }
        LOCK_COLOR..DETECT if current == MIC_TAB => {
            open_own_color(hwnd, config, MIC_COLOR + id - LOCK_COLOR);
            return Ok(());
        }
        ENABLED..DETECT if (FIRST_LOCK_TAB..TIME_TAB).contains(&current) => {
            let index = current - FIRST_LOCK_TAB;
            let lock = &mut config.locks[index];
            match id {
                SAME_EFFECT => {
                    config.same_effect = !config.same_effect;
                    // The others take the effect of this key.
                    config.set_effect(index, config.locks[index].effect);
                }
                ENABLED => lock.enabled = !lock.enabled,
                LOCK_STYLE..SAME_EFFECT => lock.style = id - LOCK_STYLE,
                _ => {
                    let index = FIRST_LOCK_COLOR + index * 3 + id - LOCK_COLOR;
                    open_own_color(hwnd, config, index);
                    return Ok(());
                }
            }
        }
        DETECT => {
            locks::listen(hwnd, true)?;
            UI.with_borrow_mut(|ui| ui.detecting = !ui.detecting);
            refresh(hwnd);
            return Ok(());
        }

        COLOR..FONT => {
            let index = id - COLOR;
            open_view(hwnd, View::Color(index, Hsv::from_rgb(rgb(config.shown_colors()[index]))), PAD);
            if config.accent && index < 2 {
                // Choosing a level color leaves the accent color, starting from what was on screen.
                UI.with_borrow_mut(|ui| {
                    ui.config.colors = config.shown_colors();
                    ui.config.accent = false;
                });
                refresh(hwnd);
            }
            return Ok(());
        }
        ACCENT => config.accent = !config.accent,
        RESET_DISPLAY => config.display_ms = Config::default().display_ms,
        RESET_LIQUID => config.liquid_ms = Config::default().liquid_ms,
        RESET_MEDIA => config.media_ms = Config::default().media_ms,
        INSTALL => {
            if let Some(version) = UI.with_borrow(Ui::latest) {
                set_update(hwnd, Update::Installing(version));
                update::install(hwnd, version);
            }
            return Ok(());
        }
        CHECK => {
            let start = UI.with_borrow_mut(|ui| {
                let idle = !ui.checking && !matches!(ui.update, Update::Installing(_));
                ui.checking |= idle;
                idle
            });
            if start {
                update::check(hwnd);
                refresh(hwnd);
            }
            return Ok(());
        }
        NOT_NOW | CLOSE | UPDATE_NOW => {
            UI.with_borrow_mut(|ui| ui.popup = None);
            if id == UPDATE_NOW {
                // The menu covers the text that tells how it goes.
                set_menu(hwnd, false);
                return click(hwnd, INSTALL);
            }
            show_controls(hwnd, CHECK);
            refresh(hwnd);
            return Ok(());
        }
        LINK => {
            let address = HSTRING::from(format!("https://github.com/{}", update::REPOSITORY));
            let result = unsafe { ShellExecuteW(Some(hwnd), w!("open"), &address, None, None, SW_SHOWNORMAL) };
            // Up to 32, it is an error code.
            return if result.0 as usize > 32 { Ok(()) } else { Err(E_FAIL.into()) };
        }
        FONT => {
            open_view(hwnd, View::Font(FontPicker::new(&config.font)?), SEARCH);
            return Ok(());
        }
        STARTUP => {
            config::set_starts_with_windows(!config::starts_with_windows())?;
            refresh(hwnd);
            return Ok(());
        }
        // Not what the keyboard sends: that is no preference.
        RESET => config = Config { fn_key: config.fn_key, ..Config::default() },
        PRESET..SEARCH => {
            edit_color(hwnd, |color| *color = Hsv::from_rgb(rgb(COLORREF(PRESETS[id - PRESET]))));
            return Ok(());
        }
        PREVIOUS_FACE | NEXT_FACE => {
            return edit_font(hwnd, |picker| {
                picker.step_face(id == NEXT_FACE);
                Ok(())
            });
        }
        CANCEL | APPLY => {}
        _ => return Ok(()),
    }
    if id != CANCEL {
        config.save()?;
        // The display shows itself with the new look.
        let shown = if id == RESET_MEDIA { MEDIA_TAB } else { current };
        unsafe { PostMessageW(Some(OSD_WINDOW.get()), WM_CONFIG, WPARAM(shown), LPARAM(0))? };
    }
    let focus = UI.with_borrow(|ui| match ui.view {
        View::Color(index, _) => color_control(index),
        View::Font(_) => FONT,
        _ => id,
    });
    open_view(hwnd, tab_view(current), focus);
    Ok(())
}

/// Takes the pressed key as Fn Lock. The user was asked to turn it on, so from here on its state is known.
fn detect(hwnd: HWND, input: LPARAM) -> Result<()> {
    let Some(key) = locks::unknown_key(input).filter(|_| UI.with_borrow(|ui| ui.detecting)) else {
        return Ok(());
    };
    let mut config = UI.with_borrow(|ui| ui.config);
    config.fn_key = key;
    config.locks[locks::FN].enabled = true;
    config.save()?;
    config::set_fn_lock(true)?;
    unsafe { PostMessageW(Some(OSD_WINDOW.get()), WM_CONFIG, WPARAM(FIRST_LOCK_TAB + locks::FN), LPARAM(0))? };
    open_view(hwnd, View::Lock(locks::FN), DETECT);
    Ok(())
}

/// The mouse is down on a surface, at a position in 96-dpi pixels.
fn point(hwnd: HWND, id: usize, x: f32, y: f32, first: bool) -> Result<()> {
    let r = bounds(id);
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    match id {
        PAD => edit_color(hwnd, |color| {
            color.saturation = (x / width).clamp(0.0, 1.0);
            color.value = 1.0 - (y / height).clamp(0.0, 1.0);
        }),
        HUE => edit_color(hwnd, |color| color.hue = (x / width).clamp(0.0, 1.0)),
        _ => {
            if first {
                DRAGS_SCROLLBAR.set(x > width - 20.0);
            }
            return edit_font(hwnd, |picker| {
                let row = (y - LIST_PADDING) / ROW;
                if DRAGS_SCROLLBAR.get() {
                    // Centers the visible part on the mouse.
                    let rows = FontPicker::ROWS as f32;
                    picker.scroll_to((row / rows * picker.shown.len() as f32 - rows / 2.0).max(0.0) as usize);
                } else if first && (0.0..FontPicker::ROWS as f32).contains(&row) {
                    return picker.select_row(picker.top + row as usize);
                }
                Ok(())
            });
        }
    }
    Ok(())
}

/// A key went down on a surface.
fn key(hwnd: HWND, id: usize, key: VIRTUAL_KEY) -> Result<()> {
    let (x, y) = match key {
        VK_LEFT => (-1, 0),
        VK_RIGHT => (1, 0),
        VK_UP => (0, -1),
        VK_DOWN => (0, 1),
        VK_PRIOR => (0, -(FontPicker::ROWS as i32)),
        VK_NEXT => (0, FontPicker::ROWS as i32),
        VK_HOME => (0, -0xFFFF),
        VK_END => (0, 0xFFFF),
        _ => return Ok(()),
    };
    match id {
        PAD => edit_color(hwnd, |color| {
            color.saturation = (color.saturation + x as f32 * 0.02).clamp(0.0, 1.0);
            color.value = (color.value - y.clamp(-5, 5) as f32 * 0.02).clamp(0.0, 1.0);
        }),
        HUE => edit_color(hwnd, |color| color.hue = (color.hue + (x - y.signum()) as f32 / 120.0).clamp(0.0, 1.0)),
        _ => {
            return edit_font(hwnd, |picker| {
                let last = picker.shown.len().saturating_sub(1) as i32;
                let row = picker.row().map_or(0, |row| (row as i32 + y).clamp(0, last));
                picker.select_row(row as usize)
            });
        }
    }
    Ok(())
}

/// Draws on the panel's canvas and copies `rect`, in real pixels, to the top left of `dc`.
fn draw(hwnd: HWND, dc: HDC, rect: RECT, paint: impl FnOnce(&Canvas, &Ui)) -> Result<()> {
    UI.with_borrow(|ui| {
        CANVAS.with_borrow_mut(|canvas| {
            if canvas.is_none() {
                let dpi = unsafe { GetDpiForWindow(hwnd) };
                *canvas = Some(Canvas::new(WIDTH, HEIGHT, dpi, &ui.config.font)?);
            }
            let canvas = canvas.as_ref().unwrap();
            canvas.draw(|canvas| {
                canvas.place(1.0, 0.0, 0.0);
                paint(canvas, ui);
            })?;
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            unsafe { BitBlt(dc, 0, 0, width, height, Some(canvas.dc), rect.left, rect.top, SRCCOPY) }
        })
    })
}

fn text(canvas: &Canvas, text: &str, size: f32, color: Rgb, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F) {
    canvas.color(color, 1.0);
    _ = canvas.text(text, &canvas.ui_font, size, align, rect);
}

fn fill(canvas: &Canvas, r: D2D_RECT_F, radius: f32, color: Rgb) {
    canvas.color(color, 1.0);
    canvas.fill(r.left, r.top, r.right - r.left, r.bottom - r.top, radius);
}

fn outline(canvas: &Canvas, r: D2D_RECT_F, radius: f32, color: Rgb) {
    canvas.color(color, 1.0);
    canvas.stroke(r.left, r.top, r.right - r.left, r.bottom - r.top, radius, 2.0);
}

/// A layout with the current font, centered in `r`.
fn sample(canvas: &Canvas, layout: &Layout, colors: [COLORREF; 4], r: D2D_RECT_F) {
    fit(canvas, layout.width, layout.height, r, || {
        layout::paint(canvas, layout, colors, State { level: 0.65, mute: 0.0, muted: false }, false)
    });
}

/// Scales down what `paint` draws, if needed, and centers it in `r`.
fn fit(canvas: &Canvas, content_width: f32, content_height: f32, r: D2D_RECT_F, paint: impl FnOnce()) {
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let scale = (width / content_width).min(height / content_height).min(1.0);
    canvas.place(
        scale, r.left + (width - content_width * scale) / 2.0, r.top + (height - content_height * scale) / 2.0,
    );
    paint();
    canvas.place(1.0, 0.0, 0.0);
}

/// A lock key, on or off, centered in `r`.
fn lock_sample(canvas: &Canvas, index: usize, lock: &config::Lock, on: bool, r: D2D_RECT_F) {
    let style = &LOCK_STYLES[lock.style];
    fit(canvas, style.width, style.height, r, || {
        layout::paint_lock(canvas, index, lock, on, on as u8 as f32, false)
    });
}

/// The same lock key on and off, side by side.
fn lock_samples(canvas: &Canvas, config: &Config, index: usize, r: D2D_RECT_F) {
    let middle = (r.left + r.right) / 2.0;
    let lock = &config.shown_lock(index);
    lock_sample(canvas, index, lock, true, D2D_RECT_F { right: middle - 8.0, ..r });
    lock_sample(canvas, index, lock, false, D2D_RECT_F { left: middle + 8.0, ..r });
}

/// The microphone, muted and not, side by side.
fn mic_samples(canvas: &Canvas, config: &Config, r: D2D_RECT_F) {
    let middle = (r.left + r.right) / 2.0;
    for (muted, r) in [(true, D2D_RECT_F { right: middle - 8.0, ..r }), (false, D2D_RECT_F { left: middle + 8.0, ..r })] {
        fit(canvas, MIC_SIZE.0, MIC_SIZE.1, r, || layout::paint_mic(canvas, muted, config.shown_mic(), false));
    }
}

/// One of the layouts of the media, centered in `r`.
fn media_sample(canvas: &Canvas, config: &Config, layout: usize, r: D2D_RECT_F) {
    let design = &DESIGNS[layout];
    fit(canvas, design.width, design.height, r, || {
        player::paint(canvas, design, config, &player::sample(), None, false)
    });
}

/// The icon and the name of an option of a select, POSITION or EFFECT.
fn paint_option(canvas: &Canvas, ui: &Ui, id: usize, option: usize, color: Rgb, r: D2D_RECT_F) {
    let (x, y, width) = (r.left + 12.0, r.top, r.right - r.left);
    let name = if id == EFFECT {
        let index = tab(&ui.view) - FIRST_LOCK_TAB;
        let sample = config::Lock { effect: option, ..ui.config.shown_lock(index) };
        // Halfway, where each one looks different. It needs room for what flies out of the key.
        fit(canvas, 54.0, 54.0, area(x - 4.0, y, OPTION, OPTION), || {
            layout::paint_key(canvas, index, &sample, 0.55, 9.0, 9.0, 36.0)
        });
        EFFECTS[option]
    } else {
        // The screen, with a square for each position.
        canvas.color(GRAY, 1.0);
        canvas.stroke(x, y + 8.0, 36.0, 28.0, 5.0, 1.5);
        for i in 0..POSITIONS.len() {
            canvas.color(if i == option { WHITE } else { OFF }, 1.0);
            canvas.fill(x + 5.0 + (i % 3) as f32 * 10.5, y + 12.0 + (i / 3) as f32 * 7.5, 5.0, 5.0, 1.0);
        }
        POSITIONS[option]
    };
    text(canvas, name, 14.0, color, LEADING, area(x + 50.0, y, width - 100.0, OPTION));
}

/// Fades what has no effect with the current settings.
fn fade(canvas: &Canvas, r: D2D_RECT_F) {
    canvas.color(rgb(BACKGROUND), 0.6);
    canvas.fill(r.left, r.top, r.right - r.left, r.bottom - r.top, 0.0);
}

fn paint_background(canvas: &Canvas, ui: &Ui, focus: usize) {
    paint_view(canvas, ui, focus);
    if !ui.covered() {
        return;
    }
    paint_controls(canvas, ui, &ui.view);
    let slide = 1.0 - (1.0 - ui.slide).powi(3);
    canvas.color(rgb(BACKGROUND), 0.6 * slide);
    canvas.fill(0.0, 0.0, WIDTH, HEIGHT, 0.0);
    canvas.place(1.0, (slide - 1.0) * MENU_WIDTH, 0.0);
    fill(canvas, area(0.0, 0.0, MENU_WIDTH, HEIGHT), 0.0, rgb(CARD));
    menu_icon(canvas, WHITE);
    wordmark(canvas, LEFT + 38.0, 25.0, 14.0);
    let mut light = Font::regular("Segoe UI");
    light.weight = DWRITE_FONT_WEIGHT_LIGHT;
    canvas.color(GRAY, 1.0);
    // Stands on the same line as the name.
    let version = area(LEFT + 116.0, 15.6, 80.0, 36.0);
    _ = canvas.text(&update::name(update::current()), &light, 13.0, LEADING, version);
    for id in TAB..NATIVE {
        paint_button(canvas, ui, id, ODS_FLAGS(0));
    }
    canvas.color(OFF, 1.0);
    canvas.fill(LEFT, 524.0, MENU_WIDTH - 2.0 * LEFT, 1.0, 0.0);
    let line = |value: &str, color, align, top| {
        text(canvas, value, 12.0, color, align, area(LEFT, top, MENU_WIDTH - 2.0 * LEFT, 18.0));
    };

    line("Versão", GRAY, LEADING, 538.0);
    line(&update::name(update::current()), WHITE, TRAILING, 538.0);
    line("Autor", GRAY, LEADING, 560.0);
    line(AUTHOR, WHITE, TRAILING, 560.0);
    for id in [LINK, CHECK] {
        paint_button(canvas, ui, id, ODS_FLAGS(0));
    }
    canvas.place(1.0, 0.0, 0.0);

    if let Some(answer) = ui.popup {
        fade(canvas, area(0.0, 0.0, WIDTH, HEIGHT));
        fill(canvas, POPUP, 16.0, rgb(CARD));
        outline(canvas, POPUP, 16.0, OFF);
        let [title, note] = message(answer);
        let line = |top, height| area(POPUP.left, POPUP.top + top, POPUP.right - POPUP.left, height);
        text(canvas, &title, 18.0, WHITE, CENTER, line(26.0, 28.0));
        text(canvas, &note, 13.0, GRAY, CENTER, line(60.0, 22.0));
    }
}

/// A picture of the controls of a tab, for when something covers it. The real ones are hidden then,
/// so that nothing reaches them.
fn paint_controls(canvas: &Canvas, ui: &Ui, view: &View) {
    for id in (MENU..PAD).filter(|&id| ui.shows_in(view, id)) {
        match id {
            DISPLAY => text(canvas, &ui.config.display_ms.to_string(), 14.0, WHITE, TRAILING, bounds(id)),
            LIQUID => text(canvas, &ui.config.liquid_ms.to_string(), 14.0, WHITE, TRAILING, bounds(id)),
            MEDIA_TIME => text(canvas, &ui.config.media_ms.to_string(), 14.0, WHITE, TRAILING, bounds(id)),
            _ => paint_button(canvas, ui, id, ODS_FLAGS(0)),
        }
    }
}

/// The name of the program as in its logo, with capitals of this height.
fn wordmark(canvas: &Canvas, left: f32, top: f32, height: f32) {
    // In the pixels of the original image, where the capitals go from 265 to 439.
    let shape = |parts: &[&[(f32, f32)]]| {
        let scale = height / 174.0;
        let place = |&(x, y): &(f32, f32)| Vector2 { x: left + (x - 283.0) * scale, y: top + (y - 265.0) * scale };
        _ = canvas.polygon(&parts.concat().iter().map(place).collect::<Vec<_>>());
    };
    // Part of an ellipse, with angles in degrees that go clockwise from the right.
    let arc = |x: f32, y: f32, width: f32, height: f32, from: f32, to: f32| -> [(f32, f32); 13] {
        std::array::from_fn(|i| {
            let (sin, cos) = mix(from, to, i as f32 / 12.0).to_radians().sin_cos();
            (x + width * cos, y + height * sin)
        })
    };
    canvas.color(WHITE, 1.0);
    shape(&[
        &[(453.0, 265.0)], &arc(366.0, 352.0, 83.0, 87.0, 270.0, 90.0),
        &[(458.0, 439.0), (458.0, 339.0), (377.0, 339.0), (377.0, 370.0), (425.0, 370.0), (425.0, 408.0)],
        &arc(366.0, 352.0, 49.0, 56.0, 90.0, 270.0), &[(453.0, 296.0)],
    ]);
    shape(&[
        &[(497.0, 265.0), (532.0, 265.0)], &arc(548.0, 392.0, 16.0, 16.0, 180.0, 90.0),
        &[(641.0, 408.0), (641.0, 439.0)], &arc(540.0, 396.0, 43.0, 43.0, 90.0, 180.0),
    ]);
    shape(&[&[(674.0, 345.0), (709.0, 310.0), (709.0, 439.0), (674.0, 439.0)]]);
    shape(&[
        &[(751.0, 439.0)], &arc(773.0, 286.0, 22.0, 22.0, 180.0, 320.0),
        &[(890.0, 390.0), (890.0, 265.0), (924.0, 265.0)], &arc(902.0, 418.0, 22.0, 22.0, 0.0, 140.0),
        &[(785.0, 316.0), (785.0, 439.0)],
    ]);
    shape(&[&[
        (955.0, 265.0), (1123.0, 265.0), (1123.0, 296.0), (1055.0, 296.0),
        (1055.0, 439.0), (1020.0, 439.0), (1020.0, 296.0), (955.0, 296.0),
    ]]);
    canvas.color(SELECTED, 1.0);
    shape(&[&[(674.0, 265.0), (709.0, 265.0), (709.0, 282.0), (674.0, 317.0)]]);
}

/// Three lines.
fn menu_icon(canvas: &Canvas, color: Rgb) {
    let r = bounds(MENU);
    canvas.color(color, 1.0);
    for i in 0..3 {
        canvas.fill(r.left + 9.0, r.top + 11.0 + i as f32 * 6.0, 18.0, 2.0, 1.0);
    }
}

fn paint_view(canvas: &Canvas, ui: &Ui, focus: usize) {
    fill(canvas, area(0.0, 0.0, WIDTH, HEIGHT), 0.0, rgb(BACKGROUND));
    let heading = |title, left, top| text(canvas, title, 13.0, GRAY, LEADING, area(left, top, 300.0, 24.0));
    if ui.view.has(MENU) {
        text(canvas, tab_name(tab(&ui.view)), 16.0, WHITE, LEADING, area(LEFT + 38.0, 14.0, 300.0, 36.0));
        let (status, color) = match ui.update {
            Update::None => (format!("Glint {}", update::name(update::current())), GRAY),
            Update::Available(new) => (format!("Nova versão disponível: {}", update::name(new)), WHITE),
            Update::Installing(new) => (format!("Baixando e instalando a versão {}…", update::name(new)), WHITE),
            Update::Failed(new) => {
                (format!("Não foi possível baixar a versão {}. Tente de novo.", update::name(new)), WHITE)
            }
        };
        text(canvas, &status, 12.0, color, LEADING, area(LEFT, 643.0, 440.0, 26.0));
    }
    let title = match &ui.view {
        View::Main => {
            heading("Cores", LEFT, 322.0);
            heading("Posição na tela", LEFT, 458.0);
            return;
        }
        View::Media => {
            heading("Posição na tela", LEFT, 458.0);
            let note = |line, top| text(canvas, line, 12.0, GRAY, LEADING, area(LEFT, top, CONTENT, 18.0));
            heading("Cores", LEFT, 322.0);
            let when = if ui.config.media.auto {
                "Aparece quando a mídia começa, pausa ou muda, e sempre que você mexe no volume."
            } else {
                "Aparece só quando você mexe no volume."
            };
            note(when, 414.0);
            note("Fica na tela pelo tempo escolhido em Tempo e enquanto o mouse estiver sobre ela.", 432.0);
            return;
        }
        View::Mic => {
            let preview = area(LEFT, 540.0, CONTENT, 92.0);
            fill(canvas, preview, 12.0, rgb(CARD));
            mic_samples(canvas, &ui.config, area(LEFT + 16.0, 550.0, CONTENT - 32.0, 72.0));
            if !ui.config.mic.enabled {
                fade(canvas, preview);
            }
            let note = |line, top| text(canvas, line, 12.0, GRAY, LEADING, area(LEFT, top, CONTENT, 18.0));
            note("Aparece quando o microfone fica mudo ou volta, em qualquer programa que mude isso no Windows.", 270.0);
            note("O botão de mudo de alguns programas, como o Discord, só vale dentro deles e não aparece aqui.", 288.0);
            note("No atalho, pressione as teclas juntas. Backspace remove o atalho e Esc cancela.", 252.0);
            heading("Cores", LEFT, 332.0);
            heading("Posição na tela", LEFT, 458.0);
            return;
        }
        View::Game => {
            let note = |line, top| text(canvas, line, 12.0, GRAY, LEADING, area(LEFT, top, CONTENT, 18.0));
            note("Com o Modo Jogo ligado, o Glint não mostra nada enquanto um jogo estiver em primeiro plano:", 128.0);
            note("volume, multimídia, brilho, microfone e teclas. As teclas de volume e o atalho continuam funcionando.", 146.0);
            note("O Glint reconhece os jogos que o Windows identifica, os das pastas mais comuns, como as da Steam,", 176.0);
            note("e os que usam tela cheia exclusiva. Ao sair do jogo, tudo volta a aparecer.", 194.0);
            return;
        }
        View::Brightness => {
            heading("Cores", LEFT, 322.0);
            heading("Posição na tela", LEFT, 458.0);
            let note = |line, top| text(canvas, line, 12.0, GRAY, LEADING, area(LEFT, top, CONTENT, 18.0));
            note("Aparece quando o brilho da tela de um notebook muda. Monitores externos não avisam o Windows.", 414.0);
            note("No Windows 11, o Glint oculta o indicador do sistema quando reconhece a janela dele.", 432.0);
            return;
        }
        View::Lock(index) => {
            heading("Efeito ao pressionar", LEFT, 236.0);
            heading("Cores", LEFT, 332.0);
            if *index == locks::FN {
                let note = |line, top| text(canvas, line, 12.0, GRAY, LEADING, area(LEFT, top, CONTENT, 18.0));
                note("O Windows não informa o Fn Lock. Alguns teclados enviam um sinal que dá para detectar;", 510.0);
                note("se nada acontecer ao pressionar, o seu trata a tecla internamente e não há como exibi-la.", 528.0);
                return;
            }
            let preview = area(LEFT, 446.0, CONTENT, 120.0);
            fill(canvas, preview, 12.0, rgb(CARD));
            lock_samples(canvas, &ui.config, *index, area(LEFT + 16.0, 456.0, CONTENT - 32.0, 100.0));
            if !ui.config.locks[*index].enabled {
                fade(canvas, preview);
            }
            return;
        }
        View::Time => {
            let rows = [
                (DISPLAY, "Tempo de exibição", "Quanto tempo o indicador fica na tela.", DISPLAY_MS),
                (LIQUID, "Tempo do efeito", "Quanto dura o efeito no ícone da tecla.", LIQUID_MS),
                (MEDIA_TIME, "Tempo da multimídia", "Quanto tempo a multimídia fica na tela.", MEDIA_MS),
            ];
            for (id, name, note, range) in rows {
                let input = field(id);
                let card = area(LEFT, input.top - 18.0, CONTENT, 76.0);
                fill(canvas, card, 12.0, rgb(CARD));
                text(canvas, name, 14.0, WHITE, LEADING, area(LEFT + 16.0, card.top + 10.0, 400.0, 20.0));
                text(canvas, note, 12.0, GRAY, LEADING, area(LEFT + 16.0, card.top + 31.0, 400.0, 18.0));
                let range = format!("De {} a {} ms", range.start(), range.end());
                text(canvas, &range, 12.0, GRAY, LEADING, area(LEFT + 16.0, card.top + 48.0, 400.0, 18.0));
                outline(canvas, input, 10.0, if focus == id { SELECTED } else { OFF });
                text(canvas, "ms", 13.0, GRAY, TRAILING, area(input.left, input.top, 94.0, 40.0));
            }
            let note = "Se o efeito demorar mais que o tempo de exibição, o indicador espera ele terminar.";
            text(canvas, note, 12.0, GRAY, LEADING, area(LEFT, 328.0, CONTENT, 18.0));
            return;
        }
        View::Color(index, _) if tab(&ui.view) > 0 => {
            let tab = tab(&ui.view);
            &format!("{}: {}", tab_name(tab), color_name(tab, color_control(*index)))
        }
        View::Color(index, _) => color_name(VOLUME_TAB, color_control(*index)),
        View::Font(_) => "Fonte",
    };
    text(canvas, title, 16.0, WHITE, LEADING, area(LEFT, 18.0, CONTENT, 28.0));
    fill(canvas, area(LEFT, 56.0, CONTENT, 156.0), 12.0, rgb(CARD));
    let preview = area(LEFT + 16.0, 66.0, CONTENT - 32.0, 136.0);
    match tab(&ui.view) {
        VOLUME_TAB => sample(canvas, &LAYOUTS[ui.config.layout], ui.config.shown_colors(), preview),
        BRIGHTNESS_TAB => {
            sample(canvas, &BRIGHTNESS_LAYOUTS[ui.config.brightness.layout], ui.config.shown_brightness(), preview)
        }
        MEDIA_TAB => media_sample(canvas, &ui.config, ui.config.media.layout, preview),
        MIC_TAB => mic_samples(canvas, &ui.config, preview),
        tab => lock_samples(canvas, &ui.config, tab - FIRST_LOCK_TAB, preview),
    }

    let input = if let View::Font(_) = ui.view { SEARCH } else { HEX };
    fill(canvas, field(input), 12.0, rgb(CARD));
    if focus == input {
        outline(canvas, field(input), 12.0, SELECTED);
    }
    if let View::Font(picker) = &ui.view {
        text(canvas, "Buscar", 13.0, GRAY, LEADING, area(LEFT + 16.0, PICKER_TOP, 60.0, 44.0));
        let row = area(LEFT, 528.0, CONTENT, 48.0);
        fill(canvas, row, 12.0, rgb(CARD));
        text(canvas, "Estilo", 13.0, GRAY, LEADING, area(LEFT + 16.0, row.top, 200.0, 48.0));
        let (left, right) = (bounds(PREVIOUS_FACE).right, bounds(NEXT_FACE).left);
        text(canvas, face_name(picker), 14.0, WHITE, CENTER, area(left, row.top, right - left, 48.0));
    } else {
        heading("Sugestões", SIDE, 284.0);
    }
}

fn paint_button(canvas: &Canvas, ui: &Ui, id: usize, state: ODS_FLAGS) {
    let config = &ui.config;
    let r = bounds(id);
    let (x, y, width, height) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    let has = |flag: ODS_FLAGS| state.0 & flag.0 != 0;
    let focused = has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT);
    let on_card = matches!(
        id, TAB..NATIVE | PREVIOUS_FACE | NEXT_FACE | NOT_NOW | UPDATE_NOW | CLOSE | RESET_DISPLAY | RESET_LIQUID | RESET_MEDIA
            | LINK | CHECK
    ) || id == MENU && ui.slide >= 1.0;
    fill(canvas, r, 0.0, rgb(if on_card { CARD } else { BACKGROUND }));
    if ![ACCENT, SAME, SAME_KEYS, SAME_EFFECT, INSTALL, CHECK].contains(&id) && id >= NATIVE {
        fill(canvas, r, 12.0, if has(ODS_SELECTED) { PRESSED } else { rgb(CARD) });
    }

    // An option with a preview above its name.
    let option = |name, selected| {
        let color = if selected { WHITE } else { GRAY };
        text(canvas, name, 13.0, color, CENTER, area(x, y + height - 28.0, width, 24.0));
        if selected {
            outline(canvas, r, 12.0, SELECTED);
        }
    };
    let color_card = || {
        let (name, color) = (color_name(tab(&ui.view), id), shown_color(config, tab(&ui.view), id));
        let middle = y + height / 2.0;
        swatch(canvas, area(x + 12.0, middle - 12.0, 24.0, 24.0), color);
        text(canvas, name, 12.0, WHITE, LEADING, area(x + 44.0, middle - 18.0, 90.0, 18.0));
        text(canvas, &hex(color), 11.0, GRAY, LEADING, area(x + 44.0, middle, 90.0, 18.0));
    };
    let switch = |name, on| {
        text(canvas, name, 14.0, WHITE, LEADING, area(x + 16.0, y, width - 80.0, height));
        toggle(canvas, x + width - 56.0, y + height / 2.0 - 11.0, on);
    };
    // Only the views of the lock keys have the controls that use this.
    let lock_index = tab(&ui.view).saturating_sub(FIRST_LOCK_TAB).min(locks::FN);
    let lock = &config.shown_lock(lock_index);
    let (layouts, chosen_layout) = design(config, tab(&ui.view));
    // The others may still use the colors of the volume.
    let unused = if config.same_colors { LAYOUT..ACCENT } else { LAYOUT..FONT };
    let own = (LAYOUT..FONT).contains(&id) && id != SAME || id == POSITION;
    let mut faded = match ui.view {
        View::Media => !config.media.enabled && (own || id == AUTO),
        View::Brightness => !config.brightness.enabled && own,
        View::Mic => !config.mic.enabled && ((LOCK_COLOR..DETECT).contains(&id) || (KEEP..=POSITION).contains(&id)),
        View::Lock(_) => !lock.enabled && (LOCK_COLOR..DETECT).contains(&id),
        _ => config.native_volume && (unused.contains(&id) && id != SAME || id == POSITION),
    };
    let small_switch = |name, on| {
        text(canvas, name, 13.0, GRAY, TRAILING, area(x, y, width - 56.0, height));
        toggle(canvas, x + width - 46.0, y + 5.0, on);
    };
    match id {
        // Only its color reacts, because a box around it looks out of place.
        MENU if has(ODS_SELECTED) => menu_icon(canvas, GRAY),
        MENU => menu_icon(canvas, if focused { SELECTED } else { WHITE }),
        TAB..NATIVE => {
            let selected = id - TAB == tab(&ui.view);
            if selected || has(ODS_SELECTED) {
                fill(canvas, r, 12.0, PRESSED);
            }
            let color = if selected { WHITE } else { GRAY };
            text(canvas, tab_name(id - TAB), 14.0, color, LEADING, area(x + 16.0, y, width - 16.0, height));
        }
        ENABLED if tab(&ui.view) == MEDIA_TAB => switch("Mostrar a multimídia", config.media.enabled),
        LAYOUT..ACCENT if tab(&ui.view) == MEDIA_TAB => {
            media_sample(canvas, config, id - LAYOUT, area(x + 12.0, y + 8.0, width - 24.0, height - 36.0));
            option(DESIGNS[id - LAYOUT].name, id - LAYOUT == config.media.layout);
        }
        POSITION | EFFECT => {
            paint_option(canvas, ui, id, chosen(config, tab(&ui.view), id), WHITE, r);
            let tip = Vector2 { x: x + width - 22.0, y: y + height / 2.0 + 2.5 };
            canvas.color(GRAY, 1.0);
            for side in [-5.0, 5.0] {
                canvas.line(Vector2 { x: tip.x + side, y: tip.y - 5.0 }, tip, 1.5);
            }
            // Without an icon there is no effect to see.
            faded |= id == EFFECT && (!lock.enabled || lock.style == 0);
        }
        ENABLED if tab(&ui.view) == MIC_TAB => switch("Mostrar e controlar o microfone", config.mic.enabled),
        ENABLED if tab(&ui.view) == GAME_TAB => switch("Modo Jogo", config.game_mode),
        AUTO => switch("Mostrar ao tocar, pausar ou trocar de mídia", config.media.auto),
        KEEP => switch("Manter na tela enquanto estiver mudo", config.mic.keep),
        SHORTCUT => {
            text(canvas, "Atalho para silenciar ou ativar", 14.0, WHITE, LEADING, area(x + 16.0, y, 260.0, height));
            let color = if ui.capturing { SELECTED } else { GRAY };
            text(canvas, &shortcut_state(ui), 13.0, color, TRAILING, area(x, y, width - 16.0, height));
        }
        ENABLED if tab(&ui.view) == BRIGHTNESS_TAB => switch("Mostrar o brilho", config.brightness.enabled),
        ENABLED => switch(&*format!("Mostrar o {}", locks::NAMES[lock_index]), lock.enabled),
        LOCK_STYLE..SAME_EFFECT => {
            let style = id - LOCK_STYLE;
            let sample = config::Lock { style, ..*lock };
            lock_sample(canvas, lock_index, &sample, true, area(x + 12.0, y + 10.0, width - 24.0, height - 40.0));
            option(LOCK_STYLES[style].name, style == lock.style);
            faded = !lock.enabled;
        }
        SAME_EFFECT => small_switch("Mesmo efeito em todas as teclas", config.same_effect),
        COLOR..FONT | LOCK_COLOR..DETECT => color_card(),
        DETECT => {
            text(canvas, "Tecla Fn Lock", 14.0, WHITE, LEADING, area(x + 16.0, y, 200.0, height));
            let color = if ui.detecting { SELECTED } else { GRAY };
            text(canvas, detection(ui), 13.0, color, TRAILING, area(x, y, width - 16.0, height));
        }
        LAYOUT..ACCENT => {
            let index = id - LAYOUT;
            let colors = if tab(&ui.view) == BRIGHTNESS_TAB { config.shown_brightness() } else { config.shown_colors() };
            sample(canvas, &layouts[index], colors, area(x + 12.0, y + 8.0, width - 24.0, height - 36.0));
            option(layouts[index].name, index == chosen_layout);
        }
        FONT => {
            canvas.color(WHITE, 1.0);
            _ = canvas.text(&font_name(config), &canvas.font, 16.0, LEADING, area(x + 72.0, y, 380.0, height));
            text(canvas, "Fonte", 13.0, GRAY, LEADING, area(x + 16.0, y, 50.0, height));
            text(canvas, "Alterar", 13.0, GRAY, TRAILING, area(x, y, width - 16.0, height));
        }
        STARTUP => switch("Iniciar com o Windows", config::starts_with_windows()),
        NATIVE => switch("Usar o layout do Glint", !config.native_volume),
        ACCENT => small_switch("Cor de destaque do Windows", config.accent),
        SAME | SAME_KEYS => small_switch("Mesmas cores em tudo", config.same_colors),
        PRESET..SEARCH => swatch(canvas, area(x + 6.0, y + 6.0, 26.0, 26.0), COLORREF(PRESETS[id - PRESET])),
        PREVIOUS_FACE | NEXT_FACE => {
            let several = matches!(&ui.view, View::Font(picker) if picker.faces.len() > 1);
            let arrow = if id == NEXT_FACE { "›" } else { "‹" };
            text(canvas, arrow, 22.0, if several { WHITE } else { OFF }, CENTER, area(x, y - 2.0, width, height));
        }
        APPLY | UPDATE_NOW | CLOSE => {
            let name = match id {
                APPLY => "Aplicar",
                UPDATE_NOW => "Atualizar agora",
                _ => "OK",
            };
            fill(canvas, r, 12.0, if has(ODS_SELECTED) { mix_rgb(SELECTED, [0.0; 3], 0.2) } else { SELECTED });
            text(canvas, name, 13.0, rgb(BACKGROUND), CENTER, r);
        }
        NOT_NOW => {
            fill(canvas, r, 12.0, if has(ODS_SELECTED) { OFF } else { PRESSED });
            text(canvas, "Cancelar", 13.0, WHITE, CENTER, r);
        }
        CHECK => {
            let (color, back) = if ui.checking || matches!(ui.update, Update::Installing(_)) {
                (GRAY, PRESSED)
            } else if has(ODS_SELECTED) {
                (rgb(BACKGROUND), mix_rgb(SELECTED, [0.0; 3], 0.2))
            } else {
                (rgb(BACKGROUND), SELECTED)
            };
            fill(canvas, r, 12.0, back);
            text(canvas, check_name(ui), 14.0, color, CENTER, r);
        }
        LINK => {
            let address = format!("github.com/{}", update::REPOSITORY);
            text(canvas, &address, 12.0, SELECTED, LEADING, area(x + 16.0, y, width - 16.0, height));
        }
        INSTALL => {
            fill(canvas, r, 8.0, if has(ODS_SELECTED) { mix_rgb(SELECTED, [0.0; 3], 0.2) } else { SELECTED });
            text(canvas, "Instalar", 12.0, rgb(BACKGROUND), CENTER, r);
        }
        RESET_DISPLAY | RESET_LIQUID | RESET_MEDIA => {
            let default = Config::default();
            let changed = match id {
                RESET_DISPLAY => config.display_ms != default.display_ms,
                RESET_MEDIA => config.media_ms != default.media_ms,
                _ => config.liquid_ms != default.liquid_ms,
            };
            text(canvas, "↺", 20.0, if changed { WHITE } else { OFF }, CENTER, r);
        }
        CANCEL => text(canvas, "Cancelar", 13.0, GRAY, CENTER, r),
        _ => text(canvas, "Restaurar padrão", 13.0, GRAY, CENTER, r),
    }

    if faded {
        fade(canvas, r);
    }
    if focused && id != MENU {
        outline(canvas, r, 12.0, WHITE);
    }
}

/// Draws an option in the list of a select.
fn draw_option(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    let r = item.rcItem;
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let id = item.itemData;
    let option = item.itemID as usize - 1;
    unsafe {
        _ = OffsetViewportOrgEx(item.hDC, r.left, r.top, None);
        _ = draw(hwnd, item.hDC, RECT { right: width, bottom: height, ..Default::default() }, |canvas, ui| {
            let r = area(0.0, 0.0, width as f32 * 96.0 / GetDpiForWindow(hwnd) as f32, OPTION);
            fill(canvas, area(0.0, 0.0, WIDTH, OPTION + 1.0), 0.0, rgb(CARD));
            let selected = option == chosen(&ui.config, tab(&ui.view), id);
            let row = area(4.0, 2.0, r.right - 8.0, OPTION - 4.0);
            if item.itemState.0 & ODS_SELECTED.0 != 0 {
                fill(canvas, row, 8.0, PRESSED);
            }
            if selected {
                canvas.color(SELECTED, 0.18);
                canvas.fill(row.left, row.top, row.right - row.left, row.bottom - row.top, 8.0);
            }
            paint_option(canvas, ui, id, option, if selected { WHITE } else { mix_rgb(GRAY, WHITE, 0.5) }, r);
        });
        _ = OffsetViewportOrgEx(item.hDC, -r.left, -r.top, None);
    }
}

fn toggle(canvas: &Canvas, left: f32, top: f32, on: bool) {
    fill(canvas, area(left, top, 40.0, 22.0), 11.0, if on { SELECTED } else { OFF });
    fill(canvas, area(left + if on { 21.0 } else { 3.0 }, top + 3.0, 16.0, 16.0), 8.0, WHITE);
}

/// A round color sample.
fn swatch(canvas: &Canvas, r: D2D_RECT_F, color: COLORREF) {
    fill(canvas, r, f32::MAX, rgb(color));
    // Keeps it visible when it has the color of the card.
    canvas.color(WHITE, 0.2);
    canvas.stroke(r.left, r.top, r.right - r.left, r.bottom - r.top, f32::MAX, 1.0);
}

fn paint_surface(canvas: &Canvas, ui: &Ui, id: usize, focused: bool) {
    let r = bounds(id);
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    fill(canvas, r, 0.0, rgb(BACKGROUND));
    // The thumb stays whole at the edges.
    let thumb = |x: f32, y: f32, color| {
        let left = (r.left + x * width - THUMB / 2.0).clamp(r.left, r.right - THUMB);
        let top = (r.top + y * height - THUMB / 2.0).clamp(r.top, r.bottom - THUMB);
        let r = area(left, top, THUMB, THUMB);
        fill(canvas, r, f32::MAX, color);
        canvas.color([0.0; 3], 0.35);
        canvas.stroke(left, top, THUMB, THUMB, f32::MAX, 3.5);
        outline(canvas, r, f32::MAX, WHITE);
    };
    let mut radius = 12.0;
    match (id, &ui.view) {
        (PAD, View::Color(_, color)) => {
            _ = canvas.gradient(r, 0.0, false, &[(WHITE, 1.0), (hue_color(color.hue), 1.0)]);
            _ = canvas.gradient(r, 0.0, true, &[([0.0; 3], 0.0), ([0.0; 3], 1.0)]);
            // Rounds the corners from outside. Two rounded gradients would leave a light edge.
            canvas.color(rgb(BACKGROUND), 1.0);
            canvas.stroke(r.left - 6.0, r.top - 6.0, width + 12.0, height + 12.0, 18.0, 6.0);
            thumb(color.saturation, 1.0 - color.value, color.rgb());
        }
        (HUE, View::Color(_, color)) => {
            radius = height / 2.0;
            let strip = area(r.left, r.top + 8.0, width, height - 16.0);
            _ = canvas.gradient(strip, 6.0, false, &std::array::from_fn::<_, 7, _>(|i| (hue_color(i as f32 / 6.0), 1.0)));
            thumb(color.hue, 0.5, hue_color(color.hue));
        }
        (LIST, View::Font(picker)) => {
            fill(canvas, r, 12.0, rgb(CARD));
            if picker.shown.is_empty() {
                text(canvas, "Nenhuma fonte encontrada", 13.0, GRAY, CENTER, r);
            }
            for (i, &index) in picker.shown.iter().skip(picker.top).take(FontPicker::ROWS).enumerate() {
                let family = &picker.families[index];
                let top = r.top + LIST_PADDING + i as f32 * ROW;
                let selected = picker.family == Some(index);
                if selected {
                    canvas.color(SELECTED, 0.18);
                    canvas.fill(r.left + 8.0, top, width - 32.0, ROW, 8.0);
                }
                canvas.color(if selected { WHITE } else { mix_rgb(GRAY, WHITE, 0.5) }, 1.0);
                let line = area(r.left + 20.0, top, width - 56.0, ROW);
                _ = canvas.text(&family.name, &Font::regular(&family.name), 16.0, LEADING, line);
            }
            let (rows, count) = (FontPicker::ROWS as f32, picker.shown.len() as f32);
            if count > rows {
                let track = height - 2.0 * LIST_PADDING;
                let bar = (track * rows / count).max(24.0);
                let top = (track - bar) * picker.top as f32 / (count - rows);
                fill(canvas, area(r.right - 14.0, r.top + LIST_PADDING + top, 4.0, bar), 2.0, OFF);
            }
        }
        _ => {}
    }
    if focused {
        outline(canvas, r, radius, WHITE);
    }
}

/// Runs an action and tells the user if it failed.
fn report(hwnd: HWND, result: Result<()>) {
    if let Err(error) = result {
        let text = HSTRING::from(format!("Não foi possível concluir.\n{}", error.message()));
        unsafe { MessageBoxW(Some(hwnd), &text, w!("Glint"), MB_ICONERROR) };
    }
}

fn command(hwnd: HWND, id: usize, code: u32) {
    let picking = UI.with_borrow(|ui| matches!(ui.view, View::Color(..) | View::Font(_)));
    let id = match (id, code) {
        (HEX, EN_CHANGE) => {
            let current = UI.with_borrow_mut(|ui| match ui.view {
                View::Color(index, _) => Some(*ui.config.color(index)),
                _ => None,
            });
            // Equal when the text only follows the mouse. Reading it back would lose the hue of grays.
            if let Some(color) = parse_hex(&text_of(hwnd, HEX))
                && current.is_some_and(|c| c != color)
            {
                edit_color(hwnd, |hsv| *hsv = Hsv::from_rgb(rgb(color)));
            }
            return;
        }
        (SEARCH, EN_CHANGE) => {
            let search = text_of(hwnd, SEARCH);
            return report(hwnd, edit_font(hwnd, |picker| {
                picker.search(&search);
                Ok(())
            }));
        }
        (DISPLAY | LIQUID | MEDIA_TIME, EN_CHANGE) => return report(hwnd, edit_time(hwnd, id, false)),
        (DISPLAY | LIQUID | MEDIA_TIME, EN_KILLFOCUS) => return report(hwnd, edit_time(hwnd, id, true)),
        (HEX | SEARCH | DISPLAY | LIQUID | MEDIA_TIME, EN_SETFOCUS | EN_KILLFOCUS) => {
            unsafe { _ = InvalidateRect(Some(hwnd), None, false) };
            return;
        }
        (HEX | SEARCH | DISPLAY | LIQUID | MEDIA_TIME, _) => return,
        // Enter acts on the focused button, as Space does. Elsewhere in a picker, it applies.
        (1, _) => match unsafe { GetDlgCtrlID(GetFocus()) } as usize {
            PAD | HUE | HEX | SEARCH | LIST => APPLY,
            field @ (DISPLAY | LIQUID | MEDIA_TIME) => return report(hwnd, edit_time(hwnd, field, true)),
            focused => focused,
        },
        // Esc leaves the pop-up, the menu or the picker, and then the panel.
        (2, _) if UI.with_borrow(|ui| ui.popup.is_some()) => CLOSE,
        (2, _) if UI.with_borrow(|ui| ui.menu) => return set_menu(hwnd, false),
        (2, _) if picking => CANCEL,
        (2, _) => {
            unsafe { _ = DestroyWindow(hwnd) };
            return;
        }
        (id, _) => id,
    };
    report(hwnd, click(hwnd, id));
}

extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            _ = GetClientRect(hwnd, &mut client);
            let focus = GetDlgCtrlID(GetFocus()) as usize;
            _ = draw(hwnd, dc, client, |canvas, ui| paint_background(canvas, ui, focus));
            _ = EndPaint(hwnd, &ps);
        },
        WM_ERASEBKGND => return LRESULT(1),
        WM_DRAWITEM => {
            // Windows guarantees this pointer for WM_DRAWITEM.
            let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            if item.CtlType == ODT_MENU {
                draw_option(hwnd, item);
                return LRESULT(1);
            }
            let id = item.CtlID as usize;
            let rect = px_rect(bounds(id), unsafe { GetDpiForWindow(hwnd) });
            _ = draw(hwnd, item.hDC, rect, |canvas, ui| paint_button(canvas, ui, id, item.itemState));
            return LRESULT(1);
        }
        WM_MEASUREITEM => unsafe {
            // Windows guarantees this pointer for WM_MEASUREITEM. Only the lists of the selects ask.
            let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
            let dpi = GetDpiForWindow(hwnd);
            // Windows adds the room for a check mark.
            item.itemWidth = (px(CONTENT, dpi) - GetSystemMetricsForDpi(SM_CXMENUCHECK, dpi)) as u32;
            item.itemHeight = px(OPTION, dpi) as u32;
            return LRESULT(1);
        },
        // We paint the whole button. Without this, Windows first fills it with light gray.
        WM_CTLCOLORBTN => return LRESULT(unsafe { GetStockObject(NULL_BRUSH) }.0 as isize),
        WM_CTLCOLOREDIT => unsafe {
            let dc = HDC(wparam.0 as _);
            SetTextColor(dc, COLORREF(0xFFFFFF));
            SetBkColor(dc, CARD);
            return LRESULT(CARD_BRUSH.with(|brush| brush.0 as isize));
        },
        WM_COMMAND => command(hwnd, wparam.0 & 0xFFFF, (wparam.0 >> 16) as u32),
        WM_MOUSEWHEEL => {
            let up = (wparam.0 >> 16) as i16 > 0;
            report(hwnd, edit_font(hwnd, |picker| {
                picker.scroll_to(if up { picker.top.saturating_sub(3) } else { picker.top + 3 });
                Ok(())
            }));
        }
        WM_LBUTTONDOWN if UI.with_borrow(|ui| ui.popup.is_some()) => {}
        WM_LBUTTONDOWN if UI.with_borrow(|ui| ui.menu) => {
            if lparam.0 as i16 as i32 >= px(MENU_WIDTH, unsafe { GetDpiForWindow(hwnd) }) {
                set_menu(hwnd, false);
            }
        }
        WM_TIMER if wparam.0 == MENU_TIMER => move_menu(hwnd),
        WM_LBUTTONDOWN => unsafe {
            // The whole card of a text field takes the click, not only its text.
            for input in FIELDS.into_iter().filter(|&id| UI.with_borrow(|ui| ui.shows(id))) {
                let r = px_rect(field(input), GetDpiForWindow(hwnd));
                let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
                if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
                    _ = SetFocus(Some(control(hwnd, input)));
                }
            }
        },
        WM_SETCURSOR if (MENU..=APPLY).contains(&(unsafe { GetDlgCtrlID(HWND(wparam.0 as _)) } as usize)) => unsafe {
            if FIELDS.contains(&(GetDlgCtrlID(HWND(wparam.0 as _)) as usize)) {
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            SetCursor(LoadCursorW(None, IDC_HAND).ok());
            return LRESULT(1);
        },
        WM_DPICHANGED => unsafe {
            // Windows suggests the new position and size.
            let r = &*(lparam.0 as *const RECT);
            _ = SetWindowPos(
                hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE,
            );
            place_controls(hwnd);
            refresh(hwnd);
        },
        WM_INPUT => {
            report(hwnd, detect(hwnd, lparam));
            // Windows frees the input there.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        WM_UPDATE => {
            let new = update::unpack(lparam);
            let (latest, installing) = UI.with_borrow_mut(|ui| {
                ui.checking &= wparam.0 == 0;
                (ui.latest(), matches!(ui.update, Update::Installing(_)))
            });
            let answer = match (wparam.0, new) {
                (0, _) => None,
                (update::CHECKED, Some(new)) => Some(Answer::Newer(new)),
                (update::CHECKED, None) => Some(Answer::UpToDate),
                _ => Some(Answer::Failed),
            };
            if installing && (answer.is_some() || new.is_some()) {
                // Only a failure matters now.
                refresh(hwnd);
                return LRESULT(0);
            }
            match (new, latest) {
                (Some(new), _) => set_update(hwnd, Update::Available(new)),
                (None, Some(old)) if answer.is_none() => set_update(hwnd, Update::Failed(old)),
                _ => refresh(hwnd),
            }
            // Whoever closed the menu meanwhile still sees a new version in the footer.
            if answer.is_some() && UI.with_borrow(|ui| ui.menu && ui.slide >= 1.0) {
                UI.with_borrow_mut(|ui| ui.popup = answer);
                show_controls(hwnd, if new.is_some() { UPDATE_NOW } else { CLOSE });
                refresh(hwnd);
            }
        }
        // The accent color of Windows changed.
        WM_DWMCOLORIZATIONCOLORCHANGED => refresh(hwnd),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

extern "system" fn surface_wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let id = unsafe { GetDlgCtrlID(hwnd) } as usize;
    let panel = unsafe { GetParent(hwnd) }.unwrap_or_default();
    match message {
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let hidden = SendMessageW(hwnd, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS != 0;
            let focused = GetFocus() == hwnd && !hidden;
            let rect = px_rect(bounds(id), GetDpiForWindow(hwnd));
            _ = draw(panel, dc, rect, |canvas, ui| paint_surface(canvas, ui, id, focused));
            _ = EndPaint(hwnd, &ps);
        },
        WM_ERASEBKGND => return LRESULT(1),
        WM_GETDLGCODE => return LRESULT(DLGC_WANTARROWS as isize),
        WM_SETFOCUS | WM_KILLFOCUS => unsafe { _ = InvalidateRect(Some(hwnd), None, false) },
        WM_KEYDOWN => report(panel, key(panel, id, VIRTUAL_KEY(wparam.0 as u16))),
        WM_LBUTTONDOWN | WM_MOUSEMOVE => unsafe {
            let first = message == WM_LBUTTONDOWN;
            if first {
                _ = SetFocus(Some(hwnd));
                SetCapture(hwnd);
            }
            if GetCapture() == hwnd {
                let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
                let (x, y) = (lparam.0 as i16 as f32 / scale, (lparam.0 >> 16) as i16 as f32 / scale);
                report(panel, point(panel, id, x, y, first));
            }
        },
        WM_LBUTTONUP => unsafe { _ = ReleaseCapture() },
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_have_names_and_do_not_disturb_typing() {
        assert_eq!((shortcut_name(0x4D03), shortcut_name(0)), ("Ctrl + Alt + M".into(), "Nenhum".into()));
        assert_eq!(shortcut_name(0x7704), "Shift + F8");
        let none = HOT_KEY_MODIFIERS(0);
        assert!(is_shortcut(none, VK_F8) && is_shortcut(MOD_CONTROL | MOD_SHIFT, VK_M));
        assert!(!is_shortcut(none, VK_M) && !is_shortcut(MOD_SHIFT, VK_M));
    }

    #[test]
    fn hex_is_in_rgb_order() {
        assert_eq!(hex(COLORREF(0x3D6BFF)), "#FF6B3D");
        assert_eq!(parse_hex("#FF6B3D"), Some(COLORREF(0x3D6BFF)));
        assert_eq!(parse_hex(" ff6b3d "), Some(COLORREF(0x3D6BFF)));
        assert!(["", "#FFF", "#GGGGGG", "+12345", "#1234567"].iter().all(|t| parse_hex(t).is_none()));
    }

    #[test]
    fn colors_belong_to_their_tab() {
        let tab_of = |index| tab(&View::Color(index, Hsv::from_rgb(WHITE)));
        assert_eq!([0, 3, 4, 7, 8, 10, 11, 19, 20, 22, 23, 26].map(tab_of), [0, 0, 2, 2, 4, 4, 5, 7, 3, 3, 1, 1]);
        let name_of = |index| color_name(tab_of(index), color_control(index));
        let names = ["Texto", "Início do nível", "Ativo", "Texto", "Mudo", "Texto", "Início do nível", "Texto"];
        assert_eq!([3, 4, 11, 19, 20, 22, 23, 26].map(name_of), names);
    }

    #[test]
    fn menu_and_popup_hold_their_controls() {
        let menu: Vec<_> = (MENU..=APPLY).filter(|&id| in_menu(id)).map(bounds).collect();
        assert!(menu.iter().all(|r| r.left > 0.0 && r.right < MENU_WIDTH && r.bottom < HEIGHT));
        assert!(menu.windows(2).all(|r| r[0].bottom <= r[1].top));
        for answer in [Answer::Newer([1, 0, 0]), Answer::UpToDate] {
            let popup: Vec<_> = (MENU..=APPLY).filter(|&id| answer.has(id)).map(bounds).collect();
            assert!(popup.iter().all(|r| r.left > POPUP.left && r.right < POPUP.right && r.bottom < POPUP.bottom));
            assert!(popup.windows(2).all(|r| r[0].right <= r[1].left));
        }
    }

    #[test]
    fn every_view_has_captions_for_its_controls() {
        for tab in 0..=GAME_TAB {
            UI.with_borrow_mut(|ui| ui.view = tab_view(tab));
            // Also asks for the controls that the view does not have, as `refresh` does.
            UI.with_borrow(|ui| {
                let empty = |&id: &usize| caption(id, ui).is_empty() && ui.view.has(id) && !FIELDS.contains(&id);
                assert_eq!((MENU..=APPLY).find(empty), None, "{}", tab_name(tab));
            });
        }
    }

    #[test]
    fn controls_fit_and_do_not_overlap() {
        let color = View::Color(0, Hsv::from_rgb(WHITE));
        let font = View::Font(FontPicker::new(&Config::default().font).unwrap());
        for view in [View::Main, View::Media, View::Mic, View::Game, View::Brightness, View::Lock(0), View::Lock(locks::FN), View::Time, color, font] {
            let all: Vec<_> = (MENU..=APPLY).filter(|&id| view.has(id)).map(bounds).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(a.left >= LEFT - 8.0 && a.right <= WIDTH - LEFT + 0.01 && a.bottom < HEIGHT);
                for b in &all[i + 1..] {
                    assert!(a.right <= b.left + 0.01 || b.right <= a.left + 0.01 || a.bottom <= b.top || b.bottom <= a.top);
                }
            }
        }
    }
}
