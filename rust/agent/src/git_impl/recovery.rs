//! One batch may push several branches before tick returns their histories.
//! Keep every intent in each checkpoint until the batch result replaces it.
use super::GitImpl;
use dispatch::{CheckpointAction, SaveRetry, SyncMemory, TransferKind};
use dispatch::{CommitId, PushBasis, PushCondition, PushOutcome, push_condition};
use crate::sync_work::{Batch, Key, PullIntent, PushIntent, Work};
use dispatch::{RemoteEvent, record_remote, RemoteHistory, Configuration, FetchOutcome, PushObservation, Remote, SyncPlan, recover_push, CommitCount, WorktreeCheck};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

// Only a successful inspection can produce a lease. A missing inspection
// is distinct from a successful observation of an absent branch.
pub(super) struct InspectedBranch {
    key: Key,
    remote: Remote,
    destination: String,
    local: String,
    tip: Option<String>,
}

pub(super) struct Journal {
    store: PathBuf,
    config: Configuration,
    pub(super) work: Work,
    plans: HashMap<Key, SyncPlan>,
    confirmed: HashMap<Key, (dispatch::SyncOutcome, String)>,
    resolved: HashSet<Key>,
    skipped: HashSet<dispatch::RepositoryPath>,
    deferred: HashSet<Key>,
    retry: SaveRetry,
}

impl GitImpl {
    pub(crate) fn begin_batch(&mut self, store: &Path, config: &Configuration, work: &Work, batch: &Batch, retry: SaveRetry) {
        self.begin_access(config, work);
        self.inspection = None;
        self.journal = Some(Journal {
            store: store.to_owned(), config: config.clone(), work: work.clone(),
            plans: batch.plans.iter().map(|(k, (p, _))| (k.clone(), p.clone())).collect(),
            confirmed: HashMap::new(), resolved: HashSet::new(),
            skipped: HashSet::new(), deferred: HashSet::new(), retry,
        });
    }

    pub(super) fn confirm_commit(&mut self, key: &Key, outcome: dispatch::SyncOutcome, commit: &str) {
        if let Some(journal) = &mut self.journal {
            journal.confirmed.insert(key.clone(), (outcome, commit.to_owned()));
        }
    }

    pub(super) fn skip_repository(&mut self, path: dispatch::RepositoryPath) {
        if let Some(journal) = &mut self.journal { journal.skipped.insert(path); }
    }

    pub(crate) fn finish_batch(&mut self, work: &mut Work) {
        self.inspection = None;
        let mut journal = self.journal.take().expect("batch started");
        // Dispatch is planned before the scan. A skipped transfer must
        // neither consume queued work nor turn an interruption into a failure.
        for (key, plan) in &journal.plans {
            if !journal.skipped.contains(&key.0) { continue; }
            if matches!(plan, SyncPlan::Starting { .. } | SyncPlan::Reconnecting { .. } | SyncPlan::PausedPull { .. }) {
                work.memory.remove(key);
                if let Some(saved) = journal.work.memory.get(key) {
                    work.memory.insert(key.clone(), saved.clone());
                }
                if !matches!(plan, SyncPlan::PausedPull { .. }) {
                    work.activity.remove(key);
                }
            }
        }
        // A deferred write did not start Git. Keep interrupted intents and
        // carry the unspent request into the next eligible worker tick.
        for key in &journal.deferred {
            if let Some(plan) = journal.plans.remove(key) {
                let previous = journal.work.memory.get(key).cloned().unwrap_or(SyncMemory::Ready);
                let pending = dispatch::deferred_memory(dispatch::dispatch_decision(plan), previous);
                work.memory.insert(key.clone(), pending);
                work.activity.remove(key);
            }
        }
        journal.plans.retain(|key, _| !journal.skipped.contains(&key.0));
        journal.work.pushes.retain(|key, intent| {
            if matches!(journal.plans.get(key), Some(SyncPlan::Starting { .. } | SyncPlan::Reconnecting { .. })) {
                // A recorded failure re-enters ordinary retry scheduling. Retain
                // the target for reconciliation when that retry becomes due.
                intent.interrupted = false;
            }
            !journal.resolved.contains(key)
        });
        work.pushes = journal.work.pushes;
        journal.work.pulls.retain(|key, intent| {
            if matches!(journal.plans.get(key), Some(SyncPlan::Starting { .. } | SyncPlan::Reconnecting { .. })) {
                intent.interrupted = false;
            }
            !journal.resolved.contains(key)
        });
        work.pulls = journal.work.pulls;
        work.paused = journal.work.paused;
        work.missing_local = journal.work.missing_local;
        work.commits = journal.work.commits;
        for (key, (outcome, commit)) in journal.confirmed {
            work.record_commit(&key, outcome, &commit);
        }
        work.history = journal.work.history;
        work.approved = journal.work.approved;
        work.periods = journal.work.periods;
        work.notification_periods = journal.work.notification_periods;
        work.destinations = journal.work.destinations;
        work.routes = journal.work.routes;
        work.reviews = journal.work.reviews;
        work.memory.retain(|k, _| !matches!(work.history.get(k), Some(RemoteHistory::AwaitingChoice | RemoteHistory::VerificationPending)));
    }

