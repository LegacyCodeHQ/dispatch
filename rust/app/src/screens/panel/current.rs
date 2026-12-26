//! The 400 pt menu-bar panel. Row indices always refer to the original menu.
use super::*;
mod update;
use crate::view_model::{Fix, RepositoryStatus, RepositorySummary};
use dispatch::{self as m, PanelPriority::*, RepositoryAttention::*, SyncPhase::*};
use rune::{Family, Icon, ScrollSpec};

const SANS: Family = Family::Named("Public Sans");
const MONO: Family = Family::Named("JetBrains Mono");
const TITLE: TextStyle = TextStyle::new(20.0, 700.0).lh(24.0).family(SANS);
const NAME: TextStyle = TextStyle::new(13.0, 600.0).lh(16.0).family(SANS);
const SMALL: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0).family(SANS);
const BRANCH: TextStyle = TextStyle::new(13.0, 400.0).lh(17.0).family(MONO);

fn control(t: &Theme, label: &str, glyph: &'static Icon, actions: On<'_, PanelAct>, act: PanelAct) -> El {
    on(
        el().role("button")
            .label(label.to_owned())
            .help(label.to_owned())
            .size(32.0, 32.0)
            .center()
            .hover_group()
            .press_group()
            .child(
                el().size(24.0, 24.0).radius(4.0).center()
                    .group_fill(t.line)
                    .group_press().press_fill(t.line)
                    .child(icon(glyph, if label == "Back to repositories" { 12.0 } else { 16.0 })
                        .color(t.text_2).group_color(t.text).group_press().press_color(t.accent).a11y_hidden()),
            ),
        actions,
        act,
    )
}

fn message(t: &Theme, words: &str, error: bool) -> El {
    inline_message(t, words, error, false)
}

fn inline_message(t: &Theme, words: &str, error: bool, in_repository: bool) -> El {
    let ink = |e: El| if in_repository { e.group_press().press_color(t.surface) } else { e };
    let (glyph, color) = if error {
        (&icons::CIRCLE_X, t.pull_error)
    } else {
        (&icons::TRIANGLE_EXCLAMATION_POINT, t.pull_warning)
    };
    row()
        .gap(4.0)
        .items_center()
        .child(el().size(12.0, 14.0).pt(0.5).child(ink(icon(glyph, 12.0).color(color))))
        .child(ink(line(words, SMALL).color(color).shrink().truncate().help(words.to_owned())))
}

fn remote_problem(repo:&RepositorySummary)->Option<(&'static str,&'static str)> {
    use dispatch_agent::engine::RemoteIssue;
    Some(match repo.remote_issue.as_ref()? {
        RemoteIssue::Empty if !repo.recovery.is_empty()=>("No remotes configured","Add a Git remote to resume syncing."),
        RemoteIssue::Empty=>("No remotes configured","Add a Git remote to start tracking branches."),
        RemoteIssue::LookupFailed=>("Couldn’t check remotes","Check repository access and permissions."),
    })
}

fn header(t: &Theme, p: &Panel) -> El {
    let mut signals = Vec::new();
    for repo in &p.repositories {
        signals.push(m::PanelSignal::RepositoryIssues { summary: repo.attention.clone() });
    }
    if p.copy.iter().any(|c| c.sync == Some(Syncing)) {
        signals.push(m::PanelSignal::RepositorySyncing);
    }
    let (title, glyph, color) = if p.offline {
        ("Offline", &icons::CLOUD_OFF, t.text_2)
    } else if p.storage_warning || p.repositories.iter().any(|repo|repo.remote_issue.is_some() || !repo.recovery.is_empty()) {
        ("Needs attention",&icons::CIRCLE_X,t.pull_error)
    } else {
        match m::panel_priority(m::PanelSignals(signals)) {
            ErrorHeader => ("Needs attention", &icons::CIRCLE_X, t.pull_error),
            WarningHeader => ("Needs attention", &icons::TRIANGLE_EXCLAMATION_POINT, t.pull_warning),
            SyncingHeader => ("Syncing", &icons::REFRESH_CW, t.accent),
            StandardHeader => ("All up to date", &icons::CIRCLE_CHECK, t.calm),
        }
    };
    let new = p.menu.new_branches.len();
    let count = if new > 0 {
        format!("{} tracked · {new} new", p.branch_count)
    } else if p.remote_attention.is_some() {
        format!("{} tracked", p.branch_count)
    } else {
        format!("{} {}", p.branch_count, if p.branch_count == 1 { "branch" } else { "branches" })
    };
    row()
        .h(71.0)
        .px(16.0)
        .gap(10.0)
        .items_center()
        .child(if title == "Syncing" { rotating_sync(t, 20.0) } else { icon(glyph, 20.0).color(color) })
        .child(
            col().gap(1.0).pl(0.5).child(line(title, TITLE).color(t.text)).child(
                line(
                    format!(
                        "{} {} · {count}",
                        p.repository_count,
                        if p.repository_count == 1 { "repository" } else { "repositories" }
                    ),
                    SMALL,
                )
                .color(t.text_2),
            ),
        )
}

fn summary(t: &Theme, p: &Panel, repo: &RepositorySummary) -> El {
    if let Some((title,_))=remote_problem(repo){return inline_message(t,title,true,true)}
    if let Some((_,review))=repo.recovery.first(){
        return inline_message(t, match review.plan {
            m::RecoveryPlan::ReviewAddress=>"Remote URL changed",
            m::RecoveryPlan::ChooseReplacement=>"Remote removed",
            _=>"Couldn’t check remote",
        },true,true)
    }
    let rows = || repo.remotes.iter().flat_map(|(_, indices)| indices.iter().copied());
    let (text, error) = match &repo.attention {
        NoIssues => {
            let pending = rows().filter(|&i| p.copy[i].sync == Some(Syncing)).count();
            let progress = format!("Syncing {pending} of {} branches…", rows().count());
            let (glyph, text) = if pending > 0 && !p.offline {
                (None, progress.as_str())
            } else if rows().next().is_none() {
                (Some(&icons::GIT_BRANCH_MINUS), "No branches tracked")
            } else if repo.auto_sync_paused {
                (Some(&icons::PAUSE), "Sync paused")
            } else {
                ((!p.offline).then_some(&icons::CLOCK), repo.schedule.as_str())
            };
            let label = line(text, SMALL).color(t.text_2).group_press().press_color(t.surface).shrink().truncate();
            return match glyph {
                Some(mark) => row().gap(4.).items_center()
                    .child(el().size(12.,14.).pt(if mark.name == icons::CLOCK.name {1.5} else {0.5})
                        .child(icon(mark,12.).color(t.text_2).group_press().press_color(t.surface).a11y_hidden()))
                    .child(label),
                None => label,
            };
        }
        OneError { report } | OneWarning { report } => {
            let index = rows().find(|&i| p.menu.rows[i].branch == report.branch.0);
            let text = index
                .map(|i| {
                    let copy = &p.copy[i];
                    if copy.missing_local { return "Local branch not found."; }
                    match report.phase {
                        ConflictingRemotes => "Remotes have diverged.",
                        VerificationWarning | VerificationReadOnly => "Couldn’t verify remote.",
                        MissingReadOnly | MissingWritable => "Remote branch missing.",
                        _ => {
                            copy.detail.as_deref().unwrap_or_else(|| present::status_label(p.menu.rows[i].status))
                        }
                    }
                })
                .unwrap_or("Needs attention");
            (text.to_owned(), matches!(repo.attention, OneError { .. }))
        }
        SeveralWarnings { warnings } => (format!("{} warnings", warnings.0), false),
        SeveralErrors { errors } => (format!("{} errors", errors.0), true),
        MixedIssues { errors, warnings } => (
            format!(
                "{} error{}  ·  {} warning{}",
                errors.0,
                if errors.0 == 1 { "" } else { "s" },
                warnings.0,
                if warnings.0 == 1 { "" } else { "s" }
            ),
            true,
        ),
        PermissionDenied => ("Permission denied".into(), true),
        AuthenticationExpired => ("Authentication expired".into(), true),
        AuthenticationRequired => ("Authentication required".into(), true),
        AuthenticationFailed => ("Authentication failed".into(), true),
    };
    inline_message(t, &text, error, true)
}

