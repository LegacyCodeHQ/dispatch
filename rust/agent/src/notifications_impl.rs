// Written by buttermilk-rust from dispatch.bm, once: yours from now on.
// Implement the contract `Notifications`, dispatch::Notifications: Buttermilk calls it, and you decide what it does. Keep what each operation promises and assumes: its trait says what.
//
// macOS's notification centre, through rune-notify. Each branch's failure is posted under one
// identifier, `failure:<path>#<branch>`, so a newer one replaces it and a branch never shows
// two; the summary is always `summary`, and the question about new branches `new-branches`.
// What is showing is kept here as well, which is what `current` and `currentSummary` answer.
// rune-notify needs a bundled .app on macOS: run unbundled, nothing appears and the permission
// is unavailable. With RUNE_NOTIFY=memory (the promises' tests) rune-notify records the posts instead.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use dispatch::{Branch, NewBranchList, Permission, Remote, RepositoryPath, Shown, ShownSummary, Summary, SyncOutcome};
use rune_notify::Notification;

pub(crate) type Publications = std::sync::Arc<std::sync::Mutex<HashMap<crate::sync_work::Key,(Remote,Option<i32>)>>>;
pub struct NotificationsImpl {
    pub(crate) auth: Vec<crate::engine::Incident>,
    last_permission: Option<Permission>,
    pub(crate) publications: Publications,
    pub(crate) notification_periods: HashMap<(RepositoryPath, Branch), String>,
    pub(crate) removals: crate::removal_notice::RemovalNotices,
    restored: HashMap<String, String>,
    shown: HashMap<(String, String), SyncOutcome>,
    summary: Option<Summary>,
}

/// The implementation `main` and the promises' tests use.
pub fn new_notifications_impl() -> NotificationsImpl {
    NotificationsImpl { auth: vec![], last_permission: None, publications:Default::default(), removals: Default::default(), notification_periods: HashMap::new(), restored: HashMap::new(), shown: HashMap::new(), summary: None }
}

/// The identifier a branch's failure is posted under.
pub fn failure_id(path: &str, branch: &str) -> String {
    format!("failure:{path}#{branch}")
}

/// A repository's name as people say it: its folder's name.
pub fn repository_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

/// The same next step appears in the notification and the live branch row.
/// Recovery can request a review in either direction, independent of policy.
pub fn failure_guidance(remote: &str, outcome: &SyncOutcome) -> Option<String> {
    use dispatch::FailureAdvice::*;
    Some(match dispatch::failure_advice(outcome.clone()) {
        CheckPushAccess => format!("Check for new commits on {remote} and confirm you have push access."),
        CheckConnectivity => "Check your connection and repository access.".into(),
        InspectWorkingTree => "Run git status. Commit or stash any local changes before trying again.".into(),
        ReconcileHistories => "Both sides changed. Merge or rebase in a terminal, then sync.".into(),
        ReviewIncoming => format!("Review incoming commits from {remote} before pulling in Terminal."),
        ReviewOutgoing => format!("Compare your branch with {remote} before pushing in Terminal."),
        ChooseRemote => format!("{remote} is no longer configured. Use Change Remote for this branch."),
        NoAdvice => return None,
    })
}

/// Panel advice and fallback copy for outcomes without specific delivery evidence.
pub fn failure_text(path: &str, remote: &str, branch: &str, outcome: &SyncOutcome) -> (String, String) {
    let name = format!("{} · {branch}", repository_name(path));
    let title = match outcome {
        SyncOutcome::Diverged => format!("{name} has diverged"),
        SyncOutcome::Unreachable => format!("{name} couldn't reach {remote}"),
        SyncOutcome::RemoteGone => format!("{name}: {remote} is gone"),
        SyncOutcome::Rejected => format!("{name}: push rejected"),
        SyncOutcome::Blocked => format!("{name} couldn't fast-forward"),
        SyncOutcome::NeedsPull => format!("{name} needs a pull"),
        SyncOutcome::NeedsPush => format!("{name} needs a push"),
        other => format!("{name}: {}", dispatch::Show::show(other)),
    };
    (title, failure_guidance(remote, outcome).unwrap_or_default())
}

