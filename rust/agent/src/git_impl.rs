// Written by buttermilk-rust from dispatch.bm, once: yours from now on.
// Implement the contract `Git`, dispatch::Git: Buttermilk calls it, and you decide what it does. Keep what each operation promises and assumes: its trait says what.
//
// Git retains user credential helpers and SSH identities. All sync commands are
// non-interactive. Third-party agents and custom commands control their own UI.
// Network operations are bounded by NETWORK_TIMEOUT.

mod relocation;
mod recovery;
mod address;
pub use address::DestinationInspection;
mod access;
use access::AccessLedger;
pub use access::AccessIssue;
#[path = "split_fetch.rs"]
mod split_fetch;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use dispatch::{
    Branch, CheckedOut, CommitCount, FastForwardOutcome, FetchOutcome, Head, Inspection, LocalBranch, LocalBranches, LocalState, PushOutcome,
    Remote, RemoteList, RemotePresence, RepositoryPath, TrackedRepositories,
};

/// How long a fetch or a push may take before it counts as unreachable.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);

pub struct GitImpl {
    pub(crate) disconnected: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) publications: crate::notifications_impl::Publications,
    pub(crate) cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) offers: std::collections::HashMap<crate::sync_work::Key, crate::engine::ManualRow>,
    access: std::cell::RefCell<AccessLedger>,
    pub(crate) failed_push: std::collections::HashMap<(RepositoryPath,Remote),Branch>,
    pub(crate) verified_push: Option<(RepositoryPath,Remote)>,
    pub(crate) allow_login: Option<(RepositoryPath,Remote)>,
    git: String,
    journal: Option<recovery::Journal>,
    inspection: Option<recovery::InspectedBranch>,
}

/// The implementation `main` and the promises' tests use.
pub fn new_git_impl() -> GitImpl {
    GitImpl { disconnected:Default::default(), publications:Default::default(), offers: Default::default(), cancel: None, access: Default::default(), failed_push:Default::default(),verified_push:None,allow_login:None, git: "git".to_string(), journal: None, inspection: None }
}

// Resolve the directory at selection time. Device and inode are never persisted.
#[cfg(unix)]
pub(crate) fn directory_id(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let info = std::fs::metadata(path).ok()?;
    info.is_dir().then(|| (info.dev(), info.ino()))
}

#[cfg(not(unix))]
pub(crate) fn directory_id(path: &str) -> Option<std::path::PathBuf> {
    let resolved = std::fs::canonicalize(path).ok()?;
    resolved.is_dir().then_some(resolved)
}

/// Present aliases of a known folder to Buttermilk under its stored path.
/// Unresolved paths still go through the model's exact comparison and Git inspection.
pub(crate) fn selected_path(repositories: &TrackedRepositories, selected: RepositoryPath) -> RepositoryPath {
    let Some(id) = directory_id(&selected.0) else { return selected };
    for row in &repositories.0 {
        let path = &row.repository.path;
        if *path == selected || directory_id(&path.0).as_ref() == Some(&id) {
            return path.clone();
        }
    }
    selected
}

/// What a `git` run gave back.
struct Run {
    ok: bool,
    stdout: String,
    stderr: String,
}

impl GitImpl {
    fn command(&self, dir: &str, args: &[&str]) -> Command {
        self.command_mode(dir,args,false)
    }

    fn command_mode(&self,dir:&str,args:&[&str],interactive:bool)->Command {
        let mut c = Command::new(&self.git);
        // Disable Git's own prompts without disabling stored credentials. Older Git
        // can still call core.askPass when only terminal prompting is disabled.
        c.arg("-C").arg(dir).args(["-c", if interactive {"credential.interactive=true"} else {"credential.interactive=false"}]).args(args);
        c.env("GIT_ASKPASS", "/usr/bin/false")
            .env("SSH_ASKPASS", "/usr/bin/false")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "false")
            .env("GH_PROMPT_DISABLED", "1");
        c.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C");
        if std::env::var_os("GIT_SSH_COMMAND").is_none() && std::env::var_os("GIT_SSH").is_none() && !self.configured(dir, "core.sshCommand") {
            c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        c.stdin(Stdio::null());
        c
    }

