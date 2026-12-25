//! The panel's layout with real-world names: it hugs its content, so the window can shrink to
//! it, and long repository and branch names shorten instead of pushing buttons out of it.

use dispatch_app::fixtures;
use dispatch_app::screens::{self, inert};
use dispatch_app::shell::hugging;
use dispatch_app::theme::{Theme, grid};
use dispatch_app::view_model::{NewBranch, Panel};
use rune::{Env, Runtime};

fn long_names() -> Panel {
    let mut p = fixtures::panel_calm();
    p.menu.new_branches = vec![
        NewBranch { path: "/Users/me/code/buttermilk-lang".into(), branch: "feat/lease-takeover-proof".into() },
        NewBranch { path: "/Users/me/code/buttermilk-lang".into(), branch: "feat/rust-names-and-proof".into() },
    ];
    for row in &mut p.menu.rows {
        row.path = "/Users/me/code/a-repository-with-a-long-name".into();
        row.branch = "feature/a-very-long-branch-name-that-goes-on".into();
    }
    p
}

fn light(p: &Panel, _: &mut rune::Cx<Panel>) -> rune::El {
    hugging(screens::panel::panel(&Theme::new(false), p, &inert))
}

fn dark(p: &Panel, _: &mut rune::Cx<Panel>) -> rune::El {
    hugging(screens::panel::panel(&Theme::new(true), p, &inert))
}

fn laid_out(p: Panel, is_dark: bool) -> Runtime<Panel> {
    let view = if is_dark { dark } else { light };
    let mut rt = Runtime::new(p, view, (grid::PANEL_WIDTH, 720.0), Env { system_dark: is_dark, scale: 2.0 });
    rt.frame(0.0);
    rt
}

#[test]
fn the_panel_hugs_its_content_so_the_window_can_shrink_to_it() {
    let rt = laid_out(fixtures::panel_calm(), false);
    let h = rt.presented("panel").expect("the panel is laid out").0[3];
    assert!(h < 600.0, "the panel is laid out at its content's height, not the window's 720: {h}");
}

#[test]
fn long_names_shorten_and_every_button_stays_inside_the_panel() {
    for dark in [false, true] {
        let rt = laid_out(long_names(), dark);
        for label in ["Track", "Leave alone"] {
            let buttons = rt.find_all_by_role("button", label);
            assert_eq!(buttons.len(), 2, "both new branches have {label}");
            for button in buttons {
                let [x, _, w, _] = button.rect;
                assert!(x + w <= grid::PANEL_WIDTH - 12.0 + 0.5, "{label} ends at {} inside the panel's margin", x + w);
            }
        }
    }
}

#[test]
fn storage_warning_fits_with_or_without_repositories() {
    for dark in [false, true] {
        for mut panel in [fixtures::panel_calm(), fixtures::panel_no_repositories()] {
            assert!(laid_out(panel.clone(), dark).presented("storage-warning").is_none());
            panel.storage_warning = true;
            let rt = laid_out(panel, dark);
            let [x, y, w, h] = rt.presented("storage-warning").unwrap().0;
            assert!(x >= 0.0 && x + w <= grid::PANEL_WIDTH && y >= 0.0 && h > 40.0);
        }
    }
}

#[test]
fn successful_sync_adds_one_line_without_replacing_the_next_sync() {
    for dark in [false, true] {
        let mut panel = fixtures::panel_calm();
        let height = |p| laid_out(p, dark).presented("panel").unwrap().0[3];
        let before = height(panel.clone());
        panel.copy[0].last_success = Some("Last successful sync yesterday at 10:00".into());
        let added = height(panel) - before;
        assert!((12.0..=24.0).contains(&added), "added {added} points");
    }
}

#[test]
fn pending_count_and_both_sync_times_fit_together() {
    for dark in [false, true] {
        let mut panel = fixtures::panel_calm();
        panel.copy[0].last_success = Some("Last successful sync at 10:00".into());
        let height = |p| laid_out(p, dark).presented("panel").unwrap().0[3];
        let before = height(panel.clone());
        panel.copy[0].pending = Some("2 commits to push".into());
        let added = height(panel) - before;
        assert!((12.0..=24.0).contains(&added), "added {added} points");
    }
}

