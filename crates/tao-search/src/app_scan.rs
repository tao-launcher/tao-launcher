use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::time::Duration;

use plist::Value;

use crate::AppEntry;
#[cfg(target_os = "macos")]
use crate::files::run_mdfind_nul;

const CORE_SERVICES_APPLICATIONS: &str = "/System/Library/CoreServices/Applications";
const FINDER_APP: &str = "/System/Library/CoreServices/Finder.app";

#[derive(Clone, Copy)]
struct ScanOptions {
    /// Require `.app` directories with `Contents/` to ship a real icon resource
    /// (`Assets.car`, `*.icns`, or `Icon\r`) so headless CLI wrappers showing
    /// macOS's generic blueprint placeholder icon are excluded.
    require_bundle_icon: bool,
    /// Read system-wide launch heat (`kMDItemUseCount` / `kMDItemLastUsedDate`)
    /// from Spotlight metadata.
    read_system_usage: bool,
}

#[derive(Default)]
struct ScanState {
    seen_paths: HashSet<PathBuf>,
    seen_ids: HashSet<String>,
    entries: Vec<AppEntry>,
}

pub(crate) fn scan_installed_apps() -> Vec<AppEntry> {
    let options = ScanOptions {
        require_bundle_icon: true,
        read_system_usage: true,
    };
    let mut state = ScanState::default();

    // Standard application roots come first so a user-installed copy wins over
    // a duplicate system copy with the same bundle id.
    for root in app_roots() {
        collect_apps(&root, 0, 3, options, &mut state);
    }

    // Finder sits beside the Applications directory, alongside system agents.
    add_app(Path::new(FINDER_APP), options, &mut state);

    #[cfg(target_os = "macos")]
    {
        for path in launch_services_app_paths() {
            add_discovered_app(&path, options, &mut state);
        }
        for path in spotlight_app_paths() {
            add_discovered_app(&path, options, &mut state);
        }
    }

    finish_entries(state)
}

pub(crate) fn scan_app_roots(roots: &[PathBuf]) -> Vec<AppEntry> {
    let options = ScanOptions {
        require_bundle_icon: false,
        read_system_usage: false,
    };
    let mut state = ScanState::default();
    for root in roots {
        collect_apps(root, 0, 3, options, &mut state);
    }
    finish_entries(state)
}

fn finish_entries(state: ScanState) -> Vec<AppEntry> {
    let mut entries = state.entries;
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    entries
}

fn app_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/Library/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from(CORE_SERVICES_APPLICATIONS),
    ];

    if let Ok(home) = std::env::var("HOME") {
        roots.insert(0, PathBuf::from(home).join("Applications"));
    }

    if let Ok(volumes) = std::fs::read_dir("/Volumes") {
        for volume in volumes.flatten() {
            let volume = volume.path();
            let hidden = volume
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'));
            if hidden || std::fs::canonicalize(&volume).is_ok_and(|path| path == Path::new("/")) {
                continue;
            }
            roots.push(volume.join("Applications"));
            roots.push(volume.join("System/Applications"));
        }
    }

    roots
}

fn collect_apps(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    options: ScanOptions,
    state: &mut ScanState,
) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in read_dir.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }

        let path = entry.path();
        if is_app_bundle(&path) {
            add_app(&path, options, state);
            // Never descend into an app bundle (helpers, plugins, frameworks).
            continue;
        }

        if depth >= max_depth {
            continue;
        }

        // `file_type` does not follow symlinks; this avoids directory loops.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_apps(&path, depth + 1, max_depth, options, state);
        }
    }
}

fn add_app(path: &Path, options: ScanOptions, state: &mut ScanState) {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return;
    };
    if !state.seen_paths.insert(canonical.clone()) {
        return;
    }

    let Some(app) = read_app(&canonical, options) else {
        return;
    };
    if let Some(bundle_id) = &app.bundle_id
        && !state.seen_ids.insert(bundle_id.clone())
    {
        return;
    }

    state.entries.push(app);
}

