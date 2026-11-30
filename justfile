# Daily tasks for Glean, in one place. Run `just` with no arguments to list them.
#
#     just              list recipes
#     just build        debug build
#     just dev          run the app on demo data, rebuilding on save
#     just gui-dev      run the app on this Mac's real data
#     just gui-build    build dist/Glean.app
#     just gui-format   lint or fix style (… fix to write)
#     just ci-macos     the checks ci.yml runs, locally
#     just ci-landing   site/ checks; `just ci-landing serve` to preview
#     just release 0.3.0   tag, push and watch a release
#
# Setup (once): brew install just

default:
    @just --list

# ─── Build & run ─────────────────────────────────────────────────────────────

# Compile the debug build (what `just dev` and the tests use).
build:
    swift build

# Run the app on invented demo data and rebuild whenever a source file changes.
dev *args:
    ./scripts/dev.sh {{ args }}

# Run the app against this Mac's real data.
gui-dev:
    ./scripts/dev.sh --real

# Build the signed .app bundle into dist/ (universal with ARCHS="arm64 x86_64").
gui-build *args:
    {{ args }} ./scripts/bundle.sh

# Open the freshly built bundle in /Applications (installs it first).
gui-install:
    ./scripts/install.sh

# Style formatting: 'fix' mode rewrites Sources/ and Tests/ -- a large diff, review it. Not a CI gate.
gui-format mode='check':
    #!/usr/bin/env bash
    set -euo pipefail
    # swift-format ships with Xcode/CLT but is not always on PATH.
    SF="$(command -v swift-format || xcrun -f swift-format 2>/dev/null)" || { echo "swift-format not found. Install with: brew install swift-format"; exit 1; }
    if [ "{{ mode }}" = "fix" ]; then
        find Sources Tests -name '*.swift' -print0 | xargs -0 "$SF" format --in-place
        echo "formatted Sources/ and Tests/ (see git diff to review)"
    else
        n="$(find Sources Tests -name '*.swift' -print0 | xargs -0 "$SF" lint 2>&1 >/dev/null | grep -c ' warning:' || true)"
        echo "swift-format: $n finding$( [ "${n:-0}" = 1 ] || echo s ). 'just gui-format fix' applies its style — a large diff, review it in full."
    fi

# ─── Checks (what CI runs, locally) ─────────────────────────────────────────

# The macOS checks ci.yml runs: unit tests, previews, bundle, CLI smoke test.
ci-macos:
    ./scripts/test.sh
    ./scripts/check-previews.sh
    ./scripts/bundle.sh
    plutil -lint dist/Glean.app/Contents/Info.plist
    codesign --verify --deep --strict dist/Glean.app
    dist/Glean.app/Contents/MacOS/Glean help
    dist/Glean.app/Contents/MacOS/Glean status
    ./scripts/test-cli.sh dist/Glean.app/Contents/MacOS/Glean
    ./scripts/test-launch.sh dist/Glean.app/Contents/MacOS/Glean
    @echo "ci-macos: all green"

# Landing-page (site/) checks. `just ci-landing serve` previews the site at http://localhost:8000.
ci-landing *args:
    ./scripts/check-site.sh
    @if [ "{{ args }}" != "" ]; then python3 -m http.server 8000 -d site; fi

# ─── Release ─────────────────────────────────────────────────────────────────

# Tag a version, push it, and watch release.yml build and publish it.
release version:
    #!/usr/bin/env bash
    set -euo pipefail
    tag="v{{ version }}"
    git fetch origin main --quiet
    if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then echo "$tag already exists"; exit 1; fi
    git tag "$tag"
    git push origin "$tag"
    echo "release.yml is running for $tag"
    gh run watch --exit-status || open "$(gh run list --workflow=release.yml --limit 1 --json url --jq '.[0].url')"
