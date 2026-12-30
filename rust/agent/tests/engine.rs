//! The clock, the stored configuration and the engine, end to end against a real repository.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dispatch_agent::engine::{self, Engine};
use dispatch_agent::{clock, storage};
use chrono::{Local, TimeZone};
use dispatch::*;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dispatch-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn the_clock_counts_minutes_and_local_hours_from_the_epoch() {
    let t = Local.with_ymd_and_hms(2026, 12, 20, 10, 47, 30).unwrap();
    let now = clock::now_at(t);
    assert_eq!(now.instant.0, t.timestamp() / 60);
    assert_eq!(now.local_minute, Minute(47));
    let offset = i64::from(t.offset().local_minus_utc());
    assert_eq!(now.local_hour.0, (t.timestamp() + offset) / 3600);
}

#[test]
fn a_configuration_survives_being_stored() {
    let dir = temp("store");
    let path = dir.join("configuration.json");
    assert_eq!(storage::load(&path), StoredConfiguration::NoConfiguration);
    let configuration = Configuration {
        onboarding: Onboarding::OnboardingAt { step: OnboardingStep::LoginStep },
        policy: Policy { pushes_per_hour: PushesPerHour::Five, direction: Direction::PushOnly, retries: Retries::Retrying { count: RetryCount::TwoRetries, delay: RetryDelay::FiveMinutes } },
        repositories: TrackedRepositories(vec![TrackedRepository {
            repository: Repository {
                path: RepositoryPath("/code/notes".into()),
                remote: Remote("origin".into()),
                overrides: Overrides {
                    pushes_per_hour: PushesPerHourChoice::InheritPushesPerHour,
                    direction: DirectionChoice::OwnDirection { value: Direction::PullOnly },
                    retries: RetriesChoice::OwnRetries { value: Retries::NoRetries },
                },
            },
            branches: TrackedBranches(vec![
                TrackedBranch { branch: Branch("main".into()), decision: BranchDecision::Tracked, state: SyncState { last_success: LastSuccess::SyncedAt { instant: EpochMinutes(29_400_000) }, last_attempt_at: EpochMinutes(29_400_015), last_local_hour: LocalHour(490_000), last_local_minute: Minute(15), last_slot_start: Minute(15), last_outcome: SyncOutcome::Diverged, attempt: Attempt::SecondRetry, divergence: Divergence::DivergedBy { ahead: CommitCount(2), behind: CommitCount(1) } } },
                TrackedBranch { branch: Branch("spike".into()), decision: BranchDecision::Found { found_at: EpochMinutes(29_400_001) }, state: SyncState { last_success: LastSuccess::NoSuccess, last_attempt_at: EpochMinutes(0), last_local_hour: LocalHour(0), last_local_minute: Minute(0), last_slot_start: Minute(0), last_outcome: SyncOutcome::NotYetAttempted, attempt: Attempt::FirstTry, divergence: Divergence::NotDiverged } },
            ]),
        }]),
    };
    storage::save(&path, &configuration).unwrap();
    assert_eq!(storage::load(&path), StoredConfiguration::StoredConfiguration { configuration });
}

#[test]
fn a_file_from_before_divergence_reads_as_not_diverged() {
    let dir = temp("older");
    let path = dir.join("configuration.json");
    std::fs::write(
        &path,
        r#"{"onboarding": "onboarded", "policy": {"pushesPerHour": "four", "direction": "pushAndPull", "retries": "noRetries"},
            "repositories": [{"path": "/code/app", "remote": "origin", "overrides": {"pushesPerHour": "inherit", "direction": "inherit", "retries": "inherit"},
              "branches": [{"branch": "main", "decision": "tracked", "state": {"lastAttemptAt": 29400015, "lastLocalHour": 490000,
                "lastLocalMinute": 15, "lastSlotStart": 15, "lastOutcome": "pushed", "attempt": "firstTry"}}]}]}"#,
    )
    .unwrap();
    let StoredConfiguration::StoredConfiguration { configuration } = storage::load(&path) else { panic!("the older file loads") };
    let state = &configuration.repositories.0[0].branches.0[0].state;
    assert_eq!(state.divergence, Divergence::NotDiverged);
    assert_eq!(state.last_success, LastSuccess::SyncedAt { instant: EpochMinutes(29_400_015) });
    let failed = std::fs::read_to_string(&path).unwrap().replace("pushed", "unreachable");
    std::fs::write(&path, failed).unwrap();
    let StoredConfiguration::StoredConfiguration { configuration } = storage::load(&path) else { panic!("legacy failure") };
    assert_eq!(configuration.repositories.0[0].branches.0[0].state.last_success, LastSuccess::NoSuccess);
}

#[test]
fn a_damaged_file_is_set_aside_not_overwritten() {
    let dir = temp("damaged");
    let path = dir.join("configuration.json");
    std::fs::write(&path, r#"{"onboarding": "onboarded", "policy": {"pushesPerHour": "eleven"}}"#).unwrap();
    assert_eq!(storage::load(&path), StoredConfiguration::NoConfiguration);
    assert!(!path.exists());
    let kept = std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).any(|e| e.file_name().to_string_lossy().contains("unreadable"));
    assert!(kept, "the damaged file is kept beside it");
}

fn wait_for(engine: &Engine, what: &str, done: impl Fn(&engine::Snapshot) -> bool) -> engine::Snapshot {
    let start = Instant::now();
    loop {
        let s = engine.snapshot();
        if done(&s) {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "timed out waiting for {what}: {:?}", s.menu);
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_engine_adds_a_repository_and_pushes_a_commit_on_sync_now() {
    let dir = temp("e2e");
    git(&dir, &["init", "--quiet", "--bare", "--initial-branch=main", "remote.git"]);
    git(&dir, &["clone", "--quiet", "remote.git", "work"]);
    let work = dir.join("work");
    git(&work, &["config", "user.email", "t@example.com"]);
    git(&work, &["config", "user.name", "T"]);
    std::fs::write(work.join("a.txt"), "a").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "first"]);
    git(&work, &["push", "--quiet", "origin", "main"]);

    let store = dir.join("configuration.json");
    let (engine, window) = Engine::start(store.clone(), || {});
    assert_eq!(window, LaunchWindow::OnboardingWindow { step: OnboardingStep::WelcomeStep });
    for _ in 0..4 {
        engine.send(engine::Command::AdvanceOnboarding);
    }
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let (tx, rx) = mpsc::channel();
    engine.send(engine::Command::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply: tx });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    // Let the scheduled first sync finish before creating the manual change.
    engine.send(engine::Command::Connectivity(Network::Online));
    wait_for(&engine, "initial automatic sync", |s| {
        s.phase(&path, &Branch("main".into())) == SyncPhase::Finished &&
            s.menu.rows.0.iter().any(|r| r.path == path && r.status == RepositoryStatus::UpToDate)
    });

    std::fs::write(work.join("b.txt"), "b").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "second"]);
    engine.send(engine::Command::SyncNow { path: path.clone(), branch: Branch("main".into()) });
    let s = wait_for(&engine, "the push", |s| s.menu.rows.0.iter().any(|r| r.path == path && r.status == RepositoryStatus::Pushed));
    assert_eq!(s.configuration.onboarding, Onboarding::Onboarded);
    let remote_head = Command::new("git").args(["-C", dir.join("remote.git").to_str().unwrap(), "rev-parse", "main"]).output().unwrap().stdout;
    let local_head = Command::new("git").args(["-C", work.to_str().unwrap(), "rev-parse", "main"]).output().unwrap().stdout;
    assert_eq!(remote_head, local_head, "the commit reached the remote");
    let success = &s.configuration.repositories.0[0].branches.0[0].state.last_success;
    assert!(matches!(success, LastSuccess::ManuallySyncedAt { .. }));
    assert_eq!(&launch(storage::load(&store)).configuration.repositories.0[0].branches.0[0].state.last_success, success);
    git(&work, &["remote", "add", "backup", "../remote.git"]);
    assert_eq!(engine.remotes(path.clone()), vec![Remote("backup".into()), Remote("origin".into())], "a tracked repository's remotes");
    assert_eq!(engine.remotes(RepositoryPath(dir.to_string_lossy().into_owned())), vec![], "no repository, no remotes");
    engine.send(engine::Command::Stop);
    assert!(matches!(storage::load(&store), StoredConfiguration::StoredConfiguration { .. }), "the configuration was saved");
}

#[test]
fn tracking_an_ignored_branch_syncs_before_the_next_command() {
    let dir = temp("track-now");
    git(&dir, &["init", "--quiet", "--bare", "--initial-branch=main", "remote.git"]);
    git(&dir, &["clone", "--quiet", "remote.git", "work"]);
    let work = dir.join("work");
    git(&work, &["config", "user.email", "t@example.com"]);
    git(&work, &["config", "user.name", "T"]);
    git(&work, &["commit", "--allow-empty", "-qm", "first"]);
    git(&work, &["push", "-q", "origin", "main"]);
    let (engine, _) = Engine::start(dir.join("configuration.json"), || {});
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let (tx, rx) = mpsc::channel();
    engine.send(engine::Command::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply: tx });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    engine.send(engine::Command::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "ignored branch", |s| s.configuration.repositories.0.first().is_some_and(|r|
        r.branches.0[0].decision == BranchDecision::LeftAlone));
    git(&work, &["commit", "--allow-empty", "-qm", "while ignored"]);
    engine.send(engine::Command::TrackBranch { path, branch });
    // The next command gives us a queue barrier without waiting for a scheduled tick.
    engine.send(engine::Command::SetDirection(Direction::PullOnly));
    let s = wait_for(&engine, "next command", |s| s.configuration.policy.direction == Direction::PullOnly);
    engine.send(engine::Command::Stop);
    assert_eq!(s.configuration.repositories.0[0].branches.0[0].decision, BranchDecision::Tracked);
    let head = |repo: &Path| {
        let out = Command::new("git").current_dir(repo).args(["rev-parse", "main"]).output().unwrap();
        assert!(out.status.success());
        out.stdout
    };
    assert_eq!(head(&dir.join("remote.git")), head(&work), "tracking should push the pending commit immediately");
}

