use std::sync::LazyLock;

use crate::cmd_match::{self, Fit, Matcher, Query, Terms, score};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    Region,
    FullScreen,
    AllMonitors,
}

pub const ALL: [Command; 3] = [Command::Region, Command::FullScreen, Command::AllMonitors];

static MATCHERS: LazyLock<[Matcher; 3]> = LazyLock::new(|| ALL.map(Command::matcher));

const KEYWORDS: [&str; 4] = ["captura", "capture", "captura de tela", "screen capture"];

/// Actions and the targets each of them takes.
type Pairs = (&'static [&'static str], &'static [&'static str]);
const SHOTS: [&str; 7] = [
    "print",
    "printar",
    "printscreen",
    "screenshot",
    "captura",
    "capturar",
    "capture",
];
const PHOTOS: [&str; 2] = ["foto", "picture"];
const COPIES: [&str; 4] = ["copiar", "copy", "salvar", "save"];
const SCREENS: [&str; 6] = [
    "tela",
    "tela inteira",
    "full screen",
    "fullscreen",
    "área de trabalho",
    "desktop",
];
const EVERY: [&str; 4] = ["telas", "todos os monitores", "duas telas", "all monitors"];
/// What [`COPIES`] take, only when typed in full: "copiar monitores" may be a file.
const EVERY_COPY: [&str; 3] = ["todos os monitores", "duas telas", "all monitors"];

/// What may come before a phrase, as in "tirar print".
const VERBS: [&str; 10] = [
    "tirar", "fazer", "faz", "dar", "bater", "take", "make", "do", "get", "grab",
];
/// What it takes a picture of, as in "print da tela atual" or "print do pc".
const CONTEXT: [&str; 7] = [
    "selecionada",
    "selected",
    "atual",
    "ativa",
    "current",
    "active",
    "pc",
];
/// A monitor chosen by its place or number, which no command captures alone.
const PLACES: [&str; 6] = ["segundo", "other", "direita", "esquerda", "right", "left"];
const NUMBERS: [&str; 1] = ["2"];
/// The words that name a screen, beside which a number is a monitor ("print 2" is a file).
const NAMED: [&str; 3] = ["tela", "telas", "desktop"];
/// The words that may join a phrase: the verbs, then the rest.
pub const OPTIONAL: &[&[&str]] = &[&VERBS, &CONTEXT];

/// Every action of the pair before every target.
fn joined((actions, targets): &Pairs) -> Vec<String> {
    let every = |action| {
        targets
            .iter()
            .map(move |target| format!("{action} {target}"))
    };
    actions.iter().flat_map(every).collect()
}

impl Command {
    /// Portuguese and English names.
    pub fn names(self) -> [&'static str; 2] {
        match self {
            Command::Region => ["capturar região", "capture region"],
            Command::FullScreen => ["capturar tela inteira", "capture full screen"],
            Command::AllMonitors => ["capturar todos os monitores", "capture all monitors"],
        }
    }

