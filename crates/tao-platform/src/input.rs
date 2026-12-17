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
pub fn can_simulate_paste() -> bool {
    let trusted = is_accessibility_trusted();
    let secure_input = unsafe { IsSecureEventInputEnabled() != 0 };
    trusted && !secure_input
}

#[cfg(not(target_os = "macos"))]
pub fn can_simulate_paste() -> bool {
    false
}

/// Send Command+V to a target process. Callers should verify `can_simulate_paste()`
/// beforehand and fall back to copy-only when unavailable.
#[cfg(target_os = "macos")]
pub fn paste_into_pid(pid: i32) {
    const V_KEY: u16 = 9;

    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else {
        return;
    };
    let source_up = source.clone();

    if let Ok(down) = CGEvent::new_keyboard_event(source, V_KEY, true) {
        down.set_flags(CGEventFlags::CGEventFlagCommand);
        down.post_to_pid(pid);
    }

    std::thread::sleep(Duration::from_millis(15));

    if let Ok(up) = CGEvent::new_keyboard_event(source_up, V_KEY, false) {
        up.set_flags(CGEventFlags::CGEventFlagCommand);
        up.post_to_pid(pid);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn paste_into_pid(_pid: i32) {}
