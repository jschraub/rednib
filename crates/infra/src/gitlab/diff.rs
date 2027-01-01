use super::*;
use rednib_core::comparison::{Comparison, Patch, Pins};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Refs {
    pub base_sha: String,
    pub start_sha: String,
    head_sha: String,
}
#[derive(Deserialize)]
struct Response {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    current_user: Option<Viewer>,
    project: Option<Project>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    id: String,
    full_path: String,
    merge_request: Option<Version>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: String,
    iid: String,
    target_branch: String,
    diff_refs: Option<Refs>,
    diffs_overflow: bool,
    diffs: Option<Files>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Files {
    page_info: PageInfo,
    nodes: Vec<File>,
}
// GitLab GraphQL encodes the file flags as strings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    old_path: String,
    new_path: String,
    renamed_file: String,
    deleted_file: String,
    new_file: String,
    too_large: String,
    collapsed: String,
    diff: Option<String>,
}
fn flag(s: &str) -> Result<bool, Failure> {
    s.parse().map_err(|_| Failure::Invalid)
}
fn patch(f: File) -> Result<Patch, Failure> {
    for path in [&f.old_path, &f.new_path] {
        if path.chars().any(char::is_control)
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(Failure::Invalid);
        }
    }
    let status = match (
        flag(&f.renamed_file)?,
        flag(&f.deleted_file)?,
        flag(&f.new_file)?,
    ) {
        (true, false, false) => "renamed",
        (false, true, false) => "removed",
        (false, false, true) => "added",
        (false, false, false) => "modified",
        _ => return Err(Failure::Invalid),
    };
    let omitted = flag(&f.too_large)? || flag(&f.collapsed)?;
    Ok(Patch {
        previous_filename: (f.old_path != f.new_path).then_some(f.old_path),
        filename: f.new_path,
        status: status.into(),
        additions: None,
        deletions: None,
        patch: f.diff.filter(|text| !omitted && text.starts_with("@@ ")),
    })
}

pub fn comparison(
    login: &str,
    uid: u64,
    p: &Pull,
    token: Option<&str>,
    stop: &AtomicBool,
) -> Result<Comparison, Failure> {
    collect(login, uid, p, stop, |after| {
        graphql(
            authenticated(Command::new("glab"), token)?,
            serde_json::json!({
                "query":include_str!("diff.graphql"),"variables":{"project":p.repo,"iid":p.number.to_string(),"after":after}
            }),
        )
    })
}
fn collect(
    login: &str,
    uid: u64,
    p: &Pull,
    stop: &AtomicBool,
    mut read: impl FnMut(Option<&str>) -> Result<Response, Failure>,
) -> Result<Comparison, Failure> {
    let commit = |value: &str| value.to_owned().try_into().map_err(|_| Failure::Invalid);
    let pins = Pins {
        base: commit(&p.base_revision)?,
        target: commit(&p.target_revision)?,
        head: commit(&p.revision)?,
    };
    let mut cursor = None;
    let mut seen = HashSet::new();
    let mut paths = HashSet::new();
    let mut files = vec![];
    let mut truncated = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Failure::Offline);
        }
        let page = read(cursor.as_deref())?;
        if !page.errors.is_empty() {
            return Err(Failure::Invalid);
        }
        let data = page.data.ok_or(Failure::Invalid)?;
        verified(data.current_user, login, &mut Some(uid))?;
        let project = data.project.ok_or(Failure::Denied)?;
        let mr = project.merge_request.ok_or(Failure::Denied)?;
        let refs = mr.diff_refs.ok_or(Failure::Invalid)?;
        if id(&project.id, "Project")? != p.repo_id
            || !project.full_path.eq_ignore_ascii_case(&p.repo)
            || id(&mr.id, "MergeRequest")? != p.id
            || number(&mr.iid)? != p.number
            || mr.target_branch != p.target
            || refs.base_sha != p.base_revision
            || refs.start_sha != p.target_revision
            || refs.head_sha != p.revision
        {
            return Err(Failure::Mismatch);
        }
        truncated |= mr.diffs_overflow;
        let page = mr.diffs.ok_or(Failure::Denied)?;
        for f in page.nodes {
            if !paths.insert(f.new_path.clone()) {
                return Err(Failure::Invalid);
            }
            files.push(patch(f)?);
        }
        if !page.page_info.has_next_page {
            return Ok(Comparison {
                pins,
                files,
                truncated,
            });
        }
        cursor = Some(
            page.page_info
                .end_cursor
                .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                .ok_or(Failure::Invalid)?,
        );
    }
}

