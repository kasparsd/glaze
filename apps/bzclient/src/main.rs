//! bzclient — cross-platform (Windows / macOS / Linux) Backblaze personal-backup client.
//!
//! Protocol: bzkit (self-hosted backups and experimental Backblaze upload).
//! Engine: bzengine (kernel change feeds, SQLite dirty gate, parallel sealing).
//!
//! Upload passes pipeline CPU and network: a worker thread seals the next batch (parallel AES)
//! while the current one is in flight, through a 2-slot channel, so memory stays bounded to a few
//! batches regardless of how much is queued.

use bzengine::app::{
    evaluate_health, human_age, seal_pipeline, HealthCondition, HealthInputs, HealthReport,
    HEALTH_CONDITIONS,
};
use bzengine::catalog;
use bzengine::drives::DriveCache;
use bzengine::excludes::Excludes;
use bzengine::index::{Counts, Index};
use bzengine::recovery::{self, EnvelopeKeys, RecoveryKey};
use bzengine::scan::{self, ScanReport};
use bzengine::upload::{self, UploadJob, UploadOptions};
use bzkit::crypto;
use bzkit::live_client::{HostSession, LiveClient, LiveEndpoints, LiveIdentity};
use bzkit::livewire;
use bzkit::pack::{CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type AnyResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const BACKBLAZE_UPLOAD_SCOPE: &str =
    "Backblaze upload is experimental. It sends raw file slices in native envelopes. File and catalog compatibility and restore are unverified.";

#[derive(Parser)]
#[command(
    name = "bzclient",
    version,
    about = "Low-CPU Backblaze personal-backup client (Windows/macOS/Linux)"
)]
struct Cli {
    /// Local state directory (holds one subdirectory per backup prefix).
    #[arg(long, global = true, env = "BZCLIENT_DATA")]
    data: Option<PathBuf>,
    /// Backup prefix: an isolated backup (own identity, key and index) under --data,
    /// created on first use. Many prefixes can target one destination; `status --all` lists them.
    #[arg(
        long,
        global = true,
        env = "BZCLIENT_PREFIX",
        default_value = "default"
    )]
    prefix: String,
    /// Worker threads for hashing/encryption (default: all cores but one).
    #[arg(long, global = true)]
    threads: Option<usize>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sign in (password → SMS/TOTP) and register this machine as a backup host.
    Signin {
        /// Destination: your server's URL (e.g. https://backup.example.com), or `production`
        /// for Backblaze. Recorded in the prefix; defaults to the prefix's recorded server.
        #[arg(long, env = "BZCLIENT_SERVER")]
        server: Option<String>,
        #[arg(long)]
        email: String,
        /// Host name to register (default: this machine's name).
        #[arg(long)]
        host: Option<String>,
        /// Password (prefer the prompt; the env var avoids shell history).
        #[arg(long, env = "BZ_PASSWORD", hide_env_values = true)]
        password: Option<String>,
        /// Second-factor code (else prompted).
        #[arg(long, env = "BZ_CODE", hide_env_values = true)]
        code: Option<String>,
    },
    /// Reconcile the index with the filesystem (stat-only; no upload).
    Scan {
        #[command(flatten)]
        sources: Sources,
        #[command(flatten)]
        filters: Filters,
    },
    /// Scan, then upload everything new or changed. Records the paths and excludes in the
    /// prefix, so a later bare `backup` (or `backup --all`) replays them.
    /// Uploads to Backblaze are experimental.
    Backup {
        #[command(flatten)]
        sources: Sources,
        #[command(flatten)]
        filters: Filters,
        #[command(flatten)]
        upload: UploadArgs,
    },
    /// Back up, then keep backing up as files change (event-driven; idle ≈ 0 CPU).
    /// With --all, one watch loop per prefix shares the --threads budget.
    Watch {
        #[command(flatten)]
        sources: Sources,
        #[command(flatten)]
        filters: Filters,
        #[command(flatten)]
        upload: UploadArgs,
        /// Quiet period that coalesces bursts of change events.
        #[arg(long, default_value_t = 2000)]
        debounce_ms: u64,
    },
    /// Upload specific files now (no directory scan).
    Push {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        upload: UploadArgs,
    },
    /// Restore a file from a self-hosted glaze server and verify it before writing to --to.
    Restore {
        /// The file as it was backed up.
        path: PathBuf,
        /// Where to write the restored bytes (must not exist).
        #[arg(long)]
        to: PathBuf,
    },
    /// Set up (or rotate) this backup's recovery key: a new data key wrapped by a new recovery key,
    /// stored on your server with the encrypted catalog. Run once for a backup signed in before
    /// recovery existed; run again to rotate a recovery key that may have leaked.
    Recovery {
        #[command(subcommand)]
        cmd: RecoveryCmd,
    },
    /// Recover a self-hosted backup onto this machine. Sign in, pick the backup, and enter
    /// its recovery key. Rebuilds the index into an unused --prefix for `restore` and `backup`.
    Recover {
        #[arg(long, env = "BZCLIENT_SERVER")]
        server: String,
        #[arg(long)]
        email: String,
        /// The backup to recover: its name (prefix name on the old machine) or hguid.
        /// Omit when the account has only one recoverable backup.
        #[arg(long)]
        backup: Option<String>,
        #[arg(long, env = "BZ_PASSWORD", hide_env_values = true)]
        password: Option<String>,
        #[arg(long, env = "BZ_CODE", hide_env_values = true)]
        code: Option<String>,
        /// The recovery key (else prompted).
        #[arg(long, env = "BZ_RECOVERY_KEY", hide_env_values = true)]
        recovery_key: Option<String>,
    },
    /// Audit local files against the existing index without scanning or uploading.
    Verify {
        paths: Vec<PathBuf>,
        #[arg(long)]
        check_sha1: bool,
    },
    /// Show identity and index state (use --all for every prefix, --check for health conditions).
    Status {
        /// Summarize every prefix under --data, not just the active one.
        #[arg(long)]
        all: bool,
        /// Evaluate backup health conditions:
        /// exits 0 if healthy, 1 if any condition holds (printed to stderr), 2 on error.
        #[arg(long, short = 'c')]
        check: bool,
        /// Suppress normal stdout lines; only print holding conditions and errors on stderr.
        #[arg(long, short = 'q')]
        quiet: bool,
        /// Maximum age in hours since last completed upload before `stale` holds (default: 26).
        #[arg(long, default_value_t = 26)]
        max_age_hours: u64,
        /// Maximum days since a known drive was last seen.
        #[arg(long, default_value_t = 7)]
        max_drive_absence_days: u64,
        /// Run this executable with one message argument when a condition changes.
        #[arg(long, requires = "check")]
        notify_cmd: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum RecoveryCmd {
    /// Create a recovery key (rotating the data key) and upload the envelope and catalog.
    Setup,
}

/// Per-prefix metadata (`prefix.json`). The identity/key/index live beside it.
#[derive(Serialize, Deserialize, Default)]
struct PrefixMeta {
    name: String,
    created: String,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    excludes: Vec<String>,
    /// The destination this prefix signed in to (`production` or a server URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<String>,
}

/// Which paths a scan/backup/watch covers: explicit paths (recorded in the prefix), none (replay
/// the prefix's recorded paths), or `--all` (every prefix, each with its recorded paths).
#[derive(Args)]
struct Sources {
    /// Paths to cover (omit to reuse the paths recorded for this prefix).
    paths: Vec<PathBuf>,
    /// Run for every prefix under --data, each with its recorded paths and excludes.
    #[arg(long, conflicts_with_all = ["paths", "excludes"])]
    all: bool,
}

#[derive(Args)]
struct Filters {
    /// Extra exclude glob (repeatable), e.g. --exclude '**/*.iso'.
    #[arg(long = "exclude")]
    excludes: Vec<String>,
}

#[derive(Args, Clone, Copy)]
struct UploadArgs {
    /// Plan and report what would be uploaded; touch nothing remote.
    #[arg(long)]
    dry_run: bool,
    /// Batch byte budget (bz_many_files_2 body size).
    #[arg(long, default_value_t = DEFAULT_MAX_BATCH_BYTES)]
    max_batch_bytes: usize,
    /// Stop a pass after this many consecutive refused batches.
    #[arg(long, default_value_t = 3)]
    max_failures: usize,
}

struct Ctx {
    /// The --data root (holds `prefixes/<name>/` directories).
    data_root: PathBuf,
    /// The active prefix's directory (`data_root/prefixes/<prefix>`).
    root: PathBuf,
    prefix: String,
    /// One runtime shared by every prefix (`watch --all` runs a loop per prefix).
    rt: Arc<tokio::runtime::Runtime>,
    /// Serializes upload passes across prefixes: sealing already fans out over the shared
    /// --threads pool, so concurrent passes would only add memory and network contention.
    pass_lock: Arc<Mutex<()>>,
    /// Output prefix (`[name] `) when several prefixes report to one terminal.
    tag: String,
}

impl Ctx {
    fn identity_path(&self) -> PathBuf {
        self.root.join("live-identity.json")
    }
    fn key_path(&self) -> PathBuf {
        self.root.join("keys").join("pek_private.der")
    }
    fn catalog_key_path(&self) -> PathBuf {
        self.root.join("keys").join("catalog.key")
    }
    fn old_keys_dir(&self) -> PathBuf {
        self.root.join("keys").join("old")
    }
    /// The current data key, then keys retired by rotations (newest first): restore tries each.
    fn data_keys(&self) -> AnyResult<Vec<RsaPrivateKey>> {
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
    /// The catalog key, when this backup's recovery is set up.
    fn catalog_key(&self) -> Option<Vec<u8>> {
        std::fs::read(self.catalog_key_path())
            .ok()
            .filter(|k| k.len() == 32)
    }
    /// Write the keys an envelope holds: current data key, retired ones, catalog key.
    fn save_keys(&self, keys: &EnvelopeKeys) -> AnyResult<()> {
        let (current, old) = keys.data_keys.split_first().ok_or("no data key")?;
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
    fn index(&self) -> AnyResult<Index> {
        Ok(Index::open(&self.root.join("index.sqlite"))?)
    }
    fn identity(&self) -> AnyResult<LiveIdentity> {
        read_identity(&self.identity_path())
    }
    fn public_key(&self) -> AnyResult<RsaPublicKey> {
        Ok(RsaPublicKey::from(&crypto::load_private_key(
            &self.key_path(),
        )?))
    }
    fn excludes(&self, globs: &[String]) -> AnyResult<Excludes> {
        // Never back up the client's own state (any prefix under --data).
        Ok(Excludes::with_defaults(globs, &[self.data_root.as_path()])?)
    }
    fn meta_path(&self) -> PathBuf {
        self.root.join("prefix.json")
    }
    fn meta(&self) -> PrefixMeta {
        read_meta(&self.root, &self.prefix)
    }
    fn targets_backblaze(&self) -> bool {
        self.identity().map_or_else(
            |_| self.meta().server.as_deref().is_some_and(is_production),
            |id| id.endpoints.cluster_hosts,
        )
    }
    /// Resolve what to cover: explicit paths are made absolute and recorded (with their
    /// excludes) in `prefix.json`; no paths replays what was recorded.
    fn plan(&self, paths: &[PathBuf], f: &Filters, record: bool) -> AnyResult<Plan> {
        if paths.is_empty() {
            let meta = self.meta();
            if meta.sources.is_empty() {
                return Err(format!(
                    "no paths given and prefix {:?} has none recorded — pass the paths to back up",
                    self.prefix
                )
                .into());
            }
            let excludes = if f.excludes.is_empty() {
                meta.excludes
            } else {
                f.excludes.clone()
            };
            let roots = absolute(&meta.sources.iter().map(PathBuf::from).collect::<Vec<_>>())?;
            return Ok(Plan { roots, excludes });
        }
        let roots = absolute(paths)?;
        if record {
            let mut meta = self.meta();
            meta.sources = roots.iter().map(|p| p.display().to_string()).collect();
            meta.excludes.clone_from(&f.excludes);
            std::fs::write(self.meta_path(), serde_json::to_vec_pretty(&meta)?)?;
        }
        Ok(Plan {
            roots,
            excludes: f.excludes.clone(),
        })
    }
}

/// The resolved roots and exclude globs of one prefix's scan/backup/watch.
struct Plan {
    roots: Vec<PathBuf>,
    excludes: Vec<String>,
}

/// Print a line, tagged with the prefix name when several prefixes share the terminal.
macro_rules! say {
    ($ctx:expr, $($arg:tt)*) => {
        println!("{}{}", $ctx.tag, format_args!($($arg)*))
    };
}

fn main() -> ExitCode {
    // Recover has its own existing --backup selector for the remote source. Everywhere
    // else, --backup names the same local destination as --prefix.
    let backup = clap::Arg::new("local-backup")
        .long("backup")
        .value_name("NAME")
        .help("Select a local backup (alias: --prefix)");
    let matches = Cli::command()
        .arg(backup.clone())
        .mut_subcommands(|cmd| {
            if cmd.get_name() == "recover" {
                cmd
            } else {
                cmd.arg(backup.clone().global(true))
            }
        })
        .get_matches();
    let local_backup = matches
        .subcommand()
        .filter(|(name, _)| *name != "recover")
        .and_then(|(_, args)| args.get_one::<String>("local-backup"))
        .or_else(|| matches.get_one::<String>("local-backup"));
    let mut cli = Cli::from_arg_matches(&matches).unwrap_or_else(|err| err.exit());
    if let Some(name) = local_backup {
        cli.prefix.clone_from(name);
    }
    let is_status_check = matches!(cli.cmd, Cmd::Status { check: true, .. });
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            if is_status_check {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn run(cli: Cli) -> AnyResult<ExitCode> {
    // Leave a core for the user: backup is background work.
    let threads = cli.threads.unwrap_or_else(|| {
        std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1))
    });
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global()?;

    let data_root = cli.data.unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".bzclient")
    });
    if let Cmd::Verify { paths, check_sha1 } = &cli.cmd {
        return verify(&data_root, &cli.prefix, paths, *check_sha1);
    }
    std::fs::create_dir_all(&data_root)?;
    if migrate_flat_layout(&data_root)? {
        eprintln!("note: migrated existing backup state into prefixes/default");
    }

    // `status --all` reports across prefixes, so it doesn't select one.
    if let Cmd::Status {
        all: true,
        check,
        quiet,
        max_age_hours,
        max_drive_absence_days,
        notify_cmd,
    } = &cli.cmd
    {
        return status_all(
            &data_root,
            &cli.prefix,
            StatusOptions {
                check: *check,
                quiet: *quiet,
                max_age_hours: *max_age_hours,
                max_drive_absence_days: *max_drive_absence_days,
                notify_cmd: notify_cmd.as_deref(),
            },
        );
    }

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?,
    );
    let pass_lock: Arc<Mutex<()>> = Arc::default();

    // `scan|backup|watch --all` fan out over every prefix with recorded paths.
    match &cli.cmd {
        Cmd::Scan { sources, .. } | Cmd::Backup { sources, .. } | Cmd::Watch { sources, .. }
            if sources.all =>
        {
            run_all(&cli.cmd, &data_root, &rt, &pass_lock)?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }

    let ctx = open_ctx(&data_root, &cli.prefix, &rt, &pass_lock, false)?;

    match cli.cmd {
        Cmd::Signin {
            server,
            email,
            host,
            password,
            code,
        } => signin(&ctx, server, &email, host, password, code)?,
        Cmd::Restore { path, to } => restore(&ctx, &path, &to)?,
        Cmd::Recovery {
            cmd: RecoveryCmd::Setup,
        } => recovery_setup(&ctx)?,
        Cmd::Recover {
            server,
            email,
            backup,
            password,
            code,
            recovery_key,
        } => recover(
            &ctx,
            &server,
            &email,
            backup.as_deref(),
            &Answers { password, code },
            recovery_key,
        )?,
        Cmd::Scan { sources, filters } => {
            let plan = ctx.plan(&sources.paths, &filters, false)?;
            run_scan(&ctx, &plan)?;
        }
        Cmd::Backup {
            sources,
            filters,
            upload,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true)?;
            run_backup(&ctx, &plan, upload)?;
        }
        Cmd::Push { files, upload } => {
            let ix = ctx.index()?;
            let none = Excludes::new(Vec::new(), &[], &[])?; // explicit files: no exclude rules
            let r = scan::scan_paths(&ix, &absolute(&files)?, &none)?;
            print_scan(&ctx, &r);
            pass(&ctx, &ix, upload)?;
        }
        Cmd::Watch {
            sources,
            filters,
            upload,
            debounce_ms,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true)?;
            watch(&ctx, &plan, upload, debounce_ms)?;
        }
        Cmd::Status {
            all: _,
            check,
            quiet,
            max_age_hours,
            max_drive_absence_days,
            notify_cmd,
        } => {
            return status(
                &ctx,
                StatusOptions {
                    check,
                    quiet,
                    max_age_hours,
                    max_drive_absence_days,
                    notify_cmd: notify_cmd.as_deref(),
                },
            )
        }
        Cmd::Verify { .. } => unreachable!("verify runs before writable state is opened"),
    }
    Ok(ExitCode::SUCCESS)
}

