//! Pages: what a playlist, an album, a person or a search result looks like.
use super::*;
use changes::Change;
use library::{readable, Rows};
use menus::Menu;
use rust_glass::widgets::scroll::{restore_scroll_offset, scroll_offset, scroll_position, scroll_to, set_scroll_offset};
use std::hash::Hash;

/// Lines of a table get no longer than this on a very wide window.
const PAGE: f32 = 2200.;
/// Settings and other pages of text and switches.
const TEXT: f32 = 880.;
/// Height of a page head, which is also its cover.
const HEAD: f32 = 132.;
const TIGHT_HEAD: f32 = 112.;
/// Height of a compact card.
const ENTRY: f32 = 64.;
/// Below this width a page gives its covers up to keep names readable.
pub const TIGHT: f32 = 440.;
const SEARCH_FILTERS: &[&str] = &[
    "All",
    "Tracks",
    "Albums",
    "Playlists",
    "Profiles",
    "Artists",
    "Podcasts & Shows",
    "Audiobooks",
    "Authors",
];

/// What the head of a playlist, album, artist, song or podcast says.
pub struct Head<'a> {
    pub title: &'a str,
    /// Known facts only, so a missing year leaves no gap behind.
    pub facts: Vec<String>,
    pub text: String,
    pub art: &'a ImageSet,
    pub artists: &'a [ArtistRef],
    /// Account the playlist belongs to, when that is somebody else.
    pub owner: &'a str,
    pub owner_id: &'a str,
    pub round: bool,
    pub verified: bool,
    pub liked: bool,
    /// What saving this page stores. `None` when it cannot be saved.
    pub saves: Option<LibraryKind>,
    pub own: bool,
    pub rows: Rows<'a>,
}
fn count(n: u64, one: &str, many: &str) -> String {
    tf(if n == 1 { one } else { many }, &[("count", &format_count(n))])
}

impl<'a> Head<'a> {
    fn of(p: &'a Page) -> Option<Self> {
        let long = |ms: u64| if ms < 60_000 { String::new() } else { format_duration_long(ms) };
        let (name, uri, tracks) = p.playback()?;
        let mut h = Head {
            title: name,
            facts: Vec::new(),
            text: String::new(),
            art: match p {
                Page::List(l) => &l.art,
                Page::Album(a) => &a.art,
                Page::Artist(a) => &a.art,
                Page::Track(t) => &t.art,
                Page::Show(s, _) => &s.show.art,
                _ => return None,
            },
            artists: &[],
            owner: "",
            owner_id: "",
            round: false,
            verified: false,
            liked: false,
            saves: None,
            own: false,
            rows: Rows { name, uri, tracks, order: None, own: None, limit: usize::MAX, art: true },
        };
        match p {
            Page::List(l) => {
                h.liked = l.uri == LIKED;
                h.own = !h.liked && l.owner == "You";
                h.saves = (!h.liked && !h.own).then_some(LibraryKind::Playlist);
                h.rows.own = h.own.then_some(l);
                h.text = strip_html(&l.description);
                if h.saves.is_some() && readable(&l.owner) && l.owner != "Unknown" {
                    h.owner = &l.owner;
                    h.owner_id = &l.owner_id
                }
                h.facts = vec![count(l.total_tracks, "{count} song", "{count} songs"), long(l.total_ms)];
            }
            Page::Album(a) => {
                h.artists = &a.artists;
                h.saves = Some(LibraryKind::Album);
                h.rows.art = false;
                let released = if a.release_date.is_empty() {
                    a.year.clone()
                } else {
                    i18n::release_date(&a.release_date, false)
                };
                h.facts = vec![released, count(a.tracks.len() as u64, "{count} song", "{count} songs"), long(a.total_ms)];
            }
            Page::Artist(a) => {
                h.round = true;
                h.verified = a.verified;
                h.saves = Some(LibraryKind::Artist);
                h.facts = vec![
                    tf("{count} monthly listeners", &[("count", &format_count(a.monthly_listeners))]),
                    tf("{count} followers", &[("count", &format_count(a.followers))]),
                ];
            }
            Page::Track(t) => {
                h.artists = &t.artists;
                h.facts = vec![t.album.as_ref().map_or_else(String::new, |a| a.name.clone()), format_ms(t.duration_ms)];
            }
            Page::Show(s, _) => {
                let book = s.show.is_audiobook;
                h.saves = Some(if book { LibraryKind::Audiobook } else { LibraryKind::Show });
                h.text = strip_html(&s.show.description);
                h.facts = vec![
                    s.show.publisher.clone(),
                    if book {
                        count(s.total_episodes, "{count} chapter", "{count} chapters")
                    } else {
                        count(s.total_episodes, "{count} episode", "{count} episodes")
                    },
                ];
            }
            _ => (),
        }
        h.facts.retain(|f| !f.is_empty());
        if h.title.is_empty() {
            h.title = tr("Untitled");
        }
        Some(h)
    }
}
/// "2026-12-22T19:00:00Z" as "December 22", or with its `year`. Nothing for a date that is not one.
fn day(stamp: &str, year: bool) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut parts = stamp.split('T').next().unwrap_or_default().split('-');
    let y = parts.next().unwrap_or_default();
    let mut number = || parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let (m, d) = (number(), number());
    if !(1..=12).contains(&m) || d == 0 {
        return String::new();
    }
    if i18n::current() != Language::English {
        return i18n::numeric_date(y.parse().ok().filter(|_| year), m as u32, d as u32);
    }
    let month = MONTHS[m - 1];
    if year { format!("{month} {d}, {y}") } else { format!("{month} {d}") }
}
fn choice_widths(ui: &mut Ui, labels: &[&str]) -> Vec<f32> {
    labels.iter().map(|l| ui.ctx.measure(l, 13.5, Weight::Semibold).x + 28.).collect()
}
/// Compact cards next to each other.
fn columns(ui: &Ui) -> usize {
    (ui.available_width() / 310.).floor().clamp(2., 4.) as usize
}
pub fn is_liked(uri: &str) -> bool {
    uri == LIKED || uri == LIKED_SONGS_URI
}
/// The pointer is in the visible part of `a`, whichever widget there takes the press.
fn inside(ui: &Ui, a: Rect) -> bool {
    ui.ctx.input.pointer.is_some_and(|p| a.contains(p) && ui.clip.contains(p))
}
fn fallback(c: &Card) -> Icon {
    if is_liked(&c.uri) { Icon::Heart } else { Icon::Music }
}
/// The one entry that is playing now: the last play of the song, or else of the list it comes
/// from. An evening with one record leaves both in the history many times over.
fn playing_now(items: &[RecentItem], song: &str, list: &str) -> Option<usize> {
    let last = |uri: &str| items.iter().position(|i| !uri.is_empty() && (i.uri == uri || is_liked(&i.uri) && is_liked(uri)));
    last(song).or_else(|| last(list))
}

/// Returns whether `t` matches a playlist Ctrl+F filter query (case-insensitive multi-word match).
pub fn track_matches_filter(t: &Track, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let title = item_title(&t.uri, &t.title).to_lowercase();
    let artists = t.artist_names.to_lowercase();
    let album = t
        .album
        .as_ref()
        .map(|a| a.name.to_lowercase())
        .unwrap_or_default();
    q.split_whitespace()
        .all(|word| title.contains(word) || artists.contains(word) || album.contains(word))
}

impl Desk {
    pub fn page(&mut self, ui: &mut Ui, route: &Route, p: Option<&Page>) {
        let minimal = self.extra.minimal_view;
        let covers = matches!((route, p), (Route::Home(_) | Route::Extensions(_), _) | (_, Some(Page::Library(_) | Page::Search(..) | Page::Recent(_) | Page::Browse(_) | Page::User(_) | Page::Cards(_))));
        let draw = |ui: &mut Ui| match (route, p) {
            (Route::Settings, _) => self.settings(ui),
            (Route::Listening, _) => self.listening_page(ui),
            (Route::Discover, _) => self.discover_page(ui),
            (Route::AiPlaylist, _) => self.ai_playlist_page(ui),
            (Route::LikedBy(artist), _) => self.artist_liked_songs(ui, artist),
            (Route::Extensions(file), _) => self.extensions_page(ui, file),
            (Route::Home(id), _) => self.home(ui, route, id, p),
            (Route::Releases, Some(Page::Cards(c))) => self.releases_page(ui, c),
            (_, None) => self.pending(ui, route),
            (Route::Recents(from), Some(Page::Recent(r))) => self.recents(ui, *from, r),
            (_, Some(p)) => match p {
                Page::Library(_) => self.library_page(ui, route),
                Page::Search(s) => self.results(ui, s),
                Page::Browse(_) => {
                    state(
                        ui,
                        Icon::Search,
                        tr("Search Mystify"),
                        tr("Type in the search bar above to find songs, artists, albums, or playlists"),
                        None,
                    );
                }
                Page::List(_) | Page::Album(_) | Page::Artist(_) | Page::Track(_) | Page::Show(..) => self.collection(ui, p),
                Page::Episode(e) => self.episode(ui, e),
                Page::User(u) => self.user(ui, route, u),
                Page::Cards(c) => self.cards_page(ui, c),
                Page::Files(ts) => self.files(ui, ts),
                _ => (),
            },
        };
        if *route == Route::Settings {
            return ui.with_max_width(TEXT, draw);
        }
        if *route == Route::AiPlaylist {
            return ui.with_max_width(960., draw);
        }
        if minimal {
            return ui.with_max_width(1040., draw);
        }
        let most = if covers { f32::MAX } else if matches!(p, Some(Page::Episode(_))) { TEXT } else { PAGE };
        // Narrower pages keep the left edge of the others, so titles do not jump.
        let w = ui.available_width().min(most);
        ui.vertical(w, draw)
    }
    fn search_filters(&self, ui: &mut Ui) -> usize {
        let mut selected = self.v.search_filter;
        let full = ui.available_width();
        let gap = 8.;
        let mut lines: Vec<Vec<(usize, f32)>> = Vec::new();
        let mut line = Vec::new();
        let mut used = 0.;
        for (i, label) in SEARCH_FILTERS.iter().enumerate() {
            let w = ui.ctx.measure(tr(label), 13.5, Weight::Semibold).x + 26.;
            if !line.is_empty() && used + w > full {
                lines.push(std::mem::take(&mut line));
                used = 0.;
            }
            used += w + gap;
            line.push((i, w));
        }
        if !line.is_empty() {
            lines.push(line);
        }
        for line in lines {
            let r = row(ui, 34.);
            let mut x = r.left();
            for (i, w) in line {
                let b = rect(x, r.top() + 1., w, 32.);
                if pill(
                    ui,
                    ("search-filter", i),
                    b,
                    tr(SEARCH_FILTERS[i]),
                    None,
                    self.v.search_filter == i,
                ) {
                    selected = i;
                }
                x += w + gap;
            }
        }
        selected
    }
    /// The page of `route` in its scroll area. Search keeps its filters above
    /// the area, and every filter scrolls on its own. Returns how far the
    /// page is scrolled.
    pub fn page_view(
        &mut self,
        ui: &mut Ui,
        route: &Route,
        p: Option<&Page>,
        area: Rect,
        insets: (f32, f32),
        fade: (f32, f32),
    ) -> f32 {
        let search = matches!(route, Route::Search(q) if !q.is_empty());
        let filter = if search { self.v.search_filter } else { 0 };
        let key = (route.clone(), filter);
        let column = if css::spotify() && !search {
            (area.width() - 2. * (crate::spotify::SIDE + 24.)).max(120.)
        } else {
            0.
        };
        let mut selected = filter;
        let mut position = 0.;
        ui.in_rect(&key, area, |ui| {
            let mut top_inset = insets.0;
            let mut view_top = area.top() + insets.0;
            if search {
                ui.spacing = 0.;
                ui.space(insets.0);
                selected = self.search_filters(ui);
                ui.space(6.);
                top_inset = 4.;
                view_top = ui.next_pos().y;
                if let Some(place) = self.v.search_scroll.get_mut(&key).filter(|_| p.is_some()) {
                    if place.resized(area.width()) || scroll_offset(ui, "page").y == 0. {
                        restore_scroll_offset(ui, "page", vec2(0., place.y));
                    }
                }
                self.v.search_list = None;
            }
            if !self.v.rendering_old && std::mem::take(&mut self.v.playlist_find_scroll_top) {
                restore_scroll_offset(ui, "page", Vec2::ZERO);
            }
            let mut scroll = ScrollArea::new()
                .id("page")
                .height(ui.available_height())
                .fade(fade.0, fade.1)
                .insets(top_inset, insets.1);
            if column > 0. {
                scroll = scroll.content_width(column);
            }
            scroll.show(ui, |ui| {
                ui.spacing = 10.;
                self.page(ui, route, p)
            });
            position = scroll_position(ui, "page").y;
            if !self.v.rendering_old {
                if let Some(y) = self.v.collection_tools.target_y.take() {
                    let center = area.center().y + (top_inset - insets.1) * 0.5;
                    set_scroll_offset(ui, "page", vec2(0., (position + y - center).max(0.)));
                    ui.ctx.request_repaint();
                }
            }
            if *route == Route::Settings && !self.v.rendering_old {
                if let Some(y) = self.v.settings_find.scroll_target() {
                    let offset = position + y - area.top() - top_inset - 66.;
                    set_scroll_offset(ui, "page", vec2(0., offset.max(0.)));
                    ui.ctx.request_repaint();
                }
            }
            if search && p.is_some() && !self.v.rendering_old {
                let y = scroll_offset(ui, "page").y;
                if y > 0.5 {
                    let list = self
                        .v
                        .search_list
                        .map(|(k, top)| (k, top - view_top + position));
                    let place = self.v.search_scroll.entry(key.clone()).or_default();
                    place.scrolled(y);
                    if place.laid_out(list, area.width()) {
                        restore_scroll_offset(ui, "page", vec2(0., place.y));
                        ui.ctx.request_repaint();
                    }
                } else {
                    self.v.search_scroll.remove(&key);
                }
            }
        });
        // The scroll area keeps its original filter's widget ID for this frame.
        if selected != filter && !self.v.rendering_old {
            self.v.search_filter = selected;
            ui.ctx.request_repaint();
        }
        position
    }
    /// What a route shows before its page is there: the reason it failed, or its outline.
    fn pending(&mut self, ui: &mut Ui, route: &Route) {
        if let Some(why) = self.errors.get(route).copied() {
            lower(ui);
            if state(ui, Icon::Wifi, tr("Couldn’t open this page"), why, Some((tr("Try again"), Icon::Repeat))) {
                self.reload(route.clone())
            }
        } else {
            lower(ui);
        }
    }

    // ----- collections -----

    fn cached_list_order(
        &mut self,
        tracks: &[Track],
        sort: PlaylistSortSetting,
        uri: &str,
    ) -> std::rc::Rc<Vec<usize>> {
        let ptr = tracks.as_ptr() as usize;
        let len = tracks.len();
        if let Some((c_ptr, c_len, c_sort, c_uri, cached)) = &self.v.list_order {
            if *c_ptr == ptr && *c_len == len && *c_sort == sort && c_uri == uri {
                return cached.clone();
            }
        }
        let rc = std::rc::Rc::new(playlist_sort_order(tracks, sort));
        self.v.list_order = Some((ptr, len, sort, uri.to_owned(), rc.clone()));
        rc
    }