    /// A missing exact local ref is distinct from a Git inspection failure.
    pub fn missing_local_branch(&self, path: &RepositoryPath, branch: &Branch) -> bool {
        self.command(&path.0, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{}", branch.0)])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.code() == Some(1))
    }

    fn configured(&self, dir: &str, key: &str) -> bool {
        Command::new(&self.git)
            .arg("-C")
            .arg(dir)
            .args(["config", "--get", key])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// Runs `git` in `dir`; a local command, which finishes quickly.
    fn run(&self, dir: &str, args: &[&str]) -> Run {
        match self.command(dir, args).output() {
            Ok(o) => Run {
                ok: o.status.success(),
                stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            },
            Err(e) => Run { ok: false, stdout: String::new(), stderr: e.to_string() },
        }
    }

    pub(crate) fn auth_route(&self,path:&RepositoryPath,remote:&Remote,write:bool)->dispatch::AuthRoute {
        // Only an explicitly configured Git Credential Manager can launch a
        // browser here. SSH, gh and unrecognized helpers use the Terminal path.
        let args:&[&str]=if write {&["remote","get-url","--push","--",&remote.0]} else {&["remote","get-url","--",&remote.0]};
        let url=self.run(&path.0,args);
        if url.ok && url.stdout.starts_with("https://") {
            let helpers=self.run(&path.0,&["config","--get-all","credential.helper"]);
            if helpers.ok && matches!(helpers.stdout.trim(),"manager"|"manager-core"|
                "/usr/local/bin/git-credential-manager"|"/opt/homebrew/bin/git-credential-manager") {
                return dispatch::AuthRoute::ProviderAvailable
            }
        }
        dispatch::AuthRoute::TerminalRequired
    }

    pub(crate) fn verify_access(&self,path:&RepositoryPath,remote:&Remote,interactive:bool)->dispatch::AuthEvent {
        use dispatch::AuthEvent::*;
        let Some(r)=self.transport(&path.0,remote,&["ls-remote","--",&remote.0, "HEAD"],interactive) else{return AuthUnsuccessful};
        if r.ok {return AuthVerified}
        if interactive && r.stderr.lines().any(|l|matches!(l.trim().to_ascii_lowercase().as_str(),
            "fatal: user cancelled dialog."|"fatal: user canceled dialog."|"fatal: user cancelled authentication."|"fatal: user canceled authentication.")) {
            return AuthCancelled
        }
        AuthUnsuccessful
    }

    /// Runs `git` in `dir` over the network: stopped after NETWORK_TIMEOUT, which is `None`.
    fn run_network(&self, dir: &str, remote: &Remote, args: &[&str]) -> Option<Run> {
        let interactive=args.first()==Some(&"push") && self.allow_login.as_ref().is_some_and(|(p,r)|p.0==dir && r==remote);
        self.transport(dir,remote,args,interactive)
    }

    fn transport(&self,dir:&str,remote:&Remote,args:&[&str],interactive:bool)->Option<Run>{
        let stopped = || self.cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire));
        let operation = network_operation(args.first().copied());
        if stopped() {
            crate::platform_log::record(&format!("git.transport operation={operation} result=cancelled"));
            return None;
        }
        // Capture the destination before invoking Git. A URL edit during a
        // request must not attach the old response to the replacement.
        let endpoint = self.remote_endpoint(dir, remote);
        let mut cmd = self.command_mode(dir, args,interactive);
        if interactive {
            cmd.env("GCM_INTERACTIVE","true");
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let mut child = match cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(child) => child,
            Err(error) => {
                crate::platform_log::record(&format!(
                    "git.transport operation={operation} result=spawn_failed kind={:?}", error.kind()
                ));
                return None;
            }
        };
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if !stopped() && start.elapsed() < NETWORK_TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
                result => {
                    let reason = if result.is_err() {
                        "wait_failed"
                    } else if stopped() {
                        "cancelled"
                    } else {
                        "timeout"
                    };
                    crate::platform_log::record(&format!("git.transport operation={operation} result={reason}"));
                    #[cfg(unix)]
                    if matches!(child.try_wait(), Ok(None)) {
                        let _ = Command::new("/bin/kill").args(["-TERM", "--", &format!("-{}", child.id())]).status();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let o = match child.wait_with_output() {
            Ok(output) => output,
            Err(error) => {
                crate::platform_log::record(&format!(
                    "git.transport operation={operation} result=output_failed kind={:?}", error.kind()
                ));
                return None;
            }
        };
        let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
        let cause = if o.status.success() { None } else { access_cause(&stderr) };
        if !o.status.success() || operation == "access_read" {
            let result = if o.status.success() { "ok" } else { transport_failure(&stderr, cause.as_ref()) };
            crate::platform_log::record(&format!(
                "git.transport operation={operation} result={result} exit_code={:?} elapsed_ms={}",
                o.status.code(), start.elapsed().as_millis(),
            ));
        }
        self.access.borrow_mut().observe(dir, remote, args.first() == Some(&"push"), o.status.success(), cause, endpoint);
        Some(Run {
            ok: o.status.success(),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr,
        })
    }

    /// Run in the worker's branch batch. The push consumes this exact inspection
    /// and checks both ancestry and the advertised tip again via its lease.
    pub fn push_once(&mut self, path: RepositoryPath, remote: Remote, branch: Branch, direction: dispatch::Direction) -> dispatch::SyncAttempt {
        use dispatch::{Git, PublicationTarget};
        let key = (path.clone(), branch.clone());
        let fresh = self.fetch(path.clone(), remote.clone(), branch.clone());
        let target = if self.advertised_tip(&key).is_some() {
            PublicationTarget::ExistingTarget
        } else {
            PublicationTarget::AbsentTarget
        };
        let result = dispatch::push_once(self, path, remote, branch, direction, fresh, target);
        self.inspection = None;
        result
    }

    /// A local menu observation only. A remote-tracking ref is never a push lease.
    /// Skip custom mappings rather than interpreting an unrelated or stale ref.
    pub fn ahead_counts(&self, path: &RepositoryPath, remote: &Remote, branches: &[Branch])
        -> std::collections::HashMap<Branch, CommitCount>
    {
        self.routed_counts(path, remote, &branches.iter().map(|b| (b.clone(), b.clone())).collect::<Vec<_>>())
    }

    pub fn routed_counts(&self, path: &RepositoryPath, remote: &Remote, branches: &[(Branch, Branch)])
        -> std::collections::HashMap<Branch, CommitCount>
    {
        let dir = &path.0;
        let mut counts = std::collections::HashMap::new();
        if branches.is_empty() || !self.repository_root(dir) { return counts; }
        let mapping = self.run(dir, &["config", "--get-all", &format!("remote.{}.fetch", remote.0)]);
        let standard = format!("+refs/heads/*:refs/remotes/{}/*", remote.0);
        if !mapping.ok || mapping.stdout.trim_end() != standard { return counts; }
        let shallow = self.run(dir, &["rev-parse", "--is-shallow-repository"]);
        if !shallow.ok || shallow.stdout.trim() != "false" { return counts; }
        for (branch, target) in branches {
            let range = format!("refs/remotes/{}/{}..refs/heads/{}", remote.0, target.0, branch.0);
            // Reading a partial clone must never prompt for credentials or fetch missing objects.
            let Ok(out) = self.command(dir, &["rev-list", "--count", &range, "--"])
                .env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "").output() else { continue };
            if !out.status.success() || !out.stderr.is_empty() { continue; }
            if let Ok(n) = String::from_utf8_lossy(&out.stdout).trim().parse::<i32>() {
                counts.insert(branch.clone(), CommitCount(n));
            }
        }
        counts
    }

    fn repository_root(&self, dir: &str) -> bool {
        let Some(id) = directory_id(dir) else { return false };
        let top = self.run(dir, &["rev-parse", "--show-toplevel"]);
        top.ok && directory_id(top.stdout.trim_end_matches('\n')) == Some(id)
    }

    // Git resolves branch.*.merge, pushRemote, remote.pushDefault and push refspecs.
    pub(crate) fn configured_route(&self, path: &RepositoryPath, branch: &Branch) -> Result<Option<dispatch::PeriodRoute>, ()> {

        let name = format!("refs/heads/{}", branch.0);
        let format = "--format=%(refname)%00%(upstream:remotename)%00%(upstream:remoteref)%00%(push:remotename)%00%(push:remoteref)";
        let result = self.run(&path.0, &["for-each-ref", format, &name]);
        if !result.ok || !result.stderr.is_empty() { return Err(()); }
        let line = result.stdout.lines().find(|l| l.split('\0').next() == Some(name.as_str())).ok_or(())?;
        self.parse_route(path, line)
    }

    pub(crate) fn inventory(&self, path: &RepositoryPath) -> Result<dispatch::Inventory, ()> {
        let format = "--format=%(refname)%00%(upstream:remotename)%00%(upstream:remoteref)%00%(push:remotename)%00%(push:remoteref)";
        let result = self.run(&path.0, &["for-each-ref", format, "refs/heads/"]);
        if !result.ok || !result.stderr.is_empty() { return Err(()); }
        let mut rows = Vec::new();
        for line in result.stdout.lines() {
            let name = line.split_once('\0').ok_or(())?.0.strip_prefix("refs/heads/").ok_or(())?;
            let binding = match self.parse_route(path, line)? {
                None => dispatch::Binding::Unassigned,
                Some(route) => dispatch::Binding::BoundRoute { pull: route.pull, push: route.push },
            };
            rows.push(dispatch::InventoryRow { branch: Branch(name.into()), binding });
        }
        Ok(dispatch::Inventory(rows))
    }

    fn parse_route(&self, path: &RepositoryPath, line: &str) -> Result<Option<dispatch::PeriodRoute>, ()> {
        use dispatch::{Endpoint, PeriodRoute};
        let mut fields = line.split('\0');
        let name = fields.next().ok_or(())?;
        let source = fields.next().ok_or(())?;
        let upstream = fields.next().ok_or(())?;
        let destination = fields.next().ok_or(())?;
        let publish = fields.next().ok_or(())?;
        if source.is_empty() && upstream.is_empty() && publish.is_empty() { return Ok(None); }
        let destination = if destination.is_empty() { source } else { destination };
        let target = if !publish.is_empty() { publish } else if source == destination { upstream } else { name };
        let endpoint = |remote: &str, reference: &str| {
            if remote == "." || remote.is_empty() || remote.starts_with('-') { return Err(()); }
            let short = reference.strip_prefix("refs/heads/").ok_or(())?;
            if !self.run(&path.0, &["check-ref-format", reference]).ok { return Err(()); }
            Ok(Endpoint { remote: Remote(remote.into()), branch: Branch(short.into()) })
        };
        let push = endpoint(destination, target)?;
        let pull = if source.is_empty() && upstream.is_empty() { push.clone() } else { endpoint(source, upstream)? };
        Ok(Some(PeriodRoute { pull, push }))
    }

    pub(crate) fn remotes(&self, dir: &str) -> Option<Vec<String>> {
        let r = self.run(dir, &["remote"]);
        if !r.ok || !r.stderr.is_empty() { return None; }
        Some(r.stdout.lines().map(String::from).collect())
    }

    // Only a complete scan can establish that a branch disappeared. Git may
    // return success with a warning when it skipped a broken reference.
    pub(crate) fn scan_local(&self, dir: &str, remote: &Remote) -> Option<LocalState> {
        if !self.repository_root(dir) { return None; }
        let trees = self.run(dir, &["worktree", "list", "--porcelain", "-z"]);
        if !trees.ok || !trees.stderr.is_empty() || !trees.stdout.starts_with("worktree ") { return None; }
        let checked: std::collections::HashSet<_> = trees.stdout.split('\0')
            .filter_map(|line| line.strip_prefix("branch refs/heads/")).collect();
        let refs = self.run(dir, &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"]);
        if !refs.ok || !refs.stderr.is_empty() || refs.stdout.contains('\u{fffd}') { return None; }
        let branches = refs.stdout.lines().map(|name| LocalBranch {
            branch: Branch(name.to_owned()),
            checked_out: if checked.contains(name) { CheckedOut::InWorktree } else { CheckedOut::NotCheckedOut },
        }).collect();
        let remote = if self.remotes(dir)?.contains(&remote.0) { RemotePresence::RemotePresent } else { RemotePresence::RemoteMissing };
        Some(LocalState { branches: LocalBranches(branches), remote })
    }
}

impl GitImpl {
    /// Fetches the remote, then compares the branch with the remote's copy of it. A branch the
    /// remote does not have is ahead, so the push creates it there. A diverged branch comes with
    /// its counts: the commits only the local branch has (ahead) and those only the remote's
    /// copy has (behind), the left and right counts of `rev-list --left-right`.
    fn inspect_for_sync(&mut self, path: RepositoryPath, remote: Remote, branch: Branch) -> FetchOutcome {
        self.inspection = None;
        if self.access.borrow().blocked(&path, &branch) { return FetchOutcome::VerificationUnknown; }
        let dir = path.0.as_str();
        let key = (path.clone(), branch.clone());
        if self.journal.is_some() {
            if let Some(review) = self.destination_changed(&key, &remote) {
                self.resolve(key);
                return review;
            }
        }
        if let Some(result) = self.check_restoration(&key, &remote) { return result; }
        if let Some(route) = self.route(&key).cloned() {
            if route.push.remote != remote || !self.run(dir, &["check-ref-format", &format!("refs/heads/{}", route.push.branch.0)]).ok {
                return FetchOutcome::PushReview;
            }
            if route.pull != route.push { return self.inspect_split(&key, &route); }
        }
        let fetched = self.run_network(dir, &remote, &["fetch", "--quiet", "--prune", &remote.0]);
        // Inspect after fetching so a ref removed during fetch cannot be
        // mistaken for a current tip. A narrow fetch rule can fail on deletion.
        if self.access.borrow().blocked(&path, &branch) { return FetchOutcome::VerificationUnknown; }
        if fetched.is_some() {
            if let Some(result) = self.inspect_branch(&key, &remote) { return result; }
        }
        if !fetched.is_some_and(|r| r.ok) {
            self.inspection = None;
            return FetchOutcome::FetchUnreachable;
        }
        if let Some(result) = self.pull_recovery(&(path.clone(), branch.clone()), &remote) {
            return result;
        }
        if let Some(result) = self.recovery(&(path.clone(), branch.clone()), &remote) {
            return result;
        }
        let Some(theirs) = self.advertised_tip(&key) else { return FetchOutcome::FetchUnreachable };
        let ours = format!("refs/heads/{}", branch.0);
        self.compare_tips(dir, &ours, theirs)
    }

}

impl dispatch::Git for GitImpl {
    fn fetch(&mut self, path: RepositoryPath, remote: Remote, branch: Branch) -> FetchOutcome {
        let key=(path.clone(),branch.clone());
        self.publications.lock().unwrap_or_else(|e|e.into_inner()).remove(&key);
        let result = self.inspect_for_sync(path.clone(), remote.clone(), branch.clone());
        // Split routes and restoration can also fail after the first fetch.
        // Keep the model on its non-transferring path without spending a retry.
        if self.access.borrow().blocked(&path, &branch) {
            self.inspection = None;
            FetchOutcome::VerificationUnknown
        } else {
            if result == FetchOutcome::UpToDate && let Some(tip) = self.advertised_tip(&key).map(str::to_owned) {
                self.confirm_commit(&key, dispatch::SyncOutcome::UpToDate, &tip);
            }
            if self.cancel.is_none() {
                self.capture_manual(&key,&result);
                if let Some(row) = self.offers.get(&key) {
                    let count = if row.direction == dispatch::Direction::PullOnly { row.count } else { None };
                    self.publications.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (remote, count));
                }
            }
            result
        }
    }

    /// The explicit lease is bound to this ref and this inspection, never
    /// to a remote-tracking ref that a background fetch could advance.
    fn push(&mut self, path: RepositoryPath, remote: Remote, branch: Branch) -> PushOutcome {
        let key = (path.clone(), branch.clone());
        let (commit, expected) = match self.prepare_push(&key, &remote) {
            Ok(pair) => pair,
            Err(outcome) => return outcome,
        };
        let target = format!("refs/heads/{}", self.push_branch(&key).0);
        let lease = format!("--force-with-lease={target}:{expected}");
        let spec = format!("{commit}:{target}");
        let outcome = match self.run_network(&path.0, &remote, &["push", "--porcelain", "--no-follow-tags", &lease, "--", &remote.0, &spec]) {
            None => PushOutcome::Unreachable,
            Some(r) if r.ok => {
                self.verified_push=Some((path.clone(),remote.clone()));
                self.failed_push.remove(&(path.clone(),remote.clone()));
                if r.stdout.lines().any(|l| l.starts_with('=')) { PushOutcome::NothingToPush } else { PushOutcome::Pushed }
            }
            Some(r) => {
                let reply = if access_cause(&r.stderr).is_some() {
                    self.failed_push.insert((path.clone(),remote.clone()),branch.clone());
                    dispatch::PushAuthenticationReply::ConfirmedAccessRefusal
                } else {
                    dispatch::PushAuthenticationReply::NoRecordedRefusal
                };
                let output = if r.stdout.trim().is_empty() {
                    dispatch::PushOutputEvidence::NoPushOutput
                } else {
                    dispatch::PushOutputEvidence::HasPushOutput
                };
                if dispatch::refused_push_checkpoint(reply, output)
                    == dispatch::RefusedPushCheckpoint::ClearRefusedPushCheckpoint
                {
                    self.clear_refused_push_checkpoint(&key);
                }
                if r.stdout.lines().any(|l| l.starts_with('!')) || r.stderr.contains("[rejected]") {
                    PushOutcome::Rejected
                } else {
                    PushOutcome::Unreachable
                }
            }
        };
        if self.access.borrow().blocked(&path, &branch) { return PushOutcome::PushDeferred; }
        if self.cancel.is_none() && matches!(outcome, PushOutcome::Pushed | PushOutcome::NothingToPush) {
            self.confirm_commit(&key, dispatch::SyncOutcome::Pushed, &commit);
        }
        if self.cancel.is_none() && outcome != PushOutcome::Unreachable { self.resolve(key); }
        outcome
    }

    /// Moves the branch to the remote's copy, only forward. A branch checked out in a worktree
    /// is fast-forwarded there, so its files follow; one checked out nowhere has only its ref
    /// moved. Local changes that the fast-forward would overwrite block it.
    fn fast_forward(&mut self, path: RepositoryPath, remote: Remote, branch: Branch) -> FastForwardOutcome {
        let dir = path.0.as_str();
        let key = (path.clone(), branch.clone());
        let (remote, source) = self.route(&key).map(|r| (r.pull.remote.clone(), r.pull.branch.clone())).unwrap_or((remote, branch.clone()));
        let theirs = format!("refs/remotes/{}/{}", remote.0, source.0);
        let ours = format!("refs/heads/{}", branch.0);
        if self.pull_paused(&key) { return FastForwardOutcome::PullDeferred; }
        let old = self.run(dir, &["rev-parse", "--verify", &ours]);
        let new = self.run(dir, &["rev-parse", "--verify", self.advertised_tip(&key).unwrap_or(&theirs)]);
        let Some(checkout) = self.checkout(&key) else { return FastForwardOutcome::BlockedByLocalChanges };
        let (base, target) = (old.stdout.trim(), new.stdout.trim());
        if !old.ok || !new.ok || !self.run(dir, &["merge-base", "--is-ancestor", base, target]).ok
        {
            return FastForwardOutcome::BlockedByLocalChanges;
        }
        if self.record_pull(&key, &remote, base, target, &checkout).is_none() {
            return if self.deferred(&key) { FastForwardOutcome::PullDeferred } else { FastForwardOutcome::BlockedByLocalChanges };
        }
        let applied = match checkout {
            Some(at) => {
                let head = self.run(&at, &["symbolic-ref", "-q", "HEAD"]);
                let tip = self.run(&at, &["rev-parse", "--verify", "HEAD"]);
                head.ok && head.stdout.trim() == ours && tip.ok && tip.stdout.trim() == base
                    && self.run(&at, &["merge", "--ff-only", "--no-autostash", "--no-overwrite-ignore", "--quiet", target]).ok
            }
            None => {
                let message = format!("dispatch: fast-forward {} to {}", branch.0, theirs);
                self.run(dir, &["update-ref", "-m", &message, &ours, target, base]).ok
            }
        };
        if applied {
            self.confirm_commit(&key, dispatch::SyncOutcome::FastForwarded, target);
            self.resolve(key);
            FastForwardOutcome::FastForwarded
        } else {
            FastForwardOutcome::BlockedByLocalChanges
        }
    }

    /// Whether the folder is the top of a Git repository, its remotes, and what is checked out.
    fn inspect(&mut self, path: RepositoryPath) -> Inspection {
        let dir = path.0.as_str();
        if !self.repository_root(dir) { return Inspection::NotARepository; }
        let remotes = self.remotes(dir).unwrap_or_default();
        if remotes.is_empty() {
            return Inspection::NoRemote;
        }
        let head = self.run(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
        let head = if head.ok {
            Head::OnBranch { branch: Branch(head.stdout.trim().to_string()) }
        } else {
            Head::Detached
        };
        Inspection::Repository { head, remotes: RemoteList(remotes.into_iter().map(Remote).collect()) }
    }

    /// Every local branch, and whether a worktree has it checked out; and whether the remote is
    /// still there.
    fn local(&mut self, path: RepositoryPath, remote: Remote) -> LocalState {
        if let Some(local) = self.scan_local(&path.0, &remote) {
            if let Some(j) = &mut self.journal {
                j.work.missing_local.retain(|(p,b)| *p != path || !local.branches.0.iter().any(|r| r.branch == *b));
            }
            return local;
        }
        self.skip_repository(path);
        LocalState { branches: LocalBranches(Vec::new()), remote: RemotePresence::LocalUnavailable }
    }
}


// Only network addresses have displayable hosts. Strip user info, query and fragment.
fn display_address(value: &str) -> Option<String> {
    let value = value.split(['?', '#']).next()?;
    let (host, project) = if let Some((scheme, address)) = value.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") { return None; }
        address.split_once('/')?
    } else {
        value.split_once(':')?
    };
    let host = host.rsplit('@').next()?;
    if host.is_empty() || host.contains('/') || project.contains('@') { return None; }
    Some(format!("{host}/{}", project.trim_end_matches(".git")))
}

#[test]
fn remote_address_omits_credentials() {
    assert_eq!(display_address("https://user:secret@example.org/team/notes.git?token=test").as_deref(), Some("example.org/team/notes"));
    assert_eq!(display_address("git@example.org:team/notes.git").as_deref(), Some("example.org/team/notes"));
    assert_eq!(display_address("../notes.git"), None);
}

#[cfg(test)]
mod access_cases {
    use super::*;
    use dispatch::AccessCause::*;
    #[test]
    fn missing_credentials_are_not_rejections_or_network_errors() {
        for msg in [
            "fatal: unable to get password from user",
            "fatal: could not read Username for 'https://example.invalid': terminal prompts disabled",
            "fatal: could not read Password for 'https://user@example.invalid': terminal prompts disabled",
            "fatal: Cannot prompt because user interactivity has been disabled.",
        ] {
            assert_eq!(access_cause(msg), Some(MissingCredentials), "{msg}");
        }
        for msg in ["Host key verification failed.", "fatal: could not read from remote repository",
            "fatal: could not read Username for 'url': connection reset", "remote: fatal: unable to get password from user"] {
            assert_eq!(access_cause(msg), None);
        }
        assert_eq!(access_cause("git@host: Permission denied (publickey,password)."), Some(FailedAuthentication));
        assert_eq!(access_cause("fatal: unable to get password from user\nremote: Invalid username or token."), Some(FailedAuthentication));
        assert_eq!(access_cause("remote: Write access to repository not granted.\nfatal: unable to get password from user"), Some(DeniedRemote));
    }

