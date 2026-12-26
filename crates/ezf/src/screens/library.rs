//! The library screen: sidebar views, search, sort/filter button, layout
//! switch, tile grid / list / carousel, info strip, and background art.
//!
//! Sorting and filtering are pure functions at the top of this file so they
//! can be unit tested without a window.

use crate::images::{ImageLoader, is_animated_path};
use crate::motion;
use crate::screens::osk::{self, TextTarget};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_pad::EguiPad;
use ezf_core::filter::matches_filter as core_matches_filter;
#[allow(unused_imports)]
pub use ezf_core::filter::{
    release_sort_key, year_of, FilterChip, GameFilter, LibraryFilter, PlayedFilter, RatingFilter,
};
use ezf_core::model::{
    BridgeMode, BridgeProfile, BrowsingMode, Collection, GameEntry, GameStatus, LaunchOptions,
    Layout, LibraryView, Metadata, SortKey, Source, Tag,
};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Number of sidebar views.
pub const VIEW_COUNT: usize = 10;

/// Side effect that the library screen asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryEffect {
    OpenSortFilter,
    CloseOverlay,
    SaveSetting { key: String, value: String },
    OpenDetails(i64),
    OpenReview,
    SetInterest { game_id: i64, interest: u8 },
    SetHidden { game_id: i64, hidden: bool },
    SetFavorite { game_id: i64, favorite: bool },
    Launch(i64),
    RefreshOne(i64),
    OpenFixMatch(i64),
    OpenArtPicker { game_id: i64, background: bool },
    OpenUrl { game_id: i64, url: String },
    ArtPicked { game_id: i64, background: bool, path: String },
    ClearArt { game_id: i64, background: bool },
    SearchIgdb(String),
    FixMatch { game_id: i64, igdb_id: i64 },
    AcceptCandidate(String),
    AcceptOtherExe { candidate_path: String, exe_path: String },
    DismissCandidate(String),
    LoadFolderExes { candidate_path: String, folder: String },
    OpenSettings,
    Rescan,
    SetScanRoots(Vec<String>),
    SaveIgdb { client_id: String, secret: String },
    TestIgdb { client_id: String, secret: String },
    RefreshAll,
    Undismiss(String),
    SetTheme(String),
    OpenThemeEditor,
    ThemeEditorSave { new_copy: bool },
    ThemeEditorDuplicate,
    ThemeEditorRename,
    ThemeEditorDelete(String),
    ThemeEditorOpenFolder,
    SetGameBridge {
        game_id: i64,
        profile_id: Option<i64>,
        mode: BridgeMode,
    },
    OpenBridgeEditor(Option<i64>),
    SaveBridgeProfile { profile: BridgeProfile },
    DeleteBridgeProfile(i64),
    DuplicateBridgeProfile(i64),
    NewCollection,
    AddToCollection { collection_id: i64, game_id: i64 },
    RemoveFromCollection { collection_id: i64, game_id: i64 },
    SaveShelves(Vec<String>),
    SaveLaunchOptions { options: LaunchOptions },
    TogglePlayNext(i64),
    AddManualGame { exe_path: String, title: String },
    BackupNow,
    RestoreBackup(String),
    ExportUserData(String),
    ImportUserData(String),
    SetStartWithWindows(bool),
    SetStatus { game_id: i64, status: GameStatus },
    SetNotes { game_id: i64, notes: String },
    AddTag { game_id: i64, name: String },
    RemoveTag { game_id: i64, tag_id: i64 },
    NewTag,
    DeleteTag(i64),
    NewSmartCollection,
    EditSmartCollection(i64),
    SaveSmartCollection {
        id: Option<i64>,
        name: String,
        rules: GameFilter,
    },
    DeleteSmartCollection(i64),
    NewBulkTag,
    BulkAddToCollection {
        collection_id: i64,
        game_ids: Vec<i64>,
    },
    BulkSetStatus {
        status: GameStatus,
        game_ids: Vec<i64>,
    },
    BulkAddTag {
        name: String,
        game_ids: Vec<i64>,
    },
    BulkSetHidden {
        game_ids: Vec<i64>,
        hidden: bool,
    },
}

/// Quick menu opened by a long press on a game tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickMenuState {
    pub game_id: i64,
    pub pending_focus: bool,
}

/// Hold time for the tile quick menu, in seconds.
pub const QUICK_MENU_HOLD_SECS: f64 = 0.5;

/// Index of a view in `LibraryView::ALL` (0..VIEW_COUNT).
pub fn view_index(view: LibraryView) -> usize {
    LibraryView::ALL
        .iter()
        .position(|v| *v == view)
        .unwrap_or(0)
}

/// Short sidebar label for a view.
pub fn view_label(view: LibraryView) -> &'static str {
    match view {
        LibraryView::All => "All",
        LibraryView::Favorites => "Favorites",
        LibraryView::Recent => "Recent",
        LibraryView::Playing => "Playing",
        LibraryView::Backlog => "Backlog",
        LibraryView::Steam => "Steam",
        LibraryView::Epic => "Epic",
        LibraryView::Gog => "GOG",
        LibraryView::Loose => "Loose",
        LibraryView::Hidden => "Hidden",
    }
}

/// Human label for a sort key.
pub fn sort_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Title => "Title",
        SortKey::ReleaseDate => "Release date",
        SortKey::Publisher => "Publisher",
        SortKey::Genre => "Genre",
        SortKey::Interest => "Interest",
        SortKey::LastPlayed => "Last played",
        SortKey::RecentlyAdded => "Recently added",
        SortKey::Playtime => "Playtime",
    }
}

/// Draft of the smart collection editor (new or edit).
#[derive(Debug, Clone)]
pub struct SmartDraft {
    pub id: Option<i64>,
    pub name: String,
    pub rules: GameFilter,
    pub error: Option<String>,
    pub delete_confirm: bool,
    pub pending_focus: bool,
}

impl SmartDraft {
    pub fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            rules: GameFilter::default(),
            error: None,
            delete_confirm: false,
            pending_focus: true,
        }
    }

    pub fn edit(collection: &Collection) -> Self {
        Self {
            id: Some(collection.id),
            name: collection.name.clone(),
            rules: collection.rules.clone().unwrap_or_default(),
            error: None,
            delete_confirm: false,
            pending_focus: true,
        }
    }
}

/// Which list a bulk action opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkPicker {
    Collection,
    Status,
    Tag,
}

/// Library screen state: current view, search, filters, sort, layout per
/// view, and the focused game.
#[derive(Debug, Clone)]
pub struct LibraryState {
    pub view: LibraryView,
    pub search: String,
    pub filter: LibraryFilter,
    pub sort: SortKey,
    /// Game id that had focus last (drives the info strip and background).
    pub focused_id: Option<i64>,
    /// Layout per view (saved in settings as `layout.<view>`).
    pub layouts: [Layout; VIEW_COUNT],
    /// Browsing mode per view (saved in settings as `browsing.<view>`).
    pub browsing: [BrowsingMode; VIEW_COUNT],
    /// True when the focused widget is a game in the content area.
    pub focus_in_content: bool,
    /// Game id to focus (and scroll to) at the next draw.
    pub pending_game_focus: Option<i64>,
    /// Sidebar view whose button should get focus at the next draw.
    pub pending_nav_focus: Option<LibraryView>,
    /// True when the "Review loose installs" button should get focus at the
    /// next draw (Loose view with no games yet).
    pub pending_review_focus: bool,
    /// User collections shown in the sidebar.
    pub collections: Vec<Collection>,
    /// Collection currently open, or `None` for a fixed sidebar view.
    pub collection_id: Option<i64>,
    /// Game id -> collection ids that contain it.
    pub game_collections: HashMap<i64, Vec<i64>>,
    /// All user tags in the library, sorted by name.
    pub tags: Vec<Tag>,
    /// Game id -> tag ids on it.
    pub game_tags: HashMap<i64, Vec<i64>>,
    /// Smart shelves shown on the All view, in order.
    pub shelves: Vec<String>,
    /// Play next queue (game ids, in order), for labels.
    pub play_next: Vec<i64>,
    /// Open long-press quick menu.
    pub quick_menu: Option<QuickMenuState>,
    /// True while the "Jump to letter..." modal is open.
    pub jump_open: bool,
    /// True when the jump modal should give focus to its first button.
    pub jump_pending_focus: bool,
    /// True when Group by series is on (saved setting `group_series`).
    pub group_series: bool,
    /// Open smart collection editor draft.
    pub smart_draft: Option<SmartDraft>,
    /// True while several games are marked for a bulk action.
    pub select_mode: bool,
    /// Marked game ids in select mode.
    pub selected: BTreeSet<i64>,
    /// Open bulk action picker.
    pub bulk_picker: Option<BulkPicker>,
    /// True when the bulk picker should give focus to its first option.
    pub bulk_picker_focus: bool,
    /// Tile that is being held for the quick menu.
    hold_game: Option<i64>,
    hold_started: f64,
    hold_fired: bool,
    hold_progress: f32,
    /// Selection drawn in the last frame (to detect view changes).
    last_drawn_selection: (LibraryView, Option<i64>),
    /// Sidebar blade slide state (where the lit plate slides from).
    blade_slide: motion::BladeSlide,
    /// Hero background crossfade state (old and new art paths).
    hero_fade: motion::HeroFade,
    /// Hero blade cover crossfade state (old and new cover paths).
    cover_fade: motion::HeroFade,
    /// Staggered content entrance after a blade change.
    stagger: motion::Stagger,
    /// Single lit focus plate that glides between focused game widgets.
    focus_glide: motion::FocusGlide,
    /// Focused game widget this frame: its id, rect, and visible clip.
    focus_slot: Option<(egui::Id, egui::Rect, egui::Rect)>,
}

impl LibraryState {
    pub fn new(
        layouts: [Layout; VIEW_COUNT],
        browsing: [BrowsingMode; VIEW_COUNT],
        sort: SortKey,
    ) -> Self {
        Self {
            view: LibraryView::All,
            search: String::new(),
            filter: LibraryFilter::default(),
            sort,
            focused_id: None,
            layouts,
            browsing,
            focus_in_content: false,
            pending_game_focus: None,
            pending_nav_focus: None,
            pending_review_focus: false,
            collections: Vec::new(),
            collection_id: None,
            game_collections: HashMap::new(),
            tags: Vec::new(),
            game_tags: HashMap::new(),
            shelves: ezf_core::settings::default_shelves(),
            play_next: Vec::new(),
            quick_menu: None,
            jump_open: false,
            jump_pending_focus: false,
            group_series: false,
            smart_draft: None,
            select_mode: false,
            selected: BTreeSet::new(),
            bulk_picker: None,
            bulk_picker_focus: false,
            hold_game: None,
            hold_started: 0.0,
            hold_fired: false,
            hold_progress: 0.0,
            last_drawn_selection: (LibraryView::All, None),
            blade_slide: motion::BladeSlide::default(),
            hero_fade: motion::HeroFade::default(),
            cover_fade: motion::HeroFade::default(),
            stagger: motion::Stagger::default(),
            focus_glide: motion::FocusGlide::default(),
            focus_slot: None,
        }
    }

    /// Close the jump-to-letter modal with no change.
    pub fn close_jump(&mut self) {
        self.jump_open = false;
        self.jump_pending_focus = false;
    }

    /// Enter select mode with one game marked.
    pub fn enter_select(&mut self, game_id: i64) {
        self.select_mode = true;
        self.selected.clear();
        self.selected.insert(game_id);
        self.bulk_picker = None;
        self.quick_menu = None;
    }

    /// Mark or unmark one game while in select mode.
    pub fn toggle_selected(&mut self, game_id: i64) {
        if self.selected.contains(&game_id) {
            self.selected.remove(&game_id);
        } else {
            self.selected.insert(game_id);
        }
    }

    /// Leave select mode and clear the marks.
    pub fn exit_select(&mut self) {
        self.select_mode = false;
        self.selected.clear();
        self.bulk_picker = None;
    }

    /// Drop marks for games that left the view. Leave select mode when no
    /// marked game is left.
    pub fn prune_selected(&mut self, game_ids: &[i64]) {
        for id in game_ids {
            self.selected.remove(id);
        }
        if self.select_mode && self.selected.is_empty() {
            self.exit_select();
        }
    }

    /// The collection with rules when a smart collection is open.
    pub fn smart_collection(&self) -> Option<&Collection> {
        let id = self.collection_id?;
        self.collections
            .iter()
            .find(|c| c.id == id && c.rules.is_some())
    }

    /// True when a user collection is open instead of a fixed view.
    #[allow(dead_code)]
    pub fn is_collection_view(&self) -> bool {
        self.collection_id.is_some()
    }

