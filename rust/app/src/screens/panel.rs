//! The panel that drops from the menu-bar icon.

use rune::{El, TxHandler, col, el, icon, row, TextStyle};

use crate::components::*;
use crate::icons;
use crate::present;
use crate::theme::{Stroke, Theme, elevation, grid, radius, ty};
use crate::screens::On;
use crate::view_model::{MenuState, NotificationNotice, Panel, RowCopy};

/// What the person can do in the panel. The shell turns each into a press handler; snapshots
/// turn none, leaving the panel inert.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAct {
    Update(dispatch::UpdateEvent),
    PickReplacement {path:String, removed:String},
    ConfirmReplacement {path:String, removed:String},
    ApproveAddress { path:String, remote:String, reviewed:dispatch::AddressKey },
    RecoverAccess {id:String,event:dispatch::AuthEvent},
    OpenRepository(String),
    ResolveConflict { path:String, branch:String },
    Back,
    AddRepository,
    Settings,
    Quit,
    /// The notifications notice's action: Allow, or Open Settings.
    Notice(NotificationNotice),
    CancelRecreation,
    ConfirmRecreation { path: String, branch: String },
    Recreate { path: String, branch: String },
    Transfer { path:String, branch:String, id:u64, cancel:bool },
    SyncNow { path: String, branch: String },
    OpenTerminal { path: String },
    ChangeRemote { path: String },
    Track { path: String, branch: String },
    PickDestination(u64),
    CancelTracking(u64),
    ConfirmTracking(u64),
    LeaveAlone { path: String, branch: String },
    /// "Built with Buttermilk", a link to Buttermilk's page.
    Buttermilk,
}

fn on(e: El, on: On<'_, PanelAct>, act: PanelAct) -> El {
    pressable(e, on(act))
}

fn add_repository(control: El, p: &Panel, actions: On<'_, PanelAct>) -> El {
    if p.can_add_repository {
        on(control, actions, PanelAct::AddRepository)
    } else {
        control.disabled(true).opacity(0.4)
    }
}

mod current;
pub(crate) use current::{branch,repository,section,recovery_banner,restored_banner};
pub use current::{panel_with_update,inactive_branch,discovery_rows,repository_panel,PanelRows,readonly_sample};

/// Original 360 pt comparison scenes, kept for the original reference suite.
pub fn panel(t: &Theme, p: &Panel, actions: On<'_, PanelAct>) -> El {
    panel_with_tracking(t, p, actions, &[], vec![], vec![])
}

pub struct TrackingDraft {
    pub state: dispatch::InboxDraft,
    pub lookup_failed: bool,
    pub id: u64,
    pub path: String,
    pub branch: String,
    pub remotes: Vec<String>,
    pub selected: Option<String>,
}

pub fn tracking_choice(t: &Theme, draft: &TrackingDraft, paused: bool, actions: On<'_, PanelAct>) -> El {
    let t = &crate::theme::repository_theme(t);
    let compact = |label: &str| row().role("button").label(label.to_owned())
        .h(20.0).px(8.0).items_center().radius(4.0).stroke(1.0, t.control_line);
    let label = |value: &str| line(value.to_owned(), TextStyle::new(11.0, 500.0).lh(14.0));
    let name = line(draft.branch.clone(), TextStyle::new(13.0, 400.0).lh(17.0).mono()).color(t.text).truncate_middle();
    let value = draft.selected.as_deref().unwrap_or("Choose remote");
    let picker = compact(value).key(track_key(&draft.path, &draft.branch)).w(132.0).gap(4.0)
        .child(label(value).color(if draft.selected.is_some() { t.text } else { t.text_2 }).shrink().truncate_middle())
        .child(spacer())
        .child(icon(&icons::CHEVRONS_UP_DOWN, 12.0).color(t.text_2).a11y_hidden());
    let cancel = compact("Cancel").child(label("Cancel").color(t.text));
    let confirm = compact("Confirm").child(label("Confirm").color(t.text));
    let confirm = if !paused && draft.selected.is_some() {
        on(confirm, actions, PanelAct::ConfirmTracking(draft.id))
    } else {
        confirm.disabled(true).opacity(0.4)
    };
    col().w_full().gap(18.0).padding(16.0).fill(t.surface)
        .child(col().w_full().gap(4.0)
            .child(if paused { name.help("Tracking is unavailable until Dispatch can save changes.") } else { name })
            .child(line(format!("New branch in {}", present::repository_name(&draft.path)), ty::CAPTION_PARAGRAPH).color(t.text_2).truncate()))
        .child(row().w_full().items_center().gap(8.0)
            .child(on(picker, actions, PanelAct::PickDestination(draft.id)))
            .child(spacer())
            .child(on(cancel, actions, PanelAct::CancelTracking(draft.id)))
            .child(confirm))
}