fn add_discovered_app(path: &Path, options: ScanOptions, state: &mut ScanState) {
    if should_index_discovered_app(path) {
        add_app(path, options, state);
    }
}

pub(crate) fn should_index_discovered_app(path: &Path) -> bool {
    const EXCLUDED_FRAGMENTS: [&str; 21] = [
        "/contents/",
        "/frameworks/",
        "/privateframeworks/",
        "/xpcservices/",
        "/extensions/",
        "/usr/libexec/",
        "/library/developer/",
        "/coresimulator/",
        "/private/var/",
        "/.trash/",
        "/.trashes/",
        "/node_modules/",
        "/target/",
        "/build/",
        "/dist/",
        "/deriveddata/",
        "/cellar/",
        "/caskroom/",
        "/pods/",
        "/vendor/",
        "/cmake-build",
    ];

    if !is_app_bundle(path) || is_system_internal_app(path) {
        return false;
    }

    // Reject hidden dot-directories (e.g. ~/.cache, ~/.local, ~/.cargo, .git).
    let has_hidden_component = path.components().any(|component| {
        component
            .as_os_str()
            .to_str()
            .is_some_and(|part| part.starts_with('.') && part.len() > 1)
    });
    if has_hidden_component {
        return false;
    }

    // Reject nested helper bundles such as Foo.app/Contents/Frameworks/Bar.app.
    let app_components = path
        .components()
        .filter(|component| is_app_bundle(Path::new(component.as_os_str())))
        .count();
    if app_components != 1 {
        return false;
    }

    let lower = path.to_string_lossy().to_lowercase();
    !EXCLUDED_FRAGMENTS
        .iter()
        .any(|fragment| lower.contains(fragment))
}

fn is_system_internal_app(path: &Path) -> bool {
    if path == Path::new(FINDER_APP) || path.starts_with(CORE_SERVICES_APPLICATIONS) {
        return false;
    }

    let value = path.to_string_lossy();
    let value: &str = &value;
    if value.starts_with("/System/Volumes/Data/Applications/")
        || value.contains("/System/Applications/")
    {
        return false;
    }

    if value.starts_with("/System/")
        || (value.starts_with("/Library/") && !value.starts_with("/Library/Applications/"))
        || value.starts_with("/usr/")
        || value.starts_with("/bin/")
        || value.starts_with("/sbin/")
        || value.starts_with("/private/")
    {
        return true;
    }

    if let Ok(home) = std::env::var("HOME") {
        return path.starts_with(Path::new(&home).join("Library"));
    }

    false
}

fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("app"))
}

/// Real GUI app bundles with a `Contents` directory carry either an Asset
/// Catalog (`Assets.car`), a `.icns` icon file, or a custom Finder `Icon\r`.
/// Bare CLI wrapper bundles lack all three and render macOS's generic white
/// blueprint grid placeholder. Finder aliases have no `Contents` directory and
/// are handled separately by the caller.
pub(crate) fn bundle_has_icon_resource(bundle: &Path) -> bool {
    let resources = bundle.join("Contents/Resources");
    if resources.join("Assets.car").is_file() || bundle.join("Icon\r").exists() {
        return true;
    }

    let Ok(entries) = std::fs::read_dir(&resources) else {
        return false;
    };

    entries.flatten().any(|entry| {
        entry
            .path()
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("icns"))
    })
}

