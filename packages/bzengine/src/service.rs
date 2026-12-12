//! Run the daemon at login: a launchd LaunchAgent (macOS) or a systemd user unit (Linux).
//!
//! Install writes the service file and (unless `load` is false) registers it with the init
//! system. Tests and sandboxes pass `load: false`, so nothing is ever loaded for real.

use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The LaunchAgent `service install` writes to `~/Library/LaunchAgents`.
pub const LAUNCHD_LABEL: &str = "net.glaze.bzclient";
/// The agent the Glaze app registers from its bundle (`SMAppService`). A label of its own: macOS
/// keeps a background-item record per label, and a record left by a `service install` (with its
/// on/off state) would otherwise be applied to the app's agent and block it.
pub const APP_AGENT_LABEL: &str = "net.glaze.agent";
pub const SYSTEMD_UNIT: &str = "glaze-bzclient.service";

/// What to run and where.
#[derive(Clone, Debug)]
pub struct ServiceSpec {
    /// Absolute path of the `bzclient` executable.
    pub exe: PathBuf,
    /// The data directory `D` (absolute).
    pub data: PathBuf,
    /// The home directory the service file goes under.
    pub home: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Launchd,
    Systemd,
}

fn kind() -> Result<Kind> {
    if cfg!(target_os = "macos") {
        Ok(Kind::Launchd)
    } else if cfg!(target_os = "linux") {
        Ok(Kind::Systemd)
    } else {
        Err(Error::Other(
            "service install is not supported yet on this OS (macOS and Linux only)".into(),
        ))
    }
}

impl ServiceSpec {
    /// Where the service file lives.
    ///
    /// # Errors
    /// On an unsupported OS.
    pub fn path(&self) -> Result<PathBuf> {
        Ok(match kind()? {
            Kind::Launchd => self
                .home
                .join("Library/LaunchAgents")
                .join(format!("{LAUNCHD_LABEL}.plist")),
            Kind::Systemd => self.home.join(".config/systemd/user").join(SYSTEMD_UNIT),
        })
    }

    /// The daemon's own log (`daemon --log-file`): it redirects its output here and rotates it
    /// at about 5 MB, keeping `daemon.log.1`.
    #[must_use]
    pub fn log_path(&self) -> PathBuf {
        self.data.join("logs").join("daemon.log")
    }

    /// Where the init system sends the daemon's stdout/stderr: only what is printed before the
    /// daemon redirects to [`Self::log_path`], or after a crash. It stays tiny, so it needs no
    /// rotation (the init system holds that file open, so the daemon couldn't rotate it).
    #[must_use]
    pub fn launcher_log_path(&self) -> PathBuf {
        self.data.join("logs").join("launcher.log")
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// How long the init system waits for the daemon to finish its batch in flight and exit after
/// SIGTERM, before it kills it. Must exceed the daemon's own join wait.
pub const STOP_TIMEOUT_SECS: u32 = 90;

/// The Glaze app's bundle id (`apps/glaze-macos/scripts/build-app.sh`): lets macOS 13+ Login
/// Items attribute this agent to Glaze instead of an anonymous executable.
const APP_BUNDLE_ID: &str = "net.glaze.app";

/// The LaunchAgent property list.
#[must_use]
pub fn plist(spec: &ServiceSpec) -> String {
    let arg = |s: &str| format!("    <string>{}</string>\n", xml_escape(s));
    let log = xml_escape(&spec.launcher_log_path().display().to_string());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \x20 <key>Label</key>\n  <string>{LAUNCHD_LABEL}</string>\n\
         \x20 <key>ProgramArguments</key>\n  <array>\n{}{}{}{}{}{}  </array>\n\
         \x20 <key>RunAtLoad</key>\n  <true/>\n\
         \x20 <key>KeepAlive</key>\n  <true/>\n\
         \x20 <key>ProcessType</key>\n  <string>Background</string>\n\
         \x20 <key>LowPriorityIO</key>\n  <true/>\n\
         \x20 <key>Nice</key>\n  <integer>10</integer>\n\
         \x20 <key>ExitTimeOut</key>\n  <integer>{STOP_TIMEOUT_SECS}</integer>\n\
         \x20 <key>AssociatedBundleIdentifiers</key>\n  <array>\n    <string>{APP_BUNDLE_ID}</string>\n  </array>\n\
         \x20 <key>StandardOutPath</key>\n  <string>{log}</string>\n\
         \x20 <key>StandardErrorPath</key>\n  <string>{log}</string>\n\
         </dict>\n</plist>\n",
        arg(&spec.exe.display().to_string()),
        arg("--data"),
        arg(&spec.data.display().to_string()),
        arg("daemon"),
        arg("--log-file"),
        arg(&spec.log_path().display().to_string()),
    )
}

fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The systemd user unit.
#[must_use]
pub fn unit(spec: &ServiceSpec) -> String {
    let log = spec.launcher_log_path().display().to_string();
    format!(
        "[Unit]\nDescription=Glaze backup daemon\n\n\
         [Service]\nExecStart={} --data {} daemon --log-file {}\nRestart=always\nRestartSec=10\n\
         Nice=10\nIOSchedulingClass=idle\nTimeoutStopSec={STOP_TIMEOUT_SECS}\n\
         StandardOutput=append:{log}\nStandardError=append:{log}\n\n\
         [Install]\nWantedBy=default.target\n",
        systemd_quote(&spec.exe.display().to_string()),
        systemd_quote(&spec.data.display().to_string()),
        systemd_quote(&spec.log_path().display().to_string()),
    )
}

#[cfg(unix)]
fn uid() -> u32 {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }
}
#[cfg(not(unix))]
fn uid() -> u32 {
    0
}