pub(crate) fn repository(t: &Theme, p: &Panel, repo: &RepositorySummary, actions: On<'_, PanelAct>) -> El {
    repository_row(t,p,repo,actions,false)
}

fn repository_row(t:&Theme,p:&Panel,repo:&RepositorySummary,actions:On<'_,PanelAct>,read_only:bool)->El {
    let name = present::repository_name(&repo.path);
    let count: usize = repo.remotes.iter().map(|(_, rows)| rows.len()).sum();
    let new = p.menu.new_branches.iter().filter(|b| b.path == repo.path).count();
    let mut title = row().gap(6.0).items_center();
    if new > 0 {
        title = title.child(el().size(6.0, 6.0).radius(3.0).fill(t.accent).group_press().press_fill(t.surface));
    }
    let mut counts = format!("·  {count} tracked");
    if new > 0 {
        counts.push_str("  ·");
    }
    let mut title = title
        .child(line(name, NAME).color(t.text).group_press().press_color(t.surface).max_w(180.0).shrink().truncate_middle().help_when_truncated(name.to_owned()))
        .child(line(counts, SMALL).color(t.text_2).group_press().press_color(t.surface));
    if new > 0 {
        title = title.child(line(format!("{new} new"), SMALL).color(t.accent).group_press().press_color(t.surface));
    }
    if let Some(total) = repo.pending_pushes(&p.copy) {
        title = title.child(commit_badge(t, CommitMark::Outgoing, total));
    }
    let item = row()
            .key(format!("repo-{}", repo.path))
            .fill(t.pull_warning.alpha(0.20 * repo.flash_opacity))

            .w_full()
            .h(68.0)
            .px(16.0)
            .gap(10.0)
            .items_center()
            .child(icon(&icons::FOLDER, 16.0).color(t.text_2).group_press().press_color(t.surface))
            .child(col().grow(1.0).shrink().pb(1.0).gap(2.5).child(title).child(summary(t, p, repo)));
    if read_only {return item;}
    let item = on(item.role("button").label(format!("Open {name}"))
            .hover_fill(t.line)
            .press_group().press_fill(t.text_2)
            .child(el().size(16.0, 16.0).center().child(icon(&icons::CHEVRON_RIGHT, 12.0).color(t.text_2).group_press().press_color(t.surface))),
        actions,
        PanelAct::OpenRepository(repo.path.clone()),
    );
    // Crossfade back to the error tint so the peak matches ordinary rows.
    if repo.remote_issue.is_some() {
        el().w_full().fill(t.pull_error.alpha(0.12 * (1.0 - repo.flash_opacity))).child(item)
    } else {
        item
    }
}

pub fn inactive_branch(t: &Theme, name: &str, stopped: bool) -> El {
    let mut r = row().w_full().h(52.0).px(16.0).items_center().gap(8.0)
        .child(line(name.to_owned(), BRANCH).color(if stopped { t.text_2 } else { t.text }).shrink().truncate_middle())
        .child(spacer());
    if stopped { r = r.child(line("Tracking stopped", SMALL).color(t.text_2)); }
    r
}

pub(crate) fn section(t: &Theme, name: &str, cloud: bool) -> El {
    let mut h = row().w_full().px(16.0).h(32.0).items_center().gap(8.0).fill(t.surface_2);
    if cloud {
        h = h.child(icon(&icons::CLOUD, 20.0).color(t.text_2));
    }
    if name == "Untracked branches" {
        h = h.child(icon(&icons::GIT_BRANCH, 16.0).color(t.text_2));
    }
    h.child(line(name, ty::CAPTION_STRONG.family(SANS)).color(t.text_2).shrink().truncate_middle())
}

fn compact(t: &Theme, label: &str, primary: bool, enabled: bool, action: Option<TxHandler>) -> El {
    let mut b = secondary_feedback(row(), t)
        .role("button")
        .label(label.to_owned())
        .h(20.0)
        .w(if primary { 72.0 } else { 88.0 })
        .center()
        .radius(4.0);
    if !enabled {
        b = b.stroke(1.0, t.control_line).disabled(true).opacity(0.5);
    } else if primary {
        b = b.fill(t.accent).hover_fill(t.action_hover).press_fill(t.action_pressed);
    }
    let color = if !enabled {
        t.text_2
    } else if primary {
        t.on_accent
    } else {
        t.text
    };
    pressable(
        b.child(line(label, if primary { ty::CAPTION_STRONG.family(SANS) } else { SMALL }).color(color)),
        action,
    )
}


fn address_banner(
    t: &Theme,
    repo: &RepositorySummary,
    remote: &str,
    review: &dispatch_agent::engine::AddressReview,
    enabled: bool,
    actions: On<'_, PanelAct>,
) -> El {
    if review.plan == m::RecoveryPlan::ChooseReplacement && !review.choices.is_empty() {
        let selected = repo
            .replacement
            .as_ref()
            .filter(|(name, _)| name == remote)
            .map(|(_, r)| r.as_str());
        let caption = selected.unwrap_or("Choose remote");
        let picker = picker_feedback(row(), t)
            .grow(1.0)
            .shrink()
            .key(format!("replace-{remote}"))
            .role("button")
            .label(caption.to_owned())
            .h(20.0)
            .px(8.0)
            .gap(4.0)
            .radius(4.0)
            .fill(t.surface)
            .stroke(1.0, t.line)
            .items_center()
            .child(
                line(caption, SMALL)
                    .color(if selected.is_some() { t.text } else { t.text_2 })
                    .shrink()
                    .truncate_middle(),
            )
            .child(spacer())
            .child(icon(&icons::CHEVRONS_UP_DOWN, 12.0).color(t.text_2));
        let pick = PanelAct::PickReplacement {
            path: repo.path.clone(),
            removed: remote.into(),
        };
        let confirm = PanelAct::ConfirmReplacement {
            path: repo.path.clone(),
            removed: remote.into(),
        };
        let can_save = enabled && selected.is_some();
        let count = review.branches.len();
        let message = if count == 1 {
            "Choose a replacement for this branch.".to_string()
        } else {
            format!("Choose a replacement for all {count} branches.")
        };
        return col()
            .w_full()
            .px(16.0)
            .pt(9.0)
            .pb(12.0)
            .gap(8.0)
            .fill(t.pull_error.alpha(0.12))
            .child(line(message, TextStyle::new(12.0, 500.0).lh(16.0).family(SANS)).color(t.pull_error))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(if enabled {
                        on(picker, actions, pick)
                    } else {
                        picker.disabled(true)
                    })
                    .child(
                        compact(t, "Confirm", true, true, if can_save { actions(confirm) } else { None })
                            .w(58.0)
                            .disabled(!can_save)
                            .opacity(if can_save { 1.0 } else { 0.4 }),
                    ),
            );
    }
    let mut banner = col()
        .w_full()
        .px(16.0)
        .pt(10.0)
        .pb(12.0)
        .gap(8.0)
        .fill(t.pull_error.alpha(0.12));
    let changed = review.plan == m::RecoveryPlan::ReviewAddress;
    let guidance = if changed {
        "Check the new URL before resuming sync."
    } else if review.plan == m::RecoveryPlan::ChooseReplacement {
        "The remote was removed."
    } else {
        "Couldn’t check this remote."
    };
    banner = banner.child(
        el().pb(1.5)
            .child(line(guidance, TextStyle::new(12.0, 500.0).lh(16.0).family(SANS)).color(t.pull_error)),
    );
    if changed {
        for (label, address) in [("Previous", &review.previous), ("New", &review.current)] {
            if let Some(url) = address {
                banner = banner.child(
                    row()
                        .items_center()
                        .child(line(label, SMALL).color(t.text_2).w(64.0))
                        .child(
                            line(url, TextStyle::new(12.0, 400.0).lh(16.0).family(MONO))
                                .color(t.text)
                                .shrink()
                                .truncate_middle()
                                .help(url.clone()),
                        ),
                );
            }
        }
    }
    let count = review.branches.len();
    let control = if let (true, Some(key), Some(_)) = (changed, &review.key, &review.current) {
        let action = if enabled {
            actions(PanelAct::ApproveAddress {
                path: repo.path.clone(),
                remote: remote.into(),
                reviewed: key.clone(),
            })
        } else {
            None
        };
        compact(t, "Use new URL", true, enabled, action).w(96.0)
    } else {
        compact(
            t,
            "Open Terminal",
            false,
            true,
            actions(PanelAct::OpenTerminal {
                path: repo.path.clone(),
            }),
        )
    };
    banner.child(
        row()
            .w_full()
            .pt(8.0)
            .items_center()
            .child(
                line(
                    format!("{count} {} paused", if count == 1 { "branch" } else { "branches" }),
                    TextStyle::new(12.0, 500.0).lh(16.0).family(SANS),
                )
                .color(t.text_2),
            )
            .child(spacer())
            .child(control),
    )
}

