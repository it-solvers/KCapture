#!/bin/sh
# 우분투(x64, X11)용 설치 파일(target/KCapture-<버전>-ubuntu-x64.deb)을 우분투에서 만든다.
# 필요한 것은 .github/workflows/linux.yml의 설치 목록에 있다. FFmpeg는 함께 넣지 않고
# 우분투의 ffmpeg 패키지를 쓴다.
set -eu
cd "$(dirname "$0")"
root=$PWD

# 만든 컴퓨터의 폴더 경로가 실행 파일에 남지 않게 바꿔 적는다.
export RUSTFLAGS="--remap-path-prefix=$root=/KCapture --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/home -C strip=symbols"
cargo build --release -p KCapture --features tauri/custom-protocol

version=$(cargo pkgid -p KCapture | sed 's/.*[#@]//')
binary="${CARGO_TARGET_DIR:-target}/release/KCapture"
stage="$root/target/deb"
output="$root/target/KCapture-$version-ubuntu-x64.deb"
rm -rf "$stage" "$output"
doc="$stage/usr/share/doc/kcapture"
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/applications" \
    "$stage/usr/share/icons/hicolor/256x256/apps" "$doc"
install -m 755 "$binary" "$stage/usr/bin/kcapture"
install -m 644 crates/app/icons/icon.png "$stage/usr/share/icons/hicolor/256x256/apps/kcapture.png"
install -m 644 LICENSE "$doc/KCapture-LICENSE.txt"
python3 -I licenses.py "$doc/Rust-libraries.txt" x86_64-unknown-linux-gnu

cat > "$stage/usr/share/applications/kcapture.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=KCapture
Name[ko]=K캡처
Comment[ko]=화면·스크롤·동영상 캡처
Exec=kcapture
Icon=kcapture
Terminal=false
Categories=Utility;Graphics;
DESKTOP

size=$(du -sk "$stage/usr" | cut -f1)
cat > "$stage/DEBIAN/control" <<CONTROL
Package: kcapture
Version: $version
Architecture: amd64
Maintainer: IT Solvers <it-solvers@users.noreply.github.com>
Installed-Size: $size
Depends: libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, libayatana-appindicator3-1, libxdo3, ffmpeg, pulseaudio-utils, xdg-utils, libglib2.0-bin
Recommends: gnome-session-bin
Section: graphics
Priority: optional
Homepage: https://github.com/it-solvers/KCapture
Description: K캡처 - 화면, 스크롤, 동영상 캡처
 X11(Ubuntu on Xorg) 화면에서 동작합니다. 비상업적 사용만 허용합니다.
CONTROL

dpkg-deb --root-owner-group --build "$stage" "$output" >/dev/null
rm -rf "$stage"
echo "만들었습니다: $output"
