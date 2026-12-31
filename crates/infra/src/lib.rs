use rednib_app::Inbox;
pub mod cache;
pub mod config;
pub mod github;
pub mod notify;
pub mod settings;
pub mod workspaces;
use rednib_core::{Change, Diff};

pub struct Demo;

impl Inbox for Demo {
    fn changes(&self) -> Vec<Change> {
        [
            (
                418,
                "editor",
                "Preserve the cursor when switching files",
                "Review requested",
                "Remember each file's position. Restore it when returning from another tab.",
                "let line = saved.get(path).copied().unwrap_or(0);",
            ),
            (
                407,
                "sync",
                "Retry interrupted object downloads",
                "CI pending",
                "Resume an interrupted transfer without downloading verified chunks again.",
                "let offset = verified_bytes(&chunks);",
            ),
            (
                395,
                "api",
                "Handle an empty response body",
                "Changes requested",
                "An empty response has no JSON payload. Return early before decoding.",
                "if body.is_empty() { return Ok(None); }",
            ),
            (
                384,
                "editor",
                "Keep search results in source order",
                "Draft",
                "Sort by path and line before moving focus to the first result.",
                "hits.sort_by_key(|hit| hit.position());",
            ),
            (
                378,
                "api",
                "Reuse the connection pool",
                "CI passed",
                "Share a client across requests to the same host.",
                "let client = pool.client(host);",
            ),
            (
                351,
                "sync",
                "Ignore duplicate update events",
                "New reply",
                "Keep only the first notification for a given change and revision.",
                "if !seen.insert(event.id) { continue; }",
            ),
        ]
        .into_iter()
        .map(
            |(id, project, title, status, description, excerpt)| Change {
                comparison: None,
                id,
                title: title.into(),
                project: project.into(),
                status: status.into(),
                description: description.into(),
                excerpt: excerpt.into(),
                files: vec![
                    Diff {
                        path: format!("src/{project}.rs"),
                        lines: vec![
                            "@@ -12,3 +12,4 @@".into(),
                            "     // Prepare the next step".into(),
                            format!("+    {excerpt}"),
                            "     update();".into(),
                            " }".into(),
                        ],
                    },
                    Diff {
                        path: "CHANGELOG.md".into(),
                        lines: vec![
                            "@@ -1,3 +1,3 @@".into(),
                            " # Unreleased".into(),
                            " ".into(),
                            "-- No changes yet".into(),
                            format!("+- {title} (#{id})"),
                        ],
                    },
                ],
            },
        )
        .collect()
    }
}
