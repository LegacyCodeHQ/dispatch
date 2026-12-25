//! The stored configuration: `configuration.json` in the app's folder under Application
//! Support. Choices are written with the model's own tag names, so the file reads like the
//! model. Writing goes to a temporary file first and is renamed into place, so a crash never
//! leaves half a file. Preserve malformed bytes before offering a fresh start. An access
//! error blocks startup until the worker can read the file again.

use std::path::{Path, PathBuf};
use std::{fs, io};
use dispatch::{ConfigurationRead, LastSuccess};

use dispatch::{
    Attempt, Branch, BranchDecision, CommitCount, Configuration, Divergence, Direction, DirectionChoice, EpochMinutes, LocalHour, Minute, Onboarding,
    OnboardingStep, Overrides, Policy, PushesPerHour, PushesPerHourChoice, Remote, Repository, RepositoryPath, Retries,
    RetriesChoice, RetryCount, RetryDelay, StoredConfiguration, SyncOutcome, SyncState, TrackedBranch, TrackedBranches,
    TrackedRepositories, TrackedRepository,
};
use crate::sync_work::{PullIntent, PushIntent, Work};
use dispatch::{Decision, SyncPlan};
use dispatch::{SyncMemory, restore_memory, restored_phase};
use serde_json::{Value, json};

/// Buttermilk supplies the home-relative location for this build.
pub fn default_path(location: &dispatch::ConfigurationLocation) -> PathBuf {
    std::env::home_dir().expect("no home directory for Dispatch storage").join(&location.0)
}

/// Reads the stored configuration; a missing file is `noConfiguration`.
pub fn load(path: &Path) -> StoredConfiguration {
    load_worker(path).0
}

// Reserve a unique sibling before renaming. Two corrupt files read in the
// same second must not replace each other. Never erase the source on error.
fn preserve(path: &Path) -> io::Result<()> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    for index in 0u32.. {
        let aside = path.with_extension(format!("unreadable-{stamp}-{index}.json"));
        match fs::File::create_new(&aside) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => drop(result?),
        }
        if let Err(error) = fs::rename(path, &aside) {
            let _ = fs::remove_file(&aside);
            return Err(error);
        }
        return Ok(());
    }
    Err(io::Error::other("no available name for damaged settings"))
}

pub(crate) fn load_worker(path: &Path) -> (StoredConfiguration, Work, ConfigurationRead) {
    use ConfigurationRead::*;
    let empty = |status| (StoredConfiguration::NoConfiguration, Work::default(), status);
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound &&
            fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) => {
            // An interrupted first save may have left the only copy in the
            // temporary file. Keep it without treating it as trusted settings.
            let temp = path.with_extension("json.tmp");
            if temp.is_file() && preserve(&temp).is_err() { return empty(AccessFailed); }
            return empty(FileMissing);
        }
        Err(_) => return empty(AccessFailed),
    };
    match serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| configuration(&v)) {
        Some((configuration, work)) => (StoredConfiguration::StoredConfiguration { configuration }, work, FileValid),
        None if preserve(path).is_ok() => empty(DamagePreserved),
        None => empty(AccessFailed),
    }
}

/// Writes the configuration, atomically.
pub fn save(path: &Path, configuration: &Configuration) -> std::io::Result<()> {
    save_worker(path, configuration, &Work::default())
}

pub(crate) fn save_worker(path: &Path, configuration: &Configuration, work: &Work) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(&configuration_json(configuration, work)).expect("a configuration is always JSON");
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text + "\n")?;
    std::fs::rename(&temporary, path)
}

macro_rules! tags {
    ($to:ident, $from:ident, $ty:ty { $($variant:ident = $tag:literal),+ $(,)? }) => {
        fn $to(v: &$ty) -> Value {
            Value::from(match v { $(<$ty>::$variant => $tag),+ })
        }
        fn $from(v: &Value) -> Option<$ty> {
            match v.as_str()? { $($tag => Some(<$ty>::$variant),)+ _ => None }
        }
    };
}

tags!(step_json, step, OnboardingStep { WelcomeStep = "welcomeStep", NotificationsStep = "notificationsStep", LoginStep = "loginStep", RepositoryStep = "repositoryStep" });
tags!(rate_json, rate, PushesPerHour { One = "one", Two = "two", Three = "three", Four = "four", Five = "five", Six = "six" });
tags!(direction_json, direction, Direction { PushAndPull = "pushAndPull", PushOnly = "pushOnly", PullOnly = "pullOnly" });
tags!(count_json, count, RetryCount { OneRetry = "oneRetry", TwoRetries = "twoRetries", ThreeRetries = "threeRetries" });
tags!(delay_json, delay, RetryDelay { OneMinute = "oneMinute", TwoMinutes = "twoMinutes", FiveMinutes = "fiveMinutes" });
tags!(attempt_json, attempt, Attempt { FirstTry = "firstTry", FirstRetry = "firstRetry", SecondRetry = "secondRetry", ThirdRetry = "thirdRetry" });
tags!(outcome_json, outcome, SyncOutcome {
    NotYetAttempted = "notYetAttempted", Pushed = "pushed", FastForwarded = "fastForwarded", UpToDate = "upToDate",
    Rejected = "rejected", Unreachable = "unreachable", Diverged = "diverged", Blocked = "blocked",
    NeedsPull = "needsPull", NeedsPush = "needsPush", RemoteGone = "remoteGone",
});

