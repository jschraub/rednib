use super::{Membership, Pull};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum StackOrigin {
    #[default]
    Native,
    Local,
    Dependency,
    Inferred,
}
impl StackOrigin {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Native => "",
            Self::Local => "Local ",
            Self::Dependency => "Dependency ",
            Self::Inferred => "Inferred ",
        }
    }
}

/// Derive display groups before filtering. Never persist them as host evidence.
pub fn relationships(
    pulls: &[Pull],
    configured: &BTreeMap<String, Vec<Vec<u64>>>,
    gitlab: bool,
) -> BTreeMap<u64, Membership> {
    let mut projects = BTreeMap::new();
    for p in pulls
        .iter()
        .filter(|p| p.stack.is_none() && p.outcome.is_none() && p.id != 0 && p.repo_id != 0)
    {
        projects
            .entry((&p.repo, p.repo_id))
            .or_insert_with(BTreeMap::new)
            .insert(p.number, p);
    }
    let mut groups = BTreeMap::new();
    for ((path, _), mut rows) in projects {
        let host = if gitlab { "gitlab.com" } else { "github.com" };
        if let Some(stacks) = configured.get(&format!("{host}/{path}")) {
            let mut seen = BTreeSet::new();
            let mut duplicate = BTreeSet::new();
            for &number in stacks.iter().flatten() {
                if !seen.insert(number) {
                    duplicate.insert(number);
                }
            }
            for stack in stacks {
                if stack.iter().any(|n| duplicate.contains(n)) {
                    continue;
                }
                if let Some(chain) = stack
                    .iter()
                    .map(|n| rows.get(n).copied())
                    .collect::<Option<Vec<_>>>()
                {
                    insert(&mut groups, &chain, StackOrigin::Local);
                }
            }
            rows.retain(|n, _| !seen.contains(n));
        }
        // A matching branch is insufficient. Require an unambiguous exact
        // parent commit, and reject forks, cycles and competing children.
        let mut heads = BTreeMap::new();
        for p in rows.values().filter(|p| {
            !p.outside
                && !p.source.is_empty()
                && crate::comparison::Commit::try_from(p.revision.clone()).is_ok()
        }) {
            heads
                .entry((&p.source, &p.revision))
                .or_insert_with(Vec::new)
                .push(p.number);
        }
        let mut children = BTreeMap::new();
        let mut nested = BTreeSet::new();
        let mut ambiguous = BTreeSet::new();
        for p in rows.values() {
            if let Some(parent) = p.dependency {
                nested.insert(p.number);
                children
                    .entry(parent)
                    .or_insert_with(Vec::new)
                    .push(p.number);
            } else if !p.outside
                && let Some(parents) = heads.get(&(&p.target, &p.target_revision))
            {
                nested.insert(p.number);
                if parents.len() > 1 {
                    ambiguous.extend(parents.iter().copied());
                }
                for parent in parents {
                    children
                        .entry(*parent)
                        .or_insert_with(Vec::new)
                        .push(p.number);
                }
            }
        }
        for root in rows
            .values()
            .filter(|p| !nested.contains(&p.number) && children.contains_key(&p.number))
        {
            let mut chain = vec![*root];
            let mut current = *root;
            let mut origin = None;
            while let Some(next) = children.get(&current.number) {
                if next.len() != 1 || ambiguous.contains(&current.number) {
                    chain.clear();
                    break;
                }
                current = rows[&next[0]];
                let edge = if current.dependency.is_some() {
                    StackOrigin::Dependency
                } else {
                    StackOrigin::Inferred
                };
                if *origin.get_or_insert(edge) != edge {
                    origin = Some(StackOrigin::Inferred);
                }
                chain.push(current);
            }
            if let Some(origin) = origin {
                insert(&mut groups, &chain, origin);
            }
        }
    }
    groups
}

fn insert(groups: &mut BTreeMap<u64, Membership>, chain: &[&Pull], origin: StackOrigin) {
    if chain.len() < 2 {
        return;
    }
    let root = chain[0];
    let Ok(revision) = crate::comparison::Commit::try_from(root.target_revision.clone()) else {
        return;
    };
    for (i, p) in chain.iter().enumerate() {
        groups.insert(
            p.id,
            Membership {
                origin,
                id: root.id,
                number: root.number,
                position: i as u32 + 1,
                size: chain.len() as u32,
                base: root.target.clone(),
                revision: revision.clone(),
            },
        );
    }
}

#[test]
fn only_unambiguous_connections_group_accessible_changes() {
    let pull = |id: u64, parent: u64| Pull {
        id,
        number: id,
        repo_id: 5,
        repo: "team/editor".into(),
        target: parent.to_string(),
        source: id.to_string(),
        target_revision: parent.to_string().repeat(40),
        revision: id.to_string().repeat(40),
        ..Default::default()
    };
    let infer = |p: &[Pull]| relationships(p, &Default::default(), false);
    let mut rows = [pull(3, 2), pull(1, 0), pull(2, 1)];
    let inferred = infer(&rows);
    assert_eq!(inferred[&3].position, 3);
    assert_eq!(inferred[&1].origin.prefix(), "Inferred ");
    let mut mixed = rows.clone();
    mixed[2].dependency = Some(1);
    assert_eq!(infer(&mixed)[&3].origin, StackOrigin::Inferred);
    let mut duplicate = pull(4, 0);
    duplicate.source = "1".into();
    duplicate.revision = "1".repeat(40);
    assert!(infer(&[duplicate, pull(1, 0), pull(2, 1)]).is_empty());
    let config = |stacks| BTreeMap::from([("gitlab.com/team/editor".into(), stacks)]);
    let local = relationships(&rows, &config(vec![vec![2, 1]]), true);
    assert_eq!(local[&1].origin.prefix(), "Local ");
    assert_eq!(local[&1].position, 2);
    assert_eq!(
        relationships(&rows, &config(vec![vec![2, 1]]), false),
        inferred
    );
    assert!(relationships(&rows, &config(vec![vec![2, 1], vec![1, 3]]), true).is_empty());
    assert!(relationships(&rows, &config(vec![vec![2, 1, 5]]), true).is_empty());
    assert!(infer(&[pull(2, 1), pull(1, 2)]).is_empty());
    assert!(infer(&[pull(2, 1), pull(3, 1), pull(1, 0)]).is_empty());
    assert!(infer(&[pull(1, 0), pull(2, 1), pull(3, 2), pull(4, 2)]).is_empty());
    rows[2].stack = Some(inferred[&2].clone());
    assert!(infer(&rows).is_empty());
    rows[2] = pull(2, 1);
    rows[2].target_revision.clear();
    assert!(infer(&rows).is_empty());
    rows[2].target_revision = "4".repeat(40);
    assert!(!infer(&rows).contains_key(&1));
    rows[2].outside = true;
    assert!(infer(&rows).is_empty());
}
