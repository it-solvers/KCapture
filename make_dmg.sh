#!/bin/sh
# 설치 파일(target/KCapture-<버전>-arm64.dmg)을 만든다. 열어서 K캡처를 응용 프로그램 폴더로
# 끌어 놓으면 설치된다. 애플 실리콘 맥 전용이며 Apple의 정식 서명·공증은 하지 않는다.
set -eu
cd "$(dirname "$0")"

sh make_app.sh

version=$(cargo pkgid -p KCapture | sed 's/.*[#@]//')
dmg="target/KCapture-$version-arm64.dmg"
stage=target/dmg
rm -rf "$stage" "$dmg"
mkdir -p "$stage"
cp -R target/KCapture.app "$stage/KCapture.app"
ln -s /Applications "$stage/Applications"
cp installer/guide.html "$stage/K캡처 사용 안내.html"
hdiutil create -quiet -volname "K캡처" -srcfolder "$stage" -format UDZO "$dmg"
rm -rf "$stage"
hdiutil verify -quiet "$dmg"
codesign --verify --strict target/KCapture.app
echo "만들었습니다: $PWD/$dmg"
