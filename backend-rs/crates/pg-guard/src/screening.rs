//! Arabic/Latin name normalisation, similarity and the internal watch-list provider.
//!
//! Port of `core-back/engine/guards/ScreeningProvider.ts` (`arabicDigitsToAscii` …
//! `CachedScreeningProvider`) plus the pure helpers of
//! `core-back/engine/guards/MerchantScreeningService.ts` (severity map, SLA hours, subject
//! building, strongest-result folding).
//!
//! Design chapter 2 §26 pins the normalisation: strip the harakat, fold the alef/yaa/taa-marbuta
//! variants, convert Arabic-Indic digits, collapse whitespace, lowercase. The JavaScript `\s` and
//! `toLowerCase()` semantics are reproduced explicitly (`js_space` is the ECMAScript WhiteSpace +
//! LineTerminator table), and the similarity score uses integer arithmetic so it is byte-stable.
//!
//! The cache of `CachedScreeningProvider` is a performance layer with no observable effect on the
//! guard: the hot path calls `screenLocal` with the same input and the same published list
//! version, so a fresh provider computes the same result. [`crate::pipeline`] therefore renders the
//! list into a per-call [`InternalWatchlistProvider`] instead of keeping process-global state.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::NaiveDate;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::aml::{sla_hours_for_severity, Severity};

/// `ScreeningListType` (Prisma `AmlMatchListType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScreeningListType {
    Sanctions,
    Pep,
    AdverseMedia,
    InternalWatchlist,
}

impl ScreeningListType {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sanctions => "SANCTIONS",
            Self::Pep => "PEP",
            Self::AdverseMedia => "ADVERSE_MEDIA",
            Self::InternalWatchlist => "INTERNAL_WATCHLIST",
        }
    }

    /// Parse a list type; an unknown value is refused (it cannot be stored in the enum column).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "SANCTIONS" => Some(Self::Sanctions),
            "PEP" => Some(Self::Pep),
            "ADVERSE_MEDIA" => Some(Self::AdverseMedia),
            "INTERNAL_WATCHLIST" => Some(Self::InternalWatchlist),
            _ => None,
        }
    }
}

/// `ScreeningResultCode` (Prisma `AmlScreeningResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScreeningResultCode {
    Clear,
    PotentialMatch,
    ConfirmedMatch,
    Error,
}

impl ScreeningResultCode {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::PotentialMatch => "POTENTIAL_MATCH",
            Self::ConfirmedMatch => "CONFIRMED_MATCH",
            Self::Error => "ERROR",
        }
    }
}

/// `ScreeningSubjectType` (Prisma `AmlScreeningSubjectType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreeningSubjectType {
    Merchant,
    BeneficialOwner,
    EndClient,
    PaymentAttempt,
}

impl ScreeningSubjectType {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merchant => "MERCHANT",
            Self::BeneficialOwner => "BENEFICIAL_OWNER",
            Self::EndClient => "END_CLIENT",
            Self::PaymentAttempt => "PAYMENT_ATTEMPT",
        }
    }
}

/// `ScreeningTrigger` (Prisma `AmlScreeningTrigger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreeningTrigger {
    Onboarding,
    Periodic,
    ListUpdate,
    OwnerChange,
    Transaction,
    Manual,
}

impl ScreeningTrigger {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Onboarding => "ONBOARDING",
            Self::Periodic => "PERIODIC",
            Self::ListUpdate => "LIST_UPDATE",
            Self::OwnerChange => "OWNER_CHANGE",
            Self::Transaction => "TRANSACTION",
            Self::Manual => "MANUAL",
        }
    }
}

/// `ScreeningSubject` (already folded by [`build_screening_subject`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreeningSubject {
    pub subject_type: ScreeningSubjectType,
    pub subject_id: String,
    pub names: Vec<String>,
    pub date_of_birth: Option<String>,
    pub nationality: Option<String>,
    pub identifier: Option<String>,
    pub additional_identifiers: Vec<String>,
    pub aliases: Vec<String>,
}

/// `ScreeningMatch`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningMatch {
    pub list_type: ScreeningListType,
    pub list_name: String,
    pub list_entry_ref: String,
    pub matched_name: String,
    pub score: u8,
    pub attributes: Map<String, Value>,
}

/// `ScreeningResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningResult {
    pub result: ScreeningResultCode,
    pub matches: Vec<ScreeningMatch>,
    pub highest_score: Option<u8>,
    pub provider_code: String,
    pub provider_request_ref: Option<String>,
    pub list_versions: BTreeMap<String, String>,
    pub input_hash: String,
    pub error: Option<String>,
}

impl ScreeningResult {
    /// The `ERROR` result of an unavailable provider (`ScreeningProvider.errorResult` and the
    /// hot-path catch in `AttemptGuardPipeline.screenHotPath`).
    #[must_use]
    pub fn error(provider_code: &str, message: String) -> Self {
        Self {
            result: ScreeningResultCode::Error,
            matches: Vec::new(),
            highest_score: None,
            provider_code: provider_code.to_owned(),
            provider_request_ref: None,
            list_versions: BTreeMap::new(),
            input_hash: String::new(),
            error: Some(message),
        }
    }

    /// A `CLEAR` result with no published list (`CachedScreeningProvider.screenLocal` fallback).
    #[must_use]
    pub fn clear_without_list(provider_code: &str, subject: &ScreeningSubject) -> Self {
        Self {
            result: ScreeningResultCode::Clear,
            matches: Vec::new(),
            highest_score: None,
            provider_code: provider_code.to_owned(),
            provider_request_ref: None,
            list_versions: BTreeMap::new(),
            input_hash: compute_screening_input_hash(subject),
            error: None,
        }
    }
}

/// One published watch-list entry (the platform setting shape).
#[derive(Debug, Clone, PartialEq)]
pub struct WatchlistEntry {
    pub entry_ref: String,
    pub list_type: ScreeningListType,
    pub list_name: String,
    pub names: Vec<String>,
    pub identifiers: Vec<String>,
    pub attributes: Option<Map<String, Value>>,
}

