use tex_ipc::{Hit, VolumeState, VolumeStatus};
use tex_platform::{LocalTime, StoreApp};

use crate::history::days_since_epoch;

use crate::catalog::{self, Available, Command, Found};
use crate::cmd_match::{Match, Query};
use crate::favorites::Favorite;
use crate::store::display_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Apps,
    Folders,
    Files,
    Favorites,
    Suggestions,
    Window,
    System,
    Text,
    Capture,
    /// The commands of any group that did not match in full.
    Commands,
}

impl Category {
    pub fn index(self) -> i32 {
        match self {
            Category::Apps => 0,
            Category::Folders => 1,
            Category::Files => 2,
            Category::Favorites => 3,
            Category::Suggestions => 4,
            Category::Window => 5,
            Category::System => 6,
            Category::Text => 7,
            Category::Capture => 8,
            Category::Commands => 9,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Header(Category),
    Item {
        name: String,
        folder: String,
        path: String,
        is_dir: bool,
        is_app: bool,
    },
    /// A command: its title in the interface language, the name in the other one and whether a new
    /// list may select it.
    Command {
        command: Command,
        name: String,
        hint: String,
        pick: Pick,
    },
}

/// When a new list selects a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Before the results.
    First,
    /// Only when there is no result.
    Alone,
    /// Never: it runs at the first Enter and only a typing mistake found it.
    Never,
}

impl Pick {
    fn of(command: Command, level: Match) -> Pick {
        let harmless = command.confirms() || matches!(command, Command::Text(_));
        match level {
            Match::Full => Pick::First,
            Match::Typo if !harmless => Pick::Never,
            _ => Pick::Alone,
        }
    }
}

impl Row {
    pub fn is_item(&self) -> bool {
        !matches!(self, Row::Header(_))
    }
}

/// Whether the window commands may show: the setting is on, the All tab is open, a window was in
/// front when the popup opened and the query is not a mask or generator command.
pub fn window_available(
    enabled: bool,
    all_tab: bool,
    has_target: bool,
    command_mode: bool,
) -> bool {
    enabled && all_tab && has_target && !command_mode
}

/// Whether the system or the capture commands may show: their setting is on, the All tab is open
/// and the query is not a mask or generator command.
pub fn group_available(enabled: bool, all_tab: bool, command_mode: bool) -> bool {
    enabled && all_tab && !command_mode
}

/// How many commands that did not match in full show beside other results, all groups together.
const PARTIAL_ROWS: usize = 3;

/// Adds the commands that fit `query` to `rows`, when `available` lets them; their rows are not
/// counted in the search limit. A group with a full match goes on top under its own header. The
/// other commands share one header: after the favorites and apps and before folders and files, or
/// at the end when only a typing mistake found them. [`initial_selection`] says which row is
/// selected.
pub fn with_commands(rows: Vec<Row>, query: &str, english: bool, available: Available) -> Vec<Row> {
    let Some(query) = Query::new(query) else {
        return rows;
    };
    let mut groups = catalog::find(&catalog::GROUPS, &query, available);
    let chosen = match groups.as_slice() {
        [found] => match found.commands[..] {
            [(command, Match::Start)] => !has_chosen(&rows) && command.begins_safely(&query),
            _ => false,
        },
        _ => false,
    };
    if !rows.is_empty() {
        cap_partial(&mut groups);
    }
    let (full, partial): (Vec<Found>, Vec<Found>) =
        groups.into_iter().partition(|found| found.best.full());
    let mistakes = partial.iter().all(|f| f.best.level == Match::Typo);
    let commands: Vec<_> = partial.into_iter().flat_map(|f| f.commands).collect();
    let mut partial = if commands.is_empty() {
        Vec::new()
    } else {
        group_rows(Category::Commands, commands, english)
    };
    if chosen && let Some(Row::Command { pick, .. }) = partial.last_mut() {
        *pick = Pick::First;
    }
    let after_apps = rows
        .iter()
        .position(|row| matches!(row, Row::Header(Category::Folders | Category::Files)))
        .filter(|_| !mistakes)
        .unwrap_or(rows.len());
    let mut out: Vec<Row> = full
        .into_iter()
        .flat_map(|found| group_rows(found.group, found.commands, english))
        .collect();
    out.extend_from_slice(&rows[..after_apps]);
    out.extend(partial);
    out.extend_from_slice(&rows[after_apps..]);
    out
}

/// Leaves [`PARTIAL_ROWS`] commands that did not match in full, one from each group in turn so the
/// first group does not take every place.
fn cap_partial(groups: &mut Vec<Found>) {
    let full = |found: &Found| found.commands.iter().filter(|c| c.1 == Match::Full).count();
    let mut kept: Vec<usize> = groups.iter().map(full).collect();
    let mut places = PARTIAL_ROWS;
    for round in 1..=PARTIAL_ROWS {
        for (found, kept) in groups.iter().zip(&mut kept) {
            if places > 0 && full(found) + round <= found.commands.len() {
                *kept += 1;
                places -= 1;
            }
        }
    }
    for (found, kept) in groups.iter_mut().zip(kept) {
        found.commands.truncate(kept);
    }
    groups.retain(|found| !found.commands.is_empty());
}

/// Whether there is an app or a favorite, which are what the user opens most.
fn has_chosen(rows: &[Row]) -> bool {
    rows.iter()
        .any(|row| matches!(row, Row::Header(Category::Apps | Category::Favorites)))
}

/// The row selected when a new list shows: a command at the top that goes before the results,
/// else the first result that is not a command, else the first command that may be selected. A
/// command goes before the results when it matched in full, or when it is the only one, no app or
/// favorite is there, and [`Command::begins_safely`] holds.
pub fn initial_selection(rows: &[Row]) -> Option<usize> {
    let first = rows.iter().position(Row::is_item)?;
    let pick = match &rows[first] {
        Row::Command { pick, .. } => *pick,
        _ => Pick::First,
    };
    if pick == Pick::First {
        return Some(first);
    }
    rows.iter()
        .position(|row| matches!(row, Row::Item { .. }))
        .or_else(|| (pick == Pick::Alone).then_some(first))
}

/// The rows of the `>` list: only the available commands, by group, that fit `term`.
pub fn browse_rows(term: &str, english: bool, available: Available) -> Vec<Row> {
    catalog::list(term, available)
        .into_iter()
        .flat_map(|(group, commands)| group_rows(group, commands, english))
        .collect()
}

fn group_rows(group: Category, commands: Vec<(Command, Match)>, english: bool) -> Vec<Row> {
    std::iter::once(Row::Header(group))
        .chain(commands.into_iter().map(|(command, level)| Row::Command {
            command,
            name: command.title(english),
            hint: command.hint(english).to_owned(),
            pick: Pick::of(command, level),
        }))
        .collect()
}

/// Groups hits under apps, folders and files, keeping the service's order inside each group.
/// Apps always come first; of the other two, the group holding the better hit comes first.
pub fn build_rows(hits: &[Hit], store: &[StoreApp]) -> Vec<Row> {
    let (apps, others): (Vec<&Hit>, Vec<&Hit>) = hits.iter().partition(|hit| hit.is_app);
    let (folders, files): (Vec<&Hit>, Vec<&Hit>) =
        others.iter().copied().partition(|hit| hit.is_dir);
    let mut groups = [(Category::Folders, folders), (Category::Files, files)];
    if !others.first().is_some_and(|hit| hit.is_dir) {
        groups.swap(0, 1);
    }
    let mut rows = Vec::new();
    for (category, group) in std::iter::once((Category::Apps, apps)).chain(groups) {
        if group.is_empty() {
            continue;
        }
        rows.push(Row::Header(category));
        rows.extend(group.into_iter().map(|hit| item(hit, store)));
    }
    rows
}

/// Puts the matched favorites in their own group on top and drops their paths from the other groups
/// (a group left empty loses its header).
pub fn with_favorites(rows: Vec<Row>, favorites: &[&Favorite], store: &[StoreApp]) -> Vec<Row> {
    if favorites.is_empty() {
        return rows;
    }
    let taken = |path: &str| {
        favorites
            .iter()
            .any(|favorite| favorite.path.eq_ignore_ascii_case(path))
    };
    let mut out = vec![Row::Header(Category::Favorites)];
    out.extend(
        favorites
            .iter()
            .map(|favorite| favorite_row(favorite, store)),
    );
    let mut pending: Option<Row> = None;
    for row in rows {
        match row {
            Row::Header(_) => pending = Some(row),
            Row::Item { ref path, .. } if taken(path) => {}
            item => {
                out.extend(pending.take());
                out.push(item);
            }
        }
    }
    out
}

/// The popup with no query: the favorites, then the suggested apps.
pub fn home_rows(favorites: &[&Favorite], suggestions: &[&str], store: &[StoreApp]) -> Vec<Row> {
    let mut rows = Vec::new();
    if !favorites.is_empty() {
        rows.push(Row::Header(Category::Favorites));
        rows.extend(
            favorites
                .iter()
                .map(|favorite| favorite_row(favorite, store)),
        );
    }
    if !suggestions.is_empty() {
        rows.push(Row::Header(Category::Suggestions));
        rows.extend(suggestions.iter().map(|path| {
            item(
                &Hit {
                    path: (*path).to_owned(),
                    is_dir: false,
                    is_app: true,
                },
                store,
            )
        }));
    }
    rows
}

/// For each row, whether it is a suggested app (an item under the Suggestions header).
pub fn suggested_flags(rows: &[Row]) -> Vec<bool> {
    let mut inside = false;
    rows.iter()
        .map(|row| match row {
            Row::Header(category) => {
                inside = *category == Category::Suggestions;
                false
            }
            Row::Item { .. } => inside,
            Row::Command { .. } => false,
        })
        .collect()
}

fn favorite_row(favorite: &Favorite, store: &[StoreApp]) -> Row {
    let hit = Hit {
        path: favorite.path.clone(),
        is_dir: favorite.is_dir,
        is_app: favorite.is_app,
    };
    match item(&hit, store) {
        Row::Item {
            folder,
            path,
            is_dir,
            is_app,
            ..
        } => Row::Item {
            name: favorite.name.clone(),
            folder: if crate::store::is_store_path(&path) {
                "Microsoft Store".to_owned()
            } else {
                folder
            },
            path,
            is_dir,
            is_app,
        },
        header => header,
    }
}

fn item(hit: &Hit, store: &[StoreApp]) -> Row {
    if let Some(name) = display_name(store, &hit.path) {
        return Row::Item {
            name: name.to_owned(),
            folder: "Microsoft Store".to_owned(),
            path: hit.path.clone(),
            is_dir: false,
            is_app: true,
        };
    }
    let (folder, name) = match hit.path.rsplit_once('\\') {
        Some((folder, name)) if folder.ends_with(':') => (format!("{folder}\\"), name),
        Some((folder, name)) => (folder.to_owned(), name),
        None => (String::new(), hit.path.as_str()),
    };
    let name = if hit.is_app {
        strip_app_extension(name)
    } else {
        name
    };
    Row::Item {
        name: name.to_owned(),
        folder,
        path: hit.path.clone(),
        is_dir: hit.is_dir,
        is_app: hit.is_app,
    }
}

pub fn strip_app_extension(name: &str) -> &str {
    [".lnk", ".url"]
        .iter()
        .find_map(|extension| {
            let cut = name
                .len()
                .checked_sub(extension.len())
                .filter(|&cut| cut > 0)?;
            name.get(cut..)?
                .eq_ignore_ascii_case(extension)
                .then(|| &name[..cut])
        })
        .unwrap_or(name)
}

/// Whether the row shows the file's own icon: apps, and the .exe files listed as files.
pub fn wants_icon(path: &str, is_dir: bool, is_app: bool) -> bool {
    let executable = path
        .get(path.len().saturating_sub(4)..)
        .is_some_and(|end| end.eq_ignore_ascii_case(".exe"));
    !is_dir && (is_app || executable)
}

/// Moves the selection by `step` (+1 or -1) to the next item row, skipping headers. Without a
/// selection it starts from the end it moves away from; at either end it stays where it was.
pub fn step_selection(is_item: &[bool], current: Option<usize>, step: isize) -> Option<usize> {
    let mut index = match current {
        Some(current) => current as isize + step,
        None if step > 0 => 0,
        None => is_item.len() as isize - 1,
    };
    while index >= 0 && (index as usize) < is_item.len() {
        if is_item[index as usize] {
            return Some(index as usize);
        }
        index += step;
    }
    current
}

/// The item row closest to `index` (clamped to the last row), looking down first, then up.
pub fn nearest_item(is_item: &[bool], index: usize) -> Option<usize> {
    let index = index.min(is_item.len().checked_sub(1)?);
    (index..is_item.len())
        .find(|&i| is_item[i])
        .or_else(|| (0..index).rev().find(|&i| is_item[i]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Answer,
    Row(usize),
}

/// Like [`step_selection`], with the calculator's card as an optional item before the rows:
/// going up from the first row selects the card, going down from the card the first row.
pub fn step_with_answer(
    has_answer: bool,
    is_item: &[bool],
    current: Option<Selection>,
    step: isize,
) -> Option<Selection> {
    let card = has_answer.then_some(Selection::Answer);
    match current {
        Some(Selection::Answer) if step > 0 => step_selection(is_item, None, 1)
            .map(Selection::Row)
            .or(current),
        Some(Selection::Answer) => current,
        Some(Selection::Row(row)) => {
            let next = step_selection(is_item, Some(row), step);
            if step < 0 && next == Some(row) && has_answer {
                card
            } else {
                next.map(Selection::Row)
            }
        }
        None if step > 0 && has_answer => card,
        None => step_selection(is_item, None, step)
            .map(Selection::Row)
            .or(card),
    }
}

/// Volumes that are not ready, without words so the UI can translate the sentence:
/// ("C: 45%, D: 3%", "E: F:"). Both empty when every volume is ready.
pub fn status_parts(volumes: &[VolumeStatus]) -> (String, String) {
    let indexing: Vec<String> = volumes
        .iter()
        .filter_map(|volume| match volume.state {
            VolumeState::Indexing { percent } => Some(format!("{}: {percent}%", volume.letter)),
            _ => None,
        })
        .collect();
    let failed: Vec<String> = volumes
        .iter()
        .filter(|volume| matches!(volume.state, VolumeState::Failed { .. }))
        .map(|volume| format!("{}:", volume.letter))
        .collect();
    (indexing.join(", "), failed.join(" "))
}

/// "1234567" with a thousands separator: "1.234.567".
pub fn group_digits(value: u64, separator: char) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(separator);
        }
        grouped.push(digit);
    }
    grouped
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIcon {
    File,
    Doc,
    Sheet,
    Pdf,
    Text,
    Image,
    Archive,
    Code,
}

impl FileIcon {
    pub fn index(self) -> i32 {
        self as i32
    }
}

/// Picks the icon kind from the file extension.
pub fn file_icon(name: &str) -> FileIcon {
    let extension = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension.to_ascii_lowercase(),
        _ => return FileIcon::File,
    };
    match extension.as_str() {
        "doc" | "docx" | "odt" | "rtf" => FileIcon::Doc,
        "xls" | "xlsx" | "xlsm" | "csv" | "ods" => FileIcon::Sheet,
        "pdf" => FileIcon::Pdf,
        "txt" | "md" | "log" | "ini" | "cfg" => FileIcon::Text,
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" => FileIcon::Image,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" => FileIcon::Archive,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cs" | "java"
        | "go" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "sh" | "ps1"
        | "bat" | "slint" => FileIcon::Code,
        _ => FileIcon::File,
    }
}

