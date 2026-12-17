use std::path::Path;
use std::process::Command;

/// Open any file or directory using macOS Launch Services.
pub fn open_path(path: &Path) -> std::io::Result<()> {
    run_open(Command::new("/usr/bin/open").arg(path), path)
}

/// Reveal a file in its containing folder, or enter a folder directly.
pub fn open_in_finder(path: &Path) -> std::io::Result<()> {
    run_open(&mut finder_command(path)?, path)
}

fn finder_command(path: &Path) -> std::io::Result<Command> {
    let mut command = Command::new("/usr/bin/open");
    if !path.metadata()?.is_dir() {
        command.arg("-R");
    }
    command.arg(path);
    Ok(command)
}

fn run_open(command: &mut Command, path: &Path) -> std::io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "open failed for {}",
            path.display()
        )))
    }
}

/// Open macOS System Settings directly on the Accessibility privacy pane.
pub fn open_accessibility_settings() -> std::io::Result<()> {
    open_external_url(
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
    )
}

/// Open an `http://` or `https://` URL in the system default browser.
pub fn open_external_url(url: &str) -> std::io::Result<()> {
    let status = Command::new("/usr/bin/open").arg(url).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("open failed for {url}")))
    }
}

/// Launch an application bundle, falling back to `open_path` for Finder aliases
/// or wrapper bundles without a standard `Contents` directory.
pub fn launch_app(path: &Path) -> std::io::Result<()> {
    let status = Command::new("/usr/bin/open").arg("-a").arg(path).status()?;
    if status.success() {
        return Ok(());
    }
    open_path(path)
}

/// Convert the app icon returned by `NSWorkspace` into a 96px (2x Retina for 44px grid) PNG data URL.
/// AppKit requires the main thread; returns `None` when called off-main.
#[cfg(target_os = "macos")]
pub fn app_icon_data_url(path: &Path) -> Option<String> {
    use base64::Engine as _;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
        NSGraphicsContext, NSImageInterpolation, NSWorkspace,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    MainThreadMarker::new()?;
    let path = path.to_str()?;
    objc2::rc::autoreleasepool(|_| {
        const SIDE: isize = 96;
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        // NSImage size is in points. Draw into an explicitly sized RGBA bitmap
        // so PNG encoding never processes the original 1024px representation.
        // SAFETY: null planes request storage owned and sized by AppKit.
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), SIDE, SIDE, 8, 4,
                true, false, NSDeviceRGBColorSpace, 0, 0,
            )
        }?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(SIDE as f64, SIDE as f64));
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        context.setImageInterpolation(NSImageInterpolation::High);
        image.drawInRect_fromRect_operation_fraction(
            bounds,
            NSRect::ZERO,
            NSCompositingOperation::Copy,
            1.0,
        );
        NSGraphicsContext::restoreGraphicsState_class();
        // SAFETY: the empty dictionary contains no ill-typed image properties.
        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(png.to_vec());
        Some(format!("data:image/png;base64,{encoded}"))
    })
}

#[cfg(not(target_os = "macos"))]
pub fn app_icon_data_url(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_reveals_the_selected_file_and_opens_folders_directly() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = folder.join("Cargo.toml");
        let reveal = finder_command(&file).unwrap();
        assert_eq!(reveal.get_program(), "/usr/bin/open");
        assert!(reveal.get_args().eq(["-R".as_ref(), file.as_os_str()]));

        let enter = finder_command(folder).unwrap();
        assert!(enter.get_args().eq([folder.as_os_str()]));
    }

    #[test]
    fn stale_file_result_fails_before_launching_finder() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("missing-search-result.BIN");
        assert_eq!(
            finder_command(&missing).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }
}
