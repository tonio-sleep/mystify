//! Fuzzy-searchable Command Palette (Ctrl+Shift+P) and Idle Full-Screen Screensaver helper.
use super::*;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub focus_input: bool,
    pub last_activity: Option<Instant>,
    pub last_pointer: Option<Vec2>,
    pub idle_triggered: bool,
}

#[derive(Clone, Debug)]
enum PaletteAction {
    Go(Route),
    OpenEq,
    TogglePane(Pane),
    ToggleFullScreen,
    TogglePlay,
    Skip(i8),
    ToggleShuffle,
    CycleRepeat,
    Mute,
    UndoPlayback,
    ToggleBookmark,
    NextBookmark,
    ToggleEq,
    Vibe(equalizer::VibePreset),
    NudgePitch(f32),
    ResetPitch,
    ToggleMono,
    ToggleCrossfeed,
    CycleVisualizer,
    ToggleVisualizer,
    StartFocus(u32, u32),
    StopFocus,
    SleepMinutes(u32),
    SleepEndOfTrack,
    CancelSleep,
    ApplyGalleryTheme(String),
    ToggleSkin,
    ToggleMinimalView,
    ToggleObsExport,
    OpenObsFolder,
    CopyTracklist,
    ExportM3u,
}

struct PaletteItem {
    category: &'static str,
    title: String,
    shortcut: &'static str,
    icon: Icon,
    action: PaletteAction,
}

/// Case-insensitive fuzzy subsequence scorer. Returns higher scores for tighter/prefix matches.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let t = text.to_lowercase();
    if let Some(pos) = t.find(&q) {
        let mut score = 120 - (pos as i32).min(80);
        if pos == 0 {
            score += 60;
        }
        return Some(score);
    }
    let mut qi = q.chars().peekable();
    let mut score = 0i32;
    let mut prev_match = false;
    let mut prev_sep = true;
    for ch in t.chars() {
        if qi.peek() == Some(&ch) {
            qi.next();
            score += 10;
            if prev_match {
                score += 12;
            }
            if prev_sep {
                score += 15;
            }
            prev_match = true;
        } else {
            prev_match = false;
        }
        prev_sep = !ch.is_alphanumeric();
    }
    qi.peek().is_none().then_some(score)
}

/// Formats a clean human-readable tracklist for clipboard sharing.
pub fn format_tracklist_text(title: &str, tracks: &[Track]) -> String {
    let mut out = String::new();
    if !title.is_empty() {
        out.push_str(title);
        out.push_str("\n\n");
    }
    for (i, t) in tracks.iter().enumerate() {
        let artists = if t.artist_names.is_empty() {
            "Unknown artist"
        } else {
            t.artist_names.as_str()
        };
        let dur = format_ms(t.duration_ms);
        out.push_str(&format!("{}. {} — {} ({dur})\n", i + 1, artists, t.title));
    }
    out
}

/// Formats an Extended M3U8 playlist file for backup/import into external players.
pub fn format_tracklist_m3u(title: &str, tracks: &[Track]) -> String {
    let mut out = String::from("#EXTM3U\n");
    if !title.is_empty() {
        let clean_title = title.replace(['\r', '\n'], " ");
        out.push_str(&format!("#PLAYLIST:{clean_title}\n"));
    }
    for t in tracks {
        let secs = (t.duration_ms / 1000) as i64;
        let artists = if t.artist_names.is_empty() {
            "Unknown artist"
        } else {
            t.artist_names.as_str()
        };
        let line_title = format!("{artists} - {}", t.title).replace(['\r', '\n'], " ");
        let location = if let Some(path) = local_files::path_for_uri(&t.uri) {
            path.display().to_string()
        } else if let Some(id) = t.uri.strip_prefix("spotify:track:") {
            format!("https://open.spotify.com/track/{id}")
        } else {
            t.uri.clone()
        };
        out.push_str(&format!("#EXTINF:{secs},{line_title}\n{location}\n"));
    }
    out
}

