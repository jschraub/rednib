use rednib_core::{
    criteria::Review,
    managed::{Evidence, SignIn},
};
pub mod agents;
pub mod broker;
pub mod claude;
pub mod installed;
pub mod recovery;
pub mod results;
pub mod retry;
#[cfg(target_os = "linux")]
pub mod sandbox;
pub mod writer;
use std::{
    fs,
    io::Read,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, openat, statat};

/// Open relative to the inspected directory. A replacement between checking
/// and reading must neither redirect to a symlink nor block on a pipe.
fn markdown(path: &Path) -> Option<String> {
    if !matches!(path.extension()?.to_str()?, "md" | "markdown") {
        return None;
    }
    markdown_at(rustix::fs::CWD, path)
}
fn markdown_at(dir: impl std::os::fd::AsFd, path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let before = statat(&dir, path, AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if FileType::from_raw_mode(before.st_mode) != FileType::RegularFile {
        return None;
    }
    let file = fs::File::from(
        openat(
            &dir,
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?,
    );
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.len() > 65536
        || meta.mode() & 0o111 != 0
        || meta.ino() != before.st_ino
        || meta.dev() != before.st_dev as u64
    {
        return None;
    }
    let mut text = String::new();
    (&file).take(65537).read_to_string(&mut text).ok()?;
    unchanged(&meta, &file.metadata().ok()?)?;
    (!text.trim().is_empty() && text.len() <= 65536 && !text.contains('\0')).then_some(text)
}

fn unchanged(before: &fs::Metadata, after: &fs::Metadata) -> Option<()> {
    use std::os::unix::fs::MetadataExt;
    (before.len() == after.len()
        && before.modified().ok()? == after.modified().ok()?
        && before.mode() == after.mode())
    .then_some(())
}

fn instruction_only(root: &Path, name: &str) -> Option<String> {
    use std::path::Component;
    if !root.is_absolute() {
        return None;
    }
    let relative = if crate::github::name(name) {
        Path::new(name)
    } else {
        let path = Path::new(name).strip_prefix(root).ok()?;
        if path.ends_with("SKILL.md") {
            path.parent()?
        } else {
            path
        }
    };
    if relative.as_os_str().is_empty() {
        return None;
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut dir = rustix::fs::open(root, flags, Mode::empty()).ok()?;
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return None;
        };
        dir = openat(&dir, part, flags | OFlags::NOFOLLOW, Mode::empty()).ok()?;
    }
    let check = || {
        let mut found = false;
        for entry in Dir::read_from(&dir).ok()? {
            match entry.ok()?.file_name().to_bytes() {
                b"." | b".." => (),
                b"SKILL.md" => found = true,
                _ => return None,
            }
        }
        found.then_some(())
    };
    check()?;
    let text = markdown_at(&dir, Path::new("SKILL.md"))?;
    check()?;
    Some(text)
}

#[test]
fn required_guidance_stays_beneath_the_declared_skill_root() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let folder = root.join("team/review");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("SKILL.md");
    fs::write(&file, "review instructions").unwrap();
    let original = file.metadata().unwrap();
    let read = |path: &Path| instruction_only(root, path.to_str().unwrap());
    assert_eq!(read(&folder).as_deref(), Some("review instructions"));
    assert_eq!(read(&file), read(&folder));
    assert!(read(&root.join("SKILL.md")).is_none());
    let config = root.join("config.toml");
    fs::write(&config, "[review]\nskills=['./team/review/SKILL.md']").unwrap();
    let resolved = crate::config::resolve(&config, None, Some("org/api")).unwrap();
    let mut blockers = Vec::new();
    assert_eq!(
        read_guidance(&resolved.settings.review, root, &mut blockers),
        ["review instructions"]
    );
    assert!(blockers.is_empty());
    assert!(instruction_only(Path::new("relative"), "review").is_none());
    assert!(read(&root.join("team/../team/review")).is_none());
    symlink(root.join("team"), root.join("alias")).unwrap();
    assert!(read(&root.join("alias/review")).is_none());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(unchanged(&original, &file.metadata().unwrap()).is_none());
    fs::write(&file, "changed").unwrap();
    assert!(unchanged(&original, &file.metadata().unwrap()).is_none());
    assert!(read(&folder).is_none());
    fs::remove_file(&file).unwrap();
    let criteria = root.join("criteria.md");
    symlink(&criteria, &file).unwrap();
    for value in ["", "rules\0private", &"x".repeat(65537), "approved"] {
        fs::write(&criteria, value).unwrap();
        assert_eq!(markdown(&criteria).is_some(), value == "approved");
        assert!(read(&folder).is_none());
    }
    assert!(markdown(&root.join("script.sh")).is_none());
    fs::remove_file(&file).unwrap();
    rustix::fs::mkfifoat(rustix::fs::CWD, &file, Mode::RUSR).unwrap();
    assert!(read(&folder).is_none());
}

