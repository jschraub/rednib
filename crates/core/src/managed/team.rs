//! Claude Code observations contain no credentials or account labels. Only the
//! installed runtime can renew a subscription. No production observer exists yet.
use super::SignIn;
use std::num::NonZeroU64;

#[derive(Clone, Copy)]
pub enum Policy {
    Unavailable,
    MissingControls,
    Denied,
    /// All mandatory controls are effective for this account and operation.
    Verified {
        account: NonZeroU64,
        revision: NonZeroU64,
    },
}

#[derive(Clone, Copy)]
pub struct Observation {
    pub installed: bool,
    /// Subscription means verified Team billing here, never just an OAuth login.
    pub team: SignIn,
    pub policy: Policy,
    pub runtime_renewal: bool,
    pub bare: bool,
    pub custom_endpoint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Unavailable,
    SignIn,
    Expired,
    Revoked,
    Offline,
    Quota,
    Billing,
    Renewal,
    Route,
    PolicyUnavailable,
    MissingControls,
    Denied,
    Changed,
}

/// Process-local generations only. A token refresh for the same account
/// preserves the generation. Switching away and back must advance it.
#[derive(PartialEq, Eq)]
pub struct Checked {
    account: NonZeroU64,
    policy: NonZeroU64,
}

impl Observation {
    pub fn check(self) -> Result<Checked, Block> {
        if !self.installed {
            return Err(Block::Unavailable);
        }
        if self.bare || self.custom_endpoint {
            return Err(Block::Route);
        }
        let account = match self.team {
            SignIn::Subscription(id) => NonZeroU64::new(id).ok_or(Block::SignIn)?,
            SignIn::Unknown | SignIn::OAuth | SignIn::Rejected | SignIn::Ambiguous => {
                return Err(Block::SignIn);
            }
            SignIn::Expired => return Err(Block::Expired),
            SignIn::Revoked => return Err(Block::Revoked),
            SignIn::Offline => return Err(Block::Offline),
            SignIn::Quota => return Err(Block::Quota),
            SignIn::WrongBilling => return Err(Block::Billing),
        };
        if !self.runtime_renewal {
            return Err(Block::Renewal);
        }
        match self.policy {
            Policy::Unavailable => Err(Block::PolicyUnavailable),
            Policy::MissingControls => Err(Block::MissingControls),
            Policy::Denied => Err(Block::Denied),
            Policy::Verified {
                account: owner,
                revision,
            } if owner == account => Ok(Checked {
                account,
                policy: revision,
            }),
            Policy::Verified { .. } => Err(Block::Changed),
        }
    }
}

impl Checked {
    /// Consume the check once. The caller still needs explicit context approval.
    pub fn dispatch<T>(self, current: Observation, send: impl FnOnce() -> T) -> Result<T, Block> {
        if current.check()? != self {
            return Err(Block::Changed);
        }
        Ok(send())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(account: u64, revision: u64) -> Observation {
        Observation {
            installed: true,
            team: SignIn::Subscription(account),
            runtime_renewal: true,
            bare: false,
            custom_endpoint: false,
            policy: Policy::Verified {
                account: NonZeroU64::new(account).unwrap(),
                revision: NonZeroU64::new(revision).unwrap(),
            },
        }
    }

    #[test]
    fn blocked_observations_never_release_material() {
        let ok = observed(1739, 1);
        let mut sends = 0;
        let mut reject = |current, reason| {
            let result = ok.check().unwrap().dispatch(current, || sends += 1);
            assert_eq!(result, Err(reason));
            assert!(!format!("{reason:?}").contains("1739"));
        };
        for (team, reason) in [
            (SignIn::Unknown, Block::SignIn),
            (SignIn::OAuth, Block::SignIn),
            (SignIn::Subscription(0), Block::SignIn),
            (SignIn::Rejected, Block::SignIn),
            (SignIn::Ambiguous, Block::SignIn),
            (SignIn::Expired, Block::Expired),
            (SignIn::Revoked, Block::Revoked),
            (SignIn::Offline, Block::Offline),
            (SignIn::Quota, Block::Quota),
            (SignIn::WrongBilling, Block::Billing),
            (SignIn::Subscription(2), Block::Changed),
        ] {
            reject(Observation { team, ..ok }, reason);
        }
        reject(
            Observation {
                installed: false,
                ..ok
            },
            Block::Unavailable,
        );
        reject(Observation { bare: true, ..ok }, Block::Route);
        reject(
            Observation {
                custom_endpoint: true,
                ..ok
            },
            Block::Route,
        );
        reject(
            Observation {
                runtime_renewal: false,
                ..ok
            },
            Block::Renewal,
        );
        reject(
            Observation {
                policy: Policy::Unavailable,
                ..ok
            },
            Block::PolicyUnavailable,
        );
        reject(
            Observation {
                policy: Policy::MissingControls,
                ..ok
            },
            Block::MissingControls,
        );
        reject(
            Observation {
                policy: Policy::Denied,
                ..ok
            },
            Block::Denied,
        );
        reject(observed(2, 1), Block::Changed);
        reject(observed(1739, 2), Block::Changed);
        assert_eq!(sends, 0);
    }

    #[test]
    fn renewal_by_the_runtime_preserves_the_approved_identity() {
        let before = observed(1, 3).check().unwrap();
        let renewed = observed(1, 3);
        assert_eq!(before.dispatch(renewed, || "sent"), Ok("sent"));
    }
}
