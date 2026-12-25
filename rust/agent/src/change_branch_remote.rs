//! Validate the menu choice against the current remotes before requesting tracking.
use dispatch::{Branch, Git, Inspection, Listing, Remote, RepositoryPath, listing};
use crate::GitImpl;

pub(crate) fn available(git: &mut GitImpl, path: &RepositoryPath, remote: &Remote) -> bool {
    matches!(git.inspect(path.clone()), Inspection::Repository { remotes, .. }
        if listing(remotes.clone(), remote.clone()) == Listing::ListedRemote)
}

impl crate::engine::Engine {
    pub fn configured_route(&self, path: &RepositoryPath, branch: &Branch) -> Option<dispatch::PeriodRoute> {
        crate::new_git_impl().configured_route(path, branch).ok().flatten()
    }

    /// The publication endpoint displayed when tracking a configured branch.
    pub fn upstream(&self, path: &RepositoryPath, branch: &Branch) -> Option<Remote> {
        self.configured_route(path, branch).map(|r| r.push.remote)
    }
}
