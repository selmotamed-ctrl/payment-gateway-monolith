//! PostgreSQL Full-Text Search (FTS) and Arabic-aware normalisation (`E-F15`).
//!
//! Mirrors the database `pgw_normalize_arabic(text)` function installed in migration
//! `20261201090000_evolution_database_v2` so Rust queries and GIN `tsvector` indexes agree on
//! normalised Arabic alef/teh-marbuta/yeh forms and stripped diacritics.

#![forbid(unsafe_code)]

/// Strip Arabic tashkeel diacritics and normalise alef variants (`أ إ آ -> ا`), `ى -> ي`, `ة -> ه`,
/// and ASCII/Latin casing (`E-F15`).
#[must_use]
pub fn normalize_arabic_fts(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        let mapped = match ch {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => continue, // diacritics & tatweel
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            c if c.is_whitespace() => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
                continue;
            }
            c => {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
                prev_space = false;
                continue;
            }
        };
        out.push(mapped);
        prev_space = false;
    }
    out.trim().to_owned()
}

/// Build a safe conjunction prefix `tsquery` expression for `to_tsquery('simple', $1)` (`E-F15`).
#[must_use]
pub fn build_simple_prefix_tsquery(raw_query: &str) -> Option<String> {
    let normalized = normalize_arabic_fts(raw_query);
    let mut out = String::with_capacity(normalized.len() + 8);
    let mut token = String::new();
    for ch in normalized.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '_' {
            push_tsquery_token(&mut out, &mut token);
        } else if ch.is_alphanumeric() {
            token.push(ch);
        }
    }
    push_tsquery_token(&mut out, &mut token);
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn push_tsquery_token(out: &mut String, token: &mut String) {
    if token.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str(" & ");
    }
    out.push_str(token);
    out.push_str(":*");
    token.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_arabic_diacritics_and_forms_into_tsquery() {
        assert_eq!(normalize_arabic_fts("أحمدُ  الشركة"), "احمد الشركه");
        assert_eq!(
            build_simple_prefix_tsquery("أحمد علي!"),
            Some("احمد:* & علي:*".to_owned())
        );
        assert_eq!(build_simple_prefix_tsquery("   !!!  "), None);
        assert_eq!(build_simple_prefix_tsquery("-"), None);
        assert_eq!(build_simple_prefix_tsquery("--"), None);
        assert_eq!(build_simple_prefix_tsquery("_"), None);
        assert_eq!(
            build_simple_prefix_tsquery("acme - test"),
            Some("acme:* & test:*".to_owned())
        );
        assert_eq!(
            build_simple_prefix_tsquery("acme-test"),
            Some("acme:* & test:*".to_owned())
        );
        assert_eq!(
            build_simple_prefix_tsquery("pay_123"),
            Some("pay:* & 123:*".to_owned())
        );
    }
}