pub(crate) fn recovery_banner(t:&Theme, repo:&RepositorySummary, incident:&crate::view_model::AuthBanner, actions:On<'_,PanelAct>, offline:bool)->El {
    use m::{AuthEvent::*,AuthPhase::*,AuthRoute};
    let terminal=incident.route==AuthRoute::TerminalRequired;
    let busy=matches!(incident.phase,AuthWorking|AuthChecking);
    let name=repo.access.iter().find(|(c,_)|*c!=m::AccessCause::DeniedRemote).map(|(_,remote)|remote.as_str()).unwrap_or(&incident.remote.0);
    let (title,body)=match incident.phase {
        AuthWorking=>("Waiting for authentication",format!("Complete sign-in to resume syncing with {name}.")),
        AuthChecking=>("Checking access",format!("Verifying access to {name}…")),
        AuthStillUnavailable=>("Access still unavailable",format!("Couldn’t authenticate with {name}. Check your credentials in Terminal.")),
        AuthSignInFailed=>("Authentication failed",format!("Couldn’t sign in to {name}. Try again.")),
        _ if incident.cause==m::AccessCause::ExpiredCredential=>("Authentication expired",format!("Restore access to {name}.")),
        _ if terminal=>("Authentication required",format!("Restore access to {name} in Terminal.")),
        _=>("Authentication required",format!("Syncing is paused until you sign in to {name}.")),
    };
    let button=|label:&str,primary:bool,event:m::AuthEvent,width:f32| {
        let disabled=busy || (offline && !primary);
        let base=row().role("button").label(label.to_owned()).h(28.).radius(6.).center();
        let base=if terminal { base.w(width) } else { base.px(12.) };
        let base=if primary {base.fill(t.accent).hover_fill(t.action_hover).press_fill(t.action_pressed)}
            else{secondary_feedback(base.stroke(1.,t.line).fill(t.surface), t)};
        let item=base.child(line(label,NAME.lh(18.)).color(if primary {t.on_accent}else{t.text}));
        if disabled {item.disabled(true).opacity(0.42)} else {
            on(item,actions,PanelAct::RecoverAccess{id:incident.id.clone(),event})
        }
    };
    let controls=if terminal {
        row().gap(8.).child(button(if busy {"Checking…"}else{"Check Access"},false,CheckAccess,120.))
            .child(button("Open Terminal",true,AuthPanelAction,124.))
    }else{
        row().child(button(if busy {"Authenticating…"}else{"Authenticate"},false,AuthPanelAction,124.))
    };
    let tone=if busy{t.text_2}else{t.pull_error};
    let glyph=if busy{&icons::INFO}else{&icons::CIRCLE_X};
    col().w_full().px(16.).pb(16.).child(
        row().w_full().px(12.).pt(12.).pb(16.).gap(8.).radius(8.).fill(tone.alpha(0.12))
            .child(el().pt(1.).child(icon(glyph,16.).color(tone)))
            .child(col().grow(1.).shrink().child(line(title,NAME).color(tone))
                .child(el().pt(6.).w_full().child(rune::text(body).wrap().w_full().font(ty::BODY.family(SANS).lh(17.)).color(t.text)))
                .child(el().pt(if incident.phase == AuthStillUnavailable { 16. } else { 13. }).child(controls))))
}

pub(crate) fn restored_banner(t:&Theme,opacity:f32)->El {
    let success = if t.dark { rune::Color::srgb(0x4E9A5A) } else { t.calm };
    col().w_full().px(16.).pb(16.).opacity(opacity).child(
        row().w_full().h(64.).px(12.).py(12.).gap(8.).radius(8.).fill(success.alpha(0.12))
            .child(el().pt(1.).child(icon(&icons::CIRCLE_CHECK,16.).color(success)))
            .child(col().gap(6.).child(line("Access restored",NAME).color(success))
                .child(line("Syncing now…",ty::BODY.family(SANS)).color(t.text))))
}

fn access_banner(t: &Theme, repo: &RepositorySummary, actions: On<'_, PanelAct>) -> El {
    let (title,guidance)=if let Some((title,body))=remote_problem(repo){(title,body.to_owned())}else{
    let (cause, _) = &repo.access[0];
    let title = match cause {
        m::AccessCause::DeniedRemote => "Permission denied",
        m::AccessCause::ExpiredCredential => "Authentication expired",
        m::AccessCause::MissingCredentials => "Authentication required",
        m::AccessCause::FailedAuthentication => "Authentication failed",
    };
    let names = repo.access.iter().filter(|(kind, _)| kind == cause)
        .map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ");
    let guidance = if *cause == m::AccessCause::DeniedRemote {
        format!("Ask the owner for access to {names}.")
    } else if *cause == m::AccessCause::MissingCredentials {
        format!("Restore access to {names} in Terminal.")
    } else {
        format!("Restore access to {names}.")
    };
    (title,guidance)
    };
    let terminal = on(secondary_feedback(row(), t).role("button").label("Open Terminal").h(28.0).px(12.0)
        .items_center().radius(6.0).stroke(1.0, t.line).fill(t.surface)
        .child(line("Open Terminal", ty::BODY_STRONG.family(SANS)).color(t.text)),
        actions, PanelAct::OpenTerminal { path: repo.path.clone() });
    let content = col().grow(1.0).shrink()
        .child(line(title, NAME).color(t.pull_error))
        .child(el().pt(7.0).child(line(&guidance, ty::BODY.family(SANS)).color(t.text)
            .shrink().truncate_middle().help_when_truncated(guidance.clone())))
        .child(el().pt(14.0).child(terminal));
    col().w_full().px(16.0).pb(16.0).child(
        row().w_full().h(108.0).px(12.0).pt(11.5).gap(8.0).radius(8.0)
            .fill(t.pull_error.alpha(0.12))
            .child(el().pt(1.5).child(icon(&icons::CIRCLE_X, 16.0).color(t.pull_error)))
            .child(content))
}

