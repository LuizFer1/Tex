use tex_index::fold;

/// An action of the Ctrl+K panel. The ids are stable: `ActionLabels` in the kit indexes its
/// labels and keys by them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Reveal,
    OpenAsAdmin,
    Read,
    CopyPath,
    CopyName,
    ToggleFavorite,
    RemoveSuggestion,
    Apply,
    Run,
    Paste,
    Copy,
    Mask,
    Rename,
    Edit,
    Delete,
}

const REMOVE_FAVORITE_LABEL: i32 = 16;

#[allow(dead_code)]
const ALL: [Action; 16] = [
    Action::Open,
    Action::Reveal,
    Action::OpenAsAdmin,
    Action::Read,
    Action::CopyPath,
    Action::CopyName,
    Action::ToggleFavorite,
    Action::RemoveSuggestion,
    Action::Apply,
    Action::Run,
    Action::Paste,
    Action::Copy,
    Action::Mask,
    Action::Rename,
    Action::Edit,
    Action::Delete,
];

impl Action {
    pub fn id(self) -> i32 {
        self as i32
    }

    #[allow(dead_code)]
    pub fn from_id(id: i32) -> Option<Action> {
        usize::try_from(id)
            .ok()
            .and_then(|index| ALL.get(index).copied())
    }
}

/// What the panel needs to know about the selected row of the popup.
#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)]
pub struct RowFacts {
    pub is_app: bool,
    pub is_store: bool,
    pub is_dir: bool,
    pub readable: bool,
    pub favorite: bool,
    pub suggested: bool,
    pub window_cmd: bool,
    /// A system or a capture command, whose only action is to run.
    pub runs: bool,
}

/// The index into the kit's labels for `action`: Favorite reads "Remove from favorites" once the
/// item is a favorite.
pub fn label_id(action: Action, favorite: bool) -> i32 {
    if favorite && action == Action::ToggleFavorite {
        REMOVE_FAVORITE_LABEL
    } else {
        action.id()
    }
}

/// An action of the panel and the separator group it sits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub action: Action,
    pub group: u8,
}

fn entry(action: Action, group: u8) -> Entry {
    Entry { action, group }
}

/// The actions of a popup row, in the panel's order. A Store app has no folder to show and no
/// path to copy, so it only opens, is favorited and, when suggested, is removed.
pub fn popup_actions(row: &RowFacts, enter_reveals: bool) -> Vec<Entry> {
    if row.window_cmd {
        return vec![entry(Action::Apply, 0)];
    }
    if row.runs {
        return vec![entry(Action::Run, 0)];
    }
    let mut list = Vec::new();
    if enter_reveals && !row.is_store {
        list.push(entry(Action::Reveal, 0));
        list.push(entry(Action::Open, 0));
    } else {
        list.push(entry(Action::Open, 0));
        if !row.is_store {
            list.push(entry(Action::Reveal, 0));
        }
    }
    if row.is_app && !row.is_store {
        list.push(entry(Action::OpenAsAdmin, 0));
    }
    if row.readable {
        list.push(entry(Action::Read, 0));
    }
    if !row.is_store {
        list.push(entry(Action::CopyPath, 1));
        list.push(entry(Action::CopyName, 1));
    }
    list.push(entry(Action::ToggleFavorite, 1));
    if row.suggested {
        list.push(entry(Action::RemoveSuggestion, 1));
    }
    list
}

/// The actions of a clipboard history item, in the panel's order.
pub fn history_actions(is_text: bool, paste_default: bool) -> Vec<Entry> {
    let mut list = if paste_default {
        vec![entry(Action::Paste, 0), entry(Action::Copy, 0)]
    } else {
        vec![entry(Action::Copy, 0), entry(Action::Paste, 0)]
    };
    if is_text {
        list.push(entry(Action::Mask, 1));
    }
    list.push(entry(Action::ToggleFavorite, 1));
    list.push(entry(Action::Rename, 1));
    if is_text {
        list.push(entry(Action::Edit, 1));
    }
    list.push(entry(Action::Delete, 2));
    list
}