    fn collection(&mut self, ui: &mut Ui, p: &Page) {
        let mut liked_list = false;
        let mut order: Option<std::rc::Rc<Vec<usize>>> = None;
        if let Page::List(l) = p {
            liked_list = l.uri == LIKED || l.uri == LIKED_SONGS_URI || self.route.uri() == LIKED;
            let sort = self.playlist_sort_for(&l.uri, liked_list);
            let full = self.cached_list_order(&l.tracks, sort, &l.uri);
            let full = if liked_list { self.narrowed_likes(&l.tracks, full) } else { full };
            order = Some(if self.extra.search_plays_all { full } else { self.list_matches(ui.ctx, &l.tracks, &full) });
        }
        let Some(h) = Head::of(p) else { return };
        ui.spacing = 0.;
        self.head(ui, &h, order.as_deref().map(Vec::as_slice));
        ui.space(12.);
        // A playlist has its description in the head there.
        if !h.text.is_empty() && !(css::spotify() && matches!(p, Page::List(_))) {
            self.blurb(ui, h.rows.uri, &h.text, 2);
            ui.space(12.);
        }
        let own = h.own;
        if let Page::List(l) = p {
            self.playlist_summary(ui, l);
        }
        match p {
            Page::Show(s, tracks) => {
                if s.show.is_podcast {
                    self.episode_sort_control(ui, &s.show.uri);
                    if !css::spotify() {
                        ui.space(8.)
                    }
                }
                self.episodes(ui, s, tracks)
            }
            Page::Artist(a) => {
                self.artist_likes_card(ui, a);
                if !h.rows.tracks.is_empty() {
                    section_title(ui, tr("Popular"));
                    self.some_rows(ui, h.rows, 5)
                }
                self.shelf_strip(ui, "Albums", &a.albums);
                self.shelf_strip(ui, "Singles & EPs", &a.singles);
                self.shelf_strip(ui, "Compilations", &a.compilations);
                self.shelf_strip(ui, "Features", &a.appears_on);
                let bio = strip_html(&a.bio);
                if !bio.is_empty() {
                    ui.space(24.);
                    section_title(ui, tr("About"));
                    ui.space(4.);
                    self.blurb(ui, "bio", &bio, 5)
                }
            }
            _ if h.rows.tracks.is_empty() => {
                let action = own.then_some((tr("Find songs"), Icon::Search));
                if state(ui, Icon::Music, tr("No songs here yet"), if own { tr("Search for one and add it from its menu") } else { tr("Check back later") }, action) {
                    self.v.focus_search = true;
                }
            }
            Page::Track(t) => self.song(ui, t, h.rows),
            Page::List(l) => {
                let picked = self.playlist_sort_control(ui, &l.uri, liked_list);
                let mut full = self.cached_list_order(&l.tracks, picked, &l.uri);
                self.mix_tools(ui, l, own);
                if liked_list {
                    ui.space(8.);
                    self.mood_chips(ui, &l.tracks, &full);
                    full = self.narrowed_likes(&l.tracks, full);
                } else if !css::spotify() {
                    ui.space(8.)
                }
                let filtering = self.list_query().is_some();
                let list_order = self.list_matches(ui.ctx, &l.tracks, &full);
                if self.v.playlist_find_open && !self.v.rendering_old {
                    let total = full.len();
                    if filtering {
                        self.v.playlist_find_matches = Some((list_order.len(), total));
                    } else {
                        self.v.playlist_find_matches = Some((total, total));
                    }
                }
                if filtering && list_order.is_empty() {
                    if state(
                        ui,
                        Icon::Search,
                        tr("No songs match"),
                        tr("Try a different title, artist, or album"),
                        Some((tr("Clear filter"), Icon::Close)),
                    ) {
                        self.close_playlist_find(ui.ctx);
                    }
                } else {
                    let art = h.rows.art && ui.available_width() >= TIGHT;
                    let (name, uri) = self.likes_context(h.rows.name, h.rows.uri);
                    self.rows_with_order(ui, Rows { name: &name, uri: &uri, art, order: Some(list_order.as_slice()), ..h.rows }, Some(full.as_slice()));
                    if own && !liked_list && !filtering && !self.v.rendering_old {
                        self.playlist_recommendations(ui, l);
                    }
                }
            }
            _ => {
                let art = h.rows.art && ui.available_width() >= TIGHT;
                self.rows(ui, Rows { art, order: None, ..h.rows });
                if let Page::Album(a) = p {
                    let released = if a.release_date.is_empty() {
                        a.year.clone()
                    } else {
                        i18n::release_date(&a.release_date, false)
                    };
                    if !released.is_empty() || !a.copyright.is_empty() {
                        ui.space(10.);
                        let w = ui.available_width().min(680.);
                        if !released.is_empty() {
                            let l = ui.layout_text(&released, &TextStyle::new(12.).wrap(w));
                            let r = row(ui, l.size.y);
                            ui.painter().text(r.min, &l, muted_color());
                            if !a.copyright.is_empty() {
                                ui.space(3.);
                            }
                        }
                        if !a.copyright.is_empty() {
                            let l = ui.layout_text(&a.copyright, &TextStyle::new(11.).wrap(w));
                            let r = row(ui, l.size.y);
                            ui.painter().text(r.min, &l, faint_color());
                        }
                    }
                }
            }
        }
    }
    /// Renders a Spotify-style "Recommended" section at the bottom of owned
    /// playlists with album covers, Add buttons, and a Refresh control.
    fn playlist_recommendations(&mut self, ui: &mut Ui, l: &PlaylistPage) {
        if !l.uri.starts_with("spotify:playlist:") {
            return;
        }
        let seeds: Vec<String> = l
            .tracks
            .iter()
            .filter(|t| t.uri.starts_with("spotify:track:"))
            .map(|t| t.uri.clone())
            .collect();
        if seeds.is_empty() {
            return;
        }
        let w = ui.available_width();
        let flat = css::spotify();
        if self.extra.playlist_recs_closed {
            ui.space(22.);
            let bar = row(ui, 44.);
            let (r, h) = hit(ui, ("rec-open", &l.uri), bar, tr("Show recommendations"));
            let rad = if flat { 6. } else { 12. };
            ui.painter().fill(bar, rad, tone(0.03 + 0.05 * h));
            ui.painter().stroke(bar, rad, 1., tone(0.10 + 0.06 * h));
            ui.painter().icon(vec2(bar.left() + 18., bar.center().y), 16., Icon::ChevronDown, muted_color().lerp(text_color(), h));
            let title = tr("Recommended");
            let tw = ui.ctx.measure(title, 14.5, Weight::Semibold).x;
            text(ui, sub(bar, 34., 0., tw + 4., 44.), title, 14.5, Weight::Semibold, text_color());
            let show_label = tr("Show");
            let sw = (ui.ctx.measure(show_label, 12.5, Weight::Semibold).x + 26.).min(100.);
            if w >= 460. {
                let desc_x = 34. + tw + 12.;
                let desc_w = (w - sw - 24. - desc_x).max(0.);
                if desc_w > 60. {
                    text(ui, sub(bar, desc_x, 0., desc_w, 44.), tr("Based on what's in this playlist"), 12.5, Weight::Regular, muted_color());
                }
            }
            let show_rect = sub(bar, w - sw - 8., 8., sw, 28.);
            ui.painter().fill(show_rect, Corner::Capsule, tone(0.05 + 0.08 * h));
            ui.painter().stroke(show_rect, Corner::Capsule, 1., tone(0.14 + 0.08 * h));
            center(ui, show_rect, show_label, 12.5, Weight::Semibold, text_color());
            if r.clicked() {
                self.extra.playlist_recs_closed = false;
                self.save();
            }
            return;
        }
        let existing: HashSet<&str> = l.tracks.iter().map(|t| t.uri.as_str()).collect();
        let blocked: HashSet<&str> = self.extra.blocked_artists.iter().map(String::as_str).collect();
        let is_blocked = |t: &Track| t.artists.iter().any(|a| !a.uri.is_empty() && blocked.contains(a.uri.as_str()));

        if self.v.playlist_recs.len() > 16 && !self.v.playlist_recs.contains_key(&l.uri) {
            if let Some(evict) = self.v.playlist_recs.keys().find(|k| *k != &l.uri).cloned() {
                self.v.playlist_recs.remove(&evict);
            }
        }
        if let Some(entry) = self.v.playlist_recs.get_mut(&l.uri) {
            entry.prune_existing(&existing, is_blocked);
        }

        ui.space(28.);
        let div = row(ui, 1.);
        ui.painter().fill(div, 0., tone(0.09));
        ui.space(18.);

        let head = row(ui, 46.);
        let btn_label = tr("Refresh");
        let btn_w = (ui.ctx.measure(btn_label, 12.5, Weight::Semibold).x + 38.).min(140.);
        let close_w = 30.;
        let controls_w = btn_w + 8. + close_w;
        let head_text_w = (w - controls_w - 14.).max(40.);
        text(ui, sub(head, 0., 0., head_text_w, 24.), tr("Recommended"), 20., Weight::Bold, text_color());
        text(ui, sub(head, 0., 26., head_text_w, 18.), tr("Based on what's in this playlist"), 13., Weight::Regular, muted_color());

        let (loading, failed, shown_len) = self
            .v
            .playlist_recs
            .get(&l.uri)
            .map_or((false, false, 0), |e| (e.loading, e.failed, e.shown.len()));
        let refresh_rect = sub(head, w - controls_w, 8., btn_w, 30.);
        let (rr, rh) = hit(ui, ("rec-refresh", &l.uri), refresh_rect, btn_label);
        ui.painter().fill(refresh_rect, Corner::Capsule, tone(0.06 + 0.08 * rh));
        ui.painter().stroke(refresh_rect, Corner::Capsule, 1., tone(0.14 + 0.10 * rh));
        ui.painter().icon(vec2(refresh_rect.left() + 14., refresh_rect.center().y), 14., Icon::Repeat, text_color().fade(if loading { 0.45 } else { 1. }));
        text(ui, sub(refresh_rect, 26., 0., btn_w - 32., 30.), btn_label, 12.5, Weight::Semibold, text_color().fade(if loading { 0.45 } else { 1. }));

        let close_rect = sub(head, w - close_w, 8., close_w, 30.);
        let close_tip = tr("Hide recommendations");
        let (cr, ch) = hit(ui, ("rec-close", &l.uri), close_rect, close_tip);
        ui.painter().fill(close_rect, Corner::Capsule, tone(0.06 + 0.08 * ch));
        ui.painter().stroke(close_rect, Corner::Capsule, 1., tone(0.14 + 0.10 * ch));
        ui.painter().icon(close_rect.center(), 15., Icon::ChevronUp, text_color());
        if cr.hovered {
            tooltip(ui.ctx, cr.id, close_rect, close_tip);
        }
        if cr.clicked() {
            self.extra.playlist_recs_closed = true;
            self.save();
            return;
        }

        let mut fetch_seed: Option<String> = None;
        if rr.clicked() && !loading {
            if self.v.offline {
                let has_more = self
                    .v
                    .playlist_recs
                    .get(&l.uri)
                    .is_some_and(|e| e.pool_has_candidates(&existing, is_blocked));
                if !has_more {
                    ui.ctx.toast(
                        Some(Icon::Info),
                        tr("You're offline. Reconnect to refresh recommendations."),
                    );
                } else if let Some(entry) = self.v.playlist_recs.get_mut(&l.uri) {
                    entry.refresh_from_pool(&existing, is_blocked);
                }
            } else {
                let entry = self.v.playlist_recs.entry(l.uri.clone()).or_default();
                let enough = entry.refresh_from_pool(&existing, is_blocked);
                if !enough && !cfg!(test) && !self.jobs.user.is_empty() {
                    entry.seed_offset = entry.seed_offset.wrapping_add(1);
                    fetch_seed = Some(seeds[entry.seed_offset % seeds.len()].clone());
                }
            }
        } else if !loading
            && !failed
            && shown_len == 0
            && head.top() <= ui.clip.bottom() + 600.
            && !self.v.offline
            && !cfg!(test)
            && !self.jobs.user.is_empty()
        {
            let entry = self.v.playlist_recs.entry(l.uri.clone()).or_default();
            fetch_seed = Some(seeds[entry.seed_offset % seeds.len()].clone());
        }

        if let Some(seed) = fetch_seed {
            self.v.playlist_recs_seq = self.v.playlist_recs_seq.wrapping_add(1);
            let seq = self.v.playlist_recs_seq;
            let entry = self.v.playlist_recs.entry(l.uri.clone()).or_default();
            entry.loading = true;
            entry.failed = false;
            entry.seq = seq;
            self.jobs.playlist_recommendations(l.uri.clone(), seed, seq);
        }

        ui.space(12.);
        let shown: Vec<Track> = self
            .v
            .playlist_recs
            .get(&l.uri)
            .map(|e| e.shown.clone())
            .unwrap_or_default();
        let (loading, failed) = self
            .v
            .playlist_recs
            .get(&l.uri)
            .map_or((false, false), |e| (e.loading, e.failed));
        if shown.is_empty() {
            if loading {
                para(ui, tr("Finding recommendations…"));
            } else if failed {
                para(ui, tr("Couldn't load recommendations. Try Refresh."));
            }
            return;
        }

        let flat = css::spotify();
        let show_album = w >= 540.;
        let mut add_clicked: Option<(usize, Track)> = None;
        for (i, track) in shown.iter().enumerate() {
            let a = row(ui, 56.);
            ui.space(2.);
            let add_rect = sub(a, w - 76., 13., 68., 30.);
            let body = sub(a, 0., 0., (w - 84.).max(40.), 56.);
            let (ar, ah) = hit(ui, ("rec-add", &l.uri, &track.uri), add_rect, &format!("{} · {}", tr("Add"), track.title));
            let r = row_hit(ui, ("rec-row", &l.uri, &track.uri), body, &format!("{} · {}", tr("Play once"), track.title));
            let row_id = r.id;
            let inside = r.hovered || self.over(ui, body);
            let body_hover = self.extra.row_hover(ui.ctx, row_id, inside);
            let row_hover = body_hover.max(ah);
            if row_hover > 0.01 {
                ui.painter().fill(a, if flat { 4. } else { 10. }, tone(0.06 * row_hover));
            }
            if r.rect.intersects(&ui.clip) {
                self.v.right_targets.push((r.rect, Menu::track(track.clone(), None)));
            }
            let art_rect = sub(a, 8., 8., 40., 40.);
            self.cover(ui, art_rect, &track.art, false, Icon::Music);
            if body_hover > 0.01 {
                ui.painter().fill(art_rect, 6., Color::black(0.45 * body_hover));
                ui.painter().icon(art_rect.center(), 18., Icon::Play, WHITE.fade(body_hover));
            }

            let title_x = 58.;
            let title_w = if show_album {
                ((w - 150.) * 0.56).max(80.)
            } else {
                (body.width() - title_x - 6.).max(40.)
            };
            let is_now = self.audio.now_playing.as_ref().is_some_and(|n| n.uri == track.uri);
            let title_color = if is_now { accent_color() } else { text_color() };
            text(ui, sub(a, title_x, 9., title_w, 20.), &track.title, 14.5, Weight::Semibold, title_color);
            let mut artist_x = title_x;
            if track.explicit {
                artist_x += explicit_badge(ui, sub(a, artist_x, 30., 14., 18.));
            }
            let artist_w = (title_w - (artist_x - title_x)).max(12.);
            let on_artist = self.artist_line_in(
                ui,
                row_id.with("by"),
                sub(a, artist_x, 30., artist_w, 18.),
                track,
                13.,
                Weight::Regular,
                muted_color(),
            );

            let mut album_clicked = false;
            if show_album {
                let alb_x = title_x + title_w + 16.;
                let alb_w = (w - 88. - alb_x).max(20.);
                if let Some(alb) = &track.album {
                    let alb_rect = sub(a, alb_x, 18., alb_w, 20.);
                    if !alb.uri.is_empty() {
                        if link_text_ex(ui, row_id.with("album"), alb_rect, &alb.name, 13., Weight::Regular, muted_color()).0 {
                            album_clicked = true;
                            self.open(ui.ctx, &alb.uri);
                        }
                    } else {
                        text(ui, alb_rect, &alb.name, 13., Weight::Regular, muted_color());
                    }
                }
            }

            ui.painter().fill(add_rect, Corner::Capsule, tone(0.05 + 0.10 * ah));
            ui.painter().stroke(add_rect, Corner::Capsule, 1., tone(0.24).lerp(accent_color(), ah));
            center(ui, add_rect, tr("Add"), 12.5, Weight::Semibold, text_color());

            if ar.clicked() {
                add_clicked = Some((i, track.clone()));
            } else if r.clicked() && !album_clicked {
                self.play_once(ui.ctx, track);
            } else if r.secondary_clicked && !on_artist {
                self.popup(ui.ctx, Menu::track(track.clone(), None));
            }
        }

        if let Some((idx, track)) = add_clicked {
            self.change(ui.ctx, changes::Change::Add(l.uri.clone(), track, l.title.clone()));
            let existing: HashSet<&str> = l.tracks.iter().map(|t| t.uri.as_str()).collect();
            let blocked: HashSet<&str> = self.extra.blocked_artists.iter().map(String::as_str).collect();
            let is_blocked = |t: &Track| t.artists.iter().any(|a| !a.uri.is_empty() && blocked.contains(a.uri.as_str()));
            let mut refill: Option<String> = None;
            if let Some(entry) = self.v.playlist_recs.get_mut(&l.uri) {
                entry.take_added(idx, &existing, is_blocked);
                if entry.shown.len() < 5
                    && entry.pool.is_empty()
                    && !entry.loading
                    && !self.v.offline
                    && !cfg!(test)
                    && !self.jobs.user.is_empty()
                {
                    entry.seed_offset = entry.seed_offset.wrapping_add(1);
                    refill = Some(seeds[entry.seed_offset % seeds.len()].clone());
                }
            }
            if let Some(seed) = refill {
                self.v.playlist_recs_seq = self.v.playlist_recs_seq.wrapping_add(1);
                let seq = self.v.playlist_recs_seq;
                if let Some(entry) = self.v.playlist_recs.get_mut(&l.uri) {
                    entry.loading = true;
                    entry.seq = seq;
                }
                self.jobs.playlist_recommendations(l.uri.clone(), seed, seq);
            }
        }
    }

    /// The collection loads at startup, but changing language or a playlist cover clears it.
    fn liked_page(&mut self) -> Option<Arc<Page>> {
        let route = Route::item(LIKED);
        self.ensure(&route);
        self.pages.get(&route).cloned()
    }

