//! Interactive AI Playlist Studio: OrcaRouter / OpenAI-compatible AI curator with
//! Last.fm taste integration, multi-turn clarifying questions, Spotify track matching,
//! live previewing/editing, and one-click Spotify playlist creation.
use super::*;

pub mod engine;
pub use engine::*;

const STARTER_PROMPTS: &[(&str, &str)] = &[
    (
        "Late night drive",
        "Moody late-night highway drive: atmospheric synthwave, dark R&B, and hypnotic indie electronics that flow seamlessly after midnight.",
    ),
    (
        "Cozy rainy study",
        "Warm, calm rainy afternoon focus playlist: soft lo-fi jazz, acoustic folk, and subtle ambient indie with no jarring drums.",
    ),
    (
        "Gym PR energy",
        "High-energy workout playlist that starts steady and builds into relentless heavy bass, phonk, alt-metal, and intense hip-hop.",
    ),
    (
        "Last.fm deep cuts",
        "Build a fresh discovery playlist inspired by my Last.fm and recent listening taste, focusing on hidden gems and album deep cuts I probably haven't heard yet.",
    ),
];

const TRACK_COUNT_OPTIONS: [u8; 4] = [15, 25, 40, 60];

#[derive(Default)]
pub struct AiPlaylistState {
    pub secrets_loaded: bool,
    pub secrets: AiSecrets,
    pub show_ai_key: bool,
    pub show_lfm_key: bool,
    pub setup_open: Option<bool>,

    pub prompt: String,
    pub refine_input: String,

    pub models_loading: bool,
    pub fetched_models: Vec<String>,
    pub model_status: Option<String>,

    pub lastfm_loading: bool,
    pub lastfm_profile: Option<LastFmProfile>,
    pub lastfm_error: Option<String>,

    pub req_seq: u64,
    pub busy_label: Option<String>,
    pub match_progress: Option<(usize, usize)>,
    pub error: Option<String>,

    pub conversation: Vec<ChatMessage>,
    pub interview: Option<InterviewReply>,
    pub draft: Option<DraftPlaylist>,
    pub saving: bool,
    pub last_saved_uri: Option<String>,
}

impl AiPlaylistState {
    pub fn ensure_secrets(&mut self) {
        if !self.secrets_loaded {
            self.secrets = load_secrets();
            self.secrets_loaded = true;
            if self.setup_open.is_none() {
                self.setup_open = Some(self.secrets.ai_api_key.trim().is_empty());
            }
        }
    }

    pub fn has_api_key(&self) -> bool {
        !self.secrets.ai_api_key.trim().is_empty()
    }
}

impl Desk {
    fn mystify_history_summary(&self) -> String {
        if !self.extra.ai_playlist.use_mystify_history {
            return String::new();
        }
        let pairs = self.v.listening.recent_taste_pairs(120);
        let liked = match self.pages.get(&Route::item(LIKED)).map(AsRef::as_ref) {
            Some(Page::List(list)) => list.tracks.as_slice(),
            _ => &[],
        };
        summarize_mystify_history(&pairs, liked)
    }

    fn ai_start_interview(&mut self, ctx: &mut Context) {
        self.v.ai.ensure_secrets();
        if self.v.ai.prompt.trim().is_empty() {
            self.v.ai.error = Some(tr("Describe the music or vibe you want first.").to_owned());
            return;
        }
        if !self.v.ai.has_api_key() {
            self.v.ai.setup_open = Some(true);
            self.v.ai.error = Some(
                tr("Add your OrcaRouter (or OpenAI-compatible) API key in Setup above to start.").to_owned(),
            );
            return;
        }
        self.v.ai.req_seq = self.v.ai.req_seq.wrapping_add(1).max(1);
        let req_id = self.v.ai.req_seq;
        let prompt = self.v.ai.prompt.clone();
        self.v.ai.error = None;
        self.v.ai.interview = None;
        self.v.ai.draft = None;
        self.v.ai.match_progress = None;
        self.v.ai.last_saved_uri = None;
        self.v.ai.conversation = vec![ChatMessage {
            role: "user".into(),
            content: build_interview_user_prompt(&prompt),
        }];
        self.v.ai.busy_label = Some(format!(
            "{} ({})…",
            tr("Analyzing your prompt & preparing questions"),
            self.extra.ai_playlist.effective_model()
        ));
        let history = self.mystify_history_summary();
        self.jobs.ai_interview(
            req_id,
            self.extra.ai_playlist.effective_base_url(),
            self.v.ai.secrets.ai_api_key.clone(),
            self.extra.ai_playlist.effective_model(),
            self.extra.ai_playlist.clone(),
            self.v.ai.lastfm_profile.clone(),
            self.v.ai.secrets.lastfm_api_key.clone(),
            history,
            prompt,
        );
        ctx.request_repaint();
    }

