//! The frame of the one native window: makes it truly frameless, so nothing but what egui paints
//! is visible (no white box, no border, no shadow).
//!
//! winit builds every window from `WS_CAPTION | WS_BORDER` (plus `WS_EX_WINDOWEDGE`) and only
//! *hides* the title bar for `with_decorations(false)`, by answering `WM_NCCALCSIZE` with "the
//! client area is the whole window". The styles stay, so the DWM still treats the window as a
//! framed one: it draws its 1 px border (Windows 11) and shadow around it, and fills the frame with
//! the inactive-caption color, which is white. The pie window is never activated, so it always
//! looks like that. winit also writes the styles again from its own flags on every
//! visibility / click-through / window-level change, which is why [`clear_window_frame`] is
//! idempotent and is called on every frame (see `docs/developer/UI_DESIGN.md`, "Transparent window on Windows").

use super::util::{frameless_ex_style, frameless_style, frameless_styles};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmEnableBlurBehindWindow,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongW,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, STYLESTRUCT,
    SW_RESTORE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowLongW, SetWindowPos, ShowWindow, WM_NCCALCSIZE, WM_NCDESTROY,
    WM_NCPAINT, WM_STYLECHANGING,
};

/// Id of our subclass (any value; it only has to be the same for install and removal).
const SUBCLASS_ID: usize = 0x0C0F_FEE0;

/// Runs before winit's window procedure.
///
/// * `WM_STYLECHANGING` arrives *before* `SetWindowLong` applies a new style, and the style it
///   carries can still be changed. winit rewrites the styles from its own flags on every show /
///   hide / click-through change and puts the caption back; fixing it here means the window is
///   **never** framed, not even for the moment between winit's write and the per-frame fix (that
///   moment was the old-style white window flashing up when the pie opens).
/// * `WM_NCCALCSIZE` is answered here, so winit's 1 px top strip (undecorated shadow) never exists.
/// * `WM_NCPAINT` is swallowed so the non-client area is never painted (there is none left, but
///   this also covers the first paint after a style change: the thin white line at the top).
unsafe extern "system" fn frameless_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_STYLECHANGING if lparam != 0 => {
            // SAFETY: for this message `lparam` points to a STYLESTRUCT owned by the sender.
            let ss = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            match wparam as i32 {
                GWL_STYLE => ss.styleNew = frameless_style(ss.styleNew),
                GWL_EXSTYLE => ss.styleNew = frameless_ex_style(ss.styleNew),
                _ => {}
            }
        }
        // The client area is the whole window, always. egui-winit asks winit for the "undecorated
        // shadow" of every borderless window, and winit then answers WM_NCCALCSIZE by pushing the
        // client area down by 1 px, which leaves a 1 px strip at the top that the DWM paints
        // white: the thin line above the pie / Settings. Returning 0 keeps the rectangle as is.
        WM_NCCALCSIZE if wparam != 0 => return 0,
        WM_NCPAINT => return 0,
        WM_NCDESTROY => {
            // SAFETY: removing our own subclass while the window is being destroyed.
            unsafe { RemoveWindowSubclass(hwnd, Some(frameless_proc), SUBCLASS_ID) };
        }
        _ => {}
    }
    // SAFETY: passes the message on down the subclass chain, to winit's procedure.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The window the DWM attributes were last applied to (they stay on the window, so once is enough).
static DWM_DONE: AtomicIsize = AtomicIsize::new(0);

/// Whether the window should not take the focus when it is shown. It is the state of the window
/// **unless** an interactive card is on it (a panel that takes the keyboard, Settings, the welcome
/// window): the pie and the notice never take the focus, as on macOS and Linux, and winit already
/// builds the window that way (`with_active(false)`). See [`set_window_passive`].
static PASSIVE: AtomicBool = AtomicBool::new(true);

/// The pie and the notice of an action (`ui::hud`) must not take the keyboard from the app the
/// action is for, so the window has `WS_EX_NOACTIVATE`: a window that is shown without being
/// activated. Only a card that is for typing and clicking (a panel, Settings, the welcome window)
/// turns it off with `set_window_passive(false)`, and whatever ends it turns it on again.
///
/// It used to be off for everything but the notice, so the first panel or Settings left the window
/// activatable for good, and every pie after it was shown (and activated, taking the foreground)
/// like a card. Applied at once to the window the frame code has seen, and
/// again by every `clear_window_frame` (winit rewrites the styles when it shows or hides the window).
pub fn set_window_passive(on: bool) {
    PASSIVE.store(on, Ordering::Relaxed);
    let handle = DWM_DONE.load(Ordering::Relaxed);
    if handle != 0 {
        apply_passive(handle as HWND);
    }
}

