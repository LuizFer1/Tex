use std::sync::LazyLock;

use crate::cmd_match::{self, Fit, Matcher, Query, Terms, score};
use crate::mask_cmd;

/// The commands that work on text, as the `>` list and Settings show them. Typing the word and a
/// space opens their panel (`mask_cmd`), so here they only complete the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    Clean,
    Format,
    Generate,
}

pub const ALL: [Command; 3] = [Command::Clean, Command::Format, Command::Generate];

static MATCHERS: LazyLock<[Matcher; 3]> = LazyLock::new(|| ALL.map(Command::matcher));

const KEYWORDS: [&str; 2] = ["texto", "text"];
/// Their first words alone are more likely a file.
const EXACT_PHRASES: [&str; 5] = [
    "senha aleatória",
    "cpf aleatório",
    "random password",
    "nova senha",
    "new password",
];

impl Command {
    /// Portuguese and English words, the ones `mask_cmd` reads.
    pub fn names(self) -> [&'static str; 2] {
        match self {
            Command::Clean => ["limpar", "clean"],
            Command::Format => ["formatar", "maskup"],
            Command::Generate => ["gerar", "generate"],
        }
    }

    /// Other Portuguese and English ways to ask for it.
    pub fn synonyms(self) -> [&'static [&'static str]; 2] {
        match self {
            Command::Clean => [
                &["tirar máscara", "remover máscara", "tirar pontuação"],
                &["remove mask", "remove punctuation"],
            ],
            Command::Format => [
                &["aplicar máscara", "colocar máscara"],
                &["apply mask", "add mask"],
            ],
            Command::Generate => [
                &[
                    "criar senha",
                    "criar cpf",
                    "criar cnpj",
                    "gerador de senha",
                    "gerador de cpf",
                    "gerador de cnpj",
                    "senha aleatória",
                    "cpf aleatório",
                ],
                &[
                    "create password",
                    "make password",
                    "password generator",
                    "cpf generator",
                    "random password",
                ],
            ],
        }
    }

    /// Phrases that find it but could also name a file, so they never match in full.
    fn loose(self) -> &'static [&'static str] {
        match self {
            Command::Generate => &["nova senha", "new password"],
            _ => &[],
        }
    }

    fn matcher(self) -> Matcher {
        Terms {
            names: &self.names(),
            synonyms: &self.synonyms().concat(),
            loose: self.loose(),
            exact_phrases: &EXACT_PHRASES,
            keywords: &KEYWORDS,
            ..Terms::default()
        }
        .compile()
    }

    /// The position in [`ALL`], which is what the popup row carries.
    pub fn index(self) -> i32 {
        ALL.iter()
            .position(|&command| command == self)
            .map_or(-1, |index| index as i32)
    }

    pub fn from_index(index: i32) -> Option<Command> {
        usize::try_from(index)
            .ok()
            .and_then(|index| ALL.get(index).copied())
    }

    /// The name in the interface language, capitalized, as the row shows it.
    pub fn title(self, english: bool) -> String {
        cmd_match::title(self.names()[usize::from(english)])
    }

    /// The name in the other language, shown beside the title.
    pub fn hint(self, english: bool) -> &'static str {
        self.names()[usize::from(!english)]
    }

    /// What Enter leaves in the search field: the word, the space that makes it the chip and what
    /// `term`, the text after the `>`, already had after the word.
    pub fn completion(self, english: bool, term: &str) -> String {
        let rest = typed(term).map_or("", |(_, rest)| rest);
        format!("{} {rest}", self.names()[usize::from(english)])
    }
}

/// The command and what follows it when `term` is a whole word of one and more text, as in
/// "gerar cpf".
pub fn typed(term: &str) -> Option<(Command, &str)> {
    let (word, rest) = mask_cmd::split_chip(term)?;
    let command = match mask_cmd::command_kind(word)? {
        mask_cmd::Kind::Clean => Command::Clean,
        mask_cmd::Kind::Format => Command::Format,
        mask_cmd::Kind::Generate => Command::Generate,
    };
    (!rest.is_empty()).then_some((command, rest))
}

/// The commands that fit the query, in table order, with how well each one does.
pub fn matching(query: &Query) -> Vec<(Command, Fit)> {
    ALL.into_iter()
        .zip(MATCHERS.iter())
        .filter_map(|(command, matcher)| Some((command, score(query, matcher)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_completion_opens_the_command() {
        let kinds = [
            mask_cmd::Kind::Clean,
            mask_cmd::Kind::Format,
            mask_cmd::Kind::Generate,
        ];
        for (command, kind) in ALL.into_iter().zip(kinds) {
            for english in [false, true] {
                let parsed = mask_cmd::parse(&command.completion(english, "")).unwrap();
                assert_eq!(parsed.kind, kind);
                assert_eq!(parsed.rest, "");
            }
        }
    }

    #[test]
    fn the_completion_keeps_what_follows_the_word() {
        assert_eq!(
            Command::Generate.completion(false, "gerar cpf"),
            "gerar cpf"
        );
        assert_eq!(
            Command::Generate.completion(true, "gerar cpf 3"),
            "generate cpf 3"
        );
        assert_eq!(Command::Clean.completion(false, "limp"), "limpar ");
        assert_eq!(typed("gerar"), None);
        assert_eq!(typed("gerar "), None);
        assert_eq!(typed("criar senha"), None);
    }

    #[test]
    fn a_letter_is_enough_in_a_list_of_commands() {
        let find = |text: &str| -> Vec<Command> {
            let query = Query::short(text).unwrap();
            matching(&query).into_iter().map(|(c, _)| c).collect()
        };
        assert_eq!(find("l"), [Command::Clean]);
        assert_eq!(find("mascara"), [Command::Clean, Command::Format]);
        assert_eq!(find("senha"), [Command::Generate]);
        assert_eq!(find("cpf"), [Command::Generate]);
        assert_eq!(find("tirar mascara")[0], Command::Clean);
        assert_eq!(find("texto"), ALL);
    }

    #[test]
    fn rows_carry_the_position_in_all() {
        for (position, &command) in ALL.iter().enumerate() {
            assert_eq!(command.index(), position as i32);
            assert_eq!(Command::from_index(position as i32), Some(command));
        }
        assert_eq!(Command::from_index(3), None);
    }
}