    fn ai_start_generate(&mut self, ctx: &mut Context, refine_feedback: Option<String>) {
        self.v.ai.ensure_secrets();
        if refine_feedback.is_none() && self.v.ai.prompt.trim().is_empty() {
            self.v.ai.error = Some(tr("Describe the music or vibe you want first.").to_owned());
            return;
        }
        if !self.v.ai.has_api_key() {
            self.v.ai.setup_open = Some(true);
            self.v.ai.error = Some(
                tr("Add your OrcaRouter (or OpenAI-compatible) API key in Setup above to start.").to_owned(),
            );
            return;
        }
        self.v.ai.req_seq = self.v.ai.req_seq.wrapping_add(1).max(1);
        let req_id = self.v.ai.req_seq;
        let next_turn = if let Some(ref fb) = refine_feedback {
            build_refine_user_prompt(fb, self.extra.ai_playlist.target_tracks)
        } else {
            let qs = self
                .v
                .ai
                .interview
                .as_ref()
                .map(|i| i.questions.as_slice())
                .unwrap_or(&[]);
            build_generate_user_prompt(&self.v.ai.prompt, qs, self.extra.ai_playlist.target_tracks)
        };
        let prior = if refine_feedback.is_some() || self.v.ai.interview.is_some() {
            self.v.ai.conversation.clone()
        } else {
            self.v.ai.conversation.clear();
            Vec::new()
        };
        self.v.ai.conversation.push(ChatMessage {
            role: "user".into(),
            content: next_turn.clone(),
        });
        self.v.ai.error = None;
        self.v.ai.match_progress = None;
        self.v.ai.last_saved_uri = None;
        self.v.ai.busy_label = Some(if refine_feedback.is_some() {
            tr("Refining your playlist with AI…").to_owned()
        } else {
            format!(
                "{} ({})…",
                tr("Curating tracks with AI"),
                self.extra.ai_playlist.effective_model()
            )
        });
        let history = self.mystify_history_summary();
        self.jobs.ai_generate_playlist(
            req_id,
            self.extra.ai_playlist.effective_base_url(),
            self.v.ai.secrets.ai_api_key.clone(),
            self.extra.ai_playlist.effective_model(),
            self.extra.ai_playlist.clone(),
            self.v.ai.lastfm_profile.clone(),
            self.v.ai.secrets.lastfm_api_key.clone(),
            history,
            prior,
            next_turn,
        );
        ctx.request_repaint();
    }

    fn ai_save_draft(&mut self, ctx: &mut Context) {
        let Some(draft) = self.v.ai.draft.as_ref() else {
            return;
        };
        let uris: Vec<String> = draft
            .matched_included_tracks()
            .into_iter()
            .map(|t| t.uri)
            .collect();
        if uris.is_empty() {
            ctx.toast(Some(Icon::Warning), tr("Select at least one matched track first"));
            return;
        }
        self.v.ai.req_seq = self.v.ai.req_seq.wrapping_add(1).max(1);
        let req_id = self.v.ai.req_seq;
        self.v.ai.saving = true;
        self.v.ai.error = None;
        self.jobs.ai_save_spotify_playlist(
            req_id,
            draft.title.clone(),
            draft.description.clone(),
            uris,
        );
        ctx.request_repaint();
    }

    // ----- Event handlers called from session/events.rs -----

    pub fn on_ai_models_fetched(&mut self, ctx: &mut Context, res: Result<Vec<String>, String>) {
        self.v.ai.models_loading = false;
        match res {
            Ok(models) => {
                let count = models.len();
                self.v.ai.fetched_models = models;
                self.v.ai.model_status = Some(format!(
                    "{} ({count} {})",
                    tr("Connected"),
                    tr("models available")
                ));
                ctx.toast(Some(Icon::Check), format!("{} · {count} models", self.extra.ai_playlist.provider.label()));
            }
            Err(err) => {
                self.v.ai.model_status = Some(err.clone());
                ctx.toast(Some(Icon::Warning), err);
            }
        }
        ctx.request_repaint();
    }

    pub fn on_ai_lastfm_loaded(&mut self, ctx: &mut Context, res: Result<LastFmProfile, String>) {
        self.v.ai.lastfm_loading = false;
        match res {
            Ok(profile) => {
                let summary = profile.summary_line();
                self.v.ai.lastfm_error = None;
                self.v.ai.lastfm_profile = Some(profile);
                ctx.toast(Some(Icon::Check), format!("Last.fm synced: {summary}"));
            }
            Err(err) => {
                self.v.ai.lastfm_error = Some(err.clone());
                ctx.toast(Some(Icon::Warning), err);
            }
        }
        ctx.request_repaint();
    }

    pub fn on_ai_interview_ready(
        &mut self,
        ctx: &mut Context,
        req_id: u64,
        res: Result<InterviewReply, String>,
    ) {
        if req_id != self.v.ai.req_seq {
            return;
        }
        self.v.ai.busy_label = None;
        match res {
            Ok(reply) => {
                self.v.ai.conversation.push(ChatMessage {
                    role: "assistant".into(),
                    content: reply.raw_assistant_message.clone(),
                });
                self.v.ai.interview = Some(reply);
                self.v.ai.error = None;
            }
            Err(err) => {
                self.v.ai.error = Some(err);
            }
        }
        ctx.request_repaint();
    }

    pub fn on_ai_match_progress(&mut self, ctx: &mut Context, req_id: u64, done: usize, total: usize) {
        if req_id != self.v.ai.req_seq {
            return;
        }
        self.v.ai.match_progress = Some((done, total));
        self.v.ai.busy_label = Some(format!(
            "{} ({done}/{total})…",
            tr("Matching tracks on Spotify")
        ));
        ctx.request_repaint();
    }

    pub fn on_ai_draft_ready(
        &mut self,
        ctx: &mut Context,
        req_id: u64,
        res: Result<DraftPlaylist, String>,
    ) {
        if req_id != self.v.ai.req_seq {
            return;
        }
        self.v.ai.busy_label = None;
        self.v.ai.match_progress = None;
        match res {
            Ok(draft) => {
                self.v.ai.conversation.push(ChatMessage {
                    role: "assistant".into(),
                    content: draft.raw_assistant_message.clone(),
                });
                let matched = draft.matched_count();
                let total = draft.tracks.len();
                self.v.ai.draft = Some(draft);
                self.v.ai.refine_input.clear();
                self.v.ai.error = None;
                ctx.toast(
                    Some(Icon::Sparkles),
                    format!("Playlist draft ready · {matched}/{total} matched on Spotify"),
                );
            }
            Err(err) => {
                self.v.ai.error = Some(err);
            }
        }
        ctx.request_repaint();
    }

