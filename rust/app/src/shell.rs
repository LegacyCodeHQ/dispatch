//! The menu-bar app: an accessory app (no Dock icon) with a tray icon that drops the panel
//! below itself, a settings window, the Add Repository sheet and the onboarding window, all
//! drawing what the engine publishes and sending it what the person asks.
//!
//! The engine (`dispatch_agent::engine`) owns the configuration on its own thread. Every window keeps
//! the latest [`Snapshot`]; when the engine says it changed, each window is handed the new one
//! (`AppHandle::update`) and redraws. Buttons send the engine a [`Command`]; anything that waits
//! for an answer (adding a repository, the login item, notification permission, checking a
//! folder) waits on a thread of its own, never on the interface's.

use crate::identity::BUILD;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;

use dispatch_agent::engine::{Command, Engine, Snapshot};
use dispatch as m;
use rune::{
    App, AppHandle, AppSpec, Cx, El, FileDialogOptions, Key, KeyEvent, MessageButton, MessageDialog, PopupItem,
    PopupMenu, Titlebar, Tray, TrayEvent, TraySpec, Tx, TxHandler, WindowOptions, WindowSpec, el,
};

use crate::components::BUTTERMILK_URL;
use crate::from_model;
use crate::present;
use crate::screens::Chrome;
use crate::screens::add_repository::{AddAct, REMOTE_KEY, add_repository_with};
use crate::screens::onboarding::{OnboardingAct, settings_notice};
use crate::screens::panel::{PanelAct, TrackingDraft, panel_with_update};
use crate::screens::settings::{SettingsAct, popup_key, settings_with};
use crate::theme::{Theme, grid};
use crate::tray_icon;
use crate::view_model::{self as v, AddRepository, NotificationNotice, SettingsPane};

/// The tray lives as long as the app; dropping it removes the icon.
static TRAY: Mutex<Option<Tray>> = Mutex::new(None);
/// Whether the panel is showing, so a click on the icon toggles it.
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
/// Whether the icon shows the badge for a branch that needs you.
static BADGED: AtomicBool = AtomicBool::new(false);
/// Numbers each folder check, so an answer for a folder chosen earlier is dropped.
static CHECKS: AtomicU64 = AtomicU64::new(0);
/// Points between the bottom of the menu bar and the panel.
const PANEL_GAP: f32 = 6.0;

/// What every window and thread reaches: the engine and each window's handle.
struct Shared {
    toast: crate::toast::DesktopToast,
    engine: Engine,
    panel: AppHandle<PanelWindow>,
    settings: AppHandle<SettingsWindow>,
    add: AppHandle<AddWindow>,
    onboarding: AppHandle<OnboardingState>,
    /// The primary display's scale, for placing the panel in pixels.
    scale: f32,
}

/// The running app's [`Shared`], set once its windows are built (again by each test).
static SHARED: Mutex<Option<&'static Shared>> = Mutex::new(None);

fn try_shared() -> Option<&'static Shared> {
    *SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

fn shared() -> &'static Shared {
    try_shared().expect("the app's windows exist before anything is pressed")
}

fn admitted(op:m::DispatchOperation)->bool {
    shared().engine.updates.allows(op)
}

fn send(command: Command) {
    shared().engine.send(command);
}

// Reserve before spawning, so even a queued folder scan is visible to the restart gate.
fn background(task: impl FnOnce() + Send + 'static) {
    let Some(lease) = shared().engine.updates.begin(m::DispatchOperation::BackgroundCheck) else {return};
    std::thread::spawn(move || {
        let _lease = lease;
        task();
    });
}

/// Runs `then` with the answer to a command once it comes, on a thread of its own.
fn when<T: Send + 'static>(answer: Receiver<T>, then: impl FnOnce(T) + Send + 'static) {
    background(move || {
        if let Ok(value) = answer.recv() {
            then(value);
        }
    });
}

/// Use the same profile as the bundle, including on login and notification launches.
pub fn store_path() -> PathBuf {
    dispatch_agent::storage::default_path(&BUILD.location)
}

/// Opens Buttermilk's page: "Built with Buttermilk" is a link the interface follows itself.
fn open_buttermilk(tx: &mut Tx) {
    if !admitted(m::DispatchOperation::BrandingLink) { return; }
    if let Err(err) = tx.open_url(BUTTERMILK_URL) {
        eprintln!("dispatch: couldn't open {BUTTERMILK_URL}: {err:?}");
    }
}

/// Hands every window the engine's latest snapshot. Called on the engine's thread.
fn changed() {
    let Some(sh) = try_shared() else { return };
    let snapshot = sh.engine.snapshot();
    let for_panel = snapshot.clone();
    sh.panel.update(move |s, tx| {
        badge(&for_panel);
        let left_alone = |path: &str, branch: &str| for_panel.configuration.repositories.0.iter().any(|r|
            r.repository.path.0 == path && r.branches.0.iter().any(|b| b.branch.0 == branch && b.decision == m::BranchDecision::LeftAlone));
        s.deleted.retain(|(path,name,_)|for_panel.configuration.repositories.0.iter().any(|r|r.repository.path.0==*path &&
            !r.branches.0.iter().any(|b|b.branch.0==*name)));
        if let m::PanelPage::PanelDetails{path,..}=&s.page {
            if let Some(repo)=for_panel.configuration.repositories.0.iter().find(|r|r.repository.path==*path) {
                for (i,b) in s.snapshot.menu.new_branches.0.iter().filter(|b|b.path==*path).enumerate(){
                    if !repo.branches.0.iter().any(|r|r.branch==b.branch) {
                        s.deleted.push((path.0.clone(),b.branch.0.clone(),i));
                    }
                }
            }
        }
        let completed = s.ignored_target.take_if(|(p,b)| !left_alone(p,b));
        s.tracking.retain(|d| left_alone(&d.path, &d.branch) ||
            for_panel.menu.new_branches.0.iter().any(|b| b.path.0 == d.path && b.branch.0 == d.branch));
        s.ignored.retain(|d| left_alone(&d.path, &d.branch));
        for b in &s.snapshot.menu.new_branches.0 {
            let path = &b.path.0;
            let branch = &b.branch.0;
            if !left_alone(path, branch) { continue; }
            let Some(old) = s.snapshot.configuration.repositories.0.iter().find(|r|r.repository.path==b.path)
                .and_then(|r|r.branches.0.iter().find(|v|v.branch==b.branch)) else {continue};
            let row=m::inbox_step(m::InboxRow{decision:old.decision.clone(),draft:m::InboxDraft::Collapsed,undo:m::InboxUndo::NoUndo},m::InboxEvent::IgnoreNew);
            if row.undo==m::InboxUndo::NoUndo {continue}
            let mut index=s.snapshot.menu.new_branches.0.iter().filter(|v|v.path==b.path).take_while(|v|v.branch!=b.branch).count();
            for d in s.ignored.iter().filter(|d|d.path==*path) {
                if d.index<=index {index+=1;}
            }
            s.ignored.push(Ignored{path:path.clone(),branch:branch.clone(),row,index,last:tx.clock(),hovered:false});
            s.ignored.sort_by_key(|d|d.index);
            tx.wake_after(std::time::Duration::ZERO);
        }
        s.stopped.retain(|d| left_alone(&d.path, &d.branch));
        // Start the timer only when the worker publishes a successful stop.
        for (index, row) in s.snapshot.menu.rows.0.iter().enumerate() {
            if matches!(s.snapshot.phase(&row.path, &row.branch), m::SyncPhase::VerificationReadOnly | m::SyncPhase::VerificationWarning | m::SyncPhase::MissingWritable | m::SyncPhase::MissingReadOnly)
                && left_alone(&row.path.0, &row.branch.0)
            {
                let state = m::stop_tracking_step(m::StopTrackingState::TrackedPaused, m::StopTrackingEvent::StopPaused);
                let destination = |r: &m::MenuRow| {
                    let key = (r.path.clone(), r.branch.clone());
                    s.snapshot.routes.get(&key).map(|route| route.push.remote.clone())
                        .or_else(|| s.snapshot.destinations.get(&key).cloned())
                        .or_else(|| s.snapshot.configuration.repositories.0.iter().find(|repo| repo.repository.path == r.path)
                            .map(|repo| repo.repository.remote.clone()))
                };
                let Some(remote) = destination(row) else { continue };
                let index = s.snapshot.menu.rows.0[..index].iter()
                    .filter(|r| r.path == row.path && destination(r).as_ref() == Some(&remote)).count();
                s.stopped.push(Stopped {
                    remote: remote.0,
                    path: row.path.0.clone(), branch: row.branch.0.clone(), index, state, last: tx.clock(), hovered: false,
                });
                tx.wake_after(std::time::Duration::ZERO);
            }
        }
        if let Some(key) = &s.recreation
            && (for_panel.offline || for_panel.phase(&key.0, &key.1) != m::SyncPhase::MissingWritable
                || for_panel.notification_periods.get(key) != s.snapshot.notification_periods.get(key)
                || for_panel.routes.get(key) != s.snapshot.routes.get(key)
                || for_panel.destinations.get(key) != s.snapshot.destinations.get(key)) {
            s.recreation = None;
        }
        s.reviewed.retain(|key| for_panel.reviews.contains(key));
        if let m::PanelPage::PanelDetails {path,..}=&s.page
            && !for_panel.configuration.repositories.0.iter().any(|r| &r.repository.path==path) {
            s.page=m::PanelPage::PanelList;
            s.highlight = None;
            s.flash.targets.clear();
        }
        if s.replacement.as_ref().is_some_and(|(path,remote,_,review)|
            for_panel.recovery.get(&(path.clone(),remote.clone()))!=Some(review)) {
            s.replacement=None;
        }
        s.snapshot = for_panel;
        if s.snapshot.access_success.is_some() {tx.wake_after(std::time::Duration::ZERO);}
        if let Some((p,b)) = completed
            && matches!(&s.page,m::PanelPage::PanelDetails {path,..} if path.0 == p)
            && s.snapshot.menu.rows.0.iter().any(|r|r.path.0==p && r.branch.0==b) {
            reveal_branch(s,tx,m::RepositoryPath(p),m::Branch(b));
        }
        s.refresh_counts();
    });
    let for_settings = snapshot.clone();
    sh.settings.update(move |s, tx| {
        if let SettingsPane::Repository { path } = &s.pane
            && !for_settings.configuration.repositories.0.iter().any(|r| &r.repository.path.0 == path) {
            // Only a published removal changes the selection. The previous order
            // still contains the deleted row, so it identifies both neighbours.
            let previous = &s.snapshot.configuration.repositories;
            let removed = m::RepositoryPath(path.clone());
            s.separated.retain(|(repo, _)| repo != path);
            if s.remote_problem.as_ref().is_some_and(|(repo, _, _)| repo == path) {
                s.remote_problem = None;
            }
            if previous.0.len() == for_settings.configuration.repositories.0.len()
                && let Some(i) = previous.0.iter().position(|r| r.repository.path == removed) {
                let path = for_settings.configuration.repositories.0[i].repository.path.0.clone();
                tx.scroll_center_unless_visible_in_instant("settings-repositories", format!("settings-repo-{path}"));
                s.pane = SettingsPane::Repository {path};
            } else {
            s.pane = match m::selection_after_removal(previous.clone(), removed) {
                m::RemovalSelection::ShowRepository { path } => {
                    tx.scroll_center_unless_visible_in_instant("settings-repositories", format!("settings-repo-{}", path.0));
                    SettingsPane::Repository { path: path.0 }
                }
                m::RemovalSelection::ShowGeneral => SettingsPane::General,
            };
            }
        }
        if let SettingsPane::Repository {path} = &s.pane {
            s.ignored_expanded &= for_settings.configuration.repositories.0.iter().any(|r|
                &r.repository.path.0 == path && r.branches.0.iter().any(|b| b.decision == m::BranchDecision::LeftAlone));
        }
        s.snapshot = for_settings;
    });
    let for_add = snapshot.clone();
    let blocked = !from_model::can_add_repository(&for_add);
    sh.add.update(move |s, _| {
        if blocked && let Some(review) = &mut s.review { review.storage_notice_seen = true; }
        s.snapshot = for_add;
    });
    sh.onboarding.update(move |s, _| {
        let done = snapshot.configuration.onboarding == m::Onboarding::Onboarded;
        s.apply_snapshot(snapshot);
        if done && shared().onboarding.is_visible() {
            shared().onboarding.close();
        }
    });
}

fn needs_you(s: &Snapshot) -> bool {
    let discoveries = if s.menu.new_branches.0.is_empty() {
        m::DiscoveryPresence::NoDiscoveries
    } else {
        m::DiscoveryPresence::PendingDiscoveries
    };
    let badged = |state| {
        m::menu_badge(state, s.storage_warning.clone(), discoveries.clone()) == m::MenuBadge::AttentionDot
    };
    if !s.access.is_empty() { return badged(m::MenuState::SomeRepositories { tone: m::Tone::NeedsYou }); }
    // The panel also calls automatically resuming pulls blocked. Check the
    // underlying phase so one such row cannot mask another row's error.
    if matches!(s.menu.state, m::MenuState::SomeRepositories { tone: m::Tone::NeedsYou })
        && !s.menu.rows.0.is_empty()
    {
        return s.menu.rows.0.iter().any(|row| {
            let tone = m::badge_tone(row.tone.clone(), s.phase(&row.path, &row.branch));
            badged(m::MenuState::SomeRepositories { tone })
        });
    }
    badged(s.menu.state.clone())
}

fn tooltip(needs_you: bool) -> String {
    if needs_you { format!("{} — needs attention", BUILD.name.0) } else { BUILD.name.0.clone() }
}

/// Puts the badge on the menu-bar icon while a discovery, branch or storage needs attention, and takes it off after.
fn badge(s: &Snapshot) {
    let needs = needs_you(s);
    if BADGED.swap(needs, Ordering::Relaxed) != needs {
        with_tray(|tray| {
            if let Err(err) = tray.set_icon(tray_icon::icon(needs)) {
                eprintln!("dispatch: couldn't change the menu-bar icon: {err}");
            }
            tray.set_tooltip(&tooltip(needs));
        });
    }
}

fn with_tray(f: impl FnOnce(&Tray)) {
    if let Ok(guard) = TRAY.lock()
        && let Some(tray) = guard.as_ref()
    {
        f(tray);
    }
}

// The panel.

struct Ignored {
    path: String,
    branch: String,
    index: usize,
    row: m::InboxRow,
    last: f64,
    hovered: bool,
}

impl Ignored {
    fn advance(&mut self, now: f64) {
        let elapsed = ((now - self.last).max(0.0) * 1000.0).floor() as i32;
        self.last += f64::from(elapsed) / 1000.0;
        let event = if self.hovered {
            m::InboxEvent::HoverTime
        } else {
            m::InboxEvent::ActiveTime {
                millis: m::InboxMillis(elapsed),
            }
        };
        self.row = m::inbox_step(self.row.clone(), event);
    }
}

fn poll_ignored(s: &mut PanelWindow, now: f64, tx: &mut Tx) -> bool {
    if s.stop_timers_paused {
        return false;
    }
    let before = s.ignored.len();
    let mut expired = Vec::new();
    s.ignored.retain_mut(|item| {
        item.advance(now);
        if let m::InboxUndo::Reversible { elapsed, .. } = &item.row.undo {
            if !item.hovered {
                tx.wake_at(item.last + f64::from(5000 - elapsed.0) / 1000.0);
            }
            true
        } else {
            expired.push((item.path.clone(), item.index));
            false
        }
    });
    for item in &mut s.ignored {
        item.index -= expired
            .iter()
            .filter(|(p, i)| *p == item.path && *i < item.index)
            .count();
    }
    before != s.ignored.len()
}

fn undo_rows(ignored: &[Ignored], deleted: &[(String,String,usize)], t: &Theme, paused: bool) -> Vec<(String, usize, El)> {
    use crate::components::{line, spacer};
    let mut result = Vec::new();
    for item in ignored {
        let (path, branch) = (item.path.clone(), item.branch.clone());
        let mut undo = crate::components::secondary_feedback(rune::row(), t)
            .role("button")
            .label("Undo")
            .w(54.0)
            .h(20.0)
            .center()
            .radius(4.0)
            .child(line("Undo", crate::theme::ty::CAPTION).color(t.accent));
        if paused {
            undo = undo.disabled(true).opacity(0.5);
        } else {
            undo = undo.on_press(TxHandler::new(move |s: &mut PanelWindow, tx| {
                let Some(item) = s.ignored.iter_mut().find(|d| d.path == path && d.branch == branch) else {
                    return;
                };
                item.advance(tx.clock());
                send(Command::UndoIgnore {
                    path: m::RepositoryPath(path.clone()),
                    branch: m::Branch(branch.clone()),
                    row: item.row.clone(),
                });
            }));
        }
        let (path, branch) = (item.path.clone(), item.branch.clone());
        let row = rune::row()
            .w_full()
            .h(52.0)
            .px(16.0)
            .items_center()
            .gap(8.0)
            .child(rune::el().size(6.0, 6.0).radius(3.0).fill(t.text_2))
            .child(
                line(
                    branch.clone(),
                    rune::TextStyle::new(13.0, 400.0)
                        .lh(17.0)
                        .family(rune::Family::Named("JetBrains Mono")),
                )
                .color(t.text_2)
                .shrink()
                .truncate_middle()
                .help_when_truncated(branch.clone()),
            )
            .child(spacer())
            .child(line("Ignored", crate::theme::ty::CAPTION).color(t.text_2))
            .child(undo)
            .on_hover_change(move |s: &mut PanelWindow, inside, tx| {
                if let Some(item) = s.ignored.iter_mut().find(|d| d.path == path && d.branch == branch) {
                    item.advance(tx.clock());
                    item.hovered = inside;
                    tx.wake_after(std::time::Duration::ZERO);
                }
            });
        result.push((item.path.clone(), item.index, row));
    }
    for (path, branch, index) in deleted {
        let (p, b) = (path.clone(), branch.clone());
        let caption = rune::TextStyle::new(11.0, 400.0)
            .lh(14.0)
            .family(rune::Family::Named("Public Sans"));
        let dismiss = crate::components::secondary_feedback(rune::row(), t)
            .role("button")
            .label("Dismiss")
            .w(58.0)
            .h(20.0)
            .center()
            .radius(4.0)
            .child(line("Dismiss", caption).color(t.text))
            .on_press(TxHandler::new(move |s: &mut PanelWindow, _| {
                if m::inbox_presence(m::InboxPresence::DeletedNotice, m::PresenceEvent::DismissDeleted)
                    == m::InboxPresence::AbsentBranch
                {
                    s.deleted.retain(|(path, name, _)| *path != p || *name != b);
                }
            }));
        let title = line(
            branch.clone(),
            rune::TextStyle::new(13.0, 400.0)
                .lh(17.0)
                .family(rune::Family::Named("JetBrains Mono")),
        )
        .color(t.text_2)
        .shrink()
        .truncate_middle()
        .text_decoration(rune::TextDecoration::strikethrough(0..branch.len()))
        .opacity(0.65);
        let row = rune::col()
            .h(66.0)
            .w_full()
            .px(16.0)
            .pt(15.0)
            .gap(2.0)
            .child(
                rune::row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(rune::el().size(6.0, 6.0).radius(3.0).fill(t.text_2).opacity(0.65))
                    .child(title)
                    .child(spacer())
                    .child(dismiss),
            )
            .child(
                rune::row()
                    .pl(14.0)
                    .items_center()
                    .gap(4.0)
                    .child(rune::icon(&crate::icons::INFO, 12.0).color(t.text_2))
                    .child(line("This branch was deleted locally.", caption).color(t.text_2)),
            );
        result.push((path.clone(), *index, row));
    }
    result.sort_by_key(|(_, i, _)| *i);
    result
}

pub(crate) fn sample_decision(t: &Theme, path: &str, name: &str, index: usize, deleted: bool) -> (String,usize,El) {
    let row = if deleted {
        undo_rows(&[], &[(path.into(),name.into(),index)],t,false)
    } else {
        let row = m::inbox_step(m::InboxRow {decision:m::BranchDecision::Asked,draft:m::InboxDraft::Collapsed,undo:m::InboxUndo::NoUndo},m::InboxEvent::IgnoreNew);
        undo_rows(&[Ignored {path:path.into(),branch:name.into(),index,row,last:0.0,hovered:false}],&[],t,false)
    };
    row.into_iter().next().unwrap()
}

struct Stopped {
    path: String,
    branch: String,
    index: usize,
    remote: String,
    state: m::StopTrackingState,
    last: f64,
    hovered: bool,
}

impl Stopped {
    fn advance(&mut self, now: f64) {
        let millis = ((now - self.last).max(0.0) * 1000.0).floor() as i32;
        self.last += f64::from(millis) / 1000.0;
        let event = if self.hovered { m::StopTrackingEvent::HoverStopped }
            else { m::StopTrackingEvent::StopTime { millis: m::InboxMillis(millis) } };
        self.state = m::stop_tracking_step(self.state.clone(), event);
    }
}

#[derive(Clone, Debug, PartialEq)]
enum FirstTarget {
    Discoveries,
    Repository(String),
    Branch(String, String),
}

struct PanelFlash {
    targets: std::collections::HashSet<String>,
    run: i32,
    state: m::HighlightState,
    started: f64,
    opacity: f32,
}

impl Default for PanelFlash {
    fn default() -> Self {
        Self { targets: Default::default(), run: 0, state: m::HighlightState::NoHighlight, started: 0.0, opacity: 0.0 }
    }
}

fn reveal_branch(s: &mut PanelWindow, tx: &mut Tx, path: m::RepositoryPath, branch: m::Branch) {
    s.recreation = None;
    s.page = m::navigate_panel(s.page.clone(), m::PanelNavigation::NotificationDetails { path: path.clone() });
    let key = format!("branch-{}-{}", path.0, branch.0);
    tx.scroll_center_unless_visible_in_instant("branch-list", key);
    s.flash.targets = [branch.0.clone()].into();
    s.highlight = Some(FirstTarget::Branch(path.0, branch.0));
    begin_flash(s, tx, "branch-list");
}

fn open_discovery(s: &mut PanelWindow, tx: &mut Tx, payload: &str) -> bool {
    let Some(sent) = dispatch_agent::decode_discoveries(payload) else { return false };
    let pending = &s.snapshot.menu.new_branches;
    let mut matches = Vec::new();
    for repo in &s.snapshot.configuration.repositories.0 {
        let path = &repo.repository.path;
        let landing = match sent.0.as_slice() {
            [one] if one.path == *path => match m::discovery_click(one.clone(), pending.clone()) {
                m::DiscoveryClick::OpenNewBranches => m::DiscoveryLanding::RevealSection,
                m::DiscoveryClick::NoPendingTarget => m::DiscoveryLanding::SkipDiscoveryRow,
            },
            [_] => continue,
            _ => m::discovery_group_row(path.clone(), sent.clone(), pending.clone()),
        };
        match landing {
            m::DiscoveryLanding::SkipDiscoveryRow => {}
            m::DiscoveryLanding::FlashRepository => matches.push(path.0.clone()),
            m::DiscoveryLanding::RevealSection => {
                s.page = m::navigate_panel(s.page.clone(), m::PanelNavigation::NotificationDetails { path: path.clone() });
                s.recreation = None;
                s.highlight = Some(FirstTarget::Discoveries);
                s.flash.targets.clear();
                tx.scroll_to_instant("branch-list", 0.0, 0.0);
                begin_flash(s, tx, "branch-list");
                return true;
            }
        }
    }
    reveal_repositories(s, tx, matches)
}

fn reveal_repositories(s: &mut PanelWindow, tx: &mut Tx, paths: Vec<String>) -> bool {
    if paths.is_empty() { return false; }
    let panel = from_model::panel(&s.snapshot, None);
    let targets: std::collections::HashSet<_> = paths.into_iter().collect();
    let Some(first) = panel.repositories.iter().find(|r| targets.contains(&r.path)) else { return false };
    s.recreation = None;
    s.page = m::PanelPage::PanelList;
    s.flash.targets = panel.repositories.iter().filter(|r| targets.contains(&r.path)).map(|r| r.path.clone()).collect();
    s.highlight = Some(FirstTarget::Repository(first.path.clone()));
    tx.scroll_center_unless_visible_in_instant("repository-list", format!("repo-{}", first.path));
    begin_flash(s, tx, "repository-list");
    true
}

fn open_removed_remote(s: &mut PanelWindow, tx: &mut Tx, path: &m::RepositoryPath, remote: &m::Remote) -> bool {
    let names = s.snapshot.removed_remote_targets(path, remote).into_iter().map(|b| b.0).collect();
    // As with a sync summary, reveal the first visible group member in panel order.
    open_summary(s, tx, dispatch_agent::SummaryClick::Details(path.0.clone(), names))
}

fn open_summary(s: &mut PanelWindow, tx: &mut Tx, click: dispatch_agent::SummaryClick) -> bool {
    use dispatch_agent::SummaryClick;
    match click {
        SummaryClick::List(paths) if paths.is_empty() => {
            s.recreation = None;
            s.page = m::PanelPage::PanelList;
            s.highlight = None;
            s.flash.targets.clear();
        }
        SummaryClick::List(paths) => return reveal_repositories(s, tx, paths),
        SummaryClick::Details(path, names) => {
            let panel = from_model::panel(&s.snapshot, None);
            let Some(repo) = panel.repositories.iter().find(|r| r.path == path) else { return false };
            let names: std::collections::HashSet<_> = names.into_iter().collect();
            let mut live = repo.remotes.iter().flat_map(|(_, rows)| rows)
                .map(|&i| panel.menu.rows[i].branch.clone()).filter(|b| names.contains(b));
            let Some(first) = live.next() else { return false };
            reveal_branch(s, tx, m::RepositoryPath(path), m::Branch(first));
            s.flash.targets.extend(live);
        }
    }
    true
}

