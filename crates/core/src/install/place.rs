use super::*;
use crate::pkgmgr::Streams;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;

pub(crate) fn make_executable(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(_path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

pub(super) fn move_path(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if rename_patiently(from, to).is_ok() {
        return Ok(());
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let copy = to.with_file_name(format!(".{name}.new-{}", std::process::id()));
    remove_path(&copy)?;
    let copied = copy_recursive(from, &copy).and_then(|()| Ok(rename_patiently(&copy, to)?));
    if copied.is_err() {
        let _ = remove_path(&copy);
    }
    copied?;
    let _ = remove_path(from);
    Ok(())
}

// EXTERNAL: Windows refuses to rename an open file or a folder with one in it, and virus
// scanners open new files for a moment.
pub(crate) fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    let mut wait = std::time::Duration::from_millis(40);
    loop {
        match fs::rename(from, to) {
            Err(e)
                if cfg!(windows)
                    && wait.as_millis() < 1000
                    && (e.kind() == std::io::ErrorKind::PermissionDenied
                        || e.raw_os_error() == Some(SHARING_VIOLATION)) =>
            {
                std::thread::sleep(wait);
                wait *= 2;
            }
            done => return done,
        }
    }
}

pub(super) fn copy_recursive(from: &Path, to: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_recursive(&e.path(), &to.join(e.file_name()))?;
        }
    } else if meta.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
    } else {
        fs::copy(from, to)?;
    }
    Ok(())
}

pub(super) fn remove_path(p: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub(super) fn clear_left_behind(dir: Option<&Path>, prefix: &str) {
    for e in dir.and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let name = e.file_name();
        let number = name.to_str().and_then(|n| n.strip_prefix(prefix));
        if number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            let _ = remove_path(&e.path());
        }
    }
}

pub(super) fn aside_prefix(dst: &Path) -> String {
    format!(".{}.old-", dst.file_name().unwrap_or_default().to_string_lossy())
}

pub(super) fn still_ours(r: &Receipt, link: &Path, app_dir: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(link) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return fs::read_link(link).is_ok_and(|to| to.starts_with(app_dir));
    }
    if link.extension().is_some_and(|x| x == "cmd") {
        let (named, found) = launcher_starts(link, app_dir);
        return meta.is_file()
            && fs::read_to_string(link)
                .is_ok_and(|t| t.starts_with(&named) || found.is_some_and(|f| t.starts_with(&f)));
    }
    let name = link.file_name().unwrap_or_default().to_string_lossy();
    if let Some(sha) = r.copies.get(name.as_ref()) {
        return net::sha256_file(link).is_ok_and(|now| now == *sha);
    }
    // EXTERNAL: receipts written by Rustyard before 0.3.5 have no hash of the copy.
    let mut stack = vec![app_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else if Some(e.file_name().as_os_str()) == link.file_name()
                && m.len() == meta.len()
                && net::sha256_file(&e.path()).ok() == net::sha256_file(link).ok()
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn own_files(r: &Receipt, paths: &Paths) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let app_dir = paths.apps.join(&r.id);
    r.executables.iter().chain(&r.files).cloned().partition(|p| {
        let replaced = r.executables.contains(p) && fs::symlink_metadata(p).is_ok() && !still_ours(r, p, &app_dir);
        paths.is_managed(p) && !paths.reached_through_link(p) && !replaced
    })
}

pub(super) fn swap_into(src: &Path, dst: &Path) -> Result<()> {
    let prefix = aside_prefix(dst);
    clear_left_behind(dst.parent(), &prefix);
    let aside = dst.with_file_name(format!("{prefix}{}", std::process::id()));
    let had_old = fs::symlink_metadata(dst).is_ok();
    if had_old {
        fs::rename(dst, &aside).map_err(|e| {
            Error::new(format!(
                "cannot replace {} (is it running? close it and try again): {e}",
                dst.display()
            ))
        })?;
    }
    if let Err(e) = move_path(src, dst) {
        if had_old {
            rename_patiently(&aside, dst).map_err(|undo| {
                Error::new(format!(
                    "{e}. The version you had could not be put back ({undo}); it is in {}",
                    aside.display()
                ))
            })?;
        }
        return Err(e);
    }
    if had_old {
        // EXTERNAL: Windows cannot delete a program that is running.
        let _ = remove_path(&aside);
    }
    Ok(())
}

