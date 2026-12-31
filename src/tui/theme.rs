use crate::config::ThemeName;
use ratatui::style::Color;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub memory: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub selection: Color,
}

impl Theme {
    pub fn of(name: ThemeName) -> Self {
        let rgb = Color::Rgb;
        match name {
            ThemeName::Dark => Self {
                bg: rgb(21, 26, 45),
                fg: rgb(231, 233, 245),
                dim: rgb(139, 146, 180),
                accent: rgb(242, 177, 52),
                memory: rgb(79, 195, 201),
                good: rgb(126, 207, 138),
                warn: rgb(242, 177, 52),
                bad: rgb(239, 100, 97),
                selection: rgb(48, 57, 98),
            },
            ThemeName::Light => Self {
                bg: rgb(244, 246, 251),
                fg: rgb(26, 31, 54),
                dim: rgb(94, 102, 130),
                accent: rgb(150, 95, 0),
                memory: rgb(12, 112, 122),
                good: rgb(30, 122, 52),
                warn: rgb(150, 95, 0),
                bad: rgb(186, 36, 44),
                selection: rgb(214, 222, 246),
            },
        }
    }

    pub fn level(&self, percent: f32) -> Color {
        if percent >= 90.0 {
            self.bad
        } else if percent >= 70.0 {
            self.warn
        } else {
            self.good
        }
    }
}
