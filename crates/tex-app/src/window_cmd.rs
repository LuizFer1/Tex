use std::collections::HashMap;
use std::sync::LazyLock;

use tex_platform::Rect;

use crate::cmd_match::{self, Fit, Matcher, Query, Terms, score};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    RightTwoThirds,
    Maximize,
    AlmostMaximize,
    Center,
    Restore,
    NextDisplay,
    PreviousDisplay,
}

pub const ALL: [Command; 19] = [
    Command::LeftHalf,
    Command::RightHalf,
    Command::TopHalf,
    Command::BottomHalf,
    Command::TopLeft,
    Command::TopRight,
    Command::BottomLeft,
    Command::BottomRight,
    Command::LeftThird,
    Command::CenterThird,
    Command::RightThird,
    Command::LeftTwoThirds,
    Command::RightTwoThirds,
    Command::Maximize,
    Command::AlmostMaximize,
    Command::Center,
    Command::Restore,
    Command::NextDisplay,
    Command::PreviousDisplay,
];

static MATCHERS: LazyLock<[Matcher; 19]> = LazyLock::new(|| ALL.map(Command::matcher));

const KEYWORDS: [&str; 2] = ["janela", "window"];
/// The verbs that ask for any of the commands: "arrumar janela".
const KEYWORD_VERBS: [&str; 6] = [
    "mover",
    "posicionar",
    "organizar",
    "arrumar",
    "move",
    "arrange",
];
/// What may come before a phrase, as in "mover para outro monitor".
const VERBS: [&str; 28] = [
    "poe", "mover", "colocar", "por", "mandar", "jogar", "passar", "levar", "enviar", "deixar",
    "botar", "mudar", "trocar", "encaixar", "move", "put", "send", "throw", "place", "snap",
    "make", "set", "go", "switch", "change", "on", "in", "at",
];
/// What the command acts on or where, as in "metade da tela".
const PLACE: [&str; 4] = ["tela", "app", "aplicativo", "programa"];
/// The words that may join a phrase: the verbs, then the rest.
pub const OPTIONAL: &[&[&str]] = &[&VERBS, &PLACE];

impl Command {
    /// Portuguese and English names.
    pub fn names(self) -> [&'static str; 2] {
        match self {
            Command::LeftHalf => ["metade esquerda", "left half"],
            Command::RightHalf => ["metade direita", "right half"],
            Command::TopHalf => ["metade de cima", "top half"],
            Command::BottomHalf => ["metade de baixo", "bottom half"],
            Command::TopLeft => ["quarto superior esquerdo", "top left quarter"],
            Command::TopRight => ["quarto superior direito", "top right quarter"],
            Command::BottomLeft => ["quarto inferior esquerdo", "bottom left quarter"],
            Command::BottomRight => ["quarto inferior direito", "bottom right quarter"],
            Command::LeftThird => ["terço esquerdo", "left third"],
            Command::CenterThird => ["terço do meio", "center third"],
            Command::RightThird => ["terço direito", "right third"],
            Command::LeftTwoThirds => ["dois terços à esquerda", "left two thirds"],
            Command::RightTwoThirds => ["dois terços à direita", "right two thirds"],
            Command::Maximize => ["maximizar", "maximize"],
            Command::AlmostMaximize => ["quase maximizar", "almost maximize"],
            Command::Center => ["centralizar", "center"],
            Command::Restore => ["restaurar", "restore"],
            Command::NextDisplay => ["próximo monitor", "next display"],
            Command::PreviousDisplay => ["monitor anterior", "previous display"],
        }
    }

