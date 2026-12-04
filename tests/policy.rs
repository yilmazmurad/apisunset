use apisunset::{Link, Notice, Policy, PolicyError, Rel, unix};
use http::HeaderMap;
use http::header::LINK;

fn full() -> Policy {
    Policy::new()
        .deprecated_at(unix(1_688_169_599))
        .sunset_at(unix(1_704_067_199))
        .deprecation_link("https://example.com/dep")
        .sunset_link("https://example.com/sunset")
}

#[test]
fn produces_all_headers() {
    let h = full().header_map();
    assert_eq!(h["deprecation"], "@1688169599");
    assert_eq!(h["sunset"], "Sun, 31 Dec 2023 23:59:59 GMT");
    let links: Vec<_> = h.get_all(LINK).iter().collect();
    assert_eq!(links.len(), 2);
    assert_eq!(
        links[0],
        r#"<https://example.com/dep>; rel="deprecation"; type="text/html""#
    );
    assert_eq!(links[1], r#"<https://example.com/sunset>; rel="sunset""#);
}

#[test]
fn validate_rules() {
    assert_eq!(Policy::new().validate(), Err(PolicyError::Empty));
    assert!(full().validate().is_ok());
    let bad = Policy::new().deprecated_at(unix(10)).sunset_at(unix(5));
    assert_eq!(bad.validate(), Err(PolicyError::SunsetBeforeDeprecation));
    let bad = Policy::new().sunset_link("https://x/<y>");
    assert!(matches!(bad.validate(), Err(PolicyError::InvalidLink(_))));
    let bad = Policy::new().link(Link::new(Rel::Sunset, "https://x").media_type("text\"html"));
    assert!(bad.validate().is_err());
    assert!(!PolicyError::Empty.to_string().is_empty());
}

#[test]
fn invalid_links_are_skipped_not_panicking() {
    let p = Policy::new().sunset_at(unix(0)).sunset_link("has space");
    let h = p.header_map();
    assert!(h.get(LINK).is_none());
    assert!(h.contains_key("sunset"));
}

#[test]
fn apply_keeps_handler_values_and_dedups_links() {
    let mut h = HeaderMap::new();
    h.insert("deprecation", "@1".parse().unwrap());
    h.insert(
        LINK,
        r#"<https://example.com/dep>; rel="deprecation"; type="text/html""#
            .parse()
            .unwrap(),
    );
    h.append(LINK, "<https://other>; rel=\"next\"".parse().unwrap());
    full().apply(&mut h);
    assert_eq!(h["deprecation"], "@1");
    assert_eq!(h.get_all(LINK).iter().count(), 3);
    full().apply(&mut h);
    assert_eq!(h.get_all(LINK).iter().count(), 3, "idempotent");
}

#[test]
fn lifecycle_predicates() {
    let p = full();
    assert!(!p.is_deprecated(unix(1_688_169_598)));
    assert!(p.is_deprecated(unix(1_688_169_599)));
    assert!(!p.is_sunset(unix(1_704_067_198)));
    assert!(p.is_sunset(unix(1_704_067_199)));
    assert!(!Policy::new().is_sunset(unix(4_000_000_000)));
    assert_eq!(p.links().len(), 2);
    assert_eq!(p.deprecation(), Some(unix(1_688_169_599)));
    assert_eq!(p.sunset(), Some(unix(1_704_067_199)));
}

#[test]
fn policy_roundtrips_through_notice() {
    let p = full();
    let n = Notice::from_headers(&p.header_map());
    assert_eq!(n.deprecation, p.deprecation());
    assert_eq!(n.sunset, p.sunset());
    assert_eq!(n.deprecation_links, ["https://example.com/dep"]);
    assert_eq!(n.sunset_links, ["https://example.com/sunset"]);
}
