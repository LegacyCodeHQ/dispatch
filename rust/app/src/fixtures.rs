//! The data each reference screen shows, as view models. Text the model does not carry yet
//! is in each row's [`RowCopy`]; everything else is derived by the views.
//!
//! Instants are local minutes since the epoch on day zero, so 10:47 is `10 * 60 + 47`.

use crate::view_model::*;

pub const fn at(hour: i64, minute: i64) -> EpochMinutes {
    hour * 60 + minute
}

pub fn now(hour: i64, minute: u8) -> Now {
    Now { instant: at(hour, minute as i64), local_hour: hour, local_minute: minute }
}

fn menu_row(path: &str, branch: &str, status: RepositoryStatus, tone: Tone, next: NextSync, fix: Fix) -> MenuRow {
    MenuRow { path: path.into(), branch: branch.into(), status, tone, next, fix, divergence: Divergence::NotDiverged }
}

const NEXT_HOUR: NextSync = NextSync::Slot { next: NextSlot::NextHour };

pub fn global_policy() -> Policy {
    Policy {
        pushes_per_hour: PushesPerHour::Four,
        direction: Direction::PushAndPull,
        retries: Retries::Retrying { count: RetryCount::OneRetry, delay: RetryDelay::OneMinute },
    }
}

/// "Panel — Needs You": a diverged branch, a retry waiting, two calm rows, notifications off
/// and one new branch.
pub fn panel_needs_you() -> Panel {
    Panel {
        offline: false,
        repositories: vec![],
        remote_attention: None,
        storage_warning: false,
        can_add_repository: true,
        decisions_paused: false,
        menu: Menu {
            state: MenuState::SomeRepositories { tone: Tone::NeedsYou },
            notice: NotificationNotice::NotificationsOff,
            rows: vec![
                MenuRow {
                    divergence: Divergence::DivergedBy { ahead: 2, behind: 1 },
                    ..menu_row("~/code/app", "main", RepositoryStatus::Diverged, Tone::NeedsYou, NextSync::DueNow, Fix::OpenTerminal)
                },
                menu_row(
                    "~/code/notes",
                    "main",
                    RepositoryStatus::RetryPending,
                    Tone::Waiting,
                    NextSync::RetryAt { instant: at(10, 51) },
                    Fix::NoFix,
                ),
                menu_row("~/code/site", "main", RepositoryStatus::Pushed, Tone::Calm, NEXT_HOUR, Fix::NoFix),
                menu_row("~/code/app", "feature", RepositoryStatus::UpToDate, Tone::Calm, NEXT_HOUR, Fix::NoFix),
            ],
            new_branches: vec![NewBranch { path: "~/code/notes".into(), branch: "spike-search".into() }],
        },
        copy: vec![
            // The remote's name comes from the configuration, as `from_model` takes it.
            RowCopy {
                detail: dispatch_agent::failure_guidance("origin", &dispatch::SyncOutcome::Diverged),
                next: crate::present::apart(Divergence::DivergedBy { ahead: 2, behind: 1 }, "origin", Some("main")),
                ..RowCopy::default()
            },
            RowCopy {
                detail: Some("origin couldn't be reached at 10:46. Retrying 5 minutes later.".into()),
                ..RowCopy::default()
            },
            RowCopy::default(),
            RowCopy::default(),
        ],
        now: now(10, 47),
        ask_at: Some(at(11, 32)),
        repository_count: 3,
        branch_count: 4,
        highlight: None,
    }
}

