//! EZF core: scanning, metadata, storage, launching and themes.
//! No UI code lives here.

pub mod db;
pub mod filter;
pub mod launch;
pub mod log;
pub mod media;
pub mod meta;
pub mod model;
pub mod paths;
pub mod process;
pub mod repo;
pub mod scan;
pub mod settings;
pub mod startup;

pub use filter::*;
pub use model::*;
pub use paths::DataPaths;

/// App name shown in the window title and used for data paths.
pub const APP_NAME: &str = "EZF";

/// Errors returned by core functions.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid data: {0}")]
    Invalid(String),
    #[error("launch failed: {0}")]
    Launch(String),
    #[error("metadata error: {0}")]
    Meta(String),
}

/// Core result type.
pub type Result<T> = std::result::Result<T, Error>;

/// Current time as Unix seconds (UTC). Stored in the database as-is.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_name_is_set() {
        assert_eq!(super::APP_NAME, "EZF");
    }
}
