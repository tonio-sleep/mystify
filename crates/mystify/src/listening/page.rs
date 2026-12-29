use super::{picture::Picture, *};
use crate::menus::Menu;
use crate::model::Page as AppPage;
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BinaryHeap},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Period {
    Today,
    #[default]
    Week,
    Month,
    Year(i64),
    AllTime,
}

impl Period {
    fn days(self, today: i64) -> std::ops::Range<i64> {
        let (year, month, _) = civil_from_days(today);
        match self {
            Self::Today => today..today + 1,
            Self::Week => today - weekday(today)..today + 1,
            Self::Month => days_from_civil(year, month, 1)..today + 1,
            Self::Year(y) => days_from_civil(y, 1, 1)..days_from_civil(y + 1, 1, 1),
            Self::AllTime => i64::MIN..i64::MAX,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum TimelineFilter {
    #[default]
    All,
    Played,
    Skipped,
}

// Monday = 0. The Unix epoch was a Thursday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

fn date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    i18n::numeric_date(Some(y), m as u32, d as u32)
}

fn iso_date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn day_heading(day: i64, today: i64) -> String {
    if day == today {
        tr("Today").into()
    } else if day == today - 1 {
        tr("Yesterday").into()
    } else {
        date(day)
    }
}

fn duration(ms: u64) -> String {
    if ms < 60_000 {
        format_ms(ms)
    } else {
        format_duration_long(ms)
    }
}

#[derive(Clone, Debug)]
struct RankedItem {
    uri: String,
    title: String,
    subtitle: String,
    art: String,
    count: u64,
    heard_ms: u64,
    track: Option<Track>,
}

struct HeapEntry(Reverse<u64>, String, RankedItem);

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 && self.1 == other.1
    }
}
impl Eq for HeapEntry {}
impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0).then_with(|| self.1.cmp(&other.1))
    }
}

#[derive(Default)]
struct Stats {
    heard: u64,
    plays: u64,
    skips: u64,
    unique_artists: usize,
    unique_songs: usize,
    days: BTreeMap<i64, u64>,
    hourly_ms: [u64; 24],
    current_streak: u64,
    longest_streak: u64,
    songs: Vec<RankedItem>,
    artists: Vec<RankedItem>,
    playlists: Vec<RankedItem>,
    skipped: Vec<RankedItem>,
}

/// Returns `(current_streak_days, longest_streak_days)` from a map of active listening days.
fn compute_streaks(days: &BTreeMap<i64, u64>, today: i64) -> (u64, u64) {
    let mut longest = 0u64;
    let mut run = 0u64;
    let mut prev: Option<i64> = None;
    for (&day, &ms) in days {
        if ms == 0 {
            continue;
        }
        if prev == Some(day - 1) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        prev = Some(day);
    }
    let anchor = if days.get(&today).copied().unwrap_or(0) > 0 {
        Some(today)
    } else if days.get(&(today - 1)).copied().unwrap_or(0) > 0 {
        Some(today - 1)
    } else {
        None
    };
    let mut current = 0u64;
    if let Some(mut cursor) = anchor {
        while days.get(&cursor).copied().unwrap_or(0) > 0 {
            current += 1;
            cursor -= 1;
        }
    }
    (current, longest)
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

fn export_history_csv(plays: &VecDeque<Play>) -> String {
    let mut out = String::from("date,time,title,artists,source,heard_ms,duration_ms,skipped,uri\n");
    for p in plays {
        let day = iso_date(p.day);
        let time = format!("{:02}:{:02}", p.minute / 60, p.minute % 60);
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            day,
            time,
            csv_escape(&p.title),
            csv_escape(&p.artist_names()),
            csv_escape(&p.source),
            p.heard_ms,
            p.duration_ms,
            p.skipped,
            csv_escape(&p.uri),
        ));
    }
    out
}

fn export_history_json(plays: &VecDeque<Play>) -> Result<String, String> {
    serde_json::to_string_pretty(plays).map_err(|e| e.to_string())
}

impl Jobs {
    pub fn export_history(&self, content: String, ext: &'static str) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let result = (|| -> Result<std::path::PathBuf, String> {
                let folder = offline::default_download_dir();
                std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                let stamp = iso_date(local_time().0);
                let path = folder.join(format!("Mystify-Listening-History-{stamp}.{ext}"));
                std::fs::write(&path, content).map_err(|e| e.to_string())?;
                Ok(path)
            })();
            j.send(Event::HistoryExported(result.map_err(|error| {
                eprintln!("history export: {error}");
                tr("Couldn't export listening history. Check disk space and permissions.")
            })));
        });
    }
}

impl Desk {
    pub(crate) fn history_exported(&mut self, ctx: &mut Context, result: Result<std::path::PathBuf, &'static str>) {
        match result {
            Ok(path) => {
                ctx.toast(Some(Icon::Check), tr("Listening history exported to Downloads"));
                css::open_folder(&path);
            }
            Err(message) => ctx.toast(Some(Icon::Warning), message),
        }
    }
}

fn rank_items<K>(items: HashMap<K, RankedItem>) -> Vec<RankedItem> {
    // The worst of the five retained results is at the top of the heap. Counts
    // descend, with alphabetical titles breaking ties even at the cutoff.
    let mut top = BinaryHeap::with_capacity(5);
    for item in items.into_values() {
        let entry = HeapEntry(Reverse(item.count), item.title.clone(), item);
        if top.len() < 5 {
            top.push(entry);
        } else if let Some(mut last) = top.peek_mut() {
            if entry < *last {
                *last = entry;
            }
        }
    }
    top.into_sorted_vec().into_iter().map(|HeapEntry(_, _, item)| item).collect()
}

impl Stats {
    fn peak_hour(&self) -> Option<usize> {
        self.hourly_ms
            .iter()
            .enumerate()
            .filter(|(_, &ms)| ms > 0)
            .max_by_key(|(_, &ms)| ms)
            .map(|(h, _)| h)
    }

    fn completion_pct(&self) -> Option<u64> {
        let total = self.plays + self.skips;
        (total > 0).then(|| (self.plays * 100 + total / 2) / total)
    }

    fn build(log: &VecDeque<Play>, period: Period, today: i64) -> Self {
        let range = period.days(today);
        let mut stats = Self::default();
        let mut songs: HashMap<&str, RankedItem> = HashMap::new();
        let mut artists: HashMap<&str, RankedItem> = HashMap::new();
        let mut playlists: HashMap<&str, RankedItem> = HashMap::new();
        let mut skipped: HashMap<&str, RankedItem> = HashMap::new();
        for p in log.iter().rev() {
            *stats.days.entry(p.day).or_default() += p.heard_ms;
            if !range.contains(&p.day) {
                continue;
            }
            stats.heard += p.heard_ms;
            let hour = ((p.minute / 60) as usize).min(23);
            stats.hourly_ms[hour] += p.heard_ms;
            let make_song = || RankedItem {
                uri: p.uri.clone(),
                title: p.title.clone(),
                subtitle: p.artist_names(),
                art: p.art.clone(),
                count: 0,
                heard_ms: 0,
                track: Some(p.track()),
            };
            if p.skipped {
                stats.skips += 1;
                let entry = skipped.entry(p.uri.as_str()).or_insert_with(make_song);
                entry.count += 1;
                entry.heard_ms += p.heard_ms;
                if entry.art.is_empty() && !p.art.is_empty() {
                    entry.art = p.art.clone();
                }
            } else {
                stats.plays += 1;
                let entry = songs.entry(p.uri.as_str()).or_insert_with(make_song);
                entry.count += 1;
                entry.heard_ms += p.heard_ms;
                if entry.art.is_empty() && !p.art.is_empty() {
                    entry.art = p.art.clone();
                }
                for artist in &p.artists {
                    let key = if artist.uri.is_empty() {
                        artist.name.as_str()
                    } else {
                        artist.uri.as_str()
                    };
                    let ae = artists.entry(key).or_insert_with(|| RankedItem {
                        uri: artist.uri.clone(),
                        title: artist.name.clone(),
                        subtitle: String::new(),
                        art: String::new(),
                        count: 0,
                        heard_ms: 0,
                        track: None,
                    });
                    ae.count += 1;
                    ae.heard_ms += p.heard_ms;
                }
                if let Some(uri) = &p.playlist {
                    let pe = playlists.entry(uri.as_str()).or_insert_with(|| RankedItem {
                        uri: uri.clone(),
                        title: p.source.clone(),
                        subtitle: String::new(),
                        art: String::new(),
                        count: 0,
                        heard_ms: 0,
                        track: None,
                    });
                    pe.count += 1;
                    pe.heard_ms += p.heard_ms;
                }
            }
        }
        let (current_streak, longest_streak) = compute_streaks(&stats.days, today);
        stats.current_streak = current_streak;
        stats.longest_streak = longest_streak;
        stats.unique_songs = songs.len();
        stats.unique_artists = artists.len();
        stats.songs = rank_items(songs);
        stats.artists = rank_items(artists);
        stats.playlists = rank_items(playlists);
        stats.skipped = rank_items(skipped);
        stats
    }