pub(super) fn depth(p: &Path) -> usize {
    p.components().count()
}

fn named_like_a_program(path: &Path, os: Os) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.contains("uninstall") || (os == Os::Macos && path.to_string_lossy().contains(".app/")) {
        return false;
    }
    match os {
        Os::Windows => name.ends_with(".exe"),
        _ => {
            ![
                ".so", ".dylib", ".sh", ".bash", ".zsh", ".fish", ".ps1", ".py", ".txt", ".md", ".o", ".node", ".class",
            ]
            .iter()
            .any(|x| name.ends_with(x))
                && !name.contains(".so.")
        }
    }
}

#[derive(PartialEq)]
enum Content {
    Native,
    Script,
    Other,
}

fn content_of(path: &Path) -> Content {
    let mut start = [0; 4];
    if fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_err() {
        return Content::Other;
    }
    match start {
        [0x7f, b'E', b'L', b'F']
        | [0xfe, 0xed, 0xfa, 0xce | 0xcf]
        | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
        | [0xca, 0xfe, 0xba, 0xbe] => Content::Native,
        [b'#', b'!', ..] => Content::Script,
        _ => Content::Other,
    }
}

pub(super) fn program_stem(p: &Path) -> String {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    [".exe", ".EXE", ".AppImage"]
        .iter()
        .find_map(|x| n.strip_suffix(x))
        .unwrap_or(&n)
        .to_string()
}

