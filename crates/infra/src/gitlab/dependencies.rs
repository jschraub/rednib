use super::*;

#[derive(Deserialize)]
struct Block {
    blocking_merge_request: Request,
    blocked_merge_request: Request,
}

#[derive(Deserialize)]
struct Request {
    id: u64,
    iid: u64,
    project_id: u64,
    sha: String,
    state: String,
}

impl Request {
    fn matches(&self, p: &Pull) -> bool {
        self.id == p.id
            && self.iid == p.number
            && self.project_id == p.repo_id
            && self.state == "opened"
            && self.sha == p.revision
            && !self.sha.is_empty()
    }
}

/// Restrict optional relationship reads to small inboxes. Never request
/// another project or use response content to populate an inaccessible MR.
pub fn dependencies(rows: &mut [Pull], token: Option<&str>, stop: &AtomicBool) {
    load(rows, token, stop, || Command::new("glab"))
}

fn load(rows: &mut [Pull], token: Option<&str>, stop: &AtomicBool, cli: impl Fn() -> Command) {
    let open: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, p)| p.outcome.is_none())
        .map(|(i, _)| i)
        .collect();
    if !(2..=32).contains(&open.len()) {
        return;
    }
    let mut edges = vec![];
    for &index in &open {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let child = &rows[index];
        let path = format!(
            "projects/{}/merge_requests/{}/blocks?per_page=100",
            child.repo_id, child.number
        );
        let Ok(blocks) = discussions::get::<Block>(cli(), token, &path) else {
            return;
        };
        match blocks.as_slice() {
            [] => (),
            [block] if block.blocked_merge_request.matches(child) => {
                let Some(parent) = open.iter().map(|&i| &rows[i]).find(|p| {
                    p.repo_id == child.repo_id && block.blocking_merge_request.matches(p)
                }) else {
                    return;
                };
                edges.push((index, parent.number));
            }
            _ => return,
        }
    }
    for (index, parent) in edges {
        rows[index].dependency = Some(parent);
    }
}

#[test]
fn dependencies_require_both_visible_pinned_endpoints() {
    use rednib_core::inbox::relationships;
    let row = |number: u64| Pull {
        number,
        id: 100 + number,
        repo_id: 9,
        repo: "org/api".into(),
        revision: number.to_string().repeat(40),
        target_revision: "a".repeat(40),
        ..Default::default()
    };
    let endpoint = |n| serde_json::json!({"id":100+n,"iid":n,"project_id":9,"state":"opened","sha":row(n).revision});
    let edge = |a, b| {
        serde_json::json!([{"blocking_merge_request":endpoint(a),"blocked_merge_request":endpoint(b)}]).to_string()
    };
    let run = |last: &str, cancel: bool| {
        let mut rows = [row(1), row(2), row(3)];
        load(&mut rows, None, &AtomicBool::new(cancel), || {
            let mut cli = Command::new("/bin/sh");
            cli.args(["-c",r#"
                last=$1
                shift
                case "$*" in
                "api --hostname gitlab.com --paginate projects/9/merge_requests/1/blocks?per_page=100") echo '[]';;
                */2/blocks*) echo "$0";;
                */3/blocks*) echo "$last";;
                *) exit 1;;
                esac
            "#,&edge(1,2),last]);
            cli
        });
        relationships(&rows, &Default::default(), true)
    };
    let groups = run(&edge(2, 3), false);
    assert_eq!(groups[&103].position, 3);
    assert_eq!(groups[&101].origin.prefix(), "Dependency ");
    for bad in [
        "[{}]".into(),
        edge(1, 2),
        edge(4, 3),
        edge(2, 3).replace(&"2".repeat(40), &"f".repeat(40)),
    ] {
        assert!(run(&bad, false).is_empty());
    }
    assert!(run("[]", true).is_empty());
}
