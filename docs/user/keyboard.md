# Keyboard shortcut (open the pie with keys)

A key combination, such as **Ctrl + Space**, can open the pie where the pointer is. You do not need a middle button or a
finger resting on a trackpad. Many people on a laptop prefer this to a trackpad hold, which is why the
[welcome guide](install.md#first-launch) offers it first on a laptop.

The pie, the profiles, the hover and the actions are the same ones the mouse trigger and the trackpad hold use. Only the
way the pie opens and closes is different. All three ways work together, in any order.

## Set it up

- **In the welcome guide:** page 3, *How do you want to open the pie?*, shows a large panel and three circles (mouse,
  keyboard, trackpad; gray when off, colored when on). With **Keyboard** on, click the panel and press the keys. On a
  laptop Keyboard is already on and says *Recommended for laptops*; click its circle to turn it off and go on without.
  **Done** saves your choice.
- **Later, in Settings:** **Behavior > Input > Keyboard**. Click *Set a combination...*, press the keys, then Save.
  *Clear* turns a combination off.

A combination needs **at least one modifier** (Ctrl, Alt or Opt, Shift, Cmd or Win), because a bare key would take typing
away from every app. Esc cannot be used. The match is exact: Ctrl + Space is not Ctrl + Shift + Space.

You can set two combinations:

| Combination | Opens |
|---|---|
| **Open the pie** | The general pie: the one a hold of the mouse trigger opens |
| **Open the pie of the app** (optional) | The pie of the app in front, or the general pie when that app has none. It is what a double-click of the mouse trigger opens |

The two can never be the same. Setting one that the other already has moves it.

## How it works

The pie opens **at once** under the pointer: a key press is not a click that has to reach the app, so there is no hold
time. Move the pointer (with a mouse, or one finger on the trackpad) to a slice. *How it works* in Settings chooses what
letting go of the keys does:

| Mode | What happens |
|---|---|
| **Tap or hold** (default) | A quick tap (under 250 ms) leaves the pie open. Holding the keys longer is a hold: let go over a slice to run it |
| **Hold** | Hold the keys, move to a slice, let go to run it, like holding the mouse trigger |
| **Press once** | The pie stays open until you choose |

A pie that stays open:

| You do this | Result |
|---|---|
| **Click** (or tap on the trackpad) a slice | Runs it and closes the pie |
| **Press the combination again** or **Esc** | Closes the pie, nothing runs. Esc here does not lock CursorPie |
| **Space** | Opens Settings, as in every pie |

Details:

- While the pie is open the combination is taken by CursorPie: the app never receives its key down, its repeats or its key
  up. Every other key stays the app's.
- The combination opens nothing while **Settings is open** (Settings says so) or while **CursorPie is locked**. To unlock,
  hold the combination and press Esc, as with the mouse trigger (see [Using the pie](using-the-pie.md)).
- While another gesture runs (a mouse hold, a trackpad hold) it owns the pie, and the combination does nothing until it is
  over.
- While Settings is recording a shortcut for a slice, the keys belong to the recorder.

## Choosing a combination

Pick one that no other program uses. Systems often keep some for themselves: Cmd + Space (Spotlight) and Ctrl + Space
(input source, when switched on) on macOS, Win + Space (input language) on Windows. On Windows avoid a combination of Alt
alone as modifier where a bare Alt press opens a menu. On Linux X11 a combination that another program already holds
cannot be used.

**Print Screen** (PrtSc) can be recorded on Windows and Linux X11, both for a slice that sends it and, together with a
modifier, for the combination that opens the pie. A slice that sends Print Screen presses the key for your screenshot
tool. Alt + Print Screen is not recorded on Windows.

## Where it works

| System | Keyboard shortcut |
|---|---|
| macOS | Yes. The Accessibility permission already covers it |
| Windows | Yes |
| Linux, X11 session | Yes. The combination is grabbed from the desktop, and while a pie stays open the keyboard belongs to it so Esc and the combination reach CursorPie |
| Linux, Wayland session | **Not available.** The desktop does not let a program read keys while another app has the focus. The welcome guide and Settings say so. Use the mouse trigger or the [trackpad hold](trackpad.md) |

## In `config.json`

```json
"key_trigger": { "key": 49, "mods": 2 },
"key_trigger_app": null,
"key_trigger_mode": "Auto"
```

- `key_trigger` and `key_trigger_app`: a combination, or `null` (the default: off). `key` is a macOS virtual key code
  (a physical key; Windows and Linux map it to the key in the same position) and `mods` is a bitmask: Shift = 1,
  Ctrl = 2, Opt/Alt = 4, Cmd/Win/Super = 8. The example is Ctrl + Space. A combination without a modifier, or Esc, is
  dropped when the file is read.
- `key_trigger_mode`: `"Auto"` (default, *Tap or hold*), `"Hold"` or `"Toggle"` (*Press once*).

See [Configuration](configuration.md) for every field.
