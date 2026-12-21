//! The welcome window: a five-page introduction shown the first time CursorPie starts (and again
//! from the tray item "Welcome guide...").
//!
//! It is drawn in the same native window and with the same card, shadow, colors and widgets as
//! Settings, so it looks like part of the app and needs no second window. It is deliberately quiet:
//! one idea per page, centered, with few words. Its own pieces (the persona cards, the page dots,
//! the check) are *stickers* in the style of the website (`assets/site.css`): a 2-point outline in
//! the line color of the theme, a hard shadow that falls right and down, and the candy colors of
//! the site. While it is open `App::settings_open` is true (so the pie stays hidden) and
//! `App::welcome` holds its state.
//!
//! ```text
//! +--------------------------------------------------------+
//! |                                                   Skip |  top bar
//! +--------------------------------------------------------+
//! |                                                        |
//! |   page 0  Welcome      (app icon, name, "Get started") |
//! |   page 1  Permissions  (macOS: Accessibility,          |
//! |                         Windows: the system tray, ...) |
//! |   page 2  About you    (what do you do most?)          |
//! |   page 3  Open the pie (mouse, keyboard, trackpad)     |
//! |   page 4  Done         (launch at login, intelligent pie) |
//! |                                                        |
//! +--------------------------------------------------------+
//! | Back                   o o o o                   Next  |  footer
//! +--------------------------------------------------------+
//! ```
//!
//! The pick of page 2 is kept in [`Welcome::picks`]; it is written into the config only when the
//! guide ends with "Done" (see `App::finish_welcome` and [`crate::config::persona::apply`]), so Skip and Esc leave
//! the pie as it was.
//!
//! Page 3 **offers the ways to open the pie** and lets the person choose, with as little on the page as
//! possible: one big **stage** to record the keyboard shortcut ([`crate::tap`]'s keyboard trigger), and
//! under it three **circles** for the mouse, the keyboard and the
//! **trackpad hold**. A circle that is off is plain gray; one that is on takes a color. Many laptop users
//! would rather press keys than hold a finger on the trackpad, and the trackpad hold is **off by
//! default**, so on a laptop (a trackpad is found, see [`Welcome::laptop`]) the keyboard is on from the
//! start and says "Recommended for laptops"; a click on its circle turns it off. With the keyboard on the
//! guide cannot be passed until the combination is set (see [`Welcome::can_continue`]). Where the
//! system does not allow the keyboard trigger (a Wayland session: see [`key_required`]) the stage says so
//! and the keyboard cannot be turned on.
//!
//! The stage listens when it is clicked and writes what is pressed as it is pressed: the modifiers held
//! show at once as keycaps, and the key that ends the combination completes it. A small row at its foot
//! is optional and sets the combination for the pie of the app in front ([`Welcome::key_app`]). The
//! choices are kept in [`Welcome::use_keys`], [`Welcome::key`], [`Welcome::key_app`] and
//! [`Welcome::use_touch`] and are written into the config only with "Done" ([`Welcome::apply_to`]), like
//! the picks. The intelligent pie box on the last page starts from `smart.enabled`, so it shows what
//! Settings already has.
//!
//! The texts that differ between macOS, Windows and Linux are small pure functions of [`Os`], so a
//! test can check all of them without running on all.

use super::brand;
use super::theme::*;
use super::widgets::*;
use crate::about::*;
use crate::config::cfg;
use crate::config::persona::Persona;
use crate::platform::{self, Os};
use crate::tap::TAP_ACTIVE;
use crate::ui::app::App;
use crate::ui::draw::*;
use crate::ui::fonts;
use crate::ui::mascot::{self, Pose, Style};
use crate::ui::settings::state::Slot;
use crate::ui::symbols;
use eframe::egui::{self, Color32, Stroke, Vec2};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Number of pages of the welcome window.
pub const PAGES: usize = 5;

/// The page that offers the ways to open the pie (mouse, keyboard, trackpad).
pub const TRIGGER_PAGE: usize = 3;

/// Room the body leaves at its right (and the clip leaves below it) for the hard shadow of a
/// sticker on the edge, so no shadow is cut off.
const BODY_ROOM: f32 = HARD + 4.0;

/// How big the mascot behind the first page is, as a multiple of the page's shorter side.
const INTRO_MASCOT_SCALE: f32 = 1.22;
/// Where its center is, from the middle of the page, as a fraction of the page's width and height
/// (right and down). Together with [`INTRO_MASCOT_SCALE`] these are the numbers to change to move it.
const INTRO_MASCOT_SHIFT: [f32; 2] = [0.15, 0.31];

/// The largest side of the mascot of the last page (it shrinks on a small card, down to 64).
const READY_MASCOT_MAX: f32 = 128.0;

/// Height of the top bar.
const TOP_H: f32 = 72.0;
/// Height of the footer (page dots and buttons).
const FOOT_H: f32 = 84.0;
/// Space between the bands and the page, and the page's padding.
const PAD: f32 = GAP * 3.0;

/// How far the hard shadow of a sticker falls, right and down, in points (`--hard-sm` of the site).
const HARD: f32 = 4.0;

/// The candy colors of the website (`--pink`, `--sky`, `--violet`, `--orange`, `--green`): the
/// stickers, the step badges and the gesture cards take them in turn. Ink reads on every one.
const CANDY: [[u8; 3]; 5] = [
    [255, 94, 168],
    [90, 208, 255],
    [141, 107, 255],
    [255, 154, 61],
    [47, 210, 122],
];

/// The `i`-th candy color (it wraps around).
fn candy(i: usize) -> Color32 {
    let [r, g, b] = CANDY[i % CANDY.len()];
    Color32::from_rgb(r, g, b)
}

/// A sticker: `fill` inside a 2-point outline in the line color, over a hard shadow of [`HARD`]
/// points. The shadow is outside `rect`, so a caller that clips leaves [`HARD`] points free.
fn sticker(painter: &egui::Painter, rect: egui::Rect, radius: egui::CornerRadius, fill: Color32) {
    let line = pal().line;
    painter.rect_filled(rect.translate(Vec2::splat(HARD)), radius, line);
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(2.0, line),
        egui::StrokeKind::Inside,
    );
}

/// A round sticker: the same outline and hard shadow around a disc.
fn sticker_disc(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    fill: Color32,
    drop: f32,
) {
    let line = pal().line;
    painter.circle_filled(center + Vec2::splat(drop), radius, line);
    painter.circle_filled(center, radius, fill);
    painter.circle_stroke(center, radius, Stroke::new(2.0, line));
}

/// State of the open welcome window.
pub struct Welcome {
    /// Index of the page on screen, `0..PAGES`.
    pub page: usize,
    /// The "Launch at login" box of the last page.
    pub launch_at_login: bool,
    /// The "Intelligent pie" box of the last page. Off by default: learning what the person uses
    /// is theirs to switch on, and it is applied only when the guide ends with "Done".
    pub intelligent: bool,
    /// Set when the window was left with "Get started" or "Open Settings" (not with Skip or Esc):
    /// only then is the launch-at-login box applied.
    pub apply: bool,
    /// Open Settings as soon as the window has closed.
    pub open_settings_after: bool,
    /// What the person said they do most (page 2), in the order they picked it. Empty: nothing was
    /// picked and the pie stays as it is.
    pub picks: Vec<Persona>,
    /// The keyboard of page 3 is on: the pie opens with a key combination. Starts ticked
    /// when the config has a combination, or on a laptop with nothing chosen yet (see
    /// `default_use_keys`). Never true where the keyboard trigger cannot work (`key_required`).
    pub use_keys: bool,
    /// The *Trackpad* card of page 3 is ticked: a touch and hold opens the pie. Starts as
    /// `touch_trigger` is in the config, so **off for a new install**.
    pub use_touch: bool,
    /// The *Mouse* card of page 3 is ticked: the trigger button opens the pie. Starts as
    /// `mouse_trigger` is in the config (on for a new install). Written with "Done", like the rest.
    pub use_mouse: bool,
    /// A trackpad was found when the guide opened (a count that starts nothing, see
    /// `tap::touch::probe`): the keyboard card is offered first and recommended.
    pub laptop: bool,
    /// The key combination that opens the pie (page 3). Starts as the one the config already has,
    /// so opening the guide again from the tray does not ask for what is set. Written into the
    /// config only when the guide ends with "Done", and only while [`Welcome::use_keys`] is true.
    pub key: Option<crate::keys::Shortcut>,
    /// The optional second combination of page 3: it opens the pie of the app in front (see
    /// [`crate::config::Config::key_trigger_app`]). Starts as the config has it; written with
    /// "Done", like `key`.
    pub key_app: Option<crate::keys::Shortcut>,
    /// The last key pressed on page 3 had no modifier: the page says what it needs.
    pub key_hint: bool,
    /// The last combination pressed for the pie of the app is the one that opens the general pie.
    pub key_dup: bool,
    /// Page 3 has started listening once (so Esc, which cancels a recording, is not undone by
    /// listening again at once).
    pub key_armed: bool,
}

impl Welcome {
    /// A new welcome window on its first page; `launch_at_login` is the current system setting.
    pub fn new(launch_at_login: bool) -> Self {
        // one lock, read once and let go: `cfg()` is a mutex guard, and a guard taken inside the
        // struct below would live to the end of the statement, so a second `cfg()` there would wait
        // for the first one forever (the window froze)
        let (intelligent, key, key_app, touch, mouse) = {
            let c = cfg();
            (
                c.smart.enabled,
                c.key_trigger,
                c.key_trigger_app,
                c.touch_trigger,
                c.mouse_trigger,
            )
        };
        // a look at the system that starts nothing: it only counts the trackpads
        let laptop = crate::platform::probe_trackpads() > 0;
        Self {
            page: 0,
            launch_at_login,
            // what Settings says: a person who already switched the intelligent pie on finds the
            // box checked, and a fresh install finds it off
            intelligent,
            apply: false,
            open_settings_after: false,
            picks: Vec::new(),
            use_keys: default_use_keys(laptop, key.is_some(), touch, key_required()),
            use_touch: touch,
            use_mouse: mouse,
            laptop,
            key,
            key_app,
            key_hint: false,
            key_dup: false,
            key_armed: false,
        }
    }

    /// A combination was pressed on page 3. Returns whether it was kept: one without a modifier
    /// (a bare key would take typing away) or Esc is not, and the page says what it needs.
    pub fn set_key(&mut self, sc: crate::keys::Shortcut) -> bool {
        self.set_slot_key(false, sc)
    }

    /// Like [`Welcome::set_key`] for the combination of the pie of the app (`key_app`). One that
    /// the general pie already uses is not kept (the general one is required, so it wins).
    pub fn set_app_key(&mut self, sc: crate::keys::Shortcut) -> bool {
        self.set_slot_key(true, sc)
    }

