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
use std::collections::HashSet;
use std::path::PathBuf;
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
    /// Local state directory (identity, keys, index).
    #[arg(long, global = true, env = "BZCLIENT_DATA")]
    data: Option<PathBuf>,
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
    root: PathBuf,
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
        Ok(Excludes::with_defaults(
            &f.excludes,
            &[self.root.as_path()],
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

    let root = cli.data.unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".bzclient")
    });
    std::fs::create_dir_all(root.join("keys"))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let ctx = Ctx { root, rt };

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
    }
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
        "state in {} (keep keys/pek_private.der safe: it unlocks restores)",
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
    println!("state: {}", ctx.root.display());
    Ok(())
}
