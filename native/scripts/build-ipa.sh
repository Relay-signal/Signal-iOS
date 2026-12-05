#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/build-core.sh
xcodegen generate --spec project.yml
xcodebuild -project Relay.xcodeproj -scheme Relay -configuration Release \
  -sdk iphoneos -destination 'generic/platform=iOS' -archivePath "$PWD/.build/Relay.xcarchive" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO archive
python3 scripts/package-ipa.py .build/Relay.xcarchive/Products/Applications/Relay.app .build/Relay-unsigned.ipa
echo "Created .build/Relay-unsigned.ipa — must be signed/provisioned before installation."
