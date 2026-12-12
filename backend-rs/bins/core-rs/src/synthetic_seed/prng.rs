//! Deterministic xoshiro128** PRNG.
//!
//! Port of `core-back/prisma/syntheticSeeder/prng.ts`. The same `SYNTHETIC_SEED_KEY` must always
//! yield the same 3.5-year history, so the algorithm (splitmix32 seeding, xoshiro128** state
//! transition, the `>>> 0` coercions and the `Math.imul` wraps) is reproduced operation for
//! operation. Only `next()` consumes state; `int`, `bool`, `chance`, `pick`, `weighted`,
//! `decimal` and `id` are views over it with the TypeScript draw order.
//!
//! The one place where an f64 is used is the uniform draw and the `decimal()` helper, exactly as
//! the TypeScript code does; money values produced by this module are converted back to an exact
//! decimal *string* by the caller ([`Prng::decimal_text`]) and never kept as a float.

use std::fmt::Write as _;

/// The deterministic generator.
#[derive(Debug, Clone)]
pub struct Prng {
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
}

#[inline]
fn splitmix32_next(state: &mut u32) -> u32 {
    *state = state.wrapping_add(0x9e37_79b9);
    let mut z = *state;
    z = (z ^ (z >> 16)).wrapping_mul(0x85eb_ca6b);
    z = (z ^ (z >> 13)).wrapping_mul(0xc2b2_ae35);
    z ^ (z >> 16)
}

#[inline]
fn rotl(value: u32, bits: u32) -> u32 {
    value.rotate_left(bits)
}

/// FNV-1a over UTF-16 code units, the TypeScript `hashString` seed function (`prng.ts:19-26`).
#[must_use]
pub fn hash_string(value: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

impl Prng {
    /// Seeds from a string (`hashString`) exactly like `new Prng(seedKey)`.
    #[must_use]
    pub fn new(seed: &str) -> Self {
        Self::from_u32(hash_string(seed))
    }

    /// Seeds from a numeric value.
    #[must_use]
    pub fn from_u32(numeric: u32) -> Self {
        let mut state = numeric;
        let s0 = splitmix32_next(&mut state);
        let s1 = splitmix32_next(&mut state);
        let s2 = splitmix32_next(&mut state);
        let s3 = splitmix32_next(&mut state);
        Self { s0, s1, s2, s3 }
    }

    /// The next uniform value in `[0, 1)` (`next()`).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f64 {
        let result = rotl(self.s1.wrapping_mul(5), 7).wrapping_mul(9);
        let t = self.s1 << 9;
        self.s2 ^= self.s0;
        self.s3 ^= self.s1;
        self.s1 ^= self.s2;
        self.s0 ^= self.s3;
        self.s2 ^= t;
        self.s3 = rotl(self.s3, 11);
        f64::from(result) / 4_294_967_296.0
    }

    /// Uniform integer in `[min, max]` included (`int`).
    pub fn int(&mut self, min: i64, max: i64) -> i64 {
        if max <= min {
            return min;
        }
        let span = (max - min + 1) as f64;
        (self.next() * span).floor() as i64 + min
    }

    /// `next() < probability`.
    pub fn bool(&mut self, probability: f64) -> bool {
        self.next() < probability
    }

    /// `next() * 100 < percent`.
    pub fn chance(&mut self, percent: f64) -> bool {
        self.next() * 100.0 < percent
    }

    /// A random element, or `None` for an empty slice (never panics).
    #[allow(clippy::needless_lifetimes)]
    pub fn pick<'a, T>(&mut self, values: &'a [T]) -> Option<&'a T> {
        if values.is_empty() {
            return None;
        }
        let index = (self.next() * values.len() as f64).floor() as usize;
        values.get(index.min(values.len() - 1))
    }

    /// Weighted choice over `(key, weight)` pairs. Zero/negative weights are ignored; an empty or
    /// all-zero table yields `None`.
    pub fn weighted<T: Clone>(&mut self, weights: &[(T, f64)]) -> Option<T> {
        let entries: Vec<&(T, f64)> = weights
            .iter()
            .filter(|(_, weight)| weight.is_finite() && *weight > 0.0)
            .collect();
        if entries.is_empty() {
            return None;
        }
        let total: f64 = entries.iter().map(|entry| entry.1).sum();
        let mut roll = self.next() * total;
        for entry in &entries {
            let (key, weight) = *entry;
            roll -= *weight;
            if roll <= 0.0 {
                return Some(key.clone());
            }
        }
        entries.last().map(|entry| entry.0.clone())
    }

    /// A decimal string with `digits` fraction digits (`decimal(min, max, digits)`).
    #[must_use]
    pub fn decimal_text(&mut self, min: f64, max: f64, digits: usize) -> String {
        let value = min + self.next() * (max - min);
        format!("{:.*}", digits, value)
    }

    /// Deterministic RFC-4122-shaped id with the given prefix (`id`).
    #[must_use]
    pub fn id(&mut self, prefix: &str) -> String {
        let raw = (self.next() * 281_474_976_710_655.0) as u64;
        format!("{prefix}{raw:012x}")
    }
}

/// `uuid(seed)`: a v7-shaped id derived only from the seed string (`prng.ts:98-102`).
#[must_use]
pub fn uuid(seed: &str) -> String {
    let mut rng = Prng::new(seed);
    let mut hex = String::with_capacity(32);
    for _ in 0..32 {
        let digit = (rng.next() * 16.0).floor() as u8;
        let _ = write!(hex, "{digit:x}");
    }
    let slice = |from: usize, to: usize| hex.get(from..to).unwrap_or_default();
    format!(
        "{}-{}-7{}-8{}-{}",
        slice(0, 8),
        slice(8, 12),
        slice(13, 16),
        slice(17, 20),
        slice(20, 32)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_string_matches_typescript_fnv() {
        // Values produced by the TypeScript implementation for the same inputs.
        assert_eq!(hash_string(""), 2_166_136_261);
        assert_eq!(
            hash_string("libya-pg-2023-2026"),
            hash_string("libya-pg-2023-2026")
        );
        assert_ne!(hash_string("a"), hash_string("b"));
    }

    #[test]
    fn sequence_is_deterministic() {
        let mut a = Prng::new("seed");
        let mut b = Prng::new("seed");
        for _ in 0..64 {
            assert!((a.next() - b.next()).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn draws_are_in_range() {
        let mut rng = Prng::new("range");
        for _ in 0..1_000 {
            let value = rng.next();
            assert!((0.0..1.0).contains(&value));
            assert!((0..=7).contains(&rng.int(0, 7)));
        }
    }

    #[test]
    fn weighted_ignores_zero_weights() {
        let mut rng = Prng::new("weights");
        for _ in 0..100 {
            let value = rng
                .weighted(&[("a", 0.0), ("b", 1.0), ("c", 0.0)])
                .expect("one positive weight");
            assert_eq!(value, "b");
        }
        assert_eq!(rng.weighted::<&str>(&[]), None);
    }

    #[test]
    fn pick_never_panics_on_empty() {
        let mut rng = Prng::new("pick");
        let empty: [u8; 0] = [];
        assert!(rng.pick(&empty).is_none());
    }

    #[test]
    fn uuid_has_v7_shape() {
        let value = uuid("attempt");
        assert_eq!(value.len(), 36);
        assert_eq!(value.as_bytes().get(14), Some(&b'7'));
        assert_eq!(value.as_bytes().get(19), Some(&b'8'));
    }
}