fn begin_flash(s: &mut PanelWindow, tx: &mut Tx, viewport: &'static str) {
    s.flash.run = s.flash.run.wrapping_add(1);
    let run = m::HighlightRun(s.flash.run);
    s.flash.state = m::update_highlight(s.flash.state.clone(), m::HighlightEvent::BeginReveal { run });
    s.flash.opacity = 0.0;
    let id = s.flash.run;
    // Wait for the new viewport and instant scroll to commit, including a repeated click.
    tx.read_highlights_after_layout(viewport, std::iter::empty::<String>(), move |s: &mut PanelWindow, _, tx| {
        if s.highlight.is_none() || s.flash.run != id { return; }
        s.flash.started = tx.clock();
        s.flash.state = m::update_highlight(s.flash.state.clone(),
            m::HighlightEvent::RevealSettled { run: m::HighlightRun(id) });
        tx.wake_after(std::time::Duration::ZERO);
    });
}

fn poll_panel(s: &mut PanelWindow, now: f64, tx: &mut Tx) -> bool {
    if !admitted(m::DispatchOperation::NavigatePanel) {return false;}
    let mut fading=false;
    if let Some((_,at))=&s.snapshot.access_success {
        let elapsed=at.elapsed().as_secs_f64();
        fading=elapsed>=3.;
        if elapsed>=3.25 {s.snapshot.access_success=None;}
        else {tx.wake_at(now+if fading {1./60.} else {3.-elapsed});}
    }
    let changed = fading | poll_stopped(s, now, tx) | poll_ignored(s, now, tx);
    let flash = &mut s.flash;
    if s.highlight.is_none() || !matches!(flash.state, m::HighlightState::Highlighting { .. }) {
        return changed;
    }
    let run = m::HighlightRun(flash.run);
    let ms = ((now - flash.started) * 1000.0).round() as i32;
    flash.state = m::update_highlight(flash.state.clone(), m::HighlightEvent::SampleHighlight {
        run: run.clone(), elapsed: m::HighlightMillis(ms),
    });
    let previous = flash.opacity;
    flash.opacity = match m::highlight_for_run(flash.state.clone(), run) {
        m::NotificationPhase::Plain => {
            s.highlight = None;
            s.flash.targets.clear();
            return true;
        }
        m::NotificationPhase::FadingIn => ms as f32 / 150.0,
        m::NotificationPhase::Flash => 1.0,
        m::NotificationPhase::Fading => (1200 - ms) as f32 / 450.0,
    };
    tx.wake_at(if (150..750).contains(&ms) { flash.started + 0.750 } else { now + 1.0 / 60.0 });
    changed || previous != flash.opacity
}

fn poll_stopped(s: &mut PanelWindow, now: f64, tx: &mut Tx) -> bool {
    if s.stop_timers_paused { return false; }
    let before = s.stopped.len();
    s.stopped.retain_mut(|d| {
        d.advance(now);
        if let m::StopTrackingState::UndoableStop { elapsed } = &d.state {
            if !d.hovered { tx.wake_at(d.last + f64::from(5000 - elapsed.0) / 1000.0); }
            true
        } else { false }
    });
    before != s.stopped.len()
}

fn inactive_rows(s: &PanelWindow, model: &v::Panel, t: &Theme) -> (Vec<(String, usize, El)>, Vec<El>) {
    use crate::components::{button, ButtonKind, ButtonSize};
    let mut stopped = Vec::new();
    let mut untracked = Vec::new();
    for repo in &s.snapshot.configuration.repositories.0 {
        let path = &repo.repository.path.0;
        if !matches!(&s.page, m::PanelPage::PanelDetails {path: current,..} if &current.0 == path) { continue; }
        for b in &repo.branches.0 {
            if b.decision != m::BranchDecision::LeftAlone { continue; }
            let name = &b.branch.0;
            if s.ignored_target.as_ref().is_some_and(|(p,n)|p==path && n==name) { continue; }
            if s.ignored.iter().any(|item|&item.path==path && &item.branch==name){continue}
            let key = crate::components::track_key(path, name);
            let row = |stopped| crate::screens::panel::inactive_branch(t, name, stopped);
            if let Some(d) = s.stopped.iter().find(|d| &d.path == path && &d.branch == name) {
                let (p, n) = (path.clone(), name.clone());
                let undo = button(t, "Undo", ButtonKind::Quiet, ButtonSize::Small).on_press(TxHandler::new(move |s: &mut PanelWindow, tx| {
                    let Some(d) = s.stopped.iter_mut().find(|d| d.path == p && d.branch == n) else { return };
                    d.advance(tx.clock());
                    if m::stop_tracking_step(d.state.clone(), m::StopTrackingEvent::UndoStop) == m::StopTrackingState::TrackedPaused {
                        send(Command::UndoStop { path: m::RepositoryPath(p.clone()), branch: m::Branch(n.clone()) });
                    }
                }));
                let (p, n) = (path.clone(), name.clone());
                stopped.push((d.remote.clone(), d.index, row(true).key(key).child(undo)
                    .on_hover_change(move |s: &mut PanelWindow, inside, tx| {
                        if let Some(d) = s.stopped.iter_mut().find(|d| d.path == p && d.branch == n) {
                            d.advance(tx.clock());
                            d.hovered = inside;
                            if !inside { tx.wake_after(std::time::Duration::ZERO); }
                        }
                    })));
            } else if s.snapshot.unavailable_remotes.contains_key(&repo.repository.path) {
                untracked.push(row(false));
            } else if let Some(d) = s.tracking.iter().find(|d| &d.path == path && &d.branch == name && !d.remotes.is_empty()) {
                untracked.push(crate::screens::panel::tracking_choice(t, d, model.decisions_paused, &panel_handler));
            } else {
                let track = button(t, "Track", ButtonKind::Primary, ButtonSize::Small).key(key);
                let track = if model.decisions_paused { track.disabled(true).opacity(0.4) } else {
                    track.on_press(TxHandler::new({
                        let (p, n) = (path.clone(), name.clone());
                        move |s: &mut PanelWindow, _| s.start_tracking(p.clone(), n.clone())
                    }))
                };
                untracked.push(row(false).child(track));
            }
        }
    }
    (stopped, untracked)
}

struct PanelWindow {
    ignored_target: Option<(String,String)>,
    asking_notifications: bool,
    page: m::PanelPage,
    home_offset: f32,
    recreation: Option<(m::RepositoryPath,m::Branch)>,
    reviewed: std::collections::HashSet<(m::RepositoryPath, m::Branch)>,
    // The native picker temporarily takes focus from its presenting panel.
    picking_folder: bool,
    opening_terminal: bool,
    replacement: Option<(m::RepositoryPath,m::Remote,m::Remote,dispatch_agent::engine::AddressReview)>,
    count_request: u64,
    pending: Vec<m::PendingLabel>,
    tracking: Vec<TrackingDraft>,
    next_tracking_id: u64,
    deleted: Vec<(String,String,usize)>,
    ignored: Vec<Ignored>,
    stopped: Vec<Stopped>,
    stop_timers_paused: bool,
    snapshot: Snapshot,
    /// The branch a notification click asked to show.
    flash: PanelFlash,
    highlight: Option<FirstTarget>,
    /// The panel's laid-out height, which the window follows.
    height: f32,
}

impl PanelWindow {
    fn clear_counts(&mut self) {
        self.count_request += 1;
        self.pending.clear();
    }

    fn refresh_counts(&mut self) {
        self.clear_counts();
        if self.snapshot.syncing || !PANEL_OPEN.load(Ordering::Relaxed) { return; }
        let request = self.count_request;
        let snapshot = self.snapshot.clone();
        background(move || {
            let labels = from_model::pending_labels(&snapshot);
            shared().panel.update(move |s, _| {
                // A sync or a repository edit can replace the menu during the scan.
                if s.count_request == request { s.pending = labels; }
            });
        });
    }
}

fn pause_panel(s: &mut PanelWindow, tx: &mut Tx) {
    s.ignored_target = None;
    s.tracking.clear();
    s.opening_terminal = false;
    s.replacement = None;
    s.recreation = None;
    s.page = m::PanelPage::PanelList;
    s.highlight = None;
    s.flash.targets.clear();
    poll_stopped(s, tx.clock(), tx);
    poll_ignored(s, tx.clock(), tx);
    s.stop_timers_paused = true;
}

fn close_panel(s: &mut PanelWindow, tx: &mut Tx) {
    PANEL_OPEN.store(false, Ordering::Relaxed);
    pause_panel(s, tx);
    with_tray(|tray| tray.set_highlighted(false));
    tx.close_window();
}

/// Drops the panel below the menu-bar icon and gives it focus.
fn show_panel(token: Option<String>) {
    let sh = shared();
    if sh.engine.snapshot().startup_notice != m::StartupNotice::NoStartupNotice {
        sh.onboarding.open();
        sh.onboarding.focus();
        return;
    }
    let mut rect = None;
    with_tray(|tray| rect = tray.rect());
    if let Some(rect) = rect {
        sh.panel.set_position(panel_position(rect, sh.scale));
    }
    sh.panel.update(|s, tx| {
        s.clear_counts();
        if s.stop_timers_paused {
            for d in &mut s.stopped {
                d.last = tx.clock();
                d.hovered = false;
            }
            for d in &mut s.ignored {
                d.last = tx.clock();
                d.hovered = false;
            }
            s.stop_timers_paused = false;
            poll_ignored(s,tx.clock(),tx);
            poll_stopped(s, tx.clock(), tx);
        }
    });
    PANEL_OPEN.store(true, Ordering::Relaxed);
    with_tray(|tray| tray.set_highlighted(true));
    send(Command::Refresh);
    match token {
        Some(token) => sh.panel.activate(token),
        None => {
            sh.panel.open();
            sh.panel.focus();
        }
    }
}

fn panel_view(s: &PanelWindow, cx: &mut Cx<PanelWindow>) -> El {
    let t = Theme::new(cx.system_dark());
    let mut model = from_model::panel(&s.snapshot, None);
    if let Some((path,removed,selected,_))=&s.replacement
        && let Some(repo)=model.repositories.iter_mut().find(|r|r.path==path.0) {
        repo.replacement=Some((removed.0.clone(),selected.0.clone()));
    }
    if s.asking_notifications { model.menu.notice=NotificationNotice::NoNotice; }
    from_model::show_pending(&mut model, &s.pending);
    for (r, copy) in s.snapshot.menu.rows.0.iter().zip(&mut model.copy) {
        if matches!(&s.highlight, Some(FirstTarget::Branch(path, _)) if path == &r.path.0)
            && s.flash.targets.contains(&r.branch.0) {
            copy.flash_opacity = s.flash.opacity;
        }
        copy.confirming_recreation = s.recreation.as_ref().is_some_and(|(p,b)| p == &r.path && b == &r.branch);
        copy.manual_recheck = s.reviewed.contains(&(r.path.clone(),r.branch.clone()));
    }
    if matches!(s.highlight, Some(FirstTarget::Repository(_))) {
        for repo in &mut model.repositories {
            if s.flash.targets.contains(&repo.path) { repo.flash_opacity = s.flash.opacity; }
        }
    }
    // Only project the draft into the panel. A cancelled choice never
    // becomes a discovery, notification or persisted tracking period.
    if let Some((path,branch)) = &s.ignored_target
        && (s.snapshot.unavailable_remotes.contains_key(&m::RepositoryPath(path.clone()))
            || s.tracking.iter().any(|d| &d.path==path && &d.branch==branch
                && (d.lookup_failed || !d.remotes.is_empty()))) {
        model.menu.new_branches.insert(0,v::NewBranch {path:path.clone(),branch:branch.clone()});
    }
    let (stopped, untracked) = inactive_rows(s, &model, &crate::theme::repository_theme(&t));
    let rows = crate::screens::panel::PanelRows {
        discovery_flash: if s.highlight == Some(FirstTarget::Discoveries) { s.flash.opacity } else { 0.0 },
        ignored: undo_rows(&s.ignored,&s.deleted,&crate::theme::repository_theme(&t),model.decisions_paused),
        drafts: &s.tracking, stopped, untracked,
        observe_home: Some(|list| list.on_scroll_offset_state(|s: &mut PanelWindow, pos, tx| {
            s.home_offset = pos.offset[1];
            tx.live_only();
        })),
    };
    let body = panel_with_update(&t, &model, &s.page, &panel_handler, rows, shared().engine.updates.view());
    let body = body.on_layout_tx(|s: &mut PanelWindow, rect, tx| {
        if (rect[3] - s.height).abs() > 0.5 {
            s.height = rect[3];
            tx.resize_window_instant((grid::PANEL_WIDTH, rect[3]));
        }
    });
    hugging(body)
}

/// A window's root around a body the window follows in height. The body hugs its content: a
/// row stretches its children to its own height, so without `items_start` the body would be
/// laid out at the window's height, measure that, and never shrink the window.
pub fn hugging(body: El) -> El {
    el().w_full().items_start().child(body)
}

fn panel_handler(act: PanelAct) -> Option<TxHandler> {
    Some(TxHandler::new(move |s: &mut PanelWindow, tx: &mut Tx| panel_do(s, act.clone(), tx)))
}

/// Inspect Git off the UI thread. Both windows use the same model decision.
/// The panel asks for explicit confirmation when a destination is needed.
fn resolve_tracking(
    snapshot: &Snapshot, path: String, branch: String,
    resolved: impl FnOnce(Vec<m::Remote>, Option<m::Remote>) + Send + 'static,
) {
    let path = m::RepositoryPath(path);
    let branch = m::Branch(branch);
    let saved = snapshot.destinations.get(&(path.clone(), branch.clone())).cloned();
    background(move || {
        let engine = &shared().engine;
        let remotes = engine.remotes(path.clone());
        let known = saved.or_else(|| engine.upstream(&path, &branch));
        let choice = known.map_or(m::BranchChoice::AwaitingDestination, |remote| m::BranchChoice::AssignRemote { remote });
        let destination = match m::destination_for(m::RemoteList(remotes.clone()), choice) {
            m::BranchChoice::AssignRemote { remote } if remotes.contains(&remote) => Some(remote),
            _ => None,
        };
        resolved(remotes, destination);
    });
}

fn track_at<S: 'static>(handle: &'static AppHandle<S>, snapshot: &Snapshot, path: String, branch: String) {
    let anchor = crate::components::track_key(&path, &branch);
    resolve_tracking(snapshot, path.clone(), branch.clone(), move |remotes, destination| {
        let track = move |remote| send(Command::TrackAt { path: m::RepositoryPath(path), branch: m::Branch(branch), remote });
        if let Some(remote) = destination { track(remote); }
        else if !remotes.is_empty() {
            let items = remotes.into_iter().map(|r| (r.0.clone(), r.0)).collect();
            handle.update(move |_, tx| {
                pop_up(tx, &anchor, None, items, "", move |_: &mut S, id| track(m::Remote(id.into())));
            });
        }
    });
}

impl PanelWindow {
    fn discard_ignored_picker(&mut self) {
        if let Some((path,branch)) = self.ignored_target.take() {
            self.tracking.retain(|d| d.path != path || d.branch != branch);
        }
    }

    fn open_ignored(&mut self, path: String, branch: String, tx: &mut Tx) {
        self.discard_ignored_picker();
        let key = (path.clone(),branch.clone());
        self.page = m::navigate_panel(self.page.clone(),m::PanelNavigation::NotificationDetails {
            path:m::RepositoryPath(path.clone()),
        });
        self.highlight = None;
        self.recreation = None;
        tx.scroll_to_instant("branch-list",0.,0.);
        self.ignored.retain(|d| d.path!=path || d.branch!=branch);
        self.stopped.retain(|d| d.path!=path || d.branch!=branch);
        self.tracking.retain(|d| d.path!=path || d.branch!=branch);
        self.ignored_target = Some(key);
        self.next_tracking_id += 1;
        let id = self.next_tracking_id;
        self.tracking.push(TrackingDraft {id,path:path.clone(),branch:branch.clone(),
            state:m::InboxDraft::Picking,lookup_failed:false,remotes:Vec::new(),selected:None});
        background(move || {
            let result = shared().engine.ignored_destination(&m::RepositoryPath(path),&m::Branch(branch));
            shared().panel.update(move |s,_| {
                let Some(d) = s.tracking.iter_mut().find(|d| d.id==id) else {return};
                let Some((plan,names)) = result else { d.lookup_failed=true; return };
                d.remotes=names;
                match plan {
                    m::IgnoredHandoff::TrackOnRemote {remote} => {
                        d.selected=Some(remote.0);
                        s.confirm_tracking(id);
                    }
                    m::IgnoredHandoff::KeepBranchDecision => {
                        s.ignored_target=None;
                        s.tracking.retain(|d|d.id!=id);
                    }
                    m::IgnoredHandoff::OpenRemoteGuidance | m::IgnoredHandoff::OpenDestinationPicker => {}
                }
            });
        });
    }

    fn start_tracking(&mut self, path: String, branch: String) {
        if self.tracking.iter().any(|d| d.path == path && d.branch == branch) {
            return;
        }
        self.next_tracking_id += 1;
        let id = self.next_tracking_id;
        self.tracking.push(TrackingDraft {
            state: m::InboxDraft::Picking,
            lookup_failed: false,
            id,
            path: path.clone(),
            branch: branch.clone(),
            remotes: Vec::new(),
            selected: None,
        });
        resolve_tracking(&self.snapshot, path, branch, move |remotes, destination| {
            shared().panel.update(move |s, _| {
                // Closing the panel or resolving this branch invalidates the lookup.
                let Some(draft) = s.tracking.iter_mut().find(|d| d.id == id) else {
                    return;
                };
                if remotes.is_empty() {
                    s.tracking.retain(|d| d.id != id);
                    return;
                }
                draft.remotes = remotes.into_iter().map(|r| r.0).collect();
                if let Some(remote) = destination {
                    draft.selected = Some(remote.0);
                    s.confirm_tracking(id);
                }
            });
        });
    }

    fn confirm_tracking(&mut self, id: u64) {
        if m::branch_decisions(self.snapshot.storage_warning.clone()) == m::SyncAvailability::Disabled {
            return;
        }
        let Some(i) = self.tracking.iter().position(|d| d.id == id && d.selected.is_some()) else {
            return;
        };
        let d = &mut self.tracking[i];
        let remote = m::Remote(d.selected.clone().unwrap());
        let path = m::RepositoryPath(d.path.clone());
        let branch = m::Branch(d.branch.clone());
        let Some(b) = self
            .snapshot
            .configuration
            .repositories
            .0
            .iter()
            .find(|r| r.repository.path == path)
            .and_then(|r| r.branches.0.iter().find(|b| b.branch == branch))
        else {
            return;
        };
        let ignored = b.decision == m::BranchDecision::LeftAlone;
        if matches!(
            d.state,
            m::InboxDraft::RequestTracking { .. } | m::InboxDraft::RemovedRemote { .. }
        ) {
            return;
        }
        let remotes = m::RemoteList(d.remotes.iter().cloned().map(m::Remote).collect());
        let row = m::inbox_step(
            m::InboxRow {
                decision: if ignored {m::BranchDecision::Asked} else {b.decision.clone()},
                draft: d.state.clone(),
                undo: m::InboxUndo::NoUndo,
            },
            m::InboxEvent::SelectDestination {
                remote,
                remotes: remotes.clone(),
            },
        );
        let draft = row.draft.clone();
        d.state = m::inbox_step(row, m::InboxEvent::ConfirmChoice { remotes }).draft;
        if !matches!(d.state, m::InboxDraft::RequestTracking { .. }) {
            return;
        }
        let (reply, answer) = mpsc::channel();
        if ignored {
            send(Command::ConfirmIgnored {path,branch,draft,reply});
        } else {
            send(Command::ConfirmDiscovery {path,branch,draft,reply});
        }
        when(answer, move |result| {
            use dispatch_agent::engine::Confirmation;
            shared().panel.update(move |s, _| {
                let Some(d) = s.tracking.iter_mut().find(|d| d.id == id) else {
                    return;
                };
                match result {
                    Confirmation::Stale | Confirmation::Saved | Confirmation::Deleted => {
                        s.tracking.retain(|d| d.id != id)
                    }
                    Confirmation::Draft(state, names) => {
                        d.state = state;
                        d.remotes = names;
                        d.lookup_failed = false;
                    }
                    Confirmation::LookupFailed => {
                        d.lookup_failed = true;
                        d.state = m::InboxDraft::Picking;
                    }
                }
            });
        });
    }
}

fn panel_do(s: &mut PanelWindow, act: PanelAct, tx: &mut Tx) {
    if !matches!(act,PanelAct::Update(_)) && !admitted(m::DispatchOperation::NavigatePanel) {return;}
    let path = m::RepositoryPath;
    match act {
        PanelAct::Update(event) => {
            shared().engine.updates.event(event);
        }
        PanelAct::PickReplacement {path:p,removed} => {
            let key=(path(p),m::Remote(removed));
            let Some(review)=s.snapshot.recovery.get(&key).cloned() else{return};
            let items=review.choices.iter().map(|(r,_)|(r.0.clone(),r.0.clone())).collect();
            let selected=s.replacement.as_ref().filter(|(p,r,_,_)|p==&key.0 && r==&key.1)
                .map_or("",|(_,_,r,_)|r.0.as_str());
            pop_up(tx,&format!("replace-{}",key.1.0),None,items,selected,move |s:&mut PanelWindow,picked|{
                if s.snapshot.recovery.get(&key)==Some(&review) && review.choices.iter().any(|(r,_)|r.0==picked) {
                    s.replacement=Some((key.0,key.1,m::Remote(picked.into()),review));
                }
            });
        }
        PanelAct::ConfirmReplacement {path:p,removed} => {
            if let Some((path,old,replacement,review))=&s.replacement
                && path.0==p && old.0==removed && s.snapshot.storage_warning == m::StorageWarning::HideStorageWarning {
                send(Command::ReplaceRemote{path:path.clone(),removed:old.clone(),replacement:replacement.clone(),review:review.clone()});
            }
        }
        PanelAct::ApproveAddress {path:p, remote, reviewed} => {
            send(Command::ApproveAddress {path:path(p), remote:m::Remote(remote), reviewed});
        }
        PanelAct::RecoverAccess{id,event} => {
            let Some(i)=s.snapshot.auth.iter().find(|i|i.id==id) else{return};
            if i.route==m::AuthRoute::TerminalRequired && event!=m::AuthEvent::CheckAccess {s.opening_terminal=true;}
            send(Command::RecoverAccess{id,event});
        }
        PanelAct::OpenRepository(path) => {
            // Match the instant native window resize in panel_view.
            tx.instant();
            s.page = m::navigate_panel(s.page.clone(), m::PanelNavigation::ShowDetails { path: m::RepositoryPath(path) });
            s.highlight = None;
            s.flash.targets.clear();
        }
        PanelAct::Back => {
            tx.instant();
            s.discard_ignored_picker();
            s.replacement=None;
            s.recreation = None;
            let back = m::back_to_repositories(s.page.clone());
            s.page = back.page;
            s.highlight = None;
            s.flash.targets.clear();
            if let m::ListReturn::RevealRepository { path } = back.position {
                tx.scroll_center_unless_visible_in_instant("repository-list", format!("repo-{}", path.0));
            } else {
                tx.scroll_to_instant("repository-list", 0.0, s.home_offset);
            }
        }
        PanelAct::AddRepository => {
            if s.picking_folder || !from_model::can_add_repository(&s.snapshot) { return; }
            s.picking_folder = true;
            open_add(tx, AddSource::Panel, |s: &mut PanelWindow, tx, selected| {
                s.picking_folder = false;
                if selected {
                    close_panel(s, tx);
                } else {
                    shared().panel.focus();
                }
            });
        }
        PanelAct::Settings => {
            close_panel(s, tx);
            open_settings(None);
        }
        PanelAct::Quit => quit(tx),
        PanelAct::Notice(NotificationNotice::NotificationsOff) => {
            if let Err(err) = open_notification_settings() {
                eprintln!("dispatch: couldn't open notification settings: {err:?}");
            }
        }
        PanelAct::Notice(NotificationNotice::AllowNotifications) => {
            if s.asking_notifications || s.snapshot.menu.notice!=m::NotificationNotice::AllowNotifications {return}
            s.asking_notifications=true;
            request_notifications(|permission|shared().panel.update(move |s,_|{
                s.asking_notifications=false;
                s.snapshot.menu.notice=m::notice_for(permission);
            }));
        }
        PanelAct::Notice(NotificationNotice::NoNotice) => {}
        PanelAct::Recreate { path: p, branch } => {
            let key = (path(p),m::Branch(branch));
            if !s.snapshot.offline && s.snapshot.phase(&key.0,&key.1) == m::SyncPhase::MissingWritable {
                s.recreation = Some(key);
            }
        }
        PanelAct::CancelRecreation => s.recreation = None,
        PanelAct::ConfirmRecreation { path: p, branch } => {
            let key = (path(p),m::Branch(branch));
            if s.recreation.take().as_ref() == Some(&key) && !s.snapshot.offline
                && s.snapshot.phase(&key.0,&key.1) == m::SyncPhase::MissingWritable {
                send(Command::RecreateBranch { path:key.0, branch:key.1 });
            }
        }
        PanelAct::Transfer {path:p,branch,id,cancel}=>{
            let key=(path(p),m::Branch(branch));
            send(if cancel {Command::CancelTransfer{key,id}}else{Command::Transfer{key,id}})
        }
        PanelAct::SyncNow { path: p, branch } => send(Command::SyncNow { path: path(p), branch: m::Branch(branch) }),
        PanelAct::ResolveConflict { path: p, branch } => {
            let key = (path(p), m::Branch(branch));
            if s.snapshot.reviews.contains(&key) {
                s.reviewed.insert(key.clone());
                s.opening_terminal = true;
                send(Command::OpenInTerminal { path: key.0 });
            }
        }
        PanelAct::OpenTerminal { path: p } => {
            s.opening_terminal = true;
            send(Command::OpenInTerminal { path: path(p) });
        }
        PanelAct::ChangeRemote { path: p } => {
            close_panel(s, tx);
            open_settings(Some(SettingsPane::Repository { path: p }));
        }
        PanelAct::Track { path, branch } => {
            if s.ignored_target.as_ref().is_some_and(|(p,b)|p==&path && b==&branch) {
                s.open_ignored(path,branch,tx);
            } else {
                s.start_tracking(path,branch);
            }
        }
        PanelAct::CancelTracking(id) => {
            if let Some(d) = s.tracking.iter().find(|d| d.id==id && !matches!(d.state,m::InboxDraft::RequestTracking{..})) {
                if s.ignored_target.as_ref().is_some_and(|(p,b)|p==&d.path && b==&d.branch) {
                    s.ignored_target=None;
                }
                s.tracking.retain(|d|d.id!=id);
            }
        }
        PanelAct::ConfirmTracking(id) => s.confirm_tracking(id),
        PanelAct::PickDestination(id) => {
            let Some(draft) = s.tracking.iter().find(|d| d.id == id) else { return };
            let anchor = crate::components::track_key(&draft.path, &draft.branch);
            let mut menu = PopupMenu::new();
            if let m::InboxDraft::RemovedRemote { remote } = &draft.state {
                menu = menu.item(PopupItem::new(remote.0.clone(), format!("{} (removed)", remote.0))
                    .checked(true).enabled(false));
            }
            for remote in &draft.remotes {
                menu = menu.item(PopupItem::new(remote.clone(), remote.clone())
                    .checked(draft.selected.as_ref() == Some(remote)));
            }
            tx.popup_menu(menu, &anchor, move |s: &mut PanelWindow, picked, _| {
                let Some(remote) = picked.as_deref() else { return };
                if let Some(d) = s.tracking.iter_mut().find(|d| d.id == id) {
                    if d.remotes.iter().any(|r| r == remote) && !matches!(d.state,m::InboxDraft::RequestTracking{..}) {
                        d.selected = Some(remote.to_owned());
                        d.state=m::InboxDraft::ChosenRemote{remote:m::Remote(remote.to_owned())};
                        d.lookup_failed=false;
                    }
                }
            });
        }
        PanelAct::LeaveAlone { path: p, branch } => {
            s.tracking.retain(|d| d.path != p || d.branch != branch);
            if s.ignored_target.as_ref().is_some_and(|(repo,b)| repo==&p && b==&branch) {
                s.ignored_target=None;
            } else {
                send(Command::LeaveBranchAlone { path: path(p), branch: m::Branch(branch) })
            }
        }
        PanelAct::Buttermilk => {
            open_buttermilk(tx);
            close_panel(s, tx);
        }
    }
}

