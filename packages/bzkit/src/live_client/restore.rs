//! The Restore App's calls (CONFIRMED, bzrestore 10.0.4.1081 capture, `docs/protocol/spec.md`
//! section 6), in the order the app makes them: `b2_create_session`, two `b2_present_credentials`
//! (password, TOTP), `list_b1_computers`, `user_b1_build_file_tree` (browse, select, then
//! `assign_restore_id_and_create_candidate_list` and its status), the candidate-list GET,
//! `download_b1_files_from_vault`, `upload_restore_stats`.
//!
//! Every request here is JSON text labelled `application/x-www-form-urlencoded` (sic) with the
//! user agent `backblaze_agent/<version>`, as the app sends it.

use super::{join, LiveClient};
use crate::restore::{candidate_text, decode_hunk, parse_candidates, read_vault_zip, Candidate, VaultFile};
use crate::{livewire, BzError, Result};
use serde_json::{json, Value};

/// The device name the Restore App signs in with (CONFIRMED).
pub const RESTORE_DEVICE_NAME: &str = "restoreclient";
/// `infoRequested` of the Restore App's `b2_present_credentials` (CONFIRMED). The last block is
/// what returns `legacyTreeRestore`.
const INFO_REQUESTED: [&str; 4] = [
    "accountProfile",
    "legacyTreeRestore",
    "b2Profile",
    "marketing",
];

/// A signed-in Restore App session.
#[derive(Clone)]
pub struct RestoreSession {
    /// The session `authToken`, sent bare in `Authorization` (the `clientToken` is not used).
    pub auth_token: String,
    pub account_id: String,
    pub cluster_num: String,
    /// `apiUrl` of the session: `download_b1_files_from_vault` and `upload_restore_stats`.
    pub api_url: String,
    /// `info.legacyTreeRestore.treeBrowsingUrl`.
    pub tree_url: String,
    /// `info.legacyTreeRestore.restoreInfoUrl` (CONFIRMED present; not called by the app in the
    /// captured restore).
    pub restore_info_url: Option<String>,
}

impl std::fmt::Debug for RestoreSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestoreSession")
            .field("auth_token", &"<redacted>")
            .field("cluster_num", &self.cluster_num)
            .field("tree_url", &self.tree_url)
            .finish_non_exhaustive()
    }
}