#[test]
fn every_page_must_match_the_inbox_version() {
    use serde_json::json;
    let mut p = Pull {
        repo_id: 1,
        id: 2,
        number: 3,
        repo: "org/ui".into(),
        target: "main".into(),
        base_revision: "a".repeat(40),
        target_revision: "b".repeat(40),
        revision: "c".repeat(40),
        ..Default::default()
    };
    let stop = AtomicBool::new(false);
    let page = json!({"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/1","fullPath":"org/ui","mergeRequest":{
        "id":"gid://gitlab/MergeRequest/2","iid":"3","targetBranch":"main","diffRefs":{"baseSha":p.base_revision,"startSha":p.target_revision,"headSha":p.revision},
        "diffsOverflow":true,"diffs":{"pageInfo":{"hasNextPage":true,"endCursor":"next"},"nodes":[{"oldPath":"old","newPath":"new","diff":"@@ -1 +1 @@\n-old\n+new","renamedFile":"true","newFile":"false","deletedFile":"false","tooLarge":"false","collapsed":"false"}]}
    }}}});
    let run = |p: &Pull, last: serde_json::Value| {
        collect("sam", 7, p, &stop, |cursor| {
            Ok(serde_json::from_value(if let Some(c) = cursor {
                assert_eq!(c, "next");
                last.clone()
            } else {
                page.clone()
            })
            .unwrap())
        })
    };
    let mut last = page.clone();
    let files = &mut last["data"]["project"]["mergeRequest"]["diffs"];
    files["pageInfo"]["hasNextPage"] = json!(false);
    let file = &mut files["nodes"][0];
    file["newPath"] = json!("old");
    file["renamedFile"] = json!("false");
    file["deletedFile"] = json!("true");
    file["collapsed"] = json!("true");
    let mut added = file.clone();
    added["newPath"] = json!("added");
    added["deletedFile"] = json!("false");
    added["newFile"] = json!("true");
    files["nodes"].as_array_mut().unwrap().push(added);
    let diff = run(&p, last.clone()).unwrap();
    assert!(diff.truncated && diff.files[1].patch.is_none());
    assert_eq!(diff.files[0].previous_filename.as_deref(), Some("old"));
    assert_eq!(diff.files[1].status, "removed");
    assert_eq!(diff.files[2].status, "added");
    assert_eq!(run(&p, page.clone()), Err(Failure::Invalid));
    for (path, value, error) in [
        ("diffRefs/headSha", "rewritten", Failure::Mismatch),
        ("diffRefs/startSha", "moved", Failure::Mismatch),
        ("targetBranch", "next", Failure::Mismatch),
        ("diffs/nodes/0/newPath", "../secret", Failure::Invalid),
        ("diffs/nodes/0/newFile", "true", Failure::Invalid),
        ("diffs/nodes/0/deletedFile", "bad", Failure::Invalid),
    ] {
        let mut bad = last.clone();
        *bad.pointer_mut(&format!("/data/project/mergeRequest/{path}"))
            .unwrap() = json!(value);
        assert_eq!(run(&p, bad), Err(error));
    }
    assert_eq!(run(&p, json!({"errors":[{}]})), Err(Failure::Invalid));
    stop.store(true, Ordering::Relaxed);
    assert_eq!(run(&p, last.clone()), Err(Failure::Offline));
    p.revision.clear();
    assert_eq!(run(&p, last), Err(Failure::Invalid));
}