pub fn panel_with_tracking(t: &Theme, p: &Panel, actions: On<'_, PanelAct>, drafts: &[TrackingDraft], stopped: Vec<(usize, El)>, untracked: Vec<El>) -> El {
    let menu = &p.menu;
    let mut body = col()
        .key("panel")
        .w(grid::LEGACY_PANEL_WIDTH)
        .radius(radius::LG)
        .fill(t.surface)
        .stroke(1.0, t.line)
        .clip_rounded(radius::LG);
    let raised = |content| elevation::panel(col().w(grid::LEGACY_PANEL_WIDTH).radius(radius::LG).fill(t.surface).child(content));
    if p.storage_warning { body = body.child(storage_notice(t)); }

    let MenuState::SomeRepositories { tone } = menu.state else {
        return raised(empty_panel(t, body, p, actions));
    };

    body = body.child(panel_header_with_priority(
        t,
        (!menu.rows.is_empty()).then_some(tone),
        &present::overall(p),
        &present::counts(p.repository_count, p.branch_count),
        p.remote_attention.as_ref(),
    ));
    if let Some(notice) = notification_notice(t, menu.notice, actions(PanelAct::Notice(menu.notice))) {
        body = body.child(col().w_full().px(grid::PANEL_MARGIN).pb(10.0).child(notice));
    }
    body = body.child(separator(t));

    let default_copy = RowCopy::default();
    let mut rows: Vec<El> = menu.rows.iter().enumerate().map(|(i, r)| {
        let (path, branch) = (r.path.clone(), r.branch.clone());
        let row_actions = RowActions {
            stop_tracking: actions(PanelAct::LeaveAlone { path: path.clone(), branch: branch.clone() }),
            recreate: actions(PanelAct::Recreate { path: path.clone(), branch: branch.clone() }),
            sync_now: actions(PanelAct::SyncNow { path: path.clone(), branch: branch.clone() }),
            open_terminal: actions(PanelAct::OpenTerminal { path: path.clone() }),
            change_remote: actions(PanelAct::ChangeRemote { path: path.clone() }),
            highlight: p.highlight.as_ref().is_some_and(|(p, b)| *p == path && *b == branch),
        };
        branch_row_with(t, r, p.copy.get(i).unwrap_or(&default_copy), p.now, row_actions)
    }).collect();
    for (index, row) in stopped {
        rows.insert(index.min(rows.len()), row);
    }
    body = body.child(col().w_full().gap(2.0).px(grid::PANEL_MARGIN).py(6.0).children(rows));

    if !menu.new_branches.is_empty() {
        let inset_row = |child| col().w_full().px(22.0).child(child);
        let label = if menu.new_branches.len() == 1 { "New branch found" } else { "New branches found" };
        let hint = match p.ask_at {
            Some(at) => format!("Not pushed until you choose. If it's still here, you'll be asked at {}.", present::clock(at)),
            None => "Not pushed until you choose.".to_owned(),
        };
        body = body.child(separator(t)).child(
            col()
                .w_full()
                .gap(8.0)
                .pt(10.0)
                .pb(12.0)
                .child(inset_row(section_label(t, label)))
                .children(menu.new_branches.iter().map(|b| {
                    let (path, branch) = (b.path.clone(), b.branch.clone());
                    if let Some(draft) = drafts.iter().find(|d| d.path == path && d.branch == branch && !d.remotes.is_empty()) {
                        return tracking_choice(t, draft, p.decisions_paused, actions);
                    }
                    inset_row(new_branch_row_with(
                        t,
                        b,
                        p.decisions_paused,
                        actions(PanelAct::Track { path: path.clone(), branch: branch.clone() }),
                        actions(PanelAct::LeaveAlone { path, branch }),
                    ))
                }))
                .child(inset_row(rune::text(hint).wrap().font(ty::CAPTION).color(t.text_3))),
        );
    }

    if !untracked.is_empty() {
        body = body.child(separator(t)).child(col().w_full().padding(16.0).gap(8.0)
            .child(section_label(t, "Untracked branches")).children(untracked));
    }

    raised(body.child(separator(t))
        .child(
            col()
                .w_full()
                .padding(6.0)
                .child(add_repository(menu_item(t, "Add Repository…", "⌘N"), p, actions))
                .child(on(menu_item(t, "Settings…", "⌘,"), actions, PanelAct::Settings))
                .child(on(menu_item(t, "Quit Dispatch", "⌘Q"), actions, PanelAct::Quit)),
        )
        .child(separator(t))
        .child(brand_strip(t, actions)))
}

