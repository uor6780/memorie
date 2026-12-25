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
    process::{self, Command, Stdio},
};

/// The public half of the release key. The private half never comes near this repository.
pub const KEY: [u8; 32] = *include_bytes!("release.pub");
pub const BUNDLE_ID: &str = "app.memorie.desktop";
const SITE: &str = "https://getmemorie.pages.dev";
const DAY: i64 = 24 * 60 * 60 * 1000;
const MAX_MANIFEST: u64 = 4096;
const MAX_ARCHIVE: u64 = 200 << 20;
const CHECKED: &str = "update.checked";
const OFF: &str = "update.off";
const STAGE: &str = ".memorie-update.";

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
    text.trim().parse::<i64>().map_or(true, |last| now - last >= DAY || last > now)
}

/// True for one caller a day, also when several ask at once.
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

/// Whether the automatic check may run: it is on, and the data is not that of a trial run.
fn is_wanted(dir: &Path) -> bool {
    let temporary = fs::canonicalize(env::temp_dir()).unwrap_or_else(|_| env::temp_dir());
    let real = dir.ancestors().find_map(|dir| fs::canonicalize(dir).ok()).unwrap_or_default();
    let is_trial = [temporary.as_path(), Path::new("/private/tmp"), Path::new("/private/var")].iter().any(|place| real.starts_with(place));
    !is_trial && !dir.join(OFF).exists()
}

/// Starts the daily check in a process of its own, so that whoever calls does not wait.
pub fn start() {
    let Ok(dir) = store::data_dir() else { return };
    if !is_wanted(&dir)
        || !is_due(&fs::read_to_string(dir.join(CHECKED)).unwrap_or_default(), store::now())
        || app().is_err()
    {
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    let mut command = Command::new(exe);
    command.args(["update", "--auto"]).current_dir("/");
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // The agent may end the group of its hook when the hook answers.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let _ = command.spawn();
}

/// The daily check. `launchers` are the commands that agents run.
pub fn auto(launchers: &[PathBuf]) -> Result<()> {
    let dir = store::data_dir()?;
    if !is_wanted(&dir) {
        return Ok(());
    }
    let place = Place::current(launchers)?;
    if claim(&dir, store::now())? {
        place.update()?;
    }
    Ok(())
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
        read(&self.key, &self.small("latest.json")?, &self.small("latest.json.sig")?)
    }

    fn update(&self) -> Result<String> {
        self.update_with(exchange)
    }

    fn update_with(&self, exchange: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<String> {
        let folder = self.app.parent().context("the app has no folder")?;
        for path in [folder, &self.app] {
            ensure!(can_write(path), "cannot write to {}; nothing was changed", path.display());
        }
        // The system frees it if this process dies. Another user of the computer meets the same one.
        let lock = fs::File::open(&self.app)?;
        ensure!(lock.try_lock().is_ok(), "another update is under way; nothing was changed");
        let own = self.version()?;
        let latest = self.latest()?;
        if version(&latest.version) <= version(&own) {
            return Ok(format!("Memorie {own} is up to date."));
        }
        let stage = Stage::new(folder)?;
        let new = self.fetch(&latest, &stage.0)?;
        // Someone may have installed by hand meanwhile.
        ensure!(self.version()? == own, "the app changed meanwhile; nothing was changed");
        exchange(&new, &self.app).with_context(|| format!("could not replace {}; it stays as it was", self.app.display()))?;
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
        run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&new))
            .context("the app's signature is not valid; nothing was installed")?;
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
        let list = call(&["agents"]).map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).unwrap_or_default();
        for id in list.lines().filter(|line| line.ends_with("  ready in every project")).filter_map(|line| line.split("  ").next()) {
            match call(&["install", id]) {
                Ok(done) if done.status.success() => {
                    let text = String::from_utf8_lossy(&done.stdout).into_owned();
                    said.extend(text.lines().filter(|line| !line.starts_with("Open a new chat")).map(str::to_owned));
                }
                _ => said.push(format!("Could not renew {id}. To try again: \"{}\" install {id}", program.display())),
            }
        }
        said
    }
}

/// A folder for the download, on the same disk as the app. It goes away with everything in it.
struct Stage(PathBuf);

impl Stage {
    fn new(folder: &Path) -> Result<Self> {
        // What an update that was killed left behind. Nobody else works here while the app is locked.
        for left in fs::read_dir(folder)?.flatten().filter(|left| left.file_name().to_string_lossy().starts_with(STAGE)) {
            let _ = fs::remove_dir_all(left.path());
        }
        let stage = folder.join(format!("{STAGE}{}", process::id()));
        fs::create_dir(&stage)?;
        let stage = Self(stage);
        #[cfg(unix)]
        fs::set_permissions(&stage.0, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(stage)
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
