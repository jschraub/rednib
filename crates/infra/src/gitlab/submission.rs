//! One request per selected note. Never submit the viewer's draft queue.
use rednib_core::{
    discussion::{Discussion, Link},
    publication::{Intent, Verdict, general},
    reconcile::Placement,
    session::Session,
};
use serde_json::{Value, json};
mod send;
mod single;
pub use send::Client;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub item: Option<usize>,
    pub endpoint: String,
    pub body: Value,
    label: String,
    operation: Option<rednib_core::publication::Operation>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    session: (i64, i64),
    snapshot: Discussion,
    intent: Intent,
    pub requests: Vec<Request>,
    pub problems: Vec<String>,
    header: String,
}
impl Plan {
    pub fn for_intent(&self, intent: &Intent) -> bool {
        &self.intent == intent
    }
    pub fn prepare(s: &Session, d: &Discussion, intent: &Intent) -> Self {
        let mut plan = Self {
            session: (s.id, s.version),
            snapshot: d.clone(),
            intent: intent.clone(),
            requests: vec![],
            problems: vec![],
            header: String::new(),
        };
        let source = &s.source;
        let w = &s.work;
        let sel = &w.selection;
        let (Some(access), Some(diff)) = (&d.merge_access, &source.comparison) else {
            plan.problems
                .push("Refresh the connected merge request".into());
            return plan;
        };
        let pins = &diff.pins;
        let prefix = format!(
            "projects/{}/merge_requests/{}",
            access.project, access.number
        );
        if access.project == 0
            || access.number == 0
            || d.reviewer == 0
            || d.login.is_empty()
            || d.node != format!("gid://gitlab/MergeRequest/{}", source.id)
            || access.path != source.project
            || Some(access.number) != source.number
            || source.id != d.proposal
            || d.target != source.target
            || d.head != pins.head.id()
            || d.base != pins.target.id()
            || access.merge_base != pins.base.id()
            || source.tree_revision.is_some()
        {
            plan.problems
                .push("Target or revision changed / reopen the merge request".into());
        }
        if !d.open || d.locked {
            plan.problems.push("Merge request closed or locked".into());
        }
        if d.drafts_unknown {
            plan.problems
                .push("Cannot verify GitLab draft notes".into());
        }
        if w.records.iter().any(|r| r.needs_check()) {
            plan.problems
                .push("Verify previous publication receipts first".into());
        }
        if intent != &Intent::Review {
            plan.header = format!(
                "GitLab · {} !{} → {} · @{}\n{}\nOnly the selected action · review stays open\n",
                source.project,
                access.number,
                d.target,
                d.login,
                pins.label()
            );
            if let Err(e) = plan.single(s, d, &prefix) {
                plan.problems.push(e.into());
            }
            return plan;
        }
        let verdict = match sel.verdict {
            Some(Verdict::Approve) => "Approve",
            Some(Verdict::Comment) => "Comment only · does not block merging",
            Some(Verdict::Changes) => "Request changes unavailable",
            None => "None selected",
        };
        let mut excluded = 0;
        for (i, item) in w.items.iter().enumerate() {
            let n = i + 1;
            if !sel.includes(w, n, item) {
                excluded += 1;
                continue;
            }
            if w.unfinished.iter().any(|(id, _)| *id == Some(i)) {
                plan.problems.push(format!("Finish editing item {n}"));
                continue;
            }
            let a = item.location();
            let (endpoint, body, label) = if let Some(Link::Reply(thread)) = &item.link {
                if thread.is_empty()
                    || !thread.bytes().all(|b| b.is_ascii_alphanumeric())
                    || !d.threads.iter().any(|t| {
                        t.id == *thread && t.viewer_can_reply && !t.is_resolved && !t.is_outdated
                    })
                {
                    plan.problems
                        .push(format!("Reply {n} / thread changed or unavailable"));
                    continue;
                }
                (
                    format!("discussions/{thread}/notes"),
                    json!({"body":item.text}),
                    format!("Reply to {thread}"),
                )
            } else if item.placement == Some(Placement::General) || a.path.is_empty() {
                (
                    "notes".into(),
                    json!({"body":general(a,&item.text)}),
                    "General comment".into(),
                )
            } else {
                let body =
                    match super::positions::payload(diff, pins, item, sel.fallback.contains(&n)) {
                        Ok(body) => body,
                        Err(e) => {
                            plan.problems.push(format!("Item {n} / {e}"));
                            continue;
                        }
                    };
                (
                    "discussions".into(),
                    body,
                    format!("{} · {:?} {}–{}", a.path, a.side, a.first, a.last),
                )
            };
            plan.requests.push(Request {
                operation: None,
                item: Some(n),
                endpoint: format!("{prefix}/{endpoint}"),
                body,
                label,
            });
        }
        if !sel.summary.trim().is_empty() && !w.records.iter().any(|r|r.node==d.node && r.reviewer==d.reviewer && r.head==d.head &&
            matches!(&r.outcome,rednib_core::publication::Outcome::Published(_)) && r.action.items.is_empty() &&
            matches!(&r.action.op,rednib_core::publication::Operation::Review{summary,..} if summary==&sel.summary)) {
            plan.requests.push(Request {
                operation:None,
                item: None,
                endpoint: format!("{prefix}/notes"),
                body: json!({"body":sel.summary}),
                label: "Summary".into(),
            });
        }
        if !plan.requests.is_empty() && access.permissions.create_note != Some(true) {
            plan.problems.push(
                if access.permissions.create_note.is_none() {
                    "Comment permission unknown"
                } else {
                    "Comment permission denied"
                }
                .into(),
            );
        }
        if sel.outdated() {
            plan.problems
                .push("Verdict changed / edit or regenerate the summary".into());
        }
        match sel.verdict {
            None => plan.problems.push("Choose Comment only or Approve".into()),
            Some(Verdict::Changes) => plan
                .problems
                .push("Formal change requests unavailable / choose Comment only explicitly".into()),
            Some(Verdict::Comment) if plan.requests.is_empty() => {
                plan.problems.push("Add feedback or a summary".into())
            }
            Some(Verdict::Approve) => {
                if d.author.is_empty() || d.login.eq_ignore_ascii_case(&d.author) {
                    plan.problems
                        .push("Approval requires a verified different author".into());
                }
                if !sel.blocking.is_empty() && !sel.acknowledged {
                    plan.problems
                        .push("Acknowledge blocking concerns before approval".into());
                }
                match (access.permissions.can_approve, access.approved_by_viewer) {
                    (_, Some(true)) => plan
                        .problems
                        .push("You already approved this merge request".into()),
                    (Some(false), _) => plan.problems.push("Project rules prevent approval".into()),
                    (Some(true), Some(false)) => plan.requests.push(Request {
                        operation: None,
                        item: None,
                        endpoint: format!("{prefix}/approve"),
                        body: json!({"sha":d.head}),
                        label: "Approve this revision".into(),
                    }),
                    _ => plan
                        .problems
                        .push("Approval status or permission unknown".into()),
                }
            }
            _ => (),
        }
        let left = access
            .approvals_left
            .map_or("unknown".into(), |n| n.to_string());
        plan.header = format!(
            "GitLab · {} !{} → {} · @{}\n{}\n\nVerdict              {verdict}\nApprovals remaining  {left}\nSelected actions     {}\nStays local          {excluded} excluded · {} unfinished\nGitLab drafts        {} untouched\n",
            source.project,
            access.number,
            d.target,
            d.login,
            pins.label(),
            plan.requests.len(),
            w.unfinished.len(),
            d.pending.len()
        );
        plan
    }
    pub fn render(&self) -> String {
        let mut out = self.header.clone();
        for problem in &self.problems {
            out += &format!("\nBlocked · {problem}");
        }
        out + &self.outgoing()
    }
    pub fn outgoing(&self) -> String {
        let mut out = String::new();
        for request in &self.requests {
            out += &format!(
                "\n\n{}\n{}",
                request.label,
                request.body["body"].as_str().unwrap_or("")
            );
        }
        out
    }
    pub fn confirm(&self, s: &Session, d: &Discussion) -> Result<&[Request], &'static str> {
        if !self.problems.is_empty()
            || self.requests.is_empty()
            || *self != Self::prepare(s, d, &self.intent)
        {
            return Err("GitLab review changed or blocked / inspect the refreshed preview");
        }
        Ok(&self.requests)
    }
}

#[cfg(test)]
mod tests;
