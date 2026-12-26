use super::*;
use dispatch::{LookupResult as ResultState, UpdatePhase as Phase, UpdateSurface as Surface};
use rune::{Beat, Easing, Sequence};

pub(super) fn section(t: &Theme, s: &Settings, on: On<'_, A>) -> El {
    let (phase, result, version) = &s.update;
    let retry = match result {
        ResultState::CheckError => Some("Dispatch couldn’t check for updates."),
        ResultState::DownloadError => Some("Dispatch couldn’t download the update."),
        _ => None,
    };
    if matches!(phase, Phase::UpdateReady | Phase::UpdateFailed) || retry.is_some() {
        let surface = if *phase == Phase::UpdateReady {
            Surface::ReadyNotice
        } else {
            Surface::FailureNotice
        };
        return crate::screens::panel::current::update::banner(
            t,
            &surface,
            version,
            retry,
            &|act| {
                if retry.is_some() {
                    return on(A::CheckUpdates);
                }
                if let crate::screens::panel::PanelAct::Update(event) = act {
                    on(A::Update(event))
                } else {
                    None
                }
            },
        )
        .unwrap();
    }
    if matches!(phase, Phase::UpdateChecking | Phase::UpdateDownloading) {
        const SLIDE: &[Beat] = &[
            Beat::new(0.).translate(0., 0.),
            Beat::new(1.).translate(368., 0.).easing(Easing::LINEAR),
            Beat::new(2.).translate(0., 0.).easing(Easing::LINEAR),
        ];
        let message = if *phase == Phase::UpdateChecking {
            "Checking for updates…".to_string()
        } else {
            format!("Downloading Dispatch {version}…")
        };
        return col()
            .w_full()
            .gap(12.)
            .child(line(message, ty::BODY_STRONG.family(SANS)).color(t.text))
            .child(
                el().key("update-progress")
                    .w_full()
                    .h(4.)
                    .radius(2.)
                    .fill(t.control_line)
                    .child(
                        el().size(124., 4.)
                            .radius(2.)
                            .fill(t.accent)
                            .sequence(Sequence::new(SLIDE).repeating()),
                    ),
            );
    }
    let text = if *result == ResultState::AlreadyCurrent {
        row()
            .items_center()
            .gap(8.)
            .child(icon(&icons::CIRCLE_CHECK, 16.).color(t.calm))
            .child(line("Dispatch is up to date.", ty::BODY_STRONG.family(SANS)).color(t.text))
    } else {
        col()
            .gap(8.)
            .child(line("Software updates", ty::BODY_STRONG.family(SANS)).color(t.text))
            .child(body(t, "Dispatch checks for updates automatically.").color(t.text_2))
    };
    let button = button(
        t,
        "Check for Updates…",
        ButtonKind::Secondary,
        ButtonSize::Regular,
    );
    row()
        .w_full()
        .items_center()
        .child(text)
        .child(spacer())
        .child(if s.can_update {
            pressable(button, on(A::CheckUpdates))
        } else {
            button
                .disabled(true)
                .opacity(0.5)
                .help("Available in packaged builds")
        })
}
