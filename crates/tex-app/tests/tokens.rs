use std::fs;
use std::path::Path;

const THEME_FILES: &[&str] = &["theme.slint", "artwork.slint"];

fn slint_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            slint_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "slint") {
            out.push(path);
        }
    }
}

fn color_literals(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    for (start, _) in source.match_indices('#') {
        let digits = bytes[start + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        let next = bytes.get(start + 1 + digits).copied().unwrap_or(b' ');
        if matches!(digits, 3 | 4 | 6 | 8) && !next.is_ascii_alphanumeric() {
            found.push(source[start..start + 1 + digits].to_string());
        }
    }
    found
}

#[test]
fn screens_take_colors_only_from_tokens() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap();
        if THEME_FILES.contains(&name) {
            continue;
        }
        let literals = color_literals(&fs::read_to_string(&file).unwrap());
        assert!(
            literals.is_empty(),
            "{name} has color literals: {literals:?}"
        );
    }
}

#[test]
fn finds_color_literals() {
    assert_eq!(color_literals("a: #2e9e3f; b: #fff;"), ["#2e9e3f", "#fff"]);
    assert!(color_literals("// see #12 and #section").is_empty());
}

/// The value of every `font-size:` that is written with a number of pixels.
fn font_size_literals(source: &str) -> Vec<String> {
    let source = without_comments(source);
    let mut found = Vec::new();
    for (start, _) in source.match_indices("font-size:") {
        let rest = &source[start + "font-size:".len()..];
        let value = rest[..rest.find(';').unwrap_or(rest.len())].trim();
        let has_pixels = value
            .match_indices("px")
            .any(|(at, _)| value[..at].ends_with(|c: char| c.is_ascii_digit()));
        if has_pixels {
            found.push(value.to_string());
        }
    }
    found
}

#[test]
fn screens_take_text_sizes_only_from_tokens() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap();
        if THEME_FILES.contains(&name) {
            continue;
        }
        let literals = font_size_literals(&fs::read_to_string(&file).unwrap());
        assert!(
            literals.is_empty(),
            "{name} has text sizes outside the tokens: {literals:?}"
        );
    }
}

#[test]
fn finds_text_size_literals() {
    assert_eq!(
        font_size_literals("a { font-size: 12px; } b { font-size: Tokens.size-label - 2px; }"),
        ["12px", "Tokens.size-label - 2px"]
    );
    assert!(font_size_literals("font-size: Tokens.size-label; // font-size: 9px;").is_empty());
}

fn without_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| line.find("//").map_or(line, |at| &line[..at]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `duration:` expression of every `animate <properties> { ... }` block.
fn animation_durations(source: &str) -> Vec<String> {
    let source = without_comments(source);
    let mut found = Vec::new();
    for (start, _) in source.match_indices("animate ") {
        let before = source[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        let rest = &source[start + "animate ".len()..];
        let Some(open) = rest.find('{') else { continue };
        if rest[..open].contains(';') || rest[..open].contains(':') {
            continue;
        }
        let Some(close) = rest[open..].find('}') else {
            continue;
        };
        let block = &rest[open + 1..open + close];
        let duration = block.find("duration:").map(|at| {
            let expr = &block[at + "duration:".len()..];
            expr[..expr.find(';').unwrap_or(expr.len())]
                .trim()
                .to_string()
        });
        found.push(duration.unwrap_or_default());
    }
    found
}

/// Whether a duration is written with the motion tokens, alone or against `0ms` in a conditional.
fn uses_motion_tokens(expr: &str) -> bool {
    let rest = expr
        .replace("Tokens.motion-fast", " ")
        .replace("Tokens.motion", " ");
    if rest.len() == expr.len() {
        return false;
    }
    let bytes = rest.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let previous = index.checked_sub(1).map(|at| bytes[at]);
        let starts_number = bytes[index].is_ascii_digit()
            && !previous.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !starts_number {
            index += 1;
            continue;
        }
        let digits_end = index
            + bytes[index..]
                .iter()
                .take_while(|b| b.is_ascii_digit() || **b == b'.')
                .count();
        let suffix_end = digits_end
            + bytes[digits_end..]
                .iter()
                .take_while(|b| b.is_ascii_alphabetic())
                .count();
        let literal = &rest[index..suffix_end];
        if matches!(&rest[digits_end..suffix_end], "ms" | "s") && literal != "0ms" {
            return false;
        }
        index = suffix_end.max(index + 1);
    }
    true
}

#[test]
fn animations_take_their_durations_from_the_motion_tokens() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap();
        for duration in animation_durations(&fs::read_to_string(&file).unwrap()) {
            assert!(
                uses_motion_tokens(&duration),
                "{name} animates with `{duration}`, use Tokens.motion or Tokens.motion-fast (or a conditional with 0ms)"
            );
        }
    }
}

#[test]
fn nothing_animates_in_a_loop() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap();
        let source = without_comments(&fs::read_to_string(&file).unwrap());
        let looping = source.match_indices("iteration-count").any(|(at, _)| {
            source[at..]
                .split(';')
                .next()
                .is_some_and(|rule| rule.contains("-1"))
        });
        assert!(!looping, "{name} has an animation with iteration-count: -1");
    }
}

#[test]
fn finds_animation_durations_and_checks_them() {
    let source = "// animate x { duration: 5ms; }\nanimate x { duration: 120ms; }\n\
        animate y, opacity {\n  duration: root.fast ? Tokens.motion-fast : 0ms;\n  easing: linear;\n}\n\
        in property <bool> animate;\nanimate: true;\nanimate width { easing: linear; }";
    let durations = animation_durations(source);
    assert_eq!(
        durations,
        ["120ms", "root.fast ? Tokens.motion-fast : 0ms", ""]
    );
    assert!(!uses_motion_tokens("120ms"));
    assert!(!uses_motion_tokens(""));
    assert!(!uses_motion_tokens("0ms"));
    assert!(uses_motion_tokens("Tokens.motion"));
    assert!(uses_motion_tokens("Tokens.motion-fast"));
    assert!(uses_motion_tokens(
        "root.items.length > 1 ? Tokens.motion : 0ms"
    ));
    assert!(!uses_motion_tokens("root.fast ? Tokens.motion : 80ms"));
    assert!(!uses_motion_tokens("root.fast ? Tokens.motion-fast : 0.5s"));
}