    fn artist_likes_card(&mut self, ui: &mut Ui, artist: &ArtistPage) {
        let Some(page) = self.liked_page() else { return };
        let Some(likes) = self.v.collection_tools.artist_likes(&artist.uri, &page) else { return };
        if likes.order.is_empty() {
            return;
        }
        let title = tf("Liked Songs by {artist}", &[("artist", &artist.name)]);
        let mut facts = count(likes.order.len() as u64, "{count} song", "{count} songs");
        if likes.releases > 0 {
            facts.push_str(" · ");
            facts.push_str(&count(likes.releases as u64, "{count} release", "{count} releases"));
        }
        let area = row(ui, ENTRY);
        let card = sub(area, 0., 0., area.width().min(440.), ENTRY);
        let (r, hover) = hit_with(ui, "artist-likes", card, |n| {
            n.label(&title).value(&facts);
        });
        ui.painter().fill(card, if css::spotify() { 6. } else { 12. }, tone(0.07 + 0.07 * hover));
        let art = sub(card, 8., 8., 48., 48.);
        self.cover(ui, art, &artist.art, true, Icon::User);
        let badge = art.max - vec2(6., 6.);
        ui.painter().fill(Rect::from_center_size(badge, Vec2::splat(20.)), Corner::Capsule, Color::black(0.85));
        ui.painter().icon(badge, 14., Icon::Heart, if css::spotify() { accent_color() } else { PINK });
        let w = card.width() - 106.;
        text(ui, sub(card, 70., 10., w, 22.), &title, 15., Weight::Semibold, WHITE);
        text(ui, sub(card, 70., 33., w, 19.), &facts, 13., Weight::Regular, MUTED);
        ui.painter().icon(vec2(card.right() - 20., card.center().y), 18., Icon::ChevronRight, muted_color().lerp(text_color(), hover));
        if r.clicked() {
            self.go(Route::LikedBy(artist.uri.clone()));
        }
        ui.space(14.);
    }

    fn artist_liked_songs(&mut self, ui: &mut Ui, artist: &str) {
        let Some(page) = self.liked_page() else { return self.pending(ui, &Route::item(LIKED)) };
        let Page::List(list) = page.as_ref() else { return };
        let Some(likes) = self.v.collection_tools.artist_likes(artist, &page) else { return };
        ui.spacing = 0.;
        if likes.order.is_empty() {
            if state(ui, Icon::Heart, tr("No songs here yet"), "", Some((tr("Go to artist"), Icon::User))) {
                self.go(Route::item(artist));
            }
            return;
        }
        let title = likes.title();
        let uri = likes.context();
        let side = if css::spotify() { 52. } else { 44. };
        let bar = row(ui, side);
        let on = self.audio.is_context_active(&uri);
        if play(ui, "context", sub(bar, 0., 0., side, side), on && self.audio.is_playing(), on && self.audio.audio_loading) {
            if on {
                self.toggle();
            } else {
                self.start_collection(&title, &uri, &likes.tracks(list), None);
            }
        }
        let x = side + 16.;
        let size = if bar.width() < TIGHT { 20. } else { 26. };
        self.head_title(ui, sub(bar, x, 0., bar.width() - x, side), &title, size, false);
        ui.space(16.);
        self.rows(ui, Rows {
            name: &title, uri: &uri, tracks: &list.tracks, order: Some(&likes.order),
            own: None, limit: usize::MAX, art: ui.available_width() >= TIGHT,
        });
    }

    fn playlist_sort_control(&mut self, ui: &mut Ui, uri: &str, liked: bool) -> PlaylistSortSetting {
        let current = self.playlist_sort_for(uri, liked);
        let choices: &[PlaylistSort] = if liked { &LIKED_SORTS } else { &PLAYLIST_SORTS };
        let labels: Vec<&str> = choices.iter().map(|k| playlist_sort_label(*k, liked)).collect();
        let mut idx = choices.iter().position(|k| *k == current.key).unwrap_or(0);
        let flat = css::spotify();
        // There it stands at the end of the line of buttons above.
        let a = if flat { self.v.head_actions } else { row(ui, 38.) };
        self.v.head_actions = a;
        let combo_w = if flat { 176. } else { (a.width() * 0.4).clamp(150., 240.) };
        let combo = if flat { sub(a, a.width() - combo_w - 38., 11., combo_w, 34.) } else { sub(a, 0., 2., combo_w, 34.) };
        let search_btn = if flat {
            rect(combo.left() - 38., combo.top() + 1., 32., 32.)
        } else {
            let after_dir = if current.key != PlaylistSort::Custom { 42. } else { 6. };
            rect(combo.right() + after_dir, combo.top() + 1., 32., 32.)
        };
        if icon(
            ui,
            ("playlist-search-btn", uri),
            search_btn,
            Icon::Search,
            tr("Search in playlist (Ctrl+F)"),
            self.v.playlist_find_open,
        ) {
            if self.v.playlist_find_open {
                self.close_playlist_find(ui.ctx);
            } else {
                self.open_playlist_find(ui.ctx);
            }
        }
        if flat && self.mixes(uri) {
            let r = ui.interact(ui.make_id(("mixed-sort", uri)), combo, Sense::Hover);
            text(ui, sub(combo, 12., 0., combo.width() - 36., combo.height()), tr("Custom order"), 14., Weight::Medium, MUTED);
            ui.painter().icon(vec2(combo.right() - 12., combo.center().y), 16., Icon::Sliders, MUTED);
            if r.hovered {
                ui.ctx.cursor = rust_glass::context::Cursor::NotAllowed;
                tooltip(ui.ctx, r.id, combo, tr("Turn off mix to change your sort order"));
            }
            return current;
        }
        let picked = ui.in_rect(("playlist-sort", uri), combo, |ui| {
            ComboBox::new(&mut idx, &labels)
                .width(combo.width())
                .show(ui)
        });
        let mut next = current;
        if picked {
            if let Some(key) = choices.get(idx).copied() {
                next = PlaylistSortSetting::new(key);
            }
        }
        if next.key != PlaylistSort::Custom {
            let dir = sub(combo, combo_w + 6., 1., 32., 32.);
            let label = if next.desc { tr("Descending") } else { tr("Ascending") };
            if icon(
                ui,
                ("playlist-sort-dir", uri),
                dir,
                if next.desc { Icon::ArrowDown } else { Icon::ArrowUp },
                label,
                false,
            ) {
                next.desc = !next.desc;
            }
        }
        if next != current {
            self.extra.playlist_sort.insert(uri.to_string(), next);
            self.save();
        }
        next
    }
    /// Oldest or newest episode first, in the same place as a playlist's order.
    fn episode_sort_control(&mut self, ui: &mut Ui, uri: &str) {
        let current = self.episode_sort_for(uri);
        let choices = EpisodeSort::ALL;
        let labels: Vec<&str> = choices.iter().map(|k| k.label()).collect();
        let mut idx = choices.iter().position(|k| *k == current).unwrap_or(0);
        let flat = css::spotify();
        let a = if flat { self.v.head_actions } else { row(ui, 38.) };
        self.v.head_actions = a;
        let w = if flat { 176. } else { (a.width() * 0.4).clamp(150., 240.) };
        let combo = if flat { sub(a, a.width() - w, 11., w, 34.) } else { sub(a, 0., 2., w, 34.) };
        let picked = ui.in_rect(("episode-sort", uri), combo, |ui| {
            ComboBox::new(&mut idx, &labels)
                .width(combo.width())
                .show(ui)
        });
        if picked {
            if let Some(&next) = choices.get(idx) {
                if next != current {
                    self.set_episode_sort(uri, next);
                }
            }
        }
    }
    /// One song makes a short page, so it is shown among the rest of its album.
    fn song(&mut self, ui: &mut Ui, t: &Track, alone: Rows) {
        let album = t.album.as_ref().filter(|a| a.uri.starts_with("spotify:album:")).map(|a| Route::item(&a.uri));
        if let Some(r) = &album {
            self.ensure(r)
        }
        match album.as_ref().and_then(|r| self.pages.get(r).cloned()).as_deref() {
            Some(Page::Album(a)) if a.tracks.len() > 1 => {
                section_title(ui, &tf("From {title}", &[("title", &a.title)]));
                self.rows(ui, Rows { name: &a.title, uri: &a.uri, tracks: &a.tracks, order: None, own: None, limit: usize::MAX, art: false })
            }
            _ => {
                // Wait for the album page instead of briefly flashing the
                // single-track fallback (with cover) before the album rows.
                if album
                    .as_ref()
                    .is_some_and(|r| !self.pages.contains_key(r) && !self.errors.contains_key(r))
                {
                    return;
                }
                self.rows(ui, alone)
            }
        }
    }
    /// Where the cover of a page head is while the page is not scrolled.
    pub fn hero_slot(body: Rect, inset: f32) -> Rect {
        let w = body.width().min(PAGE);
        let z = if css::spotify() { spotify::head_cover(w) } else if w < TIGHT { TIGHT_HEAD } else { HEAD };
        rect(body.left(), body.top() + inset, z, z)
    }
    /// The cover of a page head, unless it is still on its way from the card that opened the page.
    pub fn hero_cover(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, round: bool, fallback: Icon) {
        if !self.v.rendering_old {
            self.v.hero_current = Some((self.route.clone(), a));
            if let Some(b) = self.v.morph_back.as_mut().filter(|b| b.dest == self.route && b.hero.is_none()) {
                b.hero = Some(a)
            }
        }
        if !self.morph_hides_hero(ui.ctx.time) {
            self.cover(ui, a, art, round, fallback);
            if !self.v.rendering_old {
                self.artwork_button(ui, a, art, round, false);
            }
        }
    }

    pub fn artwork_button(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, round: bool, gallery: bool) {
        if art.sources.is_empty() || !ui.clip.intersects(&a) {
            return;
        }
        let (r, hover) = hit(ui, "enlarge-artwork", a, tr("Enlarge artwork"));
        if hover > 0.01 || r.focused {
            let alpha = if r.focused { 1. } else { hover };
            let b = Rect::from_center_size(a.center(), Vec2::splat(42.));
            let mut p = ui.painter();
            p.fill(b, Corner::Capsule, Color::black(0.65 * alpha));
            p.icon(b.center(), 22., Icon::ArrowsOut, WHITE.fade(alpha));
        }
        if r.clicked() {
            self.open_artwork_preview(ui.ctx, a, art, round, gallery);
        }
    }

    /// Opens the interactive zoom/pan artwork preview modal from `source`.
    pub fn open_artwork_preview(&mut self, ctx: &mut Context, source: Rect, art: &ImageSet, round: bool, gallery: bool) {
        if art.sources.is_empty() {
            return;
        }
        self.v.enlarged_art = Some(ArtworkPreview::new(art.clone(), source, round, gallery, ctx.time));
        ctx.set_focus(None);
        ctx.request_repaint();
    }

    pub fn artwork_view(&mut self, ctx: &mut Context) {
        let Some(mut view) = self.v.enlarged_art.take() else { return };
        // The first click opened the image preview, so it owns the second press.
        if !view.gallery && view.closing.is_none() && !self.v.expanded
            && self.route.uri().starts_with("spotify:album:") && self.audio.now_playing.is_some()
            && ctx.input.double_clicked && ctx.input.pointer.is_some_and(|p| view.source.contains(p))
            && (view.zoom - 1.0).abs() < 0.01
        {
            let side = artwork_lightbox_side(ctx.screen);
            let dest = Rect::from_center_size(ctx.screen.center() - vec2(0., 16.), Vec2::splat(side))
                .clamp_inside(ctx.screen.shrink2(vec2(42., 56.)));
            if !ctx.input.pointer.is_some_and(|p| dest.contains(p)) {
                self.expand_player();
                ctx.set_focus(None);
                ctx.request_repaint();
                return;
            }
        }
        let screen = ctx.screen;
        let now = ctx.time;
        let reduce = ctx.theme.reduce_motion;
        let t = match view.closing {
            Some((start, from)) => from * (1. - stage::phase(now, start, 0.20)),
            None if reduce => 1.,
            None => stage::phase(now, view.opened, 0.28),
        };
        if view.closing.is_some() && (reduce || t <= 0.001) {
            ctx.request_repaint();
            return;
        }
        if t < 1. || view.closing.is_some() {
            ctx.request_repaint();
        }
        let side = artwork_lightbox_side(screen);
        let dest = Rect::from_center_size(screen.center() - vec2(0., 16.), Vec2::splat(side))
            .clamp_inside(screen.shrink2(vec2(42., 56.)));
        let layer = ctx.layer(Id::new("artwork-view"), Order::Popup);
        let mut ui = Ui::new(ctx, layer, Id::new("photo"), screen);
        {
            let mut p = ui.painter();
            if !reduce && t > 0.01 {
                p.blur(screen, 0., 14. * t);
            }
            p.fill(screen, 0., Color::black(0.62 * t));
        }

        // Smooth zoom and spring-back tilt before painting.
        let old_zoom = view.zoom;
        if reduce {
            view.zoom = view.target_zoom;
        } else if (view.zoom - view.target_zoom).abs() > 0.002 {
            view.zoom += (view.target_zoom - view.zoom) * 0.26;
            ui.ctx.request_repaint();
        } else {
            view.zoom = view.target_zoom;
        }
        if view.target_zoom <= 1.001 && !view.dragging {
            if reduce || view.pan.length() < 0.35 {
                view.pan = Vec2::ZERO;
            } else {
                view.pan = view.pan * 0.76;
                ui.ctx.request_repaint();
            }
        } else if (view.zoom - old_zoom).abs() > 1e-4 {
            view.pan = clamp_artwork_pan(view.pan, dest, view.zoom);
        }
        if !view.dragging {
            if reduce || view.tilt.length() < 0.2 {
                view.tilt = Vec2::ZERO;
            } else {
                view.tilt = view.tilt * 0.78;
                ui.ctx.request_repaint();
            }
        }

        let area = self.preview_picture(&mut ui, &view, dest, t);
        let bar_w = 176.;
        let bar_h = 34.;
        let bar = rect(
            (area.center().x - bar_w * 0.5).clamp(screen.left() + 12., (screen.right() - bar_w - 12.).max(screen.left() + 12.)),
            (area.bottom() + 14.).min(screen.bottom() - bar_h - 12.),
            bar_w,
            bar_h,
        );
        let button = Rect::from_center_size(vec2(area.right() - 18., area.top() + 18.), Vec2::splat(32.));

        // Scroll-wheel zoom and keyboard shortcuts while open.
        let set_zoom = |view: &mut ArtworkPreview, next_zoom: f32, focus: Vec2| {
            if !next_zoom.is_finite() {
                return false;
            }
            let clamped = next_zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM);
            if (clamped - view.target_zoom).abs() > 1e-4 {
                view.pan = artwork_zoom_around(view.pan, area, view.target_zoom, clamped, focus);
                view.target_zoom = clamped;
                if clamped <= 1.001 {
                    view.pan = Vec2::ZERO;
                }
                true
            } else {
                false
            }
        };

        let mut close = false;
        if view.closing.is_none() {
            let scroll_y = ui.ctx.input.scroll.y;
            if scroll_y != 0. {
                let focus = ui.ctx.input.pointer.filter(|p| area.contains(*p)).unwrap_or(area.center());
                let factor = (1.0 + scroll_y / 280.0).clamp(0.75, 1.35);
                let next = view.target_zoom * factor;
                if set_zoom(&mut view, next, focus) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('+')) || ui.ctx.input.take_key(Key::Char('=')) {
                let next = view.target_zoom + 0.35;
                if set_zoom(&mut view, next, area.center()) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('-')) {
                let next = view.target_zoom - 0.35;
                if set_zoom(&mut view, next, area.center()) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('0')) {
                view.target_zoom = 1.0;
                view.pan = Vec2::ZERO;
                ui.ctx.request_repaint();
            }
            if view.zoom > 1.01 {
                let step = 48.;
                let mut delta = Vec2::ZERO;
                if ui.ctx.input.take_key(Key::Left) { delta.x += step; }
                if ui.ctx.input.take_key(Key::Right) { delta.x -= step; }
                if ui.ctx.input.take_key(Key::Up) { delta.y += step; }
                if ui.ctx.input.take_key(Key::Down) { delta.y -= step; }
                if delta != Vec2::ZERO {
                    view.pan = clamp_artwork_pan(view.pan + delta, area, view.zoom);
                    ui.ctx.request_repaint();
                }
            }
        }

        // Interactive drag/pan/inspect and double-click zoom on the artwork surface.
        let art_r = ui.interact(ui.make_id("artwork-surface"), area, Sense::Drag);
        if view.closing.is_none() {
            if art_r.pressed {
                view.dragging = true;
                view.drag_moved = false;
            }
            if art_r.held {
                view.dragging = true;
                if art_r.delta.length() > 0.5 {
                    view.drag_moved = true;
                }
                if view.zoom > 1.01 {
                    view.pan = clamp_artwork_pan(view.pan + art_r.delta, area, view.zoom);
                }
                if !reduce {
                    let pull = if view.zoom > 1.01 { 0.08 } else { 0.24 };
                    view.tilt = vec2(
                        (view.tilt.x + art_r.delta.x * pull).clamp(-18., 18.),
                        (view.tilt.y + art_r.delta.y * pull).clamp(-18., 18.),
                    );
                }
                ui.ctx.cursor = rust_glass::context::Cursor::Grab;
                ui.ctx.request_repaint();
            } else {
                view.dragging = false;
                if art_r.hovered && !button.contains(ui.ctx.pointer_or(Vec2::ZERO)) {
                    ui.ctx.cursor = if view.zoom > 1.01 {
                        rust_glass::context::Cursor::Grab
                    } else {
                        rust_glass::context::Cursor::Pointer
                    };
                }
            }
            if art_r.double_clicked && !button.contains(ui.ctx.pointer_or(Vec2::ZERO)) {
                let focus = art_r.pointer.unwrap_or(area.center());
                let next = if view.target_zoom > 1.15 { 1.0 } else { ARTWORK_DOUBLE_CLICK_ZOOM };
                set_zoom(&mut view, next, focus);
                ui.ctx.request_repaint();
            }
        }

