mod ahead;
#[cfg(test)]
mod finish_tests;
mod launch;
mod launcher;
#[cfg(test)]
mod layout_tests;
mod place;
mod plan;
mod running;
#[cfg(test)]
mod running_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unattended_tests;

pub use ahead::fetch_ahead;
pub use launch::launch;
use launch::open_installer;
use place::*;
pub(crate) use place::{make_executable, rename_patiently};
pub(crate) use plan::download_action;
pub use plan::{
    Action, Asks, Check, Host, PackageJob, Plan, adopt, no_answer, plan, plan_asking, plan_for, plan_for_asking,
};
#[cfg(test)]
use plan::{adopt_if_present, adopting, plan_with};

use crate::archive::{self, Extracted};
use crate::assets::{self, Asset, Filter, Format, Resolution};
use crate::config::Config;
use crate::console;
use crate::manifest::{Kind, Source, url_file_name};
use crate::oxidize::Present;
use crate::paths::Paths;
use crate::pkgmgr::{CommandLine, Manager, Task, TimedOut, which};
use crate::platform::{Os, Platform};
use crate::policy::Block;
use crate::receipts::{self, InstalledBy, Method, Receipt, Verification};
use crate::registry::{App, Index};
use crate::{Error, Result, bail, io_at, net, start_menu, version};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    Download {
        done: u64,
        total: u64,
    },
    Verify,
    Extract,
    Install,
    Run(String),
    /// What the command started by `Run` has printed so far.
    Output(crate::console::Output),
    /// The download of [`fetch_ahead`] failed, before its turn to be placed.
    Failed(String),
}

/// Where a package manager's output goes while [`complete`] waits for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Console {
    /// The user's terminal, where they can also answer it.
    Terminal,
    /// Apart from this program, which hears nothing of it.
    Detached,
    /// [`Progress::Output`], or `Detached` for a manager whose questions the user must be able to answer.
    Watched,
}

impl Console {
    // EXTERNAL: WinGet and Scoop can ask a question, like whether the user accepts an agreement, and a watched
    // command has no input to answer it with.
    fn fit_for(self, manager: Manager, os: Os) -> Console {
        match (self, manager, os) {
            (Console::Watched, Manager::Winget | Manager::Scoop, Os::Windows) => Console::Detached,
            _ => self,
        }
    }
}

fn run_manager(cmd: &CommandLine, console: Console, paths: &Paths, progress: &mut dyn FnMut(Progress)) -> Result<()> {
    match console {
        Console::Terminal => cmd.run(true),
        Console::Detached => cmd.run(false),
        Console::Watched => {
            let askpass = console::askpass(&paths.cache)?;
            cmd.run_watched(askpass.as_deref(), &mut |out| progress(Progress::Output(out)))
        }
    }
}

pub(crate) struct Cleanup(pub(crate) PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const STAGE_MAX_AGE: u64 = 24 * 60 * 60;
const INSTALLER_MAX_AGE: u64 = 7 * 24 * 60 * 60;

/// Delete staging folders interrupted installs left behind and installers
/// kept long enough.
pub fn tidy(paths: &Paths) {
    tidy_at(paths, receipts::now());
}

fn tidy_at(paths: &Paths, now: u64) {
    let old = |time: u64, max: u64| now.saturating_sub(time) > max;
    for e in fs::read_dir(&paths.staging).into_iter().flatten().flatten() {
        let started = e.file_name().to_str().and_then(|n| n.rsplit('-').next()?.parse().ok());
        if started.is_some_and(|t| old(t, STAGE_MAX_AGE)) {
            let _ = remove_path(&e.path());
        }
    }
    for e in fs::read_dir(&paths.downloads).into_iter().flatten().flatten() {
        let modified = |m: std::io::Result<fs::Metadata>| m.ok()?.modified().ok();
        let newest = fs::read_dir(e.path())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| modified(f.metadata()))
            .max()
            .or_else(|| modified(e.metadata()));
        let secs = newest.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        if secs.is_some_and(|t| old(t.as_secs(), INSTALLER_MAX_AGE)) {
            let _ = remove_path(&e.path());
        }
    }
}

fn sanitize_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._+-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() { "download".into() } else { s }
}

pub(crate) struct ChecksumFetch(Option<JoinHandle<Option<String>>>);

