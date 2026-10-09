use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
static BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\((?:feat\.?|ft\.?)\s[^)]*\)").unwrap());
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\s*-\s*|\s*\()(?:\d{4}\s+)?(?:remaster(?:ed)?(?:\s+\d{4})?|radio edit|single version|mono|stereo)\)?\s*$").unwrap()
});
static VARIANT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(live|karaoke|tribute|instrumental|cover|acoustic version)\b").unwrap()
});
pub fn normalize(value: &str) -> String {
    let folded: String = value
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    let stripped = BRACKETS.replace_all(&folded, "");
    let stripped = SUFFIX.replace_all(&stripped, "");
    stripped
        .replace('&', " and ")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn variant_matches(source: &str, result: &str) -> bool {
    let a = source.to_lowercase();
    let b = result.to_lowercase();
    VARIANT
        .find_iter(&b)
        .all(|m| VARIANT.find_iter(&a).any(|s| s.as_str() == m.as_str()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases() {
        assert_eq!(normalize("Beyoncé & Jay-Z"), "beyonce and jay z");
        assert_eq!(normalize("Song (feat. Someone) - 2020 Remastered"), "song");
        assert_eq!(normalize("Song - Remastered 2011"), "song");
        assert_eq!(normalize("Song [2010 Remaster]"), "song");
    }
    #[test]
    fn versions_remain_distinct() {
        assert!(!variant_matches("Song", "Song - Live"));
        assert!(variant_matches("Song - Live", "Song - Live"));
        assert!(!variant_matches("Song - Live", "Song - Karaoke"));
        assert_ne!(normalize("Song (Acoustic Version)"), normalize("Song"));
    }
}
