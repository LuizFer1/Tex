#![allow(dead_code)]

#[path = "../../../crates/tex-app/src/capture_cmd.rs"]
mod capture_cmd;
#[path = "../../../crates/tex-app/src/catalog.rs"]
mod catalog;
#[path = "../../../crates/tex-app/src/cmd_match.rs"]
mod cmd_match;
#[path = "../../../crates/tex-app/src/gen_cmd.rs"]
mod gen_cmd;
#[path = "../../../crates/tex-app/src/mask_cmd.rs"]
mod mask_cmd;
#[path = "../../../crates/tex-app/src/sys_cmd.rs"]
mod sys_cmd;
#[path = "../../../crates/tex-app/src/text_cmd.rs"]
mod text_cmd;
#[path = "../../../crates/tex-app/src/window_cmd.rs"]
mod window_cmd;

mod results {
    /// The groups of commands `catalog.rs` names.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Category {
        Window,
        System,
        Text,
        Capture,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Selection {
        Answer,
        Row(usize),
    }

    pub fn step_with_answer(
        has_answer: bool,
        is_item: &[bool],
        _current: Option<Selection>,
        _step: isize,
    ) -> Option<Selection> {
        has_answer
            .then_some(Selection::Answer)
            .or_else(|| is_item.iter().position(|item| *item).map(Selection::Row))
    }
}

use std::cell::RefCell;

use catalog::{Available, Found};
use cmd_match::Match;
use jiff::{Timestamp, tz::TimeZone};
use tex_calc::{AnswerKind, Context, Locale};
use tex_index::{MatchKind, Query};
use results::Category;
use tex_mask::{GenOptions, Random};

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn random_u32() -> u32;
}

struct WebRandom;

impl Random for WebRandom {
    fn below(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return None;
        }
        let zone = (1u64 << 32) / u64::from(n) * u64::from(n);
        loop {
            let draw = u64::from(unsafe { random_u32() });
            if draw < zone {
                return u32::try_from(draw % u64::from(n)).ok();
            }
        }
    }
}

const OPTIONS: GenOptions = GenOptions {
    formatted: true,
    password_length: 16,
    password_symbols: true,
};

#[derive(Default)]
struct State {
    out: Vec<u8>,
    names: Vec<String>,
    clips: Vec<String>,
    made: Option<(gen_cmd::Key, Vec<String>)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len.max(1));
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

unsafe fn take(pointer: *mut u8, len: usize) -> String {
    let bytes = unsafe { Vec::from_raw_parts(pointer, len, len.max(1)) };
    String::from_utf8_lossy(&bytes).into_owned()
}

fn give(text: String) -> *const u8 {
    STATE.with_borrow_mut(|state| {
        state.out.clear();
        state
            .out
            .extend_from_slice(&(text.len() as u32).to_le_bytes());
        state.out.extend_from_slice(text.as_bytes());
        state.out.as_ptr()
    })
}

fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

/// The names the search looks at, one per line; hits refer to them by position.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn set_names(pointer: *mut u8, len: usize) {
    let names = unsafe { take(pointer, len) };
    STATE.with_borrow_mut(|state| state.names = names.lines().map(str::to_owned).collect());
}

/// The recent texts the mask commands work on, newest first, separated by U+001F.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn set_clips(pointer: *mut u8, len: usize) {
    let clips = unsafe { take(pointer, len) };
    STATE.with_borrow_mut(|state| {
        state.clips = clips
            .split('\u{1f}')
            .filter(|clip| !clip.is_empty())
            .map(str::to_owned)
            .take(mask_cmd::MAX_CLIPS)
            .collect();
    });
}

/// Forgets the generated values, so the same query draws new ones.
#[unsafe(no_mangle)]
pub extern "C" fn again() {
    STATE.with_borrow_mut(|state| state.made = None);
}

/// Where window command `index` puts a window in an area, as `[x, y, w, h]`, or `null`.
#[unsafe(no_mangle)]
pub extern "C" fn place(index: i32, w: i32, h: i32, current_w: i32, current_h: i32) -> *const u8 {
    let area = tex_platform::Rect { x: 0, y: 0, w, h };
    let current = tex_platform::Rect {
        x: 0,
        y: 0,
        w: current_w,
        h: current_h,
    };
    let target = window_cmd::Command::from_index(index)
        .and_then(|command| window_cmd::target(command, area, current));
    give(match target {
        Some(r) => format!("[{},{},{},{}]", r.x, r.y, r.w, r.h),
        None => "null".to_owned(),
    })
}

