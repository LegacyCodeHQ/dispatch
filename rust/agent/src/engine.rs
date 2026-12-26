//! The engine: where the app calls the model. One worker thread owns the configuration and the
//! platform implementations. It runs `tick` at the start of every minute, carries out what the
//! interface asks (sync now, track a branch, change a setting…), saves the configuration after
//! every change, and publishes a snapshot (the configuration and the `menu`) for the interface
//! to draw. The interface never waits on Git: it sends a command and redraws when told.
//!
//! An entry point that receives a value outside its type's range panics with a BoundaryError
//! (notebook: targets/rust). That is a bug in our conversions; the engine catches it, logs it,
//! and keeps the configuration it had, so one bad value never takes the app down.

use dispatch::{SettingsCommit, SettingsEffect, StartupNotice, Network, SaveResult, SaveRetry, StorageWarning, SyncPhase, SyncAvailability};
use crate::sync_work::{Activity, Work};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dispatch::{
    AddReply, Branch, BranchReply, BoundaryError, ChangeReply, Configuration, Direction, DirectionChoice, Launch, LaunchWindow, LoginStatus, Menu,
    Notifications, Now, PushesPerHour, PushesPerHourChoice, Remote, RemoteReply, RepositoryCheck, RepositoryPath, RepositoryProblem,
    Request, Retries, RetryEdit, Switch,
};

use crate::{GitImpl, LoginItemImpl, NotificationsImpl, WorkspaceImpl, clock, storage};

pub(crate) mod address;
pub use address::AddressReview;
mod discovery;
mod auth;
pub use auth::Incident;
pub use discovery::Confirmation;
#[path = "verify_relocation.rs"]
mod relocation;
pub use relocation::RelocationFailure;
mod manual;
pub use manual::{ManualRow, Transfer};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteIssue { Empty, LookupFailed }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsFailure { General, Repository(RepositoryPath) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteChangeFailure { Rejected(RepositoryProblem), WriteFailed }

/// What the interface draws from: the latest configuration, the menu built from it, and when.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub paused: std::collections::HashSet<RepositoryPath>,
    pub missing_local: std::collections::HashSet<crate::sync_work::Key>,
    pub missing_folders: std::collections::HashSet<RepositoryPath>,
    pub settings_failure: Option<SettingsFailure>,
    pub recovery: address::Reviews,
    pub unavailable_remotes: std::collections::HashMap<RepositoryPath,RemoteIssue>,
    pub manual: std::collections::HashMap<crate::sync_work::Key, ManualRow>,
    pub access: Vec<crate::AccessIssue>,
    pub auth: Vec<Incident>,
    pub access_success: Option<(Vec<String>,std::time::Instant)>,
    pub offline: bool,
    pub notification_periods: std::collections::HashMap<(RepositoryPath, Branch), String>,
    pub configuration: Configuration,
    pub reviews: std::collections::HashSet<(RepositoryPath, Branch)>,
    pub routes: std::collections::HashMap<(RepositoryPath, Branch), dispatch::PeriodRoute>,
    pub destinations: std::collections::HashMap<(RepositoryPath, Branch), Remote>,
    pub menu: Menu,
    pub now: Now,
    /// Whether a tick is running right now.
    pub syncing: bool,
    pub storage_warning: StorageWarning,
    pub startup_notice: StartupNotice,
    pub activity: Activity,
    pub queued: std::collections::HashSet<crate::sync_work::Key>,
}

impl Snapshot {
    /// Use the same current membership as the delivered notification count.
    pub fn removed_remote_targets(&self, path: &RepositoryPath, remote: &Remote) -> Vec<Branch> {
        let groups = crate::removal_notice::affected(&self.configuration, &self.destinations, &self.recovery);
        let Some(affected) = groups.get(&(path.clone(), remote.clone())) else { return vec![]; };
        self.menu.rows.0.iter()
            .filter(|row| &row.path == path && affected.contains(&row.branch))
            .map(|row| row.branch.clone())
            .collect()
    }

    /// Resolve against the current menu, even if the notification predates a retry.
    pub fn failure_click(&self, path: &RepositoryPath, branch: &Branch, missing: bool, delivered: Option<&str>) -> dispatch::FailureClick {
        let row = self.menu.rows.0.iter().find(|r| &r.path == path && &r.branch == branch)
            .map_or(dispatch::FailureClickRow::OtherRow, |r| dispatch::failure_click_row(
                path.clone(), branch.clone(), r.path.clone(), r.branch.clone(), r.status.clone(),
            ));
        let presence = if missing { dispatch::Tracking::Unknown } else { dispatch::Tracking::Known };
        let active = self.notification_periods.get(&(path.clone(), branch.clone()));
        let period = match (delivered, active) {
            (Some(id), Some(current)) if id == current => dispatch::NotificationPeriod::SamePeriod,
            _ => dispatch::NotificationPeriod::DifferentPeriod,
        };
        if delivered.is_some_and(|id| !id.is_empty()) {
            if let Some(saved) = self.configuration.repositories.0.iter().find(|r| &r.repository.path == path)
                .and_then(|r| r.branches.0.iter().find(|b| &b.branch == branch)) {
                return dispatch::configured_failure_click(saved.decision.clone(), period, presence, row);
            }
        }
        dispatch::resolve_failure_click(period, presence, row)
    }

    pub fn phase(&self, path: &RepositoryPath, branch: &Branch) -> SyncPhase {
        let key = (path.clone(), branch.clone());
        if self.queued.contains(&key) { return SyncPhase::Syncing; }
        self.activity.get(&key).cloned().unwrap_or(SyncPhase::Idle)
    }
}


/// What the interface can ask of the engine.
pub use crate::open_setup::Setup;
pub use crate::commit_setup::SetupFailure;

pub enum Command {
    RecoverAccess {id:String,event:dispatch::AuthEvent},
    ReplaceRemote { path: RepositoryPath, removed: Remote, replacement: Remote, review: AddressReview },
    ApproveAddress { path: RepositoryPath, remote: Remote, reviewed: dispatch::AddressKey },
    ConfirmIgnored { path:RepositoryPath, branch:Branch, draft:dispatch::InboxDraft, reply:Sender<Confirmation> },
    ConfirmDiscovery { path:RepositoryPath, branch:Branch, draft:dispatch::InboxDraft, reply:Sender<Confirmation> },
    Transfer { key: crate::sync_work::Key, id: u64 },
    CancelTransfer { key: crate::sync_work::Key, id: u64 },
    AddSelection { setup: Setup, page: dispatch::SetupPage, reply: Sender<Result<(), SetupFailure>> },
    RetryConfiguration,
    Connectivity(Network),
    SyncNow { path: RepositoryPath, branch: Branch },
    RecreateBranch { path: RepositoryPath, branch: Branch },
    UndoIgnore { path: RepositoryPath, branch: Branch, row: dispatch::InboxRow },
    UndoStop { path: RepositoryPath, branch: Branch },
    TrackBranch { path: RepositoryPath, branch: Branch },
    TrackAt { path: RepositoryPath, branch: Branch, remote: Remote },
    LeaveBranchAlone { path: RepositoryPath, branch: Branch },
    AddReviewed { path: RepositoryPath, branch: Branch, route: Option<dispatch::PeriodRoute>, remote: Remote, reply: Sender<Result<(), RepositoryProblem>> },
    AddRepository { path: RepositoryPath, remote: Remote, reply: Sender<Result<(), RepositoryProblem>> },
    SetPaused { path: RepositoryPath, paused: bool },
    RemoveRepository { path: RepositoryPath },
    ChangeRemote { edit: Option<dispatch::RouteEdit>, path: RepositoryPath, branch: Branch, remote: Remote, reply: Sender<Result<(), RemoteChangeFailure>> },
    OverridePushesPerHour { path: RepositoryPath, choice: PushesPerHourChoice },
    OverrideDirection { path: RepositoryPath, choice: DirectionChoice },
    OverrideRetries { path: RepositoryPath, edit: RetryEdit },
    SetPushesPerHour(PushesPerHour),
    SetDirection(Direction),
    SetRetries(Retries),
    AdvanceOnboarding,
    BackOnboarding,
    RefreshNotifications,
    StartAtLogin { choice: Switch, reply: Sender<LoginStatus> },
    OpenInTerminal { path: RepositoryPath },
    ShowInFinder { path: RepositoryPath },
    RelocateRepository { path: RepositoryPath, candidate: RepositoryPath, reply: Sender<Result<(), RelocationFailure>> },
    /// Rebuild the menu now, for example after the panel opens.
    Refresh,
    Stop,
}

