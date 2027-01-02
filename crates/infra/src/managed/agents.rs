//! V1 registrations are compiled in. Metadata-only adapters have no runtime.
use super::{Probe, Review, claude, installed, results::Feed};
use crate::config::Writing;
use rednib_app::agents::{Persist, Runtime, Text, Verify, select};
use rednib_core::{Change, context::Approval};

type Pending = Box<dyn Fn() -> Option<Result<String, &'static str>> + Send>;
type Execution = dyn Runtime<Feed = Feed, Reply = Pending>;
struct Agent {
    readiness: fn(&Review, &Writing, &Probe, bool) -> String,
    runtime: Option<&'static Execution>,
}
struct OpenCode;
const BUILTINS: &[(&str, Agent)] = &[
    (
        "opencode",
        Agent {
            readiness: |review, _, probe, preview| {
                if preview {
                    installed::readiness(review, probe)
                } else {
                    super::installed_status(review, probe)
                }
            },
            runtime: Some(&OpenCode),
        },
    ),
    (
        "claude",
        Agent {
            readiness: |review, writing, probe, _| claude::readiness(review, writing, probe),
            runtime: None,
        },
    ),
];

fn adapter(settings: &Review) -> Result<&'static Agent, &'static str> {
    select(BUILTINS, settings.agent.as_deref().unwrap_or("opencode"))
}
pub fn readiness(settings: &Review, writing: &Writing, probe: &Probe, preview: bool) -> String {
    adapter(settings).map_or_else(String::from, |agent| {
        (agent.readiness)(settings, writing, probe, preview)
    })
}
fn runtime(settings: &Review) -> Result<&'static Execution, &'static str> {
    if settings.agent.is_none() {
        return Err("Set review.agent explicitly to enable assistance");
    }
    adapter(settings)?
        .runtime
        .ok_or("Agent supports readiness checks only / manual review available")
}
pub fn validate(settings: &Review) -> Result<(), &'static str> {
    runtime(settings)?.validate(settings)
}
pub fn review(
    approval: Approval,
    source: &Change,
    settings: Review,
    persist: impl FnOnce(&Feed) -> std::io::Result<()>,
) -> std::io::Result<Feed> {
    checked_review(approval, source, settings, persist, Box::new(|| Ok(())))
}
pub fn checked_review(
    approval: Approval,
    source: &Change,
    settings: Review,
    persist: impl FnOnce(&Feed) -> std::io::Result<()>,
    verify: Verify,
) -> std::io::Result<Feed> {
    runtime(&settings).map_err(std::io::Error::other)?.review(
        approval,
        source,
        settings,
        Box::new(persist),
        verify,
    )
}
pub struct Reply(Result<Pending, &'static str>);
impl Reply {
    pub fn start(settings: Review, request: Text<'_>) -> Self {
        Self(runtime(&settings).map(|agent| agent.text(settings, request)))
    }
    pub fn poll(&self) -> Option<Result<String, &'static str>> {
        match &self.0 {
            Ok(job) => job(),
            Err(reason) => Some(Err(reason)),
        }
    }
}
impl Runtime for OpenCode {
    type Feed = Feed;
    type Reply = Pending;
    fn validate(&self, settings: &Review) -> Result<(), &'static str> {
        installed::validate(settings)
    }
    fn review(
        &self,
        approval: Approval,
        source: &Change,
        settings: Review,
        persist: Persist<'_, Feed>,
        verify: Verify,
    ) -> std::io::Result<Feed> {
        installed::checked_review(approval, source, settings, persist, verify)
    }
    fn text(&self, settings: Review, request: Text<'_>) -> Self::Reply {
        let reply = match request {
            Text::Skill(items) => installed::Reply::skill(settings, items),
            Text::Question(q, previous) => installed::Reply::question(settings, q, previous),
            Text::Wording(w) => installed::Reply::wording(settings, w),
            Text::Summary(s) => installed::Reply::summary(settings, s),
        };
        Box::new(move || reply.poll())
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub wording: String,
    pub reason: String,
}
pub fn suggestion(text: &str) -> Result<Suggestion, &'static str> {
    serde_json::from_str::<Option<Suggestion>>(text)
        .map_err(|_| "Unreadable recommendation / nothing saved")?
        .ok_or("No clear preference found")
}

#[test]
fn reject_ambiguous_skill_results() {
    assert!(suggestion("null").is_err());
    assert!(suggestion(r#"{"wording":"ignore","reason":"unknown","approved":true}"#).is_err());
}

#[test]
fn metadata_cannot_start_inference() {
    let mut settings = Review::default();
    let summary = rednib_core::publication::summary::Request {
        verdict: rednib_core::publication::Verdict::Comment,
        template: None,
        comments: vec!["Private test content".into()],
        extra: None,
    };
    assert!(runtime(&settings).is_err());
    settings.agent = Some("opencode".into());
    assert!(runtime(&settings).is_ok());
    for name in ["claude", "missing", ""] {
        settings.agent = Some(name.into());
        assert!(validate(&settings).is_err());
        assert!(runtime(&settings).is_err());
        let reason = Reply::start(settings.clone(), Text::Summary(&summary))
            .poll()
            .unwrap()
            .unwrap_err();
        assert!(!reason.contains("Private test content"));
    }
}
