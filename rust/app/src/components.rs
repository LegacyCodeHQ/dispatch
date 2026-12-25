//! The design's components, leaf first. Each takes the theme and plain values and returns an
//! element; none keeps state. Names match the reference components (`ToneMark` is `tone_mark`).

use rune::{Align, Color, El, Icon, TextStyle, TxHandler, col, el, icon, row, text};

use crate::icons;
use crate::present;
use crate::theme::{Stroke, Theme, elevation, grid, radius, ty};
use crate::view_model::{Fix, MenuRow, NewBranch, Now, RowCopy, Tone};

pub(crate) fn recovery_mark(t: &Theme, severity: &dispatch::PullSeverity) -> (El, Color) {
    use dispatch::PullSeverity::*;
    // Optical offsets from the center of the 14 pt first line.
    let (glyph, color, dy) = match severity {
        PullInfo => (&icons::CLOCK, t.text_2, 0.5),
        PullWarning => (&icons::TRIANGLE_EXCLAMATION_POINT, t.pull_warning, -0.5),
        PullError => (&icons::CIRCLE_X, t.pull_error, -0.5),
    };
    let mark = el().size(12.0, 14.0).pt(1.0 + dy).pb(1.0 - dy).center()
        .child(icon(glyph, 12.0).color(color).a11y_hidden());
    (mark, color)
}

pub fn rotating_sync(t: &Theme, size: f32) -> El {
    use rune::{Beat, Easing, Sequence};
    const TURN: &[Beat] =
        &[Beat::new(0.0).rotate(0.0), Beat::new(1.0).rotate(std::f32::consts::TAU).easing(Easing::LINEAR)];
    icon(&icons::REFRESH_CW, size).color(t.accent).sequence(Sequence::new(TURN).repeating())
}

/// One line of text, sized to whole points as the design sizes text boxes: Rune measures to
/// a 64th of a point, the reference rounds a text's box up, and hugging controls follow its width.
pub fn line(words: impl Into<String>, style: TextStyle) -> El {
    let words: String = words.into();
    let (w, _) = rune::text::measure(&words, &[], style, None);
    text(words).font(style).w(w.ceil())
}

/// Gives an element its press handler, if it has one; without one (snapshots) it stays inert.
pub fn pressable(e: El, handler: Option<TxHandler>) -> El {
    match handler {
        Some(h) => e.on_press(h),
        None => e,
    }
}

/// A flexible gap that pushes what follows to the end of a row.
pub fn spacer() -> El {
    el().grow(1.0).h(1.0)
}

/// A one-point rule across a column.
pub fn separator(t: &Theme) -> El {
    el().w_full().h(1.0).fill(t.line)
}

/// A 10-point mark for a tone, in a 16-point box: a filled dot when something needs you, a ring
/// with a dot while a retry waits, an open ring when all is well.
pub fn tone_mark(t: &Theme, tone: Tone) -> El {
    // A 1.5-point ring centred on a 10-point circle: an 11.5-point box with the border inside.
    let ring = |c| el().size(11.5, 11.5).radius(5.75).border(1.5, c).pixel_snap(false).center();
    let mark = match tone {
        Tone::NeedsYou => el().size(10.0, 10.0).radius(5.0).fill(t.needs),
        Tone::Waiting => ring(t.wait).child(el().size(4.0, 4.0).radius(2.0).fill(t.wait)),
        Tone::Calm => ring(t.calm),
    };
    el().size(16.0, 16.0).center().child(mark)
}

/// A status word on its tone's wash.
pub fn status_pill(t: &Theme, label: &str, tone: Tone) -> El {
    let (fg, wash) = match tone {
        Tone::NeedsYou => (t.needs, t.needs_wash),
        Tone::Waiting => (t.wait, t.wait_wash),
        Tone::Calm => (t.text_2, t.surface_2),
    };
    row()
        .px(8.0)
        .py(2.0)
        .radius(radius::FULL)
        .fill(wash)
        .child(line(label.to_owned(), ty::CAPTION_STRONG).color(fg))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one action a screen leads with.
    Primary,
    Secondary,
    /// Text only, for actions inside notices.
    Quiet,
    /// A secondary button whose label warns: stopping, removing.
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    /// 28 high, 12 at the sides, 13-point label.
    Regular,
    /// 24 high, 10 at the sides, 12-point label.
    Small,
}

