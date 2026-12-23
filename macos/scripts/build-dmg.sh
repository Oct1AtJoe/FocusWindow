#!/usr/bin/env bash
set -euo pipefail

MODE="universal"
ARCH=""
APP_VERSION="1.2.0"
BUNDLE_ID="io.github.oct1atjoe.focuswindow"
APP_NAME="Focus Window"

usage() {
  cat <<'EOF'
Usage: build-dmg.sh [--universal | --arch <arm64|x86_64>]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --universal)
      MODE="universal"
      shift
      ;;
    --arch)
      if [[ $# -lt 2 ]]; then
        echo "Error: --arch requires an argument (arm64 or x86_64)" >&2
        exit 1
      fi
      MODE="single"
      ARCH="$2"
      if [[ "$ARCH" != "arm64" && "$ARCH" != "x86_64" ]]; then
        echo "Error: unsupported arch '$ARCH' (expected arm64 or x86_64)" >&2
        exit 1
      fi
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown argument '$1'" >&2
      usage >&2
      exit 1
      ;;
  esac
done

for tool in swift lipo sips iconutil codesign hdiutil ditto; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Error: required macOS build tool '$tool' not found in PATH" >&2
    exit 1
  fi
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$MACOS_DIR/.." && pwd)"
DIST_DIR="$MACOS_DIR/dist"
APP_DIR="$DIST_DIR/${APP_NAME}.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_BIN_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
ICON_SRC="$REPO_ROOT/src/assets/focus-window.png"

TMP_WORK="$(mktemp -d)"
cleanup() {
  rm -rf "$TMP_WORK"
}
trap cleanup EXIT

mkdir -p "$DIST_DIR"
rm -rf "$APP_DIR"
mkdir -p "$MACOS_BIN_DIR" "$RESOURCES_DIR"

echo "==> Swift toolchain:"
swift --version

cd "$MACOS_DIR"

if [[ "$MODE" == "universal" ]]; then
  echo "==> Building Release binary (arm64)..."
  swift build -c release --arch arm64
  ARM64_BIN_DIR="$(swift build -c release --arch arm64 --show-bin-path)"
  ARM64_BIN="$ARM64_BIN_DIR/FocusWindow"

  echo "==> Building Release binary (x86_64)..."
  swift build -c release --arch x86_64
  X86_64_BIN_DIR="$(swift build -c release --arch x86_64 --show-bin-path)"
  X86_64_BIN="$X86_64_BIN_DIR/FocusWindow"

  echo "==> Creating universal binary with lipo..."
  lipo -create "$ARM64_BIN" "$X86_64_BIN" -output "$MACOS_BIN_DIR/FocusWindow"
  lipo -info "$MACOS_BIN_DIR/FocusWindow"
  ARTIFACT_SUFFIX="universal"
else
  echo "==> Building Release binary ($ARCH)..."
  swift build -c release --arch "$ARCH"
  SINGLE_BIN_DIR="$(swift build -c release --arch "$ARCH" --show-bin-path)"
  cp "$SINGLE_BIN_DIR/FocusWindow" "$MACOS_BIN_DIR/FocusWindow"
  lipo -info "$MACOS_BIN_DIR/FocusWindow"
  ARTIFACT_SUFFIX="$ARCH"
fi

chmod +x "$MACOS_BIN_DIR/FocusWindow"

if [[ -f "$ICON_SRC" ]]; then
  echo "==> Generating AppIcon.icns from $ICON_SRC..."
  ICONSET_DIR="$TMP_WORK/AppIcon.iconset"
  mkdir -p "$ICONSET_DIR"
  sips -z 16 16     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16.png" >/dev/null
  sips -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16@2x.png" >/dev/null
  sips -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32.png" >/dev/null
  sips -z 64 64     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32@2x.png" >/dev/null
  sips -z 128 128   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128.png" >/dev/null
  sips -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null
  sips -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256.png" >/dev/null
  sips -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null
  sips -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512.png" >/dev/null
  sips -z 1024 1024 "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512@2x.png" >/dev/null
  iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns"
else
  echo "Warning: icon source '$ICON_SRC' not found; skipping AppIcon.icns" >&2
fi

cat > "$CONTENTS_DIR/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>FocusWindow</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${APP_VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${APP_VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.productivity</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSAccessibilityUsageDescription</key>
    <string>Focus Window 仅使用辅助功能权限贴合管理微信与 QQ 窗口位置及读取标题未读数，绝不申请屏幕录制权限或读取聊天正文。</string>
    <key>NSAppleEventsUsageDescription</key>
    <string>Focus Window 仅在用户主动操作时用于启动与切换微信或 QQ 应用窗口。</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

echo "==> Ad-hoc signing ${APP_DIR}..."
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

ZIP_PATH="$DIST_DIR/FocusWindow-macOS-${ARTIFACT_SUFFIX}.app.zip"
DMG_PATH="$DIST_DIR/FocusWindow-macOS-${ARTIFACT_SUFFIX}.dmg"
rm -f "$ZIP_PATH" "$DMG_PATH"

echo "==> Packaging ${ZIP_PATH}..."
ditto -c -k --sequesterRsrc --keepParent "$APP_DIR" "$ZIP_PATH"

echo "==> Packaging ${DMG_PATH}..."
DMG_STAGE="$TMP_WORK/dmg-stage"
mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/"
ln -s /Applications "$DMG_STAGE/Applications"
hdiutil create \
  -volname "$APP_NAME" \
  -srcfolder "$DMG_STAGE" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

echo "==> Done:"
ls -lh "$APP_DIR" "$ZIP_PATH" "$DMG_PATH"
