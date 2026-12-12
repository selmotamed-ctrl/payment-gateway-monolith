//! A small JavaScript-compatible regular-expression subset for `rail_fields.regex`.
//!
//! `validateRailFields` (`core-back/api/internal/checkout.ts:713-731`) evaluates the administrator
//! configured pattern with `new RegExp(field.regex).test(value)`. The workspace pins no regex crate,
//! so this module carries the same deterministic matcher the flow engine uses
//! (`backend-rs/crates/pg-flow-engine/src/jsregex.rs`). It is duplicated rather than shared because
//! `pg-flow-engine` is not a dependency of `pg-guard` (crate boundary: `pg-guard` must not pull the
//! whole flow executor). Recorded as a deviation candidate.
//!
//! Supported syntax: literals, `.`, escapes (`\d \D \w \W \s \S \n \r \t \0 \uXXXX` and any escaped
//! punctuation), character classes (`[a-z0-9_]`, negation `[^...]`), groups (`(...)`, `(?:...)`),
//! alternation (`|`), anchors `^`/`$`, and the quantifiers `* + ? {m} {m,} {m,n}` with an optional
//! lazy `?` (laziness does not change `test`, only where the match ends).
//!
//! Not supported (a pattern that uses them is refused, and `validate_rail_fields` then answers the
//! TS `500 RAIL_FIELD_CONFIGURATION_INVALID`): lookaround (`(?=`, `(?!`, `(?<=`, `(?<!`),
//! backreferences (`\1`), named groups, flags other than the implicit none, and Unicode property
//! escapes (`\p{...}`). A pattern without a match anchor is searched anywhere, like `RegExp.test`.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock, RwLock};

/// A compiled pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsRegex {
    root: Node,
    starts_anchored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Empty,
    Char(char),
    Any,
    Class(CharClass),
    Start,
    End,
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CharClass {
    negated: bool,
    items: Vec<ClassItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ClassItem {
    Char(char),
    Range(char, char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

/// Why a pattern was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegexError {
    Empty,
    UnterminatedGroup,
    UnterminatedClass,
    Unsupported,
    NothingToRepeat,
    InvalidQuantifier,
    InvalidEscape,
    TooComplex,
}

impl std::fmt::Display for RegexError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "regular expression is empty",
            Self::UnterminatedGroup => "unterminated group",
            Self::UnterminatedClass => "unterminated character class",
            Self::Unsupported => "regular expression uses an unsupported construct",
            Self::NothingToRepeat => "nothing to repeat",
            Self::InvalidQuantifier => "invalid quantifier",
            Self::InvalidEscape => "invalid escape",
            Self::TooComplex => "regular expression is too complex",
        })
    }
}

impl std::error::Error for RegexError {}

impl JsRegex {
    /// Compile a pattern.
    ///
    /// An empty pattern is the JavaScript empty regex, which matches every string; it is refused
    /// here so a misconfigured rail field cannot silently accept every value.
    pub fn new(pattern: &str) -> Result<Self, RegexError> {
        if pattern.is_empty() {
            return Err(RegexError::Empty);
        }
        let chars: Vec<char> = pattern.chars().collect();
        let mut parser = Parser {
            chars,
            position: 0,
            depth: 0,
        };
        let root = parser.parse_alternation()?;
        if parser.position != parser.chars.len() {
            return Err(RegexError::UnterminatedGroup);
        }
        let starts_anchored = starts_with_anchor(&root);
        Ok(Self {
            root,
            starts_anchored,
        })
    }

    /// Compile a pattern using a bounded (`512`-entry) process-wide cache.
    pub fn compile_cached(pattern: &str) -> Result<Arc<Self>, RegexError> {
        compile_cached(pattern)
    }

