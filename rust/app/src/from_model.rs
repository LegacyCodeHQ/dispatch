//! From the model to the views: turns what the engine publishes (`dispatch::Menu`,
//! `Configuration`, `Now`, `RepositoryCheck`, `LoginStatus`, `Permission`) into the view models
//! the screens draw ([`crate::view_model`]).
//!
//! Only what the model knows is shown. The copy the design adds beside a row ([`RowCopy`]) is
//! derived from the model and the configuration where they carry it: when a branch was last
//! tried, how far a diverged branch is from its remote, the remote's name, its repository's own
//! pushes per hour and retry delay. What nothing carries (when the earlier attempts ran) is left
//! out.
//!
//! The model counts instants in minutes since the epoch in UTC; the views count them in local
//! minutes. The offset between the two is read from the model's own `Now`, whose local hour and
//! minute are the local clock's.

use dispatch_agent::engine::Snapshot;
use dispatch as m;

use crate::present;
use crate::view_model as v;
use crate::view_model::RowCopy;

/// The offset of the local clock from UTC, in minutes, as `now` saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    offset: i64,
}

impl Zone {
    pub fn of(now: &m::Now) -> Zone {
        Zone { offset: now.local_hour.0 * 60 + i64::from(now.local_minute.0) - now.instant.0 }
    }

    /// A model instant as local minutes since the epoch.
    pub fn local(self, instant: &m::EpochMinutes) -> v::EpochMinutes {
        instant.0 + self.offset
    }
}

pub fn now(n: &m::Now) -> v::Now {
    let zone = Zone::of(n);
    v::Now { instant: zone.local(&n.instant), local_hour: n.local_hour.0, local_minute: minute(&n.local_minute) }
}

fn minute(m: &m::Minute) -> v::Minute {
    m.0.clamp(0, 59) as v::Minute
}

pub fn tone(t: &m::Tone) -> v::Tone {
    match t {
        m::Tone::Calm => v::Tone::Calm,
        m::Tone::Waiting => v::Tone::Waiting,
        m::Tone::NeedsYou => v::Tone::NeedsYou,
    }
}

pub fn status(s: &m::RepositoryStatus) -> v::RepositoryStatus {
    use m::RepositoryStatus as M;
    use v::RepositoryStatus as V;
    match s {
        M::FirstSyncPending => V::FirstSyncPending,
        M::UpToDate => V::UpToDate,
        M::Pushed => V::Pushed,
        M::FastForwarded => V::FastForwarded,
        M::RetryPending => V::RetryPending,
        M::Rejected => V::Rejected,
        M::Unreachable => V::Unreachable,
        M::Blocked => V::Blocked,
        M::Diverged => V::Diverged,
        M::NeedsPull => V::NeedsPull,
        M::NeedsPush => V::NeedsPush,
        M::RemoteGone => V::RemoteGone,
    }
}

pub fn next_sync(n: &m::NextSync, zone: Zone) -> v::NextSync {
    match n {
        m::NextSync::ScheduledAt { instant } => v::NextSync::ScheduledAt { instant: zone.local(instant) },
        m::NextSync::DueNow => v::NextSync::DueNow,
        m::NextSync::RetryAt { instant } => v::NextSync::RetryAt { instant: zone.local(instant) },
        m::NextSync::Slot { next: m::NextSlot::ThisHour { minute: at } } => {
            v::NextSync::Slot { next: v::NextSlot::ThisHour { minute: minute(at) } }
        }
        m::NextSync::Slot { next: m::NextSlot::NextHour } => v::NextSync::Slot { next: v::NextSlot::NextHour },
    }
}

pub fn fix(f: &m::Fix) -> v::Fix {
    match f {
        m::Fix::NoFix => v::Fix::NoFix,
        m::Fix::OpenTerminal => v::Fix::OpenTerminal,
        m::Fix::ChangeRemote => v::Fix::ChangeRemote,
        m::Fix::CheckConnection => v::Fix::CheckConnection,
    }
}

pub fn menu_row(r: &m::MenuRow, zone: Zone) -> v::MenuRow {
    v::MenuRow {
        path: r.path.0.clone(),
        branch: r.branch.0.clone(),
        status: status(&r.status),
        tone: tone(&r.tone),
        next: next_sync(&r.next, zone),
        fix: fix(&r.fix),
        divergence: divergence(&r.divergence),
    }
}

pub fn divergence(d: &m::Divergence) -> v::Divergence {
    let count = |c: &m::CommitCount| c.0.max(0) as v::CommitCount;
    match d {
        m::Divergence::BehindBy { count: n } => v::Divergence::BehindBy { count: count(n) },
        m::Divergence::NotDiverged => v::Divergence::NotDiverged,
        m::Divergence::DivergedBy { ahead, behind } => v::Divergence::DivergedBy { ahead: count(ahead), behind: count(behind) },
    }
}

pub fn menu(menu: &m::Menu, zone: Zone) -> v::Menu {
    v::Menu {
        state: match &menu.state {
            m::MenuState::NoRepositories => v::MenuState::NoRepositories,
            m::MenuState::SomeRepositories { tone: t } => v::MenuState::SomeRepositories { tone: tone(t) },
        },
        notice: match menu.notice {
            m::NotificationNotice::NoNotice => v::NotificationNotice::NoNotice,
            m::NotificationNotice::AllowNotifications => v::NotificationNotice::AllowNotifications,
            m::NotificationNotice::NotificationsOff => v::NotificationNotice::NotificationsOff,
        },
        rows: menu.rows.0.iter().map(|r| menu_row(r, zone)).collect(),
        new_branches: menu
            .new_branches
            .0
            .iter()
            .map(|b| v::NewBranch { path: b.path.0.clone(), branch: b.branch.0.clone() })
            .collect(),
    }
}

pub fn pushes_per_hour(p: &m::PushesPerHour) -> v::PushesPerHour {
    match p {
        m::PushesPerHour::One => v::PushesPerHour::One,
        m::PushesPerHour::Two => v::PushesPerHour::Two,
        m::PushesPerHour::Three => v::PushesPerHour::Three,
        m::PushesPerHour::Four => v::PushesPerHour::Four,
        m::PushesPerHour::Five => v::PushesPerHour::Five,
        m::PushesPerHour::Six => v::PushesPerHour::Six,
    }
}

pub fn direction(d: &m::Direction) -> v::Direction {
    match d {
        m::Direction::PushAndPull => v::Direction::PushAndPull,
        m::Direction::PushOnly => v::Direction::PushOnly,
        m::Direction::PullOnly => v::Direction::PullOnly,
    }
}

pub fn retry_count(c: &m::RetryCount) -> v::RetryCount {
    match c {
        m::RetryCount::OneRetry => v::RetryCount::OneRetry,
        m::RetryCount::TwoRetries => v::RetryCount::TwoRetries,
        m::RetryCount::ThreeRetries => v::RetryCount::ThreeRetries,
    }
}

pub fn retry_delay(d: &m::RetryDelay) -> v::RetryDelay {
    match d {
        m::RetryDelay::OneMinute => v::RetryDelay::OneMinute,
        m::RetryDelay::TwoMinutes => v::RetryDelay::TwoMinutes,
        m::RetryDelay::FiveMinutes => v::RetryDelay::FiveMinutes,
    }
}

pub fn retries(r: &m::Retries) -> v::Retries {
    match r {
        m::Retries::NoRetries => v::Retries::NoRetries,
        m::Retries::Retrying { count, delay } => {
            v::Retries::Retrying { count: retry_count(count), delay: retry_delay(delay) }
        }
    }
}

pub fn policy(p: &m::Policy) -> v::Policy {
    v::Policy {
        pushes_per_hour: pushes_per_hour(&p.pushes_per_hour),
        direction: direction(&p.direction),
        retries: retries(&p.retries),
    }
}

pub fn overrides(o: &m::Overrides, global: &m::Retries) -> v::Overrides {
    v::Overrides {
        pushes_per_hour: match &o.pushes_per_hour {
            m::PushesPerHourChoice::InheritPushesPerHour => v::PushesPerHourChoice::InheritPushesPerHour,
            m::PushesPerHourChoice::OwnPushesPerHour { value } => {
                v::PushesPerHourChoice::OwnPushesPerHour { value: pushes_per_hour(value) }
            }
        },
        direction: match &o.direction {
            m::DirectionChoice::InheritDirection => v::DirectionChoice::InheritDirection,
            m::DirectionChoice::OwnDirection { value } => v::DirectionChoice::OwnDirection { value: direction(value) },
        },
        retries: match &o.retries {
            m::RetriesChoice::OwnCount { .. } => v::RetriesChoice::OwnCount {
                value: retries(&m::effective_retries(global.clone(), o.retries.clone())),
            },
            m::RetriesChoice::OwnDelay { .. } => v::RetriesChoice::OwnDelay {
                value: retries(&m::effective_retries(global.clone(), o.retries.clone())),
            },
            m::RetriesChoice::DisabledWithDelay { .. } => v::RetriesChoice::OwnRetries { value: v::Retries::NoRetries },
            m::RetriesChoice::InheritRetries => v::RetriesChoice::InheritRetries,
            m::RetriesChoice::OwnRetries { value } => v::RetriesChoice::OwnRetries { value: retries(value) },
        },
    }
}

pub fn decision(d: &m::BranchDecision, zone: Zone) -> v::BranchDecision {
    match d {
        m::BranchDecision::Found { found_at } => v::BranchDecision::Found { found_at: zone.local(found_at) },
        m::BranchDecision::Asked => v::BranchDecision::Asked,
        m::BranchDecision::Tracked => v::BranchDecision::Tracked,
        m::BranchDecision::LeftAlone => v::BranchDecision::LeftAlone,
    }
}

