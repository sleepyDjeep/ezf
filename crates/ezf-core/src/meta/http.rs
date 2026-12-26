//! Small HTTP layer for metadata scraping.
//!
//! `HttpClient` is the one seam between the scrapers and the network, so
//! tests can inject a fake. `Fetcher` adds retries with backoff, per-host
//! rate limiting, and JSON helpers on top.

use super::ScrapeConfig;
use crate::{Error, Result};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// Raw HTTP response: status code and body bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Transport-level failure (connection, timeout). HTTP status codes are in
/// `HttpResponse::status` instead.
#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("network error: {0}")]
    Transport(String),
}

/// Minimal HTTP client. One call = one request, no retries inside.
pub trait HttpClient {
    fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> std::result::Result<HttpResponse, HttpError>;

    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: Vec<u8>,
    ) -> std::result::Result<HttpResponse, HttpError>;
}

/// Real HTTP client for the app (blocking reqwest with rustls).
pub struct ReqwestHttp {
    client: reqwest::blocking::Client,
}

impl ReqwestHttp {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(25))
            .user_agent(format!("EZF/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| Error::Meta(format!("http client: {e}")))?;
        Ok(Self { client })
    }
}

fn transport(e: impl std::fmt::Display) -> HttpError {
    HttpError::Transport(e.to_string())
}

impl HttpClient for ReqwestHttp {
    fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> std::result::Result<HttpResponse, HttpError> {
        let mut request = self.client.get(url);
        for (key, value) in headers {
            request = request.header(*key, *value);
        }
        let response = request.send().map_err(transport)?;
        let status = response.status().as_u16();
        let body = response.bytes().map_err(transport)?.to_vec();
        Ok(HttpResponse { status, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: Vec<u8>,
    ) -> std::result::Result<HttpResponse, HttpError> {
        let mut request = self
            .client
            .post(url)
            .header("Content-Type", content_type)
            .body(body);
        for (key, value) in headers {
            request = request.header(*key, *value);
        }
        let response = request.send().map_err(transport)?;
        let status = response.status().as_u16();
        let body = response.bytes().map_err(transport)?.to_vec();
        Ok(HttpResponse { status, body })
    }
}

/// Which service a request goes to. Decides the rate limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Igdb,
    Steam,
    SteamSpy,
    Other,
}

/// HTTP client plus retry, backoff, and rate limit state.
pub struct Fetcher<'a> {
    http: &'a dyn HttpClient,
    attempts: u32,
    base_delay: Duration,
    igdb_min_interval: Duration,
    steam_min_interval: Duration,
    last_igdb: Cell<Option<Instant>>,
    last_steam: Cell<Option<Instant>>,
}

impl<'a> Fetcher<'a> {
    pub fn new(http: &'a dyn HttpClient, config: &ScrapeConfig) -> Self {
        Self {
            http,
            attempts: config.attempts.max(1),
            base_delay: config.base_delay,
            igdb_min_interval: config.igdb_min_interval,
            steam_min_interval: config.steam_min_interval,
            last_igdb: Cell::new(None),
            last_steam: Cell::new(None),
        }
    }

    /// Wait until the next request to `host` is allowed.
    fn wait_turn(&self, host: Host) {
        let (interval, slot) = match host {
            Host::Igdb => (self.igdb_min_interval, &self.last_igdb),
            Host::Steam | Host::SteamSpy => (self.steam_min_interval, &self.last_steam),
            Host::Other => (Duration::ZERO, &self.last_igdb),
        };
        if interval.is_zero() {
            return;
        }
        if let Some(last) = slot.get() {
            let elapsed = last.elapsed();
            if elapsed < interval {
                std::thread::sleep(interval - elapsed);
            }
        }
        slot.set(Some(Instant::now()));
    }

    /// Run one request with retries. Transport errors, 429, and 5xx are
    /// retried up to `attempts` times with growing delays.
    fn send(
        &self,
        host: Host,
        mut op: impl FnMut() -> std::result::Result<HttpResponse, HttpError>,
    ) -> Result<HttpResponse> {
        let mut last_message = String::new();
        for attempt in 0..self.attempts {
            self.wait_turn(host);
            match op() {
                Ok(response) => {
                    if response.status == 429 || response.status >= 500 {
                        last_message = format!("HTTP {}", response.status);
                    } else {
                        return Ok(response);
                    }
                }
                Err(e) => last_message = e.to_string(),
            }
            if attempt + 1 < self.attempts && !self.base_delay.is_zero() {
                let factor = 1u32 << attempt.min(5);
                std::thread::sleep(self.base_delay * factor);
            }
        }
        Err(Error::Meta(format!(
            "request failed after {} attempt(s): {last_message}",
            self.attempts
        )))
    }

    /// GET a URL and return the response (any status).
    pub fn get(&self, host: Host, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        self.send(host, || self.http.get(url, headers))
    }

    /// POST a URL and return the response (any status).
    pub fn post(
        &self,
        host: Host,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: &str,
    ) -> Result<HttpResponse> {
        let bytes = body.as_bytes().to_vec();
        self.send(host, || {
            self.http.post(url, headers, content_type, bytes.clone())
        })
    }

    fn expect_ok(response: HttpResponse, url: &str) -> Result<HttpResponse> {
        if (200..300).contains(&response.status) {
            Ok(response)
        } else {
            Err(Error::Meta(format!("HTTP {} from {url}", response.status)))
        }
    }

    /// GET a URL and parse the body as JSON. Non-2xx status is an error.
    pub fn get_json(
        &self,
        host: Host,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value> {
        let response = Self::expect_ok(self.get(host, url, headers)?, url)?;
        parse_json(&response.body, url)
    }

    /// POST a body and parse the JSON response. Non-2xx status is an error.
    pub fn post_json(
        &self,
        host: Host,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: &str,
    ) -> Result<serde_json::Value> {
        let response = Self::expect_ok(self.post(host, url, headers, content_type, body)?, url)?;
        parse_json(&response.body, url)
    }

    /// GET binary data (images). Non-2xx status is an error.
    pub fn get_bytes(&self, host: Host, url: &str) -> Result<Vec<u8>> {
        let response = Self::expect_ok(self.get(host, url, &[])?, url)?;
        Ok(response.body)
    }
}

fn parse_json(body: &[u8], url: &str) -> Result<serde_json::Value> {
    serde_json::from_slice(body).map_err(|e| Error::Meta(format!("bad JSON from {url}: {e}")))
}
