# Arcade Link status

## 2026-12-01: 1.1.4 (no console windows on Windows)

- 1.1.4 is #97: every program Link starts on Windows (engine checks, curl, the helper, apps, log tools) starts
  without a console window; before, each one flashed a window and a long-running one kept it open, which stacked up
  on screen. Apps get the same through `arcade_link::process::command`, and `clippy.toml` rejects `Command::new` so
  a new call can't bring the windows back. curve25519-dalek 5.1.0 (RUSTSEC-2026-0620).

## 2026-11-29: 1.1.3 (Zen's folder, quick answers, devices, Connected)

- 1.1.3 is #94 and #95, tagged on e285dbc after its post-merge CI, Ecosystem e2e, the real-apps Ecosystem e2e
  (`real_apps=true`, run 46237350724; the first commit's run 46236463001 passed too) and the Desktop harness (run
  46238399877).
- Zen: probed on the owner's Zen 1.23.4b (AUR tarball) with a throwaway Zen, a fake home and probe hosts in every
  candidate folder: Gecko reads the per-user host file only from `~/.mozilla/native-messaging-hosts`, also with its
  profiles in `~/.config/zen` or `~/.config/mozilla`. The helper writes there whenever Zen or Firefox (old or XDG
  profile folder) is installed; the `~/.zen` file is gone. macOS (`~/Library/Application Support/Mozilla`) and
  Windows (`HKCU\Software\Mozilla`, Zen's vendor is Mozilla) are unchanged, to be confirmed on the owner's PCs.
- The extension's requests: `answer` (running apps' `live` actions, all asked at once, best-ranked within the
  budget; apps that aren't running are not started), `devices` (Arcade Clipboard), `ping` (per browser, for Tools'
  Connected), and `offers` answers carry `effects`. `arcade-helper status` adds `browserList`.
- CI: the Qt download stops after 10 minutes and is tried once more (ci.yml, e2e.yml).

## 2026-11-24: 1.1.2 (the helper for the browser extension)

- 1.1.2 is #90: the helper runs an action that takes no input (Box's password generator, timer, IP…) once when
  asked with none, as the browser extension's popup does, and its progress window doesn't send a second system
  notification for jobs the extension started (the extension shows its own). It also has #92: progress with no
  number stays no number, so the bar moves instead of sitting at 0 (Box now sends real progress or none). Tagged
  after its post-merge CI, Ecosystem e2e and Desktop harness.
- Not in 1.1.2: Zen's native messaging folder. The helper writes both candidates (`~/.zen` and Mozilla's); which one
  Zen reads is confirmed on the owner's computer (catalog dev/everywhere/LOCAL-PROMPTS.md, prompt B).

## 2026-11-23: 1.1.1 (Finder, the helper stops on uninstall)

- 1.1.1 is #88: the helper writes Finder Quick Actions on macOS (checked in CI by `plutil` and by running each one
  under `automator`), stops when its card is removed instead of writing its menus back (Tools 1.1.0 Gates
  `verify-helper`), and the Tier 2 smoke sets `ARCADE_NO_INSTALL_PROMPT=1` so Box and Lens can be smoke-tested with
  `--dashboard` again. Tagged after its post-merge CI, Ecosystem e2e and Desktop harness.
- The Find exit 127 below: #87 makes a repeat name the other process; it has not repeated since.
- Not in 1.1.1: egui 0.37 for the design kit. It needs Rust 1.95, so Link, Tools, Find and Lens move off 1.88
  together; recorded in the plan's backlog.

## 2026-11-22: 1.1.0 (cards, offers, the Arcade helper)