/// One computer of `list_b1_computers`.
#[derive(Clone, Debug, PartialEq)]
pub struct Computer {
    pub hguid: String,
    pub name: String,
    pub host_os: String,
    pub files: u64,
    pub bytes: u64,
    pub last_backup_ms: u64,
    /// `has_private_encryption`: the account set its own passphrase, so the server cannot decrypt
    /// (UNKNOWN what the vault then returns).
    pub private_encryption: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeFolder {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeFile {
    pub fid: String,
    pub name: String,
    pub path: String,
    pub size: u64,
}

/// What `upload_restore_stats` reports.
#[derive(Clone, Debug, Default)]
pub struct RestoreStats {
    pub start_ms: u64,
    pub finish_ms: u64,
    pub selected_files: u64,
    pub restored_files: u64,
    pub failed_files: u64,
    pub selected_bytes: u64,
    pub restored_bytes: u64,
    pub failed_bytes: u64,
    pub corrupted_files: u64,
    pub corrupted_bytes: u64,
}

fn u64_of(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

impl LiveClient {
    fn restore_ua() -> String {
        livewire::user_agent_agent()
    }

    async fn restore_post(
        &self,
        url: &str,
        body: &Value,
        token: &str,
        account_id: Option<&str>,
    ) -> Result<Vec<u8>> {
        let mut headers = vec![
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("User-Agent", Self::restore_ua()),
        ];
        if !token.is_empty() {
            headers.push(("Authorization", token.to_string()));
        }
        if let Some(a) = account_id {
            headers.push(("Account-Id", a.to_string()));
        }
        let bytes = if body.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(body).map_err(|e| BzError::Api(e.to_string()))?
        };
        let mut req = self
            .http
            .post(url)
            .timeout(super::transfer_timeout(
                bytes.len() as u64 + super::MAX_RESPONSE_BYTES,
            ))
            .body(bytes);
        for (k, v) in &headers {
            req = req.header(*k, v);
        }
        // The tree host keeps the selection in a `JSESSIONID` session and the app sends it back on
        // every later call (CONFIRMED); the other hosts set none.
        let cookie = self.restore_cookie.lock().ok().and_then(|c| c.clone());
        if let (Some(c), true) = (cookie, url.contains("user_b1_build_file_tree")) {
            req = req.header("Cookie", c);
        }
        let resp = req.send().await.map_err(|e| {
            BzError::Api(format!(
                "POST {} failed: {}",
                crate::redact::url(url),
                super::why(&e)
            ))
        })?;
        let status = resp.status().as_u16();
        if let Some(c) = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(|v| {
                v.strip_prefix("JSESSIONID=")
                    .map(|r| format!("JSESSIONID={}", r.split(';').next().unwrap_or("")))
            })
        {
            if let Ok(mut g) = self.restore_cookie.lock() {
                *g = Some(c);
            }
        }
        let data = resp
            .bytes()
            .await
            .map_err(|e| {
                BzError::Api(format!(
                    "read body from {} failed: {}",
                    crate::redact::url(url),
                    super::why(&e)
                ))
            })?
            .to_vec();
        if status != 200 {
            let clean = crate::redact::url(url);
            let what = clean.rsplit('/').next().unwrap_or(&clean);
            let detail = crate::redact::body(&data, 200);
            return Err(BzError::Api(format!("{what} HTTP {status}: {detail}")));
        }
        Ok(data)
    }

    async fn restore_present(
        &self,
        s: &RestoreSession,
        state: &mut SignIn,
        creds: Value,
    ) -> Result<()> {
        let url = join(&state.api_url, "b2api/v1/b2_present_credentials");
        let (status, j, text) = self
            .post_json(
                &url,
                json!({"authToken": state.auth_token, "credentials": creds, "infoRequested": INFO_REQUESTED}),
                &Self::restore_ua(),
            )
            .await?;
        let _ = s;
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
        if let Some(t) = j["authToken"].as_str() {
            state.auth_token = t.into();
        }
        if let Some(u) = j["apiUrl"].as_str() {
            state.api_url = u.into();
        }
        state.challenge = Self::challenge(&j);
        state.done = state.challenge.is_none() && j["isAuthenticated"].as_bool().unwrap_or(false);
        let p = &j["info"]["accountProfile"];
        if let Some(a) = p["accountId"].as_str() {
            state.account_id = a.into();
            state.cluster = p["clusterNum"].as_str().unwrap_or("000").into();
        }
        let t = &j["info"]["legacyTreeRestore"];
        if let Some(u) = t["treeBrowsingUrl"].as_str() {
            state.tree_url = u.into();
            state.restore_info_url = t["restoreInfoUrl"].as_str().map(str::to_string);
        }
        Ok(())
    }

    /// Sign in as the Restore App does: `b2_create_session` (device `restoreclient`), then the
    /// challenges (`password`, `totp`; an `sms` challenge asks for a code first, as `sign_in`).
    /// `answer(challenge)` supplies each secret. A rejected credential ends the sign-in.
    ///
    /// # Errors
    /// On an HTTP failure, a rejected credential, or a reply without `legacyTreeRestore`.
    pub async fn restore_sign_in(
        &self,
        email: &str,
        mut answer: impl FnMut(&str) -> Result<String>,
    ) -> Result<RestoreSession> {
        let first = self
            .post_json(
                &join(&self.endpoints.b2_session_url, "b2api/v1/b2_create_session"),
                json!({
                    "clientInfo": {"clientType": "com/backblaze/backup/win", "deviceName": RESTORE_DEVICE_NAME},
                    "identity": {"email": email, "identityType": "accountEmail"},
                }),
                &Self::restore_ua(),
            )
            .await?;
        let (status, j, text) = first;
        if status != 200 {
            return Err(BzError::Api(format!(
                "b2_create_session HTTP {status}: {}",
                crate::redact::body_str(&text, 200)
            )));
        }
        let mut st = SignIn {
            auth_token: j["authToken"].as_str().unwrap_or("").into(),
            api_url: j["apiUrl"]
                .as_str()
                .map_or_else(|| self.endpoints.b2_api_url.clone(), str::to_string),
            challenge: Self::challenge(&j),
            ..SignIn::default()
        };
        let shell = RestoreSession {
            auth_token: String::new(),
            account_id: String::new(),
            cluster_num: String::new(),
            api_url: String::new(),
            tree_url: String::new(),
            restore_info_url: None,
        };
        let mut rounds = 0;
        while !st.done {
            rounds += 1;
            let c = st
                .challenge
                .clone()
                .filter(|_| rounds < 8)
                .ok_or_else(|| BzError::Api("sign-in did not complete".into()))?;
            if c == "sms" {
                self.restore_present(
                    &shell,
                    &mut st,
                    json!({"credentialsType": "sms", "resendCode": true}),
                )
                .await?;
                if st.done || st.challenge.as_deref() != Some("sms") {
                    continue;
                }
            }
            let v = answer(&c)?;
            let creds = if c == "password" {
                json!({"credentialsType": "password", "password": v})
            } else {
                // The app sends `enableTrustedClient:false` with the TOTP code (CONFIRMED).
                json!({"credentialsType": c, "code": v, "enableTrustedClient": false})
            };
            self.restore_present(&shell, &mut st, creds).await?;
        }
        if st.account_id.is_empty() {
            return Err(BzError::Api(
                "accountProfile missing from present_credentials".into(),
            ));
        }
        if st.tree_url.is_empty() {
            return Err(BzError::Api(
                "this server did not return legacyTreeRestore (no file-tree restore here)".into(),
            ));
        }
        Ok(RestoreSession {
            auth_token: st.auth_token,
            account_id: st.account_id,
            cluster_num: st.cluster,
            api_url: st.api_url,
            tree_url: st.tree_url,
            restore_info_url: st.restore_info_url,
        })
    }

    /// `POST <ca>/api2/list_b1_computers?cluster_num=&bz_device_id=restoreclient&bz_user_id=`,
    /// empty body. Production's host is `ca<cluster>.secure.backblaze.com` (CONFIRMED).
    ///
    /// # Errors
    /// On an HTTP or JSON failure.
    pub async fn list_computers(&self, s: &RestoreSession) -> Result<Vec<Computer>> {
        let base = if self.endpoints.cluster_hosts {
            format!("https://ca{}.secure.backblaze.com", s.cluster_num)
        } else {
            self.endpoints.ca_base_url.clone()
        };
        let url = format!(
            "{}?cluster_num={}&bz_device_id={RESTORE_DEVICE_NAME}&bz_user_id={}",
            join(&base, "api2/list_b1_computers"),
            s.cluster_num,
            s.account_id
        );
        let data = self
            .restore_post(&url, &json!({}), &s.auth_token, Some(&s.account_id))
            .await?;
        let j: Value = serde_json::from_slice(&data).map_err(|e| BzError::Api(e.to_string()))?;
        Ok(j.as_array()
            .into_iter()
            .flatten()
            .map(|h| Computer {
                hguid: h["hguid"].as_str().unwrap_or("").into(),
                name: h["display_name"].as_str().unwrap_or("").into(),
                host_os: h["host_os"].as_str().unwrap_or("").into(),
                files: u64_of(&h["num_files_backed_up"]),
                bytes: u64_of(&h["num_bytes_backed_up"]),
                last_backup_ms: u64_of(&h["last_backup_date_milllis"]),
                private_encryption: u64_of(&h["has_private_encryption"]) != 0,
            })
            .collect())
    }

    async fn tree(
        &self,
        s: &RestoreSession,
        hguid: &str,
        action: &str,
        extra: Value,
    ) -> Result<Value> {
        let mut body = json!({
            "action": action, "beginBackupTime": "begin", "clusterNum": s.cluster_num,
            "dataType": "json", "hexTopLevelDriveName": "", "hguid": hguid, "lastBackupTime": "now",
        });
        for (k, v) in extra.as_object().into_iter().flatten() {
            body[k] = v.clone();
        }
        // The app's candidate-list calls carry fewer fields than the browsing calls (CONFIRMED).
        if matches!(
            action,
            "assign_restore_id_and_create_candidate_list" | "user_b1_candidate_list_status"
        ) {
            body.as_object_mut()
                .map(|o| o.remove("hexTopLevelDriveName"));
        }
        if action == "user_b1_candidate_list_status" {
            body.as_object_mut().map(|o| o.remove("dataType"));
        }
        let url = join(&s.tree_url, "api2/user_b1_build_file_tree");
        let data = self
            .restore_post(&url, &body, &s.auth_token, Some(&s.account_id))
            .await?;
        serde_json::from_slice(&data).map_err(|e| BzError::Api(format!("{action}: {e}")))
    }

    fn folders(j: &Value) -> Vec<TreeFolder> {
        j["folderList"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| TreeFolder {
                id: f["folderId"].as_str().unwrap_or("").into(),
                name: html_unescape(f["folderName"].as_str().unwrap_or("")),
            })
            .collect()
    }

    /// `load_tree`: the sub-folders of `folder_id` (`"0"` with `reload` is the root, as the app's
    /// first call).
    ///
    /// # Errors
    /// On an HTTP or JSON failure.
    pub async fn tree_load(
        &self,
        s: &RestoreSession,
        hguid: &str,
        folder_id: &str,
        reload: bool,
    ) -> Result<Vec<TreeFolder>> {
        let j = self
            .tree(
                s,
                hguid,
                "load_tree",
                json!({"folderId": folder_id, "loadingNumOfFiles": "0", "reload": reload}),
            )
            .await?;
        Ok(Self::folders(&j))
    }

    /// `folders_and_files`: the sub-folders and the files directly in `folder_id`.
    ///
    /// # Errors
    /// On an HTTP or JSON failure.
    pub async fn tree_folders_and_files(
        &self,
        s: &RestoreSession,
        hguid: &str,
        folder_id: &str,
    ) -> Result<(Vec<TreeFolder>, Vec<TreeFile>)> {
        let j = self
            .tree(
                s,
                hguid,
                "folders_and_files",
                json!({"folderId": folder_id, "loadingNumOfFiles": "0", "reload": false}),
            )
            .await?;
        let files = j["b1FileInfoForDisplayTable"]["fileList"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| TreeFile {
                fid: f["fid"].as_str().unwrap_or("").into(),
                name: html_unescape(f["filename"].as_str().unwrap_or("")),
                path: f["path"].as_str().unwrap_or("").into(),
                size: u64_of(&f["sizeLong"]),
            })
            .collect();
        Ok((Self::folders(&j["userB1FolderResponse"]), files))
    }

    /// `update_folder` / `update_file`: tick or untick. The selection lives on the server
    /// (CONFIRMED); returns the selected file count.
    ///
    /// # Errors
    /// On an HTTP or JSON failure.
    pub async fn tree_check(
        &self,
        s: &RestoreSession,
        hguid: &str,
        id: &str,
        is_file: bool,
        checked: bool,
    ) -> Result<u64> {
        let (action, key) = if is_file {
            ("update_file", "fileId")
        } else {
            ("update_folder", "folderId")
        };
        let j = self
            .tree(s, hguid, action, json!({"checked": checked, key: id}))
            .await?;
        Ok(u64_of(&j["selectedFiles"]))
    }

    /// `assign_restore_id_and_create_candidate_list`: the server snapshots the selection into a
    /// candidate list and returns its `restoreId`.
    ///
    /// # Errors
    /// On an HTTP failure or a reply without `restoreId`.
    pub async fn create_candidate_list(&self, s: &RestoreSession, hguid: &str) -> Result<String> {
        let j = self
            .tree(
                s,
                hguid,
                "assign_restore_id_and_create_candidate_list",
                json!({}),
            )
            .await?;
        j["restoreId"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| BzError::Api("no restoreId in the candidate-list reply".into()))
    }

    /// One `user_b1_candidate_list_status` poll. `None` while the server is still building the
    /// list (`reason: uploadingHunk`); once `status` is true, the hunk URLs in order. The app
    /// polls about once a second, so the caller sleeps between polls.
    ///
    /// # Errors
    /// On an HTTP or JSON failure.
    pub async fn candidate_list_status(
        &self,
        s: &RestoreSession,
        hguid: &str,
        restore_id: &str,
    ) -> Result<Option<Vec<String>>> {
        let j = self
            .tree(
                s,
                hguid,
                "user_b1_candidate_list_status",
                json!({"restoreId": restore_id}),
            )
            .await?;
        if j["status"].as_bool() != Some(true) {
            return Ok(None);
        }
        let mut hunks: Vec<(String, String)> = j["hunkInfo"]["hunks"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v["url"].as_str()?.to_string())))
            .collect();
        hunks.sort();
        Ok(Some(hunks.into_iter().map(|(_, u)| u).collect()))
    }