/// "Panel — Calm": everything synced.
pub fn panel_calm() -> Panel {
    Panel {
        offline: false,
        repositories: vec![],
        remote_attention: None,
        storage_warning: false,
        can_add_repository: true,
        decisions_paused: false,
        menu: Menu {
            state: MenuState::SomeRepositories { tone: Tone::Calm },
            notice: NotificationNotice::NoNotice,
            rows: vec![
                menu_row("~/code/app", "main", RepositoryStatus::Pushed, Tone::Calm, NEXT_HOUR, Fix::NoFix),
                menu_row("~/code/app", "feature", RepositoryStatus::UpToDate, Tone::Calm, NEXT_HOUR, Fix::NoFix),
                menu_row("~/code/notes", "main", RepositoryStatus::Pushed, Tone::Calm, NEXT_HOUR, Fix::NoFix),
                menu_row(
                    "~/code/site",
                    "main",
                    RepositoryStatus::UpToDate,
                    Tone::Calm,
                    NextSync::Slot { next: NextSlot::ThisHour { minute: 48 } },
                    Fix::NoFix,
                ),
            ],
            new_branches: vec![],
        },
        copy: vec![
            RowCopy::default(),
            RowCopy::default(),
            RowCopy::default(),
            // The site repository syncs five times an hour, its own setting.
            RowCopy { next: Some("Next sync 10:48 · 5 an hour".into()), ..RowCopy::default() },
        ],
        now: now(10, 47),
        ask_at: None,
        repository_count: 3,
        branch_count: 4,
        highlight: None,
    }
}

/// "Panel — No Repositories".
pub fn panel_no_repositories() -> Panel {
    Panel {
        offline: false,
        repositories: vec![],
        remote_attention: None,
        storage_warning: false,
        can_add_repository: true,
        decisions_paused: false,
        menu: Menu {
            state: MenuState::NoRepositories,
            notice: NotificationNotice::NoNotice,
            rows: vec![],
            new_branches: vec![],
        },
        copy: vec![],
        now: now(10, 47),
        ask_at: None,
        repository_count: 0,
        branch_count: 0,
        highlight: None,
    }
}

/// "Panel — Remote Gone and Unreachable": two branches need you, for different reasons.
pub fn panel_remote_gone() -> Panel {
    Panel {
        offline: false,
        repositories: vec![],
        remote_attention: None,
        storage_warning: false,
        can_add_repository: true,
        decisions_paused: false,
        menu: Menu {
            state: MenuState::SomeRepositories { tone: Tone::NeedsYou },
            notice: NotificationNotice::NoNotice,
            rows: vec![
                menu_row("~/code/site", "main", RepositoryStatus::RemoteGone, Tone::NeedsYou, NextSync::DueNow, Fix::ChangeRemote),
                menu_row("~/code/notes", "main", RepositoryStatus::Unreachable, Tone::NeedsYou, NEXT_HOUR, Fix::CheckConnection),
                menu_row("~/code/app", "main", RepositoryStatus::UpToDate, Tone::Calm, NEXT_HOUR, Fix::NoFix),
            ],
            new_branches: vec![],
        },
        copy: vec![
            RowCopy {
                detail: Some("origin is no longer configured. Use Change Remote for this branch.".into()),
                next: Some("Stopped at 10:45".into()),
                ..RowCopy::default()
            },
            RowCopy {
                detail: Some(
                    "Couldn’t reach origin at 10:56. Check your connection and repository access."
                        .into(),
                ),
                next: Some("Last success 10:30 · Next try at 11:00".into()),
                ..RowCopy::default()
            },
            RowCopy { last_success: Some("Last success 10:45".into()), next: Some("Next sync 11:00".into()), ..RowCopy::default() },
        ],
        now: now(10, 57),
        ask_at: None,
        repository_count: 3,
        branch_count: 3,
        highlight: None,
    }
}

fn inherit_all() -> Overrides {
    Overrides {
        pushes_per_hour: PushesPerHourChoice::InheritPushesPerHour,
        direction: DirectionChoice::InheritDirection,
        retries: RetriesChoice::InheritRetries,
    }
}

fn tracked(branch: &str, decision: BranchDecision) -> TrackedBranch {
    TrackedBranch { source: None, separated: false, route: None, branch: branch.into(), decision, destination: "origin".into(), problem: None }
}

