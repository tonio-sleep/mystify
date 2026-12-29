//! Chips above Liked Songs that narrow it to a genre, a mood or an activity.
use super::*;
use pages::is_liked;
use std::rc::Rc;

/// Fewer songs than this are quicker to find by hand.
const MIN_SONGS: usize = 3;
const MAX_CHIPS: usize = 30;
const RETRY: Duration = Duration::from_secs(30);
/// Playback contexts of the filtered list, followed by the word.
pub const CONTEXT: &str = "mystify:liked:tag:";

#[derive(Default)]
pub struct Moods {
    tags: HashMap<String, Vec<String>>,
    /// Grows with `tags`, so that what was made from them is made again.
    version: u64,
    /// The songs (by place and number) whose words were asked for.
    asked: Option<(usize, usize)>,
    loading: bool,
    failed: Option<Instant>,
    chosen: Option<String>,
    open: bool,
    chips: Option<(Key, Rc<Vec<String>>)>,
    narrowed: Option<(Key, String, Rc<Vec<usize>>)>,
}
/// The order of the list and the state of the words. Holding the order keeps its address its own.
type Key = (Rc<Vec<usize>>, u64);
fn same(a: &Key, order: &Rc<Vec<usize>>, version: u64) -> bool {
    Rc::ptr_eq(&a.0, order) && a.1 == version
}

impl Moods {
    /// `None` when Spotify didn't answer.
    pub fn loaded(&mut self, tags: Option<HashMap<String, Vec<String>>>, last: bool) {
        self.loading &= !last;
        match tags {
            Some(tags) => {
                self.tags.extend(tags);
                self.version += 1;
            }
            None => {
                self.asked = None;
                self.failed = Some(Instant::now());
            }
        }
    }
    /// The songs whose words are not known yet, once for each state of the list.
    fn missing(&mut self, tracks: &[Track]) -> Vec<String> {
        let list = (tracks.as_ptr() as usize, tracks.len());
        if self.loading || self.asked == Some(list) || self.failed.is_some_and(|at| at.elapsed() < RETRY) {
            return Vec::new();
        }
        self.asked = Some(list);
        let mut seen = HashSet::new();
        let songs = tracks.iter().map(|t| &t.uri).filter(|u| u.starts_with("spotify:track:"));
        let missing: Vec<String> = songs.filter(|u| !self.tags.contains_key(*u) && seen.insert(*u)).cloned().collect();
        self.loading = !missing.is_empty();
        missing
    }
    fn has(&self, track: &Track, word: &str) -> bool {
        self.tags.get(&track.uri).is_some_and(|tags| tags.iter().any(|t| t == word))
    }
    /// The words that enough songs share, the most common first.
    fn chips(&mut self, tracks: &[Track], order: &Rc<Vec<usize>>) -> Rc<Vec<String>> {
        if let Some((_, chips)) = self.chips.as_ref().filter(|(key, _)| same(key, order, self.version)) {
            return chips.clone();
        }
        let mut count: HashMap<&str, usize> = HashMap::new();
        for tag in tracks.iter().filter_map(|t| self.tags.get(&t.uri)).flatten() {
            *count.entry(tag).or_default() += 1;
        }
        let mut words: Vec<_> = count.into_iter().filter(|(_, n)| *n >= MIN_SONGS).collect();
        words.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let chips = Rc::new(words.into_iter().take(MAX_CHIPS).map(|(w, _)| w.to_owned()).collect::<Vec<_>>());
        self.chips = Some(((order.clone(), self.version), chips.clone()));
        chips
    }
    /// The songs of `order` that fit the chosen word.
    fn narrow(&mut self, tracks: &[Track], order: Rc<Vec<usize>>) -> Rc<Vec<usize>> {
        let Some(word) = self.chosen.clone() else { return order };
        if let Some((.., songs)) = self.narrowed.as_ref().filter(|(key, w, _)| same(key, &order, self.version) && *w == word) {
            return songs.clone();
        }
        let songs = Rc::new(order.iter().copied().filter(|&i| self.has(&tracks[i], &word)).collect::<Vec<_>>());
        if songs.is_empty() {
            // The last one was removed from Liked Songs.
            self.chosen = None;
            return order;
        }
        self.narrowed = Some(((order, self.version), word, songs.clone()));
        songs
    }
}

fn capitalized(word: &str) -> String {
    let mut rest = word.chars();
    rest.next().map_or_else(String::new, |first| first.to_uppercase().chain(rest).collect())
}