pub struct Instructions {
    pub text: Vec<String>,
    pub model: String,
}

/// Call again at every launch. Never return partial instructions when any gate fails.
pub fn preflight(
    review: &Review,
    evidence: &Evidence,
    skills: &Path,
) -> Result<Instructions, Vec<&'static str>> {
    let mut blockers = evidence.blockers(review);
    let mut missing = Vec::new();
    let text = read_guidance(review, skills, &mut missing);
    blockers.extend(missing.iter().map(Requirement::reason));
    blockers.dedup();
    match &evidence.verified_model {
        Some(model) if blockers.is_empty() => Ok(Instructions {
            text,
            model: model.clone(),
        }),
        _ => Err(blockers),
    }
}

/// A simulation can check local requirements without probing an account.
/// This never grants permission to send context.
pub fn check_guidance(review: &Review) -> Result<(), &'static str> {
    preview_guidance(review).map(drop)
}

pub fn preview_guidance(review: &Review) -> Result<Vec<String>, &'static str> {
    let mut blockers = vec![];
    let text = read_guidance(review, &skills_root(), &mut blockers);
    blockers
        .first()
        .map_or(Ok(text), |failure| Err(failure.reason()))
}

pub fn personal_skill(name: &str) -> Option<String> {
    instruction_only(&skills_root(), name)
}
fn skills_root() -> PathBuf {
    crate::settings::location("XDG_CONFIG_HOME", ".config")
        .and_then(|d| d.parent().map(|p| p.join("opencode/skills")))
        .unwrap_or_default()
}

enum Requirement<'a> {
    Criteria(usize),
    Skill(usize, &'a str),
}
impl Requirement<'_> {
    fn reason(&self) -> &'static str {
        match self {
            Self::Criteria(_) => "Required criteria unavailable or unsafe / inspect Review setup",
            Self::Skill(..) => {
                "Required skill missing or has unverified components / inspect Review setup"
            }
        }
    }
    // Identify local paths by their position in the effective settings.
    // Never echo a directory, file contents or control characters.
    fn detail(&self) -> String {
        match self {
            Self::Criteria(n) => {
                format!("Criteria #{n} unavailable / check Markdown path and permissions")
            }
            Self::Skill(n, name) => {
                let label = if crate::github::name(name) {
                    format!(" · {name}")
                } else {
                    String::new()
                };
                format!(
                    "Skill #{n}{label} unavailable / check for a single non-executable SKILL.md"
                )
            }
        }
    }
}
fn read_guidance<'a>(
    review: &'a Review,
    skills: &Path,
    blockers: &mut Vec<Requirement<'a>>,
) -> Vec<String> {
    let mut text = vec![];
    for (index, file) in review.criteria.iter().flatten().enumerate() {
        match markdown(Path::new(file)) {
            Some(value) => text.push(value),
            None => blockers.push(Requirement::Criteria(index + 1)),
        }
    }
    for (index, name) in review.skills.iter().flatten().enumerate() {
        match instruction_only(skills, name) {
            Some(value) => text.push(value),
            None => blockers.push(Requirement::Skill(index + 1, name)),
        }
    }
    text
}

