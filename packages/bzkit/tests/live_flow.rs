//! Offline end-to-end test of the production flow against a mock Backblaze.
//!
//! The mock enforces the wire contract the real servers were observed to check
//! (docs/protocol/spec.md): challenge loop, inline-escrowed PKCS#1 key at registration, multipart
//! control plane with the constant `bzchk`, `text/xml` uploads authorized by `bz_auth_token`,
//! and — at the pod — a fully valid `bz_many_files_2` batch (index SHA-1, whole-chunk SHA-1,
//! JAMCRC trailers, the payload's required `0x71` terminator, lead-entry type digit). The primary pod rejects with
//! `interrupted`, so the client's primary→fallback behaviour is exercised too.
#![cfg(feature = "net")]

use bzkit::crypto;
use bzkit::live_client::{LiveClient, LiveEndpoints};
use bzkit::livewire;
use bzkit::pack::{self, CHUNK_PLAINTEXT_DEFAULT};
use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

const SESSION_TOKEN: &str = "sess_tok";
const BZ_AUTH: &str = "1_write_token";
const CVT: &str = "c000_v0001418_t0012";

/// Pod-side validation of an upload body: everything the real pod checks before storing.
struct ValidBatch;
impl Match for ValidBatch {
    fn matches(&self, req: &Request) -> bool {
        let Ok(dec) = livewire::decode_bzmany2(&req.body) else {
            return false;
        };
        dec.index_sha1_valid
            && dec.fguid.ends_with(CVT)
            && dec.entries.iter().enumerate().all(|(pos, e)| {
                let Ok(c) = livewire::decode_bzff_chunk(&e.chunk) else {
                    return false;
                };
                livewire::verify_bzff_trailer(&e.chunk)
                    && e.content_sha1 == livewire::sha1(&e.chunk).to_vec()
                    && livewire::payload_is_terminated(&c.payload)
                    && c.type_digit == u8::from(pos != 0)
            })
    }
}

/// Registration body: JSON (sent as x-www-form-urlencoded, sic) with the PKCS#1 key inline.
struct ValidRegistration;
impl Match for ValidRegistration {
    fn matches(&self, req: &Request) -> bool {
        let Ok(j) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
            return false;
        };
        j["privateKey"]
            .as_str()
            .is_some_and(|k| k.starts_with("-----BEGIN RSA PRIVATE KEY-----"))
            && j["hguid"].as_str().is_some_and(|h| h.len() == 24)
            && j["accountId"] == "acct123"
            && j.get("groupToken").is_none()
    }
}

