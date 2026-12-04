use std::time::{Duration, SystemTime};

use http::header::{HeaderMap, LINK};

use crate::date::{parse_http_date, parse_sf_date};
use crate::policy::{DEPRECATION, SUNSET};

/// What a server announced about a resource's lifecycle, as seen by a client.
///
/// Malformed values are ignored, as RFC 8594 §3 requires for `Sunset`.
///
/// ```
/// use apisunset::{Notice, unix};
/// use http::HeaderMap;
///
/// let mut h = HeaderMap::new();
/// h.insert("deprecation", "@1688169599".parse().unwrap());
/// h.insert("sunset", "Sun, 31 Dec 2023 23:59:59 GMT".parse().unwrap());
/// h.insert("link", r#"<https://example.com/dep>; rel="deprecation"; type="text/html""#.parse().unwrap());
///
/// let n = Notice::from_headers(&h);
/// assert_eq!(n.deprecation, Some(unix(1_688_169_599)));
/// assert!(n.is_sunset(unix(1_704_067_199)));
/// assert_eq!(n.deprecation_links, ["https://example.com/dep"]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    /// Parsed `Deprecation` date.
    pub deprecation: Option<SystemTime>,
    /// Parsed `Sunset` date.
    pub sunset: Option<SystemTime>,
    /// Targets of `rel="deprecation"` links.
    pub deprecation_links: Vec<String>,
    /// Targets of `rel="sunset"` links.
    pub sunset_links: Vec<String>,
}

impl Notice {
    /// Extract deprecation/sunset information from response headers.
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let deprecation = headers
            .get(DEPRECATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| parse_sf_date(v).ok());
        let sunset = headers
            .get(SUNSET)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| parse_http_date(v).ok());
        let mut n = Notice {
            deprecation,
            sunset,
            ..Notice::default()
        };
        for v in headers.get_all(LINK).iter().filter_map(|v| v.to_str().ok()) {
            for (href, rels) in parse_links(v) {
                for rel in rels {
                    if rel.eq_ignore_ascii_case("deprecation") {
                        n.deprecation_links.push(href.clone());
                    } else if rel.eq_ignore_ascii_case("sunset") {
                        n.sunset_links.push(href.clone());
                    }
                }
            }
        }
        n
    }

    /// True if nothing deprecation-related was found.
    pub fn is_empty(&self) -> bool {
        self.deprecation.is_none()
            && self.sunset.is_none()
            && self.deprecation_links.is_empty()
            && self.sunset_links.is_empty()
    }

    /// Whether the resource is deprecated at `now` (deprecation date reached).
    pub fn is_deprecated(&self, now: SystemTime) -> bool {
        self.deprecation.is_some_and(|d| d <= now)
    }

    /// Whether the sunset date has been reached at `now`.
    pub fn is_sunset(&self, now: SystemTime) -> bool {
        self.sunset.is_some_and(|s| s <= now)
    }

    /// Time left until sunset; `Some(Duration::ZERO)` once passed, `None` without a date.
    pub fn time_until_sunset(&self, now: SystemTime) -> Option<Duration> {
        self.sunset
            .map(|s| s.duration_since(now).unwrap_or(Duration::ZERO))
    }
}

/// Split on `sep` outside of `<...>` and `"..."` (with backslash escapes).
fn split_outside(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut in_q, mut in_a, mut esc) = (0, false, false, false);
    for (i, c) in s.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match c {
            '\\' if in_q => esc = true,
            '"' if !in_a => in_q = !in_q,
            '<' if !in_q => in_a = true,
            '>' if !in_q => in_a = false,
            c if c == sep && !in_q && !in_a => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    match v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        Some(inner) => {
            let mut out = String::with_capacity(inner.len());
            let mut esc = false;
            for c in inner.chars() {
                if esc || c != '\\' {
                    out.push(c);
                    esc = false;
                } else {
                    esc = true;
                }
            }
            out
        }
        None => v.to_string(),
    }
}

/// Minimal RFC 8288 `Link` parser: returns `(target, rel values)` pairs.
pub(crate) fn parse_links(v: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for entry in split_outside(v, ',') {
        let entry = entry.trim();
        let Some(rest) = entry.strip_prefix('<') else {
            continue;
        };
        let Some(end) = rest.find('>') else {
            continue;
        };
        let href = rest[..end].trim().to_string();
        let mut rels = Vec::new();
        for param in split_outside(&rest[end + 1..], ';').into_iter().skip(1) {
            let (k, val) = param.split_once('=').unwrap_or((param, ""));
            if k.trim().eq_ignore_ascii_case("rel") && rels.is_empty() {
                // First rel parameter wins (RFC 8288 §3.3).
                rels = unquote(val)
                    .split_ascii_whitespace()
                    .map(str::to_string)
                    .collect();
            }
        }
        out.push((href, rels));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_parser_handles_commas_in_quotes_and_uris() {
        let v = r#"<https://a.example/x,y>; title="a, b; c"; rel="next deprecation", <https://b.example>;rel=sunset"#;
        let links = parse_links(v);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].0, "https://a.example/x,y");
        assert_eq!(links[0].1, ["next", "deprecation"]);
        assert_eq!(links[1].1, ["sunset"]);
    }

    #[test]
    fn link_parser_skips_garbage() {
        assert!(parse_links("garbage, <unterminated").is_empty());
    }
}
