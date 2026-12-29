//! DLNA / UPnP & Sonos integration for Mystify's Devices pane and playback loop.

use super::*;
use connect::{DeviceKind, DeviceView};
use mystify_core::cast::upnp::controller::TransportState;
use mystify_core::cast::upnp::session::UpnpSession;
use mystify_core::cast::upnp::soap::UpnpDevice;
use mystify_core::local_files;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc as async_mpsc;

pub enum UpnpCmd {
    Play(u64, Box<Track>),
    Pause,
    Resume,
    Seek(u64),
    SetVolume(u8),
    Stop,
}

#[derive(Clone, Debug)]
pub struct UpnpSnapshot {
    pub play_id: u64,
    pub state: TransportState,
    pub volume: u8,
}

fn device_kind(device: &UpnpDevice) -> DeviceKind {
    if device.is_samsung_d_tv() { DeviceKind::Tv } else { DeviceKind::Speaker }
}

struct Search(Arc<AtomicBool>);
impl Drop for Search {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct ActiveUpnp {
    device: UpnpDevice,
    tx: async_mpsc::UnboundedSender<UpnpCmd>,
    updates: mpsc::Receiver<UpnpSnapshot>,
    connecting: bool,
    playing: bool,
    track_started: bool,
    finished: bool,
    position_ms: u64,
    duration_ms: u64,
    volume: f32,
    last_track_uri: String,
    local_generation: u64,
    play_id: u64,
}

impl ActiveUpnp {
    pub fn new(
        device: UpnpDevice,
        volume: f32,
    ) -> (Self, async_mpsc::UnboundedReceiver<UpnpCmd>, mpsc::Sender<UpnpSnapshot>) {
        let (tx, rx) = async_mpsc::unbounded_channel();
        // The playback queue must keep moving when no frame drains the UI job queue.
        // Dropping this receiver also discards all polls from a previous session.
        let (send, updates) = mpsc::channel();
        let active = Self {
            device, tx, updates, connecting: true, playing: false, track_started: false,
            finished: false, position_ms: 0, duration_ms: 0, volume,
            last_track_uri: String::new(), local_generation: 0, play_id: 0,
        };
        (active, rx, send)
    }

    fn play(&mut self, track: &Track, generation: u64) {
        self.last_track_uri.clone_from(&track.uri);
        self.local_generation = generation;
        self.play_id = self.play_id.wrapping_add(1);
        self.position_ms = 0;
        self.duration_ms = track.duration_ms;
        self.playing = true;
        self.track_started = false;
        self.finished = false;
        let _ = self.tx.send(UpnpCmd::Play(self.play_id, Box::new(track.clone())));
    }

    /// Return true once per completed play, even when the same URI occurs twice.
    fn sync(&mut self, local: &PlayerState) -> bool {
        if let Some(track) = &local.now_playing {
            if track.uri != self.last_track_uri || local.playback_generation != self.local_generation {
                self.play(track, local.playback_generation);
            }
        }
        while let Ok(snap) = self.updates.try_recv() {
            if snap.play_id != self.play_id {
                continue;
            }
            self.connecting = false;
            self.volume = (snap.volume as f32 / 100.0).clamp(0.0, 1.0);
            if self.finished || snap.state.error_occurred {
                continue;
            }
            let was_playing = self.playing;
            match snap.state.state.as_str() {
                "PLAYING" => {
                    self.track_started = true;
                    self.playing = true;
                }
                "TRANSITIONING" => self.playing = true,
                "PAUSED_PLAYBACK" => self.playing = false,
                "STOPPED" | "NO_MEDIA_PRESENT" => {
                    self.playing = false;
                    if was_playing && self.track_started && self.play_id != 0 {
                        self.finished = true;
                        self.position_ms = self.duration_ms;
                        return true;
                    }
                }
                _ => continue,
            }
            if let Some(pos) = snap.state.position_secs {
                self.position_ms = (pos * 1000.0).round() as u64;
            }
            if snap.state.duration_secs > 0.0 {
                self.duration_ms = (snap.state.duration_secs * 1000.0).round() as u64;
            }
        }
        false
    }
}

#[derive(Default)]
pub struct UpnpCast {
    pub devices: Vec<UpnpDevice>,
    search: Option<Search>,
    pub active: Option<ActiveUpnp>,
    // A previous worker can finish stopping after a reconnect to the same device.
    session_id: u64,
}

impl UpnpCast {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_starting(&self, id: &str) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.connecting && a.device.id == id)
    }

    pub fn active_device_view(&self) -> Option<DeviceView> {
        let a = self.active.as_ref()?;
        Some(DeviceView {
            id: a.device.id.clone(),
            name: a.device.name.clone(),
            kind: device_kind(&a.device),
            model: a.device.model.clone(),
            volume_raw: (a.volume.clamp(0.0, 1.0) * 65535.0).round() as u32,
            is_active: true,
            can_play: true,
            can_be_controlled: true,
            can_transfer: true,
            ..Default::default()
        })
    }

    pub fn append_devices(&self, out: &mut Vec<DeviceView>) {
        let active_id = self.active.as_ref().map(|a| a.device.id.as_str());
        for d in &self.devices {
            if out.iter().any(|existing| existing.id == d.id) {
                continue;
            }
            let is_active = active_id == Some(d.id.as_str());
            let vol = if is_active {
                self.active.as_ref().map_or(1.0, |a| a.volume)
            } else {
                1.0
            };
            out.push(DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                kind: device_kind(d),
                model: d.model.clone(),
                volume_raw: (vol.clamp(0.0, 1.0) * 65535.0).round() as u32,
                is_active,
                can_play: true,
                can_be_controlled: true,
                can_transfer: true,
                ..Default::default()
            });
        }
    }
}