pub fn onboarding_step(s: &m::OnboardingStep) -> v::OnboardingStep {
    match s {
        m::OnboardingStep::WelcomeStep => v::OnboardingStep::WelcomeStep,
        m::OnboardingStep::NotificationsStep => v::OnboardingStep::NotificationsStep,
        m::OnboardingStep::LoginStep => v::OnboardingStep::LoginStep,
        m::OnboardingStep::RepositoryStep => v::OnboardingStep::RepositoryStep,
    }
}

pub fn configuration(s: &Snapshot, zone: Zone) -> v::Configuration {
    let c = &s.configuration;
    v::Configuration {
        onboarding: match &c.onboarding {
            m::Onboarding::OnboardingAt { step } => v::Onboarding::OnboardingAt { step: onboarding_step(step) },
            m::Onboarding::Onboarded => v::Onboarding::Onboarded,
        },
        policy: policy(&c.policy),
        repositories: c
            .repositories
            .0
            .iter()
            .map(|t| v::TrackedRepository {
                repository: v::Repository {
                    path: t.repository.path.0.clone(),
                    remote: t.repository.remote.0.clone(),
                    overrides: overrides(&t.repository.overrides, &c.policy.retries),
                },
                branches: t
                    .branches
                    .0
                    .iter()
                    .map(|b| v::TrackedBranch {
                        source: s.routes.get(&(t.repository.path.clone(), b.branch.clone())).map(|route| route.pull.remote.0.clone()),
                        separated: false,
                        route: s.routes.get(&(t.repository.path.clone(), b.branch.clone())).and_then(|r| route_text(r, &b.branch.0)),
                        destination: s.destinations.get(&(t.repository.path.clone(), b.branch.clone())).unwrap_or(&t.repository.remote).0.clone(),
                        problem: None,
                        branch: b.branch.0.clone(), decision: decision(&b.decision, zone) })
                    .collect(),
            })
            .collect(),
    }
}

pub fn problem(p: &m::RepositoryProblem) -> v::RepositoryProblem {
    match p {
        m::RepositoryProblem::AlreadyTracked => v::RepositoryProblem::AlreadyTracked,
        m::RepositoryProblem::NotARepository => v::RepositoryProblem::NotARepository,
        m::RepositoryProblem::NoRemote => v::RepositoryProblem::NoRemote,
        m::RepositoryProblem::DetachedHead => v::RepositoryProblem::DetachedHead,
        m::RepositoryProblem::UnknownRemote => v::RepositoryProblem::UnknownRemote,
    }
}

/// Remote ref mappings belong to Git. Never display a different ref or
/// suggest the local name is the target when the two names differ.
pub fn route_labels(pull: &m::Endpoint, push: &m::Endpoint, local: &str) -> Option<[String; 2]> {
    if pull.remote == push.remote { return None; }
    Some([pull, push].map(|endpoint| {
        if endpoint.branch.0 == local { format!("{}/{local}", endpoint.remote.0) }
        else { endpoint.remote.0.clone() }
    }))
}

pub fn route_text(route: &m::PeriodRoute, local: &str) -> Option<String> {
    route_labels(&route.pull, &route.push, local)
        .map(|[pull, push]| format!("Pull from {pull}\nPush to {push}"))
}

pub fn repository_check(c: &m::RepositoryCheck) -> v::RepositoryCheck {
    match c {
        m::RepositoryCheck::Problem { problem: p } => v::RepositoryCheck::Problem { problem: problem(p) },
        m::RepositoryCheck::Ready { remotes, branch } => v::RepositoryCheck::Ready {
            route: None,
            remotes: remotes.0.iter().map(|r| r.0.clone()).collect(),
            branch: branch.0.clone(),
        },
    }
}

/// The remote a new repository starts with: `origin` when it has one, otherwise its first.
pub fn preferred_remote(remotes: &[v::Remote]) -> v::Remote {
    remotes.iter().find(|r| *r == "origin").or(remotes.first()).cloned().unwrap_or_default()
}

/// The login switch: on when Dispatch is registered, approved or not; and whether macOS still
/// wants the person's approval.
pub fn login(status: &m::LoginStatus) -> (bool, bool) {
    match status {
        m::LoginStatus::LoginEnabled => (true, false),
        m::LoginStatus::NeedsApproval => (true, true),
        m::LoginStatus::LoginDisabled => (false, false),
    }
}

/// The panel's notice for a permission, as `menu` decides it.
pub fn notice(permission: &m::Permission) -> v::NotificationNotice {
    match permission {
        m::Permission::NotAsked => v::NotificationNotice::AllowNotifications,
        m::Permission::Granted => v::NotificationNotice::NoNotice,
        m::Permission::Denied => v::NotificationNotice::NotificationsOff,
    }
}

/// How long the model waits after finding a branch before it asks about it (`dueAt`).
const ASK_AFTER: i64 = 60;

/// When the earliest of these undecided branches will be asked about, if any is still waiting
/// to be: a found branch is asked about an hour after it was found; one already asked is not
/// asked again.
fn ask_at<'a>(branches: impl Iterator<Item = &'a m::TrackedBranch>, zone: Zone) -> Option<v::EpochMinutes> {
    branches
        .filter_map(|b| match &b.decision {
            m::BranchDecision::Found { found_at } => Some(zone.local(found_at) + ASK_AFTER),
            _ => None,
        })
        .min()
}

fn tracked<'a>(c: &'a m::Configuration, path: &str) -> Option<&'a m::TrackedRepository> {
    c.repositories.0.iter().find(|t| t.repository.path.0 == path)
}

fn branch<'a>(t: &'a m::TrackedRepository, branch: &str) -> Option<&'a m::TrackedBranch> {
    t.branches.0.iter().find(|b| b.branch.0 == branch)
}

/// When a row next syncs, in local minutes; `None` when it is due now.
fn next_at(next: &m::NextSync, now: &m::Now) -> Option<v::EpochMinutes> {
    let zone = Zone::of(now);
    let hour_start = now.local_hour.0 * 60;
    match next {
        m::NextSync::DueNow => None,
        m::NextSync::ScheduledAt { instant } | m::NextSync::RetryAt { instant } => Some(zone.local(instant)),
        m::NextSync::Slot { next: m::NextSlot::ThisHour { minute } } => Some(hour_start + i64::from(minute.0)),
        m::NextSync::Slot { next: m::NextSlot::NextHour } => Some(hour_start + 60),
    }
}

/// The words beside a row that the model and the configuration carry.
pub fn row_copy(row: &m::MenuRow, s: &Snapshot) -> RowCopy {
    let c = &s.configuration;
    let now = &s.now;
    let zone = Zone::of(now);
    let Some(repository) = tracked(c, &row.path.0) else { return RowCopy::default() };
    let Some(state) = branch(repository, &row.branch.0).map(|b| &b.state) else { return RowCopy::default() };
    let remote = &s.destinations.get(&(row.path.clone(), row.branch.clone())).unwrap_or(&repository.repository.remote).0;
    let last = present::clock(zone.local(&state.last_attempt_at));
    let next = present::next_line(next_sync(&row.next, zone), self::now(now));
    let mut copy = match row.status {
        m::RepositoryStatus::RetryPending | m::RepositoryStatus::Rejected |
        m::RepositoryStatus::Blocked | m::RepositoryStatus::NeedsPull |
        m::RepositoryStatus::NeedsPush | m::RepositoryStatus::Unreachable |
        m::RepositoryStatus::Diverged | m::RepositoryStatus::RemoteGone => {
            let detail = dispatch_agent::failure_guidance(remote, &state.last_outcome).map(|advice| {
                match (&state.last_outcome, &row.status) {
                    (m::SyncOutcome::Unreachable, _) => format!("{remote} couldn't be reached at {last}. {advice}"),
                    (m::SyncOutcome::Rejected, m::RepositoryStatus::RetryPending) => format!("Push rejected at {last}. {advice}"),
                    (m::SyncOutcome::Blocked, m::RepositoryStatus::RetryPending) => format!("Pull blocked at {last}. {advice}"),
                    _ => advice,
                }
            });
            let timing = match row.status {
                m::RepositoryStatus::Diverged => {
                    let mapped = s.routes.get(&(row.path.clone(), row.branch.clone())).is_some_and(|r| r.push.branch != row.branch);
                    present::apart(divergence(&row.divergence), remote, (!mapped).then_some(&row.branch.0))
                }
                m::RepositoryStatus::RemoteGone => Some(format!("Stopped at {last}")),
                m::RepositoryStatus::Unreachable => next_at(&row.next, now).map(|at| format!("Next try at {}", present::clock(at))),
                _ => None,
            };
            RowCopy { detail, next: timing, ..RowCopy::default() }
        }
        _ => match &repository.repository.overrides.pushes_per_hour {
            m::PushesPerHourChoice::OwnPushesPerHour { value } if row.tone == m::Tone::Calm => RowCopy {
                next: Some(format!("{next} · {}", present::pushes_per_hour(pushes_per_hour(value)))),
                ..RowCopy::default()
            },
            _ => RowCopy::default(),
        },
    };
    if let m::LastSuccess::SyncedAt { instant } | m::LastSuccess::ManuallySyncedAt { instant } = &state.last_success {
        let at = instant.0.saturating_add(zone.offset);
        let days = self::now(now).instant.div_euclid(1440) - at.div_euclid(1440);
        let when = match days {
            0 => format!("at {}", present::clock(at)),
            1 => format!("yesterday at {}", present::clock(at)),
            n if n > 1 => format!("{n} days ago"),
            _ => return copy,
        };
        copy.last_success = Some(format!("Last successful sync {when}"));
    }
    copy
}

