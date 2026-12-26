#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IOS_RES="${ROOT_DIR}/ios/MossMobile/Resources"
FONTS_DST="${IOS_RES}/Fonts"
XCASSETS="${IOS_RES}/Assets.xcassets"

mkdir -p "${FONTS_DST}" "${XCASSETS}"

# 1. Copy bundled Geist fonts
cp "${ROOT_DIR}/crates/moss-app/assets/fonts/Geist.ttf" "${FONTS_DST}/"
cp "${ROOT_DIR}/crates/moss-app/assets/fonts/Geist-Italic.ttf" "${FONTS_DST}/"
cp "${ROOT_DIR}/crates/moss-app/assets/fonts/GeistSerif.ttf" "${FONTS_DST}/"
cp "${ROOT_DIR}/crates/moss-app/assets/fonts/GeistMono.ttf" "${FONTS_DST}/"
cp "${ROOT_DIR}/crates/moss-app/assets/fonts/GeistMono-Italic.ttf" "${FONTS_DST}/"

# 2. Root Assets.xcassets Contents.json
cat > "${XCASSETS}/Contents.json" <<'EOF'
{
  "info": {
    "author": "xcode",
    "version": 1
  }
}
EOF

# 3. AppIcon from Moss.png
APPICON="${XCASSETS}/AppIcon.appiconset"
mkdir -p "${APPICON}"
cp "${ROOT_DIR}/crates/moss-app/assets/Moss.png" "${APPICON}/Moss-1024.png"
cat > "${APPICON}/Contents.json" <<'EOF'
{
  "images": [
    {
      "filename": "Moss-1024.png",
      "idiom": "universal",
      "platform": "ios",
      "size": "1024x1024"
    }
  ],
  "info": {
    "author": "xcode",
    "version": 1
  }
}
EOF

# 4. Phosphor Regular SVGs as template vector imagesets
PHOSPHOR_SRC="${ROOT_DIR}/crates/moss-app/assets/phosphor/regular"
for svg in "${PHOSPHOR_SRC}"/*.svg; do
  base="$(basename "${svg}" .svg)"
  set_dir="${XCASSETS}/ph-${base}.imageset"
  mkdir -p "${set_dir}"
  cp "${svg}" "${set_dir}/${base}.svg"
  cat > "${set_dir}/Contents.json" <<EOF
{
  "images": [
    {
      "filename": "${base}.svg",
      "idiom": "universal"
    }
  ],
  "info": {
    "author": "xcode",
    "version": 1
  },
  "properties": {
    "preserves-vector-representation": true,
    "template-rendering-intent": "template"
  }
}
EOF
done

echo "Synced fonts, AppIcon, and $(ls "${PHOSPHOR_SRC}"/*.svg | wc -l | tr -d ' ') Phosphor vector icons to ${IOS_RES}"