fn run(program: &str, args: &[&str]) -> Result<std::process::Output> {
    Command::new(program)
        .args(args)
        .output()
        .map_err(|e| Error::Other(format!("cannot run {program}: {e}")))
}

fn run_ok(program: &str, args: &[&str]) -> Result<()> {
    let o = run(program, args)?;
    if o.status.success() {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&o.stderr).trim()
        )))
    }
}

/// Write the service file and, if `load`, register it so it runs now and at login.
///
/// # Errors
/// On an unsupported OS, an I/O error, or if the init system refuses.
pub fn install(spec: &ServiceSpec, load: bool) -> Result<PathBuf> {
    let kind = kind()?;
    let path = spec.path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::perm::create_dir_all(&spec.data.join("logs"))?;
    let text = match kind {
        Kind::Launchd => plist(spec),
        Kind::Systemd => unit(spec),
    };
    std::fs::write(&path, text)?;
    if load {
        match kind {
            Kind::Launchd => {
                let domain = format!("gui/{}", uid());
                // Reinstall: drop a stale registration first (it may not exist).
                let _ = run(
                    "launchctl",
                    &["bootout", &format!("{domain}/{LAUNCHD_LABEL}")],
                );
                run_ok(
                    "launchctl",
                    &["bootstrap", &domain, &path.display().to_string()],
                )?;
            }
            Kind::Systemd => {
                run_ok("systemctl", &["--user", "daemon-reload"])?;
                run_ok("systemctl", &["--user", "enable", "--now", SYSTEMD_UNIT])?;
            }
        }
    }
    Ok(path)
}

/// Restart the running daemon, so it starts with what macOS allows now: a process may keep the
/// Full Disk Access answer it had when it started. Returns whether a running service was restarted.
///
/// # Errors
/// On an unsupported OS, or if the init system refuses.
pub fn restart(spec: &ServiceSpec) -> Result<bool> {
    let st = status(spec, true)?;
    if !st.installed || st.loaded != Some(true) {
        return Ok(false);
    }
    match kind()? {
        Kind::Launchd => {
            let label = if st.managed_by_app { APP_AGENT_LABEL } else { LAUNCHD_LABEL };
            run_ok("launchctl", &["kickstart", "-k", &format!("gui/{}/{label}", uid())])?;
        }
        Kind::Systemd => run_ok("systemctl", &["--user", "restart", SYSTEMD_UNIT])?,
    }
    Ok(true)
}

