#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
profile="${1:-release}"
version="${MOSS_VERSION:-0.1.0}"
if ! printf '%s\n' "$version" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'; then
    printf '%s\n' "MOSS_VERSION must be a stable semantic version." >&2
    exit 1
fi
locked=""
if [ "${CI:-}" = true ] || [ "${GITHUB_ACTIONS:-}" = true ]; then
    locked="--locked"
fi
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"
export CMAKE_OSX_DEPLOYMENT_TARGET="${CMAKE_OSX_DEPLOYMENT_TARGET:-14.0}"
if [ "$profile" = debug ]; then
    env -u MOSS_VERSION cargo build $locked -p moss -p moss-mcp -p moss-updater
else
    env -u MOSS_VERSION cargo build $locked --profile "$profile" -p moss -p moss-mcp -p moss-updater
fi
app="dist/Moss.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$profile/moss" "$app/Contents/MacOS/Moss"
cp "target/$profile/moss-mcp" "$app/Contents/MacOS/moss-mcp"
cp "target/$profile/moss-update-helper" "$app/Contents/MacOS/moss-update-helper"
audio_helper="target/$profile/moss-audio-helper"
if [ ! -f "$audio_helper" ]; then
    audio_helper=$(ls -t target/"$profile"/build/moss-audio-*/out/moss-audio-helper 2>/dev/null | head -n 1 || true)
fi
if [ -z "$audio_helper" ] || [ ! -f "$audio_helper" ]; then
    printf '%s\n' "Expected moss-audio-helper binary was not found under target/$profile." >&2
    exit 1
fi
cp "$audio_helper" "$app/Contents/MacOS/moss-audio-helper"
cp crates/moss-app/assets/Moss.icns "$app/Contents/Resources/Moss.icns"
cp crates/moss-app/assets/Assets.car "$app/Contents/Resources/Assets.car"
cp crates/moss-app/assets/fonts/OFL.txt "$app/Contents/Resources/Geist-OFL.txt"
cp crates/moss-app/assets/fonts/LICENSE.txt "$app/Contents/Resources/Geist-LICENSE.txt"
cp crates/moss-app/assets/phosphor/LICENSE "$app/Contents/Resources/Phosphor-MIT.txt"
cp crates/moss-app/assets/emoji/LICENSE-UNICODE.txt "$app/Contents/Resources/Unicode-LICENSE.txt"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Moss</string>
<key>CFBundleIdentifier</key><string>app.moss.desktop</string>
<key>CFBundleName</key><string>Moss</string>
<key>CFBundleDisplayName</key><string>Moss</string>
<key>CFBundleIconFile</key><string>Moss</string>
<key>CFBundleIconName</key><string>Moss</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSSupportsAutomaticTermination</key><false/>
<key>NSMicrophoneUsageDescription</key><string>Moss records your microphone locally to transcribe meetings and discussions.</string>
<key>NSSpeechRecognitionUsageDescription</key><string>Moss uses on-device speech recognition to transcribe your recordings locally.</string>
<key>NSAudioCaptureUsageDescription</key><string>Moss captures system audio locally so other participants on calls appear in your meeting transcript.</string>
</dict></plist>
PLIST
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $version" "$app/Contents/Info.plist"
if [ -n "${MOSS_UPDATE_PUBLIC_KEY:-}" ]; then
    /usr/libexec/PlistBuddy -c "Add :MossUpdatePublicKey string $MOSS_UPDATE_PUBLIC_KEY" "$app/Contents/Info.plist"
fi
entitlements="scripts/moss-entitlements.plist"
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
    if [ -n "${APPLE_SIGNING_KEYCHAIN:-}" ]; then
        codesign --force --options runtime --timestamp --keychain "$APPLE_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-mcp"
        codesign --force --options runtime --timestamp --keychain "$APPLE_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-update-helper"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --keychain "$APPLE_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-audio-helper"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --keychain "$APPLE_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/Moss"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --keychain "$APPLE_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app"
    else
        codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-mcp"
        codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-update-helper"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/moss-audio-helper"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/Moss"
        codesign --force --options runtime --timestamp --entitlements "$entitlements" --sign "$APPLE_SIGNING_IDENTITY" "$app"
    fi
    codesign --verify --deep --strict --verbose=2 "$app"
    printf '%s\n' "Built $app (Developer ID signed)."
else
    codesign --force --sign - "$app/Contents/MacOS/moss-mcp"
    codesign --force --sign - "$app/Contents/MacOS/moss-update-helper"
    codesign --force --entitlements "$entitlements" --sign - "$app/Contents/MacOS/moss-audio-helper"
    codesign --force --entitlements "$entitlements" --sign - "$app/Contents/MacOS/Moss"
    codesign --force --entitlements "$entitlements" --sign - "$app"
    printf '%s\n' "Built $app (local, ad hoc signature)."
fi
if [ "${CI:-}" != true ] && [ "${GITHUB_ACTIONS:-}" != true ]; then
    scripts/install-macos.sh "$app" /Applications/Moss.app
fi
