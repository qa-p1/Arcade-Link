# Arcade Link v1 progress

Detail for `qa-p1/Arcade-catalog` › `dev/v1/PROGRESS.md`. Newest first.

## 2026-11-29 (1.1.3)

**v1.1.3 tagged** on e285dbc (#94, #95), from the owner's computer (stage 5 of `dev/everywhere/PLAN.md`). The Zen
probe (LOCAL-PROMPTS B) showed Gecko reads only `~/.mozilla/native-messaging-hosts`, so the helper writes there for
Zen and XDG-profile Firefox (`browsers.rs` tests: Zen in `~/.config/zen` or `~/.zen`, Firefox in
`~/.config/mozilla/firefox`, both sharing one file, a `~/.mozilla` holding only another app's hosts isn't Firefox).
Cards gain `live`; the helper answers `answer`, `devices` and `ping` (`tests/browser.rs` against real Link servers:
the quick answer in under 150 ms, a slow higher-ranked action doesn't hold it up, devices from a stand-in Clipboard,
pings per browser), and lists installed browsers with their last ping in `status`. Runs before the tag: CI and
Ecosystem e2e on the merge, real-apps Ecosystem e2e
[46237350724](https://github.com/qa-p1/Arcade-Link/actions/runs/46237350724), Desktop harness
[46238399877](https://github.com/qa-p1/Arcade-Link/actions/runs/46238399877). Arcade Tools 1.1.4 ships it.

## 2026-11-22 (1.1.0)

**v1.0.15 tagged** on 09d52ee. **1.1.0 prepared**: the first release of "Arcade everywhere" (Arcade-catalog
`dev/everywhere/PLAN.md`, stage 1). #82 dependencies; #83 full action cards (options form, surfaces, rank, job,
oneClick, maxItems, requires, output), refined file types with parents and the app list read from the catalog copy;
#84 offers, the one shared answer to "what can I do with this?"; #85 the `arcade-helper` crate (file manager menus,
picker, progress window, the browser extension's native messaging bridge) and `client::request_install`. Every new
card field is optional and a malformed one reads as absent, so 1.0 apps and cards are unaffected (N-1 job). Arcade
Tools 1.1.0 ships the helper next (stage 2). Before the tag, the plan's helper tests (§5 items 2–4): `tests/menus.rs`
launches every Linux menu entry the way its file manager does (GLib's `gio launch`, the scripts, Dolphin and Nemo by
the Exec rules, Thunar through `sh`) and on Windows runs each registry verb; the real fleet's `tools-hub` group runs
Box, Look and Lens through the helper. The GLib launch found a real bug: the Exec quoting wrote one backslash where a
desktop file needs two, so an install folder with `$`, `` ` ``, `"` or `\` gave entries GLib rejects ("didn't specify
Exec"); fixed, and the test fails on the old quoting. Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness
pass on the merge.

## 2026-11-22 (1.0.15)

**v1.0.14 tagged** on a5a3783. **1.0.15 prepared**: #79 (5bcc6b8), `engines::download_tesseract` runs curl, the
AppImage's unpacking and its version check through `childenv::sanitize`. Tools' real-user run on Linux: "Download with
Arcade" for Tesseract failed with "curl: symbol lookup error" (the system curl loaded Tools' bundled libnghttp2 from
`LD_LIBRARY_PATH`). Tools 1.0.2 moves to this Link and drops its own copy of the download. Also
`design::linux_prefers_dark_without_portal`: on the real-user run's openbox desktop (no portal, GNOME settings at
their defaults, Adwaita) Lens and Find were dark and every other app light; Lens and Find use it in their next
releases. Considered and left: an
`ARCADE_UNPACKED=1` inherited from Tools 1.0.0 keeps an app's own Restart successor on its mount, but `1` is the
harnesses' "never relaunch" in every app repository and can't be told apart; Tools 1.0.1 no longer passes it on, and
such an app is clean at its next start. Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on
the merge.

## 2026-11-17 (1.0.14)

