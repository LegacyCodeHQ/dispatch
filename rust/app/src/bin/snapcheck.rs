//! Renders every gallery scene headless at 2× and compares it with its reference image.
//!
//! ```sh
//! cargo build -p dispatch && cargo run -p dispatch --bin snapcheck [-- FILTER] [--font-smoothing MODE]
//! ```
//!
//! For each shot in `dispatch_app::catalog`, it runs `dispatch --snap` with the scene, theme and
//! size, lines the render up with the reference (see `catalog::Frame`), and writes to
//! `rust/target/snapshots/`: the render, a comparison strip (reference | render | difference ×4)
//! and `report.txt`. The scores and thresholds are described in the crate README. Exits
//! non-zero when a shot fails its threshold or cannot be rendered.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use dispatch_app::catalog::{self, Frame, Shot};

/// A pixel differs when a channel is off by more than this (of 255) after compositing.
const PIXEL_TOLERANCE: i32 = 64;
const MAX_MEAN: f64 = 4.0;
const MAX_OFF_PERCENT: f64 = 1.5;

struct Image {
    w: usize,
    h: usize,
    /// Straight-alpha RGBA.
    px: Vec<u8>,
}

impl Image {
    fn at(&self, x: i64, y: i64) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return [0, 0, 0, 0];
        }
        let i = (y as usize * self.w + x as usize) * 4;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }
}

fn read_png(path: &Path) -> Result<Image, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        png::ColorType::Rgb => buf[..w * h * 3].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..w * h * 2].chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf[..w * h].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => return Err(format!("{}: unsupported colour type {other:?}", path.display())),
    };
    Ok(Image { w, h, px })
}

fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

/// `top` over an opaque `backdrop`.
fn over(top: [u8; 4], backdrop: [u8; 3]) -> [i32; 3] {
    let a = top[3] as i32;
    std::array::from_fn(|c| (top[c] as i32 * a + backdrop[c] as i32 * (255 - a) + 127) / 255)
}

/// A finished shot: its order, name, framing and score.
type Outcome = (usize, String, Result<Score, String>);

struct Score {
    mean: f64,
    off_percent: f64,
    shift: (i64, i64),
}

type Rect = (i64, i64, i64, i64);

/// Where the reference's compared rectangle is, and which shifts of the render to try.
fn placement(shot: &Shot, reference: &Image) -> (Rect, std::ops::RangeInclusive<i64>) {
    let (rw, rh) = (reference.w as i64, reference.h as i64);
    match shot.frame {
        Frame::Stage => ((0, 0, rw, rh), -2..=2),
        Frame::Window { width, height } => {
            let (w, h) = ((width * 2.0) as i64, (height * 2.0) as i64);
            (((rw - w) / 2, (catalog::WINDOW_TOP * 2.0) as i64, w.min(rw), h.min(rh)), -3..=3)
        }
    }
}

/// Compares the reference's rectangle with the render, finding the best shift. A reference
/// pixel `p` (relative to the rectangle) is compared with render pixel `p + shift`.
fn compare(reference: &Image, render: &Image, rect: Rect, shifts: std::ops::RangeInclusive<i64>, backdrop: [u8; 3]) -> Score {
    let (ox, oy, w, h) = rect;
    let diff_at = |x: i64, y: i64, sx: i64, sy: i64| -> (i32, i32) {
        let a = over(reference.at(ox + x, oy + y), backdrop);
        let b = over(render.at(x + sx, y + sy), backdrop);
        let d: [i32; 3] = std::array::from_fn(|c| (a[c] - b[c]).abs());
        (d[0] + d[1] + d[2], d[0].max(d[1]).max(d[2]))
    };
    // Coarse search on every third pixel, then score the winner on every pixel.
    let mut best = (i64::MAX, (0, 0));
    for sy in shifts.clone() {
        for sx in shifts.clone() {
            let mut total = 0i64;
            for y in (0..h).step_by(3) {
                for x in (0..w).step_by(3) {
                    total += diff_at(x, y, sx, sy).0 as i64;
                }
            }
            if total < best.0 {
                best = (total, (sx, sy));
            }
        }
    }
    let (sx, sy) = best.1;
    let (mut sum, mut off) = (0i64, 0i64);
    for y in 0..h {
        for x in 0..w {
            let (s, m) = diff_at(x, y, sx, sy);
            sum += s as i64;
            off += (m > PIXEL_TOLERANCE) as i64;
        }
    }
    let n = (w * h).max(1) as f64;
    Score { mean: sum as f64 / (n * 3.0), off_percent: off as f64 * 100.0 / n, shift: (sx, sy) }
}

