#!/bin/bash
# Sign the macOS download on the release runner. Build jobs use ad-hoc signing
# so compiling and testing pull requests never needs the project's private key.
# The input must be the archive produced by this run's trusted macOS build.
set -euo pipefail
umask 077

archive=${1:?expected the macOS build archive}
fingerprint=${MACOS_SIGNING_CERT_SHA1:?missing project certificate fingerprint}
work=$(mktemp -d)
keychain="$work/signing.keychain-db"
cleanup() {
    if [[ -f "$keychain" ]]; then
        security delete-keychain "$keychain"
    fi
    rm -rf "$work"
}
trap cleanup EXIT

ditto -x -k "$archive" "$work/unpacked"
app="$work/unpacked/LiveSplit One.app"
identifier='identifier "org.LiveSplit.LiveSplitOne"'
codesign --verify --strict -R="$identifier" "$app"

# Limit private-key access to this single-purpose keychain on the disposable
# runner. Selecting the pinned certificate also catches accidental key rotation.
keychain_password=$(openssl rand -hex 32)
security create-keychain -p "$keychain_password" "$keychain"
security unlock-keychain -p "$keychain_password" "$keychain"
# On macOS 15, codesign also consults the user's search list when given an
# explicit keychain. Keep the existing quoted paths; delete-keychain removes
# our entry during cleanup.
security list-keychains -d user | xargs security list-keychains -d user -s "$keychain"
printf '%s' "${MACOS_SIGNING_P12:?missing project signing identity}" | base64 -D > "$work/identity.p12"
security import "$work/identity.p12" -k "$keychain" -P "${MACOS_SIGNING_P12_PASSWORD:?missing import password}" -x -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_password" "$keychain" > /dev/null

codesign --force --keychain "$keychain" --sign "$fingerprint" "$app"
codesign --verify --strict -R="$identifier and certificate leaf = H\"$fingerprint\"" "$app"
ditto -c -k --sequesterRsrc --keepParent "$app" "$work/signed.zip"
mv "$work/signed.zip" "$archive"
