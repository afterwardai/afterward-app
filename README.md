<p align="center">
  <img src="screenshots/icon.png" alt="Afterward app icon" width="112">
</p>

<h1 align="center">Afterward</h1>

<p align="center"><b>Clean up after your coding agents, and see what they cost.</b></p>

<p align="center">
  <a href="https://github.com/afterwardai/afterward-app/releases"><img src="https://img.shields.io/badge/Download-for%20Mac-4c58e0?style=for-the-badge&logo=apple&logoColor=white" alt="Download for Mac"></a>
</p>

<p align="center">
  <a href="https://github.com/afterwardai/afterward-app/actions/workflows/rust.yml"><img src="https://github.com/afterwardai/afterward-app/actions/workflows/rust.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/afterwardai/afterward-app/releases/latest"><img src="https://img.shields.io/github/v/release/afterwardai/afterward-app?logo=github" alt="Release"></a>
  <a href="https://github.com/afterwardai/afterward-app/releases"><img src="https://img.shields.io/github/downloads/afterwardai/afterward-app/total?logo=github" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?logo=github" alt="License"></a>
  <a href="https://github.com/afterwardai/afterward-app/stargazers"><img src="https://img.shields.io/github/stars/afterwardai/afterward-app?logo=github" alt="Stars"></a>
  <a href="afterward-app"><img src="https://img.shields.io/badge/Rust-1.91-dea584?logo=rust&logoColor=white" alt="Rust 1.91"></a>
  <a href="afterward-app"><img src="https://img.shields.io/badge/Tauri-2-24c8db?logo=tauri&logoColor=white" alt="Tauri 2"></a>
</p>

![Afterward's Today screen under the headline "Every agent session leaves a bill and a mess"](screenshots/banner.jpg)

**Afterward** is a Mac app for people who code with agents. It finds the worktrees, build folders and caches that Claude Code, Codex, Conductor and other agents leave on your Mac, shows which are safe to clear and why, and traces each session down to the dollar. It also tells you which agent is waiting for you, and points out risky skills, MCP servers and hooks.

It reads from your own disk. There is no account.

> [!TIP]
> **Questions or ideas?** Open an [issue](https://github.com/afterwardai/afterward/issues/new/choose) and pick the form that fits.

## Download

There is no build yet. The first one will appear under [Releases](https://github.com/afterwardai/afterward-app/releases), for Macs with Apple silicon. To hear about it, choose **Watch → Custom → Releases** at the top of this page.

Builds are not notarized yet, so macOS warns the first time you open one. Open the app from the Applications folder with a right click and choose **Open**, or clear the flag once:

```sh
xattr -dr com.apple.quarantine /Applications/Afterward.app
```

Each release lists a SHA-256 checksum beside the zip. Check it with `shasum -a 256 -c Afterward-<version>-arm64.zip.sha256`. From the next release you can also check that a download was built by this repository: `gh attestation verify <file> --repo afterwardai/afterward-app`.

## What it does

- **Cleanup.** Worktrees, build folders (`target`, `node_modules` and so on) and caches, sorted by what losing them would cost: rebuildable, on a remote, or only on this Mac.
- **Traces.** A Claude Code session from your first prompt to its last tool call, with the cost of each request and of any helper agents it started. Compare two sessions side by side.
- **Menu bar.** What is safe to clear, what you spent today and who needs you. Scans run on a schedule you set.
- **Safety check.** Skills, MCP servers and hooks that run with your permissions, with the ones worth a second look on top. A skill can be quarantined and restored later.
- **Disk.** A storage map, large and duplicate files, Docker and OrbStack data, and apps removed together with what they leave in your Library.
- **Local models.** Ollama, LM Studio, Hugging Face, llama.cpp, ComfyUI and Whisper downloads in one list.
- **Budgets.** Daily and weekly spending limits, and a limit for each agent.

### Menu bar

<img src="screenshots/menubar.jpg" alt="Menu bar window with space safe to clear, today's spend and an agent that needs you" width="340">

### Safety check

![The safety check listing one risky skill and one unpinned MCP server](screenshots/safety.jpg)

*Screenshots show example data.*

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

Plain git worktrees are found whatever made them. Missing your tool? [Ask for it](https://github.com/afterwardai/afterward/issues/new?template=feature.yml).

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

## FAQ

### Is it safe to let it delete things?

It shows what will go, and why, before anything is removed. See [Safety](#safety).

### Are the cost numbers exact?

No. They are estimates at public list prices, read from your local session logs. On a subscription, read them as how much you used.

### Do I need the GitHub CLI?

No. Without it you just do not get pull request status beside each workspace. Install `gh` and run `gh auth login` to turn it on.

### Is the source code here?

Yes. The app is in [`afterward-app`](afterward-app). See [What is in this repository](#what-is-in-this-repository).

## Similar projects

Afterward is built for the mess coding agents make. These cover neighbouring ground, and several are better at their one job:

- [**Kondo**](https://github.com/tbillington/kondo) and [**npkill**](https://github.com/voidcosmos/npkill) clean build folders and `node_modules`.
- [**DaisyDisk**](https://daisydiskapp.com) is a polished disk-space visualizer for the whole Mac.
- [**Xcode DevCleaner**](https://github.com/vashpan/xcode-dev-cleaner) clears Xcode's derived data, archives and simulators.

## What is in this repository

| Folder | What is in it |
|---|---|
| `afterward-app` | The app, in Rust and React with Tauri. Build and run it as described in its [README](afterward-app/README.md). |
| `site` | The website. |
| `video`, `assets` | The launch film and the app's artwork. |
| `screenshots` | The images in this README. They show example data. |

## Help out

Read [CONTRIBUTING.md](CONTRIBUTING.md) and follow the [Code of conduct](CODE_OF_CONDUCT.md). To report a security problem, follow [SECURITY.md](SECURITY.md). Keyboard and assistive technology support is described in [ACCESSIBILITY.md](ACCESSIBILITY.md). What changed in each version is in the [Changelog](CHANGELOG.md).

Issues are public. Remove project names, paths, prompts and keys from anything you paste.

Afterward is licensed under the [MIT License](LICENSE). It bundles open-licensed fonts and uses logos that belong to their owners; see [THIRD_PARTY.md](THIRD_PARTY.md).

Product names belong to their owners. Afterward is not affiliated with them.
