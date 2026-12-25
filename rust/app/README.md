# Dispatch (the Rune app)

Dispatch's macOS user interface, built with [Rune](https://github.com/anomalyco/rune) and checked against reference images headlessly.

```sh
cd rust
cargo run -p dispatch                      # the menu-bar app
cargo build -p dispatch && ./target/debug/snapcheck          # the snapshot check
./target/debug/snapcheck home-             # current repository panel examples
./target/debug/dispatch --list-scenes       # every scene the gallery renders
./target/debug/dispatch --snap out.png --scene s-home-calm-home --size 497x505 --theme dark --font-smoothing off
```

`make app` at the repository root builds the app, runs its tests and the check; `make check`
runs it too.

## Layout

| Module | What it holds |
| --- | --- |
| `theme` | The foundation: colour tokens for light and dark, the type scale, spacing, radii, elevation, grids, and `Stroke` (strokes centred on the edge, as the reference renderer draws them) |
| `icons` | The Lucide icons the design uses (ISC, `assets/icons/LUCIDE-LICENSE.txt`) and the Buttermilk mark |
| `components` | `tone_mark`, `status_pill`, `button`, `switch`, `segmented`, `popup`, `section_label`, `notice`, `branch_row`, `panel_header`, `new_branch_row`, `menu_item`, `built_with_buttermilk`, and `line` (a line of text sized to whole points) |
| `screens` | `panel`, `settings`, `onboarding`, `add_repository` |
| `view_model` | Mirrors of the Buttermilk model's types the views read |
| `present` | The words for model values: status labels, timing lines, policy names |
| `fixtures` | The data each reference screen shows |
| `gallery`, `catalog` | Every component and screen as a headless scene, and the reference each is checked against |
| `shell` | The menu-bar app: tray icon, panel, settings window |

Fonts are bundled (`assets/fonts`, with their licences) and registered through
`AppSpec::fonts`: Inter is the sans family, Geist Mono the mono family, and Bricolage Grotesque
is used by name for the Buttermilk wordmark.

## The app

`cargo run -p dispatch` starts an accessory app: no Dock icon, a menu-bar icon (Lucide's
`git-branch` as a template image, with a dot cut out when a branch needs you). Clicking it
drops the panel 6 points below the icon, centred on it (from `Tray::rect()`), highlights the
icon while it shows, and closes it when it loses focus or on a second click. The panel window
follows the panel's laid-out height. Settings… opens the settings window (native traffic
lights; the view leaves their space, `Chrome::Native`), Quit Dispatch quits.

`shell` runs the engine (`agent::engine`) and hands every window its snapshot when it changes;
`from_model` turns the snapshot into the view models. The generated Buttermilk
identity selects storage, the bundle identifier, the display name and both icons.
From the repository root, `make bundle` builds `rust/target/bundle/Dispatch Dev.app`
and `make run` opens it. Development uses `com.legacycode.dispatch.dev` and
`~/Library/Application Support/Dispatch Dev/configuration.json`.

Only `make release` packages `Dispatch.app` with `com.legacycode.dispatch` and
`~/Library/Application Support/Dispatch/configuration.json`.
Both bundles are ad-hoc signed.
The bundled executable accepts `--store-path` to report the location without
opening the configuration or starting sync.

## Feeding the views

Views take the theme and a view model: `screens::panel::panel(&Theme, &Panel)`, where
`Panel` holds the model's `Menu` (`MenuState`, `NotificationNotice`, `Vec<MenuRow>`,
`Vec<NewBranch>`), `Now`, and what only the app knows (counts, when an undecided branch will be
asked about). `Settings` holds a `Configuration`, the selected `SettingsPane` and each
repository's `Tone`; `OnboardingWindow` an `OnboardingStep` and a `RepositoryCheck`;
`AddRepository` a path and a `RepositoryCheck`.

The structs in `view_model` are named and shaped like the generated crate's
(`rust/generated`): records with the model's field names in snake case, choices as enums with
struct variants (`NextSync::RetryAt { instant }`). The generated crate wraps primitives
(`RepositoryPath(String)`) and lists (`MenuRows(Vec<MenuRow>)`); swapping the mirrors for
`generated::…` means unwrapping those at the use sites, nothing structural.

