//! Core network, Last.fm taste profiling, OrcaRouter/OpenAI-compatible LLM client,
//! structured JSON parsing, and Spotify catalog track matching for AI Playlist Studio.
use super::*;
use mystify_core::catalog::{load_search_page, SearchGroup};
use mystify_core::Pathfinder;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const ORCAROUTER_BASE_URL: &str = "https://api.orcarouter.ai/v1";
pub const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_ORCA_MODEL: &str = "orcarouter/free";
const LASTFM_API_URL: &str = "https://ws.audioscrobbler.com/2.0/";

pub const QUICK_MODELS: &[&str] = &[
    "orcarouter/free",
    "openai/gpt-4o-mini",
    "anthropic/claude-sonnet-4",
    "google/gemini-2.5-flash",
    "deepseek/deepseek-chat",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiProvider {
    #[default]
    OrcaRouter,
    OpenRouter,
    OpenAi,
    Custom,
}

impl AiProvider {
    pub const ALL: [Self; 4] = [
        Self::OrcaRouter,
        Self::OpenRouter,
        Self::OpenAi,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::OrcaRouter => "OrcaRouter",
            Self::OpenRouter => "OpenRouter",
            Self::OpenAi => "OpenAI",
            Self::Custom => "Custom",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OrcaRouter => ORCAROUTER_BASE_URL,
            Self::OpenRouter => OPENROUTER_BASE_URL,
            Self::OpenAi => OPENAI_BASE_URL,
            Self::Custom => ORCAROUTER_BASE_URL,
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::OrcaRouter => DEFAULT_ORCA_MODEL,
            Self::OpenRouter => "openrouter/free",
            Self::OpenAi => "gpt-4o-mini",
            Self::Custom => DEFAULT_ORCA_MODEL,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiscoveryMix {
    Familiar,
    #[default]
    Balanced,
    DeepCuts,
}

impl DiscoveryMix {
    pub const ALL: [Self; 3] = [Self::Familiar, Self::Balanced, Self::DeepCuts];

    pub fn label(self) -> &'static str {
        match self {
            Self::Familiar => "Familiar",
            Self::Balanced => "Balanced",
            Self::DeepCuts => "Deep cuts",
        }
    }

    pub fn prompt_hint(self) -> &'static str {
        match self {
            Self::Familiar => "Favor well-loved songs, familiar artists from the listener's history/Last.fm, and comforting staples (around 70% familiar / 30% discovery).",
            Self::Balanced => "Balance recognizable anchors with fresh discoveries and adjacent artists (around 50% familiar / 50% new).",
            Self::DeepCuts => "Prioritize lesser-known album tracks, underground gems, B-sides, and surprising discoveries over obvious Top 40 hits (around 80% discovery).",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnergyArc {
    #[default]
    Steady,
    BuildUp,
    PeakWindDown,
    Dynamic,
}

impl EnergyArc {
    pub const ALL: [Self; 4] = [
        Self::Steady,
        Self::BuildUp,
        Self::PeakWindDown,
        Self::Dynamic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Steady => "Steady",
            Self::BuildUp => "Build up",
            Self::PeakWindDown => "Peak & chill",
            Self::Dynamic => "Dynamic",
        }
    }

    pub fn prompt_hint(self) -> &'static str {
        match self {
            Self::Steady => "Keep a consistent mood and energy level from track 1 to the end.",
            Self::BuildUp => "Start mellow and atmospheric, gradually escalating tempo and intensity toward a high-energy finale.",
            Self::PeakWindDown => "Ease in gently, build to an energetic middle peak, then wind down softly for the closing tracks.",
            Self::Dynamic => "Alternate peaks and breathers like a thoughtful DJ set with smooth tonal transitions.",
        }
    }
}

/// Non-secret AI Playlist Studio preferences stored inside `Extras`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPlaylistPrefs {
    pub provider: AiProvider,
    pub base_url: String,
    pub model: String,
    pub lastfm_username: String,
    pub use_lastfm: bool,
    pub use_mystify_history: bool,
    pub ask_questions_first: bool,
    pub allow_explicit: bool,
    pub target_tracks: u8,
    pub discovery: DiscoveryMix,
    pub energy_arc: EnergyArc,
}

impl Default for AiPlaylistPrefs {
    fn default() -> Self {
        Self {
            provider: AiProvider::OrcaRouter,
            base_url: ORCAROUTER_BASE_URL.to_owned(),
            model: DEFAULT_ORCA_MODEL.to_owned(),
            lastfm_username: String::new(),
            use_lastfm: true,
            use_mystify_history: true,
            ask_questions_first: true,
            allow_explicit: true,
            target_tracks: 25,
            discovery: DiscoveryMix::Balanced,
            energy_arc: EnergyArc::Steady,
        }
    }
}

impl AiPlaylistPrefs {
    pub fn effective_base_url(&self) -> String {
        let trimmed = self.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            self.provider.default_base_url().to_owned()
        } else {
            trimmed.to_owned()
        }
    }

    pub fn effective_model(&self) -> String {
        let trimmed = self.model.trim();
        if trimmed.is_empty() {
            self.provider.default_model().to_owned()
        } else {
            trimmed.to_owned()
        }
    }
}

