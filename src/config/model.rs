//! The config data model: everything that is serialized to `config.json`.
//!
//! Enum variants are serialized by name (serde's default external tagging), so renaming one is a
//! breaking change of the file format.

use super::item_at;
use super::{SmartConfig, SmartSlice};
use crate::keys::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Something CursorPie can do.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
pub enum Action {
    /// Do nothing (for side buttons: let the click pass through to the app).
    #[default]
    Nothing,
    Key(Shortcut),
    /// App name ("Safari") or path ("/Applications/Safari.app"), passed to `open -a` on macOS. On
    /// Windows a program name ("chrome") or the path of an `.exe`.
    OpenApp(String),
    /// URL or file path, passed to `open` (macOS) or opened with its default handler (Windows).
    OpenUrl(String),
    /// Shell command, run with `/bin/sh -c` (macOS) or `cmd /C` (Windows).
    Command(String),
    /// Do something in the browser, through the browser extension: a line such as `media.next`,
    /// `tab.close` or `chat.send_to Anna :: on my way` (the command, then its text). See
    /// [`bridge::commands`](crate::bridge::commands) for the commands and
    /// `docs/BROWSER_EXTENSION.md`. Needs [`Config::browser_bridge`](super::Config::browser_bridge)
    /// and the extension; without them it tells the person so and does nothing.
    Browser(String),
    Sequence(Vec<Action>),
    /// Pause this many milliseconds (at most [`MAX_WAIT_MS`](super::MAX_WAIT_MS)). Made by the
    /// *Wait* block of a flow; useful inside a `Sequence` too.
    Wait(u32),
    /// Run the flow with this id (see [`Config::flows`] and the [`flow`](super::flow) module).
    /// Nothing happens when no flow has that id.
    Flow(String),
}

impl Action {
    /// The app this action opens, if it opens one: the text of an [`Action::OpenApp`], or of the
    /// first one of a [`Action::Sequence`]. `None` for everything else and for a blank app name.
    ///
    /// This is the app an "Open app" slice offers the choice "new window or the one that is open"
    /// for (see [`running`](crate::running)).
    pub fn open_target(&self) -> Option<&str> {
        match self {
            Action::OpenApp(app) => Some(app.trim()).filter(|a| !a.is_empty()),
            Action::Sequence(steps) => steps.iter().find_map(Action::open_target),
            _ => None,
        }
    }

    /// What this action opens that a slice can offer the choice for: the first "Open app" step
    /// with a name, or the first "Open URL" step with a web link, in the order they run (a
    /// [`Action::Sequence`] is looked through). `None` for everything else, a blank app name, and a
    /// link that is not a web link (a file, `mailto:`...).
    ///
    /// [`Action::open_target`] is the same for apps only.
    ///
    /// Use [`Action::open_choice_key`] to know what the pie asks about: a web link only counts
    /// when the browser extension is on.
    pub fn open_choice_target(&self) -> Option<OpenTarget<'_>> {
        match self {
            Action::OpenApp(app) => Some(app.trim())
                .filter(|a| !a.is_empty())
                .map(OpenTarget::App),
            Action::OpenUrl(url) => Some(url.trim())
                .filter(|u| is_web_url(u))
                .map(OpenTarget::Url),
            Action::Sequence(steps) => steps.iter().find_map(Action::open_choice_target),
            _ => None,
        }
    }

    /// The key of what a press asks about for this action (see [`OpenTarget::key`]): an app, or a
    /// web link when `bridge` is true. A web link needs the browser extension (the setting
    /// [`Config::browser_bridge`]): without it CursorPie cannot know which pages are open, so the
    /// slice just opens the link, with no choice.
    pub fn open_choice_key(&self, bridge: bool) -> Option<String> {
        match self.open_choice_target()? {
            OpenTarget::Url(_) if !bridge => None,
            target => Some(target.key()),
        }
    }
}