impl Desk {
    /// Starts UPnP/Sonos discovery while the Devices pane is open, and syncs
    /// local track changes to the active UPnP/Sonos speaker.
    pub fn sync_upnp(&mut self) {
        let open = self.v.pane == Pane::Connect && !cfg!(test);
        if !open {
            self.v.casting.upnp.search = None;
        } else if self.v.casting.upnp.search.is_none() {
            let stop = Arc::new(AtomicBool::new(false));
            let upnp = &mut self.v.casting.upnp;
            self.jobs.find_upnp_devices(stop.clone(), upnp.devices.clone());
            upnp.search = Some(Search(stop));
        }

        self.sync_upnp_playback();
    }

    /// Drive the same queue while the window is visible, covered, or minimized.
    pub fn sync_upnp_playback(&mut self) {
        let Some(active) = &mut self.v.casting.upnp.active else { return };
        if active.sync(&self.local) {
            self.player.send(PlayerCommand::CastFinished { generation: active.local_generation });
        }
    }

    /// Handles clicking a UPnP/Sonos device (or returning to local playback from one).
    /// Returns `true` if handled.
    pub fn upnp_play_on(&mut self, ctx: &mut Context, id: &str) -> bool {
        // Returning to local computer while UPnP/Sonos is active.
        if self.v.casting.upnp.active.is_some()
            && (id == self.v.connect.local_id || id == self.extra.connect_id)
        {
            if let Some(active) = self.v.casting.upnp.active.take() {
                let pos = active.position_ms;
                let was_playing = active.playing;
                let _ = active.tx.send(UpnpCmd::Stop);
                self.player.send(PlayerCommand::SetCastOutput(false));
                if self.local.now_playing.is_some() {
                    self.player.seek_ms(pos);
                }
                if was_playing {
                    self.player.send(PlayerCommand::SetPaused(false));
                }
            }
            ctx.request_repaint();
            return true;
        }

        let Some(device) = self
            .v
            .casting
            .upnp
            .devices
            .iter()
            .find(|d| d.id == id)
            .cloned()
        else {
            return false;
        };

        // Stop any existing UPnP session first.
        if let Some(prev) = self.v.casting.upnp.active.take() {
            let _ = prev.tx.send(UpnpCmd::Stop);
        }

        self.player.send(PlayerCommand::SetCastOutput(true));

        let (mut active, rx, updates) = ActiveUpnp::new(device.clone(), self.local.volume);
        if let Some(track) = self.local.now_playing.as_ref().or(self.audio.now_playing.as_ref()) {
            active.play(track, self.local.playback_generation);
        }

        let cast = &mut self.v.casting.upnp;
        cast.session_id = cast.session_id.wrapping_add(1);
        self.jobs.start_upnp_session(cast.session_id, device, rx, updates);
        cast.active = Some(active);
        ctx.request_repaint();
        true
    }

    pub fn upnp_stopped(&mut self, ctx: &mut Context, session_id: u64, error: Option<String>) {
        let cast = &mut self.v.casting.upnp;
        if session_id != cast.session_id || cast.active.is_none() {
            return;
        }
        cast.active = None;
        self.player.send(PlayerCommand::SetCastOutput(false));
        if let Some(message) = error {
            ctx.toast(Some(Icon::Warning), message);
        }
        ctx.request_repaint();
    }

