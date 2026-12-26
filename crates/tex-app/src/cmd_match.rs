//! Finds the commands a typed text asks for. Where a new word goes:
//! - a whole phrase for one command: that command's `synonyms`, or `loose` when a file or an app
//!   could have the same name;
//! - another word for a thing or an action, in any phrase of any command: [`SAME`];
//! - a word that says nothing (an article, "please"): [`STOP_WORDS`];
//! - a verb or a place that may come around the phrases of one group: that group's `optional`;
//! - a word that asks for something the group cannot do exactly ("second"): its `beyond`;
//! - a phrase whose first words are common in file names ("new password"): also in
//!   `exact_phrases`.

use tex_index::fold;

/// Words that change nothing in a command's name, left out of the query and the names.
const STOP_WORDS: [&str; 34] = [
    "como", "preciso", "pode", "how", "quero", "agora", "now", "please", "de", "da", "do", "das",
    "dos", "a", "o", "as", "os", "ao", "para", "pra", "pro", "na", "no", "nas", "nos", "em", "um",
    "uma", "num", "numa", "the", "to", "of", "an",
];
/// Left out only beside two or more other words: "meu print" is more likely a file.
const POINTERS: [&str; 15] = [
    "somente", "apenas", "so", "isso", "it", "only", "just", "meu", "minha", "esse", "essa",
    "este", "esta", "my", "this",
];
/// Words that mean the same in every command's name.
struct Same {
    words: &'static [&'static str],
    /// These count only when typed in full, because their start is the word of another command.
    whole_only: &'static [&'static str],
}

const fn same(words: &'static [&'static str]) -> Same {
    Same {
        words,
        whole_only: &[],
    }
}

static SAME: [Same; 20] = [
    Same {
        words: &[
            "pc",
            "computador",
            "computer",
            "notebook",
            "laptop",
            "maquina",
            "machine",
        ],
        whole_only: &["windows"],
    },
    same(&["tela", "monitor", "screen", "display"]),
    same(&["telas", "monitores", "screens", "monitors", "displays"]),
    same(&["esquerda", "esquerdo"]),
    same(&["direita", "direito"]),
    same(&["outro", "outra", "segundo", "segunda"]),
    same(&["proximo", "proxima"]),
    same(&["other", "another", "second"]),
    same(&[
        "inteira", "toda", "completa", "cheia", "inteiro", "completo",
    ]),
    same(&["full", "whole", "entire"]),
    same(&[
        "area",
        "regiao",
        "parte",
        "pedaco",
        "selecao",
        "region",
        "part",
        "portion",
        "selection",
    ]),
    same(&["original", "normal"]),
    same(&["user", "users"]),
    same(&["usuario", "usuarios"]),
    same(&["dois", "duas"]),
    same(&["todos", "todas", "ambos", "ambas"]),
    same(&["all", "both"]),
    same(&["ativa", "ativo"]),
    same(&["lixeira", "lixo"]),
    same(&["bin", "trash"]),
];
/// How the end of a Portuguese verb changes in an order: "desligar" is "desliga" or "desligue".
const ORDERS: [(&str, &[&str]); 7] = [
    ("ear", &["eia", "eie"]),
    ("car", &["que"]),
    ("gar", &["gue"]),
    ("ar", &["a", "e"]),
    ("er", &["e", "a"]),
    ("air", &["ai", "aia"]),
    ("ir", &["e", "a"]),
];
const MIN_LETTERS: usize = 3;
const MIN_KEYWORD_START: usize = 4;
const MIN_TYPO_LETTERS: usize = 5;

/// How a query fits a command, best first. Only `Full` may put a command above the results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    /// The whole name, a whole synonym or a keyword.
    Full,
    /// The start of each word.
    Start,
    /// At least one word matched only with a typing mistake.
    Typo,
}

/// How well a query fits a command: the kind of match, then how many words of the name were left
/// out, so "desl" is closer to "desligar" than to "desligar tela", then a name before a synonym.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit {
    pub level: Match,
    missing: usize,
    synonym: bool,
}

impl Fit {
    const FULL: Fit = Fit {
        level: Match::Full,
        missing: 0,
        synonym: false,
    };

    pub fn full(self) -> bool {
        self.level == Match::Full
    }
}

