<h1 align="center">Afterward</h1>

<p align="center"><b>Clean up after your coding agents, and see what they cost.</b></p>

**Afterward** is a Mac app for people who code with agents. It finds the worktrees, build folders and caches that Claude Code, Codex, Conductor and other agents leave on your Mac, shows which are safe to clear and why, and traces each session down to the dollar. It also tells you which agent is waiting for you, and points out risky skills, MCP servers and hooks.

It reads from your own disk. There is no account.

This folder is the app's source. The website is [after-ward.com](https://after-ward.com). Downloads are under this repository's [Releases](https://github.com/afterwardai/afterward-app/releases).

## What it does

- **Cleanup.** Worktrees, build folders (`target`, `node_modules` and so on) and caches, sorted by what losing them would cost: rebuildable, on a remote, or only on this Mac.
- **Traces.** A session from your first prompt to its last tool call. A summary page shows where it ended up (pull request, commits, files changed), what it cost and what needs a look. A timeline you can drag to zoom, a table of every request with its cost and cache hit rate, and a step list. Compare two sessions side by side.
- **Menu bar.** What is safe to clear, what you spent today and who needs you. Scans run on a schedule you set.
- **Safety check.** Skills, MCP servers and hooks that run with your permissions, with the ones worth a second look on top. A skill can be quarantined and restored later.
- **Disk.** A storage map, large and duplicate files, Docker and OrbStack data, and apps removed together with what they leave in your Library.
- **Local models.** Ollama, LM Studio, Hugging Face, llama.cpp, ComfyUI and Whisper downloads in one list.
- **Budgets.** Daily and weekly spending limits, a limit for each agent, and how close each plan is to running out.

## Supported tools

| Tool | What Afterward handles |
|---|---|
| Claude Code | Step-by-step traces, spend, worktrees, running agents |
| Codex | Sessions and spend, worktrees, running agents |
| Conductor, Superset | Parallel workspaces and disk use |
| Pi, OpenCode, Goose | Sessions and usage, running agents |
| Gemini CLI, Aider | Sessions and usage, when the tool's chat history is on |
| Grok | Sessions, with spend estimated from the model |
| Cursor | Agent chats and activity. Cursor records no cost on disk, so none is shown |
| ZCode | Disk use and running agents |

Plain git worktrees are found whatever made them. Missing your tool? [Ask for it](https://github.com/afterwardai/afterward-app/issues/new?template=feature_request.yml).

## Safety

- You see the exact list before anything is removed.
- Permanent delete is the default for cleanups you confirm. You can choose the Trash instead. Automations always use the Trash.
- A workspace with uncommitted changes is never marked safe, and gets a recovery snapshot before it goes.
- Main checkouts are never removed. Only their build folders are cleaned.
- A cleanup skips a folder an agent is running in.
- Background scans only measure.

## Privacy

Afterward does not upload your logs or code, and has no account. It runs `git`, and the [GitHub CLI](https://cli.github.com) if you have it, to read pull request status from GitHub.

The deeper skill scan is optional and uses [NVIDIA SkillSpector](https://github.com/NVIDIA/SkillSpector), a separate program you choose to install. Installing it downloads from the internet, and it looks up the packages a skill lists on [OSV.dev](https://osv.dev).

## Build it

You need a Mac with Apple silicon, Rust 1.91, Node and pnpm.

```sh
pnpm install
pnpm tauri dev                          # run the app with live reload
pnpm tauri build --bundles app          # build target/release/bundle/macos/Afterward.app
```

If a dependency needs a newer Rust than the one you have, prefix any `cargo` or `pnpm tauri` command with `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback`.

Run the screens in a plain browser with `pnpm dev`. Without the app behind them they show example data, so nothing from your disk appears.

### Checks

```sh
sh scripts/check.sh     # rustfmt, clippy with warnings denied, and the Rust tests
pnpm typecheck          # TypeScript
```

Tests that remove files run only on temporary folders. Nothing in the test suite touches your own files.

### Layout

| Folder | What is in it |
|---|---|
| `crates/afterward-core` | Everything the app knows how to do. The screens reach it through one function, `dispatch(module, method, args)`. |
| `crates/afterward-task` | Background tasks and their progress. |
| `crates/afterward-notify` | Notifications. |
| `src-tauri` | The Mac shell: window, menu bar item, commands. |
| `src` | The screens, in React and TypeScript. |

The first run copies settings and history from the old `Glean` data folder and leaves it where it is.

## FAQ

### Is it safe to let it delete things?

It shows what will go, and why, before anything is removed. See [Safety](#safety).

### Are the cost numbers exact?

No. They are estimates at public list prices, read from your local session logs. On a subscription, read them as how much you used.

### Do I need the GitHub CLI?

No. Without it you just do not get pull request status beside each workspace. Install `gh` and run `gh auth login` to turn it on.

## Similar projects

Afterward is built for the mess coding agents make. These cover neighbouring ground, and several are better at their one job:

- [**Kondo**](https://github.com/tbillington/kondo) and [**npkill**](https://github.com/voidcosmos/npkill) clean build folders and `node_modules`.
- [**DaisyDisk**](https://daisydiskapp.com) is a polished disk-space visualizer for the whole Mac.
- [**Xcode DevCleaner**](https://github.com/vashpan/xcode-dev-cleaner) clears Xcode's derived data, archives and simulators.

Third-party code and assets are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Product names belong to their owners. Afterward is not affiliated with them.
