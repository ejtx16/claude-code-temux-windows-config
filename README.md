<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark.png">
  <img src="assets/banner-light.png" width="100%" alt="trio: tmux run in one. A hand-drawn puzzle cube with a terminal prompt on each of its three faces.">
</picture>

# trio: tmux run in one, built for an ADHD setup

**One letter to start. Four Claude Code sessions in one terminal. Less to keep in your head.**

**trio** is short for "**t**mux **r**un **i**n **o**ne". One session tests, one plans, one
codes and one writes docs. Type `t` in your project to start, and trio passes the work from
pane to pane.

Why it suits an ADHD brain:

- **Easy to start.** One letter opens everything, already laid out.
- **Nothing hidden.** All four sessions stay on one screen, so there are no tabs to lose.
- **No "where was I?"** The bar at the bottom shows the current step, and each session
  leaves a note for the next one.
- **Safe to wander off.** Your own files don't change until you type `/t:merge`.

Works on Windows (through WSL) and macOS. You need a Claude account.

<img src="assets/screenshot.webp" width="100%" alt="trio after a finished feature workflow: the test, plan, code and docs panes side by side in one terminal, each on its own branch.">

## 1. Install

**Windows** 11, or 10 build 19041 or later. Never used WSL? Run `wsl --install` in an
admin PowerShell and reboot first. Then, in PowerShell in this folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\bootstrap-windows.ps1
```

Already use Ubuntu in WSL? Add `-WslUser <name>` to the end, with your Linux username
(run `wsl whoami` to see it). Without it, the installer makes a new user named after
your Windows account.

**macOS**, in this folder:

```bash
bash setup.sh
```

This installs what is missing: tmux, Claude Code, and Rust to build trio. It takes a
few minutes. Run it again any time to update. Don't move this folder afterwards,
because your config links to it.

## 2. Start

```bash
cd your-project     # on Windows, run wsl first
t
```

Your project must be a git repo with at least one commit. In a folder without git, `t`
opens four plain Claude panes instead.

The first time, each pane asks if you trust the folder. Choose Yes in all four.

## 3. Build something

In any pane, type:

```
/t:feature add dark mode
```

Plan, code, test and docs take turns. If a pane asks a question, answer it there. When
it's done, look the work over, then type `/t:merge` to bring it into your branch.

## Commands

In a Claude pane:

| Type | To |
|---|---|
| `/t:feature <what>` | plan, code, test and document something new |
| `/t:bugfix <bug>` | find the cause, fix it, check the fix |
| `/t:chore <task>` | do a simple task, then check it |
| `/t:go` | build the plan you agreed in this pane |
| `/t:plan` `/t:code` `/t:test` `/t:docs` | hand this conversation to that pane; `plan` needs a task after it |
| `/t:merge` | bring all the work into your branch |
| `/t:next` | continue a paused workflow |
| `/t:stop` | end the workflow, keep finished work |
| `/t:quit` | close the panes, keep the work |
| `/t:help` | list all commands |

In a terminal:

| Type | To |
|---|---|
| `t` | open the panes, or come back to them |
| `t stop` | close the panes, keep the work |
| `t check` | see where each pane is working |
| `t clean` | remove trio's folders and branches; refuses if work isn't merged |
| `t new <name>` | make your own workflow, saved in `.claude/trio/` |
| `cwork` | open four plain panes without trio |

## Keys

| Press | To |
|---|---|
| `Alt` + arrow | move between panes |
| `Ctrl+b`, then `0` to `3` | jump to Test, Plan, Code or Docs |
| `Ctrl+b`, then `z` | make a pane full screen, or undo it |
| `Ctrl+b`, then `d` | leave; everything keeps running |
| Drag, or double-click a word | copy it |

On macOS, `Alt` is `Option`. Turn on "Use Option as Meta key" in Terminal's keyboard
settings.

## Where the work goes

Each pane works in its own copy of your project (a git worktree), in a folder next to
it called `<project>-trio`. Your own files don't change until `/t:merge`.

- Each copy needs its own `npm install` or similar.
- Files git ignores, like `.env`, aren't copied. List the ones you need in a
  `.worktreeinclude` file before the first `t`.
- Want all panes in one folder? Run `t stop`, then `t worktrees off`.
- On Windows, projects in the Linux home folder (`~/my-app`) run much faster than
  ones under `/mnt/c`.

## Settings

Optional. Add to `~/.zshrc`, open a new terminal, then run `t stop` and `t`.

| Line | Effect |
|---|---|
| `export TRIO_THEME=raiju` | darker navy colors; `off` keeps your own |
| `export TRIO_MODELS=roles` | a different Claude model for each pane |
| `export TRIO_CODE_MODEL=...` | the model for one pane; also `TEST`, `PLAN`, `DOCS` |
| `export TRIO_CODE_EFFORT=...` | the effort for one pane, same names |
| `export TRIO_STATUS=off` | your own Claude Code status line |

## Problems?

| Problem | Fix |
|---|---|
| Not sure what's wrong | macOS: `bash verify.sh`. Windows, in PowerShell here: `cmd /c "wsl bash < verify.sh"` |
| `command not found: t` | open a new terminal, or run the install again |
| Workflow says `paused` | read the reason in the pane, fix it, type `/t:next` |
| Copy doesn't work on Windows | run `wsl --shutdown`, then try again |

## Uninstall

Run `t clean` in each project first.

- **Windows:** `wsl --unregister Ubuntu-24.04`. This deletes that Ubuntu **and every
  file in it**, including any projects you keep there.
- **macOS:** delete `~/.tmux.conf`, `~/.claude/bin/clip` and `~/.local/bin/trio`, and
  remove the `trio` lines from `~/.zshrc`.

---

How trio works inside: [trio/SPEC.md](trio/SPEC.md). Colors:
[Ariake Dark](https://github.com/a-wart/ariake-dark), based on the
[Atom theme](https://github.com/pathtrk/ariake-dark-syntax) by pathtrk (MIT).