    fn set_slot_key(&mut self, app: bool, sc: crate::keys::Shortcut) -> bool {
        let usable = sc.mods & crate::keys::MOD_MASK != 0 && sc.key != crate::keys::key::ESCAPE;
        self.key_hint = !usable;
        self.key_dup = false;
        if !usable {
            return false;
        }
        let same = |o: Option<crate::keys::Shortcut>| {
            o.is_some_and(|o| (o.key, o.mods) == (sc.key, sc.mods))
        };
        if app {
            if same(self.key) {
                self.key_dup = true;
                return false;
            }
            self.key_app = Some(sc);
        } else {
            if same(self.key_app) {
                self.key_app = None;
            }
            self.key = Some(sc);
        }
        true
    }

    /// Whether the guide may leave `page` forward: with *Keyboard* ticked, page 3 needs a combination
    /// (untick the card to go on without one).
    pub fn can_continue(&self, page: usize) -> bool {
        page != TRIGGER_PAGE
            || (self.any_way() && (!self.use_keys || !key_required() || self.key.is_some()))
    }

    /// Whether page 3 has at least one way to open the pie ticked. The mouse is optional now, but
    /// the pie still needs one, so the guide cannot be passed with all three off.
    pub fn any_way(&self) -> bool {
        self.use_mouse || self.use_keys || self.use_touch
    }

    /// Writes what page 3 chose into `c`. Called when the guide ends with "Done" (Skip and Esc leave
    /// the config as it was).
    ///
    /// * The trackpad hold is switched on or off as the card says.
    /// * Where the keyboard trigger works: with *Keyboard* ticked the combination (and the optional
    ///   second one) is kept or changed; unticked, both are removed. In a Wayland session the config
    ///   is not touched, because the card could not be used.
    pub fn apply_to(&self, c: &mut crate::config::Config) {
        c.touch_trigger = self.use_touch;
        c.mouse_trigger = self.use_mouse;
        if !key_required() {
            return;
        }
        if self.use_keys {
            if let Some(sc) = self.key {
                c.set_key_trigger(false, sc);
            }
            // the page started from what the config has, so this keeps, changes or removes it
            let main = c.key_trigger;
            c.key_trigger_app = self
                .key_app
                .filter(|a| main.is_none_or(|k| (k.key, k.mods) != (a.key, a.mods)));
        } else {
            c.key_trigger = None;
            c.key_trigger_app = None;
        }
    }
}

/// Whether the keyboard starts on: when the config already has a combination, or on a
/// laptop where nothing was chosen yet (no combination, no trackpad hold). Many laptop users prefer a
/// key combination to a hold on the trackpad, and the trackpad hold is off by default, so the keyboard
/// is the way offered first there. Never where the keyboard trigger cannot work (`possible` false).
pub fn default_use_keys(laptop: bool, has_key: bool, touch_on: bool, possible: bool) -> bool {
    possible && (has_key || (laptop && !touch_on))
}

/// Whether the keyboard card of page 3 can be used: it can everywhere the keyboard
/// trigger works. A Wayland session does not allow a program to read keys while another app has the
/// focus, so there the page only says so.
pub fn key_required() -> bool {
    !crate::platform::linux::wayland::active()
}

/// The names of the modifiers in `mods` in the usual order, in the words of `os`.
pub fn mod_names_in(os: Os, mods: u8) -> Vec<&'static str> {
    use crate::keys::{MOD_ALT, MOD_CMD, MOD_CTRL, MOD_SHIFT};
    let n = os.mod_names();
    [
        (MOD_CTRL, n.ctrl),
        (MOD_ALT, n.alt),
        (MOD_SHIFT, n.shift),
        (MOD_CMD, n.cmd),
    ]
    .into_iter()
    .filter(|(bit, _)| mods & bit != 0)
    .map(|(_, name)| name)
    .collect()
}

/// What a row of page 3 shows: the keys of the combination, one keycap each, or the modifiers held so
/// far followed by a gap for the key still to come.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyView {
    /// Nothing is held and nothing is set: "Press your keys".
    Waiting,
    /// Modifiers are held, the key is still to come.
    Holding(Vec<&'static str>),
    /// A combination is set.
    Set(Vec<String>),
}

/// What a row of page 3 shows now: `live` are the modifiers held at this moment (only looked at while
/// `listening`), `key` the combination that is set.
pub fn key_view(os: Os, key: Option<&crate::keys::Shortcut>, listening: bool, live: u8) -> KeyView {
    if listening && live != 0 {
        return KeyView::Holding(mod_names_in(os, live));
    }
    match key {
        Some(sc) => KeyView::Set(
            sc.label_for(os)
                .split(" + ")
                .filter(|k| !k.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        None => KeyView::Waiting,
    }
}

/// What the page of the triggers asked for this frame.
pub enum KeyAction {
    None,
    /// Tick or untick the *Mouse* card.
    ToggleMouse,
    /// Turn the keyboard on or off.
    ToggleKeys,
    /// Tick or untick the *Trackpad* card.
    ToggleTouch,
    /// Start recording the combination of this slot (or stop, when it is being recorded).
    Record(Slot),
    /// Take the combination of the pie of the app away.
    ClearApp,
}

/// What a button of the window asked for this frame.
enum Step {
    None,
    Next,
    Back,
    Finish { open_settings: bool },
}

/// Heading of the second page.
pub fn setup_title(os: Os) -> &'static str {
    match os {
        Os::Mac => "Allow CursorPie to see your mouse",
        Os::Windows => "CursorPie lives in the system tray",
        Os::Linux => "CursorPie works in X11 and Wayland sessions",
    }
}

/// The sentence under the heading of the second page: what the page is about, in one line.
pub fn setup_lead(os: Os) -> &'static str {
    match os {
        Os::Mac => "Do this once, in System Settings:",
        Os::Windows => {
            "CursorPie has no window of its own: look for its pie icon next to the clock."
        }
        Os::Linux => "X11 asks for no permission.",
    }
}

/// What to do, one short step each, under [`setup_lead`]. On macOS they are numbered.
pub fn setup_steps(os: Os) -> &'static [&'static str] {
    match os {
        Os::Mac => &[
            "Open Privacy & Security > Accessibility.",
            "Switch CursorPie on, or press + and add it from Applications.",
            "If macOS asks for Input Monitoring, allow that too.",
        ],
        Os::Windows => &[
            "Click the ^ arrow next to the clock if you do not see the icon.",
            "Right-click the icon for Settings, Pause and Quit.",
            "Windows asks for no permission. Programs that run as administrator only react if \
             CursorPie runs as administrator too.",
        ],
        Os::Linux => &[
            "CursorPie has no tray icon on Linux yet: hold the trigger in the center of the pie \
             to open Settings.",
            "Quit from the bottom of Settings.",
            "A Wayland session works too (Plasma 6.8 has no other): it needs the udev rule in \
             packaging/linux/.",
        ],
    }
}

/// The sentence under the heading of the second page in a Wayland session, where (unlike X11) one
/// permission is needed.
pub fn wayland_setup_lead() -> &'static str {
    "A Wayland session needs one permission, once:"
}

/// What to do in a Wayland session, one short step each. The first two are the install of the
/// udev rule (`wayland::UDEV_RULE_FILE`); they are what the status on this page waits for.
pub fn wayland_setup_steps() -> &'static [&'static str] {
    &[
        "Copy 70-cursorpie.rules (in the package, or in packaging/linux/) to /etc/udev/rules.d/.",
        "Run `sudo udevadm control --reload && sudo udevadm trigger`, then log out and in.",
        "No tray icon on Linux yet: hold the trigger in the center of the pie to open Settings.",
    ]
}

/// Small print under the status in a Wayland session while the permission is missing.
pub fn wayland_setup_note() -> &'static str {
    "Until then CursorPie does not touch your mouse. This page notices the change by itself."
}

/// Whether this is a Linux build running in a Wayland session (the second page then shows the
/// permission step and its live status).
fn wayland_session() -> bool {
    platform::OS == Os::Linux
        && crate::platform::linux::session::Session::current().server
            == crate::platform::linux::session::DisplayServer::Wayland
}

/// A line of small print for the right column of the second page, shown while the permission is
/// still missing. Empty where nothing needs saying.
pub fn setup_note(os: Os) -> &'static str {
    match os {
        Os::Mac => {
            "macOS only lets an app watch the mouse after you allow it. This page notices the change \
             by itself."
        }
        Os::Windows | Os::Linux => "",
    }
}

/// Width of the page dots: the current one is a pill of [`DOT_WIDE`], the others discs of [`DOT`],
/// [`DOT_GAP`] apart. It is constant, so the dots stay centered while they animate.
const DOT: f32 = 10.0;
const DOT_WIDE: f32 = 26.0;
const DOT_GAP: f32 = 8.0;

impl App {
    /// Draws the welcome window: animation, top bar, current page, footer.
    pub fn welcome_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        // the window is still becoming the card: an empty frame, the animation waits
        if self.window_settling(&ctx) {
            return;
        }

        // open / close animation (the same as Settings)
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let target = if self.closing.is_some() { 0.0 } else { 1.0 };
        if smooth_approach(&mut self.settings_anim, target, dt, 14.0) {
            ctx.request_repaint();
        }
        if self.closing.is_some() && self.settings_anim <= 0.02 {
            self.finish_welcome(&ctx);
            return;
        }
        // keep the permission status fresh while the window is open
        ctx.request_repaint_after(Duration::from_millis(1000));

        let Some(page) = self.welcome.as_ref().map(|w| w.page) else {
            return;
        };

        // the trigger page listens while it is on screen with *Keyboard* ticked, once (see
        // `Welcome::key_armed`), and stops listening when the person leaves it or unticks the card
        let key_slot = Slot::KeyPie;
        let rec_slot: Option<Slot> = self
            .ed
            .recording
            .as_ref()
            .map(|r| r.slot)
            .filter(|s| matches!(s, Slot::KeyPie | Slot::KeyPieApp));
        let listening = rec_slot.is_some();
        let want_keys = page == TRIGGER_PAGE
            && key_required()
            && self.welcome.as_ref().is_some_and(|w| w.use_keys);
        if want_keys {
            if let Some(w) = self.welcome.as_mut()
                && !w.key_armed
                && w.key.is_none()
                && !listening
                && self.closing.is_none()
            {
                w.key_armed = true;
                self.ed.toggle_key_trigger_rec(key_slot);
            }
        } else if listening {
            self.ed.stop_recording();
        }
        if !listening {
            self.ed.key_rec.reset();
        }
        // Windows and Wayland: the window's own keys carry the combination (see `wayland_keys`),
        // and they are taken away from the widgets, so Enter and Esc do not also act as buttons
        if listening
            && super::wayland_keys::applies()
            && let Some(msg) = super::wayland_keys::capture(&ctx, &mut self.ed.key_rec)
        {
            crate::tap::RECORDING.store(false, Ordering::SeqCst);
            self.ed.key_rec.reset();
            let _ = self.tx.send(msg);
            ctx.request_repaint();
        }