/// The window and system commands, in table order.
#[unsafe(no_mangle)]
pub extern "C" fn commands() -> *const u8 {
    let window = window_cmd::ALL.iter().map(|&command| {
        let (x, y, w, h) = window_cmd::fractions(command);
        format!(
            "{{\"pt\":{},\"en\":{},\"f\":[{x},{y},{w},{h}]}}",
            text(&command.title(false)),
            text(&command.title(true)),
        )
    });
    let system = sys_cmd::ALL.iter().map(|&command| {
        format!(
            "{{\"pt\":{},\"en\":{},\"confirms\":{}}}",
            text(&command.title(false)),
            text(&command.title(true)),
            command.confirms(),
        )
    });
    give(format!(
        "{{\"window\":{},\"system\":{}}}",
        list(window),
        list(system)
    ))
}

/// Everything the popup shows for a query, as JSON.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ask(
    query: *mut u8,
    query_len: usize,
    zone: *mut u8,
    zone_len: usize,
    now_ms: f64,
    english: bool,
    chosen: usize,
) -> *const u8 {
    let query = unsafe { take(query, query_len) };
    let zone = unsafe { take(zone, zone_len) };
    let answer = match mask_cmd::parse(&query) {
        Some(command) => panel(&command, english, chosen),
        None => plain(&query, &zone, now_ms, english),
    };
    give(answer)
}

fn card(expression: &str, result: &str, copy: &str, note: &str, extra: &str) -> String {
    format!(
        "{{\"expression\":{},\"result\":{},\"copy\":{},\"note\":{}{extra}}}",
        text(expression),
        text(result),
        text(copy),
        text(note),
    )
}

/// How many commands that did not match in full show beside other results, as in the app.
const PARTIAL_ROWS: usize = 3;

