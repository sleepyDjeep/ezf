//! SteamSpy player numbers (peak and estimates). Free, no key.

use super::http::{Fetcher, Host};
use crate::Result;

/// Player numbers for one Steam app from SteamSpy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamSpyData {
    pub peak_players: Option<i64>,
}

/// Fetch SteamSpy data for a Steam app ID. Unknown apps give None.
pub fn app_data(fetcher: &Fetcher, app_id: &str) -> Result<Option<SteamSpyData>> {
    let url = format!("https://steamspy.com/api.php?request=appdetails&appid={app_id}");
    let value = fetcher.get_json(Host::SteamSpy, &url, &[])?;
    Ok(parse(&value))
}

/// Peak concurrent players for a Steam app ID. Unknown apps give None.
pub fn peak_players(fetcher: &Fetcher, app_id: &str) -> Result<Option<i64>> {
    Ok(app_data(fetcher, app_id)?.and_then(|d| d.peak_players))
}

/// Parse a SteamSpy appdetails response. An empty object `{}` is "no data".
pub fn parse(value: &serde_json::Value) -> Option<SteamSpyData> {
    let obj = value.as_object()?;
    if obj.is_empty() {
        return None;
    }
    Some(SteamSpyData {
        peak_players: value.get("peak_ccu").and_then(|n| n.as_i64()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_peak_and_empty() {
        let data = parse(&serde_json::json!({"appid": 620, "peak_ccu": 25000})).unwrap();
        assert_eq!(data.peak_players, Some(25000));
        assert!(parse(&serde_json::json!({})).is_none());
        assert!(parse(&serde_json::json!({"appid": 1})).is_some());
        assert!(parse(&serde_json::json!([1, 2])).is_none());
    }
}
