// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `POST /api/frames/save` needs the write token: locked by default, Bearer to open.

use super::*;
use axum::http::HeaderValue;

fn bearer(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {token}")).unwrap());
    headers
}

#[test]
fn an_unset_token_is_a_lock_not_an_open_door() {
    assert!(write_refusal(&HeaderMap::new(), None).is_some());
    assert!(write_refusal(&bearer("anything"), None).is_some());
    // Empty is unset: `APK_FRAMES_WRITE_TOKEN=` in a compose file must not open it.
    assert!(write_refusal(&bearer(""), Some("")).is_some());
}

#[test]
fn the_configured_token_opens_the_write_and_nothing_else_does() {
    assert_eq!(write_refusal(&bearer("s3cret-token"), Some("s3cret-token")), None);
    assert!(write_refusal(&HeaderMap::new(), Some("s3cret-token")).is_some());
    assert!(write_refusal(&bearer("s3cret-tokem"), Some("s3cret-token")).is_some());
    assert!(write_refusal(&bearer("s3cret"), Some("s3cret-token")).is_some());
    assert!(write_refusal(&bearer("s3cret-token-and-more"), Some("s3cret-token")).is_some());
}

#[test]
fn basic_credentials_are_not_mistaken_for_the_token() {
    // The gateway's own Basic credential travels on the same header; it is not
    // this server's token and must not be read as one.
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic YXBrOnMzY3JldC10b2tlbg=="));
    assert!(write_refusal(&headers, Some("s3cret-token")).is_some());
}