fn is_platform_word(word: &str) -> bool {
    const WORDS: [&str; 31] = [
        "x86",
        "x64",
        "amd64",
        "i686",
        "i386",
        "aarch64",
        "arm64",
        "armv7",
        "arm",
        "apple",
        "darwin",
        "macos",
        "mac",
        "osx",
        "intel",
        "silicon",
        "universal",
        "universal2",
        "unknown",
        "linux",
        "linux64",
        "lnx",
        "pc",
        "windows",
        "win",
        "win32",
        "win64",
        "msvc",
        "gnu",
        "musl",
        "static",
    ];
    WORDS.contains(&word) || word.trim_start_matches('v').bytes().all(|b| b.is_ascii_digit())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Likeness {
    Exact,
    OtherCase,
    WithPlatform,
}

fn likeness(stem: &str, wanted: &str) -> Option<Likeness> {
    if stem == wanted {
        return Some(Likeness::Exact);
    }
    let (stem, wanted) = (stem.to_lowercase(), wanted.to_lowercase());
    let rest = stem.strip_prefix(&wanted)?;
    if rest.is_empty() {
        return Some(Likeness::OtherCase);
    }
    let separator = |c: char| "-_.+".contains(c);
    (rest.starts_with(separator) && rest.split(separator).all(is_platform_word)).then_some(Likeness::WithPlatform)
}

#[derive(Debug, PartialEq)]
pub(super) struct Program {
    pub(super) path: PathBuf,
    pub(super) name: String,
}

pub(super) fn find_executables(app: &App, files: &[Extracted], content: &Path, os: Os) -> Vec<Program> {
    let mut cands: Vec<&Extracted> = files.iter().filter(|e| depth(&e.path) <= 4).collect();
    cands.sort_by_key(|e| (depth(&e.path), e.path.clone()));
    let mut out: Vec<Program> = Vec::new();
    if !app.manifest.binaries.is_empty() {
        for name in &app.manifest.binaries {
            let best = cands
                .iter()
                .filter(|e| !out.iter().any(|p| p.path == e.path))
                .filter_map(|e| Some((likeness(&program_stem(&e.path), name)?, e)))
                .filter(|(l, e)| os != Os::Windows && *l == Likeness::Exact || named_like_a_program(&e.path, os))
                .min_by_key(|(l, _)| *l);
            if let Some((_, e)) = best {
                out.push(Program {
                    path: e.path.clone(),
                    name: name.clone(),
                });
            }
        }
        return out;
    }
    cands.retain(|e| named_like_a_program(&e.path, os));
    if os != Os::Windows {
        let contents: Vec<Content> = cands.iter().map(|e| content_of(&content.join(&e.path))).collect();
        let pick = |wanted: &dyn Fn(&Extracted, &Content) -> bool| -> Vec<&Extracted> {
            let both = cands.iter().zip(&contents);
            both.filter(|(e, c)| wanted(e, c)).map(|(e, _)| *e).collect()
        };
        let mut found = pick(&|e, c| e.executable && *c != Content::Other);
        if found.is_empty() {
            found = pick(&|_, c| *c == Content::Native);
        }
        if found.is_empty() {
            found = pick(&|e, _| e.executable);
        }
        cands = found;
    }
    for e in cands {
        let stem = program_stem(&e.path);
        if out.iter().any(|p| program_stem(&p.path) == stem) {
            continue;
        }
        let file_name = e.path.file_name().unwrap_or_default().to_string_lossy();
        out.push(Program {
            path: e.path.clone(),
            name: if os == Os::Windows {
                stem
            } else {
                file_name.into_owned()
            },
        });
    }
    out
}

pub(super) fn open_nested(
    content: PathBuf,
    files: Vec<Extracted>,
    inner: PathBuf,
) -> Result<(PathBuf, Vec<Extracted>)> {
    let [only] = files.as_slice() else {
        return Ok((content, files));
    };
    let name = only.path.file_name().unwrap_or_default().to_string_lossy();
    let Some(format) = Format::detect(&name).filter(|f| f.is_archive()) else {
        return Ok((content, files));
    };
    let files = archive::extract(&content.join(&only.path), format, &inner)?;
    Ok((inner, files))
}

pub(super) fn keep_old_files(paths: &Paths, r: &mut Receipt) {
    recover(paths, &r.id);
    let Some(old) = receipts::load(paths, &r.id) else {
        return;
    };
    for p in own_files(&old, paths).0 {
        if fs::symlink_metadata(&p).is_err() || r.files.contains(&p) {
            continue;
        }
        if old.executables.contains(&p) {
            r.executables.push(p);
        } else {
            r.files.push(p);
        }
    }
    r.copies = old.copies;
}

pub(super) fn take_turn(paths: &Paths) -> Option<fs::File> {
    fs::create_dir_all(&paths.data).ok()?;
    let mut options = fs::OpenOptions::new();
    let file = options
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths.data.join("install.lock"))
        .ok()?;
    file.lock().ok()?;
    Some(file)
}

fn launcher_starts(link: &Path, dir: &Path) -> (String, Option<String>) {
    let beside = link
        .parent()
        .and_then(Path::parent)
        .and_then(|data| dir.strip_prefix(data).ok());
    let found = beside.map(|p| {
        format!(
            "@echo off\r\nsetlocal\r\ncall :find\r\n\"%RUSTYARD_BIN%..\\{}",
            p.display()
        )
    });
    (format!("@echo off\r\n\"{}", dir.display()), found)
}

#[cfg(not(unix))]
fn launcher(link: &Path, target: &Path) -> String {
    match launcher_starts(link, target) {
        (_, Some(found)) if !link.to_string_lossy().is_ascii() => {
            format!("{found}\" %*\r\nexit /b %errorlevel%\r\n:find\r\nset \"RUSTYARD_BIN=%~dp0\"\r\nexit /b\r\n")
        }
        (named, _) => format!("{named}\" %*\r\n"),
    }
}

