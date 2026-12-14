# The result card

One card for "here is the thing you just made" (plan move 6, Link 1.4): after a Lens capture, a finished Box job,
or a Find pick. It turns a result into an object the user can grab. Styled once here; each app draws it in its own
toolkit from the kit's tokens and actions through the Link handoffs it already has.

## Layout

```
┌──────────────────────────────────────────────┐
│ ▣  Screenshot 14:02            1920×1080 PNG │  thumbnail 52 px (tile-lg), title `overlay` 500,
│    ~/Pictures/Arcade/2026-12-13 14.02.png    │  subtitle `overlay-sub` muted (path or kind and size)
├──────────────────────────────────────────────┤
│  Copy   Pin   Send to Shelf   Open in Look  ⋯ │  actions: `control` buttons, the first is the default
└──────────────────────────────────────────────┘
```

- Surface: Template B (STANDARD §7): `panel`, 1 px `line`, radius `lg`, `shadow-pop`; 360 px wide; placed at the
  bottom corner of the screen the result came from (Lens, Box Island) or under the row (Find).
- Motion: enters as a popover (STANDARD §4.1: 125–160 ms from scale 0.96 at its trigger, ease-out); leaves in
  ≤ 100 ms. Reduced motion: no animation.
- Stays 6 s after the pointer leaves it, indefinitely while hovered or focused; Esc closes it. It never takes
  focus from the app the user is typing in unless they press its shortcut.

## Actions

In this order; an action whose owner is missing or has Link off is left out, never disabled.

| Action | Key | What it does | Through |
|---|---|---|---|
| Drag | — | Drag the thumbnail into another app as a file (or text) | platform drag source |
| Copy | Ctrl+C / Command+C | Copies the image, text or file | clipboard |
| Pin | P | Pins the result above all windows | `lens.pin` (Lens pins its own captures) |
| Send to Shelf | S | Adds it to Shelf's current shelf | `shelf.add` (SPEC §11) |
| Open in Look | Space | Previews it | `look.preview` |
| Show in folder | — | Reveals the file | the OS file manager |
| Undo | Ctrl+Z / Command+Z | Removes what the action created (the capture file, the job's output) | the app's own undo |

Send to Shelf is the default target for "keep this for later" across the suite (plan: Shelf). The ⋯ menu holds the
rest and any app-specific actions (Lens: Copy text, Copy colour).

## History

Lens keeps a month of captures (newest first, at most 500, local, clearable in Settings, never synced). Box keeps
its job list. The card's thumbnail opens that history.

## Platforms

- Drag out uses the platform's drag source. Where the toolkit can't start a drag to other apps (egui through
  winit), the app shows the card in a small native window that can, or leaves Drag out and keeps Copy and Show in
  folder. It never shows a drag handle that doesn't work.
- Windows 11 and macOS may use the system material (STANDARD §7); Linux is opaque.

## Accessibility

The card is a labelled region ("Result: <title>"); actions are buttons with their key in the tooltip; the
thumbnail has the file name as its accessible name. Every action is reachable with Tab.
