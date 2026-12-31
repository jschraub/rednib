//! Runtime observations are separate from the reviewer's context approval.
use crate::criteria::Review;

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
    Subscription,
}

pub struct Evidence {
    pub installed: bool,
    pub sign_in: SignIn,
    pub model_verified: bool,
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
            SignIn::Subscription => None,
        } {
            failures.push(reason)
        }
        for (valid, message) in [
            (self.model_verified, "OpenAI provider and model unverified"),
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