impl Desk {
    /// Liked Songs in this order, or those of the chosen genre or mood.
    pub fn narrowed_likes(&mut self, tracks: &[Track], order: Rc<Vec<usize>>) -> Rc<Vec<usize>> {
        self.v.moods.narrow(tracks, order)
    }
    /// What the player calls Liked Songs: a filtered list plays on its own.
    pub fn likes_context(&self, name: &str, uri: &str) -> (String, String) {
        match self.v.moods.chosen.as_deref().filter(|_| is_liked(uri)) {
            Some(word) => (format!("{name} · {}", capitalized(word)), format!("{CONTEXT}{word}")),
            None => (name.to_owned(), uri.to_owned()),
        }
    }
    /// One line of chips, and all of them when asked for. Nothing until Spotify has named some.
    pub fn mood_chips(&mut self, ui: &mut Ui, tracks: &[Track], order: &Rc<Vec<usize>>) {
        if !self.v.rendering_old && !self.v.offline {
            let missing = self.v.moods.missing(tracks);
            if !missing.is_empty() {
                self.jobs.tags(missing);
            }
        }
        let moods = &mut self.v.moods;
        let words = moods.chips(tracks, order);
        if words.is_empty() {
            return;
        }
        const SIZE: f32 = 12.5;
        const HEIGHT: f32 = 30.;
        const GAP: f32 = 8.;
        let full = ui.available_width();
        let width = |ui: &mut Ui, label: &str| (ui.ctx.measure(label, SIZE, Weight::Semibold).x + 24.).min(full);
        let more = tr(if moods.open { "Show less" } else { "Show more" });
        let more_w = width(ui, more);
        // The chosen one stands first, so that it is there in the short line as well.
        let chosen = moods.chosen.clone();
        let words: Vec<(&String, String, f32)> = chosen.iter().chain(words.iter().filter(|w| Some(*w) != chosen.as_ref()))
            .map(|w| (w, capitalized(w)))
            .map(|(w, label)| { let wide = width(ui, &label); (w, label, wide) })
            .collect();
        let fits = words.iter().map(|w| w.2 + GAP).sum::<f32>() - GAP <= full;
        let mut a = row(ui, HEIGHT);
        let mut x = 0.;
        let mut next = chosen.clone();
        for (word, label, wide) in &words {
            let limit = if fits || moods.open { full } else { full - more_w - GAP };
            if x + wide > limit && x > 0. {
                if !moods.open {
                    break;
                }
                ui.space(GAP);
                (a, x) = (row(ui, HEIGHT), 0.);
            }
            let on = chosen.as_ref() == Some(*word);
            if chip(ui, ("mood", word), sub(a, x, 0., *wide, HEIGHT), label, SIZE, on) {
                next = (!on).then(|| (*word).clone());
            }
            x += wide + GAP;
        }
        if !fits {
            if x + more_w > full {
                ui.space(GAP);
                (a, x) = (row(ui, HEIGHT), 0.);
            }
            if chip(ui, "more-moods", sub(a, x, 0., more_w, HEIGHT), more, SIZE, false) {
                moods.open ^= true;
                ui.ctx.request_repaint();
            }
        }
        if next != chosen {
            moods.chosen = next;
            ui.ctx.request_repaint();
        }
        ui.space(10.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn likes_are_narrowed_to_a_word_and_back() {
        let tracks: Vec<Track> = (0..6).map(|n| Track { uri: format!("spotify:track:{n}"), ..Default::default() }).collect();
        let order = Rc::new(vec![5, 4, 3, 2, 1, 0]);
        let mut moods = Moods::default();
        assert_eq!(moods.missing(&tracks).len(), 6);
        assert!(moods.missing(&tracks).is_empty(), "asked for once");
        assert!(moods.chips(&tracks, &order).is_empty());
        let words = |n: usize| if n % 2 == 0 { vec!["chill".to_owned(), "rare".into()] } else { vec!["chill".to_owned(), "rock".into()] };
        let mut tags: HashMap<_, _> = tracks.iter().enumerate().map(|(n, t)| (t.uri.clone(), words(n))).collect();
        tags.insert(tracks[0].uri.clone(), Vec::new());
        moods.loaded(Some(tags), true);
        assert_eq!(*moods.chips(&tracks, &order), ["chill", "rock"], "two songs are too few for a chip");
        assert_eq!(moods.narrow(&tracks, order.clone()), order);
        moods.chosen = Some("rock".into());
        assert_eq!(*moods.narrow(&tracks, order.clone()), [5, 3, 1]);
        // The last song with that word is gone.
        moods.chosen = Some("rare".into());
        assert_eq!(moods.narrow(&tracks[..2], Rc::new(vec![1, 0])).len(), 2);
        assert_eq!(moods.chosen, None);
        assert_eq!(capitalized("indie rock"), "Indie rock");
    }

    #[test]
    fn a_failed_request_is_tried_again_later() {
        let tracks = [Track { uri: "spotify:track:a".into(), ..Default::default() }];
        let mut moods = Moods::default();
        assert_eq!(moods.missing(&tracks).len(), 1);
        moods.loaded(None, true);
        assert!(moods.missing(&tracks).is_empty());
        moods.failed = None;
        assert_eq!(moods.missing(&tracks).len(), 1);
    }
}
