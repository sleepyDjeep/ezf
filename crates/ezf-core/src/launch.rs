//! Start a game from the library.
//!
//! Steam and Epic games start through the store URI so the store client can
//! handle DRM and overlays. GOG, loose, and manual games start their exe
//! directly. A launch is recorded only after the start command was accepted.

use crate::model::{Game, LaunchOptions, Source};
use crate::{repo, Error, Result};
use rusqlite::Connection;
use std::process::Command;

/// What to run for a game, before it is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRequest {
    /// A store URI, opened through Windows.
    Uri(String),
    /// A direct program with arguments, an optional working folder, and an
    /// optional administrator (UAC) start.
    Program {
        program: String,
        args: Vec<String>,
        work_dir: Option<String>,
        run_as_admin: bool,
    },
}

/// Work out how to start a game. Does not start anything.
pub fn resolve(game: &Game) -> Result<LaunchRequest> {
    resolve_with_options(game, None)
}

/// Work out how to start a game with saved launch options (extra arguments,
/// working folder, Run as administrator). Does not start anything.
pub fn resolve_with_options(
    game: &Game,
    options: Option<&LaunchOptions>,
) -> Result<LaunchRequest> {
    let request = resolve_base(game)?;
    let Some(options) = options else {
        return Ok(request);
    };
    let extra_args = split_args(&options.args);
    let work_dir = Some(options.work_dir.trim().to_string()).filter(|s| !s.is_empty());
    let run_as_admin = options.run_as_admin;
    if extra_args.is_empty() && work_dir.is_none() && !run_as_admin {
        return Ok(request);
    }
    match request {
        LaunchRequest::Program {
            program,
            mut args,
            ..
        } => {
            args.extend(extra_args);
            Ok(LaunchRequest::Program {
                program,
                args,
                work_dir,
                run_as_admin,
            })
        }
        LaunchRequest::Uri(_) => Err(Error::Launch(
            "extra arguments, a working folder, and Run as administrator only work for direct exe games".into(),
        )),
    }
}

fn resolve_base(game: &Game) -> Result<LaunchRequest> {
    match game.source {
        Source::Steam => {
            let id = game.source_id.trim();
            if id.is_empty() {
                return Err(Error::Launch("Steam app id is empty".into()));
            }
            Ok(LaunchRequest::Uri(format!("steam://rungameid/{id}")))
        }
        Source::Epic => {
            let app = game.source_id.trim();
            if app.is_empty() {
                return Err(Error::Launch("Epic app name is empty".into()));
            }
            Ok(LaunchRequest::Uri(format!(
                "com.epicgames.launcher://apps/{app}?action=launch&silent=true"
            )))
        }
        Source::Gog | Source::Loose | Source::Manual => {
            let target = game
                .launch_target
                .clone()
                .or_else(|| game.exe_path.clone())
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| Error::Launch(format!("no start target for '{}'", game.title)))?;
            parse_direct_target(&target)
        }
    }
}

/// Parse a direct-exe target.
///
/// Forms accepted:
/// - `"C:\Path With Spaces\game.exe" --arg "two words"` (quoted exe plus args)
/// - `C:\Path\game.exe --arg` (exe plus args after `.exe`)
/// - `C:\Path With Spaces\game.exe` (exe only; the whole text is the path)
pub fn parse_direct_target(target: &str) -> Result<LaunchRequest> {
    let t = target.trim();
    if t.is_empty() {
        return Err(Error::Launch("empty start target".into()));
    }
    if let Some(rest) = t.strip_prefix('"') {
        let Some(end) = rest.find('"') else {
            return Err(Error::Launch(format!("bad start target: {target}")));
        };
        let program = rest[..end].to_string();
        if program.is_empty() {
            return Err(Error::Launch(format!("bad start target: {target}")));
        }
        let args = split_args(&rest[end + 1..]);
        return Ok(LaunchRequest::Program {
            program,
            args,
            work_dir: None,
            run_as_admin: false,
        });
    }
    // Unquoted: if there is text after the last ".exe", it is the arguments.
    let lower = t.to_ascii_lowercase();
    if let Some(pos) = lower.rfind(".exe") {
        let cut = pos + 4;
        let rest = t[cut..].trim();
        if !rest.is_empty() {
            return Ok(LaunchRequest::Program {
                program: t[..cut].to_string(),
                args: split_args(rest),
                work_dir: None,
                run_as_admin: false,
            });
        }
    }
    Ok(LaunchRequest::Program {
        program: t.to_string(),
        args: Vec::new(),
        work_dir: None,
        run_as_admin: false,
    })
}

/// Split extra arguments with shell-like quoting: `"two words"` is one arg,
/// and `""` becomes an empty argument.
pub fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in s.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || in_quotes {
        args.push(cur);
    }
    args
}

/// Quote one argument for a Windows command line.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else if c == '"' {
            out.push_str(&"\\".repeat(backslashes + 1));
            out.push('"');
            backslashes = 0;
        } else {
            out.push_str(&"\\".repeat(backslashes));
            out.push(c);
            backslashes = 0;
        }
    }
    out.push_str(&"\\".repeat(backslashes));
    out.push('"');
    out
}

/// Windows command line text for a list of arguments.
pub fn command_line(args: &[String]) -> String {
    args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")
}