/// What an "Open" slice can offer the choice "new window or the one that is open" for: an app, or a
/// web page (an `http://` or `https://` link).
///
/// The choice is made by [`Action::open_choice_target`]; [`OpenTarget::key`] is the one string the
/// cache of [`running`](crate::running) knows it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenTarget<'a> {
    /// The text of an [`Action::OpenApp`], trimmed and not blank.
    App(&'a str),
    /// The text of an [`Action::OpenUrl`], trimmed, when it is a web link (see [`is_web_url`]).
    Url(&'a str),
}

/// What a web link's key starts with, so it can never be mistaken for an app (see
/// [`OpenTarget::key`]).
pub const URL_KEY_PREFIX: &str = "url:";

impl OpenTarget<'_> {
    /// The key the running-cache knows this target by: the app as typed, or [`URL_KEY_PREFIX`] and
    /// the link.
    pub fn key(&self) -> String {
        match self {
            OpenTarget::App(app) => (*app).to_string(),
            OpenTarget::Url(url) => format!("{URL_KEY_PREFIX}{url}"),
        }
    }
}

/// Whether `text` is a web link: `http://` or `https://` (any case). Only those get the choice
/// between a new window and the page that is open. A file path, a `mailto:` link or any other scheme
/// is opened as it always was.
pub fn is_web_url(text: &str) -> bool {
    let t = text.trim();
    ["http://", "https://"]
        .iter()
        .any(|p| t.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))
}

/// What a slice does.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub enum ItemKind {
    /// Selecting it makes the side buttons (back/forward) send these actions, and every other extra
    /// button of the mouse (button number 5 and up) the action listed for it in `extra`. A button
    /// that is not listed passes through to the app. Files from before extra buttons existed have
    /// no `extra` and load with none.
    Mode {
        back: Action,
        forward: Action,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        extra: BTreeMap<i64, Action>,
    },
    /// Runs the action when you release the button over the slice.
    Run(Action),
    /// Drag outward across the rim to open it.
    Submenu(Vec<Item>),
    /// A submenu whose slices are not written by hand: they are suggested when the pie opens, from
    /// what CursorPie learned (see [`smart`](crate::smart)). Opens like a submenu; empty while
    /// [`SmartConfig::enabled`](super::SmartConfig::enabled) is off.
    Smart(SmartSlice),
}

/// One slice of a ring.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// Text / emoji, or an image path (.png .jpg .jpeg .webp), e.g. "~/Pictures/undo.png"
    pub icon: String,
    pub kind: ItemKind,
    /// Only for a submenu: how far its pie was moved from the place the pie editor gives it, as
    /// `[x, y]` in the units of that canvas. It only decides where the pie is drawn *in Settings*;
    /// the pie that opens under the pointer ignores it. Left out when the pie was never moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 2]>,
}

/// How far (in canvas units) a pie of the pie editor can be moved from its place in either
/// direction; [`Config::sanitize`] cuts a hand-edited `at` down to this.
pub const PIE_AT_LIMIT: f32 = 3000.0;

/// How the pie of an app that has its own profile is opened.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum AppGesture {
    /// Classic: hold opens the pie of the app in front (if it has one).
    Merged,
    /// New: hold opens the general pie, double-click opens the app's own pie.
    #[default]
    DoubleClick,
}

/// What the extra click does while a pie opened by a trackpad hold is open (macOS trackpad, see
/// `docs/developer/TRACKPAD_HAPTICS_PLAN.md`).
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum TouchClickAction {
    /// The same as the right-click: the side buttons now follow the other pie; the pie stays open.
    #[default]
    SwitchPie,
    /// The hovered *Mode* slice becomes the active mode of its profile, without closing the pie.
    /// Over any other slice the click does nothing.
    PickHovered,
    /// The click is swallowed and does nothing.
    Nothing,
}

/// How the key combination of [`Config::key_trigger`] drives the pie.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum KeyPieMode {
    /// A quick tap of the combination leaves the pie open (choose with a click or a tap, press the
    /// combination again or Esc to close it); holding it longer than [`KEY_TAP_MS`] is a hold: the
    /// pie closes and runs the slice under the pointer when the key is let go.
    #[default]
    Auto,
    /// Hold the combination: the slice under the pointer runs when the key is let go, like
    /// holding the mouse trigger.
    Hold,
    /// Press the combination once: the pie stays open until a click (or tap) chooses a slice, the
    /// combination is pressed again, or Esc is pressed.
    Toggle,
}