/// The configuration behind the settings screens: three repositories, `notes` with its own
/// direction and retries and two branches nobody tracks.
pub fn configuration() -> Configuration {
    Configuration {
        onboarding: Onboarding::Onboarded,
        policy: global_policy(),
        repositories: vec![
            TrackedRepository {
                repository: Repository { path: "~/code/app".into(), remote: "origin".into(), overrides: inherit_all() },
                branches: vec![tracked("main", BranchDecision::Tracked), tracked("feature", BranchDecision::Tracked)],
            },
            TrackedRepository {
                repository: Repository {
                    path: "~/code/notes".into(),
                    remote: "origin".into(),
                    overrides: Overrides {
                        pushes_per_hour: PushesPerHourChoice::InheritPushesPerHour,
                        direction: DirectionChoice::OwnDirection { value: Direction::PushOnly },
                        retries: RetriesChoice::OwnRetries {
                            value: Retries::Retrying { count: RetryCount::TwoRetries, delay: RetryDelay::FiveMinutes },
                        },
                    },
                },
                branches: vec![
                    tracked("main", BranchDecision::Tracked),
                    tracked("spike-search", BranchDecision::Found { found_at: at(10, 47) }),
                    tracked("old-draft", BranchDecision::LeftAlone),
                ],
            },
            TrackedRepository {
                repository: Repository { path: "~/code/site".into(), remote: "origin".into(), overrides: inherit_all() },
                branches: vec![tracked("main", BranchDecision::Tracked)],
            },
        ],
    }
}

fn settings(pane: SettingsPane) -> Settings {
    Settings {
        update: (dispatch::UpdatePhase::UpdateIdle,dispatch::LookupResult::NoResult,String::new()),
        can_update: true,
        ignored_expanded: false, paused: Default::default(), repository_priority: Default::default(), missing_folders: Default::default(), sync_notices: Default::default(), branch_warnings: Default::default(), relocation_error: None,
        storage_warning: false, login_needs_approval: false, permission: Some(NotificationNotice::AllowNotifications),
        save_failed: false,
        configuration: configuration(),
        pane,
        tones: vec![
            ("~/code/app".into(), Tone::NeedsYou),
            ("~/code/notes".into(), Tone::Waiting),
            ("~/code/site".into(), Tone::Calm),
        ],
        open_at_login: true,
        ask_at: Some(at(11, 32)),
    }
}

/// "Settings — General".
pub fn settings_general() -> Settings {
    settings(SettingsPane::General)
}

/// "Settings — Repository": the `notes` pane.
pub fn settings_repository() -> Settings {
    settings(SettingsPane::Repository { path: "~/code/notes".into() })
}

/// An onboarding step as the design shows it.
pub fn onboarding(step: OnboardingStep) -> OnboardingWindow {
    OnboardingWindow {
        step,
        open_at_login: true,
        login_needs_approval: true,
        folder: Some("~/code/app".into()),
        check: Some(RepositoryCheck::Ready { route: None, remotes: vec!["origin".into()], branch: "main".into() }),
        policy: global_policy(),
    }
}

/// "Add Repository — Choosing", "— Checking", "— Detached HEAD" and "— Confirm".
pub fn add_repository_choosing() -> AddRepository {
    AddRepository::Choosing
}

pub fn add_repository_checking() -> AddRepository {
    AddRepository::Checking { path: "~/code/notes".into() }
}

pub fn add_repository_detached_head() -> AddRepository {
    AddRepository::Checked {
        path: "~/code/notes".into(),
        check: RepositoryCheck::Problem { problem: RepositoryProblem::DetachedHead },
        remote: "origin".into(),
        policy: global_policy(),
    }
}

pub fn add_repository_confirm() -> AddRepository {
    AddRepository::Checked {
        path: "~/code/notes".into(),
        check: RepositoryCheck::Ready { route: None, remotes: vec!["origin".into()], branch: "main".into() },
        remote: "origin".into(),
        policy: global_policy(),
    }
}