enum CommitMark { Outgoing, Incoming, Local }

fn commit_badge(t: &Theme, mark: CommitMark, count: impl ToString) -> El {
    // The reference centers each 10 pt arrow in an 8 pt slot to account for its side bearings.
    let (glyph, width) = match mark {
        CommitMark::Outgoing => (&icons::UP, 8.0),
        CommitMark::Incoming => (&icons::DOWN, 8.0),
        CommitMark::Local => (&icons::DRIVE, 10.0),
    };
    row().items_center().gap(4.0).pt(1.0)
        .child(el().size(width, 11.0).pt(1.0).center().child(icon(glyph, 10.0).color(t.text_2).group_press().press_color(t.surface)))
        .child(line(count.to_string(), SMALL).color(t.text_2).group_press().press_color(t.surface))
}

pub(crate) fn branch(t: &Theme, p: &Panel, i: usize, remote: &str, actions: On<'_, PanelAct>) -> El {
    let r = &p.menu.rows[i];
    let c = &p.copy[i];
    let path = r.path.clone();
    let name = r.branch.clone();
    if c.missing_local {
        let mut item = row().key(format!("branch-{}-{name}", path)).w_full().h(60.).px(16.).gap(8.).items_center()
            .child(col().grow(1.).shrink().gap(4.)
                .child(line(&name,BRANCH).color(t.text).truncate_middle().help_when_truncated(name.clone()))
                .child(message(t,"Local branch not found.",false)))
            .child(compact(t,"Stop tracking",false,!p.storage_warning,actions(PanelAct::LeaveAlone { path:path.clone(),branch:name.clone() })))
            .child(control(t,"Open Terminal",&icons::SQUARE_TERMINAL,actions,PanelAct::OpenTerminal {path}));
        if c.flash_opacity > 0. { item = item.fill(t.pull_warning.alpha(0.20 * c.flash_opacity)); }
        return item;
    }
    if let Some(status) = &c.paused_access {
        let recovery = p.repositories.iter().any(|repo|repo.path==path && !repo.recovery.is_empty());
        let mut paused = col().key(format!("branch-{}-{name}", path)).w_full().h(60.0).px(16.0).pt(if recovery {13.0}else{12.0}).gap(if recovery {3.0}else{4.0})
            .child(line(&name, BRANCH).color(t.text).truncate_middle().help_when_truncated(name.clone()))
            .child(line(status, SMALL).color(t.text_2).truncate());
        if c.flash_opacity > 0.0 { paused = paused.fill(t.pull_warning.alpha(0.20 * c.flash_opacity)); }
        return paused;
    }
    if let Some((id,stage,count,last))=&c.transfer {
        return manual(t,p,i,*id,stage,*count,last,actions);
    }
    let phase = c.sync.as_ref();
    let conflict = matches!(phase, Some(ConflictingRemotes));
    let missing =
        matches!(phase, Some(MissingWritable | MissingReadOnly | VerificationWarning | VerificationReadOnly));
    // Keep the existing line metrics on expanded routes and recovery rows.
    let ordinary = c.route.is_none() && c.recovery.is_none() && !missing && !c.confirming_recreation;

    let mut title = row()
        .gap(8.0)
        .items_center()
        .child(line(&name, BRANCH).color(t.text).max_w(256.0).shrink().truncate_middle().help_when_truncated(name.clone()));
    use crate::view_model::Divergence;
    let available = !missing && !conflict && !matches!(phase,Some(Syncing|NeedsAttention{..}));
    if available {
        match r.divergence {
            Divergence::DivergedBy { ahead, behind } if r.status == RepositoryStatus::Diverged => {
                title = title.child(row().gap(4.0)
                    .child(commit_badge(t, CommitMark::Outgoing, ahead))
                    .child(commit_badge(t, CommitMark::Incoming, behind)));
            }
            Divergence::BehindBy { count } if r.status == RepositoryStatus::NeedsPull => {
                title = title.child(commit_badge(t, CommitMark::Incoming, count));
            }
            _ => if let Some(label) = &c.pending_badge {
                match label {
                    m::PendingLabel::ToPush { count } => title = title.child(commit_badge(t, CommitMark::Outgoing, count.0)),
                    m::PendingLabel::LocalOnly { count } => title = title.child(commit_badge(t, CommitMark::Local, count.0)),
                    m::PendingLabel::HidePending => {}
                }
            }
        }
    }
    // Preserve the mono baseline while reserving 4 pt above the timestamp.
    if ordinary {
        title = title.h(16.0).items_start();
    }
    let mut info = col().grow(1.0).shrink()
        .gap(if ordinary || c.route.is_some() { 4.0 } else { 3.0 })
        .child(title);
    if let Some(route) = &c.route {
        let mut routes = col().gap(4.0).pl(12.0).pb(4.0).pt(0.5);
        for text in route.lines() {
            let (caption, endpoint) = ["Pull from ", "Push to "]
                .iter()
                .find_map(|prefix| text.strip_prefix(prefix).map(|end| (prefix.trim(), end)))
                .unwrap_or(("", text));
            routes = routes.child(
                row()
                    .items_center()
                    .child(
                        line(caption, SMALL)
                            .w(56.0)
                            .color(t.text_2),
                    )
                    .child(
                        line(endpoint, SMALL.family(MONO))
                            .color(t.text_2)
                            .shrink()
                            .truncate_middle()
                            .help_when_truncated(endpoint.to_owned()),
                    ),
            );
        }
        info = info.child(routes);
    }
    let schedule = c.schedule.as_deref().unwrap_or_default();
    let (last, next) = schedule.split_once("  ·  ").unwrap_or((schedule, ""));
    let issue = if available && c.recovery.is_none() {
        match r.status {
            RepositoryStatus::Rejected => Some(("Push rejected".into(), "Check for new commits and push access.", true)),
            RepositoryStatus::Blocked => Some(("Pull blocked".into(), "Run git status to check for local changes.", true)),
            RepositoryStatus::Unreachable => {
                let mut title = format!("{remote} unreachable");
                if !next.is_empty() && !p.offline { title.push_str(&format!("  ·  {next}")); }
                Some((title, "Check your connection and repository access.", false))
            }
            _ => None,
        }
    } else { None };
    let paused = matches!(phase, Some(NeedsAttention { .. })) && c.recovery.is_some();
    let extra = issue.is_some() || paused;
    let status = if let Some((cause, advice, error)) = issue {
        col().gap(3.0).child(line(cause, SMALL).color(t.text_2).shrink().truncate_middle())
            .child(message(t, advice, error))
    } else if available && r.status == RepositoryStatus::Diverged && c.recovery.is_none() {
        let title = if last.starts_with("Synced") || last.starts_with("Manually synced") { format!("Diverged  ·  {last}") } else { "Diverged".into() };
        line(title, SMALL).color(t.text_2).shrink().truncate()
    } else if c.confirming_recreation {
        let destination = c.push_target.clone().unwrap_or_else(|| format!("{remote}/{name}"));
        message(t, &format!("Recreate {destination}?"), false)
    } else if let Some((severity, text)) = &c.recovery {
        let (mark, color) = crate::components::recovery_mark(t, severity);
        let hint = row().gap(4.0).items_center().child(mark)
            .child(line(text, SMALL).color(color).shrink().truncate().help(text.clone()));
        if let (true, Some(status), Some(cause)) = (paused, &c.status, &c.detail) {
            let title = format!("{status}  ·  {cause}");
            col().gap(3.0).child(line(&title, SMALL).color(t.text_2).shrink().truncate().help_when_truncated(title))
                .child(hint)
        } else {
            hint
        }
    } else if missing {
        message(t, &format!("Branch missing from {remote}."), false)
    } else if let Some(text) = &c.detail {
        message(t, text, matches!(r.status, RepositoryStatus::Rejected | RepositoryStatus::RemoteGone))
    } else {
        let previous;
        let text = match phase {
            Some(Syncing) if p.repositories.iter().any(|repo| repo.path == r.path && repo.restored > 0.)
                && (last.starts_with("Synced") || last.starts_with("Manually synced")) => {
                previous = format!("Last {}", last.to_lowercase());
                &previous
            }
            Some(Syncing) => "Syncing…",
            Some(WaitingForNetwork) => c.schedule.as_deref().unwrap_or("Offline"),
            _ => c.schedule.as_deref().unwrap_or_else(|| present::status_label(r.status)),
        };
        line(text, SMALL).color(t.text_2).shrink().truncate()
    };
    info = info.child(status);
    let mut b = row()
        .key(format!("branch-{}-{name}", path))
        .w_full()
        .pl(16.0)
        .pr(if missing { 16.0 } else { 10.0 })
        .h((if c.route.is_some() { 96.0 } else { 60.0 }) + if extra {16.0} else {0.0})
        .gap(if r.fix == Fix::OpenTerminal && !missing && !c.confirming_recreation { 0.0 } else { 8.0 })
        .items_center()
        .child(info);
    if c.flash_opacity > 0.0 {
        b = b.fill(t.pull_warning.alpha(0.20 * c.flash_opacity));
    }
    if c.confirming_recreation {
        return b.child(compact(t, "Cancel", false, true, actions(PanelAct::CancelRecreation))).child(compact(
            t,
            "Confirm",
            true,
            true,
            actions(PanelAct::ConfirmRecreation { path, branch: name }),
        ));
    }
    if missing {
        b = b.child(compact(
            t,
            "Stop tracking",
            false,
            true,
            actions(PanelAct::LeaveAlone { path: path.clone(), branch: name.clone() }),
        ));
        if matches!(phase, Some(MissingWritable | VerificationWarning)) {
            let allowed = !p.offline && phase == Some(&MissingWritable);
            b = b.child(compact(
                t,
                "Recreate",
                true,
                allowed,
                if allowed { actions(PanelAct::Recreate { path, branch: name }) } else { None },
            ));
        }
        return b;
    }
    if conflict {
        b = b.child(control(
            t,
            "Open Terminal",
            &icons::SQUARE_TERMINAL,
            actions,
            PanelAct::ResolveConflict { path: path.clone(), branch: name.clone() },
        ));
    } else if r.fix == Fix::OpenTerminal {
        b = b.child(control(
            t,
            "Open Terminal",
            &icons::SQUARE_TERMINAL,
            actions,
            PanelAct::OpenTerminal { path: path.clone() },
        ));
    } else if r.fix == Fix::ChangeRemote {
        b = b.child(on(
            button(t, "Change Remote…", ButtonKind::Secondary, ButtonSize::Small),
            actions,
            PanelAct::ChangeRemote { path: path.clone() },
        ));
    }
    if !conflict || c.manual_recheck {
        b = b.child(if p.offline {
            el().size(32.0, 32.0)
                .center()
                .disabled(true)
                .opacity(0.5)
                .child(icon(&icons::REFRESH_CW, 16.0).color(t.text_2))
        } else {
            match phase {
                Some(Syncing) => el().size(32.0, 32.0).center().disabled(true).child(rotating_sync(t, 16.0)),
                Some(WaitingForNetwork | NeedsAttention { .. }) => el()
                    .size(32.0, 32.0)
                    .center()
                    .disabled(true)
                    .child(icon(&icons::REFRESH_CW, 16.0).color(t.text_3)),
                _ => control(t, "Sync now", &icons::REFRESH_CW, actions, PanelAct::SyncNow { path, branch: name }),
            }
        });
    }
    b
}

