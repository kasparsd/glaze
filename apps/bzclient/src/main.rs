//! bzclient — cross-platform (Windows / macOS / Linux) Backblaze personal-backup client.
//!
//! Protocol: bzkit (self-hosted backups and Backblaze upload).
//! Engine: bzengine (kernel change feeds, SQLite dirty gate, parallel sealing).
//!
//! Upload passes pipeline CPU and network: a worker thread seals the next batch (parallel AES)
//! while the current one is in flight, through a 2-slot channel, so memory stays bounded to a few
//! batches regardless of how much is queued.

use bzengine::app::{
    condition_kind, evaluate_profile_health, human_age, ConditionKind, HealthCondition,
    HealthLimits, HealthReport, ProfileFlags, HEALTH_CONDITIONS,
};
use bzengine::backup::{flush_catalog, upload_pass, BackupOptions, CatalogOptions};
use bzengine::daemon::{self, DaemonState, Supervisor, Turns};
use bzengine::excludes::Excludes;
use bzengine::index::Index;
use bzengine::profile::{
    self, CatalogOutcome, MachineCheck, Profile, ProfileMeta, RecoverOutcome, RecoveryOutcome,
    RecoveryState, SigninRequest, Store, VersionSelector,
};
use bzengine::recovery::RecoveryKey;
use bzengine::scan::{self, ScanReport};
use bzengine::service::{self, ServiceSpec};
use bzengine::upload::{self, UploadOptions};
use bzengine::watch::WatchEvent;
use bzkit::crypto;
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod restore_account;

type AnyResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Parser)]
#[command(
    name = "bzclient",
    version,
    about = "Low-CPU Backblaze personal-backup client (Windows/macOS/Linux)"
)]
struct Cli {
    /// Local state directory (holds one subdirectory per backup profile).
    #[arg(long, global = true, env = "BZCLIENT_DATA")]
    data: Option<PathBuf>,
    /// Backup profile: an isolated backup (own identity, key and index) under --data,
    /// created on first use. Many profiles can target one destination; `status --all` lists them.
    #[arg(
        long,
        global = true,
        env = "BZCLIENT_PROFILE",
        default_value = "default"
    )]
    profile: String,
    /// Worker threads for hashing/encryption (default: all cores but one).
    #[arg(long, global = true)]
    threads: Option<usize>,
    /// Whether --profile/BZCLIENT_PROFILE named a backup (else the command picks the
    /// only one, see [`resolve_backup`]).
    #[arg(skip)]
    profile_explicit: bool,
    /// Whether --profile was typed. `remove` insists: an exported BZCLIENT_PROFILE
    /// must not decide what gets removed.
    #[arg(skip)]
    profile_typed: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sign in (password → SMS/TOTP) and register this machine as a backup host.
    Signin {
        /// Destination: your server's URL (e.g. https://backup.example.com), or `production`
        /// for Backblaze. Recorded in the profile; defaults to the profile's recorded server.
        #[arg(long, env = "BZCLIENT_SERVER")]
        server: Option<String>,
        #[arg(long)]
        email: String,
        /// Host name to register (default: this machine's name).
        #[arg(long)]
        host: Option<String>,
        /// What to call this backup, spaces and all ("Home NAS"). `--profile` stays its id.
        #[arg(long)]
        label: Option<String>,
        /// Password. DISCOURAGED as a flag: it shows in `ps` and in shell history. Prefer the
        /// prompt, --password-stdin or the BZ_PASSWORD environment variable.
        #[arg(long, env = "BZ_PASSWORD", hide_env_values = true)]
        password: Option<String>,
        /// Read the password from the first line of stdin (the code, if asked for, is the next).
        #[arg(long, conflicts_with_all = ["password", "json"])]
        password_stdin: bool,
        /// Second-factor code (else prompted). DISCOURAGED as a flag, like --password; the
        /// environment variable is BZ_CODE.
        #[arg(long, env = "BZ_CODE", hide_env_values = true)]
        code: Option<String>,
        /// Speak JSON lines on stdout and read each answer as one line on stdin; nothing is
        /// prompted and human text goes to stderr (docs/approach/macos-app.md).
        #[arg(long)]
        json: bool,
        /// Register again even though this backup is already registered. The old keys are
        /// kept (under keys/old), but files already uploaded can no longer be restored
        /// through this backup; usually you want `recover` or a new --profile name instead.
        #[arg(long)]
        force: bool,
    },
    /// Reconcile the index with the filesystem (stat-only; no upload).
    Scan {
        #[command(flatten)]
        sources: Sources,
        #[command(flatten)]
        filters: Filters,
    },
    /// Scan, then upload everything new or changed. Records the paths and excludes in the
    /// profile, so a later bare `backup` (or `backup --all`) replays them.
    /// Uploads to Backblaze use the official client's format.
    Backup {
        #[command(flatten)]
        sources: Sources,
        #[command(flatten)]
        filters: Filters,
        #[command(flatten)]
        upload: UploadArgs,
    },
    /// Back up, then keep backing up as files change (event-driven; idle ≈ 0 CPU).
    /// With --all, one watch loop per profile shares the --threads budget.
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
    /// Restore a file from a self-hosted glaze server and verify it before writing to --to (Backblaze: `restore-account`).
    Restore {
        /// The file as it was backed up.
        path: PathBuf,
        /// Where to write the restored bytes (must not exist).
        #[arg(long)]
        to: PathBuf,
        /// Restore an earlier version: the `uploaded_at` time `ls` shows, or an index (0 is the
        /// latest, 1 the one before). Default: the latest.
        #[arg(long)]
        version: Option<String>,
    },
    /// Restore files from a Backblaze account's backups the way the official Restore App does:
    /// sign in (password and second factor), choose a computer, pick files or folders, download
    /// each from the vault and verify its SHA-1. Needs no local backup. With no PATH and no
    /// --computer it only lists the account's computers; `--browse` lists a folder.
    RestoreAccount {
        /// Destination: `production` (Backblaze) or the URL of a server speaking the official
        /// protocol (a local emulator in tests).
        #[arg(long, env = "BZCLIENT_SERVER", default_value = "production")]
        server: String,
        #[arg(long, env = "BZ_EMAIL")]
        email: String,
        /// Password. DISCOURAGED as a flag: it shows in `ps` and in shell history. Prefer the
        /// prompt, --password-stdin or the BZ_PASSWORD environment variable.
        #[arg(long, env = "BZ_PASSWORD", hide_env_values = true)]
        password: Option<String>,
        /// Read the password from the first line of stdin (the code, if asked for, is the next).
        #[arg(long, conflicts_with = "password")]
        password_stdin: bool,
        /// Second-factor code (else prompted). DISCOURAGED as a flag, like --password; the
        /// environment variable is BZ_CODE.
        #[arg(long, env = "BZ_CODE", hide_env_values = true)]
        code: Option<String>,
        /// The computer to restore from: its hguid or part of its name.
        #[arg(long)]
        computer: Option<String>,
        /// List this folder of the computer's tree (`""` is the root) and stop.
        #[arg(long, value_name = "PATH")]
        browse: Option<String>,
        /// Where to write: a directory (the full paths are recreated under it), or, for one
        /// file, the new file's path. Nothing is overwritten.
        #[arg(long)]
        to: Option<PathBuf>,
        /// Save the server's list of what a restore would download, and download nothing.
        #[arg(long, value_name = "FILE", conflicts_with = "to")]
        save_list: Option<PathBuf>,
        /// Files or folders to restore, as the server shows them (e.g. C:\users\me\a.txt).
        paths: Vec<String>,
    },
    /// List the files a backup can restore, including ones deleted locally, with their versions.
    Ls {
        /// Only this file or directory (and what is under it).
        #[arg(long = "under", alias = "path-prefix", value_name = "PATH")]
        under: Option<PathBuf>,
        /// One JSON object on stdout (the contract in docs/approach/macos-app.md).
        #[arg(long)]
        json: bool,
    },
    /// Move a backup whose state was copied from another Mac (Migration Assistant) to this one:
    /// re-read the server catalog, skip past every fileId the server may hold, and resume
    /// uploads. Until then `moved` health holds and nothing uploads.
    Takeover,
    /// Stop backing up `--profile <name>` from this machine. Its keys and index move to
    /// `<data>/removed/`; nothing is deleted, and files already uploaded stay on the server.
    Remove,
    /// Set up (or rotate) this backup's recovery key: a new data key wrapped by a new recovery key,
    /// stored on your server with the encrypted catalog. Run once for a backup signed in before
    /// recovery existed; run again to rotate a recovery key that may have leaked.
    Recovery {
        #[command(subcommand)]
        cmd: RecoveryCmd,
    },
    /// Change what this backup covers without running it.
    Sources {
        #[command(subcommand)]
        cmd: SourcesCmd,
    },
    /// Recover a self-hosted backup onto this machine. Sign in, pick the backup, and enter
    /// its recovery key. Rebuilds the index into an unused --profile for `restore` and `backup`.
    Recover {
        #[arg(long, env = "BZCLIENT_SERVER")]
        server: String,
        #[arg(long)]
        email: String,
        /// The backup to recover: its name (profile name on the old machine) or hguid.
        /// Omit when the account has only one recoverable backup.
        #[arg(long)]
        backup: Option<String>,
        /// Password. DISCOURAGED as a flag: it shows in `ps` and in shell history. Prefer the
        /// prompt, --password-stdin or the BZ_PASSWORD environment variable.
        #[arg(long, env = "BZ_PASSWORD", hide_env_values = true)]
        password: Option<String>,
        /// Read the password from the first line of stdin (the code, if asked for, is the next).
        #[arg(long, conflicts_with = "password")]
        password_stdin: bool,
        /// Second-factor code (else prompted). DISCOURAGED as a flag; the environment variable
        /// is BZ_CODE.
        #[arg(long, env = "BZ_CODE", hide_env_values = true)]
        code: Option<String>,
        /// The recovery key (else prompted). DISCOURAGED as a flag: it shows in `ps` and in
        /// shell history, and it opens the whole backup. The environment variable is
        /// BZ_RECOVERY_KEY.
        #[arg(long, env = "BZ_RECOVERY_KEY", hide_env_values = true)]
        recovery_key: Option<String>,
    },
    /// Audit local files against the existing index without scanning or uploading.
    Verify {
        paths: Vec<PathBuf>,
        #[arg(long)]
        check_sha1: bool,
    },
    /// Take over the official Backblaze client's backup as the same computer (its "Inherit
    /// Backup State"): same hguid and host key, its backup log and fileIds continued, and every
    /// file it already uploaded known, so only new and changed files are uploaded next.
    /// `--dry-run` only reads and reports. Stop and disable the official client first. Creates
    /// the backup named by `--profile` (default `default`), which must not exist yet. Nothing is
    /// sent to Backblaze and nobody is signed in (docs/approach/protocol-parity.md).
    Inherit {
        /// Read and report only: change nothing, create nothing.
        #[arg(long)]
        dry_run: bool,
        /// The official client's `bzdata` folder (default: macOS
        /// /Library/Backblaze.bzpkg/bzdata, Windows C:\ProgramData\Backblaze\bzdata). A
        /// read-only copy works too.
        #[arg(long, value_name = "DIR")]
        from: Option<PathBuf>,
        /// Hash the files whose size and time match and compare with the logged SHA-1
        /// (`--dry-run` only).
        #[arg(long)]
        verify_sha1: bool,
        /// One JSON object on stdout (schema in apps/bzclient/README.md).
        #[arg(long)]
        json: bool,
        /// How many examples to keep per list (`--dry-run` only).
        #[arg(long, default_value_t = bzengine::inherit::DEFAULT_SAMPLES)]
        samples: usize,
        /// Where the official install keeps `userPub.pem` and `bzinstall.xml`, if not next to
        /// the `bzdata` folder or at the usual place.
        #[arg(long, value_name = "DIR")]
        install_dir: Option<PathBuf>,
        /// The host public key file (SPKI PEM), instead of the install's `userPub.pem`.
        #[arg(long, value_name = "FILE")]
        public_key: Option<PathBuf>,
        /// Destination: `production` (Backblaze, the default), or the URL of a server speaking
        /// the official protocol (a local emulator in tests).
        #[arg(long, env = "BZCLIENT_SERVER", default_value = "production")]
        server: String,
        /// Go on past fileId conflicts and other-OS paths (the conflicting claim is dropped and
        /// that path gets a fresh id; other-OS paths are not imported).
        #[arg(long)]
        lenient: bool,
        /// Don't check that the official client is stopped. Only for a copy taken from a
        /// machine where it is stopped for good.
        #[arg(long)]
        skip_running_check: bool,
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
        /// Write the log to this file (stdout and stderr are redirected to it) and rotate it
        /// at about 5 MB, keeping one old copy as `<file>.1`. `service install` sets this.
        #[arg(long)]
        log_file: Option<PathBuf>,
        /// Same as `--log-file <data>/logs/daemon.log`, creating the directory. For a service
        /// definition that can't hold the user's home path (the plist inside Glaze.app).
        #[arg(long, conflicts_with = "log_file")]
        log_in_data: bool,
    },
    /// Stop the daemon from starting new passes (a batch in flight finishes). `resume` undoes it.
    Pause,
    /// Let the daemon start passes again.
    Resume,
    /// Which protected places (Mail, Messages, Safari, Photos library) this process can read.
    /// Exits 0 either way; the app polls it while asking for Full Disk Access.
    Access {
        /// Print one JSON object (`v`, `full_disk_access`, `places`) instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Install, remove or inspect the login service that runs the daemon.
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
    /// Show identity and index state (use --all for every backup, --check for health conditions).
    Status {
        /// Summarize every profile under --data, not just the active one.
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
        /// Maximum hours since the last completed backup pass before `stale` holds. Default: the
        /// running daemon's limit (see `daemon.json`), else $BZCLIENT_MAX_AGE_HOURS, else 26.
        #[arg(long)]
        max_age_hours: Option<u64>,
        /// Days a source volume may stay disconnected before `drives` holds. Default: the
        /// daemon's limit, else $BZCLIENT_MAX_DRIVE_ABSENCE_DAYS, else 7.
        #[arg(long)]
        max_drive_absence_days: Option<u64>,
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
    /// Restart the running daemon (after Full Disk Access is turned on). Does nothing if it
    /// isn't running.
    Restart,
}

#[derive(Subcommand)]
enum RecoveryCmd {
    /// Create a recovery key (rotating the data key) and upload the envelope and catalog.
    Setup {
        /// Print one JSON line (`v`, `recovery_key`, `retired_keys`, `catalog_published`,
        /// `warning`) instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum SourcesCmd {
    /// Replace the recorded sources without scanning or uploading. The recorded excludes are kept.
    Set {
        /// The new sources; a path that is not there (an unplugged drive) is still recorded.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Say which of these folders would be skipped whole (the fixed skip rules and this
    /// backup's excludes), so nothing in them would be uploaded. Changes nothing.
    Check {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Print `{"v":1,"skipped":[...]}`, the paths as given.
        #[arg(long)]
        json: bool,
    },
}

/// Which paths a scan/backup/watch covers: explicit paths (recorded in the profile), none (replay
/// the profile's recorded paths), or `--all` (every profile, each with its recorded paths).
#[derive(Args)]
struct Sources {
    /// Paths to cover (omit to reuse the paths recorded for this profile).
    paths: Vec<PathBuf>,
    /// Run for every profile under --data, each with its recorded paths and excludes.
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
    /// End a pass after this many consecutive batches that both tries (the slot's target, then
    /// its fallback) failed. The official client ends the pass after the first.
    #[arg(long, default_value_t = 1)]
    max_failures: usize,
    /// Batches on the wire at once, 1 to 4. The official client has up to 4 upload threads, each
    /// with its own target, and so does Glaze by default.
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..=4))]
    batches_in_flight: u8,
    /// Send the hourly update check (`clientversion.xml`) on a Backblaze destination. Off by
    /// default: the official client attaches a report of the computer (`bzpostinfo`) to it, and
    /// Glaze does not upload that unless asked. Nothing else depends on the check.
    #[arg(long)]
    post_client_info: bool,
}