/// In [`KeyPieMode::Auto`]: a key let go within this many ms of its press was a tap.
pub const KEY_TAP_MS: u64 = 250;

/// How the app's icon looks in the center of an app's own pie.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum AppIconStyle {
    /// One color: a silhouette of the icon in the ink of the pie, like the other icons of the pie.
    #[default]
    Glyph,
    /// The app's own icon, in its own colors.
    Color,
}

/// A soft shadow under the app's icon in the center of the pie, so the icon stands out from a plain
/// white disc.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum IconShadow {
    /// A soft shadow while the center is a light, solid disc (the light appearance without glass),
    /// none where the icon already stands out.
    #[default]
    Auto,
    /// Always a soft shadow.
    Soft,
    /// Always a stronger shadow.
    Strong,
    /// Never.
    Off,
}

/// Which pie the side buttons follow in an app that has a pie of its own, until you choose another.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum SideTarget {
    /// The app's own pie.
    #[default]
    App,
    /// The general pie, even inside an app that has its own.
    General,
}

/// How CursorPie decides which app a gesture is about.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum TargetApp {
    /// The app in front (the one with keyboard focus).
    Focused,
    /// The app whose window is under the pointer, even if it is not in front.
    #[default]
    UnderCursor,
}

/// What an "Open app" slice does when the app's window is on another virtual desktop (Windows) or
/// Space (macOS).
///
/// The OSes offer different choices, see [`Os::desktop_modes`](crate::platform::Os::desktop_modes).
/// Every value is kept on every OS so a `config.json` copied between them stays whole;
/// [`DesktopMode::effective`] is what an OS makes of a value it does not offer.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum DesktopMode {
    /// Go to the desktop the app's window is on, like clicking its Dock icon or taskbar button.
    #[default]
    SwitchToApp,
    /// Pull the app's window onto the current desktop and show it here. macOS only, and
    /// experimental: it needs private system calls, which fail silently on some macOS versions.
    /// When it fails CursorPie switches to the app's desktop instead.
    BringToCurrent,
    /// Never change desktops: open the app the way it was opened before this setting existed.
    DoNothing,
}

impl DesktopMode {
    /// Whether "Open app" should look for the app's window on the other desktops.
    pub fn follows_app(self) -> bool {
        self != DesktopMode::DoNothing
    }

    /// The mode that is carried out on `os`: the mode itself when `os` offers it, otherwise
    /// [`SwitchToApp`](DesktopMode::SwitchToApp), the closest thing it can do.
    pub fn effective(self, os: crate::platform::Os) -> DesktopMode {
        if os.desktop_modes().contains(&self) {
            self
        } else {
            DesktopMode::SwitchToApp
        }
    }
}

impl ItemKind {
    /// What this slice does for the side or extra button `button` (mouse button numbers: 3 back, 4
    /// forward, 5 and up extra). `None` unless it is a mode; `Nothing` for a button it does not
    /// handle.
    pub fn button_action(&self, button: i64) -> Option<&Action> {
        static NOTHING: Action = Action::Nothing;
        match self {
            ItemKind::Mode {
                back,
                forward,
                extra,
            } => Some(match button {
                crate::mouse::BACK => back,
                crate::mouse::FORWARD => forward,
                b => extra.get(&b).unwrap_or(&NOTHING),
            }),
            _ => None,
        }
    }
}

impl Item {
    /// Creates a side-button mode slice that sends the `back` / `forward` shortcuts.
    pub fn mode(name: &str, icon: &str, back: Shortcut, forward: Shortcut) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            kind: ItemKind::Mode {
                back: Action::Key(back),
                forward: Action::Key(forward),
                extra: BTreeMap::new(),
            },
            at: None,
        }
    }
    /// Creates a slice that runs `action` when the button is released over it.
    pub fn run(name: &str, icon: &str, action: Action) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            kind: ItemKind::Run(action),
            at: None,
        }
    }
    /// Creates an intelligent slice: a ring that is suggested when the pie opens.
    pub fn smart(name: &str, icon: &str, slice: SmartSlice) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            kind: ItemKind::Smart(slice),
            at: None,
        }
    }
    /// Creates a slice that opens a nested ring.
    pub fn submenu(name: &str, icon: &str, items: Vec<Item>) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            kind: ItemKind::Submenu(items),
            at: None,
        }
    }
}