fn retries_json(r: &Retries) -> Value {
    match r {
        Retries::NoRetries => json!("noRetries"),
        Retries::Retrying { count, delay } => json!({"retrying": {"count": count_json(count), "delay": delay_json(delay)}}),
    }
}

fn retries(v: &Value) -> Option<Retries> {
    if v.as_str() == Some("noRetries") {
        return Some(Retries::NoRetries);
    }
    let r = v.get("retrying")?;
    Some(Retries::Retrying { count: count(r.get("count")?)?, delay: delay(r.get("delay")?)? })
}

fn policy_json(p: &Policy) -> Value {
    json!({"pushesPerHour": rate_json(&p.pushes_per_hour), "direction": direction_json(&p.direction), "retries": retries_json(&p.retries)})
}

fn policy(v: &Value) -> Option<Policy> {
    Some(Policy { pushes_per_hour: rate(v.get("pushesPerHour")?)?, direction: direction(v.get("direction")?)?, retries: retries(v.get("retries")?)? })
}

fn own<T>(v: &Value, inherit: &str, read: impl Fn(&Value) -> Option<T>) -> Option<Option<T>> {
    if v.as_str() == Some(inherit) { Some(None) } else { read(v.get("own")?).map(Some) }
}

fn overrides_json(o: &Overrides) -> Value {
    json!({
        "pushesPerHour": match &o.pushes_per_hour { PushesPerHourChoice::InheritPushesPerHour => json!("inherit"), PushesPerHourChoice::OwnPushesPerHour { value } => json!({"own": rate_json(value)}) },
        "direction": match &o.direction { DirectionChoice::InheritDirection => json!("inherit"), DirectionChoice::OwnDirection { value } => json!({"own": direction_json(value)}) },
        "retries": match &o.retries {
            RetriesChoice::InheritRetries => json!("inherit"),
            RetriesChoice::OwnRetries { value } => json!({"own": retries_json(value)}),
            RetriesChoice::OwnCount { count } => json!({"count": count_json(count)}),
            RetriesChoice::OwnDelay { delay } => json!({"delay": delay_json(delay)}),
            RetriesChoice::DisabledWithDelay { delay } => json!({"disabledWithDelay": delay_json(delay)}),
        },
    })
}

fn overrides(v: &Value) -> Option<Overrides> {
    Some(Overrides {
        pushes_per_hour: match own(v.get("pushesPerHour")?, "inherit", rate)? { None => PushesPerHourChoice::InheritPushesPerHour, Some(value) => PushesPerHourChoice::OwnPushesPerHour { value } },
        direction: match own(v.get("direction")?, "inherit", direction)? { None => DirectionChoice::InheritDirection, Some(value) => DirectionChoice::OwnDirection { value } },
        retries: match v.get("retries")? {
            r if r.as_str() == Some("inherit") => RetriesChoice::InheritRetries,
            r if r.as_object()?.len() != 1 => return None,
            r if r.get("count").is_some() => RetriesChoice::OwnCount { count: count(r.get("count")?)? },
            r if r.get("delay").is_some() => RetriesChoice::OwnDelay { delay: delay(r.get("delay")?)? },
            r if r.get("disabledWithDelay").is_some() => RetriesChoice::DisabledWithDelay { delay: delay(r.get("disabledWithDelay")?)? },
            r => RetriesChoice::OwnRetries { value: retries(r.get("own")?)? },
        },
    })
}

fn decision_json(d: &BranchDecision) -> Value {
    match d {
        BranchDecision::Found { found_at } => json!({"found": {"foundAt": found_at.0}}),
        BranchDecision::Asked => json!("asked"),
        BranchDecision::Tracked => json!("tracked"),
        BranchDecision::LeftAlone => json!("leftAlone"),
    }
}

fn decision(v: &Value) -> Option<BranchDecision> {
    match v.as_str() {
        Some("asked") => Some(BranchDecision::Asked),
        Some("tracked") => Some(BranchDecision::Tracked),
        Some("leftAlone") => Some(BranchDecision::LeftAlone),
        Some(_) => None,
        None => Some(BranchDecision::Found { found_at: EpochMinutes(v.get("found")?.get("foundAt")?.as_i64()?) }),
    }
}

