//! Built-in Pomodoro / Focus timer integrated with playback.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusPhase {
    #[default]
    Idle,
    Focus,
    Break,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusPreset {
    pub label: &'static str,
    pub focus_mins: u32,
    pub break_mins: u32,
}

pub const FOCUS_PRESETS: [FocusPreset; 3] = [
    FocusPreset { label: "25 / 5", focus_mins: 25, break_mins: 5 },
    FocusPreset { label: "50 / 10", focus_mins: 50, break_mins: 10 },
    FocusPreset { label: "15 / 3", focus_mins: 15, break_mins: 3 },
];

#[derive(Clone, Debug, Default)]
pub struct FocusState {
    pub phase: FocusPhase,
    pub focus_secs: u64,
    pub break_secs: u64,
    pub remaining_secs: u64,
    pub paused: bool,
    pub sessions_done: u32,
    last_tick: Option<Instant>,
}

/// Transition reported by [`FocusState::advance`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTransition {
    StartedBreak,
    StartedFocus,
}

impl FocusState {
    pub fn is_active(&self) -> bool {
        self.phase != FocusPhase::Idle
    }

    pub fn start(&mut self, focus_mins: u32, break_mins: u32, now: Instant) {
        self.focus_secs = u64::from(focus_mins.max(1)) * 60;
        self.break_secs = u64::from(break_mins.max(1)) * 60;
        self.phase = FocusPhase::Focus;
        self.remaining_secs = self.focus_secs;
        self.paused = false;
        self.last_tick = Some(now);
    }

    pub fn stop(&mut self) {
        self.phase = FocusPhase::Idle;
        self.remaining_secs = 0;
        self.paused = false;
        self.last_tick = None;
    }

    pub fn toggle_pause(&mut self, now: Instant) {
        if !self.is_active() {
            return;
        }
        self.paused ^= true;
        self.last_tick = (!self.paused).then_some(now);
    }

    pub fn skip_phase(&mut self, now: Instant) -> Option<FocusTransition> {
        match self.phase {
            FocusPhase::Idle => None,
            FocusPhase::Focus => {
                self.sessions_done = self.sessions_done.saturating_add(1);
                self.phase = FocusPhase::Break;
                self.remaining_secs = self.break_secs.max(60);
                self.paused = false;
                self.last_tick = Some(now);
                Some(FocusTransition::StartedBreak)
            }
            FocusPhase::Break => {
                self.phase = FocusPhase::Focus;
                self.remaining_secs = self.focus_secs.max(60);
                self.paused = false;
                self.last_tick = Some(now);
                Some(FocusTransition::StartedFocus)
            }
        }
    }

    pub fn advance(&mut self, now: Instant) -> Option<FocusTransition> {
        if !self.is_active() || self.paused {
            return None;
        }
        let Some(prev) = self.last_tick else {
            self.last_tick = Some(now);
            return None;
        };
        let elapsed = now.saturating_duration_since(prev).as_secs();
        if elapsed == 0 {
            return None;
        }
        self.last_tick = Some(prev + Duration::from_secs(elapsed));
        if elapsed < self.remaining_secs {
            self.remaining_secs -= elapsed;
            return None;
        }
        self.skip_phase(now)
    }

    pub fn clock_label(&self) -> String {
        let m = self.remaining_secs / 60;
        let s = self.remaining_secs % 60;
        format!("{m:02}:{s:02}")
    }
}

impl Desk {
    pub fn start_focus_timer(&mut self, ctx: &mut Context, focus_mins: u32, break_mins: u32) {
        self.v.focus.start(focus_mins, break_mins, Instant::now());
        ctx.toast(
            Some(Icon::Clock),
            format!("{} · {focus_mins} min", tr("Focus started")),
        );
        ctx.request_repaint();
    }

    pub fn stop_focus_timer(&mut self, ctx: &mut Context) {
        if self.v.focus.is_active() {
            self.v.focus.stop();
            ctx.toast(Some(Icon::Clock), tr("Focus timer stopped"));
            ctx.request_repaint();
        }
    }

    pub fn toggle_focus_timer(&mut self, ctx: &mut Context) {
        if !self.v.focus.is_active() {
            self.start_focus_timer(ctx, 25, 5);
        } else {
            self.v.focus.toggle_pause(Instant::now());
            ctx.toast(
                Some(Icon::Clock),
                if self.v.focus.paused { tr("Focus timer paused") } else { tr("Focus timer resumed") },
            );
            ctx.request_repaint();
        }
    }

    fn apply_focus_transition(&mut self, ctx: &mut Context, transition: FocusTransition) {
        match transition {
            FocusTransition::StartedBreak => {
                if self.extra.focus_pause_on_break && self.audio.is_playing() {
                    self.toggle();
                }
                ctx.toast(
                    Some(Icon::Clock),
                    format!(
                        "{} · {} ({})",
                        tr("Break time"),
                        self.v.focus.clock_label(),
                        self.v.focus.sessions_done
                    ),
                );
            }
            FocusTransition::StartedFocus => {
                if self.extra.focus_pause_on_break && !self.audio.is_playing() && self.audio.now_playing.is_some() {
                    self.toggle();
                }
                ctx.toast(
                    Some(Icon::Clock),
                    format!("{} · {}", tr("Focus started"), self.v.focus.clock_label()),
                );
            }
        }
    }

