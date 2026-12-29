use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Height of the download status above the open library.
pub const DOWNLOAD_HEADER: f32 = 44.;

pub struct ActiveDownload {
    pub uri: String,
    pub title: String,
    pub done: usize,
    pub total: usize,
    pub canceling: bool,
    pub cancel: Arc<AtomicBool>,
}

/// A playlist that is downloaded once those before it are done.
pub struct QueuedDownload {
    pub uri: String,
    pub title: String,
}

#[derive(Clone)]
pub struct ExportRequest {
    pub tracks: Vec<Track>,
    pub folder: PathBuf,
    pub source: String,
}

#[derive(Clone)]
pub struct ExportPick {
    pub tracks: Vec<Track>,
    pub source: String,
}

pub struct ActiveExport {
    pub id: u64,
    pub current: String,
    pub done: usize,
    pub total: usize,
    pub source: String,
    pub canceling: bool,
    pub cancel: Arc<AtomicBool>,
}

pub fn default_download_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(dir) = crate::setup::downloads_dir() {
        return dir;
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let path = PathBuf::from(profile);
        if path.is_dir() {
            return path.join("Downloads");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let path = PathBuf::from(home);
        if path.is_dir() {
            return path.join("Downloads");
        }
    }
    user_data::data_dir().join("Downloads")
}

pub fn can_download(track: &Track) -> bool {
    track.playable
        && !track.uri.is_empty()
        && track.uri.starts_with("spotify:")
        && !local_files::is_local_uri(&track.uri)
}

fn downloadable_tracks(tracks: Vec<Track>) -> Vec<Track> {
    let mut seen = HashSet::new();
    tracks
        .into_iter()
        .filter(can_download)
        .filter(|t| seen.insert(t.uri.clone()))
        .collect()
}

impl Desk {
    pub fn set_net_paused(&mut self, paused: bool) {
        if let Some(ctl) = &self.v.net_ctl {
            ctl.send_if_modified(|s| {
                if s.paused == paused {
                    false
                } else {
                    s.paused = paused;
                    true
                }
            });
        }
    }

    pub fn probe_connectivity(&self) {
        if let Some(ctl) = &self.v.net_ctl {
            ctl.send_modify(|s| {
                s.paused = false;
                s.probe_seq = s.probe_seq.wrapping_add(1);
            });
        } else {
            self.jobs.check_connectivity();
        }
    }

