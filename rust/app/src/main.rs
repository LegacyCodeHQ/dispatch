//! Dispatch: a menu-bar app that keeps Git branches pushed and pulled.
//!
//! `cargo run -p dispatch` starts the menu-bar app. Headless flags (`--snap`, `--tree`,
//! `--list-scenes`, ...) render the gallery of components and screens instead; see the README.

#![forbid(unsafe_code)]

/// Flags that make a Rune app render headless instead of opening its windows.
const HEADLESS_FLAGS: &[&str] = &[
    "--snap", "--tree", "--script", "--list-scenes", "--list-windows", "--trace", "--strip", "--video",
    "--html", "--plan", "--list-stories",
];

fn main() {
    use dispatch_app::version;
    let identity = &dispatch_app::identity::BUILD;
    match std::env::args().nth(1).as_deref() {
        Some("--version") => return println!("{}", version::VERSION),
        Some("--build-number") => return println!("{}", version::BUILD),
        Some("--release-info") => {
            println!("version={}", version::VERSION);
            println!("build={}", version::BUILD);
            println!("tag={}", version::tag());
            println!("dmg={}", version::dmg());
            return;
        }
        Some("--bundle-name") => return println!("{}", identity.name.0),
        Some("--bundle-id") => return println!("{}", identity.bundle.0),
        Some("--bundle-icon") => return println!("{}", dispatch_app::identity::icon_path()),
        Some("--store-path") => return println!("{}", dispatch_app::shell::store_path().display()),
        _ => {}
    }
    if std::env::args().any(|a| HEADLESS_FLAGS.contains(&a.as_str())) {
        if !cfg!(debug_assertions) {
            eprintln!("Gallery flags require a debug build.");
            std::process::exit(2);
        }
        dispatch_app::gallery::run();
    } else {
        if let Err(err) = migrate_store(&dispatch_app::shell::store_path(), cfg!(feature = "production"),
                                        option_env!("DISPATCH_PREVIOUS_FOLDER")) {
            eprintln!("Dispatch could not import the previous configuration: {err}");
            std::process::exit(1);
        }
        #[cfg(dispatch_sparkle)]
        dispatch_app::shell::run_with_updater(dispatch_updater::connect, dispatch_updater::install, dispatch_updater::check);
        #[cfg(not(dispatch_sparkle))]
        dispatch_app::shell::run();
    }
}

// Only an explicitly configured production build imports an earlier store.
// Publish a complete copy without replacing a concurrent first save.
fn migrate_store(path: &std::path::Path, production: bool, previous: Option<&str>) -> std::io::Result<()> {
    use std::{fs, io};
    use std::os::unix::fs::OpenOptionsExt;

    let (true, Some(folder)) = (production, previous) else { return Ok(()) };
    if path.try_exists()? { return Ok(()) }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = dir.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if !matches!(std::path::Path::new(folder).file_name(), Some(name) if name == folder) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let source = parent.join(folder).join("configuration.json");
    let mut input = match fs::File::open(&source) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".import-{}", std::process::id()));
    let mut output = fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&temp)?;
    let result = (|| {
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        match fs::hard_link(&temp, path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
            other => other,
        }
    })();
    let _ = fs::remove_file(temp);
    result
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn migration_copies_production_once_and_leaves_development_alone() {
        let root = std::env::temp_dir().join(format!("dispatch-upgrade-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let old = root.join("Previous/configuration.json");
        let new = root.join("Dispatch/configuration.json");
        let migrate = |production| super::migrate_store(&new, production, Some("Previous"));
        migrate(true).unwrap();
        assert!(!new.exists());
        fs::create_dir(root.join("Previous")).unwrap();
        fs::write(&old, b"original").unwrap();
        migrate(false).unwrap();
        assert!(!new.exists());
        migrate(true).unwrap();
        assert_eq!(fs::read(&new).unwrap(), b"original");
        fs::write(&new, b"newer").unwrap();
        migrate(true).unwrap();
        assert_eq!(fs::read(&new).unwrap(), b"newer");
        assert_eq!(fs::read(&old).unwrap(), b"original");
        fs::remove_dir_all(root).unwrap();
    }
}
