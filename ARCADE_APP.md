# The Arcade app standard

Normative. Every Arcade app MUST meet each MUST and SHOULD meet each SHOULD. Each rule has the ID of the
`arcade-link conformance` check that enforces it: `S` checks read the repository or package, `R` checks run the
binary in an isolated HOME, `H` checks run in the desktop harness (`.github/workflows/desktop-e2e.yml`), and `D` rules
are reviewed by hand (no automatic check yet). The how-to for each area, examples and the history behind the rules
are in [`docs/ARCADE_APP_GUIDE.md`](docs/ARCADE_APP_GUIDE.md) (formerly `NEW_APP_SPEC.md`). The wire protocol is
in [`SPEC.md`](SPEC.md).

Create a new app from the template (`template/`, published as `qa-p1/Arcade-template`) with the
[`/new-arcade-app`](skills/new-arcade-app/SKILL.md) skill.

## Identity

| ID | Rule |
|---|---|
| ID-1 (S) | MUST: the Link id is `arcade.<name>` (lower case), the desktop id, window class / Wayland app_id and icon name are `dev.arcade.<Name>` (one spelling, capitalised), and the repo is `Arcade-<Name>`. |
| ID-2 (S) | MUST: exactly one launcher entry (`dev.arcade.<Name>.desktop`) and at most one autostart entry, both written from the install receipt, `Exec=` pointing at the installed AppImage or launcher. |
| ID-3 (S) | MUST: the package carries the app icon at 256 px or as SVG, and a symbolic tray icon. |

## Command line

| ID | Rule |
|---|---|
| CLI-1 (R) | MUST: `--status` prints one line of JSON (`{"app","version","running",...}`) and exits 0 (or 3, the LSB code for "not running"), without opening a window, registering, or starting a resident instance. |
| CLI-2 (R) | MUST: an unknown argument prints usage to stderr and exits 2. `--help` prints usage to stdout and exits 0. |
| CLI-3 (R) | MUST: `--version` prints `<Name> <semver>` and exits 0. |
| CLI-4 (R) | MUST: `--arcade-manifest` prints the Link manifest JSON and creates nothing. |
| CLI-5 (D) | MUST: `--background`, `--settings`, `--quit`, `--restart`, `--install`, `--uninstall [--remove-data]`, `--repair`, `--integration-status` behave as in the guide §4. |

## Process

| ID | Rule |
|---|---|
| RT-1 (H) | MUST: one resident instance per profile. A second launch hands its command to the first and exits 0. Rust: `runtime::acquire_instance`. |
| RT-2 (S,H) | MUST: restart re-executes `$APPIMAGE` (or the installed launcher), never a binary inside the AppImage mount, with a sanitized environment; the successor waits for its predecessor. Rust: `runtime::spawn_successor`, `childenv::sanitize`. |
| RT-3 (H) | MUST: every child process is reaped; none is left as a zombie. Rust: `runtime::spawn_reaped`. |
| RT-4 (H) | MUST: a panic or fatal signal writes a local report under `arcade/<app>/crashes/` (newest 20 kept); nothing is sent anywhere. Rust: `runtime::install_crash_reports`. |
| RT-5 (H) | MUST: trim memory after startup and after each hide (`runtime::trim`, C: `qt/arcade_trim.h`); WebKit apps call `runtime::release_webkit` after the last window closes. |
| RT-7 (H) | MUST (Linux AppImage): a resident start runs from the unpacked copy (`runtime::relaunch_unpacked`, C: `qt/arcade_unpacked.h`), so no FUSE helper stays resident; one-shot CLI calls may run from the mount. The copy is recognised by `runtime::is_unpacked_copy()` (C: `arcade_is_unpacked_copy()`), not by `ARCADE_UNPACKED` being set, which children inherit. Tools removes stale copies (`runtime::remove_unpacked_except`); uninstall removes the app's own. |
| RT-6 (H) | MUST: nothing polls in the background without a reason; a timer runs only while its view is visible. Idle CPU ≈ 0 % with bounded wakeups. |

## Files

| ID | Rule |
|---|---|
| FS-1 (R) | MUST: config, data, cache and logs live only under `arcade/<app>` in the platform folders (`paths::app_dirs`); legacy folders are migrated once and retired (`spec/app-dirs.json`). |
| FS-2 (D) | MUST: every settings and data file carries a schema version; forward migrations are tested from every released version; a downgrade keeps unknown fields or restores the backup taken at the switch, and says so. |
| FS-3 (D) | MUST: writes are atomic; a destructive migration keeps a backup until the next successful start. |
| LOG-1 (R) | MUST: logs have levels, rotate, contain no secrets or user content, and drop known-harmless toolkit noise. |

