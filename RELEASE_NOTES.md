# Mystify 0.9.8

## What's new

- **Audio output switching & Bluetooth disconnect controls:**
  - Fixed connecting a new Bluetooth or audio device falsely triggering a disconnect pause, and ensured disconnecting an unused device leaves active playback alone.
  - Added two independent toggles in **Settings → Audio** (**Everyday listening**) and the **Audio output** side panel: **Automatically switch to new audio output** (stay on your current device or follow newly connected outputs) and **Pause when the audio output disconnects** (pause or seamlessly switch to the next available output).
  - Properly detects unplugging a pinned device when **Auto-switch** is turned off, re-syncs to the live Windows default on resume after output loss, and lets clicking **System default** immediately move playback back to the active default.
- **Shuffle style queue updates:**
  - Switching between **Random**, **Balanced**, **Fresh**, and **Smart shuffle** now immediately reorders the upcoming queue (whether playing or paused) without restarting the current song or losing manually queued tracks.
- **Pitch & Key Shifter “Current song” fixes:**
  - Preserves your chosen pitch on the first playback of a restored track and across audio output reopens, while reliably resetting back to `0` on the next track, Repeat One, or consecutive duplicate tracks and persisting the reset cleanly.
- **Stability, performance & translations:**
  - Fixed a potential UTF-8 slice panic in `parse_hex_color` on multi-byte input.
  - Fixed a Windows MMCSS thread-handle leak in the audio playback stream worker by reverting characteristics on drop.
  - Deferred synchronous settings saves while dragging the Crossfade, Glass blur, and Glass opacity sliders until release for smoother UI interaction.
  - Updated outdated Settings appearance text and completed 309 missing translations across all 12 supported languages (`de`, `es`, `fr`, `hi`, `id`, `it`, `ja`, `pl`, `pt`, `ru`, `tr`, `zh`).

## Downloads

| File | Use it to |
| --- | --- |
| `Mystify-0.9.8-Setup.exe` | Install Mystify on Windows 10 or 11 |
| `Mystify-0.9.8-Portable.exe` | Run Mystify without installing |
| `SHA256SUMS.txt` | Check the SHA-256 hash of each download |

The Windows builds are unsigned. Compare the SHA-256 hash of your download with its entry in `SHA256SUMS.txt` before running it.
