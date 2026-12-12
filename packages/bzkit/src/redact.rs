//! The one place that decides what may appear in an error, a trace or a log.
//!
//! Two kinds of secret reach text a person might paste into a bug report:
//!
//! * **URLs.** A signed download URL carries its authorization in the query
//!   (`?Authorization=...`), and a URL may carry `user:password@`. [`url`] keeps scheme, host,
//!   port and path; [`text`] does the same for every URL inside a longer string (reqwest's own
//!   error text and its cause chain name the request URL).
//! * **Reply bodies and headers.** A body can carry `authToken`, `bz_auth_token`, a cookie, a
//!   password. [`body`] blanks the value of every sensitive field, strips URLs and replaces
//!   any long token-like run, then truncates.
//!
//! Every error path that formats a URL, a reply body or a transport error goes through here.
//! Redaction runs before truncation, so a cut can never leave the front half of a secret.

/// What replaces a secret.
pub const MASK: &str = "<redacted>";

/// Longest input examined for [`body`]; the rest is dropped before anything is formatted.
const MAX_BODY_INPUT: usize = 16 * 1024;

/// `u` without userinfo, query or fragment: `scheme://host[:port]/path`.
/// Text that is not an absolute URL is returned with its query and fragment cut off.
#[must_use]
pub fn url(u: &str) -> String {
    let cut = u.find(['?', '#']).unwrap_or(u.len());
    let head = &u[..cut];
    let Some((scheme, rest)) = head.split_once("://") else {
        return head.to_string();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    // userinfo is everything up to the last '@' of the authority
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    format!("{scheme}://{host}{path}")
}

fn is_url_end(c: char) -> bool {
    c.is_whitespace() || matches!(c, ')' | '"' | '\'' | '<' | '>' | '`' | '\\')
}

/// `s` with every URL inside it passed through [`url`].
#[must_use]
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        // the scheme is the run of scheme characters just before "://"
        let before = &rest[..i];
        let scheme_len = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .map(char::len_utf8)
            .sum::<usize>();
        let start = i - scheme_len;
        let after = &rest[i + 3..];
        let len = after.find(is_url_end).unwrap_or(after.len());
        out.push_str(&rest[..start]);
        let whole = &rest[start..i + 3 + len];
        if scheme_len == 0 {
            out.push_str(whole);
        } else {
            out.push_str(&url(whole));
        }
        rest = &rest[i + 3 + len..];
    }
    out.push_str(rest);
    out
}

