use super::*;
use crate::config::Workspace;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Response {
    data: Option<GroupData>,
    #[serde(default)]
    errors: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupData {
    current_user: Option<Viewer>,
    group: Option<Group>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    id: String,
    full_path: String,
    projects: Projects,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Projects {
    page_info: PageInfo,
    nodes: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    full_path: String,
    archived: bool,
}

fn projects(
    login: &str,
    uid: &mut Option<u64>,
    path: &str,
    stop: &AtomicBool,
    mut read: impl FnMut(Option<&str>) -> Result<Response, Failure>,
) -> Result<Vec<Entry>, Failure> {
    let mut cursor = None;
    let mut seen = HashSet::new();
    let mut group_id = None;
    let mut entries = vec![];
    let prefix = format!("{}/", path.to_ascii_lowercase());
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Failure::Offline);
        }
        let page = read(cursor.as_deref())?;
        if !page.errors.is_empty() {
            return Err(Failure::Invalid);
        }
        let data = page.data.ok_or(Failure::Invalid)?;
        verified(data.current_user, login, uid)?;
        let group = data.group.ok_or(Failure::Denied)?;
        let gid = id(&group.id, "Group")?;
        if !group.full_path.eq_ignore_ascii_case(path) || *group_id.get_or_insert(gid) != gid {
            return Err(Failure::Mismatch);
        }
        // GitLab can include shared projects outside the selected namespace.
        entries.extend(
            group
                .projects
                .nodes
                .into_iter()
                .filter(|p| !p.archived && p.full_path.to_ascii_lowercase().starts_with(&prefix)),
        );
        let info = group.projects.page_info;
        if !info.has_next_page {
            return Ok(entries);
        }
        cursor = Some(
            info.end_cursor
                .filter(|v| !v.is_empty() && seen.insert(v.clone()))
                .ok_or(Failure::Invalid)?,
        );
    }
}

pub fn monitored(
    login: &str,
    mut uid: Option<u64>,
    workspace: &Workspace,
    follows: &[(String, u64)],
    previous: Vec<Pull>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<Pull>), Failure> {
    let token = workspace.gitlab_token_env.as_deref();
    let mut sources = BTreeMap::new();
    for path in &workspace.gitlab_projects {
        sources.insert(path.to_ascii_lowercase(), None);
    }
    for path in &workspace.gitlab_groups {
        let entries = projects(login, &mut uid, path, stop, |after| {
            graphql(
                authenticated(Command::new("glab"), token)?,
                serde_json::json!({
                    "query":include_str!("group.graphql"),"variables":{"group":path,"after":after}
                }),
            )
        })?;
        for entry in entries {
            let key = entry.full_path.to_ascii_lowercase();
            let pid = id(&entry.id, "Project")?;
            if sources
                .insert(key, Some(pid))
                .flatten()
                .is_some_and(|other| other != pid)
            {
                return Err(Failure::Mismatch);
            }
        }
    }
    let excluded = |path: &str| {
        workspace
            .gitlab_exclude
            .iter()
            .any(|p| p.eq_ignore_ascii_case(path))
    };
    sources.retain(|p, _| !excluded(p));
    refresh(
        login,
        uid,
        sources,
        follows
            .iter()
            .filter(|(path, _)| !excluded(path))
            .cloned()
            .collect(),
        previous,
        token,
        stop,
    )
}

pub fn project_inbox(
    login: &str,
    uid: Option<u64>,
    path: &str,
    previous: Vec<Pull>,
    token: Option<&str>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<Pull>), Failure> {
    refresh(
        login,
        uid,
        BTreeMap::from([(path.to_ascii_lowercase(), None)]),
        vec![],
        previous,
        token,
        stop,
    )
}

fn refresh(
    login: &str,
    mut uid: Option<u64>,
    sources: BTreeMap<String, Option<u64>>,
    follows: Vec<(String, u64)>,
    previous: Vec<Pull>,
    token: Option<&str>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<Pull>), Failure> {
    let mut rows = BTreeMap::new();
    for (path, expected) in &sources {
        let (user, pulls) = inbox(login, uid, path, None, token, stop)?;
        uid = Some(user);
        for p in pulls {
            if expected.is_some_and(|pid| pid != p.repo_id) {
                return Err(Failure::Mismatch);
            }
            rows.insert((path.clone(), p.number), p);
        }
    }
    let mut exact = BTreeMap::new();
    for (path, number) in follows {
        exact.insert((path.to_ascii_lowercase(), number), None);
    }
    for old in previous {
        let key = (old.repo.to_ascii_lowercase(), old.number);
        if sources
            .get(&key.0)
            .is_some_and(|pid| pid.is_none_or(|id| id == old.repo_id))
            && !rows.contains_key(&key)
        {
            if old.outcome.is_some() {
                rows.insert(key, old);
            } else {
                exact.insert(key, Some((old.repo_id, old.id)));
            }
        }
    }
    for (key, expected) in exact {
        if let std::collections::btree_map::Entry::Vacant(slot) = rows.entry(key) {
            let key = slot.key();
            let (user, mut result) = inbox(login, uid, &key.0, Some(key.1), token, stop)?;
            uid = Some(user);
            let p = result.remove(0);
            if sources
                .get(&key.0)
                .copied()
                .flatten()
                .is_some_and(|id| id != p.repo_id)
                || expected.is_some_and(|ids| ids != (p.repo_id, p.id))
            {
                return Err(Failure::Mismatch);
            }
            slot.insert(p);
        }
    }
    Ok((uid.ok_or(Failure::Invalid)?, rows.into_values().collect()))
}

#[test]
fn group_pages_are_scoped_and_atomic() {
    use serde_json::json;
    let page = json!({"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"group":{"id":"gid://gitlab/Group/8","fullPath":"team","projects":{"pageInfo":{"hasNextPage":true,"endCursor":"next"},"nodes":[{"id":"gid://gitlab/Project/1","fullPath":"team-old/x","archived":false},{"id":"gid://gitlab/Project/2","fullPath":"team/old","archived":true}]}}}});
    let stop = AtomicBool::new(false);
    let run = |last: serde_json::Value| {
        projects("sam", &mut None, "Team", &stop, |cursor| {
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
    let list = &mut last["data"]["group"]["projects"];
    list["pageInfo"]["hasNextPage"] = json!(false);
    list["nodes"] =
        json!([{"id":"gid://gitlab/Project/3","fullPath":"team/sub/new","archived":false}]);
    let found = run(last.clone()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].full_path, "team/sub/new");
    assert_eq!(run(page.clone()).err(), Some(Failure::Invalid));
    for (pointer, value, error) in [
        (
            "/data/currentUser/id",
            "gid://gitlab/User/9",
            Failure::Mismatch,
        ),
        ("/data/group/fullPath", "other", Failure::Mismatch),
    ] {
        let mut changed = last.clone();
        *changed.pointer_mut(pointer).unwrap() = json!(value);
        assert_eq!(run(changed).err(), Some(error));
    }
    assert_eq!(run(json!({"errors":[{}]})).err(), Some(Failure::Invalid));
    stop.store(true, Ordering::Relaxed);
    assert_eq!(run(last).err(), Some(Failure::Offline));
}
