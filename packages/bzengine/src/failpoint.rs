//! Named crash and delay points for the resilience tests (`e2e/scenarios/chaos.ts` and
//! `resilience.ts`). Compiled only into debug builds: in a release build [`hit`] is an empty
//! function, so a shipped client carries no way to be told to die.
//!
//! A point is a place in the code where a real process can die or stall with the world in a
//! half-way state: after the server accepted a batch but before the index records it, between
//! a comb upload and its record, inside a SQLite transaction. The tests choose what happens
//! there with the environment:
//!
//! ```text
//! BZCLIENT_FAILPOINTS="batch.accepted=kill@2,seal.batch=sleep:5000"
//! ```
//!
//! * `kill`: `SIGKILL` this process at once (no destructors, no flushing: what `kill -9` and a
//!   power cut look like to the files). On Windows the process aborts.
//! * `sleep:<ms>`: stall (a laptop going to sleep mid-batch).
//! * `@N` after an action: only the Nth time the point is reached (default: every time for
//!   `sleep`, the first time for `kill`).
//!
//! `BZCLIENT_FAILPOINT_LOG=<file>` appends the name of each point reached, so a test can tell
//! which points a pass crossed.
//!
//! Two more switches, same environment, same debug-only rule:
//!
//! * `BZCLIENT_DB_MAX_PAGES=<n>`: caps every SQLite index at `n` pages (`PRAGMA max_page_count`),
//!   which is how SQLite itself reports a full disk (`database or disk is full`).
//! * `BZCLIENT_FAILPOINTS=...,bzdone.write=enospc`: the `bz_done` file append fails with ENOSPC.

/// Reach the point `name`. Does nothing unless a test asked for something here.
#[cfg(debug_assertions)]
pub fn hit(name: &str) {
    imp::hit(name);
}
#[cfg(not(debug_assertions))]
#[inline(always)]
pub fn hit(_name: &str) {}

/// The failure to inject at `name`, if the test asked for an error there (`name=enospc`).
#[cfg(debug_assertions)]
#[must_use]
pub fn io_error(name: &str) -> Option<std::io::Error> {
    imp::io_error(name)
}
#[cfg(not(debug_assertions))]
#[inline(always)]
#[must_use]
pub fn io_error(_name: &str) -> Option<std::io::Error> {
    None
}

/// Apply the test-only limits to a freshly opened SQLite connection.
#[cfg(debug_assertions)]
pub fn configure(conn: &rusqlite::Connection) {
    if let Some(n) = std::env::var("BZCLIENT_DB_MAX_PAGES")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        let _ = conn.execute_batch(&format!("PRAGMA max_page_count={n};"));
    }
}
#[cfg(not(debug_assertions))]
#[inline(always)]
pub fn configure(_conn: &rusqlite::Connection) {}

#[cfg(debug_assertions)]
mod imp {
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Clone, Debug)]
    enum Action {
        Kill,
        Sleep(u64),
        Enospc,
    }

    struct Rule {
        action: Action,
        /// Only on this hit (1-based); `None`: see `default_once`.
        nth: Option<u64>,
    }

    struct State {
        rules: HashMap<String, Rule>,
        hits: HashMap<String, u64>,
    }

    fn state() -> &'static Mutex<State> {
        static S: std::sync::OnceLock<Mutex<State>> = std::sync::OnceLock::new();
        S.get_or_init(|| {
            let mut rules = HashMap::new();
            for item in std::env::var("BZCLIENT_FAILPOINTS")
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.trim().is_empty())
            {
                let Some((name, spec)) = item.split_once('=') else {
                    continue;
                };
                let (act, nth) = match spec.split_once('@') {
                    Some((a, n)) => (a, n.trim().parse().ok()),
                    None => (spec, None),
                };
                let action = match act.trim() {
                    "kill" => Action::Kill,
                    "enospc" => Action::Enospc,
                    s if s.starts_with("sleep:") => {
                        Action::Sleep(s["sleep:".len()..].parse().unwrap_or(0))
                    }
                    _ => continue,
                };
                rules.insert(name.trim().to_string(), Rule { action, nth });
            }
            Mutex::new(State {
                rules,
                hits: HashMap::new(),
            })
        })
    }

    fn note(name: &str) {
        if let Ok(path) = std::env::var("BZCLIENT_FAILPOINT_LOG") {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                use std::io::Write;
                let _ = writeln!(f, "{name}");
            }
        }
    }

    fn due(name: &str) -> Option<Action> {
        let mut s = state().lock().ok()?;
        let n = {
            let c = s.hits.entry(name.to_string()).or_insert(0);
            *c += 1;
            *c
        };
        let rule = s.rules.get(name)?;
        let fire = match (&rule.action, rule.nth) {
            (_, Some(k)) => n == k,
            (Action::Kill, None) => n == 1,
            _ => true,
        };
        fire.then(|| rule.action.clone())
    }

    pub fn hit(name: &str) {
        note(name);
        match due(name) {
            Some(Action::Kill) => die(),
            Some(Action::Sleep(ms)) => std::thread::sleep(std::time::Duration::from_millis(ms)),
            _ => {}
        }
    }

    pub fn io_error(name: &str) -> Option<std::io::Error> {
        note(name);
        match due(name) {
            Some(Action::Enospc) => Some(std::io::Error::from_raw_os_error(if cfg!(windows) {
                112
            } else {
                28
            })),
            _ => None,
        }
    }

    fn die() -> ! {
        #[cfg(unix)]
        {
            // SAFETY: killing ourselves with SIGKILL; nothing runs afterwards.
            unsafe {
                libc::kill(libc::getpid(), libc::SIGKILL);
            }
        }
        // The signal is delivered asynchronously (to any thread): wait for it rather than abort.
        std::thread::sleep(std::time::Duration::from_secs(5));
        std::process::abort()
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    #[test]
    fn without_a_rule_a_point_does_nothing() {
        super::hit("not.a.point");
        assert!(super::io_error("not.a.point").is_none());
    }
}
