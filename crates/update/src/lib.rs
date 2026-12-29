//! Brings the newest version of the app. Nothing is trusted before the signature of `latest.json` is checked with
//! the key below, and the app in use is replaced in one step or not at all.

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{self, Child, Command, Stdio},
    thread,
    time::Duration,
};

/// The public half of the release key. The private half never comes near this repository.
pub const KEY: [u8; 32] = *include_bytes!("release.pub");
pub const BUNDLE_ID: &str = "app.memorie.desktop";
const SITE: &str = "https://getmemorie.pages.dev";
/// The time between two turns, in milliseconds.
const TURN: i64 = 3 * 60 * 60 * 1000;
/// How often a program that stays open looks whether it is time for one.
const LOOK: Duration = Duration::from_secs(60 * 60);
const MAX_MANIFEST: u64 = 4096;
const MAX_ARCHIVE: u64 = 200 << 20;
const CHECKED: &str = "update.checked";
const OFF: &str = "update.off";
const STAGE: &str = ".memorie-update.";
/// The folder of `install.sh`.
const INSTALL: &str = ".memorie-install.";
/// Nothing that is still in use is this old.
const LEFT: Duration = Duration::from_secs(60 * 60);

/// What `latest.json` says.
#[derive(Debug, Serialize, Deserialize)]
pub struct Latest {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

/// Reads the manifest, only when `signature` is the one of `key` for exactly these bytes.
pub fn read(key: &[u8; 32], text: &[u8], signature: &[u8]) -> Result<Latest> {
    let signature = Signature::from_slice(signature).context("the signature of latest.json is not valid")?;
    VerifyingKey::from_bytes(key)?
        .verify_strict(text, &signature)
        .map_err(|_| anyhow::anyhow!("the signature of latest.json is not valid; nothing was installed"))?;
    let latest: Latest = serde_json::from_slice(text).context("latest.json is not valid")?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    ensure!(latest.file.starts_with(|c: char| c.is_ascii_alphanumeric()) && latest.file.chars().all(is_plain), "latest.json names a wrong file");
    ensure!(version(&latest.version).is_some(), "latest.json has a wrong version");
    ensure!(latest.size <= MAX_ARCHIVE, "the download is too large");
    Ok(latest)
}

/// A version, in an order where `1.2.0-beta` comes before `1.2.0`.
pub fn version(text: &str) -> Option<(u64, u64, u64, bool)> {
    let (numbers, is_final) = text.split_once('-').map_or((text, true), |(numbers, _)| (numbers, false));
    let mut numbers = numbers.split('.').map(|number| number.parse().ok());
    let found = (numbers.next()??, numbers.next()??, numbers.next()??, is_final);
    numbers.next().is_none().then_some(found)
}

pub fn sha256(mut file: impl Read) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether new versions install themselves.
pub fn is_on() -> bool {
    store::data_dir().is_ok_and(|dir| !dir.join(OFF).exists())
}

pub fn set_on(is_on: bool) -> Result<()> {
    let dir = store::data_dir()?;
    if !is_on {
        store::private_dir(&dir)?;
        fs::write(dir.join(OFF), "")?;
    } else if let Err(error) = fs::remove_file(dir.join(OFF))
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error.into());
    }
    Ok(())
}

fn is_due(text: &str, now: i64) -> bool {
    // A time to come means that the clock was wrong.
    text.trim().parse::<i64>().map_or(true, |last| now - last >= TURN || last > now)
}

/// True for one caller each turn, also when several ask at once.
fn claim(dir: &Path, now: i64) -> Result<bool> {
    store::private_dir(dir)?;
    let mut file = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(dir.join(CHECKED))?;
    file.lock()?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    if !is_due(&text, now) {
        return Ok(false);
    }
    file.set_len(0)?;
    file.rewind()?;
    write!(file, "{now}")?;
    Ok(true)
}

/// Whether a turn may run: the data is not that of a trial run.
fn is_real(dir: &Path) -> bool {
    let temporary = fs::canonicalize(env::temp_dir()).unwrap_or_else(|_| env::temp_dir());
    let real = dir.ancestors().find_map(|dir| fs::canonicalize(dir).ok()).unwrap_or_default();
    let is_trial = [temporary.as_path(), Path::new("/private/tmp"), Path::new("/private/var")].iter().any(|place| real.starts_with(place));
    !is_trial
}

