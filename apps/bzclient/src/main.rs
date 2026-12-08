//! bzclient — cross-platform (Windows / macOS / Linux) Backblaze personal-backup client.
//!
//! Protocol: bzkit (capture-validated `bz_many_files_2` / `bzff32x`, production flow).
//! Engine: bzengine (kernel change feeds, SQLite dirty gate, parallel sealing).
//!
//! Upload passes pipeline CPU and network: a worker thread seals the next batch (parallel AES)
//! while the current one is in flight, through a 2-slot channel, so memory stays bounded to a few
//! batches regardless of how much is queued.

use bzengine::excludes::Excludes;
use bzengine::index::Index;
use bzengine::scan::{self, ScanReport};
use bzengine::upload::{self, SealedBatch, UploadJob, UploadOptions};
use bzkit::crypto;
use bzkit::live_client::{LiveClient, LiveEndpoints, LiveIdentity};
use bzkit::livewire;
use bzkit::pack::{CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES};
use clap::{Args, Parser, Subcommand};
use rsa::RsaPublicKey;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type AnyResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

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
    /// Backup prefix: an isolated backup (own identity, key and index) under --data.
    /// Many prefixes can target one destination; see `bzclient prefix`.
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
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        filters: Filters,
    },
    /// Scan, then upload everything new or changed.
    Backup {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        filters: Filters,
        #[command(flatten)]
        upload: UploadArgs,
    },
    /// Back up, then keep backing up as files change (event-driven; idle ≈ 0 CPU).
    Watch {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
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
    /// Show identity and index state.
    Status,
    /// Manage backup prefixes (isolated backups under --data).
    #[command(subcommand)]
    Prefix(PrefixCmd),
}

#[derive(Subcommand)]
enum PrefixCmd {
    /// Create a new prefix (own identity, key and index).
    Add {
        /// Prefix name (letters, digits, '.', '_', '-').
        name: String,
        /// Default source path to record for this prefix (repeatable).
        #[arg(long = "source")]
        sources: Vec<PathBuf>,
        /// Default exclude glob to record for this prefix (repeatable).
        #[arg(long = "exclude")]
        excludes: Vec<String>,
    },
    /// List prefixes under --data.
    List,
    /// Show one prefix's identity, sources and index state.
    Show {
        /// Prefix name (default: the --prefix selection).
        name: Option<String>,
    },
    /// Delete a prefix and all its local state.
    Remove { name: String },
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
    rt: tokio::runtime::Runtime,
}