/// What a command answers to. Each name or synonym is a phrase of one language.
#[derive(Clone, Copy, Default)]
pub struct Terms<'a> {
    pub names: &'a [&'a str],
    pub synonyms: &'a [&'a str],
    /// Phrases that could also mean something else, so in full only beside an `optional` word:
    /// "tema" stays below the results and "mudar tema" does not.
    pub loose: &'a [&'a str],
    /// The words that list the command's whole group.
    pub keywords: &'a [&'a str],
    /// Verbs that may come before a keyword: "mover janela" is about the group, but "trocar
    /// janela" is not.
    pub keyword_verbs: &'a [&'a str],
    /// Words that may join any phrase but find nothing alone, as "tirar" in "tirar print".
    pub optional: &'a [&'a [&'a str]],
    /// The same, for words that ask for more than the command does: with one of them it never
    /// matches in full. Each list only counts beside a word of the second one.
    pub beyond: &'a [(&'a [&'a str], &'a [&'a str])],
    /// The synonyms and loose phrases that a normal search only finds when typed in full.
    pub exact_phrases: &'a [&'a str],
}

/// A folded word and the ones that mean the same.
struct Word {
    text: String,
    same: Option<&'static Same>,
}

impl Word {
    fn new(folded: &str) -> Word {
        let in_set = |same: &&Same| [same.words, same.whole_only].concat().contains(&folded);
        Word {
            text: folded.to_owned(),
            same: SAME.iter().find(in_set),
        }
    }

    fn is_whole_only(&self) -> bool {
        self.same
            .is_some_and(|same| same.whole_only.contains(&self.text.as_str()))
    }

    /// Whether `typed` is this word, or with `forms` one that means the same.
    fn is(&self, typed: &str, forms: bool) -> bool {
        match self.same {
            Some(same) if forms => same.words.contains(&typed) || same.whole_only.contains(&typed),
            _ => self.text == typed,
        }
    }

    /// Whether `test` holds for a word this one may be typed as in part or with a mistake.
    fn any(&self, forms: bool, test: impl Fn(&str) -> bool) -> bool {
        match self.same {
            Some(same) if forms => same.words.iter().any(|word| test(word)),
            _ => !self.is_whole_only() && test(&self.text),
        }
    }

    fn starts_with(&self, typed: &str, forms: bool) -> bool {
        self.any(forms, |word| {
            word.starts_with(typed) || is_order(typed, word)
        })
    }

    fn is_near(&self, typed: &str, forms: bool) -> bool {
        self.any(forms, |word| one_mistake(typed, word))
    }

    /// Whether `typed` is this word or an order made of it.
    fn joins(&self, typed: &str) -> bool {
        self.is(typed, true) || is_order(typed, &self.text)
    }
}

/// Which list of [`Terms`] a phrase came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Synonym,
    Loose,
}

/// The words of a phrase are positions in [`Matcher::vocabulary`].
struct Phrase {
    kind: Kind,
    words: Vec<usize>,
    /// The words that are not stop words.
    content: Vec<usize>,
    exact: bool,
}

/// The [`Terms`] of a command folded and split once, which is what a query is compared with.
pub struct Matcher {
    /// Every word of the phrases, once.
    vocabulary: Vec<Word>,
    phrases: Vec<Phrase>,
    keywords: Vec<String>,
    keyword_verbs: Vec<Word>,
    optional: Vec<Word>,
    beyond: Vec<(Vec<Word>, Vec<Word>)>,
}

impl Terms<'_> {
    pub fn compile(&self) -> Matcher {
        let words = |list: &[&str]| list.iter().map(|word| Word::new(&fold(word))).collect();
        let mut vocabulary: Vec<Word> = Vec::new();
        let mut position = |word: &str| {
            let known = vocabulary.iter().position(|known| known.text == word);
            known.unwrap_or_else(|| {
                vocabulary.push(Word::new(word));
                vocabulary.len() - 1
            })
        };
        let lists = [
            (Kind::Name, self.names),
            (Kind::Synonym, self.synonyms),
            (Kind::Loose, self.loose),
        ];
        let mut phrases = Vec::new();
        for (kind, list) in lists {
            for phrase in list {
                let exact = self.exact_phrases.contains(phrase);
                let phrase = fold(phrase);
                phrases.push(Phrase {
                    kind,
                    exact,
                    words: phrase.split_whitespace().map(&mut position).collect(),
                    content: content(&phrase).into_iter().map(&mut position).collect(),
                });
            }
        }
        Matcher {
            vocabulary,
            phrases,
            keywords: self
                .keywords
                .iter()
                .map(|keyword| content(&fold(keyword)).join(" "))
                .collect(),
            keyword_verbs: words(self.keyword_verbs),
            optional: words(&self.optional.concat()),
            beyond: self
                .beyond
                .iter()
                .map(|(list, beside)| (words(list), words(beside)))
                .collect(),
        }
    }
}