        // Floating zoom toolbar below the artwork.
        ui.opacity = t;
        {
            let mut p = ui.painter();
            p.fill(bar, Corner::Capsule, Color::black(0.76));
            p.stroke(bar, Corner::Capsule, 1., Color::white(0.16));
        }
        let can_out = view.target_zoom > ARTWORK_MIN_ZOOM + 0.01;
        let can_in = view.target_zoom < ARTWORK_MAX_ZOOM - 0.01;
        let out_rect = sub(bar, 4., 2., 34., bar_h - 4.);
        let in_rect = sub(bar, bar_w - 38., 2., 34., bar_h - 4.);
        let pct_rect = sub(bar, 40., 2., bar_w - 80., bar_h - 4.);
        let prev_op = ui.opacity;
        ui.opacity = prev_op * if can_out { 1. } else { 0.4 };
        if icon(&mut ui, "artwork-zoom-out", out_rect, Icon::Minus, tr("Zoom out"), false) && can_out {
            let next = view.target_zoom - 0.35;
            set_zoom(&mut view, next, area.center());
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op;
        let pct_label = format!("{}%", (view.target_zoom * 100.).round() as i32);
        let (pct_r, pct_h) = hit(&mut ui, "artwork-zoom-reset", pct_rect, tr("Reset zoom"));
        if pct_h > 0.01 && can_out {
            ui.painter().fill(pct_rect, Corner::Capsule, Color::white(0.12 * pct_h));
        }
        center(&mut ui, pct_rect, &pct_label, 12.5, Weight::Semibold, WHITE);
        if pct_r.clicked() && can_out {
            view.target_zoom = 1.0;
            view.pan = Vec2::ZERO;
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op * if can_in { 1. } else { 0.4 };
        if icon(&mut ui, "artwork-zoom-in", in_rect, Icon::Plus, tr("Zoom in"), false) && can_in {
            let next = view.target_zoom + 0.35;
            set_zoom(&mut view, next, area.center());
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op;

        // Top-right close button on the artwork frame.
        ui.painter().fill(button, Corner::Capsule, Color::black(0.82));
        if icon(&mut ui, "close", button, Icon::Close, tr("Close artwork"), false) {
            close = true;
        }

        // Click outside artwork and zoom toolbar closes the preview.
        let outside_click = ui.ctx.input.pressed
            && ui.ctx.input.pointer.is_some_and(|p| !area.contains(p) && !bar.contains(p) && !button.contains(p));
        if view.closing.is_none() && (close || outside_click || ui.ctx.input.take_key(Key::Escape) || ui.ctx.input.take_back()) {
            view.closing = Some((now, t));
            view.dragging = false;
            ui.ctx.set_focus(None);
            ui.ctx.request_repaint();
        }
        self.v.enlarged_art = Some(view);
    }

    /// Cover, name, facts and actions within the height of the cover.
    fn head(&mut self, ui: &mut Ui, h: &Head, order: Option<&[usize]>) {
        if css::spotify() {
            return self.spotify_head(ui, h, order);
        }
        let tight = ui.available_width() < TIGHT;
        let (z, gap, size, line) = if tight { (TIGHT_HEAD, 16., 22., 28.) } else { (HEAD, 24., 30., 40.) };
        let a = row(ui, z);
        self.hero_cover(ui, sub(a, 0., 0., z, z), h.art, h.round, if h.liked { Icon::Heart } else { Icon::Music });
        let b = Rect { min: vec2(a.left() + z + gap, a.top()), max: a.max };
        let w = b.width();
        self.head_title(ui, sub(b, 0., 0., w, line), &css::cased(h.title), size, h.verified);
        let mut y = line;
        if !h.artists.is_empty() {
            let t = Track { artists: h.artists.to_vec(), ..Default::default() };
            self.artist_line(ui, ui.make_id("by"), sub(b, 0., y, w, 20.), &t, 14.);
            y += 20.;
        }
        let mut x = 0.;
        if !h.owner.is_empty() {
            x = ui.ctx.measure(h.owner, 14., Weight::Regular).x;
            if link_text_ex(ui, "owner", sub(b, 0., y, w, 20.), h.owner, 14., Weight::Regular, MUTED).0 {
                self.go(Route::User(format!("spotify:user:{}", h.owner_id)))
            }
        }
        let more = if x > 0. && !h.facts.is_empty() { " · " } else { "" };
        text(ui, sub(b, x, y, w - x, 20.), &format!("{more}{}", h.facts.join(" · ")), 14., Weight::Regular, MUTED);
        self.actions(ui, sub(b, 0., z - 44., w, 44.), h, order)
    }
    /// The head of a page without songs: a cover and a name, in one of two `sizes`. Returns what is
    /// next to the cover, its height, and where the lines under the name begin.
    fn small_head(&mut self, ui: &mut Ui, cover: (&ImageSet, bool, Icon), kind: &str, title: &str, sizes: (f32, f32)) -> (Rect, f32, f32) {
        if css::spotify() {
            let below = 92.;
            return (self.poster(ui, cover, kind, title, false, below), below, 0.);
        }
        let tight = ui.available_width() < TIGHT;
        let (z, gap, size, line) = if tight { (TIGHT_HEAD, 16., sizes.1, 28.) } else { (HEAD, 24., sizes.0, 40.) };
        let a = row(ui, z);
        self.hero_cover(ui, sub(a, 0., 0., z, z), cover.0, cover.1, cover.2);
        let b = Rect { min: vec2(a.left() + z + gap, a.top()), max: a.max };
        self.head_title(ui, sub(b, 0., 0., b.width(), line), title, size, false);
        (b, z, line)
    }
    fn head_title(&mut self, ui: &mut Ui, a: Rect, title: &str, size: f32, verified: bool) {
        let name = sub(a, 0., 0., a.width() - if verified { 32. } else { 0. }, a.height());
        text(ui, name, title, size, Weight::Bold, WHITE);
        let full = ui.ctx.measure(title, size, Weight::Bold).x;
        if verified {
            verified_badge(ui, vec2(a.left() + full.min(name.width()) + 18., a.center().y + 1.), size * 0.74)
        }
        if full > name.width() {
            let r = ui.interact(ui.make_id("name"), name, Sense::Hover);
            if r.hovered {
                tooltip(ui.ctx, r.id, name, title)
            }
        }
    }
    /// Play, shuffle, save and more, left-aligned in `a`. Its height is that of the play button.
    pub fn actions(&mut self, ui: &mut Ui, a: Rect, h: &Head, order: Option<&[usize]>) {
        let (name, uri, raw) = (h.rows.name, h.rows.uri, h.rows.tracks);
        // Materialize the ordered tracks only when a button starts playback.
        let tracks = || -> std::borrow::Cow<'_, [Track]> {
            match order {
                Some(o) => std::borrow::Cow::Owned(o.iter().filter_map(|&i| raw.get(i).cloned()).collect()),
                None => std::borrow::Cow::Borrowed(raw),
            }
        };
        let len = order.map_or(raw.len(), <[usize]>::len);
        let (label, context) = self.likes_context(name, uri);
        let (label, context) = order.and_then(|_| self.found_context(&label, &context)).unwrap_or((label, context));
        let on = self.audio.is_context_active(&context);
        let (flat, z) = (css::spotify(), a.height());
        let mid = |x: f32, w: f32, h: f32| sub(a, x, (z - h) * 0.5, w, h);
        // Buttons without words, and the step from one to the next.
        let (side, step) = if flat { (48., 52.) } else { (40., 44.) };
        let mut x = 0.;
        // A search may leave nothing to play. The buttons stay in their place.
        if !raw.is_empty() {
            let enabled = ui.enabled;
            ui.enabled &= len > 0;
            let pressed = if flat && self.mixes(&context) {
                mixer::mix_play(ui, mid(0., z, z), on && self.audio.is_playing(), on && self.audio.audio_loading)
            } else {
                play(ui, "context", mid(0., z, z), on && self.audio.is_playing(), on && self.audio.audio_loading)
            };
            if pressed {
                if on { self.toggle() } else { self.start_collection(&label, &context, &tracks(), None) }
            }
            x = z + if flat { 20. } else { 14. };
            // Episodes have an order, and one song has nothing to shuffle.
            if raw.len() > 1 && !uri.starts_with("spotify:show:") {
                if icon(ui, "random", mid(x - 4., side, side), Self::shuffle_style_icon(self.shuffle_mode()), tr("Shuffle"), on && self.audio.shuffle) {
                    if on {
                        self.toggle_shuffle_active()
                    } else if flat && self.mixes(&context) {
                        self.request_mix_action(mixer::MixAction::ShuffleList(name.into(), uri.into(), tracks().into_owned(), ui.ctx.frame as usize % len), ui.ctx);
                    } else {
                        self.start_collection(&label, &context, &tracks(), Some(ui.ctx.frame as usize % len));
                    }
                }
                x += if flat { step } else { 46. }
            }
            if uri.starts_with("spotify:album:") || uri.starts_with("spotify:playlist:") || is_liked(uri) {
                if icon(ui, "queue-all", mid(x - 4., side, side), Icon::Queue, tr("Add to queue"), false) {
                    let list = tracks();
                    self.queue_tracks_batch(ui.ctx, &list);
                }
                x += if flat { step } else { 44. };
            }
            ui.enabled = enabled;
        }
        if let Some(kind) = h.saves {
            let saved = self.saved(uri);
            let label = match (matches!(kind, LibraryKind::Artist | LibraryKind::Show), saved) {
                (true, true) => tr("Following"),
                (true, false) => tr("Follow"),
                (false, true) => tr("Saved"),
                (false, false) => tr("Save"),
            };
            let i = match (flat, saved) {
                (true, true) => Icon::CheckCircle,
                (true, false) => Icon::PlusCircle,
                (false, true) => Icon::Check,
                (false, false) => Icon::Plus,
            };
            // In the smallest window with a side panel the words would push the menu out of the page.
            let save_w = button_width(ui, label, 14., 51., 116.);
            let words = !flat && a.width() >= x + save_w + 48.;
            // People and podcasts are followed, which has a word there too.
            let follow = flat && matches!(kind, LibraryKind::Artist | LibraryKind::Show);
            let follow_w = ui.ctx.measure(label, 14., Weight::Bold).x + 32.;
            let pressed = if follow { outline(ui, "save", mid(x + 4., follow_w, 32.), label) } else if words { pill(ui, "save", mid(x, save_w, 36.), label, Some(i), false) } else { icon(ui, "save", mid(x, side, side), i, label, saved) };
            if pressed {
                let item = LibraryItem { name: name.into(), uri: uri.into(), kind, art: h.art.clone(), ..Default::default() };
                self.change(ui.ctx, Change::Save(item, !saved))
            }
            x += if follow { follow_w + 16. } else if words { save_w + 8. } else { step };
        }
        if icon(ui, "more", mid(x, side, side), Icon::Ellipsis, tr("More options"), false) {
            self.popup(ui.ctx, Menu::Details(uri.into(), name.into(), h.own))
        }
    }
    /// Running text cut to a few lines, with a way to read the rest.
    fn blurb(&mut self, ui: &mut Ui, key: &str, s: &str, lines: usize) {
        let w = ui.available_width().min(680.);
        let open = self.v.opened.contains(key);
        let short = clamp(ui, s, 13.5, Weight::Regular, w, lines);
        let whole = ui.layout_text(s, &TextStyle::new(13.5).wrap(w));
        let l = if open { whole.clone() } else { short.clone() };
        let a = row(ui, l.size.y);
        ui.painter().text(a.min, &l, MUTED);
        if whole.size.y > short.size.y + 1. {
            let a = row(ui, 24.);
            if link_text_ex(ui, ("read", key), a, if open { tr("Show less") } else { tr("Show more") }, 13., Weight::Semibold, WHITE).0 && !self.v.opened.remove(key) {
                self.v.opened.insert(key.into());
            }
        }
    }
    /// The first rows, and the rest in place when asked for.
    fn some_rows(&mut self, ui: &mut Ui, list: Rows, few: usize) {
        let (all, key) = (list.tracks.len(), format!("{:?}", self.route));
        let open = self.v.opened.contains(&key);
        let art = ui.available_width() >= TIGHT;
        self.rows(ui, Rows { limit: if open { usize::MAX } else { few }, art, ..list });
        if all > few {
            ui.space(8.);
            let label = if open {
                tr("Show fewer").to_string()
            } else {
                tf("Show all {count} songs", &[("count", &all.to_string())])
            };
            let w = ui.ctx.measure(&label, 13., Weight::Semibold).x + 28.;
            let a = row(ui, 32.);
            if chip(ui, ("all", &key), sub(a, 0., 0., w, 32.), &label, 13., false) && !self.v.opened.remove(&key) {
                self.v.opened.insert(key);
            }
        }
    }
    fn episodes(&mut self, ui: &mut Ui, s: &ShowPage, tracks: &[Track]) {
        section_title(ui, if s.show.is_audiobook { tr("Chapters") } else { tr("Episodes") });
        ui.space(4.);
        if s.episodes.is_empty() {
            state(ui, Icon::Mic, tr("Nothing here yet"), tr("New episodes show up on this page"), None);
        }
        let top = ui.next_pos().y;
        self.locate_song(ui, tracks, None, s.episodes.len().min(tracks.len()), top, 68.);
        for (i, (e, t)) in s.episodes.iter().zip(tracks).enumerate() {
            let b = sub(row(ui, 68.), 0., 0., ui.available_width(), 66.);
            if !ui.clip.intersects(&b) {
                continue;
            }
            self.v.right_targets.push((b, Menu::track(t.clone(), None)));
            let r = row_hit(ui, ("episode", &e.uri), b, &e.name);
            let on = self.current(&e.uri);
            let inside = r.hovered || self.over(ui, b);
            let h = self.extra.row_hover(ui.ctx, r.id, inside);
            ui.painter().fill(b, 14., tone(0.075 * h).lerp(accent_color().fade(0.13), on as u8 as f32));
            self.highlight_song(ui, t, i, b);
            self.cover(ui, sub(b, 8., 7., 52., 52.), &e.art, false, Icon::Mic);
            let w = b.width() - 76. - 64.;
            text(ui, sub(b, 76., 12., w, 22.), &e.name, 15., Weight::Semibold, if on { accent_color() } else { text_color() });
            text(ui, sub(b, 76., 35., w, 20.), &self.episode_facts(e), 13., Weight::Regular, MUTED);
            let old = ui.opacity;
            if !on {
                ui.opacity *= h
            }
            let pressed = play(ui, ("play", i), sub(b, b.width() - 52., 14., 38., 38.), self.playing(&e.uri), on && self.audio.audio_loading);
            ui.opacity = old;
            if pressed {
                self.play_index(&s.show.name, &s.show.uri, tracks, i, ui.ctx.time)
            } else if r.clicked() {
                self.open(ui.ctx, &e.uri)
            } else if r.secondary_clicked {
                self.popup(ui.ctx, Menu::track(t.clone(), None))
            }
        }
        self.episode_paging(ui, s, 40)
    }
    /// Podcasts start with the oldest episode. Their route offset counts from
    /// there, so "newer" is the way forward and "older" is the way back.
    fn episode_paging(&mut self, ui: &mut Ui, s: &ShowPage, size: u64) {
        if !s.show.is_podcast || self.episode_sort_for(&s.show.uri) == EpisodeSort::Newest {
            return self.paging(ui, s.next_offset, size);
        }
        let Route::Item(uri, at) = self.route.clone() else {
            return;
        };
        let older = (at > 0).then(|| at.saturating_sub(size));
        let newer = s.next_offset.filter(|n| *n > at);
        if older.is_none() && newer.is_none() {
            return;
        }
        ui.space(24.);
        let a = row(ui, 32.);
        let mut x = 0.;
        if let Some(n) = older {
            if chip(ui, "older", sub(a, x, 0., 88., 32.), tr("Older"), 13., false) {
                self.go(Route::Item(uri.clone(), n));
            }
            x += 96.;
        }
        if let Some(n) = newer {
            if chip(ui, "newer", sub(a, x, 0., 88., 32.), tr("Newer"), 13., false) {
                self.go(Route::Item(uri, n));
            }
        }
    }
    fn episode_facts(&self, e: &podcast::Episode) -> String {
        let video = if e.is_video { tr("plays as audio") } else { "" };
        [day(&e.release_date, true), format_duration_long(e.duration_ms), video.into()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
    }
    fn episode(&mut self, ui: &mut Ui, e: &podcast::Episode) {
        ui.spacing = 0.;
        let title = if e.name.is_empty() { tr("Untitled") } else { &e.name };
        let (b, z, line) = self.small_head(ui, (&e.art, false, Icon::Mic), tr("Episode"), title, (26., 20.));
        let w = b.width();
        let quiet = if css::spotify() { WHITE } else { MUTED };
        if link_text_ex(ui, "show", sub(b, 0., line, w, 20.), &e.show_name, 14., Weight::Regular, quiet).0 {
            self.open(ui.ctx, &e.show_uri)
        }
        text(ui, sub(b, 0., line + 20., w, 20.), &self.episode_facts(e), 14., Weight::Regular, quiet);
        let t = e.as_track();
        let c = sub(b, 0., z - 44., w, 44.);
        let on = self.current(&e.uri);
        if play(ui, "play", sub(c, 0., 0., 44., 44.), self.playing(&e.uri), on && self.audio.audio_loading) {
            if on { self.toggle() } else { self.single(&t) }
        }
        let queue = button_width(ui, tr("Add to queue"), 14., 51., 134.).min(c.width() - 142.);
        if pill(ui, "queue", sub(c, 58., 4., queue, 36.), tr("Add to queue"), Some(Icon::Queue), false) {
            self.queue_track_active(&t, false);
            ui.ctx.toast(Some(Icon::Check), tr("Added to queue"))
        }
        self.heart(ui, "like", sub(c, queue + 64., 4., 36., 36.), &t, 1.);
        if icon(ui, "more", sub(c, queue + 102., 2., 40., 40.), Icon::Ellipsis, tr("More options"), false) {
            self.popup(ui.ctx, Menu::track(t, None))
        }
        ui.space(20.);
        if !e.playable {
            para(ui, tr("This title may need a separate purchase or subscription."));
            ui.space(12.);
        }
        para(ui, &strip_html(&e.description))
    }
    /// Newer and older pages of a list that comes in pieces of `size`.
    fn paging(&mut self, ui: &mut Ui, next: Option<u64>, size: u64) {
        let (at, route): (u64, Box<dyn Fn(u64) -> Route>) = match self.route.clone() {
            Route::Item(u, n) => (n, Box::new(move |i| Route::Item(u.clone(), i))),
            Route::Recents(n) => (n, Box::new(Route::Recents)),
            _ => return,
        };
        let older = next.filter(|n| *n > at);
        if at == 0 && older.is_none() {
            return;
        }
        ui.space(24.);
        let a = row(ui, 32.);
        let newer = button_width(ui, tr("Newer"), 13., 28., 88.);
        if at > 0 && chip(ui, "newer", sub(a, 0., 0., newer, 32.), tr("Newer"), 13., false) {
            self.go(route(at.saturating_sub(size)))
        }
        if let Some(n) = older {
            let older = button_width(ui, tr("Older"), 13., 28., 88.);
            if chip(ui, "older", sub(a, if at > 0 { newer + 8. } else { 0. }, 0., older, 32.), tr("Older"), 13., false) {
                self.go(route(n))
            }
        }
    }

    // ----- home, recents, people -----

    fn home(&mut self, ui: &mut Ui, route: &Route, id: &str, p: Option<&Page>) {
        let h = match p {
            Some(Page::Home(h)) => Some(h),
            _ => None,
        };
        if let Some(h) = h.filter(|h| !h.chips.is_empty()) {
            self.v.chips = h.chips.clone();
        }
        ui.spacing = 0.;
        let mut chips: Vec<_> = self.v.chips.iter().map(|c| (c.id.clone(), tr(&c.label).to_string())).collect();
        if !chips.iter().any(|c| c.0.is_empty()) {
            chips.insert(0, (String::new(), tr("All").into()))
        }
        let labels: Vec<_> = chips.iter().map(|c| c.1.as_str()).collect();
        if !self.extra.minimal_view {
            self.discover_button(ui, &labels);
        }
        let active = chips.iter().position(|c| c.0 == id).unwrap_or(0);
        if let Some(n) = self.choices(ui, "facets", &labels, active) {
            let target = Route::Home(chips[n].0.clone());
            if let Some(h) = h {
                self.v.home_prev = Some(h.clone());
                self.v.home_dir = if n >= active { 1. } else { -1. };
                self.v.home_at = ui.ctx.time;
            }
            // Only the cards below slide: the facet buttons stay still.
            self.v.next_transition = Some(Transition::None);
            self.go(target);
            return;
        }
        ui.space(if self.extra.minimal_view { 22. } else { 16. });
        if id.is_empty() {
            self.releases_seen();
        }
        if id.is_empty() && !self.favorite_artists().is_empty() {
            let favorites = self.favorite_artists().to_vec();
            self.shelf_strip(ui, tr("Favorite artists"), &favorites);
            ui.space(if self.extra.minimal_view { 18. } else { 12. });
        }
        let Some(h) = h else { return self.pending(ui, route) };
        if h.sections.is_empty() {
            self.v.home_prev = None;
            state(ui, Icon::Music, tr("Nothing in this category yet"), tr("Choose another one above"), None);
            return;
        }
        if self.extra.home_sections(h).is_empty() {
            self.v.home_prev = None;
            state(ui, Icon::Music, tr("You turned off every section"), tr("Settings bring them back"), None);
            return;
        }
        let w = ui.available_width();
        let top = ui.next_pos().y;
        let reduce = self.extra.reduce || ui.ctx.theme.reduce_motion;
        let switching = self.v.home_prev.is_some();
        let dir = if self.v.home_dir == 0. { 1. } else { self.v.home_dir };
        let x = if switching && !reduce {
            ((ui.ctx.time - self.v.home_at) / 0.24).clamp(0., 1.) as f32
        } else {
            1.
        };
        if x < 1. {
            ui.ctx.request_repaint();
        }
        let ease_out = |v: f32| {
            let v = v.clamp(0., 1.);
            1. - (1. - v).powi(3)
        };
        // The same timing as page switches: the old body leaves first and the
        // new one slides in from the side the chosen button points at.
        let out = ease_out(x / 0.26);
        let inn = ease_out((x - 0.20) / 0.80);
        let old_dx = if switching && !reduce { -dir * 8. * out } else { 0. };
        let new_dx = if switching && !reduce { dir * 16. * (1. - inn) } else { 0. };
        let old_alpha = if switching && !reduce { 1. - out } else { 0. };
        let new_alpha = if switching && !reduce { inn } else { 1. };
        let entered = self.v.entered;
        if switching {
            self.v.entered = f64::NEG_INFINITY;
        }
        let mut old_h = 0.;
        if old_alpha > 0.001 {
            if let Some(prev) = self.v.home_prev.clone() {
                old_h = self.home_layer(ui, &prev, vec2(old_dx, 0.), old_alpha, top, w, 0);
            }
        }
        let new_h = self.home_layer(ui, h, vec2(new_dx, 0.), new_alpha, top, w, 1);
        self.v.entered = entered;
        ui.allocate(vec2(w, new_h.max(old_h)));
        if x >= 1. {
            self.v.home_prev = None;
        }
    }
    fn home_body(&mut self, ui: &mut Ui, h: &HomeData) {
        let sections = self.extra.home_sections(h);
        let shown = sections.len();
        let mut first = 0;
        for (n, (s, grid)) in sections.into_iter().enumerate() {
            if !grid {
                self.shelf_strip(ui, &s.title, &s.cards);
                continue;
            }
            if n > 0 {
                ui.space(if self.extra.minimal_view { 28. } else { 20. });
            }
            let cols = columns(ui);
            let n = s.cards.len();
            let n = if n > cols { n - n % cols } else { n };
            let cells_h = if css::spotify() { 58. } else { ENTRY };
            for (i, b) in cells(ui, n, cols, vec2(12., 8.), cells_h) {
                let c = &s.cards[i];
                self.entry(ui, first + i, b, c, self.audio.is_context_active(&c.uri))
            }
            first += n;
        }
        if self.extra.minimal_view && h.sections.len() > shown {
            ui.space(26.);
            let a = row(ui, 36.);
            let btn_label = tr("Show full view");
            let btn_w = (ui.ctx.measure(btn_label, 12.5, Weight::Semibold).x + 28.).clamp(112., 180.);
            text(
                ui,
                sub(a, 0., 0., (a.width() - btn_w - 12.).max(40.), 36.),
                tr("Minimal View · extra recommendations are hidden (Alt+Z)"),
                12.5,
                Weight::Regular,
                faint_color(),
            );
            if chip(ui, "minimal-home-exit", sub(a, a.width() - btn_w, 3., btn_w, 30.), btn_label, 12.5, false) {
                self.toggle_minimal_view(ui.ctx);
            }
        }
    }
    /// A Home facet's cards below the fixed line of buttons, moved and faded while switching.
    fn home_layer(
        &mut self,
        ui: &mut Ui,
        h: &HomeData,
        off: Vec2,
        alpha: f32,
        top: f32,
        w: f32,
        tag: u8,
    ) -> f32 {
        let (layer, id, clip, mask, opacity, surface) =
            (ui.layer, ui.id, ui.clip, ui.mask, ui.opacity, ui.surface);
        let mut dui = Ui::new(
            ui.ctx,
            layer,
            id.with(("home-layer", tag)),
            rect(ui.max_rect.min.x + off.x, top + off.y, w, 6000.),
        );
        dui.clip = clip;
        dui.mask = mask;
        dui.opacity = opacity * alpha;
        dui.surface = surface;
        dui.spacing = 0.;
        dui.enabled = tag == 1;
        self.home_body(&mut dui, h);
        dui.used().height()
    }
    /// Quick discover at the end of the line that `labels` are about to fill, if there is room.
    fn discover_button(&mut self, ui: &mut Ui, labels: &[&str]) {
        let Some(seed) = self.discover_seed() else { return };
        let label = tr("Quick discover");
        let w = ui.ctx.measure(label, 13.5, Weight::Semibold).x + 52.;
        let taken: f32 = choice_widths(ui, labels).iter().map(|w| w + 8.).sum();
        let line = ui.available_width();
        if taken + 12. + w > line {
            return;
        }
        let at = ui.next_pos();
        if pill(ui, "discover", rect(at.x + line - w, at.y, w, 32.), label, Some(Icon::Wave), false) {
            self.start_discover(ui.ctx, seed)
        }
    }
    /// A line of choices, one of them taken. Returns another one when it is pressed.
    fn choices(&mut self, ui: &mut Ui, key: &'static str, labels: &[&str], on: usize) -> Option<usize> {
        let widths = choice_widths(ui, labels);
        let at = flow(&widths, 8., ui.available_width());
        let a = row(ui, 32. + 40. * at.last().map_or(0, |p| p.1) as f32);
        let mut picked = None;
        for (n, label) in labels.iter().enumerate() {
            let b = sub(a, at[n].0, at[n].1 as f32 * 40., widths[n], 32.);
            if chip(ui, (key, label), b, label, 13.5, n == on) && n != on {
                picked = Some(n)
            }
        }
        picked
    }
    /// What was played, day by day.
    fn recents(&mut self, ui: &mut Ui, from: u64, r: &RecentsPage) {
        ui.spacing = 0.;
        page_title(ui, tr("Recents"));
        if r.items.is_empty() && from == 0 {
            state(ui, Icon::Clock, tr("Nothing played yet"), tr("What you play shows up here"), None);
            return;
        }
        let cols = columns(ui);
        let song = self.audio.now_playing.as_ref().map_or("", |t| &t.uri);
        let now = playing_now(&r.items, song, &self.audio.context_uri);
        let mut before = 0;
        for group in r.items.chunk_by(|a, b| day(&a.added_at, false) == day(&b.added_at, false)) {
            let title = day(&group[0].added_at, false);
            ui.space(20.);
            section_title(ui, if title.is_empty() { tr("Earlier") } else { &title });
            ui.space(8.);
            let cells_h = if css::spotify() { 58. } else { ENTRY };
            for (n, b) in cells(ui, group.len(), cols, vec2(12., 8.), cells_h) {
                let i = &group[n];
                let round = i.kind == EntityKind::Artist;
                let c = Card { uri: i.uri.clone(), kind: i.kind, title: i.title.clone(), subtitle: i.subtitle.clone(), art: i.art.clone(), color: i.color, round, track: None };
                self.entry(ui, before + n, b, &c, now == Some(before + n))
            }
            before += group.len();
        }
        self.paging(ui, r.next_offset, 50)
    }
    fn user(&mut self, ui: &mut Ui, route: &Route, p: &UserProfileView) {
        if css::spotify() {
            return self.spotify_user(ui, route, p);
        }
        ui.spacing = 0.;
        let name = [&p.display_name, &p.username].into_iter().find(|n| !n.is_empty()).map_or(tr("Listener"), String::as_str);
        let (b, z, line) = self.small_head(ui, (&p.image, true, Icon::User), tr("Profile"), name, (30., 22.));
        let w = b.width();
        let lists = p.total_public_playlists.max(p.public_playlists.len() as u64);
        let facts = tf(
            "{followers} followers, {following} following, {playlists} public playlists",
            &[
                ("followers", &format_count(p.followers)),
                ("following", &format_count(p.following)),
                ("playlists", &format_count(lists)),
            ],
        );
        text(ui, sub(b, 0., line, w, 20.), &facts, 14., Weight::Regular, MUTED);
        let about = [&p.pronouns, &p.location].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
        text(ui, sub(b, 0., line + 20., w, 20.), &about, 14., Weight::Regular, MUTED);
        if !p.is_current_user {
            let on = p.is_following;
            if pill(ui, "follow", sub(b, 0., z - 40., 126., 36.), if on { tr("Following") } else { tr("Follow") }, Some(if on { Icon::Check } else { Icon::Plus }), false) {
                let uri = match route {
                    Route::User(u) if p.uri.is_empty() => u.clone(),
                    _ => p.uri.clone(),
                };
                self.change(ui.ctx, Change::Follow(uri, !on))
            }
        }
        self.profile_shelves(ui, p);
    }

    /// What a listener shows below the header of their profile.
    fn profile_shelves(&mut self, ui: &mut Ui, p: &UserProfileView) {
        let bio = strip_html(&p.bio);
        if !bio.is_empty() {
            ui.space(12.);
            self.blurb(ui, "bio", &bio, 3)
        }
        if !p.top_artists.is_empty() {
            self.shelf_strip_with(
                ui,
                tr("Top artists this month"),
                Some(tr("Only visible to you")),
                &p.top_artists,
            );
        }
        let shelves = [
            ("Public Playlists", &p.public_playlists),
            ("Recently played artists", &p.recent_artists),
            ("Followers", &p.followers_list),
            ("Following", &p.following_list),
        ];
        for (label, cards) in shelves {
            if !cards.is_empty() {
                self.shelf_strip_with(ui, tr(label), None, cards);
            }
        }
        if p.top_artists.is_empty() && shelves.iter().all(|(_, cards)| cards.is_empty()) {
            state(ui, Icon::User, tr("Nothing shared"), tr("This listener has no public playlists"), None);
        }
    }

    fn spotify_user(&mut self, ui: &mut Ui, route: &Route, p: &UserProfileView) {
        ui.spacing = 0.;
        ui.space(6.);
        let name = [&p.display_name, &p.username].into_iter().find(|n| !n.is_empty()).map_or(tr("Listener"), String::as_str);
        // Name bottom sits a little above the avatar bottom, the facts line over its lower edge.
        let b = self.poster(ui, (&p.image, true, Icon::User), tr("Profile"), name, false, 30.);
        let (w, bottom) = (b.width(), b.bottom());
        let lists = p.total_public_playlists.max(p.public_playlists.len() as u64);
        let uname = if !p.username.is_empty() {
            p.username.clone()
        } else {
            route.uri().strip_prefix("spotify:user:").unwrap_or(route.uri()).to_string()
        };
        enum StatLink {
            Followers,
            Following,
        }
        let mut segs: Vec<(String, Option<StatLink>)> = Vec::new();
        if lists > 0 {
            segs.push((tf("{count} Public Playlists", &[("count", &format_count(lists))]), None));
        }
        if p.followers > 0 {
            let link = (!p.followers_list.is_empty()).then_some(StatLink::Followers);
            segs.push((tf("{count} Followers", &[("count", &format_count(p.followers))]), link));
        }
        if p.following > 0 {
            let link = (!p.following_list.is_empty()).then_some(StatLink::Following);
            segs.push((tf("{count} Following", &[("count", &format_count(p.following))]), link));
        }
        let sy = bottom - 20.;
        let mut x = b.left();
        let mut open_people: Option<(String, Vec<Card>)> = None;
        for (i, (label, link)) in segs.iter().enumerate() {
            let tw = ui.ctx.measure(label, 12.5, Weight::Regular).x.min((b.right() - x).max(0.));
            let a = rect(x, sy, tw, 20.);
            if let Some(kind) = link {
                let (r, h) = hit(ui, ("profile-stat", i), a, label);
                text(ui, a, label, 12.5, Weight::Regular, WHITE);
                if h > 0.01 {
                    let ly = a.center().y + 12.5 * 0.52 + 1.;
                    ui.painter().line(vec2(x, ly), vec2(x + tw, ly), 1.2, text_color().fade(h));
                }
                if r.clicked() {
                    open_people = Some(match kind {
                        StatLink::Followers => (tr("Followers").to_string(), p.followers_list.clone()),
                        StatLink::Following => (tr("Following").to_string(), p.following_list.clone()),
                    });
                }
            } else {
                text(ui, a, label, 12.5, Weight::Regular, MUTED);
            }
            x += tw;
            if i + 1 < segs.len() {
                let bw = ui.ctx.measure("•", 12.5, Weight::Regular).x;
                x += 6.;
                text(ui, rect(x, sy, bw, 20.), "•", 12.5, Weight::Regular, MUTED);
                x += bw + 6.;
            }
        }
        if let Some((title, cards)) = open_people {
            self.open_cards_page(ui.ctx, &title, None, &cards);
        }
        let about = [&p.pronouns, &p.location].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
        if !about.is_empty() {
            text(ui, rect(b.left(), sy - 20., w, 20.), &about, 12.5, Weight::Regular, MUTED);
        }
        // Below the header's sharp edge, the action row sits in the dark page area.
        ui.space(46.);
        let bar = row(ui, 44.);
        if p.is_current_user {
            if icon(
                ui,
                "profile-settings",
                sub(bar, 0., 1., 42., 42.),
                Icon::Gear,
                tr("Settings"),
                false,
            ) {
                self.go(Route::Settings)
            }
            if icon(
                ui,
                "profile-more",
                sub(bar, 46., 1., 42., 42.),
                Icon::Ellipsis,
                tr("More options"),
                false,
            ) {
                self.popup(ui.ctx, Menu::Profile { username: uname.clone(), own: true })
            }
        } else {
            let on = p.is_following;
            if pill(
                ui,
                "follow",
                sub(bar, 0., 4., 126., 36.),
                if on { tr("Following") } else { tr("Follow") },
                Some(if on { Icon::Check } else { Icon::Plus }),
                false,
            ) {
                let uri = match route {
                    Route::User(u) if p.uri.is_empty() => u.clone(),
                    _ => p.uri.clone(),
                };
                self.change(ui.ctx, Change::Follow(uri, !on))
            }
            if icon(
                ui,
                "profile-more",
                sub(bar, 136., 1., 42., 42.),
                Icon::Ellipsis,
                tr("More options"),
                false,
            ) {
                self.popup(ui.ctx, Menu::Profile { username: uname, own: false })
            }
        }
        self.profile_shelves(ui, p);
    }

    // ----- search -----

    fn empty_filter(&mut self, ui: &mut Ui, filter: usize) {
        let label = tr(SEARCH_FILTERS[filter]);
        let title = tf("No results in {label}", &[("label", label)]);
        state(
            ui,
            Icon::Search,
            &title,
            tr("Try another filter or query."),
            None,
        );
    }
    fn tile_grid(&mut self, ui: &mut Ui, key: &'static str, cards: &[Card], label: Option<&str>) {
        if let Some(label) = label {
            section_title(ui, tr(label));
            ui.space(8.);
        }
        self.v.search_list = Some((ListKind::Cards, ui.next_pos().y));
        let w = ui.available_width();
        let gap = self.look.space;
        let cols = ((w + gap) / (self.look.card + gap)).round().max(2.) as usize;
        let z = (w + gap) / cols as f32 - gap;
        for (i, b) in cells(ui, cards.len(), cols, vec2(gap, gap + 2.), z + 46.) {
            self.tile(
                ui,
                (key, "tile", i),
                b,
                &cards[i],
                self.card_target(&cards[i]),
            )
        }
    }
    /// The list of songs a search found, under `title`.
    fn song_results(&mut self, ui: &mut Ui, route: &Route, s: &SearchData, title: &str) {
        section_title(ui, title);
        ui.space(8.);
        self.v.search_list = Some((ListKind::Tracks, ui.next_pos().y));
        let art = ui.available_width() >= TIGHT;
        self.rows(
            ui,
            Rows {
                name: tr("Search"),
                uri: "",
                tracks: &s.tracks,
                order: None,
                own: None,
                limit: usize::MAX,
                art,
            },
        );
        self.search_more(ui, route, s, SearchGroup::Tracks);
    }
    fn results(&mut self, ui: &mut Ui, s: &SearchData) {
        ui.spacing = 0.;
        let filter = self.v.search_filter.min(SEARCH_FILTERS.len() - 1);
        let route = self.route.clone();
        match filter {
            0 => {
                let kinds: Vec<(&'static str, &Vec<Card>)> = [
                    ("Podcasts & shows", &s.podcasts),
                    ("Episodes", &s.episodes),
                    ("Audiobooks", &s.audiobooks),
                    ("Artists", &s.artists),
                    ("Albums", &s.albums),
                    ("Playlists", &s.playlists),
                    ("Profiles", &s.profiles),
                    ("Authors", &s.authors),
                ]
                .into_iter()
                .filter(|k| !k.1.is_empty())
                .collect();
                if s.top.is_none() && s.tracks.is_empty() && kinds.is_empty() {
                    return self.no_results(ui);
                }
                let shown = if ui.available_width() >= 760. && s.top.is_some() {
                    4
                } else {
                    5
                };
                self.best_results(ui, s, &kinds);
                if s.tracks.len() > shown {
                    ui.space(24.);
                    self.song_results(ui, &route, s, tr("All songs"));
                }
            }
            1 => {
                if s.tracks.is_empty() {
                    return self.empty_filter(ui, filter);
                }
                self.song_results(ui, &route, s, tr("Tracks"));
            }
            6 => {
                if s.episodes.is_empty() {
                    if s.podcasts.is_empty() {
                        return self.empty_filter(ui, filter);
                    }
                    self.tile_grid(ui, "podcasts", &s.podcasts, Some("Podcasts & shows"));
                    self.search_more(ui, &route, s, SearchGroup::Podcasts);
                } else {
                    if !s.podcasts.is_empty() {
                        let near = self.shelf_strip(ui, "Podcasts & shows", &s.podcasts);
                        let group = SearchGroup::Podcasts;
                        if self.v.search_errors.contains_key(&(route.clone(), group)) {
                            self.search_more(ui, &route, s, group);
                        } else if near {
                            self.load_more(&route, s, group);
                        }
                    }
                    ui.space(20.);
                    self.tile_grid(ui, "episodes", &s.episodes, Some("Episodes"));
                    self.search_more(ui, &route, s, SearchGroup::Episodes);
                }
            }
            _ => {
                let (label, key, cards, group) = match filter {
                    2 => ("Albums", "albums", &s.albums, SearchGroup::Albums),
                    3 => ("Playlists", "playlists", &s.playlists, SearchGroup::Playlists),
                    4 => ("Profiles", "profiles", &s.profiles, SearchGroup::Profiles),
                    5 => ("Artists", "artists", &s.artists, SearchGroup::Artists),
                    7 => ("Audiobooks", "audiobooks", &s.audiobooks, SearchGroup::Audiobooks),
                    _ => ("Authors", "authors", &s.authors, SearchGroup::Authors),
                };
                if cards.is_empty() {
                    return self.empty_filter(ui, filter);
                }
                self.tile_grid(ui, key, cards, Some(label));
                self.search_more(ui, &route, s, group);
            }
        }
    }
    /// The end of an endless list: loads the next page before the reader gets
    /// here, and shows progress or a way to try again.
    fn search_more(&mut self, ui: &mut Ui, route: &Route, s: &SearchData, group: SearchGroup) {
        if !s.next.contains_key(&group) {
            return;
        }
        let a = row(ui, 64.);
        let key = (route.clone(), group);
        if let Some(e) = self.v.search_errors.get(&key).copied() {
            text(
                ui,
                sub(a, 0., 12., a.width() - 140., 40.),
                e,
                14.,
                Weight::Medium,
                MUTED,
            );
            let b = sub(a, a.width() - 122., 13., 122., 38.);
            if pill(
                ui,
                ("search-retry", group),
                b,
                tr("Try again"),
                Some(Icon::Repeat),
                false,
            ) {
                self.v.search_errors.remove(&key);
                self.load_more(route, s, group)
            }
            return;
        }
        if a.top() - ui.clip.bottom() < ui.clip.height() * 2. {
            self.load_more(route, s, group)
        }
        if a.intersects(&ui.clip) {
            spinner(ui, a.center(), 0.8)
        }
    }
    fn load_more(&mut self, route: &Route, s: &SearchData, group: SearchGroup) {
        let (Route::Search(q), Some(&offset)) = (route, s.next.get(&group)) else {
            return;
        };
        let key = (route.clone(), group);
        if self.v.rendering_old
            || self.v.search_errors.contains_key(&key)
            || !self.v.search_loading.insert(key)
        {
            return;
        }
        self.jobs
            .search_more(route.clone(), q.clone(), group, offset)
    }
    fn best_results(&mut self, ui: &mut Ui, s: &SearchData, kinds: &[(&'static str, &Vec<Card>)]) {
        let best = s.top.as_ref().map(|t| match t {
            TopResult::Card(c) => c.clone(),
            TopResult::Track(t) => as_card(t),
        });
        let songs = |limit| Rows { name: tr("Search"), uri: "", tracks: &s.tracks, order: None, own: None, limit, art: true };
        let row_h = self.look.row;
        if let (true, Some(c), false) = (ui.available_width() >= 760., &best, s.tracks.is_empty()) {
            let n = s.tracks.len().min(4);
            let left = 296.;
            // `rows` shows its column names above this width. The card ends where four rows end.
            let names = if css::spotify() { 36. } else if ui.available_width() - left - 24. > 640. { 26. } else { 0. };
            let tall = names + 4. * row_h - 2.;
            let a = row(ui, 40. + (names + n as f32 * row_h).max(tall));
            text(ui, sub(a, 0., 0., left, 32.), &css::cased(tr("Best match")), section_size(), Weight::Bold, WHITE);
            self.best(ui, sub(a, 0., 40., left, tall), c);
            ui.in_rect("songs", sub(a, left + 24., 0., a.width() - left - 24., a.height()), |ui| {
                ui.spacing = 0.;
                section_title(ui, tr("Songs"));
                ui.space(8.);
                self.rows(ui, songs(4))
            });
        } else {
            if let Some(c) = &best {
                section_title(ui, tr("Best match"));
                ui.space(8.);
                let a = row(ui, 128.);
                self.best(ui, a, c);
                ui.space(20.);
            }
            if !s.tracks.is_empty() {
                section_title(ui, tr("Songs"));
                ui.space(8.);
                self.rows(ui, songs(5))
            }
        }
        for (label, cards) in kinds {
            // The best match is on the page already.
            let only = cards.len() == 1 && best.as_ref().is_some_and(|b| b.uri == cards[0].uri);
            if !only {
                self.shelf_strip(ui, label, cards);
            }
        }
    }
    fn no_results(&mut self, ui: &mut Ui) {
        lower(ui);
        let title = tf(
            "Nothing found for “{query}”",
            &[("query", &ellipsize(self.v.query.trim(), 40))],
        );
        if state(ui, Icon::Search, &title, tr("Check the spelling, or paste a Spotify link"), Some((tr("Clear search"), Icon::Close))) {
            self.v.query.clear();
            self.v.focus_search = true;
            if !self.v.past.is_empty() {
                self.history_back()
            } else {
                self.switch(Route::home())
            }
        }
    }
    fn best(&mut self, ui: &mut Ui, b: Rect, c: &Card) {
        let tall = b.height() > 160.;
        let z = if tall { b.height() - 96. } else { 96. };
        let art = sub(b, 16., 16., z, z);
        self.card(ui, "best", b, c, self.card_target(c), (art, c.round), |d, ui, r, h| {
            ui.painter().fill(b, 20., tone(0.07 + 0.05 * h));
            d.cover(ui, art, &c.art, c.round, fallback(c));
            let (x, y, w) = if tall { (16., z + 24., b.width() - 32. - 52. * h) } else { (132., 34., b.width() - 148. - 60. * h) };
            text(ui, sub(b, x, y, w, 30.), item_title(&c.uri, &c.title), 22., Weight::Bold, WHITE);
            text(ui, sub(b, x, y + 30., w, 20.), &i18n::subtitle(&strip_html(&c.subtitle)), 14., Weight::Regular, MUTED);
            d.card_play(ui, r.id, sub(b, b.width() - 60., if tall { b.height() - 60. } else { 42. }, 44., 44.), c, h.max(d.plays(c)))
        })
    }

    // ----- cards -----

    /// What every card does: opens, plays, shows its menu. `draw` paints it and returns whether
    /// its play button was pressed. `art` is where the cover starts when the page opens.
    fn card(&mut self, ui: &mut Ui, key: impl Hash, b: Rect, c: &Card, menu: Menu, art: (Rect, bool), draw: impl FnOnce(&mut Self, &mut Ui, &Response, f32) -> bool) {
        self.v.right_targets.push((b, menu.clone()));
        let r = row_hit(ui, key, b, item_title(&c.uri, &c.title));
        if let Some(t) = c.track.as_ref().filter(|t| library::can_drag_track(t)) {
            self.maybe_start_song_drag(ui.ctx, r.id, || vec![t.clone()]);
        }
        if r.hovered {
            self.foresee(ui.ctx, Route::link(&c.uri))
        }
        let inside = r.held || r.hovered || self.over(ui, b);
        let h = self.extra.row_hover(ui.ctx, r.id, inside).clamp(0., 1.);
        let dragging = ui.ctx.dragged::<library::DraggedSongs>().is_some();
        if draw(self, ui, &r, h) && !dragging {
            self.choose(ui.ctx, c, true)
        } else if r.clicked() && !dragging {
            if !self.morph_card(c, art, fallback(c)) {
                self.choose(ui.ctx, c, false)
            }
        } else if r.secondary_clicked {
            self.popup(ui.ctx, menu)
        }
    }
    /// Cover, title and subtitle. `b` is as wide as the cover and 46 taller.
    pub fn tile(&mut self, ui: &mut Ui, key: impl Hash, b: Rect, c: &Card, menu: Menu) {
        let w = b.width();
        let art = sub(b, 0., 0., w, w);
        self.card(ui, key, b, c, menu, (art, c.round), |d, ui, r, h| {
            let (down, flat) = (press(ui, r), css::spotify());
            if flat {
                ui.painter().fill(b.expand(12.), 6., tone(0.08 * h))
            }
            let (size, weight, small) = if flat { (14.5, Weight::Regular, 12.5) } else { (14.5, Weight::Semibold, 13.) };
            d.cover(ui, art.shrink(down * 2.), &c.art, c.round, fallback(c));
            if d.v.own.is_fresh(&c.uri) {
                let label = tr("New");
                let badge = sub(art, 8., 8., ui.ctx.measure(label, 11.5, Weight::Bold).x + 16., 21.);
                ui.painter().fill(badge, Corner::Capsule, accent_color());
                center(ui, badge, label, 11.5, Weight::Bold, Color::BLACK);
            }
            let on = d.audio.is_context_active(&c.uri);
            text(ui, sub(b, 1., w + 7., w - 2., 21.), item_title(&c.uri, &c.title), size, weight, if on { accent_color() } else { text_color() });
            text(ui, sub(b, 1., w + 27., w - 2., 19.), &i18n::subtitle(&strip_html(&c.subtitle)), small, Weight::Regular, MUTED);
            let z = (w * 0.26).clamp(36., 48.);
            let shown = h.max(d.plays(c));
            // It rises into its place there.
            let rise = if flat { 8. * (1. - shown) } else { 0. };
            d.card_play(ui, r.id, sub(b, w - z - 9., w - z - 9. + rise, z, z), c, shown)
        })
    }
    /// A compact card: cover, name, one grey line. It is the `n`-th on its page, where the same
    /// one may come again, and `on` marks what is playing.
    fn entry(&mut self, ui: &mut Ui, n: usize, b: Rect, c: &Card, on: bool) {
        let flat = css::spotify();
        let art = if flat { sub(b, 0., 0., b.height(), b.height()) } else { sub(b, 4., 4., ENTRY - 8., ENTRY - 8.) };
        self.card(ui, ("entry", n, &c.uri), b, c, self.card_target(c), (art, false), |d, ui, r, h| {
            ui.painter().fill(b, if flat { 4. } else { 10. }, tone(if flat { 0.1 + 0.1 * h } else { 0.07 + 0.06 * h }));
            // Square for artists too, so a grid of these keeps one left edge.
            d.cover(ui, art, &c.art, false, fallback(c));
            let w = b.width() - 82. - 44. * h.max(on as u8 as f32);
            // In the history a song and its album may lie side by side.
            let line = !flat || matches!(d.route, Route::Recents(_));
            let (x, y, weight) = (if flat { 76. } else { 72. }, if line { 10. } else { 21. }, if flat { Weight::Bold } else { Weight::Semibold });
            let w = w + 72. - x;
            text(ui, sub(b, x, y, w, 22.), item_title(&c.uri, &c.title), if flat { 12.5 } else { 15. }, weight, if on { accent_color() } else { text_color() });
            if line {
                text(ui, sub(b, x, 33., w, 19.), &i18n::subtitle(&strip_html(&c.subtitle)), if flat { 11.5 } else { 13. }, Weight::Regular, MUTED)
            }
            let a = sub(b, b.width() - 48., 14., 36., 36.);
            if on && h < 0.99 {
                let old = ui.opacity;
                ui.opacity *= 1. - h;
                bars(ui, a.center(), 15., d.audio.is_playing());
                ui.opacity = old;
            }
            d.card_play(ui, r.id, a, c, h)
        })
    }
    fn shelf_strip(&mut self, ui: &mut Ui, title: &str, cards: &[Card]) -> bool {
        self.shelf_strip_with(ui, title, None, cards)
    }
    fn shelf_strip_with(&mut self, ui: &mut Ui, title: &str, subtitle: Option<&str>, cards: &[Card]) -> bool {
        if cards.is_empty() {
            return false;
        }
        ui.space(if self.extra.minimal_view { 27. } else { 17. });
        // Up to the glass on both sides, where the scroll area of the page ends.
        let (x, clip) = (ui.next_pos().x, ui.clip);
        let rest = if css::spotify() { 0. } else { 6. };
        let bleed = (x - clip.left() - rest, clip.right() - x - ui.available_width() - rest);
        ui.spacing = 8.;
        let near = self.strip(ui, title, subtitle, cards, self.look.card, bleed);
        ui.spacing = 0.;
        near
    }
    /// Opens all cards of a shelf on their own page.
    fn open_cards_page(&mut self, ctx: &mut Context, title: &str, subtitle: Option<&str>, cards: &[Card]) {
        self.v.card_seq = self.v.card_seq.wrapping_add(1);
        let route = Route::Cards(format!("cards-{}", self.v.card_seq));
        self.pages.insert(
            route.clone(),
            Arc::new(Page::Cards(CardPage {
                title: title.to_string(),
                subtitle: subtitle.unwrap_or("").to_string(),
                cards: cards.to_vec(),
            })),
        );
        self.go(route);
        ctx.request_repaint();
    }
    fn releases_page(&mut self, ui: &mut Ui, p: &CardPage) {
        self.releases_seen();
        ui.spacing = 0.;
        let head = row(ui, 38.);
        let refresh_w = button_width(ui, tr("Refresh"), 13., 34., 96.);
        text(
            ui,
            sub(head, 0., 0., (head.width() - refresh_w - 8.).max(80.), 38.),
            &css::cased(tr("What's New")),
            section_size(),
            Weight::Bold,
            WHITE,
        );
        if pill(
            ui,
            "releases-refresh",
            sub(head, head.width() - refresh_w, 3., refresh_w, 32.),
            tr("Refresh"),
            Some(Icon::Repeat),
            false,
        ) {
            self.reload(Route::Releases);
        }
        let sub_row = row(ui, 22.);
        text(
            ui,
            sub_row,
            tr("Latest releases from artists you follow"),
            13.,
            Weight::Regular,
            MUTED,
        );
        ui.space(12.);
        let filters = [tr("All"), tr("Albums"), tr("Singles & EPs")];
        let mut x = 0.;
        let bar = row(ui, 32.);
        for (i, label) in filters.iter().enumerate() {
            let cw = button_width(ui, label, 13., 28., 64.);
            if chip(ui, ("releases-filter", i), sub(bar, x, 0., cw, 30.), label, 13., self.v.releases_filter == i) {
                self.v.releases_filter = i;
            }
            x += cw + 8.;
        }
        ui.space(16.);
        let filtered: Vec<&Card> = p
            .cards
            .iter()
            .filter(|c| match self.v.releases_filter {
                1 => {
                    let s = c.subtitle.to_lowercase();
                    s.contains("album") || s.contains("compilation") || (!s.contains("single") && !s.contains(" · ep"))
                }
                2 => {
                    let s = c.subtitle.to_lowercase();
                    s.contains("single") || s.contains(" · ep") || s.ends_with(" ep")
                }
                _ => true,
            })
            .collect();
        if filtered.is_empty() {
            lower(ui);
            state(
                ui,
                Icon::Sparkles,
                tr("No recent releases yet"),
                tr("Follow artists to see their latest albums and singles here."),
                None,
            );
            return;
        }
        let gap = self.look.space.max(16.);
        let w = ui.available_width();
        let cols = ((w + gap) / (self.look.card + gap)).floor().max(2.) as usize;
        let cell_w = ((w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(80.);
        let tile_h = cell_w + 46.;
        for (i, b) in cells(ui, filtered.len(), cols, vec2(gap, gap + 10.), tile_h) {
            let c = filtered[i];
            self.tile(ui, ("releases-page", i, &c.uri), b, c, self.card_target(c));
        }
        ui.space(28.);
    }

    fn cards_page(&mut self, ui: &mut Ui, p: &CardPage) {
        ui.spacing = 0.;
        let title = row(ui, 36.);
        text(ui, title, &css::cased(tr(&p.title)), section_size(), Weight::Bold, WHITE);
        if !p.subtitle.is_empty() {
            let sub = row(ui, 22.);
            text(ui, sub, &p.subtitle, 12.5, Weight::Regular, MUTED);
        }
        ui.space(20.);
        if p.cards.is_empty() {
            return;
        }
        let gap = self.look.space.max(16.);
        let w = ui.available_width();
        let cols = ((w + gap) / (self.look.card + gap)).floor().max(2.) as usize;
        let cell_w = ((w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(80.);
        let tile_h = cell_w + 46.;
        for (i, b) in cells(ui, p.cards.len(), cols, vec2(gap, gap + 10.), tile_h) {
            let c = &p.cards[i];
            self.tile(ui, ("cards-page", i), b, c, self.card_target(c));
        }
        ui.space(28.);
    }
    /// Drag and momentum scrolling for a horizontal shelf. Returns its current offset.
    fn strip_scroll(&mut self, ui: &mut Ui, key: &str, view: Rect, max: f32) -> f32 {
        let mut x = scroll_offset(ui, "strip").x;
        let time = ui.ctx.time;
        let dt = ui.ctx.dt;
        let pointer = ui.ctx.input.pointer;
        let down = ui.ctx.input.down;
        let pressed = ui.ctx.input.pressed;
        let origin = ui.ctx.input.press_origin;
        if let Some(mut inertia) = self.v.strip_inertia.take() {
            if inertia.key != key {
                self.v.strip_inertia = Some(inertia);
            } else if (x - inertia.scroll).abs() > 0.5 {
                // Scrolled elsewhere (wheel or arrows) while coasting.
            } else if max > 1.0 && !ui.ctx.theme.reduce_motion {
                let moved = inertia.step(dt, max);
                if moved != x {
                    x = moved;
                    set_scroll_offset(ui, "strip", vec2(x, 0.0));
                    ui.ctx.request_repaint();
                }
                if inertia.moving() {
                    ui.ctx.request_repaint();
                    self.v.strip_inertia = Some(inertia);
                }
            }
        }
        if down {
            if let Some(p) = pointer {
                if let Some(drag) = self.v.strip_drag.as_mut().filter(|d| d.key == key) {
                    if !drag.active {
                        let (dx, dy) = (p.x - drag.origin.x, p.y - drag.origin.y);
                        if dx.abs() > 6.0 && dx.abs() >= dy.abs() * 0.8 && max > 1.0 {
                            drag.active = true;
                            drag.start_scroll = x;
                            drag.last_x = p.x;
                            drag.last_time = time;
                            drag.velocity = 0.0;
                            ui.ctx.cancel_press();
                        }
                    }
                    if drag.active {
                        let nx = (drag.start_scroll - (p.x - drag.origin.x)).clamp(0.0, max);
                        let dx = p.x - drag.last_x;
                        if dx.abs() > 0.01 && dt > 0.0001 {
                            let inst = -dx / dt;
                            drag.velocity = drag.velocity * 0.4 + inst * 0.6;
                            drag.last_x = p.x;
                            drag.last_time = time;
                        }
                        x = nx;
                        set_scroll_offset(ui, "strip", vec2(nx, 0.0));
                        ui.ctx.request_repaint();
                    }
                } else if pressed
                    && max > 1.0
                    && origin.x >= view.left()
                    && origin.x <= view.right()
                    && origin.y >= view.top()
                    && origin.y <= view.bottom() - 14.0
                    && self.over(ui, view)
                {
                    if self.v.strip_inertia.as_ref().is_some_and(|i| i.key == key) {
                        self.v.strip_inertia = None;
                    }
                    self.v.strip_drag = Some(StripDrag {
                        key: key.to_string(),
                        active: false,
                        origin,
                        start_scroll: x,
                        last_x: origin.x,
                        last_time: time,
                        velocity: 0.0,
                    });
                }
            }
        } else if self.v.strip_drag.as_ref().is_some_and(|d| d.key == key) {
            if let Some(drag) = self.v.strip_drag.take().filter(|d| d.active) {
                x = scroll_offset(ui, "strip").x;
                let velocity = if time - drag.last_time <= 0.12 {
                    drag.velocity.clamp(-6000.0, 6000.0)
                } else {
                    0.0
                };
                if velocity.abs() > 20.0 && max > 1.0 && !ui.ctx.theme.reduce_motion {
                    self.v.strip_inertia = Some(StripInertia {
                        key: key.to_string(),
                        scroll: x,
                        velocity,
                    });
                    ui.ctx.request_repaint();
                }
            }
        } else if self.v.strip_drag.as_ref().is_some_and(|d| !d.active) {
            self.v.strip_drag = None;
        }
        x
    }
    /// A titled row of tiles that scrolls sideways. `bleed` lets it run past the column on both sides.
    /// Returns whether the row is scrolled all the way to its end.
    fn strip(&mut self, ui: &mut Ui, title: &str, subtitle: Option<&str>, cards: &[Card], w: f32, bleed: (f32, f32)) -> bool {
        let gap = self.look.space;
        // Tiles there light up a little past their edge.
        let pad = if css::spotify() { 9. } else { 0. };
        let head_h = if subtitle.is_some() { 48. } else { 34. };
        let head = row(ui, head_h);
        let a = row(ui, w + 50. + pad * 2.);
        if !head.union(a).intersects(&ui.clip) {
            return false;
        }
        let mut near = false;
        text(ui, sub(head, 0., 0., head.width() - 96., 32.), &css::cased(tr(title)), section_size(), Weight::Bold, WHITE);
        if let Some(note) = subtitle {
            text(ui, sub(head, 0., 28., head.width() - 96., 20.), note, 11.5, Weight::Regular, MUTED);
        }
        let all_label = tr("Show all");
        let all_w = ui.ctx.measure(all_label, 12.5, Weight::Semibold).x + 12.;
        let all_rect = sub(head, head.width() - all_w, if subtitle.is_some() { 12. } else { 4. }, all_w, 28.);
        let (all_hit, all_hover) = hit(ui, ("strip-all", title), all_rect, all_label);
        text(ui, all_rect, all_label, 12.5, Weight::Semibold, MUTED.lerp(text_color(), all_hover));
        let mut open_all = false;
        if all_hit.clicked() {
            open_all = true;
        }
        let content = cards.len() as f32 * (w + gap) - gap;
        let view = rect(a.left() - bleed.0, a.top(), a.width() + bleed.0 + bleed.1, a.height());
        let max = (content - a.width()).max(0.);
        ui.in_rect(("strip", title), view, |ui| {
            self.strip_scroll(ui, title, view, max);
            ScrollArea::horizontal().id("strip").height(view.height()).show(ui, |ui| {
                ui.spacing = 0.;
                let area = ui.allocate(vec2(content + bleed.0 + bleed.1, view.height()));
                for (i, c) in cards.iter().enumerate() {
                    let b = sub(area, bleed.0 + i as f32 * (w + gap), pad, w, w + 46.);
                    if b.intersects(&ui.clip) {
                        self.tile(ui, i, b, c, self.card_target(c))
                    }
                }
            });
            let x = scroll_offset(ui, "strip").x;
            near = x > 1.
                && content > a.width()
                && x + a.width() >= content - 4. * (w + gap);
            if max > 1. {
                let hovered = self.over(ui, view) || self.v.strip_drag.as_ref().is_some_and(|d| d.key == title && d.active);
                let arrows_id = ui.make_id(("strip-arrows", title));
                let shown = ui.ctx.animate_bool(arrows_id, hovered, Tuning::SNAP);
                if shown > 0.01 {
                    if shown < 0.999 && hovered {
                        ui.ctx.request_repaint();
                    }
                    let cy = view.top() + pad + w * 0.5;
                    let page = ((a.width() + gap) / (w + gap)).floor().max(1.) * (w + gap);
                    if x > 1. {
                        let b = rect(view.left() + 8., cy - 18., 36., 36.);
                        let (r, hv) = hit(ui, ("strip-prev", title), b, tr("Scroll left"));
                        ui.painter().fill(b, Corner::Capsule, Color::black(0.6 + 0.2 * hv).fade(shown));
                        ui.painter().icon(b.center(), 18., Icon::ChevronLeft, Color::white(0.72 + 0.28 * hv).fade(shown));
                        if r.clicked() {
                            scroll_to(ui, "strip", vec2((x - page).clamp(0., max), 0.))
                        }
                    }
                    if x < max - 1. {
                        let b = rect(view.right() - 44., cy - 18., 36., 36.);
                        let (r, hv) = hit(ui, ("strip-next", title), b, tr("Scroll right"));
                        ui.painter().fill(b, Corner::Capsule, Color::black(0.6 + 0.2 * hv).fade(shown));
                        ui.painter().icon(b.center(), 18., Icon::ChevronRight, Color::white(0.72 + 0.28 * hv).fade(shown));
                        if r.clicked() {
                            scroll_to(ui, "strip", vec2((x + page).clamp(0., max), 0.))
                        }
                    }
                }
            }
        });
        if open_all {
            self.open_cards_page(ui.ctx, title, subtitle, cards);
        }
        near
    }
    /// The pointer is over `a` and nothing floats in between, whichever widget inside takes the press.
    pub fn over(&self, ui: &Ui, a: Rect) -> bool {
        let above = |p| {
            self.v.menu.is_some()
                || self.v.save_menu.as_ref().is_some_and(|m| m.covers(p))
                || [Self::sort_id(), Self::more_id()].iter().any(|id| ui.ctx.popup_open(*id))
                || self.v.search_history_open
                || self.v.floating.iter().any(|r| r.contains(p))
                || self.dj.open && self.dj.bounds.contains(p)
        };
        inside(ui, a) && !ui.ctx.input.pointer.is_some_and(above)
    }
    pub fn heart(&mut self, ui: &mut Ui, key: impl Hash, a: Rect, t: &Track, shown: f32) {
        if t.narration.is_some() {
            return;
        }
        let on = self.saved(&t.uri);
        let menu = on && t.uri.starts_with("spotify:track:");
        let label = if menu { tr("Add to playlist") } else if on { tr("Remove from Liked Songs") } else { tr("Add to Liked Songs") };
        let (r, h) = hit(ui, key, a, label);
        if css::spotify() {
            let c = if on { accent_color() } else { muted_color().lerp(text_color(), h).fade(shown.max(h)) };
            ui.painter().icon(a.center(), 18., if on { Icon::CheckCircle } else { Icon::PlusCircle }, c);
            if r.clicked() {
                self.press_heart(ui.ctx, t, a)
            }
            return;
        }
        let c = if on { PINK.fade(0.86 + 0.14 * h) } else { muted_color().lerp(text_color(), h).fade(shown.max(h)) };
        let d = press(ui, &r);
        ui.painter().icon(a.center(), 17. + h - d * 2., if on { Icon::Heart } else { Icon::HeartOutline }, c);
        if r.clicked() {
            self.press_heart(ui.ctx, t, a)
        }
    }
    /// Artist names as links. Returns whether one of them took a right click.
    pub fn artist_line(&mut self, ui: &mut Ui, id: Id, a: Rect, t: &Track, size: f32) -> bool {
        self.artist_line_in(ui, id, a, t, size, Weight::Regular, MUTED)
    }
    pub fn artist_line_in(&mut self, ui: &mut Ui, id: Id, a: Rect, t: &Track, size: f32, weight: Weight, color: Color) -> bool {
        let mut targets = Vec::new();
        let hit = artist_links(ui, id, a, &t.artists, &t.artist_names, size, weight, color, &mut targets);
        for (r, artist) in targets {
            self.v.right_targets.push((r, Menu::artist(artist)));
        }
        match hit {
            Some(h) if h.secondary => {
                self.popup(ui.ctx, Menu::artist(h.artist));
                true
            }
            Some(h) => {
                self.v.expanded = false;
                self.open(ui.ctx, &h.artist.uri);
                false
            }
            None => false,
        }
    }

    // ----- the cover that flies from a card to the page it opens -----

    fn morph_hides_hero(&self, now: f64) -> bool {
        self.v.cover_morph.as_ref().is_some_and(|m| {
            if m.reverse {
                self.v.rendering_old
            } else if !self.v.rendering_old && m.dest_route == self.route {
                let x = if m.at >= 0. {
                    ((now - m.at).max(0.) / MORPH_DURATION).clamp(0., 1.) as f32
                } else {
                    0.
                };
                let fade = if self.v.page_in_at > 0. {
                    ((now - self.v.page_in_at) / MORPH_DURATION).clamp(0., 1.) as f32
                } else {
                    x
                };
                fade < 0.999
            } else {
                false
            }
        })
    }
    pub(crate) fn morph_open_overlay(
        &mut self,
        route: Route,
        art: ImageSet,
        round: bool,
        fallback: Icon,
        from: Rect,
    ) -> bool {
        self.morph_open(route, art, round, fallback, from, false)
    }
    fn morph_open(
        &mut self,
        route: Route,
        art: ImageSet,
        round: bool,
        fallback: Icon,
        from: Rect,
        remember: bool,
    ) -> bool {
        if route.uri() == mystify_core::dj::URI {
            return false;
        }
        if !matches!(route, Route::Item(_, _) | Route::User(_)) || route == self.route {
            return false;
        }
        let origin = self.route.clone();
        let round = [round, matches!(route, Route::User(_)) || route.uri().starts_with("spotify:artist:")];
        self.v.cover_morph = Some(CoverMorph {
            art: art.clone(),
            round,
            fallback,
            from,
            to: Rect::default(),
            dest_route: route.clone(),
            at: -1.,
            reverse: false,
        });
        self.v.morph_back = remember.then(|| MorphBack {
            origin,
            dest: route.clone(),
            art,
            round,
            fallback,
            card: from,
            hero: None,
        });
        self.v.next_transition = Some(Transition::Morph);
        self.go(route);
        true
    }
    fn morph_card(
        &mut self,
        c: &Card,
        (cover, round): (Rect, bool),
        fallback: Icon,
    ) -> bool {
        if c.track.is_some() || c.kind == EntityKind::Track || c.uri.starts_with("spotify:track:") {
            return false;
        }
        let Some(route) = Route::link(&c.uri) else {
            return false;
        };
        if !matches!(route, Route::Item(_, _) | Route::User(_)) || route == self.route {
            return false;
        }
        if let Route::Search(q) = &self.route {
            let q = q.clone();
            self.extra.remember(&q);
            self.remember_history(recent_item_from_card(c));
        }
        self.morph_open(route, c.art.clone(), round, fallback, cover, true)
    }
    pub(crate) fn draw_cover_morph(
        &mut self,
        ui: &mut Ui,
        body: Option<Rect>,
        hero: Rect,
        page_ready: bool,
        scroll_y: f32,
    ) {
        if self.extra.reduce {
            self.v.cover_morph = None;
            return;
        }
        if let Some(m) = &mut self.v.cover_morph {
            if m.at < 0. {
                m.at = ui.ctx.time;
            }
            if !m.reverse && m.to.width() < 1. {
                m.to = hero;
            }
        } else {
            return;
        }
        let m = self.v.cover_morph.clone().unwrap();
        let target = if m.reverse {
            m.to
        } else {
            m.to.translate(vec2(0., -scroll_y))
        };
        let x = ((ui.ctx.time - m.at).max(0.) / MORPH_DURATION).clamp(0., 1.) as f32;
        let late_page = self.v.page_in_at > 0.0;
        let fade_t = if page_ready {
            if late_page {
                ((ui.ctx.time - self.v.page_in_at) / MORPH_DURATION).clamp(0., 1.) as f32
            } else {
                x
            }
        } else {
            0.
        };
        if page_ready && late_page && fade_t < 1. {
            ui.ctx.request_repaint();
        }
        if x < 1. {
            ui.ctx.request_repaint();
        }
        let e = 1. - (1. - x).powi(3);
        let lerp = |a: f32, b: f32| a + (b - a) * e;
        let a = Rect {
            min: vec2(lerp(m.from.min.x, target.min.x), lerp(m.from.min.y, target.min.y)),
            max: vec2(lerp(m.from.max.x, target.max.x), lerp(m.from.max.y, target.max.y)),
        };
        let [from, to] = m.round.map(|r| r as u8 as f32);
        if let Some(body) = body {
            let old_clip = ui.clip;
            let old_mask = ui.mask;
            let view = Rect {
                min: vec2(body.min.x - 30., body.min.y),
                max: vec2(body.max.x + 30., body.max.y),
            };
            ui.clip = old_clip.intersect(view);
            ui.mask = ui.painter().add_mask(
                view,
                0.,
                false,
                rust_glass::paint::Feather {
                    top: 14.,
                    ..Default::default()
                },
            );
            self.morph_cover(ui, a, &m.art, lerp(from, to), m.fallback, 1.);
            ui.clip = old_clip;
            ui.mask = old_mask;
        } else {
            self.morph_cover(ui, a, &m.art, lerp(from, to), m.fallback, 1.);
        }
    }

    // ----- opening and playing -----

    fn choose(&mut self, ctx: &mut Context, c: &Card, autoplay: bool) {
        if mystify_core::dj::is_uri(&c.uri) {
            if autoplay {
                self.play_route(ctx, Route::item(mystify_core::dj::URI));
            } else {
                self.open_dj_checked(ctx);
            }
            return;
        }
        if let Route::Search(q) = &self.route {
            let q = q.clone();
            self.extra.remember(&q);
            self.remember_history(recent_item_from_card(c));
        }
        let resolved_track = c.track.clone().or_else(|| {
            (c.kind == EntityKind::Track || c.uri.starts_with("spotify:track:"))
                .then(|| self.recent_item_track(&recent_item_from_card(c)))
        });
        if let Some(t) = resolved_track.as_ref() {
            if self.current(&t.uri) {
                if self.v.recent_start.as_ref().is_some_and(|(uri, at)| uri == &t.uri && ctx.time - *at < 0.45) {
                    return;
                }
                self.toggle()
            } else if !t.is_playable() {
                ctx.toast(Some(Icon::Info), tr("This song is not available."));
            } else if self.track_blocked(t) {
                ctx.toast(Some(Icon::Warning), tr("This artist is blocked."));
            } else {
                let page = (!matches!(self.route, Route::Search(_)))
                    .then(|| self.pages.get(&self.route).cloned())
                    .flatten();
                let context =
                    page.as_deref()
                        .and_then(Page::playback)
                        .and_then(|(label, uri, tracks)| {
                            let idx = tracks.iter().position(|x| x.uri == t.uri)?;
                            (tracks.len() > 1)
                                .then(|| (label.to_string(), uri.to_string(), tracks.to_vec(), idx))
                        });
                self.v.recent_start = Some((t.uri.clone(), ctx.time));
                if let Some((label, uri, ts, idx)) = context {
                    self.start(&label, &uri, &ts, idx);
                } else {
                    self.single(t);
                }
            }
        } else if autoplay {
            if self.current(&c.uri) {
                // Its button says Pause, also when the song came from a list.
                self.toggle()
            } else if let Some(r) = Route::link(&c.uri) {
                self.play_route(ctx, r)
            } else if c.uri.starts_with("spotify:author:") || c.uri.starts_with("spotify:genre:") {
                self.go(Route::Search(c.title.clone()))
            } else {
                self.open(ctx, &c.uri)
            }
        } else if c.uri.starts_with("spotify:author:") || c.uri.starts_with("spotify:genre:") {
            self.go(Route::Search(c.title.clone()));
        } else {
            self.open(ctx, &c.uri)
        }
    }
    /// 1 while the card plays, 0 otherwise.
    fn plays(&self, c: &Card) -> f32 {
        self.playing(if is_liked(&c.uri) { LIKED } else { &c.uri }) as u8 as f32
    }
    /// The play button of a card, as visible as `shown` says.
    fn card_play(&self, ui: &mut Ui, id: Id, b: Rect, c: &Card, shown: f32) -> bool {
        // Register the same target on every frame, even when the overlay is transparent.
        let u = if is_liked(&c.uri) { LIKED } else { &c.uri };
        let busy = self.v.pending_play.as_ref().is_some_and(|r| r.uri() == u);
        let old = ui.opacity;
        let key = id.with("play-overlay");
        if !busy {
            ui.opacity *= shown
        }
        let clicked = play(ui, key, b, self.plays(c) > 0., busy);
        ui.opacity = old;
        clicked
    }
    pub fn card_target(&self, c: &Card) -> Menu {
        if let Some(t) = &c.track {
            Menu::track(t.clone(), None)
        } else if c.kind == EntityKind::Artist || c.uri.starts_with("spotify:artist:") {
            Menu::artist(ArtistRef {
                uri: c.uri.clone(),
                name: c.title.clone(),
            })
        } else {
            Menu::Details(c.uri.clone(), c.title.clone(), false)
        }
    }
}
#[test]
fn play_target_survives_hover_and_press() {
    use rust_glass::input::Event::*;
    let mut ctx = Context::new();
    let mut clicks = 0;
    for n in 0..90 {
        let events = match n {
            1 => vec![PointerMoved(vec2(60., 50.))],
            21 => vec![PointerMoved(vec2(170., 50.))],
            60 => vec![PointerDown],
            70 => vec![PointerUp],
            _ => vec![],
        };
        ctx.begin_frame(vec2(400., 200.), 1., n as f64 / 60., &events);
        let a = rect(20., 20., 180., 60.);
        region(&mut ctx, "page", a, |ui| {
            let r = row_hit(ui, "song", a, "Song");
            let over = inside(ui, a);
            let h = Extras::default().row_hover(ui.ctx, r.id, over);
            assert!(!r.clicked());
            if n >= 1 {
                assert_eq!(h, 1.)
            }
            if play(
                ui,
                r.id.with("play-overlay"),
                rect(150., 30., 40., 40.),
                false,
                false,
            ) {
                clicks += 1
            }
        });
        ctx.end_frame()
    }
    assert_eq!(clicks, 1)
}

#[test]
fn what_plays_is_marked_once_in_the_history() {
    let items: Vec<_> = ["spotify:track:a", LIKED_SONGS_URI, "spotify:track:b", LIKED_SONGS_URI, "spotify:track:a", "spotify:album:x"]
        .map(|uri| RecentItem { uri: uri.into(), ..Default::default() })
        .into();
    assert_eq!(playing_now(&items, "spotify:track:a", LIKED), Some(0), "the last play of the song");
    assert_eq!(playing_now(&items, "spotify:track:new", LIKED), Some(1), "the list when the song is not there");
    assert_eq!(playing_now(&items, "spotify:track:new", ""), None);
    assert_eq!(playing_now(&items, "", ""), None);
}
#[test]
fn a_page_with_missing_fields_shows_only_what_is_known() {
    let tracks = vec![Track { uri: "spotify:track:x".into(), ..Default::default() }];
    let page = Page::Album(AlbumPage { tracks, ..Default::default() });
    let h = Head::of(&page).unwrap();
    assert_eq!(h.title, "Untitled");
    assert_eq!(h.facts, ["1 song"]);
    let owned = |owner: &str| Page::List(PlaylistPage { title: "Mix".into(), owner: owner.into(), ..Default::default() });
    assert_eq!(Head::of(&owned("Loop Collective")).unwrap().owner, "Loop Collective");
    assert_eq!(Head::of(&owned("31abcdefghijklmnopqrstuvw0xy")).unwrap().owner, "");
    assert!(Head::of(&owned("You")).unwrap().own);
}
#[test]
fn a_day_reads_like_one() {
    assert_eq!(day("2026-12-02T19:00:00Z", false), "December 2");
    assert_eq!(day("2024-01-31", true), "January 31, 2024");
    assert_eq!(day("2026-13-02", false), "");
    assert_eq!(day("", true), "");
}
#[test]
fn the_flying_cover_lands_where_the_head_draws_it() {
    let body = rect(328., 0., 988., 844.);
    assert_eq!(Desk::hero_slot(body, 24.), rect(328., 24., HEAD, HEAD));
    // A very wide page keeps its left edge.
    let wide = rect(0., 0., PAGE + 200., 900.);
    assert_eq!(Desk::hero_slot(wide, 0.).left(), 0.);
    assert_eq!(Desk::hero_slot(rect(0., 0., TIGHT - 1., 500.), 0.).width(), TIGHT_HEAD);
}
pub const ARTWORK_MIN_ZOOM: f32 = 1.0;
pub const ARTWORK_MAX_ZOOM: f32 = 3.0;
pub const ARTWORK_DOUBLE_CLICK_ZOOM: f32 = 2.0;

pub fn artwork_lightbox_side(screen: Rect) -> f32 {
    (screen.height() * 0.68)
        .min(screen.width() - 96.)
        .min(screen.height() - 136.)
        .max(180.)
}

pub fn artwork_max_pan(frame: Rect, zoom: f32) -> Vec2 {
    if !zoom.is_finite() {
        return Vec2::ZERO;
    }
    let extra = (zoom - 1.0).max(0.0) * 0.5;
    let w = if frame.width().is_finite() { frame.width().max(0.0) } else { 0.0 };
    let h = if frame.height().is_finite() { frame.height().max(0.0) } else { 0.0 };
    vec2(w * extra, h * extra)
}

pub fn clamp_artwork_pan(pan: Vec2, frame: Rect, zoom: f32) -> Vec2 {
    if !zoom.is_finite() || zoom <= 1.0 {
        return Vec2::ZERO;
    }
    let lim = artwork_max_pan(frame, zoom);
    let px = if pan.x.is_finite() { pan.x } else { 0.0 };
    let py = if pan.y.is_finite() { pan.y } else { 0.0 };
    vec2(px.clamp(-lim.x, lim.x), py.clamp(-lim.y, lim.y))
}

pub fn artwork_zoom_around(pan: Vec2, frame: Rect, old_zoom: f32, new_zoom: f32, focus: Vec2) -> Vec2 {
    if !old_zoom.is_finite() || !new_zoom.is_finite() {
        return Vec2::ZERO;
    }
    let old_z = old_zoom.max(1.0);
    let new_z = new_zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM);
    if new_z <= 1.0 {
        return Vec2::ZERO;
    }
    let rel = focus - frame.center();
    let scale = new_z / old_z;
    let next = (pan - rel) * scale + rel;
    clamp_artwork_pan(next, frame, new_z)
}

pub fn artwork_uv(frame: Rect, aspect: f32, zoom: f32, pan: Vec2) -> Rect {
    let aspect = if aspect.is_finite() { aspect.max(0.01) } else { 1.0 };
    let fw = if frame.width().is_finite() { frame.width().max(0.0) } else { 0.0 };
    let fh = if frame.height().is_finite() { frame.height().max(1.0) } else { 1.0 };
    let ratio = (fw / fh).max(0.01);
    let base_w = (ratio / aspect).clamp(0.0, 1.0);
    let base_h = (aspect / ratio).clamp(0.0, 1.0);
    let z = if zoom.is_finite() {
        zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM)
    } else {
        ARTWORK_MIN_ZOOM
    };
    let w = base_w / z;
    let h = base_h / z;
    let clamped = clamp_artwork_pan(pan, frame, z);
    let dx = if fw > 1.0 { -clamped.x / (fw * z) * base_w } else { 0.0 };
    let dy = if fh > 1.0 { -clamped.y / (fh * z) * base_h } else { 0.0 };
    let min_x_lo = (1.0 - base_w) * 0.5;
    let min_y_lo = (1.0 - base_h) * 0.5;
    // Guard against f32 rounding where `(min_lo + base) - w` dips 1 ULP below `min_lo`
    // (which panics in `f32::clamp` with `min > max`).
    let min_x_hi = (min_x_lo + (base_w - w).max(0.0)).max(min_x_lo);
    let min_y_hi = (min_y_lo + (base_h - h).max(0.0)).max(min_y_lo);
    let min_x = if dx.is_finite() { (0.5 - w * 0.5 + dx).clamp(min_x_lo, min_x_hi) } else { min_x_lo };
    let min_y = if dy.is_finite() { (0.5 - h * 0.5 + dy).clamp(min_y_lo, min_y_hi) } else { min_y_lo };
    rect(min_x, min_y, w, h)
}

#[test]
fn playlist_filter_matches_title_artist_album_and_multiword() {
    let t = Track {
        uri: "spotify:track:1".into(),
        title: "Midnight Rain".into(),
        artist_names: "Chase Atlantic".into(),
        album: Some(AlbumRef {
            uri: "spotify:album:1".into(),
            name: "Beauty in Death".into(),
        }),
        ..Default::default()
    };
    assert!(track_matches_filter(&t, ""));
    assert!(track_matches_filter(&t, "   "));
    assert!(track_matches_filter(&t, "midnight"));
    assert!(track_matches_filter(&t, "CHASE"));
    assert!(track_matches_filter(&t, "death"));
    assert!(track_matches_filter(&t, "chase rain"));
    assert!(track_matches_filter(&t, "beauty midnight"));
    assert!(!track_matches_filter(&t, "chase nonexistent"));
}

#[test]
fn artwork_preview_zoom_and_pan_stay_within_bounds() {
    let frame = rect(100., 100., 400., 400.);
    // At 1x zoom, pan is always zero and UV covers the full square image.
    assert_eq!(clamp_artwork_pan(vec2(50., -50.), frame, 1.0), Vec2::ZERO);
    let uv1 = artwork_uv(frame, 1.0, 1.0, vec2(80., 80.));
    assert!((uv1.min.x).abs() < 1e-5 && (uv1.width() - 1.0).abs() < 1e-5);

    // At 2x zoom, pan clamps to +/- 200px (half frame width) and UV is half-sized.
    assert_eq!(clamp_artwork_pan(vec2(500., -500.), frame, 2.0), vec2(200., -200.));
    let uv_center = artwork_uv(frame, 1.0, 2.0, Vec2::ZERO);
    assert!((uv_center.min.x - 0.25).abs() < 1e-5 && (uv_center.width() - 0.5).abs() < 1e-5);

    // Panning right reveals the left edge of the image (min_x == 0), never going negative.
    let uv_left = artwork_uv(frame, 1.0, 2.0, vec2(200., 0.));
    assert!(uv_left.min.x.abs() < 1e-5 && (uv_left.max.x - 0.5).abs() < 1e-5);

    // Zooming around an off-center point keeps it shifted in the expected direction and clamped.
    let p = artwork_zoom_around(Vec2::ZERO, frame, 1.0, 2.0, vec2(400., 300.));
    assert!((p.x + 100.).abs() < 1e-4 && p.y.abs() < 1e-4);
    assert_eq!(artwork_zoom_around(p, frame, 2.0, 1.0, frame.center()), Vec2::ZERO);

    // Non-square aspect/frame combinations at 1x and zoomed levels must never panic on f32 rounding (#87).
    for aspect_i in 50..150 {
        let aspect = aspect_i as f32 / 100.0;
        for ratio_i in 50..150 {
            let f = rect(0.0, 0.0, ratio_i as f32 * 4.0, 400.0);
            for z in [1.0, 1.01, 1.35, 2.0, 3.0] {
                let uv = artwork_uv(f, aspect, z, vec2(120.0, -80.0));
                assert!(uv.min.x.is_finite() && uv.min.y.is_finite());
                assert!(uv.min.x >= -1e-5 && uv.max.x <= 1.0 + 1e-5);
                assert!(uv.min.y >= -1e-5 && uv.max.y <= 1.0 + 1e-5);
            }
        }
    }
}
