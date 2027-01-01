//! An account-bound read interface. A read handle never grants publication.
use rednib_core::{
    comparison::{Commit, Comparison},
    discussion::Discussion,
    inbox::Pull,
};
use std::sync::mpsc::Receiver;

pub struct Snapshot<E> {
    pub diff: Comparison,
    pub validation: Option<Receiver<Result<Pull, E>>>,
}
impl<E> Snapshot<E> {
    pub fn files(&self, collapse: &[String]) -> Vec<rednib_core::Diff> {
        self.diff
            .files
            .iter()
            .map(|f| {
                if f.withheld(collapse) {
                    rednib_core::Diff {
                        path: f.filename.clone(),
                        lines: vec![],
                    }
                } else {
                    f.diff()
                }
            })
            .collect()
    }
}

pub trait ReviewHost {
    type Failure;
    fn comparison(&self, pull: &Pull) -> Result<Snapshot<Self::Failure>, Self::Failure>;
    fn discussions(&self, pull: &Pull) -> Result<Discussion, String>;
    fn source(
        &self,
        pull: &Pull,
        revision: &Commit,
        path: &str,
        limit: u64,
    ) -> Result<Vec<u8>, String>;
}
