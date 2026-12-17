use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use wait_timeout::ChildExt;

use tao_core::{ResultItem, ResultKind};

/// Execute `/usr/bin/mdfind -0` with a hard timeout and return complete
/// NUL-delimited paths. Draining stdout on a reader thread prevents >64KB pipe
/// deadlocks, and trimming to the last NUL avoids half-written paths on kill.
#[cfg(target_os = "macos")]
pub(crate) fn run_mdfind_nul<I, S>(args: I, timeout: Duration) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    use std::io::Read;

    let Ok(mut child) = Command::new("/usr/bin/mdfind")
        .arg("-0")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    };

    let reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stdout.read_to_end(&mut buffer);
        buffer
    });

    if child.wait_timeout(timeout).ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();

    let Ok(bytes) = reader.join() else {
        return Vec::new();
    };

    parse_nul_terminated_paths(&bytes)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn run_mdfind_nul<I, S>(_args: I, _timeout: Duration) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Vec::new()
}

pub(crate) fn parse_nul_terminated_paths(bytes: &[u8]) -> Vec<PathBuf> {
    let Some(last_nul) = bytes.iter().rposition(|byte| *byte == 0) else {
        return Vec::new();
    };

    bytes[..=last_nul]
        .split(|byte| *byte == 0)
        .filter(|raw| !raw.is_empty())
        .map(raw_bytes_to_path)
        .collect()
}

#[cfg(unix)]
fn raw_bytes_to_path(raw: &[u8]) -> PathBuf {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(OsString::from_vec(raw.to_vec()))
}

#[cfg(not(unix))]
fn raw_bytes_to_path(raw: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(raw).into_owned())
}

/// Filename search through the Spotlight index. Capped at 250ms; complete
/// lines emitted before timeout are still returned.
pub fn search_files(query: &str, limit: usize) -> Vec<ResultItem> {
    let query = query.trim();
    if query.chars().count() < 2 || limit == 0 {
        return Vec::new();
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_owned());
    let home_path = Path::new(&home);
    let paths = run_mdfind_nul(
        ["-onlyin", home.as_str(), "-name", query],
        Duration::from_millis(250),
    );

    let mut items = Vec::new();
    for path_buf in paths {
        if is_internal_home_file(&path_buf, home_path) {
            continue;
        }

        let Some(name) = path_buf.file_name().and_then(OsStr::to_str) else {
            continue;
        };
        let subtitle = path_buf
            .parent()
            .map(|parent| display_home_path(parent, home_path))
            .unwrap_or_default();

        items.push(ResultItem {
            id: format!("file:{}", path_buf.to_string_lossy()),
            kind: ResultKind::File,
            title: name.to_owned(),
            subtitle,
            hint: "打开目录 ↩".to_owned(),
            icon: None,
            score: 500.0 - items.len() as f64,
            match_type: None,
        });

        if items.len() >= limit {
            break;
        }
    }

    items
}

/// Hide files that are implementation details of macOS, apps, caches or
/// developer dependencies.
pub(crate) fn is_internal_home_file(path: &Path, home: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return false;
    };
    let components: Vec<_> = relative.components().collect();
    if components.is_empty() {
        return false;
    }

    let inside_library = components.first().is_some_and(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("Library")
    });
    if inside_library && !is_user_library_content(relative) {
        return true;
    }

    components.iter().any(|component| {
        let name = component.as_os_str();
        let value = name.to_string_lossy();
        value.starts_with('.')
            || value.eq_ignore_ascii_case("node_modules")
            || is_package_component(name)
    })
}

/// iCloud Drive and cloud-provider folders under ~/Library are user content.
fn is_user_library_content(relative: &Path) -> bool {
    let mut components = relative.components();
    let Some(library) = components.next() else {
        return false;
    };
    if !library
        .as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case("Library")
    {
        return false;
    }

    let Some(container) = components.next() else {
        return false;
    };
    let container = container.as_os_str().to_string_lossy();
    if container.eq_ignore_ascii_case("CloudStorage") {
        return true;
    }
    if !container.eq_ignore_ascii_case("Mobile Documents") {
        return false;
    }

    components.next().is_some_and(|cloud_docs| {
        cloud_docs
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("com~apple~CloudDocs")
    })
}

fn is_package_component(component: &OsStr) -> bool {
    Path::new(component)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "app"
                    | "framework"
                    | "bundle"
                    | "xcodeproj"
                    | "xcworkspace"
                    | "photoslibrary"
                    | "musiclibrary"
                    | "tvlibrary"
                    | "aplibrary"
                    | "sparsebundle"
                    | "pkg"
            )
        })
}

pub(crate) fn display_home_path(path: &Path, home: &Path) -> String {
    let cloud_docs = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if let Ok(relative) = path.strip_prefix(&cloud_docs) {
        return format_prefixed_path("iCloud Drive", relative);
    }

    let cloud_storage = home.join("Library/CloudStorage");
    if let Ok(relative) = path.strip_prefix(&cloud_storage) {
        return format_prefixed_path("CloudStorage", relative);
    }

    if let Ok(relative) = path.strip_prefix(home) {
        format_prefixed_path("~", relative)
    } else {
        path.display().to_string()
    }
}

fn format_prefixed_path(prefix: &str, relative: &Path) -> String {
    if relative.as_os_str().is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}/{}", relative.display())
    }
}