    pub fn download_dir(&self) -> PathBuf {
        self.extra
            .download_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_download_dir)
    }

    pub fn pick_download_folder(&mut self, ctx: &mut Context, pending: Option<ExportPick>) {
        self.v.pending_download_pick = pending;
        self.jobs.pick_download_folder();
        ctx.request_repaint();
    }

    pub fn picked_download_folder(&mut self, ctx: &mut Context, path: Option<String>) {
        let pending = self.v.pending_download_pick.take();
        let Some(path) = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) else {
            return;
        };
        self.extra.download_dir = Some(path.clone());
        self.save();
        if let Some(pick) = pending {
            self.start_export(ctx, pick.tracks, pick.source, Some(PathBuf::from(path)));
        } else {
            ctx.request_repaint();
        }
    }

    pub fn start_export(
        &mut self,
        ctx: &mut Context,
        tracks: Vec<Track>,
        source: String,
        folder: Option<PathBuf>,
    ) {
        if self.v.offline {
            ctx.toast(Some(Icon::WarningCircle), tr("Downloads require an internet connection."));
            return;
        }
        let tracks = downloadable_tracks(tracks);
        if tracks.is_empty() {
            ctx.toast(Some(Icon::Info), tr("No playable tracks to download."));
            return;
        }
        let folder = folder.unwrap_or_else(|| self.download_dir());
        let request = ExportRequest {
            tracks,
            folder,
            source,
        };
        if self.v.export.is_some() {
            self.v.export_queue.push(request);
            ctx.toast(Some(Icon::Download), tr("Added to download queue"));
            ctx.request_repaint();
            return;
        }
        self.begin_export(ctx, request);
    }

    fn begin_export(&mut self, ctx: &mut Context, request: ExportRequest) {
        let id = self.v.export_seq.wrapping_add(1);
        self.v.export_seq = id;
        let cancel = Arc::new(AtomicBool::new(false));
        let first = request
            .tracks
            .first()
            .map_or_else(String::new, |t| t.title.clone());
        let title = if request.tracks.len() == 1 {
            first.clone()
        } else {
            tf("{count} tracks", &[("count", &request.tracks.len().to_string())])
        };
        let total = request.tracks.len();
        self.v.export = Some(ActiveExport {
            id,
            current: first,
            done: 0,
            total,
            source: request.source,
            canceling: false,
            cancel: cancel.clone(),
        });
        self.jobs.export_tracks(
            id,
            request.tracks,
            request.folder.to_string_lossy().into_owned(),
            cancel,
            self.extra.download_quality,
        );
        let msg = if title.is_empty() {
            tr("Downloading…").to_string()
        } else {
            tf("Downloading {name}", &[("name", &title)])
        };
        ctx.toast(Some(Icon::Download), &msg);
        ctx.request_repaint();
    }

    pub fn cancel_export(&mut self, ctx: &mut Context) {
        self.v.export_queue.clear();
        if let Some(job) = self.v.export.as_mut().filter(|j| !j.canceling) {
            job.canceling = true;
            job.cancel.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }

    pub fn export_progress(
        &mut self,
        ctx: &mut Context,
        id: u64,
        title: &str,
        done: usize,
        total: usize,
    ) {
        if let Some(job) = self.v.export.as_mut().filter(|j| j.id == id) {
            if !title.is_empty() {
                job.current = title.to_string();
            }
            job.done = done;
            job.total = total;
            ctx.request_repaint();
        }
    }

    pub fn export_done(&mut self, ctx: &mut Context, id: u64, outcome: worker::ExportOutcome) {
        if self.v.export.as_ref().is_some_and(|j| j.id == id) {
            self.v.export = None;
        }
        match outcome {
            worker::ExportOutcome::Done(summary) => {
                let msg = if summary.failed > 0 {
                    tf(
                        "Downloaded {saved} of {total} tracks",
                        &[
                            ("saved", &summary.saved.to_string()),
                            ("total", &(summary.saved + summary.failed).to_string()),
                        ],
                    )
                } else if summary.saved == 1 && !summary.last.is_empty() {
                    tf("Downloaded {name}", &[("name", &summary.last)])
                } else {
                    tf(
                        "Downloaded {count} tracks",
                        &[("count", &summary.saved.to_string())],
                    )
                };
                let icon = if summary.failed > 0 {
                    Icon::Warning
                } else {
                    Icon::Check
                };
                ctx.toast(Some(icon), &msg);
            }
            worker::ExportOutcome::Cancelled => {
                ctx.toast(Some(Icon::Info), tr("Download canceled"));
            }
            worker::ExportOutcome::Failed(message) => {
                ctx.toast(Some(Icon::Warning), &message);
            }
        }
        if let Some(next) = self.v.export_queue.first().cloned() {
            self.v.export_queue.remove(0);
            self.begin_export(ctx, next);
        }
        ctx.request_repaint();
    }

    /// Tracks of a loaded playlist, Liked Songs or album, for batch export.
    pub fn export_tracks_for(&self, uri: &str) -> Option<Vec<Track>> {
        let key = canonical_uri(uri);
        self.pages
            .values()
            .find_map(|p| match &**p {
                Page::List(l) if canonical_uri(&l.uri) == key => Some(l.tracks.clone()),
                Page::Album(a) if canonical_uri(&a.uri) == key => Some(a.tracks.clone()),
                _ => None,
            })
            .filter(|tracks| !tracks.is_empty())
    }

    pub fn is_downloaded(&self, uri: &str) -> bool {
        self.downloads.get(uri).is_some()
    }

    pub fn start_download(&mut self, ctx: &mut Context, uri: &str) {
        if self.v.offline {
            ctx.toast(Some(Icon::WarningCircle), tr("Downloads require an internet connection."));
            return;
        }
        let uri = canonical_uri(uri);
        if !uri.starts_with("spotify:playlist:") && uri != LIKED {
            return;
        }
        if self.is_downloaded(&uri) || self.is_downloading(&uri) {
            return;
        }
        let title = self
            .library()
            .iter()
            .find(|i| canonical_uri(&i.uri) == uri)
            .map(|i| item_title(&i.uri, &i.name).to_owned())
            .unwrap_or_default();
        if self.download.is_some() {
            self.v.download_queue.push(QueuedDownload { uri, title });
            ctx.toast(Some(Icon::Download), tr("Added to download queue"));
            ctx.request_repaint();
            return;
        }
        let title = self.begin_download(ctx, QueuedDownload { uri, title });
        let msg = if title.is_empty() {
            tr("Downloading…").to_string()
        } else {
            tf("Downloading {name}", &[("name", &title)])
        };
        ctx.toast(Some(Icon::Download), &msg);
    }

    /// Whether this playlist is being downloaded or waits for it.
    pub fn is_downloading(&self, uri: &str) -> bool {
        let uri = canonical_uri(uri);
        self.download.as_ref().is_some_and(|d| d.uri == uri) || self.v.download_queue.iter().any(|q| q.uri == uri)
    }

    /// Returns the title, which the open page knows best.
    fn begin_download(&mut self, ctx: &mut Context, next: QueuedDownload) -> String {
        let QueuedDownload { uri, title } = next;
        let snapshot = match self.pages.get(&Route::item(&uri)).map(AsRef::as_ref) {
            Some(Page::List(l)) => Some(OfflinePlaylist::from(l)),
            _ => None,
        };
        let title = snapshot.as_ref().map_or(title, |p| p.title.clone());
        let total = snapshot.as_ref().map_or(0, |p| p.download_uris().len());
        let cancel = Arc::new(AtomicBool::new(false));
        self.download = Some(ActiveDownload {
            uri: uri.clone(),
            title: title.clone(),
            done: 0,
            total,
            canceling: false,
            cancel: cancel.clone(),
        });
        self.jobs
            .download_playlist(uri, snapshot, cancel, self.extra.download_quality);
        ctx.request_repaint();
        title
    }

    pub fn cancel_download(&mut self, ctx: &mut Context, uri: &str) {
        let uri = canonical_uri(uri);
        let waiting = self.v.download_queue.len();
        self.v.download_queue.retain(|q| q.uri != uri);
        if self.v.download_queue.len() < waiting {
            ctx.toast(Some(Icon::Info), tr("Download canceled"));
            ctx.request_repaint();
            return;
        }
        let Some(job) = self.download.as_mut().filter(|d| d.uri == uri) else {
            return;
        };
        if !job.canceling {
            job.canceling = true;
            job.cancel.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }

    pub fn remove_download(&mut self, ctx: &mut Context, uri: &str) {
        if self.download.is_some() {
            ctx.toast(Some(Icon::Info), tr("A download is already in progress."));
            return;
        }
        let cache = AudioCache::default_dir();
        let uri = canonical_uri(uri);
        if self
            .downloads
            .remove_playlist_and_unpin(&uri, &cache)
            .is_some()
        {
            let _ = self.downloads.save_default();
            if self.v.offline {
                self.pages.insert(
                    Route::library(),
                    Arc::new(Page::Library(self.downloads.library())),
                );
                self.v.found = Default::default();
            }
            ctx.toast(Some(Icon::Trash), tr("Download removed"));
            ctx.request_repaint();
        }
    }

    pub fn download_progress(
        &mut self,
        ctx: &mut Context,
        uri: &str,
        title: &str,
        done: usize,
        total: usize,
    ) {
        if let Some(job) = self.download.as_mut().filter(|d| d.uri == uri) {
            if !title.is_empty() {
                job.title = title.to_string();
            }
            job.done = done;
            job.total = total;
            ctx.request_repaint();
        }
    }

    pub fn download_done(&mut self, ctx: &mut Context, uri: &str, outcome: DownloadOutcome) {
        if self.download.as_ref().is_some_and(|d| d.uri == uri) {
            self.download = None;
        }
        match outcome {
            DownloadOutcome::Done(playlist) => {
                let name = if playlist.title.is_empty() {
                    playlist.uri.clone()
                } else {
                    playlist.title.clone()
                };
                let mut next = self.downloads.clone();
                next.insert(*playlist);
                match next.save_default() {
                    Ok(()) => {
                        self.downloads = next;
                        let msg = tf("Downloaded {name}", &[("name", &name)]);
                        ctx.toast(Some(Icon::Check), &msg);
                    }
                    Err(_) => {
                        let cache = AudioCache::default_dir();
                        OfflineManifest::cleanup_unsaved(&OfflineManifest::default_path(), &cache);
                        ctx.toast(Some(Icon::Warning), tr("Couldn't save the download."));
                    }
                }
            }
            DownloadOutcome::Cancelled => {
                ctx.toast(Some(Icon::Info), tr("Download canceled"));
            }
            DownloadOutcome::Failed(message) => {
                ctx.toast(Some(Icon::Warning), &message);
            }
        }
        // Without a message of its own, so that the result of this one can be read.
        if self.download.is_none() && !self.v.download_queue.is_empty() {
            let next = self.v.download_queue.remove(0);
            self.begin_download(ctx, next);
        }
        ctx.request_repaint();
    }

    /// The offline download and those that wait for it, each with a way to stop it.
    pub fn download_list(&mut self, ui: &mut Ui) {
        let Some(job) = self.download.as_ref() else { return };
        let status = if job.canceling {
            tr("Canceling…").to_string()
        } else if job.total > 0 {
            tf("Downloading {done} of {total}", &[("done", &job.done.to_string()), ("total", &job.total.to_string())])
        } else {
            tr("Downloading…").to_string()
        };
        let waiting = self.v.download_queue.iter().map(|q| (q.uri.clone(), q.title.clone(), tr("Waiting").to_string()));
        let list: Vec<_> = std::iter::once((job.uri.clone(), job.title.clone(), status)).chain(waiting).collect();
        for (uri, title, status) in list {
            let a = row(ui, 40.);
            let button = button_width(ui, tr("Cancel"), 14., 32., 84.);
            let w = (a.width() - button - 20.).max(40.);
            text(ui, sub(a, 12., 1., w, 20.), &title, 13.5, Weight::Medium, WHITE);
            text(ui, sub(a, 12., 20., w, 18.), &status, 12., Weight::Regular, MUTED);
            if outline(ui, ("cancel-download", &uri), sub(a, a.width() - button, 5., button, 30.), tr("Cancel")) {
                self.cancel_download(ui.ctx, &uri);
            }
        }
        ui.ctx.request_repaint_after(Duration::from_millis(100));
    }

    /// Status at the top of the open library while a download runs. Returns how far
    /// the rest of the panel moves down for it.
    pub fn spotify_download_header(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let active = self.download.is_some() || self.v.export.is_some();
        let show = ui
            .ctx
            .animate_bool(Id::new("library-download"), active, Tuning::SMOOTH)
            .clamp(0., 1.);
        if show < 0.001 {
            return 0.;
        }
        let shift = DOWNLOAD_HEADER * show;
        let Some((done, total, canceling)) = self
            .v
            .export
            .as_ref()
            .map(|e| (e.done, e.total, e.canceling))
            .or_else(|| self.download.as_ref().map(|d| (d.done, d.total, d.canceling)))
        else {
            return shift;
        };
        let target = if total > 0 {
            (done as f32 / total as f32).clamp(0., 1.)
        } else {
            0.
        };
        let bar = ui.ctx.animate(Id::new("library-download-bar"), target, Tuning::SMOOTH).clamp(0., 1.);
        ui.ctx.request_repaint_after(Duration::from_millis(33));
        let title = tr("Downloading");
        let count = if total > 0 {
            tf("{done} of {total}", &[("done", &done.to_string()), ("total", &total.to_string())])
        } else {
            String::new()
        };
        let waiting = self.v.download_queue.len();
        let longer = format!("{count} · {}", tf("{count} waiting", &[("count", &waiting.to_string())]));
        let room = a.width() - 44. - ui.ctx.measure(title, 14., Weight::Bold).x;
        let count = if waiting > 0 && ui.ctx.measure(&longer, 13., Weight::Semibold).x <= room { longer } else { count };
        let clip = rect(a.left(), a.top(), a.width(), shift);
        let opacity = ui.opacity;
        ui.in_rect("download-status", clip, |ui| {
            ui.clip = ui.clip.intersect(clip);
            ui.opacity = opacity * show;
            let inner = rect(a.left() + 16., a.top() + 12., a.width() - 32., 26.);
            text(ui, inner, title, 14., Weight::Bold, WHITE);
            if !count.is_empty() {
                right(ui, inner, &count, 13., Weight::Semibold, WHITE);
            }
            let track = rect(inner.left(), a.top() + 38., inner.width(), 4.);
            ui.painter().fill(track, Corner::Capsule, tone(0.11));
            let w = track.width() * bar;
            if w > 0.5 {
                let fill = rect(track.left(), track.top(), w.max(4.), track.height());
                ui.painter().fill(fill, Corner::Capsule, SPOTIFY_GREEN.fade(if canceling { 0.45 } else { 1. }));
            }
        });
        shift
    }

    /// Compact ring above the covers of the folded rail while a download runs.
    /// Returns how far the covers move down for it.
    pub fn spotify_rail_download(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let show = ui
            .ctx
            .animate_bool(
                Id::new("library-download"),
                self.download.is_some() || self.v.export.is_some(),
                Tuning::SMOOTH,
            )
            .clamp(0., 1.);
        if show < 0.001 {
            return 0.;
        }
        let shift = 34. * show;
        let Some((uri, done, total, canceling)) = self
            .v
            .export
            .as_ref()
            .map(|e| (String::new(), e.done, e.total, e.canceling))
            .or_else(|| {
                self.download
                    .as_ref()
                    .map(|d| (d.uri.clone(), d.done, d.total, d.canceling))
            })
        else {
            return shift;
        };
        let (label, tip) = download_labels(done, total, canceling);
        let b = sub(a, a.width() * 0.5 - 16., 56., 32., 32.);
        let id = ui.make_id("rail-download");
        let r = ui.interact(id, b, Sense::Click);
        if r.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer
        }
        ui.ctx.focusable(id);
        if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Button, b) {
            n.label(&label);
        }
        let h = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
        let d = press(ui, &r);
        ui.focus_ring(id, b, 12.);
        if r.hovered {
            tooltip(ui.ctx, r.id, r.rect, &tip);
        }
        let progress = if total > 0 {
            ui.ctx
                .animate(id.with("progress"), (done as f32 / total as f32).clamp(0., 1.), Tuning::SMOOTH)
                .clamp(0., 1.)
        } else {
            0.
        };
        ui.ctx.request_repaint_after(Duration::from_millis(33));
        let spin = ui.ctx.time as f32 * 2.4;
        let ink = text_color();
        let opacity = ui.opacity;
        ui.opacity = opacity * show;
        let mid = b.center();
        let scale = 1. + 0.04 * h - 0.08 * d;
        let mut p = ui.painter();
        download_ring(&mut p, mid, 13. * scale, 2.6, progress, total, spin, canceling);
        p.fill(
            Rect::from_center_size(mid, Vec2::splat(5.6 * scale)),
            1.3,
            ink.fade(if canceling { 0.65 } else { 1. }),
        );
        drop(p);
        ui.opacity = opacity;
        if r.clicked() {
            if uri.is_empty() {
                self.cancel_export(ui.ctx);
            } else {
                self.cancel_download(ui.ctx, &uri);
            }
        }
        shift
    }

    /// Status pill shown in the library sidebar while Spotify is unreachable.
    /// Returns the vertical height consumed so the content below shifts smoothly.
    pub fn offline_banner(&mut self, ui: &mut Ui, a: Rect, top_y: f32) -> f32 {
        let show = ui
            .ctx
            .animate_bool(Id::new("offline-banner"), self.v.offline, Tuning::SMOOTH)
            .clamp(0., 1.);
        if show < 0.001 {
            return 0.;
        }
        let shift = 42. * show;
        let clip = rect(a.left(), a.top() + top_y, a.width(), shift);
        let card = rect(
            a.left() + 14.,
            a.top() + top_y + 4.,
            (a.width() - 28.).max(80.),
            32.,
        );
        let amber = Color::hex(0xf59e0b);
        let opacity = ui.opacity;
        ui.in_rect("offline-banner", clip, |ui| {
            ui.clip = ui.clip.intersect(clip);
            ui.opacity = opacity * show;
            let (r, h) = hit(ui, "offline-retry", card, tr("Retry"));
            if r.hovered {
                tooltip(ui.ctx, r.id, card, tr("Offline mode — showing downloads"));
            }
            let mut p = ui.painter();
            p.fill(card, 10., amber.fade(0.14 + 0.08 * h));
            p.stroke(card, 10., 1., amber.fade(0.34 + 0.20 * h));
            p.icon(vec2(card.left() + 16., card.center().y), 15., Icon::WarningCircle, amber);
            p.icon(
                vec2(card.right() - 16., card.center().y),
                13.,
                Icon::Repeat,
                muted_color().lerp(text_color(), h),
            );
            drop(p);
            let title = tr("Offline");
            let title_w = ui.ctx.measure(title, 12.5, Weight::Bold).x;
            let text_left = card.left() + 30.;
            let text_w = (card.width() - 58.).max(20.);
            text(
                ui,
                rect(text_left, card.top(), title_w.min(text_w), card.height()),
                title,
                12.5,
                Weight::Bold,
                WHITE,
            );
            let sub_text = format!("· {}", tr("Downloads only"));
            let sub_x = text_left + title_w + 6.;
            let sub_w = card.right() - 30. - sub_x;
            if sub_w > 36. {
                text(
                    ui,
                    rect(sub_x, card.top(), sub_w, card.height()),
                    &sub_text,
                    12.,
                    Weight::Regular,
                    MUTED,
                );
            }
            if r.clicked() {
                self.probe_connectivity();
            }
        });
        shift
    }

    /// Compact offline indicator badge for the folded library rail.
    /// Returns the vertical height consumed.
    pub fn offline_rail_badge(&mut self, ui: &mut Ui, a: Rect, top_y: f32) -> f32 {
        let show = ui
            .ctx
            .animate_bool(Id::new("offline-banner"), self.v.offline, Tuning::SMOOTH)
            .clamp(0., 1.);
        if show < 0.001 {
            return 0.;
        }
        let shift = 38. * show;
        let b = sub(a, a.width() * 0.5 - 16., top_y + 2., 32., 32.);
        let amber = Color::hex(0xf59e0b);
        let opacity = ui.opacity;
        ui.opacity = opacity * show;
        let (r, h) = hit(ui, "offline-rail-retry", b, tr("Offline"));
        let mut p = ui.painter();
        p.fill(b, 10., amber.fade(0.16 + 0.08 * h));
        p.stroke(b, 10., 1., amber.fade(0.36 + 0.20 * h));
        p.icon(b.center(), 16., Icon::WarningCircle, amber);
        drop(p);
        if r.hovered {
            beside(ui, r.id, b, tr("Offline mode — showing downloads"));
        }
        ui.opacity = opacity;
        if r.clicked() {
            self.probe_connectivity();
        }
        shift
    }
}
