use crate::cmd_match::{Fit, Match, Query};
use crate::results::Category;
use crate::{capture_cmd, sys_cmd, text_cmd, window_cmd};

/// The groups of commands in the order the `>` list and Settings show them: the long one last.
pub const GROUPS: [Category; 4] = [
    Category::System,
    Category::Capture,
    Category::Text,
    Category::Window,
];

/// Any command that can be typed in the popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Text(text_cmd::Command),
    Window(window_cmd::Command),
    System(sys_cmd::Command),
    Capture(capture_cmd::Command),
}

impl Command {
    /// The name in the interface language, capitalized, as the row shows it.
    pub fn title(self, english: bool) -> String {
        match self {
            Command::Text(command) => command.title(english),
            Command::Window(command) => command.title(english),
            Command::System(command) => command.title(english),
            Command::Capture(command) => command.title(english),
        }
    }

    /// The name in the other language, shown beside the title.
    pub fn hint(self, english: bool) -> &'static str {
        match self {
            Command::Text(command) => command.hint(english),
            Command::Window(command) => command.hint(english),
            Command::System(command) => command.hint(english),
            Command::Capture(command) => command.hint(english),
        }
    }

    /// The other ways to ask for it in the interface language.
    pub fn synonyms(self, english: bool) -> &'static [&'static str] {
        let both = match self {
            Command::Text(command) => command.synonyms(),
            Command::Window(command) => command.synonyms(),
            Command::System(command) => command.synonyms(),
            Command::Capture(command) => command.synonyms(),
        };
        both[usize::from(english)]
    }

    /// The position in its group's table, which is what the rows carry.
    pub fn index(self) -> i32 {
        match self {
            Command::Text(command) => command.index(),
            Command::Window(command) => command.index(),
            Command::System(command) => command.index(),
            Command::Capture(command) => command.index(),
        }
    }

    /// Whether the query is the start of one of its names and choosing it by mistake costs little:
    /// it only moves a window, or it asks before it runs.
    pub fn begins_safely(self, query: &Query) -> bool {
        let names = match self {
            Command::Window(command) => command.names(),
            Command::System(command) if command.confirms() => command.names(),
            _ => return false,
        };
        names.iter().any(|name| query.begins(name))
    }

    pub fn confirms(self) -> bool {
        matches!(self, Command::System(command) if command.confirms())
    }
}

/// The groups that may show besides the text commands, which always do; `system` holds
/// whether the machine can hibernate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Available {
    pub windows: bool,
    pub system: Option<bool>,
    pub capture: bool,
}

impl Available {
    pub fn all(hibernate: bool) -> Self {
        Self {
            windows: true,
            system: Some(hibernate),
            capture: true,
        }
    }

    fn every(self, group: Category) -> Vec<Command> {
        match group {
            Category::Text => text_cmd::ALL.map(Command::Text).to_vec(),
            Category::Window if self.windows => window_cmd::ALL.map(Command::Window).to_vec(),
            Category::System => self.system.map_or_else(Vec::new, |hibernate| {
                sys_cmd::available(hibernate).map(Command::System).collect()
            }),
            Category::Capture if self.capture => capture_cmd::ALL.map(Command::Capture).to_vec(),
            _ => Vec::new(),
        }
    }
}

/// A group of commands that fit a query, the closest first.
pub struct Found {
    pub group: Category,
    pub best: Fit,
    pub commands: Vec<(Command, Match)>,
}

/// The commands of `group` that fit the query, the closest first and in table order among equals.
/// The ones found through a typing mistake are left out beside a full match.
fn matching(group: Category, query: &Query, available: Available) -> Vec<(Command, Fit)> {
    fn wrap<C>(found: Vec<(C, Fit)>, wrap: fn(C) -> Command) -> Vec<(Command, Fit)> {
        found.into_iter().map(|(c, fit)| (wrap(c), fit)).collect()
    }
    let mut found = match group {
        Category::Text => wrap(text_cmd::matching(query), Command::Text),
        Category::Window if available.windows => wrap(window_cmd::matching(query), Command::Window),
        Category::System => available.system.map_or_else(Vec::new, |hibernate| {
            wrap(sys_cmd::matching(query, hibernate), Command::System)
        }),
        Category::Capture if available.capture => {
            wrap(capture_cmd::matching(query), Command::Capture)
        }
        _ => Vec::new(),
    };
    found.sort_by_key(|(_, fit)| *fit);
    if found.first().is_some_and(|(_, fit)| fit.full()) {
        found.retain(|(_, fit)| fit.level != Match::Typo);
    }
    found
}

