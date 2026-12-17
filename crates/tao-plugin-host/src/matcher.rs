//! Smart content-intent detection and plugin matching:
//!
//! 1. Declarative `matches` rules in `plugin.json` (built-in semantic types +
//!    safe pre-compiled Rust `regex` patterns).
//! 2. Fallback heuristic inference for installed plugins that have not declared
//!    `matches` yet, mapping detected intents to plugin metadata tokens.

use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::PluginManifest;

const MAX_REGEX_SIZE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMatchRule {
    /// Semantic intent type (`"math"`, `"json"`, `"cidr"`, `"ip"`,
    /// `"timestamp"`, `"url"`, `"color"`, `"jwt"`, `"base64"`, `"english"`,
    /// `"chinese"`, `"text"`) or `"regex"`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Pattern string when `type == "regex"`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Optional Chinese/human-readable label shown in the search row subtitle.
    #[serde(default)]
    pub label: Option<String>,
    /// Optional inclusive minimum character count.
    #[serde(default)]
    pub min_length: Option<usize>,
    /// Optional inclusive maximum character count.
    #[serde(default)]
    pub max_length: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntentKind {
    Json,
    Math,
    Cidr,
    Ip,
    Timestamp,
    Url,
    Color,
    Jwt,
    Base64,
    English,
    Chinese,
    Text,
}

impl IntentKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "math" | "calc" | "expression" => Some(Self::Math),
            "cidr" | "subnet" => Some(Self::Cidr),
            "ip" | "ipv4" | "ipv6" => Some(Self::Ip),
            "timestamp" | "epoch" => Some(Self::Timestamp),
            "url" | "link" => Some(Self::Url),
            "color" | "colour" => Some(Self::Color),
            "jwt" => Some(Self::Jwt),
            "base64" => Some(Self::Base64),
            "english" | "en" => Some(Self::English),
            "chinese" | "zh" => Some(Self::Chinese),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Math => "math",
            Self::Cidr => "cidr",
            Self::Ip => "ip",
            Self::Timestamp => "timestamp",
            Self::Url => "url",
            Self::Color => "color",
            Self::Jwt => "jwt",
            Self::Base64 => "base64",
            Self::English => "english",
            Self::Chinese => "chinese",
            Self::Text => "text",
        }
    }

    pub fn default_label(self) -> &'static str {
        match self {
            Self::Json => "格式化 / 校验 JSON",
            Self::Math => "算式计算",
            Self::Cidr => "子网 / 网段计算",
            Self::Ip => "IP 地址解析",
            Self::Timestamp => "时间戳转换",
            Self::Url => "链接解析与处理",
            Self::Color => "颜色值转换",
            Self::Jwt => "JWT 令牌解析",
            Self::Base64 => "Base64 编解码",
            Self::English => "英文翻译",
            Self::Chinese => "中文文本处理",
            Self::Text => "文本处理",
        }
    }

    /// Weak intents (plain English/Chinese words or generic text) only trigger
    /// when no App, direct plugin name, or command matched.
    pub fn is_weak(self) -> bool {
        matches!(self, Self::English | Self::Chinese | Self::Text)
    }
}

#[derive(Debug, Clone)]
pub enum CompiledMatchKind {
    Semantic(IntentKind),
    Regex(Regex),
}

#[derive(Debug, Clone)]
pub struct CompiledMatchRule {
    pub kind: CompiledMatchKind,
    pub label: Option<String>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct IntentMatchOutcome {
    pub match_type: String,
    pub label: String,
    pub score: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DetectedIntents<'q> {
    query: &'q str,
    char_len: usize,
    items: Vec<(IntentKind, f64)>,
}

impl<'q> DetectedIntents<'q> {
    pub fn detect(query: &'q str, allow_weak: bool) -> Self {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Self::default();
        }

        let mut items = Vec::new();
        let char_len = trimmed.chars().count();

