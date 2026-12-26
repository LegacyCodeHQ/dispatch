use crate::{
    components::*,
    screens::On,
    theme::{Stroke, Theme, grid, ty},
};
use dispatch::{self as m, BranchChoice, SetupButton as B, SetupPage as Page};
use dispatch_agent::engine::{Setup, SetupFailure};
use rune::{Color, El, Family, ScrollSpec, col, icon, row, text};

#[derive(Clone, Copy)]
pub enum Act {
    Clear,
    Choose,
    Toggle(usize),
    Destination(usize),
    Back,
    Skip,
    Cancel,
    Next,
}

pub struct Review {
    pub setup: Setup,
    pub saving: Option<u64>,
    pub storage_notice_seen: bool,
    pub failure: Option<SetupFailure>,
    pub index: usize,
    pub pages: Vec<Page>,
    pub query: rune::TextEdit,
    retained: Option<(String, Vec<usize>)>,
}

impl Review {
    pub fn new(setup: Setup) -> Self {
        let pages = setup.plan(Page::AssignPage).pages.0;
        Self {
            setup,
            saving: None,
            storage_notice_seen: false,
            failure: None,
            index: 0,
            pages,
            query: Default::default(),
            retained: None,
        }
    }

    pub fn shown(&self, plan: &m::SetupPlan) -> Vec<usize> {
        let query = &self.query.text;
        if let Some((previous, order)) = &self.retained
            && previous == query
        {
            return order.clone();
        }
        let needle = query.to_ascii_lowercase();
        let mut pinned = Vec::new();
        let mut matches = Vec::new();
        for (index, row) in plan.visible.0.iter().enumerate() {
            if row.choice != BranchChoice::IgnoreBranch {
                pinned.push(index);
            } else if row.branch.0.to_ascii_lowercase().contains(&needle) {
                matches.push(index);
            }
        }
        pinned.extend(matches);
        pinned
    }

    pub fn freeze(&mut self, plan: &m::SetupPlan) {
        if !self.query.text.is_empty() {
            self.retained = Some((self.query.text.clone(), self.shown(plan)));
        }
    }

    pub fn clear(&mut self) {
        self.retained = None;
        self.query = Default::default();
    }

    pub fn page(&self) -> Page {
        self.pages[self.index].clone()
    }
    pub fn plan(&self) -> m::SetupPlan {
        self.setup.plan(self.page())
    }
    pub fn skip_available(&self) -> bool {
        self.setup.draft().remotes.0.len() > 1 && self.page() != Page::SummaryPage
    }
}

static CLOUD: rune::Icon = rune::Icon {
    name: "remote-cloud",
    view: 24.0,
    body: r#"<path d="M7 19a7 7 0 1 1 7-9 5 5 0 1 1 2 9Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#,
};
const SANS: Family = Family::Named("Public Sans");
const MONO: Family = Family::Named("JetBrains Mono");

fn current(t: &Theme) -> El {
    row()
        .px(4.0)
        .py(2.0)
        .radius(4.0)
        .fill(t.surface_2)
        .child(line("Current", ty::CAPTION.family(SANS)).color(t.text_2))
}

fn branch_label(
    t: &Theme,
    local: &m::Branch,
    active: &m::Branch,
    needle: &str,
) -> El {
    let spans = if needle.is_empty() {
        vec![]
    } else {
        local
            .0
            .to_ascii_lowercase()
            .match_indices(needle)
            .map(|(start, _)| {
                rune::Span::new(start, start + needle.len())
                    .bg(if t.dark { Color::srgb(0x504640) } else { t.accent_wash }, 1.0)
            })
            .collect()
    };
    let font = ty::BODY.family(MONO);
    let mut label = row().items_center().gap(9.0).shrink().child(
        rune::rich(local.0.clone(), spans)
            .font(font)
            .color(t.text)
            .truncate()
            .shrink(),
    );
    if local == active {
        label = label.child(current(t));
    }
    label
}