/// reference | render | difference ×4, side by side, composited on the backdrop.
fn strip(reference: &Image, render: &Image, rect: Rect, score: &Score, backdrop: [u8; 3]) -> (usize, usize, Vec<u8>) {
    let (ox, oy, w, h) = rect;
    let (w, h) = (w as usize, h as usize);
    let gap = 8;
    let sw = w * 3 + gap * 2;
    let mut out = vec![255u8; sw * h * 4];
    for y in 0..h {
        for x in 0..w {
            let a = over(reference.at(ox + x as i64, oy + y as i64), backdrop);
            let b = over(render.at(x as i64 + score.shift.0, y as i64 + score.shift.1), backdrop);
            let d: [i32; 3] = std::array::from_fn(|c| 255 - ((a[c] - b[c]).abs() * 4).min(255));
            for (panel, rgb) in [a, b, d].iter().enumerate() {
                let i = (y * sw + panel * (w + gap) + x) * 4;
                out[i..i + 4].copy_from_slice(&[rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, 255]);
            }
        }
    }
    (sw, h, out)
}

fn canvas_size(shot: &Shot, reference: &Image) -> (f32, f32) {
    match shot.frame {
        Frame::Stage => (reference.w as f32 / 2.0, reference.h as f32 / 2.0),
        Frame::Window { width, height } => (width, height),
    }
}

fn name_of(shot: &Shot) -> String {
    shot.reference.trim_end_matches(".png").replace('/', "-")
}

// Small Settings controls occupy too little of a 760 x 600 window to
// fail the whole-image score. Check their ink in 2x crops independently.
// Rotation changes the position of the sync strokes, not their color.
fn settings_controls(scene: &str, image: &Image, source: &str) -> Result<(), String> {
    let indicator = match scene {
        "s-prefs-syncing" => Some([224, 122, 44]),
        "s-prefs-missing" => Some([255, 180, 171]),
        "s-prefs-local" | "s-prefs-remote" => Some([243, 236, 158]),
        "s-prefs-repository" | "s-prefs-paused" | "s-prefs-overflow" | "s-prefs-untracked"
        | "s-prefs-push" | "s-prefs-pull" | "s-prefs-split" => None,
        _ => return Ok(()),
    };
    let ink = |(x,y,w,h): Rect, rgb: [u8; 3]| {
        (y..y+h).map(|j| (x..x+w).filter(|&i| {
            let pixel = image.at(i,j);
            pixel[3] > 220 && (0..3).all(|k|pixel[k].abs_diff(rgb[k]) <= 20)
        }).count()).sum::<usize>()
    };
    if let Some(rgb) = indicator {
        if ink((370, 454, 44, 44), rgb) < 30 {
            return Err(format!("{source}: missing or wrong sidebar indicator"));
        }
    }
    // Both labels must be visible in their own slots. Only Resume is filled.
    let neutral = [243,238,226];
    let first = (840,1120,280,56);
    let forget = (1136,1120,336,56);
    let resume = scene == "s-prefs-paused";
    if ink(forget, neutral) < 200 || ink(first, if resume { [224,122,44] } else { neutral }) < 200
        || ink((840,1120,632,56),[255,180,171]) > 30 {
        return Err(format!("{source}: incorrect repository footer actions"));
    }
    Ok(())
}

