#!/bin/sh
# Regenerates Corrosion.xcodeproj from project.yml, then runs xcodebuild on it,
# so a project generated before a spec or source-layout change never builds.
set -eu
cd "$(dirname "$0")/.."
command -v xcodegen >/dev/null || { echo "xcodegen not found. Install it with: brew install xcodegen" >&2; exit 1; }
xcodegen generate --quiet
exec xcodebuild -project Corrosion.xcodeproj "$@"
