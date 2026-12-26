//! "Start EZF with Windows" helper.
//!
//! Uses the per-user registry key `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! through `reg.exe`. Only runs when the user turns the switch on or off.

use crate::{Error, Result};
use std::path::Path;
use std::process::Command;

pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "EZF";

/// Registry value data for the EZF exe path: quoted so spaces work.
pub fn startup_command(exe_path: &str) -> String {
    let path = exe_path.trim().trim_matches('"');
    format!("\"{path}\" --startup")
}

fn reg_args(enable: bool, exe_path: &str) -> Vec<String> {
    let command = startup_command(exe_path);
    if enable {
        vec![
            "add".into(),
            RUN_KEY.into(),
            "/v".into(),
            VALUE_NAME.into(),
            "/t".into(),
            "REG_SZ".into(),
            "/d".into(),
            command,
            "/f".into(),
        ]
    } else {
        vec![
            "delete".into(),
            RUN_KEY.into(),
            "/v".into(),
            VALUE_NAME.into(),
            "/f".into(),
        ]
    }
}

/// Turn "Start EZF with Windows" on or off. Returns a short state line.
pub fn set_start_with_windows(exe_path: &str, enable: bool) -> Result<String> {
    if !cfg!(windows) {
        return Err(Error::Invalid(
            "Start with Windows is only supported on Windows".into(),
        ));
    }
    if enable && exe_path.trim().is_empty() {
        return Err(Error::Invalid("the EZF exe path is empty".into()));
    }
    let output = Command::new("reg")
        .args(reg_args(enable, exe_path))
        .output()?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(Error::Invalid(if err.is_empty() {
            "reg.exe failed".into()
        } else {
            err
        }));
    }
    Ok(if enable {
        "Start EZF with Windows: On".into()
    } else {
        "Start EZF with Windows: Off".into()
    })
}

/// True when the per-user Run value exists.
pub fn start_with_windows_enabled() -> bool {
    if !cfg!(windows) {
        return false;
    }
    Command::new("reg")
        .args(["query", RUN_KEY, "/v", VALUE_NAME])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// True when the process arguments include `--startup`, the flag the
/// Windows startup entry adds.
pub fn is_startup_launch<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().any(|arg| arg.as_ref() == "--startup")
}

/// Current exe path, for the Startup command.
pub fn current_exe() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Check if the Startup command targets this exe (used by tests/UI notes).
pub fn startup_command_points_to(command: &str, exe_path: &Path) -> bool {
    command
        .to_lowercase()
        .contains(&exe_path.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_flag_is_recognized_in_the_arguments() {
        assert!(is_startup_launch(["--startup"]));
        assert!(is_startup_launch(["ezf.exe", "--startup"]));
        assert!(!is_startup_launch(["--startup=1", "--data-dir", "x"]));
        assert!(!is_startup_launch(Vec::<String>::new()));
    }

    #[test]
    fn startup_command_quotes_the_exe() {
        assert_eq!(
            startup_command(r"C:\Program Files\EZF\ezf.exe"),
            "\"C:\\Program Files\\EZF\\ezf.exe\" --startup"
        );
        assert_eq!(
            startup_command("\"C:\\Games\\ezf.exe\""),
            "\"C:\\Games\\ezf.exe\" --startup"
        );
    }

    #[test]
    fn reg_arguments_add_and_remove_the_run_value() {
        let add = reg_args(true, r"C:\EZF\ezf.exe");
        assert_eq!(add[0], "add");
        assert_eq!(add[1], RUN_KEY);
        assert_eq!(add[3], VALUE_NAME);
        assert_eq!(add[7], "\"C:\\EZF\\ezf.exe\" --startup");
        let remove = reg_args(false, r"C:\EZF\ezf.exe");
        assert_eq!(remove[0], "delete");
        assert_eq!(remove[1], RUN_KEY);
        assert_eq!(remove[3], VALUE_NAME);
        assert!(startup_command_points_to(
            &startup_command(r"C:\EZF\ezf.exe"),
            Path::new(r"C:\EZF\ezf.exe")
        ));
    }
}
