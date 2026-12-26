//! File log for startup failures and panics.
//!
//! The in-app Diagnostics log lives in memory and the database. A failure
//! before the window exists, or a panic, still needs a place on disk, so this
//! log is plain text in `%APPDATA%/EZF/logs/startup.log`. It keeps the last
//! 200 lines and never holds credentials or game details.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Most lines kept in the startup log. Older lines fall off.
pub const MAX_LINES: usize = 200;

/// Path of the startup log under the current user data folder.
pub fn path() -> PathBuf {
    ezf_core::DataPaths::default_root()
        .join("logs")
        .join("startup.log")
}

/// Add one line to the startup log. Errors are ignored: a failed write must
/// never stop the app or hide the original failure.
pub fn write(message: &str) {
    write_to(&path(), message);
}

fn write_to(path: &Path, message: &str) {
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let stamp = ezf_core::log::timestamp(ezf_core::now_unix());
    let message = message.replace(['\r', '\n'], " ");
    let mut lines: Vec<String> = std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    lines.push(format!("{stamp} {message}"));
    if lines.len() > MAX_LINES {
        let extra = lines.len() - MAX_LINES;
        lines.drain(..extra);
    }
    let mut text = lines.join("\n");
    text.push('\n');
    if let Ok(mut file) = std::fs::File::create(path) {
        let _ = file.write_all(text.as_bytes());
    }
}

type PanicHook = Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Sync + Send + 'static>;

/// Write panics to the startup log, then run the previous hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(panic_hook_for(path(), previous));
}

fn panic_hook_for(path: PathBuf, previous: PanicHook) -> PanicHook {
    Box::new(move |info| {
        let payload = info.payload();
        let text = if let Some(text) = payload.downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = payload.downcast_ref::<String>() {
            text.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let place = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown place".to_string());
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        write_to(&path, &format!("panic in thread {name} at {place}: {text}"));
        previous(info);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_log_appends_and_keeps_the_last_lines() {
        let dir = std::env::temp_dir().join(format!(
            "ezf-startup-log-test-{}-{}",
            std::process::id(),
            ezf_core::now_unix()
        ));
        let path = dir.join("logs").join("startup.log");
        let _ = std::fs::remove_dir_all(&dir);
        for n in 0..(MAX_LINES + 5) {
            write_to(&path, &format!("failure {n}"));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines[0].ends_with("failure 5"));
        assert!(lines
            .last()
            .unwrap()
            .ends_with(&format!("failure {}", MAX_LINES + 4)));
        assert!(
            lines[0].len() > "failure 5".len(),
            "each line starts with a timestamp"
        );
        // Newlines inside one message stay on one log line.
        write_to(&path, "first line\nsecond line");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), MAX_LINES);
        assert!(text.lines().last().unwrap().contains("first line second line"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panic_hook_writes_the_panic_to_the_log() {
        let dir = std::env::temp_dir().join(format!(
            "ezf-panic-log-test-{}-{}",
            std::process::id(),
            ezf_core::now_unix()
        ));
        let path = dir.join("logs").join("startup.log");
        let _ = std::fs::remove_dir_all(&dir);
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(panic_hook_for(path.clone(), Box::new(|_| {})));
        let _ = std::panic::catch_unwind(|| panic!("hook marker 98765"));
        std::panic::set_hook(default_hook);
        let text = std::fs::read_to_string(&path).expect("panic log written");
        assert!(text.contains("panic in thread"), "thread name logged: {text}");
        assert!(text.contains("hook marker 98765"), "message logged: {text}");
        assert!(text.contains("startup_log.rs"), "place logged: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
