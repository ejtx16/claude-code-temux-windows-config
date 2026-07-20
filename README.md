# Claude Code tmux Workspace — Windows

Four Claude Code sessions side by side in one terminal, with mouse-select copy
straight to the Windows clipboard. One command — `t` — opens all four panes in
your current project folder.

```
┌─────────────────────┬─────────────────────┐
│ 0: claude           │ 1: claude           │
│    (default effort) │    (default effort) │
├─────────────────────┼─────────────────────┤
│ 2: claude           │ 3: claude           │
│    (medium effort)  │    (low effort)     │
└─────────────────────┴─────────────────────┘
```

It all runs inside WSL (Ubuntu). The installer sets up tmux, zsh, and Claude Code
for you — nothing to configure by hand.

---

## Before you start

- **Windows 10 (build 19041+) or Windows 11**, 64-bit. Check with `winver`.
- **WSL 2**. Already on if you use Docker Desktop or have run `wsl --install`.
  On a fresh PC: run `wsl --install` in an **admin** PowerShell, then reboot once.
- **~2 GB free disk** and an **internet connection** (first run downloads Ubuntu).
- **A Claude account** (Pro/Max/Team or API). If Claude Code is already signed in
  on Windows, the installer reuses that login inside WSL — no second sign-in.
- **Windows Terminal** recommended (renders colors and mouse best). Free on the
  Microsoft Store.

You do **not** need Docker, Git, or an existing tmux/zsh — the installer adds them.

---

## Setup (3 steps)

1. Copy this folder anywhere on your PC (e.g. your Desktop).
2. Open **PowerShell in this folder** and run:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\bootstrap-windows.ps1
   ```

   It creates a Linux user named after your Windows account automatically.
   To pick your own name or a different distro:
   `... .\bootstrap-windows.ps1 -WslUser myname -Distro Ubuntu-24.04`

3. Wait for `Done.` (first run takes a few minutes). Then open a terminal:

   ```
   wsl                       # lands you in Ubuntu
   cd /mnt/c/Users/you/path/to/project
   t                         # opens the 4-pane Claude workspace
   ```

First `claude` run may ask you to sign in once and pick a color theme — normal.

---

## Daily use

- **`t`** — new 4-pane Claude session in the current folder. Run it again for
  another project; sessions run side by side.
- **`tmux ls`** — list sessions. **`tmux attach -t <name>`** — reattach (sessions
  survive closing the window).

**Mouse:** drag-select copies to the Windows clipboard (green `✓ copied` banner);
double-click a word, triple-click a line; scroll wheel scrolls history.

**Keys** (tmux prefix is `Ctrl-b`):

| Keys | Does |
|---|---|
| `Alt` + arrow | Move between panes |
| `Ctrl-b` `z` | Zoom a pane full-screen (again to undo) |
| `Ctrl-b` `d` | Detach (session keeps running) |

When Claude exits in a pane, you get a shell prompt — type `claude` to restart it.

---

## Fix common issues

- **`command not found: claude`** — re-run the installer.
- **Copy banner shows but clipboard is empty** — test `echo hi | ~/.claude/bin/clip`,
  paste in Notepad. If empty, run `wsl --shutdown` and retry.
- **`apt` can't resolve `archive.ubuntu.com`** — a WSL DNS quirk; the installer
  fixes it. Re-run the installer if it comes back.
- **Scripts error with `\r: command not found`** — the files got Windows line
  endings. Keep this folder out of a CRLF-converting Git checkout.
- **Check everything:** `wsl bash < verify.sh` (from this folder) → runs 10 tests.

---

## Uninstall

```powershell
wsl --unregister Ubuntu-24.04    # removes the Ubuntu distro and everything in it
```

Nothing else to clean up — this folder is self-contained.
