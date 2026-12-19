use std::sync::atomic::{AtomicU64, Ordering};

use tao_platform::{activate_pid, install_outside_click_monitor, remove_outside_click_monitor};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow, Window,
    window::{Effect, EffectState, EffectsBuilder},
};
use tauri_nspanel::{
    CollectionBehavior, ManagerExt as PanelManagerExt, PanelLevel, StyleMask, WebviewWindowExt,
    tauri_panel,
};

use crate::state::{AppState, FocusState, PanelState};

const PANEL_WIDTH: f64 = 760.0;
const MIN_PANEL_HEIGHT: f64 = 156.0;
const MAX_PANEL_HEIGHT: f64 = 640.0;
const DEFAULT_PANEL_SIZE: PhysicalSize<u32> = PhysicalSize::new(760, 520);
const PANEL_CORNER_RADIUS: f64 = 16.0;

static OUTSIDE_CLICK_GENERATION: AtomicU64 = AtomicU64::new(0);

tauri_panel! {
    panel!(LauncherPanel {
        config: {
            can_become_key_window: true,
            can_become_main_window: false,
            is_floating_panel: true
        }
    })
}

pub fn configure_panel(window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    // Native macOS Popover vibrancy adapts automatically to Light and Dark
    // appearance; `Active` keeps the behind-window blur alive on a
    // non-activating NSPanel.
    window.set_effects(
        EffectsBuilder::new()
            .effect(Effect::Popover)
            .state(EffectState::Active)
            .radius(PANEL_CORNER_RADIUS)
            .build(),
    )?;

    let panel = window.to_panel::<LauncherPanel>()?;

    // Non-activating: focusing the panel must not steal active app status.
    panel.add_style_mask(StyleMask::empty().nonactivating_panel().value())?;
    panel.set_level(PanelLevel::Status.value());
    panel.set_collection_behavior(
        CollectionBehavior::new()
            .can_join_all_spaces()
            .full_screen_auxiliary()
            .value(),
    );
    // NSPanel hides itself when the app deactivates by default; Tao owns visibility.
    panel.set_hides_on_deactivate(false);
    panel.set_released_when_closed(false);
    panel.set_opaque(false);
    panel.set_transparent(true);
    panel.set_has_shadow(true);
    panel.set_corner_radius(PANEL_CORNER_RADIUS);

    Ok(())
}

pub fn remember_panel_position(app: &AppHandle, window: &Window, position: PhysicalPosition<i32>) {
    let size = window.outer_size().unwrap_or(DEFAULT_PANEL_SIZE);
    let center_x = f64::from(position.x) + f64::from(size.width) / 2.0;
    let center_y = f64::from(position.y) + f64::from(size.height) / 2.0;
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    let Some(monitor) = monitor_at(&monitors, center_x, center_y) else {
        return;
    };
    let Some(state) = app.try_state::<PanelState>() else {
        return;
    };
    if let Ok(mut positions) = state.positions.lock() {
        positions.insert(monitor_key(&monitor), position);
    }
}

pub fn should_hide_on_blur(app: &AppHandle) -> bool {
    if std::env::var_os("TAO_DEV_KEEP_OPEN").is_some() {
        return false;
    }
    app.try_state::<AppState>()
        .and_then(|state| state.settings.read().ok().map(|s| s.hide_on_blur))
        .unwrap_or(true)
}

pub fn sync_outside_click_monitor(app: &AppHandle) {
    let generation = OUTSIDE_CLICK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let handle = app.clone();

    let _ = app.run_on_main_thread(move || {
        if OUTSIDE_CLICK_GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        if !should_hide_on_blur(&handle) || !is_panel_visible(&handle) {
            remove_outside_click_monitor();
            return;
        }

        let click_handle = handle.clone();
        install_outside_click_monitor(move |x, y| {
            if !should_hide_on_blur(&click_handle) || !is_panel_visible(&click_handle) {
                return;
            }
            if point_in_panel(&click_handle, x, y) {
                return;
            }
            hide_panel_with_focus_policy(&click_handle, false);
        });
    });
}

fn disarm_outside_click_monitor(app: &AppHandle) {
    let generation = OUTSIDE_CLICK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.run_on_main_thread(move || {
        if OUTSIDE_CLICK_GENERATION.load(Ordering::SeqCst) == generation {
            remove_outside_click_monitor();
        }
    });
}

pub(crate) fn is_panel_visible(app: &AppHandle) -> bool {
    app.get_webview_panel("main")
        .map(|panel| panel.is_visible())
        .or_else(|_| {
            app.get_webview_window("main")
                .map(|window| window.is_visible().unwrap_or(false))
                .ok_or(tauri_nspanel::Error::PanelNotFound)
        })
        .unwrap_or(false)
}

fn point_in_panel(app: &AppHandle, x: f64, y: f64) -> bool {
    let Ok(panel) = app.get_webview_panel("main") else {
        return false;
    };
    let frame = panel.as_panel().frame();
    point_in_rect(
        x,
        y,
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    )
}