    /// GET a hunk URL (its own `?Authorization=` query authorises it; no other headers beyond
    /// the user agent, CONFIRMED), check its framing and SHA-1, and parse the candidates.
    ///
    /// # Errors
    /// On an HTTP failure or a bad hunk.
    pub async fn fetch_candidates(&self, url: &str) -> Result<Vec<Candidate>> {
        parse_candidates(&self.fetch_hunk(url).await?)
    }

    /// The same download, as the list's text: every column, for recording what a server sends.
    ///
    /// # Errors
    /// On an HTTP failure or a bad hunk.
    pub async fn fetch_candidate_text(&self, url: &str) -> Result<String> {
        candidate_text(&self.fetch_hunk(url).await?)
    }

    async fn fetch_hunk(&self, url: &str) -> Result<Vec<u8>> {
        let resp = self
            .http
            .get(url)
            .header("User-Agent", Self::restore_ua())
            .timeout(super::transfer_timeout(super::MAX_RESPONSE_BYTES))
            .send()
            .await
            .map_err(|e| {
                BzError::Api(format!(
                    "GET {} failed: {}",
                    crate::redact::url(url),
                    super::why(&e)
                ))
            })?;
        let status = resp.status().as_u16();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| BzError::Api(format!("read hunk: {}", super::why(&e))))?;
        if status != 200 {
            return Err(BzError::Api(format!(
                "hunk download HTTP {status} ({})",
                crate::redact::url(url)
            )));
        }
        decode_hunk(&bytes)
    }

    /// `POST <apiUrl>/api/download_b1_files_from_vault`: ask for `(fguid, sha1)` pairs; the reply
    /// is a zip of the files (decrypted by the server for a host without a private key) and a
    /// `response.json`.
    ///
    /// # Errors
    /// On an HTTP failure or a malformed zip.
    pub async fn download_from_vault(
        &self,
        s: &RestoreSession,
        hguid: &str,
        files: &[(String, String)],
    ) -> Result<Vec<VaultFile>> {
        let list: Vec<Value> = files
            .iter()
            .map(|(g, h)| json!({"fguid": g, "sha1": h}))
            .collect();
        let body = json!({
            "accountId": s.account_id, "clusterNum": s.cluster_num, "hguid": hguid,
            "listOfFileIdsToRestore": list, "version": self.version,
        });
        let url = join(&s.api_url, "api/download_b1_files_from_vault");
        let data = self
            .restore_post(&url, &body, &s.auth_token, Some(&s.account_id))
            .await?;
        read_vault_zip(&data)
    }

    /// `POST <apiUrl>/api2/upload_restore_stats` (no `Account-Id` header, CONFIRMED). The app
    /// sends it last; a failure here never undoes a restore, so callers may ignore the error.
    ///
    /// # Errors
    /// On an HTTP failure or `successful: false`.
    pub async fn upload_restore_stats(
        &self,
        s: &RestoreSession,
        hguid: &str,
        restore_id: &str,
        st: &RestoreStats,
    ) -> Result<()> {
        let body = json!({
            "accountId": s.account_id, "restoreId": restore_id, "hguid": hguid,
            "os": if cfg!(windows) { "win" } else { "mac" }, "method": "app",
            "startTimeMillis": st.start_ms, "finishTimeMillis": st.finish_ms,
            "restoreSuccess": st.failed_files == 0 && st.corrupted_files == 0,
            "filesSelectedForRestore": st.selected_files, "filesSuccessfullyRestored": st.restored_files,
            "filesFailedToRestore": st.failed_files, "bytesSelectedForRestore": st.selected_bytes,
            "bytesSuccessfullyRestored": st.restored_bytes, "bytesFailedToRestore": st.failed_bytes,
            "corruptedFiles": st.corrupted_files, "corruptedBytes": st.corrupted_bytes,
            "missingChunks": false,
            "systemInfo": {
                "exe.arch": std::env::consts::ARCH, "exe.version": self.version,
                "os.type": if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "Darwin" } else { "Linux" },
            },
        });
        let url = join(&s.api_url, "api2/upload_restore_stats");
        let data = self.restore_post(&url, &body, &s.auth_token, None).await?;
        let j: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        if j["successful"].as_bool() == Some(true) {
            Ok(())
        } else {
            Err(BzError::Api("upload_restore_stats was not accepted".into()))
        }
    }
}