impl LaunchRequest {
    /// Start the game. Returns an error when the start command is rejected.
    pub fn start(&self) -> Result<()> {
        match self {
            LaunchRequest::Uri(uri) => {
                #[cfg(windows)]
                {
                    Command::new("cmd")
                        .args(["/C", "start", "", uri])
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| Error::Launch(format!("could not open {uri}: {e}")))
                }
                #[cfg(not(windows))]
                {
                    Err(Error::Launch(format!(
                        "store URIs are only supported on Windows: {uri}"
                    )))
                }
            }
            LaunchRequest::Program {
                program,
                args,
                work_dir,
                run_as_admin,
            } => {
                if *run_as_admin {
                    return start_as_admin(program, args, work_dir.as_deref());
                }
                let mut command = Command::new(program);
                command.args(args);
                if let Some(dir) = work_dir {
                    command.current_dir(dir);
                }
                command
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| Error::Launch(format!("could not start {program}: {e}")))
            }
        }
    }
}

#[cfg(windows)]
fn start_as_admin(program: &str, args: &[String], work_dir: Option<&str>) -> Result<()> {
    use std::ffi::c_void;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> *mut c_void;
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let verb = wide("runas");
    let file = wide(program);
    let params = wide(&command_line(args));
    let dir = work_dir.map(wide);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            dir.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null()),
            1,
        )
    } as isize;
    if result <= 32 {
        let reason = if result == 5 {
            "the UAC prompt was refused".to_string()
        } else {
            format!("Windows error code {result}")
        };
        return Err(Error::Launch(format!(
            "could not start {program} as administrator: {reason}"
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn start_as_admin(program: &str, _args: &[String], _work_dir: Option<&str>) -> Result<()> {
    Err(Error::Launch(format!(
        "Run as administrator is only supported on Windows: {program}"
    )))
}

/// Start a game and record the launch (count + last launch time).
pub fn launch(conn: &Connection, game: &Game, at: i64) -> Result<()> {
    launch_with_options(conn, game, None, at)
}

/// Start a game with launch options and record the launch.
pub fn launch_with_options(
    conn: &Connection,
    game: &Game,
    options: Option<&LaunchOptions>,
    at: i64,
) -> Result<()> {
    let request = resolve_with_options(game, options)?;
    request.start()?;
    repo::record_launch(conn, game.id, at)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_direct_targets() {
        let q = parse_direct_target("\"C:\\GOG Games\\Witcher\\witcher3.exe\" --windowed").unwrap();
        assert_eq!(
            q,
            LaunchRequest::Program {
                program: "C:\\GOG Games\\Witcher\\witcher3.exe".into(),
                args: vec!["--windowed".into()],
                work_dir: None,
                run_as_admin: false,
            }
        );
        let q2 = parse_direct_target("\"C:\\Games\\My Game\\game.exe\"").unwrap();
        assert_eq!(
            q2,
            LaunchRequest::Program {
                program: "C:\\Games\\My Game\\game.exe".into(),
                args: vec![],
                work_dir: None,
                run_as_admin: false,
            }
        );
        let plain = parse_direct_target("C:\\Games\\My Game\\MyGame.exe").unwrap();
        assert_eq!(
            plain,
            LaunchRequest::Program {
                program: "C:\\Games\\My Game\\MyGame.exe".into(),
                args: vec![],
                work_dir: None,
                run_as_admin: false,
            }
        );
        let with_args = parse_direct_target("C:\\Games\\MyGame\\MyGame.exe -fullscreen \"a b\"")
            .unwrap();
        assert_eq!(
            with_args,
            LaunchRequest::Program {
                program: "C:\\Games\\MyGame\\MyGame.exe".into(),
                args: vec!["-fullscreen".into(), "a b".into()],
                work_dir: None,
                run_as_admin: false,
            }
        );
        assert!(parse_direct_target("   ").is_err());
        assert!(parse_direct_target("\"unclosed").is_err());
    }

    #[test]
    fn extra_args_parse_and_quote() {
        assert_eq!(
            split_args("-windowed \"a b\" -x"),
            vec!["-windowed".to_string(), "a b".to_string(), "-x".to_string()]
        );
        assert_eq!(quote_arg("simple"), "simple");
        assert_eq!(quote_arg("two words"), "\"two words\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(
            command_line(&["-windowed".into(), "a b".into()]),
            "-windowed \"a b\""
        );
    }

    #[test]
    fn resolve_adds_launch_options_for_direct_games() {
        let mut game = Game::new(Source::Manual, "manual:x", "Manual");
        game.exe_path = Some("D:\\Games\\manual.exe".into());
        let options = LaunchOptions {
            game_id: 1,
            args: "-windowed \"two words\"".into(),
            work_dir: "D:\\Games".into(),
            run_as_admin: true,
        };
        let resolved = resolve_with_options(&game, Some(&options)).unwrap();
        assert_eq!(
            resolved,
            LaunchRequest::Program {
                program: "D:\\Games\\manual.exe".into(),
                args: vec!["-windowed".into(), "two words".into()],
                work_dir: Some("D:\\Games".into()),
                run_as_admin: true,
            }
        );
        let steam = Game::new(Source::Steam, "620", "Portal 2");
        assert!(resolve_with_options(&steam, Some(&options)).is_err());
    }
}