    fn picture(&self, period: Period, today: i64) -> Picture {
        let days = period.days(today);
        let (first, last) = (days.start, (days.end - 1).min(today));
        let (title, dates) = match period {
            Period::Today => (tr("Today").into(), date(today)),
            Period::Week => (tr("This week").into(), format!("{} – {}", date(first), date(last))),
            Period::Month => (tr("This month").into(), format!("{} – {}", date(first), date(last))),
            Period::Year(y) => (y.to_string(), tr("Year recap").into()),
            Period::AllTime => {
                let first_day = self.days.first_key_value().map_or(today, |(&d, _)| d);
                (tr("All time").into(), format!("{} – {}", date(first_day), date(today)))
            }
        };
        Picture {
            title,
            dates,
            numbers: [
                (tr("Listening time").into(), duration(self.heard)),
                (tr("Plays").into(), format_count(self.plays)),
            ],
            artists: self.artists.iter().map(|a| a.title.clone()).collect(),
            songs: self
                .songs
                .iter()
                .map(|s| (s.title.clone(), s.subtitle.clone()))
                .collect(),
            accent: accent_color(),
        }
    }
}

/// No index is needed in the default newest-first view. For an active filter,
/// keep stable row numbers so evicting the oldest play never renumbers the rest.
struct Matches {
    needle: String,
    day: Option<i64>,
    filter: TimelineFilter,
    first: usize,
    rows: VecDeque<usize>,
}

impl Matches {
    fn accepts(
        p: &Play,
        day: Option<i64>,
        filter: TimelineFilter,
        needle: &str,
        scratch: &mut String,
    ) -> bool {
        if day.is_some_and(|d| d != p.day) {
            return false;
        }
        match filter {
            TimelineFilter::All => {}
            TimelineFilter::Played if p.skipped => return false,
            TimelineFilter::Skipped if !p.skipped => return false,
            _ => {}
        }
        let mut contains = |s: &str| {
            if !s.is_ascii() {
                return s.to_lowercase().contains(needle);
            }
            // Reuse one buffer across the scan. Unicode keeps the original case
            // conversion, including lowercase mappings that expand a character.
            scratch.clear();
            scratch.push_str(s);
            scratch.make_ascii_lowercase();
            scratch.contains(needle)
        };
        needle.is_empty()
            || contains(&p.title)
            || contains(&p.source)
            || p.artists.iter().any(|a| contains(&a.name))
    }

    fn index(&self, newest_first: usize) -> usize {
        self.rows[self.rows.len() - 1 - newest_first] - self.first
    }
}

#[derive(Clone, Copy)]
enum TimelineEntry {
    DayHeader { day: i64, count: usize, heard_ms: u64 },
    Play(usize),
}

struct TimelineLayout {
    rows: Vec<(f32, TimelineEntry)>,
    total_height: f32,
    total_plays: usize,
    total_heard_ms: u64,
}

const DAY_HEADER_H: f32 = 38.;
const PLAY_ROW_H: f32 = 62.;
const ROW_GAP: f32 = 4.;
const RANK_ROW_H: f32 = 56.;
const CARD_PAD: f32 = 14.;
const CARD_HEAD_H: f32 = 34.;

impl TimelineLayout {
    fn build(log: &VecDeque<Play>, matches: Option<&Matches>) -> Self {
        let count = matches.map_or(log.len(), |hits| hits.rows.len());
        let mut rows: Vec<(f32, TimelineEntry)> = Vec::with_capacity(count + count.min(32));
        let mut y = 0.;
        let mut total_heard_ms = 0u64;
        let mut current_day: Option<i64> = None;
        let mut header_pos = 0usize;
        let mut day_count = 0usize;
        let mut day_heard = 0u64;
        for n in 0..count {
            let idx = matches.map_or(count - 1 - n, |hits| hits.index(n));
            let p = &log[idx];
            if current_day != Some(p.day) {
                if let Some(prev_day) = current_day {
                    rows[header_pos].1 = TimelineEntry::DayHeader {
                        day: prev_day,
                        count: day_count,
                        heard_ms: day_heard,
                    };
                    y += 8.;
                }
                current_day = Some(p.day);
                header_pos = rows.len();
                day_count = 0;
                day_heard = 0;
                rows.push((
                    y,
                    TimelineEntry::DayHeader {
                        day: p.day,
                        count: 0,
                        heard_ms: 0,
                    },
                ));
                y += DAY_HEADER_H;
            }
            day_count += 1;
            day_heard += p.heard_ms;
            total_heard_ms += p.heard_ms;
            rows.push((y, TimelineEntry::Play(idx)));
            y += PLAY_ROW_H + ROW_GAP;
        }
        if let Some(prev_day) = current_day {
            rows[header_pos].1 = TimelineEntry::DayHeader {
                day: prev_day,
                count: day_count,
                heard_ms: day_heard,
            };
        }
        Self {
            rows,
            total_height: y,
            total_plays: count,
            total_heard_ms,
        }
    }
}

#[derive(Default)]
pub(super) struct Page {
    stats_tab: bool,
    period: Period,
    calendar: Option<i64>,
    stats: Option<(i64, Period, Arc<Stats>)>,
    search: String,
    day: Option<i64>,
    filter: TimelineFilter,
    matches: Option<Matches>,
    timeline_rows: Option<TimelineLayout>,
}