#[test]
fn resuming_an_exhausted_branch_gives_the_failed_sync_a_fresh_budget() {
    let dir = temp("resume-retries");
    git(&dir, &["init", "-q", "--initial-branch=main"]);
    git(&dir, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "first"]);
    // A configured but nonexistent local remote makes fetch fail without network access.
    git(&dir, &["remote", "add", "origin", "./missing.git"]);
    let path = RepositoryPath(dir.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let mut repo = new_repository(path.clone(), Remote("origin".into()), branch.clone());
    let previous = &mut repo.branches.0[0];
    previous.decision = BranchDecision::LeftAlone;
    previous.state.attempt = Attempt::ThirdRetry;
    previous.state.last_outcome = SyncOutcome::Unreachable;
    previous.state.last_attempt_at = EpochMinutes(1);
    let history = previous.state.clone();
    let policy = Policy {
        pushes_per_hour: PushesPerHour::One,
        direction: Direction::PushAndPull,
        retries: Retries::Retrying { count: RetryCount::ThreeRetries, delay: RetryDelay::FiveMinutes },
    };
    let store = dir.join("configuration.json");
    storage::save(&store, &Configuration {
        onboarding: Onboarding::Onboarded,
        policy: policy.clone(),
        repositories: TrackedRepositories(vec![repo]),
    }).unwrap();
    // Capture the exact snapshot published before Git runs, even on fast local machines.
    let observer = std::sync::Arc::new(std::sync::OnceLock::<std::sync::Weak<Engine>>::new());
    let handle = observer.clone();
    let (tx, rx) = mpsc::channel();
    let (engine, _) = Engine::start(store.clone(), move || {
        let Some(engine) = handle.get().and_then(|e| e.upgrade()) else { return };
        let snapshot = engine.snapshot();
        if snapshot.syncing {
            let _ = tx.send((snapshot, storage::load(&store)));
        }
    });
    let engine = std::sync::Arc::new(engine);
    observer.set(std::sync::Arc::downgrade(&engine)).unwrap();
    engine.send(engine::Command::TrackBranch { path, branch });
    let s = wait_for(&engine, "resumed sync", |s| {
        !s.syncing && s.configuration.repositories.0[0].branches.0[0].decision == BranchDecision::Tracked
    });
    engine.send(engine::Command::Stop);
    let (running, saved) = rx.try_iter().find(|(_, saved)| {
        matches!(saved, StoredConfiguration::StoredConfiguration { configuration }
            if configuration.repositories.0[0].branches.0[0].decision == BranchDecision::Tracked)
    }).expect("a snapshot after saving the tracking decision and before Git returns");
    assert_eq!(saved, StoredConfiguration::StoredConfiguration { configuration: running.configuration.clone() });
    assert_eq!(running.configuration.repositories.0[0].branches.0[0].state, history);
    assert_eq!(running.menu.rows.0.len(), 1);
    assert_eq!(running.menu.rows.0[0].status, RepositoryStatus::Unreachable);
    let state = &s.configuration.repositories.0[0].branches.0[0].state;
    assert!(state.last_attempt_at.0 > 1);
    assert_eq!(state.last_outcome, SyncOutcome::Unreachable);
    assert_eq!(state.attempt, Attempt::FirstTry);
    assert_eq!(retries_left(state.attempt.clone(), policy.retries), RetriesLeft::Another);
}

#[cfg(unix)]
#[test]
fn one_working_folder_has_one_repository_even_through_a_symlink() {
    let dir = temp("unique-path");
    git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "remote.git"]);
    git(&dir, &["clone", "-q", "remote.git", "work"]);
    let work = dir.join("work");
    git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "first"]);
    git(&work, &["push", "-q", "origin", "main"]);
    git(&work, &["remote", "add", "backup", "../remote.git"]);
    git(&dir, &["clone", "-q", "remote.git", "another"]);
    std::os::unix::fs::symlink(&work, dir.join("alias")).unwrap();

    let path = |name: &str| RepositoryPath(dir.join(name).to_str().unwrap().to_owned());
    let store = dir.join("configuration.json");
    let (engine, _) = Engine::start(store.clone(), || {});
    let add = |name: &str, remote: &str| {
        let (tx, rx) = mpsc::channel();
        engine.send(engine::Command::AddRepository { path: path(name), remote: Remote(remote.into()), reply: tx });
        rx.recv_timeout(Duration::from_secs(30)).unwrap()
    };
    // Check both spellings before either is saved. The worker must recheck at submission.
    assert!(matches!(engine.check_repository(path("alias")), RepositoryCheck::Ready { .. }));
    assert!(matches!(engine.check_repository(path("work")), RepositoryCheck::Ready { .. }));
    assert_eq!(add("alias", "origin"), Ok(()));
    assert_eq!(add("work", "backup"), Err(RepositoryProblem::AlreadyTracked));
    wait_for(&engine, "the saved repository", |s| !s.configuration.repositories.0.is_empty());
    for name in ["work", "alias", "work/.", "another/../work"] {
        assert_eq!(engine.check_repository(path(name)),
            RepositoryCheck::Problem { problem: RepositoryProblem::AlreadyTracked });
    }
    assert_eq!(add("another", "origin"), Ok(()));
    engine.send(engine::Command::Stop);
    let StoredConfiguration::StoredConfiguration { configuration } = storage::load(&store) else { panic!("missing configuration") };
    let entries = &configuration.repositories.0;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].repository.remote, Remote("origin".into()));
    assert_eq!(entries[1].repository.path, path("another"));
}

#[test]
fn duplicate_offline_clicks_wait_without_attempting_then_resume_once() {
    let dir = temp("network");
    git(&dir, &["init", "--quiet", "--initial-branch=main"]);
    git(&dir, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "--quiet", "--allow-empty", "-m", "initial"]);
    git(&dir, &["remote", "add", "origin", "missing.git"]);
    let path = RepositoryPath(dir.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    let (tx, rx) = mpsc::channel();
    engine.send(engine::Command::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply: tx });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    let initial = wait_for(&engine, "first attempt", |s| !s.syncing && !s.menu.rows.0.is_empty());
    engine.send(engine::Command::Connectivity(Network::Offline));
    for _ in 0..5 {
        engine.send(engine::Command::SyncNow { path: path.clone(), branch: branch.clone() });
    }
    let waiting = wait_for(&engine, "offline request", |s| !s.syncing && s.phase(&path, &branch) == SyncPhase::WaitingForNetwork);
    assert_eq!(waiting.configuration, initial.configuration);
    let saved = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(saved()["repositories"][0]["branches"][0]["syncMemory"], "pendingManual");
    engine.send(engine::Command::Stop);
    drop(engine);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    engine.send(engine::Command::Connectivity(Network::Online));
    let done = wait_for(&engine, "reconnected", |s| !s.syncing && s.phase(&path, &branch) == SyncPhase::Finished);
    assert_eq!(done.configuration.repositories.0[0].branches.0[0].state.last_outcome, SyncOutcome::Unreachable);
    assert_eq!(saved()["repositories"][0]["branches"][0]["syncMemory"], "ready");
    engine.send(engine::Command::Stop);
}

