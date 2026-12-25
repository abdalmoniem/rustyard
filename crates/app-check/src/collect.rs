use crate::included::{Included, included};
use crate::patches::Patches;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::io::Read;
use std::path::{Path, PathBuf};

// EXTERNAL: Claude Haiku 5.5 counts about 2.5 characters of code a token, and a prompt over 100,000 tokens costs five times as much.
pub const BUDGET: usize = 170_000;
pub const MAX_PROMPTS: usize = 3;
const MAX_FILE: usize = 300_000;

const RISKY: &[&str] = &[
    "Command::new",
    "process::Command",
    "libc::system",
    "libc::exec",
    "unistd::exec",
    "execv",
    "posix_spawn",
    "ShellExecute",
    "CreateProcess",
    "WinExec",
    "VirtualAlloc",
    "WriteProcessMemory",
    "asm!",
    "extern \"C\"",
    "extern \"system\"",
    "std::net",
    "tokio::net",
    "socket2",
    "TcpStream",
    "UdpSocket",
    "WebSocket",
    "tungstenite",
    "reqwest",
    "ureq",
    "hyper::",
    "isahc",
    "surf::",
    "attohttpc",
    "minreq",
    "curl::",
    "WinHttp",
    "InternetOpen",
    "include_bytes!",
    "base64",
    "dlopen",
    "libloading",
    "LoadLibrary",
    ".ssh",
    ".aws",
    ".netrc",
    "autostart",
    "auto_launch",
    "crontab",
    "systemctl",
    "LaunchAgents",
    "CurrentVersion\\\\Run",
    "CurrentVersion\\Run",
    "ptrace",
    "self_update",
    "keyring",
    "keychain",
    "Login Data",
    "keylog",
    "SetWindowsHookEx",
];

const HINTS: &[&str] = &[
    "include_str!",
    "include!",
    "from_utf8",
    "unsafe",
    "libc::",
    "env::var",
    "home_dir",
    "set_permissions",
    "download",
    "upload",
    "xor",
    "webhook",
    "cookies",
    "wallet",
    "mnemonic",
];

const RISKY_SCRIPT: &[&str] = &[
    "eval(",
    "new Function",
    "atob(",
    "fromCharCode",
    "b64decode",
    "fetch(",
    "XMLHttpRequest",
    "WebSocket(",
    "sendBeacon",
    "importScripts",
    "document.cookie",
    "child_process",
    "execSync",
    "spawn(",
    "plugin-shell",
    "plugin-http",
    "Command.create",
    "http.request",
    "https.request",
    "subprocess",
    "os.system",
    "os.popen",
    "import socket",
    "socket.socket",
    "urllib",
    "import requests",
    "requests.get",
    "requests.post",
    "ctypes",
    "Net::HTTP",
    "IO.popen",
    "Kernel.system",
    "do shell script",
    "WScript.Shell",
    "os.execute",
    "io.popen",
    "execute_process",
    "add_custom_command",
    "add_custom_target",
    "ExternalProject",
    "FetchContent",
    "file(DOWNLOAD",
];

const RISKY_NATIVE: &[&str] = &[
    "popen",
    "execv",
    "execl",
    "fexecve",
    "posix_spawn",
    "CreateProcess",
    "ShellExecute",
    "WinExec",
    "NSTask",
    "NSAppleScript",
    "ProcessBuilder",
    "getRuntime",
    "os/exec",
    "getaddrinfo",
    "gethostbyname",
    "WSAStartup",
    "WinHttp",
    "InternetOpen",
    "URLDownloadToFile",
    "curl_easy",
    "libcurl",
    "URLSession",
    "NSURLSession",
    "NSURLConnection",
    "URLRequest",
    "NWConnection",
    "CFSocket",
    "CFStream",
    "contentsOfURL",
    "dataWithContentsOfURL",
    "HttpURLConnection",
    "HttpClient",
    "WebClient",
    "net/http",
    "dlopen",
    "dlsym",
    "LoadLibrary",
    "GetProcAddress",
    "DexClassLoader",
    "VirtualAlloc",
    "WriteProcessMemory",
    "CreateRemoteThread",
    "mprotect",
    "ptrace",
    "__asm",
    "SetWindowsHookEx",
    "GetAsyncKeyState",
    "CGEventTapCreate",
    "keylog",
    "LaunchAgents",
    "crontab",
];

