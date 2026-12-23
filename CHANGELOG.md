# Changelog

Downloads for each version are on the [releases page](https://github.com/afterwardai/afterward-app/releases).

## Unreleased

- New logo, app icon and menu bar icon.
- Search all of Traces from one box (⌘K, ⌘F or /): sessions, prompts, running agents and logged problems, by title, project, branch, file, command or error text. Typos are fine, and the matched letters are marked.

## 1.3.0 (2026-12-15)

- Insights now shows where your agents' context goes, and how to cut it.
- Cleanup no longer lists already-cleared items as warnings: the list is read again, and Review waits while it updates.
- A failure that hides unsaved files is no longer ignored when saving a recovery snapshot.
- The app now limits what its window can load: only its own files, with no remote scripts, images or connections.
- Release builds use macOS's hardened runtime, and each download comes with a record of where it was built.

## 1.2.0 (2026-12-14)

- Cleanup now deletes permanently by default. Choose "Move to the Trash" in the review to keep a way back.
- New look: ink action buttons, soft corners, pill switches and single card borders in dark mode.
- A one-time request to star the project on GitHub, shown after the first cleanup.

## 1.1.0 (2026-12-12)

- Waterfall view for traces.
- Emptying the Trash, and a tick per item in the cleanup review.
- The `aw` command line tool.
- The menu bar window opens over full-screen apps.
- Agent picker, chat messages, faster traces and a redesigned Machine page.
- A DMG download with its own installer window.

## 1.0.0 (2026-12-09)

- First release of the app rebuilt on Tauri, with session and usage tracking for coding agents.
