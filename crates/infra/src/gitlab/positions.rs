//! GitLab's REST discussion position. The line code uses both diff cursors
//! before consuming the row, even when only one side has a visible line.
use rednib_core::{
    annotation::Item,
    comparison::{Comparison, Pins},
    discussion::Link,
    publication::{Inline, fenced, general},
    reconcile::Placement,
    session::Work,
    source::Side,
};
use serde_json::{Value, json};

pub fn payload(
    diff: &Comparison,
    version: &Pins,
    item: &Item,
    fallback: bool,
) -> Result<Value, &'static str> {
    if version != &diff.pins {
        return Err("Merge request version changed / check revisions");
    }
    if item.destination != rednib_core::annotation::Destination::Comment || item.link.is_some() {
        return Err("Select a public inline draft");
    }
    let row = Inline::map(diff, item, fallback)?;
    let mut matching = diff.files.iter().filter(|p| p.filename == row.path);
    let patch = matching.next().ok_or("Missing patch")?;
    if matching.next().is_some() || patch.withheld(&[]) {
        return Err("Ambiguous or withheld patch");
    }
    let old = patch.previous_filename.as_ref().unwrap_or(&patch.filename);
    let file = patch.diff();
    let side = if row.left { Side::Before } else { Side::After };
    let endpoint = |n| -> Result<Value, &'static str> {
        let (index, line) = file
            .lines
            .iter()
            .enumerate()
            .find(|(_, r)| r.number(side) == Some(n))
            .ok_or("Missing endpoint")?;
        let mut point = json!({});
        if let Some(before) = line.before {
            point["old_line"] = json!(before)
        }
        if let Some(after) = line.after {
            point["new_line"] = json!(after)
        }
        if row.first != row.last {
            let (mut a, mut b) = patch
                .patch
                .as_deref()
                .unwrap()
                .lines()
                .filter_map(rednib_core::Diff::hunk_start)
                .nth(line.hunk - 1)
                .ok_or("Missing hunk")?;
            for prior in file.lines[..index]
                .iter()
                .rev()
                .take_while(|r| r.hunk == line.hunk)
            {
                a += usize::from(prior.before.is_some());
                b += usize::from(prior.after.is_some());
            }
            let hash = sha1_smol::Sha1::from(row.path.as_bytes()).digest();
            point["line_code"] = json!(format!("{hash}_{a}_{b}"));
            point["type"] = json!(if row.left { "old" } else { "new" });
        }
        Ok(point)
    };
    let end = endpoint(row.last)?;
    let mut position = json!({"position_type":"text","old_path":old,"new_path":row.path,
        "base_sha":version.base.id(),"start_sha":version.target.id(),"head_sha":version.head.id()});
    for key in ["old_line", "new_line"] {
        if let Some(n) = end.get(key) {
            position[key] = n.clone()
        }
    }
    if row.first != row.last {
        position["line_range"] = json!({"start":endpoint(row.first)?,"end":end});
    }
    let body = if item.replacement == Some(true) && !fallback {
        if row.last - row.first > 100 {
            return Err("Suggestion exceeds 100 preceding lines / use code block fallback");
        }
        fenced(
            &item.text,
            &format!("suggestion:-{}+0", row.last - row.first),
        )
    } else {
        row.body
    };
    Ok(json!({"position":position,"body":body}))
}

pub fn preview(diff: &Comparison, work: &Work) -> String {
    let mut out = String::from("GitLab positions / local preview only\n");
    for (i, item) in work.items.iter().enumerate() {
        let n = i + 1;
        if !work.selection.includes(work, n, item) {
            continue;
        }
        let a = item.location();
        let text = if let Some(Link::Reply(id)) = &item.link {
            format!("Reply to {id}\n{}", item.text)
        } else if item.placement == Some(Placement::General) || a.path.is_empty() {
            format!("General\n{}", general(a, &item.text))
        } else {
            match payload(diff, &diff.pins, item, work.selection.fallback.contains(&n)) {
                Ok(value) => format!(
                    "{}\n{}",
                    serde_json::to_string_pretty(&value["position"]).unwrap(),
                    value["body"].as_str().unwrap()
                ),
                Err(e) => format!("{e}\nRelocate, exclude or convert to a general comment"),
            }
        };
        out.push_str(&format!("\nItem {n} / {text}\n"));
    }
    out
}

