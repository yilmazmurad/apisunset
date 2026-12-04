**English** | [Türkçe](README.tr.md)

# apisunset

[![CI](https://github.com/yilmazmurad/apisunset/actions/workflows/ci.yml/badge.svg)](https://github.com/yilmazmurad/apisunset/actions/workflows/ci.yml)
![MSRV](https://img.shields.io/badge/MSRV-1.85-blue)
![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green)

Announce API deprecation the standard way from Rust: **`Deprecation` (RFC 9745)**,
**`Sunset` (RFC 8594)** and their `Link` relations, as a dependency-light builder,
a client-side parser and a **Tower layer** that drops into Axum, Hyper or Tonic.

RFC 9745 was published in March 2025 and standardises the `Deprecation` header as a
Structured Field Date (`@1688169599`), while `Sunset` keeps using an HTTP-date. Until now the
Rust ecosystem only had a Rocket-specific macro; `apisunset` is framework-agnostic.

## Features

- `Policy` builder → `Deprecation`, `Sunset` and `Link: <…>; rel="deprecation"|"sunset"` headers
- `Policy::validate()` catches spec mistakes (sunset before deprecation, unencodable links)
- `Notice::from_headers()` for **clients/SDKs**: detect deprecations in responses, compute time until sunset
- `SunsetLayer` (Tower middleware):
  - path rules: `exact`, segment-aware `prefix` (`/v1` matches `/v1/x` but not `/v10`), `any`, optional method filter
  - first matching rule wins; headers already set by the handler are never overwritten
  - optional `enforce_sunset(true)`: answer `410 Gone` after the sunset date without calling the handler
  - injectable clock for deterministic tests
- Own date code: IMF-fixdate, RFC 850 and asctime parsing, sf-date — **no chrono/time dependency**
- Runtime deps: `http` (+ `tower-service`, `tower-layer`, `pin-project-lite` with the default `tower` feature); `#![forbid(unsafe_code)]`

## Installation

Not published on crates.io — add it as a git dependency:

```sh
cargo add --git https://github.com/yilmazmurad/apisunset
# without the Tower layer:
cargo add --git https://github.com/yilmazmurad/apisunset --no-default-features
```

## Usage

### Server: Tower / Axum

```rust
use apisunset::{Policy, Rule, SunsetLayer, unix};
use http::Method;

let v1 = Policy::new()
    .deprecated_at(unix(1_767_225_600)) // 2026-01-01T00:00:00Z
    .sunset_at(unix(1_798_761_600))     // 2027-01-01T00:00:00Z
    .deprecation_link("https://api.example.com/docs/migrate-to-v2");
v1.validate().expect("valid policy");

let layer = SunsetLayer::new()
    .rule(Rule::prefix("/v1", v1))
    .rule(
        Rule::exact("/reports/legacy", Policy::new().sunset_at(unix(1_735_689_600)))
            .method(Method::GET),
    )
    .enforce_sunset(true); // 410 Gone once a sunset date has passed

// axum:  Router::new().route(...).layer(layer)
// tower: ServiceBuilder::new().layer(layer).service(svc)
```

Responses under `/v1` then carry:

```text
deprecation: @1767225600
sunset: Fri, 01 Jan 2027 00:00:00 GMT
link: <https://api.example.com/docs/migrate-to-v2>; rel="deprecation"; type="text/html"
```

### Without middleware

```rust
use apisunset::{Policy, unix};

let mut headers = http::HeaderMap::new();
Policy::new().sunset_at(unix(1_798_761_600)).apply(&mut headers);
assert_eq!(headers["sunset"], "Fri, 01 Jan 2027 00:00:00 GMT");
```

### Client: detect deprecations

```rust
use apisunset::{Notice, unix};

let mut headers = http::HeaderMap::new();
headers.insert("deprecation", "@1767225600".parse().unwrap());
headers.insert("sunset", "Fri, 01 Jan 2027 00:00:00 GMT".parse().unwrap());

let notice = Notice::from_headers(&headers);
let now = unix(1_796_083_200); // 2026-12-01
if notice.is_deprecated(now) {
    let days = notice.time_until_sunset(now).unwrap().as_secs() / 86_400;
    assert_eq!(days, 31);
    // log::warn!("endpoint is deprecated, {days} days until sunset");
}
```

A runnable demo: `cargo run --example demo`.

## Testing

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
cargo +1.85 test   # MSRV
```

CI (GitHub Actions) runs fmt, clippy, tests on stable (Linux/macOS/Windows), the feature
matrix and the MSRV build.

## References

- [RFC 9745 – The Deprecation HTTP Response Header Field](https://www.rfc-editor.org/rfc/rfc9745)
- [RFC 8594 – The Sunset HTTP Header Field](https://www.rfc-editor.org/rfc/rfc8594)
- [RFC 9651 – Structured Field Values (Date)](https://www.rfc-editor.org/rfc/rfc9651#section-3.3.7)
- [RFC 9110 §5.6.7 – HTTP-date](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