fn quit(tx: &mut Tx) {
    if !admitted(m::DispatchOperation::QuitCommand) { return; }
    send(Command::Stop);
    tx.quit();
}

/// Keyboard commands remain available from the repository panel.
fn panel_key(s: &mut PanelWindow, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !admitted(m::DispatchOperation::KeyboardCommand) { return true; }
    if s.picking_folder { return false; }
    match ev.key {
        Key::Command('n') => panel_do(s, PanelAct::AddRepository, tx),
        Key::Command(',') => panel_do(s, PanelAct::Settings, tx),
        Key::Command('q') => quit(tx),
        Key::Escape => close_panel(s, tx),
        _ => return false,
    }
    true
}

/// Where the panel's top-left goes, in physical pixels: centred under the icon, `PANEL_GAP`
/// below the menu bar.
fn panel_position(rect: [i32; 4], scale: f32) -> (i32, i32) {
    let [x, y, w, h] = rect;
    let width = (grid::PANEL_WIDTH * scale).round() as i32;
    (x + w / 2 - width / 2, y + h + (PANEL_GAP * scale).round() as i32)
}

// The settings window.

struct SettingsWindow {
    ignored_expanded: bool,
    relocation_error: Option<(String, &'static str)>,
    separated: std::collections::HashSet<(String, String)>,
    asking: bool,
    paused: Option<m::Retries>,
    remote_problem: Option<(String, String, v::DestinationProblem)>,
    snapshot: Snapshot,
    pane: SettingsPane,
    login: m::LoginStatus,
}

/// Opens the settings window, on `pane` when one is given.
fn open_settings(pane: Option<SettingsPane>) {
    if !admitted(m::DispatchOperation::EditSettings) { return; }
    let sh = shared();
    send(Command::Refresh);
    let login = sh.engine.login_status();
    sh.settings.update(move |s, _| {
        if let Some(pane) = pane {
            s.pane = pane;
        }
        s.login = login;
    });
    sh.settings.open();
    sh.settings.focus();
}

fn settings_view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let t = Theme::new(cx.system_dark());
    let mut model = from_model::settings(&s.snapshot, s.pane.clone(), &s.login);
    model.update=shared().engine.updates.about();
    model.can_update=cfg!(test) || CHECK_UPDATE.get().is_some();
    model.ignored_expanded = s.ignored_expanded;
    model.relocation_error.clone_from(&s.relocation_error);
    if let Some((path, branch, message)) = &s.remote_problem {
        if let Some(repo) = model.configuration.repositories.iter_mut().find(|r| &r.repository.path == path) {
            if let Some(row) = repo.branches.iter_mut().find(|b| &b.branch == branch) {
                row.problem = Some(message.clone());
            }
        }
    }
    for r in &mut model.configuration.repositories {
        for b in &mut r.branches {
            b.separated = s.separated.contains(&(r.repository.path.clone(), b.branch.clone()));
        }
    }
    if s.asking { model.permission = None; }
    if t.dark {
        crate::screens::settings::current::view(&t, &model, &settings_handler)
    } else {
        settings_with(&t, &model, Chrome::Native, &settings_handler)
    }
}

fn settings_handler(act: SettingsAct) -> Option<TxHandler> {
    Some(TxHandler::new(move |s: &mut SettingsWindow, tx: &mut Tx| settings_do(s, act.clone(), tx)))
}

/// A model value's tag, which the pop-up menus use as their items' ids.
fn tag(value: &impl dispatch::Show) -> String {
    value.show()
}

const RATES: [m::PushesPerHour; 6] = [
    m::PushesPerHour::One,
    m::PushesPerHour::Two,
    m::PushesPerHour::Three,
    m::PushesPerHour::Four,
    m::PushesPerHour::Five,
    m::PushesPerHour::Six,
];
const DIRECTIONS: [m::Direction; 3] = [m::Direction::PushAndPull, m::Direction::PushOnly, m::Direction::PullOnly];
const COUNTS: [m::RetryCount; 3] = [m::RetryCount::OneRetry, m::RetryCount::TwoRetries, m::RetryCount::ThreeRetries];
const DELAYS: [m::RetryDelay; 3] = [m::RetryDelay::OneMinute, m::RetryDelay::TwoMinutes, m::RetryDelay::FiveMinutes];
const INHERIT: &str = "inherit";
const NO_RETRIES: &str = "noRetries";

fn rate_label(v: &m::PushesPerHour) -> &'static str {
    crate::screens::settings::current::rate(from_model::pushes_per_hour(v))
}

fn direction_label(v: &m::Direction) -> &'static str {
    present::direction(from_model::direction(v))
}

fn count_label(retries: &m::Retries) -> &'static str {
    match retries {
        m::Retries::NoRetries => "No retries",
        m::Retries::Retrying { count, .. } => present::retry_count(from_model::retry_count(count)),
    }
}

fn delay_label(v: &m::RetryDelay) -> &'static str {
    present::retry_delay(from_model::retry_delay(v))
}

/// Opens a pop-up menu over `key`: an "Use default (…)" item first when `inherit` names the
/// inherited value, then `items` as (id, label), the `selected` id checked. `then` runs with the
/// picked id.
fn pop_up<S: 'static>(
    tx: &mut Tx,
    key: &str,
    inherit: Option<String>,
    items: Vec<(String, String)>,
    selected: &str,
    then: impl FnOnce(&mut S, &str) + 'static,
) {
    let mut menu = PopupMenu::new();
    if let Some(inherited) = inherit {
        menu = menu.item(PopupItem::new(INHERIT, format!("Use default ({inherited})")).checked(selected == INHERIT)).separator();
    }
    for (id, label) in items {
        let checked = id == selected;
        menu = menu.item(PopupItem::new(id, label).checked(checked));
    }
    tx.popup_menu(menu, key, move |s: &mut S, picked, _| {
        if admitted(m::DispatchOperation::EditSettings) && let Some(id) = picked {
            then(s, id);
        }
    });
}

fn find<T: dispatch::Show + Clone>(values: &[T], id: &str) -> Option<T> {
    values.iter().find(|v| tag(*v) == id).cloned()
}

fn picked_retry_edit(id: &str, counting: bool) -> Option<m::RetryEdit> {
    match (counting, id) {
        (true, INHERIT) => Some(m::RetryEdit::ResetCount),
        (false, INHERIT) => Some(m::RetryEdit::ResetDelay),
        (true, NO_RETRIES) => Some(m::RetryEdit::DisableRetries),
        (true, _) => find(&COUNTS, id).map(|count| m::RetryEdit::ChooseCount { count }),
        (false, _) => find(&DELAYS, id).map(|delay| m::RetryEdit::ChooseDelay { delay }),
    }
}

/// General sets the global retry policy.
fn picked_retries(id: &str, counting: bool, count: Option<m::RetryCount>, delay: m::RetryDelay) -> Option<m::Retries> {
    if id == NO_RETRIES {
        Some(m::Retries::NoRetries)
    } else if counting {
        find(&COUNTS, id).map(|count| m::Retries::Retrying { count, delay })
    } else {
        let count = count.unwrap_or(m::RetryCount::OneRetry);
        find(&DELAYS, id).map(|delay| m::Retries::Retrying { count, delay })
    }
}

fn apply_remote(path: String, branch: String, current: String, id:&str, edit:Option<m::RouteEdit>) {
    let (reply, answer) = mpsc::channel();
    send(Command::ChangeRemote { edit, path: m::RepositoryPath(path.clone()), branch: m::Branch(branch.clone()), remote: m::Remote(id.to_owned()), reply });
    let failure = format!("Couldn’t switch to {id}. Still using {current}.");
    when(answer, move |result| shared().settings.update(move |s, _| {
        match result {
            Ok(()) => { s.separated.remove(&(path,branch)); }
            Err(reason) => {
                let message = match reason {
                    dispatch_agent::engine::RemoteChangeFailure::WriteFailed => format!("Couldn’t save the change. Still using {current}."),
                    dispatch_agent::engine::RemoteChangeFailure::Rejected(_) => failure,
                };
                s.remote_problem = Some((path, branch, v::DestinationProblem::Failed(message)));
            }
        }
    }));
}

fn remote_pair(s:&SettingsWindow,path:&str,branch:&str)->Option<(String,String)> {
    let repo=s.snapshot.configuration.repositories.0.iter().find(|r|r.repository.path.0==path)?;
    if !repo.branches.0.iter().any(|b| b.branch.0==branch && b.decision==m::BranchDecision::Tracked){return None}
    let key=(repo.repository.path.clone(),m::Branch(branch.into()));
    let target=s.snapshot.destinations.get(&key).unwrap_or(&repo.repository.remote);
    let source=s.snapshot.routes.get(&key).map(|r|&r.pull.remote).unwrap_or(target);
    Some((source.0.clone(),target.0.clone()))
}

fn settings_do(s: &mut SettingsWindow, act: SettingsAct, tx: &mut Tx) {
    if !admitted(m::DispatchOperation::EditSettings) { return; }
    let configuration = s.snapshot.configuration.clone();
    let global = configuration.policy.clone();
    let repository = |path: &str| {
        configuration.repositories.0.iter().find(|t| t.repository.path.0 == path).map(|t| t.repository.clone())
    };
    let side = match &act { SettingsAct::Pick { side, .. } => Some(*side), _ => None };
    let key = popup_key(&act);
    match act {
        SettingsAct::CheckUpdates=>{shared().engine.updates.manual();}
        SettingsAct::Update(event)=>shared().engine.updates.event(event),
        SettingsAct::Pane(pane) => {
            if s.pane != pane { s.ignored_expanded = false; }
            s.pane = pane;
        }
        SettingsAct::ToggleIgnored => s.ignored_expanded = !s.ignored_expanded,
        SettingsAct::TrackIgnored { path, branch } => {
            show_panel(None);
            shared().panel.update(move |panel, tx| panel.open_ignored(path,branch,tx));
        }
        SettingsAct::ToggleRetries => {
            let next = match global.retries {
                m::Retries::NoRetries => s.paused.clone().unwrap_or(m::Retries::Retrying {
                    count: m::RetryCount::OneRetry, delay: m::RetryDelay::OneMinute,
                }),
                previous => { s.paused = Some(previous); m::Retries::NoRetries }
            };
            send(Command::SetRetries(next));
        }
        SettingsAct::LoginSettings => {
            if let Err(err) = rune::login_item::open_settings() {
                eprintln!("Dispatch: couldn’t open Login Items: {err:?}");
            }
        }
        SettingsAct::Permission => match s.snapshot.menu.notice {
            m::NotificationNotice::AllowNotifications if !s.asking => {
                s.asking = true;
                request_notifications(|permission| shared().settings.update(move |s, _| {
                    s.asking = false;
                    s.snapshot.menu.notice = m::notice_for(permission);
                }));
            }
            m::NotificationNotice::NotificationsOff => {
                if let Err(err) = open_notification_settings() {
                    eprintln!("Dispatch: couldn’t open notification settings: {err:?}");
                }
            }
            _ => {}
        },
        SettingsAct::AddRepository => open_add::<SettingsWindow>(tx, AddSource::Settings, |_, _, _| {}),
        SettingsAct::Buttermilk => open_buttermilk(tx),
        SettingsAct::SetDirection(d) => send(Command::SetDirection(match d {
            v::Direction::PushAndPull => m::Direction::PushAndPull,
            v::Direction::PushOnly => m::Direction::PushOnly,
            v::Direction::PullOnly => m::Direction::PullOnly,
        })),
        SettingsAct::PushesPerHour { path: None } => {
            let items = RATES.iter().map(|r| (tag(r), rate_label(r).to_owned())).collect();
            pop_up(tx, &key, None, items, &tag(&global.pushes_per_hour), |_: &mut SettingsWindow, id| {
                if let Some(rate) = find(&RATES, id) {
                    send(Command::SetPushesPerHour(rate));
                }
            });
        }
        SettingsAct::PushesPerHour { path: Some(path) } => {
            let Some(repo) = repository(&path) else { return };
            let selected = match &repo.overrides.pushes_per_hour {
                m::PushesPerHourChoice::InheritPushesPerHour => INHERIT.to_owned(),
                m::PushesPerHourChoice::OwnPushesPerHour { value } => tag(value),
            };
            let items = RATES.iter().map(|r| (tag(r), rate_label(r).to_owned())).collect();
            let inherit = Some(rate_label(&global.pushes_per_hour).to_owned());
            pop_up(tx, &key, inherit, items, &selected, move |_: &mut SettingsWindow, id| {
                let choice = match find(&RATES, id) {
                    Some(value) => m::PushesPerHourChoice::OwnPushesPerHour { value },
                    None => m::PushesPerHourChoice::InheritPushesPerHour,
                };
                send(Command::OverridePushesPerHour { path: m::RepositoryPath(path), choice });
            });
        }
        SettingsAct::Direction { path } => {
            let Some(repo) = repository(&path) else { return };
            let selected = match &repo.overrides.direction {
                m::DirectionChoice::InheritDirection => INHERIT.to_owned(),
                m::DirectionChoice::OwnDirection { value } => tag(value),
            };
            let items = DIRECTIONS.iter().map(|d| (tag(d), direction_label(d).to_owned())).collect();
            let inherit = Some(direction_label(&global.direction).to_owned());
            pop_up(tx, &key, inherit, items, &selected, move |_: &mut SettingsWindow, id| {
                let choice = match find(&DIRECTIONS, id) {
                    Some(value) => m::DirectionChoice::OwnDirection { value },
                    None => m::DirectionChoice::InheritDirection,
                };
                send(Command::OverrideDirection { path: m::RepositoryPath(path), choice });
            });
        }
        SettingsAct::RetryCount { path } | SettingsAct::RetryDelay { path } => {
            let counting = key == popup_key(&SettingsAct::RetryCount { path: None });
            let own = path.as_deref().and_then(repository).map(|r| r.overrides.retries);
            let current = own.as_ref().map(|choice| m::effective_retries(global.retries.clone(), choice.clone()))
                .unwrap_or_else(|| global.retries.clone());
            let is_own = match &own {
                None => true,
                Some(m::RetriesChoice::InheritRetries) => false,
                Some(m::RetriesChoice::OwnCount { .. }) => counting,
                Some(m::RetriesChoice::OwnDelay { .. }) => !counting,
                Some(m::RetriesChoice::OwnRetries { .. } | m::RetriesChoice::DisabledWithDelay { .. }) => true,
            };
            let (count, delay) = match &current {
                m::Retries::Retrying { count, delay } => (Some(count.clone()), delay.clone()),
                m::Retries::NoRetries => (None, m::RetryDelay::OneMinute),
            };
            let items: Vec<(String, String)> = if counting {
                path.as_ref().map(|_| (NO_RETRIES.to_owned(), "No retries".to_owned())).into_iter()
                    .chain(COUNTS.iter().map(|c| (tag(c), present::retry_count(from_model::retry_count(c)).to_owned())))
                    .collect()
            } else {
                DELAYS.iter().map(|d| (tag(d), delay_label(d).to_owned())).collect()
            };
            let selected = match (is_own, counting, &count) {
                (false, ..) => INHERIT.to_owned(),
                (true, true, None) => NO_RETRIES.to_owned(),
                (true, true, Some(c)) => tag(c),
                (true, false, _) => tag(&delay),
            };
            let inherit = path.as_ref().map(|_| if counting {
                count_label(&global.retries).to_owned()
            } else {
                delay_label(&m::default_delay(global.retries.clone())).to_owned()
            });
            pop_up(tx, &key, inherit, items, &selected, move |_: &mut SettingsWindow, id| {
                if let Some(path) = path {
                    if let Some(edit) = picked_retry_edit(id, counting) {
                        send(Command::OverrideRetries { path: m::RepositoryPath(path), edit });
                    }
                } else if let Some(value) = picked_retries(id, counting, count, delay) {
                    send(Command::SetRetries(value));
                }
            });
        }
        SettingsAct::Separate { path, branch } => {
            let Some((source,target))=remote_pair(s,&path,&branch) else{return};
            s.remote_problem=None;
            let row=(path.clone(),branch.clone());
            if source==target {
                if !s.separated.remove(&row){s.separated.insert(row);}
            } else {
                let items=[&source,&target].map(|r|(r.clone(),format!("Use {r} for both"))).to_vec();
                pop_up(tx,&format!("join-{branch}"),None,items,"",move |s:&mut SettingsWindow,id|{
                    if remote_pair(s,&path,&branch)==Some((source.clone(),target.clone())) {
                        apply_remote(path,branch,format!("{source} and {target}"),id,Some(m::RouteEdit::EditBoth));
                    }
                });
            }
        }
        SettingsAct::Remote {path,branch} | SettingsAct::Pick{path,branch,..} => {
            let Some(before)=remote_pair(s,&path,&branch) else{return};
            s.remote_problem=None;
            background(move || {
                let remotes=shared().engine.remotes(m::RepositoryPath(path.clone()));
                shared().settings.update(move |s,tx|{
                    if !matches!(&s.pane, SettingsPane::Repository { path: p } if p == &path) || remote_pair(s,&path,&branch).as_ref()!=Some(&before){return}
                    if remotes.is_empty(){
                        s.remote_problem=Some((path,branch,v::DestinationProblem::NoRemotes));
                        return;
                    }
                    use crate::screens::settings::Side;
                    let edit=match side{
                        Some(Side::Refresh)=>return,
                        Some(Side::Both)=>Some(m::RouteEdit::EditBoth),
                        Some(Side::Pull)=>Some(m::RouteEdit::EditPull),
                        Some(Side::Push)=>Some(m::RouteEdit::EditPush),
                        None=>None,
                    };
                    let current=if side==Some(Side::Pull){before.0.clone()}else{before.1.clone()};
                    let items=remotes.into_iter().map(|r|(r.0.clone(),r.0)).collect();
                    pop_up(tx,&key,None,items,&current.clone(),move |s:&mut SettingsWindow,id|{
                        if id!=current && remote_pair(s,&path,&branch).as_ref()==Some(&before){
                            apply_remote(path,branch,current,id,edit);
                        }
                    });
                });
            });
        }
        SettingsAct::OpenAtLogin => {
            let on = from_model::login(&s.login).0;
            switch_login(!on, |status| shared().settings.update(move |s, _| s.login = status));
        }
        SettingsAct::ResolveRepository { path } => {
            show_panel(None);
            shared().panel.update(move |panel, tx| {
                panel_do(panel, PanelAct::OpenRepository(path), tx);
            });
        }
        SettingsAct::ResolveBranch { path, branch } => {
            show_panel(None);
            shared().panel.update(move |panel, tx| {
                reveal_branch(panel, tx, m::RepositoryPath(path), m::Branch(branch));
            });
        }
        SettingsAct::LocateFolder { path } => {
            let options = FileDialogOptions { title: "Locate repository folder".into(), ..Default::default() };
            tx.open_folder(options, move |s: &mut SettingsWindow, result, _| {
                let Some(folder) = result.ok().flatten() else { return };
                let Some(candidate) = folder.to_str().map(str::to_owned) else {
                    s.relocation_error = Some((path, "Can’t read this folder path."));
                    return;
                };
                let (reply,answer) = mpsc::channel();
                send(Command::RelocateRepository { path: m::RepositoryPath(path.clone()), candidate: m::RepositoryPath(candidate.clone()), reply });
                when(answer, move |result| shared().settings.update(move |s, tx| {
                    use dispatch_agent::engine::RelocationFailure::*;
                    match result {
                        Ok(()) => {
                            s.relocation_error = None;
                            if matches!(&s.pane, SettingsPane::Repository {path: selected} if *selected == path) {
                                tx.scroll_center_unless_visible_in_instant("settings-repositories",format!("settings-repo-{candidate}"));
                                s.pane = SettingsPane::Repository {path:candidate};
                            }
                        }
                        Err(reason) => s.relocation_error = Some((path,match reason {
                            DifferentRepository => "This is a different repository.",
                            CannotVerify => "Couldn’t verify this repository.",
                            AlreadyTracked => "This folder is already tracked.",
                            WriteFailed => "Couldn’t save the new location.",
                            InterruptedTransfer => "Unfinished sync needs review.",
                        })),
                    }
                }));
            });
        }
        SettingsAct::ShowInFinder { path } => send(Command::ShowInFinder { path: m::RepositoryPath(path) }),
        SettingsAct::Track { path, branch } => track_at(&shared().settings, &s.snapshot, path, branch),
        SettingsAct::SetPaused { path, paused } => {
            send(Command::SetPaused { path: m::RepositoryPath(path), paused });
        }
        SettingsAct::RemoveRepository { path } => {
            let name = present::repository_name(&path).to_owned();
            let answer = MessageDialog::info(format!("Forget {name}?"))
                .detail("Dispatch will stop syncing this repository. Your local files and remote branches will remain untouched.")
                .button(MessageButton::new("Forget Repository"))
                .button(MessageButton::cancel("Cancel"))
                .show();
            if answer == Some(0) {
                send(Command::RemoveRepository { path: m::RepositoryPath(path) });
            }
        }
    }
}

// The prompt can outlive a sync cycle. Never wait for a human on the engine or UI thread.
fn request_notifications(then: impl FnOnce(m::Permission) + Send + 'static) {
    let engine = shared().engine.clone();
    background(move || {
        let permission = m::ask_for_notifications(&mut dispatch_agent::new_notifications_impl());
        dispatch_agent::platform_log::record(&format!("notifications.decision result={permission:?}"));
        then(permission);
        engine.send(Command::RefreshNotifications);
    });
}

fn open_notification_settings() -> Result<(), String> {
    let result = rune_notify::open_settings().map_err(|e| format!("{e:?}"));
    dispatch_agent::platform_log::record(if result.is_ok() {
        "notifications.open_settings ok"
    } else {
        "notifications.open_settings failed"
    });
    result
}

/// Turns the login item on or off, and hands its new status to `then`.
fn switch_login(on: bool, then: impl FnOnce(m::LoginStatus) + Send + 'static) {
    let (reply, answer) = mpsc::channel();
    let choice = if on { m::Switch::SwitchOn } else { m::Switch::SwitchOff };
    send(Command::StartAtLogin { choice, reply });
    when(answer, then);
}

// The Add Repository sheet.

use crate::screens::review::{self, Act, Review};

#[derive(Clone, Copy, PartialEq)]
enum AddSource { Panel, Settings, Onboarding }

fn review_handler(act: Act) -> Option<TxHandler> {
    Some(TxHandler::new(move |s: &mut AddWindow, tx: &mut Tx| review_do(s, act, tx)))
}

