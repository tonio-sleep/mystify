//! Gain staging and the filter bank shared by buffered and streaming output.
use crate::spectrum::Tap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const EQ_BANDS: usize = 6;
pub const EQ_FREQUENCIES: [f32; EQ_BANDS] = [60., 150., 400., 1000., 2400., 15000.];
pub const EQ_MAX_DB: f32 = 6.;
pub const PITCH_MAX_SEMITONES: f32 = 12.;
pub const PRO_FREQ: [f32; 12] = [
    30., 60., 95., 150., 250., 400., 630., 1000., 2400., 4800., 8000., 15000.,
];
pub const BASIC: [usize; 6] = [1, 3, 5, 7, 8, 11];
const Q: f64 = 1.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EqEffect {
    #[default]
    None,
    Underwater,
    UnderwaterWave,
    LoFi,
    Telephone,
    Echo,
    Chorus,
    Reverb,
    NightMode,
    VinylWarmth,
    ConcertHall,
    EightD,
    Karaoke,
}

impl EqEffect {
    /// Stable order used by the UI and persisted settings.
    pub const ALL: [EqEffect; 13] = [
        EqEffect::None,
        EqEffect::Underwater,
        EqEffect::UnderwaterWave,
        EqEffect::LoFi,
        EqEffect::Telephone,
        EqEffect::Echo,
        EqEffect::Chorus,
        EqEffect::Reverb,
        EqEffect::NightMode,
        EqEffect::VinylWarmth,
        EqEffect::ConcertHall,
        EqEffect::EightD,
        EqEffect::Karaoke,
    ];
    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(EqEffect::None)
    }
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|e| *e == self).unwrap_or(0)
    }
    pub fn label(self) -> &'static str {
        match self {
            EqEffect::None => "None",
            EqEffect::Underwater => "Underwater",
            EqEffect::UnderwaterWave => "Underwater Wave",
            EqEffect::LoFi => "Lo-Fi",
            EqEffect::Telephone => "Telephone",
            EqEffect::Echo => "Echo",
            EqEffect::Chorus => "Chorus",
            EqEffect::Reverb => "Reverb",
            EqEffect::NightMode => "Night Mode",
            EqEffect::VinylWarmth => "Vinyl Warmth",
            EqEffect::ConcertHall => "Concert Hall",
            EqEffect::EightD => "8D Audio",
            EqEffect::Karaoke => "Vocal Cut",
        }
    }
}

/// Procedural ambient soundscape layer levels (`0.0..=1.0`), synthesized in real time on the audio thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AmbientLevels {
    pub rain: f32,
    pub brown: f32,
    pub pink: f32,
    pub vinyl: f32,
}

impl AmbientLevels {
    pub fn sanitized(self) -> Self {
        Self {
            rain: finite(self.rain).clamp(0., 1.),
            brown: finite(self.brown).clamp(0., 1.),
            pink: finite(self.pink).clamp(0., 1.),
            vinyl: finite(self.vinyl).clamp(0., 1.),
        }
    }
    pub fn any_active(self) -> bool {
        self.rain > 0.005 || self.brown > 0.005 || self.pink > 0.005 || self.vinyl > 0.005
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqConfig {
    pub enabled: bool,
    pub gains: [f32; 12],
    /// None enables automatic headroom. Some(0) leaves the level unchanged.
    pub preamp: Option<f32>,
    pub effect: EqEffect,
    /// Real-time pitch shift in semitones (-12.0..=+12.0). Runs independently of EQ bands; 0.0 is bit-transparent bypass.
    pub pitch_semitones: f32,
    /// When true, pitch shift resets back to 0 on the next track transition.
    pub pitch_current_only: bool,
    /// Stereo left/right balance (`-1.0` full Left, `0.0` Center, `+1.0` full Right).
    pub balance: f32,
    /// Stereo width (`0.0` Mono, `1.0` Natural stereo, `2.0` Extra wide).
    pub stereo_width: f32,
    /// BS2B-style acoustic headphone crossfeed (`0.0` off .. `1.0` full natural speaker-like bleed).
    pub crossfeed: f32,
    /// Procedural ambient soundscape layers mixed smoothly under playback.
    pub ambient: AmbientLevels,
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.; 12],
            preamp: None,
            effect: EqEffect::None,
            pitch_semitones: 0.,
            pitch_current_only: false,
            balance: 0.,
            stereo_width: 1.,
            crossfeed: 0.,
            ambient: AmbientLevels::default(),
        }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.
    }
}

impl EqConfig {
    pub fn basic(enabled: bool, gains: [f32; 6]) -> Self {
        let mut cfg = Self {
            enabled,
            preamp: Some(0.),
            ..Default::default()
        };
        for (i, g) in BASIC.into_iter().zip(gains) {
            cfg.gains[i] = g;
        }
        cfg
    }
    fn sanitized(mut self) -> Self {
        self.gains = self.gains.map(|v| finite(v).clamp(-EQ_MAX_DB, EQ_MAX_DB));
        self.preamp = self.preamp.map(|v| finite(v).clamp(-18., 6.));
        self.pitch_semitones = finite(self.pitch_semitones).clamp(-PITCH_MAX_SEMITONES, PITCH_MAX_SEMITONES);
        self.balance = finite(self.balance).clamp(-1., 1.);
        self.stereo_width = if self.stereo_width.is_finite() {
            self.stereo_width.clamp(0., 2.)
        } else {
            1.
        };
        self.crossfeed = finite(self.crossfeed).clamp(0., 1.);
        self.ambient = self.ambient.sanitized();
        self
    }
    // Squared magnitude of the same cascade used for playback. Compute off
    // the audio thread, including overlap and frequency warping near Nyquist.
    pub fn preamp_db(&self, fs: f32) -> f32 {
        let cfg = self.sanitized();
        if let Some(db) = cfg.preamp {
            return db;
        }
        if !cfg.gains.iter().any(|g| *g > 0.) {
            return 0.;
        }
        let response = self.response(fs);
        let fs = fs.max(1000.) as f64;
        let mut peak = 1f64;
        let step = (fs * 0.49 / 15.).powf(1. / 512.);
        let mut freq = 15.;
        for _ in 0..=512 {
            let mag = response(freq);
            peak = peak.max(mag);
            freq *= step;
        }
        -(100. * peak.log10()).ceil() as f32 / 10.
    }
    fn response(&self, fs: f32) -> impl Fn(f64) -> f64 {
        let cfg = self.sanitized();
        let fs = fs.max(1000.) as f64;
        let bands: [_; 12] = std::array::from_fn(|i| {
            let w = std::f64::consts::TAU * (PRO_FREQ[i] as f64 / fs).min(0.45);
            (
                w.cos(),
                (w.sin() / (2. * Q)).powi(2),
                10f64.powf(cfg.gains[i] as f64 / 20.),
            )
        });
        move |freq| {
            let (s, c) = (std::f64::consts::TAU * freq / fs).sin_cos();
            let mut mag = 1.;
            for &(cw, alpha, a2) in &bands {
                if a2 == 1. {
                    continue;
                }
                let u = (c - cw).powi(2);
                let v = s * s * alpha;
                mag *= (u + v * a2) / (u + v / a2);
            }
            mag
        }
    }

    /// Steady-state small-signal response after gain compensation, before volume.
    pub fn response_db(&self, fs: f32, frequencies: &[f32], output: &mut [f32]) {
        let mag = self.response(fs);
        let trim = self.preamp_db(fs);
        for (&freq, y) in frequencies.iter().zip(output.iter_mut()) {
            *y = trim + 10. * mag((freq as f64).min(fs as f64 * 0.5)).log10() as f32;
        }
    }
}