/// `PublishedWatchlist`: the `screening.watchlist` platform setting.
#[derive(Debug, Clone, PartialEq)]
pub struct PublishedWatchlist {
    pub version: String,
    pub entries: Vec<WatchlistEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NormalizedName {
    normalized: String,
    tokens: Vec<String>,
    token_set: BTreeSet<String>,
    chars: Vec<char>,
}

impl NormalizedName {
    fn new(raw: &str) -> Self {
        let normalized = normalize_arabic_name(raw);
        let tokens: Vec<String> = if normalized.is_empty() {
            Vec::new()
        } else {
            normalized
                .split(' ')
                .filter(|token| !token.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let token_set: BTreeSet<String> = tokens.iter().cloned().collect();
        let chars: Vec<char> = normalized.chars().collect();
        Self {
            normalized,
            tokens,
            token_set,
            chars,
        }
    }
}

fn normalized_name_similarity(a: &NormalizedName, b: &NormalizedName) -> u8 {
    if a.normalized.is_empty() || b.normalized.is_empty() {
        return 0;
    }
    if a.normalized == b.normalized {
        return 100;
    }
    let overlap = a
        .tokens
        .iter()
        .filter(|token| b.token_set.contains(token.as_str()))
        .count();
    if overlap == a.tokens.len() || overlap == b.tokens.len() {
        return 92;
    }
    let shared = b
        .tokens
        .iter()
        .filter(|token| a.token_set.contains(token.as_str()))
        .count();
    let union_len = a.token_set.union(&b.token_set).count();
    if shared * 10 >= union_len * 6 {
        return 88;
    }
    let longest = a.chars.len().max(b.chars.len());
    if longest == 0 {
        return 0;
    }
    let distance = levenshtein(&a.chars, &b.chars);
    let numerator = (longest as i64 - distance as i64) * 100;
    let rounded = (numerator + (longest as i64) / 2) / (longest as i64);
    rounded.clamp(0, 100) as u8
}

/// One pre-normalized watch-list entry for hot-path screening.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledWatchlistEntry {
    pub raw: WatchlistEntry,
    normalized_names: Vec<(String, NormalizedName)>,
    normalized_identifiers: Vec<String>,
}

/// A pre-compiled watch list with pre-normalized Arabic names, tokens, and identifiers.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledWatchlist {
    pub version: String,
    pub entries: Vec<CompiledWatchlistEntry>,
}

impl CompiledWatchlist {
    /// Compile a [`PublishedWatchlist`] by pre-normalizing all names, tokens, and identifiers.
    #[must_use]
    pub fn compile(published: PublishedWatchlist) -> Self {
        let entries = published
            .entries
            .into_iter()
            .map(|raw| {
                let normalized_names = raw
                    .names
                    .iter()
                    .map(|name| (name.clone(), NormalizedName::new(name)))
                    .collect();
                let normalized_identifiers = raw
                    .identifiers
                    .iter()
                    .map(|identifier| normalize_identifier(identifier))
                    .collect();
                CompiledWatchlistEntry {
                    raw,
                    normalized_names,
                    normalized_identifiers,
                }
            })
            .collect();
        Self {
            version: published.version,
            entries,
        }
    }
}

/// The ECMAScript `\s` set (WhiteSpace + LineTerminator), which differs from `char::is_whitespace`
/// (that one includes `U+0085`, which JavaScript does not treat as whitespace).
#[must_use]
pub fn js_space(character: char) -> bool {
    matches!(
        character,
        ' ' | '\t'
            | '\n'
            | '\u{000B}'
            | '\u{000C}'
            | '\r'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// `arabicDigitsToAscii`: Arabic-Indic and Extended Arabic-Indic digits become ASCII digits.
#[must_use]
pub fn arabic_digits_to_ascii(input: &str) -> String {
    input
        .chars()
        .map(|character| match character {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (character as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (character as u32 - 0x06F0) as u8),
            other => other,
        })
        .collect()
}

fn is_zero_width(character: char) -> bool {
    matches!(character, '\u{200B}'..='\u{200F}' | '\u{FEFF}')
}

fn is_arabic_diacritic(character: char) -> bool {
    matches!(
        character,
        '\u{0610}'..='\u{061A}' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}'
    )
}

/// `normalizeArabicText`.
#[must_use]
pub fn normalize_arabic_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut folded = String::with_capacity(input.len());
    for character in arabic_digits_to_ascii(input).chars() {
        if is_zero_width(character) || is_arabic_diacritic(character) || character == '\u{0640}' {
            continue;
        }
        let mapped = match character {
            '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => '\u{0627}',
            '\u{0624}' => '\u{0648}',
            '\u{0626}' | '\u{0649}' => '\u{064A}',
            '\u{0629}' => '\u{0647}',
            other => other,
        };
        if mapped.is_alphabetic() || mapped.is_numeric() || js_space(mapped) {
            folded.push(mapped);
        } else {
            folded.push(' ');
        }
    }
    let mut collapsed = String::with_capacity(folded.len());
    let mut previous_space = false;
    for character in folded.chars() {
        if js_space(character) {
            if !previous_space {
                collapsed.push(' ');
            }
            previous_space = true;
        } else {
            collapsed.push(character);
            previous_space = false;
        }
    }
    collapsed.trim_matches(js_space).to_lowercase()
}

/// `normalizeArabicName`.
#[must_use]
pub fn normalize_arabic_name(input: &str) -> String {
    normalize_arabic_text(input)
        .split(' ')
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `normalizeIdentifier`: digits to ASCII, drop whitespace and `- ( ) .`, lowercase.
#[must_use]
pub fn normalize_identifier(input: &str) -> String {
    arabic_digits_to_ascii(input)
        .chars()
        .filter(|character| !js_space(*character) && !matches!(character, '-' | '(' | ')' | '.'))
        .collect::<String>()
        .trim()
        .to_lowercase()
}

/// `tokenizeName`.
#[must_use]
pub fn tokenize_name(input: &str) -> Vec<String> {
    let normalized = normalize_arabic_name(input);
    if normalized.is_empty() {
        return Vec::new();
    }
    normalized.split(' ').map(str::to_owned).collect()
}

/// `levenshtein` over code points.
#[must_use]
pub fn levenshtein(left: &[char], right: &[char]) -> usize {
    if left == right {
        return 0;
    }
    if left.is_empty() {
        return right.len();
    }
    if right.is_empty() {
        return left.len();
    }
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (row, left_character) in left.iter().enumerate() {
        current[0] = row + 1;
        for (column, right_character) in right.iter().enumerate() {
            let cost = usize::from(left_character != right_character);
            current[column + 1] = (current[column] + 1)
                .min(previous[column + 1] + 1)
                .min(previous[column] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// `nameSimilarity`: `100` identical, `92` when one name's tokens contain the other's, `88` when
/// the Jaccard similarity of the tokens is at least 0.6, otherwise the rounded Levenshtein ratio.
#[must_use]
pub fn name_similarity(left: &str, right: &str) -> u8 {
    let a = normalize_arabic_name(left);
    let b = normalize_arabic_name(right);
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 100;
    }
    let tokens_a: Vec<&str> = a.split(' ').filter(|token| !token.is_empty()).collect();
    let tokens_b: Vec<&str> = b.split(' ').filter(|token| !token.is_empty()).collect();
    let set_b: BTreeSet<&str> = tokens_b.iter().copied().collect();
    let overlap = tokens_a
        .iter()
        .filter(|token| set_b.contains(**token))
        .count();
    if overlap == tokens_a.len() || overlap == tokens_b.len() {
        return 92;
    }
    let set_a: BTreeSet<&str> = tokens_a.iter().copied().collect();
    let shared = tokens_b
        .iter()
        .filter(|token| set_a.contains(**token))
        .count();
    let union: BTreeSet<&str> = tokens_a.iter().chain(tokens_b.iter()).copied().collect();
    if shared * 10 >= union.len() * 6 {
        return 88;
    }
    let left_chars: Vec<char> = a.chars().collect();
    let right_chars: Vec<char> = b.chars().collect();
    let longest = left_chars.len().max(right_chars.len());
    if longest == 0 {
        return 0;
    }
    let distance = levenshtein(&left_chars, &right_chars);
    let numerator = (longest as i64 - distance as i64) * 100;
    let rounded = (numerator + (longest as i64) / 2) / (longest as i64);
    rounded.clamp(0, 100) as u8
}

/// `sha256Hex` over bytes.
#[must_use]
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

/// `computeScreeningInputHash`.
#[must_use]
pub fn compute_screening_input_hash(subject: &ScreeningSubject) -> String {
    let mut names: Vec<String> = subject
        .names
        .iter()
        .map(|name| normalize_arabic_name(name))
        .collect();
    names.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    let mut canonical = Map::new();
    canonical.insert(
        "subjectType".to_owned(),
        Value::String(subject.subject_type.as_str().to_owned()),
    );
    canonical.insert(
        "names".to_owned(),
        Value::Array(names.into_iter().map(Value::String).collect()),
    );
    canonical.insert(
        "dateOfBirth".to_owned(),
        subject
            .date_of_birth
            .clone()
            .map_or(Value::Null, Value::String),
    );
    canonical.insert(
        "nationality".to_owned(),
        subject
            .nationality
            .clone()
            .map_or(Value::Null, Value::String),
    );
    canonical.insert(
        "identifier".to_owned(),
        subject
            .identifier
            .as_ref()
            .map(|value| Value::String(normalize_identifier(value)))
            .unwrap_or(Value::Null),
    );
    if !subject.additional_identifiers.is_empty() {
        let mut extra: Vec<String> = subject
            .additional_identifiers
            .iter()
            .map(|value| normalize_identifier(value))
            .filter(|value| !value.is_empty())
            .collect();
        extra.sort();
        extra.dedup();
        if !extra.is_empty() {
            canonical.insert(
                "additionalIdentifiers".to_owned(),
                Value::Array(extra.into_iter().map(Value::String).collect()),
            );
        }
    }
    let text = serde_json::to_string(&canonical).unwrap_or_default();
    sha256_hex(text.as_bytes())
}

fn compact_names(values: &[Option<String>]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut output = Vec::new();
    for value in values {
        let Some(value) = value else { continue };
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_arabic_name(trimmed);
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        output.push(trimmed.to_owned());
    }
    output
}

/// `ScreeningSubjectInput`.
#[derive(Debug, Clone, Default)]
pub struct ScreeningSubjectInput {
    pub subject_type: Option<ScreeningSubjectType>,
    pub subject_id: String,
    pub names: Vec<Option<String>>,
    pub date_of_birth: Option<String>,
    pub nationality: Option<String>,
    pub identifier: Option<String>,
    pub additional_identifiers: Vec<Option<String>>,
    pub aliases: Vec<Option<String>>,
}

/// `buildScreeningSubject`: fold the names once, drop duplicate aliases, trim the identifiers.
#[must_use]
pub fn build_screening_subject(input: &ScreeningSubjectInput) -> ScreeningSubject {
    let names = compact_names(&input.names);
    let name_keys: BTreeSet<String> = names
        .iter()
        .map(|name| normalize_arabic_name(name))
        .collect();
    let aliases = compact_names(&input.aliases)
        .into_iter()
        .filter(|alias| !name_keys.contains(&normalize_arabic_name(alias)))
        .collect();
    let identifier = input
        .identifier
        .as_ref()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let mut seen_identifiers = BTreeSet::new();
    if let Some(primary) = identifier.as_deref() {
        let key = normalize_identifier(primary);
        if !key.is_empty() {
            seen_identifiers.insert(key);
        }
    }
    let mut additional_identifiers = Vec::new();
    for raw in &input.additional_identifiers {
        let Some(value) = raw else { continue };
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_identifier(trimmed);
        if key.is_empty() || !seen_identifiers.insert(key) {
            continue;
        }
        additional_identifiers.push(trimmed.to_owned());
    }
    ScreeningSubject {
        subject_type: input.subject_type.unwrap_or(ScreeningSubjectType::Merchant),
        subject_id: input.subject_id.clone(),
        names,
        date_of_birth: input.date_of_birth.clone(),
        nationality: input.nationality.clone(),
        identifier,
        additional_identifiers,
        aliases,
    }
}

/// `listVersionsFingerprint`: `a=1&b=2` over the sorted list names, `""` when unknown.
#[must_use]
pub fn list_versions_fingerprint(versions: Option<&BTreeMap<String, String>>) -> String {
    let Some(versions) = versions else {
        return String::new();
    };
    versions
        .iter()
        .map(|(name, version)| format!("{name}={version}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn is_js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        // `0` and `0.0` are falsy; any other number is truthy.
        Value::Number(number) => number.as_i64().is_none_or(|parsed| parsed != 0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn as_record(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

fn to_watchlist_entry(value: &Value) -> Option<WatchlistEntry> {
    let record = as_record(value);
    let entry_ref = record
        .get("entryRef")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())?
        .to_owned();
    let list_type = ScreeningListType::parse(record.get("listType").and_then(Value::as_str)?)?;
    let names = string_list(record.get("names"));
    let identifiers = string_list(record.get("identifiers"));
    if names.is_empty() && identifiers.is_empty() {
        return None;
    }
    let list_name = record
        .get("listName")
        .and_then(Value::as_str)
        .map_or_else(|| list_type.as_str().to_owned(), str::to_owned);
    let attributes = record.get("attributes").and_then(|value| match value {
        Value::Object(map) => Some(map.clone()),
        _ => None,
    });
    Some(WatchlistEntry {
        entry_ref,
        list_type,
        list_name,
        names,
        identifiers,
        attributes,
    })
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.as_str())
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `parsePublishedWatchlist`: a missing or malformed setting yields `None`, so the caller keeps
/// the list it already holds instead of publishing an empty one.
#[must_use]
pub fn parse_published_watchlist(value: &Value) -> Option<PublishedWatchlist> {
    if !is_js_truthy(value) {
        return None;
    }
    let record = as_record(value);
    let entries = match record.get("entries") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(to_watchlist_entry)
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let version = record
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map_or_else(|| "internal-v1".to_owned(), str::to_owned);
    Some(PublishedWatchlist { version, entries })
}

/// The screening seam of the guard.
///
/// `screen_local` is the transaction-time screen; a provider that cannot screen locally answers
/// `Err` and the guard fails closed (design §20, edge case 124). `set_entries`/`set_list_versions`
/// publish the platform watch list before the screen runs; a provider that caches results must
/// drop them there (that is what `CachedScreeningProvider` does in TS).
pub trait ScreeningProbe {
    /// The provider code recorded on the case/audit (`providerCode`).
    fn code(&self) -> String;

    /// `screenLocal`: the hot-path screen against the locally held list.
    fn screen_local(&self, subject: &ScreeningSubject) -> Result<ScreeningResult, String>;

    /// Publishes a new revision of the watch list.
    fn set_entries(&mut self, entries: Vec<WatchlistEntry>) {
        let _ = entries;
    }

    /// Publishes the version of the published lists (the cache invalidator).
    fn set_list_versions(&mut self, versions: BTreeMap<String, String>) {
        let _ = versions;
    }

    /// Publishes a pre-compiled watch list, avoiding per-request normalization on the hot path.
    fn set_compiled_watchlist(&mut self, watchlist: Arc<CompiledWatchlist>) {
        self.set_entries(
            watchlist
                .entries
                .iter()
                .map(|entry| entry.raw.clone())
                .collect(),
        );
        let mut versions = BTreeMap::new();
        versions.insert(
            ScreeningListType::InternalWatchlist.as_str().to_owned(),
            watchlist.version.clone(),
        );
        self.set_list_versions(versions);
    }
}

/// `publishWatchlist`: parse the setting and render it into the provider.
pub fn publish_watchlist(
    provider: &mut dyn ScreeningProbe,
    value: &Value,
) -> Option<PublishedWatchlist> {
    let published = parse_published_watchlist(value)?;
    provider.set_entries(published.entries.clone());
    let mut versions = BTreeMap::new();
    versions.insert(
        ScreeningListType::InternalWatchlist.as_str().to_owned(),
        published.version.clone(),
    );
    provider.set_list_versions(versions);
    Some(published)
}

/// The watch-list provider of the platform (`InternalWatchlistProvider`).
#[derive(Debug, Clone)]
pub struct InternalWatchlistProvider {
    code: String,
    entries: Vec<WatchlistEntry>,
    compiled: Option<Arc<CompiledWatchlist>>,
    potential_threshold: u8,
    confirmed_threshold: u8,
    versions: BTreeMap<String, String>,
}

impl Default for InternalWatchlistProvider {
    fn default() -> Self {
        let mut versions = BTreeMap::new();
        versions.insert(
            ScreeningListType::InternalWatchlist.as_str().to_owned(),
            "internal-v1".to_owned(),
        );
        Self {
            code: "INTERNAL_WATCHLIST".to_owned(),
            entries: Vec::new(),
            compiled: None,
            potential_threshold: 75,
            confirmed_threshold: 90,
            versions,
        }
    }
}

impl InternalWatchlistProvider {
    /// The TS constructor options (`WatchlistProviderOptions`).
    #[must_use]
    pub fn new(
        provider_code: Option<String>,
        entries: Vec<WatchlistEntry>,
        potential_score_threshold: Option<u8>,
        confirmed_score_threshold: Option<u8>,
        list_versions: Option<BTreeMap<String, String>>,
    ) -> Self {
        let default = Self::default();
        Self {
            code: provider_code.unwrap_or(default.code),
            entries,
            compiled: None,
            potential_threshold: potential_score_threshold.unwrap_or(75),
            confirmed_threshold: confirmed_score_threshold.unwrap_or(90),
            versions: list_versions.unwrap_or(default.versions),
        }
    }

    /// The currently published entries.
    #[must_use]
    pub fn entries(&self) -> &[WatchlistEntry] {
        &self.entries
    }

    /// The currently published versions.
    #[must_use]
    pub fn versions(&self) -> &BTreeMap<String, String> {
        &self.versions
    }

    /// `screenLocal`.
    #[must_use]
    pub fn lookup(&self, subject: &ScreeningSubject) -> ScreeningResult {
        let mut matches = Vec::new();
        let subject_names: Vec<NormalizedName> = subject
            .names
            .iter()
            .chain(subject.aliases.iter())
            .map(|name| NormalizedName::new(name))
            .collect();
        let subject_identifiers: Vec<String> = subject
            .identifier
            .iter()
            .chain(subject.additional_identifiers.iter())
            .map(|value| normalize_identifier(value))
            .filter(|value| !value.is_empty())
            .collect();

        if let Some(compiled) = &self.compiled {
            for entry in &compiled.entries {
                let mut best: u8 = 0;
                let mut best_name = String::new();
                for (candidate, candidate_norm) in &entry.normalized_names {
                    for name_norm in &subject_names {
                        let score = normalized_name_similarity(candidate_norm, name_norm);
                        if score > best {
                            best = score;
                            best_name.clone_from(candidate);
                        }
                    }
                }
                if let Some(hit_identifier) = subject_identifiers.iter().find(|identifier| {
                    entry
                        .normalized_identifiers
                        .iter()
                        .any(|entry_identifier| entry_identifier == *identifier)
                }) {
                    best = 100;
                    if best_name.is_empty() {
                        best_name.clone_from(hit_identifier);
                    }
                }
                if best >= self.potential_threshold {
                    matches.push(ScreeningMatch {
                        list_type: entry.raw.list_type,
                        list_name: entry.raw.list_name.clone(),
                        list_entry_ref: entry.raw.entry_ref.clone(),
                        matched_name: best_name,
                        score: best,
                        attributes: entry.raw.attributes.clone().unwrap_or_default(),
                    });
                }
            }
        } else {
            for entry in &self.entries {
                let mut best: u8 = 0;
                let mut best_name = String::new();
                for candidate in &entry.names {
                    let candidate_norm = NormalizedName::new(candidate);
                    for name_norm in &subject_names {
                        let score = normalized_name_similarity(&candidate_norm, name_norm);
                        if score > best {
                            best = score;
                            best_name.clone_from(candidate);
                        }
                    }
                }
                if let Some(hit_identifier) = subject_identifiers.iter().find(|identifier| {
                    entry.identifiers.iter().any(|entry_identifier| {
                        normalize_identifier(entry_identifier) == **identifier
                    })
                }) {
                    best = 100;
                    if best_name.is_empty() {
                        best_name.clone_from(hit_identifier);
                    }
                }
                if best >= self.potential_threshold {
                    matches.push(ScreeningMatch {
                        list_type: entry.list_type,
                        list_name: entry.list_name.clone(),
                        list_entry_ref: entry.entry_ref.clone(),
                        matched_name: best_name,
                        score: best,
                        attributes: entry.attributes.clone().unwrap_or_default(),
                    });
                }
            }
        }
        let highest_score = matches.iter().map(|hit| hit.score).max();
        let confirmed = matches
            .iter()
            .any(|hit| hit.score >= self.confirmed_threshold);
        let result = if confirmed {
            ScreeningResultCode::ConfirmedMatch
        } else if matches.is_empty() {
            ScreeningResultCode::Clear
        } else {
            ScreeningResultCode::PotentialMatch
        };
        ScreeningResult {
            result,
            matches,
            highest_score,
            provider_code: self.code.clone(),
            provider_request_ref: None,
            list_versions: self.versions.clone(),
            input_hash: compute_screening_input_hash(subject),
            error: None,
        }
    }
}

impl ScreeningProbe for InternalWatchlistProvider {
    fn code(&self) -> String {
        self.code.clone()
    }

    fn screen_local(&self, subject: &ScreeningSubject) -> Result<ScreeningResult, String> {
        Ok(self.lookup(subject))
    }

    fn set_entries(&mut self, entries: Vec<WatchlistEntry>) {
        self.entries = entries;
        self.compiled = None;
    }

    fn set_list_versions(&mut self, versions: BTreeMap<String, String>) {
        self.versions = versions;
    }

    fn set_compiled_watchlist(&mut self, watchlist: Arc<CompiledWatchlist>) {
        let mut versions = BTreeMap::new();
        versions.insert(
            ScreeningListType::InternalWatchlist.as_str().to_owned(),
            watchlist.version.clone(),
        );
        self.versions = versions;
        self.compiled = Some(watchlist);
    }
}

/// `MockScreeningProvider`: a fixed result for tests and for a deployed demo plane.
#[derive(Debug, Clone)]
pub struct MockScreeningProvider {
    code: String,
    result: ScreeningResultCode,
    matches: Vec<ScreeningMatch>,
    versions: BTreeMap<String, String>,
    error_message: Option<String>,
    local_list: bool,
}

impl Default for MockScreeningProvider {
    fn default() -> Self {
        let mut versions = BTreeMap::new();
        versions.insert("MOCK".to_owned(), "mock-v1".to_owned());
        Self {
            code: "MOCK".to_owned(),
            result: ScreeningResultCode::Clear,
            matches: Vec::new(),
            versions,
            error_message: None,
            local_list: true,
        }
    }
}

impl MockScreeningProvider {
    /// A mock that answers a fixed result.
    #[must_use]
    pub fn new(
        provider_code: Option<String>,
        result: ScreeningResultCode,
        matches: Vec<ScreeningMatch>,
        error_message: Option<String>,
    ) -> Self {
        let default = Self::default();
        Self {
            code: provider_code.unwrap_or(default.code),
            result,
            matches,
            versions: default.versions,
            error_message,
            local_list: true,
        }
    }

    /// A provider without a local list (the TS provider that only implements `screenSubject`).
    #[must_use]
    pub fn without_local_list(provider_code: impl Into<String>) -> Self {
        let mut versions = BTreeMap::new();
        versions.insert("MOCK".to_owned(), "mock-v1".to_owned());
        Self {
            code: provider_code.into(),
            result: ScreeningResultCode::Clear,
            matches: Vec::new(),
            versions,
            error_message: None,
            local_list: false,
        }
    }
}

impl ScreeningProbe for MockScreeningProvider {
    fn code(&self) -> String {
        self.code.clone()
    }

    fn screen_local(&self, subject: &ScreeningSubject) -> Result<ScreeningResult, String> {
        if !self.local_list {
            return Err("SCREENING_PROVIDER_LOCAL_UNAVAILABLE".to_owned());
        }
        if let Some(message) = &self.error_message {
            return Ok(ScreeningResult {
                result: ScreeningResultCode::Error,
                matches: Vec::new(),
                highest_score: None,
                provider_code: self.code.clone(),
                provider_request_ref: None,
                list_versions: self.versions.clone(),
                input_hash: compute_screening_input_hash(subject),
                error: Some(message.clone()),
            });
        }
        Ok(ScreeningResult {
            result: self.result,
            matches: self.matches.clone(),
            highest_score: self.matches.iter().map(|hit| hit.score).max(),
            provider_code: self.code.clone(),
            provider_request_ref: None,
            list_versions: self.versions.clone(),
            input_hash: compute_screening_input_hash(subject),
            error: None,
        })
    }
}

/// `CONFIRMED_MATCH_SEVERITY`: a confirmed sanctions hit is critical, every other confirmed list
/// is a high-severity case.
#[must_use]
pub fn confirmed_match_severity(list_type: ScreeningListType) -> Severity {
    match list_type {
        ScreeningListType::Sanctions => Severity::Critical,
        ScreeningListType::Pep
        | ScreeningListType::AdverseMedia
        | ScreeningListType::InternalWatchlist => Severity::High,
    }
}

/// The severity rank used by `raiseConfirmedMatchCase` (`MerchantScreeningService.ts:513-514`).
#[must_use]
pub fn severity_rank(severity: Severity) -> u8 {
    severity.rank()
}

/// `severitySlaHours` (`MerchantScreeningService.ts:110-111`), shared with the AML engine.
#[must_use]
pub fn merchant_severity_sla_hours(severity: Severity) -> i64 {
    sla_hours_for_severity(severity)
}

/// `strongestResult`: a confirmed match always wins, then an `ERROR` (fail closed), then a
/// potential match.
#[must_use]
pub fn strongest_result(results: &[ScreeningResultCode]) -> ScreeningResultCode {
    if results.contains(&ScreeningResultCode::ConfirmedMatch) {
        return ScreeningResultCode::ConfirmedMatch;
    }
    if results.contains(&ScreeningResultCode::Error) {
        return ScreeningResultCode::Error;
    }
    if results.contains(&ScreeningResultCode::PotentialMatch) {
        return ScreeningResultCode::PotentialMatch;
    }
    ScreeningResultCode::Clear
}

/// The merchant/owner facts [`merchant_screening_subjects`] needs (`MerchantRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerchantScreeningFacts {
    pub id: uuid::Uuid,
    pub legal_name: String,
    pub trade_name: Option<String>,
    pub tax_id: Option<String>,
    pub registration_no: Option<String>,
}

/// The beneficial-owner facts [`merchant_screening_subjects`] needs (`BeneficialOwnerRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeneficialOwnerFacts {
    pub id: uuid::Uuid,
    pub full_name_ar: String,
    pub full_name_en: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub nationality: Option<String>,
    pub active: bool,
    /// The current `screening_status`, so an unchanged status is not written again.
    pub screening_status: String,
}

/// `ScreeningSubjectSpec`: one subject of an onboarding/periodic screening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreeningSubjectSpec {
    pub subject_type: ScreeningSubjectType,
    pub subject_id: uuid::Uuid,
    pub names: Vec<Option<String>>,
    pub date_of_birth: Option<String>,
    pub nationality: Option<String>,
    pub identifier: Option<String>,
    pub additional_identifiers: Vec<Option<String>>,
    pub aliases: Vec<Option<String>>,
}

/// `merchantScreeningSubjects`: the merchant and every active owner are separate subjects, so a
/// hit is attributable.
#[must_use]
pub fn merchant_screening_subjects(
    merchant: &MerchantScreeningFacts,
    owners: &[BeneficialOwnerFacts],
    decrypted_owner_identifiers: &BTreeMap<uuid::Uuid, String>,
) -> Vec<ScreeningSubjectSpec> {
    let mut merchant_identifiers = Vec::new();
    for value in [
        merchant.registration_no.as_deref(),
        merchant.tax_id.as_deref(),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            merchant_identifiers.push(value.to_owned());
        }
    }
    let primary_identifier = merchant_identifiers.first().cloned();
    let additional_identifiers = merchant_identifiers.into_iter().skip(1).map(Some).collect();
    let mut subjects = vec![ScreeningSubjectSpec {
        subject_type: ScreeningSubjectType::Merchant,
        subject_id: merchant.id,
        names: vec![
            Some(merchant.legal_name.clone()),
            merchant.trade_name.clone(),
        ],
        date_of_birth: None,
        nationality: None,
        identifier: primary_identifier,
        additional_identifiers,
        aliases: Vec::new(),
    }];
    for owner in owners {
        if !owner.active {
            continue;
        }
        subjects.push(ScreeningSubjectSpec {
            subject_type: ScreeningSubjectType::BeneficialOwner,
            subject_id: owner.id,
            names: vec![Some(owner.full_name_ar.clone()), owner.full_name_en.clone()],
            date_of_birth: owner
                .date_of_birth
                .map(|date| date.format("%Y-%m-%d").to_string()),
            nationality: owner.nationality.clone(),
            identifier: decrypted_owner_identifiers
                .get(&owner.id)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty()),
            additional_identifiers: Vec::new(),
            aliases: Vec::new(),
        });
    }
    subjects
}

/// The `screening_status` a screening outcome maps to on a beneficial owner.
#[must_use]
pub fn owner_screening_status(result: ScreeningResultCode) -> &'static str {
    match result {
        ScreeningResultCode::ConfirmedMatch => "CONFIRMED_MATCH",
        ScreeningResultCode::PotentialMatch => "POTENTIAL_MATCH",
        ScreeningResultCode::Error => "NOT_SCREENED",
        ScreeningResultCode::Clear => "CLEAR",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn arabic_digits_become_ascii() {
        assert_eq!(arabic_digits_to_ascii("٠١٢٣٤٥٦٧٨٩"), "0123456789");
        assert_eq!(arabic_digits_to_ascii("۰۱۲۳۴۵۶۷۸۹"), "0123456789");
        assert_eq!(arabic_digits_to_ascii("abc"), "abc");
    }

    #[test]
    fn arabic_normalisation_folds_variants() {
        // أ / إ / آ → ا, ى → ي, ة → ه, tatweel and harakat removed.
        assert_eq!(normalize_arabic_name("أَحْمَد"), "احمد");
        assert_eq!(normalize_arabic_name("إبراهيم"), "ابراهيم");
        assert_eq!(normalize_arabic_name("آمنة"), "امنه");
        assert_eq!(normalize_arabic_name("مصطفى"), "مصطفي");
        assert_eq!(normalize_arabic_name("عبـــد الله"), "عبد الله");
        assert_eq!(normalize_arabic_name("مُحَمَّدٌ  علي"), "محمد علي");
        // Zero-width controls disappear, non-letter symbols become spaces.
        assert_eq!(normalize_arabic_name("محمد\u{200f}\u{feff}علي"), "محمدعلي");
        assert_eq!(
            normalize_arabic_name("Al-Noor (Trading) Co."),
            "al noor trading co"
        );
        assert_eq!(
            normalize_arabic_text("  Multiple\t\nspaces  "),
            "multiple spaces"
        );
        assert_eq!(normalize_arabic_text(""), "");
    }

    #[test]
    fn identifiers_ignore_formatting() {
        assert_eq!(normalize_identifier(" 1234-5678.90 "), "1234567890");
        assert_eq!(normalize_identifier("(091) 234-5678"), "0912345678");
        assert_eq!(normalize_identifier("١٢٣٤"), "1234");
        assert_eq!(normalize_identifier("AB-12"), "ab12");
    }

    #[test]
    fn similarity_scores_follow_the_ts_thresholds() {
        assert_eq!(name_similarity("محمد علي", "محمد علي"), 100);
        assert_eq!(name_similarity("محمد علي", "محمد  علي "), 100);
        assert_eq!(name_similarity("محمد", "محمد علي"), 92);
        assert_eq!(name_similarity("محمد علي حسن", "محمد علي"), 92);
        // Three shared tokens out of a five-token union: Jaccard 0.6 → 88.
        assert_eq!(
            name_similarity("ali hassan noor salem", "ali hassan noor adel"),
            88
        );
        assert_eq!(name_similarity("", "ali"), 0);
        // Token containment of a shorter name inside a longer one.
        assert_eq!(name_similarity("ali", "ali h"), 92);
        assert_eq!(name_similarity("khalid", "khalip"), 83);
        assert!(name_similarity("ahmed", "mahmoud") < 70);
        assert_eq!(name_similarity("ahmed", "zzzzz"), 0);
    }

    #[test]
    fn levenshtein_is_symmetric() {
        let left: Vec<char> = "kitten".chars().collect();
        let right: Vec<char> = "sitting".chars().collect();
        assert_eq!(levenshtein(&left, &right), 3);
        assert_eq!(levenshtein(&right, &left), 3);
        assert_eq!(levenshtein(&left, &left), 0);
    }

    #[test]
    fn subject_building_dedups_and_folds() {
        let input = ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-1".to_owned(),
            names: vec![
                Some("  Al Noor  ".to_owned()),
                Some("al noor".to_owned()),
                Some("   ".to_owned()),
                None,
            ],
            identifier: Some(" 123-45 ".to_owned()),
            aliases: vec![Some("AL NOOR".to_owned()), Some("Noor Trading".to_owned())],
            ..ScreeningSubjectInput::default()
        };
        let subject = build_screening_subject(&input);
        assert_eq!(subject.names, vec!["Al Noor".to_owned()]);
        assert_eq!(subject.aliases, vec!["Noor Trading".to_owned()]);
        assert_eq!(subject.identifier.as_deref(), Some("123-45"));
    }

    #[test]
    fn input_hash_is_stable_and_identifier_insensitive_to_formatting() {
        let base = ScreeningSubject {
            subject_type: ScreeningSubjectType::Merchant,
            subject_id: "m-1".to_owned(),
            names: vec!["Al Noor".to_owned(), "النور".to_owned()],
            date_of_birth: None,
            nationality: None,
            identifier: Some("123-45".to_owned()),
            additional_identifiers: Vec::new(),
            aliases: Vec::new(),
        };
        let mut reformatted = base.clone();
        reformatted.identifier = Some("12345".to_owned());
        assert_eq!(
            compute_screening_input_hash(&base),
            compute_screening_input_hash(&reformatted)
        );
        let mut renamed = base.clone();
        renamed.names = vec!["Other".to_owned()];
        assert_ne!(
            compute_screening_input_hash(&base),
            compute_screening_input_hash(&renamed)
        );
        assert_eq!(compute_screening_input_hash(&base).len(), 64);
    }

    #[test]
    fn published_watchlist_parsing() {
        let setting = serde_json::json!({
            "version": "v7",
            "entries": [
                {
                    "entryRef": "OFAC-1",
                    "listType": "SANCTIONS",
                    "listName": "OFAC SDN",
                    "names": ["Ahmed Al Badri"],
                    "identifiers": ["1234567890"],
                    "attributes": {"program": "SDN"}
                },
                {"entryRef": "BROKEN", "listType": "SANCTIONS", "names": []},
                {"listType": "PEP", "names": ["No Ref"]}
            ]
        });
        let published = parse_published_watchlist(&setting).expect("published");
        assert_eq!(published.version, "v7");
        assert_eq!(published.entries.len(), 1);
        assert_eq!(published.entries[0].list_type, ScreeningListType::Sanctions);
        assert_eq!(
            published.entries[0].names,
            vec!["Ahmed Al Badri".to_owned()]
        );

        let default_version =
            parse_published_watchlist(&serde_json::json!({"entries": []})).expect("published");
        assert_eq!(default_version.version, "internal-v1");
        assert!(parse_published_watchlist(&serde_json::json!(null)).is_none());
        assert!(parse_published_watchlist(&serde_json::json!("")).is_none());
    }

    fn entry(name: &str, list_type: ScreeningListType, score_target: &str) -> WatchlistEntry {
        WatchlistEntry {
            entry_ref: format!("REF-{name}"),
            list_type,
            list_name: list_type.as_str().to_owned(),
            names: vec![name.to_owned()],
            identifiers: vec![score_target.to_owned()],
            attributes: None,
        }
    }

    #[test]
    fn internal_provider_scores_and_thresholds() {
        let mut provider = InternalWatchlistProvider::default();
        provider.set_entries(vec![
            entry("Ahmed Al Badri", ScreeningListType::Sanctions, "1234567890"),
            entry("Mostafa Hassan", ScreeningListType::Pep, "999"),
        ]);
        provider.set_list_versions(BTreeMap::from([(
            "INTERNAL_WATCHLIST".to_owned(),
            "v2".to_owned(),
        )]));
        assert_eq!(
            provider
                .versions()
                .get("INTERNAL_WATCHLIST")
                .map(String::as_str),
            Some("v2")
        );

        let subject = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-1".to_owned(),
            names: vec![Some("Ahmed Al Badri".to_owned())],
            ..ScreeningSubjectInput::default()
        });
        let result = provider.lookup(&subject);
        assert_eq!(result.result, ScreeningResultCode::ConfirmedMatch);
        assert_eq!(result.highest_score, Some(100));
        assert_eq!(result.matches[0].list_type, ScreeningListType::Sanctions);
        assert_eq!(result.list_versions["INTERNAL_WATCHLIST"], "v2");

        // An identifier-only subject: the identifier match is the whole signal, so the matched
        // name is the identifier itself (`bestName = bestName || subjectIdentifier`).
        let identifier_subject = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::EndClient),
            subject_id: "p-1".to_owned(),
            names: Vec::new(),
            identifier: Some("999".to_owned()),
            ..ScreeningSubjectInput::default()
        });
        let result = provider.lookup(&identifier_subject);
        assert_eq!(result.result, ScreeningResultCode::ConfirmedMatch);
        assert_eq!(result.matches[0].matched_name, "999");

        let clear = provider.lookup(&build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::EndClient),
            subject_id: "p-2".to_owned(),
            names: vec![Some("Zainab Faraj".to_owned())],
            ..ScreeningSubjectInput::default()
        }));
        assert_eq!(clear.result, ScreeningResultCode::Clear);
        assert!(clear.highest_score.is_none());
    }

    #[test]
    fn potential_and_confirmed_thresholds_are_configurable() {
        let provider = InternalWatchlistProvider::new(
            None,
            vec![entry("Ahmed Al Badri", ScreeningListType::Sanctions, "1")],
            Some(60),
            Some(80),
            None,
        );
        // Two shared tokens out of three are a 92 token-containment score → confirmed at 80.
        let subject = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-1".to_owned(),
            names: vec![Some("Ahmed Al Badri Hassan".to_owned())],
            ..ScreeningSubjectInput::default()
        });
        let result = provider.lookup(&subject);
        assert_eq!(result.result, ScreeningResultCode::ConfirmedMatch);
        assert_eq!(result.highest_score, Some(92));
    }

    #[test]
    fn watchlist_publication_sets_entries_and_version() {
        let mut provider = InternalWatchlistProvider::default();
        let published = publish_watchlist(
            &mut provider,
            &serde_json::json!({
                "version": "v9",
                "entries": [{
                    "entryRef": "INTERNAL-1",
                    "listType": "INTERNAL_WATCHLIST",
                    "names": ["Bad Actor"],
                    "identifiers": []
                }]
            }),
        )
        .expect("published");
        assert_eq!(published.version, "v9");
        assert_eq!(provider.entries().len(), 1);
        assert_eq!(provider.versions()["INTERNAL_WATCHLIST"], "v9");
        assert!(publish_watchlist(&mut provider, &serde_json::json!(null)).is_none());
        assert_eq!(provider.entries().len(), 1);
    }

    #[test]
    fn list_version_fingerprints() {
        let versions = BTreeMap::from([
            ("PEP".to_owned(), "p1".to_owned()),
            ("SANCTIONS".to_owned(), "s2".to_owned()),
        ]);
        assert_eq!(
            list_versions_fingerprint(Some(&versions)),
            "PEP=p1&SANCTIONS=s2"
        );
        assert_eq!(list_versions_fingerprint(None), "");
    }

    #[test]
    fn mock_provider_can_fail_closed() {
        let provider = MockScreeningProvider::new(
            None,
            ScreeningResultCode::Error,
            Vec::new(),
            Some("screening unavailable".to_owned()),
        );
        let subject = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-1".to_owned(),
            names: vec![Some("Al Noor".to_owned())],
            ..ScreeningSubjectInput::default()
        });
        let result = provider.screen_local(&subject).expect("result");
        assert_eq!(result.result, ScreeningResultCode::Error);
        assert_eq!(result.error.as_deref(), Some("screening unavailable"));

        let no_list = MockScreeningProvider::without_local_list("EXTERNAL");
        assert_eq!(
            no_list.screen_local(&subject),
            Err("SCREENING_PROVIDER_LOCAL_UNAVAILABLE".to_owned())
        );
    }

    #[test]
    fn strongest_result_precedence() {
        use ScreeningResultCode::{Clear, ConfirmedMatch, Error, PotentialMatch};
        assert_eq!(strongest_result(&[Clear, Clear]), Clear);
        assert_eq!(strongest_result(&[Clear, PotentialMatch]), PotentialMatch);
        assert_eq!(strongest_result(&[PotentialMatch, Error]), Error);
        assert_eq!(strongest_result(&[Error, ConfirmedMatch]), ConfirmedMatch);
        assert_eq!(strongest_result(&[]), Clear);
    }

    #[test]
    fn merchant_subjects_include_active_owners_only() {
        let merchant = MerchantScreeningFacts {
            id: uuid::Uuid::nil(),
            legal_name: "Al Noor".to_owned(),
            trade_name: Some("Noor Pay".to_owned()),
            tax_id: Some("TAX-1".to_owned()),
            registration_no: Some("REG-1".to_owned()),
        };
        let owners = vec![
            BeneficialOwnerFacts {
                id: uuid::Uuid::now_v7(),
                full_name_ar: "أحمد".to_owned(),
                full_name_en: Some("Ahmed".to_owned()),
                date_of_birth: NaiveDate::from_ymd_opt(1980, 5, 4),
                nationality: Some("LY".to_owned()),
                active: true,
                screening_status: "NOT_SCREENED".to_owned(),
            },
            BeneficialOwnerFacts {
                id: uuid::Uuid::now_v7(),
                full_name_ar: "زينب".to_owned(),
                full_name_en: None,
                date_of_birth: None,
                nationality: None,
                active: false,
                screening_status: "NOT_SCREENED".to_owned(),
            },
        ];
        let identifiers = BTreeMap::from([(owners[0].id, " 1122 ".to_owned())]);
        let subjects = merchant_screening_subjects(&merchant, &owners, &identifiers);
        assert_eq!(subjects.len(), 2);
        assert_eq!(subjects[0].subject_type, ScreeningSubjectType::Merchant);
        assert_eq!(
            subjects[0].identifier.as_deref(),
            Some("REG-1"),
            "registration number wins over the tax id"
        );
        assert_eq!(
            subjects[0].additional_identifiers,
            vec![Some("TAX-1".to_owned())],
            "tax id must be screened as an additional identifier, not a name alias"
        );
        assert!(subjects[0].aliases.is_empty());

        let watchlist = PublishedWatchlist {
            version: "v-tax".to_owned(),
            entries: vec![WatchlistEntry {
                entry_ref: "WL-TAX-ONLY".to_owned(),
                list_type: ScreeningListType::Sanctions,
                list_name: "Sanctions".to_owned(),
                names: vec!["Totally Different Entity".to_owned()],
                identifiers: vec!["TAX-1".to_owned()],
                attributes: None,
            }],
        };
        let mut provider = InternalWatchlistProvider::default();
        provider.set_compiled_watchlist(Arc::new(CompiledWatchlist::compile(watchlist)));
        let built = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(subjects[0].subject_type),
            subject_id: subjects[0].subject_id.to_string(),
            names: subjects[0].names.clone(),
            date_of_birth: subjects[0].date_of_birth.clone(),
            nationality: subjects[0].nationality.clone(),
            identifier: subjects[0].identifier.clone(),
            additional_identifiers: subjects[0].additional_identifiers.clone(),
            aliases: subjects[0].aliases.clone(),
        });
        let result = provider.lookup(&built);
        assert_eq!(
            result.result,
            ScreeningResultCode::ConfirmedMatch,
            "sanctioned tax id must match even when registration number is also present"
        );
        assert_eq!(result.highest_score, Some(100));
        assert_eq!(
            subjects[1].subject_type,
            ScreeningSubjectType::BeneficialOwner
        );
        assert_eq!(subjects[1].date_of_birth.as_deref(), Some("1980-05-04"));
        assert_eq!(subjects[1].identifier.as_deref(), Some("1122"));
        assert_eq!(
            owner_screening_status(ScreeningResultCode::Error),
            "NOT_SCREENED"
        );
        assert_eq!(
            owner_screening_status(ScreeningResultCode::PotentialMatch),
            "POTENTIAL_MATCH"
        );
        assert_eq!(
            confirmed_match_severity(ScreeningListType::Sanctions),
            Severity::Critical
        );
        assert_eq!(
            confirmed_match_severity(ScreeningListType::Pep),
            Severity::High
        );
    }

    #[test]
    fn compiled_watchlist_matches_uncompiled_lookup() {
        let published = PublishedWatchlist {
            version: "v42".to_owned(),
            entries: vec![WatchlistEntry {
                entry_ref: "WL-1".to_owned(),
                list_type: ScreeningListType::InternalWatchlist,
                list_name: "Sanctions".to_owned(),
                names: vec!["أحمد محمد".to_owned()],
                identifiers: vec!["091-1234567".to_owned()],
                attributes: None,
            }],
        };
        let compiled = Arc::new(CompiledWatchlist::compile(published.clone()));

        let mut plain_provider = InternalWatchlistProvider::default();
        plain_provider.set_entries(published.entries);
        plain_provider.set_list_versions(BTreeMap::from([(
            ScreeningListType::InternalWatchlist.as_str().to_owned(),
            published.version,
        )]));

        let mut compiled_provider = InternalWatchlistProvider::default();
        compiled_provider.set_compiled_watchlist(compiled);

        let subject = ScreeningSubject {
            subject_type: ScreeningSubjectType::Merchant,
            subject_id: "m-1".to_owned(),
            names: vec!["احمد محمد".to_owned()],
            identifier: Some("٠٩١١٢٣٤٥٦٧".to_owned()),
            additional_identifiers: Vec::new(),
            date_of_birth: None,
            nationality: None,
            aliases: Vec::new(),
        };

        assert_eq!(
            compiled_provider.lookup(&subject),
            plain_provider.lookup(&subject)
        );
    }

    #[test]
    fn additional_identifiers_match_watchlist_identifiers_not_names() {
        let published = PublishedWatchlist {
            version: "v43".to_owned(),
            entries: vec![WatchlistEntry {
                entry_ref: "WL-TAX".to_owned(),
                list_type: ScreeningListType::InternalWatchlist,
                list_name: "Sanctions".to_owned(),
                names: vec!["Sanctioned Co".to_owned()],
                identifiers: vec!["TAX-998877".to_owned()],
                attributes: None,
            }],
        };
        let mut plain_provider = InternalWatchlistProvider::default();
        plain_provider.set_entries(published.entries.clone());
        plain_provider.set_list_versions(BTreeMap::from([(
            ScreeningListType::InternalWatchlist.as_str().to_owned(),
            published.version.clone(),
        )]));
        let mut compiled_provider = InternalWatchlistProvider::default();
        compiled_provider.set_compiled_watchlist(Arc::new(CompiledWatchlist::compile(published)));

        // Secondary identifier hits entry.identifiers with score 100 on both paths.
        let tax_subject = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-2".to_owned(),
            names: vec![Some("Benign Trading".to_owned())],
            identifier: Some("REG-0001".to_owned()),
            additional_identifiers: vec![
                Some("tax 998877".to_owned()),
                Some("091-555-1234".to_owned()),
            ],
            ..ScreeningSubjectInput::default()
        });
        assert!(tax_subject.aliases.is_empty());
        assert_eq!(tax_subject.additional_identifiers.len(), 2);
        let plain_res = plain_provider.lookup(&tax_subject);
        let compiled_res = compiled_provider.lookup(&tax_subject);
        assert_eq!(plain_res, compiled_res);
        assert_eq!(compiled_res.result, ScreeningResultCode::ConfirmedMatch);
        assert_eq!(compiled_res.highest_score, Some(100));

        // An additional identifier equal to a watchlist NAME must NOT be matched as a name.
        let name_collision = build_screening_subject(&ScreeningSubjectInput {
            subject_type: Some(ScreeningSubjectType::Merchant),
            subject_id: "m-3".to_owned(),
            names: vec![Some("Benign Trading".to_owned())],
            identifier: Some("REG-0002".to_owned()),
            additional_identifiers: vec![Some("Sanctioned Co".to_owned())],
            ..ScreeningSubjectInput::default()
        });
        assert_eq!(
            compiled_provider.lookup(&name_collision).result,
            ScreeningResultCode::Clear
        );
        assert_eq!(
            plain_provider.lookup(&name_collision).result,
            ScreeningResultCode::Clear
        );
    }
}
