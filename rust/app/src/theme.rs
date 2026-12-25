//! Shared UI foundations: colour tokens for light and dark, the type scale, spacing, radii,
//! elevation and the grids the screens are laid out on.

use rune::{Color, El, Family, Shadow, TextStyle};

/// Colour tokens for one appearance. Field names follow the design's variables (`gr-bg` is `bg`).
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_2: Color,
    pub line: Color,
    pub control: Color,
    pub control_line: Color,
    pub text: Color,
    pub text_2: Color,
    pub text_3: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub action_hover: Color,
    pub action_pressed: Color,
    pub accent_wash: Color,
    pub needs: Color,
    pub needs_wash: Color,
    pub pull_warning: Color,
    pub pull_error: Color,
    pub wait: Color,
    pub wait_wash: Color,
    pub calm: Color,
    pub calm_wash: Color,
    /// Buttermilk's brand ink, for the "Built with Buttermilk" mark.
    pub bm_ink: Color,
}

impl Theme {
    pub fn new(dark: bool) -> Theme {
        let c = |light: u32, dark_value: u32| Color::srgb(if dark { dark_value } else { light });
        Theme {
            dark,
            bg: c(0xF5F6F8, 0x111316),
            surface: c(0xFFFFFF, 0x17191D),
            surface_2: c(0xF3F4F6, 0x1F2227),
            line: c(0xE6E8EC, 0x2A2D33),
            control: c(0xFFFFFF, 0x22252A),
            control_line: c(0xD5D9DF, 0x363A42),
            text: c(0x16181C, 0xECEDEF),
            text_2: c(0x5B616B, 0xA3A8B0),
            text_3: c(0x8B919A, 0x6E747D),
            accent: c(0x2563EB, 0x4C82F7),
            on_accent: c(0xFFFFFF, 0xFFFFFF),
            action_hover: c(0x2563EB, 0x4C82F7),
            action_pressed: c(0x2563EB, 0x4C82F7),
            accent_wash: c(0xEAF0FD, 0x1C2740),
            needs: c(0xDC3B3B, 0xFF6B6B),
            needs_wash: c(0xFDEEEE, 0x3A1D1F),
            pull_warning: c(0xB87700, 0xF3EC9E),
            pull_error: c(0xB3261E, 0xFFB4AB),
            wait: c(0xB87700, 0xF2B441),
            wait_wash: c(0xFDF3DF, 0x3A2E14),
            calm: c(0x2F9E68, 0x4CC38A),
            calm_wash: c(0xE8F6EF, 0x173227),
            bm_ink: c(0x143F30, 0xF9E9B6),
        }
    }
}

/// The type scale. Sizes and weights are the foundation's; line heights are the ones the design
/// lays text out with: a single line takes the font's natural height (ascender + descender,
/// rounded), a paragraph the scale's leading.
pub mod ty {
    use super::*;

    /// 26/32 bold, tracked −0.4: onboarding step titles.
    pub const DISPLAY: TextStyle = TextStyle::new(26.0, 700.0).lh(32.0).tracking(-0.4);
    /// 20 bold, tracked −0.2: settings pane titles.
    pub const TITLE: TextStyle = TextStyle::new(20.0, 700.0).lh(24.0).tracking(-0.2);
    /// 15 semibold: the panel's overall state, sheet titles.
    pub const HEADLINE: TextStyle = TextStyle::new(15.0, 600.0).lh(18.0);
    /// 13 regular, one line.
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(16.0);
    pub const BODY_MEDIUM: TextStyle = TextStyle::new(13.0, 500.0).lh(16.0);
    pub const BODY_STRONG: TextStyle = TextStyle::new(13.0, 600.0).lh(16.0);
    /// 13/18, for paragraphs.
    pub const BODY_PARAGRAPH: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
    /// 12 regular, one line.
    pub const CALLOUT: TextStyle = TextStyle::new(12.0, 400.0).lh(15.0);
    pub const CALLOUT_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0).lh(15.0);
    pub const CALLOUT_STRONG: TextStyle = TextStyle::new(12.0, 600.0).lh(15.0);
    /// 12/16, for paragraphs.
    pub const CALLOUT_PARAGRAPH: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);
    /// 11 regular, one line.
    pub const CAPTION: TextStyle = TextStyle::new(11.0, 400.0).lh(13.0);
    pub const CAPTION_STRONG: TextStyle = TextStyle::new(11.0, 600.0).lh(13.0);
    /// 11/14, for paragraphs.
    pub const CAPTION_PARAGRAPH: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0);
    /// 10 bold, tracked +0.6, set in capitals: section labels.
    pub const LABEL: TextStyle = TextStyle::new(10.0, 700.0).lh(12.0).tracking(0.6);
    /// Geist Mono 12/16: paths and branch names in settings.
    pub const MONO: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0).mono();
    pub const MONO_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).mono();
    /// Geist Mono 11/14: branch names and timing lines in the panel.
    pub const MONO_SMALL: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0).mono();
    /// The Buttermilk wordmark: Bricolage Grotesque 12 extra-bold, tracked −0.2, at the font's
    /// default optical size (96), the cut the brand kit and the design use.
    pub const WORDMARK: TextStyle = TextStyle::new(12.0, 800.0)
        .lh(15.0)
        .tracking(-0.2)
        .variations("'opsz' 96")
        .family(Family::Named("Bricolage Grotesque"));
}

