use super::*;
use rednib_core::comparison::Commit;

const QUERY: &str = r#"query RedNibSource($project: ID!, $path: String!, $rev: String!) {
  currentUser { id username }
  project(fullPath: $project) {
    id fullPath
    repository {
      blobs(paths: [$path], ref: $rev) { nodes { path rawSize rawTextBlob } }
    }
  }
}"#;

#[derive(Deserialize)]
struct Reply {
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
    repository: Option<Repository>,
}
#[derive(Deserialize)]
struct Repository {
    blobs: Nodes<Blob>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blob {
    path: String,
    raw_size: String,
    raw_text_blob: Option<String>,
}

pub fn source(
    login: &str,
    uid: u64,
    pull: &Pull,
    token: Option<&str>,
    revision: &Commit,
    path: &str,
    limit: u64,
) -> Result<Vec<u8>, Failure> {
    let reply = graphql(
        authenticated(Command::new("glab"), token)?,
        serde_json::json!({"query":QUERY,"variables":{"project":pull.repo,"rev":revision.id(),"path":path}}),
    )?;
    extract(reply, login, uid, pull, path, limit)
}

fn extract(
    reply: Reply,
    login: &str,
    uid: u64,
    pull: &Pull,
    path: &str,
    limit: u64,
) -> Result<Vec<u8>, Failure> {
    if !reply.errors.is_empty() {
        return Err(Failure::Invalid);
    }
    let data = reply.data.ok_or(Failure::Invalid)?;
    verified(data.current_user, login, &mut Some(uid))?;
    let project = data.project.ok_or(Failure::Denied)?;
    if !project.full_path.eq_ignore_ascii_case(&pull.repo)
        || id(&project.id, "Project")? != pull.repo_id
    {
        return Err(Failure::Mismatch);
    }
    let mut nodes = project.repository.ok_or(Failure::Denied)?.blobs.nodes;
    if nodes.len() != 1 {
        return Err(Failure::Denied);
    }
    let file = nodes.remove(0);
    let bytes = file.raw_text_blob.ok_or(Failure::Denied)?.into_bytes();
    if file.path != path
        || file.raw_size.parse::<usize>() != Ok(bytes.len())
        || bytes.len() as u64 > limit
        || bytes.contains(&0)
    {
        return Err(Failure::Invalid);
    }
    Ok(bytes)
}

#[test]
fn partial_or_misdirected_blobs_are_unavailable() {
    use serde_json::json;
    let reply = json!({"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","repository":{"blobs":{"nodes":[{"path":"lib.rs","rawSize":"2","rawTextBlob":"é"}]}}}}});
    let pull = Pull {
        repo: "team/api".into(),
        repo_id: 8,
        ..Default::default()
    };
    let check = |v| {
        extract(
            serde_json::from_value(v).unwrap(),
            "sam",
            7,
            &pull,
            "lib.rs",
            2,
        )
    };
    assert_eq!(check(reply.clone()).unwrap(), "é".as_bytes());
    assert_eq!(check(json!({"errors":[{}]})), Err(Failure::Invalid));
    for (pointer, value, why) in [
        (
            "/data/project/id",
            json!("gid://gitlab/Project/9"),
            Failure::Mismatch,
        ),
        (
            "/data/project/repository/blobs/nodes",
            json!([]),
            Failure::Denied,
        ),
        (
            "/data/project/repository/blobs/nodes/0/rawSize",
            json!("3"),
            Failure::Invalid,
        ),
        (
            "/data/project/repository/blobs/nodes/0/path",
            json!("other"),
            Failure::Invalid,
        ),
    ] {
        let mut v = reply.clone();
        *v.pointer_mut(pointer).unwrap() = value;
        assert_eq!(check(v), Err(why));
    }
}