    /// Other Portuguese and English ways to ask for it.
    pub fn synonyms(self) -> [&'static [&'static str]; 2] {
        match self {
            Command::LeftHalf => [
                &["lado esquerdo", "encaixar à esquerda", "meia tela esquerda"],
                &["left side", "snap left", "left half screen"],
            ],
            Command::RightHalf => [
                &["lado direito", "encaixar à direita", "meia tela direita"],
                &["right side", "snap right", "right half screen"],
            ],
            Command::TopHalf => [
                &["metade superior", "parte de cima"],
                &["upper half", "snap top"],
            ],
            Command::BottomHalf => [
                &["metade inferior", "parte de baixo"],
                &["lower half", "snap bottom"],
            ],
            Command::TopLeft => [
                &["canto superior esquerdo", "canto de cima à esquerda"],
                &["top left corner", "upper left corner"],
            ],
            Command::TopRight => [
                &["canto superior direito", "canto de cima à direita"],
                &["top right corner", "upper right corner"],
            ],
            Command::BottomLeft => [
                &["canto inferior esquerdo", "canto de baixo à esquerda"],
                &["bottom left corner", "lower left corner"],
            ],
            Command::BottomRight => [
                &["canto inferior direito", "canto de baixo à direita"],
                &["bottom right corner", "lower right corner"],
            ],
            Command::LeftThird => [&["primeiro terço"], &["first third"]],
            Command::CenterThird => [&["terço central"], &["middle third"]],
            Command::RightThird => [&["último terço"], &["last third"]],
            Command::LeftTwoThirds => [&["primeiros dois terços"], &["first two thirds"]],
            Command::RightTwoThirds => [&["últimos dois terços"], &["last two thirds"]],
            Command::Maximize => [
                &[
                    "tela cheia",
                    "maximizar janela",
                    "expandir janela",
                    "aumentar janela",
                    "ampliar janela",
                    "janela cheia",
                ],
                &[
                    "full screen",
                    "fullscreen",
                    "maximize window",
                    "expand window",
                    "full screen mode",
                ],
            ],
            Command::AlmostMaximize => [&["quase tela cheia"], &["almost full screen"]],
            Command::Center => [
                &["centralizar janela", "centro da tela", "meio da tela"],
                &[
                    "center window",
                    "center of the screen",
                    "middle of the screen",
                ],
            ],
            Command::Restore => [
                &[
                    "restaurar janela",
                    "voltar janela",
                    "tamanho original",
                    "voltar ao tamanho original",
                    "desmaximizar",
                    "sair da tela cheia",
                ],
                &[
                    "restore window",
                    "undo window",
                    "original size",
                    "restore original size",
                    "unmaximize",
                    "exit full screen",
                ],
            ],
            Command::NextDisplay => [
                &[
                    "próxima tela",
                    "outro monitor",
                    "outra tela",
                    "mudar de monitor",
                    "trocar de monitor",
                    "segundo monitor",
                ],
                &[
                    "next monitor",
                    "other monitor",
                    "second monitor",
                    "next screen",
                    "switch monitor",
                    "change monitor",
                    "switch monitors",
                ],
            ],
            Command::PreviousDisplay => [
                &["tela anterior", "voltar para o monitor anterior"],
                &["previous monitor", "previous screen"],
            ],
        }
    }

    /// The commands that move to another monitor.
    pub fn is_display(self) -> bool {
        matches!(self, Command::NextDisplay | Command::PreviousDisplay)
    }

    /// Phrases that find it but could also mean something else, so they never match in full.
    fn loose(self) -> &'static [&'static str] {
        match self {
            Command::LeftHalf | Command::RightHalf => &[
                "dividir tela",
                "dividir janela",
                "dividir tela meio",
                "dividir tela duas",
                "split screen",
                "split window",
                "meia tela",
                "half screen",
            ],
            Command::BottomHalf => &["embaixo"],
            Command::Center => &["centro", "meio", "middle"],
            Command::NextDisplay => &["monitor 2", "monitor direita", "right monitor"],
            Command::PreviousDisplay => &["monitor esquerda", "left monitor"],
            _ => &[],
        }
    }

    fn matcher(self) -> Matcher {
        Terms {
            names: &self.names(),
            synonyms: &self.synonyms().concat(),
            loose: self.loose(),
            keywords: &KEYWORDS,
            keyword_verbs: &KEYWORD_VERBS,
            optional: OPTIONAL,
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
}

/// How many windows `before` remembers.
pub const MAX_BEFORE: usize = 32;

/// Keeps `frame` as where `window` was before the last command. When the table is full, the
/// windows that no longer exist go first, then any one entry.
pub fn remember(
    before: &mut HashMap<isize, Rect>,
    window: isize,
    frame: Rect,
    alive: impl Fn(isize) -> bool,
) {
    if before.len() >= MAX_BEFORE && !before.contains_key(&window) {
        before.retain(|&other, _| alive(other));
        if before.len() >= MAX_BEFORE
            && let Some(&victim) = before.keys().next()
        {
            before.remove(&victim);
        }
    }
    before.insert(window, frame);
}

/// The window's title as the group header shows it: at most 40 characters.
pub fn cut_title(title: &str) -> String {
    const LIMIT: usize = 40;
    if title.chars().count() <= LIMIT {
        return title.to_owned();
    }
    let cut: String = title.chars().take(LIMIT).collect();
    format!("{}…", cut.trim_end())
}

/// The commands that fit the query, in table order, with how well each one does.
pub fn matching(query: &Query) -> Vec<(Command, Fit)> {
    ALL.into_iter()
        .zip(MATCHERS.iter())
        .filter_map(|(command, matcher)| Some((command, score(query, matcher)?)))
        .collect()
}

/// The slot of the area a divided command takes, as fractions of the area's size.
/// The icon draws the same rectangle; the fixed ones are only a picture.
pub fn fractions(command: Command) -> (f32, f32, f32, f32) {
    const T: f32 = 1.0 / 3.0;
    match command {
        Command::LeftHalf => (0.0, 0.0, 0.5, 1.0),
        Command::RightHalf => (0.5, 0.0, 0.5, 1.0),
        Command::TopHalf => (0.0, 0.0, 1.0, 0.5),
        Command::BottomHalf => (0.0, 0.5, 1.0, 0.5),
        Command::TopLeft => (0.0, 0.0, 0.5, 0.5),
        Command::TopRight => (0.5, 0.0, 0.5, 0.5),
        Command::BottomLeft => (0.0, 0.5, 0.5, 0.5),
        Command::BottomRight => (0.5, 0.5, 0.5, 0.5),
        Command::LeftThird => (0.0, 0.0, T, 1.0),
        Command::CenterThird => (T, 0.0, T, 1.0),
        Command::RightThird => (2.0 * T, 0.0, T, 1.0),
        Command::LeftTwoThirds => (0.0, 0.0, 2.0 * T, 1.0),
        Command::RightTwoThirds => (T, 0.0, 2.0 * T, 1.0),
        Command::Maximize => (0.0, 0.0, 1.0, 1.0),
        Command::AlmostMaximize => (0.05, 0.05, 0.9, 0.9),
        Command::Center => (0.25, 0.25, 0.5, 0.5),
        Command::Restore => (0.1, 0.1, 0.8, 0.8),
        Command::NextDisplay => (0.2, 0.15, 0.6, 0.7),
        Command::PreviousDisplay => (0.2, 0.15, 0.6, 0.7),
    }
}

/// Where the command puts the window, given the monitor's work area and the window's visible
/// frame. The remainder of an integer division goes to the last piece, so no pixel is left over.
/// Maximize, Restore and the display commands are handled apart and give `None`.
pub fn target(command: Command, area: Rect, current: Rect) -> Option<Rect> {
    if area.w <= 0 || area.h <= 0 {
        return None;
    }
    let half_w = area.w / 2;
    let half_h = area.h / 2;
    let third = area.w / 3;
    let left = Rect { w: half_w, ..area };
    let right = Rect {
        x: area.x + half_w,
        w: area.w - half_w,
        ..area
    };
    let top = Rect { h: half_h, ..area };
    let bottom = Rect {
        y: area.y + half_h,
        h: area.h - half_h,
        ..area
    };
    let quarter = |horizontal: Rect, vertical: Rect| Rect {
        x: horizontal.x,
        y: vertical.y,
        w: horizontal.w,
        h: vertical.h,
    };
    Some(match command {
        Command::LeftHalf => left,
        Command::RightHalf => right,
        Command::TopHalf => top,
        Command::BottomHalf => bottom,
        Command::TopLeft => quarter(left, top),
        Command::TopRight => quarter(right, top),
        Command::BottomLeft => quarter(left, bottom),
        Command::BottomRight => quarter(right, bottom),
        Command::LeftThird => Rect { w: third, ..area },
        Command::CenterThird => Rect {
            x: area.x + third,
            w: third,
            ..area
        },
        Command::RightThird => Rect {
            x: area.x + 2 * third,
            w: area.w - 2 * third,
            ..area
        },
        Command::LeftTwoThirds => Rect {
            w: 2 * third,
            ..area
        },
        Command::RightTwoThirds => Rect {
            x: area.x + third,
            w: area.w - third,
            ..area
        },
        Command::AlmostMaximize => {
            let w = area.w * 9 / 10;
            let h = area.h * 9 / 10;
            Rect {
                x: area.x + (area.w - w) / 2,
                y: area.y + (area.h - h) / 2,
                w,
                h,
            }
        }
        Command::Center => {
            let w = current.w.clamp(1, area.w);
            let h = current.h.clamp(1, area.h);
            Rect {
                x: area.x + (area.w - w) / 2,
                y: area.y + (area.h - h) / 2,
                w,
                h,
            }
        }
        Command::Maximize | Command::Restore | Command::NextDisplay | Command::PreviousDisplay => {
            return None;
        }
    })
}

/// Takes a window to another monitor keeping its position and size proportional to the work
/// area, and never leaving the destination.
pub fn on_display(current: Rect, from: Rect, to: Rect) -> Rect {
    let scale = |value: i64, source: i32, destination: i32| -> i32 {
        if source <= 0 {
            return value as i32;
        }
        let source = source as i64;
        let scaled = value * destination as i64;
        (scaled + source / 2).div_euclid(source) as i32
    };
    let w = scale(current.w as i64, from.w, to.w).clamp(1, to.w.max(1));
    let h = scale(current.h as i64, from.h, to.h).clamp(1, to.h.max(1));
    let x = to.x + scale((current.x - from.x) as i64, from.w, to.w);
    let y = to.y + scale((current.y - from.y) as i64, from.h, to.h);
    Rect {
        x: x.clamp(to.x, (to.x + to.w - w).max(to.x)),
        y: y.clamp(to.y, (to.y + to.h - h).max(to.y)),
        w,
        h,
    }
}

/// The monitor `step` places away in left-to-right, then top-to-bottom order, wrapping around.
pub fn neighbor(monitors: &[Rect], from: usize, step: i32) -> usize {
    if monitors.is_empty() || from >= monitors.len() {
        return from;
    }
    let mut order: Vec<usize> = (0..monitors.len()).collect();
    order.sort_by_key(|&index| (monitors[index].x, monitors[index].y, index));
    let position = order.iter().position(|&index| index == from).unwrap_or(0);
    let next = (position as i64 + step as i64).rem_euclid(order.len() as i64);
    order[next as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd_match::Match;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn matching(query: &str) -> Vec<(Command, Match)> {
        Query::new(query)
            .map_or_else(Vec::new, |query| super::matching(&query))
            .into_iter()
            .map(|(command, fit)| (command, fit.level))
            .collect()
    }

    #[test]
    fn synonyms_find_their_command_in_full() {
        for (query, expected) in [
            ("tela cheia", Command::Maximize),
            ("full screen", Command::Maximize),
            ("lado esquerdo", Command::LeftHalf),
            ("canto superior direito", Command::TopRight),
            ("outro monitor", Command::NextDisplay),
        ] {
            let full: Vec<Command> = matching(query)
                .into_iter()
                .filter(|(_, matched)| *matched == Match::Full)
                .map(|(command, _)| command)
                .collect();
            assert_eq!(full, [expected], "{query}");
        }
        assert!(matching("esquerda").iter().all(|(_, m)| *m != Match::Full));
    }

    fn names(query: &str) -> Vec<Command> {
        matching(query).into_iter().map(|(c, _)| c).collect()
    }

    fn at(command: Command, area: Rect) -> Rect {
        target(command, area, rect(10, 10, 300, 200)).unwrap()
    }

    #[test]
    fn all_has_every_command_once() {
        assert_eq!(ALL.len(), 19);
        for (i, a) in ALL.iter().enumerate() {
            assert!(!ALL[..i].contains(a));
        }
    }

    #[test]
    fn halves_of_an_even_area() {
        let area = rect(0, 0, 1920, 1040);
        assert_eq!(at(Command::LeftHalf, area), rect(0, 0, 960, 1040));
        assert_eq!(at(Command::RightHalf, area), rect(960, 0, 960, 1040));
        assert_eq!(at(Command::TopHalf, area), rect(0, 0, 1920, 520));
        assert_eq!(at(Command::BottomHalf, area), rect(0, 520, 1920, 520));
    }

    #[test]
    fn odd_sizes_give_the_remainder_to_the_last_piece() {
        let area = rect(0, 0, 1921, 1041);
        assert_eq!(at(Command::LeftHalf, area), rect(0, 0, 960, 1041));
        assert_eq!(at(Command::RightHalf, area), rect(960, 0, 961, 1041));
        assert_eq!(at(Command::TopHalf, area), rect(0, 0, 1921, 520));
        assert_eq!(at(Command::BottomHalf, area), rect(0, 520, 1921, 521));
        assert_eq!(at(Command::BottomRight, area), rect(960, 520, 961, 521));
    }

    #[test]
    fn quarters_tile_the_area() {
        let area = rect(0, 0, 1921, 1041);
        let tiles = [
            at(Command::TopLeft, area),
            at(Command::TopRight, area),
            at(Command::BottomLeft, area),
            at(Command::BottomRight, area),
        ];
        assert_eq!(tiles[0], rect(0, 0, 960, 520));
        assert_eq!(tiles[1], rect(960, 0, 961, 520));
        assert_eq!(tiles[2], rect(0, 520, 960, 521));
        assert_eq!(tiles[3], rect(960, 520, 961, 521));
        let covered: i64 = tiles.iter().map(|t| t.w as i64 * t.h as i64).sum();
        assert_eq!(covered, 1921 * 1041);
    }

    #[test]
    fn thirds_tile_the_area() {
        let area = rect(0, 0, 1000, 600);
        assert_eq!(at(Command::LeftThird, area), rect(0, 0, 333, 600));
        assert_eq!(at(Command::CenterThird, area), rect(333, 0, 333, 600));
        assert_eq!(at(Command::RightThird, area), rect(666, 0, 334, 600));
    }

    #[test]
    fn two_thirds_line_up_with_the_thirds() {
        let area = rect(0, 0, 1000, 600);
        let left = at(Command::LeftTwoThirds, area);
        let right = at(Command::RightTwoThirds, area);
        assert_eq!(left, rect(0, 0, 666, 600));
        assert_eq!(right, rect(333, 0, 667, 600));
        assert_eq!(left.w, at(Command::LeftThird, area).w * 2);
        assert_eq!(right.x + right.w, area.x + area.w);
    }

    #[test]
    fn thirds_reach_the_right_edge_for_any_width() {
        for width in [3, 4, 5, 100, 1919, 1920, 1921] {
            let area = rect(0, 0, width, 100);
            let last = at(Command::RightThird, area);
            assert_eq!(last.x + last.w, width);
            let first = at(Command::LeftThird, area);
            let middle = at(Command::CenterThird, area);
            assert_eq!(first.x + first.w, middle.x);
            assert_eq!(middle.x + middle.w, last.x);
        }
    }

    #[test]
    fn negative_origin_is_kept() {
        let area = rect(-1920, -200, 1921, 1041);
        assert_eq!(at(Command::LeftHalf, area), rect(-1920, -200, 960, 1041));
        assert_eq!(at(Command::RightHalf, area), rect(-960, -200, 961, 1041));
        assert_eq!(at(Command::BottomHalf, area), rect(-1920, 320, 1921, 521));
        assert_eq!(at(Command::CenterThird, area), rect(-1280, -200, 640, 1041));
        let right = at(Command::RightHalf, area);
        assert_eq!(right.x + right.w, area.x + area.w);
    }

    #[test]
    fn almost_maximize_takes_ninety_percent_centered() {
        let area = rect(0, 0, 1000, 600);
        assert_eq!(at(Command::AlmostMaximize, area), rect(50, 30, 900, 540));
        let shifted = rect(100, 50, 1001, 601);
        let almost = at(Command::AlmostMaximize, shifted);
        assert_eq!(almost, rect(100 + 50, 50 + 30, 900, 540));
    }

    #[test]
    fn center_keeps_the_size() {
        let area = rect(0, 0, 1000, 600);
        let current = rect(5, 5, 400, 200);
        assert_eq!(
            target(Command::Center, area, current),
            Some(rect(300, 200, 400, 200))
        );
    }

    #[test]
    fn center_in_an_area_with_offset() {
        let area = rect(-1920, 0, 1920, 1080);
        let current = rect(0, 0, 800, 600);
        assert_eq!(
            target(Command::Center, area, current),
            Some(rect(-1360, 240, 800, 600))
        );
    }

    #[test]
    fn center_limits_a_window_larger_than_the_area() {
        let area = rect(100, 100, 800, 600);
        let current = rect(0, 0, 2000, 1500);
        assert_eq!(
            target(Command::Center, area, current),
            Some(rect(100, 100, 800, 600))
        );
        let wide = rect(0, 0, 2000, 100);
        assert_eq!(
            target(Command::Center, area, wide),
            Some(rect(100, 350, 800, 100))
        );
    }

    #[test]
    fn commands_handled_apart_have_no_target() {
        let area = rect(0, 0, 1000, 600);
        for command in [
            Command::Maximize,
            Command::Restore,
            Command::NextDisplay,
            Command::PreviousDisplay,
        ] {
            assert_eq!(target(command, area, area), None);
        }
    }

    #[test]
    fn an_empty_area_has_no_target() {
        assert_eq!(
            target(Command::LeftHalf, rect(0, 0, 0, 600), rect(0, 0, 10, 10)),
            None
        );
        assert_eq!(
            target(Command::Center, rect(0, 0, 600, -1), rect(0, 0, 10, 10)),
            None
        );
    }

    #[test]
    fn fractions_match_the_target_of_a_divisible_area() {
        let area = rect(0, 0, 1200, 600);
        for command in ALL {
            let Some(placed) = target(command, area, rect(300, 150, 600, 300)) else {
                continue;
            };
            if command == Command::Center {
                continue;
            }
            let (fx, fy, fw, fh) = fractions(command);
            assert_eq!(placed.x, (fx * 1200.0).round() as i32, "{command:?}");
            assert_eq!(placed.y, (fy * 600.0).round() as i32, "{command:?}");
            assert_eq!(placed.w, (fw * 1200.0).round() as i32, "{command:?}");
            assert_eq!(placed.h, (fh * 600.0).round() as i32, "{command:?}");
        }
    }

    #[test]
    fn fractions_stay_inside_the_unit_square() {
        for command in ALL {
            let (fx, fy, fw, fh) = fractions(command);
            assert!(
                fx >= 0.0 && fy >= 0.0 && fw > 0.0 && fh > 0.0,
                "{command:?}"
            );
            assert!(fx + fw <= 1.0001 && fy + fh <= 1.0001, "{command:?}");
        }
    }

    #[test]
    fn display_move_is_proportional() {
        let from = rect(0, 0, 1920, 1040);
        let to = rect(1920, 0, 960, 520);
        let current = rect(480, 260, 960, 520);
        assert_eq!(on_display(current, from, to), rect(2160, 130, 480, 260));
    }

    #[test]
    fn display_move_keeps_a_half_as_a_half() {
        let from = rect(0, 0, 1920, 1040);
        let to = rect(-2560, 0, 2560, 1400);
        let left_half = rect(0, 0, 960, 1040);
        assert_eq!(on_display(left_half, from, to), rect(-2560, 0, 1280, 1400));
    }

    #[test]
    fn display_move_limits_to_the_destination() {
        let from = rect(0, 0, 3000, 2000);
        let to = rect(3000, 0, 800, 600);
        let current = rect(2900, 1900, 600, 400);
        let moved = on_display(current, from, to);
        assert!(moved.x >= to.x && moved.x + moved.w <= to.x + to.w);
        assert!(moved.y >= to.y && moved.y + moved.h <= to.y + to.h);
    }

    #[test]
    fn display_move_of_a_window_bigger_than_its_area() {
        let from = rect(0, 0, 1000, 600);
        let to = rect(1000, 0, 500, 300);
        let moved = on_display(rect(-100, -50, 1500, 900), from, to);
        assert_eq!(moved, rect(1000, 0, 500, 300));
    }

    #[test]
    fn display_round_trip_returns_to_the_start() {
        let a = rect(0, 0, 1920, 1080);
        let b = rect(1920, 0, 960, 540);
        let current = rect(480, 270, 960, 540);
        let there = on_display(current, a, b);
        let back = on_display(there, b, a);
        assert_eq!(back, current);
    }

    #[test]
    fn display_round_trip_stays_within_a_pixel_or_two() {
        let a = rect(0, 0, 1920, 1040);
        let b = rect(-1366, 100, 1366, 728);
        let current = rect(333, 217, 777, 411);
        let back = on_display(on_display(current, a, b), b, a);
        assert!((back.x - current.x).abs() <= 2);
        assert!((back.y - current.y).abs() <= 2);
        assert!((back.w - current.w).abs() <= 2);
        assert!((back.h - current.h).abs() <= 2);
    }

    #[test]
    fn display_move_to_the_same_area_does_not_change_a_fitting_window() {
        let a = rect(-1920, 0, 1920, 1040);
        let current = rect(-1000, 100, 500, 400);
        assert_eq!(on_display(current, a, a), current);
    }

    #[test]
    fn neighbor_follows_x_then_y_and_wraps() {
        let monitors = [
            rect(0, 0, 1920, 1080),
            rect(-1920, 0, 1920, 1080),
            rect(1920, 0, 1920, 1080),
        ];
        assert_eq!(neighbor(&monitors, 1, 1), 0);
        assert_eq!(neighbor(&monitors, 0, 1), 2);
        assert_eq!(neighbor(&monitors, 2, 1), 1);
        assert_eq!(neighbor(&monitors, 1, -1), 2);
        assert_eq!(neighbor(&monitors, 0, -1), 1);
    }

    #[test]
    fn neighbor_breaks_ties_on_y() {
        let monitors = [rect(0, 1080, 1920, 1080), rect(0, 0, 1920, 1080)];
        assert_eq!(neighbor(&monitors, 1, 1), 0);
        assert_eq!(neighbor(&monitors, 0, 1), 1);
    }

    #[test]
    fn neighbor_with_one_monitor_stays() {
        let monitors = [rect(0, 0, 1920, 1080)];
        assert_eq!(neighbor(&monitors, 0, 1), 0);
        assert_eq!(neighbor(&monitors, 0, -1), 0);
    }

    #[test]
    fn neighbor_handles_big_steps_and_bad_input() {
        let monitors = [rect(0, 0, 10, 10), rect(10, 0, 10, 10)];
        assert_eq!(neighbor(&monitors, 0, 5), 1);
        assert_eq!(neighbor(&monitors, 0, -5), 1);
        assert_eq!(neighbor(&[], 0, 1), 0);
        assert_eq!(neighbor(&monitors, 7, 1), 7);
    }

    #[test]
    fn matches_portuguese_and_english() {
        assert_eq!(names("metade esquerda"), [Command::LeftHalf]);
        assert_eq!(names("left half"), [Command::LeftHalf]);
        assert_eq!(names("met esq"), [Command::LeftHalf]);
        assert_eq!(
            names("maximizar"),
            [Command::Maximize, Command::AlmostMaximize]
        );
    }

    #[test]
    fn matches_with_and_without_accents() {
        assert_eq!(names("terco do meio"), [Command::CenterThird]);
        assert_eq!(names("terço do meio"), [Command::CenterThird]);
        assert_eq!(names("proximo monitor"), [Command::NextDisplay]);
        assert_eq!(names("próximo monitor"), [Command::NextDisplay]);
        assert_eq!(names("dois tercos a esquerda"), [Command::LeftTwoThirds]);
    }

    #[test]
    fn left_finds_every_command_with_left() {
        assert_eq!(
            names("left"),
            [
                Command::LeftHalf,
                Command::TopLeft,
                Command::BottomLeft,
                Command::LeftThird,
                Command::LeftTwoThirds,
                Command::PreviousDisplay,
            ]
        );
    }

    #[test]
    fn keywords_list_everything_in_full() {
        for query in ["janela", "window", "Janela"] {
            let found = matching(query);
            assert_eq!(found.len(), 19);
            assert!(found.iter().all(|(_, m)| *m == Match::Full));
            let order: Vec<Command> = found.iter().map(|(c, _)| *c).collect();
            assert_eq!(order, ALL);
        }
    }

    #[test]
    fn full_only_on_the_whole_name() {
        let found = matching("maximize");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], (Command::Maximize, Match::Full));
        assert_eq!(found[1], (Command::AlmostMaximize, Match::Start));
        let found = matching("center");
        assert_eq!(found[0], (Command::CenterThird, Match::Start));
        assert_eq!(found[1], (Command::Center, Match::Full));
    }

    #[test]
    fn short_and_path_queries_find_nothing() {
        assert!(matching("ma").is_empty());
        assert!(matching("").is_empty());
        assert!(matching("c:\\max").is_empty());
        assert!(matching("top/left").is_empty());
    }

    #[test]
    fn every_name_finds_its_command_in_full() {
        for command in ALL {
            for name in command.names() {
                let found = matching(name);
                assert!(found.contains(&(command, Match::Full)), "{name}");
            }
        }
    }

    #[test]
    fn display_commands_are_marked() {
        assert!(Command::NextDisplay.is_display());
        assert!(Command::PreviousDisplay.is_display());
        assert!(!Command::Maximize.is_display());
    }

    #[test]
    fn rows_carry_the_position_in_all() {
        for (position, &command) in ALL.iter().enumerate() {
            assert_eq!(command.index(), position as i32);
            assert_eq!(Command::from_index(position as i32), Some(command));
        }
        assert_eq!(Command::from_index(-1), None);
        assert_eq!(Command::from_index(19), None);
    }

    #[test]
    fn titles_follow_the_language_and_hints_the_other_one() {
        assert_eq!(Command::LeftHalf.title(false), "Metade esquerda");
        assert_eq!(Command::LeftHalf.hint(false), "left half");
        assert_eq!(Command::NextDisplay.title(false), "Próximo monitor");
        assert_eq!(Command::LeftThird.title(false), "Terço esquerdo");
        assert_eq!(Command::LeftHalf.title(true), "Left half");
        assert_eq!(Command::LeftHalf.hint(true), "metade esquerda");
    }

    #[test]
    fn long_titles_are_cut_by_characters() {
        assert_eq!(cut_title("Visual Studio Code"), "Visual Studio Code");
        let exact = "é".repeat(40);
        assert_eq!(cut_title(&exact), exact);
        let long = "ã".repeat(41);
        assert_eq!(cut_title(&long), format!("{}…", "ã".repeat(40)));
    }

    #[test]
    fn the_before_table_stays_at_its_limit() {
        let frame = rect(1, 2, 3, 4);
        let mut before = HashMap::new();
        for window in 1..=MAX_BEFORE as isize {
            remember(&mut before, window, frame, |_| true);
        }
        assert_eq!(before.len(), MAX_BEFORE);
        remember(&mut before, 100, rect(5, 6, 7, 8), |window| window != 3);
        assert_eq!(before.len(), MAX_BEFORE);
        assert!(!before.contains_key(&3));
        assert_eq!(before[&100], rect(5, 6, 7, 8));
        remember(&mut before, 101, frame, |_| true);
        assert_eq!(before.len(), MAX_BEFORE);
        assert!(before.contains_key(&101));
        remember(&mut before, 101, rect(9, 9, 9, 9), |_| true);
        assert_eq!(before.len(), MAX_BEFORE);
        assert_eq!(before[&101], rect(9, 9, 9, 9));
    }
}