/// Private API keys stored separately from `extras.json` so crash reports and debug dumps
/// never include credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSecrets {
    pub ai_api_key: String,
    pub lastfm_api_key: String,
}

pub fn secrets_path() -> PathBuf {
    mystify_core::user_data::data_dir().join("ai_secrets.json")
}

pub fn load_secrets_from(path: &Path) -> AiSecrets {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_secrets_to(path: &Path, secrets: &AiSecrets) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(secrets)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_secrets() -> AiSecrets {
    if cfg!(test) {
        return AiSecrets::default();
    }
    load_secrets_from(&secrets_path())
}

pub fn save_secrets(secrets: &AiSecrets) {
    if cfg!(test) {
        return;
    }
    if let Err(e) = save_secrets_to(&secrets_path(), secrets) {
        eprintln!("ai secrets save failed: {e}");
    }
}

/// Taste snapshot pulled from Last.fm API 2.0.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LastFmProfile {
    pub username: String,
    pub top_artists: Vec<String>,
    pub recent_artists: Vec<String>,
    pub top_tracks: Vec<(String, String)>,
    pub loved_tracks: Vec<(String, String)>,
    pub recent_tracks: Vec<(String, String)>,
    pub similar_artists: Vec<String>,
}

impl LastFmProfile {
    pub fn is_empty(&self) -> bool {
        self.top_artists.is_empty()
            && self.top_tracks.is_empty()
            && self.loved_tracks.is_empty()
            && self.recent_tracks.is_empty()
    }

    pub fn summary_line(&self) -> String {
        format!(
            "@{} · {} top artists, {} loved, {} recent, {} similar",
            self.username,
            self.top_artists.len(),
            self.loved_tracks.len(),
            self.recent_tracks.len(),
            self.similar_artists.len(),
        )
    }

