use super::running::{Running, pids, programs};
use super::*;
use crate::manifest::Manifest;
use crate::registry::Meta;
use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::time::Instant;

const HELPER: &str = "install::running_tests::waits_until_its_input_ends";

#[test]
#[ignore = "the program the other tests start"]
fn waits_until_its_input_ends() {
    println!("ready");
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(program: &Path) -> Started {
    let mut tries = 0;
    let mut child = loop {
        let started = Command::new(program)
            .args(["--exact", HELPER, "--ignored", "--nocapture"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn();
        match started {
            Ok(child) => break child,
            Err(e) if tries == 20 => panic!("{}: {e}", program.display()),
            Err(_) => tries += 1,
        }
        thread::sleep(Duration::from_millis(100));
    };
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|l| l.unwrap().contains("ready")), "the helper did not start");
    Started(child)
}

fn receipt(paths: &Paths, version: &str) -> Receipt {
    Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: version.into(),
        method: Method::Managed { format: Format::Binary },
        source: "https://example.com/tool".into(),
        verification: Verification::PublisherChecksum,
        installed_at: 1,
        files: vec![paths.apps.join("tool")],
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: Vec::new(),
        copies: Default::default(),
        sha256: None,
    }
}

fn programs_in(dir: &Cleanup) -> Vec<(u32, PathBuf)> {
    let name = dir.0.file_name().unwrap().to_string_lossy().into_owned();
    let mut found = programs();
    found.retain(|(_, path)| path.to_string_lossy().contains(&name));
    found
}

fn installed(tag: &str) -> (Cleanup, Paths, PathBuf) {
    let dir = crate::archive::tests::temp_dir(tag);
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    let app = paths.apps.join("tool");
    fs::create_dir_all(&app).unwrap();
    let program = app.join(format!("tool{}", std::env::consts::EXE_SUFFIX));
    fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    (Cleanup(dir), paths, program)
}

fn update(paths: &Paths, program: &Path) {
    let new = paths.apps.join("new-tool");
    fs::write(&new, "version 2").unwrap();
    swap_into(&new, program).unwrap();
}

// EXTERNAL: Windows can list a program for a moment after it ended and was waited for.
fn note_after_it_ended(running: &Running, new: &Receipt) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let note = running.note_with(new, &pids());
        if note.is_none() || Instant::now() >= deadline {
            return note;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_update_says_that_the_old_version_still_runs() {
    let (dir, paths, program) = installed("running-inside");
    let old = receipt(&paths, "v1.0.0");
    let new = receipt(&paths, "v2.0.0");
    let tool = start(&program);

    let running = Running::among(|| programs_in(&dir), &old, &paths).expect("the running program was not found");
    update(&paths, &program);

    assert_eq!(
        running.note_with(&new, &pids()).as_deref(),
        Some("Tool 1.0.0 is still running. Quit it and open it again to use 2.0.0.")
    );
    assert_eq!(
        running.note_with(&old, &pids()),
        None,
        "the same version was installed again"
    );
    drop(tool);
    assert_eq!(
        note_after_it_ended(&running, &new),
        None,
        "it was closed during the update"
    );
}

#[test]
fn a_copy_elsewhere_counts_and_is_named() {
    let (dir, paths, program) = installed("running-copy");
    let elsewhere = dir.0.join(format!("own-copy{}", std::env::consts::EXE_SUFFIX));
    fs::copy(&program, &elsewhere).unwrap();
    let _tool = start(&elsewhere);

    let running =
        Running::among(|| programs_in(&dir), &receipt(&paths, "1.0.0"), &paths).expect("the copy was not found");
    update(&paths, &program);

    let note = running.note_with(&receipt(&paths, "2.0.0"), &pids()).unwrap();
    assert!(note.starts_with("Tool 1.0.0 is still running from a copy"), "{note}");
    assert!(note.contains("own-copy"), "{note}");
}

#[test]
fn other_programs_do_not_count() {
    let (dir, paths, program) = installed("running-other");
    let other = dir.0.join(format!("other{}", std::env::consts::EXE_SUFFIX));
    fs::copy(&program, &other).unwrap();
    let _other = start(&other);
    fs::write(&program, "another program").unwrap();

    assert!(Running::among(|| programs_in(&dir), &receipt(&paths, "1.0.0"), &paths).is_none());
}

#[test]
fn a_package_manager_reports_its_own_updates() {
    let (_dir, paths, program) = installed("running-package");
    let _tool = start(&program);
    let old = Receipt {
        method: Method::Package {
            manager: Manager::Cargo,
            package: "tool".into(),
            installed_by: None,
        },
        ..receipt(&paths, "1.0.0")
    };

    assert!(Running::before_update(&old, &paths).is_none());
}

#[test]
fn a_whole_update_ends_with_the_message() {
    let (_dir, paths, program) = installed("running-update");
    receipts::save(&paths, &receipt(&paths, "1.0.0")).unwrap();
    let _tool = start(&program);
    let manifest = "name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = [\"tool\"]";
    let app = App {
        manifest: Manifest::parse(manifest, "tool").unwrap(),
        meta: Meta::default(),
    };
    let plan = Plan {
        id: "tool".into(),
        name: "Tool".into(),
        version: "2.0.0".into(),
        action: Action::Download {
            url: "https://example.com/tool".into(),
            file_name: "tool".into(),
            size: 9,
            format: Format::Binary,
            check: Check::default(),
        },
        verification: Verification::Unverified,
        notes: Vec::new(),
        elevated: false,
    };
    let get = |_: &str, to: &Path, _: &mut dyn FnMut(u64, u64)| {
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, "version 2").unwrap();
        net::sha256_file(to)
    };
    let download = fetch_with(&get, &plan, &paths, &mut |_| {}).unwrap();
    let host = Host::with_managers(Platform::current().unwrap(), Vec::new());

    let done = complete(&plan, &app, &host, &paths, download, Console::Detached, &mut |_| {}).unwrap();

    assert_eq!(done.receipt.version, "2.0.0");
    assert_eq!(fs::read_to_string(&program).unwrap(), "version 2");
    let note = done.note.unwrap_or_default();
    assert!(note.starts_with("Tool 1.0.0 is still running"), "{note}");
}
