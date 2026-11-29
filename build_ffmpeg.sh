#!/bin/sh
# 앱에 함께 넣는 FFmpeg를 공식 소스로 만든다(애플 실리콘 맥에서 실행).
#
#   sh build_ffmpeg.sh          macOS용 → target/ffmpeg
#   sh build_ffmpeg.sh windows  Windows(x64)용 → target/ffmpeg-windows (mingw-w64와 nasm 필요)
#
# K캡처가 쓰는 기능만 넣는다. 기능이 늘면(예: 소리) 아래 목록에 더한다.
# 소스를 받을 때만 네트워크를 쓴다.
set -eu
cd "$(dirname "$0")"

FFMPEG_VERSION=9.1
FFMPEG_SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
FFMPEG_URL="https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
X264_URL=https://code.videolan.org/videolan/x264.git
# x264의 stable 가지에서 고른 판
X264_COMMIT=b35605ace3ddf7c1a5d67a2eb553f034aef41d55

work="$PWD/target/ffmpeg-build"
prefix="$work/prefix"
out="$PWD/target/ffmpeg"
jobs=$(sysctl -n hw.ncpu)
target=${1:-mac}
cross=x86_64-w64-mingw32-
# 앱이 지원하는 가장 낮은 macOS
export MACOSX_DEPLOYMENT_TARGET=13.0

[ "$(uname -m)" = arm64 ] || { echo "애플 실리콘 맥에서만 만듭니다" >&2; exit 1; }
case $target in
mac) exe= ;;
windows)
    exe=.exe
    command -v "${cross}gcc" >/dev/null || { echo "mingw-w64가 필요합니다: brew install mingw-w64" >&2; exit 1; }
    command -v nasm >/dev/null || { echo "nasm이 필요합니다: brew install nasm" >&2; exit 1; }
    prefix="$work/prefix-windows"
    out="$PWD/target/ffmpeg-windows"
    ;;
*) echo "알 수 없는 대상: $target" >&2; exit 1 ;;
esac
command -v pkg-config >/dev/null || { echo "pkg-config가 필요합니다: brew install pkgconf" >&2; exit 1; }
mkdir -p "$work"

archive="$work/ffmpeg-$FFMPEG_VERSION.tar.xz"
[ -f "$archive" ] || curl -fL --retry 3 -o "$archive" "$FFMPEG_URL"
echo "$FFMPEG_SHA256  $archive" | shasum -a 256 -c -

x264="$work/x264"
if [ ! -d "$x264/.git" ]; then
    git init -q "$x264"
    git -C "$x264" remote add origin "$X264_URL"
fi
git -C "$x264" cat-file -e "$X264_COMMIT^{commit}" 2>/dev/null ||
    git -C "$x264" fetch -q --depth 1 origin "$X264_COMMIT"
git -C "$x264" checkout -q --force "$X264_COMMIT"

if [ "$target" = windows ]; then
    # macOS용 빌드 결과와 섞이지 않게 따로 풀어서 만든다.
    source="$work/windows"
    rm -rf "$prefix" "$source"
    mkdir -p "$source/x264"
    git -C "$x264" archive "$X264_COMMIT" | tar -x -C "$source/x264"
    x264="$source/x264"
else
    source="$work"
    rm -rf "$prefix" "$source/ffmpeg-$FFMPEG_VERSION"
fi
tar -xf "$archive" -C "$source"

echo "== x264"
(
    cd "$x264"
    if [ "$target" = windows ]; then
        ./configure --prefix="$prefix" --enable-static --disable-cli --disable-opencl \
            --host=x86_64-w64-mingw32 --cross-prefix="$cross"
    else
        ./configure --prefix="$prefix" --enable-static --enable-pic --disable-cli --disable-opencl
        make clean >/dev/null
    fi
    make -j"$jobs"
    make install
)

# 라이선스 고지에 그대로 적는다.
options="--enable-gpl --enable-libx264
--disable-autodetect --disable-everything --disable-network --disable-doc --disable-debug --disable-ffplay
--enable-protocol=file,pipe
--enable-demuxer=rawvideo,mov,pcm_s16le
--enable-muxer=mp4,null
--enable-decoder=rawvideo,h264,pcm_s16le,aac
--enable-encoder=libx264,wrapped_avframe,aac,pcm_s16le
--enable-parser=h264,aac
--enable-bsf=h264_mp4toannexb,extract_extradata,aac_adtstoasc
--enable-filter=crop,scale,format,null,aresample,aformat,anull,atrim,amix,alimiter"

echo "== FFmpeg"
(
    cd "$source/ffmpeg-$FFMPEG_VERSION"
    # 이 컴퓨터에 설치된 다른 라이브러리는 찾지 않고 방금 만든 x264만 쓴다.
    # shellcheck disable=SC2086
    # 설치하지 않으므로 prefix는 쓰지 않는다. 만든 컴퓨터의 경로가 남지 않게 정해 둔 값을 준다.
    platform=
    if [ "$target" = windows ]; then
        # 다른 DLL 없이 실행되도록 모두 정적으로 묶는다.
        platform="--arch=x86_64 --target-os=mingw32 --cross-prefix=$cross --pkg-config=pkg-config
            --extra-ldflags=-static"
    fi
    PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" ./configure --prefix=/kcapture \
        --pkg-config-flags=--static $platform $options
    make -j"$jobs"
)

built="$source/ffmpeg-$FFMPEG_VERSION"
# 함께 배포할 때 필요한 다른 라이브러리가 없어야 한다.
for program in ffmpeg ffprobe; do
    if [ "$target" = windows ]; then
        # mingw가 따로 넣어야 하는 DLL이 있으면 안 된다.
        needs=$("${cross}objdump" -p "$built/$program.exe" | grep "DLL Name" |
            grep -iE 'lib(gcc|stdc|winpthread|x264|iconv)|zlib' || true)
    else
        needs=$(otool -L "$built/$program" | tail -n +2 | grep -vE '^[[:space:]]+(/usr/lib/|/System/)' || true)
    fi
    if [ -n "$needs" ]; then
        echo "$needs" >&2
        echo "$program이 시스템에 없는 라이브러리에 기댑니다" >&2
        exit 1
    fi
done

rm -rf "$out"
mkdir -p "$out/licenses"
cp "$built/ffmpeg$exe" "$built/ffprobe$exe" "$out/"
cp "$built/COPYING.GPLv2" "$out/licenses/FFmpeg-GPLv2.txt"
cp "$x264/COPYING" "$out/licenses/x264-GPLv2.txt"
cat > "$out/licenses/NOTICE.txt" <<NOTICE
K캡처에 함께 들어 있는 프로그램

K캡처는 영상을 만들 때 아래 프로그램을 별도 실행 파일(ffmpeg)로 실행합니다.
두 프로그램에는 GNU General Public License(GPL) 2판 이상이 적용됩니다.
라이선스 전문은 같은 폴더의 파일에 있습니다.

1. FFmpeg $FFMPEG_VERSION (https://ffmpeg.org)
   소스: $FFMPEG_URL
   SHA-256: $FFMPEG_SHA256

2. x264 (https://www.videolan.org/developers/x264.html)
   소스: $X264_URL
   판: $X264_COMMIT

만든 방법: K캡처 저장소의 build_ffmpeg.sh
https://github.com/it-solvers/KCapture
FFmpeg 설정:
$options
NOTICE
echo "만들었습니다: $out/ffmpeg$exe"
