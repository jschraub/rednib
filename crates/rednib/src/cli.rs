use rednib_infra::{config, settings};
use std::{
    io::{self, Write},
    path::PathBuf,
};
pub struct Options {
    pub file: PathBuf,
    pub workspace: Option<String>,
    pub args: Vec<String>,
}
impl Options {
    pub fn read() -> io::Result<Self> {
        let mut args = vec![];
        let mut file = None;
        let mut workspace = None;
        let mut input = std::env::args().skip(1);
        if !cfg!(test) {
            while let Some(arg) = input.next() {
                match arg.as_str() {
                    "--config" => {
                        file = Some(PathBuf::from(
                            input.next().ok_or(io::Error::other("Missing path"))?,
                        ))
                    }
                    "--workspace" => {
                        if workspace.is_some() {
                            return Err(io::Error::other("Choose one workspace"));
                        }
                        workspace = Some(input.next().ok_or(io::Error::other("Missing workspace"))?)
                    }
                    _ => args.push(arg),
                }
            }
        }
        if file.as_ref().is_some_and(|f| !f.is_file()) && args != ["init"] {
            return Err(io::Error::other("Check --config path"));
        }
        let file = file
            .or_else(|| {
                settings::location("XDG_CONFIG_HOME", ".config").map(|p| p.join("config.toml"))
            })
            .ok_or(io::Error::other("Set --config"))?;
        Ok(Self {
            file,
            workspace,
            args,
        })
    }
    pub fn offline(&self) -> io::Result<bool> {
        if self.args.first().is_some_and(|a| a == "database") {
            use rednib_infra::backup;
            let resolved = config::resolve(&self.file, self.workspace.as_deref(), None)
                .map_err(io::Error::other)?;
            let root = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or(io::Error::other("Missing state directory"))?;
            let dir = root.join(rednib_infra::workspaces::storage(
                &root, &self.file, &resolved,
            )?);
            let db = dir.join("reviews.sqlite");
            match self.args[1..]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                ["doctor"] => {
                    let _guard = rednib_infra::storage::guard(&dir, false)?;
                    backup::ready(&dir)?;
                    println!("{}", backup::doctor(&db)?)
                }
                ["backup", path] => {
                    let _guard = rednib_infra::storage::guard(&dir, false)?;
                    backup::ready(&dir)?;
                    backup::backup(&db, std::path::Path::new(path))?;
                    println!("Verified backup")
                }
                ["recover-restore", "--confirm"] => println!("{}", backup::recover_restore(&dir)?),
                ["restore", path, "--confirm"] => println!(
                    "Restored. Original retained at {}",
                    backup::restore(&dir, std::path::Path::new(path))?.display()
                ),
                _ => {
                    return Err(io::Error::other(
                        "Use database doctor, backup PATH or restore PATH --confirm",
                    ));
                }
            }
            return Ok(true);
        }
        if self.args.starts_with(&["storage".into(), "purge".into()]) {
            let mut args = self.args[2..].iter();
            let mut repo = None;
            let (mut all, mut dry, mut yes, mut discard) = (false, false, false, false);
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--repo" if repo.is_none() => {
                        repo = Some(
                            args.next()
                                .ok_or(io::Error::other("Missing repository"))?
                                .as_str(),
                        )
                    }
                    "--all" => all = true,
                    "--dry-run" => dry = true,
                    "--yes" => yes = true,
                    "--discard-modified" => discard = true,
                    _ => return Err(io::Error::other("Invalid purge argument")),
                }
            }
            if all == self.workspace.is_some() || all && repo.is_some() || dry && yes {
                return Err(io::Error::other(
                    "Specify --workspace NAME [--repo OWNER/REPO] or --all; preview with --dry-run",
                ));
            }
            let root = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or(io::Error::other("Missing state directory"))?;
            let id = if all {
                None
            } else {
                let resolved = config::resolve(&self.file, self.workspace.as_deref(), None)
                    .map_err(io::Error::other)?;
                Some(rednib_infra::workspaces::existing(
                    &root, &self.file, &resolved,
                )?)
            };
            let run = |apply| {
                rednib_infra::storage::purge(
                    &root,
                    id.as_deref(),
                    repo,
                    crate::live::now(),
                    discard,
                    apply,
                )
            };
            for label in run(false)? {
                println!("Permanent purge preview: {label}")
            }
            if dry {
                return Ok(true);
            }
            if !yes {
                return Err(io::Error::other(
                    "No changes / repeat with --yes to permanently delete the selected local data",
                ));
            }
            for label in run(true)? {
                println!("Purged: {label}")
            }
            return Ok(true);
        }
        if self.args.first().is_some_and(|s| s == "storage") {
            let mut rest = self.args.iter().skip(2);
            let mut scoped = false;
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--repo" if !scoped => {
                        scoped = true;
                        rest.next().ok_or(io::Error::other("Missing repository"))?;
                    }
                    "--dry-run" => (),
                    _ => {
                        return Err(io::Error::other(
                            "Use storage status or clean [--repo OWNER/REPO] [--dry-run]",
                        ));
                    }
                }
            }
            let resolved = config::resolve(&self.file, self.workspace.as_deref(), None)
                .map_err(io::Error::other)?;
            let root = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or(io::Error::other("Missing state directory"))?;
            let id = rednib_infra::workspaces::existing(&root, &self.file, &resolved)?;
            let repo = self
                .args
                .windows(2)
                .find(|w| w[0] == "--repo")
                .map(|w| w[1].as_str());
            if self.args.last().is_some_and(|s| s == "--repo")
                || repo.is_some_and(|s| !rednib_infra::github::repository(s))
            {
                return Err(io::Error::other("Specify --repo OWNER/REPO"));
            }
            let apply = match self.args.get(1).map(String::as_str) {
                Some("status") => false,
                Some("clean") => !self.args.iter().any(|s| s == "--dry-run"),
                _ => return Err(io::Error::other("Use storage status or clean [--dry-run]")),
            };
            println!(
                "{id}: {}",
                rednib_infra::storage::maintain(&root.join(&id), repo, crate::live::now(), apply)?
                    .summary()
            );
            return Ok(true);
        }
        if self.args == ["sessions"]
            || self
                .args
                .first()
                .is_some_and(|a| matches!(a.as_str(), "recover" | "export"))
        {
            let resolved = config::resolve(&self.file, self.workspace.as_deref(), None)
                .map_err(io::Error::other)?;
            let root = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or(io::Error::other("Missing state directory"))?;
            let id = rednib_infra::workspaces::storage(&root, &self.file, &resolved)?;
            let mut db = crate::local::journal(&id)?;
            if self.args[0] == "export" {
                use rednib_infra::export;
                let session = db.load(self.args.get(1).and_then(|v| v.parse().ok()).ok_or(
                    io::Error::other("Use export ID [--format FORMAT] [--output PATH]"),
                )?)?;
                let mut args = self.args[2..].iter().map(String::as_str);
                let mut scope = export::Selection::default();
                let mut output = None;
                let mut format = None;
                while let Some(arg) = args.next() {
                    match arg {
                        "--notes" => scope.notes = true,
                        "--instructions" => scope.instructions = true,
                        "--excerpts" => scope.excerpts = true,
                        "--output" if output.is_none() => {
                            output = Some(
                                args.next()
                                    .filter(|s| !s.starts_with("--"))
                                    .ok_or(io::Error::other("Missing export destination"))?,
                            )
                        }
                        "--format" if format.is_none() => {
                            format = Some(
                                args.next()
                                    .ok_or(io::Error::other("Missing export format"))?,
                            )
                        }
                        _ => return Err(io::Error::other("Invalid export option")),
                    }
                }
                if scope.notes || scope.instructions || scope.excerpts {
                    if resolved.workspace.restrict_export {
                        return Err(io::Error::other("Workspace restricts sensitive exports"));
                    }
                    eprintln!("Includes sensitive local material");
                }
                let text = export::render(&session, format.unwrap_or("markdown"), &scope)?;
                if let Some(path) = output {
                    export::write(std::path::Path::new(path), &text)?
                } else {
                    println!(
                        "{}",
                        text.chars()
                            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
                            .collect::<String>()
                    )
                }
                return Ok(true);
            }
            if self.args[0] == "recover" {
                let n = self
                    .args
                    .get(1)
                    .and_then(|v| v.parse().ok())
                    .ok_or(io::Error::other("Use recover ID"))?;
                db.recover(n)?;
                println!("Recovered {n} / resume {n}");
                return Ok(true);
            }
            for (id, label) in db.list()? {
                println!("{id}  {label}")
            }
            return Ok(true);
        }
        if self
            .args
            .first()
            .is_some_and(|arg| matches!(arg.as_str(), "repo" | "worktree"))
        {
            let resolved = config::resolve(&self.file, self.workspace.as_deref(), None)
                .map_err(io::Error::other)?;
            let root = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or(io::Error::other("Missing state directory"))?;
            let id = rednib_infra::workspaces::storage(&root, &self.file, &resolved)?;
            let workspace = &resolved.workspace;
            let _guard = if root.join(&id).exists() {
                Some(rednib_infra::storage::guard(&root.join(&id), false)?)
            } else {
                None
            };
            let login = self
                .args
                .windows(2)
                .find(|a| a[0] == "--github")
                .map(|a| &a[1])
                .or(workspace.github.as_ref())
                .ok_or(io::Error::other("Specify --github LOGIN"))?;
            let mut action = self.args.get(1).cloned().unwrap_or_else(|| "status".into());
            if self.args[0] == "worktree" {
                let rest = self
                    .args
                    .iter()
                    .skip(3)
                    .take_while(|v| *v != "--github")
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ");
                action = format!("worktree {action} {rest}").trim_end().into();
            }
            if self.args.iter().any(|a| a == "--confirm") {
                action.push_str(" --confirm")
            }
            let repos = self
                .args
                .get(2)
                .filter(|a| !a.starts_with('-'))
                .map(std::slice::from_ref)
                .unwrap_or(&workspace.repositories);
            if repos.is_empty() {
                return Err(io::Error::other(
                    "Specify OWNER/REPO or configure repositories",
                ));
            }
            for repo in repos {
                let store = rednib_infra::repository::Store::new(&root, &id, login, repo)?;
                println!(
                    "{}",
                    workspace.fetch_for(repo).command(
                        &store,
                        &action,
                        None,
                        &Default::default()
                    )?
                );
            }
            return Ok(true);
        }
        if self.args.first().is_some_and(|a| a == "doctor") {
            let s = config::resolve(&self.file, self.workspace.as_deref(), None)
                .map_err(io::Error::other)?;
            let installed = std::env::var_os("PATH")
                .is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join("gh").is_file()));
            println!(
                "Workspace {} / gh present: {installed} / configured account: {}",
                s.label,
                s.workspace.github.is_some()
            );
            if self.args == ["doctor", "--network"] {
                let login = s
                    .workspace
                    .github
                    .ok_or(io::Error::other("Configure github first"))?;
                rednib_infra::github::Github::authenticate(
                    &login,
                    &s.workspace
                        .credentials
                        .get(&login)
                        .cloned()
                        .unwrap_or_default(),
                )
                .map_err(|e| io::Error::other(e.advice()))?;
                println!("Verified @{login}");
            }
        } else if self.args == ["init"] {
            if let Some(parent) = self.file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::File::create_new(&self.file)?
                .write_all(b"[workspace]\n# github = \"your-login\"\nrepositories = []\n")?;
            println!("Created {}", self.file.display());
        } else if self.args == ["config", "schema"] {
            println!("{}", config::schema());
        } else if self.args.first().is_some_and(|a| a == "config") {
            let resolved = config::resolve(
                &self.file,
                self.workspace.as_deref(),
                self.args.get(2).map(String::as_str),
            )
            .map_err(io::Error::other)?;
            crate::keys::Keymap::resolve(&resolved.settings.keyboard).map_err(io::Error::other)?;
            match self.args.get(1).map(String::as_str) {
                Some("show") => println!("{}", resolved.explanation),
                Some("validate") => println!("Configuration valid"),
                _ => return Err(io::Error::other("Use config show, validate or schema")),
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
