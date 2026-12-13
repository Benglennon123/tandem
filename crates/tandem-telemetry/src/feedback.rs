//! Feedback the human writes and sends on purpose, as a PostHog survey response.
//!
//! This is not usage telemetry. Nothing here is recorded unless the human presses
//! Send, and it goes out even when the usage switch is off, because pressing Send
//! is the consent. It never reads or keeps the install ID, so a message cannot be
//! joined to usage events. It carries only what the human typed, the optional
//! email they gave, tandem's version and build, and the macOS version. Never a
//! URL, a title, a tab or anything from a page.
//!
//! A build can send feedback only when it was made with both `TANDEM_TELEMETRY_KEY`
//! and `TANDEM_FEEDBACK_SURVEY`. See [`destination`].

use std::time::Duration;

use serde_json::{Map, Value};

use crate::TelemetryError;
use crate::consent::Endpoint;
use crate::wire::{self, Record};

/// The PostHog event a survey response is.
const EVENT: &str = "survey sent";
/// The question the message answers, as the survey in PostHog asks it.
const MESSAGE_QUESTION: &str = "What would you like to tell us?";
/// The question the email answers.
const EMAIL_QUESTION: &str = "Email, if you'd like a reply";
/// The most characters a message may have.
pub const MAX_MESSAGE: usize = 5000;
/// The most characters an email may have.
const MAX_EMAIL: usize = 254;
/// How long sending may take.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Every property a feedback event may carry. A test holds the payload to it.
pub const ALLOWED: &[&str] = &[
    "$survey_id",
    "$survey_submission_id",
    "$survey_completed",
    "$survey_questions",
    "$survey_response",
    "$survey_response_1",
    "app_version",
    "app_build",
    "$os",
    "$os_version",
    "$lib",
    "$process_person_profile",
    "$geoip_disable",
];

/// Where feedback goes, fixed when tandem was built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// The PostHog project and host, shared with telemetry.
    endpoint: Endpoint,
    /// The ID of the "In-app feedback" survey.
    survey: String,
}

/// Where this build sends feedback, or `None` when it cannot, such as a dev build.
#[must_use]
pub fn destination() -> Option<Destination> {
    destination_from(Endpoint::built_in(), option_env!("TANDEM_FEEDBACK_SURVEY"))
}

fn destination_from(endpoint: Option<Endpoint>, survey: Option<&str>) -> Option<Destination> {
    let survey = survey.map(str::trim).filter(|s| !s.is_empty())?;
    Some(Destination {
        endpoint: endpoint?,
        survey: survey.to_owned(),
    })
}

/// Which tandem sends the feedback. The caller reads it from the app bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    /// tandem's version, such as `0.2.2`.
    pub version: String,
    /// The bundle's build number.
    pub build: String,
    /// The macOS version, such as `15.2`.
    pub os_version: String,
}

impl AppInfo {
    /// `version` and `build` with the macOS version this Mac runs.
    #[must_use]
    pub fn with_os(version: String, build: String) -> Self {
        Self {
            version,
            build,
            os_version: crate::sender::os_version(),
        }
    }
}

/// A message ready to send: trimmed, not empty, and within its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    message: String,
    email: Option<String>,
}

/// Why a message cannot be sent yet. [`Invalid::line`] says it on the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    /// Nothing was written.
    Empty,
    /// The message is longer than [`MAX_MESSAGE`].
    TooLong,
    /// The email does not look like one.
    Email,
}

impl Invalid {
    /// One short line for the form.
    #[must_use]
    pub const fn line(self) -> &'static str {
        match self {
            Self::Empty => "Write a message first.",
            Self::TooLong => "That's a bit long. Keep it under 5000 characters.",
            Self::Email => "That email doesn't look right.",
        }
    }
}

impl Feedback {
    /// Checks what the human typed. A blank email means none.
    ///
    /// # Errors
    ///
    /// [`Invalid`] says what to fix.
    pub fn new(message: &str, email: &str) -> Result<Self, Invalid> {
        let message = message.trim();
        if message.is_empty() {
            return Err(Invalid::Empty);
        }
        if message.chars().count() > MAX_MESSAGE {
            return Err(Invalid::TooLong);
        }
        let email = email.trim();
        let email = if email.is_empty() {
            None
        } else if looks_like_email(email) {
            Some(email.to_owned())
        } else {
            return Err(Invalid::Email);
        };
        Ok(Self {
            message: message.to_owned(),
            email,
        })
    }

    /// The event for PostHog's batch endpoint. `submission` is a fresh random ID,
    /// used as both the response ID and the sender, so nothing ties it to an install.
    fn record(&self, survey: &str, app: &AppInfo, submission: &str) -> Record {
        let questions = Value::from(vec![
            serde_json::json!({ "question": MESSAGE_QUESTION }),
            serde_json::json!({ "question": EMAIL_QUESTION }),
        ]);
        let mut p = Map::new();
        let mut put = |k: &str, v: Value| {
            p.insert(k.to_owned(), v);
        };
        put("$survey_id", Value::from(survey));
        put("$survey_submission_id", Value::from(submission));
        put("$survey_completed", Value::from(true));
        put("$survey_questions", questions);
        put("$survey_response", Value::from(self.message.clone()));
        if let Some(email) = &self.email {
            put("$survey_response_1", Value::from(email.clone()));
        }
        put("app_version", Value::from(app.version.clone()));
        put("app_build", Value::from(app.build.clone()));
        put("$os", Value::from("macOS"));
        put("$os_version", Value::from(app.os_version.clone()));
        put("$lib", Value::from("tandem"));
        put("$process_person_profile", Value::from(false));
        put("$geoip_disable", Value::from(true));
        Record {
            event: EVENT.to_owned(),
            distinct_id: submission.to_owned(),
            timestamp: wire::rfc3339(std::time::SystemTime::now()),
            properties: p,
        }
    }
}

