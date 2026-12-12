//! The PRODUCTION personal-backup flow, as captured on the wire (docs/protocol/spec.md).
//!
//!   b2_create_session → b2_present_credentials ×N (password, sms|totp)     [AUTH]
//!     → at_install_time_add_host (client hguid + inline-escrowed RSA key)   [REGISTER]
//!     → sync_host_info (→ bz_upload_url, bz_auth_token, bz_cvt)             [SESSION]
//!     → get_b1_upload_urls (→ rotating pod targets)
//!     → POST pod…/api/upload_batch_of_files (bz_many_files_2)  result=true  [STORE]
//!
//! Port of `packages/BackblazeKit/Sources/BackblazeKit/API/LiveClient.swift`. Uses `reqwest` with
//! rustls (no OpenSSL), so the binary is a single self-contained file on every OS.

use crate::error::{BzError, Result};
use crate::livewire;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

pub mod restore;

// ============================================================================
// endpoints + persisted identity + session shapes
// ============================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveEndpoints {
    /// api.backblazeb2.com — b2_create_session only.
    pub b2_session_url: String,
    /// ca<cluster>.backblaze.com — registration + control plane.
    pub ca_base_url: String,
    /// api<cluster>.backblazeb2.com — present_credentials, get_b1_upload_urls.
    pub b2_api_url: String,
    /// Backblaze-only quirk: rewrite `ca000`/`api000` host labels to the account's cluster after
    /// sign-in. A self-hosted server serves every plane from its own URL, so it's off there.
    /// (Identities saved before this field existed were all production: default `true`.)
    #[serde(default = "default_true")]
    pub cluster_hosts: bool,
}

/// Whether `e` is the server asking the client to slow down (HTTP 429).
#[must_use]
pub fn is_rate_limited(e: &BzError) -> bool {
    matches!(e, BzError::Api(m) if m.ends_with("HTTP 429"))
}

/// Whether `e` is the server rejecting a submitted credential (wrong password or code).
#[must_use]
pub fn is_credential_problem(e: &BzError) -> bool {
    matches!(e, BzError::Api(m) if m.starts_with("credential problem"))
}

fn default_true() -> bool {
    true
}

impl LiveEndpoints {
    /// Backblaze's production hosts for `cluster`.
    pub fn production(cluster: &str) -> Self {
        LiveEndpoints {
            b2_session_url: "https://api.backblazeb2.com".into(),
            ca_base_url: format!("https://ca{cluster}.backblaze.com"),
            b2_api_url: format!("https://api{cluster}.backblazeb2.com"),
            cluster_hosts: true,
        }
    }

    /// A self-hosted server speaking this protocol: one base URL for the session, control and
    /// storage planes (upload pods are whatever `get_b1_upload_urls` hands out).
    pub fn server(base_url: &str) -> Self {
        let base = base_url.trim_end_matches('/').to_string();
        LiveEndpoints {
            b2_session_url: base.clone(),
            ca_base_url: base.clone(),
            b2_api_url: base,
            cluster_hosts: false,
        }
    }

    /// Parse a destination: `production` (optionally `production:NNN`) or an `http(s)://` URL.
    ///
    /// # Errors
    /// If `dest` is neither.
    pub fn from_destination(dest: &str) -> Result<Self> {
        if dest == "production" {
            return Ok(Self::production("000"));
        }
        if let Some(c) = dest.strip_prefix("production:") {
            if c.len() == 3 && c.chars().all(|ch| ch.is_ascii_digit()) {
                return Ok(Self::production(c));
            }
        }
        if dest.starts_with("http://") || dest.starts_with("https://") {
            return Ok(Self::server(dest));
        }
        Err(BzError::Api(format!(
            "bad server {dest:?}: use an http(s):// URL or `production`"
        )))
    }
}

impl Default for LiveEndpoints {
    fn default() -> Self {
        LiveEndpoints::production("000")
    }
}

/// Persisted after a successful install-time registration.
#[derive(Clone, Serialize, Deserialize)]
pub struct LiveIdentity {
    pub account_id: String,
    pub cluster_num: String,
    pub hguid: String,
    pub nqhost: String,
    pub auth_token: String,
    #[serde(default)]
    pub client_token: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    pub endpoints: LiveEndpoints,
    /// The public half of the key the host registered (SPKI PEM). `sync_host_info`
    /// authenticates with it (the `bzpostp` file, `bzauthenticatemethod=actualkey`), not with a
    /// token. On production that key is also the data key; on a self-hosted destination the
    /// registered key is the escrow key, which differs from the data key, so it is stored.
    /// `None` (an identity saved before this field existed): `sync_host_info` falls back to the
    /// older Glaze form, which a Glaze server still accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_public_key_pem: Option<String>,
    /// The "inherit backup state" code the official client sends as `ibs_code` in every
    /// `sync_host_info` (`ibs_` and 24 hex), taken from `bzhost_testimony_x.xml` by
    /// `bzclient inherit`. `None` is the official client's `none` (a host that never inherited).
    /// Sending `none` for a host that has one makes production answer `ibs_err=incorrect_ibs_code`
    /// and `bz_cvt=no_cvt` (CONFIRMED, 2026-12-11 capture of an inherited host).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_code: Option<String>,
}

impl std::fmt::Debug for LiveIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveIdentity")
            .field("account_id", &self.account_id)
            .field("cluster_num", &self.cluster_num)
            .field("hguid", &self.hguid)
            .field("nqhost", &self.nqhost)
            .field("auth_token", &"<redacted>")
            .field(
                "client_token",
                &self.client_token.as_ref().map(|_| "<redacted>"),
            )
            .field("license", &self.license.as_ref().map(|_| "<redacted>"))
            .field("endpoints", &self.endpoints)
            .finish()
    }
}

/// Per-backup-pass session minted by sync_host_info.
#[derive(Clone)]
pub struct HostSession {
    pub bz_auth_token: String,
    pub bz_upload_url: String,
    pub bz_cvt: String,
    pub license_status: String,
    pub attributes: HashMap<String, String>,
    /// The reply as received. The official client saves it as `bzdc_synchostinfo.xml`, and the
    /// backup-state extras carry that file.
    pub raw: String,
}

impl std::fmt::Debug for HostSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The reply attributes carry the write token and the upload URL: print the rest.
        let attributes: std::collections::BTreeMap<&str, String> = self
            .attributes
            .iter()
            .map(|(k, v)| {
                let v = if crate::redact::is_secret_key(k) {
                    crate::redact::MASK.to_string()
                } else {
                    crate::redact::text(v)
                };
                (k.as_str(), v)
            })
            .collect();
        f.debug_struct("HostSession")
            .field("bz_auth_token", &"<redacted>")
            .field("bz_upload_url", &crate::redact::url(&self.bz_upload_url))
            .field("bz_cvt", &"<redacted>")
            .field("license_status", &self.license_status)
            .field("attributes", &attributes)
            .finish()
    }
}

#[derive(Clone)]
pub struct UploadTarget {
    pub cvt: String,
    pub url: String,
}

/// `cvt` is a vault credential and a URL may carry userinfo or a query: neither is printed.
impl std::fmt::Debug for UploadTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadTarget")
            .field("cvt", &crate::redact::MASK)
            .field("url", &crate::redact::url(&self.url))
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct AccountProfile {
    pub account_id: String,
    pub cluster_num: String,
}

