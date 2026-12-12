//! Backup profiles ("profiles") and the flows that act on one: register, recovery setup,
//! recover, restore.
//!
//! This is the client API every front end shares: the CLI, a future daemon or GUI, and the
//! generated Swift bindings (docs/approach/one-engine.md). It does no terminal I/O. Prompts come
//! in as closures, and results are typed values for the caller to render.
//!
//! On disk, a [`Store`] (the `--data` directory) holds `profiles/<name>/`. Each is one
//! [`Profile`]: an isolated backup with its own identity, keys, index and `profile.json`.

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
use std::time::{Duration, Instant};

fn err(msg: impl Into<String>) -> Error {
    Error::Other(msg.into())
}

/// An I/O failure that names what was being done and to which path, instead of a bare
/// `No such file or directory (os error 2)`.
pub(crate) fn io_ctx(what: &str, path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    let (what, path) = (what.to_string(), path.to_path_buf());
    move |e| err(format!("{what} {}: {e}", path.display()))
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
    canonical_raw(path).map(|p| simplified(&p))
}

/// On Windows, `canonicalize` returns the `\\?\C:\...` form; the official client records and
/// logs `C:\...`, so an inherited index (and the `bz_done` lines Glaze writes) must use that.
/// Elsewhere the path is returned as is.
fn simplified(p: &Path) -> PathBuf {
    if cfg!(windows) {
        if let Some(s) = p.to_str().and_then(simplify_verbatim) {
            return PathBuf::from(s);
        }
    }
    p.to_path_buf()
}

/// `\\?\C:\dir\f` becomes `C:\dir\f` and `\\?\UNC\server\share\f` becomes
/// `\\server\share\f`; anything else is `None`, to stay as it is. A plain path past 260
/// characters still opens: Rust's `std::fs` adds the prefix itself for long paths.
#[must_use]
pub fn simplify_verbatim(p: &str) -> Option<String> {
    let out = if let Some(unc) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        let rest = p.strip_prefix(r"\\?\")?;
        let b = rest.as_bytes();
        if !(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\') {
            return None;
        }
        rest.to_string()
    };
    (!out.contains('/')).then_some(out)
}

fn canonical_raw(path: &Path) -> std::io::Result<PathBuf> {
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
    let named = |s: String| {
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    };
    std::env::var("COMPUTERNAME")
        .ok()
        .and_then(named)
        // `HOSTNAME` is a shell variable that is usually not exported (never on macOS).
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| named(String::from_utf8_lossy(&o.stdout).into_owned()))
        })
        .or_else(|| std::env::var("HOSTNAME").ok().and_then(named))
        .unwrap_or_else(|| "bzclient".into())
}

// ============================================================================
// store and profile
// ============================================================================

/// What to tell a person who takes a backup over: one computer, one writer. The host identity
/// (host id and key) is the credential for writing, and nothing stops a second program that holds
/// it from writing too (docs/approach/backblaze-security-review.md, "Host installation data can
/// confer write access"). Whether conflicting writes would displace recoverable history is not
/// known.
pub const ONE_WRITER_WARNING: &str = "Run only one backup client on this computer. The official \
Backblaze client and Glaze must not both be active: they use the same computer identity, so two \
writers can assign the same file ids and overwrite each other's catalog, and what that does to \
your recoverable history is not known. Quit and disable the official client (and any other \
copy of this profile, such as on the Mac it was copied from) before backing up with Glaze.";

