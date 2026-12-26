use super::*;
use m::{UpdateEvent as Event, UpdateSurface as Surface};

pub(super) fn notice(
    t: &Theme,
    surface: &Surface,
    version: &str,
    actions: On<'_, PanelAct>,
) -> Option<El> {
    banner(t, surface, version, None, actions).map(|b| col().w_full().px(16.).pb(16.).child(b))
}

pub(crate) fn banner(
    t: &Theme,
    surface: &Surface,
    version: &str,
    error: Option<&str>,
    actions: On<'_, PanelAct>,
) -> Option<El> {
    let (glyph, words, label, event) = match surface {
        Surface::ReadyNotice => (
            line("🎁", TextStyle::new(13., 400.)).color(t.text),
            format!("Dispatch {version} is ready."),
            "Restart to Update",
            Event::RestartRequested,
        ),
        Surface::WaitingNotice => (
            icon(&icons::INFO, 16.).color(t.text_2),
            "Waiting for sync to finish…".into(),
            "Cancel Restart",
            Event::CancelRestart,
        ),
        Surface::FailureNotice => (
            icon(&icons::CIRCLE_X, 16.).color(t.pull_error),
            error
                .unwrap_or("Dispatch couldn’t install the update.")
                .into(),
            "Try Again",
            Event::RetryInstallation,
        ),
        _ => return None,
    };
    let primary = *surface != Surface::WaitingNotice;
    let button = row()
        .role("button")
        .label(label)
        .px(8.)
        .h(24.)
        .center()
        .radius(5.);
    let button = if primary {
        button
            .fill(t.accent)
            .hover_fill(t.action_hover)
            .press_fill(t.action_pressed)
    } else {
        secondary_feedback(button.fill(t.surface).stroke(1., t.control_line), t)
    };
    let button = button.child(
        line(label, ty::CAPTION_STRONG.family(SANS)).color(if primary {
            t.on_accent
        } else {
            t.text
        }),
    );
    let tint = if *surface == Surface::FailureNotice {
        t.pull_error
    } else {
        t.text_2
    };
    Some(
        row()
            .key("update-notice")
            .w_full()
            .h(48.)
            .px(12.)
            .items_center()
            .gap(8.)
            .radius(8.)
            .fill(tint.alpha(0.12))
            .child(el().size(16., 16.).center().child(glyph.a11y_hidden()))
            .child(
                el().grow(1.).shrink().child(
                    line(words, NAME)
                        .color(t.text)
                        .shrink()
                        .truncate()
                        .help_when_truncated(format!("Dispatch {version}")),
                ),
            )
            .child(on(button, actions, PanelAct::Update(event))),
    )
}

pub(super) fn installing(body: El, t: &Theme) -> El {
    use rune::{Beat, Easing, Sequence};
    const TURN: &[Beat] = &[
        Beat::new(0.).rotate(0.),
        Beat::new(1.)
            .rotate(std::f32::consts::TAU)
            .easing(Easing::LINEAR),
    ];
    body.child(
        col()
            .key("update-installing")
            .w_full()
            .h(153.)
            .center()
            .gap(16.)
            .child(
                icon(&icons::LOADER, 28.)
                    .color(t.accent)
                    .sequence(Sequence::new(TURN).repeating()),
            )
            .child(
                col()
                    .gap(6.)
                    .items_center()
                    .child(line("Installing update…", TITLE).color(t.text))
                    .child(
                        line("Dispatch will restart shortly.", ty::BODY.family(SANS))
                            .color(t.text_2),
                    ),
            ),
    )
    .child(separator(t))
    .child(footer(t, &crate::screens::inert))
}

pub(super) fn waiting(body: El, t: &Theme, p: &Panel, actions: On<'_, PanelAct>) -> El {
    let mut list = col().w_full().max_h(413.);
    for (index, repo) in p.repositories.iter().enumerate() {
        if index > 0 {
            list = list.child(separator(t))
        }
        let mut repo = repo.clone();
        if let Some(at) = repo.schedule.find('·') {
            repo.schedule.truncate(at)
        }
        list = list.child(repository_row(t, p, &repo, &crate::screens::inert, true));
    }
    let mut body = body
        .child(header(t, p))
        .child(notice(t, &Surface::WaitingNotice, "", actions).unwrap())
        .child(separator(t));
    if !p.repositories.is_empty() {
        body = body
            .child(list.scroll(ScrollSpec {
                stick_bottom: false,
            }))
            .child(separator(t))
    }
    body.child(footer(t, &crate::screens::inert))
}
