//! Brook engine: downloads one file over many HTTP range connections, with resume, limits and a hash check.

mod engine;
mod plan;
mod probe;
pub mod testserver;

pub use engine::{download, sha256_file, Control, Outcome, Progress, Shared};
pub use plan::{Plan, Seg, MIN_SPLIT};
pub use probe::{probe, Probe};

use std::time::Duration;

pub const MAX_CONNECTIONS: u32 = 16;

#[derive(Clone, Debug)]
pub struct Options {
    /// Wanted parallel connections (1..=16).
    pub connections: u32,
    /// Hex SHA-256 the finished file must have; checked when set.
    pub sha256: Option<String>,
    /// Name to use when the server gives none and the URL has none.
    pub fallback_name: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            connections: 8,
            sha256: None,
            fallback_name: "download".into(),
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Http(String),
    Status(u16),
    Io(String),
    /// Not enough free disk space: needed, available.
    Space(u64, u64),
    /// The server file changed while downloading.
    Changed,
    /// SHA-256 of the file differs from the expected one.
    Hash,
    /// File size differs from the announced size.
    Size,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Http(e) => write!(f, "network: {e}"),
            Error::Status(c) => write!(f, "server answered {c}"),
            Error::Io(e) => write!(f, "disk: {e}"),
            Error::Space(need, have) => {
                write!(f, "not enough disk space ({need} needed, {have} free)")
            }
            Error::Changed => write!(f, "the file changed on the server"),
            Error::Hash => write!(f, "checksum does not match"),
            Error::Size => write!(f, "file size is wrong"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Http(e.without_url().to_string())
    }
}

/// HTTP client for downloads: no compression (ranges need raw bytes), redirects followed.
pub fn client() -> reqwest::Result<reqwest::Client> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .user_agent("Teko-Brook/1")
        .build()
}