        // Esc closes the guide, unless it is cancelling a recording of page 3
        if self.closing.is_none() && !listening && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.closing = Some(false);
        }

        let t = self.settings_anim.clamp(0.0, 1.0);
        let slide = (1.0 - t) * (1.0 - t) * 26.0;
        let accent = rgb(cfg().accent);
        style_settings(ui, accent);
        ui.set_opacity(t);

        let full = ui.max_rect();
        let card_rect = snap_rect(
            egui::Rect::from_center_size(full.center(), self.card_size)
                .translate(Vec2::new(0.0, slide)),
            ctx.pixels_per_point(),
        );
        let top = egui::Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), TOP_H));
        let foot = egui::Rect::from_min_max(
            egui::pos2(card_rect.min.x, card_rect.max.y - FOOT_H),
            card_rect.max,
        );
        let body = egui::Rect::from_min_max(
            egui::pos2(card_rect.min.x + PAD, top.max.y + GAP),
            egui::pos2(card_rect.max.x - PAD - BODY_ROOM, foot.min.y - GAP / 2.0),
        );

        let painter = ui.painter().clone();
        painter.add(window_shadow().as_shape(card_rect, card_radius()));
        painter.rect_filled(card_rect, card_radius(), pal().bg);
        window_outline(&painter, card_rect, accent);

        // dragging the empty part of the top bar moves the window
        let drag = ui.interact(
            top,
            egui::Id::new("welcome_drag"),
            egui::Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let mut step = Step::None;

        // ---------------------------------------------------------------- top bar
        // the first page has the logo in its middle, so the bar carries no second one there
        if page > 0 {
            draw_wordmark(&painter, top.min.x + PAD, top.center().y, 28.0);
        }

        // ---------------------------------------------------------------- page
        // each page fades in and rises a few points when it appears
        let enter = page_enter(&ctx, page);
        let rise = (1.0 - enter) * 16.0;
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(body.translate(Vec2::new(0.0, rise))),
            |ui| {
                ui.set_opacity(t * enter);
                // the clip leaves room right and below for the hard shadow of the stickers
                let clip = egui::Rect::from_min_max(body.min, body.max + Vec2::splat(BODY_ROOM));
                ui.set_clip_rect(ui.clip_rect().intersect(clip));
                match page {
                    0 => {
                        if intro_page(ui) {
                            step = Step::Next;
                        }
                    }
                    1 => setup_page(ui, accent, platform::OS),
                    2 => {
                        if let Some(w) = self.welcome.as_mut() {
                            persona_page(ui, w, accent);
                        }
                    }
                    TRIGGER_PAGE => {
                        if let Some(w) = self.welcome.as_mut() {
                            let m = ctx.input(|i| i.modifiers);
                            let mut live = self.ed.key_rec.held_bits();
                            for (down, bit) in [
                                (m.ctrl, crate::keys::MOD_CTRL),
                                (m.alt, crate::keys::MOD_ALT),
                                (m.shift, crate::keys::MOD_SHIFT),
                                (m.mac_cmd, crate::keys::MOD_CMD),
                            ] {
                                if down {
                                    live |= bit;
                                }
                            }
                            match trigger_page(ui, w, accent, platform::OS, rec_slot, live) {
                                KeyAction::None => {}
                                KeyAction::ToggleKeys => {
                                    w.use_keys = !w.use_keys;
                                    w.key_hint = false;
                                    w.key_dup = false;
                                    // ticked again with nothing set: listen again
                                    w.key_armed = false;
                                    if !w.use_keys {
                                        self.ed.stop_recording();
                                    }
                                }
                                KeyAction::ToggleMouse => w.use_mouse = !w.use_mouse,
                                KeyAction::ToggleTouch => w.use_touch = !w.use_touch,
                                KeyAction::Record(slot) => {
                                    w.key_hint = false;
                                    w.key_dup = false;
                                    self.ed.toggle_key_trigger_rec(slot);
                                }
                                KeyAction::ClearApp => {
                                    self.ed.stop_recording();
                                    w.key_hint = false;
                                    w.key_dup = false;
                                    w.key_app = None;
                                }
                            }
                        }
                    }
                    _ => {
                        if let Some(w) = self.welcome.as_mut() {
                            ready_page(ui, w, accent, platform::OS);
                        }
                    }
                }
            },
        );

        // ---------------------------------------------------------------- footer
        // page dots, outlined like the buttons: the current one stretches into a pill filled with
        // the accent. They sit in the middle of the footer; Back and Next hold its two sides.
        let dots_w = DOT_WIDE + (PAGES as f32 - 1.0) * (DOT + DOT_GAP);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_center_size(
                    foot.center(),
                    Vec2::new(dots_w + 2.0, DOT + 4.0),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = DOT_GAP;
                for i in 0..PAGES {
                    let wide = ctx.animate_value_with_time(
                        egui::Id::new(("welcome_dot", i)),
                        if i == page { DOT_WIDE } else { DOT },
                        0.22,
                    );
                    // the others give up what the current one has grown by
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(wide, DOT), egui::Sense::hover());
                    let color = if i == page { accent } else { pal().card };
                    ui.painter().rect_filled(rect, PILL, color);
                    ui.painter().rect_stroke(
                        rect,
                        PILL,
                        Stroke::new(2.0, pal().line),
                        egui::StrokeKind::Inside,
                    );
                }
            },
        );
        // the first page has its own "Get started" in the middle of the page
        if page > 0 {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(foot.shrink2(Vec2::new(PAD, 0.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    if button(ui, Look::Soft, None, "Back").clicked() {
                        step = Step::Back;
                    }
                },
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(foot.shrink2(Vec2::new(PAD, 0.0)))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| {
                    if page + 1 < PAGES {
                        // with *Keyboard* ticked, page 3 cannot be passed without a combination
                        let ok = self.welcome.as_ref().is_none_or(|w| w.can_continue(page));
                        ui.add_enabled_ui(ok, |ui| {
                            if button(
                                ui,
                                Look::Primary(accent),
                                Some(symbols::CARET_RIGHT),
                                "Next",
                            )
                            .clicked()
                            {
                                step = Step::Next;
                            }
                        });
                    } else if button(ui, Look::Primary(accent), Some(symbols::CHECK), "Done")
                        .clicked()
                    {
                        step = Step::Finish {
                            open_settings: false,
                        };
                    }
                },
            );
        }

        // Enter goes forward, like the primary button
        if matches!(step, Step::None)
            && self.closing.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            step = if page + 1 < PAGES {
                Step::Next
            } else {
                Step::Finish {
                    open_settings: false,
                }
            };
        }

        if let Some(w) = self.welcome.as_mut() {
            match step {
                Step::None => {}
                Step::Next if w.can_continue(w.page) => w.page = (w.page + 1).min(PAGES - 1),
                Step::Next => {}
                Step::Back => w.page = w.page.saturating_sub(1),
                Step::Finish { open_settings } => {
                    w.apply = true;
                    w.open_settings_after = open_settings;
                    self.closing = Some(false);
                }
            }
        }
    }
}

/// Eased 0..1 progress of the entrance of `page`, restarted every time the page changes.
fn page_enter(ctx: &egui::Context, page: usize) -> f32 {
    const DURATION: f64 = 0.45;
    let now = ctx.input(|i| i.time);
    let id = egui::Id::new("welcome_page_enter");
    let since = ctx.data_mut(|d| {
        let (shown, start) = d.get_temp_mut_or_insert_with(id, || (page, now));
        if *shown != page {
            *shown = page;
            *start = now;
        }
        now - *start
    });
    let p = (since / DURATION).clamp(0.0, 1.0) as f32;
    if p < 1.0 {
        ctx.request_repaint();
    }
    1.0 - (1.0 - p).powi(3) // ease out
}

/// A big heading with a line of secondary text under it.
fn heading(ui: &mut egui::Ui, title: &str) {
    ui.label(fonts::title(title, 28.0, pal().text));
    ui.add_space(GAP);
}

/// Remembers how far content reached below its card: the test of the pages reads it.
fn note_overflow(ctx: &egui::Context, over: f32) {
    ctx.data_mut(|d| {
        let id = egui::Id::new("welcome_card_overflow");
        let worst: f32 = d.get_temp(id).unwrap_or(0.0);
        d.insert_temp(id, worst.max(over));
    });
}

/// The icon of a persona card.
fn persona_icon(persona: Persona) -> char {
    match persona {
        Persona::Everyday => symbols::SPARKLE,
        Persona::Student => symbols::BOOK_OPEN,
        Persona::Developer => symbols::CODE,
        Persona::Designer => symbols::PAINT_BRUSH,
        Persona::Writer => symbols::NOTE_PENCIL,
        Persona::Creator => symbols::VIDEO_CAMERA,
    }
}

/// Adds `persona` to the picks, or takes it out when it is already there.
fn toggle_persona(picks: &mut Vec<Persona>, persona: Persona) {
    if let Some(at) = picks.iter().position(|p| *p == persona) {
        picks.remove(at);
    } else {
        picks.push(persona);
    }
}