    #[cfg(unix)]
    #[test]
    fn background_git_suppresses_prompts_but_uses_available_helpers() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("dispatch-prompt-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        use std::os::unix::fs::PermissionsExt;
        let prompt = root.join("askpass");
        std::fs::write(&prompt, "#!/bin/sh\ntouch prompt-marker\nexit 1\n").unwrap();
        std::fs::set_permissions(&prompt, std::fs::Permissions::from_mode(0o700)).unwrap();
        let git = new_git_impl();
        let fill = |helper: &str| {
            let mut child = git.command(root.to_str().unwrap(), &[
                "-c", "credential.helper=", "-c", helper,
                "-c", &format!("core.askPass={}", prompt.display()),
                "credential", "fill",
            ]).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
                .env_remove("GIT_CONFIG_PARAMETERS").env_remove("GIT_CONFIG_COUNT")
                .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap())
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(b"protocol=https\nhost=example.invalid\n\n").unwrap();
            child.wait_with_output().unwrap()
        };
        let missing = fill("credential.helper=");
        let prompted = root.join("prompt-marker").exists();
        let found = fill(concat!(
            "credential.helper=!f() { ",
            "test \"$GCM_INTERACTIVE\" = false && test \"$GH_PROMPT_DISABLED\" = 1 && ",
            "test \"$GIT_TERMINAL_PROMPT\" = 0 && test \"$SSH_ASKPASS_REQUIRE\" = never && ",
            "test \"$GIT_ASKPASS\" = /usr/bin/false && test \"$SSH_ASKPASS\" = /usr/bin/false || exit 1; ",
            "echo username=test; echo password=fixture; }; f"
        ));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!prompted, "Git launched an askpass program");
        assert!(!missing.status.success());
        assert_eq!(access_cause(&String::from_utf8_lossy(&missing.stderr)), Some(MissingCredentials));
        assert!(found.status.success());
        assert!(String::from_utf8_lossy(&found.stdout).contains("password=fixture"));
    }


    #[test]
    fn classify_only_explicit_git_access_evidence() {
        assert_eq!(access_cause("remote: Your token has expired.\nfatal: Authentication failed for 'url'"), Some(ExpiredCredential));
        assert_eq!(access_cause("fatal: Authentication failed for 'url'"), Some(FailedAuthentication));
        assert_eq!(access_cause("git@host: Permission denied (publickey)."), Some(FailedAuthentication));
        assert_eq!(access_cause("remote: Write access to repository not granted."), Some(DeniedRemote));
        assert_eq!(access_cause("ERROR: Permission to team/project.git denied to user."), Some(DeniedRemote));
        for msg in ["HTTP 403", "fatal: could not read from remote repository", "remote: Repository not found.",
            "fatal: cannot lock ref: Permission denied", "! [rejected] non-fast-forward",
            "fatal: unable to access 'url': Could not resolve host", "error: certificate has expired"] {
            assert_eq!(access_cause(msg), None, "{msg}");
        }
    }
}

