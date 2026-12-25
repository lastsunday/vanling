//! The panel's palette and the style each widget starts from.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Color, ColorId, Style, TextAlign, ThemeId, Ui};

use super::state::State;

/// The corner every interactive box rounds to; static marks round to their own.
pub const CORNER: u8 = 4;

/// The inset a field's value starts at; the selection hit test reads the same number.
pub const FIELD_PAD: i16 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Filled,
    Outlined,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub ground: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_pressed: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    /// Telemetry and link marks that are neither good nor bad.
    pub info: Color,
    /// A recording or otherwise live capture; distinct from a fault.
    pub recording: Color,
    /// Playback or another active status that is healthy.
    pub playing: Color,
    /// Borders and dividers: non-text marks that still need 3:1 against both papers.
    pub outline: Color,
    /// Text on `surface`, which differs from `ground` in both themes.
    pub on_surface: Color,
    /// Chart and heat-map series, all readable as marks on both papers.
    pub series: [Color; 4],
    pub selection: Color,
    /// The scrim a page lays under a busy or modal layer.
    pub overlay: Color,
    /// A raised face: a dialog card, a navigation bar's own strip.
    pub surface: Color,
    pub gap: i16,
}

impl Theme {
    /// The dark palette the panel boots with.
    pub const PANEL: Self = Self {
        ground: Color::rgb(0x00, 0x00, 0x00),
        foreground: Color::rgb(0xFF, 0xFF, 0xFF),
        muted: Color::rgb(0x9A, 0x9A, 0x9A),
        accent: Color::rgb(0x4C, 0xB8, 0xFF),
        accent_pressed: Color::rgb(0x2C, 0x7C, 0xB8),
        on_accent: Color::rgb(0x00, 0x00, 0x00),
        danger: Color::rgb(0xFF, 0x5A, 0x5A),
        success: Color::rgb(0x5F, 0xD0, 0x7A),
        warning: Color::rgb(0xF0, 0xB4, 0x50),
        info: Color::rgb(0x4C, 0xB8, 0xFF),
        recording: Color::rgb(0xFF, 0x5A, 0x5A),
        playing: Color::rgb(0x5F, 0xD0, 0x7A),
        outline: Color::rgb(0x77, 0x77, 0x77),
        on_surface: Color::rgb(0xFF, 0xFF, 0xFF),
        series: [
            Color::rgb(0x4C, 0xB8, 0xFF),
            Color::rgb(0xF0, 0xB4, 0x50),
            Color::rgb(0xFF, 0x7A, 0xB6),
            Color::rgb(0x5F, 0xD0, 0x7A),
        ],
        selection: Color::rgba(0xFF, 0xFF, 0xFF, 0x30),
        overlay: Color::rgba(0x00, 0x00, 0x00, 0xB0),
        surface: Color::rgb(0x22, 0x22, 0x22),
        gap: 4,
    };

    /// Solarized Light: the same roles on paper instead of the lamp's colour.
    pub const LIGHT: Self = Self {
        ground: Color::rgb(0xFD, 0xF6, 0xE3),
        foreground: Color::rgb(0x58, 0x6E, 0x75),
        muted: Color::rgb(0x55, 0x6B, 0x73),
        accent: Color::rgb(0x1E, 0x6F, 0xA8),
        accent_pressed: Color::rgb(0x15, 0x55, 0x81),
        on_accent: Color::rgb(0xFF, 0xFF, 0xFF),
        danger: Color::rgb(0xB3, 0x26, 0x1E),
        success: Color::rgb(0x4F, 0x73, 0x00),
        warning: Color::rgb(0x86, 0x63, 0x00),
        info: Color::rgb(0x1E, 0x6F, 0xA8),
        recording: Color::rgb(0xB3, 0x26, 0x1E),
        playing: Color::rgb(0x4F, 0x73, 0x00),
        outline: Color::rgb(0x65, 0x7B, 0x83),
        on_surface: Color::rgb(0x3F, 0x55, 0x5C),
        series: [
            Color::rgb(0x1E, 0x6F, 0xA8),
            Color::rgb(0x86, 0x63, 0x00),
            Color::rgb(0xA0, 0x33, 0x7A),
            Color::rgb(0x4F, 0x73, 0x00),
        ],
        selection: Color::rgba(0x58, 0x6E, 0x75, 0x20),
        overlay: Color::rgba(0x00, 0x2B, 0x36, 0x66),
        surface: Color::rgb(0xEE, 0xE8, 0xD5),
        gap: 4,
    };