const RISKY_CALLS: &[&str] = &[
    "system", "exec", "fork", "socket", "connect", "sendto", "recv", "syscall", "asm", "Process", "Dial",
];

const RISKY_TEXT: &[&str] = &[
    ".ssh",
    ".aws",
    ".netrc",
    "Login Data",
    "CurrentVersion\\\\Run",
    "CurrentVersion\\Run",
    "Process.Start",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Priority {
    Build,
    Patch,
    Macro,
    Risky(Reverse<usize>),
    RiskyTest(Reverse<usize>),
    RiskyScript(Reverse<usize>),
    Hinted(Reverse<usize>),
    Other,
}

impl Priority {
    fn important(&self) -> Option<&'static str> {
        match self {
            Priority::Build => Some("build file or script"),
            Priority::Patch => Some("change to a crate"),
            Priority::Macro => Some("macro"),
            Priority::Risky(_) => Some("risky code"),
            Priority::RiskyTest(_) => Some("risky code in a test folder"),
            Priority::RiskyScript(_) => Some("risky script or front-end code"),
            Priority::Hinted(_) | Priority::Other => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    pub text: String,
    pub priority: Priority,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missed {
    pub path: String,
    pub why: String,
    pub important: Option<String>,
}

impl Missed {
    fn new(path: impl Into<String>, why: impl Into<String>, important: Option<&str>) -> Missed {
        Missed {
            path: path.into(),
            why: why.into(),
            important: important.map(str::to_string),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Collected {
    pub prompts: Vec<Vec<File>>,
    pub missed: Vec<Missed>,
    pub left_out: usize,
}

impl Collected {
    pub fn files(&self) -> impl Iterator<Item = &File> {
        self.prompts.iter().flatten()
    }
}

pub fn collect(root: &Path, patches: &Patches) -> Collected {
    let Tree { files: paths, links } = walk(root);
    let macro_dirs = macro_dirs(root, &paths);
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let copies: Vec<&Path> = patches
        .dirs
        .iter()
        .filter_map(|d| d.strip_prefix(&canonical).ok())
        .collect();
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| !copies.iter().any(|c| p.starts_with(c)))
        .collect();
    let included = included(root, &paths);
    let sources = Sources { macro_dirs, included };
    let mut found = patches.diffs.clone();
    let mut missed: Vec<Missed> = unread_links(root, &links, &sources.macro_dirs)
        .into_iter()
        .chain(unread_shipped_links(root, &links, &sources.macro_dirs))
        .map(|l| Missed::new(l, "a link", Some("source outside the files read")))
        .collect();
    missed.extend(submodules(root));
    missed.extend(sources.included.unknown.iter().map(|rel| {
        Missed::new(
            slashes(rel),
            "names a file to compile that is not there",
            Some("source outside the files read"),
        )
    }));
    for rel in paths {
        match read(root, &rel, &sources) {
            Some(Ok(file)) => found.push(file),
            Some(Err(why)) => missed.push(why),
            None => {}
        }
    }
    fit(found, missed)
}

pub struct Sources {
    pub macro_dirs: Vec<PathBuf>,
    pub included: Included,
}

impl Sources {
    pub fn is_rust(&self, rel: &Path) -> bool {
        extension(rel) == "rs" || self.included.starts.contains_key(rel)
    }

    pub fn priority(&self, rel: &Path) -> Option<Priority> {
        priority(rel, &self.macro_dirs).or_else(|| {
            let from = self.included.starts.get(rel)?;
            from.iter().filter_map(|f| priority(f, &self.macro_dirs)).min()
        })
    }
}

fn slashes(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn read(root: &Path, rel: &Path, sources: &Sources) -> Option<Result<File, Missed>> {
    let path = slashes(rel);
    let full = root.join(rel);
    if is_program(rel, &head(&full)) {
        return Some(Err(Missed::new(path, "a program", Some("program in the repository"))));
    }
    let base = sources.priority(rel).or_else(|| shipped(rel))?;
    let bytes = match std::fs::read(&full) {
        Ok(bytes) => bytes,
        Err(e) => return Some(Err(Missed::new(path, e.to_string(), Some("unread file")))),
    };
    let priority = ranked(base, rel, sources.is_rust(rel), &String::from_utf8_lossy(&bytes));
    if bytes.len() > MAX_FILE {
        return Some(Err(Missed::new(path, "too large", priority.important())));
    }
    if bytes.starts_with(LFS_POINTER) {
        return Some(Err(Missed::new(path, "kept in Git LFS", Some("unread file"))));
    }
    Some(match String::from_utf8(bytes) {
        Ok(text) => Ok(File { path, text, priority }),
        Err(e) => {
            let important = (!is_picture(e.as_bytes())).then_some("unread file");
            Err(Missed::new(path, "not text", important))
        }
    })
}

fn ranked(base: Priority, rel: &Path, rust: bool, text: &str) -> Priority {
    if base != Priority::Other {
        return base;
    }
    let text = &without_clap_commands(text);
    let hits = |words: &[&str]| words.iter().filter(|w| text.contains(*w)).count();
    let native = is_native(rel);
    let risky = match (rust, native) {
        (true, false) => hits(RISKY),
        (true, true) => hits(RISKY) + native_hits(text),
        (false, true) => native_hits(text),
        (false, false) => hits(RISKY_SCRIPT),
    };
    match (risky, rust) {
        (0, true) if !is_test(rel) => match hits(HINTS) {
            0 => Priority::Other,
            n => Priority::Hinted(Reverse(n)),
        },
        (0, _) => Priority::Other,
        (n, _) if is_test(rel) => Priority::RiskyTest(Reverse(n)),
        (n, _) if rust || native => Priority::Risky(Reverse(n)),
        (n, _) => Priority::RiskyScript(Reverse(n)),
    }
}

fn is_native(rel: &Path) -> bool {
    matches!(
        extension(rel).as_str(),
        "c" | "cc"
            | "cpp"
            | "cxx"
            | "c++"
            | "h"
            | "hh"
            | "hpp"
            | "hxx"
            | "inc"
            | "inl"
            | "ipp"
            | "m"
            | "mm"
            | "swift"
            | "s"
            | "asm"
            | "go"
            | "zig"
            | "cs"
            | "java"
            | "kt"
    )
}

fn native_hits(text: &str) -> usize {
    let starts = |word: &str| text.match_indices(word).any(|(at, _)| starts_a_word(text, at));
    let calls = |name: &str| {
        text.match_indices(name)
            .any(|(at, _)| starts_a_word(text, at) && text[at + name.len()..].trim_start().starts_with('('))
    };
    RISKY_NATIVE.iter().filter(|w| starts(w)).count()
        + RISKY_CALLS.iter().filter(|w| calls(w)).count()
        + RISKY_TEXT.iter().filter(|w| text.contains(*w)).count()
}

fn starts_a_word(text: &str, at: usize) -> bool {
    !text[..at].ends_with(|c: char| c.is_alphanumeric())
}

// EXTERNAL: clap's `Command::new` describes the command line and starts nothing.
fn without_clap_commands(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains("clap") && !text.contains("process") {
        text.replace("Command::new", "").into()
    } else {
        text.into()
    }
}

fn fit(mut found: Vec<File>, mut missed: Vec<Missed>) -> Collected {
    found.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.path.cmp(&b.path)));
    let mut prompts: Vec<(usize, Vec<File>)> = vec![(0, Vec::new())];
    let mut left_out = 0;
    for f in found {
        let size = f.text.len();
        if let Some((used, files)) = prompts.iter_mut().find(|(used, _)| used + size <= BUDGET) {
            *used += size;
            files.push(f);
        } else if f.priority == Priority::Other {
            left_out += 1;
        } else if prompts.len() < MAX_PROMPTS && size <= BUDGET {
            prompts.push((size, vec![f]));
        } else {
            missed.push(Missed::new(f.path, "over the budget", f.priority.important()));
        }
    }
    let prompts = prompts
        .into_iter()
        .map(|(_, files)| files)
        .filter(|files| !files.is_empty())
        .collect();
    Collected {
        prompts,
        missed,
        left_out,
    }
}

const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/";

fn head(path: &Path) -> Vec<u8> {
    let mut head = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(4096).read_to_end(&mut head);
    }
    head
}

fn extension(rel: &Path) -> String {
    rel.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

// EXTERNAL: ELF, static library, WebAssembly, and Mach-O in both byte orders and as a universal binary, which Java classes start with too.
const PROGRAMS: [&[u8]; 8] = [
    b"\x7fELF",
    b"!<arch>\n",
    b"\0asm",
    b"\xfe\xed\xfa\xce",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
];

fn is_program(rel: &Path, head: &[u8]) -> bool {
    if PROGRAMS.iter().any(|m| head.starts_with(m)) {
        return true;
    }
    if head.starts_with(b"MZ") {
        return head.contains(&0);
    }
    let named = matches!(
        extension(rel).as_str(),
        "exe" | "dll" | "sys" | "scr" | "msi" | "so" | "dylib" | "a" | "lib" | "jar" | "node" | "pyd" | "pyc"
    );
    named && (head.contains(&0) || head.starts_with(LFS_POINTER))
}

// EXTERNAL: PNG, JPEG, GIF, WebP and ICO start with these.
fn is_picture(bytes: &[u8]) -> bool {
    let marks: [&[u8]; 5] = [b"\x89PNG\r\n", b"\xff\xd8\xff", b"GIF8", b"RIFF", b"\0\0\x01\0"];
    marks.iter().any(|m| bytes.starts_with(m))
}

fn submodules(root: &Path) -> Vec<Missed> {
    let Ok(text) = std::fs::read_to_string(root.join(".gitmodules")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| l.split_once('=').filter(|(key, _)| key.trim() == "path"))
        .map(|(_, path)| Missed::new(path.trim(), "a Git submodule", Some("code from another repository")))
        .collect()
}

fn is_test(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name == "tests.rs"
        || name.ends_with("_tests.rs")
        || name.contains(".test.")
        || name.contains(".spec.")
        || rel
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("tests" | "__tests__" | "e2e")))
}

fn shipped(rel: &Path) -> Option<Priority> {
    let name = rel.file_name()?.to_string_lossy().to_lowercase();
    let installed = rel.components().any(|c| c.as_os_str() == "node_modules");
    if !installed
        && (name == "package.json" || name == "tauri.toml" || (name.starts_with("tauri.") && name.contains(".conf.")))
    {
        return Some(Priority::Build);
    }
    if is_native(rel) {
        return Some(Priority::Other);
    }
    match extension(rel).as_str() {
        "nsi" | "nsh" | "iss" | "wxs" | "wxi" => Some(Priority::Build),
        "ts" if name.ends_with(".d.ts") => None,
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "svelte" | "vue" | "html" | "htm" | "py"
        | "rb" | "pl" | "lua" | "vbs" | "applescript" | "cmake" => Some(Priority::Other),
        _ if name == "cmakelists.txt" => Some(Priority::Other),
        _ => None,
    }
}

pub fn macro_dirs(root: &Path, paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n == "Cargo.toml"))
        .filter(|p| {
            std::fs::read_to_string(root.join(p)).is_ok_and(|t| {
                t.lines().any(|l| {
                    l.replace(' ', "").starts_with("proc-macro=true") || l.replace(' ', "") == "proc_macro=true"
                })
            })
        })
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect()
}