/// Whether a field name (a JSON key, an XML attribute, a header, a form field) holds a secret.
#[must_use]
pub fn is_secret_key(key: &str) -> bool {
    let k: String = key
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if k.is_empty() {
        return false;
    }
    const EXACT: &[&str] = &[
        "tok", "sig", "auth", "key", "pass", "pwd", "pw", "otp", "code",
    ];
    const PART: &[&str] = &[
        "token",
        "password",
        "passwd",
        "passphrase",
        "secret",
        "authorization",
        "cookie",
        "sessionid",
        "signature",
        "credential",
        "privatekey",
        "apikey",
        "twofactor",
        "2fa",
        "cvt",
        "bearer",
    ];
    EXACT.contains(&k.as_str()) || PART.iter().any(|p| k.contains(p))
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

/// Blank the value of every sensitive `key=value`, `key: value`, `"key":"value"` or
/// `key="value"` pair. A value that is a scheme (`Bearer`, `Basic`) also takes the word after it.
fn mask_fields(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if !is_key_char(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let ks = i;
        while i < chars.len() && is_key_char(chars[i]) {
            i += 1;
        }
        let key: String = chars[ks..i].iter().collect();
        out.push_str(&key);
        if !is_secret_key(&key) {
            continue;
        }
        // optional closing quote of the key, spaces, then '=' or ':'
        let mut j = i;
        if j < chars.len() && matches!(chars[j], '"' | '\'') {
            j += 1;
        }
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        if j >= chars.len() || !matches!(chars[j], '=' | ':') {
            continue;
        }
        j += 1;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        // copy the separator exactly as it was
        out.extend(&chars[i..j]);
        let value_end = value_end(&chars, j);
        out.push_str(MASK);
        i = value_end;
        // a scheme word takes the credential after it
        let word: String = chars[j..value_end]
            .iter()
            .filter(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_lowercase();
        if matches!(word.as_str(), "bearer" | "basic" | "token")
            && i < chars.len()
            && chars[i] == ' '
        {
            let next = value_end_unquoted(&chars, i + 1);
            if next > i + 1 {
                i = next;
            }
        }
    }
    out
}

fn value_end_unquoted(chars: &[char], from: usize) -> usize {
    let mut k = from;
    while k < chars.len()
        && !chars[k].is_whitespace()
        && !matches!(chars[k], ',' | '&' | ';' | '}' | ']' | '<' | '"' | '\'')
    {
        k += 1;
    }
    k
}

/// Index just past the value that starts at `from`.
fn value_end(chars: &[char], from: usize) -> usize {
    match chars.get(from) {
        Some(&q) if matches!(q, '"' | '\'') => {
            let mut k = from + 1;
            while k < chars.len() && chars[k] != q {
                if chars[k] == '\\' {
                    k += 1;
                }
                k += 1;
            }
            // include the closing quote when there is one
            (k + 1).min(chars.len())
        }
        _ => value_end_unquoted(chars, from),
    }
}

/// Every run of 24 or more token-like characters (a token, a key, a hash) replaced.
fn mask_long_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.chars().count() >= 24 {
            out.push_str(MASK);
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/' | '=') {
            run.push(ch);
        } else {
            flush(&mut run, &mut out);
            out.push(ch);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// A line of our own diagnostics: URLs stripped and sensitive fields blanked, but no
/// long-run masking (a host or a file name may legitimately be long).
#[must_use]
pub fn line(s: &str) -> String {
    mask_fields(&text(s))
}

/// A reply body, header block or form for an error or a log: URLs stripped, sensitive fields
/// and long token-like runs replaced, newlines folded to spaces, at most `max` characters.
#[must_use]
pub fn body_str(s: &str, max: usize) -> String {
    let input: String = s.chars().take(MAX_BODY_INPUT).collect();
    let masked = mask_long_runs(&mask_fields(&text(&input)));
    masked
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .take(max)
        .collect()
}

/// [`body_str`] for bytes (lossy UTF-8).
#[must_use]
pub fn body(data: &[u8], max: usize) -> String {
    body_str(
        &String::from_utf8_lossy(&data[..data.len().min(MAX_BODY_INPUT * 4)]),
        max,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "SYNTH-SECRET-MARKER";

    #[test]
    fn url_drops_userinfo_query_and_fragment() {
        assert_eq!(
            url(&format!(
                "https://u:{M}@h.example.com:8443/a/b?Authorization={M}#f"
            )),
            "https://h.example.com:8443/a/b"
        );
        assert_eq!(url("https://h/x"), "https://h/x");
        assert_eq!(url("https://h?sig=1"), "https://h");
        assert_eq!(url(&format!("/relative?x={M}")), "/relative");
    }

    #[test]
    fn text_cleans_every_url_inside() {
        let t = text(&format!(
            "error sending request for url (https://a.example/p?sig={M}): dns error; also http://x:{M}@b.example/q?z={M} done"
        ));
        assert!(!t.contains(M), "{t}");
        assert!(t.contains("https://a.example/p)") && t.contains("http://b.example/q done"));
        assert_eq!(text("no urls ://here"), "no urls ://here");
    }

    #[test]
    fn fields_in_json_xml_headers_and_forms_are_blanked() {
        for raw in [
            format!(r#"{{"authToken":"{M}","accountId":"42"}}"#),
            format!(r#"<response result="true" bz_auth_token="{M}" reason="ok"/>"#),
            format!("Authorization: {M}"),
            format!("Authorization: Bearer {M}"),
            format!("Cookie: JSESSIONID={M}; path=/"),
            format!("clientToken={M}&x=1"),
            format!(r#"{{"password": "{M}"}}"#),
            format!(r#"{{"twoFactorCode":"{M}"}}"#),
        ] {
            let b = body_str(&raw, 400);
            assert!(!b.contains(M), "{raw} -> {b}");
            assert!(b.contains(MASK), "{b}");
        }
        let b = body_str(r#"<response result="false" reason="interrupted"/>"#, 400);
        assert!(b.contains(r#"reason="interrupted""#), "{b}");
        assert!(body_str(r#"{"accountId":"42"}"#, 400).contains("42"));
    }

    #[test]
    fn truncation_cannot_expose_the_front_of_a_secret() {
        let raw = format!(r#"{{"authToken":"{M}"}}"#);
        for max in 1..raw.len() {
            assert!(!body_str(&raw, max).contains("SYNTH"), "max {max}");
        }
        // an unterminated value is blanked to the end
        assert!(!body_str(&format!(r#"{{"authToken":"{M}"#), 400).contains("SYNTH"));
    }

    #[test]
    fn long_unlabelled_tokens_are_blanked() {
        let b = body_str("see abcdefghijklmnopqrstuvwxyz0123456789 now", 400);
        assert!(!b.contains("abcdefgh") && b.contains(MASK));
    }
}
