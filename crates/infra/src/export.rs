use rednib_core::{annotation::Destination, reconcile::Placement, session::Session};
use serde_json::json;
use std::{
    io::{self, Error, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
#[derive(Default)]
pub struct Selection {
    pub notes: bool,
    pub instructions: bool,
    pub excerpts: bool,
}
pub fn render(s: &Session, format: &str, scope: &Selection) -> io::Result<String> {
    let mut rows = vec![];
    let mut out = String::new();
    let heading = format!(
        "{} #{}",
        s.source.project,
        s.source.number.unwrap_or_default()
    );
    match format {
        "markdown" => out.push_str(&format!("# {heading}\n")),
        "text" => out.push_str(&format!("{heading}\n")),
        "json" => (),
        "diff" => {
            if !scope.excerpts {
                return Err(Error::other(
                    "Annotated diff includes source; select --excerpts",
                ));
            }
            for f in &s
                .source
                .comparison
                .as_ref()
                .ok_or(Error::other("No hosted diff retained"))?
                .files
            {
                out.push_str(&format!(
                    "--- a/{}\n+++ b/{}\n{}\n",
                    f.previous_filename.as_ref().unwrap_or(&f.filename),
                    f.filename,
                    f.patch.as_deref().unwrap_or("# unavailable")
                ))
            }
        }
        _ => return Err(Error::other("Choose markdown, text, json or diff")),
    }
    for item in &s.work.items {
        if item.replacement.is_some() && (item.replacement == Some(false) || !item.can_replace())
            || item.destination == Destination::Note && !scope.notes
            || item.destination == Destination::Instruction && !scope.instructions
        {
            continue;
        }
        let a = match &item.placement {
            Some(Placement::Addressed | Placement::Discarded) => continue,
            Some(Placement::At(a)) => a,
            _ => &item.original,
        };
        let label = if item.replacement == Some(true) {
            "Suggestion"
        } else {
            item.destination.label()
        };
        let location = match &item.placement {
            Some(Placement::General) => "General".into(),
            _ if a.path.is_empty() => "Summary".into(),
            _ => format!(
                "{} {:?} {}-{}{}",
                a.path,
                a.side,
                a.first,
                a.last,
                if item.placement == Some(Placement::Uncertain) {
                    " (original, unresolved)"
                } else {
                    ""
                }
            ),
        };
        let mut row = json!({"kind":label,"location":location,"text":item.text});
        if scope.excerpts {
            row["source"] = json!(a.source)
        }
        rows.push(row);
        let prefix = if format == "markdown" {
            "## "
        } else if format == "diff" {
            "# "
        } else {
            ""
        };
        out.push_str(&format!("\n{prefix}{label}: {location}\n"));
        for line in item.text.lines() {
            if format == "diff" {
                out.push_str("# ")
            }
            out.push_str(line);
            out.push('\n')
        }
        if scope.excerpts && format != "diff" {
            out.push_str(&a.source);
            out.push('\n')
        }
    }
    if format == "json" {
        return Ok(serde_json::to_string_pretty(
            &json!({"review":heading,"items":rows}),
        )?);
    }
    Ok(out)
}
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut file = std::fs::File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}
#[test]
fn no_private_material_by_default() {
    use rednib_core::{
        annotation::{Item, Location},
        source::Side,
    };
    let mut s = Session {
        id: 1,
        version: 1,
        source: Default::default(),
        work: Default::default(),
    };
    let mut item = Item {
        destination: Destination::Note,
        text: "private-sentinel".into(),
        original: Location {
            revision: None,
            path: "a".into(),
            side: Side::Before,
            first: 1,
            last: 1,
            source: "source-sentinel".into(),
        },
        placement: None,
        replacement: None,
        link: None,
        copied_from: None,
    };
    s.work.items.push(item.clone());
    item.destination = Destination::Comment;
    item.text = "visible".into();
    s.work.items.push(item);
    for format in ["json", "markdown", "text"] {
        let out = render(&s, format, &Selection::default()).unwrap();
        assert!(out.contains("visible") && !out.contains("sentinel"));
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft");
    write(&path, "first").unwrap();
    assert!(write(&path, "other").is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "first");
}
