# Roadmap

WhisperDictate's focus: **private, offline voice typing that types while you speak, and that handles Taiwan Traditional Chinese, Simplified Chinese, English and mixed Chinese-English speech well.**

Many offline Whisper dictation apps exist. What is rare is the combination of fully offline processing, typing at the cursor while you speak, open source that anyone can audit, and careful Traditional Chinese support. The roadmap invests in that combination and avoids areas where large cloud products are stronger (cloud AI rewriting, meeting notes, mobile apps).

Each item names the user need, what "done" looks like, and how success is measured.

## Done (December 2026)

| Item | Result |
|---|---|
| Focus guard | Typing stops if the app or text field changes while you speak; no backspaces into other windows |
| Password fields | Nothing typed, copied or saved; caption hidden |
| Clipboard | Typing no longer uses the clipboard; copy-only fallback hidden from clipboard history |
| Output sanitizing | Control and text-direction characters removed before typing |
| Private files | History, settings and log readable only by you; symlinks refused |
| Hardened runtime | Signed with the hardened runtime; only the microphone entitlement |
| Dependencies | Vulnerable `ruzstd` removed; lockfile builds |

## Next

| # | Item | User need | Done when | Measure |
|---|---|---|---|---|
| 1 | Public accuracy benchmark | "Is it accurate for how I really talk?" | A reproducible test set of Taiwan Mandarin, Simplified Chinese, English and mixed Chinese-English sentences, with scripts and results in the repo | Character error rate per language and for mixed speech, published and re-run each release |
| 2 | Model integrity check | Trust that the model was not tampered with | Known models are checked against pinned SHA-256 values on first load (result cached by size and date); mismatch shows a clear warning | Test with a modified model file |
| 3 | Better vocabulary | Names and technical terms come out right | Replacement list matches case-insensitively; optional per-app word lists | Fewer manual fixes in the benchmark set |
| 4 | Fix repeated sentence at the end of previews | No text flicker | Previews no longer repeat an earlier sentence on trailing silence (seen in an English test: 39 characters typed, then removed at stop) | Zero end-of-dictation corrections above 10 characters in the benchmark |
| 5 | Permissive script converter | A clean license for anyone who ships a built app | zhconv (GPL) replaced by a converter under a permissive license, with identical output on the test set | `cargo deny check licenses` passes with no GPL crates |
| 6 | History controls | Keep less, keep it out of cloud-synced folders | `history_days=` retention; new installs default to `~/Library/Application Support/WhisperDictate/history` (existing folders keep working) | Old entries deleted on schedule in tests |
| 7 | Private caption window | Dictation does not show up in screen sharing | Caption window excluded from screen capture | Check with a screen recording |
| 8 | Developer-only debug modes | Smaller attack surface | `WD_DEMO_WAV` and `WD_PROBE` available only in development builds | Release build ignores them |
| 9 | Continuous checks | Catch problems before they ship | CI on macOS runs build, tests, clippy, `cargo audit` and `cargo deny`; dependency update alerts on | Every pull request shows the results |

## Later

| Item | Note |
|---|---|
| Optional local text cleanup | Remove filler words and apply spoken self-corrections with a local model, opt-in, still fully offline |
| Faster recognition models | Evaluate other local models for lower latency at equal accuracy, using the benchmark |
| Per-app behavior | For example, never auto-type into terminals |
| Signed and notarized releases | A downloadable app for people who do not build from source (needs an Apple Developer ID) |
| Wider hardware testing | Intel Macs and older macOS versions |

Windows and Linux are not planned at this time.
