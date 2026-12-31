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
        if self.args == ["init"] {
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
