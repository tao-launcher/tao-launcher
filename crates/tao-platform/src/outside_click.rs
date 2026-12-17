//! Active-while-visible global mouse-down monitor for detecting clicks outside
//! Tao's non-activating macOS panel (e.g., empty desktop, Dock, menu bar, or
//! another application window) without requiring Accessibility permissions.

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSEvent, NSEventMask};

    thread_local! {
        static OUTSIDE_CLICK_MONITOR: RefCell<Option<Retained<AnyObject>>> =
            const { RefCell::new(None) };
    }

    /// Install (or replace) a global mouse-down monitor on the AppKit main thread.
    ///
    /// AppKit delivers only mouse-down events targeting other applications or the
    /// desktop, passing the current global screen mouse location `(x, y)` in Cocoa
    /// screen points (origin at bottom-left of the primary display — the same
    /// coordinate space as `NSWindow::frame`).
    ///
    /// Does not require macOS Accessibility or Input Monitoring permissions.
    pub fn install_outside_click_monitor<F>(on_click: F)
    where
        F: Fn(f64, f64) + 'static,
    {
        if MainThreadMarker::new().is_none() {
            return;
        }

        remove_outside_click_monitor();

        let mask =
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;

        let block = RcBlock::new(move |_event: NonNull<NSEvent>| {
            let location = NSEvent::mouseLocation();
            on_click(location.x, location.y);
        });

        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block);
        OUTSIDE_CLICK_MONITOR.with(|slot| {
            *slot.borrow_mut() = monitor;
        });
    }

    /// Remove any currently installed global mouse-down monitor on the main thread.
    pub fn remove_outside_click_monitor() {
        if MainThreadMarker::new().is_none() {
            return;
        }

        let monitor = OUTSIDE_CLICK_MONITOR.with(|slot| slot.borrow_mut().take());
        if let Some(monitor) = monitor {
            // SAFETY: `monitor` was returned by `NSEvent::addGlobalMonitorForEventsMatchingMask_handler`
            // on the main thread and is removed at most once here.
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::{install_outside_click_monitor, remove_outside_click_monitor};

#[cfg(not(target_os = "macos"))]
pub fn install_outside_click_monitor<F>(_on_click: F)
where
    F: Fn(f64, f64) + 'static,
{
}

#[cfg(not(target_os = "macos"))]
pub fn remove_outside_click_monitor() {}