fn open_ctx(
    data_root: &Path,
    prefix: &str,
    rt: &Arc<tokio::runtime::Runtime>,
    pass_lock: &Arc<Mutex<()>>,
    tagged: bool,
) -> AnyResult<Ctx> {
    let root = resolve_prefix_root(data_root, prefix)?;
    std::fs::create_dir_all(root.join("keys"))?;
    Ok(Ctx {
        data_root: data_root.to_path_buf(),
        root,
        prefix: prefix.to_string(),
        rt: Arc::clone(rt),
        pass_lock: Arc::clone(pass_lock),
        tag: if tagged {
            format!("[{prefix}] ")
        } else {
            String::new()
        },
    })
}

fn run_scan(ctx: &Ctx, plan: &Plan) -> AnyResult<()> {
    let ix = ctx.index()?;
    let r = scan::scan(&ix, &plan.roots, &ctx.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    Ok(())
}

fn run_backup(ctx: &Ctx, plan: &Plan, upload: UploadArgs) -> AnyResult<()> {
    let ix = ctx.index()?;
    let r = scan::scan(&ix, &plan.roots, &ctx.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    pass(ctx, &ix, upload)
}

// ============================================================================
// --all: every prefix with recorded paths
// ============================================================================

/// `scan|backup --all` run the prefixes one after another; `watch --all` supervises one watch
/// loop per prefix on its own thread. Prefixes without recorded paths are skipped (they were
/// never backed up). One prefix failing doesn't stop the others; the exit status reports it.
fn run_all(
    cmd: &Cmd,
    data_root: &Path,
    rt: &Arc<tokio::runtime::Runtime>,
    pass_lock: &Arc<Mutex<()>>,
) -> AnyResult<()> {
    let mut ctxs = Vec::new();
    for name in list_prefix_names(data_root)? {
        let ctx = open_ctx(data_root, &name, rt, pass_lock, true)?;
        let meta = ctx.meta();
        if meta.sources.is_empty() {
            say!(
                ctx,
                "skipped: no recorded paths (run `backup <paths>` with this prefix)"
            );
            continue;
        }
        let plan = Plan {
            roots: meta.sources.iter().map(PathBuf::from).collect(),
            excludes: meta.excludes,
        };
        ctxs.push((ctx, plan));
    }
    if ctxs.is_empty() {
        return Err("no prefix has recorded paths yet — run `backup <paths>` first".into());
    }

    let mut failed = Vec::new();
    match cmd {
        Cmd::Scan { .. } | Cmd::Backup { .. } => {
            for (ctx, mut plan) in ctxs {
                let r = absolute(&plan.roots).and_then(|roots| {
                    plan.roots = roots;
                    match cmd {
                        Cmd::Backup { upload, .. } => run_backup(&ctx, &plan, *upload),
                        _ => run_scan(&ctx, &plan),
                    }
                });
                if let Err(e) = r {
                    eprintln!("{}error: {e}", ctx.tag);
                    failed.push(ctx.prefix);
                }
            }
        }
        Cmd::Watch {
            upload,
            debounce_ms,
            ..
        } => {
            let (upload, debounce_ms) = (*upload, *debounce_ms);
            let handles: Vec<_> = ctxs
                .into_iter()
                .map(|(ctx, mut plan)| {
                    std::thread::spawn(move || {
                        let r = absolute(&plan.roots).and_then(|roots| {
                            plan.roots = roots;
                            watch(&ctx, &plan, upload, debounce_ms)
                        });
                        if let Err(e) = &r {
                            eprintln!("{}watch stopped: {e}", ctx.tag);
                        }
                        (ctx.prefix, r.is_ok())
                    })
                })
                .collect();
            for h in handles {
                match h.join() {
                    Ok((_, true)) => {}
                    Ok((name, false)) => failed.push(name),
                    Err(_) => failed.push("<panicked>".into()),
                }
            }
        }
        _ => unreachable!("run_all handles scan/backup/watch only"),
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed for prefix(es): {}", failed.join(", ")).into())
    }
}

// ============================================================================
// prefixes
// ============================================================================

/// A prefix name is one path segment of a conservative character set.
fn valid_prefix_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn prefixes_dir(data_root: &Path) -> PathBuf {
    data_root.join("prefixes")
}

/// Resolve the active prefix's directory, creating it on first use (so `--prefix <name>` is all
/// you need to start a new isolated backup). `default` is created the same way, so single-backup
/// use needs no prefix flags at all.
fn resolve_prefix_root(data_root: &Path, name: &str) -> AnyResult<PathBuf> {
    if !valid_prefix_name(name) {
        return Err(format!("invalid prefix name {name:?}").into());
    }
    let dir = prefixes_dir(data_root).join(name);
    if !dir.exists() {
        std::fs::create_dir_all(dir.join("keys"))?;
        let meta = PrefixMeta {
            name: name.to_string(),
            created: chrono::Utc::now().to_rfc3339(),
            ..Default::default()
        };
        std::fs::write(dir.join("prefix.json"), serde_json::to_vec_pretty(&meta)?)?;
    }
    Ok(dir)
}

/// Read `prefix.json`, tolerating a missing or unreadable file (treated as fresh metadata).
fn read_meta(dir: &Path, name: &str) -> PrefixMeta {
    std::fs::read(dir.join("prefix.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| PrefixMeta {
            name: name.to_string(),
            ..Default::default()
        })
}

fn list_prefix_names(data_root: &Path) -> AnyResult<Vec<String>> {
    let dir = prefixes_dir(data_root);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(n) = entry.file_name().to_str().filter(|n| valid_prefix_name(n)) {
                names.push(n.to_string());
            }
        }
    }
    names.sort();
    Ok(names)
}

