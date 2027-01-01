use crate::github::{Failure, Github};
use rednib_app::hosts::{ReviewHost, Snapshot};
use rednib_core::{comparison::Commit, discussion::Discussion, inbox::Pull};
use std::sync::{Arc, atomic::AtomicBool, mpsc};

pub struct Connection<'a> {
    pub login: &'a str,
    pub uid: u64,
    pub token_env: Option<&'a str>,
    pub github: &'a dyn Fn() -> Result<Github, Failure>,
    pub stop: Arc<AtomicBool>,
}
type Reader<'a> = Box<dyn ReviewHost<Failure = Failure> + 'a>;
pub struct Provider {
    pub domain: &'static str,
    pub full_tree: bool,
    pub connect: for<'a> fn(Connection<'a>) -> Reader<'a>,
}
const BUILTINS: &[Provider] = &[
    Provider {
        domain: "github.com",
        full_tree: true,
        connect: |c| Box::new(Hub(c)),
    },
    Provider {
        domain: "gitlab.com",
        full_tree: false,
        connect: |c| Box::new(Lab(c)),
    },
];
pub fn provider(domain: &str) -> Result<&'static Provider, Failure> {
    let mut matches = BUILTINS.iter().filter(|p| p.domain == domain);
    match (matches.next(), matches.next()) {
        (Some(p), None) => Ok(p),
        _ => Err(Failure::Invalid),
    }
}
pub fn registered(domain: &str) -> Result<&'static Provider, &'static str> {
    provider(domain).map_err(|_| "Unknown review host")
}

struct Hub<'a>(Connection<'a>);
impl Hub<'_> {
    fn client(&self) -> Result<Github, Failure> {
        let mut api = (self.0.github)()?;
        if api.account.id != self.0.uid {
            return Err(Failure::Mismatch);
        }
        api.cancel_when(self.0.stop.clone());
        Ok(api)
    }
}
impl ReviewHost for Hub<'_> {
    type Failure = Failure;
    fn comparison(&self, pull: &Pull) -> Result<Snapshot<Failure>, Failure> {
        let mut api = self.client()?;
        let (diff, cached) = api.open_comparison(pull)?;
        let validation = cached.then(|| {
            let pull = pull.clone();
            let (send, receive) = mpsc::channel();
            api.cancel_when(Default::default());
            std::thread::spawn(move || {
                let _ = send.send(api.check_cached_pull(&pull));
            });
            receive
        });
        Ok(Snapshot { diff, validation })
    }
    fn discussions(&self, pull: &Pull) -> Result<Discussion, String> {
        self.client()
            .and_then(|api| api.discussion(&pull.repo, pull.number, pull.id))
            .map_err(|e| e.advice().into())
    }
    fn source(
        &self,
        pull: &Pull,
        revision: &Commit,
        path: &str,
        limit: u64,
    ) -> Result<Vec<u8>, String> {
        let api = self.client().map_err(|e| e.advice())?;
        let listing = api.tree(&pull.repo, revision).map_err(|e| e.advice())?;
        let entry = listing
            .tree
            .iter()
            .find(|e| e.path == path)
            .ok_or(if listing.truncated {
                "Partial tree: path unavailable"
            } else {
                "Path absent from this revision"
            })?;
        if entry.size.is_some_and(|n| n > limit) {
            return Err("Large blob withheld: use full! for up to 20 MB".into());
        }
        api.blob(&pull.repo, entry, limit)
            .map_err(|e| e.advice().into())
    }
}
struct Lab<'a>(Connection<'a>);
impl ReviewHost for Lab<'_> {
    type Failure = Failure;
    fn comparison(&self, pull: &Pull) -> Result<Snapshot<Failure>, Failure> {
        let c = &self.0;
        let diff = crate::gitlab::comparison(c.login, c.uid, pull, c.token_env, &c.stop)?;
        Ok(Snapshot {
            diff,
            validation: None,
        })
    }
    fn discussions(&self, pull: &Pull) -> Result<Discussion, String> {
        let c = &self.0;
        crate::gitlab::discussion(c.login, c.uid, pull, c.token_env, &c.stop)
            .map_err(|_| "Check GitLab access and the pinned merge request version".into())
    }
    fn source(
        &self,
        pull: &Pull,
        revision: &Commit,
        path: &str,
        limit: u64,
    ) -> Result<Vec<u8>, String> {
        let c = &self.0;
        crate::gitlab::source(c.login, c.uid, pull, c.token_env, revision, path, limit)
            .map_err(|_| "GitLab source unavailable / check revision, size and fork access".into())
    }
}
#[test]
fn registered_readers_fail_closed() {
    assert!(registered("example.invalid").is_err());
    for p in BUILTINS {
        let reader = (provider(p.domain).unwrap().connect)(Connection {
            login: "sam",
            uid: 7,
            token_env: None,
            github: &|| Err(Failure::Rejected),
            stop: Arc::new(AtomicBool::new(true)),
        });
        assert!(reader.comparison(&Pull::default()).is_err());
        assert!(reader.discussions(&Pull::default()).is_err());
    }
}
