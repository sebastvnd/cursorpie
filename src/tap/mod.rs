//! Global mouse/keyboard hook and the gesture state machine.
//!
//! The hook runs on its own thread (`cursorpie-tap`). Which hook depends on the OS and lives in a
//! small native module: `macos` (`CGEventTap` + `CFRunLoop`) or `windows` (`WH_MOUSE_LL` and
//! `WH_KEYBOARD_LL` + a message loop). The native layer turns each event into an `Ev` and calls
//! `dispatch`, which routes it and answers with a [`Verdict`]:
//!
//! | Event | Handled by |
//! |---|---|
//! | pause | the top of `dispatch` |
//! | Esc while a pie is open, or while a locked trigger is held | `esc_lock`: locks or unlocks CursorPie |
//! | Space while a pie is open | `space`: opens Settings, if the setting is on |
//! | the key combination of the keyboard trigger, and a left click while its pie is open | `key_trigger`: a third source of the same gesture, see `Source::Key` |
//! | key down / up | `keyboard`: only used to record a shortcut in Settings |
//! | a click while a trackpad pie is open | `touch::extra`: one more finger clicks (macOS trackpad, Windows precision touchpad) |
//! | right button | `right_click`: switches the side-button pie while a pie is open |
//! | side buttons (3, 4) and the extra buttons a mode uses (5 and up) | `side_buttons`: run the active mode's actions |
//! | any extra button while Settings scans the mouse | the top of `dispatch`: reported and swallowed |
//! | the trigger button | `trigger`: the gesture state machine (`gesture::Gesture`) |
//!
//! `resolve` answers "what does this gesture mean": hovered slice, profile, target app, selection.
//! Button numbers are the macOS ones on every OS (0 left, 1 right, 2 middle, 3 back, 4 forward).
//!
//! **Safety rules for an active hook:** never block in the callback, never panic out of it (the
//! native layer wraps `dispatch` in `catch_unwind` and fails open), and pass events through when
//! unsure. The full list is in
//! [`guides::architecture`](crate::guides::architecture#rules-for-the-event-tap-callback).

mod esc_lock;
pub(crate) mod gesture;
mod key_trigger;
mod keyboard;
mod modorder;
mod pie_clicks;
mod resolve;
mod right_click;
mod side_buttons;
mod space;
mod timers;
mod trigger;
// The trackpad source runs on macOS, Windows and Linux; its portable core is built and tested everywhere.
// (`pub(crate)`: the native sources of the backends in `platform` feed it.)
#[allow(dead_code)] // a build without a backend (the test stub) reads none of it
pub(crate) mod touch;

pub use touch::Status as TouchStatus;