    /// `RegExp.test`: true when the pattern matches anywhere in the value.
    #[must_use]
    pub fn is_match(&self, value: &str) -> bool {
        let text: Vec<char> = value.chars().collect();
        let end = text.len();
        if self.starts_anchored {
            return !ends(&self.root, &text, 0, end).is_empty();
        }
        for index in 0..=end {
            if !ends(&self.root, &text, index, end).is_empty() {
                return true;
            }
        }
        false
    }
}

fn starts_with_anchor(node: &Node) -> bool {
    match node {
        Node::Start => true,
        Node::Concat(children) => children.first().is_some_and(starts_with_anchor),
        Node::Alt(children) => children.iter().all(starts_with_anchor),
        Node::Repeat { node, min, .. } => *min > 0 && starts_with_anchor(node),
        _ => false,
    }
}

struct Parser {
    chars: Vec<char>,
    position: usize,
    depth: u8,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.position).copied()
    }

    fn next(&mut self) -> Option<char> {
        let value = self.peek();
        if value.is_some() {
            self.position += 1;
        }
        value
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn parse_alternation(&mut self) -> Result<Node, RegexError> {
        let mut branches = Vec::new();
        loop {
            let branch = self.parse_sequence()?;
            branches.push(branch);
            if !self.eat('|') {
                break;
            }
        }
        Ok(if branches.len() == 1 {
            match branches.pop() {
                Some(node) => node,
                None => Node::Empty,
            }
        } else {
            Node::Alt(branches)
        })
    }

    fn parse_sequence(&mut self) -> Result<Node, RegexError> {
        let mut items = Vec::new();
        while let Some(character) = self.peek() {
            if character == '|' || character == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            let atom = self.parse_quantifier(atom)?;
            items.push(atom);
        }
        Ok(match items.len() {
            0 => Node::Empty,
            1 => match items.pop() {
                Some(node) => node,
                None => Node::Empty,
            },
            _ => Node::Concat(items),
        })
    }

    fn parse_atom(&mut self) -> Result<Node, RegexError> {
        let character = self.next().ok_or(RegexError::Unsupported)?;
        match character {
            '^' => Ok(Node::Start),
            '$' => Ok(Node::End),
            '.' => Ok(Node::Any),
            '(' => {
                self.depth = self.depth.saturating_add(1);
                if self.depth > 32 {
                    return Err(RegexError::TooComplex);
                }
                // Non-capturing groups are accepted only in their `(?:` form; lookaround starts
                // with `(?` too and must be refused.
                if self.peek() == Some('?') {
                    let mut lookahead = self.chars.iter().skip(self.position).take(2).copied();
                    let first = lookahead.next();
                    let second = lookahead.next();
                    if first == Some('?') && second == Some(':') {
                        self.position += 2;
                    } else {
                        return Err(RegexError::Unsupported);
                    }
                }
                let inner = self.parse_alternation()?;
                if !self.eat(')') {
                    return Err(RegexError::UnterminatedGroup);
                }
                self.depth = self.depth.saturating_sub(1);
                Ok(inner)
            }
            ')' => Err(RegexError::UnterminatedGroup),
            '[' => self.parse_class(),
            '\\' => self.parse_escape(),
            '*' | '+' | '?' => Err(RegexError::NothingToRepeat),
            '{' => Err(RegexError::NothingToRepeat),
            literal => Ok(Node::Char(literal)),
        }
    }

    fn parse_quantifier(&mut self, atom: Node) -> Result<Node, RegexError> {
        let Some(character) = self.peek() else {
            return Ok(atom);
        };
        let (min, max) = match character {
            '*' => {
                self.position += 1;
                (0, None)
            }
            '+' => {
                self.position += 1;
                (1, None)
            }
            '?' => {
                self.position += 1;
                (0, Some(1))
            }
            '{' => {
                self.position += 1;
                let min = self.parse_number()?;
                let max = if self.eat(',') {
                    if self.peek() == Some('}') {
                        None
                    } else {
                        Some(self.parse_number()?)
                    }
                } else {
                    Some(min)
                };
                if !self.eat('}') {
                    return Err(RegexError::InvalidQuantifier);
                }
                if let Some(max) = max {
                    if max < min {
                        return Err(RegexError::InvalidQuantifier);
                    }
                }
                if min > 1000 {
                    return Err(RegexError::TooComplex);
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        if matches!(atom, Node::Start | Node::End | Node::Empty) {
            return Err(RegexError::NothingToRepeat);
        }
        // A lazy quantifier (`*?`) changes the preferred end of a match, not whether `test` matches.
        if self.peek() == Some('?') {
            self.position += 1;
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn parse_number(&mut self) -> Result<u32, RegexError> {
        let mut digits = String::new();
        while let Some(character) = self.peek() {
            if character.is_ascii_digit() {
                digits.push(character);
                self.position += 1;
            } else {
                break;
            }
        }
        if digits.is_empty() {
            return Err(RegexError::InvalidQuantifier);
        }
        digits
            .parse::<u32>()
            .map_err(|_| RegexError::InvalidQuantifier)
    }

    fn parse_class(&mut self) -> Result<Node, RegexError> {
        let negated = self.eat('^');
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let Some(character) = self.next() else {
                return Err(RegexError::UnterminatedClass);
            };
            if character == ']' && !first {
                break;
            }
            first = false;
            let item = if character == '\\' {
                self.parse_class_escape()?
            } else {
                ClassItem::Char(character)
            };
            // A range is only valid when both ends are plain characters and no `-` ends the class.
            if let ClassItem::Char(start) = item {
                if self.peek() == Some('-')
                    && self
                        .chars
                        .get(self.position + 1)
                        .is_some_and(|next| *next != ']')
                {
                    self.position += 1;
                    let end_character = self.next().ok_or(RegexError::UnterminatedClass)?;
                    let end = if end_character == '\\' {
                        match self.parse_class_escape()? {
                            ClassItem::Char(value) => value,
                            _ => return Err(RegexError::InvalidEscape),
                        }
                    } else {
                        end_character
                    };
                    items.push(ClassItem::Range(start, end));
                    continue;
                }
                items.push(ClassItem::Char(start));
                continue;
            }
            items.push(item);
        }
        Ok(Node::Class(CharClass { negated, items }))
    }

    fn parse_class_escape(&mut self) -> Result<ClassItem, RegexError> {
        let character = self.next().ok_or(RegexError::InvalidEscape)?;
        Ok(match character {
            'd' => ClassItem::Digit,
            'D' => ClassItem::NotDigit,
            'w' => ClassItem::Word,
            'W' => ClassItem::NotWord,
            's' => ClassItem::Space,
            'S' => ClassItem::NotSpace,
            'n' => ClassItem::Char('\n'),
            'r' => ClassItem::Char('\r'),
            't' => ClassItem::Char('\t'),
            '0' => ClassItem::Char('\0'),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    hex.push(self.next().ok_or(RegexError::InvalidEscape)?);
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| RegexError::InvalidEscape)?;
                ClassItem::Char(char::from_u32(value).ok_or(RegexError::InvalidEscape)?)
            }
            other => ClassItem::Char(other),
        })
    }

    fn parse_escape(&mut self) -> Result<Node, RegexError> {
        let character = self.next().ok_or(RegexError::InvalidEscape)?;
        Ok(match character {
            'd' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Digit],
            }),
            'D' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotDigit],
            }),
            'w' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Word],
            }),
            'W' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotWord],
            }),
            's' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Space],
            }),
            'S' => Node::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotSpace],
            }),
            'n' => Node::Char('\n'),
            'r' => Node::Char('\r'),
            't' => Node::Char('\t'),
            '0' => Node::Char('\0'),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    hex.push(self.next().ok_or(RegexError::InvalidEscape)?);
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| RegexError::InvalidEscape)?;
                Node::Char(char::from_u32(value).ok_or(RegexError::InvalidEscape)?)
            }
            'b' | 'B' => return Err(RegexError::Unsupported),
            'p' | 'P' => return Err(RegexError::Unsupported),
            '1'..='9' => return Err(RegexError::Unsupported),
            other => Node::Char(other),
        })
    }
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn is_space(character: char) -> bool {
    matches!(
        character,
        ' ' | '\t'
            | '\n'
            | '\u{000B}'
            | '\u{000C}'
            | '\r'
            | '\u{0085}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

impl CharClass {
    fn matches(&self, character: char) -> bool {
        let hit = self.items.iter().any(|item| match item {
            ClassItem::Char(value) => *value == character,
            ClassItem::Range(start, end) => (*start..=*end).contains(&character),
            ClassItem::Digit => character.is_ascii_digit(),
            ClassItem::NotDigit => !character.is_ascii_digit(),
            ClassItem::Word => is_word(character),
            ClassItem::NotWord => !is_word(character),
            ClassItem::Space => is_space(character),
            ClassItem::NotSpace => !is_space(character),
        });
        hit != self.negated
    }
}

fn ends(node: &Node, text: &[char], position: usize, len: usize) -> Vec<usize> {
    match node {
        Node::Empty => vec![position],
        Node::Start => {
            if position == 0 {
                vec![position]
            } else {
                Vec::new()
            }
        }
        Node::End => {
            // JavaScript `$` also matches immediately before a final line terminator.
            if position == len
                || (position + 1 == len
                    && text
                        .get(position)
                        .is_some_and(|character| *character == '\n'))
            {
                vec![position]
            } else {
                Vec::new()
            }
        }
        Node::Char(expected) => {
            if text.get(position) == Some(expected) {
                vec![position + 1]
            } else {
                Vec::new()
            }
        }
        Node::Any => match text.get(position) {
            Some(character) if !matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}') => {
                vec![position + 1]
            }
            _ => Vec::new(),
        },
        Node::Class(class) => match text.get(position) {
            Some(character) if class.matches(*character) => vec![position + 1],
            _ => Vec::new(),
        },
        Node::Concat(children) => {
            let mut positions = vec![position];
            for child in children {
                let mut next = BTreeSet::new();
                for current in positions {
                    for end in ends(child, text, current, len) {
                        next.insert(end);
                    }
                }
                positions = next.into_iter().collect();
                if positions.is_empty() {
                    return positions;
                }
            }
            positions
        }
        Node::Alt(children) => {
            let mut positions = BTreeSet::new();
            for child in children {
                for end in ends(child, text, position, len) {
                    positions.insert(end);
                }
            }
            positions.into_iter().collect()
        }
        Node::Repeat { node, min, max } => {
            let limit = match max {
                Some(value) => *value as usize,
                None => len.saturating_add(1),
            };
            let mut reachable: BTreeSet<usize> = BTreeSet::new();
            reachable.insert(position);
            let mut results = BTreeSet::new();
            if *min == 0 {
                results.insert(position);
            }
            for count in 1..=limit {
                let mut next = BTreeSet::new();
                for current in &reachable {
                    for end in ends(node, text, *current, len) {
                        next.insert(end);
                    }
                }
                if next.is_empty() {
                    break;
                }
                if count >= *min as usize {
                    results.extend(next.iter().copied());
                }
                // A repetition that cannot advance would loop forever.
                if next.iter().all(|end| *end == position) {
                    break;
                }
                reachable = next;
            }
            results.into_iter().collect()
        }
    }
}