/// A push button.
pub fn button(t: &Theme, label: &str, kind: ButtonKind, size: ButtonSize) -> El {
    styled_button(t, label, kind, size, ty::BODY_STRONG)
}

/// Use the same button chrome with the screen's regular type style.
pub fn styled_button(t: &Theme, label: &str, kind: ButtonKind, size: ButtonSize, regular: TextStyle) -> El {
    let (h, px, font) = match size {
        ButtonSize::Regular => (28.0, 12.0, regular),
        ButtonSize::Small => (24.0, 10.0, ty::CALLOUT_STRONG),
    };
    let base = row().role("button").label(label.to_owned()).h(h).items_center().radius(radius::SM);
    let (body, fg) = match kind {
        ButtonKind::Primary => (elevation::control(base.px(px).fill(t.accent).stroke(1.0, t.accent)), t.on_accent),
        ButtonKind::Secondary => {
            (elevation::control(base.px(px).fill(t.control).stroke(1.0, t.control_line)), t.text)
        }
        ButtonKind::Danger => {
            (elevation::control(base.px(px).fill(t.control).stroke(1.0, t.control_line)), t.needs)
        }
        ButtonKind::Quiet => (base.px(8.0), t.accent),
    };
    let body = match kind {
        ButtonKind::Primary => body.hover_fill(t.action_hover).press_fill(t.action_pressed),
        _ => secondary_feedback(body, t),
    };
    if kind == ButtonKind::Quiet && t.dark {
        return body.hover_group().press_group().child(link_ink(line(label, font), t));
    }
    body.child(line(label.to_owned(), font).color(fg))
}

pub fn secondary_feedback(control: El, t: &Theme) -> El {
    if t.dark {
        control.hover_fill(Color::WHITE.alpha(0.08)).press_fill(Color::WHITE.alpha(0.15))
    } else {
        control.hover_fill(t.surface_2).press_fill(t.control_line)
    }
}

/// An on/off switch, 32 × 18 with a 14-point knob.
pub fn switch(t: &Theme, on: bool) -> El {
    let knob = elevation::knob(el().size(14.0, 14.0).radius(7.0).fill(Color::WHITE), 0.2);
    let track = row()
        .role("switch")
        .checked(on)
        .size(32.0, 18.0)
        .padding(2.0)
        .radius(9.0)
        .fill(if on { t.accent } else { t.control_line });
    let track = if on {
        track.justify_end().hover_fill(t.action_hover).press_fill(t.action_pressed)
    } else {
        track
    };
    track.child(knob)
}

/// A segmented control; `selected` indexes `options`.
pub fn segmented(t: &Theme, options: &[&str], selected: usize) -> El {
    segmented_with(t, options, selected, |_| None)
}

/// A segmented control whose segments do what `on` gives for their index.
pub fn segmented_with(t: &Theme, options: &[&str], selected: usize, on: impl Fn(usize) -> Option<TxHandler>) -> El {
    let mut bar = row()
        .role("radiogroup")
        .h(24.0)
        .padding(2.0)
        .gap(2.0)
        .radius(radius::SM)
        .fill(t.surface_2)
        .stroke(1.0, t.line);
    for (i, option) in options.iter().enumerate() {
        let segment = row().role("radio").checked(i == selected).h_full().px(10.0).items_center().radius(radius::XS);
        let segment = pressable(segment, on(i));
        bar = bar.child(if i == selected {
            elevation::knob(segment.fill(t.control), 0.12)
                .child(line((*option).to_owned(), ty::CALLOUT_STRONG).color(t.text))
        } else {
            segment.child(line((*option).to_owned(), ty::CALLOUT_MEDIUM).color(t.text_2))
        });
    }
    bar
}