/// The state directory: `profiles/<name>/`, one per backup.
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
        let existed = root.join("profiles").is_dir();
        crate::perm::create_dir_all(root)?;
        let store = Store {
            root: root.to_path_buf(),
        };
        if existed {
            // The state directory holds the daemon's lock, state and logs next to the profiles.
            store.tighten(root, false);
        }
        Ok(store)
    }

    /// Make `path` (and, with `deep`, everything below it) owner-only, saying so on stderr when
    /// something was looser. Never fails: a startup check must not stop a backup.
    fn tighten(&self, path: &Path, deep: bool) {
        let found = if deep {
            crate::perm::tighten_tree(path, true)
        } else {
            crate::perm::tighten_one(path, true)
        };
        if let Some(w) = found
            .ok()
            .and_then(|loose| crate::perm::warning(path, &loose, true))
        {
            eprintln!("warning: {w}");
        }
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

    fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    /// The directory a profile lives in (whether or not it exists yet).
    #[must_use]
    pub fn profile_dir(&self, name: &str) -> PathBuf {
        self.profiles_dir().join(name)
    }

    /// Profile names, sorted.
    ///
    /// # Errors
    /// If the directory can't be read.
    pub fn names(&self) -> Result<Vec<String>> {
        let dir = self.profiles_dir();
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

    /// Profiles that hold something: a registration, an index or recorded folders. A sign-in
    /// that was cancelled or failed leaves an empty one behind, which must not count as a
    /// backup when choosing one or judging health.
    ///
    /// # Errors
    /// If the directory can't be read.
    pub fn used_names(&self) -> Result<Vec<String>> {
        let mut names = self.names()?;
        names.retain(|name| {
            let dir = self.profile_dir(name);
            dir.join("live-identity.json").exists()
                || dir.join("index.sqlite").exists()
                || !read_meta(&dir, name).sources.is_empty()
        });
        Ok(names)
    }

    /// Open a profile, creating it on first use (so a name is all a new backup needs).
    ///
    /// # Errors
    /// For an invalid name, or if it can't be created.
    pub fn profile(&self, name: &str) -> Result<Profile> {
        if !valid_name(name) {
            return Err(err(format!("invalid profile name {name:?}")));
        }
        let root = self.profile_dir(name);
        crate::perm::create_dir_all(&root.join("keys"))?;
        self.tighten(&root, true);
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

    /// Open a profile that must already exist, without creating anything: what read-only
    /// commands (`status`, `ls`, `restore`) use, so a typo never makes a new backup.
    ///
    /// # Errors
    /// For an invalid name, or `no such backup` when it doesn't exist.
    pub fn existing_profile(&self, name: &str) -> Result<Profile> {
        if !valid_name(name) {
            return Err(err(format!("invalid profile name {name:?}")));
        }
        let root = self.profile_dir(name);
        if !root.is_dir() {
            let known = self.names().unwrap_or_default();
            return Err(err(format!(
                "no such backup {name:?} under {}{}",
                self.root.display(),
                if known.is_empty() {
                    " (there are no backups yet — run `bzclient signin` first)".to_string()
                } else {
                    format!(" (backups here: {})", known.join(", "))
                }
            )));
        }
        self.tighten(&root, true);
        Ok(Profile {
            name: name.to_string(),
            root,
            data_root: self.root.clone(),
        })
    }

    /// Stop using a backup on this machine: its directory (keys, index, identity) moves to
    /// `removed/<name>-<unix time>/`, where nothing uploads it and the name is free again.
    /// Nothing is deleted and nothing on the server changes. Returns where it went.
    ///
    /// A pass uploading the backup ends after the batch in flight; this waits for it.
    ///
    /// # Errors
    /// If there is no such backup, the batch in flight outlasts [`REMOVE_WAIT`], or the move
    /// fails.
    pub fn remove(&self, name: &str) -> Result<PathBuf> {
        self.remove_within(name, REMOVE_WAIT)
    }

    /// [`Store::remove`], waiting at most `wait` for whoever is using the backup.
    ///
    /// # Errors
    /// As [`Store::remove`].
    pub fn remove_within(&self, name: &str, wait: Duration) -> Result<PathBuf> {
        let p = self.existing_profile(name)?;
        let removed = self.root.join("removed");
        crate::perm::create_dir_all(&removed)?;
        // Held while removing: tells passes and watch loops to let go (see
        // `Profile::removal_pending`). A lock rather than the file's presence, so a `remove`
        // that is killed leaves nothing behind that matters.
        let marker_path = removal_marker(&self.root, name);
        let marker = open_lock_file(&marker_path)?;
        fs2::FileExt::try_lock_exclusive(&marker)
            .map_err(|_| err(format!("backup {name:?} is already being removed")))?;
        let deadline = Instant::now() + wait;
        let busy = || {
            err(format!(
                "backup {name:?} is still sending a batch. Try again in a moment"
            ))
        };
        let lock = open_lock_file(&p.root.join("backup.lock"))?;
        while fs2::FileExt::try_lock_exclusive(&lock).is_err() {
            if Instant::now() >= deadline {
                return Err(busy());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let stamp = chrono::Utc::now().timestamp();
        let mut dst = removed.join(format!("{name}-{stamp}"));
        let mut n = 1;
        while dst.exists() {
            n += 1;
            dst = removed.join(format!("{name}-{stamp}-{n}"));
        }
        // Windows can't rename a directory holding an open file, so our own lock goes first
        // there and the move is retried while a watch loop closes the index. Elsewhere the lock
        // is held across the move so no pass can start in between.
        #[cfg(windows)]
        drop(lock);
        while let Err(e) = std::fs::rename(&p.root, &dst) {
            if !cfg!(windows) || Instant::now() >= deadline {
                return Err(io_ctx("cannot move the backup aside", &p.root)(e));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(marker);
        let _ = std::fs::remove_file(&marker_path);
        Ok(dst)
    }
}

/// How long `remove` waits for the batch in flight.
pub const REMOVE_WAIT: Duration = Duration::from_secs(120);

fn removal_marker(data_root: &Path, name: &str) -> PathBuf {
    data_root.join("removed").join(format!("{name}.pending"))
}

fn open_lock_file(path: &Path) -> Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io_ctx("cannot open the lock file", path))
}

/// Per-profile metadata (`profile.json`).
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
    /// The email address signed in with, so front ends can tell several accounts apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// What the person calls this backup ("Home NAS"). Display only: `name` is its id, limited
    /// to characters that are safe in a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The hardware id of the machine this backup belongs to (see [`crate::machine`]), recorded
    /// at registration. A different id at upload time means the profile was copied elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    /// When the backup was registered (Unix seconds): the clock for a first backup that never
    /// completes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<i64>,
}

/// What `moved` health and the upload refusal say.
pub const MOVED_DETAIL: &str = "this backup belongs to another Mac";

/// Fresh fileIds a takeover or recovery skips past anything the server has seen, since the glaze
/// API cannot report the highest fileId a host holds.
pub const FILE_ID_SAFETY_GAP: u64 = 1_000_000;

/// Whether `meta` records a machine id that differs from this machine's. An unknown id on
/// either side is never "moved": a profile without one adopts the current machine at its next
/// upload.
#[must_use]
pub fn machine_moved(meta: &ProfileMeta) -> bool {
    match (meta.machine_id.as_deref(), crate::machine::current()) {
        (Some(stored), Some(current)) => stored != current,
        _ => false,
    }
}

/// When the backup in `dir` was registered: the recorded time, else the identity file's
/// modification time, else the profile's creation time, else now.
#[must_use]
pub fn registered_at(dir: &Path, meta: &ProfileMeta) -> i64 {
    meta.registered_at
        .or_else(|| {
            std::fs::metadata(dir.join("live-identity.json"))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_secs()).ok())
        })
        .or_else(|| {
            chrono::DateTime::parse_from_rfc3339(&meta.created)
                .ok()
                .map(|t| t.timestamp())
        })
        .unwrap_or_else(|| chrono::Utc::now().timestamp())
}

/// The outcome of comparing a profile's recorded machine with this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineCheck {
    /// Same machine (or no id can be read here to compare).
    Ok,
    /// The profile had no machine id: it now carries this machine's.
    Adopted,
    /// Recorded for another machine: uploads are refused until `takeover`.
    Moved,
}