#[tokio::test]
async fn full_flow_sign_in_register_session_upload_with_fallback() {
    let server = MockServer::start().await;
    let uri = server.uri();

    // 1–2. auth: create_session → password challenge → sms challenge → authenticated.
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_create_session"))
        .and(body_string_contains("\"clientInfo\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "apiUrl": uri, "challenge": "password", "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"password\":\"hunter2\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "challenge": {"challengeType": "sms"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    // The sms challenge: the client must ask for the code to be sent before answering it.
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"resendCode\":true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "challenge": {"challengeType": "sms"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"code\":\"424242\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "isAuthenticated": true, "clientToken": "ct_1_x",
            "info": {"accountProfile": {"accountId": "acct123", "clusterNum": "000"}}
        })))
        .expect(1)
        .mount(&server)
        .await;

    // 3. registration.
    Mock::given(method("POST"))
        .and(path("/api2/at_install_time_add_host"))
        .and(header("Authorization", SESSION_TOKEN))
        .and(header("Content-Type", "application/x-www-form-urlencoded"))
        .and(ValidRegistration)
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "accountId": "acct123", "license": {"license": "lic_ok", "error": null}
        })))
        .expect(1)
        .mount(&server)
        .await;

    // 4. control plane: sync_host_info (multipart, constant bzchk) + upload targets.
    Mock::given(method("POST"))
        .and(path("/api/sync_host_info"))
        // As the official client (capture 2026-12-10): no Authorization header; the host's
        // public key travels as the `bzpostp` file instead.
        .and(NoHeader("authorization"))
        .and(body_string_contains("name=\"bzauthenticatemethod\"\r\n\r\nactualkey\r\n"))
        .and(body_string_contains("name=\"bzpostp\"; filename=\"bzdatap.zip\"\r\nContent-Type: binary\r\n\r\n-----BEGIN PUBLIC KEY-----\n"))
        .and(body_string_contains("name=\"bzchk\"\r\n\r\n1234\r\n"))
        .and(body_string_contains("name=\"nqhost_dirty\"\r\n\r\nfalse\r\n"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(
            r#"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none" bz_auth_token="{BZ_AUTH}" bz_upload_url="{uri}" bz_cvt="{CVT}"/></content>"#
        )))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api2/get_b1_upload_urls"))
        // As the official client (capture 2026-12-10): JSON labelled form-urlencoded, members
        // in this order and layout, no Authorization header.
        .and(NoHeader("authorization"))
        .and(header("Content-Type", "application/x-www-form-urlencoded"))
        .and(body_string_contains(format!(
            "\"numberOfUrlsNeeded\": 4, \n  \"authToken\": \"{BZ_AUTH}\"\n}}\n"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "uploadTargets": [{"cvt": CVT, "url": format!("{uri}/primary")}, {"cvt": CVT, "url": uri}]
        })))
        .expect(1)
        .mount(&server)
        .await;

    // 5. pods: primary says interrupted, fallback validates and accepts.
    Mock::given(method("POST"))
        .and(path("/primary/api/upload_batch_of_files"))
        .respond_with(ResponseTemplate::new(500).set_body_string(
            r#"<content><response result="false" reason="interrupted"/></content>"#,
        ))
        .expect(1..)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/upload_batch_of_files"))
        .and(header("Authorization", BZ_AUTH))
        .and(header("Content-Type", "text/xml"))
        .and(ValidBatch)
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none"/></content>"#,
        ))
        .expect(1..)
        .mount(&server)
        .await;

    // Large-file parts: upload_to_vault, multipart, no Authorization header.
    Mock::given(method("POST"))
        .and(path("/api/upload_to_vault"))
        .and(NoHeader("authorization"))
        .and(body_string_contains("name=\"bz_auth_token\"\r\n\r\n"))
        .and(body_string_contains("name=\"fguid\"\r\n\r\n4_h"))
        .and(body_string_contains("name=\"bz_sha1\"\r\n\r\n"))
        .and(body_string_contains("name=\"bzdata\"; filename=\"bzdataz.zip\"\r\nContent-Type: binary\r\n\r\nPART"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none"/></content>"#,
        ))
        .expect(1)
        .mount(&server)
        .await;

    // ---- drive the client ----
    let eps = LiveEndpoints::server(&uri);
    let mut live = LiveClient::new(eps, None).unwrap();
    let mut answers = vec!["424242".to_string(), "hunter2".to_string()];
    let session = live
        .sign_in("me@example.test", "box", |_challenge| {
            Ok(answers.pop().unwrap())
        })
        .await
        .unwrap();
    assert!(session.is_authenticated);

    let kp = crypto::generate_rsa_keypair(2048).unwrap();
    let pem = crypto::export_private_key_pkcs1_pem(&kp.private_key).unwrap();
    let hguid = livewire::generate_hguid();
    let id = live
        .register_host(&session, &pem, &hguid, "0123456789ab")
        .await
        .unwrap();
    assert_eq!(id.license.as_deref(), Some("lic_ok"));
    assert_eq!(id.account_id, "acct123");

    let hs = live.sync_host_info("1234", "none", false).await.unwrap();
    assert_eq!(hs.bz_auth_token, BZ_AUTH);
    let targets = live.get_upload_targets(&hs, 4).await.unwrap();
    assert_eq!(targets.len(), 2);

    // A small file and a three-chunk large file, packed into one batch.
    let small = b"small file".to_vec();
    let large: Vec<u8> = (0..(2 * CHUNK_PLAINTEXT_DEFAULT + 99))
        .map(|i| (i % 253) as u8)
        .collect();
    let files = [small, large];
    let keys: Vec<Vec<u8>> = files.iter().map(|_| crypto::random_bytes(16)).collect();
    let sizes: Vec<u64> = files.iter().map(|f| f.len() as u64).collect();
    let plan = pack::plan_upload(
        &sizes,
        1,
        CHUNK_PLAINTEXT_DEFAULT,
        pack::DEFAULT_MAX_BATCH_BYTES,
    )
    .unwrap();
    assert_eq!(plan.len(), 1);
    let entries: Vec<_> = plan[0]
        .chunks
        .iter()
        .enumerate()
        .map(|(pos, c)| {
            let off = usize::try_from(c.offset).unwrap();
            pack::seal_chunk(
                c,
                &files[c.source][off..off + c.len],
                &keys[c.source],
                pos,
                &hguid,
                "20261207225836",
            )
            .unwrap()
        })
        .collect();
    assert_eq!(entries.len(), 4);

    let chosen = live
        .upload_batch_of_files(&hs, &targets, |t| {
            livewire::encode_bzmany2(
                &livewire::fguid(&hguid, 0, &t.cvt, chrono::Utc::now())?,
                &entries,
            )
        })
        .await
        .unwrap();
    assert_eq!(chosen.url, uri, "fallback pod should have accepted");

    // One large-file part goes to upload_to_vault (the primary pod has no such mock: 404, so the
    // fallback is used again).
    let part = live
        .upload_to_vault(&hs, &targets, |t| {
            Ok((
                livewire::fguid(&hguid, 0x15, &t.cvt, chrono::Utc::now())?,
                b"PARTchunk".to_vec(),
            ))
        })
        .await
        .unwrap();
    assert_eq!(part.url, uri);
}

