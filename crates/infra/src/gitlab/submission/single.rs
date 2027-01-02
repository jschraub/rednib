use super::*;
use rednib_core::publication::{Correction, Operation, Verdict};

impl Plan {
    pub(super) fn single(
        &mut self,
        s: &Session,
        d: &Discussion,
        prefix: &str,
    ) -> Result<(), &'static str> {
        match self.intent.clone() {
            Intent::One { item, resolve } => {
                let mut selected = s.clone();
                let sel = &mut selected.work.selection;
                sel.summary.clear();
                sel.generated_for = None;
                sel.verdict = Some(Verdict::Comment);
                sel.excluded
                    .extend((1..=selected.work.items.len()).filter(|n| *n != item));
                let one = Self::prepare(&selected, d, &Intent::Review);
                if !one.problems.is_empty()
                    || one.requests.len() != 1
                    || one.requests[0].item != Some(item)
                {
                    return Err("Choose one eligible unpublished public draft");
                }
                self.requests = one.requests;
                if resolve {
                    let Some(Link::Reply(thread)) = &s.work.items[item - 1].link else {
                        return Err("Choose a reply to resolve its thread");
                    };
                    self.resolution(d, prefix, thread, true)?;
                }
            }
            Intent::Resolution { thread, resolve } => {
                self.resolution(d, prefix, &thread, resolve)?
            }
            Intent::Correct(change) => {
                if !change.allowed(d) {
                    return Err("Published feedback changed or permission unavailable");
                }
                let (path, body, label) = match &change.action {
                    Correction::Withdraw(reason) => (
                        "unapprove".into(),
                        json!({}),
                        format!("Withdraw your approval · local reason: {reason}"),
                    ),
                    action => {
                        let id = change
                            .id
                            .parse::<u64>()
                            .map_err(|_| "Invalid GitLab note")?;
                        let (body, label) = if let Correction::Edit(text) = action {
                            (json!({"body":text}), "Replace with")
                        } else {
                            (json!({}), "Delete permanently")
                        };
                        (
                            format!("notes/{id}"),
                            body,
                            format!("Note {id}\n{}\n{label}", change.before),
                        )
                    }
                };
                self.requests.push(Request {
                    item: None,
                    endpoint: format!("{prefix}/{path}"),
                    body,
                    label,
                    operation: Some(Operation::Correct(change)),
                });
            }
            Intent::Review => return Err("Select a single action"),
        }
        Ok(())
    }
    fn resolution(
        &mut self,
        d: &Discussion,
        prefix: &str,
        thread: &str,
        resolve: bool,
    ) -> Result<(), &'static str> {
        if thread.is_empty()
            || !thread.bytes().all(|c| c.is_ascii_alphanumeric())
            || !d.threads.iter().any(|t| {
                t.id == thread
                    && !t.is_outdated
                    && t.is_resolved != resolve
                    && if resolve {
                        t.viewer_can_resolve
                    } else {
                        t.viewer_can_unresolve
                    }
            })
        {
            return Err("Thread changed or resolution unavailable");
        }
        let action = if resolve { "Resolve" } else { "Reopen" };
        self.requests.push(Request {
            item: None,
            endpoint: format!("{prefix}/discussions/{thread}"),
            body: json!({"resolved":resolve}),
            label: format!("{action} thread {thread}"),
            operation: Some(Operation::Resolution {
                thread: thread.into(),
                resolve,
            }),
        });
        Ok(())
    }
}
