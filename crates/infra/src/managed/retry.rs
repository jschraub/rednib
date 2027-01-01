//! One worker per approved job. No retry of individual provider requests.
use super::{Instructions, preflight};
use rednib_core::{
    criteria::Review,
    managed::{Evidence, Interruption},
};
use std::{
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Instant,
};

/// Recheck runtime evidence and reread guidance before every launch. The
/// caller streams partial results separately and must supervise the child
/// against the same deadline and cancellation receiver while it runs.
pub fn execute<T>(
    review: &Review,
    skills: &Path,
    deadline: Instant,
    cancel: &Receiver<()>,
    mut inspect: impl FnMut() -> Evidence,
    mut launch: impl FnMut(Instructions, Instant, &Receiver<()>) -> Result<T, Interruption>,
) -> Result<T, Interruption> {
    use Interruption::*;
    let check = || {
        if !matches!(cancel.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
            return Err(Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Deadline);
        }
        Ok(())
    };
    let mut restarts = 0;
    loop {
        check()?;
        let evidence = inspect();
        let instructions = preflight(review, &evidence, skills).map_err(|_| {
            use rednib_core::managed::SignIn;
            match evidence.sign_in {
                SignIn::Quota => Quota,
                SignIn::Expired | SignIn::Revoked | SignIn::Rejected => Authentication,
                _ => Blocked,
            }
        })?;
        check()?;
        let outcome = launch(instructions, deadline, cancel);
        check()?;
        let Err(reason) = outcome else { return outcome };
        let delay = reason.restart_delay(review, restarts).ok_or(reason)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        match cancel.recv_timeout(delay.min(remaining)) {
            Err(RecvTimeoutError::Timeout) => restarts += 1,
            _ => return Err(Cancelled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rednib_core::managed::{Interruption::*, SignIn};
    use std::{sync::mpsc::channel, time::Duration};

    fn ready() -> Evidence {
        Evidence {
            installed: true,
            sign_in: SignIn::Subscription(1),
            verified_model: Some("test/fixture".into()),
            policy_verified: true,
            isolation_verified: true,
            renewal_verified: true,
            provider_only: true,
            platform_enabled: true,
        }
    }
    const BUSY: Interruption = Transient {
        retry_after: Duration::ZERO,
    };

    #[test]
    fn only_confirmed_transient_failures_consume_the_explicit_budget() {
        let mut review = Review::default();
        assert_eq!(BUSY.restart_delay(&review, 0), None);
        review.max_retries = Some(u16::MAX);
        assert_eq!(
            BUSY.restart_delay(&review, 65000),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            Transient {
                retry_after: Duration::from_secs(90)
            }
            .restart_delay(&review, 0),
            Some(Duration::from_secs(90))
        );
        for reason in [Unknown, Quota, Authentication, Blocked, Deadline, Cancelled] {
            assert_eq!(reason.restart_delay(&review, 0), None);
        }
        let home = tempfile::tempdir().unwrap();
        let (_tx, rx) = channel();
        review.max_retries = Some(1);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut launches = 0;
        let result = execute(&review, home.path(), deadline, &rx, ready, |_, d, _| {
            assert_eq!(deadline, d);
            launches += 1;
            Err::<(), _>(BUSY)
        });
        assert_eq!((result, launches), (Err(BUSY), 2));
        assert_eq!(
            execute(&review, home.path(), deadline, &rx, ready, |_, _, _| Ok(7)),
            Ok(7)
        );
    }

    #[test]
    fn interruption_during_wait_and_changed_guidance_prevent_relaunch() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("rules.md");
        std::fs::write(&path, "approved").unwrap();
        let review = Review {
            max_retries: Some(2),
            criteria: Some(vec![path.display().to_string()]),
            ..Default::default()
        };
        for expected in [Cancelled, Deadline, Blocked] {
            let (tx, rx) = channel();
            let mut launches = 0;
            let deadline = Instant::now()
                + Duration::from_millis(if expected == Deadline { 150 } else { 5000 });
            let result = execute(
                &review,
                home.path(),
                deadline,
                &rx,
                ready,
                |instructions, _, _| {
                    assert_eq!(instructions.text, ["approved"]);
                    launches += 1;
                    if expected == Cancelled {
                        let sender = tx.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(20));
                            sender.send(()).unwrap();
                        });
                    } else if expected == Blocked {
                        std::fs::remove_file(&path).unwrap();
                    }
                    Err::<(), _>(BUSY)
                },
            );
            assert_eq!((result, launches), (Err(expected), 1));
        }
    }

    #[test]
    fn refuse_launch_after_expiry_quota_or_disconnect() {
        let (tx, rx) = channel();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut launches = 0;
        let mut launch = |_: Instructions, _: Instant, _: &Receiver<()>| {
            launches += 1;
            Ok(())
        };
        assert_eq!(
            execute(
                &Review::default(),
                Path::new("."),
                deadline,
                &rx,
                ready,
                &mut launch
            ),
            Ok(())
        );
        for (sign_in, expected) in [
            (SignIn::Quota, Quota),
            (SignIn::Expired, Authentication),
            (SignIn::Revoked, Authentication),
            (SignIn::Rejected, Authentication),
            (SignIn::Unknown, Blocked),
        ] {
            assert_eq!(
                execute(
                    &Review::default(),
                    Path::new("."),
                    deadline,
                    &rx,
                    || Evidence { sign_in, ..ready() },
                    &mut launch
                ),
                Err(expected)
            );
        }
        drop(tx);
        assert_eq!(
            execute(
                &Review::default(),
                Path::new("."),
                deadline,
                &rx,
                ready,
                &mut launch
            ),
            Err(Cancelled)
        );
        assert_eq!(launches, 1);
    }
}