fn empty_panel(t: &Theme, body: El, p: &Panel, actions: On<'_, PanelAct>) -> El {
    body.child(
        col()
            .w_full()
            .gap(2.0)
            .pt(14.0)
            .px(16.0)
            .pb(12.0)
            .child(line("No repositories yet", ty::HEADLINE).color(t.text))
            .child(line("Add a folder to start syncing it.", ty::CAPTION).color(t.text_2)),
    )
    .child(separator(t))
    .child(
        col()
            .w_full()
            .gap(12.0)
            .py(28.0)
            .px(40.0)
            .items_center()
            .child(
                el().size(40.0, 40.0)
                    .radius(radius::MD)
                    .fill(t.surface_2)
                    .center()
                    .child(icon(&icons::FOLDER_GIT_2, 20.0).color(t.text_2)),
            )
            .child(centred_paragraph(
                t,
                "Dispatch pushes your commits and pulls the remote's on a schedule. It never commits, merges or rebases for you.",
            ))
            .child(add_repository(button(t, "Add Repository…", ButtonKind::Primary, ButtonSize::Regular), p, actions)),
    )
    .child(separator(t))
    .child(
        col()
            .w_full()
            .padding(6.0)
            .child(on(menu_item(t, "Settings…", "⌘,"), actions, PanelAct::Settings))
            .child(on(menu_item(t, "Quit Dispatch", "⌘Q"), actions, PanelAct::Quit)),
    )
    .child(separator(t))
    .child(brand_strip(t, actions))
}

fn brand_strip(t: &Theme, actions: On<'_, PanelAct>) -> El {
    el().w_full().h(32.0).center().child(built_with_buttermilk_with(t, actions(PanelAct::Buttermilk)))
}

fn notification_notice(t: &Theme, notice: NotificationNotice, on_action: Option<TxHandler>) -> Option<El> {
    match notice {
        NotificationNotice::NoNotice => None,
        NotificationNotice::NotificationsOff => Some(crate::components::notice_with(
            t,
            NoticeContent {
                icon: &icons::BELL_OFF,
                icon_color: t.text_2,
                title: "Notifications are off",
                body: "Failures only show here.",
                action: Some("Open Settings"),
            },
            on_action,
        )),
        NotificationNotice::AllowNotifications => Some(crate::components::notice_with(
            t,
            NoticeContent {
                icon: &icons::BELL,
                icon_color: t.text_2,
                title: "Get told when a sync fails",
                body: "Allow notifications to hear about failures.",
                action: Some("Allow"),
            },
            on_action,
        )),
    }
}
