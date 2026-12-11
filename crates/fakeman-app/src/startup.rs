//! Opening the database at launch, kept apart from the window so a failure can be shown
//! in it and tested without one.

use std::path::PathBuf;

use anyhow::Context as _;
use fakeman_store::Store;

use crate::state::AppState;

/// What the window starts with: the loaded state, and the reason it runs on an empty
/// in-memory database instead of the file, if it does.
pub struct Startup {
    pub state: AppState,
    pub error: Option<String>,
}

/// Opens and loads the database at `path`, creating its folder. If that fails, the app
/// runs on an empty in-memory database and reports why, rather than not starting.
pub fn open(path: anyhow::Result<PathBuf>) -> Startup {
    let loaded = path.and_then(|path| {
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let store = Store::open(&path).with_context(|| format!("opening {}", path.display()))?;
        AppState::load(store).with_context(|| format!("loading {}", path.display()))
    });
    match loaded {
        Ok(state) => Startup { state, error: None },
        Err(err) => Startup {
            state: AppState::load(
                Store::open_in_memory().expect("an in-memory database always opens"),
            )
            .expect("an empty database always loads"),
            error: Some(format!("{err:#}. Changes will not be saved.")),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::open;

    fn set_user_version(path: &Path, version: u32) {
        let raw = rusqlite::Connection::open(path).unwrap();
        raw.pragma_update(None, "user_version", version).unwrap();
    }

    #[test]
    fn a_new_database_opens_without_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let startup = open(Ok(dir.path().join("nested/fakeman.db")));
        assert!(startup.error.is_none());
        assert_eq!(startup.state.endpoints().len(), 1);
    }

    #[test]
    fn a_newer_database_starts_in_memory_with_an_error_and_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fakeman.db");
        drop(fakeman_store::Store::open(&path).unwrap());
        let newer = fakeman_store::SCHEMA_VERSION + 1;
        set_user_version(&path, newer);
        let bytes = std::fs::read(&path).unwrap();

        let startup = open(Ok(path.clone()));

        let error = startup.error.expect("the failure is reported");
        assert!(
            error.contains("database was created by a newer fakeman"),
            "{error}"
        );
        assert!(error.contains("Changes will not be saved"), "{error}");
        assert!(startup.state.endpoints().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn an_unusable_path_starts_in_memory_with_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-folder");
        std::fs::write(&file, "").unwrap();
        let startup = open(Ok(file.join("fakeman.db")));
        assert!(startup.error.unwrap().contains("not-a-folder"));
        assert!(startup.state.endpoints().is_empty());
    }

    #[test]
    fn a_missing_data_directory_starts_in_memory_with_an_error() {
        let startup = open(Err(anyhow::anyhow!("no OS data directory is available")));
        assert!(startup.error.unwrap().contains("no OS data directory"));
    }
}
