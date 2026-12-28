#!/bin/sh
# 설치한 K캡처를 가상 화면(Xvfb)에서 켜 보는 시험. 결과 그림과 기록을 smoke/에 남긴다.
# 빌드 서버에서 dbus-run-session 안에서 실행한다.
set -eu
out="$PWD/smoke"
mkdir -p "$out"
export DISPLAY=:99 XDG_RUNTIME_DIR="$(mktemp -d)"
unset WAYLAND_DISPLAY || true

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
mutter --x11 >"$out/mutter.log" 2>&1 &
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=test >/dev/null
pactl set-default-sink test
sleep 3
xsetroot -solid '#336699'

fail() { echo "실패: $1" >&2; cat "$out/app.log" >&2 || true; exit 1; }

# --out은 저장할 폴더다.
kcapture shot --out "$out/shot" --no-clipboard || fail "명령줄 캡처"
[ "$(identify -format %wx%h "$out"/shot/*.png)" = 1280x800 ] || fail "캡처 크기"

kcapture >"$out/app.log" 2>&1 &
app=$!
sleep 6
kill -0 $app || fail "앱이 바로 끝남"
import -window root "$out/1-start.png"

# 영역 선택: 끌어서 고르고 Space로 저장
xdotool key alt+shift+1
sleep 5
import -window root "$out/2-select.png"
xdotool mousemove 200 150 mousedown 1 mousemove 600 450 mouseup 1
sleep 1
import -window root "$out/3-selected.png"
xdotool key space
sleep 4
import -window root "$out/4-saved.png"

# 영상 녹화: 영역을 고르고 시작해 8초 녹화한 뒤 정지
xdotool key alt+shift+5
sleep 5
xdotool mousemove 100 100 mousedown 1 mousemove 740 580 mouseup 1
sleep 4
import -window root "$out/5-record-ready.png"
xdotool key alt+shift+5
sleep 8
import -window root "$out/6-recording.png"
xdotool mousemove 300 300 click 1
sleep 3
xdotool key alt+shift+5
sleep 8
import -window root "$out/7-record-saved.png"
kill -0 $app || fail "녹화 뒤 앱이 끝남"

folder="$HOME/Pictures/K캡처"
ls -l "$folder" | tee "$out/files.txt"
ls "$folder"/*.png >/dev/null || fail "영역 캡처 파일이 없음"
video=$(ls "$folder"/*.mp4 | head -1)
[ -n "$video" ] || fail "영상 파일이 없음"
ffprobe -v error -show_entries stream=codec_name,width,height -show_entries format=duration "$video" | tee "$out/video.txt"
grep -q codec_name=aac "$out/video.txt" || fail "영상에 소리 없음"
ffmpeg -v error -ss 3 -i "$video" -frames:v 1 "$out/8-video-frame.png"
cp "$folder"/*.png "$out/" 2>/dev/null || true
cp "$video" "$out/record.mp4"

# 스크롤 캡처: 긴 글 창을 띄우고 Space를 세 번 눌러 이어 붙인다
seq -f '%g번째 줄: 스크롤 캡처 시험' 1 300 >"$out/long.txt"
pkill -f "처음 실행" || true
zenity --text-info --filename="$out/long.txt" --width=600 --height=600 --title=long >/dev/null 2>&1 &
sleep 4
xdotool search --name '^long$' windowmove 20 60 || true
sleep 2
import -window root "$out/9-long.png"
before=$(ls "$folder"/*.png | wc -l)
xdotool key alt+shift+4
sleep 5
xdotool mousemove 100 200 mousedown 1 mousemove 560 600 mouseup 1
sleep 4
import -window root "$out/10-scroll-ready.png"
for i in 1 2 3; do xdotool key space; sleep 4; done
import -window root "$out/11-scrolled.png"
xdotool key alt+shift+4
sleep 8
import -window root "$out/12-scroll-saved.png"
[ "$(ls "$folder"/*.png | wc -l)" -gt "$before" ] || fail "스크롤 캡처 파일이 없음"
newest=$(ls -t "$folder"/*.png | head -1)
cp "$newest" "$out/13-scroll-result.png"
identify -format '스크롤 결과 %wx%h\n' "$newest" | tee -a "$out/files.txt"
kill $app
echo "시험 통과"
