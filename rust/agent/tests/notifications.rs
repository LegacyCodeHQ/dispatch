//! The words each notification uses, as the design shows them, and the identifiers that make a
//! newer notification replace an older one.

use dispatch_agent::{failure_id, failure_text, repository_name, summary_text};
use dispatch::{Branch, RepositoryPath, Summary, Synced, SyncedRepositories, SyncOutcome};

#[test]
fn a_repository_is_named_by_its_folder() {
    assert_eq!(repository_name("/Users/me/code/app"), "app");
    assert_eq!(repository_name("/Users/me/code/app/"), "app");
}

#[test]
fn one_identifier_per_branch_so_a_branch_never_shows_two() {
    assert_eq!(failure_id("/code/app", "main"), failure_id("/code/app", "main"));
    assert_ne!(failure_id("/code/app", "main"), failure_id("/code/app", "feature"));
    assert_ne!(failure_id("/code/app", "main"), failure_id("/code/notes", "main"));
}

#[test]
fn failures_read_as_designed() {
    assert_eq!(
        failure_text("/code/app", "origin", "main", &SyncOutcome::Diverged),
        ("app · main has diverged".to_string(), "Both sides changed. Merge or rebase in a terminal, then sync.".to_string())
    );
    assert_eq!(failure_text("/code/site", "origin", "main", &SyncOutcome::RemoteGone).0, "site · main: origin is gone");
    assert_eq!(failure_text("/code/notes", "origin", "main", &SyncOutcome::Unreachable).0, "notes · main couldn't reach origin");
}

#[test]
fn summaries_read_as_designed() {
    let synced = |path: &str, branch: &str, outcome| Synced { path: RepositoryPath(path.into()), branch: Branch(branch.into()), outcome };
    let moved = Summary::SomethingMoved {
        repositories: SyncedRepositories(vec![
            synced("/code/app", "feature", SyncOutcome::Pushed),
            synced("/code/notes", "main", SyncOutcome::Pushed),
            synced("/code/site", "main", SyncOutcome::UpToDate),
        ]),
    };
    assert_eq!(summary_text(&moved), ("3 branches synced".into(), "app · feature  pushed\nnotes · main  pushed\nsite · main  up to date".into()));
    let calm = Summary::AllUpToDate { repositories: SyncedRepositories(vec![synced("/code/a", "main", SyncOutcome::UpToDate); 4]) };
    assert_eq!(summary_text(&calm).0, "All 4 branches are up to date");
}

#[test]
fn each_failure_offers_a_next_step_without_guessing_the_sync_direction() {
    use SyncOutcome::*;
    for (outcome, step) in [
        (Rejected, "push access"),
        (Unreachable, "connection"),
        (Blocked, "git status"),
        (Diverged, "Merge or rebase"),
        (NeedsPull, "before pulling"),
        (NeedsPush, "before pushing"),
        (RemoteGone, "Change Remote"),
    ] {
        let (title, body) = failure_text("/code/app", "upstream", "topic", &outcome);
        assert!(title.contains("app · topic"));
        assert!(body.contains(step), "{body}");
        assert!(!body.contains("only pushes") && !body.contains("only pulls"));
    }
}

#[test]
fn multi_repository_summary_flashes_only_rows_that_pushed_or_pulled() {
    use dispatch::{summary_row_movement, Movement::*};
    let synced = |p: &str, b: &str, outcome| Synced {
        path: RepositoryPath(p.into()), branch: Branch(b.into()), outcome,
    };
    let summary = Summary::SomethingMoved { repositories: SyncedRepositories(vec![
        synced("/code/notes", "main", SyncOutcome::Pushed),
        synced("/code/notes", "docs", SyncOutcome::UpToDate),
        synced("/code/website", "develop", SyncOutcome::FastForwarded),
        synced("/other/notes", "main", SyncOutcome::UpToDate),
    ]) };
    let row = |p: &str| summary_row_movement(RepositoryPath(p.into()), summary.clone());
    assert_eq!(row("/code/notes"), Moved);
    assert_eq!(row("/code/website"), Moved);
    assert_eq!(row("/other/notes"), StayedPut);
    assert_eq!(row("/code/dotfiles"), StayedPut);
}