        if let Some(conf) = json_confidence(trimmed) {
            items.push((IntentKind::Json, conf));
        }
        if is_cidr(trimmed) {
            items.push((IntentKind::Cidr, 1.0));
        } else if is_ip(trimmed) {
            items.push((IntentKind::Ip, 1.0));
        }
        if is_url(trimmed) {
            items.push((IntentKind::Url, 1.0));
        }
        if is_jwt(trimmed) {
            items.push((IntentKind::Jwt, 1.0));
        }
        if is_color(trimmed) {
            items.push((IntentKind::Color, 1.0));
        }
        if is_timestamp(trimmed) {
            items.push((IntentKind::Timestamp, 0.95));
        }
        if !items
            .iter()
            .any(|(k, _)| matches!(k, IntentKind::Cidr | IntentKind::Ip))
            && is_math_expression(trimmed)
        {
            items.push((IntentKind::Math, 0.98));
        }
        if items.is_empty() && is_base64(trimmed) {
            items.push((IntentKind::Base64, 0.88));
        }

        if allow_weak && items.is_empty() {
            if is_english_text(trimmed) {
                items.push((IntentKind::English, 0.85));
            }
            if is_chinese_text(trimmed) {
                items.push((IntentKind::Chinese, 0.80));
            }
            if char_len >= 2 {
                items.push((IntentKind::Text, 0.60));
            }
        }

        Self {
            query: trimmed,
            char_len,
            items,
        }
    }

    pub fn confidence(&self, kind: IntentKind) -> Option<f64> {
        self.items
            .iter()
            .find(|(detected, _)| *detected == kind)
            .map(|(_, conf)| *conf)
    }

    pub fn iter(&self) -> impl Iterator<Item = (IntentKind, f64)> + '_ {
        self.items.iter().copied()
    }
}

fn compile_match_rules(raw_rules: &[PluginMatchRule]) -> Vec<CompiledMatchRule> {
    let mut compiled = Vec::new();
    for rule in raw_rules {
        let label = rule
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let kind_lower = rule.kind.trim().to_ascii_lowercase();
        if kind_lower == "regex" {
            let Some(pattern) = rule
                .pattern
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            else {
                continue;
            };
            let Ok(regex) = RegexBuilder::new(pattern)
                .size_limit(MAX_REGEX_SIZE_BYTES)
                .dfa_size_limit(MAX_REGEX_SIZE_BYTES)
                .build()
            else {
                continue;
            };
            compiled.push(CompiledMatchRule {
                kind: CompiledMatchKind::Regex(regex),
                label,
                min_length: rule.min_length,
                max_length: rule.max_length,
            });
            continue;
        }

        if let Some(semantic) = IntentKind::parse(&kind_lower) {
            compiled.push(CompiledMatchRule {
                kind: CompiledMatchKind::Semantic(semantic),
                label,
                min_length: rule.min_length,
                max_length: rule.max_length,
            });
        }
    }
    compiled
}

#[derive(Debug, Clone)]
pub(super) enum PluginMatcher {
    Rules(Vec<CompiledMatchRule>),
    Fallback(MetadataIndex),
}

impl PluginMatcher {
    pub fn new(manifest: &PluginManifest) -> Self {
        if manifest.matches.is_empty() {
            Self::Fallback(MetadataIndex::from_manifest(manifest))
        } else {
            Self::Rules(compile_match_rules(&manifest.matches))
        }
    }

    pub fn evaluate(&self, detected: &DetectedIntents<'_>) -> Option<IntentMatchOutcome> {
        if detected.query.is_empty() {
            return None;
        }
        match self {
            Self::Rules(rules) => evaluate_explicit_rules(rules, detected),
            Self::Fallback(meta) => evaluate_fallback_heuristics(meta, detected),
        }
    }
}