## Link

| ID | Rule |
|---|---|
| LINK-1 (R) | MUST: register with Link (`SPEC.md` §3), speak protocol 1, and send `protocol` in `hello`. |
| LINK-2 (S) | MUST: pin Arcade Link by tag (`v1.x.y`), never by branch or rev. |
| LINK-3 (D) | MUST: work with the previous released version of every peer (N-1). |
| LINK-4 (R) | MUST (Link 1.4): a manifest that declares `search` declares it well formed (`{mode: "live"\|"snapshot", title, kinds?}`, SPEC §4.5); a live provider lists `search.query` and `search.run` in `describe.methods` and answers within 80 ms; a snapshot provider writes its file atomically, within the caps, and removes it when Link is off. A provider returns only what its own UI shows. Declaring a provider is optional. |
| LINK-5 (D) | SHOULD (Link 1.4): send `app.event` `shortcut.used` (`data.text`: the shortcut id) when one of the app's own global shortcuts fires, and list it in `events`. |

## Desktop behaviour

| ID | Rule |
|---|---|
| UI-1 (H) | MUST: popups and overlays close only on Escape, choosing an item, the shortcut again, or an explicit outside click; never on pointer leave or focus change. |
| UI-2 (H) | MUST: Escape goes back one step: a sub-view returns to its parent, a search with text clears it, a destructive dialog is cancelled, and only the top empty view closes. Footer hints say exactly what keys do. |
| UI-3 (H) | MUST: the tray menu is Open <App>, Open Settings, Troubleshooting (a submenu holding Restart Arcade <App> and About), separator, Quit Arcade <App>; the tray is handed to Tools when it hosts and taken back within 1 s. Link 1.4 moved Restart into Troubleshooting; a menu with Restart at the top level still passes until Link 2. |
| UI-4 (D) | MUST: global shortcuts use the portal or Hyprland runtime bindings, warn about clashes, and fall back to a documented manual binding. |
| UI-5 (D) | MUST: use the Link design kit (tokens, fonts, icons, wording); look the same as the fleet in empty, list, settings, error, light and dark states. |
| A11Y-1 (D) | MUST: everything is reachable by keyboard, focus is visible, text and controls meet WCAG AA contrast, layouts work at 125–150 % scaling, and reduced motion is respected. |
| UI-6 (D) | SHOULD: motion follows the kit's motion spec v2 ([`design/STANDARD.md`](design/STANDARD.md#41-motion-spec-v2) §4.1, Link ≥ 1.3.5): overlays enter in 160 ms ease-out from scale 0.97 and opacity 0 and exit in ≤ 100 ms or instantly; popovers 125–160 ms from scale 0.96 at their trigger; press scale 0.97 over 120 ms; keyboard-driven changes are not animated; one spring for drag and reorder; reduced motion sets everything to 0. Motion never delays the first frame or input. |
| UI-7 (D) | SHOULD (Link 1.4): overlay and list text is at least 14 px at 100 % scale (secondary lines included); the kit's `type.overlay` tokens give the sizes. |
| UI-8 (D) | SHOULD (Link 1.4): first run shows one welcome card (what the app does, its shortcut, one Try it); each minor release shows one What's new card, once, inside the app that changed. Both can be turned off and never block the first frame. |
| UI-9 (D) | SHOULD (Link 1.4): new installs on macOS use the Option+Command family (SPEC §8.5); an existing shortcut is never changed. |
| UI-10 (D) | SHOULD (Link 1.4): on Hyprland only one entrance animation plays: an app that animates its own entry skips it while Hyprland animates (`animations:enabled`), or sets a runtime rule for its own surface (SPEC §7.1); never by editing the user's configuration. |
| SND-1 (S) | MUST (Link 1.5, apps with sound): play sounds only through Link's `sound` module and only event ids from `spec/sound-events.json` (SPEC §8.8); no other audio library plays interface sounds. An app with no sounds passes. |
| SND-2 (D) | MUST (Link 1.5, apps with sound): Settings shows Sounds, Volume and Frequent sounds, each defaulting to "Same as all Arcade apps"; every sound sits on top of a visible change, so muting hides nothing. |
| SND-3 (H) | MUST (Link 1.5, apps with sound): no sound in the first 1.5 s after start, and none on restore, background refresh or replayed history. |