fn outcome_word(outcome: &SyncOutcome) -> &'static str {
    match outcome {
        SyncOutcome::Pushed => "pushed",
        SyncOutcome::FastForwarded => "pulled",
        SyncOutcome::UpToDate => "up to date",
        _ => "synced",
    }
}

fn discovery_text(branches: &NewBranchList) -> (String, String) {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut positions = HashMap::new();
    for row in &branches.0 {
        let path = row.path.0.as_str();
        let index = positions.entry(path).or_insert_with(|| {
            groups.push((path, Vec::new()));
            groups.len() - 1
        });
        groups[*index].1.push(&row.branch.0);
    }
    let n = branches.0.len();
    if let [(path, names)] = groups.as_slice() {
        let (noun, prompt) = if n == 1 {
            ("branch", "Choose whether to track or ignore this branch.")
        } else {
            ("branches", "Choose which branches to track or ignore.")
        };
        return (format!("{} · {n} new {noun} found", repository_name(path)),
            format!("{}\n{prompt}", names.join(", ")));
    }
    let lines = groups.iter().map(|(path, names)| format!("{} · {}", repository_name(path), names.join(", ")))
        .collect::<Vec<_>>();
    (format!("{n} new branches in {} repositories", groups.len()), lines.join("\n"))
}

pub fn discovery_payload(branches: &NewBranchList) -> String {
    let rows: Vec<_> = branches.0.iter().map(|b| (&b.path.0, &b.branch.0)).collect();
    serde_json::to_string(&rows).expect("paths and branch names serialize as strings")
}

pub fn decode_discoveries(payload: &str) -> Option<dispatch::NewBranches> {
    let rows: Vec<(String, String)> = serde_json::from_str(payload).ok()?;
    Some(dispatch::NewBranches(rows.into_iter().map(|(path, branch)| dispatch::NewBranch {
        path: RepositoryPath(path), branch: Branch(branch),
    }).collect()))
}

/// Capture the model's decision at delivery. A later sync can replace the live menu.
#[derive(Debug, PartialEq)]
pub enum SummaryClick {
    List(Vec<String>),
    Details(String, Vec<String>),
}

impl SummaryClick {
    pub fn decode(payload: &str) -> Option<Self> {
        let (path, rows): (Option<String>, Vec<String>) = serde_json::from_str(payload).ok()?;
        match path {
            Some(path) => Some(Self::Details(path, rows)),
            None => Some(Self::List(rows)),
        }
    }
}

pub fn summary_payload(summary: &Summary) -> String {
    use dispatch::{Movement, SummaryDestination, summary_branch_movement, summary_destination, summary_row_movement};
    let mut targets = Vec::new();
    let path = match summary_destination(summary.clone()) {
        SummaryDestination::SummaryList => None,
        SummaryDestination::SummaryDetails { path } => Some(path.0),
    };
    if let Summary::SomethingMoved { repositories } = summary {
        let mut seen = std::collections::HashSet::new();
        for row in &repositories.0 {
            let key = if path.is_some() { &row.branch.0 } else { &row.path.0 };
            if !seen.insert(key) { continue; }
            let movement = if path.is_some() {
                summary_branch_movement(row.path.clone(), row.branch.clone(), summary.clone())
            } else {
                summary_row_movement(row.path.clone(), summary.clone())
            };
            if movement == Movement::Moved { targets.push(key); }
        }
    }
    serde_json::to_string(&(path, targets)).expect("paths and branch names serialize as strings")
}