fn evaluate_explicit_rules(
    rules: &[CompiledMatchRule],
    detected: &DetectedIntents<'_>,
) -> Option<IntentMatchOutcome> {
    let mut best: Option<IntentMatchOutcome> = None;

    for rule in rules {
        if let Some(min) = rule.min_length
            && detected.char_len < min
        {
            continue;
        }
        if let Some(max) = rule.max_length
            && detected.char_len > max
        {
            continue;
        }

        let candidate = match &rule.kind {
            CompiledMatchKind::Semantic(kind) => {
                let Some(conf) = detected.confidence(*kind) else {
                    continue;
                };
                let base = if kind.is_weak() { 780.0 } else { 920.0 };
                IntentMatchOutcome {
                    match_type: kind.as_str().to_owned(),
                    label: rule
                        .label
                        .clone()
                        .unwrap_or_else(|| kind.default_label().to_owned()),
                    score: base * conf,
                }
            }
            CompiledMatchKind::Regex(regex) => {
                if !regex.is_match(detected.query) {
                    continue;
                }
                IntentMatchOutcome {
                    match_type: "regex".to_owned(),
                    label: rule.label.clone().unwrap_or_else(|| "规则匹配".to_owned()),
                    score: 900.0,
                }
            }
        };

        let replace = best
            .as_ref()
            .is_none_or(|prev| candidate.score > prev.score);
        if replace {
            best = Some(candidate);
        }
    }

    best
}

#[derive(Debug, Clone)]
pub(crate) struct MetadataIndex {
    ascii_tokens: HashSet<String>,
    combined_lower: String,
}

impl MetadataIndex {
    pub(crate) fn from_manifest(manifest: &PluginManifest) -> Self {
        let mut parts = Vec::with_capacity(manifest.keywords.len() + 4);
        parts.push(manifest.id.as_str());
        parts.push(manifest.name.as_str());
        if let Some(cat) = manifest.category.as_deref() {
            parts.push(cat);
        }
        for kw in &manifest.keywords {
            parts.push(kw.as_str());
        }

        let combined_lower = parts.join(" ").to_lowercase();
        let ascii_tokens = combined_lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .collect();

        Self {
            ascii_tokens,
            combined_lower,
        }
    }

    fn has_ascii_token(&self, token: &str) -> bool {
        self.ascii_tokens.contains(token)
    }

    fn contains_any(&self, needles: &[&str]) -> bool {
        needles
            .iter()
            .any(|needle| self.combined_lower.contains(needle))
    }

    fn has_any_ascii_token(&self, tokens: &[&str]) -> bool {
        tokens.iter().any(|token| self.has_ascii_token(token))
    }
}

fn evaluate_fallback_heuristics(
    meta: &MetadataIndex,
    detected: &DetectedIntents<'_>,
) -> Option<IntentMatchOutcome> {
    let mut best: Option<IntentMatchOutcome> = None;

    for (intent, conf) in detected.iter() {
        let Some(bonus) = fallback_match_bonus(intent, meta) else {
            continue;
        };
        let base = if intent.is_weak() { 700.0 } else { 800.0 };
        let candidate = IntentMatchOutcome {
            match_type: intent.as_str().to_owned(),
            label: intent.default_label().to_owned(),
            score: base * conf + bonus,
        };
        let replace = best
            .as_ref()
            .is_none_or(|prev| candidate.score > prev.score);
        if replace {
            best = Some(candidate);
        }
    }

    best
}

