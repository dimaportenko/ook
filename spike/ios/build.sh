#!/bin/sh
# PROTOTYPE (ook #7): build the Rust staticlib and the Swift host into OokSpike.app for the
# booted iOS simulator, install and launch it. `./build.sh -autotest` drives it and logs.
set -eu
cd "$(dirname "$0")"
(cd .. && cargo build --release --target aarch64-apple-ios-sim -p book-ios)
APP=build/OokSpike.app
rm -rf build && mkdir -p "$APP"
SDK=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun swiftc -O -target arm64-apple-ios17.0-simulator -sdk "$SDK" \
  -import-objc-header bridge.h Host.swift \
  -L ../target/aarch64-apple-ios-sim/release -lbook_ios \
  -framework UIKit -framework Metal -framework QuartzCore -framework CoreText -framework CoreGraphics \
  -framework CoreFoundation -framework Foundation -framework Security -framework IOSurface \
  -framework CoreVideo -framework AVFoundation -framework CoreMedia -framework AudioToolbox \
  -o "$APP/OokSpike"
cp Info.plist "$APP/"
codesign -s - --force "$APP" >/dev/null 2>&1
xcrun simctl install booted "$APP"
xcrun simctl terminate booted dev.ook.spike >/dev/null 2>&1 || true
xcrun simctl launch --console-pty booted dev.ook.spike "$@"
