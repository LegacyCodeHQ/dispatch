//! Relocation is serialized with sync and published only after a settings save.
use super::Worker;
use crate::sync_work::Work;
use dispatch::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelocationFailure {
    DifferentRepository,
    CannotVerify,
    AlreadyTracked,
    WriteFailed,
    InterruptedTransfer,
}
use RelocationFailure::*;

fn move_keys<K: Eq + std::hash::Hash, V>(
    map: &mut HashMap<(RepositoryPath, K), V>,
    old: &RepositoryPath,
    new: &RepositoryPath,
) {
    *map = map
        .drain()
        .filter_map(|((path, k), v)| {
            if &path == new {
                return None;
            }
            Some(((if &path == old { new.clone() } else { path }, k), v))
        })
        .collect();
}

impl Work {
    fn relocate(&mut self, old: &RepositoryPath, new: &RepositoryPath) {
        if self.paused.remove(old) { self.paused.insert(new.clone()); }
        move_keys(&mut self.commits, old, new);
        move_keys(&mut self.approved, old, new);
        move_keys(&mut self.notification_periods, old, new);
        move_keys(&mut self.routes, old, new);
        move_keys(&mut self.destinations, old, new);
        move_keys(&mut self.periods, old, new);
        move_keys(&mut self.history, old, new);
        move_keys(&mut self.memory, old, new);
        self.activity.retain(|(p, _), _| p != old && p != new);
        self.reviews = self
            .reviews
            .drain()
            .filter(|(p, _)| p != new)
            .map(|(p, b)| (if &p == old { new.clone() } else { p }, b))
            .collect();
        self.missing_local.retain(|(p, _)| p != old && p != new);
    }

    // Only branches absent at relocation receive this exception. Once seen
    // locally they return to ordinary deletion and rediscovery semantics.
    pub(super) fn restore_waiting_rows(
        &mut self,
        before: &Configuration,
        after: &mut Configuration,
    ) {
        if self.missing_local.is_empty() {
            return;
        }
        for repo in &mut after.repositories.0 {
            let path = &repo.repository.path;
            let Some(previous) = before
                .repositories
                .0
                .iter()
                .find(|r| r.repository.path == *path)
            else {
                continue;
            };
            for (index, row) in previous.branches.0.iter().enumerate() {
                let key = (path.clone(), row.branch.clone());
                if !self.missing_local.contains(&key) {
                    continue;
                }
                let present = repo.branches.0.iter().any(|b| b.branch == row.branch);
                if waiting(row, present) {
                    repo.branches
                        .0
                        .insert(index.min(repo.branches.0.len()), row.clone());
                } else if !present {
                    self.missing_local.remove(&key);
                }
            }
        }
    }
}

fn waiting(row: &TrackedBranch, present: bool) -> bool {
    let listed = if present {
        Tracking::Known
    } else {
        Tracking::Unknown
    };
    relocated_branch(row.decision.clone(), listed) == RelocationBranch::KeepMissingBranch
}

impl Worker {
    pub(super) fn relocate_repository(
        &mut self,
        path: RepositoryPath,
        candidate: RepositoryPath,
    ) -> Result<(), RelocationFailure> {
        let mut proposal = self.configuration.clone();
        let repos = &mut proposal.repositories;
        if !matches!(Path::new(&path.0).try_exists(), Ok(false))
            || !Path::new(&candidate.0).is_absolute()
        {
            return Err(CannotVerify);
        }
        let selected = crate::git_impl::selected_path(repos, candidate.clone());
        if repos.0.iter().any(|r| r.repository.path == selected) {
            return Err(AlreadyTracked);
        }
        let repo = repos
            .0
            .iter_mut()
            .find(|r| r.repository.path == path)
            .ok_or(CannotVerify)?;
        if self
            .work
            .pulls
            .keys()
            .chain(self.work.pushes.keys())
            .any(|(p, _)| p == &path)
        {
            return Err(InterruptedTransfer);
        }
        let folder = crate::git_impl::directory_id(&candidate.0).ok_or(CannotVerify)?;
        let local = self
            .git
            .scan_local(&candidate.0, &repo.repository.remote)
            .ok_or(CannotVerify)?;
        let mut endpoints = HashSet::new();
        let mut saved = RepositoryEvidence(Vec::new());
        for row in &repo.branches.0 {
            if row.decision != BranchDecision::Tracked {
                continue;
            }
            let key = (path.clone(), row.branch.clone());
            if let Some(route) = self.work.routes.get(&key) {
                endpoints.insert(route.pull.remote.clone());
                endpoints.insert(route.push.remote.clone());
            } else {
                endpoints.insert(
                    self.work
                        .destinations
                        .get(&key)
                        .unwrap_or(&repo.repository.remote)
                        .clone(),
                );
            }
            if let Some(id) = self.work.commits.get(&key) {
                saved.0.push(BranchEvidence {
                    branch: row.branch.clone(),
                    id: id.clone(),
                });
            }
        }
        if endpoints.is_empty() {
            return Err(CannotVerify);
        }
        let ancestry = CandidateAncestry::CheckedHistory {
            ids: self.git.reachable_evidence(&candidate, &saved),
        };
        for remote in endpoints {
            let address = |key: Option<AddressKey>| {
                key.map_or(RelocationAddress::AddressUnavailable, |key| {
                    RelocationAddress::NormalizedAddress { key }
                })
            };
            let prior = self
                .work
                .approved
                .get(&(path.clone(), remote.clone()))
                .map(|(key, _)| key.clone());
            let current = self
                .git
                .address_pair(&candidate.0, &remote.0)
                .map(|(key, _)| key);
            match verify_relocation(
                address(prior),
                address(current),
                saved.clone(),
                ancestry.clone(),
            ) {
                RelocationDecision::InspectTrackedBranches => {}
                RelocationDecision::DifferentRepository => return Err(DifferentRepository),
                RelocationDecision::IdentityUnverified => return Err(CannotVerify),
            }
        }
        let mut staged = self.work.clone();
        staged.relocate(&path, &candidate);
        for row in &repo.branches.0 {
            if waiting(row, local.branches.0.iter().any(|b| b.branch == row.branch)) {
                staged
                    .missing_local
                    .insert((candidate.clone(), row.branch.clone()));
            }
        }
        *repo = relocate_verified_repository(repo.clone(), candidate.clone());
        if crate::git_impl::directory_id(&candidate.0) != Some(folder)
            || !matches!(Path::new(&path.0).try_exists(), Ok(false))
        {
            return Err(CannotVerify);
        }
        self.commit_settings(proposal, staged, SettingsEffect::PublishSettings)
            .ok_or(WriteFailed)?;
        self.git
            .offers
            .retain(|(p, _), _| p != &path && p != &candidate);
        self.inspect_addresses();
        self.publish();
        Ok(())
    }
}