fn fallback_match_bonus(intent: IntentKind, meta: &MetadataIndex) -> Option<f64> {
    match intent {
        IntentKind::Json => {
            if meta.has_any_ascii_token(&["json", "jsonformat"]) || meta.contains_any(&["json"]) {
                Some(40.0)
            } else {
                None
            }
        }
        IntentKind::Math => {
            let specialized_non_math = meta.has_any_ascii_token(&[
                "subnet", "cidr", "netmask", "ip", "ipv4", "ipv6", "ipcalc", "date", "tax", "loan",
            ]) || meta
                .contains_any(&["子网", "网段", "掩码", "房贷", "个税", "汇率", "日期"]);

            if meta.has_any_ascii_token(&["calculator", "calcpad", "math", "formula", "expression"])
                || meta.contains_any(&["计算稿纸", "计算器", "算式", "表达式", "数学", "科学计算"])
            {
                if specialized_non_math {
                    None
                } else {
                    Some(45.0)
                }
            } else if !specialized_non_math
                && (meta.has_ascii_token("calc") || meta.contains_any(&["计算"]))
            {
                Some(20.0)
            } else {
                None
            }
        }
        IntentKind::Cidr | IntentKind::Ip => {
            if meta
                .has_any_ascii_token(&["cidr", "subnet", "netmask", "ipcalc", "ip", "ipv4", "ipv6"])
                || meta.contains_any(&["子网", "网段", "掩码", "ip计算", "ip查询"])
            {
                Some(40.0)
            } else {
                None
            }
        }
        IntentKind::Timestamp => {
            if meta.has_any_ascii_token(&["timestamp", "epoch", "unixtime"])
                || meta.contains_any(&["时间戳", "时间转换"])
            {
                Some(40.0)
            } else {
                None
            }
        }
        IntentKind::Url => {
            if meta.has_any_ascii_token(&["url", "urlencode", "urldecode", "qrcode", "qr"])
                || meta.contains_any(&["链接", "网址", "二维码", "url编码", "url解码"])
            {
                Some(35.0)
            } else {
                None
            }
        }
        IntentKind::Color => {
            if meta.has_any_ascii_token(&["color", "colour", "palette", "hex", "rgb", "hsl"])
                || meta.contains_any(&["颜色", "色值", "取色", "调色"])
            {
                Some(40.0)
            } else {
                None
            }
        }
        IntentKind::Jwt => {
            if meta.has_ascii_token("jwt") || meta.contains_any(&["jwt"]) {
                Some(40.0)
            } else {
                None
            }
        }
        IntentKind::Base64 => {
            if meta.has_any_ascii_token(&["base64", "b64", "codec"])
                || meta.contains_any(&["base64", "编解码"])
            {
                Some(35.0)
            } else {
                None
            }
        }
        IntentKind::English => {
            if meta.has_any_ascii_token(&[
                "translate",
                "translator",
                "translation",
                "dict",
                "dictionary",
                "fanyi",
                "deepl",
                "youdao",
            ]) || meta.contains_any(&["翻译", "词典", "英汉", "中英"])
            {
                Some(30.0)
            } else {
                None
            }
        }
        // Weak Chinese / generic text only match plugins that explicitly declare
        // them in `plugin.json` so normal Spotlight file queries aren't hijacked.
        IntentKind::Chinese | IntentKind::Text => None,
    }
}

fn json_confidence(trimmed: &str) -> Option<f64> {
    if trimmed.len() < 2 {
        return None;
    }
    let starts_obj = trimmed.starts_with('{');
    let starts_arr = trimmed.starts_with('[');
    if !starts_obj && !starts_arr {
        return None;
    }

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && (value.is_object() || value.is_array())
    {
        return Some(1.0);
    }

    // Partial or slightly malformed JSON object/array-of-objects pasted or mid-typing.
    if starts_obj && trimmed.contains(':') && (trimmed.contains('"') || trimmed.contains('}')) {
        return Some(0.92);
    }
    if trimmed.starts_with("[{") && trimmed.contains(':') {
        return Some(0.92);
    }

    None
}

fn is_cidr(trimmed: &str) -> bool {
    let Some((addr, prefix)) = trimmed.split_once('/') else {
        return false;
    };
    if prefix.is_empty() || prefix.len() > 3 || !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(bits) = prefix.parse::<u8>() else {
        return false;
    };
    if Ipv4Addr::from_str(addr).is_ok() {
        return bits <= 32;
    }
    if addr.contains(':') && Ipv6Addr::from_str(addr).is_ok() {
        return bits <= 128;
    }
    false
}

fn is_ip(trimmed: &str) -> bool {
    Ipv4Addr::from_str(trimmed).is_ok()
        || (trimmed.contains(':') && Ipv6Addr::from_str(trimmed).is_ok())
}

