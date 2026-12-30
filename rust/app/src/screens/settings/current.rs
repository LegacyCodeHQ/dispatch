//! Dark Settings. The system owns the title bar and menu tracking.
mod updates;
use super::{SettingsAct as A, popup_key};
use crate::{
    components::*,
    icons, present,
    screens::On,
    theme::{Stroke, Theme, repository_theme, ty},
    view_model::*,
};
use rune::{Color, El, Family, ScrollSpec, col, el, icon, row, text};
const SANS: Family = Family::Named("Public Sans");
fn body(t: &Theme, label: &str) -> El {
    line(label, ty::BODY.family(SANS)).color(t.text)
}
fn small(t: &Theme, label: &str) -> El {
    line(label, ty::CAPTION.family(SANS).lh(16.)).color(t.text_2)
}
fn heading(t: &Theme, label: &str) -> El {
    line(label, ty::CAPTION_STRONG.family(SANS).lh(16.)).color(t.text_2)
}
fn card() -> El {
    col().w_full().radius(8.).fill(Color::srgb(0x2b2034))
}
fn scroll(list: El, h: f32) -> El {
    use rune_kit_core::{ScrollBar, ScrollBarStyle};
    list.max_h(h)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_bar_styled(
            ScrollBarStyle::native(Color::srgb(0xD6CBEA).alpha(0.5), Color::srgb(0xD6CBEA))
                .always_visible()
                .width(4.)
                .hover_width(5.)
                .track_inset(2.)
                .inside(),
        )
}
const FOOTER_HEIGHT: f32 = 52.;
const SECTION_INSET: f32 = 16.;
const FOOTER_CLEARANCE: f32 = 12.;
fn footer(t: &Theme) -> El {
    col().w_full().h(FOOTER_HEIGHT).border_sides([1., 0., 0., 0.], t.control_line).center()
}

