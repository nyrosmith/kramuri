//! Text normalization shared by indexing, the fuzzy dictionary and query parsing.
//! Mirrors FTS5 `unicode61 remove_diacritics 2`: lowercase, diacritics stripped,
//! tokens split at anything that is not a letter or digit.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Lowercases and strips diacritics ("Schlüssel" → "schlussel").
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// Splits folded text into word tokens.
pub fn tokens(s: &str) -> Vec<String> {
    fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_and_tokenizes() {
        assert_eq!(fold("Schlüssel"), "schlussel");
        assert_eq!(
            tokens("Weihnachts-Fuchs_v2.SVG"),
            vec!["weihnachts", "fuchs", "v2", "svg"]
        );
        assert_eq!(tokens("  "), Vec::<String>::new());
    }
}