/// Called off the UI and sync threads. Results belong only to the supplied menu.
pub fn pending_labels(s: &Snapshot) -> Vec<m::PendingLabel> {
    let git = dispatch_agent::new_git_impl();
    let mut labels = vec![m::PendingLabel::HidePending; s.menu.rows.0.len()];
    for repo in &s.configuration.repositories.0 {
        let path = &repo.repository.path;
        let rows: Vec<_> = s.menu.rows.0.iter().enumerate().filter(|(_, row)| &row.path == path).collect();
        let mut groups = std::collections::HashMap::<_, Vec<_>>::new();
        for (_, row) in &rows {
            let remote = s.destinations.get(&(path.clone(), row.branch.clone())).unwrap_or(&repo.repository.remote);
            let target = s.routes.get(&(path.clone(), row.branch.clone())).map_or(&row.branch, |r| &r.push.branch);
            groups.entry(remote).or_default().push((row.branch.clone(), target.clone()));
        }
        let mut counts = std::collections::HashMap::new();
        for (remote, branches) in groups {
            counts.extend(git.routed_counts(path, remote, &branches));
        }
        let policy = m::effective_policy(s.configuration.policy.clone(), repo.repository.overrides.clone());
        for (i, row) in rows {
            if let Some(count) = counts.get(&row.branch) {
                labels[i] = m::pending_label(s.phase(path, &row.branch), row.status.clone(), policy.direction.clone(), count.clone());
            }
        }
    }
    labels
}

pub fn show_pending(panel: &mut v::Panel, labels: &[m::PendingLabel]) {
    for ((row, copy), label) in panel.menu.rows.iter().zip(&mut panel.copy).zip(labels) {
        if copy.paused_access.is_some() || matches!(copy.sync, Some(m::SyncPhase::ConflictingRemotes | m::SyncPhase::VerificationWarning | m::SyncPhase::VerificationReadOnly)) {
            continue;
        }
        let (n, action) = match label {
            m::PendingLabel::HidePending => continue,
            m::PendingLabel::ToPush { count } => (count.0, "to push"),
            m::PendingLabel::LocalOnly { count } => (count.0, "ahead"),
        };
        let unit = if n == 1 { "commit" } else { "commits" };
        copy.pending_badge = Some(label.clone());
        copy.pending = Some(format!("{n} {unit} {action}"));
        if row.tone == v::Tone::Calm {
            copy.status = Some("Ahead".into());
        }
    }
}

pub(crate) fn show_pull_pause(copy: &mut v::RowCopy, reason: &m::PullPauseReason) {
    let (cause, guidance) = pull_recovery_copy(reason);
    copy.status = Some("Pull paused".into());
    copy.detail = Some(cause.into());
    copy.recovery = Some((m::pull_severity(reason.clone()), guidance.into()));
    copy.next = None;
}

fn pull_recovery_copy(reason: &m::PullPauseReason) -> (&'static str, &'static str) {
    use m::PullPauseReason::*;
    match reason {
        LocalChanges => ("Uncommitted changes", "Commit or stash changes to resume."),
        MergeInProgress => ("Merge in progress", "Finish the merge to resume."),
        RebaseInProgress => ("Rebase in progress", "Finish the rebase to resume."),
        CherryPickInProgress => ("Cherry-pick in progress", "Finish the cherry-pick to resume."),
        RevertInProgress => ("Revert in progress", "Finish the revert to resume."),
        IndexLocked => ("Git index locked", "Waiting for Git to release the lock."),
        GitOperation => ("Git operation in progress", "Finish the Git operation to resume."),
        CheckoutChanged => ("Checkout changed", "Restore the original checkout to resume."),
        RepositoryUnavailable => ("Repository unavailable", "Restore access to the repository."),
        StatusUnreadable => ("Can’t read Git status", "Check repository access and permissions."),
    }
}

pub fn can_add_repository(s: &Snapshot) -> bool {
    m::first_repository_availability(s.storage_warning.clone()) == m::SyncAvailability::Enabled
}

fn schedule(last: Option<(i64, bool)>, next: Option<i64>, now: i64) -> String {
    let duration = |n: i64| {
        let (value, unit) = if n >= 1440 { (n / 1440, "day") }
            else if n >= 60 { (n / 60, "hour") } else { (n, "minute") };
        format!("{value} {unit}{}", if value == 1 { "" } else { "s" })
    };
    let label = if matches!(last, Some((_, true))) { "Manually synced" } else { "Synced" };
    let last = match last {
        Some((t, _)) if now > t => format!("{label} {} ago", duration(now - t)),
        Some(_) => format!("{label} just now"),
        None => "First sync pending".into(),
    };
    match next {
        Some(t) if t > now => format!("{last}  ·  Next in {}", duration(t - now)),
        _ => last,
    }
}

struct RowHealth<'a> {
    phase: m::SyncPhase,
    paused: bool,
    recovery: Option<&'a m::Remote>,
}

struct RepositoryHealth {
    attention: m::RepositoryAttention,
    access: Vec<(m::AccessCause, String)>,
}

struct Health<'a> {
    rows: Vec<RowHealth<'a>>,
    repositories: std::collections::HashMap<&'a str, RepositoryHealth>,
    remote_issue: bool,
}

/// One report per menu row, in menu order. Settings skips all panel formatting.
fn health(s: &Snapshot) -> Health<'_> {
    let mut rows = Vec::with_capacity(s.menu.rows.0.len());
    let mut reports = std::collections::HashMap::<&str, Vec<m::BranchReport>>::new();
    let mut remote_issue = false;
    let mut access = std::collections::HashMap::<&str, Vec<(m::AccessCause, String)>>::new();
    let mut affected = m::BranchAccessList(vec![]);
    for issue in &s.access {
        for row in &issue.affected.0 {
            let notices = access.entry(&row.path.0).or_default();
            let notice = (issue.cause.clone(), issue.remote_for(row).0);
            if !notices.contains(&notice) { notices.push(notice); }
            affected.0.push(row.clone());
        }
    }
    for r in &s.menu.rows.0 {
        let key = (r.path.clone(), r.branch.clone());
        let review = if s.reviews.contains(&key) { m::RouteReview::ReviewRequired } else { m::RouteReview::ClearRoute };
        let current = s.phase(&r.path, &r.branch);
        remote_issue |= review == m::RouteReview::ReviewRequired;
        let report = if s.missing_local.contains(&key) {
            remote_issue = true;
            // The previous sync status predates relocation. Report this
            // branch once as blocked while its local ref is absent.
            m::BranchReport { branch: r.branch.clone(), status: m::RepositoryStatus::Blocked, phase: m::SyncPhase::Idle }
        } else {
            m::reviewed_report(review, m::BranchReport {
                branch: r.branch.clone(), status: r.status.clone(), phase: current.clone(),
            })
        };
        // Keep the review in the header while a manual recheck is in flight.
        let phase = match current {
            busy @ (m::SyncPhase::Syncing | m::SyncPhase::WaitingForNetwork) => busy,
            _ => report.phase.clone(),
        };
        let recovery = s.recovery.iter().filter(|((path,_),review)| path==&r.path && review.branches.contains(&r.branch))
            .min_by_key(|((_,remote),_)| &remote.0);
        let paused = recovery.is_some() || !affected.0.is_empty() && m::branch_affected(affected.clone(), r.path.clone(), r.branch.clone())
            == m::AccessImpact::PauseForAccess;
        if !paused || matches!(report.phase, m::SyncPhase::ConflictingRemotes) ||
            matches!(r.status, m::RepositoryStatus::Diverged) {
            reports.entry(&r.path.0).or_default().push(report);
        }
        rows.push(RowHealth {phase, paused, recovery: recovery.map(|((_,name),_)|name)});
    }
    let repositories = s.configuration.repositories.0.iter().map(|repo| {
        let path = &repo.repository.path.0;
        let access = access.remove(path.as_str()).unwrap_or_default();
        let reports = m::BranchReports(reports.remove(path.as_str()).unwrap_or_default());
        let attention = match access.first() {
            Some((cause, _)) => {
                remote_issue = true;
                m::repository_access_attention(reports, affected.clone(), repo.repository.path.clone(), cause.clone())
            }
            None => m::repository_attention(reports),
        };
        (path.as_str(), RepositoryHealth {attention, access})
    }).collect();
    Health {rows, repositories, remote_issue}
}

