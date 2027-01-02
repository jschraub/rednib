use serde::{Deserialize, Serialize};
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub body: String,
    pub url: String,
    pub created_at: String,
    pub updated_at: String,
    pub author: Option<Person>,
    pub author_association: String,
    pub viewer_did_author: bool,
    pub viewer_can_update: bool,
    pub viewer_can_delete: bool,
    pub state: Option<String>,
    pub diff_hunk: Option<String>,
    pub original_commit: Option<Revision>,
    pub pull_request_review: Option<Association>,
    pub commit: Option<Revision>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub login: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub oid: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Association {
    pub id: String,
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub path: String,
    pub diff_side: String,
    pub line: Option<usize>,
    pub start_line: Option<usize>,
    pub original_line: Option<usize>,
    pub original_start_line: Option<usize>,
    pub is_outdated: bool,
    pub is_resolved: bool,
    pub viewer_can_reply: bool,
    pub viewer_can_resolve: bool,
    pub viewer_can_unresolve: bool,
    #[serde(default)]
    pub messages: Vec<Message>,
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeAccess {
    pub project: u64,
    pub path: String,
    pub number: u64,
    pub merge_base: String,
    pub permissions: crate::inbox::MergePermissions,
    pub approved_by_viewer: Option<bool>,
    pub approvals_left: Option<u64>,
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discussion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_access: Option<MergeAccess>,
    #[serde(default)]
    pub drafts_unknown: bool,
    #[serde(default)]
    pub pending: Vec<Message>,
    pub reviewer: u64,
    pub login: String,
    pub proposal: u64,
    pub node: String,
    pub head: String,
    pub base: String,
    pub target: String,
    pub author: String,
    pub permission: String,
    pub open: bool,
    pub locked: bool,
    pub threads: Vec<Thread>,
    pub general: Vec<Message>,
    pub reviews: Vec<Message>,
}
impl Discussion {
    pub fn text(&self, unresolved: bool) -> String {
        self.with_replies(unresolved, None)
    }
    pub fn with_replies(&self, unresolved: bool, work: Option<&crate::session::Work>) -> String {
        self.with_dividers(unresolved, work, "")
    }
    pub fn with_dividers(
        &self,
        unresolved: bool,
        work: Option<&crate::session::Work>,
        divider: &str,
    ) -> String {
        let mut replies = std::collections::BTreeMap::<&str, String>::new();
        if let Some(w) = work {
            for (i, item) in w.items.iter().enumerate() {
                if let Some(Link::Reply(id)) = &item.link
                    && !w.published(i + 1)
                    && item.destination == crate::annotation::Destination::Comment
                    && item.placement.is_none()
                {
                    replies.entry(id).or_default().push_str(&format!(
                        "{divider}\nUnpublished reply / item {}\n{}\n",
                        i + 1,
                        item.text
                    ));
                }
            }
        }
        let host = if self.node.starts_with("gid://gitlab/") {
            "gitlab.com"
        } else {
            "github.com"
        };
        let mut out = format!(
            "{host} / @{} / {} thread{}\n",
            self.login,
            self.threads.len(),
            if self.threads.len() == 1 { "" } else { "s" }
        );
        for (i, t) in self.threads.iter().enumerate() {
            let drafts = replies.remove(t.id.as_str()).unwrap_or_default();
            if unresolved && t.is_resolved {
                continue;
            }
            let location = if t.path.is_empty() {
                "General".into()
            } else {
                format!(
                    "{} {} {}-{}",
                    t.path,
                    t.diff_side,
                    t.start_line
                        .or(t.original_start_line)
                        .or(t.line)
                        .or(t.original_line)
                        .unwrap_or_default(),
                    t.line.or(t.original_line).unwrap_or_default()
                )
            };
            out += &format!(
                "\nThread {} / {location} / {}{}\n",
                i + 1,
                if t.is_resolved {
                    "Resolved"
                } else {
                    "Unresolved"
                },
                if t.is_outdated { " / Outdated" } else { "" }
            );
            if let Some(m) = t.messages.first() {
                out += m.diff_hunk.as_deref().unwrap_or_default();
                out += "\n"
            }
            for (j, m) in t.messages.iter().enumerate() {
                if j > 0 && !divider.is_empty() {
                    out += divider;
                    out += "\n";
                }
                out += &m.text(&format!("{}.{}", i + 1, j + 1))
            }
            out += &drafts;
        }
        for text in replies.values() {
            out += "\nThread unavailable";
            if !divider.is_empty() {
                out += "\n";
            }
            out += text;
        }
        out += &self.other_feedback(unresolved);
        out
    }
    pub fn other_feedback(&self, unresolved: bool) -> String {
        let mut out = String::new();
        if self.drafts_unknown {
            out += "\nPrivate drafts unavailable / check GitLab access before submission\n";
        }
        if !self.pending.is_empty() {
            out += if self.node.starts_with("gid://gitlab/") {
                "\nPrivate GitLab drafts / import copies locally only\n"
            } else {
                "\nPending on GitHub / submission blocked / Import pending draft copies locally only\n"
            };
            for (i, m) in self.pending.iter().enumerate() {
                out += &m.text(&format!("Pending {}", i + 1))
            }
        }
        if !unresolved {
            for (kind, list) in [("General", &self.general), ("Review", &self.reviews)] {
                for (i, m) in list.iter().enumerate() {
                    out += &m.text(&format!("{kind} {}", i + 1))
                }
            }
        }
        out
    }
}
impl Message {
    pub fn text(&self, label: &str) -> String {
        format!(
            "{label} @{} / {}{}\n{}\n{}\n",
            self.author.as_ref().map_or("deleted", |a| &a.login),
            [
                &self.author_association[..],
                self.state.as_deref().unwrap_or("")
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(|s| format!("{s} / "))
            .collect::<String>(),
            self.created_at,
            self.body,
            self.url
        )
    }
}
#[test]
fn outdated_threads_keep_their_distinct_origins() {
    let mut d = Discussion::default();
    d.pending.push(Message::default());
    assert!(d.text(false).contains("Pending on GitHub"));
    for id in ["a", "b"] {
        d.threads.push(Thread {
            id: id.into(),
            path: "old.rs".into(),
            original_line: Some(9),
            is_outdated: true,
            is_resolved: id == "b",
            messages: vec![Message {
                body: format!("reply {id}"),
                ..Default::default()
            }],
            ..Default::default()
        })
    }
    assert!(d.text(false).contains("Thread 2"));
    assert!(d.text(true).contains("Outdated"));
    assert!(!d.text(true).contains("reply b"));
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    Imported(String),
    Reply(String),
}
impl Thread {
    pub fn reply(&self, head: &str) -> Result<crate::annotation::Item, &'static str> {
        use crate::{annotation::*, source::Side};
        if !self.viewer_can_reply || self.is_resolved || self.is_outdated {
            return Err("Thread resolved, outdated or unavailable / refresh discussions");
        }
        Ok(Item {
            link: Some(Link::Reply(self.id.clone())),
            text: String::new(),
            destination: Destination::Comment,
            original: Location {
                path: self.path.clone(),
                first: self.start_line.or(self.line).unwrap_or_default(),
                last: self.line.unwrap_or_default(),
                revision: Some(head.into()),
                side: if self.diff_side == "LEFT" {
                    Side::Before
                } else {
                    Side::After
                },
                source: String::new(),
            },
            placement: None,
            replacement: None,
            copied_from: None,
        })
    }
}
#[test]
fn reply_uses_thread_identity_across_reordering() {
    let mut t = Thread {
        id: "thread-a".into(),
        viewer_can_reply: true,
        ..Default::default()
    };
    let draft = t.reply("rev").unwrap();
    t.id = "thread-b".into();
    assert_ne!(draft.link, t.reply("rev").unwrap().link);
    t.is_resolved = true;
    assert!(t.reply("rev").is_err());
}