fn read_identity(path: &Path) -> AnyResult<LiveIdentity> {
    let bytes = std::fs::read(path)
        .map_err(|_| "not registered — run `bzclient signin --email …` first")?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `status --all`: one line per prefix under --data (replaces a separate list command).
/// With `--check`, evaluate health conditions for every prefix (or hold `unregistered` when
/// no prefixes exist) and exit 1 if any prefix has holding conditions.
fn verify(data: &Path, prefix: &str, paths: &[PathBuf], check_sha1: bool) -> AnyResult<ExitCode> {
    if !valid_prefix_name(prefix) {
        return Err(format!("invalid prefix name {prefix:?}").into());
    }
    let dir = prefixes_dir(data).join(prefix);
    // Read pre-prefix installations without migrating them.
    let dir = if prefix == "default" && !dir.exists() && data.join("index.sqlite").is_file() {
        data.to_path_buf()
    } else {
        dir
    };
    let meta = read_meta(&dir, prefix);
    let paths = if paths.is_empty() {
        meta.sources.iter().map(PathBuf::from).collect()
    } else {
        paths.to_vec()
    };
    if paths.is_empty() {
        return Err("no paths given and backup has no recorded sources".into());
    }
    let ix = Index::open_read_only(&dir.join("index.sqlite"))?;
    let excludes = Excludes::with_defaults(&meta.excludes, &[data])?;
    let r = bzengine::verify::verify(&ix, &absolute(&paths)?, &excludes, check_sha1)?;
    println!(
        "verified: {}; pending: {}; rejected: {}; untracked: {}; modified: {}; excluded: {}; unreadable: {}",
        r.verified, r.pending, r.rejected, r.untracked, r.modified, r.excluded, r.unreadable
    );
    Ok(if r.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

#[derive(Clone, Copy)]
struct StatusOptions<'a> {
    check: bool,
    quiet: bool,
    max_age_hours: u64,
    max_drive_absence_days: u64,
    notify_cmd: Option<&'a Path>,
}

fn status_all(data_root: &Path, active: &str, options: StatusOptions<'_>) -> AnyResult<ExitCode> {
    let StatusOptions { check, quiet, .. } = options;
    let names = list_prefix_names(data_root)?;
    if names.is_empty() {
        if check {
            let holds = vec![(
                "unregistered",
                "no prefixes under this --data root yet — run `bzclient signin`".to_string(),
            )];
            print_holds("", &holds);
            return Ok(ExitCode::from(1));
        }
        println!("no prefixes yet — run a command with --prefix <name> (or just `backup`)");
        return Ok(ExitCode::SUCCESS);
    }
    let mut any_holds = false;
    for n in &names {
        let dir = prefixes_dir(data_root).join(n);
        let identity_path = dir.join("live-identity.json");
        let identity = read_identity(&identity_path);
        let registered = identity.is_ok();
        let meta = read_meta(&dir, n);
        let backblaze = identity.as_ref().map_or_else(
            |_| meta.server.as_deref().is_some_and(is_production),
            |id| id.endpoints.cluster_hosts,
        );
        let completed = upload_completion_label(backblaze);
        let mark = if n == active { "*" } else { " " };
        let counts = Index::open(&dir.join("index.sqlite"))
            .and_then(|ix| upload_counts(&ix, backblaze))
            .map(|c| {
                format!(
                    "{} files, {} {completed}, {} pending",
                    c.total, c.uploaded, c.pending
                )
            })
            .unwrap_or_else(|_| "no index".into());
        let paths = match meta.sources.len() {
            0 => "no recorded paths".to_string(),
            1 => "1 path".to_string(),
            k => format!("{k} paths"),
        };
        if !quiet {
            println!(
                "{mark} {n}  ({}; {counts}; {paths})",
                if registered {
                    "registered"
                } else {
                    "not registered"
                }
            );
        }
        if check {
            let ix = Index::open(&dir.join("index.sqlite"))?;
            let report = health_report(
                &ix,
                &dir,
                &meta,
                backblaze,
                identity_path.exists(),
                registered,
                options,
            )?;
            let holds = report.conditions;
            notify_transitions(options.notify_cmd, &dir, n, &holds)?;
            if !holds.is_empty() {
                any_holds = true;
                print_holds(&format!("[{n}] "), &holds);
            }
        }
    }
    Ok(if check && any_holds {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

/// Move a pre-prefix flat layout (`<data>/{live-identity.json,index.sqlite,keys/}`) into
/// `prefixes/default/`, once. Returns whether anything was moved.
fn migrate_flat_layout(data_root: &Path) -> std::io::Result<bool> {
    let prefixes = prefixes_dir(data_root);
    if prefixes.exists() {
        return Ok(false); // already on the prefix layout (or nothing to do)
    }
    let keys = data_root.join("keys");
    let flat_files = [
        "live-identity.json",
        "index.sqlite",
        "index.sqlite-wal",
        "index.sqlite-shm",
        "prefix.json",
    ];
    let has_flat = keys.exists() || flat_files.iter().any(|f| data_root.join(f).exists());
    if !has_flat {
        return Ok(false);
    }
    let dst = prefixes.join("default");
    std::fs::create_dir_all(&dst)?;
    for f in flat_files {
        let src = data_root.join(f);
        if src.exists() {
            std::fs::rename(&src, dst.join(f))?;
        }
    }
    if keys.exists() {
        std::fs::rename(&keys, dst.join("keys"))?;
    }
    Ok(true)
}

fn absolute(paths: &[PathBuf]) -> AnyResult<Vec<PathBuf>> {
    paths
        .iter()
        .map(|p| {
            if !p.exists() {
                return Err(format!("{}: no such file or directory", p.display()).into());
            }
            Ok(std::path::absolute(p)?)
        })
        .collect()
}

fn print_scan(ctx: &Ctx, r: &ScanReport) {
    say!(
        ctx,
        "scan: {} files — {} unchanged, {} new/changed, {} awaiting upload, {} touched (content same), {} excluded",
        r.seen, r.clean, r.queued, r.still_pending, r.touched, r.excluded
    );
    if r.non_utf8 > 0 {
        say!(ctx, "  skipped {} non-UTF-8 path(s)", r.non_utf8);
    }
    for e in r.errors.iter().take(5) {
        say!(ctx, "  warning: {e}");
    }
    if r.errors.len() > 5 {
        say!(ctx, "  … and {} more warnings", r.errors.len() - 5);
    }
}

// ============================================================================
// signin
// ============================================================================

fn signin(
    ctx: &Ctx,
    server: Option<String>,
    email: &str,
    host: Option<String>,
    password: Option<String>,
    code: Option<String>,
) -> AnyResult<()> {
    // Resolve the destination first: fail fast, before generating keys.
    let server = server
        .filter(|s| !s.is_empty()) // an empty BZCLIENT_SERVER means "not set"
        .or_else(|| ctx.meta().server)
        .ok_or(
            "no destination — pass --server <url> (your server) or --server production (Backblaze)",
        )?;
    let endpoints = LiveEndpoints::from_destination(&server)?;
    let host = host.unwrap_or_else(|| {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "bzclient".into())
    });
    // Client-generated identity: 24-hex hguid and 12-hex machine id.
    let hguid = livewire::generate_hguid();
    let machine_id12 = hex::encode(crypto::random_bytes(6));
    // The protocol escrows an RSA private key with the server at registration. On your own server
    // that escrow key E unlocks nothing: file keys are sealed to a separate data key D, which the
    // server only ever sees wrapped by the recovery key (docs/approach/recovery.md). The native
    // default-account envelope uses the RSA key registered with Backblaze.
    let production = is_production(&server);
    let escrow = crypto::generate_rsa_keypair(2048)?.private_key;
    let pem = crypto::export_private_key_pkcs1_pem(&escrow)?;
    let data_key = if production {
        escrow
    } else {
        crypto::generate_rsa_keypair(2048)?.private_key
    };

    let mut live = LiveClient::new(endpoints, None)?;
    let answers = Answers { password, code };
    let id = ctx.rt.block_on(async {
        let session = live.sign_in(email, &host, |c| answers.answer(c)).await?;
        live.register_host(&session, &pem, &hguid, &machine_id12)
            .await
    })?;

    crypto::save_private_key(&data_key, &ctx.key_path())?;
    crypto::write_private_file(&ctx.identity_path(), &serde_json::to_vec_pretty(&id)?)?;
    let mut meta = ctx.meta();
    meta.server = Some(server.clone());
    std::fs::write(ctx.meta_path(), serde_json::to_vec_pretty(&meta)?)?;
    println!(
        "registered with {server}: account={} cluster={} hguid={} license={}",
        id.account_id,
        id.cluster_num,
        id.hguid,
        id.license.as_deref().unwrap_or("-")
    );
    println!("prefix {:?}: state in {}", ctx.prefix, ctx.root.display());
    if production {
        println!(
            "{BACKBLAZE_UPLOAD_SCOPE} `bzclient restore` requires a self-hosted glaze server."
        );
        return Ok(());
    }
    let keys = EnvelopeKeys {
        data_keys: vec![data_key],
        catalog_key: crypto::random_bytes(32),
    };
    match setup_envelope(ctx, &live, &keys) {
        Ok(rk) => print_recovery_key(&rk),
        Err(e) => println!(
            "warning: recovery not set up ({e}); run `bzclient recovery setup` once the server\n  \
             supports it. Until then this backup can be restored only from this machine."
        ),
    }
    Ok(())
}

/// Answers for the sign-in challenge loop: flags/env first, else prompts.
struct Answers {
    password: Option<String>,
    code: Option<String>,
}

impl Answers {
    fn answer(&self, challenge: &str) -> bzkit::Result<String> {
        let ans = if challenge == "password" {
            self.password
                .clone()
                .map_or_else(|| rpassword::prompt_password("password: "), Ok)
        } else {
            self.code
                .clone()
                .map_or_else(|| prompt(&format!("{challenge} code: ")), Ok)
        };
        ans.map_err(|e| bzkit::BzError::Api(format!("read input: {e}")))
    }
}

fn is_production(server: &str) -> bool {
    server == "production" || server.starts_with("production:")
}

// ============================================================================
// recovery
// ============================================================================

/// Generate a recovery key, upload the envelope for `keys`, then save the keys locally (only once
/// the server holds the envelope, so local state never claims a recovery the server lacks).
fn setup_envelope(ctx: &Ctx, live: &LiveClient, keys: &EnvelopeKeys) -> AnyResult<RecoveryKey> {
    let id = live.identity.as_ref().ok_or("not registered")?;
    let rk = RecoveryKey::generate();
    let envelope = recovery::seal_envelope(&rk, &id.hguid, keys)?;
    ctx.rt.block_on(async {
        let hs = live.sync_host_info("1234", "none", false).await?;
        live.put_blob(&hs, "envelope", envelope).await
    })?;
    ctx.save_keys(keys)?;
    Ok(rk)
}

fn print_recovery_key(rk: &RecoveryKey) {
    println!(
        "\nrecovery key (shown once — store it in your password manager or on paper):\n\n    {}\n\n\
         With your sign-in, it restores this backup on a new machine (`bzclient recover`).\n\
         Your server can't read your files without it; if you lose it and this machine, the\n\
         backup is unrecoverable.\n",
        rk.display()
    );
}

/// `recovery setup`: new recovery key and new data key; retired data keys stay in the envelope so
/// earlier versions remain restorable. A backup signed in before recovery existed escrowed its
/// data key with the server; after this, new versions are sealed to a key the server never sees.
fn recovery_setup(ctx: &Ctx) -> AnyResult<()> {
    let id = ctx.identity()?;
    if id.endpoints.cluster_hosts {
        return Err("recovery setup requires a self-hosted glaze server".into());
    }
    let mut data_keys = vec![crypto::generate_rsa_keypair(2048)?.private_key];
    data_keys.extend(ctx.data_keys()?);
    let keys = EnvelopeKeys {
        data_keys,
        catalog_key: ctx
            .catalog_key()
            .unwrap_or_else(|| crypto::random_bytes(32)),
    };
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let rk = setup_envelope(ctx, &live, &keys)?;
    let ix = ctx.index()?;
    ctx.rt.block_on(async {
        let hs = live.sync_host_info("1234", "none", false).await?;
        upload_catalog(ctx, &ix, &live, &hs).await
    })?;
    print_recovery_key(&rk);
    println!(
        "data key rotated: new versions use the new key; {} earlier key(s) kept for older versions",
        keys.data_keys.len() - 1
    );
    Ok(())
}

/// Upload every drive's catalog segment, then the plaintext `meta` blob. Returns the file count.
async fn upload_catalog(
    ctx: &Ctx,
    ix: &Index,
    live: &LiveClient,
    hs: &HostSession,
) -> AnyResult<usize> {
    let key = ctx.catalog_key().ok_or("recovery not set up")?;
    let hguid = &live.identity.as_ref().ok_or("not registered")?.hguid;
    let segments = catalog::build(ix, &mut DriveCache::default())?;
    let mut files = 0;
    for seg in &segments {
        live.put_blob(hs, &seg.blob_name(), catalog::seal(&key, hguid, seg)?)
            .await?;
        files += seg.files.len();
    }
    live.put_blob(hs, "meta", catalog::meta_json(&ctx.prefix, &segments)?)
        .await?;
    Ok(files)
}

/// `recover`: rebuild a backup's local state on this machine from the server.
fn recover(
    ctx: &Ctx,
    server: &str,
    email: &str,
    backup: Option<&str>,
    answers: &Answers,
    recovery_key: Option<String>,
) -> AnyResult<()> {
    if ctx.identity_path().exists() {
        return Err(format!(
            "prefix {:?} already holds a backup — recover into a new one with --prefix <name>",
            ctx.prefix
        )
        .into());
    }
    if is_production(server) {
        return Err("recovery requires a self-hosted glaze server".into());
    }
    let endpoints = LiveEndpoints::from_destination(server)?;
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "bzclient".into());
    let mut live = LiveClient::new(endpoints.clone(), None)?;
    let (session, hosts) = ctx.rt.block_on(async {
        let s = live.sign_in(email, &host, |c| answers.answer(c)).await?;
        let hosts = live.list_hosts(&s).await?;
        bzkit::Result::Ok((s, hosts))
    })?;
    let name_of = |h: &serde_json::Value| h["meta"]["name"].as_str().unwrap_or("").to_string();
    let recoverable: Vec<&serde_json::Value> = hosts
        .iter()
        .filter(|h| h["hasEnvelope"].as_bool() == Some(true))
        .collect();
    let chosen: Vec<&serde_json::Value> = match backup {
        Some(b) => recoverable
            .iter()
            .copied()
            .filter(|h| h["hguid"].as_str() == Some(b) || name_of(h) == b)
            .collect(),
        None => recoverable.clone(),
    };
    let host_rec = match chosen.as_slice() {
        [one] => *one,
        _ => {
            println!("backups on this account:");
            for h in &hosts {
                println!(
                    "  {}  name={:?} last backup={} {}",
                    h["hguid"].as_str().unwrap_or("?"),
                    name_of(h),
                    h["lastSync"].as_str().unwrap_or("never"),
                    if h["hasEnvelope"].as_bool() == Some(true) {
                        "recoverable"
                    } else {
                        "(no recovery key set up)"
                    }
                );
            }
            return Err(if chosen.is_empty() {
                "no matching recoverable backup".into()
            } else {
                "several backups match — pick one with --backup <name|hguid>".into()
            });
        }
    };
    let profile = session
        .account_profile
        .clone()
        .ok_or("no account profile")?;
    let id = LiveIdentity {
        account_id: profile.account_id,
        cluster_num: profile.cluster_num,
        hguid: host_rec["hguid"]
            .as_str()
            .ok_or("host without hguid")?
            .into(),
        nqhost: host_rec["nqhost"].as_str().unwrap_or_default().into(),
        auth_token: session.auth_token.clone(),
        client_token: session.client_token.clone(),
        license: None,
        endpoints,
    };
    live.identity = Some(id.clone());
    let hguid = id.hguid.clone();

    let (envelope, hs) = ctx.rt.block_on(async {
        let hs = live.sync_host_info("1234", "none", false).await?;
        let env = live.get_blob(&hs, "envelope").await?;
        bzkit::Result::Ok((env, hs))
    })?;
    let envelope = envelope.ok_or("this backup has no recovery envelope")?;
    let rk = match recovery_key {
        Some(k) => k,
        None => rpassword::prompt_password("recovery key: ")?,
    };
    let keys = recovery::open_envelope(&RecoveryKey::parse(&rk)?, &hguid, &envelope)?;

    // Rebuild the index from every drive's catalog segment.
    let segments = ctx.rt.block_on(async {
        let mut out = Vec::new();
        for name in live.list_blobs(&hs).await? {
            if let Some(drive_id) = name.strip_prefix("catalog/") {
                let blob = live
                    .get_blob(&hs, &name)
                    .await?
                    .ok_or_else(|| bzkit::BzError::Api(format!("{name} vanished")))?;
                out.push((drive_id.to_string(), blob));
            }
        }
        bzkit::Result::Ok(out)
    })?;
    let ix = ctx.index()?;
    let mut files = 0;
    for (drive_id, blob) in &segments {
        let seg = catalog::open(&keys.catalog_key, &hguid, drive_id, blob)?;
        files += catalog::import(&ix, &seg)?;
        say!(
            ctx,
            "drive {} ({}): {} file(s)",
            seg.drive.label,
            seg.drive.root,
            seg.files.len()
        );
    }

    ctx.save_keys(&keys)?;
    crypto::write_private_file(&ctx.identity_path(), &serde_json::to_vec_pretty(&id)?)?;
    let mut meta = ctx.meta();
    meta.server = Some(server.to_string());
    std::fs::write(ctx.meta_path(), serde_json::to_vec_pretty(&meta)?)?;
    say!(
        ctx,
        "recovered backup {hguid} into prefix {:?}: {files} file(s) across {} drive(s).\n  \
         `bzclient restore <path> --to <dest>` restores files; `bzclient backup <paths>` continues\n  \
         this backup from this machine.",
        ctx.prefix,
        segments.len()
    );
    Ok(())
}

fn prompt(q: &str) -> std::io::Result<String> {
    use std::io::Write;
    print!("{q}");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(s.trim().to_string())
}

// ============================================================================
// upload pass
// ============================================================================

#[derive(Default)]
struct PassReport {
    batches_ok: usize,
    batches_refused: usize,
    bytes: u64,
    changed: usize,
    stopped_early: bool,
    last_error: Option<String>,
    catalog_files: Option<usize>,
    catalog_error: Option<String>,
}

fn upload_completion_label(backblaze: bool) -> &'static str {
    if backblaze {
        "accepted by upload service"
    } else {
        "uploaded"
    }
}

fn upload_counts(index: &Index, backblaze: bool) -> bzengine::Result<Counts> {
    if backblaze {
        index.counts_backblaze()
    } else {
        index.counts()
    }
}

fn pass(ctx: &Ctx, ix: &Index, args: UploadArgs) -> AnyResult<()> {
    let opts = UploadOptions {
        chunk_plaintext: CHUNK_PLAINTEXT_DEFAULT,
        max_batch_bytes: args.max_batch_bytes,
    };
    // One pass at a time across prefixes (see `Ctx::pass_lock`); a poisoned lock is harmless.
    let _guard = ctx
        .pass_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if args.dry_run {
        let backblaze = ctx.targets_backblaze();
        let (p, bound) = if backblaze {
            say!(ctx, "{BACKBLAZE_UPLOAD_SCOPE}");
            (upload::preview_backblaze(ix, &opts)?, "at most ")
        } else {
            (upload::preview(ix, &opts)?, "")
        };
        say!(
            ctx,
            "dry run: would upload {} file(s), {} bytes → {} chunk(s) in {} batch(es), {bound}{} bytes on the wire",
            p.files, p.plaintext_bytes, p.chunks, p.batches, p.wire_bytes
        );
        return Ok(());
    }
    let id = ctx.identity()?;
    let backblaze = id.endpoints.cluster_hosts;
    if backblaze {
        say!(ctx, "{BACKBLAZE_UPLOAD_SCOPE}");
    }
    let r = ctx
        .rt
        .block_on(upload_pass(ctx, ix, id, opts, args.max_failures))?;
    let c = upload_counts(ix, backblaze)?;
    let accepted = if backblaze {
        "files recorded as accepted by the upload service"
    } else {
        "files backed up"
    };
    if r.batches_ok + r.batches_refused == 0 && r.changed == 0 {
        say!(ctx, "upload: nothing to do ({} {accepted})", c.uploaded);
        return Ok(());
    }
    let completed = upload_completion_label(backblaze);
    say!(
        ctx,
        "upload: {} batch(es) accepted ({} bytes), {} refused; index: {} {completed}, {} pending, {} rejected",
        r.batches_ok, r.bytes, r.batches_refused, c.uploaded, c.pending, c.rejected
    );
    if let Some(n) = r.catalog_files {
        say!(ctx, "  catalog: {n} file(s) recoverable");
    }
    if let Some(e) = &r.catalog_error {
        say!(
            ctx,
            "  warning: catalog upload failed ({e}); retried after the next pass"
        );
    }
    if r.changed > 0 {
        say!(
            ctx,
            "  {} file(s) changed during upload; queued for the next pass",
            r.changed
        );
    }
    if let Some(e) = &r.last_error {
        say!(ctx, "  last refusal: {e}");
        if e.contains("interrupted") {
            say!(
                ctx,
                "  note: the pod refuses a batch (\"interrupted\") when its framing, a SHA-1, a JAMCRC\n  \
                 trailer, or a payload's 0x71 terminator is wrong (docs/protocol/spec.md). Refused\n  \
                 files stay queued and are retried on the next pass."
            );
        }
    }
    if r.stopped_early {
        say!(
            ctx,
            "  stopped after {} consecutive refusals (--max-failures)",
            args.max_failures
        );
    }
    Ok(())
}

async fn upload_pass(
    ctx: &Ctx,
    ix: &Index,
    id: LiveIdentity,
    opts: UploadOptions,
    max_failures: usize,
) -> AnyResult<PassReport> {
    let mut report = PassReport::default();
    let public_key = ctx.public_key()?;
    let backblaze = id.endpoints.cluster_hosts;
    let plan = if backblaze {
        UploadJob::plan_backblaze
    } else {
        UploadJob::plan
    };
    let Some(job) = plan(ix, &id.hguid, &public_key, &opts)? else {
        return Ok(report);
    };
    let hguid = id.hguid.clone();

    // A fresh write token per pass (cheap: hguid-authenticated, no 2FA).
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    let targets = live.get_upload_targets(&hs, 4).await?;
    if targets.is_empty() {
        return Err("get_b1_upload_urls returned no targets".into());
    }

    // Producer: seal batches on a worker thread, at most 2 ahead of the uploader.
    let failed: Arc<Mutex<HashSet<usize>>> = Arc::default();
    let (mut rx, producer) = seal_pipeline(job, Arc::clone(&failed));

    let upload_result: AnyResult<()> = async {
        let mut consecutive = 0;
        while let Some(sealed) = rx.recv().await {
            let sealed = sealed?;
            report.changed += sealed.changed.len();
            if sealed.is_empty() {
                continue;
            }
            let when = chrono::Utc::now();
            let result = live
                .upload_batch_of_files(&hs, &targets, |t| {
                    livewire::encode_bzmany2(
                        &livewire::fguid(&hguid, 0, &t.cvt, when)?,
                        &sealed.entries,
                    )
                })
                .await;
            match result {
                Ok(t) => {
                    let fguid = livewire::fguid(&hguid, 0, &t.cvt, when)?;
                    let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                    upload::commit_batch(ix, &sealed, &fguid, &t.cvt, &failed_now)?;
                    report.batches_ok += 1;
                    report.bytes += sealed.wire_len() as u64;
                    consecutive = 0;
                }
                Err(e) => {
                    let reason: String = e.to_string().chars().take(300).collect();
                    let sources = upload::reject_batch(ix, &sealed, &reason)?;
                    if let Ok(mut f) = failed.lock() {
                        f.extend(sources);
                    }
                    report.batches_refused += 1;
                    report.last_error = Some(reason);
                    consecutive += 1;
                    if consecutive >= max_failures {
                        report.stopped_early = true;
                        break;
                    }
                }
            }
        }
        Ok(())
    }
    .await;
    drop(rx);
    producer.join().map_err(|_| "sealer thread panicked")?;
    upload_result?;
    if !backblaze && report.batches_ok > 0 && ctx.catalog_key().is_some() {
        // Keep the server's catalog current, so this backup stays recoverable. A failure here
        // doesn't fail the pass: the files are uploaded, and the next pass retries.
        match upload_catalog(ctx, ix, &live, &hs).await {
            Ok(n) => report.catalog_files = Some(n),
            Err(e) => report.catalog_error = Some(e.to_string()),
        }
    }
    Ok(report)
}

// ============================================================================
// watch / status
// ============================================================================

fn watch(ctx: &Ctx, plan: &Plan, args: UploadArgs, debounce_ms: u64) -> AnyResult<()> {
    let ix = ctx.index()?;
    let excludes = ctx.excludes(&plan.excludes)?;
    let roots = &plan.roots;
    print_scan(ctx, &scan::scan(&ix, roots, &excludes)?);
    pass(ctx, &ix, args)?;
    say!(
        ctx,
        "watching {} — Ctrl-C to stop",
        roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    bzengine::watch::watch(roots, Duration::from_millis(debounce_ms), |paths| {
        let r = scan::scan_paths(&ix, &paths, &excludes)?;
        if r.queued > 0 {
            say!(ctx, "{} change(s) queued", r.queued);
            if let Err(e) = pass(ctx, &ix, args) {
                // Keep watching through transient failures (network down, token refresh, …).
                eprintln!(
                    "{}upload pass failed: {e}; will retry on the next change",
                    ctx.tag
                );
            }
        }
        Ok(true)
    })?;
    Ok(())
}

// ============================================================================
// restore
// ============================================================================

/// Restore `path`'s last uploaded version from a self-hosted server. Needs this prefix's local
/// index (it holds the sealed per-file keys) and private key. Every chunk's SHA-1 and JAMCRC and
/// the whole file's SHA-1 are verified before the output is moved into place.
fn restore(ctx: &Ctx, path: &Path, to: &Path) -> AnyResult<()> {
    if ctx.targets_backblaze() {
        return Err("restore is unsupported for Backblaze destinations. Use a self-hosted glaze server with this command.".into());
    }
    if to.exists() {
        return Err(format!("{}: already exists", to.display()).into());
    }
    let key = std::path::absolute(path)?;
    let key = key.to_str().ok_or("non-UTF-8 path")?;
    let ix = ctx.index()?;
    let keys = ctx.data_keys()?;
    let live = LiveClient::new(LiveEndpoints::default(), Some(ctx.identity()?))?;
    let hs = ctx
        .rt
        .block_on(live.sync_host_info("1234", "none", false))?;

    let tmp = to.with_extension("bzclient-partial");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let r = upload::restore_file(
        &ix,
        key,
        &keys,
        |c| {
            ctx.rt
                .block_on(live.fetch_chunk(&hs, c.file_id))
                .map_err(|e| bzengine::Error::Other(e.to_string()))
        },
        &mut out,
    )
    .map_err(|e| e.to_string())
    .and_then(|n| {
        use std::io::Write;
        out.flush().map_err(|e| e.to_string())?;
        Ok(n)
    });
    drop(out);
    match r {
        Ok(n) => {
            std::fs::rename(&tmp, to)?;
            say!(
                ctx,
                "restored {key} → {} ({n} bytes, verified)",
                to.display()
            );
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e.into())
        }
    }
}

/// Print holding conditions to stderr in the `status --check` format, with an optional
/// per-prefix tag (`status --all --check`).
fn print_holds(tag: &str, holds: &[(&'static str, String)]) {
    for (cond, detail) in holds {
        eprintln!("{tag}{:<13} {}: {detail}", cond, cond.to_ascii_uppercase());
    }
    let names: Vec<&str> = holds.iter().map(|(c, _)| *c).collect();
    eprintln!(
        "{tag}!!! {} condition(s) hold: {} [exit 1]",
        holds.len(),
        names.join(" ")
    );
}

fn health_report(
    ix: &Index,
    dir: &Path,
    meta: &PrefixMeta,
    backblaze: bool,
    identity_exists: bool,
    registered: bool,
    options: StatusOptions<'_>,
) -> AnyResult<HealthReport> {
    let recovery_ready =
        std::fs::read(dir.join("keys/catalog.key")).is_ok_and(|key| key.len() == 32);
    Ok(evaluate_health(
        ix,
        HealthInputs {
            backblaze,
            registered,
            missing_recovery: identity_exists && !backblaze && !recovery_ready,
            sources: &meta.sources,
            max_age_hours: options.max_age_hours,
            max_drive_absence_days: options.max_drive_absence_days,
            now: chrono::Utc::now().timestamp(),
        },
    )?)
}

fn notify_transitions(
    command: Option<&Path>,
    dir: &Path,
    prefix: &str,
    holds: &[HealthCondition],
) -> AnyResult<()> {
    let Some(command) = command else {
        return Ok(());
    };
    // Serialize a prefix's notifications across concurrent status invocations. The OS
    // releases the lock even if a process exits between running the hook and storing it.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("notify.lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    for name in HEALTH_CONDITIONS {
        let marker = dir.join(format!("sent.{name}"));
        let previous = match std::fs::read_to_string(&marker) {
            Ok(detail) => Some(detail),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(err) => return Err(err.into()),
        };
        let current = holds.iter().find(|(condition, _)| condition == name);
        let label = name.to_ascii_uppercase();
        let message = match (current, previous) {
            (Some((_, detail)), None) => format!("{prefix}: {label} -- {detail}"),
            (None, Some(detail)) => format!("{prefix}: RESOLVED: {label} (was: {detail})"),
            _ => continue,
        };
        let status = std::process::Command::new(command).arg(message).status()?;
        if status.success() {
            if let Some((_, detail)) = current {
                crypto::write_private_file(&marker, detail.as_bytes())?;
            } else {
                std::fs::remove_file(marker)?;
            }
        } else {
            eprintln!("notification hook exited with {status} for {prefix}/{name}");
        }
    }
    Ok(())
}

fn status(ctx: &Ctx, options: StatusOptions<'_>) -> AnyResult<ExitCode> {
    let StatusOptions { check, quiet, .. } = options;
    let out = |line: &str| {
        if !quiet {
            println!("{line}");
        }
    };
    let backblaze = ctx.targets_backblaze();
    let registered = ctx.identity().is_ok();
    let ix = ctx.index()?;
    let meta = ctx.meta();
    let report = health_report(
        &ix,
        &ctx.root,
        &meta,
        backblaze,
        ctx.identity_path().exists(),
        registered,
        options,
    )?;
    let holds = report.conditions;
    match ctx.identity() {
        Ok(id) => out(&format!(
            "host: account={} cluster={} hguid={} server={}",
            id.account_id,
            id.cluster_num,
            id.hguid,
            ctx.meta().server.unwrap_or_else(|| "?".into())
        )),
        Err(_) => {
            out("host: not registered (run `bzclient signin`)");
        }
    }
    if ctx.identity_path().exists() {
        let state = if backblaze {
            "unsupported (Backblaze destination)"
        } else if ctx.catalog_key().is_some() {
            "ready"
        } else {
            "not set up — run `bzclient recovery setup` (this backup's data key is escrowed with the server)"
        };
        out(&format!("recovery: {state}"));
    }
    match report.last_backup_at {
        Some(ts) => {
            let age = (chrono::Utc::now().timestamp() - ts).max(0);
            let when = chrono::DateTime::from_timestamp(ts, 0).map_or_else(
                || ts.to_string(),
                |dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            );
            out(&format!("last backup: {when} ({} ago)", human_age(age)));
        }
        None => {
            if check {
                out("last backup: none recorded");
            }
        }
    }
    let c = report.counts;
    let completed = upload_completion_label(backblaze);
    let chunks = if backblaze {
        "chunks recorded"
    } else {
        "chunks stored"
    };
    out(&format!(
        "index: {} files — {} {completed}, {} pending, {} rejected; {} {chunks}",
        c.total, c.uploaded, c.pending, c.rejected, c.chunks
    ));
    for (p, why) in ix.rejected(10)? {
        out(&format!("  rejected: {p} — {why}"));
    }
    let (unreadable_count, unreadable_sample) = ix.unreadable(10)?;
    if unreadable_count > 0 {
        out(&format!("unreadable: {unreadable_count} file(s) skipped"));
        for (p, why) in &unreadable_sample {
            out(&format!("  unreadable: {p} — {why}"));
        }
    }
    out(&format!(
        "prefix: {} (state: {})",
        ctx.prefix,
        ctx.root.display()
    ));
    if !meta.sources.is_empty() {
        out(&format!("sources: {}", meta.sources.join(", ")));
    }
    for stored in report.drives {
        out(&format!(
            "drive: {} ({}, {}; seen {} ago)",
            stored.drive.label,
            stored.drive.root.display(),
            stored.drive.id,
            human_age(
                chrono::Utc::now()
                    .timestamp()
                    .saturating_sub(stored.last_seen)
            )
        ));
    }
    if !meta.excludes.is_empty() {
        out(&format!("excludes: {}", meta.excludes.join(", ")));
    }
    if check {
        notify_transitions(options.notify_cmd, &ctx.root, &ctx.prefix, &holds)?;
    }
    if check && !holds.is_empty() {
        print_holds("", &holds);
        return Ok(ExitCode::from(1));
    }
    Ok(ExitCode::SUCCESS)
}
