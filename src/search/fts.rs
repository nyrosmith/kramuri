//! SQLite FTS5 implementation of [`SearchIndex`].
//!
//! - `design_fts` (unicode61, diacritics removed, prefix indexes): exact words and prefixes
//!   over name, description, tags, file names and extracted text.
//! - `design_trigram` (trigram): substrings in names and file names ("fuchs" in
//!   "Weihnachtsfuchs_v2.svg").
//! - fuzzy: the term is expanded to similar dictionary words, which are then matched exactly.

use std::sync::Arc;

use anyhow::Result;
use sqlx::SqliteConnection;

use super::fuzzy::Dictionary;
use super::text;
use super::{BoxFuture, MatchTier, SearchIndex, TermMatches};
use crate::db::Db;

pub struct FtsIndex {
    db: Db,
    dict: Arc<Dictionary>,
}

struct Doc {
    name: String,
    description: String,
    tags: String,
    filenames: String,
    trigram_filenames: String,
    folders: String,
    content: String,
    words: Vec<String>,
}

impl FtsIndex {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            dict: Arc::new(Dictionary::default()),
        }
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dict
    }

    async fn load_doc(conn: &mut SqliteConnection, id: i64) -> Result<Option<Doc>> {
        let row: Option<(String, Option<String>, String)> =
            sqlx::query_as("SELECT name, default_name, description FROM design WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?;
        let Some((mut name, default_name, description)) = row else {
            return Ok(None);
        };
        // A custom title is found by both names.
        if let Some(d) = default_name.filter(|d| *d != name) {
            name = format!("{name} {d}");
        }
        let tags: Vec<(String,)> = sqlx::query_as(
            "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ?",
        )
        .bind(id)
        .fetch_all(&mut *conn)
        .await?;
        let files: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT f.rel_path, f.search_text, l.kind FROM file f JOIN library l ON l.id = f.library_id
             WHERE f.design_id = ?",
        )
        .bind(id)
        .fetch_all(&mut *conn)
        .await?;

        let tags = tags.into_iter().map(|(t,)| t).collect::<Vec<_>>().join(" ");
        let mut names = Vec::new();
        let mut dirs = Vec::new();
        let mut content = Vec::new();
        for (rel, st, kind) in &files {
            let (_, file) = crate::library::grouping::split_rel(rel);
            names.push(file.to_string());
            let dir = crate::library::grouping::user_folder(kind, rel);
            if !dir.is_empty() {
                dirs.push(dir.replace('/', " "));
            }
            if !st.is_empty() {
                content.push(st.clone());
            }
        }
        names.sort();
        names.dedup();
        dirs.sort();
        dirs.dedup();

        let mut words = text::tokens(&name);
        words.extend(text::tokens(&tags));
        for n in names.iter().chain(&dirs) {
            words.extend(text::tokens(n));
        }
        Ok(Some(Doc {
            trigram_filenames: names.join(" "),
            filenames: names.join(" "),
            folders: dirs.join(" "),
            name,
            description,
            tags,
            content: content.join("\n"),
            words,
        }))
    }

    async fn index_ids(&self, ids: &[i64]) -> Result<()> {
        let mut tx = self.db.begin().await?;
        for &id in ids {
            sqlx::query("DELETE FROM design_fts WHERE rowid = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM design_trigram WHERE rowid = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            match Self::load_doc(&mut tx, id).await? {
                Some(doc) => {
                    sqlx::query(
                        "INSERT INTO design_fts (rowid, name, description, tags, filenames, folders, content)
                         VALUES (?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(id)
                    .bind(&doc.name)
                    .bind(&doc.description)
                    .bind(&doc.tags)
                    .bind(&doc.filenames)
                    .bind(&doc.folders)
                    .bind(&doc.content)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "INSERT INTO design_trigram (rowid, name, filenames, folders) VALUES (?, ?, ?, ?)",
                    )
                    .bind(id)
                    .bind(&doc.name)
                    .bind(&doc.trigram_filenames)
                    .bind(&doc.folders)
                    .execute(&mut *tx)
                    .await?;
                    self.dict.set_design(id, doc.words);
                }
                None => self.dict.set_design(id, Vec::new()),
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Fills the in-memory dictionary from the database (on startup).
    pub async fn warm(&self) -> Result<()> {
        self.dict.clear();
        let ids: Vec<(i64,)> = sqlx::query_as("SELECT id FROM design")
            .fetch_all(&self.db)
            .await?;
        let mut conn = self.db.acquire().await?;
        for (id,) in ids {
            if let Some(doc) = Self::load_doc(&mut conn, id).await? {
                self.dict.set_design(id, doc.words);
            }
        }
        Ok(())
    }

    async fn fts_query(&self, table: &str, rank: &str, expr: &str) -> Result<Vec<(i64, f64)>> {
        let sql = format!("SELECT rowid, {rank} FROM {table} WHERE {table} MATCH ? LIMIT 5000");
        Ok(sqlx::query_as(&sql).bind(expr).fetch_all(&self.db).await?)
    }

    async fn term_matches(&self, term: &str) -> Result<TermMatches> {
        let mut out = TermMatches::new();
        let mut add = |rows: Vec<(i64, f64)>, tier: MatchTier| {
            for (id, score) in rows {
                let e = out.entry(id).or_insert((tier, score));
                if (tier, score) < *e {
                    *e = (tier, score);
                }
            }
        };
        // name, description, tags, filenames, folders, content
        const BM25: &str = "bm25(design_fts, 10.0, 2.0, 6.0, 4.0, 1.0, 1.0)";
        const MAIN: &str = "{name description tags filenames content}";
        const MAIN_TRIGRAM: &str = "{name filenames}";
        let quoted = format!("\"{}\"", term.replace('"', "\"\""));
        let trigram = term.chars().count() >= 3;

        add(
            self.fts_query("design_fts", BM25, &format!("{MAIN}: {quoted}"))
                .await?,
            MatchTier::Exact,
        );
        add(
            self.fts_query("design_fts", BM25, &format!("{MAIN}: {quoted}*"))
                .await?,
            MatchTier::Partial,
        );
        if trigram {
            add(
                self.fts_query(
                    "design_trigram",
                    "bm25(design_trigram)",
                    &format!("{MAIN_TRIGRAM}: {quoted}"),
                )
                .await?,
                MatchTier::Partial,
            );
        }
        let similar = self.dict.similar(term);
        for (word, dist) in &similar {
            let rows = self
                .fts_query("design_fts", BM25, &format!("{MAIN}: \"{word}\""))
                .await?;
            // Closer variants rank higher within the fuzzy tier.
            add(shift(rows, f64::from(*dist) * 1000.0), MatchTier::Fuzzy);
        }

        // Hits only in the folder path rank after everything else, ordered by quality.
        add(
            self.fts_query("design_fts", BM25, &format!("folders: {quoted}"))
                .await?,
            MatchTier::Folder,
        );
        add(
            shift(
                self.fts_query("design_fts", BM25, &format!("folders: {quoted}*"))
                    .await?,
                500.0,
            ),
            MatchTier::Folder,
        );
        if trigram {
            let rows = self
                .fts_query(
                    "design_trigram",
                    "bm25(design_trigram)",
                    &format!("folders: {quoted}"),
                )
                .await?;
            add(shift(rows, 500.0), MatchTier::Folder);
        }
        for (word, dist) in &similar {
            let rows = self
                .fts_query("design_fts", BM25, &format!("folders: \"{word}\""))
                .await?;
            add(
                shift(rows, 1000.0 + f64::from(*dist) * 1000.0),
                MatchTier::Folder,
            );
        }
        Ok(out)
    }
}

fn shift(rows: Vec<(i64, f64)>, by: f64) -> Vec<(i64, f64)> {
    rows.into_iter().map(|(id, s)| (id, s + by)).collect()
}

impl SearchIndex for FtsIndex {
    fn index_designs<'a>(&'a self, ids: &'a [i64]) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.index_ids(ids))
    }

    fn rebuild(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM design")
                .fetch_all(&self.db)
                .await?;
            sqlx::query("DELETE FROM design_fts")
                .execute(&self.db)
                .await?;
            sqlx::query("DELETE FROM design_trigram")
                .execute(&self.db)
                .await?;
            self.dict.clear();
            for chunk in ids.chunks(200) {
                self.index_ids(chunk).await?;
            }
            Ok(())
        })
    }

    fn match_term<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<TermMatches>> {
        Box::pin(self.term_matches(term))
    }

    fn suggest<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            if self.dict.contains(term) {
                return Ok(None);
            }
            Ok(self.dict.similar(term).into_iter().next().map(|(w, _)| w))
        })
    }
}