/// Whether a pie that a trackpad hold or a key combination opened is wanted right now (a hold is
/// armed or open, or a pie of the keyboard is open). The pie window asks when it is shown: such a pie
/// takes the pointer instead of letting it through, because no button is held down to keep the apps
/// under it from hearing the pointer move.
pub(crate) fn touch_pie_active() -> bool {
    touch::ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
        || key_trigger::ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

/// What the touch source is doing, for the Trackpad panel of Settings.
pub fn touch_status() -> TouchStatus {
    touch::status()
}

/// Looks for trackpads now, whether or not the trackpad hold is on, and returns how many the system
/// lists (the "Scan" of the Trackpad panel). Starts nothing and loads nothing private.
pub fn touch_scan() -> usize {
    touch::scan()
}

/// What the last [`touch_scan`] counted; `None` before the first one.
pub fn touch_last_scan() -> Option<usize> {
    touch::last_scan()
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as native;

// Also compiled with `--features check-windows` so it can be type-checked and its pure helpers
// tested on other OSes.
#[cfg(any(windows, feature = "check-windows"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod windows;
#[cfg(windows)]
use windows as native;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as native;
// The Wayland layer of Linux: chosen instead of `linux` (the X11 layer) in a Wayland session.
#[cfg(target_os = "linux")]
mod wayland;

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod native {
    //! No hook on this OS (the test stub): nothing is ever captured.
    use crate::msg::Notifier;

    /// Does nothing; `TAP_ACTIVE` stays false.
    pub fn spawn(_notifier: Notifier) {}
}

use crate::config::{cfg, lock};
use crate::geometry::Point;
use crate::msg::{Msg, Notifier};
use gesture::Gesture;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Button number of the left button (only the trackpad's extra click looks at it).
const LEFT_BUTTON: i64 = touch::extra::LEFT_BUTTON;
/// Button number of the right button.
const RIGHT_BUTTON: i64 = 1;
/// Button number of the "back" side button.
const SIDE_BACK: i64 = crate::mouse::BACK;
/// Button number of the "forward" side button.
const SIDE_FORWARD: i64 = crate::mouse::FORWARD;
/// Movement (px) before a press counts as a drag and is handed back to the app.
const DRAG_TOLERANCE: f64 = 6.0;
/// Same, when "flick" is enabled: the pie opens instead.
const FLICK_DISTANCE: f64 = 14.0;

/// true = the next key press is captured by the tap (recording a shortcut in settings)
pub static RECORDING: AtomicBool = AtomicBool::new(false);
/// keycode being swallowed until its key-up so it doesn't leak to apps (-1 = none)
pub static SWALLOW_KEY: AtomicI32 = AtomicI32::new(-1);
/// Pause switch from the menu bar: everything passes through while true.
pub static PAUSED: AtomicBool = AtomicBool::new(false);
/// true while the tap is installed and running.
pub static TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
/// true while Settings (or the welcome window) is open. The UI keeps it in step with
/// `App::settings_open` (see `App::set_settings_open`). While it is true the pie is off: a press of
/// the trigger starts no gesture, so nothing can open, hover or run, and the side buttons are left
/// to the app. Without it the gesture state machine, which lives on the tap thread and knows
/// nothing of the UI, kept running behind the Settings window and released slices ran their actions.
pub static SETTINGS_OPEN: AtomicBool = AtomicBool::new(false);

/// The pointer is over the canvas of the Flow tab (set by the UI every frame). While it is, and
/// Settings is open, a press of the trigger button is passed to the window instead of being
/// swallowed, so a flow can be moved by holding the middle button. See `trigger::on_press`.
pub static FLOW_CANVAS_HOVER: AtomicBool = AtomicBool::new(false);

/// When the UI first **drew** the pie of the current hold, as milliseconds since [`epoch`] plus one
/// (0 = not drawn yet). The hold timer opens Settings in place of a pie that nobody has touched; it
/// must only do that for a pie the person has actually been able to see, so it asks this. See
/// `trigger::hold_open_settings`.
static PIE_PAINTED_AT: AtomicU64 = AtomicU64::new(0);

fn epoch() -> std::time::Instant {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(std::time::Instant::now)
}

fn now_ticks() -> u64 {
    epoch().elapsed().as_millis() as u64 + 1
}

/// The tap asked the UI to open a pie: it has not been drawn yet.
pub(crate) fn pie_requested() {
    PIE_PAINTED_AT.store(0, Ordering::SeqCst);
}

/// Called by the UI once the pie has really been drawn (twice, so the window has had a frame to
/// be mapped). Only the first call after `pie_requested` counts.
pub fn pie_painted() {
    let _ = PIE_PAINTED_AT.compare_exchange(0, now_ticks(), Ordering::SeqCst, Ordering::SeqCst);
}

/// How long ago the UI drew the pie of the current hold, or `None` if it has not.
pub(crate) fn pie_painted_for() -> Option<std::time::Duration> {
    match PIE_PAINTED_AT.load(Ordering::SeqCst) {
        0 => None,
        t => Some(std::time::Duration::from_millis(
            now_ticks().saturating_sub(t),
        )),
    }
}

/// The statics above are process-wide, so the tests of `tap` and `tap::touch` that touch them run
/// one at a time, all behind this one lock.
#[cfg(test)]
pub(crate) static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Whether Settings is open, i.e. whether the pie must stay off. See [`SETTINGS_OPEN`].
pub(crate) fn settings_open() -> bool {
    SETTINGS_OPEN.load(Ordering::SeqCst)
}

/// Source of gesture ids; each press gets a new one so stale timers can recognise themselves.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// What a mouse button did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pressed.
    Down,
    /// Released.
    Up,
    /// The pointer moved while the button was held.
    Drag,
}

/// What the hook does with an event: pass it on to the app or swallow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Let the event through.
    Keep,
    /// Swallow it.
    Drop,
}

/// One event as seen by the portable state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ev {
    /// A key press or release. `code` is a macOS virtual key code, `mods` a `MOD_*` bitmask.
    Key { down: bool, code: i32, mods: u8 },
    /// A mouse button event at `pos` (logical points).
    Mouse { kind: Kind, button: i64, pos: Point },
}