/// A minute of the hour, which the model ranges over 0..<60.
fn minute(v: &Value) -> Option<Minute> {
    let m = v.as_i64()?;
    (0..60).contains(&m).then_some(Minute(m as i32))
}

fn divergence_json(d: &Divergence) -> Value {
    match d {
        Divergence::BehindBy { count } => json!({"behindBy": {"count": count.0}}),
        Divergence::NotDiverged => json!("notDiverged"),
        Divergence::DivergedBy { ahead, behind } => json!({"divergedBy": {"ahead": ahead.0, "behind": behind.0}}),
    }
}

/// A count of commits, which fits the model's `int`.
fn commit_count(v: &Value) -> Option<CommitCount> {
    Some(CommitCount(i32::try_from(v.as_i64()?).ok()?))
}

/// A file written before the model had divergence has no such field: it reads as not diverged.
fn divergence(v: Option<&Value>) -> Option<Divergence> {
    let Some(v) = v else {
        return Some(Divergence::NotDiverged);
    };
    if v.as_str() == Some("notDiverged") {
        return Some(Divergence::NotDiverged);
    }
    if let Some(incoming) = v.get("behindBy") {
        let count = commit_count(incoming.get("count")?)?;
        return (count.0 > 0).then_some(Divergence::BehindBy { count });
    }
    let d = v.get("divergedBy")?;
    Some(Divergence::DivergedBy { ahead: commit_count(d.get("ahead")?)?, behind: commit_count(d.get("behind")?)? })
}

fn state_json(s: &SyncState) -> Value {
    json!({
        "lastSuccessAt": match &s.last_success {
            LastSuccess::NoSuccess => Value::Null,
            LastSuccess::SyncedAt { instant } | LastSuccess::ManuallySyncedAt { instant } => json!(instant.0),
        },
        "lastSuccessManual": matches!(s.last_success, LastSuccess::ManuallySyncedAt { .. }),
        "lastAttemptAt": s.last_attempt_at.0, "lastLocalHour": s.last_local_hour.0, "lastLocalMinute": s.last_local_minute.0,
        "lastSlotStart": s.last_slot_start.0, "lastOutcome": outcome_json(&s.last_outcome), "attempt": attempt_json(&s.attempt),
        "divergence": divergence_json(&s.divergence),
    })
}

fn state(v: &Value) -> Option<SyncState> {
    let last_attempt_at = EpochMinutes(v.get("lastAttemptAt")?.as_i64()?);
    let last_outcome = outcome(v.get("lastOutcome")?)?;
    let last_success = match v.get("lastSuccessAt") {
        None => dispatch::legacy_success(last_attempt_at.clone(), last_outcome.clone()),
        Some(Value::Null) => LastSuccess::NoSuccess,
        Some(value) if v.get("lastSuccessManual").and_then(Value::as_bool) == Some(true) =>
            LastSuccess::ManuallySyncedAt { instant: EpochMinutes(value.as_i64()?) },
        Some(value) => LastSuccess::SyncedAt { instant: EpochMinutes(value.as_i64()?) },
    };
    Some(SyncState {
        last_success,
        last_attempt_at,
        last_local_hour: LocalHour(v.get("lastLocalHour")?.as_i64()?),
        last_local_minute: minute(v.get("lastLocalMinute")?)?,
        last_slot_start: minute(v.get("lastSlotStart")?)?,
        last_outcome,
        attempt: attempt(v.get("attempt")?)?,
        divergence: divergence(v.get("divergence"))?,
    })
}

fn memory_json(memory: SyncMemory) -> Value {
    match memory {
        SyncMemory::Ready => json!("ready"),
        SyncMemory::PendingManual => json!("pendingManual"),
        SyncMemory::PendingSync => json!("pendingSync"),
        SyncMemory::PendingRetry => json!("pendingRetry"),
        SyncMemory::Covered { until } => json!({"coveredUntil": until.0}),
    }
}

fn memory(value: Option<&Value>) -> Option<SyncMemory> {
    let Some(value) = value else { return Some(SyncMemory::Ready) };
    Some(match value.as_str() {
        Some("ready") => SyncMemory::Ready,
        Some("pendingManual") => SyncMemory::PendingManual,
        Some("pendingSync") => SyncMemory::PendingSync,
        Some("pendingRetry") => SyncMemory::PendingRetry,
        Some(_) => return None,
        None => SyncMemory::Covered { until: EpochMinutes(value.get("coveredUntil")?.as_i64()?) },
    })
}

