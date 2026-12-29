//! The menu of a heart that is on.
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn a_heart_shows_where_the_song_is() {
    let paper = "/* @name Paper\n * @layout spotify */\n:root { --bg-top: #ffffff; --bg-bottom: #ffffff; --panel: #f4f4f4; --raised: #e6e6e6; --hover: #d6d6d6; --popup: #ffffff; --text: #111111; --muted: #4a4a4a; --faint: #767676; --accent: #8a4b2f; --ink: #ffffff; }\n";
    for tag in ["flat", "glass", "light"] {
        let mut w = Walk::new(NORMAL).await;
        match tag {
            "light" => assert!(w.app.0.paste_theme(&mut w.host.ctx, paper)),
            _ => w.app.0.set_skin(&mut w.host.ctx, if tag == "flat" { Skin::Spotify } else { Skin::Glass }),
        }
        w.go(Route::item(LIKED)).await;
        w.wait().await;
        let song = w.desk().v.right_targets.iter().find_map(|(_, m)| match m { menus::Menu::Song(t, _) => Some(t.clone()), _ => None }).unwrap();
        assert!(w.desk().saved(&song.uri));
        w.press(w.top("Add to playlist"));
        w.wait().await;
        assert!(w.desk().v.save_menu.is_some());
        w.save(&format!("heart-{tag}-0-open"));
        assert!(w.find("Done").is_none(), "nothing to save yet");
        tick_kitchen(&mut w);
        w.wait().await;
        w.at(vec2(4., 4.));
        assert_eq!(w.uri(), LIKED);
        assert!(w.find("Done").is_some());
        w.save(&format!("heart-{tag}-1-ticked"));
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.desk().v.save_menu.is_none() && w.desk().v.queued_changes.is_empty());
        assert!(w.desk().saved(&song.uri), "looking does not take the like back");
        let kitchen = "spotify:playlist:m_kitchen";
        assert!(!w.desk().v.list_contents[kitchen].uris.contains(&song.uri), "Escape leaves everything as it was");
        w.press(w.top("Add to playlist"));
        w.wait().await;
        tick_kitchen(&mut w);
        w.wait().await;
        w.click("Done");
        assert!(matches!(&w.desk().v.queued_changes[..], [changes::Change::Add(u, t, _)] if u == kitchen && t.uri == song.uri));
    }
}

/// The sidebar has the same names, so it has to be the one in the menu.
fn tick_kitchen(w: &mut Walk) {
    let named: Vec<Vec2> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Kitchen radio").map(|n| n.rect.center()).collect();
    let row = named.into_iter().find(|p| w.desk().v.save_menu.as_ref().unwrap().covers(*p)).unwrap();
    w.press(row);
}
