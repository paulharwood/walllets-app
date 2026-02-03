//! Colour modes for the reader.
//!
//! Provides three modes:
//! - Light: warm cream background, dark text
//! - Dark: dark background, light text
//! - High Contrast: pure black background, maximum contrast (WCAG AAA)

use objc2::rc::Retained;
use objc2_app_kit::NSColor;

// ---------------------------------------------------------------------------
// Colour Mode
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ColourMode {
    #[default]
    Light,
    Dark,
    HighContrast,
}

impl ColourMode {
    /// Cycle to the next colour mode.
    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::HighContrast,
            Self::HighContrast => Self::Light,
        }
    }

    /// Human-readable name for status display.
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::HighContrast => "High Contrast",
        }
    }

    /// Get the colour palette for this mode.
    pub fn palette(self) -> ColourPalette {
        match self {
            Self::Light => ColourPalette::light(),
            Self::Dark => ColourPalette::dark(),
            Self::HighContrast => ColourPalette::high_contrast(),
        }
    }
}

// ---------------------------------------------------------------------------
// Colour Palette
// ---------------------------------------------------------------------------

/// A complete colour palette for rendering documents.
#[derive(Clone, Debug)]
pub struct ColourPalette {
    /// Background colour for the window and text view.
    pub background: [f64; 4],
    /// Body text colour.
    pub body: [f64; 3],
    /// Heading text colour.
    pub heading: [f64; 3],
    /// Subtitle text colour.
    pub subtitle: [f64; 3],
    /// Secondary text (captions).
    pub secondary: [f64; 3],
    /// Byline text colour (small caps, plush red).
    pub byline: [f64; 3],
    /// Link text colour.
    pub link: [f64; 3],
    /// Code text colour.
    pub code: [f64; 3],
    /// Code background colour.
    pub code_bg: [f64; 3],
    /// Blockquote bar colour.
    pub quote_bar: [f64; 3],
    /// Thematic break / rule colour.
    pub rule: [f64; 3],
}

impl ColourPalette {
    /// Light mode: warm cream background, dark text.
    pub fn light() -> Self {
        Self {
            background: [0.988, 0.988, 0.97, 1.0], // #FCFCF8
            body: [0.22, 0.22, 0.22],
            heading: [0.12, 0.12, 0.12],
            subtitle: [0.40, 0.40, 0.40],
            secondary: [0.50, 0.50, 0.50],
            byline: [0.55, 0.18, 0.18],  // Plush red for small caps byline
            link: [0.40, 0.25, 0.25],  // Subtle: near body color with hint of red
            code: [0.20, 0.20, 0.20],
            code_bg: [0.96, 0.96, 0.94],
            quote_bar: [0.70, 0.70, 0.70],
            rule: [0.80, 0.80, 0.80],
        }
    }

    /// Dark mode: dark background, light text.
    pub fn dark() -> Self {
        Self {
            background: [0.10, 0.10, 0.10, 1.0],
            body: [0.88, 0.88, 0.88],
            heading: [1.0, 1.0, 1.0],
            subtitle: [0.70, 0.70, 0.70],
            secondary: [0.60, 0.60, 0.60],
            byline: [0.90, 0.55, 0.55],  // Plush red for small caps byline (lighter for dark mode)
            link: [0.92, 0.82, 0.82],  // Subtle: near body color with hint of red
            code: [0.85, 0.85, 0.85],
            code_bg: [0.15, 0.15, 0.15],
            quote_bar: [0.40, 0.40, 0.40],
            rule: [0.30, 0.30, 0.30],
        }
    }

    /// High contrast mode: pure black background, maximum contrast.
    /// Meets WCAG AAA (7:1 contrast ratio).
    pub fn high_contrast() -> Self {
        Self {
            background: [0.0, 0.0, 0.0, 1.0],
            body: [1.0, 1.0, 1.0],
            heading: [1.0, 1.0, 0.0],       // Yellow headings
            subtitle: [1.0, 1.0, 1.0],
            secondary: [1.0, 1.0, 1.0],
            byline: [1.0, 0.6, 0.6],        // Light red for byline
            link: [0.0, 1.0, 1.0],          // Cyan links
            code: [1.0, 1.0, 1.0],
            code_bg: [0.15, 0.15, 0.15],
            quote_bar: [1.0, 1.0, 1.0],
            rule: [1.0, 1.0, 1.0],
        }
    }

    /// Create an NSColor for the background.
    pub fn background_color(&self) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.background[0],
            self.background[1],
            self.background[2],
            self.background[3],
        )
    }

    /// Create an NSColor for body text.
    #[allow(dead_code)]
    pub fn body_color(&self) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.body[0],
            self.body[1],
            self.body[2],
            1.0,
        )
    }

    /// Create an NSColor for links.
    pub fn link_color(&self) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(
            self.link[0],
            self.link[1],
            self.link[2],
            1.0,
        )
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mode_cycling() {
        let mode = ColourMode::Light;
        assert_eq!(mode.next(), ColourMode::Dark);
        assert_eq!(mode.next().next(), ColourMode::HighContrast);
        assert_eq!(mode.next().next().next(), ColourMode::Light);
    }

    #[test]
    fn test_mode_names() {
        assert_eq!(ColourMode::Light.name(), "Light");
        assert_eq!(ColourMode::Dark.name(), "Dark");
        assert_eq!(ColourMode::HighContrast.name(), "High Contrast");
    }

    #[test]
    fn test_light_palette_values() {
        let p = ColourPalette::light();
        assert!(p.background[0] > 0.9, "light background should be bright");
        assert!(p.body[0] < 0.3, "light body text should be dark");
    }

    #[test]
    fn test_dark_palette_values() {
        let p = ColourPalette::dark();
        assert!(p.background[0] < 0.2, "dark background should be dark");
        assert!(p.body[0] > 0.8, "dark body text should be light");
    }

    #[test]
    fn test_high_contrast_palette() {
        let p = ColourPalette::high_contrast();
        assert_eq!(p.background[0], 0.0, "high contrast background should be pure black");
        assert_eq!(p.body[0], 1.0, "high contrast body should be pure white");
    }
}
