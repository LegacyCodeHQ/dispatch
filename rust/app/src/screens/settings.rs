//! The settings window: a sidebar of panes and repositories, and the selected pane.

pub mod current;

use rune::{El, Icon, col, el, icon, row, text};

use crate::components::*;
use crate::icons;
use crate::present;
use crate::screens::{Chrome, On, window_controls};
use crate::theme::{Stroke, Theme, grid, radius, ty};
use crate::view_model::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side { Pull, Push, Both, Refresh }

/// What the person can do in the settings window. `path` is `None` for the global policy in
/// the General pane and the repository's path in its pane.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAct {
    CheckUpdates,
    Update(dispatch::UpdateEvent),
    Pane(SettingsPane),
    AddRepository,
    /// A pop-up's press: the shell opens its menu over the element keyed [`popup_key`].
    PushesPerHour { path: Option<RepositoryPath> },
    Direction { path: RepositoryPath },
    SetDirection(Direction),
    RetryCount { path: Option<RepositoryPath> },
    RetryDelay { path: Option<RepositoryPath> },
    Remote { path: RepositoryPath, branch: Branch },
    Separate { path: RepositoryPath, branch: Branch },
    Pick { path: RepositoryPath, branch: Branch, side: Side },
    ToggleRetries,
    Permission,
    LoginSettings,
    OpenAtLogin,
    ShowInFinder { path: RepositoryPath },
    LocateFolder { path: RepositoryPath },
    ToggleIgnored,
    TrackIgnored { path: RepositoryPath, branch: Branch },
    ResolveRepository { path: RepositoryPath },
    ResolveBranch { path: RepositoryPath, branch: Branch },
    Track { path: RepositoryPath, branch: Branch },
    SetPaused { path: RepositoryPath, paused: bool },
    RemoveRepository { path: RepositoryPath },
    /// "Built with Buttermilk", a link to Buttermilk's page.
    Buttermilk,
}

/// The key of the pop-up a [`SettingsAct`] opens a menu over.
pub fn popup_key(act: &SettingsAct) -> String {
    match act {
        SettingsAct::PushesPerHour { .. } => "popup-pushes-per-hour",
        SettingsAct::Direction { .. } => "popup-direction",
        SettingsAct::RetryCount { .. } => "popup-retry-count",
        SettingsAct::RetryDelay { .. } => "popup-retry-delay",
        SettingsAct::Pick { branch, side, .. } => {
            let kind = match side { Side::Pull => "pull", Side::Push => "push", Side::Both => "remote", Side::Refresh => "refresh" };
            return format!("popup-{kind}-{branch}");
        }
        SettingsAct::Remote { branch, .. } => return format!("popup-remote-{branch}"),
        _ => "",
    }.to_owned()
}

/// A pop-up keyed for its menu, pressing which does `act`.
fn popup_for(t: &Theme, value: &str, on: On<'_, SettingsAct>, act: SettingsAct) -> El {
    let key = popup_key(&act);
    pressable(popup(t, value).key(key), on(act))
}

/// The whole window, 760 × 560, inert.
pub fn settings(t: &Theme, s: &Settings, chrome: Chrome) -> El {
    settings_with(t, s, chrome, &crate::screens::inert)
}

/// The whole window, its controls doing what `on` gives them.
pub fn settings_with(t: &Theme, s: &Settings, chrome: Chrome, on: On<'_, SettingsAct>) -> El {
    let (w, h) = (760.0, 560.0);
    row()
        .key("settings")
        .size(w, h)
        .radius(radius::LG)
        .fill(t.surface)
        .stroke(1.0, t.line)
        .clip_rounded(radius::LG)
        .child(sidebar(t, s, chrome, on))
        .child(content(t, s, on))
}

fn sidebar_item(t: &Theme, glyph: &'static Icon, label: &str, selected: bool, tone: Option<Tone>) -> El {
    let (icon_color, font, fg) = if selected { (t.on_accent, ty::BODY_STRONG, t.on_accent) } else { (t.text_2, ty::BODY, t.text) };
    let mut item = row()
        .role("tab")
        .checked(selected)
        .label(label.to_owned())
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::SM)
        .child(icon(glyph, 16.0).color(icon_color))
        .child(text(label.to_owned()).grow(1.0).font(font).color(fg));
    if selected {
        item = item.fill(t.accent);
    }
    if let Some(tone) = tone {
        let mark = tone_mark(t, tone);
        item = item.child(if selected { mark.opacity(0.9) } else { mark });
    }
    item
}

