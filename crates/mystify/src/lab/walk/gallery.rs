//! The third choice in Settings: whole themes.
use super::{own_themes::seconds, *};

async fn appearance(w: &mut Walk) {
    w.go(Route::Settings).await;
    w.click("Appearance");
    w.wait().await;
}

fn chosen(w: &mut Walk) -> (String, Option<Skin>) {
    let extra = &w.desk().extra;
    (extra.theme.clone(), extra.skin)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn a_theme_is_picked_and_copied() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    let usual = w.desk().look;
    appearance(&mut w).await;
    w.save("0-choices");
    w.click("Themes");
    w.wait().await;
    w.scroll_to("Choose image…", 400.).await;
    let shown = |w: &mut Walk, label: &str| w.host.ctx.access_nodes().iter().any(|n| n.label == label);
    assert!(!["New theme", "Add theme…", "Custom theme"].iter().any(|l| shown(&mut w, l)), "Liquid Glass only has the themes of the app");
    w.save("1-glass");
    w.scroll_to("Terminal", 300.).await;
    w.save("1-gallery");
    w.click("Terminal");
    w.wait().await;
    assert_eq!(chosen(&mut w), ("gallery:terminal".to_owned(), Some(Skin::Spotify)));
    assert_eq!((w.desk().look.row, w.desk().look.gap), (38., 8.));
    w.save("2-terminal");
    w.scroll_to("Change a copy", 400.).await;
    w.save("3-copy");
    w.click("Change a copy");
    w.wait().await;
    let id = w.desk().extra.theme.clone();
    let source = std::fs::read_to_string(themes::folder().join(id.strip_prefix("file:").expect("a file"))).unwrap();
    assert!(source.contains("@name My Terminal") && source.contains("--accent: #39ff6a") && !source.contains("@author Mystify"), "{source}");
    w.scroll_to("Theme name", 60.).await;
    w.save("4-editor");
    // From one listener to another, as text.
    w.scroll_to("Copy theme", 400.).await;
    w.click("Copy theme");
    w.wait().await;
    w.save("4-shared");
    w.at(Vec2::ZERO);
    w.events(&[E::Paste(format!("```css\n{}\n```", source.replace("My Terminal", "Sent")))]);
    w.wait().await;
    assert_eq!((w.desk().theme_name().as_str(), w.desk().themes.own("file:my-theme-2.css").is_some()), ("Sent", true));
    // Back to a layout without any theme.
    w.app.0.set_theme(&mut w.host.ctx, "gallery:vinyl");
    w.wait().await;
    w.scroll_to("Liquid Glass", 300.).await;
    w.click("Liquid Glass");
    w.wait().await;
    assert_eq!(chosen(&mut w), (String::new(), Some(Skin::Glass)));
    assert_eq!(w.desk().look, usual);
    w.save("5-back");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn every_theme_of_the_gallery() {
    let mut w = Walk::playing(NORMAL).await;
    for theme in themes::shipped() {
        w.app.0.set_theme(&mut w.host.ctx, &theme.id);
        for (name, page) in [("home", Route::home()), ("playlist", list("m_road"))] {
            w.go(page).await;
            w.save(&format!("{}-{name}", theme.name));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn the_background_moves_while_a_song_plays() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    play_sound(&mut w, "water").await;
    w.go(Route::home()).await;
    // Away from everything that is drawn over the background.
    let moved = |w: &mut Walk| {
        let strip = |w: &mut Walk| w.host.pixels()[..(NORMAL.0 * 4 * 40) as usize].to_vec();
        let before = strip(w);
        w.frames(400);
        before.iter().zip(strip(w)).filter(|(a, b)| a.abs_diff(*b) > 2).count() > 5_000
    };
    w.save("drift-0-off");
    assert!(!moved(&mut w));
    w.desk().extra.moving_background = true;
    w.frames(60);
    for n in 1..4 {
        assert!(moved(&mut w));
        w.save(&format!("drift-{n}"));
    }
    w.desk().extra.reduce = true;
    w.frames(60);
    assert!(!moved(&mut w));
    w.desk().extra.reduce = false;
    w.app.0.set_theme(&mut w.host.ctx, "gallery:aurora");
    w.frames(60);
    assert!(moved(&mut w));
    w.save("drift-4-theme");
    w.go(Route::Settings).await;
    w.click("Appearance");
    w.wait().await;
    w.scroll_to("Moving background", 400.).await;
    w.save("drift-5-settings");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn parts_are_where_the_theme_puts_them() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Spotify);
    w.wait().await;
    assert!(w.find("Expand player").unwrap().y > 700.);
    w.app.0.set_theme(&mut w.host.ctx, "gallery:terminal");
    w.go(list("m_road")).await;
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    assert!(w.find("Expand player").unwrap().y < 200.);
    w.save("parts-0-queue");
    w.click("More controls");
    w.wait().await;
    w.save("parts-1-menu");
    w.tap(Key::Escape);
    w.desk().v.pane = Pane::None;
    w.app.0.set_theme(&mut w.host.ctx, "gallery:vinyl");
    play_sound(&mut w, "water").await;
    w.go(Route::home()).await;
    w.save("parts-2-record");
    w.click("Expand player");
    w.wait().await;
    w.save("parts-3-stage");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn scripts_bring_themes_to_life() {
    let mut w = Walk::playing(NORMAL).await;
    play_sound(&mut w, "water").await;
    for id in ["dynamic", "chameleon", "daylight", "spectrum"] {
        w.app.0.set_theme(&mut w.host.ctx, &format!("gallery:{id}"));
        w.go(Route::home()).await;
        seconds(&mut w, 2.5).await;
        w.save(&format!("script-{id}-home"));
        w.go(list("m_road")).await;
        seconds(&mut w, 0.5).await;
        w.save(&format!("script-{id}-playlist"));
        assert_eq!(w.desk().extensions.error(&format!("theme-gallery-{id}")), None);
        assert_ne!(accent_color(), w.desk().themes.find(&format!("gallery:{id}")).unwrap().colors.accent.unwrap(), "{id}");
    }
    // The library is on the right there. Its edge makes it wider, and the queue opens next to it.
    let wide = |w: &mut Walk| w.host.ctx.screen.right() - w.desk().v.library_edge.left();
    let before = wide(&mut w);
    let edge = w.desk().v.library_edge.center();
    w.at(edge);
    w.events(&[E::PointerDown]);
    w.at(edge - vec2(60., 0.));
    w.events(&[E::PointerUp]);
    w.wait().await;
    let after = wide(&mut w);
    assert!((after - before - 60.).abs() < 4., "{before} {after}");
    w.desk().v.pane = Pane::Queue;
    seconds(&mut w, 0.4).await;
    assert!(w.find("Create").unwrap().x > NORMAL.0 as f32 * 0.7);
    w.save("script-spectrum-queue");
    seconds(&mut w, 2.).await;
    w.save("script-spectrum-queue-open");
    w.desk().v.pane = Pane::None;
    w.desk().extra.compact = true;
    seconds(&mut w, 2.).await;
    w.save("script-spectrum-covers");
    w.click("Mix");
    seconds(&mut w, 2.5).await;
    w.save("script-spectrum-mix");
    w.desk().extra.compact = false;
    w.go(Route::home()).await;
    w.app.0.set_theme(&mut w.host.ctx, "gallery:dynamic");
    w.go(Route::home()).await;
    seconds(&mut w, 1.).await;
    w.click("Light colors");
    for _ in 0..40 {
        if css::active().bg_top == Some(Color::hex(0xffffff)) {
            break;
        }
        seconds(&mut w, 0.25).await;
    }
    assert_eq!((css::active().bg_top, css::light()), (Some(Color::hex(0xffffff)), true));
    w.save("script-light-home");
    w.go(list("m_road")).await;
    w.desk().v.pane = Pane::Queue;
    seconds(&mut w, 0.5).await;
    w.save("script-light-playlist");
    w.desk().v.pane = Pane::None;
    appearance(&mut w).await;
    w.scroll_to("Light instead of dark", 300.).await;
    w.save("script-light-settings");
    // Nothing of it stays with the next theme.
    w.app.0.set_theme(&mut w.host.ctx, "gallery:terminal");
    seconds(&mut w, 0.5).await;
    assert_eq!((accent_color(), w.desk().extensions.buttons().len()), (Color::hex(0x39ff6a), 0));
    w.save("script-over");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn a_script_only_changes_the_look() {
    let mut w = Walk::playing(NORMAL).await;
    play_sound(&mut w, "water").await;
    w.go(Route::Settings).await;
    let playing = w.desk().local.position_ms;
    let theme = "/* @name Greedy */\n:root { --accent: #ff0000; }\n<script>\nMystify.theme.set({ accent: '#00ff00' });\nMystify.Player.pause();\nMystify.Player.seek(200000);\nMystify.Platform.ClipboardAPI.copy('taken');\n</script>\n";
    assert!(w.app.0.paste_theme(&mut w.host.ctx, theme));
    seconds(&mut w, 2.).await;
    assert_eq!((w.desk().theme_name().as_str(), accent_color()), ("Greedy", Color::hex(0x00ff00)));
    let id = w.desk().extra.theme.replace(':', "-");
    let error = w.desk().extensions.error(&format!("theme-{id}")).unwrap_or_default();
    assert!(error.contains("only change how the app looks"), "{error:?}");
    assert!(w.desk().audio.is_playing(), "the music goes on");
    assert!(w.desk().local.position_ms < playing + 60_000, "nor did it jump");
    appearance(&mut w).await;
    w.scroll_to("Theme name", 200.).await;
    w.save("script-refused");
    // Its text goes along when the theme is shared, and an edit of the file starts it anew.
    let file = themes::folder().join(w.desk().extra.theme.trim_start_matches("file:"));
    let source = std::fs::read_to_string(&file).unwrap();
    assert!(source.contains("ClipboardAPI"));
    std::fs::write(&file, "/* @name Greedy */\n<script>\nMystify.theme.set({ accent: '#0000ff' });\n</script>\n").unwrap();
    seconds(&mut w, 2.5).await;
    assert_eq!((accent_color(), w.desk().extensions.error(&format!("theme-{id}"))), (Color::hex(0x0000ff), None));
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn a_light_theme_reads_everywhere() {
    let mut w = Walk::playing(NORMAL).await;
    play_sound(&mut w, "water").await;
    let theme = "/* @name Paper\n * @layout spotify */\n:root { --bg-top: #ffffff; --bg-bottom: #ffffff; --panel: #f4f4f4; --raised: #e6e6e6; --hover: #d6d6d6; --popup: #ffffff; --text: #111111; --muted: #4a4a4a; --faint: #767676; --accent: #8a4b2f; --ink: #ffffff; }\n";
    assert!(w.app.0.paste_theme(&mut w.host.ctx, theme));
    seconds(&mut w, 1.).await;
    for (name, route) in [("search", Route::Search("vera".into())), ("browse", Route::Search(String::new())), ("artist", Route::item("spotify:artist:juno")), ("settings", Route::Settings)] {
        w.go(route).await;
        w.save(&format!("light-{name}"));
    }
    w.click("Extensions");
    w.wait().await;
    w.save("light-extensions");
    w.go(list("m_road")).await;
    for (name, pane) in [("details", Pane::Details), ("devices", Pane::Connect), ("lyrics", Pane::Lyrics)] {
        w.desk().v.pane = pane;
        seconds(&mut w, 0.4).await;
        w.save(&format!("light-{name}"));
    }
    w.desk().v.pane = Pane::None;
    seconds(&mut w, 0.4).await;
    let row = w.host.ctx.access_nodes().iter().find(|n| n.label.contains("Cabin 412")).map(|n| n.rect.center()).unwrap();
    w.right_press(row);
    seconds(&mut w, 1.).await;
    w.save("light-menu");
    w.host.ctx.close_popups();
    w.desk().expand_player();
    seconds(&mut w, 2.5).await;
    w.save("light-stage");
}
