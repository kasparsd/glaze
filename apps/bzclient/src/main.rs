//! bzclient — cross-platform (Windows / macOS / Linux) Backblaze personal-backup client.
//!
//! Protocol: bzkit (self-hosted backups and experimental Backblaze upload).
//! Engine: bzengine (kernel change feeds, SQLite dirty gate, parallel sealing).
//!
//! Upload passes pipeline CPU and network: a worker thread seals the next batch (parallel AES)
//! while the current one is in flight, through a 2-slot channel, so memory stays bounded to a few
//! batches regardless of how much is queued.

use bzengine::app::{
    evaluate_profile_health, human_age, HealthCondition, HealthLimits, HealthReport, ProfileFlags,
    HEALTH_CONDITIONS,
};
use bzengine::backup::{flush_catalog, upload_pass, BackupOptions, CatalogOptions};
use bzengine::daemon::{self, DaemonState, Supervisor};
use bzengine::excludes::Excludes;
use bzengine::index::{Counts, Index};
use bzengine::profile::{
    self, Profile, ProfileMeta, RecoverOutcome, RecoveryOutcome, RecoveryState, Store,
};
use bzengine::recovery::RecoveryKey;
use bzengine::scan::{self, ScanReport};
use bzengine::service::{self, ServiceSpec};
use bzengine::upload::{self, UploadOptions};
use bzengine::watch::WatchEvent;
use bzkit::crypto;
use bzkit::pack::{CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        /// Speak JSON lines on stdout and read each answer as one line on stdin; nothing is
        /// prompted and human text goes to stderr (docs/approach/macos-app.md).
        #[arg(long)]
        json: bool,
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
    /// Run the backup daemon: supervise every backup that has recorded sources, event-driven,
    /// with a periodic full rescan. One per data directory; launchd/systemd run it at login
    /// (`service install`). Its state is in `<data>/daemon.json`.
    Daemon {
        #[command(flatten)]
        upload: UploadArgs,
        /// Quiet period that coalesces bursts of change events.
        #[arg(long, default_value_t = 2000)]
        debounce_ms: u64,
        /// Full rescan interval in hours: a safety net for missed change events (0 disables).
        #[arg(long, default_value_t = 6, env = "BZCLIENT_RESCAN_HOURS")]
        rescan_hours: u64,
    },
    /// Stop the daemon from starting new passes (a batch in flight finishes). `resume` undoes it.
    Pause,
    /// Let the daemon start passes again.
    Resume,
    /// Install, remove or inspect the login service that runs the daemon.
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
    /// Show identity and index state (use --all for every backup, --check for health conditions).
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
        /// With --all: print one JSON object (daemon and every backup) and exit 0, even when
        /// health conditions hold. The contract for front ends (docs/approach/macos-app.md).
        #[arg(long, requires = "all", conflicts_with_all = ["check", "quiet", "notify_cmd"])]
        json: bool,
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
enum ServiceCmd {
    /// Write the service file and load it (LaunchAgent on macOS, systemd user unit on Linux).
    Install {
        /// Only write the file; don't call launchctl/systemctl.
        #[arg(long)]
        no_load: bool,
    },
    /// Unload the service and delete its file.
    Uninstall {
        /// Only delete the file; don't call launchctl/systemctl.
        #[arg(long)]
        no_load: bool,
    },
    /// Say whether the service is installed and loaded.
    Status,
}

#[derive(Subcommand)]
enum RecoveryCmd {
    /// Create a recovery key (rotating the data key) and upload the envelope and catalog.
    Setup,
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
    /// The active prefix: its keys, identity, index and metadata.
    profile: Profile,
    /// One runtime shared by every prefix (`watch --all` runs a loop per prefix).
    rt: Arc<tokio::runtime::Runtime>,
    /// Serializes upload passes across prefixes: sealing already fans out over the shared
    /// --threads pool, so concurrent passes would only add memory and network contention.
    pass_lock: Arc<Mutex<()>>,
    /// Output prefix (`[name] `) when several prefixes report to one terminal.
    tag: String,
    /// Timestamp every line (the daemon's log).
    stamp: bool,
}

fn timestamp() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Ctx {
    /// The line prefix: timestamp (daemon only) then tag.
    fn lead(&self) -> String {
        if self.stamp {
            format!("{} {}", timestamp(), self.tag)
        } else {
            self.tag.clone()
        }
    }

    /// Resolve what to cover: explicit paths are made absolute and recorded (with their
    /// excludes) in `prefix.json`; no paths replays what was recorded.
    fn plan(&self, paths: &[PathBuf], f: &Filters, record: bool) -> AnyResult<Plan> {
        if paths.is_empty() {
            let meta = self.profile.meta();
            if meta.sources.is_empty() {
                return Err(format!(
                    "no paths given and prefix {:?} has none recorded — pass the paths to back up",
                    self.profile.name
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
            let mut meta = self.profile.meta();
            meta.sources = roots.iter().map(|p| p.display().to_string()).collect();
            meta.excludes.clone_from(&f.excludes);
            self.profile.save_meta(&meta)?;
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
        println!("{}{}", $ctx.lead(), format_args!($($arg)*))
    };
}

/// `say!` for stderr.
macro_rules! warn {
    ($ctx:expr, $($arg:tt)*) => {
        eprintln!("{}{}", $ctx.lead(), format_args!($($arg)*))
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
    match &cli.cmd {
        Cmd::Pause | Cmd::Resume => {
            let pausing = matches!(cli.cmd, Cmd::Pause);
            daemon::set_paused(&data_root, pausing)?;
            println!("{}", if pausing { "paused" } else { "resumed" });
            return Ok(ExitCode::SUCCESS);
        }
        Cmd::Service { cmd } => return service_cmd(cmd, &data_root),
        _ => {}
    }
    if let Cmd::Verify { paths, check_sha1 } = &cli.cmd {
        return verify(&data_root, &cli.prefix, paths, *check_sha1);
    }
    let store = Store::open(&data_root)?;
    if store.migrate_flat_layout()? {
        eprintln!("note: migrated existing backup state into prefixes/default");
    }

    // `status --all` reports across prefixes, so it doesn't select one.
    if let Cmd::Status {
        all: true,
        check,
        quiet,
        json,
        max_age_hours,
        max_drive_absence_days,
        notify_cmd,
    } = &cli.cmd
    {
        if *json {
            let report = bzengine::status::report(
                &store,
                HealthLimits {
                    max_age_hours: *max_age_hours,
                    max_drive_absence_days: *max_drive_absence_days,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(ExitCode::SUCCESS);
        }
        return status_all(
            &store,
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
            run_all(&cli.cmd, &store, &rt, &pass_lock)?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }

    if let Cmd::Daemon {
        upload,
        debounce_ms,
        rescan_hours,
    } = &cli.cmd
    {
        return run_daemon(
            &store,
            &rt,
            &pass_lock,
            *upload,
            *debounce_ms,
            *rescan_hours,
        )
        .map(|()| ExitCode::SUCCESS);
    }

    let ctx = open_ctx(&store, &cli.prefix, &rt, &pass_lock, false, false)?;

    match cli.cmd {
        Cmd::Signin {
            server,
            email,
            host,
            password,
            code,
            json,
        } => {
            if json {
                return Ok(signin_json(&ctx, server, &email, host));
            }
            signin(&ctx, server, &email, host, password, code)?;
        }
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
            let ix = ctx.profile.index()?;
            let none = Excludes::new(Vec::new(), &[], &[])?; // explicit files: no exclude rules
            let r = scan::scan_paths(&ix, &absolute(&files)?, &none)?;
            print_scan(&ctx, &r);
            pass(&ctx, &ix, upload, Duration::ZERO)?;
        }
        Cmd::Watch {
            sources,
            filters,
            upload,
            debounce_ms,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true)?;
            watch(&ctx, &plan, upload, debounce_ms, None, None)?;
        }
        Cmd::Status {
            all: _,
            check,
            quiet,
            json: _,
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
        Cmd::Verify { .. }
        | Cmd::Daemon { .. }
        | Cmd::Pause
        | Cmd::Resume
        | Cmd::Service { .. } => {
            unreachable!("handled before a backup is opened")
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn open_ctx(
    store: &Store,
    prefix: &str,
    rt: &Arc<tokio::runtime::Runtime>,
    pass_lock: &Arc<Mutex<()>>,
    tagged: bool,
    stamp: bool,
) -> AnyResult<Ctx> {
    Ok(Ctx {
        profile: store.profile(prefix)?,
        rt: Arc::clone(rt),
        pass_lock: Arc::clone(pass_lock),
        tag: if tagged {
            format!("[{prefix}] ")
        } else {
            String::new()
        },
        stamp,
    })
}

fn run_scan(ctx: &Ctx, plan: &Plan) -> AnyResult<()> {
    let ix = ctx.profile.index()?;
    let r = scan::scan(&ix, &plan.roots, &ctx.profile.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    Ok(())
}

fn run_backup(ctx: &Ctx, plan: &Plan, upload: UploadArgs) -> AnyResult<()> {
    let ix = ctx.profile.index()?;
    let r = scan::scan(&ix, &plan.roots, &ctx.profile.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    pass(ctx, &ix, upload, Duration::ZERO)
}

// ============================================================================
// --all: every prefix with recorded paths
// ============================================================================

/// `scan|backup --all` run the prefixes one after another; `watch --all` supervises one watch
/// loop per prefix on its own thread. Prefixes without recorded paths are skipped (they were
/// never backed up). One prefix failing doesn't stop the others; the exit status reports it.
fn run_all(
    cmd: &Cmd,
    store: &Store,
    rt: &Arc<tokio::runtime::Runtime>,
    pass_lock: &Arc<Mutex<()>>,
) -> AnyResult<()> {
    let mut ctxs = Vec::new();
    for name in store.names()? {
        let ctx = open_ctx(store, &name, rt, pass_lock, true, false)?;
        let meta = ctx.profile.meta();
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
                    failed.push(ctx.profile.name.clone());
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
                            watch(&ctx, &plan, upload, debounce_ms, None, None)
                        });
                        if let Err(e) = &r {
                            eprintln!("{}watch stopped: {e}", ctx.tag);
                        }
                        (ctx.profile.name.clone(), r.is_ok())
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
// verify / status --all (read prefixes without creating them)
// ============================================================================

/// `status --all`: one line per prefix under --data (replaces a separate list command).
/// With `--check`, evaluate health conditions for every prefix (or hold `unregistered` when
/// no prefixes exist) and exit 1 if any prefix has holding conditions.
fn verify(data: &Path, prefix: &str, paths: &[PathBuf], check_sha1: bool) -> AnyResult<ExitCode> {
    if !profile::valid_name(prefix) {
        return Err(format!("invalid prefix name {prefix:?}").into());
    }
    let dir = Store::at(data).profile_dir(prefix);
    // Read pre-prefix installations without migrating them.
    let dir = if prefix == "default" && !dir.exists() && data.join("index.sqlite").is_file() {
        data.to_path_buf()
    } else {
        dir
    };
    let meta = profile::read_meta(&dir, prefix);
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

fn status_all(store: &Store, active: &str, options: StatusOptions<'_>) -> AnyResult<ExitCode> {
    let StatusOptions { check, quiet, .. } = options;
    let names = store.names()?;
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
        let dir = store.profile_dir(n);
        let identity_path = dir.join("live-identity.json");
        let identity = std::fs::read(&identity_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<bzkit::live_client::LiveIdentity>(&b).ok());
        let registered = identity.is_some();
        let meta = profile::read_meta(&dir, n);
        let backblaze = identity.as_ref().map_or_else(
            || meta.server.as_deref().is_some_and(profile::is_production),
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

fn absolute(paths: &[PathBuf]) -> AnyResult<Vec<PathBuf>> {
    paths
        .iter()
        .map(|p| {
            if !p.exists() {
                return Err(format!("{}: no such file or directory", p.display()).into());
            }
            // Canonical, so the scan and the FSEvents-driven daemon index the same paths.
            Ok(profile::canonical_path(p)?)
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
    let _prefix_lock = ctx.profile.lock()?;
    // Resolve the destination first: fail fast, before generating keys.
    let server = server
        .filter(|s| !s.is_empty()) // an empty BZCLIENT_SERVER means "not set"
        .or_else(|| ctx.profile.meta().server)
        .ok_or(
            "no destination — pass --server <url> (your server) or --server production (Backblaze)",
        )?;
    let host = host.unwrap_or_else(profile::default_host_name);
    let answers = Answers { password, code };
    let reg = ctx.rt.block_on(profile::register(
        &ctx.profile,
        &server,
        email,
        &host,
        |c| answers.answer(c),
    ))?;
    let id = &reg.identity;
    println!(
        "registered with {server}: account={} cluster={} hguid={} license={}",
        id.account_id,
        id.cluster_num,
        id.hguid,
        id.license.as_deref().unwrap_or("-")
    );
    println!(
        "prefix {:?}: state in {}",
        ctx.profile.name,
        ctx.profile.root.display()
    );
    match reg.recovery {
        RecoveryOutcome::Unsupported => println!(
            "{BACKBLAZE_UPLOAD_SCOPE} `bzclient restore` requires a self-hosted glaze server."
        ),
        RecoveryOutcome::Ready(rk) => print_recovery_key(&rk),
        RecoveryOutcome::Failed(e) => println!(
            "warning: recovery not set up ({e}); run `bzclient recovery setup` once the server\n  \
             supports it. Until then this backup can be restored only from this machine."
        ),
    }
    Ok(())
}

/// One line of `signin --json` output (docs/approach/macos-app.md).
#[derive(serde::Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum SigninEvent<'a> {
    Challenge {
        #[serde(rename = "type")]
        kind: &'a str,
    },
    Error {
        message: &'a str,
        retryable: bool,
    },
    Registered(Box<RegisteredEvent<'a>>),
}

#[derive(serde::Serialize)]
struct RegisteredEvent<'a> {
    backup: &'a str,
    server: &'a str,
    hguid: &'a str,
    account_id: &'a str,
    /// `glaze` or `backblaze`.
    destination: &'a str,
    /// `ready`, `failed` or `unsupported`.
    recovery: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery_error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery_key: Option<&'a str>,
}

fn emit(event: &SigninEvent<'_>) {
    // println! writes through a line-buffered stdout, so each event is flushed at once.
    println!(
        "{}",
        serde_json::to_string(event).expect("signin events serialize")
    );
}

/// Attempts per challenge before a rejected answer is fatal.
const SIGNIN_ATTEMPTS: usize = 3;

/// `signin --json`: JSON events on stdout, answers as lines on stdin. Returns the exit code.
fn signin_json(ctx: &Ctx, server: Option<String>, email: &str, host: Option<String>) -> ExitCode {
    match signin_json_run(ctx, server, email, host) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let message = e.to_string();
            emit(&SigninEvent::Error {
                message: &message,
                retryable: false,
            });
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn read_answer_line() -> bzkit::Result<String> {
    let mut line = String::new();
    let n = std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| bzkit::BzError::Api(format!("read input: {e}")))?;
    if n == 0 {
        return Err(bzkit::BzError::Api(
            "read input: stdin closed before the challenge was answered".into(),
        ));
    }
    // Only the line ending goes: a password may start or end with spaces.
    let trimmed = line.strip_suffix('\n').unwrap_or(&line);
    Ok(trimmed.strip_suffix('\r').unwrap_or(trimmed).to_string())
}

fn signin_json_run(
    ctx: &Ctx,
    server: Option<String>,
    email: &str,
    host: Option<String>,
) -> AnyResult<()> {
    let _prefix_lock = ctx.profile.lock()?;
    let server = server
        .filter(|s| !s.is_empty())
        .or_else(|| ctx.profile.meta().server)
        .ok_or(
            "no destination — pass --server <url> (your server) or --server production (Backblaze)",
        )?;
    let host = host.unwrap_or_else(profile::default_host_name);
    let reg = ctx.rt.block_on(profile::register_retrying(
        &ctx.profile,
        &server,
        email,
        &host,
        SIGNIN_ATTEMPTS,
        |c| {
            emit(&SigninEvent::Challenge { kind: c });
            read_answer_line()
        },
        |_, message| {
            emit(&SigninEvent::Error {
                message,
                retryable: true,
            });
        },
    ))?;
    let id = &reg.identity;
    let (recovery, recovery_error, recovery_key) = match &reg.recovery {
        RecoveryOutcome::Unsupported => ("unsupported", None, None),
        RecoveryOutcome::Ready(rk) => ("ready", None, Some(rk.display())),
        RecoveryOutcome::Failed(e) => ("failed", Some(e.as_str()), None),
    };
    emit(&SigninEvent::Registered(Box::new(RegisteredEvent {
        backup: &ctx.profile.name,
        server: &server,
        hguid: &id.hguid,
        account_id: &id.account_id,
        destination: if profile::is_production(&server) {
            "backblaze"
        } else {
            "glaze"
        },
        recovery,
        recovery_error,
        recovery_key: recovery_key.as_deref(),
    })));
    eprintln!(
        "registered with {server}: account={} hguid={}",
        id.account_id, id.hguid
    );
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

// ============================================================================
// recovery
// ============================================================================

fn print_recovery_key(rk: &RecoveryKey) {
    println!(
        "\nrecovery key (shown once — store it in your password manager or on paper):\n\n    {}\n\n\
         With your sign-in, it restores this backup on a new machine (`bzclient recover`).\n\
         Your server can't read your files without it; if you lose it and this machine, the\n\
         backup is unrecoverable.\n",
        rk.display()
    );
}

/// `recovery setup`: new recovery key and new data key (see `profile::setup_recovery`).
fn recovery_setup(ctx: &Ctx) -> AnyResult<()> {
    let _prefix_lock = ctx.profile.lock()?;
    let r = ctx.rt.block_on(profile::setup_recovery(&ctx.profile))?;
    print_recovery_key(&r.recovery_key);
    println!(
        "data key rotated: new versions use the new key; {} earlier key(s) kept for older versions",
        r.retired_keys
    );
    Ok(())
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
    let host = profile::default_host_name();
    let outcome = ctx.rt.block_on(profile::recover(
        &ctx.profile,
        server,
        email,
        &host,
        backup,
        |c| answers.answer(c),
        || match recovery_key {
            Some(k) => Ok(k),
            None => rpassword::prompt_password("recovery key: "),
        },
    ))?;
    match outcome {
        RecoverOutcome::Recovered {
            hguid,
            files,
            drives,
        } => {
            for d in &drives {
                say!(
                    ctx,
                    "drive {} ({}): {} file(s)",
                    d.drive.label,
                    d.drive.root,
                    d.files
                );
            }
            say!(
                ctx,
                "recovered backup {hguid} into prefix {:?}: {files} file(s) across {} drive(s).\n  \
                 `bzclient restore <path> --to <dest>` restores files; `bzclient backup <paths>` continues\n  \
                 this backup from this machine.",
                ctx.profile.name,
                drives.len()
            );
            Ok(())
        }
        RecoverOutcome::Choose {
            backups,
            several_match,
        } => {
            println!("backups on this account:");
            for b in &backups {
                println!(
                    "  {}  name={:?} last backup={} {}",
                    if b.hguid.is_empty() { "?" } else { &b.hguid },
                    b.name,
                    b.last_sync.as_deref().unwrap_or("never"),
                    if b.recoverable {
                        "recoverable"
                    } else {
                        "(no recovery key set up)"
                    }
                );
            }
            Err(if several_match {
                "several backups match — pick one with --backup <name|hguid>".into()
            } else {
                "no matching recoverable backup".into()
            })
        }
    }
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

/// One upload pass. `catalog_interval` throttles catalog publication (watch and daemon pass the
/// configured interval); one-off commands pass zero, so the backup is recoverable when they end.
fn pass(ctx: &Ctx, ix: &Index, args: UploadArgs, catalog_interval: Duration) -> AnyResult<()> {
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
        let backblaze = ctx.profile.targets_backblaze();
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
    let _prefix_lock = ctx.profile.lock()?;
    let id = ctx.profile.identity()?;
    let backblaze = id.endpoints.cluster_hosts;
    if backblaze {
        say!(ctx, "{BACKBLAZE_UPLOAD_SCOPE}");
    }
    let public_key = ctx.profile.public_key()?;
    let catalog_key = ctx.profile.catalog_key();
    let r = ctx.rt.block_on(upload_pass(
        ix,
        id,
        BackupOptions {
            upload: opts,
            max_failures: args.max_failures,
            public_key: &public_key,
            catalog: catalog_key.as_deref().map(|key| CatalogOptions {
                key,
                name: &ctx.profile.name,
                min_interval: catalog_interval,
            }),
        },
        |_| {},
    ))?;
    let c = upload_counts(ix, backblaze)?;
    let accepted = if backblaze {
        "files recorded as accepted by the upload service"
    } else {
        "files backed up"
    };
    if r.batches_ok + r.batches_refused > 0 || r.changed > 0 {
        let completed = upload_completion_label(backblaze);
        say!(
        ctx,
        "upload: {} batch(es) accepted ({} bytes), {} refused; index: {} {completed}, {} pending, {} rejected",
        r.batches_ok, r.bytes, r.batches_refused, c.uploaded, c.pending, c.rejected
    );
    } else if r.catalog_files.is_none() && r.catalog_error.is_none() {
        say!(ctx, "upload: nothing to do ({} {accepted})", c.uploaded);
    }
    if let Some(n) = r.catalog_files {
        say!(ctx, "  catalog: {n} file(s) recoverable");
    }
    if let Some(e) = &r.catalog_error {
        say!(
            ctx,
            "  warning: catalog upload failed ({e}); will retry on the next backup pass"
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

// ============================================================================
// watch / status
// ============================================================================

/// How long the daemon waits before retrying a failed pass or an unwatchable backup.
const RETRY_AFTER: Duration = Duration::from_secs(120);
/// How often a daemon's watch loop wakes to poll for pause, stop and recorded-source changes.
const TICK: Duration = Duration::from_secs(1);
/// How often a watch loop checks whether a throttled catalog publication has come due.
const CATALOG_CHECK: Duration = Duration::from_secs(30);

/// What a watch loop owes: a pass held back by a pause, a retry after a failure, the next
/// full rescan. Only the daemon (a `Supervisor`) uses these.
struct Owed {
    pass: bool,
    retry_at: Option<Instant>,
    next_rescan: Option<Instant>,
    next_meta_check: Instant,
    next_catalog_check: Instant,
}

/// Back up, then keep backing up as files change. With a `Supervisor` (the daemon) it also
/// reports its activity, holds passes while paused, retries failures, rescans every `rescan`,
/// stops on request, and returns when the backup's recorded sources change (so the caller
/// restarts it with the new ones).
fn watch(
    ctx: &Ctx,
    plan: &Plan,
    args: UploadArgs,
    debounce_ms: u64,
    sup: Option<&Supervisor>,
    rescan: Option<Duration>,
) -> AnyResult<()> {
    let ix = ctx.profile.index()?;
    let excludes = ctx.profile.excludes(&plan.excludes)?;
    let roots = &plan.roots;
    let name = ctx.profile.name.as_str();
    let phase = |p: DaemonState| {
        if let Some(s) = sup {
            s.set_phase(name, p);
        }
    };
    // Catalog publication is throttled here (see docs/approach/recovery.md); one-off commands
    // publish at once.
    let catalog_interval = bzengine::catalog::publish_interval();
    let catalog_due = || -> bool {
        !args.dry_run
            && ctx.profile.catalog_key().is_some()
            && ix
                .catalog_due(catalog_interval.as_secs(), chrono::Utc::now().timestamp())
                .unwrap_or(false)
    };
    let full_scan = || -> bzengine::Result<()> {
        phase(DaemonState::Scanning);
        let r = scan::scan(&ix, roots, &excludes);
        phase(DaemonState::Idle);
        print_scan(ctx, &r?);
        Ok(())
    };
    // One pass, unless the daemon is paused (then it is owed until resume).
    let attempt = |owed: &mut Owed| -> AnyResult<()> {
        if sup.is_some_and(Supervisor::paused) {
            owed.pass = true;
            return Ok(());
        }
        owed.pass = false;
        owed.retry_at = None;
        phase(DaemonState::Uploading);
        let r = pass(ctx, &ix, args, catalog_interval);
        if let Some(s) = sup {
            s.finish_pass(name, r.as_ref().err().map(ToString::to_string));
        }
        if r.is_err() && sup.is_some() {
            owed.retry_at = Some(Instant::now() + RETRY_AFTER);
        }
        r
    };
    let mut owed = Owed {
        pass: false,
        retry_at: None,
        next_rescan: rescan.map(|d| Instant::now() + d),
        next_meta_check: Instant::now() + Duration::from_secs(30),
        next_catalog_check: Instant::now() + CATALOG_CHECK,
    };

    full_scan()?;
    match attempt(&mut owed) {
        Err(e) if sup.is_none() => return Err(e),
        Err(e) => warn!(
            ctx,
            "upload pass failed: {e}; retrying in {}s",
            RETRY_AFTER.as_secs()
        ),
        Ok(()) => {}
    }
    say!(
        ctx,
        "watching {}{}",
        roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        if sup.is_some() {
            ""
        } else {
            " — Ctrl-C to stop"
        }
    );
    bzengine::watch::watch_with_tick(roots, Duration::from_millis(debounce_ms), TICK, |event| {
        match event {
            WatchEvent::Changed(paths) => {
                phase(DaemonState::Scanning);
                let r = scan::scan_paths(&ix, &paths, &excludes);
                phase(DaemonState::Idle);
                let r = r?;
                if r.queued > 0 {
                    say!(ctx, "{} change(s) queued", r.queued);
                }
                if r.queued > 0 || catalog_due() {
                    if let Err(e) = attempt(&mut owed) {
                        // Keep watching through transient failures (network down, token refresh, …).
                        warn!(
                            ctx,
                            "upload pass failed: {e}; will retry on the next change"
                        );
                    }
                }
            }
            WatchEvent::Tick => {
                let now = Instant::now();
                // A throttled catalog comes due with no file event to trigger a pass.
                if now >= owed.next_catalog_check && !sup.is_some_and(Supervisor::paused) {
                    owed.next_catalog_check = now + CATALOG_CHECK;
                    if !sup.is_some_and(Supervisor::should_stop) && catalog_due() {
                        if let Err(e) = attempt(&mut owed) {
                            warn!(ctx, "catalog publication failed: {e}; will retry");
                        }
                    }
                }
                let Some(s) = sup else { return Ok(true) };
                if s.should_stop() {
                    return Ok(false);
                }
                if now >= owed.next_meta_check {
                    owed.next_meta_check = now + Duration::from_secs(30);
                    let meta = ctx.profile.meta();
                    let roots_now =
                        absolute(&meta.sources.iter().map(PathBuf::from).collect::<Vec<_>>());
                    if roots_now.ok().as_ref() != Some(roots) || meta.excludes != plan.excludes {
                        say!(
                            ctx,
                            "recorded sources changed; restarting this backup's watch"
                        );
                        return Ok(false);
                    }
                }
                if s.paused() {
                    return Ok(true);
                }
                if owed.next_rescan.is_some_and(|t| now >= t) {
                    owed.next_rescan = rescan.map(|d| now + d);
                    say!(ctx, "periodic full rescan");
                    full_scan()?;
                    owed.pass = true;
                }
                if owed.pass || owed.retry_at.is_some_and(|t| now >= t) {
                    if let Err(e) = attempt(&mut owed) {
                        warn!(
                            ctx,
                            "upload pass failed: {e}; retrying in {}s",
                            RETRY_AFTER.as_secs()
                        );
                    }
                }
            }
        }
        Ok(true)
    })?;
    // Stopping cleanly (daemon shutdown, changed sources): don't leave the catalog behind.
    if !args.dry_run {
        flush_pending_catalog(ctx, &ix);
    }
    Ok(())
}

/// Publish a pending catalog now, ignoring the throttle. Failure is only a warning: the catalog
/// stays pending and the next run publishes it.
fn flush_pending_catalog(ctx: &Ctx, ix: &Index) {
    let Some(key) = ctx.profile.catalog_key() else {
        return;
    };
    if !ix.catalog_pending().unwrap_or(false) {
        return;
    }
    let _guard = ctx
        .pass_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let result = ctx
        .profile
        .lock()
        .map_err(Into::into)
        .and_then(|_prefix_lock| {
            let id = ctx.profile.identity()?;
            ctx.rt
                .block_on(flush_catalog(
                    ix,
                    id,
                    CatalogOptions {
                        key: &key,
                        name: &ctx.profile.name,
                        min_interval: Duration::ZERO,
                    },
                ))
                .map_err(Box::<dyn std::error::Error + Send + Sync>::from)
        });
    match result {
        Ok(Some(n)) => say!(ctx, "  catalog: {n} file(s) recoverable"),
        Ok(None) => {}
        Err(e) => warn!(
            ctx,
            "final catalog publication failed: {e}; it stays pending"
        ),
    }
}

// ============================================================================
// daemon / service
// ============================================================================

/// One backup under the daemon: watch it, and when the watch fails (a missing source, say) record
/// the error and try again later, until asked to stop.
fn supervise_backup(
    ctx: &Ctx,
    args: UploadArgs,
    debounce_ms: u64,
    rescan: Option<Duration>,
    sup: &Supervisor,
) {
    let name = ctx.profile.name.as_str();
    while !sup.should_stop() {
        let meta = ctx.profile.meta();
        let r = if meta.sources.is_empty() {
            Err("no recorded sources".into())
        } else {
            absolute(&meta.sources.iter().map(PathBuf::from).collect::<Vec<_>>()).and_then(
                |roots| {
                    let plan = Plan {
                        roots,
                        excludes: meta.excludes,
                    };
                    watch(ctx, &plan, args, debounce_ms, Some(sup), rescan)
                },
            )
        };
        if let Err(e) = r {
            warn!(
                ctx,
                "backup stopped: {e}; retrying in {}s",
                RETRY_AFTER.as_secs()
            );
            sup.set_error(name, Some(e.to_string()));
            let until = Instant::now() + RETRY_AFTER;
            while Instant::now() < until && !sup.should_stop() {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

fn log(msg: &str) {
    eprintln!("{} daemon: {msg}", timestamp());
}

fn backups_with_sources(store: &Store) -> Vec<String> {
    store
        .names()
        .unwrap_or_default()
        .into_iter()
        .filter(|n| {
            !profile::read_meta(&store.profile_dir(n), n)
                .sources
                .is_empty()
        })
        .collect()
}

/// `daemon`: supervise every backup with recorded sources until SIGTERM/SIGINT.
fn run_daemon(
    store: &Store,
    rt: &Arc<tokio::runtime::Runtime>,
    pass_lock: &Arc<Mutex<()>>,
    args: UploadArgs,
    debounce_ms: u64,
    rescan_hours: u64,
) -> AnyResult<()> {
    let dir = store.root();
    let _lock = daemon::acquire_lock(dir)?;
    daemon::install_signal_handlers();
    let rescan = (rescan_hours > 0).then(|| Duration::from_secs(rescan_hours * 3600));
    let initial = backups_with_sources(store);
    let sup = Arc::new(Supervisor::start(dir, &initial)?);
    log(&format!(
        "started (pid {}, data {}, {} backup(s), rescan every {rescan_hours}h)",
        std::process::id(),
        dir.display(),
        initial.len()
    ));
    type Running = Vec<(String, std::thread::JoinHandle<()>)>;
    let start = |name: &str, running: &mut Running| -> AnyResult<()> {
        let ctx = open_ctx(store, name, rt, pass_lock, true, true)?;
        let sup = Arc::clone(&sup);
        running.push((
            name.to_string(),
            std::thread::spawn(move || supervise_backup(&ctx, args, debounce_ms, rescan, &sup)),
        ));
        Ok(())
    };
    let mut running: Running = Vec::new();
    for name in &initial {
        start(name, &mut running)?;
    }
    let mut next_discovery = Instant::now() + Duration::from_secs(15);
    let mut next_poll = Instant::now();
    while !sup.should_stop() {
        std::thread::sleep(Duration::from_millis(200));
        let now = Instant::now();
        if now >= next_poll {
            next_poll = now + Duration::from_secs(1);
            sup.poll_paused();
        }
        if now >= next_discovery {
            next_discovery = now + Duration::from_secs(15);
            for name in backups_with_sources(store) {
                if !running.iter().any(|(n, _)| *n == name) {
                    log(&format!("new backup {name:?}"));
                    sup.add_backup(&name);
                    start(&name, &mut running)?;
                }
            }
        }
    }
    log("stopping: finishing work in flight");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && running.iter().any(|(_, h)| !h.is_finished()) {
        std::thread::sleep(Duration::from_millis(100));
    }
    sup.shutdown();
    log("stopped");
    Ok(())
}

/// `service install|uninstall|status`.
fn service_cmd(cmd: &ServiceCmd, data_root: &Path) -> AnyResult<ExitCode> {
    let home = dirs::home_dir().ok_or("cannot determine the home directory")?;
    let spec = ServiceSpec {
        exe: std::env::current_exe()?,
        data: service::absolute(data_root)?,
        home,
    };
    match cmd {
        ServiceCmd::Install { no_load } => {
            let path = service::install(&spec, !no_load)?;
            println!(
                "installed {}{}",
                path.display(),
                if *no_load { " (not loaded)" } else { "" }
            );
        }
        ServiceCmd::Uninstall { no_load } => {
            let removed = service::uninstall(&spec, !no_load)?;
            println!(
                "{}",
                if removed {
                    "uninstalled"
                } else {
                    "not installed"
                }
            );
        }
        ServiceCmd::Status => {
            let st = service::status(&spec, true)?;
            println!(
                "service: {} ({})",
                if st.installed {
                    "installed"
                } else {
                    "not installed"
                },
                st.path.display()
            );
            if let Some(loaded) = st.loaded {
                println!("loaded: {}", if loaded { "yes" } else { "no" });
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

// ============================================================================
// restore
// ============================================================================

/// Restore `path`'s last uploaded version from a self-hosted server (see `profile::restore`).
fn restore(ctx: &Ctx, path: &Path, to: &Path) -> AnyResult<()> {
    let n = profile::restore(&ctx.profile, ctx.rt.handle(), path, to)?;
    let key = profile::canonical_path(path)?;
    say!(
        ctx,
        "restored {} → {} ({n} bytes, verified)",
        key.display(),
        to.display()
    );
    Ok(())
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
    meta: &ProfileMeta,
    backblaze: bool,
    identity_exists: bool,
    registered: bool,
    options: StatusOptions<'_>,
) -> AnyResult<HealthReport> {
    Ok(evaluate_profile_health(
        ix,
        dir,
        meta,
        ProfileFlags {
            backblaze,
            registered,
            identity_exists,
        },
        HealthLimits {
            max_age_hours: options.max_age_hours,
            max_drive_absence_days: options.max_drive_absence_days,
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
    let backblaze = ctx.profile.targets_backblaze();
    let registered = ctx.profile.identity().is_ok();
    let ix = ctx.profile.index()?;
    let meta = ctx.profile.meta();
    let report = health_report(
        &ix,
        &ctx.profile.root,
        &meta,
        backblaze,
        ctx.profile.identity_path().exists(),
        registered,
        options,
    )?;
    let holds = report.conditions;
    match ctx.profile.identity() {
        Ok(id) => out(&format!(
            "host: account={} cluster={} hguid={} server={}",
            id.account_id,
            id.cluster_num,
            id.hguid,
            ctx.profile.meta().server.unwrap_or_else(|| "?".into())
        )),
        Err(_) => {
            out("host: not registered (run `bzclient signin`)");
        }
    }
    let recovery = match ctx.profile.recovery_state() {
        RecoveryState::Unregistered => None,
        RecoveryState::Unsupported => Some("unsupported (Backblaze destination)"),
        RecoveryState::Ready => Some("ready"),
        RecoveryState::NotSetUp => Some("not set up — run `bzclient recovery setup` (this backup's data key is escrowed with the server)"),
    };
    if let Some(state) = recovery {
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
        ctx.profile.name,
        ctx.profile.root.display()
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
        notify_transitions(
            options.notify_cmd,
            &ctx.profile.root,
            &ctx.profile.name,
            &holds,
        )?;
    }
    if check && !holds.is_empty() {
        print_holds("", &holds);
        return Ok(ExitCode::from(1));
    }
    Ok(ExitCode::SUCCESS)
}