/// The 4-point spacing scale.
pub mod space {
    pub const S0_5: f32 = 2.0;
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const S10: f32 = 40.0;
}

/// Corner radii.
pub mod radius {
    pub const XS: f32 = 4.0;
    /// Controls.
    pub const SM: f32 = 6.0;
    /// Rows, notices, cards.
    pub const MD: f32 = 8.0;
    /// The panel and windows.
    pub const LG: f32 = 12.0;
    /// Pills, switches and dots: half of anything they round.
    pub const FULL: f32 = 9999.0;
}

/// Grids the screens are built on.
pub mod grid {
    pub const PANEL_WIDTH: f32 = 400.0;
    pub const LEGACY_PANEL_WIDTH: f32 = 360.0;
    pub const PANEL_MARGIN: f32 = 12.0;
    pub const ROW_PADDING: f32 = 10.0;
    pub const MARK_COLUMN: f32 = 16.0;
    pub const MARK_GAP: f32 = 10.0;
    pub const SETTINGS_SIZE: (f32, f32) = (760.0, 600.0);
    pub const SIDEBAR_WIDTH: f32 = 220.0;
    /// Settings content padding: 24 top and bottom, 28 at the sides.
    pub const CONTENT_PADDING: (f32, f32) = (24.0, 28.0);
    pub const FORM_LABEL_COLUMN: f32 = 168.0;
    pub const FORM_GAP: f32 = 16.0;
    pub const ONBOARDING_SIZE: (f32, f32) = (560.0, 440.0);
    pub const ONBOARDING_MARGIN: f32 = 40.0;
    pub const SHEET_WIDTH: f32 = 440.0;
}

/// Shadows. Blur is the CSS blur radius, as in the design.
pub mod elevation {
    use super::*;

    /// Raised controls: y 1, blur 2, black at 6 %.
    pub fn control(e: El) -> El {
        e.shadow(1.0, 2.0, Color::srgba(0x0000000F))
    }

    /// The selected segment (12 %) and switch knobs (20 %): firmer than a control.
    pub fn knob(e: El, alpha: f32) -> El {
        e.shadow(1.0, 2.0, Color::BLACK.alpha(alpha))
    }

    /// The panel: y 2 blur 4 at 8 % and y 12 blur 32 at 16 %.
    pub fn panel(e: El) -> El {
        e.shadow(2.0, 4.0, Color::srgba(0x00000014)).shadow(12.0, 32.0, Color::srgba(0x00000029))
    }

    /// Windows and sheets: y 2 blur 4 at 8 % and y 24 blur 60 at 20 %.
    pub fn window(e: El) -> El {
        e.shadow(2.0, 4.0, Color::srgba(0x00000014)).shadow(24.0, 60.0, Color::srgba(0x00000033))
    }
}

/// Strokes centred on the element's edge, as the design draws strokes: half of `width` is a
/// border inside the box, half a hard spread outside it. Like a Rune border it takes no layout
/// space, so the element keeps the size the design gives it.
pub trait Stroke {
    fn stroke(self, width: f32, color: Color) -> El;
}

impl Stroke for El {
    fn stroke(self, width: f32, color: Color) -> El {
        self.border(width / 2.0, color).box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: width / 2.0,
            color,
            inset: false,
        })
    }
}

/// Shared dark palette for repository setup and tracking controls.
pub fn repository_theme(t: &Theme) -> Theme {
    if t.dark {
        Theme {
            surface: Color::srgb(0x1E1328),
            surface_2: Color::srgb(0x34283D),
            control: Color::srgb(0x1E1328),
            control_line: Color::srgb(0x504454),
            text: Color::srgb(0xF3EEE2),
            text_2: Color::srgb(0xD6CBEA),
            accent: Color::srgb(0xE07A2C),
            on_accent: Color::srgb(0x1E1328),
            action_hover: Color::srgb(0xF09A55),
            action_pressed: Color::srgb(0xCA6623),
            ..*t
        }
    } else {
        *t
    }
}
