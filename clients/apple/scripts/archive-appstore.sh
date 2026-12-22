#!/usr/bin/env bash
# Archives the App Store builds. UPLOAD=1 also exports and uploads them to App Store Connect.
#
#   DEVELOPMENT_TEAM=<team id> scripts/archive-appstore.sh
#
# DEVELOPMENT_TEAM  required. Your 10-character Apple Developer Team ID.
# PLATFORMS         "tvos ios" by default. Add "macos" for the Mac app.
# UPLOAD            0 by default: archives only, to build/archives. 1 exports and uploads.
# BUILD_NUMBER      optional. Overrides CURRENT_PROJECT_VERSION; each upload needs a new one.
# ASC_KEY_PATH, ASC_KEY_ID, ASC_ISSUER_ID
#                   optional App Store Connect API key. Without it, xcodebuild uses the
#                   account signed in to Xcode.
# Needs Xcode and xcodegen.
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "archive-appstore: $*" >&2; exit 1; }

[[ -n "${DEVELOPMENT_TEAM:-}" ]] || die "set DEVELOPMENT_TEAM to your Apple Developer Team ID (Xcode > Settings > Accounts)."
[[ "$DEVELOPMENT_TEAM" =~ ^[A-Z0-9]{10}$ ]] || die "DEVELOPMENT_TEAM must be 10 uppercase letters or digits."
PLATFORMS="${PLATFORMS:-tvos ios}"
UPLOAD="${UPLOAD:-0}"
[[ "$UPLOAD" == 0 || "$UPLOAD" == 1 ]] || die "UPLOAD must be 0 or 1."
command -v xcodegen >/dev/null || die "xcodegen not found. Install it with: brew install xcodegen"
xcodebuild -version >/dev/null 2>&1 || die "xcodebuild needs Xcode. Run: sudo xcode-select -s /Applications/Xcode.app"

settings=(DEVELOPMENT_TEAM="$DEVELOPMENT_TEAM" CODE_SIGN_STYLE=Automatic)
if [[ -n "${BUILD_NUMBER:-}" ]]; then
  [[ "$BUILD_NUMBER" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] || die "BUILD_NUMBER must look like 12 or 1.2.3."
  settings+=(CURRENT_PROJECT_VERSION="$BUILD_NUMBER")
fi

auth=()
if [[ -n "${ASC_KEY_PATH:-}${ASC_KEY_ID:-}${ASC_ISSUER_ID:-}" ]]; then
  [[ -f "${ASC_KEY_PATH:-}" && -n "${ASC_KEY_ID:-}" && -n "${ASC_ISSUER_ID:-}" ]] ||
    die "set all of ASC_KEY_PATH (an existing .p8 file), ASC_KEY_ID and ASC_ISSUER_ID, or none."
  auth=(-authenticationKeyPath "$ASC_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
sed "s/__DEVELOPMENT_TEAM__/$DEVELOPMENT_TEAM/" scripts/ExportOptions.plist.template >"$work/ExportOptions.plist"
plutil -lint -s "$work/ExportOptions.plist" || die "rendered ExportOptions.plist is invalid."

xcodegen generate --quiet

for platform in $PLATFORMS; do
  case "$platform" in
    tvos) scheme="Corrosion TV" destination="generic/platform=tvOS" ;;
    ios) scheme="Corrosion" destination="generic/platform=iOS" ;;
    macos) scheme="Corrosion Mac" destination="generic/platform=macOS" ;;
    *) die "unknown platform '$platform'. Use tvos, ios or macos." ;;
  esac
  archive="build/archives/$platform/Corrosion.xcarchive"
  rm -rf "$archive"
  echo "==> Archiving $scheme to $archive"
  xcodebuild archive -project Corrosion.xcodeproj -scheme "$scheme" -configuration Release \
    -destination "$destination" -archivePath "$archive" \
    -allowProvisioningUpdates ${auth[@]+"${auth[@]}"} "${settings[@]}"

  if [[ "$UPLOAD" == 1 ]]; then
    echo "==> Uploading $scheme to App Store Connect"
    xcodebuild -exportArchive -archivePath "$archive" \
      -exportOptionsPlist "$work/ExportOptions.plist" -exportPath "$work/export-$platform" \
      -allowProvisioningUpdates ${auth[@]+"${auth[@]}"}
  fi
done

if [[ "$UPLOAD" == 1 ]]; then
  echo "Uploaded: $PLATFORMS. The builds appear in App Store Connect > TestFlight after processing."
else
  echo "Archived: $PLATFORMS in build/archives. Run again with UPLOAD=1 to upload."
fi
