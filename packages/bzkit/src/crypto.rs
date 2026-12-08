//! The three primitives Backblaze uses for its end-to-end backup encryption:
//!   • per-file AES-128-CBC with a random File Encryption Key (FEK)
//!   • the FEK RSA-2048-sealed to the account's public key (PEK), OAEP(SHA-1)
//!   • SHA-1 integrity over the bzff object
//!
//! Port of `packages/BackblazeKit/Sources/BackblazeKit/Crypto/Crypto.swift`, swapping
//! CommonCrypto/Security for the pure-Rust RustCrypto crates — so it is identical on
//! Windows, macOS and Linux with no system crypto dependency.

use crate::error::{BzError, Result};
use aes::Aes128;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rsa::pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey, EncodeRsaPublicKey, LineEnding};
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
    use rand::RngCore;
    let mut d = vec![0u8; n];
    rand::rngs::OsRng.fill_bytes(&mut d);
    d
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

/// Export a public key as PKCS#1 PEM ("BEGIN RSA PUBLIC KEY") — for the emulator's `/api/set_pek`.
pub fn export_public_key_pkcs1_pem(pub_key: &RsaPublicKey) -> Result<String> {
    pub_key
        .to_pkcs1_pem(LineEnding::LF)
        .map_err(|e| BzError::Crypto(format!("export pubkey failed: {e}")))
}

/// Write a secret file (key material, session tokens). On Unix it is created with mode 0600, so
/// it is never readable by others — not even briefly; on Windows it inherits the user profile's
/// ACL (owner-only under `%USERPROFILE%`). Written to a temp file and renamed into place.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