impl Desk {
    pub fn open_command_palette(&mut self, ctx: &mut Context) {
        self.v.palette.open = true;
        self.v.palette.query.clear();
        self.v.palette.selected = 0;
        self.v.palette.focus_input = true;
        ctx.close_popups();
        ctx.request_repaint();
    }

    pub fn close_command_palette(&mut self, ctx: &mut Context) {
        self.v.palette.open = false;
        self.v.palette.focus_input = false;
        ctx.set_focus(None);
        ctx.request_repaint();
    }

    pub fn current_page_tracklist(&self) -> Option<(String, Vec<Track>)> {
        let page = self.pages.get(&self.route)?;
        let (title, _, tracks) = page.playback()?;
        (!tracks.is_empty()).then(|| (title.to_owned(), tracks.to_vec()))
    }

    pub fn copy_current_tracklist(&mut self, ctx: &mut Context) {
        let Some((title, tracks)) = self.current_page_tracklist() else {
            ctx.toast(Some(Icon::Info), tr("Open a playlist or album to copy its tracklist"));
            return;
        };
        ctx.copy_text(format_tracklist_text(&title, &tracks));
        ctx.toast(Some(Icon::Copy), tr("Tracklist copied to clipboard"));
    }

    pub fn export_current_m3u(&mut self, ctx: &mut Context) {
        let Some((title, tracks)) = self.current_page_tracklist() else {
            ctx.toast(Some(Icon::Info), tr("Open a playlist or album to export M3U"));
            return;
        };
        let content = format_tracklist_m3u(&title, &tracks);
        self.jobs.export_playlist_m3u(title, content);
    }