/// The title and body of a cycle's summary.
pub fn summary_text(summary: &Summary) -> (String, String) {
    let plural = |n: usize| if n == 1 { "branch" } else { "branches" };
    match summary {
        Summary::SomethingMoved { repositories } => {
            if let dispatch::SummaryDestination::SummaryDetails { path } = dispatch::summary_destination(summary.clone()) {
                let n = repositories.0.len();
                let lines = repositories.0.iter().map(|s| format!("{}  {}", s.branch.0, outcome_word(&s.outcome)))
                    .collect::<Vec<_>>();
                return (format!("{} · {n} {} synced", repository_name(&path.0), plural(n)), lines.join("\n"));
            }
            let lines: Vec<String> = repositories
                .0
                .iter()
                .map(|s| format!("{} · {}  {}", repository_name(&s.path.0), s.branch.0, outcome_word(&s.outcome)))
                .collect();
            (format!("{} {} synced", repositories.0.len(), plural(repositories.0.len())), lines.join("\n"))
        }
        Summary::AllUpToDate { repositories } => {
            let n = repositories.0.len();
            (if n == 1 { "Your branch is up to date".to_string() } else { format!("All {n} branches are up to date") }, String::new())
        }
    }
}

fn resolve_permission(raw: rune_notify::Permission) -> Option<Permission> {
    match raw {
        rune_notify::Permission::Allowed | rune_notify::Permission::Provisional => Some(Permission::Granted),
        rune_notify::Permission::NotDetermined => Some(Permission::NotAsked),
        rune_notify::Permission::Denied => Some(Permission::Denied),
        _ => None,
    }
}

// Only a system query has a deadline. A person can leave the prompt open.
fn wait_for(prompt: bool, ask: impl FnOnce(Box<dyn FnOnce(rune_notify::Permission) + Send>)) -> Option<Permission> {
    let start = std::time::Instant::now();
    let op = if prompt { "notifications.request" } else { "notifications.status" };
    let (tx, rx) = mpsc::channel();
    if prompt { crate::platform_log::record("notifications.request started"); }
    ask(Box::new(move |p| { let _ = tx.send(p); }));
    let result = if prompt {
        rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
    } else {
        rx.recv_timeout(Duration::from_secs(3))
    };
    crate::platform_log::record(&format!("{op} result={result:?} elapsed_ms={}", start.elapsed().as_millis()));
    result.ok().and_then(resolve_permission)
}

impl NotificationsImpl {
    // Run once on the engine thread, before the first sync. A missing response
    // must not prevent the worker from starting.
    pub(crate) fn restore_delivered(&mut self, config: &dispatch::Configuration, routes: &HashMap<crate::sync_work::Key, Remote>, recovery:&crate::engine::address::Reviews) {
        let (tx, rx) = mpsc::channel();
        rune_notify::delivered(move |items| { let _ = tx.send(items); });
        if let Ok(items) = rx.recv_timeout(Duration::from_secs(2)) {
            // Access actions are bound to live session tokens only.
            let expired:Vec<_>=items.iter().filter(|i|i.group.as_deref()==Some("dispatch-access") && i.id.starts_with("access:")).map(|i|i.id.as_str()).collect();
            if !expired.is_empty(){rune_notify::remove(&expired);}
            let mut delivered = items.iter().filter(|i| i.group.as_deref() == Some("remote-removals") && i.id.starts_with("removed:"))
                .map(|i| i.id.clone()).collect();
            self.removals.restore(config, routes, recovery, &mut delivered);
            self.restore(items);
        }
    }

    fn restore(&mut self, items: Vec<rune_notify::DeliveredNotification>) {
        self.restored = items.into_iter()
            .filter(|item| item.group.as_deref() == Some("failures") && item.id.starts_with("failure:"))
            .map(|item| (item.id, item.title))
            .collect();
    }