/// The commands of the groups the page shows, as the app finds and orders them. Beside `hits`,
/// the ones that did not match in full are limited, one from each group in turn.
fn commands_for(query: &cmd_match::Query, hits: bool) -> Vec<Found> {
    let available = Available {
        windows: true,
        system: Some(false),
        capture: false,
    };
    let mut groups = catalog::find(&[Category::System, Category::Window], query, available);
    if hits {
        let full = |found: &Found| found.commands.iter().filter(|c| c.1 == Match::Full).count();
        let mut kept: Vec<usize> = groups.iter().map(full).collect();
        let mut places = PARTIAL_ROWS;
        for _ in 0..PARTIAL_ROWS {
            for (found, kept) in groups.iter().zip(&mut kept) {
                if places > 0 && *kept < found.commands.len() {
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
    groups
}

fn plain(query: &str, zone: &str, now_ms: f64, english: bool) -> String {
    let answer = calculate(query, zone, now_ms, english);
    let typed = cmd_match::Query::new(query);
    let hits = STATE.with_borrow(|state| {
        let Some(query) = Query::parse(query) else {
            return Vec::new();
        };
        let mut scratch = String::new();
        let mut hits: Vec<(MatchKind, usize)> = state
            .names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                query
                    .matches(name.as_bytes(), &mut scratch)
                    .map(|kind| (kind, index))
            })
            .collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        hits.into_iter().map(|(_, index)| index.to_string()).collect()
    });
    let groups = typed
        .as_ref()
        .map_or_else(Vec::new, |typed| commands_for(typed, !hits.is_empty()));
    let rows = |group: Category| {
        let found = groups.iter().find(|found| found.group == group);
        let commands = found.map_or(&[][..], |found| &found.commands);
        list(
            commands
                .iter()
                .map(|(command, level)| format!("[{},{}]", command.index(), *level == Match::Full)),
        )
    };
    let order = groups.iter().map(|found| {
        text(if found.group == Category::System {
            "system"
        } else {
            "window"
        })
    });
    let typo = groups.iter().any(|found| found.best.level == Match::Typo);
    let sure = match (typed.as_ref(), groups.as_slice()) {
        (Some(typed), [found]) => {
            matches!(found.commands[..], [(command, Match::Start)] if command.begins_safely(typed))
        }
        _ => false,
    };
    format!(
        "{{\"kind\":\"search\",\"card\":{},\"system\":{},\"window\":{},\"order\":{},\"typo\":{typo},\"sure\":{sure},\"hits\":{}}}",
        answer.unwrap_or_else(|| "null".to_owned()),
        rows(Category::System),
        rows(Category::Window),
        list(order),
        list(hits),
    )
}

fn calculate(query: &str, zone: &str, now_ms: f64, english: bool) -> Option<String> {
    let zone = TimeZone::get(zone).unwrap_or(TimeZone::UTC);
    let now = Timestamp::from_millisecond(now_ms as i64).ok()?.to_zoned(zone);
    let locale = if english { Locale::En } else { Locale::Pt };
    let answer = tex_calc::evaluate(query, &Context { locale, now })?;
    let (note, extra) = match &answer.kind {
        AnswerKind::Date { weekday } => (String::new(), format!(",\"weekday\":{weekday}")),
        AnswerKind::Time {
            place,
            weekday,
            offset_minutes,
        } => (
            place.clone(),
            format!(",\"weekday\":{weekday},\"offset\":{offset_minutes}"),
        ),
        _ => (String::new(), String::new()),
    };
    Some(card(
        &answer.expression,
        &answer.result,
        &answer.copy,
        &note,
        &extra,
    ))
}

fn panel(command: &mask_cmd::Command, english: bool, chosen: usize) -> String {
    let rest = &command.rest;
    if command.kind == mask_cmd::Kind::Generate {
        let generators = tex_mask::compile_generators(&tex_mask::default_generators(english));
        let view = gen_cmd::view(command, &generators);
        let made = view.request.and_then(|request| {
            let values = STATE.with_borrow_mut(|state| {
                gen_cmd::values(
                    &mut state.made,
                    request,
                    &generators,
                    OPTIONS,
                    &mut WebRandom,
                )
            })?;
            Some(card(
                &gen_cmd::input(request, &generators),
                values.first()?,
                &gen_cmd::copy_text(&values),
                &generators[request.generator].name,
                &format!(",\"count\":{}", values.len()),
            ))
        });
        let suggestions = view.suggestions.iter().map(|&index| {
            let generator = &generators[index];
            format!(
                "{{\"name\":{},\"detail\":{},\"next\":{}}}",
                text(&generator.name),
                text(&gen_cmd::detail(generator, OPTIONS).unwrap_or_default()),
                text(&gen_cmd::complete(command, &generator.name)),
            )
        });
        return format!(
            "{{\"kind\":\"generate\",\"word\":{},\"rest\":{},\"card\":{},\"suggestions\":{},\"clips\":[]}}",
            text(&command.keyword),
            text(rest),
            made.unwrap_or_else(|| "null".to_owned()),
            list(suggestions),
        );
    }
    let masks = tex_mask::compile(&tex_mask::defaults());
    let sources = tex_mask::defaults();
    STATE.with_borrow(|state| {
        let view = mask_cmd::view(command, &masks, &state.clips, chosen);
        let made = view.outcome.as_ref().map(|outcome| {
            card(
                &mask_cmd::preview(&view.input, 40),
                &mask_cmd::preview(&outcome.output, 40),
                &outcome.output,
                &outcome.mask,
                &format!(",\"count\":{}", outcome.count),
            )
        });
        let suggestions = view.suggestions.iter().map(|&index| {
            let name = &masks[index].name;
            let detail = sources
                .iter()
                .find(|mask| &mask.name == name)
                .map_or("", |mask| mask.pattern.as_str());
            format!(
                "{{\"name\":{},\"detail\":{},\"next\":{}}}",
                text(name),
                text(detail),
                text(&mask_cmd::complete(command, &view, name)),
            )
        });
        let clips = if view.typed.is_empty() {
            list(state.clips.iter().map(|clip| text(&mask_cmd::preview(clip, 60))))
        } else {
            "[]".to_owned()
        };
        format!(
            "{{\"kind\":{},\"word\":{},\"rest\":{},\"card\":{},\"suggestions\":{},\"clips\":{}}}",
            if command.kind == mask_cmd::Kind::Clean {
                "\"clean\""
            } else {
                "\"format\""
            },
            text(&command.keyword),
            text(rest),
            made.unwrap_or_else(|| "null".to_owned()),
            list(suggestions),
            clips,
        )
    })
}
