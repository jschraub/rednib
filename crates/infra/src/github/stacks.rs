//! Pin the complete native stack before requesting a cumulative comparison.
use super::{Failure, Github, Pull, repository};
use rednib_core::comparison::{Commit, Comparison};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Repo {
    id: u64,
}
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
    sha: Commit,
    repo: Repo,
}
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Member {
    id: u64,
    number: u64,
    state: String,
    base: Branch,
    head: Branch,
}
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Base {
    #[serde(rename = "ref")]
    name: String,
}
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Native {
    id: u64,
    number: u64,
    open: bool,
    base: Base,
    pull_requests: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    repo: String,
    expected: Native,
}

impl Stack {
    pub fn manifest(&self) -> String {
        let mut text = format!("Stack #{} (ID {})", self.expected.number, self.expected.id);
        for member in &self.expected.pull_requests {
            text.push_str(&format!(
                "\n#{} base {}\n    head {}",
                member.number,
                member.base.sha.id(),
                member.head.sha.id()
            ));
        }
        text
    }
    pub fn capture(rows: &[&Pull]) -> Option<Self> {
        let first = rows.first()?;
        let stack = first.stack.as_ref()?;
        if stack.origin != rednib_core::inbox::StackOrigin::Native {
            return None;
        }
        if !repository(&first.repo)
            || first.repo_id == 0
            || rows.len() < 2
            || rows.len() != stack.size as usize
        {
            return None;
        }
        let mut ids = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        let mut names = BTreeSet::from([&stack.base]);
        let mut parent = Branch {
            name: stack.base.clone(),
            sha: stack.revision.clone(),
            repo: Repo { id: first.repo_id },
        };
        let mut members = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let m = row.stack.as_ref()?;
            if row.repo != first.repo
                || row.repo_id != first.repo_id
                || row.outcome.is_some()
                || m.origin != stack.origin
                || m.id != stack.id
                || m.number != stack.number
                || m.position as usize != index + 1
                || m.size != stack.size
                || m.base != stack.base
                || m.revision != stack.revision
                || row.target != parent.name
                || row.target_revision != parent.sha.id()
                || row.id == 0
                || row.number == 0
                || !ids.insert(row.id)
                || !numbers.insert(row.number)
                || row.source.is_empty()
                || !names.insert(&row.source)
            {
                return None;
            }
            let head = Branch {
                name: row.source.clone(),
                sha: row.revision.clone().try_into().ok()?,
                repo: Repo { id: row.repo_id },
            };
            members.push(Member {
                id: row.id,
                number: row.number,
                state: "open".into(),
                base: parent,
                head: head.clone(),
            });
            parent = head;
        }
        Some(Self {
            repo: first.repo.clone(),
            expected: Native {
                id: stack.id,
                number: stack.number,
                open: true,
                base: Base {
                    name: stack.base.clone(),
                },
                pull_requests: members,
            },
        })
    }
    pub fn verify(&self, api: &Github) -> Result<(), Failure> {
        let response = api.transport.get(&format!(
            "/repos/{}/stacks/{}",
            self.repo, self.expected.number
        ))?;
        let actual: Native = response.json().map_err(|_| Failure::Invalid)?;
        if actual != self.expected {
            return Err(Failure::Mismatch);
        }
        Ok(())
    }
    /// A single matching patch is only proof if no other member touched
    /// either name and all intermediate comparisons are complete.
    pub fn origin(
        &self,
        api: &Github,
        patch: &rednib_core::comparison::Patch,
    ) -> Result<Option<u64>, Failure> {
        self.verify(api)?;
        let mut found = None;
        for member in &self.expected.pull_requests {
            let diff = api.compare(&self.repo, member.base.sha.id(), member.head.sha.id())?;
            if diff.pins.target != diff.pins.base || diff.truncated {
                return Ok(None);
            }
            for file in diff.files {
                let touches = |path: &str| {
                    path == patch.filename || patch.previous_filename.as_deref() == Some(path)
                };
                if touches(&file.filename) || file.previous_filename.as_deref().is_some_and(touches)
                {
                    if found.is_some() || file != *patch || file.patch.is_none() {
                        return Ok(None);
                    }
                    found = Some(member.number);
                }
            }
        }
        self.verify(api)?;
        Ok(found)
    }
    pub fn comparison(&self, api: &Github) -> Result<Comparison, Failure> {
        self.verify(api)?;
        let members = &self.expected.pull_requests;
        let diff = api.compare(
            &self.repo,
            members[0].base.sha.id(),
            members.last().unwrap().head.sha.id(),
        )?;
        // GitHub compares from the merge base. Never label a divergent
        // three-dot comparison as the exact base-to-tip result.
        if diff.pins.base != diff.pins.target {
            return Err(Failure::Mismatch);
        }
        self.verify(api)?;
        Ok(diff)
    }
}