    /// Overlays live UPnP/Sonos playback state onto the UI `PlayerState`.
    pub fn apply_upnp_display(&self, base: &Arc<PlayerState>) -> Arc<PlayerState> {
        let Some(active) = &self.v.casting.upnp.active else {
            return base.clone();
        };
        let mut s = (**base).clone();
        s.playing = active.playing;
        s.paused = !active.playing;
        s.position_ms = active.position_ms;
        if active.duration_ms > 0 {
            s.duration_ms = active.duration_ms;
        }
        s.volume = active.volume;
        Arc::new(s)
    }

    pub fn upnp_toggle(&mut self) -> bool {
        let Some(active) = &mut self.v.casting.upnp.active else {
            return false;
        };
        if active.playing {
            active.playing = false;
            let _ = active.tx.send(UpnpCmd::Pause);
        } else if active.finished {
            if let Some(track) = &self.local.now_playing {
                active.play(track, self.local.playback_generation);
            }
        } else {
            active.playing = true;
            let _ = active.tx.send(UpnpCmd::Resume);
        }
        true
    }

    pub fn upnp_pause(&mut self) -> bool {
        let Some(active) = &mut self.v.casting.upnp.active else {
            return false;
        };
        active.playing = false;
        let _ = active.tx.send(UpnpCmd::Pause);
        true
    }

    pub fn upnp_seek(&mut self, ms: u64) -> bool {
        let Some(active) = &mut self.v.casting.upnp.active else {
            return false;
        };
        active.position_ms = ms;
        let _ = active.tx.send(UpnpCmd::Seek(ms / 1000));
        true
    }

    pub fn upnp_set_volume(&mut self, volume: f32) -> bool {
        let Some(active) = &mut self.v.casting.upnp.active else {
            return false;
        };
        let v = volume.clamp(0.0, 1.0);
        active.volume = v;
        let _ = active.tx.send(UpnpCmd::SetVolume((v * 100.0).round() as u8));
        true
    }
}

/// Opening a new stream or preparing a full MP3 can take time. A replacement or Stop
/// drops that future. Keep only the latest controls for the pending track.
async fn prepare_for_play<T>(
    prepare: impl std::future::Future<Output = T>,
    rx: &mut async_mpsc::UnboundedReceiver<UpnpCmd>,
    queued: &mut VecDeque<UpnpCmd>,
) -> Option<T> {
    use UpnpCmd::*;
    tokio::pin!(prepare);
    loop {
        tokio::select! {
            biased;
            cmd = rx.recv() => {
                let cmd = cmd.unwrap_or(Stop);
                match cmd {
                    Stop | Play(..) => {
                        queued.retain(|old| matches!(cmd, Play(..)) && matches!(old, SetVolume(_)));
                        queued.push_front(cmd);
                        return None;
                    }
                    Pause | Resume => queued.retain(|old| !matches!(old, Pause | Resume)),
                    Seek(_) => queued.retain(|old| !matches!(old, Seek(_))),
                    SetVolume(_) => queued.retain(|old| !matches!(old, SetVolume(_))),
                }
                queued.push_back(cmd);
            }
            result = &mut prepare => return Some(result),
        }
    }
}

