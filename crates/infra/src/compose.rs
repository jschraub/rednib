use std::{
    fs::{self, File},
    io::{self, Error, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::Command,
};
pub fn external(argv: &[String], text: &str) -> io::Result<String> {
    let (program, args) = argv
        .split_first()
        .ok_or(Error::other("Configure an editor"))?;
    let dir = std::env::temp_dir().canonicalize()?;
    let path = dir.join(format!("rednib-{}.md", crate::repository::nonce()));
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        if !Command::new(program)
            .args(args)
            .arg(&path)
            .current_dir(&dir)
            .status()?
            .success()
        {
            return Err(Error::other("Editor failed"));
        }
        read_regular(&path)
    })();
    let _ = fs::remove_file(path);
    result
}
fn read_regular(path: &Path) -> io::Result<String> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(Error::other("Editor replaced draft with a special file"));
    }
    let mut text = String::new();
    File::open(path)?
        .take(4_000_001)
        .read_to_string(&mut text)?;
    if text.len() > 4_000_000 {
        return Err(Error::other("Edited text exceeds 4 MB"));
    }
    Ok(text)
}
#[test]
fn editor_roundtrip() {
    let run = |script: &str| {
        external(
            &[
                "/bin/sh".into(),
                "-c".into(),
                script.into(),
                "editor".into(),
            ],
            "first",
        )
    };
    assert_eq!(run("printf second >> \"$1\"").unwrap(), "firstsecond");
    assert!(run("exit 2").is_err());
    assert_eq!(run(":").unwrap(), "first");
}