/// The groups among `groups` with commands that fit the query, the one with the closest command
/// first and in the order given among equals. A group that only matched through a typing mistake
/// is left out when another one matched without it.
pub fn find(groups: &[Category], query: &Query, available: Available) -> Vec<Found> {
    let mut found: Vec<Found> = groups
        .iter()
        .filter_map(|&group| {
            let commands = matching(group, query, available);
            let best = commands.first()?.1;
            Some(Found {
                group,
                best,
                commands: commands
                    .into_iter()
                    .map(|(command, fit)| (command, fit.level))
                    .collect(),
            })
        })
        .collect();
    found.sort_by_key(|found| found.best);
    if found.first().is_some_and(|f| f.best.level != Match::Typo) {
        found.retain(|found| found.best.level != Match::Typo);
    }
    found
}

/// The available groups and their commands that fit `filter`: all of them in their own order when
/// it is empty, only the text command when its word and more were typed, or as [`find`] orders them.
pub fn list(filter: &str, available: Available) -> Vec<(Category, Vec<(Command, Match)>)> {
    if filter.trim().is_empty() {
        return GROUPS
            .into_iter()
            .map(|group| {
                let every = available.every(group).into_iter();
                (group, every.map(|command| (command, Match::Full)).collect())
            })
            .filter(|(_, commands): &(_, Vec<_>)| !commands.is_empty())
            .collect();
    }
    if let Some((command, _)) = text_cmd::typed(filter)
        && !(available.system.is_some() && sys_cmd::claims(filter))
    {
        return vec![(Category::Text, vec![(Command::Text(command), Match::Full)])];
    }
    let Some(query) = Query::short(filter) else {
        return Vec::new();
    };
    find(&GROUPS, &query, available)
        .into_iter()
        .map(|found| (found.group, found.commands))
        .collect()
}