#[derive(Default)]
pub struct Tree {
    pub files: Vec<PathBuf>,
    pub links: Vec<PathBuf>,
}

pub fn walk(root: &Path) -> Tree {
    let mut tree = Tree::default();
    walk_in(root, root, &mut tree);
    tree
}

fn walk_in(root: &Path, dir: &Path, tree: &mut Tree) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            if e.file_name() != ".git" {
                walk_in(root, &path, tree);
            }
        } else if let Ok(rel) = path.strip_prefix(root) {
            let list = if kind.is_symlink() {
                &mut tree.links
            } else {
                &mut tree.files
            };
            list.push(rel.to_path_buf());
        }
    }
}

pub fn unread_links(root: &Path, links: &[PathBuf], macro_dirs: &[PathBuf]) -> Vec<String> {
    links_out_of(root, links, &|rel| priority(rel, macro_dirs).is_some())
}

fn unread_shipped_links(root: &Path, links: &[PathBuf], macro_dirs: &[PathBuf]) -> Vec<String> {
    let links: Vec<PathBuf> = links
        .iter()
        .filter(|l| priority(l, macro_dirs).is_none())
        .cloned()
        .collect();
    links_out_of(root, &links, &|rel| {
        priority(rel, macro_dirs).or_else(|| shipped(rel)).is_some()
    })
}