/// The drive and the last two folders (`C:\…\Financeiro\2026`), or the path as is when it has
/// three parts or fewer.
pub fn short_path(folder: &str) -> String {
    let parts: Vec<&str> = folder.split('\\').filter(|part| !part.is_empty()).collect();
    if parts.len() <= 3 {
        return folder.to_string();
    }
    format!("{}\\…\\{}", parts[0], parts[parts.len() - 2..].join("\\"))
}

/// How long ago a file changed, as `(kind, value)` for Slint to write: 0 unknown, 1 now,
/// 2 minutes, 3 hours, 4 yesterday, 5 days, 6 same year (`month * 100 + day`), 7 older
/// (`year * 100 + month`). A time in the future counts as now.
pub fn age(now_ms: i64, modified_ms: i64, local: fn(i64) -> LocalTime) -> (i32, i32) {
    let elapsed = now_ms.saturating_sub(modified_ms);
    if elapsed < 60_000 {
        return (1, 0);
    }
    if elapsed < 3_600_000 {
        return (2, (elapsed / 60_000) as i32);
    }
    if elapsed < 86_400_000 {
        return (3, (elapsed / 3_600_000) as i32);
    }
    let now = local(now_ms);
    let then = local(modified_ms);
    let gap = days_since_epoch(now) - days_since_epoch(then);
    match gap {
        ..=1 => (4, 0),
        2..=6 => (5, gap as i32),
        _ if now.year == then.year => (6, i32::from(then.month) * 100 + i32::from(then.day)),
        _ => (7, i32::from(then.year) * 100 + i32::from(then.month)),
    }
}

