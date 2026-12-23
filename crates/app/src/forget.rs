use crate::command::{is_project_id, registered};
use anyhow::{Context, Result, ensure};
use std::{fs, io::ErrorKind, path::Path};

/// Removes the project from the list, keeps it out until someone adds it by name, and deletes its memory.
/// The project's own files are not touched.
pub fn forget(id: &str) -> Result<String> {
    let project = registered(id)?;
    let data = store::data_dir()?;
    erase(&data, id)?;
    store::registry::remove(id)?;
    // An agent at work may have started it again before the project was out.
    erase(&data, id)?;
    Ok(project.name)
}

fn erase(data: &Path, id: &str) -> Result<()> {
    ensure!(is_project_id(id), "that is not a project");
    let folder = data.join("projects").join(id);
    let info = match fs::symlink_metadata(&folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        info => info?,
    };
    let parent = fs::canonicalize(data.join("projects"))?;
    ensure!(
        info.is_dir() && fs::canonicalize(&folder)? == parent.join(id),
        "the memory of that project is not where it should be, so it was left alone"
    );
    fs::remove_dir_all(&folder).context("cannot delete the memory of that project")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_only_the_folder_of_that_project() {
        let data = tempfile::tempdir().unwrap();
        let (mine, other) = ("0123456789abcdef", "fedcba9876543210");
        for id in [mine, other] {
            fs::create_dir_all(data.path().join("projects").join(id)).unwrap();
            fs::write(data.path().join("projects").join(id).join("memory.db"), "x").unwrap();
        }
        erase(data.path(), mine).unwrap();
        erase(data.path(), mine).unwrap();
        assert!(!data.path().join("projects").join(mine).exists());
        for id in ["", "..", "../projects", other.get(..8).unwrap()] {
            assert!(erase(data.path(), id).is_err(), "{id}");
        }
        assert!(data.path().join("projects").join(other).join("memory.db").exists());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_links() {
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("keep"), "x").unwrap();
        fs::create_dir(data.path().join("projects")).unwrap();
        let id = "0123456789abcdef";
        std::os::unix::fs::symlink(outside.path(), data.path().join("projects").join(id)).unwrap();
        assert!(erase(data.path(), id).is_err());
        assert!(outside.path().join("keep").exists());
    }
}