/// The panel for a snapshot; `highlight` is the branch a notification click asked to show.
pub fn panel(s: &Snapshot, highlight: Option<(String, String)>) -> v::Panel {
    let zone = Zone::of(&s.now);
    let c = &s.configuration;
    let mut groups = std::collections::HashMap::<&str, Vec<(String, Vec<usize>)>>::new();
    let mut times = std::collections::HashMap::<&str, (Option<(i64, bool)>, Option<i64>)>::new();
    let mut copies = Vec::with_capacity(s.menu.rows.0.len());
    let Health {rows, mut repositories, mut remote_issue} = health(s);
    for (r, RowHealth {phase, paused, recovery}) in s.menu.rows.0.iter().zip(rows) {
        let key = (r.path.clone(), r.branch.clone());
        let mut copy = row_copy(r, s);
        copy.missing_local = s.missing_local.contains(&key);
        if let Some(repo) = tracked(c, &r.path.0) {
            let route = s.routes.get(&key);
            let remote = recovery.or_else(||route.map(|v| &v.push.remote)).or_else(|| s.destinations.get(&key))
                .unwrap_or(&repo.repository.remote);
            let by_remote = groups.entry(&r.path.0).or_default();
            if let Some((_, rows)) = by_remote.iter_mut().find(|(name, _)| name == &remote.0) {
                rows.push(copies.len());
            } else {
                by_remote.push((remote.0.clone(), vec![copies.len()]));
            }
            let last = branch(repo, &r.branch.0).and_then(|b| match &b.state.last_success {
                m::LastSuccess::SyncedAt { instant } => Some((zone.local(instant), false)),
                m::LastSuccess::ManuallySyncedAt { instant } => Some((zone.local(instant), true)),
                _ => None,
            });
            if !paused && let Some(manual)=s.manual.get(&key) {
                if manual.recreation || matches!(phase, m::SyncPhase::Idle|m::SyncPhase::Finished|m::SyncPhase::WaitingForNetwork) {
                    copy.recreating=manual.recreation;
                    copy.transfer=Some((manual.id,manual.stage.clone(),manual.count,last.map(|at|schedule(Some(at),None,now(&s.now).instant)).unwrap_or_default()));
                }
            }
            if paused {
                copy.paused_access = Some(match last {
                    None => "Sync paused".to_owned(),
                    Some(_) => format!("Sync paused  ·  Last {}", schedule(last, None, now(&s.now).instant)
                        .to_lowercase()),
                });
            }
            let auto_sync_paused = s.paused.contains(&r.path);
            if auto_sync_paused && !matches!(r.status, m::RepositoryStatus::Diverged | m::RepositoryStatus::RemoteGone) {
                copy.next = None;
            }
            let next = if s.offline || paused || auto_sync_paused { None } else { next_at(&r.next, &s.now) };
            let times = times.entry(&r.path.0).or_default();
            times.0 = times.0.max(last);
            times.1 = times.1.into_iter().chain(next).min();
            copy.push_target = route.map(|route| {
                if route.push.branch == r.branch { format!("{}/{}", route.push.remote.0, r.branch.0) }
                else { format!("branch on {}", route.push.remote.0) }
            });
            copy.route = route.and_then(|route| route_text(route, &r.branch.0));
            copy.schedule = Some(schedule(last, next, now(&s.now).instant));
        }
        if phase == m::SyncPhase::ConflictingRemotes {
            copy.status = Some("Sync paused".into());
            copy.detail = s.routes.get(&key).and_then(|route| route_text(route, &r.branch.0));
            copy.recovery = Some((m::PullSeverity::PullError, "Remotes have diverged.".into()));
            copy.next = None;
            copy.pending = None;
        }
        if matches!(phase, m::SyncPhase::Syncing | m::SyncPhase::WaitingForNetwork) {
            copy.detail = None;
            copy.next = None;
        }
        if matches!(phase, m::SyncPhase::MissingWritable | m::SyncPhase::MissingReadOnly) {
            copy.status = Some("Sync paused".into());
            copy.detail = Some("The remote branch is missing. Your local branch is safe.".into());
            copy.next = None;
        }
        if matches!(phase, m::SyncPhase::VerificationWarning | m::SyncPhase::VerificationReadOnly) {
            remote_issue = true;
            copy.status = Some("Sync paused".into());
            copy.detail = None;
            copy.recovery = Some((m::PullSeverity::PullWarning, "Couldn’t verify remote.".into()));
            copy.next = None;
        }
        if let m::SyncPhase::NeedsAttention { reason } = &phase {
            show_pull_pause(&mut copy, reason);
        }
        copy.sync = Some(phase);
        copies.push(copy);
    }
    let repositories: Vec<_> = c.repositories.0.iter().map(|repo| {
        let path = &repo.repository.path.0;
        let (last, next) = times.remove(path.as_str()).unwrap_or_default();
        let mut remotes = groups.remove(path.as_str()).unwrap_or_default();
        if remotes.is_empty() { remotes.push((repo.repository.remote.0.clone(), vec![])); }
        let RepositoryHealth {attention, access} = repositories.remove(path.as_str()).expect("configured repository");
        let recovery:Vec<_> = remotes.iter().filter_map(|(name,_)|s.recovery.get(&(repo.repository.path.clone(),m::Remote(name.clone())))
            .map(|review|(name.clone(),review.clone()))).collect();
        let issue = if recovery.iter().any(|(_,r)|r.plan==m::RecoveryPlan::AddRemoteInTerminal) {
            Some(dispatch_agent::engine::RemoteIssue::Empty)
        } else { s.unavailable_remotes.get(&repo.repository.path).cloned() };
        if issue.is_some() {remotes.retain(|(_,indices)|!indices.is_empty());}
        v::RepositorySummary {
            auto_sync_paused: s.paused.contains(&repo.repository.path),
            auth:s.auth.iter().find(|i|i.applies(&path)).map(|i| v::AuthBanner {
                id: i.id.clone(), route: i.route.clone(), phase: i.phase.clone(),
                cause: i.cause.clone(), remote: i.remote.clone(),
            }),
            restored:s.access_success.as_ref().filter(|(targets,_)|targets.contains(&path) && !s.offline)
                .map_or(0.,|(_,at)|((3.25-at.elapsed().as_secs_f32())*4.).clamp(0.,1.)),
            replacement:None, recovery, remote_issue:issue,
            access,
            flash_opacity: 0.0,
            path: path.clone(), remotes,
            attention,
            has_success: last.is_some(),
            schedule: schedule(last, next, now(&s.now).instant),
        }
    }).collect();
    let remote_attention = remote_issue.then(|| m::panel_priority(m::PanelSignals(
        repositories.iter().map(|repo| m::PanelSignal::RepositoryIssues { summary: repo.attention.clone() }).collect(),
    )));
    v::Panel {
        can_add_repository: can_add_repository(s),
        decisions_paused: m::branch_decisions(s.storage_warning.clone()) == m::SyncAvailability::Disabled,
        storage_warning: s.storage_warning == m::StorageWarning::ShowStorageWarning,
        menu: menu(&s.menu, zone),
        offline: s.offline,
        repositories,
        remote_attention,
        copy: copies,
        now: now(&s.now),
        ask_at: ask_at(c.repositories.0.iter().flat_map(|t| t.branches.0.iter()), zone),
        repository_count: c.repositories.0.len(),
        branch_count: c
            .repositories
            .0
            .iter()
            .flat_map(|t| t.branches.0.iter())
            .filter(|b| b.decision == m::BranchDecision::Tracked)
            .count(),
        highlight,
    }
}

fn loudness(t: v::Tone) -> u8 {
    match t {
        v::Tone::Calm => 0,
        v::Tone::Waiting => 1,
        v::Tone::NeedsYou => 2,
    }
}

/// Each repository's loudest tone among its tracked branches' rows; calm without any.
pub fn tones(s: &Snapshot) -> Vec<(v::RepositoryPath, v::Tone)> {
    s.configuration
        .repositories
        .0
        .iter()
        .map(|t| {
            let path = &t.repository.path;
            let loudest = s
                .menu
                .rows
                .0
                .iter()
                .filter(|r| &r.path == path)
                .map(|r| tone(&r.tone))
                .max_by_key(|t| loudness(*t))
                .unwrap_or(v::Tone::Calm);
            (path.0.clone(), loudest)
        })
        .collect()
}