/// For each row, the number of items in its group when it is a header, 0 otherwise.
pub fn header_counts(rows: &[Row]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .map(|(index, row)| match row {
            Row::Header(_) => rows[index + 1..]
                .iter()
                .take_while(|row| row.is_item())
                .count(),
            Row::Item { .. } | Row::Command { .. } => 0,
        })
        .collect()
}

/// How many results each category has for the query: the tab numbers and, minus the favorites
/// that show in their own group, the totals the group headers compare their rows with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub apps: u32,
    pub folders: u32,
    pub files: u32,
}

impl Totals {
    /// The service's counts plus the Store apps `store::extra_apps` found.
    pub fn new(counts: tex_ipc::Counts, store_apps: u32) -> Self {
        Self {
            apps: counts.apps + store_apps,
            folders: counts.folders,
            files: counts.files,
        }
    }

    pub fn without_favorites(mut self, favorites: &[&Favorite]) -> Self {
        for favorite in favorites {
            let total = if favorite.is_app {
                &mut self.apps
            } else if favorite.is_dir {
                &mut self.folders
            } else {
                &mut self.files
            };
            *total = total.saturating_sub(1);
        }
        self
    }
}

/// For each row, the category total when it is the header of apps, folders or files and the total
/// is more than the rows of its group, 0 otherwise.
pub fn header_totals(rows: &[Row], totals: Totals) -> Vec<usize> {
    let shown = header_counts(rows);
    rows.iter()
        .zip(shown)
        .map(|(row, shown)| {
            let total = match row {
                Row::Header(Category::Apps) => totals.apps,
                Row::Header(Category::Folders) => totals.folders,
                Row::Header(Category::Files) => totals.files,
                _ => return 0,
            } as usize;
            if total > shown { total } else { 0 }
        })
        .collect()
}

/// Ready volumes as "C: D:" and their entries added up.
pub fn ready_summary(volumes: &[VolumeStatus]) -> (String, u64) {
    let ready: Vec<(char, u32)> = volumes
        .iter()
        .filter_map(|volume| match volume.state {
            VolumeState::Ready { entries } => Some((volume.letter, entries)),
            _ => None,
        })
        .collect();
    let letters: Vec<String> = ready
        .iter()
        .map(|(letter, _)| format!("{letter}:"))
        .collect();
    (
        letters.join(" "),
        ready.iter().map(|(_, entries)| u64::from(*entries)).sum(),
    )
}