pub(super) fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    let is_bundle = |p: &PathBuf| p.extension().is_some_and(|x| x == "app");
    let top = folders_in(dir)?;
    if let Some(bundle) = top.iter().find(|p| is_bundle(p)) {
        return Some(bundle.clone());
    }
    for folder in top.iter().rev() {
        if let Some(bundle) = folders_in(folder)?.into_iter().find(is_bundle) {
            return Some(bundle);
        }
    }
    None
}

// EXTERNAL: disk images carry a link to /Applications.
fn folders_in(dir: &Path) -> Option<Vec<PathBuf>> {
    let entries = fs::read_dir(dir).ok()?.flatten();
    Some(
        entries
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect(),
    )
}

// EXTERNAL: a Windows program looks for its DLLs and resources in the folder its .exe is in.
pub(super) fn is_standalone_exe(exe: &Path) -> bool {
    let Some(Ok(entries)) = exe.parent().map(fs::read_dir) else {
        return false;
    };
    entries.flatten().all(|e| {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if p.is_dir() {
            return matches!(
                name.as_str(),
                "doc" | "docs" | "man" | "complete" | "completion" | "completions" | "autocomplete" | "contrib"
            );
        }
        let ext = p
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        matches!(
            ext.as_str(),
            "exe" | "md" | "txt" | "pdf" | "html" | "1" | "bash" | "fish" | "zsh" | "ps1" | "elv"
        ) || [
            "license",
            "licence",
            "copying",
            "readme",
            "unlicense",
            "changelog",
            "authors",
        ]
        .iter()
        .any(|n| name.starts_with(n))
    })
}

