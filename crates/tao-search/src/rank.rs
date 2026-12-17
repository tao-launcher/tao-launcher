use pinyin::ToPinyinMulti;
use tao_core::now_secs;

use crate::AppEntry;

const MAX_QUERY_BYTES: usize = 32;

#[derive(Debug, Clone)]
struct Syllable {
    exact_readings: Vec<String>,
    fuzzy_variants: Vec<String>,
}

impl Syllable {
    fn from_ascii_word(word: String) -> Self {
        Self {
            exact_readings: vec![word],
            fuzzy_variants: Vec::new(),
        }
    }

    fn from_readings(readings: Vec<String>) -> Self {
        let mut fuzzy_variants = Vec::new();
        for reading in &readings {
            for variant in build_phonetic_variants(reading) {
                if !readings.contains(&variant) && !fuzzy_variants.contains(&variant) {
                    fuzzy_variants.push(variant);
                }
            }
        }
        Self {
            exact_readings: readings,
            fuzzy_variants,
        }
    }

    fn matches_prefix(&self, segment: &[u8], allow_fuzzy: bool) -> bool {
        if self
            .exact_readings
            .iter()
            .any(|reading| reading.as_bytes().starts_with(segment))
        {
            return true;
        }
        if allow_fuzzy {
            return self
                .fuzzy_variants
                .iter()
                .any(|variant| variant.as_bytes().starts_with(segment));
        }
        false
    }
}

#[derive(Debug, Clone)]
struct SearchTerm {
    lower: String,
    pinyin: String,
    initials: String,
    syllables: Vec<Syllable>,
}

/// Reusable index for an application's aliases or a command/plugin's keywords.
#[derive(Debug, Clone)]
pub struct SearchTerms {
    name: SearchTerm,
    aliases: Vec<SearchTerm>,
}

impl SearchTerms {
    pub fn new(name: &str, aliases: &[impl AsRef<str>]) -> Self {
        Self {
            name: SearchTerm::new(name),
            aliases: aliases
                .iter()
                .map(|s| SearchTerm::new(s.as_ref()))
                .collect(),
        }
    }

    /// Use a normalized query and let each source weight keyword matches.
    pub fn score(&self, query: &str, weight: impl Fn(f64) -> f64) -> Option<f64> {
        self.best_score(query, |term| {
            score_single_term(term, query, false).map(&weight)
        })
    }

    fn best_score(
        &self,
        query: &str,
        score_alias: impl Fn(&SearchTerm) -> Option<f64>,
    ) -> Option<f64> {
        score_single_term(&self.name, query, false)
            .into_iter()
            .chain(self.aliases.iter().filter_map(score_alias))
            .reduce(f64::max)
    }
}

impl SearchTerm {
    fn new(text: &str) -> Self {
        let (pinyin, initials, syllables) = tokenize_pinyin(text);
        Self {
            lower: text.to_lowercase(),
            pinyin,
            initials,
            syllables,
        }
    }
}

/// Break mixed Chinese/English text into full pinyin, initials, and individual
/// syllable/word tokens (splitting English CamelCase like `WeChat` -> `we`, `chat`).
#[cfg(test)]
pub(crate) fn pinyin_fields(name: &str) -> (String, String) {
    let (full, initials, _) = tokenize_pinyin(name);
    (full, initials)
}

fn tokenize_pinyin(name: &str) -> (String, String, Vec<Syllable>) {
    let mut full = String::new();
    let mut initials = String::new();
    let mut syllables = Vec::new();
    let mut ascii_word = String::new();
    let mut prev_was_lower = false;

    let flush_word = |word: &mut String, initials: &mut String, syllables: &mut Vec<Syllable>| {
        if !word.is_empty() {
            if let Some(first) = word.chars().next() {
                initials.push(first);
            }
            syllables.push(Syllable::from_ascii_word(std::mem::take(word)));
        }
    };

    for character in name.chars() {
        if character.is_whitespace() {
            flush_word(&mut ascii_word, &mut initials, &mut syllables);
            prev_was_lower = false;
            continue;
        }

        if character.is_ascii_alphanumeric() {
            let is_upper = character.is_ascii_uppercase();
            if is_upper && prev_was_lower {
                flush_word(&mut ascii_word, &mut initials, &mut syllables);
            }
            let lower = character.to_ascii_lowercase();
            full.push(lower);
            ascii_word.push(lower);
            prev_was_lower = character.is_ascii_lowercase();
            continue;
        }

        flush_word(&mut ascii_word, &mut initials, &mut syllables);
        prev_was_lower = false;

        if let Some(multi) = character.to_pinyin_multi() {
            let mut readings = Vec::new();
            for item in multi {
                let plain = item.plain();
                if !plain.is_empty() && !readings.iter().any(|existing| existing == plain) {
                    readings.push(plain.to_owned());
                }
            }
            if let Some(primary) = readings.first() {
                full.push_str(primary);
                if let Some(first) = primary.chars().next() {
                    initials.push(first);
                }
                syllables.push(Syllable::from_readings(readings));
                continue;
            }
        }

        for lower in character.to_lowercase() {
            full.push(lower);
        }
        if let Some(lower) = character.to_lowercase().next() {
            initials.push(lower);
        }
    }

    flush_word(&mut ascii_word, &mut initials, &mut syllables);
    (full, initials, syllables)
}

