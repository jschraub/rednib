//! Runtime observations are separate from the reviewer's context approval.
pub mod team;
use crate::criteria::Review;
use std::time::Duration;

/// Only an authoritative terminal outcome can permit another execution.
/// Agent-internal retries never enter this decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interruption {
    Transient { retry_after: Duration },
    Authentication,
    Quota,
    Blocked,
    Unknown,
    Deadline,
    Cancelled,
}

impl Interruption {
    pub fn restart_delay(self, review: &Review, restarts: u16) -> Option<Duration> {
        let Self::Transient { retry_after } = self else {
            return None;
        };
        if restarts >= review.max_retries.unwrap_or(0) {
            return None;
        }
        let backoff = Duration::from_secs((1 << restarts.min(6)).min(60));
        Some(backoff.max(retry_after))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Unknown,
    OAuth,
    Rejected,
    Expired,
    Revoked,
    Quota,
    Offline,
    WrongBilling,
    Ambiguous,
    /// A process-local generation assigned by the trusted adapter. Change it
    /// on account switches, never on token rotation for the same account.
    /// Never use a provider ID, credential, or account label as the generation.
    Subscription(u64),
}

pub struct Evidence {
    pub installed: bool,
    pub sign_in: SignIn,
    /// Exact provider/model independently verified for this execution.
    /// A model catalog entry alone is insufficient.
    pub verified_model: Option<String>,
    pub policy_verified: bool,
    pub isolation_verified: bool,
    pub renewal_verified: bool,
    pub provider_only: bool,
    pub platform_enabled: bool,
}

impl Evidence {
    pub fn blockers(&self, review: &Review) -> Vec<&'static str> {
        let mut failures = vec![];
        if review.agent.as_deref().is_some_and(|a| a != "opencode") {
            failures.push("Selected agent is unsupported");
        }
        if !self.installed {
            failures.push("OpenCode unavailable / check installation");
        } else if let Some(reason) = match self.sign_in {
            SignIn::Unknown => Some("Subscription identity unverified"),
            SignIn::OAuth => Some("OpenAI OAuth found / subscription billing unverified"),
            SignIn::Rejected => Some("Sign-in rejected / check OpenCode"),
            SignIn::Expired => Some("Subscription expired / sign in through OpenCode"),
            SignIn::Revoked => Some("Access revoked / check provider access"),
            SignIn::Quota => Some("Quota exhausted / check provider limits"),
            SignIn::Offline => Some("Provider unreachable / check connection"),
            SignIn::WrongBilling => Some("Subscription required / API billing disabled"),
            SignIn::Ambiguous => Some("Select one subscription identity in OpenCode"),
            SignIn::Subscription(_) => None,
        } {
            failures.push(reason)
        }
        for (valid, message) in [
            (
                self.verified_model.as_deref().is_some_and(|actual| {
                    !actual.chars().any(|c| c.is_control() || c.is_whitespace())
                        && actual.split_once('/').is_some_and(|(provider, id)| {
                            !provider.is_empty() && !id.is_empty() && !id.contains('/')
                        })
                        && review
                            .model
                            .as_deref()
                            .is_none_or(|requested| requested == actual)
                }),
                "OpenAI provider and model unverified",
            ),
            (
                self.policy_verified,
                "Inherited permissions or organization policy unverified",
            ),
            (
                self.renewal_verified,
                "Isolated subscription renewal unverified",
            ),
            (
                self.isolation_verified,
                "Filesystem and process isolation unverified",
            ),
            (
                self.provider_only,
                "Provider routing and auxiliary requests unverified",
            ),
            (
                self.platform_enabled,
                "Managed execution disabled for this runtime and platform",
            ),
        ] {
            if !valid {
                failures.push(message)
            }
        }
        failures
    }
}
