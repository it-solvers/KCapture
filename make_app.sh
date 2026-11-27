#!/bin/sh
# 설치 없이 실행하는 macOS 앱 묶음(target/KCapture.app)을 만든다.
set -eu
cd "$(dirname "$0")"

cargo build --release -p KCapture

version=$(cargo pkgid -p KCapture | sed 's/.*[#@]//')
app=target/KCapture.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/KCapture "$app/Contents/MacOS/KCapture"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.itsolvers.kcapture</string>
    <key>CFBundleName</key><string>KCapture</string>
    <key>CFBundleDisplayName</key><string>K캡처</string>
    <key>CFBundleExecutable</key><string>KCapture</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null
# 개발자 서명 없이 이 컴퓨터에서만 쓰는 임시 서명이다.
codesign --force --sign - "$app"
echo "만들었습니다: $PWD/$app"
