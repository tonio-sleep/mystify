//! Genres and moods above Liked Songs.
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn liked_songs_by_mood() {
    for (skin, tag) in [(Skin::Spotify, "flat"), (Skin::Glass, "glass")] {
        let mut w = Walk::new(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(list_of_likes()).await;
        w.wait().await;
        w.save(&format!("moods-{tag}-0-all"));
        w.click("Sad");
        w.wait().await;
        w.save(&format!("moods-{tag}-1-sad"));
        let fits = |t: &Track| fixture::tags(&[t.uri.clone()])[&t.uri].contains(&"sad".to_owned());
        assert!(w.desk().v.right_targets.iter().all(|(_, menu)| match menu {
            menus::Menu::Song(t, _) => fits(t),
            _ => true,
        }));
        // Play takes what is shown, and nothing else.
        w.press(w.top("Play"));
        w.desk().player.send(PlayerCommand::SetPaused(true));
        w.wait().await;
        let page = w.desk().pages[&list_of_likes()].clone();
        let sad = page.playback().unwrap().2.iter().filter(|t| fits(t)).count();
        let audio = &w.desk().audio;
        assert_eq!((audio.context_uri.as_str(), audio.context_len), ("mystify:liked:tag:sad", sad));
        assert!(audio.now_playing.as_ref().is_some_and(fits) && audio.upcoming.iter().all(|i| fits(&i.track)));
        assert_eq!(Route::link("mystify:liked:tag:sad"), Some(list_of_likes()));
        if w.node("Show more").is_some() {
            w.click("Show more");
            w.wait().await;
            w.save(&format!("moods-{tag}-2-more"));
            w.click("Show less");
            w.wait().await;
        }
        w.click("Sad");
        w.wait().await;
        assert_eq!(w.desk().likes_context("Liked Songs", LIKED).1, LIKED);
        w.save(&format!("moods-{tag}-3-off"));
    }
}

fn list_of_likes() -> Route {
    Route::item(LIKED)
}