#[test]
fn renamed_range_payloads_match_gitlab_cursors() {
    use rednib_core::{
        annotation::{Destination, Location},
        comparison::Patch,
    };
    let pins = Pins {
        base: "a".repeat(40).try_into().unwrap(),
        target: "b".repeat(40).try_into().unwrap(),
        head: "c".repeat(40).try_into().unwrap(),
    };
    let mut diff = Comparison {
        pins: pins.clone(),
        truncated: false,
        files: vec![Patch {
            filename: "src/new.rs".into(),
            previous_filename: Some("src/old.rs".into()),
            status: "renamed".into(),
            additions: None,
            deletions: None,
            patch: Some("@@ -1 +1 @@\n one\n@@ -4,4 +9,4 @@\n-a\n-b\n+x\n+y\n c\n d".into()),
        }],
    };
    let mut item = Item {
        original: Location {
            path: "src/new.rs".into(),
            first: 9,
            last: 10,
            side: Side::After,
            revision: Some(pins.head.id().into()),
            source: "x\ny".into(),
        },
        placement: None,
        replacement: Some(true),
        text: "fixed".into(),
        link: None,
        copied_from: None,
        destination: Destination::Comment,
    };
    let hash = "0045bbd2766b7e4433e5b76b4802573be2c5621c";
    let original = item.clone();
    assert_eq!(
        payload(&diff, &pins, &item, false).unwrap(),
        json!({
        "body":"```suggestion:-1+0\nfixed\n```",
        "position":{"base_sha":"a".repeat(40),"start_sha":"b".repeat(40),"head_sha":"c".repeat(40),"position_type":"text",
            "old_path":"src/old.rs","new_path":"src/new.rs","new_line":10,
            "line_range":{"start":{"new_line":9,"type":"new","line_code":format!("{hash}_6_9")},
            "end":{"new_line":10,"type":"new","line_code":format!("{hash}_6_10")}}}})
    );
    assert_eq!(item, original);
    for i in 0..3 {
        let mut moved = pins.clone();
        [&mut moved.base, &mut moved.target, &mut moved.head][i]
            .clone_from(&"d".repeat(40).try_into().unwrap());
        assert!(payload(&diff, &moved, &item, false).is_err());
    }
    item.original.last = 15;
    assert!(payload(&diff, &pins, &item, false).is_err());
    item.original.last = 10;
    item.original.source = "wrong\ny".into();
    assert!(payload(&diff, &pins, &item, false).is_err());
    item.original = Location {
        path: "src/old.rs".into(),
        first: 4,
        last: 5,
        side: Side::Before,
        revision: Some(pins.base.id().into()),
        source: "a\nb".into(),
    };
    assert!(payload(&diff, &pins, &item, false).is_err());
    let deletion = payload(&diff, &pins, &item, true).unwrap();
    assert_eq!(deletion["body"], "```\nfixed\n```");
    assert!(deletion["position"].get("new_line").is_none());
    assert_eq!(
        deletion["position"]["line_range"]["end"],
        json!({"old_line":5,"type":"old","line_code":format!("{hash}_5_9")})
    );
    item.replacement = None;
    item.original.first = 6;
    item.original.last = 7;
    item.original.source = "c\nd".into();
    let context = payload(&diff, &pins, &item, false).unwrap();
    assert_eq!(
        context["position"]["line_range"]["start"],
        json!({"old_line":6,"new_line":11,"type":"new","line_code":format!("{hash}_6_11")})
    );
    item.original.last = 6;
    item.original.source = "c".into();
    let single = payload(&diff, &pins, &item, false).unwrap();
    assert_eq!(single["position"]["old_line"], 6);
    assert_eq!(single["position"]["new_line"], 11);
    assert!(single["position"].get("line_range").is_none());
    let mut work = Work::default();
    work.items.push(item.clone());
    item.placement = Some(Placement::General);
    work.items.push(item.clone());
    item.link = Some(Link::Reply("abc".into()));
    work.items.push(item.clone());
    assert!(payload(&diff, &pins, &item, false).is_err());
    item.destination = Destination::Note;
    item.text = "private".into();
    work.items.push(item);
    let rendered = preview(&diff, &work);
    assert!(
        rendered.contains("old_line")
            && rendered.contains("General")
            && rendered.contains("Reply to abc")
            && !rendered.contains("private")
    );
    work.selection.excluded.insert(1);
    assert!(!preview(&diff, &work).contains("old_line"));
    work.selection.excluded.clear();
    diff.files[0].patch = None;
    assert!(preview(&diff, &work).contains("Relocate"));
    let mut long = original;
    long.original.first = 1;
    long.original.last = 102;
    long.original.source = vec!["x"; 102].join("\n");
    diff.files[0].patch = Some(format!("@@ -0,0 +1,102 @@\n{}", "+x\n".repeat(102)));
    assert!(payload(&diff, &pins, &long, false).is_err());
    assert!(payload(&diff, &pins, &long, true).is_ok());
    diff.files[0].patch = Some("@@ -6 +11 @@\n c".into());
    let mut duplicate = diff.files[0].clone();
    duplicate.previous_filename = Some("elsewhere".into());
    diff.files.push(duplicate);
    assert!(payload(&diff, &pins, &work.items[0], false).is_err());
}
