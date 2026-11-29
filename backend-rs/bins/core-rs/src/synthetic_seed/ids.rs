//! Namespaced, deterministic id factory.
//!
//! Port of `createIdFactory` (`context.ts:260-269`): the first 64 bits of every id come from
//! `sha256("synthetic-seeder:<namespace>:<seedKey>")`, the rest is a monotonically increasing
//! counter. Two seed keys or namespaces therefore never collide, while a run is reproducible.
//!
//! The TypeScript comment calls this a "version 7 nibble, variant 8" id. It is RFC-4122 *shaped*
//! (the version nibble is literally `7` and the variant nibble literally `8`) but not a valid v7
//! timestamp; the database stores it as `uuid`, which only enforces the shape. The Rust port
//! reproduces the same bytes so a TS-seeded database and a Rust-seeded one use the same ids.

use pg_crypto::sha256_hex;
use uuid::Uuid;

use crate::synthetic_seed::error::SyntheticSeedError;

/// The maximum counter value the TypeScript factory allows (`0xffffffffffff`).
pub const MAX_ID_COUNTER: u64 = 0x0000_ffff_ffff_ffff;

/// A deterministic id factory.
#[derive(Debug, Clone)]
pub struct IdFactory {
    prefix: String,
    counter: u64,
}

impl IdFactory {
    /// Builds the prefix from the namespace and seed key.
    #[must_use]
    pub fn new(namespace: &str, seed_key: &str) -> Self {
        let digest = sha256_hex(format!("synthetic-seeder:{namespace}:{seed_key}").as_bytes());
        let part = |from: usize, to: usize| digest.get(from..to).unwrap_or("0000");
        let prefix = format!(
            "{}-{}-7{}-8{}",
            part(0, 8),
            part(8, 12),
            part(12, 15),
            part(15, 18)
        );
        Self { prefix, counter: 0 }
    }

    /// Returns the next id. The `entity` argument is intentionally ignored by the TypeScript
    /// factory; it is kept so generators read like their source.
    pub fn next_id(&mut self, _entity: &str) -> Result<String, SyntheticSeedError> {
        self.counter = self
            .counter
            .checked_add(1)
            .filter(|value| *value <= MAX_ID_COUNTER)
            .ok_or_else(|| SyntheticSeedError::generation("synthetic id space exhausted"))?;
        Ok(format!("{}-{:012x}", self.prefix, self.counter))
    }

    /// Number of ids handed out so far (diagnostics).
    #[must_use]
    pub fn issued(&self) -> u64 {
        self.counter
    }

    /// The 18-character prefix shared by every id of this run.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
}

/// Parses a generated id into a `Uuid`, with a typed error instead of a panic.
pub fn parse_uuid(value: &str, what: &str) -> Result<Uuid, SyntheticSeedError> {
    Uuid::parse_str(value).map_err(|error| {
        SyntheticSeedError::generation(format!("{what} is not a valid uuid ('{value}'): {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_namespaced_and_monotonic() {
        let mut first = IdFactory::new("synthv1", "a");
        let mut second = IdFactory::new("synthv1", "b");
        let a = first.next_id("user").expect("id");
        let b = first.next_id("user").expect("id");
        let c = second.next_id("user").expect("id");
        assert_ne!(a, c);
        assert!(b.ends_with("000000000002"));
        assert_eq!(a.len(), 36);
        assert_eq!(first.issued(), 2);
        assert!(parse_uuid(&a, "test id").is_ok());
    }

    #[test]
    fn ids_have_the_typescript_shape() {
        let mut ids = IdFactory::new("ns", "key");
        let id = ids.next_id("x").expect("id");
        assert_eq!(id.as_bytes().get(14), Some(&b'7'));
        assert_eq!(id.as_bytes().get(19), Some(&b'8'));
    }

    #[test]
    fn invalid_uuid_is_a_typed_error() {
        assert!(parse_uuid("not-a-uuid", "test").is_err());
    }
}
