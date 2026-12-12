//! Shared AES-128-CBC and RSA key utilities. Self-hosted backups wrap each file encryption
//! key using RSA-OAEP(SHA-1). The Backblaze envelope is in [`crate::native`].
//!
//! Port of `packages/BackblazeKit/Sources/BackblazeKit/Crypto/Crypto.swift`, swapping
//! CommonCrypto/Security for the pure-Rust RustCrypto crates — so it is identical on
//! Windows, macOS and Linux with no system crypto dependency.

use crate::error::{BzError, Result};
use aes::Aes128;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rand::RngCore;
use rsa::pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey, LineEnding};
use rsa::{Oaep, RsaPrivateKey, RsaPublicKey};
use std::path::Path;

type Enc = cbc::Encryptor<Aes128>;
type Dec = cbc::Decryptor<Aes128>;

// ---- SHA-1 ----
pub use crate::livewire::{sha1, sha1_hex};

// ---- AES-128-CBC (PKCS7) — matches node `aes-128-cbc` ----

/// Encrypt with a 16-byte FEK + 16-byte IV (PKCS7-padded).
pub fn aes_encrypt(plaintext: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    if key.len() != 16 {
        return Err(BzError::Crypto("FEK must be 16 bytes (AES-128)".into()));
    }
    if iv.len() != 16 {
        return Err(BzError::Crypto("IV must be 16 bytes".into()));
    }
    let enc = Enc::new_from_slices(key, iv).map_err(|e| BzError::Crypto(e.to_string()))?;
    Ok(enc.encrypt_padded_vec_mut::<Pkcs7>(plaintext))
}

pub fn aes_decrypt(ciphertext: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    if key.len() != 16 {
        return Err(BzError::Crypto("FEK must be 16 bytes (AES-128)".into()));
    }
    if iv.len() != 16 {
        return Err(BzError::Crypto("IV must be 16 bytes".into()));
    }
    let dec = Dec::new_from_slices(key, iv).map_err(|e| BzError::Crypto(e.to_string()))?;
    dec.decrypt_padded_vec_mut::<Pkcs7>(ciphertext)
        .map_err(|e| BzError::Crypto(format!("CBC unpad failed: {e}")))
}

/// Cryptographically secure random bytes (OS RNG).
pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut d = vec![0u8; n];
    rand::rngs::OsRng.fill_bytes(&mut d);
    d
}

/// Generate a fresh AES-128 key with the OS RNG.
pub fn random_aes128_key() -> [u8; 16] {
    let mut key = [0; 16];
    rand::rngs::OsRng.fill_bytes(&mut key);
    key
}

// ---- RSA-2048 keypair + OAEP(SHA-1) sealing — matches node RSA_PKCS1_OAEP_PADDING, oaepHash sha1 ----

pub struct KeyPair {
    pub private_key: RsaPrivateKey,
    pub public_key: RsaPublicKey,
}

pub fn generate_rsa_keypair(bits: usize) -> Result<KeyPair> {
    let mut rng = rand::rngs::OsRng;
    let private_key = RsaPrivateKey::new(&mut rng, bits)
        .map_err(|e| BzError::Crypto(format!("RSA keygen failed: {e}")))?;
    let public_key = RsaPublicKey::from(&private_key);
    Ok(KeyPair {
        private_key,
        public_key,
    })
}

/// Seal (encrypt) the 16-byte FEK to the public key → 256 bytes for RSA-2048.
pub fn seal_fek(fek: &[u8], pub_key: &RsaPublicKey) -> Result<Vec<u8>> {
    let mut rng = rand::rngs::OsRng;
    pub_key
        .encrypt(&mut rng, Oaep::new::<sha1::Sha1>(), fek)
        .map_err(|e| BzError::Crypto(format!("sealFEK failed: {e}")))
}

/// Unseal the FEK with the private key (used on restore).
pub fn unseal_fek(sealed: &[u8], priv_key: &RsaPrivateKey) -> Result<Vec<u8>> {
    priv_key
        .decrypt(Oaep::new::<sha1::Sha1>(), sealed)
        .map_err(|e| BzError::Crypto(format!("unsealFEK failed: {e}")))
}