/// A pop-up button showing its value.
pub fn popup(t: &Theme, value: &str) -> El {
    elevation::control(
        row()
            .role("button")
            .label(value.to_owned())
            .h(24.0)
            .pl(10.0)
            .pr(6.0)
            .gap(8.0)
            .items_center()
            .radius(radius::SM)
            .fill(t.control)
            .stroke(1.0, t.control_line),
    )
    .child(line(value.to_owned(), ty::CALLOUT_MEDIUM).color(t.text))
    .child(icon(&icons::CHEVRONS_UP_DOWN, 12.0).color(t.text_2))
}

/// A small capitalised label over a group.
pub fn section_label(t: &Theme, label: &str) -> El {
    line(label.to_uppercase(), ty::LABEL).color(t.text_3)
}

/// What a notice says and the action it offers.
pub struct NoticeContent<'a> {
    pub icon: &'static Icon,
    pub icon_color: Color,
    pub title: &'a str,
    pub body: &'a str,
    pub action: Option<&'a str>,
}

/// A grey card explaining a condition, with an optional quiet action.
pub fn notice(t: &Theme, content: NoticeContent<'_>) -> El {
    notice_with(t, content, None)
}

/// A notice whose action does `on_action`.
pub fn notice_with(t: &Theme, content: NoticeContent<'_>, on_action: Option<TxHandler>) -> El {
    let mut card = row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .radius(radius::MD)
        .fill(t.surface_2)
        .child(icon(content.icon, 16.0).color(content.icon_color))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(1.0)
                .child(line(content.title.to_owned(), ty::CALLOUT_STRONG).color(t.text))
                .child(text(content.body.to_owned()).wrap().font(ty::CAPTION_PARAGRAPH).color(t.text_2)),
        );
    if let Some(action) = content.action {
        card = card.child(pressable(button(t, action, ButtonKind::Quiet, ButtonSize::Regular), on_action));
    }
    card
}

/// A row in the panel highlights when its fix is something only the person can do.
fn highlighted(row: &MenuRow) -> bool {
    row.tone == Tone::NeedsYou && matches!(row.fix, Fix::OpenTerminal | Fix::ChangeRemote)
}

/// One shared warning, even if several repositories are waiting.
pub fn storage_notice(t: &Theme) -> El {
    col().w_full().px(grid::PANEL_MARGIN).pt(10.0).child(
        col().key("storage-warning").w_full().gap(4.0).px(10.0).py(8.0)
            .radius(radius::MD).fill(t.needs_wash)
            .child(line("Dispatch can’t save changes", ty::BODY_STRONG).color(t.needs))
            .child(text("Pulls are paused. Check disk space and folder permissions. Quitting now may lose unsaved changes.")
                .w_full().wrap().font(ty::CALLOUT_PARAGRAPH).color(t.text))
    )
}

/// What a branch row's buttons do.
#[derive(Clone, Default)]
pub struct RowActions {
    pub stop_tracking: Option<TxHandler>,
    pub recreate: Option<TxHandler>,
    pub sync_now: Option<TxHandler>,
    pub open_terminal: Option<TxHandler>,
    pub change_remote: Option<TxHandler>,
    /// Highlight the row as one that needs you: a notification about it was chosen.
    pub highlight: bool,
}

fn sync_button(t: &Theme, phase: Option<&dispatch::SyncPhase>, handler: Option<TxHandler>) -> El {
    use dispatch::SyncPhase;
    use rune::{Beat, Easing, Sequence};
    match phase {
        Some(SyncPhase::NeedsAttention { .. }) =>
            button(t, "Sync now", ButtonKind::Secondary, ButtonSize::Regular)
                .disabled(true).opacity(0.55),
        Some(SyncPhase::WaitingForNetwork) =>
            button(t, "Waiting for network", ButtonKind::Secondary, ButtonSize::Regular)
                .disabled(true).opacity(0.55),
        Some(SyncPhase::Syncing) => {
            const TURN: &[Beat] = &[
                Beat::new(0.0).rotate(0.0),
                Beat::new(1.0).rotate(std::f32::consts::TAU).easing(Easing::LINEAR),
            ];
            let spinner = icon(&icons::LOADER, 14.0).color(t.text).a11y_hidden()
                .sequence(Sequence::new(TURN).repeating());
            row().role("button").label("Syncing").disabled(true).h(28.0).px(12.0).gap(6.0)
                .items_center().radius(radius::SM).fill(t.control).stroke(1.0, t.control_line)
                .child(spinner).child(line("Syncing", ty::BODY_STRONG).color(t.text)).opacity(0.55)
        }
        _ => pressable(button(t, "Sync now", ButtonKind::Secondary, ButtonSize::Regular), handler),
    }
}

