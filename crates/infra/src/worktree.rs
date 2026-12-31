use crate::{
    repository::{Store, git, nonce},
    strategy::Fetch,
};
use rednib_core::comparison::{Commit, Pins};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Error},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Serialize, Deserialize)]
struct Checkout {
    generation: String,
    head: Commit,
    keep: bool,
    sparse: Option<String>,
}
fn checked(dir: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let result = git(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "core.symlinks=false",
            "-c",
            "submodule.recurse=false",
            "-c",
            "protocol.allow=never",
        ])
        .args(args)
        .output()?;
    if result.status.success() {
        Ok(result.stdout)
    } else {
        Err(Error::other(
            "Worktree unavailable; verify pins and fetch missing blobs before checkout",
        ))
    }
}
fn collision_check(dir: &Path, head: &Commit) -> io::Result<()> {
    let names = checked(dir, &["ls-tree", "-rz", "--name-only", head.id()])?;
    let mut seen = BTreeSet::new();
    for raw in names.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let path = std::str::from_utf8(raw)
            .map_err(|_| Error::other("Non-UTF8 path: use object reads"))?;
        if path.chars().any(char::is_control)
            || path
                .split('/')
                .any(|s| s.eq_ignore_ascii_case(".git") || matches!(s, "." | ".." | ""))
            || !seen.insert(path.to_lowercase())
        {
            return Err(Error::other("Unsafe or colliding path: use object reads"));
        }
    }
    Ok(())
}
impl Store {
    pub(crate) fn check_removal(&self, discard: bool) -> io::Result<()> {
        let root = self.directory();
        if !root.exists() {
            return Ok(());
        }
        for e in fs::read_dir(root)? {
            let path = e?.path();
            if path.extension().is_some_and(|e| e == "json") {
                continue;
            }
            let id = path.file_name().unwrap().to_string_lossy();
            self.check_checkout(&id, discard)?;
        }
        Ok(())
    }
    pub(crate) fn check_checkout(&self, id: &str, discard: bool) -> io::Result<()> {
        let (info, dir, _) = self.inspect(id)?;
        if info.keep {
            return Err(Error::other("Kept or active worktree"));
        }
        if !discard
            && (!checked(
                &dir,
                &[
                    "status",
                    "--porcelain",
                    "--ignored",
                    "--untracked-files=all",
                ],
            )?
            .is_empty()
                || checked(&dir, &["rev-parse", "HEAD"])?.strip_suffix(b"\n")
                    != Some(info.head.id().as_bytes()))
        {
            return Err(Error::other(
                "Modified worktree requires --discard-modified",
            ));
        }
        Ok(())
    }
    fn directory(&self) -> PathBuf {
        self.root.join("checkouts")
    }
    fn inspect(&self, id: &str) -> io::Result<(Checkout, PathBuf, PathBuf)> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err(Error::other("Expected worktree ID"));
        }
        let root = self.directory();
        let meta = root.join(format!("{id}.json"));
        let data: Checkout = serde_json::from_slice(&fs::read(&meta)?)?;
        if !data.generation.starts_with("generation-") || data.generation.contains('/') {
            return Err(Error::other("Unexpected generation"));
        }
        let dir = root.join(id);
        if dir.is_symlink() || !dir.is_dir() {
            return Err(Error::other("Missing managed worktree"));
        }
        let common = checked(
            &dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        if common.strip_suffix(b"\n")
            != Some(
                self.root
                    .join(&data.generation)
                    .canonicalize()?
                    .as_os_str()
                    .as_encoded_bytes(),
            )
        {
            return Err(Error::other("Worktree belongs to another cache"));
        }
        Ok((data, dir, meta))
    }
    fn create(&self, pins: &Pins, sparse: Option<&str>) -> io::Result<String> {
        let gitdir = self.current()?;
        collision_check(&gitdir, &pins.head)?;
        let root = self.directory();
        fs::create_dir_all(&root)?;
        let id = nonce();
        let path = root.join(&id);
        let dest = path
            .to_str()
            .ok_or(Error::other("Invalid checkout location"))?;
        checked(
            &gitdir,
            &[
                "worktree",
                "add",
                "--no-checkout",
                "--detach",
                dest,
                pins.head.id(),
            ],
        )?;
        let info = Checkout {
            generation: gitdir.file_name().unwrap().to_string_lossy().into_owned(),
            head: pins.head.clone(),
            keep: false,
            sparse: sparse.map(str::to_owned),
        };
        fs::write(root.join(format!("{id}.json")), serde_json::to_vec(&info)?)?;
        if let Some(scope) = sparse {
            checked(&path, &["sparse-checkout", "set", "--cone", "--", scope])?;
        }
        checked(&path, &["checkout", "--detach", pins.head.id()])?;
        Ok(id)
    }
    pub fn worktree(
        &self,
        policy: &Fetch,
        request: &str,
        pins: Option<&Pins>,
    ) -> io::Result<String> {
        let (action, rest) = request.split_once(' ').unwrap_or((request, ""));
        let (id, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        if matches!(action, "list" | "clean") {
            let mut rows = vec![];
            if !self.directory().exists() {
                return Ok("No worktrees".into());
            }
            for e in fs::read_dir(self.directory())? {
                let path = e?.path();
                if path.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                let id = path.file_stem().unwrap().to_string_lossy();
                let age = path.metadata()?.modified()?.elapsed().unwrap_or_default();
                let operation = if action == "clean" && age.as_secs() >= 86400 {
                    "remove"
                } else {
                    "inspect"
                };
                let status = self
                    .worktree(policy, &format!("{operation} {id}"), None)
                    .unwrap_or_else(|e| e.to_string());
                rows.push(format!("{id} {status}"));
            }
            return Ok(rows.join("\n"));
        }
        let _lock = self.lock()?;
        if action == "create" {
            let last;
            let pins = if let Some(p) = pins {
                p
            } else {
                last = self.last_pins()?;
                &last
            };
            return self.create(pins, (!rest.is_empty()).then_some(rest));
        }
        let (mut info, dir, meta) = self.inspect(id)?;
        let dirty = !checked(
            &dir,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignored=matching",
            ],
        )?
        .is_empty()
            || checked(&dir, &["rev-parse", "HEAD"])?.strip_suffix(b"\n")
                != Some(info.head.id().as_bytes());
        match action {
            "inspect" => {
                return Ok(format!(
                    "{} / {} / modified={dirty} keep={} scope={:?}",
                    dir.display(),
                    info.head.short(),
                    info.keep,
                    info.sparse
                ));
            }
            "keep" => info.keep = true,
            "release" => info.keep = false,
            "expand" if !dirty => {
                if arg.is_empty() {
                    checked(&dir, &["sparse-checkout", "disable"])?;
                    info.sparse = None;
                } else {
                    checked(&dir, &["sparse-checkout", "add", "--", arg])?;
                    info.sparse = Some(format!("{} {arg}", info.sparse.unwrap_or_default()))
                }
            }
            "remove" if !info.keep && !dirty => {
                checked(
                    &self.root.join(info.generation),
                    &[
                        "worktree",
                        "remove",
                        dir.to_str().ok_or(Error::other("Invalid path"))?,
                    ],
                )?;
                fs::remove_file(meta)?;
                return Ok("Removed".into());
            }
            "editor" | "terminal" => {
                let argv = if action == "editor" {
                    &policy.editor
                } else {
                    &policy.terminal
                };
                let (program, arguments) = argv
                    .split_first()
                    .ok_or(Error::other("Configure an external tool first"))?;
                if !Path::new(program).is_absolute() {
                    return Err(Error::other("Configure an absolute tool path"));
                }
                let mut cmd = Command::new(program);
                cmd.args(arguments)
                    .current_dir(&dir)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if action == "editor" && !arg.is_empty() {
                    let (name, line) = arg.rsplit_once(':').unwrap_or((arg, "1"));
                    let file = dir.join(name).canonicalize()?;
                    if !file.starts_with(dir.canonicalize()?) || !file.is_file() {
                        return Err(Error::other("File outside checkout coverage"));
                    }
                    cmd.arg(format!(
                        "{}:{}",
                        file.display(),
                        line.parse::<usize>().map_err(Error::other)?
                    ));
                }
                info.keep = true;
                fs::write(&meta, serde_json::to_vec(&info)?)?;
                if !cmd.status()?.success() {
                    return Err(Error::other("External tool failed"));
                }
            }
            "remove" | "expand" => {
                return Err(Error::other(
                    "Protected checkout; check changes and keep status",
                ));
            }
            _ => {
                return Err(Error::other(
                    "Use list, create, inspect, expand, editor, terminal, keep, release, remove or clean",
                ));
            }
        }
        fs::write(meta, serde_json::to_vec(&info)?)?;
        Ok(format!("{} / keep={}", dir.display(), info.keep))
    }
}