/// Whether Settings and the pie are drawn light or dark.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum Appearance {
    /// Follow the system (light when the system does not say).
    #[default]
    System,
    Light,
    Dark,
}

/// Shortest and longest time the notice of an action stays on screen, in milliseconds.
pub const HUD_MS_MIN: u64 = 500;
pub const HUD_MS_MAX: u64 = 6000;
/// Smallest and largest size of the notice, in percent of the normal size.
pub const HUD_SIZE_MIN: u32 = 70;
pub const HUD_SIZE_MAX: u32 = 160;

/// Where the notice of the actions CursorPie carries out (see [`crate::ui::hud`]) appears.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum HudPosition {
    /// Bottom center of the display the pointer is on, above the dock or taskbar.
    #[default]
    Bottom,
    /// Top center of the display the pointer is on.
    Top,
    /// Just below the pointer.
    Cursor,
}

/// How the slices of the pie are drawn.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum PieStyle {
    /// Opaque slices.
    Solid,
    /// Translucent, frosted slices with a bright rim, like frosted glass.
    Glass,
    /// The pie of the website: white slices with thick dark outlines and hard shadows, the accent
    /// on the slice under the pointer. The same in the light and the dark appearance. The style of
    /// a fresh install.
    #[default]
    GenZ,
}

/// A pie: its slices, and the apps it applies to.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    /// App ids: bundle identifiers on macOS ("com.apple.Safari"), lower-case executable names on
    /// Windows ("chrome.exe"). Empty = fallback profile.
    pub apps: Vec<String>,
    pub items: Vec<Item>,
    /// Path (indices) of the item whose side-button actions are currently active.
    pub active: Vec<usize>,
}

impl Profile {
    /// The general (fallback) profile: the only one that lists no apps. There is exactly one;
    /// every other profile lists at least one app (see [`Config::sanitize`]).
    pub fn is_general(&self) -> bool {
        self.apps.is_empty()
    }

    /// A new profile for the app `bundle` with one starter slice. `None` if the name or the app
    /// is blank, because a profile that is not the general one must belong to an app.
    pub fn for_app(name: &str, bundle: &str) -> Option<Self> {
        let (name, bundle) = (name.trim(), bundle.trim());
        if name.is_empty() || bundle.is_empty() {
            return None;
        }
        Some(Self {
            name: name.into(),
            apps: vec![bundle.into()],
            items: vec![super::presets().remove(0)],
            active: vec![0],
        })
    }

    /// The slice whose side-button actions are currently active, if `active` still points at one.
    pub fn active_item(&self) -> Option<&Item> {
        item_at(&self.items, &self.active)
    }
}

/// The value of `show_labels` for a file that does not have the field: before the setting existed
/// the pie always showed the names.
fn names_on() -> bool {
    true
}

/// Colors of one appearance (light or dark) that replace the ones it comes with. A color left out
/// (`None`) keeps the one of the appearance, and what depends on a color (the hairlines, the
/// controls, the secondary text) follows it.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ModeColors {
    /// The page behind the panels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<[u8; 3]>,
    /// The panels and the popups.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<[u8; 3]>,
    /// The sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<[u8; 3]>,
    /// The text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<[u8; 3]>,
}

impl ModeColors {
    /// Whether no color is replaced.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The colors the user chose for each appearance. The light and the dark ones are kept apart, so
/// changing one never changes the other.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ThemeColors {
    #[serde(skip_serializing_if = "ModeColors::is_default")]
    pub light: ModeColors,
    #[serde(skip_serializing_if = "ModeColors::is_default")]
    pub dark: ModeColors,
}

impl ThemeColors {
    /// Whether no color is replaced, in either appearance.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The colors of the dark appearance, or of the light one.
    pub fn mode(&self, dark: bool) -> &ModeColors {
        if dark { &self.dark } else { &self.light }
    }

    pub fn mode_mut(&mut self, dark: bool) -> &mut ModeColors {
        if dark {
            &mut self.dark
        } else {
            &mut self.light
        }
    }
}