fn push_json(intent: &PushIntent) -> Value {
    let (decision, reconnect) = match &intent.plan {
        SyncPlan::Starting { decision } => (decision, false),
        SyncPlan::Reconnecting { decision } => (decision, true),
        _ => unreachable!("only a running push can be checkpointed"),
    };
    json!({"commit": intent.commit, "destination": intent.destination, "remote": intent.remote.0,
        "creating": intent.creating, "interrupted": intent.interrupted, "retry": *decision == Decision::RetrySync, "reconnect": reconnect})
}

fn push_intent(v: &Value) -> Option<PushIntent> {
    let decision = if v.get("retry")?.as_bool()? { Decision::RetrySync } else { Decision::Sync };
    let commit = v.get("commit")?.as_str()?;
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    Some(PushIntent {
        remote: Remote(v.get("remote")?.as_str()?.into()),
        destination: v.get("destination")?.as_str()?.into(),
        commit: commit.into(),
        interrupted: v.get("interrupted")?.as_bool()?,
        creating: v.get("creating")?.as_bool()?,
        plan: if v.get("reconnect")?.as_bool()? { SyncPlan::Reconnecting { decision } } else { SyncPlan::Starting { decision } },
    })
}

fn pull_json(intent: &PullIntent) -> Value {
    let (decision, reconnect) = match &intent.plan {
        SyncPlan::Starting { decision } => (decision, false),
        SyncPlan::Reconnecting { decision } => (decision, true),
        _ => unreachable!("only a running pull can be checkpointed"),
    };
    json!({"base": intent.base, "target": intent.target, "checkout": intent.checkout,
        "remote": intent.remote.0, "destination": intent.destination, "interrupted": intent.interrupted,
        "retry": *decision == Decision::RetrySync, "reconnect": reconnect})
}

fn pull_intent(v: &Value) -> Option<PullIntent> {
    let decision = if v.get("retry")?.as_bool()? { Decision::RetrySync } else { Decision::Sync };
    let base = v.get("base")?.as_str()?;
    let target = v.get("target")?.as_str()?;
    if !matches!(base.len(), 40 | 64) || target.len() != base.len()
        || !base.bytes().chain(target.bytes()).all(|b| b.is_ascii_hexdigit()) { return None; }
    Some(PullIntent {
        remote: Remote(v.get("remote")?.as_str()?.into()),
        destination: v.get("destination")?.as_str()?.into(),
        checkout: match v.get("checkout")? { Value::Null => None, path => Some(path.as_str()?.into()) },
        base: base.into(), target: target.into(),
        interrupted: v.get("interrupted")?.as_bool()?,
        plan: if v.get("reconnect")?.as_bool()? { SyncPlan::Reconnecting { decision } } else { SyncPlan::Starting { decision } },
    })
}

use dispatch::RemoteHistory;

fn history_json(history: Option<&RemoteHistory>) -> &'static str {
    match history {
        Some(RemoteHistory::VerificationPending) => "verifying",
        Some(RemoteHistory::AwaitingChoice) => "paused",
        Some(RemoteHistory::KnownRemote) => "known",
        Some(RemoteHistory::RecreationApproved) => "approved",
        Some(RemoteHistory::UnseenRemote) | None => "unseen",
    }
}

fn route_json(route: &dispatch::PeriodRoute) -> Value {
    let endpoint = |e: &dispatch::Endpoint| json!({"remote": e.remote.0, "branch": e.branch.0});
    json!({"pull": endpoint(&route.pull), "push": endpoint(&route.push)})
}

fn period_json(period: &dispatch::ClosedPeriod) -> Value {
    let mut value = route_json(&period.route);
    value["state"] = state_json(&period.state);
    value
}

fn read_route(value: &Value) -> Option<dispatch::PeriodRoute> {
    let endpoint = |e: &Value| {
        let remote = e.get("remote")?.as_str()?;
        let branch = e.get("branch")?.as_str()?;
        if remote.is_empty() || branch.is_empty() { return None; }
        Some(dispatch::Endpoint { remote: Remote(remote.into()), branch: Branch(branch.into()) })
    };
    Some(dispatch::PeriodRoute {
        pull: endpoint(value.get("pull")?)?,
        push: endpoint(value.get("push")?)?,
    })
}

fn closed_period(value: &Value) -> Option<dispatch::ClosedPeriod> {
    Some(dispatch::ClosedPeriod {
        route: read_route(value)?,
        state: state(value.get("state")?)?,
    })
}

