//! GitImpl against real repositories: a bare remote and clones of it in a temporary folder, so
//! each outcome the model distinguishes comes from what `git` actually does.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use dispatch_agent::new_git_impl;
use dispatch::{
    Branch, CheckedOut, CommitCount, FastForwardOutcome, FetchOutcome, Git, Head, Inspection, PushOutcome, Remote, RemotePresence, RepositoryPath,
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Place {
    root: PathBuf,
}

impl Place {
    fn new() -> Place {
        let root = std::env::temp_dir().join(format!("dispatch-git-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "--quiet", "--bare", "--initial-branch=main", "remote.git"]);
        let place = Place { root };
        place.clone_as("mine");
        place.commit("mine", "first");
        git(&place.at("mine"), &["push", "--quiet", "origin", "main"]);
        place.clone_as("theirs");
        place
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn path(&self, name: &str) -> RepositoryPath {
        RepositoryPath(self.at(name).to_string_lossy().into_owned())
    }

    fn clone_as(&self, name: &str) {
        git(&self.root, &["clone", "--quiet", "remote.git", name]);
        git(&self.at(name), &["config", "user.email", "test@example.com"]);
        git(&self.at(name), &["config", "user.name", "Test"]);
    }

    fn commit(&self, name: &str, message: &str) {
        let file = self.at(name).join(format!("{message}.txt"));
        std::fs::write(file, message).unwrap();
        git(&self.at(name), &["add", "."]);
        git(&self.at(name), &["commit", "--quiet", "-m", message]);
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn origin() -> Remote {
    Remote("origin".into())
}

fn main_branch() -> Branch {
    Branch("main".into())
}

#[test]
fn a_branch_in_step_with_its_remote_is_up_to_date() {
    let p = Place::new();
    assert_eq!(new_git_impl().fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::UpToDate);
}

#[test]
fn a_local_commit_is_ahead_and_pushes() {
    let p = Place::new();
    p.commit("mine", "second");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Ahead);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Pushed);
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::UpToDate);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::NothingToPush);
}

#[test]
fn a_remote_commit_is_behind_and_fast_forwards_the_checked_out_files() {
    let p = Place::new();
    p.commit("theirs", "first-incoming");
    p.commit("theirs", "second-incoming");
    p.commit("theirs", "remote-only");
    git(&p.at("theirs"), &["push", "--quiet", "origin", "main"]);
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Incoming { count: CommitCount(3) });
    assert_eq!(g.fast_forward(p.path("mine"), origin(), main_branch()), FastForwardOutcome::FastForwarded);
    assert!(p.at("mine").join("remote-only.txt").exists(), "the worktree's files follow the branch");
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::UpToDate);
}

#[test]
fn a_branch_checked_out_nowhere_has_only_its_ref_moved() {
    let p = Place::new();
    git(&p.at("mine"), &["branch", "side"]);
    git(&p.at("mine"), &["push", "--quiet", "origin", "side"]);
    git(&p.at("theirs"), &["fetch", "--quiet"]);
    git(&p.at("theirs"), &["checkout", "--quiet", "-b", "side", "origin/side"]);
    p.commit("theirs", "on-side");
    git(&p.at("theirs"), &["push", "--quiet", "origin", "side"]);
    let mut g = new_git_impl();
    let side = Branch("side".into());
    assert_eq!(g.fetch(p.path("mine"), origin(), side.clone()), FetchOutcome::Incoming { count: CommitCount(1) });
    assert_eq!(g.fast_forward(p.path("mine"), origin(), side.clone()), FastForwardOutcome::FastForwarded);
    assert_eq!(git(&p.at("mine"), &["rev-parse", "side"]), git(&p.at("mine"), &["rev-parse", "origin/side"]));
    assert!(!p.at("mine").join("on-side.txt").exists(), "main's checked-out files stay as they were");
}

#[test]
fn local_changes_in_the_way_block_a_fast_forward() {
    let p = Place::new();
    p.commit("theirs", "clash");
    git(&p.at("theirs"), &["push", "--quiet", "origin", "main"]);
    std::fs::write(p.at("mine").join("clash.txt"), "mine, uncommitted").unwrap();
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Incoming { count: CommitCount(1) });
    assert_eq!(g.fast_forward(p.path("mine"), origin(), main_branch()), FastForwardOutcome::BlockedByLocalChanges);
}

#[test]
fn both_sides_changed_is_diverged_by_its_counts_and_the_push_is_rejected() {
    let p = Place::new();
    p.commit("theirs", "theirs");
    git(&p.at("theirs"), &["push", "--quiet", "origin", "main"]);
    p.commit("mine", "mine");
    p.commit("mine", "mine again");
    let mut g = new_git_impl();
    assert_eq!(
        g.fetch(p.path("mine"), origin(), main_branch()),
        FetchOutcome::Diverged { ahead: CommitCount(2), behind: CommitCount(1) }
    );
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Rejected);
}

#[test]
fn a_branch_the_remote_does_not_have_is_ahead_so_the_push_creates_it() {
    let p = Place::new();
    git(&p.at("mine"), &["checkout", "--quiet", "-b", "fresh"]);
    let mut g = new_git_impl();
    let fresh = Branch("fresh".into());
    assert_eq!(g.fetch(p.path("mine"), origin(), fresh.clone()), FetchOutcome::Ahead);
    assert_eq!(g.push(p.path("mine"), origin(), fresh.clone()), PushOutcome::Pushed);
    assert!(git(&p.root.join("remote.git"), &["branch", "--list", "fresh"]).contains("fresh"));
}

