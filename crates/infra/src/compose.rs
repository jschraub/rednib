use std::{
    fs::{self, File},
    io::{self, Error, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::Command,
};
pub fn while_editing(argv: &[String], text: &str, heartbeat: impl FnMut()) -> io::Result<String> {
    edit(argv, text, std::time::Duration::from_secs(1), heartbeat)
}
fn edit(
    argv: &[String],
    text: &str,
    interval: std::time::Duration,
    mut heartbeat: impl FnMut(),
) -> io::Result<String> {
    std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        scope.spawn(move || {
            let _ = tx.send(external(argv, text));
        });
        loop {
            match rx.recv_timeout(interval) {
                Ok(result) => return result,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => heartbeat(),
                Err(_) => return Err(Error::other("Editor interrupted")),
            }
        }
    })
}
fn external(argv: &[String], text: &str) -> io::Result<String> {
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
    let mut ticks = 0;
    let args = [
        "/bin/sh",
        "-c",
        "sleep 0.05; echo edited > \"$1\"",
        "editor",
    ]
    .map(String::from);
    assert_eq!(
        edit(&args, "", std::time::Duration::from_millis(5), || ticks +=
            1)
        .unwrap(),
        "edited\n"
    );
    assert!(ticks > 0);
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
