#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
const LAUNCH_AGENT_LABEL: &str = "app.tao.desktop";

#[cfg(target_os = "macos")]
fn launch_agent_plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")),
    )
}

#[cfg(target_os = "macos")]
pub fn is_autostart_enabled() -> bool {
    launch_agent_plist_path().is_some_and(|path| path.is_file())
}

#[cfg(not(target_os = "macos"))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn set_autostart_at(plist_path: &Path, enabled: bool) -> Result<(), String> {
    if !enabled {
        return match std::fs::remove_file(plist_path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("移除开机自启配置失败：{error}")),
        };
    }

    let exe = std::env::current_exe().map_err(|error| format!("无法获取当前程序路径：{error}"))?;
    validate_autostart_exe(&exe)?;
    if let Some(parent) = plist_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建 LaunchAgents 目录失败：{error}"))?;
    }

    save_launch_agent(plist_path, &build_launch_agent_plist(&exe))
}

/// Revert a login-item change if the enclosing settings transaction fails.
/// Keep the exact original plist even when another application copy is running.
pub fn with_autostart_change(
    enabled: Option<bool>,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let Some(enabled) = enabled.filter(|&value| value != is_autostart_enabled()) else {
            return commit();
        };
        let path = launch_agent_plist_path().ok_or("无法定位用户 LaunchAgents 目录")?;
        change_and_commit(&path, enabled, commit)
    }
    #[cfg(not(target_os = "macos"))]
    if enabled == Some(true) {
        Err("仅 macOS 支持开机自启动".to_owned())
    } else {
        commit()
    }
}

#[cfg(target_os = "macos")]
fn change_and_commit(
    path: &Path,
    enabled: bool,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let previous = if enabled {
        None
    } else {
        Some(std::fs::read(path).map_err(|e| format!("读取原开机自启配置失败：{e}"))?)
    };
    set_autostart_at(path, enabled)?;
    commit().map_err(|mut error| {
        let restored = match previous {
            Some(bytes) => persist_agent_bytes(path, &bytes),
            None => set_autostart_at(path, false),
        };
        if let Err(rollback) = restored {
            error.push_str(&format!("，恢复开机自启失败：{rollback}"));
        }
        error
    })
}

#[cfg(target_os = "macos")]
fn temporary_location(exe: &Path) -> bool {
    // App Translocation mounts live under the per-user var/folders tree.
    if [
        "/Volumes",
        "/tmp",
        "/private/tmp",
        "/var/tmp",
        "/private/var/tmp",
        "/var/folders",
        "/private/var/folders",
    ]
    .iter()
    .any(|root| exe.starts_with(root))
    {
        return true;
    }

    // Strip the user name before matching Downloads or Cargo output paths.
    let relative = std::env::var_os("HOME")
        .and_then(|home| exe.strip_prefix(home).ok())
        .or_else(|| {
            let mut parts = exe.strip_prefix("/Users").ok()?.components();
            parts.next()?;
            Some(parts.as_path())
        });
    if relative.is_some_and(|path| path.starts_with("Downloads")) {
        return true;
    }
    relative.unwrap_or(exe).ancestors().any(|dir| {
        dir.ends_with("target/debug")
            || dir.ends_with("target/release")
            || (dir.ends_with("bundle/macos") && dir.ancestors().any(|p| p.ends_with("target")))
    })
}

#[cfg(target_os = "macos")]
fn validate_autostart_exe(exe: &Path) -> Result<(), String> {
    if temporary_location(exe) {
        return Err(
            "无法为磁盘映像、移动卷、临时目录、下载或构建目录中的应用开启开机自启，请先移入“应用程序”文件夹"
                .to_owned(),
        );
    }
    if !exe.is_absolute() || crate::enclosing_app_bundle(exe).is_none() {
        return Err("仅支持为已安装的 .app 应用包开启开机自启".to_owned());
    }
    Ok(())
}

/// Repair a LaunchAgent that still points at a previous install path (for
/// example after the app was moved into `/Applications`).
#[cfg(target_os = "macos")]
pub fn reconcile_autostart_path() {
    let Some(plist_path) = launch_agent_plist_path() else {
        return;
    };
    if !plist_path.is_file() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = repair_launch_agent(&plist_path, &exe);
}

#[cfg(not(target_os = "macos"))]
pub fn reconcile_autostart_path() {}

#[cfg(target_os = "macos")]
fn repair_launch_agent(path: &Path, exe: &Path) -> Result<(), String> {
    validate_autostart_exe(exe)?;
    let mut agent = plist::Value::from_file(path).map_err(|e| e.to_string())?;
    let Some(dict) = agent.as_dictionary_mut() else {
        return Ok(());
    };
    if dict.get("Label").and_then(plist::Value::as_string) != Some(LAUNCH_AGENT_LABEL)
        || dict.contains_key("Program")
    {
        return Ok(());
    }
    let Some(first) = dict
        .get_mut("ProgramArguments")
        .and_then(plist::Value::as_array_mut)
        .and_then(|args| args.first_mut())
    else {
        return Ok(());
    };
    let Some(previous) = first.as_string().map(Path::new) else {
        return Ok(());
    };
    if previous == exe || !previous.is_absolute() {
        return Ok(());
    }
    // An inaccessible path may still be valid. Leave it and any working
    // installation alone when the user launches a second copy.
    let installed = exe.starts_with("/Applications")
        || std::env::var_os("HOME")
            .is_some_and(|home| exe.starts_with(PathBuf::from(home).join("Applications")));
    let replacing_temporary = installed && temporary_location(previous);
    if !replacing_temporary && !matches!(previous.try_exists(), Ok(false)) {
        return Ok(());
    }
    *first = plist::Value::String(exe.to_string_lossy().into_owned());
    save_launch_agent(path, &agent)
}

