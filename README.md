# WhisperDictate

**Offline voice typing for macOS.** Press a hotkey, speak, and your words appear at the text cursor in any app, while you are still talking. Speech recognition runs entirely on your Mac with OpenAI's open-source Whisper model (large-v3-turbo via [whisper.cpp](https://github.com/ggerganov/whisper.cpp) on the Apple GPU). No audio or text ever leaves your computer.

Supports **English**, **Traditional Chinese (繁體中文)** and **Simplified Chinese (简体中文)**, with mixed Chinese/English in the same sentence.

> [!IMPORTANT]
> **macOS only.** WhisperDictate uses macOS-specific APIs (Accessibility, Metal, the menu bar). It has been tested on Apple Silicon Macs. There are no Windows or Linux versions, and Intel Macs are untested.
>
> There is no prebuilt download yet: you build the app from source (about 10 minutes, steps below) and download a speech model separately.

![Live captions while you speak](docs/screenshots/listening-en.png)

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Requirements](#requirements)
- [Installation](#installation)
- [Download a model](#download-a-model)
- [Use a different model or model location](#use-a-different-model-or-model-location)
- [Usage](#usage)
- [Languages](#languages)
- [Settings](#settings)
- [Privacy](#privacy)
- [Security](#security)
- [Troubleshooting](#troubleshooting)
- [Uninstall](#uninstall)
- [How it works](#how-it-works)
- [Development](#development)
- [Roadmap](#roadmap)
- [Acknowledgements](#acknowledgements)
- [License](#license)

## Features

- **Type while you speak.** Words that have stopped changing are typed straight into the focused text field as you talk. When you stop, a more accurate final pass corrects only the words that differ.
- **Works in any app** with a text cursor: browsers, chat apps, editors, Notes, Mail, Slack, VS Code and other Electron apps.
- **One-tap hotkey** (default `⌥ Space`): tap to start, tap again to stop. You can also hold it down while speaking.
- **Live captions** at the bottom of the screen, so you can see what is being recognized.
- **Three languages** (English, Traditional Chinese, Simplified Chinese), switchable from the menu bar without restarting. The whole interface follows the language you choose.
- **Fully offline.** No account, no subscription, no network connection needed after the model is downloaded.
- **Safe fallback.** If there is no text field under the cursor, the text is copied to the clipboard and you are told to press `⌘V`.
- **Safe by design.** Never types into password fields. If you switch to another window while speaking, typing stops at once, so nothing lands in the wrong place.
- **History.** Every result is saved to a local Markdown file before it is typed, so nothing is lost if typing fails. History can be turned off.
- **Custom vocabulary.** A hint prompt and a replacement list help with names and technical terms.

## Screenshots

**Startup.** A short notice tells you the hotkey.

![Startup notice](docs/screenshots/startup-en.png)

**While you speak.** The caption updates several times per second.

![Listening](docs/screenshots/listening-en.png)

**After you stop.** The final, more accurate result has been typed.

![Typed](docs/screenshots/typed-en.png)

**Traditional and Simplified Chinese.** Both work the same way, with full-width punctuation.

![Traditional Chinese result](docs/screenshots/typed-zh-hant.png)

![Simplified Chinese result](docs/screenshots/typed-zh-hans.png)

**Menu bar.** Click the 🎙 icon for status, language, options and Quit.

<p>
  <img src="docs/screenshots/menu-en.png" alt="Menu bar menu in English" width="380">
  <img src="docs/screenshots/menu-zh-hant.png" alt="Menu bar menu in Traditional Chinese" width="330">
</p>

## Requirements

| Item | Details |
|---|---|
| Mac | Apple Silicon (M1 or later) recommended; tested on Apple Silicon only |
| macOS | 13 Ventura or later is the declared minimum; developed and tested on the current macOS release |
| Disk space | About 2 GB for the build, plus the model (150 MB to 1.6 GB; 874 MB for the default) |
| Memory | 8 GB works; 16 GB is comfortable with the default model |
| Build tools | Xcode Command Line Tools, [Rust](https://rustup.rs) 1.85 or later, CMake |

Install the build tools once:

```bash
xcode-select --install
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

```bash
brew install cmake
```

(`brew` is [Homebrew](https://brew.sh).)

## Installation

1. **Get the source code.**

   Click the green **Code** button on this page, copy the URL, then:

   ```bash
   git clone <repository URL>
   cd whisper-dictate
   ```

2. **Download a model.** See [Download a model](#download-a-model). The quickest way is:

   ```bash
   mkdir -p ~/.cache/whisper
   curl -L -o ~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin \
     https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin
   ```

3. **(Recommended) Create a local signing certificate.** You only do this once. Without it, macOS forgets the Accessibility permission every time you rebuild the app. See [About code signing](#about-code-signing).

   ```bash
   ./setup_signing.sh
   ```

4. **Build the app.** The first build compiles whisper.cpp and takes a few minutes.

   ```bash
   ./bundle.sh
   ```

   The app is created at `dist/WhisperDictate.app`. Move it to your Applications folder if you like.

5. **Open the app** (double-click it, or run `open dist/WhisperDictate.app`). A 🎙 icon appears in the menu bar. WhisperDictate has no Dock icon and no main window.

6. **Grant permissions** (one time):
   - **Microphone.** macOS asks the first time you dictate. Click **Allow**.
   - **Accessibility.** This lets WhisperDictate type into other apps. Go to **System Settings → Privacy & Security → Accessibility**, click **+**, add WhisperDictate and turn it on. If the permission is missing, the menu shows "⚠ Accessibility permission is off"; click that item to jump to the right page.
     Without this permission WhisperDictate still works, but results are only copied to the clipboard.

7. **(Optional) Start at login.** Go to **System Settings → General → Login Items** and add WhisperDictate.

## Download a model

WhisperDictate uses Whisper models in the **ggml** format from the [whisper.cpp model repository](https://huggingface.co/ggerganov/whisper.cpp). Models are not included in this repository or in the app. Download one yourself; you only need to do it once.

| Model file | Size | Notes |
|---|---|---|
| `ggml-large-v3-turbo-q8_0.bin` | 874 MB | **Default and recommended.** Best balance of accuracy and speed |
| `ggml-large-v3-turbo-q5_0.bin` | 574 MB | Smaller, slightly less accurate |
| `ggml-large-v3-turbo.bin` | 1.6 GB | Full precision; marginally more accurate, uses more memory |
| `ggml-small.bin` | 488 MB | For older or low-memory Macs; noticeably less accurate, especially for Chinese |
| `ggml-base.en.bin` | 148 MB | English only; fastest, least accurate |

Download URL pattern: `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/<model file>`

**Default location.** If you save the model as `~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin`, no setup is needed:

```bash
mkdir -p ~/.cache/whisper
curl -L -o ~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin
```

**Verify the download (optional).** The SHA-256 of the default model is:

```text
317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1
```

```bash
shasum -a 256 ~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin
```

If the model file is missing, the caption at the bottom of the screen says **"Model file not found"** and shows the path it looked for.

## Use a different model or model location

You can keep the model anywhere, for example on an external drive, and use any ggml Whisper model. There are two ways to tell WhisperDictate where it is.

**Option 1: settings file (recommended).** Click 🎙 → **Edit settings…**, or create the file yourself, and add a `model=` line:

```bash
mkdir -p ~/.config/whisper-dictate
echo 'model=~/Models/ggml-large-v3-turbo-q5_0.bin' >> ~/.config/whisper-dictate/config.txt
```

Then quit and reopen WhisperDictate. A path starting with `~/` means your home folder. Absolute paths such as `/Volumes/External/whisper/ggml-large-v3-turbo.bin` also work.

**Option 2: command-line option** (for one run; overrides the settings file):

```bash
open dist/WhisperDictate.app --args --model /path/to/ggml-model.bin
```

## Usage

1. Click into any text field: a chat box, a document, a search bar.
2. **Tap `⌥ Space`** and start speaking. The 🎙 icon turns green and shows "Listening".
3. Words appear at the cursor as you speak.
4. **Tap `⌥ Space` again** to stop. The final pass fixes any remaining mistakes in a fraction of a second.

You can also **hold** `⌥ Space` while you speak and release it to stop (when held longer than 0.4 seconds).

| Menu bar icon | Meaning |
|---|---|
| Monochrome 🎙 | Idle, not listening |
| Green 🎙 + "Listening" | Recording; tap the hotkey again to stop |
| Orange 🎙 + "Finishing" | Running the final recognition pass |
| No icon | WhisperDictate is not running |

**Quit:** 🎙 → **Quit WhisperDictate**, or press `Ctrl ⌥ Q`.

A single dictation is limited to 10 minutes, so it stops automatically if you forget.

### Menu

| Item | What it does |
|---|---|
| Status lines | Current state and what to press next |
| Language / 語言 / 语言 | English, 繁體中文, 简体中文 (see [Languages](#languages)) |
| Type automatically when a text cursor is found | On: type into the focused text field. Off: always copy to the clipboard only |
| Type while I speak | On: type stable words during dictation. Off: type everything once after you stop |
| Accessibility permission | Shows whether the permission is on; click it to open System Settings when it is off |
| Open history folder | Opens the folder with your saved results |
| Edit settings… / Edit replacement list… | Opens the settings files in your text editor |

## Languages

One setting controls the **recognition language**, the **output script** and the **interface language**:

| Setting | Recognizes | Output | Interface |
|---|---|---|---|
| English | English | English text | English |
| 繁體中文 (`zh-Hant`) | Mandarin Chinese, mixed with English | Traditional characters (Taiwan usage), full-width punctuation | Traditional Chinese |
| 简体中文 (`zh-Hans`) | Mandarin Chinese, mixed with English | Simplified characters, full-width punctuation | Simplified Chinese |

- Switch any time with 🎙 → **Language / 語言 / 语言**. The change applies to your next dictation; no restart needed.
- On first launch the language follows your macOS system language (Chinese systems get the matching script; everything else gets English).
- The choice is saved as `lang=` in the settings file. The older value `lang=zh` still works and means Traditional Chinese.

## Settings

Settings live in plain text files. Edit them from the menu, then quit and reopen WhisperDictate. The **Language** and the two typing options in the menu apply immediately.

**`~/.config/whisper-dictate/config.txt`**, one `key=value` per line; `#` starts a comment:

| Key | Default | Description |
|---|---|---|
| `lang` | system language | `en`, `zh-Hant` or `zh-Hans` |
| `model` | `~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin` | Path to the ggml model file |
| `hotkey` | `alt+Space` | Examples: `alt+Space`, `ctrl+alt+KeyD`, `F5`, `super+shift+KeyS` (`super` = `⌘`) |
| `mode` | `auto` | `auto`: tap to toggle or hold to talk. `toggle`: always tap to start and tap to stop. `hold`: always hold to talk |
| `auto_insert` | `on` | `off` = always copy to the clipboard instead of typing |
| `live` | `on` | `off` = type once after you stop instead of while you speak |
| `history` | `~/Documents/WhisperDictate/history` | Folder for saved results, or `off` |
| `prompt` | (built in) | Hint text for the Chinese modes |
| `prompt_en` | (empty) | Hint text for English mode |

Example:

```text
lang=en
hotkey=ctrl+alt+KeyD
prompt_en=Kubernetes, PostgreSQL, Ollama, llama.cpp
```

**Hint prompt.** Whisper reads the prompt before listening, so names and terms you put there are more likely to be spelled correctly. Keep it short: a comma-separated list of words works best.

**`~/.config/whisper-dictate/replace.txt`** is a replacement list applied to every result. One `wrong=right` per line; matching is case-sensitive:

```text
Allama=Ollama
Lama CPP=llama.cpp
```

## Privacy

- **Audio is processed on your Mac and never uploaded.** WhisperDictate makes no network connections. The only download is the model, which you fetch yourself.
- The microphone is on only while you are dictating. macOS shows its orange microphone indicator during that time.
- **History** (on by default) is saved as one Markdown file per day in `~/Documents/WhisperDictate/history`. Only your user account can read it (folder `0700`, files `0600`). WhisperDictate itself never uploads it, but if iCloud "Desktop & Documents" sync is on, macOS syncs this folder to iCloud. To avoid that, set `history=` to a folder outside `~/Documents` (for example `~/Library/Application Support/WhisperDictate/history`) or `history=off`. Delete the folder to remove past entries.
- **Password fields.** If the cursor is in a password field, nothing is typed, copied or saved, and the caption is hidden. If another app has turned on macOS secure input (for example a password prompt), WhisperDictate does not type automatically.
- **Focus guard.** While typing as you speak, WhisperDictate checks before every edit that the same app and the same text field still have focus. If focus moved, it stops typing, sends no backspaces, and copies the full text instead.
- **Clean text only.** Control characters such as line breaks or Escape, and invisible text-direction characters, are removed before anything is typed, so a recognition result cannot press Enter in a terminal.
- A diagnostic log is written to `~/Library/Logs/WhisperDictate.log` (readable only by you, rotated at 1 MB). It records events such as start and stop, which app was focused, whether a text field was found, and for each dictation its length, audio level and number of characters. It does **not** record what you said.
- **Clipboard.** With Accessibility permission, text is typed with simulated key presses and the clipboard is never touched. Only when the text cannot be typed (no text field, no permission, or the focus guard stopped typing) is it put on the clipboard so you can press `⌘V`. That copy is marked as transient, so clipboard-history apps that follow the [nspasteboard.org](http://nspasteboard.org/) convention do not keep it. macOS Universal Clipboard may still offer it to your other Apple devices.
- Settings files in `~/.config/whisper-dictate/` are readable only by you.

## Security

See [SECURITY.md](SECURITY.md) for the threat model, the protections built into the app, known limitations and how to report a problem.

## Troubleshooting

**Nothing is typed.** Check `~/Library/Logs/WhisperDictate.log`. Each start and stop records what was detected:

| Log message | Fix |
|---|---|
| `沒有「輔助使用」權限` (no Accessibility permission) | Turn on WhisperDictate in System Settings → Privacy & Security → Accessibility |
| `沒有聚焦的元件` (no focused element) | The front app did not report a text field. Click into the field first, then dictate |
| `沒游標→只複製` (no cursor, copy only) | The focused element is not editable. The text is on the clipboard; press `⌘V` |
| `密碼欄位` (password field) | Intended: nothing is typed or saved in password fields |
| `系統安全輸入已開啟` (secure input is on) | Another app turned on macOS secure input. Close the password prompt or the app that keeps secure input on |
| `音量峰值 0.000` (peak level 0) | The microphone delivered silence. Check System Settings → Privacy & Security → Microphone, and the input device in Sound settings |
| `麥克風開啟失敗` (microphone could not be opened) | No input device, or the device is in use. The reason follows in the log line |
| `聽寫中焦點改變` (focus changed while dictating) | You switched window or field while speaking. The full text is on the clipboard; press `⌘V` |

> The log is currently written in Chinese only; the English meaning is given in parentheses above.

To watch detection without dictating, run:

```bash
open --env WD_PROBE=1 dist/WhisperDictate.app
```

This logs the front app and the detection result every 2 seconds for 60 seconds.

**The permission is on but typing still fails after a rebuild.** With ad-hoc signing every rebuild counts as a new app. Remove WhisperDictate from the Accessibility list, add it again, or run `./setup_signing.sh` once and rebuild.

**"Model file not found".** Download a model (see [Download a model](#download-a-model)) or point `model=` to where it is.

**"The hotkey is already used by another app".** Choose another `hotkey=` in the settings file.

**Recognition of a name is always wrong.** Add the name to the hint prompt (`prompt=` or `prompt_en=`), or add a `wrong=right` line to the replacement list.

## Uninstall

1. Quit WhisperDictate and delete `WhisperDictate.app`.
2. Remove it from System Settings → Privacy & Security → Accessibility (and Login Items, if added).
3. Delete the files you no longer want:

| Path | Contents |
|---|---|
| `~/.cache/whisper/` | Downloaded models |
| `~/.config/whisper-dictate/` | Settings, replacement list, signing password file |
| `~/Documents/WhisperDictate/history/` | Saved results |
| `~/Library/Logs/WhisperDictate.log` | Diagnostic log |

If you ran `./setup_signing.sh`, also delete the signing keychain:

```bash
security delete-keychain ~/Library/Keychains/whisperdictate-signing.keychain-db
```

## How it works

- While you speak, the audio that is not yet final is re-recognized about every 0.35 seconds. These preview passes use greedy decoding and a shortened encoder window, so each pass is fast.
- When more than 10 seconds of audio is pending, completed sentences are committed and never change again. This keeps each pass short and avoids rewriting earlier text.
- Words are typed only after two consecutive passes agree on them ("local agreement"). If a later pass changes a word that was already typed, WhisperDictate backspaces and retypes it.
- When you stop, the remaining audio is recognized with beam search (beam size 5), the most accurate setting. Only the tail that differs from what was typed is corrected.
- Occasionally Whisper falls into a repetition loop ("the the the…"). This is detected, and the pass is re-run with the full encoder window.
- Post-processing: conversion to Traditional (Taiwan) or Simplified characters, full-width punctuation in Chinese sentences, and your replacement list.

### About code signing

macOS grants the Accessibility permission to a specific app identity. An **ad-hoc** signature changes with every build, so the permission is lost after each rebuild.

`./setup_signing.sh` creates a **self-signed certificate that exists only on your Mac** and stores it in its own keychain (your login keychain is not touched). `./bundle.sh` signs with it automatically, and the permission then survives rebuilds.

This certificate is for your own Mac only. Do not share its keychain or private key. Other Macs do not trust it. To distribute a prebuilt app to other people, you would need an Apple Developer ID certificate and Apple notarization.

The build also rewrites your home folder path to `~` in the compiled binary, so the app does not contain your user name.

The app is signed with the **hardened runtime**, which stops other programs from injecting code into it and borrowing its Accessibility and microphone permissions. `entitlements.plist` allows only microphone input. After signing, `bundle.sh` locks the signing keychain again.

## Development

Before changing the code (human or AI agent), read [AGENTS.md](AGENTS.md): it lists the traps earlier changes fell into (signing, typing into other apps, private files, quitting).

```bash
cargo build --release
./target/release/whisper-dictate --help
cargo test --release
```

Replay a WAV file as if it were spoken live, without opening a window. Nothing is typed or saved:

```bash
./target/release/whisper-dictate --lang en --simulate speech.wav
```

```bash
WD_DEBUG_LIVE=1 ./target/release/whisper-dictate --simulate speech.wav
```

(`WD_DEBUG_LIVE=1` also prints the live-typing decisions of each pass.)

**Demo mode** is used for the screenshots in this README. `WD_DEMO_WAV` plays a WAV file instead of using the microphone. Nothing is typed, saved or copied, and the menu opens at the end:

```bash
open --env WD_DEMO_WAV=/path/to/speech.wav dist/WhisperDictate.app --args --lang en
```

When you run the binary from a terminal, macOS gives the microphone and Accessibility permissions to the **terminal app**, not to WhisperDictate.

| File | Purpose |
|---|---|
| `src/main.rs` | Settings, hotkey, worker thread, simulate and demo modes |
| `src/engine.rs` | Whisper inference, streaming and commit logic, loop detection, post-processing |
| `src/live.rs` | Type-while-you-speak decisions: what to type, how many characters to backspace |
| `src/i18n.rs` | Language setting and interface strings |
| `src/audio.rs` | Microphone capture, mono mixdown, resampling to 16 kHz, WAV loading |
| `src/cursor.rs` | Text cursor detection and permission checks (Accessibility API) |
| `src/paste.rs` | Typing, backspacing and copy-only clipboard fallback |
| `src/tray.rs` | Menu bar icon and menu |
| `src/ui.rs` | Transparent, always-on-top, click-through caption window (egui) |
| `src/history.rs` | Saving results to Markdown |
| `src/privfs.rs` | Private files: folders `0700`, files `0600`, symlinks refused |
| `entitlements.plist` | Hardened runtime exception for microphone input |
| `SECURITY.md` | Threat model, protections, limitations, reporting |
| `docs/ROADMAP.md` | Planned improvements |
| `bundle.sh` | Builds and signs `dist/WhisperDictate.app` |
| `setup_signing.sh` | Creates the local signing certificate |

## Acknowledgements

- [OpenAI Whisper](https://github.com/openai/whisper): the speech recognition model
- [whisper.cpp](https://github.com/ggerganov/whisper.cpp) and [whisper-rs](https://github.com/tazz4843/whisper-rs): fast local inference with Metal
- [egui / eframe](https://github.com/emilk/egui), [tray-icon](https://github.com/tauri-apps/tray-icon), [global-hotkey](https://github.com/tauri-apps/global-hotkey), [cpal](https://github.com/RustAudio/cpal), [zhconv](https://github.com/Gowee/zhconv-rs)

The Whisper models are released by OpenAI under the MIT License. They are downloaded separately and are not part of this repository.

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md).

## License

The WhisperDictate source code is released under the [MIT License](LICENSE).

Note on dependencies: the Chinese script conversion uses [zhconv](https://github.com/Gowee/zhconv-rs), which is licensed **GPL-2.0-or-later**. An app built from this source links zhconv into the binary, so if you distribute a built app, the GPL terms apply to that binary. Replacing zhconv with a permissively licensed converter is on the roadmap.
