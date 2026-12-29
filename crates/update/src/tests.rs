use super::*;
use ed25519_dalek::{Signer, SigningKey};
use std::{cell::Cell, sync::Barrier, thread};

struct World {
    dir: tempfile::TempDir,
    place: Place,
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn ok(command: &mut Command) {
    let done = command.output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

/// An app whose program lists one connected agent and writes down how it is called.
fn bundle(folder: &Path, version: &str, id: &str, log: &Path) {
    let contents = folder.join("Memorie.app/Contents");
    fs::create_dir_all(contents.join("MacOS")).unwrap();
    let source = folder.join("program.c");
    let code = format!(
        "#include <stdio.h>\n#include <string.h>\nint main(int n, char **a) {{ FILE *f = fopen(\"{}\", \"a\"); \
         for (int i = 1; i < n; i++) fprintf(f, \"%s \", a[i]); fprintf(f, \"\\n\"); fclose(f); return 0; }}",
        log.display()
    );
    fs::write(&source, code).unwrap();
    ok(Command::new("/usr/bin/cc").arg(&source).arg("-o").arg(contents.join("MacOS/memorie")));
    fs::write(
        contents.join("Info.plist"),
        format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string>\
             <key>CFBundleExecutable</key><string>memorie</string><key>CFBundlePackageType</key><string>APPL</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
        ),
    )
    .unwrap();
    ok(Command::new("/usr/bin/codesign").args(["--force", "--deep", "--sign", "-"]).arg(folder.join("Memorie.app")));
}

impl World {
    /// Version 1.0.0 installed, and `version` on the site.
    fn new(version: &str, id: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let folders = ["apps", "new", "site", "bin"].map(|name| root.join(name));
        folders.iter().for_each(|folder| fs::create_dir(folder).unwrap());
        bundle(&folders[0], "1.0.0", BUNDLE_ID, &root.join("old.log"));
        bundle(&folders[1], version, id, &root.join("new.log"));
        ok(Command::new("/usr/bin/tar").arg("-czf").arg(root.join("site/Memorie.tar.gz")).arg("-C").arg(&folders[1]).arg("Memorie.app"));
        std::os::unix::fs::symlink("/nowhere", root.join("bin/memorie")).unwrap();
        let place = Place {
            app: root.join("apps/Memorie.app"),
            base: format!("file://{}/site", root.display()),
            protocol: "=file",
            key: signer().verifying_key().to_bytes(),
            launchers: vec![root.join("bin/memorie"), root.join("bin/unused")],
        };
        let world = Self { dir, place };
        world.publish(version);
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }

    fn publish(&self, version: &str) {
        let archive = self.path("site/Memorie.tar.gz");
        let latest = Latest {
            version: version.into(),
            file: "Memorie.tar.gz".into(),
            size: archive.metadata().unwrap().len(),
            sha256: sha256(fs::File::open(&archive).unwrap()).unwrap(),
        };
        self.sign(&latest);
    }

    fn sign(&self, latest: &Latest) {
        let text = serde_json::to_vec(latest).unwrap();
        fs::write(self.path("site/latest.json.sig"), signer().sign(&text).to_bytes()).unwrap();
        fs::write(self.path("site/latest.json"), text).unwrap();
    }

    /// The update fails for this reason, and the old app is there and whole.
    fn refuses(&self, reason: &str) {
        let error = format!("{:#}", self.place.update().unwrap_err());
        assert!(error.contains(reason), "{error}");
        self.is_untouched();
    }

    fn is_untouched(&self) {
        assert_eq!(self.place.version().unwrap(), "1.0.0");
        ok(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&self.place.app));
        assert_eq!(fs::read_link(self.path("bin/memorie")).unwrap(), Path::new("/nowhere"));
        self.is_clean();
    }

    fn is_clean(&self) {
        let left = fs::read_dir(self.path("apps")).unwrap().flatten().any(|file| file.file_name().to_string_lossy().starts_with(STAGE));
        assert!(!left, "left files behind");
    }
}

#[test]
fn a_good_update_brings_the_app_the_launcher_and_the_agents() {
    let world = World::new("1.0.1", BUNDLE_ID);
    assert!(world.place.update().unwrap().starts_with("Updated Memorie from 1.0.0 to 1.0.1"));
    assert_eq!(world.place.version().unwrap(), "1.0.1");
    assert_eq!(fs::read_link(world.path("bin/memorie")).unwrap(), world.place.app.join("Contents/MacOS/memorie"));
    assert!(!world.path("bin/unused").exists(), "made a launcher that nobody uses");
    assert_eq!(fs::read_to_string(world.path("new.log")).unwrap(), "--version \ninstall --repair \n");
    world.is_clean();
    assert_eq!(world.place.update().unwrap(), "Memorie 1.0.1 is up to date.");
}

