//! What kind of thing a page asked the network for. The engine reports it for each
//! request, and ad blocking matches filter options such as `$script` against it.

/// The kind of a network request a page makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    /// A top-level page. Never blocked.
    Document,
    /// A page in a frame, such as an ad's `<iframe>`.
    Subdocument,
    /// A stylesheet.
    Stylesheet,
    /// A script, including workers.
    Script,
    /// An image or favicon.
    Image,
    /// A web font.
    Font,
    /// Audio or video.
    Media,
    /// A plugin's `<object>` or `<embed>`.
    Object,
    /// `fetch()` or `XMLHttpRequest`.
    Xhr,
    /// A `navigator.sendBeacon` or `<a ping>` request.
    Ping,
    /// A content security policy report.
    CspReport,
    /// Anything else.
    Other,
}

impl ResourceKind {
    /// The name filter lists use for it, as in `$xmlhttprequest`.
    #[must_use]
    pub fn filter_name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Stylesheet => "stylesheet",
            Self::Script => "script",
            Self::Image => "image",
            Self::Font => "font",
            Self::Media => "media",
            Self::Object => "object",
            Self::Xhr => "xmlhttprequest",
            Self::Ping => "ping",
            Self::CspReport => "csp_report",
            Self::Other => "other",
        }
    }
}