    pub fn on_ai_playlist_saved(
        &mut self,
        ctx: &mut Context,
        req_id: u64,
        res: Result<(String, String, usize), String>,
    ) {
        if req_id != self.v.ai.req_seq {
            return;
        }
        self.v.ai.saving = false;
        match res {
            Ok((uri, title, count)) => {
                self.v.ai.last_saved_uri = Some(uri.clone());
                self.reload(Route::library());
                ctx.toast(
                    Some(Icon::Check),
                    format!("Created \"{title}\" ({count} tracks)"),
                );
                self.go(Route::item(&uri));
            }
            Err(err) => {
                self.v.ai.error = Some(err.clone());
                ctx.toast(Some(Icon::Warning), err);
            }
        }
        ctx.request_repaint();
    }

    // ----- Native GPU Page Renderer -----

    pub fn ai_playlist_page(&mut self, ui: &mut Ui) {
        self.v.ai.ensure_secrets();
        ui.spacing = 0.;

        // Page header with active gateway status pill and quick Setup toggle.
        let hdr = row(ui, 44.);
        let setup_open = self.v.ai.setup_open.unwrap_or(!self.v.ai.has_api_key());
        let setup_label = if self.v.ai.has_api_key() {
            if setup_open { tr("Hide setup") } else { tr("API & Last.fm") }
        } else {
            tr("Setup API Key")
        };
        let setup_w = (ui.ctx.measure(setup_label, 13., Weight::Semibold).x + 32.).clamp(112., 180.);
        ui.painter().icon(
            vec2(hdr.left() + 14., hdr.center().y),
            24.,
            Icon::Sparkles,
            accent_color(),
        );
        text(
            ui,
            sub(hdr, 34., 0., (hdr.width() - setup_w - 44.).max(80.), 44.),
            tr("AI Playlist Studio"),
            28.,
            Weight::Bold,
            WHITE,
        );
        if chip(
            ui,
            "ai-toggle-setup",
            sub(hdr, hdr.width() - setup_w, 6., setup_w, 32.),
            setup_label,
            13.,
            setup_open || !self.v.ai.has_api_key(),
        ) {
            self.v.ai.setup_open = Some(!setup_open);
        }

        let subline = row(ui, 22.);
        let lfm_badge = if let Some(ref p) = self.v.ai.lastfm_profile {
            format!(" · Last.fm: {}", p.summary_line())
        } else if !self.extra.ai_playlist.lastfm_username.trim().is_empty() {
            format!(" · Last.fm: @{}", self.extra.ai_playlist.lastfm_username.trim())
        } else {
            String::new()
        };
        let status_line = format!(
            "{} · {}{}",
            self.extra.ai_playlist.provider.label(),
            self.extra.ai_playlist.effective_model(),
            lfm_badge
        );
        text(ui, subline, &status_line, 13., Weight::Medium, MUTED);
        ui.space(14.);

        if setup_open {
            self.ai_setup_card(ui);
            ui.space(14.);
        }

        self.ai_composer_card(ui);

        if let Some(err) = self.v.ai.error.clone() {
            ui.space(12.);
            let a = row(ui, 42.);
            ui.painter().fill(a, 12., Color::hex(0xf87171).fade(0.16));
            ui.painter().stroke(a, 12., 1., Color::hex(0xf87171).fade(0.45));
            ui.painter().icon(vec2(a.left() + 20., a.center().y), 16., Icon::Warning, Color::hex(0xfca5a5));
            text(ui, sub(a, 38., 0., (a.width() - 48.).max(40.), 42.), &err, 13., Weight::Medium, WHITE);
        }

        if let Some(busy) = self.v.ai.busy_label.clone() {
            ui.space(14.);
            let a = row(ui, 52.);
            ui.painter().fill(a, 14., accent_color().fade(0.12));
            ui.painter().stroke(a, 14., 1., accent_color().fade(0.35));
            spinner(ui, vec2(a.left() + 24., a.center().y), 0.72);
            text(ui, sub(a, 46., 0., (a.width() - 56.).max(40.), 52.), &busy, 14., Weight::Semibold, WHITE);
            if let Some((done, total)) = self.v.ai.match_progress {
                if total > 0 {
                    let frac = (done as f32 / total as f32).clamp(0., 1.);
                    let bar = rect(a.left() + 12., a.bottom() - 5., (a.width() - 24.).max(10.), 3.);
                    ui.painter().fill(bar, Corner::Capsule, tone(0.12));
                    ui.painter().fill(
                        rect(bar.left(), bar.top(), bar.width() * frac, 3.),
                        Corner::Capsule,
                        accent_color(),
                    );
                }
            }
        }

        if self.v.ai.interview.is_some() {
            ui.space(14.);
            self.ai_interview_card(ui);
        }

        if self.v.ai.draft.is_some() {
            ui.space(14.);
            self.ai_draft_card(ui);
        }
        ui.space(28.);
    }

    fn ai_card(&mut self, ui: &mut Ui, id: &'static str, body: impl FnOnce(&mut Self, &mut Ui)) {
        let box_id = ui.make_id(("ai-card", id));
        let start = ui.next_pos();
        let w = ui.available_width();
        let prev_h: f32 = ui.ctx.get(box_id);
        if prev_h > 0. {
            let r = rect(start.x, start.y, w, prev_h);
            let mut p = ui.painter();
            p.fill(r, 16., tone(0.032));
            p.stroke(r, 16., 1., tone(0.10));
        }
        ui.padded(vec2(16., 14.), |ui| {
            let old = ui.spacing;
            ui.spacing = 8.;
            body(self, ui);
            ui.spacing = old;
        });
        let used_h = (ui.cursor.y - start.y).max(0.);
        if (used_h - prev_h).abs() > 0.5 {
            ui.ctx.set(box_id, used_h);
            ui.ctx.request_repaint();
        }
    }