#[tokio::test]
async fn upload_reports_every_target_failure() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string(
            r#"<content><response result="false" reason="interrupted"/></content>"#,
        ))
        .mount(&server)
        .await;
    let uri = server.uri();
    let id = bzkit::live_client::LiveIdentity {
        host_public_key_pem: None,
        ibs_code: None,
        account_id: "a".into(),
        cluster_num: "000".into(),
        hguid: "0123456789abcdef01234567".into(),
        nqhost: "0123456789ab_2026_12_07".into(),
        auth_token: SESSION_TOKEN.into(),
        client_token: None,
        license: None,
        endpoints: LiveEndpoints::server(&uri),
    };
    let live = LiveClient::new(LiveEndpoints::default(), Some(id)).unwrap();
    let hs = bzkit::live_client::HostSession {
        bz_auth_token: BZ_AUTH.into(),
        bz_upload_url: uri.clone(),
        bz_cvt: CVT.into(),
        license_status: String::new(),
        attributes: Default::default(),
        raw: String::new(),
    };
    let targets = vec![
        bzkit::live_client::UploadTarget {
            cvt: CVT.into(),
            url: format!("{uri}/a"),
        },
        bzkit::live_client::UploadTarget {
            cvt: CVT.into(),
            url: format!("{uri}/b"),
        },
    ];
    let err = live
        .upload_batch_of_files(&hs, &targets, |_| Ok(vec![1, 2, 3]))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("all 2 targets"), "{err}");
    assert_eq!(err.matches("interrupted").count(), 2, "{err}");
}

#[tokio::test]
async fn sign_in_supports_totp_without_resend_code() {
    let server = MockServer::start().await;
    let uri = server.uri();

    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_create_session"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "apiUrl": uri, "challenge": {"challengeType": "password"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"credentialsType\":\"password\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "challenge": {"challengeType": "totp"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"credentialsType\":\"totp\""))
        .and(body_string_contains("\"code\":\"123456\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "isAuthenticated": true, "clientToken": "ct_1_totp",
            "info": {"accountProfile": {"accountId": "acct_totp", "clusterNum": "000"}}
        })))
        .expect(1)
        .mount(&server)
        .await;

    let live = LiveClient::new(LiveEndpoints::server(&uri), None).unwrap();
    let mut seen_challenges = Vec::new();
    let session = live
        .sign_in("totp@example.test", "box", |c| {
            seen_challenges.push(c.to_string());
            Ok(match c {
                "password" => "secret".into(),
                "totp" => "123456".into(),
                other => panic!("unexpected challenge {other}"),
            })
        })
        .await
        .unwrap();
    assert!(session.is_authenticated);
    assert_eq!(seen_challenges, vec!["password", "totp"]);
    assert_eq!(
        session.account_profile.as_ref().unwrap().account_id,
        "acct_totp"
    );
}

#[tokio::test]
async fn client_token_with_pending_challenge_does_not_end_sign_in_early() {
    let server = MockServer::start().await;
    let uri = server.uri();

    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_create_session"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "apiUrl": uri, "challenge": {"challengeType": "password"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"credentialsType\":\"password\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            // Password accepted (clientToken minted) but the server issues another challenge:
            // the session must NOT be treated as authenticated yet.
            "authToken": SESSION_TOKEN, "clientToken": "ct_1_pending",
            "challenge": {"challengeType": "sms"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    // Production only texts a code when asked: the client triggers SMS delivery first.
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"resendCode\":true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "clientToken": "ct_1_pending",
            "challenge": {"challengeType": "sms"}, "isAuthenticated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .and(body_string_contains("\"credentialsType\":\"sms\""))
        .and(body_string_contains("\"code\":\"654321\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": SESSION_TOKEN, "clientToken": "ct_1_pending", "isAuthenticated": true,
            "info": {"accountProfile": {"accountId": "acct_sms", "clusterNum": "000"}}
        })))
        .expect(1)
        .mount(&server)
        .await;

    let live = LiveClient::new(LiveEndpoints::server(&uri), None).unwrap();
    let mut seen_challenges = Vec::new();
    let session = live
        .sign_in("mfa@example.test", "box", |c| {
            seen_challenges.push(c.to_string());
            Ok(match c {
                "password" => "secret".into(),
                "sms" => "654321".into(),
                other => panic!("unexpected challenge {other}"),
            })
        })
        .await
        .unwrap();
    assert!(session.is_authenticated);
    assert_eq!(seen_challenges, vec!["password", "sms"]);
}

/// Matches a request that does not carry the header.
struct NoHeader(&'static str);
impl Match for NoHeader {
    fn matches(&self, request: &Request) -> bool {
        !request.headers.contains_key(self.0)
    }
}