    /// Sidebar label of the current view: a collection name or fixed label.
    pub fn current_view_label(&self) -> String {
        if let Some(id) = self.collection_id {
            return self
                .collections
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "Collection".into());
        }
        view_label(self.view).to_string()
    }

    /// Collection ids that contain `game_id`.
    pub fn game_collections(&self, game_id: i64) -> &[i64] {
        self.game_collections
            .get(&game_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Open a user collection, or return to the fixed view when `None`.
    pub fn select_collection(&mut self, id: Option<i64>) {
        self.collection_id = id;
        if id.is_some() {
            // Collections use the All view layout and browsing mode.
            self.view = LibraryView::All;
        }
        self.filter.clear();
    }

    /// Tag ids on a game.
    pub fn game_tag_ids(&self, game_id: i64) -> &[i64] {
        self.game_tags
            .get(&game_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Replace the collection list, membership, tags, and tag links after a
    /// worker reload.
    pub fn set_collections(
        &mut self,
        collections: Vec<Collection>,
        game_collections: HashMap<i64, Vec<i64>>,
        tags: Vec<Tag>,
        game_tags: HashMap<i64, Vec<i64>>,
    ) {
        self.collections = collections;
        self.game_collections = game_collections;
        self.tags = tags;
        self.game_tags = game_tags;
        if let Some(id) = self.collection_id {
            if !self.collections.iter().any(|c| c.id == id) {
                self.collection_id = None;
                self.view = LibraryView::All;
            }
        }
    }

    pub fn layout(&self) -> Layout {
        self.layouts[view_index(self.view)]
    }

    pub fn browsing_mode(&self) -> BrowsingMode {
        self.browsing[view_index(self.view)]
    }

    #[allow(dead_code)]
    pub fn next_view(&mut self) {
        let index = view_index(self.view);
        self.collection_id = None;
        self.view = LibraryView::ALL[(index + 1) % VIEW_COUNT];
        self.filter.clear();
    }

    #[allow(dead_code)]
    pub fn previous_view(&mut self) {
        let index = view_index(self.view);
        self.collection_id = None;
        self.view = LibraryView::ALL[(index + VIEW_COUNT - 1) % VIEW_COUNT];
        self.filter.clear();
    }

    /// Position of the open blade in the deck order (views, then collections).
    fn blade_position(&self) -> Option<usize> {
        if let Some(id) = self.collection_id {
            return self
                .collections
                .iter()
                .position(|c| c.id == id)
                .map(|i| VIEW_COUNT + i);
        }
        Some(view_index(self.view))
    }

    /// Open the blade at `index` in the deck order.
    fn open_blade(&mut self, index: usize) {
        if index < VIEW_COUNT {
            self.collection_id = None;
            self.view = LibraryView::ALL[index];
            self.filter.clear();
        } else if let Some(id) = self.collections.get(index - VIEW_COUNT).map(|c| c.id) {
            self.select_collection(Some(id));
        } else {
            self.collection_id = None;
            self.view = LibraryView::ALL[index % VIEW_COUNT];
            self.filter.clear();
        }
    }

    /// Next blade in the deck: fixed views, then user collections, wrapping.
    pub fn next_blade(&mut self) {
        let len = VIEW_COUNT + self.collections.len();
        if let Some(current) = self.blade_position() {
            self.open_blade((current + 1) % len);
        }
    }

    /// Previous blade in the deck, wrapping.
    pub fn previous_blade(&mut self) {
        let len = VIEW_COUNT + self.collections.len();
        if let Some(current) = self.blade_position() {
            self.open_blade((current + len - 1) % len);
        }
    }

    /// Give the first visible game focus when nothing has focus yet.
    pub fn focus_first_game(&mut self, entries: &[GameEntry]) {
        if self.focused_id.is_none() && self.pending_game_focus.is_none() {
            let visible = visible_games(entries, self);
            self.pending_game_focus = visible.first().map(|&i| entries[i].game.id);
        }
    }

    /// Change the sort key. The focused game stays focused and is scrolled
    /// into view in the new order. When the focused game is not in the new
    /// list, the first visible game gets focus.
    pub fn set_sort(&mut self, key: SortKey, entries: &[GameEntry]) {
        if self.sort == key {
            return;
        }
        self.sort = key;
        let visible = visible_games(entries, self);
        let target = self
            .focused_id
            .filter(|id| visible.iter().any(|&i| entries[i].game.id == *id))
            .or_else(|| visible.first().map(|&i| entries[i].game.id));
        if let Some(id) = target {
            self.pending_game_focus = Some(id);
        }
    }

    /// Label of the current layout: "Tiles", "List", or "Carousel".
    pub fn layout_label(&self) -> &'static str {
        match (self.browsing_mode(), self.layout()) {
            (BrowsingMode::Carousel, _) => "Carousel",
            (BrowsingMode::Scroll, Layout::List) => "List",
            (BrowsingMode::Scroll, Layout::Tiles) => "Tiles",
        }
    }

    /// Switch the current view's layout: tiles -> list -> carousel -> tiles.
    /// Adds the two settings to save to `effects`.
    pub fn cycle_layout(&mut self, effects: &mut Vec<LibraryEffect>) {
        let index = view_index(self.view);
        let (layout, browsing) = match (self.browsing[index], self.layouts[index]) {
            (BrowsingMode::Carousel, _) => (Layout::Tiles, BrowsingMode::Scroll),
            (BrowsingMode::Scroll, Layout::Tiles) => (Layout::List, BrowsingMode::Scroll),
            (BrowsingMode::Scroll, Layout::List) => (Layout::Tiles, BrowsingMode::Carousel),
        };
        self.layouts[index] = layout;
        self.browsing[index] = browsing;
        let view = self.view.as_str();
        effects.push(LibraryEffect::SaveSetting {
            key: format!("layout.{view}"),
            value: layout.as_str().to_string(),
        });
        effects.push(LibraryEffect::SaveSetting {
            key: format!("browsing.{view}"),
            value: browsing.as_str().to_string(),
        });
        // Keep focus (and the view position) on the same game in the new
        // layout. Game widgets use stable ids, so the focus carries over.
        if self.focus_in_content {
            if let Some(id) = self.focused_id {
                self.pending_game_focus = Some(id);
            }
        }
    }

    /// Called when the game list is reloaded: drop the focused id when that
    /// game is gone.
    pub fn on_library_changed(&mut self, entries: &[GameEntry]) {
        if let Some(id) = self.focused_id {
            if !entries.iter().any(|entry| entry.game.id == id) {
                self.focused_id = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// View, search, filter, and sort logic (pure, testable)
// ---------------------------------------------------------------------------

/// True when the game belongs to a sidebar view.
pub fn in_view(entry: &GameEntry, view: LibraryView) -> bool {
    let game = &entry.game;
    if view == LibraryView::Hidden {
        return game.hidden;
    }
    if game.hidden {
        return false;
    }
    match view {
        LibraryView::All => true,
        LibraryView::Favorites => entry.prefs.favorite,
        LibraryView::Recent => game.launch_count > 0,
        LibraryView::Playing => entry.prefs.status == GameStatus::Playing,
        LibraryView::Backlog => entry.prefs.status == GameStatus::Backlog,
        LibraryView::Steam => game.source == Source::Steam,
        LibraryView::Epic => game.source == Source::Epic,
        LibraryView::Gog => game.source == Source::Gog,
        LibraryView::Loose => matches!(game.source, Source::Loose | Source::Manual),
        LibraryView::Hidden => true,
    }
}

/// Tag names on one game, from its tag ids.
pub fn tag_names_for_game(
    game_id: i64,
    tags: &[Tag],
    game_tags: &HashMap<i64, Vec<i64>>,
) -> Vec<String> {
    let Some(ids) = game_tags.get(&game_id) else {
        return Vec::new();
    };
    tags.iter()
        .filter(|tag| ids.contains(&tag.id))
        .map(|tag| tag.name.clone())
        .collect()
}

/// Search covers title, publisher, genre, developer, and tag names
/// (case-insensitive substring).
pub fn matches_search(entry: &GameEntry, search: &str, tag_names: &[String]) -> bool {
    let needle = search.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    if entry.game.title.to_lowercase().contains(&needle) {
        return true;
    }
    if tag_names.iter().any(|t| t.to_lowercase().contains(&needle)) {
        return true;
    }
    if let Some(meta) = &entry.metadata {
        if meta
            .publishers
            .iter()
            .any(|p| p.to_lowercase().contains(&needle))
        {
            return true;
        }
        if meta
            .genres
            .iter()
            .any(|g| g.to_lowercase().contains(&needle))
        {
            return true;
        }
        if meta
            .developers
            .iter()
            .any(|d| d.to_lowercase().contains(&needle))
        {
            return true;
        }
    }
    false
}

/// True when the game passes every active filter category. The logic lives
/// in `ezf_core::filter` so the filter overlay and smart collection rules run
/// the same code. `tag_names` are the tag names on this game.
pub fn matches_filter(entry: &GameEntry, filter: &LibraryFilter, tag_names: &[String]) -> bool {
    core_matches_filter(entry, filter, tag_names)
}

fn cmp_opt<T: Ord>(a: Option<T>, b: Option<T>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => {
            if descending {
                y.cmp(&x)
            } else {
                x.cmp(&y)
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn meta_of(entry: &GameEntry) -> Option<&Metadata> {
    entry.metadata.as_ref()
}

fn first_publisher(entry: &GameEntry) -> Option<String> {
    meta_of(entry)?
        .publishers
        .first()
        .map(|p| p.to_lowercase())
}

fn first_genre(entry: &GameEntry) -> Option<String> {
    meta_of(entry)?.genres.first().map(|g| g.to_lowercase())
}

/// Compare two games for a sort key. Ties fall back to title A..Z.
///
/// - Release date: newest first, no date last.
/// - Interest: rated first, high to low, unrated last.
/// - Last played / recently added: most recent first, never played last.
/// - Publisher / genre: A..Z, missing last.
pub fn compare_entries(a: &GameEntry, b: &GameEntry, sort: SortKey) -> Ordering {
    let order = match sort {
        SortKey::Title => Ordering::Equal,
        SortKey::ReleaseDate => cmp_opt(
            release_sort_key(meta_of(a).and_then(|m| m.release_date.as_deref())),
            release_sort_key(meta_of(b).and_then(|m| m.release_date.as_deref())),
            true,
        ),
        SortKey::Publisher => cmp_opt(first_publisher(a), first_publisher(b), false),
        SortKey::Genre => cmp_opt(first_genre(a), first_genre(b), false),
        SortKey::Interest => {
            let ia = a.prefs.interest;
            let ib = b.prefs.interest;
            match (ia == 0, ib == 0) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => ib.cmp(&ia),
            }
        }
        SortKey::LastPlayed => cmp_opt(
            a.game.last_launched_at.map(Some),
            b.game.last_launched_at.map(Some),
            true,
        ),
        SortKey::RecentlyAdded => b.game.added_at.cmp(&a.game.added_at),
        SortKey::Playtime => b.game.playtime_secs.cmp(&a.game.playtime_secs),
    };
    order.then_with(|| {
        a.game
            .title
            .to_lowercase()
            .cmp(&b.game.title.to_lowercase())
    })
}

/// True when the game is a member of a smart collection rule: not hidden and
/// passing every active rule. An inactive rule matches no games.
pub fn smart_matches(entry: &GameEntry, rules: &GameFilter, tag_names: &[String]) -> bool {
    !entry.game.hidden && rules.is_active() && matches_filter(entry, rules, tag_names)
}

/// Live count of a smart collection: non-hidden games that pass the rules.
pub fn smart_collection_count(
    entries: &[GameEntry],
    rules: &GameFilter,
    tags: &[Tag],
    game_tags: &HashMap<i64, Vec<i64>>,
) -> usize {
    entries
        .iter()
        .filter(|entry| {
            let names = tag_names_for_game(entry.game.id, tags, game_tags);
            smart_matches(entry, rules, &names)
        })
        .count()
}

/// True when the game belongs to the current view: a user collection when
/// one is open, else the fixed sidebar view.
pub fn in_current_view(entry: &GameEntry, state: &LibraryState) -> bool {
    if let Some(collection_id) = state.collection_id {
        if let Some(collection) = state.collections.iter().find(|c| c.id == collection_id) {
            if let Some(rules) = &collection.rules {
                let names =
                    tag_names_for_game(entry.game.id, &state.tags, &state.game_tags);
                return smart_matches(entry, rules, &names);
            }
        }
        return !entry.game.hidden
            && state
                .game_collections
                .get(&entry.game.id)
                .map(|ids| ids.contains(&collection_id))
                .unwrap_or(false);
    }
    in_view(entry, state.view)
}

// ---------------------------------------------------------------------------
// Series grouping (pure, testable)
// ---------------------------------------------------------------------------

/// One group of games under a series header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesGroup {
    pub title: String,
    pub indices: Vec<usize>,
}

/// Series name of a game, trimmed; empty or missing gives None.
pub fn series_of(entry: &GameEntry) -> Option<&str> {
    entry
        .metadata
        .as_ref()
        .and_then(|m| m.series.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Group visible entries by series. Groups sort A..Z ignoring case; inside a
/// group games sort by release date oldest first, missing date last, then
/// title A..Z ignoring case. Games without a series form one last group
/// `No series`. Empty groups are never returned.
pub fn group_by_series(entries: &[GameEntry], visible: &[usize]) -> Vec<SeriesGroup> {
    let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new();
    for &index in visible {
        let entry = &entries[index];
        let (key, title) = match series_of(entry) {
            Some(name) => (name.to_lowercase(), name.to_string()),
            None => (String::new(), "No series".to_string()),
        };
        let pos = if key.is_empty() {
            None
        } else {
            groups.iter().position(|(k, _, _)| *k == key)
        };
        match pos {
            Some(i) => groups[i].2.push(index),
            None => groups.push((key, title, vec![index])),
        }
    }
    let mut serial: Vec<(String, String, Vec<usize>)> = groups
        .into_iter()
        .filter(|(k, _, _)| !k.is_empty())
        .collect();
    serial.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    let no_series: Vec<usize> = visible
        .iter()
        .copied()
        .filter(|&i| series_of(&entries[i]).is_none())
        .collect();
    let mut out: Vec<SeriesGroup> = serial
        .into_iter()
        .map(|(_, title, mut indices)| {
            sort_inside_series(entries, &mut indices);
            SeriesGroup { title, indices }
        })
        .collect();
    if !no_series.is_empty() {
        let mut indices = no_series;
        sort_inside_series(entries, &mut indices);
        out.push(SeriesGroup {
            title: "No series".into(),
            indices,
        });
    }
    out
}

fn sort_inside_series(entries: &[GameEntry], indices: &mut [usize]) {
    indices.sort_by(|&a, &b| {
        let da = release_sort_key(meta_of(&entries[a]).and_then(|m| m.release_date.as_deref()));
        let db = release_sort_key(meta_of(&entries[b]).and_then(|m| m.release_date.as_deref()));
        cmp_opt(da, db, false).then_with(|| {
            entries[a]
                .game
                .title
                .to_lowercase()
                .cmp(&entries[b].game.title.to_lowercase())
        })
    });
}

/// True when at least one visible game has a series name.
pub fn any_series(entries: &[GameEntry], visible: &[usize]) -> bool {
    visible
        .iter()
        .any(|&index| series_of(&entries[index]).is_some())
}

/// Split indices into rows of at most `columns` items.
pub fn row_slices(indices: &[usize], columns: usize) -> Vec<&[usize]> {
    let columns = columns.max(1);
    indices.chunks(columns).collect()
}

/// Label of the select action bar, for example "3 selected".
pub fn select_label(count: usize) -> String {
    format!("{count} selected")
}

/// Indices of the entries visible in the current view, in sort order.
pub fn visible_games(entries: &[GameEntry], state: &LibraryState) -> Vec<usize> {
    let mut out: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            let names = tag_names_for_game(entry.game.id, &state.tags, &state.game_tags);
            in_current_view(entry, state)
                && matches_filter(entry, &state.filter, &names)
                && matches_search(entry, &state.search, &names)
        })
        .map(|(index, _)| index)
        .collect();
    if state.view == LibraryView::Recent {
        // Recent is always newest launch first, independent of the sort key.
        out.sort_by(|&a, &b| {
            compare_entries(&entries[a], &entries[b], SortKey::LastPlayed)
        });
    } else {
        out.sort_by(|&a, &b| compare_entries(&entries[a], &entries[b], state.sort));
    }
    out
}

/// Games that share a genre or publisher with `game_id`, ranked by interest
/// (rated first, high to low) and then title. Hidden games and the game itself
/// are left out.
pub fn more_like_this(entries: &[GameEntry], game_id: i64) -> Vec<usize> {
    let Some(source) = entries.iter().find(|e| e.game.id == game_id) else {
        return Vec::new();
    };
    let Some(meta) = source.metadata.as_ref() else {
        return Vec::new();
    };
    let genres = &meta.genres;
    let publishers = &meta.publishers;
    if genres.is_empty() && publishers.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            if entry.game.id == game_id || entry.game.hidden {
                return false;
            }
            let Some(other) = entry.metadata.as_ref() else {
                return false;
            };
            other.genres.iter().any(|g| genres.contains(g))
                || other.publishers.iter().any(|p| publishers.contains(p))
        })
        .map(|(index, _)| index)
        .collect();
    out.sort_by(|&a, &b| compare_entries(&entries[a], &entries[b], SortKey::Interest));
    out
}

/// Keep only queue ids that still exist in the library, in queue order.
pub fn clean_play_next(queue: &[i64], entries: &[GameEntry]) -> Vec<i64> {
    queue
        .iter()
        .copied()
        .filter(|id| entries.iter().any(|entry| entry.game.id == *id))
        .collect()
}

// ---------------------------------------------------------------------------
// Smart shelves (pure, testable)
// ---------------------------------------------------------------------------

/// Fixed shelf ids, in their default order.
pub const SHELF_IDS: [&str; 4] = ["continue", "favorites", "top_rated", "unplayed"];

/// Human label for a shelf id.
pub fn shelf_label(id: &str) -> &'static str {
    match id {
        "continue" => "Continue playing",
        "favorites" => "Favorites",
        "top_rated" => "Top rated",
        "unplayed" => "Unplayed",
        _ => "Shelf",
    }
}

/// Shelf ids from the saved setting, in that order, with unknown ids dropped.
pub fn ordered_shelves(configured: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for raw in configured {
        let id = raw.as_str();
        if let Some(known) = SHELF_IDS.iter().copied().find(|s| *s == id) {
            if !out.contains(&known) {
                out.push(known);
            }
        }
    }
    out
}

/// Game indices for one smart shelf.
///
/// - Continue playing: launched games, newest launch first (Recent).
/// - Favorites: favorite games, A..Z.
/// - Top rated: interest 5 then 4, then A..Z.
/// - Unplayed: no launches yet, A..Z.
///
/// Hidden games never show on a shelf.
pub fn shelf_games(entries: &[GameEntry], shelf_id: &str) -> Vec<usize> {
    let mut out: Vec<usize> = match shelf_id {
        "continue" => entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.game.hidden && e.game.launch_count > 0)
            .map(|(i, _)| i)
            .collect(),
        "favorites" => entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.game.hidden && e.prefs.favorite)
            .map(|(i, _)| i)
            .collect(),
        "top_rated" => entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.game.hidden && e.prefs.interest >= 4)
            .map(|(i, _)| i)
            .collect(),
        "unplayed" => entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.game.hidden && e.game.launch_count == 0)
            .map(|(i, _)| i)
            .collect(),
        _ => Vec::new(),
    };
    match shelf_id {
        "continue" => out.sort_by(|&a, &b| {
            compare_entries(&entries[a], &entries[b], SortKey::LastPlayed)
        }),
        "top_rated" => out.sort_by(|&a, &b| {
            let ia = entries[a].prefs.interest;
            let ib = entries[b].prefs.interest;
            ib.cmp(&ia).then_with(|| {
                entries[a]
                    .game
                    .title
                    .to_lowercase()
                    .cmp(&entries[b].game.title.to_lowercase())
            })
        }),
        _ => out.sort_by(|&a, &b| {
            entries[a]
                .game
                .title
                .to_lowercase()
                .cmp(&entries[b].game.title.to_lowercase())
        }),
    }
    out
}

/// Unique genres across all entries, A..Z (for the filter overlay).
pub fn all_genres(entries: &[GameEntry]) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    for entry in entries {
        if let Some(meta) = &entry.metadata {
            for genre in &meta.genres {
                set.insert(genre.clone());
            }
        }
    }
    set.into_iter().collect()
}

/// Unique publishers across all entries, A..Z (for the filter overlay).
pub fn all_publishers(entries: &[GameEntry]) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    for entry in entries {
        if let Some(meta) = &entry.metadata {
            for publisher in &meta.publishers {
                set.insert(publisher.clone());
            }
        }
    }
    set.into_iter().collect()
}