/// How a typed word fits one of the vocabulary.
#[derive(Clone, Copy, Default)]
struct Reach {
    whole: bool,
    start: bool,
    near: bool,
}

/// What a typed word is to a command, found once for all its phrases.
struct Typed {
    /// By position in the vocabulary.
    reach: Vec<Reach>,
    helps: bool,
    beyond: bool,
}

impl Typed {
    fn new(word: &String, query: &Query, matcher: &Matcher) -> Typed {
        let several = query.has_many_words();
        let forms = several || query.any_word;
        let inflected = matcher.is_inflected(word);
        let reach = |known: &Word| {
            let whole = known.is(word, forms) || (several && is_order(word, &known.text));
            let start = known.starts_with(word, forms);
            Reach {
                whole,
                start,
                near: !whole && !start && !inflected && known.is_near(word, forms),
            }
        };
        let joins = |list: &[Word]| several && list.iter().any(|other| other.joins(word));
        let named = |list: &[Word]| {
            let mut typed = query.words.iter();
            typed.any(|word| list.iter().any(|other| other.joins(word)))
        };
        let mut beyond = matcher.beyond.iter();
        Typed {
            reach: matcher.vocabulary.iter().map(reach).collect(),
            helps: joins(&matcher.optional) || (several && matcher.keywords.contains(word)),
            beyond: beyond.any(|(list, beside)| joins(list) && named(beside)),
        }
    }
}

/// A typed query, folded and without the stop words (unless it has nothing else).
pub struct Query {
    words: Vec<String>,
    any_word: bool,
}

impl Query {
    /// The query of a normal search: `None` for paths and for less than 3 letters.
    pub fn new(text: &str) -> Option<Query> {
        let letters = text.chars().filter(|c| !c.is_whitespace()).count();
        let query = (letters >= MIN_LETTERS).then(|| Query::short(text))??;
        Some(Query {
            any_word: false,
            ..query
        })
    }

    /// The query of a list that holds only commands, where one letter is enough and any word of a
    /// synonym finds it. An empty text is a query that matches nothing.
    pub fn short(text: &str) -> Option<Query> {
        if text.contains(['/', '\\']) {
            return None;
        }
        let words = fold(text)
            .split(|c: char| c.is_whitespace() || c == '-')
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        Some(Query {
            words: without(without(words, &STOP_WORDS, 1), &POINTERS, 2),
            any_word: true,
        })
    }

    /// Whether the query is the first 5 letters or more of `name`.
    pub fn begins(&self, name: &str) -> bool {
        const LEAST: usize = 5;
        let typed = self.words.join(" ");
        typed.chars().count() >= LEAST && content(&fold(name)).join(" ").starts_with(&typed)
    }

    pub fn has_many_words(&self) -> bool {
        self.words.len() > 1
    }
}

/// The words that are not in `list`, or all of them when fewer than `least` would be left.
fn without(words: Vec<String>, list: &[&str], least: usize) -> Vec<String> {
    let kept: Vec<String> = words
        .iter()
        .filter(|word| !list.contains(&word.as_str()))
        .cloned()
        .collect();
    if kept.len() < least { words } else { kept }
}

/// The best way `query` fits one command. A keyword typed whole matches in full and its first 4
/// letters or more match as a start. For the phrases see [`phrase_match`]; in a normal search a
/// synonym also needs its first word matched, so a common word inside it finds nothing alone.
pub fn score(query: &Query, matcher: &Matcher) -> Option<Fit> {
    let typed = query.words.iter();
    let typed: Vec<Typed> = typed.map(|word| Typed::new(word, query, matcher)).collect();
    let phrases = matcher.phrases.iter().filter_map(|phrase| {
        let (fit, helped) = phrase_match(query, &typed, phrase)?;
        let full = fit.full() && (helped || phrase.kind != Kind::Loose);
        Some(Fit {
            level: if full {
                Match::Full
            } else {
                fit.level.max(Match::Start)
            },
            synonym: phrase.kind != Kind::Name && !full,
            ..fit
        })
    });
    phrases.chain(keyword_match(query, matcher)).min()
}