fn sidebar(t: &Theme, s: &Settings, chrome: Chrome, on: On<'_, SettingsAct>) -> El {
    let pane = |p: SettingsPane, item: El| pressable(item, on(SettingsAct::Pane(p)));
    let mut side = col()
        .w(grid::SIDEBAR_WIDTH)
        .h_full()
        .px(10.0)
        .py(14.0)
        .gap(2.0)
        .fill(t.bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
        .child(row().px(6.0).pb(18.0).child(window_controls(chrome)))
        .child(pane(
            SettingsPane::General,
            sidebar_item(t, &icons::SLIDERS_HORIZONTAL, "General", s.pane == SettingsPane::General, None),
        ))
        .child(pane(
            SettingsPane::Notifications,
            sidebar_item(t, &icons::BELL, "Notifications", s.pane == SettingsPane::Notifications, None),
        ))
        .child(pane(
            SettingsPane::About,
            sidebar_item(t, &icons::INFO, "About", s.pane == SettingsPane::About, None),
        ))
        .child(row().pt(16.0).px(8.0).pb(6.0).child(section_label(t, "Repositories")));
    for tracked in &s.configuration.repositories {
        let path = &tracked.repository.path;
        let selected = matches!(&s.pane, SettingsPane::Repository { path: p } if p == path);
        let tone = s.tones.iter().find(|(p, _)| p == path).map(|(_, tone)| *tone).unwrap_or(Tone::Calm);
        side = side.child(pane(
            SettingsPane::Repository { path: path.clone() },
            sidebar_item(t, &icons::FOLDER_GIT_2, present::repository_name(path), selected, Some(tone)),
        ));
    }
    side.child(pressable(
        row()
            .role("button")
            .label("Add Repository…")
            .w_full()
            .h(28.0)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(icon(&icons::PLUS, 16.0).color(t.accent))
            .child(line("Add Repository…", ty::BODY_MEDIUM).color(t.accent)),
        on(SettingsAct::AddRepository),
    ))
    .child(el().w_full().grow(1.0))
    .child(row().w_full().pt(8.0).px(8.0).pb(4.0).child(built_with_buttermilk_with(t, on(SettingsAct::Buttermilk))))
}

fn content(t: &Theme, s: &Settings, on: On<'_, SettingsAct>) -> El {
    let pane = col().grow(1.0).shrink().h_full().py(grid::CONTENT_PADDING.0).px(grid::CONTENT_PADDING.1).gap(20.0);
    let pane = if s.save_failed {
        pane.child(row().key("settings-write-failed").w_full().items_center().gap(8.0)
            .radius(radius::MD).fill(t.needs_wash).px(10.0).py(8.0)
            .child(icon(&icons::CIRCLE_X, 14.0).color(t.needs))
            .child(line("Couldn’t save changes. Previous settings are still in use.", ty::CALLOUT).color(t.text)))
    } else { pane };
    match &s.pane {
        SettingsPane::About => about(t, pane),
        SettingsPane::General | SettingsPane::Notifications => general(t, s, pane, on),
        SettingsPane::Repository { path } => match s.configuration.repositories.iter().find(|r| &r.repository.path == path) {
            Some(tracked) => repository(t, s, tracked, pane, on),
            None => general(t, s, pane, on),
        },
    }
}

/// A form line: label and help on the left, controls right-aligned.
fn form_line(t: &Theme, label: El, help: Option<&str>, controls: Vec<El>, last: bool) -> El {
    form_line_with_gap(t, label, help, controls, last, 2.0)
}

fn form_line_with_gap(t: &Theme, label: El, help: Option<&str>, controls: Vec<El>, last: bool, gap: f32) -> El {
    let mut label_column = col().w(grid::FORM_LABEL_COLUMN).gap(gap).child(label);
    if let Some(help) = help {
        label_column = label_column.child(text(help.to_owned()).wrap().font(ty::CAPTION_PARAGRAPH).color(t.text_2));
    }
    let l = row()
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(grid::FORM_GAP)
        .items_center()
        .child(label_column)
        .child(row().grow(1.0).gap(8.0).justify_end().items_center().children(controls));
    if last { l } else { l.border_sides([0.0, 0.0, 1.0, 0.0], t.line) }
}

fn label(t: &Theme, words: &str) -> El {
    line(words.to_owned(), ty::BODY_MEDIUM).color(t.text)
}

/// A labelled group: a section label over a grey card of lines.
fn group(t: &Theme, title: &str, lines: Vec<El>) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(section_label(t, title))
        .child(col().w_full().radius(radius::MD).fill(t.surface_2).children(lines))
}

