use super::{Failure, Github, Pull};
use rednib_core::comparison::Comparison;
use std::collections::VecDeque;

const BUDGET: usize = 16 * 1024 * 1024;

struct Entry {
    repository: String,
    id: u64,
    comparison: Comparison,
    bytes: usize,
}
impl Entry {
    fn matches(&self, p: &Pull) -> bool {
        self.id == p.repo_id
            && self.repository == p.repo
            && self.comparison.pins.target.id() == p.target_revision
            && self.comparison.pins.head.id() == p.revision
    }
}

#[derive(Default)]
pub(super) struct Cache(VecDeque<Entry>);
impl Cache {
    fn remember(&mut self, p: &Pull, diff: &Comparison) {
        if diff.truncated || diff.files.is_empty() || diff.files.iter().any(|f| f.patch.is_none()) {
            return;
        }
        let bytes = diff
            .files
            .iter()
            .map(|f| {
                std::mem::size_of_val(f)
                    + f.filename.len()
                    + f.status.len()
                    + f.previous_filename.as_ref().map_or(0, String::len)
                    + f.patch.as_ref().map_or(0, String::len)
            })
            .sum::<usize>();
        if bytes > BUDGET {
            return;
        }
        self.0.retain(|entry| !entry.matches(p));
        while self.0.len() >= 32
            || self.0.iter().map(|entry| entry.bytes).sum::<usize>() + bytes > BUDGET
        {
            self.0.pop_front();
        }
        self.0.push_back(Entry {
            repository: p.repo.clone(),
            id: p.repo_id,
            comparison: diff.clone(),
            bytes,
        });
    }
}

impl Github {
    pub fn check_cached_pull(&self, p: &Pull) -> Result<Pull, Failure> {
        let result = self.pull(&p.repo, p.number).and_then(|fresh| {
            if fresh.id == p.id && fresh.repo_id == p.repo_id {
                Ok(fresh)
            } else {
                Err(Failure::Mismatch)
            }
        });
        if matches!(
            result,
            Err(Failure::Denied | Failure::Mismatch | Failure::Rejected)
        ) && let Ok(mut cache) = self.comparisons.lock()
        {
            cache.0.retain(|entry| entry.id != p.repo_id);
        }
        result
    }

    /// Only for browsing. Publication and explicit revision checks use `comparison`.
    pub fn open_comparison(&self, p: &Pull) -> Result<(Comparison, bool), Failure> {
        if let Ok(cache) = self.comparisons.lock()
            && let Some(entry) = cache.0.iter().find(|entry| entry.matches(p))
        {
            return Ok((entry.comparison.clone(), true));
        }
        let diff = self.comparison(p)?;
        if !self
            .transport
            .cancelled
            .load(std::sync::atomic::Ordering::Relaxed)
            && let Ok(mut cache) = self.comparisons.lock()
        {
            cache.remember(p, &diff);
        }
        Ok((diff, false))
    }
}