fn theme_muted(t: &Theme) -> rune::Color {
    if t.dark { rune::Color::srgb(0x887E95) } else { t.text_3 }
}

fn footer(t: &Theme, actions: On<'_, PanelAct>) -> El {
    let mut brand = *t;
    brand.text_3 = theme_muted(t);
    el().key("panel-brand").w_full().h(32.0).center().child(built_with_buttermilk_with(&brand, actions(PanelAct::Buttermilk)))
}

fn menu(t: &Theme, p: &Panel, actions: On<'_, PanelAct>) -> El {
    let mut list = col().key("panel-menu").w_full();
    for (label, key, act) in [
        ("Add Repository…", "⌘N", PanelAct::AddRepository),
        ("Settings…", "⌘,", PanelAct::Settings),
        ("Quit Dispatch", "⌘Q", PanelAct::Quit),
    ] {
        let item = row()
            .role("menuitem")
            .label(label.to_owned())
            .h(32.0)
            .px(16.0)
            .items_center()
            .justify_between()
            .hover_fill(crate::theme::repository_theme(t).surface_2).press_group().press_fill(t.text_2)
            .child(line(label, ty::BODY.family(SANS)).color(t.text).group_press().press_color(t.surface))
            .child(line(key, ty::BODY.family(SANS)).color(t.text_2).group_press().press_color(t.surface));
        if matches!(p.menu.state, MenuState::NoRepositories) && matches!(act, PanelAct::AddRepository) {
            continue;
        }
        list = list.child(if matches!(act, PanelAct::AddRepository) {
            add_repository(item, p, actions)
        } else {
            on(item, actions, act)
        });
    }
    list
}

#[derive(Default)]
pub struct PanelRows<'a> {
    pub discovery_flash: f32,
    pub drafts: &'a [TrackingDraft],
    pub ignored: Vec<(String, usize, El)>,
    pub stopped: Vec<(String, usize, El)>,
    pub untracked: Vec<El>,
    pub observe_home: Option<fn(El) -> El>,
}

fn pause_banner(t: &Theme) -> El {
    col().w_full().px(16.).pb(16.).child(
        row().w_full().h(64.).px(12.).pt(12.).gap(8.).radius(8.)
            .fill(crate::theme::repository_theme(t).surface_2)
            .child(icon(&icons::PAUSE, 16.).color(t.text_2).a11y_hidden())
            .child(col().grow(1.).gap(6.)
                .child(line("Auto-sync paused", NAME).color(t.text_2))
                .child(line("You can still sync individual branches manually.",
                    ty::BODY.family(SANS).lh(17.)).color(t.text))))
}

fn storage_banner(t:&Theme,empty:bool)->El {
    let words = if empty {"Check available disk space and folder permissions."}
        else {"Pulls are paused. Check disk space and folder permissions. Quitting now may lose unsaved changes."};
    col().w_full().px(16.0).pb(16.0).child(
        row().key("storage-warning").w_full().h(if empty {84.0}else{100.0}).px(12.0).pt(12.0)
            .gap(8.0).radius(8.0).fill(t.pull_error.alpha(0.12))
            .child(el().pt(1.0).child(icon(&icons::CIRCLE_X,16.0).color(t.pull_error)))
            .child(col().grow(1.0).gap(6.0)
                .child(line("Dispatch can’t save changes",NAME).color(t.pull_error))
                .child(rune::text(words).w_full().wrap().font(ty::BODY.family(SANS).lh(17.0)).color(t.text))))
}

