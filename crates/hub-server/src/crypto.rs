//! Password hashing (argon2id), token hashing (SHA-256), TOTP (RFC 6238) and
//! base32 (RFC 4648) for ADR-008.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::util::ct_eq;

/// Minimum password length for dashboard accounts.
pub const MIN_PASSWORD_CHARS: usize = 10;
/// TOTP period (seconds).
pub const TOTP_STEP_S: i64 = 30;

/// SHA-256 of `s`, lowercase hex. Used for session tokens and hub API keys
/// (high-entropy random secrets: a slow KDF adds nothing).
pub fn sha256_hex(s: &str) -> String {
    let d = Sha256::digest(s.as_bytes());
    let mut out = String::with_capacity(64);
    for b in d {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// argon2id PHC string (OWASP defaults: m=19 MiB, t=2, p=1).
pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let mut salt = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut salt);
    let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow::anyhow!("salt: {e}"))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))
}

/// Constant-time verification against a PHC string (`false` on a malformed hash).
pub fn verify_password(password: &str, phc: &str) -> bool {
    match PasswordHash::new(phc) {
        Ok(h) => Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok(),
        Err(_) => false,
    }
}

/// A valid argon2id hash of a random password, verified against when the
/// username does not exist so that timing does not reveal valid usernames.
pub fn dummy_hash() -> &'static str {
    static H: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        hash_password(&hub_store::random_token(24)).unwrap_or_else(|_| {
            "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzYWx0$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into()
        })
    })
}

/// Password policy check: `Err(message)` when too weak.
pub fn check_password(p: &str) -> Result<(), String> {
    if p.chars().count() < MIN_PASSWORD_CHARS {
        return Err(format!(
            "password must be at least {MIN_PASSWORD_CHARS} characters"
        ));
    }
    if p.chars().count() > 256 {
        return Err("password is too long (max 256 characters)".into());
    }
    Ok(())
}

// ------------------------------------------------------------------ base32

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// RFC 4648 base32 without padding.
pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buf: u64 = 0;
    let mut bits = 0;
    for &b in data {
        buf = (buf << 8) | u64::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// RFC 4648 base32 (case-insensitive, padding and spaces ignored).
pub fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u64 = 0;
    let mut bits = 0;
    for c in s.chars().filter(|c| !c.is_whitespace() && *c != '=') {
        let v = B32
            .iter()
            .position(|&x| x as char == c.to_ascii_uppercase())? as u64;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

// -------------------------------------------------------------------- TOTP

/// Fresh 160-bit TOTP secret, base32.
pub fn new_totp_secret() -> String {
    let mut b = [0u8; 20];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut b);
    base32_encode(&b)
}

/// HOTP (RFC 4226) value for `counter`, 6 digits, HMAC-SHA1.
pub fn hotp(secret: &[u8], counter: u64) -> u32 {
    let mut mac = <Hmac<sha1::Sha1> as Mac>::new_from_slice(secret).expect("any key length");
    mac.update(&counter.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[19] & 0x0f) as usize;
    let bin = (u32::from(h[off]) & 0x7f) << 24
        | u32::from(h[off + 1]) << 16
        | u32::from(h[off + 2]) << 8
        | u32::from(h[off + 3]);
    bin % 1_000_000
}

/// Time step for unix seconds `t`.
pub fn totp_step(t: i64) -> i64 {
    t.div_euclid(TOTP_STEP_S)
}

/// Verify a 6-digit `code` at unix time `now_s` (±1 step). Returns the matched
/// step (the caller rejects reuse of that step).
pub fn totp_verify(secret_b32: &str, code: &str, now_s: i64) -> Option<i64> {
    let code = code.trim().replace(' ', "");
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let secret = base32_decode(secret_b32)?;
    let now = totp_step(now_s);
    let mut found = None;
    // Check every candidate (no early exit) and compare in constant time.
    for step in [now - 1, now, now + 1] {
        let Ok(c) = u64::try_from(step) else { continue };
        let want = format!("{:06}", hotp(&secret, c));
        if ct_eq(&want, &code) {
            found = Some(step);
        }
    }
    found
}

/// `otpauth://` URI for authenticator apps.
pub fn otpauth_uri(secret_b32: &str, username: &str) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    format!(
        "otpauth://totp/9AIHub:{}?secret={secret_b32}&issuer=9AIHub&algorithm=SHA1&digits=6&period=30",
        enc(username)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_vectors() {
        // RFC 6238 appendix B, SHA-1 seed "12345678901234567890" (8 digits there;
        // the low 6 digits are the 6-digit codes).
        let seed = b"12345678901234567890";
        for (t, code8) in [
            (59i64, 94287082u32),
            (1111111109, 7081804),
            (1111111111, 14050471),
            (1234567890, 89005924),
            (2000000000, 69279037),
        ] {
            assert_eq!(hotp(seed, totp_step(t) as u64), code8 % 1_000_000, "t={t}");
        }
        let b32 = base32_encode(seed);
        assert_eq!(b32, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32_decode(&b32.to_lowercase()).unwrap(), seed);
        assert_eq!(totp_verify(&b32, "287082", 59), Some(1));
        assert_eq!(
            totp_verify(&b32, "287 082", 59 + 30),
            Some(1),
            "previous step ok"
        );
        assert_eq!(totp_verify(&b32, "287082", 59 + 90), None, "too old");
        assert_eq!(totp_verify(&b32, "28708", 59), None);
        assert_eq!(totp_verify(&b32, "abcdef", 59), None);
    }

    #[test]
    fn passwords() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"), "{h}");
        assert!(verify_password("correct horse battery", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not a hash"));
        assert!(!verify_password("x", dummy_hash()));
        assert!(check_password("short").is_err());
        assert!(check_password("long enough pw").is_ok());
    }

    #[test]
    fn hashing_and_uri() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(otpauth_uri("ABC", "a b").starts_with("otpauth://totp/9AIHub:a%20b?secret=ABC"));
    }
}