/// The positions in `entries` whose label has every word of `query`, compared with `fold`.
/// `labels` are the kit's, indexed by `label_id`.
pub fn filter(entries: &[Entry], labels: &[String], query: &str, favorite: bool) -> Vec<usize> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            let label = usize::try_from(label_id(entry.action, favorite))
                .ok()
                .and_then(|index| labels.get(index))
                .map(|label| fold(label))
                .unwrap_or_default();
            words.iter().all(|word| label.contains(word.as_str()))
        })
        .map(|(position, _)| position)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(list: &[Entry]) -> Vec<Action> {
        list.iter().map(|entry| entry.action).collect()
    }

    fn file() -> RowFacts {
        RowFacts::default()
    }

    fn app() -> RowFacts {
        RowFacts {
            is_app: true,
            ..file()
        }
    }

    fn labels() -> Vec<String> {
        [
            "Abrir",
            "Mostrar na pasta",
            "Abrir como administrador",
            "Ler",
            "Copiar caminho",
            "Copiar nome",
            "Favoritar",
            "Remover sugestão",
            "Aplicar",
            "Executar",
            "Colar",
            "Copiar",
            "Máscara",
            "Renomear",
            "Editar",
            "Excluir",
            "Remover dos favoritos",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn ids_are_the_enum_order_and_round_trip() {
        for (index, action) in ALL.iter().enumerate() {
            assert_eq!(action.id(), index as i32);
            assert_eq!(Action::from_id(index as i32), Some(*action));
        }
        assert_eq!(Action::from_id(-1), None);
        assert_eq!(Action::from_id(16), None);
    }

    #[test]
    fn a_file_opens_reveals_and_copies() {
        let list = popup_actions(&file(), false);
        assert_eq!(
            actions(&list),
            [
                Action::Open,
                Action::Reveal,
                Action::CopyPath,
                Action::CopyName,
                Action::ToggleFavorite
            ]
        );
        let groups: Vec<u8> = list.iter().map(|entry| entry.group).collect();
        assert_eq!(groups, [0, 0, 1, 1, 1]);
    }

    #[test]
    fn a_readable_file_can_be_read() {
        let row = RowFacts {
            readable: true,
            ..file()
        };
        let list = actions(&popup_actions(&row, false));
        assert_eq!(list[..3], [Action::Open, Action::Reveal, Action::Read]);
    }

    #[test]
    fn the_enter_action_comes_first() {
        assert_eq!(
            actions(&popup_actions(&file(), true))[..2],
            [Action::Reveal, Action::Open]
        );
        assert_eq!(
            actions(&popup_actions(&file(), false))[..2],
            [Action::Open, Action::Reveal]
        );
    }

    #[test]
    fn an_app_can_open_as_administrator() {
        let list = actions(&popup_actions(&app(), false));
        assert_eq!(
            list[..3],
            [Action::Open, Action::Reveal, Action::OpenAsAdmin]
        );
        assert!(!actions(&popup_actions(&file(), false)).contains(&Action::OpenAsAdmin));
    }

    #[test]
    fn a_store_app_only_opens_and_is_favorited() {
        let row = RowFacts {
            is_store: true,
            ..app()
        };
        for enter_reveals in [false, true] {
            assert_eq!(
                actions(&popup_actions(&row, enter_reveals)),
                [Action::Open, Action::ToggleFavorite]
            );
        }
    }

    #[test]
    fn a_suggestion_can_be_removed() {
        let row = RowFacts {
            suggested: true,
            ..app()
        };
        let list = actions(&popup_actions(&row, false));
        assert_eq!(list.last(), Some(&Action::RemoveSuggestion));
        assert!(!actions(&popup_actions(&app(), false)).contains(&Action::RemoveSuggestion));
    }

    #[test]
    fn window_and_system_commands_have_one_action() {
        let window = RowFacts {
            window_cmd: true,
            is_app: true,
            ..file()
        };
        let system = RowFacts {
            runs: true,
            ..file()
        };
        assert_eq!(actions(&popup_actions(&window, false)), [Action::Apply]);
        assert_eq!(actions(&popup_actions(&system, true)), [Action::Run]);
    }

    #[test]
    fn history_text_has_every_action() {
        let list = history_actions(true, true);
        assert_eq!(
            actions(&list),
            [
                Action::Paste,
                Action::Copy,
                Action::Mask,
                Action::ToggleFavorite,
                Action::Rename,
                Action::Edit,
                Action::Delete
            ]
        );
        let groups: Vec<u8> = list.iter().map(|entry| entry.group).collect();
        assert_eq!(groups, [0, 0, 1, 1, 1, 1, 2]);
    }

    #[test]
    fn history_follows_the_paste_default() {
        assert_eq!(
            actions(&history_actions(true, false))[..2],
            [Action::Copy, Action::Paste]
        );
    }

    #[test]
    fn a_history_image_has_no_mask_or_edit() {
        let list = actions(&history_actions(false, true));
        assert_eq!(
            list,
            [
                Action::Paste,
                Action::Copy,
                Action::ToggleFavorite,
                Action::Rename,
                Action::Delete
            ]
        );
    }

    #[test]
    fn the_filter_ignores_accents_and_case() {
        let list = popup_actions(&file(), false);
        let found = filter(&list, &labels(), "MOSTRAR pasta", false);
        assert_eq!(actions_at(&list, &found), [Action::Reveal]);
        let found = filter(&list, &labels(), "mascara", false);
        assert!(found.is_empty());
    }

    #[test]
    fn the_filter_needs_every_word() {
        let list = popup_actions(&app(), false);
        let found = filter(&list, &labels(), "abrir admin", false);
        assert_eq!(actions_at(&list, &found), [Action::OpenAsAdmin]);
        let found = filter(&list, &labels(), "copiar", false);
        assert_eq!(
            actions_at(&list, &found),
            [Action::CopyPath, Action::CopyName]
        );
    }

    #[test]
    fn an_empty_filter_keeps_everything() {
        let list = history_actions(true, true);
        assert_eq!(
            filter(&list, &labels(), "  ", true),
            (0..list.len()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_favorite_reads_remove_from_favorites() {
        assert_eq!(label_id(Action::ToggleFavorite, false), 6);
        assert_eq!(
            label_id(Action::ToggleFavorite, true),
            REMOVE_FAVORITE_LABEL
        );
        assert_eq!(label_id(Action::Open, true), 0);
        assert_eq!(label_id(Action::Delete, true), 15);
    }

    #[test]
    fn the_filter_follows_the_shown_favorite_label() {
        let list = popup_actions(&file(), false);
        let favoritar = filter(&list, &labels(), "favoritar", false);
        assert_eq!(actions_at(&list, &favoritar), [Action::ToggleFavorite]);
        assert!(filter(&list, &labels(), "favoritar", true).is_empty());
        let remover = filter(&list, &labels(), "remover favoritos", true);
        assert_eq!(actions_at(&list, &remover), [Action::ToggleFavorite]);
        assert!(filter(&list, &labels(), "remover favoritos", false).is_empty());
    }

    #[test]
    fn a_missing_label_matches_nothing() {
        let list = popup_actions(&file(), false);
        assert!(filter(&list, &[], "abrir", false).is_empty());
    }

    fn actions_at(list: &[Entry], positions: &[usize]) -> Vec<Action> {
        positions.iter().map(|&at| list[at].action).collect()
    }
}
