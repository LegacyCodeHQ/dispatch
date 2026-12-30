//! Rust mirrors of the Buttermilk model's types (`dispatch.bm`) that the views read.
//!
//! Names and shapes match the model so the generated crate can replace this module: a model
//! record is a struct with the same field names, a model choice is an enum with the same
//! cases. Only the types the screens draw from are mirrored.
//!
//! Where a screen shows something the model does not carry yet (when the earlier attempts ran),
//! the row has a [`RowCopy`] beside it. See the crate README.

/// Minutes since the Unix epoch, in the user's time zone for display (`EpochMinutes`).
pub type EpochMinutes = i64;
pub type RepositoryPath = String;
pub type Remote = String;
pub type Branch = String;
pub type Minute = u8;

/// `Tone`: how much a row asks of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Calm,
    Waiting,
    NeedsYou,
}

/// `RepositoryStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepositoryStatus {
    FirstSyncPending,
    UpToDate,
    Pushed,
    FastForwarded,
    RetryPending,
    Rejected,
    Unreachable,
    Blocked,
    Diverged,
    NeedsPull,
    NeedsPush,
    RemoteGone,
}

/// `NextSlot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextSlot {
    ThisHour { minute: Minute },
    NextHour,
}

/// `NextSync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextSync {
    ScheduledAt { instant: EpochMinutes },
    DueNow,
    RetryAt { instant: EpochMinutes },
    Slot { next: NextSlot },
}

/// `Fix`: the one action that resolves a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    NoFix,
    OpenTerminal,
    ChangeRemote,
    CheckConnection,
}

/// `CommitCount`.
pub type CommitCount = u32;

/// `Divergence`: last measured incoming or diverged history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Divergence {
    NotDiverged,
    BehindBy { count: CommitCount },
    DivergedBy { ahead: CommitCount, behind: CommitCount },
}

/// `MenuRow`: one tracked branch in the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    pub path: RepositoryPath,
    pub branch: Branch,
    pub status: RepositoryStatus,
    pub tone: Tone,
    pub next: NextSync,
    pub fix: Fix,
    pub divergence: Divergence,
}

/// `MenuState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuState {
    NoRepositories,
    SomeRepositories { tone: Tone },
}

/// `NotificationNotice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationNotice {
    NoNotice,
    AllowNotifications,
    NotificationsOff,
}

/// `NewBranch`: a branch found that nobody has decided about.
#[derive(Clone, Debug, PartialEq)]
pub struct NewBranch {
    pub path: RepositoryPath,
    pub branch: Branch,
}

/// `Menu`: everything the panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub state: MenuState,
    pub notice: NotificationNotice,
    pub rows: Vec<MenuRow>,
    pub new_branches: Vec<NewBranch>,
}

/// `Clock.Now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub instant: EpochMinutes,
    pub local_hour: i64,
    pub local_minute: Minute,
}

/// `PushesPerHour`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushesPerHour {
    One,
    Two,
    Three,
    Four,
    Five,
    Six,
}

/// `Direction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    PushAndPull,
    PushOnly,
    PullOnly,
}

/// `RetryCount`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryCount {
    OneRetry,
    TwoRetries,
    ThreeRetries,
}

/// `RetryDelay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryDelay {
    OneMinute,
    TwoMinutes,
    FiveMinutes,
}

/// `Retries`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retries {
    NoRetries,
    Retrying { count: RetryCount, delay: RetryDelay },
}

/// `Policy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub pushes_per_hour: PushesPerHour,
    pub direction: Direction,
    pub retries: Retries,
}

/// `PushesPerHourChoice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushesPerHourChoice {
    InheritPushesPerHour,
    OwnPushesPerHour { value: PushesPerHour },
}

/// `DirectionChoice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectionChoice {
    InheritDirection,
    OwnDirection { value: Direction },
}

/// `RetriesChoice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetriesChoice {
    InheritRetries,
    OwnRetries { value: Retries },
    OwnCount { value: Retries },
    OwnDelay { value: Retries },
}

/// `Overrides`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overrides {
    pub pushes_per_hour: PushesPerHourChoice,
    pub direction: DirectionChoice,
    pub retries: RetriesChoice,
}

/// `Repository`.
#[derive(Clone, Debug, PartialEq)]
pub struct Repository {
    pub path: RepositoryPath,
    pub remote: Remote,
    pub overrides: Overrides,
}