/// Enumerate application URLs registered in the Launch Services database via
/// dynamically resolved `_LSCopyAllApplicationURLs`.
#[cfg(target_os = "macos")]
fn launch_services_app_paths() -> Vec<PathBuf> {
    use std::ffi::{CString, OsString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStringExt;

    type CFArrayRef = *const c_void;
    type CFURLRef = *const c_void;
    type CFIndex = isize;
    type OSStatus = i32;
    type CopyAllApplicationsFn = unsafe extern "C" fn(*mut CFArrayRef) -> OSStatus;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(array: CFArrayRef, index: CFIndex) -> *const c_void;
        fn CFURLGetFileSystemRepresentation(
            url: CFURLRef,
            resolve: u8,
            buffer: *mut u8,
            max_len: CFIndex,
        ) -> u8;
        fn CFRelease(value: *const c_void);
    }

    #[link(name = "System")]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    const RTLD_LAZY: c_int = 0x1;
    const LAUNCH_SERVICES: &str = concat!(
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/",
        "LaunchServices.framework/LaunchServices",
    );
    const CORE_SERVICES: &str = "/System/Library/Frameworks/CoreServices.framework/CoreServices";
    const FRAMEWORKS: [&str; 2] = [LAUNCH_SERVICES, CORE_SERVICES];
    const SYMBOL: &str = "_LSCopyAllApplicationURLs";

    let Ok(symbol_name) = CString::new(SYMBOL) else {
        return Vec::new();
    };

    for framework in FRAMEWORKS {
        let Ok(framework) = CString::new(framework) else {
            continue;
        };
        let handle = unsafe { dlopen(framework.as_ptr(), RTLD_LAZY) };
        if handle.is_null() {
            continue;
        }

        let symbol = unsafe { dlsym(handle, symbol_name.as_ptr()) };
        if symbol.is_null() {
            unsafe {
                let _ = dlclose(handle);
            }
            continue;
        }

        // SAFETY: `_LSCopyAllApplicationURLs` has signature `OSStatus (*)(CFArrayRef *)`.
        let copy_all: CopyAllApplicationsFn = unsafe { std::mem::transmute(symbol) };
        let mut urls: CFArrayRef = std::ptr::null();
        let status = unsafe { copy_all(&mut urls) };
        if status != 0 || urls.is_null() {
            unsafe {
                if !urls.is_null() {
                    CFRelease(urls);
                }
                let _ = dlclose(handle);
            }
            continue;
        }

        let count = unsafe { CFArrayGetCount(urls) };
        let mut paths = Vec::with_capacity(count.max(0) as usize);
        for index in 0..count {
            let url = unsafe { CFArrayGetValueAtIndex(urls, index) };
            if url.is_null() {
                continue;
            }

            let mut buffer = [0u8; 8192];
            let ok = unsafe {
                CFURLGetFileSystemRepresentation(
                    url,
                    1,
                    buffer.as_mut_ptr(),
                    buffer.len() as CFIndex,
                )
            };
            if ok == 0 {
                continue;
            }

            let length = buffer
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(buffer.len());
            if length > 0 {
                paths.push(PathBuf::from(OsString::from_vec(buffer[..length].to_vec())));
            }
        }

        unsafe {
            CFRelease(urls);
            let _ = dlclose(handle);
        }

        return paths;
    }

    Vec::new()
}

#[cfg(target_os = "macos")]
fn spotlight_app_paths() -> Vec<PathBuf> {
    run_mdfind_nul(
        ["kMDItemContentType == 'com.apple.application-bundle'"],
        Duration::from_millis(600),
    )
}

