//! Secrets hygiene: a synthetic marker placed in URLs (userinfo and query), request headers
//! and reply bodies must never reach an error, a trace line or a Debug print.
//! (docs/approach/backblaze-security-review.md, "Restore diagnostics may disclose access URLs".)
#![cfg(feature = "net")]

use bzkit::live_client::{HostSession, LiveClient, LiveEndpoints, UploadTarget};
use std::collections::HashMap;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

const MARKER: &str = "SYNTH-SECRET-MARKER";

fn closed_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains(MARKER), "{what} leaked the marker: {text}");
    assert!(
        !text.contains("SYNTH"),
        "{what} leaked part of the marker: {text}"
    );
}

fn host_session() -> HostSession {
    let mut attributes = HashMap::new();
    attributes.insert("bz_auth_token".to_string(), MARKER.to_string());
    attributes.insert(
        "bz_upload_url".to_string(),
        format!("https://u:{MARKER}@pod.example/x?sig={MARKER}"),
    );
    HostSession {
        bz_auth_token: MARKER.into(),
        bz_upload_url: format!("https://pod.example/x?sig={MARKER}"),
        bz_cvt: MARKER.into(),
        license_status: "ok".into(),
        attributes,
        raw: String::new(),
    }
}

#[tokio::test]
async fn transport_errors_never_carry_url_secrets() {
    let port = closed_port();
    // Refused connection and a name that does not resolve, with the marker in userinfo and query.
    for base in [
        format!("http://user:{MARKER}@127.0.0.1:{port}/?sig={MARKER}"),
        format!("http://user:{MARKER}@no-such-host.invalid/?sig={MARKER}"),
    ] {
        let client = LiveClient::new(LiveEndpoints::server(&base), None).unwrap();
        let e = client
            .create_session("a@example.com", "dev", "cli")
            .await
            .unwrap_err()
            .to_string();
        assert_clean("create_session transport error", &e);
        assert!(e.contains("failed"), "{e}");

        // A signed download URL (restore hunk): the authorization is in the query.
        let hunk = format!(
            "{}hunk/1?Authorization={MARKER}&x={MARKER}",
            base.split('?').next().unwrap()
        );
        let e = client
            .fetch_candidates(&hunk)
            .await
            .unwrap_err()
            .to_string();
        assert_clean("fetch_candidates transport error", &e);
        // The cause is still named (DNS, refusal), only the URL secrets are gone.
        assert!(
            e.to_lowercase().contains("dns")
                || e.to_lowercase().contains("refused")
                || e.contains("onnect"),
            "{e}"
        );
    }
}

#[tokio::test]
async fn reply_bodies_never_carry_tokens_into_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string(format!(
            r#"{{"authToken":"{MARKER}","bz_auth_token":"{MARKER}","clientToken":"{MARKER}","reason":"boom"}}"#
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403).set_body_string(format!(
            "denied for https://dl.example/f?Authorization={MARKER} Authorization: {MARKER}"
        )))
        .mount(&server)
        .await;
    let client = LiveClient::new(LiveEndpoints::server(&server.uri()), None).unwrap();

    let e = client
        .create_session("a@example.com", "dev", "cli")
        .await
        .unwrap_err()
        .to_string();
    assert_clean("create_session HTTP error", &e);
    assert!(e.contains("HTTP 500") && e.contains("boom"), "{e}");

    let hunk = format!("{}/hunk?Authorization={MARKER}", server.uri());
    let e = client
        .fetch_candidates(&hunk)
        .await
        .unwrap_err()
        .to_string();
    assert_clean("fetch_candidates HTTP error", &e);
    assert!(e.contains("403"), "{e}");
}

#[tokio::test]
async fn pod_errors_and_traces_never_carry_secrets() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(
            r#"<response result="false" reason="interrupted" bz_auth_token="{MARKER}" tok="{MARKER}"/>"#
        )))
        .mount(&server)
        .await;
    let client = LiveClient::new(LiveEndpoints::server(&server.uri()), None).unwrap();
    let port = closed_port();
    let targets = [
        // refused, with userinfo and a query naming the marker
        UploadTarget {
            cvt: MARKER.into(),
            url: format!("http://u:{MARKER}@127.0.0.1:{port}/pod?sig={MARKER}"),
        },
        // reachable, but refuses with a body full of tokens
        UploadTarget {
            cvt: MARKER.into(),
            url: format!("{}/pod?sig={MARKER}", server.uri()),
        },
    ];
    let hs = host_session();
    let e = client
        .upload_to_vault(&hs, &targets, |_| Ok(("fguid".into(), vec![0u8; 16])))
        .await
        .unwrap_err()
        .to_string();
    assert_clean("upload_to_vault error", &e);
    assert!(e.contains("interrupted"), "{e}");
}

#[test]
fn debug_prints_never_carry_secrets() {
    let hs = host_session();
    assert_clean("HostSession debug", &format!("{hs:?} {hs:#?}"));
    let t = UploadTarget {
        cvt: MARKER.into(),
        url: format!("https://u:{MARKER}@pod.example/x?sig={MARKER}"),
    };
    assert_clean("UploadTarget debug", &format!("{t:?}"));
    assert!(format!("{t:?}").contains("pod.example"));
}