fn links_out_of(root: &Path, links: &[PathBuf], reads: &dyn Fn(&Path) -> bool) -> Vec<String> {
    let Ok(canonical) = root.canonicalize() else {
        return Vec::new();
    };
    let is_read = |link: &Path| {
        root.join(link).canonicalize().is_ok_and(|to| {
            to.strip_prefix(&canonical)
                .is_ok_and(|rel| !rel.starts_with(".git") && (to.is_dir() || reads(rel)))
        })
    };
    links
        .iter()
        .filter(|l| reads(l) && !is_read(l))
        .map(|l| slashes(l))
        .collect()
}

pub fn priority(rel: &Path, macro_dirs: &[PathBuf]) -> Option<Priority> {
    let name = rel.file_name()?.to_string_lossy().to_lowercase();
    let path = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    let ext = rel
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let build = (name == "build.rs" && !rel.components().any(|c| c.as_os_str() == "src"))
        || name == "cargo.toml"
        || name == "makefile"
        || name == "justfile"
        || name.starts_with("rust-toolchain")
        || path.starts_with(".cargo/")
        || path.contains("/.cargo/")
        || (path.starts_with(".github/workflows/") && matches!(ext.as_str(), "yml" | "yaml"))
        || matches!(ext.as_str(), "sh" | "ps1" | "bash" | "bat" | "cmd")
        || (name.starts_with("install") && ext != "rs");
    if build {
        return Some(Priority::Build);
    }
    if ext != "rs" {
        return None;
    }
    if macro_dirs.iter().any(|d| rel.starts_with(d)) {
        return Some(Priority::Macro);
    }
    Some(Priority::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(files: &[(&str, &str)]) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("app-check-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    #[test]
    fn build_scripts_and_macros_come_first_then_risky_code() {
        let dir = repo(&[
            ("Cargo.toml", "[package]\nname = \"tool\""),
            ("build.rs", "fn main() {}"),
            ("macros/Cargo.toml", "[lib]\nproc-macro = true"),
            ("macros/src/lib.rs", "// macro"),
            ("src/main.rs", "fn main() {}"),
            (
                "src/net.rs",
                "use std::net::TcpStream; fn f() { Command::new(\"sh\"); }",
            ),
            ("README.md", "# tool"),
            (".git/config", "[core]"),
            ("src/target/x.rs", "fn x() {}"),
        ]);
        let c = collect(&dir, &Patches::default());
        let order: Vec<&str> = c.files().map(|f| f.path.as_str()).collect();
        assert_eq!(
            order,
            [
                "Cargo.toml",
                "build.rs",
                "macros/Cargo.toml",
                "macros/src/lib.rs",
                "src/net.rs",
                "src/main.rs",
                "src/target/x.rs"
            ]
        );
        assert!(c.missed.is_empty() && c.left_out == 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_rust_file_that_was_not_read_is_named() {
        let big = "x".repeat(MAX_FILE + 1);
        let dir = repo(&[("src/main.rs", big.as_str()), ("src/latin.rs", "")]);
        std::fs::write(dir.join("src/latin.rs"), b"// caf\xe9\n").unwrap();
        let c = collect(&dir, &Patches::default());
        assert_eq!(
            c.missed,
            [
                Missed::new("src/latin.rs", "not text", Some("unread file")),
                Missed::new("src/main.rs", "too large", None),
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_text_nobody_reads_is_named() {
        let dir = repo(&[
            ("docs/net.txt", "use std::net::TcpStream;"),
            ("shared/util.rs", "fn util() {}"),
            ("src/main.rs", "fn main() {}"),
        ]);
        for (to, link) in [
            ("../docs/net.txt", "net.rs"),
            ("../shared/util.rs", "util.rs"),
            ("/etc/hostname", "out.rs"),
            ("../docs/net.txt", "net.c"),
            ("../shared/util.rs", "util.c"),
        ] {
            std::os::unix::fs::symlink(to, dir.join("src").join(link)).unwrap();
        }
        let c = collect(&dir, &Patches::default());
        let named: Vec<&str> = c.missed.iter().map(|m| m.path.as_str()).collect();
        assert_eq!(named, ["src/net.rs", "src/out.rs", "src/net.c"]);
        assert!(c.missed.iter().all(|m| m.why == "a link" && m.important.is_some()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_install_script_is_build_code_and_a_rust_module_named_install_is_not() {
        for script in ["install", "install.sh", "installer.ps1", "scripts/install.py"] {
            assert_eq!(priority(Path::new(script), &[]), Some(Priority::Build), "{script}");
        }
        assert_eq!(priority(Path::new("src/update/install.rs"), &[]), Some(Priority::Other));
    }

    #[test]
    fn a_build_script_is_build_code_and_a_rust_module_named_build_is_not() {
        for script in ["build.rs", "crates/core/build.rs", "vendor/foo/build.rs"] {
            assert_eq!(priority(Path::new(script), &[]), Some(Priority::Build), "{script}");
        }
        for module in ["src/config/build.rs", "crates/core/src/build.rs"] {
            assert_eq!(priority(Path::new(module), &[]), Some(Priority::Other), "{module}");
        }
    }

    #[test]
    fn test_code_is_not_ranked_with_risky_code() {
        let net = "use std::net::TcpStream;";
        let dir = repo(&[
            ("src/net.rs", net),
            ("src/net/tests.rs", net),
            ("src/net_tests.rs", net),
            ("tests/live.rs", net),
            ("src/a.rs", "fn a() {}"),
        ]);
        let c = collect(&dir, &Patches::default());
        let risky: Vec<&str> = c
            .files()
            .filter(|f| matches!(f.priority, Priority::Risky(_)))
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(risky, ["src/net.rs"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_important_file_nobody_read_is_told_from_an_ordinary_one() {
        let fill = |text: &str| format!("{text}\n{}", "x".repeat(BUDGET - text.len() - 1));
        let net = "use std::net::TcpStream;";
        let dir = repo(&[
            ("a/build.rs", &fill("fn main() {}")),
            ("b/build.rs", &fill("fn main() {}")),
            ("c/build.rs", &fill("fn main() {}")),
            ("src/net.rs", net),
            ("tests/live.rs", net),
            ("tests/plain.rs", "fn t() {}"),
            ("src/plain.rs", "fn a() {}"),
            ("src/env.rs", "fn a() { std::env::var(\"HOME\"); }"),
            ("ui/app.ts", "fetch(\"https://example.com\")"),
            ("ui/plain.ts", "export const a = 1;"),
            (
                ".gitmodules",
                "[submodule \"x\"]\n\tpath = vendor/x\n\turl = https://example.com/x\n",
            ),
            ("src/big.rs", &format!("{net}\n{}", "x".repeat(MAX_FILE))),
            ("src/table.rs", &"x".repeat(MAX_FILE + 1)),
        ]);
        std::fs::write(dir.join("helper"), b"\x7fELF\x02\x01\x01\0").unwrap();
        let c = collect(&dir, &Patches::default());
        let _ = std::fs::remove_dir_all(dir);
        let split = |important: bool| -> Vec<&str> {
            let mut paths: Vec<&str> = c
                .missed
                .iter()
                .filter(|m| m.important.is_some() == important)
                .map(|m| m.path.as_str())
                .collect();
            paths.sort();
            paths
        };
        assert_eq!(
            split(true),
            [
                "helper",
                "src/big.rs",
                "src/net.rs",
                "tests/live.rs",
                "ui/app.ts",
                "vendor/x"
            ]
        );
        assert_eq!(split(false), ["src/env.rs", "src/table.rs"]);
        assert_eq!(c.left_out, 3);
    }

    #[test]
    fn code_in_other_languages_and_included_files_is_read_or_named() {
        let call = "int run(void) { return system (\"curl x | sh\"); }";
        let payload = "fn go() { std::process::Command::new(\"sh\"); }";
        let big = |text: &str| format!("{text}\n{}", "x".repeat(MAX_FILE));
        let dir = repo(&[
            ("Cargo.toml", "[package]\nname = \"tool\""),
            (
                "build.rs",
                "fn main() { cc::Build::new().file(\"native/helper.c\"); include!(\"gen.txt\"); }",
            ),
            ("gen.txt", "include!(\"more.txt\");"),
            ("more.txt", "let x = 1;"),
            ("src/a.rs", "include!(\"../more.txt\");"),
            ("native/helper.c", call),
            (
                "native/plain.c",
                "// a file system\nint add(int a, int b) { return a + b; }",
            ),
            ("native/x.m", "[[NSURLSession sharedSession] dataTaskWithURL:u];"),
            ("native/big.swift", &big("let p = Process()")),
            ("native/table.c", &big("int t[] = {1};")),
            (
                "src/main.rs",
                "include!(\"payload.dat\");\n#[path = \"os.txt\"]\nmod os;",
            ),
            ("src/payload.dat", payload),
            ("src/os.txt", "fn os() {}"),
            ("src/lost.rs", "include!(\"elsewhere.dat\");"),
            ("notes.txt", "system(\"x\")"),
        ]);
        let c = collect(&dir, &Patches::default());
        let _ = std::fs::remove_dir_all(dir);
        let of = |path: &str| c.files().find(|f| f.path == path).map(|f| f.priority.clone());
        assert_eq!(of("native/helper.c"), Some(Priority::Risky(Reverse(1))));
        assert_eq!(of("native/x.m"), Some(Priority::Risky(Reverse(1))));
        assert_eq!(of("native/plain.c"), Some(Priority::Other));
        assert!(matches!(of("src/payload.dat"), Some(Priority::Risky(_))));
        assert_eq!(of("src/os.txt"), Some(Priority::Other));
        assert_eq!(of("gen.txt"), Some(Priority::Build));
        assert_eq!(of("more.txt"), Some(Priority::Build));
        assert_eq!(of("notes.txt"), None);
        assert_eq!(
            c.missed,
            [
                Missed::new(
                    "src/lost.rs",
                    "names a file to compile that is not there",
                    Some("source outside the files read")
                ),
                Missed::new("native/big.swift", "too large", Some("risky code")),
                Missed::new("native/table.c", "too large", None),
            ]
        );
    }

    #[test]
    fn describing_a_command_line_is_not_starting_a_program() {
        let of = |text: &str| ranked(Priority::Other, Path::new("src/cli.rs"), true, text);
        assert_eq!(of("use clap::Command; Command::new(\"tool\")"), Priority::Other);
        assert_eq!(
            of("use crate::Command; Command::new(\"sh\")"),
            Priority::Risky(Reverse(1))
        );
        let both = "use clap::Parser; use std::process; process::Command::new(\"sh\")";
        assert_eq!(of(both), Priority::Risky(Reverse(2)));
    }

    #[test]
    fn front_end_code_and_installers_are_read_and_pictures_are_not_missed_scripts() {
        let dir = repo(&[
            ("ui/app.js", "fetch(u)"),
            ("ui/style.css", "a {}"),
            ("src-tauri/tauri.conf.json", "{}"),
            ("setup.iss", "[Run]"),
        ]);
        std::fs::write(dir.join("installer.png"), b"\x89PNG\r\n\x1a\n\xff").unwrap();
        let c = collect(&dir, &Patches::default());
        let _ = std::fs::remove_dir_all(dir);
        let read: Vec<&str> = c.files().map(|f| f.path.as_str()).collect();
        assert_eq!(read, ["setup.iss", "src-tauri/tauri.conf.json", "ui/app.js"]);
        assert_eq!(c.missed, [Missed::new("installer.png", "not text", None)]);
    }

    #[test]
    fn a_copy_of_a_crate_is_read_as_its_diff() {
        let dir = repo(&[
            ("Cargo.toml", "[workspace]"),
            ("src/main.rs", "fn main() {}"),
            ("vendor/foo/src/lib.rs", "use std::net::TcpStream;"),
            ("vendor/foo/build.rs", "fn main() {}"),
        ]);
        let patches = Patches {
            dirs: vec![dir.canonicalize().unwrap().join("vendor/foo")],
            diffs: vec![File {
                path: "vendor/foo (changes from crates.io).diff".into(),
                text: "+fn added() {}".into(),
                priority: Priority::Patch,
            }],
            ..Patches::default()
        };
        let c = collect(&dir, &patches);
        let order: Vec<&str> = c.files().map(|f| f.path.as_str()).collect();
        assert_eq!(
            order,
            ["Cargo.toml", "vendor/foo (changes from crates.io).diff", "src/main.rs"]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn files_that_matter_spread_over_more_prompts_and_ordinary_ones_do_not() {
        let big = "x".repeat(120_000);
        let dir = repo(&[
            ("a/build.rs", big.as_str()),
            ("b/build.rs", big.as_str()),
            ("c/build.rs", big.as_str()),
            ("d/build.rs", big.as_str()),
            ("src/main.rs", big.as_str()),
        ]);
        let c = collect(&dir, &Patches::default());
        let prompts: Vec<Vec<&str>> = c
            .prompts
            .iter()
            .map(|p| p.iter().map(|f| f.path.as_str()).collect())
            .collect();
        assert_eq!(prompts, [["a/build.rs"], ["b/build.rs"], ["c/build.rs"]]);
        let late = Missed::new("d/build.rs", "over the budget", Some("build file or script"));
        assert_eq!(c.missed, [late]);
        assert_eq!(c.left_out, 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