/// Read macOS Spotlight's system-wide usage metadata (`kMDItemUseCount` and
/// `kMDItemLastUsedDate`) so the default popularity grid reflects real Mac usage
/// immediately, even before Tao accumulates its own launch history.
#[cfg(target_os = "macos")]
fn spotlight_usage_stats(path: &Path) -> (u32, i64) {
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type MDItemRef = *const c_void;
    type CFIndex = isize;
    type CFTypeID = usize;

    const UTF8_ENCODING: u32 = 0x0800_0100;
    const SINT64_TYPE: CFIndex = 4;
    // Seconds between Unix epoch (1970-01-01) and Apple CFDate epoch (2001-01-01).
    const APPLE_EPOCH_OFFSET: i64 = 978_307_200;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: u32,
            is_external: u8,
        ) -> CFStringRef;
        fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
        fn CFNumberGetTypeID() -> CFTypeID;
        fn CFNumberGetValue(number: CFTypeRef, the_type: CFIndex, value_ptr: *mut c_void) -> u8;
        fn CFDateGetTypeID() -> CFTypeID;
        fn CFDateGetAbsoluteTime(date: CFTypeRef) -> f64;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn MDItemCreate(allocator: *const c_void, path: CFStringRef) -> MDItemRef;
        fn MDItemCopyAttribute(item: MDItemRef, name: CFStringRef) -> CFTypeRef;
    }

    unsafe fn make_cf_string(bytes: &[u8]) -> CFStringRef {
        unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as CFIndex,
                UTF8_ENCODING,
                0,
            )
        }
    }

    let raw_path = path.as_os_str().as_bytes();
    if raw_path.is_empty() {
        return (0, 0);
    }

    unsafe {
        let cf_path = make_cf_string(raw_path);
        if cf_path.is_null() {
            return (0, 0);
        }
        let md_item = MDItemCreate(std::ptr::null(), cf_path);
        CFRelease(cf_path);
        if md_item.is_null() {
            return (0, 0);
        }

        let mut use_count: u32 = 0;
        let count_key = make_cf_string(b"kMDItemUseCount");
        if !count_key.is_null() {
            let value = MDItemCopyAttribute(md_item, count_key);
            CFRelease(count_key);
            if !value.is_null() {
                if CFGetTypeID(value) == CFNumberGetTypeID() {
                    let mut raw_count: i64 = 0;
                    if CFNumberGetValue(value, SINT64_TYPE, (&raw mut raw_count).cast::<c_void>())
                        != 0
                        && raw_count > 0
                    {
                        use_count = raw_count.min(i64::from(u32::MAX)) as u32;
                    }
                }
                CFRelease(value);
            }
        }

        let mut last_used_at: i64 = 0;
        let date_key = make_cf_string(b"kMDItemLastUsedDate");
        if !date_key.is_null() {
            let value = MDItemCopyAttribute(md_item, date_key);
            CFRelease(date_key);
            if !value.is_null() {
                if CFGetTypeID(value) == CFDateGetTypeID() {
                    let interval = CFDateGetAbsoluteTime(value);
                    if interval.is_finite() {
                        last_used_at = (interval.round() as i64 + APPLE_EPOCH_OFFSET).max(0);
                    }
                }
                CFRelease(value);
            }
        }

        CFRelease(md_item);
        (use_count, last_used_at)
    }
}

#[cfg(not(target_os = "macos"))]
fn spotlight_usage_stats(_path: &Path) -> (u32, i64) {
    (0, 0)
}

fn is_application_package(path: &Path, package_type: &str, bundle_id: Option<&str>) -> bool {
    // Limit non-standard package types to the corresponding system bundles.
    match (package_type, bundle_id) {
        ("FNDR", Some("com.apple.finder")) => path == Path::new(FINDER_APP),
        ("XPC!", Some("com.apple.Passwords")) => {
            path == Path::new("/System/Applications/Passwords.app")
        }
        _ => package_type.eq_ignore_ascii_case("APPL"),
    }
}

