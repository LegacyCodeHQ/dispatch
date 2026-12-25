// Written by buttermilk-rust from dispatch.bm, once: yours from now on.
// Implement the contract `Workspace`, dispatch::Workspace: Buttermilk calls it, and you decide what it does. Keep what each operation promises and assumes: its trait says what.
//
// Both hand the folder to the system through Rune, which launches off the UI thread.

use dispatch::RepositoryPath;

/// The application "Open in Terminal" opens the folder in.
pub const TERMINAL_APPLICATION: &str = "Terminal";

pub struct WorkspaceImpl {
    terminal: String,
}

/// The implementation `main` and the promises' tests use.
pub fn new_workspace_impl() -> WorkspaceImpl {
    WorkspaceImpl { terminal: TERMINAL_APPLICATION.to_string() }
}

impl dispatch::Workspace for WorkspaceImpl {
    /// Opens the terminal application on the folder, which becomes its working directory.
    fn open_terminal(&mut self, path: RepositoryPath) {
        if let Err(e) = rune::open_paths_with(&self.terminal, [path.0.as_str()]) {
            eprintln!("dispatch: couldn't open {} in {}: {e:?}", path.0, self.terminal);
        }
    }

    /// Shows the folder selected in a Finder window.
    fn show_in_finder(&mut self, path: RepositoryPath) {
        if let Err(e) = rune::reveal_path(&path.0) {
            eprintln!("dispatch: couldn't show {} in Finder: {e:?}", path.0);
        }
    }
}
