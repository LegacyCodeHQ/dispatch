//! The onboarding window: four steps, one decision each.

pub mod current;

use rune::{Color, El, col, el, icon, row, text};

use crate::components::*;
use crate::icons;
use crate::present;
use crate::screens::{Chrome, On, inert, window_controls};
use crate::theme::{Stroke, Theme, grid, radius, ty};
use crate::view_model::{OnboardingStep, OnboardingWindow, RepositoryCheck};

/// What the person can do in the onboarding window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingAct {
    Back,
    RetryConfiguration,
    Continue,
    /// "Not Now" on the notifications step, "Skip" on the others.
    Skip,
    AllowNotifications,
    OpenAtLogin,
    /// The approval notice's Open: System Settings' Login Items.
    OpenLoginItems,
    OpenNotificationSettings,
    Choose,
    AddRepository,
}

/// Startup notices use the onboarding window without advancing a step.
pub fn settings_notice(t: &Theme, notice: &dispatch::StartupNotice, on: On<'_, OnboardingAct>) -> Option<El> {
    use dispatch::StartupNotice::*;
    let (title, body, action) = match notice {
        NoStartupNotice => return None,
        SettingsDamaged => (
            "We couldn’t load your settings",
            "Your Git repositories are safe. We kept the damaged settings file. Add your repositories again to resume syncing.",
            "Get started",
        ),
        SettingsUnavailable => (
            "We can’t access your settings",
            "Sync is paused. Check that Dispatch can read and write its settings folder, then try again.",
            "Try again",
        ),
    };
    let (w, h) = grid::ONBOARDING_SIZE;
    Some(col().key(action).size(w, h).fill(t.surface)
        .child(row().w_full().h(36.0).window_drag())
        .child(col().w_full().grow(1.0).px(grid::ONBOARDING_MARGIN).gap(10.0).justify_center()
            .child(text(title).wrap().font(ty::DISPLAY).color(t.text))
            .child(text(body).wrap().font(ty::BODY_PARAGRAPH).color(t.text_2)))
        .child(row().w_full().px(grid::ONBOARDING_MARGIN).pb(24.0).justify_end()
            .child(pressable(button(t, action, ButtonKind::Primary, ButtonSize::Regular), on(OnboardingAct::RetryConfiguration)))))
}

/// The whole window, 560 × 440, inert.
pub fn onboarding(t: &Theme, o: &OnboardingWindow, chrome: Chrome) -> El {
    onboarding_with(t, o, chrome, &inert)
}

/// The whole window, its controls doing what `on` gives them.
pub fn onboarding_with(t: &Theme, o: &OnboardingWindow, chrome: Chrome, on: On<'_, OnboardingAct>) -> El {
    let (w, h) = grid::ONBOARDING_SIZE;
    let native = matches!(chrome, Chrome::Native);
    let first_repo = native && o.step == OnboardingStep::RepositoryStep;
    let (title, body) = if first_repo {
        ("Add your first repository", "Choose a Git repository. Dispatch checks the folder and shows which branches and remotes it will sync.")
    } else { words(o.step) };
    let mut buttons = Vec::new();
    if native && o.step != OnboardingStep::WelcomeStep {
        buttons.push(pressable(button(t, "Back", ButtonKind::Secondary, ButtonSize::Regular), on(OnboardingAct::Back)));
        buttons.push(spacer());
    }
    if first_repo {
        buttons.push(pressable(button(t, "Skip", ButtonKind::Secondary, ButtonSize::Regular), on(OnboardingAct::Skip)));
        buttons.push(pressable(button(t, "Add Repository", ButtonKind::Primary, ButtonSize::Regular), on(OnboardingAct::Choose)));
    } else { buttons.extend(footer(t, o, on)); }
    // Keyed by step: each step's body and buttons are new elements, not the last step's reused.
    let step_key = format!("step-{}", o.step.index());
    let content = col()
        .key(format!("{step_key}-body"))
        .w_full()
        .grow(1.0)
        .pt(12.0)
        .px(grid::ONBOARDING_MARGIN)
        .gap(16.0)
        .child(progress(t, o.step))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(line(title, ty::DISPLAY).color(t.text))
                .child(text(body).wrap().font(ty::BODY_PARAGRAPH).color(t.text_2)),
        )
        .children(if first_repo {
            vec![row().items_center().gap(8.0).child(icon(&icons::ARROW_UP_RIGHT, 16.0).color(t.text_2))
                .child(line("Dispatch lives in your menu bar.", ty::BODY).color(t.text_2))]
        } else { step_body(t, o, on) });
    col()
        .key("onboarding")
        .size(w, h)
        .radius(radius::LG)
        .fill(t.surface)
        .stroke(1.0, t.line)
        .clip_rounded(radius::LG)
        .child(row().w_full().h(36.0).px(14.0).items_center().window_drag().child(window_controls(chrome)))
        .child(content)
        .child(
            row()
                .key(format!("{step_key}-buttons"))
                .w_full()
                .pt(16.0)
                .px(grid::ONBOARDING_MARGIN)
                .pb(24.0)
                .gap(8.0)
                .justify_end()
                .children(buttons),
        )
}