impl Ctx {
    fn identity_path(&self) -> PathBuf {
        self.root.join("live-identity.json")
    }
    fn key_path(&self) -> PathBuf {
        self.root.join("keys").join("pek_private.der")
    }
    fn index(&self) -> AnyResult<Index> {
        Ok(Index::open(&self.root.join("index.sqlite"))?)
    }
    fn identity(&self) -> AnyResult<LiveIdentity> {
        let bytes = std::fs::read(self.identity_path())
            .map_err(|_| "not registered — run `bzclient signin --email …` first")?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    fn public_key(&self) -> AnyResult<RsaPublicKey> {
        Ok(RsaPublicKey::from(&crypto::load_private_key(
            &self.key_path(),
        )?))
    }
    fn excludes(&self, f: &Filters) -> AnyResult<Excludes> {
        // Never back up the client's own state (any prefix under --data).
        Ok(Excludes::with_defaults(
            &f.excludes,
            &[self.data_root.as_path()],
        )?)
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> AnyResult<()> {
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
    std::fs::create_dir_all(&data_root)?;
    if migrate_flat_layout(&data_root)? {
        eprintln!("note: migrated existing backup state into prefixes/default");
    }

    // `prefix` manages the set of prefixes; it doesn't need an active prefix selected.
    if let Cmd::Prefix(sub) = &cli.cmd {
        return prefix_cmd(&data_root, &cli.prefix, sub);
    }

    let root = resolve_prefix_root(&data_root, &cli.prefix)?;
    std::fs::create_dir_all(root.join("keys"))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let ctx = Ctx {
        data_root,
        root,
        prefix: cli.prefix.clone(),
        rt,
    };

    match cli.cmd {
        Cmd::Signin {
            email,
            host,
            password,
            code,
        } => signin(&ctx, &email, host, password, code),
        Cmd::Scan { paths, filters } => {
            let ix = ctx.index()?;
            let r = scan::scan(&ix, &absolute(&paths)?, &ctx.excludes(&filters)?)?;
            print_scan(&r);
            Ok(())
        }
        Cmd::Backup {
            paths,
            filters,
            upload,
        } => {
            let ix = ctx.index()?;
            let r = scan::scan(&ix, &absolute(&paths)?, &ctx.excludes(&filters)?)?;
            print_scan(&r);
            pass(&ctx, &ix, upload)
        }
        Cmd::Push { files, upload } => {
            let ix = ctx.index()?;
            let none = Excludes::new(Vec::new(), &[], &[])?; // explicit files: no exclude rules
            let r = scan::scan_paths(&ix, &absolute(&files)?, &none)?;
            print_scan(&r);
            pass(&ctx, &ix, upload)
        }
        Cmd::Watch {
            paths,
            filters,
            upload,
            debounce_ms,
        } => watch(&ctx, &absolute(&paths)?, &filters, upload, debounce_ms),
        Cmd::Status => status(&ctx),
        Cmd::Prefix(_) => unreachable!("handled before the active prefix is resolved"),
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

/// Resolve the active prefix's directory, creating `default` on demand but refusing an unknown
/// named prefix (so a typo doesn't silently start a new, empty backup).
fn resolve_prefix_root(data_root: &Path, name: &str) -> AnyResult<PathBuf> {
    if !valid_prefix_name(name) {
        return Err(format!("invalid prefix name {name:?}").into());
    }
    let dir = prefixes_dir(data_root).join(name);
    if !dir.exists() {
        if name == "default" {
            create_prefix(data_root, name, &[], &[])?;
        } else {
            return Err(format!(
                "unknown prefix {name:?} — create it with `bzclient prefix add {name}`"
            )
            .into());
        }
    }
    Ok(dir)
}

/// Create a prefix directory with its keys/ subdir and a `prefix.json`.
fn create_prefix(
    data_root: &Path,
    name: &str,
    sources: &[PathBuf],
    excludes: &[String],
) -> AnyResult<PathBuf> {
    if !valid_prefix_name(name) {
        return Err(format!("invalid prefix name {name:?}").into());
    }
    let dir = prefixes_dir(data_root).join(name);
    if dir.exists() {
        return Err(format!("prefix {name:?} already exists").into());
    }
    std::fs::create_dir_all(dir.join("keys"))?;
    let meta = PrefixMeta {
        name: name.to_string(),
        created: chrono::Utc::now().to_rfc3339(),
        sources: sources.iter().map(|p| p.display().to_string()).collect(),
        excludes: excludes.to_vec(),
    };
    std::fs::write(dir.join("prefix.json"), serde_json::to_vec_pretty(&meta)?)?;
    Ok(dir)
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
            if let Some(n) = entry.file_name().to_str() {
                names.push(n.to_string());
            }
        }
    }
    names.sort();
    Ok(names)
}

fn prefix_cmd(data_root: &Path, active: &str, sub: &PrefixCmd) -> AnyResult<()> {
    match sub {
        PrefixCmd::Add {
            name,
            sources,
            excludes,
        } => {
            create_prefix(data_root, name, sources, excludes)?;
            println!("created prefix {name:?}");
            Ok(())
        }
        PrefixCmd::List => {
            let names = list_prefix_names(data_root)?;
            if names.is_empty() {
                println!("no prefixes yet — create one with `bzclient prefix add <name>`");
                return Ok(());
            }
            for n in names {
                let dir = prefixes_dir(data_root).join(&n);
                let registered = dir.join("live-identity.json").exists();
                let mark = if n == active { "*" } else { " " };
                println!(
                    "{mark} {n}  ({})",
                    if registered {
                        "registered"
                    } else {
                        "not registered"
                    }
                );
            }
            Ok(())
        }
        PrefixCmd::Show { name } => {
            let name = name.as_deref().unwrap_or(active);
            let dir = prefixes_dir(data_root).join(name);
            if !dir.exists() {
                return Err(format!("unknown prefix {name:?}").into());
            }
            let meta: PrefixMeta = match std::fs::read(dir.join("prefix.json")) {
                Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
                Err(_) => PrefixMeta::default(),
            };
            println!("prefix: {name}");
            if !meta.created.is_empty() {
                println!("created: {}", meta.created);
            }
            match std::fs::read(dir.join("live-identity.json")) {
                Ok(b) => {
                    let id: LiveIdentity = serde_json::from_slice(&b)?;
                    println!(
                        "identity: account={} cluster={} hguid={}",
                        id.account_id, id.cluster_num, id.hguid
                    );
                }
                Err(_) => println!("identity: not registered"),
            }
            if !meta.sources.is_empty() {
                println!("sources: {}", meta.sources.join(", "));
            }
            if !meta.excludes.is_empty() {
                println!("excludes: {}", meta.excludes.join(", "));
            }
            if dir.join("index.sqlite").exists() {
                let c = Index::open(&dir.join("index.sqlite"))?.counts()?;
                println!(
                    "index: {} files — {} uploaded, {} pending, {} rejected",
                    c.total, c.uploaded, c.pending, c.rejected
                );
            }
            println!("state: {}", dir.display());
            Ok(())
        }
        PrefixCmd::Remove { name } => {
            let dir = prefixes_dir(data_root).join(name);
            if !valid_prefix_name(name) || !dir.exists() {
                return Err(format!("unknown prefix {name:?}").into());
            }
            std::fs::remove_dir_all(&dir)?;
            println!("removed prefix {name:?}");
            Ok(())
        }
    }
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

fn print_scan(r: &ScanReport) {
    println!(
        "scan: {} files — {} unchanged, {} new/changed, {} awaiting upload, {} touched (content same), {} excluded",
        r.seen, r.clean, r.queued, r.still_pending, r.touched, r.excluded
    );
    if r.non_utf8 > 0 {
        println!("  skipped {} non-UTF-8 path(s)", r.non_utf8);
    }
    for e in r.errors.iter().take(5) {
        println!("  warning: {e}");
    }
    if r.errors.len() > 5 {
        println!("  … and {} more warnings", r.errors.len() - 5);
    }
}

// ============================================================================
// signin
// ============================================================================

fn signin(
    ctx: &Ctx,
    email: &str,
    host: Option<String>,
    password: Option<String>,
    code: Option<String>,
) -> AnyResult<()> {
    let host = host.unwrap_or_else(|| {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "bzclient".into())
    });
    // Client-generated identity: 24-hex hguid, 12-hex machine id, RSA-2048 key escrowed inline.
    let hguid = livewire::generate_hguid();
    let machine_id12 = hex::encode(crypto::random_bytes(6));
    let kp = crypto::generate_rsa_keypair(2048)?;
    let pem = crypto::export_private_key_pkcs1_pem(&kp.private_key)?;

    let mut live = LiveClient::new(LiveEndpoints::production("000"), None)?;
    let id = ctx.rt.block_on(async {
        let session = live
            .sign_in(email, &host, |challenge| {
                let ans = if challenge == "password" {
                    password
                        .clone()
                        .map_or_else(|| rpassword::prompt_password("password: "), Ok)
                } else {
                    code.clone()
                        .map_or_else(|| prompt(&format!("{challenge} code: ")), Ok)
                };
                ans.map_err(|e| bzkit::BzError::Api(format!("read input: {e}")))
            })
            .await?;
        live.register_host(&session, &pem, &hguid, &machine_id12)
            .await
    })?;

    crypto::save_private_key(&kp.private_key, &ctx.key_path())?;
    crypto::write_private_file(&ctx.identity_path(), &serde_json::to_vec_pretty(&id)?)?;
    println!(
        "registered: account={} cluster={} hguid={} license={}",
        id.account_id,
        id.cluster_num,
        id.hguid,
        id.license.as_deref().unwrap_or("-")
    );
    println!(
        "prefix {:?}: state in {} (keep keys/pek_private.der safe: it unlocks restores)",
        ctx.prefix,
        ctx.root.display()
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
}

fn pass(ctx: &Ctx, ix: &Index, args: UploadArgs) -> AnyResult<()> {
    let opts = UploadOptions {
        chunk_plaintext: CHUNK_PLAINTEXT_DEFAULT,
        max_batch_bytes: args.max_batch_bytes,
    };
    if args.dry_run {
        let p = upload::preview(ix, &opts)?;
        println!(
            "dry run: would upload {} file(s), {} bytes → {} chunk(s) in {} batch(es), {} bytes on the wire",
            p.files, p.plaintext_bytes, p.chunks, p.batches, p.wire_bytes
        );
        return Ok(());
    }
    let r = ctx
        .rt
        .block_on(upload_pass(ctx, ix, opts, args.max_failures))?;
    let c = ix.counts()?;
    if r.batches_ok + r.batches_refused == 0 && r.changed == 0 {
        println!("upload: nothing to do ({} files backed up)", c.uploaded);
        return Ok(());
    }
    println!(
        "upload: {} batch(es) accepted ({} bytes), {} refused; index: {} uploaded, {} pending, {} rejected",
        r.batches_ok, r.bytes, r.batches_refused, c.uploaded, c.pending, c.rejected
    );
    if r.changed > 0 {
        println!(
            "  {} file(s) changed during upload; queued for the next pass",
            r.changed
        );
    }
    if let Some(e) = &r.last_error {
        println!("  last refusal: {e}");
        if e.contains("interrupted") {
            println!(
                "  note: the pod refuses a batch (\"interrupted\") when its framing, a SHA-1, a JAMCRC\n  \
                 trailer, or a payload's 0x71 terminator is wrong (docs/protocol/spec.md). Refused\n  \
                 files stay queued and are retried on the next pass."
            );
        }
    }
    if r.stopped_early {
        println!(
            "  stopped after {} consecutive refusals (--max-failures)",
            args.max_failures
        );
    }
    Ok(())
}

async fn upload_pass(
    ctx: &Ctx,
    ix: &Index,
    opts: UploadOptions,
    max_failures: usize,
) -> AnyResult<PassReport> {
    let mut report = PassReport::default();
    let id = ctx.identity()?;
    let public_key = ctx.public_key()?;
    let Some(mut job) = UploadJob::plan(ix, &id.hguid, &public_key, &opts)? else {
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
    let (tx, mut rx) = tokio::sync::mpsc::channel::<bzengine::Result<SealedBatch>>(2);
    let producer_failed = Arc::clone(&failed);
    let producer = std::thread::spawn(move || {
        for b in 0..job.batch_count() {
            let skip = producer_failed
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            if tx.blocking_send(job.seal(b, &skip)).is_err() {
                break; // uploader stopped
            }
        }
    });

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
    drop(rx);
    producer.join().map_err(|_| "sealer thread panicked")?;
    Ok(report)
}

// ============================================================================
// watch / status
// ============================================================================

fn watch(
    ctx: &Ctx,
    roots: &[PathBuf],
    filters: &Filters,
    args: UploadArgs,
    debounce_ms: u64,
) -> AnyResult<()> {
    let ix = ctx.index()?;
    let excludes = ctx.excludes(filters)?;
    print_scan(&scan::scan(&ix, roots, &excludes)?);
    pass(ctx, &ix, args)?;
    println!(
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
            println!("{} change(s) queued", r.queued);
            if let Err(e) = pass(ctx, &ix, args) {
                // Keep watching through transient failures (network down, token refresh, …).
                eprintln!("upload pass failed: {e}; will retry on the next change");
            }
        }
        Ok(true)
    })?;
    Ok(())
}

fn status(ctx: &Ctx) -> AnyResult<()> {
    match ctx.identity() {
        Ok(id) => println!(
            "host: account={} cluster={} hguid={}",
            id.account_id, id.cluster_num, id.hguid
        ),
        Err(_) => println!("host: not registered (run `bzclient signin`)"),
    }
    let ix = ctx.index()?;
    let c = ix.counts()?;
    println!(
        "index: {} files — {} uploaded, {} pending, {} rejected; {} chunks stored",
        c.total, c.uploaded, c.pending, c.rejected, c.chunks
    );
    for (p, why) in ix.rejected(10)? {
        println!("  rejected: {p} — {why}");
    }
    println!("prefix: {} (state: {})", ctx.prefix, ctx.root.display());
    Ok(())
}