#[derive(Debug)]
pub struct EqShared {
    settings: Mutex<(EqConfig, f32)>,
    rate: AtomicU32,
    version: AtomicU64,
    /// Level all songs are brought to in LUFS, as bits. NaN leaves them alone.
    level: AtomicU32,
    pub(crate) tap: Tap,
}
impl Default for EqShared {
    fn default() -> Self {
        Self::new()
    }
}
impl EqShared {
    pub fn new() -> Self {
        Self {
            settings: Mutex::new((EqConfig::default(), 0.)),
            rate: AtomicU32::new(48000),
            version: AtomicU64::new(1),
            level: AtomicU32::new(f32::NAN.to_bits()),
            tap: Tap::default(),
        }
    }
    pub fn set(&self, enabled: bool, gains: &[f32; EQ_BANDS]) {
        self.configure(EqConfig::basic(enabled, *gains))
    }
    pub fn configure(&self, cfg: EqConfig) {
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = cfg.sanitized();
        *guard = (cfg, cfg.preamp_db(self.rate.load(Ordering::Relaxed) as f32));
        self.version.fetch_add(1, Ordering::Release);
    }
    pub fn preamp_db(&self) -> f32 {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).1
    }
    pub fn pitch_semitones(&self) -> f32 {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).0.pitch_semitones
    }
    /// Resets pitch shift to 0 when `pitch_current_only` is active. Returns true if changed.
    pub fn reset_pitch_if_current_only(&self) -> bool {
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        if guard.0.pitch_current_only && guard.0.pitch_semitones.abs() >= 0.001 {
            guard.0.pitch_semitones = 0.0;
            self.version.fetch_add(1, Ordering::Release);
            true
        } else {
            false
        }
    }
    /// Brings every song to this loudness in LUFS. `None` plays them as they are.
    pub fn set_level(&self, lufs: Option<f32>) {
        self.level.store(lufs.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
    }
    pub fn level(&self) -> Option<f32> {
        Some(f32::from_bits(self.level.load(Ordering::Relaxed))).filter(|l| l.is_finite())
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate.load(Ordering::Relaxed)
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}
impl Biquad {
    fn peaking(fs: f32, freq: f32, db: f32) -> Self {
        let w = std::f64::consts::TAU * (freq as f64 / fs as f64).min(0.45);
        let a = 10f64.powf(db as f64 / 40.);
        let alpha = w.sin() / (2. * Q);
        let norm = 1. / (1. + alpha / a);
        Self {
            b0: (1. + alpha * a) * norm,
            b1: -2. * w.cos() * norm,
            b2: (1. - alpha * a) * norm,
            a1: -2. * w.cos() * norm,
            a2: (1. - alpha / a) * norm,
        }
    }
    pub(crate) fn lowpass(fs: f32, freq: f32, q: f32) -> Self {
        let fs = fs.max(1000.) as f64;
        let w = std::f64::consts::TAU * (freq as f64 / fs).clamp(0.0001, 0.45);
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2. * q.max(0.05) as f64);
        let norm = 1. / (1. + alpha);
        Self {
            b0: (1. - cos) * 0.5 * norm,
            b1: (1. - cos) * norm,
            b2: (1. - cos) * 0.5 * norm,
            a1: -2. * cos * norm,
            a2: (1. - alpha) * norm,
        }
    }
    pub(crate) fn highpass(fs: f32, freq: f32, q: f32) -> Self {
        let fs = fs.max(1000.) as f64;
        let w = std::f64::consts::TAU * (freq as f64 / fs).clamp(0.0001, 0.45);
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2. * q.max(0.05) as f64);
        let norm = 1. / (1. + alpha);
        Self {
            b0: (1. + cos) * 0.5 * norm,
            b1: -(1. + cos) * norm,
            b2: (1. + cos) * 0.5 * norm,
            a1: -2. * cos * norm,
            a2: (1. - alpha) * norm,
        }
    }
}
#[derive(Default, Clone, Copy)]
pub(crate) struct State {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}
impl State {
    #[inline]
    pub(crate) fn run(&mut self, c: Biquad, x: f64) -> f64 {
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        // Silence leaves numbers so small that the CPU takes 25 times as long for them.
        let y = if y.abs() < 1e-30 { 0. } else { y };
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

const WATER_STATIC_CUTOFF: f32 = 480.;
const WATER_WAVE_CUTOFF: f32 = 560.;
const WATER_LFO_HZ: f32 = 0.27;
const WATER_DEPTH: f32 = 0.24;
const CHORUS_LFO_HZ: f64 = 0.55;
const EIGHT_D_LFO_HZ: f64 = 0.14;
const WATER_Q1: f32 = 1.08;
const WATER_Q2: f32 = 0.72;

#[derive(Default)]
struct DelayLine {
    buf: Vec<f32>,
    pos: usize,
}
impl DelayLine {
    fn new(max: usize) -> Self {
        Self {
            buf: vec![0.; max.max(8)],
            pos: 0,
        }
    }
    fn clear(&mut self) {
        self.buf.fill(0.);
        self.pos = 0;
    }
    /// Returns the sample written `delay` samples ago (1 = the last one).
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let len = self.buf.len();
        let delay = delay.clamp(1., (len - 1) as f32);
        let mut p = self.pos as f32 - delay;
        while p < 0. {
            p += len as f32;
        }
        let i0 = (p.floor() as usize) % len;
        let i1 = (i0 + 1) % len;
        let frac = p - p.floor();
        self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac
    }
    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
    }
}

struct EffectChannel {
    states: [State; 4],
    echo: DelayLine,
    chorus: DelayLine,
    reverb: [DelayLine; 3],
    hall: [DelayLine; 4],
    hold_n: u32,
    hold_v: f32,
    night_env: f32,
}

/// Quiet end of the volume slider.
const VOLUME_RANGE_DB: f32 = 50.;

/// Turns the place of the volume slider into a gain. Ears hear ratios, so every step of the slider
/// changes the level by the same number of decibels: 100% is 0 dB, 75% -12.5 dB, 50% -25 dB and
/// 25% -37.5 dB. The last tenth runs out into silence.
#[inline]
pub fn perceptual_volume(volume: f32) -> f32 {
    let v = volume.max(0.);
    if v >= 1. {
        return v;
    }
    10f32.powf((v - 1.) * VOLUME_RANGE_DB / 20.) * (v * 10.).min(1.)
}

/// Soft-knee onset (~-1.1 dBFS) where the limiter begins gentle gain reduction before full scale.
const LIMITER_KNEE: f32 = 0.88;
/// Target output ceiling (~-0.3 dBFS) leaving inter-sample headroom for WASAPI/DAC resamplers.
const LIMITER_CEILING: f32 = 0.966;
/// Smooth attack time (1.5 ms) so transients and bass crests ramp smoothly instead of hard-clipping.
const LIMITER_ATTACK_SECS: f32 = 0.0015;
/// Musical release time (180 ms) preventing gain pumping across low-frequency bass cycles.
const LIMITER_RELEASE_SECS: f32 = 0.180;
/// Zero-latency intra-buffer look-ahead window (5 ms) used when processing full audio callbacks.
const LIMITER_LOOKAHEAD_SECS: f32 = 0.005;

/// Channel-linked, zero-latency soft-knee peak limiter with smooth attack/release and
/// optional zero-latency intra-buffer look-ahead.
///
/// Signals below [`LIMITER_KNEE`] pass through bit-transparently (`gain == 1.0`, zero phase shift).
struct SoftLimiter {
    gain: f32,
    attack: f32,
    release: f32,
    lookahead_frames: usize,
    /// Pre-allocated monotonic deque `(frame_idx, frame_peak)` for O(frames) sliding-window max.
    max_q: Vec<(usize, f32)>,
}

impl SoftLimiter {
    fn new(fs: f32) -> Self {
        let fs = fs.max(1000.);
        let lookahead_frames = ((fs * LIMITER_LOOKAHEAD_SECS).round() as usize).clamp(1, 512);
        Self {
            gain: 1.,
            attack: 1. - (-1. / (LIMITER_ATTACK_SECS * fs)).exp(),
            release: 1. - (-1. / (LIMITER_RELEASE_SECS * fs)).exp(),
            lookahead_frames,
            max_q: vec![(0, 0.); lookahead_frames + 1],
        }
    }

    /// Desired gain for a detected channel-linked peak `p`, using a smooth C¹ soft knee from
    /// `LIMITER_KNEE` up to `LIMITER_CEILING`.
    #[inline]
    fn target_gain(p: f32) -> f32 {
        if p <= LIMITER_KNEE {
            return 1.;
        }
        // Smooth quadratic transition from unity at KNEE to exact CEILING/p above 2*CEILING - KNEE.
        let knee_end = 2. * LIMITER_CEILING - LIMITER_KNEE;
        if p < knee_end {
            let t = (p - LIMITER_KNEE) / (knee_end - LIMITER_KNEE);
            let out = LIMITER_KNEE + (LIMITER_CEILING - LIMITER_KNEE) * (2. * t - t * t);
            (out / p).min(1.)
        } else {
            (LIMITER_CEILING / p).min(1.)
        }
    }

    /// Smooth C² saturation guard only above `LIMITER_CEILING` so sudden first-sample spikes
    /// never flat-top clip at ±1.0 while the envelope completes its 1.5 ms attack.
    #[inline]
    fn soft_ceiling(x: f32) -> f32 {
        let a = x.abs();
        if a <= LIMITER_CEILING {
            return x;
        }
        let room = 1. - LIMITER_CEILING;
        let shaped = LIMITER_CEILING + room * ((a - LIMITER_CEILING) / room).tanh();
        shaped.copysign(x).clamp(-1., 1.)
    }

