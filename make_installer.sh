#!/bin/sh
# 윈도우(x64) 설치 파일(target/KCapture-<버전>-windows-x64-setup.exe)을 애플 실리콘 맥에서 만든다.
# 필요한 것: mingw-w64, nasm, NSIS(makensis). Windows의 정식 코드 서명은 하지 않는다.
#   brew install mingw-w64 nasm makensis
#   rustup target add x86_64-pc-windows-gnu
set -eu
cd "$(dirname "$0")"
root=$PWD
target=x86_64-pc-windows-gnu

command -v makensis >/dev/null || { echo "NSIS가 필요합니다: brew install makensis" >&2; exit 1; }
# 함께 넣을 FFmpeg가 없거나 만드는 방법이 바뀌었으면 공식 소스로 만든다.
[ -f target/ffmpeg-windows/ffmpeg.exe ] && [ ! build_ffmpeg.sh -nt target/ffmpeg-windows/ffmpeg.exe ] ||
    sh build_ffmpeg.sh windows

# 만든 컴퓨터의 폴더 경로(사용자 이름 포함)가 실행 파일에 남지 않게 한다. 윈도우용 연결 파일의
# 기호 이름에는 빌드 폴더 경로가 들어가므로, 이름 없는 임시 폴더에서 만들고 기호를 지운다.
build=/private/tmp/kcapture-windows-build
export RUSTFLAGS="--remap-path-prefix=$root=/KCapture --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/home -C strip=symbols"
CARGO_TARGET_DIR="$build" cargo build --release -p KCapture --target $target --features tauri/custom-protocol

version=$(cargo pkgid -p KCapture | sed 's/.*[#@]//')
stage="$root/target/windows-stage"
output="$root/target/KCapture-$version-windows-x64-setup.exe"
rm -rf "$stage" "$output"
mkdir -p "$stage"
cp "$build/$target/release/KCapture.exe" "$build/$target/release/WebView2Loader.dll" "$stage/"
cp target/ffmpeg-windows/ffmpeg.exe "$stage/"
cp -R target/ffmpeg-windows/licenses "$stage/licenses"
python3 -I licenses.py "$stage/licenses/Rust-libraries.txt" $target
cp LICENSE "$stage/licenses/KCapture-LICENSE.txt"
cp installer/guide-windows.html "$stage/K캡처 사용 안내.html"

if LC_ALL=C grep -a -r -q -e "$HOME" -e "$(id -un)" "$stage"; then
    echo "배포 파일에 이 컴퓨터의 사용자 폴더나 이름이 남아 있습니다" >&2
    exit 1
fi

size=$(du -sk "$stage" | cut -f1)
makensis -V2 -INPUTCHARSET UTF8 -DVERSION="$version" -DSTAGE="$stage" -DOUTPUT="$output" \
    -DICON="$root/crates/app/icons/icon.ico" -DSIZE_KB="$size" installer/windows.nsi
rm -rf "$stage"
echo "만들었습니다: $output"