impl ChecksumFetch {
    pub(crate) fn start(check: &Check) -> Self {
        let url = check.checksum_file.as_ref().filter(|_| check.pinned.is_none());
        ChecksumFetch(url.map(|(url, _)| {
            let url = url.clone();
            thread::spawn(move || {
                net::get_text(&url)
                    .or_else(|_| {
                        thread::sleep(Duration::from_millis(500));
                        net::get_text(&url)
                    })
                    .ok()
            })
        }))
    }

    pub(crate) fn verify(self, check: &Check, original_name: &str, actual: &str) -> Result<Verification> {
        let text = self.0.and_then(|h| h.join().ok().flatten());
        verify_with(check, text.as_deref(), original_name, actual)
    }
}

fn verify_with(check: &Check, checksum_text: Option<&str>, original_name: &str, actual: &str) -> Result<Verification> {
    let mismatch = || {
        Error::new(format!(
            "{original_name} does not match its published checksum. It may have been corrupted or tampered with, so it was deleted and nothing was installed."
        ))
    };
    if let Some(pin) = &check.pinned {
        return if pin.eq_ignore_ascii_case(actual) {
            Ok(Verification::RegistryPin)
        } else {
            Err(mismatch())
        };
    }
    let mut result = Verification::Unverified;
    if let Some((_, single)) = &check.checksum_file
        && let Some(expected) = checksum_text.and_then(|t| assets::parse_checksum(t, original_name, *single))
    {
        if !expected.eq_ignore_ascii_case(actual) {
            return Err(mismatch());
        }
        result = Verification::PublisherChecksum;
    }
    if let Some(d) = check.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        if !d.eq_ignore_ascii_case(actual) {
            return Err(mismatch());
        }
        if result == Verification::Unverified {
            result = Verification::GithubDigest;
        }
    }
    Ok(result)
}

