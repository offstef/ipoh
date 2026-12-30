//! Color palettes: the built-in ones, and what they have in common with others.

use ratatui::style::Color;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub name: String,
    /// In the order of `COLORS`.
    pub colors: [Color; 6],
}

/// The names of the colors in the config file.
pub const COLORS: [&str; 6] = ["accent", "background", "text", "muted", "border", "empty"];

/// The first one is the default. The colors are in the order of `COLORS`, as
/// `0xRRGGBB`.
const BUILT_IN: [(&str, [u32; 6]); 8] = [
    (
        "orange",
        [0xFF8000, 0x000000, 0xFFFFFF, 0x999999, 0x555555, 0x1F1F1F],
    ),
    (
        "phosphor",
        [0x33FF66, 0x000000, 0xD8FFE0, 0x7FA88A, 0x3F5F49, 0x12241A],
    ),
    (
        "neon",
        [0x00E5FF, 0x05060F, 0xF0F4FF, 0x8F9BC0, 0x46507A, 0x171B33],
    ),
    (
        "sakura",
        [0xFF7EB6, 0x140A10, 0xFFEFF6, 0xB694A5, 0x6B4A5A, 0x2E1A25],
    ),
    (
        "crimson",
        [0xFF4D4D, 0x0A0000, 0xFFECEC, 0xAA8E8E, 0x614545, 0x261414],
    ),
    (
        "ice",
        [0x88C0D0, 0x242933, 0xECEFF4, 0xA3ACBD, 0x5A6579, 0x353C4A],
    ),
    (
        "mono",
        [0xFFFFFF, 0x000000, 0xD0D0D0, 0x8C8C8C, 0x505050, 0x1F1F1F],
    ),
    (
        "paper",
        [0xB04A00, 0xFAF7F0, 0x1A1A1A, 0x666259, 0xB8B2A7, 0xE8E3D8],
    ),
];

pub fn built_in() -> Vec<Palette> {
    BUILT_IN
        .iter()
        .map(|(name, colors)| Palette {
            name: name.to_string(),
            colors: colors.map(Color::from_u32),
        })
        .collect()
}

pub fn is_built_in(name: &str) -> bool {
    BUILT_IN.iter().any(|(other, _)| *other == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How bright a color looks, from 0 to 1, as WCAG defines it.
    fn luminance(color: u32) -> f64 {
        let part = |shift: u32| {
            let value = f64::from((color >> shift) & 0xFF) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_palette_is_readable() {
        for (name, colors) in BUILT_IN {
            let [accent, background, text, muted, _, empty] = colors;
            for (front, back) in [
                (accent, background),
                (text, background),
                (muted, background),
                (text, empty),
            ] {
                let contrast = contrast(front, back);
                assert!(contrast >= 4.5, "{name} {front:06X}: {contrast}");
            }
        }
    }
}