/// Page 0: the app icon in the middle of the page (the rounded square of the real application),
/// its name, one line about it and "Get started". Behind them, the mascot waves as a faint
/// watermark. Nothing else. Returns true when "Get started" was clicked.
fn intro_page(ui: &mut egui::Ui) -> bool {
    const ICON: f32 = 108.0; // side of the app icon
    const CTA_H: f32 = 44.0;
    let ctx = ui.ctx().clone();
    let accent = rgb(cfg().accent);
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter().with_clip_rect(area.expand(BODY_ROOM));

    // Decorative mascot background: the welcome pose, bigger than the page, a little right of and
    // below the middle, fading out toward the edges of the page. Everything is a fraction of the
    // page (not a number of points), so it keeps its place in the small card too.
    let side = (area.width().min(area.height()) * INTRO_MASCOT_SCALE).max(1.0);
    let center = area.center()
        + Vec2::new(
            area.width() * INTRO_MASCOT_SHIFT[0],
            area.height() * INTRO_MASCOT_SHIFT[1],
        );
    mascot::paint_faded(
        &painter,
        Pose::Welcome,
        egui::Rect::from_center_size(center, Vec2::splat(side)),
        area.shrink(0.2),
        0.18,
        Style::Watermark,
    );

    let name = painter.layout_no_wrap(
        APP_NAME.to_owned(),
        egui::FontId::new(44.0, fonts::brand()),
        pal().text,
    );
    let tagline = painter.layout(
        TAGLINE.to_owned(),
        egui::FontId::proportional(14.0),
        pal().muted,
        (area.width() - 2.0 * PAD).clamp(160.0, 420.0),
    );
    // the block: icon, name, line, button, with real gaps, centered in the page
    let gaps = [26.0, 8.0, 30.0];
    let block = ICON + gaps[0] + name.size().y + gaps[1] + tagline.size().y + gaps[2] + CTA_H;
    let mut y = (area.center().y - block / 2.0).round().max(area.min.y);
    let cx = area.center().x;

    // the icon, on a soft shadow
    let icon = egui::Rect::from_center_size(egui::pos2(cx, y + ICON / 2.0), Vec2::splat(ICON));
    let radius = egui::CornerRadius::same((ICON * 0.225) as u8);
    painter.rect_filled(
        icon.translate(Vec2::new(0.0, 6.0)).expand(1.0),
        radius,
        Color32::from_black_alpha(46),
    );
    if !brand::paint_app_icon(&painter, icon) {
        // the picture is part of the program, but if it cannot be read a rounded square in the
        // accent with the mark stands in
        painter.rect_filled(icon, radius, accent);
        brand::paint(
            &painter,
            brand::Art::Mark,
            icon.shrink(ICON * 0.2),
            on_accent(accent),
        );
    }
    y += ICON + gaps[0];

    // the name (the brand font sits a little to the right of its box, so pull it back)
    let name_h = name.size().y;
    painter.galley(
        egui::pos2(cx - name.size().x / 2.0 - 2.0, y).round(),
        name,
        Color32::PLACEHOLDER,
    );
    y += name_h + gaps[1];

    let tagline_h = tagline.size().y;
    painter.galley(
        egui::pos2(cx - tagline.size().x / 2.0, y).round(),
        tagline,
        Color32::PLACEHOLDER,
    );
    y += tagline_h + gaps[2];

    let mut start = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(area.min.x, y.round()),
                Vec2::new(area.width(), CTA_H),
            ))
            .layout(egui::Layout::top_down(egui::Align::Center)),
        |ui| {
            start = button(
                ui,
                Look::Primary(accent),
                Some(symbols::CARET_RIGHT),
                "Get started",
            )
            .clicked();
        },
    );
    note_overflow(&ctx, (y + CTA_H - area.max.y).max(0.0));
    start
}

/// Page 2: "What do you do most?", six cards to pick from (one or several). The pick shapes the
/// pie of the next page and is written to the config when the guide ends with "Get started".
fn persona_page(ui: &mut egui::Ui, w: &mut Welcome, accent: Color32) {
    const GAP_X: f32 = 24.0;
    const GAP_Y: f32 = 22.0;
    let ctx = ui.ctx().clone();
    heading(ui, "What do you do most?");
    muted(
        ui,
        "We shape your first pie around it. Pick one or several.",
    );
    ui.add_space(GAP + 8.0);

    // below the cards: their shadow, the gap, the hint row and the spacing between them
    let below = HARD + 14.0 + 18.0 + 2.0 * ui.spacing().item_spacing.y + 8.0;
    let card_h = ((ui.available_height() - GAP_Y - below) / 2.0).clamp(88.0, 150.0);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), card_h * 2.0 + GAP_Y),
        egui::Sense::hover(),
    );
    let width = ((area.width() - 2.0 * GAP_X) / 3.0).floor();
    let painter = ui.painter().clone();
    for (i, persona) in Persona::ALL.into_iter().enumerate() {
        let (row, col) = (i / 3, i % 3);
        let full = egui::Rect::from_min_size(
            egui::pos2(
                area.min.x + col as f32 * (width + GAP_X),
                area.min.y + row as f32 * (card_h + GAP_Y),
            ),
            Vec2::new(width, card_h),
        );
        let resp = ui
            .interact(
                full,
                egui::Id::new(("welcome_persona", i)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let picked = w.picks.contains(&persona);
        let on = ctx.animate_bool_with_time(egui::Id::new(("welcome_persona_on", i)), picked, 0.2);
        let hover = ctx.animate_bool_with_time(
            egui::Id::new(("welcome_persona_hover", i)),
            resp.hovered(),
            0.15,
        );
        let r = egui::Rect::from_min_max(full.min, full.max - Vec2::splat(HARD))
            .translate(Vec2::new(0.0, -2.0 * hover));
        let tone = candy(i);
        sticker(
            &painter,
            r,
            panel_r(),
            pal().card.lerp_to_gamma(tone, 0.34 * on),
        );
        let blurb = painter.layout(
            persona.blurb().to_owned(),
            egui::FontId::proportional(13.0),
            pal().muted,
            r.width() - 36.0,
        );
        let block = 40.0 + 6.0 + blurb.size().y;
        let top = r.min.y + ((r.height() - block) / 2.0).max(4.0);
        let c = egui::pos2(r.min.x + 18.0 + 20.0, top + 20.0);
        sticker_disc(&painter, c, 20.0, tone, 2.0);
        fonts::paint_icon(
            &painter,
            c,
            persona_icon(persona),
            22.0,
            on_accent(tone),
            true,
        );
        painter.text(
            egui::pos2(c.x + 20.0 + 12.0, c.y),
            egui::Align2::LEFT_CENTER,
            persona.title(),
            egui::FontId::new(15.0, fonts::semibold()),
            pal().text,
        );
        let check = egui::pos2(r.max.x - 24.0, c.y);
        sticker_disc(
            &painter,
            check,
            10.0,
            if picked { accent } else { pal().card },
            1.5,
        );
        if on > 0.5 {
            fonts::paint_icon(
                &painter,
                check,
                symbols::CHECK,
                12.0,
                on_accent(accent),
                true,
            );
        }
        let text_top = top + 40.0 + 6.0;
        let bh = blurb.size().y;
        painter.galley(
            egui::pos2(r.min.x + 18.0, text_top).round(),
            blurb,
            Color32::PLACEHOLDER,
        );
        note_overflow(&ctx, (text_top + bh - (r.max.y - 8.0)).max(0.0));
        if resp.clicked() {
            toggle_persona(&mut w.picks, persona);
        }
    }

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        muted(ui, "Not sure? Skip ahead and you get the standard pie.");
        if !w.picks.is_empty() {
            ui.add_space(8.0);
            badge(ui, &format!("{} selected", w.picks.len()), pal().text);
        }
    });
}

/// Height and font size of a keycap of page 3.
const CAP_H: f32 = 36.0;
const CAP_FONT: f32 = 16.0;

/// A keycap of page 3: a small sticker with the name of the key in it. `ghost` draws the gap
/// where the key that is still to come will be. `k` scales the whole cap (1.0 is [`CAP_H`] high).
/// Returns the width used.
fn keycap(
    painter: &egui::Painter,
    at: egui::Pos2,
    text: &str,
    tone: Color32,
    ghost: bool,
    k: f32,
) -> f32 {
    let h = CAP_H * k;
    let font = CAP_FONT * k;
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        egui::FontId::new(font, fonts::semibold()),
        pal().text,
    );
    let w = (galley.size().x + 28.0 * k).max(h);
    let rect = egui::Rect::from_min_size(at, Vec2::new(w, h));
    let radius = egui::CornerRadius::same((12.0 * k) as u8);
    if ghost {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, pal().muted.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::new(font, fonts::semibold()),
            pal().muted,
        );
    } else {
        sticker(painter, rect, radius, tone);
        painter.galley(
            egui::pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0,
            )
            .round(),
            galley,
            Color32::PLACEHOLDER,
        );
    }
    w
}

/// The line of small print under page 3 while *Trackpad* is ticked: what the hold needs on `os`.
pub fn touch_note(os: Os) -> &'static str {
    match os {
        Os::Mac => "Touch and hold the trackpad, flick toward a slice, lift to run it.",
        Os::Windows => {
            "Needs a precision touchpad. Touch and hold, flick toward a slice, lift to run it."
        }
        Os::Linux => {
            "Needs your user in the input group (X11) or the udev rule (Wayland). See Settings > Behavior > Trackpad."
        }
    }
}

/// The height of the body from which page 3 uses its roomy layout (the smaller one fits the
/// smallest card).
const ROOMY_NEED: f32 = 440.0;

