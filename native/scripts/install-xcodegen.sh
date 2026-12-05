#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Pin the actual source revision, including the upstream Package.resolved.
revision=21ac9944b0ab546a07422dbed86f33dd2ebd76f8
tool="$PWD/.build/tools/XcodeGen"
if [[ ! -d "$tool/.git" ]]; then
  mkdir -p "$tool"
  git -C "$tool" init
  git -C "$tool" remote add origin https://github.com/yonaskolb/XcodeGen.git
  git -C "$tool" fetch --depth 1 origin "$revision"
  git -C "$tool" checkout --detach FETCH_HEAD
fi
[[ "$(git -C "$tool" rev-parse HEAD)" == "$revision" ]] || { echo "Unexpected XcodeGen revision" >&2; exit 1; }
swift build --package-path "$tool" -c release --product xcodegen --disable-automatic-resolution
mkdir -p .build/bin
cp "$tool/.build/release/xcodegen" .build/bin/xcodegen
echo "Use PATH=\"$PWD/.build/bin:\$PATH\" for the pinned XcodeGen."
