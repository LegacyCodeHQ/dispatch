//! A discovery must still exist when Confirm reaches the serialized worker.
//! Stage the decision and route together. Never start Git from a failed write.
use super::{Branch, BranchReply, Remote, RepositoryPath, Worker, guarded, storage};
use dispatch as m;

pub enum Confirmation {
    Saved,
    Stale,
    Deleted,
    LookupFailed,
    Draft(m::InboxDraft, Vec<String>),
}

impl Worker {
    pub(super) fn confirm_discovery(
        &mut self,
        path: RepositoryPath,
        branch: Branch,
        draft: m::InboxDraft,
        ignored: bool,
    ) -> Confirmation {
        let Some(b) = self
            .configuration
            .repositories
            .0
            .iter()
            .find(|r| r.repository.path == path)
            .and_then(|r| r.branches.0.iter().find(|b| b.branch == branch))
        else {
            return Confirmation::Stale;
        };
        // Project an ignored branch into the picker only. Keep its stored
        // decision unchanged until the tracking transaction succeeds.
        let decision = match (&b.decision, ignored) {
            (m::BranchDecision::LeftAlone, true) => m::BranchDecision::Asked,
            (m::BranchDecision::Found { .. } | m::BranchDecision::Asked, false) => b.decision.clone(),
            _ => return Confirmation::Stale,
        };
        let row = m::InboxRow {
            decision,
            draft,
            undo: m::InboxUndo::NoUndo,
        };
        if self.git.missing_local_branch(&path, &branch) {
            let presence = m::inbox_presence(m::InboxPresence::LiveBranch { row }, m::PresenceEvent::LocalDeleted);
            if presence == m::InboxPresence::DeletedNotice {
                // Only this pending branch has a confirmed missing ref.
                if let Some(repo) = self
                    .configuration
                    .repositories
                    .0
                    .iter_mut()
                    .find(|r| r.repository.path == path)
                {
                    repo.branches.0.retain(|b| b.branch != branch);
                }
                self.save();
                self.publish();
            }
            return Confirmation::Deleted;
        }
        let Some(names) = self.git.remotes(&path.0) else {
            return Confirmation::LookupFailed;
        };
        let remotes = m::RemoteList(names.iter().cloned().map(Remote).collect());
        let checked = m::inbox_step(row, m::InboxEvent::ConfirmChoice { remotes });
        let m::InboxDraft::RequestTracking { remote } = checked.draft.clone() else {
            return Confirmation::Draft(checked.draft, names);
        };
        let Ok(route) = self.git.configured_route(&path, &branch) else {
            return Confirmation::LookupFailed;
        };
        let key = (path.clone(), branch.clone());
        let Some(BranchReply::StartTracking { configuration, request }) = guarded("trackBranch", || {
            m::track_branch(self.configuration.clone(), path, branch)
        }) else {
            return Confirmation::Stale;
        };
        let mut work = self.work.clone();
        if let Some(route) = work.routes.get(&key).cloned().or(route) {
            work.routes.insert(key.clone(), m::publish_to(route, remote.clone()));
        }
        if super::address::remember_new_endpoints(&self.git, &mut work, &key, &remote).is_none() {
            return Confirmation::LookupFailed;
        }
        work.destinations.insert(key, remote);
        work.reconcile_periods(&configuration);
        if self.pending_save.is_some() || storage::save_worker(&self.store, &configuration, &work).is_err() {
            return Confirmation::Draft(m::inbox_step(checked, m::InboxEvent::TrackingSaveFailed).draft, names);
        }
        self.work = work;
        self.configuration = configuration;
        self.publish();
        self.tick(request);
        Confirmation::Saved
    }
}
