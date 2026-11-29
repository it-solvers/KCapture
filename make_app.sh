#!/bin/sh
# 설치 없이 실행하는 macOS 앱 묶음(target/KCapture.app)을 만든다.
set -eu
cd "$(dirname "$0")"

# 함께 넣을 FFmpeg가 없거나 만드는 방법이 바뀌었으면 공식 소스로 만든다.
[ -x target/ffmpeg/ffmpeg ] && [ ! build_ffmpeg.sh -nt target/ffmpeg/ffmpeg ] || sh build_ffmpeg.sh

# 만든 컴퓨터의 폴더 경로(사용자 이름 포함)가 실행 파일에 남지 않게 바꿔 적는다.
export RUSTFLAGS="--remap-path-prefix=$PWD=/KCapture --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/home"
# custom-protocol은 배포용 방식이다. 없으면 개발용으로 만들어져 폴더 경로가 함께 들어간다.
cargo build --release -p KCapture --features tauri/custom-protocol

version=$(cargo pkgid -p KCapture | sed 's/.*[#@]//')
app=target/KCapture.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/KCapture "$app/Contents/MacOS/KCapture"
cp target/ffmpeg/ffmpeg "$app/Contents/Resources/ffmpeg"
cp -R target/ffmpeg/licenses "$app/Contents/Resources/licenses"
python3 -I licenses.py "$app/Contents/Resources/licenses/Rust-libraries.txt"
cp LICENSE "$app/Contents/Resources/licenses/KCapture-LICENSE.txt"
cp crates/app/icons/icon.icns "$app/Contents/Resources/AppIcon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.itsolvers.kcapture</string>
    <key>CFBundleName</key><string>KCapture</string>
    <key>CFBundleDisplayName</key><string>K캡처</string>
    <key>CFBundleExecutable</key><string>KCapture</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHumanReadableCopyright</key><string>© 2026 아이티해결단(이혁)</string>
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
if ! security find-identity -p codesigning | grep -q "\"$identity\""; then
    echo "주의: '$identity' 인증서가 없어 임시 서명합니다. 다시 빌드하면 권한을 다시 허용해야 합니다."
    identity=-
fi
# 안에 든 실행 파일을 먼저 서명한 다음 앱 묶음을 서명한다.
codesign --force --sign "$identity" "$app/Contents/Resources/ffmpeg"
codesign --force --sign "$identity" "$app"
echo "만들었습니다: $PWD/$app"
