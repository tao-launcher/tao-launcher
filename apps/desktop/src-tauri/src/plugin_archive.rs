use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tao_core::now_secs;
use tao_plugin_host::{PluginManifest, allowed_asset_mime, valid_id, validate_plugin_dir};

pub const MAX_ARCHIVE_BYTES: usize = 50 * 1024 * 1024;
const MAX_SINGLE_ASSET_BYTES: usize = 20 * 1024 * 1024;
const MAX_UNCOMPRESSED_BYTES: usize = 200 * 1024 * 1024;
const MAX_ARCHIVE_FILES: usize = 5_000;

static NEXT_STAGING_SEQ: AtomicU64 = AtomicU64::new(1);

fn default_api_version() -> u32 {
    1
}

/// The same fields travel from the registry to the store card and back. Local
/// entries have no archive digest and cannot be used as install requests.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginRelease {
    pub id: String,
    pub version: String,
    pub sha256: Option<String>,
    #[serde(default = "default_api_version")]
    pub api_version: u32,
    pub min_host_version: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub network_allow: Vec<String>,
}

impl PluginRelease {
    pub fn local(manifest: &PluginManifest) -> Self {
        Self {
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            sha256: None,
            api_version: manifest.api_version,
            min_host_version: manifest.min_host_version.clone(),
            permissions: manifest.permissions.clone(),
            network_allow: manifest.network_allow.clone(),
        }
    }

    pub fn digest(&self) -> Result<String, String> {
        normalize_sha256(self.sha256.as_deref().unwrap_or_default())
    }

    fn validate_manifest(&self, manifest: &PluginManifest) -> Result<(), String> {
        if manifest.dev_url.is_some() {
            return Err("安全校验失败：远端插件包禁止包含 devUrl".to_owned());
        }
        if manifest.id != self.id
            || manifest.version != self.version
            || manifest.api_version != self.api_version
            || manifest.min_host_version != self.min_host_version
        {
            return Err("插件包的标识或版本要求与商店索引不一致，已取消安装".to_owned());
        }
        if !same_members(&manifest.permissions, &self.permissions)
            || !same_members(&manifest.network_allow, &self.network_allow)
        {
            return Err("插件包的权限或网络域名与商店展示不一致，已取消安装".to_owned());
        }
        Ok(())
    }
}

fn same_members(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<HashSet<_>>() == b.iter().collect::<HashSet<_>>()
}

pub fn normalize_sha256(raw: &str) -> Result<String, String> {
    let clean = raw.trim().to_ascii_lowercase();
    if clean.len() != 64 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("插件索引缺少有效的 SHA-256 校验值".to_owned());
    }
    Ok(clean)
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let actual = hex::encode(Sha256::digest(bytes));
    if actual != expected_hex {
        return Err(format!(
            "插件包 SHA-256 校验失败（预期 {}…，实际 {}…）",
            &expected_hex[..12],
            &actual[..12]
        ));
    }
    Ok(())
}

