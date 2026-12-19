#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
use core_graphics::event::{CGEvent, CGEventFlags};
#[cfg(target_os = "macos")]
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    // macOS `Boolean` is an unsigned char.
    fn AXIsProcessTrusted() -> u8;
}

#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether macOS Accessibility permission has been granted to this process.
#[cfg(target_os = "macos")]
pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

#[cfg(not(target_os = "macos"))]
pub fn is_accessibility_trusted() -> bool {
    false
}

/// Whether Accessibility is granted and Secure Event Input is not active.
#[cfg(target_os = "macos")]
fn can_simulate_paste() -> bool {
    let trusted = is_accessibility_trusted();
    let secure_input = unsafe { IsSecureEventInputEnabled() != 0 };
    trusted && !secure_input
}

/// Called on a blocking worker after the panel has hidden. A timeout or a
/// newer copy leaves the clipboard alone and sends no keystrokes.
#[cfg(target_os = "macos")]
pub fn paste_into_pid(pid: i32, change: isize) {
    const V_KEY: u16 = 9;

    if !can_simulate_paste()
        || !wait_for_focus(pid, crate::frontmost_pid, Duration::from_millis(350))
    {
        return;
    }
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else {
        return;
    };
    let (Ok(down), Ok(up)) = (
        CGEvent::new_keyboard_event(source.clone(), V_KEY, true),
        CGEvent::new_keyboard_event(source, V_KEY, false),
    ) else {
        return;
    };
    if crate::clipboard_change_count() != change
        || !can_simulate_paste()
        || crate::frontmost_pid() != Some(pid)
    {
        return;
    }
    down.set_flags(CGEventFlags::CGEventFlagCommand);
    up.set_flags(CGEventFlags::CGEventFlagCommand);
    down.post_to_pid(pid);
    std::thread::sleep(Duration::from_millis(15));
    up.post_to_pid(pid);
}

#[cfg(target_os = "macos")]
fn wait_for_focus(pid: i32, mut frontmost: impl FnMut() -> Option<i32>, timeout: Duration) -> bool {
    let start = std::time::Instant::now();
    while frontmost() != Some(pid) {
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

#[cfg(not(target_os = "macos"))]
pub fn paste_into_pid(_pid: i32, _change: isize) {}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn paste_requires_the_requested_foreground_process() {
    assert!(!wait_for_focus(7, || Some(9), Duration::ZERO));
    assert!(!wait_for_focus(7, || None, Duration::ZERO));
    let mut states = [None, Some(7)].into_iter();
    assert!(wait_for_focus(
        7,
        || states.next().flatten(),
        Duration::from_secs(1)
    ));
}