/// The warning and conflict examples share the same repository inventory.
pub fn remote_panel(conflict: bool) -> Panel {
    use dispatch as m;
    let mut p = panel_calm();
    p.remote_attention=Some(if conflict {m::PanelPriority::ErrorHeader}else{m::PanelPriority::WarningHeader});
    p.copy.clear();
    p.menu.rows.clear();
    p.branch_count = 8;
    for (repo, names, schedule) in [
        ("notes", &["develop", "main", "release"][..], ""),
        ("website", &["main", "feature", "develop", "release"][..], "Synced 10 minutes ago  ·  Next in 5 minutes"),
        ("dotfiles", &["main"][..], "Synced 1 hour ago  ·  Next in 10 minutes"),
    ] {
        let path = format!("~/code/{repo}");
        let mut reports = Vec::new();
        let mut indices = Vec::new();
        for &name in names {
            let mut c = RowCopy {
                schedule: Some(if name == "develop" { "Synced 8 minutes ago  ·  Next in 10 minutes" }
                    else { "Synced 20 minutes ago  ·  Next in 25 minutes" }.into()),
                sync: Some(m::SyncPhase::Idle), ..Default::default()
            };
            if repo == "notes" && name == "main" {
                let phase = if conflict {
                    c.route = Some("Pull from upstream/main\nPush to origin/main".into());
                    c.recovery = Some((m::PullSeverity::PullError,"Remotes have diverged.".into()));
                    m::SyncPhase::ConflictingRemotes
                } else {
                    c.recovery = Some((m::PullSeverity::PullWarning,"Couldn’t verify remote.".into()));
                    m::SyncPhase::VerificationWarning
                };
                c.sync = Some(phase.clone());
                reports.push(m::BranchReport { branch:m::Branch(name.into()), phase, status:m::RepositoryStatus::Blocked });
            }
            indices.push(p.copy.len());
            p.copy.push(c);
            p.menu.rows.push(menu_row(&path,name,RepositoryStatus::UpToDate,Tone::Calm,NEXT_HOUR,Fix::NoFix));
        }
        p.repositories.push(RepositorySummary {has_success:true,auto_sync_paused:false,auth:None,restored:0.,replacement:None,recovery:vec![],remote_issue:None,access: vec![], flash_opacity: 0.0, path,remotes:vec![("origin".into(),indices)],
            attention:m::repository_attention(m::BranchReports(reports)), schedule:schedule.into()});
    }
    p
}