#[derive(Clone)]
pub struct B2Session {
    pub auth_token: String,
    pub api_url: String,
    pub challenge: Option<String>,
    pub is_authenticated: bool,
    pub client_token: Option<String>,
    pub account_profile: Option<AccountProfile>,
}

impl std::fmt::Debug for B2Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("B2Session")
            .field("auth_token", &"<redacted>")
            .field("api_url", &self.api_url)
            .field("challenge", &self.challenge)
            .field("is_authenticated", &self.is_authenticated)
            .field(
                "client_token",
                &self.client_token.as_ref().map(|_| "<redacted>"),
            )
            .field("account_profile", &self.account_profile)
            .finish()
    }
}

// ============================================================================
// client
// ============================================================================

pub struct LiveClient {
    pub endpoints: LiveEndpoints,
    pub identity: Option<LiveIdentity>,
    pub version: String,
    http: reqwest::Client,
    progress: std::sync::Mutex<SyncProgress>,
    /// The tree host's `JSESSIONID`: the restore selection lives in that server session.
    restore_cookie: std::sync::Mutex<Option<String>>,
}

/// The progress fields of `sync_host_info`. The official client reports real values (CONFIRMED,
/// captures of two machines): after the first backup `backup_stage` is `steady_state` and
/// `lastbackup` is the end of the last completed backup in epoch milliseconds, which is the
/// date Backblaze shows for the computer (INFERRED from two machines: the server's
/// `last_backup_date_gmt` equalled that value). A fresh install sends the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncProgress {
    pub totfiles: u64,
    pub curbytes: u64,
    pub totbytes: u64,
    pub lastbackup_ms: u64,
    /// `YYYYMMDDHHMMSS` or `never`.
    pub last_file_uploaded_gmt: String,
    pub backup_stage: String,
}

impl Default for SyncProgress {
    fn default() -> Self {
        SyncProgress {
            totfiles: 1,
            curbytes: 0,
            totbytes: 1,
            lastbackup_ms: 0,
            last_file_uploaded_gmt: "never".into(),
            backup_stage: "initial_backup".into(),
        }
    }
}

/// One file of `bz_comb_inventory`'s reply: what the server holds of a day's comb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombInventoryEntry {
    pub filename: String,
    pub sha1: String,
    pub size_in_bytes: u64,
}

/// `bzsanity` of the catalog uploads: characters 1, 3, 5, 7 of the SHA-1 (hex) of the hguid
/// (CONFIRMED on two hosts).
fn hguid_sanity(hguid: &str) -> String {
    let h: Vec<char> = livewire::sha1_hex(hguid.as_bytes()).chars().collect();
    [h[1], h[3], h[5], h[7]].iter().collect()
}

/// Base allowance per request: connection setup, server processing and a small body.
const REQUEST_BASE_TIMEOUT_SECS: u64 = 300;
/// Slowest transfer rate still treated as progress: 16 KiB/s (about 128 kbit/s).
const MIN_TRANSFER_BYTES_PER_SEC: u64 = 16 * 1024;
/// Largest response a request may carry: one medium-file chunk (official sizing, 100 MiB).
const MAX_RESPONSE_BYTES: u64 = 100 * 1024 * 1024;

/// Whole-request ceiling for moving `bytes`: the base allowance plus the time `bytes` take at
/// the slowest rate we still call progress. A 100 MiB batch gets about 1 h 52 min.
pub fn transfer_timeout(bytes: u64) -> std::time::Duration {
    // Debug builds only (the resilience tests): a server that never answers must not cost five minutes.
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("BZCLIENT_REQUEST_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return std::time::Duration::from_secs(s);
    }
    std::time::Duration::from_secs(REQUEST_BASE_TIMEOUT_SECS + bytes / MIN_TRANSFER_BYTES_PER_SEC)
}

/// A transport error with its causes. reqwest's own text is only "error sending request for
/// url (...)"; what a person needs is the next link of the chain: a DNS failure, a refused
/// connection, a certificate that is not trusted, a reset, a timeout.
fn why(e: &reqwest::Error) -> String {
    use std::error::Error as _;
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        let t = c.to_string();
        if !text.contains(&t) {
            text.push_str(": ");
            text.push_str(&t);
        }
        cause = c.source();
    }
    if e.is_timeout() && !text.contains("timed out") {
        text.push_str(" (timed out)");
    }
    // reqwest names the request URL, and a signed one carries its authorization in the query.
    crate::redact::text(&text)
}