    #[inline]
    fn step_gain(&mut self, detected_peak: f32) -> f32 {
        let desired = Self::target_gain(detected_peak);
        if desired < self.gain {
            self.gain += (desired - self.gain) * self.attack;
        } else {
            self.gain += (desired - self.gain) * self.release;
            if self.gain > 0.9995 && desired >= 1. {
                self.gain = 1.;
            }
        }
        self.gain
    }

    #[inline]
    fn apply_frame(&mut self, frame: &mut [f32], lookahead_peak: f32) {
        let mut peak = lookahead_peak;
        for &s in frame.iter() {
            peak = peak.max(s.abs());
        }
        if self.gain >= 1. && peak <= LIMITER_KNEE {
            return;
        }
        let g = self.step_gain(peak);
        for s in frame.iter_mut() {
            *s = Self::soft_ceiling(*s * g);
        }
    }

    /// Zero-latency O(frames) look-ahead limiting over a full audio callback buffer: each frame
    /// sees peaks up to 5 ms ahead inside the buffer via a pre-allocated monotonic max deque.
    fn process_buffer(&mut self, buf: &mut [f32], channels: usize) {
        if channels == 0 || buf.is_empty() {
            return;
        }
        let frames = buf.len() / channels;
        let mut any_hot = self.gain < 1.;
        if !any_hot {
            for &s in buf.iter() {
                if s.abs() > LIMITER_KNEE {
                    any_hot = true;
                    break;
                }
            }
            if !any_hot {
                return;
            }
        }
        let win = self.lookahead_frames.min(frames).max(1);
        let cap = self.max_q.len();
        let mut head = 0usize;
        let mut tail = 0usize;
        let mut count = 0usize;
        let frame_peak = |buf: &[f32], f: usize| -> f32 {
            let mut p = 0f32;
            for &s in &buf[f * channels..(f + 1) * channels] {
                p = p.max(s.abs());
            }
            p
        };
        let push = |q: &mut [(usize, f32)],
                    head: &mut usize,
                    tail: &mut usize,
                    count: &mut usize,
                    idx: usize,
                    val: f32| {
            while *count > 0 {
                let back = (*tail + cap - 1) % cap;
                if q[back].1 <= val {
                    *tail = back;
                    *count -= 1;
                } else {
                    break;
                }
            }
            q[*tail] = (idx, val);
            *tail = (*tail + 1) % cap;
            *count += 1;
            let _ = head;
        };
        // Prime the initial look-ahead window `[0 .. win)`.
        for f in 0..win {
            let p = frame_peak(buf, f);
            push(&mut self.max_q, &mut head, &mut tail, &mut count, f, p);
        }
        for i in 0..frames {
            while count > 0 && self.max_q[head].0 < i {
                head = (head + 1) % cap;
                count -= 1;
            }
            let ahead = if count > 0 { self.max_q[head].1 } else { 0. };
            let next_f = i + win;
            if next_f < frames {
                let p = frame_peak(buf, next_f);
                push(&mut self.max_q, &mut head, &mut tail, &mut count, next_f, p);
            }
            let frame = &mut buf[i * channels..(i + 1) * channels];
            self.apply_frame(frame, ahead);
        }
    }
}

/// Stereo-linked dual-grain Hann-windowed real-time pitch shifter.
/// At 0 semitones this is bypassed completely with zero latency and zero CPU.
struct PitchShifter {
    buf: Vec<Vec<f32>>,
    write: usize,
    window: usize,
    phase: f64,
    current_semitones: f32,
    target_semitones: f32,
    mix: f32,
    ramp: f32,
    smooth: f32,
}

impl PitchShifter {
    fn new(fs: f32, channels: usize, semitones: f32) -> Self {
        let window = ((fs * 0.042).round() as usize).clamp(512, 4096);
        let buf_len = (window * 2 + 16).next_power_of_two();
        let active = semitones.abs() >= 0.01;
        Self {
            buf: vec![vec![0.; buf_len]; channels.max(1)],
            write: 0,
            window,
            phase: 0.,
            current_semitones: semitones,
            target_semitones: semitones,
            mix: if active { 1. } else { 0. },
            ramp: 1. - (-1. / (0.025 * fs)).exp(),
            smooth: 1. - (-1. / (0.030 * fs)).exp(),
        }
    }

    fn set_semitones(&mut self, semitones: f32) {
        self.target_semitones = finite(semitones).clamp(-PITCH_MAX_SEMITONES, PITCH_MAX_SEMITONES);
    }

    fn clear(&mut self) {
        for ch in &mut self.buf {
            ch.fill(0.);
        }
        self.write = 0;
        self.phase = 0.;
    }

    #[inline]
    fn sample_linear(ch: &[f32], mask: usize, write: usize, delay: f64) -> f32 {
        let d = delay.max(1.0);
        let i0 = d.floor() as usize;
        let frac = (d - i0 as f64) as f32;
        let a = ch[write.wrapping_sub(i0) & mask];
        let b = ch[write.wrapping_sub(i0 + 1) & mask];
        a + (b - a) * frac
    }

    #[inline]
    fn process_frame(&mut self, frame: &mut [f32]) {
        let want_active = self.target_semitones.abs() >= 0.01;
        let target_mix = if want_active { 1. } else { 0. };
        if !want_active && self.mix < 0.0005 {
            if self.mix > 0. {
                self.mix = 0.;
                self.current_semitones = 0.;
                self.clear();
            }
            return;
        }
        let ds = self.target_semitones - self.current_semitones;
        self.current_semitones = if ds.abs() < 0.001 {
            self.target_semitones
        } else {
            self.current_semitones + ds * self.smooth
        };
        let dm = target_mix - self.mix;
        self.mix = if dm.abs() < 0.0005 {
            target_mix
        } else {
            self.mix + dm * self.ramp
        };

        let ratio = 2f64.powf(self.current_semitones as f64 / 12.0);
        let w = self.window as f64;
        // Phase advances proportionally to (1 - ratio) / window so two 180-deg-offset grains
        // sweep delay continuously across [2, window + 2] without clicks.
        self.phase = (self.phase + (1.0 - ratio) / w).rem_euclid(1.0);
        let p0 = self.phase;
        let p1 = (p0 + 0.5).rem_euclid(1.0);
        let d0 = 2.0 + p0 * w;
        let d1 = 2.0 + p1 * w;
        // Raised-cosine (Hann) crossfade: g0 + g1 == 1.0 everywhere.
        let g0 = (0.5 * (1.0 - (std::f64::consts::TAU * p0).cos())) as f32;
        let g1 = 1.0 - g0;

        let mask = self.buf[0].len() - 1;
        let write = self.write;
        for (c, sample) in frame.iter_mut().enumerate() {
            let Some(ch) = self.buf.get_mut(c) else { continue };
            let dry = *sample;
            ch[write] = dry;
            let wet = Self::sample_linear(ch, mask, write, d0) * g0
                + Self::sample_linear(ch, mask, write, d1) * g1;
            *sample = dry + (wet - dry) * self.mix;
        }
        self.write = (write + 1) & mask;
    }
}

pub(crate) struct EqRuntime {
    shared: Arc<EqShared>,
    version: u64,
    fs: f32,
    target: [f32; 12],
    current: [f32; 12],
    coeffs: [Biquad; 12],
    states: Vec<[State; 12]>,
    active: [usize; 12],
    count: usize,
    tick: u8,
    smooth: f32,
    enabled: bool,
    preamp: f32,
    target_amp: f32,
    ramp: f32,
    wanted_effect: EqEffect,
    active_effect: EqEffect,
    effect_mix: f32,
    effect_ramp: f32,
    fx_phase: f64,
    fx_coeffs: [Biquad; 4],
    fx_channels: Vec<EffectChannel>,
    lofi_period: u32,
    pitch: PitchShifter,
    target_balance: f32,
    cur_balance: f32,
    target_width: f32,
    cur_width: f32,
    karaoke_lp: Biquad,
    karaoke_bass_state: State,
    target_crossfeed: f32,
    cur_crossfeed: f32,
    crossfeed_delay: [DelayLine; 2],
    crossfeed_delay_samples: f32,
    crossfeed_lp: [f32; 2],
    crossfeed_alpha: f32,
    target_ambient: AmbientLevels,
    cur_ambient: AmbientLevels,
    ambient_synth: Vec<AmbientSynth>,
    limiter: SoftLimiter,
    capture: bool,
}