fn keeps_promise(planned: Verification, actual: Verification, file_name: &str) -> Result<()> {
    if planned.is_verified() && !actual.is_verified() {
        bail!(
            "The published checksum for {file_name} could not be read, so the download was not checked and nothing was installed. Try again later."
        );
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Installed {
    pub receipt: Receipt,
    /// What the user should know: old names that still open the old version, or
    /// that the old version is still running.
    pub note: Option<String>,
}

/// A finished download in a staging folder of its own. Nothing about it is
/// trusted yet: [`complete`] checks it right before it is used.
pub struct Download {
    stage: Cleanup,
    file: PathBuf,
    sha256: String,
    sums: ChecksumFetch,
}

fn stage(paths: &Paths, id: &str) -> Result<Cleanup> {
    fs::create_dir_all(&paths.staging).map_err(io_at("create", &paths.staging))?;
    let mut number = 0;
    loop {
        let name = format!("{id}-{}-{number}-{}", std::process::id(), receipts::now());
        let dir = paths.staging.join(name);
        match fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            made => return made.map(|()| Cleanup(dir.clone())).map_err(io_at("create", &dir)),
        }
    }
}

/// Download what `plan` installs, and nothing more. `None` when a package
/// manager does the work. May run for several plans at once.
pub fn fetch(plan: &Plan, paths: &Paths, progress: &mut dyn FnMut(Progress)) -> Result<Option<Download>> {
    fetch_with(&net::download, plan, paths, progress)
}

type Get<'a> = &'a dyn Fn(&str, &Path, &mut dyn FnMut(u64, u64)) -> Result<String>;

fn fetch_with(
    get: Get<'_>,
    plan: &Plan,
    paths: &Paths,
    progress: &mut dyn FnMut(Progress),
) -> Result<Option<Download>> {
    let Action::Download {
        url, file_name, check, ..
    } = &plan.action
    else {
        return Ok(None);
    };
    let stage = stage(paths, &plan.id)?;
    let file = stage.0.join("dl").join(sanitize_file_name(file_name));
    let sums = ChecksumFetch::start(check);
    let sha256 = get(url, &file, &mut |done, total| {
        progress(Progress::Download { done, total })
    })?;
    Ok(Some(Download {
        stage,
        file,
        sha256,
        sums,
    }))
}

pub fn execute(
    plan: &Plan,
    app: &App,
    host: &Host,
    paths: &Paths,
    console: Console,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed> {
    tidy(paths);
    let download = fetch(plan, paths, progress)?;
    complete(plan, app, host, paths, download, console, progress)
}

/// Verify what [`fetch`] downloaded for `plan` and put it in place, or let the
/// package manager do its work. Only one at a time.
pub fn complete(
    plan: &Plan,
    app: &App,
    host: &Host,
    paths: &Paths,
    download: Option<Download>,
    console: Console,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed> {
    let before = receipts::load(paths, &plan.id);
    let base = Receipt {
        id: plan.id.clone(),
        name: plan.name.clone(),
        version: plan.version.clone(),
        method: Method::Managed { format: Format::Binary },
        source: String::new(),
        verification: plan.verification,
        installed_at: receipts::now(),
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: app.manifest.gui,
        replaces: before.as_ref().map(|r| r.replaces.clone()).unwrap_or_default(),
        copies: Default::default(),
        sha256: None,
    };

    let running = before.as_ref().and_then(|r| running::Running::before_update(r, paths));

    let _turn;
    let receipt = match &plan.action {
        Action::Package { manager, package, job } => {
            if let Some(task) = job.task() {
                let cmd = manager.command(task, package)?;
                check_copy(*job, &plan.name, *manager, || manager.has_installed(package))?;
                progress(Progress::Run(cmd.display()));
                let console = console.fit_for(*manager, host.platform.os);
                run_manager(&cmd, console, paths, progress)?;
            } else {
                check_copy(*job, &plan.name, *manager, || manager.has_installed(package))?;
            }
            // EXTERNAL: a package manager can be behind the project's latest release.
            let version = manager.installed_version(package).unwrap_or(base.version.clone());
            _turn = take_turn(paths);
            Receipt {
                version,
                method: Method::Package {
                    manager: *manager,
                    package: package.clone(),
                    installed_by: installed_by(*job, before.as_ref()),
                },
                source: format!("{}:{package}", manager.key()),
                verification: Verification::PackageManager,
                ..base
            }
        }
        Action::Download {
            url,
            file_name,
            format,
            check,
            ..
        } => {
            let Some(Download {
                stage: cleanup,
                file: dl,
                sha256: sha,
                sums,
            }) = download
            else {
                bail!("{file_name} was not downloaded");
            };
            let stage = &cleanup.0;
            progress(Progress::Verify);
            if net::sha256_file(&dl)? != sha {
                bail!("{file_name} changed on disk after it was downloaded, so nothing was installed.");
            }
            check.refuse_pulled(&plan.name, &sha)?;
            let verification = sums.verify(check, file_name, &sha)?;
            keeps_promise(plan.verification, verification, file_name)?;
            let base = Receipt {
                source: url.clone(),
                verification,
                sha256: Some(sha.to_lowercase()),
                ..base
            };
            let content = stage.join("content");
            match format {
                f if f.is_archive() => {
                    progress(Progress::Extract);
                    let files = archive::extract(&dl, *f, &content)?;
                    let (content, files) = open_nested(content, files, stage.join("inner"))?;
                    progress(Progress::Install);
                    _turn = take_turn(paths);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &files,
                        Receipt {
                            method: Method::Managed { format: *f },
                            ..base
                        },
                    )?
                }
                Format::Binary | Format::AppImage => {
                    let stem = app.manifest.binaries.first().map(String::as_str).unwrap_or(&plan.id);
                    let name = if *format == Format::AppImage {
                        format!("{stem}.AppImage")
                    } else {
                        format!("{stem}{}", host.platform.exe_suffix())
                    };
                    fs::create_dir_all(&content).map_err(io_at("create", &content))?;
                    let exe = content.join(&name);
                    fs::rename(&dl, &exe).map_err(io_at("move the download to", &exe))?;
                    make_executable(&exe)?;
                    let files = [Extracted {
                        path: PathBuf::from(name),
                        executable: true,
                    }];
                    let gui = base.gui || *format == Format::AppImage;
                    progress(Progress::Install);
                    _turn = take_turn(paths);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &files,
                        Receipt {
                            method: Method::Managed { format: *format },
                            gui,
                            ..base
                        },
                    )?
                }
                Format::Dmg => {
                    progress(Progress::Extract);
                    copy_app_from_dmg(&dl, &stage.join("mnt"), &content)?;
                    progress(Progress::Install);
                    _turn = take_turn(paths);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &[],
                        Receipt {
                            method: Method::Managed { format: Format::Dmg },
                            ..base
                        },
                    )?
                }
                Format::Msi | Format::Installer | Format::Pkg | Format::Deb | Format::Rpm => {
                    _turn = take_turn(paths);
                    let dir = paths.downloads.join(&plan.id);
                    let _ = fs::remove_dir_all(&dir);
                    fs::create_dir_all(&dir).map_err(io_at("create", &dir))?;
                    let dest = dir.join(sanitize_file_name(file_name));
                    move_path(&dl, &dest)?;
                    progress(Progress::Run(format!("Opening {}", format.label())));
                    open_installer(&dest, *format)?;
                    let mut receipt = Receipt {
                        method: Method::Assisted { format: *format },
                        files: vec![dir],
                        ..base
                    };
                    keep_old_files(paths, &mut receipt);
                    receipt
                }
                _ => bail!("unsupported format"),
            }
        }
    };
    let mut done = finish(paths, receipt, app)?;
    let still = running.and_then(|r| r.note(&done.receipt));
    done.note = [done.note, still]
        .into_iter()
        .flatten()
        .reduce(|a, b| format!("{a} {b}"));
    Ok(done)
}

