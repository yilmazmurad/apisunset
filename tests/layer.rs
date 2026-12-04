#![cfg(feature = "tower")]

use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use apisunset::{Policy, Rule, SunsetLayer, unix};
use http::header::LINK;
use http::{Method, Request, Response, StatusCode};
use tower::{Layer, Service, ServiceExt, service_fn};

fn v1() -> Policy {
    Policy::new()
        .deprecated_at(unix(1_000))
        .sunset_at(unix(2_000))
        .deprecation_link("https://example.com/v2")
}

async fn call<S>(svc: &S, method: Method, path: &str) -> Response<String>
where
    S: Service<Request<()>, Response = Response<String>, Error = Infallible> + Clone,
{
    let req = Request::builder()
        .method(method)
        .uri(path)
        .body(())
        .unwrap();
    svc.clone().oneshot(req).await.unwrap()
}

fn ok_service()
-> impl Service<Request<()>, Response = Response<String>, Error = Infallible, Future = impl Send> + Clone
{
    service_fn(|_req: Request<()>| async { Ok::<_, Infallible>(Response::new("ok".to_string())) })
}

#[tokio::test]
async fn prefix_rule_adds_headers_on_segment_boundaries() {
    let svc = SunsetLayer::new()
        .rule(Rule::prefix("/v1", v1()))
        .layer(ok_service());

    for p in ["/v1", "/v1/users", "/v1/users/7?x=1"] {
        let res = call(&svc, Method::GET, p).await;
        assert_eq!(res.headers()["deprecation"], "@1000", "{p}");
        assert_eq!(res.headers()["sunset"], "Thu, 01 Jan 1970 00:33:20 GMT");
        assert!(res.headers().contains_key(LINK));
    }
    for p in ["/v10", "/v2/users", "/"] {
        let res = call(&svc, Method::GET, p).await;
        assert!(!res.headers().contains_key("deprecation"), "{p}");
    }
}

#[tokio::test]
async fn trailing_slash_prefix_and_exact_rules() {
    let svc = SunsetLayer::new()
        .rule(Rule::exact("/old", Policy::new().sunset_at(unix(5))))
        .rule(Rule::prefix("/api/", Policy::new().deprecated_at(unix(7))))
        .layer(ok_service());
    assert!(
        call(&svc, Method::GET, "/old")
            .await
            .headers()
            .contains_key("sunset")
    );
    assert!(
        !call(&svc, Method::GET, "/old/x")
            .await
            .headers()
            .contains_key("sunset")
    );
    assert_eq!(
        call(&svc, Method::GET, "/api/x").await.headers()["deprecation"],
        "@7"
    );
    assert!(
        !call(&svc, Method::GET, "/api")
            .await
            .headers()
            .contains_key("deprecation")
    );
}

#[tokio::test]
async fn method_filter_and_first_match_wins() {
    let svc = SunsetLayer::new()
        .rule(Rule::prefix("/items", Policy::new().deprecated_at(unix(1))).method(Method::DELETE))
        .rule(Rule::any(Policy::new().deprecated_at(unix(2))))
        .layer(ok_service());
    assert_eq!(
        call(&svc, Method::DELETE, "/items/1").await.headers()["deprecation"],
        "@1"
    );
    assert_eq!(
        call(&svc, Method::GET, "/items/1").await.headers()["deprecation"],
        "@2"
    );
}

#[tokio::test]
async fn handler_set_headers_win() {
    let inner = service_fn(|_req: Request<()>| async {
        let mut r = Response::new(String::new());
        r.headers_mut()
            .insert("deprecation", "@42".parse().unwrap());
        Ok::<_, Infallible>(r)
    });
    let svc = SunsetLayer::for_all(v1()).layer(inner);
    let res = call(&svc, Method::GET, "/").await;
    assert_eq!(res.headers()["deprecation"], "@42");
    assert!(res.headers().contains_key("sunset"));
}

#[tokio::test]
async fn enforce_sunset_short_circuits_with_410() {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let inner = service_fn(move |_req: Request<()>| {
        h.fetch_add(1, Ordering::SeqCst);
        async { Ok::<_, Infallible>(Response::new("live".to_string())) }
    });

    let before = SunsetLayer::for_all(v1())
        .enforce_sunset(true)
        .clock(|| unix(1_999))
        .layer(inner.clone());
    let res = call(&before, Method::GET, "/").await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.into_body(), "live");

    let after = SunsetLayer::for_all(v1())
        .enforce_sunset(true)
        .clock(|| unix(2_000))
        .layer(inner);
    let res = call(&after, Method::GET, "/").await;
    assert_eq!(res.status(), StatusCode::GONE);
    assert!(res.headers().contains_key("sunset"));
    assert!(res.headers().contains_key(LINK));
    assert!(!res.headers().contains_key("deprecation"));
    assert_eq!(res.into_body(), "");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "inner not called after sunset"
    );
}

#[tokio::test]
async fn without_enforcement_past_sunset_still_serves() {
    let svc = SunsetLayer::for_all(v1())
        .clock(|| unix(10_000))
        .layer(ok_service());
    let res = call(&svc, Method::GET, "/").await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().contains_key("sunset"));
}

#[tokio::test]
async fn layer_is_cloneable_and_extendable() {
    let base = SunsetLayer::new().rule(Rule::exact("/a", v1()));
    let extended = base.clone().rule(Rule::exact("/b", v1()));
    let a = base.layer(ok_service());
    let b = extended.layer(ok_service());
    assert!(
        !call(&a, Method::GET, "/b")
            .await
            .headers()
            .contains_key("sunset")
    );
    assert!(
        call(&b, Method::GET, "/b")
            .await
            .headers()
            .contains_key("sunset")
    );
    assert!(format!("{extended:?}").contains("SunsetLayer"));
}

#[tokio::test]
async fn empty_layer_is_noop() {
    let svc = SunsetLayer::default().layer(ok_service());
    let res = call(&svc, Method::GET, "/anything").await;
    assert!(res.headers().is_empty());
}