- 1.1.0 is `b79b89d` (#82 dependencies, #84 offers, #85–#86 the helper). Its post-merge CI, Ecosystem e2e and
  Desktop harness passed; the real-apps Ecosystem e2e passed every job but one check, once:
  `tools_first_restart_and_clean_quit_preserve_real_app_trays`, where the real Find exited 127 at start with an empty
  log (run 45063055289). 127 from Find's AppRun (`/bin/sh`, `exec usr/bin/arcade-find`) means the file was missing in
  its unpacked folder: another process unpacking or removing the same folder. Which one is not known yet: no other
  app starts Find in that check, and each session has its own `TMPDIR`. `Session.wait_running` now reports, on an
  exit 126/127, every other process using the package or an unpacked folder and what the folders hold, so a
  repeat names the cause. Open until then.

## 2026-11-02: ecosystem harness follows the overhauled apps

- Latest library tag: `v0.4.15` (`56798545d263c104ded54877239750f9645c32a3`).
  It includes the QML component kit used by Shelf and Wheel. Link is tag-only;
  it has no installer release.
- Scheduled ecosystem run [41421114064](https://github.com/qa-p1/Arcade-Link/actions/runs/41421114064)
  failed: Shelf's packaging artifact was renamed to `package-linux-x64`, while
  the fleet selector still searched for `Arcade-Shelf-ubuntu-*`. The selector now
  uses the current artifact name, preserving the green-run and expiry checks.
- Link-off tray tests now edit Look and Wheel's current `settings.json` and
  Clipboard's isolated `clipdata/settings.json` with unprefixed preference keys.
  Recreating old config files after migration caused Look/Wheel conflicts;
  Clipboard ignored the old preference file after its current file existed.
- The macOS disconnect test could successfully quit after the caller's job had
  already cancelled, then time out trying to quit that stopped server again.
  It now keeps a job active until Busy is asserted, disconnects its caller,
  requires cancellation and the idle state, and then requires a successful quit.
- Regression tests cover selecting Shelf after an unrelated tag run and editing
  current profiles without recreating legacy files. The local Python suite
  passes all 47 tests with its optional schema dependency installed.
  Real-fleet CI remains required; the separate Find Link-off failure in the
  scheduled run is still under investigation. No check was skipped or relaxed.

## 2026-10-30: neutral welcome mark (0.4.11)

Reviewing Find's real 125% welcome captures found an accent-coloured hero
tile. STANDARD §2 keeps brand marks and glyph tiles neutral. The welcome
hero now uses sunken/text like the shared glyph tiles. A paint-output test
fails on 0.4.10 and checks both themes after this change. Full CI and the
updated Find welcome captures remain required.

## 2026-10-30: unchecked checkbox contrast (0.4.10)

Find's real installer screenshots exposed faint unchecked boxes. The new
paint-output regression fails on 0.4.9 at 1.35:1 in the light theme. Enabled
unchecked boxes now use the existing muted ink, meeting 3:1 on background,
panel, sunken and hover surfaces in both themes. Disabled boxes keep their
existing appearance. The targeted regression, component tests, all-features
Clippy and generated design checks pass locally; full CI and Find's updated
native captures remain required.

## 2026-10-30: Find standard controls (0.4.9)

Added the shared egui welcome hero, disclosure and Find peer descriptions.
The local component layout and metadata tests and all-features Clippy pass.
Full CI is pending. No native screenshot approval is claimed here.

## 2026-10-30: repeated egui row labels and disabled text (0.4.8)

Find's real Settings matrix exposed repeated layout discards on Shortcuts.
Different key combinations share the same title, so title-only measurement
ids collided. Rows now include their UI occurrence in the cached identity.
The duplicate-name regression fails on 0.4.7 and passes with this change.

A test of actual rendered disabled glyph vertices also fails on 0.4.7 at
3.37:1 in the light theme. Components already choose disabled inks; egui's
extra opacity reduction is now removed. Both themes pass the rendered check.

Local: 19 targeted egui tests, all-features workspace Clippy with zero warnings,
and design generation/contrast checks pass. Full native three-OS, Flutter,
Qt and installer CI remain required before merge/tag. Find must rerun and
review its real native matrix after adopting the tag.

## 2026-10-29: egui layout fixes (0.4.7 candidate)

Find's 48 real eframe screenshots exposed descriptions crossing row dividers,
long folder names wrapping repeatedly, and repeated layout-pass warnings.
Rows now reserve current content bounds before advancing to the next row,
request a repaint when another measurement is needed, and ellipsize names with
tooltips. New page helpers keep headings outside the body's scroll area.

The changed-description regression failed on 0.4.6. The focused component suite
passes locally on Linux. Native screenshots of Find using this candidate,
full three-OS Rust CI, Qt and Flutter checks remain required. No tag or release
is claimed by this entry.

## 2026-10-29: egui component set for Find and Lens (0.4.5 candidate)

The `design-egui` feature now exposes shared components alongside the existing
palette/style API. Find and Lens can use one shell, rows, controls, recorder
and feedback components while keeping their own native surfaces. Real Inter
500/600 instances supply the specified weights; hashes and SFNT weight tables
are checked without adding a runtime or CI Python dependency.

Local Rust 1.88 verification: generated design/contrast checks, all-features
workspace Clippy with `-D warnings`, and the focused design/component tests.
The layout tests render egui shapes at 720×520, in both themes and at 100% and
125% scale; switch label/keyboard/disabled and busy-button behavior are checked.
Python's 43-test suite completes with its two pre-existing optional
schema skips.

The full workspace test command has not passed locally: two inherited-file-
descriptor tests inspect `/proc/$$/fd` in a shell child; this environment's
PID namespace resolves that numeric PID to a different host process. Keep the
tests unchanged and require the native Linux/Windows/macOS CI matrix before
merging/tagging. Qt and Flutter verification is also required from CI; no
native desktop or release is claimed here.

Review pass (same day): the components were rendered in a real eframe window
under Xvfb (light and dark at 760×560 and 720×520, dark at 125 % text) and
compared with `design/css/components.css`. That found layout bugs the earlier
tests could not see: right-to-left rows reversed multi-part controls (the
segmented theme picker read Dark, Light, System; the shortcut recorder put
Reset first and the keys backwards) and let a wide control cover the row
text; buttons inside wrapping rows shrank and overflowed instead of wrapping,
which widened the whole page; key chips stretched to the full line; and the
busy spinner moved the layout cursor so the next button overlapped. Rows now
measure their control and stack it below the text when it doesn't fit, and
the colours, borders, pills, notices, toast and empty state follow the CSS kit.
New tests fail on the earlier code: control order and placement beside the
text, a busy button beside another, and a wrapped row of every button kind
inside the 720×520 overflow check.
A second pass on a realistic Find settings page (page and section actions,
location rows, the shortcut recorder, notices with Retry, danger rows) centred
both sides of every row and head on each other, moved buttons to the CSS
padding, made the shortcut recorder a compact 28 px control beside its label,
and gave selects the 32 px control height and kit chevron.

## 2026-10-29: shared foreground contrast correction (unreleased)

Look's adoption checks found light status text below 4.5:1 and metadata using
`faint` in both themes. The kit now derives readable text inks and maps its
shared components to them, retaining the existing fill palette. Small metadata
uses `muted`. Regression checks cover neutral, hover, sunken and matching soft
surfaces for every app accent and theme. No protocol change or release has been
published for this correction.

## 2026-10-28: v0.4.0 (design kit)

Protocol 1 and manifest schema 1 are unchanged. v0.4.0 adds the design kit
(`design/`, see its README), the `design`/`design-egui` features, the shared
format helpers, `paths::{app_dirs, legacy_dirs, migrate_app_dirs}` and the
diagnostics header (Rust and Qt), and a stricter harness (output checks in the
stress and leak runs, development builds and `--require-artifacts` in the
nightly real-fleet run). Verified locally on Linux: `design/generate.py
--check`, `cargo clippy --all-features -D warnings`, `cargo test` with every
feature, the Qt module's seven suites (including the QML kit under Qt Quick
Test) and the Dart kit under `flutter analyze --fatal-infos`. CI repeats them on
Linux, Windows and macOS. Apps adopt the kit one by one with their overhaul
specs; until then they keep their own styling.

## v0.3.0

Updated 2026-10-15 for v0.3.0, protocol 1 and manifest schema 1.
[PR #3](https://github.com/qa-p1/Arcade-Link/pull/3) is merged and v0.3.0 is
tagged.

## Implemented

Rust and Qt provide optional app control methods, feature detection, tray
hosting, canonical accelerators, shortcut documents/sheets, receipts and
installation/platform helpers. Existing APIs and the original accelerator
vector pairs remain compatible. The CLI and mock peers exercise the new
methods and hosting; fixtures include menu/docs/methods and Tools' hosting
settings. Shared Windows installer includes, dialog strings, release metadata,
all eight SVG glyphs and their 16/22/24/32/48 PNG renders are present.

Qt watches the registry/socket off the GUI thread and delivers queued signals
on its owning thread. Its conformance and interop tests cover all vectors,
Qt clients against Rust methods, Rust clients against Qt methods and the Qt
watcher against the Rust fake host. `tools/vendor_qt.py` creates/verifies a
complete commit/checksum-pinned bundle for app adoption.

The isolated `presence,trayhost,install,shortcuts` e2e selection uses mock
peers, crate-backed watchers and a temporary AppImage harness. Existing real
fleet groups remain available, with missing/stale binary diagnostics. Bench
probes measure tray hand-back and scaffold host idle/overlay instrumentation;
the mock overlay paints nothing and does not establish production budgets.
The shared new-app brief is mirrored in `NEW_APP_SPEC.md`.

## Verified

Linux local verification uses system Rust 1.99, C++20/Qt 6.11 and Python 3.14.
Format, Clippy (including locked), workspace tests, each feature alone,
Python tests, five Qt test executables, isolated e2e and benchmark scaffolds
pass. Find and Tools compile unchanged against a patched Link in temporary
source copies; their original checkouts remain clean.

[Native CI](https://github.com/qa-p1/Arcade-Link/actions/runs/38154982039)
passes Rust 1.88 and Qt 6.8 on Linux, Windows and macOS, plus silent Inno/NSIS
install/uninstall. Installer CI also covers old-copy uninstall after a newer
installation and isolated PATH identity parity. Later updates and the current
head's check results are on [the PR checks page](https://github.com/qa-p1/Arcade-Link/pull/3/checks).

The [implementation report](dev/history/V0.3_REPORT.md) gives commands/output tails,
regression test names, focused commits and current CI evidence.

## Limits

- The real-fleet e2e groups (`install`, `shortcuts`, `tools-hub`,
  `trayhost`) run on main in the scheduled
  [Ecosystem e2e](https://github.com/qa-p1/Arcade-Link/actions/runs/38698730640)
  workflow, under CI X11 only. Every app now ships user docs, including
  `docs/user/shortcuts.json`. Real desktop dialogs, tray icon painting and
  production Tools/overlay performance remain owner checks on a real desktop
  (see [the benchmark report](dev/history/benchmarks-0.3.md)).
- One Rust engine-download test is intentionally ignored. Two optional Python
  JSON Schema tests skip without `jsonschema`; semantic/shared-vector tests
  and canonical key schema-regex checks run without extra dependencies.
- Linux rollback covers ordinary I/O failure across multiple paths, not
  power-loss atomicity. Cache refresh is non-fatal; repair cannot recreate
  missing icon bytes without the app's bundled assets.
- Native CI is not an interactive desktop check. macOS ditto retains
  quarantine; signing/notarization, Gatekeeper and real translocation remain
  app release checks. Windows receipts use private user/SYSTEM ACLs, not
  Unix permission bits.
- Same-user IPC authentication does not prove app identity. Apps own secret
  exclusion, imported-settings validation/backups, live shortcut registration,
  persistence, dialogs and restart successor waiting.

No real profile, shell startup file, autostart, icon or Hyprland configuration
was changed. Every mutating check uses explicit temporary roots or scoped
ARCADE_HOME/XDG values, and only started child processes are stopped.
