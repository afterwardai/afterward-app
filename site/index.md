# Afterward

> A Mac app for people who code with agents. It shows what each coding agent session cost, and finds the worktrees, build folders and caches the agents left on your disk. It reads from your own disk and has no account.

Home: https://www.after-ward.com/

## Get it

- Requires a Mac with Apple silicon.
- Download the latest disk image: https://github.com/afterwardai/afterward-app/releases/latest/download/Afterward-arm64.dmg
- The app is not notarized yet, so macOS blocks the first launch. Open System Settings, then Privacy & Security, and press Open Anyway.
- Source code (MIT license): https://github.com/afterwardai/afterward-app
- Demo in the browser, with example data: https://afterward-app-three.vercel.app/

## What it answers

- Why was today so expensive? Every prompt of a session with its price, helper agents included.
- Why is my disk full? Worktrees, build folders and caches, sorted by what losing them would cost.
- Is an agent waiting for me? The menu bar says which one needs you.

## Features

- **Session costs.** Follow a Claude Code session from the first prompt to the last tool call, with tokens, cache reads and cost per request, priced at list prices. Spend by helper agents appears inside the session that started them. Compare two sessions. Codex and Pi sessions show cost and tokens.
- **Disk cleanup.** Worktrees, build folders (`target`, `node_modules` and so on) and caches, grouped as rebuildable, on a remote, or only on this Mac.
- **Menu bar.** What is safe to clear, what you spent today and which agent is waiting. Scans run every 6 hours unless you change it, and never delete.
- **Safety check.** Skills, MCP servers and hooks that run with your permissions, with risky patterns flagged. It matches patterns, so read a finding before you act on it. Agent settings are never edited.
- **Also.** Local model downloads (Ollama, LM Studio, Hugging Face, llama.cpp, ComfyUI, Whisper), large and duplicate files, Docker and OrbStack data, daily and weekly spending limits, and removing apps with their leftovers.

## Supported tools

| Tool | What Afterward handles |
|---|---|
| Claude Code | Step-by-step traces, spend, worktrees, running agents |
| Codex | Sessions and spend, worktrees, running agents |
| Conductor, Superset | Parallel workspaces and disk use |
| Pi, OpenCode, Goose | Sessions and usage, running agents |
| Gemini CLI, Aider | Sessions and usage, when the tool's chat history is on |
| Grok | Sessions, with spend estimated from the model |
| Cursor | Agent chats and activity. No cost, because Cursor records none on disk |
| ZCode | Disk use and running agents |

Plain git worktrees are found whatever made them.

## How deleting works

1. **Review.** Each cleanup opens with the exact paths and sizes.
2. **Confirm.** Permanent delete is selected by default. You can choose the Trash before you confirm. Automations always use the Trash.
3. **Restore.** If you chose the Trash, put items back until you empty it. A permanent delete cannot be undone.

Main checkouts are never removed, only their build folders. A workspace with uncommitted changes is never marked safe, and gets a recovery snapshot before it goes. A workspace with a running agent is skipped. Work saved only on your Mac is not selected.

## Privacy

Afterward does not upload your logs or code. It runs `git`, and the GitHub CLI if you have it, to read pull request status. The optional deeper skill scan uses NVIDIA SkillSpector, which you install yourself; installing it downloads from the internet, and it looks up the packages a skill lists on OSV.dev.

## Questions

**Will it delete work I care about?** You see the exact paths first and running workspaces are skipped. What you confirm is deleted for good unless you choose the Trash. Work saved only on your Mac is not selected.

**Are the costs my real bill?** No. They are estimates at public list prices. On a subscription, read them as how much you used.

**Do I need the GitHub CLI?** No. Without it there is no pull request status beside each workspace.

Product names belong to their owners. Afterward is not affiliated with them.