pub fn home_panel(scene:&str) -> Panel {
    use dispatch as m;
    if matches!(scene,"home-offline-notice"|"home-offline-storage"|"home-empty-storage") {
        let mut p=if scene=="home-empty-storage" {panel_no_repositories()}else{home_panel("home-offline-home")};
        p.storage_warning=scene.ends_with("storage");
        p.can_add_repository=!p.storage_warning;
        p.decisions_paused=p.storage_warning;
        if !p.repositories.is_empty() {
            p.menu.notice=NotificationNotice::NotificationsOff;
            p.repositories[1].attention=m::RepositoryAttention::OneError {report:m::BranchReport {
                branch:m::Branch("main".into()),status:m::RepositoryStatus::Blocked,
                phase:m::SyncPhase::NeedsAttention{reason:m::PullPauseReason::RepositoryUnavailable}
            }};
            p.copy[3].detail=Some("1 error  ·  Repository access denied".into());
            if p.storage_warning {p.menu.new_branches.push(NewBranch{path:"~/code/notes".into(),branch:"feature/search".into()});}
        }
        return p;
    }
    if scene.starts_with("home-notice-") {
        let mut p=if scene.contains("empty"){panel_no_repositories()}else{home_panel("home-calm-home")};
        p.menu.notice=if scene.ends_with("allow"){NotificationNotice::AllowNotifications}else{NotificationNotice::NotificationsOff};
        return p;
    }
    if scene=="home-empty" {return panel_no_repositories();}
    let mut p=remote_panel(false);
    p.remote_attention=None;
    p.copy.swap(0,1);
    p.menu.rows.swap(0,1);
    p.offline=scene.contains("offline");
    p.repositories[0].attention=m::RepositoryAttention::NoIssues;
    p.repositories[0].remotes=vec![("origin".into(),vec![0,1]),("upstream".into(),vec![2])];
    p.repositories[0].schedule="Synced 5 minutes ago  ·  Next in 10 minutes".into();
    p.copy[0]=RowCopy {schedule:Some(p.repositories[0].schedule.clone()),sync:Some(m::SyncPhase::Idle),..Default::default()};
    if scene == "home-paused-details" {
        p.repositories[0].auto_sync_paused = true;
        p.repositories[0].schedule = "Synced 5 minutes ago".into();
        for row in &mut p.copy[..3] {
            row.schedule = row.schedule.as_ref().map(|text| text.split("  ·").next().unwrap().into());
        }
    }
    if p.offline {
        for repo in &mut p.repositories { repo.schedule=repo.schedule.split("  ·").next().unwrap().into(); }
        for c in &mut p.copy { c.schedule=c.schedule.as_ref().map(|s|s.split("  ·").next().unwrap().into()); }
    }
    if scene == "home-overflow-details" {
        let path = "~/code/website";
        p.copy.clear();
        p.menu.rows.clear();
        p.repositories.truncate(1);
        p.repositories[0].path = path.into();
        p.repositories[0].remotes.clear();
        p.branch_count = 24;
        let visible = [("feature/login", 4), ("fix/redirect", 6), ("docs/api", 9),
            ("feature/pricing", 11), ("release", 2), ("staging", 7), ("hotfix/cache", 2)];
        for (remote, range) in [("origin", 0..4), ("upstream", 4..14), ("backup", 14..24)] {
            p.repositories[0].remotes.push((remote.into(), range.clone().collect()));
            for i in range {
                let (branch, ago) = visible.get(i).copied().unwrap_or(("topic", 5));
                let name = if i < visible.len() { branch.to_owned() } else { format!("topic-{i}") };
                p.menu.rows.push(menu_row(path, &name, RepositoryStatus::UpToDate, Tone::Calm, NEXT_HOUR, Fix::NoFix));
                p.copy.push(RowCopy {
                    schedule: Some(format!("Synced {ago} minutes ago  ·  Next in {} minutes", 15 - ago)),
                    sync: Some(m::SyncPhase::Idle),
                    ..Default::default()
                });
            }
        }
    }
    if scene.contains("no-remotes") {
        p.repositories[1].remote_issue=Some(dispatch_agent::engine::RemoteIssue::Empty);
        p.repositories[1].remotes.clear();
        p.branch_count=4;
        p.menu.new_branches.push(NewBranch{path:"~/code/website".into(),branch:"feature/search".into()});
        if scene.ends_with("details"){p.repositories.swap(0,1);}
    }
    if scene.contains("syncing") { p.copy[0].sync=Some(m::SyncPhase::Syncing); }
    if scene.contains("new") {
        let path="~/code/website".to_owned();
        p.branch_count=7;
        p.repositories[1].remotes[0].1.pop();
        if scene.ends_with("details") {
            p.repositories[0].path=path.clone();
            for r in &mut p.menu.rows[..3] {r.path=path.clone();}
        }
        for name in ["feature/search","hotfix/login"] {
            p.menu.new_branches.push(NewBranch {path:path.clone(),branch:name.into()});
        }
    }
    if scene=="home-mixed-home" {
        p.branch_count=10;
        p.copy[3].sync=Some(m::SyncPhase::Syncing);
        for name in ["release","develop"] {
            p.repositories[2].remotes[0].1.push(p.copy.len());
            p.copy.push(RowCopy::default());
            p.menu.rows.push(menu_row("~/code/dotfiles",name,RepositoryStatus::Blocked,Tone::NeedsYou,NEXT_HOUR,Fix::OpenTerminal));
        }
        p.repositories[2].attention=m::RepositoryAttention::MixedIssues {errors:m::IssueCount(1),warnings:m::IssueCount(2)};
    }
    p
}

