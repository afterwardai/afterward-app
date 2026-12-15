# Contributing to Afterward

Thanks for helping. Bug reports, tool support, documentation and code are all welcome.

## Before you start

- **Found a bug?** Search the [issues](https://github.com/afterwardai/afterward-app/issues) first, then use the [bug report form](https://github.com/afterwardai/afterward-app/issues/new?template=bug_report.yml). Say which version you run: the app's About box shows it.
- **Want a feature or a new tool supported?** Use the [feature request form](https://github.com/afterwardai/afterward-app/issues/new?template=feature_request.yml). For a new agent tool, tell us where it keeps its worktrees, sessions and logs.
- **Planning a larger change?** Open an issue first so we can agree on the approach before you spend time on it.
- Please read the [Code of Conduct](CODE_OF_CONDUCT.md). It includes how we treat AI-assisted contributions.

## Set up

You need a Mac with Apple silicon, Node and pnpm, and Rust through rustup, which picks up the version in [`rust-toolchain.toml`](afterward-app/rust-toolchain.toml). The app lives in [`afterward-app`](afterward-app).

```bash
cd afterward-app
pnpm install
pnpm tauri dev          # run the app with live reload
```

`pnpm dev` runs only the screens, in a browser, on example data. Nothing from your disk appears.

If a dependency needs a newer Rust than yours, prefix `cargo` and `pnpm tauri` commands with `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback`.

## Checks

```bash
cd afterward-app && pnpm install && pnpm build   # type-checks and builds the screens, which the app shell needs
sh scripts/check.sh                             # rustfmt, clippy with warnings denied, all tests and the guards
```

If you change behaviour, add a test. A change that deletes, moves or restores files must be covered by one, and the test must run on a temporary folder, never on your own files.

The screens and saved files are recorded in `afterward-app/crates/afterward-core/tests/wire.json`. If a change should alter them, run `UPDATE_WIRE=1 cargo test -p afterward-core --test wire` and read the diff before keeping it.

`scripts/check_guards.py` counts, per file, the calls that delete, the calls that run another program, network code and hard-coded colours in screen styles. A new one fails the check. If it is intended, raise the number in `scripts/guards-baseline.json` in the same change so a reviewer sees it.

After changing dependencies, commit `Cargo.lock` or `pnpm-lock.yaml` with the change: CI installs exactly what they list.

## Safety comes first

Afterward deletes things, so these rules are not negotiable and a change must not weaken them:

- Anything that deletes is a preview until the user confirms.
- Permanent delete is the default for cleanups a person confirms, with the Trash offered next to it. Anything unattended uses the Trash.
- Unsaved work (uncommitted files, unpushed commits) is saved to the vault before a workspace is removed.
- A workspace with a running agent is skipped. Main checkouts are never removed.
- Paths are validated before anything is removed (a removal refuses a path outside your home folder), and the skills scanner refuses symlinks.
- The app makes no network requests of its own.

## Pull requests

- Keep a pull request to one change. Describe what it does and why, and how you tested it. The template has the rest.
- Match the style of the surrounding code. Names should say what a thing is, and comments should say why, not what.
- Use [conventional commit](https://www.conventionalcommits.org) messages (`feat:`, `fix:`, `chore:`, and a scope such as `feat(traces):`), as the history does.
- Do not commit build output (`dist`, `target`, `node_modules`).
- Fonts, logos and other assets must be open-licensed or the owner's own mark, and are listed in [THIRD_PARTY.md](THIRD_PARTY.md).

## Releases

Maintainers release from an up to date `main` with [`just`](https://github.com/casey/just):

```bash
just release patch    # 0.1.0 to 0.1.1
just release minor    # 0.1.1 to 0.2.0
just release major    # 0.2.0 to 1.0.0
```

It shows the new version and asks before it does anything. Then it raises the version in `package.json`, `src-tauri/tauri.conf.json` and `Cargo.toml`, runs the checks, commits `chore(release): vX.Y.Z`, tags it and pushes the commit and the tag. If the checks fail, it puts the version files back.

The pushed tag starts the [Release workflow](.github/workflows/release.yml). It checks that the tag matches the version in all three files, builds `Afterward.app`, ad-hoc signs it and publishes the zip with its checksum to [Releases](https://github.com/afterwardai/afterward-app/releases). Watch it with `gh run list --repo afterwardai/afterward-app --limit 3`.

You need push access to `main` and tags. A bad release is fixed by a new patch release, not by moving a tag.