fn is_url(trimmed: &str) -> bool {
    if trimmed.contains(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    parsed
        .host_str()
        .is_some_and(|host| host == "localhost" || host.contains('.'))
}

fn is_jwt(trimmed: &str) -> bool {
    if !trimmed.starts_with("eyJ") || trimmed.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = trimmed.split('.');
    let (Some(header), Some(payload), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    header.len() >= 10
        && payload.len() >= 10
        && !sig.is_empty()
        && [header, payload, sig].iter().all(|seg| {
            seg.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn is_color(trimmed: &str) -> bool {
    if let Some(hex) = trimmed.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("rgba("))
        .or_else(|| lower.strip_prefix("hsl("))
        .or_else(|| lower.strip_prefix("hsla("))
        .and_then(|s| s.strip_suffix(')'))
    {
        return inner.contains(',')
            && inner.bytes().any(|b| b.is_ascii_digit())
            && inner
                .bytes()
                .all(|b| b.is_ascii_digit() || b",.% /".contains(&b));
    }
    false
}

fn is_timestamp(trimmed: &str) -> bool {
    if !matches!(trimmed.len(), 10 | 13) || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    matches!(trimmed.as_bytes()[0], b'1' | b'2')
}

fn is_base64(trimmed: &str) -> bool {
    if trimmed.len() < 16 || !trimmed.len().is_multiple_of(4) {
        return false;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
    {
        return false;
    }
    let has_padding = trimmed.ends_with('=');
    let has_upper = trimmed.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = trimmed.bytes().any(|b| b.is_ascii_lowercase());
    let has_digit = trimmed.bytes().any(|b| b.is_ascii_digit());
    has_padding || (has_upper && has_lower && has_digit)
}

fn is_iso_or_slash_date(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    if bytes.len() != 10 {
        return false;
    }
    let sep = bytes[4];
    if sep != b'-' && sep != b'/' || bytes[7] != sep {
        return false;
    }
    let Ok(year) = trimmed[0..4].parse::<u16>() else {
        return false;
    };
    let Ok(month) = trimmed[5..7].parse::<u8>() else {
        return false;
    };
    let Ok(day) = trimmed[8..10].parse::<u8>() else {
        return false;
    };
    (1900..=2199).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn is_math_expression(trimmed: &str) -> bool {
    if trimmed.len() < 3 || trimmed.len() > 256 || is_iso_or_slash_date(trimmed) {
        return false;
    }

    // Normalize common full-width and Unicode arithmetic symbols.
    let normalized: String = trimmed
        .chars()
        .map(|ch| match ch {
            '×' => '*',
            '÷' => '/',
            '＋' => '+',
            '－' | '−' => '-',
            '（' => '(',
            '）' => ')',
            '＝' => '=',
            other => other,
        })
        .collect();

    let chars: Vec<char> = normalized.chars().collect();
    let mut i = 0;
    let mut has_digit = false;
    let mut has_binary_op = false;
    let mut has_math_func = false;
    let mut prev_was_value = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        if ch.is_ascii_digit() || ch == '.' {
            let mut dot_count = 0usize;
            let mut digit_count = 0usize;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                if chars[i] == '.' {
                    dot_count += 1;
                } else {
                    digit_count += 1;
                }
                i += 1;
            }
            // Reject version strings or IP-like dotted tokens (e.g. `1.2.3`).
            if dot_count > 1 || digit_count == 0 {
                return false;
            }
            // Reject trailing letters directly attached to numbers (e.g. `100px`, `2fa`).
            if i < chars.len() && chars[i].is_ascii_alphabetic() {
                return false;
            }
            has_digit = true;
            prev_was_value = true;
            continue;
        }

        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let ident: String = chars[start..i]
                .iter()
                .map(char::to_ascii_lowercase)
                .collect();
            let is_func = matches!(
                ident.as_str(),
                "sin"
                    | "cos"
                    | "tan"
                    | "sqrt"
                    | "abs"
                    | "log"
                    | "ln"
                    | "exp"
                    | "pow"
                    | "round"
                    | "floor"
                    | "ceil"
                    | "min"
                    | "max"
            );
            let is_const = matches!(ident.as_str(), "pi" | "e");
            if !is_func && !is_const {
                return false;
            }
            if is_func {
                let mut lookahead = i;
                while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                    lookahead += 1;
                }
                if lookahead >= chars.len() || chars[lookahead] != '(' {
                    return false;
                }
                has_math_func = true;
                prev_was_value = false;
            } else {
                prev_was_value = true;
            }
            continue;
        }

        match ch {
            '+' | '-' | '*' | '/' | '%' | '^' => {
                if prev_was_value {
                    has_binary_op = true;
                } else if !matches!(ch, '+' | '-') {
                    // Reject leading `/usr/bin` or `*foo` without a left operand.
                    return false;
                }
                // Postfix `%` (e.g. `100+20%`) still leaves a value on the stack.
                prev_was_value = ch == '%';
                i += 1;
            }
            '(' => {
                prev_was_value = false;
                i += 1;
            }
            ')' => {
                prev_was_value = true;
                i += 1;
            }
            ',' | '=' => {
                prev_was_value = false;
                i += 1;
            }
            _ => return false,
        }
    }

    has_digit && (has_binary_op || has_math_func)
}

fn is_english_text(trimmed: &str) -> bool {
    let char_count = trimmed.chars().count();
    if !(2..=200).contains(&char_count) {
        return false;
    }

    let chars: Vec<char> = trimmed.chars().collect();
    let mut letter_count = 0usize;

    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_alphabetic() {
            letter_count += 1;
            continue;
        }
        if matches!(ch, ' ' | '-' | '\'' | ',' | '?' | '!' | ';' | ':') {
            continue;
        }
        if ch == '.' {
            // Reject filename / domain patterns like `readme.md` or `github.com`.
            if chars
                .get(idx + 1)
                .is_some_and(|next| next.is_ascii_alphanumeric())
            {
                return false;
            }
            continue;
        }
        return false;
    }

    letter_count >= 2
}

fn is_chinese_text(trimmed: &str) -> bool {
    let char_count = trimmed.chars().count();
    if !(2..=200).contains(&char_count) {
        return false;
    }
    let has_cjk = trimmed
        .chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch));
    let has_control = trimmed.chars().any(char::is_control);
    has_cjk && !has_control
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_manifest(
        id: &str,
        name: &str,
        keywords: &[&str],
        matches: Vec<PluginMatchRule>,
    ) -> PluginManifest {
        PluginManifest {
            manifest_version: 1,
            api_version: 1,
            id: id.to_owned(),
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            description: String::new(),
            author: String::new(),
            category: None,
            homepage: None,
            min_host_version: None,
            entry: "index.html".to_owned(),
            icon: None,
            keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
            matches,
            permissions: Vec::new(),
            permission_reasons: Default::default(),
            network_allow: Vec::new(),
            ui: Default::default(),
            dev_url: None,
        }
    }

    #[test]
    fn detects_math_and_excludes_dates_ips_and_versions() {
        assert!(is_math_expression("100*200"));
        assert!(is_math_expression("100 * 200 + 50"));
        assert!(is_math_expression("(12 + 3.5) / 2"));
        assert!(is_math_expression("2^10"));
        assert!(is_math_expression("100×200"));
        assert!(is_math_expression("100÷4"));
        assert!(is_math_expression("sqrt(16)"));
        assert!(is_math_expression("-5 + 10"));
        assert!(is_math_expression("100*"));

        assert!(!is_math_expression("12345"));
        assert!(!is_math_expression("-5"));
        assert!(!is_math_expression("2026-12-14"));
        assert!(!is_math_expression("2026/12/14"));
        assert!(!is_math_expression("192.168.1.0/24"));
        assert!(!is_math_expression("1.2.3"));
        assert!(!is_math_expression("/usr/local/bin"));
        assert!(!is_math_expression("100px + 20px"));
        assert!(!is_math_expression("hello"));
    }

    #[test]
    fn detects_json_cidr_url_color_timestamp_and_english() {
        assert!(json_confidence(r#"{"name":"tao","ok":true}"#).is_some());
        assert!(json_confidence(r#"[1, 2, 3]"#).is_some());
        assert!(json_confidence(r#"{"name":"tao""#).is_some());
        assert!(json_confidence("[todo]").is_none());

        assert!(is_cidr("192.168.1.0/24"));
        assert!(is_cidr("10.0.0.1/8"));
        assert!(!is_cidr("192.168.1.0/33"));
        assert!(is_ip("192.168.1.1"));

        assert!(is_url("https://github.com/DongXiaojian/tao-launcher"));
        assert!(!is_url("github.com"));

        assert!(is_color("#1a2b3c"));
        assert!(is_color("rgb(10, 20, 30)"));
        assert!(!is_color("#xyz"));

        assert!(is_timestamp("1700000000"));
        assert!(is_timestamp("1700000000000"));
        assert!(!is_timestamp("123456"));

        assert!(is_english_text("architecture"));
        assert!(is_english_text("hello world"));
        assert!(!is_english_text("readme.md"));
        assert!(!is_english_text("github.com"));
        assert!(!is_english_text("a"));
    }

    #[test]
    fn fallback_heuristics_distinguish_calc_pad_from_subnet_calc() {
        let calc = dummy_manifest("com.tao.calc-pad", "计算稿纸", &["计算", "calc"], vec![]);
        let subnet = dummy_manifest(
            "com.tao.subnet-calc",
            "子网计算器",
            &["subnet", "cidr", "子网", "网段"],
            vec![],
        );
        let translate = dummy_manifest("com.tao.translate", "快捷翻译", &["翻译", "dict"], vec![]);
        let calc = PluginMatcher::new(&calc);
        let subnet = PluginMatcher::new(&subnet);
        let translate = PluginMatcher::new(&translate);

        let math = DetectedIntents::detect("100*200", false);
        assert!(calc.evaluate(&math).is_some());
        assert!(subnet.evaluate(&math).is_none());

        let cidr = DetectedIntents::detect("192.168.1.0/24", false);
        assert!(subnet.evaluate(&cidr).is_some());
        assert!(calc.evaluate(&cidr).is_none());

        let blocked = DetectedIntents::detect("architecture", false);
        assert!(translate.evaluate(&blocked).is_none());
        let allowed = DetectedIntents::detect("architecture", true);
        let outcome = translate.evaluate(&allowed).unwrap();
        assert_eq!(outcome.match_type, "english");
    }

    #[test]
    fn unmatched_semantic_rule_does_not_discard_other_matches() {
        let mut raw: Vec<PluginMatchRule> = serde_json::from_str(
            r#"[{"type":"math"},{"type":"regex","pattern":"^TASK-[0-9]+$"},{"type":"json"}]"#,
        )
        .unwrap();
        for _ in 0..3 {
            let matcher = PluginMatcher::Rules(compile_match_rules(&raw));
            for (query, expected) in [("TASK-1024", "regex"), ("100*200", "math"), ("{}", "json")] {
                let detected = DetectedIntents::detect(query, false);
                let matched = matcher.evaluate(&detected).unwrap();
                assert_eq!(matched.match_type, expected);
            }
            raw.rotate_left(1);
        }
    }

    #[test]
    fn explicit_rules_outrank_fallback_and_support_regex() {
        let rule = PluginMatchRule {
            kind: "regex".to_owned(),
            pattern: Some(r"^TASK-\d+$".to_owned()),
            label: Some("打开工单".to_owned()),
            min_length: Some(6),
            max_length: None,
        };
        let plugin = dummy_manifest("com.tao.ticket", "工单查询", &[], vec![rule]);
        let matcher = PluginMatcher::new(&plugin);

        let detected = DetectedIntents::detect("TASK-1024", false);
        let matched = matcher.evaluate(&detected).expect("regex rule must match");
        assert_eq!(matched.match_type, "regex");
        assert_eq!(matched.label, "打开工单");

        assert!(
            matcher
                .evaluate(&DetectedIntents::detect("TASK-1", false))
                .is_some()
        );
        assert!(
            matcher
                .evaluate(&DetectedIntents::detect("TASK", false))
                .is_none()
        );
    }
}