impl Page {
    pub(super) fn progress(&mut self, day: i64, delta: u64, active_idx: usize) {
        if let Some((today, period, stats)) = &mut self.stats {
            let s = Arc::make_mut(stats);
            *s.days.entry(day).or_default() += delta;
            if period.days(*today).contains(&day) {
                s.heard += delta;
            }
        }
        let matches_active = match &self.matches {
            None => true,
            Some(hits) => hits.rows.back() == Some(&(hits.first + active_idx)),
        };
        if !matches_active {
            return;
        }
        if let Some(layout) = &mut self.timeline_rows {
            layout.total_heard_ms += delta;
            if let Some((_, TimelineEntry::DayHeader { heard_ms, .. })) = layout
                .rows
                .iter_mut()
                .find(|(_, e)| matches!(e, TimelineEntry::DayHeader { day: d, .. } if *d == day))
            {
                *heard_ms += delta;
            }
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.matches = None;
        self.stats = None;
        self.timeline_rows = None;
    }

    pub(super) fn invalidate_stats(&mut self) {
        self.stats = None;
    }

    pub(super) fn appended(&mut self, log: &VecDeque<Play>, evicted: bool) {
        self.invalidate_stats();
        self.timeline_rows = None;
        let Some(hits) = &mut self.matches else {
            return;
        };
        if evicted {
            if hits.rows.front() == Some(&hits.first) {
                hits.rows.pop_front();
            }
            hits.first += 1;
        }
        if let Some(p) = log.back() {
            if Matches::accepts(p, hits.day, hits.filter, &hits.needle, &mut String::new()) {
                hits.rows.push_back(hits.first + log.len() - 1);
            }
        }
    }

    fn filter(&mut self, log: &VecDeque<Play>) {
        let needle = self.search.trim().to_lowercase();
        if needle.is_empty() && self.day.is_none() && self.filter == TimelineFilter::All {
            self.matches = None;
            self.timeline_rows = None;
            return;
        }
        let day = self.day;
        let filter = self.filter;
        let mut scratch = String::new();
        let mut accepts = |p: &Play| Matches::accepts(p, day, filter, &needle, &mut scratch);
        if let Some(hits) = &mut self.matches {
            if hits.day == day && hits.filter == filter && needle.contains(&hits.needle) {
                // Extending a query cannot bring back any previous non-matches.
                if hits.needle != needle {
                    hits.rows.retain(|&i| accepts(&log[i - hits.first]));
                    hits.needle = needle;
                    self.timeline_rows = None;
                }
                return;
            }
        }
        let rows = log
            .iter()
            .enumerate()
            .filter_map(|(i, p)| accepts(p).then_some(i))
            .collect();
        self.matches = Some(Matches {
            needle,
            day,
            filter,
            first: 0,
            rows,
        });
        self.timeline_rows = None;
    }

    fn ensure_layout(&mut self, log: &VecDeque<Play>) -> &TimelineLayout {
        if self.timeline_rows.is_none() {
            self.timeline_rows = Some(TimelineLayout::build(log, self.matches.as_ref()));
        }
        self.timeline_rows.as_ref().unwrap()
    }
}

impl Clone for Stats {
    fn clone(&self) -> Self {
        Self {
            heard: self.heard,
            plays: self.plays,
            skips: self.skips,
            unique_artists: self.unique_artists,
            unique_songs: self.unique_songs,
            days: self.days.clone(),
            hourly_ms: self.hourly_ms,
            current_streak: self.current_streak,
            longest_streak: self.longest_streak,
            songs: self.songs.clone(),
            artists: self.artists.clone(),
            playlists: self.playlists.clone(),
            skipped: self.skipped.clone(),
        }
    }
}

fn card_frame(ui: &mut Ui, a: Rect, radius: f32) {
    let mut p = ui.painter();
    p.fill(a, radius, tone(0.03));
    p.stroke(a, radius, 1., tone(0.10));
}

fn card_height(count: usize) -> f32 {
    CARD_PAD * 2. + CARD_HEAD_H + count as f32 * RANK_ROW_H
}

fn arrows(ui: &mut Ui, id: &str, label: &str, prev: bool, next: bool) -> i64 {
    let a = row(ui, 34.);
    center(ui, a, label, 16., Weight::Bold, text_color());
    if prev && icon(ui, (id, -1), sub(a, 0., 0., 34., 34.), Icon::ChevronLeft, tr("Previous"), false) {
        return -1;
    }
    if next && icon(ui, (id, 1), sub(a, a.width() - 34., 0., 34., 34.), Icon::ChevronRight, tr("Next"), false) {
        return 1;
    }
    0
}

#[derive(Clone, Copy)]
enum RankKind {
    Artist,
    Song,
    Playlist,
    Skipped,
}

impl Desk {
    /// Looks up artwork without network I/O from inline play URLs, the history
    /// art cache, or existing in-memory app caches; queues missing Spotify URIs
    /// for a single batched background fetch.
    fn resolve_history_art(
        &mut self,
        uri: &str,
        inline_url: &str,
        now: f64,
        missing: &mut Vec<String>,
    ) -> ImageSet {
        if !inline_url.is_empty() {
            return image_set_from_url(inline_url);
        }
        if uri.is_empty() {
            return ImageSet::default();
        }
        if uri == LIKED || uri == mystify_core::catalog::COLLECTION_TRACKS_URI {
            return mystify_core::catalog::liked_songs_art();
        }
        if let Some(art) = self.v.listening.art_cache.get(uri) {
            return art.clone();
        }
        let found = if uri.starts_with("spotify:track:") {
            self.local
                .now_playing
                .as_ref()
                .filter(|t| t.uri == uri && !t.art.sources.is_empty())
                .map(|t| t.art.clone())
                .or_else(|| {
                    self.jobs
                        .tracks
                        .lock()
                        .ok()
                        .and_then(|map| map.get(uri).filter(|t| !t.art.sources.is_empty()).map(|t| t.art.clone()))
                })
                .or_else(|| {
                    self.extra
                        .played
                        .iter()
                        .find(|p| p.uri == uri && !p.art.sources.is_empty())
                        .map(|p| p.art.clone())
                })
        } else if uri.starts_with("spotify:playlist:") {
            self.pages
                .get(&Route::item(uri))
                .and_then(|p| match p.as_ref() {
                    AppPage::List(pl) if !pl.art.sources.is_empty() => Some(pl.art.clone()),
                    _ => None,
                })
                .or_else(|| {
                    self.pages.get(&Route::Library(String::new())).and_then(|p| match p.as_ref() {
                        AppPage::Library(lib) => lib
                            .items
                            .iter()
                            .find(|i| i.uri == uri && !i.art.sources.is_empty())
                            .map(|i| i.art.clone()),
                        _ => None,
                    })
                })
        } else if uri.starts_with("spotify:artist:") {
            self.pages
                .get(&Route::item(uri))
                .and_then(|p| match p.as_ref() {
                    AppPage::Artist(a) if !a.art.sources.is_empty() => Some(a.art.clone()),
                    _ => None,
                })
                .or_else(|| {
                    self.pages.get(&Route::Library(String::new())).and_then(|p| match p.as_ref() {
                        AppPage::Library(lib) => lib
                            .items
                            .iter()
                            .find(|i| i.uri == uri && !i.art.sources.is_empty())
                            .map(|i| i.art.clone()),
                        _ => None,
                    })
                })
                .or_else(|| {
                    self.favorite_artists()
                        .iter()
                        .find(|c| c.uri == uri && !c.art.sources.is_empty())
                        .map(|c| c.art.clone())
                })
                .or_else(|| {
                    self.pages.get(&Route::home()).and_then(|p| match p.as_ref() {
                        AppPage::Home(home) => home
                            .sections
                            .iter()
                            .flat_map(|s| s.cards.iter())
                            .find(|c| c.uri == uri && !c.art.sources.is_empty())
                            .map(|c| c.art.clone()),
                        _ => None,
                    })
                })
        } else {
            None
        };
        if let Some(art) = found {
            self.v.listening.insert_art(uri.to_owned(), art.clone());
            return art;
        }
        let fetchable = uri.starts_with("spotify:track:")
            || uri.starts_with("spotify:artist:")
            || uri.starts_with("spotify:playlist:");
        let waiting = self
            .v
            .listening
            .art_requested
            .get(uri)
            .is_some_and(|&until| now < until);
        if fetchable
            && !waiting
            && missing.len() < 25
            && !missing.iter().any(|u| u == uri)
        {
            missing.push(uri.to_owned());
        }
        ImageSet::default()
    }

