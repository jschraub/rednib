use rednib_app::Inbox;
pub mod cache;
pub mod config;
pub mod github;
pub mod gitlab;
pub mod hosts;
pub mod managed;
pub mod notify;
pub mod settings;
pub mod submission;
pub mod workspaces;
use rednib_core::{Change, Diff};

pub struct Demo;
impl Demo {
    fn patches(project: &str, title: &str, id: u64, excerpt: &str) -> [(String, String); 2] {
        [
            (
                format!("src/{project}.rs"),
                format!(
                    "@@ -12,3 +12,4 @@\n     // Prepare the next step\n+    {excerpt}\n     update();\n }}"
                ),
            ),
            (
                "CHANGELOG.md".into(),
                format!("@@ -1,3 +1,3 @@\n # Unreleased\n \n-- No changes yet\n+- {title} (#{id})"),
            ),
        ]
    }
    pub fn pinned(change: &Change) -> Option<Change> {
        use rednib_core::comparison::{Comparison, Patch, Pins};
        let mut fixture = Demo.changes().into_iter().find(|c| {
            c.id == change.id && c.project == change.project && c.files == change.files
        })?;
        let pin: rednib_core::comparison::Commit =
            format!("{:040x}", fixture.id).try_into().ok()?;
        let files = Self::patches(
            &fixture.project,
            &fixture.title,
            fixture.id,
            &fixture.excerpt,
        )
        .into_iter()
        .map(|(filename, patch)| Patch {
            filename,
            previous_filename: None,
            status: "modified".into(),
            additions: None,
            deletions: None,
            patch: Some(patch),
        })
        .collect();
        fixture.comparison = Some(Comparison {
            pins: Pins {
                base: pin.clone(),
                target: pin.clone(),
                head: pin,
            },
            files,
            truncated: false,
        });
        Some(fixture)
    }
}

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
                pinned: false,
                inbox_row: None,
                comparison: None,
                target: "main".into(),
                number: Some(id),
                tree_revision: None,
                id,
                title: title.into(),
                project: project.into(),
                status: status.into(),
                description: description.into(),
                excerpt: excerpt.into(),
                files: Self::patches(project, title, id, excerpt)
                    .into_iter()
                    .map(|(path, text)| Diff::parse(path, &text))
                    .collect(),
            },
        )
        .collect()
    }
}

pub mod backup;
pub mod compose;
pub mod export;
pub mod repository;
pub mod sessions;
pub mod storage;

pub mod strategy;

pub mod offline;

mod worktree;
