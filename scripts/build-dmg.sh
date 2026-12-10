#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_SRC="$ROOT_DIR/dist/VeloPad.app"
VERSION="${VERSION:-1.0.0}"
ARCH="${1:-arm64}"
DMG_NAME="VeloPad-${VERSION}-${ARCH}.dmg"
DMG_OUT="$ROOT_DIR/dist/$DMG_NAME"
TMP_DMG="$ROOT_DIR/dist/.tmp_${DMG_NAME}"
STAGE_DIR="$ROOT_DIR/dist/.dmg_stage"
VOL_NAME="VeloPad"

if [ ! -d "$APP_SRC" ]; then
    echo "==> dist/VeloPad.app not found; building via Docker first..."
    if [ "$ARCH" = "x86_64" ]; then
        "$ROOT_DIR/scripts/build-docker.sh" x86_64-apple-darwin
    else
        "$ROOT_DIR/scripts/build-docker.sh" aarch64-apple-darwin
    fi
fi

echo "==> [1/5] Generating DMG background artwork..."
if [ -f "$ROOT_DIR/dist/dmg_bg.png" ]; then
    echo "    Reusing existing dist/dmg_bg.png"
elif docker image inspect velopad-builder:latest >/dev/null 2>&1; then
    docker run --rm \
        -v "$ROOT_DIR:/workspace" \
        -w /workspace \
        velopad-builder:latest \
        python3 scripts/make_dmg_bg.py dist/dmg_bg.png
else
    echo "    Docker image not found; generating locally with python3..."
    python3 "$ROOT_DIR/scripts/make_dmg_bg.py" "$ROOT_DIR/dist/dmg_bg.png"
fi

echo "==> [2/5] Preparing DMG staging folder..."
rm -rf "$STAGE_DIR" "$TMP_DMG" "$DMG_OUT"
mkdir -p "$STAGE_DIR/.background"
cp -R "$APP_SRC" "$STAGE_DIR/VeloPad.app"
ln -s /Applications "$STAGE_DIR/Applications"
cp "$ROOT_DIR/dist/dmg_bg.png" "$STAGE_DIR/.background/bg.png"
cp "$APP_SRC/Contents/Resources/AppIcon.icns" "$STAGE_DIR/.VolumeIcon.icns"
rm -f "$ROOT_DIR/dist/dmg_bg.png"

# Ensure app inside staging is cleanly ad-hoc signed and free of quarantine flags
codesign --force --deep --sign - "$STAGE_DIR/VeloPad.app"
xattr -dr com.apple.quarantine "$STAGE_DIR/VeloPad.app" 2>/dev/null || true

echo "==> [3/5] Creating writable DMG image..."
hdiutil create \
    -volname "$VOL_NAME" \
    -srcfolder "$STAGE_DIR" \
    -ov \
    -format UDRW \
    -fs HFS+ \
    "$TMP_DMG" >/dev/null

echo "==> [4/5] Applying custom volume icon & Finder layout..."
MOUNT_OUT="$(hdiutil attach -readwrite -noverify -noautoopen "$TMP_DMG")"
MOUNT_DIR="$(echo "$MOUNT_OUT" | awk '/\/Volumes\// {for(i=3;i<=NF;i++) printf "%s%s", $i, (i<NF?" ":""); print ""}' | head -n 1)"
DEV_NODE="$(echo "$MOUNT_OUT" | awk '/^\/dev\// {print $1; exit}')"

if [ -n "$MOUNT_DIR" ] && [ -d "$MOUNT_DIR" ]; then
    # Mark custom volume icon attribute if SetFile is available
    if command -v SetFile >/dev/null 2>&1; then
        SetFile -a C "$MOUNT_DIR" 2>/dev/null || true
    fi

    # Style Finder window layout (best-effort; skipped cleanly in headless sessions)
    osascript <<EOF 2>/dev/null || true
tell application "Finder"
    tell disk "$VOL_NAME"
        open
        set current view of container window to icon view
        set toolbar visible of container window to false
        set statusbar visible of container window to false
        set the bounds of container window to {240, 180, 880, 580}
        set viewOptions to the icon view options of container window
        set arrangement of viewOptions to not arranged
        set icon size of viewOptions to 96
        set background picture of viewOptions to file ".background:bg.png"
        set position of item "VeloPad.app" of container window to {160, 192}
        set position of item "Applications" of container window to {480, 192}
        close
        open
        update without registering applications
        delay 1
        close
    end tell
end tell
EOF
    sync
    hdiutil detach "$DEV_NODE" -quiet || hdiutil detach "$DEV_NODE" -force -quiet
fi

echo "==> [5/5] Compressing final UDZO DMG & verifying..."
hdiutil convert "$TMP_DMG" \
    -format UDZO \
    -imagekey zlib-level=9 \
    -ov \
    -o "$DMG_OUT" >/dev/null

rm -rf "$STAGE_DIR" "$TMP_DMG"

hdiutil verify "$DMG_OUT" >/dev/null
shasum -a 256 "$DMG_OUT" > "${DMG_OUT}.sha256"

echo "==> DMG ready: $DMG_OUT"
ls -lh "$DMG_OUT" "${DMG_OUT}.sha256"
cat "${DMG_OUT}.sha256"
