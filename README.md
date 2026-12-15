<div align="center">

<img src="screenshots/icon.png" alt="Afterward app icon" width="96">

<h1>Afterward</h1>

<p><b>Clean up after your coding agents, and see what they cost.</b></p>

<p>A Mac app that finds what agents leave on your disk, says what is safe to clear,<br>and traces each session down to the dollar. No account.</p>

<p>
  <a href="https://after-ward.com">Website</a> ·
  <a href="#get-afterward">Download</a> ·
  <a href="https://after-ward.com/tutorials.html">Tutorials</a> ·
  <a href="https://afterward-app-three.vercel.app/">Demo</a> ·
  <a href="https://github.com/afterwardai/afterward-app/issues/new/choose">Report an issue</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p>
  <a href="https://github.com/afterwardai/afterward-app/actions/workflows/rust.yml"><img src="https://github.com/afterwardai/afterward-app/actions/workflows/rust.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/afterwardai/afterward-app/releases/latest"><img src="https://img.shields.io/github/v/release/afterwardai/afterward-app?logo=github" alt="Latest release"></a>
  <a href="https://github.com/afterwardai/afterward-app/releases"><img src="https://img.shields.io/github/downloads/afterwardai/afterward-app/total?logo=github" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
  <a href="https://github.com/afterwardai/afterward-app"><img src="https://img.shields.io/github/stars/afterwardai/afterward-app?logo=github" alt="Stars"></a>
</p>

<p>
  <a href="afterward-app"><img src="https://img.shields.io/badge/Rust-1.91-dea584?logo=rust&logoColor=white" alt="Rust 1.91"></a>
  <a href="afterward-app"><img src="https://img.shields.io/badge/Tauri-2-24c8db?logo=tauri&logoColor=white" alt="Tauri 2"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20on%20Apple%20silicon-475569?logo=apple&logoColor=white" alt="Platform: macOS on Apple silicon">
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="screenshots/today-dark.jpg">
  <img src="screenshots/today-light.jpg" alt="Afterward's Today screen with space safe to clear, plan limits and the agents running now">
</picture>

Claude Code, Codex, Conductor and other agents leave worktrees, build folders and caches behind. Afterward finds them, shows which are safe to clear and why, and tells you what each session did and cost. It also shows which agent is waiting for you, and points out risky skills, MCP servers and hooks.

## Why Afterward?

| Benefit | Details |
|---|---|
| **Made for agent leftovers** | Worktrees are sorted by what losing them would cost: rebuildable, on a remote, or only on this Mac. |
| **You see the list first** | Nothing you clean by hand is removed before you review exactly what will go. |
| **Cost per request** | Session traces come with estimated spend, including helper agents. |
| **Stays on your Mac** | It reads from your own disk and does not upload your logs or code. |
| **Small** | A download of about 8 MB, built with Rust and Tauri. |
| **Open source** | MIT licensed, with releases built in the open from tagged source. |

## Features

| Feature | What it does |
|---|---|
| **Cleanup** | Worktrees, build folders (`target`, `node_modules` and so on) and caches. |
| **Traces** | A Claude Code session from your first prompt to its last tool call, with the cost of each request. Compare two sessions side by side. |
| **Insights** | Where your agents' context goes, and how to cut it. |
| **Menu bar** | What is safe to clear, what you spent today and who needs you. Scans run on a schedule you set. |
| **Safety check** | Skills, MCP servers and hooks that run with your permissions, riskiest on top. A skill can be quarantined and restored later. |
| **Disk** | A storage map, large and duplicate files, Docker and OrbStack data, and apps removed together with what they leave in your Library. |
| **Local models** | Ollama, LM Studio, Hugging Face, llama.cpp, ComfyUI and Whisper downloads in one list. |
| **Budgets** | Daily and weekly spending limits, and a limit for each agent. |

## Screenshots

Click a picture to see it at full size. The pictures follow your GitHub theme and show example data.

### Clear what agents leave behind

Each item says what losing it would cost, and you review the list before anything goes.

<table>
  <tr>
    <th width="33.33%">Smart scan</th>
    <th width="33.33%">Storage map</th>
    <th width="33.33%">Local models</th>
  </tr>
  <tr>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/scan-dark.jpg">
        <img src="screenshots/scan-light.jpg" alt="Smart scan sorting junk into rebuildable, on a remote and only here" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/storage-dark.jpg">
        <img src="screenshots/storage-light.jpg" alt="Storage map showing what takes the room and the quickest ways to get space back" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/models-dark.jpg">
        <img src="screenshots/models-light.jpg" alt="Local AI models with their sizes and duplicates" width="100%">
      </picture>
    </td>
  </tr>
</table>

### Follow every session

Search past sessions, open one to see where it ended up, or watch the ones running now.