/// A pass that ended with files still waiting because the upload service refused them (or no
/// upload target could be had). It is an error, not a quiet exit 0: the command exits 1, and a
/// daemon retries after [`RETRY_AFTER`] instead of waiting for the next file change.
#[derive(Debug)]
struct PassIncomplete(String);

impl std::fmt::Display for PassIncomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PassIncomplete {}

struct Ctx {
    /// The active profile: its keys, identity, index and metadata.
    profile: Profile,
    /// One runtime shared by every profile (`watch --all` runs a loop per profile).
    rt: Arc<tokio::runtime::Runtime>,
    /// Serializes upload passes across profiles: sealing already fans out over the shared
    /// --threads pool, so concurrent passes would only add memory and network contention.
    /// In the daemon a long pass gives way to the others (see [`TURN`]).
    turns: Arc<Turns>,
    /// Which backup was opened ([`Profile::instance`]): the name may be reused while we run.
    instance: String,
    /// Output prefix (`[name] `) when several prefixes report to one terminal.
    tag: String,
    /// Timestamp every line (the daemon's log).
    stamp: bool,
}

fn timestamp() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Ctx {
    /// The backup we opened no longer exists; nothing held open for it may be used again.
    fn removed(&self) -> bool {
        self.profile.replaced(&self.instance)
    }

    /// Removed, or about to be: stop what we're doing and let go of its files.
    fn leaving(&self) -> bool {
        self.removed() || self.profile.removal_pending()
    }

    /// The line prefix: timestamp (daemon only) then tag.
    fn lead(&self) -> String {
        if self.stamp {
            format!("{} {}", timestamp(), self.tag)
        } else {
            self.tag.clone()
        }
    }

    /// Resolve what to cover: explicit paths are made absolute and recorded (with their
    /// excludes) in `profile.json`; no paths replays what was recorded. Roots that are not there
    /// (an unplugged drive) are set aside in `Plan::absent` and warned about, not fatal; only
    /// explicit paths that *all* miss are an error (a typo).
    fn plan(&self, paths: &[PathBuf], f: &Filters, record: bool, keep: bool) -> AnyResult<Plan> {
        if paths.is_empty() {
            let meta = self.profile.meta();
            if meta.sources.is_empty() {
                return Err(format!(
                    "no paths given and profile {:?} has none recorded — pass the paths to back up",
                    self.profile.name
                )
                .into());
            }
            let excludes = if f.excludes.is_empty() {
                meta.excludes
            } else {
                f.excludes.clone()
            };
            let sources: Vec<PathBuf> = meta.sources.iter().map(PathBuf::from).collect();
            return Plan::from_sources(&sources, excludes);
        }
        // `keep`: a dry run that names no excludes must not wipe the recorded ones.
        let excludes = if keep && f.excludes.is_empty() {
            self.profile.meta().excludes
        } else {
            f.excludes.clone()
        };
        let plan = Plan::from_sources(paths, excludes)?;
        if plan.roots.is_empty() {
            return Err(format!(
                "{}: no such file or directory (nothing to back up: none of the given paths exists)",
                plan.absent[0].display()
            )
            .into());
        }
        if record {
            let mut meta = self.profile.meta();
            meta.sources = plan
                .roots
                .iter()
                .chain(&plan.absent)
                .map(|p| p.display().to_string())
                .collect();
            meta.excludes.clone_from(&plan.excludes);
            self.profile.save_meta(&meta)?;
        }
        Ok(plan)
    }
}

