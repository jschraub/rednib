use crate::repository::{Stop, Store};
use rednib_core::comparison::Pins;
use schemars::JsonSchema;
use serde::Deserialize;
use std::{io, path::PathBuf};
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Strategy {
    Remote,
    #[default]
    OnDemand,
    Prefetch,
    Full,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Auto,
    Ssh,
    Https,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Fetch {
    pub editor: Vec<String>,
    pub terminal: Vec<String>,
    pub collapse: Vec<String>,
    pub strategy: Strategy,
    pub transport: Transport,
    pub threshold_mb: u64,
    pub seed: Option<PathBuf>,
    pub roots: Vec<PathBuf>,
    pub depth: u8,
    pub prefetch: Vec<String>,
}
impl Default for Fetch {
    fn default() -> Self {
        Self {
            editor: vec![],
            terminal: vec![],
            collapse: [
                "vendor/",
                "node_modules/",
                ".min.",
                ".lock",
                "-lock.json",
                "generated/",
            ]
            .map(str::to_owned)
            .into(),
            strategy: Strategy::OnDemand,
            transport: Transport::Auto,
            threshold_mb: 500,
            seed: None,
            roots: vec![],
            depth: 2,
            prefetch: vec!["direct".into()],
        }
    }
}
impl Fetch {
    pub fn command(
        &self,
        store: &Store,
        action: &str,
        pins: Option<&Pins>,
        stop: &Stop,
    ) -> io::Result<String> {
        if action == "status" {
            return Ok(format!(
                "{} / {:?} / {}",
                store.repo,
                self.strategy,
                store.status()?
            ));
        }
        if self.strategy == Strategy::Remote {
            return Err(io::Error::other("Remote only: Git transfers disabled"));
        }
        if action == "verify" {
            store.verify(stop).map_err(|e| {
                io::Error::other(format!("Verification failed: {e}. Use repo repair"))
            })?;
            return store.status();
        }
        if action == "repair" {
            return store.repair(stop);
        }
        if let Some(args) = action.strip_prefix("worktree ") {
            return store.worktree(self, args, pins);
        }
        if action == "discover" {
            let mut paths = vec![];
            for root in &self.roots {
                paths.extend(store.discover(root, self.depth, stop)?)
            }
            return Ok(format!("Matching clones: {paths:?}"));
        }
        let rebuild = action == "rebuild --confirm";
        if action == "rebuild" {
            return Err(io::Error::other(
                "Unknown download and storage cost; previous generation retained. Use repo rebuild --confirm",
            ));
        }
        let confirmed = action == "fetch --confirm" || rebuild;
        if !confirmed && action != "fetch" {
            return Err(io::Error::other(
                "Use repo status, discover or fetch [--confirm]",
            ));
        }
        let last;
        let pins = match pins {
            Some(p) => p,
            None => {
                last = if rebuild {
                    store.cached_pins().or_else(|_| store.last_pins())?
                } else {
                    store.last_pins()?
                };
                &last
            }
        };
        if !rebuild
            && store.cached_pins().as_ref().is_ok_and(|p| p == pins)
            && store.verify(stop).is_ok()
            && (self.strategy != Strategy::Full || store.status()?.ends_with("/ 0 missing objects"))
        {
            return store.status();
        }
        if let Some(seed) = &self.seed
            && let Ok(n) = store.seed(pins, seed, stop)
        {
            return Ok(format!("Verified local transfer: {n} bytes"));
        }
        if !confirmed {
            return Err(io::Error::other(format!(
                "Unknown size, possible full transfer (limit {} MB). Use repo fetch --confirm",
                self.threshold_mb
            )));
        }
        let size = store.fetch(
            pins,
            self.transport == Transport::Ssh,
            self.strategy == Strategy::Full,
            true,
            stop,
        )?;
        Ok(format!("Verified {size} bytes / {}", pins.label()))
    }
}
#[test]
fn remote_and_inspection_never_create_a_cache() {
    let home = tempfile::tempdir().unwrap();
    let store = Store::new(home.path(), "w", "sam", "org/ui").unwrap();
    let settings = Fetch {
        strategy: Strategy::Remote,
        ..Default::default()
    };
    let stop = Stop::default();
    assert!(
        settings
            .command(&store, "fetch --confirm", None, &stop)
            .is_err()
    );
    assert!(
        settings
            .command(&store, "status", None, &stop)
            .unwrap()
            .contains("No cache")
    );
    assert_eq!(home.path().read_dir().unwrap().count(), 0);
}
