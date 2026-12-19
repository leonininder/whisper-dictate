#!/bin/zsh
# Build and package dist/WhisperDictate.app (a menu bar app: no Dock icon)
set -e
cd "$(dirname "$0")"
# Rewrite the home path to ~ at compile time so the binary does not contain your user name (Rust and whisper.cpp C/C++)
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
export CFLAGS="-ffile-prefix-map=$HOME=~"
export CXXFLAGS="-ffile-prefix-map=$HOME=~"
cargo build --release --locked

APP=dist/WhisperDictate.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/whisper-dictate "$APP/Contents/MacOS/whisper-dictate"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>WhisperDictate</string>
  <key>CFBundleDisplayName</key><string>WhisperDictate</string>
  <key>CFBundleIdentifier</key><string>local.whisperdictate</string>
  <key>CFBundleExecutable</key><string>whisper-dictate</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>WhisperDictate uses the microphone to turn your speech into text on this Mac. Audio never leaves your computer. / WhisperDictate 需要麥克風，才能在本機把你說的話轉成文字（不會上傳）。</string>
</dict>
</plist>
PLIST
# Signing: use the stable local certificate from ./setup_signing.sh if it exists (Accessibility
# permission survives rebuilds); otherwise fall back to ad-hoc (permission must be re-granted after each build).
# Hardened runtime (--options runtime) blocks code injection (DYLD_INSERT_LIBRARIES) that could borrow
# the app's Accessibility and microphone permissions; entitlements.plist re-allows only microphone input.
SIGN_OPTS=(--force --deep --options runtime --entitlements entitlements.plist)
NAME="WhisperDictate Local Signing"
KC="$HOME/Library/Keychains/whisperdictate-signing.keychain-db"
PASS_FILE="$HOME/.config/whisper-dictate/signing/keychain-pass"
if [[ -f "$KC" && -f "$PASS_FILE" ]]; then
  security unlock-keychain -p "$(cat "$PASS_FILE")" "$KC"
  codesign "${SIGN_OPTS[@]}" --keychain "$KC" -s "$NAME" "$APP"
  # Lock the signing keychain again right away so other processes cannot sign with the identity
  security lock-keychain "$KC"
  echo "Signed with: $NAME (stable, hardened runtime)"
else
  codesign "${SIGN_OPTS[@]}" -s - "$APP"
  echo "Signed ad-hoc (Accessibility permission resets on every build; run ./setup_signing.sh once to avoid this)"
fi
echo "Done: $APP"