## Budgets

| ID | Rule |
|---|---|
| PERF-1 (H) | MUST: background-idle memory within the app's budget (PSS/RSS MB): Tools 30/50, Box 60/80, Look 50/70, Find 42/48, Lens 8/8, Shelf 40/48, Wheel 30/50, Clipboard 105/130, Control 8/12; a new app gets a budget in this table before release. All apps together stay under 500/500 in the background. |
| PERF-2 (H) | MUST: cold start, show latency and disk use within the budgets in the app's spec; the installer cache is bounded. |
| PERF-3 (H, advisory) | ADVISORY, not enforced yet: every overlay paints its first frame within 100 ms (p95) of its global shortcut, measured from the key press to the first painted frame, on a warm instance. Keeping a surface warm for this must stay inside PERF-1: bounded (e.g. released 60 s after hide), no resident pre-warming that raises idle memory meaningfully. The app reports the last 20 shows as `status.firstFrameMs: {last, p95, samples}` in `app.status` and `--status` (SPEC §7.1); on-demand apps keep their surface 60 s after a hide. `arcade-link conformance` reads `firstFrameMs` from `--status` and reports it as SKIP (advisory) with the numbers; no gate fails on it; it becomes a MUST only in a later Link release that says so. |

## On-demand profile

An app that has nothing to do in the background (Arcade Control on macOS; it stays in the tray on Windows and Linux
since 1.1) may run **on demand**: it starts on a shortcut,
shows its window and exits when the window is hidden and no job is running. It declares this with
`X-Arcade-Lifetime=on-demand` in its `dev.arcade.<Name>.desktop` entry and `"lifetime":"on-demand"` in its
`--status` JSON. For such an app:

| Rule | Reads as |
|---|---|
| ID-3 | The app icon is required; there is no tray, so no symbolic tray icon. |
| UI-3 | Does not apply (no tray). Tools' "Open" runs `--show`. |
| RT-1 | Applies while it runs: a second start hands its command (`--toggle`, `--show`, `--status`) to the running one. |
| RT-5 | "Trim after each hide" reads "exit when hidden". An opt-in resident mode (e.g. Control's "Keep ready") trims after each hide and has its own budget. |
| RT-7 | Applies to the shortcut keeper and any opt-in resident mode. |
| PERF-1 | The background row is what stays resident with default settings: at most a small shortcut keeper (none where the desktop runs the shortcut itself, e.g. Windows Start-menu hotkeys). Window-open memory is capped by the app's spec. |
| CLI-5 | `--background` starts the shortcut keeper; `--quit` stops the running instance and the keeper. |
| Link | The manifest's `launch.background` is a windowless start that serves Link (Control: `--serve`), not the keeper. A peer's interactive action starts it and it opens the window asked for. With nothing asked within 20 s, it exits. Headless actions run one-shot through `launch.invoke`. |

`arcade-link conformance` reads the desktop entry and applies the table: ID-3 without the tray icon and UI-3 reported
as not applicable.

## Repository and release

| ID | Rule |
|---|---|
| REPO-1 (S) | MUST: `LICENSE` (or `LICENSE-*`), `THIRD_PARTY_NOTICES` (generated, shown in About), `SECURITY.md` and `CHANGELOG.md` (Keep a Changelog) are present. |
| REPO-2 (S) | MUST: CI runs a dependency audit and licence check (`cargo deny`, or the pub/Qt equivalent) and Dependabot or Renovate covers dependencies and GitHub Actions. |
| REL-1 (S) | MUST: the workflows `ci.yml`, `release.yml`, `promote.yml` and `nightly.yml` call Link's reusable workflows; every network step has a timeout and a retry. |
| REL-2 (S) | MUST: releases publish `manifest.json` (and `manifest.json.sig` for stable and nightly) from `arcade-link release-manifest`, next to the `arcade-release.json` and asset names Tools 0.4.x reads. |
| REL-3 (D) | MUST: stable is a byte-for-byte promotion of a verified `X.Y.Z-rc.N` on the hidden `test` channel; nothing is rebuilt for stable. |

## Running the checker

```bash
arcade-link conformance path/to/app-repo --binary path/to/built-app
```

```bash
arcade-link conformance path/to/App-x86_64.AppImage
```

It prints one line per check (`PASS`, `FAIL`, `SKIP` with the reason) and exits 1 if any MUST fails. `--json` prints
the same report as JSON. Checks marked (H) run in the desktop harness and report `SKIP` elsewhere.