fn finish(paths: &Paths, mut receipt: Receipt, app: &App) -> Result<Installed> {
    let moved = crate::replace::refresh(&mut receipt, app);
    let kept = receipts::save(paths, &receipt)?;
    settle(paths, &receipt.id);
    let why = if moved || kept.is_some() {
        crate::replace::sync(paths).err()
    } else {
        None
    };
    let name = &receipt.name;
    let kept = kept.map(|bad| {
        format!(
            "The old receipt of {name} could not be read, so it was kept as {}. \
             If {name} took over old names before, choose them again.",
            bad.display()
        )
    });
    let why = why.map(|why| format!("The old names could not be moved to the new version of {name}. {why}"));
    let note = [kept, why].into_iter().flatten().reduce(|a, b| format!("{a} {b}"));
    Ok(Installed { receipt, note })
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Removal {
    pub removed: Vec<PathBuf>,
    /// Paths in the receipt that Rustyard refused to touch.
    pub kept: Vec<PathBuf>,
    pub message: Option<String>,
    /// The package manager still has another version of the app.
    pub partial: bool,
}

impl Removal {
    pub fn headline(&self, name: &str) -> String {
        if self.partial {
            format!("{name} is only partly uninstalled.")
        } else {
            format!("{name} uninstalled ({} items removed).", self.removed.len())
        }
    }
}

pub fn uninstall(r: &Receipt, paths: &Paths, interactive: bool) -> Result<Removal> {
    let mut out = remove(r, paths, interactive)?;
    let (_, note) = give_back_names(r, paths, true);
    out.message = [out.message, note]
        .into_iter()
        .flatten()
        .reduce(|a, b| format!("{a} {b}"));
    Ok(out)
}

/// [`uninstall`] without [`give_back_names`].
pub fn remove(r: &Receipt, paths: &Paths, interactive: bool) -> Result<Removal> {
    let mut out = Removal::default();
    match &r.method {
        Method::Package { manager, package, .. } => {
            let command = manager.command(Task::Remove, package)?;
            manager.check_removal(package)?;
            command.run(interactive)?;
            if let Some(version) = manager.version_left_behind(package) {
                out.partial = true;
                out.message = Some(format!(
                    "Homebrew removed the newest version, but {version} is still installed. \
                     To remove every version, run `brew uninstall --force {package}` in a terminal."
                ));
            }
        }
        Method::Assisted { format } => {
            if cfg!(windows) && matches!(format, Format::Msi | Format::Installer) {
                let _ = Command::new("explorer").arg("ms-settings:appsfeatures").spawn();
            }
            out.message = Some(format!(
                "{} was installed by the system installer ({}). Remove it from {}.",
                r.name,
                format.label(),
                match format {
                    Format::Msi | Format::Installer => "the list of installed apps, which Rustyard opened",
                    Format::Pkg => "the location the installer chose",
                    _ => "your distribution's software manager",
                }
            ));
        }
        Method::Managed { .. } => {}
    }
    let _turn = take_turn(paths);
    recover(paths, &r.id);
    let saved = receipts::load(paths, &r.id);
    let r = saved.as_ref().unwrap_or(r);
    let (own, kept) = own_files(r, paths);
    out.kept = kept;
    for p in &own {
        clear_left_behind(p.parent(), &aside_prefix(p));
        if r.executables.contains(p) {
            clear_link_left_behind(p);
        }
        if fs::symlink_metadata(p).is_ok() {
            remove_path(p)
                .map_err(|e| Error::new(format!("could not remove {} (is it running?): {e}", p.display())))?;
            out.removed.push(p.clone());
        }
    }
    if cfg!(windows) {
        let _ = fs::remove_dir(&paths.desktop_entries);
    }
    receipts::delete(paths, &r.id)?;
    settle(paths, &r.id);
    Ok(out)
}

fn check_copy(
    job: PackageJob,
    name: &str,
    manager: Manager,
    have: impl FnOnce() -> std::result::Result<bool, TimedOut>,
) -> Result<()> {
    let has = match job {
        PackageJob::Update => return Ok(()),
        PackageJob::Install | PackageJob::Adopt => have().map_err(|TimedOut| Error::new(no_answer(manager, name)))?,
    };
    match (job, has) {
        (PackageJob::Install, true) => bail!(
            "{name} is already installed with {0}, but not by Rustyard. Install it again in Rustyard to let Rustyard manage it.",
            manager.label()
        ),
        (PackageJob::Adopt, false) => bail!(
            "{name} is no longer installed with {}. Install it again in Rustyard.",
            manager.label()
        ),
        _ => Ok(()),
    }
}

fn installed_by(job: PackageJob, before: Option<&Receipt>) -> Option<InstalledBy> {
    match job {
        PackageJob::Install => Some(InstalledBy::Rustyard),
        PackageJob::Adopt => Some(InstalledBy::User),
        PackageJob::Update => match before?.method {
            Method::Package { installed_by, .. } => installed_by,
            _ => None,
        },
    }
}

/// [`stop_managing`] without [`give_back_names`].
pub fn forget(r: &Receipt, paths: &Paths) -> Result<()> {
    let _turn = take_turn(paths);
    receipts::delete(paths, &r.id)?;
    settle(paths, &r.id);
    Ok(())
}

/// Forget an app its package manager keeps, and give back its old names. The
/// app itself is not touched. What to tell the user.
pub fn stop_managing(r: &Receipt, paths: &Paths) -> Result<String> {
    let Method::Package { manager, .. } = &r.method else {
        bail!(
            "No package manager has {}, so nothing else would update or remove it. Uninstall it instead.",
            r.name
        );
    };
    forget(r, paths)?;
    let said = format!(
        "Rustyard no longer manages {}. It is still installed with {}.",
        r.name,
        manager.label()
    );
    Ok(match give_back_names(r, paths, true) {
        (_, Some(note)) => format!("{said} {note}"),
        (_, None) => said,
    })
}

/// Give back the old names of the removed `r`. The app is gone either way, so
/// this never fails: whether a name may be left, and what to say. Rustyard
/// itself `stays` or not, and can then try again.
pub fn give_back_names(r: &Receipt, paths: &Paths, stays: bool) -> (bool, Option<String>) {
    let done = if let Some(note) = crate::replace::uninstall_note(paths, &r.name) {
        crate::replace::release(paths, r).map(|changed| changed.then_some(note))
    } else if !r.replaces.is_empty() || crate::replace::behind(paths) {
        crate::replace::sync(paths).map(|_| None)
    } else {
        Ok(None)
    };
    match done {
        Ok(note) => (false, note),
        Err(why) => {
            let (left, note) = crate::replace::left_note(paths, r, &why, stays);
            (left, Some(note))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub id: String,
    pub name: String,
    pub installed: String,
    pub latest: String,
}

/// Whether a plan may run without the user approving it.
pub fn unattended(plan: &Plan) -> bool {
    !plan.elevated
        && plan.verification.is_verified()
        && matches!(
            plan.action,
            Action::Download {
                format: Format::Zip | Format::TarGz | Format::TarXz | Format::Binary | Format::AppImage,
                ..
            }
        )
}

/// When a package manager installed an older version than `latest`: says so,
/// for the message after installing.
pub fn behind(r: &Receipt, latest: &str) -> Option<String> {
    let Method::Package { manager, .. } = &r.method else {
        return None;
    };
    version::is_newer(latest, &r.version).then(|| {
        format!(
            "{} does not have {} yet, so {} {} is installed. Update again later.",
            manager.label(),
            version::display(latest),
            r.name,
            version::display(&r.version)
        )
    })
}

/// Updates known from the (synced) index; costs no network requests.
pub fn updates(index: &Index, installed: &[Receipt]) -> Vec<Update> {
    installed
        .iter()
        .filter_map(|r| {
            let latest = index.app(&r.id)?.meta.latest_version.clone()?;
            if index.block(&r.id, Some(&latest), None).is_some() {
                return None;
            }
            version::is_newer(&latest, &r.version).then(|| Update {
                id: r.id.clone(),
                name: r.name.clone(),
                installed: r.version.clone(),
                latest,
            })
        })
        .collect()
}
