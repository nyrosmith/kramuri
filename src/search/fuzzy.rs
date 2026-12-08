//! In-memory dictionary of all words from design names, tags and file names, used to
//! expand misspelled search terms via a Levenshtein automaton over an `fst::Set`.
//! Updated incrementally per design; the FST is rebuilt lazily on the next lookup.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use fst::automaton::Levenshtein;
use fst::{IntoStreamer, Set, Streamer};

#[derive(Default)]
pub struct Dictionary {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// word → number of designs containing it
    counts: BTreeMap<String, u32>,
    by_design: HashMap<i64, Vec<String>>,
    fst: Option<Set<Vec<u8>>>,
}

/// Allowed edit distance by term length (in characters).
pub fn max_distance(term: &str) -> u32 {
    match term.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

impl Dictionary {
    /// Replaces the words of one design (empty = design removed).
    pub fn set_design(&self, design_id: i64, mut words: Vec<String>) {
        words.sort();
        words.dedup();
        let mut inner = self.inner.lock().unwrap();
        if let Some(old) = inner.by_design.remove(&design_id) {
            for w in old {
                if let Some(c) = inner.counts.get_mut(&w) {
                    *c -= 1;
                    if *c == 0 {
                        inner.counts.remove(&w);
                    }
                }
            }
        }
        for w in &words {
            *inner.counts.entry(w.clone()).or_insert(0) += 1;
        }
        if !words.is_empty() {
            inner.by_design.insert(design_id, words);
        }
        inner.fst = None;
    }

    pub fn clear(&self) {
        *self.inner.lock().unwrap() = Inner::default();
    }

    pub fn contains(&self, word: &str) -> bool {
        self.inner.lock().unwrap().counts.contains_key(word)
    }

    /// Known words within the length-dependent edit distance of `term`, excluding `term`
    /// itself, sorted by (distance, frequency desc). Returns (word, distance).
    pub fn similar(&self, term: &str) -> Vec<(String, u32)> {
        let dist = max_distance(term);
        if dist == 0 {
            return Vec::new();
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.fst.is_none() {
            // BTreeMap keys are sorted, as the FST builder requires.
            let set = Set::from_iter(inner.counts.keys()).expect("sorted keys");
            inner.fst = Some(set);
        }
        let Ok(aut) = Levenshtein::new(term, dist) else {
            return Vec::new();
        };
        let set = inner.fst.as_ref().unwrap();
        let mut stream = set.search(aut).into_stream();
        let mut out = Vec::new();
        while let Some(key) = stream.next() {
            let word = String::from_utf8_lossy(key).into_owned();
            if word != term {
                out.push(word);
            }
        }
        let mut scored: Vec<(String, u32, u32)> = out
            .into_iter()
            .map(|w| {
                let d = levenshtein(term, &w);
                let freq = inner.counts.get(&w).copied().unwrap_or(0);
                (w, d, freq)
            })
            .collect();
        scored.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
        scored.into_iter().map(|(w, d, _)| (w, d)).collect()
    }
}

/// Plain Levenshtein distance on chars (for ranking the automaton's matches).
pub fn levenshtein(a: &str, b: &str) -> u32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<u32> = (0..=b.len() as u32).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i as u32;
        for j in 1..=b.len() {
            let cost = u32::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerance_depends_on_length() {
        assert_eq!(max_distance("fux"), 0);
        assert_eq!(max_distance("fuchs"), 1);
        assert_eq!(max_distance("schlüssel"), 2);
    }

    #[test]
    fn finds_similar_words() {
        let d = Dictionary::default();
        d.set_design(1, vec!["fuchs".into(), "weihnachten".into()]);
        d.set_design(2, vec!["fuchs".into(), "hase".into()]);
        assert_eq!(d.similar("fucks"), vec![("fuchs".to_string(), 1)]);
        assert_eq!(
            d.similar("weihnahcten"),
            vec![("weihnachten".to_string(), 2)]
        );
        // 3 chars → no tolerance
        assert!(d.similar("has").is_empty());
        // swapped neighbours count as 2 edits: not allowed for 5 chars
        assert!(d.similar("fcuhs").is_empty());
    }

    #[test]
    fn removal_updates_counts() {
        let d = Dictionary::default();
        d.set_design(1, vec!["fuchs".into()]);
        d.set_design(1, vec![]);
        assert!(!d.contains("fuchs"));
        assert!(d.similar("fucks").is_empty());
    }
}