#[test]
fn cumulative_diff_requires_the_same_complete_chain_on_both_sides() {
    use super::tests::fake;
    use serde_json::json;
    let sha = |ch: &str| ch.repeat(40);
    let mut rows = vec![];
    for (i, (source, target, head, base)) in [
        ("one", "main", "b", "a"),
        ("two", "one", "c", "b"),
        ("three", "two", "d", "c"),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(Pull {
            id: 100 + i as u64,
            number: 10 + i as u64,
            repo: "org/ui".into(),
            repo_id: 1,
            source: source.into(),
            target: target.into(),
            revision: sha(head),
            target_revision: sha(base),
            stack: Some(rednib_core::inbox::Membership {
                origin: Default::default(),
                id: 50,
                number: 40,
                size: 3,
                position: i as u32 + 1,
                base: "main".into(),
                revision: sha("a").try_into().unwrap(),
            }),
            ..Default::default()
        });
    }
    let capture = |rows: &[Pull]| Stack::capture(&rows.iter().collect::<Vec<_>>());
    let mut derived = rows.clone();
    derived[0].stack.as_mut().unwrap().origin = rednib_core::inbox::StackOrigin::Inferred;
    assert!(capture(&derived).is_none());
    assert!(capture(&rows[1..]).is_none());
    let stack = capture(&rows).unwrap();
    let native = json!({"id":50,"number":40,"open":true,"base":{"ref":"main"},"pull_requests":rows.iter().map(|p|json!({
        "id":p.id,"number":p.number,"state":"open","base":{"ref":p.target,"sha":p.target_revision,"repo":{"id":1}},
        "head":{"ref":p.source,"sha":p.revision,"repo":{"id":1}}
    })).collect::<Vec<_>>()});
    let valid = native.to_string();
    let compare =
        json!({"base_commit":{"sha":sha("a")},"merge_base_commit":{"sha":sha("a")},"files":[]});
    let body = compare.to_string();
    let who = r#"{"id":7,"login":"sam"}"#;
    let api = |replies| fake("sam", replies).unwrap();
    let diff = stack
        .comparison(&api(vec![who, &valid, &body, &valid]))
        .unwrap();
    assert_eq!(diff.pins.head.id(), sha("d"));
    assert_eq!(diff.pins.base.id(), sha("a"));
    assert!(diff.files.is_empty());
    let mut changed = native.clone();
    changed["pull_requests"][1]["head"]["sha"] = sha("e").into();
    let moved = changed.to_string();
    let patch =
        |status: &str, text: &str| json!({"filename":"main.rs","status":status,"patch":text});
    let response = |base: &str, files: Vec<serde_json::Value>| {
        json!({"base_commit":{"sha":sha(base)},"merge_base_commit":{"sha":sha(base)},"files":files})
            .to_string()
    };
    let added = patch("added", "@@ -0,0 +1 @@\n+old");
    let first = response("a", vec![added.clone()]);
    let second = response("b", vec![patch("modified", "@@ -1 +1 @@\n-old\n+new")]);
    let third = response("c", vec![patch("removed", "@@ -1 +0,0 @@\n-new")]);
    let file = serde_json::from_value(added).unwrap();
    let b = response("b", vec![]);
    let c = response("c", vec![]);
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &first, &b, &c, &valid]), &file),
        Ok(Some(10))
    );
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &first, &b, &c, &moved]), &file),
        Err(Failure::Mismatch)
    );
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &first, &second]), &file),
        Ok(None)
    );
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &body, &b, &third]), &file),
        Ok(None)
    );
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &body, &b, &c, &valid]), &file),
        Ok(None)
    );
    assert_eq!(
        stack.comparison(&api(vec![who, &valid, &body, &moved])),
        Err(Failure::Mismatch)
    );
    assert_eq!(
        stack.comparison(&api(vec![who, &moved])),
        Err(Failure::Mismatch)
    );
    let mut divergent = compare;
    divergent["merge_base_commit"]["sha"] = sha("f").into();
    let divergent = divergent.to_string();
    assert_eq!(
        stack.origin(&api(vec![who, &valid, &divergent]), &file),
        Ok(None)
    );
    assert_eq!(
        stack.comparison(&api(vec![who, &valid, &divergent])),
        Err(Failure::Mismatch)
    );
    assert_eq!(
        stack.comparison(&api(vec![who, "{}"])),
        Err(Failure::Invalid)
    );
    for mutation in 0..7 {
        let mut broken = rows.clone();
        match mutation {
            0 => broken.swap(1, 2),
            1 => broken[1].target_revision = sha("d"),
            2 => broken[2].source = "one".into(),
            3 => broken[2].repo_id = 2,
            4 => broken[2].outcome = Some("merged".into()),
            5 => broken[1].number = 10,
            _ => broken[2].revision = "bad".into(),
        }
        assert!(capture(&broken).is_none());
    }
}
