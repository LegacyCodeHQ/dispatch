//! Dispatch's user interface, built with Rune for macOS.
//!
//! - [`theme`]: the foundation (tokens, type, spacing, radii, elevation, grids).
//! - [`components`]: the design's components, leaf to composite.
//! - [`screens`]: the panel, settings, onboarding and Add Repository sheet.
//! - [`view_model`]: mirrors of the Buttermilk model's types the views read.
//! - [`from_model`]: what the engine publishes, turned into view models.
//! - [`fixtures`]: the data each reference screen shows.
//! - [`gallery`] and [`catalog`]: every component and screen as a headless scene, and which
//!   reference image each is checked against.
//! - [`shell`]: the menu-bar app.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod components;
pub mod fixtures;
pub mod from_model;
pub mod gallery;
mod review_examples;
pub mod icons;
pub mod identity;
pub mod version;
pub mod present;
pub mod screens;
pub mod shell;
pub mod theme;
mod toast;
pub mod tray_icon;
pub mod view_model;

/// The fonts the design is set in: Inter for text, Geist Mono for paths and branches, and
/// Bricolage Grotesque for the Buttermilk wordmark. The new Add Repository
/// screens select Public Sans and JetBrains Mono by name.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
    include_bytes!("../assets/fonts/BricolageGrotesque.ttf"),
    include_bytes!("../assets/fonts/PublicSans.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono.ttf"),
];

/// The sans and mono families, as CSS family lists.
pub const FAMILIES: (&str, &str) = ("Inter", "Geist Mono");
