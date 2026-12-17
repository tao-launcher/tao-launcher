//! Application index, Spotlight file search, ranking and fuzzy pinyin matching.

mod app_scan;
mod files;
mod rank;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;

use tao_core::{ResultItem, ResultKind, now_secs};

pub use files::search_files;
pub use rank::{SearchTerms, normalize_query};

use app_scan::{scan_app_roots, scan_installed_apps};
use rank::score_app;

#[derive(Debug, Clone)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    pub uses: u32,
    pub last_used_at: i64,
    pub system_uses: u32,
    pub system_last_used_at: i64,
    pub icon: Option<String>,
    pub icon_revision: String,
    /// Alternate names: localized Chinese/English names, bundle name, file stem
    /// and bilingual synonyms.
    pub aliases: Vec<String>,
    terms: SearchTerms,
}

impl AppEntry {
    pub fn new(
        id: String,
        name: String,
        path: PathBuf,
        bundle_id: Option<String>,
        aliases: Vec<String>,
        icon: Option<String>,
    ) -> Self {
        let terms = SearchTerms::new(&name, &aliases);

        Self {
            id,
            name,
            path,
            bundle_id,
            uses: 0,
            last_used_at: 0,
            system_uses: 0,
            system_last_used_at: 0,
            icon,
            icon_revision: String::new(),
            aliases,
            terms,
        }
    }

    pub(crate) fn effective_last_used_at(&self) -> i64 {
        self.last_used_at.max(self.system_last_used_at)
    }