fn account(bytes: &[u8]) -> SignIn {
    // Typed fields reject duplicate keys. Skip identifiers and messages
    // unrelated to the decision, including the account label and auth URL.
    #[derive(serde::Deserialize)]
    struct Provider {
        id: String,
        connections: Vec<Connection>,
    }
    #[derive(serde::Deserialize)]
    struct Connection {
        #[serde(rename = "type")]
        kind: Option<String>,
        method: Option<String>,
        #[serde(default)]
        status: Reported,
    }
    #[derive(Default, serde::Deserialize)]
    struct Reported {
        status: State,
    }
    #[derive(Default, serde::Deserialize)]
    enum State {
        #[default]
        #[serde(skip)]
        Unreported,
        #[serde(rename = "needs_auth")]
        NeedsAuth,
    }
    let Ok(rows) = serde_json::from_slice::<Vec<Provider>>(bytes) else {
        return SignIn::Unknown;
    };
    let mut providers = rows.iter().filter(|row| row.id == "openai");
    let Some(provider) = providers.next() else {
        return SignIn::Unknown;
    };
    if providers.next().is_some() {
        return SignIn::Ambiguous;
    }
    let Some(first) = provider.connections.first() else {
        return SignIn::Unknown;
    };
    if provider.connections.len() != 1 {
        return SignIn::Ambiguous;
    }
    if matches!(first.status.status, State::NeedsAuth) {
        return SignIn::Rejected;
    }
    match (first.kind.as_deref(), first.method.as_deref()) {
        (Some("credential"), Some("oauth")) => SignIn::OAuth,
        (Some("env"), _) | (_, Some("key")) => SignIn::WrongBilling,
        _ => SignIn::Unknown,
    }
}

// Only the explicit readiness command may query OpenCode. Do not export
// credentials, forward project configuration, or print raw account metadata.
fn sign_in(binary: &Path, stop: &Probe) -> SignIn {
    probe(
        binary,
        std::time::Duration::from_secs(5),
        UnixStream::pair(),
        stop,
    )
}

fn probe(
    binary: &Path,
    timeout: std::time::Duration,
    pair: std::io::Result<(UnixStream, UnixStream)>,
    stop: &Probe,
) -> SignIn {
    metadata(
        binary,
        &["auth", "list", "--format", "json", "--standalone"],
        timeout,
        pair,
        stop,
    )
    .as_deref()
    .map_or(SignIn::Unknown, account)
}

fn metadata(
    binary: &Path,
    args: &[&str],
    timeout: std::time::Duration,
    pair: std::io::Result<(UnixStream, UnixStream)>,
    stop: &Probe,
) -> Option<Vec<u8>> {
    use std::os::fd::OwnedFd;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    // Drain while the process runs. A helper can inherit stdout and keep it
    // open after the CLI exits, so the deadline also applies to EOF.
    let Ok((reader, writer)) = pair.and_then(|(reader, writer)| {
        reader.set_nonblocking(true)?;
        Ok((reader, writer))
    }) else {
        return None;
    };
    let mut cmd = Command::new(binary);
    cmd.args(args)
        .process_group(0)
        .current_dir("/")
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(OwnedFd::from(writer));
    for key in [
        "HOME",
        "PATH",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    // Closing the panel waits only for an active subprocess. Configuration
    // reads before the probe and guidance reads after it hold no guard.
    let _running = stop.running.lock().unwrap();
    if stop.cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return None;
    }
    let child = cmd.spawn().ok()?;
    drop(cmd);
    finish_probe(child, reader, timeout, stop)
}

