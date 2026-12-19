#!/bin/zsh
# Create a stable local code-signing identity. Run once (optional but recommended).
#
# Why: an ad-hoc signature identifies the app by its build hash, so every rebuild looks like a new
# app to macOS and the Accessibility permission is lost. With a fixed certificate macOS identifies
# the app by "certificate + bundle id", and the permission survives rebuilds.
#
# What it does (your login keychain is not touched; no password prompt):
#   1. Creates a self-signed code-signing certificate "WhisperDictate Local Signing" (this Mac only, 10 years)
#   2. Stores it in a separate keychain ~/Library/Keychains/whisperdictate-signing.keychain-db
#      whose random password is kept in ~/.config/whisper-dictate/signing/keychain-pass (mode 600)
#   3. Allows codesign to use the key, so ./bundle.sh can sign without prompts
#
# Never share this keychain or its key. To remove:
#   security delete-keychain ~/Library/Keychains/whisperdictate-signing.keychain-db
#   rm -rf ~/.config/whisper-dictate/signing
set -euo pipefail

NAME="WhisperDictate Local Signing"
KC="$HOME/Library/Keychains/whisperdictate-signing.keychain-db"
DIR="$HOME/.config/whisper-dictate/signing"
SSL=/usr/bin/openssl   # built-in LibreSSL: its .p12 output is always readable by macOS

if [[ -f "$KC" ]] && security find-identity -p codesigning "$KC" | grep -q "$NAME"; then
  echo "Already set up: $NAME"
  exit 0
fi

mkdir -p "$DIR"
chmod 700 "$DIR"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

KC_PASS=$($SSL rand -hex 24)
P12_PASS=$($SSL rand -hex 16)
print -rn -- "$KC_PASS" > "$DIR/keychain-pass"
chmod 600 "$DIR/keychain-pass"

cat > "$TMP/cert.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF

$SSL req -x509 -newkey rsa:2048 -nodes -days 3650 \
  -config "$TMP/cert.cnf" -keyout "$TMP/key.pem" -out "$TMP/cert.pem" 2>/dev/null
$SSL pkcs12 -export -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
  -name "$NAME" -out "$TMP/id.p12" -passout "pass:$P12_PASS"

# Separate keychain: not in the search list, never auto-locks
[[ -f "$KC" ]] && security delete-keychain "$KC"
security create-keychain -p "$KC_PASS" "$KC"
security set-keychain-settings "$KC"
security unlock-keychain -p "$KC_PASS" "$KC"
security import "$TMP/id.p12" -k "$KC" -P "$P12_PASS" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KC_PASS" "$KC" >/dev/null

# The plain private key only existed in the temp folder (deleted on exit); now it lives only in the keychain
security find-identity -p codesigning "$KC" | grep "$NAME"
echo "Done. ./bundle.sh will now sign with \"$NAME\"."