#[test]
fn a_bad_signature_stops_it() {
    let mut world = World::new("1.0.1", BUNDLE_ID);
    world.place.key = KEY;
    world.refuses("signature of latest.json");
    world.place.key = signer().verifying_key().to_bytes();
    let text = fs::read_to_string(world.path("site/latest.json")).unwrap();
    fs::write(world.path("site/latest.json"), text.replace("1.0.1", "1.0.2")).unwrap();
    world.refuses("signature of latest.json");
}

#[test]
fn a_changed_archive_stops_it() {
    let world = World::new("1.0.1", BUNDLE_ID);
    let archive = world.path("site/Memorie.tar.gz");
    let mut bytes = fs::read(&archive).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&archive, &bytes).unwrap();
    world.refuses("SHA-256");
    fs::write(&archive, &bytes[..middle]).unwrap();
    world.refuses("size");
}

#[test]
fn only_a_newer_version_is_installed() {
    let world = World::new("1.0.0", BUNDLE_ID);
    assert!(world.place.update().unwrap().contains("up to date"));
    world.publish("0.9.9");
    assert!(world.place.update().unwrap().contains("up to date"));
    world.is_untouched();
    world.publish("1.0.1");
    world.refuses("another version");
    assert!(version("1.10.0") > version("1.9.9") && version("1.0.0") > version("1.0.0-beta"));
}

#[test]
fn another_app_is_not_installed() {
    World::new("1.0.1", "com.example.other").refuses("not Memorie");
}

#[test]
fn a_failed_swap_leaves_the_old_app() {
    let world = World::new("1.0.1", BUNDLE_ID);
    assert!(world.place.update_with(|_, _| Err(io::Error::other("no")), |_| ()).is_err());
    world.is_untouched();
    // The old app is already aside when the new one cannot get in.
    let tried = Cell::new(false);
    let fail = |new: &Path, app: &Path| {
        tried.set(true);
        fs::rename(new, new.with_extension("gone"))?;
        step_aside(new, app)
    };
    assert!(world.place.update_with(fail, |_| ()).is_err() && tried.get());
    world.is_untouched();
    assert!(world.place.update_with(step_aside, |_| ()).is_ok());
    assert_eq!(world.place.version().unwrap(), "1.0.1");
}

#[test]
fn one_at_a_time_and_one_each_turn() {
    let world = World::new("1.0.1", BUNDLE_ID);
    let lock = fs::File::open(&world.place.app).unwrap();
    lock.lock().unwrap();
    world.refuses("another update");
    drop(lock);
    let (dir, gate) = (world.path("data"), Barrier::new(8));
    let count = |now| {
        thread::scope(|scope| {
            let all: Vec<_> = (0..8).map(|_| scope.spawn(|| { gate.wait(); claim(&dir, now).unwrap() })).collect();
            all.into_iter().filter(|_| true).map(|one| one.join().unwrap()).filter(|is_first| *is_first).count()
        })
    };
    assert_eq!([count(TURN), count(2 * TURN - 1), count(2 * TURN), count(1)], [1, 0, 1, 1]);
}