    fn render_ranked_card(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        title: &str,
        glyph: Icon,
        kind: RankKind,
        entries: &[RankedItem],
        missing: &mut Vec<String>,
    ) {
        card_frame(ui, area, 16.);
        let inner = area.shrink(CARD_PAD);
        let head = sub(inner, 0., 0., inner.width(), 24.);
        ui.painter().icon(vec2(head.left() + 10., head.center().y), 16., glyph, accent_color());
        text(ui, sub(head, 28., 0., head.width() - 28., 24.), title, 15.5, Weight::Bold, text_color());
        let max_count = entries.iter().map(|e| e.count).max().unwrap_or(1).max(1) as f32;
        let round = matches!(kind, RankKind::Artist);
        let fallback = match kind {
            RankKind::Artist => Icon::User,
            RankKind::Playlist => Icon::Heart,
            RankKind::Song | RankKind::Skipped => Icon::Music,
        };
        for (i, item) in entries.iter().enumerate() {
            let row_rect = sub(inner, 0., CARD_HEAD_H + i as f32 * RANK_ROW_H, inner.width(), RANK_ROW_H - 4.);
            let interactive = match kind {
                RankKind::Artist => item.uri.starts_with("spotify:artist:"),
                RankKind::Playlist => !item.uri.is_empty(),
                RankKind::Song | RankKind::Skipped => item.track.is_some(),
            };
            let (r, h) = if interactive {
                let verb = match kind {
                    RankKind::Artist | RankKind::Playlist => tr("Open"),
                    RankKind::Song | RankKind::Skipped => tr("Play once"),
                };
                let label = format!("{verb} · {}", item.title);
                let (resp, hover) = hit(ui, ("history-rank", title, &item.uri, i), row_rect, &label);
                (Some(resp), hover)
            } else {
                (None, 0.)
            };
            if h > 0.01 {
                ui.painter().fill(row_rect, 10., tone(0.065 * h));
            }
            let rank_color = if i == 0 { accent_color() } else { muted_color() };
            center(ui, sub(row_rect, 0., 0., 24., row_rect.height()), &(i + 1).to_string(), 13.5, Weight::Bold, rank_color);

            let art_rect = sub(row_rect, 28., (row_rect.height() - 40.) * 0.5, 40., 40.);
            let art = self.resolve_history_art(&item.uri, &item.art, ui.ctx.time, missing);
            self.cover(ui, art_rect, &art, round, fallback);
            if matches!(kind, RankKind::Song | RankKind::Skipped) && h > 0.01 {
                ui.painter().fill(art_rect, 8., Color::black(0.45 * h));
                ui.painter().icon(art_rect.center(), 18., Icon::Play, WHITE.fade(h));
            }

            let text_x = 78.;
            let count_w = 54.;
            let text_w = (row_rect.width() - text_x - count_w - 8.).max(20.);
            text(ui, sub(row_rect, text_x, 7., text_w, 20.), &item.title, 14., Weight::Semibold, text_color());
            let sub_text = match kind {
                RankKind::Artist | RankKind::Playlist => duration(item.heard_ms),
                RankKind::Song | RankKind::Skipped => {
                    if item.subtitle.is_empty() {
                        duration(item.heard_ms)
                    } else {
                        item.subtitle.clone()
                    }
                }
            };
            text(ui, sub(row_rect, text_x, 26., text_w, 16.), &sub_text, 12., Weight::Regular, muted_color());

            // Subtle proportional bar along the bottom of the text column.
            let bar_y = row_rect.bottom() - 6.;
            let frac = (item.count as f32 / max_count).clamp(0.06, 1.);
            ui.painter().fill(rect(row_rect.left() + text_x, bar_y, text_w, 3.), Corner::Capsule, tone(0.08));
            ui.painter().fill(
                rect(row_rect.left() + text_x, bar_y, text_w * frac, 3.),
                Corner::Capsule,
                accent_color().fade(if matches!(kind, RankKind::Skipped) { 0.45 } else { 0.72 }),
            );

            let count_text = format_count(item.count);
            right(ui, sub(row_rect, row_rect.width() - count_w - 4., 10., count_w, 20.), &count_text, 13.5, Weight::Semibold, text_color());
            let unit = if matches!(kind, RankKind::Skipped) {
                tr("skips")
            } else {
                tr("plays")
            };
            right(ui, sub(row_rect, row_rect.width() - count_w - 4., 27., count_w, 16.), unit, 11., Weight::Regular, muted_color());

            if let Some(t) = &item.track {
                let mut track = t.clone();
                if track.art.sources.is_empty() {
                    track.art = art.clone();
                }
                if let Some(resp) = &r {
                    if resp.rect.intersects(&ui.clip) {
                        self.v.right_targets.push((resp.rect, Menu::track(track.clone(), None)));
                    }
                    if resp.clicked() {
                        self.play_once(ui.ctx, &track);
                    } else if resp.secondary_clicked {
                        self.popup(ui.ctx, Menu::track(track, None));
                    }
                }
            } else if r.as_ref().is_some_and(|resp| resp.clicked()) && interactive {
                self.go(Route::item(&item.uri));
            }
        }
    }

