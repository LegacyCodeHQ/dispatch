//! A stale notification never borrows the tray window or changes its focus.
use crate::{
    components::line,
    icons,
    theme::{Stroke, Theme, repository_theme},
};
use rune::{Color, Cx, El, Family, OverlayHandle, OverlaySpec, ScreenEdge, TextStyle, col, el, icon, row};
use std::sync::Mutex;

pub(crate) struct DesktopToast {
    overlay: OverlayHandle<String>,
    current: Mutex<u64>,
}
impl DesktopToast {
    pub fn attach<S: 'static>(app: &mut rune::App<S>) -> Self {
        let spec = OverlaySpec::new("Dispatch notification", (562.0, 90.0), view)
            .edge(ScreenEdge::Bottom)
            .align(rune::Align::Center)
            .margin(88.0)
            .interactive(false);
        Self {
            overlay: app.overlay(spec, String::new()),
            current: Mutex::new(0),
        }
    }
    pub fn show(&'static self, branch: &str, path: &str) {
        let body = stopped(branch, crate::present::repository_name(path));
        let id = {
            let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
            *current = current.wrapping_add(1);
            self.overlay.update(move |s, _| *s = body);
            self.overlay.show();
            *current
        };
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            self.expire(id);
        });
    }
    pub fn expire(&self, id: u64) -> bool {
        let current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if *current != id {
            return false;
        }
        self.overlay.hide();
        true
    }
    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        *self.current.lock().unwrap()
    }
}
fn stopped(branch: &str, repo: &str) -> String {
    format!("Dispatch is no longer tracking {branch} in {repo}.")
}
fn view(body: &String, _: &mut Cx<String>) -> El {
    pill("Branch no longer tracked", body)
}
pub fn example(scene: &str) -> El {
    match scene {
        "toast-warning" => pill("Warning", "Sync paused. Check your connection."),
        "toast-error" => pill("Error", "Dispatch couldn’t save your changes."),
        _ => pill("Branch no longer tracked", &stopped("develop", "notes")),
    }
    .fill(Color::srgb(0x18191c))
}
fn pill(title: &str, body: &str) -> El {
    let t = repository_theme(&Theme::new(true));
    let (glyph, color) = match title {
        "Warning" => (&icons::TRIANGLE_EXCLAMATION_POINT, t.pull_warning),
        "Error" => (&icons::CIRCLE_X, t.pull_error),
        _ => (&icons::INFO, t.text_2),
    };
    let font = TextStyle::new(13.0, 500.0)
        .lh(16.0)
        .family(Family::Named("Public Sans"));
    let width = (rune::text::measure(body, &[], font, None).0.ceil() + 72.0).clamp(300.0, 520.0);
    let mark = el()
        .size(34.0, 34.0)
        .radius(17.0)
        .gradient(Color::srgb(0x498aff), Color::srgb(0x2563eb))
        .center()
        .child(icon(&icons::GIT_BRANCH, 20.0).color(Color::WHITE));
    let reason = row()
        .items_center()
        .gap(5.0)
        .child(icon(glyph, 14.0).color(color))
        .child(
            line(
                title,
                TextStyle::new(11.0, 600.0)
                    .lh(14.0)
                    .family(Family::Named("Public Sans")),
            )
            .color(color),
        );
    let content = col()
        .grow(1.0)
        .shrink()
        .pb(1.5)
        .gap(2.5)
        .child(reason)
        .child(line(body, font).color(t.text).truncate_middle());
    el().w_full().h_full().center().pb(8.0).child(
        row()
            .w(width)
            .h(48.0)
            .radius(24.0)
            .pl(6.5)
            .pr(14.0)
            .gap(13.0)
            .items_center()
            .fill(Color::srgb(0x2d2335))
            .stroke(1.0, Color::srgb(0x493f4d))
            .shadow(4.0, 14.0, Color::BLACK.alpha(0.4))
            .child(mark)
            .child(content),
    )
}