/// What follows the `>` of a query that asks for the list of commands.
pub fn browse_term(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix('>').map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd_match::tests::verb_forms;

    /// What a search for a file may look like and no command answers to.
    const FILE_NAMES: [&str; 63] = [
        "relatorio",
        "contrato",
        "planilha de gastos",
        "computador",
        "notebook",
        "windows",
        "gravar",
        "gravar tela",
        "meu computador",
        "meu print",
        "print contrato",
        "print 2",
        "sistema solar",
        "sistema operacional",
        "janela azul",
        "tela de login",
        "mover arquivos",
        "colocar no site",
        "texto do email",
        "light.png",
        "screenshot 2026",
        "captura de pantalla",
        "printer",
        "printf",
        "print comprovante",
        "abrir print",
        "foto da praia",
        "foto do monitor velho",
        "maquina de lavar",
        "segundo semestre",
        "tela do projeto",
        "trocar pneu",
        "mudar senha",
        "conta de luz",
        "desligar a luz",
        "reiniciar vida",
        "windows update",
        "outro arquivo",
        "monitor lg",
        "lixo eletronico",
        "tema do trabalho",
        "modo de preparo",
        "meio ambiente",
        "centro da cidade",
        "metade do valor",
        "dark souls",
        "night club",
        "turn on",
        "change log",
        "switch case",
        "second draft",
        "trash metal",
        "left join",
        "user guide",
        "foto da direita",
        "copiar para a direita",
        "salvar outro",
        "copy left",
        "copiar monitores",
        "salvar telas",
        "senha",
        "senha do banco",
        "nova pasta",
    ];

    fn everything() -> Vec<Command> {
        list("", Available::all(true))
            .into_iter()
            .flat_map(|(_, commands)| commands)
            .map(|(command, _)| command)
            .collect()
    }

    /// Every phrase a command answers to, in both languages.
    fn phrases(command: Command) -> Vec<String> {
        [false, true]
            .into_iter()
            .flat_map(|english| {
                command
                    .synonyms(english)
                    .iter()
                    .map(|synonym| (*synonym).to_owned())
                    .chain([command.title(english)])
            })
            .collect()
    }

    fn full(text: &str) -> Vec<Command> {
        let query = Query::short(text).unwrap();
        GROUPS
            .into_iter()
            .flat_map(|group| matching(group, &query, Available::all(true)))
            .filter(|(_, matched)| matched.full())
            .map(|(command, _)| command)
            .collect()
    }

    #[test]
    fn every_phrase_is_full_for_its_command_only() {
        for command in everything() {
            for phrase in phrases(command) {
                assert_eq!(full(&phrase), [command], "{phrase}");
            }
        }
    }

    #[test]
    fn a_synonym_of_one_word_is_specific() {
        const SPECIFIC: [&str; 18] = [
            "prtscn",
            "prtscrn",
            "prtscr",
            "desmaximizar",
            "unmaximize",
            "reinicializar",
            "deslogar",
            "shutdown",
            "poweroff",
            "reboot",
            "logoff",
            "logout",
            "screenshot",
            "print",
            "printar",
            "printscreen",
            "prtsc",
            "fullscreen",
        ];
        for command in everything() {
            for english in [false, true] {
                for synonym in command.synonyms(english) {
                    assert!(
                        synonym.contains(' ') || SPECIFIC.contains(synonym),
                        "{synonym}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_phrase_with_one_letter_changed_is_never_full() {
        for command in everything() {
            for phrase in phrases(command) {
                for at in (0..phrase.chars().count()).step_by(4) {
                    let typed: String = phrase
                        .chars()
                        .enumerate()
                        .map(|(index, c)| if index == at && c != ' ' { 'w' } else { c })
                        .collect();
                    if typed.to_lowercase() != phrase.to_lowercase() {
                        assert_eq!(full(&typed), [], "{typed}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_whole_list_has_the_groups_in_order() {
        let groups = list("", Available::all(true));
        let order: Vec<Category> = groups.iter().map(|(group, _)| *group).collect();
        assert_eq!(order, GROUPS);
        let sizes: Vec<usize> = groups.iter().map(|(_, commands)| commands.len()).collect();
        assert_eq!(sizes, [10, 3, 3, 19]);
        assert_eq!(list("  ", Available::all(false))[0].1.len(), 9);
    }

    #[test]
    fn groups_turned_off_are_left_out() {
        let groups = list("", Available::default());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, Category::Text);
        assert!(list("desligar", Available::default()).is_empty());
        assert!(list("print", Available::default()).is_empty());
        assert!(list("maximizar", Available::default()).is_empty());
    }

    #[test]
    fn the_filter_takes_one_letter_and_puts_the_best_group_first() {
        let groups = list("desl", Available::all(true));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].1,
            [
                (Command::System(sys_cmd::Command::ShutDown), Match::Start),
                (Command::System(sys_cmd::Command::SignOut), Match::Start),
                (Command::System(sys_cmd::Command::ScreenOff), Match::Start)
            ]
        );
        assert!(!list("d", Available::all(true)).is_empty());
        let groups = list("lock", Available::all(true));
        assert_eq!(groups[0].0, Category::System);
        let groups = list("full screen", Available::all(true));
        assert_eq!(groups[0].0, Category::Window);
        assert_eq!(groups[1].0, Category::Capture);
        assert!(list("xyzw", Available::all(true)).is_empty());
        assert!(list(r"c:\", Available::all(true)).is_empty());
    }

    fn search(text: &str) -> Vec<Found> {
        Query::new(text).map_or_else(Vec::new, |query| {
            find(&GROUPS, &query, Available::all(true))
        })
    }

    #[test]
    fn natural_phrases_find_their_command_first() {
        use capture_cmd::Command::{AllMonitors, FullScreen, Region};
        use sys_cmd::Command::*;
        use window_cmd::Command::{
            BottomHalf, LeftHalf, Maximize, NextDisplay, PreviousDisplay, RightHalf, TopHalf,
        };
        const FULL: bool = true;
        const BELOW: bool = false;
        let capture = |(q, c, full)| (q, Command::Capture(c), full);
        let system = |(q, c, full)| (q, Command::System(c), full);
        let window = |(q, c, full)| (q, Command::Window(c), full);
        let table = [
            ("tirar print", Region, FULL),
            ("tirar um print", Region, FULL),
            ("tirar print da tela", FullScreen, FULL),
            ("printar", Region, FULL),
            ("printar a tela", FullScreen, FULL),
            ("printscreen", FullScreen, FULL),
            ("prtsc", FullScreen, FULL),
            ("print da região", Region, FULL),
            ("foto da tela", FullScreen, FULL),
            ("tirar foto da tela", FullScreen, FULL),
            ("recorte", Region, BELOW),
            ("take a screenshot", Region, FULL),
            ("snipping tool", Region, BELOW),
            ("ferramenta de recorte", Region, BELOW),
            ("capturar área", Region, FULL),
            ("printar região", Region, FULL),
            ("screenshot region", Region, FULL),
            ("screenshot da tela", FullScreen, FULL),
            ("selecionar região", Region, FULL),
            ("print parcial", Region, FULL),
            ("partial screenshot", Region, FULL),
            ("screenshots", Region, BELOW),
            ("copiar tela", FullScreen, FULL),
            ("copiar a tela", FullScreen, FULL),
            ("salvar tela", FullScreen, FULL),
            ("save the screen", FullScreen, FULL),
            ("printscreen da tela", FullScreen, FULL),
            ("print de todos os monitores", AllMonitors, FULL),
            ("tirar print de todas as telas", AllMonitors, FULL),
            ("print dos dois monitores", AllMonitors, FULL),
            ("screenshot of both screens", AllMonitors, FULL),
            ("print das telas", AllMonitors, FULL),
            ("print dos monitores", AllMonitors, FULL),
            ("print nos monitores", AllMonitors, FULL),
            ("foto das telas", AllMonitors, FULL),
            ("screenshot of the screens", AllMonitors, FULL),
            ("print da segunda tela", FullScreen, BELOW),
            ("print do outro monitor", FullScreen, BELOW),
            ("print tela 2", FullScreen, BELOW),
            ("print de tudo", FullScreen, FULL),
            ("recortar imagem", Region, BELOW),
            ("prints", Region, BELOW),
            ("tirar prints", Region, FULL),
            ("print monitor 2", FullScreen, BELOW),
            ("copiar todos os monitores", AllMonitors, FULL),
            ("screenshoot", Region, BELOW),
            ("screenshott", Region, BELOW),
            ("printscren", FullScreen, BELOW),
            ("printscrean", FullScreen, BELOW),
            ("printscreem", FullScreen, BELOW),
        ]
        .map(capture)
        .into_iter()
        .chain(
            [
                ("desligar meu computador", ShutDown, FULL),
                ("shut down my pc", ShutDown, FULL),
                ("reiniciar o sistema", Restart, FULL),
                ("reiniciar windows", Restart, FULL),
                ("bloquear computador", Lock, FULL),
                ("travar computador", Lock, FULL),
                ("suspender computador", Sleep, FULL),
                ("dormir", Sleep, BELOW),
                ("suspensão", Sleep, BELOW),
                ("hibernação", Hibernate, BELOW),
                ("modo noturno", ToggleDark, FULL),
                ("tema claro", ToggleDark, FULL),
                ("ativar modo escuro", ToggleDark, FULL),
                ("mudar para modo escuro", ToggleDark, FULL),
                ("mudar para tema claro", ToggleDark, FULL),
                ("trocar tema", ToggleDark, FULL),
                ("trocar para o tema escuro", ToggleDark, FULL),
                ("enable dark mode", ToggleDark, FULL),
                ("switch to dark theme", ToggleDark, FULL),
                ("desligar notebook", ShutDown, FULL),
                ("trancar tela", Lock, FULL),
                ("trocar usuário", Lock, FULL),
                ("switch user", Lock, FULL),
                ("excluir lixeira", EmptyBin, FULL),
                ("deslogar", SignOut, FULL),
                ("trash", EmptyBin, BELOW),
                ("desl", ShutDown, BELOW),
                ("desliga", ShutDown, BELOW),
                ("desliga pc", ShutDown, FULL),
                ("como desligar o pc", ShutDown, FULL),
                ("preciso reiniciar", Restart, FULL),
                ("resetar pc", Restart, FULL),
                ("modo dormir", Sleep, FULL),
                ("poweroff", ShutDown, FULL),
                ("tela escura", ToggleDark, BELOW),
                ("mudar para tela escura", ToggleDark, FULL),
                ("resetar o computador", Restart, FULL),
                ("desligar os monitores", ScreenOff, FULL),
                ("desligar todos os monitores", ScreenOff, FULL),
                ("apagar as telas", ScreenOff, FULL),
                ("turn off the monitors", ScreenOff, FULL),
            ]
            .map(system),
        )
        .chain(
            [
                ("janela esquerda", LeftHalf, BELOW),
                ("janela na esquerda", LeftHalf, BELOW),
                ("window left", LeftHalf, BELOW),
                ("mover para esquerda", LeftHalf, BELOW),
                ("colocar na direita", RightHalf, BELOW),
                ("right", RightHalf, BELOW),
                ("metade da tela", LeftHalf, BELOW),
                ("metade de cima da tela", TopHalf, FULL),
                ("dividir tela", LeftHalf, BELOW),
                ("meia tela", LeftHalf, BELOW),
                ("embaixo", BottomHalf, BELOW),
                ("janela embaixo", BottomHalf, FULL),
                ("meia tela esquerda", LeftHalf, FULL),
                ("meia tela direita", RightHalf, FULL),
                ("half screen", LeftHalf, BELOW),
                ("fullscreen", Maximize, FULL),
                ("maximizar a janela", Maximize, FULL),
                ("mover para outro monitor", NextDisplay, FULL),
                ("mandar para outro monitor", NextDisplay, FULL),
                ("trocar de monitor", NextDisplay, FULL),
                ("segundo monitor", NextDisplay, FULL),
                ("monitor da direita", NextDisplay, BELOW),
                ("monitor direito", NextDisplay, BELOW),
                ("mover para o monitor da direita", NextDisplay, FULL),
                ("monitor da esquerda", PreviousDisplay, BELOW),
                ("right monitor", NextDisplay, BELOW),
                ("janela em tela cheia", Maximize, FULL),
            ]
            .map(window),
        )
        .chain(
            [
                ("senha aleatória", FULL),
                ("cpf aleatório", FULL),
                ("nova senha", BELOW),
            ]
            .map(|(q, full)| (q, Command::Text(text_cmd::Command::Generate), full)),
        );
        for (query, command, full) in table {
            let found = search(query);
            let best = found.first().map(|f| (f.commands[0].0, f.best.full()));
            assert_eq!(best, Some((command, full)), "{query}");
        }
    }

    #[test]
    fn everyday_phrases_are_full_for_their_command() {
        use capture_cmd::Command::*;
        use sys_cmd::Command::*;
        use window_cmd::Command::*;
        let table: &[(Command, &[&str])] = &[
            (
                Command::Capture(Region),
                &[
                    "print da área selecionada",
                    "capturar a área selecionada",
                    "screenshot selected area",
                    "print this window",
                    "print the window",
                    "screenshot da janela",
                    "print da janela atual",
                    "print da janela ativa",
                    "capture current window",
                    "screenshot the active window",
                    "quero tirar um print",
                    "print only a part",
                    "dar um print agora",
                    "captura de tela",
                    "tirar captura de tela",
                    "captura da tela",
                    "fazer uma captura de tela",
                    "screen capture",
                    "take a screen capture",
                    "dar print",
                    "dar um print",
                    "bater print",
                    "bater um print",
                    "tira um print",
                    "faz um print",
                    "print da janela",
                    "tirar print da janela",
                    "tirar print de uma área",
                    "tirar print de parte da tela",
                    "capturar parte da tela",
                    "capturar uma área da tela",
                    "capturar região da tela",
                    "printar uma parte da tela",
                    "print de um pedaço da tela",
                    "recortar a tela",
                    "recortar um pedaço da tela",
                    "fazer um recorte da tela",
                    "take a print",
                    "make a screenshot",
                    "grab a screenshot",
                    "screen shot",
                    "screenshot area",
                    "screenshot of an area",
                    "screenshot a window",
                    "take a screenshot of this window",
                    "capture part of the screen",
                    "screenshot part of my screen",
                    "capture a window",
                    "capturar uma janela",
                    "snip the screen",
                ],
            ),
            (
                Command::Capture(FullScreen),
                &[
                    "prtscn",
                    "prt scrn",
                    "print-screen",
                    "print da área de trabalho",
                    "screenshot of my desktop",
                    "prtscr",
                    "prt scr",
                    "prt screen",
                    "prnt screen",
                    "print da tela atual",
                    "print da tela do pc",
                    "capture the current screen",
                    "printa a tela",
                    "tirar foto do monitor",
                    "capturar imagem da tela",
                    "print da tela toda",
                    "print da tela inteira",
                    "tirar print da tela inteira",
                    "tirar print da minha tela",
                    "dar print na tela",
                    "dar print na tela toda",
                    "bater foto da tela",
                    "foto da tela toda",
                    "printar a tela inteira",
                    "capturar a tela toda",
                    "capturar toda a tela",
                    "captura da tela inteira",
                    "captura de tela completa",
                    "tirar captura da tela inteira",
                    "print do monitor",
                    "print completo da tela",
                    "tirar print completo",
                    "screenshot da tela inteira",
                    "take a full screenshot",
                    "fullscreen screenshot",
                    "full screen screenshot",
                    "screenshot the whole screen",
                    "screenshot the entire screen",
                    "screenshot my screen",
                    "screenshot full screen",
                    "take a screenshot of the screen",
                    "capture my screen",
                    "capture the whole screen",
                    "capture entire screen",
                    "take a picture of the screen",
                    "full screen capture",
                ],
            ),
            (
                Command::System(ToggleDark),
                &[
                    "tema dark",
                    "ativa o modo escuro",
                    "mude o tema",
                    "modo escuro do windows",
                    "colocar o windows no modo escuro",
                    "dark theme on",
                    "enable night mode",
                    "mudar a aparência",
                    "sair do modo escuro",
                    "ligar modo escuro",
                    "desativar modo escuro",
                    "desligar modo escuro",
                    "desligar o modo noturno",
                    "colocar no modo escuro",
                    "colocar tema escuro",
                    "usar tema claro",
                    "voltar para o modo claro",
                    "tirar do modo escuro",
                    "mudar o tema",
                    "mudar o tema do windows",
                    "trocar o tema do pc",
                    "alternar tema",
                    "deixar no modo escuro",
                    "modo escuro no windows",
                    "habilitar modo noturno",
                    "turn on dark mode",
                    "turn off dark mode",
                    "turn dark mode on",
                    "turn on night mode",
                    "switch theme",
                    "change theme",
                    "change the theme",
                    "change windows theme",
                    "switch to light mode",
                    "go dark mode",
                    "disable dark mode",
                    "use light theme",
                ],
            ),
            (
                Command::System(Lock),
                &[
                    "alternar usuário",
                    "bloqueia o pc",
                    "bloqueie a tela",
                    "trava o pc",
                    "travar a maquina",
                    "bloquear a sessão",
                    "lock the session",
                    "mudar de usuario",
                    "trocar de usuario",
                    "trocar conta",
                    "bloquear o pc",
                    "bloquear a tela",
                    "bloquear a tela do pc",
                    "bloquear minha máquina",
                    "travar o notebook",
                    "trancar o computador",
                    "lock my pc",
                    "lock the laptop",
                    "lock my screen",
                    "lock windows",
                    "switch users",
                    "change user",
                ],
            ),
            (
                Command::System(Sleep),
                &[
                    "põe o pc para dormir",
                    "colocar o pc para dormir",
                    "por o pc para dormir",
                    "fazer o pc dormir",
                    "suspender o notebook",
                    "colocar em suspensão",
                    "entrar em modo de suspensão",
                    "put the pc to sleep",
                    "put computer to sleep",
                    "sleep pc",
                    "enter sleep mode",
                ],
            ),
            (
                Command::System(Hibernate),
                &[
                    "hibernar o computador",
                    "colocar para hibernar",
                    "modo hibernação",
                    "colocar em hibernação",
                    "hibernate my laptop",
                    "put pc in hibernation",
                ],
            ),
            (
                Command::System(ScreenOff),
                &[
                    "desligar somente a tela",
                    "desligar os monitores",
                    "desliga a tela",
                    "apague a tela",
                    "desligar a tela",
                    "desligar o monitor",
                    "desligar a tela do notebook",
                    "apagar a tela",
                    "desligar só a tela",
                    "turn off the screen",
                    "turn the screen off",
                    "turn off my monitor",
                    "turn off display",
                    "switch off the monitor",
                    "monitor off",
                ],
            ),
            (
                Command::System(SignOut),
                &[
                    "fechar sessao",
                    "sair da sessao",
                    "encerrar a sessão",
                    "sair da minha conta",
                    "sair do usuário",
                    "fazer logout",
                    "deslogar da conta",
                    "deslogar do windows",
                    "sair do windows",
                    "log out of windows",
                    "sign out of my account",
                    "log off pc",
                ],
            ),
            (
                Command::System(Restart),
                &[
                    "reinicia o pc",
                    "reinicie o computador",
                    "reiniciar agora",
                    "restart the pc now",
                    "reiniciar a máquina",
                    "reiniciar o notebook",
                    "reiniciar meu pc",
                    "reinicializar o computador",
                    "dar reboot",
                    "restart my computer",
                    "restart windows",
                    "reboot the machine",
                ],
            ),
            (
                Command::System(ShutDown),
                &[
                    "desliga o pc",
                    "desligue o computador",
                    "desligar agora",
                    "shut down now",
                    "shut off pc",
                    "desligar máquina",
                    "desligar a maquina",
                    "desligar o notebook",
                    "desligar tudo",
                    "desligar o windows",
                    "encerrar o windows",
                    "shut down the computer",
                    "shut down windows",
                    "turn off my computer",
                    "turn the computer off",
                    "turn off laptop",
                    "power off the pc",
                    "switch off the computer",
                    "shutdown pc",
                ],
            ),
            (
                Command::System(EmptyBin),
                &[
                    "delete recycle bin",
                    "esvazia a lixeira",
                    "limpe a lixeira",
                    "limpar o lixo",
                    "deletar a lixeira",
                    "esvaziar a lixeira",
                    "limpar a lixeira",
                    "apagar a lixeira",
                    "esvaziar lixo",
                    "esvaziar a lixeira do windows",
                    "empty the trash",
                    "empty the recycle bin",
                    "clean the recycle bin",
                    "clear the trash",
                    "delete trash",
                ],
            ),
            (
                Command::System(OpenBin),
                &[
                    "abra a lixeira",
                    "abrir o lixo",
                    "mostrar a lixeira",
                    "abrir a lixeira",
                    "abre a lixeira",
                    "ver a lixeira",
                    "ir para a lixeira",
                    "open the trash",
                    "open the recycle bin",
                    "show the bin",
                    "go to recycle bin",
                ],
            ),
            (
                Command::Window(NextDisplay),
                &[
                    "trocar janela de monitor",
                    "mover pra tela 2",
                    "levar a janela para outro monitor",
                    "janela em outro monitor",
                    "outra tela",
                    "mover para outra tela",
                    "segunda tela",
                    "jogar para outro monitor",
                    "jogar para a outra tela",
                    "passar para o segundo monitor",
                    "passar para a próxima tela",
                    "mandar a janela para outro monitor",
                    "mover janela para a segunda tela",
                    "mover para o monitor 2",
                    "mudar de tela",
                    "enviar para o próximo monitor",
                    "move to other screen",
                    "move window to the second monitor",
                    "move to another monitor",
                    "send to the next screen",
                    "throw to other monitor",
                    "switch monitors",
                ],
            ),
            (
                Command::Window(PreviousDisplay),
                &[
                    "voltar para o monitor anterior",
                    "mover para a tela anterior",
                    "move to the previous monitor",
                    "previous screen",
                ],
            ),
            (
                Command::Window(Maximize),
                &[
                    "maximiza a janela",
                    "ampliar a janela",
                    "janela inteira",
                    "full screen mode",
                    "colocar em tela cheia",
                    "deixar em tela cheia",
                    "deixar a janela em tela cheia",
                    "tela inteira",
                    "maximizar o programa",
                    "aumentar a janela",
                    "make it full screen",
                    "make window full screen",
                    "go full screen",
                    "maximize this window",
                    "expand the window",
                ],
            ),
            (
                Command::Window(AlmostMaximize),
                &["quase a tela toda", "almost maximize window"],
            ),
            (
                Command::Window(Center),
                &[
                    "centraliza a janela",
                    "centralize a janela",
                    "centralizar a janela",
                    "colocar no centro",
                    "colocar no centro da tela",
                    "colocar no meio da tela",
                    "janela no centro",
                    "center this window",
                    "move to the center",
                    "put window in the middle",
                ],
            ),
            (
                Command::Window(Restore),
                &[
                    "sair da tela cheia",
                    "desmaximizar a janela",
                    "exit full screen",
                    "restaurar a janela",
                    "voltar ao tamanho original",
                    "voltar a janela ao tamanho normal",
                    "restore the window",
                    "restore original size",
                ],
            ),
            (
                Command::Window(LeftHalf),
                &[
                    "colocar na metade esquerda",
                    "mover para o lado esquerdo",
                    "janela na metade esquerda",
                    "metade esquerda da tela",
                    "encaixar na esquerda",
                    "snap to the left",
                    "move to left half",
                    "left half of the screen",
                ],
            ),
            (
                Command::Window(RightHalf),
                &[
                    "metade da direita",
                    "jogar para o lado direito",
                    "metade direita da tela",
                    "put on the right side",
                    "snap window right",
                ],
            ),
            (
                Command::Window(TopHalf),
                &["parte de cima da tela", "top half of the screen"],
            ),
            (
                Command::Window(BottomHalf),
                &["colocar na metade de baixo", "bottom half of screen"],
            ),
            (
                Command::Window(TopLeft),
                &[
                    "canto superior esquerdo da tela",
                    "canto esquerdo superior",
                    "move to top left corner",
                    "upper left corner",
                ],
            ),
            (
                Command::Window(BottomRight),
                &["mover para o canto inferior direito", "bottom right corner"],
            ),
            (
                Command::Window(CenterThird),
                &["terço do meio da tela", "middle third of the screen"],
            ),
            (
                Command::Window(LeftTwoThirds),
                &["dois terços da esquerda", "left two thirds of the screen"],
            ),
        ];
        let wrong: Vec<String> = table
            .iter()
            .flat_map(|(command, phrases)| phrases.iter().map(move |phrase| (*command, *phrase)))
            .filter_map(|(command, phrase)| {
                let found = search(phrase);
                let best = found.first().map(|f| (f.commands[0].0, f.best.level));
                (best != Some((command, Match::Full)))
                    .then(|| format!("{phrase}: {best:?} instead of {command:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The lists of words that may join the phrases of a command: the verbs, then the rest.
    fn optional(command: Command) -> &'static [&'static [&'static str]] {
        match command {
            Command::Text(_) => &[],
            Command::Capture(_) => capture_cmd::OPTIONAL,
            Command::System(command) => command.optional(),
            Command::Window(_) => window_cmd::OPTIONAL,
        }
    }

    #[test]
    fn verbs_and_context_words_never_change_what_a_name_finds() {
        for (group, commands) in list("", Available::all(true)) {
            for (command, _) in commands {
                let mut lists = optional(command).iter();
                let verbs = lists.next().into_iter().flat_map(|verbs| *verbs);
                let around: Vec<(String, &str)> = verbs
                    .flat_map(|verb| verb_forms(verb))
                    .map(|form| (form, ""))
                    .chain(
                        lists
                            .flat_map(|words| *words)
                            .map(|end| (String::new(), *end)),
                    )
                    .collect();
                for name in [command.title(false), command.title(true)] {
                    for (before, after) in &around {
                        let text = format!("{before} {name} {after}");
                        let query = Query::new(&text).unwrap();
                        let found = matching(group, &query, Available::all(true));
                        assert!(found[0].0 == command && found[0].1.full(), "{text}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_verb_before_a_file_name_never_makes_it_a_command() {
        // Each of these is a command after a verb of its own: "desligar computador".
        const ACTED_ON: [&str; 5] = [
            "computador",
            "notebook",
            "windows",
            "meu computador",
            "meu print",
        ];
        for (group, commands) in list("", Available::all(true)) {
            let mut verbs: Vec<&str> = commands
                .iter()
                .filter_map(|(command, _)| optional(*command).first())
                .flat_map(|verbs| verbs.iter().copied())
                .collect();
            verbs.sort_unstable();
            verbs.dedup();
            for name in FILE_NAMES.iter().filter(|name| !ACTED_ON.contains(name)) {
                for verb in &verbs {
                    let text = format!("{verb} {name}");
                    let query = Query::new(&text).unwrap();
                    let found = matching(group, &query, Available::all(true));
                    assert!(!found.iter().any(|(_, fit)| fit.full()), "{text}");
                }
            }
        }
    }

    #[test]
    fn the_title_of_every_group_finds_the_whole_group() {
        for (group, titles) in [
            (Category::Text, ["texto", "text"]),
            (Category::Capture, ["captura de tela", "screen capture"]),
            (Category::System, ["sistema", "system"]),
            (Category::Window, ["janela", "window"]),
        ] {
            for title in titles {
                let query = Query::new(title).unwrap();
                let found = matching(group, &query, Available::all(true));
                let full: Vec<Command> = found
                    .into_iter()
                    .filter(|(_, fit)| fit.full())
                    .map(|(command, _)| command)
                    .collect();
                assert_eq!(full, Available::all(true).every(group), "{title}");
                assert_eq!(list(title, Available::all(true))[0].0, group, "{title}");
            }
        }
    }

    #[test]
    fn file_names_find_nothing_or_stay_below() {
        for query in FILE_NAMES {
            assert!(search(query).is_empty(), "{query}");
        }
        for query in [
            "foto",
            "tela",
            "logo",
            "modo",
            "sist",
            "ver",
            "abrir",
            "open",
            "powre",
            "prints",
            "lixeira",
            "screen",
            "monitor",
            "tema",
            "metade",
            "conta",
            "empty",
            "janela do quarto",
        ] {
            assert!(search(query).iter().all(|f| !f.best.full()), "{query}");
        }
    }

    #[test]
    fn text_commands_are_found_in_a_normal_search() {
        use text_cmd::Command::{Clean, Format, Generate};
        for (query, command) in [
            ("criar senha", Generate),
            ("gerador de senha", Generate),
            ("tirar máscara", Clean),
            ("tirar a mascara", Clean),
            ("colocar máscara", Format),
            ("password generator", Generate),
        ] {
            let found = search(query);
            assert_eq!(found[0].commands[0], (Command::Text(command), Match::Full));
        }
    }

    #[test]
    fn only_a_fitting_verb_before_window_lists_the_group() {
        for query in [
            "janela",
            "mover janela",
            "organizar a janela",
            "move window",
        ] {
            assert_eq!(search(query)[0].commands.len(), 19, "{query}");
        }
        for query in [
            "trocar janela",
            "mudar de janela",
            "passar janela",
            "switch window",
        ] {
            assert!(search(query).iter().all(|f| !f.best.full()), "{query}");
        }
    }

    #[test]
    fn a_typing_mistake_never_comes_beside_a_better_group() {
        let groups: Vec<Category> = search("right").iter().map(|f| f.group).collect();
        assert_eq!(groups, [Category::Window]);
        let groups: Vec<Category> = search("deslgiar").iter().map(|f| f.group).collect();
        assert_eq!(groups, [Category::System]);
    }

    #[test]
    fn a_text_command_and_its_argument_list_the_command() {
        let typed = |filter| list(filter, Available::all(true));
        for (filter, command) in [
            ("gerar cpf", text_cmd::Command::Generate),
            ("gerar senha", text_cmd::Command::Generate),
            ("formatar cpf", text_cmd::Command::Format),
            ("limpar cpf", text_cmd::Command::Clean),
        ] {
            let expected = vec![(Command::Text(command), Match::Full)];
            assert_eq!(typed(filter), [(Category::Text, expected)], "{filter}");
        }
        assert_eq!(typed("limpar lixeira")[0].0, Category::System);
    }

    #[test]
    fn any_word_of_a_command_finds_it_in_the_list() {
        for (filter, group) in [
            ("senha", Category::Text),
            ("gerador de cpf", Category::Text),
            ("cpf", Category::Text),
            ("mascara", Category::Text),
            ("computador", Category::System),
            ("pc", Category::System),
            ("dormir", Category::System),
            ("tirar print", Category::Capture),
        ] {
            let groups = list(filter, Available::all(true));
            assert_eq!(groups.first().map(|(g, _)| *g), Some(group), "{filter}");
        }
    }

    #[test]
    fn a_query_that_starts_with_the_sign_asks_for_commands() {
        assert_eq!(browse_term(">"), Some(""));
        assert_eq!(browse_term("> desl "), Some("desl"));
        assert_eq!(browse_term("  >desl"), Some("desl"));
        assert_eq!(browse_term("a > b"), None);
        assert_eq!(browse_term(""), None);
    }

    #[test]
    fn only_the_destructive_commands_confirm() {
        let confirming = everything().into_iter().filter(|c| c.confirms()).count();
        assert_eq!(confirming, 4);
    }
}