    fn render_timeline(&mut self, ui: &mut Ui, missing: &mut Vec<String>) {
        let w = ui.available_width();
        let today = local_time().0;
        let active_day = self.v.listening.page.day;

        // Filter & summary card.
        let card_h = if active_day.is_some() { 138. } else { 96. };
        let card_rect = row(ui, card_h);
        card_frame(ui, card_rect, 14.);
        let inner = card_rect.shrink(12.);
        let hint = tr("Find a song, artist or source");
        let mut changed = false;
        ui.in_rect("history-filter-card", inner, |ui| {
            let log = &mut self.v.listening;
            let r = ui.add(TextEdit::new(&mut log.page.search).search().hint(hint).width(inner.width()));
            self.v.editing |= r.focused;
            ui.ctx.access_label(r.id, hint);
            changed |= r.changed();
            ui.space(6.);
            let row_rect = row(ui, 30.);
            let mut x = 0.;
            for (f, label) in [
                (TimelineFilter::All, tr("All")),
                (TimelineFilter::Played, tr("Played")),
                (TimelineFilter::Skipped, tr("Skipped")),
            ] {
                let cw = ui.ctx.measure(label, 12.5, Weight::Semibold).x + 26.;
                if chip(ui, ("history-filter", label), sub(row_rect, x, 0., cw, 28.), label, 12.5, log.page.filter == f) {
                    if log.page.filter != f {
                        log.page.filter = f;
                        changed = true;
                    }
                }
                x += cw + 6.;
            }
            if changed
                || (log.page.matches.is_none()
                    && (log.page.day.is_some()
                        || !log.page.search.trim().is_empty()
                        || log.page.filter != TimelineFilter::All))
            {
                log.page.filter(&log.plays);
            }
            let layout = log.page.ensure_layout(&log.plays);
            let summary_text = format!(
                "{} {} · {}",
                format_count(layout.total_plays as u64),
                tr("plays"),
                duration(layout.total_heard_ms),
            );
            if row_rect.width() - x >= 110. {
                right(ui, sub(row_rect, x, 0., row_rect.width() - x, 28.), &summary_text, 12.5, Weight::Medium, muted_color());
            }
            if let Some(day) = log.page.day {
                ui.space(6.);
                let day_label = format!("{} · {}", tr("Day"), date(day));
                if action(ui, &day_label, Icon::Close, false) {
                    log.page.day = None;
                    log.page.filter(&log.plays);
                }
            }
        });

        // Snapshot only the rows visible inside the current clip rect.
        let total_height = {
            let log = &mut self.v.listening;
            log.page.ensure_layout(&log.plays).total_height
        };
        let total_plays = {
            let log = &self.v.listening;
            log.page.timeline_rows.as_ref().map_or(0, |l| l.total_plays)
        };
        if total_plays == 0 {
            ui.space(8.);
            para(ui, tr("No matching plays. Try another song, artist or source."));
            return;
        }
        ui.space(8.);
        let list_rect = row(ui, total_height);
        let clip_top = (ui.clip.top() - list_rect.top() - 80.).max(0.);
        let clip_bot = (ui.clip.bottom() - list_rect.top() + 80.).max(0.);

        enum DrawItem {
            Header { y: f32, day: i64, count: usize, heard_ms: u64 },
            Row { y: f32, play: Play },
        }
        let visible: Vec<DrawItem> = {
            let log = &self.v.listening;
            let layout = log.page.timeline_rows.as_ref().unwrap();
            let start = layout.rows.partition_point(|(y, _)| *y + PLAY_ROW_H < clip_top);
            let mut out = Vec::new();
            for &(y, entry) in &layout.rows[start..] {
                if y > clip_bot {
                    break;
                }
                match entry {
                    TimelineEntry::DayHeader { day, count, heard_ms } => {
                        out.push(DrawItem::Header { y, day, count, heard_ms });
                    }
                    TimelineEntry::Play(idx) => {
                        if let Some(p) = log.plays.get(idx) {
                            out.push(DrawItem::Row { y, play: p.clone() });
                        }
                    }
                }
            }
            out
        };

        for item in visible {
            match item {
                DrawItem::Header { y, day, count, heard_ms } => {
                    let a = sub(list_rect, 0., y, w, DAY_HEADER_H);
                    ui.painter().fill(Rect::from_center_size(vec2(a.left() + 8., a.center().y), Vec2::splat(7.)), Corner::Capsule, accent_color());
                    text(ui, sub(a, 20., 0., w * 0.5, DAY_HEADER_H), &day_heading(day, today), 14., Weight::Bold, text_color());
                    let meta = format!("{} {} · {}", format_count(count as u64), tr("plays"), duration(heard_ms));
                    right(ui, sub(a, w * 0.45, 0., w * 0.55 - 4., DAY_HEADER_H), &meta, 12.5, Weight::Medium, muted_color());
                    ui.painter().fill(rect(a.left(), a.bottom() - 3., a.width(), 1.), 0., tone(0.08));
                }
                DrawItem::Row { y, play: p } => {
                    let a = sub(list_rect, 0., y, w, PLAY_ROW_H);
                    let time = format!("{:02}:{:02}", p.minute / 60, p.minute % 60);
                    let artists = p.artist_names();
                    let detail = if artists.is_empty() {
                        p.source.clone()
                    } else {
                        format!("{artists} · {}", p.source)
                    };
                    let day_text = date(p.day);
                    let label = format!("{} · {} · {detail} · {day_text} {time}", tr("Play once"), p.title);
                    let (r, h) = hit(ui, ("history-song", p.started_ms), a, &label);
                    if r.hovered {
                        tooltip(ui.ctx, r.id, a, &label);
                    }
                    ui.painter().fill(a, 10., tone(0.025 + 0.065 * h));

                    let art_rect = sub(a, 10., 10., 42., 42.);
                    let art = self.resolve_history_art(&p.uri, &p.art, ui.ctx.time, missing);
                    self.cover(ui, art_rect, &art, false, Icon::Music);
                    if h > 0.01 {
                        ui.painter().fill(art_rect, 8., Color::black(0.45 * h));
                        ui.painter().icon(art_rect.center(), 18., Icon::Play, WHITE.fade(h));
                    }

                    let text_x = 62.;
                    let right_w = 88.;
                    let room = (w - text_x - right_w).max(20.);
                    text(ui, sub(a, text_x, 10., room, 21.), &p.title, 14.5, Weight::Semibold, text_color());
                    let mut sub_x = text_x;
                    if p.explicit {
                        sub_x += explicit_badge(ui, sub(a, sub_x, 32., 14., 18.));
                    }
                    text(ui, sub(a, sub_x, 32., (w - sub_x - right_w).max(12.), 18.), &detail, 12.5, Weight::Regular, muted_color());

                    right(ui, sub(a, w - right_w, 10., right_w - 12., 20.), &time, 12.5, Weight::Medium, muted_color());
                    if p.skipped {
                        let badge_label = tr("Skipped");
                        let bw = (ui.ctx.measure(badge_label, 11., Weight::Semibold).x + 14.).min(right_w - 10.);
                        let badge = sub(a, w - 12. - bw, 32., bw, 19.);
                        ui.painter().fill(badge, Corner::Capsule, tone(0.08));
                        center(ui, badge, badge_label, 11., Weight::Semibold, muted_color());
                    } else {
                        right(ui, sub(a, w - right_w, 32., right_w - 12., 18.), &format_ms(p.heard_ms), 12.5, Weight::Medium, text_color());
                    }

                    let mut track = p.track();
                    if track.art.sources.is_empty() {
                        track.art = art;
                    }
                    if r.rect.intersects(&ui.clip) {
                        self.v.right_targets.push((r.rect, Menu::track(track.clone(), None)));
                    }
                    if r.clicked() {
                        self.play_once(ui.ctx, &track);
                    } else if r.secondary_clicked {
                        self.popup(ui.ctx, Menu::track(track, None));
                    }
                }
            }
        }
    }

