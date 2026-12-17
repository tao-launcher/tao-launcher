//! Tao domain models and pure utilities shared across workspace crates.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResultKind {
    App,
    Command,
    File,
    Clipboard,
    Plugin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultItem {
    pub id: String,
    pub kind: ResultKind,
    pub title: String,
    pub subtitle: String,
    pub hint: String,
    /// Optional data URL for a real app icon. `None` means the frontend
    /// should use its generic type glyph.
    pub icon: Option<String>,
    pub score: f64,
    /// Present when a plugin result was surfaced via smart content-intent
    /// inference rather than direct name/keyword search (e.g. `"math"`,
    /// `"json"`, `"cidr"`, `"english"`, `"regex"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_type: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    All,
    Apps,
    Commands,
    Files,
    Clipboard,
    Plugins,
}

impl Scope {
    pub fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or("all") {
            "apps" => Self::Apps,
            "commands" => Self::Commands,
            "files" => Self::Files,
            "clipboard" => Self::Clipboard,
            "plugins" => Self::Plugins,
            _ => Self::All,
        }
    }
}

/// Current Unix timestamp in whole seconds.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Format an age relative to `now` in concise Chinese copy.
pub fn relative_time_zh(created_at: i64, now: i64) -> String {
    let age = (now - created_at).max(0);
    if age < 60 {
        "刚刚".to_owned()
    } else if age < 3_600 {
        format!("{} 分钟前", age / 60)
    } else if age < 86_400 {
        format!("{} 小时前", age / 3_600)
    } else {
        format!("{} 天前", age / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_parsing_falls_back_to_all() {
        assert_eq!(Scope::parse(None), Scope::All);
        assert_eq!(Scope::parse(Some("unknown")), Scope::All);
        assert_eq!(Scope::parse(Some("apps")), Scope::Apps);
        assert_eq!(Scope::parse(Some("commands")), Scope::Commands);
        assert_eq!(Scope::parse(Some("files")), Scope::Files);
        assert_eq!(Scope::parse(Some("clipboard")), Scope::Clipboard);
        assert_eq!(Scope::parse(Some("plugins")), Scope::Plugins);
    }

    #[test]
    fn relative_time_buckets() {
        assert_eq!(relative_time_zh(1_000, 1_030), "刚刚");
        assert_eq!(relative_time_zh(1_000, 1_120), "2 分钟前");
        assert_eq!(relative_time_zh(1_000, 8_200), "2 小时前");
        assert_eq!(relative_time_zh(1_000, 173_800), "2 天前");
    }
}