/// Unregister (if `load`) and delete the service file. Returns whether a file was removed.
///
/// # Errors
/// On an unsupported OS or an I/O error. A service that isn't registered is not an error.
pub fn uninstall(spec: &ServiceSpec, load: bool) -> Result<bool> {
    let kind = kind()?;
    let path = spec.path()?;
    if load {
        match kind {
            Kind::Launchd => {
                let target = format!("gui/{}/{LAUNCHD_LABEL}", uid());
                let _ = run("launchctl", &["bootout", &target]);
                // `bootout` can return while the daemon still finishes its batch (up to
                // ExitTimeOut). Wait until launchd has let the job go, so whatever registers the
                // same label next (the app's SMAppService agent, a reinstall) isn't refused.
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_secs(u64::from(STOP_TIMEOUT_SECS) + 10);
                while std::time::Instant::now() < deadline
                    && run("launchctl", &["print", &target]).is_ok_and(|o| o.status.success())
                {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
            Kind::Systemd => {
                let _ = run("systemctl", &["--user", "disable", "--now", SYSTEMD_UNIT]);
            }
        }
    }
    match std::fs::remove_file(&path) {
        Ok(()) => {
            if load && kind == Kind::Systemd {
                let _ = run("systemctl", &["--user", "daemon-reload"]);
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[derive(Clone, Debug)]
pub struct ServiceStatus {
    pub path: PathBuf,
    /// The service file exists, or (launchd) the job is loaded without one.
    pub installed: bool,
    /// No file in `~/Library/LaunchAgents`, and the Glaze app's own agent (`APP_AGENT_LABEL`,
    /// registered from its bundle with `SMAppService`) is loaded.
    pub managed_by_app: bool,
    /// Whether the init system knows the service (`None` when not asked or not determinable).
    pub loaded: Option<bool>,
}

/// What `installed` and `managed_by_app` are, given the file and what the init system said.
/// launchd also counts a loaded job with no file (registered by the Glaze app); systemd needs
/// the file.
fn resolve(kind: Kind, file_exists: bool, loaded: Option<bool>) -> (bool, bool) {
    let by_app = kind == Kind::Launchd && !file_exists && loaded == Some(true);
    (file_exists || by_app, by_app)
}

/// Whether the service is installed (its file, or a launchd job the app registered) and, if
/// `query`, whether the init system has it loaded.
///
/// # Errors
/// On an unsupported OS.
pub fn status(spec: &ServiceSpec, query: bool) -> Result<ServiceStatus> {
    let kind = kind()?;
    let path = spec.path()?;
    let file_exists = path.exists();
    // launchd is asked even without a file: the app's bundled agent has none.
    let ask = query && (file_exists || kind == Kind::Launchd);
    let loaded = if ask {
        let ok = match kind {
            Kind::Launchd => {
                // No file: the only agent there can be is the app's.
                let label = if file_exists { LAUNCHD_LABEL } else { APP_AGENT_LABEL };
                run("launchctl", &["print", &format!("gui/{}/{label}", uid())])
            }
            Kind::Systemd => run("systemctl", &["--user", "is-active", SYSTEMD_UNIT]),
        };
        ok.ok().map(|o| o.status.success())
    } else {
        None
    };
    let (installed, managed_by_app) = resolve(kind, file_exists, loaded);
    Ok(ServiceStatus {
        path,
        installed,
        managed_by_app,
        loaded,
    })
}

/// A path as an absolute path, without requiring it to exist.
///
/// # Errors
/// If the current directory is unavailable.
pub fn absolute(p: &Path) -> Result<PathBuf> {
    Ok(std::path::absolute(p)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> ServiceSpec {
        ServiceSpec {
            exe: "/opt/glaze & co/bzclient".into(),
            data: "/Users/me/.bzclient".into(),
            home: "/Users/me".into(),
        }
    }

    // A launchd file is only written on macOS; Windows would join its paths with `\`.
    #[cfg(unix)]
    #[test]
    fn plist_has_args_and_keys() {
        let p = plist(&spec());
        for needle in [
            "<string>net.glaze.bzclient</string>",
            "<string>/opt/glaze &amp; co/bzclient</string>",
            "<string>--data</string>",
            "<string>/Users/me/.bzclient</string>",
            "<string>daemon</string>",
            "<key>RunAtLoad</key>",
            "<key>KeepAlive</key>",
            "<string>Background</string>",
            "<key>LowPriorityIO</key>",
            "<integer>10</integer>",
            "<string>--log-file</string>",
            "<string>/Users/me/.bzclient/logs/daemon.log</string>",
            // launchd's own output goes to a separate, tiny file the daemon never rotates.
            "<key>StandardOutPath</key>\n  <string>/Users/me/.bzclient/logs/launcher.log</string>",
        ] {
            assert!(p.contains(needle), "{needle} missing:\n{p}");
        }
    }

    #[test]
    fn unit_quotes_paths() {
        let u = unit(&spec());
        assert!(
            u.contains(
                "ExecStart=\"/opt/glaze & co/bzclient\" --data \"/Users/me/.bzclient\" daemon"
            ),
            "{u}"
        );
        assert!(u.contains("WantedBy=default.target"));
    }

    #[test]
    fn launchd_job_without_a_file_is_the_apps() {
        // Registered by Glaze.app (SMAppService): loaded, no file in ~/Library/LaunchAgents.
        assert_eq!(resolve(Kind::Launchd, false, Some(true)), (true, true));
        assert_eq!(resolve(Kind::Launchd, false, Some(false)), (false, false));
        assert_eq!(resolve(Kind::Launchd, false, None), (false, false));
        // A file means `service install` made it, loaded or not.
        assert_eq!(resolve(Kind::Launchd, true, Some(true)), (true, false));
        assert_eq!(resolve(Kind::Launchd, true, Some(false)), (true, false));
        // systemd only knows its unit file.
        assert_eq!(resolve(Kind::Systemd, false, Some(true)), (false, false));
        assert_eq!(resolve(Kind::Systemd, true, Some(true)), (true, false));
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn install_and_uninstall_without_loading() {
        let home = tempfile::tempdir().unwrap();
        let s = ServiceSpec {
            exe: "/bin/bzclient".into(),
            data: home.path().join("data"),
            home: home.path().to_path_buf(),
        };
        let path = install(&s, false).unwrap();
        assert!(path.starts_with(home.path()) && path.exists());
        let st = status(&s, false).unwrap();
        assert!(st.installed && !st.managed_by_app);
        assert!(uninstall(&s, false).unwrap());
        assert!(!path.exists());
        assert!(!uninstall(&s, false).unwrap());
    }
}