    fn render_recap(&mut self, ui: &mut Ui, missing: &mut Vec<String>) -> Option<(Picture, bool)> {
        let today = local_time().0;
        let w = ui.available_width();
        let (stats, period) = {
            let log = &mut self.v.listening;
            let (y, _, _) = civil_from_days(today);
            let selected = match log.page.period {
                Period::Year(_) => Period::Year(y),
                p => p,
            };
            let periods = [Period::Today, Period::Week, Period::Month, Period::Year(y), Period::AllTime];
            let choices = [tr("Today"), tr("This week"), tr("This month"), tr("Year recap"), tr("All time")];
            let chip_cols = if w >= 540. { 5 } else if w >= 320. { 3 } else { 2 };
            let chips_w = w.min(620.);
            let chip_rows = (periods.len() + chip_cols - 1) / chip_cols;
            let chips_rect = row(ui, chip_rows as f32 * 38. - 4.);
            ui.in_rect("history-range-wrap", sub(chips_rect, 0., 0., chips_w, chips_rect.height()), |ui| {
                for (i, a) in cells(ui, periods.len(), chip_cols, vec2(6., 6.), 32.) {
                    if chip(ui, ("history-range", i), a, choices[i], 13., selected == periods[i]) {
                        log.page.period = periods[i];
                        log.page.calendar = None;
                    }
                }
            });
            let first = log.plays.front().map_or(y, |p| civil_from_days(p.day).0);
            if let Period::Year(year) = log.page.period {
                let change = arrows(ui, "recap-year", &format!("{year}"), year > first, year < y);
                if change != 0 {
                    log.page.period = Period::Year(year + change);
                    log.page.calendar = Some(days_from_civil(year + change, 1, 1));
                }
            }
            if log.page.stats.as_ref().is_none_or(|(d, p, _)| *d != today || *p != log.page.period) {
                let built = Arc::new(Stats::build(&log.plays, log.page.period, today));
                log.page.stats = Some((today, log.page.period, built));
            }
            let stats = log.page.stats.as_ref().unwrap().2.clone();
            (stats, log.page.period)
        };

        // KPI summary strip (4 cards).
        let kpis = [
            (Icon::Clock, tr("Listening time"), duration(stats.heard), true),
            (Icon::Play, tr("Plays"), format_count(stats.plays), true),
            (Icon::User, tr("Artists"), format_count(stats.unique_artists as u64), true),
            (Icon::Forward, tr("Skips"), format_count(stats.skips), false),
        ];
        let kpi_cols = if w >= 620. { 4 } else { 2 };
        ui.space(4.);
        for (i, a) in cells(ui, 4, kpi_cols, vec2(10., 10.), 80.) {
            card_frame(ui, a, 14.);
            let (glyph, label, ref value, accent) = kpis[i];
            let icon_color = if accent { accent_color() } else { muted_color() };
            let lw = ui.ctx.measure(label, 12.5, Weight::Medium).x;
            let row_w = lw + 18.;
            let start_x = ((a.width() - row_w) * 0.5).max(8.);
            ui.painter().icon(vec2(a.left() + start_x + 6., a.top() + 24.), 13.5, glyph, icon_color);
            text(ui, sub(a, start_x + 18., 14., (a.width() - start_x - 22.).max(10.), 20.), label, 12.5, Weight::Medium, muted_color());
            center(ui, sub(a, 6., 38., a.width() - 12., 32.), value, 21., Weight::Bold, text_color());
        }

        let mut shared = None;
        let mut export_fmt: Option<&'static str> = None;
        if stats.plays > 0 || !self.v.listening.plays.is_empty() {
            ui.space(6.);
            ui.horizontal(|ui| {
                if stats.plays > 0 {
                    for (label, i, copy) in [(tr("Save as picture"), Icon::Photo, false), (tr("Copy picture"), Icon::Copy, true)] {
                        if action(ui, label, i, false) {
                            shared = Some((stats.picture(period, today), copy));
                        }
                        ui.space(8.);
                    }
                }
                if !self.v.listening.plays.is_empty() {
                    if action(ui, tr("Export CSV"), Icon::Download, false) {
                        export_fmt = Some("csv");
                    }
                    ui.space(8.);
                    if action(ui, tr("Export JSON"), Icon::Download, false) {
                        export_fmt = Some("json");
                    }
                }
            });
        }
        if let Some(fmt) = export_fmt {
            match fmt {
                "csv" => {
                    let csv = export_history_csv(&self.v.listening.plays);
                    self.jobs.export_history(csv, "csv");
                }
                _ => match export_history_json(&self.v.listening.plays) {
                    Ok(json) => self.jobs.export_history(json, "json"),
                    Err(_) => ui.ctx.toast(Some(Icon::Warning), tr("Couldn't format listening history as JSON.")),
                },
            }
        }
        para(ui, tr("Listening time includes skipped songs. Only plays without a skip count toward favorites."));

        // Listening streaks & 24-hour listening rhythm card.
        rhythm_card(ui, &stats);
        ui.space(6.);

        // Structured 2-column ranked cards with artwork pictures.
        let gap = 12.;
        let two_col = w >= 760.;
        let pair = |desk: &mut Self,
                    ui: &mut Ui,
                    left: (&str, Icon, RankKind, &[RankedItem]),
                    right: (&str, Icon, RankKind, &[RankedItem]),
                    missing: &mut Vec<String>| {
            let has_l = !left.3.is_empty();
            let has_r = !right.3.is_empty();
            if !has_l && !has_r {
                return;
            }
            if has_l && has_r && two_col {
                let cw = (w - gap) * 0.5;
                let h = card_height(left.3.len().max(right.3.len()));
                let area = row(ui, h);
                desk.render_ranked_card(ui, sub(area, 0., 0., cw, h), left.0, left.1, left.2, left.3, missing);
                desk.render_ranked_card(ui, sub(area, cw + gap, 0., cw, h), right.0, right.1, right.2, right.3, missing);
                ui.space(6.);
            } else {
                if has_l {
                    let h = card_height(left.3.len());
                    let area = row(ui, h);
                    desk.render_ranked_card(ui, area, left.0, left.1, left.2, left.3, missing);
                    ui.space(6.);
                }
                if has_r {
                    let h = card_height(right.3.len());
                    let area = row(ui, h);
                    desk.render_ranked_card(ui, area, right.0, right.1, right.2, right.3, missing);
                    ui.space(6.);
                }
            }
        };

        pair(
            self,
            ui,
            (tr("Top artists"), Icon::User, RankKind::Artist, &stats.artists),
            (tr("Top songs"), Icon::Music, RankKind::Song, &stats.songs),
            missing,
        );
        pair(
            self,
            ui,
            (tr("Favorite playlists"), Icon::Heart, RankKind::Playlist, &stats.playlists),
            (tr("Most skipped"), Icon::Forward, RankKind::Skipped, &stats.skipped),
            missing,
        );

        // Listening calendar card.
        let picked_day = calendar_card(ui, &stats, &mut self.v.listening.page.calendar, today);
        if let Some(day) = picked_day {
            let page = &mut self.v.listening.page;
            page.stats_tab = false;
            page.day = Some(day);
            page.filter = TimelineFilter::All;
            page.search.clear();
            page.matches = None;
            page.timeline_rows = None;
        }
        shared
    }
}

fn rhythm_card(ui: &mut Ui, stats: &Stats) {
    let total_h = CARD_PAD * 2. + 26. + 8. + 46. + 10. + 82. + 20.;
    let card_rect = row(ui, total_h);
    card_frame(ui, card_rect, 16.);
    let inner = card_rect.shrink(CARD_PAD);
    ui.in_rect("history-rhythm-card", inner, |ui| {
        let head = row(ui, 26.);
        ui.painter().icon(vec2(head.left() + 10., head.center().y), 16., Icon::Clock, accent_color());
        text(ui, sub(head, 28., 0., head.width() - 28., 26.), tr("Listening rhythm & streaks"), 15.5, Weight::Bold, text_color());
        ui.space(4.);

        let streak_now = format!("{} d", stats.current_streak);
        let streak_best = format!("{} d", stats.longest_streak);
        let peak = stats.peak_hour().map_or_else(|| "—".to_owned(), |h| format!("{h:02}:00"));
        let completion = stats.completion_pct().map_or_else(|| "—".to_owned(), |p| format!("{p}%"));
        let metrics = [
            (tr("Current streak"), streak_now),
            (tr("Best streak"), streak_best),
            (tr("Peak hour"), peak),
            (tr("Completion"), completion),
        ];
        let cols = if inner.width() >= 420. { 4 } else { 2 };
        for (i, a) in cells(ui, 4, cols, vec2(8., 6.), 42.) {
            ui.painter().fill(a, 10., tone(0.04));
            center(ui, sub(a, 4., 4., a.width() - 8., 15.), metrics[i].0, 11., Weight::Medium, muted_color());
            center(ui, sub(a, 4., 19., a.width() - 8., 20.), &metrics[i].1, 14.5, Weight::Bold, text_color());
        }
        ui.space(8.);

        // 24-hour listening distribution bar chart.
        let chart = row(ui, 78.);
        let max_ms = stats.hourly_ms.iter().copied().max().unwrap_or(1).max(1) as f32;
        let gap = 4.;
        let bar_w = ((chart.width() - gap * 23.) / 24.).max(3.);
        let peak_h = stats.peak_hour();
        for h in 0..24usize {
            let ms = stats.hourly_ms[h];
            let frac = (ms as f32 / max_ms).clamp(0., 1.);
            let bar_h = if ms > 0 { (frac * (chart.height() - 10.)).max(4.) } else { 2. };
            let x = chart.left() + h as f32 * (bar_w + gap);
            let hit_rect = rect(x, chart.top(), bar_w, chart.height());
            let bar_rect = rect(x, chart.bottom() - bar_h, bar_w, bar_h);
            let is_peak = peak_h == Some(h);
            let col = if ms == 0 {
                tone(0.08)
            } else if is_peak {
                accent_color()
            } else {
                accent_color().fade(0.32 + 0.52 * frac)
            };
            ui.painter().fill(bar_rect, Corner::Capsule, col);
            let tip = format!("{h:02}:00–{:02}:00 · {}", (h + 1) % 24, duration(ms));
            let (r, _) = hit(ui, ("history-hour", h), hit_rect, &tip);
            if r.hovered {
                ui.painter().fill(bar_rect, Corner::Capsule, WHITE.fade(0.22));
                tooltip(ui.ctx, r.id, hit_rect, &tip);
            }
        }
        let axis = row(ui, 18.);
        for (h, label) in [(0usize, "00:00"), (6, "06:00"), (12, "12:00"), (18, "18:00"), (23, "23:00")] {
            let x = (axis.width() * h as f32 / 23.).clamp(0., (axis.width() - 38.).max(0.));
            text(ui, sub(axis, x, 0., 40., 18.), label, 11., Weight::Regular, muted_color());
        }
    });
}

fn calendar_card(ui: &mut Ui, stats: &Stats, month: &mut Option<i64>, today: i64) -> Option<i64> {
    let (y, m, _) = civil_from_days(month.unwrap_or(today));
    let first = days_from_civil(y, m, 1);
    let end = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
    let offset = weekday(first);
    let cell_count = (end - first + offset) as usize;
    let week_rows = (cell_count + 6) / 7;
    let total_h = CARD_PAD * 2. + 30. + 4. + 34. + 24. + week_rows as f32 * 34. + 28.;
    let card_rect = row(ui, total_h);
    card_frame(ui, card_rect, 16.);
    let inner = card_rect.shrink(CARD_PAD);
    let mut clicked_day = None;
    ui.in_rect("history-calendar-card", inner, |ui| {
        let head = row(ui, 26.);
        ui.painter().icon(vec2(head.left() + 10., head.center().y), 16., Icon::Calendar, accent_color());
        text(ui, sub(head, 28., 0., head.width() - 28., 26.), tr("Listening calendar"), 15.5, Weight::Bold, text_color());
        let prev = stats.days.first_key_value().is_some_and(|(&day, _)| day < first);
        match arrows(ui, "history-month", &format!("{y}-{m:02}"), prev, end <= today) {
            -1 => *month = Some(first - 1),
            1 => *month = Some(end),
            _ => {}
        }
        let peak = stats.days.range(first..end).map(|(_, &ms)| ms).max().unwrap_or(1).max(1) as f32;
        let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        for (i, a) in cells(ui, 7, 7, vec2(4., 4.), 20.) {
            center(ui, a, tr(names[i]), 12., Weight::Regular, muted_color());
        }
        for (i, a) in cells(ui, cell_count, 7, vec2(4., 4.), 30.) {
            let day = first + i as i64 - offset;
            if day < first {
                continue;
            }
            let value = stats.days.get(&day);
            let shade = value.map_or(0., |&ms| 0.14 + (ms as f32 / peak).sqrt() * 0.48);
            ui.painter().fill(a, 7., tone(0.045).lerp(accent_color(), shade));
            if day == today {
                ui.painter().stroke(a, 7., 1.2, accent_color());
            }
            center(ui, a, &(day - first + 1).to_string(), 13., Weight::Medium, if value.is_some() { text_color() } else { muted_color() });
            if let Some(&ms) = value {
                let label = format!("{} · {} · {}", date(day), duration(ms), tr("Show plays"));
                let (r, _) = hit(ui, ("history-day", day), a, &label);
                if r.hovered {
                    tooltip(ui.ctx, r.id, a, &label);
                }
                if r.clicked() {
                    clicked_day = Some(day);
                }
            }
        }
        let foot = row(ui, 24.);
        text(ui, sub(foot, 2., 0., foot.width() * 0.6, 24.), tr("Click a day to filter Timeline"), 11.5, Weight::Regular, muted_color());
        let more = tr("More");
        let less = tr("Less");
        let mw = ui.ctx.measure(more, 11.5, Weight::Regular).x;
        let lw = ui.ctx.measure(less, 11.5, Weight::Regular).x;
        let mut lx = foot.width() - mw;
        text(ui, sub(foot, lx, 0., mw + 2., 24.), more, 11.5, Weight::Regular, muted_color());
        for shade in [0.62f32, 0.38, 0.18, 0.] {
            lx -= 16.;
            let sq = Rect::from_center_size(vec2(foot.left() + lx + 5., foot.center().y), Vec2::splat(11.));
            ui.painter().fill(sq, 3., tone(0.05).lerp(accent_color(), shade));
        }
        lx -= lw + 8.;
        text(ui, sub(foot, lx, 0., lw + 2., 24.), less, 11.5, Weight::Regular, muted_color());
    });
    clicked_day
}

impl Desk {
    pub fn listening_page(&mut self, ui: &mut Ui) {
        page_title(ui, tr("Listening history"));
        let log = &mut self.v.listening;
        if let Some(error) = log.error {
            para(ui, tr(error));
        }
        if self.extra.no_local_history {
            para(ui, tr("Recording is off. Turn it on in General settings to remember new plays on this device."));
        }
        if log.loading {
            para(ui, tr("Loading listening history…"));
            return;
        }
        if log.plays.is_empty() {
            state(ui, Icon::Clock, tr("Nothing played yet"), tr("Songs played on this device appear here."), None);
            return;
        }
        let tab_w = ui.available_width().min(340.);
        let tab_bar = row(ui, 40.);
        ui.painter().fill(sub(tab_bar, 0., 0., tab_w, 40.), Corner::Capsule, tone(0.05));
        ui.painter().stroke(sub(tab_bar, 0., 0., tab_w, 40.), Corner::Capsule, 1., tone(0.10));
        ui.in_rect("history-tabs", sub(tab_bar, 3., 3., tab_w - 6., 34.), |ui| {
            for (i, a) in cells(ui, 2, 2, vec2(4., 0.), 34.) {
                let title = [tr("Timeline"), tr("Listening stats")][i];
                if chip(ui, ("history-tab", i), a, title, 13.5, log.page.stats_tab == (i == 1)) {
                    log.page.stats_tab = i == 1;
                }
            }
        });
        ui.space(6.);

        let mut missing = Vec::new();
        let stats_tab = self.v.listening.page.stats_tab;
        if stats_tab {
            if let Some((picture, copy)) = self.render_recap(ui, &mut missing) {
                self.jobs.share_picture(picture, copy);
            }
        } else {
            self.render_timeline(ui, &mut missing);
        }
        if !missing.is_empty() && !self.v.offline && !cfg!(test) && !self.jobs.user.is_empty() {
            missing.sort();
            missing.dedup();
            for uri in &missing {
                self.v.listening.art_requested.insert(uri.clone(), f64::INFINITY);
            }
            self.jobs.load_history_art(missing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, day: i64) -> Play {
        let mut p = Play::new(&Track { title: title.into(), ..Track::default() }, &PlayerState::default());
        p.day = day;
        p.source = "Library".into();
        p
    }

    fn results(page: &mut Page, log: &VecDeque<Play>, needle: &str) -> Vec<usize> {
        page.search = needle.into();
        page.filter(log);
        let hits = page.matches.as_ref().unwrap();
        (0..hits.rows.len()).map(|i| hits.index(i)).collect()
    }

    #[test]
    fn incremental_matches_survive_edits_dates_additions_and_eviction() {
        let mut log = VecDeque::from([song("Étude", 1), song("Sky", 2), song("STUDY", 2)]);
        let mut page = Page::default();
        page.filter(&log);
        assert!(page.matches.is_none());
        assert_eq!(results(&mut page, &log, "tu"), [2, 0]);
        log.push_back(song("Study 2", 2));
        page.appended(&log, false);
        assert_eq!(results(&mut page, &log, "TUD"), [3, 2, 0]);
        for (title, expected) in [("Sky", vec![2, 1]), ("Étude", vec![3, 1, 0])] {
            log.pop_front();
            log.push_back(song(title, 3));
            page.appended(&log, true);
            assert_eq!(results(&mut page, &log, "tud"), expected);
        }
        assert_eq!(results(&mut page, &log, "study"), [1, 0]);
        assert_eq!(results(&mut page, &log, "T"), [3, 1, 0]);
        assert_eq!(results(&mut page, &log, " ÉT "), [3]);
        assert!(results(&mut page, &log, "études").is_empty());
        page.day = Some(2);
        assert_eq!(results(&mut page, &log, "library"), [1, 0]);
        assert_eq!(results(&mut page, &log, ""), [1, 0]);
        page.day = None;
        page.filter(&log);
        assert!(page.matches.is_none());
    }

    #[test]
    fn timeline_filter_and_day_grouping_work() {
        let mut a = song("Alpha", 10);
        a.heard_ms = 30_000;
        let mut b = song("Beta", 10);
        b.skipped = true;
        b.heard_ms = 5_000;
        let mut c = song("Gamma", 11);
        c.heard_ms = 40_000;
        let log = VecDeque::from([a, b, c]);

        let mut page = Page::default();
        let layout = page.ensure_layout(&log);
        assert_eq!(layout.total_plays, 3);
        assert_eq!(layout.total_heard_ms, 75_000);
        let headers: Vec<_> = layout
            .rows
            .iter()
            .filter_map(|(_, e)| match e {
                TimelineEntry::DayHeader { day, count, heard_ms } => Some((*day, *count, *heard_ms)),
                _ => None,
            })
            .collect();
        assert_eq!(headers, [(11, 1, 40_000), (10, 2, 35_000)]);

        page.filter = TimelineFilter::Played;
        page.filter(&log);
        assert_eq!(page.ensure_layout(&log).total_plays, 2);

        page.filter = TimelineFilter::Skipped;
        page.filter(&log);
        assert_eq!(page.ensure_layout(&log).total_plays, 1);

        page.filter = TimelineFilter::All;
        page.filter(&log);
        assert!(page.matches.is_none());
    }

    #[test]
    fn ranking_matches_full_sort_including_ties_at_fifth_place() {
        for size in [0, 3, 5, 6, 10_000] {
            let items: HashMap<_, _> = (0..size)
                .map(|i| {
                    (
                        i,
                        RankedItem {
                            uri: format!("spotify:artist:{i}"),
                            title: format!("Artist {i}"),
                            subtitle: String::new(),
                            art: String::new(),
                            count: (i * 7) % 11,
                            heard_ms: 0,
                            track: None,
                        },
                    )
                })
                .collect();
            let mut expected: Vec<_> = items.values().map(|v| (v.title.clone(), v.count)).collect();
            expected.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            expected.truncate(5);
            let actual: Vec<_> = rank_items(items).into_iter().map(|v| (v.title, v.count)).collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn calendar_boundaries_search_and_favorites_ignore_skips() {
        let today = days_from_civil(2024, 1, 1);
        assert_eq!(weekday(today), 0);
        assert_eq!(Period::Week.days(today + 6), today..today + 7);
        assert_eq!(Period::Year(2024).days(today).count(), 366);
        let mut song = Play::new(
            &Track {
                title: "Étude".into(),
                artist_names: "Player".into(),
                uri: "spotify:track:a".into(),
                art: image_set_from_url("https://i.scdn.co/image/cover"),
                ..Track::default()
            },
            &PlayerState {
                from_context: true,
                context_uri: "spotify:playlist:example".into(),
                context_label: "Morning walk".into(),
                ..PlayerState::default()
            },
        );
        song.day = today;
        song.heard_ms = 20_000;
        let mut skipped = song.clone();
        skipped.skipped = true;
        let mut older = song.clone();
        older.day -= 1;
        let log = VecDeque::from([older, song, skipped]);
        let stats = Stats::build(&log, Period::Month, today);
        assert_eq!((stats.heard, stats.plays, stats.skips), (40_000, 1, 1));
        assert_eq!((stats.unique_artists, stats.unique_songs), (1, 1));
        assert_eq!(stats.days.len(), 2);
        assert_eq!(stats.songs[0].count, 1);
        assert_eq!(stats.songs[0].art, "https://i.scdn.co/image/cover");
        assert_eq!(stats.artists[0].title, "Player");
        assert_eq!(stats.artists[0].count, 1);
        assert_eq!(stats.playlists[0].title, "Morning walk");
        assert_eq!(stats.playlists[0].uri, "spotify:playlist:example");
        assert_eq!(stats.playlists[0].count, 1);
        let picture = stats.picture(Period::Year(2024), today);
        assert_eq!((picture.title.as_str(), &picture.songs[0]), ("2024", &("Étude".into(), "Player".into())));
        for query in ["ÉTud", "play", "WALK"] {
            let mut page = Page { day: Some(today), search: query.into(), ..Page::default() };
            page.filter(&log);
            let hits = page.matches.as_ref().unwrap();
            assert_eq!([hits.index(0), hits.index(1)], [2, 1]);
        }
    }

    #[test]
    fn play_deserializes_with_and_without_art_field() {
        let legacy = r#"{"started_ms":1,"day":10,"minute":60,"uri":"spotify:track:a","title":"Old","artists":[],"duration_ms":1000,"explicit":false,"source":"Library","playlist":null,"heard_ms":500,"skipped":false}"#;
        let parsed: Play = serde_json::from_str(legacy).unwrap();
        assert!(parsed.art.is_empty());
        assert!(parsed.track().art.sources.is_empty());

        let with_art = r#"{"started_ms":2,"day":10,"minute":65,"uri":"spotify:track:b","title":"New","artists":[],"art":"https://i.scdn.co/image/abc","duration_ms":1000,"explicit":false,"source":"Library","playlist":null,"heard_ms":500,"skipped":false}"#;
        let parsed: Play = serde_json::from_str(with_art).unwrap();
        assert_eq!(parsed.art, "https://i.scdn.co/image/abc");
        assert_eq!(parsed.track().art.sources.len(), 1);
    }

    #[test]
    fn progress_respects_active_timeline_filter() {
        let mut s1 = song("Match", 10);
        s1.heard_ms = 5_000;
        let mut s2 = song("Active", 10);
        s2.heard_ms = 1_000;
        let log = VecDeque::from([s1, s2]);

        // Unfiltered: updates total_heard_ms and matching day header.
        let mut page = Page::default();
        page.ensure_layout(&log);
        page.progress(10, 2_000, 1);
        assert_eq!(page.timeline_rows.as_ref().unwrap().total_heard_ms, 8_000);

        // Filtered out by search: does not alter filtered totals.
        page.search = "match".into();
        page.filter(&log);
        assert_eq!(page.ensure_layout(&log).total_heard_ms, 5_000);
        page.progress(10, 3_000, 1);
        assert_eq!(page.timeline_rows.as_ref().unwrap().total_heard_ms, 5_000);

        // Filtered in by search: updates filtered totals.
        page.search = "active".into();
        page.filter(&log);
        assert_eq!(page.ensure_layout(&log).total_heard_ms, 1_000);
        page.progress(10, 4_000, 1);
        assert_eq!(page.timeline_rows.as_ref().unwrap().total_heard_ms, 5_000);

        // Filtered out by Skipped: does not alter totals.
        page.search.clear();
        page.filter = TimelineFilter::Skipped;
        page.filter(&log);
        assert_eq!(page.ensure_layout(&log).total_heard_ms, 0);
        page.progress(10, 5_000, 1);
        assert_eq!(page.timeline_rows.as_ref().unwrap().total_heard_ms, 0);
    }

    #[test]
    fn streaks_hourly_rhythm_all_time_and_exports_work() {
        let today = days_from_civil(2026, 12, 28);
        let mut p1 = song("Midnight, \"Echo\"", today - 10);
        p1.minute = 22 * 60 + 15;
        p1.heard_ms = 120_000;
        let mut p2 = song("Morning Light", today - 9);
        p2.minute = 8 * 60;
        p2.heard_ms = 60_000;
        let mut p3 = song("Night Drive", today - 8);
        p3.minute = 22 * 60 + 45;
        p3.heard_ms = 90_000;
        let mut p4 = song("Yesterday Song", today - 1);
        p4.minute = 22 * 60 + 5;
        p4.heard_ms = 45_000;
        let mut p5 = song("Today Skip", today);
        p5.minute = 14 * 60;
        p5.heard_ms = 10_000;
        p5.skipped = true;
        let log = VecDeque::from([p1, p2, p3, p4, p5]);

        let stats = Stats::build(&log, Period::AllTime, today);
        assert_eq!(stats.plays, 4);
        assert_eq!(stats.skips, 1);
        assert_eq!(stats.completion_pct(), Some(80));
        assert_eq!(stats.peak_hour(), Some(22));
        assert_eq!(stats.hourly_ms[22], 255_000);
        assert_eq!(stats.current_streak, 2);
        assert_eq!(stats.longest_streak, 3);

        let csv = export_history_csv(&log);
        assert!(csv.starts_with("date,time,title,artists,source,heard_ms,duration_ms,skipped,uri\n"));
        assert!(csv.contains("\"Midnight, \"\"Echo\"\"\""));
        assert!(csv.contains("2026-12-28,14:00,Today Skip"));

        let json = export_history_json(&log).unwrap();
        let roundtrip: Vec<Play> = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip.len(), 5);
    }
}