fn run_shot(shot: &Shot, app: &Path, refs: &Path, out: &Path, extra: &[String]) -> Result<Score, String> {
    let reference = read_png(&refs.join(shot.reference))?;
    let stem = name_of(shot);
    let render_path = out.join(format!("{stem}.png"));
    let (w, h) = canvas_size(shot, &reference);
    let output = Command::new(app)
        .args(["--snap", &render_path.to_string_lossy(), "--scene", shot.scene, "--size", &format!("{w}x{h}")])
        .args(["--theme", if shot.dark { "dark" } else { "light" }, "--scale", "2"])
        .args(if shot.scene.starts_with("s-scroll-") { &["--settle"][..] } else { &[] })
        .args(extra)
        .output()
        .map_err(|e| format!("{}: {e}", app.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("render failed: {}", stderr.lines().last().unwrap_or("")));
    }
    let render = read_png(&render_path)?;
    let backdrop = if shot.dark { [0x17, 0x19, 0x1D] } else { [0xFF, 0xFF, 0xFF] };
    let (rect, shifts) = placement(shot, &reference);
    let score = compare(&reference, &render, rect, shifts, backdrop);
    let (sw, sh, rgba) = strip(&reference, &render, rect, &score, backdrop);
    write_png(&out.join(format!("{stem}.compare.png")), sw, sh, &rgba)?;
    settings_controls(shot.scene, &reference, "reference")?;
    settings_controls(shot.scene, &render, "native")?;
    Ok(score)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut filter = None;
    // The reference renderer rasterises text in plain grayscale; Rune's `off` mode is the closest (see README).
    let mut extra = vec!["--font-smoothing".to_owned(), "off".to_owned()];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--font-smoothing" && i + 1 < args.len() {
            extra = vec![args[i].clone(), args[i + 1].clone()];
            i += 2;
        } else {
            filter = Some(args[i].clone());
            i += 1;
        }
    }

    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let refs = crate_dir.join("../../design/reference");
    let out = crate_dir.join("../target/snapshots");
    std::fs::create_dir_all(&out).expect("create rust/target/snapshots");
    let app = std::env::current_exe().expect("own path").with_file_name("dispatch");
    if !app.exists() {
        eprintln!("snapcheck: {} is missing; run `cargo build -p dispatch` first", app.display());
        std::process::exit(2);
    }

    if filter.as_deref().is_none_or(|f| "panel-feedback".contains(f)) {
        panel_feedback(&app, &out).expect("panel pointer colors");
        println!("Panel hover and press checks passed");
    }
    let shots: Vec<Shot> = catalog::shots()
        .into_iter()
        .filter(|s| filter.as_deref().is_none_or(|f| s.reference.contains(f) || s.scene.contains(f)))
        .collect();
    if shots.is_empty() && filter.as_deref() != Some("panel-feedback") {
        eprintln!("snapcheck: no matching reference images for {filter:?}");
        std::process::exit(2);
    }
    let next = Mutex::new(0usize);
    let rows: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = {
                        let mut n = next.lock().unwrap();
                        *n += 1;
                        *n - 1
                    };
                    let Some(shot) = shots.get(index) else { break };
                    let result = run_shot(shot, &app, &refs, &out, &extra);
                    rows.lock().unwrap().push((index, name_of(shot), result));
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by_key(|row| row.0);

    let mut report = format!("{:<52} {:>7} {:>7}  {:>7}  {:>9}  result\n", "shot", "mean", "off %", "shift", "limits");
    let mut failures = 0;
    for (_, name, result) in &rows {
        let (max_mean, max_off) = (MAX_MEAN, MAX_OFF_PERCENT);
        match result {
            Ok(s) => {
                let pass = s.mean <= max_mean && s.off_percent <= max_off;
                failures += usize::from(!pass);
                let shift = format!("{},{}", s.shift.0, s.shift.1);
                let verdict = if pass { "ok" } else { "FAIL" };
                let limits = format!("{max_mean}/{max_off}");
                report.push_str(&format!("{name:<52} {:>7.2} {:>7.2}  {shift:>7}  {limits:>9}  {verdict}\n", s.mean, s.off_percent));
            }
            Err(e) => {
                failures += 1;
                report.push_str(&format!("{name:<52} error: {e}\n"));
            }
        }
    }
    report.push_str(&format!(
        "\n{} shots, {failures} failing (limits: mean/off %; a pixel is off past {PIXEL_TOLERANCE}/255)\n",
        rows.len()
    ));
    print!("{report}");
    if let Ok(mut f) = File::create(out.join("report.txt")) {
        let _ = f.write_all(report.as_bytes());
    }
    println!("renders and comparison strips: {}", out.canonicalize().unwrap_or(out).display());
    std::process::exit(if failures == 0 { 0 } else { 1 });
}