#[test]
fn summary_click_preserves_branch_order_and_only_marks_moved_rows() {
    use dispatch::{summary_branch_movement, summary_destination, Movement::*, SummaryDestination::*};
    let path = RepositoryPath("/code/website".into());
    let branch = |name: &str| Branch(name.into());
    let row = |name, outcome| Synced { path: path.clone(), branch: branch(name), outcome };
    let mut rows = vec![
        row("main", SyncOutcome::Pushed),
        row("develop", SyncOutcome::UpToDate),
        row("release", SyncOutcome::FastForwarded),
    ];
    let sent = Summary::SomethingMoved { repositories: SyncedRepositories(rows.clone()) };
    assert_eq!(summary_destination(sent.clone()), SummaryDetails { path: path.clone() });
    let highlights = rows.iter().map(|r| summary_branch_movement(r.path.clone(), r.branch.clone(), sent.clone())).collect::<Vec<_>>();
    assert_eq!(highlights, [Moved, StayedPut, Moved]);
    let other = RepositoryPath("/other/website".into());
    assert_eq!(summary_branch_movement(other.clone(), branch("main"), sent), StayedPut);
    rows.push(Synced { path: other, branch: branch("main"), outcome: SyncOutcome::Pushed });
    assert_eq!(summary_destination(Summary::SomethingMoved { repositories: SyncedRepositories(rows) }), SummaryList);
}

#[test]
fn up_to_date_summary_opens_the_list_without_highlights_even_for_one_repository() {
    use dispatch::{summary_branch_movement, summary_destination, summary_row_movement, Movement::StayedPut, SummaryDestination::SummaryList};
    let path = RepositoryPath("/code/notes".into());
    let branch = Branch("main".into());
    let sent = Summary::AllUpToDate { repositories: SyncedRepositories(vec![
        Synced { path: path.clone(), branch: branch.clone(), outcome: SyncOutcome::UpToDate },
    ]) };
    assert_eq!(summary_destination(sent.clone()), SummaryList);
    assert_eq!(summary_row_movement(path.clone(), sent.clone()), StayedPut);
    assert_eq!(summary_branch_movement(path, branch, sent), StayedPut);
}

#[test]
fn back_returns_to_the_list_after_direct_and_notification_navigation() {
    use dispatch::{back_to_repositories, navigate_panel, DetailArrival::*, HighlightState::NoHighlight,
        ListReturn::*, PanelNavigation::*, PanelPage::*};
    let notes = RepositoryPath("/code/notes".into());
    let website = RepositoryPath("/code/website".into());
    let first = navigate_panel(PanelList, ShowDetails { path: notes.clone() });
    assert_eq!(first, PanelDetails { path: notes, arrival: FromList });
    let same = navigate_panel(first.clone(), NotificationDetails { path: RepositoryPath("/code/notes".into()) });
    assert_eq!(same, first);
    let back = back_to_repositories(first.clone());
    assert_eq!(back.page, PanelList);
    assert_eq!(back.position, RestoreSavedOffset);
    assert_eq!(back.highlight, NoHighlight);

    let notification = Summary::SomethingMoved { repositories: SyncedRepositories(vec![
        Synced { path: website.clone(), branch: Branch("main".into()), outcome: SyncOutcome::Pushed },
    ]) };
    let dispatch::SummaryDestination::SummaryDetails { path } = dispatch::summary_destination(notification) else {
        panic!("expected one repository");
    };
    let direct = navigate_panel(PanelList, NotificationDetails { path: path.clone() });
    let second = navigate_panel(first, NotificationDetails { path });
    assert_eq!(second, direct);
    assert_eq!(second, PanelDetails { path: website.clone(), arrival: FromNotification });
    let back = back_to_repositories(second);
    assert_eq!(back.page, PanelList);
    assert_eq!(back.position, RevealRepository { path: website.clone() });
    assert_eq!(back.highlight, NoHighlight);
    let reopened = navigate_panel(back.page, ShowDetails { path: website });
    assert_eq!(back_to_repositories(reopened).position, RestoreSavedOffset);
}

#[test]
fn notification_highlight_changes_phase_at_exact_elapsed_milliseconds() {
    use dispatch::{notification_phase, HighlightMillis, NotificationPhase::*};
    for (ms, expected) in [
        (-1, Plain), (0, FadingIn), (149, FadingIn), (150, Flash),
        (749, Flash), (750, Fading), (1199, Fading), (1200, Plain), (5000, Plain),
    ] {
        assert_eq!(notification_phase(HighlightMillis(ms)), expected, "{ms} ms");
    }
}