/// `BranchDecision`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchDecision {
    Found { found_at: EpochMinutes },
    Asked,
    Tracked,
    LeftAlone,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DestinationProblem {
    NoRemotes,
    Failed(String),
}

/// `TrackedBranch`, without its `SyncState`, which no screen draws directly.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackedBranch {
    pub source: Option<Remote>,
    pub separated: bool,
    pub route: Option<String>,
    pub destination: Remote,
    pub problem: Option<DestinationProblem>,
    pub branch: Branch,
    pub decision: BranchDecision,
}

/// `TrackedRepository`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackedRepository {
    pub repository: Repository,
    pub branches: Vec<TrackedBranch>,
}

/// `OnboardingStep`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    WelcomeStep,
    NotificationsStep,
    LoginStep,
    RepositoryStep,
}

impl OnboardingStep {
    pub const ALL: [OnboardingStep; 4] = [
        OnboardingStep::WelcomeStep,
        OnboardingStep::NotificationsStep,
        OnboardingStep::LoginStep,
        OnboardingStep::RepositoryStep,
    ];

    /// Where the step falls, from 0.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// `Onboarding`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onboarding {
    OnboardingAt { step: OnboardingStep },
    Onboarded,
}

/// `Configuration`.
#[derive(Clone, Debug, PartialEq)]
pub struct Configuration {
    pub onboarding: Onboarding,
    pub policy: Policy,
    pub repositories: Vec<TrackedRepository>,
}

/// `RepositoryProblem`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepositoryProblem {
    AlreadyTracked,
    NotARepository,
    NoRemote,
    DetachedHead,
    UnknownRemote,
}

/// `RepositoryCheck`.
#[derive(Clone, Debug, PartialEq)]
pub enum RepositoryCheck {
    Problem { problem: RepositoryProblem },
    Ready { remotes: Vec<Remote>, branch: Branch, route: Option<dispatch::PeriodRoute> },
}

// The screens' own state: what the platform layer knows that the model does not decide.

/// Copy for a row that the model does not carry yet. `None` uses the copy derived from the
/// row's status and next sync.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowCopy {
    pub missing_local: bool,
    pub recreating: bool,
    pub transfer: Option<(u64,dispatch_agent::engine::Transfer,Option<i32>,String)>,
    pub paused_access: Option<String>,
    pub flash_opacity: f32,
    pub manual_recheck: bool,
    pub confirming_recreation: bool,
    pub route: Option<String>,
    pub push_target: Option<String>,
    pub schedule: Option<String>,
    /// Live branch action. Standalone specimens can omit the action.
    pub sync: Option<dispatch::SyncPhase>,
    /// Replaces the status pill's label.
    pub status: Option<String>,
    /// The sentence under the name, for rows that need attention.
    pub detail: Option<String>,
    pub recovery: Option<(dispatch::PullSeverity, String)>,
    /// Positive count relative to the local remote-tracking ref.
    pub pending: Option<String>,
    pub pending_badge: Option<dispatch::PendingLabel>,
    /// Most recent confirmed success for this branch.
    pub last_success: Option<String>,
    /// The monospaced timing line.
    pub next: Option<String>,
}

/// The panel: the model's `Menu` and the things only the app knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub offline: bool,
    pub repositories: Vec<RepositorySummary>,
    /// Priority while showing remote verification or a route conflict.
    pub remote_attention: Option<dispatch::PanelPriority>,
    pub storage_warning: bool,
    pub can_add_repository: bool,
    pub decisions_paused: bool,
    pub menu: Menu,
    /// Copy for `menu.rows`, by index.
    pub copy: Vec<RowCopy>,
    pub now: Now,
    /// When an undecided branch will be asked about.
    pub ask_at: Option<EpochMinutes>,
    pub repository_count: usize,
    pub branch_count: usize,
    /// The branch a notification click asked to show, highlighted like a row that needs you.
    pub highlight: Option<(RepositoryPath, Branch)>,
}

/// Which pane the settings window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsPane {
    About,
    General,
    Notifications,
    Repository { path: RepositoryPath },
}