/// Expand common Chinese phonetic ambiguities (`zh↔z`, `ch↔c`, `sh↔s`, `l↔n`,
/// `ang↔an`, `eng↔en`, `ing↔in`) at the syllable level.
fn build_phonetic_variants(plain: &str) -> Vec<String> {
    let mut initials = vec![plain.to_owned()];

    if let Some(rest) = plain.strip_prefix("zh") {
        initials.push(format!("z{rest}"));
    } else if let Some(rest) = plain.strip_prefix("ch") {
        initials.push(format!("c{rest}"));
    } else if let Some(rest) = plain.strip_prefix("sh") {
        initials.push(format!("s{rest}"));
    } else if let Some(rest) = plain.strip_prefix('z') {
        initials.push(format!("zh{rest}"));
    } else if let Some(rest) = plain.strip_prefix('c') {
        initials.push(format!("ch{rest}"));
    } else if let Some(rest) = plain.strip_prefix('s') {
        initials.push(format!("sh{rest}"));
    } else if let Some(rest) = plain.strip_prefix('l') {
        initials.push(format!("n{rest}"));
    } else if let Some(rest) = plain.strip_prefix('n') {
        initials.push(format!("l{rest}"));
    }

    let mut variants = Vec::new();
    for base in initials {
        let mut push_unique = |candidate: String| {
            if candidate != plain && !variants.contains(&candidate) {
                variants.push(candidate);
            }
        };

        if let Some(stem) = base.strip_suffix("ang") {
            push_unique(format!("{stem}an"));
        } else if let Some(stem) = base.strip_suffix("eng") {
            push_unique(format!("{stem}en"));
        } else if let Some(stem) = base.strip_suffix("ing") {
            push_unique(format!("{stem}in"));
        } else if base.len() >= 2
            && let Some(stem) = base.strip_suffix("an")
        {
            push_unique(format!("{stem}ang"));
        } else if base.len() >= 2
            && let Some(stem) = base.strip_suffix("en")
        {
            push_unique(format!("{stem}eng"));
        } else if base.len() >= 2
            && let Some(stem) = base.strip_suffix("in")
        {
            push_unique(format!("{stem}ing"));
        }

        push_unique(base);
    }

    variants
}

pub fn normalize_query(value: &str) -> String {
    value.trim().to_lowercase()
}

/// Combined popularity heat for default empty-query display:
/// direct launches in Tao carry primary linear weight, supplemented by macOS
/// Spotlight system launch history (`system_uses`) and recency decay.
pub(crate) fn usage_heat(entry: &AppEntry) -> f64 {
    let tao_freq = f64::from(entry.uses) * 30.0;
    let sys_freq = f64::from(entry.system_uses).ln_1p() * 16.0;
    let recency = recency_boost(entry.effective_last_used_at());
    100.0 + tao_freq + sys_freq + recency
}

pub(crate) fn score_app(entry: &AppEntry, query: &str) -> Option<f64> {
    if query.is_empty() {
        return Some(usage_heat(entry));
    }

    let base = entry
        .terms
        .best_score(query, |alias| score_single_term(alias, query, true))?;

    let usage_boost =
        f64::from(entry.uses.min(25)) * 5.0 + f64::from(entry.system_uses).ln_1p() * 3.0;
    let recency = recency_boost(entry.effective_last_used_at());

    Some(base + usage_boost + recency)
}

fn score_single_term(term: &SearchTerm, query: &str, is_alias: bool) -> Option<f64> {
    let penalty = if is_alias { 35.0 } else { 0.0 };

    if term.lower == query {
        return Some(1000.0 - if is_alias { 80.0 } else { 0.0 });
    }
    if term.lower.starts_with(query) {
        return Some(820.0 - penalty);
    }
    if term.lower.contains(query) {
        return Some(620.0 - penalty);
    }

    if let Some(pinyin_score) = score_pinyin_syllables(term, query) {
        return Some(pinyin_score - penalty);
    }

    if query.chars().nth(1).is_some() && is_subsequence(query, &term.lower) {
        return Some(300.0 - if is_alias { 15.0 } else { 0.0 });
    }

    None
}