    pub fn to_prompt_context(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = format!("Last.fm profile for user '{}':\n", self.username);
        if !self.top_artists.is_empty() {
            out.push_str(&format!("- All-time top artists: {}\n", self.top_artists.join(", ")));
        }
        if !self.recent_artists.is_empty() {
            out.push_str(&format!("- Last 30 days top artists: {}\n", self.recent_artists.join(", ")));
        }
        if !self.top_tracks.is_empty() {
            let items: Vec<String> = self
                .top_tracks
                .iter()
                .take(12)
                .map(|(t, a)| format!("{a} - {t}"))
                .collect();
            out.push_str(&format!("- Top tracks: {}\n", items.join("; ")));
        }
        if !self.loved_tracks.is_empty() {
            let items: Vec<String> = self
                .loved_tracks
                .iter()
                .take(10)
                .map(|(t, a)| format!("{a} - {t}"))
                .collect();
            out.push_str(&format!("- Loved tracks: {}\n", items.join("; ")));
        }
        if !self.recent_tracks.is_empty() {
            let items: Vec<String> = self
                .recent_tracks
                .iter()
                .take(10)
                .map(|(t, a)| format!("{a} - {t}"))
                .collect();
            out.push_str(&format!("- Recently scrobbled: {}\n", items.join("; ")));
        }
        if !self.similar_artists.is_empty() {
            out.push_str(&format!(
                "- Last.fm similar artists to explore: {}\n",
                self.similar_artists.join(", ")
            ));
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClarifyingQuestion {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
    #[serde(skip)]
    pub selected_option: Option<usize>,
    #[serde(skip)]
    pub custom_answer: String,
}

impl ClarifyingQuestion {
    pub fn answer_text(&self) -> Option<String> {
        let custom = self.custom_answer.trim();
        let chosen = self
            .selected_option
            .and_then(|i| self.options.get(i))
            .map(String::as_str);
        match (chosen, custom.is_empty()) {
            (Some(opt), false) => Some(format!("{opt} ({custom})")),
            (Some(opt), true) => Some(opt.to_owned()),
            (None, false) => Some(custom.to_owned()),
            (None, true) => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct InterviewReply {
    pub summary: String,
    pub questions: Vec<ClarifyingQuestion>,
    pub raw_assistant_message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SuggestedTrack {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct DraftTrack {
    pub suggested: SuggestedTrack,
    pub matched: Option<Track>,
    pub included: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DraftPlaylist {
    pub title: String,
    pub description: String,
    pub curator_note: String,
    pub tracks: Vec<DraftTrack>,
    pub raw_assistant_message: String,
}

impl DraftPlaylist {
    pub fn matched_included_tracks(&self) -> Vec<Track> {
        self.tracks
            .iter()
            .filter(|t| t.included)
            .filter_map(|t| t.matched.clone())
            .collect()
    }

    pub fn matched_count(&self) -> usize {
        self.tracks.iter().filter(|t| t.matched.is_some()).count()
    }

    pub fn total_duration_ms(&self) -> u64 {
        self.tracks
            .iter()
            .filter(|t| t.included)
            .filter_map(|t| t.matched.as_ref().map(|m| m.duration_ms))
            .sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

/// Normalizes base URL + endpoint path for OpenAI-compatible gateways (OrcaRouter, OpenRouter, OpenAI, Ollama).
pub fn endpoint_url(base_url: &str, suffix: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let suffix = suffix.trim_start_matches('/');
    if base.ends_with("/chat/completions") && suffix == "chat/completions" {
        return base.to_owned();
    }
    if base.ends_with("/chat/completions") {
        let root = base.trim_end_matches("/chat/completions");
        return format!("{root}/{suffix}");
    }
    format!("{base}/{suffix}")
}

fn http_client() -> Result<reqwest::Client, String> {
    mystify_core::proxy::client_builder()
        .timeout(Duration::from_secs(75))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

/// Strips `<think>...</think>` reasoning blocks and markdown code fences, then slices out the
/// outermost JSON object so models that wrap output in prose or reasoning still parse cleanly.
pub fn extract_json_block(raw: &str) -> Option<String> {
    let mut text = raw.trim().to_owned();
    while let Some(start) = text.find("<think>") {
        if let Some(end_rel) = text[start..].find("</think>") {
            let end = start + end_rel + "</think>".len();
            text.replace_range(start..end, "");
        } else {
            break;
        }
    }
    let trimmed = text.trim();
    if let Some(start) = trimmed.find('{') {
        let mut depth = 0i32;
        let mut in_str = false;
        let mut escaped = false;
        for (idx, ch) in trimmed[start..].char_indices() {
            if in_str {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_str = false;
                }
                continue;
            }
            match ch {
                '"' => in_str = true,
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(trimmed[start..=start + idx].to_owned());
                    }
                }
                _ => {}
            }
        }
    }
    None
}

pub fn parse_interview_response(raw: &str) -> Result<InterviewReply, String> {
    let json_str = extract_json_block(raw)
        .ok_or_else(|| "Model reply did not contain valid JSON. Try another model or generate directly.".to_owned())?;
    let val: Value = serde_json::from_str(&json_str)
        .map_err(|e| format!("Couldn't parse AI questions JSON: {e}"))?;
    let summary = val
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("A few quick questions to dial in the exact vibe:")
        .trim()
        .to_owned();
    let arr = val
        .get("questions")
        .and_then(Value::as_array)
        .ok_or_else(|| "AI response had no questions list.".to_owned())?;
    let mut questions = Vec::new();
    for (idx, item) in arr.iter().take(5).enumerate() {
        let q = item
            .get("question")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(question) = q else { continue };
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("q{}", idx + 1));
        let options = item
            .get("options")
            .and_then(Value::as_array)
            .map(|opts| {
                opts.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(5)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        questions.push(ClarifyingQuestion {
            id,
            question: question.to_owned(),
            options,
            selected_option: None,
            custom_answer: String::new(),
        });
    }
    if questions.is_empty() {
        return Err("AI returned an empty question list.".to_owned());
    }
    Ok(InterviewReply {
        summary,
        questions,
        raw_assistant_message: raw.to_owned(),
    })
}

pub fn parse_playlist_response(raw: &str) -> Result<(String, String, String, Vec<SuggestedTrack>), String> {
    let json_str = extract_json_block(raw)
        .ok_or_else(|| "Model reply did not contain valid playlist JSON.".to_owned())?;
    let val: Value = serde_json::from_str(&json_str)
        .map_err(|e| format!("Couldn't parse AI playlist JSON: {e}"))?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("AI Curated Mix")
        .to_owned();
    let description = val
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let curator_note = val
        .get("curator_note")
        .or_else(|| val.get("notes"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let arr = val
        .get("tracks")
        .and_then(Value::as_array)
        .ok_or_else(|| "AI response had no tracks array.".to_owned())?;
    let mut seen = HashSet::new();
    let mut tracks = Vec::new();
    for item in arr {
        let t = item
            .get("title")
            .or_else(|| item.get("track"))
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let a = item
            .get("artist")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if t.is_empty() || a.is_empty() {
            continue;
        }
        let dedup_key = format!("{}|{}", normalize_token(a), normalize_token(t));
        if !seen.insert(dedup_key) {
            continue;
        }
        let reason = item
            .get("reason")
            .or_else(|| item.get("note"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        tracks.push(SuggestedTrack {
            title: t.to_owned(),
            artist: a.to_owned(),
            reason,
        });
    }
    if tracks.is_empty() {
        return Err("AI returned 0 valid tracks.".to_owned());
    }
    Ok((title, description, curator_note, tracks))
}

/// Fetches available model IDs from `GET <base_url>/models` (works on OrcaRouter, OpenRouter, OpenAI, Ollama).
pub async fn fetch_models(base_url: &str, api_key: &str) -> Result<Vec<String>, String> {
    if api_key.trim().is_empty() {
        return Err("Enter your OrcaRouter / AI API key first.".to_owned());
    }
    let client = http_client()?;
    let url = endpoint_url(base_url, "models");
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .header("HTTP-Referer", "https://github.com/tonio-sleep/mystify")
        .header("X-Title", "Mystify")
        .send()
        .await
        .map_err(|e| format!("Network error connecting to {url}: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Couldn't read models response: {e}"))?;
    if !status.is_success() {
        return Err(format!("API returned HTTP {}: {}", status.as_u16(), short_error(&body)));
    }
    let val: Value = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid JSON from /models: {e}"))?;
    let mut ids: Vec<String> = val
        .get("data")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Calls `POST <base_url>/chat/completions` and returns the assistant message text.
pub async fn chat_completion(
    base_url: &str,
    api_key: &str,
    model: &str,
    messages: &[ChatMessage],
) -> Result<String, String> {
    if api_key.trim().is_empty() {
        return Err("Missing AI API key. Paste your OrcaRouter key in AI Setup above.".to_owned());
    }
    let client = http_client()?;
    let url = endpoint_url(base_url, "chat/completions");
    let payload = json!({
        "model": model.trim(),
        "messages": messages,
        "temperature": 0.75,
        "max_tokens": 3500
    });
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://github.com/tonio-sleep/mystify")
        .header("X-Title", "Mystify")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach AI gateway: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Couldn't read AI reply: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "AI gateway error (HTTP {}): {}",
            status.as_u16(),
            short_error(&body)
        ));
    }
    let val: Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid AI response JSON: {e}"))?;
    let content = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "AI gateway returned no message content.".to_owned())?;
    Ok(content)
}

fn short_error(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v
            .get("error")
            .and_then(|e| e.get("message").or(Some(e)))
            .and_then(Value::as_str)
        {
            return msg.chars().take(180).collect();
        }
        if let Some(msg) = v.get("message").and_then(Value::as_str) {
            return msg.chars().take(180).collect();
        }
    }
    body.trim().chars().take(180).collect()
}

// ----- Last.fm 2.0 taste & similarity integration -----

async fn lastfm_call(
    client: &reqwest::Client,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let url = reqwest::Url::parse_with_params(LASTFM_API_URL, params)
        .map_err(|e| format!("Bad Last.fm URL: {e}"))?;
    let resp = client
        .get(url)
        .header("User-Agent", concat!("Mystify/", env!("CARGO_PKG_VERSION")))
        .send()
        .await
        .map_err(|e| format!("Last.fm request failed: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Last.fm read error: {e}"))?;
    let val: Value = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid Last.fm JSON (HTTP {}): {e}", status.as_u16()))?;
    if let Some(msg) = val.get("message").and_then(Value::as_str) {
        if val.get("error").is_some() {
            return Err(format!("Last.fm: {msg}"));
        }
    }
    if !status.is_success() {
        return Err(format!("Last.fm HTTP {}", status.as_u16()));
    }
    Ok(val)
}

pub fn parse_lastfm_artists(val: &Value, root: &str, item: &str) -> Vec<String> {
    val.get(root)
        .and_then(|r| r.get(item))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| e.get("name").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_lastfm_tracks(val: &Value, root: &str, item: &str) -> Vec<(String, String)> {
    val.get(root)
        .and_then(|r| r.get(item))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let title = e.get("name").and_then(Value::as_str)?.trim();
                    let artist = e
                        .get("artist")
                        .and_then(|a| {
                            a.get("name")
                                .or_else(|| a.get("#text"))
                                .and_then(Value::as_str)
                                .or_else(|| a.as_str())
                        })?
                        .trim();
                    (!title.is_empty() && !artist.is_empty())
                        .then(|| (title.to_owned(), artist.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Fetches a listener's Last.fm top artists, recent artists, top tracks, loved tracks, recent
/// scrobbles, and similar-artist graph via the official Last.fm API 2.0.
pub async fn fetch_lastfm_profile(
    username: &str,
    api_key: &str,
) -> Result<LastFmProfile, String> {
    let user = username.trim();
    if user.is_empty() {
        return Err("Enter your Last.fm username first.".to_owned());
    }
    let key = api_key.trim();
    if key.is_empty() {
        return Err(
            "Enter a free Last.fm API key (from last.fm/api/account/create) to search your Last.fm profile."
                .to_owned(),
        );
    }
    let client = http_client()?;
    let p_top_a = [
        ("method", "user.gettopartists"),
        ("user", user),
        ("api_key", key),
        ("period", "overall"),
        ("limit", "18"),
        ("format", "json"),
    ];
    let p_recent_a = [
        ("method", "user.gettopartists"),
        ("user", user),
        ("api_key", key),
        ("period", "1month"),
        ("limit", "12"),
        ("format", "json"),
    ];
    let p_top_t = [
        ("method", "user.gettoptracks"),
        ("user", user),
        ("api_key", key),
        ("period", "6month"),
        ("limit", "15"),
        ("format", "json"),
    ];
    let p_loved_t = [
        ("method", "user.getlovedtracks"),
        ("user", user),
        ("api_key", key),
        ("limit", "15"),
        ("format", "json"),
    ];
    let p_recent_t = [
        ("method", "user.getrecenttracks"),
        ("user", user),
        ("api_key", key),
        ("limit", "15"),
        ("format", "json"),
    ];
    let (top_a, recent_a, top_t, loved_t, recent_t) = tokio::join!(
        lastfm_call(&client, &p_top_a),
        lastfm_call(&client, &p_recent_a),
        lastfm_call(&client, &p_top_t),
        lastfm_call(&client, &p_loved_t),
        lastfm_call(&client, &p_recent_t),
    );

    let top_artists = parse_lastfm_artists(&top_a?, "topartists", "artist");
    let recent_artists = recent_a
        .ok()
        .map(|v| parse_lastfm_artists(&v, "topartists", "artist"))
        .unwrap_or_default();
    let top_tracks = top_t
        .ok()
        .map(|v| parse_lastfm_tracks(&v, "toptracks", "track"))
        .unwrap_or_default();
    let loved_tracks = loved_t
        .ok()
        .map(|v| parse_lastfm_tracks(&v, "lovedtracks", "track"))
        .unwrap_or_default();
    let recent_tracks = recent_t
        .ok()
        .map(|v| parse_lastfm_tracks(&v, "recenttracks", "track"))
        .unwrap_or_default();

    // Enrich with collaborative-filtering similar artists from the listener's top 3 seeds.
    let mut similar_artists = Vec::new();
    let mut seen: HashSet<String> = top_artists
        .iter()
        .chain(recent_artists.iter())
        .map(|a| a.to_lowercase())
        .collect();
    for seed in top_artists.iter().take(3) {
        if let Ok(v) = lastfm_call(
            &client,
            &[
                ("method", "artist.getsimilar"),
                ("artist", seed),
                ("api_key", key),
                ("limit", "8"),
                ("format", "json"),
            ],
        )
        .await
        {
            for name in parse_lastfm_artists(&v, "similarartists", "artist") {
                if seen.insert(name.to_lowercase()) {
                    similar_artists.push(name);
                    if similar_artists.len() >= 18 {
                        break;
                    }
                }
            }
        }
        if similar_artists.len() >= 18 {
            break;
        }
    }

    Ok(LastFmProfile {
        username: user.to_owned(),
        top_artists,
        recent_artists,
        top_tracks,
        loved_tracks,
        recent_tracks,
        similar_artists,
    })
}

// ----- Prompt builders -----

pub fn build_system_prompt(
    prefs: &AiPlaylistPrefs,
    lastfm: Option<&LastFmProfile>,
    mystify_history_summary: &str,
) -> String {
    let mut sys = String::from(
        "You are Mystify's expert AI music curator and DJ. You build cohesive, deeply researched Spotify playlists.\n\
        Rules:\n\
        - Recommend real, released songs that exist on Spotify. Never invent fake songs or fake collaborations.\n\
        - Always obey the exact JSON schema requested by the user turn. Output ONLY valid JSON (no markdown fences, no commentary outside JSON).\n",
    );
    sys.push_str(&format!(
        "- Target playlist size: {} tracks.\n- Discovery style: {}\n- Energy arc: {}\n- Explicit lyrics: {}.\n",
        prefs.target_tracks,
        prefs.discovery.prompt_hint(),
        prefs.energy_arc.prompt_hint(),
        if prefs.allow_explicit { "Allowed" } else { "Avoid explicit tracks; prefer clean versions or non-explicit songs" }
    ));
    if prefs.use_lastfm {
        if let Some(lf) = lastfm.filter(|l| !l.is_empty()) {
            sys.push('\n');
            sys.push_str(&lf.to_prompt_context());
        }
    }
    if prefs.use_mystify_history && !mystify_history_summary.trim().is_empty() {
        sys.push_str("\nListener's Mystify local listening profile:\n");
        sys.push_str(mystify_history_summary.trim());
        sys.push('\n');
    }
    sys
}

pub fn build_interview_user_prompt(prompt: &str) -> String {
    format!(
        "The user wants to create a playlist with this request:\n\"\"\"{}\"\"\"\n\n\
        Before generating the playlist, ask 3 or 4 focused, insightful clarifying questions to make the playlist unforgettable \
        (for example: era/decade, vocal vs instrumental balance, specific sub-genres/moods, artists to lean into or avoid, or context/activity). \
        If the listener has Last.fm or listening history in your context, reference it naturally when relevant.\n\
        Return ONLY valid JSON matching this schema:\n\
        {{\n\
          \"summary\": \"One short enthusiastic sentence acknowledging their vibe\",\n\
          \"questions\": [\n\
            {{\n\
              \"id\": \"q1\",\n\
              \"question\": \"Short clear question?\",\n\
              \"options\": [\"Short chip 1\", \"Short chip 2\", \"Short chip 3\", \"Short chip 4\"]\n\
            }}\n\
          ]\n\
        }}",
        prompt.trim()
    )
}

pub fn build_generate_user_prompt(
    prompt: &str,
    questions: &[ClarifyingQuestion],
    target_tracks: u8,
) -> String {
    let mut msg = format!(
        "Create a curated Spotify playlist of exactly {target_tracks} real tracks for this request:\n\"\"\"{}\"\"\"\n",
        prompt.trim()
    );
    let answered: Vec<String> = questions
        .iter()
        .filter_map(|q| q.answer_text().map(|a| format!("- {} -> {}", q.question, a)))
        .collect();
    if !answered.is_empty() {
        msg.push_str("\nUser's answers to your clarifying questions:\n");
        msg.push_str(&answered.join("\n"));
        msg.push('\n');
    }
    msg.push_str(
        "\nReturn ONLY valid JSON matching this schema:\n\
        {\n\
          \"title\": \"Evocative playlist title (max 60 chars)\",\n\
          \"description\": \"Short Spotify playlist description (max 180 chars)\",\n\
          \"curator_note\": \"2-3 sentences explaining the arc, mood, and taste connections\",\n\
          \"tracks\": [\n\
            {\"title\": \"Exact Track Title\", \"artist\": \"Primary Artist\", \"reason\": \"Short 6-12 word note on why it fits\"}\n\
          ]\n\
        }",
    );
    msg
}

pub fn build_refine_user_prompt(feedback: &str, target_tracks: u8) -> String {
    format!(
        "Refine the playlist based on this feedback:\n\"\"\"{}\"\"\"\n\
        Return the complete updated playlist (around {target_tracks} tracks unless the user requested a different count) as ONLY valid JSON with the same schema: \
        {{\"title\": \"...\", \"description\": \"...\", \"curator_note\": \"...\", \"tracks\": [{{\"title\": \"...\", \"artist\": \"...\", \"reason\": \"...\"}}]}}",
        feedback.trim()
    )
}

// ----- Fuzzy Spotify catalog matching -----

pub fn normalize_token(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut last_space = true;
    for ch in lower.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_owned()
}

fn strip_parens(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0u32;
    for ch in s.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn word_overlap(a: &str, b: &str) -> f32 {
    let wa: HashSet<&str> = a.split_whitespace().filter(|w| w.len() > 1).collect();
    let wb: HashSet<&str> = b.split_whitespace().filter(|w| w.len() > 1).collect();
    if wa.is_empty() || wb.is_empty() {
        return if a == b && !a.is_empty() { 1.0 } else { 0.0 };
    }
    let inter = wa.intersection(&wb).count() as f32;
    inter / (wa.len().max(wb.len()) as f32)
}

/// Scores how well a Spotify candidate track matches an AI-suggested `(title, artist)`.
pub fn score_track_match(suggested: &SuggestedTrack, cand: &Track, allow_explicit: bool) -> i32 {
    if !cand.playable || !cand.uri.starts_with("spotify:track:") {
        return -10_000;
    }
    let want_title = normalize_token(&strip_parens(&suggested.title));
    let want_artist = normalize_token(&suggested.artist);
    let got_title_full = normalize_token(&cand.title);
    let got_title = normalize_token(&strip_parens(&cand.title));
    let got_artist = normalize_token(&cand.artist_names);

    let mut score = 0i32;
    if got_title == want_title {
        score += 120;
    } else if got_title.contains(&want_title) || want_title.contains(&got_title) {
        score += 75;
    } else {
        score += (word_overlap(&want_title, &got_title) * 70.0) as i32;
    }

    if got_artist == want_artist {
        score += 100;
    } else if got_artist.contains(&want_artist) || want_artist.contains(&got_artist) {
        score += 75;
    } else {
        score += (word_overlap(&want_artist, &got_artist) * 65.0) as i32;
    }

    // Penalize unwanted karaoke/tribute/cover/sped-up versions unless explicitly requested.
    let want_lower = suggested.title.to_lowercase();
    for bad in ["karaoke", "tribute", "lullaby", "8-bit", "ringtone", "cover by"] {
        if got_title_full.contains(bad) && !want_lower.contains(bad) {
            score -= 110;
        }
    }
    if !allow_explicit && cand.explicit {
        score -= 90;
    }
    score
}

pub fn pick_best_spotify_match(
    suggested: &SuggestedTrack,
    candidates: &[Track],
    used_uris: &HashSet<String>,
    allow_explicit: bool,
) -> Option<Track> {
    candidates
        .iter()
        .filter(|t| !used_uris.contains(&t.uri))
        .map(|t| (score_track_match(suggested, t, allow_explicit), t))
        .filter(|(score, _)| *score >= 80)
        .max_by_key(|(score, _)| *score)
        .map(|(_, t)| t.clone())
}

/// Resolves a list of AI-suggested tracks against Spotify's live search catalog.
pub async fn resolve_tracks_on_spotify(
    api: &ApiClient,
    suggestions: Vec<SuggestedTrack>,
    allow_explicit: bool,
    mut on_progress: impl FnMut(usize, usize),
) -> Vec<DraftTrack> {
    let pf = Pathfinder::new(api.clone());
    let total = suggestions.len();
    let mut used_uris = HashSet::new();
    let mut out = Vec::with_capacity(total);
    for (idx, suggested) in suggestions.into_iter().enumerate() {
        let query = format!("{} {}", suggested.artist, suggested.title);
        let matched = match load_search_page(&pf, &query, SearchGroup::Tracks, 0).await {
            Ok(data) => pick_best_spotify_match(&suggested, &data.tracks, &used_uris, allow_explicit),
            Err(_) => None,
        };
        // Fallback retry with stripped parentheses if initial query missed.
        let matched = match matched {
            Some(t) => Some(t),
            None => {
                let fallback_q = format!("{} {}", suggested.artist, strip_parens(&suggested.title));
                if fallback_q != query {
                    load_search_page(&pf, &fallback_q, SearchGroup::Tracks, 0)
                        .await
                        .ok()
                        .and_then(|d| {
                            pick_best_spotify_match(&suggested, &d.tracks, &used_uris, allow_explicit)
                        })
                } else {
                    None
                }
            }
        };
        if let Some(ref t) = matched {
            used_uris.insert(t.uri.clone());
        }
        out.push(DraftTrack {
            included: matched.is_some(),
            suggested,
            matched,
        });
        on_progress(idx + 1, total);
    }
    out
}

/// Builds a concise, privacy-friendly summary of the listener's local Mystify history & favorites.
pub fn summarize_mystify_history(plays: &[(String, String)], liked: &[Track]) -> String {
    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let mut recent_titles: Vec<String> = Vec::new();
    for (title, artists) in plays.iter().take(120) {
        if !artists.is_empty() {
            *artist_counts.entry(artists.clone()).or_insert(0) += 1;
        }
        if recent_titles.len() < 10 && !title.is_empty() && !artists.is_empty() {
            let line = format!("{artists} - {title}");
            if !recent_titles.contains(&line) {
                recent_titles.push(line);
            }
        }
    }
    let mut top_artists: Vec<(String, usize)> = artist_counts.into_iter().collect();
    top_artists.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut out = String::new();
    if !top_artists.is_empty() {
        let list: Vec<String> = top_artists.into_iter().take(12).map(|(a, _)| a).collect();
        out.push_str(&format!("- Most played artists in Mystify: {}\n", list.join(", ")));
    }
    if !recent_titles.is_empty() {
        out.push_str(&format!("- Recently played in Mystify: {}\n", recent_titles.join("; ")));
    }
    if !liked.is_empty() {
        let list: Vec<String> = liked
            .iter()
            .take(12)
            .filter(|t| !t.title.is_empty() && !t.artist_names.is_empty())
            .map(|t| format!("{} - {}", t.artist_names, t.title))
            .collect();
        if !list.is_empty() {
            out.push_str(&format!("- Sample Liked Songs: {}\n", list.join("; ")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_prefs_target_orcarouter_and_roundtrip() {
        let prefs = AiPlaylistPrefs::default();
        assert_eq!(prefs.provider, AiProvider::OrcaRouter);
        assert_eq!(prefs.effective_base_url(), "https://api.orcarouter.ai/v1");
        assert_eq!(prefs.effective_model(), "orcarouter/free");
        assert_eq!(
            endpoint_url(&prefs.effective_base_url(), "chat/completions"),
            "https://api.orcarouter.ai/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("https://openrouter.ai/api/v1/", "models"),
            "https://openrouter.ai/api/v1/models"
        );
        let saved = serde_json::to_vec(&prefs).unwrap();
        let back: AiPlaylistPrefs = serde_json::from_slice(&saved).unwrap();
        assert_eq!(back, prefs);
    }

    #[test]
    fn extracts_and_parses_thinking_model_interview_and_playlist_json() {
        let interview_raw = "<think>Thinking about synthwave eras...</think>\n```json\n{\
            \"summary\": \"Love the midnight synthwave vibe!\",\
            \"questions\": [\
                {\"id\": \"era\", \"question\": \"Classic 80s or modern darksynth?\", \"options\": [\"80s classics\", \"Modern synthwave\", \"Mix of both\"]},\
                {\"id\": \"vocals\", \"question\": \"Vocals or instrumental?\", \"options\": [\"Vocal hooks\", \"Mostly instrumental\"]}\
            ]\n}\n```";
        let reply = parse_interview_response(interview_raw).unwrap();
        assert_eq!(reply.summary, "Love the midnight synthwave vibe!");
        assert_eq!(reply.questions.len(), 2);
        assert_eq!(reply.questions[0].options.len(), 3);

        let playlist_raw = "Here is your mix:\n{\"title\":\"Midnight Neon Drive\",\"description\":\"Moody synthwave\",\"curator_note\":\"Built to cruise.\",\"tracks\":[\
            {\"title\":\"Nightcall\",\"artist\":\"Kavinsky\",\"reason\":\"Iconic nocturnal opener\"},\
            {\"title\":\"Nightcall\",\"artist\":\"Kavinsky\",\"reason\":\"Duplicate should be dropped\"},\
            {\"title\":\"Sunset\",\"artist\":\"The Midnight\",\"reason\":\"Warm nostalgic sax chorus\"}\
        ]}";
        let (title, desc, note, tracks) = parse_playlist_response(playlist_raw).unwrap();
        assert_eq!(title, "Midnight Neon Drive");
        assert_eq!(desc, "Moody synthwave");
        assert_eq!(note, "Built to cruise.");
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "Nightcall");
        assert_eq!(tracks[1].artist, "The Midnight");
    }

    #[test]
    fn parses_lastfm_payloads_and_builds_prompt_context() {
        let top_artists = json!({"topartists": {"artist": [{"name": "Deftones"}, {"name": "Radiohead"}]}});
        let loved = json!({"lovedtracks": {"track": [{"name": "Weird Fishes", "artist": {"name": "Radiohead"}}]}});
        let recent = json!({"recenttracks": {"track": [{"name": "Sextape", "artist": {"#text": "Deftones"}}]}});
        let profile = LastFmProfile {
            username: "tonio".into(),
            top_artists: parse_lastfm_artists(&top_artists, "topartists", "artist"),
            recent_artists: vec!["Deftones".into()],
            top_tracks: vec![],
            loved_tracks: parse_lastfm_tracks(&loved, "lovedtracks", "track"),
            recent_tracks: parse_lastfm_tracks(&recent, "recenttracks", "track"),
            similar_artists: vec!["Loathe".into(), "Thom Yorke".into()],
        };
        assert_eq!(profile.top_artists, ["Deftones", "Radiohead"]);
        assert_eq!(profile.loved_tracks, [("Weird Fishes".into(), "Radiohead".into())]);
        assert_eq!(profile.recent_tracks, [("Sextape".into(), "Deftones".into())]);
        let ctx = profile.to_prompt_context();
        assert!(ctx.contains("Deftones"));
        assert!(ctx.contains("Loathe"));
        assert!(ctx.contains("Weird Fishes"));
    }

    #[test]
    fn spotify_matcher_prefers_real_track_over_karaoke_and_deduplicates() {
        let suggested = SuggestedTrack {
            title: "Nightcall".into(),
            artist: "Kavinsky".into(),
            reason: "Opener".into(),
        };
        let karaoke = Track {
            uri: "spotify:track:karaoke1".into(),
            title: "Nightcall (Karaoke Version)".into(),
            artist_names: "Karaoke Stars".into(),
            playable: true,
            ..Default::default()
        };
        let real = Track {
            uri: "spotify:track:real1".into(),
            title: "Nightcall".into(),
            artist_names: "Kavinsky".into(),
            playable: true,
            ..Default::default()
        };
        let used = HashSet::new();
        let best = pick_best_spotify_match(&suggested, &[karaoke, real.clone()], &used, true).unwrap();
        assert_eq!(best.uri, "spotify:track:real1");

        let mut used2 = HashSet::new();
        used2.insert("spotify:track:real1".into());
        assert!(pick_best_spotify_match(&suggested, &[real], &used2, true).is_none());
    }

    #[test]
    fn secrets_file_roundtrips_privately() {
        let dir = std::env::temp_dir().join(format!("mystify-ai-secrets-{}", std::process::id()));
        let path = dir.join("ai_secrets.json");
        let s = AiSecrets {
            ai_api_key: "orca_test_123".into(),
            lastfm_api_key: "lfm_test_456".into(),
        };
        save_secrets_to(&path, &s).unwrap();
        let back = load_secrets_from(&path);
        assert_eq!(back, s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
