//! Run with `cargo run --example demo`.
//!
//! Wraps a tiny `tower::service_fn` "API" with `SunsetLayer` and prints the headers a
//! client would see, then reads them back with `Notice`.

use std::convert::Infallible;
use std::time::{Duration, SystemTime};

use apisunset::{Notice, Policy, Rule, SunsetLayer, unix};
use http::{Request, Response};
use tower::{Layer, ServiceExt, service_fn};

#[tokio::main]
async fn main() {
    let v1 = Policy::new()
        .deprecated_at(unix(1_767_225_600)) // 2026-01-01
        .sunset_at(unix(1_798_761_600)) // 2027-01-01
        .deprecation_link("https://api.example.com/docs/migrate-to-v2");

    let legacy = Policy::new()
        .deprecated_at(unix(1_704_067_200))
        .sunset_at(SystemTime::now() - Duration::from_secs(60))
        .sunset_link("https://api.example.com/docs/legacy-removed");

    let layer = SunsetLayer::new()
        .rule(Rule::prefix("/v1", v1))
        .rule(Rule::exact("/legacy/report", legacy))
        .enforce_sunset(true);

    let app = layer.layer(service_fn(|_req: Request<()>| async {
        Ok::<_, Infallible>(Response::new(String::from("hello")))
    }));

    for path in ["/v1/users", "/v2/users", "/legacy/report"] {
        let req = Request::get(path).body(()).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        println!("GET {path} -> {}", res.status());
        for (k, v) in res.headers() {
            println!("  {k}: {}", v.to_str().unwrap());
        }
        let notice = Notice::from_headers(res.headers());
        if !notice.is_empty() {
            let left = notice
                .time_until_sunset(SystemTime::now())
                .unwrap_or_default();
            println!(
                "  -> client view: deprecated={} sunset in {} days",
                notice.is_deprecated(SystemTime::now()),
                left.as_secs() / 86_400
            );
        }
    }
}