#[test]
fn latest_valid_click_owns_the_whole_highlight_until_its_own_deadline() {
    use dispatch::{highlight_for_run, update_highlight, HighlightEvent::*, HighlightMillis, HighlightRun,
        HighlightState::*, NotificationPhase::*};
    let main = HighlightRun(1);
    let develop = HighlightRun(2);
    let start = |state, run| update_highlight(state, StartHighlight { run });
    let tick = |state, run, ms| update_highlight(state, SampleHighlight { run, elapsed: HighlightMillis(ms) });
    let first = start(NoHighlight, main.clone());
    let first = tick(first, main.clone(), 400);
    assert_eq!(first, Highlighting { run: main.clone(), phase: Flash });
    let next = start(first, develop.clone());
    assert_eq!(next, Highlighting { run: develop.clone(), phase: FadingIn });
    assert_eq!(highlight_for_run(next.clone(), main.clone()), Plain);
    assert_eq!(highlight_for_run(next.clone(), develop.clone()), FadingIn);
    let next = tick(next, develop.clone(), 800);
    assert_eq!(next, Highlighting { run: develop.clone(), phase: Fading });
    assert_eq!(tick(next.clone(), main, 1200), next);
    assert_eq!(update_highlight(next.clone(), StaleClick), next);
    assert_eq!(update_highlight(next.clone(), OpenWithoutHighlight), NoHighlight);
    assert_eq!(tick(next, develop.clone(), 1200), NoHighlight);
    assert_eq!(tick(NoHighlight, develop, 100), NoHighlight);
}

#[test]
fn reveal_first_match_then_flash_all_matches_on_one_clock() {
    use dispatch::{highlight_for_run, highlight_role, update_highlight, HighlightEvent::*,
        HighlightMillis, HighlightRole::*, HighlightRow, HighlightRun, HighlightState::*,
        HighlightTargets, NotificationPhase::*};
    let targets = HighlightTargets(vec![HighlightRow(2), HighlightRow(10), HighlightRow(18)]);
    let role = |i| highlight_role(targets.clone(), HighlightRow(i));
    assert_eq!(role(2), RevealFirst);
    assert_eq!(role(10), FlashOnly);
    assert_eq!(role(18), FlashOnly);
    assert_eq!(role(3), NotTargeted);
    assert_eq!(highlight_role(HighlightTargets(vec![]), HighlightRow(1)), NotTargeted);
    assert_eq!(highlight_role(HighlightTargets(vec![HighlightRow(18), HighlightRow(2)]), HighlightRow(18)), RevealFirst);
    let run = HighlightRun(2);
    let pending = update_highlight(NoHighlight, BeginReveal { run: run.clone() });
    assert_eq!(highlight_for_run(pending.clone(), run.clone()), Plain);
    let tick = |ms| SampleHighlight { run: run.clone(), elapsed: HighlightMillis(ms) };
    assert_eq!(update_highlight(pending.clone(), tick(1200)), pending);
    assert_eq!(update_highlight(pending.clone(), RevealSettled { run: HighlightRun(1) }), pending);
    let start = update_highlight(pending, RevealSettled { run: run.clone() });
    assert_eq!(highlight_for_run(start.clone(), run.clone()), FadingIn);
    let held = update_highlight(start, tick(400));
    assert_eq!(update_highlight(held.clone(), RevealSettled { run: run.clone() }), held);
    assert_eq!(update_highlight(held, tick(1200)), NoHighlight);
}

#[test]
fn summary_payload_keeps_the_original_destination_and_only_moved_rows() {
    use dispatch_agent::{SummaryClick, summary_payload};
    let row = |path: &str, name: &str, outcome| Synced {
        path: RepositoryPath(path.into()), branch: Branch(name.into()), outcome,
    };
    let click = |summary| SummaryClick::decode(&summary_payload(&summary)).unwrap();
    let mut rows = vec![
        row("/a/notes", "release", SyncOutcome::Pushed),
        row("/a/notes", "develop", SyncOutcome::UpToDate),
        row("/a/notes", "main", SyncOutcome::FastForwarded),
    ];
    let sent = |rows| Summary::SomethingMoved { repositories: SyncedRepositories(rows) };
    assert_eq!(click(sent(rows.clone())), SummaryClick::Details("/a/notes".into(), vec!["release".into(), "main".into()]));
    rows.push(row("/b/notes", "main", SyncOutcome::Pushed));
    assert_eq!(click(sent(rows)), SummaryClick::List(vec!["/a/notes".into(), "/b/notes".into()]));
    assert_eq!(click(Summary::AllUpToDate { repositories: SyncedRepositories(vec![]) }), SummaryClick::List(vec![]));
    assert!(SummaryClick::decode("bad").is_none());
}