fn review_do(s: &mut AddWindow, act: Act, tx: &mut Tx) {
    if !admitted(m::DispatchOperation::AddFolder) { return; }
    // The dialog resizes immediately. Land its new page in the same frame.
    if matches!(act, Act::Back | Act::Skip | Act::Next) { tx.settle(); }
    let can_add = from_model::can_add_repository(&s.snapshot);
    // Folder validation has no selection draft yet.
    let Some(review) = s.review.as_mut() else {
        return match act {
            Act::Choose => add_do(s, AddAct::Choose, tx),
            Act::Cancel => add_do(s, AddAct::Cancel, tx),
            _ => (),
        };
    };
    if review.saving.is_some() { return; }
    if matches!(act, Act::Back | Act::Skip | Act::Toggle(_)) {
        review.failure = None;
    }
    let page = review.page();
    let plan = review.plan();
    match act {
        Act::Clear => review.clear(),
        Act::Choose => add_do(s, AddAct::Choose, tx),
        Act::Cancel => add_do(s, AddAct::Cancel, tx),
        Act::Toggle(i) => {
            if let Some(row) = plan.visible.0.get(i) {
                review.freeze(&plan);
                review.setup.edit(page, m::SetupEdit::ToggleRow { branch: row.branch.clone() });
            }
        }
        Act::Destination(i) => {
            let Some(row) = plan.visible.0.get(i) else { return };
            let selected = match &row.choice {
                m::BranchChoice::AssignRemote { remote } => &remote.0,
                m::BranchChoice::AwaitingDestination => "",
                _ => return,
            };
            let branch = row.branch.clone();
            let items = review.setup.draft().remotes.0.iter().map(|r| (r.0.clone(), r.0.clone())).collect();
            pop_up(tx, &format!("destination-{i}"), None, items, selected, move |s: &mut AddWindow, id| {
                if let Some(r) = s.review.as_mut() && r.page() == page {
                    r.setup.edit(page, m::SetupEdit::PickDestination { branch, remote: m::Remote(id.to_owned()) });
                }
            });
        }
        Act::Back => { review.clear(); review.index = review.index.saturating_sub(1); }
        Act::Skip => if review.skip_available() {
            review.setup.edit(page, m::SetupEdit::SkipPage);
            review.clear();
            review.index += 1;
        },
        Act::Next => match plan.action {
            m::SetupButton::DisabledAdd | m::SetupButton::CannotContinue => {}
            m::SetupButton::CanContinue | m::SetupButton::SkipToAssignment => { review.clear(); review.index += 1; }
            m::SetupButton::CanAdd if !can_add => (),
            m::SetupButton::CanAdd => {
                static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
                let id = SUBMISSIONS.fetch_add(1, Ordering::Relaxed);
                review.saving = Some(id);
                review.failure = None;
                let setup = review.setup.clone();
                let (reply, answer) = mpsc::channel();
                send(Command::AddSelection { setup, page, reply });
                let window = &shared().add;
                background(move || {
                    let result = answer.recv().unwrap_or(Err(dispatch_agent::engine::SetupFailure::Storage));
                    window.update(move |s, tx| {
                        let Some(r) = s.review.as_mut() else { return };
                        if r.saving != Some(id) { return; }
                        r.saving = None;
                        match result {
                            Ok(()) => {
                                s.review = None;
                                tx.close_window();
                            }
                            Err(problem) => r.failure = Some(problem),
                        }
                    });
                });
            }
        }
    }
}


struct AddWindow {
    source: AddSource,
    review: Option<Review>,
    snapshot: Snapshot,
    add: AddRepository,
    /// The sheet's laid-out height, which the window follows.
    height: f32,
}

fn open_add<S: 'static>(tx: &mut Tx, source: AddSource, returned: impl FnOnce(&mut S, &mut Tx, bool) + 'static) {
    choose_folder(tx, move |s, path, tx| {
        returned(s, tx, path.is_some());
        let Some(path) = path else { return };
        shared().add.update(move |s, tx| {
            tx.settle();
            s.source = source;
            s.review = None;
            s.add = AddRepository::Checking { path };
        });
    }, |path, check, review, number| {
        shared().add.update(move |s, tx| {
            tx.settle();
            if number != CHECKS.load(Ordering::Relaxed) || !admitted(m::DispatchOperation::AddFolder) { return; }
            finish_check(s, path, check, review);
            shared().add.open();
            shared().add.focus();
        });
    }, || {
        if !admitted(m::DispatchOperation::AddFolder) { return; }
        shared().add.open();
        shared().add.focus();
    });
}

fn finish_check(s: &mut AddWindow, path: String, check: m::RepositoryCheck, review: Option<Review>) {
    s.review = review;
    let check = from_model::repository_check(&check);
    let remote = match &check {
        v::RepositoryCheck::Ready { remotes, .. } => present::first_remote(remotes).to_owned(),
        v::RepositoryCheck::Problem { .. } => String::new(),
    };
    let policy = from_model::policy(&s.snapshot.configuration.policy);
    s.add = AddRepository::Checked { path, check, remote, policy };
}

fn add_view(s: &AddWindow, cx: &mut Cx<AddWindow>) -> El {
    let t = Theme::new(cx.system_dark());
    let body = match &s.review {
        Some(r) => review::view(&t, r, from_model::can_add_repository(&s.snapshot), |s: &mut AddWindow| Some(&mut s.review.as_mut()?.query), &review_handler),
        None => match &s.add {
            AddRepository::Checking { path } => review::validation(&t, path, None, &review_handler),
            AddRepository::Checked { path, check: v::RepositoryCheck::Problem { problem }, .. } =>
                review::validation(&t, path, Some(*problem), &review_handler),
            _ => add_repository_with(&t, &s.add, &add_handler),
        },
    }.on_layout_tx(|s: &mut AddWindow, rect, tx| {
        if (rect[3] - s.height).abs() > 0.5 {
            s.height = rect[3];
            tx.resize_window_instant((grid::SHEET_WIDTH, rect[3]));
        }
    });
    hugging(body).window_drag_only()
}

fn add_handler(act: AddAct) -> Option<TxHandler> {
    Some(TxHandler::new(move |s: &mut AddWindow, tx: &mut Tx| add_do(s, act, tx)))
}

/// Return control to the presenter on every picker outcome. Only a selection
/// starts a numbered check on a background thread.
fn choose_folder<S: 'static>(
    tx: &mut Tx,
    returned: impl FnOnce(&mut S, Option<String>, &mut Tx) + 'static,
    checked: impl FnOnce(String, m::RepositoryCheck, Option<Review>, u64) + Send + 'static,
    slow: impl FnOnce() + Send + 'static,
) {
    let options = FileDialogOptions { title: "Choose a Git repository".into(), ..FileDialogOptions::default() };
    tx.open_folder(options, move |s: &mut S, result, tx| {
        if !admitted(m::DispatchOperation::AddFolder) { return; }
        let path = result.ok().flatten().map(|folder| folder.to_string_lossy().into_owned());
        returned(s, path.clone(), tx);
        let Some(path) = path else { return };
        let number = CHECKS.fetch_add(1, Ordering::Relaxed) + 1;
        let (done, pending) = mpsc::channel();
        background(move || {
            if matches!(pending.recv_timeout(std::time::Duration::from_millis(300)), Err(mpsc::RecvTimeoutError::Timeout))
                && number == CHECKS.load(Ordering::Relaxed) {
                slow();
            }
        });
        background(move || {
            let (check, review) = match shared().engine.preview(m::RepositoryPath(path.clone())) {
                Ok(setup) => (m::RepositoryCheck::Ready { remotes: setup.draft().remotes.clone(), branch: setup.current().clone() }, Some(Review::new(setup))),
                Err(problem) => (m::RepositoryCheck::Problem { problem }, None),
            };
            let _ = done.send(());
            checked(path, check, review, number);
        });
    });
}

fn add_do(s: &mut AddWindow, act: AddAct, tx: &mut Tx) {
    if !admitted(m::DispatchOperation::AddFolder) { return; }
    match act {
        AddAct::Choose => choose_folder(
            tx,
            |s: &mut AddWindow, path, tx| {
                if let Some(path) = path {
                    tx.settle();
                    s.review = None;
                    s.add = AddRepository::Checking { path };
                }
            },
            |path, check, review, number| {
                shared().add.update(move |s, tx| {
                    let current = matches!(&s.add, AddRepository::Checking { path: p } if *p == path);
                    if !current || number != CHECKS.load(Ordering::Relaxed) {
                        return;
                    }
                    tx.settle();
                    finish_check(s, path, check, review);
                });
            },
            || {},
        ),
        AddAct::Remote => {
            let AddRepository::Checked { check: v::RepositoryCheck::Ready { remotes, .. }, remote, .. } = &s.add else {
                return;
            };
            let items = remotes.iter().map(|r| (r.clone(), r.clone())).collect();
            pop_up(tx, REMOTE_KEY, None, items, remote, |s: &mut AddWindow, id| {
                if let AddRepository::Checked { remote, .. } = &mut s.add {
                    *remote = id.to_owned();
                }
            });
        }
        AddAct::Cancel => {
            CHECKS.fetch_add(1, Ordering::Relaxed);
            s.review = None;
            s.add = AddRepository::Choosing;
            tx.close_window();
            if s.source == AddSource::Onboarding && s.snapshot.configuration.onboarding != m::Onboarding::Onboarded {
                shared().onboarding.open();
                shared().onboarding.focus();
            }
        }
        AddAct::Add => review_do(s, Act::Next, tx),
    }
}

/// Escape cancels the sheet, Return adds the repository when it can.
fn add_key(s: &mut AddWindow, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !admitted(m::DispatchOperation::KeyboardCommand) { return true; }
    if s.review.as_ref().is_some_and(|r| r.saving.is_some()) { return true; }
    match ev.key {
        Key::Escape => add_do(s, AddAct::Cancel, tx),
        Key::Enter => add_do(s, AddAct::Add, tx),
        _ => return false,
    }
    true
}

// The onboarding window.

fn current_permission(snapshot: &Snapshot) -> m::Permission {
    match snapshot.menu.notice {
        m::NotificationNotice::NoNotice => m::Permission::Granted,
        m::NotificationNotice::NotificationsOff => m::Permission::Denied,
        m::NotificationNotice::AllowNotifications => m::Permission::NotAsked,
    }
}

struct OnboardingState {
    permission: Option<m::Permission>,
    height: f32,
    snapshot: Snapshot,
    login: m::LoginStatus,
}

impl OnboardingState {
    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        // A background refresh cannot settle a prompt that is still on screen.
        if self.permission.is_some() && self.snapshot.menu.notice != snapshot.menu.notice {
            self.permission = Some(current_permission(&snapshot));
            dispatch_agent::platform_log::record(&format!("onboarding.permission refreshed={:?}", self.permission));
        }
        self.snapshot = snapshot;
    }
}

fn onboarding_view(s: &OnboardingState, cx: &mut Cx<OnboardingState>) -> El {
    let body = onboarding_body(s, cx).on_layout_tx(|state: &mut OnboardingState, rect, tx| {
        let height = grid::ONBOARDING_SIZE.1.max(rect[3]);
        if (state.height - height).abs() > 0.5 {
            state.height = height;
            tx.resize_window_instant((grid::ONBOARDING_SIZE.0, height));
        }
    });
    hugging(body)
}

fn onboarding_body(s: &OnboardingState, cx: &mut Cx<OnboardingState>) -> El {
    let t = Theme::new(cx.system_dark());
    if let Some(view) = settings_notice(&t, &s.snapshot.startup_notice, &onboarding_handler) { return view; }
    let step = match &s.snapshot.configuration.onboarding {
        m::Onboarding::OnboardingAt { step } => step.clone(),
        m::Onboarding::Onboarded => m::OnboardingStep::RepositoryStep,
    };
    let model = from_model::onboarding(&step, &s.login, None, None, &s.snapshot.configuration.policy);
    crate::screens::onboarding::current::page(&t, &model, Chrome::Native, s.permission.clone(), &onboarding_handler)
}

fn onboarding_handler(act: OnboardingAct) -> Option<TxHandler> {
    Some(TxHandler::new(move |s: &mut OnboardingState, tx: &mut Tx| onboarding_do(s, act, tx)))
}

fn onboarding_do(s: &mut OnboardingState, act: OnboardingAct, tx: &mut Tx) {
    if !admitted(m::DispatchOperation::NavigatePanel) { return; }
    match act {
        OnboardingAct::Back => send(Command::BackOnboarding),
        OnboardingAct::RetryConfiguration => send(Command::RetryConfiguration),
        OnboardingAct::Continue | OnboardingAct::Skip => send(Command::AdvanceOnboarding),
        OnboardingAct::OpenNotificationSettings => {
            if let Err(err) = open_notification_settings() {
                eprintln!("dispatch: couldn't open notification settings: {err:?}");
            }
        }
        OnboardingAct::AllowNotifications => {
            if s.permission != Some(m::Permission::NotAsked) { return; }
            s.permission = None;
            request_notifications(|permission| shared().onboarding.update(move |s, _| {
                // A late permission response must never advance a step after Back.
                s.snapshot.menu.notice = m::notice_for(permission.clone());
                s.permission = Some(permission);
            }));
        }
        OnboardingAct::OpenAtLogin => {
            let on = from_model::login(&s.login).0;
            switch_login(!on, |status| shared().onboarding.update(move |s, _| s.login = status));
        }
        OnboardingAct::OpenLoginItems => {
            if let Err(err) = rune::login_item::open_settings() {
                eprintln!("dispatch: couldn't open Login Items: {err:?}");
            }
        }
        OnboardingAct::Choose | OnboardingAct::AddRepository => {
            open_add(tx, AddSource::Onboarding, |_: &mut OnboardingState, tx, selected| {
                if selected { tx.close_window(); }
            });
        }
    }
}

/// Ignore stale failure clicks before touching window focus, selection or scroll.
fn notification_clicked(click: rune_notify::Click) {
    let Some(sh) = try_shared() else { return };
    if !sh.engine.updates.allows(m::DispatchOperation::NotificationClick) { return; }
    if let Some(id)=click.get("access-id") {
        if click.id!=id {return}
        let id=id.to_owned();
        sh.panel.update(move |s,tx| {
            let Some(i)=s.snapshot.auth.iter().find(|i|i.id==id) else{return};
            if let Some(action)=click.action() {
                if action==i.action() {
                    panel_do(s,PanelAct::RecoverAccess{id,event:m::AuthEvent::AuthNoticeAction},tx);
                }
            } else if m::auth_transition(i.phase.clone(),m::AuthEvent::AuthNoticeBody,i.route.clone()).request==m::AuthRequest::RevealAccessPanel {
                panel_do(s,PanelAct::OpenRepository(i.path.0.clone()),tx);
                show_panel(None);
            }
        });
        return;
    }
    if let Some(payload) = click.get("discoveries-v1") {
        let payload = payload.to_owned();
        sh.panel.update(move |s, tx| {
            if open_discovery(s, tx, &payload) { show_panel(None); }
        });
        return;
    }
    if let Some(payload) = click.get("summary-v1") {
        if let Some(summary) = dispatch_agent::SummaryClick::decode(payload) {
            sh.panel.update(move |s, tx| {
                if open_summary(s, tx, summary) { show_panel(None); }
            });
        }
        return;
    }
    match (click.get("path"), click.get("branch")) {
        (Some(path), None) if click.get("removed").is_some() => {
            let path = m::RepositoryPath(path.to_owned());
            let remote = m::Remote(click.get("removed").unwrap().to_owned());
            sh.panel.update(move |s, tx| {
                if open_removed_remote(s, tx, &path, &remote) {
                    show_panel(None);
                }
            });
        }
        (Some(path), Some(branch)) => {
            let path = m::RepositoryPath(path.to_owned());
            let branch = m::Branch(branch.to_owned());
            let period = click.get("period").map(str::to_owned);
            match sh.engine.snapshot().failure_click(&path, &branch, false, period.as_deref()) {
                m::FailureClick::IgnoreClick => return,
                m::FailureClick::BranchNoLongerTracked => {
                    sh.toast.show(&branch.0, &path.0);
                    return;
                }
                m::FailureClick::OpenLiveBranch { .. } => {}
            }
            background(move || {
                let missing = dispatch_agent::new_git_impl().missing_local_branch(&path, &branch);
                sh.panel.update(move |s, tx| {
                    if let m::FailureClick::OpenLiveBranch { .. } = sh.engine.snapshot().failure_click(&path, &branch, missing, period.as_deref()) {
                        reveal_branch(s, tx, path, branch);
                        show_panel(None);
                    }
                });
            });
        }
        (None, None) if click.get("open") == Some("panel") => sh.panel.update(|s, _| {
            s.highlight = None;
            s.flash.targets.clear();
            s.page = m::PanelPage::PanelList;
            show_panel(None);
        }),
        _ => {}
    }
}

/// The app's four windows, not yet running.
struct Windows {
    panel_app: App<PanelWindow>,
    settings_app: App<SettingsWindow>,
    add_app: App<AddWindow>,
    onboarding_app: App<OnboardingState>,
}

/// Builds the windows over `engine`, none of them open, and makes them what [`shared`] reaches.
fn windows(engine: Engine, scale: f32) -> Windows {
    let snapshot = engine.snapshot();
    let login = engine.login_status();
    dispatch_agent::platform_log::record(&format!("startup.permission status={:?}", current_permission(&snapshot)));

    let settings_spec = AppSpec::<SettingsWindow> {
        fonts: crate::FONTS,
        families: crate::FAMILIES,
        ..AppSpec::without_init("Dispatch Settings", grid::SETTINGS_SIZE, settings_view)
    };
    let first = snapshot.clone();
    let settings_login = login.clone();
    let settings_app = App::new(settings_spec)
        .init(move || SettingsWindow { ignored_expanded:false, relocation_error:None, separated: Default::default(), asking: false, paused: None, remote_problem: None, snapshot: first, pane: SettingsPane::General, login: settings_login })
        .on_focus(|s, focused, _| {
            if focused && admitted(m::DispatchOperation::EditSettings) {
                s.login = shared().engine.login_status();
                send(Command::Refresh);
            }
        })
        .windowless()
        .keep_running();

    let add_spec = AppSpec::<AddWindow> {
        fonts: crate::FONTS,
        families: crate::FAMILIES,
        on_key: Some(add_key),
        ..AppSpec::without_init("Add Repository", (grid::SHEET_WIDTH, 208.0), add_view)
    };
    let first = snapshot.clone();
    let add_app = App::new(add_spec)
        .init(move || AddWindow { source: AddSource::Panel, review: None, snapshot: first, add: AddRepository::Choosing, height: 0.0 })
        .windowless()
        .keep_running();

    let onboarding_spec = AppSpec::<OnboardingState> {
        fonts: crate::FONTS,
        families: crate::FAMILIES,
        ..AppSpec::without_init("Welcome to Dispatch", grid::ONBOARDING_SIZE, onboarding_view)
    };
    let first = snapshot.clone();
    let onboarding_app = App::new(onboarding_spec)
        .init(move || OnboardingState { permission: Some(current_permission(&first)), height: grid::ONBOARDING_SIZE.1, snapshot: first, login })
        .on_focus(|s, focused, _| {
            if focused && s.permission.is_some() {
                send(Command::RefreshNotifications);
            }
        })
        .titlebar(Titlebar::new(36.0))
        .keep_running();
    let onboarding_app = onboarding_app.windowless();

    BADGED.store(needs_you(&snapshot), Ordering::Relaxed);
    let panel_spec = AppSpec::<PanelWindow> {
        fonts: crate::FONTS,
        families: crate::FAMILIES,
        on_key: Some(panel_key),
        poll: Some(poll_panel),
        ..AppSpec::without_init(BUILD.name.0.as_str(), (grid::PANEL_WIDTH, 720.0), panel_view)
    };
    let first = snapshot;
    let mut panel_app = App::new(panel_spec)
        .init(move || PanelWindow { ignored_target:None, asking_notifications:false, recreation: None, home_offset: 0.0, reviewed: Default::default(), page: m::PanelPage::PanelList, picking_folder: false, opening_terminal: false, replacement: None, count_request: 0, pending: Vec::new(), tracking: Vec::new(), deleted: Vec::new(), ignored: Vec::new(), stopped: Vec::new(), stop_timers_paused: false, next_tracking_id: 0, snapshot: first, flash: PanelFlash::default(), highlight: None, height: 0.0 })
        .windowless()
        .accessory()
        .keep_running()
        .on_focus(|s, focused, tx| {
            if focused && std::mem::take(&mut s.opening_terminal) {
                send(Command::Refresh);
            } else if !focused && !s.picking_folder && !s.opening_terminal {
                close_panel(s, tx);
            }
        });

    let handles = Shared {
        toast: crate::toast::DesktopToast::attach(&mut panel_app),
        engine,
        panel: panel_app.handle(),
        settings: settings_app.handle(),
        add: add_app.handle(),
        onboarding: onboarding_app.handle(),
        scale,
    };
    *SHARED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::leak(Box::new(handles)));
    shared().engine.updates.listen(|request| {
        let sh=shared();
        if !admitted(m::DispatchOperation::NavigatePanel) {
            sh.settings.close();
            sh.add.close();
            sh.onboarding.close();
        }
        sh.panel.update(|_,_|{});
        sh.settings.update(|_,_|{});
        if request==m::UpdateRequest::CheckSilently && let Some(check)=CHECK_UPDATE.get(){
            check(|version|shared().engine.updates.downloading(version),|current|shared().engine.updates.finish_lookup(if current {m::LookupOutcome::LookupCurrent}else{m::LookupOutcome::LookupError}));
        }
        if matches!(request,m::UpdateRequest::InstallPrepared | m::UpdateRequest::RetryPrepared)
            && let Some(handoff) = INSTALL.get() {
            handoff(request == m::UpdateRequest::RetryPrepared);
        }
    });
    // The worker can publish between the initial snapshot and registration of these handles.
    // Replay its current state now so a quiet engine never leaves the panel on an old snapshot.
    changed();
    Windows { panel_app, settings_app, add_app, onboarding_app }
}


// Production packaging supplies the platform callbacks. Development builds
// and gallery renders never request or install a release.
static INSTALL: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();

type CheckUpdate = fn(fn(String), fn(bool));
static CHECK_UPDATE: std::sync::OnceLock<CheckUpdate> = std::sync::OnceLock::new();
pub fn run_with_updater(connect: fn(fn(String), fn(bool)), install: fn(bool),check:CheckUpdate) {
    CHECK_UPDATE.set(check).expect("one update checker");
    INSTALL.set(install).expect("one application updater");
    run_windows(Some(connect));
}

fn prepared(version:String) {
    if let Some(sh) = try_shared() {sh.engine.updates.prepared(version);}
}

fn aborted(cancelled:bool) {
    if let Some(sh) = try_shared() {
        sh.engine.updates.event(if cancelled {m::UpdateEvent::InstallationCancelled} else {m::UpdateEvent::InstallationFailed});
    }
}

pub fn run() { run_windows(None); }

fn context_menu(enabled:bool,updates:bool)->Vec<rune::TrayItem>{
    use rune::TrayItem;
    vec![
        TrayItem::action("settings","Settings…").key_equivalent("Cmd+,".parse().unwrap()).enabled(enabled),
        TrayItem::action("updates","Check for Updates…").enabled(enabled && updates),
        TrayItem::Separator,
        TrayItem::action("quit","Quit Dispatch").key_equivalent("Cmd+Q".parse().unwrap()).enabled(enabled),
    ]
}

#[test]
fn context_menu_has_application_commands(){
    let entries=context_menu(true,true);
    assert!(entries[0].key_equivalent_shortcut().is_some());
    assert!(matches!(&entries[1],rune::TrayItem::Action{id,enabled:true,..} if id=="updates"));
    assert!(matches!(entries[2],rune::TrayItem::Separator));
    assert!(entries[3].key_equivalent_shortcut().is_some());
}