/// Only classify the transport diagnostic. Never retain its message, URL or account.
// These labels are deliberately independent of repository paths, remote URLs and raw stderr.
fn network_operation(command: Option<&str>) -> &'static str {
    match command {
        Some("ls-remote") => "access_read",
        Some("fetch") => "fetch",
        Some("push") => "push",
        _ => "other",
    }
}

fn transport_failure(stderr: &str, cause: Option<&dispatch::AccessCause>) -> &'static str {
    use dispatch::AccessCause::*;
    match cause {
        Some(MissingCredentials) => return "missing_credentials",
        Some(FailedAuthentication) => return "authentication_failed",
        Some(ExpiredCredential) => return "expired_credential",
        Some(DeniedRemote) => return "remote_denied",
        None => {}
    }
    let stderr = stderr.to_ascii_lowercase();
    if stderr.contains("host key verification failed") {
        "ssh_host_key_verification_failed"
    } else if stderr.contains("could not resolve host") || stderr.contains("could not resolve hostname") {
        "name_resolution_failed"
    } else if stderr.contains("connection refused") {
        "connection_refused"
    } else if stderr.contains("connection timed out") || stderr.contains("operation timed out") {
        "connection_timed_out"
    } else {
        "command_failed"
    }
}

#[test]
fn transport_logs_classify_without_copying_remote_diagnostics() {
    for (diagnostic, expected) in [
        ("git@private.example: Permission denied (publickey).", "authentication_failed"),
        ("Host key verification failed.", "ssh_host_key_verification_failed"),
        ("ssh: Could not resolve hostname private.example: Unknown host", "name_resolution_failed"),
        ("fatal: unable to access 'https://user:secret@private.example/repo': Failed to connect", "command_failed"),
    ] {
        assert_eq!(transport_failure(diagnostic, access_cause(diagnostic).as_ref()), expected);
    }
    assert_eq!(network_operation(Some("ls-remote")), "access_read");
}