    pub(super) fn route(&self, key: &Key) -> Option<&dispatch::PeriodRoute> {
        self.journal.as_ref()?.work.routes.get(key)
    }

    pub(super) fn push_branch<'a>(&'a self, key: &'a Key) -> &'a dispatch::Branch {
        self.route(key).map_or(&key.1, |r| &r.push.branch)
    }

    pub(super) fn record_review(&mut self, key: &Key, history: dispatch::EndpointHistory) {
        use dispatch::RouteReview::*;
        let Some(journal) = &mut self.journal else { return };
        let reviews = &mut journal.work.reviews;
        let old = if reviews.contains(key) { ReviewRequired } else { ClearRoute };
        match dispatch::review_for(history, old) {
            ReviewRequired => { reviews.insert(key.clone()); }
            ClearRoute => { reviews.remove(key); }
        }
    }

    pub(super) fn has_pull(&self, key: &Key) -> bool {
        self.journal.as_ref().is_some_and(|j| j.work.pulls.contains_key(key))
    }

    pub(super) fn inspected_local(&self, key: &Key) -> Option<&str> {
        self.inspection.as_ref().filter(|seen| seen.key == *key).map(|seen| seen.local.as_str())
    }

    pub(super) fn select_source(&mut self, key: &Key, source: &str) {
        if let Some(seen) = self.inspection.as_mut().filter(|seen| seen.key == *key) {
            seen.tip = Some(source.into());
        }
    }

    fn tip(&self, key: &Key) -> Option<String> {
        let branch = format!("refs/heads/{}", key.1.0);
        let r = self.run(&key.0.0, &["rev-parse", "--verify", &branch]);
        r.ok.then(|| r.stdout.trim().to_owned())
    }

    // Store an identity for the destination without saving credentials from the URL.
    fn destination(&self, dir: &str, remote: &Remote) -> Option<String> {
        self.url_identity(dir, &["remote", "get-url", "--push", "--all", &remote.0])
    }

    // Bind interrupted transfers to both the URL identity and the exact ref.
    // Same-name records keep the original format for existing stores.
    fn transfer_id(&self, key: &Key, remote: &Remote, push: bool) -> Option<String> {
        let id = if push { self.destination(&key.0.0, remote) } else { self.fetch_identity(&key.0.0, remote) }?;
        Some(self.ref_identity(key, id, push))
    }

    fn ref_identity(&self, key: &Key, id: String, push: bool) -> String {
        let branch = self.route(key).map(|r| if push { &r.push.branch } else { &r.pull.branch }).unwrap_or(&key.1);
        if branch == &key.1 { id } else { format!("{id}:refs/heads/{}", branch.0) }
    }