    fn palette_items(&self) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem { category: "Playback", title: tr("Play or pause").into(), shortcut: "Space", icon: Icon::Play, action: PaletteAction::TogglePlay },
            PaletteItem { category: "Playback", title: tr("Next track").into(), shortcut: "Ctrl →", icon: Icon::SkipForward, action: PaletteAction::Skip(1) },
            PaletteItem { category: "Playback", title: tr("Previous track").into(), shortcut: "Ctrl ←", icon: Icon::SkipBack, action: PaletteAction::Skip(-1) },
            PaletteItem { category: "Playback", title: tr("Toggle shuffle").into(), shortcut: "Ctrl S", icon: Icon::Shuffle, action: PaletteAction::ToggleShuffle },
            PaletteItem { category: "Playback", title: tr("Cycle repeat mode").into(), shortcut: "Ctrl R", icon: Icon::Repeat, action: PaletteAction::CycleRepeat },
            PaletteItem { category: "Playback", title: tr("Mute or unmute").into(), shortcut: "M", icon: Icon::Volume, action: PaletteAction::Mute },
            PaletteItem { category: "Playback", title: tr("Undo playback change").into(), shortcut: "Ctrl Z", icon: Icon::Backward, action: PaletteAction::UndoPlayback },
            PaletteItem { category: "Bookmark", title: tr("Add or remove track bookmark").into(), shortcut: "B", icon: Icon::Clock, action: PaletteAction::ToggleBookmark },
            PaletteItem { category: "Bookmark", title: tr("Jump to next track bookmark").into(), shortcut: "Shift B", icon: Icon::Clock, action: PaletteAction::NextBookmark },
            PaletteItem { category: "Sound", title: tr("Open Equalizer & Pitch Shifter").into(), shortcut: "E", icon: Icon::Sliders, action: PaletteAction::OpenEq },
            PaletteItem { category: "Sound", title: tr("Toggle Equalizer").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::ToggleEq },
            PaletteItem { category: "Sound", title: tr("Vibe: Lo-Fi Rain").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::Vibe(equalizer::VibePreset::LofiRain) },
            PaletteItem { category: "Sound", title: tr("Vibe: Slowed + Reverb").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::Vibe(equalizer::VibePreset::SlowedReverb) },
            PaletteItem { category: "Sound", title: tr("Vibe: Nightcore").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::Vibe(equalizer::VibePreset::Nightcore) },
            PaletteItem { category: "Sound", title: tr("Vibe: Deep Focus").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::Vibe(equalizer::VibePreset::DeepFocus) },
            PaletteItem { category: "Sound", title: tr("Vibe: Reset to Clean").into(), shortcut: "", icon: Icon::Repeat, action: PaletteAction::Vibe(equalizer::VibePreset::Clean) },
            PaletteItem { category: "Pitch", title: tr("Raise pitch +1 semitone").into(), shortcut: "]", icon: Icon::Plus, action: PaletteAction::NudgePitch(1.) },
            PaletteItem { category: "Pitch", title: tr("Lower pitch −1 semitone").into(), shortcut: "[", icon: Icon::Minus, action: PaletteAction::NudgePitch(-1.) },
            PaletteItem { category: "Pitch", title: tr("Reset pitch to original key").into(), shortcut: "\\", icon: Icon::Repeat, action: PaletteAction::ResetPitch },
            PaletteItem { category: "Spatial", title: tr("Toggle Mono downmix").into(), shortcut: "", icon: Icon::Volume, action: PaletteAction::ToggleMono },
            PaletteItem { category: "Spatial", title: tr("Toggle Headphone crossfeed").into(), shortcut: "", icon: Icon::Volume, action: PaletteAction::ToggleCrossfeed },
            PaletteItem { category: "Focus", title: tr("Start Focus timer (25 / 5 min)").into(), shortcut: "Alt P", icon: Icon::Clock, action: PaletteAction::StartFocus(25, 5) },
            PaletteItem { category: "Focus", title: tr("Start Deep Work timer (50 / 10 min)").into(), shortcut: "", icon: Icon::Clock, action: PaletteAction::StartFocus(50, 10) },
            PaletteItem { category: "Focus", title: tr("Start Quick Sprint timer (15 / 3 min)").into(), shortcut: "", icon: Icon::Clock, action: PaletteAction::StartFocus(15, 3) },
            PaletteItem { category: "Focus", title: tr("Stop Focus timer").into(), shortcut: "", icon: Icon::Close, action: PaletteAction::StopFocus },
            PaletteItem { category: "Sleep", title: tr("Sleep timer: 15 minutes").into(), shortcut: "", icon: Icon::Clock, action: PaletteAction::SleepMinutes(15) },
            PaletteItem { category: "Sleep", title: tr("Sleep timer: 30 minutes").into(), shortcut: "", icon: Icon::Clock, action: PaletteAction::SleepMinutes(30) },
            PaletteItem { category: "Sleep", title: tr("Sleep timer: End of track").into(), shortcut: "", icon: Icon::Clock, action: PaletteAction::SleepEndOfTrack },
            PaletteItem { category: "Sleep", title: tr("Cancel sleep timer").into(), shortcut: "", icon: Icon::Close, action: PaletteAction::CancelSleep },
            PaletteItem { category: "Navigate", title: tr("Go to Home").into(), shortcut: "", icon: Icon::Home, action: PaletteAction::Go(Route::home()) },
            PaletteItem { category: "Navigate", title: tr("Go to Listening history & stats").into(), shortcut: "Ctrl H", icon: Icon::Clock, action: PaletteAction::Go(Route::Listening) },
            PaletteItem { category: "Navigate", title: tr("Go to Local Files").into(), shortcut: "", icon: Icon::Folder, action: PaletteAction::Go(Route::Files) },
            PaletteItem { category: "Navigate", title: tr("Go to Quick discover").into(), shortcut: "", icon: Icon::Music, action: PaletteAction::Go(Route::Discover) },
            PaletteItem { category: "Navigate", title: tr("Open AI Playlist Studio (OrcaRouter + Last.fm)").into(), shortcut: "Ctrl Shift A", icon: Icon::Sparkles, action: PaletteAction::Go(Route::AiPlaylist) },
            PaletteItem { category: "Navigate", title: tr("Go to Settings").into(), shortcut: "", icon: Icon::Gear, action: PaletteAction::Go(Route::Settings) },
            PaletteItem { category: "Panel", title: tr("Toggle Lyrics panel").into(), shortcut: "L", icon: Icon::Lyrics, action: PaletteAction::TogglePane(Pane::Lyrics) },
            PaletteItem { category: "Panel", title: tr("Toggle Queue panel").into(), shortcut: "Q", icon: Icon::MusicQueue, action: PaletteAction::TogglePane(Pane::Queue) },
            PaletteItem { category: "Panel", title: tr("Toggle Friend Activity panel").into(), shortcut: "", icon: Icon::User, action: PaletteAction::TogglePane(Pane::Friends) },
            PaletteItem { category: "Visual", title: tr("Toggle Full-Screen Mode").into(), shortcut: "F11", icon: Icon::ArrowsOut, action: PaletteAction::ToggleFullScreen },
            PaletteItem { category: "Visual", title: tr("Toggle Full-Screen Visualizer").into(), shortcut: "", icon: Icon::Sliders, action: PaletteAction::ToggleVisualizer },
            PaletteItem { category: "Visual", title: tr("Cycle Visualizer Style").into(), shortcut: "V", icon: Icon::Sliders, action: PaletteAction::CycleVisualizer },
            PaletteItem { category: "Visual", title: tr("Switch Liquid Glass / Mystify layout").into(), shortcut: "", icon: Icon::Grid, action: PaletteAction::ToggleSkin },
            PaletteItem { category: "Visual", title: tr("Toggle Minimal View (calm layout)").into(), shortcut: "Alt Z", icon: Icon::Eye, action: PaletteAction::ToggleMinimalView },
            PaletteItem { category: "Export", title: tr("Copy current playlist/album tracklist").into(), shortcut: "", icon: Icon::Copy, action: PaletteAction::CopyTracklist },
            PaletteItem { category: "Export", title: tr("Export current playlist/album as M3U8").into(), shortcut: "", icon: Icon::Download, action: PaletteAction::ExportM3u },
            PaletteItem { category: "Streamer", title: tr("Toggle OBS Now Playing file export").into(), shortcut: "", icon: Icon::Folder, action: PaletteAction::ToggleObsExport },
            PaletteItem { category: "Streamer", title: tr("Open OBS Now Playing folder").into(), shortcut: "", icon: Icon::Folder, action: PaletteAction::OpenObsFolder },
        ];
        for theme in themes::gallery::all() {
            items.push(PaletteItem {
                category: "Theme",
                title: format!("{} · {}", tr("Theme"), theme.name),
                shortcut: "",
                icon: Icon::Grid,
                action: PaletteAction::ApplyGalleryTheme(theme.id.clone()),
            });
        }
        items
    }

    fn execute_palette_action(&mut self, ctx: &mut Context, action: PaletteAction) {
        self.close_command_palette(ctx);
        match action {
            PaletteAction::Go(route) => {
                self.v.expanded = false;
                self.v.fullscreen = false;
                self.go(route);
            }
            PaletteAction::OpenEq => {
                if self.v.expanded {
                    self.v.stage.eq_open = true;
                } else {
                    self.v.settings_tab = settings::SettingsTab::Audio;
                    self.v.unfolded.insert("equalizer");
                    self.extra.open_settings.insert("equalizer".into());
                    self.go(Route::Settings);
                }
            }
            PaletteAction::TogglePane(pane) => self.flip(pane),
            PaletteAction::ToggleFullScreen => self.full_screen(),
            PaletteAction::TogglePlay => self.toggle(),
            PaletteAction::Skip(step) => self.skip(step),
            PaletteAction::ToggleShuffle => self.toggle_shuffle_active(),
            PaletteAction::CycleRepeat => self.cycle_repeat_active(),
            PaletteAction::Mute => self.mute(),
            PaletteAction::UndoPlayback => self.undo_playback(ctx),
            PaletteAction::ToggleBookmark => self.toggle_track_bookmark(ctx),
            PaletteAction::NextBookmark => self.jump_next_bookmark(ctx),
            PaletteAction::ToggleEq => {
                self.extra.eq_enabled ^= true;
                self.player.equalizer().configure(self.extra.eq_config());
                self.save();
                ctx.toast(Some(Icon::Sliders), if self.extra.eq_enabled { tr("Equalizer on") } else { tr("Equalizer off") });
            }
            PaletteAction::Vibe(v) => self.apply_vibe(ctx, v),
            PaletteAction::NudgePitch(d) => self.nudge_pitch(ctx, d),
            PaletteAction::ResetPitch => self.reset_pitch(ctx),
            PaletteAction::ToggleMono => {
                let is_mono = self.extra.eq_stereo_width.is_some_and(|w| w < 0.02);
                self.extra.eq_stereo_width = if is_mono { None } else { Some(0.) };
                self.player.equalizer().configure(self.extra.eq_config());
                self.save();
                ctx.toast(Some(Icon::Volume), if is_mono { tr("Stereo restored") } else { tr("Mono enabled") });
            }
            PaletteAction::ToggleCrossfeed => {
                let on = self.extra.eq_crossfeed > 0.02;
                self.extra.eq_crossfeed = if on { 0. } else { 0.65 };
                self.player.equalizer().configure(self.extra.eq_config());
                self.save();
                ctx.toast(Some(Icon::Volume), if on { tr("Headphone crossfeed off") } else { tr("Headphone crossfeed on") });
            }
            PaletteAction::ToggleVisualizer => {
                self.extra.stage_visualizer ^= true;
                self.save();
                ctx.toast(Some(Icon::Sliders), if self.extra.stage_visualizer { tr("Visualizer on") } else { tr("Visualizer off") });
            }
            PaletteAction::CycleVisualizer => {
                self.extra.stage_visualizer = true;
                self.extra.stage_visualizer_style = self.extra.stage_visualizer_style.next();
                self.save();
                ctx.toast(
                    Some(Icon::Sliders),
                    format!("{} · {}", tr("Visualizer"), tr(self.extra.stage_visualizer_style.label())),
                );
            }
            PaletteAction::StartFocus(f, b) => self.start_focus_timer(ctx, f, b),
            PaletteAction::StopFocus => self.stop_focus_timer(ctx),
            PaletteAction::SleepMinutes(m) => self.set_sleep_minutes(ctx, u64::from(m)),
            PaletteAction::SleepEndOfTrack => self.set_sleep_end_of_track(ctx),
            PaletteAction::CancelSleep => self.clear_sleep(Some(ctx)),
            PaletteAction::ApplyGalleryTheme(id) => {
                self.manual_theme();
                self.extra.theme = id.clone();
                css::set_base(self.theme_base());
                self.save();
                if let Some(t) = themes::gallery::find(&id) {
                    ctx.toast(Some(Icon::Check), format!("{} · {}", tr("Theme"), t.name));
                }
            }
            PaletteAction::ToggleSkin => {
                let next = match self.extra.skin.unwrap_or_default() {
                    Skin::Glass => Skin::Spotify,
                    Skin::Spotify => Skin::Glass,
                };
                self.leave_gallery(ctx, next);
            }
            PaletteAction::ToggleMinimalView => self.toggle_minimal_view(ctx),
            PaletteAction::ToggleObsExport => {
                self.extra.now_playing_export ^= true;
                self.save();
                ctx.toast(
                    Some(Icon::Folder),
                    if self.extra.now_playing_export {
                        tr("OBS Now Playing export enabled")
                    } else {
                        tr("OBS Now Playing export disabled")
                    },
                );
            }
            PaletteAction::OpenObsFolder => {
                let dir = now_playing_file::export_dir();
                let _ = std::fs::create_dir_all(&dir);
                css::open_folder(&dir.join("now_playing.json"));
            }
            PaletteAction::CopyTracklist => self.copy_current_tracklist(ctx),
            PaletteAction::ExportM3u => self.export_current_m3u(ctx),
        }
        ctx.request_repaint();
    }

    /// Renders the frosted Command Palette overlay when open.
    pub fn command_palette(&mut self, ctx: &mut Context) {
        if !self.v.palette.open {
            return;
        }
        let items = self.palette_items();
        let query = self.v.palette.query.clone();
        let mut ranked: Vec<(i32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let combined = format!("{} {}", item.category, item.title);
                fuzzy_score(&query, &combined).map(|s| (s, i))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if ranked.is_empty() {
            self.v.palette.selected = 0;
        } else {
            self.v.palette.selected = self.v.palette.selected.min(ranked.len() - 1);
        }

        if ctx.input.take_key(Key::Escape) {
            self.close_command_palette(ctx);
            return;
        }
        if !ranked.is_empty() {
            if ctx.input.take_key(Key::Down) {
                self.v.palette.selected = (self.v.palette.selected + 1) % ranked.len();
            } else if ctx.input.take_key(Key::Up) {
                self.v.palette.selected = (self.v.palette.selected + ranked.len() - 1) % ranked.len();
            } else if ctx.input.take_key(Key::Enter) {
                let idx = ranked[self.v.palette.selected].1;
                let action = items[idx].action.clone();
                self.execute_palette_action(ctx, action);
                return;
            }
        }

        let screen = ctx.screen;
        let pw = 540.0_f32.min((screen.width() - 32.).max(280.));
        let visible_rows = ranked.len().clamp(1, 9);
        let ph = (68. + visible_rows as f32 * 40. + 22.).min((screen.height() - 48.).max(180.));
        let popup_rect = rect(
            screen.center().x - pw * 0.5,
            (screen.top() + screen.height() * 0.14).clamp(16., (screen.bottom() - ph - 16.).max(16.)),
            pw,
            ph,
        );

        let mut chosen: Option<PaletteAction> = None;
        let mut close_now = false;
        if ctx.input.pressed && ctx.input.pointer.is_some_and(|p| !popup_rect.contains(p)) {
            close_now = true;
        }

        Panel::new("command-palette", popup_rect)
            .order(Order::Popup)
            .padding(14.)
            .corner(20.)
            .show(ctx, |ui| {
                let w = ui.available_width();
                let r = ui.add(
                    TextEdit::new(&mut self.v.palette.query)
                        .search()
                        .hint(tr("Type a command, theme, vibe, or page…"))
                        .width(w),
                );
                if self.v.palette.focus_input {
                    ui.ctx.set_focus(Some(r.id));
                    self.v.palette.focus_input = false;
                }
                self.v.editing |= r.focused;
                if r.changed() {
                    self.v.palette.selected = 0;
                }
                ui.space(8.);
                if ranked.is_empty() {
                    let a = row(ui, 40.);
                    center(ui, a, tr("No matching commands"), 13.5, Weight::Medium, MUTED);
                } else {
                    ScrollArea::new().id("palette-list").fade(4., 12.).show(ui, |ui| {
                        ui.spacing = 2.;
                        for (pos, &(_, item_idx)) in ranked.iter().enumerate() {
                            let item = &items[item_idx];
                            let a = row(ui, 38.);
                            let active = pos == self.v.palette.selected;
                            let (hr, h) = hit(ui, ("palette-row", item_idx), a, &item.title);
                            if hr.hovered {
                                self.v.palette.selected = pos;
                            }
                            let bg = if active {
                                accent_color().fade(0.20 + 0.08 * h)
                            } else {
                                tone(0.06 * h)
                            };
                            ui.painter().fill(a, 10., bg);
                            ui.painter().icon(
                                vec2(a.left() + 18., a.center().y),
                                16.,
                                item.icon,
                                if active { accent_color() } else { muted_color() },
                            );
                            let cat_w = ui.ctx.measure(item.category, 11., Weight::Semibold).x + 14.;
                            let sc_w = if item.shortcut.is_empty() {
                                0.
                            } else {
                                ui.ctx.measure(item.shortcut, 11., Weight::Medium).x + 12.
                            };
                            let title_w = (a.width() - 38. - cat_w - sc_w - 14.).max(40.);
                            text(ui, sub(a, 36., 0., title_w, a.height()), &item.title, 13.5, Weight::Semibold, text_color());
                            let cat_x = a.width() - sc_w - cat_w - 6.;
                            let badge = sub(a, cat_x, 9., cat_w, 20.);
                            ui.painter().fill(badge, Corner::Capsule, tone(0.08));
                            center(ui, badge, item.category, 11., Weight::Semibold, muted_color());
                            if !item.shortcut.is_empty() {
                                right(ui, sub(a, a.width() - sc_w - 4., 0., sc_w, a.height()), item.shortcut, 11., Weight::Medium, faint_color());
                            }
                            if hr.clicked() {
                                chosen = Some(item.action.clone());
                            }
                        }
                    });
                }
            });

        if let Some(action) = chosen {
            self.execute_palette_action(ctx, action);
        } else if close_now {
            self.close_command_palette(ctx);
        }
    }

    /// Auto-enters Full-Screen ambient mode after N minutes of inactivity while playing.
    pub fn tick_idle_screensaver(&mut self, ctx: &mut Context) {
        let mins = self.extra.idle_fullscreen_mins;
        let moved = ctx.input.pointer != self.v.palette.last_pointer;
        let active_input = moved
            || ctx.input.pressed
            || !ctx.input.keys.is_empty()
            || !ctx.input.text.is_empty()
            || ctx.input.scroll.y.abs() > 0.01;
        self.v.palette.last_pointer = ctx.input.pointer;
        if active_input || !self.audio.is_playing() || self.v.palette.open {
            self.v.palette.last_activity = Some(Instant::now());
            self.v.palette.idle_triggered = false;
            return;
        }
        if mins == 0 || self.v.expanded || cfg!(test) {
            return;
        }
        let since = *self.v.palette.last_activity.get_or_insert_with(Instant::now);
        let limit = Duration::from_secs(u64::from(mins) * 60);
        if since.elapsed() >= limit && !self.v.palette.idle_triggered {
            self.v.palette.idle_triggered = true;
            self.v.expanded = true;
            self.v.fullscreen = true;
            ctx.request_repaint();
        } else if let Some(rem) = limit.checked_sub(since.elapsed()) {
            ctx.request_repaint_after(rem.min(Duration::from_secs(15)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matcher_scores_prefixes_and_subsequences() {
        let exact = fuzzy_score("lofi", "Sound Vibe: Lo-Fi Rain").unwrap_or(0);
        let prefix = fuzzy_score("theme", "Theme · Cyberpunk").unwrap();
        let sub = fuzzy_score("tcyb", "Theme · Cyberpunk").unwrap();
        assert!(prefix > sub, "prefix={prefix} sub={sub}");
        assert!(exact > 0);
        assert!(fuzzy_score("zzz", "Theme · Cyberpunk").is_none());
        assert_eq!(fuzzy_score("", "Anything"), Some(0));
    }

    #[test]
    fn tracklist_text_and_m3u8_format_cleanly() {
        let tracks = vec![
            Track {
                uri: "spotify:track:abc123".into(),
                title: "Starlight".into(),
                artist_names: "Muse".into(),
                duration_ms: 240_000,
                ..Track::default()
            },
            Track {
                uri: "spotify:track:xyz789".into(),
                title: "Time".into(),
                artist_names: "Pink Floyd".into(),
                duration_ms: 413_000,
                ..Track::default()
            },
        ];
        let txt = format_tracklist_text("Favorites", &tracks);
        assert!(txt.contains("Favorites"));
        assert!(txt.contains("1. Muse — Starlight (4:00)"));
        assert!(txt.contains("2. Pink Floyd — Time (6:53)"));

        let m3u = format_tracklist_m3u("Favorites", &tracks);
        assert!(m3u.starts_with("#EXTM3U\n#PLAYLIST:Favorites\n"));
        assert!(m3u.contains("#EXTINF:240,Muse - Starlight\nhttps://open.spotify.com/track/abc123\n"));
        assert!(m3u.contains("#EXTINF:413,Pink Floyd - Time\nhttps://open.spotify.com/track/xyz789\n"));
    }
}
