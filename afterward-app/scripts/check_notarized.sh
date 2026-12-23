#!/bin/sh
# Fails unless macOS would open these downloads without a warning: signed with a Developer ID, notarized, and carrying
# Apple's ticket so the first launch works offline too. Usage: sh scripts/check_notarized.sh <Afterward.app|file.dmg>...
set -eu
[ $# -gt 0 ] || { echo "Say which .app or .dmg to check." >&2; exit 2; }

for item in "$@"; do
  fail() { echo "$item: $1" >&2; exit 1; }
  codesign --verify --deep --strict "$item" || fail "the signature is not valid."
  about="$(codesign --display --verbose=2 "$item" 2>&1)"
  case "$about" in *"Authority=Developer ID Application: "*) ;; *) fail "not signed with a Developer ID Application certificate." ;; esac
  case "$item" in
    *.dmg) set -- --type open --context context:primary-signature ;;
    *)
      case "$about" in *"(runtime)"* | *",runtime"*) ;; *) fail "the hardened runtime is off." ;; esac
      set -- --type execute ;;
  esac
  xcrun stapler validate -q "$item" || fail "Apple's notarization ticket is not attached."
  verdict="$(spctl --assess --verbose=2 "$@" "$item" 2>&1)" || fail "macOS would block it: $verdict"
  case "$verdict" in *"source=Notarized Developer ID"*) ;; *) fail "not notarized: $verdict" ;; esac
  echo "$item: signed, notarized and stapled"
done
