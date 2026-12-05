#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin ]]; then echo "Build the Apple targets on macOS with Xcode installed." >&2; exit 1; fi
# This script works both in the integration workspace and the additive fork.
if [[ -f shared/relay-mobile/Cargo.toml ]]; then
  manifest="$PWD/Cargo.toml"
else
  manifest="$(cd ../.. && pwd)/Cargo.toml"
fi
target_dir="$PWD/.build/rust"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
for target in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios; do
  rustup target add "$target"
  if [[ "$target" == aarch64-apple-ios ]]; then sdk=iphoneos; else sdk=iphonesimulator; fi
  SDKROOT="$(xcrun --sdk "$sdk" --show-sdk-path)" CARGO_TARGET_DIR="$target_dir" \
    cargo build --locked --release --manifest-path "$manifest" -p relay-mobile --target "$target"
done
mkdir -p .build/simulator Frameworks
lipo -create "$target_dir/aarch64-apple-ios-sim/release/librelay_mobile.a" \
  "$target_dir/x86_64-apple-ios/release/librelay_mobile.a" -output .build/simulator/librelay_mobile.a
# xcodebuild will not overwrite an existing generated framework. Only remove
# this exact build artifact under this app; never touch the fork's Signal files.
if [[ -d Frameworks/RelayMobile.xcframework ]]; then
  python3 -c 'import pathlib,shutil; p=pathlib.Path("Frameworks/RelayMobile.xcframework").resolve(); assert p.parent == pathlib.Path("Frameworks").resolve(); shutil.rmtree(p)'
fi
xcodebuild -create-xcframework \
  -library "$target_dir/aarch64-apple-ios/release/librelay_mobile.a" -headers "$PWD/Bridge" \
  -library "$PWD/.build/simulator/librelay_mobile.a" -headers "$PWD/Bridge" \
  -output "$PWD/Frameworks/RelayMobile.xcframework"
