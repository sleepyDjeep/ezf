//! Data folder paths. One place that returns every path under the user data
//! folder (`%APPDATA%/EZF/` on Windows). Tests point it at a temp folder.

use crate::{Result, APP_NAME};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
}

impl DataPaths {
    /// Paths under a chosen root folder (used by tests).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The default root: `%APPDATA%/EZF/` on Windows. On other systems it
    /// falls back to XDG or HOME so the core stays portable.
    pub fn default_root() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join(APP_NAME);
        }
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join(APP_NAME);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join(APP_NAME);
        }
        std::env::temp_dir().join(APP_NAME)
    }

    /// Paths under the real user data folder.
    pub fn for_app() -> Self {
        Self::new(Self::default_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// SQLite database file.
    pub fn db(&self) -> PathBuf {
        self.root.join("ezf.db")
    }

    /// Downloaded cover, header and background art.
    pub fn art(&self) -> PathBuf {
        self.root.join("art")
    }

    /// Theme files (one TOML per theme plus assets).
    pub fn themes(&self) -> PathBuf {
        self.root.join("themes")
    }

    /// Database backups made before migrations and by Back up now.
    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// Create the folders if they do not exist yet.
    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::create_dir_all(self.art())?;
        std::fs::create_dir_all(self.themes())?;
        std::fs::create_dir_all(self.backups())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ezf-test-paths-{}-{}", name, crate::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn paths_are_under_root() {
        let root = temp_root("layout");
        let p = DataPaths::new(&root);
        assert_eq!(p.root(), root.as_path());
        assert_eq!(p.db(), root.join("ezf.db"));
        assert_eq!(p.art(), root.join("art"));
        assert_eq!(p.themes(), root.join("themes"));
        assert_eq!(p.backups(), root.join("backups"));
    }

    #[test]
    fn ensure_creates_folders() {
        let root = temp_root("ensure");
        let p = DataPaths::new(&root);
        p.ensure().unwrap();
        assert!(p.db().parent().unwrap().is_dir());
        assert!(p.art().is_dir());
        assert!(p.themes().is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn default_root_ends_with_app_name() {
        let root = DataPaths::default_root();
        assert_eq!(root.file_name().unwrap(), APP_NAME);
    }
}
