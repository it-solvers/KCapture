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
    <key>NSSupportsSuddenTermination</key><false/>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key><string>마이크 소리를 녹화 영상에 넣을 때만 사용합니다. 소리는 이 컴퓨터 밖으로 나가지 않습니다.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null
# 개발용 자체 서명 인증서가 있으면 그것으로 서명한다. 다시 빌드해도 macOS가 같은 앱으로
# 인식해 권한이 유지된다. 배포용 서명이 아니다. 없으면 임시 서명을 쓴다.
identity="KCapture Dev"
if security find-identity -p codesigning | grep -q "\"$identity\""; then
    codesign --force --sign "$identity" "$app"
else
    echo "주의: '$identity' 인증서가 없어 임시 서명합니다. 다시 빌드하면 권한을 다시 허용해야 합니다."
    codesign --force --sign - "$app"
fi
echo "만들었습니다: $PWD/$app"
