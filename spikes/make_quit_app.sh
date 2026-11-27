#!/bin/sh
# 시험 10용 앱 묶음을 만든다. spikes 폴더에서 실행한다.
set -e
B=out/M0Quit.app/Contents
mkdir -p "$B/MacOS"
cp target/debug/s10_quit "$B/MacOS/"
cat > "$B/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.kcapture.m0quit</string>
<key>CFBundleName</key><string>M0Quit</string>
<key>CFBundleExecutable</key><string>s10_quit</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
<key>NSSupportsSuddenTermination</key><false/>
<key>LSMinimumSystemVersion</key><string>13.0</string>
</dict></plist>
PLIST
codesign -s - --force out/M0Quit.app