type Queued = (Command, Option<crate::updates::WorkLease>);

/// The interface's handle on the engine.
#[derive(Clone)]
pub struct Engine {
    disconnected: Arc<std::sync::atomic::AtomicBool>,
    redraw: Arc<Mutex<dyn Fn() + Send>>,
    commands: Arc<Sender<Queued>>,
    pub updates: crate::updates::Updates,
    snapshot: Arc<Mutex<Snapshot>>,
}

/// Runs a model entry point, turning a BoundaryError into `None`.
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => Some(value),
        Err(payload) => {
            match payload.downcast_ref::<BoundaryError>() {
                Some(e) => eprintln!("dispatch: {what}: {e:?}"),
                None => eprintln!("dispatch: {what} panicked"),
            }
            None
        }
    }
}

struct Worker {
    settings_failure: Option<SettingsFailure>,
    recovery: address::Reviews,
    startup_notice: StartupNotice,
    // Keep a deadline only. A retry must never write a stale copy of the batch.
    pending_save: Option<(Instant, SaveRetry)>,
    network: Option<Network>,
    work: Work,
    // The model compares consecutive successful checks. Publishing the menu
    // must not consume a slot boundary before the next tick observes it.
    previous: Now,
    configuration: Configuration,
    git: GitImpl,
    notifications: NotificationsImpl,
    workspace: WorkspaceImpl,
    login: LoginItemImpl,
    store: PathBuf,
    snapshot: Arc<Mutex<Snapshot>>,
    changed: Box<dyn Fn() + Send>,
}

impl Engine {
    /// Loads the stored configuration, starts the worker, and says which window to open first.
    /// `changed` is called on the worker thread whenever the snapshot changes.
    pub fn start(store: PathBuf, changed: impl Fn() + Send + 'static) -> (Engine, LaunchWindow) {
        let (stored, mut work, read) = storage::load_worker(&store);
        let mut notice = dispatch::startup_notice(read);
        let Launch { configuration, window } = guarded("launch", || dispatch::launch(stored)).unwrap_or_else(|| {
            notice = StartupNotice::SettingsUnavailable;
            dispatch::launch(dispatch::StoredConfiguration::NoConfiguration)
        });
        let now = clock::now();
        let mut notifications = crate::new_notifications_impl();
        let mut menu = dispatch::menu(&mut notifications, now.clone(), configuration.clone(), now.clone());
        work.retain_tracked(&mut menu);
        let mut activity = work.activity.clone();
        work.refresh_history(&configuration, &mut activity);
        work.reconcile_periods(&configuration);
        let snapshot = Arc::new(Mutex::new(Snapshot { paused: work.paused.clone(), missing_local: work.missing_local.clone(), missing_folders: Default::default(), settings_failure: None, recovery: Default::default(), unavailable_remotes: Default::default(), manual: Default::default(), access: vec![], auth:vec![], access_success:None, offline: false, notification_periods: work.notification_periods.clone(), reviews: work.reviews.clone(), routes: work.routes.clone(), destinations: work.destinations.clone(), configuration: configuration.clone(), menu, now: now.clone(), syncing: false, storage_warning: StorageWarning::HideStorageWarning, startup_notice: notice.clone(), activity, queued: Default::default() }));
        let (commands, inbox) = mpsc::channel::<Queued>();
        let updates = crate::updates::Updates::default();
        let gate = updates.clone();
        let startup = gate.begin(dispatch::DispatchOperation::BackgroundCheck);
        let redraw:Arc<Mutex<dyn Fn()+Send>>=Arc::new(Mutex::new(changed));
        let notify=redraw.clone();
        let worker = Worker {
            recovery: Default::default(),
            startup_notice: notice,
            settings_failure: None,
            pending_save: None,
            network: None,
            work,
            previous: now,
            configuration,
            git: crate::new_git_impl(),
            notifications,
            workspace: crate::new_workspace_impl(),
            login: crate::new_login_item_impl(),
            store,
            snapshot: snapshot.clone(),
            changed: Box::new(move || (notify.lock().unwrap_or_else(|e|e.into_inner()))()),
        };
        let commands = Arc::new(commands);
        let disconnected=worker.git.disconnected.clone();
        let weak = Arc::downgrade(&commands);
        std::thread::Builder::new().name("dispatch-engine".into()).spawn(move || {
            let mut worker = worker;
            // Start neither the scheduler nor the network monitor while the
            // notice is open. A retry reads the original path again.
            while dispatch::startup_access(worker.startup_notice.clone()) == SyncAvailability::Disabled {
                match inbox.recv().map(|(command, _)| command) {
                    Ok(Command::RetryConfiguration) => {}
                    Ok(Command::Stop) | Err(_) => return,
                    _ => continue,
                }
                let (stored, work, read) = storage::load_worker(&worker.store);
                worker.startup_notice = dispatch::startup_notice(read);
                if let Some(launch) = guarded("launch", || dispatch::launch(stored)) {
                    worker.configuration = launch.configuration;
                    worker.work = work;
                } else {
                    worker.startup_notice = StartupNotice::SettingsUnavailable;
                }
                worker.publish();
            }
            let (first, initial) = mpsc::sync_channel(0);
            let signal=worker.git.disconnected.clone();
            let monitor = crate::connectivity::watch(move |network| {
                signal.store(network==Network::Offline,std::sync::atomic::Ordering::Release);
                if first.send(network.clone()).is_ok() { return; }
                if let Some(channel) = weak.upgrade() {
                    let _ = channel.send((Command::Connectivity(network), None));
                }
            });
            let network = match &monitor {
                None => Network::Online,
                Some(_) => initial.recv_timeout(Duration::from_secs(2)).unwrap_or(Network::Offline),
            };
            drop(initial);
            if !worker.configuration.repositories.0.is_empty() { worker.inspect_addresses(); worker.notifications.restore_delivered(&worker.configuration, &worker.work.destinations, &worker.recovery); }
            worker.handle(Command::Connectivity(network));
            drop(startup);
            worker.run(inbox, gate);
        }).expect("the engine thread starts");
        (Engine { commands, snapshot, disconnected, redraw, updates }, window)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn send(&self, command: Command) {
        use dispatch::DispatchOperation::*;
        let operation = match &command {
            Command::SyncNow { .. } | Command::Transfer { .. } => ManualSync,
            Command::Refresh | Command::Connectivity(_) => BackgroundCheck,
            Command::AddSelection { .. } | Command::AddRepository { .. } | Command::AddReviewed { .. } => AddFolder,
            Command::Stop => QuitCommand,
            _ => EditSettings,
        };
        let lease = self.updates.begin(operation);
        if lease.is_none() && !matches!(command, Command::Stop) { return; }
        if !matches!(command, Command::RetryConfiguration | Command::Stop) {
            let snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if dispatch::startup_access(snapshot.startup_notice.clone()) == SyncAvailability::Disabled { return; }
        }
        if let Command::Connectivity(network)=&command{
            self.disconnected.store(*network==Network::Offline,std::sync::atomic::Ordering::Release);
        }
        if let Command::CancelTransfer { key, id } = &command {
            if let Some(row) = self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).manual.get_mut(key) {
                row.cancel(*id);
            }
            (self.redraw.lock().unwrap_or_else(|e|e.into_inner()))();
            return;
        }
        if let Command::Transfer { key,id }=&command {
            let snapshot=self.snapshot.lock().unwrap_or_else(|e|e.into_inner());
            if snapshot.offline || snapshot.syncing || !snapshot.manual.get(key).is_some_and(|row|row.id==*id &&
                matches!(row.stage,Transfer::Pull(dispatch::ManualPullState::OfferPull)|Transfer::Push(dispatch::ManualPushState::OfferPush))) {return}
        }
        if let Command::SyncNow { path, branch } = &command {
            // Reserve before enqueueing. A second press can arrive before the worker redraws.
            let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if snapshot.missing_local.contains(&(path.clone(),branch.clone())) { return; }
            if snapshot.manual.get(&(path.clone(),branch.clone())).is_some_and(|row|matches!(row.stage,
                Transfer::Pull(dispatch::ManualPullState::PullFetching|dispatch::ManualPullState::PullApplying|dispatch::ManualPullState::PullCancelling)
                |Transfer::Push(dispatch::ManualPushState::Publishing|dispatch::ManualPushState::StoppingPush|dispatch::ManualPushState::CheckingPush|dispatch::ManualPushState::WaitingToVerify))) { return; }
            if dispatch::can_request(snapshot.phase(path, branch)) == SyncAvailability::Disabled {
                return;
            }
            snapshot.queued.insert((path.clone(), branch.clone()));
        }
        let _ = self.commands.send((command, lease));
    }

