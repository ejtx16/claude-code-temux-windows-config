# trio specification

Version 0.4.0. This describes how `src/main.rs` behaves. For everyday use, see [README.md](../README.md).

## 1. Purpose

trio runs four Claude Code sessions and passes work between them.

### Goals

- Every pane starts as your own default Claude Code. A model per job is optional.
- Repeated work runs from one command.
- The reasoning carries over between models along with the code.
- The user can choose separate worktrees or one shared folder.
- Every pane stays a normal Claude Code session.
- Nothing runs in the background.

### Not goals

- Preventing every model mistake.
- Pushing, opening pull requests or resolving merge conflicts.
- Running several workflows at once in one project.
- Native Windows support.

## 2. Roles

| # | Role | Effort | Job |
|---|---|---|---|
| 0 | test | default | End-to-end testing; never changes application code |
| 1 | plan | default | Planning and specs; doesn't edit source code |
| 2 | code | medium | Implementation |
| 3 | docs | low | Docs, codebase discovery, mechanical chores |

All four use your default model. With `TRIO_MODELS=roles` they use Opus 5.5 (default effort), Opus 5.6 (medium), Sonnet 5.6 (medium) and Haiku 5.5 (high) instead.

These rules are in each role's system prompt. They guide the model and are not enforced limits.

## 3. Structure

- `trio` creates a tmux session with four panes. Each runs `trio _agent <role>`, which starts `claude` and offers to restart it if it exits.
- Claude Code calls `trio _hook prompt` when a prompt is submitted and `trio _hook stop` when a turn ends. The hooks do all the coordination.
- State is saved in `.git/trio/`, with a lock because two hooks can run at once.
- `/t:` commands come from a small plugin that trio writes to `.git/trio/plugin` and loads only in its panes. It puts them in the `/` menu. The hook does the work.
- Claude Code calls `trio _status` to draw the status line. It gets the details as JSON and prints the branch, the context used and the model.
- The only library is `serde_json`.

## 4. Workflows

### Files

A workflow is a Markdown file. Lines starting with `#` are comments, and the first one is the description. `role: task` starts a step, and following lines belong to it. `{input}` is replaced with the user's text.

They are looked up in this order: `.claude/trio/` in the project, `~/.claude/trio/`, then the built-in ones.

| Built-in | Steps |
|---|---|
| `feature` | plan, code, test, docs |
| `bugfix` | plan, code, test |
| `chore` | docs, test |

### Running a step

1. With worktrees on, check that the role's folder has no uncommitted work, then merge the previous step's branch into it. The first step merges the user's branch.
2. Write the request and all notes so far to `.trio/context.md` in that folder.
3. Start the step:
   - **Another pane:** type `/clear`, then one short line such as `Start step 2 of 4 of the feature workflow.` That pane's own hook recognises the line and adds the full instructions.
   - **The pane the user typed in:** the hook adds the instructions to their prompt. The conversation is kept.
   - **The same pane as the last step:** the stop hook gives Claude the next task.

The instructions are added by the hook, not pasted, because Claude Code marks long pastes as text from somewhere else.

### Finishing a step

A step is done when the model ends its turn **and** has written `.trio/note.md`. If it stops without a note, it asked the user something, so the workflow waits.

With worktrees on, uncommitted files send the model back once to commit them.

The note is added to the context, up to 8,000 characters, and the next step starts.

### Failed tests

If a test note starts with FAIL, the workflow goes back to the last code step with the failure in its context. The conversation is kept. After two failed fixes, the workflow ends and asks the user.

### Hand-offs

`/t:code <task>`, typed in another pane, is a two-step workflow: the current model writes down what the next one needs, then the task starts in the target pane. Neither conversation is cleared.

### Pausing

If a step can't start, the workflow pauses, says why and shows it in the status bar. `/t:next` tries again. A workflow that was running when the panes closed is paused when they reopen.

`/t:go` is a workflow that starts in the pane you type it in: that pane writes the agreed plan in its note, then code, test and docs run. `/t:code`, `/t:test` and `/t:docs` have a usual task, so the text after them is optional. `/t:quit` closes the session a second after the hook returns.