#[test]
fn remote_review_controls_fit_and_verification_cannot_recreate() {
    use dispatch::{PanelPriority, PullSeverity, SyncPhase};
    for dark in [true, false] {
        let mut p = fixtures::panel_calm();
        p.remote_attention = Some(PanelPriority::ErrorHeader);
        p.copy[0].sync = Some(SyncPhase::ConflictingRemotes);
        p.copy[0].detail = Some("Pull from upstream/main\nPush to origin/main".into());
        p.copy[0].recovery = Some((PullSeverity::PullError, "Remotes have diverged.".into()));
        p.copy[2].sync = Some(SyncPhase::VerificationWarning);
        p.copy[2].recovery = Some((PullSeverity::PullWarning, "Couldn’t verify remote.".into()));
        let rt = laid_out(p, dark);
        for label in ["Open in Terminal", "Sync now", "Recreate remote branch"] {
            let controls = rt.find_all_by_role("button", label);
            assert_eq!(controls.len(), 1, "{label}");
            let [x, _, w, _] = controls[0].rect;
            assert!(x >= 0.0 && x + w <= grid::PANEL_WIDTH, "{label} exceeds the panel");
            assert_eq!(controls[0].disabled, label == "Recreate remote branch");
        }
    }
}

#[test]
fn manual_failure_shows_help_on_disabled_arrow_and_hides_it_on_exit() {
    fn details(p: &Panel, _: &mut rune::Cx<Panel>) -> rune::El {
        let page = dispatch::navigate_panel(dispatch::PanelPage::PanelList,
            dispatch::PanelNavigation::ShowDetails { path: dispatch::RepositoryPath("~/code/notes".into()) });
        screens::panel::repository_panel(&Theme::new(true), p, &page, &inert, Default::default())
    }
    for (name, label) in [("remote-pull-failed-details", "Pull failed"), ("remote-push-failed-details", "Push failed"), ("remote-missing-failed-details", "Recreation failed")] {
        let model = if name.contains("missing") { fixtures::missing_panel(name) } else { fixtures::manual_panel(name) };
        let mut rt = Runtime::new(model, details, (grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        let [x,y,w,h] = rt.find_by_role("button", label).unwrap().rect;
        rt.pointer_move(x+w/2.0,y+h/2.0);
        rt.frame(0.02);
        rt.frame(0.02);
        assert!(rt.help_tooltip().is_none());
        rt.frame(rt.help_delay + 0.05);
        assert_eq!(rt.help_tooltip().map(|(text,_)| text),Some(label));
        rt.pointer_move(-10.0,-10.0);
        rt.frame(0.02);
        assert!(rt.help_tooltip().is_none());
    }
}

#[test]
fn notification_destinations_keep_the_cause_and_counts_after_reveal() {
    fn render(name: &&'static str, _: &mut rune::Cx<&'static str>) -> rune::El {
        dispatch_app::gallery::screen(&Theme::new(true), name)
    }
    for (name, labels) in [
        ("landing-rejected", &["Push rejected", "2", "Check for new commits and push access."][..]),
        ("landing-blocked", &["Pull blocked", "Run git status to check for local changes."]),
        ("landing-unreachable", &["origin unreachable  ·  Next in 13 minutes", "Check your connection and repository access."]),
        ("landing-diverged", &["Diverged  ·  Synced 5 minutes ago", "2", "3"]),
    ] {
        let mut rt = Runtime::new(name, render, (440.0, 450.0), Env::new(true, 2.0));
        rt.frame(0.0);
        for label in labels {
            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(*label)), "{name} missing {label}");
        }
    }
}

