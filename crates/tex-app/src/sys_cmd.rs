use tex_platform::BinInfo;

use crate::cmd_match::{Match, score};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    Lock,
    Sleep,
    Hibernate,
    ScreenOff,
    SignOut,
    Restart,
    ShutDown,
    EmptyBin,
    OpenBin,
    ToggleDark,
}

pub const ALL: [Command; 10] = [
    Command::Lock,
    Command::Sleep,
    Command::Hibernate,
    Command::ScreenOff,
    Command::SignOut,
    Command::Restart,
    Command::ShutDown,
    Command::EmptyBin,
    Command::OpenBin,
    Command::ToggleDark,
];

const KEYWORDS: [&str; 2] = ["sistema", "system"];

impl Command {
    /// Portuguese and English names.
    pub fn names(self) -> [&'static str; 2] {
        match self {
            Command::Lock => ["bloquear", "lock"],
            Command::Sleep => ["suspender", "sleep"],
            Command::Hibernate => ["hibernar", "hibernate"],
            Command::ScreenOff => ["desligar tela", "turn off screen"],
            Command::SignOut => ["sair da conta", "sign out"],
            Command::Restart => ["reiniciar", "restart"],
            Command::ShutDown => ["desligar", "shut down"],
            Command::EmptyBin => ["esvaziar lixeira", "empty recycle bin"],
            Command::OpenBin => ["abrir lixeira", "open recycle bin"],
            Command::ToggleDark => ["alternar tema escuro", "toggle dark mode"],
        }
    }

    /// Whether the first Enter only arms the row and a second, new key press runs it.
    pub fn confirms(self) -> bool {
        matches!(
            self,
            Command::SignOut | Command::Restart | Command::ShutDown | Command::EmptyBin
        )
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
        let name = self.names()[usize::from(english)];
        let mut letters = name.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    }

    /// The name in the other language, shown beside the title.
    pub fn hint(self, english: bool) -> &'static str {
        self.names()[usize::from(!english)]
    }
}

/// The commands that fit the query, in table order, with whether each matched by its whole name.
/// Without `hibernate` the Hibernate command is left out.
pub fn matching(query: &str, hibernate: bool) -> Vec<(Command, Match)> {
    ALL.iter()
        .filter(|&&command| hibernate || command != Command::Hibernate)
        .filter_map(|&command| score(query, &command.names(), &KEYWORDS).map(|m| (command, m)))
        .collect()
}

/// A confirmation in progress: the command whose row was armed and the query it was armed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub command: Command,
    pub armed_at_query: String,
}

/// What Enter does on a system row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Run,
    Arm,
    Ignore,
}

/// The effect of an Enter on `command` for `query`. A command that asks for confirmation is armed
/// by the first press and runs only on a later press that is not a key repeat of the same hold,
/// while the same command is still armed for the same query.
pub fn press(pending: Option<&Pending>, command: Command, query: &str, repeat: bool) -> Press {
    if !command.confirms() {
        return Press::Run;
    }
    let armed = pending.is_some_and(|p| p.command == command && p.armed_at_query == query);
    match (armed, repeat) {
        (true, false) => Press::Run,
        (true, true) => Press::Ignore,
        (false, true) => Press::Ignore,
        (false, false) => Press::Arm,
    }
}

/// The recycle bin's size, read once for each time the popup opens. `generation` is the popup
/// opening it belongs to, so a late answer of an earlier one is dropped.
#[derive(Debug, Default)]
pub struct BinCache {
    generation: u64,
    asked: bool,
    info: Option<Option<BinInfo>>,
}

impl BinCache {
    /// Whether the bin has to be read for this opening: true once per `generation`.
    pub fn want(&mut self, generation: u64) -> bool {
        if self.asked && self.generation == generation {
            return false;
        }
        *self = BinCache {
            generation,
            asked: true,
            info: None,
        };
        true
    }

    /// Keeps the answer (`None` when Windows could not say) when it is for the opening that asked.
    pub fn set(&mut self, generation: u64, info: Option<BinInfo>) -> bool {
        let current = self.asked && self.generation == generation && self.info.is_none();
        if current {
            self.info = Some(info);
        }
        current
    }

