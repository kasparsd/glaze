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
    /// Restore a backed-up file's last uploaded version (verified end to end) to --to.
    Restore {
        /// The file as it was backed up.
        path: PathBuf,
        /// Where to write the restored bytes (must not exist).
        #[arg(long)]
        to: PathBuf,
    },
    /// Show identity and index state (use --all for every prefix).
    Status {
        /// Summarize every prefix under --data, not just the active one.
        #[arg(long)]
        all: bool,
    },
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

    // `status --all` reports across prefixes, so it doesn't select one.
    if let Cmd::Status { all: true } = &cli.cmd {
        return status_all(&data_root, &cli.prefix);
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
            return run_all(&cli.cmd, &data_root, &rt, &pass_lock);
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
        } => signin(&ctx, server, &email, host, password, code),
        Cmd::Restore { path, to } => restore(&ctx, &path, &to),
        Cmd::Scan { sources, filters } => {
            let plan = ctx.plan(&sources.paths, &filters, false)?;
            run_scan(&ctx, &plan)
        }
        Cmd::Backup {
            sources,
            filters,
            upload,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true)?;
            run_backup(&ctx, &plan, upload)
        }
        Cmd::Push { files, upload } => {
            let ix = ctx.index()?;
            let none = Excludes::new(Vec::new(), &[], &[])?; // explicit files: no exclude rules
            let r = scan::scan_paths(&ix, &absolute(&files)?, &none)?;
            print_scan(&ctx, &r);
            pass(&ctx, &ix, upload)
        }
        Cmd::Watch {
            sources,
            filters,
            upload,
            debounce_ms,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true)?;
            watch(&ctx, &plan, upload, debounce_ms)
        }
        Cmd::Status { all: _ } => status(&ctx),
    }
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

/// `status --all`: one line per prefix under --data (replaces a separate list command).
fn status_all(data_root: &Path, active: &str) -> AnyResult<()> {
    let names = list_prefix_names(data_root)?;
    if names.is_empty() {
        println!("no prefixes yet — run a command with --prefix <name> (or just `backup`)");
        return Ok(());
    }
    for n in &names {
        let dir = prefixes_dir(data_root).join(n);
        let registered = dir.join("live-identity.json").exists();
        let mark = if n == active { "*" } else { " " };
        let counts = Index::open(&dir.join("index.sqlite"))
            .and_then(|ix| ix.counts())
            .map(|c| {
                format!(
                    "{} files, {} uploaded, {} pending",
                    c.total, c.uploaded, c.pending
                )
            })
            .unwrap_or_else(|_| "no index".into());
        let paths = match read_meta(&dir, n).sources.len() {
            0 => "no recorded paths".to_string(),
            1 => "1 path".to_string(),
            k => format!("{k} paths"),
        };
        println!(
            "{mark} {n}  ({}; {counts}; {paths})",
            if registered {
                "registered"
            } else {
                "not registered"
            }
        );
    }
    Ok(())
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
    // Client-generated identity: 24-hex hguid, 12-hex machine id, RSA-2048 key escrowed inline.
    let hguid = livewire::generate_hguid();
    let machine_id12 = hex::encode(crypto::random_bytes(6));
    let kp = crypto::generate_rsa_keypair(2048)?;
    let pem = crypto::export_private_key_pkcs1_pem(&kp.private_key)?;

    let mut live = LiveClient::new(endpoints, None)?;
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
    // One pass at a time across prefixes (see `Ctx::pass_lock`); a poisoned lock is harmless.
    let _guard = ctx
        .pass_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if args.dry_run {
        let p = upload::preview(ix, &opts)?;
        say!(
            ctx,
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
        say!(
            ctx,
            "upload: nothing to do ({} files backed up)",
            c.uploaded
        );
        return Ok(());
    }
    say!(
        ctx,
        "upload: {} batch(es) accepted ({} bytes), {} refused; index: {} uploaded, {} pending, {} rejected",
        r.batches_ok, r.bytes, r.batches_refused, c.uploaded, c.pending, c.rejected
    );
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

/// Restore `path`'s last uploaded version from the prefix's server. Needs this prefix's local
/// index (it holds the sealed per-file keys) and private key. Every chunk's SHA-1 and JAMCRC and
/// the whole file's SHA-1 are verified before the output is moved into place.
fn restore(ctx: &Ctx, path: &Path, to: &Path) -> AnyResult<()> {
    if to.exists() {
        return Err(format!("{}: already exists", to.display()).into());
    }
    let key = std::path::absolute(path)?;
    let key = key.to_str().ok_or("non-UTF-8 path")?;
    let ix = ctx.index()?;
    let private_key = crypto::load_private_key(&ctx.key_path())?;
    let live = LiveClient::new(LiveEndpoints::default(), Some(ctx.identity()?))?;
    let hs = ctx
        .rt
        .block_on(live.sync_host_info("1234", "none", false))?;

    let tmp = to.with_extension("bzclient-partial");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let r = upload::restore_file(
        &ix,
        key,
        &private_key,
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

fn status(ctx: &Ctx) -> AnyResult<()> {
    match ctx.identity() {
        Ok(id) => println!(
            "host: account={} cluster={} hguid={} server={}",
            id.account_id,
            id.cluster_num,
            id.hguid,
            ctx.meta().server.unwrap_or_else(|| "?".into())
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
    let meta = ctx.meta();
    if !meta.sources.is_empty() {
        println!("sources: {}", meta.sources.join(", "));
    }
    if !meta.excludes.is_empty() {
        println!("excludes: {}", meta.excludes.join(", "));
    }
    Ok(())
}