    /// The palette a theme id names.
    pub const fn of(id: ThemeId) -> &'static Self {
        match id {
            ThemeId::Dark => &Self::PANEL,
            ThemeId::Light => &Self::LIGHT,
        }
    }

    pub fn foreground(&self, ui: &mut Ui<'_, '_>) -> ColorId {
        ui.color(self.foreground)
    }

    pub fn muted(&self, ui: &mut Ui<'_, '_>) -> ColorId {
        ui.color(self.muted)
    }

    pub fn accent(&self, ui: &mut Ui<'_, '_>) -> ColorId {
        ui.color(self.accent)
    }

    pub fn danger(&self, ui: &mut Ui<'_, '_>) -> ColorId {
        ui.color(self.danger)
    }

    /// The button's own box: paper, outline and the smallest touch target.
    pub fn button(&self, ui: &mut Ui<'_, '_>, kind: ButtonKind, state: State) -> Style {
        let style = Style::new()
            .min_width(TOUCH_MIN as i16)
            .height(TOUCH_MIN as i16)
            .radius(CORNER)
            .pad(6)
            .center()
            .nowrap();
        if state.has(State::DISABLED) {
            return match kind {
                ButtonKind::Filled => style.background(ui.color(self.muted)),
                ButtonKind::Outlined => style.bordered().color(ui.color(self.muted)),
                ButtonKind::Text => style,
            };
        }
        let active = state.has(State::PRESSED) || state.has(State::SELECTED);
        match kind {
            ButtonKind::Filled => {
                let paper = if active {
                    self.accent_pressed
                } else {
                    self.accent
                };
                style.background(ui.color(paper))
            }
            ButtonKind::Outlined => {
                let style = style.bordered().color(ui.color(self.accent));
                if active {
                    style.background(ui.color(self.selection))
                } else {
                    style
                }
            }
            ButtonKind::Text => {
                if active {
                    style.background(ui.color(self.selection))
                } else {
                    style
                }
            }
        }
    }

    /// The label's colour, resolved against the same state as [`Self::button`].
    pub fn on_button(&self, ui: &mut Ui<'_, '_>, kind: ButtonKind, state: State) -> ColorId {
        if state.has(State::DISABLED) {
            // A disabled filled button sits on `muted`; grey on grey loses its name.
            return match kind {
                ButtonKind::Filled => ui.color(self.on_accent),
                ButtonKind::Outlined | ButtonKind::Text => ui.color(self.muted),
            };
        }
        match kind {
            ButtonKind::Filled => ui.color(self.on_accent),
            ButtonKind::Outlined | ButtonKind::Text => ui.color(self.accent),
        }
    }

    pub fn field(&self, ui: &mut Ui<'_, '_>, state: State) -> Style {
        let style = Style::new()
            .height(TOUCH_MIN as i16)
            .radius(CORNER)
            .pad(FIELD_PAD)
            .nowrap();
        if state.has(State::ERROR) {
            style.bordered().color(ui.color(self.danger))
        } else if state.has(State::FOCUSED) {
            style.bordered().color(ui.color(self.accent))
        } else {
            style.bordered().color(ui.color(self.muted))
        }
    }

    pub fn label(&self, ui: &mut Ui<'_, '_>, state: State) -> ColorId {
        if state.has(State::DISABLED) {
            ui.color(self.muted)
        } else {
            ui.color(self.foreground)
        }
    }

    pub fn text_align() -> TextAlign {
        TextAlign::Center
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::{BoxConstraints, Canvas, PX, PaintScreen};

    #[test]
    fn a_pressed_filled_button_changes_paper_not_the_label() {
        let mut frame = [0u8; 80 * 60 * 2];
        let mut canvas = Canvas::new(&mut frame, 80, 60, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        let theme = Theme::PANEL;
        let idle = theme.button(&mut ui, ButtonKind::Filled, State::NONE);
        let pressed = theme.button(&mut ui, ButtonKind::Filled, State::PRESSED);
        assert_ne!(idle.background_color, pressed.background_color);
        assert_eq!(
            theme.on_button(&mut ui, ButtonKind::Filled, State::NONE),
            theme.on_button(&mut ui, ButtonKind::Filled, State::PRESSED)
        );
        ui.layout(BoxConstraints::tight(80 * PX, 60 * PX));
    }

    const LINEAR: [u32; 256] = [
        0, 304, 607, 911, 1214, 1518, 1821, 2125, 2428, 2732, 3035, 3347, 3677, 4025, 4391, 4777,
        5182, 5605, 6049, 6512, 6995, 7499, 8023, 8568, 9134, 9721, 10330, 10960, 11612, 12286,
        12983, 13702, 14444, 15209, 15996, 16807, 17642, 18500, 19382, 20289, 21219, 22174, 23153,
        24158, 25187, 26241, 27321, 28426, 29557, 30713, 31896, 33105, 34340, 35601, 36889, 38204,
        39546, 40915, 42311, 43735, 45186, 46665, 48172, 49707, 51269, 52861, 54480, 56128, 57805,
        59511, 61246, 63010, 64803, 66626, 68478, 70360, 72272, 74214, 76185, 78187, 80220, 82283,
        84376, 86500, 88656, 90842, 93059, 95307, 97587, 99899, 102242, 104616, 107023, 109462,
        111932, 114435, 116971, 119538, 122139, 124772, 127438, 130136, 132868, 135633, 138432,
        141263, 144128, 147027, 149960, 152926, 155926, 158961, 162029, 165132, 168269, 171441,
        174647, 177888, 181164, 184475, 187821, 191202, 194618, 198069, 201556, 205079, 208637,
        212231, 215861, 219526, 223228, 226966, 230740, 234551, 238398, 242281, 246201, 250158,
        254152, 258183, 262251, 266356, 270498, 274677, 278894, 283149, 287441, 291771, 296138,
        300544, 304987, 309469, 313989, 318547, 323143, 327778, 332452, 337164, 341914, 346704,
        351533, 356400, 361307, 366253, 371238, 376262, 381326, 386429, 391572, 396755, 401978,
        407240, 412543, 417885, 423268, 428690, 434154, 439657, 445201, 450786, 456411, 462077,
        467784, 473531, 479320, 485150, 491021, 496933, 502886, 508881, 514918, 520996, 527115,
        533276, 539479, 545724, 552011, 558340, 564712, 571125, 577580, 584078, 590619, 597202,
        603827, 610496, 617207, 623960, 630757, 637597, 644480, 651406, 658375, 665387, 672443,
        679542, 686685, 693872, 701102, 708376, 715694, 723055, 730461, 737910, 745404, 752942,
        760525, 768151, 775822, 783538, 791298, 799103, 806952, 814847, 822786, 830770, 838799,
        846873, 854993, 863157, 871367, 879622, 887923, 896269, 904661, 913099, 921582, 930111,
        938686, 947307, 955973, 964686, 973445, 982251, 991102, 1000000,
    ];

    /// The panel writes RGB565; contrast is measured on what the glass actually shows.
    fn luminance(color: Color) -> f32 {
        let packed = iot_core::light::rgb565(color.rgb888());
        let red = ((packed >> 11) & 0x1f) as u8;
        let green = ((packed >> 5) & 0x3f) as u8;
        let blue = (packed & 0x1f) as u8;
        let expand =
            |value: u8, low: u8| ((value << (8 - low)) | (value >> (low - (8 - low)))) as usize;
        let red = expand(red, 5);
        let green = expand(green, 6);
        let blue = expand(blue, 5);
        (0.2126 * LINEAR[red] as f32 + 0.7152 * LINEAR[green] as f32 + 0.0722 * LINEAR[blue] as f32)
            / 1_000_000.0
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (high, low) = {
            let (la, lb) = (luminance(a), luminance(b));
            if la >= lb { (la, lb) } else { (lb, la) }
        };
        (high + 0.05) / (low + 0.05)
    }

    #[test]
    fn every_theme_holds_text_and_marks_above_wcag_after_rgb565() {
        for theme in [Theme::PANEL, Theme::LIGHT] {
            let papers = [("ground", theme.ground), ("surface", theme.surface)];
            for (name, paper) in papers {
                let text = theme.on_surface;
                let body = if name == "surface" {
                    text
                } else {
                    theme.foreground
                };
                assert!(
                    contrast(body, paper) >= 4.5,
                    "foreground on {name} is {:.2}",
                    contrast(body, paper)
                );
                for (role, color) in [
                    ("muted", theme.muted),
                    ("accent", theme.accent),
                    ("danger", theme.danger),
                    ("success", theme.success),
                    ("warning", theme.warning),
                    ("info", theme.info),
                ] {
                    let ratio = contrast(color, paper);
                    assert!(ratio >= 4.5, "{role} on {name} is {ratio:.2}");
                }
                for (role, color) in [
                    ("outline", theme.outline),
                    ("recording", theme.recording),
                    ("playing", theme.playing),
                ] {
                    let ratio = contrast(color, paper);
                    assert!(ratio >= 3.0, "{role} on {name} is {ratio:.2}");
                }
                for (index, color) in theme.series.iter().enumerate() {
                    let ratio = contrast(*color, paper);
                    assert!(ratio >= 3.0, "series {index} on {name} is {ratio:.2}");
                }
            }
            for pressed in [theme.accent, theme.accent_pressed] {
                let ratio = contrast(theme.on_accent, pressed);
                assert!(ratio >= 4.5, "on_accent is {ratio:.2}");
            }
        }
    }
}