fn keyword_match(query: &Query, matcher: &Matcher) -> Option<Fit> {
    let is_verb = |word: &String| matcher.keyword_verbs.iter().any(|verb| verb.joins(word));
    let words = query.words.iter().filter(|word| !is_verb(word));
    let typed = words.map(String::as_str).collect::<Vec<_>>().join(" ");
    let find = |keyword: &String| {
        if typed == *keyword {
            Some(Fit::FULL)
        } else {
            (typed.chars().count() >= MIN_KEYWORD_START && keyword.starts_with(&typed)).then_some(
                Fit {
                    level: Match::Start,
                    ..Fit::FULL
                },
            )
        }
    };
    matcher.keywords.iter().filter_map(find).min()
}

/// Matches every word of the query with the phrase, in one pass: as a word of it that no other
/// one took (or, among others, the order of its verb), as an `optional` word, a keyword or one
/// `beyond` it, as the start of a word of it, or as a typing mistake. The match is in full when
/// each word of the phrase was typed whole. The second value tells whether an optional word was
/// left out.
fn phrase_match(query: &Query, typed: &[Typed], phrase: &Phrase) -> Option<(Fit, bool)> {
    let mut left = phrase.content.clone();
    let usable = if query.has_many_words() {
        &phrase.words
    } else {
        &phrase.content
    };
    let (mut level, mut matched, mut helped) = (Match::Full, 0, false);
    for word in typed {
        if let Some(index) = left.iter().position(|&at| word.reach[at].whole) {
            left.swap_remove(index);
        } else if word.helps {
            helped = true;
            continue;
        } else if word.beyond {
            level = level.max(Match::Start);
            continue;
        } else if usable.iter().any(|&at| word.reach[at].start) {
            level = level.max(Match::Start);
        } else if usable.iter().any(|&at| word.reach[at].near) {
            level = Match::Typo;
        } else {
            return None;
        }
        matched += 1;
    }
    let lead = |word: &Typed| {
        let first = word.reach[phrase.words[0]];
        first.whole || first.start || first.near
    };
    let needs_lead = phrase.kind != Kind::Name && !query.any_word;
    if matched == 0 || (needs_lead && !typed.iter().any(lead)) {
        return None;
    }
    if !left.is_empty() {
        level = level.max(Match::Start);
    }
    if phrase.exact && !query.any_word && level != Match::Full {
        return None;
    }
    let fit = Fit {
        level,
        missing: phrase.content.len().saturating_sub(matched),
        synonym: phrase.kind != Kind::Name,
    };
    Some((fit, helped))
}

fn content(phrase: &str) -> Vec<&str> {
    let words = phrase.split_whitespace();
    words.filter(|word| !STOP_WORDS.contains(word)).collect()
}

/// Whether the word is an order made of the verb, as [`ORDERS`] writes it.
fn is_order(word: &str, verb: &str) -> bool {
    ORDERS.iter().any(|(end, forms)| {
        let stem = verb.strip_suffix(end);
        let tail = stem.and_then(|stem| word.strip_prefix(stem));
        tail.is_some_and(|tail| forms.contains(&tail))
    })
}

impl Matcher {
    /// Whether the word is a word of the command with an ending of one or two letters, as
    /// "printer" and "prints" are of "print". That is another word, not a typing mistake, unless
    /// the ending only repeats the last letter.
    fn is_inflected(&self, typed: &str) -> bool {
        self.vocabulary.iter().any(|word| {
            let word = word.text.as_str();
            let ending = typed.strip_prefix(word).unwrap_or_default();
            word.len() >= MIN_TYPO_LETTERS
                && matches!(ending.chars().count(), 1 | 2)
                && !word.ends_with(ending)
        })
    }
}

