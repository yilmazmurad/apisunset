use std::time::Duration;

use apisunset::{Notice, unix};
use http::HeaderMap;

fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.append(*k, v.parse().unwrap());
    }
    h
}

#[test]
fn empty_when_no_headers() {
    let n = Notice::from_headers(&HeaderMap::new());
    assert!(n.is_empty());
    assert!(!n.is_deprecated(unix(0)));
    assert_eq!(n.time_until_sunset(unix(0)), None);
}

#[test]
fn malformed_values_are_ignored() {
    let n = Notice::from_headers(&headers(&[
        ("deprecation", "true"),
        ("sunset", "next tuesday"),
        ("link", "not a link"),
    ]));
    assert!(n.is_empty());
}

#[test]
fn rels_are_case_insensitive_and_multi_valued() {
    let n = Notice::from_headers(&headers(&[
        ("link", r#"<https://a>; rel="Deprecation Sunset""#),
        ("link", "<https://b>; rel=sunset, <https://c>; rel=next"),
    ]));
    assert_eq!(n.deprecation_links, ["https://a"]);
    assert_eq!(n.sunset_links, ["https://a", "https://b"]);
}

#[test]
fn accepts_obsolete_sunset_formats() {
    let n = Notice::from_headers(&headers(&[("sunset", "Sun Nov  6 08:49:37 1994")]));
    assert_eq!(n.sunset, Some(unix(784_111_777)));
}

#[test]
fn time_until_sunset_saturates() {
    let n = Notice::from_headers(&headers(&[("sunset", "Thu, 01 Jan 1970 00:01:40 GMT")]));
    assert_eq!(n.time_until_sunset(unix(40)), Some(Duration::from_secs(60)));
    assert_eq!(n.time_until_sunset(unix(1_000)), Some(Duration::ZERO));
    assert!(n.is_sunset(unix(100)));
    assert!(!n.is_sunset(unix(99)));
}