/// Zero-allocation procedural ambient generator (Rain, Brown, Pink, Vinyl Crackle) per channel.
struct AmbientSynth {
    seed: u64,
    brown: f32,
    pink: [f32; 3],
    rain_lp: f32,
    rain_hp: f32,
    rain_prev: f32,
    rain_drop: f32,
    rain_swell: f64,
    vinyl_pop: f32,
    vinyl_lp: f32,
}

impl AmbientSynth {
    fn new(channel: usize) -> Self {
        let seed = 0x9E37_79B9_7F4A_7C15_u64 ^ (channel as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        Self {
            seed,
            brown: 0.,
            pink: [0.; 3],
            rain_lp: 0.,
            rain_hp: 0.,
            rain_prev: 0.,
            rain_drop: 0.,
            rain_swell: channel as f64 * 1.4,
            vinyl_pop: 0.,
            vinyl_lp: 0.,
        }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 32) as u32
    }

    #[inline]
    fn white(&mut self) -> f32 {
        (self.next_u32() as f32 / (u32::MAX as f32 * 0.5)) - 1.0
    }

    #[inline]
    fn sample(&mut self, levels: AmbientLevels, fs: f32) -> f32 {
        let w = self.white();
        let mut out = 0f32;
        if levels.brown > 0.0005 {
            self.brown = ((self.brown + 0.024 * w) / 1.024).clamp(-1., 1.);
            out += self.brown * 0.24 * levels.brown;
        }
        if levels.pink > 0.0005 || levels.rain > 0.0005 {
            self.pink[0] = 0.99765 * self.pink[0] + w * 0.0990460;
            self.pink[1] = 0.96300 * self.pink[1] + w * 0.2965164;
            self.pink[2] = 0.57000 * self.pink[2] + w * 1.0526913;
            let pink = (self.pink[0] + self.pink[1] + self.pink[2] + w * 0.1848) * 0.18;
            if levels.pink > 0.0005 {
                out += pink * 0.22 * levels.pink;
            }
            if levels.rain > 0.0005 {
                // Shape rain into soft band-passed rainfall + gentle wind swell + sparse droplets.
                self.rain_lp += (pink - self.rain_lp) * 0.34;
                self.rain_hp = 0.92 * (self.rain_hp + self.rain_lp - self.rain_prev);
                self.rain_prev = self.rain_lp;
                self.rain_swell = (self.rain_swell + 0.55 / fs as f64) % std::f64::consts::TAU;
                let swell = 0.85 + 0.15 * self.rain_swell.sin() as f32;
                let r = self.next_u32();
                if (r & 0x1FFF) == 0 {
                    self.rain_drop += 0.22 * ((r >> 16) as f32 / 65535.0);
                }
                self.rain_drop *= 0.965;
                out += (self.rain_hp * 0.72 * swell + self.rain_drop * 0.18) * 0.34 * levels.rain;
            }
        }
        if levels.vinyl > 0.0005 {
            self.vinyl_lp += (w - self.vinyl_lp) * 0.12;
            let r = self.next_u32();
            if (r & 0x3FFF) == 0 {
                let sign = if (r & 0x4000) != 0 { 1. } else { -1. };
                self.vinyl_pop = sign * (0.18 + 0.28 * ((r >> 16) as f32 / 65535.0));
            }
            self.vinyl_pop *= 0.84;
            out += (self.vinyl_lp * 0.055 + self.vinyl_pop * 0.24) * levels.vinyl;
        }
        out.clamp(-0.45, 0.45)
    }
}

fn make_fx_channels(fs: f32, channels: usize) -> Vec<EffectChannel> {
    let echo_len = (fs * 0.30).ceil() as usize + 4;
    let chorus_len = (fs * 0.035).ceil() as usize + 4;
    let rev_len = |ms: f32| (fs * ms / 1000.).ceil() as usize + 4;
    (0..channels.max(1))
        .map(|c| EffectChannel {
            states: [State::default(); 4],
            echo: DelayLine::new(echo_len),
            chorus: DelayLine::new(chorus_len),
            reverb: [
                DelayLine::new(rev_len(29.7)),
                DelayLine::new(rev_len(37.1)),
                DelayLine::new(rev_len(41.1)),
            ],
            hall: [
                DelayLine::new(rev_len(43.7 + c as f32 * 1.9)),
                DelayLine::new(rev_len(53.1 + c as f32 * 2.3)),
                DelayLine::new(rev_len(61.3 + c as f32 * 1.7)),
                DelayLine::new(rev_len(71.9 + c as f32 * 2.9)),
            ],
            hold_n: 0,
            hold_v: 0.,
            night_env: 0.,
        })
        .collect()
}