    /// Checks a folder for the add-repository sheet without waiting for a running sync: it only
    /// reads the folder.
    pub fn check_repository(&self, path: RepositoryPath) -> RepositoryCheck {
        let configuration = self.snapshot().configuration;
        let mut git = crate::new_git_impl();
        let path = crate::git_impl::selected_path(&configuration.repositories, path);
        dispatch::check_repository(&mut git, configuration, path)
    }

    /// The remotes a folder's repository has, for choosing one for a repository already tracked
    /// (`check_repository` refuses those). Only reads the folder; empty when it is no repository.
    pub fn ignored_destination(&self, path: &RepositoryPath, branch: &Branch) -> Option<(dispatch::IgnoredHandoff, Vec<String>)> {
        let snapshot = self.snapshot();
        let row = snapshot.configuration.repositories.0.iter().find(|r| &r.repository.path == path)?
            .branches.0.iter().find(|r| &r.branch == branch)?;
        let names = crate::new_git_impl().remotes(&path.0)?;
        let count = match names.as_slice() {
            [] => dispatch::RemoteCount::NoneSeen,
            [name] => dispatch::RemoteCount::Sole { remote: Remote(name.clone()) },
            _ => dispatch::RemoteCount::Multiple,
        };
        Some((dispatch::ignored_handoff(row.decision.clone(), count, dispatch::IgnoredEvent::StartFromSettings), names))
    }

    pub fn remotes(&self, path: RepositoryPath) -> Vec<Remote> {
        match dispatch::Git::inspect(&mut crate::new_git_impl(), path) {
            dispatch::Inspection::Repository { remotes, .. } => remotes.0,
            _ => Vec::new(),
        }
    }

    /// The login item's state, read from macOS.
    pub fn login_status(&self) -> LoginStatus {
        dispatch::login_status(&mut crate::new_login_item_impl())
    }
}

/// How long until the next minute starts, plus a moment so the clock has passed it.
fn until_next_minute() -> Duration {
    let now = chrono::Local::now();
    let into = u64::from(chrono::Timelike::second(&now)) * 1000 + u64::from(now.timestamp_subsec_millis());
    Duration::from_millis(60_000 - into.min(59_999) + 200)
}