fn words(step: OnboardingStep) -> (&'static str, &'static str) {
    match step {
        OnboardingStep::WelcomeStep => (
            "Keep every branch backed up",
            "Dispatch fetches your repositories on a schedule, pushes the commits you made and fast-forwards when the remote moved. It never commits, merges or rebases for you.",
        ),
        OnboardingStep::NotificationsStep => (
            "Know when something needs you",
            "A notification appears when a sync fails after its retries, or at once when a branch has diverged. One summary per cycle tells you what moved.",
        ),
        OnboardingStep::LoginStep => (
            "Start when you log in",
            "Syncs only happen while Dispatch runs. Opening it at login keeps your schedule without you thinking about it.",
        ),
        OnboardingStep::RepositoryStep => (
            "Add your first repository",
            "Choose a folder. Dispatch checks that it is a Git repository on a branch, then syncs that branch with the remote you pick.",
        ),
    }
}

/// Dots for the steps, the current one a bar, and "Step N of 4".
fn progress(t: &Theme, step: OnboardingStep) -> El {
    let at = step.index();
    let mut bar = row().gap(6.0).items_center();
    for i in 0..OnboardingStep::ALL.len() {
        let width = if i == at { 20.0 } else { 6.0 };
        let fill = if i <= at { t.accent } else { t.line };
        bar = bar.child(el().size(width, 6.0).radius(3.0).fill(fill));
    }
    bar.child(line(format!("Step {} of {}", at + 1, OnboardingStep::ALL.len()), ty::CAPTION).color(t.text_3))
}

fn card(t: &Theme) -> El {
    col().w_full().padding(14.0).gap(10.0).radius(radius::MD).fill(t.surface_2)
}