    fn ai_setup_card(&mut self, ui: &mut Ui) {
        self.ai_card(ui, "setup", |this, ui| {
            let h = row(ui, 24.);
            text(ui, h, tr("AI Gateway (OrcaRouter / OpenAI-compatible) & Last.fm"), 15.5, Weight::Bold, WHITE);

            // Provider segmented selector
            let b = row(ui, 34.);
            let labels = AiProvider::ALL.map(|p| p.label());
            let mut idx = AiProvider::ALL
                .iter()
                .position(|&p| p == this.extra.ai_playlist.provider)
                .unwrap_or(0);
            if ui
                .in_rect("ai-provider", b, |ui| ui.add(Segmented::new(&mut idx, &labels).width(b.width())))
                .changed()
            {
                let next = AiProvider::ALL[idx];
                this.extra.ai_playlist.provider = next;
                if next != AiProvider::Custom {
                    this.extra.ai_playlist.base_url = next.default_base_url().to_owned();
                    this.extra.ai_playlist.model = next.default_model().to_owned();
                }
                this.save();
            }

            // AI API Key row (password-masked + show/hide + Test & Fetch Models)
            let kr = row(ui, 36.);
            let test_w = 136.;
            let eye_w = 34.;
            let key_w = (kr.width() - test_w - eye_w - 14.).max(120.);
            let r_key = ui.in_rect("ai-api-key", sub(kr, 0., 0., key_w, 36.), |ui| {
                let mut ed = TextEdit::new(&mut this.v.ai.secrets.ai_api_key)
                    .hint(tr("Paste OrcaRouter / AI API key (stored locally in ai_secrets.json)"))
                    .width(key_w);
                if !this.v.ai.show_ai_key {
                    ed = ed.password();
                }
                ui.add(ed)
            });
            this.v.editing |= r_key.focused;
            if r_key.changed() {
                save_secrets(&this.v.ai.secrets);
            }
            if icon(
                ui,
                "ai-key-eye",
                sub(kr, key_w + 6., 1., eye_w, 34.),
                Icon::Eye,
                tr("Show or hide API key"),
                this.v.ai.show_ai_key,
            ) {
                this.v.ai.show_ai_key ^= true;
            }
            let test_label = if this.v.ai.models_loading {
                tr("Checking…")
            } else {
                tr("Test & Models")
            };
            if pill(
                ui,
                "ai-test-btn",
                sub(kr, kr.width() - test_w, 1., test_w, 34.),
                test_label,
                Some(Icon::Check),
                false,
            ) && !this.v.ai.models_loading
            {
                this.v.ai.models_loading = true;
                this.jobs.ai_fetch_models(
                    this.extra.ai_playlist.effective_base_url(),
                    this.v.ai.secrets.ai_api_key.clone(),
                );
            }

            // Base URL + Model side by side
            let mr = row(ui, 36.);
            let half = ((mr.width() - 10.) * 0.5).max(120.);
            let r_url = ui.in_rect("ai-base-url", sub(mr, 0., 0., half, 36.), |ui| {
                ui.add(
                    TextEdit::new(&mut this.extra.ai_playlist.base_url)
                        .hint(ORCAROUTER_BASE_URL)
                        .width(half),
                )
            });
            this.v.editing |= r_url.focused;
            if r_url.changed() {
                this.save();
            }
            let r_mod = ui.in_rect("ai-model", sub(mr, half + 10., 0., mr.width() - half - 10., 36.), |ui| {
                ui.add(
                    TextEdit::new(&mut this.extra.ai_playlist.model)
                        .hint(DEFAULT_ORCA_MODEL)
                        .width(mr.width() - half - 10.),
                )
            });
            this.v.editing |= r_mod.focused;
            if r_mod.changed() {
                this.save();
            }

            // Quick model chips (plus top fetched models if any)
            let mut quick: Vec<String> = QUICK_MODELS.iter().map(|s| (*s).to_owned()).collect();
            for m in this.v.ai.fetched_models.iter().take(6) {
                if !quick.contains(m) {
                    quick.push(m.clone());
                }
            }
            let chip_row = row(ui, 30.);
            let mut cx = chip_row.left();
            for (i, slug) in quick.iter().enumerate() {
                let cw = (ui.ctx.measure(slug, 11.5, Weight::Medium).x + 20.).min(200.);
                if cx + cw > chip_row.right() {
                    break;
                }
                let active = this.extra.ai_playlist.model.trim() == slug;
                if chip(ui, ("ai-qmod", i), rect(cx, chip_row.top() + 1., cw, 28.), slug, 11.5, active) {
                    this.extra.ai_playlist.model = slug.clone();
                    this.save();
                }
                cx += cw + 6.;
            }

            if let Some(ref st) = this.v.ai.model_status {
                let sr = row(ui, 18.);
                text(ui, sr, st, 12., Weight::Regular, accent_color().lerp(WHITE, 0.35));
            }

            // Divider before Last.fm setup
            ui.space(4.);
            let sep = row(ui, 1.);
            ui.painter().fill(sep, 0., tone(0.08));
            ui.space(2.);

            let lh = row(ui, 22.);
            text(ui, lh, tr("Last.fm Taste Integration (Optional)"), 14., Weight::Semibold, WHITE);

            let lr = row(ui, 36.);
            let sync_w = 116.;
            let l_eye_w = 34.;
            let fields_w = (lr.width() - sync_w - l_eye_w - 20.).max(180.);
            let user_w = (fields_w * 0.42).max(90.);
            let lkey_w = (fields_w - user_w - 8.).max(90.);

            let r_lu = ui.in_rect("lfm-user", sub(lr, 0., 0., user_w, 36.), |ui| {
                ui.add(
                    TextEdit::new(&mut this.extra.ai_playlist.lastfm_username)
                        .hint(tr("Last.fm username"))
                        .width(user_w),
                )
            });
            this.v.editing |= r_lu.focused;
            if r_lu.changed() {
                this.v.ai.lastfm_profile = None;
                this.save();
            }

            let r_lk = ui.in_rect("lfm-key", sub(lr, user_w + 8., 0., lkey_w, 36.), |ui| {
                let mut ed = TextEdit::new(&mut this.v.ai.secrets.lastfm_api_key)
                    .hint(tr("Last.fm API key (free at last.fm/api)"))
                    .width(lkey_w);
                if !this.v.ai.show_lfm_key {
                    ed = ed.password();
                }
                ui.add(ed)
            });
            this.v.editing |= r_lk.focused;
            if r_lk.changed() {
                save_secrets(&this.v.ai.secrets);
            }

            if icon(
                ui,
                "lfm-key-eye",
                sub(lr, user_w + 8. + lkey_w + 6., 1., l_eye_w, 34.),
                Icon::Eye,
                tr("Show or hide Last.fm API key"),
                this.v.ai.show_lfm_key,
            ) {
                this.v.ai.show_lfm_key ^= true;
            }

            let sync_label = if this.v.ai.lastfm_loading {
                tr("Syncing…")
            } else {
                tr("Sync Last.fm")
            };
            if pill(
                ui,
                "lfm-sync-btn",
                sub(lr, lr.width() - sync_w, 1., sync_w, 34.),
                sync_label,
                Some(Icon::Repeat),
                false,
            ) && !this.v.ai.lastfm_loading
            {
                this.v.ai.lastfm_loading = true;
                this.v.ai.lastfm_error = None;
                this.jobs.ai_fetch_lastfm(
                    this.extra.ai_playlist.lastfm_username.clone(),
                    this.v.ai.secrets.lastfm_api_key.clone(),
                );
            }

            if let Some(ref prof) = this.v.ai.lastfm_profile {
                let pr = row(ui, 20.);
                text(ui, pr, &prof.summary_line(), 12.5, Weight::Medium, accent_color().lerp(WHITE, 0.35));
            } else if let Some(ref err) = this.v.ai.lastfm_error {
                let pr = row(ui, 20.);
                text(ui, pr, err, 12.5, Weight::Regular, Color::hex(0xfca5a5));
            }
        });
    }

