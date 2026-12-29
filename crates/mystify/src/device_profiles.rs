//! A selected output and a Windows system default can refer to the same physical
//! device. Use its CPAL ID for the sound settings and keep the selection separate.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    // Identifies the settings in Extras when following the system default.
    last_default: Option<String>,
    saved: HashMap<String, Levels>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Levels {
    volume: f32,
    last_volume: Option<f32>,
    no_normalize: bool,
    level: VolumeLevel,
}

impl Extras {
    fn activate_output(&mut self, selected: Option<String>, default: Option<String>, volume: f32) -> Option<f32> {
        let old = self.output.clone().or_else(|| self.device_profiles.last_default.clone());
        let target = selected.clone().or_else(|| default.clone());
        self.device_profiles.last_default = default;
        self.output = selected;
        if old == target {
            return None;
        }
        let old = old.unwrap_or_default();
        let target = target.unwrap_or_default();
        self.switch_device_eq(&old, &target);
        let previous =
            Levels { volume, last_volume: self.last_volume, no_normalize: self.no_normalize, level: self.volume_level };
        self.device_profiles.saved.insert(old, previous);
        // Preserve the current sound on a device that has never been used before.
        let sound = self.device_profiles.saved.remove(&target)?;
        self.last_volume = sound.last_volume.filter(|v| v.is_finite() && *v > 0.).map(|v| v.min(1.5));
        self.no_normalize = sound.no_normalize;
        self.volume_level = sound.level;
        Some(if sound.volume.is_finite() { sound.volume.clamp(0., 1.5) } else { volume })
    }
}

#[derive(Default)]
pub struct Monitor {
    default: Option<String>,
    /// Endpoint Mystify's player is currently bound to while following system default.
    bound: Option<String>,
    /// Non-default endpoint to watch for unplug when Auto-switch is turned off.
    pinned_watch: Arc<std::sync::Mutex<Option<String>>>,
    // The player applies a volume command asynchronously. Until it acknowledges it,
    // a second quick switch must not store the previous device's snapshot.
    pending: Option<(f32, Instant)>,
    #[cfg(windows)]
    probe: Option<Probe>,
    #[cfg(windows)]
    initialized: bool,
}