## 5. Typing into a pane

Before typing, trio reads the pane's screen and refuses if it:

- is blank, or its session has ended
- shows a question, because Enter could approve something
- shows that Claude is working
- holds a draft the user is typing

After a `/t:` command is handled without running a prompt, Claude Code puts the text back in the input box. trio clears it with `Ctrl+U`, so it isn't added to the next prompt.

This depends on the text Claude Code shows, so a future version could need changes in `is_waiting` and `has_draft`.

## 6. Worktrees

The setting is `trio.worktrees` in the repository's git config. It is on by default and can only change while trio is closed. Turning it off is refused if a worktree has uncommitted or unmerged work.

**On:** worktrees are in `<project>-trio/<role>`, on branches `trio/<role>`. `/t:merge` needs all four to have no uncommitted files. It merges plan, code, test and docs into the current branch, in that order, then updates all four. A conflicting merge is undone. Merges completed before the conflict stay.

**Off:** all four panes work in the project folder. The models are told to re-read files before editing and not to commit unless asked.

### Skills and settings

Every pane loads personal, plugin and committed project skills. With worktrees on, trio also copies uncommitted `.claude/` skills, commands, agents, rules, hooks and `settings.json` on each start, and hides the copies from git. Uncommitted edits to a **committed** skill are not carried over.

### Permissions

Every pane uses the user's own Claude Code permission mode.

All roles can read `.trio/` and write `.trio/note.md` without asking. With worktrees on, they can also run `git add` and `git commit`.

## 7. Appearance

`TRIO_THEME` picks the palette: `ariake` (default), `raiju` or `off`. These are the Ariake Dark colors, from its own theme files. `raiju` is a deeper navy sampled from a screenshot.

| Use | Color |
|---|---|
| Active pane | `#1f212a` |
| Other panes and status bar | `#1c1f26` |
| Text, dim text | `#b9bed5`, `#7d839b` |
| Active border | `#7e7edd` |
| Test, plan, code, docs titles | `#9aefea`, `#a571f4`, `#93ddfb`, `#dda2f6` |

- The active pane is slightly lighter and has a filled title.
- The status line shows the context used in green up to 59%, pink from 60% and red from 80%. It replaces the user's own status line in these panes unless `TRIO_STATUS=off`.
- The status bar shows the project, workflow step and worktree setting.
- Claude Code uses a custom theme written once to `~/.claude/themes/trio-<palette>.json`. Only trio's panes select it, and the user's edits to it are kept.
- Diff backgrounds and the success, warning and error roles are chosen to fit the palette. Ariake Dark doesn't define them for a terminal.
- Full color needs a terminal that sets `COLORTERM=truecolor`, or Windows Terminal. Others get the nearest 256 colors.

## 8. What trio changes outside its own folders

| Where | Change |
|---|---|
| `.git/trio/` | state, context and plugin |
| `.git/info/exclude` | gains `.trio/` |
| git config | `trio.worktrees`, once it is switched |
| `~/.claude/themes/` | one theme file |
| tmux server | prefix + `0` to `3`, which still pick a window in other sessions; full color for the terminal type |

`trio clean` removes the worktrees, their branches and `.git/trio/`.

## 9. Testing

`cargo test` covers workflow files, the theme files, the status line, and the checks for waiting panes and drafts.

These were run for 0.4.0 on Linux with Claude Code 2.1.358 and tmux 3.4, using scripted model replies: `feature`, `/t:go`, a hand-off with no task, `/t:merge`, `/t:quit`, reattaching, `trio check`, the refusal of `trio clean` to lose work, both palettes, and a project folder with a dot in its name.

These were run for 0.3.0 and not repeated: a failed test with its fix and retest, a hand-off paused by a draft, `chore`, custom workflows, and worktrees off.

Not tested: real model output, macOS, Windows, and Claude Code's Vim mode, where typed hand-offs are likely to fail.

## 10. Known limits

- One workflow at a time in each project.
- With worktrees off, two panes editing the same file can overwrite each other.
- A note is a summary, so some detail is lost between models.
- Work done outside a workflow isn't in the notes.
- Merge conflicts need to be resolved by hand.
