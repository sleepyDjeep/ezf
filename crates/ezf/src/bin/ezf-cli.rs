//! Small command-line tool for EZF: scan the library, fetch metadata, list games.
//!
//! Usage:
//!   ezf-cli scan            Scan Steam, Epic, GOG, and loose installs
//!   ezf-cli meta            Fetch metadata for games that need it
//!   ezf-cli update          Scan, then fetch metadata
//!   ezf-cli list            Print the games in the database
//!
//! Options:
//!   --data-dir <path>       Use another data folder (default: %APPDATA%/EZF)
//!   --client-id <id>        IGDB (Twitch) client ID for `meta` / `update`
//!   --client-secret <secret> IGDB (Twitch) client secret
//!
//! Without the flags, the IGDB credentials come from the settings table
//! (`igdb_client_id`, `igdb_client_secret`) or from the environment
//! variables EZF_IGDB_CLIENT_ID and EZF_IGDB_CLIENT_SECRET.

use ezf_core::meta::http::ReqwestHttp;
use ezf_core::meta::{self, ScrapeConfig};
use ezf_core::scan::{self, ScanConfig, ScanSummary};
use ezf_core::{DataPaths, db, repo, settings};

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

struct Options {
    command: String,
    data_dir: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        command: "update".into(),
        data_dir: None,
        client_id: None,
        client_secret: None,
    };
    let mut i = 0;
    let mut saw_command = false;
    while i < args.len() {
        let arg = &args[i];
        let mut take_value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--data-dir" => options.data_dir = Some(take_value("--data-dir")?),
            "--client-id" => options.client_id = Some(take_value("--client-id")?),
            "--client-secret" => options.client_secret = Some(take_value("--client-secret")?),
            "-h" | "--help" | "help" => {
                print_help();
                std::process::exit(0);
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option: {other}"));
            }
            other => {
                if saw_command {
                    return Err(format!("unexpected argument: {other}"));
                }
                options.command = other.to_string();
                saw_command = true;
            }
        }
        i += 1;
    }
    Ok(options)
}

fn print_help() {
    println!(
        "EZF command line

Commands:
  scan      Scan Steam, Epic, GOG, and loose installs into the library
  meta      Fetch IGDB / Steam metadata for games that need it
  update    Scan, then fetch metadata (default)
  list      Print the games in the library

Options:
  --data-dir <path>        Data folder (default: %APPDATA%/EZF)
  --client-id <id>         IGDB (Twitch) client ID
  --client-secret <secret> IGDB (Twitch) client secret

Credentials also come from the settings table or the environment:
EZF_IGDB_CLIENT_ID and EZF_IGDB_CLIENT_SECRET."
    );
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = parse_args(&args)?;

    let paths = match &options.data_dir {
        Some(dir) => DataPaths::new(dir),
        None => DataPaths::for_app(),
    };
    paths.ensure().map_err(|e| e.to_string())?;
    let conn = db::open(&paths.db()).map_err(|e| e.to_string())?;
    println!("Data folder: {}", paths.root().display());

    match options.command.as_str() {
        "scan" => do_scan(&conn),
        "meta" => do_meta(&conn, &paths, &options),
        "update" => {
            do_scan(&conn)?;
            println!();
            do_meta(&conn, &paths, &options)
        }
        "list" => do_list(&conn),
        other => Err(format!("unknown command: {other} (try --help)")),
    }
}