fn step_body(t: &Theme, o: &OnboardingWindow, on: On<'_, OnboardingAct>) -> Vec<El> {
    match o.step {
        OnboardingStep::WelcomeStep => {
            let promise = |glyph, words: &str| {
                row()
                    .gap(10.0)
                    .items_center()
                    .child(icon(glyph, 16.0).color(t.accent))
                    .child(line(words.to_owned(), ty::BODY).color(t.text))
            };
            vec![card(t)
                .child(promise(&icons::ARROW_UP_FROM_LINE, "Pushes your commits to the remote"))
                .child(promise(&icons::ARROW_DOWN_TO_LINE, "Pulls when the remote moved and you didn't"))
                .child(promise(&icons::HAND, "Asks you when both sides changed"))]
        }
        OnboardingStep::NotificationsStep => vec![
            row()
                .w_full()
                .padding(12.0)
                .gap(10.0)
                .radius(radius::LG)
                .fill(t.surface)
                .stroke(1.0, t.line)
                .shadow(4.0, 12.0, Color::srgba(0x0000001A))
                .child(
                    el().size(32.0, 32.0)
                        .radius(radius::MD)
                        .fill(t.accent)
                        .center()
                        .child(icon(&icons::GIT_BRANCH, 16.0).color(t.on_accent)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(line("app · main has diverged", ty::BODY_STRONG).color(t.text))
                        .child(line("Your branch and origin have both changed.", ty::CALLOUT).color(t.text_2)),
                ),
            line("macOS asks once. You can change it later in System Settings.", ty::CAPTION).color(t.text_3),
        ],
        OnboardingStep::LoginStep => {
            let mut login = card(t).child(
                row()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(line("Open Dispatch at login", ty::BODY_MEDIUM).color(t.text))
                    .child(pressable(switch(t, o.open_at_login), on(OnboardingAct::OpenAtLogin))),
            );
            if o.login_needs_approval {
                login = login.child(
                    notice_with(
                        t,
                        NoticeContent {
                            icon: &icons::SHIELD_ALERT,
                            icon_color: t.text_2,
                            title: "macOS needs your approval",
                            body: "System Settings › General › Login Items",
                            action: Some("Open"),
                        },
                        on(OnboardingAct::OpenLoginItems),
                    )
                    .fill(t.surface),
                );
            }
            vec![login]
        }
        OnboardingStep::RepositoryStep => {
            let folder = o.folder.as_deref().map(present::display_path).unwrap_or_default();
            let facts = match (&o.folder, &o.check) {
                (_, Some(RepositoryCheck::Ready { branch, route: Some(route), .. })) => {
                    let info = crate::from_model::route_text(route, branch)
                        .unwrap_or_else(|| format!("Remote {}", route.push.remote.0));
                    format!("Branch {branch} · {info}")
                }
                (_, Some(RepositoryCheck::Ready { remotes, branch, .. })) => format!(
                    "Branch {branch} · remote {} · inherits {}",
                    crate::present::first_remote(remotes),
                    present::policy_sentence(o.policy)
                ),
                (_, Some(RepositoryCheck::Problem { problem })) => {
                    let (_, title, body) = crate::screens::add_repository::problem_words(*problem);
                    format!("{title}. {body}")
                }
                (Some(_), None) => "Checking the folder…".to_owned(),
                (None, None) => "Choose the folder of a Git repository.".to_owned(),
            };
            vec![
                card(t)
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(icon(&icons::FOLDER, 16.0).color(t.text_2))
                            .child(line(folder, ty::MONO).color(t.text).truncate().grow(1.0))
                            .child(pressable(
                                button(t, "Choose…", ButtonKind::Secondary, ButtonSize::Small),
                                on(OnboardingAct::Choose),
                            )),
                    )
                    .child(text(facts).wrap().font(ty::CAPTION_PARAGRAPH).color(t.text_2)),
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(icon(&icons::ARROW_UP_RIGHT, 14.0).color(t.text_3))
                    .child(line("Afterwards, Dispatch lives in the menu bar, top right.", ty::CAPTION).color(t.text_3)),
            ]
        }
    }
}

fn footer(t: &Theme, o: &OnboardingWindow, on: On<'_, OnboardingAct>) -> Vec<El> {
    use ButtonKind::{Primary, Secondary};
    use OnboardingAct as A;
    let b = |label: &str, kind, act| pressable(button(t, label, kind, ButtonSize::Regular), on(act));
    match o.step {
        OnboardingStep::WelcomeStep => vec![b("Continue", Primary, A::Continue)],
        OnboardingStep::NotificationsStep => {
            vec![b("Not Now", Secondary, A::Skip), b("Allow Notifications", Primary, A::AllowNotifications)]
        }
        OnboardingStep::LoginStep => vec![b("Skip", Secondary, A::Skip), b("Continue", Primary, A::Continue)],
        OnboardingStep::RepositoryStep => {
            let ready = matches!(o.check, Some(RepositoryCheck::Ready { .. }));
            let add = if ready {
                b("Add Repository", Primary, A::AddRepository)
            } else {
                button(t, "Add Repository", Primary, ButtonSize::Regular).opacity(0.4)
            };
            vec![b("Skip", Secondary, A::Skip), add]
        }
    }
}
