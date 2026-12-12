//! SHA-256 helpers backed by [`sha2::Sha256`].
//!
//! Port of `createHash("sha256").update(data).digest("hex")` in
//! `core-back/lib/reportEngineSdk/{specHash,index}.ts`.
//!
//! Retained as a thin wrapper so existing crate modules (such as [`crate::executor`]) and external
//! callers of `pg_report_engine::sha256::{digest, digest_hex}` keep their public API while
//! delegating all hashing to the audited workspace `sha2` crate.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

/// SHA-256 of `data`.
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:specContentSha256` (`createHash("sha256")`).
#[must_use]
pub fn digest(data: &[u8]) -> [u8; 32] {
    let hash = Sha256::digest(data);
    let mut out = [0_u8; 32];
    out.copy_from_slice(&hash);
    out
}

/// Lower-case hex SHA-256, matching Node's `createHash("sha256").update(data).digest("hex")`.
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:specContentSha256`.
#[must_use]
pub fn digest_hex(data: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest(data) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nist_vectors() {
        assert_eq!(
            digest_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            digest_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            digest_hex(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            ),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );
    }

    #[test]
    fn padding_boundaries() {
        // 55, 56 and 63 bytes exercise the length-encoding edge of the SHA-256 block rule.
        for length in [0usize, 1, 55, 56, 63, 64, 65, 1000] {
            let data = vec![b'a'; length];
            let raw = digest(&data);
            let first = digest_hex(&data);
            let second = digest_hex(&data);
            assert_eq!(raw.len(), 32);
            assert_eq!(first, second);
            assert_eq!(first.len(), 64);
            assert!(first
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        }
        // Incremental sanity: the digest depends on every byte.
        assert_ne!(digest_hex(b"abc"), digest_hex(b"abd"));
    }
}
