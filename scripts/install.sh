#!/bin/bash
# Builds the app and installs it to /Applications so Spotlight, Launchpad and the Dock can find it.
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/bundle.sh
DEST="/Applications/Afterward.app"
pkill -x Afterward 2>/dev/null || true
rm -rf "$DEST"
cp -R dist/Afterward.app "$DEST"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST"
mdimport "$DEST" 2>/dev/null || true
echo "Installed $DEST"