fn access_cause(stderr: &str) -> Option<dispatch::AccessCause> {
    use dispatch::AccessCause::*;
    let mut cause = None;
    for line in stderr.lines() {
        let line = line.trim().to_ascii_lowercase();
        let message = line.strip_prefix("remote: ").unwrap_or(&line);
        if ["your token has expired", "token has expired", "your personal access token has expired",
            "access token expired", "your ssh key has expired", "your password has expired",
            "your credentials have expired"].contains(&message.trim_end_matches(['.', '!'])) {
            return Some(ExpiredCredential);
        }
        // Missing credentials are weaker evidence than explicit server rejection.
        if line == "fatal: unable to get password from user"
            || line == "fatal: cannot prompt because user interactivity has been disabled."
            || ((line.starts_with("fatal: could not read username for ")
                || line.starts_with("fatal: could not read password for "))
                && line.ends_with(": terminal prompts disabled"))
        {
            cause.get_or_insert(MissingCredentials);
        }
        if message == "write access to repository not granted."
            || message == "you are not allowed to push code to this project."
            || (message.starts_with("error: permission to ") && message.contains(" denied to ")) {
            cause = Some(DeniedRemote);
        } else if line.starts_with("fatal: authentication failed for ")
            || line.split_once(": permission denied (").is_some_and(|(_, methods)| {
                methods.strip_suffix(").").is_some_and(|list| list.split(',').any(|m|
                    matches!(m, "publickey" | "password" | "keyboard-interactive")))
            })
            || message.starts_with("http basic: access denied")
            || message.starts_with("invalid username or token") {
            if cause != Some(DeniedRemote) { cause = Some(FailedAuthentication); }
        }
    }
    cause
}