fn score_pinyin_syllables(term: &SearchTerm, query: &str) -> Option<f64> {
    let q = query.as_bytes();
    if q.is_empty() || q.len() > MAX_QUERY_BYTES || !q.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }

    // Fast exact full-pinyin / initials anchored checks
    if term.pinyin.starts_with(query) {
        return Some(540.0);
    }
    if term.initials.starts_with(query) {
        return Some(500.0);
    }

    // Mixed full-pinyin + initials anchored at syllable 0 (e.g. `wxdu`, `weixds`)
    if matches_contiguous_from(&term.syllables, 0, q, false) {
        return Some(520.0);
    }

    if q.len() < 2 {
        return None;
    }

    // Mid-word contiguous syllable/initials match (e.g. `dushu`/`ds` in `微信读书`, `shezhi`/`sz` in `系统设置`)
    if (1..term.syllables.len())
        .any(|start| matches_contiguous_from(&term.syllables, start, q, false))
    {
        return Some(450.0);
    }

    // Skipped-syllable subsequence match (e.g. `wxshu` / `wshu` for `微…书`)
    if let Some(anchored) = matches_skipped_syllables(&term.syllables, q) {
        return Some(if anchored { 395.0 } else { 375.0 });
    }

    // Phonetic fuzzy pinyin (`zh/z`, `ch/c`, `sh/s`, `l/n`, `ang/an`, `eng/en`, `ing/in`)
    if matches_contiguous_from(&term.syllables, 0, q, true) {
        return Some(355.0);
    }
    if (1..term.syllables.len())
        .any(|start| matches_contiguous_from(&term.syllables, start, q, true))
    {
        return Some(335.0);
    }

    None
}

fn matches_contiguous_from(
    syllables: &[Syllable],
    start: usize,
    q: &[u8],
    allow_fuzzy: bool,
) -> bool {
    let mut reach = [false; MAX_QUERY_BYTES + 1];
    reach[0] = true;

    for syllable in &syllables[start..] {
        let mut next = [false; MAX_QUERY_BYTES + 1];
        let mut any_next = false;

        for pos in 0..q.len() {
            if !reach[pos] {
                continue;
            }
            for len in 1..=(q.len() - pos) {
                if syllable.matches_prefix(&q[pos..pos + len], allow_fuzzy) {
                    next[pos + len] = true;
                    any_next = true;
                }
            }
        }

        if next[q.len()] {
            return true;
        }
        if !any_next {
            return false;
        }
        reach = next;
    }

    false
}

/// Returns `Some(true)` if matched starting at syllable 0 with at least one skip,
/// `Some(false)` if matched starting after syllable 0 with at least 2 syllables.
fn matches_skipped_syllables(syllables: &[Syllable], q: &[u8]) -> Option<bool> {
    if syllables.len() < 2 {
        return None;
    }

    // `counts[pos]` = maximum number of syllables used to consume `q[..pos]`; 0 = unreachable.
    // `anchored[pos]` = whether a valid path to `pos` matched syllable 0.
    let mut counts = [0u8; MAX_QUERY_BYTES + 1];
    let mut anchored = [false; MAX_QUERY_BYTES + 1];

    for (syll_idx, syllable) in syllables.iter().enumerate() {
        let mut next_counts = counts;
        let mut next_anchored = anchored;

        // Start matching fresh at `syll_idx`
        for len in 1..=q.len() {
            if syllable.matches_prefix(&q[..len], false) && next_counts[len] == 0 {
                next_counts[len] = 1;
                if syll_idx == 0 {
                    next_anchored[len] = true;
                }
            }
        }

        // Extend existing partial matches from earlier syllables
        for pos in 1..q.len() {
            if counts[pos] == 0 {
                continue;
            }
            for len in 1..=(q.len() - pos) {
                if syllable.matches_prefix(&q[pos..pos + len], false) {
                    let candidate_count = counts[pos].saturating_add(1);
                    if candidate_count > next_counts[pos + len] {
                        next_counts[pos + len] = candidate_count;
                    }
                    if anchored[pos] {
                        next_anchored[pos + len] = true;
                    }
                }
            }
        }

        counts = next_counts;
        anchored = next_anchored;
    }

    (counts[q.len()] >= 2).then_some(anchored[q.len()])
}

fn recency_boost(last_used_at: i64) -> f64 {
    if last_used_at <= 0 {
        return 0.0;
    }

    let age = (now_secs() - last_used_at).max(0);
    if age <= 3_600 {
        40.0
    } else if age <= 86_400 {
        24.0
    } else if age <= 604_800 {
        12.0
    } else if age <= 2_592_000 {
        5.0
    } else {
        0.0
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle
        .chars()
        .all(|wanted| chars.any(|candidate| candidate == wanted))
}