/// Whether Shift+Enter opens the row in the reader: a file of a kind the reader knows (including
/// the types of the extensions' viewers, `viewer_exts`), or one without extension.
pub fn readable(name: &str, is_dir: bool, is_app: bool, viewer_exts: &[String]) -> bool {
    !is_dir
        && !is_app
        && tex_reader::Kind::from_path(std::path::Path::new(name), viewer_exts).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tex_ipc::VolumeState;

    /// Fails to compile when a category is added, so the icon test below is extended with it.
    fn every_category(category: Category) -> [Category; 10] {
        match category {
            Category::Apps
            | Category::Folders
            | Category::Files
            | Category::Favorites
            | Category::Suggestions
            | Category::Window
            | Category::System
            | Category::Text
            | Category::Capture
            | Category::Commands => [
                Category::Apps,
                Category::Folders,
                Category::Files,
                Category::Favorites,
                Category::Suggestions,
                Category::Window,
                Category::System,
                Category::Text,
                Category::Capture,
                Category::Commands,
            ],
        }
    }

    #[test]
    fn every_category_has_an_icon() {
        let icons = include_str!("../ui/kit/icon.slint");
        let start = icons
            .find("function category(")
            .expect("Icons.category exists");
        let body = &icons[start..];
        let body = &body[..body.find("/// Same order").unwrap_or(body.len())];
        let categories = every_category(Category::Apps);
        for category in categories {
            let last = category == Category::Commands;
            let found = if last {
                body.contains("return self.terminal;")
            } else {
                body.contains(&format!("if kind == {} {{", category.index()))
            };
            assert!(found, "{category:?} has no icon");
        }
        let mut indexes: Vec<i32> = categories.iter().map(|c| c.index()).collect();
        indexes.sort_unstable();
        indexes.dedup();
        assert_eq!(indexes.len(), categories.len());
    }

    #[test]
    fn answer_card_comes_before_the_rows() {
        let rows = [false, true, true];
        assert_eq!(
            step_with_answer(true, &rows, None, 1),
            Some(Selection::Answer)
        );
        assert_eq!(
            step_with_answer(true, &rows, Some(Selection::Answer), 1),
            Some(Selection::Row(1))
        );
        assert_eq!(
            step_with_answer(true, &rows, Some(Selection::Row(1)), -1),
            Some(Selection::Answer)
        );
        assert_eq!(
            step_with_answer(true, &rows, Some(Selection::Answer), -1),
            Some(Selection::Answer)
        );
        assert_eq!(
            step_with_answer(true, &rows, Some(Selection::Row(2)), -1),
            Some(Selection::Row(1))
        );
        assert_eq!(
            step_with_answer(true, &[], Some(Selection::Answer), 1),
            Some(Selection::Answer)
        );
        assert_eq!(
            step_with_answer(true, &[], None, -1),
            Some(Selection::Answer)
        );
        assert_eq!(
            step_with_answer(false, &rows, Some(Selection::Row(1)), -1),
            Some(Selection::Row(1))
        );
        assert_eq!(
            step_with_answer(false, &rows, None, 1),
            Some(Selection::Row(1))
        );
        assert_eq!(step_with_answer(false, &[], None, 1), None);
    }

    #[test]
    fn readable_rows_are_files_the_reader_knows() {
        assert!(readable("notas.md", false, false, &[]));
        assert!(readable("APP.LOG", false, false, &[]));
        assert!(readable("README", false, false, &[]));
        assert!(!readable("setup.exe", false, false, &[]));
        assert!(!readable("docs.md", true, false, &[]));
        assert!(!readable("Word.lnk", false, true, &[]));
    }

    #[test]
    fn viewer_types_are_readable() {
        let exts = ["srt".to_string()];
        assert!(!readable("filme.srt", false, false, &[]));
        assert!(readable("filme.SRT", false, false, &exts));
        assert!(!readable("filme.srt", true, false, &exts));
    }

    fn hit(path: &str, is_dir: bool) -> Hit {
        Hit {
            path: path.into(),
            is_dir,
            is_app: false,
        }
    }

    fn item(name: &str, folder: &str, path: &str, is_dir: bool) -> Row {
        Row::Item {
            name: name.into(),
            folder: folder.into(),
            path: path.into(),
            is_dir,
            is_app: false,
        }
    }

    #[test]
    fn apps_come_first_without_their_extension() {
        let app = |path: &str| Hit {
            path: path.into(),
            is_dir: false,
            is_app: true,
        };
        let rows = build_rows(
            &[
                hit(r"C:\Projetos\code", true),
                app(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk"),
                hit(r"C:\notes.code", false),
                app(r"C:\Users\ana\Start Menu\Programs\Code Docs.url"),
            ],
            &[],
        );
        assert_eq!(
            rows,
            [
                Row::Header(Category::Apps),
                Row::Item {
                    name: "Visual Studio Code".into(),
                    folder: r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs".into(),
                    path: r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk".into(),
                    is_dir: false,
                    is_app: true,
                },
                Row::Item {
                    name: "Code Docs".into(),
                    folder: r"C:\Users\ana\Start Menu\Programs".into(),
                    path: r"C:\Users\ana\Start Menu\Programs\Code Docs.url".into(),
                    is_dir: false,
                    is_app: true,
                },
                Row::Header(Category::Folders),
                item("code", r"C:\Projetos", r"C:\Projetos\code", true),
                Row::Header(Category::Files),
                item("notes.code", r"C:\", r"C:\notes.code", false),
            ]
        );
    }

    #[test]
    fn executables_listed_as_files_keep_their_extension() {
        let rows = build_rows(&[hit(r"C:\Steam\bin\edgewallpaper64.exe", false)], &[]);
        assert_eq!(
            rows,
            [
                Row::Header(Category::Files),
                item(
                    "edgewallpaper64.exe",
                    r"C:\Steam\bin",
                    r"C:\Steam\bin\edgewallpaper64.exe",
                    false
                ),
            ]
        );
    }

    #[test]
    fn apps_and_executables_show_their_own_icon() {
        assert!(wants_icon(r"C:\Menu\Word.lnk", false, true));
        assert!(wants_icon(r"C:\Steam\jogo.exe", false, false));
        assert!(wants_icon(r"C:\Steam\JOGO.EXE", false, false));
        assert!(!wants_icon(r"C:\Docs\nota.txt", false, false));
        assert!(!wants_icon(r"C:\Docs\pasta.exe", true, false));
        assert!(!wants_icon("exe", false, false));
        assert!(!wants_icon("é.ex", false, false));
    }

    #[test]
    fn files_come_first_when_the_best_hit_is_a_file() {
        let rows = build_rows(
            &[
                hit(r"C:\Docs\notes.txt", false),
                hit(r"C:\notes", true),
                hit(r"D:\notes.md", false),
            ],
            &[],
        );
        assert_eq!(
            rows,
            [
                Row::Header(Category::Files),
                item("notes.txt", r"C:\Docs", r"C:\Docs\notes.txt", false),
                item("notes.md", r"D:\", r"D:\notes.md", false),
                Row::Header(Category::Folders),
                item("notes", r"C:\", r"C:\notes", true),
            ]
        );
    }

    #[test]
    fn folders_come_first_when_the_best_hit_is_a_folder() {
        let rows = build_rows(&[hit(r"C:\notes", true), hit(r"C:\notes.txt", false)], &[]);
        assert_eq!(rows[0], Row::Header(Category::Folders));
        assert_eq!(rows[2], Row::Header(Category::Files));
    }

    #[test]
    fn no_hits_no_rows() {
        assert!(build_rows(&[], &[]).is_empty());
    }

    #[test]
    fn store_apps_show_their_display_name_and_the_store_as_folder() {
        let store = [StoreApp {
            name: "Windows Terminal".into(),
            path: r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(),
        }];
        let rows = build_rows(
            &[Hit {
                path: store[0].path.clone(),
                is_dir: false,
                is_app: true,
            }],
            &store,
        );
        assert_eq!(
            rows[1],
            Row::Item {
                name: "Windows Terminal".into(),
                folder: "Microsoft Store".into(),
                path: store[0].path.clone(),
                is_dir: false,
                is_app: true,
            }
        );
    }

    #[test]
    fn selection_skips_headers_and_stops_at_the_ends() {
        let is_item = [false, true, true, false, true];
        assert_eq!(step_selection(&is_item, None, 1), Some(1));
        assert_eq!(step_selection(&is_item, None, -1), Some(4));
        assert_eq!(step_selection(&is_item, Some(2), 1), Some(4));
        assert_eq!(step_selection(&is_item, Some(4), -1), Some(2));
        assert_eq!(step_selection(&is_item, Some(4), 1), Some(4));
        assert_eq!(step_selection(&is_item, Some(1), -1), Some(1));
        assert_eq!(step_selection(&[], None, 1), None);
    }

    #[test]
    fn status_parts_list_indexing_and_failed_volumes() {
        let volume = |letter, state| VolumeStatus { letter, state };
        assert_eq!(
            status_parts(&[volume('C', VolumeState::Ready { entries: 1 })]),
            (String::new(), String::new())
        );
        assert_eq!(
            status_parts(&[
                volume('C', VolumeState::Indexing { percent: 45 }),
                volume('D', VolumeState::Indexing { percent: 3 }),
                volume(
                    'E',
                    VolumeState::Failed {
                        reason: "gone".into()
                    }
                ),
                volume(
                    'F',
                    VolumeState::Failed {
                        reason: "gone".into()
                    }
                ),
            ]),
            ("C: 45%, D: 3%".into(), "E: F:".into())
        );
    }

    #[test]
    fn group_digits_inserts_separators() {
        assert_eq!(group_digits(0, '.'), "0");
        assert_eq!(group_digits(999, '.'), "999");
        assert_eq!(group_digits(1000, '.'), "1.000");
        assert_eq!(group_digits(1_234_567, ','), "1,234,567");
    }

    #[test]
    fn short_path_keeps_the_drive_and_the_last_two_folders() {
        assert_eq!(
            short_path(r"C:\Users\ana\Documents\Work\2026"),
            r"C:\…\Work\2026"
        );
        assert_eq!(
            short_path(r"C:\Users\ana\Financeiro\2026\"),
            r"C:\…\Financeiro\2026"
        );
        assert_eq!(
            short_path(r"C:\Program Files\Steam"),
            r"C:\Program Files\Steam"
        );
        assert_eq!(short_path(r"C:\a\b\c"), r"C:\…\b\c");
        assert_eq!(short_path(r"D:\"), r"D:\");
        assert_eq!(short_path(r"C:\a\b\"), r"C:\a\b\");
    }

    fn utc(ms: i64) -> LocalTime {
        let days = ms.div_euclid(86_400_000);
        let rest = ms.rem_euclid(86_400_000);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted + 2) / 5 + 1;
        let month = if shifted < 10 {
            shifted + 3
        } else {
            shifted - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        LocalTime {
            year: year as u16,
            month: month as u8,
            day: day as u8,
            hour: (rest / 3_600_000) as u8,
            minute: (rest / 60_000 % 60) as u8,
        }
    }

    fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> i64 {
        let time = LocalTime {
            year,
            month,
            day,
            hour,
            minute,
        };
        days_since_epoch(time) * 86_400_000
            + i64::from(hour) * 3_600_000
            + i64::from(minute) * 60_000
    }

    #[test]
    fn utc_helper_round_trips() {
        let ms = at(2026, 12, 19, 13, 45);
        assert_eq!(
            utc(ms),
            LocalTime {
                year: 2026,
                month: 12,
                day: 19,
                hour: 13,
                minute: 45
            }
        );
    }

    #[test]
    fn age_counts_minutes_hours_and_days() {
        let now = at(2026, 12, 19, 15, 0);
        assert_eq!(age(now, now, utc), (1, 0));
        assert_eq!(age(now, now - 59_000, utc), (1, 0));
        assert_eq!(age(now, now - 60_000, utc), (2, 1));
        assert_eq!(age(now, now - 59 * 60_000, utc), (2, 59));
        assert_eq!(age(now, at(2026, 12, 19, 13, 0), utc), (3, 2));
        assert_eq!(age(now, at(2026, 12, 18, 15, 1), utc), (3, 23));
        assert_eq!(age(now, at(2026, 12, 18, 15, 0), utc), (4, 0));
        assert_eq!(age(now, at(2026, 12, 18, 2, 0), utc), (4, 0));
        assert_eq!(age(now, at(2026, 12, 16, 20, 0), utc), (5, 3));
        assert_eq!(age(now, at(2026, 12, 13, 8, 0), utc), (5, 6));
    }

    #[test]
    fn age_names_the_date_after_a_week() {
        let now = at(2026, 12, 19, 15, 0);
        assert_eq!(age(now, at(2026, 12, 12, 8, 0), utc), (6, 1212));
        assert_eq!(age(now, at(2026, 6, 12, 8, 0), utc), (6, 612));
        assert_eq!(age(now, at(2026, 1, 1, 0, 0), utc), (6, 101));
        assert_eq!(age(now, at(2025, 12, 25, 8, 0), utc), (7, 202_512));
        assert_eq!(age(now, at(2020, 3, 1, 8, 0), utc), (7, 202_003));
    }

    #[test]
    fn age_crosses_the_new_year() {
        let now = at(2027, 1, 2, 10, 0);
        assert_eq!(age(now, at(2026, 12, 31, 8, 0), utc), (5, 2));
        assert_eq!(age(now, at(2026, 12, 27, 9, 0), utc), (5, 6));
        assert_eq!(age(now, at(2026, 12, 26, 9, 0), utc), (7, 202_612));
        let now = at(2027, 1, 1, 0, 30);
        assert_eq!(age(now, at(2026, 12, 31, 23, 50), utc), (2, 40));
        assert_eq!(age(now, at(2026, 12, 31, 0, 10), utc), (4, 0));
    }

    #[test]
    fn age_treats_the_future_as_now() {
        let now = at(2026, 12, 19, 15, 0);
        assert_eq!(age(now, now + 5_000, utc), (1, 0));
        assert_eq!(age(now, at(2027, 5, 1, 0, 0), utc), (1, 0));
    }

    #[test]
    fn file_icon_by_extension() {
        assert_eq!(file_icon("Relatório.DOCX"), FileIcon::Doc);
        assert_eq!(file_icon("dados.csv"), FileIcon::Sheet);
        assert_eq!(file_icon("nota.pdf"), FileIcon::Pdf);
        assert_eq!(file_icon("leia.md"), FileIcon::Text);
        assert_eq!(file_icon("foto.JPEG"), FileIcon::Image);
        assert_eq!(file_icon("backup.7z"), FileIcon::Archive);
        assert_eq!(file_icon("main.rs"), FileIcon::Code);
        assert_eq!(file_icon("Makefile"), FileIcon::File);
        assert_eq!(file_icon(".gitignore"), FileIcon::File);
    }

    fn favorite(path: &str, name: &str, is_dir: bool, is_app: bool) -> Favorite {
        Favorite {
            path: path.to_owned(),
            name: name.to_owned(),
            is_dir,
            is_app,
        }
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Header(category) => format!("#{}", category.index()),
                Row::Item { name, .. } | Row::Command { name, .. } => name.clone(),
            })
            .collect()
    }

    #[test]
    fn favorites_go_on_top_without_duplicates() {
        let hits = [
            Hit {
                path: r"C:\Menu\Handbrake.lnk".to_owned(),
                is_dir: false,
                is_app: true,
            },
            Hit {
                path: r"D:\h.txt".to_owned(),
                is_dir: false,
                is_app: false,
            },
        ];
        let favorite = favorite(r"c:\menu\handbrake.LNK", "Handbrake", false, true);
        let rows = with_favorites(build_rows(&hits, &[]), &[&favorite], &[]);
        assert_eq!(names(&rows), ["#3", "Handbrake", "#2", "h.txt"]);
        assert_eq!(header_counts(&rows), [1, 0, 1, 0]);
    }

    #[test]
    fn favorites_group_keeps_other_rows_without_favorites() {
        let hits = [Hit {
            path: r"D:\h.txt".to_owned(),
            is_dir: false,
            is_app: false,
        }];
        let rows = build_rows(&hits, &[]);
        assert_eq!(with_favorites(rows.clone(), &[], &[]), rows);
    }

    #[test]
    fn home_rows_lists_favorites_then_suggestions() {
        let app = favorite(r"C:\Menu\Tool.lnk", "Tool", false, true);
        let folder = favorite(r"C:\Docs", "Docs", true, false);
        let rows = home_rows(&[&app, &folder], &[r"C:\Menu\Other.lnk"], &[]);
        assert_eq!(names(&rows), ["#3", "Tool", "Docs", "#4", "Other"]);
        assert_eq!(
            home_rows(&[&app], &[], &[]).len(),
            2,
            "no suggestions group"
        );
        assert_eq!(
            names(&home_rows(&[], &[r"C:\Menu\Other.lnk"], &[])),
            ["#4", "Other"]
        );
    }

    #[test]
    fn home_rows_is_empty_without_either() {
        assert!(home_rows(&[], &[], &[]).is_empty());
    }

    #[test]
    fn suggested_flags_marks_only_the_suggestion_items() {
        let app = favorite(r"C:\Menu\Tool.lnk", "Tool", false, true);
        let rows = home_rows(&[&app], &[r"C:\Menu\Other.lnk"], &[]);
        assert_eq!(suggested_flags(&rows), [false, false, false, true]);
        assert_eq!(
            suggested_flags(&home_rows(&[&app], &[], &[])),
            [false, false]
        );
        assert!(suggested_flags(&[]).is_empty());
    }

    #[test]
    fn favorite_rows_keep_the_saved_name() {
        let saved = favorite(r"C:\Menu\Tool.lnk", "Meu app", false, true);
        let rows = home_rows(&[&saved], &[], &[]);
        assert_eq!(
            rows[1],
            Row::Item {
                name: "Meu app".to_owned(),
                folder: r"C:\Menu".to_owned(),
                path: r"C:\Menu\Tool.lnk".to_owned(),
                is_dir: false,
                is_app: true,
            }
        );
    }

    #[test]
    fn header_counts_count_items_of_each_group() {
        let item = || Row::Item {
            name: String::new(),
            folder: String::new(),
            path: String::new(),
            is_dir: false,
            is_app: false,
        };
        let rows = vec![
            Row::Header(Category::Apps),
            item(),
            item(),
            Row::Header(Category::Files),
            item(),
        ];
        assert_eq!(header_counts(&rows), [2, 0, 0, 1, 0]);
    }

    #[test]
    fn headers_show_the_category_total_only_when_it_is_larger() {
        let item = || Row::Item {
            name: String::new(),
            folder: String::new(),
            path: String::new(),
            is_dir: false,
            is_app: false,
        };
        let rows = vec![
            Row::Header(Category::Favorites),
            item(),
            Row::Header(Category::Apps),
            item(),
            Row::Header(Category::Folders),
            item(),
            item(),
            Row::Header(Category::Files),
            item(),
            Row::Header(Category::Window),
            item(),
        ];
        let totals = Totals {
            apps: 1,
            folders: 37,
            files: 340,
        };
        assert_eq!(
            header_totals(&rows, totals),
            [0, 0, 0, 0, 37, 0, 0, 340, 0, 0, 0]
        );
    }

    #[test]
    fn totals_add_the_store_and_leave_out_the_favorites() {
        let favorite = |is_dir, is_app| Favorite {
            path: String::new(),
            name: String::new(),
            is_dir,
            is_app,
        };
        let totals = Totals::new(
            tex_ipc::Counts {
                apps: 3,
                folders: 0,
                files: 5,
            },
            2,
        );
        assert_eq!(
            totals,
            Totals {
                apps: 5,
                folders: 0,
                files: 5,
            }
        );
        let (app, dir, file) = (
            favorite(false, true),
            favorite(true, false),
            favorite(false, false),
        );
        assert_eq!(
            totals.without_favorites(&[&app, &dir, &file, &file]),
            Totals {
                apps: 4,
                folders: 0,
                files: 3,
            }
        );
    }

    #[test]
    fn nearest_item_clamps_and_skips_headers() {
        let rows = [false, true, true, false, true];
        assert_eq!(nearest_item(&rows, 0), Some(1));
        assert_eq!(nearest_item(&rows, 2), Some(2));
        assert_eq!(nearest_item(&rows, 3), Some(4));
        assert_eq!(nearest_item(&rows, 9), Some(4));
        assert_eq!(nearest_item(&[true, false], 1), Some(0));
        assert_eq!(nearest_item(&[false], 0), None);
        assert_eq!(nearest_item(&[], 0), None);
    }

    #[test]
    fn ready_summary_lists_ready_letters_and_adds_entries() {
        let volumes = [
            VolumeStatus {
                letter: 'C',
                state: VolumeState::Ready {
                    entries: 4_000_000_000,
                },
            },
            VolumeStatus {
                letter: 'D',
                state: VolumeState::Indexing { percent: 3 },
            },
            VolumeStatus {
                letter: 'E',
                state: VolumeState::Ready {
                    entries: 500_000_000,
                },
            },
        ];
        assert_eq!(
            ready_summary(&volumes),
            ("C: E:".to_string(), 4_500_000_000)
        );
        assert_eq!(ready_summary(&[]), (String::new(), 0));
    }

    #[test]
    fn group_digits_handles_totals_above_u32() {
        assert_eq!(group_digits(4_500_000_000, '.'), "4.500.000.000");
    }

    fn found() -> Vec<Row> {
        let app = Hit {
            path: r"C:\Menu\Visual Studio Code.lnk".into(),
            is_dir: false,
            is_app: true,
        };
        build_rows(
            &[
                app,
                hit(r"C:\Projetos\code", true),
                hit(r"C:\notes.code", false),
            ],
            &[],
        )
    }

    use crate::{capture_cmd, sys_cmd, window_cmd};

    fn with_window(rows: Vec<Row>, query: &str, english: bool, windows: bool) -> Vec<Row> {
        let available = Available {
            windows,
            ..Default::default()
        };
        with_commands(rows, query, english, available)
    }

    fn both(hibernate: bool) -> Available {
        Available {
            windows: true,
            system: Some(hibernate),
            capture: false,
        }
    }

    fn window_commands(rows: &[Row]) -> Vec<window_cmd::Command> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Command {
                    command: Command::Window(command),
                    ..
                } => Some(*command),
                _ => None,
            })
            .collect()
    }

    fn headers(rows: &[Row]) -> Vec<Category> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Header(category) => Some(*category),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_keyword_puts_every_command_on_top() {
        let rows = with_window(found(), "janela", false, true);
        assert_eq!(rows[0], Row::Header(Category::Window));
        assert_eq!(window_commands(&rows), window_cmd::ALL);
        assert_eq!(
            headers(&rows),
            [
                Category::Window,
                Category::Apps,
                Category::Folders,
                Category::Files
            ]
        );
        assert_eq!(rows.iter().filter(|row| row.is_item()).count(), 19 + 3);
    }

    #[test]
    fn a_whole_name_goes_on_top_and_first() {
        let rows = with_window(found(), "center", true, true);
        assert_eq!(headers(&rows)[0], Category::Window);
        assert_eq!(
            window_commands(&rows),
            [
                window_cmd::Command::Center,
                window_cmd::Command::CenterThird
            ]
        );
        let rows = with_window(found(), "metade esquerda", false, true);
        assert_eq!(headers(&rows)[0], Category::Window);
        assert_eq!(window_commands(&rows), [window_cmd::Command::LeftHalf]);
    }

    #[test]
    fn a_partial_name_goes_after_the_apps_and_before_folders() {
        let rows = with_window(found(), "max", true, true);
        assert_eq!(
            headers(&rows),
            [
                Category::Apps,
                Category::Commands,
                Category::Folders,
                Category::Files
            ]
        );
        assert_eq!(
            window_commands(&rows),
            [
                window_cmd::Command::Maximize,
                window_cmd::Command::AlmostMaximize
            ]
        );
        let rows = with_window(found(), "left", true, true);
        assert_eq!(headers(&rows)[1], Category::Commands);
        assert_eq!(window_commands(&rows).len(), PARTIAL_ROWS);
        let rows = with_window(Vec::new(), "left", true, true);
        assert_eq!(window_commands(&rows).len(), 6);
    }

    #[test]
    fn partial_commands_share_the_places_beside_results() {
        let commands = |rows: &[Row]| {
            let every = rows.iter().filter(|r| matches!(r, Row::Command { .. }));
            every.count()
        };
        for query in [
            "tela", "re", "res", "metade", "desl", "cap", "screen", "criar",
        ] {
            let rows = with_commands(found(), query, false, Available::all(true));
            assert!(commands(&rows) <= PARTIAL_ROWS, "{query}");
            assert!(
                !rows
                    .windows(2)
                    .any(|pair| !pair[0].is_item() && !pair[1].is_item())
            );
        }
        let rows = with_commands(found(), "tela", false, Available::all(true));
        assert_eq!(commands(&rows), PARTIAL_ROWS);
        assert!(!capture_commands(&rows).is_empty());
        assert!(!system_commands(&rows).is_empty());
        assert_eq!(headers(&rows)[1], Category::Commands);
        let rows = with_commands(found(), "print", false, Available::all(true));
        assert_eq!(commands(&rows), 3);
        assert!(
            commands(&with_commands(
                Vec::new(),
                "tela",
                false,
                Available::all(true)
            )) > 3
        );
    }

    #[test]
    fn text_commands_show_in_a_normal_search_and_only_a_whole_name_is_selected() {
        let first = |query| {
            let rows = with_commands(found(), query, false, Available::all(true));
            let selected = initial_selection(&rows).map(|index| rows[index].clone());
            (headers(&rows)[0], selected)
        };
        let (group, selected) = first("criar senha");
        assert_eq!(group, Category::Text);
        assert!(matches!(selected, Some(Row::Command { .. })));
        for query in ["criar", "criar se", "gera", "mascar"] {
            let (group, selected) = first(query);
            assert_eq!(group, Category::Apps, "{query}");
            assert!(matches!(selected, Some(Row::Item { .. })), "{query}");
        }
    }

    #[test]
    fn every_word_listed_in_settings_finds_its_command_in_a_normal_search() {
        for (_, commands) in catalog::list("", Available::all(true)) {
            for (command, _) in commands {
                for english in [false, true] {
                    let listed = command.synonyms(english).iter().map(|s| (*s).to_owned());
                    for words in listed.chain([command.title(english)]) {
                        let panel = crate::mask_cmd::parse(&words).is_some();
                        assert!(!panel || sys_cmd::claims(&words), "{words}");
                        let rows = with_commands(found(), &words, english, Available::all(true));
                        let first = rows.iter().find(|row| row.is_item());
                        assert!(
                            matches!(first, Some(Row::Command { command: c, .. }) if *c == command),
                            "{words}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_partial_name_without_folders_or_files_goes_last() {
        let apps = build_rows(
            &[Hit {
                path: r"C:\Menu\Maxi.lnk".into(),
                is_dir: false,
                is_app: true,
            }],
            &[],
        );
        let rows = with_window(apps, "max", false, true);
        assert_eq!(headers(&rows), [Category::Apps, Category::Commands]);
        let rows = with_window(Vec::new(), "max", false, true);
        assert_eq!(headers(&rows), [Category::Commands]);
    }

    #[test]
    fn the_other_rows_are_left_as_they_were() {
        let before = found();
        for query in ["janela", "max", "relatorio"] {
            let rows = with_window(before.clone(), query, false, true);
            let others: Vec<Row> = rows
                .into_iter()
                .filter(|row| {
                    let header = Row::Header(Category::Commands);
                    let window = Row::Header(Category::Window);
                    !matches!(row, Row::Command { .. }) && *row != header && *row != window
                })
                .collect();
            assert_eq!(others, before);
        }
    }

    #[test]
    fn nothing_is_added_when_unavailable_or_nothing_matches() {
        assert_eq!(with_window(found(), "janela", false, false), found());
        assert_eq!(with_window(found(), "relatorio", false, true), found());
        assert_eq!(with_window(found(), "ma", false, true), found());
        assert_eq!(with_window(found(), r"c:\max", false, true), found());
    }

    #[test]
    fn the_commands_group_counts_its_own_rows() {
        let rows = with_window(found(), "left", false, true);
        let counts = header_counts(&rows);
        let header = rows
            .iter()
            .position(|row| *row == Row::Header(Category::Commands))
            .unwrap();
        assert_eq!(counts[header], PARTIAL_ROWS);
        assert_eq!(Category::Commands.index(), 9);
    }

    #[test]
    fn the_commands_need_every_condition() {
        assert!(window_available(true, true, true, false));
        assert!(!window_available(false, true, true, false));
        assert!(!window_available(true, false, true, false));
        assert!(!window_available(true, true, false, false));
        assert!(!window_available(true, true, true, true));
    }

    #[test]
    fn the_system_keyword_puts_every_command_on_top() {
        let rows = with_commands(found(), "sistema", false, both(true));
        assert_eq!(rows[0], Row::Header(Category::System));
        assert_eq!(
            headers(&rows),
            [
                Category::System,
                Category::Apps,
                Category::Folders,
                Category::Files
            ]
        );
        assert_eq!(rows.iter().filter(|row| row.is_item()).count(), 10 + 3);
        let rows = with_commands(found(), "sistema", false, both(false));
        assert_eq!(rows.iter().filter(|row| row.is_item()).count(), 9 + 3);
    }

    fn system_commands(rows: &[Row]) -> Vec<sys_cmd::Command> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Command {
                    command: Command::System(command),
                    ..
                } => Some(*command),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_whole_system_name_goes_on_top_with_the_whole_matches_first() {
        let rows = with_commands(found(), "desligar", false, both(true));
        assert_eq!(headers(&rows)[0], Category::System);
        assert_eq!(
            system_commands(&rows),
            [sys_cmd::Command::ShutDown, sys_cmd::Command::ScreenOff]
        );
    }

    #[test]
    fn a_partial_system_name_goes_after_the_apps_and_before_folders() {
        let rows = with_commands(found(), "bloq", false, both(true));
        assert_eq!(
            headers(&rows),
            [
                Category::Apps,
                Category::Commands,
                Category::Folders,
                Category::Files
            ]
        );
        assert_eq!(system_commands(&rows), [sys_cmd::Command::Lock]);
    }

    #[test]
    fn partial_system_commands_come_before_partial_window_commands() {
        let rows = with_commands(found(), "res", false, both(true));
        assert_eq!(
            headers(&rows),
            [
                Category::Apps,
                Category::Commands,
                Category::Folders,
                Category::Files
            ]
        );
        let first = rows.iter().find_map(|row| match row {
            Row::Command { command, .. } => Some(*command),
            _ => None,
        });
        assert!(matches!(first, Some(Command::System(_))));
        assert!(!window_commands(&rows).is_empty());
    }

    #[test]
    fn the_system_commands_need_every_condition() {
        assert!(group_available(true, true, false));
        assert!(!group_available(false, true, false));
        assert!(!group_available(true, false, false));
        assert!(!group_available(true, true, true));
        assert_eq!(Category::System.index(), 6);
    }

    fn capture_commands(rows: &[Row]) -> Vec<capture_cmd::Command> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Command {
                    command: Command::Capture(command),
                    ..
                } => Some(*command),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn print_puts_the_capture_group_on_top_with_the_region_first() {
        let rows = with_commands(found(), "print", false, Available::all(true));
        assert_eq!(rows[0], Row::Header(Category::Capture));
        assert_eq!(capture_commands(&rows), capture_cmd::ALL);
        let rows = with_commands(found(), "print da tela", false, Available::all(true));
        assert_eq!(rows[0], Row::Header(Category::Capture));
        assert_eq!(capture_commands(&rows)[0], capture_cmd::Command::FullScreen);
        assert_eq!(with_commands(found(), "print", false, both(true)), found());
    }

    #[test]
    fn a_partial_capture_name_goes_after_the_apps_and_before_folders() {
        let rows = with_commands(found(), "capt", false, Available::all(true));
        assert_eq!(
            headers(&rows),
            [
                Category::Apps,
                Category::Commands,
                Category::Folders,
                Category::Files
            ]
        );
    }

    #[test]
    fn a_typing_mistake_never_goes_on_top_nor_before_a_better_match() {
        let rows = with_commands(found(), "deslgiar", false, Available::all(true));
        assert_eq!(headers(&rows)[0], Category::Apps);
        assert_eq!(headers(&rows).last(), Some(&Category::Commands));
        let rows = with_window(Vec::new(), "esquerda", false, true);
        let commands = window_commands(&rows);
        assert_eq!(headers(&rows), [Category::Commands]);
        assert_eq!(
            commands[..2],
            [
                window_cmd::Command::LeftHalf,
                window_cmd::Command::LeftTwoThirds
            ]
        );
        assert!(commands[2..].contains(&window_cmd::Command::LeftThird));
    }

    fn selected(rows: &[Row]) -> Option<&Row> {
        initial_selection(rows).map(|index| &rows[index])
    }

    #[test]
    fn half_words_and_typing_mistakes_never_select_a_command_beside_a_result() {
        let only = |path: &str, is_dir, is_app| {
            build_rows(
                &[Hit {
                    path: path.into(),
                    is_dir,
                    is_app,
                }],
                &[],
            )
        };
        for rows in [
            only(r"C:\logo.png", false, false),
            only(r"C:\fotos", true, false),
            only(r"C:\Menu\App.lnk", false, true),
        ] {
            for query in [
                "modo",
                "sist",
                "ver",
                "abrir",
                "open",
                "logo",
                "powre",
                "desl",
                "capt",
                "right",
                "jane",
                "recorte",
                "dormir",
                "trash",
                "janela esquerda",
            ] {
                let found = with_commands(rows.clone(), query, false, Available::all(true));
                assert!(found.len() > rows.len(), "{query}");
                assert_eq!(selected(&found), Some(&rows[1]), "{query}");
            }
            for query in ["desligar", "tirar print", "modo escuro"] {
                let found = with_commands(rows.clone(), query, false, Available::all(true));
                assert_eq!(initial_selection(&found), Some(1), "{query}");
                assert!(matches!(found[1], Row::Command { .. }), "{query}");
            }
        }
    }

    #[test]
    fn the_start_of_the_only_command_is_selected_over_files() {
        let hit = |path: &str, is_app| {
            let hit = Hit {
                path: path.into(),
                is_dir: false,
                is_app,
            };
            build_rows(&[hit], &[])
        };
        let file = hit(r"C:\reiniciar.txt", false);
        let first = |rows: Vec<Row>, query| {
            let rows = with_commands(rows, query, false, Available::all(true));
            matches!(selected(&rows), Some(Row::Command { .. }))
        };
        for query in [
            "reini",
            "reinic",
            "esvaz",
            "empty rec",
            "centraliz",
            "restaur",
        ] {
            assert!(first(file.clone(), query), "{query}");
        }
        for query in [
            "rein", "maximiz", "desli", "suspen", "bloqu", "hiber", "reinicar", "lixeira",
        ] {
            assert!(!first(file.clone(), query), "{query}");
        }
        let app = hit(r"C:\Menu\Reinic.lnk", true);
        assert!(!first(app, "reinic"));
        let favorite = vec![Row::Header(Category::Favorites), file[1].clone()];
        assert!(!first(favorite, "reinic"));
    }

    #[test]
    fn commands_alone_show_whole_and_select_the_first() {
        let rows = with_commands(Vec::new(), "metade", false, Available::all(true));
        assert_eq!(window_commands(&rows).len(), 4);
        assert_eq!(initial_selection(&rows), Some(1));
        assert_eq!(initial_selection(&[]), None);
        assert_eq!(initial_selection(&found()), Some(1));
    }

    #[test]
    fn a_word_close_to_a_command_never_selects_one_that_runs_at_once() {
        let words = [
            "gravar",
            "gravar tela",
            "levar",
            "cravar",
            "bloquete",
            "bloqueio",
            "bloquera",
            "suspenso",
            "suspendre",
            "hibernal",
            "hibernou",
            "restaurante",
            "restaurou",
            "maximizado",
            "minimizar",
            "centralizada",
            "centralizado",
            "restores",
            "locker",
            "maximizer",
            "captura",
            "capturou",
            "capturas",
            "alterar tema",
            "alternas",
            "trocar tela",
            "abrit lixeira",
            "esquerdo",
            "direitos",
            "monitoro",
            "lixeiro",
        ];
        for word in words {
            for rows in [
                with_commands(Vec::new(), word, false, Available::all(true)),
                browse_rows(word, false, Available::all(true)),
            ] {
                if let Some(Row::Command { command, pick, .. }) = selected(&rows) {
                    assert!(*pick != Pick::Never, "{word}: {command:?}");
                }
            }
        }
        for rows in [
            with_commands(Vec::new(), "bloqeuar", false, Available::all(true)),
            browse_rows("bloqeuar", false, Available::all(true)),
        ] {
            assert_eq!(system_commands(&rows), [sys_cmd::Command::Lock]);
            assert_eq!(initial_selection(&rows), None);
        }
        let rows = browse_rows("deslgiar", false, Available::all(true));
        assert_eq!(system_commands(&rows)[0], sys_cmd::Command::ShutDown);
        assert_eq!(initial_selection(&rows), Some(1));
    }

    #[test]
    fn the_command_list_shows_only_commands_by_group() {
        let rows = browse_rows("", false, Available::all(true));
        assert_eq!(headers(&rows), catalog::GROUPS);
        assert_eq!(rows.iter().filter(|row| row.is_item()).count(), 35);
        assert!(!rows.iter().any(|row| matches!(row, Row::Item { .. })));
        let without_window = Available {
            windows: false,
            ..Available::all(true)
        };
        assert!(!headers(&browse_rows("", false, without_window)).contains(&Category::Window));
    }

    #[test]
    fn the_command_list_filters_from_the_first_letter() {
        let rows = browse_rows("desl", false, Available::all(true));
        assert_eq!(headers(&rows), [Category::System]);
        assert_eq!(system_commands(&rows).len(), 3);
        assert!(!browse_rows("d", false, Available::all(true)).is_empty());
        assert!(browse_rows("relatorio", false, Available::all(true)).is_empty());
    }

    #[test]
    fn the_system_group_counts_its_own_rows_and_leaves_the_others() {
        let before = found();
        let rows = with_commands(before.clone(), "sistema", false, both(true));
        let header = rows
            .iter()
            .position(|row| *row == Row::Header(Category::System))
            .unwrap();
        assert_eq!(header_counts(&rows)[header], 10);
        let others: Vec<Row> = rows
            .into_iter()
            .filter(|row| !matches!(row, Row::Command { .. } | Row::Header(Category::System)))
            .collect();
        assert_eq!(others, before);
    }
}