#[test]
fn missing_remote_requires_confirmation_across_restarts_and_retracking() {
    use engine::Command as Action;
    let dir = temp("missing-branch");
    git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "remote.git"]);
    git(&dir, &["clone", "-q", "remote.git", "work"]);
    let work = dir.join("work");
    git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "first"]);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let file = dir.join("configuration.json");
    let start = || {
        let (engine, _) = Engine::start(file.clone(), || {});
        engine.send(Action::Connectivity(Network::Online));
        engine
    };
    let exists = || Command::new("git").current_dir(dir.join("remote.git"))
        .args(["show-ref", "--verify", "--quiet", "refs/heads/main"]).status().unwrap().success();
    let sync = || Action::SyncNow { path: path.clone(), branch: branch.clone() };
    let recreate = || Action::RecreateBranch { path: path.clone(), branch: branch.clone() };
    let engine = start();
    let (tx, rx) = mpsc::channel();
    engine.send(Action::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply: tx });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    wait_for(&engine, "first creation", |s| s.phase(&path, &branch) == SyncPhase::Finished);
    assert!(exists());
    git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    engine.send(sync());
    wait_for(&engine, "pause", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    engine.send(Action::Stop);
    let engine = start();
    assert_eq!(engine.snapshot().phase(&path, &branch), SyncPhase::MissingWritable);
    engine.send(sync());
    engine.send(Action::Connectivity(Network::Offline));
    engine.send(Action::Connectivity(Network::Online));
    engine.send(Action::SetDirection(Direction::PullOnly));
    wait_for(&engine, "read only", |s| s.phase(&path, &branch) == SyncPhase::MissingReadOnly);
    engine.send(recreate());
    engine.send(Action::SetDirection(Direction::PushOnly));
    wait_for(&engine, "writable", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    assert!(!exists());
    engine.send(Action::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "stop", |s| s.configuration.repositories.0[0].branches.0[0].decision == BranchDecision::LeftAlone);
    let stopped = engine.snapshot();
    assert!(matches!(stopped.menu.state, dispatch::MenuState::SomeRepositories { .. }));
    assert!(stopped.menu.rows.0.is_empty() && stopped.menu.new_branches.0.is_empty());
    engine.send(Action::UndoStop { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "restore paused branch", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    engine.send(sync());
    engine.send(Action::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "stop again", |s| s.configuration.repositories.0[0].branches.0[0].decision == BranchDecision::LeftAlone);
    assert!(!exists());
    engine.send(Action::TrackBranch { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "recheck", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    assert!(!exists());
    engine.send(recreate());
    wait_for(&engine, "explicit recreation", |s| s.phase(&path, &branch) == SyncPhase::Finished);
    assert!(exists());
    git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    engine.send(sync());
    wait_for(&engine, "approval used once", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    assert!(!exists());
    // Restore the exact tip externally, without updating the local tracking ref.
    let tip = Command::new("git").current_dir(&work).args(["rev-parse", "HEAD"]).output().unwrap();
    let oid = String::from_utf8(tip.stdout).unwrap();
    git(&dir.join("remote.git"), &["update-ref", "refs/heads/main", oid.trim()]);
    engine.send(Action::Connectivity(Network::Offline));
    engine.send(Action::Connectivity(Network::Online));
    let restored = wait_for(&engine, "external restoration", |s| s.phase(&path, &branch) == SyncPhase::Finished);
    assert_eq!(restored.configuration.repositories.0[0].branches.0[0].state.last_outcome, SyncOutcome::UpToDate);
    git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    engine.send(sync());
    wait_for(&engine, "new deletion needs consent", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    assert!(!exists());
    engine.send(Action::Stop);
}

#[test]
fn damaged_settings_are_preserved_byte_for_byte_without_collisions() {
    let dir = temp("preserve-damaged");
    let path = dir.join("configuration.json");
    for bytes in [b"\xffinvalid".as_slice(), b"{first", b"{second"] {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(storage::load(&path), StoredConfiguration::NoConfiguration);
        assert!(!path.exists());
    }
    let copies: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| std::fs::read(e.unwrap().path()).unwrap()).collect();
    for bytes in [b"\xffinvalid".as_slice(), b"{first", b"{second"] {
        assert!(copies.iter().any(|copy| copy == bytes));
    }
}

#[test]
fn malformed_remote_history_never_grants_first_push_permission() {
    let path = temp("invalid-history").join("configuration.json");
    let mut c = launch(StoredConfiguration::NoConfiguration).configuration;
    c.repositories.0.push(new_repository(RepositoryPath("/example".into()), Remote("origin".into()), Branch("main".into())));
    storage::save(&path, &c).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["repositories"][0]["branches"][0]["remoteHistory"] = false.into();
    std::fs::write(&path, json.to_string()).unwrap();
    assert_eq!(storage::load(&path), StoredConfiguration::NoConfiguration);
}

#[cfg(unix)]
#[test]
fn unreadable_settings_block_writes_until_retry_reads_the_original() {
    use std::os::unix::fs::PermissionsExt;
    let path = temp("access").join("configuration.json");
    let mut config = launch(StoredConfiguration::NoConfiguration).configuration;
    config.onboarding = Onboarding::Onboarded;
    config.policy.direction = Direction::PullOnly;
    storage::save(&path, &config).unwrap();
    let original = std::fs::read(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        // A privileged test process can still read mode 000.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        return;
    }
    let (tx, rx) = mpsc::channel();
    let (engine, _) = Engine::start(path.clone(), move || { let _ = tx.send(()); });
    assert_eq!(engine.snapshot().startup_notice, StartupNotice::SettingsUnavailable);
    engine.send(engine::Command::SetDirection(Direction::PushOnly));
    engine.send(engine::Command::Connectivity(Network::Online));
    engine.send(engine::Command::RetryConfiguration);
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(engine.snapshot().startup_notice, StartupNotice::SettingsUnavailable);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    engine.send(engine::Command::RetryConfiguration);
    let restored = wait_for(&engine, "restored access", |s| s.startup_notice == StartupNotice::NoStartupNotice);
    assert_eq!(restored.configuration, config);
    engine.send(engine::Command::Stop);
}

#[test]
fn an_interrupted_first_save_is_preserved_without_loading_it() {
    let dir = temp("orphan");
    let path = dir.join("configuration.json");
    let bytes = b"uncommitted";
    std::fs::write(path.with_extension("json.tmp"), bytes).unwrap();
    let (engine, window) = Engine::start(path, || {});
    assert_eq!(window, LaunchWindow::OnboardingWindow { step: OnboardingStep::WelcomeStep });
    assert_eq!(engine.snapshot().startup_notice, StartupNotice::NoStartupNotice);
    engine.send(engine::Command::Stop);
    assert!(std::fs::read_dir(dir).unwrap().filter_map(Result::ok).any(|f|
        f.file_name().to_string_lossy().contains("unreadable") && std::fs::read(f.path()).unwrap() == bytes));
}

#[test]
fn returning_to_origin_creates_a_third_period_across_restart() {
    use engine::Command as Action;
    let dir = temp("periods");
    for name in ["origin.git", "upstream.git"] {
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", name]);
    }
    git(&dir, &["clone", "-q", "origin.git", "work"]);
    let work = dir.join("work");
    git(&work, &["remote", "add", "upstream", "../upstream.git"]);
    git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "first"]);
    git(&work, &["worktree", "add", "-q", "-b", "feature", "../feature"]);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let file = dir.join("configuration.json");
    let start = || {
        let (engine, _) = Engine::start(file.clone(), || {});
        engine.send(Action::Connectivity(Network::Online));
        engine
    };
    let change = |engine: &Engine, name: &str| {
        let (reply, rx) = mpsc::channel();
        engine.send(Action::ChangeRemote { edit: None, path: path.clone(), branch: Branch("main".into()), remote: Remote(name.into()), reply });
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    };
    let read = || {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        v["repositories"][0]["branches"][0].clone()
    };
    let engine = start();
    let (reply, rx) = mpsc::channel();
    engine.send(Action::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    wait_for(&engine, "initial push", |s| s.phase(&path, &Branch("main".into())) == SyncPhase::Finished);
    let feature = Branch("feature".into());
    engine.send(Action::TrackBranch { path: path.clone(), branch: feature.clone() });
    wait_for(&engine, "second branch push", |s| s.phase(&path, &feature) == SyncPhase::Finished);
    let sibling = || {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        v["repositories"][0]["branches"].as_array().unwrap().iter()
            .find(|b| b["branch"] == "feature").unwrap().clone()
    };
    let first_feature = sibling();
    assert_eq!(first_feature["destination"], "origin");
    let initial = read()["state"].clone();
    // Refuse the write after Git has validated the new remote.
    let blocked = file.with_extension("json.tmp");
    let before = engine.snapshot();
    let saved = read();
    std::fs::create_dir(&blocked).unwrap();
    let (reply, rx) = mpsc::channel();
    engine.send(Action::ChangeRemote { edit: None, path: path.clone(), branch: Branch("main".into()), remote: Remote("upstream".into()), reply });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Err(engine::RemoteChangeFailure::WriteFailed));
    assert_eq!(engine.snapshot().destinations, before.destinations);
    assert_eq!(engine.snapshot().routes, before.routes);
    assert_eq!(engine.snapshot().notification_periods, before.notification_periods);
    assert_eq!(read(), saved);
    assert!(!dir.join("upstream.git/refs/heads/main").exists());
    std::fs::remove_dir(&blocked).unwrap();
    change(&engine, "origin");
    assert_eq!(read()["state"], initial);
    change(&engine, "upstream");
    change(&engine, "upstream");
    assert_eq!(sibling(), first_feature);
    let second = read();
    assert_eq!(second["destination"], "upstream");
    assert_eq!(second["closedPeriods"][0]["state"], initial);
    assert_eq!(second["state"]["lastOutcome"], "pushed");
    engine.send(Action::Stop);
    let engine = start();
    assert_eq!(engine.snapshot().destinations.get(&(path.clone(), Branch("main".into()))), Some(&Remote("upstream".into())));
    let exists = |remote: &str, name: &str| Command::new("git").current_dir(dir.join(remote))
        .args(["show-ref", "--verify", "--quiet", name]).status().unwrap().success();
    assert!(exists("origin.git", "refs/heads/feature"));
    assert!(!exists("upstream.git", "refs/heads/feature"));
    assert!(exists("upstream.git", "refs/heads/main"));
    change(&engine, "origin");
    change(&engine, "origin");
    let third = read();
    let closed = third["closedPeriods"].as_array().unwrap();
    assert_eq!(closed.len(), 2);
    assert_eq!(closed[0]["push"]["remote"], "origin");
    assert_eq!(closed[0]["state"], initial);
    assert_eq!(closed[1]["pull"]["remote"], "upstream");
    assert_eq!(closed[1]["state"], second["state"]);
    assert_eq!(third["state"]["lastOutcome"], "upToDate");
    engine.send(Action::Stop);
}

fn rev(dir: &Path, name: &str) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(["rev-parse", "--verify", name]).output().unwrap();
    out.status.success().then(|| String::from_utf8(out.stdout).unwrap().trim().into())
}

fn routed_repo(name: &str) -> (PathBuf, PathBuf) {
    let dir = temp(name);
    for remote in ["origin.git", "source.git"] {
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", remote]);
    }
    git(&dir, &["clone", "-q", "origin.git", "work"]);
    let work = dir.join("work");
    git(&work, &["config", "user.name", "Test"]);
    git(&work, &["config", "user.email", "t@example.com"]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "base"]);
    git(&work, &["remote", "add", "upstream", "../source.git"]);
    (dir, work)
}

fn start_route(dir: &Path, work: &Path) -> Engine {
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    engine.send(engine::Command::Connectivity(Network::Online));
    let (reply, result) = mpsc::channel();
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    engine.send(engine::Command::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply });
    assert_eq!(result.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    wait_for(&engine, "first routed sync", |s| s.phase(&path, &Branch("main".into())) == SyncPhase::Finished);
    engine
}

#[test]
fn routed_renamed_upstream_uses_the_remote_ref() {
    let (dir, work) = routed_repo("rename");
    git(&work, &["push", "-qu", "origin", "main:trunk"]);
    git(&work, &["commit", "--allow-empty", "-qm", "local"]);
    let engine = start_route(&dir, &work);
    assert_eq!(rev(&dir.join("origin.git"), "refs/heads/trunk"), rev(&work, "HEAD"));
    assert_eq!(rev(&dir.join("origin.git"), "refs/heads/main"), None);
    engine.send(engine::Command::Stop);
}

#[test]
fn routed_split_pulls_then_publishes_and_stops_on_independent_tips() {
    let (dir, work) = routed_repo("split");
    git(&work, &["push", "-qu", "upstream", "main:trunk"]);
    git(&work, &["push", "-q", "origin", "main:release"]);
    git(&work, &["config", "branch.main.pushRemote", "origin"]);
    git(&work, &["config", "remote.origin.push", "refs/heads/main:refs/heads/release"]);
    git(&work, &["switch", "-qc", "source"]);
    git(&work, &["commit", "--allow-empty", "-qm", "incoming"]);
    git(&work, &["push", "-q", "upstream", "HEAD:trunk"]);
    git(&work, &["switch", "-q", "main"]);
    let engine = start_route(&dir, &work);
    assert_eq!(rev(&work, "HEAD"), rev(&work, "source"));
    engine.send(engine::Command::Stop);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    engine.send(engine::Command::Connectivity(Network::Online));
    let sync = || engine.send(engine::Command::SyncNow { path: path.clone(), branch: branch.clone() });
    sync();
    let published = rev(&work, "HEAD");
    wait_for(&engine, "publish", |_| rev(&dir.join("origin.git"), "release") == published);
    git(&work, &["commit", "--allow-empty", "-qm", "fork"]);
    git(&work, &["push", "-q", "origin", "HEAD:release"]);
    let fork = rev(&work, "HEAD");
    git(&work, &["switch", "-q", "source"]);
    git(&work, &["commit", "--allow-empty", "-qm", "upstream"]);
    git(&work, &["push", "-q", "upstream", "HEAD:trunk"]);
    git(&work, &["switch", "-q", "main"]);
    sync();
    wait_for(&engine, "review", |s| s.menu.rows.0.iter().any(|r| r.status == RepositoryStatus::NeedsPush));
    assert_eq!(rev(&work, "HEAD"), fork);
    assert_eq!(rev(&dir.join("origin.git"), "release"), fork);
    assert_eq!(rev(&dir.join("origin.git"), "main"), None);
    assert_eq!(rev(&dir.join("source.git"), "trunk"), rev(&work, "source"));
    let key = (path.clone(), branch.clone());
    assert!(engine.snapshot().reviews.contains(&key));
    engine.send(engine::Command::Stop);

    // Even after a person reconciles the tips, automatic work cannot lift review.
    git(&work, &["merge", "--no-edit", "source"]);
    git(&work, &["push", "-q", "upstream", "HEAD:trunk"]);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    assert!(engine.snapshot().reviews.contains(&key));
    engine.send(engine::Command::Connectivity(Network::Online));
    let (reply, result) = mpsc::channel();
    engine.send(engine::Command::ChangeRemote { edit: None, path: path.clone(), branch: branch.clone(), remote: Remote("origin".into()), reply });
    assert_eq!(result.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    assert!(engine.snapshot().reviews.contains(&key));
    assert_eq!(rev(&dir.join("origin.git"), "release"), fork);
    engine.send(engine::Command::SyncNow { path, branch });
    wait_for(&engine, "reviewed sync", |s| !s.reviews.contains(&key));
    assert_eq!(rev(&dir.join("origin.git"), "release"), rev(&work, "HEAD"));
    engine.send(engine::Command::Stop);
}

#[test]
fn editing_one_side_then_joining_persists_the_selected_remotes() {
    let (dir, work) = routed_repo("edit-route");
    git(&work, &["push", "-qu", "origin", "main"]);
    git(&work, &["push", "-q", "upstream", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let key = (path.clone(), branch.clone());
    let edit = |side, name: &str| {
        let (reply, result) = mpsc::channel();
        engine.send(engine::Command::ChangeRemote {
            path: path.clone(), branch: branch.clone(), remote: Remote(name.into()), edit: Some(side), reply
        });
        result.recv_timeout(Duration::from_secs(30)).unwrap()
    };
    let check = |e: &Engine, source: &str, target: &str| {
        let snap = e.snapshot();
        let route = &snap.routes[&key];
        assert_eq!(route.pull.remote.0, source);
        assert_eq!(route.push.remote.0, target);
        assert_eq!(snap.destinations[&key], route.push.remote);
    };
    use dispatch::RouteEdit::*;
    edit(EditPull, "upstream").unwrap();
    check(&engine, "upstream", "origin");
    assert!(edit(EditPush, "absent").is_err());
    check(&engine, "upstream", "origin");
    edit(EditBoth, "origin").unwrap();
    check(&engine, "origin", "origin");
    edit(EditPush, "upstream").unwrap();
    check(&engine, "origin", "upstream");
    engine.send(engine::Command::Stop);
    let (restored, _) = Engine::start(dir.join("config.json"), || {});
    check(&restored, "origin", "upstream");
    restored.send(engine::Command::Stop);
}

#[test]
fn routed_add_refuses_a_changed_preview() {
    let (dir, work) = routed_repo("stale");
    git(&work, &["push", "-qu", "origin", "main:trunk"]);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let route = engine.configured_route(&path, &branch).unwrap();
    git(&work, &["config", "branch.main.merge", "refs/heads/other"]);
    let (reply, result) = mpsc::channel();
    engine.send(engine::Command::AddReviewed { path, branch, route: Some(route), remote: Remote("origin".into()), reply });
    assert_eq!(result.recv_timeout(Duration::from_secs(30)).unwrap(), Err(RepositoryProblem::UnknownRemote));
    assert!(engine.snapshot().configuration.repositories.0.is_empty());
    assert_eq!(rev(&dir.join("origin.git"), "other"), None);
    engine.send(engine::Command::Stop);
}

#[test]
fn draft_inventory_rechecks_before_saving_all_decisions() {
    let (dir, work) = routed_repo("draft-inventory");
    git(&work, &["push", "-qu", "origin", "main"]);
    git(&work, &["branch", "topic"]);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    let path = RepositoryPath(work.display().to_string());
    let submit = |setup| {
        let (reply, answer) = mpsc::channel();
        engine.send(engine::Command::AddSelection { setup, page: SetupPage::SummaryPage, reply });
        answer.recv_timeout(Duration::from_secs(10)).unwrap()
    };
    let setup = engine.preview(path.clone()).unwrap();
    assert_eq!(setup.draft().rows.0.len(), 2);
    git(&work, &["branch", "later"]);
    assert!(submit(setup).is_err());
    assert!(engine.snapshot().configuration.repositories.0.is_empty());
    let reviewed = engine.preview(path.clone()).unwrap();
    git(&work, &["remote", "set-url", "--push", "origin", "../other.git"]);
    assert!(matches!(submit(reviewed), Err(engine::SetupFailure::Changed)));
    assert!(engine.snapshot().configuration.repositories.0.is_empty());
    git(&work, &["config", "--unset", "remote.origin.pushurl"]);
    submit(engine.preview(path).unwrap()).unwrap();
    let snapshot = wait_for(&engine, "saved choices", |s| !s.configuration.repositories.0.is_empty());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("config.json")).unwrap()).unwrap();
    let approvals = &saved["repositories"][0]["approvedAddresses"];
    assert!(approvals["origin"]["key"].is_string());
    assert!(approvals.get("upstream").is_none());
    let rows = &snapshot.configuration.repositories.0[0].branches.0;
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(row.decision, if row.branch.0 == "main" { BranchDecision::Tracked } else { BranchDecision::LeftAlone });
    }
    engine.send(engine::Command::Stop);
}

#[test]
fn stale_failure_click_ignores_deletion_before_the_next_menu_refresh() {
    let (dir, work) = routed_repo("stale-click");
    git(&work, &["push", "-qu", "origin", "main"]);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    for _ in 0..4 { engine.send(engine::Command::AdvanceOnboarding); }
    let path = RepositoryPath(work.display().to_string());
    let branch = Branch("main".into());
    let (reply, answer) = mpsc::channel();
    engine.send(engine::Command::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply });
    answer.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let snapshot = wait_for(&engine, "tracked main", |s| !s.menu.rows.0.is_empty());
    let git_impl = dispatch_agent::new_git_impl();
    let id = &snapshot.notification_periods[&(path.clone(), branch.clone())];
    let click = || snapshot.failure_click(&path, &branch, git_impl.missing_local_branch(&path, &branch), Some(id));
    assert_eq!(snapshot.failure_click(&path, &branch, false, None), FailureClick::IgnoreClick);
    assert!(matches!(click(), FailureClick::OpenLiveBranch { .. }));
    assert_eq!(snapshot.failure_click(&path, &Branch("other".into()), false, Some(id)), FailureClick::IgnoreClick);
    git(&work, &["checkout", "-qb", "another"]);
    git(&work, &["branch", "-D", "main"]);
    assert_eq!(click(), FailureClick::IgnoreClick);

    // Observe deletion, recreate the same name at the same commit and track again.
    let scan = || {
        engine.send(engine::Command::Connectivity(Network::Offline));
        engine.send(engine::Command::Connectivity(Network::Online));
    };
    scan();
    wait_for(&engine, "observed deletion", |s| !s.notification_periods.contains_key(&(path.clone(), branch.clone())));
    git(&work, &["checkout", "-qb", "main"]);
    scan();
    wait_for(&engine, "rediscovery", |s| s.menu.new_branches.0.iter().any(|r| r.path == path && r.branch == branch));
    engine.send(engine::Command::TrackBranch { path: path.clone(), branch: branch.clone() });
    let live = wait_for(&engine, "tracked again", |s| s.notification_periods.contains_key(&(path.clone(), branch.clone())) && !s.syncing);
    let new_id = &live.notification_periods[&(path.clone(), branch.clone())];
    assert_ne!(id, new_id);
    assert_eq!(live.failure_click(&path, &branch, false, Some(id)), FailureClick::IgnoreClick);
    assert!(matches!(live.failure_click(&path, &branch, false, Some(new_id)), FailureClick::OpenLiveBranch { .. }));
    engine.send(engine::Command::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
    let stopped = wait_for(&engine, "explicitly stopped", |s| s.configuration.repositories.0[0].branches.0.iter()
        .any(|b| b.branch == branch && b.decision == BranchDecision::LeftAlone));
    assert_eq!(stopped.failure_click(&path, &branch, false, Some(new_id)), FailureClick::BranchNoLongerTracked);
    assert_eq!(stopped.failure_click(&path, &branch, false, None), FailureClick::IgnoreClick);
    engine.send(engine::Command::Stop);
}

#[test]
fn missing_remote_checks_only_on_reconnect_or_a_new_slot() {
    use Network::*;
    let at = |minute| clock::now_at(Local.with_ymd_and_hms(2026, 12, 20, 10, minute, 0).unwrap());
    let check = |network, previous, minute| restoration_check(network, previous, PushesPerHour::Four, at(13), at(minute));
    assert_eq!(check(Online, Online, 14), SyncPlan::StandBy);
    assert_eq!(check(Offline, Online, 15), SyncPlan::StandBy);
    assert_eq!(check(Online, Online, 15), SyncPlan::Starting { decision: Decision::Sync });
    assert_eq!(check(Online, Offline, 14), SyncPlan::Starting { decision: Decision::Sync });
}

#[test]
fn restored_newer_remote_follows_direction() {
    for (direction, conflict) in [
        (Direction::PushOnly, false), (Direction::PullOnly, false),
        (Direction::PushAndPull, false), (Direction::PushAndPull, true),
    ] {
        use engine::Command as Action;
        let (dir, engine, path, branch) = missing_with_peer(&format!("restore-{direction:?}-{conflict}"), &direction);
        let work = dir.join("work");
        let peer = dir.join("peer");
        std::fs::write(peer.join("notes"), "remote").unwrap();
        git(&peer, &["add", "notes"]);
        if conflict { std::fs::write(work.join("notes"), "local").unwrap(); }
        git(&peer, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "restored"]);
        git(&peer, &["push", "-q", "../remote.git", "HEAD:refs/heads/main"]);
        let tip = |repo: &Path| Command::new("git").current_dir(repo).args(["rev-parse", "HEAD"]).output().unwrap().stdout;
        let base = tip(&work);
        let restored = tip(&peer);
        assert_ne!(base, restored);
        engine.send(Action::Connectivity(Network::Offline));
        engine.send(Action::Connectivity(Network::Online));
        let state = wait_for(&engine, "newer remote restored", |s| s.phase(&path, &branch) == SyncPhase::Finished);
        let push_only = direction == Direction::PushOnly;
        assert_eq!(state.configuration.repositories.0[0].branches.0[0].state.last_outcome,
            if push_only { SyncOutcome::NeedsPull } else if conflict { SyncOutcome::Blocked } else { SyncOutcome::FastForwarded });
        assert_eq!(tip(&work), if push_only || conflict { base } else { restored.clone() });
        assert_eq!(tip(&dir.join("remote.git")), restored);
        if push_only {
            assert!(!work.join("notes").exists());
        } else {
            assert_eq!(std::fs::read_to_string(work.join("notes")).unwrap(), if conflict { "local" } else { "remote" });
        }
        engine.send(Action::Stop);
    }
}

fn missing_with_peer(name: &str, direction: &Direction) -> (PathBuf, Engine, RepositoryPath, Branch) {
    use engine::Command as Action;
    let dir = temp(name);
    git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "remote.git"]);
    git(&dir, &["clone", "-q", "remote.git", "work"]);
    let work = dir.join("work");
    git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "first"]);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let file = dir.join("configuration.json");
    let (engine, _) = Engine::start(file, || {});
    engine.send(Action::Connectivity(Network::Online));
    let (tx, rx) = mpsc::channel();
    engine.send(Action::AddRepository { path: path.clone(), remote: Remote("origin".into()), reply: tx });
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), Ok(()));
    wait_for(&engine, "first creation", |s| s.phase(&path, &branch) == SyncPhase::Finished);
    git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "pause", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    engine.send(Action::SetDirection(direction.clone()));
    git(&dir, &["clone", "-q", "work", "peer"]);
    (dir, engine, path, branch)
}

