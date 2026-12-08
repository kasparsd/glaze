//! Recovery key and key envelope (docs/approach/recovery.md §1).
//!
//! The envelope wraps a backup's data key(s) and catalog key with a key derived from the user's
//! recovery key, so a fresh machine holding only the recovery key (and the account sign-in) can
//! restore. A wrong recovery key fails AES-GCM authentication; it never yields wrong keys.

use crate::error::{Error, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use bzkit::crypto;
use rsa::RsaPrivateKey;
use serde::{Deserialize, Serialize};

const ENVELOPE_INFO: &[u8] = b"glaze/envelope/v1";
const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// 160 random bits, shown to the user once as `XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey([u8; 20]);

impl std::fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKey(…)") // never log the secret
    }
}

impl RecoveryKey {
    #[must_use]
    pub fn generate() -> Self {
        let mut k = [0u8; 20];
        k.copy_from_slice(&crypto::random_bytes(20));
        RecoveryKey(k)
    }

    /// The display form: 32 base32 characters in groups of 4.
    #[must_use]
    pub fn display(&self) -> String {
        let mut out = String::with_capacity(39);
        let (mut bits, mut acc) = (0u32, 0u32);
        let mut n = 0;
        for &b in &self.0 {
            acc = (acc << 8) | u32::from(b);
            bits += 8;
            while bits >= 5 {
                if n > 0 && n % 4 == 0 {
                    out.push('-');
                }
                out.push(char::from(B32[((acc >> (bits - 5)) & 31) as usize]));
                bits -= 5;
                n += 1;
            }
        }
        out
    }

    /// Parse the display form; case-insensitive, ignoring spaces and dashes.
    ///
    /// # Errors
    /// If it isn't 32 base32 characters.
    pub fn parse(s: &str) -> Result<Self> {
        let chars: Vec<u8> = s
            .bytes()
            .filter(|c| !matches!(c, b'-' | b' ' | b'\t'))
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if chars.len() != 32 {
            return Err(Error::Other(
                "a recovery key is 32 letters/digits (8 groups of 4)".into(),
            ));
        }
        let mut out = [0u8; 20];
        let (mut bits, mut acc, mut i) = (0u32, 0u32, 0usize);
        for c in chars {
            let v = B32.iter().position(|&x| x == c).ok_or_else(|| {
                Error::Other(format!(
                    "invalid character {:?} in recovery key",
                    char::from(c)
                ))
            })?;
            acc = (acc << 5) | u32::try_from(v).unwrap_or(0);
            bits += 5;
            if bits >= 8 {
                out[i] = u8::try_from((acc >> (bits - 8)) & 0xff).unwrap_or(0);
                i += 1;
                bits -= 8;
            }
        }
        Ok(RecoveryKey(out))
    }

    fn wrap_key(&self, hguid: &str) -> Result<Vec<u8>> {
        crypto::hkdf_sha256(&self.0, hguid.as_bytes(), ENVELOPE_INFO, 32).map_err(Into::into)
    }
}

/// What an envelope protects.
pub struct EnvelopeKeys {
    /// `[0]` is current; older keys keep earlier file versions restorable after a rotation.
    pub data_keys: Vec<RsaPrivateKey>,
    pub catalog_key: Vec<u8>,
    /// Catalog keys retired by a rotation, newest first. Segments published before the rotation
    /// stay sealed under one of them until the next full publication rewrites them, so recovery
    /// tries these after `catalog_key`.
    pub old_catalog_keys: Vec<Vec<u8>>,
}