pub(super) fn place(
    app: &App,
    host: &Host,
    paths: &Paths,
    content: &Path,
    files: &[Extracted],
    mut r: Receipt,
) -> Result<Receipt> {
    recover(paths, &r.id);
    let old = receipts::load(paths, &r.id);
    let owned = |p: &Path| {
        old.as_ref()
            .is_some_and(|o| o.files.iter().chain(&o.executables).any(|f| f == p))
    };
    let os = host.platform.os;
    let stale: Vec<PathBuf> = old.iter().flat_map(|o| own_files(o, paths).0).collect();

    if os == Os::Macos
        && let Some(bundle) = find_app_bundle(content)
    {
        let target = paths.mac_apps.join(bundle.file_name().unwrap_or_default());
        if target.exists() && !owned(&target) {
            bail!(
                "{} already exists and was not installed by Rustyard. Remove it first, or keep using it.",
                target.display()
            );
        }
        r.files = vec![target.clone()];
        r.launch = Some(target.clone());
        r.gui = true;
        let plist = Path::new("Contents").join("Info.plist");
        if let Ok(sha) = net::sha256_file(&bundle.join(&plist)) {
            begin(paths, &r, old.as_ref(), &stale, (target.join(&plist), sha))?;
        }
        fs::create_dir_all(&paths.mac_apps)?;
        swap_into(&bundle, &target)?;
        remove_stale(&stale, &r);
        return Ok(r);
    }

    let exes = find_executables(app, files, content, os);
    if exes.is_empty() {
        bail!(
            "Rustyard could not find {}'s program in the download, so nothing was installed.",
            app.manifest.name
        );
    }
    let target = paths.apps.join(&r.id);
    if target.exists() && !owned(&target) {
        bail!(
            "{} exists but is not recorded as Rustyard's; remove it and try again.",
            target.display()
        );
    }
    let mut links = Vec::new();
    for Program { path: exe, name } in &exes {
        let link = paths.bin.join(match exe.extension() {
            _ if os != Os::Windows => name.clone(),
            Some(ext) if is_standalone_exe(&content.join(exe)) => format!("{name}.{}", ext.to_string_lossy()),
            _ => format!("{name}.cmd"),
        });
        if fs::symlink_metadata(&link).is_ok()
            && owned(&link)
            && old.as_ref().is_some_and(|o| !still_ours(o, &link, &target))
        {
            bail!(
                "{} was changed after Rustyard installed it, so Rustyard will not overwrite it. Move it away and try again.",
                link.display()
            );
        }
        if fs::symlink_metadata(&link).is_ok() && !owned(&link) {
            bail!(
                "{} already exists and was not installed by Rustyard, so Rustyard will not overwrite it.",
                link.display()
            );
        }
        links.push((exe.clone(), link));
    }

    if os != Os::Windows {
        for exe in &exes {
            make_executable(&content.join(&exe.path))?;
        }
    }
    let main = exes[0].path.clone();
    let mut copies = BTreeMap::new();
    for (exe, link) in &links {
        if !cfg!(unix) && link.extension().is_none_or(|x| x != "cmd") {
            let name = link.file_name().unwrap_or_default().to_string_lossy().into_owned();
            copies.insert(name, net::sha256_file(&content.join(exe))?);
        }
    }
    let desktop_entry =
        (os == Os::Linux && r.gui).then(|| paths.desktop_entries.join(format!("rustyard-{}.desktop", r.id)));
    let shortcut = (cfg!(windows) && r.gui)
        .then(|| start_menu::entry(paths, &app.manifest.name))
        .filter(|e| !e.exists() || owned(e));

    r.files = vec![target.clone()];
    r.executables = links.iter().map(|(_, l)| l.clone()).collect();
    r.launch = Some(target.join(&main));
    let mut planned = r.clone();
    planned.files.extend(desktop_entry.iter().chain(&shortcut).cloned());
    planned.copies.extend(copies.clone());
    let main_sha = links
        .iter()
        .find(|(exe, _)| *exe == main)
        .and_then(|(_, l)| copies.get(l.file_name()?.to_str()?).cloned());
    let main_sha = match main_sha {
        Some(sha) => sha,
        None => net::sha256_file(&content.join(&main))?,
    };
    begin(paths, &planned, old.as_ref(), &stale, (target.join(&main), main_sha))?;

    fs::create_dir_all(&paths.apps).map_err(io_at("create", &paths.apps))?;
    swap_into(content, &target)?;
    fs::create_dir_all(&paths.bin).map_err(io_at("create", &paths.bin))?;
    for (exe, link) in &links {
        expose(&target.join(exe), link)?;
        if !fs::symlink_metadata(link)
            .map_err(io_at("read", link))?
            .file_type()
            .is_symlink()
        {
            let name = link.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let sha = match copies.remove(&name) {
                Some(sha) => sha,
                None => net::sha256_file(link)?,
            };
            r.copies.insert(name, sha);
        }
    }

    if let Some(entry) = desktop_entry {
        let text = launcher::text(&app.manifest, &target, &main, files);
        receipts::write_atomic(&entry, text.as_bytes())?;
        r.files.push(entry);
    }
    if let Some(entry) = shortcut
        && start_menu::create(&entry, &target.join(&main), "Installed by Rustyard").is_ok()
    {
        r.files.push(entry);
    }
    remove_stale(&stale, &r);
    Ok(r)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    marker: PathBuf,
    marker_sha256: String,
    #[serde(default)]
    before: BTreeMap<String, String>,
    receipt: Receipt,
}

fn pending_file(paths: &Paths, id: &str) -> Option<PathBuf> {
    crate::manifest::is_valid_id(id).then(|| paths.receipts.join(format!("{id}.pending")))
}

fn begin(
    paths: &Paths,
    r: &Receipt,
    old: Option<&Receipt>,
    stale: &[PathBuf],
    marker: (PathBuf, String),
) -> Result<()> {
    let Some(file) = pending_file(paths, &r.id) else {
        bail!("invalid application id `{}`", r.id);
    };
    let mut receipt = r.clone();
    let before = old.map(|o| o.copies.clone()).unwrap_or_default();
    for p in stale {
        if receipt.files.contains(p) || receipt.executables.contains(p) {
            continue;
        }
        if old.is_some_and(|o| o.executables.contains(p)) {
            receipt.executables.push(p.clone());
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(sha) = before.get(&name) {
                receipt.copies.entry(name).or_insert_with(|| sha.clone());
            }
        } else {
            receipt.files.push(p.clone());
        }
    }
    let pending = Pending {
        marker: marker.0,
        marker_sha256: marker.1,
        before,
        receipt,
    };
    receipts::write_atomic(&file, toml::to_string(&pending)?.as_bytes())
}

