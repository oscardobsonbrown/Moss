#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

# 1. Build and stage Rust FFI library for real iOS arm64 hardware (release)
./scripts/build-ios-ffi.sh aarch64-apple-ios release

# 2. Archive into Xcode's standard Archives directory so Organizer opens it cleanly
DATE_DIR="$(date +%Y-%m-%d)"
STAMP="$(date +%Y-%m-%d_%H-%M-%S)"
ARCHIVE_DIR="${HOME}/Library/Developer/Xcode/Archives/${DATE_DIR}"
ARCHIVE_PATH="${ARCHIVE_DIR}/MossMobile ${STAMP}.xcarchive"
mkdir -p "${ARCHIVE_DIR}"

echo "Archiving MossMobile (app.moss.mobile) -> ${ARCHIVE_PATH}..."
xcodebuild archive \
  -project ios/MossMobile/MossMobile.xcodeproj \
  -scheme MossMobile \
  -configuration Release \
  -destination "generic/platform=iOS" \
  -derivedDataPath target/ios-derived \
  -archivePath "${ARCHIVE_PATH}" \
  -allowProvisioningUpdates

echo "Archive created: ${ARCHIVE_PATH}"
open "${ARCHIVE_PATH}"
