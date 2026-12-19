use tex_index::fold;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub full: bool,
}

/// Matches a typed query against the names (and keywords) of one command. A query that equals
/// a keyword matches everything in full; otherwise each query word must start some word of one
/// name, and the match is full when the query's words are exactly the name's words.
pub fn score(query: &str, names: &[&str], keywords: &[&str]) -> Option<Match> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let letters: usize = words.iter().map(|word| word.chars().count()).sum();
    if letters < 3 || query.contains('/') || query.contains('\\') {
        return None;
    }
    let joined = words.join(" ");
    if keywords.iter().any(|keyword| fold(keyword) == joined) {
        return Some(Match { full: true });
    }
    let mut found = None;
    for name in names {
        let name = fold(name);
        let name_words: Vec<&str> = name.split_whitespace().collect();
        if !words
            .iter()
            .all(|word| name_words.iter().any(|part| part.starts_with(word)))
        {
            continue;
        }
        if is_full(&words, &name_words) {
            return Some(Match { full: true });
        }
        found = Some(Match { full: false });
    }
    found
}

fn is_full(words: &[&str], name_words: &[&str]) -> bool {
    if words.len() != name_words.len() {
        return false;
    }
    let mut left = name_words.to_vec();
    for word in words {
        match left.iter().position(|part| part == word) {
            Some(index) => {
                left.swap_remove(index);
            }
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 2] = ["metade esquerda", "left half"];
    const KEYWORDS: [&str; 2] = ["janela", "window"];

    fn run(query: &str) -> Option<Match> {
        score(query, &NAMES, &KEYWORDS)
    }

    fn partial() -> Option<Match> {
        Some(Match { full: false })
    }

    fn full() -> Option<Match> {
        Some(Match { full: true })
    }

    #[test]
    fn prefix_of_each_word_matches() {
        assert_eq!(run("met esq"), partial());
        assert_eq!(run("left h"), partial());
        assert_eq!(run("meta"), partial());
    }

    #[test]
    fn order_of_words_does_not_matter() {
        assert_eq!(run("esq met"), partial());
    }

    #[test]
    fn whole_name_is_full() {
        assert_eq!(run("metade esquerda"), full());
        assert_eq!(run("left half"), full());
        assert_eq!(run("  Left   HALF "), full());
    }

    #[test]
    fn one_word_of_a_longer_name_is_not_full() {
        assert_eq!(run("metade"), partial());
        assert_eq!(run("half"), partial());
    }

    #[test]
    fn full_needs_every_name_word() {
        assert_eq!(score("desligar", &["desligar tela"], &[]), partial());
        assert_eq!(score("desligar", &["desligar"], &[]), full());
    }

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(score("TERÇO", &["terço do meio"], &[]), partial());
        assert_eq!(score("terco do meio", &["terço do meio"], &[]), full());
        assert_eq!(
            score("dois terços à esquerda", &["dois terços à esquerda"], &[]),
            full()
        );
        assert_eq!(
            score("dois tercos a esquerda", &["dois terços à esquerda"], &[]),
            full()
        );
    }

    #[test]
    fn mixed_languages_do_not_match() {
        assert_eq!(run("metade left"), None);
    }

    #[test]
    fn unrelated_query_does_not_match() {
        assert_eq!(run("calculadora"), None);
        assert_eq!(run("esquerda right"), None);
    }

    #[test]
    fn keyword_matches_in_full() {
        assert_eq!(run("janela"), full());
        assert_eq!(run("Window"), full());
        assert_eq!(run(" janela "), full());
    }

    #[test]
    fn keyword_prefix_is_not_a_keyword() {
        assert_eq!(run("jane"), None);
    }

    #[test]
    fn short_queries_match_nothing() {
        assert_eq!(run("me"), None);
        assert_eq!(run("l"), None);
        assert_eq!(run(""), None);
        assert_eq!(run("   "), None);
    }

    #[test]
    fn three_characters_are_enough() {
        assert_eq!(run("met"), partial());
        assert_eq!(run("lef"), partial());
    }

    #[test]
    fn short_words_count_together_with_spaces_ignored() {
        assert_eq!(score("a b c", &["a b c"], &[]), full());
        assert_eq!(score("a b", &["a b c"], &[]), None);
    }

    #[test]
    fn paths_match_nothing() {
        assert_eq!(run("c:\\left"), None);
        assert_eq!(run("left/half"), None);
        assert_eq!(run("metade/"), None);
    }

    #[test]
    fn full_if_any_name_is_full() {
        assert_eq!(score("half", &["half moon", "half"], &[]), full());
    }

    #[test]
    fn empty_names_match_nothing() {
        assert_eq!(score("left", &[], &[]), None);
    }
}
