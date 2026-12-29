//! Atomic local Now Playing metadata & lyric file export for OBS, streamers, and desktop bars.
use super::*;
use std::path::PathBuf;

#[derive(Default)]
pub struct NowPlayingExporter {
    last_signature: String,
    last_write: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NowPlayingSnapshot {
    pub title: String,
    pub artists: String,
    pub album: String,
    pub uri: String,
    pub cover_url: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub lyric: String,
}

pub fn export_dir() -> PathBuf {
    mystify_core::user_data::data_dir().join("now-playing")
}

fn write_atomic(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content)?;
    if let Err(_) = std::fs::rename(&tmp, path) {
        std::fs::write(path, content)?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn write_snapshot(dir: &std::path::Path, snap: &NowPlayingSnapshot) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let status = if snap.uri.is_empty() {
        "Stopped"
    } else if snap.playing {
        "Playing"
    } else {
        "Paused"
    };
    let combined = if snap.title.is_empty() {
        String::new()
    } else if snap.artists.is_empty() {
        snap.title.clone()
    } else {
        format!("{} — {}", snap.artists, snap.title)
    };
    write_atomic(&dir.join("track.txt"), &snap.title)?;
    write_atomic(&dir.join("artist.txt"), &snap.artists)?;
    write_atomic(&dir.join("now_playing.txt"), &combined)?;
    write_atomic(&dir.join("status.txt"), status)?;
    write_atomic(&dir.join("lyric.txt"), &snap.lyric)?;
    if let Ok(json) = serde_json::to_string_pretty(snap) {
        write_atomic(&dir.join("now_playing.json"), &json)?;
    }
    Ok(())
}

impl Desk {
    fn current_lyric_line(&self) -> String {
        let Some(song) = &self.audio.now_playing else {
            return String::new();
        };
        let Some(Page::Lyrics(lyrics)) = self.pages.get(&Route::Lyrics(song.uri.clone())).map(AsRef::as_ref) else {
            return String::new();
        };
        if lyrics.sync_type.eq_ignore_ascii_case("UNSYNCED") || lyrics.lines.is_empty() {
            return String::new();
        }
        let pos = (self.audio.position_ms as i64 + self.extra.effective_lyric_offset(&song.uri)).max(0) as u64;
        let idx = lyrics.lines.partition_point(|l| l.start_ms <= pos);
        idx.checked_sub(1)
            .and_then(|i| lyrics.lines.get(i))
            .map(|l| l.words.trim().to_owned())
            .unwrap_or_default()
    }

    /// Writes OBS / desktop overlay files when enabled and state has meaningfully changed.
    pub fn tick_now_playing_file(&mut self) {
        if !self.extra.now_playing_export || cfg!(test) {
            return;
        }
        let lyric = self.current_lyric_line();
        let snap = match &self.audio.now_playing {
            Some(t) => NowPlayingSnapshot {
                title: t.title.clone(),
                artists: t.artist_names.clone(),
                album: t.album.as_ref().map_or_else(String::new, |a| a.name.clone()),
                uri: t.uri.clone(),
                cover_url: t.art.pick(640).unwrap_or_default().to_owned(),
                playing: self.audio.is_playing(),
                position_ms: self.audio.position_ms,
                duration_ms: self.audio.duration_ms,
                lyric,
            },
            None => NowPlayingSnapshot {
                title: String::new(),
                artists: String::new(),
                album: String::new(),
                uri: String::new(),
                cover_url: String::new(),
                playing: false,
                position_ms: 0,
                duration_ms: 0,
                lyric: String::new(),
            },
        };
        let sig = format!("{}|{}|{}|{}", snap.uri, snap.playing, snap.title, snap.lyric);
        let due = self
            .v
            .np_export
            .last_write
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if sig == self.v.np_export.last_signature && (!snap.playing || !due) {
            return;
        }
        self.v.np_export.last_signature = sig;
        self.v.np_export.last_write = Some(Instant::now());
        let dir = export_dir();
        tokio::task::spawn_blocking(move || {
            let _ = write_snapshot(&dir, &snap);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_obs_text_and_json_snapshots_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "mystify-obs-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let snap = NowPlayingSnapshot {
            title: "Midnight City".into(),
            artists: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            uri: "spotify:track:test123".into(),
            cover_url: "https://i.scdn.co/image/cover".into(),
            playing: true,
            position_ms: 42_000,
            duration_ms: 243_000,
            lyric: "Waiting in a car".into(),
        };
        write_snapshot(&dir, &snap).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("track.txt")).unwrap(), "Midnight City");
        assert_eq!(std::fs::read_to_string(dir.join("artist.txt")).unwrap(), "M83");
        assert_eq!(std::fs::read_to_string(dir.join("now_playing.txt")).unwrap(), "M83 — Midnight City");
        assert_eq!(std::fs::read_to_string(dir.join("status.txt")).unwrap(), "Playing");
        assert_eq!(std::fs::read_to_string(dir.join("lyric.txt")).unwrap(), "Waiting in a car");
        let parsed: NowPlayingSnapshot =
            serde_json::from_str(&std::fs::read_to_string(dir.join("now_playing.json")).unwrap()).unwrap();
        assert_eq!(parsed, snap);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
