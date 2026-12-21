# AGENTS.md

Notes for AI coding agents (and humans) changing WhisperDictate. This is not a tutorial: it lists traps that past changes fell into, so the next change does not fall into them again. Read it before the first edit. `README.md` explains the app; `SECURITY.md` is the security contract and wins if the two disagree.

## Build and test

- Build the app only with `./bundle.sh`. It runs `cargo build --release --locked`, signs with the hardened runtime and `entitlements.plist`, and writes `dist/WhisperDictate.app`. A plain `cargo build` binary is not signed the same way and will not keep macOS permissions.
- Unit tests: `cargo test`. They never open the microphone, type, or touch real history; file tests use a temporary folder. One test (`copy_only_keeps_text_in_clipboard`) writes to the system clipboard and restores only its plain text afterwards.
- Recognition without a microphone: `--simulate <file.wav>` (any sample rate or channel count; converted to 16 kHz mono) replays the file as a live stream and prints each pass.
- Screenshots and end-to-end checks: `WD_DEMO_WAV=<file.wav>` runs a demo dictation (no microphone, no typing, no history, no clipboard).
- Cursor detection only: `WD_PROBE=1`.
- Test audio: generate it with a recorded command (for example `say -v Samantha --data-format=LEI16@16000 -o clip.wav "text"`); do not rely on clips kept only in a temporary folder.

## Signing and permissions

- Never ad-hoc sign. Ad-hoc signatures change on every build, so macOS silently drops the Accessibility grant while System Settings still shows it on, and live typing types nothing. Use the fixed local identity created by `setup_signing.sh`.
- The signing identity, its keychain and its private key belong to the machine that created them. Never copy, export or commit them.
- Keep the hardened runtime (`--options runtime`) and keep `entitlements.plist` to `com.apple.security.device.audio-input` only. An app holding Accessibility and microphone access must not be injectable.
- Before debugging "it typed nothing", read the log for the Accessibility check (`AXIsProcessTrusted`); a lost grant looks exactly like a typing bug.

## Typing into other apps (highest risk)

- Re-check the target before every synthetic key event (`cursor::Target`, compared with `CFEqual`). Checking focus once at start lets later keystrokes land in whatever window the user switches to.
- Never type into password fields: check `AXSubrole == AXSecureTextField` and `IsSecureEventInputEnabled()`, not only `AXRole`.
- Everything typed is untrusted output. It passes through `engine::sanitize`, which strips control characters (line breaks, Escape) and bidirectional overrides, so recognised text cannot press Enter in a terminal. Keep one choke point; do not add a second typing path around it.
- Do not paste through the clipboard. Typing uses unicode key events; the copy-only fallback (`paste::copy_only`) marks the text transient and concealed so clipboard-history tools skip it.
- Live typing must be able to correct earlier text (LocalAgreement-2 with backspaces, `live::MAX_LIVE_FIX` = 80). Append-only typing freezes on the first wrong guess.
- The app is a menu-bar accessory (`ActivationPolicy::Accessory`). winit otherwise activates the app at launch, steals focus, and keystrokes go to WhisperDictate itself.

## Files the app writes

- Every file and folder goes through `privfs` (folders 0700, files 0600, `O_NOFOLLOW`). After any change that writes a new file, list every path the app writes and check each one, not only the file you touched.
- History and logs hold the user's dictated words. Tests, scripts and agents never read, copy or upload real history; use file size and metadata only.
- Documentation must not claim data "stays on your Mac" without naming sync exceptions (for example a cloud-synced Documents folder).

## Process and native code

- Quit with `_exit` (see `quit()` in `src/main.rs`), not `process::exit`. C++ static destructors in ggml's Metal backend abort on exit.
- Write a log line that distinguishes every outcome a tester might report (for example microphone open failed vs. silence vs. recognised text) before asking anyone to test.

## Dependencies and licence

- The project is MIT. Check advisories and licences for the whole dependency tree at each milestone (`cargo audit`, `cargo deny`), not only direct crates. Example: `zhconv` is built without its `compress` feature to drop a vulnerable transitive crate.

## Before every push

- Scan the tree and history for personal data: home-directory paths, real names, e-mail addresses (commits use a GitHub noreply address), and image metadata in `docs/screenshots` (strip PNG text chunks).
- Check README and SECURITY claims against the code. Do not claim behaviour that only a reviewer assumed.
- UI strings exist in three languages (English, Traditional Chinese, Simplified Chinese). Test each one; English text is often longer and gets cut off.
- "Done" means verified in the real signed app, or stated as not yet verified.