/// The settings window for a snapshot, showing `pane`.
pub fn settings(s: &Snapshot, pane: v::SettingsPane, login_status: &m::LoginStatus) -> v::Settings {
    let zone = Zone::of(&s.now);
    let ask = match &pane {
        v::SettingsPane::Repository { path } => {
            tracked(&s.configuration, path).and_then(|t| ask_at(t.branches.0.iter(), zone))
        }
        _ => None,
    };
    use dispatch_agent::engine::SettingsFailure;
    let save_failed = match (&s.settings_failure, &pane) {
        (Some(SettingsFailure::General), v::SettingsPane::General) => true,
        (Some(SettingsFailure::Repository(repo)), v::SettingsPane::Repository { path }) => &repo.0 == path,
        _ => false,
    };
    let Health {rows, repositories, ..} = health(s);
    let mut signals = std::collections::HashMap::<&str, Vec<m::PanelSignal>>::new();
    for (row, state) in s.menu.rows.0.iter().zip(rows) {
        if state.phase == m::SyncPhase::Syncing {
            signals.entry(&row.path.0).or_default().push(m::PanelSignal::RepositorySyncing);
        }
    }
    let sync_notices = repositories.iter().map(|(&path, repo)| {
        let access = s.auth.iter().find(|incident| incident.applies(path)).map(|incident| {
            let remote = repo.access.iter().find(|(cause, _)| *cause == incident.cause)
                .map_or_else(|| incident.remote.clone(), |(_, remote)| m::Remote(remote.clone()));
            m::SettingsAccess::AccessIssue { remote, cause: incident.cause.clone(), phase: incident.phase.clone() }
        }).or_else(|| repo.access.first().map(|(cause, remote)| m::SettingsAccess::AccessIssue {
            remote: m::Remote(remote.clone()), cause: cause.clone(), phase: m::AuthPhase::AuthReady,
        })).unwrap_or(m::SettingsAccess::NoAccessIssue);
        let recovery = m::SettingsRecoveryPlans(s.recovery.iter()
            .filter(|((repository, _), _)| repository.0 == path)
            .map(|(_, review)| review.plan.clone())
            .collect());
        (path.to_owned(), m::settings_sync_notice(repo.attention.clone(), access, recovery))
    }).collect();
    let mut repository_priority: std::collections::HashMap<_,_> = repositories.into_iter().map(|(path, repo)| {
        let mut items = signals.remove(path).unwrap_or_default();
        items.push(m::PanelSignal::RepositoryIssues { summary: repo.attention });
        (path.to_owned(), m::panel_priority(m::PanelSignals(items)))
    }).collect();
    for path in s.missing_folders.iter().chain(s.unavailable_remotes.keys()).chain(s.recovery.keys().map(|(path,_)|path)) {
        repository_priority.insert(path.0.clone(), m::PanelPriority::ErrorHeader);
    }
    let mut branch_warnings = std::collections::HashMap::new();
    for row in &s.menu.rows.0 {
        if s.missing_folders.contains(&row.path) { continue; }
        let key = (row.path.0.clone(), row.branch.0.clone());
        if s.missing_local.contains(&(row.path.clone(),row.branch.clone())) {
            branch_warnings.insert(key, "Local branch not found.");
        } else if matches!(s.phase(&row.path, &row.branch), m::SyncPhase::MissingReadOnly | m::SyncPhase::MissingWritable) {
            branch_warnings.insert(key, "Remote branch not found.");
        }
    }
    v::Settings {
        update: (dispatch::UpdatePhase::UpdateIdle,dispatch::LookupResult::NoResult,String::new()),
        can_update: true,
        ignored_expanded: false,
        paused: s.paused.iter().map(|path| path.0.clone()).collect(),
        repository_priority,
        missing_folders: s.missing_folders.iter().map(|p| p.0.clone()).collect(),
        sync_notices, branch_warnings, relocation_error: None,
        storage_warning: s.storage_warning == m::StorageWarning::ShowStorageWarning,
        login_needs_approval: login(login_status).1,
        permission: Some(match s.menu.notice {
            m::NotificationNotice::NoNotice => v::NotificationNotice::NoNotice,
            m::NotificationNotice::AllowNotifications => v::NotificationNotice::AllowNotifications,
            m::NotificationNotice::NotificationsOff => v::NotificationNotice::NotificationsOff,
        }),
        save_failed,
        configuration: configuration(s, zone),
        pane,
        tones: tones(s),
        open_at_login: login(login_status).0,
        ask_at: ask,
    }
}