fn finish_probe(
    mut child: std::process::Child,
    mut reader: UnixStream,
    timeout: std::time::Duration,
    stop: &Probe,
) -> Option<Vec<u8>> {
    use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
    use std::time::{Duration, Instant};
    let group = Pid::from_child(&child);
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    let mut finished = false;
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    while Instant::now() < deadline && !stop.cancelled.load(std::sync::atomic::Ordering::Acquire) {
        match reader.read(&mut chunk) {
            Ok(0) => {
                // Observe exit without releasing the group leader's PID.
                // Helpers can redirect stdout and survive a successful CLI.
                match waitid(WaitId::Pid(group), options) {
                    Ok(Some(_)) => {
                        finished = true;
                        break;
                    }
                    Err(rustix::io::Errno::CHILD) => return None,
                    _ => (),
                }
            }
            Ok(n) if bytes.len() + n <= 65536 => {
                bytes.extend_from_slice(&chunk[..n]);
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
            _ => break,
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Signal before reaping on every path, including a clean exit.
    let cleanup = kill_process_group(group, Signal::KILL);
    if !finished {
        let _ = child.kill();
    }
    let success = child.wait().is_ok_and(|s| s.success());
    let cleaned = matches!(cleanup, Ok(()) | Err(rustix::io::Errno::SRCH));
    // Darwin excludes zombies when signaling a group. If only the
    // unreaped leader remains, kill returns EPERM. After wait, use
    // signal zero to confirm disappearance without targeting a reused PID.
    #[cfg(target_os = "macos")]
    let cleaned = cleaned
        || (cleanup == Err(rustix::io::Errno::PERM)
            && rustix::process::test_kill_process_group(group) == Err(rustix::io::Errno::SRCH));
    if finished && cleaned && success && !stop.cancelled.load(std::sync::atomic::Ordering::Acquire)
    {
        Some(bytes)
    } else {
        None
    }
}

// A concurrent fork can inherit the writable script descriptor until exec.
// Run the write-and-execute fixture alone to avoid ETXTBSY on Linux.
#[cfg(test)]
fn in_probe_process(test: &str) -> bool {
    if std::env::var_os("REDNIB_PROBE_TEST").is_some() {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("REDNIB_PROBE_TEST", "1")
        .args(["--exact", test])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && log.contains("1 passed"), "{log}");
    false
}

#[test]
fn readiness_bounds_output_and_waits_for_both_eof_and_success() {
    if !in_probe_process("managed::readiness_bounds_output_and_waits_for_both_eof_and_success") {
        return;
    }
    use std::{os::unix::fs::PermissionsExt, time::Duration};
    let home = tempfile::tempdir().unwrap();
    let binary = home.path().join("opencode");
    let check = |body: &str, timeout| {
        fs::write(&binary, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        probe(&binary, timeout, UnixStream::pair(), &Probe::default())
    };
    let oauth =
        r#"echo '[{"id":"openai","connections":[{"type":"credential","method":"oauth"}]}]'"#;
    let normal = Duration::from_secs(2);
    assert_eq!(sign_in(&binary, &Probe::default()), SignIn::Unknown);
    assert_eq!(
        check(&format!("printf '%60000s' ''\n{oauth}"), normal),
        SignIn::OAuth
    );
    assert_eq!(check(&format!("{oauth}\nexit 1"), normal), SignIn::Unknown);
    assert_eq!(
        check(&format!("{oauth}\nexec 1>&-\n/bin/sleep 0.1"), normal),
        SignIn::OAuth
    );
    assert_eq!(sign_in(&binary, &Probe::default()), SignIn::OAuth);
    assert_eq!(
        probe(
            &binary,
            normal,
            Err(std::io::Error::other("no descriptors")),
            &Probe::default()
        ),
        SignIn::Unknown
    );
    assert_eq!(
        check(&format!("{oauth}\nprintf '%65536s' ''"), normal),
        SignIn::Unknown
    );
}

#[test]
fn cancelling_readiness_reaps_the_probe_before_returning() {
    if !in_probe_process("managed::cancelling_readiness_reaps_the_probe_before_returning") {
        return;
    }
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let home = tempfile::tempdir().unwrap();
    let binary = home.path().join("opencode");
    fs::write(
        &binary,
        "#!/bin/sh\n/bin/sleep 10 &\necho started > \"$0.ready\"\nwait\n",
    )
    .unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    let stop = Probe::default();
    let pair = UnixStream::pair().unwrap();
    let observer = pair.0.try_clone().unwrap();
    std::thread::scope(|scope| {
        let job = scope.spawn(|| probe(&binary, Duration::from_secs(5), Ok(pair), &stop));
        let start = Instant::now();
        while !binary.with_extension("ready").exists() {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        let start = Instant::now();
        stop.cancel();
        assert_eq!(job.join().unwrap(), SignIn::Unknown);
        assert!(start.elapsed() < Duration::from_secs(1));
        eprintln!("Probe cancellation: {:?}", start.elapsed());
    });
    assert_eq!(drain_probe(observer), 0);
    fs::remove_file(binary.with_extension("ready")).unwrap();
    assert_eq!(sign_in(&binary, &stop), SignIn::Unknown);
    assert!(!binary.with_extension("ready").exists());
}

#[test]
fn lost_probe_ownership_rejects_otherwise_valid_metadata() {
    use std::io::Write;
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "exit 0"])
        .spawn()
        .unwrap();
    assert!(child.wait().unwrap().success());
    let (reader, mut writer) = UnixStream::pair().unwrap();
    writer
        .write_all(br#"[{"id":"openai","connections":[{"type":"credential","method":"oauth"}]}]"#)
        .unwrap();
    drop(writer);
    assert_eq!(
        finish_probe(
            child,
            reader,
            std::time::Duration::from_secs(1),
            &Probe::default()
        ),
        None
    );
}

#[test]
fn finished_probe_releases_helpers_even_when_they_redirect_stdout() {
    if !in_probe_process("managed::finished_probe_releases_helpers_even_when_they_redirect_stdout")
    {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let binary = home.path().join("opencode");
    let fifo = binary.with_extension("fifo");
    rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, Mode::RUSR | Mode::WUSR).unwrap();
    for (status, expected) in [(0, SignIn::OAuth), (1, SignIn::Unknown)] {
        let observer = fs::File::from(
            rustix::fs::open(
                &fifo,
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .unwrap(),
        );
        fs::write(
            &binary,
            format!(
                r#"#!/bin/sh
exec 3>"$0.fifo"
/bin/sleep 4 >&3 &
echo '[{{"id":"openai","connections":[{{"type":"credential","method":"oauth"}}]}}]'
exit {status}
"#
            ),
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(sign_in(&binary, &Probe::default()), expected);
        rustix::fs::fcntl_setfl(&observer, OFlags::empty()).unwrap();
        assert_eq!(drain_until_eof(observer), 0);
    }
}

#[test]
fn abandoned_probe_closes_the_helpers_inherited_stdout() {
    if !in_probe_process("managed::abandoned_probe_closes_the_helpers_inherited_stdout") {
        return;
    }
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    for response in [
        r#"echo '[{"id":"openai","connections":[{"type":"credential","method":"oauth"}]}]'"#,
        "printf '%65537s' ''",
    ] {
        let home = tempfile::tempdir().unwrap();
        let binary = home.path().join("opencode");
        fs::write(
            &binary,
            format!("#!/bin/sh\n/bin/sleep 5 &\necho $! > \"$0.pid\"\n{response}\n"),
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        let pair = UnixStream::pair().unwrap();
        let observer = pair.0.try_clone().unwrap();
        let start = Instant::now();
        assert_eq!(
            probe(
                &binary,
                Duration::from_millis(300),
                Ok(pair),
                &Probe::default()
            ),
            SignIn::Unknown
        );
        assert!(home.path().join("opencode.pid").exists());
        // EOF requires every inherited writer to close, including the helper
        // whose parent has already exited. Drain any excess response bytes.
        drain_probe(observer);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}

#[cfg(test)]
fn drain_probe(observer: UnixStream) -> u64 {
    observer.set_nonblocking(false).unwrap();
    drain_until_eof(observer)
}

#[cfg(test)]
fn drain_until_eof(mut observer: impl Read + Send + 'static) -> u64 {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::io::copy(&mut observer, &mut std::io::sink()));
    });
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .expect("probe helper still holds stdout")
        .unwrap()
}

#[test]
fn readiness_requires_one_recognized_openai_connection() {
    assert_eq!(account(b"[]"), SignIn::Unknown);
    assert_eq!(
        account(br#"[{"id":"openai","connections":[]},{"id":"openai","connections":[]}]"#),
        SignIn::Ambiguous
    );
    for invalid in [
        r#"[{"id":"openai","connections":[{"type":"credential","method":"oauth","status":{"status":""}}]}]"#,
        r#"[{"id":"openai","connections":[{"type":"credential","method":"key","method":"oauth"}]}]"#,
        r#"[{"id":"openai","connections":[{"type":"credential","method":"oauth","status":{"status":"unknown","message":"private"}}]}]"#,
        r#"[{"id":"openai","connections":null},{"id":"openai","connections":[{"type":"credential","method":"oauth"}]}]"#,
        r#"[{"id":"openai","connections":[{"type":"credential","method":"oauth","status":false}]}]"#,
    ] {
        assert_ne!(account(invalid.as_bytes()), SignIn::OAuth);
    }
    for (connections, expected) in [
        ("[]", SignIn::Unknown),
        ("[{},{}]", SignIn::Ambiguous),
        (
            r#"[{"type":"credential","method":"oauth","status":{"status":"needs_auth"}}]"#,
            SignIn::Rejected,
        ),
        (
            r#"[{"type":"credential","method":"key"}]"#,
            SignIn::WrongBilling,
        ),
        (r#"[{"type":"env"}]"#, SignIn::WrongBilling),
        (
            r#"[{"type":"credential","method":"unknown"}]"#,
            SignIn::Unknown,
        ),
    ] {
        let input = format!(
            r#"[{{"id":"other","connections":[{{}}]}},{{"id":"openai","connections":{connections}}}]"#
        );
        assert_eq!(account(input.as_bytes()), expected);
    }
    assert_eq!(account(b"not json"), SignIn::Unknown);
}

#[derive(Default)]
pub struct Probe {
    cancelled: std::sync::atomic::AtomicBool,
    running: std::sync::Mutex<()>,
}
impl Probe {
    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Release);
        drop(self.running.lock().unwrap());
    }
}
fn model_status(binary: Option<&Path>, requested: &str, stop: &Probe) -> String {
    if !requested
        .strip_prefix("openai/")
        .is_some_and(crate::github::name)
    {
        return "Unsupported review model / expected openai/model".into();
    }
    let bytes = binary.and_then(|path| {
        metadata(
            path,
            &["models", "--standalone"],
            std::time::Duration::from_secs(5),
            UnixStream::pair(),
            stop,
        )
    });
    let unavailable = "OpenCode model list unavailable";
    let Some(list) = bytes
        .as_deref()
        .and_then(|raw| std::str::from_utf8(raw).ok())
    else {
        return unavailable.into();
    };
    let mut found = false;
    for entry in list.lines() {
        if !entry.split_once('/').is_some_and(|(provider, id)| {
            crate::github::name(provider)
                && !id.is_empty()
                && !id.contains([' ', '\t', '\0', '\x1b'])
        }) {
            return unavailable.into();
        }
        if entry == requested {
            if found {
                return "Ambiguous review model / check OpenCode settings".into();
            }
            found = true;
        }
    }
    if found {
        format!("Review model · {requested} listed / access unverified")
    } else if list.is_empty() {
        unavailable.into()
    } else {
        format!("Review model · {requested} missing / check OpenCode settings")
    }
}

#[test]
fn review_model_discovery_is_exact_and_never_grants_access() {
    if !in_probe_process("managed::review_model_discovery_is_exact_and_never_grants_access") {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let binary = home.path().join("opencode");
    let stop = Probe::default();
    let requested = "openai/review";
    let check = |models: &str| {
        fs::write(
            &binary,
            format!("#!/bin/sh\n[ \"$*\" = 'models --standalone' ] || exit 1\n{models}\n"),
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        model_status(Some(&binary), requested, &stop)
    };
    for invalid in ["other/review", "openai/", "openai/private\ntext", "review"] {
        assert!(model_status(None, invalid, &stop).starts_with("Unsupported"));
    }
    for (script, expected) in [
        ("echo openai/review", "listed / access unverified"),
        ("echo other/review; echo openai/review-small", "missing"),
        ("echo openai/review; echo openai/review", "Ambiguous"),
        ("echo openai/review; echo private", "unavailable"),
        ("echo openai/review; exit 1", "unavailable"),
        ("printf '\\377'", "unavailable"),
        ("exit 0", "unavailable"),
    ] {
        let result = check(script);
        assert!(
            result.contains(expected) && !result.contains("private"),
            "{result}"
        );
    }
    stop.cancel();
    assert!(check("echo openai/review").contains("unavailable"));
}

fn installed_binary() -> Option<PathBuf> {
    executable("opencode")
}
fn executable(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|p| p.is_file())
    })
}
pub fn installed_status(review: &Review, stop: &Probe) -> String {
    let binary = installed_binary();
    // No supported proof yet binds the installed subscription to a restricted
    // standalone process. Never export auth or treat a CLI on PATH as proof.
    let evidence = Evidence {
        installed: binary.is_some(),
        sign_in: binary
            .as_deref()
            .map_or(SignIn::Unknown, |b| sign_in(b, stop)),
        verified_model: None,
        policy_verified: false,
        isolation_verified: false,
        renewal_verified: false,
        provider_only: false,
        platform_enabled: false,
    };
    let mut missing = Vec::new();
    read_guidance(review, &skills_root(), &mut missing);
    let mut lines = vec!["Manual review available / No inference requested\n".to_owned()];
    if let Some(requested) = review.model.as_deref() {
        lines.push(model_status(binary.as_deref(), requested, stop));
    }
    lines.extend(missing.iter().map(Requirement::detail));
    lines.extend(evidence.blockers(review).into_iter().map(String::from));
    lines.join("\n")
}

#[test]
fn missing_runtime_preserves_manual_review() {
    let home = tempfile::tempdir().unwrap();
    if std::env::var_os("PATH").is_none() {
        assert!(
            installed_status(&Review::default(), &Probe::default())
                .contains("Manual review available")
        );
        return;
    }
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.env_clear().env("HOME", home.path());
    command.envs(std::env::vars_os().filter(|(key, _)| key == "LLVM_PROFILE_FILE"));
    assert!(
        command
            .args([
                "--exact",
                "managed::missing_runtime_preserves_manual_review"
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn recheck_before_each_release() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let dir = root.join("review");
    fs::create_dir(&dir).unwrap();
    let skill = dir.join("SKILL.md");
    fs::write(&skill, "check paths").unwrap();
    let criteria = root.join("criteria.md");
    fs::write(&criteria, "first").unwrap();
    let review = Review {
        skills: Some(vec!["review".into()]),
        criteria: Some(vec![criteria.to_string_lossy().into_owned()]),
        ..Default::default()
    };
    let mut evidence = Evidence {
        installed: true,
        sign_in: SignIn::Subscription(1),
        verified_model: Some("test/fixture".into()),
        policy_verified: true,
        isolation_verified: true,
        renewal_verified: true,
        provider_only: true,
        platform_enabled: true,
    };
    let read = |e: &Evidence| preflight(&review, e, root).map(|v| v.text);
    assert_eq!(read(&evidence).unwrap(), ["first", "check paths"]);
    fs::write(&skill, "updated").unwrap();
    assert_eq!(read(&evidence).unwrap()[1], "updated");
    fs::write(dir.join("run.sh"), "secret-sentinel").unwrap();
    assert!(
        !read(&evidence)
            .unwrap_err()
            .join("")
            .contains("secret-sentinel")
    );
    fs::remove_file(dir.join("run.sh")).unwrap();
    for state in [
        SignIn::Unknown,
        SignIn::OAuth,
        SignIn::WrongBilling,
        SignIn::Expired,
        SignIn::Rejected,
        SignIn::Quota,
        SignIn::Offline,
        SignIn::Revoked,
        SignIn::Ambiguous,
    ] {
        evidence.sign_in = state;
        assert!(read(&evidence).is_err());
    }
    evidence.sign_in = SignIn::Subscription(1);
    evidence.policy_verified = false;
    assert!(read(&evidence).is_err());
    evidence.policy_verified = true;
    evidence.installed = false;
    assert!(read(&evidence).is_err());
    evidence.installed = true;
    fs::remove_file(criteria).unwrap();
    assert!(read(&evidence).is_err());
}
