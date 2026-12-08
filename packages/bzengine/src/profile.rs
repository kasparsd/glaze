//! Backup profiles ("prefixes") and the flows that act on one: register, recovery setup,
//! recover, restore.
//!
//! This is the client API every front end shares: the CLI, a future daemon or GUI, and the
//! generated Swift bindings (docs/approach/one-engine.md). It does no terminal I/O. Prompts come
//! in as closures, and results are typed values for the caller to render.
//!
//! On disk, a [`Store`] (the `--data` directory) holds `prefixes/<name>/`. Each is one
//! [`Profile`]: an isolated backup with its own identity, keys, index and `prefix.json`.

use crate::backup::{publish_catalog, CatalogOptions};
use crate::catalog::{self, DriveInfo};
use crate::excludes::Excludes;
use crate::index::Index;
use crate::recovery::{self, EnvelopeKeys, RecoveryKey};
use crate::upload;
use crate::{Error, Result};
use bzkit::crypto;
use bzkit::live_client::{LiveClient, LiveEndpoints, LiveIdentity};
use bzkit::livewire;
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn err(msg: impl Into<String>) -> Error {
    Error::Other(msg.into())
}

/// `production` or `production:NNN`: the Backblaze destination.
#[must_use]
pub fn is_production(server: &str) -> bool {
    server == "production" || server.starts_with("production:")
}

/// A profile name is one path segment of a conservative character set.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The canonical form of `path` for recording and indexing: symlinks resolved
/// (`/var` → `/private/var` on macOS), so the initial scan and an FSEvents-driven watch agree.
/// A path that no longer exists keeps its file name under its nearest existing ancestor,
/// canonicalized, so a deleted file under a symlinked directory still matches its index row.
///
/// # Errors
/// If the current directory can't be read (for a relative path).
pub fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    if let Ok(c) = std::fs::canonicalize(path) {
        return Ok(c);
    }
    let abs = std::path::absolute(path)?;
    let mut tail = Vec::new();
    let mut cur = abs.as_path();
    while let (Some(parent), Some(name)) = (cur.parent(), cur.file_name()) {
        tail.push(name);
        if let Ok(mut c) = std::fs::canonicalize(parent) {
            c.extend(tail.iter().rev());
            return Ok(c);
        }
        cur = parent;
    }
    Ok(abs)
}

/// This machine's name, as registered with the server by default.
#[must_use]
pub fn default_host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "bzclient".into())
}

// ============================================================================
// store and profile
// ============================================================================

