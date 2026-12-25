use crate::download::{self, Failed, Folder, Purpose};
use crate::{App, File, read_json};
use rustyard_core::manifest::is_valid_id;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const USER: &str = "sandbox";
const HOME: &str = "/home/sandbox";
const BAIT: &str = "rustyard sandbox bait\n";
const MAX_PROGRAMS: usize = 5;
const MAX_OUTPUT: u64 = 65536;
const RUNS: [(&[&str], &str); 3] = [(&["--help"], "20"), (&["--version"], "20"), (&[], "45")];

#[rustfmt::skip]
const BWRAP: &[&str] = &[
    "bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
    "--setenv", "HOME", HOME, "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8",
    "--setenv", "TERM", "dumb", "--setenv", "APPIMAGE_EXTRACT_AND_RUN", "1",
    "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
    "--symlink", "usr/bin", "/bin", "--symlink", "usr/sbin", "/sbin",
    "--ro-bind-try", "/etc/ld.so.cache", "/etc/ld.so.cache", "--ro-bind-try", "/etc/ssl", "/etc/ssl",
    "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/home",
];

pub fn run_all(review: &str, runs: &Path, bait: &Path) -> Result<(), String> {
    let bait = fs::read_to_string(bait).map_err(|e| format!("{}: {e}", bait.display()))?;
    let bait: Vec<&str> = bait.lines().filter(|l| !l.is_empty()).collect();
    let work = Folder::new("sandbox")?;
    let _ = sudo(&["useradd", "--create-home", "--shell", "/usr/sbin/nologin", USER]);
    fs::create_dir_all(runs).map_err(|e| format!("{}: {e}", runs.display()))?;
    let sandbox = Sandbox {
        home: work.0.join("home"),
        owner: owner()?,
        bait,
    };
    for app in read_json::<Vec<App>>(review)?.iter().filter(|a| is_valid_id(&a.id)) {
        let Some(file) = app.target.as_ref().and_then(|t| t.linux.as_ref()) else {
            continue;
        };
        let dir = work.0.join(&app.id);
        let unpacked = dir.join("app");
        for folder in [&unpacked, &runs.join(&app.id)] {
            fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        if let Err(why) = fetch(file, &dir) {
            println!("{}: {why}", app.id);
            continue;
        }
        if download::unpack(&file.name, &dir.join("download"), &unpacked, Purpose::Run).is_err() {
            println!("{}: could not unpack {}", app.id, file.name);
        }
        chmod(&["-R", "a+rX"], &[&unpacked])?;
        let program = unpacked.join("program");
        if program.is_file() && chmod(&["a+x"], &[&program]).is_err() {
            println!("{}: could not make its program runnable", app.id);
        }
        chmod(&["a+rx"], &[&work.0, &dir])?;

        let programs = programs(&unpacked);
        let names = if programs.is_empty() {
            "none".to_string()
        } else {
            programs.join(" ")
        };
        println!("{}: {} programs: {names}", app.id, programs.len());
        let every_run = programs
            .iter()
            .flat_map(|p| RUNS.map(|(args, seconds)| (p, args, seconds)));
        for (i, (program, args, seconds)) in every_run.enumerate() {
            let run = runs.join(&app.id).join((i + 1).to_string());
            sandbox.run(&unpacked, program, args, seconds, &run)?;
        }
    }
    Ok(())
}

fn fetch(file: &File, dir: &Path) -> Result<(), &'static str> {
    download::fetch(file, &dir.join("download")).map_err(|e| match e {
        Failed::Download => "download failed",
        Failed::Checksum => "the download does not match its SHA-256",
    })
}

fn programs(unpacked: &Path) -> Vec<String> {
    let arch = std::env::var("SANDBOX_ARCH").ok().filter(|a| !a.is_empty());
    let arch = arch.as_deref().unwrap_or("x86-64");
    let mut files = download::files(unpacked);
    files.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    files
        .iter()
        .filter(|f| kind(f).is_some_and(|k| is_program(&k, arch)))
        .filter_map(|f| f.strip_prefix(unpacked).ok()?.to_str().map(|p| format!("/{p}")))
        .take(MAX_PROGRAMS)
        .collect()
}

