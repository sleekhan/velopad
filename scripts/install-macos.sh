#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
SRC_APP="$ROOT_DIR/dist/VeloPad.app"
DEST_APP="/Applications/VeloPad.app"

if [ ! -d "$SRC_APP" ]; then
    echo "Error: $SRC_APP not found. Run ./scripts/build-docker.sh first."
    exit 1
fi

echo "==> Installing VeloPad.app to $DEST_APP..."
rm -rf "$DEST_APP"
cp -R "$SRC_APP" "$DEST_APP"

echo "==> Signing VeloPad.app (ad-hoc)..."
codesign --force --deep --sign - "$DEST_APP"
xattr -dr com.apple.quarantine "$DEST_APP" 2>/dev/null || true
touch "$DEST_APP"

echo "==> Registering VeloPad.app with macOS LaunchServices (Finder 'Open With' & Services)..."
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [ -x "$LSREGISTER" ]; then
    "$LSREGISTER" -f "$DEST_APP"
fi

# Refresh macOS Services menu & Finder icon cache
/System/Library/CoreServices/pbs -flush 2>/dev/null || true
/System/Library/CoreServices/pbs -update 2>/dev/null || true
killall Finder 2>/dev/null || true

echo "==> Installed successfully!"
echo "    - Finder: Right-click any text/code file -> 'Open With' -> 'VeloPad'"
echo "    - Default app: Finder -> Get Info (Cmd+I) -> Open with: VeloPad -> Change All..."
echo "    - CLI: open -a VeloPad <file>"