<table>
  <tr>
    <th width="33.33%">Sessions</th>
    <th width="33.33%">Trace</th>
    <th width="33.33%">Live</th>
  </tr>
  <tr>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/sessions-dark.jpg">
        <img src="screenshots/sessions-light.jpg" alt="List of agent sessions with tokens, spend and failed steps" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/trace-dark.jpg">
        <img src="screenshots/trace-light.jpg" alt="One session's summary with its pull request, cost and failed steps" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/live-dark.jpg">
        <img src="screenshots/live-light.jpg" alt="Timeline of the agents running now and the memory they hold" width="100%">
      </picture>
    </td>
  </tr>
</table>

### See what it costs

Spend at list prices, what each session carries in context, and your limits.

<table>
  <tr>
    <th width="33.33%">Cost</th>
    <th width="33.33%">Context</th>
    <th width="33.33%">Budgets</th>
  </tr>
  <tr>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/cost-dark.jpg">
        <img src="screenshots/cost-light.jpg" alt="Spend today, over 30 days and per day" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/context-dark.jpg">
        <img src="screenshots/context-light.jpg" alt="Tokens a typical session starts with and ways to cut them" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/budgets-dark.jpg">
        <img src="screenshots/budgets-light.jpg" alt="Daily and weekly spending limits and plan limits" width="100%">
      </picture>
    </td>
  </tr>
</table>

### Keep an eye on your agents

What is installed, what it can run, and what it costs your Mac.

<table>
  <tr>
    <th width="33.33%">Safety check</th>
    <th width="33.33%">Agents</th>
    <th width="33.33%">Machine</th>
  </tr>
  <tr>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/safety-dark.jpg">
        <img src="screenshots/safety-light.jpg" alt="Safety check listing one risky skill and one unpinned MCP server" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/agents-dark.jpg">
        <img src="screenshots/agents-light.jpg" alt="Every agent on this Mac and the processes running now" width="100%">
      </picture>
    </td>
    <td width="33.33%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshots/machine-dark.jpg">
        <img src="screenshots/machine-light.jpg" alt="Processor, memory and swap used on this Mac" width="100%">
      </picture>
    </td>
  </tr>
</table>

### Menu bar

<img src="screenshots/menubar-light.jpg" alt="Menu bar window with an agent that needs you, plan limits, space safe to clear and today's spend" width="340">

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

- Permanent delete is the default for cleanups you confirm. You can choose the Trash instead. Automations always use the Trash.
- A workspace with uncommitted changes is never marked safe, and gets a recovery snapshot before it goes.
- Main checkouts are never removed. Only their build folders are cleaned.
- A cleanup skips a folder an agent is running in.
- Background scans only measure.

## Privacy

Afterward does not upload your logs or code, and has no account. It runs `git`, and the [GitHub CLI](https://cli.github.com) if you have it, to read pull request status from GitHub.

The deeper skill scan is optional and uses [NVIDIA SkillSpector](https://github.com/NVIDIA/SkillSpector), a separate program you choose to install. Installing it downloads from the internet, and it looks up the packages a skill lists on [OSV.dev](https://osv.dev).

## Get Afterward

For Macs with Apple silicon.

| Download | Use it when |
|---|---|
| [**Disk image (.dmg)**](https://github.com/afterwardai/afterward-app/releases/latest/download/Afterward-arm64.dmg) | You want the usual drag to Applications. |
| [**Zip**](https://github.com/afterwardai/afterward-app/releases/latest) | You want only the app. Take `Afterward-<version>-arm64.zip` from the latest release. |

> [!IMPORTANT]
> Builds are not notarized yet, so macOS blocks the first launch. Open **System Settings → Privacy & Security** and press **Open Anyway**.

To check a download, put `SHA256SUMS` from the release beside it and run:

```sh
shasum -a 256 -c SHA256SUMS --ignore-missing
```

From version 1.3.0 you can also check that it was built by this repository:

```sh
gh attestation verify <file> --repo afterwardai/afterward-app
```

To build from source, see the [app's README](afterward-app/README.md). What changed in each version is in the [Changelog](CHANGELOG.md).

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

## What is in this repository

| Folder | What is in it |
|---|---|
| [`afterward-app`](afterward-app) | The app, in Rust and React with Tauri. |
| [`site`](site) | The website. |
| `video`, `assets` | The launch film and the app's artwork. |
| `screenshots` | The images in this README. They show example data. |

## Get involved

| Topic | Where to go |
|---|---|
| **Contribute** | [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of conduct](CODE_OF_CONDUCT.md). |
| **Report a bug or ask for a feature** | [Open an issue](https://github.com/afterwardai/afterward-app/issues/new/choose). Issues are public, so remove project names, paths, prompts and keys from anything you paste. |
| **Security** | Report privately, as [SECURITY.md](SECURITY.md) describes. |
| **Accessibility** | [ACCESSIBILITY.md](ACCESSIBILITY.md) covers keyboard and assistive technology support. |

## License

Afterward is licensed under the [MIT License](LICENSE). It bundles open-licensed fonts and uses logos that belong to their owners; see [THIRD_PARTY.md](THIRD_PARTY.md). Product names belong to their owners. Afterward is not affiliated with them.
