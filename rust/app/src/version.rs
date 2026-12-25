//! Release identifiers shared by About and packaging.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Increase for every published build, including rebuilds of the same version.
pub const BUILD: u32 = 3;

pub fn about() -> String {
    format!("Version {VERSION} ({BUILD})")
}

pub fn tag() -> String {
    format!("v{VERSION}")
}

pub fn dmg() -> String {
    format!("Dispatch-{VERSION}.dmg")
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn release_names_follow_the_app_version() {
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(crate::version::tag(), format!("v{version}"));
        assert_eq!(crate::version::dmg(), format!("Dispatch-{version}.dmg"));
        assert_eq!(
            crate::version::about(),
            format!("Version {version} ({})", crate::version::BUILD)
        );
    }
}
