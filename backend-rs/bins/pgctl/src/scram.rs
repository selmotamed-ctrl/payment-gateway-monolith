//! Deterministic SCRAM-SHA-256 verifiers for PostgreSQL roles and the PgBouncer userlist.
//!
//! PgBouncer can only pass a SCRAM login through to PostgreSQL when its `userlist.txt` verifier is
//! byte-identical to the role's `pg_authid.rolpassword` (same salt, iterations and keys). pgctl
//! therefore computes the verifier once, on the control host, and writes the same string to both
//! places: `ALTER ROLE … PASSWORD '<verifier>'` (PostgreSQL stores a pre-hashed SCRAM secret
//! verbatim) and `"role" "<verifier>"` in the userlist.
//!
//! The salt is derived from the secret and a context label (HMAC-SHA-256), so re-running a deploy
//! renders the same files (idempotent convergence) while two different passwords never share a
//! salt. Plaintext never leaves the control host through this path.

#![forbid(unsafe_code)]

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// PostgreSQL's default `scram_iterations`.
pub const SCRAM_ITERATIONS: u32 = 4096;

type HmacSha256 = Hmac<Sha256>;

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac =
        <HmacSha256 as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().into()
}

/// PBKDF2-HMAC-SHA-256 with a single 32-byte output block (`Hi()` in RFC 5802).
fn salted_password(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut block = Vec::with_capacity(salt.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac(password, &block);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac(password, &u);
        for (o, b) in out.iter_mut().zip(u.iter()) {
            *o ^= b;
        }
    }
    out
}

/// SCRAM-SHA-256 verifier with an explicit salt (`SCRAM-SHA-256$<i>:<salt>$<StoredKey>:<ServerKey>`).
///
/// The password is used as-is (no SASLprep): pgctl-generated secrets are ASCII, for which SASLprep
/// is the identity.
#[must_use]
pub fn verifier_with_salt(password: &str, salt: &[u8], iterations: u32) -> String {
    let salted = salted_password(password.as_bytes(), salt, iterations);
    let client_key = hmac(&salted, b"Client Key");
    let stored_key = Sha256::digest(client_key);
    let server_key = hmac(&salted, b"Server Key");
    format!(
        "SCRAM-SHA-256${iterations}:{}${}:{}",
        STANDARD.encode(salt),
        STANDARD.encode(stored_key),
        STANDARD.encode(server_key)
    )
}

/// Deterministic verifier for one secret: the 16-byte salt is `HMAC(password, "pgctl-scram:" || context)`.
#[must_use]
pub fn verifier(password: &str, context: &str) -> String {
    let derived = hmac(
        password.as_bytes(),
        format!("pgctl-scram:{}", context.trim().to_ascii_lowercase()).as_bytes(),
    );
    verifier_with_salt(password, &derived[..16], SCRAM_ITERATIONS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_a_postgresql_generated_verifier() {
        // `SELECT rolpassword` after `SET password_encryption = 'scram-sha-256';
        // CREATE ROLE t PASSWORD 'pencil'` with the salt pinned (RFC 7677 test vector salt).
        let salt = STANDARD.decode("W22ZaJ0SNY7soEsUEjb6gQ==").expect("salt");
        assert_eq!(
            verifier_with_salt("pencil", &salt, 4096),
            "SCRAM-SHA-256$4096:W22ZaJ0SNY7soEsUEjb6gQ==$WG5d8oPm3OtcPnkdi4Uo7BkeZkBFzpcXkuLmtbsT4qY=:wfPLwcE6nTWhTAmQ7tl2KeoiWGPlZqQxSrmfPwDl2dU="
        );
    }

    #[test]
    fn deterministic_per_secret_and_context() {
        let a = verifier("Pg-secret-1", "pg_db_password");
        assert_eq!(a, verifier("Pg-secret-1", "pg_db_password"));
        assert_ne!(a, verifier("Pg-secret-1", "pg_app_password"));
        assert_ne!(a, verifier("Pg-secret-2", "pg_db_password"));
        assert!(a.starts_with("SCRAM-SHA-256$4096:"));
        assert!(!a.contains("Pg-secret-1"));
    }
}