/// Whether the two words, both of 5 letters or more and with the same first letter, differ by one
/// letter changed, missing, left over or swapped with the next one. The first letter is rarely
/// mistyped, and another one often makes another word: "gravar" is not "travar".
fn one_mistake(typed: &str, word: &str) -> bool {
    if typed.chars().next() != word.chars().next() {
        return false;
    }
    let typed: Vec<char> = typed.chars().collect();
    let word: Vec<char> = word.chars().collect();
    if typed.len().min(word.len()) < MIN_TYPO_LETTERS || typed.len().abs_diff(word.len()) > 1 {
        return false;
    }
    let start = typed.iter().zip(&word).take_while(|(a, b)| a == b).count();
    let (typed, word) = (&typed[start..], &word[start..]);
    let end = typed
        .iter()
        .rev()
        .zip(word.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    match (&typed[..typed.len() - end], &word[..word.len() - end]) {
        ([_], []) | ([], [_]) | ([_], [_]) => true,
        ([a, b], [c, d]) => a == d && b == c,
        _ => false,
    }
}

/// A command's name as a row shows it, with the first letter in upper case.
pub fn title(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const NAMES: [&str; 2] = ["metade esquerda", "left half"];
    const SYNONYMS: [&str; 2] = ["lado esquerdo", "snap left"];
    const KEYWORDS: [&str; 2] = ["janela", "window"];

    fn run(query: &str) -> Option<Match> {
        level(
            &Query::new(query)?,
            &Terms {
                names: &NAMES,
                synonyms: &SYNONYMS,
                keywords: &KEYWORDS,
                ..Terms::default()
            },
        )
    }

    fn level(query: &Query, terms: &Terms) -> Option<Match> {
        score(query, &terms.compile()).map(|fit| fit.level)
    }

    fn names(query: &str, names: &[&str]) -> Option<Match> {
        level(
            &Query::new(query)?,
            &Terms {
                names,
                ..Terms::default()
            },
        )
    }

    fn partial() -> Option<Match> {
        Some(Match::Start)
    }

    fn full() -> Option<Match> {
        Some(Match::Full)
    }

    fn typo() -> Option<Match> {
        Some(Match::Typo)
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
        assert_eq!(names("desligar", &["desligar tela"]), partial());
        assert_eq!(names("desligar", &["desligar"]), full());
    }

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(names("TERÇO", &["terço do meio"]), partial());
        assert_eq!(names("terco do meio", &["terço do meio"]), full());
        assert_eq!(
            names("dois tercos a esquerda", &["dois terços à esquerda"]),
            full()
        );
    }

    #[test]
    fn mixed_languages_do_not_match() {
        assert_eq!(run("metade left"), None);
        assert_eq!(run("lado left"), None);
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
    fn four_letters_of_a_keyword_match_as_a_start() {
        assert_eq!(run("jane"), partial());
        assert_eq!(run("wind"), partial());
        assert_eq!(run("jan"), None);
        assert_eq!(run("janelas"), None);
        assert_eq!(run("windows"), None);
        assert_eq!(run("janeal"), None);
    }

    #[test]
    fn short_queries_match_nothing() {
        for query in ["me", "l", "", "   "] {
            assert_eq!(run(query), None, "{query}");
        }
    }

    #[test]
    fn three_characters_are_enough() {
        assert_eq!(run("met"), partial());
        assert_eq!(run("lef"), partial());
    }

    #[test]
    fn short_words_count_together_with_spaces_ignored() {
        assert_eq!(names("a b c", &["a b c"]), full());
        assert_eq!(names("a b", &["a b c"]), None);
    }

    #[test]
    fn a_list_of_commands_takes_one_letter() {
        let find = |query: &str| {
            let terms = Terms {
                names: &NAMES,
                ..Terms::default()
            };
            Query::short(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(find("m"), partial());
        assert_eq!(find("x"), None);
        assert_eq!(find(""), None);
        assert_eq!(find("m/"), None);
    }

    #[test]
    fn paths_match_nothing() {
        assert_eq!(run("c:\\left"), None);
        assert_eq!(run("left/half"), None);
        assert_eq!(run("metade/"), None);
    }

    #[test]
    fn full_if_any_name_is_full() {
        assert_eq!(names("half", &["half moon", "half"]), full());
    }

    #[test]
    fn empty_names_match_nothing() {
        assert_eq!(names("left", &[]), None);
    }

    #[test]
    fn a_whole_synonym_is_full_and_its_start_is_not() {
        assert_eq!(run("lado esquerdo"), full());
        assert_eq!(run("snap left"), full());
        assert_eq!(run("lado"), partial());
        assert_eq!(run("lado esq"), partial());
    }

    #[test]
    fn a_word_inside_a_synonym_finds_nothing_alone() {
        let find = |query| {
            let terms = Terms {
                names: &["desligar"],
                synonyms: &["desligar computador"],
                ..Terms::default()
            };
            Query::new(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(find("computador"), None);
        assert_eq!(find("pc"), None);
        assert_eq!(find("computador desl"), partial());
        assert_eq!(find("computador desligar"), full());
    }

    #[test]
    fn stop_words_are_ignored_on_both_sides() {
        assert_eq!(names("terco meio", &["terço do meio"]), full());
        assert_eq!(names("terço de o meio", &["terço do meio"]), full());
        assert_eq!(names("desligar o pc", &["desligar pc"]), full());
        assert_eq!(names("lock the screen", &["lock screen"]), full());
    }

    #[test]
    fn a_query_of_stop_words_is_taken_as_typed() {
        assert_eq!(names("para", &["paralelo"]), partial());
        assert_eq!(names("para", &["ir para casa"]), None);
        assert_eq!(names("the", &["theme"]), partial());
    }

    #[test]
    fn a_half_typed_stop_word_keeps_the_match() {
        assert_eq!(names("terco d", &["terço do meio"]), partial());
        assert_eq!(names("terco do", &["terço do meio"]), partial());
    }

    #[test]
    fn one_typing_mistake_matches_but_never_in_full() {
        let word = ["desligar"];
        for query in ["deslogar", "deligar", "deslligar", "desilgar"] {
            assert_eq!(names(query, &word), typo(), "{query}");
        }
        assert_eq!(names("dseligar tela", &["desligar tela"]), typo());
        for query in ["edsligar", "religar", "delgar", "deslogra", "ligades"] {
            assert_eq!(names(query, &word), None, "{query}");
        }
    }

    #[test]
    fn short_words_take_no_typing_mistake() {
        assert_eq!(names("tola", &["tela"]), None);
        assert_eq!(names("block", &["lock"]), None);
        assert_eq!(names("prnt", &["print"]), None);
        assert_eq!(names("pront", &["print"]), typo());
    }

    #[test]
    fn a_whole_word_and_more_is_not_a_typing_mistake() {
        for query in ["printer", "prints", "printf"] {
            assert_eq!(names(query, &["print", "printar"]), None, "{query}");
        }
        assert_eq!(names("printrar", &["printar"]), typo());
    }

    #[test]
    fn a_mistake_in_a_longer_word_is_not_an_ending_of_a_shorter_one() {
        let words = ["print", "printscreen", "screen", "screenshot"];
        for query in [
            "screenshoot",
            "screenshott",
            "printscren",
            "printscrean",
            "printscreem",
        ] {
            assert_eq!(names(query, &words), typo(), "{query}");
        }
        for query in ["screenshots", "printer"] {
            assert_eq!(names(query, &words), None, "{query}");
        }
    }

    #[test]
    fn a_word_beyond_the_command_never_matches_in_full() {
        let find = |query| {
            let terms = Terms {
                names: &["print da tela"],
                optional: &[&["tirar"]],
                beyond: &[(&["segundo"], &["tela"])],
                ..Terms::default()
            };
            Query::new(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(find("print da segunda tela"), partial());
        assert_eq!(find("tirar print da segunda tela"), partial());
        assert_eq!(find("segunda"), None);
        assert_eq!(find("print segunda"), None);
    }

    #[test]
    fn an_exact_phrase_is_not_found_by_its_start() {
        let terms = Terms {
            names: &["gerar"],
            synonyms: &["senha aleatoria"],
            exact_phrases: &["senha aleatoria"],
            ..Terms::default()
        };
        let find = |query| level(&Query::new(query).unwrap(), &terms);
        assert_eq!(find("senha aleatoria"), full());
        assert_eq!(find("senha"), None);
        assert_eq!(level(&Query::short("senha").unwrap(), &terms), partial());
    }

    #[test]
    fn the_better_match_wins() {
        assert!(Match::Full < Match::Start && Match::Start < Match::Typo);
        assert_eq!(names("esquerdo", &["lado esquerda", "esquerdo"]), full());
        assert_eq!(names("esquerdo", &["esquerda", "esquerdos"]), partial());
    }

    #[test]
    fn verbs_and_possessives_are_left_out() {
        let verbs = |query, name: &str| {
            let terms = Terms {
                names: &[name],
                optional: &[&["tirar", "take", "colocar"]],
                ..Terms::default()
            };
            Query::new(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(verbs("tirar um print", "print"), full());
        assert_eq!(verbs("take a print", "print"), full());
        assert_eq!(verbs("tirar", "print"), None);
        assert_eq!(verbs("colocar mascara", "colocar máscara"), full());
        assert_eq!(verbs("colocar mascara", "tirar máscara"), partial());
        assert_eq!(names("meu print", &["print"]), None);
        assert_eq!(names("desligar meu pc", &["desligar pc"]), full());
    }

    #[test]
    fn a_keyword_joins_a_name() {
        assert_eq!(run("janela esquerda"), partial());
        assert_eq!(run("left half window"), full());
        assert_eq!(run("janela relatorio"), None);
        assert_eq!(run("janela janela"), None);
    }

    #[test]
    fn context_words_join_a_name_and_find_nothing_alone() {
        let find = |query| {
            let terms = Terms {
                names: &["metade esquerda"],
                optional: &[&["tela"]],
                ..Terms::default()
            };
            Query::new(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(find("metade da tela"), partial());
        assert_eq!(find("tela"), None);
        assert_eq!(find("tela azul"), None);
    }

    #[test]
    fn loose_phrases_are_never_full() {
        let find = |query| {
            let terms = Terms {
                names: &[],
                loose: &["recorte"],
                optional: &[&["fazer"]],
                ..Terms::default()
            };
            Query::new(query).and_then(|query| level(&query, &terms))
        };
        assert_eq!(find("recorte"), partial());
        assert_eq!(find("recotre"), typo());
        assert_eq!(find("fazer recorte"), full());
        assert_eq!(find("fazer recor"), partial());
    }

    #[test]
    fn the_words_for_the_computer_are_the_same() {
        for query in ["desligar pc", "desligar computer", "desligar o windows"] {
            assert_eq!(names(query, &["desligar computador"]), full(), "{query}");
        }
        assert_eq!(names("desligar comp", &["desligar pc"]), partial());
        assert_eq!(names("desligar window", &["desligar pc"]), None);
    }

    #[test]
    fn a_name_with_fewer_words_left_is_closer() {
        let fit = |name: &str| {
            let terms = Terms {
                names: &[name],
                ..Terms::default()
            };
            score(&Query::new("desl").unwrap(), &terms.compile()).unwrap()
        };
        assert!(fit("desligar") < fit("desligar tela"));
        assert_eq!(fit("desligar o pc"), fit("desligar tela"));
    }

    #[test]
    fn an_order_is_the_verb_beside_another_word_and_its_start_alone() {
        for (order, verb) in [
            ("desliga", "desligar"),
            ("desligue", "desligar"),
            ("reinicie", "reiniciar"),
            ("bloqueia", "bloquear"),
            ("bloqueie", "bloquear"),
            ("coloque", "colocar"),
            ("troque", "trocar"),
            ("suspende", "suspender"),
            ("abra", "abrir"),
            ("saia", "sair"),
        ] {
            assert_eq!(names(order, &[verb]), partial(), "{order}");
            let phrase = format!("{verb} pc");
            assert_eq!(
                names(&format!("{order} o pc"), &[&phrase]),
                full(),
                "{order}"
            );
        }
        assert_eq!(names("deslige pc", &["desligar pc"]), full());
        assert_eq!(names("desligou pc", &["desligar pc"]), None);
    }

    /// A verb and the orders made of it.
    pub fn verb_forms(verb: &str) -> Vec<String> {
        let orders = ORDERS.iter().filter_map(|(end, forms)| {
            let stem = verb.strip_suffix(end)?;
            Some(forms.iter().map(move |form| format!("{stem}{form}")))
        });
        std::iter::once(verb.to_owned())
            .chain(orders.flatten())
            .collect()
    }

    #[test]
    fn five_letters_of_a_name_begin_it() {
        let begins = |query: &str| Query::new(query).unwrap().begins("esvaziar a lixeira");
        assert!(begins("esvaz") && begins("ESVAZIAR LIX"));
        assert!(!begins("esva") && !begins("lixeira") && !begins("esvazie"));
    }

    #[test]
    fn titles_start_in_upper_case() {
        assert_eq!(title("próximo monitor"), "Próximo monitor");
        assert_eq!(title(""), "");
    }
}