/// Access failures can leave a backup remote unaffected.
pub fn auth_panel(scene: &str) -> Panel {
    use dispatch::{self as m, AuthEvent::*, AuthPhase::*, AuthRoute::*};
    let mut p = access_panel("remote-access-expired-details");
    let repo = &mut p.repositories[0];
    let state = scene.trim_start_matches("remote-auth-").trim_end_matches("-details");
    let route = if matches!(state, "terminal" | "checking" | "verified" | "unavailable") {
        TerminalRequired
    } else {
        ProviderAvailable
    };
    let mut phase = AuthPaused;
    for event in match state {
        "required" | "terminal" => vec![],
        "waiting" => vec![AuthPanelAction],
        "cancelled" => vec![AuthPanelAction, AuthCancelled],
        "failed" => vec![AuthPanelAction, AuthUnsuccessful],
        "checking" => vec![CheckAccess],
        "unavailable" => vec![CheckAccess, AuthUnsuccessful],
        "verified" => vec![CheckAccess, AuthVerified],
        "restored" | "completed" => vec![AuthPanelAction, AuthVerified],
        _ => panic!("unknown recovery scene {scene}"),
    } {
        phase = m::auth_transition(phase, event, route.clone()).phase;
    }
    if phase == AuthReady {
        let syncing = state != "completed";
        repo.access.clear();
        repo.attention = m::RepositoryAttention::NoIssues;
        repo.restored = if syncing { 1.0 } else { 0.0 };
        p.remote_attention = None;
        for copy in &mut p.copy[..3] {
            copy.paused_access = None;
            copy.sync = Some(if syncing { m::SyncPhase::Syncing } else { m::SyncPhase::Finished });
            if !syncing { copy.schedule = Some("Synced just now".into()); }
        }
    } else {
        let cause = m::AccessCause::MissingCredentials;
        repo.access[0].0 = cause.clone();
        repo.auth = Some(AuthBanner {
            id: "access:example".into(), route, phase, cause, remote: m::Remote("origin".into()),
        });
    }
    p
}

pub fn access_panel(scene: &str) -> Panel {
    use dispatch as m;
    let mut p = remote_panel(false);
    p.remote_attention = Some(m::PanelPriority::ErrorHeader);
    let denied = scene.contains("denied");
    let all = scene.contains("expired");
    let cause = if denied { m::AccessCause::DeniedRemote } else { m::AccessCause::ExpiredCredential };
    for repo in p.repositories.iter_mut().take(if scene.contains("shared") { 2 } else { 1 }) {
        repo.attention = m::access_attention(m::AccessImpact::PauseForAccess, cause.clone());
        repo.access.push((cause.clone(), "origin".into()));
    }
    if !all {
        p.repositories[0].remotes = vec![("origin".into(), vec![0,1]), ("backup".into(), vec![2])];
    }
    for (i, minutes) in [8,12,20].into_iter().enumerate() {
        p.copy[i] = RowCopy {
            paused_access: (all || i < 2).then(|| format!("Sync paused  ·  Last synced {minutes} minutes ago")),
            schedule: Some(format!("Synced {minutes} minutes ago  ·  Next in 5 minutes")),
            sync: Some(m::SyncPhase::Idle),
            ..Default::default()
        };
    }
    p
}

pub fn manual_panel(name: &str) -> Panel {
    use dispatch::{ManualPullState::*, ManualPushState::*};
    use dispatch_agent::engine::Transfer::{Pull, Push};
    let mut p = remote_panel(false);
    p.repositories.truncate(1);
    p.repositories[0].remotes = vec![("origin".into(), vec![0, 1]), ("upstream".into(), vec![2])];
    p.menu.rows.truncate(3);
    p.menu.rows.swap(0, 1);
    p.copy.truncate(3);
    p.offline = name.contains("-offline-");
    for (i, minutes) in [5, 5, 20].iter().enumerate() {
        let next = if i == 2 { 25 } else { 10 };
        p.copy[i] = RowCopy {
            schedule: Some(if p.offline {
                format!("Synced {minutes} minutes ago")
            } else {
                format!("Synced {minutes} minutes ago  ·  Next in {next} minutes")
            }),
            ..Default::default()
        };
    }
    let push = name.starts_with("remote-push-");
    let stage = match (push, name.split('-').nth(2).unwrap()) {
        (_, "done") => {
            p.copy[1].schedule = Some("Synced just now  ·  Next in 15 minutes".into());
            return p;
        }
        (_, "offline") => Push(WaitingToVerify),
        (true, "active") => Push(Publishing),
        (false, "active") => Pull(PullFetching),
        (true, "finish") => Push(CheckingPush),
        (false, "finish") => Pull(PullApplying),
        (true, "failed") => Push(PublicationFailed),
        (false, "failed") => Pull(ShowPullFailure),
        (true, "cancel") => Push(StoppingPush),
        (false, "cancel") => Pull(PullCancelling),
        (true, "terminal") => Push(PublicationUnavailable),
        (false, "terminal") => Pull(TerminalOnly),
        (true, _) => Push(OfferPush),
        (false, _) => Pull(OfferPull),
    };
    if name.contains("-offer-") || name.contains("-terminal-") {
        p.copy[1].flash_opacity = 1.0;
    }
    p.copy[1].transfer = Some((1, stage, Some(if push { 2 } else { 3 }), "Synced 5 minutes ago".into()));
    p
}