#[cfg(test)]
mod access_flow {
    use super::*;
    use dispatch::*;
    #[test]
    fn access_cases_scope_pause_and_recover_without_conflating_read_and_write() {
        let mut ledger = AccessLedger::default();
        let path = RepositoryPath("notes".into());
        let origin = Remote("origin".into());
        let row = |repo: &str, name: &str, remote: &str, direction| BranchAccess {
            path: RepositoryPath(repo.into()), branch: Branch(name.into()), decision: BranchDecision::Tracked, direction,
            pull: EndpointAccess::Unidentified, push: EndpointAccess::Identified { scope: CredentialScope("shared".into()) },
            pull_remote: Remote("backup".into()), push_remote: Remote(remote.into()),
        };
        ledger.rows = BranchAccessList(vec![
            row("notes","main","origin",Direction::PushOnly),
            row("notes","release","origin",Direction::PullOnly),
            row("website","main","publish",Direction::PushAndPull),
        ]);
        ledger.observe("notes", &origin, true, false, Some(AccessCause::DeniedRemote), None);
        assert!(ledger.blocked(&path, &Branch("main".into())));
        assert!(!ledger.blocked(&path, &Branch("release".into())));
        assert!(!ledger.blocked(&RepositoryPath("website".into()), &Branch("main".into())));
        ledger.observe("notes", &origin, false, true, None, None);
        assert_eq!(ledger.issues()[0].affected.0.len(), 1);
        ledger.observe("notes", &origin, true, true, None, None);
        assert!(ledger.issues().is_empty());
        ledger.observe("notes", &origin, true, false, Some(AccessCause::ExpiredCredential), None);
        assert_eq!(ledger.issues()[0].affected.0.len(), 2);
        assert!(ledger.blocked(&RepositoryPath("website".into()), &Branch("main".into())));
        ledger.observe("notes", &origin, true, false, None, None);
        assert!(!ledger.issues().is_empty());
        ledger.observe("notes", &origin, true, true, None, None);
        assert!(ledger.issues().is_empty());
    }
}