pub fn install_archive_atomically(
    archive_bytes: &[u8],
    release: &PluginRelease,
    user_plugin_dir: &Path,
) -> Result<(), String> {
    let expected_plugin_id = &release.id;
    if !valid_id(expected_plugin_id) {
        return Err("无效的插件 ID".to_owned());
    }
    verify_sha256(archive_bytes, &release.digest()?)?;
    std::fs::create_dir_all(user_plugin_dir)
        .map_err(|error| format!("无法创建用户插件目录：{error}"))?;

    let target_dir = user_plugin_dir.join(expected_plugin_id);
    let mut existing_dirs = find_user_plugin_dirs(user_plugin_dir, expected_plugin_id)?;
    // A directory name alone does not establish plugin ownership. This also
    // handles case-insensitive volumes where the actual spelling can differ.
    let had_target = match std::fs::symlink_metadata(&target_dir) {
        Ok(meta) => {
            let target = std::fs::canonicalize(&target_dir).map_err(|e| e.to_string())?;
            let same_dir = existing_dirs
                .iter()
                .position(|dir| std::fs::canonicalize(dir).is_ok_and(|path| path == target));
            let Some(index) = same_dir.filter(|_| meta.is_dir()) else {
                return Err("安装目录已被其他文件或插件占用，请检查本地插件目录".to_owned());
            };
            existing_dirs.swap_remove(index);
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("读取安装目录失败：{e}")),
    };

    let seq = NEXT_STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
    let stamp = format!("{}-{}-{seq}", std::process::id(), now_secs());
    let staging_dir = user_plugin_dir.join(format!(".staging-{expected_plugin_id}-{stamp}"));
    let backup_dir = user_plugin_dir.join(format!(".backup-{expected_plugin_id}-{stamp}"));

    std::fs::create_dir_all(&staging_dir)
        .map_err(|error| format!("无法创建临时解压目录：{error}"))?;

    let staged_result = (|| -> Result<(), String> {
        extract_tao_archive(archive_bytes, &staging_dir)?;

        let installed = validate_plugin_dir(&staging_dir)
            .map_err(|reason| format!("插件包校验未通过：{reason}"))?;
        release.validate_manifest(&installed.manifest)
    })();

    if let Err(error) = staged_result {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(error);
    }

    if had_target {
        std::fs::rename(&target_dir, &backup_dir).map_err(|error| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            format!("备份旧版插件失败：{error}")
        })?;
    }

    if let Err(error) = std::fs::rename(&staging_dir, &target_dir) {
        if had_target {
            let _ = std::fs::rename(&backup_dir, &target_dir);
        }
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(format!("替换插件目录失败：{error}"));
    }

    if had_target {
        let _ = remove_plugin_path(&backup_dir);
    }
    for old_dir in existing_dirs {
        let _ = remove_plugin_path(&old_dir);
    }

    Ok(())
}

pub fn find_user_plugin_dirs(
    user_plugin_dir: &Path,
    plugin_id: &str,
) -> Result<Vec<PathBuf>, String> {
    #[derive(serde::Deserialize)]
    struct Identity {
        id: String,
    }

    let entries =
        std::fs::read_dir(user_plugin_dir).map_err(|e| format!("读取插件目录失败：{e}"))?;
    let mut matched = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取插件目录失败：{e}"))?;
        if entry.file_name().to_string_lossy().starts_with('.')
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let path = entry.path();
        let identity = std::fs::read(path.join("plugin.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Identity>(&bytes).ok());
        if identity.is_some_and(|plugin| plugin.id == plugin_id) {
            matched.push(path);
        }
    }
    Ok(matched)
}

pub fn remove_plugin_path(path: &Path) -> Result<(), String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|error| format!("读取插件路径失败：{error}"))?;
    if meta.file_type().is_symlink() || meta.is_file() {
        std::fs::remove_file(path).map_err(|error| format!("删除插件链接失败：{error}"))
    } else {
        std::fs::remove_dir_all(path).map_err(|error| format!("删除插件目录失败：{error}"))
    }
}

