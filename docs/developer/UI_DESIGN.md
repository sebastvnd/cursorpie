# UI design and rendering

This document explains how CursorPie looks, why it is drawn the way it is, and how to check a
change to either. The code is in `src/ui/`; the rules for contributors are summarized in
`CONTRIBUTING.md` and `guides::extending`.

## Contents

- [Design goals](#design-goals)
- [The Settings window](#the-settings-window)
- [The welcome window](#the-welcome-window)
- [The pie](#the-pie)
- [Why it used to look jagged and choppy](#why-it-used-to-look-jagged-and-choppy)
- [Rendering rules](#rendering-rules)
- [Transparent window on Windows](#transparent-window-on-windows)
- [Transparent window on Linux](#transparent-window-on-linux)
- [Testing](#testing)
- [Manual visual checklist](#manual-visual-checklist)

## Design goals

CursorPie is a tool you use many times a day for a second at a time, and a Settings window you open
rarely. The design is modern flat (post-flat): light, soft and roomy, in the spirit of the system
settings of a Mac, and follows from that:

- **Calm and roomy.** Light surfaces, large rounded cards, no borders where a tint does the job, and
  space around everything. Nothing competes with the pie or with the thing you are editing.
- **One accent.** The user picks the accent color (sage by default, the green of the website). It marks
  focus, the primary button and the selected entry, so it always means "this".
- **One kind of popup.** Whatever opens on top of a page is a *sheet*: a modal card over a dimmed window
  (adding a slice, choosing an icon, New, Rename, Apps and Share of a profile, confirming a quit, discarding
  changes). It is drawn by `widgets::sheet`, closes with Esc or a click outside, and looks the same
  everywhere. Lists of choices (the profile list, drop-downs) use `widgets::select` or a list under their
  button, and a few icon buttons that unfold in a row (the "..." of the profile toolbar) are drawn in place.
  `widgets::popover` (a small card under a button) is still there for a short form, but nothing uses it
  at the moment. The one exception is the *list of things to add* of a canvas (the blocks of the Flow canvas, the slices
  of the pie editor): a searchable list that floats over the bar's **+** or where the right button was pressed, with
  nothing dimmed, closed by Esc or a press outside. A canvas is for dragging things about, and a modal over it would
  hide what is being placed. There are no other floating panels.
- **One icon set.** Every icon in the interface, and the default slice icons, come from the same set
  (Phosphor, outline for rest and filled for selected). No icon is a combination of letters.
- **Predictable.** The buttons you confirm with never move: Cancel (red) and Save (the accent) are two small
  round dots in the top right corner on every tab, with a yellow dot between them while changes are unsaved.
  Undo and Redo are keys only, Quit is at the bottom of the sidebar.
- **Sharp and smooth.** Edges are anti-aliased and aligned to pixels, and animations take a fixed time.

## Fonts and icons

Text is **Inter** (Regular for text, SemiBold for titles); icons are **Phosphor** (Regular and Fill); the name "CursorPie" in headings (About, Welcome) is set in
**Isometra Regular**, the lettering of the logo (`ui::fonts::brand_name`). All are open licenses (`assets/fonts/LICENSE-*.txt`), compiled into the binary and cut down to what the
interface uses by `scripts/subset-fonts.py` (Isometra is kept whole), so the app looks the same on every
system and loads nothing at run time. `ui::fonts` registers four families: `Proportional` (Inter first,
egui's fonts behind it as fallback for emoji and other scripts), `semibold`, `brand` (Isometra) and
`icons` / `icons_fill`.

Icons are named in `ui::symbols` (`symbols::CHECK`, ...). A slice stores an icon as the string
`ico:<name>`; `symbols::resolve` turns it into a glyph, and also maps the letter icons older versions
saved (`C/V`, `Tab`, `>_`, ...) to a picture, so an old `config.json` keeps working and looks new. To add
an icon, add it to the `symbols!` list and run `scripts/subset-fonts.py`; a test fails if a glyph is
missing from either weight.

## The Settings window

```text
+--------------+-------------------------------------------------------+
| logo         |  Title                                          (o)(o)(o) |  top bar, 76 pt
| CursorPie    |  one-line subtitle                                    |
|              +-------------------------------------------------------+
| (o) Menu     |                                                       |
|     Behavior |   page of the selected section (padding 28 pt)        |
|     General  |                                                       |
|     About    |                                                       |
|              +-------------------------------------------------------+
| v0.6  Quit   |  status, toast or hint                                |  footer, 44 pt
+--------------+-------------------------------------------------------+
```

- The window is 1180 x 740 pt (`CARD_SIZE`) with a 24 pt corner radius. `card_size_for` shrinks it to fit
  a small display, but never below 980 x 520 pt, where the Menu tab still has room for its pie tile and
  an editor.
- `regions()` in `window.rs` cuts the window into the top bar, the sidebar (232 pt wide), the body and
  the footer. It is a pure function with tests.
- **The sidebar names the section.** Each entry is an icon and a title; the selected one has a tinted
  pill and a filled icon, and the others light up under the pointer.
- Behavior, General and About are one scrolling column of panels (white cards with rows separated by
  hairlines), at most 720 pt wide. Menu fills the page: the pie on the left, the editor on the right.
- Panels are 18 pt rounded; controls are 12 pt rounded and 36 pt high; badges are pills; a choice between a few options is a segmented control (a soft track with the chosen one raised), a longer one is a drop-down in a popup card, and views of one page are icon tabs with a short accent bar. All
  colors, radii and spacing are constants in `theme.rs`, and every widget is in `widgets.rs`.
- **Light and dark.** Settings and the pie follow the system, or Light / Dark chosen in Behavior,
  Look & feel. The colors are two `Palette` values in `theme.rs` (`LIGHT`, `DARK`); code reads the one in
  use with `pal()` and never keeps a color in a `const`. `App::ui` picks the palette once a frame, so a
  change in Behavior shows at once, before Save.
- **The sidebar starts folded.** Settings opens compact: a 76 pt rail of icons, with the names as
  tooltips, and the page takes the room. The button left of the page title (or Ctrl / Cmd + B) unfolds it
  to the 232 pt sidebar. The choice is remembered while the app runs, not saved.
- **The page sits in the middle** of the body at 820 pt wide at most, so there is never an empty strip
  on one side only.

### The panel designer's inspector

The right column of the panel designer (`ui/settings/panel_designer.rs`) follows the same rules as a Settings page,
in a 324 pt column:

- **Cards of rows, not a column of labels.** What a field decides is a *row* of a `panel` card: the name on the left,
  one control on the right (`row_wide`, `toggle_row`, `slider_row`). A control that needs the whole width (a text box,
  the swatches, a segmented control of three) is a `field`: the name small and muted above it, a hairline from the
  field before. No bare `field_label` stack in new inspector code.
- **One step in for what is rarely touched.** The look of a text and the space inside the card are behind a `nav_row`
  (name, what is set now, a caret) that opens a page with a back arrow (`PanelDesign::look`). Do not use
  `CollapsingHeader`: its triangle and indent are not part of the design system.
- **A way back to the usual.** Swatches start with the usual color (`color_dots`), the size has *Reset*, and a page
  ends with *Reset style*. What is the usual is never written to the JSON.
- **Letters are toggles** (`chips`): equal width, lit with the accent while on.
- **The same goes for the inspector of a button and of every widget.** Use `text_field_in`, `choice_field`,
  `pair_field` and `auto_row` inside a `panel` card; a page one step in for a widget is named by a constant such as
  `INPUT_LOOK` and kept in `PanelDesign::look` together with the selection it belongs to, so picking something else
  closes it.

### Palette

(Gen Z is now the default theme and Bubblegum is built in; the paragraph below describes **Sage**, the
look Settings had before themes.) The colors are the ones of the website (`assets/site.css`), so the app and the site look like one product:
a cream page, paper-white panels and sage-green neutrals in the light appearance, and the sage green as the default
accent (`SAGE_ACCENT`, `[90, 120, 94]`: deep enough for white text). The dark appearance is graphite with only a faint
sage tint, not the full green of the site's dark mode, so the accent stands out from the panels. The accent is
chosen to carry white text on a fill, so when it is used as the color of text (links, the version badge) it goes through
`theme::accent_text`, which lightens or darkens it until it reads at 4.5:1. The logo is the real artwork (`assets/cursorpie-mark.png`,
`assets/cursorpie-logo-black.png`, see `brand.rs`) tinted with the text color: near black on the light appearance, near white
on the dark one. The sidebar shows the wordmark, which has the name written in it.

| Field of `pal()` | Use |
|---|---|
| `bg` | page |
| `sidebar` | sidebar |
| `card` | panels, sheets, popovers |
| `idle`, `hot` | controls at rest and under the pointer |
| `input` | text fields |
| `border`, `divider` | outline of cards, lines between rows |
| `line` | the strong line of a theme: the outline and hard-shadow color where a theme has them (ink, or cream in the dark) |
| `text`, `muted` | text, secondary text |
| `good`, `bad` | status text (granted / not granted, destructive actions) |
| `track`, `keycap` | rail of a slider or switch, face of a key in a shortcut |

#### Themes

What is described above is the **sage** theme. A theme is *data*, not code (`ui/settings/theme/`): `tokens.rs` defines
`Theme` (two `Palette`s, a `Shape`, the accent, the Solid pie colors and the swatches it suggests), `builtin.rs` holds
sage and **gen z** (the tokens of `assets/site.css`: cream `#fff8ec`, ink `#14110f`, 2 px outlines, hard 3-4 px shadows,
lime), `spec.rs` reads a user file (a layer over another theme) and `registry.rs` lists built-in themes and the files of
the `themes/` folder. The widgets never branch on the theme: they read colors from `pal()` and radii, outlines and
shadows from `shape()` (`control_r()`, `control_stroke()`, `paint_control()`, `card()`, `window_shadow()`...), so a
look costs values and no drawing code. What reaches the widgets went through three layers, in this order: the theme,
the user's own colors (`with_colors`), and `ensure_readable`. To change how something is drawn *for every theme*, change the
widget; to change it *for one theme*, change that theme's `Shape`. A new token is a field of `Shape` (or `Palette`), a
value in every theme of `builtin.rs`, and a field of `ShapeSpec` in `spec.rs`. Sizes (`CONTROL_H`, `GAP`) are not
tokens on purpose. The user format is in [`docs/user/themes.md`](../user/themes.md).

The tests in `theme.rs` enforce 7:1 for `text` and 4.5:1 for `muted`, `good` and `bad` on every surface of both palettes of every built-in theme,
and check that `on_accent` stays readable on any accent the user can choose; `widgets.rs` checks the same
for every button look.

## The welcome window

The first start (and "Welcome guide..." in the tray menu) shows a 900 x 640 pt card (`WELCOME_SIZE`,
shrunk by `welcome_size_for` on small displays, never below 720 x 540 pt, `WELCOME_MIN`) in the same window as Settings,
with the same shadow, outline, colors, open/close animation and widgets. It has a top bar (logo, name,
Skip; the first page has the logo in its middle instead), a page in the middle and a footer (Back, page dots
in the center, Next or Done). It is kept quiet: one idea per page, centered, few words.

- Five pages: the logo, the name and "Get started"; the permission (macOS: Accessibility, with a status that
  refreshes every second; Windows: the system tray; Linux: the notes and, on Wayland, the udev rule); "What do
  you do most?" (shapes the first pie); "How do you want to open the pie?"; and "You're all set" with the
  launch-at-login and intelligent-pie boxes. The last page puts the celebrating mascot centered above the title.
- The page "How do you want to open the pie?" (`trigger_page`) is an **offer**, not a requirement, and is kept minimal:
  a large **stage** to record the keyboard shortcut, and under it three **circles** for *Mouse*, *Keyboard* and
  *Trackpad*. A circle that is off is plain gray with no color; one that is on is filled with a color and a hard shadow.
  With the keyboard on, the stage is a white sticker panel: the whole panel is the click target that starts listening, it
  shows big keycaps (and the modifiers as they are held), and a footer strip holds the optional combination for the app in
  front. With it off, the stage is a flat gray panel that says so, and a click on it turns the keyboard on. The page is
  roomy from a body height of `ROOMY_NEED` points (taller stage, bigger caps and circles) and compact below it, so it
  fits the smallest card. The trackpad hold is off by default and is never switched on for the person, so it starts off;
  on a laptop (a trackpad is found, counted without starting the touch source) the keyboard starts on and says
  "Recommended for laptops", because many laptop users prefer a key combination to a hold. "Next" waits for the first
  combination while the keyboard is on. In a Wayland session the keyboard says it is not available. The choices are
  written with "Done" by `Welcome::apply_to`.
- It is a mode of the Settings window, not a second window: `App::welcome` is `Some` and
  `settings_open` is true, so the pie stays hidden while it is open.
- The only text that depends on the OS lives in pure functions of `Os` (`setup_title`, `setup_lead`,
  `setup_steps`, `touch_note`), so a test covers every system.
- Esc and Skip close it without applying anything; Done also applies the picked
  persona, the ways to open the pie, the intelligent-pie box and the launch-at-login box. Either way it is remembered as shown.

## The pie

The pie is a ring of slices with a one-pixel hairline each, light or smoked graphite like Settings.
Behavior, Pie material chooses between three styles: **Solid** (below), **Glass** and **Gen Z**. The hovered
slice blends to the accent, its icon and name turn to the readable color for that accent
(`on_accent`), and a bright bar grows along its rim. A soft shadow sits behind the ring, one blurred shape (no
stack of discs, which left a visible step at each edge). The white center disc shows the active mode or the app icon, and the "hold for
Settings" progress arc draws around it.

**Glass** (`ui/pie/glass.rs`) makes the slices translucent and paints the light on them as smooth fields,
the way Apple's Liquid Glass reads: one mesh per slice whose vertices carry a continuous value (a milky
frost that thins out from the inner edge, a sheen that swells toward the rim, a thin bright rim and a soft
glow just inside it). The rim follows a single light from the top left, so it is bright on the lit side and
almost gone on the far side, with a weaker glint at the opposite corner; a faint dark edge on the shaded
side gives depth. No band, step or flat stroke is used anywhere, because those are what looked broken. Three sliders, in percent: *Clearness* (how
much of the page shows through, never fully clear), *Frost* and *Shine*. A strip of colors in Settings
previews them. The window cannot read what is behind it, so the frost is **painted, not a real blur of
the desktop**; a true backdrop blur needs a native call per system (NSVisualEffectView on macOS, the DWM
on Windows, the compositor on Linux) and is a follow-up.

**Liquid optics** (`ui/pie/liquid.rs`, the `liquid-glass` feature, setting `glass_liquid`) replaces the painted slices
with a picture drawn by rust-glass on a worker thread. The pie sends a `Scene` (the slices as angles, radii and
numbers) whenever it changes and paints the newest texture under the icons; the hover, the badges and the pill stay
egui. Limits to keep in mind when changing it: rust-glass clears to an opaque color and only draws rounded rectangles,
so a slice is a chain of circles (`circles`) and the alpha is read from a second copy in the right half of the canvas
(`pack`); the glass has no screen to refract, only its own backdrop (`gpu::backdrop`); a pie with a custom outline is
painted; and the Settings tiles (`settings/demo.rs`) are painted too. `Link::poll` says what to draw: `Painted`
(no worker, no picture yet, dead), `Pending` (worker warm, picture of this pie not there yet: no glass for a frame) or
`Ready`. Anything that fails turns the pie back to `Painted` for the rest of the run (log: `ui` / `liquid_off`).

Glass is **always smoked graphite**, in the light appearance as well (`draw::glass_colors`): pale glass on a
light page has nothing to catch the light against, so it looked washed out. Only the Solid style follows the
appearance.

**What follows the Settings theme.** Only **Solid** does: its colors come from the theme in use
(`draw::pie_colors()` asks `theme::pie_colors_of`). **Glass** and **Gen Z** are materials with their own drawing
code and colors, the same under every theme (`draw::glass_colors`, `draw::genz_colors`), so a fix to the way a
pie is drawn goes to the code of that material (the `match` on `Material` in `pie/mod.rs` and in the demos of
`settings/demo.rs`, and `pie/glass.rs`, `pie/genz.rs`), not to the theme. The *Gen Z* theme of Settings and the *Gen Z* pie material are two separate choices that happen to share
the look of the website.

**Gen Z** (`ui/pie/genz.rs`) is the pie of the website: opaque white slices, a 2.2-point near-black outline on
every slice, the center disc and the badges, and a *hard* shadow (the same shape in ink, offset 3 right and 4
down, farther under the hovered slice) instead of the blurred one. The slice under the pointer fills with the
accent as on Solid; the bright rim bar is left out, the outline already marks the edge. Like Glass it is the same
in both appearances (`draw::genz_colors`). Its functions (`slice`, `core`) mirror those of `glass.rs`, so the pie,
the badges and the preview in Settings choose a material the same way (`pie::Material` is the choice, with its
colors, for the demos).

**Shape.** The pie is a regular polygon with rounded corners (`pie_custom_shape`, on by default: 8 sides, 55 % round, turned 240 degrees) unless that is switched off, and then a circle
(`geometry::Outline`: sides, roundness, turn; it never leaves the circle of the window). Every ring is still made
as a plain donut and then moved along its radius by one `draw::Bend` (inner edge a circle, outer edge the outline,
radii between stretched), so the slices of all three materials, their outlines, the rim and the shadow take the
shape the same way, and the icons are put at `Bend::radius`. Selection is by angle only, so it does not change; the
one place that cares about the rim, a drag crossing it over a submenu slice, asks the same `Outline` (`tap/resolve.rs`).
The center disc and the dead zone stay round, and so do the Menu tab editor and the badges of an "Open app" slice.

Timing: 0.22 s to open (slices appear one after another, with a small overshoot), 0.12 s to close.

## Why it used to look jagged and choppy

| Symptom | Cause | Fix |
|---|---|---|
| Stair-stepped edges on the slices and on the logo | The slices were a hand-made `egui::Mesh`. egui anti-aliases the shapes it tessellates itself, but draws a raw mesh as is | `ring_slice_mesh` adds a transparent fringe around every edge, so the GPU fades the edge over one physical pixel |
| Jagged diagonal window border | The focus border was four mesh strips with a gradient, again unfiltered, and it could not follow rounded corners | `window_outline`: an ordinary rounded `rect_stroke` |
| Soft hairlines and text in Settings | The card was centered at fractional coordinates, so one-pixel lines fell between two pixels | `snap_rect` puts the window on whole pixels; the pie window is positioned on a whole point |
| Dark fringe around icons | Icons were scaled down with their transparent pixels (often black) mixed in | `prepare_icon` premultiplies before a Lanczos resize and clamps afterwards |
| Pie opening felt slow at the end, or stuttered with frame rate | `smooth_approach` (exponential) was fed through `ease_out_back`, so the curve was eased twice: long invisible tail, flattened overshoot | `step_linear` gives a fixed duration; one easing curve is applied on top |
| Ring cut off at the window edge while overshooting | The overshoot could grow the ring past the window | the radius is clamped to `pie_outer + OVERSHOOT_ROOM` |
| Visible facets on large rings | A fixed 0.06 to 0.07 rad step regardless of radius | `arc_segments` picks the step from a 0.02 pt error budget |

## Rendering rules

1. **Do not push a raw `egui::Mesh` for anything with an edge.** Use `ui::draw::ring_slice` or an egui
   shape (`circle_filled`, `rect_filled`, `Shape::line`, `Shape::closed_line`).
2. **Feather by one physical pixel**, that is `1 / pixels_per_point`, never a fixed number of points.
3. **Put static hairlines on the pixel grid** (`snap_rect`, `snap_to_pixel`). Do not snap things that
   animate: a snapped size that changes every frame jitters.
4. **Animate with `step_linear` plus one easing curve.** Use `smooth_approach` only for values that chase
   a moving target (hover highlights), where "never quite arrives" is wanted.
5. **Pick curve resolution from the error you accept** (`arc_segments`), not from a constant.
6. **Keep icons premultiplied** from load to draw; never upload a texture with a color channel above its
   alpha.
7. **Keep colors, radii and sizes in `theme.rs`, and let a widget ask for them.** A widget takes a color from
   `pal()`, and a radius, an outline or a shadow from `shape()` (or from `control_r()`, `control_stroke()`,
   `paint_control()`, `card()`, `popup_frame()`), and a size from `CONTROL_H`, `GAP`, `PANEL_PAD`. Never write a
   color, a radius or an outline in a widget, never keep a color in a `const`, and never branch on the theme
   (`if theme == "genz"`): a look that a theme needs and the tokens cannot say is a new token (see *Themes*), not
   a special case. Fix a widget once and every theme gets the fix.
8. **Draw only what is on screen.** A list or grid that can pass a screenful uses `ScrollArea::show_rows` (see `icon_picker.rs`), builds its tiles from indexes instead of cloned strings, and loads textures only for the visible rows, a few per frame (`LOADS_PER_FRAME`).
9. **Limit a file where it enters.** Read an image's size from its header and refuse it before decoding (`draw::MAX_SOURCE_SIDE`); shrink what the user chooses once (`ui::iconfit`) and say so in the status bar.

## Demos

A setting whose effect is hard to put in words gets a small looping animation at the top of its panel
(`ui/settings/demo.rs`): the hold times, the double-click gesture, which app the pie works on, what
"Open app" does to an app on another desktop, how the pie looks (size, names, material), which pie the
side buttons follow, when the idle memory is freed, and what the mouse scan does. Every demo is drawn on
the same stage, `STAGE_H` (190 points) tall, with the pie centered at `PIE_Y`; a build-time check keeps the
pie, its name and the caption inside it. The rules:

1. **The demo reads the settings being edited**, so a slider or a choice changes it at once. It never
   writes to the config.
2. **Split the logic from the painting.** A pure function turns the seconds of the loop and the settings
   into a frame (numbers from 0 to 1); the painting only draws it. Test the frames, and test that every
   demo draws.
3. **Draw with the painter that is there.** The demos use egui shapes, `ring_slice` and the pie colors, so
   they look like the pie they show. They need no image, no crate and no new font.
4. **Ask for the next frame only while the demo is on screen** (`Ui::is_rect_visible`), at 30 frames a
   second. A page that is not visible, and a closed window, cost nothing.
5. **Keep a loop short** (about 3 to 6 seconds), and let it end where it started, so the jump from the last
   frame to the first is not seen.

## Transparent window on Windows

The pie and the Settings card are drawn on a borderless window whose background is fully transparent
(`with_transparent(true)`, `clear_color` is `[0, 0, 0, 0]`, the central panel has no frame).
Whether that really is transparent depends on the renderer and the OS:

| Platform | Renderer | Result |
|---|---|---|
| macOS | `wgpu` (eframe default, Metal) | transparent |
| Windows | `wgpu` (eframe default since 0.34; DX12, Vulkan or GL surface) | opaque: the pie sits in a **black box** |
| Windows | `glow` (OpenGL through glutin) | transparent, **once the OS frame is stripped** (rule 4): the pixel format has an alpha channel and winit turns on per-pixel alpha. Verified on Windows in 0.3.0 |

So `Cargo.toml` selects the renderer per target: Windows builds eframe with `default-features = false`
and `glow`, every other target keeps the defaults. Rules:

1. **Never enable eframe's `wgpu` feature in the Windows dependency table.** If both renderers are
   compiled in, eframe prefers `wgpu` and the black box comes back.
2. **Keep every layer above the window transparent:** `clear_color` alpha 0, `CentralPanel` with
   `Frame::new()` in pie mode. Settings paints its own opaque card inside the margin (`WIN_MARGIN`).
3. **Check with a clean build.** After changing eframe features run `cargo tree -i wgpu --target
   x86_64-pc-windows-msvc`: it must report that `wgpu` is not part of the Windows build.

4. **Strip the OS frame (Windows).** `glow` alone is not enough: winit creates every window from
   `WS_CAPTION | WS_BORDER | WS_EX_WINDOWEDGE` and only *hides* the title bar for
   `with_decorations(false)` (it answers `WM_NCCALCSIZE` with "client area = whole window"). The DWM
   still sees a framed window, so around the transparent pie it draws a 1 px border (Windows 11),
   a shadow, and fills the frame with the inactive-caption color, which is **white**: that is the
   white box with a border. `platform::clear_window_frame` (`platform/windows/window.rs`) turns the
   window into a plain `WS_POPUP`, clears the edge styles, and sets `DWMWA_BORDER_COLOR = NONE`,
   `DWMWCP_DONOTROUND` and the empty blur region. winit rewrites the styles on every
   show / hide / click-through / window-level change, so `App::logic` calls it **on every frame**
   (it is a no-op when the styles are already right); `lib.rs` also calls it once at creation.
   Do not remove either call. A window subclass in the same file also answers `WM_STYLECHANGING`
   (fixes the styles *before* winit's write lands: no white flash), `WM_NCCALCSIZE` (egui-winit
   requests winit's "undecorated shadow" for every borderless window, which shifts the client area
   down 1 px and leaves a white 1 px line at the top) and `WM_NCPAINT`.

If a machine still shows a black box with `glow`, note the Windows version, the GPU and driver (laptops
with two GPUs behave differently), and whether Settings is affected too, then open an issue.

## Transparent window on Linux

The same single window is created as on the other platforms: borderless, transparent
(`with_transparent(true)`), always on top, click-through in pie mode (`with_mouse_passthrough`), not
focused (`with_active(false)`). What differs is what stands between that request and the screen.
**None of the rows below was checked on a real desktop yet**; the Linux backend has only been exercised
against a bare X server (see `docs/developer/LINUX_MIGRATION.md`, "Implementation status").

| Setup | Expected result |
|---|---|
| X11, a compositing manager is running (Mutter, KWin, Xfwm with compositing on, picom...) | transparent: the window has an alpha channel and the compositor blends it |
| X11, **no** compositing manager (a bare i3, bspwm or openbox) | opaque: the pie sits in a **black box**. Per-pixel alpha needs a compositor. Not handled yet; the planned fallback is an XShape mask, see `docs/developer/LINUX_MIGRATION.md` |
| Wayland session | the window runs through XWayland, because only eframe's `x11` feature is enabled (on purpose, so that the window can be placed under the pointer). Whether it is stacked above Wayland-native windows depends on the compositor |

Rules:

1. **Use `glow`, never `wgpu`, in the Linux dependency table.** `Cargo.toml` builds eframe with
   `default-features = false` and `glow` + `x11` on Linux, like Windows, so that a Vulkan-less machine
   still works and the surface has an alpha channel. If both renderers are compiled in, eframe prefers
   `wgpu`. After changing eframe features run `cargo tree -i wgpu --target x86_64-unknown-linux-gnu`:
   it must report that `wgpu` is not part of the Linux build. Do not add the `wayland` feature either
   without reading the "Pie window" part of `docs/developer/LINUX_MIGRATION.md`: a plain Wayland window cannot
   choose its position or stay on top.
2. **Keep every layer above the window transparent**, exactly as in the Windows rules: `clear_color`
   alpha 0, `CentralPanel` with `Frame::new()` in pie mode.
3. **There is no frame to strip.** `platform::clear_window_frame` does nothing on Linux. winit asks the
   window manager for no decorations (`with_decorations(false)`); a window manager that ignores that
   would draw a frame, which has not been seen yet.
4. **The window class is `cursorpie`** (`with_app_id` in `lib.rs`, which sets `WM_CLASS`). It lets a
   window-manager rule or a launcher recognize the window. The backend also skips its own windows when
   it looks for the app under the pointer, by process id and by this id, so the pie never counts as
   "the app below".
5. **The scale is global.** X11 has no per-monitor scale. `platform/linux/x11.rs` reads
   `WINIT_X11_SCALE_FACTOR`, else `Xft.dpi` divided by 96, the numbers winit is expected to use, so the
   pointer and the window agree. If the pie sits off-center on a high-DPI display, compare
   `xrdb -query | grep Xft.dpi` with the scale the window uses.
6. **What is not done.** No `_NET_WM_WINDOW_TYPE` hint, no skip-taskbar or skip-pager hint, no
   override-redirect, no XShape fallback. A window manager may therefore show a taskbar button for the
   pie, or tile it (tiling window managers such as i3 and bspwm are the likely trouble). The planned
   test of the common window managers is spike S3 in `docs/developer/LINUX_MIGRATION.md`.

If a machine shows a black box, note the desktop or window manager, whether a compositor runs, the GPU
and driver, and whether the session is X11 or Wayland (XWayland), and whether Settings is affected too,
then open an issue.

## Testing

Everything that does not need a window is unit tested, and runs on every OS through the stub backend:

```sh
cargo test ui::draw             # mesh geometry, easing, snapping, icon scaling
cargo test ui::settings::theme  # palette contrast, accent text, radii
cargo test ui::settings::window # window layout bands
cargo test                      # everything
```

What the tests pin down:

- `ring_slice_mesh`: every index is valid, only the core is opaque, the fringe lies half a feather
  outside each edge, the covered area is unchanged, a full ring has no seam, degenerate slices make no
  mesh.
- `prepare_icon`: size, color, premultiplied invariant, no bleed from transparent pixels.
- `step_linear`: fixed duration, stops exactly on the target, frame-rate independent.
- `arc_segments`: the chord error stays under the tolerance at every radius.
- `regions`: the bands tile the window without overlap, also at the minimum height.

Pixels on a screen cannot be unit tested, so see the checklist below before you open a pull request
that changes drawing.

## Manual visual checklist

Run `cargo run --release` and check on a **standard** display and a **Retina / high-DPI** display, or
at the very least change the display scaling once:

- [ ] Hold the trigger: the slices have smooth edges and a thin outline, with no stair-steps, at pie
      sizes 140, 200 and 360.
- [ ] Hover each slice: the accent fill and the rim bar fade in without flicker; icons stay sharp.
- [ ] Open a submenu: the ring blooms again around the cursor and is never cut off by the window.
- [ ] Open and close the pie ten times quickly: no leftover frame, no flash at the old position.
- [ ] Open Settings: the window outline is a clean one-pixel line, corners are round, no gradient
      mesh edge, and the shadow is not cut off at the window edge.
- [ ] Switch through all four sections: nothing moves in the top bar or the sidebar; the selected entry is
      a tinted pill with a filled icon.
- [ ] Shrink the display width (or use a 1366 x 768 display): the card fits, and the Menu editor still shows
      its fields without a horizontal scroll.
- [ ] Pick a very light accent (yellow) and a very dark one: Save and the selected slice stay readable.
- [ ] Every popup is a sheet: add a slice, pick an icon, New, Rename, Apps and Share all close with Esc and
      with a click outside, and Esc closes only the top one.
- [ ] Press Quit (sidebar, General on Linux, tray) with nothing changed: a sheet asks "Do you really want to
      quit?"; Cancel, Esc, the x and a click outside keep you in Settings. Change something and press Quit:
      the sheet names the unsaved changes; "Save and quit" saves, "Quit without saving" does not. All three
      buttons sit in one row at the right.
- [ ] With Settings open (behind another window, or minimized), hold the trigger: Settings comes forward and
      the footer explains why the pie did not open.
- [ ] No icon is a pair of letters, on the sidebar, the buttons, the pie and the icon picker.
- [ ] Top bar: red, (yellow) and green dots sit in the corner and show a tooltip. The yellow dot appears only
      while something is unsaved and goes away after Ctrl/Cmd+S or when you undo back to the start. Cancel or Esc
      with unsaved changes asks "Discard changes?": Enter discards, Esc keeps editing; with nothing unsaved they
      close at once. Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z still undo and redo.
- [ ] Pie editor: the left button never pans (drag on the background draws a selection box; the middle button, Space +
      drag and the scroll pan). Dragging the middle of a submenu's pie moves it and the selected ones, the top pie does
      not move, Save keeps the places, and *Tidy up* puts them back. The **+** unfolds three groups in the bar and
      opens a list over it (Esc and a press outside close it); a right click opens the list at the pointer.
- [ ] Menu: **...** unfolds four icons to its left, hides **+** and becomes an **x**; each action folds it again.
- [ ] Shrink the screen height (or use a short laptop display): the Menu tab still fits.
- [ ] Use an image icon with a transparent background: no dark halo around it.
- [ ] Icon picker, **Mine** page, with 100 or more images in the `icons` folder: scrolling stays smooth, tiles show a dot-dot-dot for a moment and then their image, and memory does not jump when the page opens.
- [ ] Choose an image over 1000 px with **Image...**: the status bar says it was shrunk, the icon stays sharp, the original is untouched. Choose a text file renamed `.png`: the status bar says it cannot be read.
- [ ] Welcome window (`cargo tools user`, or delete `welcome_shown`, or use the tray item): the five pages fit without scrolling at
      the smallest card size, the page dots follow Back and Next, and Skip, Esc and Enter behave as the buttons say.
- [ ] Welcome window, page 3: on a laptop the *Keyboard* circle is colored and says "Recommended for laptops", *Trackpad* is
      gray, and "Next" waits for a combination until *Keyboard* is turned off. On a desktop with no trackpad
      both are gray. After "Done" the combination opens the pie and the trackpad hold is off (Settings > Behavior > Input).
      In a Wayland session the *Keyboard* circle says it is not available.
- [ ] Windows: hold the trigger over a bright window (a white page): the pie floats over it with no
      black or white box around the ring, and the same for the margin around the Settings card.
- [ ] Linux (X11): hold the trigger over a bright window: the pie floats over it with no black box. Repeat
      with the compositor switched off to see the fallback behavior, and note it.
- [ ] Linux: the pie is centered under the pointer at 100 percent and at a larger scale, and a tiling window
      manager does not tile it.
- [ ] Linux (Wayland session, XWayland): the pie appears above a native Wayland window, or note that it does not.