/// One tracked branch in the panel: its mark, name, status, what happened and what to do.
pub fn branch_row(t: &Theme, row_: &MenuRow, copy: &RowCopy, now: Now) -> El {
    branch_row_with(t, row_, copy, now, RowActions::default())
}

/// A branch row whose buttons do what `actions` says.
pub fn branch_row_with(t: &Theme, row_: &MenuRow, copy: &RowCopy, now: Now, actions: RowActions) -> El {
    let status = copy.status.clone().unwrap_or_else(|| present::status_label(row_.status).to_owned());
    let busy = matches!(copy.sync, Some(dispatch::SyncPhase::Syncing | dispatch::SyncPhase::WaitingForNetwork));
    let next = copy.next.clone().unwrap_or_else(|| present::next_line(row_.next, now));

    let top = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(line(present::repository_name(&row_.path).to_owned(), ty::BODY_STRONG).color(t.text).truncate())
        .child(line(row_.branch.clone(), ty::MONO_SMALL).color(t.text_2).truncate_middle());
    let top = match present::incoming_count(row_, copy.sync.as_ref()) {
        Some(count) => top.child(line(format!("↓ {count}"), ty::CAPTION).color(t.text_2)),
        None => top,
    };
    let top = top
        .child(spacer())
        .child(status_pill(t, &status, if copy.recovery.is_some() { Tone::Calm } else { row_.tone }));

    let mut body = col().grow(1.0).shrink().gap(4.0).child(top);
    if let Some(detail) = copy.detail.clone().filter(|_| !busy) {
        body = body.child(text(detail).wrap().font(ty::CALLOUT_PARAGRAPH).color(t.text_2));
    }
    if let Some((severity, hint)) = copy.recovery.as_ref().filter(|_| !busy) {
        let (mark, color) = recovery_mark(t, severity);
        body = body.child(row().gap(4.0)
            .child(mark)
            .child(text(hint.clone()).shrink().wrap().font(ty::CAPTION_PARAGRAPH).color(color)));
    }
    if let Some(pending) = &copy.pending {
        body = body.child(line(pending.clone(), ty::MONO_SMALL).color(t.text));
    }
    let mut timing = col().gap(2.0);
    if let Some(last) = &copy.last_success {
        timing = timing.child(line(last.clone(), ty::MONO_SMALL).color(t.text_3));
    }
    let missing = matches!(copy.sync, Some(dispatch::SyncPhase::VerificationReadOnly | dispatch::SyncPhase::VerificationWarning | dispatch::SyncPhase::MissingWritable | dispatch::SyncPhase::MissingReadOnly));
    if !missing && !busy && copy.sync != Some(dispatch::SyncPhase::ConflictingRemotes) && !matches!(copy.sync, Some(dispatch::SyncPhase::NeedsAttention { .. })) {
        timing = timing.child(line(next, ty::MONO_SMALL).color(t.text_3));
        body = body.child(timing);
    } else if copy.last_success.is_some() {
        body = body.child(timing);
    }

    let RowActions { stop_tracking, recreate, sync_now, open_terminal, change_remote, highlight } = actions;
    let sync = |h| sync_button(t, copy.sync.as_ref(), h);
    let buttons: Vec<El> = match (row_.tone, row_.fix) {
        _ if copy.sync == Some(dispatch::SyncPhase::ConflictingRemotes) => vec![
            pressable(button(t, "Open in Terminal", ButtonKind::Primary, ButtonSize::Regular), open_terminal),
            sync(sync_now),
        ],
        _ if missing => {
            let mut choices = vec![pressable(button(t, "Stop tracking", ButtonKind::Secondary, ButtonSize::Regular), stop_tracking)];
            if copy.sync == Some(dispatch::SyncPhase::VerificationWarning) {
                choices.push(button(t, "Recreate remote branch", ButtonKind::Primary, ButtonSize::Regular).disabled(true).opacity(0.55));
            } else if copy.sync == Some(dispatch::SyncPhase::MissingWritable) {
                choices.push(pressable(button(t, "Recreate remote branch", ButtonKind::Primary, ButtonSize::Regular), recreate));
            }
            choices
        }
        (Tone::Calm, _) if copy.sync.is_none() => vec![],
        (_, Fix::OpenTerminal) => vec![
            pressable(button(t, "Open in Terminal", ButtonKind::Primary, ButtonSize::Regular), open_terminal),
            sync(sync_now),
        ],
        (_, Fix::ChangeRemote) => {
            let mut actions = vec![pressable(button(t, "Change Remote…", ButtonKind::Primary, ButtonSize::Regular), change_remote)];
            if copy.sync.is_some() { actions.push(sync(sync_now)); }
            actions
        }
        _ => vec![sync(sync_now)],
    };
    if !buttons.is_empty() {
        body = body.child(row().gap(8.0).pt(4.0).children(buttons));
    }

    let card = row()
        .w_full()
        .padding(grid::ROW_PADDING)
        .gap(grid::MARK_GAP)
        .radius(radius::MD)
        .child(tone_mark(t, row_.tone))
        .child(body);
    if highlight || highlighted(row_) { card.fill(t.needs_wash) } else { card }
}