#[test]
fn restored_divergent_remote_preserves_both_tips_until_resolved() {
    use engine::Command as Action;
    for direction in [Direction::PushAndPull, Direction::PushOnly, Direction::PullOnly] {
        let (dir, engine, path, branch) = missing_with_peer(&format!("diverged-{direction:?}"), &direction);
        let work = dir.join("work");
        let peer = dir.join("peer");
        let remote = dir.join("remote.git");
        for (repo, count, label) in [(&work, 2, "local"), (&peer, 3, "peer")] {
            for _ in 0..count {
                git(repo, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", label]);
            }
        }
        git(&peer, &["push", "-q", "../remote.git", "HEAD:refs/heads/main"]);
        let tip = |repo: &Path| {
            let out = Command::new("git").current_dir(repo).args(["rev-parse", "HEAD"]).output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        let (local, published) = (tip(&work), tip(&remote));
        engine.send(Action::Connectivity(Network::Offline));
        engine.send(Action::Connectivity(Network::Online));
        let snapshot = wait_for(&engine, "restored divergence", |s| s.phase(&path, &branch) == SyncPhase::Finished);
        let row = &snapshot.menu.rows.0[0];
        assert_eq!(row.status, RepositoryStatus::Diverged);
        assert_eq!(row.divergence, Divergence::DivergedBy { ahead: CommitCount(2), behind: CommitCount(3) });
        assert_eq!(row.fix, Fix::OpenTerminal);
        assert_eq!(tip(&work), local);
        assert_eq!(tip(&remote), published);

        git(&work, &["fetch", "-q", "origin", "main"]);
        git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "merge", "-q", "--no-edit", "FETCH_HEAD"]);
        git(&work, &["push", "-q", "origin", "main"]);
        engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });
        wait_for(&engine, "resolved divergence", |s| s.menu.rows.0[0].status == RepositoryStatus::UpToDate);
        engine.send(Action::Stop);
    }
}

