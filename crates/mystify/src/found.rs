//! Songs found in a playlist, which play on their own.
use super::*;
use pages::track_matches_filter;
use std::rc::Rc;

/// Playback contexts of a search, followed by the list, a question mark and the words.
const CONTEXT: &str = "mystify:found:";

/// The list that a playback context was found in, or the context itself.
pub fn list_of(context: &str) -> &str {
    context.strip_prefix(CONTEXT).map_or(context, |found| found.split('?').next().unwrap_or(found))
}

impl Desk {
    /// What is searched for in the open list.
    pub fn list_query(&self) -> Option<&str> {
        let query = self.v.playlist_find_query.trim();
        (self.v.playlist_find_open && !query.is_empty()).then_some(query)
    }
    /// The songs of `order` that match the search, or all of them without one.
    pub fn list_matches(&self, ctx: &mut Context, tracks: &[Track], order: &Rc<Vec<usize>>) -> Rc<Vec<usize>> {
        type Matches = (Rc<Vec<usize>>, String, Rc<Vec<usize>>);
        let Some(query) = self.list_query() else { return order.clone() };
        let id = Id::new("playlist-matches");
        if let Some((.., matches)) = ctx.try_get::<Matches>(id).filter(|(of, q, _)| Rc::ptr_eq(of, order) && q == query) {
            return matches;
        }
        let matches = Rc::new(order.iter().copied().filter(|&i| track_matches_filter(&tracks[i], query)).collect::<Vec<_>>());
        ctx.set(id, (order.clone(), query.to_owned(), matches.clone()));
        matches
    }
    /// Name and context of the songs found in this list, when they are to play without the rest.
    pub fn found_context(&self, name: &str, uri: &str) -> Option<(String, String)> {
        let query = self.list_query().filter(|_| !self.extra.search_plays_all)?;
        Some((format!("{name} · {query}"), format!("{CONTEXT}{uri}?{}", query.to_lowercase())))
    }
}

#[test]
fn a_search_leads_back_to_its_list() {
    let playlist = "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M";
    assert_eq!(list_of(playlist), playlist);
    assert_eq!(list_of(&format!("{CONTEXT}{playlist}?why? spotify:track:x")), playlist);
    assert_eq!(Route::link(&format!("{CONTEXT}{playlist}?rain")), Some(Route::item(playlist)));
    assert_eq!(Route::link(&format!("{CONTEXT}{}sad?rain", moods::CONTEXT)), Some(Route::item(LIKED)));
}