/// Page 3: how the pie is opened. Minimal: one big stage and three circles.
///
/// The **stage** is the keyboard shortcut. With *Keyboard* on it is a wide, calm panel where the keys
/// are recorded: click it, press the keys, and they appear as big keycaps (the modifiers show as they
/// are held, the key that ends the combination completes it). A quiet strip at its foot adds an
/// optional second combination for the app in front. With *Keyboard* off it is a gray, flat
/// placeholder that says so.
///
/// Under the stage, **three circles** stand for the ways to open the pie: the mouse,
/// the keyboard and the trackpad. A circle is **gray** while its way is off and takes its color
/// when it is on; a click switches it. On a laptop the keyboard says "Recommended for laptops",
/// because a key combination is what most laptop users prefer to a hold on the trackpad. One line
/// of small print under the circles says what is happening or what the trackpad needs.
fn trigger_page(
    ui: &mut egui::Ui,
    w: &mut Welcome,
    accent: Color32,
    os: Os,
    rec: Option<Slot>,
    live: u8,
) -> KeyAction {
    let ctx = ui.ctx().clone();
    let keys_ok = key_required();
    let showing = w.use_keys && keys_ok;
    let roomy = ui.available_height() >= ROOMY_NEED;
    // (stage height, space between the parts, scale of the big keycaps, circle diameter, footer of the stage)
    let (stage_h, gap, k, dia, foot_h) = if roomy {
        (186.0, 26.0, 1.3_f32, 60.0, 46.0)
    } else {
        (128.0, 16.0, 1.0, 52.0, 40.0)
    };
    let mut action = KeyAction::None;
    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        heading(ui, "How do you want to open the pie?");
        muted(ui, "Choose a way below. You can change it any time in Settings.");
        ui.add_space(gap);
        ui.spacing_mut().item_spacing.y = 0.0;
        let painter = ui.painter().clone();

        // ------------------------------------------------------------ the stage
        let (area, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), stage_h + HARD),
            egui::Sense::hover(),
        );
        let stage = egui::Rect::from_center_size(
            egui::pos2(area.center().x - HARD / 2.0, area.min.y + stage_h / 2.0),
            Vec2::new((area.width() - HARD).min(640.0), stage_h),
        );
        if showing {
            let main = egui::Rect::from_min_max(stage.min, egui::pos2(stage.max.x, stage.max.y - foot_h));
            let foot = egui::Rect::from_min_max(egui::pos2(stage.min.x, stage.max.y - foot_h), stage.max);
            let main_resp = ui
                .interact(main, egui::Id::new("welcome_stage_main"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let foot_resp = ui
                .interact(foot, egui::Id::new("welcome_stage_foot"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let rec_main = rec == Some(Slot::KeyPie);
            let rec_app = rec == Some(Slot::KeyPieApp);
            let on_main =
                ctx.animate_bool_with_time(egui::Id::new("welcome_stage_on"), rec_main, 0.15);
            let on_app =
                ctx.animate_bool_with_time(egui::Id::new("welcome_stage_app_on"), rec_app, 0.15);
            let hot = ctx.animate_bool_with_time(
                egui::Id::new("welcome_stage_hot"),
                main_resp.hovered() && !rec_main,
                0.12,
            );
            sticker(
                &painter,
                stage,
                panel_r(),
                pal().card.lerp_to_gamma(accent, 0.10 * on_main.max(on_app)),
            );
            // the edge says where the keys will go: accent while recording, soft on hover
            let edge = on_main.max(0.5 * hot);
            if edge > 0.01 {
                painter.rect_stroke(
                    main.shrink(0.0),
                    panel_r(),
                    Stroke::new(3.0, pal().line.lerp_to_gamma(accent, edge)),
                    egui::StrokeKind::Inside,
                );
            }

            // --- the general combination, big, in the middle of the main part
            let view = if rec_main && live == 0 {
                KeyView::Waiting
            } else {
                key_view(os, w.key.as_ref(), rec_main, if rec_main { live } else { 0 })
            };
            let mid = main.center();
            match &view {
                KeyView::Waiting => {
                    let (text, ink) = if rec_main {
                        ("Press your keys", pal().text)
                    } else {
                        ("Click here, then press your keys", pal().muted)
                    };
                    painter.text(
                        egui::pos2(mid.x, mid.y - 6.0),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::new(18.0 * k.sqrt(), fonts::semibold()),
                        ink,
                    );
                    painter.text(
                        egui::pos2(mid.x, mid.y + 18.0 * k.sqrt()),
                        egui::Align2::CENTER_CENTER,
                        if rec_main {
                            "Esc cancels"
                        } else {
                            "For example Ctrl + Space"
                        },
                        egui::FontId::proportional(12.5),
                        pal().muted,
                    );
                    if rec_main {
                        // a quiet pulse says the stage is listening
                        let t = ctx.input(|i| i.time) as f32;
                        let a = 0.5 + 0.5 * (t * 3.0).sin();
                        painter.circle_filled(
                            egui::pos2(mid.x, mid.y - 34.0 * k.sqrt()),
                            4.0,
                            accent.gamma_multiply(0.35 + 0.65 * a),
                        );
                        ctx.request_repaint();
                    }
                }
                KeyView::Holding(mods) => {
                    let names: Vec<(&str, bool)> = mods
                        .iter()
                        .map(|m| (*m, false))
                        .chain(std::iter::once(("key", true)))
                        .collect();
                    let r = egui::Rect::from_center_size(mid, Vec2::new(main.width(), CAP_H * k));
                    paint_caps(&painter, r, &names, candy(3), k);
                    ctx.request_repaint();
                }
                KeyView::Set(keys) => {
                    let names: Vec<(&str, bool)> =
                        keys.iter().map(|c| (c.as_str(), false)).collect();
                    let r = egui::Rect::from_center_size(
                        egui::pos2(mid.x, mid.y - 8.0),
                        Vec2::new(main.width(), CAP_H * k),
                    );
                    paint_caps(&painter, r, &names, candy(4), k);
                    painter.text(
                        egui::pos2(mid.x, r.max.y + 18.0),
                        egui::Align2::CENTER_CENTER,
                        "Click to change",
                        egui::FontId::proportional(12.5),
                        pal().muted,
                    );
                }
            }

            // --- the strip at the foot: the optional combination of the app in front
            painter.line_segment(
                [
                    egui::pos2(foot.min.x + 22.0, foot.min.y),
                    egui::pos2(foot.max.x - 22.0, foot.min.y),
                ],
                Stroke::new(1.0, pal().divider),
            );
            if on_app > 0.01 {
                painter.rect_stroke(
                    foot.shrink2(Vec2::new(0.0, 0.0)),
                    panel_r(),
                    Stroke::new(3.0, accent.gamma_multiply(on_app)),
                    egui::StrokeKind::Inside,
                );
            }
            let mut cleared = false;
            let app_view = if rec_app && live == 0 {
                KeyView::Waiting
            } else {
                key_view(
                    os,
                    w.key_app.as_ref(),
                    rec_app,
                    if rec_app { live } else { 0 },
                )
            };
            let cy = foot.center().y;
            match (&app_view, w.key_app.is_some() || rec_app) {
                (_, false) | (KeyView::Waiting, _) => {
                    let (text, ink) = if rec_app {
                        ("Press the keys for the app in front", pal().text)
                    } else {
                        (
                            "+  Add a shortcut for the app in front (optional)",
                            if foot_resp.hovered() {
                                pal().text
                            } else {
                                pal().muted
                            },
                        )
                    };
                    painter.text(
                        egui::pos2(foot.center().x, cy),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(13.5),
                        ink,
                    );
                }
                (view, true) => {
                    painter.text(
                        egui::pos2(foot.min.x + 20.0, cy),
                        egui::Align2::LEFT_CENTER,
                        "App in front",
                        egui::FontId::proportional(13.5),
                        pal().muted,
                    );
                    let names: Vec<(&str, bool)> = match view {
                        KeyView::Holding(mods) => mods
                            .iter()
                            .map(|m| (*m, false))
                            .chain(std::iter::once(("key", true)))
                            .collect(),
                        KeyView::Set(keys) => keys.iter().map(|c| (c.as_str(), false)).collect(),
                        KeyView::Waiting => Vec::new(),
                    };
                    let right = foot.max.x - 20.0 - if rec_app { 0.0 } else { 30.0 };
                    let kk = 0.72;
                    let width = caps_width(&painter, &names, kk);
                    let r = egui::Rect::from_center_size(
                        egui::pos2(right - width / 2.0, cy),
                        Vec2::new(width, CAP_H * kk),
                    );
                    paint_caps(&painter, r, &names, candy(1), kk);
                    if !rec_app {
                        let xr = egui::Rect::from_center_size(
                            egui::pos2(foot.max.x - 20.0 - 10.0, cy),
                            Vec2::splat(28.0),
                        );
                        let xresp = ui
                            .interact(xr, egui::Id::new("welcome_key_clear"), egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Remove");
                        let c = if xresp.hovered() {
                            pal().text
                        } else {
                            pal().muted
                        };
                        fonts::paint_icon(&painter, xr.center(), symbols::X_CIRCLE, 18.0, c, false);
                        if xresp.clicked() {
                            cleared = true;
                            action = KeyAction::ClearApp;
                        }
                    }
                    if rec_app {
                        ctx.request_repaint();
                    }
                }
            }
            if main_resp.clicked() {
                action = KeyAction::Record(Slot::KeyPie);
            } else if foot_resp.clicked() && !cleared {
                action = KeyAction::Record(Slot::KeyPieApp);
            }
        } else {
            // a flat gray placeholder: nothing to record
            let resp = ui
                .interact(stage, egui::Id::new("welcome_stage_off"), egui::Sense::click())
                .on_hover_cursor(if keys_ok {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Default
                });
            painter.rect_filled(stage, panel_r(), pal().input);
            painter.rect_stroke(
                stage,
                panel_r(),
                Stroke::new(1.5, pal().border),
                egui::StrokeKind::Inside,
            );
            let (title, sub) = if keys_ok {
                (
                    "Keyboard shortcut is off",
                    "Turn on Keyboard below to open the pie with a key combination.",
                )
            } else {
                (
                    "Not available in a Wayland session",
                    "The desktop does not let a program read keys. The mouse and the trackpad still work.",
                )
            };
            painter.text(
                egui::pos2(stage.center().x, stage.center().y - 10.0),
                egui::Align2::CENTER_CENTER,
                title,
                egui::FontId::new(16.0, fonts::semibold()),
                pal().muted,
            );
            painter.text(
                egui::pos2(stage.center().x, stage.center().y + 14.0),
                egui::Align2::CENTER_CENTER,
                sub,
                egui::FontId::proportional(13.0),
                pal().muted.gamma_multiply(0.85),
            );
            if keys_ok && resp.clicked() {
                action = KeyAction::ToggleKeys;
            }
        }
        ui.add_space(gap);

        // ------------------------------------------------------------ the three circles
        let label_h = 18.0 + 14.0;
        let (row, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), dia + 10.0 + label_h),
            egui::Sense::hover(),
        );
        let step = if roomy { 168.0 } else { 150.0 };
        // (icon, title, tone, on, can be clicked, small print)
        let circles = [
            (
                symbols::MOUSE_SIMPLE,
                "Mouse",
                candy(1),
                w.use_mouse,
                true,
                "",
            ),
            (
                symbols::KEYBOARD,
                "Keyboard",
                candy(4),
                showing,
                keys_ok,
                if !keys_ok {
                    "Unavailable"
                } else if w.laptop {
                    "Recommended for laptops"
                } else {
                    ""
                },
            ),
            (
                symbols::LAPTOP,
                "Trackpad",
                candy(2),
                w.use_touch,
                true,
                if w.laptop { "" } else { "No trackpad found" },
            ),
        ];
        for (i, (icon, title, tone, ticked, clickable, small)) in circles.into_iter().enumerate() {
            let cx = row.center().x + (i as f32 - 1.0) * step;
            let hit = egui::Rect::from_min_size(
                egui::pos2(cx - step / 2.0 + 6.0, row.min.y),
                Vec2::new(step - 12.0, row.height()),
            );
            let resp = ui.interact(
                hit,
                egui::Id::new(("welcome_trigger", i)),
                if clickable {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            let resp = if clickable {
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                resp.on_hover_text("Not available in this session")
            };
            let on = ctx.animate_bool_with_time(egui::Id::new(("welcome_trigger_on", i)), ticked, 0.2);
            let hover = ctx.animate_bool_with_time(
                egui::Id::new(("welcome_trigger_hover", i)),
                clickable && resp.hovered(),
                0.15,
            );
            let c = egui::pos2(cx, row.min.y + dia / 2.0 - 2.0 * hover);
            let r = dia / 2.0 + 2.0 * hover;
            // gray while off, the color of the way while on
            let usable = clickable;
            let fill = pal().idle.lerp_to_gamma(tone, on);
            let ink = pal().muted.lerp_to_gamma(on_accent(tone), on);
            if on > 0.01 {
                // the hard shadow of a sticker, only on what is on
                painter.circle_filled(
                    c + Vec2::splat(HARD * on),
                    r,
                    pal().line.gamma_multiply(on),
                );
            }
            painter.circle_filled(c, r, fill);
            painter.circle_stroke(
                c,
                r - 0.75,
                Stroke::new(
                    1.0 + 1.5 * on,
                    pal().border.lerp_to_gamma(pal().line, on),
                ),
            );
            fonts::paint_icon(
                &painter,
                c,
                icon,
                dia * 0.40,
                if usable { ink } else { pal().muted.gamma_multiply(0.6) },
                true,
            );
            painter.text(
                egui::pos2(cx, row.min.y + dia + 10.0 + 8.0),
                egui::Align2::CENTER_CENTER,
                title,
                egui::FontId::new(14.0, fonts::semibold()),
                pal().muted.lerp_to_gamma(pal().text, on),
            );
            if !small.is_empty() {
                painter.text(
                    egui::pos2(cx, row.min.y + dia + 10.0 + 26.0),
                    egui::Align2::CENTER_CENTER,
                    small,
                    egui::FontId::proportional(11.5),
                    if small.starts_with("Rec") {
                        pal().text.gamma_multiply(0.8)
                    } else {
                        pal().muted
                    },
                );
            }
            if clickable && resp.clicked() {
                action = match i {
                    0 => KeyAction::ToggleMouse,
                    1 => KeyAction::ToggleKeys,
                    _ => KeyAction::ToggleTouch,
                };
            }
        }

        // ------------------------------------------------------------ one line of small print
        let msg = if !w.any_way() {
            Some("Choose at least one way to open the pie.")
        } else if rec.is_some() {
            Some("Press the keys you want. Esc cancels.")
        } else if w.key_dup {
            Some("That one already opens your general pie.")
        } else if w.key_hint {
            Some("Add Ctrl, Alt, Shift or Cmd: a key alone blocks typing.")
        } else if showing && w.key.is_none() {
            Some("Click the panel to continue, or turn Keyboard off.")
        } else if w.use_touch {
            Some(touch_note(os))
        } else if !showing && w.laptop {
            Some("A laptop needs a way to open the pie: turn on Keyboard or Trackpad.")
        } else {
            None
        };
        if let Some(msg) = msg {
            ui.add_space(8.0);
            muted(ui, msg);
        }
    });
    action
}

/// Draws `caps` in a row, centered in `rect`, with a small gap between them. `k` scales the caps
/// (see [`keycap`]).
fn paint_caps(
    painter: &egui::Painter,
    rect: egui::Rect,
    caps: &[(&str, bool)],
    tone: Color32,
    k: f32,
) {
    let total = caps_width(painter, caps, k);
    let mut x = rect.center().x - total / 2.0;
    let y = rect.center().y - CAP_H * k / 2.0;
    for (text, ghost) in caps {
        x += keycap(painter, egui::pos2(x, y), text, tone, *ghost, k) + 8.0 * k;
    }
}

/// How wide [`paint_caps`] draws `caps`.
fn caps_width(painter: &egui::Painter, caps: &[(&str, bool)], k: f32) -> f32 {
    caps.iter()
        .map(|(t, _)| {
            let g = painter.layout_no_wrap(
                (*t).to_owned(),
                egui::FontId::new(CAP_FONT * k, fonts::semibold()),
                pal().text,
            );
            (g.size().x + 28.0 * k).max(CAP_H * k)
        })
        .sum::<f32>()
        + 8.0 * k * caps.len().saturating_sub(1) as f32
}

/// The free area of `ui` cut in two side by side: the left one `left_frac` of the width, a gap of
/// [`PAD`] between them. Both start at the top of the free area.
fn two_columns(ui: &egui::Ui, left_frac: f32) -> (egui::Rect, egui::Rect) {
    let area = ui.available_rect_before_wrap();
    let left_w = ((area.width() - PAD) * left_frac).floor();
    let left = egui::Rect::from_min_size(area.min, Vec2::new(left_w, area.height()));
    let right =
        egui::Rect::from_min_max(egui::pos2(area.min.x + left_w + PAD, area.min.y), area.max);
    (left, right)
}

/// A short list, one item per row: a round badge (the number of the step, or a dot) and the text
/// wrapped beside it. Each item is laid out as a whole, so a line never runs under the badge and
/// the rows are spaced evenly.
fn step_list(ui: &mut egui::Ui, accent: Color32, items: &[&str], numbered: bool) {
    const BADGE: f32 = 22.0;
    const TEXT_X: f32 = BADGE + 12.0;
    let width = ui.available_width();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            ui.add_space(12.0);
        }
        let text = ui.painter().layout(
            (*item).to_owned(),
            egui::FontId::proportional(14.0),
            pal().text,
            (width - TEXT_X).max(80.0),
        );
        let h = text.size().y.max(BADGE);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), egui::Sense::hover());
        let painter = ui.painter();
        let c = egui::pos2(rect.min.x + BADGE / 2.0, rect.min.y + BADGE / 2.0);
        // a candy sticker with an outline (the accent for a plain dot), the number in ink
        let tone = if numbered { candy(i) } else { accent };
        painter.circle_filled(c, BADGE / 2.0 - 1.0, tone);
        painter.circle_stroke(c, BADGE / 2.0 - 1.0, Stroke::new(1.5, pal().line));
        if numbered {
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::new(12.0, fonts::semibold()),
                on_accent(tone),
            );
        } else {
            painter.circle_filled(c, 3.0, on_accent(tone));
        }
        // the first line is as high as the badge, so the text starts a little above its top
        let top = rect.min.y + ((BADGE - 17.0) / 2.0).max(0.0);
        painter.galley(
            egui::pos2(rect.min.x + TEXT_X, top).round(),
            text,
            Color32::PLACEHOLDER,
        );
    }
}