/// `cursorpie --touchpad-debug [seconds]` (Linux): prints why the touchpad does or does not work
/// and shows the fingers live. `true` = it ran, so the app must not start.
#[cfg(target_os = "linux")]
pub fn touchpad_debug_from_args() -> bool {
    crate::platform::touchpad_debug_from_args()
}

/// Starts the hook on its own thread (retrying while the OS refuses it).
pub fn spawn(notifier: Notifier) {
    // the thread of the delayed jobs is started here, not by the first press inside a hook
    timers::start();
    crate::config::start_saver();
    // Linux decides once, from the session, which layer runs (docs/developer/WAYLAND_SUPPORT.md): the X11
    // layer is not touched, the Wayland one is added beside it.
    #[cfg(target_os = "linux")]
    {
        if crate::platform::linux::wayland::active() {
            wayland::spawn(notifier);
            return;
        }
    }
    native::spawn(notifier);
}

/// Routes one native event. `replay_drag` re-posts the original drag event to the app; it is
/// called when a press turns out to be a real drag that has to be handed back (macOS only needs it).
pub(crate) fn dispatch(
    state: &Arc<Mutex<Gesture>>,
    notifier: &Notifier,
    ev: Ev,
    replay_drag: &dyn Fn(),
) -> Verdict {
    if PAUSED.load(Ordering::SeqCst) {
        let mut g = lock(state);
        if !matches!(*g, Gesture::Idle) {
            *g = Gesture::Idle;
            drop(g);
            notifier.send(Msg::HidePie);
        }
        return Verdict::Keep;
    }
    match ev {
        Ev::Key { down, code, mods } => {
            if down {
                touch::note_key(); // the typing guard of the trackpad hold
            }
            // Esc while a pie is open locks CursorPie; Esc while a locked trigger is held unlocks it
            if let Some(verdict) = esc_lock::handle(state, notifier, down, code, mods) {
                return verdict;
            }
            // Space while a pie is open may open Settings (Behavior > Trigger)
            if let Some(verdict) = space::handle(state, notifier, down, code, mods) {
                return verdict;
            }
            // the key combination that opens the pie (Behavior > Trigger > Keyboard)
            if let Some(verdict) = key_trigger::handle(state, notifier, down, code, mods) {
                return verdict;
            }
            keyboard::handle_key(notifier, down, code, mods)
        }
        Ev::Mouse { kind, button, pos } => {
            // a click of the left button while a locked trigger is held opens the lock (and the pie)
            if esc_lock::click_unlock(state, notifier, kind, button, pos) {
                return Verdict::Drop;
            }
            let verdict = mouse_verdict(state, notifier, kind, button, pos, replay_drag);
            // the last word: while a pie is open nothing it did not take reaches the app under it
            pie_clicks::filter(state, kind, button, verdict)
        }
    }
}