/// Hardened PKZIP 2.0 extractor for `.tao` packages. Enforces path traversal
/// guards, extension allowlisting, symlink rejection, CRC-32 verification, and
/// streaming decompression caps to prevent ZIP bombs.
pub fn extract_tao_archive(archive: &[u8], dest_dir: &Path) -> Result<usize, String> {
    const EOCD_SIG: u32 = 0x0605_4b50;
    const CD_SIG: u32 = 0x0201_4b50;
    const LFH_SIG: u32 = 0x0403_4b50;

    if archive.len() < 22 {
        return Err("无效的 .tao 压缩包（文件过短）".to_owned());
    }

    let min_eocd_pos = archive.len().saturating_sub(22 + 65_535);
    let mut eocd_pos = None;
    for pos in (min_eocd_pos..=archive.len() - 22).rev() {
        if read_u32_le(archive, pos) == Some(EOCD_SIG) {
            let comment_len = read_u16_le(archive, pos + 20).unwrap_or(0) as usize;
            if pos + 22 + comment_len == archive.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos.ok_or_else(|| "无效的 .tao 压缩包（未找到 ZIP 目录尾）".to_owned())?;

    let disk_num = read_u16_le(archive, eocd_pos + 4).unwrap_or(0);
    let cd_start_disk = read_u16_le(archive, eocd_pos + 6).unwrap_or(0);
    let entries_count = read_u16_le(archive, eocd_pos + 8).unwrap_or(0) as usize;
    let total_entries = read_u16_le(archive, eocd_pos + 10).unwrap_or(0) as usize;
    let cd_size = read_u32_le(archive, eocd_pos + 12).unwrap_or(0) as usize;
    let cd_offset = read_u32_le(archive, eocd_pos + 16).unwrap_or(0) as usize;

    if disk_num != 0 || cd_start_disk != 0 || entries_count != total_entries {
        return Err("不支持分卷 ZIP 插件包".to_owned());
    }
    if entries_count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("不支持 ZIP64 插件包".to_owned());
    }
    if entries_count > MAX_ARCHIVE_FILES {
        return Err(format!("插件包文件数量超过上限（{MAX_ARCHIVE_FILES}）"));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|end| *end <= eocd_pos)
        .ok_or_else(|| "无效的 .tao 中央目录偏移".to_owned())?;

    let mut cursor = cd_offset;
    let mut seen_paths = HashSet::new();
    let mut total_extracted: usize = 0;
    let mut file_count: usize = 0;

    for _ in 0..entries_count {
        if cursor + 46 > cd_end || read_u32_le(archive, cursor) != Some(CD_SIG) {
            return Err("损坏的 .tao 中央目录条目".to_owned());
        }

        let version_made_by = read_u16_le(archive, cursor + 4).unwrap_or(0);
        let flags = read_u16_le(archive, cursor + 8).unwrap_or(0);
        let method = read_u16_le(archive, cursor + 10).unwrap_or(0);
        let expected_crc = read_u32_le(archive, cursor + 16).unwrap_or(0);
        let compressed_size = read_u32_le(archive, cursor + 20).unwrap_or(0) as usize;
        let uncompressed_size = read_u32_le(archive, cursor + 24).unwrap_or(0) as usize;
        let name_len = read_u16_le(archive, cursor + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(archive, cursor + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(archive, cursor + 32).unwrap_or(0) as usize;
        let external_attrs = read_u32_le(archive, cursor + 38).unwrap_or(0);
        let local_offset = read_u32_le(archive, cursor + 42).unwrap_or(0) as usize;

        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|end| *end <= cd_end)
            .ok_or_else(|| "插件包文件名长度越界".to_owned())?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|pos| pos.checked_add(comment_len))
            .filter(|end| *end <= cd_end)
            .ok_or_else(|| "插件包目录条目长度越界".to_owned())?;
        cursor = next_cursor;

        if flags & 0x0001 != 0 {
            return Err("不支持加密的 .tao 插件包".to_owned());
        }

        let raw_name = std::str::from_utf8(&archive[name_start..name_end])
            .map_err(|_| "插件包包含非 UTF-8 文件名".to_owned())?;

        if raw_name.starts_with("__MACOSX/")
            || raw_name == ".DS_Store"
            || raw_name.ends_with("/.DS_Store")
        {
            continue;
        }

        // Reject Unix/Darwin symlinks and non-regular special file modes.
        let host_os = version_made_by >> 8;
        if matches!(host_os, 3 | 19) {
            let file_type = (external_attrs >> 16) & 0o170000;
            if file_type == 0o120000 {
                return Err(format!("插件包包含禁止的符号链接：{raw_name}"));
            }
            if file_type != 0 && file_type != 0o100000 && file_type != 0o040000 {
                return Err(format!("插件包包含不支持的特殊文件：{raw_name}"));
            }
        }

        let is_dir = raw_name.ends_with('/');
        let rel_path = sanitize_archive_rel_path(raw_name, is_dir)?;
        if is_dir {
            continue;
        }

        if !seen_paths.insert(rel_path.to_lowercase()) {
            return Err(format!("插件包包含重复文件路径：{rel_path}"));
        }
        if allowed_asset_mime(Path::new(&rel_path)).is_none() {
            return Err(format!("插件包包含不允许的文件类型：{rel_path}"));
        }
        if uncompressed_size > MAX_SINGLE_ASSET_BYTES {
            return Err(format!("插件包内单文件超过 20MB 上限：{rel_path}"));
        }
        let remaining_budget = MAX_UNCOMPRESSED_BYTES.saturating_sub(total_extracted);
        if uncompressed_size > remaining_budget {
            return Err("插件包解压总体积超过 200MB 上限".to_owned());
        }

        if local_offset + 30 > eocd_pos || read_u32_le(archive, local_offset) != Some(LFH_SIG) {
            return Err(format!("插件包本地文件头损坏：{rel_path}"));
        }
        let local_name_len = read_u16_le(archive, local_offset + 26).unwrap_or(0) as usize;
        let local_extra_len = read_u16_le(archive, local_offset + 28).unwrap_or(0) as usize;
        let data_start = local_offset
            .checked_add(30)
            .and_then(|p| p.checked_add(local_name_len))
            .and_then(|p| p.checked_add(local_extra_len))
            .ok_or_else(|| "本地数据偏移溢出".to_owned())?;
        let data_end = data_start
            .checked_add(compressed_size)
            .filter(|end| *end <= eocd_pos)
            .ok_or_else(|| format!("插件包数据区越界：{rel_path}"))?;
        let compressed = &archive[data_start..data_end];

        let max_file_bytes = remaining_budget.min(MAX_SINGLE_ASSET_BYTES);
        let decoded = match method {
            0 => {
                if compressed.len() != uncompressed_size {
                    return Err(format!("插件包未压缩文件大小不匹配：{rel_path}"));
                }
                compressed.to_vec()
            }
            8 => {
                let mut decoder = DeflateDecoder::new(compressed).take(max_file_bytes as u64 + 1);
                let mut out = Vec::with_capacity(uncompressed_size.min(64 * 1024));
                decoder
                    .read_to_end(&mut out)
                    .map_err(|error| format!("解压插件文件失败（{rel_path}）：{error}"))?;
                if out.len() > max_file_bytes {
                    return Err(format!("检测到异常压缩比或超出体积上限：{rel_path}"));
                }
                if out.len() != uncompressed_size {
                    return Err(format!("插件包解压后大小与声明不符：{rel_path}"));
                }
                out
            }
            other => {
                return Err(format!(
                    "不支持的 ZIP 压缩算法（method={other}）：{rel_path}"
                ));
            }
        };

        if crc32fast::hash(&decoded) != expected_crc {
            return Err(format!("插件包文件 CRC-32 校验失败：{rel_path}"));
        }

        let target = dest_dir.join(&rel_path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建插件子目录失败：{error}"))?;
        }
        std::fs::write(&target, &decoded)
            .map_err(|error| format!("写入插件文件失败（{rel_path}）：{error}"))?;

        total_extracted += decoded.len();
        file_count += 1;
    }

    if file_count == 0 {
        return Err("插件包内不包含任何有效文件".to_owned());
    }

    Ok(file_count)
}

fn sanitize_archive_rel_path(raw: &str, is_dir: bool) -> Result<String, String> {
    let trimmed = if is_dir {
        raw.trim_end_matches('/')
    } else {
        raw
    };
    if trimmed.is_empty() && is_dir {
        return Ok(String::new());
    }
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(format!("插件包包含非法路径：{raw}"));
    }

    let mut clean_parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("插件包包含非法越界路径：{raw}"));
        }
        clean_parts.push(part);
    }

    Ok(clean_parts.join("/"))
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice: [u8; 2] = bytes.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(slice))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use std::io::Write;
    use tao_plugin_host::PluginRegistry;

    fn calc_release(archive: &[u8]) -> PluginRelease {
        PluginRelease {
            id: "com.tao.calc".into(),
            version: "1.0.0".into(),
            sha256: Some(hex::encode(Sha256::digest(archive))),
            api_version: 1,
            min_host_version: None,
            permissions: vec![],
            network_allow: vec![],
        }
    }

    fn build_test_zip(entries: &[(&str, &[u8], bool, u32)]) -> Vec<u8> {
        build_test_zip_for_host(entries, 3)
    }

    fn build_test_zip_for_host(entries: &[(&str, &[u8], bool, u32)], host_os: u16) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();

        for (name, raw, deflate, unix_mode) in entries {
            let name_bytes = name.as_bytes();
            let crc = crc32fast::hash(raw);
            let (method, payload): (u16, Vec<u8>) = if *deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(raw).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, raw.to_vec())
            };

            let offset = local.len() as u32;
            local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            local.extend_from_slice(&20u16.to_le_bytes());
            local.extend_from_slice(&0x0800u16.to_le_bytes());
            local.extend_from_slice(&method.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0x0021u16.to_le_bytes());
            local.extend_from_slice(&crc.to_le_bytes());
            local.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            local.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(name_bytes);
            local.extend_from_slice(&payload);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&((host_os << 8) | 20).to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0x0021u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            central.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&(unix_mode << 16).to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }

        let cd_offset = local.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;

        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn matching_folder_name_never_overrides_manifest_ownership() {
        let root = tempfile::tempdir().unwrap();
        let occupied = root.path().join("com.tao.calc");
        let renamed = root.path().join("my-calculator");
        std::fs::create_dir_all(&occupied).unwrap();
        std::fs::create_dir_all(&renamed).unwrap();
        let other =
            r#"{"id":"com.tao.other","name":"Other","version":"1.0.0","entry":"index.html"}"#;
        let calc = r#"{"id":"com.tao.calc","name":"Calc","version":"1.0.0","entry":"index.html"}"#;
        for (dir, manifest) in [(&occupied, other), (&renamed, calc)] {
            std::fs::write(dir.join("plugin.json"), manifest).unwrap();
            std::fs::write(dir.join("index.html"), "original").unwrap();
        }
        assert_eq!(
            find_user_plugin_dirs(root.path(), "com.tao.calc").unwrap(),
            std::slice::from_ref(&renamed)
        );
        let archive = build_test_zip(&[
            ("plugin.json", calc.as_bytes(), true, 0o100644),
            ("index.html", b"updated", true, 0o100644),
        ]);
        assert!(
            install_archive_atomically(&archive, &calc_release(&archive), root.path()).is_err()
        );
        assert_eq!(
            std::fs::read_to_string(occupied.join("plugin.json")).unwrap(),
            other
        );
        assert_eq!(
            std::fs::read_to_string(renamed.join("index.html")).unwrap(),
            "original"
        );
    }

    #[test]
    fn extracts_valid_tao_archive_and_installs_atomically() {
        let manifest = r#"{"manifestVersion":1,"apiVersion":1,"id":"com.tao.calc","name":"计算稿纸","version":"1.0.0","entry":"index.html","icon":"icon.svg"}"#.as_bytes();
        let html = b"<!doctype html><html><body>Calc</body></html>";
        let svg = b"<svg></svg>";
        let archive = build_test_zip(&[
            ("plugin.json", manifest, true, 0o100644),
            ("index.html", html, true, 0o100644),
            ("icon.svg", svg, false, 0o100644),
        ]);

        let expected_sha = hex::encode(Sha256::digest(&archive));
        assert!(verify_sha256(&archive, &expected_sha).is_ok());
        assert!(verify_sha256(&archive, &"0".repeat(64)).is_err());

        let user_root = tempfile::tempdir().unwrap();
        let release = calc_release(&archive);
        install_archive_atomically(&archive, &release, user_root.path()).unwrap();
        // Rapid second install within the same second should cleanly replace without stamp collision.
        install_archive_atomically(&archive, &release, user_root.path()).unwrap();

        let reg = PluginRegistry::load(user_root.path());
        let plugin = reg
            .get("com.tao.calc")
            .expect("installed plugin should load");
        assert_eq!(plugin.manifest.name, "计算稿纸");
        assert_eq!(plugin.manifest.version, "1.0.0");
    }

    #[test]
    fn inconsistent_packages_never_replace_the_installed_plugin() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("com.tao.calc");
        std::fs::create_dir_all(&target).unwrap();
        let manifest = serde_json::json!({
            "id": "com.tao.calc", "name": "Calc", "version": "1.0.0", "entry": "index.html",
            "permissions": ["storage", "network"], "networkAllow": ["example.com"]
        });
        std::fs::write(target.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(target.join("index.html"), "original").unwrap();

        let package = |data: &serde_json::Value| {
            let archive = build_test_zip(&[
                ("plugin.json", data.to_string().as_bytes(), true, 0o100644),
                ("index.html", b"replacement", true, 0o100644),
            ]);
            let mut release = calc_release(&archive);
            release.permissions = vec!["network".into(), "storage".into()];
            release.network_allow = vec!["example.com".into()];
            (archive, release)
        };

        for (field, value) in [
            ("id", serde_json::json!("com.tao.other")),
            ("version", serde_json::json!("2.0.0")),
            ("minHostVersion", serde_json::json!("1.0.0")),
            (
                "permissions",
                serde_json::json!(["network", "storage", "clipboard.read"]),
            ),
            (
                "networkAllow",
                serde_json::json!(["example.com", "other.example.com"]),
            ),
            ("devUrl", serde_json::json!("http://localhost:8080")),
        ] {
            let mut changed = manifest.clone();
            changed[field] = value;
            // Even with a matching archive hash the preview has to agree.
            let (bytes, release) = package(&changed);
            assert!(
                install_archive_atomically(&bytes, &release, root.path()).is_err(),
                "{field}"
            );
            assert_eq!(
                std::fs::read_to_string(target.join("index.html")).unwrap(),
                "original"
            );
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
        }
        let (bytes, release) = package(&manifest);
        let mut wrong_hash = release.clone();
        wrong_hash.sha256 = Some("0".repeat(64));
        assert!(install_archive_atomically(&bytes, &wrong_hash, root.path()).is_err());
        // Permission ordering alone does not change the capabilities.
        install_archive_atomically(&bytes, &release, root.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("index.html")).unwrap(),
            "replacement"
        );
    }

    #[test]
    fn rejects_traversal_disallowed_extensions_and_symlinks() {
        let dest = tempfile::tempdir().unwrap();

        let traversal = build_test_zip(&[("../escape.html", b"bad", false, 0o100644)]);
        assert!(extract_tao_archive(&traversal, dest.path()).is_err());

        let bad_ext = build_test_zip(&[("run.sh", b"echo hi", false, 0o100644)]);
        assert!(extract_tao_archive(&bad_ext, dest.path()).is_err());

        let symlink = build_test_zip(&[("index.html", b"/etc/passwd", false, 0o120777)]);
        assert!(extract_tao_archive(&symlink, dest.path()).is_err());
    }

    #[test]
    fn rejects_case_insensitive_duplicates_and_darwin_symlinks() {
        let dest = tempfile::tempdir().unwrap();

        let duplicate = build_test_zip(&[
            ("index.html", b"lower", false, 0o100644),
            ("INDEX.HTML", b"upper", false, 0o100644),
        ]);
        assert!(extract_tao_archive(&duplicate, dest.path()).is_err());

        let darwin_symlink =
            build_test_zip_for_host(&[("index.html", b"/etc/passwd", false, 0o120777)], 19);
        assert!(extract_tao_archive(&darwin_symlink, dest.path()).is_err());
    }
}