    // Rune exposes the title but no typed payload for a delivered notification.
    // NeedsPull and NeedsPush can also mean recovery review. Only an
    // observation for this exact branch and remote can supply manual copy.
    fn delivery_text(&self, path: &RepositoryPath, remote: &Remote, branch: &Branch, outcome: &SyncOutcome) -> (String,String) {
        let key = (path.clone(), branch.clone());
        let evidence = self.publications.lock().unwrap_or_else(|e| e.into_inner())
            .get(&key).filter(|(r, _)| r == remote).map(|(_, count)| *count);
        let name = repository_name(&path.0);
        match (outcome, evidence) {
            (SyncOutcome::Rejected, _) => (
                format!("{name} · Push rejected for {}", branch.0),
                failure_guidance(&remote.0, outcome).unwrap_or_default(),
            ),
            (SyncOutcome::Unreachable, _) => (
                format!("{name} · Couldn’t reach {}", remote.0),
                format!("Sync failed for {}. Check your connection and repository access.", branch.0),
            ),
            (SyncOutcome::Blocked, _) => (
                format!("{name} · Pull blocked for {}", branch.0),
                format!("Git couldn’t apply changes from {}.\nCheck for local changes in Terminal.", remote.0),
            ),
            (SyncOutcome::Diverged, _) => (
                format!("{name} · {} has diverged", branch.0),
                "Both branches have new commits.\nMerge or rebase in Terminal, then sync.".into(),
            ),
            (SyncOutcome::NeedsPull, Some(None)) => (
                format!("{name} · Pull required for {}", branch.0),
                format!("This repository is set to push only.\nReview incoming changes from {}.", remote.0),
            ),
            (SyncOutcome::NeedsPush, Some(Some(n))) if n > 0 => {
                let (noun, verb) = if n == 1 { ("commit", "hasn’t") } else { ("commits", "haven’t") };
                (format!("{name} · {n} unpublished {noun}"),
                 format!("{} has {n} local {noun} that {verb} been pushed to {}.", branch.0, remote.0))
            }
            _ => failure_text(&path.0, &remote.0, &branch.0, outcome),
        }
    }

    // Compare the complete identifier without trying to split paths on '#'.
    fn matches_delivery(&self, path: &RepositoryPath, remote: &Remote, branch: &Branch, outcome: &SyncOutcome) -> bool {
        self.restored.get(&failure_id(&path.0, &branch.0))
            .is_some_and(|title| *title == self.delivery_text(path, remote, branch, outcome).0)
    }

    fn post_failure(&mut self, path: RepositoryPath, remote: Remote, branch: Branch, outcome: SyncOutcome) {
        let (title, body) = self.delivery_text(&path, &remote, &branch, &outcome);
        let id = failure_id(&path.0, &branch.0);
        self.restored.remove(&id);
        // A removal has one OS notification per saved group. Keep the
        // branch-level outcome for the model's current() contract.
        if outcome == SyncOutcome::RemoteGone {
            rune_notify::remove(&[id.as_str()]);
            self.shown.insert((path.0, branch.0), outcome);
            return;
        }
        let mut notification = Notification::new(id, title).body(body).group("failures").info("path", &path.0).info("branch", &branch.0);
        if let Some(id) = self.notification_periods.get(&(path.clone(), branch.clone())) {
            notification = notification.info("period", id);
        }
        rune_notify::post(&notification);
        self.shown.insert((path.0, branch.0), outcome);
    }
}

impl dispatch::Notifications for NotificationsImpl {
    fn permission(&mut self) -> Permission {
        if let Some(answer) = wait_for(false, rune_notify::permission) {
            self.last_permission = Some(answer);
        }
        self.last_permission.clone().unwrap_or(Permission::NotAsked)
    }

    /// Asks macOS; it shows its prompt the first time only.
    fn ask_permission(&mut self) {
        if let Some(answer) = wait_for(true, rune_notify::request_permission) {
            self.last_permission = Some(answer);
        }
    }

    fn current(&mut self, path: RepositoryPath, branch: Branch) -> Shown {
        if self.restored.contains_key(&failure_id(&path.0, &branch.0)) {
            return Shown::DeliveredFailure;
        }
        match self.shown.get(&(path.0, branch.0)) {
            Some(outcome) => Shown::Showing { outcome: outcome.clone() },
            None => Shown::NothingShown,
        }
    }

    fn current_summary(&mut self) -> ShownSummary {
        match &self.summary {
            Some(summary) => ShownSummary::ShowingSummary { summary: summary.clone() },
            None => ShownSummary::NoSummary,
        }
    }

    fn sync_failed(&mut self, path: RepositoryPath, remote: Remote, branch: Branch, outcome: SyncOutcome) {
        self.post_failure(path, remote, branch, outcome);
    }

