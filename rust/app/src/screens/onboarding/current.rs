//! Native onboarding pages. Only the illustrative macOS examples are artwork.
use super::{OnboardingAct as A, progress};
use crate::components::*;
use crate::icons::*;
use crate::screens::{Chrome, On, window_controls};
use crate::theme::Stroke;
use crate::theme::{Theme, grid, repository_theme, ty};
use crate::view_model::{OnboardingStep::*, OnboardingWindow};
use dispatch::Permission;
use rune::{Color, El, Family, Pixels, col, el, icon, row, text};
use std::sync::LazyLock;

const SANS: Family = Family::Named("Public Sans");

fn artwork(bytes: &[u8]) -> Pixels {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Pixels::from_rgba(info.width, info.height, buf)
}

static PREVIEW: LazyLock<Pixels> = LazyLock::new(|| artwork(include_bytes!("notification.png")));
static MENU: LazyLock<Pixels> = LazyLock::new(|| artwork(include_bytes!("menu-bar.png")));

pub fn page(
    theme: &Theme,
    o: &OnboardingWindow,
    chrome: Chrome,
    permission: Option<Permission>,
    on: On<'_, A>,
) -> El {
    use ButtonKind::*;
    let t = &repository_theme(theme);
    let body = ty::BODY.family(SANS);
    let medium = ty::BODY_MEDIUM.family(SANS);
    let caption = ty::CAPTION.family(SANS);
    let purple = if t.dark {
        Color::srgb(0xAB8DE7)
    } else {
        t.accent
    };
    let b = |label: &str, kind, act| {
        pressable(
            styled_button(t, label, kind, ButtonSize::Regular, medium),
            on(act),
        )
    };
    let mut buttons = vec![];
    if o.step != WelcomeStep {
        buttons.extend([b("Back", Secondary, A::Back), spacer()]);
    }
    let next = || b("Continue", Primary, A::Continue);
    let skip = || b("Skip", Secondary, A::Skip);
    let mut area = col().w_full();
    let (title, copy) = match o.step {
        WelcomeStep => {
            let mut list = col().w_full().pl(12.0).gap(18.0);
            for (mark, label) in [
                (&ARROW_UP_FROM_LINE, "Pushes your commits to the remote."),
                (
                    &ARROW_DOWN_TO_LINE,
                    "Fast-forwards your branch when only the remote has changed.",
                ),
                (&HAND, "Asks you what to do when both sides have changed."),
            ] {
                list = list.child(
                    row()
                        .items_center()
                        .gap(12.0)
                        .child(icon(mark, 16.0).color(purple))
                        .child(line(label, body).color(t.text)),
                );
            }
            area = area.pt(1.0).gap(26.0).child(list).child(
                line("Dispatch never commits, merges, or rebases for you.", body).color(t.text_2),
            );
            buttons.push(next());
            (
                "Manage every repo. Back up every branch.",
                "Dispatch checks your repos on a schedule.",
            )
        }
        NotificationsStep => {
            if permission == Some(Permission::NotAsked) {
                area = area.items_center().child(el().size(417.0,145.0).pixels(&PREVIEW))
                    .child(line("macOS asks once. You can change notification permissions in System Settings.",caption).color(t.text_2).w_full().mt(-8.0));
                buttons.extend([
                    b("Not Now", Secondary, A::Skip),
                    b("Allow Notifications", Primary, A::AllowNotifications),
                ]);
            } else {
                let (mark, tint, label, note) = match permission {
                    None => (
                        &LOADER,
                        t.text_2,
                        "Waiting for macOS",
                        "Respond to the notification request to continue.",
                    ),
                    Some(Permission::Granted) => (
                        &CIRCLE_CHECK,
                        t.calm,
                        "Notifications allowed",
                        "You can change this later in System Settings.",
                    ),
                    _ => (
                        &BELL_OFF,
                        t.text_2,
                        "Notifications off",
                        "You can continue without alerts or enable them in System Settings.",
                    ),
                };
                area = area.pt(10.0).child(
                    row()
                        .items_center()
                        .gap(12.0)
                        .child(icon(mark, 16.0).color(tint))
                        .child(
                            col()
                                .gap(4.0)
                                .child(line(label, medium).color(t.text))
                                .child(line(note, caption).color(t.text_2)),
                        ),
                );
                if permission.is_some() {
                    buttons.push(next());
                }
                if permission == Some(Permission::Denied) {
                    area = area.child(row().pl(20.0).pt(12.0).child(b(
                        "Open Settings…",
                        Quiet,
                        A::OpenNotificationSettings,
                    )));
                }
            }
            (
                "Know when a branch needs attention",
                "Dispatch alerts you as soon as a branch diverges or when a sync fails after all retries. You’ll also get one summary of changes per sync cycle.",
            )
        }
        LoginStep => {
            buttons.extend([skip(), next()]);
            let mut choice = row().w_full().px(12.0).items_center();
            let explanation = if o.login_needs_approval {
                choice = choice
                    .pr(4.0)
                    .gap(12.0)
                    .child(icon(&SHIELD_ALERT, 16.0).color(purple))
                    .child(
                        col()
                            .gap(4.0)
                            .child(line("Allow Dispatch to open at login", medium).color(t.text))
                            .child(
                                line(
                                    "System Settings › General › Login Items & Extensions",
                                    caption,
                                )
                                .color(t.text_2),
                            ),
                    )
                    .child(spacer())
                    .child(b("Open Settings", Quiet, A::OpenLoginItems));
                "Dispatch won’t open at login until you approve it in System Settings. You can continue setup and give approval later."
            } else {
                choice = choice
                    .justify_between()
                    .child(line("Open Dispatch at login", medium).color(t.text))
                    .child(pressable(
                        dispatch_switch(t, o.open_at_login).label("Open Dispatch at login"),
                        on(A::OpenAtLogin),
                    ));
                "Dispatch syncs your repos only while it’s running. Open it automatically when you log in so you don’t miss a scheduled sync."
            };
            area = area
                .pt(if o.login_needs_approval { 9.5 } else { 8.0 })
                .child(choice);
            ("Start when you log in", explanation)
        }
        RepositoryStep => {
            buttons.extend([
                skip(),
                b("Add Repository…", Primary, A::Choose).label("Add Repository"),
            ]);
            area = area.pt(10.0).child(
                el().size(560.0, 120.0)
                    .pixels(&MENU)
                    .label("Dispatch lives in your menu bar."),
            );
            (
                "Add your first repository",
                "Dispatch checks your Git repository and shows which branch and remote it will sync before you confirm.",
            )
        }
    };
    let (w, h) = grid::ONBOARDING_SIZE;
    let key = format!("onboarding-{}", o.step.index());
    col()
        .size(w, h)
        .fill(t.surface)
        .radius(12.0)
        .stroke(1.0, t.line)
        .clip_rounded(12.0)
        .child(
            row()
                .w_full()
                .h(36.0)
                .px(14.0)
                .items_center()
                .window_drag()
                .child(window_controls(chrome)),
        )
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .grow(1.0)
                .pt(12.0)
                .gap(
                    if permission == Some(Permission::NotAsked) && o.step == NotificationsStep {
                        7.0
                    } else {
                        20.0
                    },
                )
                .child(
                    col()
                        .w_full()
                        .px(40.0)
                        .gap(22.0)
                        .child(progress(t, o.step))
                        .child(
                            col()
                                .w_full()
                                .gap(9.5)
                                .child(
                                    line(title, ty::TITLE.tracking(0.0).family(SANS)).color(t.text),
                                )
                                .child(text(copy).wrap().font(body.lh(18.0)).color(t.text_2)),
                        ),
                )
                .child(if o.step == RepositoryStep {
                    area
                } else {
                    area.px(40.0)
                }),
        )
        .child(
            row()
                .key(format!("{key}-actions"))
                .w_full()
                .px(40.0)
                .pb(24.0)
                .gap(8.0)
                .justify_end()
                .children(buttons),
        )
}