/// The settings window.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub update: (dispatch::UpdatePhase,dispatch::LookupResult,String),
    pub can_update: bool,
    pub ignored_expanded: bool,
    pub paused: std::collections::HashSet<String>,
    pub repository_priority: std::collections::HashMap<RepositoryPath, dispatch::PanelPriority>,
    pub missing_folders: std::collections::HashSet<String>,
    pub sync_notices: std::collections::HashMap<RepositoryPath, dispatch::SettingsSyncNotice>,
    pub branch_warnings: std::collections::HashMap<(String, String), &'static str>,
    pub relocation_error: Option<(String, &'static str)>,
    pub storage_warning: bool,
    pub login_needs_approval: bool,
    pub permission: Option<NotificationNotice>,
    pub save_failed: bool,
    pub configuration: Configuration,
    pub pane: SettingsPane,
    /// Each tracked repository's loudest tone, for the sidebar.
    pub tones: Vec<(RepositoryPath, Tone)>,
    pub open_at_login: bool,
    /// When an undecided branch will be asked about.
    pub ask_at: Option<EpochMinutes>,
}

/// The onboarding window.
#[derive(Clone, Debug, PartialEq)]
pub struct OnboardingWindow {
    pub step: OnboardingStep,
    pub open_at_login: bool,
    /// The login item still needs approval in System Settings.
    pub login_needs_approval: bool,
    /// The folder picked on the last step and what checking it found.
    pub folder: Option<RepositoryPath>,
    pub check: Option<RepositoryCheck>,
    pub policy: Policy,
}

/// The Add Repository sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum AddRepository {
    Choosing,
    Checking { path: RepositoryPath },
    Checked { path: RepositoryPath, check: RepositoryCheck, remote: Remote, policy: Policy },
}

/// Only the public presentation fields of the live access incident.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthBanner {
    pub id: String,
    pub route: dispatch::AuthRoute,
    pub phase: dispatch::AuthPhase,
    pub cause: dispatch::AccessCause,
    pub remote: dispatch::Remote,
}

/// Group menu indices by the configured path, then by publication remote.
#[derive(Clone, Debug, PartialEq)]
pub struct RepositorySummary {
    pub auto_sync_paused: bool,
    pub auth: Option<AuthBanner>,
    pub restored: f32,
    pub replacement: Option<(String,String)>,
    pub recovery: Vec<(String, dispatch_agent::engine::AddressReview)>,
    pub remote_issue: Option<dispatch_agent::engine::RemoteIssue>,
    pub access: Vec<(dispatch::AccessCause, String)>,
    pub flash_opacity: f32,
    pub path: String,
    pub remotes: Vec<(String, Vec<usize>)>,
    pub attention: dispatch::RepositoryAttention,
    pub has_success: bool,
    pub schedule: String,
}

impl RepositorySummary {
    /// Roll up the model's per-branch labels across this repository's remotes.
    pub fn pending_pushes(&self, copy: &[RowCopy]) -> Option<u64> {
        if self.auto_sync_paused { return None; }
        let mut total = 0;
        for &i in self.remotes.iter().flat_map(|(_, rows)| rows) {
            if copy[i].sync == Some(dispatch::SyncPhase::Syncing) { return None; }
            if let Some(dispatch::PendingLabel::ToPush { count }) = &copy[i].pending_badge {
                total += u64::try_from(count.0).ok()?;
            }
        }
        (total > 0).then_some(total)
    }
}

#[test]
fn repository_push_count_is_scoped_to_idle_outgoing_branches() {
    use dispatch::{CommitCount, PendingLabel, SyncPhase};
    let mut p = crate::fixtures::home_panel("home-calm-home");
    let repo = &mut p.repositories[0];
    let push = |n| Some(PendingLabel::ToPush { count: CommitCount(n) });
    for c in &mut p.copy {
        c.sync = Some(SyncPhase::Idle);
        c.pending_badge = None;
    }
    p.copy[3].pending_badge = push(7); // another repository
    p.copy[1].pending_badge = Some(PendingLabel::LocalOnly { count: CommitCount(9) });
    assert_eq!(repo.pending_pushes(&p.copy), None);
    p.copy[0].pending_badge = push(2);
    p.copy[2].pending_badge = push(3); // second remote
    assert_eq!(repo.pending_pushes(&p.copy), Some(5));
    p.copy[1].sync = Some(SyncPhase::Syncing);
    assert_eq!(repo.pending_pushes(&p.copy), None);
    p.copy[1].sync = Some(SyncPhase::Idle);
    repo.auto_sync_paused = true;
    assert_eq!(repo.pending_pushes(&p.copy), None);
}