fn permission_banner(t: &Theme, notice: NotificationNotice, actions: On<'_, PanelAct>) -> Option<El> {
    let (title, label, width) = match notice {
        NotificationNotice::AllowNotifications => ("Notifications", "Allow", 48.0),
        NotificationNotice::NotificationsOff => ("Notifications are off", "Open Settings", 98.0),
        NotificationNotice::NoNotice => return None,
    };
    let button = on(
        secondary_feedback(row(), t).role("button").label(label).w(width).h(20.0).center().radius(4.0)
            .child(line(label,TextStyle::new(11.0,500.0).lh(14.0).family(SANS)).color(t.accent)),
        actions,PanelAct::Notice(notice),
    );
    let content=col().grow(1.0).pt(1.5).gap(7.0)
        .child(line(title, NAME).color(t.text_2))
        .child(line("Get sync failure alerts.",ty::BODY.family(SANS)).color(t.text));
    Some(col().w_full().px(16.0).pb(16.0).child(
        row().w_full().h(60.0).radius(8.0).fill(crate::theme::repository_theme(t).surface_2).pl(12.0).pr(8.0).gap(8.0).items_center()
            .child(el().pb(18.0).child(icon(&icons::INFO,16.0).color(t.text_2)))
            .child(content).child(button)
    ))
}

pub fn repository_panel(
    theme: &Theme,
    p: &Panel,
    page: &m::PanelPage,
    actions: On<'_, PanelAct>,
    rows: PanelRows<'_>,
) -> El {
    panel_with_update(theme,p,page,actions,rows,(m::UpdateSurface::NoUpdateNotice,String::new()))
}

pub fn panel_with_update(
    theme: &Theme,
    p: &Panel,
    page: &m::PanelPage,
    actions: On<'_, PanelAct>,
    rows: PanelRows<'_>,
    state:(m::UpdateSurface,String),
) -> El {
    let PanelRows { discovery_flash, drafts, ignored, stopped, untracked, observe_home } = rows;
    let mut palette = crate::theme::repository_theme(theme);
    if palette.dark {
        palette.line = rune::Color::srgb(0x493F4D);
        palette.surface_2 = rune::Color::srgb(0x2D2335);
    }
    let t = &palette;
    let mut body = col()
        .key("panel")
        .w(grid::PANEL_WIDTH)
        .radius(12.0)
        .fill(t.surface)
        .stroke(1.0, t.line)
        .clip_rounded(12.0);

    match state.0 {
        m::UpdateSurface::InstallationScreen => return update::installing(body,t),
        m::UpdateSurface::WaitingNotice => return update::waiting(body,t,p,actions),
        _ => {}
    }
    let notice=update::notice(t,&state.0,&state.1,actions);
    if matches!(p.menu.state, MenuState::NoRepositories) {
        body = body
            .child(
                row()
                    .h(44.0)
                    .px(16.0)
                    .gap(8.0)
                    .items_center()
                    .child(icon(&icons::GIT_BRANCH, 20.0).color(t.accent))
                    .child(line("Dispatch", NAME).color(t.text)),
            );
        if let Some(update)=notice {body=body.child(update.key("update-inset"));}
        if p.storage_warning { body=body.child(storage_banner(t,true)); }
        if let Some(banner) = permission_banner(t,p.menu.notice,actions) { body=body.child(banner); }
        return body
            .child(separator(t))
            .child(
                col()
                    .w_full()
                    .h(224.0)
                    .items_center()
                    .pt(24.0)
                    .child(
                        el().size(44.0, 44.0)
                            .radius(12.0)
                            .fill(t.line)
                            .center()
                            .child(icon(&icons::FOLDER_GIT_2, 24.0).color(t.text_2)),
                    )
                    .child(el().pt(16.0).child(line("No repositories yet", TITLE).color(t.text)))
                    .child(el().pt(7.0).child(
                        line(if p.storage_warning {"You can add a repository when"}else{"Add a Git repository and choose which"}, ty::BODY.family(SANS)).color(t.text_2),
                    ))
                    .child(el().pt(4.0).child(line(if p.storage_warning {"Dispatch can save again."}else{"branches to sync."}, ty::BODY.family(SANS)).color(t.text_2)))
                    .child(
                        el().pt(17.0).child(add_repository(
                            row()
                                .role("button")
                                .label("Add Repository…")
                                .h(28.0)
                                .px(12.0)
                                .center()
                                .radius(6.0)
                                .fill(t.accent)
                                .hover_fill(t.action_hover).press_fill(t.action_pressed)
                                .child(line("Add Repository…", NAME).color(t.on_accent)),
                            p,
                            actions,
                        )),
                    ),
            )
            .child(separator(t))
            .child(menu(t, p, actions))
            .child(separator(t))
            .child(footer(t, actions));
    }
    let selected = match page {
        m::PanelPage::PanelDetails { path, .. } => p.repositories.iter().find(|repo| repo.path == path.0),
        _ => None,
    };
    let mut list = col().w_full();
    if let Some(repo) = selected {
        let mut top = row()
            .h(71.0)
            .pl(10.0)
            .pr(16.0)
            .items_center()
            .gap(4.0)
            .child(control(t, "Back to repositories", &icons::CHEVRON_LEFT, actions, PanelAct::Back))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(1.0)
                    .child(line(present::repository_name(&repo.path), TITLE).color(t.text).truncate_middle()
                        .help_when_truncated(present::repository_name(&repo.path).to_owned()))
                    .child(
                        line(present::display_path(&repo.path), SMALL)
                            .color(t.text_2)
                            .truncate_middle()
                            .help(repo.path.clone()),
                    ),
            );
        if p.offline {
            top = top.child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(icon(&icons::CLOUD_OFF, 16.0).color(t.text_2))
                    .child(line("Offline", SMALL).color(t.text_2)),
            );
        }
        body = body.child(top);
        if p.storage_warning { body = body.child(storage_banner(t, false)); }
        if let Some(auth)=&repo.auth && repo.remote_issue.is_none() {
            body=body.child(recovery_banner(t,repo,auth,actions,p.offline));
        } else if !repo.access.is_empty() || repo.remote_issue.is_some() {
            body = body.child(access_banner(t, repo, actions));
        } else if repo.restored>0. && !repo.auto_sync_paused {
            body=body.child(restored_banner(t,repo.restored));
        }
        if repo.auto_sync_paused { body = body.child(pause_banner(t)); }
        body = body.child(separator(t));
        let more = !repo.remotes.is_empty() || !stopped.is_empty() || !untracked.is_empty();
        if let Some(group) = discovery_rows(t, p, repo, actions, PanelRows {
            discovery_flash, drafts, ignored, ..Default::default()
        }, more) {
            list = list.child(group);
        }
        let mut groups = repo.remotes.clone();
        for (name, _, _) in &stopped {
            if !groups.iter().any(|(r, _)| r == name) {
                groups.push((name.clone(), vec![]));
            }
        }
        let mut stopped = stopped;
        for (index, (remote, indices)) in groups.iter().enumerate() {
            // The section bounds push the pinned heading away at the next remote.
            let review = repo.recovery.iter().find(|(name,_)| name==remote).map(|(_,r)|r);
            let title = if let Some(r)=review {
                let changed=r.plan==m::RecoveryPlan::ReviewAddress;
                let status=match r.plan {
                    m::RecoveryPlan::ReviewAddress=>"URL changed",
                    m::RecoveryPlan::WaitForInspection=>"Unavailable",
                    _=>"Removed",
                };
                row().w_full().px(16.0).h(32.0).items_center().gap(8.0).fill(t.surface_2)
                    .child(icon(if changed{&icons::CLOUD}else{&icons::CLOUD_OFF},20.0).color(t.pull_error))
                    .child(line(format!("{remote} · {status}"),ty::CAPTION_STRONG.family(SANS)).color(t.pull_error).shrink().truncate_middle())
            } else {section(t, remote, true)};
            let heading = col().w_full().sticky_top(0.0)
                .child(title.role("heading").label(remote.clone()))
                .child(separator(t));
            let mut group = col().w_full().key(format!("remote-{remote}")).child(heading);
            if let Some(r)=review {
                if r.plan!=m::RecoveryPlan::AddRemoteInTerminal {
                    group=group.child(address_banner(t,repo,remote,r,!p.storage_warning,actions)).child(separator(t));
                }

            }
            let mut rows: Vec<_> = indices.iter().map(|&i| branch(t, p, i, remote, actions)).collect();
            while let Some(index) = stopped.iter().position(|(name, _, _)| name == remote) {
                let (_, at, b) = stopped.remove(index);
                rows.insert(at.min(rows.len()), b);
            }
            if rows.is_empty() && !untracked.is_empty() && review.is_none() {
                group = group.child(row().w_full().px(16.0).h(52.0).items_center()
                    .child(line("No tracked branches", ty::BODY.family(SANS)).color(t.text_2)));
            }
            for (i, b) in rows.into_iter().enumerate() {
                if i > 0 { group = group.child(separator(t)); }
                group = group.child(if review.is_some() {el().w_full().fill(t.pull_error.alpha(0.06)).child(b)} else {b});
            }
            list = list.child(group);
            if index + 1 < groups.len() || !untracked.is_empty() {
                list = list.child(separator(t));
            }
        }
        if !untracked.is_empty() {
            list = list.child(section(t, "Untracked branches", false)).child(separator(t));
            for (i, b) in untracked.into_iter().enumerate() {
                if i > 0 { list = list.child(separator(t)); }
                list = list.child(b);
            }
        }
        // Keep the footer divider fixed even when the last row is offscreen.
        let mut max = if repo.access.is_empty() && repo.remote_issue.is_none() { 492.0 } else { 368.0 };
        if repo.auto_sync_paused || repo.restored > 0. { max -= 80.; }
        if repo.auth.as_ref().is_some_and(|a| a.phase == m::AuthPhase::AuthStillUnavailable) { max -= 20.; }
        body = body.child(list.key("branch-list").max_h(max).scroll(ScrollSpec { stick_bottom: false }))
            .child(separator(t));
    } else {
        body = body.child(header(t, p));
        // Six complete rows and five separators. The footer owns the final line.
        let mut max = 6.0 * 68.0 + 5.0;
        if let Some(update)=notice {body=body.child(update.key("update-inset"));max-=64.;}
        if p.storage_warning {
            body=body.child(storage_banner(t,false));
            max-=116.0;
        }
        if let Some(banner) = permission_banner(t,p.menu.notice,actions) {
            body=body.child(banner);
            max-=76.0;
        }
        body = body.child(separator(t));
        for (index, repo) in p.repositories.iter().enumerate() {
            if index > 0 {
                list = list.child(separator(t));
            }
            list = list.child(repository(t, p, repo, actions));
        }
        let list = list.key("repository-list").max_h(max).scroll(ScrollSpec { stick_bottom: false });
        body = body
            .child(if let Some(observe) = observe_home { observe(list) } else { list })
            .child(separator(t).key("repository-footer-divider"))
            .child(menu(t, p, actions))
            .child(separator(t));
    }
    body.child(footer(t, actions))
}