#[test]
fn restored_older_remote_follows_direction_and_requires_consent_on_redeletion() {
    use engine::Command as Action;
    for direction in [Direction::PushOnly, Direction::PushAndPull, Direction::PullOnly] {
        let (dir, engine, path, branch) = missing_with_peer(&format!("older-{direction:?}"), &direction);
        let work = dir.join("work");
        let remote = dir.join("remote.git");
        let tip = |repo: &Path| {
            let out = Command::new("git").current_dir(repo).args(["rev-parse", "HEAD"]).output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        let original = tip(&work);
        for _ in 0..2 {
            git(&work, &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "--allow-empty", "-qm", "local"]);
        }
        let local = tip(&work);
        assert_ne!(original, local);
        git(&dir.join("peer"), &["push", "-q", "../remote.git", "HEAD:refs/heads/main"]);
        assert_eq!(tip(&remote), original);
        engine.send(Action::Connectivity(Network::Offline));
        engine.send(Action::Connectivity(Network::Online));
        let snapshot = wait_for(&engine, "older remote restored", |s| s.phase(&path, &branch) == SyncPhase::Finished);
        let read_only = direction == Direction::PullOnly;
        let expected = if read_only { SyncOutcome::NeedsPush } else { SyncOutcome::Pushed };
        assert_eq!(snapshot.configuration.repositories.0[0].branches.0[0].state.last_outcome, expected);
        assert_eq!(tip(&work), local);
        assert_eq!(tip(&remote), if read_only { original } else { local });
        git(&remote, &["update-ref", "-d", "refs/heads/main"]);
        engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });
        let paused = if read_only { SyncPhase::MissingReadOnly } else { SyncPhase::MissingWritable };
        wait_for(&engine, "second deletion", |s| s.phase(&path, &branch) == paused);
        assert!(!Command::new("git").current_dir(&remote).args(["show-ref", "--verify", "--quiet", "refs/heads/main"]).status().unwrap().success());
        engine.send(Action::Stop);
    }
}

#[test]
fn inconclusive_remote_check_blocks_recreation_until_verified_absent() {
    use engine::Command as Action;
    let (dir, engine, path, branch) = missing_with_peer("unknown-remote", &Direction::PushAndPull);
    let remote = dir.join("remote.git");
    let hidden = dir.join("unavailable.git");
    let reconnect = || {
        engine.send(Action::Connectivity(Network::Offline));
        engine.send(Action::Connectivity(Network::Online));
    };
    std::fs::rename(&remote, &hidden).unwrap();
    reconnect();
    wait_for(&engine, "unconfirmed remote", |s| s.phase(&path, &branch) == SyncPhase::VerificationWarning);
    std::fs::rename(&hidden, &remote).unwrap();
    engine.send(Action::RecreateBranch { path: path.clone(), branch: branch.clone() });
    reconnect();
    wait_for(&engine, "confirmed absence", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    assert!(Command::new("git").current_dir(&remote).args(["show-ref", "--quiet", "--verify", "refs/heads/main"])
        .status().unwrap().code() == Some(1));
    engine.send(Action::Stop);
}

#[test]
fn restored_split_requires_proven_independent_histories_for_review() {
    use engine::Command as Action;
    let (dir, work) = routed_repo("restored-split");
    git(&work, &["push", "-qu", "upstream", "main:trunk"]);
    git(&work, &["push", "-q", "origin", "main:release"]);
    git(&work, &["config", "branch.main.pushRemote", "origin"]);
    git(&work, &["config", "remote.origin.push", "refs/heads/main:refs/heads/release"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let key = (path.clone(), branch.clone());
    let reconnect = || {
        engine.send(Action::Connectivity(Network::Offline));
        engine.send(Action::Connectivity(Network::Online));
    };
    let origin = dir.join("origin.git");
    git(&origin, &["update-ref", "-d", "refs/heads/release"]);
    engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });
    wait_for(&engine, "missing target", |s| s.phase(&path, &branch) == SyncPhase::MissingWritable);
    let base = rev(&work, "main");
    git(&work, &["switch", "-qc", "target"]);
    git(&work, &["commit", "--allow-empty", "-qm", "target"]);
    git(&work, &["push", "-q", "origin", "HEAD:release"]);
    git(&work, &["switch", "-q", "main"]);
    reconnect();
    let observed = wait_for(&engine, "unequal compatible tips", |s| s.phase(&path, &branch) == SyncPhase::VerificationWarning);
    assert!(!observed.reviews.contains(&key));
    git(&work, &["switch", "-qc", "source"]);
    git(&work, &["commit", "--allow-empty", "-qm", "source"]);
    git(&work, &["push", "-q", "upstream", "HEAD:trunk"]);
    git(&work, &["switch", "-q", "main"]);
    reconnect();
    wait_for(&engine, "confirmed independent remotes", |s| s.reviews.contains(&key));
    assert_eq!(rev(&work, "main"), base);
    assert_eq!(rev(&origin, "release"), rev(&work, "target"));
    assert_eq!(rev(&dir.join("source.git"), "trunk"), rev(&work, "source"));
    engine.send(Action::Stop);
}

#[test]
fn access_pause_clears_after_a_successful_remote_recheck() {
    let (dir, work) = routed_repo("access-recovery");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let request = || engine.send(engine::Command::SyncNow { path: path.clone(), branch: branch.clone() });
    let before = engine.snapshot().configuration.repositories.0[0].branches.0[0].state.clone();
    let refusal = dir.join("deny.sh");
    std::fs::write(&refusal, "echo 'fatal: Authentication failed for local-test' >&2\nexit 1\n").unwrap();
    git(&work, &["config", "remote.origin.uploadpack", &format!("sh '{}'", refusal.display())]);
    request();
    let paused = wait_for(&engine, "authentication failure", |s| !s.syncing && !s.access.is_empty());
    assert_eq!(paused.access[0].cause, AccessCause::FailedAuthentication);
    assert_eq!(paused.access[0].affected.0[0].branch, branch);
    assert_eq!(paused.configuration.repositories.0[0].branches.0[0].state, before);
    assert_eq!(paused.menu.state, MenuState::SomeRepositories { tone: Tone::NeedsYou });
    std::fs::write(&refusal, "echo 'fatal: unable to get password from user' >&2\nexit 1\n").unwrap();
    request();
    let missing = wait_for(&engine, "missing credentials", |s| !s.syncing &&
        s.access.iter().any(|a| a.cause == AccessCause::MissingCredentials));
    assert_eq!(missing.configuration.repositories.0[0].branches.0[0].state, before);
    git(&work, &["config", "--unset", "remote.origin.uploadpack"]);
    request();
    wait_for(&engine, "access restored", |s| !s.syncing && s.access.is_empty() && s.phase(&path, &branch) == SyncPhase::Finished);
    engine.send(engine::Command::Stop);
}

#[test]
fn access_pause_on_write_preserves_commit_and_resumes_via_normal_preflight() {
    let (dir, work) = routed_repo("access-write");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let request = || engine.send(engine::Command::SyncNow { path: path.clone(), branch: branch.clone() });
    git(&work, &["commit", "-q", "--allow-empty", "-m", "waiting for write access"]);
    let before = rev(&dir.join("origin.git"), "refs/heads/main");
    let refusal = dir.join("deny-write.sh");
    std::fs::write(&refusal, "echo 'remote: Write access to repository not granted.' >&2\nexit 1\n").unwrap();
    git(&work, &["config", "remote.origin.receivepack", &format!("sh '{}'", refusal.display())]);
    request();
    let paused = wait_for(&engine, "write access denied", |s| !s.syncing && !s.access.is_empty());
    assert_eq!(paused.access[0].cause, AccessCause::DeniedRemote);
    assert_eq!(rev(&dir.join("origin.git"), "refs/heads/main"), before);
    git(&work, &["config", "--unset", "remote.origin.receivepack"]);
    request();
    wait_for(&engine, "write restored", |s| !s.syncing && s.access.is_empty() && s.phase(&path, &branch) == SyncPhase::Finished);
    assert_eq!(rev(&dir.join("origin.git"), "refs/heads/main"), rev(&work, "HEAD"));
    engine.send(engine::Command::Stop);
}

#[test]
fn manual_transfer_pulls_only_fast_forward_and_pushes_only_to_existing_destination() {
    use engine::{Command as Cmd, Transfer};
    let (dir, work) = routed_repo("manual-transfer");
    git(&work, &["push", "-qu", "origin", "main"]);
    git(&dir, &["clone", "-q", "origin.git", "peer"]);
    let peer = dir.join("peer");
    let engine = start_route(&dir, &work);
    let key = (
        RepositoryPath(work.to_string_lossy().into_owned()),
        Branch("main".into()),
    );
    let inspect = || {
        engine.send(Cmd::SyncNow {
            path: key.0.clone(),
            branch: key.1.clone(),
        })
    };
    engine.send(Cmd::SetDirection(Direction::PushOnly));
    git(
        &peer,
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "incoming",
            "--allow-empty",
        ],
    );
    git(&peer, &["push", "-q"]);
    let dirty = work.join("scratch");
    std::fs::write(&dirty, "untracked").unwrap();
    inspect();
    wait_for(&engine, "dirty pull", |s| {
        matches!(
            s.manual.get(&key).map(|r| &r.stage),
            Some(Transfer::Pull(ManualPullState::TerminalOnly))
        )
    });
    assert_ne!(rev(&work, "HEAD"), rev(&peer, "HEAD"));
    std::fs::remove_file(dirty).unwrap();
    engine.send(Cmd::Refresh);
    let ready = wait_for(&engine, "pull ready", |s| {
        matches!(
            s.manual.get(&key).map(|r| &r.stage),
            Some(Transfer::Pull(ManualPullState::OfferPull))
        )
    });
    let id = ready.manual[&key].id;
    for _ in 0..2 {
        engine.send(Cmd::Transfer { key: key.clone(), id });
    }
    let pulled = wait_for(&engine, "manual pull", |s| {
        s.configuration.repositories.0[0].branches.0[0].state.last_outcome == SyncOutcome::FastForwarded
    });
    assert_eq!(pulled.configuration.policy.direction, Direction::PushOnly);
    assert_eq!(rev(&work, "HEAD"), rev(&peer, "HEAD"));
    engine.send(Cmd::SetDirection(Direction::PullOnly));
    git(&work, &["commit", "-qm", "outgoing", "--allow-empty"]);
    inspect();
    let ready = wait_for(&engine, "push ready", |s| {
        matches!(
            s.manual.get(&key).map(|r| &r.stage),
            Some(Transfer::Push(ManualPushState::OfferPush))
        )
    });
    assert_eq!(ready.manual[&key].count, Some(1));
    engine.send(Cmd::Transfer { key: key.clone(), id });
    engine.send(Cmd::Transfer {
        key: key.clone(),
        id: ready.manual[&key].id,
    });
    let pushed = wait_for(&engine, "verified push", |s| {
        s.configuration.repositories.0[0].branches.0[0].state.last_outcome == SyncOutcome::Pushed
    });
    assert_eq!(pushed.configuration.policy.direction, Direction::PullOnly);
    assert_eq!(rev(&work, "HEAD"), rev(&dir.join("origin.git"), "refs/heads/main"));
    engine.send(Cmd::Stop);
}

