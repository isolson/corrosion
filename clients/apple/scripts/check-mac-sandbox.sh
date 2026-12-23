#!/bin/sh
# Check the generated App Store configuration and the linked SwiftPM executable.
set -eu
cd "$(dirname "$0")/.."
swift build
binary="$(swift build --show-bin-path)/CorrosionMac"
xcodegen generate
python3 - "$binary" <<'PY'
import pathlib
import plistlib
import subprocess
import sys

generated = pathlib.Path("Generated/macOS")
entitlements = plistlib.loads((generated / "Corrosion.entitlements").read_bytes())
for capability in ("app-sandbox", "network.client", "device.audio-input"):
    assert entitlements.get("com.apple.security." + capability) is True, capability
assert not any("temporary-exception" in key or "accessibility" in key.lower()
               or "apple-events" in key for key in entitlements)
info = plistlib.loads((generated / "Info.plist").read_bytes())
assert info["NSMicrophoneUsageDescription"] and info["NSSpeechRecognitionUsageDescription"]
linked = subprocess.check_output(["otool", "-L", sys.argv[1]], text=True)
assert "/PrivateFrameworks/" not in linked
symbols = subprocess.check_output(["nm", "-u", sys.argv[1]], text=True)
for forbidden in ("IOAVCEC", "CGEventPost", "CGEventTap", "AXIsProcessTrusted", "AESendMessage"):
    assert forbidden not in symbols, forbidden
print("Mac sandbox configuration and linked API checks passed.")
PY