/// Release decades present in the library, oldest first (2000 means the
/// 2000s). Games with no release date add nothing.
pub fn all_decades(entries: &[GameEntry]) -> Vec<u32> {
    let mut set = std::collections::BTreeSet::new();
    for entry in entries {
        if let Some(meta) = &entry.metadata {
            if let Some(year) =
                year_of(meta.release_date.as_deref()).and_then(|y| y.parse::<u32>().ok())
            {
                set.insert(year / 10 * 10);
            }
        }
    }
    set.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Jump to letter (pure, testable)
// ---------------------------------------------------------------------------

/// True when the jump-to-letter button is shown: title sort and a long list.
pub fn jump_available(sort: SortKey, visible_len: usize) -> bool {
    sort == SortKey::Title && visible_len >= 40
}

/// The letters in the jump modal, in order: A..Z then `#`.
pub fn jump_letters() -> Vec<char> {
    let mut out: Vec<char> = ('A'..='Z').collect();
    out.push('#');
    out
}

/// Title group: the first letter or digit, upper case. Digits and symbols
/// give `#`; titles with no letter or digit also give `#`.
pub fn letter_of(title: &str) -> char {
    for ch in title.chars() {
        if ch.is_alphabetic() {
            return if ch.is_ascii_alphabetic() {
                ch.to_ascii_uppercase()
            } else {
                '#'
            };
        }
        if ch.is_numeric() {
            return '#';
        }
    }
    '#'
}

/// Game id of the first visible game in the given letter group, in the
/// current sort order.
pub fn first_visible_for_letter(
    entries: &[GameEntry],
    state: &LibraryState,
    letter: char,
) -> Option<i64> {
    visible_games(entries, state)
        .into_iter()
        .map(|index| &entries[index])
        .find(|entry| letter_of(&entry.game.title) == letter)
        .map(|entry| entry.game.id)
}

// ---------------------------------------------------------------------------
// Paths and labels
// ---------------------------------------------------------------------------

/// Stable widget id for a game card / row / carousel item.
pub fn game_widget_id(game_id: i64) -> egui::Id {
    egui::Id::unique(("ezf_game", game_id))
}

/// Stable widget id for a sidebar view button.
pub fn view_widget_id(view: LibraryView) -> egui::Id {
    egui::Id::unique(("ezf_view", view.as_str()))
}

/// Stable widget id for a sidebar collection button.
pub fn collection_widget_id(id: i64) -> egui::Id {
    egui::Id::unique(("ezf_collection", id))
}

/// Stable widget id for the "+ New collection" sidebar row.
pub fn new_collection_widget_id() -> egui::Id {
    egui::Id::unique("ezf_new_collection")
}

/// Stable widget id for the "+ New smart collection" sidebar row.
pub fn new_smart_collection_widget_id() -> egui::Id {
    egui::Id::unique("ezf_new_smart_collection")
}

fn existing_file(path: &str) -> bool {
    !path.trim().is_empty() && Path::new(path).is_file()
}

/// Request the game cover only for items on screen, and return the first
/// cover path with a loaded texture (custom cover wins over scraped cover).
/// File checks happen once inside the image loader, not on every frame.
fn shown_cover(images: &mut ImageLoader, entry: &GameEntry, on_screen: bool) -> Option<String> {
    let custom = entry
        .prefs
        .custom_cover
        .as_deref()
        .filter(|p| !p.trim().is_empty());
    let scraped = entry
        .metadata
        .as_ref()
        .and_then(|m| m.cover_url.as_deref())
        .filter(|p| !p.trim().is_empty());
    for path in [custom, scraped].into_iter().flatten() {
        if on_screen {
            if !images.request(path) {
                continue;
            }
            if images.texture(path).is_some() {
                return Some(path.to_string());
            }
            // The custom cover exists but is still loading; do not fall back.
            if Some(path) == custom {
                return None;
            }
            continue;
        }
        if images.texture(path).is_some() {
            return Some(path.to_string());
        }
    }
    None
}

/// Cover image path for a game: custom cover first, then scraped cover.
pub fn cover_path(entry: &GameEntry) -> Option<String> {
    if let Some(path) = &entry.prefs.custom_cover {
        if existing_file(path) {
            return Some(path.clone());
        }
    }
    entry
        .metadata
        .as_ref()
        .and_then(|m| m.cover_url.clone())
        .filter(|path| existing_file(path))
}

/// Background image path for the focused game: custom background, then
/// scraped artwork, then header image, then the theme background.
#[allow(dead_code)]
pub fn background_path(entry: &GameEntry, theme: &Theme) -> Option<String> {
    if let Some(path) = &entry.prefs.custom_background {
        if existing_file(path) {
            return Some(path.clone());
        }
    }
    if let Some(meta) = &entry.metadata {
        if let Some(path) = &meta.background_url {
            if existing_file(path) {
                return Some(path.clone());
            }
        }
        if let Some(path) = &meta.header_url {
            if existing_file(path) {
                return Some(path.clone());
            }
        }
    }
    theme
        .background
        .image
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .filter(|path| existing_file(path))
}

/// Background path with local folder media: custom background, scraped
/// animated background, auto-detected local video or GIF, scraped still
/// background, header, then the theme background.
pub fn background_path_cached(
    entry: &GameEntry,
    theme: &Theme,
    images: &mut ImageLoader,
) -> Option<String> {
    if let Some(path) = &entry.prefs.custom_background {
        if existing_file(path) {
            return Some(path.clone());
        }
    }
    if let Some(meta) = &entry.metadata {
        if let Some(path) = &meta.background_url {
            if existing_file(path) && is_animated_path(path) {
                return Some(path.clone());
            }
        }
    }
    if let Some(local) = images.local_media_preview(entry) {
        return Some(local);
    }
    if let Some(meta) = &entry.metadata {
        if let Some(path) = &meta.background_url {
            if existing_file(path) {
                return Some(path.clone());
            }
        }
        if let Some(path) = &meta.header_url {
            if existing_file(path) {
                return Some(path.clone());
            }
        }
    }
    theme
        .background
        .image
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .filter(|path| existing_file(path))
}

/// Short detail text for the list layout.
pub fn detail_line(entry: &GameEntry) -> String {
    let mut parts = vec![entry.game.source.to_string()];
    if entry.prefs.favorite {
        parts.push("♥ favorite".into());
    }
    if let Some(meta) = &entry.metadata {
        if let Some(year) = year_of(meta.release_date.as_deref()) {
            parts.push(year);
        }
        if let Some(genre) = meta.genres.first() {
            parts.push(genre.clone());
        }
    }
    if entry.prefs.status != GameStatus::None {
        parts.push(entry.prefs.status.label().to_string());
    }
    parts.join(" · ")
}

/// Stars text for the info strip: filled and empty stars, or "unrated".
pub fn stars_text(interest: u8) -> String {
    if interest == 0 {
        return "unrated".to_string();
    }
    let filled = interest.min(5) as usize;
    let mut out = String::new();
    for i in 0..5 {
        out.push(if i < filled { '★' } else { '☆' });
    }
    out
}

/// Player text for the info strip: live players when known, else IGDB rating
/// count, else nothing.
pub fn players_text(meta: &Metadata) -> Option<String> {
    if let Some(current) = meta.player_current {
        return Some(format!("{current} playing"));
    }
    meta.rating_count.map(|count| format!("{count} IGDB ratings"))
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

/// Height kept free at the bottom of the content area for the hero band.
const HERO_HEIGHT: f32 = 148.0;
/// Height of the mirrored floor strip under each smart shelf row.
const SHELF_FLOOR_H: f32 = 24.0;
/// Small gap kept free above the bottom hint strip.
const HINT_BAR_HEIGHT: f32 = 4.0;
/// Blade deck geometry, in logical pixels: the deck margin, the pinned
/// Settings edge, the gap before it, and the padding inside the active glass
/// blade.
const DECK_MARGIN: f32 = 10.0;
const SETTINGS_W: f32 = 42.0;
const DECK_GAP: f32 = 10.0;
/// A real fan of blades behind the active blade. The near neighbor plate is
/// `FAN_NEAR_W` wide with `FAN_TUCK_NEAR` px hidden behind the active glass
/// blade; the far neighbor is narrower, tucks `FAN_TUCK_FAR` px behind the
/// near blade, and leans out twice as much. Far blades are narrower and
/// dimmer, so the stack reads as depth; the whole fan slides as one piece.
const FAN_NEAR_W: f32 = 46.0;
const FAN_FAR_W: f32 = 30.0;
const FAN_TUCK_NEAR: f32 = 18.0;
const FAN_TUCK_FAR: f32 = 8.0;
/// Lean of the near blades at the top edge, in pixels; far blades lean twice
/// as much. Left blades lean left and right blades lean right.
const FAN_LEAN: f32 = 8.0;
/// Deck space kept free on each side for the whole fan, including the lean:
/// near visible (FAN_NEAR_W - FAN_TUCK_NEAR) + far visible
/// (FAN_FAR_W - FAN_TUCK_FAR) + twice the far lean + a small slack.
const FAN_ZONE: f32 =
    (FAN_NEAR_W - FAN_TUCK_NEAR) + (FAN_FAR_W - FAN_TUCK_FAR) + 2.0 * FAN_LEAN + 6.0;
/// Sideways travel of the fan during a blade slide, in pixels.
const FAN_SLIDE_SHIFT: f32 = 42.0;
/// Small gap kept free below the deck, above the bottom hint strip.
const DECK_BOTTOM_GAP: f32 = 10.0;
const BLADE_PAD_LEFT: f32 = 28.0;
const BLADE_PAD_TOP: f32 = 10.0;
const BLADE_PAD_BOTTOM: f32 = 10.0;

/// Draw the library screen into `ui`. In kiosk mode the sidebar and its
/// Settings row are hidden.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    kiosk: bool,
) {
    let visible = visible_games(entries, state);

    // Background of the focused game, painted before any widget: custom
    // background, then scraped artwork, then header, then theme background.
    let now = ui.input(|i| i.time);
    let motion_cfg = &theme.motion;
    state.focus_slot = None;
    let focused_before = state.focused_id;
    let focused = resolve_focused(entries, &visible, state);

    // Blade deck state for this frame: which blade is active and how far the
    // slide and streak have run. Computed before the background so the art
    // can drift with a small parallax.
    let blades = if kiosk {
        Vec::new()
    } else {
        blade_entries(entries, state)
    };
    let active_index = if kiosk || blades.is_empty() {
        0
    } else {
        active_blade_index(&blades, state)
    };
    let mut moving = false;
    let mut dir = 0.0f32;
    let mut slide_p = 1.0f32;
    let mut streak_p = 1.0f32;
    if !kiosk && !blades.is_empty() {
        let current = &blades[active_index];
        let slide = &mut state.blade_slide;
        if !motion_cfg.enabled {
            slide.moving = false;
        }
        if slide.last_key != Some(current.id) {
            if slide.last_key.is_some() {
                crate::sound::play(crate::sound::Sound::Whoosh);
            }
            let animate = motion_cfg.enabled
                && slide.last_key.is_some()
                && slide.last_index.is_some()
                && blades.len() > 1
                && (motion_cfg.slide_ms > 0.0 || motion_cfg.streak_ms > 0.0);
            if animate {
                slide.moving = true;
                slide.dir = blade_direction(
                    slide.last_index.unwrap_or(active_index),
                    active_index,
                    blades.len(),
                );
                slide.from_index = slide.last_index;
                slide.prev_label = slide.last_label.clone();
                slide.prev_count = slide.last_count;
                slide.slide_start = now;
                slide.streak_start = now;
                state.stagger = motion::Stagger {
                    active: motion_cfg.enabled && motion_cfg.slide_ms > 0.0,
                    start: now,
                    slide_ms: motion_cfg.slide_ms,
                    count: motion::STAGGER_SLOTS,
                };
            } else {
                slide.moving = false;
                state.stagger.active = false;
            }
            slide.last_key = Some(current.id);
            slide.last_index = Some(active_index);
        }
        slide.last_label = current.label.clone();
        slide.last_count = current.count;
        if slide.moving {
            slide_p = motion::progress(now - slide.slide_start, motion_cfg.slide_ms);
            streak_p = motion::progress(now - slide.streak_start, motion_cfg.streak_ms);
            let streak_done = motion_cfg.streak_ms <= 0.0 || streak_p >= 1.0;
            if slide_p >= 1.0 && streak_done {
                slide.moving = false;
            } else {
                moving = true;
                dir = slide.dir;
            }
        }
    }
    let eased = motion::blade_curve(slide_p);
    let p_rem = if moving { 1.0 - eased } else { 0.0 };
    if !motion_cfg.enabled {
        state.stagger.active = false;
    }
    if !moving {
        state.stagger.active = false;
    }

    // The cover is staged in the hero band when the focused game has a cover
    // texture loaded (the grid requests the same art from the same cache).
    let cover_staged = focused
        .and_then(|index| cover_path(&entries[index]))
        .map(|path| images.texture(&path).is_some())
        .unwrap_or(false);
    let bg_path = focused.and_then(|index| background_path_cached(&entries[index], theme, images));
    draw_hero_background(
        ui,
        theme,
        images,
        state,
        bg_path.as_deref(),
        dir * p_rem,
        cover_staged,
    );
    widgets::paint_sparkles(
        ui,
        theme,
        focused.map(|index| entries[index].game.id as u64).unwrap_or(0),
        now as f32,
    );
    // Soft blade motif in the active blade tint, behind the widgets. It fades
    // in with the blade slide and drifts slowly while motion is on.
    let motif_key = if state.collection_id.is_some() {
        "all"
    } else {
        state.view.as_str()
    };
    widgets::paint_blade_motif(
        ui,
        theme,
        theme.blade_motif(motif_key),
        active_blade_tint(theme, state),
        motif_key,
        now as f32,
        if moving { eased } else { 1.0 },
    );

    // Selection changed: move focus to the first game of the view, or to the
    // active view button when the focus was outside the content area.
    let selection = (state.view, state.collection_id);
    if selection != state.last_drawn_selection {
        state.last_drawn_selection = selection;
        if state.focus_in_content {
            let keep = state
                .focused_id
                .filter(|id| visible.iter().any(|&i| entries[i].game.id == *id));
            let target = keep.or_else(|| visible.first().map(|&i| entries[i].game.id));
            match target {
                Some(id) => state.pending_game_focus = Some(id),
                // The new view has no games: Loose view focuses its review
                // button; fixed views focus the active view button.
                None if state.collection_id.is_none() && state.view == LibraryView::Loose => {
                    state.pending_review_focus = true;
                }
                None if state.collection_id.is_none() => {
                    state.pending_nav_focus = Some(state.view);
                }
                None => {}
            }
        } else if state.collection_id.is_none() {
            state.pending_nav_focus = Some(state.view);
        }
    }

    // Top bar: search, sort/filter button (or smart collection summary and
    // Edit rules), layout button.
    let smart_collection = state.smart_collection().cloned();
    EguiPad::group(ui, "top_bar", |ui| {
        ui.horizontal(|ui| {
            // The brand emblem now sits in the top status strip.
            egui::Frame::new()
                .fill(theme.colors.app_background)
                .stroke(widgets::subtle_stroke(theme))
                .corner_radius(theme.corner_radius())
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.search)
                            .id(osk::field_id(TextTarget::Search))
                            .frame(egui::Frame::NONE)
                            .hint_text("Search title, publisher, genre, developer, tag")
                            .desired_width(260.0),
                    );
                });
            osk::keyboard_hint(ui, theme);
            ui.add_space(8.0);
            if let Some(collection) = &smart_collection {
                let summary = match &collection.rules {
                    Some(rules) if rules.is_active() => format!("Auto · {}", rules.summary()),
                    _ => "No rules. Edit rules to choose games.".to_string(),
                };
                ui.label(
                    RichText::new(summary)
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
                ui.add_space(8.0);
                let edit = widgets::button(ui, theme, "Edit rules");
                if widgets::is_accepted(ui, &edit) {
                    effects.push(LibraryEffect::EditSmartCollection(collection.id));
                }
            } else {
                let sort_text = if state.filter.is_active() {
                    format!(
                        "Sort: {}  ·  Filters: {}",
                        sort_label(state.sort),
                        state.filter.summary()
                    )
                } else {
                    format!("Sort & Filter: {}", sort_label(state.sort))
                };
                let response = widgets::button(ui, theme, &sort_text);
                if widgets::is_accepted(ui, &response) {
                    effects.push(LibraryEffect::OpenSortFilter);
                }
            }
            if jump_available(state.sort, visible.len()) {
                ui.add_space(8.0);
                let jump = widgets::button(ui, theme, "Jump to letter...");
                if widgets::is_accepted(ui, &jump) {
                    state.jump_open = true;
                    state.jump_pending_focus = true;
                }
            }
            ui.add_space(8.0);
            let layout_text = format!("Layout: {}", state.layout_label());
            let response = widgets::button(ui, theme, &layout_text);
            if widgets::is_accepted(ui, &response) {
                state.cycle_layout(effects);
            }
            if !state.select_mode
                && state.layout_label() != "Carousel"
                && !visible.is_empty()
            {
                ui.add_space(8.0);
                let select = widgets::button(ui, theme, "Select multiple");
                if widgets::is_accepted(ui, &select) {
                    if let Some(index) = resolve_focused(entries, &visible, state) {
                        let id = entries[index].game.id;
                        state.enter_select(id);
                        state.pending_game_focus = Some(id);
                    }
                }
            }
            ui.add_space(8.0);
            let surprise = widgets::button(ui, theme, "Surprise me");
            if widgets::is_accepted(ui, &surprise) && !visible.is_empty() {
                let seed = (ui.input(|i| i.time) * 10_000.0) as usize;
                let mut pick = seed % visible.len();
                if visible.len() > 1 {
                    if let Some(current) = resolve_focused(entries, &visible, state) {
                        if visible.get(pick) == Some(&current) {
                            pick = (pick + 1) % visible.len();
                        }
                    }
                }
                effects.push(LibraryEffect::OpenDetails(entries[visible[pick]].game.id));
            }
        });
    });
    ui.add_space(8.0);

    // Blade deck: the active glass blade holds the content, and the edges
    // of the other blades peek from the left and right. In kiosk mode only
    // the content is shown.
    let (deck_area, _) = {
        let area = ui.available_rect_before_wrap();
        ui.allocate_exact_size(area.size(), egui::Sense::hover())
    };
    let deck = if kiosk {
        egui::Rect::from_min_max(
            egui::pos2(deck_area.left() + 4.0, deck_area.top()),
            egui::pos2(deck_area.right() - 4.0, deck_area.bottom() - DECK_BOTTOM_GAP + 8.0),
        )
    } else {
        egui::Rect::from_min_max(
            egui::pos2(deck_area.left() + DECK_MARGIN, deck_area.top()),
            egui::pos2(deck_area.right() - DECK_MARGIN, deck_area.bottom() - DECK_BOTTOM_GAP),
        )
    };
    let mut deck_panel = deck;
    let mut deck_content = deck;
    let mut deck_clip = deck;
    if !kiosk && !blades.is_empty() {
        let sl = theme.layout.blade_slant.clamp(0.0, 40.0);
        let blades_right = deck.right() - SETTINGS_W - DECK_GAP;
        let active_final = egui::Rect::from_min_max(
            egui::pos2(deck.left() + FAN_ZONE, deck.top()),
            egui::pos2(blades_right - FAN_ZONE, deck.bottom()),
        );
        let inner_final = egui::Rect::from_min_max(
            egui::pos2(
                active_final.left() + BLADE_PAD_LEFT,
                active_final.top() + BLADE_PAD_TOP,
            ),
            egui::pos2(
                active_final.right() - sl - 22.0,
                active_final.bottom() - BLADE_PAD_BOTTOM,
            ),
        );
        let layout_index = if moving {
            state.blade_slide.from_index.unwrap_or(active_index)
        } else {
            active_index
        };
        let slots = sliver_slots(deck, active_final, blades.len(), layout_index);
        let sliver_clip = egui::Rect::from_min_max(
            egui::pos2(deck.left() - 4.0, deck.top() - 4.0),
            egui::pos2(blades_right + 2.0, deck.bottom() + 4.0),
        )
        .intersect(ui.clip_rect());
        let settings_cell = egui::Rect::from_min_max(
            egui::pos2(deck.right() - SETTINGS_W, deck.top() + 4.0),
            egui::pos2(deck.right(), deck.bottom() - 4.0),
        );
        let mut clicked: Option<BladeTarget> = None;
        let mut settings_accepted = false;
        let mut slivers_focused = vec![false; slots.len()];
        let mut slivers_hovered = vec![false; slots.len()];
        let mut settings_focused = false;
        let mut settings_hovered = false;
        EguiPad::group(ui, "sidebar", |ui| {
            let settings_id = egui::Id::unique("ezf_view_settings");
            let resp = ui.interact(settings_cell, settings_id, egui::Sense::click());
            settings_focused = widgets::has_focus(ui, &resp);
            settings_hovered = resp.hovered();
            settings_accepted = widgets::is_accepted(ui, &resp);
            for (i, slot) in slots.iter().enumerate() {
                if moving && slot.index == active_index {
                    continue;
                }
                let rect = sliver_rect(slot, moving, dir, eased);
                let hit = sliver_hit_rect(slot, rect, active_final);
                let resp = ui.interact(hit, blades[slot.index].id, egui::Sense::click());
                slivers_focused[i] = widgets::has_focus(ui, &resp);
                slivers_hovered[i] = resp.hovered();
                if widgets::is_accepted(ui, &resp) {
                    clicked = Some(blades[slot.index].target);
                }
            }
        });
        if let Some(target) = clicked {
            match target {
                BladeTarget::View(view) => {
                    state.exit_select();
                    state.select_collection(None);
                    state.view = view;
                }
                BladeTarget::Collection(id) => {
                    state.exit_select();
                    state.select_collection(Some(id));
                }
            }
            ui.ctx().request_repaint();
        }
        if settings_accepted {
            state.exit_select();
            effects.push(LibraryEffect::OpenSettings);
        }
        // Paint order: far fan blades, near fan blades, the outgoing blade
        // (while sliding), the active glass blade with its cast shadow, then
        // the pinned Settings edge. Neighbors that tuck under a blade in
        // front are covered by it.
        let painter = ui.painter().with_clip_rect(deck.intersect(ui.clip_rect()));
        let sliver_painter = ui.painter().with_clip_rect(sliver_clip);
        let slide_tilt = if moving && motion_cfg.enabled {
            -dir * FAN_LEAN * p_rem
        } else {
            0.0
        };
        let label_size = (theme.fonts.small_size - 1.0).max(9.0);
        let active_tint = blade_tint(theme, blades[active_index].target);
        for pass_near in [false, true] {
            for (i, slot) in slots.iter().enumerate() {
                if slot.near != pass_near {
                    continue;
                }
                if moving && slot.index == active_index {
                    continue;
                }
                let rect = sliver_rect(slot, moving, dir, eased);
                let blade = &blades[slot.index];
                let tint = blade_tint(theme, blade.target);
                widgets::paint_blade_sliver_tinted(
                    &sliver_painter,
                    rect,
                    sl,
                    theme,
                    slot.near,
                    slot.on_left,
                    slot.tilt + slide_tilt,
                    slivers_focused[i] || slivers_hovered[i],
                    tint,
                );
                let color = widgets::mix(
                    widgets::mix(theme.colors.muted_text, tint, 0.4),
                    theme.colors.text,
                    if slot.near { 0.45 } else { 0.15 },
                );
                // The title sits on the part of the blade that shows beside
                // its neighbor, and moves with the fan during a slide.
                let shift = if moving {
                    -dir * FAN_SLIDE_SHIFT * eased
                } else {
                    0.0
                };
                let cx = fan_label_center(slot, active_final, sl) + shift;
                let label_rect = egui::Rect::from_min_max(
                    egui::pos2(cx - 1.0, rect.top() + 10.0),
                    egui::pos2(cx + 1.0, rect.bottom() - 10.0),
                );
                widgets::paint_vertical_label(
                    &sliver_painter,
                    theme,
                    label_rect,
                    &blade.label,
                    label_size,
                    color,
                );
            }
        }
        if moving {
            let ghost_center = egui::pos2(
                active_final.center().x - dir * active_final.width() * 0.42 * eased,
                active_final.center().y,
            );
            let ghost = egui::Rect::from_center_size(
                ghost_center,
                egui::vec2(
                    active_final.width() * (1.0 - 0.08 * eased),
                    active_final.height(),
                ),
            );
            widgets::paint_glass_blade_tinted(
                &painter,
                ghost,
                sl,
                theme,
                -dir * 26.0 * eased,
                1.0 - 0.8 * eased,
                active_tint,
            );
        }
        let panel = if moving {
            let w = active_final.width() * (0.90 + 0.10 * eased);
            let cx = active_final.center().x + dir * active_final.width() * 0.34 * p_rem;
            egui::Rect::from_center_size(
                egui::pos2(cx, active_final.center().y),
                egui::vec2(w, active_final.height()),
            )
        } else {
            active_final
        };
        let panel_tilt = if moving && motion_cfg.enabled {
            dir * 24.0 * p_rem
        } else {
            0.0
        };
        // Soft cast shadow from the active blade onto the fan behind it.
        let shadow = egui::Color32::from_black_alpha(120);
        let clear = egui::Color32::from_black_alpha(0);
        widgets::horizontal_fade(
            &painter,
            egui::Rect::from_min_max(
                egui::pos2(panel.left() - 12.0, panel.top()),
                egui::pos2(panel.left(), panel.bottom()),
            ),
            clear,
            shadow,
        );
        widgets::horizontal_fade(
            &painter,
            egui::Rect::from_min_max(
                egui::pos2(panel.right(), panel.top()),
                egui::pos2(panel.right() + 12.0, panel.bottom()),
            ),
            shadow,
            clear,
        );
        widgets::paint_glass_blade_tinted(&painter, panel, sl, theme, panel_tilt, 1.0, active_tint);
        widgets::paint_blade_sliver(
            &painter,
            settings_cell,
            sl,
            theme,
            true,
            false,
            0.0,
            settings_focused || settings_hovered,
        );
        widgets::paint_vertical_label(
            &painter,
            theme,
            sliver_label_rect(settings_cell, sl),
            "Settings",
            label_size,
            widgets::mix(
                theme.colors.muted_text,
                theme.colors.text,
                if settings_focused { 0.7 } else { 0.35 },
            ),
        );
        deck_panel = panel;
        deck_content = inner_final.translate(egui::vec2(
            if moving {
                dir * active_final.width() * 0.45 * p_rem
            } else {
                0.0
            },
            0.0,
        ));
        deck_clip = panel.shrink2(egui::vec2(4.0, 2.0)).intersect(deck);
    }
    let mut content_reveal = 1.0f32;
    let mut draw_content = |ui: &mut egui::Ui| {
            ui.vertical(|ui| {
                let mut slot = 0usize;
                // Loose view: the review screen has its own button here, at
                // the top of the content area, so the gamepad can reach it
                // even when no loose games exist yet.
                if state.collection_id.is_none() && state.view == LibraryView::Loose {
                    let response = widgets::button(ui, theme, "Review loose installs");
                    if state.pending_review_focus {
                        response.request_focus();
                        state.pending_review_focus = false;
                    }
                    if widgets::is_accepted(ui, &response) {
                        effects.push(LibraryEffect::OpenReview);
                    }
                    ui.add_space(6.0);
                }
                let view_label = state.current_view_label();
                let header_id = if let Some(id) = state.collection_id {
                    collection_widget_id(id)
                } else {
                    view_widget_id(state.view)
                };
                let want_header_focus = state.collection_id.is_none()
                    && state.pending_nav_focus == Some(state.view);
                if want_header_focus {
                    state.pending_nav_focus = None;
                }
                let p = state.stagger.progress(now, slot);
                staggered(ui, p, |ui| {
                    draw_view_line(
                        ui,
                        theme,
                        &view_label,
                        visible.len(),
                        header_id,
                        want_header_focus,
                        effects,
                    );
                });
                slot += 1;
                if state.select_mode || state.filter.is_active() {
                    let p = state.stagger.progress(now, slot);
                    staggered(ui, p, |ui| {
                        if state.select_mode {
                            draw_bulk_bar(ui, theme, state, effects);
                        } else if state.filter.is_active() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Filters:")
                                        .color(theme.colors.muted_text)
                                        .size(theme.fonts.small_size),
                                );
                                for (chip, label) in state.filter.chips() {
                                    let response =
                                        widgets::button(ui, theme, &format!("{label} ✕"));
                                    if widgets::is_accepted(ui, &response) {
                                        state.filter.remove_chip(chip);
                                    }
                                    ui.add_space(4.0);
                                }
                                let clear = widgets::button(ui, theme, "Clear all filters");
                                if widgets::is_accepted(ui, &clear) {
                                    state.filter.clear();
                                }
                            });
                        }
                    });
                    slot += 1;
                }
                if state.group_series
                    && matches!(state.browsing_mode(), BrowsingMode::Scroll)
                    && !any_series(entries, &visible)
                    && !visible.is_empty()
                {
                    ui.label(
                        RichText::new("Series names come from IGDB. Use Refresh all in Settings to fill them.")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                }
                ui.add_space(4.0);
                let mut any_focused = false;
                let show_shelves = state.collection_id.is_none()
                    && state.view == LibraryView::All
                    && state.search.trim().is_empty()
                    && !state.filter.is_active()
                    && !state.select_mode
                    && matches!(state.browsing_mode(), BrowsingMode::Scroll);
                if show_shelves {
                    let rows = draw_shelves(
                        ui,
                        theme,
                        entries,
                        state,
                        images,
                        effects,
                        &mut any_focused,
                        now,
                        slot,
                    );
                    slot += rows;
                }
                let p_main = state.stagger.progress(now, slot);
                content_reveal = p_main;
                slot += 1;
                let main_slot = slot;
                staggered(ui, p_main, |ui| {
                if !visible.is_empty() {
                    let scroll_height =
                        (ui.available_height() - HERO_HEIGHT - HINT_BAR_HEIGHT).max(120.0);
                    let groups = if state.group_series
                        && matches!(state.browsing_mode(), BrowsingMode::Scroll)
                    {
                        Some(group_by_series(entries, &visible))
                    } else {
                        None
                    };
                    match (state.browsing_mode(), state.layout()) {
                        (BrowsingMode::Carousel, _) => draw_carousel(
                            ui,
                            theme,
                            entries,
                            &visible,
                            state,
                            images,
                            effects,
                            scroll_height,
                            &mut any_focused,
                        ),
                        (BrowsingMode::Scroll, Layout::List) => draw_list(
                            ui,
                            theme,
                            entries,
                            &visible,
                            groups.as_deref(),
                            state,
                            images,
                            effects,
                            scroll_height,
                            &mut any_focused,
                        ),
                        (BrowsingMode::Scroll, Layout::Tiles) => draw_tiles(
                            ui,
                            theme,
                            entries,
                            &visible,
                            groups.as_deref(),
                            state,
                            images,
                            effects,
                            scroll_height,
                            &mut any_focused,
                        ),
                    }
                } else {
                    let message = if !state.search.trim().is_empty() || state.filter.is_active() {
                        "No games match. Change the search or filters."
                    } else if let Some(collection) = &smart_collection {
                        match &collection.rules {
                            Some(rules) if rules.is_active() => {
                                "No games match these rules. Edit rules to choose games."
                            }
                            _ => "No rules. Edit rules to choose games.",
                        }
                    } else if state.collection_id.is_some() {
                        "No games in this collection yet. Open a game and use Add to collection."
                    } else {
                        match state.view {
                            LibraryView::Favorites => "No favorites yet. Open a game and press Favorite.",
                            LibraryView::Recent => "No recent games yet. Launch a game and it will show here.",
                            LibraryView::Playing => "No games marked Playing yet. Set a status on a game's details screen.",
                            LibraryView::Backlog => "No games in your Backlog yet. Set Backlog on a game's details screen.",
                            LibraryView::Hidden => "No hidden games.",
                            LibraryView::Loose => "No loose games yet. Accept a loose install in the review list.",
                            _ => "No games here yet. Scan again to find games.",
                        }
                    };
                    ui.label(RichText::new(message).color(theme.colors.muted_text));
                }
                });
                state.focus_in_content = any_focused;

                // Hero band for the focused game, below the games so it
                // never covers them, the sidebar, or the hint bar.
                let focused = resolve_focused(entries, &visible, state);
                if let Some(index) = focused {
                    draw_hero_band(
                        ui,
                        theme,
                        &entries[index],
                        images,
                        state,
                        effects,
                        now,
                        main_slot,
                    );
                }
            });
            // One lit focus plate glides between focused game widgets. Tiles
            // stay their normal size; the plate is the single moving cursor.
            match state.focus_slot {
                Some((id, rect, clip)) => {
                    let animate = motion_cfg.enabled && motion_cfg.focus_ms > 0.0;
                    state.focus_glide.retarget(
                        now,
                        id.value(),
                        rect,
                        animate,
                        motion_cfg.focus_ms,
                    );
                    if let Some((plate_rect, _)) = state.focus_glide.sample(now) {
                        let grow = widgets::focus_grow(theme, plate_rect.height());
                        let plate = plate_rect.expand(grow);
                        let visible = clip.intersect(ui.clip_rect());
                        if visible.width() > 2.0 && visible.height() > 2.0 {
                            widgets::paint_focus_plate(
                                &ui.painter().with_clip_rect(visible),
                                plate,
                                theme,
                                content_reveal,
                            );
                        }
                        if state.focus_glide.is_active() {
                            ui.ctx().request_repaint();
                        }
                    }
                }
                None => state.focus_glide.clear(),
            }
    };
    if !kiosk && !blades.is_empty() {
        EguiPad::group_with_back(ui, "content", "sidebar", |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(deck_content), |ui| {
                ui.set_clip_rect(deck_clip.intersect(ui.clip_rect()));
                draw_content(ui);
            });
        });
    } else {
        EguiPad::group(ui, "content", |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(deck_content), |ui| {
                ui.set_clip_rect(deck_clip.intersect(ui.clip_rect()));
                draw_content(ui);
            });
        });
    }
    if !kiosk && !blades.is_empty() {
        // Streak over the active blade once the content is in place.
        if moving && motion_cfg.enabled && motion_cfg.streak_ms > 0.0 && streak_p < 1.0 {
            let painter = ui.painter().with_clip_rect(deck.intersect(ui.clip_rect()));
            let sl = theme.layout.blade_slant.clamp(0.0, 40.0);
            widgets::paint_sheen_band(
                &painter,
                deck_panel,
                sl,
                theme,
                motion::blade_curve(streak_p),
                125,
                0.22,
            );
        }
        if moving {
            ui.ctx().request_repaint();
        }
    }

    draw_quick_menu(ui, theme, entries, state, images, effects);
    draw_jump_modal(ui, theme, entries, state);
    draw_bulk_picker(ui, theme, state, effects);

    // One more frame so the new background shows right after a focus move.
    if state.focused_id != focused_before {
        ui.ctx().request_repaint();
    }
}

