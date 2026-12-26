//! Shared library filter: one rule type for the filter overlay and for
//! smart collections. Categories combine with AND; values inside one category
//! combine with OR; an empty category adds no restriction.

use crate::model::{GameEntry, GameStatus, Source};
use serde::{Deserialize, Serialize};

/// Which played state the filter keeps. Played means at least one launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlayedFilter {
    #[default]
    Any,
    Played,
    Unplayed,
}

/// Minimum user star rating the filter keeps, or unrated games.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RatingFilter {
    #[default]
    Any,
    AtLeast(u8),
    Unrated,
}

/// Filters applied on top of the current view (inside the view, not in the
/// sidebar). Categories combine with AND; values inside one category combine
/// with OR; an empty category adds no restriction.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameFilter {
    pub sources: Vec<Source>,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    pub statuses: Vec<GameStatus>,
    pub tags: Vec<String>,
    pub played: PlayedFilter,
    pub rating: RatingFilter,
    /// Start year of the release decade, for example 2000 for the 2000s.
    pub decade: Option<u32>,
    pub missing_only: bool,
}

/// Existing name used across the app for the library filter.
pub type LibraryFilter = GameFilter;

/// One active choice in a filter, used for the removable chips and for
/// removing only that choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterChip {
    Source(Source),
    Genre(String),
    Publisher(String),
    Status(GameStatus),
    Tag(String),
    Played,
    Rating,
    Decade,
    Missing,
}

fn toggle_value<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if let Some(index) = list.iter().position(|v| *v == value) {
        list.remove(index);
    } else {
        list.push(value);
    }
}