/// What the paths of the state machine decide for one mouse button event.
fn mouse_verdict(
    state: &Arc<Mutex<Gesture>>,
    notifier: &Notifier,
    kind: Kind,
    button: i64,
    pos: Point,
    replay_drag: &dyn Fn(),
) -> Verdict {
    // the pointer moved while some other button is down: the open pie must still follow it
    if kind == Kind::Drag {
        follow_motion(state, notifier, button, pos);
    }
    // a click while a pie of the keyboard is open chooses the slice under the pointer
    if button == LEFT_BUTTON
        && let Some(v) = key_trigger::click(state, notifier, kind, pos)
    {
        return v;
    }
    // a click while a trackpad pie is open may be the extra click (one more finger)
    if (button == LEFT_BUTTON || button == RIGHT_BUTTON)
        && let Some(v) = touch::extra::handle(state, notifier, kind)
    {
        return v;
    }
    if button == RIGHT_BUTTON {
        return right_click::handle_right(state, notifier, kind);
    }
    // Settings is scanning the mouse: say which button it was and let nothing else happen
    if crate::mouse::is_extra(button) && crate::mouse::scanning() {
        if kind == Kind::Down {
            notifier.send(Msg::ButtonScanned(button));
        }
        return Verdict::Drop;
    }
    if button == SIDE_BACK || button == SIDE_FORWARD {
        return side_buttons::handle_side(state, kind, button, pos);
    }
    let (trigger, flick) = {
        let c = cfg();
        (c.mouse_button(), c.flick)
    };
    if button != trigger {
        if side_buttons::is_mapped(button) {
            return side_buttons::handle_side(state, kind, button, pos);
        }
        return Verdict::Keep;
    }
    trigger::handle(state, notifier, kind, pos, button, flick, replay_drag)
}

/// The pointer moved while a button that is not the trigger was down (a left or right click, or an
/// extra button, made while the pie is open): the open pie of a mouse hold still has to follow it.
///
/// Some layers report every move as a drag of the trigger (X11, Windows, Wayland), and for those
/// this does nothing. macOS reports a move as a drag of the button that is down: once the left or
/// the right button is pressed over the open pie, the moves arrive as `LeftMouseDragged` or
/// `RightMouseDragged`. Those belong to the left and right paths, which only swallow them, so the
/// hover was never updated again and the pie stopped choosing slices until the click was
/// released. The move is now also handed to the trigger path as the drag it is. What happens to the
/// event itself (it is swallowed for the app) is decided by the caller as before.
fn follow_motion(state: &Arc<Mutex<Gesture>>, notifier: &Notifier, button: i64, pos: Point) {
    let (trigger, flick) = {
        let c = cfg();
        (c.mouse_button(), c.flick)
    };
    if button == trigger {
        return; // the trigger path gets this event anyway
    }
    // Only the pie of a mouse hold that is open. A press that is still pending (nothing is open
    // yet) must not read the drag of another button as its own, and a trackpad pie has its own
    // motion. The lock is let go before the trigger path takes it.
    let open = matches!(
        &*lock(state),
        Gesture::ActivePie {
            source: gesture::Source::Mouse,
            ..
        }
    );
    if open {
        let _ = trigger::handle(state, notifier, Kind::Drag, pos, trigger, flick, &|| {});
    }
}