#[derive(Default)]
struct SignIn {
    auth_token: String,
    api_url: String,
    challenge: Option<String>,
    done: bool,
    account_id: String,
    cluster: String,
    tree_url: String,
    restore_info_url: Option<String>,
}

/// The tree service HTML-escapes file names (`-` arrives as `&#45;`; production, 2026-12-11).
/// Decodes numeric (`&#45;`, `&#x2d;`) and the five XML named entities; anything else is kept.
fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let decoded = tail.find(';').filter(|&j| j <= 10).and_then(|j| {
            let ent = &tail[1..j];
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => ent
                    .strip_prefix("#x")
                    .or_else(|| ent.strip_prefix("#X"))
                    .map(|h| u32::from_str_radix(h, 16))
                    .or_else(|| ent.strip_prefix('#').map(str::parse::<u32>))
                    .and_then(|r| r.ok())
                    .and_then(char::from_u32),
            };
            ch.map(|c| (c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod html_tests {
    use super::html_unescape;

    #[test]
    fn decodes_tree_names() {
        assert_eq!(html_unescape("catalog&#45;check.txt"), "catalog-check.txt");
        assert_eq!(html_unescape("a&#x2D;b &amp; c&lt;d&gt;"), "a-b & c<d>");
        assert_eq!(html_unescape("plain.txt"), "plain.txt");
        assert_eq!(html_unescape("odd & name;"), "odd & name;");
        assert_eq!(html_unescape("&#99999999;x"), "&#99999999;x");
    }
}
