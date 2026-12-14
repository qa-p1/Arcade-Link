# Arcade shortcuts

One shortcut family for the suite (plan move 8, Link 1.4). The values live in [`shortcuts.json`](shortcuts.json);
`generate.py --check` fails when two Arcade defaults clash on any OS. The notation is SPEC §8.5's canonical one:
`Super` is Command on macOS and the Windows key on Windows, `Alt` is Option.

## Defaults for new installs

| App | Action | Linux | Windows | macOS |
|---|---|---|---|---|
| Box | Open Box | Ctrl+Alt+Space | Ctrl+Alt+Space | Shift+Command+Space |
| Look | Preview the selection | Ctrl+Alt+Shift+Space | Ctrl+Alt+Shift+Space | Option+Command+Y |
| Find | Open Find | Ctrl+Alt+F | Ctrl+Alt+F | Option+Command+F |
| Lens | Capture | Ctrl+Alt+Shift+L | Ctrl+Alt+Shift+L | Option+Shift+Command+L |
| Shelf | Open Shelf | Ctrl+Alt+S | Ctrl+Alt+S | Option+Command+S |
| Clipboard | Open Clipboard | Ctrl+Alt+V | Ctrl+Alt+V | Option+Command+V |
| Control | Open the apps popup | Super+U | Ctrl+Alt+U | Option+Command+U |
| Wheel | Hold to open Wheel | F8 | F8 | F8 |
| Tools | Show the shortcut sheet | Super+/ | Win+/ | Command+/ |

## Why these

- **Ctrl+Alt plus a mnemonic letter** on Linux and Windows. `Super` stays free on Linux because it is Hyprland's
  (and most tiling setups') modifier; Control's Super+U is the one exception, kept from 1.0.
- **Option+Command on macOS**, the family Mac utilities use. Ctrl+Option chords are rare on the Mac and awkward to
  press.
- **Look takes Option+Command+Y** because Option+Command+Space opens Finder's search window; Y echoes Finder's own
  Quick Look (Command+Y). **Box keeps Shift+Command+Space** for the same reason.
- **Lens adds Shift** everywhere because Ctrl+Alt+L locks the screen on several Linux desktops.
- **Wheel is one key** (F8) because hold-to-open needs a single key; **Tools** uses the cheat-sheet convention.
- A global shortcut shadows the same chord inside the focused app. The macOS set avoids the system and Finder
  chords Tools' catalog lists (`shortcuts/macos-system.json`); Tools' recorder warns when a chord clashes with
  anything in its index.

## Existing users

A saved shortcut is never changed. Tools offers the macOS family once (Settings → Shortcuts and on its Home), as
one list of "from → to" moves the user accepts or dismisses; a move whose new chord clashes with anything in the
index is left out (`suite::option_command_plan` in Arcade Tools). Only rebindable shortcuts that are exactly
Ctrl+Option plus one key move.

## Each app

- Publish the effective shortcuts in the manifest's `shortcuts` (SPEC §8.5) and send `app.event` `shortcut.used`
  when one fires (ARCADE_APP.md LINK-5), so Tools' tour can confirm it.
- Use the macOS default from this table for new installs only (UI-9).
- On Hyprland bind at runtime (`hyprctl keyword bind`), never in the user's configuration.
- `docs/user/shortcuts.json` lists the same defaults; Tools prints the suite's shortcut sheet from all of them.
