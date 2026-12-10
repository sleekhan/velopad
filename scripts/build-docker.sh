#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE_NAME="velopad-builder:latest"
TARGET="${1:-aarch64-apple-darwin}"

echo "==> [1/4] Ensuring Docker cross-compilation image ($IMAGE_NAME)..."
if ! docker image inspect "$IMAGE_NAME" >/dev/null 2>&1; then
    docker build -t "$IMAGE_NAME" -f "$ROOT_DIR/docker/Dockerfile.macos" "$ROOT_DIR"
fi

echo "==> [2/4] Compiling VeloPad for $TARGET inside Docker..."
mkdir -p "$ROOT_DIR/target" "$ROOT_DIR/dist"
docker run --rm \
    -v "$ROOT_DIR:/workspace" \
    -v velopad-cargo-cache:/usr/local/cargo/registry \
    -v velopad-cargo-git:/usr/local/cargo/git \
    -w /workspace \
    "$IMAGE_NAME" \
    bash -c "python3 scripts/make_icon.py dist/AppIcon.icns macos/icon_preview.png macos/app_icon_128.png && cargo build --release --target $TARGET"

echo "==> [3/4] Assembling dist/VeloPad.app bundle..."
APP_DIR="$ROOT_DIR/dist/VeloPad.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
cp -f "$ROOT_DIR/target/$TARGET/release/velopad" "$APP_DIR/Contents/MacOS/velopad"
chmod +x "$APP_DIR/Contents/MacOS/velopad"
cp -f "$ROOT_DIR/macos/Info.plist" "$APP_DIR/Contents/Info.plist"
cp -f "$ROOT_DIR/dist/AppIcon.icns" "$APP_DIR/Contents/Resources/AppIcon.icns"
rm -f "$ROOT_DIR/dist/AppIcon.icns"
mkdir -p "$APP_DIR/Contents/Resources/ko.lproj"
cat > "$APP_DIR/Contents/Resources/ko.lproj/ServicesMenu.strings" <<'EOF'
"Open in VeloPad" = "VeloPad에서 열기";
"Open as Workspace in VeloPad" = "VeloPad에서 작업영역으로 열기";
EOF
printf 'APPLVPAD' > "$APP_DIR/Contents/PkgInfo"

echo "==> [4/4] Ad-hoc signing for Apple Silicon (if on macOS)..."
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_DIR"
    echo "    Signed $APP_DIR"
else
    echo "    (codesign not found; run codesign --force --deep --sign - dist/VeloPad.app on macOS)"
fi

echo "==> Build complete: $APP_DIR"
