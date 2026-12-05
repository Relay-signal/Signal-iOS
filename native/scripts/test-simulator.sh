#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Check both adaptive layouts without assuming the runner's model/OS names.
result=0
for family in iPhone iPad; do
  device="$(xcrun simctl list devices available --json | python3 -c 'import json,sys; d=json.load(sys.stdin); print(next(x["udid"] for group in d["devices"].values() for x in group if x["name"].startswith(sys.argv[1])))' "$family")"
  # Simulator Keychain needs an app identity; no Apple certificate/team is used.
  if ! xcodebuild -project Relay.xcodeproj -scheme Relay -configuration Debug \
    -destination "platform=iOS Simulator,id=$device" -resultBundlePath "$PWD/.build/$family-RelayTests.xcresult" \
    CODE_SIGNING_ALLOWED=YES CODE_SIGN_IDENTITY=- CODE_SIGNING_REQUIRED=NO test; then
    result=1
  fi
done
exit "$result"
