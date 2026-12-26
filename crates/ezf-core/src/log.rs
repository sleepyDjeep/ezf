//! Short ring log for diagnostics (last 500 lines).
//!
//! Log lines never carry game details or credentials. Callers can pass a
//! secret to mask; the mask replaces it with `***`.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

pub const MAX_LINES: usize = 500;

fn buffer() -> &'static Mutex<VecDeque<String>> {
    static BUFFER: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    BUFFER.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Format a UTC time as `YYYY-MM-DD HH:MM:SS`.
pub fn timestamp(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Mask one secret in a message. Empty secrets are ignored.
pub fn mask(message: &str, secret: &str) -> String {
    let secret = secret.trim();
    if secret.is_empty() {
        return message.to_string();
    }
    message.replace(secret, "***")
}

/// Add one line to the ring log. Old lines fall off after 500 entries.
pub fn push(category: &str, message: &str) {
    push_at(category, message, crate::now_unix());
}

/// Add one line with a given Unix time (tests use this).
pub fn push_at(category: &str, message: &str, at: i64) {
    let line = format!("{} [{category}] {message}", timestamp(at));
    if let Ok(mut guard) = buffer().lock() {
        if guard.len() >= MAX_LINES {
            guard.pop_front();
        }
        guard.push_back(line);
    }
}

/// Add one line and mask a secret value in it.
pub fn push_masked(category: &str, message: &str, secret: &str) {
    push(category, &mask(message, secret));
}

/// All log lines, oldest first.
pub fn lines() -> Vec<String> {
    buffer()
        .lock()
        .map(|guard| guard.iter().cloned().collect())
        .unwrap_or_default()
}

/// Join the log lines for the Settings > Diagnostics viewer.
pub fn text() -> String {
    lines().join("\n")
}

/// Remove all log lines (tests use this).
pub fn clear() {
    if let Ok(mut guard) = buffer().lock() {
        guard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_the_secret_and_keeps_other_text() {
        let masked = mask("IGDB failed for secret abc123 at https://api.igdb.com", "abc123");
        assert_eq!(
            masked,
            "IGDB failed for secret *** at https://api.igdb.com"
        );
        assert_eq!(mask("plain text", ""), "plain text");
        assert_eq!(mask("plain text", "   "), "plain text");
    }

    #[test]
    fn ring_log_keeps_the_last_500_lines_and_masks_secrets() {
        clear();
        for n in 0..520 {
            push_at("scan", &format!("line {n}"), 0);
        }
        let lines = lines();
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines[0].ends_with("line 20"));
        assert!(lines.last().unwrap().ends_with("line 519"));
        assert!(lines[0].starts_with("1970-01-01 00:00:00 [scan]"));
        push_masked("scrape", "token secret-value rejected", "secret-value");
        let text = text();
        assert!(!text.contains("secret-value"));
        assert!(text.contains("***"));
        clear();
    }
}