/// Resets everything after the OS disabled the hook (a timeout, or the user): no gesture is in
/// progress any more and the pie is closed.
// The macOS tap calls this when the OS disables its hook, the Windows tap when its watchdog finds
// that Windows dropped the hooks; the tests call it everywhere.
#[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
pub(crate) fn reset(state: &Arc<Mutex<Gesture>>, notifier: &Notifier) {
    *lock(state) = Gesture::Idle;
    touch::extra::clear();
    pie_clicks::clear();
    key_trigger::clear();
    touch::lock::set_held(false);
    touch::ACTIVE.store(false, Ordering::SeqCst);
    SWALLOW_KEY.store(-1, Ordering::SeqCst);
    notifier.send(Msg::HidePie);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::MOD_CMD;
    use std::sync::MutexGuard;
    use std::sync::mpsc;

    /// The statics above are process-wide, so tests that touch them run one at a time.
    fn serial() -> MutexGuard<'static, ()> {
        TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts the factory config in the live one (in memory only) for one test and gives the
    /// person's own back afterwards, even if the test panics.
    struct FactoryConfig(Option<crate::config::Config>);

    impl FactoryConfig {
        fn set() -> Self {
            let own = std::mem::take(&mut *cfg());
            FactoryConfig(Some(own))
        }
    }

    impl Drop for FactoryConfig {
        fn drop(&mut self) {
            if let Some(own) = self.0.take() {
                *cfg() = own;
            }
        }
    }

    /// Sets [`SETTINGS_OPEN`] for one test and clears it afterwards, even if the test panics.
    struct SettingsOpen;

    impl SettingsOpen {
        fn set() -> Self {
            SETTINGS_OPEN.store(true, Ordering::SeqCst);
            SettingsOpen
        }
    }

    impl Drop for SettingsOpen {
        fn drop(&mut self) {
            SETTINGS_OPEN.store(false, Ordering::SeqCst);
        }
    }

    fn notifier() -> (Notifier, mpsc::Receiver<Msg>) {
        let (tx, rx) = mpsc::channel();
        (
            Notifier {
                tx,
                ctx: eframe::egui::Context::default(),
            },
            rx,
        )
    }

    fn idle() -> Arc<Mutex<Gesture>> {
        Arc::new(Mutex::new(Gesture::Idle))
    }

    fn key(down: bool, code: i32, mods: u8) -> Ev {
        Ev::Key { down, code, mods }
    }

    #[test]
    fn keys_pass_through_unless_recording() {
        let _s = serial();
        RECORDING.store(false, Ordering::SeqCst);
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        assert_eq!(
            dispatch(&st, &n, key(true, 6, MOD_CMD), &|| {}),
            Verdict::Keep
        );
        assert_eq!(
            dispatch(&st, &n, key(false, 6, MOD_CMD), &|| {}),
            Verdict::Keep
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn recording_captures_one_key_and_swallows_its_release() {
        let _s = serial();
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
        RECORDING.store(true, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        assert_eq!(
            dispatch(&st, &n, key(true, 6, MOD_CMD), &|| {}),
            Verdict::Drop
        );
        match rx.try_recv() {
            Ok(Msg::KeyCaptured(s)) => assert_eq!((s.key, s.mods), (6, MOD_CMD)),
            _ => panic!("expected the captured shortcut"),
        }
        assert!(!RECORDING.load(Ordering::SeqCst));
        // auto-repeat and the release of that key never reach the app
        assert_eq!(
            dispatch(&st, &n, key(true, 6, MOD_CMD), &|| {}),
            Verdict::Drop
        );
        assert_eq!(
            dispatch(&st, &n, key(false, 6, MOD_CMD), &|| {}),
            Verdict::Drop
        );
        assert_eq!(SWALLOW_KEY.load(Ordering::SeqCst), -1);
        assert_eq!(dispatch(&st, &n, key(true, 6, 0), &|| {}), Verdict::Keep);
    }

    #[test]
    fn recording_keeps_the_order_the_modifiers_were_pressed_in() {
        use crate::keys::{MOD_ALT, MOD_SHIFT};
        let _s = serial();
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
        RECORDING.store(true, Ordering::SeqCst);
        modorder::clear();
        // Cmd, Shift, Opt, then W
        modorder::press(MOD_CMD);
        modorder::press(MOD_SHIFT);
        modorder::press(MOD_ALT);
        let (n, rx) = notifier();
        let st = idle();
        let mods = MOD_CMD | MOD_SHIFT | MOD_ALT;
        assert_eq!(
            dispatch(&st, &n, key(true, 13, mods), &|| {}),
            Verdict::Drop
        );
        match rx.try_recv() {
            Ok(Msg::KeyCaptured(s)) => assert_eq!(
                s.label_for(crate::platform::Os::Mac),
                "Cmd + Shift + Opt + W"
            ),
            _ => panic!("expected the captured shortcut"),
        }
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
        modorder::clear();
    }

    #[test]
    fn plain_escape_cancels_recording() {
        let _s = serial();
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
        RECORDING.store(true, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        assert_eq!(dispatch(&st, &n, key(true, 53, 0), &|| {}), Verdict::Drop);
        assert!(matches!(rx.try_recv(), Ok(Msg::RecordCancelled)));
        SWALLOW_KEY.store(-1, Ordering::SeqCst);
    }

    #[test]
    fn pause_resets_the_gesture_and_passes_everything() {
        let _s = serial();
        PAUSED.store(true, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = Arc::new(Mutex::new(Gesture::InSettings(gesture::Source::Mouse)));
        let ev = Ev::Mouse {
            kind: Kind::Down,
            button: 2,
            pos: Point::new(1.0, 1.0),
        };
        assert_eq!(dispatch(&st, &n, ev, &|| {}), Verdict::Keep);
        assert!(matches!(*lock(&st), Gesture::Idle));
        assert!(matches!(rx.try_recv(), Ok(Msg::HidePie)));
        PAUSED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn buttons_that_are_not_the_trigger_pass_through() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        for button in [0, 5, 9] {
            for kind in [Kind::Down, Kind::Up, Kind::Drag] {
                let ev = Ev::Mouse {
                    kind,
                    button,
                    pos: Point::new(0.0, 0.0),
                };
                assert_eq!(
                    dispatch(&st, &n, ev, &|| {}),
                    Verdict::Keep,
                    "{button} {kind:?}"
                );
            }
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn extra_buttons_are_swallowed_and_reported_only_while_scanning() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        let ev = |kind| Ev::Mouse {
            kind,
            button: 6,
            pos: Point::new(0.0, 0.0),
        };
        let scan = crate::mouse::Scan::start();
        assert_eq!(dispatch(&st, &n, ev(Kind::Down), &|| {}), Verdict::Drop);
        assert!(matches!(rx.try_recv(), Ok(Msg::ButtonScanned(6))));
        // the release and the drag are swallowed too, but only the press is reported
        assert_eq!(dispatch(&st, &n, ev(Kind::Up), &|| {}), Verdict::Drop);
        assert_eq!(dispatch(&st, &n, ev(Kind::Drag), &|| {}), Verdict::Drop);
        assert!(rx.try_recv().is_err());
        // a button that is not an extra one is not part of a scan
        let left = Ev::Mouse {
            kind: Kind::Down,
            button: 0,
            pos: Point::new(0.0, 0.0),
        };
        assert_eq!(dispatch(&st, &n, left, &|| {}), Verdict::Keep);
        drop(scan);
        assert_eq!(dispatch(&st, &n, ev(Kind::Down), &|| {}), Verdict::Keep);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_right_click_without_a_pie_is_a_normal_click() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let (n, _rx) = notifier();
        let st = idle();
        for kind in [Kind::Down, Kind::Up, Kind::Drag] {
            let ev = Ev::Mouse {
                kind,
                button: RIGHT_BUTTON,
                pos: Point::new(0.0, 0.0),
            };
            assert_eq!(dispatch(&st, &n, ev, &|| {}), Verdict::Keep);
        }
    }

    #[test]
    fn reset_closes_the_pie_and_clears_state() {
        let _s = serial();
        SWALLOW_KEY.store(12, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = Arc::new(Mutex::new(Gesture::Passthrough));
        reset(&st, &n);
        assert!(matches!(*lock(&st), Gesture::Idle));
        assert_eq!(SWALLOW_KEY.load(Ordering::SeqCst), -1);
        assert!(matches!(rx.try_recv(), Ok(Msg::HidePie)));
    }

    fn trigger_event(kind: Kind) -> Ev {
        let button = cfg().trigger_button;
        Ev::Mouse {
            kind,
            button,
            pos: Point::new(10.0, 10.0),
        }
    }

    #[test]
    fn moving_with_the_left_or_right_button_down_still_aims_the_open_pie() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let trigger = cfg().trigger_button;
        for button in [LEFT_BUTTON, RIGHT_BUTTON] {
            if button == trigger {
                continue;
            }
            let (n, _rx) = notifier();
            let st = Arc::new(Mutex::new(Gesture::ActivePie {
                id: 1,
                center: Point::new(0.0, 0.0),
                profile: 0,
                path: Vec::new(),
                hover: Some(usize::MAX), // a value no slice can have: any aiming replaces it
                source: gesture::Source::Mouse,
            }));
            // the way a real click goes: the press comes first (the open pie swallows it and
            // remembers it), and only then the moves made with the button down
            let press = Ev::Mouse {
                kind: Kind::Down,
                button,
                pos: Point::new(0.0, 0.0),
            };
            assert_eq!(
                dispatch(&st, &n, press, &|| {}),
                Verdict::Drop,
                "button {button}: the press is swallowed"
            );
            if let Gesture::ActivePie { hover, .. } = &mut *lock(&st) {
                *hover = Some(usize::MAX);
            }
            let ev = Ev::Mouse {
                kind: Kind::Drag,
                button,
                pos: Point::new(0.0, -80.0),
            };
            // the event itself stays swallowed for the app
            assert_eq!(dispatch(&st, &n, ev, &|| {}), Verdict::Drop);
            let hover = match &*lock(&st) {
                Gesture::ActivePie { hover, .. } => *hover,
                _ => panic!("the pie closed"),
            };
            assert_ne!(
                hover,
                Some(usize::MAX),
                "button {button}: the pie did not follow"
            );
            // and the click ends with its release, which leaves no swallowed press behind
            let release = Ev::Mouse {
                kind: Kind::Up,
                button,
                pos: Point::new(0.0, -80.0),
            };
            assert_eq!(dispatch(&st, &n, release, &|| {}), Verdict::Drop);
            pie_clicks::clear();
        }
    }

    #[test]
    fn a_drag_of_another_button_is_not_the_pointer_of_a_pie_that_is_not_open() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let (n, rx) = notifier();
        let st = idle();
        let ev = Ev::Mouse {
            kind: Kind::Drag,
            button: LEFT_BUTTON,
            pos: Point::new(5.0, 5.0),
        };
        assert_eq!(dispatch(&st, &n, ev, &|| {}), Verdict::Keep);
        assert!(matches!(*lock(&st), Gesture::Idle));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_press_while_settings_is_open_starts_no_gesture_and_runs_nothing() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let _factory = FactoryConfig::set();
        let _open = SettingsOpen::set();
        let (n, rx) = notifier();
        let st = idle();

        // the press is swallowed with its whole gesture, but only says why nothing happens
        assert_eq!(
            dispatch(&st, &n, trigger_event(Kind::Down), &|| {}),
            Verdict::Drop
        );
        assert!(matches!(*lock(&st), Gesture::InSettings(_)));
        assert!(matches!(rx.try_recv(), Ok(Msg::PieBlocked { .. })));
        assert_eq!(
            dispatch(&st, &n, trigger_event(Kind::Drag), &|| {}),
            Verdict::Drop
        );
        // no hold timer was started: wait past the default pie hold and check nothing opened
        let hold_ms = cfg().pie_hold_ms;
        std::thread::sleep(std::time::Duration::from_millis(hold_ms + 100));
        assert!(matches!(*lock(&st), Gesture::InSettings(_)));
        assert!(rx.try_recv().is_err(), "no Warm, no ShowPie, nothing");
        assert_eq!(
            dispatch(&st, &n, trigger_event(Kind::Up), &|| {}),
            Verdict::Drop
        );
        assert!(matches!(*lock(&st), Gesture::Idle));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn the_pie_works_again_once_settings_is_closed() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let _factory = FactoryConfig::set();
        {
            let _open = SettingsOpen::set();
            let (n, _rx) = notifier();
            let st = idle();
            dispatch(&st, &n, trigger_event(Kind::Down), &|| {});
            dispatch(&st, &n, trigger_event(Kind::Up), &|| {});
        }
        let (n, rx) = notifier();
        let st = idle();
        assert_eq!(
            dispatch(&st, &n, trigger_event(Kind::Down), &|| {}),
            Verdict::Drop
        );
        assert!(matches!(*lock(&st), Gesture::Pending { .. }));
        assert!(matches!(rx.try_recv(), Ok(Msg::Warm { .. })));
    }

    #[test]
    fn with_the_mouse_trigger_off_the_trigger_button_goes_to_the_app() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let _factory = FactoryConfig::set();
        cfg().mouse_trigger = false;
        let (n, rx) = notifier();
        let st = idle();
        for kind in [Kind::Down, Kind::Drag, Kind::Up] {
            assert_eq!(
                dispatch(&st, &n, trigger_event(kind), &|| {}),
                Verdict::Keep,
                "{kind:?}"
            );
        }
        assert!(matches!(*lock(&st), Gesture::Idle), "no hold is ever armed");
        assert!(rx.try_recv().is_err(), "nothing warms up and no pie opens");
    }

    #[test]
    fn side_buttons_send_no_action_while_settings_is_open() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        let _open = SettingsOpen::set();
        let (n, rx) = notifier();
        let st = idle();
        for button in [SIDE_BACK, SIDE_FORWARD] {
            for kind in [Kind::Down, Kind::Drag, Kind::Up] {
                let ev = Ev::Mouse {
                    kind,
                    button,
                    pos: Point::new(0.0, 0.0),
                };
                assert_eq!(
                    dispatch(&st, &n, ev, &|| {}),
                    Verdict::Keep,
                    "{button} {kind:?}"
                );
            }
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_pie_that_was_open_when_settings_opened_runs_nothing_on_release() {
        let _s = serial();
        PAUSED.store(false, Ordering::SeqCst);
        // the live config is the one of the person who runs the test: the factory one has mode
        // slices, a config of their own may have none
        let _factory = FactoryConfig::set();
        // one lock at a time: the config mutex is not reentrant
        let (button, size, count, before) = {
            let c = cfg();
            (
                c.trigger_button,
                c.pie_size,
                c.profiles[0].items.len(),
                c.profiles[0].active.clone(),
            )
        };
        // a point over a Mode slice other than the active one: picking it would change the mode
        let pick = (0..count)
            .find(|&i| resolve::is_mode(0, &[], i) && before != vec![i])
            .expect("a mode slice that is not the active one");
        let center = Point::new(100.0, 100.0);
        let inner = crate::geometry::pie_inner(size);
        let target = (0..360)
            .map(|deg| {
                let a = f64::from(deg).to_radians();
                let r = f64::from(inner) + 20.0;
                Point::new(center.x + r * a.cos(), center.y + r * a.sin())
            })
            .find(|&p| crate::geometry::slice_at(center, p, count, inner) == Some(pick))
            .expect("a point over that slice");

        let _open = SettingsOpen::set();
        let (n, rx) = notifier();
        let st = Arc::new(Mutex::new(Gesture::ActivePie {
            id: 1,
            center,
            profile: 0,
            path: Vec::new(),
            hover: None,
            source: gesture::Source::Mouse,
        }));
        let up = Ev::Mouse {
            kind: Kind::Up,
            button,
            pos: target,
        };
        assert_eq!(dispatch(&st, &n, up, &|| {}), Verdict::Drop);
        assert!(matches!(*lock(&st), Gesture::Idle));
        assert!(matches!(rx.try_recv(), Ok(Msg::HidePie)));
        let after = cfg().profiles[0].active.clone();
        cfg().profiles[0].active = before.clone(); // put the live config back either way (in memory only)
        assert_eq!(
            after, before,
            "the slice must not be applied while Settings is open"
        );
    }
}