impl GameFilter {
    pub fn is_active(&self) -> bool {
        !self.sources.is_empty()
            || !self.genres.is_empty()
            || !self.publishers.is_empty()
            || !self.statuses.is_empty()
            || !self.tags.is_empty()
            || self.played != PlayedFilter::Any
            || self.rating != RatingFilter::Any
            || self.decade.is_some()
            || self.missing_only
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn toggle_source(&mut self, source: Source) {
        toggle_value(&mut self.sources, source);
    }

    pub fn toggle_genre(&mut self, genre: String) {
        toggle_value(&mut self.genres, genre);
    }

    pub fn toggle_publisher(&mut self, publisher: String) {
        toggle_value(&mut self.publishers, publisher);
    }

    pub fn toggle_status(&mut self, status: GameStatus) {
        toggle_value(&mut self.statuses, status);
    }

    pub fn toggle_tag(&mut self, tag: String) {
        toggle_value(&mut self.tags, tag);
    }

    /// Each active choice as a chip with its display label, in a stable order.
    pub fn chips(&self) -> Vec<(FilterChip, String)> {
        let mut out = Vec::new();
        for source in &self.sources {
            out.push((FilterChip::Source(*source), source.to_string()));
        }
        for genre in &self.genres {
            out.push((FilterChip::Genre(genre.clone()), genre.clone()));
        }
        for publisher in &self.publishers {
            out.push((FilterChip::Publisher(publisher.clone()), publisher.clone()));
        }
        for status in &self.statuses {
            out.push((FilterChip::Status(*status), status.label().to_string()));
        }
        for tag in &self.tags {
            out.push((FilterChip::Tag(tag.clone()), format!("#{tag}")));
        }
        match self.played {
            PlayedFilter::Any => {}
            PlayedFilter::Played => out.push((FilterChip::Played, "Played".into())),
            PlayedFilter::Unplayed => out.push((FilterChip::Played, "Unplayed".into())),
        }
        match self.rating {
            RatingFilter::Any => {}
            RatingFilter::AtLeast(stars) => {
                out.push((FilterChip::Rating, format!("{stars}★+")));
            }
            RatingFilter::Unrated => out.push((FilterChip::Rating, "Unrated".into())),
        }
        if let Some(decade) = self.decade {
            out.push((FilterChip::Decade, format!("{decade}s")));
        }
        if self.missing_only {
            out.push((FilterChip::Missing, "Missing only".into()));
        }
        out
    }

    /// Remove one active choice; other choices stay.
    pub fn remove_chip(&mut self, chip: FilterChip) {
        match chip {
            FilterChip::Source(source) => self.sources.retain(|s| *s != source),
            FilterChip::Genre(genre) => self.genres.retain(|g| *g != genre),
            FilterChip::Publisher(publisher) => self.publishers.retain(|p| *p != publisher),
            FilterChip::Status(status) => self.statuses.retain(|s| *s != status),
            FilterChip::Tag(tag) => self.tags.retain(|t| *t != tag),
            FilterChip::Played => self.played = PlayedFilter::Any,
            FilterChip::Rating => self.rating = RatingFilter::Any,
            FilterChip::Decade => self.decade = None,
            FilterChip::Missing => self.missing_only = false,
        }
    }

    /// Short text for the filter button, for example "GOG · Action · Unplayed".
    pub fn summary(&self) -> String {
        let labels: Vec<String> = self.chips().into_iter().map(|(_, label)| label).collect();
        labels.join(" · ")
    }
}

/// True when the game passes every active filter category. Categories
/// combine with AND; values inside a multi-select category combine with OR.
/// `tag_names` are the tag names on this game.
pub fn matches_filter(entry: &GameEntry, filter: &GameFilter, tag_names: &[String]) -> bool {
    if !filter.sources.is_empty() && !filter.sources.contains(&entry.game.source) {
        return false;
    }
    if !filter.statuses.is_empty() && !filter.statuses.contains(&entry.prefs.status) {
        return false;
    }
    if !filter.tags.is_empty()
        && !filter
            .tags
            .iter()
            .any(|chosen| tag_names.iter().any(|name| name.eq_ignore_ascii_case(chosen)))
    {
        return false;
    }
    match filter.played {
        PlayedFilter::Any => {}
        PlayedFilter::Played => {
            if entry.game.launch_count == 0 {
                return false;
            }
        }
        PlayedFilter::Unplayed => {
            if entry.game.launch_count > 0 {
                return false;
            }
        }
    }
    match filter.rating {
        RatingFilter::Any => {}
        RatingFilter::AtLeast(stars) => {
            if entry.prefs.interest < stars {
                return false;
            }
        }
        RatingFilter::Unrated => {
            if entry.prefs.interest != 0 {
                return false;
            }
        }
    }
    if filter.missing_only && !entry.game.missing {
        return false;
    }
    let wants_meta = !filter.genres.is_empty()
        || !filter.publishers.is_empty()
        || filter.decade.is_some();
    if !wants_meta {
        return true;
    }
    let Some(meta) = &entry.metadata else {
        return false;
    };
    if !filter.genres.is_empty()
        && !filter
            .genres
            .iter()
            .any(|genre| meta.genres.iter().any(|g| g == genre))
    {
        return false;
    }
    if !filter.publishers.is_empty()
        && !filter
            .publishers
            .iter()
            .any(|publisher| meta.publishers.iter().any(|p| p == publisher))
    {
        return false;
    }
    if let Some(decade) = filter.decade {
        let year = year_of(meta.release_date.as_deref()).and_then(|y| y.parse::<u32>().ok());
        if year.map(|y| y / 10 * 10) != Some(decade) {
            return false;
        }
    }
    true
}

/// Sort key for a release date string: ISO `YYYY-MM-DD` when possible, also
/// for Steam's "Apr 19, 2011" text. None when there is no date.
pub fn release_sort_key(date: Option<&str>) -> Option<String> {
    let raw = date?.trim();
    if raw.is_empty() {
        return None;
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
    {
        return Some(raw[..10].to_string());
    }
    // "Apr 19, 2011"
    let cleaned: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.len() == 3 {
        let month = match cleaned[0].to_ascii_lowercase().get(..3) {
            Some("jan") => Some(1),
            Some("feb") => Some(2),
            Some("mar") => Some(3),
            Some("apr") => Some(4),
            Some("may") => Some(5),
            Some("jun") => Some(6),
            Some("jul") => Some(7),
            Some("aug") => Some(8),
            Some("sep") => Some(9),
            Some("oct") => Some(10),
            Some("nov") => Some(11),
            Some("dec") => Some(12),
            _ => None,
        };
        if let (Some(month), Ok(day), Ok(year)) = (
            month,
            cleaned[1].parse::<u32>(),
            cleaned[2].parse::<u32>(),
        ) {
            return Some(format!("{year:04}-{month:02}-{day:02}"));
        }
    }
    Some(raw.to_lowercase())
}

/// Year from a release date, e.g. "2011" from "Apr 19, 2011" or "2011-04-19".
pub fn year_of(date: Option<&str>) -> Option<String> {
    let raw = date?;
    let chars: Vec<char> = raw.chars().collect();
    for window in chars.windows(4) {
        if window.iter().all(|c| c.is_ascii_digit()) {
            let year: u32 = window.iter().collect::<String>().parse().ok()?;
            if (1950..=2100).contains(&year) {
                return Some(year.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Game, Metadata, UserPrefs};

    fn entry(id: i64, source: Source, interest: u8, meta: Option<Metadata>) -> GameEntry {
        let mut game = Game::new(source, id.to_string(), format!("Game {id}"));
        game.id = id;
        GameEntry {
            game,
            metadata: meta,
            prefs: UserPrefs {
                game_id: id,
                interest,
                ..UserPrefs::default_for(id)
            },
            launch_options: Default::default(),
        }
    }

    fn meta(release: Option<&str>) -> Option<Metadata> {
        Some(Metadata {
            title: "meta".into(),
            release_date: release.map(String::from),
            ..Metadata::default()
        })
    }

    #[test]
    fn filter_rules_combine_with_and_and_or() {
        let mut a = entry(1, Source::Gog, 4, meta(Some("2011-04-19")));
        a.game.launch_count = 0;
        let mut b = entry(2, Source::Steam, 5, meta(Some("1999-01-01")));
        b.game.launch_count = 3;
        let mut filter = GameFilter::default();
        assert!(!filter.is_active());
        assert!(matches_filter(&a, &filter, &[]));

        filter.sources = vec![Source::Gog, Source::Steam];
        assert!(matches_filter(&a, &filter, &[]));
        filter.sources = vec![Source::Epic];
        assert!(!matches_filter(&a, &filter, &[]));

        filter.clear();
        filter.rating = RatingFilter::AtLeast(4);
        assert!(matches_filter(&a, &filter, &[]));
        assert!(!matches_filter(&entry(3, Source::Gog, 0, None), &filter, &[]));
        filter.rating = RatingFilter::Unrated;
        assert!(matches_filter(&entry(3, Source::Gog, 0, None), &filter, &[]));

        filter.clear();
        filter.decade = Some(2010);
        assert!(matches_filter(&a, &filter, &[]));
        assert!(!matches_filter(&b, &filter, &[]));
        // A game with no metadata fails an active genre filter.
        assert!(!matches_filter(&entry(4, Source::Gog, 0, None), &filter, &[]));

        filter.clear();
        filter.played = PlayedFilter::Played;
        assert!(!matches_filter(&a, &filter, &[]));
        assert!(matches_filter(&b, &filter, &[]));
        filter.played = PlayedFilter::Unplayed;
        assert!(matches_filter(&a, &filter, &[]));

        filter.clear();
        filter.tags = vec!["rpg".into()];
        assert!(matches_filter(&a, &filter, &["RPG".into()]));
        assert!(!matches_filter(&a, &filter, &["Co-op".into()]));

        filter.clear();
        filter.statuses = vec![GameStatus::Backlog];
        a.prefs.status = GameStatus::Backlog;
        assert!(matches_filter(&a, &filter, &[]));
        a.prefs.status = GameStatus::Finished;
        assert!(!matches_filter(&a, &filter, &[]));

        filter.clear();
        filter.missing_only = true;
        assert!(!matches_filter(&a, &filter, &[]));
        a.game.missing = true;
        assert!(matches_filter(&a, &filter, &[]));
    }

    #[test]
    fn chips_summary_and_dates() {
        let mut filter = GameFilter::default();
        filter.toggle_source(Source::Gog);
        filter.toggle_tag("RPG".into());
        filter.played = PlayedFilter::Played;
        filter.decade = Some(2000);
        assert_eq!(
            filter.summary(),
            "GOG · #RPG · Played · 2000s"
        );
        filter.remove_chip(FilterChip::Tag("RPG".into()));
        assert!(filter.tags.is_empty());
        assert_eq!(year_of(Some("Apr 19, 2011")).as_deref(), Some("2011"));
        assert_eq!(year_of(Some("2019-08-27")).as_deref(), Some("2019"));
        assert_eq!(year_of(None), None);
        assert_eq!(
            release_sort_key(Some("Apr 19, 2011")).as_deref(),
            Some("2011-04-19")
        );
        assert_eq!(release_sort_key(Some("   ")), None);
    }
}
