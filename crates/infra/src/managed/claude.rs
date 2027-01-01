//! Local capability discovery only. No prompts, authentication or provider calls.
#[cfg(all(test, target_os = "linux"))]
mod fixture;
use super::{Probe, Review, UnixStream, executable, metadata};
use std::{path::Path, time::Duration};

const REQUIRED: &[&str] = &[
    "--print",
    "--model",
    "--tools",
    "--output-format",
    "--input-format",
    "--strict-mcp-config",
    "--mcp-config",
    "--setting-sources",
    "--no-session-persistence",
];

fn version(text: &str) -> Option<&str> {
    let number = text.trim().strip_suffix(" (Claude Code)")?;
    let parts: Vec<_> = number.split('.').collect();
    (parts.len() == 3
        && parts[0] == "2"
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit())))
    .then_some(number)
}

fn inspect(binary: Option<&Path>, stop: &Probe) -> Result<String, &'static str> {
    let binary = binary.ok_or("Claude Code missing from PATH")?;
    let read = |arg: &str| {
        metadata(
            binary,
            &[arg],
            Duration::from_secs(3),
            UnixStream::pair(),
            stop,
        )
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or("Claude Code unavailable")
    };
    let output = read("--version")?;
    let version = version(&output).ok_or("Unsupported Claude Code version")?;
    let help = read("--help")?;
    let options = help
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let option = if line.starts_with("--") {
                line
            } else {
                line.strip_prefix('-')?.split_once(", ")?.1
            };
            option.split_whitespace().next()
        })
        .collect::<std::collections::BTreeSet<_>>();
    if let Some(missing) = REQUIRED.iter().find(|&&flag| !options.contains(flag)) {
        return Ok(format!("Claude Code {version} missing {missing}"));
    }
    Ok(format!("Claude Code {version} / required options listed"))
}

pub fn readiness(review: &Review, writing: &crate::config::Writing, stop: &Probe) -> String {
    let status = inspect(executable("claude").as_deref(), stop).unwrap_or_else(String::from);
    let model = review
        .model
        .as_deref()
        .filter(|m| crate::github::name(m))
        .unwrap_or("select a Claude model");
    let writer = writing.model.as_deref().map_or(model, |m| {
        if crate::github::name(m) {
            m
        } else {
            "invalid Claude model"
        }
    });
    format!(
        "{status}\nReview: {model} / supplied patches only\nWriter: {writer} / supplied evidence only, no tools\nNo context sent. Team sign-in and policy unverified.\nExecution disabled. Manual review available.\nTo switch explicitly, set review.agent to opencode and select its model."
    )
}

#[test]
fn only_supported_metadata_can_pass_discovery() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("claude");
    let stop = Probe::default();
    assert!(inspect(None, &stop).unwrap_err().contains("missing"));
    assert!(
        inspect(Some(&binary), &stop)
            .unwrap_err()
            .contains("unavailable")
    );
    let run = |version: &str, help: &str| {
        std::fs::write(
            &binary,
            format!(
                r#"#!/bin/sh
test "$#" = 1 && test "$PWD" = / && test -z "$ANTHROPIC_API_KEY" || exit 1
case "$1" in
--version) echo '{version}' ;;
--help) echo '{help}' ;;
*) exit 1 ;;
esac"#
            ),
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        inspect(Some(&binary), &stop)
    };
    for bad in [
        "2.1.3",
        "3.1.2 (Claude Code)",
        "2.1.x (Claude Code)",
        "2.1.2\nprivate (Claude Code)",
    ] {
        assert_eq!(run(bad, ""), Err("Unsupported Claude Code version"));
    }
    let valid = "2.1.3 (Claude Code)";
    let help = REQUIRED.join("\n").replace("--print", " -p, --print");
    for flag in REQUIRED {
        assert!(
            run(valid, &help.replace(flag, &format!("{flag}-other")))
                .unwrap()
                .ends_with(&format!("missing {flag}"))
        );
    }
    assert!(
        run(valid, &help)
            .unwrap()
            .contains("required options listed")
    );
    stop.cancel();
    assert!(run(valid, &help).is_err());
}
