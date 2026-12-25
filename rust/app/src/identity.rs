//! The binary and its packager use the same compiled Buttermilk profile.
use dispatch::{ApplicationIdentity, BuildCommand, application_identity};
use std::sync::LazyLock;

pub static BUILD: LazyLock<ApplicationIdentity> = LazyLock::new(|| {
    application_identity(if cfg!(feature = "production") {
        BuildCommand::ReleaseBuild
    } else {
        BuildCommand::BundleBuild
    })
});

/// Source paths are relative to the Rust workspace where Rune packages the app.
pub fn icon_path() -> &'static str {
    match BUILD.application_icon {
        dispatch::ApplicationIcon::GridIcon => "app/src/dev-icon.png",
        dispatch::ApplicationIcon::StandardIcon => "app/src/standard-icon.png",
    }
}

pub fn icon_pixels() -> rune::Pixels {
    let bytes: &[u8] = match BUILD.application_icon {
        dispatch::ApplicationIcon::GridIcon => include_bytes!("dev-icon.png"),
        dispatch::ApplicationIcon::StandardIcon => include_bytes!("standard-icon.png"),
    };
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!((info.width, info.height, info.color_type), (1024, 1024, png::ColorType::Rgba));
    rune::Pixels::from_rgba(1024, 1024, data)
}