/// The state directory: `prefixes/<name>/`, one per backup.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Open (creating) the state directory.
    ///
    /// # Errors
    /// If it can't be created.
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        Ok(Store {
            root: root.to_path_buf(),
        })
    }

    /// A store over `root` without touching the disk: for read-only commands (`verify`,
    /// `status --all`) that must not create anything.
    #[must_use]
    pub fn at(root: &Path) -> Self {
        Store {
            root: root.to_path_buf(),
        }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn prefixes_dir(&self) -> PathBuf {
        self.root.join("prefixes")
    }

    /// The directory a profile lives in (whether or not it exists yet).
    #[must_use]
    pub fn profile_dir(&self, name: &str) -> PathBuf {
        self.prefixes_dir().join(name)
    }

    /// Profile names, sorted.
    ///
    /// # Errors
    /// If the directory can't be read.
    pub fn names(&self) -> Result<Vec<String>> {
        let dir = self.prefixes_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if let Some(n) = entry.file_name().to_str().filter(|n| valid_name(n)) {
                    names.push(n.to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    /// Open a profile, creating it on first use (so a name is all a new backup needs).
    ///
    /// # Errors
    /// For an invalid name, or if it can't be created.
    pub fn profile(&self, name: &str) -> Result<Profile> {
        if !valid_name(name) {
            return Err(err(format!("invalid prefix name {name:?}")));
        }
        let root = self.profile_dir(name);
        std::fs::create_dir_all(root.join("keys"))?;
        let p = Profile {
            name: name.to_string(),
            root,
            data_root: self.root.clone(),
        };
        if !p.meta_path().exists() {
            p.save_meta(&ProfileMeta {
                name: name.to_string(),
                created: chrono::Utc::now().to_rfc3339(),
                ..Default::default()
            })?;
        }
        Ok(p)
    }

    /// Move a pre-prefix flat layout (`<data>/{live-identity.json,index.sqlite,keys/}`) into
    /// `prefixes/default/`, once. Returns whether anything was moved.
    ///
    /// # Errors
    /// If a move fails.
    pub fn migrate_flat_layout(&self) -> Result<bool> {
        let prefixes = self.prefixes_dir();
        if prefixes.exists() {
            return Ok(false);
        }
        let keys = self.root.join("keys");
        let flat_files = [
            "live-identity.json",
            "index.sqlite",
            "index.sqlite-wal",
            "index.sqlite-shm",
            "prefix.json",
        ];
        let has_flat = keys.exists() || flat_files.iter().any(|f| self.root.join(f).exists());
        if !has_flat {
            return Ok(false);
        }
        let dst = prefixes.join("default");
        std::fs::create_dir_all(&dst)?;
        for f in flat_files {
            let src = self.root.join(f);
            if src.exists() {
                std::fs::rename(&src, dst.join(f))?;
            }
        }
        if keys.exists() {
            std::fs::rename(&keys, dst.join("keys"))?;
        }
        Ok(true)
    }
}

/// Per-profile metadata (`prefix.json`).
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ProfileMeta {
    pub name: String,
    pub created: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub excludes: Vec<String>,
    /// The destination this profile signed in to (`production` or a server URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

/// One backup: identity, keys, index and metadata under `prefixes/<name>/`.
#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub root: PathBuf,
    data_root: PathBuf,
}

/// Recovery state, as `status` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    Unregistered,
    /// Backblaze destination: no recovery API.
    Unsupported,
    Ready,
    /// Registered before recovery existed: the data key is escrowed with the server.
    NotSetUp,
}

impl Profile {
    #[must_use]
    pub fn identity_path(&self) -> PathBuf {
        self.root.join("live-identity.json")
    }
    #[must_use]
    pub fn key_path(&self) -> PathBuf {
        self.root.join("keys").join("pek_private.der")
    }
    fn catalog_key_path(&self) -> PathBuf {
        self.root.join("keys").join("catalog.key")
    }
    fn old_keys_dir(&self) -> PathBuf {
        self.root.join("keys").join("old")
    }
    #[must_use]
    pub fn meta_path(&self) -> PathBuf {
        self.root.join("prefix.json")
    }
    #[must_use]
    pub fn index_path(&self) -> PathBuf {
        self.root.join("index.sqlite")
    }

    #[must_use]
    pub fn is_registered(&self) -> bool {
        self.identity_path().exists()
    }

    /// # Errors
    /// If the profile isn't registered or its identity can't be read.
    pub fn identity(&self) -> Result<LiveIdentity> {
        let bytes = std::fs::read(self.identity_path())
            .map_err(|_| err("not registered — run `bzclient signin --email …` first"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// `prefix.json`; a missing or unreadable file reads as fresh metadata.
    #[must_use]
    pub fn meta(&self) -> ProfileMeta {
        read_meta(&self.root, &self.name)
    }

    /// # Errors
    /// If the file can't be written.
    pub fn save_meta(&self, meta: &ProfileMeta) -> Result<()> {
        std::fs::write(self.meta_path(), serde_json::to_vec_pretty(meta)?)?;
        Ok(())
    }

    /// # Errors
    /// If the index can't be opened.
    pub fn index(&self) -> Result<Index> {
        Index::open(&self.index_path())
    }

    /// Hold this profile's backup lock (released when the file is dropped). Serializes passes,
    /// sign-in and recovery for one profile across processes.
    ///
    /// # Errors
    /// If the lock file can't be opened or locked.
    pub fn lock(&self) -> Result<std::fs::File> {
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join("backup.lock"))?;
        fs2::FileExt::lock_exclusive(&lock)?;
        Ok(lock)
    }

    /// Whether this profile uploads to Backblaze rather than a glaze server.
    #[must_use]
    pub fn targets_backblaze(&self) -> bool {
        self.identity().map_or_else(
            |_| self.meta().server.as_deref().is_some_and(is_production),
            |id| id.endpoints.cluster_hosts,
        )
    }

    /// Exclude rules for `globs`, plus the defaults and the client's own state directory.
    ///
    /// # Errors
    /// For an invalid glob.
    pub fn excludes(&self, globs: &[String]) -> Result<Excludes> {
        Excludes::with_defaults(globs, &[self.data_root.as_path()])
    }

    /// The current data key, then keys retired by rotations (newest first): restore tries each.
    ///
    /// # Errors
    /// If a key can't be read.
    pub fn data_keys(&self) -> Result<Vec<RsaPrivateKey>> {
        let mut keys = vec![crypto::load_private_key(&self.key_path())?];
        if let Ok(rd) = std::fs::read_dir(self.old_keys_dir()) {
            let mut old: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            old.sort();
            for p in old.iter().rev() {
                keys.push(crypto::load_private_key(p)?);
            }
        }
        Ok(keys)
    }

    /// # Errors
    /// If the data key can't be read.
    pub fn public_key(&self) -> Result<RsaPublicKey> {
        Ok(RsaPublicKey::from(&crypto::load_private_key(
            &self.key_path(),
        )?))
    }

    /// The catalog key, when this backup's recovery is set up.
    #[must_use]
    pub fn catalog_key(&self) -> Option<Vec<u8>> {
        std::fs::read(self.catalog_key_path())
            .ok()
            .filter(|k| k.len() == 32)
    }

    #[must_use]
    pub fn recovery_state(&self) -> RecoveryState {
        if !self.is_registered() {
            RecoveryState::Unregistered
        } else if self.targets_backblaze() {
            RecoveryState::Unsupported
        } else if self.catalog_key().is_some() {
            RecoveryState::Ready
        } else {
            RecoveryState::NotSetUp
        }
    }

    /// Write the keys an envelope holds: current data key, retired ones, catalog key.
    fn save_keys(&self, keys: &EnvelopeKeys) -> Result<()> {
        let (current, old) = keys
            .data_keys
            .split_first()
            .ok_or_else(|| err("no data key"))?;
        let old_dir = self.old_keys_dir();
        if old_dir.exists() {
            std::fs::remove_dir_all(&old_dir)?;
        }
        if !old.is_empty() {
            std::fs::create_dir_all(&old_dir)?;
        }
        // Newest retired key gets the highest number (see `data_keys`).
        for (i, k) in old.iter().rev().enumerate() {
            crypto::save_private_key(k, &old_dir.join(format!("{i:04}.der")))?;
        }
        crypto::save_private_key(current, &self.key_path())?;
        crypto::write_private_file(&self.catalog_key_path(), &keys.catalog_key)?;
        Ok(())
    }

    fn save_identity(&self, id: &LiveIdentity, server: &str) -> Result<()> {
        crypto::write_private_file(&self.identity_path(), &serde_json::to_vec_pretty(id)?)?;
        let mut meta = self.meta();
        meta.server = Some(server.to_string());
        self.save_meta(&meta)
    }
}

/// Read `prefix.json` from a profile directory without opening (or creating) the profile.
#[must_use]
pub fn read_meta(dir: &Path, name: &str) -> ProfileMeta {
    std::fs::read(dir.join("prefix.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| ProfileMeta {
            name: name.to_string(),
            ..Default::default()
        })
}

// ============================================================================
// flows
// ============================================================================

/// Generate a recovery key, upload the envelope for `keys`, then save the keys locally (only once
/// the server holds the envelope, so local state never claims a recovery the server lacks).
async fn setup_envelope(
    p: &Profile,
    live: &LiveClient,
    keys: &EnvelopeKeys,
) -> Result<RecoveryKey> {
    let id = live
        .identity
        .as_ref()
        .ok_or_else(|| err("not registered"))?;
    let rk = RecoveryKey::generate();
    let envelope = recovery::seal_envelope(&rk, &id.hguid, keys)?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    live.put_blob(&hs, "envelope", envelope).await?;
    p.save_keys(keys)?;
    Ok(rk)
}

/// How recovery ended up after [`register`].
#[derive(Debug)]
pub enum RecoveryOutcome {
    /// Show this key to the user once.
    Ready(RecoveryKey),
    /// Backblaze destination: no recovery API.
    Unsupported,
    /// The envelope couldn't be stored (e.g. the server lacks the glaze extension).
    Failed(String),
}

#[derive(Debug)]
pub struct Registration {
    pub identity: LiveIdentity,
    pub recovery: RecoveryOutcome,
}

/// Sign in to `server` and register this machine as a new backup in `p`.
///
/// The protocol escrows an RSA private key with the server at registration. On a glaze server
/// that escrow key unlocks nothing: file keys are sealed to a separate data key, which the
/// server only ever sees wrapped by the recovery key (docs/approach/recovery.md). On Backblaze
/// the registered key is the data key.
///
/// `answer` is called for each sign-in challenge (`password`, `totp`, `sms`, …).
///
/// # Errors
/// On a sign-in, registration or local write failure.
pub async fn register(
    p: &Profile,
    server: &str,
    email: &str,
    host: &str,
    answer: impl FnMut(&str) -> bzkit::Result<String>,
) -> Result<Registration> {
    register_retrying(p, server, email, host, 1, answer, |_, _| {}).await
}

/// [`register`], re-asking a challenge whose answer the server rejects, up to `attempts`
/// times per challenge. `on_rejected(challenge, message)` runs before each re-ask.
///
/// # Errors
/// On a sign-in (after the last attempt), registration or local write failure.
pub async fn register_retrying(
    p: &Profile,
    server: &str,
    email: &str,
    host: &str,
    attempts: usize,
    answer: impl FnMut(&str) -> bzkit::Result<String>,
    mut on_rejected: impl FnMut(&str, &str),
) -> Result<Registration> {
    let endpoints = LiveEndpoints::from_destination(server)?;
    // Client-generated identity: 24-hex hguid and 12-hex machine id.
    let hguid = livewire::generate_hguid();
    let machine_id12 = hex::encode(crypto::random_bytes(6));
    let production = is_production(server);
    let escrow = crypto::generate_rsa_keypair(2048)?.private_key;
    let pem = crypto::export_private_key_pkcs1_pem(&escrow)?;
    let data_key = if production {
        escrow
    } else {
        crypto::generate_rsa_keypair(2048)?.private_key
    };

    let mut live = LiveClient::new(endpoints, None)?;
    let session = live
        .sign_in_retrying(email, host, attempts, answer, |c, e| {
            on_rejected(c, e.to_string().trim_start_matches("api error: "));
        })
        .await?;
    let identity = live
        .register_host(&session, &pem, &hguid, &machine_id12)
        .await?;

    crypto::save_private_key(&data_key, &p.key_path())?;
    p.save_identity(&identity, server)?;
    let recovery = if production {
        RecoveryOutcome::Unsupported
    } else {
        let keys = EnvelopeKeys {
            data_keys: vec![data_key],
            catalog_key: crypto::random_bytes(32),
        };
        match setup_envelope(p, &live, &keys).await {
            Ok(rk) => RecoveryOutcome::Ready(rk),
            Err(e) => RecoveryOutcome::Failed(e.to_string()),
        }
    };
    Ok(Registration { identity, recovery })
}

#[derive(Debug)]
pub struct RecoverySetup {
    pub recovery_key: RecoveryKey,
    /// Earlier data keys kept so older versions stay restorable.
    pub retired_keys: usize,
    /// Files in the published catalog.
    pub catalog_files: usize,
}

/// Set up or rotate recovery: new recovery key and new data key. Retired data keys stay in the
/// envelope so earlier versions remain restorable. A backup registered before recovery existed
/// escrowed its data key with the server; after this, new versions are sealed to a key the
/// server never sees. Publishes the catalog so the backup is recoverable at once.
///
/// # Errors
/// For a Backblaze destination, or on a network or local failure.
pub async fn setup_recovery(p: &Profile) -> Result<RecoverySetup> {
    let id = p.identity()?;
    if id.endpoints.cluster_hosts {
        return Err(err("recovery setup requires a self-hosted glaze server"));
    }
    let mut data_keys = vec![crypto::generate_rsa_keypair(2048)?.private_key];
    data_keys.extend(p.data_keys()?);
    let keys = EnvelopeKeys {
        data_keys,
        catalog_key: p.catalog_key().unwrap_or_else(|| crypto::random_bytes(32)),
    };
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let ix = p.index()?;
    ix.request_catalog_publication()?;
    let recovery_key = setup_envelope(p, &live, &keys).await?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    let catalog_files = publish_catalog(
        &ix,
        &live,
        &hs,
        CatalogOptions {
            key: &keys.catalog_key,
            name: &p.name,
            min_interval: std::time::Duration::ZERO,
        },
    )
    .await?;
    Ok(RecoverySetup {
        recovery_key,
        retired_keys: keys.data_keys.len() - 1,
        catalog_files,
    })
}

/// One backup on the account, as `recover` lists it.
#[derive(Clone, Debug)]
pub struct RemoteBackup {
    pub hguid: String,
    /// The profile name it was backed up from (from its `meta` blob), if known.
    pub name: String,
    pub last_sync: Option<String>,
    pub recoverable: bool,
}

#[derive(Debug)]
pub struct RecoveredDrive {
    pub drive: DriveInfo,
    pub files: usize,
}

#[derive(Debug)]
pub enum RecoverOutcome {
    Recovered {
        hguid: String,
        files: usize,
        drives: Vec<RecoveredDrive>,
    },
    /// No single backup matched: the caller should list `backups` and ask again.
    Choose {
        backups: Vec<RemoteBackup>,
        several_match: bool,
    },
}

/// Rebuild a backup's local state in `p` from the server (a lost or new machine): sign in,
/// choose the backup (`backup` matches its name or hguid; omitted, the only recoverable one),
/// open its envelope with the recovery key, and import every drive's catalog.
///
/// `recovery_key` is called only once the envelope is in hand, so a prompt comes after sign-in.
///
/// # Errors
/// If `p` already holds a backup, for a Backblaze destination, for a wrong recovery key, or on a
/// network or local failure. A failed recovery writes no identity.
pub async fn recover(
    p: &Profile,
    server: &str,
    email: &str,
    host: &str,
    backup: Option<&str>,
    answer: impl FnMut(&str) -> bzkit::Result<String>,
    recovery_key: impl FnOnce() -> std::io::Result<String>,
) -> Result<RecoverOutcome> {
    if p.is_registered() {
        return Err(err(format!(
            "prefix {:?} already holds a backup — recover into a new one with --prefix <name>",
            p.name
        )));
    }
    if is_production(server) {
        return Err(err("recovery requires a self-hosted glaze server"));
    }
    let endpoints = LiveEndpoints::from_destination(server)?;
    let mut live = LiveClient::new(endpoints.clone(), None)?;
    let session = live.sign_in(email, host, answer).await?;
    let hosts = live.list_hosts(&session).await?;
    let backups: Vec<RemoteBackup> = hosts
        .iter()
        .map(|h| RemoteBackup {
            hguid: h["hguid"].as_str().unwrap_or_default().to_string(),
            name: h["meta"]["name"].as_str().unwrap_or_default().to_string(),
            last_sync: h["lastSync"].as_str().map(str::to_string),
            recoverable: h["hasEnvelope"].as_bool() == Some(true),
        })
        .collect();
    #[allow(clippy::unnecessary_map_or)]
    let chosen: Vec<(&RemoteBackup, &serde_json::Value)> = backups
        .iter()
        .zip(&hosts)
        .filter(|(b, _)| b.recoverable)
        .filter(|(b, _)| backup.map_or(true, |want| b.hguid == want || b.name == want))
        .collect();
    let [(chosen, host_rec)] = chosen.as_slice() else {
        let several_match = chosen.len() > 1;
        return Ok(RecoverOutcome::Choose {
            backups,
            several_match,
        });
    };
    let profile = session
        .account_profile
        .clone()
        .ok_or_else(|| err("no account profile"))?;
    let id = LiveIdentity {
        account_id: profile.account_id,
        cluster_num: profile.cluster_num,
        hguid: chosen.hguid.clone(),
        nqhost: host_rec["nqhost"].as_str().unwrap_or_default().into(),
        auth_token: session.auth_token.clone(),
        client_token: session.client_token.clone(),
        license: None,
        endpoints,
    };
    live.identity = Some(id.clone());
    let hguid = id.hguid.clone();

    let hs = live.sync_host_info("1234", "none", false).await?;
    let envelope = live
        .get_blob(&hs, "envelope")
        .await?
        .ok_or_else(|| err("this backup has no recovery envelope"))?;
    let rk = RecoveryKey::parse(&recovery_key()?)?;
    let keys = recovery::open_envelope(&rk, &hguid, &envelope)?;

    // Rebuild the index from every drive's catalog segment.
    let ix = p.index()?;
    let mut files = 0;
    let mut drives = Vec::new();
    for name in live.list_blobs(&hs).await? {
        let Some(drive_id) = name.strip_prefix("catalog/") else {
            continue;
        };
        let blob = live
            .get_blob(&hs, &name)
            .await?
            .ok_or_else(|| err(format!("{name} vanished")))?;
        let seg = catalog::open(&keys.catalog_key, &hguid, drive_id, &blob)?;
        let n = catalog::import(&ix, &seg)?;
        files += n;
        drives.push(RecoveredDrive {
            drive: seg.drive.clone(),
            files: n,
        });
    }

    p.save_keys(&keys)?;
    p.save_identity(&id, server)?;
    Ok(RecoverOutcome::Recovered {
        hguid,
        files,
        drives,
    })
}

/// Restore `path`'s last uploaded version from a glaze server into `to` (which must not exist).
/// Every chunk's SHA-1 and JAMCRC and the whole file's SHA-1 are verified before the output is
/// moved into place. Returns the bytes written.
///
/// Blocking: runs the network calls on `rt`, so call it from outside an async context.
///
/// # Errors
/// For a Backblaze destination, an unknown path, a verification failure, or a network or local
/// failure. A failed restore leaves nothing at `to`.
pub fn restore(p: &Profile, rt: &tokio::runtime::Handle, path: &Path, to: &Path) -> Result<u64> {
    if p.targets_backblaze() {
        return Err(err("restore is unsupported for Backblaze destinations. Use a self-hosted glaze server with this command."));
    }
    if to.exists() {
        return Err(err(format!("{}: already exists", to.display())));
    }
    let key = canonical_path(path)?;
    let key = key.to_str().ok_or_else(|| err("non-UTF-8 path"))?;
    let ix = p.index()?;
    let keys = p.data_keys()?;
    let live = LiveClient::new(LiveEndpoints::default(), Some(p.identity()?))?;
    let hs = rt.block_on(live.sync_host_info("1234", "none", false))?;

    let tmp = to.with_extension("bzclient-partial");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let r = upload::restore_file(
        &ix,
        key,
        &keys,
        |c| {
            rt.block_on(live.fetch_chunk(&hs, c.file_id))
                .map_err(|e| err(e.to_string()))
        },
        &mut out,
    )
    .and_then(|n| {
        use std::io::Write;
        out.flush()?;
        Ok(n)
    });
    drop(out);
    match r {
        Ok(n) => {
            std::fs::rename(&tmp, to)?;
            Ok(n)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn canonical_path_resolves_symlinks_even_for_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(dir.path()).unwrap().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        std::fs::write(real.join("f"), b"x").unwrap();
        assert_eq!(canonical_path(&link.join("f")).unwrap(), real.join("f"));
        // Gone file, and a gone subdirectory, under the symlinked directory.
        assert_eq!(
            canonical_path(&link.join("gone")).unwrap(),
            real.join("gone")
        );
        assert_eq!(
            canonical_path(&link.join("old/dir/gone")).unwrap(),
            real.join("old/dir/gone")
        );
    }

    #[test]
    fn profiles_are_created_on_first_use_and_listed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.names().unwrap().is_empty());
        let p = store.profile("photos").unwrap();
        assert!(p.meta_path().exists());
        assert_eq!(p.meta().name, "photos");
        assert_eq!(p.recovery_state(), RecoveryState::Unregistered);
        store.profile("default").unwrap();
        assert_eq!(store.names().unwrap(), ["default", "photos"]);
        assert!(store.profile("../x").is_err());
        assert!(store.profile("").is_err());
    }

    #[test]
    fn flat_layout_migrates_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("keys")).unwrap();
        std::fs::write(dir.path().join("live-identity.json"), b"{}").unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.migrate_flat_layout().unwrap());
        assert!(store
            .profile_dir("default")
            .join("live-identity.json")
            .exists());
        assert!(!store.migrate_flat_layout().unwrap());
    }

    #[test]
    fn production_destinations() {
        assert!(is_production("production"));
        assert!(is_production("production:002"));
        assert!(!is_production("https://backup.example.com"));
    }
}