fn kind(file: &Path) -> Option<String> {
    let out = Command::new("file").arg("-b").arg(file).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn is_program(kind: &str, arch: &str) -> bool {
    kind.strip_prefix("ELF 64-bit LSB ").is_some_and(|rest| {
        ["executable", "interpreter"]
            .iter()
            .filter_map(|word| rest.split_once(word))
            .any(|(_, after)| after.contains(arch))
    })
}

struct Sandbox<'a> {
    home: PathBuf,
    owner: String,
    bait: Vec<&'a str>,
}

impl Sandbox<'_> {
    fn run(&self, app: &Path, program: &str, args: &[&str], seconds: &str, run: &Path) -> Result<(), String> {
        self.fresh_home()?;
        let trace = run.join("trace");
        fs::create_dir_all(&trace)
            .and_then(|()| fs::write(run.join("program"), format!("/app{program}\n")))
            .map_err(|e| format!("{}: {e}", run.display()))?;
        chown(&[USER], &trace)?;
        let output = self
            .output(app, program, args, seconds, &trace)
            .map_err(|e| format!("/app{program}: {e}"))?;
        fs::write(run.join("output"), output).map_err(|e| format!("{}: {e}", run.display()))?;
        chown(&["-R", &self.owner], &trace)
    }

    fn output(
        &self,
        app: &Path,
        program: &str,
        args: &[&str],
        seconds: &str,
        trace: &Path,
    ) -> std::io::Result<Vec<u8>> {
        let (reader, writer) = std::io::pipe()?;
        let mut running = Command::new("sudo")
            .args(["-u", USER, "--", "timeout", "-k", "5", seconds])
            .args(["strace", "-ff", "-y", "-qq", "-s", "256", "--decode-pids=pidns", "-o"])
            .arg(trace.join("trace"))
            .arg("--")
            .args(BWRAP)
            .arg("--bind")
            .args([self.home.as_path(), Path::new(HOME)])
            .arg("--ro-bind")
            .args([app, Path::new("/app")])
            .args(["--chdir", HOME])
            .arg(format!("/app{program}"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer)
            .spawn()?;
        let mut output = Vec::new();
        let read = reader.take(MAX_OUTPUT).read_to_end(&mut output);
        running.wait()?;
        read.map(|_| output)
    }

    fn fresh_home(&self) -> Result<(), String> {
        let home = self.home.to_string_lossy();
        sudo(&["rm", "-rf", &home])?;
        fs::create_dir_all(&self.home).map_err(|e| format!("{home}: {e}"))?;
        for file in &self.bait {
            let file = self.home.join(file);
            file.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&file, BAIT))
                .map_err(|e| format!("{}: {e}", file.display()))?;
        }
        chown(&["-R", USER], &self.home)
    }
}

fn owner() -> Result<String, String> {
    let out = Command::new("id").arg("-u").output().map_err(|e| format!("id: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn chown(args: &[&str], path: &Path) -> Result<(), String> {
    sudo(&[&["chown"], args, &[&*path.to_string_lossy()]].concat())
}

fn chmod(args: &[&str], paths: &[&Path]) -> Result<(), String> {
    succeed(Command::new("chmod").args(args).args(paths))
}

fn sudo(args: &[&str]) -> Result<(), String> {
    succeed(Command::new("sudo").args(args))
}

fn succeed(command: &mut Command) -> Result<(), String> {
    match command.stdin(Stdio::null()).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?}: {status}")),
        Err(e) => Err(format!("{command:?}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::is_program;

    #[test]
    fn only_a_program_for_the_machine_runs() {
        let linked = "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2";
        assert!(is_program(linked, "x86-64"));
        assert!(!is_program(
            "ELF 64-bit LSB pie executable, ARM aarch64, version 1 (SYSV)",
            "x86-64"
        ));
        assert!(!is_program(
            "ELF 64-bit LSB shared object, x86-64, version 1 (SYSV)",
            "x86-64"
        ));
        assert!(!is_program("POSIX shell script, ASCII text executable", "x86-64"));
    }
}
