use std::path::{Path, PathBuf};

const LAUNCH_AGENT_LABEL: &str = "app.tao.desktop";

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

/// Enable or disable macOS login LaunchAgent (`~/Library/LaunchAgents/app.tao.desktop.plist`).
#[cfg(target_os = "macos")]
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let plist_path =
        launch_agent_plist_path().ok_or_else(|| "无法定位用户 LaunchAgents 目录".to_owned())?;

    if !enabled {
        if plist_path.exists() {
            std::fs::remove_file(&plist_path)
                .map_err(|error| format!("移除开机自启配置失败：{error}"))?;
        }
        return Ok(());
    }

    let exe = std::env::current_exe().map_err(|error| format!("无法获取当前程序路径：{error}"))?;
    if let Some(parent) = plist_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建 LaunchAgents 目录失败：{error}"))?;
    }

    let content = build_launch_agent_plist(&exe);
    std::fs::write(&plist_path, content).map_err(|error| format!("写入开机自启配置失败：{error}"))
}

#[cfg(not(target_os = "macos"))]
pub fn set_autostart_enabled(_enabled: bool) -> Result<(), String> {
    Err("仅 macOS 支持开机自启动".to_owned())
}

fn build_launch_agent_plist(exe_path: &Path) -> String {
    let escaped = xml_escape(&exe_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <false/>
</dict>
</plist>
"#
    )
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_xml_in_launch_agent_plist() {
        let plist = build_launch_agent_plist(Path::new("/Applications/Tao & Co.app/MacOS/tao"));
        assert!(plist.contains("<string>app.tao.desktop</string>"));
        assert!(plist.contains("/Applications/Tao &amp; Co.app/MacOS/tao"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }
}
