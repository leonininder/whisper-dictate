# Security

WhisperDictate listens to your microphone and types into other apps. That makes it powerful, so it is built to keep what you say on your Mac and to type only where you expect. This page explains what it handles, how it is protected, and what is not covered yet.

## At a glance

| Question | Answer |
|---|---|
| Does it send anything over the network? | No. No networking code is compiled into the macOS app. The only download is the model, which you fetch yourself. |
| When is the microphone on? | Only while you are dictating (at most 10 minutes per dictation). macOS shows its orange indicator. |
| Where does the text go? | Into the focused text field, or onto the clipboard when it cannot be typed, and into your local history if history is on. |
| Does it type into password fields? | No. Nothing is typed, copied or saved there. |
| What if I switch windows while speaking? | Typing stops at once; nothing is typed or deleted in the other window. The full text is copied instead. |
| Who can read my history, settings and log? | Only your macOS user account (folders `0700`, files `0600`). |

## Data the app handles

| Data | Where | Protection |
|---|---|---|
| Audio | Memory only, while dictating | Never written to disk, never uploaded |
| Recognized text | Focused text field, or the clipboard as a fallback | Control and text-direction characters removed; never typed into password fields; focus checked before every edit; clipboard copy marked transient so clipboard-history apps skip it |
| History | `~/Documents/WhisperDictate/history/YYYY-MM-DD.md` (configurable, or `off`) | Folder `0700`, files `0600`, symlinks refused; password-field dictations are not saved |
| Settings | `~/.config/whisper-dictate/config.txt`, `replace.txt` | Folder `0700`, files `0600` |
| Diagnostic log | `~/Library/Logs/WhisperDictate.log` | `0600`, rotated at 1 MB, contains events, app names, and per dictation its length, audio level and character count, but never what you said |
| Model | `~/.cache/whisper/` (or the path you set) | Downloaded by you over HTTPS; the README lists its SHA-256 |
| Signing material | Your own keychain created by `setup_signing.sh` | Separate keychain, locked again after each build, excluded from git |

## Permissions and why

| Permission | Why it is needed |
|---|---|
| Microphone | To hear you. Allowed through the hardened runtime by `entitlements.plist` (`com.apple.security.device.audio-input`). |
| Accessibility | To find the text cursor and to type. Without it, results are only copied to the clipboard. |

## Threat model

**What we protect:** what you say (it can include passwords or private matters), your clipboard, the contents of other apps, and the Accessibility and microphone permissions you granted.

**Trust boundaries:** WhisperDictate to the focused app (simulated keystrokes); WhisperDictate to the shared clipboard; files on disk (model, settings, history); the build and signing steps.

| Threat | Mitigation |
|---|---|
| Text lands in the wrong window because focus changed mid-dictation | The app and the focused element are recorded when typing starts and compared before every edit; any change stops typing; no backspaces are sent afterwards; the final text is copied instead |
| A large final correction deletes your own text | Final backspaces are limited; above the limit nothing is deleted and the text is copied |
| A spoken password is typed, shown or stored | Password fields (`AXSecureTextField`) and active macOS secure input disable typing; password-field dictations are not saved, not copied, and the caption is hidden |
| Recognized text triggers commands (for example a line break in a terminal) | Control characters and bidirectional override characters are replaced with spaces before output |
| The clipboard leaks earlier content or keeps dictated text | Typing does not use the clipboard; the copy-only fallback is marked transient for clipboard-history apps |
| Other local users read your history or settings | Private permissions on every file the app writes; existing files are tightened at startup |
| A symlink redirects history writes | Files are opened with `O_NOFOLLOW` |
| Other code is injected to borrow the app's permissions | Hardened runtime signing; external tools are called by absolute path (`/usr/bin/open`, `/usr/bin/defaults`) |
| Vulnerable dependencies | Lockfile builds (`--locked`); dependency advisories checked (see below) |

## Dependency checks

Last checked on 2026-12-20 against the [OSV](https://osv.dev) database for every crates.io package in `Cargo.lock`:

- `ruzstd` 0.8.3 (RUSTSEC-2026-0344, decompression memory exhaustion): removed by turning off zhconv's `compress` feature. Its input was only data embedded at build time, but it is no longer compiled at all.
- `chrono` (RUSTSEC-2026-0543): marked unmaintained; informational, no known vulnerability. Used only for timestamps.
- `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive`: marked unmaintained; not compiled for macOS.

`cargo clippy` reports no correctness warnings.

## Known limitations

These are open and tracked in [docs/ROADMAP.md](docs/ROADMAP.md):

- The model file's integrity is not checked automatically. A tampered model is parsed by native code. Verify the SHA-256 in the README after downloading.
- Code running as your own user can still do a lot: for example launch the app with debug environment variables (`WD_DEMO_WAV`, `WD_PROBE`), read the signing keychain password stored for unattended builds, or read your history. macOS user separation is the boundary.
- The caption window can appear in screen sharing and screen recordings.
- If iCloud "Desktop & Documents" sync is on, the default history folder is synced by macOS. Choose another folder or turn history off if that matters.
- macOS Universal Clipboard may offer the copy-only fallback to your other Apple devices.
- To read the focused text field in Electron apps, WhisperDictate turns on their accessibility mode (`AXManualAccessibility`).
- Builds are self-signed for your own Mac. They are not notarized by Apple.
- zhconv is GPL-2.0-or-later; see the License section of the README.

## Check it yourself

```bash
codesign -dv dist/WhisperDictate.app 2>&1 | grep flags        # flags=0x10000(runtime)
codesign -d --entitlements - dist/WhisperDictate.app          # only audio-input
ls -ld ~/Documents/WhisperDictate/history ~/.config/whisper-dictate
lsof -i -a -c whisper-dictate                                 # no network connections
```

## Reporting a problem

Please report security problems privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**. Do not include real dictated text or personal data in a report.