#[test]
fn a_remote_that_cannot_be_reached_is_unreachable() {
    let p = Place::new();
    git(&p.at("mine"), &["remote", "set-url", "origin", p.root.join("nowhere.git").to_str().unwrap()]);
    p.commit("mine", "second");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::FetchUnreachable);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Unreachable);
}

#[test]
fn inspect_tells_a_repository_from_other_folders() {
    let p = Place::new();
    let mut g = new_git_impl();
    match g.inspect(p.path("mine")) {
        Inspection::Repository { head, remotes } => {
            assert_eq!(head, Head::OnBranch { branch: main_branch() });
            assert_eq!(remotes.0, vec![origin()]);
        }
        other => panic!("expected a repository, got {other:?}"),
    }
    std::fs::create_dir_all(p.at("plain")).unwrap();
    assert_eq!(g.inspect(p.path("plain")), Inspection::NotARepository);
    std::fs::create_dir_all(p.at("mine").join("sub")).unwrap();
    assert_eq!(g.inspect(RepositoryPath(p.at("mine").join("sub").to_string_lossy().into_owned())), Inspection::NotARepository);
    git(&p.root, &["init", "--quiet", "lonely"]);
    assert_eq!(g.inspect(p.path("lonely")), Inspection::NoRemote);
    let head = git(&p.at("mine"), &["rev-parse", "HEAD"]);
    git(&p.at("mine"), &["checkout", "--quiet", "--detach", head.trim()]);
    assert!(matches!(g.inspect(p.path("mine")), Inspection::Repository { head: Head::Detached, .. }));
}

#[test]
fn local_lists_branches_with_where_they_are_checked_out_and_the_remote() {
    let p = Place::new();
    git(&p.at("mine"), &["branch", "idle"]);
    git(&p.at("mine"), &["worktree", "add", "--quiet", "-b", "spike", p.at("spike-tree").to_str().unwrap()]);
    let mut g = new_git_impl();
    let state = g.local(p.path("mine"), origin());
    let of = |name: &str| state.branches.0.iter().find(|b| b.branch.0 == name).map(|b| b.checked_out.clone());
    assert_eq!(of("main"), Some(CheckedOut::InWorktree));
    assert_eq!(of("spike"), Some(CheckedOut::InWorktree));
    assert_eq!(of("idle"), Some(CheckedOut::NotCheckedOut));
    assert_eq!(state.remote, RemotePresence::RemotePresent);
    assert_eq!(g.local(p.path("mine"), Remote("backup".into())).remote, RemotePresence::RemoteMissing);
}

#[test]
fn a_reused_name_requires_a_new_tracking_choice_after_observed_deletion() {
    use dispatch::{Asking, BranchDecision, Decision, EpochMinutes, LocalHour, Minute, Now, TrackedRepositories};

    let p = Place::new();
    let path = p.path("mine");
    let feature = Branch("feature".into());
    let now = |minutes: i64| Now {
        instant: EpochMinutes(minutes),
        local_hour: LocalHour(minutes / 60),
        local_minute: Minute((minutes % 60) as i32),
    };
    let scan = || new_git_impl().local(path.clone(), origin()).branches;
    let mut repo = dispatch::new_repository(path.clone(), origin(), main_branch());
    git(&p.at("mine"), &["branch", "feature"]);
    let mut previous = repo.branches.0[0].clone();
    previous.branch = feature.clone();
    previous.state.last_outcome = dispatch::SyncOutcome::Pushed;
    repo.branches.0.push(previous.clone());
    // Merely switching away from an existing branch keeps its decision.
    repo.branches = dispatch::reconcile(repo.branches, scan(), now(100));
    assert_eq!(repo.branches.0[1], previous);
    git(&p.at("mine"), &["branch", "-d", "feature"]);
    repo.branches = dispatch::reconcile(repo.branches, scan(), now(101));
    assert_eq!(repo.branches.0.len(), 1);
    git(&p.at("mine"), &["branch", "feature"]);
    repo.branches = dispatch::reconcile(repo.branches, scan(), now(102));
    assert_eq!(repo.branches.0.len(), 1);
    git(&p.at("mine"), &["checkout", "-q", "feature"]);
    repo.branches = dispatch::reconcile(repo.branches, scan(), now(103));
    let new = &repo.branches.0[1];
    assert_eq!(new.branch, feature);
    assert_eq!(new.decision, BranchDecision::Found { found_at: EpochMinutes(103) });
    assert_eq!(new.state, *dispatch::FRESH_STATE);
    assert_eq!(dispatch::syncs(new.decision.clone(), Decision::Sync), Decision::Wait);

    let repos = TrackedRepositories(vec![repo]);
    assert_eq!(dispatch::due_to_ask(repos.clone(), now(162)), Asking::NothingToAsk);
    assert_eq!(dispatch::due_to_ask(repos.clone(), now(163)), Asking::AskAbout {
        branches: dispatch::NewBranchList(vec![dispatch::NewBranch { path, branch: feature }]),
    });
    let asked = dispatch::mark_asked(repos, now(163));
    let decision = &asked.0[0].branches.0[1].decision;
    assert_eq!(*decision, BranchDecision::Asked);
    assert_eq!(dispatch::syncs(decision.clone(), Decision::Sync), Decision::Wait);
    assert_eq!(dispatch::due_to_ask(asked, now(223)), Asking::NothingToAsk);
}

