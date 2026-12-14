# Afterward tutorials

> Short how-to guides for Afterward.

Page: https://www.after-ward.com/tutorials.html

## Get started

### How to install Afterward

You need a Mac with Apple silicon.
1. Press [Download for Mac](https://github.com/afterwardai/afterward-app/releases/latest/download/Afterward-arm64.dmg) to get the latest disk image.
2. Open the file and drag Afterward into Applications.
3. Open Afterward. macOS blocks the first launch because the app is not notarized yet.
4. Open **System Settings**, then **Privacy & Security**, and press **Open Anyway**.

### How to set it up

The first launch asks what to look at.
1. Press **Continue**, then turn off any agent you want ignored.
2. Untick any project folder it should leave alone, then press **Finish setup**.
3. To do this again later, open **Settings**, then **General**, and press **Run setup again**.

### How to read the Today screen

It is the first thing you see.
1. The headline says how much is safe to clear and whether an agent is waiting for you.
2. **Storage** lists what can go, and **Agents now** lists what is running.
3. Scroll down for tokens, spend and your latest sessions.

## Clean up

### How to clean up safely

Nothing is removed until you confirm.
1. Open **Cleanup**, then **Smart scan**.
2. Read the three groups. **Rebuildable** and **On a remote** start ticked. **Only here** does not.
3. Untick anything you want to keep, then press **Review and clear**.
4. Check the list. **Delete permanently** is selected by default. Choose **Move to the Trash** if you want a way back.
5. Press the button at the bottom of the review, then confirm.

Files git ignores, such as `.env`, are not on your remote. Check a workspace before you remove it.

### How to get the space back

A permanent delete frees the space at once. What you or an automation moved to the Trash still uses disk space.
1. On **Smart scan**, scroll to **Trash** and press **Review the Trash**.
2. Read what is inside.
3. Confirm to empty it.

Emptying the Trash deletes for good. You cannot put anything back.

### How to get something back

This works for what went to the Trash, until you empty it. A permanent delete cannot be undone.
1. Open the Trash in Finder, right-click the item and choose **Put Back**.
2. For a workspace that had unsaved work, open **Cleanup**, **Automations**, then **Saved snapshots**, and restore it.

Build folders and caches do not need restoring. Your next build recreates them.

### How to use cleanup rules

A rule saves a cleanup you repeat.
1. Open **Cleanup**, then **Automations**.
2. Pick a rule and change its limits, such as how long a folder has been unused.
3. Read what it would clear, then press **Run now**.

Rules do not run by themselves yet.

### How to remove an app and its leftovers

Deleting an app often leaves files in your Library.
1. Open **Cleanup**, then **Apps**.
2. Tick the apps you want to remove.
3. Press **Review removal** and check the list.
4. For apps you already deleted, press **Review leftovers**.

Some leftover folders can hold your own data. Read the list before you confirm, or choose the Trash.

### How to find large and duplicate files
1. Open **Cleanup**, then **Files**.
2. Use **Large and old** for big files, **Duplicates** for copies and **Folders** for the map.
3. Tick what you do not need, then press the **Review** button.

### How to manage local AI models

Covers Ollama, LM Studio, Hugging Face and more.
1. Open **Cleanup**, then **Models**.
2. Choose **Duplicates** to find models you downloaded twice.
3. Tick a model to review removing it.
4. To move one to another disk, open **Move off this disk**. The original is deleted and a link stays behind. You can choose to move it to the Trash instead.

### How to clean Docker and OrbStack

Docker or OrbStack must be running.
1. Open **Cleanup**, then **Containers**.
2. Read the **If you regret it** column for each item.
3. Tick items, then review the commands before they run.

Docker has no Trash. Volumes can hold databases, and removing one deletes it for good.

## Sessions and cost

### How to view a trace

A trace shows one session from the first prompt to the last tool call.
1. Open **Traces**, then **Sessions**.
2. Search by title or by text inside the conversation.
3. Click a session to open it.
4. **Summary** shows where it ended up. **Timeline**, **Waterfall** and **Steps** show what happened. **Messages** shows the conversation.

### How to find what a prompt cost
1. Open a trace.
2. Choose the **Cost** tab.
3. Read **Tokens, cost and memory by prompt**.

Costs are estimates at list prices. On a subscription, read them as how much you used.

### How to compare two sessions
1. Open a trace.
2. Press **More**, then **Compare with another session**.
3. Pick the other session under **Compared with**.
4. Compare cost, working time, prompts and tools.

### How to share a session

Works for Claude Code sessions.
1. Open a trace.
2. Press **More**, then **Share a redacted copy**.
3. Press **Save redacted copy**. A Markdown file is saved in Downloads.

Nothing is uploaded. File contents and tool output are left out. Read the file before you send it.

### How to set a spending limit
1. Open **Agents**, then **Budgets**.
2. Press **Change limit**, or **Set** if there is no limit yet, under today or the last 7 days.
3. Check the daily chart to see which days went over.

### How to see your Claude plan limits

Claude Code only shares limits with a status line.
1. Open **Agents**, then **Budgets**.
2. Press **Connect Claude limits** and confirm.
3. Send a message in a terminal session. The numbers appear after the reply.

You get a notification at 80% and at 95%.

## Safety

### How to run a safety check

Skills, MCP servers and hooks run with your permissions.
1. Open **Agents**, then **Safety check**.
2. Read each finding. **Show file** opens the source.
3. Press **Quarantine** to take a skill out of use.

A finding means look, not that the item is harmful. Afterward does not edit your agent settings.

### How to scan skills

Scanning reads a skill’s files and never runs them.
1. Open **Agents**, then **Skills**.
2. Press the **Scan** button. New and changed skills are checked.
3. Read the verdict and score. Click a skill to see its findings.
4. To remove one, tick it, press **Remove…**, and choose **Delete permanently** (selected by default), **Quarantine (can restore)** or **Move to Trash**.

For a deeper scan you can install NVIDIA SkillSpector from the same screen. It looks up the packages a skill lists on osv.dev.

### How to check MCP servers and hooks
1. Open **Agents**, then **MCP servers**, to see what each server adds and whether it is used.
2. Open **Hooks** to see the commands that run around tool use.
3. Make changes in the agent’s own settings file.

## Menu bar and settings

### How to use the menu bar
1. Click the Afterward icon in the menu bar.
2. Check what is safe to clear, what you spent today and which agent needs you.
3. Press **Review and clear** or **Open Afterward** to continue in the app.

No icon? Your menu bar may be full. macOS hides items that do not fit beside the notch.

### How to change scans and notifications
1. Open **Settings**, then **General**.
2. Choose how often **Scan** runs, and whether it runs on battery.
3. Set **Tell me when there is at least** to the size worth a notification.
4. Turn on **Open at login** to start Afterward with your Mac.

A background scan measures. It never clears anything.
