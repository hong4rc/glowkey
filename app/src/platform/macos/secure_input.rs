//! Secure Keyboard Entry: the one way GlowKey stops working that the tap health
//! check cannot see.
//!
//! While any application holds secure input (a focused password field, a
//! terminal's "Secure Keyboard Entry" option, or an app that turned it on and
//! never turned it off), macOS stops passing keystrokes to event taps like ours.
//! It does so system-wide, not only in the application holding it. The tap
//! stays enabled and the permission stays granted, so every signal the health
//! check reads says "healthy": no log line, and the menu bar keeps showing `V`
//! while every key reaches the document as plain Latin. To the user that is
//! "Vietnamese turned itself off, sometimes".
//!
//! So this asks the system directly, from the same idle tick as the health
//! check, logs who holds it when it starts and when it ends, and makes the menu
//! bar say so. Keys arriving at the tap prove it has ended, which covers the
//! seconds before the next idle tick.

use std::cell::RefCell;
use std::ffi::c_void;

use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::{CFNumber, CFString, CFType};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    /// Whether any process currently holds secure event input. A read of the
    /// session's state, cheaper than the `CGEventTapIsEnabled` round-trip the
    /// health check already makes on the same tick.
    fn IsSecureEventInputEnabled() -> u8;
}

thread_local! {
    /// Who holds secure input, while it is held, as the log and the menu name
    /// them. Main-thread only: the tap callback, the health timer and the menu
    /// all run on the main run loop.
    static HOLDER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The application holding secure input, by name, while it blocks GlowKey.
#[must_use]
pub fn holder() -> Option<String> {
    HOLDER.with(|slot| slot.borrow().clone())
}

/// What changed on this check, for the caller to act on.
pub(super) enum Change {
    None,
    /// Secure input began; keystrokes no longer reach the tap.
    Started,
    /// Secure input ended; keys typed meanwhile bypassed the engine.
    Ended,
}

/// Asks the system whether secure input is held, and records the transition.
/// Called from the idle health tick, never from the keystroke path.
pub(super) fn poll() -> Change {
    // SAFETY: a plain query with no arguments.
    let held = unsafe { IsSecureEventInputEnabled() } != 0;
    let was_held = HOLDER.with(|slot| slot.borrow().is_some());
    match (held, was_held) {
        (true, false) => {
            let (name, detail) = describe_holder();
            crate::log::log(&format!(
                "SECURE INPUT on — held by {detail}; macOS passes GlowKey no keystrokes \
                 until it lets go, so Vietnamese is off everywhere"
            ));
            HOLDER.with(|slot| *slot.borrow_mut() = Some(name));
            Change::Started
        }
        (false, true) => {
            end("released");
            Change::Ended
        }
        _ => Change::None,
    }
}

/// Called by the tap for every keystroke it receives. A keystroke reaching the
/// tap proves secure input has ended, so this ends it without waiting for the
/// next idle tick. Returns whether it had been held, in which case the caller
/// must flush. One thread-local read per keystroke otherwise.
pub(super) fn keystroke_arrived() -> bool {
    if HOLDER.with(|slot| slot.borrow().is_none()) {
        return false;
    }
    end("released (a keystroke reached the tap)");
    true
}

fn end(how: &str) {
    HOLDER.with(|slot| *slot.borrow_mut() = None);
    crate::log::log(&format!(
        "SECURE INPUT {how} — keystrokes reach GlowKey again"
    ));
}

/// The process holding secure input, as `(name for the menu, detail for the
/// log)`: `("iTerm2", "iTerm2 (com.googlecode.iterm2, pid 812)")`, as far as the
/// system will say. Only asked on the transition, so its window-server
/// round-trip happens once per episode, not once per tick.
fn describe_holder() -> (String, String) {
    let Some(pid) = holder_pid() else {
        let unknown = "an application macOS does not name".to_string();
        return (unknown.clone(), unknown);
    };
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
    let name = app
        .as_ref()
        .and_then(|app| app.localizedName())
        .map(|name| name.to_string());
    let bundle = app
        .as_ref()
        .and_then(|app| app.bundleIdentifier())
        .map(|id| id.to_string());
    let detail = match (&name, &bundle) {
        (Some(name), Some(bundle)) => format!("{name} ({bundle}, pid {pid})"),
        (Some(name), None) => format!("{name} (pid {pid})"),
        (None, Some(bundle)) => format!("{bundle} (pid {pid})"),
        (None, None) => format!("pid {pid}"),
    };
    (
        name.or(bundle).unwrap_or_else(|| format!("pid {pid}")),
        detail,
    )
}

/// The process id the window server records for the secure input holder, under
/// the session dictionary's `kCGSSessionSecureInputPID` key, the same value
/// `ioreg -l | grep SecureInput` shows.
fn holder_pid() -> Option<i32> {
    let session = CGSessionCopyCurrentDictionary()?;
    let key = CFString::from_static_str("kCGSSessionSecureInputPID");
    let key_ptr: *const CFString = &*key;
    // SAFETY: a valid CFString key; the value is borrowed from `session`, which
    // outlives every use of it below.
    let value = unsafe { session.value(key_ptr.cast::<c_void>()) };
    // SAFETY: a non-null value in a CF dictionary is a CF object.
    let value = unsafe { value.cast::<CFType>().as_ref() }?;
    let pid = value.downcast_ref::<CFNumber>()?.as_i32()?;
    (pid > 0).then_some(pid)
}