/// Starts a turn, `memorie update --auto`, in a process of its own when it is time, so that whoever calls does not wait. A
/// program outside the app takes it too: it does not update itself, but it repairs what agents need.
pub fn start() -> Option<Child> {
    let dir = store::data_dir().ok()?;
    if !is_real(&dir)
        || !is_due(&fs::read_to_string(dir.join(CHECKED)).unwrap_or_default(), store::now())
    {
        return None;
    }
    let mut command = Command::new(env::current_exe().ok()?);
    command.args(["update", "--auto"]).current_dir("/");
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // The agent may end the group of its hook when the hook answers.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().ok()
}

/// Goes on starting turns while a program that stays open runs.
pub fn keep() {
    thread::spawn(|| {
        loop {
            if let Some(mut turn) = start() {
                let _ = turn.wait();
            }
            thread::sleep(LOOK);
        }
    });
}

/// The check of one turn. `launchers` are the commands that agents run.
pub fn auto(launchers: &[PathBuf]) -> Result<()> {
    let dir = store::data_dir()?;
    if !is_real(&dir) {
        return Ok(());
    }
    // The turn is taken also when nothing can be updated: the repairs go with it.
    if claim(&dir, store::now())? {
        let place = Place::current(launchers)?;
        if is_on() {
            place.update()?;
        } else {
            place.lock()?;
        }
    }
    Ok(())
}

/// What an update has done so far.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Step {
    /// There is a newer version, and its download starts.
    Newer,
    /// The new app is in its place.
    Installed,
}

/// The check each time the app opens, whenever the last turn was. The app waits for what `tell` says.
pub fn open(launchers: &[PathBuf], tell: impl Fn(Step)) -> Result<()> {
    let dir = store::data_dir()?;
    if !is_real(&dir) || !is_on() {
        return Ok(());
    }
    Place::current(launchers)?.update_with(exchange, tell)?;
    // Without a connection the next turn tries again.
    store::private_dir(&dir)?;
    fs::write(dir.join(CHECKED), store::now().to_string())?;
    Ok(())
}

/// An app that was put in its folder.
#[derive(Debug, PartialEq)]
pub struct Settled {
    pub app: PathBuf,
    /// False when that version or a newer one was there already.
    pub is_new: bool,
}

/// Puts the app that is running in Applications when it runs from a place it cannot be updated in: `is_passing`, a
/// disk image or where macOS runs a download from, or the Downloads folder. Nothing when it is in a good place.
pub fn settle(is_passing: bool) -> Result<Option<Settled>> {
    if !cfg!(target_os = "macos") || cfg!(debug_assertions) || !is_real(&store::data_dir()?) {
        return Ok(None);
    }
    let exe = env::current_exe()?.canonicalize()?;
    let home = env::home_dir().context("no home folder")?;
    settle_in(&exe, is_passing, &home.join("Downloads"), [Path::new("/Applications"), &home.join("Applications")])
}

fn settle_in(exe: &Path, is_passing: bool, downloads: &Path, [all, own]: [&Path; 2]) -> Result<Option<Settled>> {
    let app = exe.ancestors().nth(3).filter(|app| app.extension().is_some_and(|end| end == "app"));
    let Some(app) = app.filter(|app| !app.ancestors().any(|dir| dir.join("CACHEDIR.TAG").exists())) else { return Ok(None) };
    let is_downloaded = app.starts_with(downloads);
    if !(is_passing || is_downloaded) || info(app, "CFBundleIdentifier")? != BUNDLE_ID {
        return Ok(None);
    }
    // As `install.sh` chooses: an app already in the home folder is replaced there, instead of adding a second one.
    let there = |folder: &Path| folder.join("Memorie.app").exists();
    let folder = if !can_write(all) || (!there(all) && there(own)) { own } else { all };
    let (target, is_new) = match put(app, folder) {
        Err(error) if folder == all && !error.is::<Busy>() => put(app, own).map_err(|_| error)?,
        done => done?,
    };
    // It was moved, so no second copy stays behind. A disk image cannot change, and is not touched.
    if is_downloaded && !is_passing {
        let _ = fs::remove_dir_all(app);
    }
    Ok(Some(Settled { app: target, is_new }))
}

/// Another process is at work on the app.
#[derive(Debug)]
struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("another update is under way; nothing was changed")
    }
}

impl std::error::Error for Busy {}