/// The resolved roots and exclude globs of one profile's scan/backup/watch.
struct Plan {
    /// Roots that exist now: scanned and watched.
    roots: Vec<PathBuf>,
    /// Roots that don't exist now (a drive that isn't plugged in): skipped, recorded in the
    /// index, and re-checked while watching.
    absent: Vec<PathBuf>,
    excludes: Vec<String>,
}

impl Plan {
    /// Split `sources` into those present and those absent, each in canonical form.
    fn from_sources(sources: &[PathBuf], excludes: Vec<String>) -> AnyResult<Plan> {
        let (mut roots, mut absent) = (Vec::new(), Vec::new());
        for p in sources {
            // Canonical, so the scan and the FSEvents-driven daemon index the same paths.
            let canon = profile::canonical_path(p)
                .map_err(|e| format!("cannot resolve source {}: {e}", p.display()))?;
            if p.exists() {
                roots.push(canon);
            } else {
                absent.push(canon);
            }
        }
        Ok(Plan {
            roots,
            absent,
            excludes,
        })
    }

    /// Record which roots are absent in the index (health uses it to time the grace period) and
    /// warn about each, so a partial backup is never silent.
    fn note_absent(&self, ctx: &Ctx, ix: &Index) {
        let text = |ps: &[PathBuf]| -> Vec<String> {
            ps.iter().map(|p| p.display().to_string()).collect()
        };
        let _ = ix.note_absent_roots(
            &text(&self.absent),
            &text(&self.roots),
            chrono::Utc::now().timestamp(),
        );
        for a in &self.absent {
            eprintln!(
                "{}warning: {} is not connected; skipping it (the other sources back up)",
                ctx.lead(),
                a.display()
            );
        }
    }
}