/// Draw the focused game's background art as the hero art. When focus moves
/// to another game, the old art stays on screen and the new art fades in
/// over it (`motion.hero_fade_ms`). Both use the same slow drift.
fn draw_hero_background(
    ui: &egui::Ui,
    theme: &Theme,
    images: &mut ImageLoader,
    state: &mut LibraryState,
    path: Option<&str>,
    parallax: f32,
    cover_staged: bool,
) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let motion_cfg = &theme.motion;
    let fade_wanted = motion_cfg.enabled && motion_cfg.hero_fade_ms > 0.0;
    let new_path = path.map(str::to_string);
    if state.hero_fade.shown != new_path {
        let was = state.hero_fade.shown.take();
        state.hero_fade.previous = if fade_wanted && was.is_some() && new_path.is_some() {
            was
        } else {
            None
        };
        state.hero_fade.shown = new_path;
        state.hero_fade.start = now;
        state.hero_fade.started = false;
    }
    let play = theme.media.background_loop;
    let cur_tex = state
        .hero_fade
        .shown
        .as_deref()
        .and_then(|p| images.frame(&ctx, p, play));
    let prev_tex = state
        .hero_fade
        .previous
        .as_deref()
        .and_then(|p| images.frame(&ctx, p, play));
    if prev_tex.is_none() && cur_tex.is_none() {
        state.hero_fade.previous = None;
        return;
    }
    if cur_tex.is_some() && state.hero_fade.previous.is_some() && !state.hero_fade.started {
        state.hero_fade.start = now;
        state.hero_fade.started = true;
    }
    let fading = cur_tex.is_some() && prev_tex.is_some() && state.hero_fade.previous.is_some();
    let fade = if fading {
        motion::progress(now - state.hero_fade.start, motion_cfg.hero_fade_ms)
    } else {
        1.0
    };
    widgets::paint_hero_background(
        ui,
        theme,
        prev_tex.as_ref(),
        cur_tex.as_ref(),
        fade,
        now as f32,
        parallax,
        cover_staged,
    );
    if fading {
        if fade >= 1.0 {
            state.hero_fade.previous = None;
        } else {
            ctx.request_repaint();
        }
    } else if cur_tex.is_some() {
        state.hero_fade.previous = None;
    }
}

/// What one blade in the deck opens: a fixed view or a user collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BladeTarget {
    View(LibraryView),
    Collection(i64),
}

/// One blade in the deck: its target, widget id, label, and game count.
#[derive(Debug, Clone)]
struct BladeEntry {
    target: BladeTarget,
    id: egui::Id,
    label: String,
    count: Option<usize>,
}

/// Accent tint for a blade: the per-view tint from the theme, or the global
/// accent for user collections and views with no tint.
fn blade_tint(theme: &Theme, target: BladeTarget) -> egui::Color32 {
    match target {
        BladeTarget::View(view) => theme.blade_tint(view.as_str()),
        BladeTarget::Collection(_) => theme.colors.accent,
    }
}

/// Accent tint for the open blade (view or collection).
fn active_blade_tint(theme: &Theme, state: &LibraryState) -> egui::Color32 {
    match state.collection_id {
        Some(_) => theme.colors.accent,
        None => theme.blade_tint(state.view.as_str()),
    }
}

/// Ordered blades: the fixed views first, then the user collections.
fn blade_entries(entries: &[GameEntry], state: &LibraryState) -> Vec<BladeEntry> {
    let mut blades = Vec::new();
    for view in LibraryView::ALL {
        let count = entries.iter().filter(|e| in_view(e, view)).count();
        blades.push(BladeEntry {
            target: BladeTarget::View(view),
            id: view_widget_id(view),
            label: view_label(view).to_string(),
            count: Some(count),
        });
    }
    for collection in &state.collections {
        let is_smart = collection.rules.is_some();
        let count = match &collection.rules {
            Some(rules) => smart_collection_count(entries, rules, &state.tags, &state.game_tags),
            None => collection.game_count.max(0) as usize,
        };
        let label = if is_smart {
            format!("{} · auto", collection.name)
        } else {
            collection.name.clone()
        };
        blades.push(BladeEntry {
            target: BladeTarget::Collection(collection.id),
            id: collection_widget_id(collection.id),
            label,
            count: Some(count),
        });
    }
    blades
}

/// Index of the blade for the current view or collection.
fn active_blade_index(blades: &[BladeEntry], state: &LibraryState) -> usize {
    let found = if let Some(id) = state.collection_id {
        blades
            .iter()
            .position(|b| b.target == BladeTarget::Collection(id))
    } else {
        blades
            .iter()
            .position(|b| b.target == BladeTarget::View(state.view))
    };
    found.unwrap_or(0)
}

/// Direction of a blade change: +1 when the stack moves to the next blade
/// (content flows left, new blade enters from the right), -1 for previous.
fn blade_direction(from: usize, to: usize, len: usize) -> f32 {
    if len <= 1 {
        return 1.0;
    }
    if to == (from + 1) % len {
        return 1.0;
    }
    let prev = (from + len - 1) % len;
    if to == prev {
        return -1.0;
    }
    if to > from {
        1.0
    } else {
        -1.0
    }
}

/// One blade in the fan behind the active blade: which blade shows there,
/// its plate rect (partly tucked behind the blade in front of it), which
/// side it sits on, whether it is near, and its rest lean.
#[derive(Debug, Clone, Copy)]
struct SliverSlot {
    index: usize,
    rect: egui::Rect,
    on_left: bool,
    near: bool,
    tilt: f32,
}

/// Fan slots for `active` in circular order: two on the left (near, far)
/// and two on the right (near, far). Near plates tuck behind the active
/// blade and far plates tuck behind the near ones.
fn sliver_slots(deck: egui::Rect, active_rect: egui::Rect, len: usize, active: usize) -> Vec<SliverSlot> {
    let mut slots = Vec::new();
    if len <= 1 {
        return slots;
    }
    let top = deck.top() + 4.0;
    let bottom = deck.bottom() - 4.0;
    let near_visible = FAN_NEAR_W - FAN_TUCK_NEAR;
    let mut used = vec![active];
    let specs: [(isize, bool, bool); 4] = [
        (-1, true, true),
        (-2, true, false),
        (1, false, true),
        (2, false, false),
    ];
    for (offset, on_left, near) in specs {
        if len <= 2 && !near {
            continue;
        }
        let index = (((active as isize + offset) % len as isize + len as isize) as usize) % len;
        // With two blades both near edges show the same neighbor, one on
        // each side. Other repeats (small rings) keep only the first slot.
        if !(len == 2 && near) && used.contains(&index) {
            continue;
        }
        used.push(index);
        let rect = if on_left {
            let right = if near {
                active_rect.left() + FAN_TUCK_NEAR
            } else {
                active_rect.left() - near_visible + FAN_TUCK_FAR
            };
            let width = if near { FAN_NEAR_W } else { FAN_FAR_W };
            egui::Rect::from_min_max(egui::pos2(right - width, top), egui::pos2(right, bottom))
        } else {
            let left = if near {
                active_rect.right() - FAN_TUCK_NEAR
            } else {
                active_rect.right() + near_visible - FAN_TUCK_FAR
            };
            let width = if near { FAN_NEAR_W } else { FAN_FAR_W };
            egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + width, bottom))
        };
        let tilt = if near { FAN_LEAN } else { 2.0 * FAN_LEAN };
        slots.push(SliverSlot {
            index,
            rect,
            on_left,
            near,
            tilt: if on_left { -tilt } else { tilt },
        });
    }
    slots
}

/// Drawn rect of one fan blade. While the deck slides, the whole fan moves
/// sideways as one piece.
fn sliver_rect(slot: &SliverSlot, moving: bool, dir: f32, eased: f32) -> egui::Rect {
    if moving {
        slot.rect
            .translate(egui::vec2(-dir * FAN_SLIDE_SHIFT * eased, 0.0))
    } else {
        slot.rect
    }
}