    /// Other Portuguese and English ways to ask for it, as Settings lists them.
    pub fn synonyms(self) -> [&'static [&'static str]; 2] {
        match self {
            Command::Region => [
                &[
                    "print",
                    "screenshot",
                    "printar",
                    "print da janela",
                    "recortar tela",
                ],
                &[
                    "screenshot",
                    "print",
                    "screenshot window",
                    "snip screen",
                    "partial screenshot",
                ],
            ],
            Command::FullScreen => [
                &[
                    "print da tela",
                    "printar tela",
                    "print tela inteira",
                    "copiar tela",
                    "foto da tela",
                ],
                &[
                    "print screen",
                    "prtsc",
                    "full screenshot",
                    "copy screen",
                    "picture of the screen",
                ],
            ],
            Command::AllMonitors => [
                &["print de todos os monitores", "print das duas telas"],
                &["screenshot all monitors", "screenshot both screens"],
            ],
        }
    }

    /// The other phrases that find it: every action with every target.
    fn pairs(self) -> &'static [Pairs] {
        match self {
            Command::Region => &[
                (
                    &SHOTS,
                    &[
                        "região",
                        "região da tela",
                        "parcial",
                        "partial",
                        "janela",
                        "window",
                    ],
                ),
                (
                    &["recortar", "recorte", "snip"],
                    &["tela", "região", "região da tela", "janela", "window"],
                ),
                (&["selecionar", "select"], &["região", "região da tela"]),
            ],
            Command::FullScreen => &[
                (&SHOTS, &["inteira", "full", "tudo"]),
                (&SHOTS, &SCREENS),
                (&PHOTOS, &SCREENS),
                (&COPIES, &SCREENS),
            ],
            Command::AllMonitors => &[(&SHOTS, &EVERY), (&PHOTOS, &EVERY), (&COPIES, &EVERY_COPY)],
        }
    }

    /// The names of the key and the phrases that are not an action and a target.
    fn others(self) -> &'static [&'static str] {
        match self {
            Command::Region => &["screen shot"],
            Command::FullScreen => &[
                "printscreen",
                "prtscn",
                "prtscr",
                "prtscrn",
                "prt sc",
                "prt scr",
                "prt scrn",
                "prt screen",
                "prnt screen",
                "print scrn",
                "capturar imagem da tela",
            ],
            Command::AllMonitors => &[],
        }
    }

    /// Phrases that find it but could also mean something else, so they never match in full.
    fn loose(self) -> &'static [&'static str] {
        match self {
            Command::Region => &[
                "prints",
                "screenshots",
                "recortar imagem",
                "recorte",
                "snipping tool",
                "screenshot tool",
                "ferramenta de captura",
                "ferramenta de recorte",
            ],
            _ => &[],
        }
    }

    fn phrases(self) -> Vec<String> {
        let pairs = self.pairs().iter().flat_map(joined);
        let listed = self.synonyms().concat().into_iter();
        let others = listed.chain(self.others().iter().copied());
        others.map(str::to_owned).chain(pairs).collect()
    }

    fn matcher(self) -> Matcher {
        let phrases = self.phrases();
        let phrases: Vec<&str> = phrases.iter().map(String::as_str).collect();
        let copies = joined(&(&COPIES, &EVERY_COPY));
        let copies: Vec<&str> = copies.iter().map(String::as_str).collect();
        let named = [SHOTS.as_slice(), &NAMED].concat();
        Terms {
            names: &self.names(),
            synonyms: &phrases,
            loose: self.loose(),
            keywords: &KEYWORDS,
            keyword_verbs: &VERBS,
            optional: OPTIONAL,
            beyond: &[(&PLACES, &named), (&NUMBERS, &NAMED)],
            exact_phrases: &copies,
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
    use crate::cmd_match::Match;

    fn found(query: &str) -> Vec<(Command, Fit)> {
        Query::new(query).map_or_else(Vec::new, |query| matching(&query))
    }

    fn find(query: &str) -> Vec<(Command, Match)> {
        found(query)
            .into_iter()
            .map(|(command, fit)| (command, fit.level))
            .collect()
    }

    #[test]
    fn print_is_full_only_for_the_region() {
        assert_eq!(
            find("print"),
            [
                (Command::Region, Match::Full),
                (Command::FullScreen, Match::Start),
                (Command::AllMonitors, Match::Start)
            ]
        );
        assert_eq!(find("screenshot")[0], (Command::Region, Match::Full));
    }

    #[test]
    fn print_of_the_screen_is_full_for_the_whole_screen() {
        for query in ["print da tela", "print tela", "print tela inteira"] {
            let full: Vec<Command> = find(query)
                .into_iter()
                .filter(|(_, matched)| *matched == Match::Full)
                .map(|(command, _)| command)
                .collect();
            assert_eq!(full, [Command::FullScreen], "{query}");
        }
    }

    #[test]
    fn the_keywords_list_every_command_in_full() {
        for keyword in ["captura", "Capture"] {
            let found = find(keyword);
            assert_eq!(found.len(), ALL.len());
            assert!(found.iter().all(|(_, matched)| *matched == Match::Full));
        }
        assert!(find("capt").iter().all(|(_, m)| *m == Match::Start));
        assert_eq!(find("capt").len(), ALL.len());
    }

    #[test]
    fn every_action_finds_every_target() {
        for command in ALL {
            for phrase in command.phrases() {
                let full = find(&phrase).contains(&(command, Match::Full));
                assert!(full, "{phrase}");
            }
        }
    }

    #[test]
    fn a_typing_mistake_still_finds_them() {
        assert_eq!(find("capturra regiao")[0], (Command::Region, Match::Typo));
        assert!(find("relatorio").is_empty());
    }

    #[test]
    fn rows_carry_the_position_in_all() {
        for (position, &command) in ALL.iter().enumerate() {
            assert_eq!(command.index(), position as i32);
            assert_eq!(Command::from_index(position as i32), Some(command));
        }
        assert_eq!(Command::from_index(-1), None);
        assert_eq!(Command::from_index(3), None);
    }

    #[test]
    fn titles_follow_the_language_and_hints_the_other_one() {
        assert_eq!(Command::Region.title(false), "Capturar região");
        assert_eq!(Command::Region.hint(false), "capture region");
        assert_eq!(Command::FullScreen.title(true), "Capture full screen");
    }
}
