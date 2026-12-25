use std::collections::BTreeSet;
use std::path::Path;
use toml::{Table, Value};

pub(super) fn incumbents_added(base: &Path, head: &Path, apps: &[&str]) -> Result<(), Vec<String>> {
    let found = compare(base, head, apps).unwrap_or_else(|e| vec![e]);
    if found.is_empty() {
        eprintln!("incumbents.toml only adds programs the submitted apps replace.");
        return Ok(());
    }
    eprintln!("incumbents.toml needs a maintainer: {}.", found.join("; "));
    Err(Vec::new())
}

fn compare(base: &Path, head: &Path, apps: &[&str]) -> Result<Vec<String>, String> {
    let apps = apps.iter().map(|p| read(Path::new(p))).collect::<Result<Vec<_>, _>>()?;
    problems(read(base)?, read(head)?, &apps)
}

fn read(path: &Path) -> Result<Table, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse(text: &str) -> Result<Table, String> {
    text.parse().map_err(|e: toml::de::Error| e.message().to_string())
}

fn problems(mut base: Table, mut head: Table, apps: &[Table]) -> Result<Vec<String>, String> {
    let before = base.remove("incumbent");
    let after = head.remove("incumbent");
    if base != head {
        return Ok(vec!["it changes more than the [[incumbent]] list".to_string()]);
    }
    let before = programs(before.as_ref(), "main")?;
    let after = programs(after.as_ref(), "the pull request")?;
    let named = named_by(apps)?;
    let mut found = Vec::new();
    for (id, program) in &before {
        match find(&after, *id) {
            None => found.push(format!("it removes `{}`", shown(*id))),
            Some(now) if now != *program => found.push(format!("it changes `{}`", shown(*id))),
            Some(_) => {}
        }
    }
    for (id, _) in &after {
        if find(&before, *id).is_none() && !named.contains(id) {
            found.push(format!(
                "it adds `{}`, which no submitted app names in alternatives_to",
                shown(*id)
            ));
        }
    }
    Ok(found)
}

type Program<'a> = (Option<&'a str>, &'a Table);

fn find<'a>(programs: &[Program<'a>], id: Option<&str>) -> Option<&'a Table> {
    programs.iter().find(|p| p.0 == id).map(|p| p.1)
}

fn shown(id: Option<&str>) -> &str {
    id.unwrap_or("None")
}

fn programs<'a>(list: Option<&'a Value>, label: &str) -> Result<Vec<Program<'a>>, String> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    let mut programs = Vec::new();
    for program in tables(list, "incumbent")? {
        let id = text(program, "id")?;
        if !seen.insert(id) {
            duplicates.insert(shown(id));
        }
        programs.push((id, program));
    }
    if duplicates.is_empty() {
        return Ok(programs);
    }
    let duplicates: Vec<_> = duplicates.into_iter().collect();
    Err(format!("{label} lists {} more than once", duplicates.join(", ")))
}

fn named_by(apps: &[Table]) -> Result<BTreeSet<Option<&str>>, String> {
    let mut names = BTreeSet::new();
    for app in apps {
        let Some(list) = app.get("alternatives_to") else {
            continue;
        };
        for alternative in list.as_array().ok_or("`alternatives_to` is not a list")? {
            names.insert(match alternative {
                Value::String(name) => Some(name.as_str()),
                Value::Table(detailed) => text(detailed, "name")?,
                _ => return Err("`alternatives_to` has an entry that is not a name".into()),
            });
        }
    }
    Ok(names)
}

fn tables<'a>(value: Option<&'a Value>, key: &str) -> Result<Vec<&'a Table>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|list| list.iter().map(Value::as_table).collect())
        .ok_or_else(|| format!("`{key}` is not a list of tables"))
}

fn text<'a>(table: &'a Table, key: &str) -> Result<Option<&'a str>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("`{key}` is not text")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "[[incumbent]]\nid = \"grep\"\nname = \"grep\"\n";

    fn check(head: &str, apps: &[&str]) -> Result<Vec<String>, String> {
        let apps = apps.iter().map(|a| parse(a)).collect::<Result<Vec<_>, _>>()?;
        problems(parse(BASE)?, parse(head)?, &apps)
    }

    #[test]
    fn a_program_a_submitted_app_names_may_be_added() {
        let head = format!("{BASE}[[incumbent]]\nid = \"jq\"\nname = \"jq\"\n");
        assert_eq!(check(&head, &["alternatives_to = [{ name = \"jq\" }]"]), Ok(vec![]));
        assert_eq!(
            check(&head, &["alternatives_to = [{ name = \"sed\" }]"]),
            Ok(vec![
                "it adds `jq`, which no submitted app names in alternatives_to".into()
            ])
        );
    }

    #[test]
    fn a_plain_name_in_alternatives_to_counts() {
        let head = format!("{BASE}[[incumbent]]\nid = \"jq\"\nname = \"jq\"\n");
        assert_eq!(
            check(&head, &["alternatives_to = [\"grep\", \"jq\", { name = \"sed\" }]"]),
            Ok(vec![])
        );
        assert!(check(&head, &["alternatives_to = [1]"]).is_err());
        assert!(check(&head, &["alternatives_to = \"jq\""]).is_err());
    }

    #[test]
    fn what_main_lists_stays() {
        assert_eq!(check("", &[]), Ok(vec!["it removes `grep`".into()]));
        assert_eq!(
            check(&BASE.replace("name = \"grep\"", "name = \"rg\""), &[]),
            Ok(vec!["it changes `grep`".into()])
        );
        assert_eq!(
            check(&format!("version = 2\n{BASE}"), &[]),
            Ok(vec!["it changes more than the [[incumbent]] list".into()])
        );
    }

    #[test]
    fn a_duplicate_or_broken_file_is_an_error() {
        let twice = check(&format!("{BASE}{BASE}"), &[]).unwrap_err();
        assert_eq!(twice, "the pull request lists grep more than once");
        assert!(check("[[incumbent", &[]).is_err());
        assert!(check("incumbent = [1]", &[]).is_err());
    }
}