#[cfg(unix)]
#[test]
fn a_push_is_checkpointed_before_git_updates_the_remote() {
    use std::os::unix::fs::PermissionsExt;
    use dispatch_agent::{engine::{Engine, Command as Message}, storage};
    use dispatch::{Network, StoredConfiguration, SyncOutcome};
    use std::time::{Instant, Duration};
    let p = Place::new();
    p.commit("mine", "pending");
    let store = p.at("state.json");
    let checkpoint = p.at("interrupted.json");
    let hook = p.at("mine/.git/hooks/pre-push");
    std::fs::write(&hook, "#!/bin/sh\ncp ../state.json ../interrupted.json\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
    config.repositories.0.push(dispatch::new_repository(p.path("mine"), origin(), main_branch()));
    storage::save(&store, &config).unwrap();
    let run = || {
        let (engine, _) = Engine::start(store.clone(), || {});
        engine.send(Message::Connectivity(Network::Online));
        let start = Instant::now();
        loop {
            let s = engine.snapshot();
            let outcome = s.configuration.repositories.0[0].branches.0[0].state.last_outcome.clone();
            if !s.syncing && s.phase(&p.path("mine"), &main_branch()) == dispatch::SyncPhase::Finished {
                engine.send(Message::Stop);
                break outcome;
            }
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    assert_eq!(run(), SyncOutcome::Pushed);
    let read = |path: &Path| serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap();
    let mut original = read(&checkpoint);
    let oid = git(&p.at("mine"), &["rev-parse", "HEAD"]);
    assert_eq!(original["repositories"][0]["branches"][0]["pushIntent"]["commit"], oid.trim());
    assert!(read(&store)["repositories"][0]["branches"][0]["pushIntent"].is_null());
    // Replaying a manual sync cannot depend on the ordinary slot being due.
    original["repositories"][0]["branches"][0]["state"] =
        read(&store)["repositories"][0]["branches"][0]["state"].clone();
    // Simulate a process dying after acceptance and before local acknowledgement.
    let replay = || {
        std::fs::write(&store, original.to_string()).unwrap();
        run()
    };
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    assert_eq!(replay(), SyncOutcome::UpToDate);
    assert!(read(&store)["repositories"][0]["branches"][0]["pushIntent"].is_null());
    let tip = || git(&p.at("remote.git"), &["rev-parse", "refs/heads/main"]);
    let parent = git(&p.at("mine"), &["rev-parse", "HEAD^"]);
    let reset_remote = || { git(&p.at("remote.git"), &["update-ref", "refs/heads/main", parent.trim()]); };
    // A failed inspection preserves the target but obeys the retry policy.
    std::fs::rename(p.at("remote.git"), p.at("away.git")).unwrap();
    assert_eq!(replay(), SyncOutcome::Unreachable);
    let failed = read(&store);
    let pending = &failed["repositories"][0]["branches"][0]["pushIntent"];
    assert_eq!(pending["commit"], oid.trim());
    assert_eq!(pending["interrupted"], false);
    std::fs::rename(p.at("away.git"), p.at("remote.git")).unwrap();
    // Reusing a remote name for another repository must not redirect the replay.
    let url = git(&p.at("mine"), &["remote", "get-url", "origin"]);
    git(&p.root, &["init", "--bare", "--quiet", "other.git"]);
    git(&p.at("mine"), &["remote", "set-url", "origin", "../other.git"]);
    assert_eq!(replay(), SyncOutcome::NeedsPush);
    assert!(git(&p.at("other.git"), &["for-each-ref"]).is_empty());
    git(&p.at("mine"), &["remote", "set-url", "origin", url.trim()]);
    // A verified push permits a safe fast-forward only under bidirectional policy.
    git(&p.at("theirs"), &["pull", "--ff-only", "origin", "main"]);
    p.commit("theirs", "later");
    git(&p.at("theirs"), &["push", "origin", "main"]);
    let mut push_only = original.clone();
    push_only["policy"]["direction"] = "pushOnly".into();
    std::fs::write(&store, push_only.to_string()).unwrap();
    assert_eq!(run(), SyncOutcome::NeedsPull);
    assert_eq!(git(&p.at("mine"), &["rev-parse", "HEAD"]), oid);
    assert!(!p.at("mine/later.txt").exists());
    assert_eq!(replay(), SyncOutcome::FastForwarded);
    assert_eq!(git(&p.at("mine"), &["rev-parse", "HEAD"]), tip());
    assert!(p.at("mine/later.txt").exists());
    let saved = read(&store);
    let branch = &saved["repositories"][0]["branches"][0];
    assert!(branch["pushIntent"].is_null() && branch["pullIntent"].is_null());
    git(&p.at("mine"), &["checkout", "-B", "main", oid.trim()]);
    // Death before acceptance. Only the original commit may be sent.
    reset_remote();
    std::fs::remove_file(&hook).unwrap();
    assert_eq!(replay(), SyncOutcome::Pushed);
    assert_eq!(tip(), oid);
    reset_remote();
    git(&p.at("theirs"), &["checkout", "-b", "split", parent.trim()]);
    p.commit("theirs", "conflict");
    git(&p.at("theirs"), &["push", "origin", "HEAD:main"]);
    let split = tip();
    assert_eq!(replay(), SyncOutcome::Diverged);
    assert_eq!(tip(), split);
    reset_remote();
    p.commit("mine", "unrelated");
    assert_eq!(replay(), SyncOutcome::NeedsPush);
    assert_eq!(tip(), parent);

    // A custom fetch rule can hide main. Even a checkpoint claiming
    // creation must not authorize replay after the remote branch vanishes.
    git(&p.at("theirs"), &["push", "origin", "main:other"]);
    git(&p.at("mine"), &["config", "remote.origin.fetch", "+refs/heads/other:refs/remotes/origin/other"]);
    git(&p.at("mine"), &["update-ref", "-d", "refs/remotes/origin/main"]);
    git(&p.at("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    let intent = &mut original["repositories"][0]["branches"][0]["pushIntent"];
    intent["creating"] = true.into();
    intent["commit"] = git(&p.at("mine"), &["rev-parse", "HEAD"]).trim().into();
    std::fs::write(&store, original.to_string()).unwrap();
    check_missing_branch(&p, &store);
}

#[cfg(unix)]
#[test]
fn interrupted_pull_waits_for_clean_files_and_resumes_without_a_click() {
    exercise_pull_restart(false);
}

#[cfg(unix)]
#[test]
#[ignore = "waits for the real minute timer"]
fn clean_worktree_resumes_at_the_next_minute_without_any_event() {
    exercise_pull_restart(true);
}

#[cfg(unix)]
fn exercise_pull_restart(timer: bool) {
    use std::os::unix::fs::PermissionsExt;
    use dispatch_agent::{engine::{Engine, Command as Message}, storage};
    use dispatch::{Network, StoredConfiguration, SyncOutcome, SyncPhase};
    use std::time::{Instant, Duration};
    let p = Place::new();
    let mine = p.at("mine");
    let before = git(&mine, &["rev-parse", "HEAD"]);
    p.commit("theirs", "incoming");
    git(&p.at("theirs"), &["push", "origin", "main"]);
    let target = git(&p.at("theirs"), &["rev-parse", "HEAD"]);
    let store = p.at("state.json");
    let hook = mine.join(".git/hooks/post-merge");
    std::fs::write(&hook, "#!/bin/sh\ncp ../state.json ../interrupted.json\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
    config.repositories.0.push(dispatch::new_repository(p.path("mine"), origin(), main_branch()));
    storage::save(&store, &config).unwrap();
    let start = || {
        let (engine, _) = Engine::start(store.clone(), || {});
        engine.send(Message::Connectivity(Network::Online));
        engine
    };
    let wait = |engine: &Engine, phase: SyncPhase| {
        let start = Instant::now();
        loop {
            let s = engine.snapshot();
            if s.phase(&p.path("mine"), &main_branch()) == phase {
                return s.configuration.repositories.0[0].branches.0[0].state.clone();
            }
            assert!(start.elapsed() < Duration::from_secs(if timer { 80 } else { 15 }), "waiting for {phase:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let engine = start();
    assert_eq!(wait(&engine, SyncPhase::Finished).last_outcome, SyncOutcome::FastForwarded);
    engine.send(Message::Stop);
    let read = |path: &Path| serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap();
    let saved = read(&p.at("interrupted.json"));
    let intent = &saved["repositories"][0]["branches"][0]["pullIntent"];
    assert_eq!(intent["target"], target.trim());
    assert_eq!(intent["base"], before.trim());
    assert!(read(&store)["repositories"][0]["branches"][0]["pullIntent"].is_null());
    std::fs::remove_file(hook).unwrap();
    let restore = || std::fs::write(&store, saved.to_string()).unwrap();
    restore();
    let engine = start();
    assert_eq!(wait(&engine, SyncPhase::Finished).last_outcome, SyncOutcome::UpToDate);
    engine.send(Message::Stop);
    // Reconstruct a pre-merge checkout in the disposable clone.
    git(&mine, &["switch", "--detach", before.trim()]);
    git(&mine, &["branch", "-f", "main", before.trim()]);
    git(&mine, &["switch", "main"]);
    std::fs::write(mine.join("first.txt"), "local changes").unwrap();
    git(&mine, &["add", "first.txt"]);
    std::fs::write(mine.join("first.txt"), "unstaged").unwrap();
    std::fs::write(mine.join("note.txt"), "untracked").unwrap();
    restore();
    let engine = start();
    assert_eq!(wait(&engine, SyncPhase::NeedsAttention { reason: dispatch::PullPauseReason::LocalChanges }), config.repositories.0[0].branches.0[0].state);
    let paused = engine.snapshot();
    assert_eq!(paused.menu.rows.0[0].tone, dispatch::Tone::NeedsYou);
    assert_eq!(paused.menu.rows.0[0].status, dispatch::RepositoryStatus::Blocked);
    assert_eq!(git(&mine, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&mine, &["show", ":first.txt"]), "local changes");
    assert_eq!(std::fs::read_to_string(mine.join("first.txt")).unwrap(), "unstaged");
    assert_eq!(std::fs::read_to_string(mine.join("note.txt")).unwrap(), "untracked");
    git(&mine, &["stash", "push", "--include-untracked"]);
    if !timer {
        // Trigger the same scheduled check immediately in the fast test.
        engine.send(Message::Connectivity(Network::Offline));
        engine.send(Message::Connectivity(Network::Online));
    }
    assert_eq!(wait(&engine, SyncPhase::Finished).last_outcome, SyncOutcome::FastForwarded);
    assert_eq!(git(&mine, &["rev-parse", "HEAD"]), target);
    assert!(read(&store)["repositories"][0]["branches"][0]["pullIntent"].is_null());
    assert_eq!(engine.snapshot().phase(&p.path("mine"), &main_branch()), SyncPhase::Finished);
    engine.send(Message::Stop);
    if !timer {
        git(&mine, &["switch", "--detach", before.trim()]);
        git(&mine, &["branch", "-f", "main", before.trim()]);
        git(&mine, &["switch", "main"]);
        git(&p.at("theirs"), &["push", "origin", "main:other"]);
        git(&mine, &["config", "remote.origin.fetch", "+refs/heads/other:refs/remotes/origin/other"]);
        git(&p.at("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
        restore();
        check_missing_branch(&p, &store);
        assert_eq!(git(&mine, &["rev-parse", "HEAD"]), before);
    }
}

#[cfg(unix)]
#[test]
fn unavailable_clone_retains_its_pull_while_another_push_recovers() {
    use dispatch::{Network, StoredConfiguration, SyncOutcome, SyncPhase};
    use dispatch_agent::{
        engine::{Command as Message, Engine},
        storage,
    };
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    let a = Place::new();
    let b = Place::new();
    a.commit("mine", "outgoing");
    b.commit("theirs", "incoming");
    git(&b.at("theirs"), &["push", "origin", "main"]);
    let store = b.at("state.json");
    let hook = b.at("mine/.git/hooks/post-merge");
    std::fs::write(&hook, "#!/bin/sh\ncp ../state.json ../crash.json\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
    for place in [&a, &b] {
        config.repositories.0.push(dispatch::new_repository(
            place.path("mine"),
            origin(),
            main_branch(),
        ));
    }
    storage::save(&store, &config).unwrap();
    let run = || {
        let (e, _) = Engine::start(store.clone(), || {});
        e.send(Message::Connectivity(Network::Online));
        let t = Instant::now();
        loop {
            let s = e.snapshot();
            if !s.syncing
                && [&a, &b]
                    .iter()
                    .all(|p| s.phase(&p.path("mine"), &main_branch()) == SyncPhase::Finished)
            {
                e.send(Message::Stop);
                return s
                    .configuration
                    .repositories
                    .0
                    .iter()
                    .map(|r| r.branches.0[0].state.last_outcome.clone())
                    .collect::<Vec<_>>();
            }
            assert!(t.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    assert_eq!(run(), vec![SyncOutcome::Pushed, SyncOutcome::FastForwarded]);
    let saved = std::fs::read(b.at("crash.json")).unwrap();
    let read = |s: &[u8]| serde_json::from_slice::<serde_json::Value>(s).unwrap();
    assert!(read(&saved)["repositories"][0]["branches"][0]["pushIntent"].is_object());
    assert!(read(&saved)["repositories"][1]["branches"][0]["pullIntent"].is_object());
    std::fs::write(&store, &saved).unwrap();
    assert_eq!(run(), vec![SyncOutcome::UpToDate, SyncOutcome::UpToDate]);
    let final_json = read(&std::fs::read(&store).unwrap());
    for r in final_json["repositories"].as_array().unwrap() {
        for k in ["pushIntent", "pullIntent"] {
            assert!(r["branches"][0][k].is_null());
        }
    }
    // Restore the interrupted batch with queued work on an unavailable drive.
    std::fs::rename(b.at("mine"), b.at("unmounted")).unwrap();
    let mut checkpoint = read(&saved);
    checkpoint["repositories"][1]["branches"][0]["syncMemory"] = "pendingManual".into();
    std::fs::write(&store, checkpoint.to_string()).unwrap();
    let (engine, _) = Engine::start(store.clone(), || {});
    engine.send(Message::Connectivity(Network::Online));
    let start = Instant::now();
    loop {
        let s = engine.snapshot();
        if !s.syncing && s.phase(&a.path("mine"), &main_branch()) == SyncPhase::Finished {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(20));
    }
    engine.send(Message::Stop);
    let missing = read(&std::fs::read(&store).unwrap());
    assert!(missing["repositories"][0]["branches"][0]["pushIntent"].is_null());
    assert_eq!(
        missing["repositories"][1]["branches"],
        checkpoint["repositories"][1]["branches"]
    );
    std::fs::rename(b.at("unmounted"), b.at("mine")).unwrap();
    let (restored, _) = Engine::start(store.clone(), || {});
    restored.send(Message::Connectivity(Network::Online));
    let start = Instant::now();
    loop {
        let s = restored.snapshot();
        if !s.syncing && s.phase(&b.path("mine"), &main_branch()) == SyncPhase::Finished {
            let row = &s.configuration.repositories.0[1].branches.0[0];
            assert_eq!(row.decision, dispatch::BranchDecision::Tracked);
            assert_eq!(row.state.last_outcome, SyncOutcome::UpToDate);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(20));
    }
    restored.send(Message::Stop);
}

#[cfg(unix)]
fn check_missing_branch(p: &Place, store: &Path) {
    use dispatch::{Network, SyncPhase};
    use dispatch_agent::engine::{Engine, Command as Message};
    let before = git(&p.at("mine"), &["rev-parse", "HEAD"]);
    let (engine, _) = Engine::start(store.to_owned(), || {});
    engine.send(Message::Connectivity(Network::Online));
    let start = std::time::Instant::now();
    while engine.snapshot().phase(&p.path("mine"), &main_branch()) != SyncPhase::MissingWritable {
        assert!(start.elapsed().as_secs() < 15, "{:?}", engine.snapshot());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    engine.send(Message::Stop);
    assert_eq!(git(&p.at("mine"), &["rev-parse", "HEAD"]), before);
    assert!(git(&p.at("mine"), &["ls-remote", "origin", "refs/heads/main"]).is_empty());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(store).unwrap()).unwrap();
    let row = &saved["repositories"][0]["branches"][0];
    assert_eq!(row["remoteHistory"], "paused");
    assert!(row["pushIntent"].is_null() && row["pullIntent"].is_null());
}

#[test]
fn push_does_not_recreate_a_branch_deleted_since_inspection() {
    let p = Place::new();
    p.commit("mine", "pending");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Ahead);
    git(&p.at("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Rejected);
    assert!(git(&p.at("remote.git"), &["branch", "--list", "main"]).is_empty());
}

#[test]
fn push_rejects_a_concurrent_advance_even_when_it_could_fast_forward() {
    let p = Place::new();
    p.commit("mine", "middle");
    p.commit("mine", "pending");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Ahead);
    git(&p.at("mine"), &["push", "origin", "HEAD^:refs/heads/main"]);
    let middle = git(&p.at("mine"), &["rev-parse", "HEAD^"]);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Rejected);
    assert_eq!(git(&p.at("remote.git"), &["rev-parse", "main"]), middle);
}

#[test]
fn creation_does_not_update_a_branch_created_since_inspection() {
    let p = Place::new();
    git(&p.at("mine"), &["switch", "-c", "fresh"]);
    p.commit("mine", "pending");
    let mut g = new_git_impl();
    let branch = Branch("fresh".into());
    assert_eq!(g.fetch(p.path("mine"), origin(), branch.clone()), FetchOutcome::Ahead);
    git(&p.at("theirs"), &["push", "origin", "main:refs/heads/fresh"]);
    assert_eq!(g.push(p.path("mine"), origin(), branch), PushOutcome::Rejected);
    assert_eq!(git(&p.at("remote.git"), &["rev-parse", "fresh"]), git(&p.at("theirs"), &["rev-parse", "main"]));
}

#[test]
fn a_new_local_commit_needs_its_own_inspection() {
    let p = Place::new();
    p.commit("mine", "inspected");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Ahead);
    p.commit("mine", "later");
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Rejected);
    assert_eq!(git(&p.at("remote.git"), &["rev-parse", "main"]), git(&p.at("theirs"), &["rev-parse", "main"]));
}

#[test]
fn changing_the_push_destination_invalidates_the_lease() {
    let p = Place::new();
    git(&p.root, &["clone", "--bare", "remote.git", "other.git"]);
    p.commit("mine", "pending");
    let mut g = new_git_impl();
    assert_eq!(g.fetch(p.path("mine"), origin(), main_branch()), FetchOutcome::Ahead);
    git(&p.at("mine"), &["remote", "set-url", "--push", "origin", "../other.git"]);
    assert_eq!(g.push(p.path("mine"), origin(), main_branch()), PushOutcome::Rejected);
    assert_eq!(git(&p.at("other.git"), &["rev-parse", "main"]), git(&p.at("theirs"), &["rev-parse", "main"]));
}

#[test]
fn checkpoint_failures_defer_transfers_without_recording_git_failures() {
    use dispatch::{Direction, Network, StoredConfiguration};
    use dispatch_agent::{engine::{Command as Message, Engine}, storage};
    for push in [true, false] {
        let p = Place::new();
        let store = p.at("state.json");
        let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
        config.repositories.0.push(dispatch::new_repository(p.path("mine"), origin(), main_branch()));
        config.policy.direction = Direction::PushAndPull;
        storage::save(&store, &config).unwrap();
        if push {
            p.commit("mine", "outgoing");
        } else {
            p.commit("theirs", "incoming");
            git(&p.at("theirs"), &["push", "origin", "main"]);
        }
        let tip = |name| git(&p.at(name), &["rev-parse", "main"]);
        let before = (tip("mine"), tip("remote.git"));
        let blocked = store.with_extension("json.tmp");
        std::fs::create_dir(&blocked).unwrap();
        let (engine, _) = Engine::start(store.clone(), || {});
        engine.send(Message::Connectivity(Network::Online));
        engine.send(Message::SyncNow { path: p.path("mine"), branch: main_branch() });
        let barrier = |direction: Direction| {
            engine.send(Message::SetDirection(direction.clone()));
            let start = std::time::Instant::now();
            while engine.snapshot().configuration.policy.direction != direction {
                assert!(start.elapsed().as_secs() < 15);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        // A rejected edit is a queue barrier without mutating the active policy.
        engine.send(Message::SetDirection(Direction::PushOnly));
        let start = std::time::Instant::now();
        while engine.snapshot().settings_failure.is_none() {
            assert!(start.elapsed().as_secs() < 15);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(engine.snapshot().configuration.policy.direction, Direction::PushAndPull);
        let state = engine.snapshot().configuration.repositories.0[0].branches.0[0].state.clone();
        assert_eq!((tip("mine"), tip("remote.git")), before);
        assert_eq!(state, config.repositories.0[0].branches.0[0].state, "push={push}");
        assert_eq!(engine.snapshot().storage_warning, dispatch::StorageWarning::HideStorageWarning);

        // Make storage writable while the worker still has a pending retry.
        // The next push may checkpoint. A pull must first wait for a successful save.
        std::fs::remove_dir(&blocked).unwrap();
        engine.send(Message::SyncNow { path: p.path("mine"), branch: main_branch() });
        barrier(Direction::PullOnly);
        if push {
            assert_eq!(tip("remote.git"), before.0);
        } else {
            assert_eq!(tip("mine"), before.0);
            let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
            let row = &stored["repositories"][0]["branches"][0];
            assert!(row["pullIntent"].is_null());
            assert_eq!(row["syncMemory"], "pendingSync");
            engine.send(Message::Connectivity(Network::Offline));
            engine.send(Message::Connectivity(Network::Online));
            barrier(Direction::PushAndPull);
            assert_eq!(tip("mine"), before.1);
        }
        engine.send(Message::Stop);
    }
}

#[cfg(unix)]
#[test]
fn killed_worker_recovers_real_transfers() {
    use dispatch_agent::engine::{Command as Message, Engine};
    use dispatch::Network;
    use std::time::Duration;

    // Only this subprocess runs the worker we kill. Never copy or edit its checkpoint.
    if let Some(store) = std::env::var_os("DISPATCH_CRASH_TEST_STORE") {
        let (engine, _) = Engine::start(store.into(), || {});
        engine.send(Message::Connectivity(Network::Online));
        std::thread::sleep(Duration::from_secs(45));
        panic!("worker was never interrupted");
    }
    for push in [true, false] {
        for applied in [false, true] {
            interrupt_transfer(push, applied);
        }
    }
}

#[cfg(unix)]
fn interrupt_transfer(push: bool, applied: bool) {
    use dispatch_agent::{engine::{Command as Message, Engine}, storage};
    use dispatch::{Network, StoredConfiguration, SyncOutcome, SyncPhase};
    use std::os::unix::{fs::PermissionsExt, process::ExitStatusExt};
    use std::time::{Duration, Instant};

    let p = Place::new();
    let mine = p.at("mine");
    let remote = p.at("remote.git");
    let head = |dir: &Path| git(dir, &["rev-parse", "refs/heads/main"]);
    let base = head(&mine);
    let source = if push { "mine" } else { "theirs" };
    p.commit(source, "transfer");
    if !push {
        git(&p.at(source), &["push", "origin", "main"]);
    }
    let target = head(&p.at(source));
    let store = p.at("state.json");
    let mut config = dispatch::launch(StoredConfiguration::NoConfiguration).configuration;
    config.repositories.0.push(dispatch::new_repository(p.path("mine"), origin(), main_branch()));
    storage::save(&store, &config).unwrap();

    // Git has no pre-fast-forward hook. Stop at the merge invocation in that case.
    let barrier = match (push, applied) {
        (true, false) => p.at("mine/.git/hooks/pre-push"),
        (true, true) => p.at("remote.git/hooks/post-receive"),
        (false, true) => p.at("mine/.git/hooks/post-merge"),
        (false, false) => p.at("git"),
    };
    let mut script = String::from("#!/bin/sh\n");
    if !push && !applied {
        script.push_str(r#"is_merge() {
    while [ "$1" = -C ] || [ "$1" = -c ]; do shift 2; done
    [ "$1" = merge ]
}
if ! is_merge "$@"; then PATH="$ORIGINAL_PATH" exec git "$@"; fi
"#);
    }
    script.push_str(r#"touch "$BARRIER/ready"
i=0
while [ "$i" -lt 400 ]; do
    i=$((i+1))
    if test -f "$BARRIER/release"; then break; fi
    sleep 0.05
done
test -f "$BARRIER/release" && touch "$BARRIER/done"
exit 1
"#);
    std::fs::write(&barrier, script).unwrap();
    std::fs::set_permissions(&barrier, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "killed_worker_recovers_real_transfers"])
        .env("DISPATCH_CRASH_TEST_STORE", &store)
        .env("BARRIER", &p.root)
        .env("ORIGINAL_PATH", &path)
        .env("PATH", std::env::join_paths(std::iter::once(p.root.clone()).chain(std::env::split_paths(&path))).unwrap())
        .spawn().unwrap();
    let wait = |name| {
        let start = Instant::now();
        while !p.at(name).exists() && start.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(20));
        }
        p.at(name).exists()
    };
    let ready = wait("ready");
    child.kill().unwrap();
    let status = child.wait().unwrap();
    std::fs::write(p.at("release"), "").unwrap();
    assert_eq!(status.signal(), Some(9));
    assert!(ready && wait("done"), "missed {barrier:?}");
    std::fs::remove_file(barrier).unwrap();
    let intent = if push { "pushIntent" } else { "pullIntent" };
    let pending = || {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
        json["repositories"][0]["branches"][0][intent].is_object()
    };
    assert!(pending());
    assert_eq!(head(if push { &remote } else { &mine }), if applied { target.clone() } else { base });

    let (engine, _) = Engine::start(store.clone(), || {});
    engine.send(Message::Connectivity(Network::Online));
    let start = Instant::now();
    loop {
        let s = engine.snapshot();
        if !s.syncing && s.phase(&p.path("mine"), &main_branch()) == SyncPhase::Finished {
            let expected = if applied { SyncOutcome::UpToDate } else if push { SyncOutcome::Pushed } else { SyncOutcome::FastForwarded };
            assert_eq!(s.configuration.repositories.0[0].branches.0[0].state.last_outcome, expected);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "restart timed out for {intent}, applied={applied}");
        std::thread::sleep(Duration::from_millis(20));
    }
    engine.send(Message::Stop);
    assert!(!pending());
    assert_eq!(head(&mine), target);
    assert_eq!(head(&remote), target);
    assert_eq!(git(&mine, &["status", "--porcelain"]), "");
}

#[test]
fn menu_counts_unpushed_commits_without_contacting_the_remote() {
    let p = Place::new();
    let mine = p.at("mine");
    let git_impl = new_git_impl();
    let count = || git_impl.ahead_counts(&p.path("mine"), &origin(), &[main_branch()]).remove(&main_branch());
    assert_eq!(count(), Some(CommitCount(0)));
    p.commit("mine", "second");
    std::fs::rename(p.at("remote.git"), p.at("away.git")).unwrap();
    assert_eq!(count(), Some(CommitCount(1)));
    p.commit("mine", "third");
    assert_eq!(count(), Some(CommitCount(2)));
    std::fs::rename(p.at("away.git"), p.at("remote.git")).unwrap();
    git(&mine, &["push", "origin", "main"]);
    assert_eq!(count(), Some(CommitCount(0)));
    p.commit("mine", "fourth");
    git(&mine, &["config", "remote.origin.fetch", "+refs/heads/other:refs/remotes/origin/main"]);
    assert_eq!(count(), None, "a custom mapping can point at an unrelated branch");
    git(&mine, &["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
    assert_eq!(count(), Some(CommitCount(1)));
    git(&mine, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(count(), None);
}

#[test]
fn push_once_rechecks_the_remote_without_pulling_or_recreating() {
    use dispatch::{Direction, SyncAttempt, SyncOutcome};
    let p = Place::new();
    let mut git_impl = new_git_impl();
    let mut publish = |direction| git_impl.push_once(p.path("mine"), origin(), main_branch(), direction);
    let head = |dir| git(&p.at(dir), &["rev-parse", "refs/heads/main"]);
    let initial = head("remote.git");
    p.commit("mine", "local");
    assert_eq!(publish(Direction::PushAndPull), SyncAttempt::SkippedScan);
    assert_eq!(head("remote.git"), initial);
    assert!(matches!(publish(Direction::PullOnly), SyncAttempt::Completed { outcome: SyncOutcome::Pushed, .. }));
    assert_eq!(head("remote.git"), head("mine"));
    assert!(matches!(publish(Direction::PullOnly), SyncAttempt::Completed { outcome: SyncOutcome::UpToDate, .. }));
    git(&p.at("theirs"), &["pull", "--ff-only", "origin", "main"]);
    p.commit("theirs", "remote");
    p.commit("mine", "another");
    git(&p.at("theirs"), &["push", "origin", "main"]);
    let local = head("mine");
    assert!(matches!(publish(Direction::PullOnly), SyncAttempt::Completed { outcome: SyncOutcome::Diverged, .. }));
    assert_eq!(head("mine"), local);
    assert_eq!(head("remote.git"), head("theirs"));
    git(&p.at("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
    assert_eq!(publish(Direction::PullOnly), SyncAttempt::SkippedScan);
    assert!(git(&p.at("remote.git"), &["for-each-ref"]).is_empty());
}

#[test]
fn cancelling_a_push_waits_for_remote_evidence() {
    use dispatch::{ManualPushEvent::*, ManualPushState::*, PushObservation::*, manual_push_step};
    let sending = manual_push_step(OfferPush, PressPush);
    let stopping = manual_push_step(sending, StopPush);
    assert_eq!(stopping, StoppingPush);
    for returned in [PushReturned, PushRefused] {
        let checking = manual_push_step(stopping.clone(), returned);
        assert_eq!(checking, CheckingPush);
        let pending = manual_push_step(checking, InspectedPush { observation: CannotInspect });
        assert_eq!(pending, CheckingPush);
        for (observation, expected) in [
            (ContainsTarget, PublicationComplete),
            (AdvancedRemote, PublicationAdvanced),
            (CanAdvance, OfferPush),
            (ChangedTarget, PublicationUnavailable),
            (SplitHistory { ahead: CommitCount(2), behind: CommitCount(1) }, PublicationDiverged),
        ] {
            assert_eq!(manual_push_step(pending.clone(), InspectedPush { observation }), expected);
        }
    }
}

#[test]
fn cancelled_recreation_requires_verified_absence_before_asking_again() {
    use dispatch::{Direction::*, ManualPushEvent::*, ManualPushState::*, PushObservation::*,
        RecreationEvidence::*, RemoteHistory::*, SyncPhase::*, SyncPlan::*,
        confirm_recreation, manual_push_step, recreation_history, remote_phase, remote_plan,
        verify_recreation};

    let stopping = manual_push_step(Publishing, StopPush);
    for returned in [PushReturned, PushRefused] {
        assert_eq!(manual_push_step(stopping.clone(), returned), CheckingPush);
    }
    let unknown = VerifiedPush { observation: CannotInspect };
    assert_eq!(verify_recreation(unknown.clone()), CheckingPush);
    assert_eq!(recreation_history(unknown), KnownRemote);
    let landed = VerifiedPush { observation: ContainsTarget };
    assert_eq!(verify_recreation(landed.clone()), PublicationComplete);
    assert_eq!(recreation_history(landed), KnownRemote);
    let decision = verify_recreation(VerifiedAbsent);
    assert_eq!(decision, RecreationDecision);
    assert_eq!(manual_push_step(decision, PressPush), RecreationDecision);
    let history = recreation_history(VerifiedAbsent);
    assert_eq!(history, AwaitingChoice);
    for plan in [QueuedManual, QueuedSync, QueuedRetry] {
        assert_eq!(remote_plan(history.clone(), plan), StandBy);
    }
    for direction in [PushOnly, PushAndPull] {
        assert_eq!(remote_phase(history.clone(), direction.clone(), Idle), MissingWritable);
        assert_eq!(confirm_recreation(history.clone(), direction), RecreationApproved);
    }
    assert_eq!(confirm_recreation(history, PullOnly), AwaitingChoice);
}