/// Page 4: the permission (macOS) or the tray (Windows), with the live status.
fn setup_page(ui: &mut egui::Ui, accent: Color32, os: Os) {
    heading(ui, setup_title(os));

    let running = TAP_ACTIVE.load(Ordering::SeqCst);
    // Linux in a Wayland session: the permission is the udev rule, and the compositor's adapter is a second
    // line of the status (`wayland::report` decides, the same text as in Settings > General)
    let wayland = os == Os::Linux && wayland_session();
    let wl = if wayland {
        Some(crate::platform::linux::wayland::cached_report())
    } else {
        None
    };
    let ready = if os.needs_permission() {
        platform::is_trusted_cached() && running
    } else if let Some(r) = &wl {
        r.ready && running
    } else {
        running
    };
    // the explanation on the left, the live status on the right: nothing is left empty or cut off
    let (left, right) = two_columns(ui, 0.5);
    ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
        ui.add_space(9.0);
        if wayland {
            muted(ui, wayland_setup_lead());
            ui.add_space(GAP - 2.0);
            step_list(ui, accent, wayland_setup_steps(), true);
        } else {
            muted(ui, setup_lead(os));
            ui.add_space(GAP - 2.0);
            step_list(ui, accent, setup_steps(os), os.needs_permission());
        }
        ui.add_space(GAP);
        if os.needs_permission() && !ready {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                if button(
                    ui,
                    Look::Soft,
                    Some(symbols::ARROW_SQUARE_OUT),
                    "Accessibility settings",
                )
                .clicked()
                {
                    platform::open_accessibility_settings();
                }
                if button(
                    ui,
                    Look::Soft,
                    Some(symbols::ARROW_SQUARE_OUT),
                    "Input Monitoring settings",
                )
                .clicked()
                {
                    platform::open_input_monitoring_settings();
                }
            });
        }
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
        panel(ui, "Status", |ui| {
            // the control of each row is as wide as its pill: the label keeps the rest and is
            // never broken in two ("Accessibilit" / "y")
            if os.needs_permission() {
                let granted = platform::is_trusted_cached();
                let text = if granted {
                    "Granted"
                } else {
                    "Not granted yet"
                };
                let w = status_width(ui, text) + 2.0;
                row_wide(ui, "Accessibility", "", w, |ui| status(ui, granted, text));
            }
            if let Some(r) = &wl {
                let text = if r.ready { "Allowed" } else { "Missing" };
                let hint = if r.ready {
                    ""
                } else {
                    "See the steps on the left"
                };
                let w = status_width(ui, text) + 2.0;
                row_wide(ui, "Mouse access", hint, w, |ui| status(ui, r.ready, text));
            }
            let name = if os.needs_permission() {
                "Event tap"
            } else if wayland {
                "Mouse capture"
            } else {
                "Mouse hook"
            };
            let text = if running { "Running" } else { "Not running" };
            // the pill says the state; the way out goes in small print under the name
            let hint = if running { "" } else { "Retrying every 2 s" };
            let w = status_width(ui, text) + 2.0;
            row_wide(ui, name, hint, w, |ui| status(ui, running, text));
            if let Some(r) = &wl
                && r.ready
            {
                // the pie still works without the adapter, but not per-app profiles: say so, do not fail
                let text = if r.per_app { "Running" } else { "Not running" };
                let hint = if r.per_app {
                    ""
                } else {
                    "Per-app profiles are off"
                };
                let w = status_width(ui, text) + 2.0;
                let label = crate::platform::linux::wayland::adapter_label();
                row_wide(ui, label, hint, w, |ui| status(ui, r.per_app, text));
            }
        });
        if ready {
            ui.horizontal(|ui| {
                status(ui, true, "Ready");
                muted(ui, "CursorPie can see your mouse.");
            });
        } else if wayland || !setup_note(os).is_empty() {
            let note = if wayland {
                wayland_setup_note()
            } else {
                setup_note(os)
            };
            ui.add(egui::Label::new(
                egui::RichText::new(note).size(13.0).color(pal().muted),
            ));
        }
    });
}

/// Page 3: a check, "You're all set", one line on how to use the pie and the launch-at-login box.
/// The sentence under "You're all set": the ways the pie opens now, from what page 3 chose. The
/// mouse, a combination and the trackpad hold are each named only when they are on.
pub fn ready_lead(
    os: Os,
    keys: Option<&crate::keys::Shortcut>,
    mouse: bool,
    touch: bool,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(sc) = keys {
        parts.push(format!("press {}", sc.label_for(os)));
    }
    if mouse {
        parts.push("hold the middle mouse button".to_owned());
    }
    if touch {
        parts.push("touch and hold the trackpad".to_owned());
    }
    let joined = match parts.as_slice() {
        [one] => one.clone(),
        [a, b] => format!("{a} or {b}"),
        [init @ .., last] => format!("{}, or {last}", init.join(", ")),
        [] => String::new(),
    };
    let mut chars = joined.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!(
        "{}{} to open your pie.",
        first.unwrap_or_default(),
        chars.as_str()
    )
}