impl EqRuntime {
    pub(crate) fn new(shared: Arc<EqShared>, fs: f32, channels: usize) -> Self {
        let fs = fs.max(1000.);
        let (cfg, db, version) = {
            let mut guard = shared.settings.lock().unwrap_or_else(|e| e.into_inner());
            shared.rate.store(fs as u32, Ordering::Relaxed);
            guard.1 = guard.0.preamp_db(fs);
            (
                guard.0,
                guard.1,
                shared.version.fetch_add(1, Ordering::Release) + 1,
            )
        };
        let target = if cfg.enabled { cfg.gains } else { [0.; 12] };
        let amp = if cfg.enabled {
            10f32.powf(db / 20.)
        } else {
            1.
        };
        let wanted_effect = if cfg.enabled {
            cfg.effect
        } else {
            EqEffect::None
        };
        let active_effect = wanted_effect;
        let effect_mix = if active_effect == EqEffect::None { 0. } else { 1. };
        let crossfeed_delay_samples = (fs * 0.00028).clamp(1., 64.);
        let crossfeed_buf = crossfeed_delay_samples.ceil() as usize + 8;
        let crossfeed_alpha = 1. - (-std::f32::consts::TAU * 700. / fs).exp();
        let mut rt = Self {
            shared,
            version,
            fs,
            target,
            current: target,
            coeffs: [Biquad::default(); 12],
            states: vec![[State::default(); 12]; channels.max(1)],
            active: [0; 12],
            count: 0,
            tick: 0,
            smooth: 1. - (-32. / (0.009 * fs)).exp(),
            enabled: cfg.enabled,
            preamp: amp,
            target_amp: amp,
            ramp: 1. - (-1. / (0.009 * fs)).exp(),
            wanted_effect,
            active_effect,
            effect_mix,
            effect_ramp: 1. - (-1. / (0.045 * fs)).exp(),
            fx_phase: 0.,
            fx_coeffs: [Biquad::default(); 4],
            fx_channels: make_fx_channels(fs, channels),
            lofi_period: ((fs / 11025.).round() as u32).max(1),
            pitch: PitchShifter::new(fs, channels, cfg.pitch_semitones),
            target_balance: cfg.balance,
            cur_balance: cfg.balance,
            target_width: cfg.stereo_width,
            cur_width: cfg.stereo_width,
            karaoke_lp: Biquad::lowpass(fs, 180., 0.707),
            karaoke_bass_state: State::default(),
            target_crossfeed: cfg.crossfeed,
            cur_crossfeed: cfg.crossfeed,
            crossfeed_delay: [DelayLine::new(crossfeed_buf), DelayLine::new(crossfeed_buf)],
            crossfeed_delay_samples,
            crossfeed_lp: [0.; 2],
            crossfeed_alpha,
            target_ambient: cfg.ambient,
            cur_ambient: cfg.ambient,
            ambient_synth: (0..channels.max(1)).map(AmbientSynth::new).collect(),
            limiter: SoftLimiter::new(fs),
            capture: false,
        };
        rt.update();
        rt.update_fx_coeffs();
        rt
    }
    pub(crate) fn begin_buffer(&mut self) {
        self.capture = self.shared.tap.requested();
        let ver = self.shared.version.load(Ordering::Acquire);
        if ver != self.version {
            // A concurrent UI edit can wait for the next buffer. Audio never waits.
            if let Ok(guard) = self.shared.settings.try_lock() {
                let (cfg, db) = *guard;
                self.enabled = cfg.enabled;
                self.target = if cfg.enabled { cfg.gains } else { [0.; 12] };
                self.target_amp = if cfg.enabled {
                    10f32.powf(db / 20.)
                } else {
                    1.
                };
                self.wanted_effect = if cfg.enabled {
                    cfg.effect
                } else {
                    EqEffect::None
                };
                self.pitch.set_semitones(cfg.pitch_semitones);
                self.target_balance = cfg.balance;
                self.target_width = cfg.stereo_width;
                self.target_crossfeed = cfg.crossfeed;
                self.target_ambient = cfg.ambient;
                self.version = ver;
            }
        }
    }
    fn update_fx_coeffs(&mut self) {
        let hi = self.fs * 0.45;
        match self.active_effect {
            EqEffect::Underwater => {
                self.fx_coeffs[0] =
                    Biquad::lowpass(self.fs, WATER_STATIC_CUTOFF.min(hi), WATER_Q1);
                self.fx_coeffs[1] = Biquad::lowpass(
                    self.fs,
                    (WATER_STATIC_CUTOFF * 1.45).min(hi),
                    WATER_Q2,
                );
            }
            EqEffect::UnderwaterWave => {
                let mult = 1. + WATER_DEPTH * self.fx_phase.sin() as f32;
                self.fx_coeffs[0] =
                    Biquad::lowpass(self.fs, (WATER_WAVE_CUTOFF * mult).min(hi), WATER_Q1);
                self.fx_coeffs[1] = Biquad::lowpass(
                    self.fs,
                    (WATER_WAVE_CUTOFF * 1.45 * mult).min(hi),
                    WATER_Q2,
                );
            }
            EqEffect::Telephone => {
                self.fx_coeffs[0] = Biquad::highpass(self.fs, 320., 0.75);
                self.fx_coeffs[1] = Biquad::lowpass(self.fs, 3200., 0.70);
            }
            EqEffect::LoFi => {
                self.fx_coeffs[0] = Biquad::lowpass(self.fs, 3400., 0.70);
            }
            EqEffect::NightMode => {
                self.fx_coeffs[0] = Biquad::peaking(self.fs, 2800., 2.2);
                self.fx_coeffs[1] = Biquad::lowpass(self.fs, 11000f32.min(hi), 0.707);
            }
            EqEffect::VinylWarmth => {
                self.fx_coeffs[0] = Biquad::peaking(self.fs, 140., 2.8);
                self.fx_coeffs[1] = Biquad::lowpass(self.fs, 9200f32.min(hi), 0.707);
            }
            EqEffect::ConcertHall | EqEffect::EightD => {
                self.fx_coeffs[0] = Biquad::lowpass(self.fs, 4800f32.min(hi), 0.707);
            }
            EqEffect::None
            | EqEffect::Echo
            | EqEffect::Chorus
            | EqEffect::Reverb
            | EqEffect::Karaoke => {}
        }
    }
    fn reset_fx_states(&mut self) {
        self.fx_phase = 0.;
        self.karaoke_bass_state = State::default();
        for ch in &mut self.fx_channels {
            ch.states = [State::default(); 4];
            ch.echo.clear();
            ch.chorus.clear();
            for line in &mut ch.reverb {
                line.clear();
            }
            for line in &mut ch.hall {
                line.clear();
            }
            ch.hold_n = 0;
            ch.hold_v = 0.;
            ch.night_env = 0.;
        }
    }
    fn update(&mut self) {
        self.count = 0;
        for i in 0..12 {
            let d = self.target[i] - self.current[i];
            self.current[i] = if d.abs() < 0.0005 {
                self.target[i]
            } else {
                self.current[i] + d * self.smooth
            };
            let g = self.current[i];
            if g.abs() < 0.0001 {
                for channel in &mut self.states {
                    channel[i] = State::default();
                }
            } else {
                self.active[self.count] = i;
                self.count += 1;
                self.coeffs[i] = Biquad::peaking(self.fs, PRO_FREQ[i], g);
            }
        }
    }
    #[inline]
    fn process(&mut self, channel: usize, x: f32) -> f32 {
        if channel == 0 {
            self.tick = (self.tick + 1) & 31;
            let d = self.target_amp - self.preamp;
            self.preamp = if d.abs() < 0.00005 {
                self.target_amp
            } else {
                self.preamp + d * self.ramp
            };
            // Smooth stereo balance and width.
            let db = self.target_balance - self.cur_balance;
            self.cur_balance = if db.abs() < 0.0005 {
                self.target_balance
            } else {
                self.cur_balance + db * self.ramp
            };
            let dw = self.target_width - self.cur_width;
            self.cur_width = if dw.abs() < 0.0005 {
                self.target_width
            } else {
                self.cur_width + dw * self.ramp
            };

            if self.active_effect != self.wanted_effect {
                self.effect_mix += (0. - self.effect_mix) * self.effect_ramp;
                if self.effect_mix < 0.001 {
                    self.effect_mix = 0.;
                    self.active_effect = self.wanted_effect;
                    self.reset_fx_states();
                    self.update_fx_coeffs();
                }
            } else {
                let target = if self.active_effect == EqEffect::None {
                    0.
                } else {
                    1.
                };
                let de = target - self.effect_mix;
                self.effect_mix = if de.abs() < 0.0005 {
                    target
                } else {
                    self.effect_mix + de * self.effect_ramp
                };
            }
            let rate = match self.active_effect {
                EqEffect::UnderwaterWave => WATER_LFO_HZ as f64,
                EqEffect::Chorus => CHORUS_LFO_HZ,
                EqEffect::EightD => EIGHT_D_LFO_HZ,
                _ => 0.,
            };
            if rate > 0. {
                let tau = std::f64::consts::TAU;
                self.fx_phase += tau * rate / self.fs as f64;
                if self.fx_phase >= tau {
                    self.fx_phase -= tau;
                }
            }
            if self.tick == 0 {
                if self.current != self.target {
                    self.update();
                }
                if self.active_effect == EqEffect::UnderwaterWave {
                    self.update_fx_coeffs();
                }
            }
        }
        // A broken file can hold anything, and an effect would repeat it for good.
        let mut y = finite(x).clamp(-16., 16.) as f64;
        let states = &mut self.states[channel];
        for &i in &self.active[..self.count] {
            y = states[i].run(self.coeffs[i], y);
        }
        if self.effect_mix > 0.001 && self.active_effect != EqEffect::None {
            let dry = y as f32;
            let effect = self.active_effect;
            let fs = self.fs;
            let phase = self.fx_phase;
            let coeffs = self.fx_coeffs;
            let lofi_period = self.lofi_period;
            let wet = {
                let ch = &mut self.fx_channels[channel];
                match effect {
                    EqEffect::None | EqEffect::Karaoke => dry,
                    EqEffect::Underwater | EqEffect::UnderwaterWave => {
                        let a = ch.states[0].run(coeffs[0], dry as f64);
                        ch.states[1].run(coeffs[1], a) as f32
                    }
                    EqEffect::Telephone => {
                        let hp = ch.states[0].run(coeffs[0], dry as f64);
                        let lp = ch.states[1].run(coeffs[1], hp) as f32;
                        (lp * 1.7).tanh() * 0.78
                    }
                    EqEffect::LoFi => {
                        let lp = ch.states[0].run(coeffs[0], dry as f64) as f32;
                        if ch.hold_n == 0 {
                            ch.hold_v = (lp * 96.).round() / 96.;
                            ch.hold_n = lofi_period - 1;
                        } else {
                            ch.hold_n -= 1;
                        }
                        ch.hold_v
                    }
                    EqEffect::Echo => {
                        let delayed = ch.echo.read(fs * 0.24);
                        ch.echo.write(dry + delayed * 0.32);
                        dry + delayed * 0.48
                    }
                    EqEffect::Chorus => {
                        let lfo = (phase + channel as f64 * 0.9).sin() as f32;
                        let delayed = ch.chorus.read(fs * (14. + 3. * lfo) / 1000.);
                        ch.chorus.write(dry);
                        dry * 0.72 + delayed * 0.55
                    }
                    EqEffect::Reverb => {
                        let delays = [fs * 0.0297, fs * 0.0371, fs * 0.0411];
                        let feedback = [0.72, 0.70, 0.68];
                        let mut rev = 0.;
                        for i in 0..3 {
                            let d = ch.reverb[i].read(delays[i]);
                            ch.reverb[i].write(dry + d * feedback[i]);
                            rev += d;
                        }
                        dry * 0.80 + (rev / 3.) * 1.15
                    }
                    EqEffect::NightMode => {
                        // Gentle dynamic range compression + vocal clarity for late-night listening.
                        let shaped = ch.states[0].run(coeffs[0], dry as f64);
                        let smooth = ch.states[1].run(coeffs[1], shaped) as f32;
                        let level = smooth.abs();
                        let coef = if level > ch.night_env { 0.012 } else { 0.0004 };
                        ch.night_env += (level - ch.night_env) * coef;
                        let thresh = 0.14;
                        let gain = if ch.night_env > thresh {
                            (thresh + (ch.night_env - thresh) * 0.28) / ch.night_env
                        } else {
                            1.0
                        };
                        (smooth * gain * 1.38).clamp(-1.2, 1.2)
                    }
                    EqEffect::VinylWarmth => {
                        let warm = ch.states[0].run(coeffs[0], dry as f64);
                        let soft = ch.states[1].run(coeffs[1], warm) as f32;
                        ((soft * 1.35).tanh() + 0.06 * soft * soft.abs()) * 0.86
                    }
                    EqEffect::ConcertHall => {
                        let ch_off = channel as f32;
                        let delays = [
                            fs * (0.0437 + ch_off * 0.0019),
                            fs * (0.0531 + ch_off * 0.0023),
                            fs * (0.0613 + ch_off * 0.0017),
                            fs * (0.0719 + ch_off * 0.0029),
                        ];
                        let feedback = [0.78, 0.76, 0.74, 0.72];
                        let mut rev = 0.;
                        for i in 0..4 {
                            let d = ch.hall[i].read(delays[i]);
                            let damped = ch.states[i].run(coeffs[0], d as f64) as f32;
                            ch.hall[i].write(dry + damped * feedback[i]);
                            rev += damped;
                        }
                        dry * 0.72 + (rev * 0.25) * 1.32
                    }
                    EqEffect::EightD => {
                        // Subtle spatial hall layer; circular panning runs across stereo channels in process_frame.
                        let d0 = ch.reverb[0].read(fs * 0.027);
                        let d1 = ch.reverb[1].read(fs * 0.036);
                        let damp = ch.states[0].run(coeffs[0], (d0 + d1) as f64 * 0.5) as f32;
                        ch.reverb[0].write(dry + damp * 0.52);
                        ch.reverb[1].write(dry + damp * 0.48);
                        dry * 0.84 + damp * 0.42
                    }
                }
            };
            y = dry as f64 + (wet as f64 - dry as f64) * self.effect_mix as f64;
        }
        y as f32 * self.preamp
    }
    /// Applies EQ, effects, pitch shifting, spatial/crossfeed/ambient processing, spectrum capture, and volume to one frame.
    #[inline]
    pub(crate) fn process_frame(&mut self, frame: &mut [f32], volume: f32) {
        for (c, x) in frame.iter_mut().enumerate() {
            *x = self.process(c, *x);
        }
        self.pitch.process_frame(frame);
        // Stereo-coupled effects (8D circular azimuth pan & Karaoke M/S vocal cut).
        if frame.len() >= 2 && self.effect_mix > 0.001 {
            match self.active_effect {
                EqEffect::EightD => {
                    let pan = self.fx_phase.sin() as f32; // -1..+1 orbit
                    let angle = (pan * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
                    let l_gain = angle.cos() * std::f32::consts::SQRT_2;
                    let r_gain = angle.sin() * std::f32::consts::SQRT_2;
                    let l_wet = frame[0] * l_gain;
                    let r_wet = frame[1] * r_gain;
                    frame[0] += (l_wet - frame[0]) * self.effect_mix;
                    frame[1] += (r_wet - frame[1]) * self.effect_mix;
                }
                EqEffect::Karaoke => {
                    let l = frame[0];
                    let r = frame[1];
                    let mid = (l + r) * 0.5;
                    let side = (l - r) * 0.5;
                    let bass = self.karaoke_bass_state.run(self.karaoke_lp, mid as f64) as f32;
                    let l_wet = bass + side * 1.15;
                    let r_wet = bass - side * 1.15;
                    frame[0] = l + (l_wet - l) * self.effect_mix;
                    frame[1] = r + (r_wet - r) * self.effect_mix;
                }
                _ => {}
            }
        }
        // Stereo width (Mid/Side matrix: 0 = Mono, 1 = Natural, 2 = Extra Wide).
        if frame.len() >= 2 && (self.cur_width - 1.).abs() > 0.0005 {
            let l = frame[0];
            let r = frame[1];
            let mid = (l + r) * 0.5;
            let side = (l - r) * 0.5 * self.cur_width;
            frame[0] = mid + side;
            frame[1] = mid - side;
        }
        // BS2B-style acoustic headphone crossfeed (0.28 ms interaural delay + 700 Hz warm bleed).
        let dcf = self.target_crossfeed - self.cur_crossfeed;
        self.cur_crossfeed = if dcf.abs() < 0.0005 {
            self.target_crossfeed
        } else {
            self.cur_crossfeed + dcf * self.ramp
        };
        if frame.len() >= 2 && self.cur_crossfeed > 0.0005 {
            let l = frame[0];
            let r = frame[1];
            let dl = self.crossfeed_delay[0].read(self.crossfeed_delay_samples);
            let dr = self.crossfeed_delay[1].read(self.crossfeed_delay_samples);
            self.crossfeed_delay[0].write(l);
            self.crossfeed_delay[1].write(r);
            self.crossfeed_lp[0] += (dl - self.crossfeed_lp[0]) * self.crossfeed_alpha;
            self.crossfeed_lp[1] += (dr - self.crossfeed_lp[1]) * self.crossfeed_alpha;
            let bleed = self.cur_crossfeed * 0.34;
            let direct = 1. - self.cur_crossfeed * 0.16;
            frame[0] = l * direct + self.crossfeed_lp[1] * bleed;
            frame[1] = r * direct + self.crossfeed_lp[0] * bleed;
        }
        // Stereo balance (constant-power panning: -1 = full Left, 0 = Center, +1 = full Right).
        if frame.len() >= 2 && self.cur_balance.abs() > 0.0005 {
            let b = self.cur_balance.clamp(-1., 1.);
            if b < 0. {
                frame[1] *= (1. + b).max(0.).sqrt();
            } else {
                frame[0] *= (1. - b).max(0.).sqrt();
            }
        }
        // Procedural ambient soundscape layers (Rain, Brown, Pink, Vinyl Crackle).
        let ramp_amb = |cur: &mut f32, target: f32, r: f32| {
            let d = target - *cur;
            *cur = if d.abs() < 0.0005 { target } else { *cur + d * r };
        };
        ramp_amb(&mut self.cur_ambient.rain, self.target_ambient.rain, self.effect_ramp);
        ramp_amb(&mut self.cur_ambient.brown, self.target_ambient.brown, self.effect_ramp);
        ramp_amb(&mut self.cur_ambient.pink, self.target_ambient.pink, self.effect_ramp);
        ramp_amb(&mut self.cur_ambient.vinyl, self.target_ambient.vinyl, self.effect_ramp);
        if self.cur_ambient.any_active() {
            let fs = self.fs;
            let amb = self.cur_ambient;
            for (c, x) in frame.iter_mut().enumerate() {
                if let Some(synth) = self.ambient_synth.get_mut(c) {
                    *x += synth.sample(amb, fs);
                }
            }
        }
        if self.capture {
            self.shared.tap.push(frame);
        }
        for x in frame.iter_mut() {
            *x *= volume;
        }
    }

    /// Zero-latency intra-buffer look-ahead soft-knee limiter run after splice smoothing.
    pub(crate) fn limit_buffer(&mut self, buf: &mut [f32], channels: usize) {
        self.limiter.process_buffer(buf, channels);
    }

    /// Processes EQ, volume, and channel-linked soft-knee limiting on a single frame.
    #[cfg(test)]
    #[inline]
    pub(crate) fn frame(&mut self, frame: &mut [f32], volume: f32) {
        self.process_frame(frame, volume);
        self.limiter.apply_frame(frame, 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_curve_headroom_accounts_for_adjacent_bands() {
        let mut cfg = EqConfig::basic(true, [1., 4.5, 4.5, 2., 0.5, 0.]);
        cfg.preamp = None;
        for rate in [44100., 48000., 96000.] {
            let db = cfg.preamp_db(rate);
            assert!((-5.6..=-5.4).contains(&db), "{rate} Hz, {db} dB");
            let eq = Arc::new(EqShared::new());
            eq.configure(cfg);
            let mut out = EqRuntime::new(eq, rate, 1);
            let rms = sine_rms(rate, 394., &mut out, 24000);
            assert!((0.172..=0.177).contains(&rms), "{rms}");
            let mut response = [0.; 1];
            cfg.response_db(rate, &[394.], &mut response);
            let measured = 20. * (rms * std::f32::consts::SQRT_2 / 0.25).log10();
            assert!((response[0] - measured).abs() < 0.04);
        }
    }

    #[test]
    fn limiter_links_channels_and_recovers() {
        let eq = Arc::new(EqShared::new());
        eq.configure(EqConfig::basic(true, [0.; 6]));
        let mut rt = EqRuntime::new(eq, 48000., 2);
        // Feed a brief loud stereo burst so the smooth attack settles to steady gain reduction.
        let mut out = [0.; 2];
        for _ in 0..480 {
            out = [2., -0.8];
            rt.frame(&mut out, 1.);
            assert!(out[0].abs() <= 1.0 && out[1].abs() <= 1.0);
        }
        // Channels remain linked (same gain applied to both) and settled near LIMITER_CEILING.
        assert!((out[0] - LIMITER_CEILING).abs() < 0.01, "{out:?}");
        assert!((out[1] / out[0] + 0.4).abs() < 0.01, "{out:?}");
        // After sufficient silence, the limiter recovers fully to bit-transparent unity gain.
        for _ in 0..96000 {
            rt.frame(&mut [0., 0.], 1.);
        }
        let mut quiet = [0.5, -0.2];
        rt.frame(&mut quiet, 1.);
        assert_eq!(quiet, [0.5, -0.2]);
    }

    #[test]
    fn lookahead_limiter_prevents_bass_clipping_smoothly() {
        let eq = Arc::new(EqShared::new());
        let mut rt = EqRuntime::new(eq, 48000., 2);
        let mut max_out = 0f32;
        let mut prev = 0f32;
        let mut max_step = 0f32;
        // 60 Hz hot bass sine pushed +2 dB above full scale (amp 1.25), processed in 512-frame callbacks.
        let mut buf = vec![0f32; 512 * 2];
        for block in 0..96 {
            for i in 0..512 {
                let n = block * 512 + i;
                let s = 1.25 * (std::f32::consts::TAU * 60. * n as f32 / 48000.).sin();
                buf[i * 2] = s;
                buf[i * 2 + 1] = s;
            }
            rt.limit_buffer(&mut buf, 2);
            for i in 0..512 {
                let l = buf[i * 2];
                let r = buf[i * 2 + 1];
                assert_eq!(l, r);
                max_out = max_out.max(l.abs());
                if block > 1 {
                    max_step = max_step.max((l - prev).abs());
                }
                prev = l;
            }
        }
        assert!(max_out <= 0.99, "max_out {max_out} exceeded safe headroom");
        assert!(max_out > LIMITER_CEILING * 0.90, "limiter over-attenuated bass: {max_out}");
        assert!(max_step < 0.02, "unexpected discontinuity / clipping step: {max_step}");
    }

    #[test]
    fn live_changes_keep_stereo_aligned_and_bypass_recovers() {
        let eq = Arc::new(EqShared::new());
        let mut rt = EqRuntime::new(eq.clone(), 44100., 2);
        for n in 0..100000 {
            if n % 2048 == 0 && n < 30000 {
                let gain = if n % 4096 == 0 { 6. } else { -6. };
                eq.configure(EqConfig {
                    enabled: true,
                    gains: [gain; 12],
                    preamp: Some(6.),
                    effect: EqEffect::None,
                    ..Default::default()
                });
            }
            if n == 30000 {
                eq.configure(EqConfig::default());
            }
            if n % 128 == 0 {
                rt.begin_buffer();
            }
            let s = 0.8 * (n as f32 * 0.017).sin();
            let mut frame = [s, s];
            rt.frame(&mut frame, 1.);
            assert_eq!(frame[0], frame[1]);
            assert!(frame[0].abs() <= 1.);
            if n > 99000 {
                assert_eq!(s, frame[0]);
            }
        }
    }

    #[test]
    fn pitch_shifter_zero_is_bit_transparent() {
        let eq = Arc::new(EqShared::new());
        eq.configure(EqConfig {
            enabled: false,
            pitch_semitones: 0.,
            ..Default::default()
        });
        let mut rt = EqRuntime::new(eq, 48000., 2);
        for n in 0..2048 {
            let l = (n as f32 * 0.031).sin() * 0.5;
            let r = (n as f32 * 0.047).cos() * 0.4;
            let mut frame = [l, r];
            rt.frame(&mut frame, 1.);
            assert_eq!(frame, [l, r]);
        }
    }

    #[test]
    fn pitch_shifter_shifts_frequency_and_keeps_stereo_locked() {
        let fs = 48000.;
        let eq = Arc::new(EqShared::new());
        eq.configure(EqConfig {
            enabled: false,
            pitch_semitones: 12., // +1 octave -> 440 Hz becomes ~880 Hz
            ..Default::default()
        });
        let mut rt = EqRuntime::new(eq, fs, 2);
        let mut prev = 0f32;
        let mut crossings = 0u32;
        let warmup = 8192;
        let measure = 24000;
        for n in 0..(warmup + measure) {
            let s = 0.5 * (std::f32::consts::TAU * 440. * n as f32 / fs).sin();
            let mut frame = [s, s];
            rt.frame(&mut frame, 1.);
            assert_eq!(frame[0], frame[1], "stereo channels must stay phase-locked");
            assert!(frame[0].abs() <= 1.0);
            if n >= warmup && prev <= 0. && frame[0] > 0. {
                crossings += 1;
            }
            prev = frame[0];
        }
        let measured_hz = crossings as f32 * fs / measure as f32;
        assert!(
            (840.0..=920.0).contains(&measured_hz),
            "expected ~880 Hz at +12 st, got {measured_hz:.1} Hz"
        );
    }

    #[test]
    fn every_step_of_the_volume_is_heard_alike() {
        assert_eq!(perceptual_volume(0.), 0.);
        assert_eq!(perceptual_volume(1.), 1.);
        let db = |percent: i32| 20. * perceptual_volume(percent as f32 / 100.).log10();
        for percent in (15..=100).step_by(5) {
            assert!((db(percent) - db(percent - 5) - 2.5).abs() < 0.01, "{percent}%");
        }
        assert!((1..=100).all(|n| perceptual_volume(n as f32 / 100.) > perceptual_volume((n - 1) as f32 / 100.)));
        assert!(perceptual_volume(0.05) < 0.0025);
    }

    #[test]
    fn pro_adds_only_selected_filters_and_rejects_bad_gains() {
        let mut cfg = EqConfig::default();
        cfg.enabled = true;
        cfg.gains[9] = 6.;
        cfg.gains[2] = f32::NAN;
        let eq = Arc::new(EqShared::new());
        eq.configure(cfg);
        let mut rt = EqRuntime::new(eq, 48000., 2);
        assert_eq!(rt.count, 1);
        assert_eq!(rt.active[0], 9);
        let a = sine_rms(48000., 4800., &mut rt, 12000);
        let b = sine_rms(48000., 120., &mut rt, 12000);
        assert!(a / b > 1.95);
    }

    fn sine_rms(fs: f32, freq: f32, eq: &mut EqRuntime, samples: usize) -> f32 {
        let mut sum = 0f64;
        let mut count = 0usize;
        for n in 0..samples {
            let x = (std::f32::consts::TAU * freq * n as f32 / fs).sin() * 0.25;
            let y = eq.process(0, x);
            if n > samples / 2 {
                sum += (y as f64) * (y as f64);
                count += 1;
            }
        }
        (sum / count.max(1) as f64).sqrt() as f32
    }

    #[test]
    fn bypass_is_transparent() {
        let shared = Arc::new(EqShared::new());
        let mut rt = EqRuntime::new(shared, 48000., 2);
        rt.begin_buffer();
        for n in 0..1000 {
            let x = (n as f32 * 0.1).sin();
            let y = rt.process(0, x);
            assert!((x - y).abs() < 1e-6);
        }
    }

    #[test]
    fn peaking_band_boosts_mid_frequency_after_smoothing() {
        let shared = Arc::new(EqShared::new());
        let flat = sine_rms(
            48000.,
            1000.,
            &mut EqRuntime::new(Arc::clone(&shared), 48000., 2),
            48000,
        );
        shared.set(true, &[0., 0., 0., 6., 0., 0.]);
        let mut rt = EqRuntime::new(shared, 48000., 2);
        rt.begin_buffer();
        let boosted = sine_rms(48000., 1000., &mut rt, 96000);
        assert!(boosted > flat * 1.7, "flat={flat} boosted={boosted}");
    }

    #[test]
    fn disable_ramps_back_to_transparent() {
        let shared = Arc::new(EqShared::new());
        shared.set(true, &[6., 6., 6., 6., 6., 6.]);
        let mut rt = EqRuntime::new(Arc::clone(&shared), 48000., 2);
        rt.begin_buffer();
        shared.set(false, &[6., 6., 6., 6., 6., 6.]);
        rt.begin_buffer();
        let shaped = sine_rms(48000., 1000., &mut rt, 96000);
        let mut flat = EqRuntime::new(Arc::new(EqShared::new()), 48000., 2);
        flat.begin_buffer();
        let bypass = sine_rms(48000., 1000., &mut flat, 96000);
        assert!(
            (shaped - bypass).abs() < 0.002,
            "shaped={shaped} bypass={bypass}"
        );
    }

    #[test]
    fn underwater_muffles_highs_and_bypasses_smoothly() {
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::basic(true, [0.; 6]);
        cfg.preamp = Some(0.);
        cfg.effect = EqEffect::Underwater;
        eq.configure(cfg);
        let mut rt = EqRuntime::new(eq.clone(), 48000., 2);
        let low = sine_rms(48000., 180., &mut rt, 48000);
        let high = sine_rms(48000., 5000., &mut rt, 48000);
        assert!(low > 0.12, "low={low}");
        assert!(high < low * 0.15, "low={low} high={high}");

        let mut dry = cfg;
        dry.effect = EqEffect::None;
        eq.configure(dry);
        rt.begin_buffer();
        assert_eq!(rt.wanted_effect, EqEffect::None);
        assert_eq!(rt.active_effect, EqEffect::Underwater);
        assert!(rt.effect_mix > 0.5);
        for _ in 0..48000 {
            rt.process(0, 0.);
        }
        assert_eq!(rt.active_effect, EqEffect::None);
        assert!(rt.effect_mix < 0.001);
        let restored = sine_rms(48000., 5000., &mut rt, 48000);
        assert!(restored > 0.15, "restored={restored}");
    }

    #[test]
    fn underwater_wave_sweeps_cutoff() {
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::basic(true, [0.; 6]);
        cfg.preamp = Some(0.);
        cfg.effect = EqEffect::UnderwaterWave;
        eq.configure(cfg);
        let mut rt = EqRuntime::new(eq, 48000., 2);
        let before = rt.fx_coeffs[0].b1;
        for _ in 0..12000 {
            rt.process(0, 0.);
        }
        assert!((rt.fx_coeffs[0].b1 - before).abs() > 1e-5);
    }

    #[test]
    fn every_effect_is_bounded_and_audible() {
        let mut results = Vec::new();
        for effect in EqEffect::ALL {
            let eq = Arc::new(EqShared::new());
            let mut cfg = EqConfig::basic(true, [0.; 6]);
            cfg.preamp = Some(0.);
            cfg.effect = effect;
            eq.configure(cfg);
            let mut rt = EqRuntime::new(eq, 48000., 2);
            let mut diff = 0f64;
            let mut peak = 0f32;
            for n in 0..48000 {
                let x = (n as f32 * 0.07).sin() * 0.3;
                let mut frame = [x, -x * 0.5];
                rt.frame(&mut frame, 1.);
                assert!(frame[0].is_finite() && frame[1].is_finite());
                peak = peak.max(frame[0].abs()).max(frame[1].abs());
                if n > 24000 {
                    diff += (frame[0] - x).abs() as f64;
                }
            }
            assert!(peak <= 1.00001, "{effect:?} peak={peak}");
            results.push((effect, diff));
        }
        for (effect, diff) in results {
            if effect == EqEffect::None {
                assert!(diff < 0.1, "None diff={diff}");
            } else {
                assert!(diff > 0.5, "{effect:?} diff={diff}");
            }
        }
    }

    #[test]
    fn cut_reduces_its_band_and_others_are_less_affected() {
        let shared = Arc::new(EqShared::new());
        let flat_hi = sine_rms(
            48000.,
            6000.,
            &mut EqRuntime::new(Arc::clone(&shared), 48000., 2),
            48000,
        );
        shared.set(true, &[0., 0., 0., -6., 0., 0.]);
        let mut rt = EqRuntime::new(shared, 48000., 2);
        rt.begin_buffer();
        let cut = sine_rms(48000., 1000., &mut rt, 96000);
        let mut rt2 = EqRuntime::new(Arc::new(EqShared::new()), 48000., 2);
        let flat_mid = sine_rms(48000., 1000., &mut rt2, 48000);
        assert!(cut < flat_mid * 0.55, "cut={cut} flat={flat_mid}");
        let mut rt3 = EqRuntime::new(Arc::new(EqShared::new()), 48000., 2);
        assert!((flat_hi - sine_rms(48000., 6000., &mut rt3, 48000)).abs() < 0.02);
    }

    #[test]
    fn stereo_width_and_balance_shape_channels_smoothly() {
        // Mono downmix (width = 0.0) collapses L/R to identical mid signal.
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::default();
        cfg.stereo_width = 0.;
        eq.configure(cfg);
        let mut rt = EqRuntime::new(eq, 48000., 2);
        let mut frame = [0.6, -0.2];
        rt.frame(&mut frame, 1.);
        assert!((frame[0] - 0.2).abs() < 1e-5 && (frame[1] - 0.2).abs() < 1e-5, "{frame:?}");

        // Full left balance (-1.0) mutes right channel while keeping left intact.
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::default();
        cfg.balance = -1.;
        eq.configure(cfg);
        let mut rt = EqRuntime::new(eq, 48000., 2);
        let mut frame = [0.5, 0.5];
        rt.frame(&mut frame, 1.);
        assert!((frame[0] - 0.5).abs() < 1e-5 && frame[1].abs() < 1e-5, "{frame:?}");
    }

    #[test]
    fn karaoke_removes_center_vocals_while_preserving_bass() {
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::basic(true, [0.; 6]);
        cfg.preamp = Some(0.);
        cfg.effect = EqEffect::Karaoke;
        eq.configure(cfg);
        let fs = 48000f32;
        let mut rt = EqRuntime::new(eq, fs, 2);
        let mut mid_vocal_rms = 0f64;
        let mut bass_rms = 0f64;
        for n in 0..48000 {
            let v = (std::f32::consts::TAU * 1200. * n as f32 / fs).sin() * 0.3;
            let mut frame = [v, v];
            rt.frame(&mut frame, 1.);
            if n > 24000 {
                mid_vocal_rms += (frame[0] as f64).powi(2);
            }
        }
        for n in 0..48000 {
            let b = (std::f32::consts::TAU * 80. * n as f32 / fs).sin() * 0.3;
            let mut frame = [b, b];
            rt.frame(&mut frame, 1.);
            if n > 24000 {
                bass_rms += (frame[0] as f64).powi(2);
            }
        }
        let v_rms = (mid_vocal_rms / 24000.).sqrt();
        let b_rms = (bass_rms / 24000.).sqrt();
        assert!(v_rms < 0.02, "center vocal should be attenuated: {v_rms}");
        assert!(b_rms > 0.15, "center bass should be preserved: {b_rms}");
    }

    #[test]
    fn headphone_crossfeed_bleeds_warm_lows_across_channels() {
        let eq = Arc::new(EqShared::new());
        let mut cfg = EqConfig::default();
        cfg.crossfeed = 1.0;
        eq.configure(cfg);
        let fs = 48000f32;
        let mut rt = EqRuntime::new(eq, fs, 2);
        let mut right_rms = 0f64;
        for n in 0..24000 {
            // Hard-panned left 220 Hz tone; right channel starts silent.
            let s = (std::f32::consts::TAU * 220. * n as f32 / fs).sin() * 0.4;
            let mut frame = [s, 0.];
            rt.frame(&mut frame, 1.);
            assert!(frame[0].is_finite() && frame[1].is_finite());
            if n > 12000 {
                right_rms += (frame[1] as f64).powi(2);
            }
        }
        let bleed = (right_rms / 12000.).sqrt();
        assert!(bleed > 0.03 && bleed < 0.25, "unexpected crossfeed bleed: {bleed}");
    }

    #[test]
    fn procedural_ambient_layers_are_audible_stereo_and_bounded() {
        let layers = [
            AmbientLevels { rain: 0.7, ..Default::default() },
            AmbientLevels { brown: 0.7, ..Default::default() },
            AmbientLevels { pink: 0.7, ..Default::default() },
            AmbientLevels { vinyl: 0.7, ..Default::default() },
        ];
        for amb in layers {
            let eq = Arc::new(EqShared::new());
            let mut cfg = EqConfig::default();
            cfg.ambient = amb;
            eq.configure(cfg);
            let mut rt = EqRuntime::new(eq, 48000., 2);
            let mut energy = 0f64;
            let mut stereo_diff = 0f64;
            let mut peak = 0f32;
            for _ in 0..24000 {
                let mut frame = [0., 0.];
                rt.frame(&mut frame, 1.);
                assert!(frame[0].is_finite() && frame[1].is_finite());
                peak = peak.max(frame[0].abs()).max(frame[1].abs());
                energy += (frame[0] as f64).powi(2);
                stereo_diff += (frame[0] - frame[1]).abs() as f64;
            }
            assert!(peak <= 0.6, "ambient layer too loud: {amb:?} peak={peak}");
            assert!(energy > 0.1, "ambient layer silent: {amb:?} energy={energy}");
            assert!(stereo_diff > 1.0, "ambient layer not stereo decorrelated: {amb:?}");
        }
    }
}
