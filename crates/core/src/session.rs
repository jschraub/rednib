use crate::{Change, Review};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub view: Review,
}
#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub version: i64,
    pub source: Change,
    pub work: Work,
}
