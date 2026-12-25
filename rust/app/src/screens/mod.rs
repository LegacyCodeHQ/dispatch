//! The screens, composed from [`crate::components`]. Each takes the theme and its view model.

pub mod add_repository;
pub mod review;
pub mod onboarding;
pub mod panel;
pub mod settings;

use rune::{Color, El, TxHandler, el, row};

/// Turns what the person can do on a screen (its `…Act`) into a press handler. The shell gives
/// one; snapshots give [`inert`], which leaves every control without a handler.
pub type On<'a, A> = &'a dyn Fn(A) -> Option<TxHandler>;

/// No handlers: for snapshots.
pub fn inert<A>(_: A) -> Option<TxHandler> {
    None
}

/// Who draws a window's close, minimise and zoom buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    /// The view draws them, as the design does: for snapshots and borderless windows.
    Drawn,
    /// macOS draws them over the content; the view leaves their space empty.
    Native,
}

/// The three window controls, as the design draws them, or their empty space.
pub fn window_controls(chrome: Chrome) -> El {
    let dot = |c: u32| {
        let d = el().size(12.0, 12.0).radius(6.0);
        if chrome == Chrome::Drawn { d.fill(Color::srgb(c)) } else { d }
    };
    row().gap(8.0).child(dot(0xFF5F57)).child(dot(0xFEBC2E)).child(dot(0x28C840))
}