/// Sets or clears `WS_EX_NOACTIVATE` on `hwnd` to match [`PASSIVE`].
fn apply_passive(hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE;
    // SAFETY: only reads and writes the extended style of a window of this process, after IsWindow.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let want = if PASSIVE.load(Ordering::Relaxed) {
            ex | WS_EX_NOACTIVATE
        } else {
            ex & !WS_EX_NOACTIVATE
        };
        if want != ex {
            SetWindowLongW(hwnd, GWL_EXSTYLE, want as i32);
            diag::log!(
                "win",
                "passive_style",
                noactivate = want & WS_EX_NOACTIVATE != 0
            );
        }
    }
}

/// Whether [`prime_first_show`] has already run (or is not yet due: the window was not visible
/// the first time it was tried, and it is retried on a later frame).
static PRIMED_ONCE: AtomicBool = AtomicBool::new(false);

/// Works around a DWM quirk seen on Windows 11: a transparent, blur-behind, `WS_EX_NOACTIVATE`
/// window that has never once been the foreground window can stay fully uncomposited (nothing of
/// what egui paints ever reaches the screen) even while it is otherwise shown normally and fully
/// functional (hit-testing and input keep working, since those do not depend on compositing).
///
/// The pie is `WS_EX_NOACTIVATE` from its very first appearance (see [`PASSIVE`]) and so never
/// goes through a real activation; Settings briefly clears `WS_EX_NOACTIVATE` and becomes the
/// foreground window, and people who happened to open Settings once found that this "fixed" the
/// pie from then on, every time. So on the first time ever the window is visible, take the
/// foreground for a moment (whatever style the window has) and give it back at once with the
/// same `AttachThreadInput` dance [`take_pending_raise`] uses, instead of waiting for the person
/// to find Settings by chance.
///
/// Runs once per process; logged, so a future report can confirm whether it was still needed.
fn prime_first_show(hwnd: HWND) {
    if PRIMED_ONCE.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: `hwnd` was checked with IsWindow by the caller; the calls only read or change
    // foreground/focus state, which is process-wide, not memory-unsafe.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return; // not shown yet: try again next frame, do not mark this done
        }
        let previous = GetForegroundWindow();
        if !previous.is_null() && IsHungAppWindow(previous) != 0 {
            return; // taking the focus from a hung program can freeze us: try a later frame
        }
        PRIMED_ONCE.store(true, Ordering::Relaxed);
        if previous == hwnd {
            return; // already the foreground window somehow: nothing to prime
        }
        let attached = attach_input(previous);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if !previous.is_null() {
            SetForegroundWindow(previous);
        }
        detach_input(attached);
        diag::log!(
            "win",
            "prime_first_show",
            had_previous = !previous.is_null()
        );
    }
}

/// Whether the window in front belongs to this program, for the diagnostic log: a press of the
/// trigger that finds CursorPie's own window in front (a panel that kept the focus) is not an
/// ordinary one. Reads one handle and one process id; never waits for another thread.
pub fn foreground_is_own() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // SAFETY: plain queries; `pid` is a valid out-pointer.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        pid == GetCurrentProcessId()
    }
}

/// Shares this thread's input state with the thread of `front`, the window in front, which is what
/// lets a process take the foreground. Returns both thread ids when attached, for [`detach_input`].
/// Never attaches to a program that stopped responding (see `platform::may_attach_input`).
pub(super) fn attach_input(front: HWND) -> Option<(u32, u32)> {
    if front.is_null() {
        return None;
    }
    // SAFETY: plain queries and an attachment that the caller undoes; a stale handle only makes
    // the calls fail.
    unsafe {
        let theirs = GetWindowThreadProcessId(front, std::ptr::null_mut());
        let me = GetCurrentThreadId();
        let hung = IsHungAppWindow(front) != 0;
        (crate::platform::may_attach_input(theirs, me, hung)
            && AttachThreadInput(me, theirs, 1) != 0)
            .then_some((me, theirs))
    }
}

/// Undoes [`attach_input`].
pub(super) fn detach_input(attached: Option<(u32, u32)>) {
    if let Some((me, theirs)) = attached {
        // SAFETY: detaches the two threads attached a moment ago.
        unsafe { AttachThreadInput(me, theirs, 0) };
    }
}