fn retries_controls(t: &Theme, retries: Retries, on: On<'_, SettingsAct>, path: Option<&RepositoryPath>) -> Vec<El> {
    let count = SettingsAct::RetryCount { path: path.cloned() };
    match retries {
        Retries::NoRetries => vec![popup_for(t, "No retries", on, count)],
        Retries::Retrying { count: n, delay } => vec![
            popup_for(t, present::retry_count(n), on, count),
            line("after", ty::CALLOUT).color(t.text_2),
            popup_for(t, present::retry_delay(delay), on, SettingsAct::RetryDelay { path: path.cloned() }),
        ],
    }
}

fn title(t: &Theme, words: &str, sub: El) -> El {
    col().gap(3.0).child(line(words.to_owned(), ty::TITLE).color(t.text)).child(sub)
}

fn about(t: &Theme, pane: El) -> El {
    let promise = |glyph: &'static Icon, words: &'static str| {
        row().gap(10.0).items_center().child(icon(glyph, 16.0).color(t.accent))
            .child(line(words, ty::BODY).color(t.text))
    };
    pane.child(title(t, "About Dispatch", line(crate::version::about(), ty::CALLOUT).color(t.text_2)))
        .child(text("Manage every repo,\nback up every branch").font(ty::DISPLAY).color(t.text))
        .child(col().w_full().gap(10.0).px(14.0).py(14.0).radius(radius::MD).fill(t.surface_2)
            .child(promise(&icons::ARROW_UP_FROM_LINE, "Pushes your local commits"))
            .child(promise(&icons::ARROW_DOWN_TO_LINE, "Pulls remote changes when your branch can fast-forward"))
            .child(promise(&icons::SHIELD_ALERT, "Pauses when both sides have changed")))
        .child(text("Dispatch runs in your menu bar. It never creates commits or resolves conflicts for you.").wrap().font(ty::BODY_PARAGRAPH).color(t.text_2))
}

fn general(t: &Theme, s: &Settings, pane: El, on: On<'_, SettingsAct>) -> El {
    let policy = s.configuration.policy;
    let directions = [Direction::PushAndPull, Direction::PushOnly, Direction::PullOnly];
    let selected = directions.iter().position(|d| *d == policy.direction).unwrap_or(0);
    pane.child(title(
        t,
        "General",
        line("The global policy. Every repository inherits each setting unless it sets its own.", ty::CALLOUT)
            .color(t.text_2),
    ))
    .child(group(
        t,
        "Sync policy",
        vec![
            form_line(t,
                label(t, "Pushes per hour"),
                Some("Fixed slots on the hour: 4 an hour syncs at :00, :15, :30 and :45."),
                vec![popup_for(t, present::pushes_per_hour(policy.pushes_per_hour), on, SettingsAct::PushesPerHour { path: None })],
                false,
            ),
            form_line(t,
                label(t, "Direction"),
                Some("What a sync may do."),
                vec![segmented_with(t, &directions.map(present::direction), selected, |i| {
                    on(SettingsAct::SetDirection(directions[i]))
                })],
                false,
            ),
            form_line(t,
                label(t, "Retries"),
                Some("In the same slot. Never for a diverged branch."),
                retries_controls(t, policy.retries, on, None),
                true,
            ),
        ],
    ))
    .child(group(
        t,
        "Startup",
        vec![form_line(t,
            label(t, "Open at login"),
            Some("Syncs only run while Dispatch is open."),
            vec![pressable(switch(t, s.open_at_login), on(SettingsAct::OpenAtLogin))],
            true,
        )],
    ))
}

