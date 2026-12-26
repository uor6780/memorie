use anyhow::{Context, Result};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Folder with all of Memorie's data: `$MEMORIE_HOME`, else the platform's data folder.
pub fn data_dir() -> Result<PathBuf> {
    if let Some(dir) = var("MEMORIE_HOME") {
        return Ok(dir);
    }
    let base = if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA").or_else(|| var("APPDATA"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    Ok(base
        .context("no data folder found; set MEMORIE_HOME")?
        .join("memorie"))
}

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The nearest ancestor with `.git`, else the folder itself. Always canonical when it exists.
pub fn find_root(start: &Path) -> PathBuf {
    let start = fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let folder = if start.is_file() {
        start.parent().unwrap_or(&start).to_path_buf()
    } else {
        start
    };
    folder
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or(folder)
}

/// Stable id of a project, from its canonical root.
pub fn project_id(root: &Path) -> String {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex()[..16].to_owned()
}

pub fn db_path(root: &Path) -> Result<PathBuf> {
    Ok(data_dir()?
        .join("projects")
        .join(project_id(root))
        .join("memory.db"))
}

/// Creates a folder of Memorie's for this user only, and closes one of the user's that was left open to others.
pub fn private_dir(dir: &Path) -> Result<()> {
    create_private_dir(dir)?;
    if is_mine(dir) { make_private(dir) } else { Ok(()) }
}

#[cfg(unix)]
fn is_mine(path: &Path) -> bool {
    unsafe extern "C" {
        safe fn geteuid() -> u32;
    }
    fs::metadata(path).is_ok_and(|found| std::os::unix::fs::MetadataExt::uid(&found) == geteuid())
}

#[cfg(not(unix))]
fn is_mine(_: &Path) -> bool {
    true
}

pub(crate) fn create_private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .with_context(|| format!("cannot create {}", dir.display()))
}

pub(crate) fn private_file(options: &mut fs::OpenOptions, path: &Path) -> Result<fs::File> {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
    options
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))
}

/// Takes access away from other users when a folder or file of Memorie's was left open to them.
pub(crate) fn make_private(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(path)
            && metadata.permissions().mode() & 0o077 != 0
        {
            let mode = if metadata.is_dir() { 0o700 } else { 0o600 };
            fs::set_permissions(path, fs::Permissions::from_mode(mode))
                .with_context(|| format!("cannot protect {}", path.display()))?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// The home folder and what holds it, the disk itself, system folders and Memorie's own data.
pub fn is_off_limits(folder: &Path) -> bool {
    const SYSTEM: &[&str] = &[
        "/System", "/Library", "/Applications", "/bin", "/sbin", "/etc", "/private/etc", "/dev", "/proc",
        "/sys", "/usr/bin", "/usr/lib", "/usr/sbin", "/usr/share",
    ];
    const SHARED: &[&str] = &[
        "/usr", "/usr/local", "/opt", "/var", "/private", "/private/var", "/tmp", "/private/tmp", "/home",
        "/Users", "/Volumes", "/mnt", "/media", "/root",
    ];
    let real = |path: PathBuf| fs::canonicalize(&path).unwrap_or(path);
    let variable = |name: &str| env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    folder.parent().is_none()
        || ["HOME", "USERPROFILE"]
            .iter()
            .filter_map(|name| variable(name))
            .any(|home| real(home).starts_with(folder))
        || ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(|name| variable(name))
            .any(|system| folder.starts_with(real(system)))
        || data_dir().is_ok_and(|data| folder.starts_with(real(data)))
        || SYSTEM.iter().any(|system| folder.starts_with(system))
        || SHARED.iter().any(|shared| folder == Path::new(shared))
}

/// Whether the folder is in the system's temporary space. When Memorie's own data is there too, as in
/// a trial run, projects in it count like any other.
pub fn is_temporary(folder: &Path) -> bool {
    let real = |path: PathBuf| fs::canonicalize(&path).unwrap_or(path);
    let mut places = vec![real(env::temp_dir())];
    if cfg!(unix) {
        places.extend(["/tmp", "/var/tmp", "/var/folders"].map(|place| real(place.into())));
    }
    let is_inside = |path: &Path| places.iter().any(|place| path.starts_with(place));
    is_inside(folder) && !data_dir().is_ok_and(|data| is_inside(&existing(&data)))
}

/// The path with its links resolved, also when its last folders do not exist yet.
pub(crate) fn existing(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|dir| Some(fs::canonicalize(dir).ok()?.join(path.strip_prefix(dir).ok()?)))
        .unwrap_or_else(|| path.to_path_buf())
}

/// Whether files with this name usually hold keys or passwords, such as `.env` or `server.pem`.
pub fn holds_secrets(path: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "env", "asc", "gpg", "kdbx", "tfvars",
        "tfstate",
    ];
    const NAMES: &[&str] = &[".npmrc", ".pypirc", ".netrc", ".pgpass", ".htpasswd", ".git-credentials", ".envrc", ".dockercfg", "kubeconfig"];
    const SETTINGS: &[&str] = &["yaml", "yml", "json", "toml", "ini", "properties", "txt"];
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, ""));
    let example = ["example", "sample", "template"].contains(&extension);
    !example
        && (EXTENSIONS.contains(&extension)
            || NAMES.contains(&name.as_str())
            || name.contains(".env.")
            || name.starts_with("credentials")
            || name.starts_with("service-account")
            || name.starts_with("service_account")
            || stem == "secrets"
            || name.starts_with("secrets.") && SETTINGS.contains(&extension)
            || name.contains(".tfstate.")
            || name == "secrets"
            || name.starts_with("id_") && matches!(extension, "" | "txt" | "bak" | "old"))
}

/// Whether a path is one line of plain text. Any other name could write lines of its own among those an agent
/// reads, so such a file is left out wherever files enter.
pub fn is_plain_path(path: &str) -> bool {
    !path.chars().any(|letter| letter.is_control() || matches!(letter, '\u{2028}' | '\u{2029}'))
}
