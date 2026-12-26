#!/bin/sh
# Generate the untracked Corrosion.xcodeproj from project.yml, then run
# xcodebuild -project Corrosion.xcodeproj with the supplied arguments.
set -eu
cd "$(dirname "$0")/.."
command -v xcodegen >/dev/null || { echo "xcodegen not found. Install it with: brew install xcodegen" >&2; exit 1; }
xcodegen generate --quiet
exec xcodebuild -project Corrosion.xcodeproj "$@"