/// One backup: identity, keys, index and metadata under `profiles/<name>/`.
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
        self.root.join("profile.json")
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
        let mut id: LiveIdentity = serde_json::from_slice(&bytes)?;
        // Production registers the data key itself as the host key, so identities saved before
        // the host key was stored can derive it. A self-hosted host key is the escrow key, which
        // is not the data key: without a stored one the older Authorization form is used.
        if id.host_public_key_pem.is_none()
            && self.meta().server.as_deref().is_some_and(is_production)
        {
            if let Ok(public) = self.public_key() {
                id.host_public_key_pem = crypto::export_public_key_spki_pem(&public).ok();
            }
        }
        Ok(id)
    }

    /// `profile.json`; a missing or unreadable file reads as fresh metadata.
    #[must_use]
    pub fn meta(&self) -> ProfileMeta {
        read_meta(&self.root, &self.name)
    }

    /// Which backup this is, as opposed to what it is called: removing a backup and adding one
    /// under the same name gives a different instance. Take it when opening, and check
    /// [`Profile::replaced`] before using anything held open since (the index above all).
    #[must_use]
    pub fn instance(&self) -> String {
        self.meta().created
    }

    /// Whether the backup opened as `instance` is gone: removed, or its name now belongs to a
    /// new one. An unreadable `profile.json` (mid-rewrite) is not evidence of either.
    #[must_use]
    pub fn replaced(&self, instance: &str) -> bool {
        if !self.root.is_dir() {
            return true;
        }
        let now = self.instance();
        !now.is_empty() && !instance.is_empty() && now != instance
    }

    /// Whether a `remove` is waiting for this backup to be let go of.
    #[must_use]
    pub fn removal_pending(&self) -> bool {
        let Ok(marker) = std::fs::File::open(removal_marker(&self.data_root, &self.name)) else {
            return false;
        };
        let held = fs2::FileExt::try_lock_shared(&marker).is_err();
        if !held {
            let _ = fs2::FileExt::unlock(&marker);
        }
        held
    }

    /// # Errors
    /// If the file can't be written.
    pub fn save_meta(&self, meta: &ProfileMeta) -> Result<()> {
        let path = self.meta_path();
        // Private: it holds the account's email address.
        crypto::write_private_file(&path, &serde_json::to_vec_pretty(meta)?)
            .map_err(|e| err(format!("cannot write {}: {e}", path.display())))
    }

    /// # Errors
    /// If the index can't be opened.
    pub fn index(&self) -> Result<Index> {
        Index::open(&self.index_path())
    }

    /// Compare this profile's recorded machine with the one running. A profile without a
    /// recorded id adopts the current machine silently (and is saved); a different id is
    /// [`MachineCheck::Moved`]: the profile was copied here (Migration Assistant) and must not
    /// upload as if it were the original Mac.
    ///
    /// # Errors
    /// If adopting can't save the profile's settings.
    pub fn check_machine(&self) -> Result<MachineCheck> {
        self.check_machine_as(crate::machine::current())
    }

    fn check_machine_as(&self, current: Option<String>) -> Result<MachineCheck> {
        let Some(current) = current else {
            return Ok(MachineCheck::Ok);
        };
        let mut meta = self.meta();
        match meta.machine_id.as_deref() {
            None => {
                meta.machine_id = Some(current);
                self.save_meta(&meta)?;
                Ok(MachineCheck::Adopted)
            }
            Some(stored) if stored == current => Ok(MachineCheck::Ok),
            Some(_) => Ok(MachineCheck::Moved),
        }
    }

    /// The error an upload gives on a moved profile.
    ///
    /// # Errors
    /// [`MOVED_DETAIL`] with the way out, when the profile belongs to another machine.
    pub fn require_this_machine(&self) -> Result<()> {
        if self.check_machine()? == MachineCheck::Moved {
            return Err(err(format!(
                "{MOVED_DETAIL}: its state was copied here. Uploading would corrupt the original \
                 backup. Run `bzclient takeover --profile {}` to move the backup to this Mac",
                self.name
            )));
        }
        Ok(())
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
            .open(self.root.join("backup.lock"))
            .map_err(io_ctx(
                "cannot open the backup lock",
                &self.root.join("backup.lock"),
            ))?;
        fs2::FileExt::lock_exclusive(&lock)?;
        Ok(lock)
    }

    /// [`Profile::lock`] without waiting: `None` while another process holds it.
    ///
    /// # Errors
    /// If the lock file can't be opened.
    pub fn try_lock(&self) -> Result<Option<std::fs::File>> {
        let lock = open_lock_file(&self.root.join("backup.lock"))?;
        match fs2::FileExt::try_lock_exclusive(&lock) {
            Ok(()) => Ok(Some(lock)),
            Err(e) if e.kind() == fs2::lock_contended_error().kind() => Ok(None),
            Err(e) => Err(e.into()),
        }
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
        // An inherited backup holds only the public half: the official client keeps no private
        // key on the machine (Backblaze holds it), and uploading needs only the public key.
        if !self.key_path().exists() {
            if let Ok(pem) = std::fs::read_to_string(self.public_key_path()) {
                use rsa::pkcs8::DecodePublicKey;
                return RsaPublicKey::from_public_key_pem(&pem)
                    .map_err(|e| err(format!("keys/pek_public.pem is not a public key: {e}")));
            }
        }
        Ok(RsaPublicKey::from(&crypto::load_private_key(
            &self.key_path(),
        )?))
    }

    /// The public half alone, for a backup taken over from the official client
    /// (`bzclient inherit`), which has no private key here.
    #[must_use]
    pub fn public_key_path(&self) -> PathBuf {
        self.root.join("keys").join("pek_public.pem")
    }

    /// The catalog key, when this backup's recovery is set up.
    #[must_use]
    pub fn catalog_key(&self) -> Option<Vec<u8>> {
        std::fs::read(self.catalog_key_path())
            .ok()
            .filter(|k| k.len() == 32)
    }

    fn old_catalog_keys_dir(&self) -> PathBuf {
        self.root.join("keys").join("old-catalog")
    }

    /// Catalog keys retired by rotations, newest first.
    #[must_use]
    pub fn old_catalog_keys(&self) -> Vec<Vec<u8>> {
        let Ok(rd) = std::fs::read_dir(self.old_catalog_keys_dir()) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        paths
            .iter()
            .rev()
            .filter_map(|p| std::fs::read(p).ok())
            .filter(|k| k.len() == 32)
            .collect()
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

    /// Write the data keys: current at `keys/pek_private.der`, retired ones (newest first in
    /// `keys.data_keys[1..]`) under `keys/old/`. Retired keys are only ever added to by callers:
    /// they pass the full list, current and old, so nothing already in use is dropped.
    fn save_data_keys(&self, data_keys: &[RsaPrivateKey]) -> Result<()> {
        let (current, old) = data_keys.split_first().ok_or_else(|| err("no data key"))?;
        let old_dir = self.old_keys_dir();
        if old_dir.exists() {
            std::fs::remove_dir_all(&old_dir)?;
        }
        if !old.is_empty() {
            crate::perm::create_dir_all(&old_dir)?;
        }
        // Newest retired key gets the highest number (see `data_keys`).
        for (i, k) in old.iter().rev().enumerate() {
            crypto::save_private_key(k, &old_dir.join(format!("{i:04}.der")))?;
        }
        crypto::save_private_key(current, &self.key_path())?;
        Ok(())
    }

    /// Write the keys an envelope holds: current data key, retired ones, catalog keys.
    fn save_keys(&self, keys: &EnvelopeKeys) -> Result<()> {
        self.save_data_keys(&keys.data_keys)?;
        let old_dir = self.old_catalog_keys_dir();
        if old_dir.exists() {
            std::fs::remove_dir_all(&old_dir)?;
        }
        if !keys.old_catalog_keys.is_empty() {
            crate::perm::create_dir_all(&old_dir)?;
        }
        for (i, k) in keys.old_catalog_keys.iter().rev().enumerate() {
            crypto::write_private_file(&old_dir.join(format!("{i:04}.key")), k)?;
        }
        crypto::write_private_file(&self.catalog_key_path(), &keys.catalog_key)?;
        Ok(())
    }

    /// Record what the person calls this backup; blank clears it.
    ///
    /// # Errors
    /// If the metadata can't be written.
    pub fn save_label(&self, label: &str) -> Result<()> {
        let mut meta = self.meta();
        meta.label = Some(label.trim().to_string()).filter(|l| !l.is_empty());
        self.save_meta(&meta)
    }

    fn save_account(&self, email: &str) -> Result<()> {
        let mut meta = self.meta();
        meta.account = Some(email.to_string());
        self.save_meta(&meta)
    }

    pub(crate) fn save_identity(&self, id: &LiveIdentity, server: &str) -> Result<()> {
        crypto::write_private_file(&self.identity_path(), &serde_json::to_vec_pretty(id)?)?;
        let mut meta = self.meta();
        meta.server = Some(server.to_string());
        meta.machine_id = crate::machine::current();
        meta.registered_at = Some(chrono::Utc::now().timestamp());
        self.save_meta(&meta)
    }
}

