//! Every component and screen as a named headless scene, for snapshots and the snapshot check.
//!
//! `dispatch --list-scenes` lists them; `dispatch --snap out.png --scene s-home-calm-home
//! --size 497x505 --theme dark` renders one. Component scenes are `c-…`, screens `s-…`.

use rune::{AppSpec, Color, Cx, El, col, el, icon, row, text};

use crate::components::*;
use crate::fixtures;
use crate::icons;
use crate::screens::{self, Chrome, inert};
use crate::theme::{Theme, ty};
use crate::view_model::{OnboardingStep, OnboardingWindow, RepositoryCheck, RowCopy, Tone};

/// The scene being shown.
pub struct Gallery {
    pub scene: &'static str,
}

macro_rules! scenes {
    ($($name:literal),* $(,)?) => {
        &[$(($name, |g: &mut Gallery| g.scene = $name)),*]
    };
}

/// A scene: its name and how it sets the gallery's state.
pub type Scene = (&'static str, fn(&mut Gallery));

/// Every scene, by name.
pub const SCENES: &[Scene] = scenes![
    "c-tonemark-needs-you",
    "c-tonemark-waiting",
    "c-tonemark-calm",
    "c-statuspill-needs-you",
    "c-statuspill-waiting",
    "c-statuspill-calm",
    "c-button-primary-regular",
    "c-button-secondary-regular",
    "c-button-primary-small",
    "c-button-secondary-small",
    "c-button-quiet-regular",
    "c-switch-on",
    "c-switch-off",
    "c-segmented",
    "c-popup",
    "c-sectionlabel",
    "c-notice",
    "c-branchrow-needs-you",
    "c-branchrow-waiting",
    "c-branchrow-calm",
    "c-branchrow-highlighted",
    "c-panelheader",
    "c-newbranchrow",
    "c-track-empty",
    "c-track-selected",
    "c-menuitem",
    "c-builtwithbuttermilk",
    "s-home-no-remotes-home",
    "s-home-no-remotes-details",
    "s-home-notice-allow",
    "s-home-notice-denied",
    "s-home-notice-empty-allow",
    "s-home-notice-empty-denied",
    "s-home-offline-notice",
    "s-home-offline-storage",
    "s-home-empty-storage",
    "s-toast-stopped",
    "s-toast-warning",
    "s-toast-error",
    "s-home-overflow-details",
    "s-update-ready",
    "s-update-waiting",
    "s-update-failed",
    "s-update-installing",
    "s-home-calm-home",
    "s-home-calm-details",
    "s-home-paused-details",
    "s-home-row-active",
    "s-home-branch-pending",
    "s-home-branch-diverged",
    "s-home-index-locked",
    "s-home-row-pending",
    "s-home-row-paused",
    "s-home-row-untracked",
    "s-home-empty",
    "s-home-offline-home",
    "s-home-offline-details",
    "s-home-syncing-home",
    "s-home-syncing-details",
    "s-home-new-home",
    "s-home-new-details",
    "s-home-mixed-home",
    "s-remote-pull-offer-details",
    "s-remote-pull-terminal-details",
    "s-remote-pull-failed-details",
    "s-remote-pull-active-details",
    "s-remote-pull-cancel-details",
    "s-remote-pull-finish-details",
    "s-remote-pull-done-details",
    "s-remote-push-offer-details",
    "s-remote-push-terminal-details",
    "s-remote-push-failed-details",
    "s-remote-push-active-details",
    "s-remote-push-cancel-details",
    "s-remote-push-finish-details",
    "s-remote-push-done-details",
    "s-remote-push-offline-details",
    "s-remote-recovery-url-details",
    "s-remote-recovery-empty-details",
    "s-remote-recovery-choose-details",
    "s-remote-recovery-confirm-details",
    "s-remote-missing-readonly-details",
    "s-remote-missing-writable-details",
    "s-remote-missing-confirm-details",
    "s-remote-missing-active-details",
    "s-remote-missing-cancel-details",
    "s-remote-missing-finish-details",
    "s-remote-missing-offline-details",
    "s-remote-missing-done-details",
    "s-remote-missing-failed-details",
    "s-remote-auth-required-details",
    "s-remote-auth-waiting-details",
    "s-remote-auth-restored-details",
    "s-remote-auth-completed-details",
    "s-remote-auth-terminal-details",
    "s-remote-auth-checking-details",
    "s-remote-auth-verified-details",
    "s-remote-auth-unavailable-details",
    "s-remote-auth-cancelled-details",
    "s-remote-auth-failed-details",
    "s-remote-access-expired-details",
    "s-remote-access-shared-details",
    "s-remote-access-shared-home",
    "s-remote-access-denied-details",
    "s-remote-access-denied-home",
    "s-remote-warning-home",
    "s-remote-warning-details",
    "s-remote-conflict-home",
    "s-remote-conflict-details",
    "s-panel-needs-you",
    "s-panel-calm",
    "s-panel-no-repositories",
    "s-panel-remote-gone",
    "s-prefs-general",
    "s-prefs-notifications",
    "s-prefs-about",
    "s-prefs-about-checking",
    "s-prefs-about-current",
    "s-prefs-about-downloading",
    "s-prefs-about-ready",
    "s-prefs-about-check-error",
    "s-prefs-about-download-error",
    "s-prefs-about-install-error",

    "s-prefs-asking",
    "s-prefs-enabled",
    "s-prefs-denied",
    "s-prefs-approval",
    "s-prefs-off",
    "s-prefs-storage",
    "s-prefs-empty",
    "s-prefs-one",
    "s-prefs-many",
    "s-prefs-repository",
    "s-prefs-syncing",
    "s-prefs-paused",
    "s-prefs-missing",
    "s-prefs-local",
    "s-prefs-remote",
    "s-prefs-ignored",
    "s-prefs-collapsed",
    "s-prefs-overflow",
    "s-prefs-untracked",
    "s-prefs-push",
    "s-prefs-pull",
    "s-prefs-split",
    "s-settings-general",
    "s-settings-repository",
    "s-inbox-one",
    "s-inbox-undo",
    "s-inbox-expired",
    "s-inbox-three",
    "s-inbox-ignored",
    "s-inbox-twice",
    "s-inbox-elapsed",
    "s-inbox-selected",
    "s-inbox-removed",
    "s-inbox-pending",
    "s-inbox-deleted",
    "s-inbox-dismissed",
    "s-inbox-retry-before",
    "s-inbox-failed",
    "s-inbox-storage-list",
    "s-inbox-storage-details",
    "s-inbox-recovered",
    "s-inbox-recovered-list",
    "s-inbox-confirm",
    "s-inbox-syncing",
    "s-inbox-syncing-list",
    "s-inbox-two-list",
    "s-inbox-two",
    "s-inbox-left",
    "s-inbox-left-list",
    "s-landing-rejected",
    "s-landing-recovered",
    "s-landing-unreachable",
    "s-landing-blocked",
    "s-landing-diverged",
    "s-landing-found",
    "s-landing-found-many",
    "s-landing-found-list",
    "s-landing-synced-list",
    "s-landing-synced",
    "s-landing-current",
    "s-landing-repeated",
    "s-landing-before",
    "s-landing-back",
    "s-landing-switch",
    "s-landing-overflow",
    "s-landing-open",
    "s-sheet-blocked",
    "s-sheet-restored",
    "s-stop-before",
    "s-stop-undo",
    "s-stop-untracked",
    "s-stop-readonly",
    "s-scroll-middle",
    "s-scroll-before",
    "s-scroll-multiple",
    "s-scroll-first",
    "s-scroll-returned",
    "s-scroll-last",
    "s-scroll-back",
    "s-scroll-branch",
    "s-scroll-removed",
    "s-names-repos",
    "s-names-branches",
    "s-names-routes",
    "s-flash-peak",
    "s-flash-fade",
    "s-flash-resting",
    "s-inbox-before",
    "s-inbox-picking",
    "s-inbox-chosen",
    "s-setup-welcome",
    "s-setup-prompt",
    "s-setup-login",
    "s-setup-first",
    "s-setup-waiting",
    "s-setup-allowed",
    "s-setup-denied",
    "s-setup-off",
    "s-setup-approval",
    "s-flow-removed",
    "s-onboarding-welcome",
    "s-onboarding-notifications",
    "s-onboarding-start-at-login",
    "s-onboarding-first-repository",
    "s-add-repository-choosing",
    "s-add-repository-checking",
    "s-add-repository-detached-head",
    "s-branch-checking",
    "s-branch-not-git",
    "s-branch-detached",
    "s-branch-no-remote",
    "s-branch-tracked",
    "s-flow-first",
    "s-flow-second",
    "s-flow-summary-one",
    "s-flow-paired",
    "s-flow-sole",
    "s-flow-origin",
    "s-flow-backup",
    "s-flow-assign",
    "s-flow-summary-two",
    "s-flow-summary-empty",
    "s-flow-summary-four",
    "s-flow-summary-none",
    "s-flow-routes",
    "s-flow-summary-routes",
    "s-flow-long",
    "s-flow-matches",
    "s-flow-retained",
    "s-flow-changed",
    "s-flow-none",
    "s-flow-pending",
    "s-branch-review",
    "s-branch-long-path",
    "s-add-repository-confirm",
    "s-onboarding-first-repository-empty",
    "s-onboarding-first-repository-checking",
    "s-onboarding-first-repository-problem",
    "app-icon",
];

fn view(g: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let t = Theme::new(cx.system_dark());
    if g.scene == "app-icon" {
        return el().size(1024.0, 1024.0).pixels(&crate::identity::icon_pixels());
    }
    if let Some(name) = g.scene.strip_prefix("c-") {
        el().w_full().h_full().center().fill(t.surface).child(component(&t, name))
    } else if let Some(name) = g.scene.strip_prefix("s-") {
        screen(&t, name)
    } else {
        index(&t)
    }
}

/// With no scene: every component on the surface, to look at.
fn index(t: &Theme) -> El {
    let names: Vec<&str> = SCENES.iter().filter_map(|(n, _)| n.strip_prefix("c-")).collect();
    col()
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(12.0)
        .fill(t.surface)
        .children(names.into_iter().map(|n| {
            row()
                .gap(16.0)
                .items_center()
                .child(text(n.to_owned()).w(180.0).font(ty::MONO_SMALL).color(t.text_3))
                .child(component(t, n))
        }))
}

/// A component with the reference sample content.
pub fn component(t: &Theme, name: &str) -> El {
    use ButtonKind::*;
    use ButtonSize::*;
    let panel = fixtures::panel_needs_you();
    let rows = &panel.menu.rows;
    match name {
        "tonemark-needs-you" => tone_mark(t, Tone::NeedsYou),
        "tonemark-waiting" => tone_mark(t, Tone::Waiting),
        "tonemark-calm" => tone_mark(t, Tone::Calm),
        "statuspill-needs-you" => status_pill(t, "Diverged", Tone::NeedsYou),
        "statuspill-waiting" => status_pill(t, "Retrying", Tone::Waiting),
        "statuspill-calm" => status_pill(t, "Up to date", Tone::Calm),
        "button-primary-regular" => button(t, "Open in Terminal", Primary, Regular),
        "button-secondary-regular" => button(t, "Sync now", Secondary, Regular),
        "button-primary-small" => button(t, "Track", Primary, Small),
        "button-secondary-small" => button(t, "Leave alone", Secondary, Small),
        "button-quiet-regular" => button(t, "Open Settings", Quiet, Regular),
        "switch-on" => switch(t, true),
        "switch-off" => switch(t, false),
        "segmented" => segmented(t, &["Push and pull", "Push only", "Pull only"], 0),
        "popup" => popup(t, "origin"),
        "sectionlabel" => section_label(t, "Repositories"),
        "notice" => el().w(336.0).child(notice(
            t,
            NoticeContent {
                icon: &icons::BELL_OFF,
                icon_color: t.text_2,
                title: "Notifications are off",
                body: "Failures only show here.",
                action: Some("Open Settings"),
            },
        )),
        "branchrow-needs-you" => el().w(336.0).child(branch_row(t, &rows[0], &panel.copy[0], panel.now)),
        "branchrow-waiting" => el().w(336.0).child(branch_row(t, &rows[1], &panel.copy[1], panel.now)),
        "branchrow-calm" => {
            let mut calm = rows[2].clone();
            calm.status = crate::view_model::RepositoryStatus::UpToDate;
            el().w(336.0).child(branch_row(t, &calm, &RowCopy::default(), panel.now))
        }
        // No reference: the row a notification click asked for, highlighted as the design
        // highlights a row that needs you.
        "branchrow-highlighted" => el().w(336.0).child(branch_row_with(
            t,
            &rows[1],
            &panel.copy[1],
            panel.now,
            RowActions { highlight: true, ..RowActions::default() },
        )),
        "panelheader" => panel_header(t, Some(Tone::NeedsYou), "1 branch needs you", "3 repositories · 4 branches tracked"),
        "track-empty" | "track-selected" => {
            let draft = screens::panel::TrackingDraft {state:dispatch::InboxDraft::Picking,lookup_failed:false,
                id: 1, path: "~/code/website".into(), branch: "feature/search".into(),
                remotes: vec!["origin".into(), "backup".into()],
                selected: (name == "track-selected").then(|| "backup".into()),
            };
            el().w(360.0).child(screens::panel::tracking_choice(t, &draft, false, &inert))
        }
        "newbranchrow" => el().w(336.0).child(new_branch_row(t, &panel.menu.new_branches[0])),
        "menuitem" => el().w(348.0).child(menu_item(t, "Add Repository…", "⌘N")),
        "builtwithbuttermilk" => built_with_buttermilk(t),
        _ => line(format!("no component {name}"), ty::BODY).color(t.needs),
    }
}

/// A screen: panels on their desktop strip, windows at the canvas origin.
pub fn screen(t: &Theme, name: &str) -> El {
    use crate::view_model::RepositoryProblem::*;
    let window = |w: El| el().w_full().h_full().child(w);
    match name {
        "update-ready" | "update-waiting" | "update-failed" | "update-installing" => {
            use dispatch::UpdateSurface::*;
            let surface = match name {
                "update-ready" => ReadyNotice,
                "update-waiting" => WaitingNotice,
                "update-failed" => FailureNotice,
                _ => InstallationScreen,
            };
            let p=fixtures::home_panel(if surface==WaitingNotice {"home-syncing-home"} else {"home-calm-home"});
            stage(t,6.0,"Thu 10:47",false,screens::panel::panel_with_update(
                t,&p,&dispatch::PanelPage::PanelList,&inert,Default::default(),(surface,"0.1.2".into())))
        }
        name if name.starts_with("stop-") => {
            use crate::components::{button, ButtonKind, ButtonSize};
            let mut p = fixtures::missing_panel(if name == "stop-readonly" { "remote-missing-readonly-details" } else { "remote-missing-writable-details" });
            let mut rows = screens::panel::PanelRows::default();
            let palette = crate::theme::repository_theme(t);
            let indices = &mut p.repositories[0].remotes[0].1;
            match name {
                "stop-before" => *indices = vec![1],
                "stop-undo" => {
                    indices.clear();
                    rows.stopped.push(("origin".into(), 0, screens::panel::inactive_branch(&palette, "main", true)
                        .child(button(&palette, "Undo", ButtonKind::Quiet, ButtonSize::Small))));
                }
                "stop-untracked" => {
                    indices.clear();
                    rows.untracked.push(screens::panel::inactive_branch(&palette, "main", false)
                        .child(button(&palette, "Track", ButtonKind::Primary, ButtonSize::Small)));
                }
                _ => (),
            }
            let page = dispatch::navigate_panel(dispatch::PanelPage::PanelList,
                dispatch::PanelNavigation::ShowDetails { path: dispatch::RepositoryPath("~/code/notes".into()) });
            stage(t, 6.0, "Thu 10:47", false, screens::panel::repository_panel(t,&p,&page,&inert,rows))
        }
        name if name.starts_with("flash-") => flash_rows(t, name),
        name if name.starts_with("names-") => long_names_sample(t, name),
        name if name.starts_with("scroll-") => long_panel(t, &name[7..]),
        name if name.starts_with("landing-") => landing(t, &name[8..]),
        name if name.starts_with("inbox-") => inbox(t, &name[6..]),
        name if name.starts_with("toast-") => crate::toast::example(name),
        "home-branch-pending" | "home-branch-diverged" => {
            use crate::view_model::{Divergence, Fix, RepositoryStatus};
            let mut p = fixtures::home_panel("home-calm-home");
            let r = &mut p.menu.rows[0];
            r.branch = "main".into();
            if name == "home-branch-diverged" {
                r.status = RepositoryStatus::Diverged;
                r.divergence = Divergence::DivergedBy { ahead: 2, behind: 3 };
                r.fix = Fix::OpenTerminal;
            } else {
                r.status = RepositoryStatus::UpToDate;
                r.fix = Fix::NoFix;
                p.copy[0].pending_badge = Some(dispatch::PendingLabel::ToPush { count: dispatch::CommitCount(2) });
            }
            el().w_full().h_full().fill(rune::Color::srgb(0x17191D))
                .child(screens::panel::branch(&crate::theme::repository_theme(t), &p, 0, "origin", &inert))
        }
        "home-index-locked" => {
            let mut p = fixtures::home_panel("home-calm-home");
            p.menu.rows[0].branch = "main".into();
            p.menu.rows[0].fix = crate::view_model::Fix::OpenTerminal;
            let reason = dispatch::PullPauseReason::IndexLocked;
            crate::from_model::show_pull_pause(&mut p.copy[0], &reason);
            p.copy[0].sync = Some(dispatch::SyncPhase::NeedsAttention { reason });
            el().w_full().h_full().fill(rune::Color::srgb(0x17191D))
                .child(screens::panel::branch(&crate::theme::repository_theme(t), &p, 0, "origin", &inert))
        }
        name if name.starts_with("home-row-") => {
            let mut p = fixtures::home_panel("home-calm-home");
            let repo = &mut p.repositories[0];
            if name == "home-row-pending" {
                repo.path = "~/code/notes".into();
                for copy in &mut p.copy[..2] {
                    copy.pending_badge = Some(dispatch::PendingLabel::ToPush { count: dispatch::CommitCount(1) });
                }
            } else {
                repo.path = "~/code/website".into();
            }
            repo.auto_sync_paused = name == "home-row-paused";
            if name == "home-row-untracked" { repo.remotes.clear(); }
            el().w_full().h_full().fill(rune::Color::srgb(0x17191D)).child(screens::panel::repository(&crate::theme::repository_theme(t), &p, &p.repositories[0], &inert))
        }
        name if name.starts_with("home-") => {
            let p = fixtures::home_panel(name);
            let mut drafts = Vec::new();
            let mut page = dispatch::PanelPage::PanelList;
            if name.ends_with("details") {
                let path = p.repositories[0].path.clone();
                if name == "home-new-details" {
                    drafts.push(screens::panel::TrackingDraft {state:dispatch::InboxDraft::Picking,lookup_failed:false,id:1,path:path.clone(),branch:"hotfix/login".into(),
                        remotes:vec!["origin".into(),"upstream".into()], selected:Some("origin".into())});
                }
                page = dispatch::navigate_panel(page,dispatch::PanelNavigation::ShowDetails {path:dispatch::RepositoryPath(path)});
            }
            // Give pointer replays real press ownership without invoking shell actions.
            let preview = |_| Some(rune::TxHandler::new(|_: &mut Gallery, _: &mut rune::Tx| {}));
            let panel = screens::panel::repository_panel(t,&p,&page,&preview,screens::panel::PanelRows{drafts:&drafts,..Default::default()});
            if name=="home-offline-notice" || name=="home-offline-storage" || name=="home-no-remotes-details" || name=="home-notice-allow" || name=="home-notice-denied"{return el().w_full().h_full().center().child(panel);}
            el().w_full().h_full().items_start().fill(t.surface).pt(36.5).px(48.5)
                .child(crate::theme::elevation::panel(panel))
        }
        name if name.starts_with("remote-") => {
            let p = if name.starts_with("remote-push-") || name.starts_with("remote-pull-"){fixtures::manual_panel(name)}
                else if name.starts_with("remote-recovery-") { fixtures::recovery_panel(name) }
                else if name.starts_with("remote-missing-") { fixtures::missing_panel(name) }
                else if name.starts_with("remote-auth-") { fixtures::auth_panel(name) }
                else if name.starts_with("remote-access-") { fixtures::access_panel(name) }
                else { fixtures::remote_panel(name.contains("conflict")) };
            if matches!(name, "remote-auth-checking-details" | "remote-auth-verified-details" | "remote-auth-unavailable-details") {
                let mut palette = crate::theme::repository_theme(t);
                palette.line = Color::srgb(0x493F4D);
                let repo = &p.repositories[0];
                let banner = match &repo.auth {
                    Some(auth) => screens::panel::recovery_banner(&palette,repo,auth,&inert,false),
                    None => screens::panel::restored_banner(&palette,repo.restored),
                };
                return el().w_full().h_full().fill(palette.surface).child(banner);
            }
            if name=="remote-missing-readonly-details" {
                return screens::panel::readonly_sample(t,&p,&inert);
            }
            let page = if name.ends_with("details") {
                dispatch::navigate_panel(dispatch::PanelPage::PanelList,
                    dispatch::PanelNavigation::ShowDetails { path: dispatch::RepositoryPath("~/code/notes".into()) })
            } else { dispatch::PanelPage::PanelList };
            let panel=screens::panel::repository_panel(t,&p,&page,&inert,Default::default());
            if name=="remote-push-offline-details" {
                el().w_full().h_full().items_start().fill(t.surface).pt(36.5).px(48.5).child(crate::theme::elevation::panel(panel))
            }else{el().w_full().h_full().center().child(panel)}
        }
        "panel-needs-you" => stage(t, 6.0, "Thu 10:47", true, screens::panel::panel(t, &fixtures::panel_needs_you(), &inert)),
        "panel-calm" => stage(t, 0.0, "Thu 10:47", false, screens::panel::panel(t, &fixtures::panel_calm(), &inert)),
        "panel-no-repositories" => {
            stage(t, 0.0, "Thu 10:47", false, screens::panel::panel(t, &fixtures::panel_no_repositories(), &inert))
        }
        "panel-remote-gone" => stage(t, 0.0, "Thu 10:57", true, screens::panel::panel(t, &fixtures::panel_remote_gone(), &inert)),
        scene if scene.starts_with("prefs-") => window(screens::settings::current::example(t, &scene[6..])),
        "settings-general" => window(screens::settings::settings(t, &fixtures::settings_general(), Chrome::Drawn)),
        "settings-repository" => window(screens::settings::settings(t, &fixtures::settings_repository(), Chrome::Drawn)),
        "flow-removed" => {
            let mut r = crate::review_examples::example("summary-routes");
            r.failure = Some(dispatch_agent::engine::SetupFailure::Removed(dispatch::Remote("upstream".into())));
            window(screens::review::view(t, &r, true, |_: &mut Gallery| None, &inert))
        }
        n if n.starts_with("setup-") => {
            let step = match n {
                "setup-welcome" => OnboardingStep::WelcomeStep,
                "setup-login" | "setup-off" | "setup-approval" => OnboardingStep::LoginStep,
                "setup-first" => OnboardingStep::RepositoryStep,
                _ => OnboardingStep::NotificationsStep,
            };
            let mut model = fixtures::onboarding(step);
            model.login_needs_approval = n == "setup-approval";
            model.open_at_login = n == "setup-login";
            let permission = match n {
                "setup-waiting" => None,
                "setup-allowed" => Some(dispatch::Permission::Granted),
                "setup-denied" => Some(dispatch::Permission::Denied),
                _ => Some(dispatch::Permission::NotAsked),
            };
            window(screens::onboarding::current::page(t, &model, Chrome::Drawn, permission, &inert))
        }
        "onboarding-welcome" => window(onboarding(t, OnboardingStep::WelcomeStep)),
        "onboarding-notifications" => window(onboarding(t, OnboardingStep::NotificationsStep)),
        "onboarding-start-at-login" => window(onboarding(t, OnboardingStep::LoginStep)),
        "onboarding-first-repository" => window(onboarding(t, OnboardingStep::RepositoryStep)),
        "add-repository-choosing" => window(sheet(t, fixtures::add_repository_choosing())),
        "add-repository-checking" => window(sheet(t, fixtures::add_repository_checking())),
        "add-repository-detached-head" => window(sheet(t, fixtures::add_repository_detached_head())),
        "branch-checking" => window(screens::review::validation(t, "~/code/notes", None, &inert)),
        "branch-not-git" => window(screens::review::validation(t, "~/code/notes", Some(NotARepository), &inert)),
        "branch-detached" => window(screens::review::validation(t, "~/code/notes", Some(DetachedHead), &inert)),
        "branch-no-remote" => window(screens::review::validation(t, "~/code/notes", Some(NoRemote), &inert)),
        "branch-tracked" => window(screens::review::validation(t, "~/code/notes", Some(AlreadyTracked), &inert)),
        scene if scene.starts_with("flow-") => {
            let review = crate::review_examples::example(&scene[5..]);
            window(screens::review::view(t, &review, true, |_: &mut Gallery| None, &inert))
        }
        "branch-review" | "branch-long-path" | "sheet-blocked" | "sheet-restored" => {
            use dispatch::{Branch, Binding, Endpoint, Inventory, InventoryRow, Remote, RemoteList, RepositoryPath};
            let branch = Branch("main".into());
            let remote = Remote("origin".into());
            let pull = Endpoint { remote: remote.clone(), branch: branch.clone() };
            let inventory = Inventory(vec![InventoryRow { branch: branch.clone(), binding: Binding::BoundRoute { push: pull.clone(), pull } }]);
            let (path, url) = if name == "branch-long-path" {
                ("~/code/team/projects/desktop/tools/notebook", "github.com/team/notebook")
            } else {
                ("~/code/notes", "github.com/legacycode/notes")
            };
            let setup = dispatch_agent::engine::Setup::from_inventory(RepositoryPath(path.into()), branch,
                RemoteList(vec![remote.clone()]), inventory, vec![(remote, url.into())]);
            let mut review = screens::review::Review::new(setup);
            review.storage_notice_seen = name == "sheet-restored";
            window(screens::review::view(t, &review, name != "sheet-blocked", |_: &mut Gallery| None, &inert))
        }
        "add-repository-confirm" => window(sheet(t, fixtures::add_repository_confirm())),
        // No references: the first-repository step before a folder is chosen, while it is
        // checked, and when it can't be added.
        "onboarding-first-repository-empty" => {
            window(first_repository(t, None, None))
        }
        "onboarding-first-repository-checking" => window(first_repository(t, Some("~/code/notes"), None)),
        "onboarding-first-repository-problem" => window(first_repository(
            t,
            Some("~/code/notes"),
            Some(RepositoryCheck::Problem { problem: crate::view_model::RepositoryProblem::DetachedHead }),
        )),
        _ => line(format!("no screen {name}"), ty::BODY).color(t.needs),
    }
}

fn onboarding(t: &Theme, step: OnboardingStep) -> El {
    screens::onboarding::onboarding(t, &fixtures::onboarding(step), Chrome::Drawn)
}

fn first_repository(t: &Theme, folder: Option<&str>, check: Option<RepositoryCheck>) -> El {
    let o = OnboardingWindow {
        folder: folder.map(str::to_owned),
        check,
        ..fixtures::onboarding(OnboardingStep::RepositoryStep)
    };
    screens::onboarding::onboarding(t, &o, Chrome::Drawn)
}

fn sheet(t: &Theme, a: crate::view_model::AddRepository) -> El {
    screens::add_repository::add_repository(t, &a)
}

/// The design's desktop strip: a wallpaper tone, the menu bar with Dispatch's item (badged when
/// something needs you) and the clock, and the panel 6 points below it.
pub fn stage(t: &Theme, top: f32, clock: &str, badge: bool, panel: El) -> El {
    let (desktop, bar, item) = if t.dark {
        (Color::srgb(0x2A2E35), Color::srgba(0x1E2024CC), Color::srgba(0xFFFFFF26))
    } else {
        (Color::srgb(0xC9CED6), Color::srgba(0xFFFFFFB3), Color::srgba(0x0000001A))
    };
    let mut status_item = row()
        .px(6.0)
        .py(2.0)
        .gap(4.0)
        .items_center()
        .radius(4.0)
        .fill(item)
        .child(icon(&icons::GIT_BRANCH, 14.0).color(t.text));
    if badge {
        status_item = status_item.child(el().size(6.0, 6.0).radius(3.0).fill(t.needs));
    }
    col()
        .w_full()
        .h_full()
        .pt(top)
        .gap(6.0)
        .items_center()
        .fill(desktop)
        .child(
            row()
                .w_full()
                .h(24.0)
                .px(12.0)
                .gap(14.0)
                .justify_end()
                .items_center()
                .fill(bar)
                .child(status_item)
                .child(line(clock.to_owned(), ty::CALLOUT_MEDIUM).color(t.text)),
        )
        .child(panel)
}

/// Runs the gallery: the headless CLI's app.
pub fn run() {
    rune::run(AppSpec::<Gallery> {
        fonts: crate::FONTS,
        families: crate::FAMILIES,
        scenes: SCENES,
        ..AppSpec::new("Dispatch gallery", (720.0, 900.0), || Gallery { scene: "" }, view)
    });
}

fn inbox(theme: &Theme, n: &str) -> El {
    use dispatch::{
        InboxDraft as D, PanelNavigation, PanelPage, Remote, RepositoryPath, SyncPhase,
    };
    use screens::panel::{PanelRows, TrackingDraft};
    let mut palette = crate::theme::repository_theme(theme);
    palette.surface_2 = Color::srgb(0x2D2335);
    palette.line = Color::srgb(0x493F4D);
    let t = &palette;
    let mut p = fixtures::home_panel("home-calm-home");
    let path = if matches!(n, "one" | "undo" | "expired") {
        "~/code/website"
    } else {
        "~/code/notes"
    };
    p.repositories[0].path = path.into();
    for r in &mut p.menu.rows[..3] {
        r.path = path.into();
    }
    let mut drafts = vec![];
    let mut ignored = vec![];
    let feature = "feature/search";
    let login = "hotfix/login";
    let release = "release/v2";
    let branches: &[&str] = match n {
        "three" => &[feature, login, release],
        "ignored" => &[login, release],
        "twice" | "elapsed" => &[release],
        "before" | "picking" | "chosen" | "selected" | "removed" | "failed" | "retry-before" | "left" | "left-list" => &[login],
        "two" | "two-list" | "pending" => &[feature, login],
        "syncing" | "syncing-list" | "expired" | "undo" => &[],
        _ => &[feature],
    };
    for &branch in branches {
        p.menu.new_branches.push(crate::view_model::NewBranch {
            path: path.into(),
            branch: branch.into(),
        });
    }
    if matches!(n, "undo" | "ignored" | "twice") {
        ignored.push(crate::shell::sample_decision(t, path, feature, 0, false));
    }
    if matches!(n, "twice" | "elapsed" | "deleted") {
        ignored.push(crate::shell::sample_decision(
            t,
            path,
            login,
            usize::from(n != "elapsed"),
            n == "deleted",
        ));
    }
    if matches!(
        n,
        "picking" | "chosen" | "selected" | "removed" | "failed" | "retry-before" | "pending" | "confirm" | "two"
    ) {
        let remote = Remote("origin".into());
        let state = match n {
            "picking" => D::Picking,
            "removed" => D::RemovedRemote { remote },
            "failed" => D::SaveFailed { remote },
            _ => D::ChosenRemote { remote },
        };
        drafts.push(TrackingDraft {
            state,
            lookup_failed: false,
            id: 1,
            path: path.into(),
            branch: if matches!(n, "confirm" | "two") {
                feature
            } else {
                login
            }
            .into(),
            remotes: if n == "removed" { vec!["backup".into()] } else { vec!["origin".into(), "backup".into()] },
            selected: (n != "picking").then(|| "origin".into()),
        });
    }
    if matches!(n, "left" | "left-list" | "syncing" | "syncing-list") {
        let mut r = p.menu.rows[0].clone();
        r.branch = feature.into();
        p.repositories[0].remotes[0].1.push(p.menu.rows.len());
        p.menu.rows.push(r);
        p.copy.push(RowCopy {
            sync: Some(SyncPhase::Syncing),
            ..Default::default()
        });
        p.branch_count += 1;
    }
    if n.starts_with("storage-") {
        p.storage_warning = true;
        p.can_add_repository = false;
        p.decisions_paused = true;
    }
    let rows = PanelRows {
        drafts: &drafts,
        ignored,
        ..Default::default()
    };
    if matches!(
        n,
        "three"
            | "ignored"
            | "twice"
            | "elapsed"
            | "before" | "picking" | "chosen"
            | "selected"
            | "removed"
            | "pending"
            | "deleted"
            | "dismissed"
            | "retry-before"
            | "failed"
    ) {
        return crate::theme::Stroke::stroke(col().w(400.0), 1.0, t.line)
            .radius(8.0)
            .clip_rounded(8.0)
            .fill(t.surface)
            .child(
                screens::panel::discovery_rows(t, &p, &p.repositories[0], &inert, rows, false)
                    .unwrap(),
            );
    }
    let page = if n.ends_with("-list") {
        PanelPage::PanelList
    } else {
        dispatch::navigate_panel(
            PanelPage::PanelList,
            PanelNavigation::ShowDetails {
                path: RepositoryPath(path.into()),
            },
        )
    };
    stage(
        t,
        6.0,
        "Thu 10:47",
        false,
        screens::panel::repository_panel(t, &p, &page, &inert, rows),
    )
}
fn landing(theme: &Theme, name: &str) -> El {
    use crate::view_model::{Divergence, Fix, NewBranch, RepositoryStatus as S};
    use dispatch as m;
    let mut p = fixtures::home_panel(if matches!(name, "overflow" | "open") {
        "home-overflow-details"
    } else {
        "home-calm-home"
    });
    let list = matches!(name, "back" | "found-list" | "synced-list" | "current");
    let website = matches!(name, "synced" | "repeated" | "found" | "found-many");
    let mut flash = 0.0;
    let now = "Synced just now  ·  Next in 15 minutes";
    if website {
        p.repositories[0].path = "~/code/website".into();
        for r in &mut p.menu.rows[..3] {
            r.path = "~/code/website".into();
        }
        p.repositories.truncate(1);
    }
    let path = p.repositories[0].path.clone();
    match name {
        "rejected" | "blocked" | "unreachable" | "diverged" | "recovered" => {
            p.copy[1].flash_opacity = 1.0;
            let row = &mut p.menu.rows[1];
            row.status = match name {
                "rejected" => S::Rejected,
                "blocked" => S::Blocked,
                "unreachable" => S::Unreachable,
                "diverged" => S::Diverged,
                _ => S::UpToDate,
            };
            row.fix = match name {
                "recovered" => Fix::NoFix,
                "unreachable" => Fix::CheckConnection,
                _ => Fix::OpenTerminal,
            };
            if name == "rejected" {
                crate::from_model::show_pending(
                    &mut p,
                    &[
                        m::PendingLabel::HidePending,
                        m::PendingLabel::ToPush {
                            count: m::CommitCount(2),
                        },
                    ],
                );
            } else if name == "diverged" {
                row.divergence = Divergence::DivergedBy {
                    ahead: 2,
                    behind: 3,
                };
                p.copy[1].schedule = p.copy[0].schedule.clone();
            } else if name == "recovered" {
                p.copy[1].schedule = Some(now.into());
            } else if name == "unreachable" {
                p.copy[1].schedule = Some("Synced 2 minutes ago  ·  Next in 13 minutes".into());
            }
        }
        "before" | "switch" => {
            p.menu.rows[1].branch = "drafts".into();
            p.menu.rows[2].branch = "archive".into();
        }
        "found" | "found-many" => {
            for branch in ["feature/search", "hotfix/login", "docs/setup"] {
                p.menu.new_branches.push(NewBranch {
                    path: path.clone(),
                    branch: branch.into(),
                });
                if name == "found" {
                    break;
                }
            }
            flash = if name == "found" { 0.0 } else { 0.75 };
        }
        "found-list" | "back" | "synced-list" => {
            if name != "synced-list" {
                p.repositories[1].remotes[0].1.pop();
                p.branch_count -= 1;
            }
            if name == "found-list" {
                for (i, branch) in [(0, "drafts"), (1, "feature/search"), (1, "hotfix/login")] {
                    p.menu.new_branches.push(NewBranch {
                        path: p.repositories[i].path.clone(),
                        branch: branch.into(),
                    });
                }
            }
            for (i, r) in p.repositories[..2].iter_mut().enumerate() {
                if name != "back" {
                    r.flash_opacity = 0.75;
                }
                if name == "synced-list" || name == "back" && i == 1 {
                    r.schedule = now.into();
                }
            }
        }
        "synced" | "repeated" => {
            for c in &mut p.copy[..2] {
                c.flash_opacity = 0.75;
                c.schedule = Some(now.into());
            }
        }
        _ => {}
    }
    let page = if list {
        m::PanelPage::PanelList
    } else {
        m::navigate_panel(
            m::PanelPage::PanelList,
            m::PanelNavigation::ShowDetails {
                path: m::RepositoryPath(path),
            },
        )
    };
    let panel = screens::panel::repository_panel(
        theme,
        &p,
        &page,
        &inert,
        screens::panel::PanelRows {
            discovery_flash: flash,
            ..Default::default()
        },
    );
    stage(theme, 6.0, "Thu 10:47", false, panel)
}

fn long_panel(t: &Theme, state: &str) -> El {
    let mut p = fixtures::home_panel(match state {
        "branch" => "home-overflow-details",
        "removed" => "home-no-remotes-details",
        _ => "home-calm-home",
    });
    let (page, key, offset) = if state == "removed" {
        p.repositories[0].path = "~/code/notes".into();
        p.menu.new_branches.clear();
        (Some("~/code/notes"), "", 0.0)
    } else if state == "branch" {
        p.repositories[0].remotes = vec![("origin".into(), (0..5).collect()), ("upstream".into(), (5..12).collect()), ("fork".into(), (12..24).collect())];
        for (i,(branch,ago)) in [("staging",7),("hotfix/cache",2),("fix/auth",5),("feature/settings",0),("docs/deploy",7),("release/next",3),("preview",8)].into_iter().enumerate(){
            p.menu.rows[i+5].branch = branch.into();
            p.copy[i+5].schedule = Some(if ago == 0 { "Synced just now  ·  Next in 15 minutes".into() }
                else { format!("Synced {ago} minutes ago  ·  Next in {} minutes",15-ago) });
            p.copy[i+5].flash_opacity = if ago == 0 { 0.75 } else { 0.0 };
        }
        (Some("~/code/website"), "branch-list", 338.0)
    } else {
        let mut data = [
            ("notes",3,5),("infra",4,5),("dotfiles",1,1),("dispatch",5,3),("api",2,4),
            ("dashboard",3,2),("design-system",6,6),("docs",2,8),("mobile",3,7),("cli",1,9),("payments",4,5),
            ("worker",2,4),("monitor",2,5),("server",2,6),("sdk",5,4),("examples",2,2),
            ("website",24,4),("search",3,8),("support",2,7),("archive",1,9),
        ];
        if state == "middle" { data[16].1 = 1; }
        p.repository_count = data.len();
        p.branch_count = data.iter().map(|r| r.1).sum();
        let template = p.repositories[0].clone();
        p.repositories.clear();
        let sample = p.menu.rows[0].clone();
        p.menu.rows.clear();
        p.copy.clear();
        for (name, count, ago) in data {
            let mut r = template.clone();
            r.path = format!("~/code/{name}");
            let changed = matches!((state,name), ("last"|"back","website") | ("first"|"returned","infra"));
            r.flash_opacity = if changed && matches!(state,"last"|"first") { 0.75 } else { 0.0 };
            r.schedule = if changed { "Synced just now  ·  Next in 15 minutes".into() }
                else {format!("Synced {ago} minute{} ago  ·  Next in {} minutes", if ago==1 {""} else {"s"}, 15-ago)};
            let start = p.menu.rows.len();
            r.remotes = vec![("origin".into(), (start..start+count).collect())];
            for n in 0..count {
                let mut item = sample.clone();
                item.path = r.path.clone();
                item.branch = format!("topic-{n}");
                p.menu.rows.push(item);
                p.copy.push(Default::default());
            }
            p.repositories.push(r);
        }
        let y = match state { "first"|"returned" => 0.0, "last"|"back" => 966.0, _ => 345.0 };
        (None,"repository-list",y)
    };
    let page = page.map_or(dispatch::PanelPage::PanelList, |path| dispatch::navigate_panel(dispatch::PanelPage::PanelList,
        dispatch::PanelNavigation::ShowDetails { path: dispatch::RepositoryPath(path.into()) }));
    let panel = screens::panel::repository_panel(t, &p, &page, &inert, Default::default());
    let panel = if offset == 0.0 {panel} else {panel.on_layout_tx(move |_: &mut Gallery, _, tx| tx.scroll_to_instant(key,0.0,offset))};
    stage(t, 6.0, "Thu 10:47", false, panel)
}

/// Narrow samples use the live row renderers with full, unabridged Git names.
fn long_names_sample(theme: &Theme, name: &str) -> El {
    use screens::panel::{branch, repository, section};
    use crate::theme::Stroke;
    let mut palette = crate::theme::repository_theme(theme);
    palette.surface_2 = rune::Color::srgb(0x2D2335);
    palette.line = rune::Color::srgb(0x493F4D);
    let t = &palette;
    let mut p = crate::fixtures::home_panel("home-calm-home");
    let mut card = col().w(360.0).fill(t.surface).radius(12.0).stroke(1.0, t.line);
    if name == "names-branches" {
        card = card.child(section(t, "origin", true)).child(separator(t));
    }
    let routes = name == "names-routes";
    for (i, ago) in (if routes { &[5,5,8][..] } else { &[5,8][..] }).iter().enumerate() {
        if i > 0 { card = card.child(separator(t)); }
        let schedule = format!("Synced {ago} minutes ago  ·  Next in {} minutes", 15 - ago);
        if name == "names-repos" {
            let mut repo = p.repositories[0].clone();
            repo.path = format!("~/code/customer-notifications-service-{}", ["ios", "macos"][i]);
            repo.schedule = schedule;
            card = card.child(repository(t, &p, &repo, &inert));
        } else {
            p.menu.rows[i].branch = if routes {
                ["main", "notifications", "develop"][i].into()
            } else {
                format!("feature/notifications/retry-failed-{}", ["deliveries", "reminders"][i])
            };
            p.copy[i] = crate::view_model::RowCopy {
                schedule: Some(schedule), sync: Some(dispatch::SyncPhase::Idle),
                route: (routes && i == 1).then(|| "Pull from upstream/feature/notifications/retry-failed-deliveries\nPush to origin/feature/notifications/retry-failed-reminders".into()),
                ..Default::default()
            };
            card = card.child(branch(t, &p, i, "origin", &inert));
        }
    }
    col().w_full().h_full().pt(24.0).pl(24.0).fill(rune::Color::srgb(0x2A2E35)).child(crate::theme::elevation::panel(card))
}

fn flash_rows(theme: &Theme, name: &str) -> El {
    use crate::view_model::{Fix, RepositoryStatus};
    let t = &crate::theme::repository_theme(theme);
    let opacity = match name { "flash-peak" => 1.0, "flash-fade" => 0.4, _ => 0.0 };
    let mut p = fixtures::home_panel("home-no-remotes-home");
    p.menu.rows[1].status = RepositoryStatus::Rejected;
    p.menu.rows[1].fix = Fix::OpenTerminal;
    p.copy[1].flash_opacity = opacity;
    p.repositories[1].flash_opacity = opacity;
    crate::from_model::show_pending(&mut p, &[
        dispatch::PendingLabel::HidePending,
        dispatch::PendingLabel::ToPush { count: dispatch::CommitCount(2) },
    ]);
    let base = || el().w(400.0).fill(t.surface);
    col().w_full().h_full().fill(Color::srgb(0x2A2E35)).pt(40.0).pl(20.0).gap(48.0)
        .child(base().child(screens::panel::branch(t, &p, 1, "origin", &inert)))
        .child(base().child(screens::panel::repository(t, &p, &p.repositories[1], &inert)))
}
