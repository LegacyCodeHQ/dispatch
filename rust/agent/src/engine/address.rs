use super::Worker;
use crate::sync_work::Key;
use dispatch::*;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct AddressReview {
    pub plan: RecoveryPlan,
    pub previous: Option<String>,
    pub current: Option<String>,
    pub key: Option<AddressKey>,
    pub branches: Vec<Branch>,
    pub choices: Vec<(Remote, AddressKey)>,
    pub periods: Vec<String>,
}
pub type Reviews = HashMap<(RepositoryPath, Remote), AddressReview>;

impl Worker {
    pub(super) fn inspect_addresses(&mut self) {
        self.recovery.clear();
        for ((path, remote), (key, label)) in &self.work.approved {
            let Some(repo) = self
                .configuration
                .repositories
                .0
                .iter()
                .find(|r| r.repository.path == *path)
            else {
                continue;
            };
            let branches: Vec<_> = repo
                .branches
                .0
                .iter()
                .filter(|b| b.decision == BranchDecision::Tracked)
                .filter(|b| {
                    let id = (path.clone(), b.branch.clone());
                    match self.work.routes.get(&id) {
                        Some(route) => route.pull.remote == *remote || route.push.remote == *remote,
                        None => self.work.destinations.get(&id).unwrap_or(&repo.repository.remote) == remote,
                    }
                })
                .map(|b| b.branch.clone())
                .collect();
            if branches.is_empty() {
                continue;
            }
            let found = self.git.inspect_destination(path, remote);
            let plan = recover_remote(
                remote.clone(),
                AddressApproval::ApprovedAddress { key: key.clone() },
                found.live.clone(),
            );
            if plan == RecoveryPlan::ResumeOriginal {
                continue;
            }
            let reviewed = match found.live {
                LiveDestination::FoundDestination { name, key } if name == *remote => Some(key),
                _ => None,
            };
            let mut choices = Vec::new();
            if plan == RecoveryPlan::ChooseReplacement {
                for name in self.git.remotes(&path.0).unwrap_or_default() {
                    let candidate = Remote(name);
                    if &candidate == remote {
                        continue;
                    }
                    let Some((address, _)) = self.git.address_pair(&path.0, &candidate.0) else {
                        continue;
                    };
                    if self
                        .work
                        .approved
                        .get(&(path.clone(), candidate.clone()))
                        .is_some_and(|(expected, _)| *expected != address)
                    {
                        continue;
                    }
                    choices.push((candidate, address));
                }
            }
            let periods = branches
                .iter()
                .filter_map(|b| self.work.notification_periods.get(&(path.clone(), b.clone())).cloned())
                .collect();
            self.recovery.insert(
                (path.clone(), remote.clone()),
                AddressReview {
                    plan,
                    previous: label.clone(),
                    current: found.label,
                    key: reviewed,
                    branches,
                    choices,
                    periods,
                },
            );
        }
    }
    pub(super) fn replace_remote(
        &mut self,
        path: RepositoryPath,
        removed: Remote,
        replacement: Remote,
        review: AddressReview,
    ) {
        self.inspect_addresses();
        let id = (path.clone(), removed.clone());
        if self.pending_save.is_some()
            || review.plan != RecoveryPlan::ChooseReplacement
            || self.recovery.get(&id) != Some(&review)
        {
            self.publish();
            return;
        }
        let Some((_, reviewed)) = review.choices.iter().find(|(r, _)| r == &replacement) else {
            return;
        };
        let found = self.git.inspect_destination(&path, &replacement);
        if check_reviewed_address(replacement.clone(), reviewed.clone(), found.live) != ApprovalCheck::SaveReviewed
            || !self
                .git
                .remotes(&path.0)
                .is_some_and(|names| !names.contains(&removed.0))
        {
            self.inspect_addresses();
            self.publish();
            return;
        }
        let mut config = self.configuration.clone();
        let Some(repo) = config.repositories.0.iter_mut().find(|r| r.repository.path == path) else {
            return;
        };
        let mut work = self.work.clone();
        for branch in &review.branches {
            work.route_period(repo, branch, |route| {
                replace_removed_remote(route, removed.clone(), replacement.clone())
            });
            let Some(row) = repo.branches.0.iter_mut().find(|r| r.branch == *branch) else {
                return;
            };
            row.state = SyncState::clone(&FRESH_STATE);
        }
        work.approved.remove(&id);
        work.approved
            .insert((path.clone(), replacement), (reviewed.clone(), found.label));
        work.reconcile_periods(&config);
        if crate::storage::save_worker(&self.store, &config, &work).is_err() {
            self.record_save(SaveResult::WriteFailed);
            self.publish();
            return;
        }
        self.configuration = config;
        self.work = work;
        for branch in review.branches {
            self.git.offers.remove(&(path.clone(), branch.clone()));
            self.notifications.clear(path.clone(), branch);
        }
        self.inspect_addresses();
        self.record_save(SaveResult::WriteSucceeded);
        self.publish();
        self.tick(Request::Scheduled);
    }

    pub(super) fn approve_address(&mut self, path: RepositoryPath, remote: Remote, reviewed: AddressKey) {
        let id = (path.clone(), remote.clone());
        if self.pending_save.is_some()
            || !self
                .recovery
                .get(&id)
                .is_some_and(|r| r.key.as_ref() == Some(&reviewed))
        {
            return;
        }
        let found = self.git.inspect_destination(&path, &remote);
        if check_reviewed_address(remote, reviewed.clone(), found.live) == ApprovalCheck::SaveReviewed {
            let Some((previous, _)) = self.work.approved.get(&id) else {
                return;
            };
            let mut candidate = self.work.clone();
            candidate.approved.insert(id.clone(), (reviewed.clone(), found.label));
            let result = match crate::storage::save_worker(&self.store, &self.configuration, &candidate) {
                Ok(()) => SaveResult::WriteSucceeded,
                Err(_) => SaveResult::WriteFailed,
            };
            let before = AddressApproval::ApprovedAddress { key: previous.clone() };
            if save_address_approval(before.clone(), reviewed, result.clone()) != before {
                self.work = candidate;
            }
            self.record_save(result);
        }
        self.inspect_addresses();
        self.publish();
    }
}
pub(super) fn blocked(reviews: &Reviews, key: &Key) -> bool {
    reviews
        .iter()
        .any(|((path, _), review)| path == &key.0 && review.branches.contains(&key.1))
}

// A track decision can introduce a new destination after Add Repository.
// An existing approval belongs to every user of that remote: never overwrite
// it while starting a tracking period for just one branch.
pub(super) fn remember_new_endpoints(
    git: &crate::GitImpl,
    work: &mut crate::sync_work::Work,
    key: &Key,
    destination: &Remote,
) -> Option<()> {
    let source = work.routes.get(key).map(|route| &route.pull.remote);
    for remote in std::iter::once(destination).chain(source) {
        let id = (key.0.clone(), remote.clone());
        if let std::collections::hash_map::Entry::Vacant(entry) = work.approved.entry(id) {
            entry.insert(git.address_pair(&key.0.0, &remote.0)?);
        }
    }
    Some(())
}
