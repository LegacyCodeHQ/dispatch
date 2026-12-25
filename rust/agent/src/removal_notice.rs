use crate::sync_work::Key;
use dispatch::{
    AffectedCount, Branch, BranchDecision, Configuration, RecoveryEvent, Remote, RemovalNotice,
    RepositoryPath, SaveResult, SyncOutcome, removal_notice,
};
use std::collections::{HashMap, HashSet};

type Group = (RepositoryPath, Remote);

pub(crate) fn affected(
    config: &Configuration,
    destinations: &HashMap<Key, Remote>,
    recovery: &crate::engine::address::Reviews,
) -> HashMap<Group, HashSet<Branch>> {
    let mut groups = HashMap::new();
    for repo in &config.repositories.0 {
        let path = &repo.repository.path;
        for row in &repo.branches.0 {
            if row.decision != BranchDecision::Tracked {
                continue;
            }
            let mut inspected = false;
            for ((repo_path, remote), review) in recovery {
                if path != repo_path || !review.branches.contains(&row.branch) {
                    continue;
                }
                inspected = true;
                if matches!(
                    review.plan,
                    dispatch::RecoveryPlan::ChooseReplacement
                        | dispatch::RecoveryPlan::AddRemoteInTerminal
                ) {
                    groups
                        .entry((path.clone(), remote.clone()))
                        .or_insert_with(HashSet::new)
                        .insert(row.branch.clone());
                }
            }
            if inspected || row.state.last_outcome != SyncOutcome::RemoteGone {
                continue;
            }
            let remote = destinations
                .get(&(path.clone(), row.branch.clone()))
                .unwrap_or(&repo.repository.remote);
            groups
                .entry((path.clone(), remote.clone()))
                .or_insert_with(HashSet::new)
                .insert(row.branch.clone());
        }
    }
    groups
}

fn id((path, remote): &Group) -> String {
    format!("removed:{}:{}{}", path.0.len(), path.0, remote.0)
}

#[derive(Default)]
pub(crate) struct RemovalNotices(HashMap<Group, i32>);

impl RemovalNotices {
    // Rune exposes identifiers but no payload on restart. Match them to the
    // saved snapshot before any sync or edit changes the affected branches.
    pub(crate) fn restore(
        &mut self,
        config: &Configuration,
        routes: &HashMap<Key, Remote>,
        recovery: &crate::engine::address::Reviews,
        delivered: &mut HashSet<String>,
    ) {
        for (group, branches) in affected(config, routes, recovery) {
            if delivered.remove(&id(&group)) {
                self.0.insert(group, branches.len() as i32);
            }
        }
        for stale in delivered.drain() {
            rune_notify::remove(&[stale.as_str()]);
        }
    }

    fn changes(&mut self, result: SaveResult, live: HashMap<Group, i32>) -> Vec<(Group, i32)> {
        let mut changes = Vec::new();
        let keys: HashSet<_> = self.0.keys().chain(live.keys()).cloned().collect();
        for key in keys {
            let old = self.0.get(&key).copied().unwrap_or_default();
            let left = live.get(&key).copied().unwrap_or_default();
            match removal_notice(
                RecoveryEvent::PersistRecovery {
                    result: result.clone(),
                },
                AffectedCount(old),
                AffectedCount(left),
            ) {
                RemovalNotice::KeepRemoval => continue,
                RemovalNotice::DismissRemoval => {
                    self.0.remove(&key);
                }
                RemovalNotice::PostRemoval => {
                    self.0.insert(key.clone(), left);
                }
            }
            changes.push((key, left));
        }
        changes
    }

    pub(crate) fn reconcile(
        &mut self,
        result: SaveResult,
        config: &Configuration,
        routes: &HashMap<Key, Remote>,
        recovery: &crate::engine::address::Reviews,
    ) {
        let live = affected(config, routes, recovery)
            .into_iter()
            .map(|(key, branches)| (key, branches.len() as i32))
            .collect();
        for (group, count) in self.changes(result, live) {
            let key = id(&group);
            if count == 0 {
                rune_notify::remove(&[key.as_str()]);
                continue;
            }
            let (path, remote) = group;
            let noun = if count == 1 { "branch" } else { "branches" };
            let title = format!(
                "{} · {} was removed",
                crate::repository_name(&path.0),
                remote.0
            );
            let guidance = match crate::new_git_impl().remotes(&path.0) {
                Some(names) if names.is_empty() => "Add a Git remote to resume syncing.".to_owned(),
                Some(names) if !names.contains(&remote.0) && count > 1 => {
                    format!("Choose one replacement remote for all {count}.")
                }
                Some(names) if !names.contains(&remote.0) => {
                    "Choose a replacement remote.".to_owned()
                }
                _ => "Open Dispatch to review your remotes.".to_owned(),
            };
            let body = format!("Sync paused for {count} {noun}.\n{guidance}");
            rune_notify::post(
                &rune_notify::Notification::new(key, title)
                    .body(body)
                    .group("remote-removals")
                    .info("path", &path.0)
                    .info("removed", &remote.0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_groups_use_only_live_tracked_failures_and_restore_by_identity() {
        let mut config =
            dispatch::launch(dispatch::StoredConfiguration::NoConfiguration).configuration;
        let path = RepositoryPath("/work/notes".into());
        let origin = Remote("origin".into());
        let other = Remote("upstream".into());
        let mut repo =
            dispatch::new_repository(path.clone(), origin.clone(), Branch("main".into()));
        let mut row = repo.branches.0[0].clone();
        row.state.last_outcome = SyncOutcome::RemoteGone;
        for name in ["develop", "develop", "feature/search", "release"] {
            row.branch = Branch(name.into());
            repo.branches.0.push(row.clone());
        }
        let routes = HashMap::from([((path.clone(), row.branch.clone()), other.clone())]);
        row.branch = Branch("ignored".into());
        row.decision = BranchDecision::LeftAlone;
        repo.branches.0.push(row);
        config.repositories.0.push(repo);
        let groups = affected(&config, &routes, &Default::default());
        let key = (path.clone(), origin);
        assert_eq!(groups[&key].len(), 2);
        assert_eq!(groups[&(path, other)].len(), 1);
        let mut notices = RemovalNotices::default();
        notices.restore(
            &config,
            &routes,
            &Default::default(),
            &mut HashSet::from([id(&key)]),
        );
        assert!(
            notices
                .changes(SaveResult::WriteSucceeded, HashMap::from([(key, 2)]))
                .is_empty()
        );
    }

    #[test]
    fn count_changes_only_after_successful_save() {
        let mut notices = RemovalNotices::default();
        let group = (RepositoryPath("/notes".into()), Remote("origin".into()));
        let other = (RepositoryPath("/notes".into()), Remote("upstream".into()));
        let mut reconcile = |save, n| {
            let mut live = HashMap::from([(other.clone(), 1)]);
            if n > 0 {
                live.insert(group.clone(), n);
            }
            notices.changes(save, live)
        };
        let first = reconcile(SaveResult::WriteSucceeded, 3);
        assert_eq!(first.len(), 2);
        assert!(reconcile(SaveResult::WriteFailed, 0).is_empty());
        assert!(reconcile(SaveResult::WriteSucceeded, 3).is_empty());
        assert_eq!(
            reconcile(SaveResult::WriteSucceeded, 2),
            vec![(group.clone(), 2)]
        );
        assert_eq!(
            reconcile(SaveResult::WriteSucceeded, 0),
            vec![(group.clone(), 0)]
        );
        assert!(reconcile(SaveResult::WriteSucceeded, 0).is_empty());
    }
}