/// The onboarding window at `step`.
pub fn onboarding(
    step: &m::OnboardingStep,
    login_status: &m::LoginStatus,
    folder: Option<v::RepositoryPath>,
    check: Option<v::RepositoryCheck>,
    global: &m::Policy,
) -> v::OnboardingWindow {
    let (open_at_login, login_needs_approval) = login(login_status);
    v::OnboardingWindow {
        step: onboarding_step(step),
        open_at_login,
        login_needs_approval,
        folder,
        check,
        policy: policy(global),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10:47 local on a day in a zone one hour ahead of UTC.
    fn at_1047() -> m::Now {
        let local_hour = 489_994; // 10 o'clock: 489_994 % 24 == 10
        m::Now { instant: m::EpochMinutes(local_hour * 60 + 47 - 60), local_hour: m::LocalHour(local_hour), local_minute: m::Minute(47) }
    }

    fn utc(now: &m::Now, hour: i64, minute: i64) -> m::EpochMinutes {
        // The instant at local hour:minute on now's day.
        let day_start = (now.local_hour.0 - now.local_hour.0.rem_euclid(24)) * 60;
        m::EpochMinutes(day_start + hour * 60 + minute - 60)
    }

    fn state(last_attempt_at: m::EpochMinutes, outcome: m::SyncOutcome, attempt: m::Attempt) -> m::SyncState {
        m::SyncState {
            last_success: m::LastSuccess::NoSuccess,
            last_attempt_at,
            last_local_hour: m::LocalHour(0),
            last_local_minute: m::Minute(0),
            last_slot_start: m::Minute(0),
            last_outcome: outcome,
            attempt,
            divergence: m::Divergence::NotDiverged,
        }
    }

    fn inherit() -> m::Overrides {
        m::Overrides {
            pushes_per_hour: m::PushesPerHourChoice::InheritPushesPerHour,
            direction: m::DirectionChoice::InheritDirection,
            retries: m::RetriesChoice::InheritRetries,
        }
    }

    fn repo(path: &str, overrides: m::Overrides, branches: Vec<m::TrackedBranch>) -> m::TrackedRepository {
        m::TrackedRepository {
            repository: m::Repository { path: m::RepositoryPath(path.into()), remote: m::Remote("origin".into()), overrides },
            branches: m::TrackedBranches(branches),
        }
    }

    fn tracked_branch(name: &str, decision: m::BranchDecision, state: m::SyncState) -> m::TrackedBranch {
        m::TrackedBranch { branch: m::Branch(name.into()), decision, state }
    }

    fn configuration(now: &m::Now) -> m::Configuration {
        let never = state(m::EpochMinutes(0), m::SyncOutcome::NotYetAttempted, m::Attempt::FirstTry);
        m::Configuration {
            onboarding: m::Onboarding::Onboarded,
            policy: m::Policy {
                pushes_per_hour: m::PushesPerHour::Four,
                direction: m::Direction::PushAndPull,
                retries: m::Retries::Retrying { count: m::RetryCount::OneRetry, delay: m::RetryDelay::OneMinute },
            },
            repositories: m::TrackedRepositories(vec![
                repo(
                    "/Users/me/code/app",
                    inherit(),
                    vec![
                        tracked_branch("main", m::BranchDecision::Tracked, state(utc(now, 10, 45), m::SyncOutcome::Diverged, m::Attempt::FirstTry)),
                        tracked_branch("feature", m::BranchDecision::Tracked, state(utc(now, 10, 45), m::SyncOutcome::UpToDate, m::Attempt::FirstTry)),
                    ],
                ),
                repo(
                    "/Users/me/code/notes",
                    m::Overrides {
                        retries: m::RetriesChoice::OwnRetries {
                            value: m::Retries::Retrying { count: m::RetryCount::TwoRetries, delay: m::RetryDelay::FiveMinutes },
                        },
                        ..inherit()
                    },
                    vec![
                        tracked_branch("main", m::BranchDecision::Tracked, state(utc(now, 10, 46), m::SyncOutcome::Unreachable, m::Attempt::FirstTry)),
                        tracked_branch("spike-search", m::BranchDecision::Found { found_at: utc(now, 10, 32) }, never.clone()),
                        tracked_branch("old-draft", m::BranchDecision::LeftAlone, never.clone()),
                    ],
                ),
                repo(
                    "/Users/me/code/site",
                    m::Overrides { pushes_per_hour: m::PushesPerHourChoice::OwnPushesPerHour { value: m::PushesPerHour::Five }, ..inherit() },
                    vec![tracked_branch("main", m::BranchDecision::Tracked, state(utc(now, 10, 45), m::SyncOutcome::RemoteGone, m::Attempt::FirstTry))],
                ),
            ]),
        }
    }

    fn row(path: &str, branch: &str, status: m::RepositoryStatus, tone: m::Tone, next: m::NextSync, fix: m::Fix) -> m::MenuRow {
        let divergence = m::Divergence::NotDiverged;
        m::MenuRow { path: m::RepositoryPath(path.into()), branch: m::Branch(branch.into()), status, tone, next, fix, divergence }
    }

    fn snapshot() -> Snapshot {
        let now = at_1047();
        let next_hour = m::NextSync::Slot { next: m::NextSlot::NextHour };
        let menu = m::Menu {
            state: m::MenuState::SomeRepositories { tone: m::Tone::NeedsYou },
            notice: m::NotificationNotice::NotificationsOff,
            rows: m::MenuRows(vec![
                row("/Users/me/code/app", "main", m::RepositoryStatus::Diverged, m::Tone::NeedsYou, next_hour.clone(), m::Fix::OpenTerminal),
                row("/Users/me/code/app", "feature", m::RepositoryStatus::UpToDate, m::Tone::Calm, next_hour.clone(), m::Fix::NoFix),
                row(
                    "/Users/me/code/notes",
                    "main",
                    m::RepositoryStatus::RetryPending,
                    m::Tone::Waiting,
                    m::NextSync::RetryAt { instant: utc(&now, 10, 51) },
                    m::Fix::NoFix,
                ),
                row("/Users/me/code/site", "main", m::RepositoryStatus::RemoteGone, m::Tone::NeedsYou, m::NextSync::DueNow, m::Fix::ChangeRemote),
            ]),
            new_branches: m::NewBranches(vec![m::NewBranch {
                path: m::RepositoryPath("/Users/me/code/notes".into()),
                branch: m::Branch("spike-search".into()),
            }]),
        };
        Snapshot { paused: Default::default(), missing_local: Default::default(), missing_folders: Default::default(), settings_failure: None, recovery: Default::default(), unavailable_remotes: Default::default(), manual: Default::default(), access: vec![], auth:vec![], access_success:None, offline: false, notification_periods: Default::default(), reviews: Default::default(), routes: Default::default(), destinations: Default::default(), configuration: configuration(&now), menu, now, syncing: false, startup_notice: m::StartupNotice::NoStartupNotice, storage_warning: m::StorageWarning::HideStorageWarning, activity: Default::default(), queued: Default::default() }
    }

    #[test]
    fn access_panel_counts_shared_failure_once_and_preserves_independent_errors() {
        let mut s = snapshot();
        let path = s.menu.rows.0[0].path.clone();
        let remote = m::Remote("origin".into());
        let row = |name: &str| m::BranchAccess {
            path: path.clone(), branch: m::Branch(name.into()), decision: m::BranchDecision::Tracked,
            direction: m::Direction::PushAndPull, pull: m::EndpointAccess::Unidentified,
            push: m::EndpointAccess::Unidentified, pull_remote: remote.clone(), push_remote: remote.clone(),
        };
        s.access.push(dispatch_agent::AccessIssue { write:false,
            cause: m::AccessCause::DeniedRemote, path: path.clone(), remote: remote.clone(), scope: None,
            affected: m::BranchAccessList(vec![row("feature")]),
        });
        let p = panel(&s, None);
        assert_eq!(p.remote_attention, Some(m::PanelPriority::ErrorHeader));
        assert_eq!(p.repositories[0].attention, m::RepositoryAttention::MixedIssues { errors: m::IssueCount(1), warnings: m::IssueCount(1) });
        assert!(p.copy[1].paused_access.is_some());
        assert!(p.copy[0].paused_access.is_none());
        assert!(p.repositories[1].access.is_empty());
        s.menu.rows.0[0].status = m::RepositoryStatus::UpToDate;
        s.access[0].affected.0.push(row("main"));
        for (cause, expected) in [
            (m::AccessCause::ExpiredCredential, m::RepositoryAttention::AuthenticationExpired),
            (m::AccessCause::MissingCredentials, m::RepositoryAttention::AuthenticationRequired),
            (m::AccessCause::FailedAuthentication, m::RepositoryAttention::AuthenticationFailed),
            (m::AccessCause::DeniedRemote, m::RepositoryAttention::PermissionDenied),
        ] {
            s.access[0].cause = cause;
            let p = panel(&s, None);
            assert_eq!(p.repositories[0].attention, expected);
            assert_eq!(p.repositories[0].access.len(), 1);
            assert!(p.copy[0].paused_access.is_some());
        }
        s.access.clear();
        assert!(panel(&s, None).copy[1].paused_access.is_none());
    }

    #[test]
    fn paused_pull_identifies_the_observed_cause() {
        use m::PullPauseReason::*;
        let mut s = snapshot();
        let row = &s.menu.rows.0[0];
        for (reason, expected) in [
            (LocalChanges, "Uncommitted changes"),
            (MergeInProgress, "Merge in progress"),
            (RebaseInProgress, "Rebase in progress"),
            (CherryPickInProgress, "Cherry-pick in progress"),
            (RevertInProgress, "Revert in progress"),
            (IndexLocked, "Git index locked"),
            (GitOperation, "Git operation in progress"),
            (CheckoutChanged, "Checkout changed"),
            (RepositoryUnavailable, "Repository unavailable"),
            (StatusUnreadable, "Can’t read Git status"),
        ] {
            let expected_severity = m::pull_severity(reason.clone());
            s.activity.insert((row.path.clone(), row.branch.clone()), m::SyncPhase::NeedsAttention { reason });
            let p = panel(&s, None);
            assert_eq!(p.copy[0].status.as_deref(), Some("Pull paused"));
            assert_eq!(p.copy[0].detail.as_deref(), Some(expected));
            let (severity, hint) = p.copy[0].recovery.as_ref().unwrap();
            assert_eq!(*severity, expected_severity);
            assert!(!hint.is_empty());
            assert!(p.copy[0].next.is_none());
        }
    }

    #[test]
    fn remote_conflict_is_scoped_and_outranks_inconclusive_verification() {
        let mut s = snapshot();
        s.menu.rows.0.truncate(3);
        let key = |i: usize| {
            let r = &s.menu.rows.0[i];
            (r.path.clone(), r.branch.clone())
        };
        let main = key(0);
        let other = key(2);
        let endpoint = |name: &str| m::Endpoint { remote: m::Remote(name.into()), branch: main.1.clone() };
        s.routes.insert(main.clone(), m::PeriodRoute { pull: endpoint("upstream"), push: endpoint("origin") });
        s.reviews.insert(main.clone());
        s.activity.insert(other, m::SyncPhase::VerificationWarning);
        let mut p = panel(&s, None);
        show_pending(&mut p, &[m::PendingLabel::ToPush { count: m::CommitCount(3) }]);
        assert_eq!(p.copy[0].sync, Some(m::SyncPhase::ConflictingRemotes));
        assert_eq!(p.copy[0].detail.as_deref(), Some("Pull from upstream/main\nPush to origin/main"));
        assert_eq!(p.copy[0].recovery, Some((m::PullSeverity::PullError, "Remotes have diverged.".into())));
        assert!(p.copy[0].pending.is_none() && p.copy[0].next.is_none());
        assert!(p.copy[1].recovery.is_none());
        assert_eq!(p.copy[2].recovery.as_ref().unwrap().0, m::PullSeverity::PullWarning);
        assert_eq!(present::overall(&p), "Needs attention");
        assert_eq!(p.remote_attention, Some(m::PanelPriority::ErrorHeader));
        s.queued.insert(main.clone());
        let busy = panel(&s, None);
        assert_eq!(busy.copy[0].sync, Some(m::SyncPhase::Syncing));
        assert_eq!(busy.remote_attention, Some(m::PanelPriority::ErrorHeader));
        s.queued.clear();
        s.reviews.remove(&main);
        let restored = panel(&s, None);
        assert_ne!(restored.copy[0].sync, Some(m::SyncPhase::ConflictingRemotes));
        assert_eq!(restored.remote_attention, Some(m::PanelPriority::WarningHeader));
    }

    #[test]
    fn only_the_requested_branch_is_disabled() {
        let mut s = snapshot();
        let first = &s.menu.rows.0[0];
        for phase in [m::SyncPhase::MissingWritable, m::SyncPhase::MissingReadOnly, m::SyncPhase::NeedsAttention { reason: m::PullPauseReason::LocalChanges }, m::SyncPhase::Syncing, m::SyncPhase::WaitingForNetwork, m::SyncPhase::Finished] {
            s.activity.insert((first.path.clone(), first.branch.clone()), phase.clone());
            let p = panel(&s, None);
            assert_eq!(p.copy[0].sync.as_ref(), Some(&phase));
            if matches!(phase, m::SyncPhase::MissingWritable | m::SyncPhase::MissingReadOnly) {
                assert_eq!(p.copy[0].status.as_deref(), Some("Sync paused"));
                assert!(p.copy[0].detail.as_ref().unwrap().contains("remote branch is missing"));
                assert!(p.copy[0].next.is_none());
            }
            if matches!(phase, m::SyncPhase::NeedsAttention { .. }) {
                assert_eq!(p.copy[0].status.as_deref(), Some("Pull paused"));
                assert_eq!(p.copy[0].detail.as_deref(), Some("Uncommitted changes"));
                assert_eq!(p.copy[0].recovery, Some((m::PullSeverity::PullWarning, "Commit or stash changes to resume.".into())));
                assert!(p.copy[0].next.is_none());
            }
            assert_eq!(p.copy[1].sync, Some(m::SyncPhase::Idle));
        }
    }

    #[test]
    fn after_a_clock_correction_the_menu_shows_the_next_local_slot() {
        let previous = m::Now { instant: m::EpochMinutes(615), local_hour: m::LocalHour(10), local_minute: m::Minute(15) };
        let now = m::Now { instant: m::EpochMinutes(560), local_hour: m::LocalHour(9), local_minute: m::Minute(20) };
        let mut last = state(previous.instant.clone(), m::SyncOutcome::Pushed, m::Attempt::FirstTry);
        last.last_local_hour = m::LocalHour(10);
        last.last_local_minute = m::Minute(15);
        last.last_slot_start = m::Minute(15);
        let next = m::next_sync_of(configuration(&now).policy, last, now.clone(), previous);
        assert_eq!(present::next_line(next_sync(&next, Zone::of(&now)), super::now(&now)), "Next sync 9:30");
    }

    #[test]
    fn now_is_counted_in_local_minutes() {
        let n = now(&at_1047());
        assert_eq!(present::clock(n.instant), "10:47");
        assert_eq!(n.local_minute, 47);
        assert_eq!(n.local_hour.rem_euclid(24), 10);
    }

    #[test]
    fn the_panel_shows_the_menu_and_counts_what_is_tracked() {
        let p = panel(&snapshot(), None);
        assert_eq!(p.menu.state, v::MenuState::SomeRepositories { tone: v::Tone::NeedsYou });
        assert_eq!(p.menu.notice, v::NotificationNotice::NotificationsOff);
        assert_eq!(p.menu.rows.len(), 4);
        assert_eq!(p.menu.rows[0].status, v::RepositoryStatus::Diverged);
        assert_eq!(p.menu.rows[0].fix, v::Fix::OpenTerminal);
        assert_eq!(p.menu.rows[2].next, v::NextSync::RetryAt { instant: p.now.instant + 4 });
        assert_eq!(p.menu.new_branches, vec![v::NewBranch { path: "/Users/me/code/notes".into(), branch: "spike-search".into() }]);
        assert_eq!((p.repository_count, p.branch_count), (3, 4));
        assert_eq!(present::counts(p.repository_count, p.branch_count), "3 repositories · 4 branches tracked");
        assert_eq!(present::overall(&p), "2 branches need you");
    }

    #[test]
    fn storage_warning_keeps_discoveries_visible_until_decisions_resume() {
        let mut s = snapshot();
        s.menu.new_branches.0.push(m::NewBranch {
            path: m::RepositoryPath("/Users/me/code/site".into()),
            branch: m::Branch("feature/search".into()),
        });
        let before = panel(&s, None);
        assert_eq!(before.menu.new_branches.len(), 2);
        s.storage_warning = m::StorageWarning::ShowStorageWarning;
        let paused = panel(&s, None);
        assert!(paused.decisions_paused);
        assert!(paused.storage_warning);
        assert_eq!(paused.menu.new_branches, before.menu.new_branches);
        s.storage_warning = m::StorageWarning::HideStorageWarning;
        let recovered = panel(&s, None);
        assert!(!recovered.storage_warning);
        assert!(!recovered.decisions_paused);
        assert_eq!(recovered.menu.new_branches, before.menu.new_branches);
    }

    #[test]
    fn a_found_branch_is_asked_about_an_hour_after_it_was_found() {
        let p = panel(&snapshot(), None);
        assert_eq!(p.ask_at.map(present::clock).as_deref(), Some("11:32"));
    }

    #[test]
    fn pending_commits_replace_calm_status_and_keep_retry_details() {
        let mut p = panel(&snapshot(), None);
        show_pending(&mut p, &[
            m::PendingLabel::HidePending,
            m::PendingLabel::ToPush { count: m::CommitCount(1) },
            m::PendingLabel::ToPush { count: m::CommitCount(3) },
        ]);
        assert_eq!(p.copy[0].pending, None);
        assert_eq!(p.copy[1].pending.as_deref(), Some("1 commit to push"));
        assert_eq!(p.copy[1].status.as_deref(), Some("Ahead"));
        assert_eq!(p.copy[2].pending.as_deref(), Some("3 commits to push"));
        assert_eq!(p.copy[2].status, None);
        assert!(p.copy[2].detail.is_some());
        assert_eq!(present::overall(&p), "2 branches need you");
        let mut calm = crate::fixtures::panel_calm();
        show_pending(&mut calm, &[m::PendingLabel::LocalOnly { count: m::CommitCount(2) }]);
        assert_eq!(calm.copy[0].pending.as_deref(), Some("2 commits ahead"));
        assert_eq!(present::overall(&calm), "Local commits pending");
    }

    #[test]
    fn paused_repository_hides_only_its_own_schedule_until_resumed() {
        let mut s = snapshot();
        let path = s.menu.rows.0[0].path.clone();
        let before = panel(&s, None);
        assert!(before.repositories[0].schedule.contains("Next in"));
        s.paused.insert(path.clone());
        let paused = panel(&s, None);
        assert!(!paused.repositories[0].schedule.contains("Next in"));
        assert!(paused.copy[..2].iter().all(|c| !c.schedule.as_ref().unwrap().contains("Next in")));
        assert_eq!(paused.repositories[1].schedule, before.repositories[1].schedule);
        s.configuration.repositories.0[0].branches.0[0].state.last_success =
            m::LastSuccess::ManuallySyncedAt { instant: s.now.instant.clone() };
        assert_eq!(panel(&s, None).copy[0].schedule.as_deref(), Some("Manually synced just now"));
        s.paused.remove(&path);
        assert!(panel(&s, None).repositories[0].schedule.contains("Next in"));
    }

    #[test]
    fn manual_success_labels_are_scoped_and_respect_the_schedule() {
        assert_eq!(schedule(Some((50,true)), Some(65), 55), "Manually synced 5 minutes ago  ·  Next in 10 minutes");
        assert_eq!(schedule(Some((50,true)), None, 55), "Manually synced 5 minutes ago");
        assert_eq!(schedule(Some((55,false)), None, 55), "Synced just now");
        assert_eq!(schedule(Some((55,true)), None, 55), "Manually synced just now");
        assert_eq!(schedule(Some((55,true)), None, 56), "Manually synced 1 minute ago");
        let mut s = snapshot();
        let instant = s.now.instant.clone();
        s.configuration.repositories.0[1].branches.0[0].state.last_success = m::LastSuccess::ManuallySyncedAt { instant };
        let p = panel(&s, None);
        assert!(p.copy[2].schedule.as_ref().unwrap().starts_with("Manually synced just now"));
        assert!(p.repositories[1].has_success);
        assert!(p.repositories[1].schedule.starts_with("Manually synced just now"));
        assert!(!p.repositories[0].schedule.starts_with("Manually"));
    }

    #[test]
    fn a_failure_keeps_the_last_success_and_the_retry_time() {
        let mut s = snapshot();
        let at = utc(&s.now, 10, 0);
        s.configuration.repositories.0[1].branches.0[0].state.last_success = m::LastSuccess::SyncedAt { instant: at.clone() };
        let p = panel(&s, None);
        assert_eq!(p.copy[2].last_success.as_deref(), Some("Last successful sync at 10:00"));
        assert_eq!(present::next_line(p.menu.rows[2].next, p.now), "Retry at 10:51");
        assert!(p.copy[2].detail.as_ref().unwrap().contains("10:46"));
        assert_eq!(p.copy[0].last_success, None);
        let yesterday = m::EpochMinutes(at.0 - 1440);
        s.configuration.repositories.0[1].branches.0[0].state.last_success = m::LastSuccess::SyncedAt { instant: yesterday };
        assert_eq!(panel(&s, None).copy[2].last_success.as_deref(), Some("Last successful sync yesterday at 10:00"));
    }

    #[test]
    fn the_menu_and_notification_share_the_same_action_for_each_failure() {
        use m::{RepositoryStatus as Status, SyncOutcome as Outcome};
        for (status, outcome) in [
            (Status::Rejected, Outcome::Rejected), (Status::Blocked, Outcome::Blocked),
            (Status::Diverged, Outcome::Diverged), (Status::NeedsPush, Outcome::NeedsPush),
            (Status::NeedsPull, Outcome::NeedsPull), (Status::RemoteGone, Outcome::RemoteGone),
            (Status::Unreachable, Outcome::Unreachable), (Status::RetryPending, Outcome::Rejected),
            (Status::RetryPending, Outcome::Blocked), (Status::RetryPending, Outcome::Unreachable),
        ] {
            let mut s = snapshot();
            s.menu.rows.0[0].status = status;
            s.configuration.repositories.0[0].branches.0[0].state.last_outcome = outcome.clone();
            let (_, advice) = dispatch_agent::failure_text("/code/app", "origin", "main", &outcome);
            let p = panel(&s, None);
            let detail = p.copy[0].detail.as_ref().expect("action in branch row");
            assert!(!advice.is_empty() && detail.contains(&advice), "{detail}");
        }
    }

    #[test]
    fn row_copy_comes_from_the_last_attempt_and_the_configuration() {
        let p = panel(&snapshot(), None);
        assert_eq!(p.copy[0].next, None);
        assert!(p.copy[0].detail.as_ref().unwrap().contains("Merge or rebase"));
        assert!(!p.repositories[0].has_success);
        assert_eq!(p.copy[1], RowCopy { schedule: Some("First sync pending  ·  Next in 13 minutes".into()), sync: Some(m::SyncPhase::Idle), ..RowCopy::default() });
        assert_eq!(
            p.copy[2].detail.as_deref(),
            Some("origin couldn't be reached at 10:46. Check your connection and repository access.")
        );
        assert_eq!(
            p.copy[3].detail.as_deref(),
            Some("origin is no longer configured. Use Change Remote for this branch.")
        );
        assert_eq!(p.copy[3].next.as_deref(), Some("Stopped at 10:45"));
    }

    #[test]
    fn incoming_count_is_optional_on_a_pull_required_row() {
        let mut s = snapshot();
        s.menu.rows.0[0].status = m::RepositoryStatus::NeedsPull;
        for (history, expected) in [
            (m::Divergence::NotDiverged, None),
            (m::Divergence::BehindBy { count: m::CommitCount(1) }, Some(1)),
            (m::Divergence::BehindBy { count: m::CommitCount(3) }, Some(3)),
        ] {
            s.menu.rows.0[0].divergence = history;
            let p = panel(&s, None);
            assert_eq!(present::incoming_count(&p.menu.rows[0], p.copy[0].sync.as_ref()), expected);
            assert_eq!(present::incoming_count(&p.menu.rows[0], Some(&m::SyncPhase::Syncing)), None);
        }
    }

    #[test]
    fn a_diverged_row_says_how_far_apart_it_is_from_its_remote() {
        let mut s = snapshot();
        let counts = m::Divergence::DivergedBy { ahead: m::CommitCount(2), behind: m::CommitCount(1) };
        s.menu.rows.0[0].divergence = counts;
        s.configuration.repositories.0[0].repository.remote = m::Remote("upstream".into());
        let p = panel(&s, None);
        assert_eq!(p.menu.rows[0].divergence, v::Divergence::DivergedBy { ahead: 2, behind: 1 });
        assert_eq!(p.copy[0].next.as_deref(), Some("2 ahead · 1 behind upstream/main"));
    }

    #[test]
    fn a_calm_row_names_its_repositorys_own_pushes_per_hour() {
        let mut s = snapshot();
        s.menu.rows.0[3] = row("/Users/me/code/site", "main", m::RepositoryStatus::UpToDate, m::Tone::Calm, m::NextSync::Slot { next: m::NextSlot::ThisHour { minute: m::Minute(48) } }, m::Fix::NoFix);
        let p = panel(&s, None);
        assert_eq!(p.copy[3].next.as_deref(), Some("Next sync 10:48 · 5 an hour"));
    }

    #[test]
    fn an_unreachable_branch_says_when_it_was_tried_and_when_it_tries_next() {
        let mut s = snapshot();
        s.configuration.repositories.0[1].branches.0[0].state.attempt = m::Attempt::SecondRetry;
        s.menu.rows.0[2] = row("/Users/me/code/notes", "main", m::RepositoryStatus::Unreachable, m::Tone::NeedsYou, m::NextSync::Slot { next: m::NextSlot::NextHour }, m::Fix::CheckConnection);
        let p = panel(&s, None);
        assert_eq!(
            p.copy[2].detail.as_deref(),
            Some("origin couldn't be reached at 10:46. Check your connection and repository access.")
        );
        assert_eq!(p.copy[2].next.as_deref(), Some("Next try at 11:00"));
    }

    #[test]
    fn git_branch_mapping_is_private_to_git() {
        let endpoint = |remote: &str, branch: &str| m::Endpoint {
            remote: m::Remote(remote.into()), branch: m::Branch(branch.into()),
        };
        let mut route = m::PeriodRoute { pull: endpoint("origin", "trunk"), push: endpoint("origin", "release") };
        assert_eq!(route_text(&route, "main"), None);
        route.pull.remote = m::Remote("upstream".into());
        assert_eq!(route_text(&route, "main").as_deref(), Some("Pull from upstream\nPush to origin"));
        assert_eq!(route.push.branch.0, "release");
    }

    #[test]
    fn settings_sidebar_matches_panel_warnings_and_remote_errors() {
        let mut s = snapshot();
        let path = s.menu.rows.0[0].path.clone();
        s.menu.rows.0.truncate(1);
        let priority = |s: &Snapshot| settings(s, v::SettingsPane::General, &m::LoginStatus::NeedsApproval)
            .repository_priority.get(&path.0).cloned().unwrap();
        for status in [m::RepositoryStatus::Diverged, m::RepositoryStatus::Unreachable, m::RepositoryStatus::Blocked] {
            s.menu.rows.0[0].status = status;
            assert_eq!(priority(&s), m::PanelPriority::WarningHeader);
        }
        let key = (path.clone(), s.menu.rows.0[0].branch.clone());
        s.menu.rows.0[0].status = m::RepositoryStatus::RetryPending;
        assert_eq!(priority(&s), m::PanelPriority::StandardHeader);
        s.activity.insert(key.clone(), m::SyncPhase::VerificationWarning);
        assert_eq!(priority(&s), m::PanelPriority::WarningHeader);
        s.activity.insert(key.clone(), m::SyncPhase::Syncing);
        assert_eq!(priority(&s), m::PanelPriority::SyncingHeader);
        s.unavailable_remotes.insert(path.clone(), dispatch_agent::engine::RemoteIssue::Empty);
        assert_eq!(priority(&s), m::PanelPriority::ErrorHeader);
        s.unavailable_remotes.clear();
        s.activity.clear();
        s.menu.rows.0[0].status = m::RepositoryStatus::Diverged;
        let mut second=s.menu.rows.0[0].clone();
        second.branch=m::Branch("release".into());
        second.status=m::RepositoryStatus::Rejected;
        s.menu.rows.0.push(second);
        assert_eq!(priority(&s), m::PanelPriority::ErrorHeader);
        s.menu.rows.0.clear();
        assert_eq!(priority(&s), m::PanelPriority::StandardHeader);
        for issue in [dispatch_agent::engine::RemoteIssue::Empty, dispatch_agent::engine::RemoteIssue::LookupFailed] {
            s.unavailable_remotes.insert(path.clone(),issue);
            assert_eq!(priority(&s), m::PanelPriority::ErrorHeader);
        }
    }

    #[test]
    fn settings_show_only_the_affected_repository_sync_notice() {
        let mut s = snapshot();
        let path = s.menu.rows.0[0].path.0.clone();
        s.menu.rows.0.truncate(1);
        s.menu.rows.0[0].status = m::RepositoryStatus::Rejected;
        let model = settings(&s, v::SettingsPane::Repository { path: path.clone() }, &m::LoginStatus::NeedsApproval);
        assert!(matches!(model.sync_notices.get(&path),
            Some(m::SettingsSyncNotice::ShowBranchAttention { .. })));
        assert_eq!(model.sync_notices.values().filter(|notice| **notice != m::SettingsSyncNotice::Clear).count(), 1);
    }

    #[test]
    fn settings_relocation_guidance_targets_the_affected_branch_only() {
        let mut s = snapshot();
        let key = (s.menu.rows.0[0].path.clone(), s.menu.rows.0[0].branch.clone());
        let pane = v::SettingsPane::Repository { path: key.0.0.clone() };
        s.missing_local.insert(key.clone());
        let model = settings(&s, pane.clone(), &m::LoginStatus::NeedsApproval);
        assert_eq!(model.branch_warnings.get(&(key.0.0.clone(), key.1.0.clone())), Some(&"Local branch not found."));
        s.missing_local.clear();
        s.activity.insert(key.clone(), m::SyncPhase::MissingReadOnly);
        let model = settings(&s, pane.clone(), &m::LoginStatus::NeedsApproval);
        assert_eq!(model.branch_warnings.get(&(key.0.0.clone(), key.1.0.clone())), Some(&"Remote branch not found."));
        s.missing_folders.insert(key.0.clone());
        let model = settings(&s, pane, &m::LoginStatus::NeedsApproval);
        assert!(model.missing_folders.contains(&key.0.0));
        assert!(!model.branch_warnings.contains_key(&(key.0.0, key.1.0)));
    }

    #[test]
    fn settings_write_error_is_scoped_to_the_edited_pane() {
        use dispatch_agent::engine::SettingsFailure;
        let mut s = snapshot();
        let notes = v::SettingsPane::Repository { path: "/Users/me/code/notes".into() };
        s.settings_failure = Some(SettingsFailure::Repository(m::RepositoryPath("/Users/me/code/notes".into())));
        assert!(settings(&s, notes.clone(), &m::LoginStatus::NeedsApproval).save_failed);
        assert!(!settings(&s, v::SettingsPane::General, &m::LoginStatus::NeedsApproval).save_failed);
        s.settings_failure = Some(SettingsFailure::General);
        assert!(!settings(&s, notes, &m::LoginStatus::NeedsApproval).save_failed);
        assert!(settings(&s, v::SettingsPane::General, &m::LoginStatus::NeedsApproval).save_failed);
    }

    #[test]
    fn settings_carry_the_configuration_tones_and_login() {
        let s = snapshot();
        let pane = v::SettingsPane::Repository { path: "/Users/me/code/notes".into() };
        let settings = settings(&s, pane.clone(), &m::LoginStatus::NeedsApproval);
        assert_eq!(settings.pane, pane);
        assert!(settings.open_at_login);
        assert_eq!(settings.configuration.repositories.len(), 3);
        let notes = &settings.configuration.repositories[1];
        assert_eq!(
            notes.repository.overrides.retries,
            v::RetriesChoice::OwnRetries {
                value: v::Retries::Retrying { count: v::RetryCount::TwoRetries, delay: v::RetryDelay::FiveMinutes }
            }
        );
        assert_eq!(notes.branches[2].decision, v::BranchDecision::LeftAlone);
        assert_eq!(
            settings.tones,
            vec![
                ("/Users/me/code/app".into(), v::Tone::NeedsYou),
                ("/Users/me/code/notes".into(), v::Tone::Waiting),
                ("/Users/me/code/site".into(), v::Tone::NeedsYou),
            ]
        );
        assert_eq!(settings.ask_at.map(present::clock).as_deref(), Some("11:32"));
        let general = self::settings(&s, v::SettingsPane::General, &m::LoginStatus::LoginDisabled);
        assert!(!general.open_at_login);
        assert_eq!(general.ask_at, None);
    }

    #[test]
    fn checks_logins_and_permissions_convert() {
        let ready = m::RepositoryCheck::Ready {
            remotes: m::RemoteList(vec![m::Remote("upstream".into()), m::Remote("origin".into())]),
            branch: m::Branch("main".into()),
        };
        let v::RepositoryCheck::Ready { remotes, branch, .. } = repository_check(&ready) else { panic!() };
        assert_eq!(branch, "main");
        assert_eq!(preferred_remote(&remotes), "origin");
        assert_eq!(preferred_remote(&["upstream".to_owned()]), "upstream");
        assert_eq!(
            repository_check(&m::RepositoryCheck::Problem { problem: m::RepositoryProblem::DetachedHead }),
            v::RepositoryCheck::Problem { problem: v::RepositoryProblem::DetachedHead }
        );
        assert_eq!(login(&m::LoginStatus::LoginEnabled), (true, false));
        assert_eq!(login(&m::LoginStatus::NeedsApproval), (true, true));
        assert_eq!(notice(&m::Permission::NotAsked), v::NotificationNotice::AllowNotifications);
        assert_eq!(notice(&m::Permission::Denied), v::NotificationNotice::NotificationsOff);
        let o = onboarding(&m::OnboardingStep::LoginStep, &m::LoginStatus::NeedsApproval, None, None, &snapshot().configuration.policy);
        assert_eq!(o.step, v::OnboardingStep::LoginStep);
        assert!(o.open_at_login && o.login_needs_approval);
    }

    #[test]
    fn no_repositories_is_the_empty_panel() {
        let mut s = snapshot();
        s.configuration.repositories.0.clear();
        s.menu = m::Menu {
            state: m::MenuState::NoRepositories,
            notice: m::NotificationNotice::NoNotice,
            rows: m::MenuRows(vec![]),
            new_branches: m::NewBranches(vec![]),
        };
        let p = panel(&s, None);
        assert_eq!(p.menu.state, v::MenuState::NoRepositories);
        assert_eq!((p.repository_count, p.branch_count, p.ask_at), (0, 0, None));
    }
}