/// The whole configuration. `#[serde(default)]` keeps older files loadable: every field
/// missing from a file takes its value from [`Config::default`].
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub profiles: Vec<Profile>,
    pub pie_hold_ms: u64,
    pub settings_hold_ms: u64,
    /// Holding the trigger in the center of the pie opens Settings after `settings_hold_ms`
    /// (only the untouched top ring of the pie that opened on the hold). Off by default: the pie
    /// never turns into Settings by itself (Space does, see `settings_by_space`).
    pub settings_by_hold: bool,
    /// Pressing Space while a pie is open opens Settings: any ring, submenus and the pie of an
    /// app included. On by default.
    pub settings_by_space: bool,
    /// How many presses of Space open Settings: 1 or 2 (two must come within half a second).
    pub settings_space_presses: u8,
    pub pie_size: f32,
    pub accent: [u8; 3],
    /// Which look Settings and the Solid pie have: the id of a built-in theme (`genz`, `sage`,
    /// `bubblegum`) or of a file of the themes folder (see [`super::store::themes_dir`]). An id that
    /// is not there is shown as the default theme (Gen Z) and kept, so the theme comes back with its
    /// file. Not saved while it is the default.
    #[serde(skip_serializing_if = "is_default_ui_theme")]
    pub ui_theme: String,
    /// The colors that replace the ones of the light and of the dark appearance, laid over the theme.
    #[serde(skip_serializing_if = "ThemeColors::is_default")]
    pub theme: ThemeColors,
    /// Mouse button that opens the pie: 2 = middle, 5/6/7 = extra buttons.
    pub trigger_button: i64,
    /// Whether `trigger_button` opens the pie at all. On by default, so a file from before this
    /// setting existed keeps working. Off: the button is left to the app under the pointer (nothing
    /// is grabbed or swallowed) and the pie opens only by the keyboard or the trackpad. Use
    /// [`Config::mouse_button`] in the mouse paths, never `trigger_button` alone.
    pub mouse_trigger: bool,
    /// Dragging right after pressing opens the pie instantly (disables middle-drag pass-through).
    pub flick: bool,
    pub sound: bool,
    /// Show a small notice on screen (a pill with an icon and a line of text) for each action that
    /// runs: an app that opens, a link, a shortcut, a flow. See [`crate::ui::hud`].
    pub hud: bool,
    /// Where that notice appears.
    pub hud_position: HudPosition,
    /// How long the notice stays, in milliseconds.
    pub hud_ms: u64,
    /// How big that notice is, in percent of the normal size (see `HUD_SIZE_MIN` and `HUD_SIZE_MAX`).
    pub hud_size: u32,
    pub launch_at_login: bool,
    pub app_gesture: AppGesture,
    pub double_click_ms: u64,
    /// Which app picks the pie (and gets the shortcuts): the one in front or the one under the pointer.
    pub target_app: TargetApp,
    /// With `UnderCursor`: bring that app to the front before sending it a shortcut.
    pub focus_target: bool,
    /// What an "Open app" slice does when the app's window is on another virtual desktop or Space.
    pub desktop_mode: DesktopMode,
    /// An "Open app" slice of an app that already runs offers two choices while it is hovered: a
    /// green + (a new window) and a yellow square (the app that is open). Off: the slice always
    /// does what it did before this setting existed (see [`running`](crate::running)).
    pub open_app_choice: bool,
    /// How a submenu opens. `true` (default): the "web" (trail) mode: the pie
    /// you came from shrinks to a small node (showing the center of that pie) on a thread to the
    /// submenu, every level left stays as a node on an arc around it in the order they were opened
    /// (nearest first, each smaller than the one before, joined by a thread with arrows), and
    /// moving the pointer onto a node returns straight to that pie. `false`: the classic mode, the
    /// submenu replaces the pie, re-centered on the pointer, and there is no way back inside the
    /// gesture.
    pub submenu_trail: bool,
    /// Trail mode: how far from the center of the ring on screen the nodes sit, in percent of the
    /// outer radius of the ring (see [`TrailShape`](crate::geometry::TrailShape)).
    pub trail_reach: u16,
    /// Trail mode: the radius of the node of the ring just left, in percent of the outer radius.
    pub trail_node: u16,
    /// Trail mode: how big each older node is next to the one before it, in percent (100 = all the
    /// same size).
    pub trail_shrink: u16,
    /// Trail mode: the angle between one node and the next around the ring, in degrees.
    pub trail_fan: u16,
    /// Trail mode: draw the thread (with its small arrows) that joins the nodes to the ring on
    /// screen. Off: only the nodes.
    pub trail_thread: bool,
    /// Trail mode: how fast the nodes glide to their places, in percent of the usual speed.
    pub trail_glide: u16,
    /// Use the CursorPie browser extension (it ships inside the program) to know which web pages
    /// are open, go to one, and open a link in a new window, for the choice of an "Open URL" slice
    /// (see [`bridge`](crate::bridge)). Off by default: the person installs the extension and
    /// switches this on.
    pub browser_bridge: bool,
    /// A flow may show a *panel*: a small window with fields, lists and buttons (an *Ask* block in
    /// Panel mode, see [`panel`](crate::panel)). On by default: the person wrote the flow.
    pub panels: bool,
    /// A run that takes a while (a flow, a pause, a sequence with a pause in it) opens a small
    /// progress panel by itself, with a bar, the step that is running and a Stop button (see
    /// [`runpanel`](crate::runpanel)). On by default; needs [`Config::panels`].
    pub progress_panel: bool,
    /// The browser extension may show panels too (a tab switcher, a question). Off by default,
    /// because it puts content from outside CursorPie on the screen; needs
    /// [`Config::browser_bridge`].
    pub extension_panels: bool,
    /// The website's **Flow Hub** may hand a flow to CursorPie through the browser extension (the
    /// *Install* button). Even then nothing is added before the person confirms in a panel of the
    /// app, and the flow is added as a new one (see [`flowhub`](crate::flowhub)). On by default,
    /// because of that confirmation; needs [`Config::browser_bridge`].
    pub flowhub_install: bool,
    /// Look for a newer release once a day, when Settings opens, and offer it (see
    /// [`update`](crate::update)). It is the only network connection CursorPie makes by itself; the package is only downloaded when the person presses *Install update*. On by default,
    /// also for a file saved before this setting existed; *Check now* in the About tab works either way.
    pub check_updates: bool,
    /// Which pie the side buttons follow in an app that has its own pie, until you choose another.
    pub side_default: SideTarget,
    /// Choosing a side-button mode in a pie makes the side buttons follow that pie.
    pub side_adopt: bool,
    /// Forget that choice when another app becomes the target.
    pub side_forget: bool,
    /// Right-click while the pie is open to switch which pie the side buttons follow.
    pub right_click_switch: bool,
    /// Ring color tells which pie the side buttons follow: accent = this one, `inactive_color` = the other.
    pub side_indicator: bool,
    pub inactive_color: [u8; 3],
    /// How long a pie preview stays after switching from the menu bar (0 = no preview).
    pub preview_ms: u64,
    /// The center of an app's own pie shows that app's icon (as a white silhouette) instead of the
    /// icon of the active side-button mode.
    pub center_app_icon: bool,
    /// With `center_app_icon`: the app's icon as a one-color silhouette or in its own colors.
    pub app_icon_style: AppIconStyle,
    /// With `center_app_icon`: when the icon gets a shadow (see [`IconShadow`]).
    pub app_icon_shadow: IconShadow,
    /// The name of the slice under the pointer is shown in a pill next to the pie, with the icon of
    /// the slice in its badge (see [`ui::pie::pill`](crate::ui::pie::pill)). Off (the default): the
    /// pie shows icons only. A file saved before this setting existed keeps the names.
    #[serde(default = "names_on")]
    pub show_labels: bool,
    /// Seconds without a pie or Settings on screen before the UI frees its caches and Settings
    /// state (0 = never). See [`ui::sleep`](crate::ui::sleep).
    pub sleep_after_s: u64,
    /// Light, dark or follow the system.
    pub appearance: Appearance,
    /// Whether the slices are opaque, frosted glass or Gen Z (thick outlines, hard shadows).
    pub pie_style: PieStyle,
    /// Glass only: how see-through the slices are, in percent (100 = clear, 0 = opaque).
    pub glass_clear: u8,
    /// Glass only: how frosted the glass is, in percent: the milky veil, the soft inner glow and
    /// the sheen. The window cannot blur what is behind it, so this is drawn.
    pub glass_frost: u8,
    /// Glass only: how bright the rim and the sheen are, in percent.
    pub glass_shine: u8,
    /// Glass only: draw the slices with the optics of rust-glass (bevel, dispersion, a rim that
    /// follows one light) instead of painting them. Falls back to the painted glass where there is
    /// no usable GPU, and on a pie with a custom outline. See [`ui::pie::liquid`](crate::ui::pie::liquid).
    pub glass_liquid: bool,
    /// The pie is not a circle but a regular polygon with rounded corners (see
    /// [`Outline`](crate::geometry::Outline)); the three numbers below shape it. On by default
    /// (8 sides, 55 % round, turned 240 degrees); off: a circle.
    pub pie_custom_shape: bool,
    /// Custom shape: how many sides the polygon has (3 to 12).
    pub pie_sides: u8,
    /// Custom shape: how round the corners are, in percent (0 = sharp, 100 = a circle).
    pub pie_round: u8,
    /// Custom shape: how far the polygon is turned, in degrees (0 = a flat side faces left).
    pub pie_turn: u16,
    /// Trackpad (macOS), precision touchpad (Windows) or touchpad (Linux): touching and holding
    /// opens the pie. **Off by default**, and never switched on for the person: they turn it on in
    /// Settings > Behavior > Trackpad, on the welcome guide, or with the scan button. Off: the touch
    /// source never starts (on macOS the private touch framework is never loaded, on Windows
    /// nothing is registered with Raw Input, on Linux `/dev/input` is not opened). Files from
    /// 0.10.0 and before may still carry `touch_auto_done`; it is ignored.
    pub touch_trigger: bool,
    /// Trackpad: how little the holding finger may move, in millimeters on the surface, before the
    /// hold stops counting.
    pub touch_still_mm: f32,
    /// Trackpad: what the extra click does while the pie is open.
    pub touch_click_action: TouchClickAction,
    /// Trackpad: no hold is armed this soon after a key press, in ms (0 = off).
    pub touch_typing_guard_ms: u64,
    /// Trackpad: while the pie is open, two more fingers that tap together (three on the surface)
    /// lock CursorPie for the trackpad; hold with one finger and tap with two to unlock it. See
    /// [`tap::touch::lock`](crate::tap). Off: two more fingers just close the pie, as before.
    pub touch_lock: bool,
    /// A key combination (modifiers and one key) that opens the pie where the pointer is, for people
    /// who would rather press keys than hold a button or keep a finger on a trackpad. `None` (the
    /// default) = off. The combination is taken by CursorPie (the app never hears it) while this
    /// is set. See [`tap::key_trigger`](crate::tap) and [`Config::key_trigger_mode`].
    pub key_trigger: Option<crate::keys::Shortcut>,
    /// A second combination that opens the pie of the app in front (what a double-click of the mouse
    /// trigger opens), or the general pie when the app has none. `None` = off.
    pub key_trigger_app: Option<crate::keys::Shortcut>,
    /// Hold the combination, tap it, or both: see [`KeyPieMode`].
    pub key_trigger_mode: KeyPieMode,
    /// Esc locks CursorPie while a pie is open, for every trigger (the mouse button, the trackpad
    /// hold); holding the trigger while it is locked and pressing Esc unlocks it. See
    /// [`tap::touch::lock`](crate::tap). The lock is one flag in memory: a restart unlocks it.
    pub esc_lock: bool,
    /// Haptic ticks on a trackpad (macOS), when the pie opens, the slice changes and the mode switches.
    pub haptics: bool,
    /// With `haptics`: also a tick when the hovered slice changes.
    pub haptic_hover: bool,
    /// The flows the *Flow* tab edits: chains of steps that a slice runs with [`Action::Flow`].
    /// Files from before flows existed have none.
    pub flows: Vec<super::flow::Flow>,
    /// The intelligent pie and the intelligent slices: learning from what you use, and suggesting
    /// it (see [`smart`](crate::smart)). Everything is off until `smart.enabled`. Files from
    /// before it existed have the defaults.
    pub smart: SmartConfig,
}