fn manual(
    t: &Theme,
    p: &Panel,
    i: usize,
    id: u64,
    stage: &dispatch_agent::engine::Transfer,
    count: Option<i32>,
    last: &str,
    actions: On<'_, PanelAct>,
) -> El {
    use dispatch_agent::engine::Transfer::{Pull, Push};
    use m::{ManualPullState as L, ManualPushState as P};
    let r = &p.menu.rows[i];
    let push = matches!(stage, Push(_));
    let failed = matches!(stage, Pull(L::ShowPullFailure) | Push(P::PublicationFailed));
    let offer = match stage {
        Pull(state) => m::manual_pull_actions(state.clone()) == m::ManualPullActions::TerminalAndPull,
        Push(state) => *state == P::OfferPush,
    };
    let cancel = matches!(stage, Pull(L::PullFetching) | Push(P::Publishing));
    let busy = matches!(
        stage,
        Pull(L::PullFetching | L::PullCancelling | L::PullApplying)
            | Push(P::Publishing | P::StoppingPush | P::CheckingPush | P::WaitingToVerify)
    );
    let status = match stage {
        Pull(L::PullFetching) => "Pulling…",
        Push(P::Publishing) => "Pushing…",
        Pull(L::PullCancelling) | Push(P::StoppingPush) => "Cancelling…",
        Pull(L::PullApplying) => "Applying changes…",
        Push(P::CheckingPush) => "Checking remote…",
        Push(P::WaitingToVerify) => "Waiting to verify push",
        Pull(L::ShowPullFailure) => "Pull failed",
        Push(P::PublicationFailed) if p.copy[i].recreating => "Recreation failed",
        Push(P::PublicationFailed) => "Push failed",
        Pull(_) => "Pull required",
        Push(_) => "Local only",
    };
    let arrow = if push { &icons::UP } else { &icons::DOWN };
    let mut title = row().items_center().gap(8.0).child(
        line(&r.branch, BRANCH)
            .color(t.text)
            .shrink()
            .truncate_middle()
            .help_when_truncated(r.branch.clone()),
    );
    if let Some(n) = count.filter(|_| !busy) {
        title = title.child(commit_badge(t, if push { CommitMark::Local } else { CommitMark::Incoming }, n));
    }
    if !failed { title = title.h(16.0).items_start(); }
    let mut detail = row().items_center().gap(8.0);
    if busy && !p.offline {
        detail = detail.child(rotating_sync(t, 12.0));
    }
    let label = if busy || failed || last.is_empty() {
        status.into()
    } else {
        format!("{status}  ·  {last}")
    };
    let mut info = col()
        .grow(1.0)
        .shrink()
        .gap(if failed { 3.0 } else { 4.0 })
        .child(title)
        .child(detail.child(line(&label, SMALL).color(t.text_2).shrink().truncate()));
    if failed {
        info = info.child(message(
            t,
            if p.copy[i].recreating {
                "Couldn’t recreate branch. Open Terminal to resolve."
            } else if push {
                "Can’t push. Open Terminal to resolve."
            } else {
                "Can’t pull. Open Terminal to resolve."
            },
            true,
        ));
    }
    let mut b = row()
        .key(format!("branch-{}-{}", r.path, r.branch))
        .w_full()
        .pl(16.0)
        .pr(10.0)
        .h(if failed { 76.0 } else { 60.0 })
        .items_center()
        .child(info);
    let flash = p.copy[i].flash_opacity;
    if flash > 0.0 {
        b = b.fill(t.pull_warning.alpha(0.20 * flash));
    }
    let disabled = |glyph: &'static Icon, label: &str| {
        el().size(32.0, 32.0)
            .center()
            .role("button")
            .label(label.to_owned())
            .help(label.to_owned())
            .disabled(true)
            .opacity(0.4)
            .child(icon(glyph, 16.0).color(t.text_2))
    };
    if p.offline {
        return b.child(disabled(&icons::REFRESH_CW, "Offline"));
    }
    b = b.child(if busy {
        disabled(&icons::SQUARE_TERMINAL, "Open Terminal")
    } else {
        control(
            t,
            "Open Terminal",
            &icons::SQUARE_TERMINAL,
            actions,
            PanelAct::OpenTerminal { path: r.path.clone() },
        )
    });
    let act = PanelAct::Transfer {
        path: r.path.clone(),
        branch: r.branch.clone(),
        id,
        cancel,
    };
    if cancel {
        b.child(control(t, "Cancel transfer", &icons::CANCEL_TRANSFER, actions, act))
    } else if busy {
        b.child(disabled(&icons::CANCEL_TRANSFER, "Cancel transfer"))
    } else if failed {
        b.child(disabled(if p.copy[i].recreating { &icons::REFRESH_CW } else { arrow }, status))
    } else if offer {
        b.child(control(
            t,
            if push { "Push now" } else { "Pull now" },
            arrow,
            actions,
            act,
        ))
    } else {
        b
    }
}