/// Read `profile.json` from a profile directory without opening (or creating) the profile.
#[must_use]
pub fn read_meta(dir: &Path, name: &str) -> ProfileMeta {
    std::fs::read(dir.join("profile.json"))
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

/// What a sign-in needs besides the profile and the answers.
#[derive(Clone, Copy, Debug)]
pub struct SigninRequest<'a> {
    pub server: &'a str,
    pub email: &'a str,
    pub host: &'a str,
    /// Attempts per challenge before a rejected answer is fatal.
    pub attempts: usize,
    /// Register again on a profile that already holds a backup (see [`ensure_can_register`]).
    pub force: bool,
}

/// Refuse to register on a profile that already holds a backup, unless `force`.
///
/// A second registration generates a new data key and a new host, so the files already uploaded
/// (sealed to the old key, stored under the old host) could no longer be restored through this
/// profile. `recover` refuses a registered profile for the same reason.
///
/// # Errors
/// When `p` is registered and `force` is false.
pub fn ensure_can_register(p: &Profile, force: bool) -> Result<()> {
    if force || !p.is_registered() {
        return Ok(());
    }
    let hguid = p.identity().map(|i| i.hguid).unwrap_or_default();
    Err(err(format!(
        "backup {:?} is already registered (hguid {hguid}). Signing in again would replace its \
         keys and strand the files already uploaded. To use it on a new Mac, run `bzclient \
         recover`; to start a separate backup, use `--profile <new-name>`; to replace this one \
         anyway, pass --force (its old keys are kept in {})",
        p.name,
        p.old_keys_dir().display()
    )))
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
/// On a sign-in, registration or local write failure, or when `p` is already registered
/// without `req.force`.
pub async fn register(
    p: &Profile,
    req: &SigninRequest<'_>,
    answer: impl FnMut(&str) -> bzkit::Result<String>,
) -> Result<Registration> {
    register_retrying(p, req, answer, |_, _| {}).await
}

/// [`register`], re-asking a challenge whose answer the server rejects, up to `req.attempts`
/// times per challenge. `on_rejected(challenge, message)` runs before each re-ask.
///
/// With `req.force` on a registered profile, the previous data keys are kept (as retired keys
/// under `keys/old`), never deleted.
///
/// # Errors
/// On a sign-in (after the last attempt), registration or local write failure, or when `p` is
/// already registered without `req.force`.
pub async fn register_retrying(
    p: &Profile,
    req: &SigninRequest<'_>,
    answer: impl FnMut(&str) -> bzkit::Result<String>,
    mut on_rejected: impl FnMut(&str, &str),
) -> Result<Registration> {
    ensure_can_register(p, req.force)?;
    let SigninRequest {
        server,
        email,
        host,
        attempts,
        ..
    } = *req;
    // Keys already in use survive a forced re-registration as retired keys.
    let previous = if p.key_path().exists() {
        p.data_keys()?
    } else {
        Vec::new()
    };
    let endpoints = LiveEndpoints::from_destination(server)?;
    // Client-generated identity: the 24-hex hguid. The computer's name (`--host`) is registered
    // as the official client does, `<name>_YYYY_MM_DD` (R5).
    let hguid = livewire::generate_hguid();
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
    let identity = live.register_host(&session, &pem, &hguid, host).await?;

    let mut data_keys = vec![data_key];
    data_keys.extend(previous);
    p.save_data_keys(&data_keys)?;
    p.save_identity(&identity, server)?;
    p.save_account(email)?;
    let recovery = if production {
        RecoveryOutcome::Unsupported
    } else {
        let keys = EnvelopeKeys {
            data_keys,
            catalog_key: crypto::random_bytes(32),
            old_catalog_keys: Vec::new(),
        };
        match setup_envelope(p, &live, &keys).await {
            Ok(rk) => RecoveryOutcome::Ready(rk),
            Err(e) => RecoveryOutcome::Failed(e.to_string()),
        }
    };
    Ok(Registration { identity, recovery })
}

/// The new recovery key, available as soon as the server holds the envelope.
#[derive(Debug)]
pub struct RecoveryRotation {
    pub recovery_key: RecoveryKey,
    /// Earlier data keys kept so older versions stay restorable.
    pub retired_keys: usize,
}

/// What became of the catalog publication that follows a rotation.
#[derive(Debug)]
pub enum CatalogOutcome {
    /// Every segment was rewritten under the new catalog key; this many files are covered.
    Published(usize),
    /// Publication failed. It stays pending and retries on the next pass; meanwhile recovery
    /// still works, because the envelope also holds the previous catalog key.
    Pending(String),
}

/// Set up or rotate recovery: new recovery key, new data key, new catalog key.
///
/// * The retired data keys stay in the envelope so earlier versions remain restorable. A backup
///   registered before recovery existed escrowed its data key with the server; after this, new
///   versions are sealed to a key the server never sees.
/// * The catalog key rotates too (the point of rotating after a leak). Segments already on the
///   server are sealed under the previous catalog key, so the envelope carries it as a retired
///   catalog key, and a full republication rewrites every segment under the new one.
/// * Crash-safe order: the envelope is stored and the keys saved first, then `on_rotation` runs
///   (the caller shows the new recovery key *now*), and only then is the catalog published. A
///   failed publication is reported as [`CatalogOutcome::Pending`], never as an error: the key
///   was already shown, and the old key no longer opens the envelope.
///
/// # Errors
/// For a Backblaze destination, a profile that belongs to another machine, or a failure before
/// the envelope is stored (nothing has changed then).
pub async fn setup_recovery(
    p: &Profile,
    on_rotation: impl FnOnce(&RecoveryRotation),
) -> Result<CatalogOutcome> {
    let id = p.identity()?;
    if id.endpoints.cluster_hosts {
        return Err(err("recovery setup requires a self-hosted glaze server"));
    }
    p.require_this_machine()?;
    let mut data_keys = vec![crypto::generate_rsa_keypair(2048)?.private_key];
    data_keys.extend(p.data_keys()?);
    let mut old_catalog_keys: Vec<Vec<u8>> = p.catalog_key().into_iter().collect();
    old_catalog_keys.extend(p.old_catalog_keys());
    let keys = EnvelopeKeys {
        data_keys,
        catalog_key: crypto::random_bytes(32),
        old_catalog_keys,
    };
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let ix = p.index()?;
    // Owed before anything changes remotely: a crash from here on leaves a full republication
    // pending, which rewrites every segment under the new catalog key.
    ix.request_catalog_publication()?;
    let recovery_key = setup_envelope(p, &live, &keys).await?;
    on_rotation(&RecoveryRotation {
        recovery_key,
        retired_keys: keys.data_keys.len() - 1,
    });
    let published = async {
        let hs = live.sync_host_info("1234", "none", false).await?;
        publish_catalog(
            &ix,
            &live,
            &hs,
            CatalogOptions {
                key: &keys.catalog_key,
                name: &p.name,
                min_interval: std::time::Duration::ZERO,
            },
        )
        .await
    }
    .await;
    Ok(match published {
        Ok(files) => CatalogOutcome::Published(files),
        Err(e) => CatalogOutcome::Pending(e.to_string()),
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
        /// Catalog segments on the server the `meta` doesn't list (left over from drives that
        /// no longer hold backed-up files): not imported.
        ignored_segments: Vec<String>,
    },
    /// No single backup matched: the caller should list `backups` and ask again.
    Choose {
        backups: Vec<RemoteBackup>,
        several_match: bool,
    },
}

/// Split the server's `catalog/<id>` blob names into the drive ids to import and those to
/// ignore. `listed` is the drive ids the `meta` blob lists; `None` (no `meta`) imports all.
fn select_segments(names: &[String], listed: Option<&[String]>) -> (Vec<String>, Vec<String>) {
    let (mut import, mut ignore) = (Vec::new(), Vec::new());
    for name in names {
        let Some(id) = name.strip_prefix("catalog/") else {
            continue;
        };
        if listed.is_none_or(|l| l.iter().any(|d| d == id)) {
            import.push(id.to_string());
        } else {
            ignore.push(id.to_string());
        }
    }
    (import, ignore)
}

/// The drive ids a `meta` blob lists.
fn meta_drive_ids(meta: &[u8]) -> Option<Vec<String>> {
    let v: serde_json::Value = serde_json::from_slice(meta).ok()?;
    Some(
        v["drives"]
            .as_array()?
            .iter()
            .filter_map(|d| d["id"].as_str().map(str::to_string))
            .collect(),
    )
}

/// What importing a set of segments did.
struct Imported {
    files: usize,
    drives: Vec<RecoveredDrive>,
    /// The first fileId safe to allocate after everything imported, before the safety gap.
    file_id_floor: u64,
}

/// Open and import `segments` (drive id, sealed blob) into `ix`. A path present in several
/// segments keeps its newest version whatever the order (see [`catalog::import`]).
fn import_segments(
    ix: &Index,
    keys: &EnvelopeKeys,
    hguid: &str,
    segments: &[(String, Vec<u8>)],
) -> Result<Imported> {
    let catalog_keys = keys.catalog_keys();
    let mut out = Imported {
        files: 0,
        drives: Vec::new(),
        file_id_floor: 0,
    };
    for (drive_id, blob) in segments {
        let seg = catalog::open_any(&catalog_keys, hguid, drive_id, blob)?;
        let n = catalog::import(ix, &seg)?;
        out.files += n;
        out.file_id_floor = out
            .file_id_floor
            .max(seg.next_file_id)
            .max(seg.max_file_id().map_or(0, |m| m.saturating_add(1)));
        out.drives.push(RecoveredDrive {
            drive: seg.drive.clone(),
            files: n,
        });
    }
    Ok(out)
}

/// Fetch the server's current catalog segments: the drives `meta` lists, decrypted and ready to
/// import. Returns the segments and the names of the ones ignored as stale.
async fn fetch_segments(
    live: &LiveClient,
    hs: &bzkit::live_client::HostSession,
) -> Result<(Vec<(String, Vec<u8>)>, Vec<String>)> {
    let listed = live
        .get_blob(hs, "meta")
        .await?
        .and_then(|m| meta_drive_ids(&m));
    let names = live.list_blobs(hs).await?;
    let (import, ignored) = select_segments(&names, listed.as_deref());
    let mut segments = Vec::new();
    for id in import {
        let blob = live
            .get_blob(hs, &format!("catalog/{id}"))
            .await?
            .ok_or_else(|| err(format!("catalog/{id} vanished")))?;
        segments.push((id, blob));
    }
    Ok((segments, ignored))
}

/// Rebuild a backup's local state in `p` from the server (a lost or new machine): sign in,
/// choose the backup (`backup` matches its name or hguid; omitted, the only recoverable one),
/// open its envelope with the recovery key, and import the catalog.
///
/// Only the drives the backup's `meta` lists are imported: a stale segment (a drive that no
/// longer holds backed-up files) is ignored, and where a path appears in more than one segment
/// the newest version wins. Afterwards the fileId counter is raised
/// [`FILE_ID_SAFETY_GAP`] above anything the catalog shows.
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
            "profile {:?} already holds a backup — recover into a new one with --profile <name>",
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
        // The host key the server holds for this backup (its escrow key's public half).
        host_public_key_pem: host_rec["hostPublicKey"].as_str().map(str::to_string),
        ibs_code: None,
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

    // Rebuild the index from the current catalog segments only.
    let ix = p.index()?;
    let (segments, ignored_segments) = fetch_segments(&live, &hs).await?;
    let imported = import_segments(&ix, &keys, &hguid, &segments)?;
    ix.raise_next_file_id(imported.file_id_floor.saturating_add(FILE_ID_SAFETY_GAP))?;

    p.save_keys(&keys)?;
    p.save_identity(&id, server)?;
    p.save_account(email)?;
    Ok(RecoverOutcome::Recovered {
        hguid,
        files: imported.files,
        drives: imported.drives,
        ignored_segments,
    })
}

/// What [`takeover`] did.
#[derive(Debug)]
pub struct Takeover {
    /// Files taken from the server's catalog that were newer than (or missing from) this index.
    pub files_imported: usize,
    pub segments: usize,
    /// The fileId counter after the takeover.
    pub next_file_id: u64,
    /// The machine id now recorded (None when this machine's id can't be read).
    pub machine_id: Option<String>,
    /// False when recovery was never set up, so there is no server catalog to read: only the
    /// local fileIds were skipped past.
    pub catalog_read: bool,
}

/// Move a backup whose state was copied here (a new Mac via Migration Assistant) to this
/// machine: re-read the server's catalog (taking newer versions the other machine uploaded),
/// raise the fileId counter [`FILE_ID_SAFETY_GAP`] above anything the server may hold (the glaze
/// API cannot report a host's highest fileId, so the catalog's maximum plus the gap stands in),
/// schedule a full catalog republication, and record this machine's id so uploads resume.
///
/// Callers hold the profile lock.
///
/// # Errors
/// For an unregistered or Backblaze profile, or on a network or local failure.
pub async fn takeover(p: &Profile) -> Result<Takeover> {
    let id = p.identity()?;
    if id.endpoints.cluster_hosts {
        return Err(err("takeover requires a self-hosted glaze server"));
    }
    let ix = p.index()?;
    let mut floor = ix
        .next_file_id()?
        .unwrap_or(0)
        .max(ix.max_chunk_file_id()?.map_or(0, |m| m.saturating_add(1)));
    let (mut files_imported, mut segment_count) = (0, 0);
    let catalog_read = if let Some(catalog_key) = p.catalog_key() {
        let hguid = id.hguid.clone();
        let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
        let hs = live.sync_host_info("1234", "none", false).await?;
        let (segments, _ignored) = fetch_segments(&live, &hs).await?;
        let keys = EnvelopeKeys {
            // `import_segments` only opens segments, so the data keys aren't consulted.
            data_keys: Vec::new(),
            catalog_key,
            old_catalog_keys: p.old_catalog_keys(),
        };
        let imported = import_segments(&ix, &keys, &hguid, &segments)?;
        files_imported = imported.files;
        segment_count = segments.len();
        floor = floor.max(imported.file_id_floor);
        ix.request_catalog_publication()?;
        true
    } else {
        false
    };
    let next_file_id = floor.saturating_add(FILE_ID_SAFETY_GAP);
    ix.raise_next_file_id(next_file_id)?;
    let machine_id = crate::machine::current();
    let mut meta = p.meta();
    meta.machine_id.clone_from(&machine_id);
    p.save_meta(&meta)?;
    Ok(Takeover {
        files_imported,
        segments: segment_count,
        next_file_id: ix.next_file_id()?.unwrap_or(next_file_id),
        machine_id,
        catalog_read,
    })
}

/// Which earlier version of a file `restore` should write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionSelector {
    /// The version uploaded at this Unix time (the `uploaded_at` that `ls` shows).
    UploadedAt(i64),
    /// The Nth version, newest first: 0 is the latest, 1 the one before it.
    Index(usize),
}