impl Config {
    /// What [`Config::mouse_button`] returns while the mouse does not open the pie: no real button
    /// has this number, so every comparison with it simply fails.
    pub const NO_MOUSE_BUTTON: i64 = -1;

    /// The button that opens the pie with the mouse, or [`Config::NO_MOUSE_BUTTON`] while
    /// `mouse_trigger` is off. The paths that listen to the mouse read this, so that one switch
    /// turns all of them off on every system. The trackpad hold keeps using `trigger_button` as the
    /// number of the press it stands for.
    pub fn mouse_button(&self) -> i64 {
        if self.mouse_trigger {
            self.trigger_button
        } else {
            Self::NO_MOUSE_BUTTON
        }
    }

    /// Whether a way other than the mouse can open the pie: the trackpad hold or a key combination.
    /// The mouse is only optional while this is true, otherwise the pie could never be opened.
    pub fn has_other_trigger(&self) -> bool {
        self.touch_trigger || self.key_trigger.is_some() || self.key_trigger_app.is_some()
    }

    /// Sets a combination of the keyboard trigger (`app`: the one for the pie of the app). One that
    /// the trigger cannot use (no modifier, or Esc) is ignored; one that the other combination
    /// already has takes it over, so the two are never the same.
    pub fn set_key_trigger(&mut self, app: bool, sc: crate::keys::Shortcut) {
        let usable = sc.mods & crate::keys::MOD_MASK != 0 && sc.key != crate::keys::key::ESCAPE;
        if !usable {
            return;
        }
        let same = |o: Option<crate::keys::Shortcut>| {
            o.is_some_and(|o| (o.key, o.mods) == (sc.key, sc.mods))
        };
        if app {
            if same(self.key_trigger) {
                self.key_trigger = None;
            }
            self.key_trigger_app = Some(sc);
        } else {
            if same(self.key_trigger_app) {
                self.key_trigger_app = None;
            }
            self.key_trigger = Some(sc);
        }
    }

