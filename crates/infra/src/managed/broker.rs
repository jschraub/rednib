//! A broker is bound to a single approval. Requests cannot select a workspace,
//! checkout, remote, account or arbitrary Git argument.
use crate::repository::{Store, git};
use rednib_core::{
    Change,
    comparison::Commit,
    context::{Approval, Material, permitted},
};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Read {
    File { path: String },
    List { directory: String },
    Search { query: String },
    Diff { path: String },
    History { path: String },
    Commit { path: String, id: Commit },
    Context { index: usize },
}

pub struct Broker<'a> {
    store: Store,
    approval: &'a Approval,
    material: &'a [Material],
    revision: &'a Commit,
}
const LIMIT: u64 = 256 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

impl<'a> Broker<'a> {
    pub fn open(
        root: &Path,
        workspace: &str,
        login: &str,
        source: &'a Change,
        approval: &'a Approval,
    ) -> Result<Self> {
        let material = approval.material(workspace, source)?;
        let store =
            Store::new(root, workspace, login, &source.project).map_err(|_| "Invalid store")?;
        let revision = &source
            .comparison
            .as_ref()
            .ok_or("Unpinned source")?
            .pins
            .head;
        Ok(Self {
            store,
            approval,
            material,
            revision,
        })
    }
    fn file(&self, path: &str) -> Result<()> {
        if permitted(path) && self.approval.files().iter().any(|s| s == path) {
            Ok(())
        } else {
            Err("Path outside approved scope")
        }
    }
    fn text(&self, path: &str) -> Result<String> {
        self.file(path)?;
        let bytes = self
            .store
            .read(self.revision, path, LIMIT)
            .map_err(|_| "Pinned blob missing or over limit")?;
        if bytes.contains(&0) {
            return Err("Binary content omitted");
        }
        String::from_utf8(bytes).map_err(|_| "Unsupported encoding")
    }
    fn history(&self, path: &str) -> Result<Vec<String>> {
        self.file(path)?;
        if !self.approval.allows_history() {
            return Err("History not approved");
        }
        let dir = self.store.current().map_err(|_| "No local history")?;
        let out = git(&dir)
            .args([
                "--literal-pathspecs",
                "log",
                "-n",
                "50",
                "--format=%H",
                self.revision.id(),
                "--",
                path,
            ])
            .output()
            .map_err(|_| "History unavailable")?;
        if !out.status.success() {
            return Err("History unavailable");
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(String::from)
            .collect())
    }
    pub fn request(&self, request: &str) -> Result<String> {
        if request.len() > 4096 {
            return Err("Request exceeds limit");
        }
        let op: Read = serde_json::from_str(request).map_err(|_| "Unsupported operation")?;
        let response = match op {
            Read::File { path } => self.text(&path)?,
            Read::Diff { path } => self
                .approval
                .patch(&path)
                .ok_or("No approved patch")?
                .to_owned(),
            Read::List { directory } => {
                let prefix = if directory.is_empty() {
                    directory
                } else if permitted(&directory) {
                    format!("{directory}/")
                } else {
                    return Err("Invalid directory");
                };
                self.approval
                    .files()
                    .iter()
                    .filter_map(|path| path.strip_prefix(&prefix))
                    .map(|path| path.split_once('/').map_or(path, |p| p.0))
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            Read::Search { query } => {
                if self.approval.files().is_empty() {
                    return Err("No approved source files");
                }
                if query.trim().is_empty() {
                    return Err("Empty search");
                }
                let mut output = String::new();
                for path in self.approval.files() {
                    let text = self.text(path)?;
                    for (i, line) in text.lines().enumerate() {
                        if line.contains(&query) {
                            output.push_str(&format!("{path}:{}:{line}\n", i + 1));
                            if output.len() > LIMIT as usize {
                                return Err("Narrow search / result exceeds limit");
                            }
                        }
                    }
                }
                output
            }
            Read::History { path } => self.history(&path)?.join("\n"),
            Read::Commit { path, id } => {
                if !self.history(&path)?.iter().any(|v| v == id.id()) {
                    return Err("Unapproved commit");
                }
                let dir = self.store.current().map_err(|_| "No local history")?;
                let output = git(&dir)
                    .args(["show", "--no-patch", "--format=%H %ct", id.id(), "--"])
                    .output()
                    .map_err(|_| "Commit unavailable")?;
                if !output.status.success() {
                    return Err("Commit unavailable");
                }
                String::from_utf8_lossy(&output.stdout).into_owned()
            }
            Read::Context { index } => self
                .material
                .get(index)
                .ok_or("Unapproved context")?
                .text
                .clone(),
        };
        if response.len() > LIMIT as usize {
            return Err("Result exceeds limit");
        }
        Ok(response)
    }

    /// One bounded request per connection. The sandbox receives only its own socket.
    pub fn serve_one(&self, mut stream: std::os::unix::net::UnixStream) -> std::io::Result<()> {
        use std::io::{BufRead, BufReader, Read, Write};
        let timeout = Some(std::time::Duration::from_secs(2));
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)?;
        let mut line = String::new();
        BufReader::new((&stream).take(4098)).read_line(&mut line)?;
        let response = match line
            .strip_suffix('\n')
            .ok_or("Incomplete request")
            .and_then(|s| self.request(s))
        {
            Ok(text) => serde_json::json!({"text":text}),
            Err(reason) => serde_json::json!({"error":reason}),
        };
        serde_json::to_writer(&stream, &response)?;
        stream.write_all(b"\n")
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::repository::{Stop, tests::fixture};
    use rednib_core::{
        comparison::{Comparison, Patch},
        context::Preview,
    };

    pub(crate) fn setup() -> (tempfile::TempDir, Change, Preview) {
        let (root, dev, store, pins) = fixture();
        assert!(
            git(&dev)
                .args(["remote", "add", "origin", "git@github.com:org/ui.git"])
                .status()
                .unwrap()
                .success()
        );
        store.seed(&pins, &dev, &Stop::default()).unwrap();
        std::fs::write(dev.join("file"), "moved").unwrap();
        assert!(
            git(&dev)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-am",
                    "moved"
                ])
                .status()
                .unwrap()
                .success()
        );
        let patch = |path: &str, text: &str| Patch {
            filename: path.into(),
            patch: Some(text.into()),
            status: "modified".into(),
            previous_filename: None,
            additions: None,
            deletions: None,
        };
        let change = Change {
            id: 1,
            project: "org/ui".into(),
            title: "selected host text".into(),
            comparison: Some(Comparison {
                pins,
                truncated: false,
                files: vec![
                    patch("file", "+selected_source"),
                    patch(".env", "NEVER_RELEASE"),
                ],
            }),
            ..Default::default()
        };
        let preview = Preview::new("work", &change, &Default::default(), &Default::default());
        (root, change, preview)
    }
    pub(crate) fn grant(preview: &mut Preview, label: &str) {
        preview
            .choices
            .iter_mut()
            .find(|v| v.material.label == label)
            .unwrap()
            .toggle()
            .unwrap();
    }

    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "requires Linux user namespaces, Bubblewrap, Python and installed OpenCode v2"]
    fn standalone_read_broker() {
        use std::{
            os::unix::net::UnixListener,
            time::{Duration, Instant},
        };
        let (root, change, mut preview) = setup();
        grant(&mut preview, "Read pinned file / file");
        let approval = preview.approve().unwrap();
        let broker = Broker::open(root.path(), "work", "sam", &change, &approval).unwrap();
        let socket = root.path().join("broker");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut child = crate::managed::sandbox::isolated_command()
            .arg("--ro-bind")
            .arg(&socket)
            .args(["/broker", "--ro-bind"])
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../checks/isolated_provider.py"
            ))
            .args([
                "/provider.py",
                "--",
                "/usr/bin/python3",
                "-I",
                "/provider.py",
            ])
            .arg(root.path())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .unwrap();
        use std::io::{BufRead, BufReader};
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "isolated");
        serde_json::to_writer(
            child.stdin.take().unwrap(),
            approval.material("work", &change).unwrap(),
        )
        .unwrap();
        std::thread::scope(|scope| {
            let approved = &approval;
            let reader = scope.spawn(move || {
                let mut stream = super::super::results::Stream::new(approved);
                let mut saw_read = false;
                stream.receive(out.lines(), |report| {
                    if report.tools.reads > 0 && report.tools.failed == 0 {
                        saw_read = true
                    }
                });
                (stream, saw_read)
            });
            let until = Instant::now() + Duration::from_secs(45);
            let mut count = 0;
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert!(status.success());
                    break;
                }
                if Instant::now() > until {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("broker timeout")
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        broker.serve_one(stream).unwrap();
                        count += 1;
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(err) => panic!("{err}"),
                }
            }
            assert_eq!(count, 2);
            let (stream, saw_read) = reader.join().unwrap();
            let report = stream.finish(true);
            assert!(saw_read);
            assert_eq!(report.tools.reads, 1);
            assert_eq!(report.tools.failed, 1);
            assert_eq!(report.status, rednib_core::findings::Status::Empty);
        });
    }
    #[test]
    fn different_approvals_cannot_share_permissions_or_follow_a_moving_branch() {
        let (root, mut change, mut preview) = setup();
        let limited = preview.approve().unwrap();
        grant(&mut preview, "History");
        grant(&mut preview, "Read pinned file / file");
        grant(&mut preview, "Diff / file");
        let full = preview.approve().unwrap();
        change.comparison.as_mut().unwrap().files[0].patch = Some("replacement".into());
        let broker =
            |approval| Broker::open(root.path(), "work", "sam", &change, approval).unwrap();
        assert!(Broker::open(root.path(), "other", "sam", &change, &full).is_err());
        let read = r#"{"tool":"file","path":"file"}"#;
        let diff = r#"{"tool":"diff","path":"file"}"#;
        let history = r#"{"tool":"history","path":"file"}"#;
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let b = broker(&limited);
                assert!(b.request(read).is_err());
                assert!(b.request(history).is_err());
                assert_eq!(b.request(diff).unwrap(), "+selected_source");
            });
            let b = broker(&full);
            assert_eq!(b.request(read).unwrap(), "original\n");
            assert!(b.request(diff).is_err());
            assert_eq!(
                b.request(r#"{"tool":"list","directory":""}"#).unwrap(),
                "file"
            );
            assert_eq!(
                b.request(r#"{"tool":"context","index":0}"#).unwrap(),
                "selected host text"
            );
            assert_eq!(
                b.request(r#"{"tool":"search","query":"original"}"#)
                    .unwrap(),
                "file:1:original\n"
            );
            let head = change.comparison.as_ref().unwrap().pins.head.id();
            assert_eq!(b.request(history).unwrap(), head);
            assert!(
                b.request(&format!(
                    r#"{{"tool":"commit","path":"file","id":"{head}"}}"#
                ))
                .unwrap()
                .starts_with(head)
            );
            for bad in [
                r#"{"tool":"file","path":".env"}"#,
                r#"{"tool":"history","path":".env"}"#,
                r#"{"tool":"file","path":"../file"}"#,
                r#"{"tool":"file","path":"file","revision":"main"}"#,
                r#"{"tool":"shell"}"#,
                r#"{"tool":"publish"}"#,
                r#"{"tool":"write"}"#,
                r#"{"tool":"url"}"#,
            ] {
                assert!(b.request(bad).is_err());
            }
        });
    }
}
