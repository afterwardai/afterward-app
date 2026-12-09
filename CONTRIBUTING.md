# Contributing to Afterward

Thanks for helping. Bug reports, tool support, documentation and code are all welcome.

## Before you start

- **Found a bug?** Search the [issues](https://github.com/afterwardai/afterward/issues) first, then use the [bug report form](https://github.com/afterwardai/afterward/issues/new?template=bug_report.yml). Say which version you run: the app's About box shows it.
- **Want a feature or a new tool supported?** Use the [feature request form](https://github.com/afterwardai/afterward/issues/new?template=feature.yml). For a new agent tool, tell us where it keeps its worktrees, sessions and logs.
- **Planning a larger change?** Open an issue first so we can agree on the approach before you spend time on it.
- Please read the [Code of Conduct](CODE_OF_CONDUCT.md). It includes how we treat AI-assisted contributions.

## Set up

You need a Mac with Apple silicon, Rust 1.91, Node and pnpm. The app lives in [`afterward-app`](afterward-app).

```bash
cd afterward-app
pnpm install
pnpm tauri dev          # run the app with live reload
```

`pnpm dev` runs only the screens, in a browser, on example data. Nothing from your disk appears.

If a dependency needs a newer Rust than yours, prefix `cargo` and `pnpm tauri` commands with `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback`.

## Checks

```bash
sh afterward-app/scripts/check.sh    # rustfmt, clippy with warnings denied, and the Rust tests
cd afterward-app && pnpm typecheck   # TypeScript
```

If you change behaviour, add a test. A change that deletes, moves or restores files must be covered by one, and the test must run on a temporary folder, never on your own files.

The screens and saved files are recorded in `afterward-app/crates/afterward-core/tests/wire.json`. If a change should alter them, run `UPDATE_WIRE=1 cargo test -p afterward-core --test wire` and read the diff before keeping it.

## Safety comes first

Afterward deletes things, so these rules are not negotiable and a change must not weaken them:

- Anything that deletes is a preview until the user confirms.
- The Trash is the default. Permanent delete is a choice made for one cleanup.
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