#[cfg(all(test, unix))]
#[test]
fn access_routes_distinguish_provider_ssh_and_cli_without_network() {
    use dispatch::AuthRoute::*;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("dispatch-auth-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let wrapper = dir.join("git-isolated");
    std::fs::write(&wrapper, r#"#!/bin/sh
unset GIT_CONFIG_PARAMETERS GIT_CONFIG_COUNT GIT_DIR GIT_WORK_TREE
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
exec git "$@"
"#).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str]| assert!(Command::new(&wrapper).current_dir(&dir).args(args).status().unwrap().success());
    run(&["init", "-q"]);
    run(&["remote", "add", "origin", "https://example.invalid/team/notes"]);
    run(&["remote", "set-url", "--push", "origin", "git@example.invalid:team/notes"]);
    let mut git = new_git_impl();
    git.git = wrapper.to_string_lossy().into_owned();
    let path = RepositoryPath(dir.to_string_lossy().into_owned());
    let remote = Remote("origin".into());
    for (helper, route) in [
        ("manager", ProviderAvailable), ("manager-core", ProviderAvailable),
        ("!gh auth git-credential", TerminalRequired), ("osxkeychain", TerminalRequired),
        ("", TerminalRequired),
    ] {
        run(&["config", "credential.helper", helper]);
        assert_eq!(git.auth_route(&path, &remote, false), route);
        assert_eq!(git.auth_route(&path, &remote, true), TerminalRequired);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, unix))]
#[test]
fn access_verification_limits_interaction_to_explicit_provider_requests() {
    use dispatch::AuthEvent::*;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("dispatch-verification-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let probe = dir.join("probe");
    // Replace the transport only. No external helper, network or user settings.
    std::fs::write(&probe, r#"#!/bin/sh
set -eu
test "$5" = ls-remote
test "$GIT_TERMINAL_PROMPT" = 0
test "$SSH_ASKPASS_REQUIRE" = never
test "$GH_PROMPT_DISABLED" = 1
test "$4" = "credential.interactive=$GCM_INTERACTIVE"
case "$7:$GCM_INTERACTIVE" in
  silent:false|provider:true) exit 0 ;;
  cancel:true) echo 'fatal: user cancelled dialog.' >&2; exit 1 ;;
  *) exit 1 ;;
esac
"#).unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut git = new_git_impl();
    git.git = probe.to_string_lossy().into_owned();
    let path = RepositoryPath(dir.to_string_lossy().into_owned());
    for (name, interactive, expected) in [
        ("silent", false, AuthVerified), ("provider", true, AuthVerified),
        ("cancel", true, AuthCancelled), ("failed", true, AuthUnsuccessful),
    ] {
        assert_eq!(git.verify_access(&path, &Remote(name.into()), interactive), expected);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
