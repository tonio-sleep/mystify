<div align="center">

<img src="assets/logo-256.png" width="96" alt="Mystify logo">

# Mystify

**A fast, native Spotify client for Windows — GPU-rendered in Rust with no Electron or Chromium.**

[![Latest release](https://img.shields.io/github/v/release/Angelydapeely56/Mystify?style=flat-square&color=b69aff&label=release)](https://github.com/Angelydapeely56/Mystify/releases/latest)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%2F%2011-3787e5?style=flat-square)](#getting-started)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?style=flat-square)](#build-from-source)
[![MIT license](https://img.shields.io/badge/license-MIT-48c6a9?style=flat-square)](LICENSE)
[![Sponsor on GitHub](https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?style=flat-square&logo=githubsponsors&logoColor=white)](https://github.com/sponsors/Livasky)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20Mystify-ff5e5b?style=flat-square&logo=ko-fi&logoColor=white)](https://ko-fi.com/livasky)

[**Download for Windows**](https://github.com/Angelydapeely56/Mystify/releases/latest) · [**Overview**](#about-mystify) · [**Features**](#core-features) · [**What's new**](#whats-new-in-092) · [**Customize & Build**](#customize--build) · [**Build from source**](#build-from-source)

</div>

<p align="center">
  <img src="docs/images/home.webp" alt="Mystify Home page in Liquid Glass layout">
</p>

## About Mystify

Mystify is an independent desktop client for your Spotify library and local music collection, written from the ground up in Rust. Instead of wrapping a web browser in Electron or Chromium, Mystify draws its interface directly on the GPU using a custom `wgpu` UI toolkit (`rust-glass`). That keeps startup quick, scrolling responsive, and memory and VRAM usage low — even while you leave it open all day alongside games or heavy creative apps.

Everything you expect from a daily music player lives in one native window: your playlists and local audio files, word-by-word synced lyrics, a 6/12-band equalizer with a live spectrum, Friend Activity, a followed-artist **What's New** feed, local listening stats, and casting to network speakers. You can pin your library beside an album, unpin it to auto-hide on hover, resize the side panel, switch between translucent **Liquid Glass** and the flat **Mystify** layout, or shrink down to a compact mini player while you work.

> [!CAUTION]
> **Security warning — never run PowerShell commands from strangers:** Automated malware bots on GitHub regularly reply to issues and pull requests pretending to be developers with fake PowerShell "installers" or "fixes". **Mystify has no PowerShell installer or setup script.** Only trust official downloads and replies from [@Angelydapeely56](https://github.com/Angelydapeely56) and [@Livasky](https://github.com/Livasky) on [GitHub Releases](https://github.com/Angelydapeely56/Mystify/releases).

---

## Getting Started

1. Download **`Mystify-*-Setup.exe`** (Windows installer) or **`Mystify-*-Portable.exe`** (standalone, no install required) from [GitHub Releases](https://github.com/Angelydapeely56/Mystify/releases/latest).
2. *(Optional)* Windows builds are currently unsigned. You can verify your download against **`SHA256SUMS.txt`** on the release page:
   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath '.\Mystify-0.9.2-Setup.exe'
   ```
3. Launch Mystify, sign in with your Spotify account, and pick **This computer** in **Devices** to play audio natively. *(Features like Lossless/FLAC audio require a compatible Spotify Premium plan.)*

> **Support development:** Mystify is free and open-source, and every feature stays free for everyone. If you use Mystify daily and want to help support development, you can sponsor on GitHub or leave a voluntary tip on Ko-fi:
>
> [![Sponsor on GitHub](https://img.shields.io/badge/Sponsor%20on-GitHub%20Sponsors-ea4aaa?style=for-the-badge&logo=githubsponsors&logoColor=white)](https://github.com/sponsors/Livasky) [![Support Mystify on Ko-fi](https://img.shields.io/badge/Support%20Mystify%20on-Ko--fi-ff5e5b?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/livasky)

---

## Core Features

### Native Performance & Offline Playback

- **Built directly on the GPU:** Written in Rust with `wgpu`, zero browser processes, fast cached startup, and hardware-accelerated layout and blur shaders.
- **Light on RAM and VRAM:** Large cached tracks stream from disk instead of sitting in memory, offscreen cover textures release automatically when minimized or sent to the system tray, and background repaints throttle down while the window is unfocused.
- **Automatic offline mode & downloads:** Mystify detects connectivity drops automatically and switches to your offline playlist downloads and local music files without needing a restart.
- **Full local music integration:** Scan local folders (MP3, FLAC, OGG, WAV, M4A), play them alongside Spotify tracks, drag them onto **Liked Songs**, and manage liked local tracks right inside your library.

---

### Layouts, Liquid Glass & Themes

Switch freely between **Liquid Glass** (frosted translucent surfaces, subtle moving album backgrounds, and optional **Desktop behind the glass** translucency) and the flat **Mystify** layout. In **Settings → Appearance**, you can tune **Glass blur** and **Glass opacity** sliders natively, turn on **Dynamic accent from cover art** so controls match the album playing, schedule automatic day/night themes, or browse built-in looks in the **Theme Gallery** (including light and dark presets).

<table>
  <tr>
    <td width="50%"><img src="docs/images/spotify.webp" alt="Flat Mystify layout"><br><sub><b>Flat Mystify layout</b> — clean panels, customizable accent colors, and full CSS/JS theming</sub></td>
    <td width="50%"><img src="docs/images/themes.webp" alt="Built-in Theme Gallery"><br><sub><b>Theme Gallery</b> — ready-made presets, copy/paste sharing, and live-reloading custom themes</sub></td>
  </tr>
</table>

---

### Audio Engine, Equalizer & Casting

Mystify uses its own Rust audio pipeline for gapless playback, loudness normalization, Lossless/FLAC streaming (Premium), and smart crossfade (up to 12 seconds, automatically avoiding overlaps between consecutive album tracks).

<p align="center">
  <img src="docs/images/equalizer.webp" alt="Mystify 6 and 12-band Equalizer with live FFT spectrum">
</p>

- **6-band & 12-band Equalizer:** Switch between Basic and Pro bands, load presets, apply sound effects, and watch the live FFT frequency spectrum from either **Settings → Audio** or directly inside **Full-Screen Mode** (`F11`) alongside an optional bottom-edge visualizer.
- **Per-device audio profiles:** Mystify remembers separate volume, normalization, and EQ settings for each output device (headphones, speakers, DACs), and can auto-pause when a device disconnects.
- **Smarter queue & shuffle:** Right-click Shuffle to pick **Random**, **Balanced** (spreads out artists), **Fresh** (prefers tracks you haven't heard recently), or **Smart shuffle**. Turn on **Keep queue when changing song** in **Settings → Audio → Everyday listening** to hold onto manually queued songs when switching playlists or tracks.
- **Multi-room & device casting:** Control Mystify remotely over **Spotify Connect**, or cast straight from the **Devices** picker to **Google Cast**, **Sonos** (with speaker groups and artwork), and **DLNA/UPnP** receivers on your local network.

---

### Synced Lyrics, Discovery & Listening Stats

Lyrics are fetched concurrently from Spotify, LyricsPlus, BiniLyrics, and an LRCLIB search fallback so more of your library has timing data. Word-by-word highlighting tracks lead lines alongside overlapping vocals and supporting backing vocals, with romanization for Japanese, Korean, and Chinese tracks and a per-song timing offset saved via the clock button (applied in the mini player too).

<table>
  <tr>
    <td width="50%"><img src="docs/images/lyrics.webp" alt="Word-by-word synced lyrics"><br><sub><b>Synced lyrics</b> — word-by-word highlighting, overlapping vocals, romanization, and per-song timing offset</sub></td>
    <td width="50%"><img src="docs/images/sections.webp" alt="Customizing Home page sections"><br><sub><b>Customizable Home</b> — reorder or hide shelves, filter Liked Songs by genre/mood chips, and browse What's New</sub></td>
  </tr>
</table>

- **What's New feed:** Click the sparkles button in the header to see recent albums, singles, and EPs from artists you follow, filtered by `All`, `Albums`, or `Singles & EPs`.
- **Quick discover & Friend Activity:** Sample new music quickly with **Quick discover** and follow what friends are listening to in the side panel.
- **Private local listening history:** Press `Ctrl+H` to inspect your play history and listening stats (up to 100,000 plays). History stays strictly on your machine in `%LOCALAPPDATA%\mystify\listening\` and can be paused or cleared anytime under **Settings → General**.

---

### Everyday Workflow & Shortcuts

Drag single songs or multi-selections onto sidebar playlists, **Liked Songs**, or the Queue; click a liked track's heart to add or remove it across multiple playlists at once; click any cover art to open a zoomable lightbox (up to 300% zoom with drag-to-pan); use **Play once** or **Snooze song** (1/7/30 days) from track menus; and rely on native multi-monitor DPI scaling and touchscreen support.

| Shortcut | Action | Shortcut | Action |
| --- | --- | --- | --- |
| `Ctrl+K` | Global search | `L` / `Q` | Toggle Lyrics / Queue panel |
| `Ctrl+F` | Filter inside playlist or Settings | `Ctrl+Shift+M` | Toggle compact mini player |
| `Ctrl+J` | Jump to currently playing track | `F11` | Toggle Full-Screen Mode |
| `Ctrl+H` | Listening history & stats | `Ctrl+Z` | Undo track removal (within 30 s) |
| `E` | Equalizer & Pitch Shifter | `B` / `Shift+B` | Save or jump track bookmark |
| `[` / `]` / `\` | Lower / raise / reset pitch | `V` | Cycle Full-Screen visualizer style |
| `Ctrl+Shift+P` | Command Palette (fuzzy launcher) | `Alt+P` | Start / pause Focus timer |
| `Ctrl+Shift+A` | AI Playlist Studio (OrcaRouter + Last.fm) | `Alt+Z` | Minimal View (calm layout) |

---

## Added Features

- **AI Playlist Studio (OrcaRouter + Last.fm · `Ctrl+Shift+A`):** Interactive AI playlist maker powered by **OrcaRouter** (`https://api.orcarouter.ai/v1`), OpenRouter, OpenAI, or any custom OpenAI-compatible router. Describe the music you want, optionally sync your **Last.fm** profile (top/recent/loved tracks + similar-artist graph) and local Mystify listening history, answer tailored clarifying questions with clickable chips, refine the draft over multi-turn chat, preview/reorder tracks matched live against Spotify's catalog, and create the playlist directly in your Spotify account with one click (API keys stay locally in a private `ai_secrets.json` file).
- **Minimal View (Calm, Distraction-Free Layout · `Alt+Z`):** One toggle in **Settings → Appearance** (or `Alt+Z` / Command Palette) transforms Mystify into a quiet, spacious listening view — centering content at a comfortable reading width, auto-hiding the sidebar on hover, trimming extra top-bar buttons, hiding algorithmic recommendation clutter on Home, simplifying track lists and the bottom player bar (no bitrate/BPM micro-badges), softening page tints, and pausing background/Canvas motion — all non-destructively.
- **Real-Time Pitch & Musical Key Shifter:** Shift audio in real time (`−12` to `+12` semitones) with a dual-tap cubic Hann-windowed granular shifter, interactive 12-key chromatic piano strip with Camelot notation (`1A–12A` / `1B–12B`), **This song** vs **All tracks** scope toggle, and quick keyboard controls (`[`, `]`, `\`).
- **Procedural Ambient Soundscape Mixer & Headphone Crossfeed:** Synthesize stereo **Rain**, **Brown Noise**, **Pink Noise**, and **Vinyl Crackle** directly on the audio thread underneath your music, toggle BS2B-style **Headphone Crossfeed**, or apply one-click **Vibe Modes** (*Lo-Fi Rain*, *Slowed + Reverb*, *Nightcore*, *Deep Focus*, *Clean*).
- **Studio Spatial Audio & 5 New DSP Effects:** Smooth Left/Right **Stereo Balance**, **Stereo Width** (`0%` Mono to `200%` Extra Wide with one-click **Mono** downmix), 6 additional EQ presets (`Audiophile Warm`, `EDM Club`, `Lo-Fi Chill`, `Nightcore`, `Podcast Clarity`, `Studio Monitor`), and 5 new real-time effects: **Night Mode**, **Vinyl Warmth**, **Concert Hall**, **8D Audio**, and **Vocal Cut (Karaoke)**.
- **Command Palette (`Ctrl+Shift+P`):** Instant fuzzy launcher for playback, themes, DSP vibes, pitch control, focus/sleep timers, navigation, and exports.
- **Built-In Pomodoro Focus Timer (`Alt+P`):** 25/5, 50/10, and 15/3 work/break presets with a floating top pill, session counter, and optional auto-pause on breaks.
- **OBS / Streamer Now Playing Export:** Atomically writes `track.txt`, `artist.txt`, `now_playing.txt`, `status.txt`, `lyric.txt`, and `now_playing.json` for OBS, Twitch overlays, and desktop bars.
- **5-Style Full-Screen Audio Visualizer & Idle Screensaver Mode:** Switch between **Bars**, **Mirrored**, **Ribbon**, **Halo**, and **VU Meters** (`V`), and optionally auto-enter Full-Screen Mode after 2, 5, or 10 minutes of inactivity while playing.
- **Listening Streaks, 24-Hour Rhythm & History/Playlist Export:** View **All time** stats, current & longest streaks, peak hour, completion rate, and 24-hour rhythm chart; export history as **CSV/JSON**, or copy/export any playlist or album tracklist as text or **M3U8**.
- **4 New Built-In Themes:** **Obsidian OLED**, **Cyberpunk**, **Matcha**, and **Sakura** added to the Theme Gallery (all contrast-verified).
- **Track Timestamp Bookmarks:** Press `B` to pin timestamps on any song (clickable markers appear on the seek bar) and `Shift+B` to jump between saved moments.

---

## What's New in 0.9.2

- **Cover art zoom crash fixed:** Fixed the floating-point clamp panic when zooming artwork and prevented integer underflow in `ArtCache::trim`.
- **Automatic offline mode:** Detects network drops automatically and transitions smoothly to offline playback without restarting.
- **Local files in Liked Songs:** Like/unlike local tracks, drag them onto **Liked Songs**, view saved local files in **Liked Songs**, and include them in the sidebar song count.
- **What's New feed:** New header button and dedicated page for recent releases from followed artists with `All` / `Albums` / `Singles & EPs` filters and an unseen indicator dot.
- **Keep queue on track change:** New **Keep queue when changing song** toggle in **Settings → Audio → Everyday listening**.
- **Liquid Glass controls & dynamic cover accent:** Native **Glass blur** and **Glass opacity** sliders, **Reset glass**, and **Dynamic accent from cover art** in **Settings → Appearance**.
- **Free-account playback & crash logs:** Free accounts request 160/96 kbps before Premium-only formats to avoid wasted PlayPlay rate limits, and panics now write sanitized crash reports (`logs/last-crash.log`) surfaced in **Copy debug info** alongside an **Open logs folder** button.
- **Linux source-build fixes:** Native translucent desktop glass on Wayland/Hyprland, audio stream corking while paused, MPRIS and tray icon fixes, hybrid NVIDIA Vulkan avoidance, and `.desktop` launcher packaging.

Read [RELEASE_NOTES.md](RELEASE_NOTES.md) for the full version history.

---

## Customize & Build

Mystify is built to be extended and restyled without touching Rust, and structured cleanly if you want to contribute to the app itself:

| Guide | What it covers |
| --- | --- |
| [**Extension Developer Guide**](docs/extensions.md) | Build one-file JavaScript extensions running in Mystify's sandboxed **QuickJS** runtime. Add toolbar buttons, context menus, keyboard shortcuts, settings panels, modals, playlist tools, and webhooks using `Mystify.*` APIs (plus Spicetify compatibility). Drop any `.js` file onto the window to install. |
| [**Theme & Scripting Guide**](docs/themes.md) | Author custom `.css` themes with variables, fonts, custom wallpapers, and panel/player-bar repositioning, plus optional `<script>` blocks that react to album colors or time of day. Save your file and watch Mystify reload live. |
| [**App Architecture & Contributing**](docs/app.md) | Workspace crate map (`mystify`, `mystify-core`, `mystify-player`, `mystify-audio`, `rust-glass`), state and playback architecture, build/test commands, adding translations across all 12 languages, and crash/debug diagnostics. |

Browse the documentation index in [`docs/`](docs/README.md) or explore starter scripts in [`crates/mystify/src/extensions/examples`](crates/mystify/src/extensions/examples).

---

## Build from Source

All source builds require **[Rust](https://rustup.rs) 1.90 or newer**.

### Windows

Install the **Visual Studio C++ Build Tools** alongside Rust, then build:

```bash
git clone https://github.com/Angelydapeely56/Mystify.git
cd Mystify
cargo build --locked --release -p mystify
```

Cargo outputs the binary to `target/release/Mystify.exe`.

### Linux & macOS (experimental source builds)

> [!NOTE]
> **Platform support:** Official prebuilt releases are **Windows-only**, and we aren't planning official releases for other operating systems right now. Mystify is still evolving and our focus is getting performance and features rock-solid on Windows first. I'm a high school student and don't have macOS hardware to test on, and maintaining official Linux packages across different NVIDIA/Vulkan driver setups adds extra overhead. That said, you're always welcome to clone the repo, build and tweak Mystify locally on Linux or macOS, and open issues or pull requests.

<details>
<summary><b>Linux build steps (Ubuntu/Debian, Fedora, Arch)</b></summary>

Requires Rust 1.90+, a C compiler, a working Vulkan driver (`vulkaninfo`), and audio/SSL/D-Bus/windowing development headers:

```bash
# Ubuntu / Debian
sudo apt install build-essential pkg-config libasound2-dev libpulse-dev libssl-dev libdbus-1-dev libxkbcommon-dev libwayland-dev libx11-dev libxcb1-dev

# Fedora
sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel pulseaudio-libs-devel openssl-devel dbus-devel libxkbcommon-devel wayland-devel libX11-devel libxcb-devel

# Arch Linux
sudo pacman -S base-devel pkgconf alsa-lib libpulse openssl dbus libxkbcommon wayland libx11 libxcb
```

Clone and run:

```bash
git clone https://github.com/Angelydapeely56/Mystify.git
cd Mystify
cargo run --locked --release -p mystify
```

If Wayland misbehaves on your GPU driver, try launching with `WINIT_UNIX_BACKEND=x11`.

</details>

<details>
<summary><b>macOS build steps & running tests</b></summary>

Install Xcode Command Line Tools (`xcode-select --install`) and Rust 1.90+, then:

```bash
git clone https://github.com/Angelydapeely56/Mystify.git
cd Mystify
cargo run --locked --release -p mystify
```

**Run the full test suite (all platforms):**

```bash
cargo test --locked --workspace
cargo test --locked --manifest-path vendor/rust-glass/Cargo.toml
```

</details>

---

## Feedback, Disclaimer & License

- **Bug reports & feature requests:** Search [GitHub Issues](https://github.com/Angelydapeely56/Mystify/issues) first before opening a new one. For bugs or crashes, open **Settings → System → About → Copy debug info** (collects system info, recent sanitized errors, and any crash summary without account, song, or file names). If Mystify crashed, click **Open logs folder** there and attach `last-crash.log` after reviewing it.
- **Independent project:** Mystify is an unofficial client and is not affiliated with, endorsed by, or sponsored by Spotify AB. Spotify and its logo are trademarks of their respective owners. Spotify's terms apply when using its service. All artists, songs, and album covers shown in screenshots are fictional placeholders.
- **License:** [MIT License](LICENSE). Bundled third-party resources with separate terms:
  - [PlayPlay resources](crates/mystify-core/src/playplay/data/NOTICE.md) (CC BY-NC-SA 4.0, non-commercial)
  - [Lyrics reading dictionaries](crates/mystify-core/src/readings/data/NOTICE.md)
  - [Google Cast sign-in](crates/mystify-core/src/cast/NOTICE.md) (MIT, adapted from Spotifast)
