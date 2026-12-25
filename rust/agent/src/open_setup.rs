use crate::{GitImpl, engine::Engine};
use dispatch::*;

#[derive(Clone, Debug)]
pub struct Setup {
    pub(crate) path: RepositoryPath,
    pub(crate) addresses: Vec<(Remote, String)>,
    pub(crate) endpoints: Vec<(Remote, AddressKey)>,
    pub(crate) current: Branch,
    pub(crate) inventory: Inventory,
    pub(crate) draft: SetupDraft,
}

impl Setup {
    pub fn from_inventory(
        path: RepositoryPath,
        current: Branch,
        remotes: RemoteList,
        inventory: Inventory,
        addresses: Vec<(Remote, String)>,
    ) -> Self {
        let draft = open_setup(remotes, current.clone(), inventory.clone());
        Self {
            path,
            current,
            inventory,
            draft,
            addresses,
            endpoints: Vec::new(),
        }
    }
}

impl Engine {
    pub fn preview(&self, path: RepositoryPath) -> Result<Setup, RepositoryProblem> {
        inspect(&mut crate::new_git_impl(), self.snapshot().configuration, path)
    }
}

pub(crate) fn inspect(
    git: &mut GitImpl,
    configuration: Configuration,
    path: RepositoryPath,
) -> Result<Setup, RepositoryProblem> {
    let path = crate::git_impl::selected_path(&configuration.repositories, path);
    match check_repository(git, configuration, path.clone()) {
        RepositoryCheck::Problem { problem } => Err(problem),
        RepositoryCheck::Ready { remotes, branch } => {
            let inventory = git.inventory(&path).map_err(|_| RepositoryProblem::UnknownRemote)?;
            if !inventory.0.iter().any(|row| row.branch == branch) {
                return Err(RepositoryProblem::DetachedHead);
            }
            let mut addresses = Vec::new();
            let mut endpoints = Vec::new();
            for remote in &remotes.0 {
                let (key, label) = git.address_pair(&path.0, &remote.0).ok_or(RepositoryProblem::UnknownRemote)?;
                if let Some(label) = label {
                    addresses.push((remote.clone(), label));
                }
                endpoints.push((remote.clone(), key));
            }
            let mut setup = Setup::from_inventory(path, branch, remotes, inventory, addresses);
            setup.endpoints = endpoints;
            Ok(setup)
        }
    }
}