    fn update_failure(&mut self, path: RepositoryPath, remote: Remote, branch: Branch, outcome: SyncOutcome) {
        if outcome != SyncOutcome::RemoteGone && self.matches_delivery(&path, &remote, &branch, &outcome) {
            self.restored.remove(&failure_id(&path.0, &branch.0));
            self.shown.insert((path.0, branch.0), outcome);
            return;
        }
        self.post_failure(path, remote, branch, outcome);
    }

    fn clear(&mut self, path: RepositoryPath, branch: Branch) {
        let id = failure_id(&path.0, &branch.0);
        self.restored.remove(&id);
        rune_notify::remove(&[id.as_str()]);
        self.shown.remove(&(path.0, branch.0));
    }

    /// One notification listing the branches; choosing it opens the panel.
    fn ask_about_branches(&mut self, branches: NewBranchList) {
        let (title, body) = discovery_text(&branches);
        rune_notify::post(&Notification::new("new-branches", title).body(body).info("discoveries-v1", discovery_payload(&branches)));
    }

    /// Replaces the summary showing, so at most one shows.
    fn summarize(&mut self, summary: Summary) {
        let (title, body) = summary_text(&summary);
        rune_notify::post(&Notification::new("summary", title).body(body).info("summary-v1", summary_payload(&summary)));
        self.summary = Some(summary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dispatch::Notifications;

    #[test]
    fn notice_discoveries_group_by_path_in_first_seen_order() {
        let row = |repo: &str, branch: &str| dispatch::NewBranch {
            path: RepositoryPath(repo.into()), branch: Branch(branch.into()),
        };
        let mut items = NewBranchList(vec![row("/code/website", "feature/search")]);
        assert_eq!(discovery_text(&items), ("website · 1 new branch found".into(),
            "feature/search\nChoose whether to track or ignore this branch.".into()));
        items.0.push(row("/code/website", "hotfix/login"));
        items.0.push(row("/code/website", "docs/setup"));
        assert_eq!(discovery_text(&items), ("website · 3 new branches found".into(),
            "feature/search, hotfix/login, docs/setup\nChoose which branches to track or ignore.".into()));
        items.0[2].path = RepositoryPath("/code/notes".into());
        assert_eq!(discovery_text(&items), ("3 new branches in 2 repositories".into(),
            "website · feature/search, hotfix/login\nnotes · docs/setup".into()));
        items.0[2].path = RepositoryPath("/other/website".into());
        assert_eq!(discovery_text(&items).0, "3 new branches in 2 repositories");
    }

    #[test]
    fn notice_failures_identify_the_branch_and_the_remedy() {
        let n = new_notifications_impl();
        let text = |outcome| n.delivery_text(&RepositoryPath("/code/notes".into()), &Remote("origin".into()), &Branch("develop".into()), &outcome);
        for (outcome, title, body) in [
            (SyncOutcome::Rejected, "Push rejected for develop", "Check for new commits on origin and confirm you have push access."),
            (SyncOutcome::Unreachable, "Couldn’t reach origin", "Sync failed for develop. Check your connection and repository access."),
            (SyncOutcome::Blocked, "Pull blocked for develop", "Git couldn’t apply changes from origin.\nCheck for local changes in Terminal."),
            (SyncOutcome::Diverged, "develop has diverged", "Both branches have new commits.\nMerge or rebase in Terminal, then sync."),
        ] {
            assert_eq!(text(outcome), (format!("notes · {title}"), body.to_owned()));
        }
    }

    #[test]
    fn notice_single_repo_summary_names_it_once() {
        let row = |name: &str, outcome| dispatch::Synced {
            path: RepositoryPath("/code/website".into()), branch: Branch(name.into()), outcome,
        };
        let summary = Summary::SomethingMoved { repositories: dispatch::SyncedRepositories(vec![
            row("main", SyncOutcome::Pushed),row("develop", SyncOutcome::FastForwarded),
        ]) };
        assert_eq!(summary_text(&summary), ("website · 2 branches synced".into(), "main  pushed\ndevelop  pulled".into()));
        assert_eq!(SummaryClick::decode(&summary_payload(&summary)), Some(SummaryClick::Details(
            "/code/website".into(),vec!["main".into(),"develop".into()])));
    }

    #[test]
    fn manual_notice_uses_verified_direction_count_and_destination() {
        let n = new_notifications_impl();
        let key = (RepositoryPath("/code/notes".into()), Branch("develop".into()));
        let remote = Remote("origin".into());
        let text = |outcome| n.delivery_text(&key.0, &remote, &key.1, &outcome);
        let evidence = |r: &str, count| {
            n.publications.lock().unwrap().insert(key.clone(), (Remote(r.into()), count));
        };
        let fallback = text(SyncOutcome::NeedsPush);
        evidence("other", Some(2));
        assert_eq!(text(SyncOutcome::NeedsPush), fallback);
        evidence("origin", None);
        assert_eq!(text(SyncOutcome::NeedsPull), ("notes · Pull required for develop".into(),
            "This repository is set to push only.\nReview incoming changes from origin.".into()));
        assert_eq!(text(SyncOutcome::NeedsPush), fallback);
        evidence("origin", Some(1));
        assert_eq!(text(SyncOutcome::NeedsPush), ("notes · 1 unpublished commit".into(),
            "develop has 1 local commit that hasn’t been pushed to origin.".into()));
        evidence("origin", Some(2));
        let (title, body) = text(SyncOutcome::NeedsPush);
        assert_eq!(title, "notes · 2 unpublished commits");
        assert_eq!(body, "develop has 2 local commits that haven’t been pushed to origin.");
        let mut restored = new_notifications_impl();
        restored.publications = n.publications.clone();
        restored.restored.insert(failure_id(&key.0.0, &key.1.0), title);
        assert!(restored.matches_delivery(&key.0, &remote, &key.1, &SyncOutcome::NeedsPush));
        evidence("origin", Some(3));
        assert!(!restored.matches_delivery(&key.0, &remote, &key.1, &SyncOutcome::NeedsPush));
    }

    #[test]
    fn restart_recognizes_delivered_failures_by_full_identifier() {
        let mut notifications = new_notifications_impl();
        let path = RepositoryPath("/a#b/app".into());
        let branch = Branch("topic#1".into());
        let remote = Remote("origin".into());
        let outcome = SyncOutcome::Rejected;
        let title = notifications.delivery_text(&path, &remote, &branch, &outcome).0;
        notifications.restore(vec![
            rune_notify::DeliveredNotification { id: failure_id(&path.0, &branch.0), group: Some("failures".into()), title: title.clone() },
            rune_notify::DeliveredNotification { id: "summary".into(), group: None, title },
        ]);
        assert_eq!(notifications.current(RepositoryPath("/other/app".into()), branch.clone()), Shown::NothingShown);
        assert_eq!(notifications.current(path.clone(), branch.clone()), Shown::DeliveredFailure);
        assert_eq!(notifications.restored.len(), 1);
        assert!(!notifications.matches_delivery(&path, &remote, &branch, &SyncOutcome::Blocked));
        assert!(notifications.matches_delivery(&path, &remote, &branch, &outcome));
        notifications.update_failure(path.clone(), remote, branch.clone(), outcome.clone());
        assert_eq!(notifications.current(path, branch), Shown::Showing { outcome });
        assert!(notifications.restored.is_empty());
    }
}

#[cfg(test)]
mod permission_callbacks {
    use super::*;

    #[test]
    fn a_person_can_take_more_than_three_seconds_to_allow() {
        let answer = wait_for(true, |complete| {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(3150));
                complete(rune_notify::Permission::Allowed);
            });
        });
        assert_eq!(answer, Some(Permission::Granted));
    }

    #[test]
    fn only_explicit_denial_means_off() {
        assert_eq!(wait_for(false, |done| done(rune_notify::Permission::Denied)), Some(Permission::Denied));
        assert_eq!(wait_for(false, |done| done(rune_notify::Permission::Unavailable)), None);
        assert_eq!(wait_for(false, drop), None);
    }
}