**v1.0.13 tagged** on a24146f. **1.0.14 prepared**: Tier 2 starts an unlocked gnome-keyring in each session, as
Tier 1 does. Clipboard's 1.0.0 PR failed Tier 2 on sway, KWin, Mutter and X11: with no Secret Service its profile
does not open (by design: no plaintext key), so it never joined the Link and `--status` said not running. The same
AppImage passes `smoke.py` under `tier2.sh x11` with this change. Also: Tier 2's install step timed out on a slow
Ubuntu mirror three times on 2026-11-17 (Shelf rc.3 gates: Mutter; Wheel #26: KWin, Mutter), each before any test
ran. apt fetches one package at a time and the mirror took ~3 s per request: with only the cache, the first (cold)
run still timed out at 12 minutes with 203 of 246 packages. The step now fetches the uncached packages 16 at a time
first (7 s locally for all 196) and caches them (`actions/cache`, keyed by runner image and package list). After the
merge (40c74f4) the desktop harness on main, cold again (a PR's cache is not visible to main), passed on sway, Mutter
and X11 but KWin timed out: on runners of one image the `us-east-2.ec2` mirror served ~10 kB/s, the prefetch took
8.5 minutes and two large files fell back to apt. A file that stalls on that mirror is now fetched from
`azure.archive.ubuntu.com` or `archive.ubuntu.com` instead (runners of the other image got all 250 in 7 s), with 15
minutes for the step. Each app repository's cache starts cold, so this path matters. After #77 (4964ea6) the harness
installed from the cache in seconds on all four, but Mutter took 19 s to open its socket (3 to 6 s in the runs
before), past `tier2.sh`'s 20 s wait, and the script went on to fail with `DISPLAY: unbound variable`. It now waits
up to 60 s and otherwise fails with the compositor's log. Tag after CI, Ecosystem e2e (`real_apps=true`) and
the desktop harness pass on the merge.

## 2026-11-16 (1.0.13)

**1.0.13 prepared**: the unpacked copy (U1) no longer inherits the launcher's references to its FUSE mount
(`runtime::relaunch_unpacked`, `qt/arcade_unpacked.h`). Look's rc.2 gates failed "explicit Restart replaces the
process": the copy's `AppRun` ran `gsettings` (linuxdeploy's GTK hook, when the portal does not answer) with
`GSETTINGS_SCHEMA_DIR` and `GIO_EXTRA_MODULES` in the mount the launcher had just released; `gsettings` crashed and
hung in `systemd-coredump`. Reproduced 1 in 12 on ubuntu-22.04 (Look's `claude/sharp-cori-29w5eg-wip-restart`
diagnostic run). Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on the merge; then the
apps move to it.

## 2026-11-16 (1.0.12)

**v1.0.11 tagged** on b00a1ca. **1.0.12 prepared**: the CLI cache in `setup-arcade-link` is keyed by the runner image
(Box's rc.2 gates restored a ubuntu-24.04 CLI on ubuntu-22.04: "GLIBC_2.39 not found"), and the desktop harness
accepts a one-pixel cursor difference after an absolute move (Lens's Tier 1). Tag after CI, Ecosystem e2e
(`real_apps=true`) and the desktop harness pass on the merge.

## 2026-11-15 (1.0.11)

**1.0.11 prepared**: `ARCADE_UNPACKED` names the copy's folder, so a marker inherited by a Restart's successor or by
an app started from a copy no longer keeps that process on its FUSE mount (found in Clipboard's and Wheel's step 5
packaged checks); `childenv::sanitize` and Qt's `childEnvironment` drop it; `runtime::is_unpacked_copy()` and
`arcade_is_unpacked_copy()`. Release files keep their names on GitHub (Box rc.1's "Arcade Box_..." files were stored as
"Arcade.Box_..." and its gates could not find them). Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on the merge.

## 2026-11-15 (1.0.10)

**v1.0.9 tagged** on 65cb57e. **1.0.10 prepared** (PR #70): `qt/arcade_unpacked.h`, the C twin of
`runtime::relaunch_unpacked` (RT-7, U1) for Shelf, Wheel and Clipboard, and uninstall (Rust and Qt) removes the app's
own unpacked copies. Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on the merge.

## 2026-11-15 (1.0.9)

**v1.0.8 tagged** on 34f8030. **1.0.9 prepared** (PR #67): `app-gates.yml`, the reusable release gates every app runs
on its published rc, with `tools/gates/n1_app.py` for N-1; the Dart kit's app marks; the real-fleet e2e expects every
app's update to retire its old entries (LEGACY_PENDING empty); the harness keeps a real AppImage as the process it
started (`ARCADE_UNPACKED=1`), which Box's unpacked relaunch broke. Real-fleet run on PR #67: 13/13 jobs green. Tag
after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on the merge.

## 2026-11-14 (1.0.8)

**v1.0.7 tagged** on 40ec027. **1.0.8 prepared**: the Dart kit's key chips stay the size of their key (Clipboard
RD-CLIPBOARD-2) and the QML HintBar elides its trailing text (Shelf SH-3) (PR #62); caches are saved only on main
(PR #63). Tag after CI, Ecosystem e2e (`real_apps=true`) and the desktop harness pass on the merge.

## 2026-11-10 (1.0.7)

**v1.0.6 tagged** on cd380d6. **1.0.7 prepared**: the portal stand-in forgets a client that left the bus (PR #57),
the WebKit trimmer trims again while a helper settles (D14) and the unpacked copy owns its arena cap (PR #58). Both
came from Tools PR #49's memory gate and Box PR #19's Island test (diagnosed with Fable 5.2's advice). Tag after CI,
Ecosystem e2e and the desktop harness pass on the merge.

## 2026-11-09 (1.0.6)

**v1.0.5 tagged** on 601af05 (PR #53). Box's first Tier 1 run found the harness portal had no host app registry
(D12): **1.0.6 prepared**, the stand-in serves `Registry.Register` and the self-test checks it. Tag after CI,
Ecosystem e2e and the desktop harness pass on the merge.

## 2026-11-08 (after 1.0.4)

**v1.0.4 tagged** on a076adb (the merge of PR #51) through "Tag a release", after CI, Ecosystem e2e and the
desktop harness passed on it; Tools moved to it. Next: Tier 2 `smoke.py` polls `--status` (a fixed 8 s sleep
missed Tools' first start once on sway): **1.0.5 prepared** in PR #52, merged as 926341f. Before tagging,
`perf_budget.py`'s wakeup count was found unsound (Tools' open window read -2.3/s in CI: whole-tree differences
lose exited threads); fixed per thread for 1.0.5 too (11.2/s measured). Tag after CI, e2e and the harness pass on
that merge.

## 2026-11-08 (1.0.4)

**1.0.4 prepared** in PR #51 (version bump on top of ac5ea80, whose CI, Ecosystem e2e and harness passed after
GitHub's release-download outage of ~08:45–11:10 UTC): the desktop workflows run the app from `$RUNNER_TEMP` and cache
released AppImages by URL, `perf_budget.py`, the template's PNG `.DirIcon` and cached AppImage runtime. Tag after the
merge commit passes CI, e2e and the harness on main.

## 2026-11-08 (1.0.3)

**v1.0.3 tagged** at 4cf9eff (CI, Ecosystem e2e and the desktop harness green on that commit). Follow-up: template
and reusable `link-ref` defaults → v1.0.3, and the desktop workflows download the app to `$RUNNER_TEMP` (inside the
caller's checkout it counted as a dev build and refused `--install`; Tools' Tier 1 test now copies it out anyway).
The workflow fix reaches apps with the next Link tag. Added `tools/fleet/perf_budget.py` and Tools' `perf`
budgets (local: cold start 690 ms, show 614 ms, idle CPU 0.0 / 0.4 / 0.03 % background / open / closed, wakeups
0.2 / 2.2 / 0.4 per second, disk 370 MB = 88 AppImage + 282 unpacked); `app-checks.yml` gets a budgets job when
Box, the next app, adopts it. Known: Tauri's AppImage keeps three copies of a few versioned libraries (librsvg,
libgio, ~20 MB of the unpacked copy); not worth a repack step now.

**v1.0.2 tagged** at 3e4aa6c (CI, Ecosystem e2e and the desktop harness green on that commit); template and the
reusable workflows' `link-ref` moved to it (#49). **1.0.3 prepared** (#50): W3b page-out covers every private mapping
of a hidden app (Tools' CI after-close PSS was 36 vs 30), and Tools' window-open cap comes from CI (Tools D10).

## 2026-11-08 (1.0.2)

**1.0.2 prepared**: PR #47 merged (19a4025) with the fixes found in Tools' Round 5: design-kit tab-panel focus ring,
Qt tray startup race, trim that drops clean `r--p` data and no longer reverts written code pages, and a clean
uninstall (lock file retired under the lock; empty icon/desktop caches removed), each with a test that failed first.
Version 1.0.2, CHANGELOG dated. Next: release PR to main, desktop harness on main, "Tag a release" `v1.0.2`, then
the template and Tools move to it.

## 2026-11-08

**1.0.1 prepared** on the branch: version 1.0.1, CHANGELOG dated. Contents: the legacy-migration archive fix (Tools
T3) and the committed `template/Cargo.lock`. Next: PR to main, CI green, "Tag a release" `v1.0.1` with the merge
SHA, then move `template/` to `v1.0.1` with its lockfile (D7), and bump Tools. Later shared fixes go into 1.0.2.

## 2026-11-07

**v1.0.0 tagged** at `d60772c` (main, through "Tag a release"), 17:45 UTC. Gates on that commit: CI (Rust and Qt on
Linux, Windows, macOS; design kit; template build, AppImage and conformance; cargo deny; N-1), Ecosystem e2e,
release-flow e2e (draft rc → promote → signature → byte-identical, run 42397612055); Desktop harness and Contract on
`7b42736` (same code). `template/Cargo.lock` committed against the tag (D7). Next for Link: 1.0.1 with shared fixes
found while doing the apps (first: legacy folders with conflicting files are archived, not kept forever: Tools T3).

Open PR: https://github.com/qa-p1/Arcade-Link/pull/32 (branch `claude/tender-feynman-3vt7dg`).

Done on the branch (each with tests; local runs green): see the PR description for the full list. Highlights:
release primitives (§3), runtime incl. U1 (§2/2b), peer UID check + legacy hello + N-1 job, QML Escape fix, emoji
fallback, ARCADE_APP.md + conformance (+ baseline), template/ + skill, reusable publish/promote/nightly/checks
workflows, desktop harness (Hyprland + Tier 2), fleet memory job, contract suite, SECURITY/deny/notices, dead code,
version 1.0.0 + CHANGELOG.

State at 13:20 UTC:
- Link CI green except as noted in the latest run; Tier 2 smoke green on sway, KWin, Mutter, X11 (Find 0.5.4).
- Hyprland harness: first cached build of 0.56.1 in progress (D10). Proof jobs: selftest, popup-fixed (exit 0),
  popup-broken (exit 10), clipboard-c0 (exit 10 = C0 reproduced on Clipboard 0.3.2).

State at 14:10 UTC (harness bring-up, each found on CI and fixed):
- seatd was never installed (the azure kernel has no `linux-modules-extra`; vkms is built in) → installed alone.
- The Nix cache never restored (root-owned multi-user store; tar EACCES) → `nix-quick-install-action`, key `-2`.
- GBM had no driver (`/run/opengl-driver` exists only on NixOS) → Mesa from Hyprland's own nixpkgs revision.
- Also fixed on the way: macOS lock-test fork race; anonymous API 403 in contract/fleet fetch; `| tee` without
  pipefail hid a failing conformance gate in `app-checks.yml` (now `shell: bash`).

State at 17:25 UTC: Desktop harness all green on `7b42736` (run 42395710146): selftest, popup-fixed (exit 0),
popup-broken (exit 10), clipboard-c0 (exit 10: C0 reproduced on released Clipboard 0.3.2), Tier 2 sway/KWin/Mutter/X11.
Last harness fixes: Clipboard first-run setup driven by clicks (the switch row sits just above the button), and a
popup that turns back into the app's main window (same address) now counts as closed.

Remaining before tagging v1.0.0:
1. Harness proof green (else the sway fallback per PLAN.md "When blocked").
2. Merge PR #32; run "Tag a release" with `v1.0.0` and the merge SHA.
3. Dispatch `release-flow-e2e.yml` on main (draft publish → promote with a throwaway key).
4. Commit `template/Cargo.lock` (resolved against the v1.0.0 tag).
5. Catalog PROGRESS: Link done; start Tools (`specs/TOOLS.md`).

### Earlier

- Step 0: copied `specs/LINK.md` to `SPEC.md` and the relevant audit text (FINDINGS, memory, real-desktop, RESEARCH,
  memory tools) to `audit/`. Decisions D1–D3 recorded. Baseline: main `8751969`, CI and the scheduled ecosystem e2e
  green.
