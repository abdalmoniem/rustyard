use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Included {
    pub starts: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    pub unknown: BTreeSet<PathBuf>,
}

pub fn included(root: &Path, paths: &[PathBuf]) -> Included {
    let mut found = Included::default();
    let mut open: Vec<(PathBuf, PathBuf)> = paths
        .iter()
        .filter(|p| is_rust(p))
        .map(|p| (p.clone(), p.clone()))
        .collect();
    while let Some((file, start)) = open.pop() {
        let Ok(bytes) = std::fs::read(root.join(&file)) else {
            continue;
        };
        for target in targets(&String::from_utf8_lossy(&bytes)) {
            let named: Vec<&PathBuf> = paths.iter().filter(|p| names(&target, p)).collect();
            if named.is_empty() {
                found.unknown.insert(file.clone());
            }
            for to in named.into_iter().filter(|p| !is_rust(p)) {
                if found.starts.entry(to.clone()).or_default().insert(start.clone()) {
                    open.push((to.clone(), start.clone()));
                }
            }
        }
    }
    found
}

fn is_rust(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rs"))
}

fn names(target: &str, path: &Path) -> bool {
    let target = target.replace('\\', "/");
    let wanted: PathBuf = Path::new(&target)
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .collect();
    wanted.file_name().is_some() && path.ends_with(wanted)
}

fn targets(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("include") {
        let Some(rest) = text[at + "include".len()..].trim_start().strip_prefix('!') else {
            continue;
        };
        if !ends_a_word(&text[..at]) && !in_comment(text, at) {
            found.extend(included_path(rest.trim_start()));
        }
    }
    for (at, _) in text.match_indices('#') {
        let rest = text[at + 1..].trim_start();
        if rest.starts_with('[') && !in_comment(text, at) {
            found.extend(attribute_paths(rest));
        }
    }
    found
}

fn ends_a_word(before: &str) -> bool {
    before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
}

fn in_comment(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    text[line..at].trim_start().starts_with("//")
}

fn group(text: &str) -> &str {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '(' | '[' | '{' if !quoted => depth += 1,
            ')' | ']' | '}' if !quoted => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &text[..=i];
                }
            }
            _ => {}
        }
    }
    text
}

// EXTERNAL: a build script writes its files to OUT_DIR, and the variables a crate reads other than this one are its build script's too.
const CRATE_FOLDER: &str = "CARGO_MANIFEST_DIR";

fn included_path(call: &str) -> Option<String> {
    if !call.starts_with(['(', '[', '{']) {
        return None;
    }
    let (variables, parts): (Vec<Literal>, Vec<Literal>) = literals(group(call))
        .into_iter()
        .partition(|l| l.caller.ends_with("env!"));
    variables
        .iter()
        .all(|v| v.text == CRATE_FOLDER)
        .then(|| parts.iter().map(|l| l.text).collect())
}

fn attribute_paths(attribute: &str) -> Vec<String> {
    let inside = attribute.trim_start_matches('[').trim_start();
    if !inside.starts_with("path") && !inside.starts_with("cfg_attr") {
        return Vec::new();
    }
    literals(group(attribute))
        .into_iter()
        .filter(|l| l.caller.is_empty() || l.caller.ends_with("cfg_attr"))
        .filter(|l| {
            let key = l.before.strip_suffix('=').map(str::trim_end);
            key.and_then(|k| k.strip_suffix("path"))
                .is_some_and(|k| !ends_a_word(k))
        })
        .map(|l| l.text.to_string())
        .collect()
}

struct Literal<'a> {
    text: &'a str,
    before: &'a str,
    caller: &'a str,
}

fn literals(text: &str) -> Vec<Literal<'_>> {
    let mut found = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut start = None;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        match (start, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(from), '"') => {
                found.push(Literal {
                    text: &text[from + 1..i],
                    before: text[..from].trim_end_matches(['r', '#']).trim_end(),
                    caller: open.last().map_or("", |at| text[..*at].trim_end()),
                });
                start = None;
            }
            (Some(_), _) => {}
            (None, '"') => start = Some(i),
            (None, '(' | '[' | '{') => open.push(i),
            (None, ')' | ']' | '}') => {
                open.pop();
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_a_source_file_includes_are_found_however_it_is_written() {
        for (text, wanted) in [
            ("include!(\"payload.inc\");", "payload.inc"),
            ("std::include ! { \"../a/payload.inc\" }", "../a/payload.inc"),
            ("include![r#\"payload.inc\"#];", "payload.inc"),
            (
                "include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/data/\", \"x.inc\"));",
                "/data/x.inc",
            ),
            ("#[path = \"unix.txt\"]\nmod unix;", "unix.txt"),
            (
                "#[cfg_attr(target_os = \"linux\", path = \"linux.txt\")] mod os;",
                "linux.txt",
            ),
            (
                "#[cfg_attr(all(unix, x = \"(\"), path = \"odd.txt\")] mod os;",
                "odd.txt",
            ),
            ("macro_rules! m { ($f:literal) => { include!($f); } }", ""),
        ] {
            assert_eq!(targets(text), [wanted], "{text}");
        }
        for text in [
            "include!(concat!(env!(\"OUT_DIR\"), \"/bindings.rs\"));",
            "// include!(\"payload.inc\")",
            "include_str!(\"a.txt\"); my_include!(\"a.txt\");",
            "#[template(path = \"index.txt\")]",
            "#[cfg_attr(feature = \"docs\", utoipa::path(get, path = \"/pets\"))]",
            "#[arg(long, default_value = \"x\")]",
            "let path = \"README.md\"; // the include file",
        ] {
            assert_eq!(targets(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn a_path_names_a_file_by_its_last_parts() {
        assert!(names("../a/x.inc", Path::new("src/a/x.inc")));
        assert!(names("..\\\\a\\\\x.inc", Path::new("src/a/x.inc")));
        assert!(!names("b/x.inc", Path::new("src/a/x.inc")));
        assert!(!names("", Path::new("src/a/x.inc")));
    }
}