#[test]
fn offline_or_without_permission_nothing_changes() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("1.0.1", BUNDLE_ID);
    fs::rename(world.path("site"), world.path("away")).unwrap();
    world.refuses("could not download");
    fs::rename(world.path("away"), world.path("site")).unwrap();
    fs::set_permissions(world.path("apps"), fs::Permissions::from_mode(0o500)).unwrap();
    world.refuses("cannot write");
    fs::set_permissions(world.path("apps"), fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn builds_and_trials_never_update_themselves() {
    let world = World::new("1.0.1", BUNDLE_ID);
    let exe = world.place.app.join("Contents/MacOS/memorie");
    assert!(app().is_err() && app_of(Path::new("/somewhere/memorie")).is_err());
    assert_eq!(app_of(&exe).unwrap(), world.place.app);
    fs::write(world.path("CACHEDIR.TAG"), "").unwrap();
    assert!(app_of(&exe).is_err());
    assert!(!is_real(&world.path("data")));
}

#[test]
fn it_tells_each_step_only_when_there_is_a_newer_version() {
    let world = World::new("1.0.1", BUNDLE_ID);
    let told = std::cell::RefCell::new(Vec::new());
    let tell = |step| told.borrow_mut().push((step, world.place.version().unwrap()));
    world.place.update_with(exchange, tell).unwrap();
    assert_eq!(*told.borrow(), [(Step::Newer, "1.0.0".to_owned()), (Step::Installed, "1.0.1".to_owned())]);
    // The app that opens again finds nothing newer, so it cannot go round.
    world.place.update_with(exchange, tell).unwrap();
    assert_eq!(told.borrow().len(), 2);
}

#[test]
fn what_a_killed_update_left_goes_away_also_without_a_new_version() {
    let world = World::new("1.0.0", BUNDLE_ID);
    let old = |path: PathBuf| {
        ok(Command::new("/usr/bin/touch").args(["-h", "-t", "202001010000"]).arg(&path));
        path
    };
    let (stage, install) = (world.path("apps/.memorie-update.1"), world.path("apps/.memorie-install.a"));
    fs::create_dir_all(stage.join("Memorie.app")).unwrap();
    fs::create_dir_all(install.join("old.app")).unwrap();
    old(install.clone());
    let draft = world.path("bin/memorie.77.tmp");
    std::os::unix::fs::symlink("/nowhere", &draft).unwrap();
    old(draft.clone());
    // Another process may be using these now, and the last one is not ours.
    let recent = [world.path("apps/.memorie-install.b"), world.path("bin/memorie.78.tmp"), old({
        fs::write(world.path("bin/other.tmp"), "").unwrap();
        world.path("bin/other.tmp")
    })];
    fs::create_dir(&recent[0]).unwrap();
    fs::write(&recent[1], "").unwrap();
    assert!(world.place.update().unwrap().contains("up to date"));
    assert!([stage, install, draft].iter().all(|path| path.symlink_metadata().is_err()));
    assert!(recent.iter().all(|path| path.exists()));
    world.is_untouched();
}

#[test]
fn an_app_opened_from_a_passing_place_goes_to_applications() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("1.0.1", BUNDLE_ID);
    let [apps, own, downloads, image] = ["apps", "own", "downloads", "new"].map(|name| world.path(name));
    let program = |folder: &Path| folder.join("Memorie.app/Contents/MacOS/memorie");
    let settle = |from: &Path, is_passing| settle_in(&program(from), is_passing, &downloads, [&apps, &own]).unwrap();
    // One that is already in a good place stays.
    assert_eq!(settle(&image, false), None);
    ok(Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", "0083;65a00000;Safari;"]).arg(program(&image)));
    // The older copy is replaced, and the image is left as it is.
    assert_eq!(settle(&image, true), Some(Settled { app: world.place.app.clone(), is_new: true }));
    assert_eq!(world.place.version().unwrap(), "1.0.1");
    assert!(program(&image).exists());
    let marks = Command::new("/usr/bin/xattr").arg(program(&apps)).output().unwrap();
    assert!(!String::from_utf8_lossy(&marks.stdout).contains("quarantine"));
    assert_eq!(settle(&image, true), Some(Settled { app: world.place.app.clone(), is_new: false }));
    world.is_clean();
    // From Downloads it is moved, whatever its name, and an older one takes nothing back.
    fs::create_dir(&downloads).unwrap();
    bundle(&downloads, "1.0.0", BUNDLE_ID, &world.path("log"));
    let named = downloads.join("Memorie 2.app");
    fs::rename(downloads.join("Memorie.app"), &named).unwrap();
    let settled = settle_in(&named.join("Contents/MacOS/memorie"), false, &downloads, [&apps, &own]).unwrap();
    assert_eq!(settled, Some(Settled { app: world.place.app.clone(), is_new: false }));
    assert!(!named.exists() && world.place.version().unwrap() == "1.0.1");
    // Without permission, the home folder's.
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o500)).unwrap();
    let settled = settle(&image, true);
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(settled, Some(Settled { app: own.join("Memorie.app"), is_new: true }));
    // A damaged one is replaced, although it is not older.
    fs::write(world.place.app.join("Contents/extra"), "").unwrap();
    assert!(verify(&world.place.app).is_err());
    assert_eq!(settle(&image, true), Some(Settled { app: world.place.app.clone(), is_new: true }));
    // Two at once make no second copy in the other folder.
    fs::remove_dir_all(own.join("Memorie.app")).unwrap();
    fs::remove_dir_all(&world.place.app).unwrap();
    let turn = fs::File::open(&apps).unwrap();
    turn.lock().unwrap();
    assert!(settle_in(&program(&image), true, &downloads, [&apps, &own]).unwrap_err().is::<Busy>());
    assert!(!own.join("Memorie.app").exists());
    drop(turn);
    assert_eq!(settle(&image, true), Some(Settled { app: world.place.app.clone(), is_new: true }));
    // Another app with that name stays, and ours goes to the other folder.
    fs::remove_dir_all(&world.place.app).unwrap();
    bundle(&apps, "0.1.0", "com.example.other", &world.path("log"));
    assert_eq!(settle(&image, true), Some(Settled { app: own.join("Memorie.app"), is_new: true }));
    assert_eq!(info(&world.place.app, "CFBundleIdentifier").unwrap(), "com.example.other");
}