    fn url_identity(&self, dir: &str, args: &[&str]) -> Option<String> {
        let urls = self.run(dir, args);
        if !urls.ok || urls.stdout.lines().count() != 1 { return None; }
        let mut hash = self.command(dir, &["hash-object", "--stdin"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        hash.stdin.take()?.write_all(urls.stdout.as_bytes()).ok()?;
        let out = hash.wait_with_output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    pub(super) fn prepare_push(&mut self, key: &Key, remote: &Remote) -> Result<(String, String), PushOutcome> {
        let inspection = self.inspection.take();
        let commit = self.tip(key).ok_or(PushOutcome::Rejected)?;
        let destination = self.transfer_id(key, remote, true).ok_or(PushOutcome::Rejected)?;
        let basis = match inspection {
            None => PushBasis::Uninspected,
            Some(seen) if seen.key != *key || seen.remote != *remote || seen.destination != destination
                || seen.local != commit => PushBasis::InspectionChanged,
            Some(seen) => match seen.tip {
                None => PushBasis::ObservedAbsent,
                Some(tip) => {
                    // A matching lease alone would permit a non-fast-forward.
                    // Check the exact commit we will send against real Git ancestry.
                    let ancestor = self.command(&key.0.0, &["--no-replace-objects", "merge-base", "--is-ancestor", &tip, &commit])
                        .env("GIT_GRAFT_FILE", "/dev/null").output().is_ok_and(|o| o.status.success());
                    if ancestor { PushBasis::ObservedAncestor { tip: CommitId(tip) } }
                    else { PushBasis::UnverifiedAncestry }
                }
            },
        };
        let expected = match push_condition(basis.clone()) {
            PushCondition::CreateIfAbsent => String::new(),
            PushCondition::UpdateIfUnchanged { expected } => expected.0,
            PushCondition::RefusePush if basis == PushBasis::Uninspected => return Err(PushOutcome::Unreachable),
            PushCondition::RefusePush => return Err(PushOutcome::Rejected),
        };
        if let Some(journal) = &mut self.journal {
            if !journal.allow_checkpoint(key, TransferKind::OutgoingPush) { return Err(PushOutcome::PushDeferred); }
            if journal.checkpoint(key, remote, &commit, destination, expected.is_empty()).is_none() {
                return Err(if journal.deferred.contains(key) { PushOutcome::PushDeferred } else { PushOutcome::Rejected });
            }
        }
        Ok((commit, expected))
    }

    fn restored_tip(&self, dir: &str, remote: &Remote, reference: &str) -> Option<Option<String>> {
        let reply = self.run_network(dir, remote, &["ls-remote", "--refs", "--", &remote.0, reference])?;
        // Only a successful empty advertisement proves absence.
        if reply.ok && reply.stdout.is_empty() { return Some(None); }
        let (oid, name) = reply.stdout.trim_end_matches('\n').split_once('\t')?;
        (reply.ok && name == reference && matches!(oid.len(), 40 | 64)
            && oid.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Some(oid.to_owned()))
    }

    // Fetch only objects. Reject a race with a second remote update.
    fn verify_objects(&self, dir: &str, remote: &Remote, reference: &str, tip: &str) -> Option<()> {
        let fetched = self.run_network(dir, remote, &["fetch", "--quiet", "--no-tags", "--no-write-fetch-head",
            "--refmap=", "--", &remote.0, reference])?;
        (fetched.ok && self.restored_tip(dir, remote, reference)?? == tip).then_some(())
    }

    // Observe the exact configured ref without updating tracking refs or creating
    // a push lease. Both ends of a split route must agree before resuming.
    fn restored_branch(&self, key: &Key, remote: &Remote) -> Option<Restoration> {
        let dir = &key.0.0;
        let route = self.route(key);
        if route.is_some_and(|r| &r.push.remote != remote) { return None; }
        let source = self.fetch_identity(dir, remote)?;
        if self.destination(dir, remote).as_ref() != Some(&source) { return None; }
        // Use the same ref-qualified identity that prepare_push will revalidate.
        let destination = self.ref_identity(key, source, true);
        let local = self.tip(key)?;
        let reference = format!("refs/heads/{}", self.push_branch(key).0);
        let Some(target) = self.restored_tip(dir, remote, &reference)? else {
            if self.tip(key)? != local { return None; }
            return Some(Restoration::Missing);
        };
        if local != target {
            self.verify_objects(dir, remote, &reference, &target)?;
        }
        if let Some(r) = route.filter(|r| r.pull != r.push) {
            let source = format!("refs/heads/{}", r.pull.branch.0);
            let tip = self.restored_tip(dir, &r.pull.remote, &source)??;
            if tip != target {
                self.verify_objects(dir, &r.pull.remote, &source, &tip)?;
                let shallow = self.run(dir, &["rev-parse", "--is-shallow-repository"]);
                if !shallow.ok || shallow.stdout.trim() != "false" { return None; }
                if !matches!(self.compare_tips(dir, &tip, &target), FetchOutcome::Diverged { .. })
                    || self.restored_tip(dir, remote, &reference)?? != target
                    || self.tip(key)? != local { return None; }
                return Some(Restoration::Independent);
            }
        }
        if self.tip(key)? != local { return None; }
        Some(Restoration::Present(InspectedBranch { key: key.clone(), remote: remote.clone(), destination, local, tip: Some(target) }))
    }

    pub(super) fn check_restoration(&mut self, key: &Key, remote: &Remote) -> Option<FetchOutcome> {
        use dispatch::RestorationEvidence::*;
        if !matches!(self.journal.as_ref()?.work.history.get(key), Some(RemoteHistory::AwaitingChoice | RemoteHistory::VerificationPending)) { return None; }
        let observed = self.restored_branch(key, remote);
        let evidence = match &observed {
            Some(Restoration::Missing) => ConfirmedMissing,
            Some(Restoration::Independent) => {
                self.record_review(key, dispatch::EndpointHistory::Independent);
                RestoredConflict
            }
            Some(Restoration::Present(InspectedBranch { local, tip: Some(target), .. })) if local == target => MatchedTip,
            Some(Restoration::Present(InspectedBranch { local, tip: Some(target), .. })) => match self.compare_tips(&key.0.0, local, target) {
                FetchOutcome::Ahead => RestoredAncestor,
                FetchOutcome::Incoming { count } => RestoredIncoming { count },
                FetchOutcome::Diverged { ahead, behind } => RestoredDivergence { ahead, behind },
                _ => UnconfirmedTip,
            },
            _ => UnconfirmedTip,
        };
        self.journal.as_mut()?.work.history.insert(key.clone(), dispatch::restoration_history(evidence.clone()));
        let result = dispatch::restoration_outcome(evidence);
        if matches!(result, FetchOutcome::UpToDate | FetchOutcome::Ahead | FetchOutcome::Incoming { .. }) {
            if let Some(Restoration::Present(branch)) = observed { self.inspection = Some(branch); }
        }
        Some(result)
    }

    pub(super) fn clear_refused_push_checkpoint(&mut self, key: &Key) {
        if let Some(journal) = &mut self.journal {
            journal.work.pushes.remove(key);
        }
    }

    pub(super) fn resolve(&mut self, key: Key) {
        if let Some(j) = &mut self.journal { j.resolved.insert(key); }
    }

    // A successful fetch need not cover the requested branch. Inspect the
    // advertised ref, distinguishing an empty reply from an inspection error.
    pub(super) fn inspect_branch(&mut self, key: &Key, remote: &Remote) -> Option<FetchOutcome> {
        let dir = &key.0.0;
        let branch = format!("refs/heads/{}", self.push_branch(key).0);
        let Some(mut destination) = self.fetch_identity(dir, remote) else { return Some(FetchOutcome::FetchUnreachable) };
        if self.push_branch(key) != &key.1 { destination.push_str(&format!(":{branch}")); }
        let Some(local) = self.tip(key) else { return Some(FetchOutcome::FetchUnreachable) };
        let observed = |tip| InspectedBranch { key: key.clone(), remote: remote.clone(), destination, local, tip };
        let Some(r) = self.run_network(dir, remote, &["ls-remote", "--refs", "--", &remote.0, &branch])
            .filter(|r| r.ok) else { return Some(FetchOutcome::FetchUnreachable) };
        if r.stdout.is_empty() {
            let Some(journal) = self.journal.as_mut() else {
                self.inspection = Some(observed(None));
                return Some(FetchOutcome::Ahead);
            };
            let Some(repo) = journal.config.repositories.0.iter().find(|r| r.repository.path == key.0)
                else { return Some(FetchOutcome::FetchUnreachable) };
            let direction = dispatch::effective_policy(journal.config.policy.clone(), repo.repository.overrides.clone()).direction;
            let history = journal.work.history.get(key).cloned().unwrap_or(RemoteHistory::UnseenRemote);
            let action = dispatch::missing_remote(history, direction);
            if action == FetchOutcome::BranchAbsent {
                journal.work.history.insert(key.clone(), record_remote(RemoteEvent::ConfirmationNeeded));
                journal.work.pushes.remove(key);
                journal.work.pulls.remove(key);
            } else if action == FetchOutcome::Ahead {
                self.inspection = Some(observed(None));
            }
            return Some(action);
        }
        let Some((target, name)) = r.stdout.trim_end_matches('\n').split_once('\t') else { return Some(FetchOutcome::FetchUnreachable) };
        if name != branch || !matches!(target.len(), 40 | 64) || !target.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(FetchOutcome::FetchUnreachable);
        }
        if let Some(journal) = self.journal.as_mut() {
            journal.work.history.insert(key.clone(), record_remote(RemoteEvent::RefSeen));
        }
        self.inspection = Some(observed(Some(target.to_owned())));
        None
    }

    pub(super) fn advertised_tip(&self, key: &Key) -> Option<&str> {
        self.inspection.as_ref().filter(|seen| seen.key == *key)?.tip.as_deref()
    }

    pub(super) fn destination_changed(&self, key: &Key, remote: &Remote) -> Option<FetchOutcome> {
        let journal = self.journal.as_ref()?;
        if let Some(intent) = journal.work.pushes.get(key) {
            if remote != &intent.remote || self.transfer_id(key, remote, true).as_ref() != Some(&intent.destination) {
                return Some(FetchOutcome::PushReview);
            }
        }
        if let Some(intent) = journal.work.pulls.get(key) {
            let remote = self.route(key).map_or(remote, |r| &r.pull.remote);
            if remote != &intent.remote || self.transfer_id(key, remote, false).as_ref() != Some(&intent.destination) {
                return Some(FetchOutcome::PullReview);
            }
        }
        None
    }

    pub(super) fn recovery(&mut self, key: &Key, remote: &Remote) -> Option<FetchOutcome> {
        let intent = self.journal.as_ref()?.work.pushes.get(key)?;
        let observation = self.observe(key, remote, intent);
        let commit = intent.commit.clone();
        let result = recover_push(observation);
        if result == FetchOutcome::TransferAccepted {
            self.confirm_commit(key, dispatch::SyncOutcome::Pushed, &commit);
        }
        if !matches!(result, FetchOutcome::FetchUnreachable | FetchOutcome::Ahead) {
            self.resolve(key.clone());
        }
        Some(result)
    }

    fn observe(&self, key: &Key, remote: &Remote, intent: &PushIntent) -> PushObservation {
        use PushObservation::*;
        let dir = &key.0.0;
        if remote != &intent.remote || self.transfer_id(key, remote, true).as_ref() != Some(&intent.destination) {
            return ChangedTarget;
        }
        // A tracking ref can be stale or excluded by a custom fetch refspec.
        // Confirm the actual advertised branch before deciding to replay.
        let read = self.run(dir, &["remote", "get-url", &remote.0]);
        let write = self.run(dir, &["remote", "get-url", "--push", &remote.0]);
        if !read.ok || !write.ok || read.stdout != write.stdout { return ChangedTarget; }
        let Some(target) = self.advertised_tip(key) else { return CannotInspect };
        let same = self.tip(key).as_ref() == Some(&intent.commit);
        let counts = self.run(dir, &["rev-list", "--left-right", "--count", &format!("{}...{target}", intent.commit)]);
        if !counts.ok { return CannotInspect; }
        let n: Vec<_> = counts.stdout.split_whitespace().map(str::parse::<i32>).collect();
        match n.as_slice() {
            [Ok(0), Ok(0)] if same => ContainsTarget,
            [Ok(0), Ok(_)] if same => AdvancedRemote,
            _ if !same => ChangedTarget,
            [Ok(_), Ok(0)] => CanAdvance,
            [Ok(a), Ok(b)] => SplitHistory { ahead: CommitCount(*a), behind: CommitCount(*b) },
            _ => CannotInspect,
        }
    }
}

impl GitImpl {
    // Never interpret a failed worktree listing as an unchecked-out branch.
    pub(super) fn checkout(&self, key: &Key) -> Option<Option<String>> {
        let listed = self.run(&key.0.0, &["worktree", "list", "--porcelain", "-z"]);
        if !listed.ok || !listed.stdout.starts_with("worktree ") { return None; }
        let mut path = None;
        let mut found = None;
        let expected = format!("branch refs/heads/{}", key.1.0);
        for line in listed.stdout.split('\0') {
            if let Some(at) = line.strip_prefix("worktree ") {
                path = Some(at);
            } else if line == expected {
                if found.is_some() { return None; }
                let at = path?;
                if at.contains('\u{fffd}') { return None; }
                found = Some(at.to_string());
            }
        }
        Some(found)
    }

    pub(crate) fn pull_tree(&self, key: &Key, intent: &PullIntent) -> WorktreeCheck {
        use dispatch::PullPauseReason::*;
        use WorktreeCheck::*;
        let pause = |reason| PausedTree { reason };
        let Some(checkout) = self.checkout(key) else { return pause(RepositoryUnavailable) };
        // Rebase can detach HEAD. Only inspect the recorded checkout if Git still
        // lists it for this repository. A changed checkout never authorizes replay.
        let changed = checkout != intent.checkout;
        let Some(at) = intent.checkout.as_deref() else {
            return if changed { pause(CheckoutChanged) } else { CleanTree };
        };
        if changed {
            let listed = self.run(&key.0.0, &["worktree", "list", "--porcelain", "-z"]);
            if !listed.ok { return pause(RepositoryUnavailable); }
            if !listed.stdout.split('\0').any(|line| line.strip_prefix("worktree ") == Some(at)) {
                return pause(CheckoutChanged);
            }
        }
        if !Path::new(at).is_dir() { return pause(RepositoryUnavailable); }
        let git = self.run(at, &["rev-parse", "--absolute-git-dir"]);
        if !git.ok || git.stdout.trim().is_empty() { return pause(RepositoryUnavailable); }
        let git = Path::new(git.stdout.trim_end_matches('\n'));
        for (name, reason) in [
            ("index.lock", IndexLocked), ("rebase-merge", RebaseInProgress),
            ("rebase-apply/rebasing", RebaseInProgress), ("rebase-apply", GitOperation),
            ("MERGE_HEAD", MergeInProgress), ("CHERRY_PICK_HEAD", CherryPickInProgress),
            ("REVERT_HEAD", RevertInProgress), ("sequencer", GitOperation),
        ] {
            match git.join(name).try_exists() {
                Ok(true) => return pause(reason),
                Err(_) => return pause(StatusUnreadable),
                Ok(false) => {}
            }
        }
        if changed { return pause(CheckoutChanged); }
        let head = self.run(at, &["symbolic-ref", "-q", "HEAD"]);
        if !head.ok { return pause(StatusUnreadable); }
        if head.stdout.trim() != format!("refs/heads/{}", key.1.0) { return pause(CheckoutChanged); }
        let status = self.run(at, &["status", "--porcelain=v1", "--untracked-files=all", "--ignore-submodules=none"]);
        if !status.ok || !status.stderr.is_empty() { pause(StatusUnreadable) }
        else if status.stdout.is_empty() { CleanTree }
        else { pause(LocalChanges) }
    }

    fn fetch_identity(&self, dir: &str, remote: &Remote) -> Option<String> {
        self.url_identity(dir, &["remote", "get-url", &remote.0])
    }

    pub(super) fn pull_paused(&mut self, key: &Key) -> bool {
        self.journal.as_mut().is_some_and(|j| !j.allow_checkpoint(key, TransferKind::IncomingPull))
    }

    pub(super) fn deferred(&self, key: &Key) -> bool {
        self.journal.as_ref().is_some_and(|j| j.deferred.contains(key))
    }

    pub(super) fn record_pull(&mut self, key: &Key, remote: &Remote, base: &str, target: &str, checkout: &Option<String>) -> Option<()> {
        if self.journal.is_none() { return Some(()); }
        let destination = self.transfer_id(key, remote, false)?;
        if let Some(old) = self.journal.as_ref()?.work.pulls.get(key) {
            if old.base != base || old.target != target || old.remote != *remote || old.destination != destination
                || self.pull_tree(key, old) != WorktreeCheck::CleanTree { return None; }
        }
        let journal = self.journal.as_mut()?;
        // Replace the verified push with the pull in a single durable checkpoint.
        if journal.resolved.remove(key) { journal.work.pushes.remove(key); }
        let previous = journal.work.pulls.insert(key.clone(), PullIntent {
            remote: remote.clone(), base: base.into(), target: target.into(), checkout: checkout.clone(),
            destination, plan: journal.plans.get(key)?.clone(), interrupted: true,
        });
        if let Err(error) = crate::storage::save_worker(&journal.store, &journal.config, &journal.work) {
            eprintln!("dispatch: cannot checkpoint pull: {error}");
            restore(&mut journal.work.pulls, key, previous);
            journal.failed_checkpoint(key);
            return None;
        }
        Some(())
    }

    pub(super) fn pull_recovery(&mut self, key: &Key, remote: &Remote) -> Option<FetchOutcome> {
        use dispatch::PullObservation::*;
        let intent = self.journal.as_ref()?.work.pulls.get(key)?;
        let target = self.advertised_tip(key);
        let local = self.tip(key);
        let observation = if intent.remote != *remote || target != Some(intent.target.as_str())
            || self.transfer_id(key, remote, false).as_ref() != Some(&intent.destination) {
            ChangedPull
        } else if local.as_ref() == Some(&intent.target) {
            AppliedPull
        } else if local.as_ref() == Some(&intent.base) {
            UnchangedPull
        } else {
            ChangedPull
        };
        let result = dispatch::recover_pull(observation);
        if result == FetchOutcome::TransferAccepted {
            let commit = intent.target.clone();
            self.confirm_commit(key, dispatch::SyncOutcome::FastForwarded, &commit);
        }
        if result != FetchOutcome::Behind { self.resolve(key.clone()); }
        Some(result)
    }
}

// Roll back only the unsaved intent. Later checkpoints in this batch
// must never persist an intent for a transfer we did not start.
fn restore<T>(map: &mut HashMap<Key, T>, key: &Key, previous: Option<T>) {
    match previous {
        Some(value) => { map.insert(key.clone(), value); }
        None => { map.remove(key); }
    }
}

impl Journal {
    fn allow_checkpoint(&mut self, key: &Key, transfer: TransferKind) -> bool {
        match dispatch::checkpoint_for(self.retry.clone(), transfer) {
            CheckpointAction::TryCheckpoint => true,
            CheckpointAction::DeferTransfer => {
                self.deferred.insert(key.clone());
                false
            }
        }
    }

    fn failed_checkpoint(&mut self, key: &Key) {
        self.deferred.insert(key.clone());
        // Block subsequent pulls in this batch. Only the worker's timed
        // retry may escalate the warning for a persistent failure.
        if self.retry == SaveRetry::NoSaveDue { self.retry = dispatch::after_save(self.retry.clone(), dispatch::SaveResult::WriteFailed); }
    }

    fn checkpoint(&mut self, key: &Key, remote: &Remote, commit: &str, destination: String, creating: bool) -> Option<()> {
        let previous = self.work.pushes.get(key).cloned();
        if let Some(old) = self.work.pushes.get_mut(key) {
            if old.commit != commit || old.destination != destination || old.remote != *remote { return None; }
            old.interrupted = true;
            old.plan = self.plans.get(key)?.clone();
        } else {
            self.work.pushes.insert(key.clone(), PushIntent {
                remote: remote.clone(), destination, commit: commit.to_owned(), creating, interrupted: true, plan: self.plans.get(key)?.clone(),
            });
        }
        let history = self.work.history.insert(key.clone(), record_remote(RemoteEvent::PushCheckpoint));
        if let Err(error) = crate::storage::save_worker(&self.store, &self.config, &self.work) {
            eprintln!("dispatch: cannot checkpoint push: {error}");
            restore(&mut self.work.pushes, key, previous);
            restore(&mut self.work.history, key, history);
            self.failed_checkpoint(key);
            return None;
        }
        Some(())
    }
}

#[test]
fn interrupted_pull_reports_observed_blockers_without_clearing_them() {
    use dispatch::{Branch, RepositoryPath, PullPauseReason::*};
    use std::fs;
    let root = std::env::temp_dir().join(format!("dispatch-blockers-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let git = super::new_git_impl();
    let dir = root.to_str().unwrap();
    assert!(git.run(dir, &["init", "-q", "-b", "main"]).ok);
    let key = (RepositoryPath(dir.into()), Branch("main".into()));
    let intent = PullIntent {
        remote: Remote("origin".into()), destination: String::new(), base: String::new(),
        target: String::new(), checkout: Some(git.checkout(&key).unwrap().unwrap()),
        plan: SyncPlan::StandBy, interrupted: true,
    };
    let check = |reason| assert_eq!(git.pull_tree(&key, &intent), WorktreeCheck::PausedTree { reason });
    assert_eq!(git.pull_tree(&key, &intent), WorktreeCheck::CleanTree);
    for (marker, reason) in [
        ("index.lock", IndexLocked), ("MERGE_HEAD", MergeInProgress),
        ("CHERRY_PICK_HEAD", CherryPickInProgress), ("REVERT_HEAD", RevertInProgress),
        ("rebase-merge", RebaseInProgress), ("rebase-apply", GitOperation),
        ("sequencer", GitOperation), ("index", StatusUnreadable),
    ] {
        let path = root.join(".git").join(marker);
        if matches!(marker, "rebase-merge" | "rebase-apply" | "sequencer") {
            fs::create_dir(&path).unwrap();
            check(reason);
            if marker == "rebase-apply" {
                fs::write(path.join("rebasing"), "").unwrap();
                check(RebaseInProgress);
                fs::remove_file(path.join("rebasing")).unwrap();
            }
            fs::remove_dir(path).unwrap();
        } else {
            fs::write(&path, "fixture").unwrap();
            check(reason);
            assert_eq!(fs::read_to_string(&path).unwrap(), "fixture");
            fs::remove_file(path).unwrap();
        }
    }
    fs::write(root.join("local"), "untracked").unwrap();
    check(LocalChanges);
    assert!(git.run(dir, &["symbolic-ref", "HEAD", "refs/heads/other"]).ok);
    check(CheckoutChanged);
    fs::remove_dir_all(root).unwrap();
    check(RepositoryUnavailable);
}


enum Restoration {
    Missing,
    Independent,
    Present(InspectedBranch),
}

impl GitImpl {
    pub(super) fn capture_manual(&mut self, key: &Key, observed: &FetchOutcome) {
        use crate::engine::{ManualRow, Transfer};
        use dispatch as m;
        self.offers.remove(key);
        let Some(j) = &self.journal else { return };
        let Some(period) = j.work.notification_periods.get(key) else {
            return;
        };
        let Some(repo) = j.config.repositories.0.iter().find(|r| r.repository.path == key.0) else {
            return;
        };
        let direction = m::effective_policy(j.config.policy.clone(), repo.repository.overrides.clone()).direction;
        let Some(seen) = self.inspection.as_ref().filter(|s| s.key == *key) else {
            return;
        };
        let Some(target) = seen.tip.clone() else { return };
        if self.route(key).is_some_and(|r| r.push != r.pull) {
            return;
        }
        let (stage, count) = match (&direction, observed) {
            (m::Direction::PushOnly, FetchOutcome::Incoming { .. } | FetchOutcome::Behind) => {
                let n = if let FetchOutcome::Incoming { count } = observed {
                    Some(count.0)
                } else {
                    None
                };
                (Transfer::Pull(m::ManualPullState::TerminalOnly), n)
            }
            (m::Direction::PullOnly, FetchOutcome::Ahead) => {
                let result = self.run(&key.0.0, &["rev-list", "--count", &format!("{target}..{}", seen.local)]);
                let Ok(n) = result.stdout.trim().parse() else { return };
                if !result.ok
                    || !matches!(
                        m::unpublished_notice(direction.clone(), observed.clone(), CommitCount(n)),
                        m::PublicationNotice::Unpublished { .. }
                    )
                {
                    return;
                }
                (Transfer::Push(m::ManualPushState::OfferPush), Some(n))
            }
            _ => return,
        };
        let row = ManualRow {
            recreation:false,
            id: 0,
            stage,
            count,
            period: period.clone(),
            direction,
            remote: seen.remote.clone(),
            destination: seen.destination.clone(),
            local: seen.local.clone(),
            target,
            observed: observed.clone(),
            stop: Default::default(),
            route: self.route(key).cloned(),
        };
        self.offers.insert(key.clone(), row);
    }

    pub(crate) fn manual_safe(&self, key: &Key, row: &crate::engine::ManualRow) -> bool {
        let push = row.direction == dispatch::Direction::PullOnly;
        let dir = &key.0.0;
        let Some(mut id) = self.fetch_identity(dir, &row.remote) else {
            return false;
        };
        if push && self.destination(dir, &row.remote).as_ref() != Some(&id) {
            return false;
        }
        if let Some(route) = &row.route {
            if route.push.branch != key.1 {
                id.push_str(&format!(":refs/heads/{}", route.push.branch.0));
            }
        }
        if id != row.destination || self.tip(key).as_ref() != Some(&row.local) {
            return false;
        }
        if push {
            return true;
        }
        let Some(checkout) = self.checkout(key) else {
            return false;
        };
        self.run(dir, &["merge-base", "--is-ancestor", &row.local, &row.target])
            .ok
            && self.pull_tree(
                key,
                &PullIntent {
                    remote: row.remote.clone(),
                    destination: id,
                    base: row.local.clone(),
                    target: row.target.clone(),
                    checkout,
                    interrupted: false,
                    plan: SyncPlan::StandBy,
                },
            ) == WorktreeCheck::CleanTree
    }

    pub(crate) fn manual_matches(&self, key: &Key, row: &crate::engine::ManualRow) -> bool {
        self.inspection.as_ref().is_some_and(|s| {
            s.key == *key
                && s.local == row.local
                && s.destination == row.destination
                && s.remote == row.remote
                && s.tip.as_ref() == Some(&row.target)
        }) && self.manual_safe(key, row)
    }

    pub(crate) fn verify_manual(&mut self, key: &Key, remote: &Remote) -> PushObservation {
        let Some(intent) = self.journal.as_ref().and_then(|j| j.work.pushes.get(key)).cloned() else {
            return PushObservation::ChangedTarget;
        };
        self.inspection = None;
        if self.transfer_id(key, remote, true).as_ref() != Some(&intent.destination) {
            return PushObservation::ChangedTarget;
        }
        if !self
            .run_network(&key.0.0, remote, &["fetch", "--quiet", "--no-tags", "--", &remote.0])
            .is_some_and(|r| r.ok)
        {
            return PushObservation::CannotInspect;
        }
        if self.inspect_branch(key, remote) == Some(FetchOutcome::BranchAbsent) {
            return PushObservation::ChangedTarget;
        }
        let observation = self.observe(key, remote, &intent);
        if observation != PushObservation::CannotInspect {
            self.resolve(key.clone());
        }
        observation
    }
}
impl GitImpl {
    pub(crate) fn finish_refusal(&mut self, key: Key) {
        self.resolve(key)
    }
    pub(crate) fn has_manual_intent(&self, key: &Key) -> bool {
        self.journal.as_ref().is_some_and(|j| j.work.pushes.contains_key(key))
    }
}

impl GitImpl {
    // Recreation authorizes creation only. Bind the lease to this commit and
    // address; never turn a concurrent restoration into an update.
    pub(crate) fn recreate_tip(&self, key: &Key) -> Option<String> {
        self.tip(key)
    }
    pub(crate) fn recreate_target(&self, key: &Key, remote: &Remote) -> Option<String> {
        self.transfer_id(key, remote, true)
    }
    pub(crate) fn create_absent(&mut self, key: &Key, row: &crate::engine::ManualRow) -> Option<dispatch::PushOutcome> {
        use dispatch::Git;
        let dir = &key.0.0;
        if self.transfer_id(key, &row.remote, true).as_ref() != Some(&row.destination)
            || self.fetch_identity(dir, &row.remote) != self.destination(dir, &row.remote)
        {
            return None;
        }
        let reference = format!("refs/heads/{}", self.push_branch(key).0);
        if self.restored_tip(dir, &row.remote, &reference)?.is_some() {
            return None;
        }
        self.inspection = Some(InspectedBranch {
            key: key.clone(),
            remote: row.remote.clone(),
            local: row.local.clone(),
            destination: row.destination.clone(),
            tip: None,
        });
        Some(self.push(key.0.clone(), row.remote.clone(), key.1.clone()))
    }

    pub(crate) fn check_creation(&mut self, key: &Key, row: &crate::engine::ManualRow) -> dispatch::ManualPushState {
        use dispatch::{ManualPushState::*, PushObservation::*, RecreationEvidence::*};
        let remote = &row.remote;
        let reference = format!("refs/heads/{}", self.push_branch(key).0);
        let dir = &key.0.0;
        let evidence = if self.transfer_id(key, remote, true).as_ref() != Some(&row.destination)
            || self.fetch_identity(dir, remote) != self.destination(dir, remote)
        {
            VerifiedPush {
                observation: ChangedTarget,
            }
        } else {
            match self.restored_tip(dir, remote, &reference) {
                Some(None) => VerifiedAbsent,
                Some(Some(target)) if target == row.local && self.tip(key).as_ref() == Some(&row.local) => {
                    VerifiedPush {
                        observation: ContainsTarget,
                    }
                }
                Some(Some(_)) if self.has_manual_intent(key) => VerifiedPush {
                    observation: self.verify_manual(key, remote),
                },
                Some(Some(_)) => VerifiedPush {
                    observation: ChangedTarget,
                },
                None => VerifiedPush {
                    observation: CannotInspect,
                },
            }
        };
        let stage = dispatch::verify_recreation(evidence.clone());
        if stage != CheckingPush {
            self.resolve(key.clone());
        }
        let history = if matches!(
            stage,
            PublicationComplete | PublicationAdvanced | PublicationDiverged | OfferPush
        ) {
            dispatch::record_remote(dispatch::RemoteEvent::RefSeen)
        } else {
            dispatch::recreation_history(evidence)
        };
        if let Some(j) = self.journal.as_mut() {
            j.work.history.insert(key.clone(), history);
        }
        stage
    }
}
