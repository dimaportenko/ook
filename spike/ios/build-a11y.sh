#!/bin/sh
# PROTOTYPE (ook #23, from the ook #7 script): build the Rust staticlib and the Swift host into OokA11y.app for the
# booted iOS simulator, install and launch it. `./build.sh -autotest` drives it and logs.
set -eu
cd "$(dirname "$0")"
(cd .. && cargo build --release --target aarch64-apple-ios-sim -p book-ios)
APP=build/OokA11y.app
rm -rf build && mkdir -p "$APP"
SDK=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun swiftc -O -target arm64-apple-ios17.0-simulator -sdk "$SDK" \
  -import-objc-header bridge.h A11yHost.swift \
  -L ../target/aarch64-apple-ios-sim/release -lbook_ios \
  -framework UIKit -framework Metal -framework QuartzCore -framework CoreText -framework CoreGraphics \
  -framework CoreFoundation -framework Foundation -framework Security -framework IOSurface \
  -framework CoreVideo -framework AVFoundation -framework CoreMedia -framework AudioToolbox \
  -o "$APP/OokA11y"
sed -e "s/dev.ook.spike/dev.ook.a11y/" -e "s/OokSpike/OokA11y/g" Info.plist > "$APP/Info.plist"
codesign -s - --force "$APP" >/dev/null 2>&1
xcrun simctl install booted "$APP"
xcrun simctl terminate booted dev.ook.a11y >/dev/null 2>&1 || true
xcrun simctl launch --terminate-running-process --stdout="$PWD/../voiceover/ios-out.txt" --stderr="$PWD/../voiceover/ios-err.txt" booted dev.ook.a11y "$@"