#[test]
fn panel_controls_show_feedback_without_moving_the_target() {
    fn details(p: &Panel, _: &mut rune::Cx<Panel>) -> rune::El {
        let page = dispatch::navigate_panel(dispatch::PanelPage::PanelList,
            dispatch::PanelNavigation::ShowDetails { path: dispatch::RepositoryPath("~/code/notes".into()) });
        let action = |_| Some(rune::TxHandler::new(|_: &mut Panel, _| {}));
        screens::panel::repository_panel(&Theme::new(true), p, &page, &action, Default::default()).key("feedback")
    }
    for label in ["Back to repositories", "Sync now", "Recreate", "Stop tracking"] {
        let mut rt = Runtime::new(fixtures::missing_panel("remote-missing-writable-details"), details, (grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        rt.frame(0.02);
        rt.pointer_move(200.0,14.0);
        let rect = rt.find_all_by_role("button", label)[0].rect;
        let [x,y,w,h] = rect;
        // Icon controls keep the hover fill on press and change the glyph instead.
        // Sample both the clear background and the central 16 pt of the control.
        let capture = |rt: &mut Runtime<Panel>| {
            for _ in 0..12 { rt.frame(0.025); }
            rt.capture_subtree_pixels("feedback").unwrap().with_rgba(|width,_,bytes| {
                let px = ((x + if w == 32.0 { 6.0 } else { 3.0 }) * 2.0) as usize;
                let py = ((y+h/2.0)*2.0) as usize;
                let start = (py*width as usize + px)*4;
                let left = ((x + w/2.0 - 8.0)*2.0) as usize;
                let mut center = Vec::new();
                for j in py-16..py+16 {
                    let offset = (j*width as usize + left)*4;
                    center.extend_from_slice(&bytes[offset..offset+32*4]);
                }
                (bytes[start..start+4].to_vec(), center)
            }).unwrap()
        };
        let normal = capture(&mut rt);
        rt.pointer_move(x+w/2.0,y+h/2.0);
        let hover = capture(&mut rt);
        assert_ne!(normal.0, hover.0, "{label} hover");
        rt.pointer_down(x+w/2.0,y+h/2.0);
        let pressed = capture(&mut rt);
        if w == 32.0 {
            assert_eq!(hover.0, pressed.0, "{label} should retain its hover background");
            assert!(hover.1 != pressed.1, "{label} pressed glyph");
        } else {
            assert_ne!(hover.0, pressed.0, "{label} pressed fill");
        }
        assert_eq!(rt.find_all_by_role("button", label)[0].rect, rect);
        rt.pointer_up(x+w/2.0,y+h/2.0);
        rt.pointer_move(200.0,14.0);
        let released = capture(&mut rt);
        assert_eq!(normal.0, released.0, "{label} release");
        // Rasterizing the antialiased edges again can round a channel by one.
        assert!(normal.1.iter().zip(&released.1).all(|(a,b)| a.abs_diff(*b) <= 1), "{label} released glyph");
    }
}

#[test]
fn storage_warning_explains_disabled_decisions_on_branch_hover() {
    fn render(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        dispatch_app::gallery::screen(&Theme::new(true), "inbox-storage-details")
    }
    let mut rt = Runtime::new((), render, (440.0, 720.0), Env::new(true, 2.0));
    rt.frame(0.0);
    for label in ["Track", "Ignore"] {
        assert!(rt.find_by_role("button", label).unwrap().disabled);
    }
    let [x,y,w,h] = rt.elements().iter().find(|e|e.text.as_deref()==Some("feature/search")).unwrap().rect;
    rt.pointer_move(x+w/2.0,y+h/2.0);
    rt.frame(0.02);
    rt.frame(0.02);
    rt.frame(rt.help_delay+0.05);
    assert_eq!(rt.help_tooltip().map(|(text,_)|text), Some("Track and Ignore are unavailable because Dispatch can’t save changes."));
    rt.pointer_move(-1.0,-1.0);
    rt.frame(0.02);
    assert!(rt.help_tooltip().is_none());
}

#[test]
fn authentication_actions_follow_the_current_recovery_phase() {
    use dispatch::{AuthEvent, PanelNavigation, PanelPage, RepositoryPath};
    use screens::panel::PanelAct;
    fn details(p: &Panel, _: &mut rune::Cx<Panel>) -> rune::El {
        let page = dispatch::navigate_panel(PanelPage::PanelList,
            PanelNavigation::ShowDetails { path: RepositoryPath("~/code/notes".into()) });
        let action = |act| Some(rune::TxHandler::new(move |p: &mut Panel, _| {
            if let PanelAct::RecoverAccess { id, event } = &act {
                let auth = p.repositories[0].auth.as_mut().unwrap();
                assert_eq!(id, &auth.id);
                auth.phase = dispatch::auth_transition(auth.phase.clone(), event.clone(), auth.route.clone()).phase;
            }
        }));
        screens::panel::repository_panel(&Theme::new(true), p, &page, &action, Default::default())
    }
    for state in ["required", "failed", "cancelled", "terminal", "unavailable"] {
        let p = fixtures::auth_panel(&format!("remote-auth-{state}-details"));
        let mut rt = Runtime::new(p, details, (grid::PANEL_WIDTH, 720.0), Env::new(true, 2.0));
        rt.frame(0.02);
        let terminal = matches!(state, "terminal" | "unavailable");
        let (action, busy) = if terminal { ("Check Access", "Checking…") } else { ("Authenticate", "Authenticating…") };
        assert!(rt.find_by_role("button", "Sync now").is_err());
        assert!(!rt.find_by_role("button", action).unwrap().disabled);
        if terminal {
            assert!(!rt.find_by_role("button", "Open Terminal").unwrap().disabled);
            rt.click_by_role("button", "Open Terminal");
            rt.frame(0.04);
            assert!(rt.find_by_role("button", "Check Access").is_ok());
        }
        rt.click_by_role("button", action);
        rt.frame(0.06);
        assert!(rt.find_by_role("button", busy).unwrap().disabled);
        if terminal { assert!(rt.find_by_role("button", "Open Terminal").unwrap().disabled); }
        let auth = rt.state.repositories[0].auth.as_ref().unwrap();
        assert_eq!(dispatch::auth_transition(auth.phase.clone(), AuthEvent::AuthNoticeAction, auth.route.clone()).request,
            dispatch::AuthRequest::NoAuthRequest);
    }
}

#[test]
fn dark_component_pointer_states() {
    use dispatch_app::components::*;
    use rune::{El, TxHandler, row};
    fn sample(index: &usize, _: &mut rune::Cx<usize>) -> El {
        let t = dispatch_app::theme::repository_theme(&Theme::new(true));
        let control = match index {
            0 => picker_feedback(row().size(90., 24.), &t),
            1 | 2 => dispatch_switch(&t, *index == 2),
            3 => button(&t, "Action", ButtonKind::Primary, ButtonSize::Regular),
            4 => button(&t, "Action", ButtonKind::Secondary, ButtonSize::Regular),
            5 => button(&t, "Action", ButtonKind::Quiet, ButtonSize::Regular),
            _ => branch_selection(&t, *index == 6).size(80., 24.),
        };
        row().size(120., 32.).fill(t.surface).key("sample")
            .child(control.on_press(TxHandler::new(|_: &mut usize, _| {})))
    }
    for (index, x, colors) in [
        (0, 6, [0x1E1328_u32, 0x372A40, 0x493A52]),
        (1, 24, [0x685877, 0x796987, 0x51415D]),
        (2, 8, [0xE07A2C, 0xF09A55, 0xC66223]),
        (3, 6, [0xE07A2C, 0xF09A55, 0xCA6623]),
        (4, 5, [0x1E1328, 0x302639, 0x403648]),
        (5, 4, [0x1E1328, 0x302639, 0x403648]),
        (6, 6, [0x1E1328, 0x2F2437, 0x3E3444]),
        (7, 6, [0x1E1328, 0x2F2437, 0x3E3444]),
    ] {
        let mut rt = Runtime::new(index, sample, (120., 32.), Env::new(true, 2.));
        rt.frame(0.02);
        rt.pointer_move(110., 9.);
        for (phase, expected) in colors.into_iter().chain([colors[1], colors[0]]).enumerate() {
            if phase == 1 { rt.pointer_move(12., 9.); }
            if phase == 2 { rt.pointer_down(12., 9.); }
            if phase == 3 { rt.pointer_up(12., 9.); }
            if phase == 4 { rt.pointer_move(110., 9.); }
            for _ in 0..12 { rt.frame(0.025); }
            rt.capture_subtree_pixels("sample").unwrap().with_rgba(|width, _, bytes| {
                let offset = (18 * width as usize + 2 * x) * 4;
                let pixel = &bytes[offset..offset + 3];
                assert!(pixel.iter().zip(&expected.to_be_bytes()[1..]).all(|(a,b)| a.abs_diff(*b) <= 2),
                    "control {index} phase {phase} expected {expected:06x} got {pixel:?}");
            }).unwrap();
        }
    }
}
