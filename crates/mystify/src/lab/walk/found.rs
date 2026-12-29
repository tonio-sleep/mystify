//! Playing the songs found in a playlist.
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn found_songs_play_alone() {
    for (skin, tag) in [(Skin::Spotify, "flat"), (Skin::Glass, "glass")] {
        let mut w = Walk::new(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        let route = Route::item(LIKED);
        w.go(route.clone()).await;
        w.wait().await;
        let page = w.desk().pages[&route].clone();
        let all = page.playback().unwrap().2.len();
        let play = |w: &mut Walk| {
            w.press(w.top("Play"));
            w.desk().player.send(PlayerCommand::SetPaused(true));
        };
        let context = |w: &mut Walk| (w.desk().audio.context_uri.clone(), w.desk().audio.context_len);
        // The whole list is playing already, and Play still starts what was found.
        play(&mut w);
        w.wait().await;
        assert_eq!(context(&mut w), (LIKED.to_owned(), all));
        w.key(Key::Char('f'), true, false);
        w.wait().await;
        w.text("Night Ferry");
        w.wait().await;
        let found = w.desk().v.playlist_find_matches.unwrap().0;
        assert!(found > 1 && found < all);
        play(&mut w);
        w.wait().await;
        w.save(&format!("found-{tag}-0-playing"));
        let fits = |t: &Track| pages::track_matches_filter(t, "night ferry");
        let audio = &w.desk().audio;
        assert_eq!((crate::found::list_of(&audio.context_uri), audio.context_len), (LIKED, found));
        assert!(audio.now_playing.as_ref().is_some_and(fits) && audio.upcoming.iter().all(|i| fits(&i.track)));
        // A song in the list starts the same songs from there.
        let third = w.desk().v.right_targets.iter().filter(|(_, m)| matches!(m, menus::Menu::Song(..))).nth(2).unwrap().0;
        w.press(vec2(third.left() + 18., third.center().y));
        w.desk().player.send(PlayerCommand::SetPaused(true));
        w.wait().await;
        assert_eq!((w.desk().audio.context_index, w.desk().audio.context_len), (2, found));
        // Nothing found, nothing to play.
        let before = w.desk().audio.context_uri.clone();
        w.key(Key::Char('f'), true, false);
        w.wait().await;
        w.text("zzz");
        w.wait().await;
        assert_eq!(w.desk().v.playlist_find_matches.unwrap().0, 0);
        w.save(&format!("found-{tag}-1-nothing"));
        play(&mut w);
        w.wait().await;
        assert_eq!(w.desk().audio.context_uri, before);
        // Without the search it is the whole list again.
        w.tap(Key::Escape);
        w.wait().await;
        play(&mut w);
        w.wait().await;
        assert_eq!(context(&mut w), (LIKED.to_owned(), all));
        // And with the setting off, a search only filters the view.
        w.desk().extra.search_plays_all = true;
        w.key(Key::Char('f'), true, false);
        w.wait().await;
        w.text("Night Ferry");
        w.wait().await;
        let third = w.desk().v.right_targets.iter().filter(|(_, m)| matches!(m, menus::Menu::Song(..))).nth(2).unwrap().0;
        w.press(vec2(third.left() + 18., third.center().y));
        w.desk().player.send(PlayerCommand::SetPaused(true));
        w.wait().await;
        assert_eq!(context(&mut w), (LIKED.to_owned(), all));
        w.tap(Key::Escape);
        w.desk().v.settings_tab = settings::SettingsTab::Audio;
        w.go(Route::Settings).await;
        w.scroll_to("Play only the songs found in a playlist", 330.).await;
        w.save(&format!("found-{tag}-2-setting"));
        w.click("Play only the songs found in a playlist");
        w.wait().await;
        assert!(!w.desk().extra.search_plays_all);
    }
}