fn read_app(path: &Path, options: ScanOptions) -> Option<AppEntry> {
    let contents_dir = path.join("Contents");
    let value = Value::from_file(contents_dir.join("Info.plist")).ok();
    let dict = value.as_ref().and_then(Value::as_dictionary);

    // Filter headless background agents / CLI wrapper bundles.
    if dict_is_truthy(dict, "LSBackgroundOnly") {
        return None;
    }
    let bundle_id = dict_non_empty_string(dict, "CFBundleIdentifier");
    if let Some(package_type) = dict_non_empty_string(dict, "CFBundlePackageType")
        && !is_application_package(path, &package_type, bundle_id.as_deref())
    {
        return None;
    }

    if options.require_bundle_icon && contents_dir.is_dir() && !bundle_has_icon_resource(path) {
        return None;
    }

    let file_stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::to_owned);
    let display_name = dict_non_empty_string(dict, "CFBundleDisplayName");
    let bundle_name = dict_non_empty_string(dict, "CFBundleName");
    let (zh_name, en_name) = localized_bundle_names(path);

    // Prefer localized Chinese name, or a CJK bundle filename when Info.plist
    // only exposes an ASCII display name (e.g. 微信读书.app -> WeRead).
    let visible_name = zh_name
        .as_ref()
        .or(display_name.as_ref())
        .or(bundle_name.as_ref())
        .cloned();
    let name = match (&file_stem, &visible_name) {
        (Some(stem), Some(visible)) if contains_cjk(stem) && !contains_cjk(visible) => stem.clone(),
        (_, Some(visible)) => visible.clone(),
        (Some(stem), None) => stem.clone(),
        (None, None) => return None,
    };
    let name = name.trim().to_owned();
    if name.is_empty() {
        return None;
    }

    let mut aliases = Vec::new();

    for candidate in [&zh_name, &en_name, &display_name, &bundle_name, &file_stem]
        .into_iter()
        .flatten()
    {
        push_unique_alias(&name, &mut aliases, candidate);
    }

    let synonyms = builtin_bilingual_aliases(bundle_id.as_deref(), &name, &aliases);
    for synonym in synonyms {
        push_unique_alias(&name, &mut aliases, synonym);
    }

    let id = bundle_id
        .clone()
        .unwrap_or_else(|| path.display().to_string());

    let mut entry = AppEntry::new(id, name, path.to_path_buf(), bundle_id, aliases, None);
    // Discovery is metadata-only. Keep an icon only while its bundle and
    // resources (including Finder's custom icon) have not changed.
    let version = dict_non_empty_string(dict, "CFBundleVersion").unwrap_or_default();
    entry.icon_revision = format!(
        "{version}:{}:{}:{}",
        modified_ns(path),
        modified_ns(&contents_dir.join("Resources")),
        modified_ns(&path.join("Icon\r")),
    );

    if options.read_system_usage {
        let (sys_uses, sys_last_used) = spotlight_usage_stats(path);
        entry.system_uses = sys_uses;
        entry.system_last_used_at = sys_last_used;
    }

    Some(entry)
}

fn modified_ns(path: &Path) -> u128 {
    path.metadata()
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos())
}

fn push_unique_alias(primary_name: &str, aliases: &mut Vec<String>, candidate: &str) {
    let alias = candidate.trim();
    if alias.is_empty() || alias.eq_ignore_ascii_case(primary_name) {
        return;
    }
    if !aliases
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(alias))
    {
        aliases.push(alias.to_owned());
    }
}

fn dict_is_truthy(dict: Option<&plist::Dictionary>, key: &str) -> bool {
    let Some(val) = dict.and_then(|d| d.get(key)) else {
        return false;
    };
    match val {
        Value::Boolean(flag) => *flag,
        Value::Integer(num) => num.as_signed().unwrap_or(0) != 0,
        Value::String(text) => matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        ),
        _ => false,
    }
}