    /// What was read for `generation`: `None` while it is unknown or failed.
    pub fn info(&self, generation: u64) -> Option<BinInfo> {
        if self.asked && self.generation == generation {
            self.info.flatten()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(query: &str, hibernate: bool) -> Vec<Command> {
        matching(query, hibernate)
            .into_iter()
            .map(|(command, _)| command)
            .collect()
    }

    fn only(query: &str) -> Command {
        let found = commands(query, true);
        assert_eq!(found.len(), 1, "{query}: {found:?}");
        found[0]
    }

    #[test]
    fn every_name_in_both_languages_finds_its_command() {
        for command in ALL {
            for name in command.names() {
                let found = matching(name, true);
                let hit = found.iter().find(|(other, _)| *other == command);
                assert!(hit.is_some_and(|(_, m)| m.full), "{name}");
            }
        }
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        assert_eq!(only("HIBERNAR"), Command::Hibernate);
        assert_eq!(only("sair da conta"), Command::SignOut);
        assert_eq!(only("Alternar TEMA escuro"), Command::ToggleDark);
        assert_eq!(only("lixeira esvaziar"), Command::EmptyBin);
    }

    #[test]
    fn the_start_of_each_word_is_enough() {
        assert_eq!(only("bloq"), Command::Lock);
        assert_eq!(only("susp"), Command::Sleep);
        assert_eq!(only("emp rec"), Command::EmptyBin);
        assert_eq!(only("open rec"), Command::OpenBin);
        assert_eq!(only("sair"), Command::SignOut);
    }

    #[test]
    fn des_finds_shut_down_and_screen_off() {
        assert_eq!(
            commands("des", true),
            [Command::ScreenOff, Command::ShutDown]
        );
    }

    #[test]
    fn desligar_is_full_only_for_shut_down() {
        let found = matching("desligar", true);
        assert_eq!(found.len(), 2);
        for (command, matched) in found {
            assert_eq!(matched.full, command == Command::ShutDown, "{command:?}");
        }
        let found = matching("desligar tela", true);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, Command::ScreenOff);
        assert!(found[0].1.full);
    }

    #[test]
    fn the_keywords_list_everything_in_full() {
        for keyword in ["sistema", "system", "SISTEMA"] {
            let found = matching(keyword, true);
            assert_eq!(found.len(), ALL.len());
            assert!(found.iter().all(|(_, m)| m.full));
        }
    }

    #[test]
    fn hibernate_is_left_out_when_not_allowed() {
        assert!(commands("hibernar", false).is_empty());
        assert_eq!(commands("sistema", false).len(), ALL.len() - 1);
        assert!(!commands("sistema", false).contains(&Command::Hibernate));
        assert_eq!(commands("hibernate", true), [Command::Hibernate]);
    }

    #[test]
    fn short_queries_and_paths_match_nothing() {
        assert!(matching("lo", true).is_empty());
        assert!(matching("", true).is_empty());
        assert!(matching(r"c:\lock", true).is_empty());
        assert!(matching("relatorio", true).is_empty());
    }

    #[test]
    fn only_the_destructive_ones_confirm() {
        let confirming: Vec<Command> = ALL.into_iter().filter(|c| c.confirms()).collect();
        assert_eq!(
            confirming,
            [
                Command::SignOut,
                Command::Restart,
                Command::ShutDown,
                Command::EmptyBin
            ]
        );
    }

    #[test]
    fn rows_carry_the_position_in_all() {
        for (position, &command) in ALL.iter().enumerate() {
            assert_eq!(command.index(), position as i32);
            assert_eq!(Command::from_index(position as i32), Some(command));
        }
        assert_eq!(Command::from_index(-1), None);
        assert_eq!(Command::from_index(10), None);
    }

    #[test]
    fn titles_follow_the_language_and_hints_the_other_one() {
        assert_eq!(Command::ScreenOff.title(false), "Desligar tela");
        assert_eq!(Command::ScreenOff.hint(false), "turn off screen");
        assert_eq!(Command::ScreenOff.title(true), "Turn off screen");
        assert_eq!(Command::ScreenOff.hint(true), "desligar tela");
    }

    fn armed(command: Command, query: &str) -> Option<Pending> {
        Some(Pending {
            command,
            armed_at_query: query.to_owned(),
        })
    }

    #[test]
    fn a_command_without_confirmation_runs_at_once() {
        assert_eq!(press(None, Command::Lock, "bloquear", false), Press::Run);
        assert_eq!(press(None, Command::OpenBin, "lixeira", false), Press::Run);
    }

    #[test]
    fn the_first_press_arms_and_a_new_press_runs() {
        let pending = armed(Command::ShutDown, "desligar");
        assert_eq!(
            press(None, Command::ShutDown, "desligar", false),
            Press::Arm
        );
        assert_eq!(
            press(pending.as_ref(), Command::ShutDown, "desligar", false),
            Press::Run
        );
    }

    #[test]
    fn a_held_key_never_runs_nor_arms() {
        let pending = armed(Command::ShutDown, "desligar");
        assert_eq!(
            press(pending.as_ref(), Command::ShutDown, "desligar", true),
            Press::Ignore
        );
        assert_eq!(
            press(None, Command::ShutDown, "desligar", true),
            Press::Ignore
        );
    }

    #[test]
    fn another_command_or_query_is_not_armed() {
        let pending = armed(Command::ShutDown, "desligar");
        assert_eq!(
            press(pending.as_ref(), Command::Restart, "desligar", false),
            Press::Arm
        );
        assert_eq!(
            press(pending.as_ref(), Command::ShutDown, "desligar t", false),
            Press::Arm
        );
    }

    fn bin(items: u64) -> Option<BinInfo> {
        Some(BinInfo { items, bytes: 10 })
    }

    #[test]
    fn the_bin_is_read_once_per_opening() {
        let mut cache = BinCache::default();
        assert!(cache.want(3));
        assert!(!cache.want(3));
        assert!(cache.want(4));
        assert!(!cache.want(4));
    }

    #[test]
    fn the_first_opening_is_read_even_at_generation_zero() {
        let mut cache = BinCache::default();
        assert!(cache.want(0));
        assert!(!cache.want(0));
    }

    #[test]
    fn an_answer_of_another_opening_is_dropped() {
        let mut cache = BinCache::default();
        assert!(!cache.set(1, bin(5)));
        cache.want(1);
        cache.want(2);
        assert!(!cache.set(1, bin(5)));
        assert_eq!(cache.info(2), None);
        assert!(cache.set(2, bin(7)));
        assert_eq!(cache.info(2), bin(7));
        assert_eq!(cache.info(1), None);
        assert_eq!(cache.info(3), None);
    }

    #[test]
    fn a_failed_read_leaves_no_info_and_is_not_asked_again() {
        let mut cache = BinCache::default();
        cache.want(1);
        assert!(cache.set(1, None));
        assert_eq!(cache.info(1), None);
        assert!(!cache.want(1));
        assert!(!cache.set(1, bin(1)));
    }
}