fn repository(t: &Theme, s: &Settings, tracked: &TrackedRepository, pane: El, on: On<'_, SettingsAct>) -> El {
    let repo = &tracked.repository;
    let global = s.configuration.policy;
    let name = present::repository_name(&repo.path);
    let help = |own: bool| if own { "Set for this repository." } else { "Inherited from General." };

    let (pushes, pushes_own) = match repo.overrides.pushes_per_hour {
        PushesPerHourChoice::InheritPushesPerHour => {
            (format!("Inherit ({})", present::pushes_per_hour(global.pushes_per_hour)), false)
        }
        PushesPerHourChoice::OwnPushesPerHour { value } => (present::pushes_per_hour(value).to_owned(), true),
    };
    let (direction, direction_own) = match repo.overrides.direction {
        DirectionChoice::InheritDirection => (format!("Inherit ({})", present::direction(global.direction)), false),
        DirectionChoice::OwnDirection { value } => (present::direction(value).to_owned(), true),
    };
    let (retries, retry_help) = match repo.overrides.retries {
        RetriesChoice::InheritRetries => (global.retries, "Using default."),
        RetriesChoice::OwnRetries { value } => (value, "Set for this repository."),
        RetriesChoice::OwnCount { value } => (value, "Using default delay."),
        RetriesChoice::OwnDelay { value } => (value, if value == Retries::NoRetries { "Using default." } else { "Using default count." }),
    };

    let branch_lines: Vec<El> = tracked
        .branches
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let last = i + 1 == tracked.branches.len();
            let track = || {
                let act = SettingsAct::Track { path: repo.path.clone(), branch: b.branch.clone() };
                pressable(button(t, "Track", ButtonKind::Secondary, ButtonSize::Small).key(track_key(&repo.path, &b.branch)), on(act))
            };
            let controls = match b.decision {
                BranchDecision::Tracked => {
                    let act = SettingsAct::Remote { path: repo.path.clone(), branch: b.branch.clone() };
                    let picker = if matches!(b.problem, Some(DestinationProblem::NoRemotes)) {
                        pressable(button(t, "Refresh", ButtonKind::Secondary, ButtonSize::Small), on(act))
                    } else {
                        popup_for(t, &b.destination, on, act)
                    };
                    vec![status_pill(t, "Tracked", Tone::Calm), picker]
                }
                BranchDecision::Found { .. } | BranchDecision::Asked => {
                    let pill = match s.ask_at {
                        Some(at) => format!("Asks at {}", present::clock(at)),
                        None => "Asked".to_owned(),
                    };
                    vec![status_pill(t, &pill, Tone::Waiting), track()]
                }
                BranchDecision::LeftAlone => vec![status_pill(t, "Left alone", Tone::Calm), track()],
            };
            let help = match &b.problem {
                Some(DestinationProblem::NoRemotes) => Some("No remotes. Add one in Terminal, then refresh."),
                Some(DestinationProblem::Failed(message)) => Some(message.as_str()),
                None => b.route.as_deref(),
            };
            let mut name = line(b.branch.clone(), ty::MONO_MEDIUM).color(t.text).truncate_middle();
            let help = if let Some(DestinationProblem::Failed(message)) = &b.problem {
                name = col().gap(4.0).child(name).child(row().gap(4.0)
                    .child(icon(&icons::CIRCLE_X, 12.0).color(t.needs))
                    .child(text(message.clone()).shrink().wrap().font(ty::CAPTION_PARAGRAPH).color(t.needs)));
                None
            } else { help };
            form_line_with_gap(t, name, help, controls, last, 4.0)
        })
        .collect();

    pane.child(
        row()
            .w_full()
            .child(title(t, name, line(present::display_path(&repo.path), ty::MONO).color(t.text_2).truncate_middle()).grow(1.0).shrink())
            .child(pressable(
                button(t, "Show in Finder", ButtonKind::Secondary, ButtonSize::Regular),
                on(SettingsAct::ShowInFinder { path: repo.path.clone() }),
            )),
    )
    .child(group(
        t,
        "Sync",
        vec![
            form_line(t,
                label(t, "Pushes per hour"),
                Some(help(pushes_own)),
                vec![popup_for(t, &pushes, on, SettingsAct::PushesPerHour { path: Some(repo.path.clone()) })],
                false,
            ),
            form_line(t,
                label(t, "Direction"),
                Some(help(direction_own)),
                vec![popup_for(t, &direction, on, SettingsAct::Direction { path: repo.path.clone() })],
                false,
            ),
            form_line(t,
                label(t, "Retries"),
                Some(retry_help),
                retries_controls(t, retries, on, Some(&repo.path)),
                true,
            ),
        ],
    ))
    .child(group(t, "Branches", branch_lines))
    .child(repository_actions(t, s, &repo.path, on))
}

fn repository_actions(t: &Theme, s: &Settings, path: &RepositoryPath, on: On<'_, SettingsAct>) -> El {
    let paused = s.paused.contains(path);
    let (label, kind) = if paused {
        ("Resume Syncing", ButtonKind::Primary)
    } else {
        ("Pause Syncing", ButtonKind::Secondary)
    };
    row().w_full().justify_end().gap(8.)
        .child(pressable(
            button(t, label, kind, ButtonSize::Regular).w(140.).justify_center(),
            on(SettingsAct::SetPaused { path: path.clone(), paused: !paused }),
        ))
        .child(pressable(
            button(t, "Forget Repository…", ButtonKind::Secondary, ButtonSize::Regular).w(168.).justify_center(),
            on(SettingsAct::RemoveRepository { path: path.clone() }),
        ))
}
