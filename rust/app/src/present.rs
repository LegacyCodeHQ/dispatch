//! The words the screens show for model values: status labels, timing lines, policy names.
//! Kept apart from layout so the copy can be checked and changed in one place.

use crate::view_model::*;

/// `HH:MM` for an instant. Instants are local minutes since the epoch.
pub fn clock(instant: EpochMinutes) -> String {
    let day = instant.rem_euclid(24 * 60);
    format!("{}:{:02}", day / 60, day % 60)
}

/// A path as people read it: the home folder as `~`.
pub fn display_path(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && (path == home || path.starts_with(&format!("{home}/"))) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_owned(),
    }
}

/// The remote a new repository syncs with: `origin` when it has one, otherwise its first.
pub fn first_remote(remotes: &[Remote]) -> &str {
    remotes.iter().find(|r| *r == "origin").or(remotes.first()).map(String::as_str).unwrap_or("origin")
}

/// The last component of a repository path: its name in lists.
pub fn repository_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

pub fn status_label(status: RepositoryStatus) -> &'static str {
    match status {
        RepositoryStatus::FirstSyncPending => "Waiting",
        RepositoryStatus::UpToDate => "Up to date",
        RepositoryStatus::Pushed => "Pushed",
        RepositoryStatus::FastForwarded => "Pulled",
        RepositoryStatus::RetryPending => "Retrying",
        RepositoryStatus::Rejected => "Rejected",
        RepositoryStatus::Unreachable => "Unreachable",
        RepositoryStatus::Blocked => "Blocked",
        RepositoryStatus::Diverged => "Diverged",
        RepositoryStatus::NeedsPull => "Pull required",
        RepositoryStatus::NeedsPush => "Needs push",
        RepositoryStatus::RemoteGone => "Remote gone",
    }
}

/// The monospaced timing line.
pub fn next_line(next: NextSync, now: Now) -> String {
    match next {
        NextSync::ScheduledAt { instant } => format!("Next sync {}", clock(instant)),
        NextSync::DueNow => "Syncing now".into(),
        NextSync::RetryAt { instant } => format!("Retry at {}", clock(instant)),
        NextSync::Slot { next: NextSlot::ThisHour { minute } } => {
            format!("Next sync {}:{minute:02}", now.local_hour.rem_euclid(24))
        }
        NextSync::Slot { next: NextSlot::NextHour } => {
            format!("Next sync {}:00", (now.local_hour + 1).rem_euclid(24))
        }
    }
}

/// Only show measured incoming history while the branch still needs a pull.
pub fn incoming_count(row: &crate::view_model::MenuRow, phase: Option<&dispatch::SyncPhase>) -> Option<u32> {
    use dispatch::SyncPhase;
    if !matches!(phase, None | Some(SyncPhase::Idle | SyncPhase::Finished | SyncPhase::WaitingForNetwork)) {
        return None;
    }
    match (row.status, row.divergence) {
        (RepositoryStatus::NeedsPull | RepositoryStatus::Blocked | RepositoryStatus::RetryPending,
            Divergence::BehindBy { count }) if count > 0 => Some(count),
        _ => None,
    }
}

/// How far a diverged branch is from its remote: "2 ahead · 1 behind origin/main".
pub fn apart(divergence: Divergence, remote: &str, branch: Option<&str>) -> Option<String> {
    let target = branch.map_or_else(|| remote.to_owned(), |name| format!("{remote}/{name}"));
    match divergence {
        Divergence::NotDiverged | Divergence::BehindBy { .. } => None,
        Divergence::DivergedBy { ahead, behind } => Some(format!("{ahead} ahead · {behind} behind {target}")),
    }
}

/// The panel's headline for its loudest tone.
pub fn overall(panel: &Panel) -> String {
    if panel.remote_attention.is_some() { return "Needs attention".into(); }
    let menu = &panel.menu;
    let needing = menu.rows.iter().filter(|r| r.tone == Tone::NeedsYou).count();
    let waiting = menu.rows.iter().filter(|r| r.tone == Tone::Waiting).count();
    match menu.state {
        MenuState::NoRepositories => "No repositories yet".into(),
        _ if menu.rows.is_empty() => "No tracked branches".into(),
        _ if needing == 1 => "1 branch needs you".into(),
        _ if needing > 1 => format!("{needing} branches need you"),
        _ if waiting == 1 => "1 branch is retrying".into(),
        _ if waiting > 1 => format!("{waiting} branches are retrying"),
        _ if panel.copy.iter().any(|row| row.pending.is_some()) => "Local commits pending".into(),
        _ => "Everything is synced".into(),
    }
}

pub fn counts(repositories: usize, branches: usize) -> String {
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    format!(
        "{} · {} tracked",
        plural(repositories, "repository", "repositories"),
        plural(branches, "branch", "branches")
    )
}

pub fn pushes_per_hour(value: PushesPerHour) -> &'static str {
    match value {
        PushesPerHour::One => "1 an hour",
        PushesPerHour::Two => "2 an hour",
        PushesPerHour::Three => "3 an hour",
        PushesPerHour::Four => "4 an hour",
        PushesPerHour::Five => "5 an hour",
        PushesPerHour::Six => "6 an hour",
    }
}

/// "4 pushes an hour", for sentences.
pub fn pushes_sentence(value: PushesPerHour) -> String {
    let n = pushes_per_hour(value).split(' ').next().unwrap_or("4").to_owned();
    if n == "1" { "1 push an hour".into() } else { format!("{n} pushes an hour") }
}

pub fn direction(value: Direction) -> &'static str {
    match value {
        Direction::PushAndPull => "Push and pull",
        Direction::PushOnly => "Push only",
        Direction::PullOnly => "Pull only",
    }
}

pub fn retry_count(count: RetryCount) -> &'static str {
    match count {
        RetryCount::OneRetry => "1 retry",
        RetryCount::TwoRetries => "2 retries",
        RetryCount::ThreeRetries => "3 retries",
    }
}

pub fn retry_delay(delay: RetryDelay) -> &'static str {
    match delay {
        RetryDelay::OneMinute => "1 minute",
        RetryDelay::TwoMinutes => "2 minutes",
        RetryDelay::FiveMinutes => "5 minutes",
    }
}

/// "4 pushes an hour, push and pull, 1 retry after 1 minute".
pub fn policy_sentence(policy: Policy) -> String {
    let retries = match policy.retries {
        Retries::NoRetries => "no retries".to_owned(),
        Retries::Retrying { count, delay } => format!("{} after {}", retry_count(count), retry_delay(delay)),
    };
    format!(
        "{}, {}, {}",
        pushes_sentence(policy.pushes_per_hour),
        direction(policy.direction).to_lowercase(),
        retries
    )
}
