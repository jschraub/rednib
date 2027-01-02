//! Read-only GitLab.com project inbox. Every page includes its own viewer.
use crate::github::{Failure, name};
use rednib_core::inbox::{MergePermissions, Pull};
use serde::Deserialize;
mod dependencies;
mod diff;
mod discussions;
pub use dependencies::dependencies;
pub use discussions::discussion;
mod monitor;
pub mod positions;
mod source;
pub mod submission;
pub use diff::comparison;
pub use monitor::{monitored, project_inbox};
pub use source::source;
use std::{
    collections::HashSet,
    io::Write,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

pub fn project(path: &str) -> bool {
    path.contains('/') && path.len() <= 1024 && path.split('/').all(name)
}

pub fn parse_url(url: &str) -> Option<(String, u64)> {
    let path = url.strip_prefix("https://gitlab.com/")?;
    let (path, iid) = path
        .strip_suffix('/')
        .unwrap_or(path)
        .rsplit_once("/-/merge_requests/")?;
    if !project(path) || !iid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((path.into(), number(iid).ok()?))
}

#[derive(Deserialize)]
struct User {
    username: String,
}
#[derive(Deserialize)]
struct People {
    nodes: Vec<User>,
}
#[derive(Deserialize)]
struct Pipeline {
    status: String,
}
#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}
#[derive(Deserialize)]
struct Label {
    title: String,
}
#[derive(Deserialize)]
struct Todo {
    action: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Merge {
    state: String,
    id: String,
    iid: String,
    title: String,
    description: Option<String>,
    draft: bool,
    created_at: String,
    updated_at: String,
    source_branch: String,
    target_branch: String,
    diff_head_sha: Option<String>,
    diff_refs: Option<diff::Refs>,
    author: Option<User>,
    reviewers: People,
    assignees: People,
    head_pipeline: Option<Pipeline>,
    conflicts: Option<bool>,
    user_discussions_count: Option<u64>,
    labels: Option<Nodes<Label>>,
    current_user_todos: Option<Nodes<Todo>>,
    approved: Option<bool>,
    user_permissions: Option<MergePermissions>,
}
#[derive(Deserialize)]
struct Viewer {
    id: String,
    username: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Requests {
    nodes: Vec<Merge>,
    page_info: PageInfo,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    id: String,
    full_path: String,
    merge_requests: Requests,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    current_user: Option<Viewer>,
    project: Option<Project>,
}
#[derive(Deserialize)]
struct Response {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<serde_json::Value>,
}

fn number(value: &str) -> Result<u64, Failure> {
    value
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Failure::Invalid)
}
fn id(value: &str, kind: &str) -> Result<u64, Failure> {
    number(
        value
            .strip_prefix(&format!("gid://gitlab/{kind}/"))
            .ok_or(Failure::Invalid)?,
    )
}

fn page(
    cli: Command,
    path: &str,
    cursor: Option<&str>,
    target: Option<u64>,
) -> Result<Response, Failure> {
    let body = serde_json::json!({
        "query": include_str!("gitlab.graphql"),
        "variables": {
            "project": path,
            "after": cursor,
            "iids": target.map(|n| [n.to_string()]),
            "state": if target.is_some() { "all" } else { "opened" }
        }
    });
    graphql(cli, body)
}

fn graphql<T: serde::de::DeserializeOwned>(
    mut cli: Command,
    body: serde_json::Value,
) -> Result<T, Failure> {
    let mut child = cli
        .current_dir("/")
        .args(["api", "--hostname", "gitlab.com", "graphql", "--input", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Failure::MissingTool)?;
    let write = child
        .stdin
        .take()
        .unwrap()
        .write_all(body.to_string().as_bytes());
    let result = child.wait_with_output().map_err(|_| Failure::Offline)?;
    if !result.status.success() {
        let reason = String::from_utf8_lossy(&result.stderr);
        return Err(if reason.contains("401") {
            Failure::Rejected
        } else if reason.contains("429") {
            Failure::Limited
        } else if reason.contains("403") || reason.contains("404") {
            Failure::Denied
        } else {
            Failure::Offline
        });
    }
    write.map_err(|_| Failure::Invalid)?;
    serde_json::from_slice(&result.stdout).map_err(|_| Failure::Invalid)
}

pub fn inbox(
    login: &str,
    uid: Option<u64>,
    path: &str,
    target: Option<u64>,
    token_env: Option<&str>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<Pull>), Failure> {
    read_inbox(login, uid, path, target, token_env, stop, || {
        Command::new("glab")
    })
}

fn read_inbox(
    login: &str,
    uid: Option<u64>,
    path: &str,
    target: Option<u64>,
    token_env: Option<&str>,
    stop: &AtomicBool,
    command: impl Fn() -> Command,
) -> Result<(u64, Vec<Pull>), Failure> {
    let result = collect(login, uid, path, stop, |cursor| {
        page(authenticated(command(), token_env)?, path, cursor, target)
    })?;
    match (target, result.1.as_slice()) {
        (Some(_), []) => Err(Failure::Denied),
        (Some(n), [mr]) if mr.number == n => Ok(result),
        (None, rows) if rows.iter().all(|p| p.outcome.is_none()) => Ok(result),
        _ => Err(Failure::Invalid),
    }
}

fn authenticated(mut cli: Command, token_env: Option<&str>) -> Result<Command, Failure> {
    let token = token_env
        .map(|key| {
            std::env::var(key)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .ok_or(Failure::Credentials)
        })
        .transpose()?;
    cli.env_clear().envs(std::env::vars_os().filter(|(key, _)| {
        matches!(
            key.to_str(),
            Some(
                "HOME"
                    | "PATH"
                    | "GLAB_CONFIG_DIR"
                    | "XDG_CONFIG_HOME"
                    | "XDG_DATA_HOME"
                    | "XDG_RUNTIME_DIR"
                    | "DBUS_SESSION_BUS_ADDRESS"
            )
        )
    }));
    if let Some(value) = &token {
        cli.env("GITLAB_TOKEN", value);
    }
    Ok(cli)
}

pub fn check_login(login: &str) -> Result<(), Failure> {
    let response: Response = graphql(
        authenticated(Command::new("glab"), None)?,
        serde_json::json!({"query":"query RedNibAccount { currentUser { id username } }"}),
    )?;
    if !response.errors.is_empty() {
        return Err(Failure::Invalid);
    }
    verified(
        response.data.and_then(|data| data.current_user),
        login,
        &mut None,
    )
    .map(|_| ())
}

fn verified(viewer: Option<Viewer>, login: &str, uid: &mut Option<u64>) -> Result<u64, Failure> {
    let viewer = viewer.ok_or(Failure::Rejected)?;
    let user = id(&viewer.id, "User")?;
    if !viewer.username.eq_ignore_ascii_case(login) || *uid.get_or_insert(user) != user {
        return Err(Failure::Mismatch);
    }
    Ok(user)
}

fn collect(
    login: &str,
    mut uid: Option<u64>,
    path: &str,
    stop: &AtomicBool,
    mut read: impl FnMut(Option<&str>) -> Result<Response, Failure>,
) -> Result<(u64, Vec<Pull>), Failure> {
    if !name(login) || !project(path) {
        return Err(Failure::Invalid);
    }
    let mut cursor = None;
    let mut cursors = HashSet::new();
    let mut repo = None;
    let mut ids = HashSet::new();
    let mut numbers = HashSet::new();
    let mut pulls = Vec::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Failure::Offline);
        }
        let response = read(cursor.as_deref())?;
        if !response.errors.is_empty() {
            return Err(Failure::Invalid);
        }
        let data = response.data.ok_or(Failure::Invalid)?;
        let user = verified(data.current_user, login, &mut uid)?;
        let project = data.project.ok_or(Failure::Denied)?;
        let repo_id = id(&project.id, "Project")?;
        if !project.full_path.eq_ignore_ascii_case(path) || *repo.get_or_insert(repo_id) != repo_id
        {
            return Err(Failure::Mismatch);
        }
        let requests = project.merge_requests;
        let includes = |people: People| {
            people
                .nodes
                .iter()
                .any(|u| u.username.eq_ignore_ascii_case(login))
        };
        for mr in requests.nodes {
            let id = id(&mr.id, "MergeRequest")?;
            let number = number(&mr.iid)?;
            if !ids.insert(id) || !numbers.insert(number) {
                return Err(Failure::Invalid);
            }
            pulls.push(Pull {
                outcome: match mr.state.as_str() {
                    "opened" => None,
                    "merged" | "closed" | "locked" => Some(mr.state),
                    _ => return Err(Failure::Invalid),
                },
                id,
                number,
                repo_id,
                repo: path.into(),
                title: mr.title,
                body: mr.description.unwrap_or_default(),
                author: mr.author.map_or_else(|| "unknown".into(), |a| a.username),
                draft: mr.draft,
                created: mr.created_at,
                updated: mr.updated_at,
                revision: mr.diff_head_sha.unwrap_or_default(),
                target_revision: mr
                    .diff_refs
                    .as_ref()
                    .map_or(String::new(), |r| r.start_sha.clone()),
                base_revision: mr.diff_refs.map_or(String::new(), |r| r.base_sha),
                source: mr.source_branch,
                target: mr.target_branch,
                direct: includes(mr.reviewers),
                assigned: includes(mr.assignees),
                conflicts: mr.conflicts,
                discussions: mr.user_discussions_count,
                labels: mr
                    .labels
                    .into_iter()
                    .flat_map(|l| l.nodes)
                    .map(|l| l.title)
                    .collect(),
                attention: mr
                    .current_user_todos
                    .is_some_and(|todos| {
                        todos.nodes.iter().any(|t| {
                            matches!(t.action.as_str(), "mentioned" | "directly_addressed")
                        })
                    })
                    .then(|| "mention".into()),
                status: mr
                    .approved
                    .map(|yes| if yes { "Approved" } else { "Not approved" }.into()),
                ci: mr.head_pipeline.map(|p| p.status),
                gitlab: Some(mr.user_permissions.unwrap_or_default()),
                ..Default::default()
            });
        }
        if !requests.page_info.has_next_page {
            return Ok((user, pulls));
        }
        let next = requests
            .page_info
            .end_cursor
            .filter(|s| !s.is_empty() && cursors.insert(s.clone()))
            .ok_or(Failure::Invalid)?;
        cursor = Some(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    const PATH: &str = "team/sub/api";
    fn fixture(n: u64, more: bool) -> Value {
        json!({"data":{
            "currentUser":{"id":"gid://gitlab/User/7","username":"Sam"},
            "project":{"id":"gid://gitlab/Project/8","fullPath":PATH,"mergeRequests":{
                "pageInfo":{"hasNextPage":more,"endCursor":"cursor"},
                "nodes":[{"id":format!("gid://gitlab/MergeRequest/{}",100+n),"iid":n.to_string(),
                    "title":"Check input","state":"opened","draft":true,"sourceBranch":"fix","targetBranch":"main",
                    "createdAt":"2026-11-01T12:00:00Z","updatedAt":"2026-11-02T12:00:00Z",
                    "reviewers":{"nodes":[{"username":"sam"}]},"assignees":{"nodes":[]},
                    "author":{"username":"ren"},"approved":false,"headPipeline":{"status":"RUNNING"},
                    "userPermissions":{"canApprove":false,"createNote":true}
                }]
            }}
        }})
    }
    fn parse(v: Value) -> Result<Response, Failure> {
        Ok(serde_json::from_value(v).unwrap())
    }
    #[test]
    fn all_pages_belong_to_one_viewer_and_project() {
        let mut count = 0;
        let (uid, rows) = collect("sam", None, PATH, &AtomicBool::new(false), |cursor| {
            count += 1;
            match cursor {
                None => parse(fixture(1, true)),
                Some(cursor) => {
                    assert_eq!(cursor, "cursor");
                    let mut v = fixture(2, false);
                    let m = &mut v["data"]["project"]["mergeRequests"]["nodes"][0];
                    for key in ["userPermissions", "headPipeline", "author", "approved"] {
                        m[key] = Value::Null
                    }
                    parse(v)
                }
            }
        })
        .unwrap();
        assert_eq!((uid, count, rows.len()), (7, 2, 2));
        let p = &rows[0];
        assert_eq!(
            (p.id, p.repo_id, p.number, p.repo.as_str()),
            (101, 8, 1, PATH)
        );
        assert!(p.draft && p.direct && !p.assigned);
        assert_eq!(p.ci.as_deref(), Some("RUNNING"));
        assert_eq!(p.status.as_deref(), Some("Not approved"));
        assert_eq!(p.gitlab.unwrap().can_approve, Some(false));
        assert_eq!(p.gitlab.unwrap().create_note, Some(true));
        assert_eq!(rows[1].gitlab, Some(MergePermissions::default()));
        assert!(rows[1].status.is_none() && rows[1].ci.is_none());
        assert_eq!(rows[1].author, "unknown");
    }
    #[test]
    fn pending_mentions_and_review_requests_use_shared_attention_rules() {
        use rednib_core::{
            alerts::{Event, changes},
            inbox::Rules,
        };
        let mut page = fixture(1, false);
        let mr = &mut page["data"]["project"]["mergeRequests"]["nodes"][0];
        mr["currentUserTodos"] =
            json!({"nodes":[{"action":"marked"},{"action":"directly_addressed"}]});
        mr["labels"] = json!({"nodes":[{"title":"backend"}]});
        mr["conflicts"] = json!(true);
        mr["userDiscussionsCount"] = json!(3);
        mr["diffRefs"] =
            json!({"baseSha":"a".repeat(40),"startSha":"b".repeat(40),"headSha":"c".repeat(40)});
        mr["assignees"] = json!({"nodes":[{"username":"Sam"}]});
        let (_, rows) = collect("sam", None, PATH, &AtomicBool::new(false), |_| {
            parse(page.clone())
        })
        .unwrap();
        let new = &rows[0];
        assert_eq!((new.discussions, new.conflicts), (Some(3), Some(true)));
        assert_eq!(new.labels, ["backend"]);
        assert_eq!(new.target_revision, "b".repeat(40));
        assert_eq!(new.base_revision, "a".repeat(40));
        let mut old = new.clone();
        old.direct = false;
        old.attention = None;
        assert_eq!(
            changes(Some(&old), new),
            [Event::RequestedAgain, Event::Mention]
        );
        assert!(changes(Some(new), new).is_empty());
        let rules: Rules =
            serde_json::from_value(json!({"modes":{"direct":"both","assigned":"ready"}})).unwrap();
        assert_eq!(rules.reasons(new, "sam"), ["Direct request"]);
        old.draft = false;
        assert_eq!(rules.reasons(&old, "sam").len(), 1);
    }
    #[test]
    fn invalid_or_partial_pages_never_return_a_snapshot() {
        for path in ["api", "team//api", "../api", "team/a?x", "team/a%2Fb"] {
            assert_eq!(
                collect("sam", None, path, &AtomicBool::new(false), |_| panic!()),
                Err(Failure::Invalid)
            );
        }
        assert_eq!(
            collect("sam", None, PATH, &AtomicBool::new(true), |_| panic!()),
            Err(Failure::Offline)
        );
        for (field, value, error) in [
            (
                "/data/currentUser/id",
                json!("gid://gitlab/User/9"),
                Failure::Mismatch,
            ),
            (
                "/data/currentUser/username",
                json!("other"),
                Failure::Mismatch,
            ),
            ("/data/currentUser", Value::Null, Failure::Rejected),
            ("/data/project", Value::Null, Failure::Denied),
            (
                "/data/project/id",
                json!("gid://gitlab/Project/4"),
                Failure::Mismatch,
            ),
            (
                "/data/project/fullPath",
                json!("other/api"),
                Failure::Mismatch,
            ),
            (
                "/data/project/mergeRequests/nodes/0/id",
                json!("gid://gitlab/User/1"),
                Failure::Invalid,
            ),
            (
                "/data/project/mergeRequests/nodes/0/iid",
                json!("1"),
                Failure::Invalid,
            ),
            (
                "/data/project/mergeRequests/pageInfo/hasNextPage",
                json!(true),
                Failure::Invalid,
            ),
            ("/data", Value::Null, Failure::Invalid),
        ] {
            let result = collect("sam", None, PATH, &AtomicBool::new(false), |cursor| {
                if cursor.is_none() {
                    return parse(fixture(1, true));
                }
                let mut v = fixture(2, false);
                *v.pointer_mut(field).unwrap() = value.clone();
                parse(v)
            });
            assert_eq!(result, Err(error), "{field}");
        }
        assert_eq!(
            collect("sam", Some(6), PATH, &AtomicBool::new(false), |_| parse(
                fixture(1, false)
            )),
            Err(Failure::Mismatch)
        );
        assert_eq!(
            collect("sam", None, PATH, &AtomicBool::new(false), |_| parse(
                json!({"errors":[{"message":"private"}]})
            )),
            Err(Failure::Invalid)
        );
        assert_eq!(
            collect("sam", None, PATH, &AtomicBool::new(false), |c| {
                if c.is_none() {
                    parse(fixture(1, true))
                } else {
                    Err(Failure::Limited)
                }
            }),
            Err(Failure::Limited)
        );
    }
    #[test]
    fn cli_reads_only_a_fixed_query_and_never_surfaces_raw_errors() {
        let fake = |script: &str| {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", script, "glab"]);
            c
        };
        let response=page(fake(r#"[ "$*" = "api --hostname gitlab.com graphql --input -" ] && grep -q 'query RedNibInbox' && echo '{"data":null}'"#),PATH,None,None).unwrap();
        assert!(response.data.is_none());
        for (status, error) in [
            (401, Failure::Rejected),
            (403, Failure::Denied),
            (429, Failure::Limited),
            (503, Failure::Offline),
        ] {
            assert_eq!(
                page(
                    fake(&format!(
                        "cat >/dev/null; echo private-{status} >&2; exit 1"
                    )),
                    PATH,
                    None,
                    None
                )
                .err(),
                Some(error)
            );
        }
        assert_eq!(
            page(Command::new("/missing/glab"), PATH, None, None).err(),
            Some(Failure::MissingTool)
        );
        assert_eq!(
            page(fake("cat >/dev/null; echo private"), PATH, None, None).err(),
            Some(Failure::Invalid)
        );
        assert_eq!(
            inbox(
                "sam",
                None,
                PATH,
                None,
                Some("REDNIB_MISSING_TOKEN_TEST"),
                &AtomicBool::new(false)
            ),
            Err(Failure::Credentials)
        );
        for (env, check) in [
            (Some("HOME"), r#"[ "$GITLAB_TOKEN" = "$HOME" ]"#),
            (None, r#"[ -z "$GITLAB_TOKEN" ]"#),
        ] {
            let script = format!("cat >/dev/null; {check} && echo '{}'", fixture(1, false));
            let (user, rows) = read_inbox(
                "sam",
                None,
                PATH,
                None,
                env,
                &AtomicBool::new(false),
                || fake(&script),
            )
            .unwrap();
            assert_eq!((user, rows.len()), (7, 1));
        }
    }
    #[test]
    fn links_request_only_the_expected_iid() {
        assert_eq!(
            parse_url("https://gitlab.com/team/sub/api/-/merge_requests/12/"),
            Some((PATH.into(), 12))
        );
        for bad in [
            "https://gitlab.com.evil/team/api/-/merge_requests/12",
            "https://gitlab.com/a/../api/-/merge_requests/1",
            "https://gitlab.com/team/api/-/merge_requests/+1",
            "https://gitlab.com/team/api/-/merge_requests/0",
            "https://gitlab.com/team/api/-/merge_requests/1?x",
            "https://gitlab.com/team/api",
        ] {
            assert_eq!(parse_url(bad), None)
        }
        let read = |value: &Value| {
            read_inbox(
                "sam",
                Some(7),
                PATH,
                Some(12),
                None,
                &AtomicBool::new(false),
                || {
                    let mut c = Command::new("/bin/sh");
                    c.arg("-c").arg(format!(
                        r#"grep -F '"iids":["12"]' | grep -Fq '"state":"all"' && echo '{value}'"#
                    ));
                    c
                },
            )
        };
        let mut v = fixture(12, false);
        let nodes = "/data/project/mergeRequests/nodes";
        v.pointer_mut(nodes).unwrap()[0]["state"] = json!("merged");
        assert_eq!(read(&v).unwrap().1[0].outcome.as_deref(), Some("merged"));
        assert_eq!(read(&fixture(13, false)), Err(Failure::Invalid));
        v.pointer_mut(nodes).unwrap()[0]["state"] = json!("unexpected");
        assert_eq!(read(&v), Err(Failure::Invalid));
        *v.pointer_mut(nodes).unwrap() = json!([]);
        assert_eq!(read(&v), Err(Failure::Denied));
    }
}
