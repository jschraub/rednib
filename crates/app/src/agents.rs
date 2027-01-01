//! Compiled agents receive only approved requests. Readiness never authorizes inference.
use rednib_core::{
    Change, context::Approval, criteria::Review, publication::summary, session::Answer, writing,
};

pub enum Text<'a> {
    Skill(&'a [(&'static str, &'a str)]),
    Question(&'a Answer, Option<&'a str>),
    Wording(writing::Request<'a>),
    Summary(&'a summary::Request),
}

pub type Persist<'a, F> = Box<dyn FnOnce(&F) -> std::io::Result<()> + 'a>;
/// Recheck the approved host revision after journaling, before sending any content.
pub type Verify = Box<dyn FnOnce() -> Result<(), &'static str> + Send>;

pub trait Runtime: Sync {
    type Feed;
    type Reply;
    fn validate(&self, settings: &Review) -> Result<(), &'static str>;
    fn review(
        &self,
        approval: Approval,
        source: &Change,
        settings: Review,
        persist: Persist<'_, Self::Feed>,
        verify: Verify,
    ) -> std::io::Result<Self::Feed>;
    fn text(&self, settings: Review, request: Text<'_>) -> Self::Reply;
}

pub fn select<'a, T>(registered: &'a [(&str, T)], name: &str) -> Result<&'a T, &'static str> {
    let mut entries = registered.iter().filter(|(key, _)| *key == name);
    match (entries.next(), entries.next()) {
        (Some((_, entry)), None) => Ok(entry),
        (None, _) => Err("Unknown agent / check review.agent / manual review available"),
        _ => Err("Duplicate agent registration"),
    }
}

#[test]
fn require_one_exact_registration() {
    let entries = [("test", 1), ("other", 2), ("other", 3)];
    assert_eq!(select(&entries, "test"), Ok(&1));
    assert!(select(&entries, "Test").is_err());
    assert!(select(&entries, "other").is_err());
}