/// Print a line, tagged with the profile name when several profiles share the terminal.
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
    let matches = Cli::command().get_matches();
    let mut cli = Cli::from_arg_matches(&matches).unwrap_or_else(|err| err.exit());
    warn_secret_flags(&matches);
    let source = matches.value_source("profile");
    cli.profile_explicit = source != Some(clap::parser::ValueSource::DefaultValue);
    cli.profile_typed = source == Some(clap::parser::ValueSource::CommandLine);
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
        Cmd::Access { json } => return access_cmd(*json),
        Cmd::Remove => {
            if !cli.profile_typed {
                return Err("name the backup to remove: --profile <name>".into());
            }
            let store = Store::at(&data_root);
            let moved = store.remove(&cli.profile)?;
            println!(
                "removed backup {:?}; its keys and index are kept in {}",
                cli.profile,
                moved.display()
            );
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }
    if let Cmd::Verify { paths, check_sha1 } = &cli.cmd {
        let profile = if cli.profile_explicit {
            cli.profile.clone()
        } else {
            resolve_backup(&Store::at(&data_root), None)?
        };
        return verify(&data_root, &profile, paths, *check_sha1);
    }
    if let Cmd::RestoreAccount {
        server,
        email,
        mut password,
        password_stdin,
        code,
        computer,
        browse,
        to,
        save_list,
        paths,
    } = cli.cmd
    {
        if password_stdin {
            password = Some(read_password_stdin()?);
        }
        return restore_account::run(restore_account::Args {
            server,
            email,
            password,
            code,
            computer,
            browse,
            paths,
            to,
            save_list,
        });
    }
    if let Cmd::Inherit {
        dry_run,
        from,
        verify_sha1,
        json,
        samples,
        install_dir,
        public_key,
        server,
        lenient,
        skip_running_check,
    } = &cli.cmd
    {
        if *dry_run {
            return inherit_dry_run(
                &data_root,
                &cli.profile,
                from.as_deref(),
                *verify_sha1,
                *json,
                *samples,
            );
        }
        return inherit_apply(
            &data_root,
            &cli.profile,
            &InheritArgs {
                from: from.as_deref(),
                install_dir: install_dir.as_deref(),
                public_key: public_key.as_deref(),
                server,
                lenient: *lenient,
                skip_running_check: *skip_running_check,
                json: *json,
            },
        );
    }
    // Commands that only read or change an existing backup never create one: a typo'd name is
    // "no such backup", not a fresh empty profile.
    let existing_only = matches!(
        cli.cmd,
        Cmd::Restore { .. }
            | Cmd::Ls { .. }
            | Cmd::Status { .. }
            | Cmd::Takeover
            | Cmd::Recovery { .. }
            | Cmd::Sources { .. }
    );
    let store = if existing_only {
        Store::at(&data_root)
    } else {
        Store::open(&data_root)?
    };

    // `status --all` reports across profiles, so it doesn't select one. So does a bare
    // `status` when there are several: answering for just one would hide a failing other.
    let several_unnamed = !cli.profile_explicit && store.used_names()?.len() > 1;
    let every_backup = matches!(cli.cmd, Cmd::Status { all, .. } if all || several_unnamed);
    if let (
        true,
        Cmd::Status {
            check,
            quiet,
            json,
            max_age_hours,
            max_drive_absence_days,
            notify_cmd,
            ..
        },
    ) = (every_backup, &cli.cmd)
    {
        let limits = HealthLimits::resolve(store.root(), *max_age_hours, *max_drive_absence_days);
        if *json {
            let report = bzengine::status::report(&store, limits)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(ExitCode::SUCCESS);
        }
        return status_all(
            &store,
            if several_unnamed { "" } else { &cli.profile },
            StatusOptions {
                check: *check,
                quiet: *quiet,
                limits,
                full_disk_access: daemon::full_disk_access(store.root()),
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
    let turns: Arc<Turns> = Arc::default();

    // `scan|backup|watch --all` fan out over every profile with recorded paths.
    match &cli.cmd {
        Cmd::Scan { sources, .. } | Cmd::Backup { sources, .. } | Cmd::Watch { sources, .. }
            if sources.all =>
        {
            run_all(&cli.cmd, &store, &rt, &turns)?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }

    if let Cmd::Daemon {
        upload,
        debounce_ms,
        rescan_hours,
        log_file,
        log_in_data,
    } = &cli.cmd
    {
        let in_data = log_in_data.then(|| {
            let path = daemon_log_in_data(store.root());
            if let Some(dir) = path.parent() {
                // A failure shows up when the daemon opens the log, with the path in the message.
                let _ = bzengine::perm::create_dir_all(dir);
            }
            path
        });
        return run_daemon(
            &store,
            &rt,
            &turns,
            *upload,
            *debounce_ms,
            *rescan_hours,
            log_file.as_deref().or(in_data.as_deref()),
        )
        .map(|()| ExitCode::SUCCESS);
    }

    let profile = match &cli.cmd {
        _ if cli.profile_explicit => cli.profile.clone(),
        Cmd::Restore { path, .. } => resolve_backup(&store, Some(path))?,
        Cmd::Ls { .. }
        | Cmd::Status { .. }
        | Cmd::Scan { .. }
        | Cmd::Backup { .. }
        | Cmd::Watch { .. }
        | Cmd::Push { .. }
        | Cmd::Takeover
        | Cmd::Recovery { .. }
        | Cmd::Sources { .. } => resolve_backup(&store, None)?,
        // `signin` and `recover` make a backup: unnamed, it is `default`.
        _ => cli.profile.clone(),
    };
    let ctx = open_ctx(&store, &profile, &rt, &turns, false, false, !existing_only)?;

    match cli.cmd {
        Cmd::Signin {
            server,
            email,
            host,
            label,
            mut password,
            password_stdin,
            code,
            json,
            force,
        } => {
            let label = label.as_deref();
            if password_stdin {
                password = Some(read_password_stdin()?);
            }
            if json {
                return Ok(signin_json(&ctx, server, &email, host, label, force));
            }
            let answers = Answers { password, code };
            signin(&ctx, server, &email, host, label, &answers, force)?;
        }
        Cmd::Restore { path, to, version } => restore(&ctx, &path, &to, version.as_deref())?,
        Cmd::Ls { under, json } => return ls(&ctx, under.as_deref(), json),
        Cmd::Takeover => takeover(&ctx)?,
        Cmd::Recovery {
            cmd: RecoveryCmd::Setup { json },
        } => recovery_setup(&ctx, json)?,
        Cmd::Sources {
            cmd: SourcesCmd::Set { paths },
        } => sources_set(&ctx, &paths)?,
        Cmd::Sources {
            cmd: SourcesCmd::Check { paths, json },
        } => sources_check(&ctx, &data_root, &paths, json)?,
        Cmd::Recover {
            server,
            email,
            backup,
            mut password,
            password_stdin,
            code,
            recovery_key,
        } => {
            if password_stdin {
                password = Some(read_password_stdin()?);
            }
            recover(
                &ctx,
                &server,
                &email,
                backup.as_deref(),
                &Answers { password, code },
                recovery_key,
            )?
        }
        Cmd::Scan { sources, filters } => {
            let plan = ctx.plan(&sources.paths, &filters, false, false)?;
            run_scan(&ctx, &plan)?;
        }
        Cmd::Backup {
            sources,
            filters,
            upload,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true, upload.dry_run)?;
            run_backup(&ctx, &plan, upload)?;
        }
        Cmd::Push { files, upload } => {
            let ix = ctx.profile.index()?;
            let none = Excludes::new(Vec::new(), &[], &[])?; // explicit files: no exclude rules
            let r = scan::scan_paths(&ix, &absolute(&files)?, &none)?;
            print_scan(&ctx, &r);
            pass(&ctx, &ix, upload, Duration::ZERO, None)?;
        }
        Cmd::Watch {
            sources,
            filters,
            upload,
            debounce_ms,
        } => {
            let plan = ctx.plan(&sources.paths, &filters, true, false)?;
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
                    limits: HealthLimits::resolve(
                        store.root(),
                        max_age_hours,
                        max_drive_absence_days,
                    ),
                    full_disk_access: daemon::full_disk_access(store.root()),
                    notify_cmd: notify_cmd.as_deref(),
                },
            )
        }
        Cmd::Verify { .. }
        | Cmd::RestoreAccount { .. }
        | Cmd::Inherit { .. }
        | Cmd::Daemon { .. }
        | Cmd::Pause
        | Cmd::Resume
        | Cmd::Remove
        | Cmd::Service { .. }
        | Cmd::Access { .. } => {
            unreachable!("handled before a backup is opened")
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn open_ctx(
    store: &Store,
    name: &str,
    rt: &Arc<tokio::runtime::Runtime>,
    turns: &Arc<Turns>,
    tagged: bool,
    stamp: bool,
    create: bool,
) -> AnyResult<Ctx> {
    let profile = if create {
        store.profile(name)?
    } else {
        store.existing_profile(name)?
    };
    Ok(Ctx {
        instance: profile.instance(),
        profile,
        rt: Arc::clone(rt),
        turns: Arc::clone(turns),
        tag: if tagged {
            format!("[{name}] ")
        } else {
            String::new()
        },
        stamp,
    })
}

fn run_scan(ctx: &Ctx, plan: &Plan) -> AnyResult<()> {
    let ix = ctx.profile.index()?;
    plan.note_absent(ctx, &ix);
    let r = scan::scan(&ix, &plan.roots, &ctx.profile.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    Ok(())
}

fn run_backup(ctx: &Ctx, plan: &Plan, upload: UploadArgs) -> AnyResult<()> {
    let ix = ctx.profile.index()?;
    plan.note_absent(ctx, &ix);
    let r = scan::scan(&ix, &plan.roots, &ctx.profile.excludes(&plan.excludes)?)?;
    print_scan(ctx, &r);
    pass(ctx, &ix, upload, Duration::ZERO, None)?;
    Ok(())
}

// ============================================================================
// --all: every profile with recorded paths
// ============================================================================

/// `scan|backup --all` run the profiles one after another; `watch --all` supervises one watch
/// loop per profile on its own thread. Profiles without recorded paths are skipped (they were
/// never backed up). One profile failing doesn't stop the others; the exit status reports it.
fn run_all(
    cmd: &Cmd,
    store: &Store,
    rt: &Arc<tokio::runtime::Runtime>,
    turns: &Arc<Turns>,
) -> AnyResult<()> {
    let mut ctxs = Vec::new();
    for name in store.names()? {
        let ctx = open_ctx(store, &name, rt, turns, true, false, false)?;
        let meta = ctx.profile.meta();
        if meta.sources.is_empty() {
            say!(
                ctx,
                "skipped: no recorded paths (run `backup <paths>` with this profile)"
            );
            continue;
        }
        let sources: Vec<PathBuf> = meta.sources.iter().map(PathBuf::from).collect();
        let plan = Plan::from_sources(&sources, meta.excludes)?;
        ctxs.push((ctx, plan));
    }
    if ctxs.is_empty() {
        return Err("no profile has recorded paths yet — run `backup <paths>` first".into());
    }

    let mut failed = Vec::new();
    match cmd {
        Cmd::Scan { .. } | Cmd::Backup { .. } => {
            for (ctx, plan) in ctxs {
                let r = match cmd {
                    Cmd::Backup { upload, .. } => run_backup(&ctx, &plan, *upload),
                    _ => run_scan(&ctx, &plan),
                };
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
                .map(|(ctx, plan)| {
                    std::thread::spawn(move || {
                        let r = watch(&ctx, &plan, upload, debounce_ms, None, None);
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
        Err(format!("failed for profile(es): {}", failed.join(", ")).into())
    }
}

// ============================================================================
// verify / status --all (read profiles without creating them)
// ============================================================================

/// `status --all`: one line per profile under --data (replaces a separate list command).
/// With `--check`, evaluate health conditions for every profile (or hold `unregistered` when
/// no profiles exist) and exit 1 if any profile has holding conditions.
fn verify(data: &Path, profile: &str, paths: &[PathBuf], check_sha1: bool) -> AnyResult<ExitCode> {
    if !profile::valid_name(profile) {
        return Err(format!("invalid profile name {profile:?}").into());
    }
    let dir = Store::at(data).profile_dir(profile);
    let meta = profile::read_meta(&dir, profile);
    let paths = if paths.is_empty() {
        meta.sources.iter().map(PathBuf::from).collect()
    } else {
        paths.to_vec()
    };
    if paths.is_empty() {
        return Err("no paths given and backup has no recorded sources".into());
    }
    let ix = Index::open_read_only(&dir.join("index.sqlite"))
        .map_err(|e| format!("cannot open the index of backup {profile:?}: {e}"))?;
    let excludes = Excludes::with_defaults(&meta.excludes, &[data])?;
    let plan = Plan::from_sources(&paths, Vec::new())?;
    if plan.roots.is_empty() {
        return Err(format!(
            "{}: no such file or directory (nothing to verify)",
            plan.absent[0].display()
        )
        .into());
    }
    for a in &plan.absent {
        eprintln!("warning: {} is not connected; not verified", a.display());
    }
    let r = bzengine::verify::verify(&ix, &plan.roots, &excludes, check_sha1)?;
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

/// `inherit --dry-run`: read the official client's state and report. Creates nothing, anywhere.
fn inherit_dry_run(
    data: &Path,
    profile: &str,
    from: Option<&Path>,
    verify_sha1: bool,
    json: bool,
    samples: usize,
) -> AnyResult<ExitCode> {
    use bzengine::inherit::{self, InheritError};
    let default = inherit::default_bzdata();
    let Some(bzdata) = from.map(Path::to_path_buf).or(default) else {
        return Err(
            "no default location for the official client's state on this OS: \
                    pass --from <bzdata dir>"
                .into(),
        );
    };
    // The Glaze index, if this backup has one: read-only, as `verify` opens it.
    if !profile::valid_name(profile) {
        return Err(format!("invalid profile name {profile:?}").into());
    }
    let dir = Store::at(data).profile_dir(profile);
    let opts = inherit::Options {
        samples,
        verify_sha1,
        glaze_index: Some(dir.join("index.sqlite")),
    };
    let report = inherit::inherit_dry_run(&bzdata, &opts).map_err(|e| match e {
        InheritError::PermissionDenied(p) => format!(
            "{}: permission denied. Copy the folder (a read-only copy is best, see \
             docs/protocol/capture-plan.md) and pass the copy with --from, or give this \
             terminal Full Disk Access in System Settings > Privacy & Security.",
            p.display()
        ),
        other => other.to_string(),
    })?;
    if !json {
        eprintln!("warning: {}", bzengine::profile::ONE_WRITER_WARNING);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", report.summary());
    }
    Ok(ExitCode::SUCCESS)
}

struct InheritArgs<'a> {
    from: Option<&'a Path>,
    install_dir: Option<&'a Path>,
    public_key: Option<&'a Path>,
    server: &'a str,
    lenient: bool,
    skip_running_check: bool,
    json: bool,
}

/// `inherit` without `--dry-run`: take over the official client's backup into `--profile`.
/// Exit 2 when it refuses (nothing written), 1 when it fails.
fn inherit_apply(data: &Path, profile: &str, a: &InheritArgs<'_>) -> AnyResult<ExitCode> {
    use bzengine::inherit::{self, ApplyError};
    let default = inherit::default_bzdata();
    let Some(bzdata) = a.from.map(Path::to_path_buf).or(default) else {
        return Err(
            "no default location for the official client's state on this OS: \
                    pass --from <bzdata dir>"
                .into(),
        );
    };
    let processes = inherit::running_official_processes;
    let req = inherit::ApplyRequest {
        data_root: data,
        profile,
        bzdata: &bzdata,
        install_dir: a.install_dir,
        public_key: a.public_key,
        server: a.server,
        lenient: a.lenient,
        skip_running_check: a.skip_running_check,
        processes: &processes,
    };
    if !a.json {
        // `--json` callers read stdout and stderr together: a machine contract has no prose.
        eprintln!("warning: {}", bzengine::profile::ONE_WRITER_WARNING);
    }
    match inherit::inherit_apply(&req) {
        Ok(report) => {
            if a.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", report.summary());
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(ApplyError::Refused(reasons)) => {
            eprintln!("{}", ApplyError::Refused(reasons));
            eprintln!("Nothing was written.");
            Ok(ExitCode::from(2))
        }
        Err(e @ ApplyError::Failed(_)) => Err(e.to_string().into()),
    }
}

#[derive(Clone, Copy)]
struct StatusOptions<'a> {
    check: bool,
    quiet: bool,
    limits: HealthLimits,
    /// Full Disk Access as the running daemon (else this process) sees it.
    full_disk_access: Option<bool>,
    notify_cmd: Option<&'a Path>,
}

/// The conditions that hold for `status --check`: everything except informational ones (an
/// unplugged drive within its grace period), which never alarm or notify.
fn alarming(conditions: Vec<HealthCondition>) -> Vec<HealthCondition> {
    conditions
        .into_iter()
        .filter(|(c, _)| condition_kind(c) != ConditionKind::Info)
        .collect()
}

fn status_all(store: &Store, active: &str, options: StatusOptions<'_>) -> AnyResult<ExitCode> {
    let StatusOptions { check, quiet, .. } = options;
    let names = store.used_names()?;
    if names.is_empty() {
        if check {
            let holds = vec![(
                "unregistered",
                "no profiles under this --data root yet — run `bzclient signin`".to_string(),
            )];
            print_holds("", &holds);
            return Ok(ExitCode::from(1));
        }
        println!("no profiles yet — run a command with --profile <name> (or just `backup`)");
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
            .and_then(|ix| ix.counts())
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
            let holds = alarming(report.conditions);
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

/// Explicit files for `push`: each must exist.
fn absolute(paths: &[PathBuf]) -> AnyResult<Vec<PathBuf>> {
    paths
        .iter()
        .map(|p| {
            if !p.exists() {
                return Err(format!(
                    "{}: no such file or directory (cannot push a file that isn't there)",
                    p.display()
                )
                .into());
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
    if r.deleted > 0 {
        say!(
            ctx,
            "  {} file(s) deleted locally (their uploaded versions stay)",
            r.deleted
        );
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
    label: Option<&str>,
    answers: &Answers,
    force: bool,
) -> AnyResult<()> {
    let _profile_lock = ctx.profile.lock()?;
    // Fail fast, before any prompt: signing in again would orphan the files already uploaded.
    profile::ensure_can_register(&ctx.profile, force)?;
    // Resolve the destination first: fail fast, before generating keys.
    let server = server
        .filter(|s| !s.is_empty()) // an empty BZCLIENT_SERVER means "not set"
        .or_else(|| ctx.profile.meta().server)
        .ok_or(
            "no destination — pass --server <url> (your server) or --server production (Backblaze)",
        )?;
    let host = host.unwrap_or_else(profile::default_host_name);
    let reg = ctx.rt.block_on(profile::register(
        &ctx.profile,
        &SigninRequest {
            server: &server,
            email,
            host: &host,
            attempts: 1,
            force,
        },
        |c| answers.answer(c),
    ))?;
    save_label(ctx, label);
    let id = &reg.identity;
    println!(
        "registered with {server}: account={} cluster={} hguid={} license={}",
        id.account_id,
        id.cluster_num,
        id.hguid,
        id.license.as_deref().unwrap_or("-")
    );
    println!(
        "profile {:?}: state in {}",
        ctx.profile.name,
        ctx.profile.root.display()
    );
    match reg.recovery {
        RecoveryOutcome::Unsupported => {
            println!("restore files from Backblaze with `bzclient restore-account`")
        }
        RecoveryOutcome::Ready(rk) => print_recovery_key(&rk),
        RecoveryOutcome::Failed(e) => println!(
            "warning: recovery not set up ({e}); run `bzclient recovery setup` once the server\n  \
             supports it. Until then this backup can be restored only from this machine."
        ),
    }
    Ok(())
}

/// The registration stands (and its recovery key must still be shown) even if the name
/// can't be written.
fn save_label(ctx: &Ctx, label: Option<&str>) {
    if let Some(label) = label {
        if let Err(e) = ctx.profile.save_label(label) {
            eprintln!("warning: the name {label:?} could not be saved ({e})");
        }
    }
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

/// Every `signin --json` line carries the contract version (`"v":1`), like `status --json`.
#[derive(serde::Serialize)]
struct SigninLine<'a, 'b> {
    v: u32,
    #[serde(flatten)]
    event: &'b SigninEvent<'a>,
}

const SIGNIN_CONTRACT_VERSION: u32 = 1;

fn emit(event: &SigninEvent<'_>) {
    // println! writes through a line-buffered stdout, so each event is flushed at once.
    println!(
        "{}",
        serde_json::to_string(&SigninLine {
            v: SIGNIN_CONTRACT_VERSION,
            event
        })
        .expect("signin events serialize")
    );
}

/// Attempts per challenge before a rejected answer is fatal.
const SIGNIN_ATTEMPTS: usize = 3;

/// `signin --json`: JSON events on stdout, answers as lines on stdin. Returns the exit code.
fn signin_json(
    ctx: &Ctx,
    server: Option<String>,
    email: &str,
    host: Option<String>,
    label: Option<&str>,
    force: bool,
) -> ExitCode {
    match signin_json_run(ctx, server, email, host, label, force) {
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

/// The start of a host id, for output people paste into reports: the host id is one half of the
/// installation data that can resume writes (docs/approach/backblaze-security-review.md).
fn short_id(hguid: &str) -> String {
    let head: String = hguid.chars().take(8).collect();
    if hguid.chars().count() > 8 {
        format!("{head}…")
    } else {
        head
    }
}

/// `--password-stdin`: the first line of stdin, without its line ending (a password may start or
/// end with spaces). The password never appears in `ps` or the shell history.
fn read_password_stdin() -> AnyResult<String> {
    Ok(read_answer_line()?)
}

/// Warn, without echoing a value, when a secret came in as a command-line flag: argv is readable
/// by other users through `ps` and is kept in shell history. The environment variable
/// (BZ_PASSWORD, BZ_CODE, BZ_RECOVERY_KEY), `--password-stdin` and the prompts are not.
fn warn_secret_flags(matches: &clap::ArgMatches) {
    let Some((_, sub)) = matches.subcommand() else {
        return;
    };
    let typed: Vec<&str> = SECRET_FLAGS
        .iter()
        .copied()
        .filter(|id| {
            sub.try_contains_id(id).unwrap_or(false)
                && sub.value_source(id) == Some(clap::parser::ValueSource::CommandLine)
        })
        .collect();
    if !typed.is_empty() {
        eprintln!(
            "warning: {} on the command line {} visible to other users (ps) and kept in shell \
             history. Use the prompt, --password-stdin or the {} environment variable instead.",
            typed
                .iter()
                .map(|f| format!("--{}", f.replace('_', "-")))
                .collect::<Vec<_>>()
                .join(", "),
            if typed.len() == 1 { "is" } else { "are" },
            typed
                .iter()
                .map(|f| match *f {
                    "password" => "BZ_PASSWORD",
                    "code" => "BZ_CODE",
                    _ => "BZ_RECOVERY_KEY",
                })
                .collect::<Vec<_>>()
                .join("/"),
        );
    }
}

/// Argument ids of the flags that carry a secret.
const SECRET_FLAGS: [&str; 3] = ["password", "code", "recovery_key"];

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
    label: Option<&str>,
    force: bool,
) -> AnyResult<()> {
    let _profile_lock = ctx.profile.lock()?;
    // A fatal, non-retryable error event (and exit 1) before any challenge is sent.
    profile::ensure_can_register(&ctx.profile, force)?;
    let server = server
        .filter(|s| !s.is_empty())
        .or_else(|| ctx.profile.meta().server)
        .ok_or(
            "no destination — pass --server <url> (your server) or --server production (Backblaze)",
        )?;
    let host = host.unwrap_or_else(profile::default_host_name);
    let reg = ctx.rt.block_on(profile::register_retrying(
        &ctx.profile,
        &SigninRequest {
            server: &server,
            email,
            host: &host,
            attempts: SIGNIN_ATTEMPTS,
            force,
        },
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
    save_label(ctx, label);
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

/// `recovery setup`: new recovery key, data key and catalog key (see `profile::setup_recovery`).
/// The new recovery key is printed the moment the server holds the envelope, before the catalog
/// is republished, so a failed publication can't strand a key the user never saw.
fn recovery_setup(ctx: &Ctx, json: bool) -> AnyResult<()> {
    let _profile_lock = ctx.profile.lock()?;
    let shown: std::cell::RefCell<Option<(String, usize)>> = std::cell::RefCell::new(None);
    let outcome = ctx
        .rt
        .block_on(profile::setup_recovery(&ctx.profile, |r| {
            *shown.borrow_mut() = Some((r.recovery_key.display(), r.retired_keys));
            if json {
                return;
            }
            print_recovery_key(&r.recovery_key);
            println!(
                "data key rotated: new versions use the new key; {} earlier key(s) kept for older versions.\n\
                 catalog key rotated: republishing the recovery catalog under it…",
                r.retired_keys
            );
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }))?;
    if json {
        let (key, retired) = shown.into_inner().unwrap_or_default();
        let (published, warning) = match &outcome {
            CatalogOutcome::Published(_) => (true, serde_json::Value::Null),
            CatalogOutcome::Pending(e) => (
                false,
                serde_json::Value::String(format!(
                    "the catalog was not republished ({e}); the recovery key is valid and the next backup pass retries the catalog"
                )),
            ),
        };
        println!(
            "{}",
            serde_json::json!({"v": 1, "recovery_key": key, "retired_keys": retired,
                               "catalog_published": published, "warning": warning})
        );
        return Ok(());
    }
    match outcome {
        CatalogOutcome::Published(n) => println!("catalog: {n} file(s) recoverable under the new key"),
        CatalogOutcome::Pending(e) => println!(
            "warning: the catalog was not republished ({e}). The new recovery key above is valid and\n  \
             recovery already works (the key envelope also holds the previous catalog key); the\n  \
             catalog stays pending and the next backup pass retries it."
        ),
    }
    Ok(())
}

/// `sources set`: record new sources (keeping the excludes) without scanning or uploading.
fn sources_set(ctx: &Ctx, paths: &[PathBuf]) -> AnyResult<()> {
    let _profile_lock = ctx.profile.lock()?;
    let mut meta = ctx.profile.meta();
    let plan = Plan::from_sources(paths, meta.excludes.clone())?;
    meta.sources = plan
        .roots
        .iter()
        .chain(&plan.absent)
        .map(|p| p.display().to_string())
        .collect();
    ctx.profile.save_meta(&meta)?;
    say!(
        ctx,
        "{} source(s) recorded ({} not there now); excludes kept ({}).",
        meta.sources.len(),
        plan.absent.len(),
        meta.excludes.len()
    );
    Ok(())
}

/// `sources check`: which folders the scan would skip whole.
fn sources_check(ctx: &Ctx, data: &Path, paths: &[PathBuf], json: bool) -> AnyResult<()> {
    let excludes = Excludes::with_defaults(&ctx.profile.meta().excludes, &[data])?;
    let skipped: Vec<String> = paths
        .iter()
        .filter(|p| {
            let real = std::fs::canonicalize(p).unwrap_or_else(|_| (*p).clone());
            excludes.is_excluded(&real, true)
        })
        .map(|p| p.display().to_string())
        .collect();
    if json {
        println!("{}", serde_json::json!({"v": 1, "skipped": skipped}));
    } else {
        for p in &skipped {
            say!(ctx, "skipped: {p}");
        }
        say!(ctx, "{} of {} folder(s) skipped.", skipped.len(), paths.len());
    }
    Ok(())
}

/// `takeover`: move a backup copied from another Mac to this one.
fn takeover(ctx: &Ctx) -> AnyResult<()> {
    let _profile_lock = ctx.profile.lock()?;
    warn!(ctx, "warning: {}", bzengine::profile::ONE_WRITER_WARNING);
    let t = ctx.rt.block_on(profile::takeover(&ctx.profile))?;
    if t.catalog_read {
        say!(
            ctx,
            "took over backup {:?}: read {} catalog segment(s) ({} file(s) newer than this copy), \
             skipped fileIds ahead to {}, and recorded this Mac ({}). Uploads resume.",
            ctx.profile.name,
            t.segments,
            t.files_imported,
            t.next_file_id,
            t.machine_id.as_deref().unwrap_or("unknown id")
        );
    } else {
        say!(
            ctx,
            "took over backup {:?}: recovery is not set up, so there is no server catalog to read; \
             skipped fileIds ahead to {} and recorded this Mac ({}). Uploads resume.",
            ctx.profile.name,
            t.next_file_id,
            t.machine_id.as_deref().unwrap_or("unknown id")
        );
    }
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
    let _profile_lock = ctx.profile.lock()?;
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
            ignored_segments,
        } => {
            for d in &ignored_segments {
                say!(
                    ctx,
                    "ignored stale catalog segment {d} (the backup's meta doesn't list it)"
                );
            }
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
                "recovered backup {hguid} into profile {:?}: {files} file(s) across {} drive(s).\n  \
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

/// One upload pass. `catalog_interval` throttles catalog publication (watch and daemon pass the
/// configured interval); one-off commands pass zero, so the backup is recoverable when they end.
///
/// A pass ends cleanly after the batch in flight when its backup is being removed. In the daemon
/// (`stop` is its supervisor) it also ends when asked to stop or pause, and after [`TURN`] if
/// another backup is waiting. Returns whether it ended early with files still to send.
fn pass(
    ctx: &Ctx,
    ix: &Index,
    args: UploadArgs,
    catalog_interval: Duration,
    stop: Option<&Supervisor>,
) -> AnyResult<bool> {
    // Chunk and batch sizing is the official client's, not a setting.
    let opts = UploadOptions::default();
    // One pass at a time across profiles (see `Ctx::turns`).
    let halted = || stop.is_some_and(|s| s.should_stop() || s.paused());
    let Some(_turn) = ctx.turns.wait(|| halted() || ctx.leaving()) else {
        return Ok(true);
    };
    if let Some(s) = stop {
        s.set_phase(&ctx.profile.name, DaemonState::Uploading);
    }
    if args.dry_run {
        // Chunks are compressed on both destinations, so the size is an upper bound.
        let p = upload::preview(ix, &opts)?;
        say!(
            ctx,
            "dry run: would upload {} file(s), {} bytes → {} chunk(s) in {} batch(es), at most {} bytes on the wire",
            p.files, p.plaintext_bytes, p.chunks, p.batches, p.wire_bytes
        );
        return Ok(false);
    }
    if ctx.leaving() {
        return Err("this backup was removed".into());
    }
    // The daemon must not wait here: it holds the turn, so every other backup would wait too.
    let _profile_lock = if stop.is_some() {
        match ctx.profile.try_lock()? {
            Some(lock) => lock,
            None => return Ok(true),
        }
    } else {
        ctx.profile.lock()?
    };
    // Checked again under the lock: it may have gone while we waited for it.
    if ctx.leaving() {
        return Err("this backup was removed".into());
    }
    // A profile copied from another Mac must not upload as that Mac (`takeover` fixes it).
    ctx.profile.require_this_machine()?;
    let id = ctx.profile.identity()?;
    let backblaze = id.endpoints.cluster_hosts;
    let public_key = ctx.profile.public_key()?;
    let catalog_key = ctx.profile.catalog_key();
    let bz_done_dir = bzengine::bzdone::log_dir(&ctx.profile.root);
    let started = Instant::now();
    let stop_fn = || {
        halted()
            || ctx.profile.removal_pending()
            || (stop.is_some() && started.elapsed() >= TURN && ctx.turns.others_waiting())
    };
    let r = ctx.rt.block_on(upload_pass(
        ix,
        id,
        BackupOptions {
            upload: opts,
            max_failures: args.max_failures,
            post_client_info: args.post_client_info,
            targets: bzengine::targets::TargetPolicy::default(),
            batches_in_flight: usize::from(args.batches_in_flight),
            public_key: &public_key,
            catalog: catalog_key.as_deref().map(|key| CatalogOptions {
                key,
                name: &ctx.profile.name,
                min_interval: catalog_interval,
            }),
            done_log: Some(&bz_done_dir),
            stop: Some(&stop_fn),
        },
        |_| {},
    ))?;
    let c = ix.counts()?;
    let accepted = if backblaze {
        "files recorded as accepted by the upload service"
    } else {
        "files backed up"
    };
    if r.batches_ok + r.batches_refused > 0 || r.changed > 0 || r.unreadable > 0 || r.stopped_early
    {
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
    if let Some(e) = &r.done_log_error {
        say!(
            ctx,
            "  warning: the bz_done log files are behind the index ({e}); the next pass writes them"
        );
    }
    if r.combs_published > 0 {
        say!(ctx, "  log: {} bz_comb file(s) sent", r.combs_published);
    }
    if let Some(e) = &r.publish_error {
        say!(
            ctx,
            "  warning: the log, state and check could not be sent ({e}); the next pass retries"
        );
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
    if let Some((path, reason)) = &r.last_unreadable {
        say!(
            ctx,
            "  {} file(s) could not be read and stay queued: first {path} ({reason}); they are retried every pass",
            r.unreadable
        );
    }
    if let Some(e) = &r.last_error {
        say!(ctx, "  last refusal: {e}");
        if e.contains("interrupted") {
            say!(
                ctx,
                "  note: the pod answers \"interrupted\" when a batch's framing, a SHA-1, a JAMCRC\n  \
                 trailer, or a payload's 0x71 terminator is wrong (docs/protocol/spec.md), and also\n  \
                 when something about a target is refusing it (BZCLIENT_UPLOAD_TRACE=1 logs each attempt). Refused files stay queued and are retried\n  \
                 on the next pass."
            );
        }
    }
    if r.peak_in_flight > 1 {
        say!(
            ctx,
            "  up to {} batches were on the wire at once",
            r.peak_in_flight
        );
    }
    if r.batch_retries > 0 {
        say!(
            ctx,
            "  {} batch(es) were refused by their target and sent to the fallback target ({} fetch(es) of targets)",
            r.batch_retries, r.target_fetches
        );
    }
    if r.interrupted {
        say!(
            ctx,
            "  stopping here: the rest stays pending and resumes later"
        );
    }
    // A refused batch, or a pass that gave up, leaves files waiting: say so plainly and fail.
    if r.batches_refused > 0 || r.stopped_early {
        let waiting = c.pending + c.rejected;
        if r.stopped_early {
            say!(
                ctx,
                "  stopped early: a batch was refused by its target and by the fallback ({} allowed in a row, --max-failures), or no upload target could be had",
                args.max_failures
            );
        }
        say!(
            ctx,
            "  NOT FINISHED: {waiting} file(s) still waiting to upload ({} refused by the upload service, {} not tried yet). The next pass tries them again.",
            c.rejected, c.pending
        );
        return Err(Box::new(PassIncomplete(format!(
            "upload incomplete: {waiting} file(s) still waiting after {} refused batch(es){}",
            r.batches_refused,
            r.last_error
                .as_deref()
                .map(|e| format!("; last refusal: {e}"))
                .unwrap_or_default()
        ))));
    }
    Ok(r.interrupted)
}

// ============================================================================
// watch / status
// ============================================================================

/// How long one backup uploads while another waits, before the daemon gives the other a turn.
const TURN: Duration = Duration::from_secs(60);
/// How long the daemon waits before retrying a failed pass or an unwatchable backup.
const RETRY_AFTER: Duration = Duration::from_secs(120);
/// How often a daemon's watch loop wakes to poll for pause, stop and recorded-source changes.
const TICK: Duration = Duration::from_secs(1);
/// How often a watch loop checks whether a throttled catalog publication has come due.
const CATALOG_CHECK: Duration = Duration::from_secs(30);
/// How often a watch loop re-reads the recorded sources and re-checks absent ones (an external
/// drive plugged in starts being backed up within this long).
const ROOTS_CHECK: Duration = Duration::from_secs(30);
/// How often an idle watch loop with nothing left to upload records a completed pass: with the
/// kernel change feed quiet, an unchanged Mac is up to date, and `stale` must not say otherwise.
const HEARTBEAT: Duration = Duration::from_secs(3600);

/// What a watch loop owes: a pass held back by a pause, a retry after a failure, the next
/// full rescan. Only the daemon (a `Supervisor`) uses these.
struct Owed {
    pass: bool,
    retry_at: Option<Instant>,
    next_rescan: Option<Instant>,
    next_meta_check: Instant,
    next_catalog_check: Instant,
    next_heartbeat: Instant,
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
    plan.note_absent(ctx, &ix);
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
        // Another process (a manual `backup`) has this one: still owed, try again later.
        if sup.is_some() && ctx.profile.try_lock()?.is_none() {
            owed.pass = true;
            return Ok(());
        }
        owed.pass = false;
        owed.retry_at = None;
        let r = pass(ctx, &ix, args, catalog_interval, sup);
        if let Some(s) = sup {
            s.finish_pass(name, r.as_ref().err().map(ToString::to_string));
        }
        if r.is_err() && sup.is_some() {
            owed.retry_at = Some(Instant::now() + RETRY_AFTER);
        }
        // Cut short (paused, or another backup's turn): the rest is still owed.
        owed.pass = matches!(r, Ok(true)) && sup.is_some();
        r.map(|_| ())
    };
    let mut owed = Owed {
        pass: false,
        retry_at: None,
        next_rescan: rescan.map(|d| Instant::now() + d),
        next_meta_check: Instant::now() + ROOTS_CHECK,
        next_catalog_check: Instant::now() + CATALOG_CHECK,
        next_heartbeat: Instant::now() + HEARTBEAT,
    };

    // Arm the watcher before the initial scan: a change made while the scan runs is then
    // queued for the loop below instead of falling between the scan and the watch (where only
    // the next periodic rescan, hours away, would find it).
    let armed = bzengine::watch::Armed::new(roots, Duration::from_millis(debounce_ms))?;
    full_scan()?;
    // The daemon makes the first pass from the watch loop's first tick, so changes are already
    // being watched while it uploads or waits for its turn.
    if sup.is_some() {
        owed.pass = true;
    } else if let Err(e) = attempt(&mut owed) {
        // Refused files are not a reason to stop watching: the next change retries them.
        if e.downcast_ref::<PassIncomplete>().is_none() {
            return Err(e);
        }
        warn!(ctx, "{e}; will retry on the next change");
    }
    say!(
        ctx,
        "watching {}{}",
        if roots.is_empty() {
            "nothing yet (no source is connected)".to_string()
        } else {
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        },
        if sup.is_some() {
            ""
        } else {
            " — Ctrl-C to stop"
        }
    );
    armed.run(TICK, |event| {
        // Checked on every event, not just ticks: a busy folder may never leave a quiet one.
        if ctx.leaving() {
            return Ok(false);
        }
        match event {
            WatchEvent::Changed(paths) => {
                phase(DaemonState::Scanning);
                let r = scan::scan_events(&ix, roots, &paths, &excludes);
                phase(DaemonState::Idle);
                let r = r?;
                if r.queued > 0 {
                    say!(ctx, "{} change(s) queued", r.queued);
                }
                if r.deleted > 0 {
                    say!(ctx, "{} file(s) deleted locally", r.deleted);
                }
                // A deletion needs a pass too: it writes the `-` lines to the log file.
                let resume = owed.pass && !sup.is_some_and(Supervisor::paused);
                if r.queued > 0 || r.deleted > 0 || resume || catalog_due() {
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
                if now >= owed.next_heartbeat {
                    owed.next_heartbeat = now + HEARTBEAT;
                    let idle = !owed.pass
                        && owed.retry_at.is_none()
                        && !sup.is_some_and(Supervisor::paused)
                        && ix.counts().is_ok_and(|c| c.pending == 0 && c.rejected == 0);
                    if idle {
                        let _ = ix.record_complete_pass(chrono::Utc::now().timestamp());
                        // A completed pass is reported to the server with the next sync, as the
                        // official client's hourly idle pass does (R24): run a pass, which
                        // uploads nothing and publishes.
                        if !sup.is_some_and(Supervisor::should_stop) {
                            if let Err(e) = attempt(&mut owed) {
                                warn!(ctx, "idle pass failed: {e}; will retry");
                            }
                        }
                    }
                }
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
                    owed.next_meta_check = now + ROOTS_CHECK;
                    let meta = ctx.profile.meta();
                    let sources: Vec<PathBuf> = meta.sources.iter().map(PathBuf::from).collect();
                    if let Ok(now_plan) = Plan::from_sources(&sources, meta.excludes.clone()) {
                        if now_plan.roots != *roots || meta.excludes != plan.excludes {
                            say!(
                                ctx,
                                "recorded or connected sources changed; restarting this backup's watch"
                            );
                            return Ok(false);
                        }
                        // Keep the absent-since clock current (a drive gone, then back).
                        let text = |ps: &[PathBuf]| -> Vec<String> {
                            ps.iter().map(|p| p.display().to_string()).collect()
                        };
                        let _ = ix.note_absent_roots(
                            &text(&now_plan.absent),
                            &text(&now_plan.roots),
                            chrono::Utc::now().timestamp(),
                        );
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
    if !args.dry_run && !ctx.leaving() {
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
    if ctx.profile.check_machine().ok() == Some(MachineCheck::Moved) {
        return; // never publish a catalog for another Mac's backup
    }
    let Some(_turn) = ctx.turns.wait(|| ctx.leaving()) else {
        return;
    };
    let result = ctx
        .profile
        .lock()
        .map_err(Into::into)
        .and_then(|_profile_lock| {
            if ctx.leaving() {
                return Ok(None);
            }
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

/// Sleep up to `d`, waking early when the daemon is asked to stop.
fn sleep_unless_stopped(sup: &Supervisor, d: Duration) {
    let until = Instant::now() + d;
    while Instant::now() < until && !sup.should_stop() {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// One backup under the daemon: watch it, and when the watch fails record the error and try
/// again later, until asked to stop. A source that is absent (an unplugged drive) is not a
/// failure: the present sources are watched, and the loop notices when it comes back.
fn supervise_backup(
    ctx: &Ctx,
    args: UploadArgs,
    debounce_ms: u64,
    rescan: Option<Duration>,
    sup: &Supervisor,
) {
    let name = ctx.profile.name.as_str();
    while !sup.should_stop() {
        if ctx.removed() {
            say!(ctx, "backup removed; no longer watching it");
            sup.remove_backup(name);
            return;
        }
        if ctx.profile.removal_pending() {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        // A profile copied from another Mac stays idle (and says so) until `takeover`.
        match ctx.profile.check_machine() {
            Ok(MachineCheck::Moved) => {
                warn!(
                    ctx,
                    "{}; not uploading (run `bzclient takeover --profile {name}`)",
                    profile::MOVED_DETAIL
                );
                sup.set_error(name, Some(profile::MOVED_DETAIL.to_string()));
                sleep_unless_stopped(sup, Duration::from_secs(15));
                continue;
            }
            Ok(_) => {}
            Err(e) => warn!(ctx, "cannot check which Mac this backup belongs to: {e}"),
        }
        let meta = ctx.profile.meta();
        let r = if meta.sources.is_empty() {
            Err("no recorded sources".into())
        } else {
            let sources: Vec<PathBuf> = meta.sources.iter().map(PathBuf::from).collect();
            Plan::from_sources(&sources, meta.excludes)
                .and_then(|plan| watch(ctx, &plan, args, debounce_ms, Some(sup), rescan))
        };
        if let Err(e) = r {
            // A failure caused by the removal is not one to report.
            if ctx.leaving() {
                continue;
            }
            warn!(
                ctx,
                "backup stopped: {e}; retrying in {}s",
                RETRY_AFTER.as_secs()
            );
            sup.set_error(name, Some(e.to_string()));
            let until = Instant::now() + RETRY_AFTER;
            while Instant::now() < until && !sup.should_stop() && !ctx.leaving() {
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

/// How long the daemon waits for backup threads to wind down on SIGTERM; below
/// `service::STOP_TIMEOUT_SECS` so the init system never kills it first.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(60);

/// `daemon`: supervise every backup with recorded sources until SIGTERM/SIGINT.
fn run_daemon(
    store: &Store,
    rt: &Arc<tokio::runtime::Runtime>,
    turns: &Arc<Turns>,
    args: UploadArgs,
    debounce_ms: u64,
    rescan_hours: u64,
    log_file: Option<&Path>,
) -> AnyResult<()> {
    let dir = store.root();
    let _lock = daemon::acquire_lock(dir)?;
    if let Some(path) = log_file {
        // The daemon owns its log (launchd's StandardOutPath can't be rotated from here).
        bzengine::logfile::rotate_files(path, bzengine::logfile::max_bytes())
            .map_err(|e| format!("cannot rotate the log {}: {e}", path.display()))?;
        bzengine::logfile::redirect(path)?;
    }
    daemon::install_signal_handlers();
    let rescan = (rescan_hours > 0).then(|| Duration::from_secs(rescan_hours * 3600));
    let initial = backups_with_sources(store);
    let sup = Arc::new(Supervisor::start(dir, &initial)?);
    // What this daemon judges health by, for `status` to read (so they can't disagree), and
    // its own Full Disk Access (it is the daemon's access that matters).
    let limits = HealthLimits::from_env();
    sup.set_limits(limits);
    sup.set_full_disk_access(bzengine::privacy::full_disk_access());
    log(&format!(
        "started (pid {}, data {}, {} backup(s), rescan every {rescan_hours}h, stale after {}h, \
         drives flagged after {}d, catalog every {}s)",
        std::process::id(),
        dir.display(),
        initial.len(),
        limits.max_age_hours,
        limits.max_drive_absence_days,
        limits.catalog_interval_secs
    ));
    type Running = Vec<(String, std::thread::JoinHandle<()>)>;
    let start = |name: &str, running: &mut Running| -> AnyResult<()> {
        let ctx = open_ctx(store, name, rt, turns, true, true, false)?;
        let sup = Arc::clone(&sup);
        running.push((
            name.to_string(),
            std::thread::spawn(move || supervise_backup(&ctx, args, debounce_ms, rescan, &sup)),
        ));
        Ok(())
    };
    let mut running: Running = Vec::new();
    // Last start error per backup, so a persistent one is logged once, not every tick.
    let mut start_errors: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // One backup that cannot start (a broken profile, say) must not stop the others; it is
    // recorded and retried on a later discovery tick.
    let mut try_start = |name: &str, running: &mut Running| -> bool {
        match start(name, running) {
            Ok(()) => {
                start_errors.remove(name);
                true
            }
            Err(e) => {
                let msg = e.to_string();
                if start_errors.get(name) != Some(&msg) {
                    log(&format!("cannot start backup {name:?}: {msg}; will retry"));
                }
                sup.set_error(name, Some(msg.clone()));
                start_errors.insert(name.to_string(), msg);
                false
            }
        }
    };
    for name in &initial {
        try_start(name, &mut running);
    }
    let mut next_discovery = Instant::now() + Duration::from_secs(15);
    let mut next_poll = Instant::now();
    let mut next_log_check = Instant::now() + Duration::from_secs(60);
    let mut next_fda = Instant::now() + Duration::from_secs(3600);
    while !sup.should_stop() {
        std::thread::sleep(Duration::from_millis(200));
        let now = Instant::now();
        if now >= next_poll {
            next_poll = now + Duration::from_secs(1);
            sup.poll_paused();
        }
        if now >= next_log_check {
            next_log_check = now + Duration::from_secs(60);
            if let Some(path) = log_file {
                if let Err(e) =
                    bzengine::logfile::rotate_and_redirect(path, bzengine::logfile::max_bytes())
                {
                    log(&format!("cannot rotate the log {}: {e}", path.display()));
                }
            }
        }
        if now >= next_fda {
            next_fda = now + Duration::from_secs(3600);
            sup.set_full_disk_access(bzengine::privacy::full_disk_access());
        }
        if now >= next_discovery {
            next_discovery = now + Duration::from_secs(15);
            // A removed backup's thread has ended: forget it, so the name can be used again.
            running.retain(|(_, h)| !h.is_finished());
            for name in backups_with_sources(store) {
                if !running.iter().any(|(n, _)| *n == name) {
                    sup.add_backup(&name);
                    if try_start(&name, &mut running) {
                        log(&format!("new backup {name:?}"));
                    }
                }
            }
        }
    }
    log("stopping: finishing work in flight");
    // Upload passes stop after the batch in flight commits; wait for that (the service's
    // ExitTimeOut / TimeoutStopSec is longer than this).
    let deadline = Instant::now() + SHUTDOWN_WAIT;
    while Instant::now() < deadline && running.iter().any(|(_, h)| !h.is_finished()) {
        std::thread::sleep(Duration::from_millis(100));
    }
    for (name, h) in running {
        if h.is_finished() {
            let _ = h.join();
        } else {
            log(&format!(
                "backup {name:?} still busy after {}s; exiting anyway",
                SHUTDOWN_WAIT.as_secs()
            ));
        }
    }
    sup.shutdown();
    log("stopped");
    Ok(())
}

/// `access [--json]`: this process's own access to each protected place.
fn access_cmd(json: bool) -> AnyResult<ExitCode> {
    let home = dirs::home_dir().ok_or("cannot determine the home directory")?;
    let report = bzengine::privacy::report(&home);
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        let overall = match report.full_disk_access {
            Some(true) => "on",
            Some(false) => "off",
            None => "unknown",
        };
        println!("full disk access: {overall}");
        for p in &report.places {
            let r = match p.readable {
                Some(true) => "readable",
                Some(false) => "refused",
                None => "not found",
            };
            println!("  {:<15} {r}  ({})", p.name, p.path.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The daemon's log under the data directory (`daemon --log-in-data`).
fn daemon_log_in_data(data: &Path) -> PathBuf {
    data.join("logs").join("daemon.log")
}

/// `service install|uninstall|restart|status`.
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
        ServiceCmd::Restart => {
            let restarted = service::restart(&spec)?;
            println!(
                "{}",
                if restarted {
                    "restarted"
                } else {
                    "not running"
                }
            );
        }
        ServiceCmd::Status => {
            let st = service::status(&spec, true)?;
            if st.managed_by_app {
                // No file: the app registered its agent from the plist inside its bundle.
                println!(
                    "service: registered by the Glaze app ({})",
                    service::APP_AGENT_LABEL
                );
            } else {
                let state = if st.installed {
                    "installed"
                } else {
                    "not installed"
                };
                println!("service: {state} ({})", st.path.display());
            }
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

/// Restore `path` (its last uploaded version, or the one `--version` names) from a self-hosted
/// server (see `profile::restore`).
fn restore(ctx: &Ctx, path: &Path, to: &Path, version: Option<&str>) -> AnyResult<()> {
    let version = version.map(VersionSelector::parse).transpose()?;
    let n = profile::restore(&ctx.profile, ctx.rt.handle(), path, to, version)?;
    let key = profile::canonical_path(path)?;
    say!(
        ctx,
        "restored {} → {} ({n} bytes, verified)",
        key.display(),
        to.display()
    );
    Ok(())
}

/// The backup to use when none was named: the only one (`default` if there is none yet), or for
/// `restore` the one whose index holds `path`. Otherwise a clear error naming the choices.
fn resolve_backup(store: &Store, path: Option<&Path>) -> AnyResult<String> {
    let names = store.used_names()?;
    if names.len() <= 1 {
        // Zero: `existing_profile` reports "no such backup". One: that is the backup.
        return Ok(names.into_iter().next().unwrap_or_else(|| "default".into()));
    }
    let Some(path) = path else {
        return Err(format!(
            "several backups here ({}): choose one with --profile <name>",
            names.join(", ")
        )
        .into());
    };
    let key = profile::canonical_path(path)?;
    let key = key.to_string_lossy();
    let holding: Vec<&String> = names
        .iter()
        .filter(|n| {
            let index = store.profile_dir(n).join("index.sqlite");
            index.is_file()
                && Index::open_read_only(&index)
                    .is_ok_and(|ix| ix.has_restorable(&key).unwrap_or(false))
        })
        .collect();
    match holding.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "no backup holds {key} (backups here: {}); name one with --profile <name> if it was \
             backed up from another path",
            names.join(", ")
        )
        .into()),
        many => Err(format!(
            "{key} is in several backups ({}): choose one with --profile <name>",
            many.iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into()),
    }
}

/// `ls`: the files a backup can restore, from its index (so files deleted locally are listed).
fn ls(ctx: &Ctx, under: Option<&Path>, json: bool) -> AnyResult<ExitCode> {
    let ix = ctx.profile.index()?;
    let under = under
        .map(|p| profile::canonical_path(p).map(|c| c.to_string_lossy().into_owned()))
        .transpose()?;
    let files = ix.restorable_files(under.as_deref())?;
    #[derive(serde::Serialize)]
    struct Version {
        uploaded_at: i64,
        size: u64,
    }
    #[derive(serde::Serialize)]
    struct Entry {
        path: String,
        size: u64,
        mtime: i64,
        uploaded_at: Option<i64>,
        exists_locally: bool,
        /// When a scan found the file gone (Unix seconds); `null` while it is present.
        deleted_at: Option<i64>,
        state: &'static str,
        versions: Vec<Version>,
    }
    let mut entries = Vec::with_capacity(files.len());
    for f in files {
        let versions = ix.versions(&f.path)?;
        entries.push(Entry {
            size: versions.first().map_or(f.size, |v| v.size),
            mtime: f.mtime_ns.div_euclid(1_000_000_000),
            uploaded_at: versions.first().map(|v| v.uploaded_at),
            // From the index: a scan tombstones a file it finds gone, so this is as fresh as
            // the last scan or watcher event (and an unplugged drive's files stay "local").
            exists_locally: f.deleted_at.is_none(),
            deleted_at: f.deleted_at,
            state: match f.state {
                bzengine::index::FileState::Uploaded => "uploaded",
                bzengine::index::FileState::Pending => "pending",
                bzengine::index::FileState::Rejected => "rejected",
            },
            versions: versions
                .iter()
                .map(|v| Version {
                    uploaded_at: v.uploaded_at,
                    size: v.size,
                })
                .collect(),
            path: f.path,
        });
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "v": 1,
                "backup": ctx.profile.name,
                "files": entries,
            }))?
        );
        return Ok(ExitCode::SUCCESS);
    }
    for e in &entries {
        println!(
            "{}  {} bytes  uploaded {}  {} version(s){}",
            e.path,
            e.size,
            e.uploaded_at
                .map_or_else(|| "-".to_string(), |t| t.to_string()),
            e.versions.len(),
            if e.exists_locally {
                ""
            } else {
                "  (deleted locally)"
            }
        );
    }
    if entries.is_empty() {
        println!("no restorable files");
    }
    Ok(ExitCode::SUCCESS)
}

/// Print holding conditions to stderr in the `status --check` format, with an optional
/// per-profile tag (`status --all --check`).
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
            full_disk_access: options.full_disk_access,
        },
        options.limits,
    )?)
}

fn notify_transitions(
    command: Option<&Path>,
    dir: &Path,
    profile: &str,
    holds: &[HealthCondition],
) -> AnyResult<()> {
    let Some(command) = command else {
        return Ok(());
    };
    // Serialize a profile's notifications across concurrent status invocations. The OS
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
            (Some((_, detail)), None) => format!("{profile}: {label} -- {detail}"),
            (None, Some(detail)) => format!("{profile}: RESOLVED: {label} (was: {detail})"),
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
            eprintln!("notification hook exited with {status} for {profile}/{name}");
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
    let all_conditions = report.conditions;
    let holds = alarming(all_conditions.clone());
    match ctx.profile.identity() {
        Ok(id) => out(&format!(
            "host: account={} cluster={} hguid={} server={}",
            id.account_id,
            id.cluster_num,
            short_id(&id.hguid),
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
        "profile: {} (state: {})",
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
    for (c, detail) in &all_conditions {
        if condition_kind(c) == ConditionKind::Info {
            out(&format!("note: {detail}"));
        }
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