fn join(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

/// Replace a `<prefix><3 digits>` host label with `<prefix><cluster>`, mirroring Swift's retarget.
fn retarget(url: &str, prefix: &str, cluster: &str) -> String {
    let Some(rest) = url.strip_prefix("https://") else {
        return url.to_string();
    };
    let (host, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if let Some(after) = host.strip_prefix(prefix) {
        if after.len() >= 3 && after[..3].chars().all(|c| c.is_ascii_digit()) {
            return format!("https://{prefix}{cluster}{}{tail}", &after[3..]);
        }
    }
    url.to_string()
}

impl LiveClient {
    pub fn new(endpoints: LiveEndpoints, identity: Option<LiveIdentity>) -> Result<Self> {
        let endpoints = identity
            .as_ref()
            .map(|i| i.endpoints.clone())
            .unwrap_or(endpoints);
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            // No client-wide ceiling: official sizing sends a file of 2.5-100 MiB as one POST, which
            // on a slow uplink takes longer than any fixed total. Each request gets a ceiling
            // scaled to its size instead (`transfer_timeout`). reqwest's `read_timeout` is not
            // used: in 0.12 it runs from send until the response headers, upload included.
            // Keepalive probes notice a peer that vanished mid-transfer.
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .build()
            .map_err(|e| BzError::Api(format!("http client build failed: {e}")))?;
        Ok(LiveClient {
            endpoints,
            identity,
            version: livewire::CLIENT_VERSION.to_string(),
            http,
            progress: std::sync::Mutex::new(SyncProgress::default()),
            restore_cookie: std::sync::Mutex::new(None),
        })
    }

    /// What every later `sync_host_info` of this client reports as progress.
    pub fn set_progress(&self, progress: SyncProgress) {
        if let Ok(mut p) = self.progress.lock() {
            *p = progress;
        }
    }

    // ---- transport ----

    async fn send(
        &self,
        url: &str,
        body: Vec<u8>,
        headers: &[(&str, String)],
    ) -> Result<(u16, Vec<u8>)> {
        let timeout = transfer_timeout(body.len() as u64);
        let mut req = self.http.post(url).timeout(timeout).body(body);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let resp = req.send().await.map_err(|e| {
            BzError::Api(format!(
                "POST {} failed: {}",
                crate::redact::url(url),
                why(&e)
            ))
        })?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| {
            BzError::Api(format!(
                "read body from {} failed: {}",
                crate::redact::url(url),
                why(&e)
            ))
        })?;
        Ok((status, bytes.to_vec()))
    }

    async fn post_json(
        &self,
        url: &str,
        obj: Value,
        user_agent: &str,
    ) -> Result<(u16, Value, String)> {
        let body = serde_json::to_vec(&obj).map_err(|e| BzError::Api(e.to_string()))?;
        let (status, data) = self
            .send(
                url,
                body,
                &[
                    ("Content-Type", "application/json".into()),
                    ("User-Agent", user_agent.into()),
                ],
            )
            .await?;
        let text = String::from_utf8_lossy(&data).into_owned();
        let j: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        Ok((status, j, text))
    }

    fn challenge(j: &Value) -> Option<String> {
        match &j["challenge"] {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o
                .get("challengeType")
                .or_else(|| o.get("type"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            _ => None,
        }
    }

    // ---- 1–2. auth (B2 session protocol) ----

    pub async fn create_session(
        &self,
        email: &str,
        device_name: &str,
        client_type: &str,
    ) -> Result<B2Session> {
        let url = join(&self.endpoints.b2_session_url, "b2api/v1/b2_create_session");
        let (status, j, text) = self
            .post_json(
                &url,
                json!({
                    "identity": {"identityType": "accountEmail", "email": email},
                    "clientInfo": {"deviceName": device_name, "clientType": client_type},
                }),
                &livewire::user_agent_installer(),
            )
            .await?;
        if status != 200 {
            return Err(BzError::Api(format!(
                "b2_create_session HTTP {status}: {}",
                crate::redact::body_str(&text, 200)
            )));
        }
        Ok(B2Session {
            auth_token: j["authToken"].as_str().unwrap_or("").to_string(),
            api_url: j["apiUrl"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| self.endpoints.b2_api_url.clone()),
            challenge: Self::challenge(&j),
            is_authenticated: j["isAuthenticated"].as_bool().unwrap_or(false),
            client_token: None,
            account_profile: None,
        })
    }

    pub async fn present_credentials(
        &self,
        s: &B2Session,
        credentials: Value,
    ) -> Result<B2Session> {
        let url = join(&s.api_url, "b2api/v1/b2_present_credentials");
        let (status, j, text) = self
            .post_json(
                &url,
                json!({
                    "credentials": credentials,
                    "infoRequested": ["accountProfile"],
                    "authToken": s.auth_token,
                }),
                &livewire::user_agent_installer(),
            )
            .await?;
        if status != 200 {
            return Err(BzError::Api(format!(
                "b2_present_credentials HTTP {status}: {}",
                crate::redact::body_str(&text, 200)
            )));
        }
        if !j["credentialProblem"].is_null() {
            return Err(BzError::Api(format!(
                "credential problem: {}",
                crate::redact::body_str(&j["credentialProblem"].to_string(), 200)
            )));
        }
        let mut out = s.clone();
        if let Some(t) = j["authToken"].as_str() {
            out.auth_token = t.to_string();
        }
        if let Some(u) = j["apiUrl"].as_str() {
            out.api_url = u.to_string();
        }
        out.challenge = Self::challenge(&j);
        if let Some(ct) = j["clientToken"].as_str() {
            out.client_token = Some(ct.to_string());
        }
        // A session is authenticated ONLY when the server issued no further challenge. A
        // non-null clientToken with `isAuthenticated: false` and another challenge means the
        // loop must continue (e.g. password accepted, SMS/TOTP still pending).
        out.is_authenticated = out.challenge.is_none()
            && (j["isAuthenticated"].as_bool().unwrap_or(false) || out.client_token.is_some());
        let prof = if j["info"]["accountProfile"].is_object() {
            &j["info"]["accountProfile"]
        } else {
            &j["accountProfile"]
        };
        if let Some(acc) = prof["accountId"].as_str() {
            out.account_profile = Some(AccountProfile {
                account_id: acc.to_string(),
                cluster_num: prof["clusterNum"].as_str().unwrap_or("000").to_string(),
            });
        }
        Ok(out)
    }

    /// Drive the challenge loop; `answer` is called for each challenge (password, sms code, …).
    /// A rejected credential ends the sign-in.
    pub async fn sign_in(
        &self,
        email: &str,
        device_name: &str,
        answer: impl FnMut(&str) -> Result<String>,
    ) -> Result<B2Session> {
        self.sign_in_retrying(email, device_name, 1, answer, |_, _| {})
            .await
    }

    /// [`Self::sign_in`], but a rejected credential (`credential problem: …`) re-asks the same
    /// challenge, up to `attempts` times per challenge. `on_rejected(challenge, error)` runs
    /// before each re-ask; the last rejection is returned as the error.
    pub async fn sign_in_retrying(
        &self,
        email: &str,
        device_name: &str,
        attempts: usize,
        mut answer: impl FnMut(&str) -> Result<String>,
        mut on_rejected: impl FnMut(&str, &BzError),
    ) -> Result<B2Session> {
        let mut s = self
            .create_session(email, device_name, "com/backblaze/backup/win")
            .await?;
        let mut rounds = 0;
        let mut tries = 0;
        let mut last_challenge = String::new();
        while !s.is_authenticated && rounds < 6 + attempts * 6 {
            rounds += 1;
            let c = s
                .challenge
                .clone()
                .ok_or_else(|| BzError::Api("no challenge and not authenticated".into()))?;
            if c != last_challenge {
                last_challenge.clone_from(&c);
                tries = 0;
            }
            if c == "sms" {
                // Production only texts a code when asked (api-verification.md §1, step 3).
                s = self
                    .present_credentials(&s, json!({"credentialsType": "sms", "resendCode": true}))
                    .await?;
                if s.is_authenticated || s.challenge.as_deref() != Some("sms") {
                    continue;
                }
            }
            let v = answer(&c)?;
            let creds = if c == "password" {
                json!({"credentialsType": "password", "password": v})
            } else {
                json!({"credentialsType": c, "code": v})
            };
            match self.present_credentials(&s, creds).await {
                Ok(next) => s = next,
                Err(e) if is_credential_problem(&e) && tries + 1 < attempts => {
                    tries += 1;
                    on_rejected(&c, &e);
                }
                Err(e) => return Err(e),
            }
        }
        if !s.is_authenticated {
            return Err(BzError::Api("sign-in did not complete".into()));
        }
        if s.account_profile.is_none() {
            return Err(BzError::Api(
                "accountProfile missing from present_credentials".into(),
            ));
        }
        Ok(s)
    }

    // ---- 3. registration — at_install_time_add_host (NO groupToken) ----

    pub async fn register_host(
        &mut self,
        s: &B2Session,
        private_key_pkcs1_pem: &str,
        hguid: &str,
        host_name: &str,
    ) -> Result<LiveIdentity> {
        let profile = s
            .account_profile
            .as_ref()
            .ok_or_else(|| BzError::Api("sign in first (no accountProfile)".into()))?;
        let eps = if self.endpoints.cluster_hosts {
            LiveEndpoints {
                b2_session_url: self.endpoints.b2_session_url.clone(),
                ca_base_url: retarget(&self.endpoints.ca_base_url, "ca", &profile.cluster_num),
                b2_api_url: retarget(&self.endpoints.b2_api_url, "api", &profile.cluster_num),
                cluster_hosts: true,
            }
        } else {
            self.endpoints.clone()
        };
        let nq = livewire::nqhost(host_name, chrono::Utc::now());
        let body = json!({
            "accountId": profile.account_id,
            "hguid": hguid,
            "nqhostHex": livewire::hex_ascii(&nq),
            "privateKey": private_key_pkcs1_pem,
            "version": self.version,
        });
        let url = join(&eps.ca_base_url, "api2/at_install_time_add_host");
        let (status, data) = self
            .send(
                &url,
                serde_json::to_vec(&body).map_err(|e| BzError::Api(e.to_string()))?,
                &[
                    ("User-Agent", livewire::user_agent_installer()),
                    ("Authorization", s.auth_token.clone()),
                    ("Content-Type", "application/x-www-form-urlencoded".into()),
                ],
            )
            .await?;
        let j: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        let lic = &j["license"];
        let lic_error = lic.is_object() && !lic["error"].is_null();
        if status != 200 || lic_error {
            return Err(BzError::Api(format!(
                "at_install_time_add_host HTTP {status}: {}",
                crate::redact::body(&data, 200)
            )));
        }
        let id = LiveIdentity {
            account_id: j["accountId"]
                .as_str()
                .unwrap_or(&profile.account_id)
                .to_string(),
            cluster_num: profile.cluster_num.clone(),
            hguid: hguid.to_string(),
            nqhost: nq,
            auth_token: s.auth_token.clone(),
            client_token: s.client_token.clone(),
            license: lic["license"].as_str().map(str::to_string),
            endpoints: eps.clone(),
            host_public_key_pem: {
                use rsa::pkcs1::DecodeRsaPrivateKey;
                rsa::RsaPrivateKey::from_pkcs1_pem(private_key_pkcs1_pem)
                    .ok()
                    .and_then(|k| {
                        crate::crypto::export_public_key_spki_pem(&rsa::RsaPublicKey::from(&k)).ok()
                    })
            },
            ibs_code: None,
        };
        self.endpoints = eps;
        self.identity = Some(id.clone());
        Ok(id)
    }

    // ---- 4. control plane (service) ----

    fn require_identity(&self) -> Result<&LiveIdentity> {
        self.identity
            .as_ref()
            .ok_or_else(|| BzError::Api("host not registered".into()))
    }

    /// Multipart POST to ca<cluster>/<path>; returns the parsed `<response>` attributes.
    pub async fn control_post(
        &self,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<(u16, HashMap<String, String>, String)> {
        let id = self.require_identity()?;
        let mp = livewire::multipart(fields, &[]);
        let url = join(&id.endpoints.ca_base_url, path);
        let (status, data) = self
            .send(
                &url,
                mp.body,
                &[
                    ("User-Agent", livewire::user_agent_agent()),
                    ("Content-Type", mp.content_type),
                    ("Authorization", id.auth_token.clone()),
                ],
            )
            .await?;
        let text = String::from_utf8_lossy(&data).into_owned();
        Ok((status, livewire::response_attributes(&text), text))
    }

    /// sync_host_info → mints bz_auth_token + bz_upload_url + bz_cvt (bzchk is the constant "1234").
    pub async fn sync_host_info(
        &self,
        bzchk: &str,
        ibs_code: &str,
        try_to_use_license: bool,
    ) -> Result<HostSession> {
        let id = self.require_identity()?;
        let nqhost_hex = livewire::hex_ascii(&id.nqhost);
        let try_lic = if try_to_use_license { "true" } else { "false" };
        // A caller that has no code of its own (`"none"`) sends the identity's.
        let ibs_code = match (ibs_code, id.ibs_code.as_deref()) {
            ("none", Some(own)) => own,
            (given, _) => given,
        };
        // Field order and values as the official 10.0.4.1081 client sends them on a first
        // backup (CONFIRMED, capture 2026-12-10). The progress fields (totfiles … backup_stage)
        // are the client's real progress (`set_progress`); a fresh client sends the install values.
        let pr = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        let (totfiles, curbytes, totbytes, lastbackup) = (
            pr.totfiles.to_string(),
            pr.curbytes.to_string(),
            pr.totbytes.to_string(),
            pr.lastbackup_ms.to_string(),
        );
        // The boot volume's name as the official Mac client reports it; `none` elsewhere.
        let top_level = crate::volumes::sync_field(&crate::volumes::top_level_drive_name());
        let fields: Vec<(&str, &str)> = vec![
            ("hguid", &id.hguid),
            ("version", &self.version),
            ("bzchk", bzchk),
            ("cluster_num", &id.cluster_num),
            ("is_speed_test", "false"),
            ("recommend_server_skip_write", "false"),
            ("ibs_code", ibs_code),
            ("nqhost_hex", &nqhost_hex),
            ("nqhost_dirty", "false"),
            ("try_to_use_license", try_lic),
            ("try_to_use_prepaid_code", "none"),
            ("top_level_drive_name_hex", &top_level),
            ("num_bzcvt_requested", "4"),
            ("totfiles", &totfiles),
            ("curbytes", &curbytes),
            ("totbytes", &totbytes),
            ("lastbackup", &lastbackup),
            ("last_file_uploaded_gmt", &pr.last_file_uploaded_gmt),
            ("plat", livewire::PLATFORM),
            ("speedthrottle", "50"),
            ("kbitspersec", "201"),
            ("backup_stage", &pr.backup_stage),
            ("previous_bzstorageid", "none"),
            ("bzauthenticatemethod", "actualkey"),
        ];
        let files: Vec<livewire::MultipartFile> = id
            .host_public_key_pem
            .iter()
            .map(|key| livewire::MultipartFile {
                name: "bzpostp".into(),
                filename: "bzdatap.zip".into(),
                data: key.clone().into_bytes(),
            })
            .collect();
        let mp = livewire::multipart(&fields, &files);
        let url = join(&id.endpoints.ca_base_url, "api/sync_host_info");
        // The official client sends no Authorization header here. Without a stored host key
        // (an older self-hosted identity) the session token stands in, as older Glaze did.
        let mut headers = vec![
            ("User-Agent", livewire::user_agent_agent()),
            ("Content-Type", mp.content_type),
        ];
        if files.is_empty() {
            headers.push(("Authorization", id.auth_token.clone()));
        }
        let (status, data) = self.send(&url, mp.body, &headers).await?;
        let text = String::from_utf8_lossy(&data).into_owned();
        let a = livewire::response_attributes(&text);
        let ok = status == 200 && a.get("result").map(String::as_str) == Some("true");
        match (ok, a.get("bz_auth_token"), a.get("bz_upload_url")) {
            (true, Some(tok), Some(url)) => Ok(HostSession {
                bz_auth_token: tok.clone(),
                bz_upload_url: url.clone(),
                bz_cvt: a.get("bz_cvt").cloned().unwrap_or_default(),
                license_status: a.get("bzlicense_status").cloned().unwrap_or_default(),
                attributes: a,
                raw: text.clone(),
            }),
            _ => Err(BzError::Api(format!(
                "sync_host_info failed ({status}): {}",
                a.get("reason").map_or_else(
                    || crate::redact::body_str(&text, 200),
                    |r| crate::redact::body_str(r, 200),
                )
            ))),
        }
    }

    // ---- what the official client publishes after a pass (docs/protocol/spec.md section 9) ----

    /// A multipart POST to the control host with no `Authorization` header: the token travels in
    /// the form, as the official client sends the catalog requests (CONFIRMED).
    async fn ca_form(
        &self,
        path: &str,
        fields: &[(&str, &str)],
        file: livewire::MultipartFile,
    ) -> Result<(u16, HashMap<String, String>, String)> {
        let id = self.require_identity()?;
        let mp = livewire::multipart(fields, &[file]);
        let url = join(&id.endpoints.ca_base_url, path);
        let (status, data) = self
            .send(
                &url,
                mp.body,
                &[
                    ("User-Agent", livewire::user_agent_agent()),
                    ("Content-Type", mp.content_type),
                ],
            )
            .await?;
        let text = String::from_utf8_lossy(&data).into_owned();
        Ok((status, livewire::response_attributes(&text), text))
    }

    fn ibs(&self) -> Result<String> {
        Ok(self
            .require_identity()?
            .ibs_code
            .clone()
            .unwrap_or_else(|| "none".into()))
    }

    fn accepted(what: &str, status: u16, a: &HashMap<String, String>, text: &str) -> Result<()> {
        if status == 200 && a.get("result").map(String::as_str) == Some("true") {
            Ok(())
        } else {
            Err(BzError::Api(format!(
                "{what} failed ({status}): {}",
                a.get("reason").map_or_else(
                    || crate::redact::body_str(&text, 200),
                    |r| crate::redact::body_str(r, 200),
                )
            )))
        }
    }

    /// `bz_comb_inventory`: which combs the server holds for this host, with their SHA-1 and
    /// size. Sent to the storage host (`api<cluster>`) with the session token in
    /// `Authorization` and a JSON body labelled form-encoded (CONFIRMED, user agent
    /// `BzCombInventory/<version>`).
    pub async fn bz_comb_inventory(&self, hs: &HostSession) -> Result<Vec<CombInventoryEntry>> {
        let id = self.require_identity()?;
        let body = serde_json::json!({"accountId": id.account_id, "hguid": id.hguid}).to_string();
        let url = join(&id.endpoints.b2_api_url, "api/bz_comb_inventory");
        let (status, data) = self
            .send(
                &url,
                body.into_bytes(),
                &[
                    ("User-Agent", format!("BzCombInventory/{}", self.version)),
                    ("Content-Type", "application/x-www-form-urlencoded".into()),
                    ("Authorization", hs.bz_auth_token.clone()),
                ],
            )
            .await?;
        let j: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        let files = j["bzcombFiles"]
            .as_array()
            .filter(|_| status == 200)
            .ok_or_else(|| {
                BzError::Api(format!(
                    "bz_comb_inventory HTTP {status}: {}",
                    crate::redact::body(&data, 200)
                ))
            })?;
        Ok(files
            .iter()
            .filter_map(|f| {
                Some(CombInventoryEntry {
                    filename: f["filename"].as_str()?.to_string(),
                    sha1: f["sha1"].as_str()?.to_string(),
                    size_in_bytes: f["sizeInBytes"].as_u64()?,
                })
            })
            .collect())
    }

    /// `upload_bzcomb`: one day's comb as `bz_comb_<day>_1.bzcf` (CONFIRMED field order).
    pub async fn upload_bzcomb(
        &self,
        hs: &HostSession,
        dstfilename: &str,
        comb: Vec<u8>,
    ) -> Result<()> {
        let id = self.require_identity()?;
        let (sanity, ibs) = (hguid_sanity(&id.hguid), self.ibs()?);
        let fields = [
            ("dstfilename", dstfilename),
            ("hguid", id.hguid.as_str()),
            ("version", self.version.as_str()),
            ("cluster_num", id.cluster_num.as_str()),
            ("bzsanity", sanity.as_str()),
            ("bz_auth_token", hs.bz_auth_token.as_str()),
            ("ibs_code", ibs.as_str()),
        ];
        let file = livewire::MultipartFile {
            name: "bzdata".into(),
            filename: "bzdataz.zip".into(),
            data: comb,
        };
        let (status, a, text) = self.ca_form("api/upload_bzcomb", &fields, file).await?;
        Self::accepted("upload_bzcomb", status, &a, &text)
    }

    /// `upload_backup_state_extras` (CONFIRMED field order; `bzchk` is the constant `123456789`).
    pub async fn upload_backup_state_extras(
        &self,
        hs: &HostSession,
        bzdata: Vec<u8>,
    ) -> Result<()> {
        let id = self.require_identity()?;
        let fields = [
            ("cluster_num", id.cluster_num.as_str()),
            ("hguid", id.hguid.as_str()),
            ("version", self.version.as_str()),
            ("bzchk", "123456789"),
            ("bz_auth_token", hs.bz_auth_token.as_str()),
        ];
        let file = livewire::MultipartFile {
            name: "bzdata".into(),
            filename: "bzdataz.zip".into(),
            data: bzdata,
        };
        let (status, a, text) = self
            .ca_form("api/upload_backup_state_extras", &fields, file)
            .await?;
        Self::accepted("upload_backup_state_extras", status, &a, &text)
    }

    /// `clientversion.xml`, the official client's hourly update check (CONFIRMED on machine 3: 7
    /// requests; field order, `bzpostinfo` as `bzdatap.zip`, answer = the version document).
    /// UNKNOWN: what the real `bzpostinfo` holds. The captured one is a 3 kB binary blob with a
    /// fixed 24-byte start that is not a zip, not the testimony XML and not readable without the
    /// official client's key; ASSUMED: the server ignores it. Glaze sends the host testimony text
    /// (`body`) there, so the part exists with the right name, file name and kind.
    ///
    /// # Errors
    /// On a transport failure or a non-200 answer. The caller ignores both: this is only a
    /// check for a newer client.
    pub async fn clientversion(&self, body: &str) -> Result<()> {
        let id = self.require_identity()?;
        let ibs = self.ibs()?;
        let fields = [
            ("hguid", id.hguid.as_str()),
            ("version", self.version.as_str()),
            ("bzchk", "1234"),
            ("ibs_code", ibs.as_str()),
        ];
        let file = livewire::MultipartFile {
            name: "bzpostinfo".into(),
            filename: "bzdatap.zip".into(),
            data: body.as_bytes().to_vec(),
        };
        let (status, _, text) = self.ca_form("api/clientversion.xml", &fields, file).await?;
        if status == 200 {
            Ok(())
        } else {
            Err(BzError::Api(format!(
                "clientversion.xml failed ({status}): {}",
                crate::redact::body_str(&text, 200)
            )))
        }
    }

    /// `host_testimony` (CONFIRMED field order). `body` is [`crate::catalog::testimony_body`].
    pub async fn host_testimony(&self, hs: &HostSession, body: &str) -> Result<()> {
        let id = self.require_identity()?;
        let (n, ibs) = (body.len().to_string(), self.ibs()?);
        let fields = [
            ("hguid", id.hguid.as_str()),
            ("version", self.version.as_str()),
            ("cluster_num", id.cluster_num.as_str()),
            ("bzchk", crate::catalog::TESTIMONY_BZCHK),
            ("bz_auth_token", hs.bz_auth_token.as_str()),
            ("ibs_code", ibs.as_str()),
            ("bzpost_data_numbytes", n.as_str()),
        ];
        let file = livewire::MultipartFile {
            name: "bzpostinfo".into(),
            filename: "bzdatat.zip".into(),
            data: body.as_bytes().to_vec(),
        };
        let (status, a, text) = self.ca_form("api/host_testimony", &fields, file).await?;
        Self::accepted("host_testimony", status, &a, &text)
    }

    /// `filecheck` (CONFIRMED field order; `bzchk` is `1234`; the XML travels as `bzdataz.zip`
    /// uncompressed). Production answered HTTP 429 to bursts: that comes back as an error whose
    /// text ends in `HTTP 429`, for the caller to wait and retry (see [`is_rate_limited`]).
    pub async fn filecheck(
        &self,
        hs: &HostSession,
        xml: &str,
    ) -> Result<crate::catalog::FilecheckReply> {
        let id = self.require_identity()?;
        let ibs = self.ibs()?;
        let fields = [
            ("version", self.version.as_str()),
            ("bzchk", "1234"),
            ("hguid", id.hguid.as_str()),
            ("bz_auth_token", hs.bz_auth_token.as_str()),
            ("ibs_code", ibs.as_str()),
        ];
        let file = livewire::MultipartFile {
            name: "bzdata".into(),
            filename: "bzdataz.zip".into(),
            data: xml.as_bytes().to_vec(),
        };
        let (status, _, text) = self.ca_form("api/filecheck", &fields, file).await?;
        if status != 200 {
            return Err(BzError::Api(format!("filecheck failed: HTTP {status}")));
        }
        Ok(crate::catalog::parse_filecheck_reply(&text))
    }

    /// get_b1_upload_urls {hguid, numberOfUrlsNeeded, authToken} → rotating pod targets.
    pub async fn get_upload_targets(
        &self,
        hs: &HostSession,
        count: u32,
    ) -> Result<Vec<UploadTarget>> {
        let id = self.require_identity()?;
        let url = join(&id.endpoints.b2_api_url, "api2/get_b1_upload_urls");
        // Body and headers as the official client sends them (CONFIRMED, 10.0.4.1081 capture):
        // pretty-printed JSON with a `, ` + newline between members, labelled
        // application/x-www-form-urlencoded (sic), no Authorization header; the token travels
        // in the body.
        let js = |v: &str| serde_json::to_string(v).unwrap_or_default();
        let body = format!(
            "{{\n  \"hguid\": {}, \n  \"numberOfUrlsNeeded\": {count}, \n  \"authToken\": {}\n}}\n",
            js(&id.hguid),
            js(&hs.bz_auth_token)
        );
        let (status, data) = self
            .send(
                &url,
                body.into_bytes(),
                &[
                    ("User-Agent", livewire::user_agent_agent()),
                    ("Content-Type", "application/x-www-form-urlencoded".into()),
                ],
            )
            .await?;
        let text = String::from_utf8_lossy(&data).into_owned();
        let j: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        let arr = j["uploadTargets"]
            .as_array()
            .filter(|_| status == 200)
            .ok_or_else(|| {
                BzError::Api(format!(
                    "get_b1_upload_urls HTTP {status}: {}",
                    crate::redact::body_str(&text, 200)
                ))
            })?;
        Ok(arr
            .iter()
            .filter_map(|d| {
                Some(UploadTarget {
                    cvt: d["cvt"].as_str()?.to_string(),
                    url: d["url"].as_str()?.to_string(),
                })
            })
            .collect())
    }

    // ---- glaze extension: raw chunk download ----

    /// Fetch a stored chunk from a self-hosted glaze server. The host's `bz_auth_token` authorizes
    /// reading the exact bzff32x bytes for the client to verify and decrypt locally.
    ///
    /// TRANSITIONAL. Stands in for `download_b1_files_from_vault` (the Restore app's chunk
    /// download). Missing evidence: that call's request and response are not captured, and the
    /// response is probably server-packaged rather than raw `bzff` (capture-plan F1, F3).
    ///
    /// `POST <b2_api_url>/glaze/v1/get_chunk {hguid, fileId (16 hex), timestamp (14 digits),
    /// authToken}` → bytes. The server keys a stored chunk by fileId plus the upload's
    /// timestamp (the chunk header's `YYYYMMDDHHMMSS`), the way an fguid does, because every
    /// version of a path reuses its fileIds.
    pub async fn fetch_chunk(
        &self,
        hs: &HostSession,
        file_id: u64,
        stamp: &str,
    ) -> Result<Vec<u8>> {
        let id = self.require_identity()?;
        if id.endpoints.cluster_hosts {
            return Err(BzError::Api(
                "raw chunk restore requires a self-hosted glaze server".into(),
            ));
        }
        let url = join(&id.endpoints.b2_api_url, "glaze/v1/get_chunk");
        let body = json!({"hguid": id.hguid, "fileId": format!("{file_id:016x}"), "timestamp": stamp, "authToken": hs.bz_auth_token});
        let (status, data) = self
            .send(
                &url,
                serde_json::to_vec(&body).map_err(|e| BzError::Api(e.to_string()))?,
                &[
                    ("Content-Type", "application/json".into()),
                    ("User-Agent", livewire::user_agent_agent()),
                ],
            )
            .await?;
        if status != 200 {
            return Err(BzError::Api(format!(
                "get_chunk {file_id:x} {stamp} HTTP {status}: {}",
                crate::redact::body(&data, 200)
            )));
        }
        Ok(data)
    }

    // ---- glaze extension: per-host blobs and the account's hosts (docs/approach/recovery.md §3) ----

    async fn glaze_request(
        &self,
        method: reqwest::Method,
        url: &str,
        token: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>)> {
        // A body is an upload; without one the response may be a whole chunk (restore).
        let bytes = body.as_ref().map_or(MAX_RESPONSE_BYTES, |b| b.len() as u64);
        let mut req = self
            .http
            .request(method.clone(), url)
            .timeout(transfer_timeout(bytes))
            .header("Authorization", token)
            .header("User-Agent", livewire::user_agent_agent());
        if let Some(b) = body {
            req = req
                .header("Content-Type", "application/octet-stream")
                .body(b);
        }
        let resp = req.send().await.map_err(|e| {
            BzError::Api(format!(
                "{method} {} failed: {}",
                crate::redact::url(url),
                why(&e)
            ))
        })?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| {
            BzError::Api(format!(
                "read body from {} failed: {}",
                crate::redact::url(url),
                why(&e)
            ))
        })?;
        Ok((status, bytes.to_vec()))
    }

    fn glaze_error(what: &str, status: u16, data: &[u8]) -> BzError {
        let detail = crate::redact::body(data, 200);
        if status == 404 && Self::no_endpoint(data) {
            return BzError::Api(format!(
                "{what}: this server has no glaze extension API (recovery needs a glaze server)"
            ));
        }
        BzError::Api(format!("{what} HTTP {status}: {detail}"))
    }

    /// A 404 for the route itself (not for a missing blob): the server has no glaze extension.
    fn no_endpoint(data: &[u8]) -> bool {
        let t = String::from_utf8_lossy(data);
        t.contains("no such endpoint") || t.contains("Cannot ") || !t.starts_with('{')
    }

    fn blob_url(&self, name: &str) -> Result<String> {
        let id = self.require_identity()?;
        Ok(join(
            &id.endpoints.b2_api_url,
            &format!("glaze/v1/blobs/{name}"),
        ))
    }

    /// PUT /glaze/v1/blobs/<name> — atomically replace one of this host's blobs.
    ///
    /// TRANSITIONAL (this and the other blob calls). The catalog segments stand in for the
    /// uploaded `bz_done` in `bz_comb`, which is gated until its layout is captured (E1); the
    /// `envelope` and `meta` blobs have no official equivalent (Glaze keeps the data key off the
    /// server). Recovery from the official catalog also needs the `inherit_backup_state_*`
    /// request and response (E5).
    pub async fn put_blob(&self, hs: &HostSession, name: &str, bytes: Vec<u8>) -> Result<()> {
        let url = self.blob_url(name)?;
        let (status, data) = self
            .glaze_request(reqwest::Method::PUT, &url, &hs.bz_auth_token, Some(bytes))
            .await?;
        if status != 200 {
            return Err(Self::glaze_error(
                &format!("put blob {name}"),
                status,
                &data,
            ));
        }
        Ok(())
    }

    /// GET /glaze/v1/blobs/<name>; `None` when the host has no such blob.
    pub async fn get_blob(&self, hs: &HostSession, name: &str) -> Result<Option<Vec<u8>>> {
        let url = self.blob_url(name)?;
        let (status, data) = self
            .glaze_request(reqwest::Method::GET, &url, &hs.bz_auth_token, None)
            .await?;
        match status {
            200 => Ok(Some(data)),
            404 if !Self::no_endpoint(&data) => Ok(None),
            _ => Err(Self::glaze_error(
                &format!("get blob {name}"),
                status,
                &data,
            )),
        }
    }

    /// DELETE /glaze/v1/blobs/<name>; `false` when the host had no such blob.
    pub async fn delete_blob(&self, hs: &HostSession, name: &str) -> Result<bool> {
        let url = self.blob_url(name)?;
        let (status, data) = self
            .glaze_request(reqwest::Method::DELETE, &url, &hs.bz_auth_token, None)
            .await?;
        match status {
            200 | 204 => Ok(true),
            404 if !Self::no_endpoint(&data) => Ok(false),
            _ => Err(Self::glaze_error(
                &format!("delete blob {name}"),
                status,
                &data,
            )),
        }
    }

    /// GET /glaze/v1/blobs — the names of this host's blobs.
    pub async fn list_blobs(&self, hs: &HostSession) -> Result<Vec<String>> {
        let id = self.require_identity()?;
        let url = join(&id.endpoints.b2_api_url, "glaze/v1/blobs");
        let (status, data) = self
            .glaze_request(reqwest::Method::GET, &url, &hs.bz_auth_token, None)
            .await?;
        if status != 200 {
            return Err(Self::glaze_error("list blobs", status, &data));
        }
        let j: Value = serde_json::from_slice(&data).map_err(|e| BzError::Api(e.to_string()))?;
        Ok(j["blobs"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| b["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// GET /glaze/v1/hosts with a signed-in session: the account's backups (raw JSON objects:
    /// `hguid`, `nqhost`, `registeredAt`, `lastSync`, `hasEnvelope`, `meta`).
    ///
    /// TRANSITIONAL. Stands in for `api2/list_b1_computers`. Its request is CONFIRMED (bearer
    /// `Authorization` + `Account-Id`, body `{}`), but only an empty `[]` response was captured,
    /// so the item fields are unknown (capture-plan F7). Switch once they are.
    pub async fn list_hosts(&self, s: &B2Session) -> Result<Vec<Value>> {
        let url = join(&self.endpoints.b2_api_url, "glaze/v1/hosts");
        let (status, data) = self
            .glaze_request(reqwest::Method::GET, &url, &s.auth_token, None)
            .await?;
        if status != 200 {
            return Err(Self::glaze_error("list hosts", status, &data));
        }
        let j: Value = serde_json::from_slice(&data).map_err(|e| BzError::Api(e.to_string()))?;
        Ok(j["hosts"].as_array().cloned().unwrap_or_default())
    }

    // ---- 5. upload ----

    /// POST <pod>/api/upload_batch_of_files (text/xml). Tries targets in order (primary → fallback).
    /// The batch fguid embeds the target's cvt, so the body is built per target.
    pub async fn upload_batch_of_files(
        &self,
        hs: &HostSession,
        targets: &[UploadTarget],
        mut body: impl FnMut(&UploadTarget) -> Result<Vec<u8>>,
    ) -> Result<UploadTarget> {
        let token = hs.bz_auth_token.clone();
        self.pod_post("upload_batch_of_files", targets, |t| {
            Ok((
                "api/upload_batch_of_files",
                body(t)?,
                vec![
                    ("Content-Type", "text/xml".to_string()),
                    ("Authorization", token.clone()),
                ],
            ))
        })
        .await
    }

    /// POST <pod>/api/upload_to_vault: one 10 MiB part of a large file, as the official client
    /// sends it (CONFIRMED, 10.0.4.1081 capture). Multipart, fields in this order:
    /// `bz_auth_token`, `fguid`, `bz_sha1` (SHA-1 of the chunk, hex), then the bare bzff32x
    /// chunk as the `bzdata` file (`bzdataz.zip`, `Content-Type: binary`). No Authorization
    /// header. `part` returns the fguid and the chunk for a target (the fguid carries the
    /// target's cvt).
    pub async fn upload_to_vault(
        &self,
        hs: &HostSession,
        targets: &[UploadTarget],
        mut part: impl FnMut(&UploadTarget) -> Result<(String, Vec<u8>)>,
    ) -> Result<UploadTarget> {
        let token = hs.bz_auth_token.clone();
        self.pod_post("upload_to_vault", targets, |t| {
            let (fguid, chunk) = part(t)?;
            let sha1 = livewire::sha1_hex(&chunk);
            let mp = livewire::multipart(
                &[
                    ("bz_auth_token", token.as_str()),
                    ("fguid", fguid.as_str()),
                    ("bz_sha1", sha1.as_str()),
                ],
                &[livewire::MultipartFile {
                    name: "bzdata".into(),
                    filename: "bzdataz.zip".into(),
                    data: chunk,
                }],
            );
            Ok((
                "api/upload_to_vault",
                mp.body,
                vec![("Content-Type", mp.content_type)],
            ))
        })
        .await
    }

    /// Try each target in order until one accepts (`result="true"`).
    async fn pod_post(
        &self,
        what: &str,
        targets: &[UploadTarget],
        mut request: impl FnMut(
            &UploadTarget,
        ) -> Result<(&'static str, Vec<u8>, Vec<(&'static str, String)>)>,
    ) -> Result<UploadTarget> {
        let mut errors: Vec<String> = Vec::new();
        for t in targets {
            let (path, b, extra) = match request(t) {
                Ok(r) => r,
                Err(e) => {
                    errors.push(format!(
                        "{}: {}",
                        crate::redact::url(&t.url),
                        crate::redact::text(&e.to_string())
                    ));
                    continue;
                }
            };
            let url = join(&t.url, path);
            let mut headers = vec![("User-Agent", livewire::user_agent_agent())];
            headers.extend(extra);
            let sent_bytes = b.len();
            match self.send(&url, b, &headers).await {
                Ok((status, data)) => {
                    let text = String::from_utf8_lossy(&data).into_owned();
                    upload_trace(
                        what,
                        &t.url,
                        sent_bytes,
                        &format!(
                            "status={status} body={}",
                            crate::redact::body_str(&text, 400)
                        ),
                    );
                    let a = livewire::response_attributes(&text);
                    if status == 200 && a.get("result").map(String::as_str) == Some("true") {
                        return Ok(t.clone());
                    }
                    let reason = a.get("reason").map_or_else(
                        || crate::redact::body_str(&text, 120),
                        |r| crate::redact::body_str(r, 120),
                    );
                    // A glaze server names the failed check; Backblaze's pod doesn't.
                    let detail = a
                        .get("glaze_detail")
                        .map(|d| format!(" ({})", crate::redact::body_str(d, 200)))
                        .unwrap_or_default();
                    errors.push(format!(
                        "{}: HTTP {status} {reason}{detail}",
                        crate::redact::url(&t.url)
                    ));
                }
                Err(e) => {
                    let e = crate::redact::text(&e.to_string());
                    upload_trace(what, &t.url, sent_bytes, &format!("transport error: {e}"));
                    errors.push(format!("{}: {e}", crate::redact::url(&t.url)));
                }
            }
        }
        Err(BzError::Api(format!(
            "{what} failed on all {} targets: {}",
            targets.len(),
            errors.join("; ")
        )))
    }
}

/// With `BZCLIENT_UPLOAD_TRACE=1`, one stderr line per pod request: the call, the target's host
/// (no userinfo, path or query), the request size and the pod's status and answer.
fn upload_trace(what: &str, url: &str, bytes: usize, outcome: &str) {
    if std::env::var_os("BZCLIENT_UPLOAD_TRACE").is_some_and(|v| !v.is_empty() && v != "0") {
        eprintln!("{}", upload_trace_line(what, url, bytes, outcome));
    }
}

/// The text of one trace line. `outcome` is redacted here as well, so no caller can leave a
/// URL query, a token field or a long token-like run in a trace.
fn upload_trace_line(what: &str, url: &str, bytes: usize, outcome: &str) -> String {
    let clean = crate::redact::url(url);
    let host = clean
        .split_once("://")
        .map_or(clean.as_str(), |(_, r)| r)
        .split('/')
        .next()
        .unwrap_or("");
    let outcome = crate::redact::body_str(outcome, 400);
    format!("upload-trace: reply call={what} host={host} request_bytes={bytes} {outcome}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_answers_hide_tokens() {
        let body =
            r#"<response result="false" reason="interrupted" tok="1_abcdefghijklmnopqrstuvwx"/>"#;
        let r = crate::redact::body_str(body, 400);
        assert!(
            r.contains("reason=\"interrupted\"")
                && r.contains("<redacted>")
                && !r.contains("abcdefgh")
        );
    }

    /// Resilience: reqwest's own text for a failed connection is "error sending request for url",
    /// whatever the cause. The message a person reads must say whether the name did not resolve,
    /// the port refused, or the certificate was not trusted.
    #[tokio::test]
    async fn a_transport_error_says_why() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let client = reqwest::Client::new();
        let refused = client
            .get(format!("http://127.0.0.1:{port}/"))
            .send()
            .await
            .unwrap_err();
        assert!(
            !refused.to_string().contains("refused"),
            "the bare text hides the cause"
        );
        let text = why(&refused);
        assert!(
            text.contains("onnect") && text.to_lowercase().contains("refused"),
            "{text}"
        );
        let dns = client
            .get("http://no-such-host.invalid/")
            .send()
            .await
            .unwrap_err();
        assert!(why(&dns).contains("dns error"), "{}", why(&dns));
    }

    /// The trace names a host and a size; a marker in the URL (userinfo, path query) or in the
    /// pod's answer never reaches the line.
    #[test]
    fn trace_lines_never_carry_secrets() {
        const M: &str = "SYNTH-SECRET-MARKER";
        let line = upload_trace_line(
            "upload_to_vault",
            &format!("https://u:{M}@pod-1.example:8443/api/x?sig={M}#{M}"),
            1234,
            &format!(
                r#"status=200 body=<response result="false" bz_auth_token="{M}" tok="{M}"/> https://dl.example/f?Authorization={M}"#
            ),
        );
        assert!(!line.contains("SYNTH"), "{line}");
        assert!(
            line.contains("host=pod-1.example:8443") && line.contains("request_bytes=1234"),
            "{line}"
        );
        let e = upload_trace_line(
            "x",
            "https://h/",
            1,
            &format!("transport error: connect to http://a:{M}@h/?k={M} refused"),
        );
        assert!(!e.contains("SYNTH") && e.contains("refused"), "{e}");
    }

    #[test]
    fn transfer_timeout_scales_with_size() {
        // A small control call keeps the old five-minute ceiling.
        assert_eq!(transfer_timeout(1024).as_secs(), 300);
        // A 100 MiB medium file at 128 kbit/s still fits: 6,400 s of transfer on top.
        assert_eq!(transfer_timeout(100 * 1024 * 1024).as_secs(), 300 + 6400);
    }

    #[test]
    fn retarget_rewrites_cluster_label() {
        assert_eq!(
            retarget("https://ca000.backblaze.com", "ca", "007"),
            "https://ca007.backblaze.com"
        );
        assert_eq!(
            retarget("https://api000.backblazeb2.com", "api", "042"),
            "https://api042.backblazeb2.com"
        );
        // leaves non-matching hosts alone
        assert_eq!(
            retarget("https://api.backblazeb2.com", "api", "007"),
            "https://api.backblazeb2.com"
        );
    }

    #[test]
    fn join_paths() {
        assert_eq!(join("https://x.com/", "/a/b"), "https://x.com/a/b");
        assert_eq!(join("https://x.com", "a/b"), "https://x.com/a/b");
    }

    #[test]
    fn destinations() {
        let p = LiveEndpoints::from_destination("production:007").unwrap();
        assert_eq!(p.ca_base_url, "https://ca007.backblaze.com");
        assert!(p.cluster_hosts);
        // A self-hosted server: one base URL, and no cluster host rewriting — even when its
        // hostname happens to look like a Backblaze cluster label.
        let s = LiveEndpoints::from_destination("https://ca123.example.com/").unwrap();
        assert_eq!(s.ca_base_url, "https://ca123.example.com");
        assert_eq!(s.b2_session_url, s.b2_api_url);
        assert!(!s.cluster_hosts);
        assert!(LiveEndpoints::from_destination("ftp://x").is_err());
        assert!(LiveEndpoints::from_destination("production:7").is_err());
        // Identities saved before `cluster_hosts` existed were production.
        let old: LiveEndpoints =
            serde_json::from_str(r#"{"b2_session_url":"a","ca_base_url":"b","b2_api_url":"c"}"#)
                .unwrap();
        assert!(old.cluster_hosts);
    }

    #[test]
    fn production_endpoints() {
        let e = LiveEndpoints::production("000");
        assert_eq!(e.ca_base_url, "https://ca000.backblaze.com");
        assert_eq!(e.b2_api_url, "https://api000.backblazeb2.com");
    }
}
