use apisunset::date::{format_http_date, format_sf_date, parse_http_date, parse_sf_date};
use apisunset::{to_unix, unix};

#[test]
fn rfc9110_example_all_three_formats() {
    let expect = unix(784_111_777);
    assert_eq!(
        parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap(),
        expect
    );
    assert_eq!(
        parse_http_date("Sunday, 06-Nov-94 08:49:37 GMT").unwrap(),
        expect
    );
    assert_eq!(parse_http_date("Sun Nov  6 08:49:37 1994").unwrap(), expect);
}

#[test]
fn rfc8594_example() {
    let t = parse_http_date("Sat, 31 Dec 2018 23:59:59 GMT").unwrap();
    assert_eq!(to_unix(t), 1_546_300_799);
    assert_eq!(format_http_date(t), "Mon, 31 Dec 2018 23:59:59 GMT");
}

#[test]
fn rfc9745_example() {
    let t = parse_sf_date("@1688169599").unwrap();
    assert_eq!(format_http_date(t), "Fri, 30 Jun 2023 23:59:59 GMT");
    assert_eq!(format_sf_date(t), "@1688169599");
}

#[test]
fn formats_epoch_and_leap_day() {
    assert_eq!(format_http_date(unix(0)), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(
        format_http_date(unix(951_782_400)),
        "Tue, 29 Feb 2000 00:00:00 GMT"
    );
    assert_eq!(format_http_date(unix(-1)), "Wed, 31 Dec 1969 23:59:59 GMT");
}

#[test]
fn http_date_roundtrip() {
    for secs in (-2_000_000_000i64..4_000_000_000).step_by(7_777_777) {
        let s = format_http_date(unix(secs));
        assert_eq!(to_unix(parse_http_date(&s).unwrap()), secs, "{s}");
    }
}

#[test]
fn sf_date_variants() {
    assert_eq!(to_unix(parse_sf_date("@0").unwrap()), 0);
    assert_eq!(to_unix(parse_sf_date("@-86400").unwrap()), -86_400);
    assert_eq!(to_unix(parse_sf_date(" @12;foo=bar ").unwrap()), 12);
    assert_eq!(format_sf_date(unix(-5)), "@-5");
}

#[test]
fn sf_date_rejects_invalid() {
    for bad in [
        "",
        "@",
        "1688169599",
        "@abc",
        "@1.5",
        "@+1",
        "@-",
        "@1234567890123456",
        "true",
        "?1",
    ] {
        assert!(parse_sf_date(bad).is_err(), "{bad:?} should fail");
    }
}

#[test]
fn http_date_rejects_invalid() {
    for bad in [
        "",
        "yesterday",
        "Sun, 06 Nov 1994 08:49:37 UTC",
        "Sun, 6 Nov 1994 08:49:37 GMT",
        "Sun, 31 Feb 1994 08:49:37 GMT",
        "Sun, 06 Foo 1994 08:49:37 GMT",
        "Xyz, 06 Nov 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 24:00:00 GMT",
        "Sun, 06 Nov 1994 08:49 GMT",
        "Sun, 29 Feb 2023 00:00:00 GMT",
        "Sun Nov 123 08:49:37 1994",
    ] {
        assert!(parse_http_date(bad).is_err(), "{bad:?} should fail");
    }
}

#[test]
fn rfc850_two_digit_year_pivot() {
    let t = parse_http_date("Monday, 01-Jan-01 00:00:00 GMT").unwrap();
    assert_eq!(format_http_date(t), "Mon, 01 Jan 2001 00:00:00 GMT");
    let t = parse_http_date("Thursday, 01-Jan-70 00:00:00 GMT").unwrap();
    assert_eq!(to_unix(t), 0);
}

#[test]
fn error_is_displayable() {
    let e = parse_sf_date("nope").unwrap_err();
    assert!(e.to_string().starts_with("invalid date"));
}

#[test]
fn huge_sf_date_is_an_error_or_value_never_a_panic() {
    // 999,999,999,999,999 s is ~31.7 million years: unrepresentable on Windows,
    // representable on Unix. Either way parsing untrusted input must not panic.
    let r = parse_sf_date("@999999999999999");
    if let Ok(t) = r {
        assert_eq!(to_unix(t), 999_999_999_999_999);
    }
    let _ = parse_sf_date("@-999999999999999");
    assert!(apisunset::try_from_unix(i64::MIN).is_none() || cfg!(not(windows)));
}
