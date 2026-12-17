use std::path::{Path, PathBuf};

/// Locate the enclosing `*.app` bundle when `exe_path` follows the standard
/// `<Bundle>.app/Contents/MacOS/<executable>` layout.
///
/// Returns `None` during `cargo run` / `tauri dev` (`target/debug/tao`), ensuring
/// custom folder icons are never written onto build directories.
pub fn enclosing_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle_dir = contents_dir.parent()?;
    let ext = bundle_dir.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("app") {
        return None;
    }
    Some(bundle_dir.to_path_buf())
}

/// Return `true` when macOS system appearance is currently Dark Mode.
#[cfg(target_os = "macos")]
pub fn is_system_dark_mode() -> bool {
    use objc2_foundation::{NSUserDefaults, ns_string};

    NSUserDefaults::standardUserDefaults()
        .stringForKey(ns_string!("AppleInterfaceStyle"))
        .is_some_and(|style| style.to_string().eq_ignore_ascii_case("dark"))
}

#[cfg(not(target_os = "macos"))]
pub fn is_system_dark_mode() -> bool {
    true
}

/// Apply the active application icon to `NSApplication` and, when running inside
/// a packaged `.app` bundle, synchronize the bundle icon seen by Finder, Spotlight,
/// and Launchpad via `NSWorkspace` without altering `Contents/` or code signing.
///
/// Must be called on the AppKit main thread. Returns `Ok(Some(bundle_path))` when
/// the bundle icon on disk was updated.
#[cfg(target_os = "macos")]
pub fn apply_macos_app_icon(
    icon_bytes: &[u8],
    use_default_bundle_icon: bool,
    force_bundle_sync: bool,
) -> Result<Option<PathBuf>, String> {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
    use objc2_foundation::{NSData, NSString};

    let Some(mtm) = MainThreadMarker::new() else {
        return Err("apply_macos_app_icon must be called on the AppKit main thread".to_owned());
    };

    let data = NSData::with_bytes(icon_bytes);
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return Err("failed to decode app icon data into NSImage".to_owned());
    };

    unsafe {
        NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image));
    }

    let Some(bundle_path) = std::env::current_exe()
        .ok()
        .and_then(|exe| enclosing_app_bundle(&exe))
    else {
        return Ok(None);
    };

    let has_custom_icon = bundle_path.join("Icon\r").exists();
    if use_default_bundle_icon && !has_custom_icon && !force_bundle_sync {
        return Ok(None);
    }

    let Some(path_str) = bundle_path.to_str() else {
        return Ok(None);
    };
    let ns_path = NSString::from_str(path_str);
    let target_icon = (!use_default_bundle_icon).then_some(image.as_ref());
    let updated = NSWorkspace::sharedWorkspace().setIcon_forFile_options(
        target_icon,
        &ns_path,
        NSWorkspaceIconCreationOptions::empty(),
    );
    if !updated {
        return Err(format!(
            "NSWorkspace.setIcon failed for {}",
            bundle_path.display()
        ));
    }

    Ok(Some(bundle_path))
}

#[cfg(not(target_os = "macos"))]
pub fn apply_macos_app_icon(
    _icon_bytes: &[u8],
    _use_default_bundle_icon: bool,
    _force_bundle_sync: bool,
) -> Result<Option<PathBuf>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enclosing_app_bundle_matches_standard_macos_bundle_layout() {
        let exe = Path::new("/Applications/Tao.app/Contents/MacOS/tao");
        assert_eq!(
            enclosing_app_bundle(exe),
            Some(PathBuf::from("/Applications/Tao.app"))
        );
    }

    #[test]
    fn enclosing_app_bundle_ignores_cargo_target_binaries() {
        assert_eq!(
            enclosing_app_bundle(Path::new("/Users/dev/tao-launcher/target/debug/tao")),
            None
        );
        assert_eq!(
            enclosing_app_bundle(Path::new("/Users/dev/fake.app/target/debug/tao")),
            None
        );
        assert_eq!(
            enclosing_app_bundle(Path::new("/Users/dev/not-an-app/Contents/MacOS/tao")),
            None
        );
    }
}