fn details(t: &Theme, [pull, push]: [String; 2], compact: bool) -> El {
    let h = if compact { 16.0 } else { 20.0 };
    let mut lines = col().pl(52.0).h(h * 2.0).pt(if compact { 2.5 } else { 0.5 });
    for (label, endpoint) in [("Pull from", pull), ("Push to", push)] {
        lines = lines.child(
            row()
                .h(h)
                .items_center()
                .child(line(label, ty::CAPTION.family(SANS)).w(60.0).color(t.text_2))
                .child(
                    line(
                        endpoint,
                        ty::CAPTION.family(MONO),
                    )
                    .color(t.text_2)
                    .truncate()
                    .shrink(),
                ),
        );
    }
    lines
}

fn address(t: &Theme, review: &Review, remote: &m::Remote, status: Option<&str>) -> El {
    let muted = status.is_some();
    let mut r = row()
        .h(28.0)
        .pt(1.0)
        .w_full()
        .pl(11.0)
        .items_center()
        .gap(8.0)
        .child(row().pr(2.0).child(icon(&CLOUD, 19.0).color(t.text_2)))
        .child(
            line(
                remote.0.clone(),
                if muted { ty::BODY } else { ty::BODY_STRONG }.family(SANS),
            )
            .color(if muted { t.text_2 } else { t.text })
            .truncate()
            .shrink(),
        );
    if let Some(value) = review.setup.address(remote) {
        r = r.child(
            row().pl(if muted { 1.5 } else { 0.0 }).shrink().child(
                text(format!("·   {value}"))
                    .font(if muted { ty::CAPTION } else { ty::BODY }.family(SANS))
                    .color(t.text_2)
                    .truncate()
                    .shrink(),
            ),
        );
    }
    if let Some(status) = status {
        r = r
            .child(spacer())
            .child(
                row()
                    .px(4.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(t.surface_2)
                    .child(line(status, ty::CAPTION.family(SANS)).color(t.text_2)),
            )
            .pr(12.0);
    }
    r
}

fn summary(t: &Theme, review: &Review, plan: &m::SetupPlan) -> El {
    let mut list = col().w_full().gap(4.0);
    for group in &plan.summary.0 {
        if group.status != m::GroupStatus::HasChosen {
            let status = if matches!(&review.failure, Some(SetupFailure::Removed(remote)) if remote == &group.remote) {
                "-"
            } else if group.status == m::GroupStatus::SkippedGroup {
                "Skipped"
            } else {
                "No branches"
            };
            list = list.child(address(t, review, &group.remote, Some(status)));
            continue;
        }
        let mut card = col()
            .w_full()
            .pt(6.0)
            .pb(10.0)
            .radius(8.0)
            .fill(if t.dark { Color::srgb(0x261B2F) } else { t.surface_2 })
            .child(address(t, review, &group.remote, None))
            .child(rune::el().h(4.0));
        for route in &group.routes.0 {
            card = card.child(
                row()
                    .pl(28.0)
                    .h(24.0)
                    .items_center()
                    .gap(8.0)
                    .child(rune::el().size(4.0, 4.0).radius(2.0).fill(t.text_2))
                    .child(branch_label(
                        t,
                        &route.branch,
                        review.setup.current(),
                        "",
                    )),
            );
            if let Some(labels) = crate::from_model::route_labels(&route.pull, &route.push, &route.branch.0) {
                card = card.child(details(t, labels, false));
            }
        }
        list = list.child(
            col()
                .pb(if group.remote == plan.summary.0.last().unwrap().remote {
                    0.0
                } else {
                    4.0
                })
                .child(card),
        );
    }
    list.max_h(324.0).scroll(ScrollSpec { stick_bottom: false })
}

fn destination(t: &Theme, value: &str, i: usize) -> El {
    row()
        .role("button")
        .label(value.to_owned())
        .key(format!("destination-{i}"))
        .w(132.0)
        .h(24.0)
        .px(8.0)
        .items_center()
        .radius(6.0)
        .stroke(1.0, t.control_line)
        .child(line(value, ty::BODY.family(SANS)).color(t.text).truncate().shrink())
        .child(spacer())
        .child(icon(&crate::icons::CHEVRONS_UP_DOWN, 12.0).color(t.text_2))
}

pub fn view<S: 'static>(
    t: &Theme,
    review: &Review,
    can_add: bool,
    edit: fn(&mut S) -> Option<&mut rune::TextEdit>,
    on: On<'_, Act>,
) -> El {
    let t = &crate::theme::repository_theme(t);
    let plan = review.plan();
    let page = review.page();
    let remotes = &review.setup.draft().remotes.0;
    let action = |name, kind, act| {
        pressable(
            styled_button(t, name, kind, ButtonSize::Regular, ty::BODY_STRONG.family(SANS)),
            on(act),
        )
    };
    let heading = |name: &str| line(name, ty::BODY_MEDIUM.family(Family::Named("Public Sans"))).color(t.text);
    let path = &review.setup.path().0;
    let title = if page == Page::SummaryPage {
        "Summary"
    } else {
        "Add Repository"
    };
    let mut body = col()
        .w(grid::SHEET_WIDTH)
        .px(24.0)
        .pt(25.5)
        .pb(24.0)
        .gap(22.5)
        .radius(12.0)
        .fill(t.surface)
        .child(line(title, ty::TITLE.tracking(0.0).family(Family::Named("Public Sans"))).color(t.text));
    if !can_add || review.storage_notice_seen {
        body = body.px(16.0).pt(13.5).pb(12.0).gap(18.5);
    }
    if !can_add {
        body = body.child(repository_notice(
            t, "Dispatch can’t save changes".into(), "Check available disk space and folder permissions.", false,
        ).mt(-0.5).key("storage-warning"));
    }
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    let display_path = crate::present::display_path(path);
    let long = plan.visible.0.len() > 8;
    let assign = page == Page::AssignPage;
    let multi = plan.visible.0.len() > 1;
    let section_gap = 17.0;
    let mut contents = col().w_full().pl(8.0).gap(6.5).child(heading("Repository")).child(
        row()
            .w_full()
            .items_center()
            .gap(10.0)
            .pr(4.0)
            .pl(12.0)
            .child(row().pr(2.0).child(icon(&crate::icons::FOLDER, 16.0).color(t.text_2)))
            .child(
                line(name, ty::BODY_STRONG.family(SANS)).color(t.text)
                    .max_w(150.).truncate_middle().help_when_truncated(name.to_owned()),
            )
            .child(line("·", ty::BODY.family(SANS)).color(t.text_2))
            .child(
                text(display_path.clone())
                    .font(ty::BODY.family(Family::Named("Public Sans")))
                    .color(t.text_2)
                    .w(0.).grow(1.).truncate_middle().help_when_truncated(display_path),
            )
            .child(action("Change…", ButtonKind::Quiet, Act::Choose)),
    );
    if page == Page::SummaryPage {
        contents = contents
            .child(row().pt(section_gap).child(heading("Remotes")))
            .child(row().pt(2.0).child(summary(t, review, &plan)));
    } else {
        let mut list = col()
            .key(format!("branches-{}-{}", review.index, review.query.text))
            .w_full()
            .gap(4.0);
        if let Page::RemotePage { remote } = &page {
            let count = review
                .pages
                .iter()
                .filter(|p| matches!(p, Page::RemotePage { .. }))
                .count();
            let mut label = row().pt(section_gap).gap(4.0).child(heading("Remote"));
            if count > 1 {
                label = label.child(
                    line(
                        format!("· {}/{count}", review.index + 1),
                        ty::BODY.family(Family::Named("Public Sans")),
                    )
                    .color(t.text_2),
                );
            }
            contents = contents.child(label).child(address(t, review, remote, None));
        }
        let label = match &page {
            Page::AssignPage if remotes.len() == 1 => format!("Unassigned branches ({})", remotes[0].0),
            Page::AssignPage => "Unassigned branches".into(),
            _ => "Branches to sync".into(),
        };
        let selected = plan
            .visible
            .0
            .iter()
            .filter(|r| r.choice != BranchChoice::IgnoreBranch)
            .count();
        let shown = review.shown(&plan);
        let mut header = row()
            .pt(section_gap)
            .w_full()
            .items_center()
            .child(heading(&label))
            .child(spacer());
        let needle = review.query.text.to_ascii_lowercase();
        if !shown.is_empty() && plan.visible.0.len() > 1 {
            let count = if needle.is_empty() {
                format!("{selected} of {} selected", plan.visible.0.len())
            } else {
                format!("{selected} selected · {} shown", shown.len())
            };
            header = header.child(line(count, ty::BODY.family(Family::Named("Public Sans"))).color(t.text_2));
        }
        let mut section = col().w_full().child(header);
        if plan.visible.0.len() > 8 {
            static SEARCH: rune::Icon = rune::Icon {
                name: "search-branches",
                view: 24.0,
                body: r#"<circle cx="11" cy="11" r="8" fill="none" stroke="currentColor" stroke-width="2"/><path d="m17 17 5 5" stroke="currentColor" stroke-width="2"/>"#,
            };
            let mut search = row()
                .h(34.0)
                .px(8.0)
                .items_center()
                .w_full()
                .gap(8.0)
                .radius(4.0)
                .child(icon(&SEARCH, 16.0).color(t.text_2))
                .child(
                    rune::text_input(&review.query, ty::BODY.family(SANS))
                        .key("branch-filter")
                        .label("Filter branches")
                        .placeholder("Search branches", t.text_2)
                        .color(t.text)
                        .on_edit_opt(edit)
                        .grow(1.0)
                        .h(18.0),
                );
            if review.query.focused {
                search = search.stroke(2.0, Color::srgb(0xA884F5));
            } else {
                search = search.stroke(1.0, t.control_line);
            }
            if !needle.is_empty() {
                search = search.child(pressable(
                    row()
                        .role("button")
                        .label("Clear search")
                        .h(24.0)
                        .items_center()
                        .child(line("×", ty::HEADLINE).color(t.text_2)),
                    on(Act::Clear),
                ));
            }
            section = section.child(row().pt(8.0).child(search));
        }
        if shown.is_empty() {
            list = list.child(
                row()
                    .w_full()
                    .h(256.0)
                    .items_center()
                    .child(spacer())
                    .child(line("No matches", ty::BODY.family(SANS)).color(t.text_2))
                    .child(spacer()),
            );
        }
        for i in shown {
            let item = &plan.visible.0[i];
            let route = match &item.binding {
                m::Binding::BoundRoute { pull, push } => Some((pull, push)),
                _ => None,
            };
            let checked = item.choice != BranchChoice::IgnoreBranch;
            let check = branch_selection(t, checked)
                .label(item.branch.0.clone())
                .items_center()
                .gap(13.0)
                .shrink()
                .child(if checked {
                    row()
                        .w(14.0)
                        .h(14.0)
                        .radius(3.0)
                        .fill(t.accent)
                        .group_fill(t.action_hover).group_press().press_fill(if t.dark { Color::srgb(0xBD601E) } else { t.action_pressed })
                        .items_center()
                        .justify_center()
                        .child(icon(&crate::icons::CHECK, 12.0).color(t.on_accent))
                } else {
                    let square = row().w(14.0).h(14.0).radius(3.0).stroke(1.0, t.text_2);
                    if t.dark { square.fill(t.surface) } else {
                        square.group_fill(t.surface_2).group_press().press_fill(t.control_line)
                    }
                })
                .child(branch_label(t, &item.branch, review.setup.current(), &needle));
            let mut entry = row()
                .pl(13.0)
                .w_full()
                .items_center()
                .gap(8.0)
                .h(28.0)
                .child(pressable(check, on(Act::Toggle(i))))
                .child(spacer());
            if page == Page::AssignPage && remotes.len() > 1 {
                let value = match &item.choice {
                    BranchChoice::AssignRemote { remote } => &remote.0,
                    _ => "Choose remote",
                };
                let menu = destination(t, value, i);
                entry = entry.child(if checked {
                    pressable(picker_feedback(menu, t), on(Act::Destination(i)))
                } else {
                    menu.disabled(true).opacity(0.5)
                });
            }
            let mut branch = col().w_full().child(entry);
            if let Some((pull, push)) = route
                && let Some(labels) = crate::from_model::route_labels(pull, push, &item.branch.0)
            {
                branch = branch.child(details(t, labels, long));
            }
            list = list.child(branch);
        }
        let top = if long {
            8.5
        } else if multi && !(assign && remotes.len() > 1) {
            2.5
        } else {
            6.5
        };
        let list = if long { list.h(255.5) } else { list.max_h(270.0) };
        contents = contents.child(section.child(row().pt(top).child(list.scroll(ScrollSpec { stick_bottom: false }))));
    }
    let mut footer = row()
        .pt(if !can_add { 3.0 } else if long {
            0.0
        } else if multi {
            4.0
        } else if page == Page::SummaryPage {
            2.0
        } else {
            8.0
        })
        .w_full()
        .gap(8.0);
    if review.index > 0 {
        footer = footer.child(action("Back", ButtonKind::Secondary, Act::Back));
    }
    footer = footer.child(spacer());
    if review.skip_available() {
        footer = footer.child(action("Skip", ButtonKind::Secondary, Act::Skip));
    } else {
        footer = footer.child(action("Cancel", ButtonKind::Secondary, Act::Cancel));
    }
    let name = match plan.action {
        _ if review.saving.is_some() => "Adding…",
        B::CanContinue | B::CannotContinue => "Continue",
        B::SkipToAssignment => "Skip",
        _ => "Add",
    };
    let main = styled_button(
        t,
        name,
        ButtonKind::Primary,
        ButtonSize::Regular,
        ty::BODY_STRONG.family(SANS),
    );
    let main = match plan.action {
        B::CanAdd if !can_add => main.disabled(true).opacity(0.45),
        B::CannotContinue | B::DisabledAdd => main.disabled(true).opacity(0.45),
        _ => pressable(main, on(Act::Next)),
    };
    body = body.child(if can_add { contents } else { contents.mt(-1.0) });
    if can_add && let Some(failure) = &review.failure {
        body = body.child(submission_notice(t, failure).mt(-1.5).key("submission-error"));
    }
    body = body.child(footer.child(main).key("review-footer"));
    if review.saving.is_some() { body.disabled(true).opacity(0.65) } else { body }
}