pub fn recovery_panel(scene: &str) -> Panel {
    use dispatch as m;
    let mut p = remote_panel(false);
    let empty = scene.contains("empty");
    p.menu.rows[2].branch = "feature/search".into();
    let repo = &mut p.repositories[0];
    if empty {
        repo.remote_issue = Some(dispatch_agent::engine::RemoteIssue::Empty);
    }
    repo.recovery.push((
        "origin".into(),
        dispatch_agent::engine::AddressReview {
            plan: if empty {
                m::RecoveryPlan::AddRemoteInTerminal
            } else {
                m::RecoveryPlan::ReviewAddress
            },
            previous: Some("github.com/legacycode/notes.git".into()),
            current: Some("github.com/other-team/notes.git".into()),
            key: (!empty).then(|| m::AddressKey("preview".into())),
            choices: vec![],
            periods: vec![],
            branches: p.menu.rows[..3].iter().map(|r| m::Branch(r.branch.clone())).collect(),
        },
    ));
    if scene.contains("choose") || scene.contains("confirm") {
        let r = &mut repo.recovery[0].1;
        r.plan = m::RecoveryPlan::ChooseReplacement;
        r.choices
            .push((m::Remote("upstream".into()), m::AddressKey("preview".into())));
        if scene.contains("confirm") {
            repo.replacement = Some(("origin".into(), "upstream".into()));
        }
        repo.remotes.push(("upstream".into(), vec![3]));
        p.menu.rows[3] = menu_row(
            &repo.path,
            "release",
            RepositoryStatus::UpToDate,
            Tone::Calm,
            NEXT_HOUR,
            Fix::NoFix,
        );
        p.copy[3] = RowCopy {
            schedule: Some("Synced 20 minutes ago  ·  Next in 25 minutes".into()),
            sync: Some(m::SyncPhase::Idle),
            ..Default::default()
        };
        p.repositories.truncate(1);
        p.menu.rows.truncate(4);
        p.copy.truncate(4);
    }
    for (i, minutes) in [5, 8, 12].into_iter().enumerate() {
        p.copy[i] = RowCopy {
            paused_access: Some(format!("Sync paused  ·  Last synced {minutes} minutes ago")),
            ..Default::default()
        };
    }
    p
}

pub fn missing_panel(name: &str) -> Panel {
    use dispatch::{ManualPushState::*, SyncPhase::*};
    use dispatch_agent::engine::Transfer::Push;
    let mut p = remote_panel(false);
    p.repositories.truncate(1);
    p.menu.rows.truncate(3);
    p.copy.truncate(3);
    let kind = name.split('-').nth(2).unwrap();
    p.offline = kind == "offline";
    if p.offline {
        for (i, minutes) in [(0, 8), (2, 20)] {
            p.copy[i].schedule = Some(format!("Synced {minutes} minutes ago"));
        }
    }
    let mut c = RowCopy::default();
    match kind {
        "readonly" => c.sync = Some(MissingReadOnly),
        "writable" | "confirm" => {
            c.sync = Some(MissingWritable);
            c.confirming_recreation = kind == "confirm";
        }
        "done" => c.schedule = Some("Synced just now  ·  Next in 10 minutes".into()),
        other => {
            let state = match other {
                "active" => Publishing,
                "cancel" => StoppingPush,
                "finish" => CheckingPush,
                "offline" => WaitingToVerify,
                "failed" => PublicationFailed,
                _ => unreachable!(),
            };
            c.recreating = true;
            c.transfer = Some((1, Push(state), None, String::new()));
        }
    }
    p.copy[1] = c;
    p
}
