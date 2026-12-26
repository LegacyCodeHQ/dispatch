//! Which reference image each gallery scene is checked against, and how.
//!
//! References are the images in `design/reference` at 2×. A panel reference is the whole
//! stage (desktop strip, menu bar, panel), which the gallery renders too. A window reference
//! has the window in a transparent field its shadow falls on; the check crops the window's
//! rectangle out of it (see [`Frame::Window`]).

/// How a scene is framed against its reference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Frame {
    /// The panel on its desktop strip, rendered at exactly the reference's size.
    Stage,
    /// A window of this size in points, drawn at the canvas origin. In the reference it is
    /// centred horizontally and `WINDOW_TOP` points from the top (its shadow, y 24 blur 60,
    /// reaches 66 points above it and 114 below).
    Window { width: f32, height: f32 },
}

/// Where a window sits in its reference, in points from the top.
pub const WINDOW_TOP: f32 = 66.0;

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    /// The reference PNG, relative to `design/reference`.
    pub reference: &'static str,
    /// The gallery scene that renders it.
    pub scene: &'static str,
    pub dark: bool,
    pub frame: Frame,
}

/// Every screen reference: (reference file stem, scene, dark, frame).
pub const SCREENS: &[(&str, &str, bool, Frame)] = &[
    ("prefs-repository", "prefs-repository", true, Frame::Stage),
    ("prefs-syncing", "prefs-syncing", true, Frame::Stage),
    ("prefs-paused", "prefs-paused", true, Frame::Stage),
    ("prefs-missing", "prefs-missing", true, Frame::Stage),
    ("prefs-local", "prefs-local", true, Frame::Stage),
    ("prefs-remote", "prefs-remote", true, Frame::Stage),
    ("prefs-overflow", "prefs-overflow", true, Frame::Stage),
    ("prefs-untracked", "prefs-untracked", true, Frame::Stage),
    ("prefs-push", "prefs-push", true, Frame::Stage),
    ("prefs-pull", "prefs-pull", true, Frame::Stage),
    ("prefs-split", "prefs-split", true, Frame::Stage),
    ("prefs-general", "prefs-general", true, Frame::Stage),
    ("prefs-notifications", "prefs-notifications", true, Frame::Stage),
    ("prefs-about", "prefs-about", true, Frame::Stage),
    ("prefs-asking", "prefs-asking", true, Frame::Stage),
    ("prefs-enabled", "prefs-enabled", true, Frame::Stage),
    ("prefs-denied", "prefs-denied", true, Frame::Stage),
    ("prefs-approval", "prefs-approval", true, Frame::Stage),
    ("prefs-off", "prefs-off", true, Frame::Stage),
    ("prefs-storage", "prefs-storage", true, Frame::Stage),
    ("prefs-empty", "prefs-empty", true, Frame::Stage),
    ("prefs-one", "prefs-one", true, Frame::Stage),
    ("prefs-many", "prefs-many", true, Frame::Stage),
    ("home-no-remotes-home", "home-no-remotes-home", true, Frame::Stage),
    ("home-no-remotes-details", "home-no-remotes-details", true, Frame::Stage),
    ("home-notice-allow", "home-notice-allow", true, Frame::Stage),
    ("home-notice-denied", "home-notice-denied", true, Frame::Stage),
    ("home-notice-empty-allow", "home-notice-empty-allow", true, Frame::Stage),
    ("home-notice-empty-denied", "home-notice-empty-denied", true, Frame::Stage),
    ("home-offline-notice", "home-offline-notice", true, Frame::Stage),
    ("home-offline-storage", "home-offline-storage", true, Frame::Stage),
    ("home-empty-storage", "home-empty-storage", true, Frame::Stage),
    ("toast-stopped", "toast-stopped", true, Frame::Stage),
    ("toast-warning", "toast-warning", true, Frame::Stage),
    ("toast-error", "toast-error", true, Frame::Stage),
    ("home-overflow-details", "home-overflow-details", true, Frame::Stage),
    ("home-calm-home", "home-calm-home", true, Frame::Stage),
    ("home-calm-details", "home-calm-details", true, Frame::Stage),
    ("home-paused-details", "home-paused-details", true, Frame::Stage),
    ("home-row-active", "home-row-active", true, Frame::Stage),
    ("home-branch-pending", "home-branch-pending", true, Frame::Stage),
    ("home-branch-diverged", "home-branch-diverged", true, Frame::Stage),
    ("home-index-locked", "home-index-locked", true, Frame::Stage),
    ("home-row-pending", "home-row-pending", true, Frame::Stage),
    ("home-row-paused", "home-row-paused", true, Frame::Stage),
    ("home-row-untracked", "home-row-untracked", true, Frame::Stage),
    ("home-empty", "home-empty", true, Frame::Stage),
    ("home-offline-home", "home-offline-home", true, Frame::Stage),
    ("home-offline-details", "home-offline-details", true, Frame::Stage),
    ("home-syncing-home", "home-syncing-home", true, Frame::Stage),
    ("home-syncing-details", "home-syncing-details", true, Frame::Stage),
    ("home-new-home", "home-new-home", true, Frame::Stage),
    ("home-new-details", "home-new-details", true, Frame::Stage),
    ("home-mixed-home", "home-mixed-home", true, Frame::Stage),
    ("remote-pull-offer-details", "remote-pull-offer-details", true, Frame::Stage),
    ("remote-pull-terminal-details", "remote-pull-terminal-details", true, Frame::Stage),
    ("remote-pull-failed-details", "remote-pull-failed-details", true, Frame::Stage),
    ("remote-pull-active-details", "remote-pull-active-details", true, Frame::Stage),
    ("remote-pull-cancel-details", "remote-pull-cancel-details", true, Frame::Stage),
    ("remote-pull-finish-details", "remote-pull-finish-details", true, Frame::Stage),
    ("remote-pull-done-details", "remote-pull-done-details", true, Frame::Stage),
    ("remote-push-offer-details", "remote-push-offer-details", true, Frame::Stage),
    ("remote-push-terminal-details", "remote-push-terminal-details", true, Frame::Stage),
    ("remote-push-failed-details", "remote-push-failed-details", true, Frame::Stage),
    ("remote-push-active-details", "remote-push-active-details", true, Frame::Stage),
    ("remote-push-cancel-details", "remote-push-cancel-details", true, Frame::Stage),
    ("remote-push-finish-details", "remote-push-finish-details", true, Frame::Stage),
    ("remote-push-done-details", "remote-push-done-details", true, Frame::Stage),
    ("remote-push-offline-details", "remote-push-offline-details", true, Frame::Stage),
    ("remote-recovery-url-details", "remote-recovery-url-details", true, Frame::Stage),
    ("remote-recovery-empty-details", "remote-recovery-empty-details", true, Frame::Stage),
    ("remote-recovery-choose-details", "remote-recovery-choose-details", true, Frame::Stage),
    ("remote-recovery-confirm-details", "remote-recovery-confirm-details", true, Frame::Stage),
    ("remote-missing-readonly-details", "remote-missing-readonly-details", true, Frame::Stage),
    ("remote-missing-writable-details", "remote-missing-writable-details", true, Frame::Stage),
    ("remote-missing-confirm-details", "remote-missing-confirm-details", true, Frame::Stage),
    ("remote-missing-active-details", "remote-missing-active-details", true, Frame::Stage),
    ("remote-missing-cancel-details", "remote-missing-cancel-details", true, Frame::Stage),
    ("remote-missing-finish-details", "remote-missing-finish-details", true, Frame::Stage),
    ("remote-missing-offline-details", "remote-missing-offline-details", true, Frame::Stage),
    ("remote-missing-done-details", "remote-missing-done-details", true, Frame::Stage),
    ("remote-missing-failed-details", "remote-missing-failed-details", true, Frame::Stage),
    ("remote-auth-required-details", "remote-auth-required-details", true, Frame::Stage),
    ("remote-auth-waiting-details", "remote-auth-waiting-details", true, Frame::Stage),
    ("remote-auth-restored-details", "remote-auth-restored-details", true, Frame::Stage),
    ("remote-auth-completed-details", "remote-auth-completed-details", true, Frame::Stage),
    ("remote-auth-terminal-details", "remote-auth-terminal-details", true, Frame::Stage),
    ("remote-auth-checking-details", "remote-auth-checking-details", true, Frame::Stage),
    ("remote-auth-verified-details", "remote-auth-verified-details", true, Frame::Stage),
    ("remote-auth-unavailable-details", "remote-auth-unavailable-details", true, Frame::Stage),
    ("remote-auth-cancelled-details", "remote-auth-cancelled-details", true, Frame::Stage),
    ("remote-auth-failed-details", "remote-auth-failed-details", true, Frame::Stage),
    ("remote-access-expired-details", "remote-access-expired-details", true, Frame::Stage),
    ("remote-access-shared-details", "remote-access-shared-details", true, Frame::Stage),
    ("remote-access-shared-home", "remote-access-shared-home", true, Frame::Stage),
    ("remote-access-denied-details", "remote-access-denied-details", true, Frame::Stage),
    ("remote-access-denied-home", "remote-access-denied-home", true, Frame::Stage),
    ("remote-warning-home", "remote-warning-home", true, Frame::Stage),
    ("remote-warning-details", "remote-warning-details", true, Frame::Stage),
    ("remote-conflict-home", "remote-conflict-home", true, Frame::Stage),
    ("remote-conflict-details", "remote-conflict-details", true, Frame::Stage),
    ("inbox-one", "inbox-one", true, Frame::Stage),
    ("inbox-undo", "inbox-undo", true, Frame::Stage),
    ("inbox-expired", "inbox-expired", true, Frame::Stage),
    ("inbox-three", "inbox-three", true, Frame::Stage),
    ("inbox-ignored", "inbox-ignored", true, Frame::Stage),
    ("inbox-twice", "inbox-twice", true, Frame::Stage),
    ("inbox-elapsed", "inbox-elapsed", true, Frame::Stage),
    ("inbox-selected", "inbox-selected", true, Frame::Stage),
    ("inbox-removed", "inbox-removed", true, Frame::Stage),
    ("inbox-pending", "inbox-pending", true, Frame::Stage),
    ("inbox-deleted", "inbox-deleted", true, Frame::Stage),
    ("inbox-dismissed", "inbox-dismissed", true, Frame::Stage),
    ("inbox-retry-before", "inbox-retry-before", true, Frame::Stage),
    ("inbox-failed", "inbox-failed", true, Frame::Stage),
    ("inbox-storage-list", "inbox-storage-list", true, Frame::Stage),
    ("inbox-storage-details", "inbox-storage-details", true, Frame::Stage),
    ("inbox-recovered", "inbox-recovered", true, Frame::Stage),
    ("inbox-recovered-list", "inbox-recovered-list", true, Frame::Stage),
    ("inbox-confirm", "inbox-confirm", true, Frame::Stage),
    ("inbox-syncing", "inbox-syncing", true, Frame::Stage),
    ("inbox-syncing-list", "inbox-syncing-list", true, Frame::Stage),
    ("inbox-two-list", "inbox-two-list", true, Frame::Stage),
    ("inbox-two", "inbox-two", true, Frame::Stage),
    ("inbox-left", "inbox-left", true, Frame::Stage),
    ("inbox-left-list", "inbox-left-list", true, Frame::Stage),
    ("landing-rejected", "landing-rejected", true, Frame::Stage),
    ("landing-recovered", "landing-recovered", true, Frame::Stage),
    ("landing-unreachable", "landing-unreachable", true, Frame::Stage),
    ("landing-blocked", "landing-blocked", true, Frame::Stage),
    ("landing-diverged", "landing-diverged", true, Frame::Stage),
    ("landing-found", "landing-found", true, Frame::Stage),
    ("landing-found-many", "landing-found-many", true, Frame::Stage),
    ("landing-found-list", "landing-found-list", true, Frame::Stage),
    ("landing-synced-list", "landing-synced-list", true, Frame::Stage),
    ("landing-synced", "landing-synced", true, Frame::Stage),
    ("landing-current", "landing-current", true, Frame::Stage),
    ("landing-repeated", "landing-repeated", true, Frame::Stage),
    ("landing-before", "landing-before", true, Frame::Stage),
    ("landing-back", "landing-back", true, Frame::Stage),
    ("landing-switch", "landing-switch", true, Frame::Stage),
    ("landing-overflow", "landing-overflow", true, Frame::Stage),
    ("landing-open", "landing-open", true, Frame::Stage),
    ("sheet-blocked", "sheet-blocked", true, Frame::Window { width: 440.0, height: 396.0 }),
    ("sheet-restored", "sheet-restored", true, Frame::Window { width: 440.0, height: 320.0 }),
    ("stop-before", "stop-before", true, Frame::Stage),
    ("stop-undo", "stop-undo", true, Frame::Stage),
    ("stop-untracked", "stop-untracked", true, Frame::Stage),
    ("stop-readonly", "stop-readonly", true, Frame::Stage),
    ("scroll-middle", "scroll-middle", true, Frame::Stage),
    ("scroll-before", "scroll-before", true, Frame::Stage),
    ("scroll-multiple", "scroll-multiple", true, Frame::Stage),
    ("scroll-first", "scroll-first", true, Frame::Stage),
    ("scroll-returned", "scroll-returned", true, Frame::Stage),
    ("scroll-last", "scroll-last", true, Frame::Stage),
    ("scroll-back", "scroll-back", true, Frame::Stage),
    ("scroll-branch", "scroll-branch", true, Frame::Stage),
    ("scroll-removed", "scroll-removed", true, Frame::Stage),
    ("names-repos", "names-repos", true, Frame::Stage),
    ("names-branches", "names-branches", true, Frame::Stage),
    ("names-routes", "names-routes", true, Frame::Stage),
    ("flash-peak", "flash-peak", true, Frame::Stage),
    ("flash-fade", "flash-fade", true, Frame::Stage),
    ("flash-resting", "flash-resting", true, Frame::Stage),
    ("inbox-before", "inbox-before", true, Frame::Stage),
    ("inbox-picking", "inbox-picking", true, Frame::Stage),
    ("inbox-chosen", "inbox-chosen", true, Frame::Stage),
    ("setup-welcome", "setup-welcome", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-prompt", "setup-prompt", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-login", "setup-login", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-first", "setup-first", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-waiting", "setup-waiting", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-allowed", "setup-allowed", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-denied", "setup-denied", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-off", "setup-off", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("setup-approval", "setup-approval", true, Frame::Window { width: 560.0, height: 440.0 }),
    ("flow-removed", "flow-removed", true, Frame::Window { width: 440.0, height: 558.0 }),
    ("branch-checking", "branch-checking", true, Frame::Window { width: 440.0, height: 268.0 }),
    ("branch-not-git", "branch-not-git", true, Frame::Window { width: 440.0, height: 266.0 }),
    ("branch-detached", "branch-detached", true, Frame::Window { width: 440.0, height: 282.0 }),
    ("branch-no-remote", "branch-no-remote", true, Frame::Window { width: 440.0, height: 266.0 }),
    ("branch-tracked", "branch-tracked", true, Frame::Window { width: 440.0, height: 282.0 }),
    ("flow-first", "flow-first", true, Frame::Window { width: 440.0, height: 352.0 }),
    ("flow-second", "flow-second", true, Frame::Window { width: 440.0, height: 352.0 }),
    ("flow-summary-one", "flow-summary-one", true, Frame::Window { width: 440.0, height: 354.0 }),
    ("flow-paired", "flow-paired", true, Frame::Window { width: 440.0, height: 376.0 }),
    ("flow-sole", "flow-sole", true, Frame::Window { width: 440.0, height: 302.0 }),
    ("flow-origin", "flow-origin", true, Frame::Window { width: 440.0, height: 352.0 }),
    ("flow-backup", "flow-backup", true, Frame::Window { width: 440.0, height: 352.0 }),
    ("flow-assign", "flow-assign", true, Frame::Window { width: 440.0, height: 306.0 }),
    ("flow-summary-two", "flow-summary-two", true, Frame::Window { width: 440.0, height: 398.0 }),
    ("flow-summary-empty", "flow-summary-empty", true, Frame::Window { width: 440.0, height: 386.0 }),
    ("flow-summary-four", "flow-summary-four", true, Frame::Window { width: 440.0, height: 458.0 }),
    ("flow-summary-none", "flow-summary-none", true, Frame::Window { width: 440.0, height: 338.0 }),
    ("flow-routes", "flow-routes", true, Frame::Window { width: 440.0, height: 448.0 }),
    ("flow-summary-routes", "flow-summary-routes", true, Frame::Window { width: 440.0, height: 474.0 }),
    ("flow-long", "flow-long", true, Frame::Window { width: 440.0, height: 616.0 }),
    ("flow-matches", "flow-matches", true, Frame::Window { width: 440.0, height: 616.0 }),
    ("flow-retained", "flow-retained", true, Frame::Window { width: 440.0, height: 616.0 }),
    ("flow-changed", "flow-changed", true, Frame::Window { width: 440.0, height: 616.0 }),
    ("flow-none", "flow-none", true, Frame::Window { width: 440.0, height: 616.0 }),
    ("flow-pending", "flow-pending", true, Frame::Window { width: 440.0, height: 306.0 }),
    ("branch-review", "branch-review", true, Frame::Window { width: 440.0, height: 352.0 }),
];

pub fn shots() -> Vec<Shot> {
    let mut all = Vec::new();
    for (stem, scene, dark, frame) in SCREENS {
        all.push(Shot { reference: leak(format!("screens/{stem}.png")), scene: leak(format!("s-{scene}")), dark: *dark, frame: *frame });
    }
    all
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn catalog_matches_reference_images() {
    use std::collections::BTreeSet;
    use std::path::Path;

    fn collect(dir: &Path, images: &mut BTreeSet<std::path::PathBuf>) {
        for entry in dir.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, images);
            } else if path.extension().is_some_and(|ext| ext == "png") {
                images.insert(path);
            }
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/reference");
    let mut images = BTreeSet::new();
    collect(&root, &mut images);
    let mut missing = Vec::new();
    for shot in shots() {
        if !images.remove(&root.join(shot.reference)) {
            missing.push(shot.reference);
        }
    }
    assert!(missing.is_empty(), "Missing or duplicate references: {missing:?}");
    assert!(images.is_empty(), "Unregistered references: {images:?}");
}