    fn ai_composer_card(&mut self, ui: &mut Ui) {
        self.ai_card(ui, "composer", |this, ui| {
            let h = row(ui, 24.);
            text(ui, h, tr("What music are you in the mood for?"), 16., Weight::Bold, WHITE);

            // Multi-line prompt box
            let pw = ui.available_width();
            let pr = row(ui, 88.);
            let r_prompt = ui.in_rect("ai-prompt", pr, |ui| {
                ui.add(
                    TextEdit::new(&mut this.v.ai.prompt)
                        .hint(tr("Describe genres, artists, mood, era, tempo, activity, or tracks to build around…"))
                        .rows(3)
                        .width(pw),
                )
            });
            this.v.editing |= r_prompt.focused;

            // Quick starter prompt chips
            let sr = row(ui, 30.);
            let mut sx = sr.left();
            for (i, (label, full_prompt)) in STARTER_PROMPTS.iter().enumerate() {
                let sw = ui.ctx.measure(label, 12., Weight::Medium).x + 22.;
                if sx + sw > sr.right() {
                    break;
                }
                if chip(ui, ("ai-starter", i), rect(sx, sr.top() + 1., sw, 28.), label, 12., false) {
                    this.v.ai.prompt = (*full_prompt).to_owned();
                }
                sx += sw + 6.;
            }

            // Track count + Discovery + Energy Arc controls
            let tr_row = row(ui, 34.);
            let count_label = tr("Songs");
            text(ui, sub(tr_row, 0., 0., 54., 34.), count_label, 13., Weight::Semibold, MUTED);
            let mut cx = tr_row.left() + 56.;
            for &cnt in &TRACK_COUNT_OPTIONS {
                let lbl = cnt.to_string();
                let cw = 44.;
                if chip(
                    ui,
                    ("ai-cnt", cnt),
                    rect(cx, tr_row.top() + 2., cw, 30.),
                    &lbl,
                    12.5,
                    this.extra.ai_playlist.target_tracks == cnt,
                ) {
                    this.extra.ai_playlist.target_tracks = cnt;
                    this.save();
                }
                cx += cw + 6.;
            }
            let disc_x = (cx + 12.).min(tr_row.right() - 220.);
            let disc_w = (tr_row.right() - disc_x).max(0.);
            if disc_w >= 210. {
                let labels = DiscoveryMix::ALL.map(|d| tr(d.label()));
                let mut di = DiscoveryMix::ALL
                    .iter()
                    .position(|&d| d == this.extra.ai_playlist.discovery)
                    .unwrap_or(1);
                if ui
                    .in_rect("ai-discovery", rect(disc_x, tr_row.top(), disc_w, 34.), |ui| {
                        ui.add(Segmented::new(&mut di, &labels).width(disc_w))
                    })
                    .changed()
                {
                    this.extra.ai_playlist.discovery = DiscoveryMix::ALL[di];
                    this.save();
                }
            }

            let arc_row = row(ui, 34.);
            text(ui, sub(arc_row, 0., 0., 84., 34.), tr("Energy arc"), 13., Weight::Semibold, MUTED);
            let arc_labels = EnergyArc::ALL.map(|e| tr(e.label()));
            let mut ai_idx = EnergyArc::ALL
                .iter()
                .position(|&e| e == this.extra.ai_playlist.energy_arc)
                .unwrap_or(0);
            let arc_w = (arc_row.width() - 88.).max(180.);
            if ui
                .in_rect("ai-arc", sub(arc_row, 88., 0., arc_w, 34.), |ui| {
                    ui.add(Segmented::new(&mut ai_idx, &arc_labels).width(arc_w))
                })
                .changed()
            {
                this.extra.ai_playlist.energy_arc = EnergyArc::ALL[ai_idx];
                this.save();
            }

            // Feature toggle chips row
            let opt_row = row(ui, 32.);
            let mut ox = opt_row.left();
            let toggle_chips: [(&str, bool, u8); 4] = [
                ("Ask questions first", this.extra.ai_playlist.ask_questions_first, 0),
                ("Use Last.fm taste", this.extra.ai_playlist.use_lastfm, 1),
                ("Use Mystify history", this.extra.ai_playlist.use_mystify_history, 2),
                ("Allow explicit", this.extra.ai_playlist.allow_explicit, 3),
            ];
            for (lbl, on, id) in toggle_chips {
                let tw = ui.ctx.measure(tr(lbl), 12.5, Weight::Medium).x + 26.;
                if ox + tw > opt_row.right() {
                    break;
                }
                if chip(ui, ("ai-opt", id), rect(ox, opt_row.top() + 1., tw, 30.), tr(lbl), 12.5, on) {
                    match id {
                        0 => this.extra.ai_playlist.ask_questions_first ^= true,
                        1 => this.extra.ai_playlist.use_lastfm ^= true,
                        2 => this.extra.ai_playlist.use_mystify_history ^= true,
                        _ => this.extra.ai_playlist.allow_explicit ^= true,
                    }
                    this.save();
                }
                ox += tw + 8.;
            }

            // Primary action buttons
            ui.space(4.);
            let busy = this.v.ai.busy_label.is_some();
            let ar = row(ui, 40.);
            let primary_label = if this.extra.ai_playlist.ask_questions_first {
                tr("Ask Questions & Plan")
            } else {
                tr("Generate Playlist")
            };
            let p_w = (ui.ctx.measure(primary_label, 14., Weight::Semibold).x + 48.).clamp(170., 260.);
            if ui.add_enabled(!busy, |ui| {
                pill(ui, "ai-go-primary", sub(ar, 0., 1., p_w, 38.), primary_label, Some(Icon::Sparkles), true)
            }) {
                if this.extra.ai_playlist.ask_questions_first {
                    this.ai_start_interview(ui.ctx);
                } else {
                    this.ai_start_generate(ui.ctx, None);
                }
            }
            let mut next_x = p_w + 10.;
            if this.extra.ai_playlist.ask_questions_first {
                let skip_label = tr("Skip to Generate");
                let s_w = (ui.ctx.measure(skip_label, 13.5, Weight::Semibold).x + 36.).clamp(130., 190.);
                if next_x + s_w <= ar.width()
                    && ui.add_enabled(!busy, |ui| {
                        pill(ui, "ai-go-direct", sub(ar, next_x, 1., s_w, 38.), skip_label, Some(Icon::Flash), false)
                    })
                {
                    this.ai_start_generate(ui.ctx, None);
                }
                next_x += s_w + 10.;
            }
            if (this.v.ai.interview.is_some() || this.v.ai.draft.is_some()) && next_x + 86. <= ar.width() {
                if pill(ui, "ai-reset", sub(ar, next_x, 1., 86., 38.), tr("Reset"), None, false) {
                    this.v.ai.interview = None;
                    this.v.ai.draft = None;
                    this.v.ai.conversation.clear();
                    this.v.ai.error = None;
                    this.v.ai.last_saved_uri = None;
                }
            }
        });
    }