fn dict_non_empty_string(dict: Option<&plist::Dictionary>, key: &str) -> Option<String> {
    dict?
        .get(key)?
        .as_string()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn contains_cjk(value: &str) -> bool {
    value.chars().any(|character| {
        matches!(
            character as u32,
            0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
        )
    })
}

/// Extract `(chinese_name, english_name)` from both modern macOS
/// `InfoPlist.loctable` binary tables and traditional `<lang>.lproj/InfoPlist.strings`
/// (supporting both binary plist `.strings` and UTF-8/UTF-16 text `.strings`).
fn localized_bundle_names(bundle: &Path) -> (Option<String>, Option<String>) {
    const ZH_LOCALES: [&str; 7] = [
        "zh_CN",
        "zh-Hans",
        "zh-Hans-CN",
        "zh",
        "zh_HK",
        "zh_TW",
        "zh-Hant",
    ];
    const EN_LOCALES: [&str; 4] = ["en", "en_US", "en_GB", "Base"];

    let (mut zh, mut en) = loctable_names(bundle, &ZH_LOCALES, &EN_LOCALES);

    if zh.is_none() {
        zh = lproj_strings_name(bundle, &ZH_LOCALES);
    }
    if en.is_none() {
        en = lproj_strings_name(bundle, &EN_LOCALES);
    }

    (zh, en)
}

fn loctable_names(
    bundle: &Path,
    zh_locales: &[&str],
    en_locales: &[&str],
) -> (Option<String>, Option<String>) {
    let loctable_path = bundle.join("Contents/Resources/InfoPlist.loctable");
    let Ok(value) = Value::from_file(&loctable_path) else {
        return (None, None);
    };
    let Some(root) = value.as_dictionary() else {
        return (None, None);
    };

    let lookup = |locales: &[&str]| -> Option<String> {
        for locale in locales {
            let Some(lang_dict) = root.get(locale).and_then(Value::as_dictionary) else {
                continue;
            };
            for key in ["CFBundleDisplayName", "CFBundleName"] {
                if let Some(found) = dict_non_empty_string(Some(lang_dict), key) {
                    return Some(found);
                }
            }
        }
        None
    };

    (lookup(zh_locales), lookup(en_locales))
}

fn lproj_strings_name(bundle: &Path, locales: &[&str]) -> Option<String> {
    let resources = bundle.join("Contents/Resources");
    for language in locales {
        let file = resources.join(format!("{language}.lproj/InfoPlist.strings"));
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };

        // Xcode Release builds often compile `.strings` into `bplist00` binary plists.
        if let Ok(plist_val) = Value::from_reader(Cursor::new(&bytes))
            && let Some(dict) = plist_val.as_dictionary()
        {
            for key in ["CFBundleDisplayName", "CFBundleName"] {
                if let Some(found) = dict_non_empty_string(Some(dict), key) {
                    return Some(found);
                }
            }
            continue;
        }

        let text = decode_strings_bytes(&bytes);
        for key in ["CFBundleDisplayName", "CFBundleName"] {
            if let Some(value) = extract_string_value(&text, key)
                && !value.trim().is_empty()
            {
                return Some(value);
            }
        }
    }

    None
}

/// Built-in bilingual synonym dictionary for common macOS & third-party apps
/// whose bundles only ship a single-language name or have colloquial aliases.
fn builtin_bilingual_aliases(
    bundle_id: Option<&str>,
    name: &str,
    existing_aliases: &[String],
) -> &'static [&'static str] {
    const MAPPINGS: &[(&[&str], &[&str], &[&str])] = &[
        (
            &["com.apple.terminal"],
            &["terminal", "终端"],
            &["终端", "Terminal", "命令行", "Shell"],
        ),
        (
            &["com.googlecode.iterm2"],
            &["iterm", "iterm2"],
            &["iTerm", "iTerm2", "终端", "命令行"],
        ),
        (
            &["com.apple.systempreferences"],
            &["system settings", "系统设置"],
            &[
                "系统设置",
                "系统偏好设置",
                "设置",
                "System Settings",
                "Preferences",
            ],
        ),
        (
            &["com.apple.finder"],
            &["finder", "访达"],
            &["访达", "Finder"],
        ),
        (
            &["com.apple.activitymonitor"],
            &["activity monitor", "活动监视器"],
            &["活动监视器", "任务管理器", "Activity Monitor"],
        ),
        (&["com.apple.safari"], &["safari"], &["Safari", "浏览器"]),
        (
            &["com.google.chrome"],
            &["google chrome", "chrome"],
            &["谷歌浏览器", "Google Chrome", "Chrome", "浏览器"],
        ),
        (
            &["company.thebrowser.browser"],
            &["arc"],
            &["Arc", "浏览器"],
        ),
        (
            &["com.microsoft.edgemac"],
            &["microsoft edge"],
            &["微软浏览器", "Edge", "浏览器"],
        ),
        (
            &["org.mozilla.firefox"],
            &["firefox"],
            &["火狐浏览器", "Firefox", "浏览器"],
        ),
        (
            &["com.microsoft.vscode"],
            &["visual studio code", "code"],
            &["Visual Studio Code", "VSCode", "Code", "编辑器"],
        ),
        (
            &["com.tencent.xinwechat"],
            &["wechat", "微信"],
            &["微信", "WeChat"],
        ),
        (
            &["com.tencent.weworkmac"],
            &["wecom", "企业微信"],
            &["企业微信", "WeCom", "WXWork"],
        ),
        (
            &["com.tencent.weread"],
            &["weread", "微信读书"],
            &["微信读书", "WeRead"],
        ),
        (&["com.tencent.qq"], &["qq"], &["QQ", "腾讯QQ"]),
        (
            &["com.tencent.qqmusicmac"],
            &["qqmusic", "qq音乐"],
            &["QQ音乐", "QQMusic"],
        ),
        (
            &["com.tencent.meeting"],
            &["tencentmeeting", "腾讯会议", "voov"],
            &["腾讯会议", "Tencent Meeting", "VooV"],
        ),
        (
            &["com.alibaba.dingtalkmac"],
            &["dingtalk", "钉钉"],
            &["钉钉", "DingTalk"],
        ),
        (
            &["com.electron.lark", "com.bytedance.feishu"],
            &["feishu", "lark", "飞书"],
            &["飞书", "Feishu", "Lark"],
        ),
        (
            &["com.netease.163music"],
            &["neteasemusic", "网易云音乐"],
            &["网易云音乐", "NetEaseMusic"],
        ),
        (
            &["com.baidu.baidunetdisk-mac"],
            &["baidunetdisk", "百度网盘"],
            &["百度网盘", "BaiduNetdisk"],
        ),
        (
            &["com.alibaba.teambitiondisk", "com.alicloud.smartdrive"],
            &["adrive", "阿里云盘"],
            &["阿里云盘", "aDrive"],
        ),
    ];

    let id_lower = bundle_id.map(str::to_lowercase);
    let name_lower = name.to_lowercase();

    for (bundle_ids, names, synonyms) in MAPPINGS {
        let id_matched = id_lower
            .as_deref()
            .is_some_and(|id| bundle_ids.contains(&id));
        let name_matched = names.contains(&name_lower.as_str())
            || existing_aliases
                .iter()
                .any(|alias| names.contains(&alias.to_lowercase().as_str()));

        if id_matched || name_matched {
            return synonyms;
        }
    }

    &[]
}

