use std::fmt;
use std::time::SystemTime;

use http::header::{HeaderMap, HeaderName, HeaderValue, LINK};

use crate::date::{format_http_date, format_sf_date};

/// `Deprecation` response header (RFC 9745).
pub const DEPRECATION: HeaderName = HeaderName::from_static("deprecation");
/// `Sunset` response header (RFC 8594).
pub const SUNSET: HeaderName = HeaderName::from_static("sunset");

/// Link relation types defined for deprecation/sunset documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rel {
    /// `rel="deprecation"` (RFC 9745 §3): human-readable deprecation policy/migration guide.
    Deprecation,
    /// `rel="sunset"` (RFC 8594 §6): information about the sunset of the resource.
    Sunset,
}

impl Rel {
    /// The registered relation name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Rel::Deprecation => "deprecation",
            Rel::Sunset => "sunset",
        }
    }
}

/// A `Link` header entry pointing at documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Target URI.
    pub href: String,
    /// Relation type.
    pub rel: Rel,
    /// Optional media type hint (`type="text/html"`).
    pub media_type: Option<String>,
}

impl Link {
    /// Create a link with no media type.
    pub fn new(rel: Rel, href: impl Into<String>) -> Self {
        Self {
            href: href.into(),
            rel,
            media_type: None,
        }
    }

    /// Set the `type` parameter.
    pub fn media_type(mut self, t: impl Into<String>) -> Self {
        self.media_type = Some(t.into());
        self
    }

    fn is_valid(&self) -> bool {
        let href_ok = !self.href.is_empty()
            && self
                .href
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>' && b != b'"');
        let type_ok = self
            .media_type
            .as_deref()
            .is_none_or(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic() && b != b'"'));
        href_ok && type_ok
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}>; rel=\"{}\"", self.href, self.rel.as_str())?;
        if let Some(t) = &self.media_type {
            write!(f, "; type=\"{t}\"")?;
        }
        Ok(())
    }
}

/// Problems detected by [`Policy::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// Neither a deprecation date, a sunset date nor a link was configured.
    Empty,
    /// RFC 9745 §5: the sunset date should not be earlier than the deprecation date.
    SunsetBeforeDeprecation,
    /// A link target or media type contains characters that cannot be sent in a header.
    InvalidLink(String),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PolicyError::Empty => f.write_str("policy has no deprecation, sunset or link"),
            PolicyError::SunsetBeforeDeprecation => {
                f.write_str("sunset date is earlier than deprecation date")
            }
            PolicyError::InvalidLink(h) => write!(f, "link cannot be encoded as a header: {h}"),
        }
    }
}

impl std::error::Error for PolicyError {}

/// The deprecation/sunset lifecycle of an HTTP resource.
///
/// ```
/// use apisunset::{Policy, unix};
///
/// let p = Policy::new()
///     .deprecated_at(unix(1_688_169_599))
///     .sunset_at(unix(1_704_067_199))
///     .deprecation_link("https://example.com/docs/v1-deprecation");
/// p.validate().unwrap();
///
/// let headers = p.header_map();
/// assert_eq!(headers["deprecation"], "@1688169599");
/// assert_eq!(headers["sunset"], "Sun, 31 Dec 2023 23:59:59 GMT");
/// assert_eq!(
///     headers["link"],
///     "<https://example.com/docs/v1-deprecation>; rel=\"deprecation\"; type=\"text/html\""
/// );
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    deprecation: Option<SystemTime>,
    sunset: Option<SystemTime>,
    links: Vec<Link>,
}

impl Policy {
    /// An empty policy.
    pub fn new() -> Self {
        Self::default()
    }

    /// The moment the resource is (or will be) deprecated. May be in the future.
    pub fn deprecated_at(mut self, t: SystemTime) -> Self {
        self.deprecation = Some(t);
        self
    }

    /// The moment the resource is expected to become unresponsive.
    pub fn sunset_at(mut self, t: SystemTime) -> Self {
        self.sunset = Some(t);
        self
    }

    /// Add a `rel="deprecation"` link (with `type="text/html"`, as recommended by RFC 9745).
    pub fn deprecation_link(self, href: impl Into<String>) -> Self {
        self.link(Link::new(Rel::Deprecation, href).media_type("text/html"))
    }

    /// Add a `rel="sunset"` link.
    pub fn sunset_link(self, href: impl Into<String>) -> Self {
        self.link(Link::new(Rel::Sunset, href))
    }

    /// Add an arbitrary link.
    pub fn link(mut self, link: Link) -> Self {
        self.links.push(link);
        self
    }

    /// Configured deprecation date.
    pub fn deprecation(&self) -> Option<SystemTime> {
        self.deprecation
    }

    /// Configured sunset date.
    pub fn sunset(&self) -> Option<SystemTime> {
        self.sunset
    }

    /// Configured links.
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// Whether the deprecation date has been reached at `now`.
    pub fn is_deprecated(&self, now: SystemTime) -> bool {
        self.deprecation.is_some_and(|d| d <= now)
    }

    /// Whether the sunset date has been reached at `now`.
    pub fn is_sunset(&self, now: SystemTime) -> bool {
        self.sunset.is_some_and(|s| s <= now)
    }

    /// Check the policy for spec violations and unencodable values.
    pub fn validate(&self) -> Result<(), PolicyError> {
        if self.deprecation.is_none() && self.sunset.is_none() && self.links.is_empty() {
            return Err(PolicyError::Empty);
        }
        if let (Some(d), Some(s)) = (self.deprecation, self.sunset) {
            if s < d {
                return Err(PolicyError::SunsetBeforeDeprecation);
            }
        }
        if let Some(l) = self.links.iter().find(|l| !l.is_valid()) {
            return Err(PolicyError::InvalidLink(l.href.clone()));
        }
        Ok(())
    }

    /// The header fields this policy produces, in order. Invalid links are skipped
    /// (use [`Policy::validate`] to detect them up front).
    pub fn headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        let mut out = Vec::with_capacity(2 + self.links.len());
        if let Some(d) = self.deprecation {
            out.push((DEPRECATION, header_value(format_sf_date(d))));
        }
        if let Some(s) = self.sunset {
            out.push((SUNSET, header_value(format_http_date(s))));
        }
        for l in self.links.iter().filter(|l| l.is_valid()) {
            out.push((LINK, header_value(l.to_string())));
        }
        out
    }

    /// The produced headers as a fresh [`HeaderMap`].
    pub fn header_map(&self) -> HeaderMap {
        let mut map = HeaderMap::new();
        self.apply(&mut map);
        map
    }

    /// Add this policy's headers to `headers`.
    ///
    /// Existing `Deprecation` / `Sunset` values are left untouched (the handler knows
    /// best); `Link` entries are appended unless an identical one is already present.
    pub fn apply(&self, headers: &mut HeaderMap) {
        apply_headers(&self.headers(), headers);
    }
}

pub(crate) fn apply_headers(fields: &[(HeaderName, HeaderValue)], headers: &mut HeaderMap) {
    for (name, value) in fields {
        if *name == LINK {
            if !headers.get_all(LINK).iter().any(|v| v == value) {
                headers.append(LINK, value.clone());
            }
        } else if !headers.contains_key(name) {
            headers.insert(name.clone(), value.clone());
        }
    }
}

fn header_value(s: String) -> HeaderValue {
    // All generated strings are visible ASCII (validated or produced by our formatters).
    HeaderValue::try_from(s).expect("generated header value is valid")
}