    fn ai_interview_card(&mut self, ui: &mut Ui) {
        let mut trigger_build = false;
        self.ai_card(ui, "interview", |this, ui| {
            let Some(interview) = this.v.ai.interview.as_mut() else {
                return;
            };
            let hdr = row(ui, 26.);
            text(ui, hdr, tr("AI Curator Questions"), 16., Weight::Bold, accent_color().lerp(WHITE, 0.3));
            if !interview.summary.is_empty() {
                let sr = row(ui, 22.);
                text(ui, sr, &interview.summary, 13.5, Weight::Regular, WHITE);
            }
            ui.space(4.);

            for (qi, q) in interview.questions.iter_mut().enumerate() {
                let qr = row(ui, 24.);
                text(ui, qr, &format!("{}. {}", qi + 1, q.question), 14., Weight::Semibold, WHITE);

                if !q.options.is_empty() {
                    let or = row(ui, 32.);
                    let mut ox = or.left();
                    for (oi, opt) in q.options.iter().enumerate() {
                        let ow = (ui.ctx.measure(opt, 12.5, Weight::Medium).x + 24.).min(or.width());
                        if ox + ow > or.right() && ox > or.left() {
                            break;
                        }
                        let selected = q.selected_option == Some(oi);
                        if chip(ui, ("ai-qopt", qi, oi), rect(ox, or.top() + 1., ow, 28.), opt, 12.5, selected) {
                            q.selected_option = if selected { None } else { Some(oi) };
                        }
                        ox += ow + 6.;
                    }
                }

                let ir = row(ui, 34.);
                let iw = ir.width();
                let resp = ui.in_rect(("ai-qcustom", qi), ir, |ui| {
                    ui.add(
                        TextEdit::new(&mut q.custom_answer)
                            .hint(tr("Optional custom answer or extra detail…"))
                            .width(iw),
                    )
                });
                this.v.editing |= resp.focused;
                ui.space(4.);
            }

            let busy = this.v.ai.busy_label.is_some();
            let br = row(ui, 40.);
            let build_label = tr("Build My Playlist");
            let bw = (ui.ctx.measure(build_label, 14., Weight::Semibold).x + 48.).clamp(170., 240.);
            if ui.add_enabled(!busy, |ui| {
                pill(ui, "ai-build-from-answers", sub(br, 0., 1., bw, 38.), build_label, Some(Icon::Sparkles), true)
            }) {
                trigger_build = true;
            }
        });
        if trigger_build {
            self.ai_start_generate(ui.ctx, None);
        }
    }