#[cfg(unix)]
#[test]
fn manual_transfer_offline_after_send_verifies_without_replaying() {
    use engine::{Command as Cmd, Transfer};
    use std::os::unix::fs::PermissionsExt;
    let (dir, work) = routed_repo("manual-offline");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let key = (
        RepositoryPath(work.to_string_lossy().into_owned()),
        Branch("main".into()),
    );
    engine.send(Cmd::SetDirection(Direction::PullOnly));
    git(&work, &["commit", "-qm", "local", "--allow-empty"]);
    engine.send(Cmd::SyncNow {
        path: key.0.clone(),
        branch: key.1.clone(),
    });
    let offer = wait_for(&engine, "push offer", |s| s.manual.contains_key(&key));
    let hook = dir.join("origin.git/hooks/post-receive");
    std::fs::write(&hook, "#!/bin/sh\necho sent >> sends\nsleep 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    engine.send(Cmd::Transfer {
        key: key.clone(),
        id: offer.manual[&key].id,
    });
    let sends = dir.join("origin.git/sends");
    wait_for(&engine, "server accepted push", |_| sends.exists());
    engine.send(Cmd::Connectivity(Network::Offline));
    wait_for(&engine, "pending verification", |s| {
        s.offline
            && s.manual
                .get(&key)
                .is_some_and(|r| r.stage == Transfer::Push(ManualPushState::WaitingToVerify))
    });
    engine.send(Cmd::Connectivity(Network::Online));
    wait_for(&engine, "verified original push", |s| {
        s.configuration.repositories.0[0].branches.0[0].state.last_outcome == SyncOutcome::Pushed
    });
    assert_eq!(std::fs::read_to_string(sends).unwrap(), "sent\n");
    engine.send(Cmd::Stop);
}

#[cfg(unix)]
#[test]
fn manual_transfer_cancel_fetch_never_applies_the_incoming_commit() {
    use engine::{Command as Cmd, Transfer};
    let (dir, work) = routed_repo("manual-cancel");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let key = (
        RepositoryPath(work.to_string_lossy().into_owned()),
        Branch("main".into()),
    );
    engine.send(Cmd::SetDirection(Direction::PushOnly));
    git(&dir, &["clone", "-q", "origin.git", "peer"]);
    let peer = dir.join("peer");
    git(
        &peer,
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "incoming",
            "--allow-empty",
        ],
    );
    git(&peer, &["push", "-q"]);
    engine.send(Cmd::SyncNow {
        path: key.0.clone(),
        branch: key.1.clone(),
    });
    let ready = wait_for(&engine, "offer", |s| s.manual.contains_key(&key));
    let id = ready.manual[&key].id;
    let before = rev(&work, "HEAD");
    git(
        &work,
        &[
            "config",
            "remote.origin.uploadpack",
            "touch .git/fetching; sleep 5; git-upload-pack",
        ],
    );
    engine.send(Cmd::Transfer { key: key.clone(), id });
    wait_for(&engine, "slow fetch", |_| work.join(".git/fetching").exists());
    engine.send(Cmd::CancelTransfer { key: key.clone(), id });
    wait_for(&engine, "offer after cancellation", |s| {
        s.manual
            .get(&key)
            .is_some_and(|r| r.id != id && r.stage == Transfer::Pull(ManualPullState::OfferPull))
    });
    assert_eq!(rev(&work, "HEAD"), before);
    engine.send(Cmd::Stop);
}

#[cfg(unix)]
#[test]
fn manual_transfer_rejection_preserves_local_commit_and_disables_retry() {
    use engine::{Command as Cmd, Transfer};
    use std::os::unix::fs::PermissionsExt;
    let (dir, work) = routed_repo("manual-rejection");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let key = (
        RepositoryPath(work.to_string_lossy().into_owned()),
        Branch("main".into()),
    );
    let before = rev(&work, "HEAD");
    engine.send(Cmd::SetDirection(Direction::PullOnly));
    git(&work, &["commit", "-qm", "local", "--allow-empty"]);
    let local = rev(&work, "HEAD");
    engine.send(Cmd::SyncNow {
        path: key.0.clone(),
        branch: key.1.clone(),
    });
    let offer = wait_for(&engine, "offer", |s| s.manual.contains_key(&key));
    let hook = dir.join("origin.git/hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    engine.send(Cmd::Transfer {
        key: key.clone(),
        id: offer.manual[&key].id,
    });
    wait_for(&engine, "rejected", |s| {
        s.manual
            .get(&key)
            .is_some_and(|r| r.stage == Transfer::Push(ManualPushState::PublicationFailed))
    });
    assert_eq!(rev(&work, "HEAD"), local);
    assert_eq!(rev(&dir.join("origin.git"), "refs/heads/main"), before);
    engine.send(Cmd::Stop);
}

#[test]
fn changed_push_address_blocks_sync_until_the_exact_review_is_saved() {
    let (dir, work) = routed_repo("address-review");
    git(&work, &["push", "-qu", "origin", "main"]);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    let path = RepositoryPath(work.display().to_string());
    let setup = engine.preview(path.clone()).unwrap();
    let (reply, answer) = mpsc::channel();
    engine.send(engine::Command::AddSelection {
        setup,
        page: SetupPage::SummaryPage,
        reply,
    });
    answer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    let remote = Remote("origin".into());
    let key = (path.clone(), remote.clone());
    git(&work, &["remote", "set-url", "--push", "origin", "../source.git"]);
    engine.send(engine::Command::Connectivity(Network::Online));
    let sync = || {
        engine.send(engine::Command::SyncNow {
            path: path.clone(),
            branch: Branch("main".into()),
        })
    };
    sync();
    let review = wait_for(&engine, "address review", |s| s.recovery.contains_key(&key)).recovery[&key].clone();
    assert_eq!(review.plan, dispatch::RecoveryPlan::ReviewAddress);
    assert_eq!(rev(&dir.join("source.git"), "main"), None);
    git(&work, &["remote", "set-url", "--push", "origin", "../another.git"]);
    engine.send(engine::Command::ApproveAddress {
        path: path.clone(),
        remote: remote.clone(),
        reviewed: review.key.clone().unwrap(),
    });
    let fresh = wait_for(&engine, "review refreshed", |s| {
        s.recovery.get(&key).is_some_and(|r| r.key != review.key)
    });
    assert_eq!(rev(&dir.join("source.git"), "main"), None);
    let approve = || {
        engine.send(engine::Command::ApproveAddress {
            path: path.clone(),
            remote: remote.clone(),
            reviewed: fresh.recovery[&key].key.clone().unwrap(),
        })
    };
    let saved = || {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("config.json")).unwrap()).unwrap();
        json["repositories"][0]["approvedAddresses"]["origin"]["key"].clone()
    };
    let before = saved();
    std::fs::create_dir(dir.join("config.json.tmp")).unwrap();
    approve();
    engine.send(engine::Command::Refresh);
    let failed = wait_for(&engine, "storage warning", |s| {
        s.storage_warning == StorageWarning::ShowStorageWarning
    });
    assert!(failed.recovery.contains_key(&key));
    assert_eq!(saved(), before);
    std::fs::remove_dir(dir.join("config.json.tmp")).unwrap();
    engine.send(engine::Command::Connectivity(Network::Offline));
    wait_for(&engine, "storage restored", |s| {
        s.storage_warning == StorageWarning::HideStorageWarning
    });
    approve();
    wait_for(&engine, "approved", |s| !s.recovery.contains_key(&key));
    assert_ne!(saved(), before);
    engine.send(engine::Command::Stop);
}

#[test]
fn replace_removed_source_preserves_push_target_and_history() {
    let (dir, work) = routed_repo("replace-source");
    git(&work, &["push", "-qu", "upstream", "main:trunk"]);
    git(&work, &["push", "-q", "origin", "main:release"]);
    git(&work, &["config", "branch.main.pushRemote", "origin"]);
    git(
        &work,
        &["config", "remote.origin.push", "refs/heads/main:refs/heads/release"],
    );
    let store = dir.join("config.json");
    let (engine, _) = Engine::start(store.clone(), || {});
    let path = RepositoryPath(work.display().to_string());
    let setup = engine.preview(path.clone()).unwrap();
    let (reply, rx) = mpsc::channel();
    engine.send(engine::Command::AddSelection {
        setup,
        page: SetupPage::SummaryPage,
        reply,
    });
    rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    let key = (path.clone(), Branch("main".into()));
    let old = Remote("upstream".into());
    let new = Remote("backup".into());
    let before = engine.snapshot().routes[&key].clone();
    assert_eq!(before.pull.remote, old);
    assert_eq!(before.push.remote.0, "origin");
    git(&work, &["remote", "rename", "upstream", "backup"]);
    engine.send(engine::Command::Refresh);
    let id = (path.clone(), old.clone());
    let s = wait_for(&engine, "choose replacement", |s| {
        s.recovery
            .get(&id)
            .is_some_and(|r| r.plan == RecoveryPlan::ChooseReplacement)
    });
    assert_eq!(s.removed_remote_targets(&path, &old), vec![key.1.clone()]);
    assert!(s.removed_remote_targets(&path, &before.push.remote).is_empty());
    assert_eq!(s.routes[&key], before);
    let review = s.recovery[&id].clone();
    let select = || {
        engine.send(engine::Command::ReplaceRemote {
            path: path.clone(),
            removed: old.clone(),
            replacement: new.clone(),
            review: review.clone(),
        })
    };
    assert!(review.choices.iter().any(|(name, _)| *name == new));
    git(&work, &["remote", "set-url", "backup", "../changed.git"]);
    select();
    let updated = wait_for(&engine, "refresh choices", |s| {
        s.recovery.get(&id).is_some_and(|r| r.choices != review.choices)
    });
    assert_eq!(engine.snapshot().routes[&key], before);
    engine.send(engine::Command::ReplaceRemote {
        path: path.clone(),
        removed: old.clone(),
        replacement: new.clone(),
        review: updated.recovery[&id].clone(),
    });
    let after = wait_for(&engine, "replacement", |s| s.routes[&key].pull.remote == new);
    assert_eq!(after.routes[&key].push, before.push);
    assert_eq!(after.routes[&key].pull.branch, before.pull.branch);
    assert_eq!(after.destinations[&key], before.push.remote);
    assert_ne!(after.notification_periods[&key], s.notification_periods[&key]);
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    assert_eq!(
        v["repositories"][0]["branches"][0]["closedPeriods"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    engine.send(engine::Command::Stop);
}

#[test]
fn new_tracking_records_both_endpoints_without_reapproving_a_changed_remote() {
    let (dir, work) = routed_repo("track-address");
    git(&work, &["push", "-qu", "origin", "main"]);
    let file = dir.join("config.json");
    let (engine, _) = Engine::start(file.clone(), || {});
    let path = RepositoryPath(work.display().to_string());
    let setup = engine.preview(path.clone()).unwrap();
    let (reply, rx) = mpsc::channel();
    engine.send(engine::Command::AddSelection {
        setup,
        page: SetupPage::SummaryPage,
        reply,
    });
    rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    let saved = || {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["repositories"][0]["approvedAddresses"].clone()
    };
    assert!(saved().get("upstream").is_none());
    git(&work, &["worktree", "add", "-qb", "topic", "../topic"]);
    engine.send(engine::Command::Connectivity(Network::Offline));
    engine.send(engine::Command::Connectivity(Network::Online));
    let branch = Branch("topic".into());
    wait_for(&engine, "new branch", |s| {
        s.menu.new_branches.0.iter().any(|b| b.branch == branch)
    });
    let remote = Remote("upstream".into());
    let (reply, rx) = mpsc::channel();
    engine.send(engine::Command::ConfirmDiscovery {
        path: path.clone(),
        branch: branch.clone(),
        draft: InboxDraft::ChosenRemote { remote: remote.clone() },
        reply,
    });
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(15)).unwrap(),
        engine::Confirmation::Saved
    ));
    let original = saved();
    assert!(original["upstream"]["key"].is_string());
    engine.send(engine::Command::LeaveBranchAlone {
        path: path.clone(),
        branch: branch.clone(),
    });
    wait_for(&engine, "ignore", |s| {
        s.configuration.repositories.0[0]
            .branches
            .0
            .iter()
            .any(|r| r.branch == branch && r.decision == BranchDecision::LeftAlone)
    });
    git(&work, &["remote", "set-url", "upstream", "../unexpected.git"]);
    engine.send(engine::Command::TrackAt {
        path: path.clone(),
        branch: branch.clone(),
        remote: remote.clone(),
    });
    wait_for(&engine, "review", |s| {
        s.recovery.contains_key(&(path.clone(), remote.clone()))
    });
    assert_eq!(saved(), original);
    engine.send(engine::Command::Stop);
}