fn ready_page(ui: &mut egui::Ui, w: &mut Welcome, accent: Color32, os: Os) {
    const TOGGLE_W: f32 = 460.0;
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter().clone();
    let cx = area.center().x;

    let title = painter.layout_no_wrap(
        "You're all set".to_owned(),
        egui::FontId::new(30.0, fonts::semibold()),
        pal().text,
    );
    let keys = if w.use_keys && key_required() {
        w.key
    } else {
        None
    };
    // centered under the title, and wide enough that a line is not left with one word
    let mut lead_job = egui::text::LayoutJob::single_section(
        ready_lead(os, keys.as_ref(), w.use_mouse, w.use_touch),
        egui::TextFormat::simple(egui::FontId::proportional(14.0), pal().muted),
    );
    lead_job.halign = egui::Align::Center;
    lead_job.wrap.max_width = (area.width() - 2.0 * PAD).clamp(160.0, 560.0);
    let lead = painter.layout_job(lead_job);
    // the block: mascot, title, line, toggles (about 64 points high each), centered in the page
    let gaps = [8.0, 6.0, 22.0];
    // what the panel of the two toggles measures (its rows and its own padding)
    let toggle_h = 178.0;
    let rest = title.size().y + gaps[1] + lead.size().y + gaps[2] + toggle_h;
    // the mascot takes what the page can spare, never more than READY_MASCOT_MAX, never less than 64
    let side = (area.height() - rest - gaps[0] - 2.0 * GAP).clamp(64.0, READY_MASCOT_MAX);
    let block = side + gaps[0] + rest;
    let mut y = (area.center().y - block / 2.0).round().max(area.min.y);

    ready_mascot(&painter, egui::pos2(cx, y + side / 2.0), side);
    y += side + gaps[0];

    let title_h = title.size().y;
    painter.galley(
        egui::pos2(cx - title.size().x / 2.0, y).round(),
        title,
        Color32::PLACEHOLDER,
    );
    y += title_h + gaps[1];
    let lead_h = lead.size().y;
    painter.galley(
        egui::pos2(cx - lead.rect.center().x, y).round(),
        lead,
        Color32::PLACEHOLDER,
    );
    y += lead_h + gaps[2];

    let width = TOGGLE_W.min(area.width());
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
            egui::pos2(cx - width / 2.0, y.round()),
            Vec2::new(width, toggle_h),
        )),
        |ui| {
            panel(ui, "", |ui| {
                toggle_row(
                    ui,
                    &mut w.launch_at_login,
                    "Launch CursorPie at login",
                    os.welcome_startup_hint(),
                    accent,
                );
                toggle_row(
                    ui,
                    &mut w.intelligent,
                    "Turn on the intelligent pie",
                    "Suggests the apps and sites you use. Stays on this computer.",
                    accent,
                );
            });
        },
    );
}