fn submission_notice(t: &Theme, failure: &SetupFailure) -> El {
    use m::RepositoryProblem::*;
    let (title, copy) = match failure {
        SetupFailure::Removed(remote) => (format!("Remote “{}” was removed", remote.0), "Restore it, or use Change… to reselect the folder."),
        SetupFailure::Storage => ("Couldn’t save the repository".into(), "Check disk space and folder permissions, then retry."),
        SetupFailure::Inspection(NoRemote) => ("No remote found".into(), "Restore a Git remote and try again."),
        SetupFailure::Inspection(AlreadyTracked) => ("Repository already added".into(), "Cancel or choose a different repository."),
        SetupFailure::Inspection(NotARepository) => ("Git repository not found".into(), "Check the folder or choose another repository."),
        SetupFailure::Inspection(DetachedHead) => ("No branch checked out".into(), "Check out a branch and try again."),
        SetupFailure::Inspection(UnknownRemote) | SetupFailure::Changed =>
            ("Couldn’t verify the repository".into(), "Use Change… to reselect the folder and review the branches."),
    };
    repository_notice(t, title, copy, false)
}

fn repository_notice(t: &Theme, title: String, copy: &str, info: bool) -> El {
    let (mark, tint, bg) = if info {
        (&crate::icons::INFO, t.text_2, if t.dark {Color::srgb(0x34283D)} else {t.surface_2})
    } else {
        (&crate::icons::CIRCLE_X, t.pull_error, if t.dark {Color::srgb(0x392738)} else {t.needs_wash})
    };
    row().w_full().px(12.0).pt(12.0).pb(13.0).gap(8.0).items_start().radius(8.0).fill(bg)
        .child(icon(mark,16.0).color(tint))
        .child(col().grow(1.0).shrink().pt(1.0).gap(4.0)
            .child(text(title).wrap().font(ty::BODY_MEDIUM.family(SANS)).color(tint))
            .child(text(copy).wrap().font(ty::BODY.family(SANS).lh(17.0)).color(t.text)))
}