#[cfg(unix)]
#[test]
fn cancel_recreation_checks_absence_and_requires_a_new_decision() {
    use engine::{Command as Cmd, Transfer};
    use std::os::unix::fs::PermissionsExt;
    let (dir, work) = routed_repo("recreate-cancel");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let key = (RepositoryPath(work.display().to_string()), Branch("main".into()));
    let remote = dir.join("origin.git");
    git(&remote, &["update-ref", "-d", "refs/heads/main"]);
    let sync = || {
        engine.send(Cmd::SyncNow {
            path: key.0.clone(),
            branch: key.1.clone(),
        })
    };
    let recreate = || {
        engine.send(Cmd::RecreateBranch {
            path: key.0.clone(),
            branch: key.1.clone(),
        })
    };
    sync();
    wait_for(&engine, "missing", |s| {
        s.phase(&key.0, &key.1) == SyncPhase::MissingWritable
    });
    let hook = remote.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\ntouch attempted\nsleep 1\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    recreate();
    let pushing = wait_for(&engine, "pushing", |s| {
        remote.join("attempted").exists()
            && s.manual
                .get(&key)
                .is_some_and(|r| r.stage == Transfer::Push(ManualPushState::Publishing))
    });
    engine.send(Cmd::CancelTransfer {
        key: key.clone(),
        id: pushing.manual[&key].id,
    });
    engine.send(Cmd::Connectivity(Network::Offline));
    wait_for(&engine, "verification parked", |s| {
        s.manual
            .get(&key)
            .is_some_and(|r| r.stage == Transfer::Push(ManualPushState::WaitingToVerify))
    });
    engine.send(Cmd::Connectivity(Network::Online));
    wait_for(&engine, "fresh decision", |s| {
        !s.manual.contains_key(&key) && s.phase(&key.0, &key.1) == SyncPhase::MissingWritable
    });
    sync();
    engine.send(Cmd::SetDirection(Direction::PushOnly));
    wait_for(&engine, "barrier", |s| {
        s.configuration.policy.direction == Direction::PushOnly
    });
    assert!(rev(&remote, "main").is_none());
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    recreate();
    wait_for(&engine, "refused", |s| {
        s.manual
            .get(&key)
            .is_some_and(|r| r.stage == Transfer::Push(ManualPushState::PublicationFailed))
    });
    assert!(rev(&remote, "main").is_none());
    engine.send(Cmd::Stop);
}

fn saved_tip(dir: &Path) -> serde_json::Value {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("config.json")).unwrap()).unwrap();
    data["repositories"][0]["branches"][0]["syncedCommit"].clone()
}

#[test]
fn relocation_evidence_follows_confirmed_syncs_and_survives_failure() {
    use engine::Command as C;
    let (dir, work) = routed_repo("relocation-commit");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into());
    let branch = Branch("main".into());
    assert_eq!(saved_tip(&dir), rev(&work, "HEAD").unwrap());
    let sync = |expected| {
        engine.send(C::SyncNow { path: path.clone(), branch: branch.clone() });
        wait_for(&engine, "sync result", |s| !s.syncing && s.configuration.repositories.0[0].branches.0[0].state.last_outcome == expected);
    };
    git(&work, &["commit", "-q", "--allow-empty", "-m", "publish"]);
    sync(SyncOutcome::Pushed);
    assert_eq!(saved_tip(&dir), rev(&work, "HEAD").unwrap());
    git(&dir, &["clone", "-q", "origin.git", "other"]);
    let other = dir.join("other");
    git(&other, &["-c","user.name=T","-c","user.email=t@example.com","commit","--allow-empty","-qm","remote"]);
    git(&other, &["push","-q","origin","main"]);
    sync(SyncOutcome::FastForwarded);
    let last = rev(&other, "HEAD").unwrap();
    assert_eq!(saved_tip(&dir), last);
    git(&work, &["commit","-q","--allow-empty","-m","not published"]);
    std::fs::rename(dir.join("origin.git"), dir.join("offline.git")).unwrap();
    sync(SyncOutcome::Unreachable);
    assert_eq!(saved_tip(&dir), last);
    engine.send(C::Stop);
}

fn relocate(engine: &Engine, old: &Path, candidate: &Path) -> Result<(), engine::RelocationFailure> {
    let (reply, result) = mpsc::channel();
    engine.send(engine::Command::RelocateRepository {
        path: RepositoryPath(old.to_string_lossy().into()),
        candidate: RepositoryPath(candidate.to_string_lossy().into()), reply,
    });
    result.recv_timeout(Duration::from_secs(20)).unwrap()
}

#[test]
fn relocation_checks_saved_route_and_reachability_after_restart_before_writing() {
    use engine::{Command as C, RelocationFailure as Failure};
    let (dir, work) = routed_repo("locate-clone");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let tip = rev(&work, "HEAD").unwrap();
    let path = RepositoryPath(work.to_string_lossy().into());
    let key = (path.clone(), Branch("main".into()));
    let period = engine.snapshot().notification_periods[&key].clone();
    engine.send(C::Stop);
    std::fs::rename(&work, dir.join("original")).unwrap();
    git(&dir, &["clone","-q","origin.git","copy"]);
    let copy = dir.join("copy");
    let file = dir.join("config.json");
    let (engine, _) = Engine::start(file.clone(), || {});
    let origin = dir.join("origin.git");
    git(&copy, &["remote","set-url","origin",dir.join("source.git").to_str().unwrap()]);
    assert_eq!(relocate(&engine, &work, &copy), Err(Failure::DifferentRepository));
    git(&copy, &["remote","set-url","origin",origin.to_str().unwrap()]);
    git(&copy, &["checkout","-q","--orphan","unrelated"]);
    git(&copy, &["-c","user.name=T","-c","user.email=t@example.com","commit","--allow-empty","-qm","unrelated"]);
    git(&copy, &["branch","-D","main"]);
    git(&copy, &["update-ref","-d","refs/remotes/origin/main"]);
    // The saved object is still present but no branch reaches it.
    assert_eq!(relocate(&engine, &work, &copy), Err(Failure::CannotVerify));
    assert_eq!(engine.snapshot().configuration.repositories.0[0].repository.path, path);
    git(&copy, &["branch","main",&tip]);
    git(&copy, &["checkout","-q","main"]);
    git(&copy, &["-c","user.name=T","-c","user.email=t@example.com","commit","--allow-empty","-qm","newer"]);
    let blocked = file.with_extension("json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    assert_eq!(relocate(&engine, &work, &copy), Err(Failure::WriteFailed));
    assert_eq!(engine.snapshot().configuration.repositories.0[0].repository.path, path);
    std::fs::remove_dir(blocked).unwrap();
    assert_eq!(relocate(&engine, &work, &copy), Ok(()));
    let new = RepositoryPath(copy.to_string_lossy().into());
    assert_eq!(engine.snapshot().notification_periods[&(new.clone(), key.1)], period);
    assert_eq!(launch(storage::load(&file)).configuration.repositories.0[0].repository.path, new);
    assert_eq!(saved_tip(&dir), tip);
    assert_eq!(rev(&origin, "main").unwrap(), tip);
    engine.send(C::Stop);
}

#[test]
fn relocation_keeps_missing_branches_until_restored_across_a_restart() {
    use engine::Command as C;
    let (dir, work) = routed_repo("locate-missing");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into());
    let branch = Branch("release".into());
    git(&work, &["checkout", "-qb", "release"]);
    engine.send(C::SyncNow { path: path.clone(), branch: Branch("main".into()) });
    wait_for(&engine, "discover release", |s| s.configuration.repositories.0[0].branches.0.iter().any(|r| r.branch == branch));
    engine.send(C::TrackAt { path: path.clone(), branch: branch.clone(), remote: Remote("origin".into()) });
    wait_for(&engine, "track release", |s| s.phase(&path, &branch) == SyncPhase::Finished);
    std::fs::rename(&work, dir.join("old")).unwrap();
    git(&dir, &["clone","-q","origin.git","new"]);
    let new = dir.join("new");
    let key = (RepositoryPath(new.to_string_lossy().into()),branch);
    assert_eq!(relocate(&engine,&work,&new),Ok(()));
    assert!(engine.snapshot().missing_local.contains(&key));
    engine.send(C::Stop);
    let (engine,_) = Engine::start(dir.join("config.json"), || {});
    let sync = || engine.send(C::SyncNow { path:key.0.clone(), branch:Branch("main".into()) });
    sync();
    wait_for(&engine,"inspect relocated branches",|s| s.queued.is_empty() && !s.syncing && s.missing_local.contains(&key));
    assert!(engine.snapshot().menu.rows.0.iter().any(|row|row.branch==key.1));
    assert_eq!(rev(&new,"refs/heads/release"),None);
    git(&new,&["branch","release","origin/release"]);
    sync();
    wait_for(&engine,"release restored",|s| !s.missing_local.contains(&key) && s.queued.is_empty());
    assert!(engine.snapshot().menu.rows.0.iter().any(|row|row.branch==key.1));
    engine.send(C::Stop);
}

#[test]
fn repository_pause_persists_allows_manual_sync_and_resumes_immediately() {
    use engine::Command as C;
    let (dir, work) = routed_repo("pause");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into());
    let set = |paused| C::SetPaused { path: path.clone(), paused };
    engine.send(set(true));
    wait_for(&engine, "paused", |s| s.paused.contains(&path));
    engine.send(C::Stop);
    drop(engine);
    let (engine, _) = Engine::start(dir.join("config.json"), || {});
    wait_for(&engine, "restored pause", |s| s.paused.contains(&path));
    engine.send(C::Connectivity(Network::Online));
    git(&work, &["commit", "-q", "--allow-empty", "-m", "manual"]);
    engine.send(C::SyncNow { path: path.clone(), branch: Branch("main".into()) });
    wait_for(&engine, "manual push", |s| s.paused.contains(&path) && !s.syncing && saved_tip(&dir) == rev(&work,"HEAD").unwrap());
    git(&work, &["commit", "-q", "--allow-empty", "-m", "resume"]);
    engine.send(set(false));
    wait_for(&engine, "resume push", |s| !s.paused.contains(&path) && !s.syncing && saved_tip(&dir) == rev(&work,"HEAD").unwrap());
    engine.send(C::Stop);
}