impl Worker {
    fn run(mut self, inbox: Receiver<Queued>, gate: crate::updates::Updates) {
        use dispatch::DispatchOperation::{BackgroundCheck, ScheduledSync};
        let mut pending_network = None;
        loop {
            if pending_network.is_some() && let Some(_lease) = gate.begin(BackgroundCheck) {
                self.handle(Command::Connectivity(pending_network.take().unwrap()));
            }
            let scheduled = gate.allows(ScheduledSync);
            let delay = if scheduled { until_next_minute() } else { Duration::from_millis(250) };
            match self.wait(&inbox, Instant::now() + delay, &gate) {
                Ok((Command::Stop, _)) | Err(RecvTimeoutError::Disconnected) => return,
                Ok((Command::Connectivity(network), None)) => pending_network = Some(network),
                Ok((command, _lease)) => self.handle(command),
                Err(RecvTimeoutError::Timeout) if !scheduled => continue,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(_lease) = gate.begin(ScheduledSync) { self.tick(Request::Scheduled); }
                }
            }
        }
    }

    // A save timeout stays inside this wait. Only the original minute
    // deadline can return Timeout to the scheduler.
    fn wait(&mut self, inbox: &Receiver<Queued>, tick: Instant, gate: &crate::updates::Updates) -> Result<Queued, RecvTimeoutError> {
        loop {
            let now = Instant::now();
            if now >= tick { return Err(RecvTimeoutError::Timeout); }
            let Some((due, _)) = self.pending_save else { return inbox.recv_timeout(tick - now); };
            if due <= now {
                let Some(_lease) = gate.begin(dispatch::DispatchOperation::BackgroundCheck) else {
                    return inbox.recv_timeout(tick - now);
                };
                self.try_save(true);
                // Refresh the banner without running Git or refreshing the clock.
                let warning = dispatch::storage_warning(self.save_retry());
                let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                if snapshot.storage_warning != warning {
                    snapshot.storage_warning = warning;
                    drop(snapshot);
                    (self.changed)();
                }
                continue;
            }
            match inbox.recv_timeout(due.min(tick) - now) {
                Err(RecvTimeoutError::Timeout) if due < tick => continue,
                result => return result,
            }
        }
    }

    fn tick(&mut self, request: Request) {
        self.tick_with_network(request, self.network.clone().unwrap_or(Network::Offline));
    }

    fn tick_with_network(&mut self, request: Request, previous_network: Network) {
        let now = clock::now();
        let network = self.network.clone().unwrap_or(Network::Offline);
        self.inspect_addresses();
        let checking=self.resume_verifications(&network);
        let mut batch = self.work.prepare(&self.git, &self.configuration, &self.previous, &now, &network, &previous_network, &request);
        let needs_access=|key:&crate::sync_work::Key| !matches!(&request,Request::SyncNow{path,branch} if path==&key.0 && branch==&key.1)
            && self.notifications.auth.iter().any(|i|i.targets.contains(key));
        if let Request::Prepared{items}=&mut batch.request {
            items.0.retain(|d| {
                let key = (d.path.clone(), d.branch.clone());
                !needs_access(&key) && !checking.contains(&key) && !address::blocked(&self.recovery, &key)
            });
        }
        for key in checking {batch.plans.remove(&key);}
        batch.plans.retain(|key, _| !needs_access(key) && !address::blocked(&self.recovery, key));
        let activity = batch.activity();
        let running = activity.values().any(|phase| *phase == SyncPhase::Syncing);
        // Publish offline work only after writing it alongside the attempt history.
        if running { self.publish_activity(true, activity, Some(&request)); }
        self.notifications.publications=self.git.publications.clone();
        self.notifications.notification_periods.clone_from(&self.work.notification_periods);
        self.git.begin_batch(&self.store, &self.configuration, &self.work, &batch, self.save_retry());
        let (git, notifications) = (&mut self.git, &mut self.notifications);
        let configuration = self.configuration.clone();
        if let Some(mut next) = guarded("tick", || dispatch::tick(git, notifications, self.previous.clone(), configuration, now.clone(), batch.request.clone())) {
            let mut finished = batch.finish(&next, &now);
            for (key, memory) in &self.work.memory {
                if address::blocked(&self.recovery, key) { finished.memory.insert(key.clone(), memory.clone()); }
            }
            self.work = finished;
            self.git.finish_batch(&mut self.work);
            self.work.restore_waiting_rows(&self.configuration, &mut next);
            self.previous = now;
            self.configuration = next;
            self.save();
        }
        self.publish_activity(false, self.work.activity.clone(), Some(&request));
    }

    fn branch_edit(&mut self, what: &str, edit: impl FnOnce(Configuration) -> BranchReply) {
        self.apply_branch_edit(guarded(what, || edit(self.configuration.clone())));
    }

    fn apply_branch_edit(&mut self, edit: Option<BranchReply>) {
        match edit {
            Some(BranchReply::StartTracking { configuration, request }) => {
                self.configuration = configuration;
                self.save();
                // The new decision and the previous sync record belong in the same snapshot.
                self.tick(request);
            }
            Some(BranchReply::StopTracking { configuration, path, branch }) => {
                // Drop any previous authorization when tracking is stopped.
                if self.configuration.repositories.0.iter().any(|r| r.repository.path == path &&
                    r.branches.0.iter().any(|b| b.branch == branch && b.decision == dispatch::BranchDecision::Tracked)) {
                    let stopped = dispatch::record_remote(dispatch::RemoteEvent::TrackingStopped);
                    self.work.history.insert((path.clone(), branch.clone()), stopped);
                }
                self.configuration = configuration;
                self.save();
                self.notifications.clear(path, branch);
                self.publish();
            }
            Some(BranchReply::BranchMissing | BranchReply::AlreadyTracking) | None => self.publish(),
        }
    }

    fn commit_settings(&mut self, proposal: Configuration, mut candidate: Work, effect: SettingsEffect) -> Option<SettingsEffect> {
        let pending = self.save_retry();
        let decision = crate::persist_settings::persist(
            &self.store, &mut candidate, &mut self.notifications,
            self.configuration.clone(), proposal, pending, effect,
        );
        match decision {
            SettingsCommit::RetainSettings { configuration, pending } => {
                // Keep the existing deadline, even if another write is already due.
                debug_assert_eq!(self.configuration, configuration);
                debug_assert_eq!(self.save_retry(), pending);
                None
            }
            SettingsCommit::ActivateSettings { configuration, effect } => {
                self.configuration = configuration;
                self.work = candidate;
                self.record_save(SaveResult::WriteSucceeded);
                Some(effect)
            }
        }
    }

    fn change(&mut self, what: &str, path: RepositoryPath, f: impl FnOnce(Configuration) -> ChangeReply) {
        if let Some(ChangeReply::Changed { configuration }) = guarded(what, || f(self.configuration.clone())) {
            let saved = self.commit_settings(configuration, self.work.clone(), SettingsEffect::PublishSettings).is_some();
            self.settings_failure = (!saved).then_some(SettingsFailure::Repository(path));
        }
        self.publish();
    }

    fn set(&mut self, what: &str, f: impl FnOnce(Configuration) -> Configuration) {
        if let Some(configuration) = guarded(what, || f(self.configuration.clone())) {
            let saved = self.commit_settings(configuration, self.work.clone(), SettingsEffect::PublishSettings).is_some();
            self.settings_failure = (!saved).then_some(SettingsFailure::General);
        }
        self.publish();
    }

    fn onboarding(&mut self, what: &str, f: impl FnOnce(Configuration) -> Configuration) {
        if let Some(configuration) = guarded(what, || f(self.configuration.clone())) {
            self.configuration = configuration;
            self.save();
        }
        self.publish();
    }

    fn add_checked(&mut self, path: RepositoryPath, remote: Remote,
        reviewed: Option<(Branch, Option<dispatch::PeriodRoute>)>, reply: Sender<Result<(), RepositoryProblem>>) {
        let git = &mut self.git;
        let configuration = self.configuration.clone();
        // Another Add may have completed since the sheet checked the folder.
        let path = crate::git_impl::selected_path(&configuration.repositories, path);
        let answer = match guarded("addRepository", || dispatch::add_repository(git, configuration, path.clone(), remote.clone())) {
            Some(AddReply::Added { configuration }) => {
                let row = &configuration.repositories.0.last().expect("new repository").branches.0[0];
                let actual = git.configured_route(&path, &row.branch);
                if let Some((branch, route)) = reviewed {
                    if branch != row.branch || actual.as_ref().ok() != Some(&route) {
                        let _ = reply.send(Err(RepositoryProblem::UnknownRemote));
                        return;
                    }
                }
                match actual {
                    Ok(Some(configured)) => {
                        let route = dispatch::publish_to(configured, remote.clone());
                        let key = (path.clone(), row.branch.clone());
                        self.work.destinations.insert(key.clone(), remote.clone());
                        self.work.routes.insert(key, route);
                    }
                    Err(()) => {
                        let _ = reply.send(Err(RepositoryProblem::UnknownRemote));
                        return;
                    }
                    _ => {}
                }
                // A repository can still be added when Git cannot resolve
                // its address, but it will not qualify for relocation.
                let _ = address::remember_new_endpoints(&self.git, &mut self.work, &(path, row.branch.clone()), &remote);
                self.configuration = configuration;
                self.save();
                Ok(())
            }
            Some(AddReply::Refused { problem }) => Err(problem),
            None => Err(RepositoryProblem::NotARepository),
        };
        // A caller opening Settings on success must see the new row
        // even while the initial scheduled sync is still running.
        if answer.is_ok() {
            self.publish_activity(true, self.work.activity.clone(), Some(&Request::Scheduled));
        }
        let _ = reply.send(answer);
        self.tick(Request::Scheduled);
    }

    fn set_paused(&mut self, path: RepositoryPath, paused: bool) {
        use dispatch::{RepositoryMode, SyncMemory, SyncPlan};
        let Some(repo) = self.configuration.repositories.0.iter().find(|r| r.repository.path == path) else { return };
        if self.work.paused.contains(&path) == paused { return; }
        let mut staged = self.work.clone();
        let mut sync = false;
        if paused {
            staged.paused.insert(path.clone());
        } else {
            staged.paused.remove(&path);
            // Persist the resume request with the mode. Only a committed
            // proposal can reach the scheduler, including after restart.
            for row in &repo.branches.0 {
                let key = (path.clone(), row.branch.clone());
                let result = dispatch::resume_repository(RepositoryMode::SyncPaused,
                    SaveResult::WriteSucceeded, row.decision.clone(), self.network.clone().unwrap_or(Network::Offline));
                if result.plan == SyncPlan::StandBy || staged.missing_local.contains(&key) { continue; }
                if staged.memory.get(&key) != Some(&SyncMemory::PendingManual) {
                    staged.memory.insert(key, SyncMemory::PendingSync);
                }
                sync = true;
            }
        }
        let saved = self.commit_settings(self.configuration.clone(), staged, SettingsEffect::PublishSettings).is_some();
        self.settings_failure = (!saved).then_some(SettingsFailure::Repository(path));
        if saved && sync { self.tick(Request::Scheduled); } else { self.publish(); }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::ConfirmIgnored { path,branch,draft,reply } => {
                let _=reply.send(self.confirm_discovery(path,branch,draft,true));
            }
            Command::ConfirmDiscovery { path,branch,draft,reply } => {
                let _=reply.send(self.confirm_discovery(path,branch,draft,false));
            }
            Command::Transfer { key, id } => self.transfer(key, id),
            Command::CancelTransfer { .. } => {}
            Command::TrackAt { .. } | Command::TrackBranch { .. } | Command::LeaveBranchAlone { .. }
                if dispatch::branch_decisions(dispatch::storage_warning(self.save_retry())) == dispatch::SyncAvailability::Disabled => return,
            Command::RecoverAccess{id,event} => self.recover_access(id,event),
            Command::RetryConfiguration => {}
            Command::Connectivity(network) => {
                if self.network.as_ref() != Some(&network) {
                    let previous = self.network.replace(network).unwrap_or(Network::Offline);
                    self.tick_with_network(Request::Scheduled, previous);
                }
            }
            Command::SyncNow { path, branch } => self.tick(Request::SyncNow { path, branch }),
            Command::UndoIgnore { path, branch, row } => {
                if self.pending_save.is_some() || row.decision != dispatch::BranchDecision::LeftAlone {return}
                let Some(current) = self.configuration.repositories.0.iter().find(|r|r.repository.path==path)
                    .and_then(|r|r.branches.0.iter().find(|b|b.branch==branch)) else {return};
                if current.decision!=row.decision || self.git.missing_local_branch(&path,&branch){return}
                let next=dispatch::inbox_step(row,dispatch::InboxEvent::UndoIgnore);
                if !matches!(next.decision,dispatch::BranchDecision::Found{..}|dispatch::BranchDecision::Asked){return}
                self.configuration.repositories=dispatch::with_decision(self.configuration.repositories.clone(),path,branch,next.decision);
                self.save();
                self.publish();
            }
            Command::UndoStop { path, branch } => {
                let key = (path.clone(), branch.clone());
                if self.work.history.get(&key) != Some(&dispatch::RemoteHistory::KnownRemote) { return; }
                let Some(ChangeReply::Changed { configuration }) = guarded("restoreStoppedBranch", ||
                    dispatch::restore_stopped_branch(self.configuration.clone(), path, branch)) else { return };
                // Restore the pause before publishing. An Undo never schedules a transfer.
                self.work.history.insert(key, dispatch::record_remote(dispatch::RemoteEvent::ConfirmationNeeded));
                self.configuration = configuration;
                self.save();
                self.publish();
            }
            Command::RecreateBranch { path, branch } => {
                let key = (path.clone(), branch.clone());
                let Some(repo) = self.configuration.repositories.0.iter().find(|r| r.repository.path == path
                    && r.branches.0.iter().any(|b| b.branch == branch && b.decision == dispatch::BranchDecision::Tracked)) else { return };
                let direction = dispatch::effective_policy(self.configuration.policy.clone(), repo.repository.overrides.clone()).direction;
                let Some(history) = self.work.history.get(&key) else { return };
                if dispatch::confirm_recreation(history.clone(), direction.clone()) != dispatch::RemoteHistory::RecreationApproved
                    || *history != dispatch::RemoteHistory::AwaitingChoice { return; }
                let remote=self.work.destinations.get(&key).unwrap_or(&repo.repository.remote).clone();
                self.recreate(key,remote,direction);
            }
            Command::TrackAt { path, branch, remote } => {
                if !crate::change_branch_remote::available(&mut self.git, &path, &remote) { return; }
                let key = (path.clone(), branch.clone());
                let Ok(route) = self.git.configured_route(&path, &branch) else { return };
                let Some(next) = guarded("trackBranch", || dispatch::track_branch(self.configuration.clone(), path, branch)) else { return };
                if matches!(next, BranchReply::StartTracking { .. }) {
                    let mut candidate = self.work.clone();
                    if let Some(route) = candidate.routes.get(&key).cloned().or(route) {
                        candidate.routes.insert(key.clone(), dispatch::publish_to(route, remote.clone()));
                    }
                    if address::remember_new_endpoints(&self.git, &mut candidate, &key, &remote).is_none() {
                        self.publish();
                        return;
                    }
                    candidate.destinations.insert(key, remote);
                    self.work = candidate;
                }
                self.apply_branch_edit(Some(next));
            }
            Command::TrackBranch { path, branch } => self.branch_edit("trackBranch", |c| dispatch::track_branch(c, path, branch)),
            Command::LeaveBranchAlone { path, branch } => self.branch_edit("leaveBranchAlone", |c| dispatch::leave_branch_alone(c, path, branch)),
            Command::SetPaused { path, paused } => self.set_paused(path, paused),
            Command::RemoveRepository { path } => self.change("removeRepository", path.clone(), |c| dispatch::remove_repository(c, path)),
            Command::OverridePushesPerHour { path, choice } => self.change("overridePushesPerHour", path.clone(), |c| dispatch::override_pushes_per_hour(c, path, choice)),
            Command::OverrideDirection { path, choice } => self.change("overrideDirection", path.clone(), |c| dispatch::override_direction(c, path, choice)),
            Command::OverrideRetries { path, edit } => self.change("overrideRetries", path.clone(), |c| {
                // Apply one field to the latest saved choice, not a stale menu snapshot.
                let Some(repo) = c.repositories.0.iter().find(|r| r.repository.path == path) else {
                    return dispatch::ChangeReply::NotTracked;
                };
                let choice = dispatch::edit_retries(repo.repository.overrides.retries.clone(), edit);
                dispatch::override_retries(c, path, choice)
            }),
            Command::SetPushesPerHour(v) => self.set("setPushesPerHour", |c| dispatch::set_pushes_per_hour(c, v)),
            Command::SetDirection(v) => self.set("setDirection", |c| dispatch::set_direction(c, v)),
            Command::SetRetries(v) => self.set("setRetries", |c| dispatch::set_retries(c, v)),
            Command::BackOnboarding => self.onboarding("backOnboarding", dispatch::back_onboarding),
            Command::AdvanceOnboarding => self.onboarding("advanceOnboarding", dispatch::advance_onboarding),
            Command::AddRepository { path, remote, reply } => self.add_checked(path, remote, None, reply),
            Command::AddSelection { setup, page, reply } => {
                let result = guarded("commitSetup", || crate::commit_setup::save(&mut self.git, self.configuration.clone(),
                    &self.work, &self.store, setup, page)).unwrap_or(Err(SetupFailure::Changed));
                match result {
                    Ok((configuration, work)) => {
                        self.configuration = configuration;
                        self.work = work;
                        self.pending_save = None;
                        self.publish();
                        let _ = reply.send(Ok(()));
                        self.tick(Request::Scheduled);
                    }
                    Err(problem) => { let _ = reply.send(Err(problem)); }
                }
            }
            Command::AddReviewed { path, branch, route, remote, reply } => self.add_checked(path, remote, Some((branch, route)), reply),
            Command::ChangeRemote { edit, path, branch, remote, reply } => {
                let old = self.configuration.repositories.0.iter().find(|r| r.repository.path == path);
                let mut candidate = self.work.clone();
                if let Some(repo) = old {
                    let key = (path.clone(), branch.clone());
                    if let Some(edit) = edit {
                        candidate.route_period(repo, &branch, |before| dispatch::edit_route(before, edit, remote.clone()));
                    } else {
                        candidate.move_period(repo, &branch, &remote);
                    }
                    if candidate.routes.get(&key) == self.work.routes.get(&key)
                        && repo.branches.0.iter().any(|b| b.branch == branch && b.decision == dispatch::BranchDecision::Tracked) {
                        let _ = reply.send(Ok(()));
                        return;
                    }
                    if address::remember_new_endpoints(&self.git, &mut candidate, &key, &remote).is_none() {
                        let _ = reply.send(Err(RemoteChangeFailure::Rejected(RepositoryProblem::UnknownRemote)));
                        return;
                    }
                }
                let configuration = self.configuration.clone();
                let answer = match guarded("changeBranchRemote", || dispatch::change_branch_remote(
                    &mut self.git, configuration, path.clone(), branch.clone(), remote,
                )) {
                    Some(RemoteReply::RemoteChanged { configuration }) => self.commit_settings(
                        configuration, candidate, SettingsEffect::SyncNewRoute { path, branch },
                    ).ok_or(RemoteChangeFailure::WriteFailed),
                    Some(RemoteReply::RemoteRefused { problem }) => Err(RemoteChangeFailure::Rejected(problem)),
                    Some(RemoteReply::RemoteNotTracked) | None => Err(RemoteChangeFailure::Rejected(RepositoryProblem::UnknownRemote)),
                };
                let sync = matches!(answer, Ok(SettingsEffect::SyncNewRoute { .. }));
                // The picker must see the durable route as soon as its reply arrives.
                self.publish();
                let _ = reply.send(answer.map(|_| ()));
                if sync { self.tick(Request::Scheduled); }
            }
            Command::RefreshNotifications => {
                // A focus change must not start Git inspection or touch the schedule.
                let notice = dispatch::notice_for(self.notifications.permission());
                let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                snapshot.menu.notice = notice;
                drop(snapshot);
                (self.changed)();
            }
            Command::StartAtLogin { choice, reply } => {
                let _ = reply.send(dispatch::start_at_login(&mut self.login, choice));
            }
            Command::OpenInTerminal { path } => {
                let _ = guarded("openInTerminal", || dispatch::open_in_terminal(&mut self.workspace, self.configuration.clone(), path));
            }
            Command::RelocateRepository { path, candidate, reply } => {
                let _ = reply.send(self.relocate_repository(path, candidate));
            }
            Command::ShowInFinder { path } => {
                let _ = guarded("showInFinder", || dispatch::show_in_finder(&mut self.workspace, self.configuration.clone(), path));
            }
            Command::ReplaceRemote { path, removed, replacement, review } => self.replace_remote(path, removed, replacement, review),
            Command::ApproveAddress { path, remote, reviewed } => self.approve_address(path, remote, reviewed),
            Command::Refresh => { self.inspect_addresses(); self.publish(); }
            Command::Stop => {}
        }
    }

    fn save_retry(&self) -> SaveRetry {
        self.pending_save.as_ref().map_or(SaveRetry::NoSaveDue, |(_, plan)| plan.clone())
    }

    fn save(&mut self) {
        self.try_save(false);
    }

    fn try_save(&mut self, automatic: bool) {
        self.work.reconcile_periods(&self.configuration);
        let result = match storage::save_worker(&self.store, &self.configuration, &self.work) {
            Ok(()) => SaveResult::WriteSucceeded,
            Err(e) => {
                eprintln!("dispatch: couldn't save {}: {e}", self.store.display());
                // Only a failed automatic retry can escalate the warning.
                if !automatic && self.pending_save.is_some() { return; }
                SaveResult::WriteFailed
            }
        };
        self.record_save(result);
    }

    fn record_save(&mut self, result: SaveResult) {
        self.notifications.removals.reconcile(result.clone(), &self.configuration, &self.work.destinations, &self.recovery);
        let previous = self.pending_save.take().map_or(SaveRetry::NoSaveDue, |(_, plan)| plan);
        let plan = dispatch::after_save(previous, result);
        let seconds = match plan {
            SaveRetry::NoSaveDue => return,
            SaveRetry::RetryInFiveSeconds => 5,
            SaveRetry::RetryInOneMinute => 60,
        };
        self.pending_save = Some((Instant::now() + Duration::from_secs(seconds), plan));
    }

    fn publish(&mut self) {
        self.publish_activity(false, self.work.activity.clone(), None);
    }

    fn publish_activity(&mut self, syncing: bool, mut activity: Activity, request: Option<&Request>) {
        let now = clock::now();
        let configuration = self.configuration.clone();
        let notifications = &mut self.notifications;
        let menu = guarded("menu", || dispatch::menu(notifications, self.previous.clone(), configuration.clone(), now.clone()));
        // Inspect off the UI thread, once per affected repository, before locking.
        let mut unavailable_remotes = std::collections::HashMap::new();
        for repo in &configuration.repositories.0 {
            if !repo.branches.0.iter().any(|b| b.decision!=dispatch::BranchDecision::Tracked) {continue}
            let path=&repo.repository.path;
            match self.git.remotes(&path.0) {
                Some(list) if list.is_empty()=>{unavailable_remotes.insert(path.clone(),RemoteIssue::Empty);}
                None=>{unavailable_remotes.insert(path.clone(),RemoteIssue::LookupFailed);}
                _=>{}
            }
        }
        let missing_folders = configuration.repositories.0.iter()
            .map(|r| &r.repository.path)
            .filter(|path| matches!(std::path::Path::new(&path.0).try_exists(), Ok(false)))
            .cloned().collect();
        let access=self.git.access_issues(&configuration);
        let allowed=menu.as_ref().is_some_and(|m|m.notice==dispatch::NotificationNotice::NoNotice);
        self.reconcile_auth(&access,allowed);
        let manual_rows = self.manual_rows();
        let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        snapshot.recovery.clone_from(&self.recovery);
        snapshot.missing_folders = missing_folders;
        snapshot.paused.clone_from(&self.work.paused);
        snapshot.missing_local.clone_from(&self.work.missing_local);
        snapshot.unavailable_remotes = unavailable_remotes;
        snapshot.manual = manual_rows;
        snapshot.access = access;
        snapshot.auth.clone_from(&self.notifications.auth);
        snapshot.offline = self.network == Some(Network::Offline);
        snapshot.startup_notice = self.startup_notice.clone();
        snapshot.settings_failure.clone_from(&self.settings_failure);
        snapshot.configuration = configuration;
        if let Some(mut menu) = menu {
            self.work.retain_tracked(&mut menu);
            self.work.refresh_history(&self.configuration, &mut activity);
            snapshot.notification_periods.clone_from(&self.work.notification_periods);
            snapshot.destinations = self.work.destinations.clone();
            snapshot.reviews = self.work.reviews.clone();
            snapshot.routes = self.work.routes.clone();
            activity.retain(|(path, branch), _| menu.rows.0.iter().any(|r| &r.path == path && &r.branch == branch));
            for row in &mut menu.rows.0 {
                if address::blocked(&snapshot.recovery, &(row.path.clone(), row.branch.clone())) || snapshot.access.iter().any(|issue| dispatch::branch_affected(
                    issue.affected.clone(), row.path.clone(), row.branch.clone(),
                ) == dispatch::AccessImpact::PauseForAccess) {
                    row.tone = dispatch::Tone::NeedsYou;
                    menu.state = dispatch::MenuState::SomeRepositories { tone: dispatch::Tone::NeedsYou };
                }
                if matches!(activity.get(&(row.path.clone(), row.branch.clone())), Some(SyncPhase::NeedsAttention { .. } | SyncPhase::MissingWritable | SyncPhase::MissingReadOnly)) {
                    row.status = dispatch::RepositoryStatus::Blocked;
                    row.tone = dispatch::Tone::NeedsYou;
                    row.fix = dispatch::Fix::OpenTerminal;
                    row.divergence = dispatch::Divergence::NotDiverged;
                    menu.state = dispatch::MenuState::SomeRepositories { tone: dispatch::Tone::NeedsYou };
                }
            }
            snapshot.menu = menu;
        }
        snapshot.now = now;
        if let Some(Request::SyncNow { path, branch }) = request {
            snapshot.queued.remove(&(path.clone(), branch.clone()));
        }
        snapshot.activity = activity;
        snapshot.syncing = syncing;
        snapshot.storage_warning = dispatch::storage_warning(self.save_retry());
        drop(snapshot);
        (self.changed)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dispatch::{Shown, SyncOutcome};

    fn save_fixture(store: &std::path::Path) -> (Worker, Receiver<()>) {
        let configuration = dispatch::launch(dispatch::StoredConfiguration::NoConfiguration).configuration;
        let now = clock::now();
        let mut notifications = crate::new_notifications_impl();
        let menu = dispatch::menu(&mut notifications, now.clone(), configuration.clone(), now.clone());
        let snapshot = Snapshot { paused: Default::default(), missing_local: Default::default(), missing_folders: Default::default(), settings_failure: None, recovery: Default::default(), unavailable_remotes: Default::default(), manual: Default::default(), access: vec![], auth:vec![], access_success:None, offline: false, notification_periods: Default::default(), reviews: Default::default(), routes: Default::default(), destinations: Default::default(), configuration: configuration.clone(), menu, now: now.clone(), syncing: false, storage_warning: StorageWarning::HideStorageWarning, startup_notice: StartupNotice::NoStartupNotice, activity: Activity::new(), queued: Default::default() };
        let (changes, published) = mpsc::channel();
        let worker = Worker {
            recovery: Default::default(),
            startup_notice: StartupNotice::NoStartupNotice,
            settings_failure: None,
            pending_save: None,
            network: None, work: Work::default(), previous: now, configuration,
            git: crate::new_git_impl(), notifications, workspace: crate::new_workspace_impl(),
            login: crate::new_login_item_impl(), store: store.to_owned(),
            snapshot: Arc::new(Mutex::new(snapshot)),
            changed: Box::new(move || changes.send(()).unwrap()),
        };
        (worker, published)
    }

    #[test]
    fn repository_pause_blocks_scheduled_work_and_failed_resume_keeps_it_paused() {
        use dispatch::{SyncMemory, SyncPlan};
        let dir = std::env::temp_dir().join(format!("dispatch-pause-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("state.json");
        let (mut worker, _updates) = save_fixture(&store);
        let path = RepositoryPath("/fixture/dispatch".into());
        let key = (path.clone(), Branch("main".into()));
        worker.configuration.repositories.0.push(dispatch::new_repository(path.clone(), Remote("origin".into()), key.1.clone()));
        worker.work.memory.insert(key.clone(), SyncMemory::PendingSync);
        worker.set_paused(path.clone(), true);
        let plan = |w: &Worker| w.work.prepare(&w.git, &w.configuration, &w.previous, &w.previous,
            &Network::Online, &Network::Offline, &Request::Scheduled).plans[&key].0.clone();
        assert_eq!(plan(&worker), SyncPlan::StandBy);
        std::fs::create_dir(store.with_extension("json.tmp")).unwrap();
        worker.set_paused(path.clone(), false);
        assert!(worker.snapshot.lock().unwrap().paused.contains(&path));
        assert!(worker.settings_failure.is_some());
        assert_eq!(plan(&worker), SyncPlan::StandBy);
        worker.work.memory.insert(key.clone(), SyncMemory::PendingManual);
        assert!(matches!(plan(&worker), SyncPlan::Reconnecting { .. }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_write_failure_does_not_publish_or_retry_a_proposal() {
        let dir = std::env::temp_dir().join(format!("dispatch-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("state.json");
        let (mut worker, _updates) = save_fixture(&store);
        let path = RepositoryPath("/fixture/dispatch".into());
        worker.configuration.repositories.0.push(dispatch::new_repository(path.clone(), Remote("origin".into()), Branch("main".into())));
        worker.save();
        let original = worker.configuration.clone();
        let blocked = store.with_extension("json.tmp");
        std::fs::create_dir_all(&blocked).unwrap();
        for command in [
            Command::SetPaused { path: path.clone(), paused: true },
            Command::SetPushesPerHour(PushesPerHour::One),
            Command::OverridePushesPerHour { path: path.clone(), choice: PushesPerHourChoice::OwnPushesPerHour { value: PushesPerHour::Two } },
            Command::OverrideDirection { path: path.clone(), choice: DirectionChoice::OwnDirection { value: Direction::PullOnly } },
            Command::SetDirection(Direction::PushOnly),
            Command::SetRetries(Retries::NoRetries),
            Command::OverrideRetries { path: path.clone(), edit: RetryEdit::DisableRetries },
            Command::RemoveRepository { path: path.clone() },
        ] {
            worker.handle(command);
            assert!(worker.snapshot.lock().unwrap().settings_failure.is_some());
            assert!(worker.work.paused.is_empty());
            assert_eq!(worker.configuration, original);
            assert_eq!(worker.snapshot.lock().unwrap().configuration, original);
            assert!(worker.pending_save.is_none());
            assert_eq!(dispatch::launch(storage::load(&store)).configuration, original);
        }
        worker.save();
        let pending = worker.pending_save.clone();
        worker.handle(Command::SetDirection(Direction::PullOnly));
        assert_eq!(worker.pending_save, pending);
        assert_eq!(worker.configuration, original);
        std::fs::remove_dir(&blocked).unwrap();
        worker.handle(Command::SetDirection(Direction::PushOnly));
        assert!(worker.pending_save.is_none());
        assert!(worker.snapshot.lock().unwrap().settings_failure.is_none());
        assert_eq!(worker.configuration.policy.direction, Direction::PushOnly);
        assert_eq!(worker.configuration, dispatch::launch(storage::load(&store)).configuration);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_save_retries_only_the_latest_snapshot() {
        let dir = std::env::temp_dir().join(format!("dispatch-save-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let store = dir.join("state.json");
        let (mut worker, published) = save_fixture(&store);
        worker.save();
        let original = std::fs::read(&store).unwrap();
        let blocked = store.with_extension("json.tmp");
        std::fs::create_dir(&blocked).unwrap();
        worker.configuration.policy.direction = Direction::PushOnly;
        worker.save();
        let warning = |w: &Worker| w.snapshot.lock().unwrap().storage_warning.clone();
        assert_eq!(warning(&worker), StorageWarning::HideStorageWarning);
        let first = worker.pending_save.clone().unwrap();
        assert_eq!(first.1, SaveRetry::RetryInFiveSeconds);
        assert_eq!(std::fs::read(&store).unwrap(), original);
        worker.configuration.policy.direction = Direction::PullOnly;
        worker.save();
        assert_eq!(worker.pending_save.as_ref(), Some(&first));
        assert_eq!(warning(&worker), StorageWarning::HideStorageWarning);
        assert!(published.try_recv().is_err());
        let prior = worker.snapshot.lock().unwrap().now.clone();

        // Shorten the deadline and let the real timeout wake the worker.
        // The scheduled tick must still be due at its original deadline.
        let (_tx, rx) = mpsc::channel();
        let wake = |worker: &mut Worker| {
            let now = Instant::now();
            worker.pending_save.as_mut().unwrap().0 = now + Duration::from_millis(5);
            let tick = now + Duration::from_millis(100);
            assert!(matches!(worker.wait(&rx, tick, &Default::default()), Err(RecvTimeoutError::Timeout)));
            assert!(Instant::now() >= tick);
        };
        wake(&mut worker);
        assert_eq!(worker.pending_save.as_ref().unwrap().1, SaveRetry::RetryInOneMinute);
        assert_eq!(warning(&worker), StorageWarning::ShowStorageWarning);
        assert!(published.try_recv().is_ok());
        wake(&mut worker);
        assert_eq!(warning(&worker), StorageWarning::ShowStorageWarning);
        assert!(published.try_recv().is_err());
        std::fs::remove_dir(&blocked).unwrap();
        wake(&mut worker);
        assert!(worker.pending_save.is_none());
        assert_eq!(warning(&worker), StorageWarning::HideStorageWarning);
        assert_eq!(worker.snapshot.lock().unwrap().now, prior);
        assert!(published.try_recv().is_ok());
        assert!(published.try_recv().is_err());

        // A subsequent first retry succeeds without ever displaying a warning.
        std::fs::create_dir(&blocked).unwrap();
        worker.save();
        assert_eq!(worker.save_retry(), SaveRetry::RetryInFiveSeconds);
        std::fs::remove_dir(&blocked).unwrap();
        wake(&mut worker);
        assert!(worker.pending_save.is_none());
        assert!(published.try_recv().is_err());
        let restored = dispatch::launch(storage::load(&store)).configuration;

        // An ordinary successful save also cancels a pending retry.
        std::fs::create_dir(&blocked).unwrap();
        worker.save();
        assert!(worker.pending_save.is_some());
        std::fs::remove_dir(&blocked).unwrap();
        worker.save();
        assert!(worker.pending_save.is_none());
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(restored.policy.direction, Direction::PullOnly);
    }

    #[test]
    fn leaving_a_branch_alone_clears_only_its_failure() {
        let path = RepositoryPath("/fixture/app".into());
        let branch = Branch("main".into());
        let other = Branch("feature".into());
        let remote = Remote("origin".into());
        let mut configuration = dispatch::launch(dispatch::StoredConfiguration::NoConfiguration).configuration;
        configuration.repositories.0.push(dispatch::new_repository(path.clone(), remote.clone(), branch.clone()));
        let mut notifications = crate::new_notifications_impl();
        for name in [&branch, &other] {
            notifications.sync_failed(path.clone(), remote.clone(), name.clone(), SyncOutcome::Unreachable);
        }
        let now = clock::now();
        let menu = dispatch::menu(&mut notifications, now.clone(), configuration.clone(), now.clone());
        let snapshot = Snapshot { paused: Default::default(), missing_local: Default::default(), missing_folders: Default::default(), settings_failure: None, recovery: Default::default(), unavailable_remotes: Default::default(), manual: Default::default(), access: vec![], auth:vec![], access_success:None, offline: false, notification_periods: Default::default(), reviews: Default::default(), routes: Default::default(), destinations: Default::default(), configuration: configuration.clone(), menu, now: now.clone(), syncing: false, storage_warning: StorageWarning::HideStorageWarning, startup_notice: StartupNotice::NoStartupNotice, activity: Activity::new(), queued: Default::default() };
        let store = std::env::temp_dir().join(format!("dispatch-dismiss-{}.json", std::process::id()));
        let mut worker = Worker {
            recovery: Default::default(),
            startup_notice: StartupNotice::NoStartupNotice,
            settings_failure: None,
            pending_save: None,
            network: None,
            work: Work::default(),
            previous: now,
            configuration,
            git: crate::new_git_impl(),
            notifications,
            workspace: crate::new_workspace_impl(),
            login: crate::new_login_item_impl(),
            store,
            snapshot: Arc::new(Mutex::new(snapshot)),
            changed: Box::new(|| {}),
        };
        let showing = Shown::Showing { outcome: SyncOutcome::Unreachable };
        worker.pending_save = Some((Instant::now(), SaveRetry::RetryInOneMinute));
        let original = worker.configuration.clone();
        worker.handle(Command::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
        assert_eq!(worker.configuration, original);
        assert_eq!(worker.notifications.current(path.clone(), branch.clone()), showing);
        worker.handle(Command::TrackBranch { path: path.clone(), branch: branch.clone() });
        worker.handle(Command::TrackAt { path: path.clone(), branch: branch.clone(), remote: remote.clone() });
        assert_eq!(worker.configuration, original);
        assert!(worker.work.destinations.is_empty());
        worker.pending_save = None;
        worker.handle(Command::LeaveBranchAlone { path: path.clone(), branch: other.clone() });
        assert_eq!(worker.notifications.current(path.clone(), other.clone()), showing);
        assert_eq!(worker.notifications.current(path.clone(), branch.clone()), showing);
        let before = worker.configuration.repositories.0[0].branches.0[0].state.clone();
        worker.handle(Command::LeaveBranchAlone { path: path.clone(), branch: branch.clone() });
        std::fs::remove_file(&worker.store).unwrap();
        let row = &worker.configuration.repositories.0[0].branches.0[0];
        assert_eq!(row.decision, dispatch::BranchDecision::LeftAlone);
        assert_eq!(row.state, before);
        assert_eq!(worker.notifications.current(path.clone(), branch), Shown::NothingShown);
        assert_eq!(worker.notifications.current(path, other), showing);
    }
}
