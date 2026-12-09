# The `afterward` command

Run `afterward` in a terminal to open the **interactive dashboard**: arrow keys to move, space to select, enter to open, esc to go back, and the keys for each screen on the bottom line. Pick workspaces with the evidence beside them (git state, pull request, what a cleanup frees), confirm, and watch a live progress bar. It also has live Agents and System screens, spend charts, the disk map with a folder explorer, and the vault. `afterward ui --snapshot <screen>` prints a single frame for docs and tests.

Everything the app does is also a plain command for scripts and agents. Every command takes `--json`, and anything that deletes is a **dry run until you add `--yes`**. It never opens the window.

```bash
afterward status                              # disk, what you can get back, agents, spend
afterward history                             # how often you cleaned up, total space freed, streaks
afterward scan                                # re-measure workspaces, git state and pull requests
afterward workspaces --deprecated             # what is no longer needed, biggest first
afterward workspace feat-search-index         # why it is flagged: git, PR, build folders
afterward remove --all-safe                   # preview; add --yes to move them to the Trash
afterward clean --all --yes                   # delete build folders, keep the workspaces
afterward usage --days 7 --by model           # AI spend; `afterward usage budget --daily 40`
afterward agents                              # running agents; `afterward agents stop <pid> --yes`
afterward sessions --search "billing"         # past sessions; `afterward sessions resume <id>`
afterward disk                                # where the space went; `disk explore`, `disk large`
afterward system                              # CPU, memory, disk, network, heaviest apps
afterward vault restore <id>                  # bring back a removed workspace's unsaved work
afterward dedupe --merge --yes                # replace duplicate files with APFS clones
afterward docker prune all-safe --yes         # build cache, unused images, stopped containers
afterward skills                              # every installed skill; `skills scan --all`, `skills show <name>`
afterward skills remove --risk danger         # preview; --yes quarantines them, `skills restore <name>` undoes it
afterward tools                               # which agent tools are detected and enabled
afterward update                              # check for a newer release and install it (--check only reports)
```

| Section in the app | Command |
|---|---|
| Overview | `status`, `scan` |
| All workspaces, Deprecated, By tool, inspector | `workspaces`, `workspace`, `remove`, `clean` |
| Leftovers, Duplicates, Containers | `leftovers`, `dedupe`, `docker` |
| Agents, Sessions, AI Usage | `agents`, `sessions`, `usage` |
| Disk Analyzer, System | `disk`, `system` |
| Recently removed | `vault` |
| Skills | `skills` |
| Tools, Settings | `tools`, `config` |
| Updates | `update` |

`afterward help <command>` shows every option. Shell completions: `afterward completions zsh|bash|fish`. Exit codes: 0 done, 1 failed or everything you named was skipped, 2 wrong usage.

The same safety rules as the app apply: unsaved work is saved to the vault first, workspaces with a running agent are skipped, main checkouts are never removed, and files go to the Trash unless you pass `--permanent`.

## Skills and SkillSpector

Skills run with your agent's trust, and plenty of them ship scripts. The **Skills** page (and `afterward skills`) lists every skill your agents can load and scans them with NVIDIA's open-source [SkillSpector](https://github.com/NVIDIA/SkillSpector) (Apache-2.0). Each finding comes with the lines it points at, because a scanner reads a security denylist as an attack as readily as an attack: findings are heuristics, not verdicts.

- Afterward does not bundle SkillSpector. `afterward skills scanner install --yes` (or the button) installs the reviewed release `v2.13.4` with `uv`, after showing you the exact command.
- Scans are static (`--no-llm`): nothing in a skill goes to a language model. SkillSpector does check the dependencies a skill lists against [OSV.dev](https://osv.dev), so those package names and versions leave your Mac.
- The scanner runs with a bare environment (no API keys), on the skill's real folder (it refuses symlinks), and results are cached until a skill's files change. `afterward skills scan` exits 1 if any skill is rated do-not-install, so it can gate a script. A full scan batches eight skills per process, stops cleanly on Ctrl-C (or Esc in the dashboard) keeping what finished, and drops to one at a time when the Mac is short of memory.
- **Removing skills.** `afterward skills remove --risk danger` (dry run) lists every skill rated do-not-install; add `--yes` to take them out of use. In the dashboard, `space` selects, `a` selects every high-risk skill and `x` removes; in the app, "Select high risk" then "Remove…". Skills are moved to a **quarantine**, not deleted, and the symlinks other tools use are recorded, so `afterward skills restore <name>` (or `u` in the dashboard, "Removed" in the app) puts everything back exactly. Findings are heuristics, so check them first. Plugin and project skills are never touched: uninstall the plugin, or delete the folder in its repository.

## For agents

```bash
claude mcp add afterward -- ~/.local/bin/afterward mcp
```

Homebrew installs `afterward` (and `afterward`, the old name, as an alias). Installed the app by hand? Run `afterward install`, or use Settings → Agent access. `./scripts/test-cli.sh` runs the CLI end to end against a throwaway repo.

## Updating

`afterward update` looks for the latest release on GitHub. It is the only command that uses the network, and only when you run it.

- It shows what it found and asks before installing. In a script, add `--yes`. `--check` only reports (with `--json`: `current_version`, `latest_version`, `update_available`).
- If Homebrew installed the app, it runs `brew upgrade --cask`. Otherwise (the zip or the install script) it downloads `AI-Keeper-<version>.zip` from the release, checks it against the SHA-256 published beside it and with `codesign`, then swaps the app in. The old app is kept until the new one is in place, and an app that is open is never replaced. `--direct` skips Homebrew.
- It updates the installed app that the command belongs to. For a development build there is nothing to update.