#[test]
fn access_notice_is_stable_until_verified_and_rejects_an_old_action() {
    use engine::Command as Action;
    let (dir, work) = routed_repo("terminal-access");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let request = || engine.send(Action::SyncNow {path:path.clone(),branch:Branch("main".into())});
    let refusal = dir.join("deny.sh");
    std::fs::write(&refusal, "echo 'fatal: unable to get password from user' >&2\nexit 1\n").unwrap();
    let deny = || git(&work, &["config", "remote.origin.uploadpack", &format!("sh '{}'", refusal.display())]);
    deny();
    request();
    let first = wait_for(&engine, "authentication required", |s| !s.auth.is_empty());
    let incident = first.auth[0].clone();
    assert_eq!(incident.route, AuthRoute::TerminalRequired);
    let check = || engine.send(Action::RecoverAccess { id:incident.id.clone(), event:AuthEvent::CheckAccess });
    check();
    let failed = wait_for(&engine, "access still unavailable", |s| s.auth.first().is_some_and(|i| i.phase==AuthPhase::AuthStillUnavailable));
    assert_eq!(failed.auth.len(), 1);
    assert_eq!(failed.auth[0].id,incident.id);
    git(&work, &["config", "--unset", "remote.origin.uploadpack"]);
    check();
    wait_for(&engine, "resumed", |s| !s.syncing && s.auth.is_empty() && s.access.is_empty() && s.phase(&path,&Branch("main".into()))==SyncPhase::Finished);
    deny();
    request();
    let next = wait_for(&engine, "new incident", |s| !s.auth.is_empty());
    assert_ne!(next.auth[0].id,incident.id);
    check();
    engine.send(Action::Stop);
}

#[test]
fn access_read_does_not_resolve_a_denied_push() {
    use engine::Command as Action;
    let (dir, work) = routed_repo("terminal-write-access");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let refusal = dir.join("deny.sh");
    std::fs::write(&refusal, "echo 'fatal: unable to get password from user' >&2\nexit 1\n").unwrap();
    git(&work, &["config", "remote.origin.receivepack", &format!("sh '{}'", refusal.display())]);
    git(&work, &["commit","-q","--allow-empty","-m","change"]);
    engine.send(Action::SyncNow {path,branch:Branch("main".into())});
    let first = wait_for(&engine, "push needs authentication", |s| !s.auth.is_empty());
    let check = || engine.send(Action::RecoverAccess { id:first.auth[0].id.clone(), event:AuthEvent::CheckAccess });
    check();
    let denied = wait_for(&engine, "push still denied", |s| s.auth.first().is_some_and(|i|i.phase==AuthPhase::AuthStillUnavailable));
    assert!(denied.access_success.is_none());
    git(&work, &["config", "--unset", "remote.origin.receivepack"]);
    check();
    wait_for(&engine, "write verified", |s| s.auth.is_empty() && s.access_success.is_some());
    assert_eq!(rev(&dir.join("origin.git"),"main"), rev(&work,"HEAD"));
    engine.send(Action::Stop);
}

#[test]
fn replacing_remote_address_retires_stale_read_authentication_after_failed_recheck() {
    verify_stale_access_is_retired("access-read-address-change", "remote.origin.uploadpack", false);
}

#[test]
fn replacing_remote_address_retires_stale_write_authentication_after_failed_recheck() {
    verify_stale_access_is_retired("access-write-address-change", "remote.origin.receivepack", true);
}

fn verify_stale_access_is_retired(name: &str, pack_command: &str, write: bool) {
    use engine::Command as Action;
    let (dir, work) = routed_repo(name);
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let remote = Remote("origin".into());
    let branch = Branch("main".into());
    let sync = || engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });

    let original_tip = rev(&dir.join("origin.git"), "main");
    git(&work, &["commit", "-q", "--allow-empty", "-m", "waiting for access"]);
    let pending_tip = rev(&work, "HEAD");
    let refusal = dir.join("deny-old-address.sh");
    std::fs::write(&refusal, "echo 'fatal: Authentication failed for old-address' >&2\nexit 1\n").unwrap();
    git(&work, &["config", pack_command, &format!("sh '{}'", refusal.display())]);
    sync();
    let initial = wait_for(&engine, "old address authentication failure", |s| !s.auth.is_empty());
    assert_eq!(initial.access[0].write, write);
    let old_id = initial.auth[0].id.clone();
    let check_old = || engine.send(Action::RecoverAccess { id: old_id.clone(), event: AuthEvent::CheckAccess });
    check_old();
    wait_for(&engine, "failed recheck on old address", |s| s.auth.first().is_some_and(|i|
        i.phase == AuthPhase::AuthStillUnavailable));

    // The same bare repo presents a different effective URL. This exercises
    // the endpoint boundary without requiring a remote account or SSH server.
    let replacement = format!("file://{}", dir.join("origin.git").display());
    git(&work, &["remote", "set-url", "origin", &replacement]);
    let key = (path.clone(), remote.clone());
    sync();
    let review = wait_for(&engine, "address review", |s| s.recovery.contains_key(&key));
    assert_eq!(review.recovery[&key].plan, dispatch::RecoveryPlan::ReviewAddress);
    assert!(review.auth.is_empty());
    assert_eq!(rev(&dir.join("origin.git"), "main"), original_tip);
    let approved = review.recovery[&key].key.clone().unwrap();
    git(&work, &["config", "--unset", pack_command]);
    engine.send(Action::ApproveAddress { path: path.clone(), remote, reviewed: approved });
    let after = wait_for(&engine, "saved approval", |s| !s.recovery.contains_key(&key));
    assert!(after.access.is_empty(), "the old endpoint's access evidence must not survive approval of a new URL");
    assert!(after.auth.is_empty(), "approving a new URL must not recreate the old authentication banner");
    check_old();
    sync();
    wait_for(&engine, "sync verified on new address", |s|
        !s.syncing && s.access.is_empty() && s.auth.is_empty() && s.phase(&path, &branch) == SyncPhase::Finished
            && rev(&dir.join("origin.git"), "main") == pending_tip);
    engine.send(Action::Stop);
}

#[test]
fn late_access_success_cannot_verify_a_replacement_endpoint() {
    use engine::Command as Action;
    let (dir, work) = routed_repo("access-switch-during-check");
    git(&work, &["push", "-qu", "origin", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let remote = Remote("origin".into());
    let script = dir.join("access.sh");
    std::fs::write(&script, "echo 'fatal: Authentication failed for original-address' >&2\nexit 1\n").unwrap();
    git(&work, &["config", "remote.origin.uploadpack", &format!("sh '{}'", script.display())]);
    engine.send(Action::SyncNow { path: path.clone(), branch: Branch("main".into()) });
    let failed = wait_for(&engine, "old access failure", |s| !s.auth.is_empty());
    let replacement = format!("file://{}", dir.join("origin.git").display());
    std::fs::write(&script, format!(
        "set -e\ngit -C '{}' remote set-url origin '{}'\nexec git-upload-pack \"$@\"\n",
        work.display(), replacement,
    )).unwrap();
    engine.send(Action::RecoverAccess { id: failed.auth[0].id.clone(), event: AuthEvent::CheckAccess });
    let reviewed = wait_for(&engine, "new address review after old reply", |s|
        s.recovery.contains_key(&(path.clone(), remote.clone())));
    assert!(reviewed.auth.is_empty());
    assert!(reviewed.access_success.is_none(), "an old read reply must not verify the replacement");
    assert_eq!(reviewed.recovery[&(path, remote)].plan, dispatch::RecoveryPlan::ReviewAddress);
    engine.send(Action::Stop);
}

#[test]
fn replays_generated_endpoint_change_with_a_late_push_refusal() {
    use engine::Command as Action;

    let (dir, work) = routed_repo("generated-endpoint-replay");
    git(&work, &["push", "-qu", "origin", "main"]);
    git(&work, &["push", "-q", "upstream", "main"]);
    let engine = start_route(&dir, &work);
    let path = RepositoryPath(work.to_string_lossy().into_owned());
    let branch = Branch("main".into());
    let remote = Remote("origin".into());
    let key = (path.clone(), remote.clone());
    let original = dir.join("origin.git");
    let replacement = dir.join("source.git");
    let original_tip = rev(&original, "main");
    assert_eq!(rev(&replacement, "main"), original_tip);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "pending"]);
    let pending_tip = rev(&work, "HEAD");

    let entered = dir.join("entered");
    let release = dir.join("release");
    let script = dir.join("receive.sh");
    std::fs::write(&script, format!(
        "set -e\nmode=$1\nshift\n: > '{}'\nfor i in $(seq 1 600); do\n  [ ! -f '{}' ] || break\n  sleep 0.05\ndone\n[ -f '{}' ] || exit 1\nif [ \"$mode\" = accept ]; then exec git-receive-pack \"$@\"; fi\necho 'fatal: unable to get password from user' >&2\nexit 1\n",
        entered.display(), release.display(), release.display(),
    )).unwrap();
    let prepare_push = |mode: &str| {
        for marker in [&entered, &release] {
            if marker.exists() {
                std::fs::remove_file(marker).unwrap();
            }
        }
        git(&work, &["config", "remote.origin.receivepack", &format!("sh '{}' {mode}", script.display())]);
    };
    let sync = || engine.send(Action::SyncNow { path: path.clone(), branch: branch.clone() });
    let mut incident_id = None::<String>;

    // The model labels the endpoints HTTPS and SSH. Local Git transports
    // give the worker the same endpoint change with controllable replies.
    let trace = include_str!("fixtures/endpoint-recovery-worker.trace");
    for step in trace.lines() {
        let (action, expected) = step.split_once(" => ").unwrap();
        match action {
            "startHttpsWrite" | "startSshWrite" => {
                let mode = if action == "startHttpsWrite" { "refuse" } else { "accept" };
                prepare_push(mode);
                if let Some(id) = &incident_id {
                    engine.send(Action::RecoverAccess { id: id.clone(), event: AuthEvent::CheckAccess });
                } else {
                    sync();
                }
                wait_for(&engine, step, |_| entered.exists());
            }
            "switchOriginToSsh" => {
                assert!(entered.exists() && !release.exists());
                git(&work, &["remote", "set-url", "origin", &format!("file://{}", replacement.display())]);
            }
            "refuseHttpsWrite" => {
                std::fs::write(&release, "").unwrap();
                if expected.contains("verdict = ignoredOldReply") {
                    let review = wait_for(&engine, step, |s| s.recovery.contains_key(&key) && s.auth.is_empty() && s.access.is_empty());
                    assert_eq!(review.recovery[&key].plan, RecoveryPlan::ReviewAddress);
                    assert!(review.access_success.is_none());
                    incident_id = None;
                } else {
                    let phase = if expected.contains("phase = authPaused") {
                        AuthPhase::AuthPaused
                    } else {
                        assert!(expected.contains("phase = authStillUnavailable"), "{step}");
                        AuthPhase::AuthStillUnavailable
                    };
                    let snapshot = wait_for(&engine, step, |s| s.auth.first().is_some_and(|i| i.phase == phase));
                    assert!(snapshot.access[0].write);
                    incident_id = Some(snapshot.auth[0].id.clone());
                }
            }
            "approveOriginSsh" => {
                let reviewed = engine.snapshot().recovery[&key].key.clone().unwrap();
                engine.send(Action::ApproveAddress { path: path.clone(), remote: remote.clone(), reviewed });
                let approved = wait_for(&engine, step, |s| !s.recovery.contains_key(&key));
                assert!(approved.auth.is_empty() && approved.access.is_empty());
            }
            "acceptSshWrite" => {
                assert!(expected.contains("verdict = verifiedWrite"), "{step}");
                std::fs::write(&release, "").unwrap();
                wait_for(&engine, step, |s| !s.syncing && s.phase(&path, &branch) == SyncPhase::Finished
                    && rev(&replacement, "main") == pending_tip);
            }
            _ => panic!("unsupported worker replay action: {action}"),
        }
        assert_eq!(rev(&original, "main"), original_tip, "{step}");
        if action != "acceptSshWrite" {
            assert_eq!(rev(&replacement, "main"), original_tip, "{step}");
        }
    }
    engine.send(Action::Stop);
}