fn run_windows(connect:Option<fn(fn(String),fn(bool))>) {
    // The identity notifications post under; macOS reads it from the bundle, so this matters
    // elsewhere only.
    dispatch_agent::platform_log::start(&BUILD.bundle.0);
    let registration = rune_notify::register(&rune_notify::Identity::new(BUILD.bundle.0.as_str(), BUILD.name.0.as_str()));
    dispatch_agent::platform_log::record(&format!("notifications.register success={} available={}", registration.is_ok(), rune_notify::available()));
    // Before the app runs, so a click that launches it is delivered too.
    rune_notify::on_click(notification_clicked);

    rune::run_windows(move |displays| {
        let scale = displays.iter().find(|d| d.primary).or(displays.first()).map_or(2.0, |d| d.scale as f32);
        let (engine, window) = Engine::start(store_path(), changed);
        let needs = needs_you(&engine.snapshot());
        let Windows { panel_app, settings_app, add_app, onboarding_app } = windows(engine, scale);
        if let Some(start)=connect {start(prepared,aborted);}
        if let m::LaunchWindow::OnboardingWindow { .. } = window {
            // Opened, not shown at launch: an accessory app's launch doesn't activate it, and the
            // first click on a window of an inactive app only activates it, so Continue or Allow
            // would seem to do nothing.
            shared().onboarding.open();
            shared().onboarding.focus();
        }

        let tray_spec = TraySpec::new(BUILD.bundle.0.as_str(), BUILD.name.0.as_str(), tray_icon::icon(needs)).tooltip(tooltip(needs)).menu(context_menu(true,connect.is_some()));
        let tray = Tray::new(tray_spec, move |event| {
            if let TrayEvent::MenuOpened = event {
                let enabled=admitted(m::DispatchOperation::NavigatePanel);
                with_tray(|tray| tray.set_menu(context_menu(enabled,connect.is_some())));
            }
            if let TrayEvent::Menu(ref id) = event {
                if !admitted(m::DispatchOperation::NavigatePanel) {return;}
                match id.as_str() {
                    "settings"=>open_settings(None),
                    "updates"=>if CHECK_UPDATE.get().is_some() && shared().engine.updates.manual()!=m::LookupAction::IgnoreLookup {open_settings(Some(SettingsPane::About))},
                    "quit"=>shared().panel.update(|_,tx|quit(tx)),
                    _=>{}
                }
            }
            if let TrayEvent::Activate { token } = event {
                if PANEL_OPEN.swap(false, Ordering::Relaxed) {
                    with_tray(|tray| tray.set_highlighted(false));
                    shared().panel.update(pause_panel);
                    shared().panel.close();
                    return;
                }
                show_panel(token);
            }
        });
        match tray {
            Ok(tray) => *TRAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(tray),
            Err(err) => eprintln!("dispatch: no menu-bar icon: {err}"),
        }

        let sheet = WindowOptions::default().borderless(true).transparent(true).resizable(false);
        let windows: Vec<rune::AnyWindowSpec> = vec![
            WindowSpec::from_app("panel", panel_app).options(WindowOptions::launcher_panel()).into(),
            WindowSpec::from_app("settings", settings_app).options(WindowOptions::default().resizable(false)).into(),
            WindowSpec::from_app("add-repository", add_app).options(sheet).into(),
            WindowSpec::from_app("onboarding", onboarding_app).options(WindowOptions::default().resizable(false)).into(),
        ];
        windows
    });
    if let Some(sh) = try_shared() {
        sh.engine.send(Command::Stop);
    }
    drop(TRAY.lock().unwrap_or_else(|e| e.into_inner()).take());
}

#[cfg(test)]
mod tests {
    //! The wired flows, headless: each builds the windows over a real engine with a temporary
    //! store and temporary repositories, presses what a person would, and waits for the engine.

    #[test]
    fn retry_default_only_resets_the_active_field() {
        use super::{INHERIT, picked_retry_edit, m::RetryEdit};
        assert!(matches!(picked_retry_edit(INHERIT, true), Some(RetryEdit::ResetCount)));
        assert!(matches!(picked_retry_edit(INHERIT, false), Some(RetryEdit::ResetDelay)));
    }

    use std::path::Path;
    use std::process::Command as Process;
    use std::time::{Duration, Instant};

    use rune::{Env, Runtime};

    use super::*;

    /// The windows share one `SHARED`, so the tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dispatch-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Process::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// A clone of a bare remote with one pushed commit on `main`.
    fn repository(dir: &Path) -> PathBuf {
        git(dir, &["init", "--quiet", "--bare", "--initial-branch=main", "remote.git"]);
        git(dir, &["clone", "--quiet", "remote.git", "work"]);
        let work = dir.join("work");
        git(&work, &["config", "user.email", "t@example.com"]);
        git(&work, &["config", "user.name", "T"]);
        std::fs::write(work.join("a.txt"), "a").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "--quiet", "-m", "first"]);
        git(&work, &["push", "--quiet", "origin", "main"]);
        work
    }

    /// Draws frames, as a window does on each wake, until `done` holds, or fails after a while.
    fn frames_until<S: 'static>(rt: &mut Runtime<S>, what: &str, mut done: impl FnMut(&mut Runtime<S>) -> bool) {
        let start = Instant::now();
        let mut t = 0.0;
        loop {
            t += 1.0 / 60.0;
            rt.frame(t);
            if done(rt) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn step(rt: &Runtime<OnboardingState>) -> m::Onboarding {
        rt.state.snapshot.configuration.onboarding.clone()
    }

    /// Waits until the onboarding window is at `at` and shows `button`.
    fn wait_for_step(rt: &mut Runtime<OnboardingState>, at: m::OnboardingStep, button: &str) {
        let want = m::Onboarding::OnboardingAt { step: at.clone() };
        frames_until(rt, &format!("{at:?} with {button}"), |rt| step(rt) == want && rt.find_by_role("button", button).is_ok());
    }

    /// The onboarding window over a fresh engine with nothing stored.
    fn onboarding(name: &str) -> Runtime<OnboardingState> {
        let (engine, window) = Engine::start(temp(name).join("configuration.json"), changed);
        assert_eq!(window, m::LaunchWindow::OnboardingWindow { step: m::OnboardingStep::WelcomeStep });
        let mut rt = windows(engine, 2.0).onboarding_app.headless_runtime(grid::ONBOARDING_SIZE, Env::new(false, 2.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn damaged_settings_offer_a_fresh_start_before_welcome() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let path = temp("damaged-settings").join("configuration.json");
        std::fs::write(&path, b"{broken").unwrap();
        let (engine, _) = Engine::start(path, changed);
        let mut rt = windows(engine, 2.0).onboarding_app.headless_runtime(grid::ONBOARDING_SIZE, Env::new(false, 2.0));
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Continue").is_err());
        assert!(rt.find_by_role("button", "Get started").is_ok());
        rt.click_by_role("button", "Get started");
        wait_for_step(&mut rt, m::OnboardingStep::WelcomeStep, "Continue");
    }

    #[test]
    fn retrying_access_reopens_the_saved_step() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let path = temp("unavailable-settings").join("configuration.json");
        std::fs::create_dir(&path).unwrap();
        let (engine, _) = Engine::start(path.clone(), changed);
        let mut rt = windows(engine, 2.0).onboarding_app.headless_runtime(grid::ONBOARDING_SIZE, Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Try again").is_ok());
        std::fs::remove_dir(&path).unwrap();
        let c = m::launch(m::StoredConfiguration::NoConfiguration).configuration;
        dispatch_agent::storage::save(&path, &m::advance_onboarding(c)).unwrap();
        rt.click_by_role("button", "Try again");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Allow Notifications");
    }

    #[test]
    fn allow_notifications_moves_onboarding_on() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut rt = onboarding("allow");
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Allow Notifications");
        rt.click_by_role("button", "Allow Notifications");
        // The headless test binary has no macOS notification identity.
        frames_until(&mut rt, "unbundled request returns without false denial", |rt| rt.state.permission.is_some());
        assert_ne!(rt.state.permission, Some(m::Permission::Denied));
        rt.update(|s, _| {
            let mut refreshed = s.snapshot.clone();
            refreshed.menu.notice = m::NotificationNotice::NoNotice;
            s.apply_snapshot(refreshed);
        });
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Continue");
        assert!(rt.find_by_role("button", "Allow Notifications").is_err());
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::LoginStep, "Skip");
        send(Command::Stop);
    }

    #[test]
    fn permission_reply_after_back_keeps_the_step_and_login_choices_exclusive() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut rt = onboarding("permission-back");
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Allow Notifications");
        rt.update(|s, _| {
            s.permission = None;
            let mut refreshing = s.snapshot.clone();
            refreshing.menu.notice = m::NotificationNotice::NotificationsOff;
            s.apply_snapshot(refreshing);
            assert!(s.permission.is_none());
        });
        rt.frame(0.02);
        for label in ["Continue", "Allow Notifications", "Not Now", "Open Settings…"] {
            assert!(rt.find_by_role("button", label).is_err());
        }
        rt.click_by_role("button", "Back");
        wait_for_step(&mut rt, m::OnboardingStep::WelcomeStep, "Continue");
        rt.update(|s, _| s.permission = Some(m::Permission::Denied));
        rt.frame(0.02);
        assert_eq!(step(&rt), m::Onboarding::OnboardingAt { step: m::OnboardingStep::WelcomeStep });
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Open Settings…");
        assert!(rt.find_by_role("button", "Allow Notifications").is_err());
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::LoginStep, "Skip");
        for status in [m::LoginStatus::LoginDisabled, m::LoginStatus::LoginEnabled, m::LoginStatus::NeedsApproval] {
            let approval = status == m::LoginStatus::NeedsApproval;
            rt.update(move |s, _| s.login = status);
            rt.frame(0.02);
            assert_eq!(rt.find_by_role("switch", "Open Dispatch at login").is_ok(), !approval);
            assert_eq!(rt.find_by_role("button", "Open Settings").is_ok(), approval);
        }
        send(Command::Stop);
    }

    #[test]
    fn not_now_and_skip_move_onboarding_on() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut rt = onboarding("not-now");
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Not Now");
        rt.click_by_role("button", "Not Now");
        wait_for_step(&mut rt, m::OnboardingStep::LoginStep, "Skip");
        rt.click_by_role("button", "Skip");
        wait_for_step(&mut rt, m::OnboardingStep::RepositoryStep, "Skip");
        send(Command::Stop);
    }

    /// An engine past onboarding, tracking `work`.
    fn tracking(store: PathBuf, work: &Path) -> Engine {
        let (engine, _) = Engine::start(store, changed);
        for _ in 0..4 {
            engine.send(Command::AdvanceOnboarding);
        }
        let (reply, answer) = mpsc::channel();
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        engine.send(Command::AddRepository { path, remote: m::Remote("origin".into()), reply });
        assert_eq!(answer.recv_timeout(Duration::from_secs(20)).unwrap(), Ok(()));
        engine
    }

    fn branch(s: &Snapshot, name: &str) -> Option<m::TrackedBranch> {
        s.configuration.repositories.0.iter().flat_map(|t| t.branches.0.iter()).find(|b| b.branch.0 == name).cloned()
    }

    #[test]
    fn panel_hover_expands_only_shortened_names_and_routes() {
        fn hover(rt: &mut Runtime<PanelWindow>, value: &str) -> Option<String> {
            let [x, y, _, h] = rt.elements().iter().find(|e| e.text.as_deref() == Some(value))
                .unwrap_or_else(|| panic!("missing {value}")).rect;
            rt.pointer_move(-10.0, -10.0);
            rt.frame(0.02);
            rt.pointer_move(x + 3.0, y + h / 2.0);
            rt.frame(0.02);
            rt.frame(0.02);
            rt.frame(rt.help_delay + 0.05);
            rt.help_tooltip().map(|(text, _)| text.to_owned())
        }

        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-hover");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "tracked branch", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        let repo = "customer-notifications-service-macos-client-production";
        let branch = "feature/notifications/retry-failed-deliveries-for-customers";
        rt.update(move |s, _| {
            let snap = &mut s.snapshot;
            snap.offline = false;
            snap.menu.notice = m::NotificationNotice::NoNotice;
            let path = m::RepositoryPath(format!("/code/{repo}"));
            snap.configuration.repositories.0[0].repository.path = path.clone();
            let mut row = snap.menu.rows.0[0].clone();
            row.path = path.clone();
            row.branch = m::Branch(branch.into());
            let endpoint = |remote: &str| m::Endpoint { remote: m::Remote(remote.into()), branch: row.branch.clone() };
            snap.routes.insert((path, row.branch.clone()), m::PeriodRoute { pull: endpoint("upstream"), push: endpoint("origin") });
            let mut short = row.clone();
            short.branch = m::Branch("main".into());
            snap.menu.rows.0 = vec![row, short];
        });
        rt.frame(0.02);
        assert_eq!(hover(&mut rt, repo).as_deref(), Some(repo));
        rt.click_by_role("button", &format!("Open {repo}"));
        rt.frame(0.02);
        for value in [branch.to_owned(), format!("upstream/{branch}"), format!("origin/{branch}")] {
            assert_eq!(hover(&mut rt, &value), Some(value));
        }
        assert_eq!(hover(&mut rt, "main"), None);
    }

    #[test]
    fn manual_transfer_panel_pushes_then_pulls_without_changing_policy() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("manual-panel");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "tracked branch", |r| {
            !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing
        });
        rt.click_by_role("button", "Open work");
        rt.frame(0.02);
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let request = || {
            send(Command::SyncNow {
                path: path.clone(),
                branch: m::Branch("main".into()),
            })
        };
        send(Command::SetDirection(m::Direction::PullOnly));
        git(&work, &["commit", "-qm", "local", "--allow-empty"]);
        request();
        frames_until(&mut rt, "push offer", |r| r.find_by_role("button", "Push now").is_ok());
        rt.click_by_role("button", "Push now");
        frames_until(&mut rt, "verified push", |r| {
            r.state.snapshot.configuration.repositories.0[0].branches.0[0]
                .state
                .last_outcome
                == m::SyncOutcome::Pushed
        });
        assert_eq!(rt.state.snapshot.configuration.policy.direction, m::Direction::PullOnly);
        send(Command::SetDirection(m::Direction::PushOnly));
        git(&dir, &["clone", "-q", "remote.git", "peer"]);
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
        request();
        frames_until(&mut rt, "pull offer", |r| r.find_by_role("button", "Pull now").is_ok());
        rt.click_by_role("button", "Pull now");
        frames_until(&mut rt, "completed pull", |r| {
            r.state.snapshot.configuration.repositories.0[0].branches.0[0]
                .state
                .last_outcome
                == m::SyncOutcome::FastForwarded
        });
        assert_eq!(rt.state.snapshot.configuration.policy.direction, m::Direction::PushOnly);
        assert!(rt.find_by_role("button", "Sync now").is_ok());
        send(Command::Stop);
    }

    #[test]
    fn access_panel_recovers_using_the_existing_terminal_route() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir=temp("access-recheck");
        let work=repository(&dir);
        let engine=tracking(dir.join("configuration.json"),&work);
        let apps=windows(engine,2.);
        let mut rt=apps.panel_app.headless_runtime((grid::PANEL_WIDTH,720.),Env::new(true,2.));
        send(Command::Connectivity(m::Network::Online));
        frames_until(&mut rt,"tracked",|r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        let refusal=dir.join("deny.sh");
        std::fs::write(&refusal,"echo 'fatal: unable to get password from user' >&2\nexit 1\n").unwrap();
        git(&work,&["config","remote.origin.uploadpack",&format!("sh '{}'",refusal.display())]);
        let path=m::RepositoryPath(work.to_string_lossy().into_owned());
        send(Command::SyncNow{path:path.clone(),branch:m::Branch("main".into())});
        rt.update(move |s,tx|panel_do(s,PanelAct::OpenRepository(path.0),tx));
        frames_until(&mut rt,"access actions",|r|r.find_by_role("button","Check Access").is_ok());
        assert_eq!(rt.find_all_by_role("button","Open Terminal").len(),1);
        git(&work,&["config","--unset","remote.origin.uploadpack"]);
        rt.click_by_role("button","Check Access");
        frames_until(&mut rt,"verified",|r|r.elements().iter().any(|e|e.text.as_deref()==Some("Access restored")));
        assert!(rt.find_by_role("button","Check Access").is_err());
        send(Command::Stop);
    }

    #[test]
    fn access_panel_keeps_terminal_and_unaffected_branch_controls() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("access-panel");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "tracked branch", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        rt.update(|s, _| {
            let snap = &mut s.snapshot;
            snap.offline = false;
            snap.menu.notice = m::NotificationNotice::NoNotice;
            let row = snap.menu.rows.0[0].clone();
            let mut other = row.clone();
            other.branch = m::Branch("release".into());
            snap.destinations.insert((other.path.clone(), other.branch.clone()), m::Remote("backup".into()));
            snap.menu.rows.0.push(other);
            let remote = m::Remote("origin".into());
            let affected = m::BranchAccessList(vec![m::BranchAccess {
                path: row.path.clone(), branch: row.branch, decision: m::BranchDecision::Tracked,
                direction: m::Direction::PushAndPull, pull: m::EndpointAccess::Unidentified,
                push: m::EndpointAccess::Unidentified, pull_remote: remote.clone(), push_remote: remote.clone(),
            }]);
            snap.access.push(dispatch_agent::AccessIssue { write:false,
                cause: m::AccessCause::ExpiredCredential, remote, path: row.path.clone(), scope: None, affected,
            });
            s.page = m::navigate_panel(s.page.clone(), m::PanelNavigation::ShowDetails { path: row.path });
        });
        rt.frame(0.0);
        assert!(needs_you(&rt.state.snapshot));
        assert_eq!(rt.find_all_by_role("button", "Open Terminal").len(), 1);
        assert_eq!(rt.find_all_by_role("button", "Sync now").len(), 1);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Authentication expired")));
        rt.update(|s, _| s.snapshot.access.clear());
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Open Terminal").is_err());
        assert_eq!(rt.find_all_by_role("button", "Sync now").len(), 2);
    }

    #[test]
    fn remote_heading_pins_and_hands_off_while_back_stays_fixed() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("remote-heading");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "tracked branch", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        rt.update(|s, _| {
            let snap = &mut s.snapshot;
            snap.offline = false;
            snap.menu.notice = m::NotificationNotice::NoNotice;
            let repo = snap.configuration.repositories.0[0].clone();
            let mut row = snap.menu.rows.0[0].clone();
            snap.menu.rows.0.clear();
            for i in 0..24 {
                row.branch = m::Branch(format!("topic-{i}"));
                let remote = if i < 12 { "origin" } else { "upstream" };
                snap.destinations.insert((row.path.clone(), row.branch.clone()), m::Remote(remote.into()));
                snap.menu.rows.0.push(row.clone());
            }
            s.page = m::navigate_panel(s.page.clone(), m::PanelNavigation::ShowDetails { path: repo.repository.path });
        });
        rt.frame(0.0);
        let back = rt.find_by_role("button", "Back to repositories").unwrap().rect;
        let brand = rt.find_by_role("link", "Built with Buttermilk").unwrap().rect;
        assert_eq!(brand, [117.0, 569.0, 166.0, 24.0]); // 72 header + 492 viewport + divider + 4 inset
        let top = rt.find_by_role("heading", "origin").unwrap().rect[1];
        for (i, (offset, remote)) in [(300.0, "origin"), (880.0, "upstream"), (0.0, "origin")].into_iter().enumerate() {
            rt.update(move |_, tx| tx.scroll_to_instant("branch-list", 0.0, offset));
            rt.frame(i as f64 + 0.1);
            rt.frame(i as f64 + 0.2);
            assert_eq!(rt.find_by_role("heading", remote).unwrap().rect[1], top, "{remote} at {offset}");
            assert_eq!(rt.find_by_role("button", "Back to repositories").unwrap().rect, back);
            assert_eq!(rt.find_by_role("link", "Built with Buttermilk").unwrap().rect, brand);
        }
        // A notification can point to a partially covered row inside the viewport.
        let path = rt.state.snapshot.menu.rows.0[5].path.clone();
        let key = format!("branch-{}-topic-5", path.0);
        let bounds = |rt: &mut Runtime<PanelWindow>| {
            let out = std::rc::Rc::new(std::cell::Cell::new(None));
            let target = out.clone();
            rt.update(|_, tx| tx.read_layout(key.clone(), move |_: &mut PanelWindow, rect, _| target.set(rect)));
            out.get().unwrap()
        };
        let edge = top + 33.0;
        let offset = bounds(&mut rt)[1] - edge + 12.0;
        rt.update(move |_, tx| tx.scroll_to_instant("branch-list", 0.0, offset));
        rt.frame(0.02);
        rt.frame(0.02);
        assert_eq!(bounds(&mut rt)[1], edge - 12.0);
        let click = |rt: &mut Runtime<PanelWindow>| {
            rt.update(|s, tx| reveal_branch(s, tx, path.clone(), m::Branch("topic-5".into())));
            for _ in 0..4 { rt.frame(0.02); }
            bounds(rt)
        };
        let shown = click(&mut rt);
        assert!(shown[1] >= edge && shown[1] + shown[3] <= top + 492.0, "{shown:?} below {edge}");
        assert_eq!(click(&mut rt), shown);

    }

    #[test]
    fn update_panel_drains_cancels_retries_and_locks() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("update-panel");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let updates = engine.updates.clone();
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((400.,720.), Env::new(true, 2.));
        frames_until(&mut rt, "idle", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        let lease=updates.begin(m::DispatchOperation::ManualSync).unwrap();
        updates.prepared("0.1.2".into());
        rt.update(|_,_|{});
        rt.frame(0.1);
        assert!(rt.find_by_role("button","Restart to Update").is_ok());
        rt.click_by_role("button","Restart to Update");
        rt.frame(0.2);
        assert!(rt.find_by_role("button","Cancel Restart").is_ok());
        assert!(rt.find_by_role("menuitem","Settings…").is_err());
        rt.click_by_role("button","Cancel Restart");
        rt.frame(0.3);
        assert!(rt.find_by_role("menuitem","Add Repository…").is_ok());
        rt.click_by_role("button","Restart to Update");
        drop(lease);
        frames_until(&mut rt,"installing",|r|r.find("update-installing").is_some());
        assert!(rt.find("panel-menu").is_none());
        assert!(rt.find_by_role("link","Built with Buttermilk").is_err());
        rt.frame(0.5); assert!((rt.state.height-186.).abs()<1., "height {} brand {:?}",rt.state.height,rt.find("panel-brand"));
        updates.event(m::UpdateEvent::InstallationFailed);
        frames_until(&mut rt,"retry",|r|r.find_by_role("button","Try Again").is_ok());
        rt.click_by_role("button","Try Again");
        frames_until(&mut rt,"retrying",|r|r.find("update-installing").is_some());
        send(Command::Stop);
    }
    #[test]
    fn repository_navigation_scopes_branches_and_restores_the_home_offset() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-navigation");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "tracked branch", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        rt.update(|s, _| {
            let snap = &mut s.snapshot;
            snap.offline = false;
            snap.menu.notice = m::NotificationNotice::NoNotice;
            let mut repo = snap.configuration.repositories.0[0].clone();
            let mut row = snap.menu.rows.0[0].clone();
            snap.menu.rows.0.clear();
            snap.configuration.repositories.0.clear();
            for n in 1..=20 {
                let path = m::RepositoryPath(format!("/code/project-{n}"));
                repo.repository.path = path.clone();
                row.path = path.clone();
                snap.configuration.repositories.0.push(repo.clone());
                snap.menu.rows.0.push(row.clone());
                if n == 17 { snap.activity.insert((path, row.branch.clone()), m::SyncPhase::VerificationWarning); }
            }
        });
        rt.frame(0.0);
        // The menu has no inset. Its 1 pt divider must stay
        // directly above it even when only part of a row is visible.
        let menu = rt.find_by_role("menuitem", "Add Repository…").unwrap().rect;
        assert_eq!(menu[3], 32.);
        for label in ["Settings…", "Quit Dispatch"] {
            assert!(rt.find_by_role("menuitem", label).is_err());
        }
        for (frame, offset) in [(0.01, 0.), (0.03, 945.), (0.05, 1100.)] {
            rt.update(move |_, tx| tx.scroll_to_instant("repository-list", 0., offset));
            rt.frame(frame);
            rt.frame(frame + 0.01);
            assert_eq!(rt.find_by_role("menuitem", "Add Repository…").unwrap().rect, menu);
            let (_, y) = rt.find("repository-footer-divider").expect("visible footer divider");
            assert!((y - (menu[1] - 0.5)).abs() < 0.51, "offset {offset}: {y} vs {menu:?}");
        }
        let last = rt.find_by_role("button","Open project-20").unwrap().rect;
        assert_eq!(last[1] + last[3], menu[1] - 1.);
        rt.update(|_, tx| tx.scroll_to_instant("repository-list", 0.0, 1020.0));
        rt.frame(0.1);
        rt.frame(0.2);
        let before = rt.find_by_role("button","Open project-17").unwrap().rect;
        assert!(before[1] > 60.0 && before[1]<480.0, "{before:?}");
        // The window resizes immediately. The 20 pt link must already be
        // centered in the bottom 32 pt strip on the very first frame.
        let brand = |r: &Runtime<PanelWindow>| r.find_by_role("link", "Built with Buttermilk").unwrap().rect;
        let home_brand = brand(&rt);
        rt.click_by_role("button","Open project-17");
        rt.frame(1.0 / 60.0);
        assert_eq!(brand(&rt), [117., rt.state.height - 28., 166., 24.]);
        assert!(rt.find_by_role("button","Recreate").unwrap().disabled);
        assert!(rt.find_by_role("button","Sync now").is_err());
        rt.click_by_role("button","Back to repositories");
        rt.frame(1.0 / 60.0);
        assert_eq!(brand(&rt), home_brand);
        assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("main")));
        rt.frame(0.5);
        let after = rt.find_by_role("button","Open project-17").unwrap().rect;
        assert_eq!(before, after);
        rt.click_by_role("button","Open project-18");
        rt.frame(0.6);
        assert!(rt.find_by_role("button","Recreate").is_err());
        assert_eq!(rt.find_all_by_role("button","Sync now").len(),1);
        rt.update(|s, tx| {
            reveal_branch(s, tx, m::RepositoryPath("/code/project-2".into()), m::Branch("main".into()));
        });
        rt.frame(0.02);
        rt.frame(0.02);
        rt.frame(0.3);
        assert_eq!(rt.state.flash.opacity, 1.0);
        let first = rt.state.flash.run;
        rt.update(|s, tx| {
            reveal_branch(s, tx, m::RepositoryPath("/code/project-2".into()), m::Branch("main".into()));
        });
        assert_ne!(first, rt.state.flash.run);
        rt.frame(0.02);
        rt.frame(0.02);
        rt.frame(0.95);
        assert!(rt.state.highlight.is_some());
        assert!(rt.state.flash.opacity > 0.0 && rt.state.flash.opacity < 1.0);
        rt.frame(0.35);
        rt.frame(0.02);
        assert!(rt.state.highlight.is_none(), "the notification wash must expire without Back");
        rt.click_by_role("button","Back to repositories");
        rt.frame(0.8);
        rt.frame(1.8);
        assert!(rt.state.highlight.is_none());
        let revealed = rt.find_by_role("button","Open project-2").unwrap().rect;
        assert!(revealed[1] > 60.0 && revealed[1]<480.0, "{revealed:?}");
        use dispatch_agent::SummaryClick;
        rt.update(|s, tx| {
            let rows = vec!["/code/project-19".into(), "/code/project-13".into()];
            assert!(open_summary(s, tx, SummaryClick::List(rows)));
        });
        rt.frame(0.02);
        rt.frame(0.02);
        rt.frame(0.3);
        let first = rt.find_by_role("button", "Open project-13").unwrap().rect;
        assert!(first[1] > 60.0 && first[1] < 480.0, "{first:?}");
        assert_eq!(rt.state.flash.opacity, 1.0);
        rt.update(|s, tx| {
            let path = "/code/project-13".to_owned();
            let mut row = s.snapshot.menu.rows.0[12].clone();
            for name in ["develop", "release"] {
                row.branch = m::Branch(name.into());
                s.snapshot.menu.rows.0.push(row.clone());
            }
            assert!(open_summary(s, tx, SummaryClick::Details(path, vec!["release".into(), "main".into()])));
        });
        rt.frame(0.02);
        rt.frame(0.02);
        rt.frame(0.3);
        assert_eq!(rt.state.highlight, Some(FirstTarget::Branch("/code/project-13".into(), "main".into())));
        assert!(rt.state.flash.targets.contains("release"));
        assert!(!rt.state.flash.targets.contains("develop"));
        rt.update(|s, tx| {
            assert!(!open_summary(s, tx, SummaryClick::Details("/gone".into(), vec!["main".into()])));
            let active = s.flash.run;
            let targets = s.flash.targets.clone();
            assert!(!open_summary(s, tx, SummaryClick::Details("/code/project-13".into(), vec!["removed".into()])));
            assert!(!open_summary(s, tx, SummaryClick::List(vec!["/gone".into()])));
            assert!(s.highlight.is_some());
            assert_eq!(s.flash.run, active);
            assert_eq!(s.flash.targets, targets);
            assert!(open_summary(s, tx, SummaryClick::List(vec![])));
            assert!(s.highlight.is_none());
            assert!(s.flash.targets.is_empty());
            assert_eq!(s.page, m::PanelPage::PanelList);
        });
        rt.update(|s, tx| {
            let found = |n, name: &str| m::NewBranch {
                path: m::RepositoryPath(format!("/code/project-{n}")), branch: m::Branch(name.into()),
            };
            let current = found(13, "feature/login");
            let gone = found(13, "feature/removed");
            let other = found(19, "feature/login");
            s.snapshot.menu.new_branches = m::NewBranches(vec![current.clone()]);
            let click = |s: &mut PanelWindow, tx: &mut Tx, rows| {
                let sent = dispatch_agent::discovery_payload(&m::NewBranchList(rows));
                open_discovery(s, tx, &sent)
            };
            assert!(!click(s, tx, vec![gone.clone()]));
            assert!(!click(s, tx, vec![other.clone()]));
            assert!(click(s, tx, vec![current.clone(), other]));
            assert_eq!(s.page, m::PanelPage::PanelList);
            assert_eq!(s.flash.targets.len(), 1);
            assert!(click(s, tx, vec![current.clone(), gone]));
            assert!(matches!(s.highlight, Some(FirstTarget::Discoveries)));
            assert!(click(s, tx, vec![current.clone()]));
            assert_eq!(s.snapshot.menu.new_branches.0, vec![current]);
        });
        rt.frame(0.02);
        rt.frame(0.02);
        rt.frame(0.3);
        assert_eq!(rt.state.flash.opacity, 1.0);
        assert!(rt.find_by_role("button", "Track").is_ok());
        assert!(rt.find_by_role("button", "Ignore").is_ok());
    }

    #[test]
    fn read_only_recovery_never_offers_to_recreate() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("read-only-recovery");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let main = m::Branch("main".into());
        send(Command::Connectivity(m::Network::Online));
        send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        frames_until(&mut rt, "initial sync", |r| r.state.snapshot.phase(&path, &main) == m::SyncPhase::Finished);
        assert!(rt.find_by_role("button", "Sync now").is_err());
        rt.click_by_role("button", "Open work");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Back to repositories").is_ok());
        rt.click_by_role("button", "Back to repositories");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Open work").is_ok());
        rt.click_by_role("button", "Open work");
        rt.frame(0.0);
        send(Command::SetDirection(m::Direction::PullOnly));
        git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
        send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        frames_until(&mut rt, "missing main", |r| r.find_by_role("button", "Stop tracking").is_ok());
        assert_eq!(rt.state.snapshot.phase(&path,&main),m::SyncPhase::MissingReadOnly);
        assert!(rt.find_by_role("button","Recreate").is_err());
        assert!(rt.find_by_role("button","Sync now").is_err());
        send(Command::RecreateBranch {path:path.clone(),branch:main.clone()});
        rt.click_by_role("button","Stop tracking");
        frames_until(&mut rt,"undo stop",|r|r.find_by_role("button","Undo").is_ok());
        rt.click_by_role("button","Undo");
        frames_until(&mut rt,"read-only pause restored",|r|r.state.snapshot.phase(&path,&main)==m::SyncPhase::MissingReadOnly
            && r.find_by_role("button","Stop tracking").is_ok());
        assert!(rt.find_by_role("button","Recreate").is_err());
        assert!(!dir.join("remote.git/refs/heads/main").exists());
        send(Command::Stop);
    }

    #[test]
    fn panel_pause_keeps_manual_sync_and_clears_on_resume() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-pause");
        let work = repository(&dir);
        let apps = windows(tracking(dir.join("configuration.json"), &work), 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let shows = |r: &Runtime<PanelWindow>, text: &str| r.elements().iter().any(|e|e.text.as_deref()==Some(text));
        send(Command::Connectivity(m::Network::Online));
        send(Command::SetPaused {path:path.clone(),paused:true});
        frames_until(&mut rt, "paused list", |r| shows(r,"Sync paused"));
        rt.click_by_role("button","Open work");
        frames_until(&mut rt, "paused details", |r| shows(r,"Auto-sync paused"));
        assert!(!rt.find_by_role("button","Sync now").unwrap().disabled);
        git(&work, &["commit","-q","--allow-empty","-m","manual"]);
        rt.click_by_role("button","Sync now");
        // The attempt and the redraw can fall on opposite sides of a minute boundary.
        frames_until(&mut rt, "manual sync while paused", |r| {
            matches!(branch(&r.state.snapshot, "main").map(|b| b.state.last_success),
                Some(m::LastSuccess::ManuallySyncedAt { .. }))
                && r.elements().iter().any(|e| e.text.as_deref()
                    .is_some_and(|text| text.starts_with("Manually synced ") && !text.contains("Next")))
        });
        let head = |dir: &Path| {
            let out = Process::new("git").arg("-C").arg(dir).args(["rev-parse", "refs/heads/main"]).output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        assert_eq!(head(&work), head(&dir.join("remote.git")));
        assert!(shows(&rt,"Auto-sync paused"));
        send(Command::SetPaused {path,paused:false});
        frames_until(&mut rt, "resumed", |r| !shows(r,"Auto-sync paused") && r.state.snapshot.paused.is_empty());
        send(Command::Stop);
    }

    #[test]
    fn panel_stop_and_undo_keep_the_last_branch_paused() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-stop");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let main = m::Branch("main".into());
        send(Command::Connectivity(m::Network::Online));
        send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        frames_until(&mut rt, "initial sync", |r| r.state.snapshot.phase(&path, &main) == m::SyncPhase::Finished);
        assert!(rt.find_by_role("button", "Sync now").is_err());
        rt.click_by_role("button", "Open work");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Back to repositories").is_ok());
        rt.click_by_role("button", "Back to repositories");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Open work").is_ok());
        rt.click_by_role("button", "Open work");
        rt.frame(0.0);
        git(&dir.join("remote.git"), &["update-ref", "-d", "refs/heads/main"]);
        send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        frames_until(&mut rt, "missing main", |r| r.find_by_role("button", "Stop tracking").is_ok());
        rt.click_by_role("button", "Recreate");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Confirm").is_ok());
        rt.click_by_role("button", "Cancel");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Recreate").is_ok());
        assert!(!dir.join("remote.git/refs/heads/main").exists());
        rt.click_by_role("button", "Stop tracking");
        frames_until(&mut rt, "undo", |r| r.find_by_role("button", "Undo").is_ok());
        rt.click_by_role("button", "Undo");
        frames_until(&mut rt, "restored pause", |r| r.state.snapshot.phase(&path, &main) == m::SyncPhase::MissingWritable
            && r.find_by_role("button", "Stop tracking").is_ok());
        rt.click_by_role("button", "Stop tracking");
        frames_until(&mut rt, "second undo", |r| r.find_by_role("button", "Undo").is_ok());
        rt.state.stopped[0].hovered = true;
        rt.frame(10.0);
        assert!(rt.find_by_role("button", "Undo").is_ok());
        rt.state.stopped[0].hovered = false;
        rt.frame(16.0);
        assert!(rt.find_by_role("button", "Undo").is_err());
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("No tracked branches")));
        assert!(rt.find_by_role("button", "Track").is_ok());
        assert!(!needs_you(&rt.state.snapshot));
        rt.click_by_role("button", "Track");
        frames_until(&mut rt, "recheck", |r| r.state.snapshot.phase(&path, &main) == m::SyncPhase::MissingWritable);
        send(Command::Stop);
    }

    #[test]
    fn stale_toast_replaces_the_deadline_and_never_opens_the_panel() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("stale-toast");
        let work = repository(&dir);
        let engine = tracking(dir.join("config.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let branch = m::Branch("main".into());
        send(Command::Connectivity(m::Network::Online));
        send(Command::SyncNow {
            path: path.clone(),
            branch: branch.clone(),
        });
        frames_until(&mut rt, "initial sync", |r| {
            r.state.snapshot.phase(&path, &branch) == m::SyncPhase::Finished
        });
        let period = rt.state.snapshot.notification_periods[&(path.clone(), branch.clone())].clone();
        send(Command::LeaveBranchAlone {
            path: path.clone(),
            branch: branch.clone(),
        });
        frames_until(&mut rt, "stopped", |r| r.state.snapshot.menu.rows.0.is_empty());
        let opened = PANEL_OPEN.load(Ordering::Relaxed);
        let generation = shared().toast.generation();
        let click = |period: &str| {
            notification_clicked(rune_notify::Click {
                id: "failure".into(),
                info: vec![
                    ("path".into(), path.0.clone()),
                    ("branch".into(), branch.0.clone()),
                    ("period".into(), period.into()),
                ],
            })
        };
        click("");
        assert_eq!(shared().toast.generation(), generation);
        click(&period);
        assert_eq!(shared().toast.generation(), generation + 1);
        click(&period);
        assert_eq!(shared().toast.generation(), generation + 2);
        assert!(!shared().toast.expire(generation + 1));
        assert!(shared().toast.expire(generation + 2));
        assert_eq!(PANEL_OPEN.load(Ordering::Relaxed), opened);
        send(Command::Stop);
    }

    #[test]
    fn settings_ignored_handoff_opens_picker_and_preserves_ignore_until_saved() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("ignored-handoff");
        let work = repository(&dir);
        git(&work, &["worktree","add","-q","-b","draft",dir.join("wt").to_str().unwrap()]);
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let store = dir.join("config.json");
        let apps = windows(tracking(store.clone(), &work), 2.0);
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH,720.),Env::new(true,2.));
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE,Env::new(true,2.));
        frames_until(&mut rt,"discovery", |r| branch(&r.state.snapshot,"draft").is_some());
        send(Command::LeaveBranchAlone {path:path.clone(),branch:m::Branch("draft".into())});
        frames_until(&mut rt,"ignored", |r| branch(&r.state.snapshot,"draft").unwrap().decision==m::BranchDecision::LeftAlone);
        rt.click_by_role("tab","work");
        rt.frame(0.02);
        assert!(rt.find_by_role("button","Track").is_err());
        rt.click_by_role("button","Ignored branches");
        rt.frame(0.04);
        git(&work,&["remote","remove","origin"]);
        rt.click_by_role("button","Track");
        frames_until(&mut panel,"guidance", |r| r.find_by_role("button","Open Terminal").is_ok() && r.find_by_role("button","Ignore").is_ok());
        assert!(panel.find_by_role("button","Track").is_err());
        panel.click_by_role("button","Ignore");
        panel.frame(0.1);
        git(&work,&["remote","add","origin","../remote.git"]);
        git(&work,&["remote","add","backup","../remote.git"]);
        for cancel in [true,false] {
            rt.click_by_role("button","Track");
            frames_until(&mut panel,"picker", |r| r.find_by_role("button","Choose remote").is_ok());
            assert!(panel.find_by_role("button","Confirm").unwrap().disabled);
            if cancel {
                panel.click_by_role("button","Cancel");
                panel.frame(0.2);
                assert!(panel.find_by_role("button","Choose remote").is_err());
            } else {
                panel.click_by_role("button","Choose remote");
                frames_until(&mut panel,"choices",|r|r.popup_menu().is_some());
                panel.resolve_popup(Some("origin")).unwrap();
                panel.frame(0.3);
                let blocked = store.with_extension("json.tmp");
                std::fs::create_dir(&blocked).unwrap();
                panel.click_by_role("button","Confirm");
                frames_until(&mut panel,"retry",|r|r.find_by_role("button","Retry").is_ok());
                std::fs::remove_dir(blocked).unwrap();
                panel.click_by_role("button","Cancel");
                panel.frame(0.4);
            }
            assert_eq!(branch(&panel.state.snapshot,"draft").unwrap().decision,m::BranchDecision::LeftAlone);
        }
        git(&work,&["remote","remove","backup"]);
        rt.click_by_role("button","Track");
        frames_until(&mut panel,"one remote",|r|branch(&r.state.snapshot,"draft").unwrap().decision==m::BranchDecision::Tracked);
        frames_until(&mut rt,"ignored section gone",|r|r.find_by_role("button","Ignored branches").is_err());
        frames_until(&mut panel,"first sync completed", |r| !r.state.snapshot.syncing && r.state.snapshot.phase(&path,&m::Branch("draft".into()))==m::SyncPhase::Finished);
        git(&work,&["remote","add","backup","../remote.git"]);
        send(Command::LeaveBranchAlone {path:path.clone(),branch:m::Branch("draft".into())});
        frames_until(&mut rt,"ignored again",|r|r.find_by_role("button","Ignored branches").is_ok());
        assert!(rt.find_by_role("button","Track").is_err());
        rt.click_by_role("button","Ignored branches");
        rt.frame(0.6);
        rt.click_by_role("button","Track");
        frames_until(&mut panel,"choose again",|r|r.find_by_role("button","Choose remote").is_ok());
        panel.click_by_role("button","Choose remote");
        frames_until(&mut panel,"destinations",|r|r.popup_menu().is_some());
        panel.resolve_popup(Some("backup")).unwrap();
        panel.frame(0.7);
        panel.click_by_role("button","Confirm");
        let key=(path,m::Branch("draft".into()));
        frames_until(&mut panel,"confirmed destination",|r|r.state.snapshot.destinations.get(&key)==Some(&m::Remote("backup".into())));
        send(Command::Stop);
        let (restored,_)=Engine::start(store,||{});
        assert_eq!(restored.snapshot().destinations.get(&key),Some(&m::Remote("backup".into())));
        restored.send(Command::Stop);
    }

    #[test]
    fn settings_pause_and_resume_keep_the_repository_selected() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("pause-settings");
        let work = repository(&dir);
        let apps = windows(tracking(dir.join("config.json"), &work), 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        frames_until(&mut rt, "repository", |r| r.find_by_role("tab","work").is_ok());
        rt.click_by_role("tab", "work");
        rt.frame(0.02);
        for (action, next) in [("Pause Syncing", "Resume Syncing"), ("Resume Syncing", "Pause Syncing")] {
            rt.click_by_role("button",action);
            frames_until(&mut rt, next, |r| r.find_by_role("button",next).is_ok());
            let first=rt.find_by_role("button",next).unwrap().rect;
            let forget=rt.find_by_role("button","Forget Repository…").unwrap().rect;
            assert_eq!(forget[0]-first[0]-first[2],8.);
            assert_eq!(rt.state.snapshot.configuration.repositories.0.len(),1);
            assert_eq!(branch(&rt.state.snapshot,"main").unwrap().decision,m::BranchDecision::Tracked);
        }
        frames_until(&mut rt,"first sync complete",|r| !r.state.snapshot.syncing && !r.state.snapshot.menu.rows.0.is_empty());
        send(Command::Stop);
        for (phase,count) in [(m::SyncPhase::Syncing,1),(m::SyncPhase::Idle,0)] {
            rt.update(move |s,tx| {
                let snap=&mut s.snapshot;
                let row=&mut snap.menu.rows.0[0];
                row.tone=m::Tone::Waiting;
                snap.queued.clear();
                snap.activity.insert((row.path.clone(),row.branch.clone()),phase);
                tx.settle();
            });
            rt.frame(1.);
            assert_eq!(rt.find_all_by_role("status","Syncing work").len(),count);
        }
    }

    #[test]
    fn repository_settings_review_the_replacement_url_after_access_fails() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("settings-address-review");
        let work = repository(&dir);
        let apps = windows(tracking(dir.join("config.json"), &work), 2.0);
        let mut settings = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let main = m::Branch("main".into());
        let sync = || send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        send(Command::Connectivity(m::Network::Online));
        frames_until(&mut settings, "initial sync", |r| r.state.snapshot.phase(&path, &main) == m::SyncPhase::Finished);
        settings.click_by_role("tab", "work");

        let refusal = dir.join("deny-push.sh");
        std::fs::write(&refusal, "echo 'fatal: unable to get password from user' >&2\nexit 1\n").unwrap();
        git(&work, &["config", "remote.origin.receivepack", &format!("sh '{}'", refusal.display())]);
        git(&work, &["commit", "--allow-empty", "-qm", "pending"]);
        sync();
        frames_until(&mut settings, "failed push", |r| !r.state.snapshot.auth.is_empty());
        let id = settings.state.snapshot.auth[0].id.clone();
        send(Command::RecoverAccess { id, event: m::AuthEvent::CheckAccess });
        frames_until(&mut settings, "access still unavailable in Settings", |r|
            r.elements().iter().any(|e| e.text.as_deref() == Some("Access still unavailable")));

        let remote = dir.join("remote.git");
        let ssh = dir.join("local-ssh.sh");
        // Keep a distinct displayable SSH address and route Git to the local fixture.
        std::fs::write(&ssh, format!(
            "case \"$2\" in
  git-upload-pack*) exec git-upload-pack '{}' ;;
  git-receive-pack*) exec git-receive-pack '{}' ;;
  *) exit 1 ;;