/// Copies the app to `folder`, in one step. Says where it is, and false when what was there is whole and not older.
fn put(app: &Path, folder: &Path) -> Result<(PathBuf, bool)> {
    fs::create_dir_all(folder)?;
    ensure!(can_write(folder), "cannot write to {}", folder.display());
    let target = folder.join("Memorie.app");
    // Two first openings at once would meet here, with no app to lock yet.
    let turn = fs::File::open(folder)?;
    ensure!(turn.try_lock().is_ok(), Busy);
    let lock = target.exists().then(|| fs::File::open(&target)).transpose()?;
    if let Some(lock) = &lock {
        ensure!(info(&target, "CFBundleIdentifier")? == BUNDLE_ID, "{} is a different app", target.display());
        let of = |app: &Path| info(app, "CFBundleShortVersionString").map(|text| version(&text));
        if of(&target)? >= of(app)? && verify(&target).is_ok() {
            return Ok((target, false));
        }
        ensure!(can_write(&target), "cannot replace {}", target.display());
        ensure!(lock.try_lock().is_ok(), Busy);
    }
    let stage = Stage::new(folder)?;
    let new = stage.0.join("Memorie.app");
    // The person has already allowed this app, which is running, so its copy is not asked about again. `--noqtn` alone
    // leaves the mark of a download, which is an extended attribute too.
    run(Command::new("/usr/bin/ditto").args(["--norsrc", "--noextattr", "--noqtn"]).arg(app).arg(&new))?;
    verify(&new).context("the copy is not whole")?;
    if lock.is_some() { exchange(&new, &target)? } else { fs::rename(&new, &target)? }
    Ok((target, true))
}

/// Checks and installs now. Says what happened.
pub fn now(launchers: &[PathBuf]) -> Result<String> {
    Place::current(launchers)?.update()
}

/// Only says whether there is a newer version.
pub fn check() -> Result<String> {
    let place = Place::current(&[])?;
    let own = place.version()?;
    let latest = place.latest()?;
    Ok(if version(&latest.version) > version(&own) {
        format!("Memorie {} is available; this is {own}. 'memorie update' installs it.", latest.version)
    } else {
        format!("Memorie {own} is up to date.")
    })
}

/// The installed app this program belongs to.
fn app() -> Result<PathBuf> {
    ensure!(cfg!(target_os = "macos"), "updates are only for the macOS app");
    ensure!(!cfg!(debug_assertions), "this is a development build, which does not update itself");
    let exe = env::current_exe()?;
    // For a downloaded app, agents run a copy, and the file next to it says where it came from.
    let origin = fs::read_to_string(exe.with_extension("origin")).map(PathBuf::from).unwrap_or_else(|_| exe.clone());
    app_of(&origin.canonicalize().unwrap_or(exe.canonicalize()?))
}

fn app_of(exe: &Path) -> Result<PathBuf> {
    let app = exe.ancestors().nth(3).filter(|app| app.ends_with("Memorie.app") && exe.starts_with(app.join("Contents/MacOS")));
    let app = app.context("this copy of Memorie is not in an installed app, so it does not update itself")?;
    ensure!(!app.ancestors().any(|dir| dir.join("CACHEDIR.TAG").exists()), "this is a development build, which does not update itself");
    let has = |name: &str| app.components().any(|part| part.as_os_str() == name);
    ensure!(!has("AppTranslocation") && !has(".Trash"), "Move Memorie to the Applications folder first, then update");
    Ok(app.to_owned())
}

/// What is updated, and from where. Only `current` makes one outside the tests, always with the site and the key.
struct Place {
    app: PathBuf,
    base: String,
    protocol: &'static str,
    key: [u8; 32],
    launchers: Vec<PathBuf>,
}

impl Place {
    fn current(launchers: &[PathBuf]) -> Result<Self> {
        Ok(Self { app: app()?, base: SITE.to_owned(), protocol: "=https", key: KEY, launchers: launchers.to_vec() })
    }

    fn version(&self) -> Result<String> {
        ensure!(info(&self.app, "CFBundleIdentifier")? == BUNDLE_ID, "{} is a different app", self.app.display());
        info(&self.app, "CFBundleShortVersionString")
    }

    fn curl(&self, name: &str, max: u64, seconds: u32) -> Command {
        let mut curl = Command::new("/usr/bin/curl");
        // The first option leaves out the settings of the person's own curl.
        curl.args(["-q", "--proto", self.protocol, "--proto-redir", self.protocol, "--tlsv1.2", "--max-redirs", "3"]);
        curl.args(["--connect-timeout", "20", "--speed-limit", "1", "--speed-time", "60", "-fsSL", "-A", "Memorie"]);
        curl.args(["--max-time", &seconds.to_string(), "--max-filesize", &max.to_string()]);
        curl.arg(format!("{}/{name}", self.base)).stdin(Stdio::null());
        curl
    }