/// Center x for the vertical title on a fan blade: the middle of the strip
/// that shows beside the blade in front of it, adjusted for the blade's lean
/// and the slant of its right edge at half height.
fn fan_label_center(slot: &SliverSlot, active_rect: egui::Rect, slant: f32) -> f32 {
    let sl = slant.min(slot.rect.width() * 0.55);
    let near_visible = FAN_NEAR_W - FAN_TUCK_NEAR;
    if slot.on_left {
        if slot.near {
            ((slot.rect.left() + active_rect.left()) * 0.5) + slot.tilt * 0.25
        } else {
            let near_left = active_rect.left() - near_visible;
            ((slot.rect.left() + near_left) * 0.5) + (slot.tilt - FAN_LEAN) * 0.25
        }
    } else if slot.near {
        ((active_rect.right() + slot.rect.right()) * 0.5) - sl * 0.5 + slot.tilt * 0.25
    } else {
        let near_right = active_rect.right() + near_visible;
        ((near_right + slot.rect.right()) * 0.5) - sl * 0.5 + (slot.tilt + FAN_LEAN) * 0.25
    }
}

/// Part of a fan plate that shows beside the blade in front of it; used for
/// clicks so the tucked part does not take input from the blade in front.
fn sliver_hit_rect(slot: &SliverSlot, rect: egui::Rect, active_rect: egui::Rect) -> egui::Rect {
    let near_visible = FAN_NEAR_W - FAN_TUCK_NEAR;
    if slot.on_left {
        // A far blade stops at the outer edge of the near blade in front.
        let visible_right = if slot.near {
            active_rect.left() + 2.0
        } else {
            active_rect.left() - near_visible
        };
        egui::Rect::from_min_max(
            rect.min,
            egui::pos2(rect.right().min(visible_right), rect.bottom()),
        )
    } else {
        // A far blade stops at the outer edge of the near blade in front.
        let visible_left = if slot.near {
            active_rect.right() - 2.0
        } else {
            active_rect.right() + near_visible
        };
        egui::Rect::from_min_max(
            egui::pos2(rect.left().max(visible_left), rect.top()),
            rect.max,
        )
    }
}

/// Inner rect for the vertical title on a blade edge, kept off the slanted
/// right edge.
fn sliver_label_rect(rect: egui::Rect, slant: f32) -> egui::Rect {
    let sl = slant.min(rect.width() * 0.55);
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + 3.0, rect.top() + 10.0),
        egui::pos2(
            (rect.right() - sl * 0.45 - 2.0).max(rect.left() + 8.0),
            rect.bottom() - 10.0,
        ),
    )
}

/// Smart shelf rows above the All-view grid. Focus moves between the shelf
/// items, the shelf rows, and the grid with the normal arrow / D-pad moves.
fn draw_shelves(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    any_focused: &mut bool,
    now: f64,
    base_slot: usize,
) -> usize {
    let rows: Vec<(&'static str, Vec<usize>)> = ordered_shelves(&state.shelves)
        .into_iter()
        .filter_map(|id| {
            let games = shelf_games(entries, id);
            if games.is_empty() {
                None
            } else {
                Some((id, games))
            }
        })
        .collect();
    let row_count = rows.len();
    if rows.is_empty() {
        return 0;
    }
    let max_height = (ui.available_height() * 0.40).clamp(120.0, 420.0);
    egui::ScrollArea::vertical()
        .id_salt("library_shelves")
        .max_height(max_height)
        .show(ui, |ui| {
            for (i, (shelf_id, games)) in rows.into_iter().enumerate() {
                let p = state.stagger.progress(now, base_slot + i);
                staggered(ui, p, |ui| {
                    draw_shelf_title(ui, theme, shelf_label(shelf_id));
                    let mut row_focused = false;
                    let mut floor_items: Vec<(egui::Rect, egui::TextureHandle)> = Vec::new();
                    egui::ScrollArea::horizontal()
                        .id_salt(("library_shelf_row", shelf_id))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for &index in &games {
                                    let entry = &entries[index];
                                    let cover = shown_cover(images, entry, true);
                                    let play = theme.media.animate_cover
                                        && state.focused_id == Some(entry.game.id);
                                    let texture = cover
                                        .as_deref()
                                        .and_then(|p| images.frame(ui.ctx(), p, play));
                                    let id = egui::Id::unique(("ezf_shelf_game", shelf_id, entry.game.id));
                                    let response = widgets::shelf_tile(
                                        ui,
                                        theme,
                                        id,
                                        &entry.game.title,
                                        texture.as_ref(),
                                        entry.prefs.favorite,
                                    );
                                    if let Some(tex) = texture {
                                        floor_items.push((response.rect, tex.clone()));
                                    }
                                    if track_game_focus(ui, &response, entry.game.id, state) {
                                        *any_focused = true;
                                        row_focused = true;
                                    }
                                    handle_game_activation(ui, theme, &response, entry, state, effects);
                                    ui.add_space(8.0);
                                }
                            });
                            // Mirrored floor under the row: faint fading copies of
                            // the covers. The row that holds focus shows it strongest.
                            ui.add_space(1.0);
                            if !floor_items.is_empty() {
                                let top = ui.cursor().top();
                                let intensity = if row_focused { 1.0 } else { 0.28 };
                                widgets::paint_shelf_floor(
                                    ui.painter(),
                                    theme,
                                    top,
                                    SHELF_FLOOR_H,
                                    &floor_items,
                                    intensity,
                                );
                            }
                            ui.add_space(SHELF_FLOOR_H);
                        });
                    ui.add_space(4.0);
                });
            }
        });
    ui.add_space(4.0);
    row_count
}

fn resolve_focused(
    entries: &[GameEntry],
    visible: &[usize],
    state: &LibraryState,
) -> Option<usize> {
    if visible.is_empty() {
        return None;
    }
    state
        .focused_id
        .and_then(|id| visible.iter().copied().find(|&i| entries[i].game.id == id))
        .or_else(|| visible.first().copied())
}

/// Focus bookkeeping for one game widget. Returns true when the game has
/// focus now.
fn track_game_focus(
    ui: &egui::Ui,
    response: &egui::Response,
    game_id: i64,
    state: &mut LibraryState,
) -> bool {
    if state.pending_game_focus == Some(game_id) {
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
        state.pending_game_focus = None;
    }
    if widgets::has_focus(ui, response) {
        state.focused_id = Some(game_id);
        state.focus_slot = Some((response.id, response.rect, ui.clip_rect()));
        true
    } else {
        false
    }
}

fn accept_game(entry: &GameEntry, effects: &mut Vec<LibraryEffect>) {
    effects.push(LibraryEffect::OpenDetails(entry.game.id));
}

/// Click / short Accept opens details; holding Accept for about 500 ms opens
/// the quick menu and draws a small ring on the focused tile. In select mode
/// Accept marks or unmarks the game instead.
fn handle_game_activation(
    ui: &mut egui::Ui,
    theme: &Theme,
    response: &egui::Response,
    entry: &GameEntry,
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
) {
    let game_id = entry.game.id;
    let activate = |state: &mut LibraryState, effects: &mut Vec<LibraryEffect>| {
        crate::sound::play(crate::sound::Sound::Accept);
        if state.select_mode {
            state.toggle_selected(game_id);
        } else {
            accept_game(entry, effects);
        }
    };
    if response.clicked() {
        state.hold_game = None;
        state.hold_progress = 0.0;
        activate(state, effects);
        return;
    }
    let focused = widgets::has_focus(ui, response);
    let now = ui.input(|i| i.time);
    let key_down = ui.input(|i| i.key_down(egui::Key::Enter) || i.key_down(egui::Key::Space));
    let pad_held = crate::bridge::xinput_a_held();
    let held = focused && (key_down || pad_held);
    let synthetic_press = focused
        && !held
        && ui.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Enter | egui::Key::Space,
                        pressed: true,
                        physical_key: None,
                        ..
                    }
                )
            })
        });
    if state.select_mode {
        if synthetic_press {
            state.toggle_selected(game_id);
        }
        return;
    }
    if held {
        if state.hold_game != Some(game_id) {
            state.hold_game = Some(game_id);
            state.hold_started = now;
            state.hold_fired = false;
        }
        let elapsed = now - state.hold_started;
        if !state.hold_fired {
            state.hold_progress = (elapsed / QUICK_MENU_HOLD_SECS).clamp(0.0, 1.0) as f32;
            if elapsed >= QUICK_MENU_HOLD_SECS {
                state.hold_fired = true;
                state.hold_progress = 0.0;
                state.quick_menu = Some(QuickMenuState {
                    game_id,
                    pending_focus: true,
                });
                ui.ctx().request_repaint();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
        if state.hold_progress > 0.0 && state.hold_game == Some(game_id) {
            widgets::hold_ring(ui, theme, response.rect, state.hold_progress);
        }
    } else if state.hold_game == Some(game_id) {
        let fired = state.hold_fired;
        let elapsed = now - state.hold_started;
        state.hold_game = None;
        state.hold_fired = false;
        state.hold_progress = 0.0;
        if !fired && elapsed < QUICK_MENU_HOLD_SECS {
            accept_game(entry, effects);
        }
    } else if synthetic_press {
        accept_game(entry, effects);
    }
}

fn draw_quick_menu(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
) {
    let Some(menu) = state.quick_menu.clone() else {
        return;
    };
    let Some(entry) = entries.iter().find(|e| e.game.id == menu.game_id) else {
        state.quick_menu = None;
        return;
    };
    let entry = entry.clone();
    let mut close = false;
    let mut chosen: Option<LibraryEffect> = None;
    let mut enter_select = false;
    let can_select = state.layout_label() != "Carousel";
    egui::Area::new(egui::Id::unique("ezf_quick_menu"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme.colors.panel)
                .stroke(egui::Stroke::new(2.0, theme.colors.focus_ring))
                .corner_radius(theme.corner_radius())
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_min_width(330.0);
                    ui.label(
                        RichText::new(&entry.game.title)
                            .size(theme.fonts.title_size)
                            .strong()
                            .color(theme.colors.text),
                    );
                    let cover = cover_path(&entry);
                    if let Some(path) = &cover {
                        images.request(path);
                    }
                    ui.label(
                        RichText::new("Quick menu")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    ui.add_space(6.0);
                    EguiPad::group(ui, "quick_menu_actions", |ui| {
                        let mut add_button = |ui: &mut egui::Ui,
                                              label: &str,
                                              focus_key: &str,
                                              effect: LibraryEffect| {
                            let button = widgets::button(ui, theme, label);
                            if menu.pending_focus && focus_key == "launch" {
                                button.request_focus();
                            }
                            if widgets::is_accepted(ui, &button) {
                                chosen = Some(effect);
                                close = true;
                            }
                            ui.add_space(4.0);
                        };
                        add_button(ui, "Launch", "launch", LibraryEffect::Launch(entry.game.id));
                        let favorite = if entry.prefs.favorite {
                            "Remove from Favorites"
                        } else {
                            "Add to Favorites"
                        };
                        add_button(
                            ui,
                            favorite,
                            "favorite",
                            LibraryEffect::SetFavorite {
                                game_id: entry.game.id,
                                favorite: !entry.prefs.favorite,
                            },
                        );
                        let hide = if entry.game.hidden { "Unhide" } else { "Hide" };
                        add_button(
                            ui,
                            hide,
                            "hide",
                            LibraryEffect::SetHidden {
                                game_id: entry.game.id,
                                hidden: !entry.game.hidden,
                            },
                        );
                        let in_queue = state.play_next.contains(&entry.game.id);
                        add_button(
                            ui,
                            if in_queue {
                                "Remove from Play next"
                            } else {
                                "Add to Play next"
                            },
                            "play_next",
                            LibraryEffect::TogglePlayNext(entry.game.id),
                        );
                        add_button(
                            ui,
                            "Open details",
                            "details",
                            LibraryEffect::OpenDetails(entry.game.id),
                        );
                        if can_select {
                            let select = widgets::button(ui, theme, "Select multiple");
                            if widgets::is_accepted(ui, &select) {
                                enter_select = true;
                                close = true;
                            }
                            ui.add_space(4.0);
                        }
                        let cancel = widgets::button(ui, theme, "Cancel");
                        if widgets::is_accepted(ui, &cancel) {
                            close = true;
                        }
                    });
                });
        });
    if close {
        state.quick_menu = None;
    } else if menu.pending_focus {
        if let Some(menu) = state.quick_menu.as_mut() {
            menu.pending_focus = false;
        }
    }
    if enter_select {
        state.enter_select(entry.game.id);
    }
    if let Some(effect) = chosen {
        effects.push(effect);
    }
}

/// Letter picker modal opened by the "Jump to letter..." top bar button.
/// Letters with no game are dim and cannot take focus.
fn draw_jump_modal(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
) {
    if !state.jump_open {
        return;
    }
    let visible = visible_games(entries, state);
    let available: Vec<char> = visible
        .iter()
        .map(|&index| letter_of(&entries[index].game.title))
        .collect();
    let mut close = false;
    let mut chosen: Option<char> = None;
    let mut pending_focus = state.jump_pending_focus;
    egui::Area::new(egui::Id::unique("ezf_jump_modal"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme.colors.panel)
                .stroke(egui::Stroke::new(2.0, theme.colors.focus_ring))
                .corner_radius(theme.corner_radius())
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_min_width(430.0);
                    ui.label(
                        RichText::new("Jump to letter")
                            .size(theme.fonts.title_size)
                            .strong()
                            .color(theme.colors.text),
                    );
                    ui.label(
                        RichText::new("Pick a letter. Games are sorted by title.")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    ui.add_space(6.0);
                    EguiPad::group(ui, "jump_letters", |ui| {
                        for row in jump_letters().chunks(9) {
                            ui.horizontal(|ui| {
                                for &letter in row {
                                    if available.contains(&letter) {
                                        let response =
                                            widgets::button(ui, theme, &letter.to_string());
                                        if pending_focus {
                                            response.request_focus();
                                            pending_focus = false;
                                        }
                                        if widgets::is_accepted(ui, &response) {
                                            chosen = Some(letter);
                                            close = true;
                                        }
                                    } else {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(42.0, 34.0),
                                            egui::Layout::centered_and_justified(
                                                egui::Direction::TopDown,
                                            ),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(letter.to_string())
                                                        .color(theme.colors.muted_text)
                                                        .size(theme.fonts.body_size),
                                                );
                                            },
                                        );
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
                    let cancel = widgets::button(ui, theme, "Cancel");
                    if pending_focus {
                        cancel.request_focus();
                        pending_focus = false;
                    }
                    if widgets::is_accepted(ui, &cancel) {
                        close = true;
                    }
                });
        });
    state.jump_pending_focus = pending_focus;
    if let Some(letter) = chosen {
        if let Some(id) = first_visible_for_letter(entries, state, letter) {
            state.focused_id = Some(id);
            state.pending_game_focus = Some(id);
        }
        close = true;
    }
    if close {
        state.jump_open = false;
        state.jump_pending_focus = false;
    }
}

/// Action bar shown above the grid in select mode (replaces the chip row).
fn draw_bulk_bar(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(select_label(state.selected.len()))
                .color(theme.colors.text)
                .size(theme.fonts.small_size)
                .strong(),
        );
        ui.add_space(6.0);
        EguiPad::group(ui, "bulk_actions", |ui| {
            let add = widgets::button(ui, theme, "Add to collection");
            if widgets::is_accepted(ui, &add) {
                state.bulk_picker = Some(BulkPicker::Collection);
                state.bulk_picker_focus = true;
            }
            let status = widgets::button(ui, theme, "Set status");
            if widgets::is_accepted(ui, &status) {
                state.bulk_picker = Some(BulkPicker::Status);
                state.bulk_picker_focus = true;
            }
            let tag = widgets::button(ui, theme, "Add tag");
            if widgets::is_accepted(ui, &tag) {
                state.bulk_picker = Some(BulkPicker::Tag);
                state.bulk_picker_focus = true;
            }
            let in_hidden_view =
                state.collection_id.is_none() && state.view == LibraryView::Hidden;
            let hide_label = if in_hidden_view { "Unhide" } else { "Hide" };
            let hide = widgets::button(ui, theme, hide_label);
            if widgets::is_accepted(ui, &hide) {
                let ids: Vec<i64> = state.selected.iter().copied().collect();
                effects.push(LibraryEffect::BulkSetHidden {
                    game_ids: ids.clone(),
                    hidden: !in_hidden_view,
                });
                state.prune_selected(&ids);
            }
            let cancel = widgets::button(ui, theme, "Cancel");
            if widgets::is_accepted(ui, &cancel) {
                state.exit_select();
            }
        });
    });
}

