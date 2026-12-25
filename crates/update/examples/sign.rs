//! Signs a release: `sign key` makes the key once and writes its public half in the source; `sign <folder>` writes
//! `latest.json` and `latest.json.sig` next to `Memorie.tar.gz`. The private key is never printed.

use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signer, SigningKey};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

const FILE: &str = "Memorie.tar.gz";

fn private() -> Result<PathBuf> {
    Ok(env::home_dir().context("no home folder")?.join(".config/memorie-release/update.key"))
}

fn load() -> Result<SigningKey> {
    let path = private()?;
    let bytes = fs::read(&path).context("there is no release key on this computer")?;
    ensure!(path.metadata()?.permissions().mode() & 0o077 == 0, "the release key is open to others; chmod 600 it");
    Ok(SigningKey::from_bytes(&bytes.as_slice().try_into().context("the release key is damaged")?))
}

fn main() -> Result<()> {
    let wanted = env::args().nth(1).context("usage: sign key | sign <folder>")?;
    if wanted == "key" {
        let path = private()?;
        if !path.exists() {
            let folder = path.parent().context("no folder")?;
            fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
            let mut seed = [0; 32];
            fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
            fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?.write_all(&seed)?;
        }
        let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/release.pub");
        fs::write(&public, load()?.verifying_key().to_bytes())?;
        println!("The public key is in crates/update/src/release.pub");
        return Ok(());
    }
    let folder = PathBuf::from(wanted);
    let archive = folder.join(FILE);
    let latest = update::Latest {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        file: FILE.to_owned(),
        size: archive.metadata().context("there is no Memorie.tar.gz")?.len(),
        sha256: update::sha256(fs::File::open(&archive)?)?,
    };
    let text = serde_json::to_vec_pretty(&latest)?;
    let signature = load()?.sign(&text).to_bytes();
    // With another key, every installed app would refuse the release.
    update::read(&update::KEY, &text, &signature).context("this key is not the one in the program")?;
    fs::write(folder.join("latest.json"), text)?;
    fs::write(folder.join("latest.json.sig"), signature)?;
    println!("Signed Memorie {}: latest.json and latest.json.sig", latest.version);
    Ok(())
}
