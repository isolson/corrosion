#!/bin/sh
# Runs `swift test`. Without Xcode, the Command Line Tools keep Swift Testing
# outside the default search paths, so point the compiler and loader at them.
set -eu
cd "$(dirname "$0")/.."
if xcode-select -p 2>/dev/null | grep -q "CommandLineTools"; then
  f=/Library/Developer/CommandLineTools/Library/Developer/Frameworks
  l=/Library/Developer/CommandLineTools/Library/Developer/usr/lib
  exec swift test -Xswiftc -F -Xswiftc "$f" -Xlinker -F -Xlinker "$f" -Xlinker -rpath -Xlinker "$f" -Xlinker -rpath -Xlinker "$l" "$@"
fi
exec swift test "$@"