pub fn validation(
    theme: &Theme,
    path: &str,
    problem: Option<crate::view_model::RepositoryProblem>,
    on: On<'_, Act>,
) -> El {
    use crate::view_model::RepositoryProblem::*;
    let t = &crate::theme::repository_theme(theme);
    let (title, copy) = match problem {
        None => (
            "Checking the folder…",
            "Looking for a Git repository, its current branch and available remotes.",
        ),
        Some(AlreadyTracked) => (
            "Repository already tracked",
            "Open Dispatch from the menu bar to manage its branches.",
        ),
        Some(NotARepository) => (
            "Not a Git repository",
            "Choose a folder that contains a local Git repository.",
        ),
        Some(NoRemote) => (
            "No remote configured",
            "Add a Git remote to this repository, then try again.",
        ),
        Some(DetachedHead) => (
            "Detached HEAD",
            "No branch is checked out. Check out a branch, then try again.",
        ),
        Some(UnknownRemote) => (
            "Couldn’t check branch destinations",
            "Check your Git configuration and try again.",
        ),
    };
    let sans = Family::Named("Public Sans");
    let display_path = crate::present::display_path(path);
    let field = row()
        .w_full()
        .h(40.0)
        .items_center()
        .px(12.0)
        .gap(12.0)
        .radius(8.0)
        .stroke(1.0, t.control_line)
        .child(icon(&crate::icons::FOLDER, 16.0).color(t.text_2))
        .child(
            text(display_path.clone())
                .font(ty::MONO.family(Family::Named("JetBrains Mono")))
                .color(t.text)
                .truncate_middle()
                .help_when_truncated(display_path)
                .w(0.0)
                .grow(1.0),
        )
        .child(pressable(
            secondary_feedback(row(), t)
                .hover_group().press_group().role("button")
                .label("Choose…")
                .h(28.0)
                .items_center()
                .child(link_ink(line("Choose…", ty::BODY_MEDIUM.family(sans)), t)),
            on(Act::Choose),
        ));
    let notice = if problem.is_some() {
        repository_notice(t, title.to_owned(), copy, problem == Some(AlreadyTracked))
    } else { row()
        .w_full()
        .h(66.0)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .radius(8.0)
        .fill(t.surface)
        .child(icon(&crate::icons::LOADER, 16.0).color(t.text_2))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(4.5)
                .pt(0.5)
                .child(line(title, ty::BODY_MEDIUM.family(sans)).color(t.text))
                .child(
                    text(copy)
                        .wrap()
                        .font(ty::CAPTION_PARAGRAPH.family(sans))
                        .color(t.text_2),
                ),
        ) };
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(pressable(
            button(t, "Cancel", ButtonKind::Secondary, ButtonSize::Regular),
            on(Act::Cancel),
        ))
        .child(
            button(t, "Add", ButtonKind::Primary, ButtonSize::Regular)
                .disabled(true)
                .opacity(0.42),
        );
    col()
        .w(grid::SHEET_WIDTH)
        .px(24.0)
        .pt(24.0)
        .pb(23.0)
        .gap(20.0)
        .radius(12.0)
        .fill(t.surface)
        .child(
            row()
                .h(27.0)
                .pt(if problem.is_some() { 1.0 } else { 1.5 })
                .child(line("Add Repository", ty::TITLE.tracking(0.0).family(sans)).color(t.text)),
        )
        .child(if problem.is_some() { field.mt(-1.0) } else { field })
        .child(if problem.is_some() { notice.mt(1.0) } else { notice })
        .child(footer)
}