    fn ai_draft_card(&mut self, ui: &mut Ui) {
        let mut do_save = false;
        let mut do_play_all = false;
        let mut do_play_idx: Option<usize> = None;
        let mut do_queue = false;
        let mut do_export_m3u = false;
        let mut do_refine = false;
        let mut swap_rows: Option<(usize, usize)> = None;

        let mut draft = match self.v.ai.draft.take() {
            Some(d) => d,
            None => return,
        };
        self.ai_card(ui, "draft", |this, ui| {
            let busy = this.v.ai.busy_label.is_some();
            let saving = this.v.ai.saving;
            let matched_n = draft.matched_count();
            let total_n = draft.tracks.len();
            let included_n = draft.tracks.iter().filter(|t| t.included && t.matched.is_some()).count();
            let dur_str = format_duration_long(draft.total_duration_ms());

            let hdr = row(ui, 26.);
            text(ui, sub(hdr, 0., 0., hdr.width() * 0.55, 26.), tr("Curated Playlist Draft"), 16.5, Weight::Bold, WHITE);
            right(
                ui,
                sub(hdr, hdr.width() * 0.55, 0., hdr.width() * 0.45, 26.),
                &format!("{included_n}/{total_n} tracks · {matched_n} matched · {dur_str}"),
                12.5,
                Weight::Medium,
                accent_color().lerp(WHITE, 0.35),
            );

            // Editable title & description
            let tr_title = row(ui, 36.);
            let tw = tr_title.width();
            let r_t = ui.in_rect("ai-draft-title", tr_title, |ui| {
                ui.add(TextEdit::new(&mut draft.title).hint(tr("Playlist title")).width(tw))
            });
            this.v.editing |= r_t.focused;

            let tr_desc = row(ui, 36.);
            let r_d = ui.in_rect("ai-draft-desc", tr_desc, |ui| {
                ui.add(TextEdit::new(&mut draft.description).hint(tr("Playlist description")).width(tw))
            });
            this.v.editing |= r_d.focused;

            if !draft.curator_note.is_empty() {
                let note_l = ui.layout_text(&draft.curator_note, &TextStyle::new(13.).wrap((tw - 16.).max(80.)));
                let nr = row(ui, note_l.size.y + 14.);
                ui.painter().fill(nr, 10., tone(0.05));
                ui.painter().text(vec2(nr.left() + 10., nr.top() + 7.), &note_l, MUTED);
            }

            // Action toolbar: Create Spotify Playlist, Play Now, Queue, Export M3U8
            let act_r = row(ui, 40.);
            let save_label = if saving { tr("Saving to Spotify…") } else { tr("Create Spotify Playlist") };
            let save_w = (ui.ctx.measure(save_label, 13.5, Weight::Semibold).x + 44.).clamp(176., 240.);
            if ui.add_enabled(!saving && !busy && included_n > 0, |ui| {
                pill(ui, "ai-save-spotify", sub(act_r, 0., 1., save_w, 38.), save_label, Some(Icon::Plus), true)
            }) {
                do_save = true;
            }
            let mut ax = save_w + 8.;
            for (id, lbl, ic, w_btn, flag) in [
                ("ai-play-draft", tr("Play Now"), Icon::Play, 108., 0u8),
                ("ai-queue-draft", tr("Queue"), Icon::MusicQueue, 94., 1u8),
                ("ai-m3u-draft", tr("M3U8"), Icon::Download, 86., 2u8),
            ] {
                if ax + w_btn > act_r.width() {
                    break;
                }
                if ui.add_enabled(included_n > 0, |ui| {
                    pill(ui, id, sub(act_r, ax, 1., w_btn, 38.), lbl, Some(ic), false)
                }) {
                    match flag {
                        0 => do_play_all = true,
                        1 => do_queue = true,
                        _ => do_export_m3u = true,
                    }
                }
                ax += w_btn + 8.;
            }

            // Follow-up refinement bar
            let ref_r = row(ui, 36.);
            let ref_btn_w = 104.;
            let ref_in_w = (ref_r.width() - ref_btn_w - 8.).max(100.);
            let r_ref = ui.in_rect("ai-refine-in", sub(ref_r, 0., 0., ref_in_w, 36.), |ui| {
                ui.add(
                    TextEdit::new(&mut this.v.ai.refine_input)
                        .hint(tr("Refine playlist… e.g. \"more upbeat second half\" or \"swap mainstream tracks for deep cuts\""))
                        .width(ref_in_w),
                )
            });
            this.v.editing |= r_ref.focused;
            let enter_refine = r_ref.focused && ui.ctx.input.take_key(Key::Enter);
            if (pill(
                ui,
                "ai-refine-btn",
                sub(ref_r, ref_r.width() - ref_btn_w, 1., ref_btn_w, 34.),
                tr("Refine"),
                Some(Icon::Sparkles),
                false,
            ) || enter_refine)
                && !busy
                && !this.v.ai.refine_input.trim().is_empty()
            {
                do_refine = true;
            }

            ui.space(4.);
            let sep = row(ui, 1.);
            ui.painter().fill(sep, 0., tone(0.08));

            // Curated tracks list
            let len = draft.tracks.len();
            for idx in 0..len {
                let row_a = row(ui, 58.);
                let track_is_matched = draft.tracks[idx].matched.is_some();
                let included = draft.tracks[idx].included;
                let (r_bg, h) = hit(ui, ("ai-trk-row", idx), row_a, tr("Play track preview"));
                if h > 0.01 {
                    ui.painter().fill(row_a, 10., tone(0.06 * h));
                }
                let prev_op = ui.opacity;
                if !included || !track_is_matched {
                    ui.opacity *= 0.45;
                }

                // Index number
                text(ui, sub(row_a, 6., 0., 26., 58.), &format!("{}", idx + 1), 12.5, Weight::Medium, MUTED);

                // Cover art or music placeholder
                let art_r = sub(row_a, 34., 7., 44., 44.);
                if let Some(ref matched) = draft.tracks[idx].matched {
                    let art = matched.art.clone();
                    this.cover(ui, art_r, &art, false, Icon::Music);
                } else {
                    ui.painter().fill(art_r, 6., tone(0.08));
                    ui.painter().icon(art_r.center(), 18., Icon::Music, MUTED);
                }

                // Right-side controls: Move Up, Move Down, Include/Exclude toggle
                let ctrl_w = 104.;
                let dur_w = 48.;
                let text_x = 88.;
                let text_w = (row_a.width() - text_x - ctrl_w - dur_w - 8.).max(80.);

                let (title, artist, dur_txt) = if let Some(ref m) = draft.tracks[idx].matched {
                    (m.title.as_str(), m.artist_names.as_str(), format_ms(m.duration_ms))
                } else {
                    (
                        draft.tracks[idx].suggested.title.as_str(),
                        draft.tracks[idx].suggested.artist.as_str(),
                        "—".to_owned(),
                    )
                };
                text(ui, sub(row_a, text_x, 5., text_w, 20.), title, 14., Weight::Semibold, WHITE);
                let reason = &draft.tracks[idx].suggested.reason;
                let sub_txt = if !track_is_matched {
                    format!("{artist} · {}", tr("Not found on Spotify"))
                } else if reason.is_empty() {
                    artist.to_owned()
                } else {
                    format!("{artist} · {reason}")
                };
                text(ui, sub(row_a, text_x, 26., text_w, 24.), &sub_txt, 12., Weight::Regular, MUTED);
                right(ui, sub(row_a, row_a.width() - ctrl_w - dur_w, 0., dur_w, 58.), &dur_txt, 12., Weight::Regular, MUTED);
                ui.opacity = prev_op;

                let cx = row_a.width() - ctrl_w + 4.;
                if idx > 0
                    && icon(ui, ("ai-up", idx), sub(row_a, cx, 13., 30., 30.), Icon::ArrowUp, tr("Move up"), false)
                {
                    swap_rows = Some((idx, idx - 1));
                }
                if idx + 1 < len
                    && icon(ui, ("ai-dn", idx), sub(row_a, cx + 32., 13., 30., 30.), Icon::ArrowDown, tr("Move down"), false)
                {
                    swap_rows = Some((idx, idx + 1));
                }
                if track_is_matched
                    && icon(
                        ui,
                        ("ai-keep", idx),
                        sub(row_a, cx + 66., 13., 30., 30.),
                        if included { Icon::Check } else { Icon::Plus },
                        if included { tr("Remove from draft") } else { tr("Include in draft") },
                        included,
                    )
                {
                    draft.tracks[idx].included ^= true;
                } else if r_bg.clicked() && track_is_matched {
                    do_play_idx = Some(idx);
                }
            }
        });
        if let Some((a, b)) = swap_rows {
            draft.tracks.swap(a, b);
        }
        self.v.ai.draft = Some(draft);
        if do_save {
            self.ai_save_draft(ui.ctx);
        } else if do_refine {
            let fb = self.v.ai.refine_input.trim().to_owned();
            if !fb.is_empty() {
                self.ai_start_generate(ui.ctx, Some(fb));
            }
        } else if do_play_all || do_play_idx.is_some() {
            if let Some(draft) = self.v.ai.draft.as_ref() {
                let tracks = draft.matched_included_tracks();
                if !tracks.is_empty() {
                    let start_idx = do_play_idx
                        .and_then(|raw_i| draft.tracks.get(raw_i).and_then(|dt| dt.matched.as_ref()))
                        .and_then(|target| tracks.iter().position(|t| t.uri == target.uri))
                        .unwrap_or(0);
                    let title = draft.title.clone();
                    self.start(&title, "mystify:ai-draft", &tracks, start_idx);
                }
            }
        } else if do_queue {
            if let Some(draft) = self.v.ai.draft.as_ref() {
                let tracks = draft.matched_included_tracks();
                if !tracks.is_empty() {
                    self.queue_tracks_batch(ui.ctx, &tracks);
                }
            }
        } else if do_export_m3u {
            if let Some(draft) = self.v.ai.draft.as_ref() {
                let tracks = draft.matched_included_tracks();
                if !tracks.is_empty() {
                    let content = palette::format_tracklist_m3u(&draft.title, &tracks);
                    self.jobs.export_playlist_m3u(draft.title.clone(), content);
                }
            }
        }
    }
}
