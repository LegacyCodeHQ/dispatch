use crate::{
    GitImpl,
    open_setup::{Setup, inspect},
    storage,
    sync_work::Work,
};
use dispatch::*;

#[derive(Clone, Debug, PartialEq)]
pub enum SetupFailure {
    Inspection(RepositoryProblem),
    Removed(Remote),
    Changed,
    Storage,
}

pub(crate) fn save(
    git: &mut GitImpl,
    configuration: Configuration,
    work: &Work,
    store: &std::path::Path,
    setup: Setup,
    page: SetupPage,
) -> Result<(Configuration, Work), SetupFailure> {
    let fresh = inspect(git, configuration.clone(), setup.path.clone()).map_err(SetupFailure::Inspection)?;
    if let Some(missing) = setup.draft.remotes.0.iter().find(|r| !fresh.draft.remotes.0.contains(r)) {
        return Err(SetupFailure::Removed(missing.clone()));
    }
    if fresh.endpoints != setup.endpoints
        || fresh.inventory != setup.inventory
        || fresh.current != setup.current
        || fresh.draft.remotes != setup.draft.remotes
    {
        return Err(SetupFailure::Changed);
    }
    let SetupReply::SaveDraft { configuration, routes } =
        commit_setup(configuration, setup.path.clone(), setup.draft, page)
    else {
        return Err(SetupFailure::Changed);
    };
    let mut next = work.clone();
    next.reconcile_periods(&configuration);
    // Only destinations used by the saved routes were selected. Publish this candidate
    // with the configuration in one atomic write, never on a failed save.
    for (remote, key) in setup.endpoints {
        if routes.0.iter().any(|route| route.pull.remote == remote || route.push.remote == remote) {
            let label = setup.addresses.iter().find(|(r, _)| r == &remote).map(|(_, label)| label.clone());
            next.approved.insert((setup.path.clone(), remote), (key, label));
        }
    }
    for route in routes.0 {
        let key = (setup.path.clone(), route.branch);
        next.destinations.insert(key.clone(), route.push.remote.clone());
        next.routes.insert(
            key,
            PeriodRoute {
                pull: route.pull,
                push: route.push,
            },
        );
    }
    storage::save_worker(store, &configuration, &next).map_err(|_| SetupFailure::Storage)?;
    Ok((configuration, next))
}