fn do_scan(conn: &rusqlite::Connection) -> Result<(), String> {
    let config = ScanConfig::detect(conn).map_err(|e| e.to_string())?;
    let join = |paths: &[std::path::PathBuf]| {
        if paths.is_empty() {
            "(not found)".to_string()
        } else {
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    println!("Scanning: steam roots = {}", join(&config.steam_roots));
    println!("          epic manifest folders = {}", join(&config.epic_manifest_dirs));
    println!("          epic installed lists = {}", join(&config.epic_installed_lists));
    println!("          scan roots = {}", join(&config.scan_roots));
    let mut count = 0usize;
    let summary = scan::scan_all(conn, &config, &mut |p| {
        count += 1;
        if p.found <= 5 {
            println!("  [{}] {} {}", p.store, p.found, p.current);
        }
    })
    .map_err(|e| e.to_string())?;
    print_scan_summary(&summary);
    Ok(())
}

fn print_scan_summary(summary: &ScanSummary) {
    println!(
        "Scan done: Steam {}, Epic {}, GOG {}, loose auto-accepted {}, loose candidates +{} (removed {}), marked missing {}",
        summary.steam,
        summary.epic,
        summary.gog,
        summary.loose_auto_accepted,
        summary.loose_candidates_added,
        summary.loose_candidates_removed,
        summary.marked_missing
    );
    for error in &summary.errors {
        println!("  {} error: {}", error.store, error.message);
    }
}

fn credential(
    flag: &Option<String>,
    env_name: &str,
    settings_key: &str,
    conn: &rusqlite::Connection,
) -> String {
    if let Some(value) = flag {
        return value.trim().to_string();
    }
    if let Ok(Some(value)) = settings::get(conn, settings_key) {
        if !value.trim().is_empty() {
            return value.trim().to_string();
        }
    }
    std::env::var(env_name).unwrap_or_default().trim().to_string()
}

fn do_meta(conn: &rusqlite::Connection, paths: &DataPaths, options: &Options) -> Result<(), String> {
    let client_id = credential(
        &options.client_id,
        "EZF_IGDB_CLIENT_ID",
        "igdb_client_id",
        conn,
    );
    let client_secret = credential(
        &options.client_secret,
        "EZF_IGDB_CLIENT_SECRET",
        "igdb_client_secret",
        conn,
    );
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(
            "IGDB credentials are missing. Pass --client-id and --client-secret, set \
             EZF_IGDB_CLIENT_ID and EZF_IGDB_CLIENT_SECRET, or save them in the settings table."
                .into(),
        );
    }

    let pending = repo::count_needing_metadata(conn).map_err(|e| e.to_string())?;
    println!("Games needing metadata: {pending}");
    if pending == 0 {
        return Ok(());
    }

    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
    let config = ScrapeConfig::new(paths.art()).with_igdb(client_id, client_secret);
    let summary = meta::scrape_pending(conn, &http, &config, &mut |p| {
        println!("  [{}/{}] {}", p.index, p.total, p.current);
    })
    .map_err(|e| e.to_string())?;

    println!(
        "Metadata done: processed {}, succeeded {}, skipped {}, failed {}",
        summary.processed, summary.succeeded, summary.skipped, summary.failed
    );
    for error in &summary.errors {
        println!("  {}: {}", error.title, error.message);
    }
    Ok(())
}

fn do_list(conn: &rusqlite::Connection) -> Result<(), String> {
    let games = repo::list_games(conn).map_err(|e| e.to_string())?;
    println!("Games in library: {}", games.len());
    for entry in games {
        let g = &entry.game;
        let mut flags = Vec::new();
        if g.hidden {
            flags.push("hidden");
        }
        if g.missing {
            flags.push("missing");
        }
        let flags = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join(", "))
        };
        match &entry.metadata {
            Some(m) => {
                let via = m
                    .matched_via
                    .map(|v| v.as_str())
                    .unwrap_or("?");
                let date = m.release_date.as_deref().unwrap_or("?");
                let genres = if m.genres.is_empty() {
                    "-".to_string()
                } else {
                    m.genres.join(", ")
                };
                let players = match (m.player_current, m.rating_count) {
                    (Some(c), _) => format!("{c} playing"),
                    (None, Some(r)) => format!("{r} IGDB ratings"),
                    _ => "-".into(),
                };
                println!(
                    "  {} [{}]{} | {} | {} | {} | {}",
                    g.title, g.source, flags, via, date, genres, players
                );
            }
            None => println!("  {} [{}]{} | no metadata", g.title, g.source, flags),
        }
    }
    Ok(())
}