const REGEX_CACHE_MAX_ENTRIES: usize = 512;

type CompiledRegexMap = HashMap<String, Result<Arc<JsRegex>, RegexError>>;

static REGEX_CACHE: OnceLock<RwLock<CompiledRegexMap>> = OnceLock::new();

/// Compile a pattern using a bounded (`512`-entry) process-wide cache.
pub fn compile_cached(pattern: &str) -> Result<Arc<JsRegex>, RegexError> {
    let cache = REGEX_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    {
        let guard = cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = guard.get(pattern) {
            return entry.clone();
        }
    }
    let compiled = JsRegex::new(pattern).map(Arc::new);
    let mut guard = cache
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(entry) = guard.get(pattern) {
        return entry.clone();
    }
    if guard.len() >= REGEX_CACHE_MAX_ENTRIES {
        if let Some(evict_key) = guard.keys().next().cloned() {
            guard.remove(&evict_key);
        }
    }
    guard.insert(pattern.to_owned(), compiled.clone());
    compiled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, value: &str) -> bool {
        match JsRegex::new(pattern) {
            Ok(regex) => regex.is_match(value),
            Err(error) => panic!("pattern {pattern}: {error}"),
        }
    }

    #[test]
    fn anchored_numeric_patterns_of_the_seeded_rails() {
        assert!(matches("^09[0-9]{8}$", "0912345678"));
        assert!(!matches("^09[0-9]{8}$", "091234567"));
        assert!(matches("^[0-9]{4}$", "1234"));
        assert!(!matches("^[0-9]{4}$", "12a4"));
        assert!(matches("^(19[2-9][0-9]|20[01][0-9])$", "1990"));
        assert!(!matches("^(19[2-9][0-9]|20[01][0-9])$", "1890"));
        assert!(matches("^NP-[0-9]{12}$", "NP-123456789012"));
    }

    #[test]
    fn classes_escapes_and_email_pattern() {
        assert!(matches("^[A-Za-z0-9 ._-]{2,64}$", "Al Noor Trading Co."));
        assert!(!matches(
            "^[A-Za-z0-9 ._-]{2,64}$",
            "Al Noor Trading Co. (Ltd)"
        ));
        assert!(matches(
            r"^[^@\s]+@[^@\s]+\.[A-Za-z]{2,}$",
            "finance@example.ly"
        ));
        assert!(!matches(
            r"^[^@\s]+@[^@\s]+\.[A-Za-z]{2,}$",
            "finance@example"
        ));
        assert!(matches("^[A-Za-z0-9-]{4,32}$", "INV-2026-0001"));
    }

    #[test]
    fn unanchored_patterns_search_anywhere() {
        assert!(matches("[0-9]{3}", "abc123def"));
        assert!(!matches("[0-9]{4}", "abc123def"));
    }

    #[test]
    fn unsupported_constructs_are_refused() {
        assert_eq!(JsRegex::new("(?=abc)"), Err(RegexError::Unsupported));
        assert_eq!(JsRegex::new("(?!abc)"), Err(RegexError::Unsupported));
        assert_eq!(JsRegex::new(r"(a)\1"), Err(RegexError::Unsupported));
        assert_eq!(JsRegex::new("[a-z"), Err(RegexError::UnterminatedClass));
        assert_eq!(JsRegex::new("(a"), Err(RegexError::UnterminatedGroup));
        assert_eq!(JsRegex::new("*"), Err(RegexError::NothingToRepeat));
        assert_eq!(JsRegex::new(""), Err(RegexError::Empty));
    }

    #[test]
    fn arabic_literals_match() {
        assert!(matches("^مرحبا$", "مرحبا"));
        assert!(!matches("^مرحبا$", "مرحبا!"));
    }

    #[test]
    fn compile_cached_reuses_arc_and_bounds_entries() {
        let first = compile_cached("^[0-9]{4}$").expect("valid pattern");
        let second = compile_cached("^[0-9]{4}$").expect("cached pattern");
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(compile_cached(""), Err(RegexError::Empty));

        for index in 0..(REGEX_CACHE_MAX_ENTRIES + 32) {
            let pattern = format!("^tok_{index}$");
            assert!(compile_cached(&pattern).is_ok());
        }
        let cache = REGEX_CACHE
            .get()
            .expect("cache initialized")
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(cache.len() <= REGEX_CACHE_MAX_ENTRIES);
    }
}
