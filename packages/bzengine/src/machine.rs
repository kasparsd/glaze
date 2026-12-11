//! This machine's hardware identity, so a backup copied to another Mac (Migration Assistant
//! copies `~/.bzclient`) is noticed instead of silently double-uploading as the same host.
//!
//! macOS: `IOPlatformUUID` (read with `ioreg`). Linux: `/etc/machine-id`. Windows: the
//! `MachineGuid` registry value (read with `reg query`). The value is stored in `profile.json`
//! at registration and compared on every upload.

use std::sync::OnceLock;

/// Test and support override: when set (non-empty), it is this machine's id.
pub const ENV_OVERRIDE: &str = "BZCLIENT_MACHINE_ID";

/// This machine's id, if it can be determined.
#[must_use]
pub fn current() -> Option<String> {
    if let Some(v) = std::env::var(ENV_OVERRIDE)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        return Some(v);
    }
    static DETECTED: OnceLock<Option<String>> = OnceLock::new();
    DETECTED.get_or_init(detect).clone()
}

#[cfg(target_os = "macos")]
fn detect() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    parse_ioreg(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
fn detect() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_os = "windows")]
fn detect() -> Option<String> {
    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Cryptography",
            "/v",
            "MachineGuid",
        ])
        .output()
        .ok()?;
    parse_reg(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn detect() -> Option<String> {
    None
}

/// The `IOPlatformUUID` value in `ioreg -rd1 -c IOPlatformExpertDevice` output.
#[must_use]
pub fn parse_ioreg(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("\"IOPlatformUUID\""))?;
    let value = line.split('=').nth(1)?.trim().trim_matches('"').trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// The `MachineGuid` value in `reg query … /v MachineGuid` output.
#[must_use]
pub fn parse_reg(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("MachineGuid"))?;
    let value = line.split_whitespace().last()?;
    (value != "MachineGuid" && value != "REG_SZ").then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_platform_outputs() {
        let ioreg = "+-o Root  <class IORegistryEntry>\n  +-o MacBookPro  <class IOPlatformExpertDevice>\n    {\n      \"IOPlatformUUID\" = \"6F2C1A00-1111-2222-3333-ABCDEF012345\"\n      \"model\" = <\"x\">\n    }\n";
        assert_eq!(
            parse_ioreg(ioreg).as_deref(),
            Some("6F2C1A00-1111-2222-3333-ABCDEF012345")
        );
        assert_eq!(parse_ioreg("nothing here"), None);
        let reg = "\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Cryptography\n    MachineGuid    REG_SZ    0f3c-guid\n";
        assert_eq!(parse_reg(reg).as_deref(), Some("0f3c-guid"));
        assert_eq!(parse_reg("nope"), None);
    }

    #[test]
    fn this_machine_has_an_id() {
        // Not asserted on CI containers without one; where present it is stable.
        if let Some(id) = current() {
            assert!(!id.is_empty());
            assert_eq!(current(), Some(id));
        }
    }
}