pub fn readonly_sample(t: &Theme, panel:&Panel, actions: On<'_, PanelAct>) -> El {
    let palette=crate::theme::repository_theme(t);
    branch(&palette,panel,1,"origin",actions).fill(palette.surface).radius(8.0)
}

pub fn discovery_rows(
    t: &Theme,
    p: &Panel,
    repo: &RepositorySummary,
    actions: On<'_, PanelAct>,
    rows: PanelRows<'_>,
    more: bool,
) -> Option<El> {
    let PanelRows {
        discovery_flash,
        drafts,
        ignored,
        ..
    } = rows;
    let new: Vec<_> = p
        .menu
        .new_branches
        .iter()
        .filter(|b| b.path == repo.path)
        .collect();
    let mut entries: Vec<_> = new.iter().map(|b| Ok(*b)).collect();
    for (path, index, item) in ignored {
        if path == repo.path {
            entries.insert(index.min(entries.len()), Err(item));
        }
    }
    if entries.is_empty() {
        return None;
    }
    let mut discoveries = col()
        .w_full()
        .fill(t.pull_warning.alpha(0.20 * discovery_flash))
        .child(
            row()
                .px(16.0)
                .h(32.0)
                .gap(8.0)
                .items_center()
                .fill(t.surface_2.mix(t.pull_warning, 0.05 * discovery_flash))
                .child(icon(&icons::GIT_BRANCH, 20.0).color(t.text_2))
                .child(line("New branches", ty::CAPTION_STRONG.family(SANS)).color(t.text_2))
                .child(spacer())
                .child(
                    line(
                        if new.is_empty() {
                            String::new()
                        } else {
                            new.len().to_string()
                        },
                        SMALL,
                    )
                    .color(t.text_2),
                ),
        )
        .child(separator(t));
    let new_count = entries.len();
    for (i, entry) in entries.into_iter().enumerate() {
        let b = match entry {
            Ok(b) => b,
            Err(item) => {
                discoveries = discoveries.child(item);
                if i + 1 < new_count || more {
                    discoveries = discoveries.child(separator(t));
                }
                continue;
            }
        };
        let draft = drafts
            .iter()
            .filter(|_| repo.remote_issue.is_none())
            .find(|d| {
                d.path == b.path
                    && d.branch == b.branch
                    && (!d.remotes.is_empty() || d.selected.is_some())
            });
        let paused = p.decisions_paused;
        let name = line(&b.branch, BRANCH)
            .color(t.text)
            .shrink()
            .truncate_middle()
            .help_when_truncated(b.branch.clone());
        let mut title = row()
            .h(20.0)
            .w_full()
            .gap(8.0)
            .items_center()
            .child(el().size(6.0, 6.0).radius(3.0).fill(t.accent))
            .child(name)
            .child(spacer());
        let item = if let Some(d) = draft {
            let busy = matches!(d.state, m::InboxDraft::RequestTracking { .. });
            let removed = matches!(d.state, m::InboxDraft::RemovedRemote { .. });
            let failed = matches!(d.state, m::InboxDraft::SaveFailed { .. });
            let enabled = !paused && !busy && !removed && d.selected.is_some();
            let error = if removed {
                Some("Remote removed. Choose another remote.")
            } else if failed {
                Some("Couldn’t save tracking settings. Try again.")
            } else if d.lookup_failed {
                Some("Couldn’t check remotes. Try again.")
            } else {
                None
            };
            title = title
                .child(
                    inbox_control(
                        t,
                        "Cancel",
                        false,
                        !busy,
                        if busy {
                            None
                        } else {
                            actions(PanelAct::CancelTracking(d.id))
                        },
                    )
                    .w(54.0),
                )
                .child(
                    inbox_control(
                        t,
                        if failed || d.lookup_failed {
                            "Retry"
                        } else {
                            "Confirm"
                        },
                        true,
                        enabled,
                        if enabled {
                            actions(PanelAct::ConfirmTracking(d.id))
                        } else {
                            None
                        },
                    )
                    .w(58.0),
                );
            let value = d.selected.as_deref().unwrap_or("Choose remote");
            let caption = d
                .selected
                .as_ref()
                .map_or_else(|| value.to_owned(), |r| format!("Remote: {r}"));
            let picker = picker_feedback(row(), t)
                .key(track_key(&b.path, &b.branch))
                .role("button")
                .label(value.to_owned())
                .h(20.0)
                .w(132.0)
                .px(8.0)
                .gap(4.0)
                .radius(4.0)
                .stroke(1.0, t.line)
                .items_center()
                .child(
                    line(caption, SMALL)
                        .color(t.text)
                        .shrink()
                        .truncate_middle(),
                )
                .child(spacer())
                .child(icon(&icons::CHEVRONS_UP_DOWN, 12.0).color(t.text_2));
            let item = col()
                .h(if error.is_some() { 102.0 } else { 80.0 })
                .px(16.0)
                .pt(if error.is_some() { 15.5 } else { 15.0 })
                .gap(8.0)
                .child(title)
                .child(row().pl(14.0).child(if paused || busy {
                    picker.disabled(true)
                } else {
                    on(picker, actions, PanelAct::PickDestination(d.id))
                }));
            if let Some(text) = error {
                item.child(row().mt(-1.0).pl(14.0).child(message(t, text, true)))
            } else {
                item
            }
        } else {
            let act = |choice| if paused { None } else { actions(choice) };
            title = title.child(
                inbox_control(
                    t,
                    "Ignore",
                    false,
                    !paused,
                    act(PanelAct::LeaveAlone {
                        path: b.path.clone(),
                        branch: b.branch.clone(),
                    }),
                )
                .w(54.0),
            );
            if repo.remote_issue.is_none() {
                title = title.child(
                    inbox_control(
                        t,
                        "Track",
                        true,
                        !paused,
                        act(PanelAct::Track {
                            path: b.path.clone(),
                            branch: b.branch.clone(),
                        }),
                    )
                    .w(58.0)
                    .key(track_key(&b.path, &b.branch)),
                );
            }
            col().h(52.0).pt(16.0).px(16.0).child(title)
        };
        let item = if paused {
            item.help("Track and Ignore are unavailable because Dispatch can’t save changes.")
        } else {
            item
        };
        discoveries = discoveries.child(item);
        if i + 1 < new_count || more {
            discoveries = discoveries.child(separator(t));
        }
    }
    Some(discoveries)
}

fn inbox_control(
    t: &Theme,
    label: &str,
    primary: bool,
    enabled: bool,
    action: Option<TxHandler>,
) -> El {
    if enabled {
        return compact(t, label, primary, true, action);
    }
    compact(t, label, primary, true, None)
        .opacity(0.4)
        .disabled(true)
}