    /// Index of the general (fallback) profile: the first one with no apps, or 0.
    pub fn global_profile(&self) -> usize {
        self.profiles
            .iter()
            .position(|p| p.apps.is_empty())
            .unwrap_or(0)
    }

    /// Index of the profile that lists `bundle`, if any.
    pub fn app_profile_for(&self, bundle: Option<&str>) -> Option<usize> {
        let b = bundle?;
        self.profiles.iter().position(|p| {
            p.apps
                .iter()
                .any(|a| crate::platform::OS.app_ids_equal(a, b))
        })
    }

    /// Index of the profile that already lists `app`, not counting the profile `except`. An app
    /// belongs to one profile only, so a profile that is about to take `app` asks this first.
    pub fn profile_owning(&self, app: &str, except: Option<usize>) -> Option<usize> {
        let app = crate::platform::OS.normalize_app_id(app);
        if app.is_empty() {
            return None;
        }
        self.profiles.iter().enumerate().position(|(i, p)| {
            Some(i) != except
                && p.apps
                    .iter()
                    .any(|a| crate::platform::OS.app_ids_equal(a, &app))
        })
    }

    /// Which profile applies for the given frontmost app.
    pub fn profile_for(&self, bundle: Option<&str>) -> usize {
        self.app_profile_for(bundle)
            .unwrap_or_else(|| self.global_profile())
    }
}

impl Config {
    /// The outline of the pie the settings ask for (see [`Outline`](crate::geometry::Outline)).
    pub fn outline(&self) -> crate::geometry::Outline {
        crate::geometry::Outline::from_settings(
            self.pie_custom_shape,
            self.pie_sides,
            self.pie_round,
            self.pie_turn,
        )
    }

    /// The shape of the trail the settings ask for (see [`TrailShape`](crate::geometry::TrailShape)).
    pub fn trail_shape(&self) -> crate::geometry::TrailShape {
        crate::geometry::TrailShape::from_percent(
            self.trail_reach,
            self.trail_node,
            self.trail_shrink,
            self.trail_fan,
        )
    }
}

/// The theme a fresh install starts with, and the one an unknown id is shown as.
pub const DEFAULT_UI_THEME: &str = "genz";

fn is_default_ui_theme(id: &String) -> bool {
    id == DEFAULT_UI_THEME
}
