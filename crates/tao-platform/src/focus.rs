#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

/// Return the PID of the currently frontmost application, excluding this process.
#[cfg(target_os = "macos")]
pub fn frontmost_pid() -> Option<i32> {
    objc2::rc::autoreleasepool(|_| {
        let pid = NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .processIdentifier();
        (pid > 0 && pid != std::process::id() as i32).then_some(pid)
    })
}

#[cfg(not(target_os = "macos"))]
pub fn frontmost_pid() -> Option<i32> {
    None
}

/// Activate a running application by PID. Must be called on the AppKit main thread.
#[cfg(target_os = "macos")]
pub fn activate_pid(pid: i32) {
    if pid <= 0 {
        return;
    }
    if let Some(application) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        let _ = application.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

#[cfg(not(target_os = "macos"))]
pub fn activate_pid(_pid: i32) {}
