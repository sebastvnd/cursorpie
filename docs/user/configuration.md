# Configuration

CursorPie keeps all settings in one JSON file. You can edit them in Settings, or by hand.

## Contents

- [Where the file lives](#where-the-file-lives)
- [Structure](#structure)
- [Complete example](#complete-example)
- [Field reference](#field-reference)
- [Extra mouse buttons](#extra-mouse-buttons)
- [mice.json](#micejson)
- [Image icons](#image-icons)
- [What happens to bad files](#what-happens-to-bad-files)
- [Security](#security)

## Where the file lives

| System | `config.json` |
|---|---|
| macOS | `~/Library/Application Support/CursorPie/config.json` |
| Windows | `%APPDATA%\CursorPie\config.json` |
| Linux | `~/.config/cursorpie/config.json` (or `$XDG_CONFIG_HOME/cursorpie/`) |

**Settings > General** shows the exact path and has a button that reveals it. A change made by hand is picked
up the next time CursorPie starts. Next to the file you may find:

```text
config.json            the live config
config.backup.1.json   the version before your last Save (up to config.backup.5.json)
config.broken.json     a config that could not be read (see below)
mice.json              the mice CursorPie has met and their extra buttons (not part of the config, see below)
icons/                 images copied in by a profile import, and the smaller copies made when you choose a big image
welcome_shown          empty file: the welcome window was already shown
update_state.json      what the update check remembers (day of the last check, newest version, day of the last offer)
program_version        the version that last refreshed the files CursorPie keeps outside its program
ai-kit/                the zip "New flow, Build it with AI" puts on the clipboard (one file, made again on every copy)
logs/                  diagnostic logs, only when logging is on (see [Debugging](../DEBUGGING.md))
debug                  optional empty file that turns the diagnostic log on (see [Debugging](../DEBUGGING.md))
```

Export writes `cursorpie-config.json` to your Downloads folder.

## Extra mouse buttons

A `Mode` has `back` and `forward`, and an optional `extra`: an object from the number of an extra mouse button
(`"5"` to `"15"`) to an `Action`. Button numbers are the macOS ones: 3 back, 4 forward, 5 and up extra; on Linux
button 5 is X button 10. `extra` is left out of the file when empty, a file without it loads as before, and
numbers outside 5 to 15 are removed when the config is loaded. A button without an entry (or with `Nothing`)
passes through to the app.

## mice.json

`mice.json` holds device state, not settings: it is written by CursorPie as soon as a mouse is met or scanned,
and Save, Undo and the backups do not touch it. Delete it to make CursorPie forget every mouse. Per mouse:

| Field | Meaning |
|---|---|
| `id` | `hw:<vendor>:<product>` or, when the system gives no id, `name:<lower-case name>` |
| `name` | The name the system gave |
| `reported` | Extra buttons the system reported when the mouse was last seen |
| `scanned` | Extra buttons pressed in a scan; when not empty, these are the mouse's buttons |
| `first_seen`, `last_seen`, `times` | Unix seconds, and how often it was connected |

At most 24 mice are kept (the one seen longest ago goes first). `active` names the mouse in use.

## Image icons

An `icon` that ends in `.png`, `.jpg`, `.jpeg` or `.webp` is an image file (a path may start with `~/`). CursorPie reads its size from the file header first and does not decode an image over 4096 px on a side: the slice shows `?`. A loaded image is scaled down to at most 128 px. Choose images in Settings with **Image...** and big ones are shrunk for you; if you write a path by hand, use a file that is already small (at most 512 px).

## Structure

`profiles[] > items[] > kind`, where `kind` is `Mode`, `Run` or `Submenu`. Actions are `Nothing`, `Key`,
`OpenApp`, `OpenUrl`, `Command`, `Sequence`, `Wait` (milliseconds) or `Flow` (the `id` of a flow). Enums use serde's
default external tagging, for example `{"Run": {"OpenApp": "Notes"}}`.

### Flows

`flows[]` is the list the **Flow** tab edits. Each flow is `{ "id", "name", "nodes": [...] }`; a node is
`{ "id", "x", "y", "kind", "next", "alt" }` where `kind` is `Start`, `End`, `Stop`, `{"Key": ..}`, `{"OpenApp": ".."}`,
`{"OpenUrl": ".."}`, `{"Command": ".."}`, `{"Wait": 500}` or one of the blocks for variables, decisions, loops, questions
and the system (`Set`, `Calc`, `Logic`, `Branch`, `Repeat`, `While`, `Ask`, `Run`, `Native`, `Call`), and `next` is the
`id` of the node its wire leads to (or `null`); `alt` is the second output of `Branch`, `Repeat` and `While` (absent on
the others). The flow runs from the one `Start` node along the wires until `End`, `Stop`, an output without a wire or a
limit (10000 blocks, 10 minutes); several wires may lead into a node and a wire may lead back (a loop). A flow without an
`End` gets one when the file is loaded. At most 32 flows of 128 nodes; a wait is at
most 10000 ms, a repeat 1000 rounds, a `Run` 120 s. Anything outside the limits is repaired when the file is loaded. The full reference for writing a flow by
hand or with an AI agent (key codes, rules, recipe, examples, a JSON Schema) is [FLOWS_FOR_AI.md](../FLOWS_FOR_AI.md).

## Complete example

Every field with its default value, and a small menu. A field you leave out takes its default.

```json
{
  "version": 2,
  "pie_hold_ms": 150,
  "settings_hold_ms": 1200,
  "settings_by_hold": false,
  "settings_by_space": true,
  "settings_space_presses": 1,
  "pie_size": 200.0,
  "accent": [90, 120, 94],
  "trigger_button": 2,
  "flick": false,
  "sound": false,
  "hud": true,
  "hud_position": "Bottom",
  "hud_ms": 1500,
  "hud_size": 100,
  "launch_at_login": false,
  "app_gesture": "DoubleClick",
  "double_click_ms": 260,
  "target_app": "UnderCursor",
  "focus_target": true,
  "desktop_mode": "SwitchToApp",
  "open_app_choice": true,
  "browser_bridge": false,
  "panels": true,
  "progress_panel": true,
  "extension_panels": false,
  "check_updates": true,
  "side_default": "App",
  "side_adopt": true,
  "side_forget": false,
  "right_click_switch": true,
  "side_indicator": true,
  "inactive_color": [232, 86, 86],
  "preview_ms": 900,
  "center_app_icon": true,
  "app_icon_style": "Glyph",
  "app_icon_shadow": "Auto",
  "show_labels": false,
  "sleep_after_s": 60,
  "appearance": "System",
  "pie_style": "GenZ",
  "glass_clear": 60,
  "glass_frost": 45,
  "glass_shine": 60,
  "glass_liquid": true,
  "pie_custom_shape": true,
  "pie_sides": 8,
  "pie_round": 55,
  "pie_turn": 240,
  "touch_trigger": false,
  "touch_still_mm": 2.0,
  "touch_click_action": "SwitchPie",
  "touch_typing_guard_ms": 400,
  "touch_lock": true,
  "key_trigger": null,
  "key_trigger_app": null,
  "key_trigger_mode": "Auto",
  "esc_lock": true,
  "haptics": true,
  "haptic_hover": true,
  "profiles": [
    {
      "name": "Default",
      "apps": [],
      "active": [0],
      "items": [
        {
          "name": "History",
          "icon": "<>",
          "kind": {
            "Mode": {
              "back": { "Key": { "key": 6, "mods": 8 } },
              "forward": { "Key": { "key": 6, "mods": 9 } },
              "extra": { "5": { "OpenUrl": "https://example.com" } }
            }
          }
        },
        {
          "name": "Notes",
          "icon": "~/Pictures/notes.png",
          "kind": { "Run": { "OpenApp": "Notes" } }
        },
        {
          "name": "Tools",
          "icon": "Go",
          "kind": {
            "Submenu": [
              { "name": "Docs", "icon": "URL", "kind": { "Run": { "OpenUrl": "https://example.com" } } },
              {
                "name": "Both",
                "icon": "2x",
                "kind": { "Run": { "Sequence": [ { "OpenApp": "Safari" }, { "OpenApp": "Notes" } ] } }
              }
            ]
          }
        }
      ]
    }
  ]
}
```

## Field reference

| Field | Meaning |
|---|---|
| `version` | Always `2`. A file without it (the old v1 format) is rejected, see [What happens to bad files](#what-happens-to-bad-files) |
| `flows` | The flows of the **Flow** tab, see [Flows](#flows) above |
| `trigger_button` | `2` = middle, `5` / `6` / `7` = extra buttons (shown as "Extra button 6/7/8"). Only the middle button works on Windows and Linux |
| `mouse_trigger` | `true` (default) or `false`: whether `trigger_button` opens the pie at all. `false` leaves the button to your apps (nothing is grabbed or swallowed) and the pie opens only by a key combination or the trackpad hold. A file with `false` and neither of those set is loaded with `true`, so the pie can always be opened. A file from before this setting has it on |
| `accent` | Accent color as `[r, g, b]`. The default is `[200, 255, 46]` (the lime of the Gen Z theme); the old default blue `[64, 156, 255]` is replaced by the new default when a file is loaded |
| `pie_hold_ms` | Hold time before the pie opens (50 to 2000 in the file; the Settings slider goes from 50 to 1500; default 150) |
| `settings_hold_ms` | Hold time before Settings opens (always at least `pie_hold_ms` + 300; the Settings slider goes from 500 to 4000) |
| `settings_by_hold` | `false` (default) or `true`: whether holding the trigger in the center of the pie opens Settings after `settings_hold_ms`. Only the untouched top ring of the pie that a hold opened counts. `false` also hides the progress arc |
| `settings_by_space` | `true` (default) or `false`: pressing Space while a pie is open opens Settings, in any ring, in a submenu and in the pie of an app. The key is swallowed. Not available on Wayland |
| `settings_space_presses` | `1` (default) or `2` (other values are clamped to that range): how many presses of Space open Settings; two must come within 500 ms |
| `smart` | The intelligent pie and intelligent slices: `enabled` (default `false`), `hold_ms`, `layout`, `pie_slices`, `sources`, `learn_*`, `ignore_*` and more. Missing fields take their defaults; every number is clamped. The learned habits are **not** here but in `smart-habits.json`. See [Intelligent pie](intelligent-pie.md#settings-reference) |
| `profiles[].items[].kind` `{"Smart": {"sources": [...], "count": 6}}` | An intelligent slice: a submenu whose slices are suggested when the pie opens. Empty while `smart.enabled` is `false` |
| `pie_size` | Pie window size in px (140 to 360) |
| `app_gesture` | `"DoubleClick"` (hold = general pie, double-click = app pie) or `"Merged"` (classic) |
| `double_click_ms` | Window for the second click (150 to 500) |
| `target_app` | `"UnderCursor"` (app whose window is under the pointer) or `"Focused"` (app in front) |
| `focus_target` | With `UnderCursor`: bring that app to the front before sending it a shortcut |
| `desktop_mode` | `"SwitchToApp"` (default), `"BringToCurrent"` or `"DoNothing"`: what an Open app slice does when the app's window is on another desktop or Space. `BringToCurrent` is macOS only (experimental) and acts as `SwitchToApp` elsewhere. See [Other desktops](../developer/OTHER_DESKTOPS.md) |
| `open_app_choice` | `true` (default) or `false`. When an Open app slice's app is already running, hovering the slice shows two round badges side by side just outside the ring, in front of the slice: a green one with a + (a new window, on the side where the slice starts) and a yellow one with a small square (the app that is open, on the side where it ends). Releasing on the half of the slice nearer a badge picks it. `false`: the slice always does what it did before. The running apps are looked up once per press, off the input thread, and only when a pie has an Open app slice. A new window is `open -a` then Cmd+N on macOS, and starting the app again on Windows and Linux |
| `submenu_trail` | `true` (default) or `false`. How a submenu opens. `true` (the "web" mode, the default): the pie you came from shrinks to a small node showing the center of that pie (the CursorPie mark when it has none), on a thread to the submenu. Every level left stays as a node on an arc around it, in the order they were opened (the nearest is the last one, each older one smaller and paler, joined by a thread whose arrows point toward where you are), and moving the pointer onto one returns straight to that pie. `false` (the classic mode): the submenu replaces the pie, re-centered on the pointer, and there is no way back until the gesture ends. The window has some more room around the pie in this mode, the same at every level |
| `trail_reach` | Web mode: how far from the center of the pie the nodes sit, in percent of the pie's outer radius. `150` to `240`, `180` by default. Never less than a node plus a gap beyond the ring |
| `trail_node` | Web mode: the radius of the node of the pie just left, in percent of the outer radius. `14` to `45`, `28` by default |
| `trail_shrink` | Web mode: how big each older node is next to the one before it, in percent (`100`: all the same). `55` to `100`, `78` by default |
| `trail_fan` | Web mode: the angle between one node and the next around the pie, in degrees. `20` to `60`, `38` by default. It is widened by itself when big nodes would touch |
| `trail_thread` | Web mode: `true` (default) draws the thread, with its small arrows, that joins the nodes to the pie; `false` draws only the nodes |
| `trail_glide` | Web mode: how fast the nodes glide to their places, in percent of the usual speed. `40` to `300`, `100` by default |
| `side_default` | `"App"` or `"General"`: the pie the side buttons follow in an app that has its own pie, until you choose |
| `side_adopt` | Picking a side-button mode in a pie makes the side buttons follow that pie |
| `side_forget` | Forget that choice when another app becomes the target |
| `right_click_switch` | Right-click while the pie is open to switch the side-button pie |
| `side_indicator` | Color the pie ring by who owns the side buttons; `inactive_color` is the "other pie" color |
| `preview_ms` | How long the pie stays on screen after switching from the menu bar (0 to 3000, 0 = off) |
| `center_app_icon` | Show the app's icon in the center of an app's own pie instead of the active mode's icon |
| `app_icon_style` | `"Glyph"` or `"Color"`: that icon as a one-color silhouette in the pie's ink (default), or in the app's own colors |
| `app_icon_shadow` | `"Auto"` (default), `"Soft"`, `"Strong"` or `"Off"`: the shadow under the app's icon in the center of the pie. `Auto` adds it only on a plain light center |
| `show_labels` | Show the name and icon of the slice under the pointer in a pill next to the pie (default `false` = icons only; a file that lacks the field keeps the names) |
| `appearance` | `"System"` (default), `"Light"` or `"Dark"`: the look of Settings and the pie |
| `ui_theme` | The theme of Settings and the Solid pie: `"genz"` (default, not written to the file), `"sage"`, `"bubblegum"`, or the name of a file of the `themes/` folder next to `config.json`. See [Themes](themes.md) |
| `pie_custom_shape` | `true` (default): the pie is a regular polygon with rounded corners, shaped by the three settings below. `false`: it is a circle |
| `pie_sides` | Custom shape: sides of the polygon, 3 to 12 (default 8) |
| `pie_round` | Custom shape: how round the corners are, 0 (sharp) to 100 (a circle), in percent (default 55) |
| `pie_turn` | Custom shape: how far the polygon is turned, 0 to 359 degrees (0 = a flat side faces left, default 240) |
| `pie_style` | `"GenZ"` (default for a fresh install), `"Solid"` or `"Glass"`: the bold look of the website (white slices, thick dark outlines, hard shadows; the same in both appearances), opaque slices, or see-through frosted ones (always smoked dark). A saved choice is kept |
| `glass_liquid` | Glass style only, `true` by default: the slices are drawn with the optics of rust-glass (bevel, colour fringes, a rim that follows one light) on a GPU of its own. It turns itself off where there is no usable GPU, on a pie with a custom shape, and in a build made with `--no-default-features`; the glass is then painted as before |
| `glass_clear`, `glass_frost`, `glass_shine` | Glass style only, in percent (0 to 100, larger values are clamped): how see-through the slices are (default 60), how frosted (default 45) and how bright the rim and sheen are (default 60) |
| `touch_trigger` | macOS trackpad, Windows precision touchpad and Linux touchpad (X11 pre-stable, Wayland experimental): a hold opens the pie. **`false` by default** and never switched on by CursorPie: you turn it on in Settings, on the welcome guide or with *Scan for trackpad*. While it is off the system's touch library is never loaded on macOS, nothing is registered with Windows and `/dev/input` is never opened on Linux. See [Trackpad hold](trackpad.md). A file written by 0.10.0 or before may still have `touch_auto_done`: it is ignored and dropped at the next save |
| `key_trigger` | `null` (default: off) or a combination `{ "key": 49, "mods": 2 }` (a key code and a modifier bitmask, as in a `Key` action below) that opens the general pie where the pointer is. It needs at least one modifier and may not be Esc, or it is dropped when the file is read. Not available in a Wayland session. See [Keyboard shortcut](keyboard.md) |
| `key_trigger_app` | `null` (default) or a combination that opens the pie of the app in front (the general pie when the app has none). The same rules as `key_trigger`; if it is the same combination, the general one keeps it |
| `key_trigger_mode` | `"Auto"` (default: a tap under 250 ms leaves the pie open, a longer hold runs the slice when the keys are let go), `"Hold"` or `"Toggle"` (press once, the pie stays open): how the combinations drive the pie |
| `touch_still_mm` | 0.5 to 6.0 (default `2.0`): how far, in millimeters on the trackpad, the holding finger may move before the hold counts |
| `touch_click_action` | `"SwitchPie"` (default, like the right-click), `"PickHovered"` (the hovered Mode slice becomes the active mode) or `"Nothing"`: what the extra click does |
| `touch_typing_guard_ms` | 0 to 2000 (default `400`, `0` = off): no hold is armed this soon after a key press |
| `touch_lock` | `true` (default) or `false`: with the pie of a trackpad hold open, tapping with two more fingers (three in all) locks CursorPie, and the same tap during a hold unlocks it. `false`: two more fingers close the pie. The lock is not saved: restarting CursorPie unlocks it. See [Trackpad hold](trackpad.md) |
| `esc_lock` | `true` (default) or `false`: Esc while a pie is open (mouse trigger or trackpad hold) locks CursorPie: the pie closes, nothing runs, and a press of the mouse trigger or a hold on the trackpad opens no pie (the click goes to the app). While it is locked, holding the trigger and pressing Esc unlocks it. Esc is only taken in those two moments. The lock is the same one as `touch_lock`, it is not saved, and restarting CursorPie unlocks it. See [Using the pie](using-the-pie.md) |
| `haptics`, `haptic_hover` | macOS only (ignored on Windows and Linux): trackpad ticks when the pie opens and the mode switches (default on), and when the hovered slice changes (default on, needs `haptics`) |
| `hud` | `true` (default, also for a file that lacks the field): a small notice on the screen says what CursorPie does when an action runs: "Open app Safari", "Open link github.com", "Shortcut Cmd + C", "Run flow Morning". A shell command is announced as "Run command" and never with its text. The back and forward buttons stay quiet. `false` turns it off |
| `hud_position` | `"Bottom"` (default, above the dock or taskbar), `"Top"` or `"Cursor"` (just below the pointer): where the notice appears, on the display the pointer is on |
| `panels` | `true` (default): a flow may show a panel (an *Ask* block in Panel mode, [Panels](../PANELS.md)). `false`: those blocks fail with a note and the flow goes on |
| `progress_panel` | `true` (default): a flow, a pause or a sequence that takes more than about two seconds opens a small progress panel by itself, with a bar, the step that is running and a Stop button that ends the run (needs `panels`). `false`: long runs only have the small notice. Off Windows, a run that presses keys keeps the notice anyway, so the panel cannot take the keyboard from the app those keys are for |
| `extension_panels` | `false` (default): the browser extension may show panels (needs `browser_bridge` too). Off, every panel it asks for is refused |
| `hud_size` | 70 to 160 (default `100`): the size of the notice in percent |
| `browser_bridge` | `false` (default): lets the optional [browser extension](../BROWSER_EXTENSION.md) tell CursorPie which pages are open and run browser commands. Switch it in **Settings > Behavior > Browser extension** |
| `hud_ms` | 500 to 6000 (default `1500`): how long the whole pill stays, in milliseconds, after it has come in (a round badge rises from the bottom, stretches into the pill and shows its text, about 0.6 s) and before it goes away (the same, backwards, about 0.3 s). A new action while it is on screen changes its text and keeps it longer |
| `sleep_after_s` | Seconds without a pie or Settings before cached icons (except those of the general pie) and the Settings copy are freed (10 to 3600, `0` = never) |
| `check_updates` | `true` (default, also for a file that lacks the field) or `false`. When Settings opens, CursorPie looks at most once a day for a newer stable release on GitHub and offers it once that day; the About tab always shows the result. It runs the system's `curl` (or `wget`), sends only your IP address and the CursorPie version. Together with the download that *Install update* starts, it is the only network use of the app. `false`: no automatic look; **Check now** in the About tab still works. What is remembered between runs (the day of the last check, the newest version found, the day of the last offer) is not in `config.json` but in `update_state.json` next to it; deleting that file only makes the next opening look again |
| `apps` | App ids: bundle identifiers on macOS, executable names on Windows, desktop-entry ids on Linux. An empty list marks the general profile; only the first such profile is kept, all others need at least one app |
| `active` | Path of the active side-button mode, as indices (`[3, 1]` = slice 1 inside slice 3) |
| `Key` | `key` is a macOS virtual key code (a physical key; Windows and Linux map it to the key in the same position). `mods` is a bitmask: Shift = 1, Ctrl = 2, Opt/Alt = 4, Cmd/Win/Super = 8 |

## What happens to bad files

- Out-of-range values are clamped when the file is loaded. Rings are trimmed to 8 slices and menus to 5 levels.
- A file without a `"version"` field (the old v1 format) or with invalid JSON is rejected: CursorPie copies it
  to `config.broken.json` next to the original and starts with the defaults.
- The next save (pressing Save in Settings, or picking a side-button mode in the pie) overwrites `config.json`,
  so fix or move the broken file first if you want to keep your edits.
- A config from another system still loads. App ids of the other system are kept but do not match anything.

## Security

`Command` actions run shell commands with your user's permissions. **Only import configs and profiles you
trust.** CursorPie warns you after importing a file that contains any.

## For developers

How the format is versioned and how to add a setting is in the Rust docs (`guides::config_format` and
`guides::extending`; run `cargo docs`) and in [the developer documentation](../developer/README.md).
