//! Local image cache: downloads cover, header, and background art into the
//! `art/` folder. Existing files are skipped, size is capped, and the image
//! format is checked before saving.

use super::http::{Fetcher, Host};
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Image cache folder plus the size limit for one file.
#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
    max_bytes: u64,
}

impl Cache {
    pub fn new(dir: impl Into<PathBuf>, max_bytes: u64) -> Self {
        Self {
            dir: dir.into(),
            max_bytes,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Find a stored file for `stem` with any supported extension.
    pub fn existing(&self, stem: &str) -> Option<PathBuf> {
        let prefix = format!("{stem}.");
        let entries = std::fs::read_dir(&self.dir).ok()?;
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .map(|n| n.to_string_lossy().starts_with(&prefix))
                        .unwrap_or(false)
            })
            .collect();
        found.sort();
        found.into_iter().next()
    }

    /// Download `url` into the cache as `stem.<ext>` and return the file path.
    ///
    /// - When a file for `stem` already exists, it is returned without a
    ///   request.
    /// - Bodies larger than `max_bytes` are rejected.
    /// - Only PNG, JPEG, GIF, and WebP that pass an image header check are
    ///   saved.
    pub fn fetch(&self, fetcher: &Fetcher, url: &str, stem: &str) -> Result<PathBuf> {
        if let Some(path) = self.existing(stem) {
            return Ok(path);
        }
        let body = fetcher.get_bytes(Host::Other, url)?;
        if body.len() as u64 > self.max_bytes {
            return Err(Error::Meta(format!(
                "image too large ({} bytes > {}): {url}",
                body.len(),
                self.max_bytes
            )));
        }
        let format = image::guess_format(&body)
            .map_err(|_| Error::Meta(format!("not a supported image: {url}")))?;
        let ext = match format {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::WebP => "webp",
            _ => return Err(Error::Meta(format!("unsupported image format: {url}"))),
        };
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{stem}.{ext}"));
        std::fs::write(&path, &body)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::ScrapeConfig;
    use crate::meta::http::{HttpClient, HttpError, HttpResponse};
    use std::cell::RefCell;

    struct MockHttp {
        body: Vec<u8>,
        calls: RefCell<usize>,
    }

    impl HttpClient for MockHttp {
        fn get(
            &self,
            _url: &str,
            _headers: &[(&str, &str)],
        ) -> std::result::Result<HttpResponse, HttpError> {
            *self.calls.borrow_mut() += 1;
            Ok(HttpResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(&str, &str)],
            _content_type: &str,
            _body: Vec<u8>,
        ) -> std::result::Result<HttpResponse, HttpError> {
            Err(HttpError::Transport("not used".into()))
        }
    }

    fn png_fixture() -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
                .join("meta")
                .join("tiny.png"),
        )
        .unwrap()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ezf-cache-{}-{}-{}",
            name,
            std::process::id(),
            crate::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn stores_a_valid_image_and_skips_next_time() {
        let dir = temp_dir("ok");
        let http = MockHttp {
            body: png_fixture(),
            calls: RefCell::new(0),
        };
        let config = ScrapeConfig::new(&dir).no_wait();
        let fetcher = Fetcher::new(&http, &config);
        let cache = Cache::new(&dir, 1024);

        let path = cache.fetch(&fetcher, "https://example.invalid/a.png", "cover_1").unwrap();
        assert_eq!(path, dir.join("cover_1.png"));
        assert!(path.is_file());
        assert_eq!(*http.calls.borrow(), 1);

        // Second call finds the file and makes no request.
        let again = cache.fetch(&fetcher, "https://example.invalid/a.png", "cover_1").unwrap();
        assert_eq!(again, path);
        assert_eq!(*http.calls.borrow(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_bad_image_and_large_file() {
        let dir = temp_dir("bad");
        let config = ScrapeConfig::new(&dir).no_wait();
        let cache = Cache::new(&dir, 1024);

        let bad = MockHttp {
            body: b"this is not an image".to_vec(),
            calls: RefCell::new(0),
        };
        let fetcher = Fetcher::new(&bad, &config);
        assert!(cache.fetch(&fetcher, "https://example.invalid/bad.jpg", "cover_bad").is_err());
        assert!(cache.existing("cover_bad").is_none());

        let big = MockHttp {
            body: png_fixture(),
            calls: RefCell::new(0),
        };
        let fetcher = Fetcher::new(&big, &config);
        let small_cache = Cache::new(&dir, 10);
        assert!(small_cache.fetch(&fetcher, "https://example.invalid/big.png", "cover_big").is_err());
        assert!(small_cache.existing("cover_big").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