fn configuration_json(c: &Configuration, work: &Work) -> Value {
    json!({
        "onboarding": match &c.onboarding { Onboarding::Onboarded => json!("onboarded"), Onboarding::OnboardingAt { step } => json!({"onboardingAt": step_json(step)}) },
        "policy": policy_json(&c.policy),
        "repositories": c.repositories.0.iter().map(|t| json!({
            "autoSyncPaused": work.paused.contains(&t.repository.path),
            "approvedAddresses": work.approved.iter().filter(|((path, _), _)| path == &t.repository.path)
                .map(|((_, remote), (key, label))| (remote.0.clone(), json!({"key":key.0, "label":label})))
                .collect::<serde_json::Map<String, Value>>(),
            "path": t.repository.path.0, "remote": t.repository.remote.0, "overrides": overrides_json(&t.repository.overrides),
            "branches": t.branches.0.iter().map(|b| {
                let key = (t.repository.path.clone(), b.branch.clone());
                let remote = work.destinations.get(&key).unwrap_or(&t.repository.remote);
                let saved = work.memory.get(&key).cloned().unwrap_or(SyncMemory::Ready);
                let intent = work.pushes.get(&key).filter(|i| b.decision == BranchDecision::Tracked && &i.remote == remote);
                let route = work.routes.get(&key);
                let source = route.map_or(remote, |r| &r.pull.remote);
                let pull = work.pulls.get(&key).filter(|i| b.decision == BranchDecision::Tracked && &i.remote == source);
                let periods = work.periods.get(&key).into_iter().flatten().map(period_json).collect::<Vec<_>>();
                json!({"missingAfterRelocation":work.missing_local.contains(&key), "syncedCommit": work.commits.get(&key).map(|id| &id.0), "notificationPeriod": work.notification_periods.get(&key), "needsRouteReview": work.reviews.contains(&key), "destination": remote.0, "route": route.map(route_json), "closedPeriods": periods, "remoteHistory": history_json(work.history.get(&key)), "pullIntent": pull.map(pull_json), "pushIntent": intent.map(push_json), "branch": b.branch.0, "decision": decision_json(&b.decision), "state": state_json(&b.state),
                    "syncMemory": memory_json(restore_memory(b.decision.clone(), saved))})
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn configuration(v: &Value) -> Option<(Configuration, Work)> {
    let mut work = Work::default();
    let onboarding = match v.get("onboarding")? {
        o if o.as_str() == Some("onboarded") => Onboarding::Onboarded,
        o => Onboarding::OnboardingAt { step: step(o.get("onboardingAt")?)? },
    };
    let mut repositories = Vec::new();
    let mut paths = std::collections::HashSet::new();
    for r in v.get("repositories")?.as_array()? {
        let path = RepositoryPath(r.get("path")?.as_str()?.to_string());
        if path.0.is_empty() || !paths.insert(path.clone()) || r.get("remote")?.as_str()?.is_empty() { return None; }
        if let Some(value) = r.get("autoSyncPaused") {
            if value.as_bool()? { work.paused.insert(path.clone()); }
        }
        if let Some(saved) = r.get("approvedAddresses") {
            for (remote, entry) in saved.as_object()? {
                let key = entry.get("key")?.as_str()?;
                if remote.is_empty() || !matches!(key.len(), 40 | 64) || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let label = entry.get("label").and_then(Value::as_str)
                    .filter(|s| !s.contains(['@', '?', '#']) && !s.chars().any(char::is_control)).map(str::to_owned);
                work.approved.insert((path.clone(), Remote(remote.clone())), (dispatch::AddressKey(key.to_owned()), label));
            }
        }
        let mut names = std::collections::HashSet::new();
        let mut branches = Vec::new();
        for b in r.get("branches")?.as_array()? {
            let branch = Branch(b.get("branch")?.as_str()?.to_string());
            if branch.0.is_empty() || !names.insert(branch.clone()) { return None; }
            let decision = decision(b.get("decision")?)?;
            if decision == BranchDecision::Tracked
                && let Some(id) = b.get("notificationPeriod").and_then(Value::as_str)
                && id.len() == 32 && id.bytes().all(|v| v.is_ascii_hexdigit())
            {
                work.notification_periods.insert((path.clone(), branch.clone()), id.to_owned());
            }
            if decision == BranchDecision::Tracked
                && let Some(id) = b.get("syncedCommit").and_then(Value::as_str)
                && crate::update_branch_evidence::valid_commit(id)
            {
                work.commits.insert((path.clone(), branch.clone()), dispatch::CommitId(id.to_owned()));
            }
            if decision == BranchDecision::Tracked && b.get("missingAfterRelocation").and_then(Value::as_bool) == Some(true) {
                work.missing_local.insert((path.clone(), branch.clone()));
            }
            let default = r.get("remote")?.as_str()?;
            let remote = match b.get("destination") {
                None => default,
                Some(v) => v.as_str()?,
            };
            if remote.is_empty() { return None; }
            let route = match b.get("route") {
                None | Some(Value::Null) => None,
                Some(v) => Some(read_route(v)?),
            };
            let source = route.as_ref().map_or(remote, |r| r.pull.remote.0.as_str());
            if route.is_some() || remote != default {
                work.destinations.insert((path.clone(), branch.clone()), Remote(remote.into()));
            }
            if let Some(saved) = b.get("closedPeriods") {
                let periods = saved.as_array()?.iter().map(closed_period).collect::<Option<Vec<_>>>()?;
                if !periods.is_empty() { work.periods.insert((path.clone(), branch.clone()), periods); }
            }
            let history = match b.get("remoteHistory") {
                None => None,
                Some(v) => Some(match v.as_str()? {
                    "verifying" => RemoteHistory::VerificationPending,
                    "paused" => RemoteHistory::AwaitingChoice,
                    "approved" => RemoteHistory::RecreationApproved,
                    "unseen" => RemoteHistory::UnseenRemote,
                    "known" => RemoteHistory::KnownRemote,
                    _ => return None,
                }),
            };
            if let Some(value) = b.get("pushIntent").filter(|v| !v.is_null()) {
                let intent = push_intent(value)?;
                if decision == BranchDecision::Tracked && intent.remote.0 == remote {
                    work.pushes.insert((path.clone(), branch.clone()), intent);
                }
            }
            if let Some(value) = b.get("pullIntent").filter(|v| !v.is_null()) {
                let intent = pull_intent(value)?;
                if decision == BranchDecision::Tracked && intent.remote.0 == source {
                    work.pulls.insert((path.clone(), branch.clone()), intent);
                }
            }
            if let Some(review) = b.get("needsRouteReview") {
                if review.as_bool()? {
                    if route.is_none() { return None; }
                    work.reviews.insert((path.clone(), branch.clone()));
                }
            }
            if let Some(route) = route {
                if route.push.remote.0 != remote { return None; }
                work.routes.insert((path.clone(), branch.clone()), route);
            }
            let saved = restore_memory(decision.clone(), memory(b.get("syncMemory"))?);
            if saved != SyncMemory::Ready {
                let key = (path.clone(), branch.clone());
                work.activity.insert(key.clone(), restored_phase(saved.clone()));
                work.memory.insert(key, saved);
            }
            let state = state(b.get("state")?)?;
            let key = (path.clone(), branch.clone());
            // Older records have no history. Any prior attempt or outstanding
            // intent means we cannot safely assume this is a first push.
            let history = if work.pushes.contains_key(&key) || work.pulls.contains_key(&key) {
                if work.pushes.contains_key(&key) && work.pulls.contains_key(&key) { return None; }
                RemoteHistory::KnownRemote
            } else {
                history.unwrap_or(if state.last_outcome == dispatch::SyncOutcome::NotYetAttempted {
                    RemoteHistory::UnseenRemote
                } else {
                    RemoteHistory::KnownRemote
                })
            };
            if history != RemoteHistory::UnseenRemote { work.history.insert(key, history); }
            branches.push(TrackedBranch { branch, decision, state });
        }
        repositories.push(TrackedRepository {
            repository: Repository {
                path,
                remote: Remote(r.get("remote")?.as_str()?.to_string()),
                overrides: overrides(r.get("overrides")?)?,
            },
            branches: TrackedBranches(branches),
        });
    }
    Some((Configuration { onboarding, policy: policy(v.get("policy")?)?, repositories: TrackedRepositories(repositories) }, work))
}

#[cfg(test)]
mod durability {
    use super::*;
    use dispatch::{Attempt, SyncPhase};

    #[test]
    fn retry_fields_round_trip_independently() {
        use dispatch::{edit_retries, effective_retries, RetryEdit::*};
        let global = Retries::Retrying { count: RetryCount::OneRetry, delay: RetryDelay::OneMinute };
        let custom = RetriesChoice::OwnRetries { value: Retries::Retrying { count: RetryCount::TwoRetries, delay: RetryDelay::FiveMinutes } };
        let persisted = |choice| {
            let mut o = dispatch::new_repository(RepositoryPath("/app".into()), Remote("origin".into()), Branch("main".into())).repository.overrides;
            o.retries = choice;
            let loaded = overrides(&overrides_json(&o)).unwrap();
            assert_eq!(loaded, o);
            loaded.retries
        };
        let count = persisted(edit_retries(custom.clone(), ResetDelay));
        let delay = persisted(edit_retries(custom.clone(), ResetCount));
        assert_eq!(effective_retries(global.clone(), count.clone()), Retries::Retrying { count: RetryCount::TwoRetries, delay: RetryDelay::OneMinute });
        assert_eq!(effective_retries(global, delay.clone()), Retries::Retrying { count: RetryCount::OneRetry, delay: RetryDelay::FiveMinutes });
        assert_eq!(effective_retries(Retries::NoRetries, delay.clone()), Retries::NoRetries);
        assert_eq!(effective_retries(Retries::NoRetries, count.clone()), Retries::Retrying { count: RetryCount::TwoRetries, delay: RetryDelay::OneMinute });
        assert_eq!(edit_retries(count, ResetCount), RetriesChoice::InheritRetries);
        assert_eq!(edit_retries(delay, ResetDelay), RetriesChoice::InheritRetries);
        let off = persisted(edit_retries(custom.clone(), DisableRetries));
        assert_eq!(edit_retries(off, ChooseCount { count: RetryCount::TwoRetries }), custom);
    }

    #[test]
    fn relocation_evidence_is_scoped_to_the_current_tracking_period() {
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let key = (RepositoryPath("/app".into()), Branch("main".into()));
        config.repositories.0.push(dispatch::new_repository(key.0.clone(), Remote("origin".into()), key.1.clone()));
        let mut work = Work::default();
        for length in [40, 64] {
            let id = "a".repeat(length);
            work.record_commit(&key, SyncOutcome::Pushed, &id);
            let mut data = configuration_json(&config, &work);
            let (_, mut loaded) = configuration(&data).unwrap();
            assert_eq!(loaded.commits[&key].0, id);
            loaded.move_period(&config.repositories.0[0], &key.1, &Remote("backup".into()));
            assert!(loaded.commits.is_empty());
            for invalid in ["--all".to_owned(), "0".repeat(40), "z".repeat(64)] {
                data["repositories"][0]["branches"][0]["syncedCommit"] = json!(invalid);
                assert!(configuration(&data).unwrap().1.commits.is_empty());
            }
        }
        config.repositories.0[0].branches.0[0].decision = BranchDecision::LeftAlone;
        work.reconcile_periods(&config);
        assert!(work.commits.is_empty());
    }

    #[test]
    fn reviewed_addresses_are_repository_scoped_and_optional_on_upgrade() {
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let path = RepositoryPath("/app".into());
        let other = RepositoryPath("/work".into());
        let remote = Remote("origin".into());
        for p in [&path, &other] {
            config.repositories.0.push(dispatch::new_repository(p.clone(), remote.clone(), Branch("main".into())));
        }
        let mut work = Work::default();
        let key = (path.clone(), remote);
        let address = (dispatch::AddressKey("a".repeat(40)), Some("example.org/app".to_string()));
        work.approved.insert(key.clone(), address.clone());
        let mut data = configuration_json(&config, &work);
        let (_, mut loaded) = configuration(&data).unwrap();
        assert_eq!(loaded.approved.len(), 1);
        assert_eq!(loaded.approved[&key], address);
        data["repositories"][0].as_object_mut().unwrap().remove("approvedAddresses");
        assert!(configuration(&data).unwrap().1.approved.is_empty());
        config.repositories.0.remove(0);
        loaded.reconcile_periods(&config);
        assert!(loaded.approved.is_empty());
    }
    #[test]
    fn incoming_history_round_trips_without_inventing_counts_for_old_records() {
        let history = Divergence::BehindBy { count: CommitCount(3) };
        assert_eq!(divergence(Some(&divergence_json(&history))), Some(history));
        assert_eq!(divergence(None), Some(Divergence::NotDiverged));
        assert_eq!(divergence(Some(&json!({"behindBy":{"count":0}}))), None);
    }

    #[test]
    fn notification_period_survives_reload_and_changes_with_the_route() {
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let key = (RepositoryPath("/app".into()), Branch("main".into()));
        config.repositories.0.push(dispatch::new_repository(key.0.clone(), Remote("origin".into()), key.1.clone()));
        let mut work = Work::default();
        work.reconcile_periods(&config);
        let id = &work.notification_periods[&key];
        let (config, mut loaded) = configuration(&configuration_json(&config, &work)).unwrap();
        loaded.reconcile_periods(&config);
        assert_eq!(id, &loaded.notification_periods[&key]);
        loaded.move_period(&config.repositories.0[0], &key.1, &Remote("fork".into()));
        loaded.reconcile_periods(&config);
        assert_ne!(id, &loaded.notification_periods[&key]);
    }

    #[test]
    fn archived_periods_are_optional_ordered_and_never_supply_live_work() {
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let key = (RepositoryPath("/app".into()), Branch("main".into()));
        let mut repo = dispatch::new_repository(key.0.clone(), Remote("origin".into()), key.1.clone());
        repo.branches.0[0].state.attempt = Attempt::SecondRetry;
        let mut work = Work::default();
        work.memory.insert(key.clone(), SyncMemory::PendingRetry);
        work.history.insert(key.clone(), RemoteHistory::RecreationApproved);
        work.move_period(&repo, &key.1, &Remote("fork".into()));
        assert_eq!(work.memory[&key], SyncMemory::PendingSync);
        assert!(!work.history.contains_key(&key));
        config.repositories.0.push(dispatch::new_repository(key.0.clone(), Remote("fork".into()), key.1.clone()));
        let mut saved = configuration_json(&config, &work);
        let (active, loaded) = configuration(&saved).unwrap();
        assert_eq!(loaded.periods, work.periods);
        assert_eq!(loaded.periods[&key][0].state.attempt, Attempt::SecondRetry);
        assert_eq!(active.repositories.0[0].branches.0[0].state.attempt, Attempt::FirstTry);
        assert_eq!(loaded.memory[&key], SyncMemory::PendingSync);
        saved["repositories"][0]["branches"][0]["closedPeriods"][0]["pull"]["branch"] = json!("");
        assert!(configuration(&saved).is_none());
        saved["repositories"][0]["branches"][0].as_object_mut().unwrap().remove("closedPeriods");
        let (legacy, work) = configuration(&saved).unwrap();
        assert_eq!(legacy, config);
        assert!(work.periods.is_empty());
    }

    #[test]
    fn older_branch_records_require_consent_after_an_attempt() {
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let key = (RepositoryPath("/app".into()), Branch("main".into()));
        let mut repo = dispatch::new_repository(key.0.clone(), Remote("origin".into()), key.1.clone());
        repo.branches.0[0].state.last_outcome = dispatch::SyncOutcome::UpToDate;
        config.repositories.0.push(repo);
        let mut saved = configuration_json(&config, &Work::default());
        saved["repositories"][0]["branches"][0].as_object_mut().unwrap().remove("remoteHistory");
        let (_, restored) = configuration(&saved).unwrap();
        assert_eq!(restored.history.get(&key), Some(&RemoteHistory::KnownRemote));
        for history in [RemoteHistory::VerificationPending, RemoteHistory::AwaitingChoice, RemoteHistory::RecreationApproved] {
            let mut work = Work::default();
            work.history.insert(key.clone(), history);
            let (_, loaded) = configuration(&configuration_json(&config, &work)).unwrap();
            assert_eq!(loaded.history, work.history);
        }
    }

    #[test]
    fn a_restart_restores_only_live_branch_work_with_its_attempt_history() {
        let file = std::env::temp_dir().join(format!("dispatch-work-{}.json", std::process::id()));
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        let branch = Branch("main".into());
        let mut work = Work::default();
        for (index, saved) in [
            SyncMemory::PendingManual, SyncMemory::PendingSync, SyncMemory::PendingRetry,
            SyncMemory::Covered { until: EpochMinutes(585) },
        ].into_iter().enumerate() {
            let path = RepositoryPath(format!("/clone/{index}"));
            let mut repo = dispatch::new_repository(path.clone(), Remote("origin".into()), branch.clone());
            repo.branches.0[0].state.attempt = Attempt::SecondRetry;
            config.repositories.0.push(repo);
            work.memory.insert((path, branch.clone()), saved);
        }
        save_worker(&file, &config, &work).unwrap();
        let (loaded, restored, _) = load_worker(&file);
        assert_eq!(loaded, StoredConfiguration::StoredConfiguration { configuration: config.clone() });
        assert_eq!(restored.memory, work.memory);
        assert_eq!(restored.activity[&(RepositoryPath("/clone/2".into()), branch.clone())], SyncPhase::WaitingForNetwork);

        config.repositories.0[0].branches.0[0].decision = BranchDecision::LeftAlone;
        config.repositories.0.remove(1);
        save_worker(&file, &config, &restored).unwrap();
        let (_, remaining, _) = load_worker(&file);
        assert_eq!(remaining.memory.len(), 2);
        assert_eq!(remaining.memory[&(RepositoryPath("/clone/2".into()), branch.clone())], SyncMemory::PendingRetry);
        assert_eq!(remaining.memory[&(RepositoryPath("/clone/3".into()), branch)], SyncMemory::Covered { until: EpochMinutes(585) });

        let mut legacy = configuration_json(&config, &restored);
        for repo in legacy["repositories"].as_array_mut().unwrap() {
            repo["branches"][0].as_object_mut().unwrap().remove("syncMemory");
        }
        std::fs::write(&file, legacy.to_string()).unwrap();
        let (loaded, old, _) = load_worker(&file);
        assert_eq!(loaded, StoredConfiguration::StoredConfiguration { configuration: config });
        assert!(old.memory.is_empty());
        std::fs::remove_file(file).unwrap();
    }
}