/// Export the private key as traditional PKCS#1 PEM ("BEGIN RSA PRIVATE KEY") — the exact
/// form the real client escrows inline in `at_install_time_add_host` (capture-log §2).
pub fn export_private_key_pkcs1_pem(priv_key: &RsaPrivateKey) -> Result<String> {
    priv_key
        .to_pkcs1_pem(LineEnding::LF)
        .map(|z| z.to_string())
        .map_err(|e| BzError::Crypto(format!("export privkey failed: {e}")))
}

/// Export a public key as SPKI PEM ("BEGIN PUBLIC KEY", LF line endings): the form the official
/// client sends as the `bzpostp` file of `sync_host_info` (CONFIRMED, 10.0.4.1081 capture).
pub fn export_public_key_spki_pem(pub_key: &RsaPublicKey) -> Result<String> {
    use rsa::pkcs8::EncodePublicKey;
    pub_key
        .to_public_key_pem(LineEnding::LF)
        .map_err(|e| BzError::Crypto(format!("export pubkey failed: {e}")))
}

/// Write a secret file (key material, session tokens). On Unix it is created with mode 0600, so
/// it is never readable by others — not even briefly; on Windows it inherits the user profile's
/// ACL (owner-only under `%USERPROFILE%`). Written to a temp file and renamed into place.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    // A name of its own: two processes (the daemon and a `backup`, two passes at once) write
    // `profile.json` at the same time, and a shared temp name made one rename fail with ENOENT.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    let written = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Persist the private key locally as PKCS#1 DER (owner-only; see [`write_private_file`]).
pub fn save_private_key(priv_key: &RsaPrivateKey, path: &Path) -> Result<()> {
    let der = priv_key
        .to_pkcs1_der()
        .map_err(|e| BzError::Crypto(format!("export privkey failed: {e}")))?;
    write_private_file(path, der.as_bytes())
}

/// Load a PKCS#1 DER private key from disk.
pub fn load_private_key(path: &Path) -> Result<RsaPrivateKey> {
    let der = std::fs::read(path)?;
    RsaPrivateKey::from_pkcs1_der(&der)
        .map_err(|e| BzError::Crypto(format!("load privkey failed: {e}")))
}

// ---- glaze key wrapping: HKDF-SHA256 + AES-256-GCM (docs/approach/recovery.md) ----

/// HKDF-SHA256 (RFC 5869) → `len` bytes.
pub fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut out = vec![0u8; len];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(salt), ikm)
        .expand(info, &mut out)
        .map_err(|e| BzError::Crypto(format!("hkdf: {e}")))?;
    Ok(out)
}

/// AES-256-GCM seal with a fresh random 12-byte nonce. Returns `(nonce, ciphertext‖tag)`.
pub fn aead_seal(key: &[u8], plaintext: &[u8], aad: &[u8]) -> Result<([u8; 12], Vec<u8>)> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key)
        .map_err(|_| BzError::Crypto("AES-256-GCM key must be 32 bytes".into()))?;
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&random_bytes(12));
    let ct = cipher
        .encrypt(
            aes_gcm::Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| BzError::Crypto("AES-256-GCM seal failed".into()))?;
    Ok((nonce, ct))
}

/// AES-256-GCM open. A wrong key, nonce, AAD or any tampering fails authentication.
pub fn aead_open(key: &[u8], nonce: &[u8], ciphertext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    if nonce.len() != 12 {
        return Err(BzError::Crypto("AES-256-GCM nonce must be 12 bytes".into()));
    }
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key)
        .map_err(|_| BzError::Crypto("AES-256-GCM key must be 32 bytes".into()))?;
    cipher
        .decrypt(
            aes_gcm::Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| BzError::Crypto("authentication failed (wrong key or tampered data)".into()))
}

