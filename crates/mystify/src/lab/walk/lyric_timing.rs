//! Lyrics that come too early or too late, for one song.
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn one_song_gets_its_own_timing() {
    for (skin, tag) in [(Skin::Spotify, "flat"), (Skin::Glass, "glass")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        let uri = w.desk().audio.now_playing.as_ref().unwrap().uri.clone();
        w.desk().pages.insert(Route::Lyrics(uri.clone()), Arc::new(sung_page()));
        w.desk().extra.track_offsets.clear();
        w.desk().extra.offset = 100;
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        w.save(&format!("timing-{tag}-0-closed"));
        w.click("Song lyric offset");
        w.wait().await;
        w.save(&format!("timing-{tag}-1-open"));
        for label in ["+0.5s", "+0.5s", "+0.05s"] {
            w.click(label);
            w.wait().await;
        }
        let offsets = |w: &mut Walk| [uri.as_str(), "spotify:track:other"].map(|u| w.desk().extra.effective_lyric_offset(u));
        assert_eq!(offsets(&mut w), [1150, 100]);
        w.save(&format!("timing-{tag}-2-moved"));
        w.click("Reset");
        w.wait().await;
        assert!(w.desk().extra.track_offsets.is_empty());
        // The seconds can be typed as well.
        w.desk().v.collection_tools.lyrics.offset_input = "-1,5".into();
        w.click("Apply");
        w.wait().await;
        assert_eq!(offsets(&mut w), [-1400, 100]);
        w.tap(Key::Escape);
        w.wait().await;
        assert!(!w.desk().v.collection_tools.lyrics.offset_open);
        assert_eq!(w.desk().v.pane, Pane::Lyrics);
        w.save(&format!("timing-{tag}-3-marked"));
        w.desk().v.expanded = true;
        w.desk().v.stage.mode = 1;
        w.wait().await;
        w.click("Song lyric offset");
        w.wait().await;
        w.save(&format!("timing-{tag}-4-stage"));
    }
}