fn point_in_rect(x: f64, y: f64, origin_x: f64, origin_y: f64, width: f64, height: f64) -> bool {
    x >= origin_x && x <= origin_x + width && y >= origin_y && y <= origin_y + height
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelTarget {
    Current,
    Clipboard,
    Store,
    Settings,
}

pub fn show_panel(app: &AppHandle, target: PanelTarget) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    if let Some(focus) = app.try_state::<FocusState>() {
        focus.remember_current();
    }
    position_panel(app, &window);

    match app.get_webview_panel("main") {
        Ok(panel) => panel.show_and_make_key(),
        Err(_) => {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }

    sync_outside_click_monitor(app);
    let _ = app.emit("panel:shown", target);
}

pub fn hide_panel_with_focus_policy(app: &AppHandle, restore_focus: bool) {
    disarm_outside_click_monitor(app);

    if !is_panel_visible(app) {
        return;
    }

    if let Some(state) = app.try_state::<AppState>()
        && let Ok(mut active) = state.active_plugin.lock()
    {
        *active = None;
    }

    let restore_pid = app.try_state::<FocusState>().and_then(|focus| {
        if restore_focus {
            focus.take()
        } else {
            focus.clear();
            None
        }
    });

    match app.get_webview_panel("main") {
        Ok(panel) => panel.hide(),
        Err(_) => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
    }

    let _ = app.emit("panel:hidden", ());

    if let Some(pid) = restore_pid {
        let _ = app.run_on_main_thread(move || activate_pid(pid));
    }
}

/// Resize the panel height while keeping its top screen edge fixed so the
/// search input never jumps vertically.
pub fn resize_panel_height(app: &AppHandle, logical_height: f64) {
    let target_height = logical_height.clamp(MIN_PANEL_HEIGHT, MAX_PANEL_HEIGHT);
    let handle = app.clone();

    let _ = app.run_on_main_thread(move || {
        if let Ok(panel) = handle.get_webview_panel("main") {
            let ns_panel = panel.as_panel();
            let frame = ns_panel.frame();
            if (frame.size.height - target_height).abs() < 0.5 {
                return;
            }
            let top = frame.origin.y + frame.size.height;
            let next_rect = NSRect::new(
                NSPoint::new(frame.origin.x, top - target_height),
                NSSize::new(PANEL_WIDTH, target_height),
            );
            ns_panel.setFrame_display(next_rect, true);
        }
    });
}

pub fn toggle_panel(app: &AppHandle) {
    if is_panel_visible(app) {
        hide_panel_with_focus_policy(app, true);
    } else {
        show_panel(app, PanelTarget::Current);
    }
}

fn monitor_at(monitors: &[Monitor], x: f64, y: f64) -> Option<Monitor> {
    monitors
        .iter()
        .find(|monitor| {
            let origin = monitor.position();
            let size = monitor.size();
            x >= f64::from(origin.x)
                && y >= f64::from(origin.y)
                && x < f64::from(origin.x + size.width as i32)
                && y < f64::from(origin.y + size.height as i32)
        })
        .cloned()
}

fn monitor_key(monitor: &Monitor) -> String {
    let position = monitor.position();
    let size = monitor.size();
    format!(
        "{}:{}x{}+{}+{}",
        monitor.name().map(String::as_str).unwrap_or("display"),
        size.width,
        size.height,
        position.x,
        position.y
    )
}

fn position_is_visible(
    window: &WebviewWindow,
    monitor: &Monitor,
    position: PhysicalPosition<i32>,
) -> bool {
    let size = window.outer_size().unwrap_or(DEFAULT_PANEL_SIZE);
    let origin = monitor.position();
    let monitor_size = monitor.size();
    let right = f64::from(position.x) + f64::from(size.width);
    let bottom = f64::from(position.y) + f64::from(size.height);

    position.x >= origin.x
        && position.y >= origin.y
        && right <= f64::from(origin.x + monitor_size.width as i32)
        && bottom <= f64::from(origin.y + monitor_size.height as i32)
}

fn position_panel(app: &AppHandle, window: &WebviewWindow) {
    let monitors = window.available_monitors().unwrap_or_default();
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|cursor| monitor_at(&monitors, cursor.x, cursor.y))
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        return;
    };

    let key = monitor_key(&monitor);
    let saved = app.try_state::<PanelState>().and_then(|state| {
        state
            .positions
            .lock()
            .ok()
            .and_then(|positions| positions.get(&key).copied())
    });
    if let Some(position) = saved
        && position_is_visible(window, &monitor, position)
    {
        let _ = window.set_position(position);
        return;
    }

    let scale = monitor.scale_factor();
    let screen = monitor.size();
    let origin = monitor.position();
    let max_physical_height = (MAX_PANEL_HEIGHT * scale).round() as u32;
    let window_size = window.outer_size().unwrap_or(DEFAULT_PANEL_SIZE);
    let x = origin.x + screen.width.saturating_sub(window_size.width) as i32 / 2;
    let available_height = screen.height.saturating_sub(max_physical_height);
    let y_offset = (f64::from(screen.height) * 0.16)
        .max(72.0 * scale)
        .min((f64::from(available_height) - 24.0 * scale).max(72.0 * scale));
    let y = origin.y + y_offset.round() as i32;

    let _ = window.set_position(PhysicalPosition::new(x, y));
}

#[cfg(test)]
mod tests {
    use super::point_in_rect;

    #[test]
    fn detects_points_inside_and_outside_panel_rect() {
        assert!(point_in_rect(100.0, 200.0, 100.0, 200.0, 760.0, 520.0));
        assert!(point_in_rect(480.0, 460.0, 100.0, 200.0, 760.0, 520.0));
        assert!(point_in_rect(860.0, 720.0, 100.0, 200.0, 760.0, 520.0));

        assert!(!point_in_rect(99.5, 460.0, 100.0, 200.0, 760.0, 520.0));
        assert!(!point_in_rect(860.5, 460.0, 100.0, 200.0, 760.0, 520.0));
        assert!(!point_in_rect(480.0, 199.5, 100.0, 200.0, 760.0, 520.0));
        assert!(!point_in_rect(480.0, 720.5, 100.0, 200.0, 760.0, 520.0));
    }
}