`RowCopy` holds the words beside a row that need more than the row: `from_model` derives them
from the configuration (the remote's name, when the branch was last tried, a diverged branch's
counts, a repository's own pushes per hour and retry delay). The model does not carry when
earlier attempts ran, so the panel shows only the last one.

## The snapshot check

`snapcheck` renders each shot in `catalog::shots()` with `dispatch --snap … --scale 2
--font-smoothing off`, lines it up with its reference in `design/reference`, and writes to
`rust/target/snapshots/` the render, a strip (reference | render | difference ×4) and
`report.txt`. Look at the strips, not only the scores.

Run `./target/debug/snapcheck flow-` from `rust/` to compare the 20 dark branch review scenes. The inputs in `review_examples.rs` use the same setup and selection logic as the live windows.

**Framing.** References are images at 2×.

- Components: the export is the component's frame plus what its shadow and centred strokes
  spill over (a button's is 7 px larger on each side). The scene centres the component on a
  canvas 8 pt larger than the reference on every side, painted with the surface colour; the
  check tries every offset in that margin and keeps the best.
- Panels: the reference is the whole stage (the desktop strip, the menu bar, the panel). The
  gallery renders the same stage, which is not part of the app, at exactly the reference's size;
  offsets of ±2 px are tried.
- Windows (settings, onboarding, Add Repository): the reference is the window in a transparent
  field its shadow falls on. The check crops the window's rectangle: horizontally centred,
  132 px (66 pt) from the top, at the window's size (760 × 560, 560 × 440, 440 × 208–616)
  and compares it with the window rendered alone; offsets of ±3 px are tried.

Both images are composited on the theme's surface colour before comparing.

**Scores.** `mean` is the mean absolute difference per channel, of 255; `off %` the share of
pixels whose largest channel difference exceeds 64. Limits: components mean ≤ 7 and off ≤ 4 %;
panels and windows mean ≤ 4 and off ≤ 1.5 %.

The reference renderer and Rune rasterise glyphs differently (and place a glyph run up to half a point apart
vertically), so text edges never match exactly; small components are mostly text edges, hence
their higher limits. The limits sit above that noise and below real mistakes seen while
building: a 1.5 pt ring drawn inside instead of centred scored 8.3 / 4.3 %, the General pane's
title stretching and pushing every group down scored 7.1 / 2.4 %, and a light component on the
wrong background scored over 100.

Rune's `off` font smoothing (plain grayscale) is closest to the reference renderer's text; the default macOS
smoothing (`on`, with Core Graphics stem darkening) scores about 15 % worse on average. The app
keeps Rune's default, which matches the rest of macOS.

## Where Rune and the design differ

- **Strokes.** The reference renderer centres a stroke on the frame's edge without changing layout; Rune
  borders paint inside. `Stroke::stroke` draws half the width as a border and half as a hard
  outset spread. Rings (tone marks) are drawn as an 11.5 pt box with a 1.5 pt border, unsnapped
  to pixels, which is the same circle.
- **Text box sizes.** The reference renderer rounds a text's box up to whole points; Rune measures to 1/64 pt.
  `components::line` measures with `rune::text::measure` and sets the width to its ceiling, so
  hugging buttons and pills are as wide as in the design.
- **Line heights.** Single lines use the font's natural height as the reference renderer does (Inter 11/13,
  12/15, 13/16, 15/18, 20/24); paragraphs use the scale's leading (12/16, 11/14, 13/18).
- **Bricolage Grotesque** is variable; Rune's automatic optical sizing picks `opsz` 12, which
  is wider than the design. The wordmark pins `opsz` 96, the font's default.
- **Window chrome.** The settings and onboarding windows draw the design's traffic lights in a
  borderless, rounded window for the snapshot; the shell decides whether the real windows use
  native chrome.

### Dark Settings checks

From `rust/`, run `cargo build -p dispatch` and `./target/debug/snapcheck prefs-`.
The repository scenes cover syncing,
paused, missing folder, missing local branch and missing remote branch.
Alongside the window score, snapcheck checks both images for the expected
sidebar glyph color and footer label colors. Small errors here can pass the
whole-window threshold. Headless Settings tests check the action labels,
order and state transitions independently.