// Exercise actual press ownership. A static gallery render cannot cover these states.
fn panel_feedback(app: &Path, out: &Path) -> Result<(), String> {
    // Pointer and clear background sample in points in the 497 pt gallery stage.
    for (name, page, x, y, sample_x, hover, pressed) in [
        ("repository", "home", 161, 146, 360, 0x34283D, 0x504454),
        ("menu", "home", 150, 330, 360, 0x34283D, 0x504454),
        ("brand", "home", 220, 364, 176, 0x1E1328, 0x493F4D),
        ("back", "details", 74, 72, 65, 0x493F4D, 0x493F4D),
        ("sync", "details", 422, 171, 412, 0x493F4D, 0x493F4D),
    ] {
        for (state, expected) in [("hover", hover), ("press", pressed)] {
            let input = out.join("panel-feedback.json");
            let snap = out.join(format!("panel-{name}-{state}.png"));
            let event = |kind: &str, time: f32| format!(r#"{{"t":{time},"type":"{kind}","x":{x},"y":{y}}}"#);
            let mut events = vec![event("move", 0.02)];
            if state == "press" { events.push(event("down", 0.2)); }
            std::fs::write(&input, format!(r#"{{"events":[{}]}}"#, events.join(","))).map_err(|e| e.to_string())?;
            let output = Command::new(app)
                .args(["--scene", &format!("s-home-calm-{page}"), "--size", "497x620", "--theme", "dark", "--scale", "2"])
                .arg("--script").arg(input).args(["--at", "0.5", "--snap"]).arg(&snap)
                .output().map_err(|e| e.to_string())?;
            if !output.status.success() { return Err(String::from_utf8_lossy(&output.stderr).into_owned()); }
            let image = read_png(&snap)?;
            let pixel = image.at(sample_x * 2, y * 2);
            let matches = |pixel: [u8; 4], rgb: u32, tolerance: u8| {
                (0..3).all(|i| pixel[i].abs_diff((rgb >> (16 - i * 8)) as u8) <= tolerance)
            };
            if !matches(pixel, expected, 2) {
                return Err(format!("{name} {state}: expected #{expected:06X}, got {pixel:?}"));
            }
            if matches!(name, "repository" | "menu") {
                // The panel spans x=48.5..448.5 pt. Sample inside both edges,
                // including the area beyond the chevron or keyboard shortcut.
                for edge in [51, 446] {
                    if !matches(image.at(edge * 2, y * 2), expected, 2) {
                        return Err(format!("{name} {state}: row fill missing at x={edge}"));
                    }
                }
                let (glyph, start) = if name == "repository" { ("chevron", 418) } else { ("shortcut", 410) };
                if !(start * 2..433 * 2).any(|i| {
                    ((y - 12) * 2..(y + 12) * 2).any(|j| matches(image.at(i, j), 0xD6CBEA, 15))
                }) {
                    return Err(format!("{name} {state}: missing secondary ink on {glyph}"));
                }
            }
            if name == "repository" {
                // The check has no top arc and its right stroke reaches the upper right.
                let ink = |x, y| matches(image.at(x, y), 0xD6CBEA, 36);
                if (190..195).any(|x| (292..296).any(|y| ink(x, y)))
                    || !(198..202).any(|x| (296..301).any(|y| ink(x, y))) {
                    return Err(format!("repository {state}: expected a check before the last sync time"));
                }
            }
            // Check solid ink inside the glyph or label, allowing for antialiasing.
            let (left, right, ink) = match name {
                "brand" => (186, 234, if state == "press" { 0xF3EEE2 } else { 0xD6CBEA }),
                "repository" => (90, 132, 0xF3EEE2),
                "menu" => (64, 170, 0xF3EEE2),
                _ => (x - 8, x + 8, if state == "press" { 0xE07A2C } else { 0xF3EEE2 }),
            };
            if !(left*2..right*2).any(|i| ((y-14)*2..(y+14)*2).any(|j| matches(image.at(i,j), ink, 15))) {
                return Err(format!("{name} {state}: missing foreground #{ink:06X}"));
            }
        }
    }
    Ok(())
}