esac
",
            remote.display(), remote.display(),
        )).unwrap();
        git(&work, &["config", "ssh.variant", "simple"]);
        git(&work, &["config", "core.sshCommand", &format!("sh '{}'", ssh.display())]);
        git(&work, &["remote", "set-url", "origin", "ssh://smoke.example.invalid/test/repo.git"]);
        send(Command::Refresh);
        frames_until(&mut settings, "new URL observed", |r| !r.state.snapshot.recovery.is_empty());
        assert!(settings.elements().iter().any(|e| e.text.as_deref() == Some("Remote URL changed")));
        assert!(!settings.elements().iter().any(|e| e.text.as_deref() == Some("Access still unavailable")));
        assert!(settings.find_by_role("button", "Review URL").is_ok());

        panel.frame(0.0);
        settings.click_by_role("button", "Review URL");
        panel.frame(0.0);
        assert!(matches!(&panel.state.page, m::PanelPage::PanelDetails { path: selected, .. } if selected == &path),
            "Settings should open the repository details, got {:?}", panel.state.page);
        assert!(panel.find_by_role("button", "Use new URL").is_ok(), "panel buttons: {:?}",
            panel.elements().iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>());
        assert!(settings.find_by_role("button", "Review URL").is_ok());
        git(&work, &["config", "--unset", "remote.origin.receivepack"]);
        panel.click_by_role("button", "Use new URL");
        frames_until(&mut settings, "approval saved", |r| r.state.snapshot.recovery.is_empty());
        let tip = |repo: &Path| {
            let out = Process::new("git").arg("-C").arg(repo).args(["rev-parse", "main"]).output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        let pending = tip(&work);
        sync();
        frames_until(&mut settings, "replacement push completed", |r|
            !r.state.snapshot.syncing && tip(&remote) == pending);
        assert!(settings.find_by_role("button", "Review URL").is_err());
        assert!(settings.find_by_role("button", "Open in Dispatch panel").is_err());
        send(Command::Stop);
    }

    #[test]
    fn settings_relocation_picker_preserves_selection_and_validates_before_save() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("locate-folder");
        let work = repository(&dir);
        let store = dir.join("config.json");
        let apps = windows(tracking(store.clone(), &work), 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        frames_until(&mut rt, "saved sync", |r| branch(&r.state.snapshot,"main").is_some_and(|b| b.state.last_outcome == m::SyncOutcome::UpToDate));
        rt.click_by_role("tab", "work");
        let new = dir.join("moved");
        std::fs::rename(&work,&new).unwrap();
        send(Command::Refresh);
        frames_until(&mut rt,"missing folder",|r| r.find_by_role("button","Locate Folder…").is_ok());
        assert!(rt.find_by_role("button","Show in Finder").is_err());
        rt.click_by_role("button","Locate Folder…");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.5);
        assert!(rt.state.relocation_error.is_none());
        rt.click_by_role("button","Locate Folder…");
        rt.resolve_file_dialog(Some(dir.clone())).unwrap();
        frames_until(&mut rt,"wrong folder",|r| r.state.relocation_error.is_some());
        assert_eq!(rt.state.pane, SettingsPane::Repository { path:work.to_string_lossy().into() });
        rt.click_by_role("button","Locate Folder…");
        rt.resolve_file_dialog(Some(new.clone())).unwrap();
        frames_until(&mut rt,"located folder",|r| r.find_by_role("button","Show in Finder").is_ok() && r.state.relocation_error.is_none());
        assert_eq!(rt.state.pane, SettingsPane::Repository { path:new.to_string_lossy().into() });
        assert_eq!(m::launch(dispatch_agent::storage::load(&store)).configuration.repositories.0[0].repository.path.0,new.to_string_lossy());
        send(Command::Stop);
    }

    #[test]
    fn settings_relocation_reveals_missing_branch_in_panel() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("locate-panel");
        let work = repository(&dir);
        let apps = windows(tracking(dir.join("config.json"), &work), 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.), Env::new(true, 2.0));
        frames_until(&mut rt, "first sync", |r| branch(&r.state.snapshot,"main").is_some_and(|b| b.state.last_outcome == m::SyncOutcome::UpToDate));
        rt.click_by_role("tab","work");
        let new = dir.join("copy");
        git(&dir,&["clone","-q","remote.git","copy"]);
        git(&new,&["checkout","-qb","develop"]);
        git(&new,&["branch","-D","main"]);
        std::fs::rename(&work,dir.join("original")).unwrap();
        send(Command::Refresh);
        frames_until(&mut rt,"missing folder",|r| r.find_by_role("button","Locate Folder…").is_ok());
        rt.click_by_role("button","Locate Folder…");
        rt.resolve_file_dialog(Some(new)).unwrap();
        frames_until(&mut rt,"missing local warning",|r| r.find_by_role("button","Resolve in Dispatch panel").is_ok());
        rt.click_by_role("button","Resolve in Dispatch panel");
        frames_until(&mut panel,"branch recovery",|r| r.find_by_role("button","Stop tracking").is_ok());
        assert!(panel.state.flash.targets.contains("main"));
        assert!(panel.find_by_role("button","Recreate").is_err());
        assert!(panel.find_by_role("button","Sync now").is_err());
        assert!(panel.find_by_role("button","Open Terminal").is_ok());
        panel.click_by_role("button","Stop tracking");
        frames_until(&mut rt,"stop tracking", |r| r.state.snapshot.menu.rows.0.is_empty());
        send(Command::Stop);
    }

    #[test]
    fn settings_selection_follows_saved_repository_removal() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("settings-removal");
        let file = dir.join("config.json");
        let mut config = m::launch(m::StoredConfiguration::NoConfiguration).configuration;
        config.onboarding = m::Onboarding::Onboarded;
        config.repositories.0 = ["notes", "website", "dotfiles"].map(|name| m::new_repository(
            m::RepositoryPath(format!("/code/{name}")), m::Remote("origin".into()), m::Branch("main".into())
        )).to_vec();
        dispatch_agent::storage::save(&file, &config).unwrap();
        let (engine, _) = Engine::start(file.clone(), changed);
        let apps = windows(engine, 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        let repo = |name: &str| SettingsPane::Repository { path: format!("/code/{name}") };
        rt.frame(0.);
        rt.click_by_role("tab", "website");
        rt.frame(0.1);
        assert_eq!(rt.state.pane, repo("website"));
        let blocked = file.with_extension("json.tmp");
        // The startup save can still own the temporary path. Claim it
        // atomically once that file has been renamed into place.
        frames_until(&mut rt, "startup save to release config.json.tmp", |_| {
            match std::fs::create_dir(&blocked) {
                Ok(()) => true,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && !blocked.is_dir() => false,
                Err(e) => panic!("cannot block settings save: {e}"),
            }
        });
        let remove = |name: &str| send(Command::RemoveRepository { path: m::RepositoryPath(format!("/code/{name}")) });
        remove("website");
        frames_until(&mut rt, "rejected removal", |r| r.state.snapshot.settings_failure.is_some());
        assert_eq!(rt.state.pane, repo("website"));
        std::fs::remove_dir(blocked).unwrap();
        for (name, count, expected) in [
            ("website", 2, repo("dotfiles")),
            ("dotfiles", 1, repo("notes")),
            ("notes", 0, SettingsPane::General),
        ] {
            remove(name);
            frames_until(&mut rt, "saved removal", |r| r.state.snapshot.configuration.repositories.0.len() == count);
            assert_eq!(rt.state.pane, expected);
        }
        send(Command::Stop);
    }

    #[test]
    fn dark_settings_scroll_lists_independently() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("settings-scroll");
        let work = repository(&dir);
        let apps = windows(tracking(dir.join("config.json"), &work), 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        frames_until(&mut rt, "ready", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        rt.update(|s, _| {
            let repos = &mut s.snapshot.configuration.repositories.0;
            let mut repo = repos[0].clone();
            let b = repo.branches.0[0].clone();
            repo.branches.0 = (1..=12).map(|n| {
                let mut row = b.clone();
                row.branch = m::Branch(format!("topic-{n}"));
                row
            }).collect();
            *repos = (1..=20).map(|n| {
                let mut item = repo.clone();
                item.repository.path = m::RepositoryPath(format!("/code/project-{n}"));
                item
            }).collect();
        });
        rt.frame(0.1);
        let add = rt.find_by_role("button", "Add Repository").unwrap().rect;
        let first = rt.find_by_role("tab", "project-1").unwrap().rect;
        let second = rt.find_by_role("tab", "project-2").unwrap().rect;
        assert_eq!(first[1] - add[1] - add[3], 8.);
        assert_eq!(second[1] - first[1] - first[3], 2.);
        rt.update(|_, tx| tx.scroll_to_instant("settings-repositories", 0., 320.));
        rt.frame(0.2);
        rt.frame(0.3);
        rt.click_by_role("tab","project-17");
        rt.frame(0.4);
        let before = rt.find_by_role("tab","project-17").unwrap().rect;
        let footer = rt.find_by_role("button","Pause Syncing").unwrap().rect;
        let brand = rt.find_by_role("link", "Built with Buttermilk").unwrap().rect;
        assert_eq!(footer[1] + footer[3] / 2., brand[1] + brand[3] / 2.);
        assert_eq!(grid::SETTINGS_SIZE.1 - footer[1] - footer[3], 12.);
        let remove = rt.find_by_role("button", "Forget Repository…").unwrap().rect;
        assert_eq!(remove[1], footer[1]);
        assert_eq!(remove[0] - footer[0] - footer[2], 8.);
        rt.update(|_, tx| tx.scroll_to_instant("tracked-/code/project-17", 0., 384.));
        rt.frame(0.5);
        rt.frame(0.6);
        let last = rt.elements().iter().find(|e|e.text.as_deref()==Some("topic-12")).unwrap().rect;
        assert!(last[1] > 480. && last[1]+last[3] < footer[1], "{last:?}");
        assert_eq!(before,rt.find_by_role("tab","project-17").unwrap().rect);
        assert_eq!(footer,rt.find_by_role("button","Pause Syncing").unwrap().rect);
        rt.update(|s,_| {
            let branches=&mut s.snapshot.configuration.repositories.0[16].branches.0;
            for i in 1..=8 {
                let mut b=branches[0].clone();
                b.branch=m::Branch(format!("ignored-{i}"));
                b.decision=m::BranchDecision::LeftAlone;
                branches.push(b);
            }
        });
        rt.frame(0.7);
        rt.update(|_, tx| tx.scroll_to_instant("tracked-/code/project-17",0.,1000.));
        rt.frame(0.8);
        rt.frame(0.9);
        rt.click_by_role("button","Ignored branches");
        rt.frame(1.);
        rt.update(|_, tx| tx.scroll_to_instant("tracked-/code/project-17",0.,2000.));
        rt.frame(1.1);
        rt.frame(1.2);
        let header = rt.find_by_role("button","Ignored branches").unwrap().rect;
        let tail = rt.elements().iter().find(|e|e.text.as_deref()==Some("ignored-8")).unwrap().rect;
        assert!((header[1]-325.).abs()<2., "{header:?}");
        assert!(tail[1]>480. && tail[1]+tail[3]<footer[1],"{tail:?}");
        assert_eq!(before,rt.find_by_role("tab","project-17").unwrap().rect);
        assert_eq!(footer,rt.find_by_role("button","Pause Syncing").unwrap().rect);
    }

    #[test]
    fn dark_settings_edit_tracked_remotes_and_inherit_defaults() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("settings-route");
        let work = repository(&dir);
        git(&work, &["remote","add","backup","../remote.git"]);
        git(&work, &["branch","untracked"]);
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        let key = (path.clone(), m::Branch("main".into()));
        let apps = windows(tracking(dir.join("config.json"), &work), 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        rt.frame(0.0);
        rt.click_by_role("tab", "work");
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Track").is_err());
        assert!(rt.elements().iter().all(|e|e.text.as_deref()!=Some("untracked")));
        rt.click("popup-retry-count");
        rt.resolve_popup(Some(&tag(&m::RetryCount::TwoRetries))).unwrap();
        frames_until(&mut rt, "own count", |r| matches!(
            r.state.snapshot.configuration.repositories.0[0].repository.overrides.retries, m::RetriesChoice::OwnCount { .. }
        ));
        rt.click("popup-retry-delay");
        rt.resolve_popup(Some(&tag(&m::RetryDelay::FiveMinutes))).unwrap();
        frames_until(&mut rt, "own delay", |r| matches!(
            r.state.snapshot.configuration.repositories.0[0].repository.overrides.retries, m::RetriesChoice::OwnRetries {
                value: m::Retries::Retrying { count: m::RetryCount::TwoRetries, delay: m::RetryDelay::FiveMinutes }
            }
        ));
        rt.click("popup-retry-count");
        rt.resolve_popup(Some(INHERIT)).unwrap();
        frames_until(&mut rt, "keep delay", |r| matches!(
            r.state.snapshot.configuration.repositories.0[0].repository.overrides.retries, m::RetriesChoice::OwnDelay { .. }
        ));
        rt.click("split-main");
        rt.frame(0.04);
        rt.click("popup-pull-main");
        frames_until(&mut rt,"pull options",|r|r.popup_menu().is_some());
        rt.resolve_popup(Some("backup")).unwrap();
        frames_until(&mut rt,"split route",|r|r.state.snapshot.routes.get(&key).is_some_and(|route|route.pull.remote.0=="backup" && route.push.remote.0=="origin"));
        rt.click("join-main");
        rt.resolve_popup(None).unwrap();
        rt.frame(0.08);
        rt.click("join-main");
        rt.resolve_popup(Some("origin")).unwrap();
        frames_until(&mut rt,"joined route",|r|r.state.snapshot.routes.get(&key).is_some_and(|route|route.pull.remote==route.push.remote));
        rt.click("popup-direction");
        rt.resolve_popup(Some(&tag(&m::Direction::PullOnly))).unwrap();
        frames_until(&mut rt,"override",|r|matches!(r.state.snapshot.configuration.repositories.0[0].repository.overrides.direction,m::DirectionChoice::OwnDirection{value:m::Direction::PullOnly}));
        rt.click("popup-direction");
        rt.resolve_popup(Some(INHERIT)).unwrap();
        frames_until(&mut rt,"inherit",|r|matches!(r.state.snapshot.configuration.repositories.0[0].repository.overrides.direction,m::DirectionChoice::InheritDirection));
        send(Command::Stop);
    }

    #[test]
    fn settings_clear_window_controls_and_separate_direction_targets() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (engine, _) = Engine::start(temp("settings-spacing").join("config.json"), changed);
        let mut rt = windows(engine, 2.0).settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        rt.frame(0.03);
        let top = rt.find_by_role("tab", "General").unwrap().rect[1];
        let tabs = ["General", "Notifications", "About"].map(|label| rt.find_by_role("tab", label).unwrap().rect);
        for pair in tabs.windows(2) {
            assert_eq!(pair[1][1] - pair[0][1] - pair[0][3], 2.);
        }
        let buttons = ["Push and pull", "Push only", "Pull only"]
            .map(|label| rt.find_by_role("button", label).unwrap().rect);
        let gaps = buttons.windows(2).map(|pair| pair[1][0] - pair[0][0] - pair[0][2]).collect::<Vec<_>>();
        send(Command::Stop);
        assert!(top >= 40.0 && gaps == [2.0, 2.0], "General y={top}, Direction gaps={gaps:?}");
        assert_eq!(buttons[2][0] + buttons[2][2] - buttons[0][0], 288.0);
    }

    #[test]
    fn about_checks_downloads_retries_and_waits_for_restart() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (engine, _) = Engine::start(temp("manual-check").join("config.json"), changed);
        let updates = engine.updates.clone();
        let apps = windows(engine, 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        rt.frame(0.03);
        rt.click_by_role("tab", "About");
        rt.frame(0.04);
        rt.click_by_role("button", "Check for Updates…");
        rt.frame(0.05);
        assert!(rt.find("update-progress").is_some());
        updates.finish_lookup(m::LookupOutcome::LookupCurrent);
        frames_until(&mut rt,"up to date",|r|r.elements().iter().any(|e|e.text.as_deref()==Some("Dispatch is up to date.")));
        rt.click_by_role("button", "Check for Updates…");
        updates.finish_lookup(m::LookupOutcome::LookupError);
        frames_until(&mut rt,"retry check",|r|r.find_by_role("button","Try Again").is_ok());
        rt.click_by_role("button","Try Again");
        updates.downloading("0.1.2".into());
        frames_until(&mut rt,"download",|r|r.elements().iter().any(|e|e.text.as_deref()==Some("Downloading Dispatch 0.1.2…")));
        updates.finish_lookup(m::LookupOutcome::LookupError);
        frames_until(&mut rt,"download failed",|r|r.elements().iter().any(|e|e.text.as_deref()==Some("Dispatch couldn’t download the update.")));
        rt.click_by_role("button","Try Again");
        updates.prepared("0.1.2".into());
        frames_until(&mut rt,"ready",|r|r.find_by_role("button","Restart to Update").is_ok());
        let lease=updates.begin(m::DispatchOperation::ManualSync).unwrap();
        rt.click_by_role("button","Restart to Update");
        assert_eq!(updates.view().0,m::UpdateSurface::WaitingNotice);
        drop(lease);
        // Startup work can still hold a lease after the manual sync finishes.
        frames_until(&mut rt, "installation after all work finishes", |_| {
            updates.view().0 == m::UpdateSurface::InstallationScreen
        });
        send(Command::Stop);
    }

    #[test]
    fn dark_settings_navigate_and_persist_defaults() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("settings-defaults");
        let file = dir.join("config.json");
        let (engine, _) = Engine::start(file.clone(), changed);
        let apps = windows(engine, 2.0);
        let mut rt = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(true, 2.0));
        rt.frame(0.03);
        rt.click_by_role("tab", "Notifications");
        // Focus refreshes permission asynchronously. Drive each fixture after pending publications.
        for (notice, label) in [
            (m::NotificationNotice::AllowNotifications, "Allow Notifications"),
            (m::NotificationNotice::NotificationsOff, "Open Settings"),
        ] {
            frames_until(&mut rt, label, |r| {
                if r.find_by_role("button", label).is_ok() { return true; }
                let value = notice.clone();
                r.update(move |s, _| s.snapshot.menu.notice = value);
                false
            });
        }
        rt.click_by_role("tab", "About");
        rt.frame(0.03);
        assert_eq!(rt.state.pane, SettingsPane::About);
        rt.click_by_role("tab", "General");
        rt.frame(0.03);
        rt.click("popup-pushes-per-hour");
        rt.resolve_popup(Some(&tag(&m::PushesPerHour::Two))).unwrap();
        frames_until(&mut rt, "frequency", |r| r.state.snapshot.configuration.policy.pushes_per_hour == m::PushesPerHour::Two);
        rt.click("retry-enabled");
        frames_until(&mut rt, "retries off", |r| r.state.snapshot.configuration.policy.retries == m::Retries::NoRetries);
        rt.click("retry-enabled");
        frames_until(&mut rt, "retries on", |r| matches!(r.state.snapshot.configuration.policy.retries, m::Retries::Retrying { .. }));
        rt.click("popup-retry-count");
        rt.resolve_popup(Some(&tag(&m::RetryCount::TwoRetries))).unwrap();
        frames_until(&mut rt, "retry count", |r| matches!(r.state.snapshot.configuration.policy.retries, m::Retries::Retrying {count:m::RetryCount::TwoRetries,..}));
        rt.click_by_role("button", "Pull only");
        frames_until(&mut rt, "direction", |r| r.state.snapshot.configuration.policy.direction == m::Direction::PullOnly);
        let saved = rt.state.snapshot.configuration.policy.clone();
        assert_eq!(m::launch(dispatch_agent::storage::load(&file)).configuration.policy, saved);
        std::fs::create_dir(file.with_extension("json.tmp")).unwrap();
        rt.click_by_role("button", "Push only");
        frames_until(&mut rt, "write rejected", |r| r.state.snapshot.settings_failure.is_some());
        assert_eq!(rt.state.snapshot.configuration.policy, saved);
        assert_eq!(m::launch(dispatch_agent::storage::load(&file)).configuration.policy, saved);
        send(Command::Stop);
    }

    #[test]
    fn notification_banner_follows_permission_with_and_without_repositories() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-notification");
        let work = repository(&dir);
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "repository", |r| !r.state.snapshot.menu.rows.0.is_empty() && !r.state.snapshot.syncing);
        send(Command::Stop);
        for empty in [false,true] {
            for (permission,button) in [
                (m::Permission::NotAsked,Some("Allow")),
                (m::Permission::Denied,Some("Open Settings")),
                (m::Permission::Granted,None),
            ] {
                rt.update(move |s,_|{
                    s.snapshot.menu.notice=m::notice_for(permission);
                    if empty {
                        s.snapshot.menu.rows.0.clear();
                        s.snapshot.configuration.repositories.0.clear();
                        s.snapshot.menu.state=m::MenuState::NoRepositories;
                    }
                });
                rt.frame(0.03);
                rt.frame(0.03);
                for label in ["Allow","Open Settings"] {
                    assert_eq!(rt.find_all_by_role("button",label).len(),usize::from(button==Some(label)));
                }
                assert_eq!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Get sync failure alerts.")),button.is_some());
            }
        }
    }

    #[test]
    fn inbox_no_remotes_keeps_ignore_and_recovers_without_reopening() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("inbox-empty");
        let work = repository(&dir);
        let at = dir.join("wt");
        git(&work, &["worktree", "add", "-q", "-b", "draft", at.to_str().unwrap()]);
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "fork.git"]);
        git(&work, &["remote", "add", "fork", "../fork.git"]);
        let store = dir.join("config.json");
        let engine = tracking(store.clone(), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "draft found", |r| {
            r.state.snapshot.menu.new_branches.0.len() == 1 && !r.state.snapshot.syncing
        });
        git(&work, &["remote", "remove", "fork"]);
        git(&work, &["remote", "remove", "origin"]);
        send(Command::Refresh);
        let notice = |r: &mut Runtime<PanelWindow>| {
            r.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("No remotes configured"))
        };
        frames_until(&mut rt, "missing on home", notice);
        rt.click_by_role("button", "Open work");
        rt.frame(0.02);
        assert!(notice(&mut rt));
        assert!(rt.find_by_role("button", "Track").is_err());
        assert!(rt.find_by_role("button", "Ignore").is_ok());
        assert!(rt.find_by_role("button", "Open Terminal").is_ok());
        git(&work, &["remote", "add", "origin", "../remote.git"]);
        send(Command::Refresh);
        frames_until(&mut rt, "track after recovery", |r| {
            r.find_by_role("button", "Track").is_ok() && !notice(r)
        });
        assert!(!notice(&mut rt));
        send(Command::Stop);
    }

    #[test]
    fn inbox_deleted_branch_stays_until_dismissed() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("inbox-deleted");
        let work = repository(&dir);
        let at = dir.join("wt");
        git(&work, &["worktree", "add", "-q", "-b", "draft", at.to_str().unwrap()]);
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "fork.git"]);
        git(&work, &["remote", "add", "fork", "../fork.git"]);
        let store = dir.join("config.json");
        let engine = tracking(store.clone(), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "draft found", |r| {
            r.state.snapshot.menu.new_branches.0.len() == 1 && !r.state.snapshot.syncing
        });
        rt.click_by_role("button", "Open work");
        rt.frame(0.02);
        rt.click_by_role("button", "Track");
        frames_until(&mut rt, "picker", |r| r.find_by_role("button", "Choose remote").is_ok());
        rt.click_by_role("button", "Choose remote");
        frames_until(&mut rt, "menu", |r| r.popup_menu().is_some());
        rt.resolve_popup(Some("fork")).unwrap();
        rt.frame(0.02);
        git(&work, &["worktree", "remove", at.to_str().unwrap()]);
        git(&work, &["branch", "-D", "draft"]);
        rt.click_by_role("button", "Confirm");
        frames_until(&mut rt, "deleted", |r| r.find_by_role("button", "Dismiss").is_ok());
        assert!(rt.find_by_role("button", "Confirm").is_err());
        rt.click_by_role("button", "Dismiss");
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Dismiss").is_err());
        assert!(rt.find_by_role("button", "Track").is_err());
        assert!(!dir.join("fork.git/refs/heads/draft").exists());
        send(Command::Stop);
    }

    #[test]
    fn inbox_confirmation_revalidates_and_waits_for_durable_tracking() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("inbox-save");
        let work = repository(&dir);
        let at = dir.join("wt");
        git(&work, &["worktree", "add", "-q", "-b", "draft", at.to_str().unwrap()]);
        git(&dir, &["init", "-q", "--bare", "--initial-branch=main", "fork.git"]);
        git(&work, &["remote", "add", "fork", "../fork.git"]);
        let store = dir.join("config.json");
        let engine = tracking(store.clone(), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "draft found", |r| {
            r.state.snapshot.menu.new_branches.0.len() == 1 && !r.state.snapshot.syncing
        });
        rt.click_by_role("button", "Open work");
        rt.frame(0.02);
        rt.click_by_role("button", "Track");
        frames_until(&mut rt, "picker", |r| r.find_by_role("button", "Choose remote").is_ok());
        rt.click_by_role("button", "Choose remote");
        frames_until(&mut rt, "menu", |r| r.popup_menu().is_some());
        rt.resolve_popup(Some("fork")).unwrap();
        rt.frame(0.02);
        git(&work, &["remote", "remove", "fork"]);
        rt.click_by_role("button", "Confirm");
        frames_until(&mut rt, "removed destination stays selected", |r| {
            r.find_by_role("button", "fork").is_ok_and(|b| !b.disabled)
                && r.find_by_role("button", "Confirm").is_ok_and(|b| b.disabled)
        });
        rt.click_by_role("button", "fork");
        frames_until(&mut rt, "updated choices", |r| r.popup_menu().is_some());
        let menu = rt.popup_menu().unwrap();
        assert!(matches!(&menu.entries[0], rune::PopupEntry::Item(i)
            if i.title == "fork (removed)" && i.checked && !i.enabled));
        assert!(matches!(&menu.entries[1], rune::PopupEntry::Item(i)
            if i.id == "origin" && !i.checked && i.enabled));
        rt.resolve_popup(None).unwrap();
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Confirm").unwrap().disabled);
        rt.click_by_role("button", "fork");
        frames_until(&mut rt, "reopened choices", |r| r.popup_menu().is_some());
        rt.resolve_popup(Some("origin")).unwrap();
        rt.frame(0.02);
        let backup = dir.join("saved.json");
        std::fs::rename(&store, &backup).unwrap();
        std::fs::create_dir(&store).unwrap();
        rt.click_by_role("button", "Confirm");
        frames_until(&mut rt, "retry", |r| r.find_by_role("button", "Retry").is_ok());
        assert!(rt.find_by_role("button", "origin").is_ok());
        assert_ne!(
            branch(&rt.state.snapshot, "draft").unwrap().decision,
            m::BranchDecision::Tracked
        );
        assert!(!dir.join("remote.git/refs/heads/draft").exists());
        std::fs::remove_dir(&store).unwrap();
        std::fs::rename(&backup, &store).unwrap();
        rt.click_by_role("button", "Retry");
        // Tracking is published before address inspection and dispatch. The first
        // idle snapshot can still precede the push, so await this branch's result.
        let path = m::RepositoryPath(work.display().to_string());
        let draft = m::Branch("draft".into());
        frames_until(&mut rt, "tracked and pushed", |r| {
            branch(&r.state.snapshot, "draft").is_some_and(|b| b.decision == m::BranchDecision::Tracked)
                && r.state.snapshot.phase(&path, &draft) == m::SyncPhase::Finished
                && !r.state.snapshot.syncing
        });
        assert!(dir.join("remote.git/refs/heads/draft").exists());
        send(Command::Stop);
    }

    #[test]
    fn inbox_ignore_restores_the_decision_and_expires_independently() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("inbox-undo");
        let work = repository(&dir);
        for name in ["one", "two"] {
            let at = dir.join(name);
            git(&work, &["worktree", "add", "-q", "-b", name, at.to_str().unwrap()]);
        }
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        frames_until(&mut rt, "two discoveries", |rt| {
            rt.state.snapshot.menu.new_branches.0.len() == 2
        });
        rt.click_by_role("button", "Open work");
        rt.frame(0.02);
        let first = rt.state.snapshot.menu.new_branches.0[0].branch.0.clone();
        let original = branch(&rt.state.snapshot, &first).unwrap().decision;
        let [x, y, w, h] = rt.find_all_by_role("button", "Ignore")[0].rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        frames_until(&mut rt, "one undo", |rt| rt.find_by_role("button", "Undo").is_ok());
        let [_, after, _, _] = rt.find_by_role("button", "Undo").unwrap().rect;
        assert!((after - y).abs() < 1.0);
        assert_eq!(rt.state.snapshot.menu.new_branches.0.len(), 1);
        rt.click_by_role("button", "Undo");
        frames_until(&mut rt, "discovery restored", |rt| {
            rt.find_all_by_role("button", "Ignore").len() == 2
        });
        assert_eq!(branch(&rt.state.snapshot, &first).unwrap().decision, original);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        frames_until(&mut rt, "first ignored", |rt| rt.find_by_role("button", "Undo").is_ok());
        rt.pointer_move(-10.0, -10.0);
        rt.frame(0.03);
        rt.frame(2.0);
        rt.click_by_role("button", "Ignore");
        frames_until(&mut rt, "two undos", |rt| {
            rt.find_all_by_role("button", "Undo").len() == 2
        });
        let [x, y, w, h] = rt.find_all_by_role("button", "Undo")[1].rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(0.02);
        rt.frame(5.1);
        rt.frame(0.02);
        assert_eq!(rt.find_all_by_role("button", "Undo").len(), 1);
        rt.pointer_move(-10.0, -10.0);
        rt.frame(0.02);
        rt.frame(5.1);
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Undo").is_err());
        assert!(rt.state.snapshot.menu.new_branches.0.is_empty());
        send(Command::Stop);
    }

    #[test]
    fn the_panel_syncs_now_tracks_and_leaves_alone() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel");
        let work = repository(&dir);
        // Only a branch checked out in a worktree is found.
        let worktree = |name: &str| {
            let at = dir.join(format!("wt-{name}"));
            git(&work, &["worktree", "add", "--quiet", "-b", name, at.to_str().unwrap()]);
        };
        worktree("spike");
        let engine = tracking(dir.join("configuration.json"), &work);
        let apps = windows(engine, 2.0);
        let mut rt = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(false, 2.0));
        frames_until(&mut rt, "spike to be found", |rt| {
            branch(&rt.state.snapshot, "spike").is_some_and(|b| matches!(b.decision, m::BranchDecision::Found { .. }))
        });

        rt.click_by_role("button", "Open work");
        rt.frame(0.0);

        // The remote goes away: a sync fails, retries are left, and the row offers Sync now.
        std::fs::rename(dir.join("remote.git"), dir.join("remote.away")).unwrap();
        let main = m::Branch("main".into());
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        send(Command::SyncNow { path: path.clone(), branch: main.clone() });
        frames_until(&mut rt, "main to wait for its retry", |rt| {
            rt.state.snapshot.phase(&path, &main) == m::SyncPhase::Finished
                && branch(&rt.state.snapshot, "main").is_some_and(|b| b.state.last_outcome == m::SyncOutcome::Unreachable)
                && rt.find_by_role("button", "Sync now").is_ok()
        });
        assert_eq!(branch(&rt.state.snapshot, "main").unwrap().state.last_outcome, m::SyncOutcome::Unreachable);
        // It comes back; Sync now syncs at once, without waiting for the retry.
        std::fs::rename(dir.join("remote.away"), dir.join("remote.git")).unwrap();
        rt.click_by_role("button", "Sync now");
        frames_until(&mut rt, "Sync now's sync", |rt| {
            branch(&rt.state.snapshot, "main").is_some_and(|b| b.state.last_outcome == m::SyncOutcome::UpToDate)
        });

        git(&dir, &["init", "--quiet", "--bare", "--initial-branch=main", "fork.git"]);
        git(&work, &["remote", "add", "fork", "../fork.git"]);
        for cancel in [true, false] {
            rt.click_by_role("button", "Track");
            frames_until(&mut rt, "inline destination", |rt| rt.find_by_role("button", "Choose remote").is_ok());
            assert!(rt.popup_menu().is_none());
            assert!(rt.find_by_role("button", "Confirm").unwrap().disabled);
            rt.click_by_role("button", "Choose remote");
            frames_until(&mut rt, "menu to dismiss", |rt| rt.popup_menu().is_some());
            rt.resolve_popup(None).unwrap();
            rt.frame(0.0);
            assert!(rt.find_by_role("button", "Confirm").unwrap().disabled);
            rt.click_by_role("button", "Choose remote");
            frames_until(&mut rt, "remote menu", |rt| rt.popup_menu().is_some());
            rt.resolve_popup(Some("fork")).unwrap();
            frames_until(&mut rt, "draft destination", |rt| rt.find_by_role("button", "fork").is_ok());
            assert_ne!(branch(&rt.state.snapshot, "spike").unwrap().decision, m::BranchDecision::Tracked);
            assert!(!rt.find_by_role("button", "Confirm").unwrap().disabled);
            if cancel {
                rt.click_by_role("button", "Cancel");
                frames_until(&mut rt, "decision restored", |rt| rt.find_by_role("button", "Track").is_ok());
                assert_ne!(branch(&rt.state.snapshot, "spike").unwrap().decision, m::BranchDecision::Tracked);
            } else {
                rt.click_by_role("button", "Confirm");
            }
        }
        frames_until(&mut rt, "spike to be tracked", |rt| {
            branch(&rt.state.snapshot, "spike").is_some_and(|b| b.decision == m::BranchDecision::Tracked)
        });

        assert_eq!(rt.state.snapshot.destinations.get(&(path.clone(), m::Branch("spike".into()))), Some(&m::Remote("fork".into())));
        worktree("old");
        send(Command::SyncNow { path, branch: main });
        frames_until(&mut rt, "old to be found", |rt| rt.find_by_role("button", "Ignore").is_ok());
        rt.click_by_role("button", "Ignore");
        frames_until(&mut rt, "old to be left alone", |rt| {
            branch(&rt.state.snapshot, "old").is_some_and(|b| b.decision == m::BranchDecision::LeftAlone)
        });
        let mut settings = apps.settings_app.headless_runtime(grid::SETTINGS_SIZE, Env::new(false, 2.0));
        let path = m::RepositoryPath(work.to_string_lossy().into_owned());
        settings.state.pane = SettingsPane::Repository { path: path.0.clone() };
        frames_until(&mut settings, "both tracked branches", |rt| {
            branch(&rt.state.snapshot, "spike").is_some_and(|b| b.decision == m::BranchDecision::Tracked)
        });
        settings.click("popup-remote-main");
        frames_until(&mut settings, "remote menu", |rt| rt.popup_menu().is_some());
        settings.resolve_popup(Some("fork")).unwrap();
        frames_until(&mut settings, "main moved to fork", |rt| {
            rt.state.snapshot.destinations.get(&(path.clone(), m::Branch("main".into()))) == Some(&m::Remote("fork".into()))
        });
        settings.click("popup-remote-spike");
        frames_until(&mut settings, "remote menu", |rt| rt.popup_menu().is_some());
        settings.resolve_popup(Some("origin")).unwrap();
        frames_until(&mut settings, "spike moved back to origin", |rt| {
            rt.state.snapshot.destinations.get(&(path.clone(), m::Branch("spike".into()))) == Some(&m::Remote("origin".into()))
        });
        assert_eq!(settings.state.snapshot.destinations.get(&(path, m::Branch("main".into()))), Some(&m::Remote("fork".into())));
        send(Command::Stop);
    }

    #[test]
    fn panel_add_storage_blocks_click_and_shortcut_until_recovery() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("panel-add-storage");
        // This test drives both storage snapshots explicitly. A live startup update would overwrite them.
        let (engine, _) = Engine::start(dir.join("configuration.json"), || {});
        let apps = windows(engine, 2.0);
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        panel.frame(0.0);
        panel.window_focus(true);
        let shortcut = || KeyEvent { key: Key::Command('n'), mods: Default::default() };
        for (state, role) in [
            (m::MenuState::NoRepositories, "button"),
            (m::MenuState::SomeRepositories { tone: m::Tone::Calm }, "menuitem"),
        ] {
            panel.update(|s, _| {
                s.snapshot.menu.state = state;
                s.snapshot.menu.notice=m::NotificationNotice::NotificationsOff;
                s.snapshot.storage_warning = m::StorageWarning::ShowStorageWarning;
            });
            panel.frame(0.0);
            let y=|caption:&str|panel.elements().iter().find(|e|e.text.as_deref()==Some(caption)).unwrap_or_else(||panic!("missing {caption}")).rect[1];
            let warning=y("Dispatch can’t save changes");
            assert!(warning>40.0);
            if role == "menuitem" {
                assert!(y("Needs attention") < warning);
            }
            assert!(y("Notifications are off")>warning+60.0);
            assert!(!panel.find_by_role("button","Open Settings").unwrap().disabled);
            assert!(panel.find_by_role(role, "Add Repository…").unwrap().disabled);
            let _ = panel.try_click_by_role(role, "Add Repository…");
            panel.frame(0.0);
            assert!(panel.file_dialog().is_none() && !panel.state.picking_folder, "{role} opened picker");
            panel.key(shortcut());
            panel.frame(0.0);
            assert!(panel.file_dialog().is_none() && !panel.state.picking_folder, "⌘N opened picker");
            panel.update(|s, _| s.snapshot.storage_warning = m::StorageWarning::HideStorageWarning);
            panel.frame(0.0);
            assert!(!panel.find_by_role(role, "Add Repository…").unwrap().disabled);
            for use_key in [true, false] {
                if use_key { panel.key(shortcut()); } else { panel.click_by_role(role, "Add Repository…"); }
                panel.frame(0.0);
                panel.resolve_file_dialog(None).expect("picker available after recovery");
                panel.frame(0.0);
            }
        }
        send(Command::Stop);
    }

    #[test]
    fn shared_replacement_requires_selection_and_updates_both_branches() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("shared-replacement");
        let work = repository(&dir);
        git(&work, &["branch", "topic"]);
        git(&work, &["push", "-qu", "origin", "topic"]);
        let (engine, _) = Engine::start(dir.join("configuration.json"), changed);
        let path = m::RepositoryPath(work.display().to_string());
        let mut setup = engine.preview(path.clone()).unwrap();
        let page = m::SetupPage::RemotePage {
            remote: m::Remote("origin".into()),
        };
        setup.edit(
            page.clone(),
            m::SetupEdit::ToggleRow {
                branch: m::Branch("topic".into()),
            },
        );
        let (reply, result) = mpsc::channel();
        engine.send(Command::AddSelection { setup, page, reply });
        result.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
        let apps = windows(engine, 2.0);
        let mut panel = apps
            .panel_app
            .headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        git(&work, &["remote", "rename", "origin", "backup"]);
        send(Command::Refresh);
        frames_until(&mut panel, "replacement", |r| !r.state.snapshot.recovery.is_empty());
        panel.click_by_role("button", "Open work");
        panel.frame(0.0);
        assert!(panel.find_by_role("button", "Confirm").unwrap().disabled);
        // A removal notice must reveal the same picker and target the whole live group.
        panel.click_by_role("button", "Back to repositories");
        panel.frame(0.02);
        panel.update(|s, tx| assert!(open_removed_remote(s, tx, &path, &m::Remote("origin".into()))));
        panel.frame(0.02);
        panel.frame(0.02);
        panel.frame(0.30);
        assert_eq!(panel.state.flash.targets, ["main".to_owned(), "topic".to_owned()].into());
        assert_eq!(panel.state.flash.opacity, 1.0);
        assert_eq!(panel.find_all_by_role("button", "Confirm").len(), 1);
        assert!(panel.find_by_role("button", "Confirm").unwrap().disabled);
        let run = panel.state.flash.run;
        panel.update(|s, tx| assert!(!open_removed_remote(s, tx, &path, &m::Remote("backup".into()))));
        assert_eq!(panel.state.flash.run, run);
        panel.click_by_role("button", "Choose remote");
        frames_until(&mut panel, "picker", |r| r.popup_menu().is_some());
        panel.resolve_popup(Some("backup")).unwrap();
        panel.frame(0.1);
        assert!(
            panel
                .state
                .snapshot
                .routes
                .values()
                .all(|r| r.push.remote.0 == "origin")
        );
        assert!(!panel.find_by_role("button", "Confirm").unwrap().disabled);
        panel.click_by_role("button", "Confirm");
        frames_until(&mut panel, "replaced", |r| r.state.snapshot.recovery.is_empty());
        panel.update(|s, tx| assert!(!open_removed_remote(s, tx, &path, &m::Remote("origin".into()))));
        assert_eq!(panel.state.snapshot.routes.len(), 2);
        assert!(
            panel
                .state
                .snapshot
                .routes
                .values()
                .all(|r| r.pull.remote.0 == "backup" && r.push.remote.0 == "backup")
        );
        send(Command::Stop);
    }

    #[test]
    fn address_review_keeps_the_repository_paused_until_confirmed() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("review-url");
        let work = repository(&dir);
        let (engine, _) = Engine::start(dir.join("configuration.json"), changed);
        let path = m::RepositoryPath(work.display().to_string());
        let setup = engine.preview(path.clone()).unwrap();
        let (reply, result) = mpsc::channel();
        engine.send(Command::AddSelection { setup, page: m::SetupPage::RemotePage { remote: m::Remote("origin".into()) }, reply });
        result.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
        let apps = windows(engine, 2.0);
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        git(&work, &["remote", "set-url", "origin", "https://example.invalid/other.git"]);
        send(Command::Refresh);
        frames_until(&mut panel, "address review", |r| !r.state.snapshot.recovery.is_empty());
        panel.click_by_role("button", "Open work");
        panel.frame(0.0);
        assert!(panel.find_by_role("button", "Sync now").is_err());
        panel.click_by_role("button", "Use new URL");
        frames_until(&mut panel, "approved", |r| r.state.snapshot.recovery.is_empty());
        assert!(panel.find_by_role("button", "Use new URL").is_err());
        send(Command::Stop);
    }

    #[test]
    fn terminal_keeps_the_panel_until_focus_returns() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (engine, _) = Engine::start(temp("terminal-focus").join("configuration.json"), changed);
        let apps = windows(engine, 2.0);
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        panel.frame(0.0);
        panel.window_focus(true);
        PANEL_OPEN.store(true, Ordering::Relaxed);
        // Unregistered path: exercise the real action without launching Terminal on the test desktop.
        panel.update(|s, tx| panel_do(s, PanelAct::OpenTerminal { path: "/unregistered".into() }, tx));
        panel.window_focus(false);
        panel.frame(0.0);
        assert!(PANEL_OPEN.load(Ordering::Relaxed));
        panel.window_focus(true);
        panel.window_focus(false);
        panel.frame(0.0);
        assert!(!PANEL_OPEN.load(Ordering::Relaxed));
        send(Command::Stop);
    }

    #[test]
    fn repository_flow_menu_opens_native_picker_directly() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("direct-picker");
        let work = repository(&dir);
        let (engine, _) = Engine::start(dir.join("configuration.json"), changed);
        let apps = windows(engine, 2.0);
        let mut panel = apps.panel_app.headless_runtime((grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        let mut sheet = apps.add_app.headless_runtime((grid::SHEET_WIDTH, 352.0), Env::new(true, 2.0));
        panel.frame(0.0);
        panel.window_focus(true);
        PANEL_OPEN.store(true, Ordering::Relaxed);
        let highlight = Some(FirstTarget::Branch("notes".to_owned(), "main".to_owned()));
        panel.state.highlight = highlight.clone();
        panel.click_by_role("button", "Add Repository…");
        panel.frame(0.0);
        panel.window_focus(false);
        panel.resolve_file_dialog(None).expect("cancel the first picker");
        panel.frame(0.0);
        panel.window_focus(true);
        assert!(PANEL_OPEN.load(Ordering::Relaxed), "cancel should return to the same panel");
        assert_eq!(panel.state.highlight, highlight);
        sheet.frame(0.0);
        assert!(matches!(sheet.state.add, AddRepository::Choosing));
        panel.click_by_role("button", "Add Repository…");
        panel.frame(0.0);
        panel.resolve_file_dialog(Some(work)).expect("native picker before any sheet");
        frames_until(&mut sheet, "review chosen repository", |rt| { panel.frame(0.0); rt.state.review.is_some() });
        assert!(!sheet.animating(), "folder check should land on the final review immediately");
        assert!(!PANEL_OPEN.load(Ordering::Relaxed));
        assert!(panel.state.highlight.is_none());
        assert!(sheet.state.snapshot.configuration.repositories.0.is_empty());
        send(Command::Stop);
    }

    #[test]
    fn repository_flow_skip_assign_back_and_save() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("multi-remote-review");
        let work = repository(&dir);
        git(&work, &["remote", "add", "backup", "../remote.git"]);
        git(&work, &["branch", "--no-track", "topic"]);
        let (engine, _) = Engine::start(dir.join("config.json"), changed);
        let mut rt = windows(engine, 2.0).add_app.headless_runtime((grid::SHEET_WIDTH, 460.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt.click_by_role("button", "Choose…");
        rt.frame(0.0);
        rt.resolve_file_dialog(Some(work.clone())).unwrap();
        frames_until(&mut rt, "review", |rt| rt.state.review.is_some());
        assert_eq!(rt.state.review.as_ref().unwrap().plan().action, m::SetupButton::CanContinue);
        rt.click_by_role("button", "Skip");
        rt.frame(0.0);
        assert!(rt.find_by_role("button", "Choose remote").unwrap().disabled);
        assert!(!rt.animating(), "Skip should land immediately on assignment");
        rt.click_by_role("checkbox", "topic");
        rt.frame(0.0);
        assert_eq!(rt.state.review.as_ref().unwrap().plan().action, m::SetupButton::CannotContinue);
        rt.click_by_role("button", "Choose remote");
        rt.frame(0.0);
        rt.resolve_popup(Some("backup")).unwrap();
        rt.frame(0.0);
        rt.click_by_role("button", "Continue");
        rt.frame(0.0);
        let groups = rt.state.review.as_ref().unwrap().plan().summary.0;
        assert_eq!(groups[0].remote.0, "backup");
        assert_eq!(groups[1].status, m::GroupStatus::SkippedGroup);
        rt.update(|s, _| s.snapshot.storage_warning = m::StorageWarning::ShowStorageWarning);
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "Add").unwrap().disabled);
        assert!(rt.elements().iter().any(|e| e.text.as_deref()==Some("Dispatch can’t save changes")));
        rt.update(|s, tx| review_do(s, Act::Next, tx));
        assert!(rt.state.review.as_ref().unwrap().saving.is_none());
        rt.update(|s, _| s.snapshot.storage_warning = m::StorageWarning::HideStorageWarning);
        rt.frame(0.02);
        assert!(!rt.find_by_role("button", "Add").unwrap().disabled);
        assert_eq!(rt.state.review.as_ref().unwrap().plan().summary.0, groups);
        rt.click_by_role("button", "Back");
        rt.frame(0.0);
        rt.click_by_role("button", "Continue");
        rt.frame(0.0);
        git(&work, &["remote", "remove", "backup"]);
        rt.click_by_role("button", "Add");
        rt.frame(0.0);
        assert!(rt.state.review.is_some(), "Add must keep the submitted draft until success");
        frames_until(&mut rt, "inline refusal", |rt| rt.state.review.as_ref().unwrap().failure.is_some());
        assert_eq!(rt.state.review.as_ref().unwrap().failure,
            Some(dispatch_agent::engine::SetupFailure::Removed(m::Remote("backup".into()))));

        assert!(rt.state.snapshot.configuration.repositories.0.is_empty());
        assert_eq!(rt.state.review.as_ref().unwrap().plan().summary.0, groups);
        git(&work, &["remote", "add", "backup", "../remote.git"]);
        rt.click_by_role("button", "Add");
        frames_until(&mut rt, "tracked topic", |rt| !rt.state.snapshot.configuration.repositories.0.is_empty());
        let repo = &rt.state.snapshot.configuration.repositories.0[0];
        assert_eq!(repo.branches.0[0].decision, m::BranchDecision::LeftAlone);
        assert_eq!(rt.state.snapshot.destinations[&(repo.repository.path.clone(), m::Branch("topic".into()))].0, "backup");
        send(Command::Stop);
    }

    #[test]
    fn standalone_sheet_grows_and_shrinks_for_long_reviews() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (engine, _) = Engine::start(temp("long-review").join("configuration.json"), changed);
        let mut rt = windows(engine, 2.0).add_app.headless_runtime((grid::SHEET_WIDTH, 352.0), Env::new(false, 2.0));
        rt.state.source = AddSource::Onboarding;
        rt.state.review = Some(crate::review_examples::example("long"));
        rt.frame(0.0);
        rt.frame(0.0);
        let height = rt.state.height;
        assert!(height >= 616.0);
        rt.set_viewport((grid::SHEET_WIDTH, height), 2.0);
        rt.frame(0.0);
        rt.click_by_role("button", "Continue");
        rt.frame(0.0);
        rt.frame(0.0);
        assert_eq!(rt.state.review.as_ref().unwrap().index, 1);
        assert!(rt.state.height > 0.0 && rt.state.height < height);
        send(Command::Stop);
    }

    #[test]
    fn repository_flow_filtered_rows_stay_in_place_until_query_changes() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("filter-review");
        let work = repository(&dir);
        for i in 0..9 {
            git(&work, &["branch", "--track", &format!("topic-{i}"), "origin/main"]);
        }
        let (engine, _) = Engine::start(dir.join("config.json"), changed);
        let mut rt = windows(engine, 2.0).add_app.headless_runtime((grid::SHEET_WIDTH, 460.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt.click_by_role("button", "Choose…");
        rt.frame(0.0);
        rt.resolve_file_dialog(Some(work)).unwrap();
        frames_until(&mut rt, "review", |rt| rt.state.review.is_some());
        rt.state.review.as_mut().unwrap().query.text = "TOPIC-2".into();
        rt.frame(0.0);
        let names = |r: &Review| r.shown(&r.plan()).into_iter().map(|i| r.plan().visible.0[i].branch.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(rt.state.review.as_ref().unwrap()), ["main", "topic-2"]);
        rt.click_by_role("checkbox", "main");
        rt.frame(0.0);
        assert_eq!(names(rt.state.review.as_ref().unwrap()), ["main", "topic-2"]);
        rt.state.review.as_mut().unwrap().query.text = "topic-3".into();
        rt.frame(0.0);
        assert_eq!(names(rt.state.review.as_ref().unwrap()), ["topic-3"]);
        send(Command::Stop);
    }

    #[test]
    fn repository_flow_onboarding_retries_an_invalid_folder_and_finishes() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("first-repo");
        let work = repository(&dir);
        let (engine, _) = Engine::start(temp("first-repo-store").join("configuration.json"), changed);
        let apps = windows(engine, 2.0);
        let mut rt = apps.onboarding_app.headless_runtime(grid::ONBOARDING_SIZE, Env::new(false, 2.0));
        let mut sheet = apps.add_app.headless_runtime((grid::SHEET_WIDTH, 352.0), Env::new(false, 2.0));
        rt.frame(0.0);
        sheet.frame(0.0);
        rt.click_by_role("button", "Continue");
        wait_for_step(&mut rt, m::OnboardingStep::NotificationsStep, "Not Now");
        rt.click_by_role("button", "Not Now");
        wait_for_step(&mut rt, m::OnboardingStep::LoginStep, "Skip");
        rt.click_by_role("button", "Skip");
        wait_for_step(&mut rt, m::OnboardingStep::RepositoryStep, "Back");
        rt.click_by_role("button", "Back");
        wait_for_step(&mut rt, m::OnboardingStep::LoginStep, "Skip");
        rt.click_by_role("button", "Skip");
        wait_for_step(&mut rt, m::OnboardingStep::RepositoryStep, "Add Repository");
        rt.click_by_role("button", "Add Repository");
        rt.frame(0.0);
        rt.resolve_file_dialog(None).expect("dismiss the native picker");
        rt.frame(0.0);
        assert!(matches!(sheet.state.add, AddRepository::Choosing));
        rt.click_by_role("button", "Add Repository");
        rt.frame(0.0);
        rt.resolve_file_dialog(Some(dir)).expect("first folder dialog");
        frames_until(&mut sheet, "invalid folder in the standalone sheet", |sheet| {
            rt.frame(0.0);
            sheet.find_by_role("button", "Choose…").is_ok()
                && matches!(sheet.state.add, AddRepository::Checked { check: v::RepositoryCheck::Problem { problem: v::RepositoryProblem::NotARepository }, .. })
        });
        assert!(rt.state.snapshot.configuration.repositories.0.is_empty());
        sheet.click_by_role("button", "Choose…");
        sheet.frame(0.0);
        sheet.resolve_file_dialog(Some(work.clone())).expect("retry folder dialog");
        frames_until(&mut sheet, "valid folder", |sheet| sheet.state.review.is_some());
        sheet.click_by_role("button", "Cancel");
        sheet.frame(0.0);
        wait_for_step(&mut rt, m::OnboardingStep::RepositoryStep, "Add Repository");
        rt.click_by_role("button", "Add Repository");
        rt.frame(0.0);
        rt.resolve_file_dialog(Some(work.clone())).expect("choose again");
        frames_until(&mut sheet, "review again", |sheet| { rt.frame(0.0); sheet.state.review.is_some() });
        sheet.click_by_role("checkbox", "main");
        sheet.frame(0.0);
        sheet.click_by_role("checkbox", "main");
        sheet.frame(0.0);
        sheet.click_by_role("button", "Add");
        frames_until(&mut rt, "completed onboarding", |rt| step(rt) == m::Onboarding::Onboarded);
        let saved = &rt.state.snapshot.configuration.repositories.0;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].repository.path.0, work.to_string_lossy());
        assert_eq!(saved[0].repository.remote.0, "origin");
        send(Command::Stop);
    }

    #[test]
    fn repository_flow_standalone_rejects_a_duplicate_then_appends() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("second-repo");
        let first = repository(&dir);
        let second = repository(&temp("another-repo"));
        let engine = tracking(dir.join("configuration.json"), &first);
        let mut rt = windows(engine, 2.0).add_app.headless_runtime((grid::SHEET_WIDTH, 300.0), Env::new(false, 2.0));
        frames_until(&mut rt, "first repository published", |rt| {
            rt.state.snapshot.configuration.repositories.0.iter().any(|t| t.repository.path.0 == first.to_string_lossy())
        });
        rt.click_by_role("button", "Choose…");
        rt.frame(1.0 / 60.0);
        rt.resolve_file_dialog(Some(first.clone())).expect("duplicate folder dialog");
        frames_until(&mut rt, "duplicate refusal", |rt| {
            matches!(&rt.state.add, AddRepository::Checked {
                check: v::RepositoryCheck::Problem { problem: v::RepositoryProblem::AlreadyTracked }, ..
            })
        });
        assert_eq!(rt.state.snapshot.configuration.repositories.0.len(), 1);
        rt.click_by_role("button", "Choose…");
        rt.frame(0.0);
        rt.resolve_file_dialog(Some(second.clone())).expect("new folder dialog");
        frames_until(&mut rt, "second check", |rt| {
            matches!(&rt.state.add, AddRepository::Checked { check: v::RepositoryCheck::Ready { .. }, .. })
        });
        rt.frame(0.0);
        rt.set_viewport((grid::SHEET_WIDTH, rt.state.height), 2.0);
        rt.frame(0.0);
        rt.click_by_role("button", "Add");
        frames_until(&mut rt, "second addition", |rt| rt.state.snapshot.configuration.repositories.0.len() == 2);
        let saved = &rt.state.snapshot.configuration;
        assert_eq!(saved.onboarding, m::Onboarding::Onboarded);
        assert_eq!(saved.repositories.0[0].repository.path.0, first.to_string_lossy());
        assert_eq!(saved.repositories.0[1].repository.path.0, second.to_string_lossy());
        send(Command::Stop);
    }

    #[test]
    fn the_add_sheet_checks_the_folder_then_adds_it() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("add");
        let work = repository(&dir);
        let (engine, _) = Engine::start(dir.join("configuration.json"), changed);
        let mut rt = windows(engine, 2.0).add_app.headless_runtime((grid::SHEET_WIDTH, 300.0), Env::new(false, 2.0));
        rt.frame(0.0);
        rt.click_by_role("button", "Choose…");
        rt.frame(1.0 / 60.0);
        rt.resolve_file_dialog(Some(work.clone())).expect("the folder dialog is open");
        frames_until(&mut rt, "the check", |rt| {
            matches!(&rt.state.add, AddRepository::Checked { check: v::RepositoryCheck::Ready { .. }, .. })
        });
        let AddRepository::Checked { remote, check: v::RepositoryCheck::Ready { branch, .. }, .. } = &rt.state.add else {
            unreachable!()
        };
        assert_eq!((remote.as_str(), branch.as_str()), ("origin", "main"));
        rt.frame(0.0);
        rt.set_viewport((grid::SHEET_WIDTH, rt.state.height), 2.0);
        rt.frame(0.0);
        rt.click_by_role("button", "Add");
        let path = work.to_string_lossy().into_owned();
        frames_until(&mut rt, "the repository to be added", |rt| {
            rt.state.snapshot.configuration.repositories.0.iter().any(|t| t.repository.path.0 == path)
        });
        send(Command::Stop);
    }
}

#[test]
fn storage_follows_the_compiled_identity() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let expected = if cfg!(feature = "production") {
        "Library/Application Support/Dispatch/configuration.json"
    } else {
        "Library/Application Support/Dispatch Dev/configuration.json"
    };
    assert_eq!(store_path(), home.join(expected));
}