impl Monitor {
    fn sync_pinned_watch(&self, explicit_output: bool) {
        let pinned = (!explicit_output
            && self.bound.is_some()
            && self.bound != self.default)
            .then(|| self.bound.clone())
            .flatten();
        if let Ok(mut g) = self.pinned_watch.lock() {
            *g = pinned;
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
enum DefaultSwitchPlan {
    Stay,
    Switch(Option<String>),
    Disconnected(Option<String>),
}

#[cfg_attr(not(windows), allow(dead_code))]
fn plan_default_change(
    bound: Option<&str>,
    previous_default: Option<&str>,
    next_default: Option<String>,
    initial: bool,
    previous_disconnected: bool,
    auto_switch: bool,
) -> DefaultSwitchPlan {
    if initial {
        return DefaultSwitchPlan::Switch(next_default);
    }
    if bound.is_some() && bound == next_default.as_deref() {
        return DefaultSwitchPlan::Stay;
    }
    if previous_disconnected {
        if bound.is_none() || bound == previous_default {
            DefaultSwitchPlan::Disconnected(next_default)
        } else {
            DefaultSwitchPlan::Stay
        }
    } else if auto_switch || bound.is_none() {
        DefaultSwitchPlan::Switch(next_default)
    } else {
        DefaultSwitchPlan::Stay
    }
}

#[cfg(windows)]
struct DefaultChange {
    previous: Option<String>,
    id: Option<String>,
    disconnected: bool,
}

#[cfg(windows)]
struct Probe {
    changes: mpsc::Receiver<DefaultChange>,
    // Dropping this sender interrupts the worker's timed wait on logout.
    _stop: mpsc::Sender<()>,
}

#[cfg(windows)]
impl Probe {
    fn start(pinned_watch: Arc<std::sync::Mutex<Option<String>>>) -> Self {
        use windows::core::PCWSTR;
        use windows::Win32::{
            Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE},
            System::Com::*,
        };
        unsafe fn endpoint_is_active(devices: &IMMDeviceEnumerator, raw_id: &str) -> bool {
            let wide: Vec<u16> = raw_id.encode_utf16().chain(std::iter::once(0)).collect();
            devices
                .GetDevice(PCWSTR::from_raw(wide.as_ptr()))
                .and_then(|dev| dev.GetState())
                .is_ok_and(|state| state == DEVICE_STATE_ACTIVE)
        }
        let (send, changes) = mpsc::channel();
        let (stop, exit) = mpsc::channel();
        let _ = std::thread::Builder::new().name("audio-endpoint".into()).spawn(move || {
            // SAFETY: This thread owns its COM apartment and enumerator. Each GetId
            // string is copied and released on the same thread before the next poll.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let enumerator: windows::core::Result<IMMDeviceEnumerator> =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER);
                if let Ok(devices) = enumerator {
                    let mut prev_raw: Option<Option<String>> = None;
                    let mut raw_by_cpal: HashMap<String, String> = HashMap::new();
                    loop {
                        let raw_id = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|device| {
                            let raw = device.GetId().ok()?;
                            let name = raw.to_string();
                            CoTaskMemFree(Some(raw.0.cast()));
                            name.ok()
                        });
                        // Match the ID returned by Player::outputs, including its host.
                        let current_id = raw_id.as_ref().map(|raw| {
                            let cpal_id = cpal::DeviceId::new(cpal::HostId::Wasapi, raw.clone()).to_string();
                            raw_by_cpal.insert(cpal_id.clone(), raw.clone());
                            cpal_id
                        });
                        if prev_raw.as_ref() != Some(&raw_id) {
                            let disconnected = match (&prev_raw, &raw_id) {
                                (None, _) => false,
                                (Some(_), None) => true,
                                (Some(None), Some(_)) => false,
                                (Some(Some(old_raw)), Some(_)) => !endpoint_is_active(&devices, old_raw),
                            };
                            let prev_id = prev_raw
                                .as_ref()
                                .and_then(|p| p.as_ref())
                                .map(|raw| cpal::DeviceId::new(cpal::HostId::Wasapi, raw.clone()).to_string());
                            prev_raw = Some(raw_id);
                            if send.send(DefaultChange { previous: prev_id, id: current_id, disconnected }).is_err() {
                                break;
                            }
                            tray::wake();
                        } else if let Some(pinned_cpal) = pinned_watch.lock().ok().and_then(|g| g.clone()) {
                            if Some(&pinned_cpal) != current_id.as_ref()
                                && raw_by_cpal
                                    .get(&pinned_cpal)
                                    .is_some_and(|pinned_raw| !endpoint_is_active(&devices, pinned_raw))
                            {
                                if let Ok(mut g) = pinned_watch.lock() {
                                    *g = None;
                                }
                                if send
                                    .send(DefaultChange {
                                        previous: Some(pinned_cpal),
                                        id: current_id,
                                        disconnected: true,
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                                tray::wake();
                            }
                        }
                        if !matches!(exit.recv_timeout(Duration::from_secs(1)), Err(mpsc::RecvTimeoutError::Timeout)) {
                            break;
                        }
                    }
                }
                CoUninitialize();
            }
        });
        Self { changes, _stop: stop }
    }
}

impl Desk {
    /// Keep the live Windows stream on the resolved endpoint until the player
    /// explicitly handles a change. The saved user selection is still Default.
    pub fn output_for_player(&self) -> Option<String> {
        self.extra
            .output
            .clone()
            .or_else(|| self.v.device_profiles.bound.clone())
            .or_else(|| self.v.device_profiles.default.clone())
    }

    pub fn is_pinned_away_from_default(&self) -> bool {
        self.extra.output.is_none()
            && self.v.device_profiles.default.is_some()
            && self.v.device_profiles.bound.is_some()
            && self.v.device_profiles.bound != self.v.device_profiles.default
    }

    pub fn switch_output_profile(&mut self, selected: Option<String>) {
        let explicit = selected.is_some();
        let monitor = &mut self.v.device_profiles;
        monitor.bound = if explicit {
            None
        } else {
            monitor.default.clone()
        };
        monitor.sync_pinned_watch(explicit);
        let volume = monitor.pending.map_or_else(
            || {
                if self.v.snapshot_ready {
                    self.local.volume
                } else {
                    self.prefs.volume
                }
            },
            |(v, _)| v,
        );
        let default = monitor.default.clone().or_else(|| self.extra.device_profiles.last_default.clone());
        if let Some(level) = self.extra.activate_output(selected, default, volume) {
            self.player.set_volume(level);
            monitor.pending = Some((level, Instant::now()));
        }
        self.player.set_level((!self.extra.no_normalize).then(|| self.extra.volume_level.lufs()));
    }

    pub fn sync_to_default_output(&mut self) {
        if self.extra.output.is_some() {
            self.v.device_profiles.sync_pinned_watch(true);
            return;
        }
        let default = self.v.device_profiles.default.clone();
        if default.is_some() && self.v.device_profiles.bound != default {
            self.v.device_profiles.bound = default.clone();
            self.player.send(PlayerCommand::SetOutput(default.clone()));
            if default != self.extra.device_profiles.last_default {
                self.switch_output_profile(None);
                self.v.eq = Default::default();
                self.player.equalizer().configure(self.extra.eq_config());
            }
        }
        self.v.device_profiles.sync_pinned_watch(false);
    }

    pub fn tick_output_profile(&mut self) {
        if let Some((level, since)) = self.v.device_profiles.pending {
            if self.v.snapshot_ready && (self.local.volume == level || since.elapsed() > Duration::from_secs(1)) {
                self.v.device_profiles.pending = None;
                self.save();
            }
        }
        #[cfg(windows)]
        if !cfg!(any(test, feature = "lab")) {
            let auto_switch = self.auto_switch_output();
            let monitor = &mut self.v.device_profiles;
            let watch = monitor.pinned_watch.clone();
            let probe = monitor.probe.get_or_insert_with(|| Probe::start(watch));
            let Ok(change) = probe.changes.try_recv() else {
                return;
            };
            let id = change.id;
            let initial = !std::mem::replace(&mut monitor.initialized, true);
            monitor.default = id.clone();
            if !initial && self.v.outputs.is_some() {
                self.jobs.outputs();
            }
            // Following a physical output explicitly is independent of system changes.
            if self.extra.output.is_some() {
                monitor.sync_pinned_watch(true);
                return;
            }
            match plan_default_change(
                monitor.bound.as_deref(),
                change.previous.as_deref(),
                id.clone(),
                initial,
                change.disconnected,
                auto_switch,
            ) {
                DefaultSwitchPlan::Stay => {
                    monitor.sync_pinned_watch(false);
                    return;
                }
                DefaultSwitchPlan::Switch(target) => {
                    monitor.bound = target.clone();
                    monitor.sync_pinned_watch(false);
                    self.player.send(PlayerCommand::SetOutput(target));
                }
                DefaultSwitchPlan::Disconnected(target) => {
                    monitor.bound = target.clone();
                    monitor.sync_pinned_watch(false);
                    self.player.send(PlayerCommand::DefaultOutputChanged(target));
                }
            }
            // On a temporary loss keep the old profile until an actual endpoint is known.
            if id.is_none() || id == self.extra.device_profiles.last_default {
                return;
            }
            self.switch_output_profile(None);
            self.v.eq = Default::default();
            self.player.equalizer().configure(self.extra.eq_config());
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str) -> Option<String> {
        Some(name.to_string())
    }

    #[test]
    fn automatic_switches_follow_defaults_and_keep_device_sound_across_launches() {
        let mut e = Extras::default();
        e.last_volume = Some(0.21);
        e.eq_enabled = true;
        e.eq_gains[2] = 4.;
        e.volume_level = VolumeLevel::Quiet;
        assert_eq!(e.activate_output(None, device("headphones"), 0.), None);
        assert_eq!(e.activate_output(None, device("speakers"), 0.), None);
        e.last_volume = Some(0.7);
        e.eq_enabled = false;
        e.eq_gains[2] = -3.;
        e.volume_level = VolumeLevel::Loud;
        e.no_normalize = true;
        let mut e: Extras = serde_json::from_slice(&serde_json::to_vec(&e).unwrap()).unwrap();
        assert_eq!(e.activate_output(None, device("headphones"), 0.83), Some(0.));
        assert_eq!(e.output, None);
        assert_eq!(e.toggle_mute(0.), 0.21);
        assert!(e.eq_enabled && !e.no_normalize);
        assert_eq!(e.eq_gains[2], 4.);
        assert_eq!(e.volume_level, VolumeLevel::Quiet);
        assert_eq!(e.activate_output(device("speakers"), device("headphones"), 0.21), Some(0.83));
        assert_eq!(e.output, device("speakers"));
        assert_eq!(e.toggle_mute(0.), 0.7);
        assert!(!e.eq_enabled && e.no_normalize);
        assert_eq!(e.volume_level, VolumeLevel::Loud);
        assert_eq!(e.eq_gains[2], -3.);
    }

    #[test]
    fn same_device_uses_one_profile_for_default_and_explicit_selection() {
        let mut e = Extras::default();
        e.activate_output(None, device("a"), 0.22);
        e.activate_output(device("a"), device("a"), 0.33);
        assert_eq!(e.output, device("a"));
        assert!(!e.device_profiles.saved.contains_key("a"));
        e.activate_output(None, device("b"), 0.44);
        assert_eq!(e.activate_output(device("a"), device("b"), 0.55), Some(0.44));
        assert_eq!(e.activate_output(None, device("b"), 0.66), Some(0.55));
        assert_eq!(e.output, None);
    }

    #[test]
    fn explicit_switches_remember_system_default_without_device_detection() {
        let mut e = Extras::default();
        e.activate_output(device("headset"), None, 0.29);
        assert_eq!(e.activate_output(None, None, 0.67), Some(0.29));
        assert_eq!(e.activate_output(device("headset"), None, 0.2), Some(0.67));
    }

    #[test]
    fn default_output_plan_handles_auto_switch_stay_and_disconnect() {
        // Initial bind always switches to the detected default.
        assert_eq!(
            plan_default_change(None, None, device("speakers"), true, false, true),
            DefaultSwitchPlan::Switch(device("speakers"))
        );
        assert_eq!(
            plan_default_change(None, None, device("speakers"), true, false, false),
            DefaultSwitchPlan::Switch(device("speakers"))
        );
        // Connecting a new device switches when auto-switch is enabled, stays when disabled.
        assert_eq!(
            plan_default_change(Some("speakers"), Some("speakers"), device("bluetooth"), false, false, true),
            DefaultSwitchPlan::Switch(device("bluetooth"))
        );
        assert_eq!(
            plan_default_change(Some("speakers"), Some("speakers"), device("bluetooth"), false, false, false),
            DefaultSwitchPlan::Stay
        );
        // Disconnecting an unused new device while still bound to speakers stays put without pausing.
        assert_eq!(
            plan_default_change(Some("speakers"), Some("bluetooth"), device("speakers"), false, true, false),
            DefaultSwitchPlan::Stay
        );
        assert_eq!(
            plan_default_change(Some("speakers"), Some("bluetooth"), device("monitor"), false, true, false),
            DefaultSwitchPlan::Stay
        );
        // Disconnecting the active bound device emits Disconnected.
        assert_eq!(
            plan_default_change(Some("bluetooth"), Some("bluetooth"), device("speakers"), false, true, true),
            DefaultSwitchPlan::Disconnected(device("speakers"))
        );
        // Losing all audio endpoints emits Disconnected(None).
        assert_eq!(
            plan_default_change(Some("speakers"), Some("speakers"), None, false, true, false),
            DefaultSwitchPlan::Disconnected(None)
        );
        // Recovering when bound is None switches even when auto-switch is disabled.
        assert_eq!(
            plan_default_change(None, None, device("speakers"), false, false, false),
            DefaultSwitchPlan::Switch(device("speakers"))
        );
    }
}