    fn to_result_item(&self, score: f64) -> ResultItem {
        ResultItem {
            id: format!("app:{}", self.id),
            kind: ResultKind::App,
            title: self.name.clone(),
            subtitle: String::new(),
            hint: "打开 ↩".to_owned(),
            icon: self.icon.clone(),
            score,
            match_type: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct AppIndex {
    entries: Vec<AppEntry>,
}

impl AppIndex {
    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    pub fn scan() -> Self {
        Self {
            entries: scan_installed_apps(),
        }
    }

    /// Scan the given roots recursively, stopping at `.app` bundles.
    pub fn scan_roots(roots: &[PathBuf]) -> Self {
        Self {
            entries: scan_app_roots(roots),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn icon_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.icon.is_some())
            .count()
    }

    pub fn apply_usage(&mut self, usage: &HashMap<String, (u32, i64)>) {
        for entry in &mut self.entries {
            if let Some((uses, last_used_at)) = usage.get(&entry.id) {
                entry.uses = *uses;
                entry.last_used_at = *last_used_at;
            }
        }
    }

    pub fn reset_usage(&mut self) {
        for entry in &mut self.entries {
            entry.uses = 0;
            entry.last_used_at = 0;
        }
    }

    pub fn bump_usage(&mut self, entry_id: &str) -> Option<(u32, i64)> {
        let entry = self.entries.iter_mut().find(|entry| entry.id == entry_id)?;
        entry.uses = entry.uses.saturating_add(1);
        entry.last_used_at = now_secs();
        Some((entry.uses, entry.last_used_at))
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<ResultItem> {
        let query = normalize_query(query);
        let mut matches: Vec<(&AppEntry, f64)> = self
            .entries
            .iter()
            .filter_map(|entry| score_app(entry, &query).map(|score| (entry, score)))
            .collect();

        matches.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(Ordering::Equal)
                .then_with(|| right.0.uses.cmp(&left.0.uses))
                .then_with(|| right.0.system_uses.cmp(&left.0.system_uses))
                .then_with(|| {
                    right
                        .0
                        .effective_last_used_at()
                        .cmp(&left.0.effective_last_used_at())
                })
                .then_with(|| left.0.name.cmp(&right.0.name))
        });

        matches
            .into_iter()
            .take(limit)
            .map(|(entry, score)| entry.to_result_item(score))
            .collect()
    }

    pub fn get(&self, entry_id: &str) -> Option<&AppEntry> {
        self.entries.iter().find(|entry| entry.id == entry_id)
    }

    /// Keep icons from a previous index across background rescans.
    pub fn carry_over_icons(&mut self, previous: &AppIndex) {
        let icons: HashMap<_, _> = previous
            .entries
            .iter()
            .filter(|entry| entry.icon.is_some())
            .map(|entry| (entry.id.as_str(), entry))
            .collect();

        for entry in &mut self.entries {
            if entry.icon.is_none()
                && let Some(old) = icons.get(entry.id.as_str())
                && old.path == entry.path
                && old.icon_revision == entry.icon_revision
            {
                entry.icon.clone_from(&old.icon);
            }
        }
    }

    pub fn get_mut(&mut self, entry_id: &str) -> Option<&mut AppEntry> {
        self.entries.iter_mut().find(|entry| entry.id == entry_id)
    }

    pub fn invalidate_icon_for_path(&mut self, path: &std::path::Path) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.path == path) {
            entry.icon = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::app_scan::{bundle_has_icon_resource, should_index_discovered_app};
    use crate::files::{display_home_path, is_internal_home_file, parse_nul_terminated_paths};
    use crate::rank::pinyin_fields;

    fn app(name: &str, uses: u32) -> AppEntry {
        let mut entry = AppEntry::new(
            name.to_lowercase(),
            name.to_owned(),
            PathBuf::from(format!("/Applications/{name}.app")),
            Some(format!("com.example.{}", name.to_lowercase())),
            Vec::new(),
            None,
        );
        entry.uses = uses;
        entry
    }

    #[test]
    fn chinese_filename_alias_is_searchable() {
        let root =
            std::env::temp_dir().join(format!("tao-weread-{}-{}", std::process::id(), now_secs()));
        let contents = root.join("微信读书.app").join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDisplayName</key><string>WeRead</string>
<key>CFBundleName</key><string>WeRead</string>
<key>CFBundleIdentifier</key><string>com.tencent.weread</string>
</dict></plist>"#,
        )
        .unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.bundle_id.as_deref() == Some("com.tencent.weread"))
            .expect("WeRead should be indexed");

        assert_eq!(entry.name, "微信读书");
        assert!(entry.aliases.iter().any(|alias| alias == "WeRead"));
        assert!(!index.search("微信读书", 10).is_empty());
        assert!(!index.search("wxds", 10).is_empty());
        assert!(!index.search("weread", 10).is_empty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn localized_chinese_name_is_used_and_aliases_remain_searchable() {
        let root = std::env::temp_dir().join(format!(
            "tao-localized-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let contents = root.join("WeRead.app").join("Contents");
        let resources = contents.join("Resources").join("zh-Hans.lproj");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDisplayName</key><string>WeRead</string>
<key>CFBundleName</key><string>WeRead</string>
<key>CFBundleIdentifier</key><string>com.tencent.weread.localized</string>
</dict></plist>"#,
        )
        .unwrap();
        std::fs::write(
            resources.join("InfoPlist.strings"),
            "\"CFBundleDisplayName\" = \"微信读书\";\n\"CFBundleName\" = \"微信读书\";\n",
        )
        .unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.bundle_id.as_deref() == Some("com.tencent.weread.localized"))
            .expect("localized WeRead should be indexed");

        assert_eq!(entry.name, "微信读书");
        assert!(entry.aliases.iter().any(|alias| alias == "WeRead"));
        assert!(!index.search("微信读书", 10).is_empty());
        assert!(!index.search("wxds", 10).is_empty());
        assert!(!index.search("weread", 10).is_empty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parses_loctable_and_builtin_bilingual_synonyms() {
        let root = std::env::temp_dir().join(format!(
            "tao-loctable-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let contents = root.join("Terminal.app").join("Contents");
        let resources = contents.join("Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Terminal</string>
<key>CFBundleIdentifier</key><string>com.apple.Terminal</string>
</dict></plist>"#,
        )
        .unwrap();
        std::fs::write(
            resources.join("InfoPlist.loctable"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>zh_CN</key><dict><key>CFBundleDisplayName</key><string>终端</string></dict>
<key>en</key><dict><key>CFBundleDisplayName</key><string>Terminal</string></dict>
</dict></plist>"#,
        )
        .unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        let entry = index.get("com.apple.Terminal").expect("Terminal indexed");
        assert_eq!(entry.name, "终端");
        assert!(!index.search("terminal", 5).is_empty());
        assert!(!index.search("终端", 5).is_empty());
        assert!(!index.search("zd", 5).is_empty());
        assert!(!index.search("minglinghang", 5).is_empty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(target_os = "macos")]
    fn assert_system_app_search(path: &Path, bundle_id: &str, queries: &[&str]) {
        if !path.is_dir() {
            return; // System apps and their locations vary by macOS version.
        }
        let index = AppIndex::scan_roots(&[path.parent().unwrap().to_owned()]);
        let entry = index
            .get(bundle_id)
            .unwrap_or_else(|| panic!("{bundle_id} not indexed"));
        assert_eq!(entry.path, path);
        assert!(bundle_has_icon_resource(path));
        let expected = format!("app:{bundle_id}");
        for query in queries {
            assert!(
                index
                    .search(query, 16)
                    .iter()
                    .any(|item| item.id == expected),
                "{bundle_id} missing for {query}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finds_system_passwords_by_english_chinese_and_pinyin() {
        assert_system_app_search(
            Path::new("/System/Applications/Passwords.app"),
            "com.apple.Passwords",
            &["password", "Passwords", "密码", "mima"],
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finds_keychain_access_by_english_chinese_and_pinyin() {
        assert_system_app_search(
            Path::new("/System/Library/CoreServices/Applications/Keychain Access.app"),
            "com.apple.keychainaccess",
            &[
                "钥匙串",
                "钥匙串访问",
                "Keychain",
                "Keychain Access",
                "yaoshichuan",
            ],
        );
    }

    #[test]
    fn excludes_background_only_and_detects_missing_bundle_icons() {
        let root =
            std::env::temp_dir().join(format!("tao-bgonly-{}-{}", std::process::id(), now_secs()));
        let cli_contents = root.join("WeChatPayCLI.app").join("Contents");
        std::fs::create_dir_all(&cli_contents).unwrap();
        std::fs::write(
            cli_contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>WeChatPayCLI</string>
<key>LSBackgroundOnly</key><true/>
</dict></plist>"#,
        )
        .unwrap();

        assert!(!bundle_has_icon_resource(&root.join("WeChatPayCLI.app")));
        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        assert!(
            index.is_empty(),
            "LSBackgroundOnly CLI bundle must be filtered"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn fuzzy_pinyin_matches_mixed_midword_skipped_and_phonetic_variants() {
        let index = AppIndex {
            entries: vec![
                app("微信读书", 0),
                app("系统设置", 0),
                app("终端", 0),
                app("钉钉", 0),
                app("网易云音乐", 0),
            ],
        };

        // Mixed initials + full pinyin
        assert_eq!(index.search("wxdu", 5)[0].title, "微信读书");
        assert_eq!(index.search("weixds", 5)[0].title, "微信读书");
        // Polyphonic characters (`乐`: yue / le)
        assert_eq!(index.search("wyy", 5)[0].title, "网易云音乐");
        assert_eq!(index.search("yinyue", 5)[0].title, "网易云音乐");
        // Mid-word pinyin & initials
        assert_eq!(index.search("dushu", 5)[0].title, "微信读书");
        assert_eq!(index.search("shezhi", 5)[0].title, "系统设置");
        assert_eq!(index.search("sz", 5)[0].title, "系统设置");
        // Skipped syllable
        assert_eq!(index.search("wxshu", 5)[0].title, "微信读书");
        // Phonetic fuzzy (`zh/z`, `sh/s`, `in/ing`)
        assert_eq!(index.search("zongduan", 5)[0].title, "终端");
        assert_eq!(index.search("weixingdusu", 5)[0].title, "微信读书");
        assert_eq!(index.search("dindin", 5)[0].title, "钉钉");
        assert_eq!(index.search("xitongsezi", 5)[0].title, "系统设置");
    }

    #[test]
    fn secondary_alias_pinyin_and_initials_match() {
        let entry = AppEntry::new(
            "com.example.multi".to_owned(),
            "CodeRunner".to_owned(),
            PathBuf::from("/Applications/CodeRunner.app"),
            Some("com.example.multi".to_owned()),
            vec!["FirstAlias".to_owned(), "代码助手".to_owned()],
            None,
        );
        let index = AppIndex {
            entries: vec![entry],
        };

        assert_eq!(index.search("daimazhushou", 5).len(), 1);
        assert_eq!(index.search("dmzs", 5).len(), 1);
    }

    #[test]
    fn indexes_app_without_info_plist() {
        let root = std::env::temp_dir().join(format!(
            "tao-no-plist-{}-{}",
            std::process::id(),
            now_secs()
        ));
        std::fs::create_dir_all(root.join("Plain.app").join("Contents")).unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        assert!(index.entries.iter().any(|entry| entry.name == "Plain"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn indexes_chinese_app_file_without_contents() {
        let root =
            std::env::temp_dir().join(format!("tao-alias-{}-{}", std::process::id(), now_secs()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("微信读书.app"), b"alias").unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.name == "微信读书")
            .expect("Chinese alias filename should be indexed");

        assert!(entry.path.ends_with(Path::new("微信读书.app")));
        assert!(!index.search("微信读书", 10).is_empty());
        assert!(!index.search("wxds", 10).is_empty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn chinese_pinyin_and_initials() {
        let (pinyin, initials) = pinyin_fields("微信");
        assert_eq!(pinyin, "weixin");
        assert_eq!(initials, "wx");
    }

    #[test]
    fn chinese_query_matches_initials() {
        let index = AppIndex {
            entries: vec![app("微信", 0), app("Safari", 0)],
        };
        let results = index.search("wx", 10);
        assert_eq!(
            results.first().map(|item| item.title.as_str()),
            Some("微信")
        );
    }

    #[test]
    fn prefix_beats_contains() {
        let index = AppIndex {
            entries: vec![app("System Settings", 0), app("Settings", 0)],
        };
        let results = index.search("set", 10);
        assert_eq!(
            results.first().map(|item| item.title.as_str()),
            Some("Settings")
        );
    }

    #[test]
    fn empty_query_orders_by_usage_heat_without_low_cap() {
        let mut heavy = app("WeChat", 60);
        heavy.last_used_at = 1_700_000_000;
        let mut medium = app("Safari", 20);
        medium.last_used_at = 1_700_000_500;
        let mut system_hot = app("Terminal", 0);
        system_hot.system_uses = 120;
        let unused = app("Automator", 0);

        let index = AppIndex {
            entries: vec![unused, system_hot, medium, heavy],
        };
        let titles: Vec<_> = index
            .search("", 10)
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(titles, vec!["WeChat", "Safari", "Terminal", "Automator"]);
    }

    #[test]
    fn empty_query_prefers_more_recent_app_when_uses_tie() {
        let mut older = app("Alpha", 2);
        older.last_used_at = 1_700_000_000;
        let mut newer = app("Beta", 2);
        newer.last_used_at = 1_700_000_500;

        let index = AppIndex {
            entries: vec![older, newer],
        };
        let results = index.search("", 10);
        assert_eq!(
            results.first().map(|item| item.title.as_str()),
            Some("Beta")
        );
    }

    #[test]
    #[ignore = "requires macOS Spotlight index of the workspace"]
    fn live_mdfind_search() {
        let results = search_files("implementation-status.md", 10);
        assert!(
            !results.is_empty(),
            "expected Spotlight to find implementation-status.md"
        );
    }

    #[test]
    fn scans_nested_app_bundles() {
        let root =
            std::env::temp_dir().join(format!("tao-scan-{}-{}", std::process::id(), now_secs()));
        let contents = root.join("Vendor").join("Demo.app").join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Demo</string>
<key>CFBundleIdentifier</key><string>com.example.demo</string>
</dict></plist>"#,
        )
        .unwrap();

        let index = AppIndex::scan_roots(std::slice::from_ref(&root));
        assert!(
            index.entries.iter().any(|entry| entry.name == "Demo"),
            "nested .app should be indexed"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn subsequence_matching() {
        let index = AppIndex {
            entries: vec![app("Visual Studio Code", 0)],
        };
        let results = index.search("vsc", 10);
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn filters_nested_dev_build_and_hidden_apps() {
        assert!(should_index_discovered_app(Path::new(
            "/Applications/Safari.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Applications/Foo.app/Contents/Frameworks/Bar.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/System/Library/PrivateFrameworks/Baz.framework/Resources/Helper.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Applications/README.txt"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Library/Developer/CoreSimulator/Devices/ABC/data/Containers/Bundle/Application/iOS.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Users/example/workspace/demo/target/debug/bundle/macos/WeChatPayCLI.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Users/example/.cache/tools/Helper.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/opt/homebrew/Cellar/pkg/1.0/Foo.app"
        )));
    }

    #[test]
    fn carries_icons_across_background_rescan() {
        let mut previous_wechat = app("WeChat", 0);
        previous_wechat.icon = Some("data:image/png;base64,wechat".to_owned());
        let previous = AppIndex {
            entries: vec![previous_wechat],
        };

        let mut next = AppIndex {
            entries: vec![app("WeChat", 0), app("Safari", 0)],
        };
        next.carry_over_icons(&previous);

        assert_eq!(
            next.entries
                .iter()
                .find(|entry| entry.name == "WeChat")
                .and_then(|entry| entry.icon.as_deref()),
            Some("data:image/png;base64,wechat")
        );
        assert!(
            next.entries
                .iter()
                .find(|entry| entry.name == "Safari")
                .is_some_and(|entry| entry.icon.is_none())
        );
    }

    #[test]
    fn moved_or_upgraded_apps_do_not_inherit_old_icons() {
        let mut old = app("Reader", 0);
        old.icon = Some("png".into());
        let previous = AppIndex::from_entries(vec![old]);
        for change_path in [true, false] {
            let mut updated = app("Reader", 0);
            if change_path {
                updated.path = "/Applications/Books/Reader.app".into();
            } else {
                updated.icon_revision = "new".into();
            }
            let mut index = AppIndex::from_entries(vec![updated]);
            index.carry_over_icons(&previous);
            assert_eq!(index.icon_count(), 0);
        }
    }

    #[test]
    fn filters_system_internal_apps_from_discovery() {
        assert!(should_index_discovered_app(Path::new(
            "/System/Applications/Utilities/Terminal.app"
        )));
        assert!(should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/Finder.app"
        )));
        assert!(should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/Applications/Keychain Access.app"
        )));
        assert!(should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/Applications/Directory Utility.app"
        )));
        assert!(should_index_discovered_app(Path::new(
            "/Users/example/Downloads/MyApp.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/Dock.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/ApplicationsBackup/Helper.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/System/Library/CoreServices/Applications/Example.app/Contents/Helpers/Helper.app"
        )));
        assert!(!should_index_discovered_app(Path::new(
            "/Library/Apple/System/Library/CoreServices/Setup Assistant.app"
        )));

        let home = std::env::var("HOME").expect("HOME should be set during tests");
        let hidden =
            PathBuf::from(home).join("Library/Application Support/Setapp/Apps/Example.app");
        assert!(!should_index_discovered_app(&hidden));
    }

    #[test]
    fn filters_internal_file_results() {
        let home = Path::new("/Users/example");
        assert!(is_internal_home_file(
            &home.join("Library/Application Support/Google/Chrome/Default/IndexedDB/blob"),
            home
        ));
        assert!(is_internal_home_file(
            &home.join("workspace/app/.git/config"),
            home
        ));
        assert!(is_internal_home_file(
            &home.join("workspace/app/node_modules/pkg/index.js"),
            home
        ));
        assert!(is_internal_home_file(
            &home.join("Downloads/Example.app/Contents/Info.plist"),
            home
        ));
        assert!(is_internal_home_file(
            &home.join("Pictures/Photos Library.photoslibrary/database"),
            home
        ));
        assert!(!is_internal_home_file(
            &home.join("Downloads/微信读书笔记/围城.md"),
            home
        ));
        assert!(!is_internal_home_file(
            &home.join("workspace/tao/README.md"),
            home
        ));
        assert!(!is_internal_home_file(
            &home.join("Library/Mobile Documents/com~apple~CloudDocs/Notes/idea.md"),
            home
        ));
        assert!(!is_internal_home_file(
            &home.join("Library/CloudStorage/Dropbox/notes.md"),
            home
        ));
    }

    #[test]
    fn abbreviates_home_paths() {
        let home = Path::new("/Users/example");
        assert_eq!(
            display_home_path(Path::new("/Users/example/Downloads/notes"), home),
            "~/Downloads/notes"
        );
        assert_eq!(display_home_path(home, home), "~");
        assert_eq!(
            display_home_path(
                Path::new("/Users/example/Library/Mobile Documents/com~apple~CloudDocs/Notes"),
                home
            ),
            "iCloud Drive/Notes"
        );
        assert_eq!(
            display_home_path(
                Path::new("/Users/example/Library/CloudStorage/Dropbox"),
                home
            ),
            "CloudStorage/Dropbox"
        );
        assert_eq!(
            display_home_path(Path::new("/opt/homebrew"), home),
            "/opt/homebrew"
        );
    }

    #[test]
    fn drops_truncated_trailing_mdfind_chunk() {
        let bytes = b"/Users/example/a.md\0/Users/example/b.md\0/Users/example/incompl";
        let paths = parse_nul_terminated_paths(bytes);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/Users/example/a.md"),
                PathBuf::from("/Users/example/b.md")
            ]
        );
    }
}