/// Sends `feedback` now and waits for PostHog to take it. Blocks, so call it off
/// the main thread. It writes nothing to the telemetry log.
///
/// # Errors
///
/// [`TelemetryError::Send`] when the request fails or PostHog refuses it. Nothing
/// is kept to retry.
pub fn send(to: &Destination, feedback: &Feedback, app: &AppInfo) -> Result<(), TelemetryError> {
    let record = feedback.record(&to.survey, app, &crate::random_id());
    let body = wire::batch_body(&to.endpoint.key, &[record])?;
    reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .and_then(|client| {
            client
                .post(to.endpoint.batch_url())
                .header("Content-Type", "application/json")
                .body(body)
                .send()
        })
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(TelemetryError::Send)?;
    Ok(())
}

/// A light check: one `@`, something before it, a dot after it, no spaces.
fn looks_like_email(s: &str) -> bool {
    if s.chars().count() > MAX_EMAIL || s.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = s.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> AppInfo {
        AppInfo {
            version: "0.2.2".into(),
            build: "1001".into(),
            os_version: "15.2".into(),
        }
    }

    fn endpoint() -> Endpoint {
        Endpoint {
            key: "phc_x".into(),
            host: "https://eu.i.posthog.com".into(),
        }
    }

    #[test]
    fn empty_and_blank_messages_are_refused() {
        assert_eq!(Feedback::new("", ""), Err(Invalid::Empty));
        assert_eq!(Feedback::new("  \n\t ", ""), Err(Invalid::Empty));
    }

    #[test]
    fn long_messages_are_refused() {
        let long = "a".repeat(MAX_MESSAGE + 1);
        assert_eq!(Feedback::new(&long, ""), Err(Invalid::TooLong));
        assert!(Feedback::new(&"a".repeat(MAX_MESSAGE), "").is_ok());
    }

    #[test]
    fn emails_are_checked_lightly() {
        assert!(Feedback::new("hi", "a@b.co").is_ok());
        assert!(Feedback::new("hi", "  ").is_ok());
        for bad in ["a", "a@b", "@b.co", "a@@b.co", "a b@c.co", "a@.co", "a@b."] {
            assert_eq!(Feedback::new("hi", bad), Err(Invalid::Email), "{bad}");
        }
    }

    #[test]
    fn text_is_trimmed() {
        let f = Feedback::new("  hello \n", " a@b.co ").unwrap();
        assert_eq!(f.message, "hello");
        assert_eq!(f.email.as_deref(), Some("a@b.co"));
    }

    #[test]
    fn the_payload_holds_only_allowed_fields() {
        let f = Feedback::new("The sidebar is great", "a@b.co").unwrap();
        let r = f.record("survey-1", &app(), "sub-1");
        for key in r.properties.keys() {
            assert!(ALLOWED.contains(&key.as_str()), "{key} is not allowed");
        }
        assert_eq!(r.properties.len(), ALLOWED.len());
        assert_eq!(r.event, "survey sent");
        assert_eq!(r.properties["$survey_id"], "survey-1");
        assert_eq!(r.properties["$survey_response"], "The sidebar is great");
        assert_eq!(r.properties["$survey_response_1"], "a@b.co");
        assert_eq!(r.properties["app_version"], "0.2.2");
        assert_eq!(r.properties["app_build"], "1001");
        assert_eq!(r.properties["$os_version"], "15.2");
    }

    #[test]
    fn no_email_means_no_email_field() {
        let r = Feedback::new("hi", "").unwrap().record("s", &app(), "x");
        assert!(!r.properties.contains_key("$survey_response_1"));
    }

    #[test]
    fn each_message_has_its_own_sender_and_no_profile() {
        let r = Feedback::new("hi", "")
            .unwrap()
            .record("s", &app(), "sub-9");
        assert_eq!(r.distinct_id, "sub-9");
        assert_eq!(r.properties["$survey_submission_id"], "sub-9");
        assert_eq!(r.properties["$process_person_profile"], false);
        assert_eq!(r.properties["$geoip_disable"], true);
    }

    #[test]
    fn the_payload_carries_no_page_data() {
        let r = Feedback::new("hi", "").unwrap().record("s", &app(), "x");
        let text = serde_json::to_string(&r).unwrap();
        for word in ["url", "title", "tab", "path", "host", "install", "session"] {
            assert!(!text.contains(word), "{word} leaked into {text}");
        }
    }

    #[test]
    fn it_needs_both_a_key_and_a_survey() {
        assert!(destination_from(None, Some("s")).is_none());
        assert!(destination_from(Some(endpoint()), None).is_none());
        assert!(destination_from(Some(endpoint()), Some("  ")).is_none());
        let d = destination_from(Some(endpoint()), Some(" s1 ")).unwrap();
        assert_eq!(d.survey, "s1");
    }

    #[test]
    fn debug_builds_cannot_send_feedback() {
        if cfg!(debug_assertions) {
            assert!(destination().is_none());
        }
    }
}
