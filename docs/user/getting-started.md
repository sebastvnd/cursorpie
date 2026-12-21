# Getting started

CursorPie puts a radial menu under your pointer. Hold, flick toward an action, release.

## 1. Install

Download the package for your system from the
[latest release](https://github.com/sebastvnd/cursorpie/releases/latest) and follow [Install](install.md).

## 2. Try the gesture

1. Hold the **middle mouse button** for a split second (150 ms by default). No middle button? See "Other ways to open the pie" below.
2. Move the pointer toward a slice. It highlights.
3. Release to run it. Release in the center to cancel.

### Other ways to open the pie

On a laptop there is often no middle button, and a mouse is not always at hand. Two more ways open the same pie. **Both
are off until you choose them**: the welcome guide offers them on its third page (the keyboard first, on a laptop), and
**Settings > Behavior > Input** has them at any time.

| Way | What you do | Read |
|---|---|---|
| **Keyboard shortcut** | Press a key combination you chose, such as Ctrl + Space. The pie opens under the pointer. Let go over a slice, or click, to run it | [Keyboard shortcut](keyboard.md) |
| **Trackpad hold** | Touch and hold the trackpad with one finger, flick toward a slice, lift the finger | [Trackpad hold](trackpad.md) |

The middle button itself is optional too. To leave it to your apps and open the pie only with the keyboard or the
trackpad, turn off **Open the pie with the mouse** in **Settings > Behavior > Input** (or untick **Mouse** on page 3 of
the welcome guide). The switch stays locked while the mouse is the only way to open the pie.

## 3. Open Settings

With the pie open (in any ring, in a submenu or in the pie of an app), press **Space**. Settings opens and Space does not
reach the app under the pie. On macOS and Windows you can also use the menu bar or tray icon.

Prefer the old way? Turn on *Open settings by holding* in **Settings > Behavior > Trigger**: keep holding in the center
of the top ring, a progress arc fills around the center disc and Settings opens after 1200 ms.

## 4. What next

| I want to... | Read |
|---|---|
| Learn what a slice can do | [Using the pie](using-the-pie.md) |
| Have a different menu per app | [Profiles and mouse buttons](profiles-and-buttons.md) |
| Chain actions (copy, open, wait, paste) | [Flows](flows.md) |
| Change timings, looks, backups | [Settings and backups](settings.md) |
| Edit `config.json` by hand | [Configuration](configuration.md) |
| Open the pie with the keyboard | [Keyboard shortcut](keyboard.md) |
| Use Linux | [CursorPie on Linux](linux.md) |
| Fix a problem | [Known issues](known-issues.md) |

## Per-system first step

- **macOS:** allow **Accessibility** when asked (a live status is shown in the welcome window).
- **Windows:** CursorPie lives in the system tray.
- **Linux X11:** nothing to set up. **Linux Wayland:** install the udev rule, see [CursorPie on Linux](linux.md).

A short welcome window, drawn in the Gen Z style of the website, opens on the first start; skip it with **Skip** or `Esc`. Its third page asks how you want to
open the pie (mouse, keyboard shortcut, trackpad hold), and nothing you choose there is saved unless you finish with **Done**. The file `welcome_shown` next to
`config.json` remembers that it was shown; delete it to see the window again.