impl EnvelopeKeys {
    /// Every catalog key to try when opening a segment: the current one, then retired ones.
    #[must_use]
    pub fn catalog_keys(&self) -> Vec<Vec<u8>> {
        let mut keys = vec![self.catalog_key.clone()];
        keys.extend(self.old_catalog_keys.iter().cloned());
        keys
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    v: u32,
    hguid: String,
    kdf: String,
    alg: String,
    nonce: String,
    ct: String,
}

#[derive(Serialize, Deserialize)]
struct EnvelopePlain {
    data_keys: Vec<String>,
    catalog_key: String,
    /// Added after v1 shipped; older envelopes simply lack it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    old_catalog_keys: Vec<String>,
    created: String,
}

fn aad(hguid: &str) -> Vec<u8> {
    format!("glaze/envelope/v1|{hguid}").into_bytes()
}

/// Seal `keys` for `hguid` under `rk` → the envelope's JSON bytes.
///
/// # Errors
/// On a crypto or encoding failure.
pub fn seal_envelope(rk: &RecoveryKey, hguid: &str, keys: &EnvelopeKeys) -> Result<Vec<u8>> {
    let data_keys = keys
        .data_keys
        .iter()
        .map(|k| crypto::private_key_to_der(k).map(|d| B64.encode(d)))
        .collect::<bzkit::Result<Vec<_>>>()?;
    let plain = serde_json::to_vec(&EnvelopePlain {
        data_keys,
        catalog_key: B64.encode(&keys.catalog_key),
        old_catalog_keys: keys
            .old_catalog_keys
            .iter()
            .map(|k| B64.encode(k))
            .collect(),
        created: chrono::Utc::now().to_rfc3339(),
    })?;
    let (nonce, ct) = crypto::aead_seal(&rk.wrap_key(hguid)?, &plain, &aad(hguid))?;
    Ok(serde_json::to_vec_pretty(&Envelope {
        v: 1,
        hguid: hguid.to_string(),
        kdf: "hkdf-sha256".into(),
        alg: "A256GCM".into(),
        nonce: B64.encode(nonce),
        ct: B64.encode(ct),
    })?)
}

/// Open an envelope for `hguid` with `rk`.
///
/// # Errors
/// If the envelope is malformed, for another host, or `rk` is wrong.
pub fn open_envelope(rk: &RecoveryKey, hguid: &str, bytes: &[u8]) -> Result<EnvelopeKeys> {
    let env: Envelope = serde_json::from_slice(bytes)?;
    if env.v != 1 || env.kdf != "hkdf-sha256" || env.alg != "A256GCM" {
        return Err(Error::Other("unsupported envelope version".into()));
    }
    if env.hguid != hguid {
        return Err(Error::Other("envelope belongs to another backup".into()));
    }
    let b64 = |s: &str| {
        B64.decode(s)
            .map_err(|e| Error::Other(format!("envelope: {e}")))
    };
    let plain = crypto::aead_open(
        &rk.wrap_key(hguid)?,
        &b64(&env.nonce)?,
        &b64(&env.ct)?,
        &aad(hguid),
    )
    .map_err(|_| Error::Other("wrong recovery key (or the envelope was tampered with)".into()))?;
    let p: EnvelopePlain = serde_json::from_slice(&plain)?;
    let data_keys = p
        .data_keys
        .iter()
        .map(|d| Ok(crypto::private_key_from_der(&b64(d)?)?))
        .collect::<Result<Vec<_>>>()?;
    if data_keys.is_empty() {
        return Err(Error::Other("envelope holds no data key".into()));
    }
    Ok(EnvelopeKeys {
        data_keys,
        catalog_key: b64(&p.catalog_key)?,
        old_catalog_keys: p
            .old_catalog_keys
            .iter()
            .map(|k| b64(k))
            .collect::<Result<Vec<_>>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_key_round_trips_through_its_display_form() {
        let k = RecoveryKey::generate();
        let shown = k.display();
        assert_eq!(shown.len(), 39);
        assert_eq!(shown.matches('-').count(), 7);
        assert_eq!(RecoveryKey::parse(&shown).unwrap(), k);
        assert_eq!(
            RecoveryKey::parse(&shown.to_lowercase().replace('-', " ")).unwrap(),
            k
        );
        assert!(RecoveryKey::parse("ABCD").is_err());
        assert!(RecoveryKey::parse(&"1".repeat(32)).is_err()); // '1' is not base32
        assert_eq!(format!("{k:?}"), "RecoveryKey(…)");
    }

    #[test]
    fn envelope_opens_only_with_the_right_key_and_host() {
        let data = crypto::generate_rsa_keypair(1024).unwrap().private_key;
        let keys = EnvelopeKeys {
            data_keys: vec![data.clone()],
            catalog_key: crypto::random_bytes(32),
            old_catalog_keys: vec![crypto::random_bytes(32)],
        };
        let rk = RecoveryKey::generate();
        let hguid = "0123456789abcdef01234567";
        let env = seal_envelope(&rk, hguid, &keys).unwrap();
        let back = open_envelope(&rk, hguid, &env).unwrap();
        assert_eq!(back.data_keys[0], data);
        assert_eq!(back.catalog_key, keys.catalog_key);
        assert_eq!(back.old_catalog_keys, keys.old_catalog_keys);
        assert_eq!(back.catalog_keys().len(), 2);

        let err = open_envelope(&RecoveryKey::generate(), hguid, &env)
            .err()
            .unwrap();
        assert!(err.to_string().contains("wrong recovery key"), "{err}");
        assert!(open_envelope(&rk, "ffffffffffffffffffffffff", &env).is_err());
    }
}