/// Removes the frame of the window `handle` (an `HWND`; 0 is ignored).
///
/// * the frame styles are stripped and the window becomes a plain `WS_POPUP`, which is what the
///   DWM treats as "nothing to decorate" (the same state GLFW's transparent framebuffer uses);
/// * once per window: no border color, no rounded corners (Windows 11), and the empty blur region
///   that makes the OpenGL alpha channel show through (winit sets it too; this only re-asserts it).
///
/// Cheap when there is nothing to do (two style reads), so it can run on every frame.
pub fn clear_window_frame(handle: isize) {
    if handle == 0 {
        return;
    }
    let hwnd = handle as HWND;
    // SAFETY: `hwnd` is checked with IsWindow; every call only reads or sets window state, and the
    // out-pointers (`pvattribute`, the blur struct) are valid for the duration of each call.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let style_ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if let Some((style, style_ex)) = frameless_styles(style, style_ex) {
            SetWindowLongW(hwnd, GWL_STYLE, style as i32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, style_ex as i32);
            // the new styles only take effect after a "frame changed" notification; the window
            // keeps its position, size, stacking and focus
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        apply_passive(hwnd);
        take_pending_raise(hwnd);
        prime_first_show(hwnd);
        if DWM_DONE.swap(handle, Ordering::Relaxed) != handle {
            // keeps the frame away for good (see `frameless_proc`); the window belongs to the UI
            // thread, which is the thread that calls this
            SetWindowSubclass(hwnd, Some(frameless_proc), SUBCLASS_ID, 0);
            // Windows 11 only: Windows 10 rejects these attributes, which is fine
            let color: u32 = DWMWA_COLOR_NONE;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const color).cast(),
                size_of::<u32>() as u32,
            );
            let corners: i32 = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corners).cast(),
                size_of::<i32>() as u32,
            );
            // an empty region = no blur, but the window composes with its alpha channel
            let region = CreateRectRgn(0, 0, -1, -1);
            let blur = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: 1,
                hRgnBlur: region,
                fTransitionOnMaximized: 0,
            };
            DwmEnableBlurBehindWindow(hwnd, &blur);
            DeleteObject(region);
        }
    }
}

/// The window is `WS_EX_TOPMOST` (see `clear_window_frame`), which is drawn over a full-screen window.
pub fn keep_over_full_screen(_over: bool) {}

/// Windows keeps the position a hidden window was given.
pub fn window_manager_may_recenter() -> bool {
    false
}

/// Only Hyprland places the window through the compositor.
pub fn place_window_center(_top_left: (f64, f64), _size: (f64, f64)) -> bool {
    false
}
/// Nothing is being placed.
pub fn window_placement_pending() -> bool {
    false
}
/// A window is placed in the same points the pointer is in.
pub fn window_point(x: f64, y: f64) -> (f64, f64) {
    (x, y)
}

/// The pie is drawn in the same points the pointer moves in.
pub fn window_scale(_x: f64, _y: f64) -> f64 {
    1.0
}

/// How long a request to raise the window stays valid. A request made while the window is still
/// hidden (Settings is being shown) waits for it to appear; one that never gets the chance is
/// dropped, so it cannot bring Settings forward long after the person asked for something else.
const RAISE_WAIT: Duration = Duration::from_millis(600);

/// When the pending request to bring the window forward runs out (`None` = nothing pending).
static RAISE_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Asks for the window to be brought in front of everything, without the toolkit's focus request.
///
/// winit's `focus_window` takes the foreground by injecting an Alt key press and release (the
/// classic trick to get past `SetForegroundWindow`'s restrictions). The target of that Alt tap is
/// the window that is in front when the next click arrives, and Windows treats the click as the end
/// of a menu activation: it is eaten. After Settings had been opened (or raised by a press of the
/// trigger while it was behind another window), the first click, and with it the first hold of the
/// pie, did nothing, and only the second one worked.
///
/// So on Windows the UI does not send `ViewportCommand::Focus`; it calls this instead. The request
/// is carried out by the next frame (`clear_window_frame`, which runs even while the window is
/// hidden), once the window is on screen, with `SetForegroundWindow` and no injected key.
pub fn raise_own_window() {
    if let Ok(mut until) = RAISE_UNTIL.lock() {
        *until = Some(Instant::now() + RAISE_WAIT);
    }
}

/// Carries out a pending [`raise_own_window`] as soon as the window is visible.
fn take_pending_raise(hwnd: HWND) {
    let Ok(mut until) = RAISE_UNTIL.lock() else {
        return;
    };
    let Some(deadline) = *until else {
        return;
    };
    // SAFETY: `hwnd` was checked with IsWindow by the caller; the calls only change window state.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            if Instant::now() >= deadline {
                *until = None;
            }
            return; // not on screen yet: ask again next frame
        }
        *until = None;
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        diag::log!("win", "raise_own", already_front = fg == hwnd);
        if fg == hwnd {
            return;
        }
        // a process may only take the foreground while it shares input state with the window in
        // front: attach to its thread for the duration of the call (no synthetic key needed)
        let attached = attach_input(fg);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        detach_input(attached);
    }
}

/// winit's own choice of window system stays: there is only one on this OS.
pub fn event_loop_builder_hook() -> Option<eframe::EventLoopBuilderHook> {
    None
}