/// PKCS#1 DER of a private key (the local on-disk format), for wrapping in an envelope.
pub fn private_key_to_der(priv_key: &RsaPrivateKey) -> Result<Vec<u8>> {
    Ok(priv_key
        .to_pkcs1_der()
        .map_err(|e| BzError::Crypto(format!("export privkey failed: {e}")))?
        .as_bytes()
        .to_vec())
}

/// Parse a PKCS#1 DER private key.
pub fn private_key_from_der(der: &[u8]) -> Result<RsaPrivateKey> {
    RsaPrivateKey::from_pkcs1_der(der)
        .map_err(|e| BzError::Crypto(format!("load privkey failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resilience: two writers of one file (the daemon and a `backup`) must both succeed, and leave
    /// one of the two contents whole, with no temp file behind.
    #[test]
    fn concurrent_writers_of_one_private_file_never_fail_each_other() {
        let dir = std::env::temp_dir().join(format!("glaze-wpf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profile.json");
        let handles: Vec<_> = (0..8u8)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        write_private_file(&path, &[b'a' + t; 4096]).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let got = std::fs::read(&path).unwrap();
        assert_eq!(got.len(), 4096);
        assert!(got.iter().all(|b| *b == got[0]));
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no temp file is left"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn aead_round_trip_and_tamper() {
        let key = hkdf_sha256(b"ikm", b"salt", b"info", 32).unwrap();
        let (nonce, ct) = aead_seal(&key, b"secret", b"aad").unwrap();
        assert_eq!(aead_open(&key, &nonce, &ct, b"aad").unwrap(), b"secret");
        assert!(aead_open(&key, &nonce, &ct, b"other").is_err());
        let mut bad = ct.clone();
        bad[0] ^= 1;
        assert!(aead_open(&key, &nonce, &bad, b"aad").is_err());
        let wrong = hkdf_sha256(b"ikm2", b"salt", b"info", 32).unwrap();
        assert!(aead_open(&wrong, &nonce, &ct, b"aad").is_err());
    }

    #[test]
    fn hkdf_rfc5869_case_1() {
        let ikm = [0x0bu8; 22];
        let salt: Vec<u8> = (0x00..=0x0c).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        let okm = hkdf_sha256(&ikm, &salt, &info, 42).unwrap();
        assert_eq!(
            hex::encode(okm),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
    }

    #[test]
    fn aes_cbc_round_trip() {
        let key = random_bytes(16);
        let iv = random_bytes(16);
        let pt = b"the quick brown fox jumps over the lazy dog".to_vec();
        let ct = aes_encrypt(&pt, &key, &iv).unwrap();
        assert_eq!(ct.len() % 16, 0);
        assert_ne!(ct, pt);
        assert_eq!(aes_decrypt(&ct, &key, &iv).unwrap(), pt);
    }

    #[test]
    fn aes_rejects_bad_key_len() {
        assert!(aes_encrypt(b"x", &[0u8; 8], &[0u8; 16]).is_err());
        assert!(aes_encrypt(b"x", &[0u8; 16], &[0u8; 8]).is_err());
    }

    #[test]
    fn rsa_oaep_sha1_seal_round_trip() {
        let kp = generate_rsa_keypair(2048).unwrap();
        let fek = random_bytes(16);
        let sealed = seal_fek(&fek, &kp.public_key).unwrap();
        assert_eq!(sealed.len(), 256); // RSA-2048
        assert_eq!(unseal_fek(&sealed, &kp.private_key).unwrap(), fek);
    }

    #[test]
    fn private_key_file_round_trip_and_permissions() {
        let d = std::env::temp_dir().join(format!("bzkit-key-{}", hex::encode(random_bytes(6))));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("pek_private.der");
        let kp = generate_rsa_keypair(2048).unwrap();
        save_private_key(&kp.private_key, &p).unwrap();
        assert_eq!(load_private_key(&p).unwrap(), kp.private_key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn pkcs1_pem_shape() {
        let kp = generate_rsa_keypair(2048).unwrap();
        let pem = export_private_key_pkcs1_pem(&kp.private_key).unwrap();
        assert!(pem.starts_with("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(pem.trim_end().ends_with("-----END RSA PRIVATE KEY-----"));
    }
}
