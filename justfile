# Tasks for Afterward. Run `just` to list them.

default:
    @just --list

# Run the app with live reload
dev:
    cd afterward-app && pnpm install && pnpm tauri dev

# Format, lint and test
check:
    sh afterward-app/scripts/check.sh
    cd afterward-app && pnpm typecheck

# Build target/release/bundle/macos/Afterward.app
build:
    cd afterward-app && pnpm install && pnpm tauri build --bundles app

# Release a new version: `just release patch`, `minor` or `major`. Raises the version, checks, tags and pushes the tag, and CI builds and publishes it.
release level:
    #!/usr/bin/env sh
    set -eu
    cd "{{justfile_directory()}}"
    level="{{level}}"; level="${level#--}"
    case "$level" in patch|minor|major) ;; *) echo "Say which part to raise: just release patch, minor or major." >&2; exit 1 ;; esac

    branch="$(git rev-parse --abbrev-ref HEAD)"
    [ "$branch" = main ] || { echo "Release from main. You are on $branch." >&2; exit 1; }
    [ -z "$(git status --porcelain)" ] || { echo "Commit or stash your changes first." >&2; exit 1; }
    git fetch origin main --tags --quiet
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "main is not the same as origin/main. Pull or push first." >&2; exit 1; }

    new="$(python3 -I afterward-app/scripts/bump_version.py "$level" --dry-run)"
    tag="v$new"
    ! git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "$tag already exists." >&2; exit 1; }
    printf 'Check, then tag and push %s? CI builds and publishes the release. [y/N] ' "$tag"
    read -r answer
    case "$answer" in y|Y|yes) ;; *) echo "Cancelled."; exit 1 ;; esac

    [ -d afterward-app/dist ] || (cd afterward-app && pnpm install && pnpm build)
    files="afterward-app/package.json afterward-app/src-tauri/tauri.conf.json afterward-app/Cargo.toml afterward-app/Cargo.lock"
    committed=0
    trap 'if [ "$committed" = 0 ]; then git checkout -q -- $files; fi' EXIT
    python3 -I afterward-app/scripts/bump_version.py "$level" > /dev/null
    # The checks run with --locked, so the lock file must carry the new version too.
    (cd afterward-app && cargo update --workspace --offline -q)
    sh afterward-app/scripts/check.sh
    git add $files
    git commit -q -m "chore(release): $tag"
    git tag -a "$tag" -m "Afterward $new"
    committed=1
    git push origin main "$tag" || { echo "Push failed. To undo: git tag -d $tag && git reset --hard HEAD~1" >&2; exit 1; }
    echo "Pushed $tag. Watch the build: gh run list --repo afterwardai/afterward-app --limit 3"
