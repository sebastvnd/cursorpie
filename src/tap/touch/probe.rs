//! Is there a trackpad? A look at the system that starts nothing.
//!
//! The touch source of every OS idles until `touch_trigger` is on, and only a running source knows
//! whether a trackpad exists. This module answers the question without starting it, with a count
//! that needs neither the private framework (macOS), nor a Raw Input registration (Windows), nor
//! permission to read `/dev/input` (Linux):
//!
//! | OS | What is asked | Needs |
//! |---|---|---|
//! | Windows | the Raw Input device list, the same precision-touchpad test the source uses | nothing, no registration |
//! | Linux | `/proc/bus/input/devices` (readable by everyone), the same parser the source uses | nothing, not the `input` group |
//! | macOS | `ioreg` for the trackpad classes of the I/O registry | nothing, the private framework stays unloaded |
//!
//! The count is what a **scan** (the button of the Trackpad panel, "Detect again" of the Mouse
//! panel) and the welcome guide use, to say whether a trackpad is there and to offer the keyboard
//! trigger first on a laptop.
//!
//! The trackpad hold is **off by default and stays off until the person turns it on** (the switch in
//! Settings, the Trackpad card of the welcome guide, or the scan button). A finger resting on a
//! trackpad is common, and many laptop users prefer a key combination to a hold, so CursorPie no
//! longer switches the hold on by itself when it finds a trackpad (it did so up to 0.10.0).

use std::sync::atomic::{AtomicUsize, Ordering};

/// "No scan yet" in [`LAST`].
const NEVER: usize = usize::MAX;
/// What the last scan counted.
static LAST: AtomicUsize = AtomicUsize::new(NEVER);

/// How many objects of class `class` an `ioreg -r -c <class>` listing shows. Pure, so it is unit
/// tested on every OS. A registry entry is a line like
/// `+-o AppleMultitouchTrackpad  <class AppleMultitouchTrackpad, id 0x1000003a5, registered, ...>`.
#[allow(dead_code)] // read by the macOS backend (and by tests)
pub(crate) fn count_ioreg(listing: &str, class: &str) -> usize {
    let tag = format!("<class {class},");
    listing
        .lines()
        .filter(|l| l.contains("+-o ") && l.contains(&tag))
        .count()
}

/// How many trackpads the system lists right now. Starts nothing, loads nothing private.
pub fn probe() -> usize {
    crate::platform::probe_trackpads()
}

/// Looks for trackpads now and remembers the answer for Settings ([`last_scan`]).
pub fn scan() -> usize {
    let n = probe();
    LAST.store(n, Ordering::SeqCst);
    diag::log!("touch", "scan", trackpads = n);
    n
}

/// What the last [`scan`] counted; `None` before the first one.
pub fn last_scan() -> Option<usize> {
    match LAST.load(Ordering::SeqCst) {
        NEVER => None,
        n => Some(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioreg_listings_are_counted_by_class() {
        let one = "+-o AppleMultitouchTrackpad  <class AppleMultitouchTrackpad, id 0x1000003a5, registered, matched, active, busy 0 (0 ms), retain 8>\n    {\n      \"Built-In\" = Yes\n    }\n";
        assert_eq!(count_ioreg(one, "AppleMultitouchTrackpad"), 1);
        assert_eq!(count_ioreg(one, "BNBTrackpadDevice"), 0);
        let two = format!("{one}\n{}", one.replace("0x1000003a5", "0x1000004b7"));
        assert_eq!(count_ioreg(&two, "AppleMultitouchTrackpad"), 2);
        assert_eq!(count_ioreg("", "AppleMultitouchTrackpad"), 0);
        // a property that only mentions the class is not an entry of the registry
        let prop = "    \"IOClass\" = \"<class AppleMultitouchTrackpad,\"\n";
        assert_eq!(count_ioreg(prop, "AppleMultitouchTrackpad"), 0);
    }

    #[test]
    fn a_scan_is_remembered_for_settings() {
        let n = scan();
        assert_eq!(last_scan(), Some(n));
    }
}
