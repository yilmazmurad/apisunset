#![cfg_attr(feature = "tower", doc = include_str!("../README.md"))]
#![cfg_attr(
    not(feature = "tower"),
    doc = "RFC 9745 `Deprecation` + RFC 8594 `Sunset` headers. See the README for details."
)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod date;
#[cfg(feature = "tower")]
mod layer;
mod notice;
mod policy;

pub use date::{DateError, from_unix as unix, to_unix, try_from_unix};
#[cfg(feature = "tower")]
pub use layer::{ResponseFuture, Rule, SunsetLayer, SunsetService};
pub use notice::Notice;
pub use policy::{DEPRECATION, Link, Policy, PolicyError, Rel, SUNSET};