fn decode_utf16(bytes: &[u8], decode_unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(decode_unit)
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_strings_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        decode_utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        decode_utf16(rest, u16::from_be_bytes)
    } else if bytes.iter().take(32).any(|byte| *byte == 0) {
        // Some .strings files are UTF-16LE without a BOM.
        decode_utf16(bytes, u16::from_le_bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn extract_string_value(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if !line.contains(key) {
            continue;
        }
        let Some((left, right)) = line.split_once('=') else {
            continue;
        };
        if left.trim().trim_matches('"') != key {
            continue;
        }

        let value = right.trim().trim_end_matches(';').trim().trim_matches('"');
        if !value.is_empty() {
            return Some(value.replace("\\\"", "\"").replace("\\\\", "\\"));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_services_utilities_are_scanned_without_scanning_all_of_core_services() {
        let root = Path::new("/System/Library/CoreServices");
        let roots = app_roots();
        assert!(roots.contains(&root.join("Applications")));
        assert!(!roots.iter().any(|path| path == root));
    }

    #[test]
    fn only_system_finder_gets_the_fndr_exception() {
        let path = Path::new("/System/Library/CoreServices/Finder.app");
        let id = Some("com.apple.finder");
        assert!(is_application_package(path, "FNDR", id));
        assert!(!is_application_package(
            path,
            "FNDR",
            Some("com.example.other")
        ));
        assert!(!is_application_package(
            Path::new("/Applications/Finder.app"),
            "FNDR",
            id
        ));
    }

    #[test]
    fn only_system_passwords_gets_the_xpc_exception() {
        let path = Path::new("/System/Applications/Passwords.app");
        let id = Some("com.apple.Passwords");
        assert!(is_application_package(path, "XPC!", id));
        assert!(!is_application_package(
            path,
            "XPC!",
            Some("com.example.helper")
        ));
        assert!(!is_application_package(
            Path::new("/Applications/Passwords.app"),
            "XPC!",
            id
        ));
        assert!(!is_application_package(path, "BNDL", id));
    }
}