/// The celebrating octopus of the last page, centered on `center`, `side` points wide. It **pops in**
/// when the page arrives (a short overshoot, like a sticker slapped on), then **floats**: a slow rise
/// and fall with a soft shadow on the ground that shrinks as it rises. Coming back to the page plays
/// the pop-in again.
fn ready_mascot(painter: &egui::Painter, center: egui::Pos2, side: f32) {
    let ctx = painter.ctx();
    let now = ctx.input(|i| i.time);
    let id = egui::Id::new("welcome_ready_mascot");
    // (when this visit began, when it was last drawn): a gap means the person left and came back
    let (t0, _) = ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_insert_with(id, || (now, now));
        if now - slot.1 > 0.3 {
            slot.0 = now;
        }
        slot.1 = now;
        *slot
    });
    let t = (((now - t0) / 0.6) as f32).clamp(0.0, 1.0);
    // ease-out-back: overshoots a little, then settles
    let (c1, c3) = (1.70158_f32, 2.70158_f32);
    let pop = 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2);
    let float = ((now as f32) * 2.0).sin(); // -1..1, about one rise and fall every 3 seconds
    let lift = float * side * 0.035;
    // the shadow on the ground
    let ground = egui::pos2(center.x, center.y + side * 0.5 + 4.0);
    let squash = 1.0 - 0.12 * (float * 0.5 + 0.5);
    painter.add(egui::epaint::EllipseShape::filled(
        ground,
        Vec2::new(side * 0.30 * squash * pop, side * 0.035),
        Color32::from_black_alpha(if pal().dark { 90 } else { 40 }),
    ));
    let rect = egui::Rect::from_center_size(
        egui::pos2(center.x, center.y - lift),
        Vec2::splat(side * pop.max(0.01)),
    );
    mascot::paint(painter, Pose::Celebrate, rect, Style::Full);
    // the float never stops while the page is open: a gentle frame rate is enough
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_systems_have_their_own_setup_page() {
        assert_ne!(setup_title(Os::Mac), setup_title(Os::Windows));
        assert!(
            setup_steps(Os::Mac)
                .iter()
                .any(|s| s.contains("Accessibility"))
        );
        assert!(setup_title(Os::Windows).contains("system tray"));
        assert!(
            setup_steps(Os::Windows)
                .iter()
                .any(|s| s.contains("administrator"))
        );
        assert!(
            !setup_steps(Os::Windows)
                .iter()
                .any(|s| s.contains("Accessibility"))
        );
        assert!(!setup_lead(Os::Windows).contains("Accessibility"));
    }

    #[test]
    fn every_setup_step_is_one_short_sentence_or_two() {
        // a wall of text is what the steps replaced: keep each one easy to take in at a glance
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            assert!(setup_lead(os).len() < 90, "{os:?}");
            assert!(setup_note(os).len() < 160, "{os:?}");
            for step in setup_steps(os) {
                assert!(step.len() < 160, "{os:?}: {step}");
            }
        }
    }

    #[test]
    fn the_guide_has_five_pages_and_the_dots_fit_the_footer() {
        assert_eq!(PAGES, 5);
        // the dots are centered in a box as wide as they are when one of them is the wide one
        assert!(DOT_WIDE + (PAGES as f32 - 1.0) * (DOT + DOT_GAP) < 200.0);
    }

    #[test]
    fn linux_has_its_own_setup_page() {
        assert!(setup_title(Os::Linux).contains("X11"));
        let steps = setup_steps(Os::Linux);
        assert!(
            steps.iter().any(|s| s.contains("no tray icon")),
            "{steps:?}"
        );
        assert!(!steps.iter().any(|s| s.contains("Accessibility")));
        assert!(!setup_lead(Os::Linux).contains("Accessibility"));
    }

    #[test]
    fn the_wayland_setup_page_names_the_udev_rule_and_is_short() {
        let steps = wayland_setup_steps();
        assert_eq!(steps.len(), 3);
        // the same file name as the report in Settings > General and the package
        assert!(
            steps[0].contains(crate::platform::linux::wayland::UDEV_RULE_FILE),
            "{steps:?}"
        );
        assert!(steps[1].contains("udevadm"), "{steps:?}");
        assert!(steps[2].contains("tray icon"), "{steps:?}");
        assert!(wayland_setup_lead().len() < 90);
        assert!(wayland_setup_note().len() < 160);
        for step in steps {
            assert!(step.len() < 160, "{step}");
        }
        // the old advice cannot be followed on Plasma 6.8: no page may still send people to X11
        for os_step in setup_steps(Os::Linux) {
            assert!(!os_step.contains("log in with an X11"), "{os_step}");
        }
    }

    /// Draws page `page` into `ui`, for a welcome in the state `w`.
    fn draw_page(ui: &mut egui::Ui, page: usize, w: &mut Welcome, accent: egui::Color32, os: Os) {
        match page {
            0 => {
                intro_page(ui);
            }
            1 => setup_page(ui, accent, os),
            2 => persona_page(ui, w, accent),
            TRIGGER_PAGE => {
                trigger_page(ui, w, accent, os, None, 0);
            }
            _ => ready_page(ui, w, accent, os),
        }
    }

    /// Every state the pages have to draw in: what is picked on page 2 and what is ticked on page 3
    /// (keyboard, trackpad, a trackpad was found), with and without a combination set.
    fn trigger_states() -> Vec<(Vec<Persona>, (bool, bool, bool))> {
        let mut out = Vec::new();
        for picks in [Vec::new(), Persona::ALL.to_vec()] {
            for use_keys in [false, true] {
                for use_touch in [false, true] {
                    for laptop in [false, true] {
                        out.push((picks.clone(), (use_keys, use_touch, laptop)));
                    }
                }
            }
        }
        out
    }

    /// Draws every page for a few frames in a headless egui context: a smoke test for layout
    /// panics (zero widths, bad column counts) that no other test would reach.
    #[test]
    fn every_page_draws_without_panicking() {
        let ctx = egui::Context::default();
        crate::ui::fonts::install(&ctx);
        let accent = egui::Color32::from_rgb(64, 156, 255);
        let mut w = Welcome::new(false);
        for (picks, (use_keys, use_touch, laptop)) in trigger_states() {
            w.picks = picks;
            w.use_keys = use_keys;
            w.use_touch = use_touch;
            w.laptop = laptop;
            for page in 0..PAGES {
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(760.0, 520.0),
                        )),
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        draw_page(ui, page, &mut w, accent, platform::OS)
                    });
                    output.textures_delta.clear(); // nothing uploads the textures here
                }
            }
        }
    }

    /// The body of the card, as `welcome_ui` cuts it, for a card of `card` points.
    fn body_size(card: [f32; 2]) -> Vec2 {
        Vec2::new(
            card[0] - 2.0 * PAD - BODY_ROOM,
            card[1] - TOP_H - GAP - FOOT_H + GAP / 2.0,
        )
    }

    /// Every OS variant must fit both card sizes, with nothing picked and with everything picked,
    /// regardless of the host running the test.
    #[test]
    fn every_page_fits_the_body_of_the_card() {
        use crate::ui::app::{WELCOME_MIN, WELCOME_SIZE};
        let ctx = egui::Context::default();
        crate::ui::fonts::install(&ctx);
        let accent = egui::Color32::from_rgb(90, 120, 94);
        let mut w = Welcome::new(false);
        // the longest combination the page has to hold: four modifiers and a key
        w.key = Some(crate::keys::Shortcut::new(
            crate::keys::key::SPACE,
            crate::keys::MOD_CTRL
                | crate::keys::MOD_ALT
                | crate::keys::MOD_SHIFT
                | crate::keys::MOD_CMD,
        ));
        w.key_app = w.key;

        for os in [Os::Mac, Os::Windows, Os::Linux] {
            for (picks, (use_keys, use_touch, laptop)) in trigger_states() {
                w.picks = picks;
                w.use_keys = use_keys;
                w.use_touch = use_touch;
                w.laptop = laptop;
                for card in [WELCOME_SIZE, WELCOME_MIN] {
                    let body = body_size(card);
                    for page in 0..PAGES {
                        let mut used = 0.0;
                        ctx.data_mut(|d| {
                            d.insert_temp(egui::Id::new("welcome_card_overflow"), 0.0_f32)
                        });
                        for _ in 0..3 {
                            let input = egui::RawInput {
                                screen_rect: Some(egui::Rect::from_min_size(
                                    egui::Pos2::ZERO,
                                    body,
                                )),
                                ..Default::default()
                            };
                            let mut output = ctx.run_ui(input, |ui| {
                                draw_page(ui, page, &mut w, accent, os);
                                used = ui.min_rect().height();
                            });
                            output.textures_delta.clear();
                        }
                        let over: f32 = ctx
                            .data(|d| d.get_temp(egui::Id::new("welcome_card_overflow")))
                            .unwrap_or(0.0);
                        assert!(
                            over <= 0.5,
                            "page {page} on {os:?}: card text reaches {over} points out of its card ({card:?})"
                        );
                        assert!(
                            used <= body.y + 0.5,
                            "page {page} on {os:?} needs {used} points but the body of a {card:?} card has {}",
                            body.y
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn ink_reads_on_every_candy_color_of_the_stickers() {
        for i in 0..CANDY.len() {
            let c = candy(i);
            assert!(contrast(on_accent(c), c) >= 4.0, "candy {i}");
        }
        assert_eq!(candy(CANDY.len()), candy(0), "the colors wrap around");
        // the hard shadow of a sticker has to stay inside the gap between two cards of the page
        const { assert!(HARD < 22.0 / 2.0) };
    }

    #[test]
    fn a_new_welcome_starts_on_the_first_page_with_nothing_picked() {
        let w = Welcome::new(true);
        assert_eq!((w.page, w.launch_at_login, w.apply), (0, true, false));
        let enabled = cfg().smart.enabled;
        assert_eq!(
            w.intelligent, enabled,
            "the box shows what Settings already has"
        );
        assert!(w.picks.is_empty());
    }

    #[test]
    fn the_trigger_page_needs_a_combination_only_while_keyboard_is_ticked() {
        use crate::keys::{MOD_CTRL, Shortcut, key};
        let mut w = Welcome::new(false);
        w.key = None;
        // the live config is the one of the person who runs the test: start from the mouse on
        w.use_mouse = true;
        assert!(w.can_continue(0) && w.can_continue(1) && w.can_continue(2));
        // only the mouse ticked: the page can be passed
        w.use_keys = false;
        assert!(w.can_continue(TRIGGER_PAGE));
        // ticked with nothing set: required, except where the keyboard trigger cannot work
        w.use_keys = true;
        assert_eq!(
            w.can_continue(TRIGGER_PAGE),
            !key_required(),
            "required while ticked, except where the keyboard trigger cannot work"
        );
        assert!(w.set_key(Shortcut::new(key::SPACE, MOD_CTRL)));
        assert!(w.can_continue(TRIGGER_PAGE));
        assert!(!w.key_hint);
        // unticking lets a person without a combination go on
        w.key = None;
        w.use_keys = false;
        assert!(w.can_continue(TRIGGER_PAGE));
    }

    #[test]
    fn a_laptop_is_offered_the_keyboard_first_and_a_desktop_is_not() {
        // a laptop with nothing chosen yet: the keyboard is on (where it can work)
        assert!(default_use_keys(true, false, false, true));
        // no trackpad found: nothing is ticked for the person
        assert!(!default_use_keys(false, false, false, true));
        // a combination that is already set stays
        assert!(default_use_keys(false, true, false, true));
        // someone who already chose the trackpad hold is not pushed to the keyboard
        assert!(!default_use_keys(true, false, true, true));
        // never where the keyboard trigger cannot work (Wayland)
        assert!(!default_use_keys(true, true, false, false));
    }

    #[test]
    fn the_trackpad_hold_starts_off_for_a_new_install() {
        assert!(!crate::config::Config::default().touch_trigger);
        let mut c = crate::config::Config::default();
        let mut w = Welcome::new(false);
        w.use_touch = false;
        w.apply_to(&mut c);
        assert!(!c.touch_trigger, "unticked stays off");
        w.use_touch = true;
        w.apply_to(&mut c);
        assert!(c.touch_trigger, "ticked on the page turns it on, with Done");
        w.use_touch = false;
        w.apply_to(&mut c);
        assert!(!c.touch_trigger, "and unticking turns it off again");
    }

    #[test]
    fn done_writes_the_choices_of_the_trigger_page_into_the_config() {
        use crate::keys::{MOD_CTRL, MOD_SHIFT, Shortcut, key};
        if !key_required() {
            return; // a Wayland session leaves the keyboard trigger alone
        }
        let general = Shortcut::new(key::SPACE, MOD_CTRL);
        let app = Shortcut::new(key::SPACE, MOD_CTRL | MOD_SHIFT);
        let mut c = crate::config::Config::default();
        let mut w = Welcome::new(false);
        w.use_keys = true;
        w.key = Some(general);
        w.key_app = Some(app);
        w.apply_to(&mut c);
        assert_eq!(c.key_trigger, Some(general));
        assert_eq!(c.key_trigger_app, Some(app));
        // the second one is never the same as the first
        w.key_app = Some(general);
        w.apply_to(&mut c);
        assert_eq!(c.key_trigger_app, None);
        // unticking the card takes both away
        w.key_app = Some(app);
        w.apply_to(&mut c);
        w.use_keys = false;
        w.apply_to(&mut c);
        assert_eq!((c.key_trigger, c.key_trigger_app), (None, None));
    }

    #[test]
    fn the_last_page_names_the_ways_that_are_on() {
        use crate::keys::{MOD_CTRL, Shortcut, key};
        let sc = Shortcut::new(key::SPACE, MOD_CTRL);
        assert_eq!(
            ready_lead(Os::Windows, None, true, false),
            "Hold the middle mouse button to open your pie."
        );
        assert_eq!(
            ready_lead(Os::Windows, None, true, true),
            "Hold the middle mouse button or touch and hold the trackpad to open your pie."
        );
        assert_eq!(
            ready_lead(Os::Windows, Some(&sc), true, false),
            "Press Ctrl + Space or hold the middle mouse button to open your pie."
        );
        assert_eq!(
            ready_lead(Os::Windows, Some(&sc), true, true),
            "Press Ctrl + Space, hold the middle mouse button, or touch and hold the trackpad to open your pie."
        );
        // the mouse is optional: it is named only while it is on
        assert_eq!(
            ready_lead(Os::Windows, Some(&sc), false, false),
            "Press Ctrl + Space to open your pie."
        );
        assert_eq!(
            ready_lead(Os::Windows, None, false, true),
            "Touch and hold the trackpad to open your pie."
        );
    }

    #[test]
    fn the_mouse_is_optional_but_the_trigger_page_needs_one_way() {
        let mut w = Welcome::new(false);
        w.key = None;
        w.use_keys = false;
        w.use_touch = false;
        w.use_mouse = false;
        assert!(!w.any_way());
        assert!(
            !w.can_continue(TRIGGER_PAGE),
            "with all three off the pie could never open"
        );
        assert!(w.can_continue(0), "only the trigger page asks");
        // the trackpad alone is a way
        w.use_touch = true;
        assert!(w.any_way() && w.can_continue(TRIGGER_PAGE));
        let mut c = crate::config::Config::default();
        w.apply_to(&mut c);
        assert!(
            !c.mouse_trigger && c.touch_trigger,
            "Done writes the choice"
        );
        // and the mouse comes back with a tick
        w.use_touch = false;
        w.use_mouse = true;
        w.apply_to(&mut c);
        assert!(c.mouse_trigger && !c.touch_trigger);
    }

    #[test]
    fn the_small_print_of_the_trigger_page_is_short() {
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            // one line under the circles of the smallest card
            assert!(touch_note(os).len() < 130, "{os:?}");
            // the trackpad is never promised as on
            assert!(!touch_note(os).to_lowercase().contains("on by default"));
        }
    }

    #[test]
    fn a_key_without_a_modifier_or_esc_is_not_kept_and_the_page_says_so() {
        use crate::keys::{MOD_CTRL, Shortcut, key};
        let mut w = Welcome::new(false);
        w.key = None;
        assert!(!w.set_key(Shortcut::new(key::SPACE, 0)));
        assert!(w.key.is_none() && w.key_hint);
        assert!(!w.set_key(Shortcut::new(key::ESCAPE, MOD_CTRL)));
        assert!(w.key.is_none());
        assert!(w.set_key(Shortcut::new(key::SPACE, MOD_CTRL)));
        assert!(!w.key_hint, "a good one clears the hint");
    }

    #[test]
    fn the_modifiers_are_named_as_they_are_held() {
        use crate::keys::{MOD_ALT, MOD_CMD, MOD_CTRL, MOD_SHIFT};
        assert_eq!(mod_names_in(Os::Mac, MOD_CTRL | MOD_ALT), ["Ctrl", "Opt"]);
        assert_eq!(
            mod_names_in(Os::Windows, MOD_CMD | MOD_SHIFT),
            ["Shift", "Win"]
        );
        assert!(mod_names_in(Os::Linux, 0).is_empty());
    }

    #[test]
    fn the_trigger_page_shows_what_is_pressed_as_it_is_pressed() {
        use crate::keys::{MOD_CTRL, MOD_SHIFT, Shortcut, key};
        let set = Shortcut::new(key::SPACE, MOD_CTRL);
        // nothing yet
        assert_eq!(key_view(Os::Windows, None, true, 0), KeyView::Waiting);
        // modifiers held: they show at once, the key is still to come
        assert_eq!(
            key_view(Os::Windows, None, true, MOD_CTRL | MOD_SHIFT),
            KeyView::Holding(vec!["Ctrl", "Shift"])
        );
        // the combination: one keycap per key
        assert_eq!(
            key_view(Os::Windows, Some(&set), true, 0),
            KeyView::Set(vec!["Ctrl".into(), "Space".into()])
        );
        // pressing again while one is set shows the new keys being held
        assert_eq!(
            key_view(Os::Windows, Some(&set), true, MOD_SHIFT),
            KeyView::Holding(vec!["Shift"])
        );
        // not listening: held modifiers are none of its business
        assert_eq!(
            key_view(Os::Windows, Some(&set), false, MOD_SHIFT),
            KeyView::Set(vec!["Ctrl".into(), "Space".into()])
        );
    }

    #[test]
    fn the_app_combination_is_optional_and_never_the_same_as_the_general_one() {
        use crate::keys::{MOD_CTRL, MOD_SHIFT, Shortcut, key};
        let mut w = Welcome::new(false);
        w.key = None;
        w.key_app = None;
        w.use_keys = true;
        assert!(w.can_continue(TRIGGER_PAGE) == !key_required());
        assert!(w.set_key(Shortcut::new(key::SPACE, MOD_CTRL)));
        // optional: the page can be passed without it
        assert!(w.key_app.is_none() && w.can_continue(TRIGGER_PAGE));
        assert!(w.set_app_key(Shortcut::new(key::SPACE, MOD_CTRL | MOD_SHIFT)));
        assert!(w.key_app.is_some());
        // the general one already has this: not kept, and the page says so
        assert!(!w.set_app_key(Shortcut::new(key::SPACE, MOD_CTRL)));
        assert!(w.key_dup);
        // pressing the app's combination for the general pie takes it over
        assert!(w.set_key(Shortcut::new(key::SPACE, MOD_CTRL | MOD_SHIFT)));
        assert!(w.key_app.is_none());
    }

    #[test]
    fn picking_a_card_twice_takes_it_back() {
        let mut picks = Vec::new();
        toggle_persona(&mut picks, Persona::Designer);
        toggle_persona(&mut picks, Persona::Writer);
        assert_eq!(picks, [Persona::Designer, Persona::Writer]);
        toggle_persona(&mut picks, Persona::Designer);
        assert_eq!(picks, [Persona::Writer]);
    }
}
