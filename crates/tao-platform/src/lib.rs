//! macOS platform integration: autostart, clipboard, focus restoration,
//! synthetic input, application launch and bundle icon extraction.

mod app_icon;
mod autostart;
mod clipboard;
mod encoding;
mod focus;
mod input;
mod open;
mod outside_click;

pub use app_icon::{apply_macos_app_icon, enclosing_app_bundle, is_system_dark_mode};
pub use autostart::{is_autostart_enabled, reconcile_autostart_path, with_autostart_change};
pub use clipboard::{
    clipboard_change_count, read_clipboard_change, read_public_clipboard_text, write_clipboard,
};
pub use encoding::decode_http_text;
pub use focus::{activate_pid, frontmost_pid};
pub use input::{is_accessibility_trusted, paste_into_pid};
pub use open::{
    app_icon_data_url, launch_app, open_accessibility_settings, open_external_url, open_in_finder,
    open_path,
};
pub use outside_click::{install_outside_click_monitor, remove_outside_click_monitor};
