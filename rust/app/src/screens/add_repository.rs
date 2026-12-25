//! The Add Repository sheet: choose a folder, see what checking it found, confirm.

use rune::{El, col, icon, row, text};

use crate::components::*;
use crate::icons;
use crate::present;
use crate::theme::{Stroke, Theme, grid, radius, ty};
use crate::screens::{On, inert};
use crate::view_model::{AddRepository, RepositoryCheck, RepositoryProblem};

/// What the person can do in the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddAct {
    Choose,
    /// The remote pop-up's press: the shell opens its menu over the element keyed [`REMOTE_KEY`].
    Remote,
    Cancel,
    Add,
}

/// The key of the remote pop-up.
pub const REMOTE_KEY: &str = "popup-remote";

/// The sheet, 440 wide, inert.
pub fn add_repository(t: &Theme, a: &AddRepository) -> El {
    add_repository_with(t, a, &inert)
}

/// The sheet, its controls doing what `on` gives them.
pub fn add_repository_with(t: &Theme, a: &AddRepository, on: On<'_, AddAct>) -> El {
    let path = match a {
        AddRepository::Choosing => None,
        AddRepository::Checking { path } | AddRepository::Checked { path, .. } => Some(path.as_str()),
    };
    let display = path.map(present::display_path);
    let field = folder_field(t, display.as_deref(), on(AddAct::Choose));
    let below: Vec<El> = match a {
        AddRepository::Choosing => vec![
            text("Pick the folder of a Git repository. Dispatch syncs the branch checked out there.")
                .wrap()
                .font(ty::CALLOUT)
                .color(t.text_2),
        ],
        AddRepository::Checking { .. } => vec![notice(
            t,
            NoticeContent {
                icon: &icons::LOADER,
                icon_color: t.text_2,
                title: "Checking the folder…",
                body: "Is it a repository, which branch is checked out, which remotes it has.",
                action: None,
            },
        )],
        AddRepository::Checked { check: RepositoryCheck::Problem { problem }, .. } => {
            let (glyph, title, body) = problem_words(*problem);
            vec![notice(t, NoticeContent { icon: glyph, icon_color: t.needs, title, body, action: None })]
        }
        AddRepository::Checked { check: RepositoryCheck::Ready { branch, route, .. }, remote, policy, .. } => {
            let chosen = route.clone().map(|r| dispatch::publish_to(r, dispatch::Remote(remote.clone())));
            let mut lines = vec![
            col()
                .w_full()
                .radius(radius::MD)
                .fill(t.surface_2)
                .child(
                    fact_line(t, "Branch", line(branch.clone(), ty::MONO).color(t.text))
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.line),
                )
                .child(fact_line(t, "Remote", pressable(popup(t, remote).key(REMOTE_KEY), on(AddAct::Remote)))),
            ];
            if let Some(detail) = chosen.as_ref().and_then(|r| crate::from_model::route_text(r, branch)) {
                lines.push(text(detail).wrap().font(ty::BODY_PARAGRAPH).color(t.text_2));
            }
            lines.push(text(format!(
                "It inherits the global policy: {}. Change any of them for this repository in Settings.",
                present::policy_sentence(*policy)
            ))
            .wrap()
            .font(ty::CAPTION_PARAGRAPH)
            .color(t.text_2));
            lines
        }
    };
    let ready = matches!(a, AddRepository::Checked { check: RepositoryCheck::Ready { .. }, .. });
    let add = button(t, "Add", ButtonKind::Primary, ButtonSize::Regular);
    col()
        .key("add-repository")
        .w(grid::SHEET_WIDTH)
        .radius(radius::LG)
        .fill(t.surface)
        .stroke(1.0, t.line)
        .clip_rounded(radius::LG)
        .child(
            col()
                .w_full()
                .py(20.0)
                .px(24.0)
                .gap(14.0)
                .child(line("Add Repository", ty::HEADLINE).color(t.text))
                .child(field)
                .children(below),
        )
        .child(
            row()
                .w_full()
                .pt(12.0)
                .px(24.0)
                .pb(20.0)
                .gap(8.0)
                .justify_end()
                .child(pressable(button(t, "Cancel", ButtonKind::Secondary, ButtonSize::Regular), on(AddAct::Cancel)))
                .child(if ready { pressable(add, on(AddAct::Add)) } else { add.opacity(0.4) }),
        )
}

fn folder_field(t: &Theme, path: Option<&str>, choose: Option<rune::TxHandler>) -> El {
    let (glyph_color, value, line) = match path {
        None => (t.text_3, line("Choose a folder…", ty::BODY).color(t.text_3), t.control_line),
        Some(path) => (t.text, line(path.to_owned(), ty::MONO).color(t.text), t.accent),
    };
    row()
        .w_full()
        .h(32.0)
        .pl(10.0)
        .pr(6.0)
        .gap(8.0)
        .items_center()
        .radius(radius::SM)
        .fill(t.control)
        .stroke(1.0, line)
        .child(icon(&icons::FOLDER, 16.0).color(glyph_color))
        .child(value.truncate().grow(1.0))
        .child(pressable(button(t, "Choose…", ButtonKind::Secondary, ButtonSize::Small), choose))
}

fn fact_line(t: &Theme, key: &str, value: El) -> El {
    row()
        .w_full()
        .h(40.0)
        .px(12.0)
        .justify_between()
        .items_center()
        .child(line(key.to_owned(), ty::BODY_MEDIUM).color(t.text))
        .child(value)
}

/// The icon, title and explanation for a folder that cannot be added.
pub fn problem_words(problem: RepositoryProblem) -> (&'static rune::Icon, &'static str, &'static str) {
    match problem {
        RepositoryProblem::DetachedHead => (
            &icons::GIT_COMMIT_HORIZONTAL,
            "HEAD is detached",
            "No branch is checked out, so there's nothing to sync. Check out a branch, then choose the folder again.",
        ),
        RepositoryProblem::NotARepository => {
            (&icons::FOLDER, "Not a Git repository", "This folder has no repository. Choose the folder that holds .git.")
        }
        RepositoryProblem::NoRemote => {
            (&icons::GIT_BRANCH, "No remote", "The repository has no remote to sync with. Add one, then choose it again.")
        }
        RepositoryProblem::AlreadyTracked => {
            (&icons::CHECK, "Already syncing", "Dispatch already syncs this repository. Find it in Settings.")
        }
        RepositoryProblem::UnknownRemote => {
            (&icons::GIT_BRANCH, "Unknown remote", "That remote isn't in this repository. Pick one of its remotes.")
        }
    }
}