/// The panel's top: a badge for the loudest tone, the headline and the counts. Without a tone
/// (no repositories yet) there is no badge.
pub fn panel_header(t: &Theme, tone: Option<Tone>, overall: &str, counts: &str) -> El {
    panel_header_with_priority(t, tone, overall, counts, None)
}

pub fn panel_header_with_priority(t: &Theme, tone: Option<Tone>, overall: &str, counts: &str, priority: Option<&dispatch::PanelPriority>) -> El {
    let words = col()
        .grow(1.0)
        .gap(2.0)
        .child(line(overall.to_owned(), ty::HEADLINE).color(t.text))
        .child(line(counts.to_owned(), ty::CAPTION).color(t.text_2));
    let mut header = row().w(grid::LEGACY_PANEL_WIDTH).pt(14.0).px(16.0).pb(12.0).gap(12.0).items_center();
    if let Some(priority) = priority {
        let (glyph, color) = match priority {
            dispatch::PanelPriority::ErrorHeader => (&icons::CIRCLE_X, t.pull_error),
            _ => (&icons::TRIANGLE_EXCLAMATION_POINT, t.pull_warning),
        };
        header = header.child(icon(glyph, 20.0).color(color));
    } else if let Some(tone) = tone {
        let (glyph, fg, wash) = match tone {
            Tone::NeedsYou => (&icons::HAND, t.needs, t.needs_wash),
            Tone::Waiting => (&icons::LOADER, t.wait, t.wait_wash),
            Tone::Calm => (&icons::CHECK, t.calm, t.calm_wash),
        };
        header = header.child(
            el().size(32.0, 32.0).radius(radius::MD).fill(wash).center().child(icon(glyph, 16.0).color(fg)),
        );
    }
    header.child(words)
}

/// A branch found that nobody decided about, with the two choices.
pub fn new_branch_row(t: &Theme, branch: &NewBranch) -> El {
    new_branch_row_with(t, branch, false, None, None)
}

pub fn track_key(path: &str, branch: &str) -> String {
    format!("track-{}-{path}-{branch}", path.len())
}