impl VersionSelector {
    /// `--version` text: a number below 10^9 is an index, anything larger an `uploaded_at`.
    ///
    /// # Errors
    /// If it isn't a non-negative integer.
    pub fn parse(s: &str) -> Result<Self> {
        let n: i64 = s.trim().parse().map_err(|_| {
            err(format!(
                "--version {s:?}: expected an uploaded_at time or an index"
            ))
        })?;
        if n < 0 {
            return Err(err("--version must not be negative"));
        }
        Ok(if n >= 1_000_000_000 {
            VersionSelector::UploadedAt(n)
        } else {
            VersionSelector::Index(usize::try_from(n).unwrap_or(usize::MAX))
        })
    }
}

/// Restore `path` from a glaze server into `to` (which must not exist): its last uploaded
/// version, or the one `version` selects. Every chunk's SHA-1 and JAMCRC and the whole file's
/// SHA-1 are verified before the output is moved into place. Returns the bytes written.
///
/// Blocking: runs the network calls on `rt`, so call it from outside an async context.
///
/// # Errors
/// For a Backblaze destination, an unknown path or version, a verification failure, or a
/// network or local failure. A failed restore leaves nothing at `to`.
pub fn restore(
    p: &Profile,
    rt: &tokio::runtime::Handle,
    path: &Path,
    to: &Path,
    version: Option<VersionSelector>,
) -> Result<u64> {
    if p.targets_backblaze() {
        return Err(err("restore is unsupported for Backblaze destinations. Use a self-hosted glaze server with this command."));
    }
    let name = to
        .file_name()
        .ok_or_else(|| err(format!("{}: not a file name", to.display())))?;
    let folder = match to.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let name = Path::new(name);
    crate::restore_write::preflight(folder, name).map_err(|e| err(e.to_string()))?;
    let key = canonical_path(path).map_err(io_ctx("cannot resolve the path to restore", path))?;
    let key = key.to_str().ok_or_else(|| err("non-UTF-8 path"))?;
    let ix = p.index()?;
    let chosen = match version {
        None => None,
        Some(sel) => {
            let versions = ix.versions(key)?;
            let found = match sel {
                VersionSelector::Index(i) => versions.get(i),
                VersionSelector::UploadedAt(t) => versions.iter().find(|v| v.uploaded_at == t),
            };
            Some(found.cloned().ok_or_else(|| {
                err(format!(
                    "{key}: no such version (known: {})",
                    if versions.is_empty() {
                        "none".to_string()
                    } else {
                        versions
                            .iter()
                            .map(|v| v.uploaded_at.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                ))
            })?)
        }
    };
    let keys = p.data_keys()?;
    let live = LiveClient::new(LiveEndpoints::default(), Some(p.identity()?))?;
    let hs = rt.block_on(live.sync_host_info("1234", "none", false))?;

    // Dropping `staged` without committing removes its temporary file.
    let mut staged =
        crate::restore_write::Staged::create(folder, name).map_err(|e| err(e.to_string()))?;
    let mut out = std::io::BufWriter::new(&mut staged);
    let fetch = |c: &crate::index::ChunkRecord| {
        rt.block_on(live.fetch_chunk(&hs, c.file_id, &c.stamp))
            .map_err(|e| err(e.to_string()))
    };
    let n = match &chosen {
        None => upload::restore_file(&ix, key, &keys, fetch, &mut out),
        Some(v) => upload::restore_file_version(&ix, key, v, &keys, fetch, &mut out),
    }?;
    {
        use std::io::Write;
        out.flush()?;
    }
    drop(out);
    staged.commit(None).map_err(|e| err(e.to_string()))?;
    Ok(n)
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
    fn removing_a_backup_keeps_its_files_and_frees_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("photos").unwrap();
        std::fs::write(p.key_path(), b"key").unwrap();
        store.profile("default").unwrap();
        // A pass holds the lock: refused, nothing moves.
        let held = p.lock().unwrap();
        let instance = p.instance();
        assert!(!p.removal_pending());
        let e = store
            .remove_within("photos", Duration::ZERO)
            .unwrap_err()
            .to_string();
        assert!(e.contains("still sending"), "{e}");
        assert!(!p.removal_pending() && !p.replaced(&instance));
        drop(held);
        let moved = store.remove("photos").unwrap();
        assert_eq!(store.names().unwrap(), ["default"]);
        assert_eq!(
            std::fs::read(moved.join("keys/pek_private.der")).unwrap(),
            b"key"
        );
        assert!(store.remove("photos").is_err());
        assert!(p.replaced(&instance));
        // The name can be used, and removed, again; it is a different backup.
        let again = store.profile("photos").unwrap();
        assert!(again.replaced(&instance) && !again.replaced(&again.instance()));
        assert_ne!(store.remove("photos").unwrap(), moved);
    }

    #[test]
    fn remove_asks_a_running_pass_to_stop_and_waits_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("photos").unwrap();
        let held = p.lock().unwrap();
        // The "pass": lets go once it sees the removal.
        let pass = {
            let p = store.existing_profile("photos").unwrap();
            std::thread::spawn(move || {
                while !p.removal_pending() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                drop(held);
            })
        };
        store
            .remove_within("photos", Duration::from_secs(30))
            .unwrap();
        pass.join().unwrap();
        assert!(!p.removal_pending());
    }

    /// The profile is a credential: whatever Glaze creates in it, whatever the umask, is
    /// owner-only, and one that is looser (an older version, a copy, a hand edit) is fixed the
    /// next time the backup is opened.
    #[cfg(unix)]
    #[test]
    fn the_profile_is_owner_only_and_looser_state_is_fixed_on_open() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("state");
        let store = Store::open(&data).unwrap();
        let p = store.profile("photos").unwrap();
        let ix = p.index().unwrap();
        drop(ix);
        std::fs::write(p.key_path(), b"key").unwrap(); // a careless writer: default mode
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&p.root), 0o700);
        assert_eq!(mode(&p.root.join("keys")), 0o700);

        let loose = crate::perm::tighten_tree(&data, false).unwrap();
        assert!(
            loose.iter().all(|l| l.path == p.key_path()),
            "only the careless file is loose: {loose:?}"
        );

        // looser state, as an earlier version or a copy would leave it
        let set =
            |q: &Path, m| std::fs::set_permissions(q, std::fs::Permissions::from_mode(m)).unwrap();
        set(&data, 0o755);
        set(&p.root, 0o755);
        set(&p.index_path(), 0o644);
        set(&p.key_path(), 0o644);
        let again = Store::open(&data)
            .unwrap()
            .existing_profile("photos")
            .unwrap();
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&again.root), 0o700);
        assert_eq!(mode(&again.index_path()), 0o600);
        assert_eq!(mode(&again.key_path()), 0o600);
        assert!(crate::perm::tighten_tree(&data, false).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn settings_are_readable_only_by_their_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = Store::open(dir.path()).unwrap().profile("photos").unwrap();
        let mode = || {
            std::fs::metadata(p.meta_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(), 0o600);
        // One written by an earlier version is tightened the next time it is saved.
        std::fs::set_permissions(p.meta_path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        p.save_label("Photos").unwrap();
        assert_eq!(mode(), 0o600);
        assert_eq!(p.meta().label.as_deref(), Some("Photos"));
    }

    #[test]
    fn production_destinations() {
        assert!(is_production("production"));
        assert!(is_production("production:002"));
        assert!(!is_production("https://backup.example.com"));
    }

    // ---- recovery import ----------------------------------------------------------------

    use crate::catalog::{ChunkEntry, DriveInfo, FileEntry, Segment};

    const HG: &str = "0123456789abcdef01234567";

    fn segment(drive: &str, path: &str, fid: u64, key: &[u8], at: i64, next: u64) -> Segment {
        Segment {
            v: 1,
            drive: DriveInfo {
                id: drive.into(),
                label: drive.into(),
                root: "/".into(),
            },
            next_file_id: next,
            files: vec![FileEntry {
                p: path.into(),
                size: 5,
                mtime_ns: 1,
                sha1: hex::encode([fid as u8; 20]),
                chunks: vec![ChunkEntry {
                    fid: format!("{fid:016x}"),
                    i: 0,
                    off: 0,
                    len: 5,
                    sk: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, key),
                    cs: hex::encode([0u8; 20]),
                    fg: "fg".into(),
                    cvt: "cvt".into(),
                    at,
                    ts: String::new(),
                }],
            }],
        }
    }

    fn keys_with(catalog_key: &[u8], old: Vec<Vec<u8>>) -> EnvelopeKeys {
        EnvelopeKeys {
            data_keys: Vec::new(),
            catalog_key: catalog_key.to_vec(),
            old_catalog_keys: old,
        }
    }

    #[test]
    fn recovery_imports_only_the_drives_meta_lists() {
        let names: Vec<String> = ["catalog/uuid-a", "catalog/mnt-old", "envelope", "meta"]
            .map(String::from)
            .into();
        let listed = vec!["uuid-a".to_string()];
        let (import, ignore) = select_segments(&names, Some(&listed));
        assert_eq!(
            (import, ignore),
            (vec!["uuid-a".into()], vec!["mnt-old".into()])
        );
        // No meta at all (an old backup): everything is imported, newest-wins protects it.
        let (import, ignore) = select_segments(&names, None);
        assert_eq!((import.len(), ignore.len()), (2, 0));
        let meta = br#"{"v":1,"name":"x","drives":[{"id":"uuid-a","files":1},{"id":"uuid-b"}]}"#;
        assert_eq!(meta_drive_ids(meta).unwrap(), ["uuid-a", "uuid-b"]);
        assert!(meta_drive_ids(b"not json").is_none());
    }

    #[test]
    fn a_stale_segment_never_replaces_a_newer_version_in_either_order() {
        let key = crypto::random_bytes(32);
        let keys = keys_with(&key, Vec::new());
        // The current drive holds /d/f at version "new" (uploaded at 2000); a stale segment from
        // an abandoned drive id still lists the older version "old" (1000) of the same path.
        let current = segment("uuid-cur", "/d/f", 20, b"new-key", 2000, 21);
        let stale = segment("mnt-stale", "/d/f", 10, b"old-key", 1000, 11);
        let blobs = |a: &Segment, b: &Segment| {
            vec![
                (a.drive.id.clone(), catalog::seal(&key, HG, a).unwrap()),
                (b.drive.id.clone(), catalog::seal(&key, HG, b).unwrap()),
            ]
        };
        for order in [blobs(&current, &stale), blobs(&stale, &current)] {
            let ix = Index::open_in_memory().unwrap();
            let got = import_segments(&ix, &keys, HG, &order).unwrap();
            // Newest first: the stale copy is skipped (1). Stale first: it is imported, then
            // replaced by the newer one (2). Either way only the newer version remains.
            assert!((1..=2).contains(&got.files), "{}", got.files);
            // The imported path as this OS spells it (`\\d\\f` on Windows).
            let path = current.path_of(&current.files[0]);
            let chunks = ix.latest_version(&path.to_string_lossy()).unwrap();
            assert_eq!(chunks.len(), 1);
            assert_eq!(
                chunks[0].sealed_key, b"new-key",
                "the newer version survives"
            );
            assert_eq!(chunks[0].uploaded_at, 2000);
            // The stale segment's ids still count towards the next fileId floor.
            assert_eq!(got.file_id_floor, 21);
        }
        // And through the real selection: a stale segment the meta doesn't list isn't opened at
        // all (here it couldn't be: it is sealed under another key).
        let other = crypto::random_bytes(32);
        let stale_blob = catalog::seal(&other, HG, &stale).unwrap();
        assert!(catalog::open_any(&keys.catalog_keys(), HG, "mnt-stale", &stale_blob).is_err());
    }

    #[test]
    fn upserts_never_replace_a_newer_version_with_an_older_one() {
        let ix = Index::open_in_memory().unwrap();
        let st = crate::index::Stat::default();
        let chunk = |key: &[u8], fid: u64, at: i64| crate::index::ChunkRecord {
            file_id: fid,
            path: "/p".into(),
            chunk_index: 0,
            offset: 0,
            len: 5,
            sealed_key: key.to_vec(),
            content_sha1: vec![0; 20],
            batch_fguid: "fg".into(),
            cvt: "cvt".into(),
            uploaded_at: at,
            stamp: String::new(),
        };
        assert!(ix
            .import_uploaded("/p", &st, &[2; 20], &[chunk(b"v2", 2, 200)])
            .unwrap());
        // Older: refused. Same instant, other key: refused (no churn on ties).
        assert!(!ix
            .import_uploaded("/p", &st, &[1; 20], &[chunk(b"v1", 1, 100)])
            .unwrap());
        assert!(!ix
            .import_uploaded("/p", &st, &[3; 20], &[chunk(b"v3", 3, 200)])
            .unwrap());
        assert_eq!(ix.latest_version("/p").unwrap()[0].sealed_key, b"v2");
        // The same version again is idempotent; a newer one replaces it.
        assert!(ix
            .import_uploaded("/p", &st, &[2; 20], &[chunk(b"v2", 2, 200)])
            .unwrap());
        assert!(ix
            .import_uploaded("/p", &st, &[4; 20], &[chunk(b"v4", 4, 300)])
            .unwrap());
        assert_eq!(ix.latest_version("/p").unwrap()[0].sealed_key, b"v4");
        // Both versions stay listed, newest first, and restorable by key.
        let versions = ix.versions("/p").unwrap();
        assert_eq!(
            versions.iter().map(|v| v.uploaded_at).collect::<Vec<_>>(),
            [300, 200]
        );
        assert_eq!(ix.chunks_of_version("/p", b"v2").unwrap()[0].file_id, 2);
    }

    #[test]
    fn segments_sealed_under_a_retired_catalog_key_still_open() {
        let (old, new) = (crypto::random_bytes(32), crypto::random_bytes(32));
        let seg = segment("uuid-a", "/f", 5, b"k", 10, 6);
        let blob = catalog::seal(&old, HG, &seg).unwrap();
        // After a rotation the envelope's current key is `new`; `old` is carried as retired.
        let keys = keys_with(&new, vec![old.clone()]);
        assert_eq!(
            catalog::open_any(&keys.catalog_keys(), HG, "uuid-a", &blob).unwrap(),
            seg
        );
        assert!(catalog::open_any(&[new], HG, "uuid-a", &blob).is_err());
    }

    // ---- machine identity, re-registration ----------------------------------------------

    #[test]
    fn a_profile_adopts_the_first_machine_and_flags_another() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("default").unwrap();
        // No id yet: the current machine is adopted silently.
        assert_eq!(
            p.check_machine_as(Some("mac-A".into())).unwrap(),
            MachineCheck::Adopted
        );
        assert_eq!(p.meta().machine_id.as_deref(), Some("mac-A"));
        assert_eq!(
            p.check_machine_as(Some("mac-A".into())).unwrap(),
            MachineCheck::Ok
        );
        // Copied to another Mac: refused, and the stored id is not overwritten.
        assert_eq!(
            p.check_machine_as(Some("mac-B".into())).unwrap(),
            MachineCheck::Moved
        );
        assert_eq!(p.meta().machine_id.as_deref(), Some("mac-A"));
        // An unreadable id never blocks.
        assert_eq!(p.check_machine_as(None).unwrap(), MachineCheck::Ok);
        let mut meta = p.meta();
        meta.machine_id = Some("mac-A".into());
        assert!(machine_moved_between(&meta, Some("mac-B")));
        assert!(!machine_moved_between(&meta, Some("mac-A")));
        assert!(!machine_moved_between(&meta, None));
        meta.machine_id = None;
        assert!(!machine_moved_between(&meta, Some("mac-B")));
    }

    fn machine_moved_between(meta: &ProfileMeta, current: Option<&str>) -> bool {
        matches!((meta.machine_id.as_deref(), current), (Some(a), Some(b)) if a != b)
    }

    #[test]
    fn registering_over_a_registered_profile_is_refused_unless_forced() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("default").unwrap();
        ensure_can_register(&p, false).unwrap();
        std::fs::write(p.identity_path(), br#"{"hguid":"abc"}"#).unwrap();
        let e = ensure_can_register(&p, false).unwrap_err().to_string();
        assert!(
            e.contains("already registered") && e.contains("--force"),
            "{e}"
        );
        assert!(e.contains("recover"), "{e}");
        ensure_can_register(&p, true).unwrap();
    }

    #[test]
    fn a_forced_registration_keeps_every_earlier_data_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("default").unwrap();
        let k = |bits| crypto::generate_rsa_keypair(bits).unwrap().private_key;
        let (first, second, third) = (k(1024), k(1024), k(1024));
        p.save_data_keys(std::slice::from_ref(&first)).unwrap();
        // What register_retrying does with --force: new key first, then everything in use.
        let mut all = vec![second.clone()];
        all.extend(p.data_keys().unwrap());
        p.save_data_keys(&all).unwrap();
        let mut all = vec![third.clone()];
        all.extend(p.data_keys().unwrap());
        p.save_data_keys(&all).unwrap();
        assert_eq!(p.data_keys().unwrap(), [third, second, first]);
    }

    #[test]
    fn retired_catalog_keys_round_trip_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.profile("default").unwrap();
        let (cur, o1, o2) = (
            crypto::random_bytes(32),
            crypto::random_bytes(32),
            crypto::random_bytes(32),
        );
        let key = crypto::generate_rsa_keypair(1024).unwrap().private_key;
        p.save_keys(&EnvelopeKeys {
            data_keys: vec![key],
            catalog_key: cur.clone(),
            old_catalog_keys: vec![o1.clone(), o2.clone()],
        })
        .unwrap();
        assert_eq!(p.catalog_key(), Some(cur));
        assert_eq!(p.old_catalog_keys(), [o1, o2]);
    }

    #[test]
    fn version_selectors_parse_times_and_indexes() {
        assert_eq!(
            VersionSelector::parse("0").unwrap(),
            VersionSelector::Index(0)
        );
        assert_eq!(
            VersionSelector::parse(" 2 ").unwrap(),
            VersionSelector::Index(2)
        );
        assert_eq!(
            VersionSelector::parse("1765203600").unwrap(),
            VersionSelector::UploadedAt(1_765_203_600)
        );
        assert!(VersionSelector::parse("-1").is_err());
        assert!(VersionSelector::parse("yesterday").is_err());
    }

    #[test]
    fn existing_profile_never_creates_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path());
        let e = store.existing_profile("default").unwrap_err().to_string();
        assert!(e.contains("no such backup"), "{e}");
        assert!(!dir.path().join("profiles").exists(), "nothing was created");
        Store::open(dir.path()).unwrap().profile("photos").unwrap();
        let e = store.existing_profile("default").unwrap_err().to_string();
        assert!(e.contains("backups here: photos"), "{e}");
        assert!(store.existing_profile("photos").is_ok());
        assert!(store.existing_profile("../x").is_err());
    }

    #[test]
    fn io_errors_name_the_path_and_the_action() {
        let e = std::fs::read("/definitely/not/here")
            .map_err(io_ctx(
                "cannot read the thing",
                Path::new("/definitely/not/here"),
            ))
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("cannot read the thing /definitely/not/here"),
            "{e}"
        );
        // The OS's own wording, which differs between systems.
        let os = std::fs::read("/definitely/not/here").unwrap_err();
        assert!(e.contains(&os.to_string()), "{e}");
    }
}