fn side(t: &Theme, s: &Settings, h: f32, on: On<'_, A>) -> El {
    // Leave the native traffic lights unobstructed, even with a full repository list.
    const TITLE_AREA: f32 = 40.;
    const TAB_HEIGHT: f32 = 32.;
    const TAB_GAP: f32 = 2.;
    const HEADER_GAP: f32 = 8.;
    let list_height = h - TITLE_AREA - 3. * TAB_HEIGHT - 2. * TAB_GAP
        - 16. - 24. - HEADER_GAP - FOOTER_CLEARANCE - FOOTER_HEIGHT;
    let tab = |glyph, label: &str, pane: SettingsPane| {
        let active = s.pane == pane;
        let mut e = row()
            .w(204.)
            .h(TAB_HEIGHT)
            .px(8.)
            .gap(12.)
            .items_center()
            .radius(6.)
            .role("tab")
            .checked(active)
            .label(label.to_owned())
            .child(
                el().size(20., 20.)
                    .center()
                    .child(icon(glyph, 16.).color(if active { t.text } else { t.text_2 })),
            )
            .child(
                text(label.to_owned())
                    .font(if active { ty::BODY_STRONG } else { ty::BODY }.family(SANS))
                    .color(t.text)
                    .shrink()
                    .truncate_middle()
                    .help_when_truncated(label.to_owned()),
            );
        if active {
            e = e.fill(Color::srgb(0x534955))
        } else {
            e = e
                .hover_fill(t.text.alpha(0.08))
                .press_fill(t.text.alpha(0.12))
        }
        if let SettingsPane::Repository { path } = &pane {
            e = e.key(format!("settings-repo-{path}"));
            use dispatch::PanelPriority::*;
            let mark = match s.repository_priority.get(path) {
                Some(ErrorHeader) => Some(icon(&icons::CIRCLE_X,16.).color(t.pull_error)
                    .role("status").label(format!("Error in {label}"))),
                Some(WarningHeader) => Some(icon(&icons::TRIANGLE_EXCLAMATION_POINT,16.).color(t.pull_warning)
                    .role("status").label(format!("Warning in {label}"))),
                Some(SyncingHeader) => Some(rotating_sync(t,16.).role("status").label(format!("Syncing {label}"))),
                Some(StandardHeader) | None => None,
            };
            if let Some(mark) = mark { e = e.child(spacer()).child(mark); }
        }
        pressable(e, on(A::Pane(pane)))
    };
    let repos = &s.configuration.repositories;
    let mut header = row()
        .w_full()
        .px(8.)
        .gap(8.)
        .h(24.)
        .items_center()
        .child(heading(t, "Repositories"));
    if !repos.is_empty() {
        header = header.child(heading(t, &repos.len().to_string()))
    }
    let add = el()
        .size(24., 24.)
        .center()
        .role("button")
        .label("Add Repository")
        .help("Add Repository")
        .radius(4.)
        .hover_fill(t.text.alpha(0.10))
        .child(icon(&icons::PLUS, 16.).color(t.text));
    let mut list = col().w_full().gap(TAB_GAP).key("settings-repositories");
    if repos.is_empty() {
        list = list.child(
            el().padding(8.)
                .child(body(t, "No repositories yet").color(t.text_2)),
        )
    }
    for r in repos {
        let path = &r.repository.path;
        list = list.child(tab(
            &icons::FOLDER_GIT_2,
            present::repository_name(path),
            SettingsPane::Repository { path: path.clone() },
        ))
    }
    col()
        .size(220., h)
        .fill(Color::srgb(0x2b2034))
        .border_sides([0., 1., 0., 0.], t.control_line)
        .child(
            col()
                .w_full()
                .px(8.)
                .pt(TITLE_AREA)
                .child(tab(
                    &icons::SLIDERS_HORIZONTAL,
                    "General",
                    SettingsPane::General,
                ))
                .child(el().h(TAB_GAP))
                .child(tab(
                    &icons::BELL,
                    "Notifications",
                    SettingsPane::Notifications,
                ))
                .child(el().h(TAB_GAP))
                .child(tab(&icons::INFO, "About", SettingsPane::About))
                .child(el().h(16.))
                .child(
                    header
                        .child(spacer())
                        .child(pressable(add, on(A::AddRepository))),
                )
                .child(el().h(HEADER_GAP))
                .child(scroll(list.w(212.), list_height)),
        )
        .child(spacer())
        .child(
            footer(t)
                .child(built_with_buttermilk_with(t, on(A::Buttermilk))),
        )
}
pub fn rate(v: PushesPerHour) -> &'static str {
    [
        "Once an hour",
        "2 times an hour",
        "3 times an hour",
        "4 times an hour",
        "5 times an hour",
        "6 times an hour",
    ][v as usize]
}
fn pop(t: &Theme, label: &str, w: f32, act: A, on: On<'_, A>) -> El {
    let e = picker_feedback(row(), t)
        .size(w, 24.)
        .radius(6.)
        .fill(t.surface)
        .stroke(1., t.control_line)
        .px(8.)
        .items_center()
        .key(popup_key(&act))
        .role("button")
        .label(label.to_owned())
        .child(body(t, label))
        .child(spacer())
        .child(icon(&icons::CHEVRONS_UP_DOWN, 12.).color(t.text_2));
    pressable(e, on(act))
}
fn setting(t: &Theme, name: &str, help: &str, control: El) -> El {
    let mut labels = col()
        .gap(1.)
        .h(if help.is_empty() { 16. } else { 35. })
        .child(line(name, ty::BODY_STRONG.family(SANS)).color(t.text));
    if !help.is_empty() {
        labels = labels.child(small(t, help))
    }
    row()
        .w_full()
        .h(60.)
        .px(12.)
        .items_center()
        .child(labels)
        .child(spacer())
        .child(control)
}
fn sep(t: &Theme) -> El {
    el().w_full().h(1.).fill(t.control_line)
}
fn schedule(t: &Theme, r: Retries, path: Option<String>, on: On<'_, A>) -> El {
    let (count, delay) = match r {
        Retries::NoRetries => ("No retries", None),
        Retries::Retrying { count, delay } => (present::retry_count(count), Some(delay)),
    };
    let mut e = row().items_center().gap(12.).child(pop(
        t,
        count,
        88.,
        A::RetryCount { path: path.clone() },
        on,
    ));
    if let Some(delay) = delay {
        e = e.child(body(t, "after").color(t.text_2)).child(pop(
            t,
            present::retry_delay(delay),
            120.,
            A::RetryDelay { path },
            on,
        ))
    }
    e
}
fn retry(t: &Theme, r: Retries, on: On<'_, A>) -> El {
    let enabled = r != Retries::NoRetries;
    setting(
        t,
        "Retry failed syncs",
        if enabled {
            "Retry before the next scheduled sync."
        } else {
            "Failed syncs wait until the next scheduled sync."
        },
        pressable(
            dispatch_switch(t, enabled)
                .key("retry-enabled")
                .label("Retry failed syncs"),
            on(A::ToggleRetries),
        ),
    )
    .h(59.)
}
fn link(t: &Theme, act: A, on: On<'_, A>) -> El {
    pressable(
        secondary_feedback(row(), t).hover_group().press_group()
            .role("button").label("Open Settings")
            .child(link_ink(line("Open Settings", ty::CAPTION_STRONG.family(SANS).lh(16.)), t)),
        on(act),
    )
}
fn startup(t: &Theme, s: &Settings, on: On<'_, A>) -> El {
    let (help, control) = if s.login_needs_approval {
        (
            "Allow Dispatch in System Settings → Login Items.",
            link(t, A::LoginSettings, on),
        )
    } else {
        (
            "Dispatch needs to be open to sync.",
            pressable(
                dispatch_switch(t, s.open_at_login)
                    .label("Open at login")
                    .key("login"),
                on(A::OpenAtLogin),
            ),
        )
    };
    col()
        .w_full()
        .gap(8.)
        .child(heading(t, "Startup"))
        .child(card().child(setting(t, "Open at login", help, control)))
}
fn title(t: &Theme, name: &str, help: &str) -> El {
    col()
        .w_full()
        .gap(8.)
        .child(line(name, ty::TITLE.family(SANS)).color(t.text))
        .child(body(t, help).color(t.text_2))
}
fn intro(t: &Theme) -> El {
    title(
        t,
        "General",
        "These defaults apply unless you change them for a repository.",
    )
}
fn warning(t: &Theme, s: &Settings) -> El {
    let detail = if s.storage_warning {
        "Pulls are paused. Check disk space and folder permissions. Quitting now may lose unsaved changes."
    } else {
        "Couldn’t save changes. Previous settings are still in use."
    };
    row()
        .key("settings-write-failed")
        .w_full()
        .padding(12.)
        .h(84.)
        .gap(8.)
        .radius(8.)
        .fill(t.pull_error.alpha(0.12))
        .child(icon(&icons::CIRCLE_X, 16.).color(t.pull_error))
        .child(
            col()
                .grow(1.)
                .gap(6.)
                .child(
                    line("Dispatch can’t save changes", ty::BODY_STRONG.family(SANS))
                        .color(t.pull_error),
                )
                .child(
                    text(detail)
                        .w_full()
                        .wrap()
                        .font(ty::BODY.family(SANS).lh(17.))
                        .color(t.text),
                ),
        )
}
fn general(t: &Theme, s: &Settings, on: On<'_, A>) -> El {
    let p = s.configuration.policy;
    let mut segments = row()
        .size(292., 28.)
        .padding(2.)
        .gap(2.)
        .items_center()
        .radius(6.)
        .fill(t.surface)
        .stroke(1., t.control_line);
    for d in [
        Direction::PushAndPull,
        Direction::PushOnly,
        Direction::PullOnly,
    ] {
        let label = present::direction(d);
        let active = d == p.direction;
        let mut e = el()
            .w(if d == Direction::PushAndPull {
                108.
            } else {
                88.
            })
            .h(24.)
            .center()
            .radius(4.)
            .role("button")
            .label(label)
            .checked(active)
            .child(body(t, label).color(if active { t.text } else { t.text_2 }));
        if active {
            e = e.fill(Color::srgb(0x493e50))
        } else {
            e = e.hover_fill(t.text.alpha(0.08))
        }
        segments = segments.child(pressable(e, on(A::SetDirection(d))))
    }
    let every = 60 / (1 + p.pushes_per_hour as usize);
    let help = if every == 60 {
        "Every hour, on the hour.".into()
    } else {
        format!("Every {every} minutes, starting on the hour.")
    };
    let mut defaults = card()
        .child(setting(
            t,
            "Sync frequency",
            &help,
            pop(
                t,
                rate(p.pushes_per_hour),
                148.,
                A::PushesPerHour { path: None },
                on,
            ),
        ))
        .child(sep(t))
        .child(setting(t, "Direction", "What each sync can do.", segments).h(59.))
        .child(sep(t))
        .child(retry(t, p.retries, on));
    if p.retries != Retries::NoRetries {
        defaults = defaults
            .child(sep(t))
            .child(setting(t, "Retry schedule", "", schedule(t, p.retries, None, on)).h(71.))
    }
    let mut e = col().w_full().gap(20.).child(intro(t));
    if s.storage_warning || s.save_failed {
        e = e.child(warning(t, s))
    }
    e.child(
        col()
            .w_full()
            .gap(8.)
            .child(heading(t, "Sync defaults"))
            .child(defaults),
    )
    .child(startup(t, s, on))
}
fn permission(t: &Theme, s: &Settings, on: On<'_, A>) -> El {
    let (title, help, control) = match s.permission {
        None => (
            "Waiting for permission",
            "Respond to the macOS prompt to finish setup.",
            el(),
        ),
        Some(NotificationNotice::NoNotice) => (
            "Notifications are on",
            "Dispatch can send notifications on this Mac.",
            el(),
        ),
        Some(NotificationNotice::NotificationsOff) => (
            "Notifications are off",
            "Allow notifications for Dispatch in System Settings.",
            link(t, A::Permission, on),
        ),
        Some(NotificationNotice::AllowNotifications) => (
            "Permission not requested",
            "macOS will ask for your permission.",
            pressable(
                el().role("button")
                    .label("Allow Notifications")
                    .size(148., 28.)
                    .center()
                    .radius(6.)
                    .fill(t.accent)
                    .hover_fill(t.action_hover)
                    .press_fill(t.action_pressed)
                    .child(
                        line("Allow Notifications", ty::BODY_STRONG.family(SANS))
                            .color(t.on_accent),
                    ),
                on(A::Permission),
            ),
        ),
    };
    card().child(setting(t, title, help, control))
}
fn info(t: &Theme, label: &str, items: [&str; 3]) -> El {
    let mut e = col()
        .pt(2.)
        .pb(4.)
        .gap(12.)
        .child(line(label, ty::BODY_STRONG.family(SANS)).color(t.text));
    for words in items {
        e = e.child(
            row()
                .gap(8.)
                .child(body(t, " · ").w(12.).color(t.text_2))
                .child(body(t, words).color(t.text_2)),
        )
    }
    e
}
pub fn view(t: &Theme, s: &Settings, on: On<'_, A>) -> El {
    let t = &repository_theme(t);
    let pane = match &s.pane {
        SettingsPane::General => general(t, s, on),
        SettingsPane::Notifications => col()
            .w_full()
            .gap(20.)
            .child(title(
                t,
                "Notifications",
                "Get updates from Dispatch even when the menu is closed.",
            ))
            .child(permission(t, s, on))
            .child(info(
                t,
                "What you’ll receive",
                [
                    "Sync failures that need your attention",
                    "Reminders to review new branches",
                    "Summaries of what synced",
                ],
            )),
        SettingsPane::About => col()
            .w_full()
            .child(el().w_full().h(72. + SECTION_INSET).px(24.).pt(24.).child(title(
                t,
                "About Dispatch",
                &crate::version::about(),
            )))
            .child(sep(t))
            .child(el().h(48. + 2. * SECTION_INSET).w_full().px(24.).center().child(updates::section(t,s,on)))
            .child(sep(t))
            .child(col().w_full().px(24.).pt(SECTION_INSET).gap(20.).child(info(
                t,
                "How sync works",
                [
                    "Push sends local commits to the remote.",
                    "Pull updates the local branch only when it can fast-forward.",
                    "Sync pauses if the local and remote branches diverge.",
                ],
            ))
            .child(body(t, "Dispatch never commits, merges, or rebases for you.").color(t.text_2))),
        SettingsPane::Repository { path } => match s
            .configuration
            .repositories
            .iter()
            .find(|r| &r.repository.path == path)
        {
            Some(repo) => repository(t, s, repo, on),
            None => general(t, s, on),
        },
    };
    row()
        .key("settings")
        .size(760., 600.)
        .fill(t.surface)
        .clip_rounded(12.)
        .radius(12.)
        .stroke(1., t.control_line)
        .child(side(t, s, 600., on))
        .child(
            col()
                .size(540., 600.)
                .padding(if matches!(s.pane, SettingsPane::Repository { .. } | SettingsPane::About) { 0. } else { 24. })
                .child(pane.key(format!("settings-{:?}", s.pane))),
        )
}
pub fn example(t: &Theme, name: &str) -> El {
    let mut s = crate::fixtures::settings_general();
    s.tones.clear();
    let sample = s.configuration.repositories[0].clone();
    s.configuration.repositories = [
        "notes",
        "website",
        "dotfiles",
        "docs",
        "api",
        "cli",
        "design-system",
        "desktop",
        "infra",
        "mobile",
        "services",
        "webhooks",
        "app",
        "server",
        "tools",
        "core",
        "blog",
        "support",
        "data",
        "engine",
    ]
    .iter()
    .map(|name| {
        let mut r = sample.clone();
        r.repository.path = format!("~/code/{name}");
        r
    })
    .collect();
    let t = &repository_theme(t);
    let on: On<'_, A> = &crate::screens::inert;
    let (h, piece) = match name {
        "repository" | "local" | "remote" | "missing" | "paused" | "syncing" | "ignored" | "collapsed" | "overflow" | "push" | "pull" | "untracked" | "split" => {
            let r = &mut s.configuration.repositories[1];
            let path = r.repository.path.clone();
            let priority = match name {
                "syncing" => dispatch::PanelPriority::SyncingHeader,
                "missing" => {
                    s.missing_folders.insert(path.clone());
                    dispatch::PanelPriority::ErrorHeader
                }
                "local" | "remote" => {
                    let message = if name == "local" { "Local branch not found." } else { "Remote branch not found." };
                    s.branch_warnings.insert((path.clone(), "release".into()), message);
                    dispatch::PanelPriority::WarningHeader
                }
                _ => dispatch::PanelPriority::StandardHeader,
            };
            if name == "paused" { s.paused.insert(path.clone()); }
            s.repository_priority.insert(path.clone(), priority);
            s.pane = SettingsPane::Repository { path };
            let o = &mut r.repository.overrides;
            o.direction = match name {
                "split" => DirectionChoice::InheritDirection,
                "pull" => DirectionChoice::OwnDirection {
                    value: Direction::PullOnly,
                },
                _ => DirectionChoice::OwnDirection {
                    value: Direction::PushOnly,
                },
            };
            o.retries = RetriesChoice::OwnRetries {
                value: Retries::Retrying {
                    count: RetryCount::TwoRetries,
                    delay: RetryDelay::FiveMinutes,
                },
            };
            let b = r.branches[0].clone();
            if matches!(name, "ignored" | "collapsed") {
                s.ignored_expanded = name == "ignored";
                r.branches = ["main","feature/search","hotfix/login"].into_iter().map(|n| {
                    let mut row = b.clone();
                    row.branch = n.into();
                    row.decision = if n=="main" { BranchDecision::Tracked } else { BranchDecision::LeftAlone };
                    row
                }).collect();
            } else if matches!(name, "repository" | "syncing" | "missing" | "paused" | "local" | "remote") {
                r.branches[1].branch = "release".into();
                if matches!(name, "local" | "remote") {
                    let mut develop = b.clone();
                    develop.branch = "develop".into();
                    r.branches.insert(1, develop);
                }
            } else {
                r.branches = [
                    "feature/search",
                    "feature/login",
                    "fix/navigation",
                    "docs",
                    "main",
                    "release",
                    "develop",
                    "next",
                    "ci",
                    "build",
                    "test",
                    "api",
                ]
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let mut row = b.clone();
                    row.branch = n.to_string();
                    if i == 1 && matches!(name, "pull" | "split") {
                        row.source = Some("upstream".into())
                    }
                    row
                })
                .collect();
                if name == "untracked" {
                    r.branches.clear()
                }
            }
            return view(t, &s, on);
        }
        scene if scene.starts_with("about-")=>{
            use dispatch::{UpdatePhase::*,LookupResult::*};
            let (phase,result)=match scene {
                "about-checking"=>(UpdateChecking,NoResult),
                "about-current"=>(UpdateIdle,AlreadyCurrent),
                "about-downloading"=>(UpdateDownloading,NoResult),
                "about-ready"=>(UpdateReady,NoResult),
                "about-check-error"=>(UpdateIdle,CheckError),
                "about-download-error"=>(UpdateIdle,DownloadError),
                _=>(UpdateFailed,NoResult)
            };
            s.update=(phase,result,"0.1.2".into());
            s.pane=SettingsPane::About;
            return view(t,&s,on);
        }
        "general" | "notifications" | "about" => {
            s.pane = match name {
                "notifications" => SettingsPane::Notifications,
                "about" => SettingsPane::About,
                _ => SettingsPane::General,
            };
            return view(t, &s, on);
        }
        "empty" | "one" | "many" => {
            let h = if name == "many" { 600. } else { 344. };
            if name != "many" {
                s.configuration
                    .repositories
                    .truncate(usize::from(name == "one"))
            }
            if let Some(r) = s
                .configuration
                .repositories
                .get(usize::from(name == "many"))
            {
                s.pane = SettingsPane::Repository {
                    path: r.repository.path.clone(),
                }
            }
            return el()
                .size(220., h)
                .radius(12.)
                .clip_rounded(12.)
                .stroke(1., t.control_line)
                .child(side(t, &s, h, on));
        }
        "off" => (
            132.,
            col()
                .w_full()
                .gap(8.)
                .child(heading(t, "Sync defaults"))
                .child(card().child(retry(t, Retries::NoRetries, on).h(60.))),
        ),
        "approval" => {
            s.login_needs_approval = true;
            (132., startup(t, &s, on))
        }
        "storage" => {
            s.storage_warning = true;
            (
                200.,
                col()
                    .w_full()
                    .gap(20.)
                    .child(intro(t))
                    .child(warning(t, &s)),
            )
        }
        _ => {
            s.permission = match name {
                "enabled" => Some(NotificationNotice::NoNotice),
                "denied" => Some(NotificationNotice::NotificationsOff),
                _ => None,
            };
            (108., permission(t, &s, on))
        }
    };
    col()
        .size(540., h)
        .padding(24.)
        .fill(t.surface)
        .radius(8.)
        .child(piece)
}
const MONO: Family = Family::Named("JetBrains Mono");
static SPLIT: rune::Icon = rune::Icon {
    name: "split",
    view: 24.,
    body: r#"<path d="M12 22V12L2 2M12 12L22 2M2 9V2H9M15 2H22V9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static JOIN: rune::Icon = rune::Icon {
    name: "merge",
    view: 24.,
    body: r#"<path d="M4 21l8-8 8 8M12 13V3M6 9l6-6 6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
fn branch_row(t: &Theme, path: &str, b: &TrackedBranch, d: Direction, on: On<'_, A>) -> El {
    let name = &b.branch;
    let pull = b.source.as_ref().unwrap_or(&b.destination);
    let push = &b.destination;
    let split = b.separated || pull != push;
    let picker = |remote: &str, side: super::Side| {
        let act = A::Pick {
            path: path.into(),
            branch: name.clone(),
            side,
        };
        let e = picker_feedback(row(), t)
            .key(popup_key(&act))
            .size(96., 20.)
            .px(6.)
            .radius(4.)
            .stroke(1., t.control_line)
            .fill(t.surface)
            .items_center()
            .role("button")
            .label(remote.to_owned())
            .child(
                text(remote.to_owned())
                    .grow(1.)
                    .shrink()
                    .truncate_middle()
                    .help_when_truncated(remote.to_owned())
                    .font(ty::CAPTION.family(SANS).lh(16.))
                    .color(t.text),
            )
            .child(icon(&icons::CHEVRONS_UP_DOWN, 10.).color(t.text_2));
        pressable(e, on(act))
    };
    let mut e = row()
        .items_center()
        .w_full()
        .h(47.)
        .pt(2.)
        .px(12.)
        .gap(8.)
        .child(
            text(name.clone())
                .grow(1.)
                .shrink()
                .truncate_middle()
                .help_when_truncated(name.clone())
                .font(ty::BODY.family(MONO))
                .color(t.text),
        );
    use super::Side::*;
    if b.problem == Some(DestinationProblem::NoRemotes) {
        e = e.child(pressable(
            body(t, "Refresh")
                .color(t.accent)
                .key(format!("refresh-{name}")),
            on(A::Pick {
                path: path.into(),
                branch: name.clone(),
                side: Refresh,
            }),
        ));
    } else {
        e = match d {
            Direction::PushOnly => e.child(picker(push, Push)),
            Direction::PullOnly => e.child(picker(pull, Pull)),
            Direction::PushAndPull => {
                let (glyph, help, verb) = if split {
                    (&JOIN, "Use one remote for pull and push", "join")
                } else {
                    (&SPLIT, "Use separate remotes for pull and push", "split")
                };
                let toggle = el()
                    .size(24., 24.)
                    .key(format!("{verb}-{name}"))
                    .center()
                    .radius(4.)
                    .hover_fill(t.text.alpha(0.08))
                    .role("button")
                    .label(help)
                    .help(help)
                    .child(icon(glyph, 14.).color(t.text_2));
                let e = e.child(pressable(
                    toggle,
                    on(A::Separate {
                        path: path.into(),
                        branch: name.clone(),
                    }),
                ));
                if split {
                    e.child(small(t, "Pull from"))
                        .child(picker(pull, Pull))
                        .child(small(t, "Push to"))
                        .child(picker(push, Push))
                } else {
                    e.child(picker(push, Both))
                }
            }
        }
    }
    let mut item = col().w_full().key(format!("branch-{name}")).child(e);
    if let Some(problem) = &b.problem {
        let message = match problem {
            DestinationProblem::NoRemotes => "No remotes. Add one in Terminal, then refresh.",
            DestinationProblem::Failed(msg) => msg,
        };
        item = item.child(
            el().w_full().px(12.).pb(8.).child(
                text(message.to_owned())
                    .wrap()
                    .font(ty::CAPTION.family(SANS))
                    .color(t.pull_error),
            ),
        )
    }
    item
}
#[derive(Debug, PartialEq)]
enum NoticeTone { Information, Warning, Error }

fn sync_notice_copy(notice: &dispatch::SettingsSyncNotice) -> Option<(&'static str, String, NoticeTone)> {
    use dispatch::{AccessCause, AuthPhase, RepositoryAttention as Attention, SettingsSyncNotice::*};
    let result = match notice {
        Clear => return None,
        ShowAccess { remote, cause, phase } => {
            let title = match phase {
                AuthPhase::AuthChecking => "Checking access",
                AuthPhase::AuthWorking => "Waiting for authentication",
                AuthPhase::AuthStillUnavailable => "Access still unavailable",
                AuthPhase::AuthSignInFailed => "Authentication failed",
                _ => match cause {
                    AccessCause::ExpiredCredential => "Authentication expired",
                    AccessCause::MissingCredentials => "Authentication required",
                    AccessCause::FailedAuthentication => "Authentication failed",
                    AccessCause::DeniedRemote => "Permission denied",
                },
            };
            let (detail, error) = match phase {
                AuthPhase::AuthChecking => (format!("Verifying access to {}…", remote.0), NoticeTone::Information),
                AuthPhase::AuthWorking => (format!("Complete sign-in for {}.", remote.0), NoticeTone::Information),
                _ if *cause == AccessCause::DeniedRemote => (format!("Request repository access for {}.", remote.0), NoticeTone::Error),
                AuthPhase::AuthStillUnavailable => (format!("Check credentials for {} in Terminal.", remote.0), NoticeTone::Error),
                _ => (format!("Restore access to {}.", remote.0), NoticeTone::Error),
            };
            (title, detail, error)
        }
        ShowAddressReview => (
            "Remote URL changed",
            "Review the new URL before syncing can resume.".into(),
            NoticeTone::Error,
        ),
        ShowBranchAttention { attention } => {
            let (detail, error) = match attention {
                Attention::OneWarning { report } | Attention::OneError { report } => {
                    let status = match report.phase {
                        dispatch::SyncPhase::ConflictingRemotes => "Remotes have diverged",
                        dispatch::SyncPhase::VerificationWarning | dispatch::SyncPhase::VerificationReadOnly => "Couldn’t verify remote",
                        _ => present::status_label(crate::from_model::status(&report.status)),
                    };
                    (format!("{} · {status}", report.branch.0), matches!(attention, Attention::OneError { .. }))
                }
                Attention::SeveralWarnings { warnings } => (format!("{} branch warnings", warnings.0), false),
                Attention::SeveralErrors { errors } => (format!("{} branch errors", errors.0), true),
                Attention::MixedIssues { errors, warnings } => (format!("{} errors · {} warnings", errors.0, warnings.0), true),
                Attention::AuthenticationExpired => ("Authentication expired".into(), true),
                Attention::AuthenticationRequired => ("Authentication required".into(), true),
                Attention::AuthenticationFailed => ("Authentication failed".into(), true),
                Attention::PermissionDenied => ("Permission denied".into(), true),
                Attention::NoIssues => return None,
            };
            ("Sync needs attention", detail, if error { NoticeTone::Error } else { NoticeTone::Warning })
        }
    };
    Some(result)
}

#[test]
fn settings_access_unavailable_copy_matches_the_status_diagram() {
    let notice = dispatch::SettingsSyncNotice::ShowAccess {
        remote: dispatch::Remote("origin".into()),
        cause: dispatch::AccessCause::FailedAuthentication,
        phase: dispatch::AuthPhase::AuthStillUnavailable,
    };
    assert_eq!(sync_notice_copy(&notice), Some(("Access still unavailable", "Check credentials for origin in Terminal.".into(), NoticeTone::Error)));
    assert_eq!(sync_notice_copy(&dispatch::SettingsSyncNotice::Clear), None);
}

fn repository(t: &Theme, s: &Settings, r: &TrackedRepository, on: On<'_, A>) -> El {
    let path = &r.repository.path;
    let name = present::repository_name(path);
    let global = s.configuration.policy;
    let own = r.repository.overrides;
    let (frequency, f) = match own.pushes_per_hour {
        PushesPerHourChoice::InheritPushesPerHour => (global.pushes_per_hour, false),
        PushesPerHourChoice::OwnPushesPerHour { value } => (value, true),
    };
    let (direction, d) = match own.direction {
        DirectionChoice::InheritDirection => (global.direction, false),
        DirectionChoice::OwnDirection { value } => (value, true),
    };
    let help = |own| {
        if own {
            "Set for this repository."
        } else {
            "Using default."
        }
    };
    let (retries, h) = match own.retries {
        RetriesChoice::InheritRetries => (global.retries, help(false)),
        RetriesChoice::OwnRetries { value } => (value, help(true)),
        RetriesChoice::OwnCount { value } => (value, "Using default delay."),
        RetriesChoice::OwnDelay { value } => (
            value,
            if value == Retries::NoRetries {
                help(false)
            } else {
                "Using default count."
            },
        ),
    };
    let action = |label: &str, w, color, act| {
        pressable(
            el().role("button")
                .label(label.to_owned())
                .size(w, 28.)
                .center()
                .radius(6.)
                .stroke(1., color)
                .hover_fill(t.text.alpha(0.06))
                .child(
                    text(label.to_owned())
                        .font(ty::BODY_MEDIUM.family(SANS))
                        .color(if color == t.control_line {
                            t.text
                        } else {
                            color
                        })
                        .truncate_middle()
                        .help_when_truncated(label.to_owned()),
                ),
            on(act),
        )
    };
    let missing = s.missing_folders.contains(path);
    let header = row()
        .h(44.)
        .w_full()
        .items_center()
        .gap(12.)
        .child(
            el().size(44., 44.)
                .center()
                .child(icon(&icons::FOLDER_GIT_2, 20.).color(t.text_2)),
        )
        .child(
            col()
                .grow(1.)
                .shrink()
                .gap(4.)
                .child(
                    text(name.to_owned())
                        .font(ty::TITLE.family(SANS))
                        .truncate_middle()
                        .help_when_truncated(name.to_owned())
                        .color(t.text),
                )
                .child(
                    text(path.clone())
                        .font(ty::CAPTION.family(MONO).lh(16.))
                        .truncate_middle()
                        .help_when_truncated(path.clone())
                        .color(t.text_2),
                ),
        );
    let header = if missing { header } else { header.child(action(
            "Show in Finder",
            120.,
            t.control_line,
            A::ShowInFinder { path: path.clone() },
        )) };
    let policy = card()
        .child(setting(
            t,
            "Sync frequency",
            help(f),
            pop(
                t,
                rate(frequency),
                148.,
                A::PushesPerHour {
                    path: Some(path.clone()),
                },
                on,
            ),
        ))
        .child(sep(t))
        .child(
            setting(
                t,
                "Direction",
                help(d),
                pop(
                    t,
                    present::direction(direction),
                    148.,
                    A::Direction { path: path.clone() },
                    on,
                ),
            )
            .h(59.),
        )
        .child(sep(t))
        .child(
            setting(
                t,
                "Retries",
                h,
                schedule(t, retries, Some(path.clone()), on),
            )
            .h(59.),
        );
    let tracked: Vec<_> = r
        .branches
        .iter()
        .filter(|b| b.decision == BranchDecision::Tracked)
        .collect();
    let ignored: Vec<_> = r.branches.iter().filter(|b| b.decision == BranchDecision::LeftAlone).collect();
    let mut top = col().w_full().px(24.).pt(24.).child(header).child(el().h(20.));
    if missing {
        let title = s.relocation_error.as_ref().filter(|(p,_)| p == path)
            .map_or("Repository folder not found", |(_,message)| *message);
        top = top.child(row().w_full().h(64.).padding(12.).radius(8.).gap(8.)
            .fill(t.pull_error.alpha(0.12))
            .child(el().pt(1.).child(icon(&icons::CIRCLE_X,16.).color(t.pull_error)))
            .child(col().grow(1.).gap(4.)
                .child(line(title,ty::BODY_STRONG.family(SANS)).color(t.pull_error))
                .child(body(t,"Locate the folder to resume syncing.")))
            .child(el().h_full().center().child(action("Locate Folder…",120.,t.control_line,A::LocateFolder {path:path.clone()}))))
            .child(el().h(20.));
    }
    let sync_notice = (!missing).then(|| s.sync_notices.get(path)).flatten();
    let notice = sync_notice.and_then(sync_notice_copy);
    let has_notice = notice.is_some();
    if let Some((title, detail, status)) = notice {
        let (tone, glyph) = match status {
            NoticeTone::Information => (t.text_2, &icons::INFO),
            NoticeTone::Warning => (t.pull_warning, &icons::TRIANGLE_EXCLAMATION_POINT),
            NoticeTone::Error => (t.pull_error, &icons::CIRCLE_X),
        };
        let (action_label, action_width) = match sync_notice {
            Some(dispatch::SettingsSyncNotice::ShowAddressReview) => ("Review URL", 96.),
            _ => ("Open in Dispatch panel", 154.),
        };
        top = top.child(
            row().key("repository-sync-notice").w_full().h(52.).px(12.).items_center().gap(8.)
                .radius(8.).fill(tone.alpha(0.12))
                .child(icon(glyph, 16.).color(tone))
                .child(col().grow(1.).shrink().gap(2.)
                    .child(line(title, ty::BODY_STRONG.family(SANS)).color(tone))
                    .child(line(detail.clone(), ty::CAPTION.family(SANS)).color(t.text)
                        .truncate_middle().help_when_truncated(detail)))
                .child(action(action_label, action_width, t.control_line,
                    A::ResolveRepository { path: path.clone() })),
        ).child(el().key("repository-sync-notice-gap").h(20.));
    }
    top = top.child(heading(t, "Sync settings"))
        .child(el().h(8.))
        .child(policy);
    let error = s.save_failed || s.storage_warning;
    if error {
        top = top.child(el().h(12.)).child(warning(t, s))
    }
    let mut sections = col().w_full().key(format!("tracked-{path}"));
    if tracked.is_empty() {
        sections = sections
            .child(line("No tracked branches", ty::BODY_STRONG.family(SANS)).color(t.text))
            .child(el().h(8.))
            .child(
                text(format!(
                    "To track a branch, open Dispatch in the menu bar and select {name}."
                ))
                .wrap()
                .w_full()
                .font(ty::BODY.family(SANS))
                .color(t.text_2),
            )
    } else {
        let mut list = card();
        for (i, b) in tracked.iter().enumerate() {
            if i > 0 {
                list = list.child(sep(t))
            }
            let key = (path.clone(), b.branch.clone());
            let row = if let Some(message) = s.branch_warnings.get(&key) {
                let action = A::ResolveBranch { path: path.clone(), branch: b.branch.clone() };
                col().w_full().h(60.).px(12.).pt(13.).gap(4.)
                    .child(line(&b.branch,ty::BODY.family(MONO).lh(16.)).color(t.text).truncate_middle().help_when_truncated(b.branch.clone()))
                    .child(row().items_center().gap(4.)
                        .child(icon(&icons::TRIANGLE_EXCLAMATION_POINT,12.).color(t.pull_warning))
                        .child(line(*message,ty::CAPTION.family(SANS).lh(14.)).color(t.pull_warning))
                        .child(pressable(line("Resolve in Dispatch panel",ty::CAPTION_STRONG.family(SANS).lh(14.))
                            .role("button").label("Resolve in Dispatch panel").color(t.accent),on(action))))
            } else { branch_row(t, path, b, direction, on) };
            list = list.child(row)
        }
        let title = row().w_full().h(24.).sticky_top(0.).fill(t.surface)
            .child(heading(t,"Tracked branches")).child(spacer())
            .child(heading(t,&tracked.len().to_string()));
        sections = sections.child(col().w_full().child(title).child(list));
    }
    if !ignored.is_empty() {
        let open = s.ignored_expanded;
        let glyph = if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT };
        let disclosure = row().w_full().items_center().gap(4.).h(16.)
            .child(icon(glyph,12.).color(t.text_2))
            .child(heading(t,"Ignored branches")).child(spacer())
            .child(heading(t,&ignored.len().to_string()));
        let title = col().w_full().h(24.).sticky_top(0.).fill(t.surface)
            .role("button").label("Ignored branches").child(disclosure);
        let mut group = col().w_full().child(pressable(title,on(A::ToggleIgnored)));
        if open {
            let mut rows = card();
            for (i,b) in ignored.iter().enumerate() {
                if i > 0 { rows = rows.child(sep(t)); }
                let track = row().h(20.).px(8.).items_center().radius(5.)
                    .role("button").label("Track").key(track_key(path,&b.branch))
                    .hover_fill(t.text.alpha(0.08))
                    .child(line("Track",ty::CAPTION_STRONG.family(SANS)).color(t.accent));
                let track = if missing || s.storage_warning {
                    track.disabled(true).opacity(0.4)
                } else {
                    pressable(track,on(A::TrackIgnored {path:path.clone(),branch:b.branch.clone()}))
                };
                rows = rows.child(row().w_full().h(if i==0 {48.} else {47.}).pl(12.).pr(4.)
                    .items_center().gap(8.)
                    .child(line(&b.branch,ty::BODY.family(MONO)).color(t.text).shrink()
                        .truncate_middle().help_when_truncated(b.branch.clone()))
                    .child(spacer()).child(track));
            }
            group = group.child(rows);
        }
        sections = sections.child(el().h(20.)).child(group);
    }
    // The pinned heading and both branch groups share one viewport.
    let top_height = 292. + if missing {84.} else {0.} + if error {96.} else {0.} + if has_notice {72.} else {0.};
    let height = 600. - top_height - 2. * SECTION_INSET - 1. - FOOTER_CLEARANCE - FOOTER_HEIGHT;
    col().w_full().h_full().child(top).child(el().h(SECTION_INSET)).child(sep(t))
        .child(col().w_full().px(24.).pt(SECTION_INSET).h(height + SECTION_INSET + FOOTER_CLEARANCE).child(scroll(sections,height)))
        .child(footer(t).px(24.).child(super::repository_actions(t, s, path, on)))
}