#[cfg(target_os = "macos")]
fn build_launch_agent_plist(exe: &Path) -> plist::Value {
    let mut agent = plist::Dictionary::new();
    agent.insert("Label".into(), LAUNCH_AGENT_LABEL.into());
    agent.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![exe.to_string_lossy().into_owned().into()]),
    );
    agent.insert("RunAtLoad".into(), true.into());
    agent.insert("KeepAlive".into(), false.into());
    plist::Value::Dictionary(agent)
}

#[cfg(target_os = "macos")]
fn save_launch_agent(path: &Path, agent: &plist::Value) -> Result<(), String> {
    let mut bytes = Vec::new();
    agent
        .to_writer_xml(&mut bytes)
        .map_err(|e| format!("编码开机自启配置失败：{e}"))?;
    persist_agent_bytes(path, &bytes)
}

#[cfg(target_os = "macos")]
fn persist_agent_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;

    let parent = path.parent().ok_or("无法定位 LaunchAgents 目录")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .map_err(|e| format!("写入开机自启配置失败：{e}"))?;
    file.persist(path)
        .map_err(|e| format!("替换开机自启配置失败：{e}"))?;
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn repair_preserves_a_working_installation_and_other_plist_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.plist");
        let old = dir.path().join("Tao & Co.app/Contents/MacOS/tao");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, []).unwrap();
        let mut agent = build_launch_agent_plist(&old);
        agent
            .as_dictionary_mut()
            .unwrap()
            .insert("KeepAlive".into(), true.into());
        save_launch_agent(&path, &agent).unwrap();
        let new = Path::new("/opt/Tao.app/Contents/MacOS/tao");
        repair_launch_agent(&path, new).unwrap();
        assert_eq!(plist::Value::from_file(&path).unwrap(), agent);
        std::fs::remove_file(&old).unwrap();
        repair_launch_agent(&path, new).unwrap();
        let mut expected = build_launch_agent_plist(new);
        expected
            .as_dictionary_mut()
            .unwrap()
            .insert("KeepAlive".into(), true.into());
        assert_eq!(plist::Value::from_file(&path).unwrap(), expected);
    }

    #[test]
    fn repairs_stale_unbundled_paths_but_keeps_existing_custom_launchers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.plist");
        let old = dir.path().join("tao");
        std::fs::write(&old, []).unwrap();
        let original = build_launch_agent_plist(&old);
        save_launch_agent(&path, &original).unwrap();
        let new = Path::new("/opt/Tao.app/Contents/MacOS/tao");
        repair_launch_agent(&path, new).unwrap();
        assert_eq!(plist::Value::from_file(&path).unwrap(), original);
        std::fs::remove_file(old).unwrap();
        repair_launch_agent(&path, new).unwrap();
        assert_eq!(
            plist::Value::from_file(&path).unwrap(),
            build_launch_agent_plist(new)
        );
    }

    #[test]
    fn installed_app_replaces_a_legacy_development_binary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.plist");
        let old = dir.path().join("target/debug/tao");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, []).unwrap();
        let installed = Path::new("/Applications/Tao.app/Contents/MacOS/tao");
        save_launch_agent(&path, &build_launch_agent_plist(&old)).unwrap();
        repair_launch_agent(&path, installed).unwrap();
        assert_eq!(
            plist::Value::from_file(path).unwrap(),
            build_launch_agent_plist(installed)
        );
    }

    #[test]
    fn failed_settings_commit_restores_the_original_binary_plist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.plist");
        let agent = build_launch_agent_plist(Path::new("/Applications/Tao.app/Contents/MacOS/tao"));
        agent.to_file_binary(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let error = change_and_commit(&path, false, || {
            assert!(!path.exists());
            Err("save failed".into())
        })
        .unwrap_err();
        assert_eq!(error, "save failed");
        assert_eq!(std::fs::read(&path).unwrap(), original);
        change_and_commit(&path, false, || Ok(())).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn transient_copies_are_never_registered() {
        for root in [
            "/private/var/folders/abc/T/AppTranslocation/id/d",
            "/Users/test/Downloads",
            "/Users/test/tao/target/debug/bundle/macos",
            "/tmp",
            "/private/tmp",
            "/private/var/folders/abc/T",
            "/var/folders/abc/T",
            "/Users/test/tao/target/aarch64-apple-darwin/release/bundle/macos",
        ] {
            assert!(
                validate_autostart_exe(&Path::new(root).join("Tao.app/Contents/MacOS/tao"))
                    .is_err()
            );
        }
    }

    #[test]
    fn only_the_downloads_folder_and_build_outputs_are_temporary() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert!(temporary_location(
            &home.join("Downloads/Tao.app/Contents/MacOS/tao")
        ));
        for root in [
            "/Users/target/Applications",
            "/Users/target/debug",
            "/Users/test/work/Downloads",
            "/Users/Downloads/Applications",
            "/Applications/Downloads",
            "/Applications/target",
            "/opt/AppTranslocation",
        ] {
            assert!(
                validate_autostart_exe(&Path::new(root).join("Tao.app/Contents/MacOS/tao")).is_ok()
            );
        }
    }

    #[test]
    fn autostart_requires_an_installed_app_bundle() {
        assert!(
            validate_autostart_exe(Path::new("/Applications/Tao.app/Contents/MacOS/tao")).is_ok()
        );
        assert!(
            validate_autostart_exe(Path::new("/Users/dev/tao-launcher/target/debug/tao")).is_err()
        );
        assert!(
            validate_autostart_exe(Path::new("/Volumes/Tao/Tao.app/Contents/MacOS/tao")).is_err()
        );
    }
}