    fn small(&self, name: &str) -> Result<Vec<u8>> {
        let done = self.curl(name, MAX_MANIFEST, 60).output()?;
        ensure!(done.status.success() && done.stdout.len() as u64 <= MAX_MANIFEST, "could not download {}/{name}; nothing was changed", self.base);
        Ok(done.stdout)
    }

    fn latest(&self) -> Result<Latest> {
        // Both at once: the window waits for them.
        let (text, signature) = thread::scope(|scope| {
            let text = scope.spawn(|| self.small("latest.json"));
            let signature = self.small("latest.json.sig");
            (text.join(), signature)
        });
        read(&self.key, &text.map_err(|_| anyhow::anyhow!("could not read latest.json"))??, &signature?)
    }

    fn update(&self) -> Result<String> {
        self.update_with(exchange, |_| ())
    }

    fn folder(&self) -> Result<&Path> {
        self.app.parent().context("the app has no folder")
    }

    /// Keeps other updates away, and removes what one that was killed left behind.
    fn lock(&self) -> Result<fs::File> {
        // The system frees it if this process dies. Another user of the computer meets the same one.
        let lock = fs::File::open(&self.app)?;
        ensure!(lock.try_lock().is_ok(), "another update is under way; nothing was changed");
        let folder = self.folder()?;
        sweep(folder, STAGE, "", Duration::ZERO);
        // These have no lock, so only the old ones are surely left over.
        sweep(folder, INSTALL, "", LEFT);
        for bin in self.launchers.iter().filter_map(|launcher| launcher.parent()) {
            sweep(bin, "memorie.", ".tmp", LEFT);
        }
        Ok(lock)
    }

    fn update_with(&self, exchange: impl Fn(&Path, &Path) -> io::Result<()>, tell: impl Fn(Step)) -> Result<String> {
        let folder = self.folder()?;
        for path in [folder, &self.app] {
            ensure!(can_write(path), "cannot write to {}; nothing was changed", path.display());
        }
        let _lock = self.lock()?;
        let own = self.version()?;
        let latest = self.latest()?;
        if version(&latest.version) <= version(&own) {
            return Ok(format!("Memorie {own} is up to date."));
        }
        tell(Step::Newer);
        let stage = Stage::new(folder)?;
        let new = self.fetch(&latest, &stage.0)?;
        // Someone may have installed by hand meanwhile.
        ensure!(self.version()? == own, "the app changed meanwhile; nothing was changed");
        exchange(&new, &self.app).with_context(|| format!("could not replace {}; it stays as it was", self.app.display()))?;
        tell(Step::Installed);
        let mut said = format!("Updated Memorie from {own} to {}: {}", latest.version, self.app.display());
        for line in self.refresh() {
            said = format!("{said}\n{line}");
        }
        Ok(said)
    }

    /// The new app, next to the old one, after every check.
    fn fetch(&self, latest: &Latest, stage: &Path) -> Result<PathBuf> {
        let archive = stage.join("archive");
        let done = self.curl(&latest.file, latest.size, 900).arg("-o").arg(&archive).output()?;
        ensure!(done.status.success(), "could not download {}; nothing was changed", latest.file);
        ensure!(archive.metadata()?.len() == latest.size, "the download has another size; nothing was installed");
        ensure!(sha256(fs::File::open(&archive)?)? == latest.sha256, "the SHA-256 of the download does not match; nothing was installed");
        run(Command::new("/usr/bin/tar").arg("-xzf").arg(&archive).arg("-C").arg(stage)).context("could not open the download")?;
        let new = stage.join("Memorie.app");
        ensure!(info(&new, "CFBundleIdentifier")? == BUNDLE_ID, "the download is not Memorie; nothing was installed");
        ensure!(info(&new, "CFBundleShortVersionString")? == latest.version, "the download is another version; nothing was installed");
        verify(&new).context("the app's signature is not valid; nothing was installed")?;
        // A version for a newer macOS does not start here.
        run(Command::new(new.join("Contents/MacOS/memorie")).arg("--version")).context("the new version does not run here; nothing was installed")?;
        Ok(new)
    }

