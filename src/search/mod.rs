//! Full-text search behind the [`SearchIndex`] trait, so the SQLite FTS5 implementation
//! can later be replaced (e.g. by tantivy) without touching the rest of the application.
//! Structured filters (category, tags, library, …) are evaluated in SQL on the main
//! tables; the index only answers "which designs match these words, and how well".

pub mod engine;
pub mod fts;
pub mod fuzzy;
pub mod query;
pub mod text;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use anyhow::Result;
use serde::Serialize;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How a design matched a search term. Ordering = ranking (exact first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchTier {
    Exact = 0,
    Partial = 1,
    Fuzzy = 2,
    /// Match only in the folder path (any quality).
    Folder = 3,
}

/// Result for one search term: design id → best tier and a relevance score within the tier
/// (lower is better).
pub type TermMatches = HashMap<i64, (MatchTier, f64)>;

pub trait SearchIndex: Send + Sync {
    /// (Re)indexes the given designs. Designs that no longer exist are removed.
    fn index_designs<'a>(&'a self, ids: &'a [i64]) -> BoxFuture<'a, Result<()>>;

    /// Rebuilds the whole index.
    fn rebuild(&self) -> BoxFuture<'_, Result<()>>;

    /// Matches one normalized search term (exact word, prefix/substring, fuzzy variants).
    fn match_term<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<TermMatches>>;

    /// Closest known word for a (misspelled) term, for "did you mean …?".
    fn suggest<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Option<String>>>;
}