/// One shared picker modal for bulk actions: title, focusable list, Cancel.
fn draw_bulk_picker(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
) {
    let Some(picker) = state.bulk_picker else {
        return;
    };
    let title = match picker {
        BulkPicker::Collection => "Add to collection",
        BulkPicker::Status => "Set status",
        BulkPicker::Tag => "Add tag",
    };
    let game_ids: Vec<i64> = state.selected.iter().copied().collect();
    let collections: Vec<Collection> = state
        .collections
        .iter()
        .filter(|c| c.rules.is_none())
        .cloned()
        .collect();
    let tags = state.tags.clone();
    let mut close = false;
    let mut pending_focus = state.bulk_picker_focus;
    let mut chosen: Option<LibraryEffect> = None;
    egui::Area::new(egui::Id::unique("ezf_bulk_picker"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme.colors.panel)
                .stroke(egui::Stroke::new(2.0, theme.colors.focus_ring))
                .corner_radius(theme.corner_radius())
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_min_width(330.0);
                    ui.label(
                        RichText::new(title)
                            .size(theme.fonts.title_size)
                            .strong()
                            .color(theme.colors.text),
                    );
                    ui.label(
                        RichText::new(select_label(game_ids.len()))
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    ui.add_space(6.0);
                    EguiPad::group(ui, "bulk_picker_list", |ui| {
                        let mut option = |ui: &mut egui::Ui, label: &str, effect: LibraryEffect| {
                            let button = widgets::button(ui, theme, label);
                            if pending_focus {
                                button.request_focus();
                                pending_focus = false;
                            }
                            if widgets::is_accepted(ui, &button) {
                                chosen = Some(effect);
                                close = true;
                            }
                            ui.add_space(4.0);
                        };
                        match picker {
                            BulkPicker::Collection => {
                                if collections.is_empty() {
                                    ui.label(
                                        RichText::new("No collections yet. Create one with + New collection in the library sidebar.")
                                            .color(theme.colors.muted_text)
                                            .size(theme.fonts.small_size),
                                    );
                                } else {
                                    for collection in &collections {
                                        option(
                                            ui,
                                            &format!("+ {}", collection.name),
                                            LibraryEffect::BulkAddToCollection {
                                                collection_id: collection.id,
                                                game_ids: game_ids.clone(),
                                            },
                                        );
                                    }
                                }
                            }
                            BulkPicker::Status => {
                                for status in GameStatus::ALL {
                                    option(
                                        ui,
                                        status.label(),
                                        LibraryEffect::BulkSetStatus {
                                            status,
                                            game_ids: game_ids.clone(),
                                        },
                                    );
                                }
                            }
                            BulkPicker::Tag => {
                                for tag in &tags {
                                    option(
                                        ui,
                                        &format!("+ {}", tag.name),
                                        LibraryEffect::BulkAddTag {
                                            name: tag.name.clone(),
                                            game_ids: game_ids.clone(),
                                        },
                                    );
                                }
                                option(ui, "New tag...", LibraryEffect::NewBulkTag);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    let cancel = widgets::button(ui, theme, "Cancel");
                    if pending_focus {
                        cancel.request_focus();
                        pending_focus = false;
                    }
                    if widgets::is_accepted(ui, &cancel) {
                        close = true;
                    }
                });
        });
    state.bulk_picker_focus = pending_focus;
    if close {
        state.bulk_picker = None;
        state.bulk_picker_focus = false;
    }
    if let Some(effect) = chosen {
        effects.push(effect);
    }
}

/// Series header line above a group of games. Not focusable.
fn draw_group_header(ui: &mut egui::Ui, theme: &Theme, title: &str, count: usize) {
    ui.label(
        RichText::new(format!("{title} ({count})"))
            .color(theme.colors.text)
            .size(theme.fonts.title_size)
            .strong(),
    );
    ui.add_space(4.0);
}

/// Theme accent check mark drawn in a corner of a marked tile or list row.
fn draw_select_mark(ui: &egui::Ui, theme: &Theme, rect: egui::Rect) {
    let center = egui::pos2(rect.right() - 16.0, rect.top() + 16.0);
    let painter = ui.painter();
    painter.circle_filled(center, 12.0, theme.colors.accent);
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        "✓",
        egui::FontId::proportional(16.0),
        theme.colors.app_background,
    );
}

fn draw_tile_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    row: &[usize],
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    spacing: f32,
    any_focused: &mut bool,
) {
    let row_top = ui.cursor().top();
    let clip = ui.clip_rect();
    let row_on_screen = row_top < clip.bottom() + 120.0
        && row_top + theme.layout.tile_height > clip.top() - 120.0;
    ui.horizontal(|ui| {
        for &index in row {
            let entry = &entries[index];
            let cover = shown_cover(images, entry, row_on_screen);
            let play = theme.media.animate_cover && state.focused_id == Some(entry.game.id);
            let texture = cover
                .as_deref()
                .and_then(|p| images.frame(ui.ctx(), p, play));
            let id = game_widget_id(entry.game.id);
            let response = widgets::tile(
                ui,
                theme,
                id,
                &entry.game.title,
                texture.as_ref(),
                entry.prefs.favorite,
            );
            if track_game_focus(ui, &response, entry.game.id, state) {
                *any_focused = true;
            }
            handle_game_activation(ui, theme, &response, entry, state, effects);
            if state.select_mode && state.selected.contains(&entry.game.id) {
                draw_select_mark(ui, theme, response.rect);
            }
        }
    });
    ui.add_space(spacing);
}

fn draw_tiles(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    visible: &[usize],
    groups: Option<&[SeriesGroup]>,
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    scroll_height: f32,
    any_focused: &mut bool,
) {
    let spacing = 10.0;
    let tile_width = theme.layout.tile_width;
    let available = ui.available_width().max(tile_width);
    let columns = (((available + spacing) / (tile_width + spacing)).floor() as usize).max(1);
    egui::ScrollArea::vertical()
        .id_salt("library_tiles")
        .max_height(scroll_height)
        .show(ui, |ui| {
            match groups {
                Some(groups) => {
                    for group in groups {
                        draw_group_header(ui, theme, &group.title, group.indices.len());
                        for row in row_slices(&group.indices, columns) {
                            draw_tile_row(
                                ui,
                                theme,
                                entries,
                                row,
                                state,
                                images,
                                effects,
                                spacing,
                                any_focused,
                            );
                        }
                    }
                }
                None => {
                    for row in visible.chunks(columns) {
                        draw_tile_row(
                            ui,
                            theme,
                            entries,
                            row,
                            state,
                            images,
                            effects,
                            spacing,
                            any_focused,
                        );
                    }
                }
            }
        });
}

fn draw_list_entry(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    index: usize,
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    any_focused: &mut bool,
) {
    let entry = &entries[index];
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    let on_screen =
        top < clip.bottom() + 80.0 && top + theme.layout.list_row_height > clip.top() - 80.0;
    let cover = shown_cover(images, entry, on_screen);
    let play = theme.media.animate_cover && state.focused_id == Some(entry.game.id);
    let texture = cover
        .as_deref()
        .and_then(|p| images.frame(ui.ctx(), p, play));
    let detail = detail_line(entry);
    let id = game_widget_id(entry.game.id);
    let response = widgets::list_row(ui, theme, id, &entry.game.title, &detail, texture.as_ref());
    if track_game_focus(ui, &response, entry.game.id, state) {
        *any_focused = true;
    }
    handle_game_activation(ui, theme, &response, entry, state, effects);
    if state.select_mode && state.selected.contains(&entry.game.id) {
        draw_select_mark(ui, theme, response.rect);
    }
    ui.add_space(6.0);
}

fn draw_list(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    visible: &[usize],
    groups: Option<&[SeriesGroup]>,
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    scroll_height: f32,
    any_focused: &mut bool,
) {
    egui::ScrollArea::vertical()
        .id_salt("library_list")
        .max_height(scroll_height)
        .show(ui, |ui| {
            match groups {
                Some(groups) => {
                    for group in groups {
                        draw_group_header(ui, theme, &group.title, group.indices.len());
                        for &index in &group.indices {
                            draw_list_entry(
                                ui,
                                theme,
                                entries,
                                index,
                                state,
                                images,
                                effects,
                                any_focused,
                            );
                        }
                    }
                }
                None => {
                    for &index in visible {
                        draw_list_entry(
                            ui,
                            theme,
                            entries,
                            index,
                            state,
                            images,
                            effects,
                            any_focused,
                        );
                    }
                }
            }
        });
}

fn draw_carousel(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    visible: &[usize],
    state: &mut LibraryState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
    scroll_height: f32,
    any_focused: &mut bool,
) {
    egui::ScrollArea::horizontal()
        .id_salt("library_carousel")
        .max_height(scroll_height)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for &index in visible {
                    let entry = &entries[index];
                    let left = ui.cursor().left();
                    let clip = ui.clip_rect();
                    let on_screen = left < clip.right() + 160.0
                        && left + theme.layout.carousel_cover_size > clip.left() - 160.0;
                    let cover = shown_cover(images, entry, on_screen);
                    let play = theme.media.animate_cover && state.focused_id == Some(entry.game.id);
                    let texture = cover
                        .as_deref()
                        .and_then(|p| images.frame(ui.ctx(), p, play));
                    let id = game_widget_id(entry.game.id);
                    let response = widgets::carousel_item(
                        ui,
                        theme,
                        id,
                        &entry.game.title,
                        texture.as_ref(),
                        entry.prefs.favorite,
                    );
                    if track_game_focus(ui, &response, entry.game.id, state) {
                        *any_focused = true;
                    }
                    handle_game_activation(ui, theme, &response, entry, state, effects);
                    ui.add_space(12.0);
                }
            });
        });
}

/// Info strip: title, genres, top publisher, year, player count, and stars.
/// View line above the shelves: tracked capitals for the current view, the
/// game count, and a fading amber rule. It is also the focusable header of
/// the active blade: `want_focus` gives it focus when the blade has no games.
fn draw_view_line(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    count: usize,
    id: egui::Id,
    want_focus: bool,
    effects: &mut Vec<LibraryEffect>,
) {
    let row = ui.horizontal(|ui| {
        widgets::tracked_label(
            ui,
            theme,
            &label.to_uppercase(),
            theme.fonts.small_size,
            theme.colors.focus_ring,
        );
        ui.label(
            RichText::new(format!(
                "{} GAME{}",
                count,
                if count == 1 { "" } else { "S" }
            ))
            .color(widgets::with_alpha(theme.colors.muted_text, 220))
            .size(theme.fonts.small_size),
        );
        ui.add_space(8.0);
        ui.push_id(new_collection_widget_id(), |ui| {
            let button = widgets::button(ui, theme, "+ Collection");
            if widgets::is_accepted(ui, &button) {
                effects.push(LibraryEffect::NewCollection);
            }
        });
        ui.add_space(2.0);
        ui.push_id(new_smart_collection_widget_id(), |ui| {
            let button = widgets::button(ui, theme, "+ Smart");
            if widgets::is_accepted(ui, &button) {
                effects.push(LibraryEffect::NewSmartCollection);
            }
        });
        ui.add_space(4.0);
        let width = ui.available_width();
        if width > 20.0 {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, 1.0), egui::Sense::hover());
            widgets::horizontal_fade(
                ui.painter(),
                rect,
                widgets::with_alpha(theme.colors.accent, 84),
                widgets::with_alpha(theme.colors.accent, 0),
            );
        }
    });
    let response = ui.interact(row.response.rect, id, egui::Sense::click());
    if want_focus {
        response.request_focus();
    }
    if widgets::has_focus(ui, &response) {
        ui.painter().rect_stroke(
            row.response.rect.expand(4.0),
            theme.corner_radius(),
            egui::Stroke::new(1.5, theme.colors.focus_ring),
            egui::StrokeKind::Outside,
        );
    }
}

/// Shelf heading: a short amber tick and tracked capitals.
fn draw_shelf_title(ui: &mut egui::Ui, theme: &Theme, title: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(14.0, 2.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(2), theme.colors.accent);
        ui.add_space(2.0);
        widgets::tracked_label(
            ui,
            theme,
            &title.to_uppercase(),
            theme.fonts.small_size,
            widgets::mix(theme.colors.muted_text, theme.colors.text, 0.4),
        );
    });
}

/// Fact chips for the hero band: favorite, status, genres, publisher, year,
/// players, missing, and stars.
fn hero_chips(entry: &GameEntry) -> Vec<(String, bool)> {
    let mut chips: Vec<(String, bool)> = Vec::new();
    if entry.prefs.favorite {
        chips.push(("♥ Favorite".into(), true));
    }
    if entry.prefs.status != GameStatus::None {
        chips.push((entry.prefs.status.label().to_string(), false));
    }
    if let Some(meta) = &entry.metadata {
        for genre in meta.genres.iter().take(2) {
            chips.push((genre.clone(), false));
        }
        if let Some(publisher) = meta.publishers.first() {
            chips.push((publisher.clone(), false));
        }
        if let Some(year) = year_of(meta.release_date.as_deref()) {
            chips.push((year, false));
        }
        if let Some(players) = players_text(meta) {
            chips.push((players, false));
        }
    }
    if entry.game.missing {
        chips.push(("missing".into(), false));
    }
    chips.push((stars_text(entry.prefs.interest), false));
    chips.truncate(8);
    chips
}

/// Fade and slide one content element in during the blade change stagger.
/// At full progress it draws exactly like a static draw (no offset, full
/// opacity). `p` is the entrance progress in 0..1.
fn staggered(ui: &mut egui::Ui, p: f32, draw: impl FnOnce(&mut egui::Ui)) {
    let p = p.clamp(0.0, 1.0);
    if p >= 1.0 {
        draw(ui);
        return;
    }
    ui.add_space((1.0 - p) * 8.0);
    ui.scope(|ui| {
        ui.set_opacity(p);
        draw(ui);
    });
}