    pub fn tick_focus(&mut self, ctx: &mut Context) {
        if !self.v.focus.is_active() {
            return;
        }
        if let Some(tr_ev) = self.v.focus.advance(Instant::now()) {
            self.apply_focus_transition(ctx, tr_ev);
        }
        if !self.v.focus.paused {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    /// Compact floating top-center pill shown while a Pomodoro focus or break session is active.
    pub fn focus_pill(&mut self, ctx: &mut Context) {
        if !self.v.focus.is_active() {
            return;
        }
        let phase_label = match self.v.focus.phase {
            FocusPhase::Focus => tr("Focus"),
            FocusPhase::Break => tr("Break"),
            FocusPhase::Idle => return,
        };
        let suffix = if self.v.focus.paused { " ⏸" } else { "" };
        let label = format!("{phase_label} · {}{suffix}", self.v.focus.clock_label());
        let text_w = ctx.measure(&label, 12.5, Weight::Semibold).x;
        let pw = (text_w + 92.).clamp(150., 260.);
        let ph = 32.;
        let px = (ctx.screen.center().x - pw * 0.5).max(12.);
        let py = if self.v.expanded { 14. } else { 10. };
        let pill_rect = rect(px, py, pw, ph);
        let mut toggle_pause = false;
        let mut skip = false;
        let mut stop = false;
        Panel::new("focus-timer-pill", pill_rect)
            .order(Order::Popover)
            .padding(0.)
            .corner(16.)
            .show(ctx, |ui| {
                let a = ui.available();
                let tint = if self.v.focus.phase == FocusPhase::Break {
                    Color::hex(0x38bdf8)
                } else {
                    accent_color()
                };
                ui.painter().fill(a, Corner::Capsule, tint.fade(0.16));
                ui.painter().stroke(a, Corner::Capsule, 1., tint.fade(0.45));
                let main_w = (a.width() - 56.).max(60.);
                let (r, h) = hit(ui, "focus-pill-toggle", sub(a, 0., 0., main_w, a.height()), tr("Pause or resume focus timer"));
                ui.painter().icon(vec2(a.left() + 16., a.center().y), 14., Icon::Clock, tint.lerp(WHITE, h * 0.4));
                text(ui, sub(a, 30., 0., main_w - 30., a.height()), &label, 12.5, Weight::Semibold, text_color());
                if r.clicked() {
                    toggle_pause = true;
                } else if r.secondary_clicked {
                    stop = true;
                }
                if icon(ui, "focus-pill-skip", sub(a, a.width() - 54., 2., 26., 28.), Icon::Forward, tr("Next phase"), false) {
                    skip = true;
                }
                if icon(ui, "focus-pill-stop", sub(a, a.width() - 28., 2., 26., 28.), Icon::Close, tr("Stop focus timer"), false) {
                    stop = true;
                }
            });
        if toggle_pause {
            self.toggle_focus_timer(ctx);
        } else if skip {
            if let Some(ev) = self.v.focus.skip_phase(Instant::now()) {
                self.apply_focus_transition(ctx, ev);
            }
            ctx.request_repaint();
        } else if stop {
            self.stop_focus_timer(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_timer_transitions_pause_and_counts_sessions() {
        let t0 = Instant::now();
        let mut f = FocusState::default();
        assert!(!f.is_active());
        f.start(25, 5, t0);
        assert_eq!(f.phase, FocusPhase::Focus);
        assert_eq!(f.clock_label(), "25:00");

        // Advance 10 seconds.
        assert_eq!(f.advance(t0 + Duration::from_secs(10)), None);
        assert_eq!(f.clock_label(), "24:50");

        // Pausing freezes countdown.
        f.toggle_pause(t0 + Duration::from_secs(10));
        assert!(f.paused);
        assert_eq!(f.advance(t0 + Duration::from_secs(600)), None);
        assert_eq!(f.clock_label(), "24:50");

        // Resume and complete focus block -> enters Break and increments sessions_done.
        f.toggle_pause(t0 + Duration::from_secs(600));
        let ev = f.advance(t0 + Duration::from_secs(600 + 25 * 60));
        assert_eq!(ev, Some(FocusTransition::StartedBreak));
        assert_eq!(f.phase, FocusPhase::Break);
        assert_eq!(f.sessions_done, 1);
        assert_eq!(f.clock_label(), "05:00");

        // Completing break returns to Focus.
        let ev2 = f.skip_phase(t0 + Duration::from_secs(3000));
        assert_eq!(ev2, Some(FocusTransition::StartedFocus));
        assert_eq!(f.phase, FocusPhase::Focus);

        f.stop();
        assert!(!f.is_active());
    }
}
