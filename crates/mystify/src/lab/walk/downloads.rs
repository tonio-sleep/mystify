//! Several playlists downloaded one after another.
use super::own_themes::seconds;
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn playlists_wait_for_their_download() {
    for (skin, tag) in [(Skin::Spotify, "flat"), (Skin::Glass, "glass")] {
        let mut w = Walk::new(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        let first = "spotify:playlist:m_road";
        w.desk().download = Some(offline::ActiveDownload {
            uri: first.into(), title: "Дорога домой".into(), done: 3, total: 20, canceling: false, cancel: Default::default(),
        });
        for id in ["m_kitchen", "m_late", "m_kitchen"] {
            w.go(list(id)).await;
            w.wait().await;
            w.press(w.top("More options"));
            w.wait().await;
            // A playlist that waits offers to cancel, so it is never there twice.
            if w.desk().is_downloading(&format!("spotify:playlist:{id}")) {
                assert!(w.find("Download for offline listening").is_none() && w.find("Cancel download").is_some());
                w.tap(Key::Escape);
            } else {
                w.click("Download for offline listening");
            }
            w.wait().await;
        }
        let waiting = |w: &mut Walk| w.desk().v.download_queue.iter().map(|q| q.uri.rsplit(':').next().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(waiting(&mut w), ["m_kitchen", "m_late"]);
        assert!(w.desk().v.download_queue.iter().all(|q| !q.title.is_empty()));
        w.desk().v.settings_tab = settings::SettingsTab::System;
        w.go(Route::Settings).await;
        seconds(&mut w, 0.6).await;
        w.save(&format!("downloads-{tag}-0-waiting"));
        // The second "Cancel" belongs to the first one that waits.
        let mut cancels: Vec<Rect> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Cancel").map(|n| n.rect).collect();
        cancels.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(cancels.len(), 3);
        w.press(cancels[1].center());
        w.wait().await;
        assert_eq!(waiting(&mut w), ["m_late"]);
        assert_eq!(w.desk().download.as_ref().unwrap().uri, first);
        // One that fails or is stopped makes room for the next.
        w.app.0.download_done(&mut w.host.ctx, first, worker::DownloadOutcome::Failed("No".into()));
        assert!(waiting(&mut w).is_empty());
        assert_eq!(w.desk().download.as_ref().unwrap().uri, "spotify:playlist:m_late");
        w.desk().download.take().unwrap().cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
