//! The light engine's error type.

use tandem_core::EngineKind;
use tandem_engine::EngineError;
use url::Url;

/// Errors from the light engine's network and script layers.
#[derive(Debug, thiserror::Error)]
pub enum LiteError {
    /// The page needs something the light engine cannot do. The broker escalates to CEF.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// The request failed: DNS, connect, TLS, timeout or a broken body.
    #[error("request to {url} failed: {reason}")]
    Request {
        /// The URL being fetched when it failed.
        url: Url,
        /// What went wrong.
        reason: String,
    },
    /// A redirect chain was longer than the limit.
    #[error("too many redirects from {0}")]
    TooManyRedirects(Url),
    /// A redirect had no usable `Location` header.
    #[error("bad redirect from {0}")]
    BadRedirect(Url),
    /// A response body was larger than the limit.
    #[error("response from {0} is too large")]
    TooLarge(Url),
    /// The HTTP client could not be built, for example because TLS failed to start.
    #[error("http client unavailable: {0}")]
    Client(String),
    /// A page script threw an error that does not point at a missing feature.
    #[error("script error: {0}")]
    Script(String),
}

impl LiteError {
    /// Shorthand for [`LiteError::Unsupported`].
    pub(crate) fn unsupported(what: impl Into<String>) -> Self {
        Self::Unsupported(what.into())
    }

    /// Converts to the engine trait's error for a load of `url`.
    ///
    /// `Unsupported` stays `Unsupported`, so the broker escalates. Network failures become
    /// `Navigation`, since CEF would hit them too.
    #[must_use]
    pub fn into_engine(self, url: &Url) -> EngineError {
        match self {
            Self::Unsupported(what) => EngineError::Unsupported {
                engine: EngineKind::Lite,
                what,
            },
            Self::Script(msg) => EngineError::Script(msg),
            other => EngineError::Navigation {
                url: url.clone(),
                reason: other.to_string(),
            },
        }
    }
}