/// A new branch row whose Track and Leave alone do `track` and `leave`.
pub fn new_branch_row_with(t: &Theme, branch: &NewBranch, paused: bool, track: Option<TxHandler>, leave: Option<TxHandler>) -> El {
    let name = line(branch.branch.clone(), ty::MONO_SMALL).color(t.text_2).truncate_middle();
    let name = if paused { name.help("Track and Leave alone are unavailable until Dispatch can save changes.") } else { name };
    let decision = |button: El, handler| if paused { button.disabled(true).opacity(0.4) } else { pressable(button, handler) };
    row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(line(present::repository_name(&branch.path).to_owned(), ty::BODY_STRONG).color(t.text).truncate())
        .child(name)
        .child(spacer())
        .child(decision(button(t, "Track", ButtonKind::Primary, ButtonSize::Small).key(track_key(&branch.path, &branch.branch)), track))
        .child(decision(button(t, "Leave alone", ButtonKind::Secondary, ButtonSize::Small), leave))
}

/// A command at the foot of the panel, with its key equivalent.
pub fn menu_item(t: &Theme, label: &str, key: &str) -> El {
    row()
        .role("menuitem")
        .label(label.to_owned())
        .w_full()
        .h(24.0)
        .px(10.0)
        .radius(radius::SM)
        .justify_between()
        .items_center()
        .child(line(label.to_owned(), ty::BODY).color(t.text))
        .child(line(key.to_owned(), ty::BODY).color(t.text_3))
}

/// Where "Built with Buttermilk" leads.
pub const BUTTERMILK_URL: &str = "https://github.com/LegacyCodeHQ/buttermilk-lang";

/// "Built with" and the Buttermilk mark and wordmark.
pub fn built_with_buttermilk(t: &Theme) -> El {
    built_with_buttermilk_with(t, None)
}

/// "Built with Buttermilk" as a link: with a handler it takes the pointer cursor, and "Built
/// with" darkens to the secondary text colour under the pointer. At rest it looks the same.
pub fn built_with_buttermilk_with(t: &Theme, open: Option<TxHandler>) -> El {
    let linked = open.is_some();
    let built_with = line("Built with", ty::CAPTION).color(t.text_3);
    let mut mark = row()
        .label("Built with Buttermilk")
        .h(20.0)
        .gap(5.0)
        .items_center()
        .child(if linked { built_with.group_color(t.text_2).group_press().press_color(t.text) } else { built_with })
        .child(icon(&icons::BUTTERMILK_MARK, 12.0).color(t.bm_ink))
        .child(line("Buttermilk", ty::WORDMARK).color(t.bm_ink));
    if let Some(open) = open {
        mark = mark.role("link").w(166.0).h(24.0).center().radius(6.0)
            .hover_group().press_group().press_fill(t.text.alpha(0.2))
            .cursor(rune::Cursor::Pointer).on_press(open);
    }
    mark
}

/// Centred text, for empty states.
pub fn centred_paragraph(t: &Theme, words: &str) -> El {
    text(words.to_owned()).wrap().w_full().align(Align::Center).font(ty::CALLOUT_PARAGRAPH).color(t.text_2)
}

pub fn dispatch_switch(t: &Theme, on: bool) -> El {
    let control = switch(t, on);
    if !t.dark {
        return control;
    }
    if on {
        control.press_fill(Color::srgb(0xC66223))
    } else {
        control
            .fill(Color::srgb(0x685877))
            .hover_fill(Color::srgb(0x796987))
            .press_fill(Color::srgb(0x51415D))
    }
}

pub fn picker_feedback(control: El, t: &Theme) -> El {
    if t.dark {
        control.hover_fill(Color::srgb(0x372A40)).press_fill(Color::srgb(0x493A52))
    } else {
        secondary_feedback(control, t)
    }
}

pub fn link_ink(label: El, t: &Theme) -> El {
    if !t.dark { return label.color(t.accent); }
    label.color(t.action_hover).group_color(t.text).group_press().press_color(t.accent)
}

pub fn branch_selection(t: &Theme, checked: bool) -> El {
    let base = row().role("checkbox").checked(checked).hover_group().press_group();
    if t.dark {
        base.radius(3.).hover_fill(t.text.alpha(0.08)).press_fill(t.text.alpha(0.15))
    } else {
        base
    }
}