    /// Does what `install.sh` does after an update: the launchers, then the agents that are already connected.
    fn refresh(&self) -> Vec<String> {
        let program = self.app.join("Contents/MacOS/memorie");
        let mut said = Vec::new();
        let mut is_used = false;
        for launcher in self.launchers.iter().filter(|launcher| launcher.symlink_metadata().is_ok()) {
            is_used = true;
            if point(launcher, &program).is_err() {
                said.push(format!("Could not update {}. Open Memorie once, so agents use the new version.", launcher.display()));
            }
        }
        if !is_used {
            return said;
        }
        // From a folder that is no project, because a project may have its own connections.
        let call = |args: &[&str]| Command::new(&program).args(args).current_dir("/").stdin(Stdio::null()).output();
        // It knows which parts the person deleted, so they stay out.
        match call(&["install", "--repair"]) {
            Ok(done) if done.status.success() => {
                let text = String::from_utf8_lossy(&done.stdout).into_owned();
                said.extend(text.lines().filter(|line| !line.starts_with("Nothing to repair")).map(str::to_owned));
            }
            _ => said.push(format!("Could not renew your agents. To try again: \"{}\" install --repair", program.display())),
        }
        said
    }
}

/// A folder for the download, on the same disk as the app. It goes away with everything in it.
struct Stage(PathBuf);

impl Stage {
    fn new(folder: &Path) -> Result<Self> {
        // What an update that was killed left behind. Nobody else works here while the app is locked.
        sweep(folder, STAGE, "", Duration::ZERO);
        let stage = folder.join(format!("{STAGE}{}", process::id()));
        fs::create_dir(&stage)?;
        let stage = Self(stage);
        #[cfg(unix)]
        fs::set_permissions(&stage.0, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(stage)
    }
}

/// Removes what has such a name in a folder and has not changed for `age`.
fn sweep(folder: &Path, start: &str, end: &str, age: Duration) {
    for left in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = left.file_name();
        let is_ours = name.to_str().is_some_and(|name| name.starts_with(start) && name.ends_with(end));
        let Ok(found) = left.metadata() else { continue };
        let is_old = age.is_zero() || found.modified().is_ok_and(|at| at.elapsed().is_ok_and(|past| past > age));
        if is_ours && is_old {
            let _ = if found.is_dir() { fs::remove_dir_all(left.path()) } else { fs::remove_file(left.path()) };
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) -> Result<String> {
    let done = command.stdin(Stdio::null()).output()?;
    if !done.status.success() {
        bail!("{}", String::from_utf8_lossy(&done.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned())
}

fn verify(app: &Path) -> Result<()> {
    run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(app)).map(drop)
}

fn info(app: &Path, key: &str) -> Result<String> {
    run(Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")))
        .with_context(|| format!("cannot read {}", app.display()))
}

/// Replaces a launcher in one step, so an agent never finds it missing.
fn point(launcher: &Path, program: &Path) -> io::Result<()> {
    let draft = launcher.with_extension(format!("{}.tmp", process::id()));
    let _ = fs::remove_file(&draft);
    #[cfg(unix)]
    std::os::unix::fs::symlink(program, &draft)?;
    if let Err(error) = fs::rename(&draft, launcher) {
        let _ = fs::remove_file(&draft);
        return Err(error);
    }
    let _ = fs::remove_file(launcher.with_extension("origin"));
    Ok(())
}

#[cfg(unix)]
fn text(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    Ok(std::ffi::CString::new(path.as_os_str().as_bytes())?)
}

#[cfg(unix)]
fn can_write(path: &Path) -> bool {
    // SAFETY: the text ends in a zero and lives until the call ends.
    text(path).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
}

#[cfg(not(unix))]
fn can_write(_: &Path) -> bool {
    false
}

/// The two apps change places in one step of the file system, so there is always an app there. On a disk that cannot do
/// that, the old one steps aside and comes back if the new one does not get in.
fn exchange(new: &Path, app: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let (new, app) = (text(new)?, text(app)?);
        // SAFETY: both texts end in a zero and live until the call ends.
        if unsafe { libc::renamex_np(new.as_ptr(), app.as_ptr(), libc::RENAME_SWAP) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ENOTSUP) {
            return Err(error);
        }
    }
    step_aside(new, app)
}

fn step_aside(new: &Path, app: &Path) -> io::Result<()> {
    let old = new.with_extension("old");
    fs::rename(app, &old)?;
    fs::rename(new, app).inspect_err(|_| {
        let _ = fs::rename(&old, app);
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