pub(super) fn recover(paths: &Paths, id: &str) {
    let Some(file) = pending_file(paths, id) else {
        return;
    };
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    if let Ok(p) = toml::from_str::<Pending>(&text)
        && net::sha256_file(&p.marker).is_ok_and(|sha| sha == p.marker_sha256)
    {
        let mut r = p.receipt;
        for (name, sha) in &mut r.copies {
            if let Some(old) = p.before.get(name)
                && net::sha256_file(&paths.bin.join(name)).is_ok_and(|now| now == *old)
            {
                sha.clone_from(old);
            }
        }
        if receipts::save(paths, &r).is_err() {
            return;
        }
    }
    let _ = fs::remove_file(file);
}

pub(super) fn settle(paths: &Paths, id: &str) {
    if let Some(file) = pending_file(paths, id) {
        let _ = fs::remove_file(file);
    }
}

pub(super) fn remove_stale(old: &[PathBuf], new: &Receipt) {
    for p in old {
        if !new.files.contains(p) && !new.executables.contains(p) {
            let _ = remove_path(p);
        }
    }
}

fn link_aside_prefix(link: &Path) -> OsString {
    let mut prefix = link.file_stem().unwrap_or_default().to_os_string();
    prefix.push(".old-");
    prefix
}

pub(super) fn clear_link_left_behind(link: &Path) {
    if !cfg!(windows) {
        return;
    }
    let prefix = link_aside_prefix(link);
    let prefix = prefix.to_string_lossy();
    for e in link
        .parent()
        .and_then(|d| fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name();
        let time = name.to_str().and_then(|n| n.strip_prefix(prefix.as_ref()));
        if time.is_some_and(|t| t.len() == 10 && t.chars().all(|c| c.is_ascii_digit()))
            && e.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(e.path());
        }
    }
}

pub(super) fn expose(target: &Path, link: &Path) -> Result<()> {
    clear_link_left_behind(link);
    if fs::symlink_metadata(link).is_ok() && remove_path(link).is_err() {
        // EXTERNAL: Windows cannot delete a running .exe, but can rename it.
        let mut aside = link_aside_prefix(link);
        aside.push(receipts::now().to_string());
        let aside = link.with_file_name(aside);
        fs::rename(link, &aside)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(not(unix))]
    if link.extension().is_some_and(|x| x == "cmd") {
        fs::write(link, launcher(link, target))?;
    } else if fs::hard_link(target, link).is_err() {
        // EXTERNAL: a hard link cannot cross volumes.
        fs::copy(target, link)?;
    }
    Ok(())
}

pub(super) fn copy_app_from_dmg(dmg: &Path, mount: &Path, content: &Path) -> Result<()> {
    fs::create_dir_all(mount)?;
    let status = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
        .arg(mount)
        .arg(dmg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        bail!("could not open the disk image");
    }
    let result = (|| {
        let bundle = find_app_bundle(mount).ok_or_else(|| Error::new("the disk image contains no application"))?;
        fs::create_dir_all(content)?;
        let dest = content.join(bundle.file_name().unwrap_or_default());
        // EXTERNAL: `ditto` preserves bundle symlinks, extended attributes and code signatures.
        let ok = Streams::Stderr
            .apply(Command::new("ditto").arg(&bundle).arg(&dest))
            .status()?
            .success();
        if !ok {
            bail!("could not copy the application from the disk image");
        }
        Ok(())
    })();
    let _ = Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(mount)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status();
    result
}