pub async fn run_upnp_worker(
    jobs: &Jobs,
    device: &UpnpDevice,
    mut rx: async_mpsc::UnboundedReceiver<UpnpCmd>,
    updates: mpsc::Sender<UpnpSnapshot>,
) -> Result<(), String> {
    let mut session = UpnpSession::connect(device).await?;
    let mut volume = 50;
    let mut play_id = 0;
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut next_volume = Instant::now();
    let mut queued = VecDeque::new();
    loop {
        tokio::select! {
            // Don't wait for the previous source's status when Play is already queued.
            biased;
            maybe_cmd = async {
                if queued.is_empty() { rx.recv().await } else { queued.pop_front() }
            } => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    UpnpCmd::Play(id, track) => {
                        let local_path = local_files::is_local_uri(&track.uri)
                            .then(|| local_files::path_for_uri(&track.uri)).flatten();
                        let prepare = session.prepare_track(&jobs.api, &jobs.cache, &track, local_path.as_deref());
                        let Some(result) = prepare_for_play(prepare, &mut rx, &mut queued).await else {
                            continue;
                        };
                        let meta = match result {
                            Ok(meta) => meta,
                            Err(e) => {
                                if play_id != 0 { let _ = session.stop().await; }
                                return Err(e);
                            }
                        };
                        session.play_prepared(&meta).await?;
                        play_id = id;
                    }
                    UpnpCmd::Pause => { let _ = session.pause().await; }
                    UpnpCmd::Resume => { let _ = session.resume().await; }
                    UpnpCmd::Seek(secs) => { let _ = session.seek(secs).await; }
                    UpnpCmd::SetVolume(pct) => {
                        volume = pct;
                        let _ = session.set_volume(pct).await;
                    }
                    UpnpCmd::Stop => {
                        let _ = session.stop().await;
                        break;
                    }
                }
            }
            _ = ticker.tick() => {
                if let Some(error) = session.media_error() {
                    let _ = session.stop().await;
                    return Err(error);
                }
                if Instant::now() >= next_volume {
                    if let Ok(v) = session.get_volume().await {
                        volume = v;
                    }
                    next_volume = Instant::now() + Duration::from_millis(900);
                }
                if let Ok(state) = session.poll_playback().await {
                    // An error reported before our first Play can belong to a different source.
                    if play_id != 0 && state.error_occurred {
                        let _ = session.stop().await;
                        return Err(tr("This device can't receive playback.").into());
                    }
                    // Poll more often near the end to catch a TV replay, never
                    // stopping the song just because it reached a rounded duration.
                    if device.is_samsung_d_tv() && state.state == "PLAYING" && state.duration_secs > 0.
                        && state.position_secs.is_some_and(|pos| pos + 2. >= state.duration_secs)
                    {
                        ticker.reset_after(Duration::from_millis(250));
                    }
                    if updates.send(UpnpSnapshot { play_id, state, volume }).is_err() {
                        let _ = session.stop().await;
                        break;
                    }
                    crate::tray::wake();
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn test_tv() -> UpnpDevice {
    UpnpDevice {
        id: "upnp:tv".into(), uuid: String::new(), name: "Living room TV".into(), model: "UA46D6600".into(),
        host: std::net::Ipv4Addr::LOCALHOST, sonos: false, group_members: 1,
        location: String::new(), services: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(play_id: u64, state: &str) -> UpnpSnapshot {
        UpnpSnapshot {
            play_id,
            state: TransportState { state: state.into(), ..Default::default() },
            volume: 40,
        }
    }

    #[test]
    fn cast_advances_once_per_play_even_when_the_window_is_asleep() {
        let (mut active, mut commands, updates) = ActiveUpnp::new(test_tv(), 0.4);
        let mut local = PlayerState {
            now_playing: Some(Track { uri: "spotify:track:A".into(), duration_ms: 180_000, ..Default::default() }),
            playback_generation: 42,
            ..Default::default()
        };
        assert!(!active.sync(&local));
        assert!(matches!(commands.try_recv(), Ok(UpnpCmd::Play(1, ..))));
        for state in ["STOPPED", "TRANSITIONING", "PLAYING", "PAUSED_PLAYBACK", "STOPPED"] {
            updates.send(report(1, state)).unwrap();
        }
        assert!(!active.sync(&local));
        for state in ["PLAYING", "TRANSITIONING", "NO_MEDIA_PRESENT", "STOPPED", "PLAYING", "STOPPED"] {
            updates.send(report(1, state)).unwrap();
        }
        assert!(active.sync(&local));
        assert!(!active.sync(&local));
        assert!(!active.playing);
        assert_eq!(active.position_ms, 180_000);
        // A duplicate queue entry or repeat-one starts the same URI again.
        local.playback_generation += 1;
        updates.send(report(1, "PLAYING")).unwrap();
        updates.send(report(1, "STOPPED")).unwrap();
        assert!(!active.sync(&local));
        assert!(matches!(commands.try_recv(), Ok(UpnpCmd::Play(2, ..))));
        updates.send(report(2, "PLAYING")).unwrap();
        updates.send(report(2, "STOPPED")).unwrap();
        assert!(active.sync(&local));
        assert!(!active.sync(&local));
    }

    #[tokio::test]
    async fn preparation_yields_to_a_replacement_or_stop() {
        use UpnpCmd::*;
        let (tx, mut rx) = async_mpsc::unbounded_channel();
        let mut queued = VecDeque::new();
        for cmd in [SetVolume(10), Pause, Seek(5), SetVolume(42), Play(1, Box::default())] {
            assert!(tx.send(cmd).is_ok());
        }
        assert!(prepare_for_play(async {}, &mut rx, &mut queued).await.is_none());
        assert!(matches!(queued.pop_front(), Some(Play(..))));
        assert!(matches!(queued.front(), Some(SetVolume(42))));
        assert_eq!(queued.len(), 1);
        assert!(tx.send(Stop).is_ok());
        assert!(prepare_for_play(async {}, &mut rx, &mut queued).await.is_none());
        assert!(matches!(queued.pop_front(), Some(Stop)));
        assert!(queued.is_empty());
    }
}
