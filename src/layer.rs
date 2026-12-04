//! Tower middleware that stamps deprecation/sunset headers onto matching responses.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::SystemTime;

use http::header::{HeaderName, HeaderValue};
use http::{Method, Request, Response, StatusCode};
use pin_project_lite::pin_project;
use tower_service::Service;

use crate::policy::{Policy, SUNSET, apply_headers};

#[derive(Debug, Clone)]
enum Matcher {
    Any,
    Exact(String),
    Prefix(String),
}

impl Matcher {
    fn matches(&self, path: &str) -> bool {
        match self {
            Matcher::Any => true,
            Matcher::Exact(p) => path == p,
            Matcher::Prefix(p) => {
                path == p
                    || (path.starts_with(p.as_str())
                        && (p.ends_with('/') || path.as_bytes().get(p.len()) == Some(&b'/')))
            }
        }
    }
}

/// Which requests a [`Policy`] applies to.
#[derive(Debug, Clone)]
pub struct Rule {
    matcher: Matcher,
    methods: Vec<Method>,
    policy: Policy,
    fields: Vec<(HeaderName, HeaderValue)>,
}

impl Rule {
    fn new(matcher: Matcher, policy: Policy) -> Self {
        let fields = policy.headers();
        Self {
            matcher,
            methods: Vec::new(),
            policy,
            fields,
        }
    }

    /// Applies to every request.
    pub fn any(policy: Policy) -> Self {
        Self::new(Matcher::Any, policy)
    }

    /// Applies when the request path equals `path`.
    pub fn exact(path: impl Into<String>, policy: Policy) -> Self {
        Self::new(Matcher::Exact(path.into()), policy)
    }

    /// Applies to `prefix` and everything below it, on segment boundaries:
    /// `"/v1"` matches `/v1` and `/v1/users` but not `/v10`.
    pub fn prefix(prefix: impl Into<String>, policy: Policy) -> Self {
        Self::new(Matcher::Prefix(prefix.into()), policy)
    }

    /// Restrict to the given method (can be called repeatedly). Default: all methods.
    pub fn method(mut self, m: Method) -> Self {
        self.methods.push(m);
        self
    }

    /// The policy attached to this rule.
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    fn matches(&self, method: &Method, path: &str) -> bool {
        (self.methods.is_empty() || self.methods.contains(method)) && self.matcher.matches(path)
    }
}

type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

struct Config {
    rules: Vec<Arc<Rule>>,
    enforce: bool,
    clock: Clock,
}

/// Tower [`Layer`](https://docs.rs/tower/latest/tower/trait.Layer.html) adding
/// `Deprecation`, `Sunset` and `Link` headers to responses of matching routes.
///
/// Rules are checked in insertion order; the first match wins. With
/// [`enforce_sunset`](SunsetLayer::enforce_sunset) enabled, requests to a route whose
/// sunset date has passed are answered with `410 Gone` without calling the inner service.
#[derive(Clone)]
pub struct SunsetLayer {
    config: Arc<Config>,
}

impl Default for SunsetLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SunsetLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SunsetLayer")
            .field("rules", &self.config.rules)
            .field("enforce", &self.config.enforce)
            .finish_non_exhaustive()
    }
}

impl SunsetLayer {
    /// A layer with no rules (a no-op until rules are added).
    pub fn new() -> Self {
        Self {
            config: Arc::new(Config {
                rules: Vec::new(),
                enforce: false,
                clock: Arc::new(SystemTime::now),
            }),
        }
    }

    /// Shortcut: apply `policy` to every request.
    pub fn for_all(policy: Policy) -> Self {
        Self::new().rule(Rule::any(policy))
    }

    fn edit(mut self, f: impl FnOnce(&mut Config)) -> Self {
        match Arc::get_mut(&mut self.config) {
            Some(c) => f(c),
            None => {
                let mut c = Config {
                    rules: self.config.rules.clone(),
                    enforce: self.config.enforce,
                    clock: self.config.clock.clone(),
                };
                f(&mut c);
                self.config = Arc::new(c);
            }
        }
        self
    }

    /// Append a rule.
    pub fn rule(self, rule: Rule) -> Self {
        self.edit(|c| c.rules.push(Arc::new(rule)))
    }

    /// Answer `410 Gone` once a matching rule's sunset date has passed.
    pub fn enforce_sunset(self, enforce: bool) -> Self {
        self.edit(|c| c.enforce = enforce)
    }

    /// Replace the clock (defaults to [`SystemTime::now`]); handy for tests.
    pub fn clock(self, clock: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        self.edit(|c| c.clock = Arc::new(clock))
    }

    /// Wrap a service (same as `tower::Layer::layer`).
    pub fn wrap<S>(&self, inner: S) -> SunsetService<S> {
        SunsetService {
            inner,
            config: self.config.clone(),
        }
    }
}

impl<S> tower_layer::Layer<S> for SunsetLayer {
    type Service = SunsetService<S>;
    fn layer(&self, inner: S) -> Self::Service {
        self.wrap(inner)
    }
}

/// Middleware service produced by [`SunsetLayer`].
#[derive(Clone)]
pub struct SunsetService<S> {
    inner: S,
    config: Arc<Config>,
}

impl<S: fmt::Debug> fmt::Debug for SunsetService<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SunsetService")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for SunsetService<S>
where
    S: Service<Request<ReqBody>, Response = Response<ResBody>>,
    ResBody: Default,
{
    type Response = Response<ResBody>;
    type Error = S::Error;
    type Future = ResponseFuture<S::Future, ResBody>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: Request<ReqBody>) -> Self::Future {
        let rule = self
            .config
            .rules
            .iter()
            .find(|r| r.matches(req.method(), req.uri().path()))
            .cloned();

        if let Some(rule) = &rule {
            if self.config.enforce && rule.policy.is_sunset((self.config.clock)()) {
                let mut res = Response::new(ResBody::default());
                *res.status_mut() = StatusCode::GONE;
                // A gone resource advertises when it went away and where to read more,
                // but no longer needs a Deprecation header.
                let fields: Vec<_> = rule
                    .fields
                    .iter()
                    .filter(|(n, _)| *n == SUNSET || *n == http::header::LINK)
                    .cloned()
                    .collect();
                apply_headers(&fields, res.headers_mut());
                return ResponseFuture {
                    state: State::Ready { res: Some(res) },
                };
            }
        }

        ResponseFuture {
            state: State::Inner {
                fut: self.inner.call(req),
                rule,
            },
        }
    }
}

pin_project! {
    /// Response future of [`SunsetService`].
    pub struct ResponseFuture<F, B> {
        #[pin]
        state: State<F, B>,
    }
}

pin_project! {
    #[project = StateProj]
    enum State<F, B> {
        Inner { #[pin] fut: F, rule: Option<Arc<Rule>> },
        Ready { res: Option<Response<B>> },
    }
}

impl<F, B, E> Future for ResponseFuture<F, B>
where
    F: Future<Output = Result<Response<B>, E>>,
{
    type Output = Result<Response<B>, E>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.project().state.project() {
            StateProj::Inner { fut, rule } => {
                let mut res = std::task::ready!(fut.poll(cx))?;
                if let Some(rule) = rule.take() {
                    apply_headers(&rule.fields, res.headers_mut());
                }
                Poll::Ready(Ok(res))
            }
            StateProj::Ready { res } => Poll::Ready(Ok(res
                .take()
                .expect("ResponseFuture polled after completion"))),
        }
    }
}
