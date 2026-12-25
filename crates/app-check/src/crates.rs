use crate::download::{self, Folder, Purpose};
use crate::{App, File, read_json};
use regex::bytes::Regex;
use rustyard_core::manifest::is_valid_id;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

const CRATE_PATH: &str = r"(?-u)(?:/cargo/registry/[0-9a-f]+)?[/\\][A-Za-z0-9_][A-Za-z0-9_-]*-[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?(?:\+[0-9A-Za-z.]+)?[/\\]src[/\\]";

pub fn list_all(review: &str, out: &Path) -> Result<(), String> {
    let crate_path = Regex::new(CRATE_PATH).map_err(|e| e.to_string())?;
    let work = Folder::new("crates")?;
    for app in read_json::<Vec<App>>(review)?.iter().filter(|a| is_valid_id(&a.id)) {
        let reports = out.join(&app.id);
        std::fs::create_dir_all(&reports).map_err(|e| format!("{}: {e}", reports.display()))?;
        for (i, file) in app.target.iter().flat_map(|t| &t.files).enumerate() {
            let number = i + 1;
            let dir = work.0.join(&app.id).join(number.to_string());
            let paths = crate_paths(file, &dir, &crate_path);
            let _ = std::fs::remove_dir_all(&dir);
            let report = reports.join(format!("{number}.txt"));
            write_report(&report, &file.name, paths).map_err(|e| format!("{}: {e}", report.display()))?;
        }
    }
    Ok(())
}

fn crate_paths(file: &File, dir: &Path, crate_path: &Regex) -> Option<BTreeSet<Vec<u8>>> {
    let unpacked = dir.join("unpacked");
    let archive = dir.join("download");
    std::fs::create_dir_all(&unpacked).ok()?;
    download::fetch(file, &archive).ok()?;
    let _ = download::unpack(&file.name, &archive, &unpacked, Purpose::Read);
    let files = download::files(&unpacked);
    if files.is_empty() {
        return None;
    }
    let mut paths = BTreeSet::new();
    for file in files {
        find(&file, crate_path, &mut paths);
    }
    Some(paths)
}

fn find(file: &Path, crate_path: &Regex, paths: &mut BTreeSet<Vec<u8>>) {
    let Ok(file) = std::fs::File::open(file) else { return };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        for found in crate_path.find_iter(&line) {
            if !paths.contains(found.as_bytes()) {
                paths.insert(found.as_bytes().to_vec());
            }
        }
        line.clear();
    }
}

fn write_report(report: &Path, name: &str, paths: Option<BTreeSet<Vec<u8>>>) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(report)?);
    writeln!(out, "{}", name.replace('\n', " "))?;
    for path in paths.unwrap_or_else(|| [b"unread".to_vec()].into()) {
        out.write_all(&path)?;
        out.write_all(b"\n")?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_paths_are_found_in_a_program() {
        let text = b"\0\xff/home/me/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/serde-1.0.219/src/lib.rs\0\
            C:\\x\\h2-0.4.10-alpha.1+b.2\\src\\a.rs/cargo/registry/25cd/gimli-0.34.0/src/x /src/ /foo-1.2/src/ /a-1.2.3\n/src/";
        let found: Vec<_> = Regex::new(CRATE_PATH)
            .unwrap()
            .find_iter(text)
            .map(|m| String::from_utf8_lossy(m.as_bytes()).into_owned())
            .collect();
        assert_eq!(
            found,
            [
                "/serde-1.0.219/src/",
                "\\h2-0.4.10-alpha.1+b.2\\src\\",
                "/cargo/registry/25cd/gimli-0.34.0/src/"
            ]
        );
    }
}