/// The hero band for the focused game: a wide lit blade with the game cover
/// staged beside the title (tilted, glowing, with a reflection below), an
/// amber underline, fact chips, and Play / Details buttons. The cover uses
/// the same crossfade timing as the hero background art.
#[allow(clippy::too_many_arguments)]
fn draw_hero_band(
    ui: &mut egui::Ui,
    theme: &Theme,
    entry: &GameEntry,
    images: &mut ImageLoader,
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
    now: f64,
    base_slot: usize,
) {
    let width = ui.available_width().max(theme.layout.tile_width);
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::new(width, HERO_HEIGHT),
        egui::Sense::hover(),
    );
    let slant = theme.layout.blade_slant.clamp(0.0, 40.0);
    let tint = active_blade_tint(theme, state);
    widgets::paint_blade_tinted(ui.painter(), rect, slant, theme, true, tint);

    // Stage the cover: crossfade on focus change, same timing as hero art.
    let ctx = ui.ctx().clone();
    let motion_cfg = &theme.motion;
    let play = theme.media.animate_cover && state.focused_id == Some(entry.game.id);
    let new_path = shown_cover(images, entry, true);
    if state.cover_fade.shown != new_path {
        let was = state.cover_fade.shown.take();
        let fade_wanted = motion_cfg.enabled && motion_cfg.hero_fade_ms > 0.0;
        state.cover_fade.previous = if fade_wanted && was.is_some() && new_path.is_some() {
            was
        } else {
            None
        };
        state.cover_fade.shown = new_path;
        state.cover_fade.start = now;
        state.cover_fade.started = false;
    }
    let cur_tex = state
        .cover_fade
        .shown
        .as_deref()
        .and_then(|p| images.frame(&ctx, p, play));
    let prev_tex = state
        .cover_fade
        .previous
        .as_deref()
        .and_then(|p| images.frame(&ctx, p, play));
    if cur_tex.is_some()
        && prev_tex.is_some()
        && state.cover_fade.previous.is_some()
        && !state.cover_fade.started
    {
        state.cover_fade.start = now;
        state.cover_fade.started = true;
    }
    let fading = cur_tex.is_some() && prev_tex.is_some() && state.cover_fade.previous.is_some();
    let fade = if fading {
        motion::progress(now - state.cover_fade.start, motion_cfg.hero_fade_ms)
    } else {
        1.0
    };
    if !fading || fade >= 1.0 {
        state.cover_fade.previous = None;
    } else {
        ctx.request_repaint();
    }
    let staged = cur_tex.is_some() || prev_tex.is_some();
    if motion_cfg.enabled {
        ctx.request_repaint_after(std::time::Duration::from_millis(
            motion::AMBIENT_FRAME_MS,
        ));
    }

    let inner = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 24.0, rect.top() + 10.0),
        egui::pos2(rect.right() - slant - 20.0, rect.bottom() - 10.0),
    );
    let cover_w = 68.0;
    if staged {
        let cover_h = 96.0f32.min((inner.height() - 28.0).max(32.0));
        let cover_rect = egui::Rect::from_min_size(
            egui::pos2(inner.left() + 4.0, inner.top() + 2.0),
            egui::vec2(cover_w, cover_h),
        );
        let p_cover = state.stagger.progress(now, base_slot);
        widgets::paint_hero_cover(
            ui.painter(),
            theme,
            cover_rect,
            prev_tex.as_ref(),
            cur_tex.as_ref(),
            fade,
            p_cover,
            now as f32,
        );
    }

    let body_left = if staged {
        inner.left() + cover_w + 16.0
    } else {
        inner.left()
    };
    let buttons_width = 236.0;
    let text_right = (inner.right() - buttons_width).max(body_left + 80.0);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(body_left, inner.top()),
        egui::pos2(text_right, inner.bottom()),
    );
    let buttons_rect = egui::Rect::from_min_max(
        egui::pos2(text_right + 8.0, inner.top()),
        egui::pos2(inner.right(), inner.bottom()),
    );
    let game_id = entry.game.id;
    let p_text = state.stagger.progress(now, base_slot + 1);
    let off_text = (1.0 - p_text) * 8.0;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(text_rect.translate(egui::vec2(0.0, off_text)))
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
        |ui| {
            ui.set_opacity(p_text);
            ui.add(
                egui::Label::new(
                    RichText::new(&entry.game.title)
                        .size(theme.fonts.heading_size.min(34.0))
                        .strong()
                        .color(theme.colors.text),
                )
                .truncate(),
            );
            let (ul_rect, _) = ui.allocate_exact_size(
                egui::Vec2::new(210.0, 2.0),
                egui::Sense::hover(),
            );
            widgets::horizontal_fade(
                ui.painter(),
                ul_rect,
                theme.colors.focus_ring,
                widgets::with_alpha(theme.colors.accent, 0),
            );
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                for (text, hot) in hero_chips(entry) {
                    widgets::chip(ui, theme, &text, hot);
                }
            });
        },
    );
    let p_btn = state.stagger.progress(now, base_slot + 2);
    let off_btn = (1.0 - p_btn) * 8.0;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(buttons_rect.translate(egui::vec2(0.0, off_btn)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.set_opacity(p_btn);
            let details = widgets::button(ui, theme, "Details");
            if widgets::is_accepted(ui, &details) {
                effects.push(LibraryEffect::OpenDetails(game_id));
            }
            ui.add_space(8.0);
            let play = widgets::primary_button(ui, theme, "▶  Play");
            if widgets::is_accepted(ui, &play) {
                effects.push(LibraryEffect::Launch(game_id));
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ezf_core::model::{Game, UserPrefs};

    fn entry(
        id: i64,
        title: &str,
        source: Source,
        hidden: bool,
        interest: u8,
        meta: Option<Metadata>,
    ) -> GameEntry {
        let mut game = Game::new(source, id.to_string(), title);
        game.id = id;
        game.hidden = hidden;
        game.added_at = id;
        GameEntry {
            game,
            metadata: meta,
            prefs: UserPrefs {
                game_id: id,
                interest,
                custom_cover: None,
                custom_background: None,
                favorite: false,
                ..UserPrefs::default_for(id)
            },
            launch_options: Default::default(),
        }
    }

    fn meta(
        genres: &[&str],
        publishers: &[&str],
        release: Option<&str>,
    ) -> Metadata {
        Metadata {
            title: "meta".into(),
            genres: genres.iter().map(|s| s.to_string()).collect(),
            publishers: publishers.iter().map(|s| s.to_string()).collect(),
            release_date: release.map(String::from),
            ..Metadata::default()
        }
    }

    fn state() -> LibraryState {
        LibraryState::new(
            [Layout::Tiles; VIEW_COUNT],
            [BrowsingMode::Scroll; VIEW_COUNT],
            SortKey::Title,
        )
    }

    fn sample_entries() -> Vec<GameEntry> {
        let mut a = entry(
            1,
            "Control",
            Source::Epic,
            false,
            0,
            Some(meta(&["Shooter", "Adventure"], &["505 Games"], Some("2019-08-27"))),
        );
        let mut b = entry(
            2,
            "Portal 2",
            Source::Steam,
            false,
            5,
            Some(meta(&["Puzzle"], &["Valve"], Some("Apr 19, 2011"))),
        );
        b.game.last_launched_at = Some(200);
        let mut c = entry(
            3,
            "Arx Fatalis",
            Source::Gog,
            false,
            3,
            Some(meta(&["Role-playing (RPG)"], &["Arkane Studios"], Some("2002-06-28"))),
        );
        c.game.last_launched_at = Some(100);
        let mut d = entry(
            4,
            "Hidden Gem",
            Source::Loose,
            true,
            0,
            None,
        );
        let mut e = entry(5, "Manual Game", Source::Manual, false, 0, None);
        a.game.last_launched_at = None;
        a.game.added_at = 5;
        b.game.added_at = 4;
        c.game.added_at = 3;
        d.game.added_at = 2;
        e.game.added_at = 1;
        vec![a, b, c, d, e]
    }

    fn titles(entries: &[GameEntry], indices: &[usize]) -> Vec<String> {
        indices
            .iter()
            .map(|&i| entries[i].game.title.clone())
            .collect()
    }

    #[test]
    fn views_split_hidden_sources_and_manual() {
        let entries = sample_entries();
        let mut st = state();
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Control", "Manual Game", "Portal 2"],
            "All: no hidden games"
        );
        st.view = LibraryView::Steam;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.view = LibraryView::Epic;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Control"]);
        st.view = LibraryView::Gog;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Arx Fatalis"]);
        st.view = LibraryView::Loose;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Manual Game"],
            "Loose view shows loose and manual games"
        );
        st.view = LibraryView::Hidden;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Hidden Gem"]);
    }

    #[test]
    fn search_covers_title_publisher_genre_and_developer() {
        let mut entries = sample_entries();
        entries[0].metadata.as_mut().unwrap().developers = vec!["Remedy Entertainment".into()];
        let mut st = state();
        st.search = "portal".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.search = "valve".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.search = "PUZZLE".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.search = "shooter".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Control"]);
        st.search = "remedy".into();
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control"],
            "search covers developer"
        );
        st.search = "  ".into();
        assert_eq!(visible_games(&entries, &st).len(), 4);
        st.search = "no such game".into();
        assert!(visible_games(&entries, &st).is_empty());
    }

    #[test]
    fn multi_select_filters_combine_values_and_categories() {
        let mut entries = sample_entries();
        entries[1].game.launch_count = 1; // Portal 2: Steam, 5 stars, played
        entries[2].game.launch_count = 2; // Arx Fatalis: GOG, 3 stars, played
        entries[4].game.missing = true; // Manual Game: unrated, no metadata
        let mut st = state();

        // Several values in one category combine with OR.
        st.filter.toggle_source(Source::Gog);
        st.filter.toggle_source(Source::Steam);
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"],
            "GOG or Steam"
        );

        // Categories combine with AND.
        st.filter.toggle_genre("Puzzle".into());
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.filter.toggle_genre("Role-playing (RPG)".into());
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"],
            "Puzzle or RPG inside the chosen sources"
        );
        st.filter = LibraryFilter::default();
        st.filter.toggle_source(Source::Gog);
        st.filter.toggle_genre("Role-playing (RPG)".into());
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis"],
            "GOG and RPG"
        );
        st.filter = LibraryFilter::default();

        // Played state comes from launch count.
        st.filter.played = PlayedFilter::Played;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"]
        );
        st.filter.played = PlayedFilter::Unplayed;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Manual Game"]
        );
        st.filter = LibraryFilter::default();

        // Rating reads the user's stars.
        st.filter.rating = RatingFilter::AtLeast(4);
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.filter.rating = RatingFilter::Unrated;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Manual Game"]
        );
        st.filter = LibraryFilter::default();

        // Decade reads the release year; a game with no date fails it.
        st.filter.decade = Some(2010);
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Portal 2"],
            "2019 and 2011 are both in the 2010s"
        );
        st.filter.decade = Some(2000);
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis"]
        );
        st.filter.decade = Some(2020);
        assert!(visible_games(&entries, &st).is_empty());
        st.filter = LibraryFilter::default();

        // Missing only.
        st.filter.missing_only = true;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Manual Game"]
        );
        st.filter = LibraryFilter::default();

        // A game without metadata still passes categories that need no metadata.
        st.filter.played = PlayedFilter::Unplayed;
        st.filter.rating = RatingFilter::Unrated;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Manual Game"]
        );
        st.filter.toggle_genre("Shooter".into());
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Control"]);

        // Search and filter combine.
        st.filter = LibraryFilter::default();
        st.search = "portal".into();
        st.filter.toggle_genre("Shooter".into());
        assert!(visible_games(&entries, &st).is_empty(), "search and filter combine");

        // Publisher values combine with OR too.
        st.search.clear();
        st.filter = LibraryFilter::default();
        st.filter.toggle_publisher("Valve".into());
        st.filter.toggle_publisher("Arkane Studios".into());
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"]
        );
    }

    #[test]
    fn filter_chips_list_each_value_and_remove_only_that_value() {
        let entries = sample_entries();
        assert!(!LibraryFilter::default().is_active());
        assert!(LibraryFilter { missing_only: true, ..Default::default() }.is_active());

        let mut filter = LibraryFilter::default();
        filter.toggle_source(Source::Gog);
        filter.toggle_source(Source::Steam);
        filter.toggle_genre("Shooter".into());
        filter.toggle_genre("Puzzle".into());
        filter.toggle_publisher("Valve".into());
        filter.played = PlayedFilter::Unplayed;
        filter.rating = RatingFilter::AtLeast(4);
        filter.decade = Some(2010);
        filter.missing_only = true;

        let chips = filter.chips();
        let labels: Vec<&str> = chips.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "GOG",
                "Steam",
                "Shooter",
                "Puzzle",
                "Valve",
                "Unplayed",
                "4★+",
                "2010s",
                "Missing only"
            ]
        );
        assert_eq!(filter.summary(), labels.join(" · "));

        // Removing one value keeps the other value in the same category.
        filter.remove_chip(FilterChip::Source(Source::Gog));
        assert_eq!(filter.sources, vec![Source::Steam]);
        filter.remove_chip(FilterChip::Genre("Puzzle".into()));
        assert_eq!(filter.genres, vec!["Shooter"]);
        filter.remove_chip(FilterChip::Played);
        assert_eq!(filter.played, PlayedFilter::Any);
        filter.remove_chip(FilterChip::Rating);
        assert_eq!(filter.rating, RatingFilter::Any);
        filter.remove_chip(FilterChip::Decade);
        assert_eq!(filter.decade, None);
        filter.remove_chip(FilterChip::Missing);
        assert!(!filter.missing_only);
        filter.remove_chip(FilterChip::Publisher("Valve".into()));
        assert!(filter.publishers.is_empty());

        // Toggling the same value again removes it; clear empties everything.
        filter.toggle_source(Source::Steam);
        assert!(filter.sources.is_empty());
        filter.toggle_genre("Shooter".into());
        filter.clear();
        assert!(!filter.is_active());
        assert!(filter.chips().is_empty());

        // all_decades lists each release decade once, oldest first.
        assert_eq!(all_decades(&entries), vec![2000, 2010]);
    }

    #[test]
    fn status_and_tag_filters_match_and_search() {
        let mut entries = sample_entries();
        entries[0].prefs.status = GameStatus::Finished; // Control
        entries[1].prefs.status = GameStatus::Playing; // Portal 2
        entries[2].prefs.status = GameStatus::Backlog; // Arx Fatalis
        entries[3].prefs.status = GameStatus::Playing; // Hidden Gem (hidden)
        let mut st = state();
        st.tags = vec![
            Tag { id: 1, name: "RPG".into(), game_count: 2 },
            Tag { id: 2, name: "Co-op".into(), game_count: 1 },
        ];
        let mut game_tags = HashMap::new();
        game_tags.insert(2, vec![1, 2]); // Portal 2: RPG, Co-op
        game_tags.insert(3, vec![1]); // Arx Fatalis: RPG
        st.set_collections(Vec::new(), HashMap::new(), st.tags.clone(), game_tags);

        // Sidebar views: Playing and Backlog skip hidden games.
        st.view = LibraryView::Playing;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.view = LibraryView::Backlog;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Arx Fatalis"]);
        st.view = LibraryView::All;

        // Status filter: OR inside the category; hidden games stay out.
        st.filter.statuses = vec![GameStatus::Finished, GameStatus::Backlog];
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Control"]
        );
        st.filter.statuses = vec![GameStatus::None];
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Manual Game"],
            "No status matches games without a status"
        );
        st.filter.clear();

        // Tag filter matches any chosen tag name, ignoring case.
        st.filter.tags = vec!["rpg".into()];
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"]
        );
        st.filter.tags = vec!["RPG".into(), "Co-op".into()];
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"]
        );
        st.filter.tags = vec!["Co-op".into()];
        st.filter.statuses = vec![GameStatus::Backlog];
        assert!(
            visible_games(&entries, &st).is_empty(),
            "status and tag categories combine with AND"
        );
        st.filter.clear();

        // Search covers tag names too.
        st.search = "co-op".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.search = "rp".into();
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Portal 2"]
        );
        st.search.clear();

        // Chips list each status and tag and remove only that value.
        let mut filter = LibraryFilter::default();
        filter.toggle_status(GameStatus::Playing);
        filter.toggle_status(GameStatus::Finished);
        filter.toggle_tag("RPG".into());
        filter.toggle_tag("Co-op".into());
        let labels: Vec<String> = filter.chips().into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, vec!["Playing", "Finished", "#RPG", "#Co-op"]);
        assert!(filter.is_active());
        filter.remove_chip(FilterChip::Status(GameStatus::Playing));
        assert_eq!(filter.statuses, vec![GameStatus::Finished]);
        filter.remove_chip(FilterChip::Tag("RPG".into()));
        assert_eq!(filter.tags, vec!["Co-op"]);

        // The list row shows the status label when one is set.
        assert_eq!(detail_line(&entries[0]), "Epic · 2019 · Shooter · Finished");
    }

    #[test]
    fn jump_helpers_pick_the_first_game_for_a_letter() {
        let entries = sample_entries();
        let st = state();
        assert!(!jump_available(SortKey::Title, 39));
        assert!(jump_available(SortKey::Title, 40));
        assert!(!jump_available(SortKey::ReleaseDate, 100));
        assert!(!jump_available(SortKey::Playtime, 100));

        assert_eq!(letter_of("Portal 2"), 'P');
        assert_eq!(letter_of("  dragon"), 'D');
        assert_eq!(letter_of("3D Pinball"), '#');
        assert_eq!(letter_of("50 Cent"), '#');
        assert_eq!(letter_of("Élite"), '#');
        assert_eq!(letter_of("---"), '#');
        assert_eq!(letter_of(""), '#');
        assert_eq!(jump_letters().len(), 27);
        assert_eq!(*jump_letters().last().unwrap(), '#');

        // Title order: Arx Fatalis, Control, Manual Game, Portal 2.
        assert_eq!(first_visible_for_letter(&entries, &st, 'A'), Some(3));
        assert_eq!(first_visible_for_letter(&entries, &st, 'M'), Some(5));
        assert_eq!(first_visible_for_letter(&entries, &st, 'P'), Some(2));
        assert_eq!(first_visible_for_letter(&entries, &st, 'Z'), None);

        // The jump follows the current sort order (newest release first).
        let mut by_release = state();
        by_release.sort = SortKey::ReleaseDate;
        let mut entries = entries;
        entries.push(entry(
            6,
            "Portal Stories",
            Source::Steam,
            false,
            0,
            Some(meta(&["Puzzle"], &["Valve"], Some("2020-01-01"))),
        ));
        assert_eq!(first_visible_for_letter(&entries, &by_release, 'P'), Some(6));
        assert_eq!(first_visible_for_letter(&entries, &st, 'P'), Some(2));
    }

    #[test]
    fn sorts_by_title_release_publisher_and_genre() {
        let entries = sample_entries();
        let mut st = state();
        st.sort = SortKey::Title;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis", "Control", "Manual Game", "Portal 2"]
        );

        st.sort = SortKey::ReleaseDate;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Portal 2", "Arx Fatalis", "Manual Game"],
            "newest first, no date last; Steam text date is understood"
        );
        assert_eq!(release_sort_key(Some("Apr 19, 2011")).as_deref(), Some("2011-04-19"));
        assert_eq!(release_sort_key(Some("2019-08-27T00:00:00")).as_deref(), Some("2019-08-27"));
        assert_eq!(release_sort_key(None), None);

        st.sort = SortKey::Publisher;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Arx Fatalis", "Portal 2", "Manual Game"]
        );
        st.sort = SortKey::Genre;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Portal 2", "Arx Fatalis", "Control", "Manual Game"]
        );
    }

    #[test]
    fn interest_sort_is_rated_first_high_to_low_unrated_last() {
        let entries = sample_entries();
        let mut st = state();
        st.sort = SortKey::Interest;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Portal 2", "Arx Fatalis", "Control", "Manual Game"],
            "5 stars, 3 stars, then the two unrated by title"
        );
    }

    #[test]
    fn last_played_and_recently_added_sorts() {
        let entries = sample_entries();
        let mut st = state();
        st.sort = SortKey::LastPlayed;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Portal 2", "Arx Fatalis", "Control", "Manual Game"],
            "most recent first, never played last"
        );
        st.sort = SortKey::RecentlyAdded;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Portal 2", "Arx Fatalis", "Manual Game"]
        );
    }

    #[test]
    fn playtime_sort_puts_the_most_played_first() {
        let mut entries = sample_entries();
        entries[0].game.playtime_secs = 100; // Control
        entries[1].game.playtime_secs = 5000; // Portal 2
        let mut st = state();
        st.sort = SortKey::Playtime;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Portal 2", "Control", "Arx Fatalis", "Manual Game"],
            "most played first, never played after by title"
        );
        assert_eq!(sort_label(SortKey::Playtime), "Playtime");
    }

    #[test]
    fn layout_cycles_per_view_and_saves_settings() {
        let mut st = state();
        let mut effects = Vec::new();
        assert_eq!(st.layout_label(), "Tiles");
        st.cycle_layout(&mut effects);
        assert_eq!(st.layout_label(), "List");
        assert_eq!(st.layouts[view_index(LibraryView::All)], Layout::List);
        st.cycle_layout(&mut effects);
        assert_eq!(st.layout_label(), "Carousel");
        assert_eq!(st.browsing_mode(), BrowsingMode::Carousel);
        st.cycle_layout(&mut effects);
        assert_eq!(st.layout_label(), "Tiles");
        assert_eq!(st.browsing_mode(), BrowsingMode::Scroll);
        assert_eq!(
            effects,
            vec![
                LibraryEffect::SaveSetting { key: "layout.all".into(), value: "list".into() },
                LibraryEffect::SaveSetting { key: "browsing.all".into(), value: "scroll".into() },
                LibraryEffect::SaveSetting { key: "layout.all".into(), value: "tiles".into() },
                LibraryEffect::SaveSetting { key: "browsing.all".into(), value: "carousel".into() },
                LibraryEffect::SaveSetting { key: "layout.all".into(), value: "tiles".into() },
                LibraryEffect::SaveSetting { key: "browsing.all".into(), value: "scroll".into() },
            ]
        );

        // Layout is kept per view.
        st.view = LibraryView::Gog;
        assert_eq!(st.layout_label(), "Tiles");
        st.cycle_layout(&mut effects);
        assert_eq!(st.layout_label(), "List");
        st.view = LibraryView::All;
        assert_eq!(st.layout_label(), "Tiles", "All keeps its own layout");
    }

    #[test]
    fn sort_change_scrolls_the_focused_game_into_view() {
        let mut entries = sample_entries();
        entries[0].game.playtime_secs = 100; // Control
        let mut st = state();
        st.focused_id = Some(1); // Control, not first in Title order
        st.pending_game_focus = None;

        st.set_sort(SortKey::Playtime, &entries);
        let visible = visible_games(&entries, &st);
        assert_eq!(entries[visible[0]].game.id, 1, "Control is now first");
        assert_eq!(st.pending_game_focus, Some(1), "focused game is scrolled into view");
        assert_eq!(st.focused_id, Some(1), "focus stays on the same game");

        // Picking the same sort again does not move focus or scroll.
        st.pending_game_focus = None;
        st.set_sort(SortKey::Playtime, &entries);
        assert_eq!(st.pending_game_focus, None);

        // When the focused game is not in the visible list, the first game
        // gets focus instead.
        st.search = "portal".into();
        st.set_sort(SortKey::Title, &entries);
        assert_eq!(st.pending_game_focus, Some(2));
    }

    #[test]
    fn layout_cycle_keeps_focus_on_the_same_game() {
        let mut st = state();
        st.focused_id = Some(2);
        st.focus_in_content = true;
        let mut effects = Vec::new();
        st.cycle_layout(&mut effects);
        assert_eq!(st.pending_game_focus, Some(2));
        // With focus on a button, the layout switch does not pull focus.
        st.pending_game_focus = None;
        st.focus_in_content = false;
        st.cycle_layout(&mut effects);
        assert_eq!(st.pending_game_focus, None);
    }

    #[test]
    fn background_path_uses_custom_then_artwork_then_header_then_theme() {
        let fixture = "../ezf-core/tests/fixtures/meta/tiny.png";
        let mut theme = Theme::default_theme();
        let mut e = entry(1, "Game", Source::Gog, false, 0, None);
        assert_eq!(background_path(&e, &theme), None);

        theme.background.image = Some(fixture.into());
        assert_eq!(background_path(&e, &theme).as_deref(), Some(fixture));

        e.metadata = Some(Metadata {
            header_url: Some(fixture.into()),
            ..Metadata::default()
        });
        assert_eq!(background_path(&e, &theme).as_deref(), Some(fixture));

        e.metadata.as_mut().unwrap().background_url = Some(fixture.into());
        assert_eq!(background_path(&e, &theme).as_deref(), Some(fixture));

        e.prefs.custom_background = Some(fixture.into());
        assert_eq!(background_path(&e, &theme).as_deref(), Some(fixture));

        // Missing files fall through to the theme background.
        e.prefs.custom_background = Some("Z:/no/such/file.png".into());
        e.metadata.as_mut().unwrap().background_url = Some("Z:/no/such/art.png".into());
        e.metadata.as_mut().unwrap().header_url = Some("Z:/no/such/header.png".into());
        assert_eq!(background_path(&e, &theme).as_deref(), Some(fixture));

        let coverless = entry(2, "Bare", Source::Loose, false, 0, None);
        assert_eq!(cover_path(&coverless), None);
    }

    #[test]
    fn favorites_and_recent_views_filter_and_order() {
        let mut entries = sample_entries();
        entries[0].prefs.favorite = true; // Control
        entries[1].game.launch_count = 2; // Portal 2, last launched 200
        entries[2].game.launch_count = 1; // Arx Fatalis, last launched 100
        let mut st = state();
        st.view = LibraryView::Favorites;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Control"]);
        st.view = LibraryView::Recent;
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Portal 2", "Arx Fatalis"],
            "Recent is newest launch first"
        );
        // Hidden favorites stay out of the Favorites view.
        entries[3].prefs.favorite = true;
        st.view = LibraryView::Favorites;
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Control"]);
    }

    #[test]
    fn view_cycle_wraps_around() {
        let mut st = state();
        assert_eq!(st.view, LibraryView::All);
        st.next_view();
        assert_eq!(st.view, LibraryView::Favorites);
        st.previous_view();
        st.previous_view();
        assert_eq!(st.view, LibraryView::Hidden);
        st.next_view();
        assert_eq!(st.view, LibraryView::All);
    }

    #[test]
    fn blade_cycle_visits_views_then_collections() {
        let mut st = state();
        let collection = Collection {
            id: 7,
            name: "Co-op night".into(),
            created_at: 1,
            game_count: 0,
            rules: None,
        };
        st.set_collections(vec![collection], HashMap::new(), Vec::new(), HashMap::new());
        // Start on the last fixed view, then step forward into the collection.
        st.view = LibraryView::Hidden;
        st.next_blade();
        assert_eq!(st.collection_id, Some(7));
        assert_eq!(st.current_view_label(), "Co-op night");
        // Forward wraps back to the first fixed view.
        st.next_blade();
        assert_eq!(st.collection_id, None);
        assert_eq!(st.view, LibraryView::All);
        // Backward from All wraps to the collection.
        st.previous_blade();
        assert_eq!(st.collection_id, Some(7));
        st.previous_blade();
        assert_eq!(st.collection_id, None);
        assert_eq!(st.view, LibraryView::Hidden);
        // Without collections it behaves like the view cycle.
        st.set_collections(Vec::new(), HashMap::new(), Vec::new(), HashMap::new());
        st.view = LibraryView::All;
        st.previous_blade();
        assert_eq!(st.view, LibraryView::Hidden);
        st.next_blade();
        assert_eq!(st.view, LibraryView::All);
    }

    #[test]
    fn blade_direction_and_slots_follow_circle() {
        assert_eq!(blade_direction(0, 1, 5), 1.0);
        assert_eq!(blade_direction(0, 4, 5), -1.0);
        assert_eq!(blade_direction(3, 1, 5), -1.0);
        assert_eq!(blade_direction(1, 3, 5), 1.0);
        let deck = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0));
        let active = egui::Rect::from_min_max(egui::pos2(200.0, 0.0), egui::pos2(700.0, 600.0));
        let slots = sliver_slots(deck, active, 5, 0);
        assert_eq!(slots.len(), 4);
        // Active 0: left shows 4 (near) and 3 (far); right shows 1 (near) and 2 (far).
        assert_eq!(slots[0].index, 4);
        assert!(slots[0].on_left && slots[0].near);
        assert_eq!(slots[1].index, 3);
        assert!(slots[1].on_left && !slots[1].near);
        assert_eq!(slots[2].index, 1);
        assert!( !slots[2].on_left && slots[2].near);
        assert_eq!(slots[3].index, 2);
        // Two blades have no duplicate far slot.
        let two = sliver_slots(deck, active, 2, 0);
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].index, 1);
        assert_eq!(two[1].index, 1);
        assert!(two[0].on_left && !two[1].on_left);
    }

    #[test]
    fn fan_blades_tuck_behind_and_lean_outward() {
        let deck = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0));
        let active = egui::Rect::from_min_max(egui::pos2(200.0, 0.0), egui::pos2(700.0, 600.0));
        let slots = sliver_slots(deck, active, 5, 0);
        assert_eq!(slots.len(), 4);
        let (ln, lf, rn, rf) = (&slots[0], &slots[1], &slots[2], &slots[3]);
        // Near blades tuck under the active blade; far blades tuck under near.
        assert!(ln.rect.right() > active.left(), "near left tucks behind");
        assert!(ln.rect.right() <= active.left() + FAN_TUCK_NEAR + 0.01);
        assert!(rn.rect.left() < active.right(), "near right tucks behind");
        assert!(rn.rect.left() >= active.right() - FAN_TUCK_NEAR - 0.01);
        assert!(lf.rect.right() > ln.rect.left() && lf.rect.right() < ln.rect.right());
        assert!(rf.rect.left() < rn.rect.right() && rf.rect.left() > rn.rect.left());
        // Far blades are narrower and sit outside the near ones.
        assert!(lf.rect.width() < ln.rect.width());
        assert!(rf.rect.width() < rn.rect.width());
        assert!(lf.rect.left() < ln.rect.left() && rf.rect.right() > rn.rect.right());
        // Left blades lean left at the top, right blades lean right; far more.
        assert!(ln.tilt < 0.0 && rn.tilt > 0.0);
        assert!(lf.tilt < ln.tilt && rf.tilt > rn.tilt);
        assert!(lf.tilt.abs() > ln.tilt.abs() && rf.tilt.abs() > rn.tilt.abs());
        // Titles sit on the strip that shows beside the next blade.
        let sl = 16.0;
        let lcx = fan_label_center(ln, active, sl);
        assert!(lcx > ln.rect.left() && lcx < active.left());
        let lfx = fan_label_center(lf, active, sl);
        assert!(lfx > lf.rect.left() - FAN_LEAN && lfx < ln.rect.left());
        let rcx = fan_label_center(rn, active, sl);
        assert!(rcx > active.right() && rcx < rn.rect.right());
        let rfx = fan_label_center(rf, active, sl);
        assert!(rfx > rn.rect.right() - FAN_LEAN && rfx < rf.rect.right());
        // Clicks on the tucked part go to the blade in front, not to the fan.
        let lhit = sliver_hit_rect(ln, ln.rect, active);
        assert!(lhit.right() <= active.left() + 2.01);
        let rhit = sliver_hit_rect(rn, rn.rect, active);
        assert!(rhit.left() >= active.right() - 2.01);
        // A far blade takes clicks only on its own visible strip, not on the
        // near blade in front of it.
        let lfhit = sliver_hit_rect(lf, lf.rect, active);
        let rfhit = sliver_hit_rect(rf, rf.rect, active);
        assert!(lfhit.right() <= ln.rect.left() + 0.01);
        assert!(lfhit.left() == lf.rect.left() && lfhit.bottom() == lf.rect.bottom());
        assert!((lfhit.width() - (FAN_FAR_W - FAN_TUCK_FAR)).abs() < 0.01);
        assert!(rfhit.left() >= rn.rect.right() - 0.01);
        assert!(rfhit.right() == rf.rect.right() && rfhit.top() == rf.rect.top());
        assert!((rfhit.width() - (FAN_FAR_W - FAN_TUCK_FAR)).abs() < 0.01);
        assert!(lfhit.right() <= lhit.left() && rfhit.left() >= rhit.right());
        // The whole fan, lean included, stays inside the deck zone kept for it.
        let active_final = egui::Rect::from_min_max(
            egui::pos2(deck.left() + FAN_ZONE, deck.top()),
            egui::pos2(deck.right() - SETTINGS_W - DECK_GAP - FAN_ZONE, deck.bottom()),
        );
        for slot in sliver_slots(deck, active_final, 5, 0) {
            let left_top = slot.rect.left() + slot.tilt.min(0.0);
            let right_top = slot.rect.right() + slot.tilt.max(0.0);
            assert!(left_top >= deck.left(), "fan stays inside the deck on the left");
            assert!(
                right_top <= deck.right() - SETTINGS_W - DECK_GAP,
                "fan stays inside the deck before Settings"
            );
        }
        // During a slide every blade of the fan moves by the same amount.
        let shifted = |slot: &SliverSlot| sliver_rect(slot, true, 1.0, 1.0);
        assert!((shifted(ln).left() - (ln.rect.left() - FAN_SLIDE_SHIFT)).abs() < 0.01);
        assert!((shifted(rn).left() - (rn.rect.left() - FAN_SLIDE_SHIFT)).abs() < 0.01);
        assert!((shifted(lf).left() - (lf.rect.left() - FAN_SLIDE_SHIFT)).abs() < 0.01);
        assert!((shifted(rf).left() - (rf.rect.left() - FAN_SLIDE_SHIFT)).abs() < 0.01);
        assert_eq!(sliver_rect(ln, false, 1.0, 1.0), ln.rect);
    }

    #[test]
    fn helper_texts() {
        assert_eq!(year_of(Some("Apr 19, 2011")).as_deref(), Some("2011"));
        assert_eq!(year_of(Some("2019-08-27")).as_deref(), Some("2019"));
        assert_eq!(year_of(Some("coming soon")), None);
        assert_eq!(year_of(None), None);
        assert_eq!(stars_text(0), "unrated");
        assert_eq!(stars_text(3), "★★★☆☆");
        assert_eq!(stars_text(5), "★★★★★");
        let m = Metadata { player_current: Some(12), rating_count: Some(99), ..Metadata::default() };
        assert_eq!(players_text(&m).as_deref(), Some("12 playing"));
        let m = Metadata { rating_count: Some(99), ..Metadata::default() };
        assert_eq!(players_text(&m).as_deref(), Some("99 IGDB ratings"));
        assert_eq!(players_text(&Metadata::default()), None);

        let entries = sample_entries();
        assert_eq!(
            all_genres(&entries),
            vec!["Adventure", "Puzzle", "Role-playing (RPG)", "Shooter"]
        );
        assert_eq!(
            all_publishers(&entries),
            vec!["505 Games", "Arkane Studios", "Valve"]
        );
        assert_eq!(detail_line(&entries[1]), "Steam · 2011 · Puzzle");
    }

    #[test]
    fn collection_view_shows_members_and_skips_hidden() {
        let entries = sample_entries();
        let mut st = state();
        let collection = Collection {
            id: 7,
            name: "Co-op night".into(),
            created_at: 1,
            game_count: 3,
            rules: None,
        };
        let mut members = HashMap::new();
        members.insert(1, vec![7]); // Control
        members.insert(2, vec![7]); // Portal 2
        members.insert(4, vec![7]); // Hidden Gem
        st.set_collections(vec![collection], members, Vec::new(), HashMap::new());
        st.select_collection(Some(7));
        assert!(st.is_collection_view());
        assert_eq!(st.current_view_label(), "Co-op night");
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Control", "Portal 2"],
            "hidden games stay out of a collection"
        );
        st.search = "portal".into();
        assert_eq!(titles(&entries, &visible_games(&entries, &st)), vec!["Portal 2"]);
        st.search.clear();
        st.select_collection(None);
        assert!(!st.is_collection_view());
        assert_eq!(st.current_view_label(), "All");

        // Deleting the open collection returns to the fixed All view.
        st.select_collection(Some(7));
        st.set_collections(Vec::new(), HashMap::new(), Vec::new(), HashMap::new());
        assert!(st.collection_id.is_none());
        assert_eq!(st.view, LibraryView::All);
    }

    #[test]
    fn shelves_follow_their_rules_and_saved_order() {
        let mut entries = sample_entries();
        entries[0].prefs.favorite = true; // Control
        entries[1].prefs.favorite = true; // Portal 2, 5 stars
        entries[1].game.launch_count = 2;
        entries[1].game.last_launched_at = Some(200);
        entries[2].prefs.interest = 4; // Arx Fatalis, 4 stars
        entries[2].game.launch_count = 1;
        entries[2].game.last_launched_at = Some(100);

        assert_eq!(
            titles(&entries, &shelf_games(&entries, "continue")),
            vec!["Portal 2", "Arx Fatalis"],
            "Continue playing is Recent first"
        );
        assert_eq!(
            titles(&entries, &shelf_games(&entries, "favorites")),
            vec!["Control", "Portal 2"]
        );
        assert_eq!(
            titles(&entries, &shelf_games(&entries, "top_rated")),
            vec!["Portal 2", "Arx Fatalis"],
            "interest 5 comes before 4"
        );
        assert_eq!(
            titles(&entries, &shelf_games(&entries, "unplayed")),
            vec!["Control", "Manual Game"],
            "no hidden games and no launched games"
        );
        assert!(shelf_games(&entries, "unknown").is_empty());

        let configured = vec![
            "unplayed".to_string(),
            "continue".to_string(),
            "unplayed".to_string(),
            "bogus".to_string(),
        ];
        assert_eq!(ordered_shelves(&configured), vec!["unplayed", "continue"]);
        assert_eq!(shelf_label("continue"), "Continue playing");
        assert_eq!(ordered_shelves(&[]), Vec::<&str>::new());
    }

    #[test]
    fn more_like_this_matches_genre_or_publisher_and_ranks_by_interest_then_title() {
        let mut entries = vec![
            entry(1, "Source", Source::Steam, false, 0, Some(meta(&["Action"], &["Valve"], None))),
            entry(2, "Low", Source::Steam, false, 2, Some(meta(&["Action"], &["Other"], None))),
            entry(3, "High B", Source::Gog, false, 5, Some(meta(&["Puzzle"], &["Valve"], None))),
            entry(4, "High A", Source::Epic, false, 5, Some(meta(&["Action"], &["Other"], None))),
            entry(5, "Unrelated", Source::Gog, false, 5, Some(meta(&["Racing"], &["X"], None))),
            entry(6, "Hidden", Source::Gog, true, 5, Some(meta(&["Action"], &["Valve"], None))),
        ];
        entries.push(entry(7, "No Meta", Source::Loose, false, 0, None));
        let related = more_like_this(&entries, 1);
        let names: Vec<&str> = related.iter().map(|&i| entries[i].game.title.as_str()).collect();
        assert_eq!(names, vec!["High A", "High B", "Low"]);
        // A game with no metadata has no suggestions.
        assert!(more_like_this(&entries, 7).is_empty());
    }

    #[test]
    fn play_next_keeps_order_and_removes_missing_games() {
        let entries = sample_entries();
        let existing: Vec<i64> = entries.iter().take(2).map(|e| e.game.id).collect();
        assert!(existing.len() >= 2);
        let queue = vec![existing[1], 9999, existing[0], existing[1]];
        let clean = clean_play_next(&queue, &entries);
        assert_eq!(clean, vec![existing[1], existing[0], existing[1]]);
        assert!(clean_play_next(&[9999], &entries).is_empty());
    }

    #[test]
    fn series_grouping_orders_groups_and_games() {
        let with_series = |series: Option<&str>, release: Option<&str>| -> Metadata {
            let mut m = meta(&[], &[], release);
            m.series = series.map(String::from);
            m
        };
        let entries = vec![
            entry(1, "Mass Effect 3", Source::Steam, false, 0, Some(with_series(Some("Mass Effect"), Some("2012-03-06")))),
            entry(2, "mass effect", Source::Gog, false, 0, Some(with_series(Some("mass effect"), Some("2008-05-28")))),
            entry(3, "Mass Effect 2", Source::Steam, false, 0, Some(with_series(Some("  Mass Effect  "), None))),
            entry(4, "Portal 2", Source::Steam, false, 0, Some(with_series(Some("Portal"), Some("2011-04-19")))),
            entry(5, "Zelda", Source::Loose, false, 0, Some(with_series(None, Some("2017-03-03")))),
            entry(6, "Alpha", Source::Loose, false, 0, None),
            entry(7, "Control", Source::Epic, false, 0, Some(with_series(None, Some("2019-08-27")))),
        ];
        let visible: Vec<usize> = (0..entries.len()).collect();
        let groups = group_by_series(&entries, &visible);
        let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, vec!["Mass Effect", "Portal", "No series"]);
        // Oldest first, missing date last, title breaks ties. Mixed case merges.
        assert_eq!(
            groups[0].indices,
            vec![1, 0, 2],
            "2008, 2012, then no date"
        );
        assert_eq!(groups[1].indices, vec![3]);
        assert_eq!(groups[2].indices, vec![4, 6, 5], "Zelda 2017, Control 2019, Alpha no date");
        assert!(any_series(&entries, &visible));
        assert!(group_by_series(&entries, &[]).is_empty());

        // Only games without a series: one group and no hint line.
        let no_series_visible = vec![4, 5, 6];
        let groups = group_by_series(&entries, &no_series_visible);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title, "No series");
        assert_eq!(groups[0].indices, vec![4, 6, 5]);
        assert!(!any_series(&entries, &no_series_visible));

        // Empty groups are never returned.
        let groups = group_by_series(&entries, &[3]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title, "Portal");

        // Row splitting for the tile grid.
        let rows = row_slices(&[1, 2, 3, 4, 5], 2);
        assert_eq!(rows, vec![&[1, 2][..], &[3, 4][..], &[5][..]]);
        assert!(row_slices(&[], 3).is_empty());
    }

    #[test]
    fn smart_collection_matches_rules_and_counts() {
        let mut entries = sample_entries();
        entries[2].prefs.interest = 4; // Arx Fatalis: GOG, 4 stars, unplayed
        entries[1].game.launch_count = 5; // Portal 2: Steam, played
        entries[3].prefs.interest = 5; // Hidden Gem: GOG, hidden
        entries[3].prefs.status = GameStatus::Finished;
        let mut st = state();
        st.tags = vec![Tag { id: 1, name: "RPG".into(), game_count: 2 }];
        let mut game_tags = HashMap::new();
        game_tags.insert(3, vec![1]);
        game_tags.insert(4, vec![1]);

        let rules = GameFilter {
            sources: vec![Source::Gog],
            played: PlayedFilter::Unplayed,
            rating: RatingFilter::AtLeast(4),
            tags: vec!["rpg".into()],
            ..GameFilter::default()
        };
        let smart = Collection {
            id: 9,
            name: "GOG picks".into(),
            created_at: 1,
            game_count: 0,
            rules: Some(rules.clone()),
        };
        st.set_collections(vec![smart], HashMap::new(), st.tags.clone(), game_tags);
        st.select_collection(Some(9));
        assert_eq!(
            titles(&entries, &visible_games(&entries, &st)),
            vec!["Arx Fatalis"],
            "smart collection matches rules and skips hidden games"
        );
        assert_eq!(
            smart_collection_count(&entries, &rules, &st.tags, &st.game_tags),
            1
        );
        // Search still works on top of the rules.
        st.search = "portal".into();
        assert!(visible_games(&entries, &st).is_empty());
        st.search.clear();

        // An inactive rule matches no games, even in the view.
        let empty = GameFilter::default();
        assert!(!smart_matches(&entries[2], &empty, &["RPG".into()]));
        assert_eq!(
            smart_collection_count(&entries, &empty, &st.tags, &st.game_tags),
            0
        );
        let smart = st.collections[0].clone();
        let mut inactive = smart;
        inactive.rules = Some(GameFilter::default());
        st.set_collections(vec![inactive], HashMap::new(), st.tags.clone(), st.game_tags.clone());
        assert!(visible_games(&entries, &st).is_empty());
    }

    #[test]
    fn bulk_select_marks_toggle_and_clear() {
        let mut st = state();
        assert!(!st.select_mode);
        assert_eq!(select_label(0), "0 selected");
        assert_eq!(select_label(3), "3 selected");

        st.enter_select(1);
        assert!(st.select_mode);
        assert_eq!(st.selected.iter().copied().collect::<Vec<_>>(), vec![1]);
        st.toggle_selected(2);
        st.toggle_selected(5);
        assert_eq!(st.selected.len(), 3);
        st.toggle_selected(2);
        assert!(!st.selected.contains(&2));
        assert_eq!(select_label(st.selected.len()), "2 selected");

        // Marks for hidden games are dropped; select mode stays while any
        // marked game remains.
        st.prune_selected(&[1]);
        assert!(st.select_mode);
        assert_eq!(st.selected.iter().copied().collect::<Vec<_>>(), vec![5]);
        st.prune_selected(&[5]);
        assert!(!st.select_mode);
        assert!(st.selected.is_empty());

        // Cancel leaves select mode and clears marks.
        st.enter_select(2);
        st.toggle_selected(3);
        st.exit_select();
        assert!(!st.select_mode);
        assert!(st.selected.is_empty());
    }
}
